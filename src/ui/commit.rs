//! The commit area: a framed message field that grows with its content, and a
//! compact ✓ / ▾ button group underneath.

use ratatui::Frame;
use ratatui::layout::{Alignment, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, CommitAction};
use crate::ui::pad_spans;
use crate::ui::theme::Theme;

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    if area.height < 4 || area.width < 10 {
        return;
    }

    let input_height = area.height.saturating_sub(1);
    let input = Rect {
        height: input_height,
        ..area
    };
    let buttons = Rect {
        y: area.y + input_height,
        height: 1,
        ..area
    };
    app.hits.commit_input = input;
    render_input(frame, input, app, &theme);

    // Compact split button, right aligned on the button row.
    let group_width = 8u16.min(buttons.width);
    let group_x = buttons.x + buttons.width.saturating_sub(group_width);
    let primary_width = group_width.min(4);
    let chevron_width = group_width.saturating_sub(primary_width);
    let primary = Rect {
        x: group_x,
        y: buttons.y,
        width: primary_width,
        height: 1,
    };
    let chevron = Rect {
        x: group_x + primary_width,
        y: buttons.y,
        width: chevron_width,
        height: 1,
    };
    app.hits.commit_button = primary;
    app.hits.commit_chevron = chevron;

    let commit_enabled = !app.staged.is_empty() || app.amend;
    let options_enabled = app.status.branch.oid.is_some();
    draw_button(
        frame,
        primary,
        "✓",
        commit_enabled,
        app.hover_commit == Some(CommitAction::Commit),
        &theme,
    );
    draw_button(
        frame,
        chevron,
        "▾",
        options_enabled,
        app.hover_commit == Some(CommitAction::Options),
        &theme,
    );
}

