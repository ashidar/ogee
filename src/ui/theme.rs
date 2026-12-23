//! Colour palettes.
//!
//! `dark` is the editor palette ogee shipped with; `terminal` falls back to the
//! terminal's own 16 colours. The rest are ports of opencode's built-in themes,
//! generated into [`themes`] by `scripts/gen-themes.py`.

use ratatui::style::{Color, Modifier, Style};

use crate::syntax::TokenKind;

mod themes;

pub(crate) use themes::PALETTES;

/// The slots a ported theme fills. Everything else in [`Theme`] is derived, so
/// the generated table stays close to the source document.
pub(crate) struct Palette {
    pub name: &'static str,
    pub label: &'static str,
    pub background: Color,
    pub surface: Color,
    pub raised: Color,
    pub raised_high: Color,
    pub border: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub selection_text: Color,
    pub added_bg: Color,
    pub added_fg: Color,
    pub removed_bg: Color,
    pub removed_fg: Color,
    pub hunk_bg: Color,
    pub hunk_fg: Color,
    pub warning: Color,
    pub error: Color,
    pub info: Color,
    pub syntax_keyword: Color,
    pub syntax_type: Color,
    pub syntax_function: Color,
    pub syntax_string: Color,
    pub syntax_number: Color,
    pub syntax_comment: Color,
    pub syntax_heading: Color,
    pub syntax_link: Color,
    pub syntax_code: Color,
    pub match_bg: Color,
}

#[derive(Debug, Clone)]
pub struct Theme {
    pub sidebar_bg: Color,
    pub editor_bg: Color,
    pub input_bg: Color,
    pub input_bg_focus: Color,
    pub gutter_bg: Color,
    pub panel_border: Color,
    pub border_hover: Color,
    pub text: Color,
    pub dim: Color,
    pub selection: Color,
    pub inactive_selection: Color,
    pub text_selection: Color,
    pub hover: Color,
    pub selection_text: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub status_fg: Color,
    pub added_bg: Color,
    pub added_fg: Color,
    pub removed_bg: Color,
    pub removed_fg: Color,
    pub hunk_bg: Color,
    pub hunk_fg: Color,
    pub badge_modified: Color,
    pub badge_added: Color,
    pub badge_deleted: Color,
    pub badge_renamed: Color,
    pub badge_untracked: Color,
    pub badge_conflict: Color,
    pub syntax_keyword: Color,
    pub syntax_type: Color,
    pub syntax_function: Color,
    pub syntax_string: Color,
    pub syntax_number: Color,
    pub syntax_comment: Color,
    pub syntax_constant: Color,
    pub syntax_property: Color,
    pub syntax_heading: Color,
    pub syntax_link: Color,
    pub syntax_code: Color,
    pub search_match_bg: Color,
    pub search_match_fg: Color,
}

impl Theme {
    /// The palette for a configured theme name.
    pub fn for_kind(kind: crate::config::ThemeKind) -> Self {
        Self::for_name(kind.name())
    }

    /// The theme stored under `name`, falling back to the default palette when
    /// the name is not one of [`names`].
    pub fn for_name(name: &str) -> Self {
        match canonical(name) {
            Some("terminal") => Self::terminal(),
            Some("dark") | None => Self::dark(),
            Some(other) => PALETTES
                .iter()
                .find(|palette| palette.name == other)
                .map(Self::from_palette)
                .unwrap_or_else(Self::dark),
        }
    }

    /// Fill the slots a ported palette leaves out.
    fn from_palette(palette: &Palette) -> Self {
        Self {
            sidebar_bg: palette.surface,
            editor_bg: palette.background,
            input_bg: palette.raised,
            input_bg_focus: palette.raised_high,
            gutter_bg: palette.surface,
            panel_border: palette.border,
            border_hover: lighten(palette.border, 0.30),
            text: palette.text,
            dim: palette.muted,
            selection: palette.selection,
            inactive_selection: palette.raised_high,
            text_selection: palette.selection,
            hover: palette.raised_high,
            selection_text: palette.selection_text,
            accent: palette.accent,
            accent_hover: lighten(palette.accent, 0.18),
            status_fg: palette.text,
            added_bg: palette.added_bg,
            added_fg: palette.added_fg,
            removed_bg: palette.removed_bg,
            removed_fg: palette.removed_fg,
            hunk_bg: palette.hunk_bg,
            hunk_fg: palette.hunk_fg,
            badge_modified: palette.warning,
            badge_added: palette.added_fg,
            badge_deleted: palette.removed_fg,
            badge_renamed: palette.info,
            badge_untracked: palette.added_fg,
            badge_conflict: palette.error,
            syntax_keyword: palette.syntax_keyword,
            syntax_type: palette.syntax_type,
            syntax_function: palette.syntax_function,
            syntax_string: palette.syntax_string,
            syntax_number: palette.syntax_number,
            syntax_comment: palette.syntax_comment,
            // The source documents have no dedicated constant or property
            // tokens; these read closest to what the editor shows.
            syntax_constant: palette.syntax_number,
            syntax_property: palette.accent,
            syntax_heading: palette.syntax_heading,
            syntax_link: palette.syntax_link,
            syntax_code: palette.syntax_code,
            search_match_bg: palette.match_bg,
            search_match_fg: palette.background,
        }
    }

