//! Context-sensitive keyboard hints along the bottom row.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use unicode_width::UnicodeWidthStr;

use crate::app::{Activity, App, Confirm, Focus};
use crate::search::SearchField;
use crate::ui::pad_spans;

#[derive(Debug, Clone, Copy)]
pub struct Hint {
    pub keys: &'static str,
    pub label: &'static str,
}

const fn hint(keys: &'static str, label: &'static str) -> Hint {
    Hint { keys, label }
}

const PALETTE: &[Hint] = &[
    hint("up/down", "move"),
    hint("enter", "open"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("esc", "close"),
];

const RENAME: &[Hint] = &[
    hint("enter", "apply"),
    hint("esc", "cancel"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
];

const CONFIRM: &[Hint] = &[hint("enter/y", "confirm"), hint("n/esc", "cancel")];

const QUIT_UNSAVED: &[Hint] = &[
    hint("enter/s", "save & quit"),
    hint("d", "discard & quit"),
    hint("esc", "cancel"),
];

const OVERLAY: &[Hint] = &[
    hint("j/k", "scroll"),
    hint("pgup/pgdn", "page"),
    hint("esc", "close"),
];

const ACTIVITY_MENU: &[Hint] = &[
    hint("j/k", "move"),
    hint("enter", "toggle"),
    hint("esc", "close"),
];

const TERMINAL: &[Hint] = &[
    hint("ctrl+`", "toggle"),
    hint("ctrl+shift+e/f/g", "leave"),
    hint("enter", "restart"),
];

const COMMIT_EDIT: &[Hint] = &[
    hint("enter", "commit"),
    hint("shift+enter", "newline"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("esc", "cancel"),
];

const COMMIT_OPTIONS: &[Hint] = &[
    hint("j/k", "move"),
    hint("enter", "select"),
    hint("esc", "close"),
];

const SECTION_MENU: &[Hint] = &[
    hint("j/k", "move"),
    hint("enter", "toggle"),
    hint("esc", "close"),
];

const SEARCH_MENU: &[Hint] = &[
    hint("j/k", "move"),
    hint("enter", "toggle"),
    hint("esc", "close"),
];

const SEARCH_QUERY: &[Hint] = &[
    hint("enter", "search"),
    hint("tab", "next field"),
    hint("ctrl+h", "replace"),
    hint("ctrl+shift+h", "filters"),
    hint("alt+c", "case"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("esc", "results"),
];

const SEARCH_REPLACE: &[Hint] = &[
    hint("enter", "replace all"),
    hint("tab", "next field"),
    hint("ctrl+h", "replace field"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("esc", "results"),
];

const SEARCH_RESULTS: &[Hint] = &[
    hint("enter", "open"),
    hint("h/l", "collapse/expand"),
    hint("ctrl+enter", "replace all"),
    hint("ctrl+h", "replace"),
    hint("/", "query"),
    hint("?", "help"),
];

const FILE_FIND: &[Hint] = &[
    hint("enter", "next"),
    hint("shift+enter", "prev"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("esc", "close"),
];

const FILE_EDIT: &[Hint] = &[
    hint("ctrl+s", "save"),
    hint("ctrl+z", "undo"),
    hint("ctrl+v", "paste"),
    hint("ctrl+c", "copy"),
    hint("ctrl+f", "find"),
    hint("ctrl+y", "redo"),
    hint("esc", "view"),
];

const FILE_VIEW: &[Hint] = &[
    hint("enter", "edit"),
    hint("ctrl+f", "find"),
    hint("tab", "changes"),
    hint("?", "help"),
];

const IMAGE_VIEW: &[Hint] = &[hint("tab", "changes"), hint("?", "help")];

const EXPLORER: &[Hint] = &[
    hint("j/k", "move"),
    hint("enter", "open"),
    hint("h/l", "collapse/expand"),
    hint("ctrl+p", "files"),
    hint("?", "help"),
];

const GIT_CHANGES: &[Hint] = &[
    hint("space", "stage"),
    hint("c", "commit"),
    hint("d", "discard"),
    hint("s", "stage all"),
    hint("u", "unstage all"),
    hint("tab", "graph/diff"),
    hint("?", "help"),
];

const DIFF: &[Hint] = &[
    hint("space", "apply"),
    hint("v", "select"),
    hint("t", "layout"),
    hint("w", "wrap"),
    hint("[ / ]", "split"),
    hint("?", "help"),
];

const GRAPH: &[Hint] = &[
    hint("j/k", "commits"),
    hint("g/G", "top/bottom"),
    hint("tab", "diff"),
    hint("?", "help"),
];

/// The hint set for the current UI state. More specific modes come first so the
/// footer matches the same priority as `App::on_key`.
pub fn hints(app: &App) -> &'static [Hint] {
    if app.palette.is_some() {
        return PALETTE;
    }
    if app.rename.is_some() {
        return RENAME;
    }
    if app.activity_menu_open {
        return ACTIVITY_MENU;
    }
    if let Some(confirm) = &app.confirm {
        return if matches!(confirm, Confirm::QuitUnsaved(_)) {
            QUIT_UNSAVED
        } else {
            CONFIRM
        };
    }
    if app.overlay.is_some() {
        return OVERLAY;
    }
    if app.activity == Activity::Terminal {
        return TERMINAL;
    }
    if app.editing {
        return COMMIT_EDIT;
    }
    if app.commit_options_open {
        return COMMIT_OPTIONS;
    }
    if app.menu_open {
        return SECTION_MENU;
    }
    if app.activity == Activity::Search && app.search_menu_open {
        return SEARCH_MENU;
    }
    if app.activity == Activity::Search
        && let Some(field) = app.search.field
    {
        return match field {
            SearchField::Replace => SEARCH_REPLACE,
            _ => SEARCH_QUERY,
        };
    }
    let find_in_file = app.focus == Focus::Diff && app.active_file_tab().is_some();
    if app.file_find.open && find_in_file {
        return FILE_FIND;
    }
    if app.file_editing && app.active_file_tab().is_some() {
        return FILE_EDIT;
    }
    if app.active_file_tab().is_some() && app.focus == Focus::Diff {
        return FILE_VIEW;
    }
    if app.active_image_tab().is_some() && app.focus == Focus::Diff {
        return IMAGE_VIEW;
    }
    match app.activity {
        Activity::Files => EXPLORER,
        Activity::Search => SEARCH_RESULTS,
        Activity::Git => match app.focus {
            Focus::Changes => GIT_CHANGES,
            Focus::Diff => DIFF,
            Focus::Graph => GRAPH,
        },
        Activity::Terminal => TERMINAL,
    }
}

pub fn render(frame: &mut Frame, area: Rect, app: &App) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let theme = &app.theme;
    let width = area.width as usize;
    let max_content = width.saturating_sub(1);
    let mut selected = Vec::new();
    let mut used = 0usize;

    for hint in hints(app) {
        let hint_width = UnicodeWidthStr::width(hint.keys) + 1 + UnicodeWidthStr::width(hint.label);
        let separator_width = if selected.is_empty() { 0 } else { 3 };
        if used + separator_width + hint_width > max_content {
            break;
        }
        selected.push(hint);
        used += separator_width + hint_width;
    }

    let padding = width.saturating_sub(used + 1);
    let mut spans = vec![Span::raw(" ".repeat(padding))];
    for (index, hint) in selected.into_iter().enumerate() {
        if index > 0 {
            spans.push(Span::styled(" | ", Style::default().fg(theme.panel_border)));
        }
        spans.push(Span::styled(
            hint.keys,
            Style::default()
                .fg(theme.accent)
                .add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.label, Style::default().fg(theme.dim)));
    }

    pad_spans(&mut spans, width, Style::default());
    frame.render_widget(
        Paragraph::new(Line::from(spans)).style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, ThemeKind};
    use crate::git::Repo;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn plain_app(dir: &std::path::Path) -> App {
        let repo = Repo::plain(dir).expect("repo");
        App::new(
            repo,
            Config {
                watch: false,
                theme: ThemeKind::DARK,
                ..Config::default()
            },
        )
        .expect("app")
    }

    fn screen(terminal: &Terminal<TestBackend>) -> String {
        let buffer = terminal.backend().buffer();
        let mut text = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn hints_follow_the_active_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc\n").expect("file");
        let mut app = plain_app(dir.path());
        assert!(hints(&app).iter().any(|hint| hint.keys == "ctrl+p"));

        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = false;
        assert!(hints(&app).iter().any(|hint| hint.label == "edit"));
        app.file_editing = true;
        assert!(hints(&app).iter().any(|hint| hint.label == "save"));

        app.file_find.open = true;
        assert!(hints(&app).iter().any(|hint| hint.label == "next"));

        app.file_find.open = false;
        app.file_editing = false;
        app.activity = Activity::Search;
        app.search.field = Some(SearchField::Query);
        assert!(hints(&app).iter().any(|hint| hint.label == "search"));

        app.palette = Some(crate::palette::Palette::files(Vec::new()));
        assert!(hints(&app).iter().any(|hint| hint.label == "close"));
    }

    #[test]
    fn footer_draws_hints_and_clips_to_the_width() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app = plain_app(dir.path());
        let mut terminal = Terminal::new(TestBackend::new(80, 1)).expect("terminal");
        terminal
            .draw(|frame| render(frame, frame.area(), &app))
            .expect("draw");
        let text = screen(&terminal);
        assert!(text.contains("j/k move"), "{text}");
        assert!(text.contains("ctrl+p"), "{text}");

        let mut terminal = Terminal::new(TestBackend::new(14, 1)).expect("terminal");
        terminal
            .draw(|frame| render(frame, frame.area(), &app))
            .expect("draw");
        let text = screen(&terminal);
        assert!(text.contains("j/k"), "{text}");
        assert!(!text.contains("ctrl+p"), "{text}");
    }
}
