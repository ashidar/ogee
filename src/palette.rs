//! State for the palette: file picker, command list, colour themes and the
//! "go to line" prompt all share one input and one result list.

use crate::command::{COMMANDS, Command, CommandId};
use crate::config::{IconStyle, ThemeKind};
use crate::fuzzy;
use crate::input::Input;

/// What the palette is currently listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Files,
    Commands,
    Themes,
    Lines,
}

impl Mode {
    /// Title shown in the palette's top border.
    pub fn title(self) -> &'static str {
        match self {
            Mode::Files => " Go to File ",
            Mode::Commands => " Commands ",
            Mode::Themes => " Color Theme ",
            Mode::Lines => " Go to Line ",
        }
    }

    /// Prefix drawn before the query. Only the command list uses `>`, which is
    /// also the key that opens it from the file list, so the prefix always
    /// matches the mode being typed into.
    pub fn prompt(self, icons: IconStyle) -> &'static str {
        match self {
            Mode::Files => crate::ui::activity::search_icon(icons),
            Mode::Commands => ">",
            Mode::Themes => "◐",
            Mode::Lines => "↦",
        }
    }

    /// Short name shown at the right of the command bar.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Files => "Files",
            Mode::Commands => "Commands",
            Mode::Themes => "Theme",
            Mode::Lines => "Go to Line",
        }
    }

    /// Dim placeholder drawn while the query is empty.
    pub fn placeholder(self) -> &'static str {
        match self {
            Mode::Files => "Search files by name",
            Mode::Commands => "Type a command",
            Mode::Themes => "Choose a theme",
            Mode::Lines => "Line number",
        }
    }

    /// Hint drawn at the bottom of the list.
    pub fn hint(self) -> &'static str {
        match self {
            Mode::Files => "enter open · > commands · esc cancel",
            Mode::Commands => "enter run · esc cancel",
            Mode::Themes => "↑↓ preview · enter apply · esc cancel",
            Mode::Lines => "enter go · esc cancel",
        }
    }
}

/// One row of the palette.
#[derive(Debug, Clone)]
pub enum Entry {
    Command(&'static Command),
    /// The top suggestion in the empty file picker: Enter switches to the
    /// command list, like typing `>`.
    OpenCommands,
    Theme {
        kind: ThemeKind,
        label: &'static str,
        /// Whether this is the theme in use.
        current: bool,
    },
    File(String),
}

impl Entry {
    /// Text the query is matched against and the row shows.
    pub fn label(&self) -> &str {
        match self {
            Entry::Command(command) => command.title,
            Entry::OpenCommands => "> Type a command",
            Entry::Theme { label, .. } => label,
            Entry::File(path) => path,
        }
    }

    /// Right-hand column: the direct key, or the slash alias when there is
    /// none.
    pub fn shortcut(&self) -> &str {
        match self {
            Entry::Command(command) => {
                if command.keys.is_empty() {
                    command.alias
                } else {
                    command.keys
                }
            }
            Entry::Theme { current: true, .. } => "current",
            Entry::OpenCommands | Entry::Theme { .. } | Entry::File(_) => "",
        }
    }
}

/// A filtered entry and the characters to highlight.
#[derive(Debug, Clone)]
pub struct Hit {
    pub index: usize,
    pub score: i64,
    pub indices: Vec<usize>,
}

/// The colour themes the picker offers: the built-ins first, then the ported
/// palettes alphabetically. [`ThemeKind::all`] owns the order.
#[derive(Debug)]
pub struct Palette {
    pub mode: Mode,
    pub query: Input,
    pub entries: Vec<Entry>,
    /// Entries passing the filter, best match first.
    pub hits: Vec<Hit>,
    pub cursor: usize,
    pub offset: usize,
    pub view_height: usize,
    pub hover: Option<usize>,
}

impl Palette {
    fn new(mode: Mode, entries: Vec<Entry>) -> Self {
        let mut palette = Self {
            mode,
            query: Input::default(),
            entries,
            hits: Vec::new(),
            cursor: 0,
            offset: 0,
            view_height: 0,
            hover: None,
        };
        palette.refilter();
        palette
    }

    /// Commands the app can run right now, with the recently used ones first.
    pub fn commands(available: &[CommandId], recent: &[CommandId]) -> Self {
        let mut entries = Vec::with_capacity(available.len());
        for id in recent {
            if available.contains(id)
                && let Some(command) = COMMANDS.iter().find(|command| command.id == *id)
            {
                entries.push(Entry::Command(command));
            }
        }
        for command in COMMANDS {
            if available.contains(&command.id) && !recent.contains(&command.id) {
                entries.push(Entry::Command(command));
            }
        }
        Self::new(Mode::Commands, entries)
    }

