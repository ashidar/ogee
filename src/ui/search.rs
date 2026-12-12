//! Search view: query, replacement, file filters and grouped results.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::app::{App, Focus, SearchButton};
use crate::search::{Search, SearchField, SearchRow};
use crate::ui::theme::Theme;
use crate::ui::{pad_spans, right_align};

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    app.list_view_height = 0;
    app.hits.search_rows.clear();
    if area.width == 0 || area.height == 0 {
        return;
    }

    let show_replace = app.search.show_replace;
    let show_filters = app.search.show_filters;
    let mut constraints = vec![
        Constraint::Length(1), // header
        Constraint::Length(3), // query
        Constraint::Length(1), // filter toolbar
    ];
    if show_replace {
        constraints.push(Constraint::Length(3)); // replacement
    }
    if show_filters {
        constraints.push(Constraint::Length(3)); // include
        constraints.push(Constraint::Length(3)); // exclude
    }
    if show_replace {
        constraints.push(Constraint::Length(1)); // replace all
    }
    constraints.push(Constraint::Length(1)); // summary
    constraints.push(Constraint::Min(1)); // results
    let rows = Layout::vertical(constraints).split(area);

    let mut row = 0usize;
    draw_header(frame, rows[row], &theme, app);
    row += 1;

    draw_query_row(frame, rows[row], &theme, app);
    row += 1;

    draw_filters_toolbar(frame, rows[row], &theme, app);
    row += 1;

    let indent = field_indent(area.width);
    let field_area = |rect: Rect| Rect {
        x: rect.x + indent,
        width: rect.width.saturating_sub(indent),
        ..rect
    };

    if show_replace {
        let field = field_area(rows[row]);
        app.hits.search_replace = field;
        let cursor = draw_boxed_field(
            frame,
            field,
            &theme,
            &app.search.replace,
            "Replace",
            app.search.field == Some(SearchField::Replace),
            0,
        );
        show_cursor(frame, cursor, app);
        row += 1;
    }

    if show_filters {
        let field = field_area(rows[row]);
        app.hits.search_include = field;
        let cursor = draw_boxed_field(
            frame,
            field,
            &theme,
            &app.search.include,
            "files to include",
            app.search.field == Some(SearchField::Include),
            0,
        );
        show_cursor(frame, cursor, app);
        row += 1;

        let field = field_area(rows[row]);
        app.hits.search_exclude = field;
        let cursor = draw_boxed_field(
            frame,
            field,
            &theme,
            &app.search.exclude,
            "files to exclude",
            app.search.field == Some(SearchField::Exclude),
            0,
        );
        show_cursor(frame, cursor, app);
        row += 1;
    }

    if show_replace {
        draw_replace_button(frame, field_area(rows[row]), &theme, app);
        row += 1;
    }

    draw_summary(frame, rows[row], &theme, app);
    row += 1;

    app.search.view_height = rows[row].height as usize;
    app.search.ensure_visible();
    draw_results(frame, rows[row], &theme, app);
}

fn draw_header(frame: &mut Frame, area: Rect, theme: &Theme, app: &App) {
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            "SEARCH",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];
    if app.search.total > 0 && !app.search.searching {
        right_align(
            &mut spans,
            area.width as usize,
            format!("{} ", app.search.total),
            Style::default().fg(theme.dim),
        );
    }
    pad_spans(&mut spans, area.width as usize, Style::default());
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
}

fn draw_query_row(frame: &mut Frame, area: Rect, theme: &Theme, app: &mut App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let active = app.search.field == Some(SearchField::Query);
    let background = if active {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };

    // VS Code puts the replace chevron to the left of the search box.
    let chevron_width = field_indent(area.width);
    let chevron = Rect {
        x: area.x,
        y: area.y + area.height.saturating_sub(1) / 2,
        width: chevron_width,
        height: 1,
    };
    if chevron_width > 0 {
        app.hits.search_toggle_replace = chevron;
        draw_toggle(
            frame,
            chevron,
            if app.search.show_replace {
                "▾"
            } else {
                "▸"
            },
            false,
            app.hover_search_button == Some(SearchButton::ToggleReplace),
            theme.sidebar_bg,
            theme,
        );
    }

    let box_area = Rect {
        x: area.x + chevron_width,
        width: area.width.saturating_sub(chevron_width),
        ..area
    };
    let inner = boxed_inner(box_area);
    let toggle_width = if inner.width >= 8 { 2 } else { 0 };
    let right_reserved = if toggle_width > 0 {
        toggle_width + 1
    } else {
        0
    };
    app.hits.search_query = box_area;
    let cursor = draw_boxed_field(
        frame,
        box_area,
        theme,
        &app.search.query,
        "Search",
        active,
        right_reserved,
    );
    show_cursor(frame, cursor, app);

    if toggle_width > 0 && inner.width > 0 {
        let case = Rect {
            x: inner.x + inner.width - 1 - toggle_width,
            y: inner.y,
            width: toggle_width,
            height: 1,
        };
        app.hits.search_match_case = case;
        draw_toggle(
            frame,
            case,
            "Aa",
            app.search.match_case,
            app.hover_search_button == Some(SearchButton::MatchCase),
            background,
            theme,
        );
    }
}

