//! Read/write file view for tabs opened from the Explorer.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::app::{App, FileTab, Focus};
use crate::input::{TAB_WIDTH, VisualLine};
use crate::syntax::{Highlighter, Language, TokenKind};
use crate::ui::{right_align, theme::Theme};

/// Files larger than this are shown as plain text; highlighting them on every
/// frame would be far more expensive than it is useful.
const HIGHLIGHT_LIMIT: usize = 256 * 1024;

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let Some(index) = app.active_tab else {
        return;
    };
    let Some(file) = app.tabs.get(index).and_then(|tab| tab.file.as_ref()) else {
        return;
    };

    let rows = Layout::vertical([
        Constraint::Length(1), // toolbar
        Constraint::Min(1),    // content
    ])
    .split(area);
    draw_toolbar(frame, rows[0], &theme, file, app);

    let body = rows[1];
    if body.width == 0 || body.height == 0 {
        return;
    }
    app.diff_view_height = body.height as usize;
    app.hits.diff = body;

    let gutter_width = gutter_width(file.input.line_count()).min(body.width.saturating_sub(1));
    let text_area = Rect {
        x: body.x + gutter_width,
        width: body.width.saturating_sub(gutter_width),
        ..body
    };
    app.hits.file_text = text_area;

    let text_width = (text_area.width as usize).max(1);
    let (lines, (cursor_row, cursor_column)) = file.input.layout_with_source(text_width);
    let height = body.height as usize;
    let mut offset = file.offset;
    if app.file_editing && app.focus == Focus::Diff && !file.scroll_hold {
        if cursor_row < offset {
            offset = cursor_row;
        } else if cursor_row >= offset + height {
            offset = cursor_row + 1 - height;
        }
    }
    let max_offset = lines.len().saturating_sub(height);
    offset = offset.min(max_offset);

    let rendered = render_lines(file, &lines, offset, height, &theme);

    if let Some(tab) = app.tabs.get_mut(index)
        && let Some(file) = tab.file.as_mut()
    {
        file.offset = offset;
    }

    draw_gutter(
        frame,
        Rect {
            x: body.x,
            width: gutter_width,
            ..body
        },
        &lines,
        offset,
        height,
        &theme,
    );
    frame.render_widget(
        Paragraph::new(rendered).style(Style::default().fg(theme.text).bg(theme.editor_bg)),
        text_area,
    );

    if app.file_editing && app.focus == Focus::Diff && app.confirm.is_none() {
        // The caret may be scrolled out of view while the text is being read.
        if cursor_row >= offset && cursor_row < offset + height {
            let row = cursor_row - offset;
            // A caret at the end of a line that fills the pane would land one
            // cell outside it; keep it on the last cell instead.
            let x = (text_area.x + cursor_column as u16)
                .min(text_area.x + text_area.width.saturating_sub(1));
            frame.set_cursor_position(Position::new(x, text_area.y + row as u16));
        }
    }
}

fn gutter_width(line_count: usize) -> u16 {
    let digits = line_count.max(1).to_string().len().max(2);
    (digits + 1) as u16
}

