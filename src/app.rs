//! Application state, input handling and the main event loop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyEventKind,
    KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::crossterm::execute;
use ratatui::layout::{Position, Rect};
use ratatui_image::picker::{Picker, cap_parser::QueryStdioOptions};

use crate::command::CommandId;
use crate::config::{Config, IconStyle, ThemeKind};
use crate::explorer::Explorer;
use crate::file_search;
use crate::git::Repo;
use crate::git::diff::{self, FileDiff, Side};
use crate::git::graph::{CommitDetail, Graph};
use crate::git::ops;
use crate::git::patch::{self, Direction, HunkSelection};
use crate::git::status::{self, Change, Status};
use crate::image_preview::{ImagePreview, is_image_path};
use crate::input::Input;
use crate::palette::{Entry, Mode as PaletteMode, Palette};
use crate::search::{self, Search, SearchField, SearchRow};
use crate::terminal::{self, TerminalSession};
use crate::ui;
use crate::ui::side_by_side::{MAX_SPLIT, MIN_SPLIT};
use crate::ui::theme::Theme;

/// Which list a change belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Staged,
    Changes,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Staged => "Staged Changes",
            Group::Changes => "Changes",
        }
    }

    pub fn side(self) -> Side {
        match self {
            Group::Staged => Side::Staged,
            Group::Changes => Side::Unstaged,
        }
    }

    pub fn staged(self) -> bool {
        self == Group::Staged
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Changes,
    Graph,
    Diff,
}

/// Which pane of a side-by-side diff a line belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffSide {
    Left,
    Right,
}

/// A selected range on one side of a side-by-side diff:
/// `(side, (start hunk, start line), (end hunk, end line))`.
pub type DiffTextSelection = (DiffSide, (usize, usize), (usize, usize));

/// A side cell in a rendered diff row:
/// `(x offset, width, side, hunk, line)`.
pub type DiffSideCell = (usize, usize, DiffSide, usize, usize);

impl DiffSide {
    pub fn label(self) -> &'static str {
        match self {
            DiffSide::Left => "before",
            DiffSide::Right => "after",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAction {
    Commit,
    Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleAction {
    Refresh,
    Help,
    Menu,
}

/// Per-file actions shown on hover in the Changes list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeAction {
    Stage,
    Unstage,
    Discard,
}

/// Actions shown on the right of a hovered Explorer row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExplorerAction {
    ExpandAll,
    CollapseAll,
    CopyName,
    Rename,
    Delete,
}

impl ExplorerAction {
    /// Icon drawn in the row. Folders offer every action; files omit the
    /// two expand/collapse ones.
    pub fn glyph(self) -> &'static str {
        match self {
            ExplorerAction::ExpandAll => "⊞",
            ExplorerAction::CollapseAll => "⊟",
            ExplorerAction::CopyName => "⧉",
            ExplorerAction::Rename => "✎",
            ExplorerAction::Delete => "✕",
        }
    }
}

/// Inline prompt for renaming a file or folder.
#[derive(Debug, Clone)]
pub struct RenamePrompt {
    pub path: String,
    pub input: Input,
}

/// Primary activities in the left activity bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Activity {
    Files,
    Search,
    Git,
    Terminal,
}

/// Collapsible section headers in the Source Control sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionHeader {
    Repositories,
    Changes,
    Graph,
}

/// Clickable buttons in the Search sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchButton {
    Menu,
    ReplaceAll,
}

pub const ACTIVITY_WIDTH: u16 = 6;

/// How often a drag held at the top or bottom edge scrolls the text view. It
/// is also the event poll interval while a selection is being dragged, so
/// holding the pointer still keeps scrolling.
const DRAG_SCROLL_INTERVAL: Duration = Duration::from_millis(40);

/// A tab in the main editor area.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TabKind {
    Diff { group: Group, path: String },
    File { path: String },
    Image { path: String },
    Commit { hash: String },
}

#[derive(Debug, Clone)]
pub struct FileTab {
    pub path: String,
    pub input: Input,
    pub original: String,
    pub dirty: bool,
    pub offset: usize,
    /// Character offset where a text selection started, if one is active.
    pub selection: Option<usize>,
    /// Set while the mouse wheel has scrolled the text, so the caret does not
    /// pull the view back until the next edit.
    pub scroll_hold: bool,
    /// Occurrences of the project-wide search query in this file, shown while
    /// the file is opened from the Search activity.
    pub search_highlight: Option<SearchHighlight>,
}

/// Highlight ranges carried by a file opened from the project-wide search.
#[derive(Debug, Clone, Default)]
pub struct SearchHighlight {
    /// Character ranges in the editor buffer, in order.
    pub matches: Vec<(usize, usize)>,
    /// Index into [`SearchHighlight::matches`] of the hit that was opened.
    pub current: Option<usize>,
}

impl SearchHighlight {
    pub fn match_at(&self, offset: usize) -> Option<bool> {
        match_at_offset(&self.matches, self.current, offset)
    }
}

fn match_at_offset(
    matches: &[(usize, usize)],
    current: Option<usize>,
    offset: usize,
) -> Option<bool> {
    if matches.is_empty() {
        return None;
    }
    let position = matches
        .partition_point(|(start, _)| *start <= offset)
        .checked_sub(1)?;
    let (start, end) = matches[position];
    (offset >= start && offset < end).then_some(current == Some(position))
}

impl FileTab {
    /// Selected character range, ordered low to high.
    pub fn selection_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection?;
        let cursor = self.input.cursor();
        if anchor == cursor {
            None
        } else {
            Some((anchor.min(cursor), anchor.max(cursor)))
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let (start, end) = self.selection_range()?;
        Some(self.input.text_range(start, end))
    }
}

/// Find-in-file state for the editor.
#[derive(Debug, Default)]
pub struct FileFind {
    pub query: Input,
    pub open: bool,
    /// Character ranges of every match in the buffer, in order.
    pub matches: Vec<(usize, usize)>,
    /// Index into [`FileFind::matches`] that Enter last landed on.
    pub current: Option<usize>,
    /// Buffer offset a query change searches from. Typing a query does not
    /// move it, so refining the query keeps the same starting point.
    anchor: usize,
}

impl FileFind {
    pub fn current_match(&self) -> Option<(usize, usize)> {
        self.current
            .and_then(|index| self.matches.get(index).copied())
    }

    /// Whether `offset` is inside a match, and whether it is the current one.
    pub fn match_at(&self, offset: usize) -> Option<bool> {
        match_at_offset(&self.matches, self.current, offset)
    }
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub kind: TabKind,
    pub preview: bool,
    pub file: Option<FileTab>,
    pub image: Option<ImagePreview>,
}

impl Tab {
    fn new(kind: TabKind, preview: bool) -> Self {
        Self {
            kind,
            preview,
            file: None,
            image: None,
        }
    }

    pub fn title(&self, icons: IconStyle) -> String {
        let name = match &self.kind {
            TabKind::Diff { path, .. } | TabKind::File { path } | TabKind::Image { path } => {
                path.rsplit_once('/').map(|(_, name)| name).unwrap_or(path)
            }
            TabKind::Commit { hash } => &hash[..hash.len().min(7)],
        };
        let mut title = match &self.kind {
            TabKind::Diff { group, .. } => {
                if *group == Group::Staged {
                    format!("± {name} (staged)")
                } else {
                    format!("± {name}")
                }
            }
            TabKind::File { .. } | TabKind::Image { .. } => {
                format!("{} {name}", ui::activity::files_icon(icons))
            }
            TabKind::Commit { .. } => format!("{} {name}", ui::activity::branch_icon(icons)),
        };
        if self.file.as_ref().is_some_and(|file| file.dirty) {
            title.push('●');
        }
        title
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overlay {
    Help,
    Log,
}

/// Remote operations run off the UI thread so a slow network never freezes
/// the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncKind {
    Fetch,
    Pull,
    Push,
}

impl SyncKind {
    pub fn label(self) -> &'static str {
        match self {
            SyncKind::Fetch => "Fetch",
            SyncKind::Pull => "Pull",
            SyncKind::Push => "Push",
        }
    }

    pub fn present(self) -> &'static str {
        match self {
            SyncKind::Fetch => "fetching",
            SyncKind::Pull => "pulling",
            SyncKind::Push => "pushing",
        }
    }

    fn run(self, repo: &Repo) -> Result<String> {
        match self {
            SyncKind::Fetch => ops::fetch(repo),
            SyncKind::Pull => ops::pull(repo),
            SyncKind::Push => ops::push(repo),
        }
    }
}

pub struct SyncJob {
    pub kind: SyncKind,
    rx: Receiver<Result<String>>,
}

/// A project search running off the UI thread. Dropping the job cancels the
/// worker so a new query can replace an old scan promptly.
struct SearchJob {
    request: search::Request,
    rx: Receiver<Result<search::Results>>,
    cancel: Arc<AtomicBool>,
}

impl Drop for SearchJob {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// A rendered row in the diff pane. Used for cursor placement and selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffRow {
    Mode,
    Hunk(usize),
    Line { hunk: usize, line: usize },
}

/// Modal confirmation, used for destructive actions.
#[derive(Debug, Clone)]
pub enum Confirm {
    Discard(Change),
    DiscardAll(Vec<Change>),
    StageAllAndCommit,
    QuitUnsaved(Vec<String>),
    Delete { path: String, is_dir: bool },
}

impl Confirm {
    pub fn message(&self) -> String {
        match self {
            Confirm::Discard(change) if change.kind == status::Kind::Untracked => {
                format!(
                    "Delete untracked file?\n\n{}\n\nIt will be moved to the Trash.",
                    change.path
                )
            }
            Confirm::Discard(change) => format!(
                "Discard changes in {}?\n\nThis cannot be undone.",
                change.path
            ),
            Confirm::DiscardAll(changes) => format!(
                "Discard all {} working tree changes?\n\nUntracked files are moved to the Trash.\nThis cannot be undone.",
                changes.len()
            ),
            Confirm::StageAllAndCommit => {
                "Nothing is staged.\n\nStage all changes and commit?".to_string()
            }
            Confirm::QuitUnsaved(paths) => {
                let mut message = if paths.len() == 1 {
                    "1 file has unsaved changes.\n\n".to_string()
                } else {
                    format!("{} files have unsaved changes.\n\n", paths.len())
                };
                for path in paths.iter().take(8) {
                    message.push_str(&format!("  {path}\n"));
                }
                if paths.len() > 8 {
                    message.push_str(&format!("  … and {} more\n", paths.len() - 8));
                }
                message.push_str("\nSave before quitting?");
                message
            }
            Confirm::Delete { path, is_dir } => {
                if *is_dir {
                    format!("Delete the folder {path}?\n\nIts contents are moved to the Trash.")
                } else {
                    format!("Delete {path}?\n\nIt is moved to the Trash.")
                }
            }
        }
    }

    pub fn hint(&self) -> &'static str {
        match self {
            Confirm::QuitUnsaved(_) => {
                " s / enter save & quit     d discard & quit     esc cancel "
            }
            _ => " y / enter to confirm     n / esc to cancel ",
        }
    }
}

/// Areas recorded during rendering so mouse events can be routed.
#[derive(Debug, Default)]
pub struct HitAreas {
    /// The always-visible command bar at the top of the window.
    pub command_bar: Rect,
    pub commit_input: Rect,
    pub commit_button: Rect,
    pub commit_chevron: Rect,
    pub commit_options: Vec<(Rect, usize)>,
    pub list: Rect,
    pub rows: Vec<(Rect, usize)>,
    pub changes_actions: Vec<(Rect, usize, ChangeAction)>,
    pub activity_files: Rect,
    pub activity_search: Rect,
    pub activity_git: Rect,
    pub activity_terminal: Rect,
    pub activity_menu_button: Rect,
    pub activity_menu_items: Vec<(Rect, usize)>,
    pub terminal: Rect,
    pub explorer_rows: Vec<(Rect, usize)>,
    pub search_query: Rect,
    pub search_replace: Rect,
    pub search_include: Rect,
    pub search_exclude: Rect,
    pub search_menu_button: Rect,
    pub search_menu_items: Vec<(Rect, usize)>,
    pub search_replace_all: Rect,
    pub search_rows: Vec<(Rect, usize)>,
    pub tabs: Vec<(Rect, usize)>,
    pub tab_closes: Vec<(Rect, usize)>,
    pub diff: Rect,
    pub file_text: Rect,
    pub diff_divider: Rect,
    pub hunks: Vec<(Rect, usize)>,
    pub hunk_actions: Vec<(Rect, usize)>,
    pub diff_lines: Vec<(Rect, usize)>,
    pub diff_sides: Vec<(Rect, usize, usize, usize, DiffSide)>,
    pub line_actions: Vec<(Rect, usize)>,
    pub diff_gaps: Vec<(Rect, usize, usize)>,
    pub repositories_header: Rect,
    pub repositories_row: Rect,
    pub changes_header: Rect,
    pub graph_header: Rect,
    pub graph_rows: Vec<(Rect, usize)>,
    pub title_refresh: Rect,
    pub title_help: Rect,
    pub menu_button: Rect,
    pub menu_items: Vec<(Rect, usize)>,
    pub explorer_actions: Vec<(Rect, usize, ExplorerAction)>,
    pub sidebar_divider: Rect,
}

#[derive(Debug)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub until: Instant,
}

pub struct App {
    pub repo: Repo,
    pub config: Config,
    pub theme: Theme,
    pub status: Status,
    pub sync: Option<SyncJob>,
    pub staged: Vec<Change>,
    pub changes: Vec<Change>,
    /// Flattened, navigable list: staged entries first, then working tree.
    pub items: Vec<(Group, Change)>,
    pub cursor: usize,
    pub focus: Focus,
    pub activity: Activity,
    pub explorer: Explorer,
    pub search: Search,
    pub terminal: Option<TerminalSession>,
    pub terminal_error: Option<String>,
    pub terminal_return: Activity,
    terminal_cols: u16,
    terminal_rows: u16,
    pub search_pending: bool,
    pub search_menu_open: bool,
    pub search_menu_cursor: usize,
    pub hover_search_menu: Option<usize>,
    search_job: Option<SearchJob>,
    search_last_edit: Instant,
    pub tabs: Vec<Tab>,
    pub active_tab: Option<usize>,
    pub file_editing: bool,
    pub file_find: FileFind,
    pub diff: Option<FileDiff>,
    pub diff_error: Option<String>,
    pub diff_rows: Vec<DiffRow>,
    pub diff_cursor: usize,
    pub diff_anchor: Option<usize>,
    pub diff_text_anchor: Option<(DiffSide, usize, usize)>,
    pub diff_text_cursor: Option<(DiffSide, usize, usize)>,
    /// Anchor and cursor of a line selection in the inline diff.
    pub diff_inline_text_anchor: Option<(usize, usize)>,
    pub diff_inline_text_cursor: Option<(usize, usize)>,
    pub diff_offset: usize,
    pub diff_view_height: usize,
    pub diff_width: usize,
    /// Total rendered diff rows, including those outside the viewport.
    pub(crate) diff_render_rows: usize,
    /// Side cells for every rendered diff row, off-screen rows included. The
    /// click hit areas only cover the viewport, but a drag at an edge has to
    /// resolve lines that scroll into view.
    pub(crate) diff_side_rows: Vec<Vec<DiffSideCell>>,
    /// The `(hunk, line)` shown by every rendered inline row, with `None` for
    /// hunk headers, gaps and mode changes.
    pub(crate) diff_inline_rows: Vec<Option<(usize, usize)>>,
    pub list_offset: usize,
    pub list_view_height: usize,
    pub overlay: Option<Overlay>,
    pub overlay_offset: usize,
    /// The palette, when it is open. It sits above every other overlay.
    pub palette: Option<Palette>,
    /// Commands run through the palette, most recent first.
    pub recent_commands: Vec<CommandId>,
    pub confirm: Option<Confirm>,
    pub message: Input,
    pub editing: bool,
    pub amend: bool,
    pub toast: Option<Toast>,
    pub should_quit: bool,
    pub hits: HitAreas,
    pub hover_item: Option<usize>,
    pub hover_change_action: Option<(usize, ChangeAction)>,
    pub hover_activity: Option<Activity>,
    pub hover_activity_menu_button: bool,
    pub hover_activity_menu: Option<usize>,
    pub hover_section_header: Option<SectionHeader>,
    pub hover_explorer: Option<usize>,
    pub hover_search_row: Option<usize>,
    pub hover_search_button: Option<SearchButton>,
    pub hover_tab: Option<usize>,
    pub hover_tab_close: Option<usize>,
    pub hover_line_action: Option<usize>,
    pub hover_gap: Option<usize>,
    pub diff_context: u32,
    pub sidebar_width: Option<u16>,
    pub terminal_width: u16,
    pub hover_divider: bool,
    pub resizing_sidebar: bool,
    pub hover_diff_divider: bool,
    pub resizing_diff: bool,
    selecting_file: bool,
    /// Pointer position of the file text drag, kept so the view can scroll
    /// while the pointer rests at an edge and the selection can follow the
    /// wheel.
    file_drag: Option<Position>,
    /// When the edge of the file view was last auto-scrolled.
    file_drag_scrolled_at: Instant,
    pub(crate) selecting_diff_text: bool,
    /// Pointer position of the diff text drag, kept so the view can scroll
    /// while the pointer rests at an edge.
    diff_drag: Option<Position>,
    /// When the edge of the diff view was last auto-scrolled.
    diff_drag_scrolled_at: Instant,
    pub hover_graph: Option<usize>,
    pub graph: Graph,
    pub graph_cursor: usize,
    pub graph_offset: usize,
    pub graph_view_height: usize,
    pub repos_open: bool,
    pub changes_open: bool,
    pub graph_open: bool,
    pub commit_detail: Option<CommitDetail>,
    pub show_commit: bool,
    pub commit_lines: usize,
    pub menu_open: bool,
    pub menu_cursor: usize,
    pub hover_menu: Option<usize>,
    pub activity_menu_open: bool,
    pub activity_menu_cursor: usize,
    pub hover_explorer_action: Option<(usize, ExplorerAction)>,
    pub rename: Option<RenamePrompt>,
    pub hover_title: Option<TitleAction>,
    pub hover_commit: Option<CommitAction>,
    pub hover_commit_input: bool,
    /// Whether the pointer rests on the always-visible command field.
    pub hover_command_bar: bool,
    pub commit_options_open: bool,
    pub commit_options_cursor: usize,
    pub hover_commit_option: Option<usize>,
    pub repos_visible: bool,
    pub changes_visible: bool,
    pub graph_visible: bool,
    pub side_by_side: bool,
    pub image_picker: Picker,
    pub drawn_kitty_image: bool,
    fs: Option<FsWatcher>,
    fs_pending: bool,
    fs_last_event: Instant,
}

impl App {
    pub fn new(repo: Repo, config: Config) -> Result<Self> {
        let managed = repo.is_repository();
        let status = if managed {
            Status::load(&repo)?
        } else {
            Status::default()
        };
        let theme = Theme::for_kind(config.theme);
        let graph = if managed {
            Graph::load(&repo, 80).unwrap_or_default()
        } else {
            Graph::default()
        };
        let graph_cursor = graph.first_commit().unwrap_or(0);
        let explorer = Explorer::load(&repo).unwrap_or_default();
        let sidebar_width = config.sidebar_width;
        let repos_visible = config.show_repositories;
        let changes_visible = config.show_changes;
        let graph_visible = config.show_graph;
        let activity = if config.show_explorer {
            Activity::Files
        } else if config.show_source_control {
            Activity::Git
        } else if config.show_search {
            Activity::Search
        } else if config.show_terminal {
            Activity::Terminal
        } else {
            Activity::Files
        };
        let mut app = Self {
            status,
            sync: None,
            graph,
            graph_cursor,
            theme,
            staged: Vec::new(),
            changes: Vec::new(),
            items: Vec::new(),
            cursor: 0,
            focus: Focus::Changes,
            activity,
            explorer,
            search: Search::default(),
            terminal: None,
            terminal_error: None,
            terminal_return: Activity::Files,
            terminal_cols: 80,
            terminal_rows: 24,
            search_pending: false,
            search_menu_open: false,
            search_menu_cursor: 0,
            hover_search_menu: None,
            search_job: None,
            search_last_edit: Instant::now(),
            tabs: Vec::new(),
            active_tab: None,
            file_editing: false,
            file_find: FileFind::default(),
            diff: None,
            diff_error: None,
            diff_rows: Vec::new(),
            diff_cursor: 0,
            diff_anchor: None,
            diff_text_anchor: None,
            diff_text_cursor: None,
            diff_inline_text_anchor: None,
            diff_inline_text_cursor: None,
            diff_offset: 0,
            diff_view_height: 0,
            diff_width: 0,
            diff_render_rows: 0,
            diff_side_rows: Vec::new(),
            diff_inline_rows: Vec::new(),
            list_offset: 0,
            list_view_height: 0,
            overlay: None,
            overlay_offset: 0,
            palette: None,
            recent_commands: Vec::new(),
            confirm: None,
            message: Input::default(),
            editing: false,
            amend: false,
            toast: None,
            should_quit: false,
            hits: HitAreas::default(),
            hover_item: None,
            hover_change_action: None,
            hover_activity: None,
            hover_activity_menu_button: false,
            hover_activity_menu: None,
            hover_section_header: None,
            hover_explorer: None,
            hover_search_row: None,
            hover_search_button: None,
            hover_tab: None,
            hover_tab_close: None,
            hover_line_action: None,
            hover_gap: None,
            diff_context: config.context_lines,
            sidebar_width,
            terminal_width: 0,
            hover_divider: false,
            resizing_sidebar: false,
            hover_diff_divider: false,
            resizing_diff: false,
            selecting_file: false,
            file_drag: None,
            file_drag_scrolled_at: Instant::now(),
            selecting_diff_text: false,
            diff_drag: None,
            diff_drag_scrolled_at: Instant::now(),
            hover_graph: None,
            graph_offset: 0,
            graph_view_height: 0,
            repos_open: true,
            changes_open: true,
            graph_open: true,
            commit_detail: None,
            show_commit: false,
            commit_lines: 0,
            menu_open: false,
            menu_cursor: 0,
            hover_menu: None,
            activity_menu_open: false,
            activity_menu_cursor: 0,
            hover_explorer_action: None,
            rename: None,
            hover_title: None,
            hover_commit: None,
            hover_commit_input: false,
            hover_command_bar: false,
            commit_options_open: false,
            commit_options_cursor: 0,
            hover_commit_option: None,
            repos_visible,
            changes_visible,
            graph_visible,
            side_by_side: false,
            image_picker: Picker::halfblocks(),
            drawn_kitty_image: false,
            fs: None,
            fs_pending: false,
            fs_last_event: Instant::now(),
            repo,
            config,
        };
        if app.activity == Activity::Terminal {
            app.ensure_terminal();
        }
        app.rebuild_lists();
        if app.config.watch {
            match FsWatcher::new(app.repo.root(), app.repo.git_dir()) {
                Ok(watcher) => app.fs = Some(watcher),
                Err(err) => app.set_error(format!("file watching disabled: {err}")),
            }
        }
        if !app.repo.is_repository() {
            app.set_info("Not a git repository — browsing files only".to_string());
        }
        app.preview_current_change();
        Ok(app)
    }

    pub fn list(&self, group: Group) -> &[Change] {
        match group {
            Group::Staged => &self.staged,
            Group::Changes => &self.changes,
        }
    }

    pub fn current(&self) -> Option<&(Group, Change)> {
        self.items.get(self.cursor)
    }

