# Records the static screenshots used by README.md and README.ja.md.
#
#   brew install vhs expect
#   cargo build --release
#   vhs docs/screenshots.tape
#
# The temporary GIF is written to the system temp directory; only the PNGs in
# docs/ are meant to be committed. The commit graph is recorded from the same
# throw-away demo repository as docs/demo.tape.

Output "/tmp/ogee-screenshots.gif"

Set Shell "zsh"
Set FontFamily "CaskaydiaCove Nerd Font"
Set FontSize 15
Set Width 1360
Set Height 720
Set Padding 8
Set BorderRadius 6
Set TypingSpeed 40ms
Set PlaybackSpeed 1.15

# Explorer and editor: open checkout.rs through the palette.
Hide
Type 'DEMO_EXPLORER=1 docs/run-demo.sh'
Enter
Sleep 2.4s
Show
Sleep 900ms
Ctrl+P
Sleep 700ms
Type "checkout"
Sleep 700ms
Enter
Sleep 1.5s
Escape
Sleep 300ms
Type "g"
Sleep 900ms
Screenshot "docs/screenshot-explorer.png"
Sleep 400ms
Hide
Type "q"
Sleep 1.0s

# Source Control: load the change and capture the diff.
Type 'docs/run-demo.sh'
Enter
Sleep 4.6s
Show
Sleep 900ms
Type "j"
Sleep 300ms
Type "k"
Sleep 1.4s
Screenshot "docs/screenshot-changes.png"
Sleep 500ms

# Graph: jump to the graph and select the second commit.
Type "h"
Sleep 300ms
Tab
Sleep 1.2s
Type "j"
Sleep 1.4s
Screenshot "docs/screenshot-graph.png"
Sleep 400ms

Hide
Type "q"
Sleep 500ms
