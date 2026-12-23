#!/bin/sh
# Prepare a throw-away demo repository for the docs recordings.
#
# The real demo/ directory is a long-lived scratch repository and is ignored by
# Git. This script copies it, drops the local scratch commit at the tip (so the
# graph stays tidy), and restores the working-tree changes the recordings rely
# on. It prints the path of the copy.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
destination=$(mktemp -d "${TMPDIR:-/tmp}/ogee-demo.XXXXXX")

if [ ! -d "$root/demo" ]; then
    echo "docs/demo-repo.sh: the local demo/ scratch repository is missing" >&2
    exit 1
fi

cp -R "$root/demo/." "$destination/"

# Finder leaves .DS_Store files behind, and they would turn up in the Explorer
# and shift the rows the tapes step through.
find "$destination" -name .DS_Store -delete

# The demo repository may have an extra local commit for manual experiments.
# Keep the history below it.
base=$(git -C "$destination" rev-list --skip=1 --max-count=1 HEAD || true)
if [ -n "$base" ]; then
    git -C "$destination" reset --hard -q "$base"
fi

# Apply the changes the recordings expect. They are kept in demo/ so the manual
# scratch repository and the recordings show the same work.
cp "$root/demo/src/checkout.rs" "$destination/src/checkout.rs"
cp "$root/demo/src/discounts.rs" "$destination/src/discounts.rs"
cp "$root/demo/todo.md" "$destination/todo.md"
rm -f "$destination/run.sh"

git -C "$destination" reset -q
printf '%s\n' "$destination"
