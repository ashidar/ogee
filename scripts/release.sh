#!/usr/bin/env bash
#
# Cut an ongit release: bump the version, commit "release: vX.Y.Z", tag it,
# push the branch and tag (which starts the GitHub release workflow), and
# publish the crate to crates.io.
#
# Usage:
#   scripts/release.sh          # choose patch/minor/major interactively
#   scripts/release.sh 1.3.0    # explicit version (for scripts/CI)
#
# Options:
#   -y, --yes             skip the final confirmation prompt
#       --dry-run         run the checks and print the plan, change nothing
#       --skip-checks     skip fmt/clippy/test
#       --skip-publish    push the tag but do not run cargo publish
#       --watch           wait for the GitHub release workflow with `gh run watch`
#       --no-changelog    do not rewrite CHANGELOG.md
#       --branch <name>   branch to release from (default: main)
#   -h, --help            show this help
#
# On failure the script prints the failed step, the tail of its log and the
# commands to run by hand (authentication, tag cleanup, publishing, ...).

set -Eeuo pipefail

ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
cd "$ROOT"

STEP=startup
VERSION_ARG=
BRANCH=${RELEASE_BRANCH:-main}
ASSUME_YES=0
DRY_RUN=0
SKIP_CHECKS=0
SKIP_PUBLISH=0
WATCH=0
NO_CHANGELOG=0

usage() {
    cat <<'EOF'
Cut an ongit release: bump the version, commit "release: vX.Y.Z", tag it,
push the branch and tag (which starts the GitHub release workflow), and
publish the crate to crates.io.

Usage:
  scripts/release.sh          choose patch/minor/major interactively
  scripts/release.sh 1.3.0    explicit version (for scripts/CI)

Options:
  -y, --yes             skip the final confirmation prompt
      --dry-run         run the checks and print the plan, change nothing
      --skip-checks     skip fmt/clippy/test
      --skip-publish    push the tag but do not run cargo publish
      --watch           wait for the GitHub release workflow with `gh run watch`
      --no-changelog    do not rewrite CHANGELOG.md
      --branch <name>   branch to release from (default: main)
  -h, --help            show this help

On failure the script prints the failed step, the tail of its log and the
commands to run by hand (authentication, tag cleanup, publishing, ...).
EOF
}

die() {
    echo "release: $*" >&2
    if [[ -n ${LOG:-} ]]; then
        echo "  log: $LOG" >&2
        manual_recovery >&2
    fi
    exit 1
}

step() {
    STEP=$1
    echo
    echo "==> $*"
}

while (($#)); do
    case $1 in
        -y | --yes) ASSUME_YES=1 ;;
        --dry-run) DRY_RUN=1 ;;
        --skip-checks) SKIP_CHECKS=1 ;;
        --skip-publish) SKIP_PUBLISH=1 ;;
        --watch) WATCH=1 ;;
        --no-changelog) NO_CHANGELOG=1 ;;
        --branch)
            shift
            [[ -n ${1:-} ]] || die "--branch needs a name"
            BRANCH=$1
            ;;
        -h | --help)
            usage
            exit 0
            ;;
        -*)
            die "unknown option: $1 (try --help)"
            ;;
        *)
            [[ -z $VERSION_ARG ]] || die "unexpected argument: $1"
            VERSION_ARG=$1
            ;;
    esac
    shift
done

current_version() {
    awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml
}

version_gt() {
    # Succeeds when $1 is newer than $2 (both bare x.y.z versions).
    awk -v a="$1" -v b="$2" 'BEGIN {
        split(a, x, "."); split(b, y, ".")
        for (i = 1; i <= 3; i++) {
            if (x[i] + 0 > y[i] + 0) exit 0
            if (x[i] + 0 < y[i] + 0) exit 1
        }
        exit 1
    }'
}

bump_version() {
    local current=$1 kind=$2 major minor patch
    IFS=. read -r major minor patch <<<"$current"
    case $kind in
        patch) patch=$((patch + 1)) ;;
        minor)
            minor=$((minor + 1))
            patch=0
            ;;
        major)
            major=$((major + 1))
            minor=0
            patch=0
            ;;
    esac
    printf '%s.%s.%s\n' "$major" "$minor" "$patch"
}

