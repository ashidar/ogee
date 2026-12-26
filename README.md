English | [日本語](README.ja.md)

# ogee

A keyboard-driven Git TUI and terminal workspace for browsing files, editing
them in place, reviewing diffs, staging and committing.

![ogee demo](docs/demo.gif)

ogee opens your working tree as a file manager, lets you edit files in place,
and keeps a VS Code-style Source Control view beside them — without leaving the
keyboard. The command is `og`, and the command field in the top row runs
everything else: `ctrl+p`, `ctrl+shift+p` and `F1` open the file picker, typing
`>` switches to the command list with their keys, and `ctrl+g` jumps to a line.
(Before 2.0 the project was called `ongit`; the command has always been `og`.)

- **Command palette** — a command field in the top row: fuzzy file search, every
  action with its shortcut, a line jump, and colour themes with live preview.
- **Explorer / file manager** — browse the tree, open tabs, and move around the
  working tree.
- **Search** — find text across the working tree with include/exclude globs and
  replace every match.
- **Terminal** — an integrated shell in the repository root, with scrollback,
  resizing, ANSI colours and bracketed paste.
- **Editor** — edit and save files in place, with syntax highlighting, line
  numbers and read-only previews for images.
- **Source Control** — review changes, read diffs, stage files, hunks or lines,
  and commit.

Version 2.6.1 (macOS and Linux). The Source Control view is split into
**Repositories**, **Changes** and **Graph** sections like modern editors.
Reading status and diffs, inline and side-by-side diff views with line wrapping
and an adjustable split, per-file stage/discard hover actions, file/hunk/line
staging, unstaging, discarding, committing with hooks, browsing commit history,
fetch / pull / push, an Explorer with editor tabs, in-place file editing,
project-wide search with replace, an integrated terminal, a command palette with
fuzzy file search and colour themes, and syntax highlighting are implemented. Branch management, stashes, rebases and
conflict resolution are not implemented, and neither are file history or blame.

## Install

macOS, through the project's Homebrew tap:

```sh
brew install ashidar/tap/ogee
```

Any platform with Rust 1.88 or newer:

```sh
cargo install ogee
```

- Releases: <https://github.com/ashidar/ogee/releases>
- Tap: <https://github.com/ashidar/homebrew-tap>
- crates.io: <https://crates.io/crates/ogee>
- Changelog: [CHANGELOG.md](CHANGELOG.md)

Every release ships a universal (Apple Silicon + Intel) tarball and a
ready-to-use formula. Without the tap you can download
`ogee-v<version>-universal-apple-darwin.tar.gz` and `ogee.rb` from the
release, then:

```sh
brew install --formula ./ogee.rb
```

Update with `brew upgrade ogee`.

On Linux, download the static
`ogee-v<version>-x86_64-unknown-linux-musl.tar.gz` from the release, extract
it, and place the binary somewhere on your `PATH`.

From a checkout:

```sh
cargo install --path .
```

### Upgrading from ongit

The project was called `ongit` before 2.0; the command has always been `og`. The
configuration moves to `~/.config/ogee/config.toml` by itself, because a file at
the old `~/.config/ongit/config.toml` is read until the UI saves the new one.

Homebrew:

```sh
brew uninstall ongit
brew install ashidar/tap/ogee
```

If `brew uninstall ongit` reports "No available formula", run `brew update`
first: the tap keeps the old name as a disabled formula so it can still be
uninstalled. Homebrew's `git` is only a dependency of the old formula, so it can
be removed along with it — installing `ogee` puts it back.

Cargo:

```sh
cargo uninstall ongit
cargo install ogee
```

Uninstall first: both crates ship a binary called `og`, and `cargo install`
refuses to overwrite one that belongs to another crate.

## Usage

```sh
og            # open the repository containing the current directory
og ~/src/app  # or a specific path
```

`og` also opens a plain directory that is not a git repository: the Explorer
and file editor work normally, while Source Control and Graph stay empty and
show a "not a git repository" notice. The Explorer is the default activity, so
opening a folder starts in the file tree.

### Keys

