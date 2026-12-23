//! Centered overlays: confirmation dialogs, help and the raw git command log.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, Overlay, RenamePrompt};
use crate::ui::pad_spans;
use crate::ui::theme::Theme;

const HELP: &str = "\
og — keys

  j / k, Up / Down   move selection / diff cursor
  g / G              jump to first / last
  PgUp / PgDn        page up / down
  tab                changes → graph → diff → commit message
  space              stage / unstage file, hunk or selected lines
  v                  select a line range in the diff (space to apply)
  t                  toggle inline / side-by-side diff
  w                  toggle line wrapping
  [ / ]              adjust the side-by-side split
  d                  discard working tree changes (asks first)
  D                  discard all working tree changes
  s / u              stage all / unstage all
  c / A              write a commit message / amend HEAD
  enter              open file / resume editing / commit while editing
  ctrl+s             save the active file
  alt+enter          newline in the commit message
  up / down          move between message lines while editing
  ctrl+shift+e/f/g   Explorer / Search / Source Control
  ctrl+p             go to file
  ctrl+shift+p, F1   command palette (type > for commands)
  ctrl+g             go to line
  f / p / P          fetch / pull / push
  r                  refresh status
  L                  git command log
  ?                  this help
  q, Ctrl+Q          quit (asks to save unsaved files)
  Ctrl+C             force quit

  graph
  j / k              move through commits (shows the commit)
  tab                jump from the graph to the diff / back

  side-by-side diff
  click / drag       select lines on one side
  ctrl+c             copy the selected side (no line numbers)
  enter              edit the selected line in the file editor

  explorer / editor
  j / k              move through the file tree
  enter, space       open the selected file
  hover a row        ⊞ / ⊟ expand or collapse all (folders)
                     ⧉ copy name  ✎ rename  ✕ delete
  enter              apply a rename, esc cancels it
  shift+arrows       extend the text selection
  ctrl+c             copy the selection (otherwise force quit)
  ctrl+f             find in the active file (buffer, not just the screen)
  enter / shift+enter  next / previous match
  ctrl+s             save the active file
  esc                close find / leave file editing

  search
  tab                query → replace → include → exclude
  enter              run the search / replace all from the replace field
  esc                leave the input and focus the results
  /                  focus the query again
  j / k              move through files and matches
  h / l              collapse / expand a file group
  enter, space       expand a file group / open a match
  ctrl+h             show or hide the replace field
  ctrl+shift+h       show or hide files to include / exclude
  alt+c              toggle case-sensitive matching
  ctrl+enter         replace all matches

mouse
  click ✓ / ▾        commit / commit options (Commit, Amend)
  click ⟳ / ? / ☰    refresh / help / section menu
  click ☰            show / hide Repositories, Changes, Graph
  click ☰ (search)   open the search menu (match options / Replace / filters)
  click activity     switch Explorer / Source Control / Search
  click a search row expand a file group / open a match
  click a folder     expand / collapse it
  click a file       open it in a tab
  click in a file    place the caret and start editing
  drag in a file     select text
  click a tab / ×    switch / close a tab
  click a change     select it and show its diff
  hover a change     reveal stage / discard actions
  click + / − / ↶    stage / unstage / discard that file
  click a commit     show that commit in the diff pane
  click a title      collapse / expand a section
  click Stage Hunk   stage / unstage that hunk
  click + / −        stage / unstage that single line
  click ⋯ hidden     expand collapsed lines around a gap
  click the message  place the cursor in the commit message
  click ✓            commit
  scroll wheel       move through the list / diff
  drag the divider   resize the sidebar
  drag the │         resize the side-by-side split
";

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();

    if let Some(confirm) = &app.confirm {
        let message = confirm.message();
        render_confirm(frame, area, message, confirm.hint(), &theme);
        return;
    }

    if let Some(prompt) = &app.rename {
        render_rename(frame, area, prompt, &theme);
        return;
    }

    let Some(overlay) = app.overlay else {
        return;
    };
    let area = centered(area, 74, 80);
    frame.render_widget(Clear, area);

    let (title, body) = match overlay {
        Overlay::Help => (" Help ", HELP.to_string()),
        Overlay::Log => {
            let entries = app.repo.log_snapshot();
            let body = if entries.is_empty() {
                "No git commands yet.".to_string()
            } else {
                entries.join("\n\n")
            };
            (" Git command log (newest first) ", body)
        }
    };

    let block = Block::bordered()
        .title(Line::from(Span::styled(
            title,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Wrap here rather than with `Paragraph::wrap`: `scroll` counts the rows a
    // paragraph rendered, so clamping against the source line count made the
    // tail of the help and the log unreachable on a narrow terminal.
    let wrapped = wrap_body(&body, inner.width);
    let max_offset = wrapped.len().saturating_sub(inner.height as usize);
    app.overlay_offset = app.overlay_offset.min(max_offset);
    let visible: Vec<Line> = wrapped
        .iter()
        .skip(app.overlay_offset)
        .take(inner.height as usize)
        .map(|row| Line::from(row.as_str()))
        .collect();
    frame.render_widget(
        Paragraph::new(visible).style(Style::default().fg(theme.text)),
        inner,
    );
}

fn render_rename(frame: &mut Frame, area: Rect, prompt: &RenamePrompt, theme: &Theme) {
    let width = 64u16.min(area.width.saturating_sub(4)).max(1);
    let height = 5u16.min(area.height);
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);

    let block = Block::bordered()
        .title(Line::from(Span::styled(
            " Rename ",
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);
    if inner.height == 0 || inner.width == 0 {
        return;
    }

    let path = Rect {
        height: 1.min(inner.height),
        ..inner
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(" {}", prompt.path),
            Style::default().fg(theme.dim),
        ))),
        path,
    );

    if inner.height > 1 {
        let text = prompt.input.text();
        let row = Rect {
            y: inner.y + 1,
            height: 1,
            ..inner
        };
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(text.clone(), Style::default().fg(theme.text)),
        ];
        pad_spans(&mut spans, row.width as usize, Style::default());
        frame.render_widget(Paragraph::new(Line::from(spans)), row);

        let before: String = text.chars().take(prompt.input.cursor()).collect();
        let column = inner.x as usize + 1 + UnicodeWidthStr::width(before.as_str());
        let cursor_x = (column as u16).min(row.x + row.width.saturating_sub(1));
        frame.set_cursor_position(Position::new(cursor_x, row.y));
    }

    if inner.height > 2 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " enter rename     esc cancel ",
                Style::default().fg(theme.dim),
            ))),
            Rect {
                y: inner.y + 2,
                height: 1,
                ..inner
            },
        );
    }
}