fn draw_filters_toolbar(frame: &mut Frame, area: Rect, theme: &Theme, app: &mut App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
    let button_width = 3u16.min(area.width);
    let button = Rect {
        x: area.x + area.width - button_width,
        y: area.y,
        width: button_width,
        height: 1,
    };
    app.hits.search_toggle_filters = button;
    let active =
        app.search.show_filters || !app.search.include.is_empty() || !app.search.exclude.is_empty();
    let hovered = app.hover_search_button == Some(SearchButton::ToggleFilters);
    let background = if hovered {
        theme.hover
    } else {
        theme.sidebar_bg
    };
    let foreground = if active { theme.accent } else { theme.dim };
    frame.render_widget(
        Paragraph::new("☰")
            .alignment(ratatui::layout::Alignment::Center)
            .style(Style::default().fg(foreground).bg(background)),
        button,
    );
}

fn draw_toggle(
    frame: &mut Frame,
    area: Rect,
    label: &str,
    enabled: bool,
    hovered: bool,
    background: ratatui::style::Color,
    theme: &Theme,
) {
    let foreground = if enabled {
        theme.accent
    } else if hovered {
        theme.text
    } else {
        theme.dim
    };
    let background = if hovered { theme.hover } else { background };
    let mut style = Style::default().fg(foreground).bg(background);
    if enabled {
        style = style.add_modifier(Modifier::BOLD);
    }
    frame.render_widget(
        Paragraph::new(label)
            .alignment(ratatui::layout::Alignment::Center)
            .style(style),
        area,
    );
}

/// The search box is indented to leave room for the replace chevron. The
/// replace and filter fields line up with it.
fn field_indent(width: u16) -> u16 {
    if width >= 8 { 2 } else { 0 }
}

fn boxed_inner(area: Rect) -> Rect {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .inner(area)
}

/// Draw a rounded, bordered single-line input like the Source Control commit
/// message box.
fn draw_boxed_field(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    input: &crate::input::Input,
    placeholder: &str,
    active: bool,
    right_reserved: u16,
) -> Option<Position> {
    if area.height < 3 || area.width < 4 {
        return draw_field(frame, area, theme, input, placeholder, active, false);
    }
    let background = if active {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    let border = if active {
        theme.accent
    } else {
        theme.panel_border
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(border))
        .style(Style::default().bg(background));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height == 0 || inner.width == 0 {
        return None;
    }
    let text_area = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2 + right_reserved),
        ..inner
    };
    draw_field_text(frame, text_area, theme, input, placeholder, active)
}

/// Draw the text and cursor of a single-line field inside `area`.
fn draw_field_text(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    input: &crate::input::Input,
    placeholder: &str,
    active: bool,
) -> Option<Position> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let background = if active {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        area,
    );
    let width = area.width as usize;
    let text = input.text();
    let chars: Vec<char> = text.chars().collect();

    if chars.is_empty() {
        let mut spans = vec![Span::styled(
            placeholder.to_string(),
            Style::default()
                .fg(theme.dim)
                .add_modifier(Modifier::ITALIC),
        )];
        pad_spans(&mut spans, width, Style::default());
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(Style::default().bg(background)),
            area,
        );
        return active.then_some(Position::new(area.x, area.y));
    }

    let cursor = input.cursor().min(chars.len());
    let cursor_x: usize = chars[..cursor].iter().map(|ch| char_width(*ch)).sum();
    let mut start = 0usize;
    let mut start_x = 0usize;
    if active {
        while start < cursor && cursor_x - start_x >= width {
            start_x += char_width(chars[start]);
            start += 1;
        }
    }

    let mut visible = String::new();
    let mut used = 0usize;
    for ch in chars.iter().skip(start) {
        let size = char_width(*ch);
        if used + size > width {
            break;
        }
        visible.push(*ch);
        used += size;
    }

    let mut spans = vec![Span::styled(visible, Style::default().fg(theme.text))];
    pad_spans(&mut spans, width, Style::default());
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(background)),
        area,
    );

    active.then(|| {
        let column = cursor_x
            .saturating_sub(start_x)
            .min(width.saturating_sub(1));
        Position::new(area.x + column as u16, area.y)
    })
}

