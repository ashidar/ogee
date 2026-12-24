//! The always-visible command input, centred at the top of the window.
//!
//! It carries the palette's query while a list is open and a hint otherwise,
//! so the shortcuts stay discoverable. Clicking it opens the file picker.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthChar;

use crate::app::App;
use crate::ui::{pad_spans, right_align, vertical_divider};

/// The field is a pill of fixed width so it does not jump while typing.
const MIN_WIDTH: u16 = 30;
const MAX_WIDTH: u16 = 64;

const IDLE: &str = "Search files or run a command";
const IDLE_RIGHT: &str = "ctrl+p";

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
    let icons = app.config.icons;
    let focused = app.palette.is_some();
    // Hovering the idle field previews the focus cue, so the bar reads as a
    // button before it is clicked.
    let hovered = !focused && app.hover_command_bar;
    let active = focused || hovered;
    let background = if active {
        theme.input_bg_focus
    } else {
        theme.input_bg
    };
    frame.render_widget(
        Block::default().style(Style::default().bg(background)),
        field,
    );

    // While the palette is open the field is the focused input, so it gets the
    // same accent edge the search and commit fields show. The result list below
    // shares the field's width, which closes the box at the bottom.
    let field = if active {
        for x in [field.x, field.x + field.width - 1] {
            vertical_divider(
                frame,
                Rect {
                    x,
                    y: field.y,
                    width: 1,
                    height: 1,
                },
                theme.accent,
                background,
            );
        }
        Rect {
            x: field.x + 1,
            width: field.width - 2,
            ..field
        }
    } else {
        field
    };

    let Some(palette) = app.palette.as_mut() else {
        let hint = if hovered { theme.text } else { theme.dim };
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(
                crate::ui::activity::search_icon(icons),
                Style::default()
                    .fg(theme.accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(IDLE, Style::default().fg(hint)),
        ];
        if field.width > IDLE_RIGHT.chars().count() as u16 + IDLE.len() as u16 + 8 {
            right_align(
                &mut spans,
                field.width as usize,
                format!("{IDLE_RIGHT} "),
                Style::default().fg(hint),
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
    let prompt = palette.mode.prompt(icons);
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
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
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
    use super::rect;
    use crate::app::App;
    use crate::config::Config;
    use crate::git::Repo;
    use crate::palette::{Mode, Palette};
    use crate::ui::theme::Theme;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::Modifier;

    fn draw(palette: Option<Palette>, width: u16, height: u16) -> (Buffer, Theme) {
        draw_with(palette, false, width, height)
    }

    fn draw_with(
        palette: Option<Palette>,
        hover_command_bar: bool,
        width: u16,
        height: u16,
    ) -> (Buffer, Theme) {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let repo = Repo::plain(dir.path()).expect("repo");
        let mut app = App::new(repo, Config::default()).expect("app");
        app.palette = palette;
        app.hover_command_bar = hover_command_bar;
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");
        (terminal.backend().buffer().clone(), app.theme)
    }

    fn rows(buffer: &Buffer, width: u16, height: u16) -> Vec<String> {
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol().to_string())
                    .collect::<String>()
            })
            .collect()
    }

    fn screen(palette: Option<Palette>, width: u16, height: u16) -> Vec<String> {
        let (buffer, _) = draw(palette, width, height);
        rows(&buffer, width, height)
    }

    #[test]
    fn the_field_is_centred_and_always_visible() {
        let rows = screen(None, 90, 20);
        let top = &rows[0];
        assert!(top.contains("Search files or run a command"), "{top:?}");
        assert!(top.contains("ctrl+p"), "{top:?}");
        let left = top.find("Search").expect("hint");
        let right = top.len() - top.trim_end().len();
        assert!(left > 10, "the field starts too far left: {top:?}");
        assert!(right > 2, "the field runs to the right edge: {top:?}");
    }

    #[test]
    fn each_mode_draws_its_own_prompt_icon() {
        use crate::config::{IconStyle, ThemeKind};
        use crate::ui::activity::search_icon;

        let field = rect(Rect::new(0, 0, 90, 1));

        let (idle, _) = draw(None, 90, 20);
        assert_eq!(
            idle[(field.x + 1, field.y)].symbol(),
            search_icon(IconStyle::Nerd)
        );

        let (files, _) = draw(Some(Palette::files(vec![])), 90, 20);
        assert_eq!(
            files[(field.x + 2, field.y)].symbol(),
            search_icon(IconStyle::Nerd)
        );

        let (commands, _) = draw(Some(Palette::commands(&[], &[])), 90, 20);
        assert_eq!(commands[(field.x + 2, field.y)].symbol(), ">");

        let (themes, _) = draw(Some(Palette::themes(ThemeKind::AYU)), 90, 20);
        assert_eq!(themes[(field.x + 2, field.y)].symbol(), "◐");

        let (lines, _) = draw(Some(Palette::lines()), 90, 20);
        assert_eq!(lines[(field.x + 2, field.y)].symbol(), "↦");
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
    fn the_empty_file_list_shows_the_command_suggestion_first() {
        let rows = screen(Some(Palette::files(vec!["src/app.rs".to_string()])), 90, 20);
        assert!(rows[2].contains("> Type a command"), "{:?}", rows[2]);
        assert!(rows[3].contains("src/app.rs"), "{:?}", rows[3]);
    }

    #[test]
    fn the_open_field_gets_accent_rails_flush_with_the_list() {
        let (buffer, theme) = draw(Some(Palette::files(vec![])), 90, 20);
        let field = rect(Rect::new(0, 0, 90, 1));
        let left = (field.x, field.y);
        let right = (field.x + field.width - 1, field.y);
        assert_eq!(buffer[left].symbol(), "│");
        assert_eq!(buffer[right].symbol(), "│");
        assert_eq!(buffer[left].fg, theme.accent);
        assert_eq!(buffer[right].fg, theme.accent);
        assert_eq!(buffer[left].bg, theme.input_bg_focus);
        // The list below shares the field's width, so its corners meet the
        // rails and the two read as one focused box.
        assert_eq!(buffer[(left.0, 1)].symbol(), "┌");
        assert_eq!(buffer[(right.0, 1)].symbol(), "┐");
    }

    #[test]
    fn the_mode_name_is_accented_while_the_field_has_focus() {
        let (buffer, theme) = draw(Some(Palette::lines()), 90, 20);
        let text = rows(&buffer, 90, 20);
        let column = text[0].find("Go to Line").expect("mode name");
        let cell = &buffer[(column as u16, 0)];
        assert_eq!(cell.fg, theme.accent);
        assert!(cell.modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn the_idle_field_has_no_rails() {
        let (buffer, _) = draw(None, 90, 20);
        let field = rect(Rect::new(0, 0, 90, 1));
        assert_eq!(buffer[(field.x, field.y)].symbol(), " ");
        assert_eq!(buffer[(field.x + field.width - 1, field.y)].symbol(), " ");
    }

    #[test]
    fn hovering_the_idle_field_previews_the_focus_cue() {
        let (buffer, theme) = draw_with(None, true, 90, 20);
        let field = rect(Rect::new(0, 0, 90, 1));
        let left = (field.x, field.y);
        let right = (field.x + field.width - 1, field.y);
        assert_eq!(buffer[left].symbol(), "│");
        assert_eq!(buffer[right].symbol(), "│");
        assert_eq!(buffer[left].fg, theme.accent);
        assert_eq!(buffer[left].bg, theme.input_bg_focus);

        let text = rows(&buffer, 90, 20);
        assert!(
            text[0].contains("Search files or run a command"),
            "{:?}",
            text[0]
        );
        assert!(text[0].contains("ctrl+p"), "{:?}", text[0]);
        let column = text[0].find("Search").expect("hint");
        assert_eq!(buffer[(column as u16, 0)].fg, theme.text);
    }

    #[test]
    fn go_to_line_shows_no_list() {
        let (buffer, theme) = draw(Some(Palette::lines()), 90, 20);
        let rows = rows(&buffer, 90, 20);
        assert!(rows[0].contains("Go to Line"), "{:?}", rows[0]);
        assert!(
            !rows.iter().any(|row| row.contains('┌')),
            "{:?}",
            &rows[..4]
        );
        // No list means no bottom border to close the box, but the focused
        // field still shows its rails.
        let field = rect(Rect::new(0, 0, 90, 1));
        assert_eq!(buffer[(field.x, field.y)].symbol(), "│");
        assert_eq!(buffer[(field.x + field.width - 1, field.y)].symbol(), "│");
        assert_eq!(buffer[(field.x, field.y)].fg, theme.accent);
        assert_eq!(Mode::Lines.placeholder(), "Line number");
    }
}