fn draw_gutter(
    frame: &mut Frame,
    area: Rect,
    lines: &[VisualLine],
    offset: usize,
    height: usize,
    theme: &Theme,
) {
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.gutter_bg)),
        area,
    );
    if area.width <= 1 || area.height == 0 {
        return;
    }
    let number_width = area.width as usize - 1;
    let rows: Vec<Line> = lines
        .iter()
        .skip(offset)
        .take(height)
        .map(|line| {
            let number = if line.start == 0 {
                (line.logical + 1).to_string()
            } else {
                String::new()
            };
            Line::from(Span::styled(
                format!("{number:>number_width$} "),
                Style::default().fg(theme.dim).bg(theme.gutter_bg),
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(rows), area);
}

/// Turn the visible visual lines into styled rows, keeping syntax colours
/// across wrapped segments and highlighting the active text selection.
fn render_lines(
    file: &FileTab,
    lines: &[VisualLine],
    offset: usize,
    height: usize,
    theme: &Theme,
) -> Vec<Line<'static>> {
    let language = Language::from_path(&file.path);
    let highlight = language != Language::Plain && file.original.len() <= HIGHLIGHT_LIMIT;

    let mut source: Vec<Vec<(char, TokenKind)>> = Vec::new();
    if highlight {
        let text = file.input.text();
        let last_logical = lines
            .iter()
            .skip(offset)
            .take(height)
            .map(|line| line.logical)
            .max();
        let mut highlighter = Highlighter::new(&file.path);
        if let Some(last) = last_logical {
            for line in text.split('\n').take(last + 1) {
                let mut chars = Vec::new();
                for (kind, segment) in highlighter.highlight(line) {
                    for ch in segment.chars() {
                        chars.push((ch, kind));
                    }
                }
                source.push(chars);
            }
        }
    }

    let selection = file.selection_range();
    lines
        .iter()
        .skip(offset)
        .take(height)
        .map(|line| {
            let styles = source.get(line.logical);
            let mut spans = Vec::new();
            let mut run = String::new();
            let mut run_kind = TokenKind::Plain;
            let mut run_selected = false;
            let mut column = 0usize;
            for (position, ch) in line.chars.iter().enumerate() {
                let kind = styles
                    .and_then(|chars| chars.get(line.start + position))
                    .map(|(_, kind)| *kind)
                    .unwrap_or(TokenKind::Plain);
                let index = line.index + position;
                let selected = selection.is_some_and(|(start, end)| index >= start && index < end);
                if !run.is_empty() && (kind != run_kind || selected != run_selected) {
                    spans.push(Span::styled(
                        std::mem::take(&mut run),
                        token_style(theme, run_kind, run_selected),
                    ));
                }
                run_kind = kind;
                run_selected = selected;
                // ratatui drops control characters, so draw a tab as the spaces
                // it occupies; `Input` counts the same width for the caret.
                if *ch == '\t' {
                    let width = TAB_WIDTH - column % TAB_WIDTH;
                    run.extend(std::iter::repeat_n(' ', width));
                    column += width;
                } else {
                    run.push(*ch);
                    column += UnicodeWidthChar::width(*ch).unwrap_or(0).max(1);
                }
            }
            if !run.is_empty() {
                spans.push(Span::styled(
                    run,
                    token_style(theme, run_kind, run_selected),
                ));
            }
            Line::from(spans)
        })
        .collect()
}

fn token_style(theme: &Theme, kind: TokenKind, selected: bool) -> Style {
    let style = theme.token(kind);
    if selected {
        style.bg(theme.text_selection)
    } else {
        style
    }
}

fn draw_toolbar(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    file: &crate::app::FileTab,
    app: &App,
) {
    let mut spans = vec![
        Span::raw("  "),
        Span::styled(file.path.clone(), Style::default().fg(theme.text)),
    ];
    if file.dirty {
        spans.push(Span::styled(
            " ●",
            Style::default()
                .fg(theme.badge_modified)
                .add_modifier(Modifier::BOLD),
        ));
    }
    let hints = if app.file_editing {
        "ctrl+s save   esc view mode   "
    } else {
        "enter edit   "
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ThemeKind;
    use crate::input::Input;
    use ratatui::style::Color;

    fn file(path: &str, text: &str) -> FileTab {
        let mut input = Input::default();
        input.set(text);
        FileTab {
            path: path.to_string(),
            input,
            original: text.to_string(),
            dirty: false,
            offset: 0,
            selection: None,
            scroll_hold: false,
        }
    }

    #[test]
    fn rust_lines_get_keyword_colours() {
        let file = file("main.rs", "fn main() { let x = 1; }");
        let (lines, _) = file.input.layout_with_source(80);
        let theme = Theme::for_kind(ThemeKind::Dark);
        let rows = render_lines(&file, &lines, 0, 10, &theme);
        let colours: Vec<Color> = rows[0]
            .spans
            .iter()
            .filter_map(|span| span.style.fg)
            .collect();
        assert!(colours.contains(&theme.syntax_keyword));
        assert!(colours.contains(&theme.syntax_number));
    }

    #[test]
    fn wrapped_markdown_keeps_the_heading_colour() {
        let file = file("README.md", "# a heading that wraps over lines");
        let (lines, _) = file.input.layout_with_source(8);
        assert!(lines.len() > 1);
        let theme = Theme::for_kind(ThemeKind::Dark);
        let rows = render_lines(&file, &lines, 0, 10, &theme);
        for row in rows {
            for span in row.spans {
                if !span.content.trim().is_empty() {
                    assert_eq!(span.style.fg, Some(theme.syntax_heading));
                }
            }
        }
    }

    #[test]
    fn plain_text_files_are_not_tokenised() {
        let file = file("notes.txt", "fn main");
        let (lines, _) = file.input.layout_with_source(80);
        let theme = Theme::for_kind(ThemeKind::Dark);
        let rows = render_lines(&file, &lines, 0, 10, &theme);
        assert_eq!(rows[0].spans.len(), 1);
        assert_eq!(rows[0].spans[0].content, "fn main");
        assert_eq!(rows[0].spans[0].style.fg, Some(theme.text));
    }

    #[test]
    fn gutter_width_follows_the_line_number_digits() {
        assert_eq!(gutter_width(1), 3);
        assert_eq!(gutter_width(9), 3);
        assert_eq!(gutter_width(10), 3);
        assert_eq!(gutter_width(100), 4);
    }

    #[test]
    fn gutter_numbers_only_the_first_segment_of_a_wrapped_line() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;
        use ratatui::layout::Position;

        let mut input = Input::default();
        input.set("abcdefgh\nxy");
        let (lines, _) = input.layout_with_source(5);
        let theme = Theme::for_kind(ThemeKind::Dark);

        let backend = TestBackend::new(3, 3);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal
            .draw(|frame| {
                draw_gutter(frame, Rect::new(0, 0, 3, 3), &lines, 0, 3, &theme);
            })
            .expect("draw");

        let buffer = terminal.backend().buffer();
        let row = |y| {
            (0..3)
                .map(|x| buffer[Position::new(x, y)].symbol().to_string())
                .collect::<String>()
        };
        assert_eq!(row(0), " 1 ");
        assert_eq!(row(1), "   ");
        assert_eq!(row(2), " 2 ");
    }

    #[test]
    fn selected_characters_get_the_selection_background() {
        let mut file = file("main.rs", "fn main() {}\nsecond line");
        // The cursor starts at the end of the buffer; anchor the selection at 0.
        file.selection = Some(0);

        let (lines, _) = file.input.layout_with_source(80);
        let theme = Theme::for_kind(ThemeKind::Dark);
        let rows = render_lines(&file, &lines, 0, 10, &theme);
        let selected = rows
            .iter()
            .flat_map(|row| &row.spans)
            .filter(|span| span.style.bg == Some(theme.text_selection))
            .count();
        assert!(selected > 0);
        assert_eq!(rows[0].spans[0].style.bg, Some(theme.text_selection));
        assert_eq!(rows[1].spans[0].style.bg, Some(theme.text_selection));
    }

    #[test]
    fn tabs_are_drawn_as_the_spaces_they_occupy() {
        // ratatui drops `\t` from spans, so the renderer has to expand it or
        // the indentation disappears from every tab-indented file.
        let file = file("main.go", "\tfn main() {}");
        let (lines, _) = file.input.layout_with_source(80);
        let theme = Theme::for_kind(ThemeKind::Dark);
        let rows = render_lines(&file, &lines, 0, 10, &theme);
        let text: String = rows[0]
            .spans
            .iter()
            .flat_map(|span| span.content.chars())
            .collect();
        assert_eq!(text, format!("{}fn main() {{}}", " ".repeat(TAB_WIDTH)));
    }
}