    /// Every working-tree file, matched by path. While the query is empty the
    /// command suggestion sits on top.
    pub fn files(paths: Vec<String>) -> Self {
        let mut entries = vec![Entry::OpenCommands];
        entries.extend(paths.into_iter().map(Entry::File));
        Self::new(Mode::Files, entries)
    }

    /// The colour themes the picker offers, with the cursor on `current`.
    pub fn themes(current: ThemeKind) -> Self {
        let entries: Vec<Entry> = ThemeKind::all()
            .into_iter()
            .map(|kind| Entry::Theme {
                kind,
                label: kind.label(),
                current: kind == current,
            })
            .collect();
        let mut palette = Self::new(Mode::Themes, entries);
        if let Some(position) = palette.hits.iter().position(|hit| {
            matches!(
                palette.entries.get(hit.index),
                Some(Entry::Theme { current: true, .. })
            )
        }) {
            palette.cursor = position;
            palette.ensure_visible();
        }
        palette
    }

    /// The "go to line" prompt lists nothing; the query is the line number.
    pub fn lines() -> Self {
        Self::new(Mode::Lines, Vec::new())
    }

    /// Rebuild the filtered order from the query. Scores sort the rows, but the
    /// sort is stable, so entries with equal scores keep their order (which is
    /// what puts recent commands first for an empty query).
    pub fn refilter(&mut self) {
        self.hits.clear();
        if self.mode == Mode::Lines {
            return;
        }

        let query = self.query.text();
        let slash = query.strip_prefix('/');
        for (index, entry) in self.entries.iter().enumerate() {
            let matched = match (entry, slash) {
                (Entry::Command(command), Some(rest)) => {
                    match fuzzy::matches(rest, command.alias.trim_start_matches('/')) {
                        Some((score, _)) => Some((score + 10, Vec::new())),
                        // Fall back to the title so `/word wrap` still works.
                        None => fuzzy::matches(rest, command.title),
                    }
                }
                (Entry::Command(command), None) => {
                    fuzzy::matches(&query, command.title).or_else(|| {
                        fuzzy::matches(&query, command.alias.trim_start_matches('/'))
                            .map(|(score, _)| (score, Vec::new()))
                    })
                }
                (Entry::OpenCommands, _) => query.is_empty().then_some((i64::MAX, Vec::new())),
                (Entry::Theme { label, .. }, _) => fuzzy::matches(&query, label),
                (Entry::File(path), _) => fuzzy::matches(&query, path),
            };
            if let Some((score, indices)) = matched {
                self.hits.push(Hit {
                    index,
                    score,
                    indices,
                });
            }
        }
        self.hits.sort_by_key(|hit| std::cmp::Reverse(hit.score));
        self.cursor = 0;
        self.offset = 0;
        self.hover = None;
    }

    /// The row the cursor is on.
    pub fn selected(&self) -> Option<&Hit> {
        self.hits.get(self.cursor)
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let hit = self.selected()?;
        self.entries.get(hit.index)
    }

    pub fn move_by(&mut self, delta: isize) {
        if self.hits.is_empty() {
            return;
        }
        let last = self.hits.len() - 1;
        let cursor = self.cursor.saturating_add_signed(delta).min(last);
        self.cursor = cursor;
        self.ensure_visible();
    }

    pub fn page(&mut self, direction: isize) {
        let rows = self.view_height.max(1) as isize;
        self.move_by(direction * rows);
    }

