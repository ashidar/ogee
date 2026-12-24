use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{
    DisableBracketedPaste, DisableMouseCapture, EnableMouseCapture, KeyboardEnhancementFlags,
    PopKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;

use ogee::app;
use ogee::config::Config;
use ogee::git::Repo;

// Process-level startup concern, so it stays out of the library's public API.
mod terminal_guard;

/// Terminal UI for staging, reviewing and committing git changes.
#[derive(Debug, Parser)]
#[command(name = "og", version, about, long_about = None)]
struct Args {
    /// Repository or plain directory to open (defaults to the current directory)
    #[arg(default_value = ".")]
    path: PathBuf,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let repo = match Repo::discover(&args.path) {
        Ok(repo) => repo,
        // A directory that is not a repository falls back to plain mode, but a
        // missing `git` binary must be reported instead of silently looking
        // like a plain directory.
        Err(err) if is_missing_git(&err) => {
            return Err(err).with_context(|| format!("failed to open {}", args.path.display()));
        }
        Err(_) => Repo::plain(&args.path)
            .with_context(|| format!("failed to open {}", args.path.display()))?,
    };
    let config = Config::load();

    // Installed before raw mode so the guard saves the terminal state it has to
    // restore if the tty goes away (crossterm can hang in `event::poll`).
    terminal_guard::install();

    let mut terminal = ratatui::init();

    if let Err(err) = execute!(
        std::io::stdout(),
        // Lets terminals that support the kitty keyboard protocol report
        // `ctrl+shift+p` apart from `ctrl+p`. Terminals without support ignore
        // the sequence and the palette falls back to `F1` and `>`.
        ratatui::crossterm::event::PushKeyboardEnhancementFlags(
            KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES,
        ),
        EnableMouseCapture,
        SetCursorStyle::SteadyBar
    ) {
        eprintln!("og: terminal input modes unavailable: {err}");
    }
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(
            std::io::stdout(),
            PopKeyboardEnhancementFlags,
            DisableMouseCapture,
            DisableBracketedPaste,
            SetCursorStyle::DefaultUserShape
        );
        previous_hook(info);
    }));

    let result = app::run(&mut terminal, repo, config);

    let _ = execute!(
        std::io::stdout(),
        PopKeyboardEnhancementFlags,
        DisableMouseCapture,
        DisableBracketedPaste,
        SetCursorStyle::DefaultUserShape
    );
    ratatui::restore();
    result
}

/// Whether `git` itself could not be started, as opposed to the path not being
/// a repository.
fn is_missing_git(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<std::io::Error>()
            .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
    })
}
