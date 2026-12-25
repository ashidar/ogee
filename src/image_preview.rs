//! Image previews for image files opened from the Explorer.
//!
//! Static images and animated GIFs are decoded on demand. When the terminal
//! supports a graphics protocol (Kitty, iTerm2 or Sixel), the preview renders
//! the pixels at the terminal's real pixel resolution. Kitty terminals get a
//! direct placement above the cell grid (the view clears it while an overlay is
//! open), while iTerm2/Sixel use `ratatui-image`.
//! Terminals without one fall back to upper-half block glyphs, where every cell
//! holds two vertically stacked pixels.

use std::fmt::Write as _;
use std::io::Cursor;
use std::num::NonZeroU16;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, DynamicImage, Frames, ImageDecoder, ImageFormat, Rgba, RgbaImage};
use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::{Rect, Size};
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{FilterType, Resize, ResizeEncodeRender};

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
/// Kitty image ids alternate between two values so a new frame rewrites its
/// placeholders while the terminal stores at most two images.
const KITTY_IMAGE_IDS: [u32; 2] = [1, 2];
/// Deletes every Kitty image ogee may have placed. Kitty images live outside
/// the terminal cell grid, so a placement has to be removed explicitly when
/// the preview changes or goes away.
pub(crate) const KITTY_DELETE_SEQUENCE: &str =
    "\x1b_Ga=d,d=I,i=1,q=2\x1b\\\x1b_Ga=d,d=I,i=2,q=2\x1b\\";

/// Result of trying to draw the image with a terminal graphics protocol.
pub enum GraphicDraw {
    Fallback,
    Immediate,
    Kitty,
}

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

/// A decoded image or streamed GIF plus cached render state.
pub struct ImagePreview {
    pub path: String,
    source: FrameSource,
    source_width: u32,
    source_height: u32,
    is_gif: bool,
    next_frame_at: Instant,
    /// Bumped every time the visible frame changes, invalidating render caches.
    frame_version: u64,
    scaled: Option<ScaledImage>,
    graphic: Option<GraphicState>,
    active_kitty_id: Option<u32>,
}

struct PreviewFrame {
    image: DynamicImage,
    delay: Duration,
}

enum FrameSource {
    Static(DynamicImage),
    Gif {
        bytes: Arc<Vec<u8>>,
        /// Iterator positioned after the current frame. `None` stops animation.
        frames: Option<Frames<'static>>,
        /// The second frame decoded while checking that the GIF is animated.
        pending: Option<PreviewFrame>,
        current: DynamicImage,
        delay: Duration,
    },
}

impl Clone for ImagePreview {
    fn clone(&self) -> Self {
        let image = self.current_image().clone();
        Self {
            path: self.path.clone(),
            source: FrameSource::Static(image),
            source_width: self.source_width,
            source_height: self.source_height,
            is_gif: self.is_gif,
            next_frame_at: Instant::now(),
            frame_version: self.frame_version,
            scaled: None,
            graphic: None,
            active_kitty_id: None,
        }
    }
}

impl std::fmt::Debug for ImagePreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImagePreview")
            .field("path", &self.path)
            .field("source_width", &self.source_width)
            .field("source_height", &self.source_height)
            .field("is_gif", &self.is_gif)
            .field("animated", &self.is_animated())
            .field("frame_version", &self.frame_version)
            .finish()
    }
}

struct ScaledImage {
    /// Area in terminal cells and frame the pixels were fitted for.
    columns: u16,
    rows: u16,
    frame_version: u64,
    pixels: RgbaImage,
}

struct GraphicState {
    frame_version: u64,
    background: [u8; 3],
    size: Size,
    kind: GraphicKind,
}

enum GraphicKind {
    Kitty(KittyGraphic),
    Protocol(StatefulProtocol),
}

struct KittyGraphic {
    columns: u16,
    rows: u16,
    transmit: String,
}