**Explorer**

| Key | Action |
| --- | --- |
| `j` / `k` | move through the file tree |
| `g` / `G`, `Home` / `End` | first / last |
| `h` / `l`, `←` / `→` | collapse a folder / expand it one level; `→` on an open folder steps into it, `←` on a file moves to its parent folder |
| `enter`, `space` | open the selected file or toggle a folder |
| hover a row | show ⊞ expand-all / ⊟ collapse-all (folders), ⧉ copy name, ✎ rename and ✕ delete icons |
| `tab` | switch between the file tree / change list and the editor |

**Search**

| Key | Action |
| --- | --- |
| `tab` | cycle the visible fields (query → replacement → files to include → files to exclude) |
| `enter` | run the search, or replace all from the replacement field |
| `esc` | leave the input and focus the results |
| `/` | focus the query again |
| `j` / `k`, `↑` / `↓` | move through files and matches |
| `h` / `l`, `←` / `→` | collapse / expand a file group |
| `enter`, `space` | expand a file group / open a match in the editor |
| `ctrl+h` | show or hide the replacement field |
| `ctrl+shift+h` | show or hide files to include / exclude |
| `alt+c` | toggle case-sensitive matching |
| `ctrl+enter` | replace all matches |

**Terminal**

| Key | Action |
| --- | --- |
| `` Ctrl+` ``, `F12` | open or close the Terminal activity |
| `ctrl+shift+e` / `ctrl+shift+f` / `ctrl+shift+g` | leave the terminal for Explorer / Search / Source Control |
| `ctrl+shift+p`, `F1` | open the command palette |
| `ctrl+q`, `ctrl+shift+q` | quit ogee while the terminal has focus |
| mouse wheel | scroll terminal history |
| `enter` | restart the shell after it exits |

**Editor**

| Key | Action |
| --- | --- |
| `enter` | resume editing an open file |
| `esc` | leave file editing and return to view mode |
| `shift+arrows` | extend a text selection |
| `ctrl+f` | find in the active file's buffer, including unsaved edits |
| `enter` / `shift+enter` | while finding: next / previous match |
| `ctrl+s` | save the active file |
| `ctrl+z` / `ctrl+shift+z`, `ctrl+y` | undo / redo the last edit |
| `ctrl+c` | copy the selection, or force quit when there is none |
| `ctrl+v` | paste clipboard text at the caret |
| `tab` | switch between the file tree / change list and the editor |

**Source Control and diffs**

| Key | Action |
| --- | --- |
| `j` / `k`, `↑` / `↓` | move the selection or the diff cursor |
| `g` / `G`, `Home` / `End` | first / last |
| `PgUp` / `PgDn` | page |
| `h` / `l`, `←` / `→` | focus the sidebar / diff |
| `space` | stage / unstage the file, hunk or selected lines |
| `v` | start a line-range selection in the diff |
| `t` | toggle inline / side-by-side diff |
| `w` | toggle line wrapping |
| `[` / `]` | adjust the side-by-side split |
| `d` / `D` | discard the file / all working-tree changes (asks first) |
| `s` / `u` | stage all / unstage all |
| `c` / `A` | write a commit message / amend HEAD |
| `m` | section menu (show/hide Repositories, Changes, Graph) |
| `tab` | changes → graph → diff → commit message |
| `enter` | open the selected file, resume editing, or commit while editing the message |
| `alt+enter` | newline in the commit message |
| `↑` / `↓` | move between message lines while editing |
| `esc` | leave the commit message / return to the list |

**Command palette**

The top row of the window holds an always-visible command field, centred like
VS Code's command centre: it shows the query while a list is open and the
shortcuts otherwise, and clicking it opens the file picker. Typing `>` at the
start of an empty query switches to the command list, and the empty file list
also leads with a `> Type a command` suggestion that switches when chosen.
While a list is open the
field marks itself as focused with accent rails down its sides and the mode
name in the accent colour; hovering the idle field previews the same treatment,
so it reads as a button before it is clicked. Each mode has its own prompt
glyph: the search icon for files, `>` only for commands, `◐` for themes and `↦`
for go to line.

| Key | Action |
| --- | --- |
| `ctrl+p`, `ctrl+shift+p`, `F1` | go to file: fuzzy search over the working tree; type `>` to switch to the command list |
| `ctrl+g` | go to line in the active file |
| `↑` / `↓`, `PgUp` / `PgDn` | move through the results |
| `enter` | open the file / run the command |
| `esc` | close the palette |

Every command also has a short `/alias` (`/help`, `/theme`, `/save`, …). Typing `/`
filters by alias and falls back to the VS Code-style title, so `/word wrap` works
too. Commands that do not apply to the current view are left out of the list.

**Global**

| Key | Action |
| --- | --- |
| `ctrl+shift+e` / `ctrl+shift+f` / `ctrl+shift+g` | Explorer / Search / Source Control |
| `` Ctrl+` ``, `F12` | Terminal |
| `f` / `p` / `P` | fetch / pull / push |
| `r` | refresh |
| `L` | git command log |
| `?` | help |
| `q`, `Ctrl+Q` | quit, asking to save unsaved files |
| `Ctrl+C` | copy a selection when one is active, otherwise force quit |

