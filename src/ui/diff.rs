//! The right pane: a flat diff editor with a toolbar, hunk headers carrying
//! stage actions, and editor-style added/removed line backgrounds. Supports both
//! inline and side-by-side layouts.

use std::collections::BTreeSet;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, DiffRow, DiffSide, Focus};
use crate::config::DiffMode;
use crate::git::diff::{DiffLine, FileDiff, Hunk, LineKind};
use crate::git::graph::CommitDetail;
use crate::ui::side_by_side;
use crate::ui::theme::Theme;
use crate::ui::{pad_spans, right_align};

/// A visual row in the diff pane. `diff` holds the logical `DiffRow` indexes it
/// represents, which is what the cursor, selection and mouse clicks use.
pub(crate) struct RenderedRow {
    pub line: Line<'static>,
    pub hunk: Option<usize>,
    pub diff: Vec<usize>,
    /// Clickable areas as (x offset, width, logical row index).
    pub hits: Vec<(usize, usize, usize)>,
    /// Side-by-side text areas as (x offset, width, side, hunk, line index).
    pub sides: Vec<(usize, usize, DiffSide, usize, usize)>,
    /// Gutter stage buttons as (x offset, width, logical row index).
    pub actions: Vec<(usize, usize, usize)>,
    /// A collapsed context gap: (hidden lines, first hidden line number).
    pub gap: Option<(usize, usize)>,
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let rows = Layout::vertical([
        Constraint::Length(1), // toolbar
        Constraint::Min(1),    // diff
    ])
    .split(area);

    let content = rows[1];
    let side_by_side = match app.config.diff_mode {
        DiffMode::Auto => content.width >= 70,
        DiffMode::Inline => false,
        DiffMode::SideBySide => content.width >= 24,
    };
    app.side_by_side = side_by_side;

    app.diff_view_height = content.height as usize;
    app.hits.diff = content;
    app.hits.hunks.clear();
    app.hits.hunk_actions.clear();
    app.hits.diff_lines.clear();
    app.hits.line_actions.clear();
    app.diff_render_rows = 0;
    app.diff_side_rows.clear();
    app.diff_inline_rows.clear();

    draw_toolbar(frame, rows[0], app, &theme, side_by_side);