impl KittyGraphic {
    fn new(
        image: &DynamicImage,
        font: (u16, u16),
        cells: Size,
        id: u32,
        previous_id: Option<u32>,
        background: [u8; 3],
    ) -> Result<Self> {
        let cell_width = u32::from(font.0.max(1));
        let cell_height = u32::from(font.1.max(1));
        let width = u32::from(cells.width) * cell_width;
        let height = u32::from(cells.height) * cell_height;
        let resized = image.resize(width, height, FilterType::Lanczos3).to_rgba8();
        let mut canvas = RgbaImage::from_pixel(
            width,
            height,
            Rgba([background[0], background[1], background[2], 255]),
        );
        image::imageops::overlay(&mut canvas, &resized, 0, 0);

        let mut cursor = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(canvas)
            .write_to(&mut cursor, ImageFormat::Png)
            .context("cannot encode image")?;
        let encoded = base64_simd::STANDARD.encode_to_string(cursor.get_ref());
        let chunks: Vec<&str> = encoded
            .as_bytes()
            .chunks(4096)
            .map(|chunk| std::str::from_utf8(chunk).expect("base64 is ASCII"))
            .collect();
        let mut transmit = String::new();
        if previous_id.is_none() {
            transmit.push_str(KITTY_DELETE_SEQUENCE);
        }
        for (index, chunk) in chunks.iter().enumerate() {
            let more = u8::from(index + 1 < chunks.len());
            if index == 0 {
                write!(
                    transmit,
                    "\x1b_Gq=2,i={id},a=T,f=100,t=d,s={width},v={height},c={},r={},C=1,m={more};{chunk}\x1b\\",
                    cells.width, cells.height
                )
                .expect("writing to a String cannot fail");
            } else {
                write!(transmit, "\x1b_Gq=2,i={id},m={more};{chunk}\x1b\\")
                    .expect("writing to a String cannot fail");
            }
        }
        if let Some(old) = previous_id {
            // Place the replacement first, then drop the old frame, so an
            // animation does not blink between frames.
            write!(transmit, "\x1b_Ga=d,d=I,i={old},q=2\x1b\\")
                .expect("writing to a String cannot fail");
        }
        Ok(Self {
            columns: cells.width,
            rows: cells.height,
            transmit,
        })
    }