choose_version() {
    local current=$1
    local patch minor major choice custom
    patch=$(bump_version "$current" patch)
    minor=$(bump_version "$current" minor)
    major=$(bump_version "$current" major)

    if [[ ! -t 0 ]]; then
        die "no version argument and stdin is not a terminal — run '$0 1.3.0' or run the script interactively"
    fi

    echo
    echo "Current version: $current"
    echo
    echo "Select the next version:"
    echo "  1) patch   $patch"
    echo "  2) minor   $minor"
    echo "  3) major   $major"
    echo "  4) custom"
    printf 'Choice [1]: '
    read -r choice

    case ${choice:-1} in
        1 | patch | p) NEW=$patch ;;
        2 | minor) NEW=$minor ;;
        3 | major) NEW=$major ;;
        4 | custom | c)
            printf 'Version: '
            read -r custom
            [[ -n $custom ]] || die "no version entered"
            NEW=$custom
            ;;
        *) die "invalid choice: $choice" ;;
    esac
}

repo_slug() {
    local url
    url=$(git remote get-url origin 2>/dev/null) || return 0
    case $url in
        *github.com[:/]*) ;;
        *) return 0 ;;
    esac
    printf '%s\n' "$url" | sed -E 's#^.*github\.com[:/]##; s#\.git$##; s#/$##'
}

bump_manifest() {
    local new=$1
    awk -v new="$new" '
        !done && /^version = "/ { sub(/"[^"]*"/, "\"" new "\""); done = 1 }
        { print }
    ' Cargo.toml >Cargo.toml.release-tmp
    mv Cargo.toml.release-tmp Cargo.toml
    grep -q "^version = \"$new\"" Cargo.toml ||
        die "could not find the package version in Cargo.toml"
}

update_changelog() {
    local new=$1 previous=$2
    local file=CHANGELOG.md
    if [[ ! -f $file ]]; then
        echo "release: $file not found, skipping the changelog"
        return 0
    fi
    if grep -q "^## \[$new\]" "$file"; then
        return 0
    fi
    if ! grep -q '^## \[Unreleased\]' "$file"; then
        die "CHANGELOG.md has neither '## [Unreleased]' nor '## [$new]' — write the release notes first (or use --no-changelog)"
    fi

    local body
    body=$(awk '
        /^## \[Unreleased\]/ { inside = 1; next }
        /^## / { inside = 0 }
        inside
    ' "$file" | sed '/^[[:space:]]*$/d')
    if [[ -z $body ]]; then
        die "the '## [Unreleased]' section in CHANGELOG.md is empty — write the release notes first (or use --no-changelog)"
    fi

    local today
    today=$(date +%Y-%m-%d)
    perl -0pi -e "s/^## \[Unreleased\]/## [$new] - $today/m" "$file"

    local slug link
    slug=$(repo_slug)
    if [[ -n $slug ]] && ! grep -q "^\[$new\]:" "$file"; then
        link="[$new]: https://github.com/$slug/compare/v$previous...v$new"
        if grep -q '^\[[0-9]' "$file"; then
            awk -v line="$link" '
                !done && /^\[[0-9]/ { print line; done = 1 }
                { print }
            ' "$file" >"$file.release-tmp"
            mv "$file.release-tmp" "$file"
        else
            printf '\n%s\n' "$link" >>"$file"
        fi
    fi
}

update_readme_versions() {
    local new=$1 file
    for file in README.md README.ja.md; do
        [[ -f $file ]] || continue
        perl -0pi -e "s/\\bVersion [0-9]+\\.[0-9]+\\.[0-9]+/Version $new/g" "$file"
        perl -0pi -e "s/バージョン [0-9]+\\.[0-9]+\\.[0-9]+/バージョン $new/g" "$file"
    done
}

manual_recovery() {
    echo "Manual steps:"
    case $STEP in
        startup | Preflight)
            echo "  Fix the problem above and run the script again."
            ;;
        Checks)
            echo "  Run the failing check on its own:"
            echo "    cargo fmt"
            echo "    cargo clippy --all-targets -- -D warnings"
            echo "    cargo test"
            ;;
        Prepare)
            echo "  Restore the files and try again:"
            echo "    git checkout -- Cargo.toml Cargo.lock CHANGELOG.md README.md README.ja.md"
            ;;
        Package)
            echo "  Validate the crate contents by hand:"
            echo "    cargo publish --dry-run --allow-dirty"
            ;;
        Confirm)
            echo "  The repository was not modified. Run the script again with -y or answer yes."
            ;;
        Commit)
            echo "  Inspect the pending changes and finish by hand:"
            echo "    git status"
            echo "    git add Cargo.toml Cargo.lock CHANGELOG.md README.md README.ja.md"
            echo "    git commit -m \"release: $TAG\""
            echo "    git tag $TAG"
            ;;
        Tag)
            echo "  Recreate the tag:"
            echo "    git tag -d $TAG"
            echo "    git tag $TAG"
            ;;
        "Push branch")
            echo "  Authenticate git and push:"
            echo "    gh auth setup-git    # or: gh auth login / check your SSH key"
            echo "    git push origin $BRANCH"
            ;;
        "Push tag")
            echo "  Push the tag (this starts the GitHub release workflow):"
            echo "    git push origin $TAG"
            echo "  If the remote tag points at the wrong commit:"
            echo "    git push origin :refs/tags/$TAG"
            echo "    git push origin $TAG"
            ;;
        "Publish to crates.io")
            echo "  Publish to crates.io:"
            echo "    cargo login          # paste a crates.io API token"
            echo "    cargo publish"
            echo "  If crates.io already has $NEW, publish a new patch release instead."
            ;;
        "Watch GitHub Actions")
            echo "  The tag was pushed. Check the workflow by hand:"
            echo "    gh run list --workflow release.yml"
            echo "    gh run view --log-failed <run-id>"
            ;;
        *)
            echo "  See the log above and finish the remaining steps by hand."
            ;;
    esac
    echo "  Full log: $LOG"
}