fn render_confirm(frame: &mut Frame, area: Rect, message: String, hint: &str, theme: &Theme) {
    // Wrap to the popup's inner width, then size the popup to the wrapped
    // rows: a percentage used to clip the key hint on a short terminal and a
    // long path wraps onto several rows.
    let inner_width = popup_width(area.width, 60).saturating_sub(2);
    let mut lines: Vec<Line> = wrap_body(&message, inner_width)
        .into_iter()
        .map(|row| Line::from(Span::styled(row, Style::default().fg(theme.text))))
        .collect();
    lines.push(Line::from(""));
    lines.extend(
        wrap_body(hint, inner_width)
            .into_iter()
            .map(|row| Line::from(Span::styled(row, Style::default().fg(theme.dim)))),
    );

    let rows = (lines.len() as u16).saturating_add(2);
    let area = centered_rows(area, 60, rows);
    frame.render_widget(Clear, area);

    let block = Block::bordered()
        .title(Line::from(Span::styled(
            " Confirm ",
            Style::default()
                .fg(theme.badge_conflict)
                .add_modifier(Modifier::BOLD),
        )))
        .border_style(Style::default().fg(theme.badge_conflict))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(Paragraph::new(lines), inner);
}

fn centered(area: Rect, percent_x: u16, percent_y: u16) -> Rect {
    let vertical = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(area);
    let horizontal = Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(vertical[1]);
    horizontal[1]
}

/// A popup of exactly `rows` height (clamped to the terminal), centred.
fn centered_rows(area: Rect, percent_x: u16, rows: u16) -> Rect {
    let height = rows.min(area.height);
    let width = popup_width(area.width, percent_x);
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn popup_width(area_width: u16, percent_x: u16) -> u16 {
    (u32::from(area_width) * u32::from(percent_x) / 100) as u16
}

/// Greedy word wrap at `width` columns, matching what the overlay renders.
fn wrap_body(body: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut rows = Vec::new();
    for line in body.lines() {
        rows.extend(wrap_overlay_line(line, width));
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

fn wrap_overlay_line(line: &str, width: usize) -> Vec<String> {
    if line.is_empty() {
        return vec![String::new()];
    }
    let mut rows = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for word in line.split_inclusive(' ') {
        let word_width = UnicodeWidthStr::width(word);
        if used > 0 && used + word_width > width {
            rows.push(std::mem::take(&mut current));
            used = 0;
        }
        if word_width > width {
            // A word that cannot fit on a row of its own is broken by column.
            for ch in word.chars() {
                let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
                if used > 0 && used + char_width > width {
                    rows.push(std::mem::take(&mut current));
                    used = 0;
                }
                current.push(ch);
                used += char_width;
            }
            continue;
        }
        current.push_str(word);
        used += word_width;
    }
    if !current.is_empty() {
        rows.push(current);
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn screen(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn confirm_dialog_shows_the_key_hint_on_a_short_terminal() {
        let theme = Theme::for_kind(crate::config::ThemeKind::Dark);
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal
            .draw(|frame| {
                render_confirm(
                    frame,
                    frame.area(),
                    "8 files have unsaved changes.\n\n  src/app.rs\n  src/ui/diff.rs\n\nSave before quitting?"
                        .to_string(),
                    " s / enter save & quit     d discard & quit     esc cancel ",
                    &theme,
                );
            })
            .expect("draw");
        let text = screen(&terminal);
        assert!(text.contains("esc cancel"), "hint clipped:\n{text}");
    }

    #[test]
    fn help_wraps_into_more_rows_than_it_has_source_lines() {
        let rows = wrap_body(HELP, 57);
        assert!(rows.len() > HELP.lines().count());
        assert!(rows.iter().any(|row| row.len() <= 57));
    }

    #[test]
    fn confirm_dialog_grows_for_a_long_path() {
        let theme = Theme::for_kind(crate::config::ThemeKind::Dark);
        let mut terminal = Terminal::new(TestBackend::new(80, 30)).expect("terminal");
        let long = format!("dir/{}", "a".repeat(120));
        terminal
            .draw(|frame| {
                render_confirm(
                    frame,
                    frame.area(),
                    format!("Discard changes in {long}?\n\nThis cannot be undone."),
                    " y / enter to confirm     n / esc to cancel ",
                    &theme,
                );
            })
            .expect("draw");
        let text = screen(&terminal);
        assert!(text.contains("esc to cancel"), "hint clipped:\n{text}");
        assert!(text.contains("undone"), "message clipped:\n{text}");
    }
}
