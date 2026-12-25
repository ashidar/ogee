//! The "Repositories" section at the top of the Source Control sidebar.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{App, Focus, SectionHeader};
use crate::ui::{pad_spans, right_align};

pub fn render(frame: &mut Frame, header: Rect, row: Option<Rect>, app: &mut App) {
    let theme = app.theme.clone();
    app.hits.repositories_header = header;

    let mut spans = vec![
        Span::raw(" "),
        Span::styled(
            if app.repos_open { "▾ " } else { "▸ " },
            Style::default().fg(theme.dim),
        ),
        Span::styled(
            "REPOSITORIES",
            Style::default().fg(theme.dim).add_modifier(Modifier::BOLD),
        ),
    ];
    right_align(
        &mut spans,
        header.width as usize,
        "1 ",
        Style::default().fg(theme.dim),
    );
    let mut line = Line::from(spans);
    if app.hover_section_header == Some(SectionHeader::Repositories) {
        line = line.style(Style::default().bg(theme.hover));
    }
    frame.render_widget(Paragraph::new(line), header);

    let Some(row) = row else {
        app.hits.repositories_row = Rect::default();
        return;
    };
    app.hits.repositories_row = row;

    let name = app
        .repo
        .root()
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| app.repo.root().display().to_string());
    let branch = if app.repo.is_repository() {
        app.status.branch.head.as_deref().unwrap_or("detached HEAD")
    } else {
        "no repository"
    };

    let mut spans = vec![
        Span::raw("   "),
        Span::styled(
            format!("{} ", crate::ui::activity::files_icon(app.config.icons)),
            Style::default().fg(theme.dim),
        ),
        Span::styled(name, Style::default().fg(theme.text)),
        Span::raw("   "),
        Span::styled(
            format!(
                "{} {branch}",
                crate::ui::activity::branch_icon(app.config.icons)
            ),
            Style::default().fg(theme.accent),
        ),
    ];
    if app.status.branch.ahead > 0 {
        spans.push(Span::styled(
            format!(" ↑{}", app.status.branch.ahead),
            Style::default().fg(theme.added_fg),
        ));
    }
    if app.status.branch.behind > 0 {
        spans.push(Span::styled(
            format!(" ↓{}", app.status.branch.behind),
            Style::default().fg(theme.removed_fg),
        ));
    }
    pad_spans(&mut spans, row.width as usize, Style::default());

    let mut line = Line::from(spans);
    if app.focus == Focus::Changes {
        line = line.style(Style::default().bg(theme.inactive_selection));
    }
    frame.render_widget(Paragraph::new(line), row);
}
