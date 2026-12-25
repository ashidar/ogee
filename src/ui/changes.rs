//! The left pane: commit input at the top, then staged and working-tree
//! changes with right-aligned status badges.

use crate::app::{App, ChangeAction, Focus, Group, SectionHeader};
use crate::ui::{pad_spans, right_align, span_width, theme::Theme};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

struct RowLayout {
    line: usize,
    item: usize,
    actions: Vec<(usize, ChangeAction)>,
}

pub fn render_header(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.hits.changes_header = area;
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            if app.changes_open { "▾ " } else { "▸ " },
            Style::default().fg(theme.dim),
        ),
        Span::styled(
            "CHANGES",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];
    right_align(
        &mut spans,
        area.width as usize,
        format!("{} ", app.staged.len() + app.changes.len()),
        Style::default().fg(theme.dim),
    );
    let mut line = Line::from(spans);
    if app.hover_section_header == Some(SectionHeader::Changes) {
        line = line.style(Style::default().bg(theme.hover));
    }
    frame.render_widget(Paragraph::new(line), area);
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.list_view_height = area.height as usize;
    app.hits.list = area;
    app.hits.rows.clear();
    app.hits.changes_actions.clear();

    if app.items.is_empty() {
        let mut spans = vec![
            Span::raw("  "),
            Span::styled(
                "No changes",
                Style::default()
                    .fg(theme.dim)
                    .add_modifier(Modifier::ITALIC),
            ),
        ];
        pad_spans(&mut spans, area.width as usize, Style::default());
        frame.render_widget(Paragraph::new(Line::from(spans)), area);
        app.list_offset = 0;
        return;
    }

    let width = area.width as usize;
    let mut lines: Vec<Line> = Vec::new();
    let mut row_lines: Vec<RowLayout> = Vec::new();
    let mut selected_line = 0usize;
    let mut item_index = 0usize;

    for group in [Group::Staged, Group::Changes] {
        let changes = app.list(group);
        if changes.is_empty() {
            continue;
        }
        lines.push(group_header(group, changes.len(), width, &theme));

        for change in changes {
            let selected = item_index == app.cursor;
            if selected {
                selected_line = lines.len();
            }
            let hovered = app.hover_item == Some(item_index);
            let hover_action = app
                .hover_change_action
                .filter(|(index, _)| *index == item_index)
                .map(|(_, action)| action);
            let (line, actions) = file_row(
                change,
                group,
                selected,
                hovered,
                hover_action,
                width,
                &theme,
                app.focus,
            );
            row_lines.push(RowLayout {
                line: lines.len(),
                item: item_index,
                actions,
            });
            lines.push(line);
            item_index += 1;
        }
    }

    let height = area.height as usize;
    if height > 0 {
        if selected_line < app.list_offset {
            app.list_offset = selected_line;
        } else if selected_line >= app.list_offset + height {
            app.list_offset = selected_line + 1 - height;
        }
        let max_offset = lines.len().saturating_sub(height);
        app.list_offset = app.list_offset.min(max_offset);
    }

    for row in row_lines {
        if row.line < app.list_offset || row.line >= app.list_offset + height.max(1) {
            continue;
        }
        let y = area.y + (row.line - app.list_offset) as u16;
        if y < area.y + area.height {
            app.hits.rows.push((
                Rect {
                    x: area.x,
                    y,
                    width: area.width,
                    height: 1,
                },
                row.item,
            ));
            for (offset, action) in row.actions {
                app.hits.changes_actions.push((
                    Rect {
                        x: area.x + offset as u16,
                        y,
                        width: 2,
                        height: 1,
                    },
                    row.item,
                    action,
                ));
            }
        }
    }

    frame.render_widget(
        Paragraph::new(lines).scroll((clamp_u16(app.list_offset), 0)),
        area,
    );
}

fn group_header(group: Group, count: usize, width: usize, theme: &Theme) -> Line<'static> {
    let mut spans = vec![
        Span::raw("  "),
        Span::styled(
            "▾ ",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            group.title(),
            Style::default().fg(theme.text).add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!(" {count} "),
            Style::default().fg(theme.text).bg(Color::Rgb(70, 70, 70)),
        ),
    ];
    let actions = match group {
        Group::Staged => "− ",
        Group::Changes => "+   ↶ ",
    };
    right_align(&mut spans, width, actions, Style::default().fg(theme.dim));
    Line::from(spans)
}