    if !app.repo.is_repository() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  Not a git repository — open files from the Explorer to browse and edit",
                Style::default().fg(theme.dim).bg(theme.editor_bg),
            )),
            content,
        );
        return;
    }

    if app.show_commit {
        match app.commit_detail.clone() {
            Some(commit) => render_commit(frame, content, app, &commit, &theme),
            None => frame.render_widget(
                Paragraph::new(Span::styled(
                    "  Loading commit…",
                    Style::default().fg(theme.dim).bg(theme.editor_bg),
                )),
                content,
            ),
        }
        return;
    }

    if let Some(error) = &app.diff_error {
        frame.render_widget(
            Paragraph::new(error.clone())
                .style(Style::default().fg(theme.removed_fg).bg(theme.editor_bg))
                .wrap(Wrap { trim: false }),
            content,
        );
        return;
    }

    let Some(diff) = &app.diff else {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  Select a file to see its diff",
                Style::default().fg(theme.dim).bg(theme.editor_bg),
            )),
            content,
        );
        return;
    };

    if diff.binary {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  Binary file — no textual diff",
                Style::default().fg(theme.dim).bg(theme.editor_bg),
            )),
            content,
        );
        return;
    }

    if app.diff_rows.is_empty() {
        frame.render_widget(
            Paragraph::new(Span::styled(
                "  No textual changes",
                Style::default().fg(theme.dim).bg(theme.editor_bg),
            )),
            content,
        );
        return;
    }

    let has_change_lines = diff.hunks.iter().any(|hunk| {
        hunk.lines
            .iter()
            .any(|line| matches!(line.kind, LineKind::Add | LineKind::Del))
    });
    let overview = has_change_lines
        && !diff.binary
        && (diff.old_total > 0 || diff.new_total > 0)
        && content.width as usize >= 30;
    let overview_width = if overview { 2 } else { 0 };
    let width = (content.width as usize)
        .saturating_sub(overview_width)
        .max(1);
    app.diff_width = width;
    let gaps = diff_gaps(diff);
    let action = if app
        .current()
        .map(|(group, _)| group.staged())
        .unwrap_or(false)
    {
        "Unstage Hunk"
    } else {
        "Stage Hunk"
    };

    let (staged, can_stage_line) = app
        .current()
        .map(|(group, change)| {
            (
                group.staged(),
                !matches!(
                    change.kind,
                    crate::git::status::Kind::Unmerged | crate::git::status::Kind::Untracked
                ),
            )
        })
        .unwrap_or((false, false));

    let (hunk_rows, line_rows, mode_row) = index_rows(app, diff);
    let hover_action = app.hover_line_action;
    let wrap = app.config.wrap;
    let split = app.config.side_by_side_split;
    let divider_highlight = app.hover_diff_divider || app.resizing_diff;
    if side_by_side {
        let left_width = side_by_side::left_pane_width(width, split, number_width(diff));
        app.hits.diff_divider = Rect {
            x: content.x + left_width as u16,
            y: content.y,
            width: 1,
            height: content.height,
        };
    }
    let mut rendered = if side_by_side {
        side_by_side::build(
            diff,
            width,
            split,
            action,
            &theme,
            &hunk_rows,
            &line_rows,
            mode_row,
            &gaps,
            app.hover_gap,
            staged,
            can_stage_line,
            hover_action,
            wrap,
            divider_highlight,
            app.diff_text_selection(),
        )
    } else {
        inline_rows(
            app,
            diff,
            width,
            action,
            &theme,
            &hunk_rows,
            &line_rows,
            mode_row,
            &gaps,
            staged,
            can_stage_line,
            wrap,
        )
    };

    // Keep the side spans and inline line numbers of every row, including
    // those outside the viewport: a drag held at an edge resolves the lines
    // that scroll into view.
    app.diff_render_rows = rendered.len();
    app.diff_side_rows = rendered.iter().map(|row| row.sides.clone()).collect();
    app.diff_inline_rows = rendered
        .iter()
        .map(|row| {
            row.diff
                .first()
                .and_then(|index| match app.diff_rows.get(*index) {
                    Some(DiffRow::Line { hunk, line }) => Some((*hunk, *line)),
                    _ => None,
                })
        })
        .collect();

    let height = content.height as usize;
    let cursor_visual = rendered
        .iter()
        .position(|row| row.diff.contains(&app.diff_cursor));

    if height > 0 {
        // While a text drag scrolls the view, the offset belongs to the drag
        // rather than to the cursor's first visual row.
        if app.focus == Focus::Diff
            && !app.selecting_diff_text
            && let Some(cursor) = cursor_visual
        {
            if cursor < app.diff_offset {
                app.diff_offset = cursor;
            } else if cursor >= app.diff_offset + height {
                app.diff_offset = cursor + 1 - height;
            }
        }
        let max_offset = rendered.len().saturating_sub(height);
        app.diff_offset = app.diff_offset.min(max_offset);
    }

    let selection = app.diff_selection_range();
    let text_selection = app.diff_text_selection();
    let inline_selection = app.diff_inline_text_selection();
    let cursor_focused = app.focus == Focus::Diff;
    for row in &mut rendered {
        let selected = selection.is_some_and(|(start, end)| {
            row.diff
                .iter()
                .any(|index| *index >= start && *index <= end)
        });
        let inline_line = row
            .diff
            .iter()
            .find_map(|index| match app.diff_rows.get(*index) {
                Some(DiffRow::Line { hunk, line })
                    if inline_selection.is_some_and(|(start, end)| {
                        (*hunk, *line) >= start && (*hunk, *line) <= end
                    }) =>
                {
                    Some((*hunk, *line))
                }
                _ => None,
            });
        let is_cursor = cursor_focused && row.diff.contains(&app.diff_cursor);
        if let Some((hunk, line)) = inline_line {
            let note = app
                .diff
                .as_ref()
                .and_then(|diff| diff.hunks.get(hunk))
                .and_then(|hunk| hunk.lines.get(line))
                .is_some_and(|line| line.kind == LineKind::Note);
            let line = std::mem::take(&mut row.line);
            row.line = paint_inline(line, theme.text_selection, note);
        } else if selected || (is_cursor && text_selection.is_none() && inline_selection.is_none())
        {
            let line = std::mem::take(&mut row.line);
            row.line = paint(line, theme.selection, is_cursor);
        }
    }

    let action_width = UnicodeWidthStr::width(action) + 1;
    for (index, row) in rendered.iter().enumerate() {
        if index < app.diff_offset || index >= app.diff_offset + height.max(1) {
            continue;
        }
        let y = content.y + (index - app.diff_offset) as u16;
        if y >= content.y + content.height {
            continue;
        }

        if let Some(hunk) = row.hunk {
            app.hits.hunks.push((
                Rect {
                    x: content.x,
                    y,
                    width: width as u16,
                    height: 1,
                },
                hunk,
            ));
            if width > action_width + 2 {
                app.hits.hunk_actions.push((
                    Rect {
                        x: content.x + width as u16 - action_width as u16,
                        y,
                        width: action_width as u16,
                        height: 1,
                    },
                    hunk,
                ));
            }
        }

        if let Some((hidden, line)) = row.gap {
            app.hits.diff_gaps.push((
                Rect {
                    x: content.x,
                    y,
                    width: width as u16,
                    height: 1,
                },
                hidden,
                line,
            ));
        }

        for (x, hit_width, diff_row) in &row.hits {
            app.hits.diff_lines.push((
                Rect {
                    x: content.x + *x as u16,
                    y,
                    width: *hit_width as u16,
                    height: 1,
                },
                *diff_row,
            ));
        }
        for (x, hit_width, side, hunk, line) in &row.sides {
            app.hits.diff_sides.push((
                Rect {
                    x: content.x + *x as u16,
                    y,
                    width: *hit_width as u16,
                    height: 1,
                },
                row.diff.first().copied().unwrap_or(0),
                *hunk,
                *line,
                *side,
            ));
        }
        for (x, hit_width, diff_row) in &row.actions {
            app.hits.line_actions.push((
                Rect {
                    x: content.x + *x as u16,
                    y,
                    width: *hit_width as u16,
                    height: 1,
                },
                *diff_row,
            ));
        }
    }

    let viewport = if overview {
        viewport_rows(app, diff, &rendered, height)
    } else {
        None
    };
    let lines: Vec<Line> = rendered.into_iter().map(|row| row.line).collect();
    frame.render_widget(
        Paragraph::new(lines).scroll((clamp_u16(app.diff_offset), 0)),
        content,
    );

    if overview {
        let strip = Rect {
            x: content.x + width as u16,
            y: content.y,
            width: overview_width as u16,
            height: content.height,
        };
        draw_overview(frame, strip, diff, &theme, viewport);
    }
}

