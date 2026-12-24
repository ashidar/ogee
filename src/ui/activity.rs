//! The narrow activity bar on the far left: Explorer and Source Control.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

use crate::app::{Activity, App};
use crate::config::IconStyle;
use crate::ui::theme::Theme;

/// Nerd Font glyphs (Font Awesome codepoints, present in every Nerd Font).
pub const ICON_FILES_NERD: &str = "\u{f0c5}";
pub const ICON_SEARCH_NERD: &str = "\u{f002}";
pub const ICON_GIT_NERD: &str = "\u{f126}";
pub const ICON_TERMINAL_NERD: &str = "\u{f489}";
/// Fallbacks for terminals without a patched font.
pub const ICON_FILES_UNICODE: &str = "▤";
pub const ICON_SEARCH_UNICODE: &str = "⌕";
pub const ICON_GIT_UNICODE: &str = "⑂";
pub const ICON_TERMINAL_UNICODE: &str = "❯";

pub fn files_icon(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Nerd => ICON_FILES_NERD,
        IconStyle::Unicode => ICON_FILES_UNICODE,
    }
}

pub fn search_icon(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Nerd => ICON_SEARCH_NERD,
        IconStyle::Unicode => ICON_SEARCH_UNICODE,
    }
}

pub fn branch_icon(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Nerd => ICON_GIT_NERD,
        IconStyle::Unicode => ICON_GIT_UNICODE,
    }
}

pub fn terminal_icon(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Nerd => ICON_TERMINAL_NERD,
        IconStyle::Unicode => ICON_TERMINAL_UNICODE,
    }
}

pub fn icon_set(style: IconStyle) -> [(Activity, &'static str); 4] {
    [
        (Activity::Files, files_icon(style)),
        (Activity::Git, branch_icon(style)),
        (Activity::Search, search_icon(style)),
        (Activity::Terminal, terminal_icon(style)),
    ]
}

/// Badge text for the Source Control icon: hidden at zero and capped so it
/// always fits the activity bar.
fn badge_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".to_string()),
    }
}

/// Nerd Font circled-number glyphs (Material Design Icons). The circle is
/// filled, so the digit shows the activity cell's background through it.
fn badge_glyph(count: usize) -> Option<char> {
    const CIRCLES: [char; 10] = [
        '\u{f0ca0}',
        '\u{f0ca2}',
        '\u{f0ca4}',
        '\u{f0ca6}',
        '\u{f0ca8}',
        '\u{f0caa}',
        '\u{f0cac}',
        '\u{f0cae}',
        '\u{f0cb0}',
        '\u{f0fec}',
    ];
    match count {
        0 => None,
        1..=10 => Some(CIRCLES[count - 1]),
        _ => Some('\u{f0cb2}'),
    }
}

fn badge_line(label: &str, theme: &Theme) -> Line<'static> {
    Line::from(Span::styled(
        format!(" {label} "),
        Style::default().fg(theme.status_fg).bg(theme.accent),
    ))
}

