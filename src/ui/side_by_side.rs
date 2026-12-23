//! Side-by-side diff rendering: deletions on the left, additions on the right,
//! aligned the way editors pair changed lines.

use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{DiffSide, DiffTextSelection};
use crate::git::diff::{DiffLine, FileDiff, LineKind};
use crate::ui::diff::{
    RenderedRow, action_span, expand_tabs, gap_row, gutter_glyph, hunk_line, number_width,
    wrap_text,
};
use crate::ui::pad_spans;
use crate::ui::theme::Theme;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

pub(crate) const MIN_SPLIT: u16 = 10;
pub(crate) const MAX_SPLIT: u16 = 90;

/// Width of the left pane for the given total width and left-pane percentage.
/// Both panes keep enough room for the gutter and at least one text column.
pub(crate) fn left_pane_width(width: usize, split: u16, number_width: usize) -> usize {
    let available = width.saturating_sub(1);
    if available == 0 {
        return 0;
    }
    let percent = usize::from(split.clamp(MIN_SPLIT, MAX_SPLIT));
    let min_pane = (number_width + 6).min(available / 2).max(1);
    let max_pane = available.saturating_sub(min_pane).max(min_pane);
    (available * percent / 100).clamp(min_pane, max_pane)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    diff: &FileDiff,
    width: usize,
    split: u16,
    action: &str,
    theme: &Theme,
    hunk_rows: &[usize],
    line_rows: &[Vec<usize>],
    mode_row: Option<usize>,
    gaps: &[(usize, usize, usize)],
    hover_gap: Option<usize>,
    staged: bool,
    can_stage_line: bool,
    hover: Option<usize>,
    wrap: bool,
    divider_highlight: bool,
    text_selection: Option<DiffTextSelection>,
) -> Vec<RenderedRow> {
    let mut rows = Vec::new();
    let mut gap_index = 0usize;
    let number_width = number_width(diff);
    let left_width = left_pane_width(width, split, number_width);
    let right_width = width.saturating_sub(1 + left_width);

    if let (Some(mode), Some(row)) = (&diff.mode_change, mode_row) {
        let mut spans = vec![Span::styled(
            format!(" {mode}"),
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
            rows.push(gap_row(hidden, line, width, theme, hover_gap == Some(line)));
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

        let lines = &hunk.lines;
        let mut index = 0;
        while index < lines.len() {
            match lines[index].kind {
                LineKind::Context => {
                    rows.extend(pair(
                        hunk_index,
                        lines,
                        Some(index),
                        Some(index),
                        left_width,
                        right_width,
                        number_width,
                        theme,
                        line_rows,
                        staged,
                        can_stage_line,
                        hover,
                        wrap,
                        divider_highlight,
                        text_selection,
                    ));
                    index += 1;
                }
                LineKind::Note => {
                    let row = line_rows[hunk_index][index];
                    rows.push(note_row(&lines[index].text, width, row, theme));
                    index += 1;
                }
                _ => {
                    let mut deletions = Vec::new();
                    let mut additions = Vec::new();
                    let mut notes = Vec::new();
                    while index < lines.len() && lines[index].kind != LineKind::Context {
                        match lines[index].kind {
                            LineKind::Del => deletions.push(index),
                            LineKind::Add => additions.push(index),
                            LineKind::Note => notes.push(index),
                            _ => {}
                        }
                        index += 1;
                    }
                    for position in 0..deletions.len().max(additions.len()) {
                        rows.extend(pair(
                            hunk_index,
                            lines,
                            deletions.get(position).copied(),
                            additions.get(position).copied(),
                            left_width,
                            right_width,
                            number_width,
                            theme,
                            line_rows,
                            staged,
                            can_stage_line,
                            hover,
                            wrap,
                            divider_highlight,
                            text_selection,
                        ));
                    }
                    for note in notes {
                        let row = line_rows[hunk_index][note];
                        rows.push(note_row(&lines[note].text, width, row, theme));
                    }
                }
            }
        }
    }

    while gap_index < gaps.len() {
        let (_, hidden, line) = gaps[gap_index];
        rows.push(gap_row(hidden, line, width, theme, hover_gap == Some(line)));
        gap_index += 1;
    }

    rows
}

#[allow(clippy::too_many_arguments)]
fn pair(
    hunk: usize,
    lines: &[DiffLine],
    left: Option<usize>,
    right: Option<usize>,
    left_width: usize,
    right_width: usize,
    number_width: usize,
    theme: &Theme,
    line_rows: &[Vec<usize>],
    staged: bool,
    can_stage_line: bool,
    hover: Option<usize>,
    wrap: bool,
    divider_highlight: bool,
    text_selection: Option<DiffTextSelection>,
) -> Vec<RenderedRow> {
    let left_row = left.map(|index| line_rows[hunk][index]);
    let right_row = right.map(|index| line_rows[hunk][index]);
    let left_glyph = left.and_then(|index| gutter_glyph(lines[index].kind, staged, can_stage_line));
    let right_glyph =
        right.and_then(|index| gutter_glyph(lines[index].kind, staged, can_stage_line));
    let left_selected = is_selected(text_selection, DiffSide::Left, hunk, left);
    let right_selected = is_selected(text_selection, DiffSide::Right, hunk, right);

    let left_cells = cell(
        left.map(|index| &lines[index]),
        Side::Left,
        left_width,
        number_width,
        theme,
        left_glyph,
        left_row.is_some() && left_row == hover,
        left_selected,
        wrap,
    );
    let right_cells = cell(
        right.map(|index| &lines[index]),
        Side::Right,
        right_width,
        number_width,
        theme,
        right_glyph,
        right_row.is_some() && right_row == hover,
        right_selected,
        wrap,
    );

    let mut diff = Vec::new();
    if let Some(row) = left_row {
        diff.push(row);
    }
    if let Some(row) = right_row
        && !diff.contains(&row)
    {
        diff.push(row);
    }

    let mut hits = Vec::new();
    if let Some(row) = left_row {
        hits.push((0, left_width, row));
    } else if let Some(row) = right_row {
        hits.push((0, left_width, row));
    }
    if let Some(row) = right_row {
        hits.push((left_width + 1, right_width, row));
    } else if let Some(row) = left_row {
        hits.push((left_width + 1, right_width, row));
    }

    let mut actions = Vec::new();
    if left_glyph.is_some()
        && let Some(row) = left_row
    {
        actions.push((0, 2, row));
    }
    if right_glyph.is_some()
        && let Some(row) = right_row
    {
        actions.push((left_width + 1, 2, row));
    }

    let mut sides = Vec::new();
    if let Some(index) = left {
        sides.push((0, left_width, DiffSide::Left, hunk, index));
    }
    if let Some(index) = right {
        sides.push((left_width + 1, right_width, DiffSide::Right, hunk, index));
    }

    let visual_rows = left_cells.len().max(right_cells.len());
    (0..visual_rows)
        .map(|segment| {
            let mut spans = left_cells
                .get(segment)
                .cloned()
                .unwrap_or_else(|| blank_cell(left_width, theme));
            spans.push(Span::styled(
                "│",
                Style::default()
                    .fg(if divider_highlight {
                        theme.accent
                    } else {
                        theme.panel_border
                    })
                    .bg(theme.editor_bg),
            ));
            spans.extend(
                right_cells
                    .get(segment)
                    .cloned()
                    .unwrap_or_else(|| blank_cell(right_width, theme)),
            );

            RenderedRow {
                line: Line::from(spans),
                hunk: None,
                diff: diff.clone(),
                hits: hits.clone(),
                sides: sides.clone(),
                actions: if segment == 0 {
                    actions.clone()
                } else {
                    Vec::new()
                },
                gap: None,
            }
        })
        .collect()
}

fn blank_cell(width: usize, theme: &Theme) -> Vec<Span<'static>> {
    vec![Span::styled(
        " ".repeat(width),
        Style::default().bg(theme.editor_bg),
    )]
}

fn is_selected(
    selection: Option<DiffTextSelection>,
    side: DiffSide,
    hunk: usize,
    line: Option<usize>,
) -> bool {
    let Some((selected_side, start, end)) = selection else {
        return false;
    };
    if selected_side != side {
        return false;
    }
    let Some(line) = line else {
        return false;
    };
    let position = (hunk, line);
    position >= start && position <= end
}

#[allow(clippy::too_many_arguments)]
fn cell(
    line: Option<&DiffLine>,
    side: Side,
    width: usize,
    number_width: usize,
    theme: &Theme,
    glyph: Option<char>,
    hovered: bool,
    selected: bool,
    wrap: bool,
) -> Vec<Vec<Span<'static>>> {
    let kind = line.map(|line| line.kind);
    let (background, foreground) = if selected {
        (theme.text_selection, theme.text)
    } else {
        match (kind, side) {
            (Some(LineKind::Del), Side::Left) => (theme.removed_bg, theme.removed_fg),
            (Some(LineKind::Add), Side::Right) => (theme.added_bg, theme.added_fg),
            _ => (theme.editor_bg, theme.text),
        }
    };

    let number = line.and_then(|line| match side {
        Side::Left => line.old_no,
        Side::Right => line.new_no,
    });
    let sign = match kind {
        Some(LineKind::Del) => '-',
        Some(LineKind::Add) => '+',
        _ => ' ',
    };

    let number_text = number.map(|number| number.to_string()).unwrap_or_default();
    let prefix_width = number_width + 5;
    let text_width = width.saturating_sub(prefix_width).max(1);
    let text = line.map(|line| expand_tabs(&line.text)).unwrap_or_default();

    let chunks = if wrap {
        wrap_text(&text, text_width, true)
    } else {
        vec![truncate(&text, text_width)]
    };

    chunks
        .into_iter()
        .enumerate()
        .map(|(segment, chunk)| {
            let mut spans = if segment == 0 {
                vec![
                    action_span(glyph, hovered, theme, theme.gutter_bg),
                    Span::styled(
                        format!("{number_text:>number_width$} "),
                        Style::default().fg(theme.dim).bg(theme.gutter_bg),
                    ),
                    Span::styled(
                        format!("{sign} "),
                        Style::default().fg(foreground).bg(background),
                    ),
                ]
            } else {
                vec![
                    Span::styled("  ", Style::default().bg(theme.gutter_bg)),
                    Span::styled(
                        " ".repeat(number_width + 1),
                        Style::default().bg(theme.gutter_bg),
                    ),
                    Span::styled("  ", Style::default().fg(foreground).bg(background)),
                ]
            };
            // A single wide glyph can be wider than the cell (a CJK character
            // in a one-column pane); drop it instead of pushing the divider to
            // the right.
            let mut chunk = chunk;
            while prefix_width + UnicodeWidthStr::width(chunk.as_str()) > width && !chunk.is_empty()
            {
                chunk.pop();
            }
            let used = prefix_width + UnicodeWidthStr::width(chunk.as_str());
            spans.push(Span::styled(
                chunk,
                Style::default().fg(foreground).bg(background),
            ));
            if used < width {
                spans.push(Span::styled(
                    " ".repeat(width - used),
                    Style::default().bg(background),
                ));
            }
            spans
        })
        .collect()
}

