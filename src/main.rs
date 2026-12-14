use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use ratatui::crossterm::cursor::SetCursorStyle;
use ratatui::crossterm::event::{DisableMouseCapture, EnableMouseCapture};
use ratatui::crossterm::execute;

use ongit::app;
use ongit::config::Config;
use ongit::git::Repo;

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
        EnableMouseCapture,
        SetCursorStyle::SteadyBar
    ) {
        eprintln!("og: terminal input modes unavailable: {err}");
    }
    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(
            std::io::stdout(),
            DisableMouseCapture,
            SetCursorStyle::DefaultUserShape
        );
        previous_hook(info);
    }));

    let result = app::run(&mut terminal, repo, config);

    let _ = execute!(
        std::io::stdout(),
        DisableMouseCapture,
        SetCursorStyle::DefaultUserShape
    );
    ratatui::restore();
    result
}