#[allow(clippy::too_many_arguments)]
fn inline_rows(
    app: &App,
    diff: &FileDiff,
    width: usize,
    action: &str,
    theme: &Theme,
    hunk_rows: &[usize],
    line_rows: &[Vec<usize>],
    mode_row: Option<usize>,
    gaps: &[(usize, usize, usize)],
    staged: bool,
    can_stage_line: bool,
    wrap: bool,
) -> Vec<RenderedRow> {
    let number_width = number_width(diff);
    let mut rows = Vec::new();
    let mut gap_index = 0usize;

    if let (Some(mode), Some(row)) = (&diff.mode_change, mode_row) {
        let mut spans = vec![Span::styled(
            format!("  {mode}"),
            Style::default().fg(theme.dim),
        )];
        pad_spans(&mut spans, width, Style::default());
        rows.push(RenderedRow {
            line: Line::from(spans),
            hunk: None,
            diff: vec![row],
            hits: vec![(0, width, row)],
            sides: Vec::new(),
            actions: Vec::new(),
            gap: None,
        });
    }

    for (hunk_index, hunk) in diff.hunks.iter().enumerate() {
        while gap_index < gaps.len() && gaps[gap_index].0 == hunk_index {
            let (_, hidden, line) = gaps[gap_index];
            rows.push(gap_row(
                hidden,
                line,
                width,
                theme,
                app.hover_gap == Some(line),
            ));
            gap_index += 1;
        }
        rows.push(RenderedRow {
            line: hunk_line(hunk, width, action, theme),
            hunk: Some(hunk_index),
            diff: vec![hunk_rows[hunk_index]],
            hits: Vec::new(),
            sides: Vec::new(),
            actions: Vec::new(),
            gap: None,
        });

        for (line_index, line) in hunk.lines.iter().enumerate() {
            let diff_row = line_rows[hunk_index][line_index];
            let glyph = gutter_glyph(line.kind, staged, can_stage_line);
            let hovered = app.hover_line_action == Some(diff_row);
            for (segment, rendered_line) in
                diff_line(line, width, number_width, theme, glyph, hovered, wrap)
                    .into_iter()
                    .enumerate()
            {
                rows.push(RenderedRow {
                    line: rendered_line,
                    hunk: None,
                    diff: vec![diff_row],
                    hits: vec![(0, width, diff_row)],
                    sides: Vec::new(),
                    actions: if segment == 0 && glyph.is_some() {
                        vec![(0, 2, diff_row)]
                    } else {
                        Vec::new()
                    },
                    gap: None,
                });
            }
        }
    }

    while gap_index < gaps.len() {
        let (_, hidden, line) = gaps[gap_index];
        rows.push(gap_row(
            hidden,
            line,
            width,
            theme,
            app.hover_gap == Some(line),
        ));
        gap_index += 1;
    }

    rows
}