## Explorer / file manager

The activity bar on the far left switches between the working-tree Explorer,
Source Control, Search and Terminal. It uses Nerd Font icons by default and
falls back to plain Unicode when `icons = "unicode"` is set in the
configuration. The Source Control icon shows the total number of staged and
unstaged files as a small badge.

The Explorer lists tracked and untracked files (respecting `.gitignore` in a git
repository); click a folder to expand or collapse it and a file to open it in a
tab. Each file shows a language icon chosen from its extension (falling back to
a plain file icon); with `icons = "unicode"` the tree uses a generic document
glyph instead. Hovering over a row reveals its actions on the right: folders
show expand-all, collapse-all, copy-name, rename and delete, while files show
copy-name, rename and delete. Deletes move the entry to the Trash, and a rename
keeps open tabs pointing at the new path. A plain directory is read from disk
directly, so the same tree and editor work without a repository.

![Working-tree Explorer and file editor](docs/screenshot-explorer.png)

Diffs and files share the tab bar at the top of the editor; click a tab to
switch and `×` to close it. Because both the Explorer and the change list use
the same tab bar, opening a diff and opening a file feel like the same
operation.

## Search

The Search activity finds literal text across tracked and untracked files
(respecting `.gitignore`), groups matches by file and shows the matching line
with the query highlighted. Results update as you type after a short pause;
`Enter` runs the search immediately and moves the focus to the results. Open a
match with `Enter` or a click to jump to that file and line in the editor.

The search box stays compact as a simple gray field and grows as the query
wraps, up to ten lines. It reveals a full blue border while it has focus
without moving the text. The `☰` button at the right end of the box opens a
menu with **Match Case**, **Match Whole Word**, **Use Regular Expression**,
**Replace**, **files to include** and **files to exclude**. The match options
toggle matching behaviour; the field items show or hide their input, and
checkmarks mark the enabled or visible ones. `Ctrl+H` toggles Replace and
`Ctrl+Shift+H` toggles both filters. Regular expressions use Rust's `regex`
syntax (look-around and backreferences are not supported).
The filter fields accept comma-separated globs. `*` and `?` stay within one path
segment, `**` crosses directories, and a pattern without a slash matches a file
name or any directory segment, so `*.rs`, `src/**/*.rs`, `**/target/**` and
`node_modules` all work as expected.

`Replace All` (or `Ctrl+Enter` in the replacement field) replaces every match in
the results. Files with unsaved editor tabs are skipped and reported in the
toast; everything else is written to disk and the search refreshes. Binary
files, non-UTF-8 files, symbolic links and files larger than 2 MiB are skipped,
and very large result sets are capped so the UI stays responsive.

## Terminal

