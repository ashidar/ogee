//! Rendering. The layout follows the Source Control view of modern editors: a flat
//! sidebar with the commit input at the top and change groups below, and a diff
//! editor on the right.

pub mod activity;
pub mod changes;
pub mod command_bar;
pub mod commit;
pub mod diff;
pub mod explorer;
pub mod file_icons;
pub mod file_view;
pub mod footer;
pub mod graph;
pub mod image_view;
pub mod menu;
pub mod overlay;
pub mod palette;
pub mod repositories;
pub mod search;
pub mod side_by_side;
pub mod tabs;
pub mod terminal;
pub mod theme;
pub mod toast;

use std::num::NonZeroU16;

use ratatui::Frame;
use ratatui::buffer::{Buffer, CellDiffOption, CellWidth};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::app::{Activity, App, TitleAction};

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    let theme = app.theme.clone();
    app.hits = crate::app::HitAreas::default();
    let had_kitty_image = app.drawn_kitty_image;
    app.drawn_kitty_image = false;

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.editor_bg)),
        area,
    );

    if area.height < 7 || area.width < 40 {
        frame.render_widget(
            Paragraph::new("Terminal too small for ogee").style(Style::default().fg(theme.text)),
            area,
        );
        if had_kitty_image {
            append_escape(
                frame.buffer_mut(),
                area,
                crate::image_preview::KITTY_DELETE_SEQUENCE,
            );
        }
        return;
    }

    // The command bar keeps the top row and the footer keeps the bottom row;
    // every other pane is laid out between them.
    let bar = Rect { height: 1, ..area };
    let footer_area = Rect {
        y: area.y + area.height - 1,
        height: 1,
        ..area
    };
    let body = Rect {
        y: area.y + 1,
        height: area.height - 2,
        ..area
    };
    command_bar::render(frame, bar, app);
    app.hits.command_bar = command_bar::rect(bar);

    app.terminal_width = body.width;
    let activity_width = app.activity_bar_width();
    let min_sidebar = 24u16
        .min(body.width.saturating_sub(activity_width + 1 + 24))
        .max(1);
    let max_sidebar = body
        .width
        .saturating_sub(activity_width + 1 + 30)
        .min(60)
        .max(min_sidebar);
    let default_sidebar =
        (u32::from(body.width.saturating_sub(activity_width)) * 32 / 100).clamp(30, 46) as u16;
    let sidebar_width = app
        .sidebar_width
        .unwrap_or(default_sidebar)
        .clamp(min_sidebar, max_sidebar);
    if app.sidebar_width.is_some() {
        app.sidebar_width = Some(sidebar_width);
    }

    let activity = Rect {
        width: activity_width,
        ..body
    };
    let sidebar = Rect {
        x: body.x + activity_width,
        width: sidebar_width,
        ..body
    };
    let separator = Rect {
        x: body.x + activity_width + sidebar_width,
        y: body.y,
        width: 1,
        height: body.height,
    };
    let main = Rect {
        x: body.x + activity_width + sidebar_width + 1,
        width: body
            .width
            .saturating_sub(activity_width + sidebar_width + 1),
        ..body
    };

    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        activity,
    );
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        sidebar,
    );
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.editor_bg)),
        main,
    );
    let divider_color = if app.resizing_sidebar || app.hover_divider {
        theme.accent
    } else {
        theme.panel_border
    };
    vertical_divider(frame, separator, divider_color, theme.sidebar_bg);
    app.hits.sidebar_divider = separator;
    activity::render(frame, activity, app);

    if app.activity == Activity::Git {
        let repos_header = if app.repos_visible { 1 } else { 0 };
        let repos_row = if app.repos_visible && app.repos_open {
            1
        } else {
            0
        };
        let changes_header = if app.changes_visible { 1 } else { 0 };
        let graph_header = if app.graph_visible { 1 } else { 0 };
        let graph_body = if app.graph_visible && app.graph_open && body.height >= 20 {
            (u32::from(body.height) * 28 / 100).clamp(4, 12) as u16
        } else {
            0
        };

        let input_width = sidebar.width.saturating_sub(6).max(8) as usize;
        let message_rows = if app.changes_visible && app.changes_open {
            app.message.layout(input_width).0.len().min(10)
        } else {
            1
        };
        let fixed =
            1 + repos_header + repos_row + changes_header + graph_header + graph_body + 3 + 1 + 2;
        let max_rows = body.height.saturating_sub(fixed).max(1) as usize;
        let input_rows = message_rows.min(max_rows);
        let input_height = input_rows as u16 + 2;
        let changes_block = if app.changes_visible && app.changes_open {
            input_height + 1
        } else {
            0
        };

        let rows = Layout::vertical([
            Constraint::Length(1), // view title
            Constraint::Length(repos_header),
            Constraint::Length(repos_row),
            Constraint::Length(changes_header),
            Constraint::Length(changes_block),
            if app.changes_visible && app.changes_open {
                Constraint::Min(3)
            } else {
                Constraint::Length(0)
            },
            Constraint::Length(graph_header),
            Constraint::Length(graph_body),
        ])
        .split(sidebar);

        draw_title(frame, rows[0], app);

        if app.repos_visible {
            repositories::render(frame, rows[1], (rows[2].height > 0).then_some(rows[2]), app);
        }

        if app.changes_visible {
            changes::render_header(frame, rows[3], app);
            if app.changes_open {
                let input = Rect {
                    x: sidebar.x + 1,
                    y: rows[4].y,
                    width: sidebar.width.saturating_sub(2),
                    height: rows[4].height,
                };
                commit::render(frame, input, app);
                changes::render(frame, rows[5], app);
            } else {
                app.list_view_height = 0;
            }
        } else {
            app.list_view_height = 0;
        }

        if app.graph_visible {
            graph::render(frame, rows[6], rows[7], app);
        } else {
            app.graph_view_height = 0;
        }
    } else if app.activity == Activity::Search {
        app.list_view_height = 0;
        app.graph_view_height = 0;
        search::render(frame, sidebar, app);
    } else if app.activity == Activity::Terminal {
        app.list_view_height = 0;
        app.graph_view_height = 0;
        terminal::render_sidebar(frame, sidebar, app);
    } else {
        app.list_view_height = 0;
        app.graph_view_height = 0;
        explorer::render(frame, sidebar, app);
    }

    let main_rows = Layout::vertical([
        Constraint::Length(1), // tabs
        Constraint::Min(1),    // editor
    ])
    .split(main);
    if app.activity == Activity::Terminal {
        terminal::render_header(frame, main_rows[0], app);
        frame.render_widget(
            Block::default().style(Style::default().bg(theme.sidebar_bg)),
            main_rows[1],
        );
        let inner = Rect {
            x: main_rows[1].x + 1,
            y: main_rows[1].y + 1,
            width: main_rows[1].width.saturating_sub(2),
            height: main_rows[1].height.saturating_sub(2),
        };
        terminal::render(frame, inner, app);
    } else {
        tabs::render(frame, main_rows[0], app);
        if app.active_file_tab().is_some() {
            file_view::render(frame, main_rows[1], app);
        } else if app.active_image_tab().is_some() {
            image_view::render(frame, main_rows[1], app);
        } else {
            diff::render(frame, main_rows[1], app);
        }
    }
    if app.activity == Activity::Git {
        menu::render(frame, sidebar, app);
        commit::render_options(frame, sidebar, app);
    }
    activity::render_menu(frame, body, app);
    footer::render(frame, footer_area, app);
    toast::render(frame, body, app);
    overlay::render(frame, area, app);
    palette::render(frame, body, app);

    if had_kitty_image && !app.drawn_kitty_image {
        append_escape(
            frame.buffer_mut(),
            area,
            crate::image_preview::KITTY_DELETE_SEQUENCE,
        );
    }
}