pub(crate) fn gutter_glyph(kind: LineKind, staged: bool, can_stage_line: bool) -> Option<char> {
    if !can_stage_line || !matches!(kind, LineKind::Add | LineKind::Del) {
        return None;
    }
    Some(if staged { '−' } else { '+' })
}

fn diff_gaps(diff: &FileDiff) -> Vec<(usize, usize, usize)> {
    if diff.hunks.is_empty() {
        return Vec::new();
    }
    let use_new = diff.new_total > 0 || diff.old_total == 0;
    let total = if use_new {
        diff.new_total
    } else {
        diff.old_total
    };
    if total == 0 {
        return Vec::new();
    }

    let mut gaps = Vec::new();
    let mut previous_end = 0usize;
    for (index, hunk) in diff.hunks.iter().enumerate() {
        let start = if use_new {
            hunk.new_start
        } else {
            hunk.old_start
        } as usize;
        let count = if use_new {
            hunk.new_count
        } else {
            hunk.old_count
        } as usize;
        if start > previous_end + 1 {
            gaps.push((index, start - previous_end - 1, previous_end + 1));
        }
        previous_end = start.saturating_add(count.saturating_sub(1));
    }
    if total > previous_end {
        gaps.push((diff.hunks.len(), total - previous_end, previous_end + 1));
    }
    gaps
}

pub(crate) fn gap_row(
    hidden: usize,
    line: usize,
    width: usize,
    theme: &Theme,
    hovered: bool,
) -> RenderedRow {
    RenderedRow {
        line: gap_line(hidden, width, theme, hovered),
        hunk: None,
        diff: Vec::new(),
        hits: Vec::new(),
        sides: Vec::new(),
        actions: Vec::new(),
        gap: Some((hidden, line)),
    }
}

pub(crate) fn gap_line(hidden: usize, width: usize, theme: &Theme, hovered: bool) -> Line<'static> {
    let suffix = if hidden == 1 { "line" } else { "lines" };
    let text = format!("  ⋯ {hidden} {suffix} hidden — click to expand");
    let style = if hovered {
        Style::default().fg(theme.text).bg(theme.hover)
    } else {
        Style::default().fg(theme.dim)
    };
    let mut spans = vec![Span::styled(text, style)];
    pad_spans(
        &mut spans,
        width,
        Style::default().bg(if hovered {
            theme.hover
        } else {
            theme.editor_bg
        }),
    );
    Line::from(spans)
}

