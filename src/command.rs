//! The command registry behind the palette.
//!
//! Every entry is something the UI can already do; the palette only exposes it
//! under a VS Code-style title, a short `/alias` and the key that runs it
//! directly. Whether a command applies right now is decided by
//! [`crate::app::App::command_available`], so the registry stays free of UI
//! state.

/// Identifies a palette command. Adding a variant means adding a row to
/// [`COMMANDS`] and an arm to `App::run_command`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandId {
    Help,
    Theme,
    Settings,
    ReloadSettings,
    ToggleIcons,
    GoToFile,
    GoToLine,
    Save,
    SaveAll,
    CloseTab,
    NextTab,
    PreviousTab,
    FindInFile,
    ReplaceInFiles,
    Explorer,
    Search,
    SourceControl,
    Terminal,
    ToggleWrap,
    ToggleDiffLayout,
    ToggleRepositories,
    ToggleChanges,
    ToggleGraph,
    ToggleExplorerIcon,
    ToggleSourceControlIcon,
    ToggleSearchIcon,
    ToggleTerminalIcon,
    StageAll,
    UnstageAll,
    DiscardFile,
    DiscardAll,
    Commit,
    Amend,
    Fetch,
    Pull,
    Push,
    Refresh,
    CommandLog,
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: CommandId,
    /// VS Code-style `Category: Action` title.
    pub title: &'static str,
    /// Short form typed as `/alias`.
    pub alias: &'static str,
    /// The key that runs the command without the palette, if there is one.
    pub keys: &'static str,
}

