//! Read-only image previews in the tabbed editor area.
//!
//! Each terminal cell is drawn as an upper-half block (`▀`): the foreground
//! colour is the top pixel and the background colour is the bottom pixel, so a
//! cell carries two pixels without any terminal graphics protocol.

use image::RgbaImage;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::App;
use crate::image_preview::{GraphicDraw, ImagePreview};
use crate::ui::{right_align, theme::Theme};

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let Some(index) = app.active_tab else {
        return;
    };
    let Some(preview) = app.tabs.get(index).and_then(|tab| tab.image.as_ref()) else {
        return;
    };

    let rows = Layout::vertical([
        Constraint::Length(1), // toolbar
        Constraint::Min(1),    // picture
    ])
    .split(area);
    draw_toolbar(frame, rows[0], &theme, preview);

    let body = rows[1];
    if body.width == 0 || body.height == 0 {
        return;
    }
    app.hits.diff = body;

    let background = rgb(theme.editor_bg);
    let mut picker = app.image_picker.clone();
    picker.set_background_color(image::Rgba([
        background[0],
        background[1],
        background[2],
        255,
    ]));
    frame.render_widget(
        ratatui::widgets::Block::default().style(Style::default().bg(theme.editor_bg)),
        body,
    );
    let graphics_overlay_open =
        app.palette.is_some() || app.overlay.is_some() || app.confirm.is_some();
    if graphics_overlay_open
        && picker.protocol_type() != ratatui_image::picker::ProtocolType::Halfblocks
    {
        return;
    }
    let Some(preview) = app.tabs.get_mut(index).and_then(|tab| tab.image.as_mut()) else {
        return;
    };
    match preview.draw_graphic(&picker, body, frame.buffer_mut(), background) {
        GraphicDraw::Kitty => {
            app.drawn_kitty_image = true;
            return;
        }
        GraphicDraw::Immediate => return,
        GraphicDraw::Fallback => {}
    }

    let pixels = preview.fit(body.width, body.height);
    let lines = render_pixels(pixels, body, background, &theme);
    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.editor_bg)),
        body,
    );
}

fn draw_toolbar(frame: &mut Frame, area: Rect, theme: &Theme, preview: &ImagePreview) {
    let mut spans = vec![
        Span::raw("  "),
        Span::styled(preview.path.clone(), Style::default().fg(theme.text)),
    ];
    let (width, height) = preview.source_size();
    let details = if preview.is_gif() {
        format!("{width}×{height}   GIF   image preview   ")
    } else {
        format!("{width}×{height}   image preview   ")
    };
    right_align(
        &mut spans,
        area.width as usize,
        details,
        Style::default().fg(theme.dim),
    );
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.editor_bg)),
        area,
    );
}

/// Turn the scaled pixels into one half-block line per terminal row, centred in
/// `body` and padded with the editor background.
fn render_pixels(
    pixels: &RgbaImage,
    body: Rect,
    background: [u8; 3],
    theme: &Theme,
) -> Vec<Line<'static>> {
    let columns = body.width as usize;
    let rows = body.height as usize;
    let pixel_width = pixels.width() as usize;
    let pixel_height = pixels.height() as usize;
    let image_rows = pixel_height.div_ceil(2);
    let left = columns.saturating_sub(pixel_width) / 2;
    let top = rows.saturating_sub(image_rows) / 2;
    let blank = Style::default().bg(theme.editor_bg);

    let mut lines = Vec::with_capacity(rows);
    for _ in 0..top {
        lines.push(Line::from(Span::styled(" ".repeat(columns), blank)));
    }

    for row in 0..image_rows {
        let mut spans = Vec::with_capacity(pixel_width + 2);
        if left > 0 {
            spans.push(Span::styled(" ".repeat(left), blank));
        }

        let top_y = (row * 2) as u32;
        let bottom_y = top_y + 1;
        let has_bottom = (bottom_y as usize) < pixel_height;
        let mut start = 0usize;
        let mut run = (
            pixel(pixels, 0, top_y, background),
            if has_bottom {
                pixel(pixels, 0, bottom_y, background)
            } else {
                background
            },
        );
        for x in 1..pixel_width {
            let top = pixel(pixels, x as u32, top_y, background);
            let bottom = if has_bottom {
                pixel(pixels, x as u32, bottom_y, background)
            } else {
                background
            };
            if (top, bottom) != run {
                spans.push(block_span(x - start, run));
                start = x;
                run = (top, bottom);
            }
        }
        if pixel_width > 0 {
            spans.push(block_span(pixel_width - start, run));
        }

        let used = left + pixel_width;
        if used < columns {
            spans.push(Span::styled(" ".repeat(columns - used), blank));
        }
        lines.push(Line::from(spans));
    }

    while lines.len() < rows {
        lines.push(Line::from(Span::styled(" ".repeat(columns), blank)));
    }
    lines
}