fn viewport_rows(
    app: &App,
    diff: &FileDiff,
    rendered: &[RenderedRow],
    height: usize,
) -> Option<(usize, usize)> {
    if height == 0 || rendered.len() <= height {
        return None;
    }

    let use_new = diff.new_total > 0 || diff.old_total == 0;
    let mut first = None;
    let mut last = None;
    for row in rendered.iter().skip(app.diff_offset).take(height) {
        if let Some((hidden, line)) = row.gap {
            first = Some(first.map_or(line, |value: usize| value.min(line)));
            last = Some(
                last.map_or(line + hidden.saturating_sub(1), |value: usize| {
                    value.max(line + hidden.saturating_sub(1))
                }),
            );
        }
        for index in &row.diff {
            if let Some(DiffRow::Line { hunk, line }) = app.diff_rows.get(*index) {
                let line = &diff.hunks[*hunk].lines[*line];
                let number = if use_new { line.new_no } else { line.old_no };
                if let Some(number) = number {
                    let number = number as usize;
                    first = Some(first.map_or(number, |value: usize| value.min(number)));
                    last = Some(last.map_or(number, |value: usize| value.max(number)));
                }
            }
        }
    }

    let (first, last) = first.zip(last)?;
    let total = if use_new {
        diff.new_total
    } else {
        diff.old_total
    };
    if total == 0 {
        return None;
    }
    Some((
        overview_row(first as u32, total, height),
        overview_row(last as u32, total, height),
    ))
}

fn draw_overview(
    frame: &mut Frame,
    area: Rect,
    diff: &FileDiff,
    theme: &Theme,
    viewport: Option<(usize, usize)>,
) {
    let height = area.height as usize;
    if height == 0 {
        return;
    }

    let mut deletions = BTreeSet::new();
    let mut additions = BTreeSet::new();
    for hunk in &diff.hunks {
        for line in &hunk.lines {
            match line.kind {
                LineKind::Add => {
                    if let Some(number) = line.new_no
                        && diff.new_total > 0
                    {
                        additions.insert(overview_row(number, diff.new_total, height));
                    }
                }
                LineKind::Del => {
                    if let Some(number) = line.old_no
                        && diff.old_total > 0
                    {
                        deletions.insert(overview_row(number, diff.old_total, height));
                    }
                }
                _ => {}
            }
        }
    }

    if deletions.is_empty() && additions.is_empty() {
        return;
    }

    let mut lines = Vec::with_capacity(height);
    for row in 0..height {
        let in_viewport = viewport.is_some_and(|(start, end)| row >= start && row <= end);
        let track = if in_viewport {
            theme.inactive_selection
        } else {
            theme.editor_bg
        };
        let left = if deletions.contains(&row) {
            theme.removed_fg
        } else {
            track
        };
        let right = if additions.contains(&row) {
            theme.added_fg
        } else {
            track
        };
        lines.push(Line::from(vec![
            Span::styled(" ", Style::default().bg(left)),
            Span::styled(" ", Style::default().bg(right)),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn overview_row(line: u32, total: usize, height: usize) -> usize {
    if total == 0 || height == 0 {
        return 0;
    }
    ((line as usize).saturating_sub(1) * height / total).min(height - 1)
}

fn draw_toolbar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, side_by_side: bool) {
    let (path, side) = if app.show_commit {
        let hash = app
            .commit_detail
            .as_ref()
            .map(|commit| commit.short_hash().to_string())
            .unwrap_or_else(|| "Commit".to_string());
        (hash, "Commit".to_string())
    } else {
        match app.current() {
            Some((group, change)) => {
                let side = if side_by_side {
                    if group.staged() {
                        "HEAD ↔ Index".to_string()
                    } else {
                        "Index ↔ Working Tree".to_string()
                    }
                } else if group.staged() {
                    "Index".to_string()
                } else {
                    "Working Tree".to_string()
                };
                (change.path.clone(), side)
            }
            None => ("Diff".to_string(), String::new()),
        }
    };

    let mut spans = vec![
        Span::raw("  "),
        Span::styled(path, Style::default().fg(theme.text)),
    ];
    if !side.is_empty() {
        spans.push(Span::raw("   "));
        spans.push(Span::styled(side, Style::default().fg(theme.dim)));
    }

    let hints = if app.show_commit {
        if app.focus == Focus::Diff {
            "j/k scroll   tab message   "
        } else {
            "j/k commits   tab diff   "
        }
    } else if app.focus == Focus::Diff {
        if side_by_side {
            "space stage hunk   v select   t inline   "
        } else {
            "space stage hunk   v select   t 2-column   "
        }
    } else if side_by_side {
        "tab diff   t inline   "
    } else {
        "tab diff   t 2-column   "
    };
    right_align(
        &mut spans,
        area.width as usize,
        hints,
        Style::default().fg(theme.dim),
    );

    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.editor_bg)),
        area,
    );
}

fn index_rows(app: &App, diff: &FileDiff) -> (Vec<usize>, Vec<Vec<usize>>, Option<usize>) {
    let mut hunk_rows = vec![0usize; diff.hunks.len()];
    let mut line_rows = vec![Vec::new(); diff.hunks.len()];
    let mut mode_row = None;

    for (index, row) in app.diff_rows.iter().enumerate() {
        match *row {
            DiffRow::Mode => mode_row = Some(index),
            DiffRow::Hunk(hunk) => hunk_rows[hunk] = index,
            DiffRow::Line { hunk, line } => {
                if line_rows[hunk].len() <= line {
                    line_rows[hunk].resize(line + 1, 0);
                }
                line_rows[hunk][line] = index;
            }
        }
    }

    (hunk_rows, line_rows, mode_row)
}

pub(crate) fn hunk_line(hunk: &Hunk, width: usize, action: &str, theme: &Theme) -> Line<'static> {
    let mut left = format!(
        " @@ -{},{} +{},{} @@",
        hunk.old_start, hunk.old_count, hunk.new_start, hunk.new_count
    );
    if let Some(section) = &hunk.section {
        left.push(' ');
        left.push_str(section);
    }
    let right = format!("{action} ");
    let used = UnicodeWidthStr::width(left.as_str()) + UnicodeWidthStr::width(right.as_str());
    let padding = width.saturating_sub(used);

    Line::from(Span::styled(
        format!("{left}{}{right}", " ".repeat(padding)),
        Style::default().fg(theme.hunk_fg),
    ))
    .style(Style::default().bg(theme.hunk_bg))
}