    fn render(&self, area: Rect, buf: &mut Buffer) {
        let width = area.width.min(self.columns);
        let height = area.height.min(self.rows);
        if width == 0 || height == 0 {
            return;
        }
        for y in 0..height {
            for x in 0..width {
                let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) else {
                    continue;
                };
                if x == 0 && y == 0 {
                    // Kitty images are placed at the cursor; C=1 keeps the
                    // cursor in place, so restore it to where ratatui expects
                    // it after this cell.
                    let symbol = format!("{}\x1b[{};{}H", self.transmit, area.y + 1, area.x + 2);
                    cell.set_symbol(&symbol)
                        .set_diff_option(CellDiffOption::ForcedWidth(NonZeroU16::MIN));
                } else {
                    cell.set_diff_option(CellDiffOption::Skip);
                }
            }
        }
    }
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
        let format = image::guess_format(&bytes).context("unrecognised image data")?;

        let (source, is_gif) = if format == ImageFormat::Gif {
            (load_gif(Arc::new(bytes))?, true)
        } else {
            let mut reader = image::ImageReader::new(Cursor::new(bytes))
                .with_guessed_format()
                .context("unrecognised image data")?;
            reader.limits(decoder_limits());
            let image = DynamicImage::ImageRgba8(
                reader.decode().context("cannot decode image")?.to_rgba8(),
            );
            (FrameSource::Static(image), false)
        };

        let source_width = source.current().width();
        let source_height = source.current().height();
        let delay = match &source {
            FrameSource::Gif { delay, .. } => *delay,
            FrameSource::Static(_) => Duration::ZERO,
        };
        Ok(Self {
            path: path.to_string(),
            source,
            source_width,
            source_height,
            is_gif,
            next_frame_at: Instant::now() + delay,
            frame_version: 0,
            scaled: None,
            graphic: None,
            active_kitty_id: None,
        })
    }

    pub fn source_size(&self) -> (u32, u32) {
        (self.source_width, self.source_height)
    }

    pub fn is_gif(&self) -> bool {
        self.is_gif
    }

    fn is_animated(&self) -> bool {
        matches!(
            &self.source,
            FrameSource::Gif {
                frames: Some(_),
                ..
            }
        )
    }

    fn current_image(&self) -> &DynamicImage {
        match &self.source {
            FrameSource::Static(image) => image,
            FrameSource::Gif { current, .. } => current,
        }
    }

    fn current_frame(&self) -> &RgbaImage {
        self.current_image()
            .as_rgba8()
            .expect("preview frames are stored as RGBA8")
    }

    /// Move to the next animation frame when its delay has elapsed. Returns
    /// true when the visible frame changed.
    pub fn advance(&mut self, now: Instant) -> bool {
        if now < self.next_frame_at {
            return false;
        }
        let next = match &mut self.source {
            FrameSource::Static(_) => None,
            FrameSource::Gif {
                bytes,
                frames,
                pending,
                ..
            } => {
                if let Some(frame) = pending.take() {
                    Some(frame)
                } else {
                    let next = frames.as_mut().and_then(|frames| frames.next());
                    match next {
                        Some(Ok(frame)) => {
                            let delay = frame_delay(frame.delay());
                            Some(PreviewFrame {
                                image: DynamicImage::ImageRgba8(frame.into_buffer()),
                                delay,
                            })
                        }
                        Some(Err(_)) | None => match open_gif_frames(bytes.as_ref().clone()) {
                            Ok(mut restarted) => match restarted.next() {
                                Some(Ok(frame)) => {
                                    let delay = frame_delay(frame.delay());
                                    *frames = Some(restarted);
                                    Some(PreviewFrame {
                                        image: DynamicImage::ImageRgba8(frame.into_buffer()),
                                        delay,
                                    })
                                }
                                Some(Err(_)) | None => {
                                    *frames = None;
                                    None
                                }
                            },
                            Err(_) => {
                                *frames = None;
                                None
                            }
                        },
                    }
                }
            }
        };
        let Some(frame) = next else {
            return false;
        };
        if let FrameSource::Gif { current, delay, .. } = &mut self.source {
            *current = frame.image;
            *delay = frame.delay;
        }
        self.frame_version += 1;
        self.scaled = None;
        self.next_frame_at = now + frame.delay;
        true
    }

    /// Time until the next frame should be shown, if the animation is running.
    pub fn next_frame_in(&self, now: Instant) -> Option<Duration> {
        self.is_animated()
            .then(|| self.next_frame_at.saturating_duration_since(now))
    }

    /// Scale the current frame to fit `columns` × `rows` cells, keeping the
    /// aspect ratio. The result is cached until the area or frame changes.
    pub fn fit(&mut self, columns: u16, rows: u16) -> &RgbaImage {
        let columns = columns.max(1);
        let rows = rows.max(1);
        let frame_version = self.frame_version;
        let current = self.scaled.as_ref().is_some_and(|scaled| {
            scaled.columns == columns
                && scaled.rows == rows
                && scaled.frame_version == frame_version
        });
        if !current {
            let max_width = u32::from(columns);
            // One cell holds two pixels, so the pixel canvas is twice as tall.
            let max_height = u32::from(rows) * 2;
            let (width, height) =
                fit_size(self.source_width, self.source_height, max_width, max_height);
            let pixels = image::imageops::resize(
                self.current_frame(),
                width,
                height,
                image::imageops::FilterType::Triangle,
            );
            self.scaled = Some(ScaledImage {
                columns,
                rows,
                frame_version,
                pixels,
            });
        }
        &self
            .scaled
            .as_ref()
            .expect("scaled image was just created")
            .pixels
    }

    /// Draw the current frame with a terminal graphics protocol into `body`.
    /// Returns false when the terminal only supports the half-block fallback
    /// (or encoding failed).
    pub(crate) fn draw_graphic(
        &mut self,
        picker: &Picker,
        body: Rect,
        buf: &mut Buffer,
        background: [u8; 3],
    ) -> GraphicDraw {
        if picker.protocol_type() == ProtocolType::Halfblocks || body.width == 0 || body.height == 0
        {
            return GraphicDraw::Fallback;
        }
        let frame_version = self.frame_version;
        let font = effective_cell_size(picker);
        let size = {
            let image = self.current_image();
            fit_cell_size(
                image.width(),
                image.height(),
                font,
                Size::new(body.width, body.height),
            )
        };
        if size.width == 0 || size.height == 0 {
            return GraphicDraw::Fallback;
        }
        let current = self.graphic.as_ref().is_some_and(|graphic| {
            graphic.frame_version == frame_version
                && graphic.background == background
                && graphic.size == size
        });
        if !current {
            let image = self.current_image().clone();
            let kind = match picker.protocol_type() {
                ProtocolType::Kitty => {
                    let previous_id = self.active_kitty_id;
                    let id = match previous_id {
                        Some(1) => 2,
                        Some(_) => 1,
                        None => KITTY_IMAGE_IDS[0],
                    };
                    match KittyGraphic::new(&image, font, size, id, previous_id, background) {
                        Ok(kitty) => {
                            self.active_kitty_id = Some(id);
                            GraphicKind::Kitty(kitty)
                        }
                        Err(_) => return GraphicDraw::Fallback,
                    }
                }
                _ => {
                    let resize = Resize::Fit(Some(FilterType::Lanczos3));
                    let mut picker = picker.clone();
                    if picker.font_size() != font {
                        #[allow(deprecated)]
                        let mut adjusted = Picker::from_fontsize(font);
                        adjusted.set_protocol_type(picker.protocol_type());
                        adjusted.set_background_color(Rgba([
                            background[0],
                            background[1],
                            background[2],
                            255,
                        ]));
                        picker = adjusted;
                    }
                    let mut protocol = picker.new_resize_protocol(image);
                    protocol.resize_encode(&resize, Rect::new(0, 0, size.width, size.height));
                    if protocol
                        .last_encoding_result()
                        .is_some_and(|result| result.is_err())
                    {
                        return GraphicDraw::Fallback;
                    }
                    GraphicKind::Protocol(protocol)
                }
            };
            self.graphic = Some(GraphicState {
                frame_version,
                background,
                size,
                kind,
            });
        }
        let left = body.x + body.width.saturating_sub(size.width) / 2;
        let top = body.y + body.height.saturating_sub(size.height) / 2;
        let rect = Rect {
            x: left,
            y: top,
            width: size.width.min(body.width),
            height: size.height.min(body.height),
        };
        let graphic = self.graphic.as_mut().expect("graphics state was prepared");
        match &mut graphic.kind {
            GraphicKind::Kitty(kitty) => {
                kitty.render(rect, buf);
                GraphicDraw::Kitty
            }
            GraphicKind::Protocol(protocol) => {
                protocol.render(rect, buf);
                GraphicDraw::Immediate
            }
        }
    }

    /// Drop the cached protocol so the next render transmits the image again.
    /// Used when switching tabs, where another image may have reused the id.
    pub fn invalidate_graphic(&mut self) {
        self.graphic = None;
        self.active_kitty_id = None;
    }
}