The Terminal activity opens your shell (`$SHELL`, falling back to `/bin/sh`) in
the repository root in the main pane, beside a sidebar with the shell status,
working directory and key hints. The sidebar, header strip and one-cell outer
frame keep the same gray colours as the other activities. The shell keeps
running while you browse files, review diffs or search, and comes back where
you left it. It supports ANSI colours, full-screen applications,
scrollback with the mouse wheel, resizing with the window, and bracketed paste
for pasted text. When the shell exits, press `Enter` to start a new one.

While the terminal has focus, keys such as `Ctrl+C`, `Ctrl+P`, `q` and `Esc` go
to the shell. Use `` Ctrl+` `` (or `F12` in terminals that cannot distinguish
`` Ctrl+` ``) to leave, or `Ctrl+Shift+E/F/G` to jump to another activity.
`Ctrl+Shift+P` / `F1` open the palette and `Ctrl+Q` (or `Ctrl+Shift+Q`) quits
ogee. There is one session for now; mouse reporting for terminal applications
and text selection inside the terminal are not implemented yet.

## Editor

Files opened from the Explorer are editable: they open in edit mode, `Ctrl+S`
saves, `Ctrl+Z` undoes edits (with `Ctrl+Shift+Z` / `Ctrl+Y` to redo), `Esc`
switches to view mode, and `Enter` returns to editing. `Ctrl+V` pastes clipboard
text at the caret. Undo and paste are also available in the commit message,
search/find fields, rename prompt and palette. With the
caret in the file, `Ctrl+F` opens a find bar that searches the whole in-memory
buffer (including unsaved edits and text outside the current screen); `Enter`
and `Shift+Enter` move between matches and `Esc` closes the bar. The
project-wide Search activity stays on `Ctrl+Shift+F`. Clicking in
the body places the caret under the pointer and starts editing there; drag with
the mouse or hold Shift and use the arrows to select text, then `Ctrl+C` copies
it. Dragging to the top or bottom edge scrolls the view while the pointer rests
there, and the wheel keeps extending the selection under the pointer. Copying
goes through the platform helper (`pbcopy`, `wl-copy`, `xclip` or
`xsel`) and falls back to the OSC 52 escape sequence. Quitting with unsaved
files asks whether to save or discard them.

Open files are syntax-highlighted for Rust, Markdown, TOML, JSON, YAML, Python,
JavaScript/TypeScript, shell scripts, C/C++ and Go, with logical line numbers in
a gutter next to the text. Files larger than 256 KiB are shown as plain text so
editing stays responsive, and files larger than 2 MiB are not opened.

Image files (PNG, JPEG, GIF, WebP, BMP, ICO and TIFF) open as a read-only
preview instead of the text editor. In terminals that support the Kitty
graphics protocol, iTerm2 inline images or Sixel (such as Ghostty, Kitty, WezTerm
and iTerm2), the picture is rendered at the terminal's pixel resolution and
scaled to fit. Other terminals fall back to upper-half block characters, so
previews still work in any truecolor terminal without a graphics protocol.
Animated GIFs play at their recorded frame delays, and the toolbar shows the
source dimensions and frame count.

Selecting a line in a diff and pressing `Enter` opens the working-tree file at
that line, so reviewing a change and fixing it are one step apart.

## Source Control

The Source Control view is split into **Repositories**, **Changes** and
**Graph**, with the commit input at the top of Changes. It keeps the editor
workflow in one window: review a diff, stage part of it, write a message and
commit without switching context.

### Changes and diffs

Collapsed regions between hunks are shown as `⋯ N lines hidden` rows; click one
to load more context around that area. A two-column overview ruler on the right
edge maps deletions (left) and additions (right) across the whole file, and a
grey thumb shows the range currently visible in the diff pane. The ruler is
not just decoration: it tells you how much of a long file the current hunk
covers before you review it.

![Source Control changes and diff](docs/screenshot-changes.png)

Per-file stage and discard actions appear when a change is hovered. A diff can
be read inline or side-by-side; both layouts are rendered from the same per-file
diff, so staging and discarding work in either one. See the key table above for
`t`, `w`, `[` and `]`.

