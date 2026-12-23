//! The palette's result list, drawn under the command bar.
//!
//! The input itself lives in [`crate::ui::command_bar`], which is always on
//! screen; this widget is the dropdown that appears while it is being typed
//! into.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::App;
use crate::palette::Mode;
use crate::ui::theme::Theme;
use crate::ui::{pad_spans, right_align};

/// Rows of results shown before the list scrolls.
const MAX_ROWS: u16 = 10;

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    if app.palette.is_none() {
        return;
    }
    let theme = app.theme.clone();
    let Some(palette) = app.palette.as_mut() else {
        return;
    };
    // "Go to line" has no list; the bar takes the number.
    if palette.mode == Mode::Lines {
        return;
    }

    let width = crate::ui::command_bar::width(area.width);
    if width < 24 || area.height < 3 {
        return;
    }

    let listed = palette.hits.len().min(MAX_ROWS as usize) as u16;
    let height = (listed + 2).max(3).min(area.height);
    let area = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y,
        width,
        height,
    };
    frame.render_widget(Clear, area);

    let block = Block::bordered()
        .title(Line::from(Span::styled(
            palette.mode.title(),
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        )))
        .title_bottom(Line::from(Span::styled(
            format!(" {} ", palette.mode.hint()),
            Style::default().fg(theme.dim),
        )))
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 {
        return;
    }

    palette.view_height = inner.height as usize;
    palette.ensure_visible();

    if palette.hits.is_empty() {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("   No matching {}", noun(palette.mode)),
                Style::default().fg(theme.dim),
            ))),
            Rect { height: 1, ..inner },
        );
        return;
    }

    for (offset, hit) in palette
        .hits
        .iter()
        .enumerate()
        .skip(palette.offset)
        .take(inner.height as usize)
    {
        let row = Rect {
            x: inner.x,
            y: inner.y + (offset - palette.offset) as u16,
            width: inner.width,
            height: 1,
        };
        render_entry(frame, row, &theme, palette, hit, offset == palette.cursor);
    }
}

fn render_entry(
    frame: &mut Frame,
    row: Rect,
    theme: &Theme,
    palette: &crate::palette::Palette,
    hit: &crate::palette::Hit,
    selected: bool,
) {
    let Some(entry) = palette.entries.get(hit.index) else {
        return;
    };
    let base = if selected {
        Style::default().fg(theme.selection_text)
    } else {
        Style::default().fg(theme.text)
    };

    let mut spans = vec![Span::raw(" ")];
    for (index, c) in entry.label().chars().enumerate() {
        let matched = hit.indices.contains(&index);
        let style = match (matched, selected) {
            (true, false) => base.fg(theme.accent).add_modifier(Modifier::BOLD),
            (true, true) => base.add_modifier(Modifier::BOLD),
            (false, _) => base,
        };
        spans.push(Span::styled(c.to_string(), style));
    }

    let shortcut = entry.shortcut();
    if !shortcut.is_empty() && row.width > 44 {
        right_align(
            &mut spans,
            row.width as usize,
            format!("{shortcut} "),
            Style::default().fg(theme.dim),
        );
    } else {
        pad_spans(&mut spans, row.width as usize, base);
    }

    let mut line = Line::from(spans);
    if selected {
        line = line.style(Style::default().bg(theme.selection));
    }
    frame.render_widget(Paragraph::new(line), row);
}

fn noun(mode: Mode) -> &'static str {
    match mode {
        Mode::Files => "files",
        Mode::Commands => "commands",
        Mode::Themes => "themes",
        Mode::Lines => "lines",
    }
}
