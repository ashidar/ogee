//! Colour palettes.
//!
//! `ayu` is the default warm amber palette, ported from Ike Kurghinyan's theme.
//! `ogee` and `ogee-paper` are hand-written ink-and-cream palettes, `dark` is
//! the VS Code-style palette ogee used to ship with, and `terminal` falls back
//! to the terminal's own 16 colours. The rest are ports of opencode's built-in
//! themes, generated into [`themes`] by `scripts/gen-themes.py`.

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
    pub search_current_bg: Color,
}

fn color_luminance(color: Color) -> Option<f32> {
    let Color::Rgb(r, g, b) = color else {
        return None;
    };
    Some(0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b))
}

/// Mix `overlay` into `base` by `amount` (0.0 keeps `base`, 1.0 is all overlay).
fn blend(base: Color, overlay: Color, amount: f32) -> Color {
    let (Color::Rgb(br, bg, bb), Color::Rgb(or, og, ob)) = (base, overlay) else {
        return base;
    };
    let mix = |base: u8, overlay: u8| -> u8 {
        (f32::from(base) * (1.0 - amount) + f32::from(overlay) * amount).round() as u8
    };
    Color::Rgb(mix(br, or), mix(bg, og), mix(bb, ob))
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
            Some("ogee") => Self::ogee(),
            Some("ogee-paper") => Self::ogee_paper(),
            Some("dark") => Self::dark(),
            Some(other) => PALETTES
                .iter()
                .find(|palette| palette.name == other)
                .map(Self::from_palette)
                .unwrap_or_else(|| Self::for_kind(crate::config::ThemeKind::default())),
            None => Self::for_kind(crate::config::ThemeKind::default()),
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
            // Tint the background instead of recolouring the text, so syntax
            // colours stay intact like an editor's find highlights.
            search_match_bg: blend(palette.background, palette.warning, 0.25),
            search_current_bg: blend(palette.background, palette.accent, 0.48),
        }
    }

    /// The ogee palette: the icon's ink background and cream text with a
    /// verdigris accent.
    fn ogee() -> Self {
        Self {
            sidebar_bg: Color::Rgb(17, 22, 29),
            editor_bg: Color::Rgb(13, 17, 23),
            input_bg: Color::Rgb(26, 34, 44),
            input_bg_focus: Color::Rgb(36, 46, 59),
            gutter_bg: Color::Rgb(17, 22, 29),
            panel_border: Color::Rgb(42, 52, 65),
            border_hover: Color::Rgb(61, 76, 94),
            text: Color::Rgb(244, 241, 232),
            dim: Color::Rgb(145, 154, 164),
            selection: Color::Rgb(36, 65, 63),
            inactive_selection: Color::Rgb(30, 39, 50),
            text_selection: Color::Rgb(42, 74, 70),
            hover: Color::Rgb(28, 37, 48),
            selection_text: Color::Rgb(244, 241, 232),
            accent: Color::Rgb(95, 179, 161),
            accent_hover: Color::Rgb(119, 196, 179),
            status_fg: Color::Rgb(13, 17, 23),
            added_bg: Color::Rgb(18, 41, 28),
            added_fg: Color::Rgb(124, 203, 138),
            removed_bg: Color::Rgb(46, 22, 24),
            removed_fg: Color::Rgb(226, 139, 139),
            hunk_bg: Color::Rgb(23, 50, 74),
            hunk_fg: Color::Rgb(156, 196, 228),
            badge_modified: Color::Rgb(216, 179, 106),
            badge_added: Color::Rgb(124, 203, 138),
            badge_deleted: Color::Rgb(226, 139, 139),
            badge_renamed: Color::Rgb(127, 180, 217),
            badge_untracked: Color::Rgb(124, 203, 138),
            badge_conflict: Color::Rgb(226, 139, 139),
            syntax_keyword: Color::Rgb(230, 195, 132),
            syntax_type: Color::Rgb(156, 207, 216),
            syntax_function: Color::Rgb(240, 217, 168),
            syntax_string: Color::Rgb(168, 201, 154),
            syntax_number: Color::Rgb(217, 166, 196),
            syntax_comment: Color::Rgb(124, 135, 148),
            syntax_constant: Color::Rgb(127, 180, 217),
            syntax_property: Color::Rgb(95, 179, 161),
            syntax_heading: Color::Rgb(230, 195, 132),
            syntax_link: Color::Rgb(95, 179, 161),
            syntax_code: Color::Rgb(168, 201, 154),
            search_match_bg: Color::Rgb(90, 74, 30),
            search_current_bg: Color::Rgb(50, 90, 85),
        }
    }

    /// The light counterpart: cream paper, ink text and a deeper verdigris.
    fn ogee_paper() -> Self {
        Self {
            sidebar_bg: Color::Rgb(234, 229, 217),
            editor_bg: Color::Rgb(244, 241, 232),
            input_bg: Color::Rgb(222, 215, 200),
            input_bg_focus: Color::Rgb(209, 200, 182),
            gutter_bg: Color::Rgb(234, 229, 217),
            panel_border: Color::Rgb(194, 184, 165),
            border_hover: Color::Rgb(169, 158, 137),
            text: Color::Rgb(13, 17, 23),
            dim: Color::Rgb(72, 82, 92),
            selection: Color::Rgb(207, 227, 221),
            inactive_selection: Color::Rgb(216, 209, 191),
            text_selection: Color::Rgb(185, 216, 208),
            hover: Color::Rgb(224, 217, 201),
            selection_text: Color::Rgb(13, 17, 23),
            accent: Color::Rgb(24, 107, 94),
            accent_hover: Color::Rgb(20, 96, 85),
            status_fg: Color::Rgb(244, 241, 232),
            added_bg: Color::Rgb(221, 240, 223),
            added_fg: Color::Rgb(30, 107, 54),
            removed_bg: Color::Rgb(244, 220, 220),
            removed_fg: Color::Rgb(160, 58, 58),
            hunk_bg: Color::Rgb(220, 233, 245),
            hunk_fg: Color::Rgb(32, 92, 138),
            badge_modified: Color::Rgb(138, 90, 0),
            badge_added: Color::Rgb(30, 107, 54),
            badge_deleted: Color::Rgb(160, 58, 58),
            badge_renamed: Color::Rgb(32, 92, 138),
            badge_untracked: Color::Rgb(30, 107, 54),
            badge_conflict: Color::Rgb(160, 58, 58),
            syntax_keyword: Color::Rgb(122, 79, 181),
            syntax_type: Color::Rgb(24, 107, 94),
            syntax_function: Color::Rgb(138, 90, 0),
            syntax_string: Color::Rgb(74, 122, 58),
            syntax_number: Color::Rgb(160, 58, 90),
            syntax_comment: Color::Rgb(94, 106, 118),
            syntax_constant: Color::Rgb(32, 92, 138),
            syntax_property: Color::Rgb(24, 107, 94),
            syntax_heading: Color::Rgb(122, 79, 181),
            syntax_link: Color::Rgb(32, 92, 138),
            syntax_code: Color::Rgb(138, 90, 0),
            search_match_bg: Color::Rgb(241, 217, 138),
            search_current_bg: Color::Rgb(167, 194, 184),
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
            search_current_bg: Color::Rgb(18, 67, 100),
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
            search_match_bg: Color::Indexed(58),
            search_current_bg: Color::Indexed(24),
        }
    }

    /// Whether the theme paints a light background.
    pub fn is_light(&self) -> bool {
        color_luminance(self.editor_bg).is_some_and(|luminance| luminance > 140.0)
    }

    /// Adjust a decorative colour, such as a file-type icon, so it stays
    /// legible on the theme's background. The icon table is tuned for dark
    /// editors, so light themes darken the colours they use.
    pub fn icon(&self, color: Color) -> Color {
        if self.is_light() {
            darken(color, 0.45)
        } else {
            color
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
/// [`names`], the `og` alias for `ogee` and the `vscode` alias for `dark`.
pub(crate) fn canonical(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.eq_ignore_ascii_case("ogee") || name.eq_ignore_ascii_case("og") {
        return Some("ogee");
    }
    if name.eq_ignore_ascii_case("ogee-paper") {
        return Some("ogee-paper");
    }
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
    let mut names = vec!["ogee", "ogee-paper", "dark", "terminal"];
    names.extend(PALETTES.iter().map(|palette| palette.name));
    names
}

/// The label shown in the theme picker.
pub(crate) fn label(name: &'static str) -> &'static str {
    match name {
        "ayu" => "Ayu (default)",
        "ogee" => "Ogee",
        "ogee-paper" => "Ogee Paper",
        "dark" => "Dark",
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

/// Blend a colour toward black, used to keep icons legible on light themes.
fn darken(color: Color, amount: f32) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    let mix = |channel: u8| -> u8 { (f32::from(channel) * (1.0 - amount)).round() as u8 };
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
    fn ported_themes_have_a_visible_search_highlight() {
        for palette in PALETTES {
            let theme = Theme::from_palette(palette);
            let background = color_luminance(theme.editor_bg).expect("rgb background");
            for (label, color) in [
                ("match", theme.search_match_bg),
                ("current", theme.search_current_bg),
            ] {
                let highlight = color_luminance(color).expect("rgb highlight");
                assert!(
                    (highlight - background).abs() >= 20.0,
                    "{} has a {label} search highlight too close to its background",
                    palette.name
                );
            }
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
    fn builtin_themes_stay_first_in_the_picker() {
        let names = names();
        assert_eq!(&names[..4], &["ogee", "ogee-paper", "dark", "terminal"]);
    }

    #[test]
    fn ogee_uses_the_icon_ink_and_cream() {
        let theme = Theme::for_name("ogee");
        assert_eq!(theme.editor_bg, Color::Rgb(13, 17, 23));
        assert_eq!(theme.text, Color::Rgb(244, 241, 232));
        assert_eq!(theme.accent, Color::Rgb(95, 179, 161));
        // `og` is the binary's name, so it resolves to the same palette.
        assert_eq!(Theme::for_name("og").editor_bg, theme.editor_bg);
    }

    #[test]
    fn ogee_paper_inverts_the_ink_and_cream() {
        let theme = Theme::for_name("ogee-paper");
        assert_eq!(theme.editor_bg, Color::Rgb(244, 241, 232));
        assert_eq!(theme.text, Color::Rgb(13, 17, 23));
        assert_eq!(theme.accent, Color::Rgb(24, 107, 94));
    }

    #[test]
    fn light_themes_darken_the_file_icons() {
        let icon = Color::Rgb(241, 224, 90);
        assert_eq!(Theme::for_name("ogee").icon(icon), icon);
        let Color::Rgb(r, g, b) = Theme::for_name("ogee-paper").icon(icon) else {
            panic!("icon colour should stay RGB");
        };
        assert!(r < 241 && g < 224 && b < 90);
    }

    #[test]
    fn the_default_theme_is_labelled_in_the_picker() {
        assert_eq!(label("ayu"), "Ayu (default)");
        assert_eq!(label("ogee"), "Ogee");
    }

    #[test]
    fn ayu_is_the_default_theme() {
        let default = crate::config::ThemeKind::default();
        assert_eq!(default.name(), "ayu");
        assert_eq!(
            Theme::for_kind(default).editor_bg,
            Theme::for_name("ayu").editor_bg
        );
    }

    #[test]
    fn unknown_names_fall_back_to_the_default() {
        let theme = Theme::for_name("nope");
        assert_eq!(theme.editor_bg, Theme::for_name("ayu").editor_bg);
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