#[allow(clippy::too_many_arguments)]
fn diff_line(
    line: &DiffLine,
    width: usize,
    number_width: usize,
    theme: &Theme,
    glyph: Option<char>,
    hovered: bool,
    wrap: bool,
) -> Vec<Line<'static>> {
    if line.kind == LineKind::Note {
        let prefix = " ".repeat(number_width * 2 + 4);
        let text_width = width.saturating_sub(prefix.len()).max(1);
        return wrap_text(&line.text, text_width, wrap)
            .into_iter()
            .map(|chunk| {
                let mut spans = vec![Span::styled(
                    format!("{prefix}{chunk}"),
                    Style::default()
                        .fg(theme.dim)
                        .add_modifier(Modifier::ITALIC),
                )];
                pad_spans(&mut spans, width, Style::default());
                Line::from(spans)
            })
            .collect();
    }

    let old = line.old_no.map(|no| no.to_string()).unwrap_or_default();
    let new = line.new_no.map(|no| no.to_string()).unwrap_or_default();
    let (sign, foreground, background) = match line.kind {
        LineKind::Add => ('+', theme.added_fg, theme.added_bg),
        LineKind::Del => ('-', theme.removed_fg, theme.removed_bg),
        _ => (' ', theme.text, theme.editor_bg),
    };
    let prefix_width = number_width * 2 + 6;
    let text_width = width.saturating_sub(prefix_width).max(1);
    let text = expand_tabs(&line.text);

    wrap_text(&text, text_width, wrap)
        .into_iter()
        .enumerate()
        .map(|(segment, chunk)| {
            let mut spans = if segment == 0 {
                vec![
                    action_span(glyph, hovered, theme, theme.gutter_bg),
                    Span::styled(
                        format!("{old:>number_width$} {new:>number_width$} "),
                        Style::default().fg(theme.dim).bg(theme.gutter_bg),
                    ),
                    Span::styled(format!("{sign} "), Style::default().fg(foreground)),
                ]
            } else {
                vec![
                    Span::styled("  ", Style::default().bg(theme.gutter_bg)),
                    Span::styled(
                        " ".repeat(number_width * 2 + 2),
                        Style::default().bg(theme.gutter_bg),
                    ),
                    Span::styled("  ", Style::default().fg(foreground)),
                ]
            };
            spans.push(Span::styled(chunk, Style::default().fg(theme.text)));
            pad_spans(&mut spans, width, Style::default());
            Line::from(spans).style(Style::default().bg(background))
        })
        .collect()
}

