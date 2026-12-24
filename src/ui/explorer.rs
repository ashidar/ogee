//! Explorer view for browsing the working tree.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, ExplorerAction, Focus};
use crate::ui::{pad_spans, right_align, span_width, theme::Theme};

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.list_view_height = 0;
    app.hits.explorer_rows.clear();
    app.hits.explorer_actions.clear();

    let rows = Layout::vertical([
        Constraint::Length(1), // header
        Constraint::Min(1),    // tree
    ])
    .split(area);
    draw_header(frame, rows[0], &theme, app);

    let body = rows[1];
    if body.height == 0 || body.width == 0 {
        app.explorer.set_view_height(0);
        return;
    }

    app.explorer.set_view_height(body.height as usize);

    let height = body.height as usize;
    let width = body.width as usize;
    let start = app.explorer.offset.min(app.explorer.visible.len());
    let end = (start + height).min(app.explorer.visible.len());
    let mut lines = Vec::with_capacity(end.saturating_sub(start));

    for (index, entry) in app.explorer.visible[start..end].iter().enumerate() {
        let index = start + index;
        let selected = app.focus == Focus::Changes && index == app.explorer.selected;
        let hovered = app.hover_explorer == Some(index);
        let y = body.y + (index - start) as u16;

        let (icon, icon_color) = if entry.is_dir {
            let glyph = if app.explorer.is_expanded(&entry.path) {
                "▾"
            } else {
                "▸"
            };
            (glyph, theme.dim)
        } else {
            let (glyph, color) = crate::ui::file_icons::file_icon(&entry.name, app.config.icons);
            (glyph, color.map_or(theme.dim, |color| theme.icon(color)))
        };
        // Actions only appear while the pointer is over the row, so the tree
        // itself stays uncluttered. Folders offer expand-all, rename and
        // delete; files only rename and delete (clicking a file opens it).
        let mut actions = if hovered {
            if entry.is_dir {
                vec![
                    ExplorerAction::ExpandAll,
                    ExplorerAction::CollapseAll,
                    ExplorerAction::CopyName,
                    ExplorerAction::Rename,
                    ExplorerAction::Delete,
                ]
            } else {
                vec![
                    ExplorerAction::CopyName,
                    ExplorerAction::Rename,
                    ExplorerAction::Delete,
                ]
            }
        } else {
            Vec::new()
        };
        let action_width = actions.len() * 2;
        let prefix_width = 2 + entry.depth * 2 + 2;
        // Deep rows in a narrow sidebar have no room left for actions; skipping
        // them keeps the hit targets aligned with what is actually drawn.
        if prefix_width + action_width + 1 > width {
            actions.clear();
        }
        let action_width = actions.len() * 2;
        let name = if actions.is_empty() {
            entry.name.clone()
        } else {
            fit_name(
                &entry.name,
                width.saturating_sub(prefix_width + action_width + 1),
            )
        };
        let mut spans = vec![
            Span::raw(" ".repeat(2 + entry.depth * 2)),
            Span::styled(format!("{icon} "), Style::default().fg(icon_color)),
            Span::styled(name, Style::default().fg(theme.text)),
        ];

        let padding = width.saturating_sub(span_width(&spans) + action_width + 1);
        spans.push(Span::raw(" ".repeat(padding)));

        let action_start = width.saturating_sub(action_width + 1);
        for (offset, action) in actions.iter().enumerate() {
            let style = if app.hover_explorer_action == Some((index, *action)) {
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(theme.dim)
            };
            spans.push(Span::styled(format!("{} ", action.glyph()), style));
            let rect = Rect {
                x: body.x + (action_start + offset * 2) as u16,
                y,
                width: 2,
                height: 1,
            };
            app.hits.explorer_actions.push((rect, index, *action));
        }
        if !actions.is_empty() {
            spans.push(Span::raw(" "));
        } else {
            pad_spans(&mut spans, width, Style::default());
        }

        let mut line = Line::from(spans);
        if selected {
            let background = if app.focus == Focus::Changes {
                theme.selection
            } else {
                theme.inactive_selection
            };
            line = line.style(Style::default().bg(background).fg(theme.selection_text));
        } else if hovered {
            line = line.style(Style::default().bg(theme.hover));
        }
        lines.push(line);

        app.hits.explorer_rows.push((
            Rect {
                x: body.x,
                y,
                width: body.width,
                height: 1,
            },
            index,
        ));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.sidebar_bg)),
        body,
    );
}