impl FrameSource {
    fn current(&self) -> &DynamicImage {
        match self {
            FrameSource::Static(image) => image,
            FrameSource::Gif { current, .. } => current,
        }
    }
}

/// Cell size in device pixels. The terminal's cell-size reply is normally
/// already in pixels, but on Retina screens some terminals report logical
/// points; the window's pixel size divided by its columns/rows catches that
/// while never shrinking a physical reply.
fn effective_cell_size(picker: &Picker) -> (u16, u16) {
    let (mut width, mut height) = picker.font_size();
    if let Ok(window) = ratatui::crossterm::terminal::window_size()
        && window.columns > 0
        && window.rows > 0
        && window.width > 0
        && window.height > 0
    {
        let cell_width = window.width / window.columns;
        let cell_height = window.height / window.rows;
        width = width.max(cell_width);
        height = height.max(cell_height);
    }
    (width.max(1), height.max(1))
}

fn decoder_limits() -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_ALLOC_BYTES);
    limits
}

fn open_gif_frames(bytes: Vec<u8>) -> Result<Frames<'static>> {
    let mut decoder = GifDecoder::new(Cursor::new(bytes)).context("cannot decode image")?;
    decoder
        .set_limits(decoder_limits())
        .context("cannot decode image")?;
    Ok(decoder.into_frames())
}