    fn dark() -> Self {
        Self {
            sidebar_bg: Color::Rgb(37, 37, 38),
            editor_bg: Color::Rgb(30, 30, 30),
            input_bg: Color::Rgb(60, 60, 60),
            input_bg_focus: Color::Rgb(69, 69, 69),
            gutter_bg: Color::Rgb(37, 37, 38),
            panel_border: Color::Rgb(60, 60, 60),
            border_hover: Color::Rgb(85, 85, 85),
            text: Color::Rgb(204, 204, 204),
            dim: Color::Rgb(133, 133, 133),
            selection: Color::Rgb(4, 57, 94),
            inactive_selection: Color::Rgb(55, 55, 61),
            text_selection: Color::Rgb(38, 79, 120),
            hover: Color::Rgb(42, 45, 46),
            selection_text: Color::Rgb(255, 255, 255),
            accent: Color::Rgb(0, 122, 204),
            accent_hover: Color::Rgb(17, 119, 187),
            status_fg: Color::Rgb(255, 255, 255),
            added_bg: Color::Rgb(36, 55, 34),
            added_fg: Color::Rgb(137, 209, 133),
            removed_bg: Color::Rgb(58, 36, 36),
            removed_fg: Color::Rgb(244, 135, 113),
            hunk_bg: Color::Rgb(38, 79, 120),
            hunk_fg: Color::Rgb(156, 194, 230),
            badge_modified: Color::Rgb(226, 192, 141),
            badge_added: Color::Rgb(129, 184, 139),
            badge_deleted: Color::Rgb(199, 78, 57),
            badge_renamed: Color::Rgb(115, 201, 145),
            badge_untracked: Color::Rgb(115, 201, 145),
            badge_conflict: Color::Rgb(228, 103, 107),
            syntax_keyword: Color::Rgb(86, 156, 214),
            syntax_type: Color::Rgb(78, 201, 176),
            syntax_function: Color::Rgb(220, 220, 170),
            syntax_string: Color::Rgb(206, 145, 120),
            syntax_number: Color::Rgb(181, 206, 168),
            syntax_comment: Color::Rgb(106, 153, 85),
            syntax_constant: Color::Rgb(79, 193, 255),
            syntax_property: Color::Rgb(156, 220, 254),
            syntax_heading: Color::Rgb(86, 156, 214),
            syntax_link: Color::Rgb(89, 161, 212),
            syntax_code: Color::Rgb(215, 186, 125),
            search_match_bg: Color::Rgb(97, 78, 0),
            search_match_fg: Color::Rgb(255, 255, 255),
        }
    }

    fn terminal() -> Self {
        Self {
            sidebar_bg: Color::Reset,
            editor_bg: Color::Reset,
            input_bg: Color::Reset,
            input_bg_focus: Color::Indexed(237),
            gutter_bg: Color::Indexed(236),
            panel_border: Color::DarkGray,
            border_hover: Color::Gray,
            text: Color::Reset,
            dim: Color::DarkGray,
            selection: Color::Blue,
            inactive_selection: Color::DarkGray,
            text_selection: Color::Indexed(24),
            hover: Color::Indexed(237),
            selection_text: Color::White,
            accent: Color::Cyan,
            accent_hover: Color::LightCyan,
            status_fg: Color::White,
            added_bg: Color::Reset,
            added_fg: Color::Green,
            removed_bg: Color::Reset,
            removed_fg: Color::Red,
            hunk_bg: Color::Reset,
            hunk_fg: Color::Magenta,
            badge_modified: Color::Yellow,
            badge_added: Color::Green,
            badge_deleted: Color::Red,
            badge_renamed: Color::Cyan,
            badge_untracked: Color::Green,
            badge_conflict: Color::Red,
            syntax_keyword: Color::Magenta,
            syntax_type: Color::Cyan,
            syntax_function: Color::Yellow,
            syntax_string: Color::Green,
            syntax_number: Color::LightGreen,
            syntax_comment: Color::DarkGray,
            syntax_constant: Color::LightCyan,
            syntax_property: Color::Cyan,
            syntax_heading: Color::LightBlue,
            syntax_link: Color::Blue,
            syntax_code: Color::LightYellow,
            search_match_bg: Color::Yellow,
            search_match_fg: Color::Black,
        }
    }

    pub fn badge(&self, badge: char) -> Color {
        match badge {
            'M' | 'T' => self.badge_modified,
            'A' => self.badge_added,
            'D' => self.badge_deleted,
            'R' | 'C' => self.badge_renamed,
            'U' => self.badge_conflict,
            '?' => self.badge_untracked,
            _ => self.text,
        }
    }

