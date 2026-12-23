//! The always-visible command input, centred at the top of the window.
//!
//! It carries the palette's query while a list is open and a hint otherwise,
//! so the shortcuts stay discoverable. Clicking it opens the command list.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::app::App;
use crate::ui::{pad_spans, right_align};

/// The field is a pill of fixed width so it does not jump while typing.
const MIN_WIDTH: u16 = 30;
const MAX_WIDTH: u16 = 64;

const IDLE: &str = "Search or run a command";
const IDLE_RIGHT: &str = "ctrl+shift+p";

/// Width of the field for a window of `area_width` columns.
pub fn width(area_width: u16) -> u16 {
    (area_width * 3 / 5)
        .clamp(MIN_WIDTH, MAX_WIDTH)
        .min(area_width.saturating_sub(4))
}

/// The field's rectangle inside the top row.
pub fn rect(top: Rect) -> Rect {
    let width = width(top.width);
    Rect {
        x: top.x + (top.width - width) / 2,
        y: top.y,
        width,
        height: 1,
    }
}

pub fn render(frame: &mut Frame, top: Rect, app: &mut App) {
    let field = rect(top);
    if field.width < 12 || field.height == 0 {
        return;
    }
    let theme = app.theme.clone();
    let background = if app.palette.is_some() {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        field,
    );

    let Some(palette) = app.palette.as_mut() else {
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(
                ">",
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(IDLE, Style::default().fg(theme.dim)),
        ];
        if field.width > IDLE_RIGHT.chars().count() as u16 + IDLE.len() as u16 + 8 {
            right_align(
                &mut spans,
                field.width as usize,
                format!("{IDLE_RIGHT} "),
                Style::default().fg(theme.dim),
            );
        } else {
            pad_spans(&mut spans, field.width as usize, Style::default());
        }
        frame.render_widget(Paragraph::new(Line::from(spans)), field);
        return;
    };

    // The mode name sits on the right; keep room for it so the query never
    // runs into it.
    let label = palette.mode.name();
    let reserved = if field.width > 44 {
        label.chars().count() + 2
    } else {
        0
    };
    let prompt = palette.mode.prompt();
    let prompt_width = UnicodeWidthChar::width(prompt.chars().next().unwrap_or(' ')).unwrap_or(1);
    let available = (field.width as usize).saturating_sub(2 + prompt_width + reserved);

    let text: Vec<char> = palette.query.text().chars().collect();
    let caret = palette.query.cursor().min(text.len());
    let (shown, caret_column) = window(&text, caret, available);
    let placeholder = palette.mode.placeholder();

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            prompt,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    if shown.is_empty() && caret == 0 {
        spans.push(Span::styled(placeholder, Style::default().fg(theme.dim)));
    } else {
        spans.push(Span::styled(shown, Style::default().fg(theme.text)));
    }
    if reserved > 0 {
        right_align(
            &mut spans,
            field.width as usize,
            format!("{label} "),
            Style::default().fg(theme.dim),
        );
    } else {
        pad_spans(&mut spans, field.width as usize, Style::default());
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), field);

    frame.set_cursor_position(Position::new(
        field.x + 2 + prompt_width as u16 + caret_column as u16,
        field.y,
    ));
}

/// Clip the query to `width` columns, scrolling so the caret stays visible.
/// Returns the visible text and the caret's column inside it.
fn window(text: &[char], caret: usize, width: usize) -> (String, usize) {
    let mut start = 0;
    while start < caret {
        let used: usize = text[start..caret]
            .iter()
            .map(|c| c.width().unwrap_or(0))
            .sum();
        if used < width {
            break;
        }
        start += 1;
    }
    let caret_column = text[start..caret]
        .iter()
        .map(|c| c.width().unwrap_or(0))
        .sum();
    let mut shown = String::new();
    let mut used = 0;
    for c in &text[start..] {
        let cell = c.width().unwrap_or(0);
        if used + cell > width {
            break;
        }
        shown.push(*c);
        used += cell;
    }
    (shown, caret_column)
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::config::Config;
    use crate::git::Repo;
    use crate::palette::{Mode, Palette};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn screen(palette: Option<Palette>, width: u16, height: u16) -> Vec<String> {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let repo = Repo::plain(dir.path()).expect("repo");
        let mut app = App::new(repo, Config::default()).expect("app");
        app.palette = palette;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn the_field_is_centred_and_always_visible() {
        let rows = screen(None, 90, 20);
        let top = &rows[0];
        assert!(top.contains("Search or run a command"), "{top:?}");
        assert!(top.contains("ctrl+shift+p"), "{top:?}");
        let left = top.find("Search").expect("hint");
        let right = top.len() - top.trim_end().len();
        assert!(left > 10, "the field starts too far left: {top:?}");
        assert!(right > 2, "the field runs to the right edge: {top:?}");
    }

    #[test]
    fn the_field_carries_the_query_and_the_list_sits_below_it() {
        let mut palette = Palette::files(vec!["src/app.rs".to_string()]);
        palette.query.set("app");
        palette.refilter();
        let rows = screen(Some(palette), 90, 20);
        assert!(rows[0].contains("app"), "{:?}", rows[0]);
        assert!(rows[0].contains("Files"), "{:?}", rows[0]);
        assert!(rows[1].contains("Go to File"), "{:?}", rows[1]);
        assert!(rows[2].contains("src/app.rs"), "{:?}", rows[2]);
    }

    #[test]
    fn go_to_line_shows_no_list() {
        let rows = screen(Some(Palette::lines()), 90, 20);
        assert!(rows[0].contains("Go to Line"), "{:?}", rows[0]);
        assert!(
            !rows.iter().any(|row| row.contains('┌')),
            "{:?}",
            &rows[..4]
        );
        assert_eq!(Mode::Lines.placeholder(), "Line number");
    }
}
