//! Centered overlays: confirmation dialogs, help and the raw git command log.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph, Wrap};
use unicode_width::UnicodeWidthStr;

use crate::app::{App, Confirm, Overlay, RenamePrompt};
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
  ctrl+s             save the active file
  esc                leave file editing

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
        let height = match confirm {
            Confirm::QuitUnsaved(_) => {
                let lines = message.lines().count() as u16;
                ((lines + 4) * 100 / area.height.max(1)).clamp(28, 60)
            }
            _ => 28,
        };
        render_confirm(frame, area, message, confirm.hint(), height, &theme);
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

    let line_count = body.lines().count();
    let max_offset = line_count.saturating_sub(inner.height as usize);
    app.overlay_offset = app.overlay_offset.min(max_offset);

    frame.render_widget(
        Paragraph::new(body)
            .style(Style::default().fg(theme.text))
            .wrap(Wrap { trim: false })
            .scroll((clamp_u16(app.overlay_offset), 0)),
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

fn render_confirm(
    frame: &mut Frame,
    area: Rect,
    message: String,
    hint: &str,
    percent_y: u16,
    theme: &Theme,
) {
    let area = centered(area, 60, percent_y);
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

    let mut lines: Vec<Line> = message
        .lines()
        .map(|line| {
            Line::from(Span::styled(
                line.to_string(),
                Style::default().fg(theme.text),
            ))
        })
        .collect();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        hint,
        Style::default().fg(theme.dim),
    )));

    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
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

fn clamp_u16(value: usize) -> u16 {
    value.min(u16::MAX as usize) as u16
}