Clicking the message box lets you type, and the commit area uses an underlined
message field that grows from one to ten lines as you type (`Alt+Enter` inserts
a newline), with a compact `✓` / `▾` split button underneath. The field reveals
a blue border while editing without moving the message. ogee places the terminal's real cursor in the field
while editing, so IME composition (including Japanese input) appears inside the
input box. The scroll wheel moves through the list and the diff. (Terminal text
selection usually still works with the terminal's modifier key, e.g. Option on
macOS.)

Untracked files are shown as all-added hunks. Discarding an untracked file
moves it to the Trash instead of deleting it outright, on macOS and on Linux
(freedesktop.org trash).

### Graph

The **Graph** section shows `git log --graph` for all refs. Move through it with
`j` / `k` (or the wheel) and the selected commit's message and patch appear in
the main pane. `tab` jumps between the graph and the diff.

![Source Control Graph](docs/screenshot-graph.png)

### Fetch, pull and push

`f`, `p` and `P` run fetch, pull and push without leaving the UI. They run in
the background, so a slow network keeps the interface responsive; progress and
the result appear in a small toast at the bottom-right (press `L` for git's full
output). Pull and push use the current branch's configured upstream. Network
commands never prompt: if authentication is missing they fail with git's message
instead of freezing the terminal.

## Configuration

`$XDG_CONFIG_HOME/ogee/config.toml` (or `~/.config/ogee/config.toml`):

```toml
watch = true
refresh_debounce_ms = 300
context_lines = 3
theme = "ayu"               # any name from the theme picker, or "terminal"
icons = "nerd"              # or "unicode" without a patched font
diff_mode = "auto"          # auto, inline, side-by-side
wrap = true                 # wrap long diff lines in both layouts
side_by_side_split = 50     # left pane percentage (10-90)
sidebar_width = 36          # optional; omitted means responsive
show_repositories = true
show_changes = true
show_graph = true
show_explorer = true
show_source_control = true
show_search = true
show_terminal = true
```

`show_explorer`, `show_source_control`, `show_search` and `show_terminal` control
the activity bar icons. They can also be toggled from the gear button at the
bottom of the activity bar or with the `View: Toggle ... Icon` palette commands;
if all four are hidden the bar collapses.

`watch` refreshes the status and diff automatically when files change;
`refresh_debounce_ms` controls how long ogee waits after the last filesystem
event. Set `watch = false` when working over a slow or network filesystem.

`theme` takes any name the picker lists. `ayu` is the default: a port of Ike
Kurghinyan's warm amber theme. `ogee` and `ogee-paper` are hand-written
ink-and-cream palettes, and `dark` is the VS Code-style palette ogee used to
ship with (`vscode` still works). `terminal` inherits your terminal's own 16
colours; the rest are ports of opencode's built-in themes: `aura`, `carbonfox`,
`catppuccin` (plus `catppuccin-frappe` and `catppuccin-macchiato`), `cobalt2`,
`cursor`, `dracula`, `everforest`, `flexoki`, `github`, `gruvbox`, `kanagawa`,
`lucent-orng`, `material`, `matrix`, `mercury`, `monokai`, `nightowl`, `nord`,
`one-dark`, `opencode`, `opencode-classic`, `orng`, `osaka-jade`, `palenight`,
`rosepine`, `solarized`, `synthwave84`, `tokyonight`, `vercel`, `vesper` and
`zenburn`. An unknown name is rejected when the file is parsed. `/theme` opens
the picker: `↑` / `↓` preview the theme under the cursor, `Enter` keeps it and
`Esc` goes back to the saved one. Nothing is written until `Enter`.

Changing the sidebar width, the side-by-side split, the section menu, the `t`
diff layout or the `w` line-wrapping setting writes these values back to the
same file, so the layout is restored on the next start. The file is rewritten
atomically; ogee's own UI changes replace the file (hand-written comments are
not preserved).

`diff_mode = "auto"` uses side-by-side when the diff pane is at least 70
columns wide and inline otherwise. Pressing `t` switches at runtime. Long lines
wrap in both layouts by default; set `wrap = false` or press `w` to clip them
instead. In side-by-side view, drag the middle divider or press `[` / `]` to
change the split; `side_by_side_split` stores the left pane's percentage.