on_error() {
    local status=$?
    local command=${BASH_COMMAND:-unknown}
    local recent
    trap - ERR
    set +e
    # The log is written by a background `tee`; give it a moment to flush the
    # failed command's output before reading it back.
    sleep 0.2
    recent=$(tail -n 40 "$LOG" 2>/dev/null)
    {
        echo
        echo "release: FAILED"
        echo "  step:    $STEP"
        echo "  command: $command"
        echo "  status:  $status"
        echo "  log:     $LOG"
        echo
        echo "----- last 40 log lines -----"
        echo "$recent"
        echo "-----------------------------"
        echo
        manual_recovery
    } >&2
    exit "$status"
}

# Fail fast on local problems before asking which version to cut.
command -v git >/dev/null || die "git is required"
command -v cargo >/dev/null || die "cargo is required"
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "not a git repository"
[[ -f Cargo.toml ]] || die "Cargo.toml not found; run from the ongit checkout"
if [[ -n $(git status --porcelain) ]]; then
    die "the working tree is not clean — commit or stash your changes first"
fi
CURRENT_BRANCH=$(git symbolic-ref --short HEAD 2>/dev/null || true)
[[ $CURRENT_BRANCH == "$BRANCH" ]] ||
    die "on branch '${CURRENT_BRANCH:-detached HEAD}', expected '$BRANCH'"

CURRENT=$(current_version)
[[ -n $CURRENT ]] || die "could not read the version from Cargo.toml"

if [[ -n $VERSION_ARG ]]; then
    NEW=$VERSION_ARG
else
    choose_version "$CURRENT"
fi