    /// Reload status, preserving the selection by (group, path). If an entry
    /// moved between groups (after staging, for example), follow it.
    pub fn refresh(&mut self) {
        if !self.repo.is_repository() {
            if let Err(err) = self.explorer.refresh(&self.repo) {
                self.set_error(format!("failed to refresh file tree: {err:#}"));
            }
            if self.activity == Activity::Search && !self.search.query.is_empty() {
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            self.fs_pending = false;
            return;
        }
        match Status::load(&self.repo) {
            Ok(status) => {
                let previous = self
                    .items
                    .get(self.cursor)
                    .map(|(group, change)| (*group, change.path.clone()));
                self.status = status;
                self.rebuild_lists();
                if let Some((group, path)) = previous {
                    let same_group = self
                        .items
                        .iter()
                        .position(|(g, c)| *g == group && c.path == path);
                    let same_path = self.items.iter().position(|(_, c)| c.path == path);
                    if let Some(index) = same_group.or(same_path) {
                        self.cursor = index;
                    }
                }
                if let Err(err) = self.explorer.refresh(&self.repo) {
                    self.set_error(format!("failed to refresh file tree: {err:#}"));
                }
                self.reload_graph();
                self.reload_active_view();
                self.cursor = self.cursor.min(self.items.len().saturating_sub(1));
                self.sync_cursor_with_active_tab();
                if self.activity == Activity::Search && !self.search.query.is_empty() {
                    self.search_pending = true;
                    self.search_last_edit = Instant::now();
                }
            }
            Err(err) => self.set_error(format!("refresh failed: {err:#}")),
        }
        self.fs_pending = false;
    }

    fn reload_graph(&mut self) {
        let previous = self
            .graph
            .line(self.graph_cursor)
            .and_then(|line| line.hash.clone());
        match Graph::load(&self.repo, 80) {
            Ok(graph) => {
                self.graph = graph;
                self.graph_cursor = previous
                    .and_then(|hash| {
                        self.graph
                            .lines
                            .iter()
                            .position(|line| line.hash.as_deref() == Some(hash.as_str()))
                    })
                    .or_else(|| self.graph.first_commit())
                    .unwrap_or(0);
            }
            Err(err) => {
                // Keep the last good graph: a failed `git log` (an index lock,
                // for example) should not blank the commit list.
                self.set_error(format!(
                    "could not load the commit graph: {}",
                    first_line(&err.to_string())
                ));
            }
        }
    }

    fn rebuild_lists(&mut self) {
        self.staged = self.status.staged().cloned().collect();
        self.changes = self.status.unstaged().cloned().collect();
        self.items = self
            .staged
            .iter()
            .cloned()
            .map(|change| (Group::Staged, change))
            .chain(
                self.changes
                    .iter()
                    .cloned()
                    .map(|change| (Group::Changes, change)),
            )
            .collect();
        if self.items.is_empty() {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(self.items.len() - 1);
        }
    }

    fn clear_diff(&mut self) {
        self.diff = None;
        self.diff_error = None;
        self.diff_rows.clear();
        self.diff_cursor = 0;
        self.diff_anchor = None;
        self.clear_diff_text_cursor();
        self.diff_offset = 0;
        self.diff_render_rows = 0;
        self.diff_side_rows.clear();
        self.diff_inline_rows.clear();
    }

    /// Drop the mouse text selection. It belongs to the row it started on, so
    /// a cursor move would otherwise leave `Enter` and `Ctrl+C` on the old line.
    fn clear_diff_text_cursor(&mut self) {
        self.diff_text_anchor = None;
        self.diff_text_cursor = None;
        self.diff_inline_text_anchor = None;
        self.diff_inline_text_cursor = None;
        self.selecting_diff_text = false;
        self.diff_drag = None;
    }

    fn reload_diff_for(&mut self, group: Group, path: &str) {
        self.clear_diff();
        let (group, change) = if let Some(change) = self
            .list(group)
            .iter()
            .find(|change| change.path == path)
            .cloned()
        {
            (group, change)
        } else if let Some((group, change)) = self
            .items
            .iter()
            .find(|(_, change)| change.path == path)
            .cloned()
        {
            (group, change)
        } else {
            self.diff_error = Some(format!("{path} is no longer in this change set"));
            return;
        };

        if change.kind == status::Kind::Unmerged {
            self.diff_error = Some(format!(
                "{}: {} — conflict resolution is not available yet",
                change.path,
                change.description()
            ));
            return;
        }

        match diff::load(&self.repo, &change, group.side(), self.diff_context) {
            Ok(diff) => {
                if diff.mode_change.is_some() {
                    self.diff_rows.push(DiffRow::Mode);
                }
                for (hunk_index, hunk) in diff.hunks.iter().enumerate() {
                    self.diff_rows.push(DiffRow::Hunk(hunk_index));
                    for line_index in 0..hunk.lines.len() {
                        self.diff_rows.push(DiffRow::Line {
                            hunk: hunk_index,
                            line: line_index,
                        });
                    }
                }
                self.diff = Some(diff);
            }
            Err(err) => self.diff_error = Some(format!("{err:#}")),
        }
    }

    fn open_diff_tab(&mut self, group: Group, path: &str, preview: bool) {
        let kind = TabKind::Diff {
            group,
            path: path.to_string(),
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.kind == kind) {
            self.activate_tab(index);
            return;
        }
        let index = if preview {
            if let Some(index) = self.tabs.iter().position(|tab| tab.preview) {
                self.tabs[index] = Tab::new(kind, true);
                index
            } else {
                self.tabs.push(Tab::new(kind, true));
                self.tabs.len() - 1
            }
        } else {
            self.tabs.push(Tab::new(kind, false));
            self.tabs.len() - 1
        };
        self.activate_tab(index);
    }

    fn open_file_tab(&mut self, path: &str) {
        if is_image_path(path) {
            self.open_image_tab(path);
        } else {
            self.open_text_tab(path);
        }
    }

    pub(crate) fn open_text_tab(&mut self, path: &str) {
        let kind = TabKind::File {
            path: path.to_string(),
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.kind == kind) {
            self.activate_tab(index);
            return;
        }

        let absolute = self.repo.root().join(path);
        let metadata = match std::fs::metadata(&absolute) {
            Ok(metadata) => metadata,
            Err(err) => {
                self.set_error(format!("failed to open {path}: {err}"));
                return;
            }
        };
        if metadata.len() > 2 * 1024 * 1024 {
            self.set_error(format!("{path} is too large to open (limit 2 MiB)"));
            return;
        }
        let text = match std::fs::read_to_string(&absolute) {
            Ok(text) => text,
            Err(err) => {
                self.set_error(format!("failed to open {path}: {err}"));
                return;
            }
        };

        let mut input = Input::default();
        input.set(&text);
        // Open at the top of the file: leaving the caret at the end would show
        // the last screenful and make scrolling down look broken.
        input.goto_line(0);
        let mut tab = Tab::new(kind, false);
        tab.file = Some(FileTab {
            path: path.to_string(),
            input,
            original: text,
            dirty: false,
            offset: 0,
            selection: None,
            scroll_hold: false,
            search_highlight: None,
        });
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.activate_tab(index);
    }

    fn open_image_tab(&mut self, path: &str) {
        let kind = TabKind::Image {
            path: path.to_string(),
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.kind == kind) {
            self.activate_tab(index);
            return;
        }
        let preview = match ImagePreview::load(self.repo.root(), path) {
            Ok(preview) => preview,
            Err(err) => {
                self.set_error(format!("failed to open {path}: {err:#}"));
                return;
            }
        };
        let mut tab = Tab::new(kind, false);
        tab.image = Some(preview);
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        self.activate_tab(index);
    }

    /// Put the caret under the pointer and switch the active file into edit mode.
    fn place_file_cursor(&mut self, position: Position) {
        let Some(index) = self.active_tab else {
            return;
        };
        let text = self.hits.file_text;
        if text.width == 0 || text.height == 0 {
            return;
        }
        let Some(offset) = self
            .tabs
            .get(index)
            .and_then(|tab| tab.file.as_ref())
            .map(|file| file.offset)
        else {
            return;
        };
        let row = offset + position.y.saturating_sub(text.y) as usize;
        let column = position.x.saturating_sub(text.x) as usize;
        if let Some(file) = self.tabs[index].file.as_mut() {
            file.input.move_to_visual(text.width as usize, row, column);
            file.selection = Some(file.input.cursor());
        }
        self.file_editing = true;
    }

    /// Scroll the active file view by `delta` visual lines.
    fn scroll_active_file(&mut self, delta: isize) -> bool {
        let Some(index) = self.active_tab else {
            return false;
        };
        let Some(file) = self.tabs[index].file.as_mut() else {
            return false;
        };
        if delta > 0 {
            file.offset = file.offset.saturating_add(delta as usize);
        } else {
            file.offset = file.offset.saturating_sub(delta.unsigned_abs());
        }
        // Keep the view where the scroll put it instead of snapping back to
        // the caret on the next frame.
        file.scroll_hold = true;
        true
    }

    /// Visual row under `position` for the current scroll offset. A pointer at
    /// or past an edge pins the caret to the first or last visible line, so a
    /// held drag keeps selecting as the view scrolls.
    fn file_row_at(&self, position: Position, offset: usize, text: Rect) -> usize {
        let last = text.y + text.height.saturating_sub(1);
        if position.y <= text.y {
            offset
        } else if position.y >= last {
            offset + text.height.saturating_sub(1) as usize
        } else {
            offset + (position.y - text.y) as usize
        }
    }

    /// Put the end of the active file selection under `position` without
    /// scrolling. The anchor stays where the drag started.
    fn place_file_selection_cursor(&mut self, position: Position) {
        let Some(index) = self.active_tab else {
            return;
        };
        let text = self.hits.file_text;
        if text.width == 0 || text.height == 0 {
            return;
        }
        let Some(file) = self.tabs.get(index).and_then(|tab| tab.file.as_ref()) else {
            return;
        };
        if file.selection.is_none() {
            return;
        }
        let row = self.file_row_at(position, file.offset, text);
        let x = position
            .x
            .clamp(text.x, text.x + text.width.saturating_sub(1));
        let column = (x - text.x) as usize;
        if let Some(file) = self.tabs[index].file.as_mut() {
            file.input.move_to_visual(text.width as usize, row, column);
        }
    }

    /// Extend a drag selection started by [`App::place_file_cursor`].
    fn extend_file_selection(&mut self, position: Position) {
        self.place_file_selection_cursor(position);
    }

    /// Scroll the view while a drag selection is held at the top or bottom
    /// edge, and keep the selection end pinned to that edge.
    fn auto_scroll_file_selection(&mut self) {
        if !self.selecting_file {
            return;
        }
        let Some(position) = self.file_drag else {
            return;
        };
        let text = self.hits.file_text;
        if text.height == 0 {
            return;
        }
        let last = text.y + text.height.saturating_sub(1);
        let delta = if position.y <= text.y {
            -1
        } else if position.y >= last {
            1
        } else {
            return;
        };
        if self.file_drag_scrolled_at.elapsed() < DRAG_SCROLL_INTERVAL {
            return;
        }
        if self.scroll_active_file(delta) {
            self.file_drag_scrolled_at = Instant::now();
            self.extend_file_selection(position);
        }
    }

    /// Scroll the diff view by `delta` rendered rows without touching the
    /// cursor or the text selection.
    fn scroll_diff(&mut self, delta: isize) -> bool {
        let height = self.diff_view_height.max(1);
        let max = self.diff_render_rows.saturating_sub(height);
        let next = (self.diff_offset as isize + delta).clamp(0, max as isize) as usize;
        let moved = next != self.diff_offset;
        self.diff_offset = next;
        moved
    }

    /// Scroll the diff while a text drag is held at the top or bottom edge,
    /// keeping the selection end pinned to that edge.
    fn auto_scroll_diff_text_selection(&mut self) {
        if !self.selecting_diff_text {
            return;
        }
        let Some(position) = self.diff_drag else {
            return;
        };
        let content = self.hits.diff;
        if content.height == 0 {
            return;
        }
        let last = content.y + content.height.saturating_sub(1);
        let delta = if position.y <= content.y {
            -1
        } else if position.y >= last {
            1
        } else {
            return;
        };
        if self.diff_drag_scrolled_at.elapsed() < DRAG_SCROLL_INTERVAL {
            return;
        }
        self.scroll_diff(delta);
        self.diff_drag_scrolled_at = Instant::now();
        self.extend_diff_selection(position);
    }

    fn active_selection(&self) -> Option<String> {
        self.active_file_tab().and_then(|file| file.selected_text())
    }

    /// Drop the one-character selection a plain click leaves behind.
    fn settle_file_selection(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        if let Some(file) = self.tabs[index].file.as_mut()
            && file.selection == Some(file.input.cursor())
        {
            file.selection = None;
        }
    }

    /// Copy the selected text. Returns false when there is nothing selected.
    fn copy_selection(&mut self) -> bool {
        let Some(text) = self.active_selection() else {
            return false;
        };
        match crate::clipboard::copy(&text) {
            Ok(()) => {
                let chars = text.chars().count();
                let lines = text.lines().count().max(1);
                if lines > 1 {
                    self.set_info(format!("Copied {lines} lines"));
                } else {
                    self.set_info(format!("Copied {chars} character(s)"));
                }
            }
            Err(err) => self.set_error(format!("copy failed: {err}")),
        }
        true
    }

    /// Ordered selection within one side of a side-by-side diff.
    pub fn diff_text_selection(&self) -> Option<DiffTextSelection> {
        let (side, anchor_hunk, anchor_line) = self.diff_text_anchor?;
        let (cursor_side, cursor_hunk, cursor_line) = self.diff_text_cursor?;
        if side != cursor_side {
            return None;
        }
        let anchor = (anchor_hunk, anchor_line);
        let cursor = (cursor_hunk, cursor_line);
        Some((side, anchor.min(cursor), anchor.max(cursor)))
    }

    /// Ordered line selection in the inline diff.
    pub fn diff_inline_text_selection(&self) -> Option<((usize, usize), (usize, usize))> {
        let anchor = self.diff_inline_text_anchor?;
        let cursor = self.diff_inline_text_cursor?;
        Some((anchor.min(cursor), anchor.max(cursor)))
    }

    /// Copy the selected lines from the diff. Line numbers are not part of the
    /// diff text, so they are never included.
    fn copy_diff_selection(&mut self) -> bool {
        let Some(diff) = self.diff.as_ref() else {
            return false;
        };
        if let Some((side, start, end)) = self.diff_text_selection() {
            let lines = selected_diff_lines(diff, side, start, end);
            if lines.is_empty() {
                return false;
            }
            let text = lines.join("\n");
            return match crate::clipboard::copy(&text) {
                Ok(()) => {
                    self.set_info(format!(
                        "Copied {} line(s) from the {} side",
                        lines.len(),
                        side.label()
                    ));
                    true
                }
                Err(err) => {
                    self.set_error(format!("copy failed: {err}"));
                    true
                }
            };
        }
        let Some((start, end)) = self.diff_inline_text_selection() else {
            return false;
        };
        let lines = selected_inline_diff_lines(diff, start, end);
        if lines.is_empty() {
            return false;
        }
        let text = lines.join("\n");
        match crate::clipboard::copy(&text) {
            Ok(()) => self.set_info(format!("Copied {} line(s)", lines.len())),
            Err(err) => self.set_error(format!("copy failed: {err}")),
        }
        true
    }

    fn start_diff_text_selection(
        &mut self,
        row: usize,
        hunk: usize,
        line: usize,
        side: DiffSide,
        position: Position,
    ) {
        self.diff_cursor = row;
        self.diff_anchor = None;
        self.diff_text_anchor = Some((side, hunk, line));
        self.diff_text_cursor = Some((side, hunk, line));
        self.selecting_diff_text = true;
        self.diff_drag = Some(position);
        self.diff_drag_scrolled_at = Instant::now();
    }

    fn start_diff_inline_text_selection(
        &mut self,
        row: usize,
        hunk: usize,
        line: usize,
        position: Position,
    ) {
        self.diff_cursor = row;
        self.diff_anchor = None;
        self.diff_inline_text_anchor = Some((hunk, line));
        self.diff_inline_text_cursor = Some((hunk, line));
        self.selecting_diff_text = true;
        self.diff_drag = Some(position);
        self.diff_drag_scrolled_at = Instant::now();
    }

    /// The rendered row under `position`, clamped to the diff viewport so a
    /// pointer held past an edge still maps to the first or last visible row.
    fn diff_visual_at(&self, position: Position) -> Option<usize> {
        let content = self.hits.diff;
        if content.width == 0 || content.height == 0 {
            return None;
        }
        let y = position
            .y
            .clamp(content.y, content.y + content.height.saturating_sub(1));
        Some(self.diff_offset + (y - content.y) as usize)
    }

    /// Move the end of the active diff selection under `position`, whichever
    /// layout (side-by-side or inline) started it.
    fn extend_diff_selection(&mut self, position: Position) {
        if self.diff_text_anchor.is_some() {
            self.extend_diff_text_selection(position);
        } else if self.diff_inline_text_anchor.is_some() {
            self.extend_diff_inline_text_selection(position);
        }
    }

    /// Move the end of the diff text selection under `position`. The viewport
    /// offset is part of the mapping, so the selection follows the pointer even
    /// after the wheel or an edge drag scrolled the diff.
    fn extend_diff_text_selection(&mut self, position: Position) {
        let Some((anchor_side, _, _)) = self.diff_text_anchor else {
            return;
        };
        let Some(visual) = self.diff_visual_at(position) else {
            return;
        };
        let content = self.hits.diff;
        let x = position
            .x
            .clamp(content.x, content.x + content.width.saturating_sub(1))
            .saturating_sub(content.x) as usize;
        let Some((hunk, line)) = self.nearest_diff_side_row(visual, x, anchor_side) else {
            return;
        };
        self.diff_text_cursor = Some((anchor_side, hunk, line));
        self.set_diff_cursor_line(hunk, line);
    }

    /// Move the end of the inline diff selection under `position`.
    fn extend_diff_inline_text_selection(&mut self, position: Position) {
        let Some(visual) = self.diff_visual_at(position) else {
            return;
        };
        let Some((hunk, line)) = self.nearest_diff_inline_row(visual) else {
            return;
        };
        self.diff_inline_text_cursor = Some((hunk, line));
        self.set_diff_cursor_line(hunk, line);
    }

    fn set_diff_cursor_line(&mut self, hunk: usize, line: usize) {
        if let Some(index) = self.diff_rows.iter().position(|row| {
            matches!(
                *row,
                DiffRow::Line {
                    hunk: row_hunk,
                    line: row_line,
                } if row_hunk == hunk && row_line == line
            )
        }) {
            self.diff_cursor = index;
        }
    }

    /// The side cell nearest to `visual` that belongs to `side` and spans
    /// column `x`. Rows without that side (hunk headers, gaps, or a line that
    /// exists only in the other pane) are skipped so an edge drag keeps
    /// selecting lines as the view scrolls.
    fn nearest_diff_side_row(
        &self,
        visual: usize,
        x: usize,
        side: DiffSide,
    ) -> Option<(usize, usize)> {
        let rows = &self.diff_side_rows;
        if rows.is_empty() {
            return None;
        }
        let start = visual.min(rows.len() - 1);
        let cell_at = |row: usize| -> Option<(usize, usize)> {
            rows.get(row)?
                .iter()
                .find_map(|(offset, width, cell_side, hunk, line)| {
                    (*cell_side == side && x >= *offset && x < *offset + *width)
                        .then_some((*hunk, *line))
                })
        };
        for distance in 0..rows.len() {
            if let Some(row) = start.checked_sub(distance)
                && let Some(hit) = cell_at(row)
            {
                return Some(hit);
            }
            let below = start + distance;
            if distance > 0
                && below < rows.len()
                && let Some(hit) = cell_at(below)
            {
                return Some(hit);
            }
        }
        None
    }

    /// The inline diff line nearest to `visual`. Hunk headers and gaps have no
    /// line, so the search skips them and stops at the closest body line.
    fn nearest_diff_inline_row(&self, visual: usize) -> Option<(usize, usize)> {
        let rows = &self.diff_inline_rows;
        if rows.is_empty() {
            return None;
        }
        let start = visual.min(rows.len() - 1);
        for distance in 0..rows.len() {
            if let Some(row) = start.checked_sub(distance)
                && let Some(line) = rows[row]
            {
                return Some(line);
            }
            let below = start + distance;
            if distance > 0
                && below < rows.len()
                && let Some(line) = rows[below]
            {
                return Some(line);
            }
        }
        None
    }

    /// Open the working-tree file at the line currently selected in the diff.
    fn edit_diff_line(&mut self) {
        if self.show_commit || self.active_file_tab().is_some() {
            return;
        }
        let Some((side, hunk, line_index)) = self.diff_text_cursor else {
            return;
        };
        let Some((_, change)) = self.current().cloned() else {
            return;
        };
        let number = self.diff.as_ref().and_then(|diff| {
            let line = diff.hunks.get(hunk)?.lines.get(line_index)?;
            match side {
                DiffSide::Left => line.old_no.or(line.new_no),
                DiffSide::Right => line.new_no.or(line.old_no),
            }
        });
        let Some(number) = number else {
            return;
        };
        self.open_file_tab(&change.path);
        if self.active_file_tab().is_none() {
            return;
        }
        if let Some(index) = self.active_tab
            && let Some(file) = self.tabs[index].file.as_mut()
        {
            file.input.goto_line(number.saturating_sub(1) as usize);
        }
        self.focus = Focus::Diff;
        self.file_editing = true;
    }

    fn open_commit_tab(&mut self, hash: &str, preview: bool) {
        let kind = TabKind::Commit {
            hash: hash.to_string(),
        };
        if let Some(index) = self.tabs.iter().position(|tab| tab.kind == kind) {
            self.activate_tab(index);
            return;
        }
        let index = if preview {
            if let Some(index) = self.tabs.iter().position(|tab| tab.preview) {
                self.tabs[index] = Tab::new(kind, true);
                index
            } else {
                self.tabs.push(Tab::new(kind, true));
                self.tabs.len() - 1
            }
        } else {
            self.tabs.push(Tab::new(kind, false));
            self.tabs.len() - 1
        };
        self.activate_tab(index);
    }

    fn activate_tab(&mut self, index: usize) {
        self.file_find.open = false;
        if index >= self.tabs.len() {
            self.active_tab = None;
            return;
        }
        self.active_tab = Some(index);
        self.editing = false;
        let kind = self.tabs[index].kind.clone();
        match kind {
            TabKind::Diff { group, path } => {
                if let Some(index) = self
                    .items
                    .iter()
                    .position(|(tab_group, change)| *tab_group == group && change.path == path)
                    .or_else(|| {
                        self.items
                            .iter()
                            .position(|(_, change)| change.path == path)
                    })
                {
                    self.cursor = index;
                }
                self.file_editing = false;
                self.show_commit = false;
                self.commit_detail = None;
                self.reload_diff_for(group, &path);
            }
            TabKind::Commit { hash } => {
                self.file_editing = false;
                self.show_commit = false;
                self.commit_detail = None;
                self.load_commit(&hash);
            }
            TabKind::File { .. } => {
                self.file_editing = true;
                self.show_commit = false;
                self.commit_detail = None;
                self.clear_diff();
            }
            TabKind::Image { .. } => {
                self.file_editing = false;
                self.show_commit = false;
                self.commit_detail = None;
                self.clear_diff();
                if let Some(tab) = self.tabs.get_mut(index)
                    && let Some(image) = tab.image.as_mut()
                {
                    image.invalidate_graphic();
                }
            }
        }
    }

    fn load_commit(&mut self, hash: &str) {
        match CommitDetail::load(&self.repo, hash) {
            Ok(detail) => {
                self.commit_detail = Some(detail);
                self.show_commit = true;
            }
            Err(err) => {
                self.show_commit = false;
                self.commit_detail = None;
                self.set_error(format!("failed to load commit: {err:#}"));
            }
        }
    }

    fn reload_active_view(&mut self) {
        let Some(index) = self.active_tab else {
            self.clear_diff();
            self.show_commit = false;
            self.commit_detail = None;
            self.file_editing = false;
            return;
        };
        let Some(tab) = self.tabs.get(index) else {
            self.active_tab = None;
            return;
        };
        let kind = tab.kind.clone();
        match kind {
            TabKind::Diff { group, path } => {
                let group = self
                    .current()
                    .filter(|(_, change)| change.path == path)
                    .map(|(group, _)| *group)
                    .unwrap_or(group);
                if let Some(tab) = self.tabs.get_mut(index) {
                    tab.kind = TabKind::Diff {
                        group,
                        path: path.clone(),
                    };
                }
                self.file_editing = false;
                self.show_commit = false;
                self.commit_detail = None;
                self.reload_diff_for(group, &path);
            }
            TabKind::Commit { hash } => {
                self.file_editing = false;
                self.load_commit(&hash);
            }
            TabKind::File { .. } => {}
            TabKind::Image { path } => {
                self.file_editing = false;
                match ImagePreview::load(self.repo.root(), &path) {
                    Ok(preview) => {
                        if let Some(tab) = self.tabs.get_mut(index) {
                            tab.image = Some(preview);
                        }
                    }
                    Err(err) => {
                        self.set_error(format!("failed to open {path}: {err:#}"));
                    }
                }
            }
        }
    }

    fn preview_current_change(&mut self) {
        if self.activity != Activity::Git {
            return;
        }
        if let Some((group, change)) = self.current().cloned() {
            self.open_diff_tab(group, &change.path, true);
        }
    }

    /// Keep the list cursor on the diff that is on screen. Committing or a
    /// filesystem refresh can renumber the list while a diff tab stays open,
    /// which used to leave `d` and `space` acting on a different file.
    fn sync_cursor_with_active_tab(&mut self) {
        if self.activity != Activity::Git || self.show_commit {
            return;
        }
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(TabKind::Diff { path, .. }) = self.tabs.get(index).map(|tab| tab.kind.clone())
        else {
            return;
        };
        if let Some(position) = self
            .items
            .iter()
            .position(|(_, change)| change.path == path)
        {
            self.cursor = position;
            self.ensure_cursor_visible();
            return;
        }
        self.preview_current_change();
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        if let Some(file) = self.tabs[index].file.as_ref()
            && file.dirty
        {
            self.set_info(format!(
                "Unsaved changes in {} — save before closing",
                file.path
            ));
            return;
        }
        let was_active = self.active_tab == Some(index);
        self.tabs.remove(index);
        if was_active {
            self.file_find.open = false;
        }
        if self.tabs.is_empty() {
            self.active_tab = None;
            self.file_editing = false;
            self.show_commit = false;
            self.commit_detail = None;
            self.clear_diff();
            return;
        }
        if was_active {
            self.activate_tab(index.min(self.tabs.len() - 1));
        } else if let Some(active) = self.active_tab
            && active > index
        {
            self.active_tab = Some(active - 1);
        }
    }

    fn close_commit_tabs(&mut self) {
        let active_kind = self
            .active_tab
            .and_then(|index| self.tabs.get(index))
            .map(|tab| tab.kind.clone());
        self.tabs
            .retain(|tab| !matches!(tab.kind, TabKind::Commit { .. }));
        self.active_tab =
            active_kind.and_then(|kind| self.tabs.iter().position(|tab| tab.kind == kind));
        if self.active_tab.is_none() {
            self.show_commit = false;
            self.commit_detail = None;
            self.clear_diff();
        }
    }

    pub fn activity_visible(&self, activity: Activity) -> bool {
        match activity {
            Activity::Files => self.config.show_explorer,
            Activity::Git => self.config.show_source_control,
            Activity::Search => self.config.show_search,
            Activity::Terminal => self.config.show_terminal,
        }
    }

    /// Width reserved for the activity bar. When every icon is hidden the bar
    /// collapses so the sidebar and editor get the space back.
    pub fn activity_bar_width(&self) -> u16 {
        if self.activity_visible(Activity::Files)
            || self.activity_visible(Activity::Git)
            || self.activity_visible(Activity::Search)
            || self.activity_visible(Activity::Terminal)
        {
            ACTIVITY_WIDTH
        } else {
            0
        }
    }

    fn toggle_activity_visibility(&mut self, index: usize) {
        match index {
            0 => self.config.show_explorer = !self.config.show_explorer,
            1 => self.config.show_source_control = !self.config.show_source_control,
            2 => self.config.show_search = !self.config.show_search,
            3 => self.config.show_terminal = !self.config.show_terminal,
            _ => return,
        }
    }

    fn toggle_activity_icon(&mut self, index: usize) {
        if index >= 4 {
            return;
        }
        self.toggle_activity_visibility(index);
        self.persist_config();
    }

    fn set_activity(&mut self, activity: Activity) {
        if activity == Activity::Terminal && self.activity != Activity::Terminal {
            self.terminal_return = self.activity;
        }
        self.activity = activity;
        self.focus = Focus::Changes;
        self.file_find.open = false;
        self.editing = false;
        self.file_editing = false;
        self.menu_open = false;
        self.activity_menu_open = false;
        self.commit_options_open = false;
        self.search_menu_open = false;
        self.overlay = None;
        self.search.field = if activity == Activity::Search {
            if self.search.query.is_empty() {
                self.search.clear_results();
            } else if self.search_job.is_none() {
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            Some(SearchField::Query)
        } else {
            None
        };
        self.hover_search_row = None;
        self.hover_search_button = None;
        self.hover_search_menu = None;
        // Source Control previews the selected change, but an editor or image
        // tab the user already has open keeps the pane.
        if activity == Activity::Git
            && !self.show_commit
            && self.active_file_tab().is_none()
            && self.active_image_tab().is_none()
        {
            self.preview_current_change();
        }
        if activity == Activity::Terminal {
            self.ensure_terminal();
        }
    }

    fn ensure_terminal(&mut self) {
        if self.terminal.is_some() {
            return;
        }
        match TerminalSession::spawn(self.repo.root(), self.terminal_cols, self.terminal_rows) {
            Ok(session) => {
                self.terminal = Some(session);
                self.terminal_error = None;
            }
            Err(err) => {
                let message = format!("failed to start terminal: {err:#}");
                self.terminal_error = Some(message.clone());
                self.set_error(message);
            }
        }
    }

    fn restart_terminal(&mut self) {
        self.terminal = None;
        self.terminal_error = None;
        self.ensure_terminal();
    }

    pub fn resize_terminal(&mut self, cols: u16, rows: u16) {
        self.terminal_cols = cols.max(1);
        self.terminal_rows = rows.max(1);
        if let Some(session) = self.terminal.as_mut() {
            session.resize(self.terminal_cols, self.terminal_rows);
        }
    }

    fn toggle_terminal(&mut self) {
        if self.activity == Activity::Terminal {
            let target = self.terminal_return;
            self.set_activity(target);
        } else {
            self.set_activity(Activity::Terminal);
        }
    }

    pub fn active_file_tab(&self) -> Option<&FileTab> {
        self.active_tab
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| tab.file.as_ref())
    }

    pub fn active_image_tab(&self) -> Option<&ImagePreview> {
        self.active_tab
            .and_then(|index| self.tabs.get(index))
            .and_then(|tab| tab.image.as_ref())
    }

    fn open_explorer_entry(&mut self) {
        let Some(entry) = self.explorer.selected_entry().cloned() else {
            return;
        };
        if entry.is_dir {
            self.explorer.toggle_selected();
            self.focus = Focus::Changes;
        } else {
            self.open_file_tab(&entry.path);
            let opened = self
                .active_tab
                .and_then(|index| self.tabs.get(index))
                .is_some_and(|tab| tab_path(tab) == Some(entry.path.as_str()));
            if opened {
                self.focus = Focus::Diff;
            }
        }
    }

    /// Move keyboard focus to an Explorer row before acting on it.
    fn select_explorer_row(&mut self, index: usize) {
        self.focus = Focus::Changes;
        self.editing = false;
        self.file_editing = false;
        self.explorer.selected = index;
    }

    /// Run a hover action for the Explorer row at `index`.
    fn run_explorer_action(&mut self, index: usize, action: ExplorerAction) {
        let Some(entry) = self.explorer.visible.get(index).cloned() else {
            return;
        };
        self.select_explorer_row(index);
        match action {
            ExplorerAction::ExpandAll if entry.is_dir => self.explorer.expand_all(&entry.path),
            ExplorerAction::CollapseAll if entry.is_dir => self.explorer.collapse_all(&entry.path),
            ExplorerAction::CopyName => {
                let name = entry_name(&entry.path).to_string();
                match crate::clipboard::copy(&name) {
                    Ok(()) => self.set_info(format!("Copied {name}")),
                    Err(err) => self.set_error(format!("copy failed: {err}")),
                }
            }
            ExplorerAction::Rename => self.begin_rename(&entry.path),
            ExplorerAction::Delete => self.request_delete(&entry.path, entry.is_dir),
            ExplorerAction::ExpandAll | ExplorerAction::CollapseAll => {}
        }
    }

    fn begin_rename(&mut self, path: &str) {
        if !self.repo.root().join(path).exists() {
            self.set_error(format!("{path} no longer exists"));
            return;
        }
        let name = entry_name(path);
        let mut input = Input::default();
        input.set(name);
        self.rename = Some(RenamePrompt {
            path: path.to_string(),
            input,
        });
    }

    fn apply_rename(&mut self) {
        let Some(prompt) = self.rename.take() else {
            return;
        };
        let name = prompt.input.text().trim().to_string();
        if name.is_empty() || name == "." || name == ".." || name.contains('/') {
            self.rename = Some(prompt);
            self.set_error("Enter a name without slashes".to_string());
            return;
        }
        let parent = prompt
            .path
            .rsplit_once('/')
            .map(|(parent, _)| parent)
            .unwrap_or("");
        let new_path = if parent.is_empty() {
            name
        } else {
            format!("{parent}/{name}")
        };
        if new_path == prompt.path {
            return;
        }
        let old_absolute = self.repo.root().join(&prompt.path);
        let new_absolute = self.repo.root().join(&new_path);
        if !old_absolute.exists() {
            self.set_error(format!("{} no longer exists", prompt.path));
            return;
        }
        if new_absolute.exists() {
            // A case-only rename points at the same file on a case-insensitive
            // filesystem and should still go ahead.
            let same = old_absolute.canonicalize().ok() == new_absolute.canonicalize().ok();
            if !same {
                self.rename = Some(prompt);
                self.set_error(format!("{new_path} already exists"));
                return;
            }
        }
        if let Err(err) = std::fs::rename(&old_absolute, &new_absolute) {
            self.rename = Some(prompt);
            self.set_error(format!("rename failed: {err}"));
            return;
        }
        let from = prompt.path;
        self.rebase_tabs(&from, &new_path);
        self.explorer.rebase(&from, &new_path);
        self.refresh();
        self.explorer.reveal(&new_path);
        self.focus = Focus::Changes;
        self.set_info(format!("Renamed {from} to {new_path}"));
    }

    fn request_delete(&mut self, path: &str, is_dir: bool) {
        if let Some(dirty) = self.dirty_under(path) {
            self.set_error(format!(
                "Unsaved changes in {dirty} — save or close it before deleting"
            ));
            return;
        }
        if !self.repo.root().join(path).exists() {
            self.set_error(format!("{path} no longer exists"));
            return;
        }
        self.confirm = Some(Confirm::Delete {
            path: path.to_string(),
            is_dir,
        });
    }

    /// The first open editor tab with unsaved changes at or below `path`.
    fn dirty_under(&self, path: &str) -> Option<String> {
        self.tabs
            .iter()
            .filter_map(|tab| tab.file.as_ref())
            .find(|file| file.dirty && path_is_under(&file.path, path))
            .map(|file| file.path.clone())
    }

    /// Keep open tabs pointing at the new locations after a rename.
    fn rebase_tabs(&mut self, from: &str, to: &str) {
        for tab in &mut self.tabs {
            match &mut tab.kind {
                TabKind::Diff { path, .. } | TabKind::File { path } | TabKind::Image { path } => {
                    if let Some(next) = rebase_path(path, from, to) {
                        *path = next;
                    }
                }
                TabKind::Commit { .. } => {}
            }
            if let Some(file) = tab.file.as_mut()
                && let Some(next) = rebase_path(&file.path, from, to)
            {
                file.path = next;
            }
            if let Some(image) = tab.image.as_mut()
                && let Some(next) = rebase_path(&image.path, from, to)
            {
                image.path = next;
            }
        }
    }

    fn close_tabs_under(&mut self, path: &str) {
        let indices: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab_path(tab).is_some_and(|tab_path| path_is_under(tab_path, path)))
            .map(|(index, _)| index)
            .rev()
            .collect();
        for index in indices {
            self.close_tab(index);
        }
    }

