#!/usr/bin/env bash
# Copy the generated Homebrew formula into a tap repository and push it.
#
# Usage: update-tap.sh <formula.rb> <version>
#
# Environment:
#   TAP_REPOSITORY  e.g. "ashidar/homebrew-tap" (required unless TAP_URL is set)
#   TAP_TOKEN       GitHub token with contents:write on the tap (required)
#   TAP_URL         overrides the clone URL, useful for local testing
set -euo pipefail

formula="${1:?usage: update-tap.sh <formula.rb> <version>}"
version="${2:?usage: update-tap.sh <formula.rb> <version>}"

if [ ! -f "$formula" ]; then
  echo "formula not found: $formula" >&2
  exit 1
fi

if [ -n "${TAP_URL:-}" ]; then
  url="$TAP_URL"
else
  tap_repository="${TAP_REPOSITORY:?TAP_REPOSITORY is not set}"
  if [ -z "${TAP_TOKEN:-}" ]; then
    echo "TAP_TOKEN is not set; skipping tap update"
    exit 0
  fi
  # Keep the token out of the clone URL: git echoes URLs in some error messages
  # and the token would end up in the workflow log. An http extra header is
  # passed through the environment instead.
  if ! command -v base64 >/dev/null; then
    echo "base64 is required to authenticate the tap update" >&2
    exit 1
  fi
  credentials=$(printf 'x-access-token:%s' "$TAP_TOKEN" | base64 | tr -d '\n')
  export GIT_CONFIG_COUNT=1
  export GIT_CONFIG_KEY_0=http.extraheader
  export GIT_CONFIG_VALUE_0="Authorization: Basic ${credentials}"
  url="https://github.com/${tap_repository}.git"
fi

temporary=$(mktemp -d)
trap 'rm -rf "$temporary"' EXIT

git clone --depth 1 "$url" "$temporary/tap"
mkdir -p "$temporary/tap/Formula"
cp "$formula" "$temporary/tap/Formula/ongit.rb"

cd "$temporary/tap"
git config user.name "ongit release bot"
git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
git add Formula/ongit.rb

if git diff --cached --quiet; then
  echo "tap formula is already up to date"
  exit 0
fi

git commit -m "ongit ${version}"
git push