pub const COMMANDS: &[Command] = &[
    Command {
        id: CommandId::GoToFile,
        title: "Go to File...",
        alias: "/file",
        keys: "ctrl+p",
    },
    Command {
        id: CommandId::GoToLine,
        title: "Go to Line...",
        alias: "/line",
        keys: "ctrl+g",
    },
    Command {
        id: CommandId::Save,
        title: "File: Save",
        alias: "/save",
        keys: "ctrl+s",
    },
    Command {
        id: CommandId::SaveAll,
        title: "File: Save All",
        alias: "/saveall",
        keys: "",
    },
    Command {
        id: CommandId::CloseTab,
        title: "File: Close Tab",
        alias: "/close",
        keys: "",
    },
    Command {
        id: CommandId::NextTab,
        title: "View: Next Tab",
        alias: "/next",
        keys: "",
    },
    Command {
        id: CommandId::PreviousTab,
        title: "View: Previous Tab",
        alias: "/prev",
        keys: "",
    },
    Command {
        id: CommandId::FindInFile,
        title: "Edit: Find in File",
        alias: "/find",
        keys: "ctrl+f",
    },
    Command {
        id: CommandId::ReplaceInFiles,
        title: "Edit: Replace in Files",
        alias: "/replace",
        keys: "ctrl+h",
    },
    Command {
        id: CommandId::Explorer,
        title: "View: Explorer",
        alias: "/explorer",
        keys: "ctrl+shift+e",
    },
    Command {
        id: CommandId::Search,
        title: "View: Search",
        alias: "/search",
        keys: "ctrl+shift+f",
    },
    Command {
        id: CommandId::SourceControl,
        title: "View: Source Control",
        alias: "/scm",
        keys: "ctrl+shift+g",
    },
    Command {
        id: CommandId::Terminal,
        title: "View: Terminal",
        alias: "/terminal",
        keys: "ctrl+`",
    },
    Command {
        id: CommandId::ToggleWrap,
        title: "View: Toggle Word Wrap",
        alias: "/wrap",
        keys: "w",
    },
    Command {
        id: CommandId::ToggleDiffLayout,
        title: "View: Toggle Diff Layout",
        alias: "/layout",
        keys: "t",
    },
    Command {
        id: CommandId::ToggleRepositories,
        title: "View: Toggle Repositories Section",
        alias: "/repositories",
        keys: "m",
    },
    Command {
        id: CommandId::ToggleChanges,
        title: "View: Toggle Changes Section",
        alias: "/changes",
        keys: "m",
    },
    Command {
        id: CommandId::ToggleGraph,
        title: "View: Toggle Graph Section",
        alias: "/graph",
        keys: "m",
    },
    Command {
        id: CommandId::ToggleExplorerIcon,
        title: "View: Toggle Explorer Icon",
        alias: "/explorer-icon",
        keys: "",
    },
    Command {
        id: CommandId::ToggleSourceControlIcon,
        title: "View: Toggle Source Control Icon",
        alias: "/scm-icon",
        keys: "",
    },
    Command {
        id: CommandId::ToggleSearchIcon,
        title: "View: Toggle Search Icon",
        alias: "/search-icon",
        keys: "",
    },
    Command {
        id: CommandId::ToggleTerminalIcon,
        title: "View: Toggle Terminal Icon",
        alias: "/terminal-icon",
        keys: "",
    },
    Command {
        id: CommandId::StageAll,
        title: "Git: Stage All Changes",
        alias: "/stage",
        keys: "s",
    },
    Command {
        id: CommandId::UnstageAll,
        title: "Git: Unstage All Changes",
        alias: "/unstage",
        keys: "u",
    },
    Command {
        id: CommandId::DiscardFile,
        title: "Git: Discard File Changes",
        alias: "/discard",
        keys: "d",
    },
    Command {
        id: CommandId::DiscardAll,
        title: "Git: Discard All Changes",
        alias: "/discardall",
        keys: "D",
    },
    Command {
        id: CommandId::Commit,
        title: "Git: Commit...",
        alias: "/commit",
        keys: "c",
    },
    Command {
        id: CommandId::Amend,
        title: "Git: Amend Last Commit",
        alias: "/amend",
        keys: "A",
    },
    Command {
        id: CommandId::Fetch,
        title: "Git: Fetch",
        alias: "/fetch",
        keys: "f",
    },
    Command {
        id: CommandId::Pull,
        title: "Git: Pull",
        alias: "/pull",
        keys: "p",
    },
    Command {
        id: CommandId::Push,
        title: "Git: Push",
        alias: "/push",
        keys: "P",
    },
    Command {
        id: CommandId::Refresh,
        title: "Git: Refresh",
        alias: "/refresh",
        keys: "r",
    },
    Command {
        id: CommandId::CommandLog,
        title: "Git: Show Command Log",
        alias: "/log",
        keys: "L",
    },
    Command {
        id: CommandId::Theme,
        title: "Preferences: Color Theme",
        alias: "/theme",
        keys: "",
    },
    Command {
        id: CommandId::Settings,
        title: "Preferences: Open User Settings",
        alias: "/settings",
        keys: "",
    },
    Command {
        id: CommandId::ReloadSettings,
        title: "Preferences: Reload Settings",
        alias: "/reload",
        keys: "",
    },
    Command {
        id: CommandId::ToggleIcons,
        title: "Preferences: Toggle Icons",
        alias: "/icons",
        keys: "",
    },
    Command {
        id: CommandId::Help,
        title: "Help: Show Key Bindings",
        alias: "/help",
        keys: "?",
    },
    Command {
        id: CommandId::Quit,
        title: "Workbench: Quit",
        alias: "/quit",
        keys: "q",
    },
];

/// The registry row for `id`, which every [`CommandId`] has exactly one of.
pub fn command(id: CommandId) -> &'static Command {
    COMMANDS
        .iter()
        .find(|command| command.id == id)
        .expect("every CommandId has a registry row")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn aliases_are_unique_and_lowercase() {
        let mut seen = HashSet::new();
        for command in COMMANDS {
            assert!(
                command.alias.starts_with('/'),
                "{} has no slash alias",
                command.title
            );
            assert_eq!(
                command.alias,
                command.alias.to_lowercase(),
                "{} has an uppercase alias",
                command.title
            );
            assert!(
                seen.insert(command.alias),
                "duplicate alias {}",
                command.alias
            );
        }
    }

    #[test]
    fn titles_are_categorised() {
        for command in COMMANDS {
            assert!(
                command.title.contains(": ") || command.title.ends_with("..."),
                "{} has neither a category nor a trailing ellipsis",
                command.title
            );
        }
    }

    #[test]
    fn lookup_finds_every_row() {
        for command in COMMANDS {
            assert_eq!(super::command(command.id).title, command.title);
        }
    }
}