    fn save_active_file(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(file) = self.tabs.get(index).and_then(|tab| tab.file.as_ref()) else {
            return;
        };
        let path = file.path.clone();
        let text = file.input.text();
        if !file.dirty && text == file.original {
            self.set_info(format!("No changes to save in {path}"));
            return;
        }
        let absolute = self.repo.root().join(&path);
        match std::fs::write(&absolute, &text) {
            Ok(()) => {
                if let Some(file) = self.tabs[index].file.as_mut() {
                    file.original = text;
                    file.dirty = false;
                }
                self.refresh();
                self.set_info(format!("Saved {path}"));
            }
            Err(err) => self.set_error(format!("save failed for {path}: {err}")),
        }
    }

    /// Write every file tab with unsaved edits. Returns false if any write failed.
    fn save_dirty_files(&mut self) -> bool {
        let root = self.repo.root().to_path_buf();
        let mut saved = Vec::new();
        let mut errors = Vec::new();
        for tab in &mut self.tabs {
            let Some(file) = tab.file.as_mut() else {
                continue;
            };
            if !file.dirty {
                continue;
            }
            let text = file.input.text();
            match std::fs::write(root.join(&file.path), &text) {
                Ok(()) => {
                    file.original = text;
                    file.dirty = false;
                    saved.push(file.path.clone());
                }
                Err(err) => errors.push(format!("{}: {err}", file.path)),
            }
        }
        if !errors.is_empty() {
            self.set_error(format!("save failed: {}", errors.join("; ")));
            return false;
        }
        if !saved.is_empty() {
            self.refresh();
            self.set_info(format!("Saved {}", saved.join(", ")));
        }
        true
    }

    fn dirty_file_paths(&self) -> Vec<String> {
        self.tabs
            .iter()
            .filter_map(|tab| {
                let file = tab.file.as_ref()?;
                file.dirty.then(|| file.path.clone())
            })
            .collect()
    }

    fn search_input_mut(&mut self, field: SearchField) -> &mut Input {
        match field {
            SearchField::Query => &mut self.search.query,
            SearchField::Replace => &mut self.search.replace,
            SearchField::Include => &mut self.search.include,
            SearchField::Exclude => &mut self.search.exclude,
        }
    }

    /// Query, include and exclude edits schedule a debounced search. The
    /// replacement text does not change what is found.
    fn search_input_changed(&mut self, field: SearchField) {
        if field != SearchField::Replace {
            self.search_pending = true;
            self.search_last_edit = Instant::now();
        }
    }

    /// Synchronous search, used by tests and by the replace flow once the
    /// files are already being rewritten on the UI thread.
    #[cfg(test)]
    fn search_sync(&mut self) {
        self.search_pending = false;
        let request = self.search.request();
        if request.query.is_empty() {
            self.search.clear_results();
            return;
        }
        match search::find(&self.repo, &request) {
            Ok(results) => self.search.apply(results, request.query),
            Err(err) => self.set_error(format!("search failed: {err:#}")),
        }
    }

    /// Start a search on a worker thread. Any previous scan is cancelled by
    /// dropping its job, so typing a new query never waits for the old one.
    fn start_search(&mut self) {
        self.search_pending = false;
        let request = self.search.request();
        if request.query.is_empty() {
            self.search_job = None;
            self.search.clear_results();
            return;
        }

        let repo = self.repo.clone();
        let worker_request = request.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel);
        let (tx, rx) = channel();
        thread::spawn(move || {
            let result = search::find_with_cancel(&repo, &worker_request, &worker_cancel);
            let _ = tx.send(result);
        });

