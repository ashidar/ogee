//! Image previews for image files opened from the Explorer.
//!
//! Terminals cannot show a picture as text, so the image is decoded once, scaled
//! to the editor area and drawn with upper-half block glyphs: every cell holds
//! two vertically stacked pixels (the glyph in the foreground, the cell
//! background behind it). This works in any truecolor terminal without relying
//! on a graphics protocol.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context, Result, bail};
use image::RgbaImage;

/// Image extensions the Explorer opens as a preview instead of as text.
const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "tif", "tiff",
];

/// Encoded files larger than this are refused rather than decoded.
const MAX_FILE_BYTES: u64 = 24 * 1024 * 1024;
/// Longest side of the decoded image; guards against decompression bombs.
const MAX_DIMENSION: u32 = 12_000;
/// Bytes the decoder may allocate for one image.
const MAX_ALLOC_BYTES: u64 = 96 * 1024 * 1024;

pub fn is_image_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// A decoded image plus the pixels scaled for the last area it was drawn in.
#[derive(Debug, Clone)]
pub struct ImagePreview {
    pub path: String,
    image: RgbaImage,
    source_width: u32,
    source_height: u32,
    scaled: Option<ScaledImage>,
}

#[derive(Debug, Clone)]
struct ScaledImage {
    /// Area in terminal cells the pixels were fitted for.
    columns: u16,
    rows: u16,
    pixels: RgbaImage,
}

impl ImagePreview {
    pub fn load(root: &Path, path: &str) -> Result<Self> {
        let absolute = root.join(path);
        let metadata = std::fs::metadata(&absolute)
            .with_context(|| format!("cannot read {}", absolute.display()))?;
        if metadata.len() > MAX_FILE_BYTES {
            bail!(
                "image is too large to preview (limit {} MiB)",
                MAX_FILE_BYTES / (1024 * 1024)
            );
        }
        let bytes = std::fs::read(&absolute)
            .with_context(|| format!("cannot read {}", absolute.display()))?;
        let mut reader = image::ImageReader::new(Cursor::new(bytes))
            .with_guessed_format()
            .context("unrecognised image data")?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(MAX_DIMENSION);
        limits.max_image_height = Some(MAX_DIMENSION);
        limits.max_alloc = Some(MAX_ALLOC_BYTES);
        reader.limits(limits);
        let image = reader.decode().context("cannot decode image")?.to_rgba8();
        Ok(Self {
            path: path.to_string(),
            source_width: image.width(),
            source_height: image.height(),
            image,
            scaled: None,
        })
    }

    pub fn source_size(&self) -> (u32, u32) {
        (self.source_width, self.source_height)
    }

    /// Scale the image to fit `columns` × `rows` cells, keeping the aspect
    /// ratio. The result is cached until the area changes.
    pub fn fit(&mut self, columns: u16, rows: u16) -> &RgbaImage {
        let columns = columns.max(1);
        let rows = rows.max(1);
        let current = self
            .scaled
            .as_ref()
            .is_some_and(|scaled| scaled.columns == columns && scaled.rows == rows);
        if !current {
            let max_width = u32::from(columns);
            // One cell holds two pixels, so the pixel canvas is twice as tall.
            let max_height = u32::from(rows) * 2;
            let (width, height) =
                fit_size(self.source_width, self.source_height, max_width, max_height);
            let pixels = image::imageops::resize(
                &self.image,
                width,
                height,
                image::imageops::FilterType::Triangle,
            );
            self.scaled = Some(ScaledImage {
                columns,
                rows,
                pixels,
            });
        }
        &self
            .scaled
            .as_ref()
            .expect("scaled image was just created")
            .pixels
    }
}

/// Largest size with the same aspect ratio as `width` × `height` that fits in
/// `max_width` × `max_height`, rounded to whole pixels and never empty.
fn fit_size(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (1, 1);
    }
    let scale =
        (f64::from(max_width) / f64::from(width)).min(f64::from(max_height) / f64::from(height));
    let scaled_width = (f64::from(width) * scale).round() as u32;
    let scaled_height = (f64::from(height) * scale).round() as u32;
    (
        scaled_width.clamp(1, max_width.max(1)),
        scaled_height.clamp(1, max_height.max(1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_png(path: &Path, width: u32, height: u32) {
        let image = RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 10, 255]));
        image.save(path).expect("write png");
    }

    #[test]
    fn image_extensions_are_recognised_case_insensitively() {
        assert!(is_image_path("logo.png"));
        assert!(is_image_path("photos/IMG_0012.JPG"));
        assert!(is_image_path("assets/demo.gif"));
        assert!(is_image_path("icons/app.ICO"));
        assert!(is_image_path("scans/page.tiff"));
        assert!(!is_image_path("src/main.rs"));
        assert!(!is_image_path("README"));
    }

    #[test]
    fn fit_size_keeps_the_aspect_ratio_within_the_canvas() {
        assert_eq!(fit_size(100, 50, 20, 20), (20, 10));
        assert_eq!(fit_size(50, 100, 20, 20), (10, 20));
        assert_eq!(fit_size(1, 1, 8, 8), (8, 8));
        assert_eq!(fit_size(0, 10, 8, 8), (1, 1));
    }

    #[test]
    fn loading_a_png_reports_its_size_and_scales_for_the_area() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_png(&dir.path().join("logo.png"), 40, 20);

        let mut preview = ImagePreview::load(dir.path(), "logo.png").expect("preview");
        assert_eq!(preview.source_size(), (40, 20));
        assert_eq!(preview.fit(10, 10).dimensions(), (10, 5));

        // The cache is reused for the same area and rebuilt when it changes.
        assert_eq!(preview.fit(10, 10).dimensions(), (10, 5));
        assert_eq!(preview.fit(4, 4).dimensions(), (4, 2));
    }

    #[test]
    fn non_image_data_fails_with_a_readable_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("broken.png"), b"not a png").expect("file");

        let err = ImagePreview::load(dir.path(), "broken.png").expect_err("error");
        assert!(format!("{err:#}").contains("image"));
    }
}