pub fn render(frame: &mut Frame, area: Rect, app: &mut App) {
    let theme = app.theme.clone();
    frame.render_widget(
        Block::default().style(Style::default().bg(theme.sidebar_bg)),
        area,
    );
    if area.width == 0 || area.height == 0 {
        return;
    }

    // A thin hairline separates the bar from the sidebar. The icon column is
    // kept odd (5 cells) so centring never rounds to one side.
    if area.width > 2 {
        crate::ui::vertical_divider(
            frame,
            Rect {
                x: area.x + area.width - 1,
                y: area.y,
                width: 1,
                height: area.height,
            },
            theme.panel_border,
            theme.sidebar_bg,
        );
    }
    let content_width = area.width.saturating_sub(1).max(1);

    let entries = icon_set(app.config.icons);
    let cell_height = 3u16.min(area.height);
    let mut y = area.y;

    for (activity, icon) in entries {
        if y >= area.y + area.height {
            break;
        }
        let height = cell_height.min(area.y + area.height - y);
        let rect = Rect {
            x: area.x,
            y,
            width: content_width,
            height,
        };
        let active = app.activity == activity;
        let hovered = app.hover_activity == Some(activity);

        let background = if active {
            Some(theme.inactive_selection)
        } else if hovered {
            Some(theme.hover)
        } else {
            None
        };
        if let Some(color) = background {
            frame.render_widget(Block::default().style(Style::default().bg(color)), rect);
        }

        let foreground = if active {
            theme.accent
        } else if hovered {
            theme.text
        } else {
            theme.dim
        };
        let mut style = Style::default().fg(foreground);
        if active {
            style = style.add_modifier(Modifier::BOLD);
        }
        let icon_area = Rect {
            x: area.x,
            y: y + height / 2,
            width: content_width,
            height: 1,
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(icon.to_string(), style)))
                .alignment(Alignment::Center),
            icon_area,
        );

        if activity == Activity::Git && height >= 3 {
            let count = app.staged.len() + app.changes.len();
            let badge_area = Rect {
                x: area.x,
                y: y + 2,
                width: content_width,
                height: 1,
            };
            match app.config.icons {
                IconStyle::Nerd => {
                    if let Some(glyph) = badge_glyph(count) {
                        frame.render_widget(
                            Paragraph::new(Line::from(Span::styled(
                                glyph.to_string(),
                                Style::default().fg(theme.accent),
                            )))
                            .alignment(Alignment::Center),
                            badge_area,
                        );
                    }
                }
                IconStyle::Unicode => {
                    if let Some(label) = badge_label(count) {
                        frame.render_widget(
                            Paragraph::new(badge_line(&label, &theme)).alignment(Alignment::Center),
                            badge_area,
                        );
                    }
                }
            }
        }

        match activity {
            Activity::Files => app.hits.activity_files = rect,
            Activity::Search => app.hits.activity_search = rect,
            Activity::Git => app.hits.activity_git = rect,
            Activity::Terminal => app.hits.activity_terminal = rect,
        }
        y += height;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nerd_icons_use_private_use_codepoints() {
        let icons = icon_set(IconStyle::Nerd);
        assert_eq!(
            icons.map(|(activity, _)| activity),
            [
                Activity::Files,
                Activity::Git,
                Activity::Search,
                Activity::Terminal
            ]
        );
        assert_eq!(icons[0].1, "\u{f0c5}");
        assert_eq!(icons[1].1, "\u{f126}");
        assert_eq!(icons[2].1, "\u{f002}");
        assert_eq!(icons[3].1, "\u{f489}");
    }

    #[test]
    fn unicode_icons_stay_single_cell() {
        let icons = icon_set(IconStyle::Unicode);
        for (_, icon) in icons {
            assert_eq!(unicode_width::UnicodeWidthStr::width(icon), 1);
        }
    }

    #[test]
    fn badge_hides_at_zero_and_caps_long_counts() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1).as_deref(), Some("1"));
        assert_eq!(badge_label(42).as_deref(), Some("42"));
        assert_eq!(badge_label(99).as_deref(), Some("99"));
        assert_eq!(badge_label(100).as_deref(), Some("99+"));
        assert!(badge_label(999).is_some());
    }

    #[test]
    fn nerd_badge_uses_circled_digits_and_9_plus() {
        assert_eq!(badge_glyph(0), None);
        assert_eq!(badge_glyph(1), Some('\u{f0ca0}'));
        assert_eq!(badge_glyph(7), Some('\u{f0cac}'));
        assert_eq!(badge_glyph(10), Some('\u{f0fec}'));
        assert_eq!(badge_glyph(11), Some('\u{f0cb2}'));
        assert_eq!(badge_glyph(120), Some('\u{f0cb2}'));
    }

    #[test]
    fn badge_is_an_accent_pill_with_padding() {
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let line = badge_line("7", &theme);
        assert_eq!(line.spans[0].content, " 7 ");
        assert_eq!(line.spans[0].style.bg, Some(theme.accent));
        assert_eq!(line.spans[0].style.fg, Some(theme.status_fg));
    }
}