        self.search_job = Some(SearchJob {
            request,
            rx,
            cancel,
        });
        self.search.searching = true;
    }

    fn poll_search(&mut self) {
        let Some(outcome) = self.search_job.as_ref().map(|job| job.rx.try_recv()) else {
            return;
        };
        match outcome {
            Ok(Ok(results)) => {
                let request = self.search_job.as_ref().map(|job| job.request.clone());
                self.search_job = None;
                self.search.searching = false;
                let Some(request) = request else {
                    return;
                };
                if request.same_search(&self.search.request()) {
                    self.search.apply(results, request.query);
                } else if self.search.query.is_empty() {
                    self.search.clear_results();
                } else {
                    self.search_pending = true;
                }
            }
            Ok(Err(err)) => {
                let stale = self
                    .search_job
                    .as_ref()
                    .is_some_and(|job| !job.request.same_search(&self.search.request()));
                self.search_job = None;
                self.search.searching = false;
                if stale {
                    self.search_pending = true;
                } else {
                    self.set_error(format!("search failed: {err:#}"));
                }
            }
            Err(TryRecvError::Disconnected) => {
                self.search_job = None;
                self.search.searching = false;
                self.set_error("The search worker ended unexpectedly".to_string());
            }
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Open find-in-file with the caret as the starting point. The query is
    /// kept between openings, so repeating Ctrl+F searches for the same text.
    fn open_file_find(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(file) = self.tabs.get(index).and_then(|tab| tab.file.as_ref()) else {
            return;
        };
        self.file_find.anchor = file.input.cursor();
        self.file_find.open = true;
        self.refresh_file_find();
    }

    /// Recompute the matches for the current query against the buffer and put
    /// the caret on the first match at or after the anchor.
    fn refresh_file_find(&mut self) {
        let Some(index) = self.active_tab else {
            self.file_find.open = false;
            return;
        };
        let Some(file) = self.tabs.get(index).and_then(|tab| tab.file.as_ref()) else {
            self.file_find.open = false;
            return;
        };
        let text = file.input.text();
        let query = self.file_find.query.text();
        let matches = file_search::matches(&text, &query);
        let current = if matches.is_empty() {
            None
        } else {
            // A match that covers the anchor counts, so opening find with the
            // caret inside a word lands on that word instead of the next one.
            let position = matches.partition_point(|(_, end)| *end <= self.file_find.anchor);
            Some(if position >= matches.len() {
                0
            } else {
                position
            })
        };
        self.file_find.matches = matches;
        self.file_find.current = current;
        self.scroll_to_file_find(index);
    }

    /// Move from match to match; `forward` wraps at the ends.
    fn step_file_find(&mut self, forward: bool) {
        let len = self.file_find.matches.len();
        if len == 0 {
            return;
        }
        let current = self.file_find.current.unwrap_or(0);
        let next = if forward {
            (current + 1) % len
        } else {
            (current + len - 1) % len
        };
        self.file_find.current = Some(next);
        self.file_find.anchor = self.file_find.matches[next].0;
        if let Some(index) = self.active_tab {
            self.scroll_to_file_find(index);
        }
    }

    /// Put the file caret on the current match and scroll its visual line into
    /// view. Only the active file's in-memory buffer is touched.
    fn scroll_to_file_find(&mut self, index: usize) {
        let Some((start, _)) = self.file_find.current_match() else {
            return;
        };
        let width = if self.hits.file_text.width == 0 {
            80
        } else {
            self.hits.file_text.width as usize
        };
        let Some(file) = self.tabs.get_mut(index).and_then(|tab| tab.file.as_mut()) else {
            return;
        };
        file.input.move_to(start);
        file.selection = None;
        file.scroll_hold = false;
        let (lines, _) = file.input.layout_with_source(width);
        let visual = lines
            .iter()
            .rposition(|line| line.index <= start)
            .unwrap_or(0);
        file.offset = visual.saturating_sub(2);
    }

    fn handle_file_find_key(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            KeyCode::Esc => self.file_find.open = false,
            KeyCode::Enter => self.step_file_find(!shift),
            KeyCode::Down => self.step_file_find(true),
            KeyCode::Up => self.step_file_find(false),
            KeyCode::Char('z' | 'Z') if control => {
                let changed = if shift {
                    self.file_find.query.redo()
                } else {
                    self.file_find.query.undo()
                };
                if changed {
                    self.refresh_file_find();
                }
            }
            KeyCode::Char('y' | 'Y') if control => {
                if self.file_find.query.redo() {
                    self.refresh_file_find();
                }
            }
            KeyCode::Char('v' | 'V') if control => {
                let changed = self
                    .clipboard_text()
                    .is_some_and(|text| self.file_find.query.insert_pasted(&text));
                if changed {
                    self.refresh_file_find();
                }
            }
            KeyCode::Char('u') if control => {
                self.file_find.query.clear();
                self.refresh_file_find();
            }
            KeyCode::Char(ch) if !control && !alt => {
                self.file_find.query.insert(ch);
                self.refresh_file_find();
            }
            KeyCode::Backspace => {
                self.file_find.query.backspace();
                self.refresh_file_find();
            }
            KeyCode::Delete => {
                self.file_find.query.delete();
                self.refresh_file_find();
            }
            KeyCode::Left => self.file_find.query.left(),
            KeyCode::Right => self.file_find.query.right(),
            KeyCode::Home => self.file_find.query.home(),
            KeyCode::End => self.file_find.query.end(),
            _ => {}
        }
    }

    fn toggle_search_replace(&mut self) {
        self.search.show_replace = !self.search.show_replace;
        self.focus = Focus::Changes;
        if self.search.show_replace {
            self.search.field = Some(SearchField::Replace);
        } else if self.search.field == Some(SearchField::Replace) {
            self.search.field = Some(SearchField::Query);
        }
    }

    fn toggle_search_menu(&mut self) {
        self.search_menu_open = !self.search_menu_open;
        self.search_menu_cursor = 0;
        self.focus = Focus::Changes;
        if self.search_menu_open {
            self.search.field = None;
            self.editing = false;
            self.file_editing = false;
        }
    }

    fn activate_search_menu_item(&mut self, index: usize) {
        self.focus = Focus::Changes;
        self.editing = false;
        self.file_editing = false;
        match index {
            0 => {
                self.search.match_case = !self.search.match_case;
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            1 => {
                self.search.whole_word = !self.search.whole_word;
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            2 => {
                self.search.regex = !self.search.regex;
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            3 => {
                self.search_menu_open = false;
                self.search.show_replace = !self.search.show_replace;
                if self.search.show_replace {
                    self.search.field = Some(SearchField::Replace);
                } else {
                    self.search.field = None;
                }
            }
            4 => {
                self.search_menu_open = false;
                self.search.show_include = !self.search.show_include;
                if self.search.show_include {
                    self.search.field = Some(SearchField::Include);
                } else {
                    self.search.field = None;
                }
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            5 => {
                self.search_menu_open = false;
                self.search.show_exclude = !self.search.show_exclude;
                if self.search.show_exclude {
                    self.search.field = Some(SearchField::Exclude);
                } else {
                    self.search.field = None;
                }
                self.search_pending = true;
                self.search_last_edit = Instant::now();
            }
            _ => {}
        }
    }

    fn toggle_search_filters(&mut self) {
        let show = !(self.search.show_include && self.search.show_exclude);
        self.search.show_include = show;
        self.search.show_exclude = show;
        self.focus = Focus::Changes;
        if !show
            && matches!(
                self.search.field,
                Some(SearchField::Include | SearchField::Exclude)
            )
        {
            self.search.field = Some(SearchField::Query);
        }
        self.search_pending = true;
        self.search_last_edit = Instant::now();
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let field = self.search.field.unwrap_or(SearchField::Query);
        self.focus = Focus::Changes;

        if control && shift && key.code == KeyCode::Char('h') {
            self.toggle_search_filters();
            return;
        }
        if control && key.code == KeyCode::Char('h') {
            self.toggle_search_replace();
            return;
        }
        if alt && key.code == KeyCode::Char('c') {
            self.search.match_case = !self.search.match_case;
            self.search_pending = true;
            self.search_last_edit = Instant::now();
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.focus = Focus::Changes;
                self.search.field = None;
                if self.search_pending {
                    self.start_search();
                }
            }
            KeyCode::Tab => {
                self.focus = Focus::Changes;
                self.search.cycle_field(shift);
            }
            KeyCode::BackTab => {
                self.focus = Focus::Changes;
                self.search.cycle_field(true);
            }
            KeyCode::Enter if control || field == SearchField::Replace => {
                self.replace_all_search();
            }
            KeyCode::Enter => {
                self.start_search();
                self.search.field = None;
            }
            KeyCode::Char('z' | 'Z') if control => {
                let changed = if shift {
                    self.search_input_mut(field).redo()
                } else {
                    self.search_input_mut(field).undo()
                };
                if changed {
                    self.search_input_changed(field);
                }
            }
            KeyCode::Char('y' | 'Y') if control => {
                if self.search_input_mut(field).redo() {
                    self.search_input_changed(field);
                }
            }
            KeyCode::Char('v' | 'V') if control => {
                if let Some(text) = self.clipboard_text()
                    && self.search_input_mut(field).insert_pasted(&text)
                {
                    self.search_input_changed(field);
                }
            }
            KeyCode::Char('u') if control => {
                self.search_input_mut(field).clear();
                self.search_input_changed(field);
            }
            KeyCode::Char(ch) if !control && !alt => {
                self.search_input_mut(field).insert(ch);
                self.search_input_changed(field);
            }
            KeyCode::Backspace => {
                self.search_input_mut(field).backspace();
                self.search_input_changed(field);
            }
            KeyCode::Delete => {
                self.search_input_mut(field).delete();
                self.search_input_changed(field);
            }
            KeyCode::Left => self.search_input_mut(field).left(),
            KeyCode::Right => self.search_input_mut(field).right(),
            KeyCode::Home => self.search_input_mut(field).home(),
            KeyCode::End => self.search_input_mut(field).end(),
            _ => {}
        }
    }

    fn activate_search_row(&mut self) {
        let Some(row) = self.search.selected_row() else {
            return;
        };
        match row {
            SearchRow::File(file) => self.search.toggle_file(file),
            SearchRow::Match { file, index } => {
                let Some(result) = self.search.files.get(file) else {
                    return;
                };
                let Some(hit) = result.matches.get(index) else {
                    return;
                };
                let path = result.path.clone();
                let line = hit.line;
                let column = hit.column;
                let request = self.search.request();
                self.open_file_tab(&path);
                if self.active_file_tab().is_none() {
                    return;
                }
                if let Some(tab_index) = self.active_tab
                    && let Some(file_tab) = self.tabs[tab_index].file.as_mut()
                {
                    let text = file_tab.input.text();
                    let matches = crate::search::match_ranges(&text, &request);
                    let target = crate::search::char_offset(&text, line, column);
                    let current = matches
                        .iter()
                        .position(|(start, _)| *start == target)
                        .or_else(|| {
                            matches
                                .iter()
                                .position(|(start, end)| target >= *start && target < *end)
                        });
                    file_tab.search_highlight = Some(SearchHighlight { matches, current });
                    file_tab.input.goto_line(line);
                    for _ in 0..column {
                        file_tab.input.right();
                    }
                    file_tab.offset = line.saturating_sub(2);
                }
                self.focus = Focus::Diff;
                self.file_editing = true;
            }
        }
    }

    fn replace_all_search(&mut self) {
        let request = self.search.request();
        if request.query.is_empty() {
            self.set_info("Type something to search for first".to_string());
            return;
        }
        // Stop any background reader before rewriting files.
        self.search_job = None;
        self.search.searching = false;
        self.search_pending = false;
        let skip = self.dirty_file_paths();
        let report = search::replace_all(&self.repo, &request, &skip);
        if report.truncated {
            self.set_error(
                "Too many matches to replace safely — narrow the search first".to_string(),
            );
            return;
        }

        let mut reload_errors = Vec::new();
        for path in &report.changed {
            let absolute = self.repo.root().join(path);
            let text = match std::fs::read_to_string(&absolute) {
                Ok(text) => text,
                Err(err) => {
                    reload_errors.push(format!("{path}: {err}"));
                    continue;
                }
            };
            if let Some(file) = self
                .tabs
                .iter_mut()
                .filter_map(|tab| tab.file.as_mut())
                .find(|file| &file.path == path)
            {
                file.input.set(&text);
                file.original = text;
                file.dirty = false;
                file.selection = None;
            }
        }

        if report.occurrences > 0 {
            self.refresh();
            self.start_search();
        }

        if !report.errors.is_empty() {
            self.set_error(format!("replace failed: {}", report.errors.join("; ")));
        } else if !reload_errors.is_empty() {
            self.set_error(format!(
                "the files were replaced but could not be reloaded — reopen them: {}",
                reload_errors.join("; ")
            ));
        } else if report.occurrences > 0 {
            let mut message = format!(
                "Replaced {} occurrence(s) in {} file(s)",
                report.occurrences, report.files
            );
            if !report.skipped.is_empty() {
                message.push_str(&format!(
                    " — skipped {} unsaved file(s)",
                    report.skipped.len()
                ));
            }
            self.set_info(message);
        } else if !report.skipped.is_empty() {
            self.set_error(format!(
                "Skipped {} file(s) with unsaved changes; save them first",
                report.skipped.len()
            ));
        } else {
            self.set_info("Nothing to replace".to_string());
        }
    }

    /// Quit directly, or ask what to do about unsaved editor tabs first.
    fn request_quit(&mut self) {
        let dirty = self.dirty_file_paths();
        if dirty.is_empty() {
            self.should_quit = true;
        } else {
            self.confirm = Some(Confirm::QuitUnsaved(dirty));
        }
    }

    fn clipboard_text(&mut self) -> Option<String> {
        match crate::clipboard::paste() {
            Ok(text) if !text.is_empty() => Some(text),
            Ok(_) => None,
            Err(err) => {
                self.set_error(format!("paste failed: {err}"));
                None
            }
        }
    }

    fn paste_active_file(&mut self, text: &str) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(file) = self.tabs[index].file.as_mut() else {
            return;
        };
        if !file.input.insert_pasted(text) {
            return;
        }
        file.dirty = file.input.text() != file.original;
        file.selection = None;
        file.scroll_hold = false;
        file.search_highlight = None;
    }

    fn restore_active_file(&mut self, redo: bool) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(file) = self.tabs[index].file.as_mut() else {
            return;
        };
        let changed = if redo {
            file.input.redo()
        } else {
            file.input.undo()
        };
        if !changed {
            return;
        }
        file.dirty = file.input.text() != file.original;
        file.selection = None;
        file.scroll_hold = false;
        file.search_highlight = None;
    }

    fn handle_file_key(&mut self, key: KeyEvent) -> Result<()> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        if control && key.code == KeyCode::Char('s') {
            self.save_active_file();
            return Ok(());
        }
        if control && matches!(key.code, KeyCode::Char('z' | 'Z')) {
            self.restore_active_file(shift);
            return Ok(());
        }
        if control && matches!(key.code, KeyCode::Char('y' | 'Y')) {
            self.restore_active_file(true);
            return Ok(());
        }
        if control && matches!(key.code, KeyCode::Char('v' | 'V')) {
            if let Some(text) = self.clipboard_text() {
                self.paste_active_file(&text);
            }
            return Ok(());
        }
        if key.code == KeyCode::Esc {
            self.file_editing = false;
            return Ok(());
        }
        if control {
            return Ok(());
        }

        let Some(index) = self.active_tab else {
            self.file_editing = false;
            return Ok(());
        };
        let Some(file) = self.tabs.get_mut(index).and_then(|tab| tab.file.as_mut()) else {
            self.file_editing = false;
            return Ok(());
        };
        // Any key press brings the view back to the caret after a wheel scroll.
        file.scroll_hold = false;

        let movement = matches!(
            key.code,
            KeyCode::Left
                | KeyCode::Right
                | KeyCode::Up
                | KeyCode::Down
                | KeyCode::Home
                | KeyCode::End
                | KeyCode::PageUp
                | KeyCode::PageDown
        );
        if shift && movement {
            if file.selection.is_none() {
                file.selection = Some(file.input.cursor());
            }
        } else {
            file.selection = None;
        }

        let mut edited = false;
        match key.code {
            KeyCode::Char(ch) if !alt => {
                file.input.insert(ch);
                edited = true;
            }
            KeyCode::Tab => {
                file.input.insert_str("    ");
                edited = true;
            }
            KeyCode::Enter => {
                file.input.insert_newline();
                edited = true;
            }
            KeyCode::Backspace => {
                file.input.backspace();
                edited = true;
            }
            KeyCode::Delete => {
                file.input.delete();
                edited = true;
            }
            KeyCode::Left => file.input.left(),
            KeyCode::Right => file.input.right(),
            KeyCode::Up => file.input.up(),
            KeyCode::Down => file.input.down(),
            KeyCode::Home => file.input.home(),
            KeyCode::End => file.input.end(),
            KeyCode::PageUp => {
                for _ in 0..10 {
                    file.input.up();
                }
            }
            KeyCode::PageDown => {
                for _ in 0..10 {
                    file.input.down();
                }
            }
            _ => {}
        }
        if edited {
            file.dirty = file.input.text() != file.original;
            file.search_highlight = None;
        }
        Ok(())
    }

    pub fn on_key(&mut self, key: KeyEvent) -> Result<()> {
        self.hover_item = None;
        self.hover_change_action = None;
        self.hover_activity = None;
        self.hover_activity_menu_button = false;
        self.hover_activity_menu = None;
        self.hover_section_header = None;
        self.hover_explorer = None;
        self.hover_search_row = None;
        self.hover_search_button = None;
        self.hover_search_menu = None;
        self.hover_tab = None;
        self.hover_tab_close = None;
        self.hover_line_action = None;
        self.hover_gap = None;
        self.hover_graph = None;
        self.hover_divider = false;
        self.hover_diff_divider = false;
        self.hover_menu = None;
        self.hover_explorer_action = None;
        self.hover_title = None;
        self.hover_commit = None;
        self.hover_commit_input = false;
        self.hover_commit_option = None;

        if self.palette.is_some() {
            return self.handle_palette_key(key);
        }

        if self.rename.is_some() {
            self.handle_rename_key(key);
            return Ok(());
        }

        if self.activity_menu_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => {
                    self.activity_menu_open = false;
                    return Ok(());
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    self.activity_menu_cursor = (self.activity_menu_cursor + 1) % 4;
                    return Ok(());
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.activity_menu_cursor = (self.activity_menu_cursor + 3) % 4;
                    return Ok(());
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    let cursor = self.activity_menu_cursor;
                    self.toggle_activity_icon(cursor);
                    return Ok(());
                }
                _ => self.activity_menu_open = false,
            }
        }

        if self.confirm.is_none() && self.overlay.is_none() && self.activity == Activity::Terminal {
            return self.handle_terminal_key(key);
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            if self.confirm.is_none() && self.copy_selection() {
                return Ok(());
            }
            if self.confirm.is_none() && self.copy_diff_selection() {
                return Ok(());
            }
            self.should_quit = true;
            return Ok(());
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('q') {
            self.request_quit();
            return Ok(());
        }

        if self.confirm.is_some() {
            self.handle_confirm_key(key);
            return Ok(());
        }

        // Palette shortcuts work in every activity, including while a file is
        // being edited.
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if (control && !alt && matches!(key.code, KeyCode::Char('`' | '~' | ' ')))
            || (key.code == KeyCode::Null && !alt)
            || (key.code == KeyCode::F(12) && !control && !alt)
        {
            self.toggle_terminal();
            return Ok(());
        }
        if control && shift && !alt && matches!(key.code, KeyCode::Char('p' | 'P')) {
            self.open_palette(PaletteMode::Files);
            return Ok(());
        }
        if control && !shift && !alt && key.code == KeyCode::Char('p') {
            self.open_palette(PaletteMode::Files);
            return Ok(());
        }
        if key.code == KeyCode::F(1) && !control && !alt {
            self.open_palette(PaletteMode::Files);
            return Ok(());
        }
        if control && !shift && !alt && key.code == KeyCode::Char('g') {
            self.open_palette(PaletteMode::Lines);
            return Ok(());
        }

        if key.modifiers.contains(KeyModifiers::CONTROL)
            && key.modifiers.contains(KeyModifiers::SHIFT)
        {
            match key.code {
                KeyCode::Char('e' | 'E') => {
                    self.set_activity(Activity::Files);
                    return Ok(());
                }
                KeyCode::Char('f' | 'F') => {
                    self.set_activity(Activity::Search);
                    return Ok(());
                }
                KeyCode::Char('g' | 'G') => {
                    self.set_activity(Activity::Git);
                    return Ok(());
                }
                _ => {}
            }
        }

        if self.editing {
            self.handle_edit_key(key);
            return Ok(());
        }

        if self.commit_options_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') => self.commit_options_open = false,
                KeyCode::Char('j') | KeyCode::Down => {
                    self.commit_options_cursor = (self.commit_options_cursor + 1) % 2;
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.commit_options_cursor = (self.commit_options_cursor + 1) % 2;
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.run_commit_option(self.commit_options_cursor);
                }
                _ => {}
            }
            return Ok(());
        }

        if self.menu_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('m') => self.menu_open = false,
                KeyCode::Char('j') | KeyCode::Down => {
                    self.menu_cursor = (self.menu_cursor + 1) % 3;
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.menu_cursor = (self.menu_cursor + 2) % 3;
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.toggle_section(self.menu_cursor);
                }
                _ => {}
            }
            return Ok(());
        }

        if self.overlay.is_some() {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => self.overlay = None,
                KeyCode::Char('j') | KeyCode::Down => {
                    self.overlay_offset = self.overlay_offset.saturating_add(1)
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.overlay_offset = self.overlay_offset.saturating_sub(1)
                }
                KeyCode::PageDown => self.overlay_offset = self.overlay_offset.saturating_add(10),
                KeyCode::PageUp => self.overlay_offset = self.overlay_offset.saturating_sub(10),
                _ => {}
            }
            return Ok(());
        }

        if self.activity == Activity::Search && self.search_menu_open {
            match key.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Char('m') => {
                    self.search_menu_open = false;
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    self.search_menu_cursor = (self.search_menu_cursor + 1) % 6;
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    self.search_menu_cursor = (self.search_menu_cursor + 5) % 6;
                }
                KeyCode::Enter | KeyCode::Char(' ') => {
                    self.activate_search_menu_item(self.search_menu_cursor);
                }
                _ => {}
            }
            return Ok(());
        }

        if self.activity == Activity::Search && self.search.field.is_some() {
            self.handle_search_key(key);
            return Ok(());
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            self.save_active_file();
            return Ok(());
        }

        // Ctrl+F belongs to the file that has the caret: search its buffer
        // instead of switching to the project-wide Search activity.
        let find_in_file = self.focus == Focus::Diff && self.active_file_tab().is_some();
        if self.file_find.open && find_in_file {
            self.handle_file_find_key(key);
            return Ok(());
        }
        if find_in_file
            && key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::SHIFT)
            && !key.modifiers.contains(KeyModifiers::ALT)
            && matches!(key.code, KeyCode::Char('f' | 'F'))
        {
            self.open_file_find();
            return Ok(());
        }

        if self.file_editing {
            self.handle_file_key(key)?;
            return Ok(());
        }

        if self.activity == Activity::Search {
            match key.code {
                KeyCode::Char('h')
                    if key.modifiers.contains(KeyModifiers::CONTROL)
                        && key.modifiers.contains(KeyModifiers::SHIFT) =>
                {
                    self.toggle_search_filters();
                    return Ok(());
                }
                KeyCode::Char('h') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.toggle_search_replace();
                    return Ok(());
                }
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::ALT) => {
                    self.search.match_case = !self.search.match_case;
                    self.search_pending = true;
                    self.search_last_edit = Instant::now();
                    return Ok(());
                }
                KeyCode::Enter if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.replace_all_search();
                    return Ok(());
                }
                KeyCode::Char('/') | KeyCode::Tab | KeyCode::BackTab => {
                    self.focus = Focus::Changes;
                    self.file_editing = false;
                    self.search.field = Some(SearchField::Query);
                    return Ok(());
                }
                KeyCode::Esc => {
                    self.focus = Focus::Changes;
                    self.file_editing = false;
                    return Ok(());
                }
                KeyCode::Char('h') | KeyCode::Left if self.focus == Focus::Changes => {
                    self.search.collapse_selected();
                    return Ok(());
                }
                KeyCode::Char('l') | KeyCode::Right if self.focus == Focus::Changes => {
                    self.search.expand_selected();
                    return Ok(());
                }
                _ => {}
            }
        }

        // Letter shortcuts are unmodified. A Control or Alt chord that reaches
        // this point (Ctrl+P, Ctrl+F, Ctrl+U, ...) must not pull, fetch,
        // unstage or discard anything.
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Ok(());
        }

        match key.code {
            KeyCode::Char('q') => self.request_quit(),
            KeyCode::Char('?') => {
                self.overlay = Some(Overlay::Help);
                self.overlay_offset = 0;
            }
            KeyCode::Char('L') => {
                self.overlay = Some(Overlay::Log);
                self.overlay_offset = 0;
            }
            KeyCode::Char('r') => self.refresh(),
            KeyCode::Char('f') => self.start_sync(SyncKind::Fetch),
            KeyCode::Char('p') => self.start_sync(SyncKind::Pull),
            KeyCode::Char('P') => self.start_sync(SyncKind::Push),
            KeyCode::Char('m') => {
                if self.activity == Activity::Git {
                    self.menu_open = true;
                    self.menu_cursor = 0;
                }
            }
            KeyCode::Tab => {
                if self.activity == Activity::Files {
                    if self.focus == Focus::Diff {
                        self.focus = Focus::Changes;
                    } else if self.active_tab.is_some() {
                        self.focus = Focus::Diff;
                    }
                } else {
                    match self.focus {
                        Focus::Changes => {
                            if self.graph_visible
                                && self.graph_open
                                && self.graph.commit_count() > 0
                            {
                                self.focus = Focus::Graph;
                            } else if self.active_tab.is_some()
                                || self.diff.is_some()
                                || self.diff_error.is_some()
                            {
                                self.focus = Focus::Diff;
                            } else {
                                self.begin_commit(false);
                            }
                        }
                        Focus::Graph => self.focus = Focus::Diff,
                        Focus::Diff => {
                            if self.active_file_tab().is_some() || self.active_image_tab().is_some()
                            {
                                self.focus = Focus::Changes;
                            } else {
                                self.editing = true;
                            }
                        }
                    }
                }
            }
            KeyCode::Char('h') | KeyCode::Left => {
                if self.activity == Activity::Files && self.focus == Focus::Changes {
                    self.explorer.collapse_selected();
                } else {
                    self.focus = Focus::Changes;
                }
            }
            KeyCode::Char('l') | KeyCode::Right => {
                let directory_selected = self.activity == Activity::Files
                    && self.focus == Focus::Changes
                    && self
                        .explorer
                        .selected_entry()
                        .is_some_and(|entry| entry.is_dir);
                if directory_selected {
                    self.explorer.expand_selected();
                } else if self.active_tab.is_some()
                    || self.diff.is_some()
                    || self.diff_error.is_some()
                {
                    self.focus = Focus::Diff;
                }
            }
            KeyCode::Enter => {
                if self.activity == Activity::Search && self.focus == Focus::Changes {
                    self.activate_search_row();
                } else if self.activity == Activity::Files && self.focus == Focus::Changes {
                    self.open_explorer_entry();
                } else if self.active_file_tab().is_some() {
                    // Editing draws the caret only while the diff pane has
                    // focus, so move focus there too.
                    self.focus = Focus::Diff;
                    self.file_editing = true;
                } else if self.active_image_tab().is_some() {
                    // Image previews are read-only.
                } else if self.focus == Focus::Diff && self.diff_text_cursor.is_some() {
                    self.edit_diff_line();
                }
            }
            KeyCode::Char('j') | KeyCode::Down => self.move_cursor(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_cursor(-1),
            KeyCode::Char('g') | KeyCode::Home => self.jump(false),
            KeyCode::Char('G') | KeyCode::End => self.jump(true),
            KeyCode::PageDown => self.page(1),
            KeyCode::PageUp => self.page(-1),
            KeyCode::Char(' ') => self.on_space(),
            KeyCode::Char('d') => self.on_discard(),
            KeyCode::Char('D') => self.on_discard_all(),
            KeyCode::Char('s') => self.stage_all_changes(),
            KeyCode::Char('u') => self.unstage_all_changes(),
            KeyCode::Char('c') => self.begin_commit(false),
            KeyCode::Char('A') => self.begin_commit(true),
            KeyCode::Char('v') => self.toggle_diff_selection(),
            KeyCode::Char('t') => self.toggle_diff_view(),
            KeyCode::Char('w') => self.toggle_wrap(),
            KeyCode::Char('[') => self.adjust_diff_split(-5),
            KeyCode::Char(']') => self.adjust_diff_split(5),
            KeyCode::Esc => {
                if (self.activity == Activity::Files && self.focus == Focus::Diff)
                    || self.focus == Focus::Graph
                {
                    self.focus = Focus::Changes;
                } else {
                    self.diff_anchor = None;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn handle_terminal_key(&mut self, key: KeyEvent) -> Result<()> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        // Keys the host keeps even while the terminal has focus. Everything
        // else belongs to the child, including Ctrl+C, Ctrl+P, q and Esc.
        // Terminals without extended keyboard reporting send NUL for Ctrl+`,
        // which crossterm reports as Ctrl+Space.
        if (control && !alt && matches!(key.code, KeyCode::Char('`' | '~' | ' ')))
            || (key.code == KeyCode::Null && !alt)
            || (key.code == KeyCode::F(12) && !control && !alt)
        {
            self.toggle_terminal();
            return Ok(());
        }
        if key.code == KeyCode::F(1) && !control && !alt {
            self.open_palette(PaletteMode::Files);
            return Ok(());
        }
        if control && !shift && !alt && key.code == KeyCode::Char('q') {
            self.request_quit();
            return Ok(());
        }
        if control && shift && !alt {
            match key.code {
                KeyCode::Char('P' | 'p') => {
                    self.open_palette(PaletteMode::Files);
                    return Ok(());
                }
                KeyCode::Char('E' | 'e') => {
                    self.set_activity(Activity::Files);
                    return Ok(());
                }
                KeyCode::Char('F' | 'f') => {
                    self.set_activity(Activity::Search);
                    return Ok(());
                }
                KeyCode::Char('G' | 'g') => {
                    self.set_activity(Activity::Git);
                    return Ok(());
                }
                KeyCode::Char('Q' | 'q') => {
                    self.request_quit();
                    return Ok(());
                }
                _ => {}
            }
        }

        if self.terminal.is_none() {
            if key.code == KeyCode::Enter {
                self.ensure_terminal();
            }
            return Ok(());
        }
        if self
            .terminal
            .as_ref()
            .is_some_and(|session| session.exited().is_some())
        {
            if key.code == KeyCode::Enter {
                self.restart_terminal();
            }
            return Ok(());
        }

        let result = {
            let Some(session) = self.terminal.as_mut() else {
                return Ok(());
            };
            let bytes = terminal::encode_key(&key, session.screen().application_cursor());
            if bytes.is_empty() {
                return Ok(());
            }
            let result = session.write(&bytes);
            if result.is_ok() {
                session.follow();
            }
            result
        };
        if let Err(err) = result {
            self.set_error(format!("terminal write failed: {err}"));
        }
        Ok(())
    }

    pub fn on_paste(&mut self, text: String) {
        if self.activity != Activity::Terminal
            || self.confirm.is_some()
            || self.overlay.is_some()
            || self.palette.is_some()
        {
            return;
        }
        if self
            .terminal
            .as_ref()
            .is_some_and(|session| session.exited().is_some())
        {
            return;
        }
        let result = {
            let Some(session) = self.terminal.as_mut() else {
                return;
            };
            let bytes = terminal::encode_paste(&text, session.screen().bracketed_paste());
            let result = session.write(&bytes);
            if result.is_ok() {
                session.follow();
            }
            result
        };
        if let Err(err) = result {
            self.set_error(format!("terminal paste failed: {err}"));
        }
    }

    fn handle_edit_key(&mut self, key: KeyEvent) {
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let control = key.modifiers.contains(KeyModifiers::CONTROL);

        match key.code {
            KeyCode::Esc => self.editing = false,
            KeyCode::Tab => {
                self.editing = false;
                self.focus = Focus::Changes;
            }
            KeyCode::Enter if alt || shift => self.message.insert_newline(),
            KeyCode::Enter => self.commit(),
            KeyCode::Char('z' | 'Z') if control => {
                if shift {
                    self.message.redo();
                } else {
                    self.message.undo();
                }
            }
            KeyCode::Char('y' | 'Y') if control => {
                self.message.redo();
            }
            KeyCode::Char('v' | 'V') if control => {
                if let Some(text) = self.clipboard_text() {
                    self.message.insert_pasted(&text);
                }
            }
            KeyCode::Char('u') if control => self.message.clear(),
            KeyCode::Char(ch) if !control => self.message.insert(ch),
            KeyCode::Backspace => self.message.backspace(),
            KeyCode::Delete => self.message.delete(),
            KeyCode::Left => self.message.left(),
            KeyCode::Right => self.message.right(),
            KeyCode::Up => self.message.up(),
            KeyCode::Down => self.message.down(),
            KeyCode::Home => self.message.home(),
            KeyCode::End => self.message.end(),
            _ => {}
        }
    }

    fn handle_rename_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.rename = None;
            return;
        }
        if key.code == KeyCode::Enter {
            self.apply_rename();
            return;
        }
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        if control && matches!(key.code, KeyCode::Char('v' | 'V')) {
            if let Some(text) = self.clipboard_text()
                && let Some(prompt) = self.rename.as_mut()
            {
                prompt.input.insert_pasted(&text);
            }
            return;
        }
        let Some(prompt) = self.rename.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Char('z' | 'Z') if control => {
                if shift {
                    prompt.input.redo();
                } else {
                    prompt.input.undo();
                }
            }
            KeyCode::Char('y' | 'Y') if control => {
                prompt.input.redo();
            }
            KeyCode::Char('u') if control => prompt.input.clear(),
            KeyCode::Char(ch) if !control => prompt.input.insert(ch),
            KeyCode::Backspace => prompt.input.backspace(),
            KeyCode::Delete => prompt.input.delete(),
            KeyCode::Left => prompt.input.left(),
            KeyCode::Right => prompt.input.right(),
            KeyCode::Home => prompt.input.home(),
            KeyCode::End => prompt.input.end(),
            _ => {}
        }
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) {
        if let Some(Confirm::QuitUnsaved(_)) = &self.confirm {
            match key.code {
                KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Enter => {
                    if let Some(confirm) = self.confirm.take() {
                        self.run_confirm(confirm);
                    }
                }
                KeyCode::Char('d')
                | KeyCode::Char('D')
                | KeyCode::Char('n')
                | KeyCode::Char('N') => {
                    self.confirm = None;
                    self.should_quit = true;
                }
                KeyCode::Esc | KeyCode::Char('q') => self.confirm = None,
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                if let Some(confirm) = self.confirm.take() {
                    self.run_confirm(confirm);
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Char('q') => {
                self.confirm = None;
            }
            _ => {}
        }
    }

    fn run_confirm(&mut self, confirm: Confirm) {
        match confirm {
            Confirm::Discard(change) => match ops::discard(&self.repo, &change) {
                Ok(()) => {
                    self.refresh();
                    self.set_info(format!("Discarded {}", change.path));
                }
                Err(err) => self.set_error(format!("discard failed: {err}")),
            },
            Confirm::DiscardAll(changes) => {
                let mut errors = 0usize;
                for change in &changes {
                    if ops::discard(&self.repo, change).is_err() {
                        errors += 1;
                    }
                }
                self.refresh();
                if errors == 0 {
                    self.set_info(format!("Discarded {} changes", changes.len()));
                } else {
                    self.set_error(format!(
                        "Discard finished with {errors} error(s); press L for details"
                    ));
                }
            }
            Confirm::StageAllAndCommit => {
                if let Err(err) = ops::stage_all(&self.repo) {
                    self.set_error(format!("stage failed: {err}"));
                    return;
                }
                self.refresh();
                self.commit();
            }
            Confirm::QuitUnsaved(_) => {
                if self.save_dirty_files() {
                    self.should_quit = true;
                }
            }
            Confirm::Delete { path, .. } => match ops::delete_path(&self.repo, &path) {
                Ok(()) => {
                    self.close_tabs_under(&path);
                    self.refresh();
                    self.set_info(format!("Moved {path} to the Trash"));
                }
                Err(err) => self.set_error(format!("delete failed: {err}")),
            },
        }
    }

    fn on_space(&mut self) {
        if self.show_commit {
            return;
        }
        match self.focus {
            Focus::Changes => match self.activity {
                Activity::Files => self.open_explorer_entry(),
                Activity::Search => self.activate_search_row(),
                Activity::Git => self.toggle_stage(),
                Activity::Terminal => {}
            },
            Focus::Diff => self.apply_diff_action(),
            Focus::Graph => {}
        }
    }

    fn on_discard_all(&mut self) {
        if self.activity != Activity::Git {
            return;
        }
        if self.show_commit || self.focus == Focus::Graph {
            return;
        }
        if self.changes.is_empty() {
            self.set_info("No working tree changes to discard".to_string());
            return;
        }
        let changes: Vec<_> = self
            .changes
            .iter()
            .filter(|change| change.kind != status::Kind::Unmerged)
            .cloned()
            .collect();
        if changes.is_empty() {
            self.set_error("Resolve the conflicts before discarding them".to_string());
            return;
        }
        self.confirm = Some(Confirm::DiscardAll(changes));
    }

    fn on_discard(&mut self) {
        if self.activity != Activity::Git {
            return;
        }
        if self.show_commit || self.focus == Focus::Graph {
            return;
        }
        let Some((group, change)) = self.current().cloned() else {
            return;
        };
        if self.focus == Focus::Diff {
            if group == Group::Staged {
                self.set_info("File is staged — unstage it before discarding".to_string());
                return;
            }
            self.apply_diff_discard();
            return;
        }
        if group == Group::Staged {
            self.set_info("File is staged — press space to unstage it".to_string());
            return;
        }
        if change.kind == status::Kind::Unmerged {
            self.set_error("Resolve the conflict before discarding it".to_string());
            return;
        }
        self.confirm = Some(Confirm::Discard(change));
    }

    fn apply_change_action(&mut self, index: usize, action: ChangeAction) {
        let Some((group, change)) = self.items.get(index).cloned() else {
            return;
        };
        self.focus = Focus::Changes;
        self.editing = false;
        self.file_editing = false;

        match action {
            ChangeAction::Stage if group == Group::Changes => {
                self.set_change_staged(&change, true);
            }
            ChangeAction::Unstage if group == Group::Staged => {
                self.set_change_staged(&change, false);
            }
            ChangeAction::Discard if group == Group::Changes => {
                if change.kind == status::Kind::Unmerged {
                    self.set_error("Resolve the conflict before discarding it".to_string());
                    return;
                }
                self.confirm = Some(Confirm::Discard(change));
            }
            _ => {}
        }
    }

    fn toggle_stage(&mut self) {
        let Some((group, change)) = self.current().cloned() else {
            return;
        };
        self.set_change_staged(&change, group == Group::Changes);
    }

    fn set_change_staged(&mut self, change: &Change, stage: bool) {
        if change.kind == status::Kind::Unmerged {
            self.set_error("Resolve the conflict before staging it".to_string());
            return;
        }
        let result = if stage {
            ops::stage(&self.repo, &change.path)
        } else {
            ops::unstage(&self.repo, change)
        };
        match result {
            Ok(()) => {
                let verb = if stage { "Staged" } else { "Unstaged" };
                self.refresh();
                self.set_info(format!("{verb} {}", change.path));
            }
            Err(err) => self.set_error(format!("{err}")),
        }
    }

    fn stage_all_changes(&mut self) {
        if self.activity != Activity::Git {
            return;
        }
        if self.changes.is_empty() {
            self.set_info("No working tree changes to stage".to_string());
            return;
        }
        match ops::stage_all(&self.repo) {
            Ok(()) => {
                self.refresh();
                self.set_info("Staged all changes".to_string());
            }
            Err(err) => self.set_error(format!("stage failed: {err}")),
        }
    }

    fn unstage_all_changes(&mut self) {
        if self.activity != Activity::Git {
            return;
        }
        if self.staged.is_empty() {
            self.set_info("Nothing is staged".to_string());
            return;
        }
        match ops::unstage_all(&self.repo) {
            Ok(()) => {
                self.refresh();
                self.set_info("Unstaged all changes".to_string());
            }
            Err(err) => self.set_error(format!("unstage failed: {err}")),
        }
    }

    fn toggle_diff_view(&mut self) {
        self.config.diff_mode = if self.side_by_side {
            crate::config::DiffMode::Inline
        } else {
            crate::config::DiffMode::SideBySide
        };
        self.diff_offset = 0;
        self.diff_anchor = None;
        self.clear_diff_text_cursor();
        self.focus = Focus::Diff;
        self.persist_config();
    }

    fn toggle_wrap(&mut self) {
        self.config.wrap = !self.config.wrap;
        self.diff_offset = 0;
        self.persist_config();
        self.set_info(
            if self.config.wrap {
                "Line wrapping on"
            } else {
                "Line wrapping off"
            }
            .to_string(),
        );
    }

    fn adjust_diff_split(&mut self, delta: i16) {
        let next = (self.config.side_by_side_split as i16 + delta)
            .clamp(MIN_SPLIT as i16, MAX_SPLIT as i16) as u16;
        if next != self.config.side_by_side_split {
            self.config.side_by_side_split = next;
            self.persist_config();
        }
    }

    /// Convert a horizontal terminal column into a left-pane percentage for the
    /// side-by-side diff.
    fn resize_diff_split(&mut self, column: u16) {
        let available = self.diff_width.saturating_sub(1);
        if available == 0 {
            return;
        }
        let left = (column as usize)
            .saturating_sub(self.hits.diff.x as usize)
            .clamp(1, available);
        let percent = ((left * 100 + available / 2) / available)
            .clamp(usize::from(MIN_SPLIT), usize::from(MAX_SPLIT)) as u16;
        self.config.side_by_side_split = percent;
    }

    fn toggle_diff_selection(&mut self) {
        if self.focus != Focus::Diff
            || self.show_commit
            || self.active_file_tab().is_some()
            || self.active_image_tab().is_some()
        {
            return;
        }
        if self.diff_anchor.is_some() {
            self.diff_anchor = None;
        } else if !self.diff_rows.is_empty() {
            self.diff_anchor = Some(self.diff_cursor);
            self.set_info("Select lines with j/k, then space to apply".to_string());
        }
    }

    fn apply_diff_action(&mut self) {
        if self.active_file_tab().is_some() || self.active_image_tab().is_some() {
            return;
        }
        let Some((group, change)) = self.current().cloned() else {
            return;
        };
        if change.kind == status::Kind::Unmerged {
            self.set_error("Resolve the conflict before staging it".to_string());
            return;
        }
        let direction = if group == Group::Staged {
            Direction::Unstage
        } else {
            Direction::Stage
        };
        self.apply_selection(&change, direction);
    }

    fn apply_diff_discard(&mut self) {
        if self.active_file_tab().is_some() || self.active_image_tab().is_some() {
            return;
        }
        let Some((group, change)) = self.current().cloned() else {
            return;
        };
        if group == Group::Staged {
            self.set_info("File is staged — unstage it before discarding".to_string());
            return;
        }
        if change.kind == status::Kind::Untracked {
            self.confirm = Some(Confirm::Discard(change));
            return;
        }
        // A binary or mode-only change has no hunk to select, so the fallback
        // discards the whole file at once; ask first, like the list does.
        if self.diff_selection().is_none() {
            self.confirm = Some(Confirm::Discard(change));
            return;
        }
        self.apply_selection(&change, Direction::Discard);
    }

    fn apply_selection(&mut self, change: &Change, direction: Direction) {
        // Untracked files have no index entry to patch, so hunk-level actions
        // fall back to whole-file staging.
        if change.kind == status::Kind::Untracked {
            let result = match direction {
                Direction::Stage => ops::stage(&self.repo, &change.path),
                _ => ops::unstage(&self.repo, change),
            };
            match result {
                Ok(()) => {
                    self.refresh();
                    self.set_info(format!("Updated {}", change.path));
                }
                Err(err) => self.set_error(format!("{err}")),
            }
            return;
        }

        let Some(diff) = self.diff.as_ref() else {
            self.set_error("No diff to apply".to_string());
            return;
        };
        let Some(selection) = self.diff_selection() else {
            // Binary files and mode-only changes have no hunks; operate on
            // the whole file instead.
            let result = match direction {
                Direction::Stage => ops::stage(&self.repo, &change.path),
                Direction::Unstage => ops::unstage(&self.repo, change),
                Direction::Discard => ops::discard(&self.repo, change),
            };
            match result {
                Ok(()) => {
                    self.refresh();
                    self.set_info(format!("Updated {}", change.path));
                }
                Err(err) => self.set_error(format!("{err}")),
            }
            return;
        };

        let Some(patch) = patch::build(diff, &selection, direction) else {
            self.set_info("Nothing to apply".to_string());
            return;
        };
        let what = if self.diff_anchor.is_some() {
            "selected lines"
        } else {
            "hunk"
        };
        match ops::apply_patch(&self.repo, &patch, direction.cached()) {
            Ok(()) => {
                self.refresh();
                let verb = match direction {
                    Direction::Stage => "Staged",
                    Direction::Unstage => "Unstaged",
                    Direction::Discard => "Discarded",
                };
                self.set_info(format!("{verb} {what} in {}", change.path));
            }
            Err(err) => self.set_error(format!(
                "patch failed: {} — the file may have changed (press r to refresh)",
                first_line(&err.to_string())
            )),
        }
    }

    fn diff_selection(&self) -> Option<Vec<HunkSelection>> {
        if self.diff_rows.is_empty() {
            return None;
        }

        if self.diff_anchor.is_none() {
            let hunk = match self.diff_rows.get(self.diff_cursor)? {
                DiffRow::Hunk(hunk) => *hunk,
                DiffRow::Line { hunk, .. } => *hunk,
                DiffRow::Mode => return None,
            };
            return Some(vec![HunkSelection { hunk, lines: None }]);
        }

        let anchor = self.diff_anchor?;
        let (start, end) = (anchor.min(self.diff_cursor), anchor.max(self.diff_cursor));
        let mut whole = BTreeSet::new();
        let mut lines: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for row in &self.diff_rows[start..=end.min(self.diff_rows.len() - 1)] {
            match *row {
                DiffRow::Hunk(hunk) => {
                    whole.insert(hunk);
                }
                DiffRow::Line { hunk, line } => lines.entry(hunk).or_default().push(line),
                DiffRow::Mode => {}
            }
        }

        let mut selection = Vec::new();
        for hunk in whole {
            selection.push(HunkSelection { hunk, lines: None });
        }
        for (hunk, lines) in lines {
            if !selection.iter().any(|selected| selected.hunk == hunk) {
                selection.push(HunkSelection {
                    hunk,
                    lines: Some(lines),
                });
            }
        }
        selection.sort_by_key(|selected| selected.hunk);
        if selection.is_empty() {
            return None;
        }
        Some(selection)
    }

    fn begin_commit(&mut self, amend: bool) {
        if self.activity != Activity::Git {
            return;
        }
        self.changes_visible = true;
        self.changes_open = true;
        if amend {
            if !ops::has_head(&self.repo) {
                self.set_error("There is no commit to amend yet".to_string());
                return;
            }
            match ops::last_commit_message(&self.repo) {
                Ok(message) => {
                    if self.message.is_empty() || !self.editing {
                        self.message.set(&message);
                    }
                }
                Err(err) => {
                    self.set_error(format!("failed to read HEAD message: {err}"));
                    return;
                }
            }
        }
        self.amend = amend;
        self.editing = true;
    }

    fn commit(&mut self) {
        let message = self.message.text();
        if message.trim().is_empty() {
            self.set_error("Commit message is empty".to_string());
            return;
        }
        if self.staged.is_empty() && !self.amend {
            if self.changes.is_empty() {
                self.set_error("Nothing to commit — the working tree is clean".to_string());
            } else {
                self.confirm = Some(Confirm::StageAllAndCommit);
            }
            return;
        }

        match ops::commit(&self.repo, &message, self.amend) {
            Ok(oid) => {
                self.message.clear();
                self.editing = false;
                self.amend = false;
                self.cursor = 0;
                self.list_offset = 0;
                self.close_commit_tabs();
                self.show_commit = false;
                self.commit_detail = None;
                self.refresh();
                self.set_info(format!("Committed {oid}"));
            }
            Err(err) => {
                self.set_error(format!(
                    "commit failed: {} (L for the full log)",
                    first_line(&err.to_string())
                ));
            }
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        match self.focus {
            Focus::Diff => {
                if self.show_commit {
                    let max = self.max_commit_offset();
                    self.diff_offset =
                        (self.diff_offset as isize + delta).clamp(0, max as isize) as usize;
                    return;
                }
                if self.scroll_active_file(delta) {
                    return;
                }
                if self.diff_rows.is_empty() {
                    return;
                }
                let max = self.diff_rows.len() - 1;
                self.diff_cursor =
                    (self.diff_cursor as isize + delta).clamp(0, max as isize) as usize;
                self.clear_diff_text_cursor();
            }
            Focus::Graph => self.move_graph(delta),
            Focus::Changes => {
                match self.activity {
                    Activity::Files => {
                        self.explorer.move_selection(delta);
                        return;
                    }
                    Activity::Search => {
                        if self.search.field.is_none() {
                            self.search.move_selection(delta);
                        }
                        return;
                    }
                    Activity::Git => {}
                    Activity::Terminal => return,
                }
                if self.items.is_empty() {
                    return;
                }
                let max = self.items.len() - 1;
                let next = (self.cursor as isize + delta).clamp(0, max as isize) as usize;
                if next != self.cursor {
                    self.cursor = next;
                    self.show_commit = false;
                    self.commit_detail = None;
                    self.diff_context = self.config.context_lines;
                    self.preview_current_change();
                }
                self.ensure_cursor_visible();
            }
        }
    }

    fn jump(&mut self, last: bool) {
        match self.focus {
            Focus::Graph => {
                if let Some(index) = if last {
                    self.graph.last_commit()
                } else {
                    self.graph.first_commit()
                } {
                    self.select_commit(index);
                }
            }
            Focus::Diff => {
                if self.show_commit {
                    self.diff_offset = if last { self.max_commit_offset() } else { 0 };
                    return;
                }
                if let Some(index) = self.active_tab
                    && let Some(file) = self.tabs[index].file.as_mut()
                {
                    file.offset = if last { usize::MAX } else { 0 };
                    return;
                }
                if !self.diff_rows.is_empty() {
                    self.diff_cursor = if last { self.diff_rows.len() - 1 } else { 0 };
                    self.clear_diff_text_cursor();
                }
            }
            Focus::Changes => {
                match self.activity {
                    Activity::Files => {
                        if last {
                            self.explorer.select_last();
                        } else {
                            self.explorer.select_first();
                        }
                        return;
                    }
                    Activity::Search => {
                        if self.search.field.is_none() {
                            if last {
                                self.search.select_last();
                            } else {
                                self.search.select_first();
                            }
                        }
                        return;
                    }
                    Activity::Git => {}
                    Activity::Terminal => return,
                }
                if self.items.is_empty() {
                    return;
                }
                let next = if last { self.items.len() - 1 } else { 0 };
                if next != self.cursor {
                    self.cursor = next;
                    self.show_commit = false;
                    self.commit_detail = None;
                    self.diff_context = self.config.context_lines;
                    self.preview_current_change();
                }
                self.ensure_cursor_visible();
            }
        }
    }

    fn page(&mut self, direction: isize) {
        match self.focus {
            Focus::Graph => {
                let step = self.graph_view_height.max(1) as isize;
                self.move_graph(direction * step);
            }
            Focus::Diff => {
                if self.show_commit {
                    let step = (self.diff_view_height.max(1) as isize - 1).max(1);
                    self.move_cursor(direction * step);
                    return;
                }
                let step = (self.diff_view_height.max(1) as isize - 1).max(1);
                self.move_cursor(direction * step);
            }
            Focus::Changes => match self.activity {
                Activity::Files => self.explorer.move_selection(direction * 10),
                Activity::Search => {
                    let step = self.search.view_height.max(1) as isize - 1;
                    self.move_cursor(direction * step.max(1));
                }
                Activity::Git => self.move_cursor(direction * 10),
                Activity::Terminal => {}
            },
        }
    }

    fn max_commit_offset(&self) -> usize {
        self.commit_lines.saturating_sub(self.diff_view_height)
    }

    fn move_graph(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        let mut index = self.graph_cursor;
        let mut moved = false;
        for _ in 0..delta.unsigned_abs() {
            match self.graph.step(index, delta.signum()) {
                Some(next) => {
                    index = next;
                    moved = true;
                }
                None => break,
            }
        }
        if moved {
            self.select_commit(index);
        }
    }

    fn select_commit(&mut self, index: usize) {
        let Some(hash) = self.graph.line(index).and_then(|line| line.hash.clone()) else {
            return;
        };
        self.graph_cursor = index;
        self.focus = Focus::Graph;
        self.editing = false;
        self.diff_anchor = None;
        self.diff_offset = 0;
        self.open_commit_tab(&hash, true);
    }

    fn ensure_cursor_visible(&mut self) {
        if self.list_view_height == 0 {
            return;
        }
        let height = self.list_view_height;
        if let Some((group, change)) = self.current() {
            let mut line = 0;
            for group_of_list in [Group::Staged, Group::Changes] {
                let list = self.list(group_of_list);
                if list.is_empty() {
                    continue;
                }
                line += 1; // section header
                for candidate in list {
                    if group_of_list == *group && candidate.path == change.path {
                        if line < self.list_offset {
                            self.list_offset = line;
                        } else if line >= self.list_offset + height {
                            self.list_offset = line + 1 - height;
                        }
                        return;
                    }
                    line += 1;
                }
            }
        }
    }

    pub fn diff_selection_range(&self) -> Option<(usize, usize)> {
        self.diff_anchor
            .map(|anchor| (anchor.min(self.diff_cursor), anchor.max(self.diff_cursor)))
    }

    pub fn on_mouse(&mut self, mouse: MouseEvent) {
        if self.rename.is_some() || self.confirm.is_some() || self.overlay.is_some() {
            return;
        }
        // The palette is keyboard driven; a click must not reach the rows it
        // covers.
        if self.palette.is_some() {
            return;
        }
        let position = Position::new(mouse.column, mouse.row);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // Clicking anywhere leaves the find bar; the click then does
                // its normal job, including placing the caret in the file.
                self.file_find.open = false;
                if self.hits.sidebar_divider.contains(position) {
                    self.resizing_sidebar = true;
                    self.resizing_diff = false;
                    self.sidebar_width = Some(
                        self.hits
                            .sidebar_divider
                            .x
                            .saturating_sub(self.activity_bar_width()),
                    );
                    return;
                }
                if self.hits.diff_divider.contains(position) {
                    self.resizing_sidebar = false;
                    self.resizing_diff = true;
                    self.hover_diff_divider = true;
                    return;
                }
                self.resizing_sidebar = false;
                self.resizing_diff = false;
                self.selecting_file = false;
                self.file_drag = None;
                self.selecting_diff_text = false;
                self.diff_drag = None;
                self.on_click(mouse.column, mouse.row);
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.resizing_diff {
                    self.resize_diff_split(mouse.column);
                    self.hover_diff_divider = true;
                } else if self.resizing_sidebar {
                    let bar_width = self.activity_bar_width();
                    let available = self
                        .terminal_width
                        .saturating_sub(bar_width)
                        .saturating_sub(1);
                    let max = available.saturating_sub(30).clamp(24, 60);
                    let width = mouse.column.saturating_sub(bar_width).clamp(24, max);
                    self.sidebar_width = Some(width);
                    self.hover_divider = true;
                } else if self.selecting_file {
                    self.file_drag = Some(position);
                    self.extend_file_selection(position);
                } else if self.selecting_diff_text {
                    self.diff_drag = Some(position);
                    self.extend_diff_selection(position);
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                if self.resizing_sidebar {
                    self.resizing_sidebar = false;
                    self.persist_config();
                }
                if self.resizing_diff {
                    self.resizing_diff = false;
                    self.persist_config();
                }
                if self.selecting_file {
                    self.selecting_file = false;
                    self.file_drag = None;
                    self.settle_file_selection();
                }
                self.selecting_diff_text = false;
                self.diff_drag = None;
            }
            MouseEventKind::Moved => self.update_hover(mouse.column, mouse.row),
            MouseEventKind::ScrollUp => self.on_scroll(mouse.column, mouse.row, -3),
            MouseEventKind::ScrollDown => self.on_scroll(mouse.column, mouse.row, 3),
            _ => {}
        }
    }

    fn run_commit_option(&mut self, index: usize) {
        self.commit_options_open = false;
        match index {
            0 => self.commit(),
            1 => self.commit_amend(),
            _ => {}
        }
    }

    fn commit_amend(&mut self) {
        if !ops::has_head(&self.repo) {
            self.set_error("There is no commit to amend yet".to_string());
            return;
        }
        if self.message.text().trim().is_empty() {
            match ops::last_commit_message(&self.repo) {
                Ok(message) => self.message.set(&message),
                Err(err) => {
                    self.set_error(format!("failed to read HEAD message: {err}"));
                    return;
                }
            }
        }
        self.amend = true;
        self.commit();
    }

    fn persist_config(&mut self) {
        self.config.sidebar_width = self.sidebar_width;
        self.config.show_repositories = self.repos_visible;
        self.config.show_changes = self.changes_visible;
        self.config.show_graph = self.graph_visible;
        if let Err(err) = self.config.save() {
            self.set_error(format!("failed to save config: {err:#}"));
        }
    }

    // ---- command palette -------------------------------------------------

    /// Open the palette above everything else. The file list is walked on each
    /// open, which keeps it in step with files created or deleted since the
    /// last time (`git ls-files` is quick) without an index to invalidate.
    fn open_palette(&mut self, mode: PaletteMode) {
        if mode == PaletteMode::Lines && self.active_file_tab().is_none() {
            self.set_info("Open a file before jumping to a line".to_string());
            return;
        }
        self.overlay = None;
        self.menu_open = false;
        self.activity_menu_open = false;
        self.confirm = None;
        self.commit_options_open = false;
        self.palette = Some(match mode {
            PaletteMode::Files => Palette::files(search::list_files(&self.repo)),
            PaletteMode::Commands => {
                let available: Vec<CommandId> = crate::command::COMMANDS
                    .iter()
                    .map(|command| command.id)
                    .filter(|id| self.command_available(*id))
                    .collect();
                Palette::commands(&available, &self.recent_commands)
            }
            PaletteMode::Themes => Palette::themes(self.config.theme),
            PaletteMode::Lines => Palette::lines(),
        });
    }

    fn handle_palette_key(&mut self, key: KeyEvent) -> Result<()> {
        let Some(mut palette) = self.palette.take() else {
            return Ok(());
        };
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);

        match key.code {
            // Closing the palette must never quit the application, and an
            // unconfirmed theme preview goes back to the saved palette.
            KeyCode::Esc => {
                self.palette = Some(palette);
                self.close_palette();
                return Ok(());
            }
            KeyCode::Char('c') if control => {
                self.palette = Some(palette);
                self.close_palette();
                return Ok(());
            }
            KeyCode::Enter => {
                self.palette = Some(palette);
                return self.accept_palette();
            }
            KeyCode::Up => palette.move_by(-1),
            KeyCode::Down => palette.move_by(1),
            KeyCode::PageUp => palette.page(-1),
            KeyCode::PageDown => palette.page(1),
            KeyCode::Left => palette.query.left(),
            KeyCode::Right => palette.query.right(),
            KeyCode::Home => palette.query.home(),
            KeyCode::End => palette.query.end(),
            KeyCode::Backspace => {
                // Deleting the `>` returns to the file picker, like VS Code.
                if palette.query.is_empty() && palette.mode == PaletteMode::Commands {
                    self.open_palette(PaletteMode::Files);
                    return Ok(());
                }
                palette.query.backspace();
                palette.refilter();
            }
            KeyCode::Delete => {
                palette.query.delete();
                palette.refilter();
            }
            KeyCode::Char('z' | 'Z') if control => {
                if shift {
                    palette.query.redo();
                } else {
                    palette.query.undo();
                }
                palette.refilter();
            }
            KeyCode::Char('y' | 'Y') if control => {
                palette.query.redo();
                palette.refilter();
            }
            KeyCode::Char('v' | 'V') if control => {
                if let Some(text) = self.clipboard_text() {
                    palette.query.insert_pasted(&text);
                    palette.refilter();
                }
            }
            KeyCode::Char('>')
                if palette.mode == PaletteMode::Files && palette.query.is_empty() =>
            {
                self.open_palette(PaletteMode::Commands);
                return Ok(());
            }
            KeyCode::Char('/')
                if palette.mode == PaletteMode::Files && palette.query.is_empty() =>
            {
                // `/theme` and friends work from the file list too; the slash
                // itself belongs to the alias.
                self.open_palette(PaletteMode::Commands);
                if let Some(commands) = self.palette.as_mut() {
                    commands.query.insert('/');
                    commands.refilter();
                }
                return Ok(());
            }
            KeyCode::Char(c)
                if !control
                    && !key.modifiers.contains(KeyModifiers::ALT)
                    && (palette.mode != PaletteMode::Lines || c.is_ascii_digit()) =>
            {
                palette.query.insert(c);
                palette.refilter();
            }
            _ => {}
        }

        self.palette = Some(palette);
        self.preview_selected_theme();
        Ok(())
    }

    /// Close the palette, undoing a theme the picker was previewing.
    fn close_palette(&mut self) {
        if self
            .palette
            .as_ref()
            .is_some_and(|palette| palette.mode == PaletteMode::Themes)
        {
            self.theme = Theme::for_name(self.config.theme.name());
        }
        self.palette = None;
    }

    /// Show the theme under the cursor without saving it. The configuration
    /// keeps the old name until `Enter`, so a preview never leaks into the
    /// file.
    fn preview_selected_theme(&mut self) {
        let Some(Entry::Theme { kind, .. }) = self
            .palette
            .as_ref()
            .filter(|palette| palette.mode == PaletteMode::Themes)
            .and_then(|palette| palette.selected_entry())
            .cloned()
        else {
            return;
        };
        self.theme = Theme::for_name(kind.name());
    }

    fn accept_palette(&mut self) -> Result<()> {
        let Some(palette) = self.palette.as_ref() else {
            return Ok(());
        };
        let mode = palette.mode;

        if mode == PaletteMode::Lines {
            let query = palette.query.text();
            self.palette = None;
            match query.trim().parse::<usize>() {
                Ok(number) if number > 0 => self.jump_to_line(number),
                _ => self.set_error("Enter a line number".to_string()),
            }
            return Ok(());
        }

        let Some(entry) = palette.selected_entry().cloned() else {
            return Ok(());
        };
        match entry {
            Entry::OpenCommands => {
                self.open_palette(PaletteMode::Commands);
            }
            Entry::Command(command) => {
                if !self.command_available(command.id) {
                    self.palette = None;
                    return Ok(());
                }
                self.recent_commands.retain(|id| *id != command.id);
                self.recent_commands.insert(0, command.id);
                self.recent_commands.truncate(8);
                self.palette = None;
                self.run_command(command.id)?;
            }
            Entry::File(path) => {
                self.palette = None;
                self.open_file_tab(&path);
                if self.active_file_tab().is_some() {
                    self.focus = Focus::Diff;
                }
            }
            Entry::Theme { kind, .. } => {
                self.palette = None;
                self.apply_theme(kind);
            }
        }
        Ok(())
    }

    /// Whether the palette should offer `id` in the current state.
    fn command_available(&self, id: CommandId) -> bool {
        let repository = self.repo.is_repository();
        let editor = self.active_file_tab().is_some();
        let git = self.activity == Activity::Git;
        let diff = self.diff.is_some();
        match id {
            CommandId::Save | CommandId::SaveAll | CommandId::FindInFile | CommandId::GoToLine => {
                editor
            }
            CommandId::CloseTab => !self.tabs.is_empty(),
            CommandId::NextTab | CommandId::PreviousTab => self.tabs.len() > 1,
            CommandId::ToggleWrap | CommandId::ToggleDiffLayout => git || diff,
            CommandId::ToggleRepositories | CommandId::ToggleChanges | CommandId::ToggleGraph => {
                git
            }
            CommandId::StageAll | CommandId::UnstageAll | CommandId::Commit | CommandId::Amend => {
                repository
            }
            CommandId::DiscardFile => repository && self.current().is_some(),
            CommandId::DiscardAll => repository && !self.changes.is_empty(),
            CommandId::Fetch | CommandId::Pull | CommandId::Push | CommandId::CommandLog => {
                repository
            }
            _ => true,
        }
    }

    fn run_command(&mut self, id: CommandId) -> Result<()> {
        match id {
            CommandId::Help => self.overlay = Some(Overlay::Help),
            CommandId::Theme => self.open_palette(PaletteMode::Themes),
            CommandId::Settings => self.open_settings(),
            CommandId::ReloadSettings => self.reload_config(),
            CommandId::ToggleIcons => self.toggle_icons(),
            CommandId::GoToFile => self.open_palette(PaletteMode::Files),
            CommandId::GoToLine => self.open_palette(PaletteMode::Lines),
            CommandId::Save => self.save_active_file(),
            CommandId::SaveAll => {
                self.save_dirty_files();
            }
            CommandId::CloseTab => {
                if let Some(index) = self.active_tab {
                    self.close_tab(index);
                }
            }
            CommandId::NextTab => self.cycle_tab(1),
            CommandId::PreviousTab => self.cycle_tab(-1),
            CommandId::FindInFile => {
                if self.active_file_tab().is_some() {
                    self.set_activity(Activity::Files);
                    self.focus = Focus::Diff;
                    self.open_file_find();
                }
            }
            CommandId::ReplaceInFiles => {
                self.set_activity(Activity::Search);
                if !self.search.show_replace {
                    self.toggle_search_replace();
                }
            }
            CommandId::Explorer => self.set_activity(Activity::Files),
            CommandId::Search => self.set_activity(Activity::Search),
            CommandId::SourceControl => self.set_activity(Activity::Git),
            CommandId::Terminal => self.toggle_terminal(),
            CommandId::ToggleWrap => self.toggle_wrap(),
            CommandId::ToggleDiffLayout => self.toggle_diff_view(),
            CommandId::ToggleRepositories => self.toggle_section(0),
            CommandId::ToggleChanges => self.toggle_section(1),
            CommandId::ToggleGraph => self.toggle_section(2),
            CommandId::ToggleExplorerIcon => self.toggle_activity_icon(0),
            CommandId::ToggleSourceControlIcon => self.toggle_activity_icon(1),
            CommandId::ToggleSearchIcon => self.toggle_activity_icon(2),
            CommandId::ToggleTerminalIcon => self.toggle_activity_icon(3),
            CommandId::StageAll => self.stage_all_changes(),
            CommandId::UnstageAll => self.unstage_all_changes(),
            CommandId::DiscardFile => self.on_discard(),
            CommandId::DiscardAll => self.on_discard_all(),
            CommandId::Commit => {
                self.set_activity(Activity::Git);
                self.begin_commit(false);
            }
            CommandId::Amend => {
                self.set_activity(Activity::Git);
                self.begin_commit(true);
            }
            CommandId::Fetch => self.start_sync(SyncKind::Fetch),
            CommandId::Pull => self.start_sync(SyncKind::Pull),
            CommandId::Push => self.start_sync(SyncKind::Push),
            CommandId::Refresh => self.refresh(),
            CommandId::CommandLog => self.overlay = Some(Overlay::Log),
            CommandId::Quit => self.request_quit(),
        }
        Ok(())
    }

    fn cycle_tab(&mut self, delta: isize) {
        if self.tabs.is_empty() {
            return;
        }
        let len = self.tabs.len() as isize;
        let current = self.active_tab.unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(len) as usize;
        self.activate_tab(next);
    }

    /// Put the active file's caret on `number` and scroll it into view.
    fn jump_to_line(&mut self, number: usize) {
        let Some(index) = self.active_tab else {
            return;
        };
        let width = if self.hits.file_text.width == 0 {
            80
        } else {
            self.hits.file_text.width as usize
        };
        let Some(file) = self.tabs.get_mut(index).and_then(|tab| tab.file.as_mut()) else {
            return;
        };
        let line = number.min(file.input.line_count().max(1));
        file.input.goto_line(line - 1);
        file.selection = None;
        file.scroll_hold = false;
        let caret = file.input.cursor();
        let (lines, _) = file.input.layout_with_source(width);
        let visual = lines
            .iter()
            .rposition(|line| line.index <= caret)
            .unwrap_or(0);
        file.offset = visual.saturating_sub(2);
    }

    /// Open the user configuration in the editor, creating it with the current
    /// defaults when it does not exist yet. The path is outside the repository,
    /// which `open_text_tab` handles because it joins absolute paths as-is.
    fn open_settings(&mut self) {
        let Some(path) = Config::path() else {
            self.set_error("could not determine the config path".to_string());
            return;
        };
        if !path.exists()
            && let Err(err) = self.config.save()
        {
            self.set_error(format!("failed to write {}: {err:#}", path.display()));
            return;
        }
        let path = path.to_string_lossy().into_owned();
        self.focus = Focus::Diff;
        self.open_file_tab(&path);
    }

    fn apply_theme(&mut self, kind: ThemeKind) {
        self.config.theme = kind;
        self.theme = Theme::for_kind(kind);
        if let Err(err) = self.config.save() {
            self.set_error(format!("failed to save config: {err:#}"));
        }
    }

    fn toggle_icons(&mut self) {
        self.config.icons = match self.config.icons {
            IconStyle::Nerd => IconStyle::Unicode,
            IconStyle::Unicode => IconStyle::Nerd,
        };
        let label = match self.config.icons {
            IconStyle::Nerd => "nerd",
            IconStyle::Unicode => "unicode",
        };
        if let Err(err) = self.config.save() {
            self.set_error(format!("failed to save config: {err:#}"));
        } else {
            self.set_info(format!("Icons: {label}"));
        }
    }

    fn reload_config(&mut self) {
        self.config = Config::load();
        self.theme = Theme::for_kind(self.config.theme);
        self.repos_visible = self.config.show_repositories;
        self.changes_visible = self.config.show_changes;
        self.graph_visible = self.config.show_graph;
        self.sidebar_width = self.config.sidebar_width;
        self.diff_context = self.config.context_lines;
        self.set_info("Settings reloaded".to_string());
    }

    fn toggle_section(&mut self, index: usize) {
        self.menu_open = false;
        match index {
            0 => self.repos_visible = !self.repos_visible,
            1 => {
                self.changes_visible = !self.changes_visible;
                if self.changes_visible {
                    self.changes_open = true;
                } else {
                    self.editing = false;
                    if self.focus == Focus::Changes {
                        self.focus = if self.graph_visible
                            && self.graph_open
                            && self.graph.commit_count() > 0
                        {
                            Focus::Graph
                        } else {
                            Focus::Diff
                        };
                    }
                }
            }
            2 => {
                self.graph_visible = !self.graph_visible;
                if self.graph_visible {
                    self.graph_open = true;
                } else if self.focus == Focus::Graph {
                    self.focus = Focus::Changes;
                }
            }
            _ => {}
        }
        self.persist_config();
    }

    fn update_hover(&mut self, column: u16, row: u16) {
        let position = Position::new(column, row);
        self.hover_item = self
            .hits
            .rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_activity = if self.hits.activity_files.contains(position) {
            Some(Activity::Files)
        } else if self.hits.activity_search.contains(position) {
            Some(Activity::Search)
        } else if self.hits.activity_git.contains(position) {
            Some(Activity::Git)
        } else if self.hits.activity_terminal.contains(position) {
            Some(Activity::Terminal)
        } else {
            None
        };
        self.hover_activity_menu_button = self.hits.activity_menu_button.contains(position);
        self.hover_activity_menu = self
            .hits
            .activity_menu_items
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_section_header = if self.hits.repositories_header.contains(position) {
            Some(SectionHeader::Repositories)
        } else if self.hits.changes_header.contains(position) {
            Some(SectionHeader::Changes)
        } else if self.hits.graph_header.contains(position) {
            Some(SectionHeader::Graph)
        } else {
            None
        };
        self.hover_search_row = self
            .hits
            .search_rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_search_button = if self.hits.search_menu_button.contains(position) {
            Some(SearchButton::Menu)
        } else if self.hits.search_replace_all.contains(position) {
            Some(SearchButton::ReplaceAll)
        } else {
            None
        };
        self.hover_search_menu = self
            .hits
            .search_menu_items
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_explorer = self
            .hits
            .explorer_rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_tab = self
            .hits
            .tabs
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_tab_close = self
            .hits
            .tab_closes
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_change_action = self
            .hits
            .changes_actions
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .map(|(_, index, action)| (*index, *action));
        self.hover_line_action = self
            .hits
            .line_actions
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_gap = self
            .hits
            .diff_gaps
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .map(|(_, _, line)| *line);
        self.hover_divider = self.hits.sidebar_divider.contains(position);
        self.hover_diff_divider = self.hits.diff_divider.contains(position);
        self.hover_graph = self
            .hits
            .graph_rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_menu = self
            .hits
            .menu_items
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_explorer_action = self
            .hits
            .explorer_actions
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .map(|(_, index, action)| (*index, *action));
        self.hover_commit_input = self.hits.commit_input.contains(position);
        self.hover_command_bar = self.hits.command_bar.contains(position);
        self.hover_commit = if self.hits.commit_button.contains(position) {
            Some(CommitAction::Commit)
        } else if self.hits.commit_chevron.contains(position) {
            Some(CommitAction::Options)
        } else {
            None
        };
        self.hover_commit_option = self
            .hits
            .commit_options
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        self.hover_title = if self.hits.title_refresh.contains(position) {
            Some(TitleAction::Refresh)
        } else if self.hits.title_help.contains(position) {
            Some(TitleAction::Help)
        } else if self.hits.menu_button.contains(position) {
            Some(TitleAction::Menu)
        } else {
            None
        };
    }

    /// Apply the stage/unstage action for a single changed line.
    fn apply_line_action(&mut self, diff_row: usize) {
        let Some((group, change)) = self.current().cloned() else {
            return;
        };
        if matches!(
            change.kind,
            status::Kind::Unmerged | status::Kind::Untracked
        ) {
            return;
        }
        let Some(DiffRow::Line { hunk, line }) = self.diff_rows.get(diff_row).copied() else {
            return;
        };

        let direction = if group == Group::Staged {
            Direction::Unstage
        } else {
            Direction::Stage
        };

        let (patch, line_number) = {
            let Some(diff) = self.diff.as_ref() else {
                return;
            };
            let selection = vec![HunkSelection {
                hunk,
                lines: Some(vec![line]),
            }];
            let Some(patch) = patch::build(diff, &selection, direction) else {
                self.set_info("Nothing to apply".to_string());
                return;
            };
            let line_number = diff.hunks[hunk].lines[line]
                .new_no
                .or(diff.hunks[hunk].lines[line].old_no)
                .unwrap_or(0);
            (patch, line_number)
        };

        self.diff_cursor = diff_row;
        self.focus = Focus::Diff;
        self.editing = false;

        match ops::apply_patch(&self.repo, &patch, direction.cached()) {
            Ok(()) => {
                self.refresh();
                let verb = match direction {
                    Direction::Stage => "Staged",
                    Direction::Unstage => "Unstaged",
                    Direction::Discard => "Discarded",
                };
                self.set_info(format!("{verb} line {line_number} in {}", change.path));
            }
            Err(err) => self.set_error(format!(
                "line action failed: {} — press r to refresh",
                first_line(&err.to_string())
            )),
        }
    }

    fn on_click(&mut self, column: u16, row: u16) {
        let position = Position::new(column, row);
        self.update_hover(column, row);

        if self.hits.activity_menu_button.contains(position) {
            self.activity_menu_open = !self.activity_menu_open;
            self.activity_menu_cursor = 0;
            self.editing = false;
            return;
        }
        if self.activity_menu_open {
            if let Some((_, index)) = self
                .hits
                .activity_menu_items
                .iter()
                .find(|(rect, _)| rect.contains(position))
            {
                self.toggle_activity_icon(*index);
                return;
            }
            self.activity_menu_open = false;
        }

        // The command bar opens the file picker; typing `>` switches to the
        // command list.
        if self.hits.command_bar.contains(position) {
            self.open_palette(PaletteMode::Files);
            return;
        }

        if let Some((_, index, action)) = self
            .hits
            .explorer_actions
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .copied()
        {
            self.run_explorer_action(index, action);
            return;
        }

        if self.commit_options_open {
            let item = self
                .hits
                .commit_options
                .iter()
                .find(|(rect, _)| rect.contains(position))
                .map(|(_, index)| *index);
            if let Some(index) = item {
                self.commit_options_cursor = index;
                self.run_commit_option(index);
            } else {
                self.commit_options_open = false;
            }
            return;
        }

        if self.menu_open {
            let item = self
                .hits
                .menu_items
                .iter()
                .find(|(rect, _)| rect.contains(position))
                .map(|(_, index)| *index);
            if let Some(index) = item {
                self.menu_cursor = index;
                self.toggle_section(index);
            } else {
                self.menu_open = false;
            }
            return;
        }

        if self.hits.activity_files.contains(position) {
            self.set_activity(Activity::Files);
            return;
        }
        if self.hits.activity_search.contains(position) {
            self.set_activity(Activity::Search);
            return;
        }
        if self.hits.activity_git.contains(position) {
            self.set_activity(Activity::Git);
            return;
        }
        if self.hits.activity_terminal.contains(position) {
            self.set_activity(Activity::Terminal);
            return;
        }

        if self.activity == Activity::Terminal {
            if self.hits.terminal.contains(position) {
                self.ensure_terminal();
            }
            return;
        }

        if self.activity == Activity::Search {
            if self.search_menu_open {
                if let Some((_, index)) = self
                    .hits
                    .search_menu_items
                    .iter()
                    .find(|(rect, _)| rect.contains(position))
                {
                    self.search_menu_cursor = *index;
                    self.activate_search_menu_item(*index);
                    return;
                }
                if self.hits.search_menu_button.contains(position) {
                    self.search_menu_open = false;
                    return;
                }
                self.search_menu_open = false;
                return;
            }
            if self.hits.search_menu_button.contains(position) {
                self.toggle_search_menu();
                return;
            }
            if let Some((_, index)) = self
                .hits
                .search_rows
                .iter()
                .find(|(rect, _)| rect.contains(position))
            {
                self.focus = Focus::Changes;
                self.editing = false;
                self.file_editing = false;
                self.search.field = None;
                self.search.selected = *index;
                self.search.ensure_visible();
                self.activate_search_row();
                return;
            }
            if self.hits.search_replace_all.contains(position) {
                self.replace_all_search();
                return;
            }
            if self.hits.search_query.contains(position) {
                self.focus = Focus::Changes;
                self.editing = false;
                self.file_editing = false;
                self.search.field = Some(SearchField::Query);
                return;
            }
            if self.hits.search_replace.contains(position) {
                self.focus = Focus::Changes;
                self.editing = false;
                self.file_editing = false;
                self.search.field = Some(SearchField::Replace);
                return;
            }
            if self.hits.search_include.contains(position) {
                self.focus = Focus::Changes;
                self.editing = false;
                self.file_editing = false;
                self.search.field = Some(SearchField::Include);
                return;
            }
            if self.hits.search_exclude.contains(position) {
                self.focus = Focus::Changes;
                self.editing = false;
                self.file_editing = false;
                self.search.field = Some(SearchField::Exclude);
                return;
            }
            // Clicking anywhere else in the Search activity leaves the input.
            self.search.field = None;
        }

        if let Some((_, index)) = self
            .hits
            .tab_closes
            .iter()
            .find(|(rect, _)| rect.contains(position))
        {
            self.close_tab(*index);
            return;
        }
        if let Some((_, index)) = self
            .hits
            .tabs
            .iter()
            .find(|(rect, _)| rect.contains(position))
        {
            self.activate_tab(*index);
            self.focus = Focus::Diff;
            return;
        }

        if let Some((_, index)) = self
            .hits
            .explorer_rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
        {
            self.focus = Focus::Changes;
            self.editing = false;
            self.file_editing = false;
            self.explorer.selected = *index;
            self.open_explorer_entry();
            return;
        }

        if self.hits.title_refresh.contains(position) {
            self.refresh();
            return;
        }
        if self.hits.title_help.contains(position) {
            self.overlay = Some(Overlay::Help);
            self.overlay_offset = 0;
            self.editing = false;
            return;
        }
        if self.hits.menu_button.contains(position) {
            self.menu_open = true;
            self.menu_cursor = 0;
            self.editing = false;
            return;
        }

        if self.hits.commit_chevron.contains(position) {
            if self.status.branch.oid.is_none() {
                return;
            }
            self.commit_options_open = true;
            self.commit_options_cursor = 0;
            self.menu_open = false;
            self.editing = false;
            return;
        }
        if self.hits.commit_button.contains(position) {
            if self.message.is_empty() && !self.amend {
                self.editing = true;
            } else {
                self.editing = true;
                self.commit();
            }
            return;
        }
        if self.hits.commit_input.contains(position) {
            self.editing = true;
            return;
        }

        if self.hits.repositories_header.contains(position) {
            self.repos_open = !self.repos_open;
            return;
        }
        if self.hits.repositories_row.contains(position) {
            self.focus = Focus::Changes;
            self.editing = false;
            return;
        }
        if self.hits.changes_header.contains(position) {
            self.changes_open = !self.changes_open;
            if !self.changes_open {
                self.editing = false;
            }
            return;
        }
        if self.hits.graph_header.contains(position) {
            self.graph_open = !self.graph_open;
            if self.graph_open {
                self.focus = Focus::Graph;
            } else if self.focus == Focus::Graph {
                self.focus = Focus::Changes;
            }
            return;
        }

        let graph_hit = self
            .hits
            .graph_rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        if let Some(index) = graph_hit {
            self.select_commit(index);
            return;
        }

        let gap_hit = self
            .hits
            .diff_gaps
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .map(|(_, hidden, line)| (*hidden, *line));
        if let Some((hidden, line)) = gap_hit {
            self.expand_gap(hidden, line);
            return;
        }

        let action_hit = self
            .hits
            .line_actions
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        if let Some(index) = action_hit {
            self.apply_line_action(index);
            return;
        }

        let change_action_hit = self
            .hits
            .changes_actions
            .iter()
            .find(|(rect, _, _)| rect.contains(position))
            .map(|(_, index, action)| (*index, *action));
        if let Some((index, action)) = change_action_hit {
            self.apply_change_action(index, action);
            return;
        }

        let row_hit = self
            .hits
            .rows
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, index)| *index);
        if let Some(index) = row_hit {
            self.editing = false;
            self.file_editing = false;
            self.focus = Focus::Changes;
            self.show_commit = false;
            self.commit_detail = None;
            if let Some((group, change)) = self.items.get(index).cloned() {
                self.cursor = index;
                self.diff_context = self.config.context_lines;
                self.open_diff_tab(group, &change.path, false);
            }
            return;
        }

        let action_hit = self
            .hits
            .hunk_actions
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, hunk)| *hunk);
        if let Some(hunk) = action_hit {
            self.focus_hunk(hunk);
            self.apply_diff_action();
            return;
        }

        let hunk_hit = self
            .hits
            .hunks
            .iter()
            .find(|(rect, _)| rect.contains(position))
            .map(|(_, hunk)| *hunk);
        if let Some(hunk) = hunk_hit {
            self.focus_hunk(hunk);
            return;
        }

        if self.hits.diff.contains(position) {
            self.focus = Focus::Diff;
            self.editing = false;
            if self.show_commit {
                return;
            }
            if self.active_file_tab().is_some() {
                self.place_file_cursor(position);
                self.selecting_file = true;
                self.file_drag = Some(position);
                return;
            }
            if self.active_image_tab().is_some() {
                return;
            }
            let side_hit = self
                .hits
                .diff_sides
                .iter()
                .find(|(rect, _, _, _, _)| rect.contains(position))
                .copied();
            if let Some((_, row, hunk, line, side)) = side_hit {
                self.start_diff_text_selection(row, hunk, line, side, position);
                return;
            }
            self.diff_text_anchor = None;
            self.diff_text_cursor = None;
            self.diff_inline_text_anchor = None;
            self.diff_inline_text_cursor = None;
            let line = self
                .hits
                .diff_lines
                .iter()
                .find(|(rect, _)| rect.contains(position))
                .map(|(_, index)| *index);
            if let Some(index) = line {
                self.diff_cursor = index;
                self.diff_anchor = None;
                if !self.side_by_side
                    && let Some(DiffRow::Line { hunk, line }) = self.diff_rows.get(index).copied()
                {
                    self.start_diff_inline_text_selection(index, hunk, line, position);
                }
            }
        }
    }

    fn expand_gap(&mut self, hidden: usize, line: usize) {
        self.diff_context = self
            .diff_context
            .saturating_add(hidden as u32)
            .saturating_add(self.config.context_lines)
            .min(100_000);
        self.reload_active_view();
        self.focus = Focus::Diff;
        self.scroll_to_line(line);
    }

    fn scroll_to_line(&mut self, line: usize) {
        let Some(diff) = self.diff.as_ref() else {
            return;
        };
        let mut target = None;
        for (index, row) in self.diff_rows.iter().enumerate() {
            if let DiffRow::Line {
                hunk,
                line: line_index,
            } = *row
            {
                let number = diff.hunks[hunk].lines[line_index]
                    .new_no
                    .or(diff.hunks[hunk].lines[line_index].old_no)
                    .unwrap_or(0);
                if number as usize >= line {
                    target = Some(index);
                    break;
                }
            }
        }
        if let Some(index) = target {
            self.diff_cursor = index;
            self.diff_offset = index.saturating_sub(2);
        }
    }

    fn focus_hunk(&mut self, hunk: usize) {
        self.editing = false;
        self.focus = Focus::Diff;
        self.diff_anchor = None;
        if let Some(index) = self
            .diff_rows
            .iter()
            .position(|row| matches!(row, DiffRow::Hunk(index) if *index == hunk))
        {
            self.diff_cursor = index;
        }
    }

    fn on_scroll(&mut self, column: u16, row: u16, delta: isize) {
        self.hover_item = None;
        self.hover_change_action = None;
        self.hover_activity = None;
        self.hover_activity_menu_button = false;
        self.hover_activity_menu = None;
        self.hover_section_header = None;
        self.hover_explorer = None;
        self.hover_search_row = None;
        self.hover_search_button = None;
        self.hover_search_menu = None;
        self.hover_tab = None;
        self.hover_tab_close = None;
        self.hover_line_action = None;
        self.hover_graph = None;
        self.hover_menu = None;
        self.hover_explorer_action = None;
        let position = Position::new(column, row);

        if self.activity == Activity::Terminal && self.hits.terminal.contains(position) {
            if let Some(session) = self.terminal.as_mut() {
                session.scroll(-delta);
            }
            return;
        }

        // While file text is being dragged, the wheel scrolls the view and the
        // selection end follows the pointer. Without this the view moved but
        // the selected region stayed behind.
        if self.selecting_file && self.active_file_tab().is_some() {
            self.focus = Focus::Diff;
            self.editing = false;
            self.scroll_active_file(delta);
            if let Some(position) = self.file_drag {
                self.extend_file_selection(position);
            }
            return;
        }

        // The same applies to a diff text drag: the wheel moves the diff
        // instead of the line cursor, so the selection is not dropped.
        if self.selecting_diff_text {
            self.focus = Focus::Diff;
            self.editing = false;
            self.scroll_diff(delta);
            self.extend_diff_selection(self.diff_drag.unwrap_or(position));
            return;
        }

        if self
            .hits
            .search_rows
            .iter()
            .any(|(rect, _)| rect.contains(position))
        {
            self.focus = Focus::Changes;
            self.editing = false;
            self.file_editing = false;
            self.search.field = None;
            self.search.move_selection(delta.signum());
        } else if self
            .hits
            .graph_rows
            .iter()
            .any(|(rect, _)| rect.contains(position))
        {
            self.move_graph(delta.signum());
        } else if self
            .hits
            .explorer_rows
            .iter()
            .any(|(rect, _)| rect.contains(position))
        {
            self.focus = Focus::Changes;
            self.editing = false;
            self.file_editing = false;
            self.explorer.move_selection(delta.signum());
        } else if self.hits.diff.contains(position) {
            self.focus = Focus::Diff;
            self.editing = false;
            self.move_cursor(delta);
        } else if self.hits.list.contains(position) {
            self.focus = Focus::Changes;
            self.editing = false;
            self.move_cursor(delta.signum());
        }
    }

    fn start_sync(&mut self, kind: SyncKind) {
        if let Some(job) = &self.sync {
            self.set_info(format!("{} is still running", job.kind.label()));
            return;
        }
        let repo = self.repo.clone();
        let (tx, rx) = channel();
        thread::spawn(move || {
            let _ = tx.send(kind.run(&repo));
        });
        self.sync = Some(SyncJob { kind, rx });
    }

    fn poll_sync(&mut self) {
        let outcome = self.sync.as_ref().map(|job| (job.kind, job.rx.try_recv()));
        match outcome {
            Some((kind, Ok(Ok(message)))) => {
                self.sync = None;
                self.refresh();
                self.set_info(format!("{} — {message}", kind.label()));
            }
            Some((kind, Ok(Err(err)))) => {
                self.sync = None;
                self.set_error(format!(
                    "{} failed: {} (L for the full log)",
                    kind.label(),
                    first_line(&err.to_string())
                ));
            }
            Some((_, Err(TryRecvError::Disconnected))) => {
                self.sync = None;
                self.set_error("The git process ended unexpectedly".to_string());
            }
            Some((_, Err(TryRecvError::Empty))) | None => {}
        }
    }

    pub fn set_error(&mut self, text: String) {
        self.toast = Some(Toast {
            text,
            error: true,
            until: Instant::now() + Duration::from_secs(8),
        });
    }

    pub fn set_info(&mut self, text: String) {
        self.toast = Some(Toast {
            text,
            error: false,
            until: Instant::now() + Duration::from_secs(4),
        });
    }

    fn advance_active_image(&mut self, now: Instant) -> bool {
        if self.activity == Activity::Terminal {
            return false;
        }
        let Some(index) = self.active_tab else {
            return false;
        };
        self.tabs
            .get_mut(index)
            .and_then(|tab| tab.image.as_mut())
            .is_some_and(|image| image.advance(now))
    }

    fn active_image_frame_in(&self, now: Instant) -> Option<Duration> {
        if self.activity == Activity::Terminal {
            return None;
        }
        let index = self.active_tab?;
        self.tabs.get(index)?.image.as_ref()?.next_frame_in(now)
    }

    fn tick(&mut self) -> bool {
        self.poll_sync();
        self.poll_search();
        let mut terminal_changed = false;
        if let Some(session) = self.terminal.as_mut() {
            terminal_changed = session.drain();
        }
        self.auto_scroll_file_selection();
        self.auto_scroll_diff_text_selection();
        if self.search_pending
            && self.activity == Activity::Search
            && self.search_last_edit.elapsed() >= Duration::from_millis(200)
        {
            self.start_search();
        }
        if let Some(watcher) = &self.fs
            && watcher.drain()
        {
            self.fs_pending = true;
            self.fs_last_event = Instant::now();
        }
        if self.fs_pending && self.fs_last_event.elapsed() >= self.config.debounce() {
            self.refresh();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|toast| Instant::now() >= toast.until)
        {
            self.toast = None;
        }
        let image_changed = self.advance_active_image(Instant::now());
        (terminal_changed && self.activity == Activity::Terminal) || image_changed
    }
}

