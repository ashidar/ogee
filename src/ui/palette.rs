//! The command palette: a top-centred input with a filtered result list.
//!
//! The same widget serves "go to file", the command list, the colour theme
//! picker and the "go to line" prompt; [`crate::palette::Mode`] decides the
//! title, the prompt and whether there is a list at all.

use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use unicode_width::UnicodeWidthChar;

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

    let width = (area.width * 3 / 5)
        .clamp(36, 84)
        .min(area.width.saturating_sub(4));
    if width < 24 || area.height < 6 {
        return;
    }

    let listed = palette.hits.len().min(MAX_ROWS as usize) as u16;
    let height = (listed + 3).min(area.height.saturating_sub(2));
    let area = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + 1,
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

    // Input row: padding, prompt, query. The query scrolls horizontally so the
    // caret stays visible on a narrow palette.
    let prompt = palette.mode.prompt();
    let prompt_width = UnicodeWidthChar::width(prompt.chars().next().unwrap_or(' ')).unwrap_or(1);
    let available = (inner.width as usize).saturating_sub(2 + prompt_width);
    let text: Vec<char> = palette.query.text().chars().collect();
    let caret = palette.query.cursor().min(text.len());

    let mut start = 0;
    while start < caret {
        let width: usize = text[start..caret]
            .iter()
            .map(|c| c.width().unwrap_or(0))
            .sum();
        if width < available {
            break;
        }
        start += 1;
    }
    let caret_column: usize = text[start..caret]
        .iter()
        .map(|c| c.width().unwrap_or(0))
        .sum();

    let mut shown = String::new();
    let mut used = 0;
    for c in &text[start..] {
        let width = c.width().unwrap_or(0);
        if used + width > available {
            break;
        }
        shown.push(*c);
        used += width;
    }

    let input_style = Style::default().fg(theme.text);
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
        spans.push(Span::styled(
            placeholder(palette.mode),
            Style::default().fg(theme.dim),
        ));
    } else {
        spans.push(Span::styled(shown, input_style));
    }
    pad_spans(&mut spans, inner.width as usize, Style::default());
    let input_row = Rect {
        x: inner.x,
        y: inner.y,
        width: inner.width,
        height: 1,
    };
    frame.render_widget(Paragraph::new(Line::from(spans)), input_row);

    // The hit list starts one row below the input.
    let list = Rect {
        x: inner.x,
        y: inner.y + 1,
        width: inner.width,
        height: inner.height.saturating_sub(1),
    };
    palette.view_height = list.height as usize;
    palette.ensure_visible();

    if palette.hits.is_empty() {
        if list.height > 0 {
            let row = Rect { height: 1, ..list };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    format!("   No matching {}", noun(palette.mode)),
                    Style::default().fg(theme.dim),
                ))),
                row,
            );
        }
    } else {
        for (offset, hit) in palette
            .hits
            .iter()
            .enumerate()
            .skip(palette.offset)
            .take(list.height as usize)
        {
            let row = Rect {
                x: list.x,
                y: list.y + (offset - palette.offset) as u16,
                width: list.width,
                height: 1,
            };
            render_entry(frame, row, &theme, palette, hit, offset == palette.cursor);
        }
    }

    let cursor_x = inner.x + 2 + prompt_width as u16 + caret_column as u16;
    frame.set_cursor_position(Position::new(cursor_x, inner.y));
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

    let mut spans = vec![Span::raw("   ")];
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

fn placeholder(mode: Mode) -> &'static str {
    match mode {
        Mode::Files => "Search files by name",
        Mode::Commands => "Type a command",
        Mode::Themes => "Choose a theme",
        Mode::Lines => "Line number",
    }
}

fn noun(mode: Mode) -> &'static str {
    match mode {
        Mode::Files => "files",
        Mode::Commands => "commands",
        Mode::Themes => "themes",
        Mode::Lines => "lines",
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::config::Config;
    use crate::git::Repo;
    use crate::palette::{Mode, Palette};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn app_with(dir: &std::path::Path) -> App {
        let repo = Repo::plain(dir).expect("repo");
        App::new(repo, Config::default()).expect("app")
    }

    fn dump(app: &mut App, width: u16, height: u16) -> String {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, app))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..height {
            for x in 0..width {
                out.push_str(buffer[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn renders_the_command_list() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = app_with(dir.path());
        app.palette = Some(Palette::commands(
            &crate::command::COMMANDS
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            &[],
        ));
        let screen = dump(&mut app, 90, 24);
        assert!(screen.contains("Commands"));
        assert!(screen.contains("Go to File..."));
        assert!(screen.contains("ctrl+p"));
    }

    #[test]
    fn renders_the_file_picker_with_a_query() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = app_with(dir.path());
        let mut palette = Palette::files(vec![
            "src/app.rs".to_string(),
            "src/ui/palette.rs".to_string(),
        ]);
        palette.query.set("pal");
        palette.refilter();
        app.palette = Some(palette);
        let screen = dump(&mut app, 90, 24);
        assert!(screen.contains("Go to File"));
        assert!(screen.contains("src/ui/palette.rs"));
        assert_eq!(app.palette.as_ref().map(|p| p.mode), Some(Mode::Files));
    }
}
