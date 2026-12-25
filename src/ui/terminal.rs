//! Rendering for the integrated terminal.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::App;
use crate::ui::theme::Theme;

/// Header row above the terminal, in the same style as the editor tab strip.
pub fn render_header(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
    if area.width == 0 || area.height == 0 {
        return;
    }
    let icon = crate::ui::activity::terminal_icon(app.config.icons);
    let title = format!(" {icon} Terminal ");
    let title_width = (UnicodeWidthStr::width(title.as_str()) as u16 + 2).min(area.width);
    let tab = Rect {
        width: title_width,
        ..area
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            title,
            Style::default()
                .fg(theme.text)
                .bg(theme.editor_bg)
                .add_modifier(Modifier::BOLD),
        ))),
        tab,
    );
}

/// Sidebar shown beside the terminal, matching the other activities' panels.
pub fn render_sidebar(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
    if area.width == 0 || area.height == 0 {
        return;
    }
    let status = match app.terminal.as_ref() {
        Some(session) => match session.exited() {
            Some(status) => format!("Exited ({status})"),
            None => "Running".to_string(),
        },
        None => "Not started".to_string(),
    };
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let mut lines = vec![
        Line::from(Span::styled(
            " TERMINAL",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(" Status  ", Style::default().fg(theme.dim)),
            Span::styled(status, Style::default().fg(theme.text)),
        ]),
        Line::from(vec![
            Span::styled(" Shell   ", Style::default().fg(theme.dim)),
            Span::styled(shell, Style::default().fg(theme.text)),
        ]),
        Line::from(vec![
            Span::styled(" Folder  ", Style::default().fg(theme.dim)),
            Span::styled(
                app.repo.root().to_string_lossy().into_owned(),
                Style::default().fg(theme.text),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            " Keys",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled("  Ctrl+`", Style::default().fg(theme.accent)),
            Span::styled(" / ", Style::default().fg(theme.dim)),
            Span::styled("F12", Style::default().fg(theme.accent)),
            Span::styled("  toggle", Style::default().fg(theme.dim)),
        ]),
        Line::from(vec![Span::styled(
            "  Ctrl+Shift+E/F/G",
            Style::default().fg(theme.accent),
        )]),
        Line::from(Span::styled(
            "               switch activity",
            Style::default().fg(theme.dim),
        )),
        Line::from(vec![
            Span::styled("  Wheel", Style::default().fg(theme.accent)),
            Span::styled("  scroll history", Style::default().fg(theme.dim)),
        ]),
        Line::from(vec![
            Span::styled("  Enter", Style::default().fg(theme.accent)),
            Span::styled("  restart after exit", Style::default().fg(theme.dim)),
        ]),
    ];
    if app.terminal_error.is_some() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            " Failed to start the shell.",
            Style::default().fg(theme.removed_fg),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .style(Style::default().bg(theme.sidebar_bg))
            .wrap(Wrap { trim: false }),
        area,
    );
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    app.hits.terminal = area;
    app.resize_terminal(area.width, area.height);
    let theme = app.theme.clone();
    let base = Style::default().fg(theme.text).bg(theme.editor_bg);
    frame.render_widget(Block::default().style(base), area);
    if area.width == 0 || area.height == 0 {
        return;
    }

    let error = app.terminal_error.clone();
    let Some(session) = app.terminal.as_ref() else {
        let message = error.unwrap_or_else(|| "Terminal is not running".to_string());
        let lines = vec![
            Line::from(Span::styled(
                " TERMINAL",
                Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                format!(" {message}"),
                Style::default().fg(theme.removed_fg),
            )),
            Line::from(Span::styled(
                " Press Enter to try again",
                Style::default().fg(theme.dim),
            )),
        ];
        frame.render_widget(
            Paragraph::new(lines).style(base).wrap(Wrap { trim: false }),
            area,
        );
        return;
    };

    let exited = session.exited().map(str::to_string);
    render_screen(frame, area, session.screen(), &theme);

    if let Some(ref status) = exited {
        let row = Rect {
            y: area.y + area.height.saturating_sub(1),
            height: 1,
            ..area
        };
        let message = format!(" [terminal exited: {status} — press Enter to restart] ");
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                message,
                Style::default()
                    .fg(theme.editor_bg)
                    .bg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ))),
            row,
        );
    }

    let screen = session.screen();
    if exited.is_none()
        && screen.scrollback() == 0
        && !screen.hide_cursor()
        && app.palette.is_none()
        && app.overlay.is_none()
        && app.confirm.is_none()
    {
        let (row, col) = screen.cursor_position();
        if row < area.height && col < area.width {
            frame.set_cursor_position(Position::new(area.x + col, area.y + row));
        }
    }
}

