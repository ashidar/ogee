//! The "Graph" section: `git log --graph` rendered in the sidebar.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Focus, SectionHeader};
use crate::git::graph::GraphLine;
use crate::ui::theme::Theme;
use crate::ui::{pad_spans, right_align};

pub fn render(frame: &mut Frame, header: Rect, body: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.hits.graph_header = header;
    app.hits.graph_rows.clear();
    app.graph_view_height = body.height as usize;

    draw_header(frame, header, app, &theme);

    if !app.graph_open || body.height == 0 {
        return;
    }
    if app.graph.lines.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  No commits yet",
                Style::default().fg(theme.dim),
            )),
            body,
        );
        return;
    }

    let height = body.height as usize;
    let mut offset = app.graph_offset;
    if app.graph_cursor < offset {
        offset = app.graph_cursor;
    } else if app.graph_cursor >= offset + height {
        offset = app.graph_cursor + 1 - height;
    }
    let max_offset = app.graph.lines.len().saturating_sub(height);
    offset = offset.min(max_offset);
    app.graph_offset = offset;

    let selected = app.graph_cursor;
    let focused = app.focus == Focus::Graph;
    let width = body.width as usize;
    let mut lines = Vec::new();

    for (index, graph_line) in app.graph.lines.iter().enumerate().skip(offset).take(height) {
        let line = graph_row(
            graph_line,
            width,
            &theme,
            index == selected,
            focused,
            app.hover_graph == Some(index),
        );
        lines.push(line);

        if graph_line.hash.is_some() {
            let y = body.y + (index - offset) as u16;
            app.hits.graph_rows.push((
                Rect {
                    x: body.x,
                    y,
                    width: body.width,
                    height: 1,
                },
                index,
            ));
        }
    }

    frame.render_widget(Paragraph::new(lines).scroll((clamp_u16(offset), 0)), body);
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let branch = app.status.branch.head.as_deref().unwrap_or("detached");
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            if app.graph_open { "▾ " } else { "▸ " },
            Style::default().fg(theme.dim),
        ),
        Span::styled(
            "GRAPH",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];
    if app.graph_open {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(
            format!(
                "{} {branch}",
                crate::ui::activity::branch_icon(app.config.icons)
            ),
            Style::default().fg(theme.accent),
        ));
    }
    right_align(
        &mut spans,
        area.width as usize,
        format!("{} ", app.graph.commit_count()),
        Style::default().fg(theme.dim),
    );
    let mut line = Line::from(spans);
    if app.hover_section_header == Some(SectionHeader::Graph) {
        line = line.style(Style::default().bg(theme.hover));
    }
    frame.render_widget(Paragraph::new(line), area);
}

fn graph_row(
    line: &GraphLine,
    width: usize,
    theme: &Theme,
    selected: bool,
    focused: bool,
    hovered: bool,
) -> Line<'static> {
    let mut spans = Vec::new();

    if let Some(hash) = &line.hash {
        spans.push(Span::styled(
            line.graph.clone(),
            Style::default().fg(theme.accent),
        ));
        spans.push(Span::styled(
            hash.clone(),
            Style::default().fg(theme.badge_modified),
        ));
        if let Some(refs) = &line.refs {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                compact_refs(refs),
                Style::default().fg(theme.badge_renamed),
            ));
        }
        spans.push(Span::raw(" "));
        spans.push(Span::styled(
            line.subject.clone(),
            Style::default().fg(theme.text),
        ));
    } else {
        spans.push(Span::styled(
            line.graph.clone(),
            Style::default().fg(theme.dim),
        ));
    }

    pad_spans(&mut spans, width, Style::default());
    let mut row = Line::from(spans);
    if selected {
        let background = if focused {
            theme.selection
        } else {
            theme.inactive_selection
        };
        row = row.style(Style::default().bg(background).fg(theme.selection_text));
    } else if hovered {
        row = row.style(Style::default().bg(theme.hover));
    }
    row
}

fn compact_refs(refs: &str) -> String {
    refs.replace("HEAD -> ", "")
        .replace("tag: ", "")
        .replace(", ", ",")
}

fn clamp_u16(value: usize) -> u16 {
    value.min(u16::MAX as usize) as u16
}