/// Entry point for the TUI loop. The terminal is initialised and restored by
/// `main`, so panics in here are still cleaned up by ratatui's panic hook.
pub fn run(terminal: &mut DefaultTerminal, repo: Repo, config: Config) -> Result<()> {
    let mut app = App::new(repo, config)?;
    let mut picker = Picker::from_query_stdio_with_options(QueryStdioOptions {
        timeout: Duration::from_millis(400),
        ..Default::default()
    })
    .unwrap_or_else(|_| Picker::halfblocks());
    if picker.protocol_type() == ratatui_image::picker::ProtocolType::Halfblocks
        && let Some(protocol) = graphics_protocol_from_env()
    {
        picker.set_protocol_type(protocol);
    }
    app.image_picker = picker;
    let mut bracketed_paste = false;
    let mut dirty = true;
    let mut last_draw = Instant::now();
    loop {
        // Bracketed paste changes what the outer terminal sends for pasted
        // text. Enable it only while the terminal owns input so existing
        // text fields keep receiving pasted characters as keys.
        let wants_bracketed_paste = app.activity == Activity::Terminal
            && app.palette.is_none()
            && app.overlay.is_none()
            && app.confirm.is_none();
        if wants_bracketed_paste != bracketed_paste {
            let _ = if wants_bracketed_paste {
                execute!(std::io::stdout(), EnableBracketedPaste)
            } else {
                execute!(std::io::stdout(), DisableBracketedPaste)
            };
            bracketed_paste = wants_bracketed_paste;
        }

        let tick_changed = app.tick();
        let dragging = app.selecting_file || app.selecting_diff_text;
        let frame_interval = if dragging {
            DRAG_SCROLL_INTERVAL
        } else {
            Duration::from_millis(100)
        };
        if app.should_quit {
            break;
        }
        if dirty || tick_changed || last_draw.elapsed() >= frame_interval {
            terminal.draw(|frame| ui::draw(frame, &mut app))?;
            dirty = false;
            last_draw = Instant::now();
        }

        let timeout = if dragging {
            DRAG_SCROLL_INTERVAL
        } else if app.activity == Activity::Terminal {
            Duration::from_millis(16)
        } else {
            app.active_image_frame_in(Instant::now())
                .map(|delay| delay.clamp(Duration::from_millis(1), Duration::from_millis(100)))
                .unwrap_or(Duration::from_millis(100))
        };
        if event::poll(timeout)?
            && let event = event::read()?
        {
            match event {
                Event::Key(key) if key.kind != KeyEventKind::Release => {
                    if key.kind == KeyEventKind::Press || app.activity == Activity::Terminal {
                        app.on_key(key)?;
                    }
                }
                Event::Mouse(mouse) => app.on_mouse(mouse),
                Event::Paste(text) => app.on_paste(text),
                _ => {}
            }
            dirty = true;
        }
    }
    if app.drawn_kitty_image {
        use std::io::Write;
        let _ = terminal
            .backend_mut()
            .write_all(crate::image_preview::KITTY_DELETE_SEQUENCE.as_bytes());
        let _ = terminal.backend_mut().flush();
    }
    Ok(())
}