/// Compact single-line input used when there is no room for a bordered box.
fn draw_field(
    frame: &mut Frame,
    area: Rect,
    theme: &Theme,
    input: &crate::input::Input,
    placeholder: &str,
    active: bool,
    hovered: bool,
) -> Option<Position> {
    if area.width == 0 || area.height == 0 {
        return None;
    }
    let background = if active {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        area,
    );

    let bar = if active {
        theme.accent
    } else if hovered {
        theme.border_hover
    } else {
        theme.panel_border
    };
    frame.render_widget(
        Paragraph::new("▎").style(Style::default().fg(bar).bg(background)),
        Rect {
            x: area.x,
            y: area.y,
            width: 1,
            height: 1,
        },
    );

    let text_area = Rect {
        x: area.x + 1,
        width: area.width.saturating_sub(1),
        ..area
    };
    draw_field_text(frame, text_area, theme, input, placeholder, active)
}

fn show_cursor(frame: &mut Frame, cursor: Option<Position>, app: &App) {
    if app.confirm.is_some() || app.overlay.is_some() || app.rename.is_some() {
        return;
    }
    if let Some(position) = cursor {
        frame.set_cursor_position(position);
    }
}

fn draw_replace_button(frame: &mut Frame, area: Rect, theme: &Theme, app: &mut App) {
    if area.height == 0 || area.width < 13 {
        return;
    }
    let label = "Replace All";
    let width = UnicodeWidthStr::width(label) as u16 + 2;
    if width > area.width {
        return;
    }
    let rect = Rect {
        x: area.x + area.width - width,
        y: area.y,
        width,
        height: 1,
    };
    app.hits.search_replace_all = rect;

    let enabled = !app.search.query.is_empty();
    let hovered = app.hover_search_button == Some(SearchButton::ReplaceAll);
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
        Paragraph::new(label)
            .alignment(ratatui::layout::Alignment::Center)
            .style(
                Style::default()
                    .fg(foreground)
                    .bg(background)
                    .add_modifier(Modifier::BOLD),
            ),
        rect,
    );

    let hint_width = rect.x.saturating_sub(area.x);
    if hint_width >= 12 {
        let mut spans = vec![Span::styled(" ctrl+enter", Style::default().fg(theme.dim))];
        pad_spans(&mut spans, hint_width as usize, Style::default());
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
            Rect {
                x: area.x,
                y: area.y,
                width: hint_width,
                height: 1,
            },
        );
    }
}

fn draw_summary(frame: &mut Frame, area: Rect, theme: &Theme, app: &App) {
    let search = &app.search;
    let mut spans = vec![Span::raw(" ")];
    if search.query.is_empty() {
        spans.push(Span::styled(
            "Type to search",
            Style::default()
                .fg(theme.dim)
                .add_modifier(Modifier::ITALIC),
        ));
    } else if search.searching {
        spans.push(Span::styled(
            "Searching…",
            Style::default().fg(theme.accent),
        ));
    } else if !search.searched {
        spans.push(Span::styled(
            "Press enter to search",
            Style::default()
                .fg(theme.dim)
                .add_modifier(Modifier::ITALIC),
        ));
    } else if search.total == 0 {
        spans.push(Span::styled("No results", Style::default().fg(theme.dim)));
    } else {
        spans.push(Span::styled(
            format!(
                "{} result{} in {} file{}",
                search.total,
                if search.total == 1 { "" } else { "s" },
                search.files.len(),
                if search.files.len() == 1 { "" } else { "s" },
            ),
            Style::default().fg(theme.dim),
        ));
        if search.truncated {
            spans.push(Span::styled(
                " · truncated",
                Style::default().fg(theme.badge_modified),
            ));
        }
    }
    pad_spans(&mut spans, area.width as usize, Style::default());
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
}