/// Split text into display-width-sized chunks without breaking wide characters.
/// With wrapping disabled the text is returned unchanged so the renderer clips it.
pub(crate) fn wrap_text(text: &str, width: usize, wrap: bool) -> Vec<String> {
    if !wrap || width == 0 || UnicodeWidthStr::width(text) <= width {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let char_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + char_width > width && !current.is_empty() {
            chunks.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(ch);
        used += char_width;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    if chunks.is_empty() {
        chunks.push(String::new());
    }
    chunks
}

pub(crate) fn action_span(
    glyph: Option<char>,
    hovered: bool,
    theme: &Theme,
    background: Color,
) -> Span<'static> {
    match glyph {
        Some(glyph) => {
            let (foreground, background) = if hovered {
                (Color::Black, theme.accent)
            } else if glyph == '+' {
                (theme.added_fg, background)
            } else {
                (theme.badge_modified, background)
            };
            Span::styled(
                format!("{glyph} "),
                Style::default()
                    .fg(foreground)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            )
        }
        None => Span::styled("  ", Style::default().bg(background)),
    }
}

fn render_commit(
    frame: &mut Frame,
    area: Rect,
    app: &mut App,
    commit: &CommitDetail,
    theme: &Theme,
) {
    let width = area.width as usize;
    let mut lines = vec![
        Line::from(vec![
            Span::styled("commit ", Style::default().fg(theme.dim)),
            Span::styled(
                commit.hash.clone(),
                Style::default().fg(theme.badge_modified),
            ),
        ]),
        Line::from(vec![
            Span::styled("Author: ", Style::default().fg(theme.dim)),
            Span::styled(commit.author.clone(), Style::default().fg(theme.text)),
        ]),
        Line::from(vec![
            Span::styled("Date:   ", Style::default().fg(theme.dim)),
            Span::styled(commit.age.clone(), Style::default().fg(theme.text)),
        ]),
        Line::from(""),
    ];

    for message_line in commit.message.lines().take(24) {
        lines.push(Line::from(Span::styled(
            message_line.to_string(),
            Style::default().fg(theme.text),
        )));
    }
    lines.push(Line::from(""));

    for line in &commit.diff {
        lines.push(commit_diff_line(line, width, theme));
    }

    app.commit_lines = lines.len();
    let height = area.height as usize;
    let max_offset = lines.len().saturating_sub(height);
    app.diff_offset = app.diff_offset.min(max_offset);

    frame.render_widget(
        Paragraph::new(lines).scroll((clamp_u16(app.diff_offset), 0)),
        area,
    );
}

fn commit_diff_line(line: &str, width: usize, theme: &Theme) -> Line<'static> {
    let (foreground, background, bold) = if line.starts_with("diff --git") {
        (theme.accent, theme.editor_bg, true)
    } else if line.starts_with("@@") {
        (theme.hunk_fg, theme.hunk_bg, false)
    } else if line.starts_with("+++")
        || line.starts_with("---")
        || line.starts_with("index ")
        || line.starts_with("new file mode")
        || line.starts_with("deleted file mode")
        || line.starts_with("old mode")
        || line.starts_with("new mode")
        || line.starts_with("similarity index")
        || line.starts_with("rename ")
        || line.contains(" | ")
        || line.contains("files changed")
    {
        (theme.dim, theme.editor_bg, false)
    } else if line.starts_with('+') {
        (theme.added_fg, theme.added_bg, false)
    } else if line.starts_with('-') {
        (theme.removed_fg, theme.removed_bg, false)
    } else {
        (theme.text, theme.editor_bg, false)
    };

    let mut spans = vec![Span::styled(
        line.to_string(),
        Style::default().fg(foreground),
    )];
    pad_spans(&mut spans, width, Style::default());
    let mut style = Style::default().bg(background);
    if bold {
        style = style.add_modifier(Modifier::BOLD);
    }
    Line::from(spans).style(style)
}