fn load_gif(bytes: Arc<Vec<u8>>) -> Result<FrameSource> {
    let mut frames = open_gif_frames(bytes.as_ref().clone())?;
    let Some(first) = frames.next() else {
        bail!("image has no frames");
    };
    let first = first.context("cannot decode image")?;
    let first_delay = frame_delay(first.delay());
    let first_image = DynamicImage::ImageRgba8(first.into_buffer());

    // Check for a second frame up front so single-frame GIFs stay static,
    // while the remaining frames are streamed as the animation advances.
    match frames.next() {
        Some(Ok(second)) => {
            let delay = frame_delay(second.delay());
            let pending = PreviewFrame {
                image: DynamicImage::ImageRgba8(second.into_buffer()),
                delay,
            };
            Ok(FrameSource::Gif {
                bytes,
                frames: Some(frames),
                pending: Some(pending),
                current: first_image,
                delay: first_delay,
            })
        }
        Some(Err(err)) => Err(anyhow::Error::new(err).context("cannot decode image")),
        None => Ok(FrameSource::Static(first_image)),
    }
}

/// GIF delays are stored in hundredths of a second. Browsers treat missing or
/// near-zero delays as 100 ms, and very fast frames become unreadable.
fn frame_delay(delay: image::Delay) -> Duration {
    let (numerator, denominator) = delay.numer_denom_ms();
    let millis = u64::from(numerator) / u64::from(denominator.max(1));
    let millis = if millis <= 10 { 100 } else { millis };
    Duration::from_millis(millis)
}