/// Some terminals (notably Herdr) implement the Kitty graphics protocol but
/// do not answer the Kitty capability query, so the Picker falls back to
/// half-blocks. Recognise them from the environment when the query did not
/// report anything better.
fn graphics_protocol_from_env() -> Option<ratatui_image::picker::ProtocolType> {
    use ratatui_image::picker::ProtocolType;
    let term = std::env::var("TERM").unwrap_or_default();
    let program = std::env::var("TERM_PROGRAM").unwrap_or_default();
    if term.starts_with("tmux") || program == "tmux" {
        return None;
    }
    if std::env::var_os("HC_TERMINAL_ID").is_some()
        || std::env::var_os("HC_TERMINAL_SOCKET").is_some()
        || program.eq_ignore_ascii_case("ghostty")
        || program.eq_ignore_ascii_case("kitty")
        || term.contains("kitty")
        || term.contains("ghostty")
    {
        return Some(ProtocolType::Kitty);
    }
    if program.contains("iTerm")
        || program.contains("WezTerm")
        || program.contains("mintty")
        || program.contains("vscode")
        || program.contains("Tabby")
        || program.contains("Hyper")
        || program.contains("rio")
        || program.contains("Bobcat")
        || program.contains("WarpTerminal")
        || std::env::var("LC_TERMINAL").is_ok_and(|value| value.contains("iTerm"))
        || std::env::var_os("ITERM_SESSION_ID").is_some()
        || std::env::var_os("WEZTERM_EXECUTABLE").is_some()
    {
        return Some(ProtocolType::Iterm2);
    }
    None
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

/// The last component of a working-tree path.
fn entry_name(path: &str) -> &str {
    path.rsplit_once('/').map(|(_, name)| name).unwrap_or(path)
}

/// The working-tree path a tab is showing, if it has one.
fn tab_path(tab: &Tab) -> Option<&str> {
    match &tab.kind {
        TabKind::Diff { path, .. } | TabKind::File { path } | TabKind::Image { path } => Some(path),
        TabKind::Commit { .. } => None,
    }
}

/// Whether `path` is `base` itself or lives inside it.
fn path_is_under(path: &str, base: &str) -> bool {
    path == base
        || path
            .strip_prefix(base)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Map a path that lives at or below `from` to the matching path below `to`.
fn rebase_path(path: &str, from: &str, to: &str) -> Option<String> {
    if path == from {
        Some(to.to_string())
    } else {
        let prefix = format!("{from}/");
        path.strip_prefix(&prefix)
            .map(|rest| format!("{to}/{rest}"))
    }
}

/// Filesystem watcher that only reports changes relevant to `git status`.
struct FsWatcher {
    _watcher: RecommendedWatcher,
    rx: Receiver<()>,
}

impl FsWatcher {
    fn new(root: &Path, git_dir: &Path) -> notify::Result<Self> {
        let (tx, rx) = channel();
        let git_dir = git_dir.to_path_buf();
        let mut watcher =
            notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
                if let Ok(event) = result
                    && event.paths.iter().any(|path| is_relevant(path, &git_dir))
                {
                    let _ = tx.send(());
                }
            })?;
        watcher.watch(root, RecursiveMode::Recursive)?;
        Ok(Self {
            _watcher: watcher,
            rx,
        })
    }

    fn drain(&self) -> bool {
        let mut any = false;
        while self.rx.try_recv().is_ok() {
            any = true;
        }
        any
    }
}

