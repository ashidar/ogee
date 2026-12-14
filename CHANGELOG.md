# Changelog

All notable changes to ongit are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[semantic versioning](https://semver.org/). Entries before 1.0.0 summarise the
user-facing changes in the Git history.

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

- ongit now starts in the Explorer instead of the Source Control view.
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

[1.2.2]: https://github.com/ashidar/ongit/compare/v1.2.1...v1.2.2
[1.2.1]: https://github.com/ashidar/ongit/compare/v1.2.0...v1.2.1
[1.2.0]: https://github.com/ashidar/ongit/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/ashidar/ongit/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/ashidar/ongit/compare/v0.5.0...v1.0.0
[0.5.0]: https://github.com/ashidar/ongit/compare/v0.4.0...v0.5.0