/// Cell size for an image fit into `available` cells at the terminal's font
/// size, matching `ratatui_image::Resize::Fit` (without upscaling).
fn fit_cell_size(
    width: u32,
    height: u32,
    (cell_width, cell_height): (u16, u16),
    available: Size,
) -> Size {
    if width == 0 || height == 0 || cell_width == 0 || cell_height == 0 {
        return Size::new(0, 0);
    }
    let max_width = u32::from(available.width) * u32::from(cell_width);
    let max_height = u32::from(available.height) * u32::from(cell_height);
    let (pixel_width, pixel_height) = fit_size(
        width,
        height,
        max_width.min(width).max(1),
        max_height.min(height).max(1),
    );
    Size::new(
        pixel_width.div_ceil(u32::from(cell_width)) as u16,
        pixel_height.div_ceil(u32::from(cell_height)) as u16,
    )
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

    fn write_gif(path: &Path, colors: &[Rgba<u8>]) {
        let file = std::fs::File::create(path).expect("create gif");
        let mut encoder = image::codecs::gif::GifEncoder::new(file);
        let frames = colors.iter().map(|&color| {
            image::Frame::from_parts(
                RgbaImage::from_pixel(2, 2, color),
                0,
                0,
                image::Delay::from_numer_denom_ms(100, 1),
            )
        });
        encoder.encode_frames(frames).expect("encode gif");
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
    fn fit_cell_size_uses_the_terminal_font_size_without_upscaling() {
        assert_eq!(
            fit_cell_size(1000, 500, (10, 20), Size::new(40, 20)),
            Size::new(40, 10)
        );
        assert_eq!(
            fit_cell_size(40, 20, (10, 20), Size::new(80, 40)),
            Size::new(4, 1)
        );
    }

    #[test]
    fn loading_a_png_reports_its_size_and_scales_for_the_area() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_png(&dir.path().join("logo.png"), 40, 20);

        let mut preview = ImagePreview::load(dir.path(), "logo.png").expect("preview");
        assert_eq!(preview.source_size(), (40, 20));
        assert!(!preview.is_gif());
        assert!(!preview.is_animated());
        assert_eq!(preview.fit(10, 10).dimensions(), (10, 5));

        // The cache is reused for the same area and rebuilt when it changes.
        assert_eq!(preview.fit(10, 10).dimensions(), (10, 5));
        assert_eq!(preview.fit(4, 4).dimensions(), (4, 2));
        assert!(preview.next_frame_in(Instant::now()).is_none());
    }

    #[test]
    fn animated_gifs_decode_their_frames_and_advance_on_delay() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_gif(
            &dir.path().join("anim.gif"),
            &[Rgba([255, 0, 0, 255]), Rgba([0, 255, 0, 255])],
        );

        let mut preview = ImagePreview::load(dir.path(), "anim.gif").expect("preview");
        assert!(preview.is_gif());
        assert!(preview.is_animated());
        assert_eq!(preview.current_frame().get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert!(preview.next_frame_in(Instant::now()).is_some());

        let due = preview.next_frame_at;
        assert!(!preview.advance(due - Duration::from_millis(1)));
        assert!(preview.advance(due));
        assert_eq!(preview.current_frame().get_pixel(0, 0).0, [0, 255, 0, 255]);
        assert_eq!(preview.fit(2, 1).get_pixel(0, 0).0, [0, 255, 0, 255]);

        let due = preview.next_frame_at;
        assert!(preview.advance(due));
        assert_eq!(preview.current_frame().get_pixel(0, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn single_frame_gifs_stay_static() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_gif(&dir.path().join("still.gif"), &[Rgba([10, 20, 30, 255])]);

        let preview = ImagePreview::load(dir.path(), "still.gif").expect("preview");
        assert!(preview.is_gif());
        assert!(!preview.is_animated());
        assert!(preview.next_frame_in(Instant::now()).is_none());
    }

    #[test]
    fn kitty_rendering_uses_the_current_frame() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_gif(
            &dir.path().join("anim.gif"),
            &[Rgba([255, 0, 0, 255]), Rgba([0, 255, 0, 255])],
        );
        let mut preview = ImagePreview::load(dir.path(), "anim.gif").expect("preview");
        #[allow(deprecated)]
        let mut picker = Picker::from_fontsize((10, 20));
        picker.set_protocol_type(ProtocolType::Kitty);
        let body = Rect::new(0, 0, 40, 20);
        let mut buffer = Buffer::empty(body);
        assert!(matches!(
            preview.draw_graphic(&picker, body, &mut buffer, [0, 0, 0]),
            GraphicDraw::Kitty
        ));
        assert_eq!(preview.graphic.as_ref().expect("graphic").frame_version, 0);
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol().contains("_Gq=2,i=1")
                && cell.symbol().contains("c=")
                && cell.symbol().contains("C=1")
        }));
        let due = preview.next_frame_at;
        assert!(preview.advance(due));
        let mut buffer = Buffer::empty(body);
        assert!(matches!(
            preview.draw_graphic(&picker, body, &mut buffer, [0, 0, 0]),
            GraphicDraw::Kitty
        ));
        assert_eq!(preview.graphic.as_ref().expect("graphic").frame_version, 1);
        assert!(buffer.content().iter().any(|cell| {
            cell.symbol().contains("_Gq=2,i=2")
                && cell.symbol().contains("c=")
                && cell.symbol().contains("C=1")
        }));
    }

    #[test]
    fn non_image_data_fails_with_a_readable_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("broken.png"), b"not a png").expect("file");

        let err = ImagePreview::load(dir.path(), "broken.png").expect_err("error");
        assert!(format!("{err:#}").contains("image"));
    }
}
