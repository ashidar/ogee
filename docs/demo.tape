# Records docs/demo.gif from a throw-away copy of the demo/ scratch repository.
#
#   brew install vhs expect   # macOS; install expect with your package manager on Linux
#   cargo build --release
#   vhs docs/demo.tape        # run from the repository root
#
# docs/run-demo.sh copies demo/, rewinds the local scratch commit at the tip and
# applies the following working-tree changes:
#
#   M src/checkout.rs    the apply_coupon hunk and the GB postal-code fix
#   ? src/discounts.rs   new coupon module
#   ? todo.md            untracked notes
#
# The recording starts in the Explorer and shows the command palette first:
# `ctrl+p` opens the file picker, `>` switches to the command list, `/theme`
# lists the themes and `tokyo` previews and keeps a colour theme. It then opens
# src/checkout.rs with `ctrl+p`, adds a comment at the end and saves it. Next it
# clicks the Source Control activity, stages a few lines from the apply_coupon
# hunk, writes and commits a message, and opens the graph. The edit and commit
# only touch the temporary copy, so the scratch repository is left alone.
#
# The click is injected by docs/demo.exp, because VHS cannot send mouse events.
# The delay leaves enough time for the Explorer and editor sequence before the
# click. CaskaydiaCove Nerd Font is used so the activity and list icons render.

Output "docs/demo.gif"

Set Shell "zsh"
Set FontFamily "CaskaydiaCove Nerd Font"
Set FontSize 15
Set Width 1360
Set Height 720
Set Padding 8
Set BorderRadius 6
Set TypingSpeed 40ms
Set PlaybackSpeed 1.15

Hide
Type 'DEMO_CLICK_DELAY=20000 docs/run-demo.sh'
Enter
Sleep 3.5s
Show
Sleep 500ms

# Command palette: switch from the file picker to commands, then preview a
# colour theme and keep it. Moving through the theme list recolours the screen.
Ctrl+P
Sleep 800ms
Type ">"
Sleep 800ms
Type "/theme"
Sleep 800ms
Enter
Sleep 900ms
Type "tokyo"
Sleep 1.8s
Enter
Sleep 2s

# Palette file search: open the file by name, which does not depend on the
# tree order.
Ctrl+P
Sleep 800ms
Type "checkout"
Sleep 800ms
Enter
Sleep 1s

# Editor: add a comment at the end of the file and save it.
Enter
Sleep 300ms
Type "// Reviewed in the ogee editor."
Sleep 800ms
Ctrl+S
Sleep 1.5s
Escape
Sleep 1s

# Wait for the Source Control activity click at about 20 seconds.
Sleep 2.5s

# Load the first change so the diff pane has something to show.
Type "j"
Sleep 300ms
Type "k"
Sleep 1.4s

# Show both diff layouts.
Type "t"
Sleep 2.2s
Type "t"
Sleep 900ms

# Move to the apply_coupon hunk and select three added lines.
Type "j"
Sleep 220ms
Type "j"
Sleep 220ms
Type "j"
Sleep 220ms
Type "j"
Sleep 220ms
Type "j"
Sleep 700ms
Type "v"
Sleep 350ms
Type "j"
Sleep 250ms
Type "j"
Sleep 250ms
Type "j"
Sleep 700ms
Space
Sleep 2.2s

# Write and commit the message.
Escape
Type "h"
Sleep 500ms
Type "c"
Sleep 500ms
Type "feat: apply coupon discounts"
Sleep 1.2s
Enter
Sleep 2.5s

# Show the new commit in the graph.
Tab
Sleep 1.4s
Type "j"
Type "j"
Sleep 2.0s

Hide
Type "q"
Sleep 500ms