The configuration follows the XDG convention (`$XDG_CONFIG_HOME`), which is
common for CLI tools on macOS as well as Linux. ogee never writes inside
the Homebrew prefix. Unknown keys are rejected as a whole file and reported on
stderr; ogee then starts with defaults for that run.

## Design

- **The Explorer uses `git ls-files -co --exclude-standard`**, so it shows
  tracked and untracked files while respecting `.gitignore`; plain directories
  are read from disk directly.
- **File tabs hold a plain in-memory buffer.** Editing and `Ctrl+S` write the
  file back directly; syntax highlighting is built in and does not require a
  language server.
- **All git operations go through the `git` CLI.** Commit hooks, filters and
  credential helpers behave exactly as they do in a terminal, and the binary
  has no C dependencies.
- **Status comes from `git status --porcelain=v2 -z`.** No parsing of
  human-readable output, no quoting surprises.
- **Diffs are requested per file**, so huge repositories never produce a
  whole-tree diff. Both inline and side-by-side layouts are rendered from the
  same per-file diff, so staging works in either view.
- **Partial staging builds a minimal patch** containing only the selected lines
  and feeds it to `git apply --cached`. Unstage and discard build the reverse
  patch, so unselected changes stay exactly where they were.
- **Untracked files** are rendered as all-added hunks, as VS Code does.
- **Fetch, pull and push run on a worker thread** with terminal prompts and
  editors disabled, so the UI stays responsive and a missing credential fails
  fast instead of blocking the TUI.
- **The layout follows VS Code's Source Control view**: an activity bar for the
  Explorer and Source Control, commit input at the top of the Changes section,
  Staged Changes above Changes, right-aligned status letters, hunk headers with
  stage actions, and tabs for diffs and files. The default **Ayu** palette is
  the warm amber port, while `ogee` and `ogee-paper` are hand-written
  ink-and-cream alternatives; `/theme` picks any of them or `terminal` to
  inherit your terminal colours.