fn render_screen(frame: &mut Frame, area: Rect, screen: &vt100::Screen, theme: &Theme) {
    let buffer = frame.buffer_mut();
    let base = Style::default().fg(theme.text).bg(theme.editor_bg);
    for y in 0..area.height {
        for x in 0..area.width {
            let cell = &mut buffer[(area.x + x, area.y + y)];
            cell.set_symbol(" ");
            cell.set_style(base);
        }
    }

    for row in 0..area.height {
        for col in 0..area.width {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let mut foreground = terminal_color(cell.fgcolor(), theme.text);
            let mut background = terminal_color(cell.bgcolor(), theme.editor_bg);
            if cell.inverse() {
                std::mem::swap(&mut foreground, &mut background);
            }
            let mut style = Style::default().fg(foreground).bg(background);
            if cell.bold() {
                style = style.add_modifier(Modifier::BOLD);
            }
            if cell.dim() {
                style = style.add_modifier(Modifier::DIM);
            }
            if cell.italic() {
                style = style.add_modifier(Modifier::ITALIC);
            }
            if cell.underline() {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            let symbol = if cell.contents().is_empty() {
                " "
            } else {
                cell.contents()
            };
            let target = &mut buffer[(area.x + col, area.y + row)];
            target.set_symbol(symbol);
            target.set_style(style);
        }
    }
}

fn terminal_color(color: vt100::Color, default: Color) -> Color {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(index) => Color::Indexed(index),
        vt100::Color::Rgb(red, green, blue) => Color::Rgb(red, green, blue),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Activity;
    use crate::config::ThemeKind;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    #[test]
    fn renders_ansi_colours_and_wide_cells() {
        let mut parser = vt100::Parser::new(
            std::num::NonZeroU16::new(2).unwrap(),
            std::num::NonZeroU16::new(8).unwrap(),
            10,
        );
        parser.process(b"\x1b[31mhi\x1b[0m \xe3\x81\x82");
        let theme = Theme::for_kind(ThemeKind::AYU);
        let mut terminal = Terminal::new(TestBackend::new(8, 2)).expect("terminal");
        terminal
            .draw(|frame| {
                render_screen(frame, Rect::new(0, 0, 8, 2), parser.screen(), &theme);
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "h");
        assert_eq!(buffer[(0, 0)].fg, Color::Indexed(1));
        assert_eq!(buffer[(3, 0)].symbol(), "あ");
        assert_eq!(buffer[(2, 0)].fg, theme.text);
    }

    #[test]
    fn terminal_activity_keeps_the_sidebar_and_gray_frame() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = crate::git::Repo::plain(dir.path()).expect("repo");
        let mut app = App::new(
            repo,
            crate::config::Config {
                watch: false,
                ..crate::config::Config::default()
            },
        )
        .expect("app");
        app.activity = Activity::Terminal;
        app.toast = None;
        let mut terminal = Terminal::new(TestBackend::new(90, 20)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let theme = app.theme.clone();
        // The terminal sidebar is visible with its title and sidebar colour.
        assert_eq!(
            buffer[(crate::app::ACTIVITY_WIDTH + 1, 3)].bg,
            theme.sidebar_bg
        );
        assert_eq!(buffer[(crate::app::ACTIVITY_WIDTH + 1, 1)].symbol(), "T");
        let divider_x = crate::app::ACTIVITY_WIDTH + 30;
        assert_eq!(buffer[(divider_x, 3)].symbol(), "│");
        let area = app.hits.terminal;
        assert_eq!(area.x, divider_x + 2);
        assert_eq!(area.width, 90 - divider_x - 3);
        assert_eq!(area.y, 3);
        // 20 rows minus the command bar, tab header, terminal frame and footer.
        assert_eq!(area.height, 20 - 1 - 1 - 2 - 1);
        // The main pane around the terminal keeps the gray frame.
        assert_eq!(buffer[(89, 1)].bg, theme.sidebar_bg);
        assert_eq!(buffer[(area.x - 1, 3)].bg, theme.sidebar_bg);
        assert_eq!(buffer[(89, 3)].bg, theme.sidebar_bg);
        assert_eq!(buffer[(area.x + 5, 2)].bg, theme.sidebar_bg);
        assert_eq!(buffer[(area.x + 5, 19)].bg, theme.sidebar_bg);
    }
}