#[allow(clippy::too_many_arguments)]
fn file_row(
    change: &crate::git::status::Change,
    group: Group,
    selected: bool,
    hovered: bool,
    hover_action: Option<ChangeAction>,
    width: usize,
    theme: &Theme,
    focus: Focus,
) -> (Line<'static>, Vec<(usize, ChangeAction)>) {
    let badge = change.badge(group.staged());
    let (name, dir) = split_path(&change.path);

    let mut spans = vec![
        Span::raw("   "),
        Span::styled(name, Style::default().fg(theme.text)),
    ];
    if !dir.is_empty() {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(dir, Style::default().fg(theme.dim)));
    }
    if let Some(original) = &change.orig_path {
        spans.push(Span::styled(
            format!("  ← {original}"),
            Style::default().fg(theme.dim),
        ));
    }

    let actions: Vec<(ChangeAction, &str)> = if hovered {
        match group {
            Group::Staged => vec![(ChangeAction::Unstage, "−")],
            Group::Changes => vec![(ChangeAction::Discard, "↶"), (ChangeAction::Stage, "+")],
        }
    } else {
        Vec::new()
    };
    let used = span_width(&spans);
    // Drop the hover actions when the row is already wider than the list: the
    // glyphs would be clipped, but their click targets would still sit on top
    // of the path text.
    let actions = if used + actions.len() * 2 + 2 > width {
        Vec::new()
    } else {
        actions
    };
    let action_width = actions.len() * 2;

    // Right-align the status letter, leaving room for hover actions.
    let padding = width.saturating_sub(used + action_width + 2);
    spans.push(Span::raw(" ".repeat(padding)));

    let action_start = width.saturating_sub(2 + action_width);
    let mut action_hits = Vec::new();
    for (index, (action, glyph)) in actions.into_iter().enumerate() {
        let style = if hover_action == Some(action) {
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(theme.dim)
        };
        action_hits.push((action_start + index * 2, action));
        spans.push(Span::styled(format!("{glyph} "), style));
    }

    spans.push(Span::styled(
        badge.to_string(),
        Style::default()
            .fg(theme.badge(badge))
            .add_modifier(Modifier::BOLD),
    ));
    spans.push(Span::raw(" "));

    let mut line = Line::from(spans);
    if selected {
        let background = if focus == Focus::Changes {
            theme.selection
        } else {
            theme.inactive_selection
        };
        line = line.style(Style::default().bg(background).fg(theme.selection_text));
    } else if hovered {
        line = line.style(Style::default().bg(theme.hover));
    }
    (line, action_hits)
}

fn split_path(path: &str) -> (String, String) {
    match path.rsplit_once('/') {
        Some((dir, name)) => (name.to_string(), dir.to_string()),
        None => (path.to_string(), String::new()),
    }
}

fn clamp_u16(value: usize) -> u16 {
    value.min(u16::MAX as usize) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeKind;
    use crate::git::status::{Change, Kind};

    fn change(path: &str) -> Change {
        Change {
            path: path.to_string(),
            orig_path: None,
            index: '.',
            worktree: 'M',
            kind: Kind::Normal,
            submodule: false,
        }
    }

    fn row_text(line: &Line<'static>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn hovering_an_unstaged_file_shows_discard_and_stage_actions() {
        let theme = Theme::for_kind(ThemeKind::DARK);
        let (line, actions) = file_row(
            &change("src/main.rs"),
            Group::Changes,
            false,
            true,
            None,
            50,
            &theme,
            Focus::Changes,
        );

        assert!(row_text(&line).contains("↶ +"));
        assert_eq!(
            actions,
            vec![(44, ChangeAction::Discard), (46, ChangeAction::Stage)]
        );
    }

    #[test]
    fn hovering_a_staged_file_shows_unstage_only() {
        let theme = Theme::for_kind(ThemeKind::DARK);
        let (line, actions) = file_row(
            &change("src/main.rs"),
            Group::Staged,
            false,
            true,
            None,
            50,
            &theme,
            Focus::Changes,
        );

        let text = row_text(&line);
        assert!(text.contains('−'));
        assert!(!text.contains('↶'));
        assert_eq!(actions, vec![(46, ChangeAction::Unstage)]);
    }

    #[test]
    fn actions_are_hidden_when_the_row_is_not_hovered() {
        let theme = Theme::for_kind(ThemeKind::DARK);
        let (line, actions) = file_row(
            &change("src/main.rs"),
            Group::Changes,
            false,
            false,
            None,
            50,
            &theme,
            Focus::Changes,
        );

        let text = row_text(&line);
        assert!(!text.contains('↶'));
        assert!(!text.contains('+'));
        assert!(actions.is_empty());
    }
}
