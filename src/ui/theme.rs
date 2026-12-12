//! Colour palettes. The default is a dark editor palette; `theme = "terminal"`
//! falls back to the terminal's own 16 colours.

use ratatui::style::{Color, Modifier, Style};

use crate::config::ThemeKind;
use crate::syntax::TokenKind;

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
    pub fn for_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Terminal => Self::terminal(),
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