fn render_input(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let background = if app.editing {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    let border = if app.editing {
        theme.accent
    } else if app.hover_commit_input {
        theme.border_hover
    } else {
        theme.panel_border
    };
    let content = if app.editing {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(theme.accent));
        let inner = block.inner(area);
        frame.render_widget(block, area);
        inner
    } else {
        frame.render_widget(
            Block::default()
                .borders(Borders::BOTTOM)
                .border_style(Style::default().fg(border)),
            area,
        );
        Rect {
            x: area.x,
            y: area.y + 1,
            width: area.width,
            height: area.height.saturating_sub(2),
        }
    };
    if content.width < 3 || content.height == 0 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        content,
    );

    let inner = Rect {
        x: content.x + 1,
        width: content.width.saturating_sub(2),
        ..content
    };

    if app.message.is_empty() && !app.editing {
        let placeholder = placeholder(app, inner.width as usize);
        let mut spans = vec![Span::styled(
            placeholder,
            Style::default()
                .fg(theme.dim)
                .add_modifier(Modifier::ITALIC),
        )];
        pad_spans(&mut spans, inner.width as usize, Style::default());
        frame.render_widget(
            Paragraph::new(Line::from(spans)),
            Rect { height: 1, ..inner },
        );
        return;
    }

    let (lines, (cursor_row, cursor_column)) = app.message.layout(inner.width as usize);
    let visible = inner.height as usize;
    let offset = if cursor_row >= visible {
        cursor_row + 1 - visible
    } else {
        0
    };
    let offset = offset.min(lines.len().saturating_sub(visible));

    let rendered: Vec<Line> = lines
        .iter()
        .skip(offset)
        .take(visible)
        .map(|line| {
            Line::from(Span::styled(
                line.iter().collect::<String>(),
                Style::default().fg(theme.text),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(rendered), inner);

    if app.editing && app.confirm.is_none() {
        let row = cursor_row.saturating_sub(offset);
        if row < visible {
            let column = cursor_column.min(inner.width.saturating_sub(1) as usize);
            frame.set_cursor_position(Position::new(inner.x + column as u16, inner.y + row as u16));
        }
        if app.message.is_empty() && inner.width > 12 {
            frame.render_widget(
                Paragraph::new(Span::styled("↵ commit", Style::default().fg(theme.dim)))
                    .alignment(Alignment::Right),
                Rect { height: 1, ..inner },
            );
        }
    }
}

fn draw_button(
    frame: &mut Frame,
    rect: Rect,
    label: &str,
    enabled: bool,
    hovered: bool,
    theme: &Theme,
) {
    if rect.width == 0 || rect.height == 0 {
        return;
    }

    let background = if !enabled {
        theme.inactive_selection
    } else if hovered {
        theme.accent_hover
    } else {
        theme.accent
    };
    let foreground = if enabled {
        theme.selection_text
    } else {
        theme.dim
    };

    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        rect,
    );
    frame.render_widget(
        Paragraph::new(label).alignment(Alignment::Center).style(
            Style::default()
                .fg(foreground)
                .bg(background)
                .add_modifier(Modifier::BOLD),
        ),
        rect,
    );
}

pub fn render_options(frame: &mut Frame, sidebar: Rect, app: &mut App) {
    app.hits.commit_options.clear();
    if !app.commit_options_open {
        return;
    }

    let theme = app.theme.clone();
    let width = 22u16.min(sidebar.width.saturating_sub(2));
    let height = 4u16;
    if width < 12 {
        return;
    }

    let anchor = app.hits.commit_chevron;
    let mut x = anchor.x + anchor.width;
    x = x.saturating_sub(width);
    let mut y = anchor.y + 1;
    if y + height > sidebar.y + sidebar.height {
        y = anchor.y.saturating_sub(height);
    }
    let area = Rect {
        x,
        y,
        width,
        height,
    };

    frame.render_widget(Clear, area);
    let block = Block::bordered()
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    for (index, label) in ["Commit", "Commit (Amend)"].iter().enumerate() {
        let row = Rect {
            x: inner.x,
            y: inner.y + index as u16,
            width: inner.width,
            height: 1,
        };
        let mut spans = vec![
            Span::raw("  "),
            Span::styled(*label, Style::default().fg(theme.text)),
        ];
        pad_spans(&mut spans, row.width as usize, Style::default());

        let mut line = Line::from(spans);
        if index == app.commit_options_cursor {
            line = line.style(
                Style::default()
                    .bg(theme.selection)
                    .fg(theme.selection_text),
            );
        } else if app.hover_commit_option == Some(index) {
            line = line.style(Style::default().bg(theme.hover));
        }
        frame.render_widget(Paragraph::new(line), row);
        app.hits.commit_options.push((row, index));
    }
}

fn placeholder(app: &App, width: usize) -> String {
    if app.amend {
        return "Amend HEAD (Enter to commit)".to_string();
    }
    let branch = app.status.branch.head.as_deref();
    let candidates = [
        branch.map(|branch| format!("Message (Enter to commit on '{branch}')")),
        Some("Message (Enter to commit)".to_string()),
        Some("Message (Enter)".to_string()),
        Some("Message".to_string()),
    ];
    candidates
        .into_iter()
        .flatten()
        .find(|text| UnicodeWidthStr::width(text.as_str()) <= width)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn app_for(dir: &std::path::Path) -> App {
        let repo = crate::git::Repo::plain(dir).expect("plain repo");
        let config = Config {
            watch: false,
            ..Config::default()
        };
        App::new(repo, config).expect("app")
    }

    #[test]
    fn editing_shows_a_blue_border_without_moving_the_content() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = app_for(dir.path());
        let theme = app.theme.clone();

        let mut terminal = Terminal::new(TestBackend::new(40, 4)).expect("terminal");
        app.editing = true;
        terminal
            .draw(|frame| {
                let area = Rect::new(0, 0, 40, 4);
                frame.render_widget(
                    Block::default().style(Style::default().bg(theme.sidebar_bg)),
                    area,
                );
                render(frame, area, &mut app);
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        for (x, y) in [(0, 0), (39, 0), (0, 1), (39, 1), (0, 2), (39, 2)] {
            assert_eq!(
                buffer[Position::new(x, y)].fg,
                theme.accent,
                "editing border cell ({x}, {y})"
            );
            assert_eq!(
                buffer[Position::new(x, y)].bg,
                theme.sidebar_bg,
                "border background ({x}, {y})"
            );
        }
        assert_eq!(buffer[Position::new(1, 1)].bg, theme.input_bg_focus);

        app.editing = false;
        terminal
            .draw(|frame| {
                let area = Rect::new(0, 0, 40, 4);
                frame.render_widget(
                    Block::default().style(Style::default().bg(theme.sidebar_bg)),
                    area,
                );
                render(frame, area, &mut app);
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        // The content row is still at y=1; the idle field simply has no top or
        // side border.
        assert_eq!(buffer[Position::new(0, 0)].bg, theme.sidebar_bg);
        assert_eq!(buffer[Position::new(1, 1)].bg, theme.input_bg);
        assert_eq!(buffer[Position::new(20, 2)].fg, theme.panel_border);
        assert_ne!(buffer[Position::new(0, 0)].fg, theme.accent);
    }
}