## Development

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo run -- .
```

The `demo/` directory is a local scratch repository for manual UI checks and
for the recordings; it is ignored by Git and is not part of a fresh clone. The
recording scripts expect it to contain the small checkout project used by the
existing GIF (or any project with similar uncommitted changes); `docs/run-demo.sh`
rewinds the local scratch commit at its tip and copies the changed files into a
temporary repository.

The screenshots and the demo GIF are recorded with [VHS](https://github.com/charmbracelet/vhs).
`docs/run-demo.sh` prepares a temporary copy of the demo repository, applies the
same staged/unstaged changes every time and opens ogee through `expect` so the
recording can click the Source Control activity. The GIF starts in the Explorer
with the command palette — previewing and keeping a colour theme through
`/theme` — then opens and edits `src/checkout.rs`, moves to Source Control and
commits a few selected lines:

```sh
brew install vhs expect   # macOS; install `expect` with your package manager on Linux
cargo build --release
vhs docs/demo.tape
vhs docs/screenshots.tape
```

Both tapes use `CaskaydiaCove Nerd Font`; install any Nerd Font and update
`Set FontFamily` in the tapes if you prefer another one. The screenshots are
written to `docs/screenshot-changes.png`, `docs/screenshot-graph.png` and
`docs/screenshot-explorer.png`; the GIF replaces `docs/demo.gif`.

Translations live next to this file as `README.<lang>.md` (`README.ja.md` for
Japanese). When you add or update one, keep the language bar at the top in sync
across every file.

The ported colour themes are generated, not hand-written: `scripts/gen-themes.py`
resolves opencode's `themes.json` and writes `src/ui/theme/themes.rs`. Re-run it
after opencode changes its themes, and never edit the generated file by hand.

### Versioning and releases

ogee uses semantic versioning. The Homebrew version comes from the Git
tag, while the binary reports `Cargo.toml`'s version, so bump both together:

1. Set `version = "1.2.0"` in `Cargo.toml`.
2. Run `cargo check` so `Cargo.lock` picks up the new version.
3. Commit and tag:

```sh
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "release: v1.2.0"
git tag v1.2.0
git push origin main --tags
```

For a one-command release, `scripts/release.sh` does the same steps and then
publishes to crates.io. It checks the tree, runs fmt/clippy/test, bumps
`Cargo.toml` and `Cargo.lock`, turns the `Unreleased` changelog section into the
new version, commits and tags, pushes the branch and tag, and runs
`cargo publish`. The `Unreleased` heading is not recreated; add it back to
`CHANGELOG.md` with the next batch of changes:

```sh
scripts/release.sh              # choose patch/minor/major interactively
scripts/release.sh 1.3.0        # explicit version, for scripts or CI
scripts/release.sh --status     # check the latest release without releasing
scripts/release.sh --dry-run
```

The script follows the release workflow by default and ends with the state of
the workflow, the GitHub release and the Homebrew tap, so the run says whether
the release actually finished. `--status [version]` prints the same state for a
release that already ran. `--skip-checks`, `--skip-publish`,
`--no-changelog`, `--no-watch` and `--branch` adjust the run. If a step fails,
the script keeps a log and prints the commands to run by hand, such as
`gh auth setup-git` for git authentication or `cargo login` for crates.io.

GitHub Actions (`.github/workflows/release.yml`) then:

- builds `aarch64-apple-darwin` and `x86_64-apple-darwin` and `lipo`s them into
  a universal macOS binary
- builds a static `x86_64-unknown-linux-musl` Linux binary
- publishes a GitHub release with both tarballs, checksums and a filled-in
  `ogee.rb`
- updates `Formula/ogee.rb` in the Homebrew tap

macOS release builds run on `macos-15-intel`, the standard Intel runner (macOS
13 is retired and the arm64 standard runners are not available to this
project). Both architectures are cross-compiled, so the resulting binary is
universal. The Linux binary is built on `ubuntu-latest` against musl, so it is
statically linked and does not depend on the host glibc version.

The tap is `<owner>/homebrew-tap`. To enable the automatic formula update:

1. Create `<owner>/homebrew-tap` and push it to GitHub.
2. Create a fine-grained token with **Contents: Read and write** on the tap and
   store it as the `TAP_TOKEN` repository secret.
3. Push a `v*` tag.

If `TAP_TOKEN` is absent the release still succeeds and the tap update is
skipped with a log message. Set `TAP_REPOSITORY` in the workflow to use a
different tap name. The formula's homepage and download URL are generated from
the actual repository (`@REPOSITORY@` in `packaging/ogee.rb.in`).

crates.io is published separately from the GitHub release:

```sh
cargo publish
```

### Roadmap and limitations

- Branch management, stashes, rebases and conflict resolution are not
  implemented. Unmerged files are listed, but stage and discard refuse them
  until the conflict is resolved outside ogee; use `git` for those operations.
- The Graph is read-only (no checkout, branch creation or commit actions).
  File history and blame are not implemented.
- Expanded diff gaps cannot be collapsed again after expanding.
- The Explorer and editor are plain text. Search matches literal text only —
  there is no regex, whole-word or symbol search — and there is no LSP,
  diagnostics or auto-formatting; files larger than 256 KiB are not highlighted.
- The activity bar itself is mouse-only; use `Ctrl+Shift+E`, `Ctrl+Shift+G` or
  `Ctrl+Shift+F` to switch to Explorer, Source Control or Search from the
  keyboard. The terminal toggles with `` Ctrl+` `` or `F12`.
- The terminal runs one shell session. It does not yet forward mouse events to
  full-screen applications, and text selection inside the terminal is not
  implemented.
- Published Linux binaries target x86_64 (musl). Other architectures can build
  from source.
- `brew install ogee` without a tap requires homebrew-core adoption; the
  current tap formula installs a prebuilt universal binary, while a core
  formula would need to build from source.

## License

MIT

## Trademarks

Visual Studio Code is a trademark of Microsoft Corporation. ogee is an
independent project and is not affiliated with or endorsed by Microsoft.
