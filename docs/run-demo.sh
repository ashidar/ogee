#!/bin/sh
# Open ogee for the docs recordings with a throw-away config and repository.
#
#   cargo build --release
#   docs/run-demo.sh
#
# The VHS tapes run this script while recording, so the screen shows only the
# application. See docs/demo.tape and docs/screenshots.tape.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
og="$root/target/release/og"

if [ ! -x "$og" ]; then
    echo "docs/run-demo.sh: build the release binary first: cargo build --release" >&2
    exit 1
fi

if [ ! -d "$root/demo" ]; then
    echo "docs/run-demo.sh: the local demo/ scratch repository is missing" >&2
    echo "see the Development section in README.md" >&2
    exit 1
fi

docs_repo=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
config=$(mktemp -d "${TMPDIR:-/tmp}/ogee-demo-config.XXXXXX")
demo=$("$docs_repo/demo-repo.sh")
trap 'rm -rf "$config" "$demo"' EXIT INT TERM

mkdir -p "$config/ogee"
cp "$root/docs/demo-config.toml" "$config/ogee/config.toml"

export XDG_CONFIG_HOME="$config"
export DEMO="$demo"
export OG_BIN="$og"

expect "$root/docs/demo.exp"