    /// Keep the cursor inside the visible window.
    pub fn ensure_visible(&mut self) {
        let height = self.view_height.max(1);
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + height {
            self.offset = self.cursor + 1 - height;
        }
        let last = self.hits.len().saturating_sub(height);
        self.offset = self.offset.min(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(palette: &Palette) -> Vec<&str> {
        palette
            .hits
            .iter()
            .filter_map(|hit| palette.entries.get(hit.index))
            .map(Entry::label)
            .collect()
    }

    fn all_available() -> Vec<CommandId> {
        COMMANDS.iter().map(|command| command.id).collect()
    }

    #[test]
    fn each_mode_has_its_own_prompt() {
        assert_eq!(
            Mode::Files.prompt(IconStyle::Nerd),
            crate::ui::activity::search_icon(IconStyle::Nerd)
        );
        assert_eq!(
            Mode::Files.prompt(IconStyle::Unicode),
            crate::ui::activity::search_icon(IconStyle::Unicode)
        );
        assert_eq!(Mode::Commands.prompt(IconStyle::Nerd), ">");
        assert_eq!(Mode::Themes.prompt(IconStyle::Nerd), "◐");
        assert_eq!(Mode::Lines.prompt(IconStyle::Nerd), "↦");
    }

    #[test]
    fn empty_query_lists_recent_commands_first() {
        let available = all_available();
        let recent = [CommandId::Theme, CommandId::Help];
        let palette = Palette::commands(&available, &recent);
        let titles = titles(&palette);
        assert_eq!(titles[0], "Preferences: Color Theme");
        assert_eq!(titles[1], "Help: Show Key Bindings");
        assert_eq!(titles.len(), COMMANDS.len());
    }

    #[test]
    fn unavailable_commands_are_dropped() {
        let available = [CommandId::Help, CommandId::Quit];
        let palette = Palette::commands(&available, &[]);
        assert_eq!(
            titles(&palette),
            vec!["Help: Show Key Bindings", "Workbench: Quit"]
        );
    }

    #[test]
    fn typing_ranks_the_best_match_first() {
        let available = all_available();
        let mut palette = Palette::commands(&available, &[]);
        palette.query.set("theme");
        palette.refilter();
        assert_eq!(titles(&palette)[0], "Preferences: Color Theme");
    }

    #[test]
    fn slash_matches_aliases() {
        let available = all_available();
        let mut palette = Palette::commands(&available, &[]);
        palette.query.set("/help");
        palette.refilter();
        let titles = titles(&palette);
        assert_eq!(titles.len(), 1);
        assert_eq!(titles[0], "Help: Show Key Bindings");
    }

    #[test]
    fn slash_falls_back_to_titles() {
        let available = all_available();
        let mut palette = Palette::commands(&available, &[]);
        palette.query.set("/word wrap");
        palette.refilter();
        let titles = titles(&palette);
        assert_eq!(titles[0], "View: Toggle Word Wrap");
    }

    #[test]
    fn a_query_that_matches_nothing_leaves_no_rows() {
        let available = all_available();
        let mut palette = Palette::commands(&available, &[]);
        palette.query.set("zzzz");
        palette.refilter();
        assert!(palette.hits.is_empty());
        assert!(palette.selected_entry().is_none());
    }

    #[test]
    fn the_empty_file_list_offers_commands_first() {
        let mut palette = Palette::files(vec!["src/app.rs".to_string()]);
        assert_eq!(
            palette.selected_entry().map(Entry::label),
            Some("> Type a command")
        );
        assert_eq!(titles(&palette)[1], "src/app.rs");

        // Once a query is typed the suggestion drops out and the first file
        // takes the cursor.
        palette.query.set("app");
        palette.refilter();
        assert_eq!(
            palette.selected_entry().map(Entry::label),
            Some("src/app.rs")
        );
    }

    #[test]
    fn files_match_on_the_path() {
        let mut palette = Palette::files(vec![
            "src/app.rs".to_string(),
            "src/ui/palette.rs".to_string(),
            "README.md".to_string(),
        ]);
        palette.query.set("uipal");
        palette.refilter();
        assert_eq!(palette.hits.len(), 1);
        assert_eq!(
            palette.selected_entry().map(Entry::label),
            Some("src/ui/palette.rs")
        );
    }

    #[test]
    fn themes_list_every_kind() {
        let palette = Palette::themes(ThemeKind::DARK);
        assert_eq!(palette.hits.len(), ThemeKind::all().len());
    }

    #[test]
    fn the_theme_picker_starts_on_the_active_theme() {
        let palette = Palette::themes(ThemeKind::from_name("tokyonight").expect("theme"));
        match palette.selected_entry() {
            Some(Entry::Theme { kind, current, .. }) => {
                assert_eq!(kind.name(), "tokyonight");
                assert!(current);
            }
            other => panic!("expected the active theme, got {other:?}"),
        }
    }

    #[test]
    fn cursor_stays_inside_the_hits() {
        let available = all_available();
        let mut palette = Palette::commands(&available, &[]);
        palette.view_height = 5;
        palette.move_by(-1);
        assert_eq!(palette.cursor, 0);
        for _ in 0..palette.hits.len() * 2 {
            palette.move_by(1);
        }
        assert_eq!(palette.cursor, palette.hits.len() - 1);
        assert!(palette.offset + palette.view_height >= palette.hits.len());
    }
}