/// Ignore the noisy parts of `.git` (objects, logs, hooks) but notice refs,
/// the index and in-progress operations.
/// Text of the lines on one side of a diff, in document order. Line numbers
/// belong to the gutter, not the diff text, so they are never included.
fn selected_diff_lines(
    diff: &FileDiff,
    side: DiffSide,
    start: (usize, usize),
    end: (usize, usize),
) -> Vec<String> {
    let mut lines = Vec::new();
    for (hunk_index, hunk) in diff.hunks.iter().enumerate() {
        for (line_index, line) in hunk.lines.iter().enumerate() {
            let position = (hunk_index, line_index);
            if position < start || position > end {
                continue;
            }
            let present = match side {
                DiffSide::Left => line.old_no.is_some(),
                DiffSide::Right => line.new_no.is_some(),
            };
            if present {
                lines.push(line.text.clone());
            }
        }
    }
    lines
}

/// Text of the lines shown by an inline diff selection, in document order.
fn selected_inline_diff_lines(
    diff: &FileDiff,
    start: (usize, usize),
    end: (usize, usize),
) -> Vec<String> {
    let mut lines = Vec::new();
    for (hunk_index, hunk) in diff.hunks.iter().enumerate() {
        for (line_index, line) in hunk.lines.iter().enumerate() {
            let position = (hunk_index, line_index);
            if position >= start && position <= end {
                lines.push(line.text.clone());
            }
        }
    }
    lines
}

fn is_relevant(path: &Path, git_dir: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(git_dir) else {
        return true;
    };
    let relative = relative.to_string_lossy();
    matches!(
        relative.as_ref(),
        "index"
            | "HEAD"
            | "ORIG_HEAD"
            | "MERGE_HEAD"
            | "FETCH_HEAD"
            | "CHERRY_PICK_HEAD"
            | "REVERT_HEAD"
            | "COMMIT_EDITMSG"
            | "packed-refs"
            | "MERGE_MSG"
    ) || relative.starts_with("refs")
        || relative.starts_with("rebase-merge")
        || relative.starts_with("rebase-apply")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quit_confirmation_lists_unsaved_files() {
        let confirm = Confirm::QuitUnsaved(vec!["src/app.rs".into(), "README.md".into()]);
        let message = confirm.message();
        assert!(message.contains("2 files have unsaved changes"));
        assert!(message.contains("src/app.rs"));
        assert!(message.contains("README.md"));
        assert!(message.contains("Save before quitting?"));
        assert!(confirm.hint().contains("save & quit"));
        assert!(confirm.hint().contains("discard & quit"));
    }

    #[test]
    fn quit_confirmation_truncates_long_file_lists() {
        let paths = (0..12).map(|index| format!("file{index}.rs")).collect();
        let message = Confirm::QuitUnsaved(paths).message();
        assert!(message.contains("12 files have unsaved changes"));
        assert!(message.contains("… and 4 more"));
    }

    #[test]
    fn explorer_action_glyphs_are_distinct() {
        let glyphs: Vec<_> = [
            ExplorerAction::ExpandAll,
            ExplorerAction::CollapseAll,
            ExplorerAction::CopyName,
            ExplorerAction::Rename,
            ExplorerAction::Delete,
        ]
        .iter()
        .map(|action| action.glyph())
        .collect();
        assert_eq!(glyphs, vec!["⊞", "⊟", "⧉", "✎", "✕"]);
    }

    #[test]
    fn entry_names_are_the_last_path_component() {
        assert_eq!(entry_name("src/main.rs"), "main.rs");
        assert_eq!(entry_name("README.md"), "README.md");
        assert_eq!(entry_name("src"), "src");
    }

    #[test]
    fn delete_confirmation_names_the_target() {
        let file = Confirm::Delete {
            path: "src/main.rs".into(),
            is_dir: false,
        };
        assert!(file.message().contains("Delete src/main.rs?"));
        let folder = Confirm::Delete {
            path: "src".into(),
            is_dir: true,
        };
        assert!(folder.message().contains("Delete the folder src?"));
    }

    #[test]
    fn rename_rebases_tabs_below_the_renamed_path() {
        assert_eq!(
            rebase_path("src/main.rs", "src", "lib").as_deref(),
            Some("lib/main.rs")
        );
        assert_eq!(
            rebase_path("src/ui/diff.rs", "src", "lib").as_deref(),
            Some("lib/ui/diff.rs")
        );
        assert_eq!(rebase_path("src", "src", "lib").as_deref(), Some("lib"));
        assert_eq!(rebase_path("srcx/main.rs", "src", "lib"), None);
        assert_eq!(rebase_path("README.md", "src", "lib"), None);
    }

    #[test]
    fn paths_below_a_directory_are_recognised() {
        assert!(path_is_under("src", "src"));
        assert!(path_is_under("src/main.rs", "src"));
        assert!(path_is_under("src/ui/diff.rs", "src"));
        assert!(!path_is_under("srcx/main.rs", "src"));
        assert!(!path_is_under("README.md", "src"));
    }

    fn plain_app(dir: &Path) -> App {
        let repo = crate::git::Repo::plain(dir).expect("plain repo");
        let config = Config {
            watch: false,
            ..Config::default()
        };
        App::new(repo, config).expect("app")
    }

    #[cfg(unix)]
    #[test]
    fn ctrl_q_quits_from_the_terminal() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = plain_app(dir.path());
        app.on_key(KeyEvent::new(KeyCode::Char('`'), KeyModifiers::CONTROL))
            .expect("enter terminal");
        assert_eq!(app.activity, Activity::Terminal);
        app.on_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL))
            .expect("ctrl+q");
        assert!(app.should_quit);
    }

    #[cfg(unix)]
    #[test]
    fn terminal_owns_its_keys_and_remembers_the_previous_activity() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(KeyCode::Char('`'), KeyModifiers::CONTROL))
            .expect("enter terminal");
        assert_eq!(app.activity, Activity::Terminal);
        assert!(app.terminal.is_some());

        // Ordinary shell input, including keys that quit elsewhere, must not
        // reach the application shortcuts.
        app.on_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE))
            .expect("q to terminal");
        assert!(!app.should_quit);
        app.on_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL))
            .expect("ctrl+c to terminal");
        assert!(!app.should_quit);
        assert_eq!(app.activity, Activity::Terminal);

        // Ctrl+Shift+E switches away, and the shell keeps running.
        app.on_key(KeyEvent::new(
            KeyCode::Char('E'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("switch activity");
        assert_eq!(app.activity, Activity::Files);
        assert!(app.terminal.is_some());

        // Entering from Source Control and leaving again returns there.
        app.set_activity(Activity::Git);
        app.on_key(KeyEvent::new(KeyCode::Char('`'), KeyModifiers::CONTROL))
            .expect("enter terminal from git");
        assert_eq!(app.activity, Activity::Terminal);
        app.on_key(KeyEvent::new(KeyCode::Char('`'), KeyModifiers::CONTROL))
            .expect("leave terminal");
        assert_eq!(app.activity, Activity::Git);
    }

    #[test]
    fn hover_rename_moves_the_file_and_rebases_tabs() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");

        let mut app = plain_app(dir.path());
        app.open_file_tab("src/main.rs");
        app.explorer.reveal("src/main.rs");
        let index = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "src/main.rs")
            .expect("row");
        app.run_explorer_action(index, ExplorerAction::Rename);

        let prompt = app.rename.as_mut().expect("rename prompt");
        assert_eq!(prompt.path, "src/main.rs");
        assert_eq!(prompt.input.text(), "main.rs");
        prompt.input.set("entry.rs");
        app.apply_rename();

        assert!(dir.path().join("src/entry.rs").is_file());
        assert!(!dir.path().join("src/main.rs").exists());
        assert_eq!(
            app.active_file_tab().map(|file| file.path.as_str()),
            Some("src/entry.rs")
        );
        assert_eq!(
            app.explorer
                .selected_entry()
                .map(|entry| entry.path.as_str()),
            Some("src/entry.rs")
        );
    }

    #[test]
    fn moving_over_the_command_bar_records_the_hover() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = plain_app(dir.path());
        app.hits.command_bar = Rect::new(20, 0, 40, 1);

        app.on_mouse(mouse(MouseEventKind::Moved, 30, 0));
        assert!(app.hover_command_bar);

        app.on_mouse(mouse(MouseEventKind::Moved, 5, 5));
        assert!(!app.hover_command_bar);
    }

    #[test]
    fn clicking_a_hover_action_runs_it_instead_of_opening_the_row() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");

        let mut app = plain_app(dir.path());
        let index = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "a.txt")
            .expect("row");
        let icon = Rect::new(38, 2, 2, 1);
        app.hits.explorer_actions = vec![(icon, index, ExplorerAction::Rename)];

        app.on_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 38,
            row: 2,
            modifiers: KeyModifiers::NONE,
        });

        assert!(app.rename.is_some());
        assert!(app.active_tab.is_none());
    }

    #[test]
    fn expand_and_collapse_all_from_hover_actions_flip_the_subtree() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src/ui")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        std::fs::write(dir.path().join("src/ui/diff.rs"), "fn diff() {}\n").expect("file");

        let mut app = plain_app(dir.path());
        let index = app
            .explorer
            .visible
            .iter()
            .position(|entry| entry.path == "src")
            .expect("row");
        assert_eq!(app.explorer.visible.len(), 1);

        app.run_explorer_action(index, ExplorerAction::ExpandAll);
        let names: Vec<_> = app
            .explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["src", "ui", "diff.rs", "main.rs"]);

        app.run_explorer_action(index, ExplorerAction::CollapseAll);
        let names: Vec<_> = app
            .explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["src"]);
    }

    #[test]
    fn opening_an_image_creates_a_preview_tab() {
        let dir = tempfile::tempdir().expect("tempdir");
        image::RgbaImage::from_pixel(4, 2, image::Rgba([200, 50, 10, 255]))
            .save(dir.path().join("shot.png"))
            .expect("png");

        let mut app = plain_app(dir.path());
        app.open_file_tab("shot.png");

        assert!(app.active_file_tab().is_none());
        assert!(app.toast.as_ref().is_none_or(|toast| !toast.error));
        assert_eq!(
            app.active_image_tab().map(|image| image.source_size()),
            Some((4, 2))
        );
    }

    #[test]
    fn opening_a_broken_image_reports_failed_to_open() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("broken.png"), b"not a png").expect("file");

        let mut app = plain_app(dir.path());
        app.open_file_tab("broken.png");

        assert!(app.active_tab.is_none());
        let toast = app.toast.as_ref().expect("toast");
        assert!(toast.error);
        assert!(toast.text.contains("failed to open broken.png"));
    }

    #[test]
    fn arrow_keys_expand_and_collapse_the_explorer_tree() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src/ui")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        std::fs::write(dir.path().join("src/ui/diff.rs"), "fn diff() {}\n").expect("file");

        let mut app = plain_app(dir.path());
        let right = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
        let left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);

        app.on_key(right).expect("key");
        assert!(app.explorer.is_expanded("src"));
        assert!(!app.explorer.is_expanded("src/ui"));

        // A second press steps into the folder instead of opening everything.
        app.on_key(right).expect("key");
        assert_eq!(app.explorer.selected_entry().unwrap().path, "src/ui");
        app.on_key(right).expect("key");
        assert!(app.explorer.is_expanded("src/ui"));

        app.on_key(left).expect("key");
        assert!(!app.explorer.is_expanded("src/ui"));
        assert_eq!(app.explorer.selected_entry().unwrap().path, "src/ui");

        app.on_key(left).expect("key");
        assert_eq!(app.explorer.selected_entry().unwrap().path, "src");
    }

    #[test]
    fn ctrl_f_searches_the_whole_open_file_buffer() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("big.txt"),
            "top line\nthe needle is far below\nand another needle\n",
        )
        .expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("big.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        if let Some(index) = app.active_tab {
            app.tabs[index]
                .file
                .as_mut()
                .expect("file")
                .input
                .move_to(0);
        }

        app.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
            .expect("key");
        assert!(app.file_find.open);
        for ch in "needle".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
                .expect("key");
        }

        // Both occurrences are found even though the second one is far below
        // the first screenful of the buffer.
        assert_eq!(app.file_find.matches.len(), 2);
        assert_eq!(app.file_find.current, Some(0));
        assert_eq!(app.active_file_tab().expect("file").input.cursor(), 13);

        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .expect("key");
        assert_eq!(app.file_find.current, Some(1));
        let second = app.file_find.matches[1].0;
        assert_eq!(app.active_file_tab().expect("file").input.cursor(), second);

        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT))
            .expect("key");
        assert_eq!(app.file_find.current, Some(0));

        app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
            .expect("key");
        assert!(!app.file_find.open);
        assert_eq!(app.active_file_tab().expect("file").input.cursor(), 13);
    }

    #[test]
    fn find_bar_is_drawn_above_the_file_text() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        app.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
            .expect("key");
        for ch in "two".chars() {
            app.on_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE))
                .expect("key");
        }

        let mut terminal = Terminal::new(TestBackend::new(100, 20)).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");
        let buffer = terminal.backend().buffer();
        let mut screen = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                screen.push_str(buffer[(x, y)].symbol());
            }
            screen.push('\n');
        }

        assert!(screen.contains("Find"), "find bar missing:\n{screen}");
        assert!(screen.contains("1 / 1"), "match count missing:\n{screen}");
        let highlighted = (0..buffer.area.height)
            .flat_map(|y| (0..buffer.area.width).map(move |x| (x, y)))
            .any(|(x, y)| {
                buffer[(x, y)].symbol() == "t" && buffer[(x, y)].bg == app.theme.search_current_bg
            });
        assert!(highlighted, "current match not highlighted:\n{screen}");
    }

    #[test]
    fn ctrl_z_undoes_file_edits_and_ctrl_y_redoes_them() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        let index = app.active_tab.expect("tab");
        app.tabs[index]
            .file
            .as_mut()
            .expect("file")
            .input
            .move_to(0);

        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .expect("key");
        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .expect("key");
        assert_eq!(app.active_file_tab().unwrap().input.text(), "xyabc\n");
        assert!(app.active_file_tab().unwrap().dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "abc\n");
        assert_eq!(file.input.cursor(), 0);
        assert!(!file.dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL))
            .expect("redo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "xyabc\n");
        assert_eq!(file.input.cursor(), 2);
        assert!(file.dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('Z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.active_file_tab().unwrap().input.text(), "abc\n");
    }

    #[test]
    fn undo_after_save_marks_the_file_dirty_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        let index = app.active_tab.expect("tab");
        app.tabs[index].file.as_mut().unwrap().input.move_to(0);
        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .expect("key");
        assert_eq!(app.active_file_tab().unwrap().input.text(), "xabc");
        app.save_active_file();
        assert!(!app.active_file_tab().unwrap().dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "abc");
        assert!(file.dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL))
            .expect("redo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "xabc");
        assert!(!file.dirty);
    }

    #[test]
    fn pasting_into_a_file_is_one_undo_step() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        let index = app.active_tab.expect("tab");
        app.tabs[index].file.as_mut().unwrap().input.move_to(1);
        app.tabs[index].file.as_mut().unwrap().search_highlight = Some(SearchHighlight::default());

        app.paste_active_file("X\r\nY");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "aX\nYbc\n");
        assert_eq!(file.input.cursor(), 4);
        assert!(file.dirty);
        assert!(file.search_highlight.is_none());

        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "abc\n");
        assert_eq!(file.input.cursor(), 1);
        assert!(!file.dirty);

        app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL))
            .expect("redo");
        let file = app.active_file_tab().unwrap();
        assert_eq!(file.input.text(), "aX\nYbc\n");
        assert!(file.dirty);
    }

    #[test]
    fn ctrl_z_undoes_commit_message_search_and_rename_inputs() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc\n").expect("file");
        let mut app = plain_app(dir.path());

        // Commit message.
        app.editing = true;
        app.message.set("");
        app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .expect("type");
        app.on_key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE))
            .expect("type");
        assert_eq!(app.message.text(), "ab");
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.message.text(), "");

        // Search query.
        app.editing = false;
        app.set_activity(Activity::Search);
        app.search.query.set("");
        app.search.field = Some(SearchField::Query);
        app.on_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE))
            .expect("type");
        app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE))
            .expect("type");
        assert_eq!(app.search.query.text(), "ne");
        app.search_pending = false;
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.search.query.text(), "");
        assert!(app.search_pending);

        // Rename prompt.
        app.set_activity(Activity::Files);
        app.rename = Some(RenamePrompt {
            path: "a.txt".to_string(),
            input: Input::default(),
        });
        app.on_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE))
            .expect("type");
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.rename.as_ref().unwrap().input.text(), "");
    }

    #[test]
    fn ctrl_z_undoes_the_file_find_query_and_palette_query() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "abc\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = true;
        app.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
            .expect("open find");
        app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .expect("type");
        assert_eq!(app.file_find.query.text(), "a");
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.file_find.query.text(), "");
        assert!(app.file_find.matches.is_empty());

        app.file_find.open = false;
        app.file_editing = false;
        app.open_palette(PaletteMode::Files);
        app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE))
            .expect("type");
        assert_eq!(app.palette.as_ref().unwrap().query.text(), "a");
        app.on_key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL))
            .expect("undo");
        assert_eq!(app.palette.as_ref().unwrap().query.text(), "");
    }

    #[test]
    fn ctrl_f_finds_in_a_file_that_is_only_being_viewed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "one\ntwo\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_text_tab("a.txt");
        app.focus = Focus::Diff;
        app.file_editing = false;

        app.on_key(KeyEvent::new(KeyCode::Char('f'), KeyModifiers::CONTROL))
            .expect("key");
        assert!(app.file_find.open);
        assert_eq!(app.activity, Activity::Files);

        app.on_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE))
            .expect("key");
        assert_eq!(app.file_find.matches, vec![(4, 5)]);
    }

    #[test]
    fn search_finds_a_match_and_opens_it_at_the_right_column() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(
            dir.path().join("src/main.rs"),
            "fn main() {\n    let needle = 1;\n}\n",
        )
        .expect("file");

        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.search.query.set("needle");
        app.search_sync();

        assert_eq!(app.search.total, 1);
        assert_eq!(app.search.files[0].path, "src/main.rs");
        assert_eq!(app.search.rows.len(), 2);

        app.search.selected = 1;
        app.activate_search_row();
        let file = app.active_file_tab().expect("open file");
        assert_eq!(file.input.cursor_position(), (1, 8));
        assert_eq!(app.focus, Focus::Diff);
        assert!(app.file_editing);
        let highlight = file.search_highlight.as_ref().expect("highlight");
        assert_eq!(highlight.matches.len(), 1);
        assert_eq!(highlight.current, Some(0));
    }

    #[test]
    fn opening_a_search_hit_highlights_all_hits_and_honours_search_options() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("a.txt"),
            "Needle needle\nlet needle = needle;\n",
        )
        .expect("file");
        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.search.query.set("Needle");
        app.search.match_case = true;
        app.search_sync();
        assert_eq!(app.search.total, 1);

        app.search.selected = 1;
        app.activate_search_row();
        let file = app.active_file_tab().expect("open file");
        let highlight = file.search_highlight.as_ref().expect("highlight");
        assert_eq!(highlight.matches, vec![(0, 6)]);
        assert_eq!(highlight.current, Some(0));

        // Case-insensitive search highlights every occurrence and follows the
        // opened result row.
        app.search.match_case = false;
        app.search_sync();
        assert_eq!(app.search.total, 4);
        app.search.selected = 3; // third match in the file
        app.activate_search_row();
        let file = app.active_file_tab().expect("open file");
        let highlight = file.search_highlight.as_ref().expect("highlight");
        assert_eq!(highlight.matches.len(), 4);
        assert_eq!(highlight.current, Some(2));
    }

    #[test]
    fn editing_a_file_clears_the_search_highlight() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "needle\n").expect("file");
        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.search.query.set("needle");
        app.search_sync();
        app.search.selected = 1;
        app.search.field = None;
        app.activate_search_row();
        assert!(app.active_file_tab().unwrap().search_highlight.is_some());

        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .expect("key");
        assert!(app.active_file_tab().unwrap().search_highlight.is_none());
    }

    #[test]
    fn hidden_activity_icons_are_not_drawn_and_the_bar_collapses_when_empty() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());
        app.config.show_search = false;
        app.config.show_terminal = false;

        let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");
        assert!(app.hits.activity_files.width > 0);
        assert!(app.hits.activity_git.width > 0);
        assert_eq!(app.hits.activity_search.width, 0);
        assert_eq!(app.hits.activity_terminal.width, 0);
        assert!(app.hits.activity_menu_button.width > 0);
        assert_eq!(
            app.hits.activity_menu_button.height,
            app.hits.activity_files.height
        );

        app.config.show_explorer = false;
        app.config.show_source_control = false;
        assert_eq!(app.activity_bar_width(), 0);
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");
        assert_eq!(app.hits.activity_files.width, 0);
        assert_eq!(app.hits.activity_git.width, 0);
        assert_eq!(app.hits.activity_menu_button.width, 0);
    }

    #[test]
    fn activity_menu_lists_four_icons_and_toggles_visibility() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());
        app.activity_menu_open = true;
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");
        assert_eq!(app.hits.activity_menu_items.len(), 4);

        app.toggle_activity_visibility(0);
        assert!(!app.config.show_explorer);
        app.toggle_activity_visibility(0);
        assert!(app.config.show_explorer);
        assert!(app.command_available(crate::command::CommandId::ToggleExplorerIcon));
        assert!(app.command_available(crate::command::CommandId::ToggleTerminalIcon));
    }

    #[test]
    fn keyboard_shortcuts_switch_between_activities() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(
            KeyCode::Char('f'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("key");
        assert_eq!(app.activity, Activity::Search);
        assert_eq!(app.search.field, Some(SearchField::Query));

        app.on_key(KeyEvent::new(
            KeyCode::Char('e'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("key");
        assert_eq!(app.activity, Activity::Files);

        app.on_key(KeyEvent::new(
            KeyCode::Char('g'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("key");
        assert_eq!(app.activity, Activity::Git);
    }

    #[test]
    fn background_search_applies_results_after_polling() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "needle\n").expect("file");

        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.search.query.set("needle");
        app.start_search();
        assert!(app.search.searching);

        let deadline = Instant::now() + Duration::from_secs(2);
        while app.search.searching && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
            app.poll_search();
        }

        assert!(!app.search.searching);
        assert_eq!(app.search.total, 1);
        assert_eq!(app.search.files[0].path, "a.txt");
    }

    #[test]
    fn the_burger_menu_toggles_options_and_reveals_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.hits.search_menu_button = Rect::new(10, 0, 3, 1);

        let click = |app: &mut App, column: u16, row: u16| {
            app.on_mouse(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column,
                row,
                modifiers: KeyModifiers::NONE,
            });
        };

        let items = || {
            (0..6)
                .map(|index| (Rect::new(10, 1 + index as u16, 20, 1), index as usize))
                .collect::<Vec<_>>()
        };

        click(&mut app, 11, 0);
        assert!(app.search_menu_open);

        app.hits.search_menu_items = items();
        click(&mut app, 11, 5);
        assert!(!app.search_menu_open);
        assert!(app.search.show_include);
        assert!(!app.search.show_exclude);
        assert_eq!(app.search.field, Some(SearchField::Include));

        click(&mut app, 11, 0);
        app.hits.search_menu_items = items();
        click(&mut app, 11, 6);
        assert!(app.search.show_exclude);
        assert_eq!(app.search.field, Some(SearchField::Exclude));

        click(&mut app, 11, 0);
        app.hits.search_menu_items = items();
        click(&mut app, 11, 4);
        assert!(app.search.show_replace);
        assert_eq!(app.search.field, Some(SearchField::Replace));

        click(&mut app, 11, 0);
        app.hits.search_menu_items = items();
        click(&mut app, 11, 1);
        assert!(app.search_menu_open);
        assert!(app.search.match_case);
        click(&mut app, 11, 2);
        assert!(app.search.whole_word);
        click(&mut app, 11, 3);
        assert!(app.search.regex);
    }

    #[test]
    fn clicking_the_search_activity_focuses_the_query() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());
        app.hits.activity_search = Rect::new(0, 0, 5, 3);

        app.on_mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 1,
            row: 1,
            modifiers: KeyModifiers::NONE,
        });

        assert_eq!(app.activity, Activity::Search);
        assert_eq!(app.search.field, Some(SearchField::Query));
    }

    #[test]
    fn hovering_source_control_headers_highlights_them() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Git);
        app.toast = None;
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("terminal");
        terminal
            .draw(|frame| ui::draw(frame, &mut app))
            .expect("draw");

        let headers = [
            (SectionHeader::Repositories, app.hits.repositories_header),
            (SectionHeader::Changes, app.hits.changes_header),
            (SectionHeader::Graph, app.hits.graph_header),
        ];
        for (header, rect) in headers {
            assert!(rect.width > 1 && rect.height == 1);
            app.on_mouse(MouseEvent {
                kind: MouseEventKind::Moved,
                column: rect.x + 1,
                row: rect.y,
                modifiers: KeyModifiers::NONE,
            });
            assert_eq!(app.hover_section_header, Some(header));
            terminal
                .draw(|frame| ui::draw(frame, &mut app))
                .expect("draw");
            let buffer = terminal.backend().buffer();
            assert_eq!(
                buffer[(rect.x + 1, rect.y)].bg,
                app.theme.hover,
                "{header:?} header should use the hover background"
            );
        }
    }

    #[test]
    fn typing_in_the_search_field_does_not_quit_or_refresh() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");

        let mut app = plain_app(dir.path());
        app.set_activity(Activity::Search);
        app.on_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE))
            .expect("key");
        app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE))
            .expect("key");

        assert_eq!(app.search.query.text(), "qr");
        assert!(!app.should_quit);
    }

    #[test]
    fn replace_all_writes_files_and_skips_unsaved_tabs() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "foo foo\n").expect("file");
        std::fs::write(dir.path().join("b.txt"), "foo\n").expect("file");

        let mut app = plain_app(dir.path());
        app.open_file_tab("a.txt");
        if let Some(file) = app.tabs[0].file.as_mut() {
            file.input.insert('x');
            file.dirty = true;
        }

        app.set_activity(Activity::Search);
        app.search.query.set("foo");
        app.search.replace.set("bar");
        app.replace_all_search();

        assert_eq!(
            std::fs::read_to_string(dir.path().join("b.txt")).unwrap(),
            "bar\n"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("a.txt")).unwrap(),
            "foo foo\n"
        );
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|toast| toast.text.contains("skipped"))
        );
    }

    #[test]
    fn delete_is_refused_while_a_file_has_unsaved_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("note.md"), "note\n").expect("file");

        let mut app = plain_app(dir.path());
        app.open_file_tab("note.md");
        app.file_editing = true;
        app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .expect("key");

        app.request_delete("note.md", false);
        assert!(app.confirm.is_none());
        assert!(app.toast.as_ref().is_some_and(|toast| toast.error));

        app.tabs.clear();
        app.request_delete("note.md", false);
        assert!(matches!(app.confirm, Some(Confirm::Delete { .. })));
    }

    fn file_selection_app(dir: &Path) -> App {
        let text: String = (1..=100).map(|line| format!("line {line}\n")).collect();
        std::fs::write(dir.join("a.txt"), text).expect("file");
        let mut app = plain_app(dir);
        app.open_file_tab("a.txt");
        app.hits.diff = Rect::new(40, 1, 60, 28);
        app.hits.file_text = Rect::new(44, 2, 56, 27);
        app
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    #[test]
    fn opening_a_file_starts_at_the_top() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app = file_selection_app(dir.path());
        let file = app.active_file_tab().expect("file");
        assert_eq!(file.input.cursor(), 0);
        assert_eq!(file.offset, 0);
    }

    #[test]
    fn dragging_at_the_bottom_edge_scrolls_and_extends_the_selection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = file_selection_app(dir.path());

        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 45, 3));
        let start = app
            .active_file_tab()
            .map(|file| file.input.cursor())
            .expect("file");

        // The last visible row: the caret follows the pointer, but the drag
        // itself leaves the view alone.
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 45, 28));
        let file = app.active_file_tab().expect("file");
        assert_eq!(file.offset, 0);
        let dragged = file.selection_range().expect("selection");
        assert!(dragged.1 > start);

        // Holding the pointer there scrolls on the next tick.
        app.file_drag_scrolled_at = Instant::now() - DRAG_SCROLL_INTERVAL;
        app.auto_scroll_file_selection();
        let file = app.active_file_tab().expect("file");
        assert_eq!(file.offset, 1);
        let scrolled = file.selection_range().expect("selection");
        assert!(scrolled.1 > dragged.1);

        app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 45, 28));
        assert!(!app.selecting_file);
        assert!(
            app.active_file_tab()
                .and_then(|file| file.selection_range())
                .is_some()
        );
    }

    #[test]
    fn the_wheel_extends_the_selection_while_dragging() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = file_selection_app(dir.path());

        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 45, 3));
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 45, 10));
        let before = app
            .active_file_tab()
            .and_then(|file| file.selection_range())
            .expect("selection");

        app.on_mouse(mouse(MouseEventKind::ScrollDown, 45, 10));
        let file = app.active_file_tab().expect("file");
        assert_eq!(file.offset, 3);
        let after = file.selection_range().expect("selection");
        assert!(after.1 > before.1);
    }

    #[test]
    fn the_wheel_leaves_a_released_selection_alone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = file_selection_app(dir.path());

        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 45, 3));
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 45, 10));
        app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 45, 10));
        let before = app
            .active_file_tab()
            .and_then(|file| file.selection_range())
            .expect("selection");

        app.on_mouse(mouse(MouseEventKind::ScrollDown, 45, 10));
        let file = app.active_file_tab().expect("file");
        assert_eq!(file.offset, 3);
        assert_eq!(file.selection_range(), Some(before));
    }
    // ---- command palette -------------------------------------------------

    fn press(app: &mut App, code: KeyCode) {
        app.on_key(KeyEvent::new(code, KeyModifiers::NONE))
            .expect("key");
    }

    fn type_text(app: &mut App, text: &str) {
        for ch in text.chars() {
            press(app, KeyCode::Char(ch));
        }
    }

    fn open_commands(app: &mut App) {
        app.on_key(KeyEvent::new(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ))
        .expect("key");
        press(app, KeyCode::Char('>'));
    }

    #[test]
    fn ctrl_p_opens_the_file_picker_and_enter_opens_the_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("alpha.txt"), "a\n").expect("file");
        std::fs::write(dir.path().join("beta.txt"), "b\n").expect("file");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
            .expect("key");
        let palette = app.palette.as_ref().expect("palette");
        assert_eq!(palette.mode, PaletteMode::Files);
        assert!(palette.hits.len() >= 2);

        type_text(&mut app, "beta");
        press(&mut app, KeyCode::Enter);

        assert!(app.palette.is_none());
        let path = app.active_file_tab().map(|file| file.path.clone());
        assert_eq!(path.as_deref(), Some("beta.txt"));
    }

    #[test]
    fn every_palette_entry_point_starts_on_file_search() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");

        for key in [
            KeyEvent::new(
                KeyCode::Char('p'),
                KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            ),
            KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE),
        ] {
            let mut app = plain_app(dir.path());
            app.on_key(key).expect("key");
            assert_eq!(
                app.palette.as_ref().map(|palette| palette.mode),
                Some(PaletteMode::Files)
            );
        }

        let mut app = plain_app(dir.path());
        app.hits.command_bar = Rect::new(20, 0, 40, 1);
        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 30, 0));
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Files)
        );
    }

    #[test]
    fn slash_commands_run_and_are_remembered() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        open_commands(&mut app);
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Commands)
        );

        type_text(&mut app, "/help");
        assert_eq!(app.palette.as_ref().expect("palette").hits.len(), 1);
        press(&mut app, KeyCode::Enter);

        assert!(app.palette.is_none());
        assert_eq!(app.overlay, Some(Overlay::Help));
        assert_eq!(app.recent_commands.first(), Some(&CommandId::Help));

        // The help overlay would swallow the shortcut, so dismiss it first.
        press(&mut app, KeyCode::Esc);
        open_commands(&mut app);
        assert_eq!(
            app.palette
                .as_ref()
                .and_then(|palette| palette.hits.first())
                .and_then(|hit| app.palette.as_ref()?.entries.get(hit.index))
                .map(Entry::label),
            Some("Help: Show Key Bindings")
        );
    }

    #[test]
    fn a_leading_slash_switches_to_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
            .expect("key");
        press(&mut app, KeyCode::Char('/'));
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Commands)
        );
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.query.text()),
            Some("/".to_string())
        );

        type_text(&mut app, "help");
        press(&mut app, KeyCode::Enter);
        assert_eq!(app.overlay, Some(Overlay::Help));
    }

    #[test]
    fn typing_greater_than_switches_between_files_and_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
            .expect("key");
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Files)
        );

        press(&mut app, KeyCode::Char('>'));
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Commands)
        );

        press(&mut app, KeyCode::Backspace);
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Files)
        );
    }

    #[test]
    fn selecting_the_command_suggestion_switches_to_commands() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        app.on_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL))
            .expect("key");
        let palette = app.palette.as_ref().expect("palette");
        assert_eq!(palette.mode, PaletteMode::Files);
        assert_eq!(
            palette.selected_entry().map(Entry::label),
            Some("> Type a command")
        );

        press(&mut app, KeyCode::Enter);
        let palette = app.palette.as_ref().expect("palette");
        assert_eq!(palette.mode, PaletteMode::Commands);
        assert!(palette.query.is_empty());
    }

    #[test]
    fn the_theme_command_lists_the_available_themes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        open_commands(&mut app);
        type_text(&mut app, "/theme");
        press(&mut app, KeyCode::Enter);

        let palette = app.palette.as_ref().expect("theme picker");
        assert_eq!(palette.mode, PaletteMode::Themes);
        assert_eq!(palette.hits.len(), ThemeKind::all().len());
        // The picker opens on the theme in use.
        assert_eq!(
            app.palette
                .as_ref()
                .and_then(|palette| palette.selected_entry())
                .map(Entry::shortcut),
            Some("current")
        );
    }

    #[test]
    fn the_theme_picker_previews_and_esc_restores() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        open_commands(&mut app);
        type_text(&mut app, "/theme");
        press(&mut app, KeyCode::Enter);

        let saved = app.config.theme;
        let before = app.theme.text;
        press(&mut app, KeyCode::Down);
        assert_ne!(app.theme.text, before, "the preview did not apply");
        assert_eq!(
            app.config.theme, saved,
            "a preview must not touch the config"
        );

        press(&mut app, KeyCode::Esc);
        assert!(app.palette.is_none());
        assert_eq!(app.theme.text, before, "esc did not restore the theme");
        assert_eq!(app.config.theme, saved);
    }

    #[test]
    fn filtering_the_theme_picker_previews_the_only_hit() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "a\n").expect("file");
        let mut app = plain_app(dir.path());

        open_commands(&mut app);
        type_text(&mut app, "/theme");
        press(&mut app, KeyCode::Enter);
        type_text(&mut app, "paper");

        assert_eq!(
            app.theme.editor_bg,
            Theme::for_name("ogee-paper").editor_bg,
            "the light theme should preview as soon as it is the only hit"
        );
        assert_eq!(app.config.theme.name(), "ayu");
    }

    #[test]
    fn go_to_line_moves_the_caret() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("lines.txt"), "one\ntwo\nthree\nfour\n").expect("file");
        let mut app = plain_app(dir.path());
        app.open_file_tab("lines.txt");
        assert!(app.active_file_tab().is_some());

        app.on_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL))
            .expect("key");
        assert_eq!(
            app.palette.as_ref().map(|palette| palette.mode),
            Some(PaletteMode::Lines)
        );

        type_text(&mut app, "3");
        press(&mut app, KeyCode::Enter);

        assert!(app.palette.is_none());
        let (line, column) = app.active_file_tab().expect("file").input.cursor_position();
        assert_eq!((line, column), (2, 0));
    }

    #[test]
    fn the_palette_hides_commands_that_cannot_run() {
        let dir = tempfile::tempdir().expect("tempdir");
        let app = plain_app(dir.path());

        assert!(app.command_available(CommandId::Help));
        assert!(app.command_available(CommandId::GoToFile));
        assert!(!app.command_available(CommandId::Save));
        assert!(!app.command_available(CommandId::CloseTab));
        assert!(!app.command_available(CommandId::Commit));
        assert!(!app.command_available(CommandId::DiscardAll));
    }

    #[test]
    fn escape_closes_the_palette_without_quitting() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = plain_app(dir.path());

        open_commands(&mut app);
        press(&mut app, KeyCode::Esc);

        assert!(app.palette.is_none());
        assert!(!app.should_quit);
    }
}