fn draw_results(frame: &mut Frame, area: Rect, theme: &Theme, app: &mut App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let search = &app.search;
    if search.rows.is_empty() {
        let message = if search.query.is_empty() {
            "Enter a query to search the working tree"
        } else if search.searching {
            "Searching…"
        } else if search.searched {
            "No results found"
        } else {
            "Press enter to search"
        };
        let mut spans = vec![Span::raw(" ")];
        spans.push(Span::styled(message, Style::default().fg(theme.dim)));
        pad_spans(&mut spans, area.width as usize, Style::default());
        frame.render_widget(
            Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
            area,
        );
        return;
    }

    let width = area.width as usize;
    let height = area.height as usize;
    let start = search.offset.min(search.rows.len());
    let end = (start + height).min(search.rows.len());
    let mut lines = Vec::with_capacity(end.saturating_sub(start));
    let mut hits = Vec::with_capacity(end.saturating_sub(start));

    for (offset, row) in search.rows[start..end].iter().enumerate() {
        let index = start + offset;
        let y = area.y + offset as u16;
        let selected = index == search.selected;
        let hovered = app.hover_search_row == Some(index);
        let background = if selected {
            Some(if app.focus == Focus::Changes {
                theme.selection
            } else {
                theme.inactive_selection
            })
        } else if hovered {
            Some(theme.hover)
        } else {
            None
        };

        let mut spans = match row {
            SearchRow::File(file_index) => file_row(search, *file_index, width, theme, app),
            SearchRow::Match { file, index } => match_row(search, *file, *index, width, theme),
        };
        pad_spans(&mut spans, width, Style::default());

        let mut line = Line::from(spans);
        if let Some(background) = background {
            let foreground = if selected {
                theme.selection_text
            } else {
                theme.text
            };
            line = line.style(Style::default().bg(background).fg(foreground));
        }
        lines.push(line);
        hits.push((
            Rect {
                x: area.x,
                y,
                width: area.width,
                height: 1,
            },
            index,
        ));
    }

    frame.render_widget(
        Paragraph::new(lines).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
    app.hits.search_rows = hits;
}

fn file_row(
    search: &Search,
    index: usize,
    width: usize,
    theme: &Theme,
    app: &App,
) -> Vec<Span<'static>> {
    let Some(file) = search.files.get(index) else {
        return vec![Span::raw(" ")];
    };
    let name = file
        .path
        .rsplit_once('/')
        .map(|(_, name)| name)
        .unwrap_or(&file.path);
    let (icon, color) = crate::ui::file_icons::file_icon(name, app.config.icons);
    let count = format!("{} ", file.matches.len());
    let prefix = 1 + 2 + UnicodeWidthStr::width(icon) + 1;
    let path_width = width.saturating_sub(prefix + UnicodeWidthStr::width(count.as_str()));
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            if file.expanded { "▾ " } else { "▸ " },
            Style::default().fg(theme.dim),
        ),
        Span::styled(
            format!("{icon} "),
            Style::default().fg(color.unwrap_or(theme.dim)),
        ),
        Span::styled(
            fit_path(&file.path, path_width),
            Style::default().fg(theme.text),
        ),
    ];
    right_align(&mut spans, width, count, Style::default().fg(theme.dim));
    spans
}