fn append_escape(buf: &mut Buffer, area: Rect, seq: &str) {
    let Some(cell) = buf.cell_mut(area.as_position()) else {
        return;
    };
    let width = NonZeroU16::new(cell.cell_width()).unwrap_or(NonZeroU16::MIN);
    let symbol = format!("{}{seq}", cell.symbol());
    cell.set_symbol(&symbol)
        .set_diff_option(CellDiffOption::ForcedWidth(width));
}

fn draw_title(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            "SOURCE CONTROL",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];

    let actions = [
        ("⟳", TitleAction::Refresh),
        ("?", TitleAction::Help),
        ("☰", TitleAction::Menu),
    ];
    let box_width = 3u16;
    let group_width = box_width * actions.len() as u16 + 1;
    let start = area.width.saturating_sub(group_width);
    let used = span_width(&spans) as u16;
    if start > used {
        spans.push(Span::raw(" ".repeat((start - used) as usize)));
    }

    for (index, (icon, action)) in actions.iter().enumerate() {
        let x = area.x + start + index as u16 * box_width;
        let rect = Rect {
            x,
            y: area.y,
            width: box_width,
            height: 1,
        };
        match action {
            TitleAction::Refresh => app.hits.title_refresh = rect,
            TitleAction::Help => app.hits.title_help = rect,
            TitleAction::Menu => app.hits.menu_button = rect,
        }

        let hovered = app.hover_title == Some(*action);
        let style = if hovered {
            Style::default().fg(theme.accent).bg(theme.hover)
        } else if *action == TitleAction::Menu && app.menu_open {
            Style::default().fg(theme.accent)
        } else {
            Style::default().fg(theme.dim)
        };
        spans.push(Span::styled(format!(" {icon} "), style));
    }

    let used = span_width(&spans) as u16;
    if used < area.width {
        spans.push(Span::raw(" ".repeat((area.width - used) as usize)));
    }
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
}