fn block_span(columns: usize, (foreground, background): ([u8; 3], [u8; 3])) -> Span<'static> {
    Span::styled(
        "▀".repeat(columns),
        Style::default()
            .fg(Color::Rgb(foreground[0], foreground[1], foreground[2]))
            .bg(Color::Rgb(background[0], background[1], background[2])),
    )
}

/// Composite one pixel over the editor background so transparent images do not
/// punch holes in the preview.
fn pixel(image: &RgbaImage, x: u32, y: u32, background: [u8; 3]) -> [u8; 3] {
    let pixel = image.get_pixel(x, y).0;
    let alpha = u16::from(pixel[3]);
    let blend = |channel: u8, behind: u8| {
        ((u16::from(channel) * alpha + u16::from(behind) * (255 - alpha)) / 255) as u8
    };
    [
        blend(pixel[0], background[0]),
        blend(pixel[1], background[1]),
        blend(pixel[2], background[2]),
    ]
}

/// Approximate RGB for a theme colour. Named colours only appear with the
/// terminal palette; images with transparency fall back to black behind them.
fn rgb(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(red, green, blue) => [red, green, blue],
        Color::Black => [0, 0, 0],
        Color::Red => [128, 0, 0],
        Color::Green => [0, 128, 0],
        Color::Yellow => [128, 128, 0],
        Color::Blue => [0, 0, 128],
        Color::Magenta => [128, 0, 128],
        Color::Cyan => [0, 128, 128],
        Color::Gray => [192, 192, 192],
        Color::DarkGray => [128, 128, 128],
        Color::LightRed => [255, 0, 0],
        Color::LightGreen => [0, 255, 0],
        Color::LightYellow => [255, 255, 0],
        Color::LightBlue => [0, 0, 255],
        Color::LightMagenta => [255, 0, 255],
        Color::LightCyan => [0, 255, 255],
        Color::White => [255, 255, 255],
        _ => [0, 0, 0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeKind;
    use image::Rgba;

    #[test]
    fn half_blocks_carry_both_pixel_colours() {
        let pixels = RgbaImage::from_pixel(2, 2, Rgba([10, 20, 30, 255]));
        let theme = Theme::for_kind(ThemeKind::DARK);
        let lines = render_pixels(&pixels, Rect::new(0, 0, 2, 1), [0, 0, 0], &theme);

        assert_eq!(lines.len(), 1);
        let content: String = lines[0]
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(content, "▀▀");
        assert_eq!(lines[0].spans[0].style.fg, Some(Color::Rgb(10, 20, 30)));
        assert_eq!(lines[0].spans[0].style.bg, Some(Color::Rgb(10, 20, 30)));
    }

    #[test]
    fn a_narrow_image_is_centred_in_the_editor_area() {
        let pixels = RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255]));
        let theme = Theme::for_kind(ThemeKind::DARK);
        let lines = render_pixels(&pixels, Rect::new(0, 0, 4, 1), [0, 0, 0], &theme);

        let content: String = lines[0]
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert_eq!(content, " ▀▀ ");
        assert_eq!(lines[0].spans.len(), 3);
    }

    #[test]
    fn transparency_is_composited_over_the_background() {
        let pixels = RgbaImage::from_pixel(1, 1, Rgba([255, 255, 255, 0]));
        assert_eq!(pixel(&pixels, 0, 0, [30, 40, 50]), [30, 40, 50]);

        let half = RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 128]));
        let blended = pixel(&half, 0, 0, [0, 0, 0]);
        assert!(blended[0] > 120 && blended[0] < 140);
    }

    #[test]
    fn the_preview_draws_half_blocks_in_the_editor_area() {
        use crate::app::{Tab, TabKind};
        use crate::config::Config;
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        RgbaImage::from_pixel(4, 4, Rgba([250, 40, 10, 255]))
            .save(dir.path().join("shot.png"))
            .expect("png");
        let repo = crate::git::Repo::plain(dir.path()).expect("plain repo");
        let config = Config {
            watch: false,
            ..Config::default()
        };
        let mut app = App::new(repo, config).expect("app");
        let preview = ImagePreview::load(dir.path(), "shot.png").expect("preview");
        app.tabs.push(Tab {
            kind: TabKind::Image {
                path: "shot.png".to_string(),
            },
            preview: false,
            file: None,
            image: Some(preview),
        });
        app.active_tab = Some(0);

        let area = Rect::new(0, 0, 24, 8);
        let mut terminal = Terminal::new(TestBackend::new(24, 8)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        let buffer = terminal.backend().buffer();
        let mut blocks = 0;
        for y in 1..8 {
            for x in 0..24 {
                if buffer[ratatui::layout::Position::new(x, y)].symbol() == "▀" {
                    blocks += 1;
                }
            }
        }
        assert!(blocks > 0);
    }
}