if [[ ! $NEW =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    die "invalid version '$NEW' (expected x.y.z; run without an argument to choose interactively)"
fi
if ! version_gt "$NEW" "$CURRENT"; then
    die "version $NEW must be greater than the current version $CURRENT"
fi

TAG="v$NEW"
LOG_ROOT=${TMPDIR:-/tmp}
LOG_ROOT=${LOG_ROOT%/}
LOG="$LOG_ROOT/ongit-release-$TAG-$(date +%Y%m%d-%H%M%S).log"
SLUG=$(repo_slug)
ACTIONS_URL=
if [[ -n $SLUG ]]; then
    ACTIONS_URL="https://github.com/$SLUG/actions/workflows/release.yml"
fi

# Keep a full log and still show progress in the terminal.
exec > >(tee -a "$LOG") 2>&1
trap on_error ERR

step "Preflight"
git remote get-url origin >/dev/null 2>&1 || die "the 'origin' remote is missing"
if git rev-parse -q --verify "refs/tags/$TAG" >/dev/null; then
    die "tag $TAG already exists locally"
fi

if ! REMOTE_TAG=$(GIT_TERMINAL_PROMPT=0 git ls-remote --tags origin "refs/tags/$TAG" 2>/dev/null); then
    die "cannot reach origin — authenticate git first (gh auth setup-git, or check your SSH key)"
fi
[[ -z $REMOTE_TAG ]] || die "tag $TAG already exists on origin"

echo "current version: $CURRENT"
echo "new version:     $NEW"
echo "tag:             $TAG"
echo "branch:          $BRANCH"

if [[ $SKIP_CHECKS -eq 0 ]]; then
    step "Checks"
    cargo fmt --check
    cargo clippy --all-targets -- -D warnings
    cargo test
fi

if [[ $DRY_RUN -eq 1 ]]; then
    step "Dry run"
    publish_line="cargo publish"
    [[ $SKIP_PUBLISH -eq 1 ]] && publish_line="skip cargo publish"
    cat <<EOF
No files were changed. The release would:

  1. set Cargo.toml to version $NEW and refresh Cargo.lock
  2. turn the CHANGELOG.md Unreleased section into '## [$NEW] - $(date +%Y-%m-%d)'
  3. update the version shown in README.md / README.ja.md
  4. commit 'release: $TAG'
  5. create tag $TAG
  6. git push origin $BRANCH and git push origin $TAG
  7. $publish_line
EOF
    exit 0
fi

step "Prepare"
bump_manifest "$NEW"
cargo check --quiet
if [[ $NO_CHANGELOG -eq 0 ]]; then
    update_changelog "$NEW" "$CURRENT"
fi
update_readme_versions "$NEW"

if [[ $SKIP_CHECKS -eq 0 ]]; then
    step "Package"
    cargo publish --dry-run --allow-dirty
fi

step "Review"
git --no-pager diff --stat

step "Confirm"
if [[ $ASSUME_YES -eq 0 ]]; then
    if [[ ! -t 0 ]]; then
        die "no terminal to ask for confirmation — re-run with --yes"
    fi
    printf 'Release ongit %s%s? [y/N] ' "$TAG" \
        "$([[ $SKIP_PUBLISH -eq 1 ]] && echo ' without cargo publish')"
    read -r answer
    [[ $answer == [yY]* ]] || die "aborted"
fi

step "Commit"
git add Cargo.toml Cargo.lock
for file in CHANGELOG.md README.md README.ja.md; do
    if [[ -f $file ]]; then
        git add "$file"
    fi
done
git commit -m "release: $TAG"

step "Tag"
git tag "$TAG"

step "Push branch"
git push origin "$BRANCH"

step "Push tag"
git push origin "$TAG"

if [[ $SKIP_PUBLISH -eq 0 ]]; then
    step "Publish to crates.io"
    cargo publish
fi

if [[ $WATCH -eq 1 ]]; then
    step "Watch GitHub Actions"
    if ! command -v gh >/dev/null; then
        echo "gh is not installed; follow the workflow at ${ACTIONS_URL:-GitHub Actions}"
    elif ! gh auth status >/dev/null 2>&1; then
        die "gh is not authenticated — run 'gh auth login', or open ${ACTIONS_URL:-GitHub Actions}"
    else
        RUN_ID=
        for _ in $(seq 1 12); do
            RUN_ID=$(gh run list --workflow release.yml --commit "$(git rev-parse HEAD)" \
                --limit 1 --json databaseId --jq '.[0].databaseId' 2>/dev/null || true)
            [[ -n $RUN_ID && $RUN_ID != null ]] && break
            sleep 5
        done
        if [[ -z $RUN_ID || $RUN_ID == null ]]; then
            echo "the workflow has not appeared yet; open ${ACTIONS_URL:-GitHub Actions}"
        else
            gh run watch "$RUN_ID" --exit-status
        fi
    fi
fi

echo
echo "Released $TAG"
echo "  log: $LOG"
[[ -n $ACTIONS_URL ]] && echo "  GitHub Actions: $ACTIONS_URL"
if [[ $SKIP_PUBLISH -eq 0 ]]; then
    echo "  crates.io: https://crates.io/crates/ongit/$NEW"
else
    echo "  crates.io: skipped — run 'cargo publish' when you are ready"
fi
