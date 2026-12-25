use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// User configuration, read from `$XDG_CONFIG_HOME/ogee/config.toml`
/// (falling back to `~/.config/ogee/config.toml`). A file left at the path the
/// project used before 2.0 is read until the UI writes the new one.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Watch the working tree and refresh automatically.
    pub watch: bool,
    /// How long to wait after the last filesystem event before refreshing.
    pub refresh_debounce_ms: u64,
    /// Lines of context shown around each diff hunk.
    pub context_lines: u32,
    /// Colour palette: one of the named themes, or the terminal's own colours.
    pub theme: ThemeKind,
    /// Glyph set for activity and list icons.
    pub icons: IconStyle,
    /// Diff layout: auto (side-by-side on wide terminals), inline, or
    /// side-by-side.
    pub diff_mode: DiffMode,
    /// Wrap long diff lines instead of clipping them. Applies to both inline
    /// and side-by-side layouts.
    pub wrap: bool,
    /// Percentage of the diff width used by the left pane in side-by-side
    /// view. Clamped to 10–90 while rendering.
    pub side_by_side_split: u16,
    /// Sidebar width in columns; `None` uses the responsive default.
    pub sidebar_width: Option<u16>,
    /// Section visibility at startup.
    pub show_repositories: bool,
    pub show_changes: bool,
    pub show_graph: bool,
    /// Activity bar icon visibility.
    pub show_explorer: bool,
    pub show_source_control: bool,
    pub show_search: bool,
    pub show_terminal: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum DiffMode {
    #[default]
    Auto,
    Inline,
    SideBySide,
}

/// A named colour theme. The palettes live in [`crate::ui::theme`], so the
/// configuration only has to store the name; an unknown name is rejected when
/// the file is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeKind(&'static str);

impl ThemeKind {
    pub const AYU: Self = Self("ayu");
    pub const OGEE: Self = Self("ogee");
    pub const OGEE_PAPER: Self = Self("ogee-paper");
    pub const DARK: Self = Self("dark");
    pub const TERMINAL: Self = Self("terminal");

    pub fn name(self) -> &'static str {
        self.0
    }

    /// Label shown in the theme picker.
    pub fn label(self) -> &'static str {
        crate::ui::theme::label(self.0)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        crate::ui::theme::canonical(name).map(Self)
    }

    /// Every theme, the built-ins first.
    pub fn all() -> Vec<Self> {
        crate::ui::theme::names().into_iter().map(Self).collect()
    }
}

impl Default for ThemeKind {
    fn default() -> Self {
        Self::AYU
    }
}

impl Serialize for ThemeKind {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for ThemeKind {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        ThemeKind::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("unknown theme {name:?}")))
    }
}

/// Glyph set used for icons in the activity bar and lists.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum IconStyle {
    /// Nerd Font glyphs; requires a patched font in the terminal.
    #[default]
    Nerd,
    /// Unicode symbols that work with the terminal's default font.
    Unicode,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            watch: true,
            refresh_debounce_ms: 300,
            context_lines: 3,
            theme: ThemeKind::AYU,
            icons: IconStyle::Nerd,
            diff_mode: DiffMode::Auto,
            wrap: true,
            side_by_side_split: 50,
            sidebar_width: None,
            show_repositories: true,
            show_changes: true,
            show_graph: true,
            show_explorer: true,
            show_source_control: true,
            show_search: true,
            show_terminal: true,
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        config_path()
    }

    /// Persist the configuration, creating the parent directory if needed.
    /// The file is rewritten atomically so a crash cannot leave it truncated.
    pub fn save(&self) -> Result<()> {
        let path = Self::path().context("could not determine the config path")?;
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)
                .with_context(|| format!("failed to create {}", directory.display()))?;
        }
        let body = toml::to_string_pretty(self).context("failed to serialise config")?;
        let temporary = path.with_file_name("config.toml.tmp");
        fs::write(
            &temporary,
            format!("# ogee configuration (rewritten when UI settings change)\n{body}"),
        )
        .with_context(|| format!("failed to write {}", temporary.display()))?;
        fs::rename(&temporary, &path)
            .with_context(|| format!("failed to replace {}", path.display()))?;
        Ok(())
    }

    pub fn load() -> Self {
        let Some((path, text)) = read_config() else {
            return Self::default();
        };
        match toml::from_str(&text) {
            Ok(config) => config,
            Err(err) => {
                eprintln!("og: ignoring {}: {err}", path.display());
                Self::default()
            }
        }
    }

    pub fn debounce(&self) -> Duration {
        Duration::from_millis(self.refresh_debounce_ms)
    }
}