pub(crate) fn span_width(spans: &[Span]) -> usize {
    spans
        .iter()
        .map(|span| UnicodeWidthStr::width(span.content.as_ref()))
        .sum()
}

/// Pad a span list with spaces so a background style covers the whole row.
pub(crate) fn pad_spans(spans: &mut Vec<Span>, width: usize, style: Style) {
    let used = span_width(spans);
    if used < width {
        spans.push(Span::styled(" ".repeat(width - used), style));
    }
}

pub(crate) fn right_align(
    spans: &mut Vec<Span>,
    width: usize,
    right: impl Into<String>,
    style: Style,
) {
    let right = right.into();
    let used = span_width(spans) + UnicodeWidthStr::width(right.as_str());
    if used < width {
        spans.push(Span::raw(" ".repeat(width - used)));
    }
    spans.push(Span::styled(right, style));
}

/// Draw a thin vertical rule using a box-drawing glyph. Filling the whole cell
/// with a background makes the separator look like a solid bar, which is much
/// heavier than the hairline editors use.
pub(crate) fn vertical_divider(frame: &mut Frame, area: Rect, color: Color, background: Color) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let line = Line::from(Span::styled("│", Style::default().fg(color).bg(background)));
    let lines = vec![line; area.height as usize];
    frame.render_widget(Paragraph::new(lines), area);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::git::Repo;
    use crate::ui::theme::Theme;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Position;

    #[test]
    fn both_ogee_themes_draw_the_main_view() {
        for name in ["ogee", "ogee-paper"] {
            let dir = tempfile::tempdir().expect("tempdir");
            std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
            let repo = Repo::plain(dir.path()).expect("repo");
            let mut app = App::new(repo, Config::default()).expect("app");
            app.theme = Theme::for_name(name);

            let mut terminal = Terminal::new(TestBackend::new(90, 20)).expect("terminal");
            terminal.draw(|frame| draw(frame, &mut app)).expect("draw");

            assert_eq!(
                terminal.backend().buffer()[(0, 0)].bg,
                app.theme.editor_bg,
                "{name} should paint the window background"
            );
        }
    }

    #[test]
    fn toast_sits_above_the_footer() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let repo = Repo::plain(dir.path()).expect("repo");
        let mut app = App::new(repo, Config::default()).expect("app");
        app.set_info("Saved a.txt".to_string());

        let mut terminal = Terminal::new(TestBackend::new(80, 12)).expect("terminal");
        terminal.draw(|frame| draw(frame, &mut app)).expect("draw");
        let buffer = terminal.backend().buffer();
        let rows: Vec<String> = (0..buffer.area.height)
            .map(|y| {
                (0..buffer.area.width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect()
            })
            .collect();
        assert!(rows[10].contains("Saved a.txt"), "{rows:?}");
        assert!(!rows[11].contains("Saved a.txt"), "{rows:?}");
        assert!(rows[11].contains("j/k"), "{rows:?}");
    }

    #[test]
    fn vertical_divider_draws_a_thin_glyph_instead_of_a_filled_cell() {
        let backend = TestBackend::new(3, 3);
        let mut terminal = Terminal::new(backend).expect("terminal");
        terminal
            .draw(|frame| {
                vertical_divider(frame, Rect::new(1, 0, 1, 3), Color::Red, Color::Black);
            })
            .expect("draw");

        let buffer = terminal.backend().buffer();
        for y in 0..3 {
            let cell = &buffer[Position::new(1, y)];
            assert_eq!(cell.symbol(), "│");
            assert_eq!(cell.fg, Color::Red);
        }
    }
}
