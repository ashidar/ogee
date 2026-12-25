# Changelog

All notable changes to ogee are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/). Entries before 1.0.0 summarise the
user-facing changes in the Git history.

## [Unreleased]

## [2.6.1] - 2026-12-26

### Changed

- The crate description, README opening lines and GitHub repository metadata
  now describe ogee as a keyboard-driven Git TUI, so it is easier to find when
  searching for terminal Git clients.
- GitHub release notes are generated from the matching `CHANGELOG.md` section
  instead of only linking the full changelog.

## [2.6.0] - 2026-12-25

### Added

- Activity bar icons can be shown or hidden individually through the
  `show_explorer`, `show_source_control`, `show_search` and `show_terminal`
  configuration options, the gear checklist at the bottom of the activity bar
  and the palette's `View: Toggle ... Icon` commands. When all four icons are
  hidden the bar collapses and gives its columns back to the sidebar.
- Opening a file from the Search activity highlights every occurrence of the
  query in the file, with the opened hit emphasised and the current search's
  case, whole-word and regex options applied. Highlights only tint the
  background so syntax colours stay intact, and they clear when the file is
  edited. Search highlight colours across ported themes were adjusted for
  contrast.
- `Ctrl+Z` undoes text edits and `Ctrl+Shift+Z` / `Ctrl+Y` redoes them in the
  file editor, commit message, search and find fields, rename prompt and
  palette. Consecutive typing, backspaces and deletes are grouped into one
  undo step, and the cursor position is restored.
- `Ctrl+V` pastes clipboard text into the file editor and the same text inputs.
  Pasted text is inserted as one undo step, with line endings normalised and
  control characters removed.
- A context-sensitive, right-aligned footer bar shows the shortcuts available
  in the current mode, clipping lower-priority hints on narrow terminals. File
  toolbar hints that duplicated the footer were removed.
- Hovering the Repositories, Changes or Graph headers in Source Control now
  highlights the header like Explorer rows.

### Fixed

- Toast notifications such as "Saved" are shown one row above the footer so
  they no longer cover its hints.

## [2.5.0] - 2026-12-25

### Added

- Animated GIF previews now play their frames at their recorded delays, and
  stream frames on demand so large GIFs open without decoding everything into
  memory first.
- Image previews use the terminal's Kitty graphics, iTerm2 inline image or
  Sixel protocol when available, rendering at the terminal's pixel resolution
  instead of the blurrier half-block grid. Terminals without a graphics
  protocol keep the upper-half block fallback.

### Fixed

- Opening an image after a text file no longer overlays the text file on top of
  the image preview, and animated GIF frames swap without flickering.

## [2.4.0] - 2026-12-25

### Added