    /// Style for a highlighted source token.
    pub fn token(&self, kind: TokenKind) -> Style {
        match kind {
            TokenKind::Plain => Style::default().fg(self.text),
            TokenKind::Keyword => Style::default().fg(self.syntax_keyword),
            TokenKind::Type => Style::default().fg(self.syntax_type),
            TokenKind::Function => Style::default().fg(self.syntax_function),
            TokenKind::String => Style::default().fg(self.syntax_string),
            TokenKind::Number => Style::default().fg(self.syntax_number),
            TokenKind::Comment => Style::default().fg(self.syntax_comment),
            TokenKind::Constant => Style::default().fg(self.syntax_constant),
            TokenKind::Property => Style::default().fg(self.syntax_property),
            TokenKind::Heading => Style::default()
                .fg(self.syntax_heading)
                .add_modifier(Modifier::BOLD),
            TokenKind::Emphasis => Style::default()
                .fg(self.text)
                .add_modifier(Modifier::ITALIC),
            TokenKind::Link => Style::default()
                .fg(self.syntax_link)
                .add_modifier(Modifier::UNDERLINED),
            TokenKind::Code => Style::default().fg(self.syntax_code),
        }
    }
}

/// The canonical name for a configured theme, accepting the names in
/// [`names`] and the `vscode` alias for `dark`.
pub(crate) fn canonical(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("dark") || name.eq_ignore_ascii_case("vscode") {
        return Some("dark");
    }
    if name.eq_ignore_ascii_case("terminal") {
        return Some("terminal");
    }
    PALETTES
        .iter()
        .find(|palette| palette.name.eq_ignore_ascii_case(name))
        .map(|palette| palette.name)
}

/// Every theme name, in picker order: the built-ins first, then the ported
/// palettes alphabetically (the generator sorts them).
pub(crate) fn names() -> Vec<&'static str> {
    let mut names = vec!["dark", "terminal"];
    names.extend(PALETTES.iter().map(|palette| palette.name));
    names
}

/// The label shown in the theme picker.
pub(crate) fn label(name: &'static str) -> &'static str {
    match name {
        "dark" => "Dark (default)",
        "terminal" => "Terminal colours",
        other => PALETTES
            .iter()
            .find(|palette| palette.name == other)
            .map(|palette| palette.label)
            .unwrap_or(other),
    }
}

/// Blend a colour toward white, used for hover states the source document has
/// no token for.
fn lighten(color: Color, amount: f32) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    let mix = |channel: u8| -> u8 {
        let value = f32::from(channel);
        (value + (255.0 - value) * amount).round() as u8
    };
    Color::Rgb(mix(r), mix(g), mix(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_resolves_to_a_theme() {
        for name in names() {
            // `terminal` deliberately leaves everything to the terminal's own
            // colours, so there is nothing to compare.
            if name == "terminal" {
                continue;
            }
            let theme = Theme::for_name(name);
            assert_ne!(theme.text, theme.editor_bg, "{name} has no text contrast");
            assert_ne!(theme.accent, theme.editor_bg, "{name} has no accent");
        }
    }

    #[test]
    fn palettes_have_unique_names_and_labels() {
        let mut names: Vec<_> = PALETTES.iter().map(|palette| palette.name).collect();
        names.sort_unstable();
        let count = names.len();
        names.dedup();
        assert_eq!(names.len(), count, "duplicate palette names");

        let mut labels: Vec<_> = PALETTES.iter().map(|palette| palette.label).collect();
        labels.sort_unstable();
        let count = labels.len();
        labels.dedup();
        assert_eq!(labels.len(), count, "duplicate palette labels");
    }

    #[test]
    fn opencode_theme_names_are_accepted() {
        assert_eq!(canonical("tokyonight"), Some("tokyonight"));
        assert_eq!(canonical("TokyoNight"), Some("tokyonight"));
        assert_eq!(canonical("one-dark"), Some("one-dark"));
        assert_eq!(canonical("vscode"), Some("dark"));
        assert_eq!(canonical("nope"), None);
    }

    #[test]
    fn terminal_and_dark_stay_first_in_the_picker() {
        let names = names();
        assert_eq!(&names[..2], &["dark", "terminal"]);
    }

    #[test]
    fn unknown_names_fall_back_to_the_default() {
        let theme = Theme::for_name("nope");
        assert_eq!(theme.editor_bg, Theme::for_name("dark").editor_bg);
    }

    #[test]
    fn ported_palettes_keep_the_source_colours() {
        let theme = Theme::for_name("tokyonight");
        assert_eq!(theme.editor_bg, Color::Rgb(26, 27, 38));
        assert_eq!(theme.text, Color::Rgb(200, 211, 245));
        assert_eq!(theme.accent, Color::Rgb(130, 170, 255));
    }

    #[test]
    fn hover_colours_are_lighter_than_the_base() {
        for palette in PALETTES {
            let theme = Theme::from_palette(palette);
            let Color::Rgb(r, _, _) = theme.accent else {
                panic!("{} is not RGB", palette.name)
            };
            let Color::Rgb(hover, _, _) = theme.accent_hover else {
                panic!("{} hover is not RGB", palette.name)
            };
            assert!(hover >= r, "{} hover is darker", palette.name);
        }
    }
}