/// Shorten a path to fit `max` columns, ending in an ellipsis when clipped.
fn fit_path(text: &str, max: usize) -> String {
    if UnicodeWidthStr::width(text) <= max {
        return text.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let width = char_width(ch);
        if used + width + 1 > max {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

fn match_row(
    search: &Search,
    file_index: usize,
    match_index: usize,
    width: usize,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let Some(file) = search.files.get(file_index) else {
        return vec![Span::raw(" ")];
    };
    let Some(hit) = file.matches.get(match_index) else {
        return vec![Span::raw(" ")];
    };
    let mut spans = vec![
        Span::raw("   "),
        Span::styled(
            format!("{:>4} ", hit.line + 1),
            Style::default().fg(theme.dim),
        ),
    ];
    let available = width.saturating_sub(8);
    if available > 0 {
        push_snippet(&mut spans, &hit.text, hit.start, hit.end, available, theme);
    }
    spans
}

/// Append a clipped snippet, with the matched characters highlighted.
fn push_snippet(
    spans: &mut Vec<Span<'static>>,
    text: &str,
    start: usize,
    end: usize,
    width: usize,
    theme: &Theme,
) {
    let chars: Vec<char> = text.chars().collect();
    let trim = chars
        .iter()
        .position(|ch| !ch.is_whitespace())
        .unwrap_or(chars.len());
    let from = trim.min(start);
    let highlight = Style::default()
        .fg(theme.search_match_fg)
        .bg(theme.search_match_bg);
    let normal = Style::default().fg(theme.text);

    let mut used = 0usize;
    for (index, ch) in chars.iter().enumerate().skip(from) {
        let size = char_width(*ch);
        if used + size > width {
            break;
        }
        let style = if index >= start && index < end {
            highlight
        } else {
            normal
        };
        let symbol = if *ch == '\t' { ' ' } else { *ch };
        spans.push(Span::styled(symbol.to_string(), style));
        used += size;
    }
}

fn char_width(ch: char) -> usize {
    UnicodeWidthChar::width(ch).unwrap_or(0).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Activity;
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
                text.push_str(buffer[Position::new(x, y)].symbol());
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn renders_fields_and_grouped_results() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join("src/main.rs"),
            "fn main() {\n    let needle = 1;\n}\n",
        )
        .expect("file");

        let mut app = app_for(dir.path());
        app.activity = Activity::Search;
        app.search.field = Some(SearchField::Query);
        app.search.query.set("needle");
        let request = app.search.request();
        let results = crate::search::find(&app.repo, &request).expect("search");
        let query = request.query.clone();
        app.search.apply(results, query);

        let area = Rect::new(0, 0, 44, 14);
        let mut terminal = Terminal::new(TestBackend::new(44, 14)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");

        let text = screen_text(&terminal, area);
        assert!(text.contains("SEARCH"));
        assert!(text.contains("needle"));
        assert!(text.contains("src/main.rs"));
        assert!(text.contains('╭'));
        assert!(!app.hits.search_rows.is_empty());
        assert!(app.hits.search_toggle_replace.x < app.hits.search_query.x);
        assert!(app.hits.search_toggle_filters.y > app.hits.search_query.y);
        assert_eq!(app.hits.search_toggle_filters.right(), area.right());
    }

    #[test]
    fn the_full_layout_draws_the_search_sidebar() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "needle\n").expect("file");
        let mut app = app_for(dir.path());
        app.activity = Activity::Search;
        app.search.field = Some(SearchField::Query);
        app.search.query.set("needle");
        let request = app.search.request();
        let results = crate::search::find(&app.repo, &request).expect("search");
        let query = request.query.clone();
        app.search.apply(results, query);

        let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");

        let text = screen_text(&terminal, Rect::new(0, 0, 80, 24));
        assert!(text.contains("SEARCH"));
        assert!(text.contains("a.txt"));
        assert_ne!(app.hits.activity_search.width, 0);
    }

    #[test]
    fn filters_are_hidden_until_the_burger_is_pressed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = app_for(dir.path());
        app.activity = Activity::Search;

        let area = Rect::new(0, 0, 44, 14);
        let mut terminal = Terminal::new(TestBackend::new(44, 14)).expect("terminal");
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");
        assert_eq!(app.hits.search_include.width, 0);
        assert_ne!(app.hits.search_toggle_filters.width, 0);
        let text = screen_text(&terminal, area);
        assert!(text.contains('☰'));
        assert!(!text.contains("files to include"));

        app.search.show_filters = true;
        terminal
            .draw(|frame| render(frame, area, &mut app))
            .expect("draw");
        assert_ne!(app.hits.search_include.width, 0);
        assert_ne!(app.hits.search_exclude.width, 0);
        let text = screen_text(&terminal, area);
        assert!(text.contains("files to include"));
        assert!(text.contains("files to exclude"));
    }

    #[test]
    fn long_paths_are_clipped_for_the_result_count() {
        assert_eq!(fit_path("src/main.rs", 20), "src/main.rs");
        assert_eq!(fit_path("src/main.rs", 5), "src/…");
        assert_eq!(fit_path("anything", 0), "");
    }

    #[test]
    fn narrow_and_short_areas_do_not_panic() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = app_for(dir.path());
        app.activity = Activity::Search;

        for (width, height) in [(10, 3), (20, 6), (8, 1)] {
            let area = Rect::new(0, 0, width, height);
            let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
            terminal
                .draw(|frame| render(frame, area, &mut app))
                .expect("draw");
        }
    }
}