/// Recolour every span, overriding added/removed backgrounds with the
/// selection colour.
fn paint(line: Line<'static>, background: Color, bold: bool) -> Line<'static> {
    let spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .map(|mut span| {
            span.style = span.style.bg(background);
            if bold {
                span.style = span.style.add_modifier(Modifier::BOLD);
            }
            span
        })
        .collect();
    Line::from(spans)
}

/// Recolour only the text of an inline diff row. The two leading spans are the
/// stage button and the line numbers, so they keep the gutter background
/// instead of joining the text selection.
fn paint_inline(line: Line<'static>, background: Color, note: bool) -> Line<'static> {
    let skip = if note { 0 } else { 2 };
    let spans: Vec<Span<'static>> = line
        .spans
        .into_iter()
        .enumerate()
        .map(|(index, mut span)| {
            if index >= skip {
                span.style = span.style.bg(background);
            }
            span
        })
        .collect();
    Line::from(spans)
}

pub(crate) fn number_width(diff: &FileDiff) -> usize {
    let max = diff
        .hunks
        .iter()
        .map(|hunk| hunk.old_start + hunk.old_count)
        .chain(
            diff.hunks
                .iter()
                .map(|hunk| hunk.new_start + hunk.new_count),
        )
        .max()
        .unwrap_or(1);
    max.to_string().len().max(3)
}

pub(crate) fn expand_tabs(text: &str) -> String {
    if !text.contains('\t') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut column = 0usize;
    for ch in text.chars() {
        if ch == '\t' {
            let spaces = crate::input::TAB_WIDTH - column % crate::input::TAB_WIDTH;
            out.extend(std::iter::repeat_n(' ', spaces));
            column += spaces;
        } else {
            out.push(ch);
            // A wide character advances two terminal columns, so a following
            // tab must line up with where the text really ends.
            column += UnicodeWidthChar::width(ch).unwrap_or(0).max(1);
        }
    }
    out
}

fn clamp_u16(value: usize) -> u16 {
    value.min(u16::MAX as usize) as u16
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeKind;

    fn text(line: &Line<'static>) -> String {
        line.spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn wraps_text_at_display_width() {
        assert_eq!(wrap_text("abcdefghij", 4, true), vec!["abcd", "efgh", "ij"]);
        assert_eq!(wrap_text("あいうえお", 4, true), vec!["あい", "うえ", "お"]);
        assert_eq!(wrap_text("abcdefghij", 4, false), vec!["abcdefghij"]);
    }

    #[test]
    fn inline_selection_leaves_the_line_numbers_unselected() {
        let theme = Theme::for_kind(ThemeKind::DARK);
        let line = DiffLine {
            kind: LineKind::Add,
            text: "value".to_string(),
            old_no: None,
            new_no: Some(1),
        };
        let rows = diff_line(&line, 40, 3, &theme, None, false, false);
        let painted = paint_inline(rows[0].clone(), theme.text_selection, false);

        // The stage button and line numbers keep the gutter background.
        assert_eq!(painted.spans[0].style.bg, Some(theme.gutter_bg));
        assert_eq!(painted.spans[1].style.bg, Some(theme.gutter_bg));
        // The sign, text and trailing space take the selection background.
        assert_eq!(painted.spans[2].style.bg, Some(theme.text_selection));
        assert_eq!(painted.spans[3].style.bg, Some(theme.text_selection));
    }

    #[test]
    fn wraps_inline_diff_lines_with_aligned_continuations() {
        let theme = Theme::for_kind(ThemeKind::DARK);
        let line = DiffLine {
            kind: LineKind::Add,
            text: "abcdefghijklmnopqrstuvwxyz".to_string(),
            old_no: None,
            new_no: Some(1),
        };

        let segments = diff_line(&line, 30, 3, &theme, Some('+'), false, true);
        assert_eq!(segments.len(), 2);
        assert!(text(&segments[0]).contains("abcdefghijklmnopqr"));
        assert!(text(&segments[1]).contains("stuvwxyz"));
        // Continuation rows leave the line number gutter blank but keep the
        // text aligned with the first visual row.
        assert!(!text(&segments[1]).contains("  1 "));
        assert_eq!(UnicodeWidthStr::width(text(&segments[0]).as_str()), 30);

        let unwrapped = diff_line(&line, 30, 3, &theme, Some('+'), false, false);
        assert_eq!(unwrapped.len(), 1);
    }
}