#[cfg(test)]
mod selection_tests {
    use super::*;
    use crate::git::diff::{DiffLine, Hunk, LineKind};

    fn line(kind: LineKind, text: &str, old_no: Option<u32>, new_no: Option<u32>) -> DiffLine {
        DiffLine {
            kind,
            text: text.to_string(),
            old_no,
            new_no,
        }
    }

    #[test]
    fn diff_copy_takes_only_the_selected_side_without_line_numbers() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 2,
                new_start: 1,
                new_count: 2,
                section: None,
                lines: vec![
                    line(LineKind::Context, "same", Some(1), Some(1)),
                    line(LineKind::Del, "old", Some(2), None),
                    line(LineKind::Add, "new", None, Some(2)),
                    line(LineKind::Context, "tail", Some(3), Some(3)),
                ],
            }],
            ..FileDiff::default()
        };

        let left = selected_diff_lines(&diff, DiffSide::Left, (0, 0), (0, 3));
        assert_eq!(left, vec!["same", "old", "tail"]);

        let right = selected_diff_lines(&diff, DiffSide::Right, (0, 0), (0, 3));
        assert_eq!(right, vec!["same", "new", "tail"]);
    }

    #[test]
    fn inline_copy_takes_every_selected_line_without_line_numbers() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 2,
                new_start: 1,
                new_count: 2,
                section: None,
                lines: vec![
                    line(LineKind::Context, "same", Some(1), Some(1)),
                    line(LineKind::Del, "old", Some(2), None),
                    line(LineKind::Add, "new", None, Some(2)),
                    line(LineKind::Context, "tail", Some(3), Some(3)),
                ],
            }],
            ..FileDiff::default()
        };

        assert_eq!(
            selected_inline_diff_lines(&diff, (0, 1), (0, 2)),
            vec!["old", "new"]
        );
    }

    fn git_command(dir: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@e"])
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn repo_app(dir: &Path) -> App {
        let repo = crate::git::Repo::discover(dir).expect("repo");
        let config = Config {
            watch: false,
            ..Config::default()
        };
        App::new(repo, config).expect("app")
    }

    #[test]
    fn switching_to_source_control_previews_the_selected_change() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "one\n").expect("write");
        git_command(dir.path(), &["init", "-q", "."]);
        git_command(dir.path(), &["add", "-A"]);
        git_command(dir.path(), &["commit", "-qm", "init"]);
        std::fs::write(dir.path().join("a.txt"), "two\n").expect("write");

        let mut app = repo_app(dir.path());
        app.set_activity(Activity::Git);

        assert_eq!(
            app.current().map(|(_, change)| change.path.as_str()),
            Some("a.txt")
        );
        let tab = app
            .active_tab
            .and_then(|index| app.tabs.get(index))
            .expect("a preview tab");
        assert!(matches!(&tab.kind, TabKind::Diff { path, .. } if path == "a.txt"));
        assert_eq!(
            app.diff.as_ref().map(|diff| diff.path.as_str()),
            Some("a.txt")
        );
    }

    fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// A repo-backed app with a synthetic 40-row side-by-side layout. The rows
    /// stand in for rendered diff rows so the drag mechanics can be exercised
    /// without drawing a terminal.
    fn diff_selection_app(dir: &Path) -> App {
        std::fs::write(dir.join("a.txt"), "one\n").expect("write");
        git_command(dir, &["init", "-q", "."]);
        git_command(dir, &["add", "-A"]);
        git_command(dir, &["commit", "-qm", "init"]);

        let mut app = repo_app(dir);
        app.hits.diff = Rect::new(40, 1, 60, 20);
        app.diff_view_height = 20;
        app.diff_render_rows = 40;
        app.diff_rows = (0..40)
            .map(|row| DiffRow::Line { hunk: 0, line: row })
            .collect();
        app.diff_side_rows = (0..40)
            .map(|row| {
                vec![
                    (0, 29, DiffSide::Left, 0, row),
                    (30, 29, DiffSide::Right, 0, row),
                ]
            })
            .collect();
        app
    }

    fn inline_selection_app(dir: &Path) -> App {
        let mut app = diff_selection_app(dir);
        app.side_by_side = false;
        app.diff_side_rows.clear();
        app.diff_inline_rows = (0..40).map(|row| Some((0, row))).collect();
        let content = app.hits.diff;
        app.hits.diff_lines = (0..content.height)
            .map(|row| {
                (
                    Rect::new(content.x, content.y + row, content.width, 1),
                    row as usize,
                )
            })
            .collect();
        app
    }

    #[test]
    fn dragging_in_the_inline_diff_scrolls_and_extends_the_selection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = inline_selection_app(dir.path());
        let bottom = app.hits.diff.y + app.hits.diff.height - 1;

        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 50, 1));
        assert!(app.selecting_diff_text);
        assert_eq!(app.diff_inline_text_anchor, Some((0, 0)));

        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 50, bottom));
        assert_eq!(app.diff_offset, 0);
        assert_eq!(app.diff_inline_text_cursor, Some((0, 19)));

        app.diff_drag_scrolled_at = Instant::now() - DRAG_SCROLL_INTERVAL;
        app.auto_scroll_diff_text_selection();

        assert_eq!(app.diff_offset, 1);
        assert_eq!(app.diff_inline_text_cursor, Some((0, 20)));

        app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 50, bottom));
        assert!(!app.selecting_diff_text);
        assert_eq!(app.diff_inline_text_selection(), Some(((0, 0), (0, 20))));
    }

    #[test]
    fn the_wheel_extends_the_inline_diff_selection_while_dragging() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = inline_selection_app(dir.path());

        app.on_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 50, 1));
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 50, 10));
        let before = app.diff_inline_text_selection().expect("selection").1;

        app.on_mouse(mouse(MouseEventKind::ScrollDown, 50, 10));

        assert_eq!(app.diff_offset, 3);
        assert!(app.selecting_diff_text);
        let after = app.diff_inline_text_selection().expect("selection").1;
        assert!(after > before);
    }

    #[test]
    fn dragging_at_the_bottom_edge_scrolls_and_extends_the_diff_selection() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = diff_selection_app(dir.path());

        app.start_diff_text_selection(0, 0, 0, DiffSide::Right, Position::new(75, 2));
        let bottom = app.hits.diff.y + app.hits.diff.height - 1;
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 75, bottom));

        // The pointer reaches the last visible row without scrolling yet.
        assert_eq!(app.diff_offset, 0);
        let (_, start, dragged) = app.diff_text_selection().expect("selection");
        assert_eq!(start, (0, 0));
        assert_eq!(dragged, (0, 19));

        // Holding the pointer at the edge scrolls and selects the next row.
        app.diff_drag_scrolled_at = Instant::now() - DRAG_SCROLL_INTERVAL;
        app.auto_scroll_diff_text_selection();

        assert_eq!(app.diff_offset, 1);
        let (_, _, scrolled) = app.diff_text_selection().expect("selection");
        assert!(scrolled.1 > dragged.1);

        app.on_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 75, bottom));
        assert!(!app.selecting_diff_text);
        assert_eq!(
            app.diff_text_selection(),
            Some((DiffSide::Right, start, scrolled))
        );
    }

    #[test]
    fn the_wheel_extends_the_diff_selection_while_dragging() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut app = diff_selection_app(dir.path());

        app.start_diff_text_selection(0, 0, 0, DiffSide::Right, Position::new(75, 2));
        app.on_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 75, 10));
        let (_, _, before) = app.diff_text_selection().expect("selection");

        app.on_mouse(mouse(MouseEventKind::ScrollDown, 75, 10));

        assert_eq!(app.diff_offset, 3);
        assert!(app.selecting_diff_text);
        let (_, _, after) = app.diff_text_selection().expect("selection");
        assert!(after.1 > before.1);
    }

    #[test]
    fn rendering_records_side_rows_beyond_the_viewport() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let dir = tempfile::tempdir().expect("tempdir");
        let before: String = (0..60).map(|line| format!("line {line}\n")).collect();
        let after: String = (0..60).map(|line| format!("changed {line}\n")).collect();
        std::fs::write(dir.path().join("a.txt"), before).expect("write");
        git_command(dir.path(), &["init", "-q", "."]);
        git_command(dir.path(), &["add", "-A"]);
        git_command(dir.path(), &["commit", "-qm", "init"]);
        std::fs::write(dir.path().join("a.txt"), after).expect("write");

        let mut app = repo_app(dir.path());
        app.config.diff_mode = crate::config::DiffMode::SideBySide;
        app.set_activity(Activity::Git);

        let mut terminal = Terminal::new(TestBackend::new(120, 20)).expect("terminal");
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");

        assert!(app.diff_view_height > 0);
        assert!(app.diff_side_rows.len() > app.diff_view_height);
        assert!(app.diff_side_rows.iter().any(|row| !row.is_empty()));
        assert!(app.diff_inline_rows.len() > app.diff_view_height);

        app.config.diff_mode = crate::config::DiffMode::Inline;
        terminal
            .draw(|frame| crate::ui::draw(frame, &mut app))
            .expect("draw");

        assert!(!app.side_by_side);
        assert!(app.diff_inline_rows.len() > app.diff_view_height);
        assert!(app.diff_inline_rows.iter().any(|row| row.is_some()));
    }
}