fn config_path() -> Option<PathBuf> {
    Some(config_home()?.join("ogee").join("config.toml"))
}

/// Where the configuration lived before the project was renamed in 2.0.
fn legacy_config_path() -> Option<PathBuf> {
    Some(config_home()?.join("ongit").join("config.toml"))
}

/// Read the configuration, preferring the current path and falling back to the
/// pre-2.0 one so an upgrade keeps the user's settings.
fn read_config() -> Option<(PathBuf, String)> {
    let path = config_path()?;
    if let Ok(text) = std::fs::read_to_string(&path) {
        return Some((path, text));
    }
    let legacy = legacy_config_path()?;
    let text = std::fs::read_to_string(&legacy).ok()?;
    eprintln!("og: reading {}", legacy.display());
    Some((legacy, text))
}

fn config_home() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(dir));
    }
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_configs_enable_wrapping_by_default() {
        let config: Config = toml::from_str("watch = false").expect("config");
        assert!(!config.watch);
        assert!(config.wrap);
        assert_eq!(config.side_by_side_split, 50);
    }

    #[test]
    fn theme_names_are_validated() {
        let config: Config = toml::from_str("theme = \"tokyonight\"").expect("config");
        assert_eq!(config.theme.name(), "tokyonight");
        let config: Config = toml::from_str("theme = \"ogee\"").expect("config");
        assert_eq!(config.theme.name(), "ogee");
        let config: Config = toml::from_str("theme = \"ogee-paper\"").expect("config");
        assert_eq!(config.theme.name(), "ogee-paper");
        // The pre-2.0 spellings still work.
        let config: Config = toml::from_str("theme = \"vscode\"").expect("config");
        assert_eq!(config.theme.name(), "dark");
        let config: Config = toml::from_str("theme = \"og\"").expect("config");
        assert_eq!(config.theme.name(), "ogee");
        assert!(toml::from_str::<Config>("theme = \"nope\"").is_err());
    }

    #[test]
    fn the_default_theme_is_ayu() {
        assert_eq!(Config::default().theme.name(), "ayu");
    }

    #[test]
    fn the_theme_is_written_back_as_a_name() {
        let config = Config {
            theme: ThemeKind::from_name("gruvbox").expect("theme"),
            ..Config::default()
        };
        let text = toml::to_string(&config).expect("toml");
        assert!(text.contains("theme = \"gruvbox\""), "{text}");
    }

    #[test]
    fn icon_style_defaults_to_nerd_fonts_and_can_be_switched() {
        let config: Config = toml::from_str("watch = false").expect("config");
        assert_eq!(config.icons, IconStyle::Nerd);
        let config: Config = toml::from_str("icons = \"unicode\"").expect("config");
        assert_eq!(config.icons, IconStyle::Unicode);
    }

    #[test]
    fn activity_bar_icons_are_visible_by_default_and_can_be_hidden() {
        let config: Config = toml::from_str("watch = false").expect("config");
        assert!(config.show_explorer);
        assert!(config.show_source_control);
        assert!(config.show_search);
        assert!(config.show_terminal);
        let config: Config =
            toml::from_str("show_explorer = false\nshow_terminal = false").expect("config");
        assert!(!config.show_explorer);
        assert!(config.show_source_control);
        assert!(config.show_search);
        assert!(!config.show_terminal);
    }
}