fn note_row(text: &str, width: usize, diff_row: usize, theme: &Theme) -> RenderedRow {
    let mut spans = vec![Span::styled(
        format!(" {text}"),
        Style::default().fg(theme.dim),
    )];
    pad_spans(&mut spans, width, Style::default());
    RenderedRow {
        line: Line::from(spans),
        hunk: None,
        diff: vec![diff_row],
        hits: vec![(0, width, diff_row)],
        sides: Vec::new(),
        actions: Vec::new(),
        gap: None,
    }
}

fn truncate(text: &str, max: usize) -> String {
    if UnicodeWidthStr::width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + width > max.saturating_sub(1) {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::Hunk;

    fn line(kind: LineKind, text: &str) -> DiffLine {
        DiffLine {
            kind,
            text: text.to_string(),
            old_no: None,
            new_no: None,
        }
    }

    fn row_text(row: &RenderedRow) -> String {
        row.line
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect()
    }

    #[test]
    fn pairs_deletions_and_additions_by_position() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 3,
                new_start: 1,
                new_count: 3,
                section: None,
                lines: vec![
                    line(LineKind::Context, "same"),
                    line(LineKind::Del, "old1"),
                    line(LineKind::Del, "old2"),
                    line(LineKind::Add, "new1"),
                    line(LineKind::Context, "tail"),
                ],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let rows = build(
            &diff,
            60,
            50,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0, 1, 2, 3, 4]],
            None,
            &[],
            None,
            false,
            true,
            None,
            true,
            false,
            None,
        );

        // header + context + 2 paired rows + context
        assert_eq!(rows.len(), 5);
        let first = row_text(&rows[2]);
        assert!(first.contains("old1"));
        assert!(first.contains("new1"));
        let second = row_text(&rows[3]);
        assert!(second.contains("old2"));
        assert!(!second.contains("new1"));
        assert_eq!(rows[2].diff, vec![1, 3]);
        assert_eq!(rows[2].actions.len(), 2);
        assert!(rows[1].actions.is_empty());
    }

    #[test]
    fn handles_unbalanced_blocks() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 3,
                section: None,
                lines: vec![
                    line(LineKind::Del, "gone"),
                    line(LineKind::Add, "a"),
                    line(LineKind::Add, "b"),
                ],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let rows = build(
            &diff,
            60,
            50,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0, 1, 2]],
            None,
            &[],
            None,
            false,
            true,
            None,
            true,
            false,
            None,
        );
        assert_eq!(rows.len(), 3);
        assert!(row_text(&rows[1]).contains("gone"));
        assert!(row_text(&rows[1]).contains("a"));
        assert!(row_text(&rows[2]).contains("b"));
        assert_eq!(rows[1].actions.len(), 2);
        assert_eq!(rows[2].actions.len(), 1);
    }

    #[test]
    fn wraps_long_lines_in_both_columns() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                section: None,
                lines: vec![
                    line(LineKind::Del, "abcdefghijklmnopqrstuvwxyz"),
                    line(LineKind::Add, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
                ],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let rows = build(
            &diff,
            40,
            50,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0, 1]],
            None,
            &[],
            None,
            false,
            true,
            None,
            true,
            false,
            None,
        );

        // header + three visual rows for the wrapped pair
        assert_eq!(rows.len(), 4);
        assert!(row_text(&rows[1]).contains("abcdefghijk"));
        assert!(row_text(&rows[1]).contains("ABCDEFGHIJKL"));
        assert!(row_text(&rows[2]).contains("lmnopqrstuv"));
        assert!(row_text(&rows[2]).contains("MNOPQRSTUVWX"));
        assert!(row_text(&rows[3]).contains("wxyz"));
        assert!(row_text(&rows[3]).contains("YZ"));
        assert!(row_text(&rows[2]).contains('│'));
        assert!(row_text(&rows[3]).contains('│'));
        assert_eq!(rows[1].diff, vec![0, 1]);
        assert_eq!(rows[2].diff, vec![0, 1]);
        assert_eq!(rows[3].diff, vec![0, 1]);
        assert_eq!(rows[1].actions.len(), 2);
        assert!(rows[2].actions.is_empty());
        assert!(rows[3].actions.is_empty());
    }

    #[test]
    fn wrapping_can_be_disabled() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                section: None,
                lines: vec![
                    line(LineKind::Del, "abcdefghijklmnopqrstuvwxyz"),
                    line(LineKind::Add, "ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
                ],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let rows = build(
            &diff,
            40,
            50,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0, 1]],
            None,
            &[],
            None,
            false,
            true,
            None,
            false,
            false,
            None,
        );

        assert_eq!(rows.len(), 2);
        assert!(row_text(&rows[1]).contains('…'));
    }

    #[test]
    fn only_the_selected_side_is_highlighted() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                section: None,
                lines: vec![
                    line(LineKind::Context, "same"),
                    line(LineKind::Del, "old"),
                    line(LineKind::Add, "new"),
                ],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let selection = Some((DiffSide::Right, (0, 2), (0, 2)));
        let rows = build(
            &diff,
            60,
            50,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0, 1, 2]],
            None,
            &[],
            None,
            false,
            true,
            None,
            true,
            false,
            selection,
        );

        let row = &rows[2];
        assert!(
            row.sides
                .iter()
                .any(|(_, _, side, _, line)| *side == DiffSide::Right && *line == 2)
        );
        let divider = row
            .line
            .spans
            .iter()
            .position(|span| span.content == "│")
            .expect("divider");
        let left_selected = row.line.spans[..divider]
            .iter()
            .any(|span| span.style.bg == Some(theme.text_selection));
        let right_selected = row.line.spans[divider + 1..]
            .iter()
            .any(|span| span.style.bg == Some(theme.text_selection));
        assert!(!left_selected);
        assert!(right_selected);
    }

    #[test]
    fn split_percentage_moves_the_divider() {
        assert_eq!(left_pane_width(40, 50, 3), 19);
        assert_eq!(left_pane_width(40, 25, 3), 9);
        assert_eq!(left_pane_width(40, 75, 3), 29);
        assert_eq!(left_pane_width(40, 90, 3), 30);

        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                section: None,
                lines: vec![line(LineKind::Context, "same")],
            }],
            ..FileDiff::default()
        };
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let rows = build(
            &diff,
            40,
            25,
            "Stage Hunk",
            &theme,
            &[0],
            &[vec![0]],
            None,
            &[],
            None,
            false,
            true,
            None,
            true,
            true,
            None,
        );

        let rendered = row_text(&rows[1]);
        let (left, _) = rendered.split_once('│').expect("divider");
        assert_eq!(UnicodeWidthStr::width(left), 9);
    }

    #[test]
    fn a_wide_glyph_in_a_one_column_cell_does_not_widen_it() {
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let line = line(LineKind::Del, "日");
        // width 9 leaves one column after the 8-column prefix; the glyph is
        // two columns wide and must be dropped rather than overflow the cell.
        let rows = cell(
            Some(&line),
            Side::Left,
            9,
            3,
            &theme,
            None,
            false,
            false,
            true,
        );
        let width: usize = rows
            .iter()
            .flatten()
            .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
            .sum();
        assert_eq!(width, 9);
    }
}
