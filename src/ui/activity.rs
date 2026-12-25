//! The narrow activity bar on the far left: Explorer and Source Control.

use ratatui::Frame;
use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::app::{Activity, App};
use crate::config::IconStyle;
use crate::ui::theme::Theme;

/// Nerd Font glyphs (Font Awesome codepoints, present in every Nerd Font).
pub const ICON_FILES_NERD: &str = "\u{f0c5}";
pub const ICON_SEARCH_NERD: &str = "\u{f002}";
pub const ICON_GIT_NERD: &str = "\u{f126}";
pub const ICON_TERMINAL_NERD: &str = "\u{f489}";
pub const ICON_SETTINGS_NERD: &str = "\u{f013}";
/// Fallbacks for terminals without a patched font.
pub const ICON_FILES_UNICODE: &str = "▤";
pub const ICON_SEARCH_UNICODE: &str = "⌕";
pub const ICON_GIT_UNICODE: &str = "⑂";
pub const ICON_TERMINAL_UNICODE: &str = "❯";
pub const ICON_SETTINGS_UNICODE: &str = "⚙";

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

pub fn settings_icon(style: IconStyle) -> &'static str {
    match style {
        IconStyle::Nerd => ICON_SETTINGS_NERD,
        IconStyle::Unicode => ICON_SETTINGS_UNICODE,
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
    let settings_height = 3u16.min(area.height);
    let icons_bottom = area.y + area.height - settings_height;
    let cell_height = 3u16;
    let mut y = area.y;

    for (activity, icon) in entries {
        if !app.activity_visible(activity) || y >= icons_bottom {
            continue;
        }
        let height = cell_height.min(icons_bottom - y);
        if height == 0 {
            break;
        }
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
            // A text pill works with every font; the circled Nerd Font glyphs
            // live in a supplementary plane and are mangled by some terminals.
            if let Some(label) = badge_label(count) {
                frame.render_widget(
                    Paragraph::new(badge_line(&label, &theme)).alignment(Alignment::Center),
                    badge_area,
                );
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

    // The settings button at the bottom of the bar toggles icon visibility and
    // uses the same cell height as the activity icons above it.
    let button_rect = Rect {
        x: area.x,
        y: area.y + area.height - settings_height,
        width: content_width,
        height: settings_height,
    };
    let menu_open = app.activity_menu_open;
    let button_hovered = app.hover_activity_menu_button;
    if menu_open || button_hovered {
        let background = if menu_open {
            theme.inactive_selection
        } else {
            theme.hover
        };
        frame.render_widget(
            Block::default().style(Style::default().bg(background)),
            button_rect,
        );
    }
    let button_color = if menu_open {
        theme.accent
    } else if button_hovered {
        theme.text
    } else {
        theme.dim
    };
    let button_icon_area = Rect {
        x: area.x,
        y: button_rect.y + button_rect.height / 2,
        width: content_width,
        height: 1,
    };
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            settings_icon(app.config.icons),
            Style::default().fg(button_color),
        )))
        .alignment(Alignment::Center),
        button_icon_area,
    );
    app.hits.activity_menu_button = button_rect;
}

pub const ACTIVITY_MENU_ITEMS: [&str; 4] = ["Explorer", "Source Control", "Search", "Terminal"];

/// The activity-bar checklist opened from the bottom button.
pub fn render_menu(frame: &mut Frame, area: Rect, app: &mut App) {
    app.hits.activity_menu_items.clear();
    if !app.activity_menu_open {
        return;
    }

    let theme = app.theme.clone();
    let bar_width = app.activity_bar_width();
    let width = 26u16.min(area.width.saturating_sub(bar_width));
    let height = ACTIVITY_MENU_ITEMS.len() as u16 + 2;
    if width < 12 || area.height < height {
        return;
    }
    let x = (area.x + bar_width).min(area.right().saturating_sub(width));
    let y = area.y + area.height.saturating_sub(height);
    let menu_area = Rect {
        x,
        y,
        width,
        height,
    };
    frame.render_widget(Clear, menu_area);

    let block = Block::bordered()
        .border_style(Style::default().fg(theme.accent))
        .style(Style::default().bg(theme.editor_bg));
    let inner = block.inner(menu_area);
    frame.render_widget(block, menu_area);

    for (index, item) in ACTIVITY_MENU_ITEMS.iter().enumerate() {
        if index as u16 >= inner.height {
            break;
        }
        let row = Rect {
            x: inner.x,
            y: inner.y + index as u16,
            width: inner.width,
            height: 1,
        };
        let checked = match index {
            0 => app.config.show_explorer,
            1 => app.config.show_source_control,
            2 => app.config.show_search,
            3 => app.config.show_terminal,
            _ => false,
        };
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(
                if checked { "✓" } else { " " },
                Style::default().fg(theme.accent),
            ),
            Span::raw(" "),
            Span::styled(*item, Style::default().fg(theme.text)),
        ];
        crate::ui::pad_spans(&mut spans, row.width as usize, Style::default());

        let mut line = Line::from(spans);
        if index == app.activity_menu_cursor {
            line = line.style(
                Style::default()
                    .bg(theme.selection)
                    .fg(theme.selection_text),
            );
        } else if app.hover_activity_menu == Some(index) {
            line = line.style(Style::default().bg(theme.hover));
        }
        frame.render_widget(Paragraph::new(line), row);
        app.hits.activity_menu_items.push((row, index));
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
    fn settings_button_uses_a_gear_for_both_icon_styles() {
        assert_eq!(settings_icon(IconStyle::Nerd), "\u{f013}");
        assert_eq!(settings_icon(IconStyle::Unicode), "⚙");
        assert_eq!(
            unicode_width::UnicodeWidthStr::width(settings_icon(IconStyle::Unicode)),
            1
        );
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
    fn badge_is_an_accent_pill_with_padding() {
        let theme = Theme::for_kind(crate::config::ThemeKind::DARK);
        let line = badge_line("7", &theme);
        assert_eq!(line.spans[0].content, " 7 ");
        assert_eq!(line.spans[0].style.bg, Some(theme.accent));
        assert_eq!(line.spans[0].style.fg, Some(theme.status_fg));
    }
}