- An integrated **Terminal** activity on the left bar. It runs `$SHELL` in the
  repository root, keeps the shell alive while switching activities, supports
  scrollback, resizing, bracketed paste and ANSI colours, and toggles with
  `` Ctrl+` `` or `F12`. `Ctrl+Shift+E/F/G` leave it for the other activities,
  and `Ctrl+Q` (or `Ctrl+Shift+Q`) quits from inside it. The terminal lives in the main pane
  beside a status sidebar, with a header strip and one-cell outer frame that
  keep the same gray colour as the editor tab bar and sidebar.
- The command palette gains `View: Terminal` (`/terminal`), and the activity
  bar has a fourth Terminal icon.
- Two hand-written themes: **Ogee**, the ink-and-cream palette from the icon
  with a verdigris accent, and **Ogee Paper**, its light counterpart.

### Changed

- The demo GIF and the README screenshots were re-recorded with the integrated
  terminal in the activity bar. The GIF now shows the command palette first,
  previewing and keeping a colour theme through `/theme` before opening and
  editing `src/checkout.rs`.
- The palette now opens on file search from every entry point (clicking the
  field, `ctrl+p`, `ctrl+shift+p` and `F1`), and typing `>` switches to the
  command list. The empty file list leads with a `> Type a command` suggestion
  that switches to commands when chosen. The prompt shows the search icon for
  files and reserves `>` for commands, with `◐` for themes and `↦` for go to
  line.
- Ayu is now the default theme. The hand-written Ogee and Ogee Paper themes are
  available as alternatives, `dark` remains the VS Code-style palette, and
  `theme = "og"` is accepted as an alias for `ogee`. Configurations that already
  name a theme keep it.
- The command field shows accent rails down its sides and an accent mode name
  while the palette is open, so the focused input stands out from the idle hint.
  Hovering the idle field previews the same treatment, so it reads as a button
  before it is clicked.

### Fixed

- The Source Control activity badge now draws the change count as a text pill
  in Nerd Font mode as well. The previous circled-digit glyphs live in a
  supplementary Unicode plane and appeared as garbled characters in some
  terminals and terminal recorders.

## [2.3.1] - 2026-12-24

### Changed

- The demo GIF and the README screenshots were re-recorded with the command
  field in the top row. The recordings now open `src/checkout.rs` through the
  palette instead of stepping through the tree, so they no longer depend on the
  scratch repository's contents.

## [2.3.0] - 2026-12-24

### Added

- The command palette's input is now a centred field in the top row of the
  window, always visible: it shows the query while a list is open and the
  shortcuts otherwise, carries the mode name on the right, and opens the command
  list when clicked. The result list dropped below it, so the input no longer
  moves between opening and typing.

## [2.2.0] - 2026-12-24

### Added

- The colour theme picker previews the theme under the cursor as you move
  through the list; `Enter` keeps it and `Esc` goes back to the saved one. The
  configuration is only written on `Enter`.

## [2.1.0] - 2026-12-23

### Added

- 34 colour themes ported from opencode's built-in set (`tokyonight`,
  `catppuccin`, `gruvbox`, `dracula`, `nord`, `solarized`, `kanagawa`,
  `rosepine`, `one-dark`, `github`, `opencode`, `opencode-classic` and the
  rest). `Preferences: Color Theme` lists them with the active one marked,
  `theme = "<name>"` selects one from the configuration file, and an unknown
  name is rejected while parsing. `scripts/gen-themes.py` regenerates the table
  from opencode's `themes.json`.
- A command palette. `ctrl+shift+p` or `F1` lists every command that applies to
  the current view with VS Code-style titles (`View: Toggle Word Wrap`), the key
  that runs it directly, and a short `/alias` such as `/help` or `/theme`.
  `ctrl+p` opens the same box as a fuzzy file picker, `>` (or a leading `/`)
  switches the file list to commands, and `ctrl+g` jumps to a line in the active
  file.
- `Preferences: Color Theme` picks a palette from a list and saves it,
  `Preferences: Open User Settings` opens `config.toml` in the editor, and
  `Preferences: Reload Settings` applies hand edits without a restart.
- `File: Close Tab`, `View: Next Tab` / `Previous Tab` and `File: Save All` are
  reachable from the palette.

## [2.0.0] - 2026-12-23

### Changed

- The project is renamed from `ongit` to `ogee`. The command is still `og`. The
  crate, repository, Homebrew formula and release assets use the new name, so
  `cargo install ogee` and `brew install ashidar/tap/ogee` replace the old
  commands.
- The configuration moved to `$XDG_CONFIG_HOME/ogee/config.toml`
  (`~/.config/ogee/config.toml`). A file at the pre-2.0 `ongit` path is still
  read, and the next save from the UI writes the new path. `ONGIT_TRASH_DIR`
  became `OGEE_TRASH_DIR`.

### Added

- The project has an icon (`docs/icon.png`) for the GitHub avatar and
  packaging.

## [1.4.0] - 2026-12-19

### Added

- Partial text selection works in the inline diff layout as well as
  side-by-side. Drag across diff lines and `Ctrl+C` copies them without line
  numbers.
- Dragging a diff selection to the top or bottom edge scrolls the view while
  the pointer rests there, and the wheel extends the selection, matching the
  file editor. In the inline layout the line numbers stay out of the selection.

## [1.3.0] - 2026-12-17

### Added

- `Ctrl+F` with the caret in an open file searches that file's in-memory
  buffer, including unsaved edits and text outside the visible screen.
  `Enter`/`Shift+Enter` cycle through matches and `Esc` closes the find bar.
  Project-wide search remains on `Ctrl+Shift+F`.

## [1.2.4] - 2026-12-16

### Fixed

- Dragging a text selection to the top or bottom edge of the file editor
  scrolls the view while the pointer rests there, and the wheel extends the
  selection under the pointer instead of leaving it behind.
- Files opened from the Explorer start at the top instead of scrolled to the
  last screenful.

## [1.2.3] - 2026-12-14

### Fixed

- Git commands treat file names literally. Names containing `*`, `?` or `[` no
  longer stage or discard other files that match the pattern, and a name
  starting with `:` is no longer read as pathspec magic.
- Partial staging, unstaging and discarding work for file names with non-ASCII
  characters, quotes or backslashes; git C-quotes those paths in diff headers
  and the parser decoded them incorrectly.
- Selecting some lines of a file without a trailing newline stages the whole
  hunk instead of writing concatenated lines to the index.
- Unstaging a rename also removes the staged deletion of the original path.
- "Unstage all" works before the first commit (`git rm` has no `--recursive`
  option; `-r` is the right one).
- Moving an untracked file to the Trash copies it when the Trash is on another
  file system, instead of deleting it outright.
- Search and Replace skip symbolic links, so they cannot read or rewrite files
  outside the repository.
- The editor renders tab indentation and puts the caret on the right cell in
  tab-indented files.
- A TOML table header indented with full-width spaces no longer makes the
  highlighter panic.
- Confirmation dialogs are sized to their contents, so their key hint is
  visible on a short terminal, and they block mouse clicks behind them.
- Help and the git command log can be scrolled to the end on a narrow terminal.
- Regex searches that match at a line start or on an empty line (`^`, `\b`,
  `^\s*$`) report their matches instead of "no results".
- Committing keeps the list cursor on the diff that is on screen, so `d` and
  `space` no longer act on a different file.
- Control and Alt chords no longer fall through to the plain-letter shortcuts;
  `Ctrl+P` used to start a pull.
- Switching to Source Control previews the selected change, without taking the
  pane from an open editor tab.
- Case-insensitive literal searches fold case the same way as regular
  expressions (final sigma, the Kelvin sign), and regex matches on long lines
  jump to the right column.
- The mouse wheel scrolls a file while it is being edited, and a wide character
  in a one-column side-by-side pane no longer shifts the divider.
- The Homebrew tap update passes its token through an HTTP header instead of
  the clone URL, so it cannot leak into the workflow log.
- Merge commits show their patch, diffed against the first parent.
- `rust-version` is 1.88, which the code has required since it started using
  let chains.

## [1.2.2] - 2026-12-14

### Fixed

- `og` exits and restores the terminal when the terminal disappears (a closed
  pty master or a dropped SSH session) instead of spinning on one CPU core
  forever inside crossterm's event reader. `SIGHUP` is handled even when it was
  inherited as ignored, and a watchdog covers hangups that never send a signal.

## [1.2.1] - 2026-12-13

### Added

- Image files (PNG, JPEG, GIF, WebP, BMP, ICO and TIFF) open in a read-only
  preview that is scaled to fit and drawn with half-block characters, so no
  terminal graphics protocol is required. The toolbar shows the source
  dimensions.
- In the Explorer, `→` / `l` expands the selected folder one level and steps
  into it when it is already open, while `←` / `h` collapses it or moves back
  to the parent folder.

## [1.2.0] - 2026-12-13

### Added

- A **Search** activity that finds text across the working tree, groups
  matches by file and opens a match at its line. It supports case-sensitive
  matching, whole-word matching, regular expressions, comma-separated
  include/exclude globs and replacing every match, with unsaved editor tabs
  skipped. The search box grows with wrapped query text up to ten lines, and
  Match Case, Match Whole Word, Use Regular Expression, Replace and the file
  filters are revealed from a `☰` menu inside the search box.
- `Ctrl+Shift+E`, `Ctrl+Shift+F` and `Ctrl+Shift+G` switch between the
  Explorer, Search and Source Control activities from the keyboard.

### Changed

- The commit message and search inputs stay compact as simple gray fields while
  unfocused and reveal a blue border when focused, without moving their
  contents.

## [1.1.0] - 2026-12-13

### Added

- Explorer rows reveal actions on hover: expand or collapse a folder's whole
  subtree, copy the name, rename, or move files and folders to the Trash.
  Renames keep open tabs on the new path.
- Explorer files show an extension-specific language icon, falling back to a
  plain file icon; `icons = "unicode"` uses a generic document glyph.

## [1.0.0] - 2026-12-12

### Added

- A working-tree **Explorer** activity with an expandable file tree, editor
  tabs and in-place file editing.
- Editor tabs shared with diffs; open files can be edited, saved with
  `Ctrl+S`, and are checked before quitting.
- Built-in syntax highlighting for Rust, Markdown, TOML, JSON, YAML, Python,
  JavaScript/TypeScript, shell scripts, C/C++ and Go, with logical line numbers.
- Text selection and copying in the file viewer, and line selection, copying
  and editing in side-by-side diffs.
- Click-to-place caret in the file viewer, with `Shift` and the arrow keys
  extending the selection.
- A change-count badge on the Source Control activity icon.
- Support for opening plain directories that are not Git repositories; the
  Explorer and editor keep working while Source Control and Graph show a
  notice.

### Changed

- ogee now starts in the Explorer instead of the Source Control view.
- The activity bar uses refreshed Nerd Font icons and the panel dividers are
  drawn as thin hairlines.
- The Explorer background matches the Source Control sidebar.

## [0.5.0] - 2026-12-12

### Added

- Per-file stage and discard actions on hover in the Changes list.

### Changed

- Removed the persistent status bar in favour of the compact toolbar and toast
  messages.

Earlier releases are available from the Git tags and the GitHub releases page.

[2.6.1]: https://github.com/ashidar/ogee/compare/v2.6.0...v2.6.1
[2.6.0]: https://github.com/ashidar/ogee/compare/v2.5.0...v2.6.0
[2.5.0]: https://github.com/ashidar/ogee/compare/v2.4.0...v2.5.0
[2.4.0]: https://github.com/ashidar/ogee/compare/v2.3.1...v2.4.0
[2.3.1]: https://github.com/ashidar/ogee/compare/v2.3.0...v2.3.1
[2.3.0]: https://github.com/ashidar/ogee/compare/v2.2.0...v2.3.0
[2.2.0]: https://github.com/ashidar/ogee/compare/v2.1.0...v2.2.0
[2.1.0]: https://github.com/ashidar/ogee/compare/v2.0.0...v2.1.0
[2.0.0]: https://github.com/ashidar/ogee/compare/v1.4.0...v2.0.0
[1.4.0]: https://github.com/ashidar/ogee/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/ashidar/ogee/compare/v1.2.4...v1.3.0
[1.2.4]: https://github.com/ashidar/ogee/compare/v1.2.3...v1.2.4
[1.2.3]: https://github.com/ashidar/ogee/compare/v1.2.2...v1.2.3
[1.2.2]: https://github.com/ashidar/ogee/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/ashidar/ogee/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/ashidar/ogee/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/ashidar/ogee/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/ashidar/ogee/compare/v0.5.0...v1.0.0
[0.5.0]: https://github.com/ashidar/ogee/compare/v0.4.0...v0.5.0
