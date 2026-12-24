//! Transient feedback shown as a small floating pill in the bottom-right
//! corner. The permanent status bar is gone; this only appears when there is a
//! toast or a background sync in progress.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::App;

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    let (text, background, foreground) = if let Some(toast) = &app.toast {
        let background = if toast.error {
            Color::Rgb(163, 42, 42)
        } else {
            Color::Rgb(22, 90, 45)
        };
        // The toast pills are always dark, so keep their text light rather
        // than using `status_fg`, which is tuned for text on the accent.
        (
            toast.text.replace('\n', " "),
            background,
            Color::Rgb(255, 255, 255),
        )
    } else if let Some(job) = &app.sync {
        (
            format!("⇅ {}…", job.kind.present()),
            app.theme.inactive_selection,
            app.theme.text,
        )
    } else {
        return;
    };

    if area.width < 4 || area.height == 0 {
        return;
    }

    let desired = UnicodeWidthStr::width(text.as_str()) + 2;
    let width = desired.min(area.width.saturating_sub(1) as usize) as u16;
    let x = area.x + area.width - width - 1;
    let y = area.y + area.height - 1;
    let toast_area = Rect {
        x,
        y,
        width,
        height: 1,
    };

    frame.render_widget(
        Paragraph::new(Line::from(format!(" {text} ")))
            .style(Style::default().fg(foreground).bg(background)),
        toast_area,
    );
}

#[cfg(test)]
mod tests {
    use super::render;
    use crate::app::App;
    use crate::config::Config;
    use crate::git::Repo;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::style::Color;

    #[test]
    fn the_error_pill_keeps_light_text() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = Repo::plain(dir.path()).expect("repo");
        let mut app = App::new(repo, Config::default()).expect("app");
        app.set_error("boom".to_string());

        let mut terminal = Terminal::new(TestBackend::new(30, 3)).expect("terminal");
        terminal
            .draw(|frame| render(frame, frame.area(), &app))
            .expect("draw");

        // The pill is right-aligned on the bottom row: " boom ".
        let cell = &terminal.backend().buffer()[(24, 2)];
        assert_eq!(cell.symbol(), "b");
        assert_eq!(cell.fg, Color::Rgb(255, 255, 255));
        assert_eq!(cell.bg, Color::Rgb(163, 42, 42));
    }
}