/// Shorten `text` to fit `max` columns, ending in an ellipsis when clipped.
fn fit_name(text: &str, max: usize) -> String {
    if UnicodeWidthStr::width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        if used + width + 1 > max {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

fn draw_header(frame: &mut Frame, area: Rect, theme: &Theme, app: &App) {
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            "EXPLORER",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];
    right_align(
        &mut spans,
        area.width as usize,
        format!("{} ", app.explorer.visible.len()),
        Style::default().fg(theme.dim),
    );
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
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

    fn screen_text(terminal: &Terminal<TestBackend>, area: Rect) -> String {
        let buffer = terminal.backend().buffer();
        let mut text = String::new();
        for y in area.y..area.bottom() {
            for x in area.x..area.right() {
                text.push_str(buffer[ratatui::layout::Position::new(x, y)].symbol());
            }
        }
        text
    }

    #[test]
    fn hovering_a_file_shows_copy_rename_and_delete_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = app_for(dir.path());
        app.hover_explorer = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "a.txt");

        let area = Rect::new(0, 0, 40, 8);
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        let text = screen_text(&terminal, area);
        assert!(text.contains('⧉'));
        assert!(text.contains('✎'));
        assert!(text.contains('✕'));
        assert!(!text.contains('⊞'));
        assert!(!text.contains('⊟'));
        assert_eq!(app.hits.explorer_actions.len(), 3);
        assert_eq!(app.hits.explorer_actions[0].2, ExplorerAction::CopyName);
        assert_eq!(app.hits.explorer_actions[1].2, ExplorerAction::Rename);
        assert_eq!(app.hits.explorer_actions[2].2, ExplorerAction::Delete);
    }

    #[test]
    fn hovering_a_folder_also_shows_expand_and_collapse_all() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        let mut app = app_for(dir.path());
        app.hover_explorer = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "src");

        let area = Rect::new(0, 0, 40, 8);
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        let text = screen_text(&terminal, area);
        assert!(text.contains('⊞'));
        assert!(text.contains('⊟'));
        assert!(text.contains('⧉'));
        assert!(text.contains('✎'));
        assert!(text.contains('✕'));
        assert_eq!(app.hits.explorer_actions.len(), 5);
        assert_eq!(app.hits.explorer_actions[0].2, ExplorerAction::ExpandAll);
        assert_eq!(app.hits.explorer_actions[1].2, ExplorerAction::CollapseAll);
    }

    #[test]
    fn long_names_are_clipped_to_make_room_for_actions() {
        assert_eq!(fit_name("short.txt", 12), "short.txt");
        assert_eq!(fit_name("a-rather-long-file-name.txt", 10), "a-rather-…");
        assert_eq!(fit_name("anything", 0), "");
    }

    #[test]
    fn actions_are_skipped_when_the_sidebar_is_too_narrow() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        let mut app = app_for(dir.path());
        app.hover_explorer = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "src");

        let area = Rect::new(0, 0, 12, 6);
        let mut terminal = Terminal::new(TestBackend::new(12, 6)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        assert!(app.hits.explorer_actions.is_empty());
        let text = screen_text(&terminal, area);
        assert!(text.contains("src"));
        assert!(!text.contains('⊞'));
    }

    #[test]
    fn rows_without_hover_stay_clean() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = app_for(dir.path());
        app.hover_explorer = None;

        let area = Rect::new(0, 0, 40, 8);
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        let text = screen_text(&terminal, area);
        assert!(!text.contains('✎'));
        assert!(!text.contains('✕'));
        assert!(app.hits.explorer_actions.is_empty());
    }
}
