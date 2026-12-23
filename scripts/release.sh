#!/usr/bin/env bash
#
# Cut an ogee release: bump the version, commit "release: vX.Y.Z", tag it,
# push the branch and tag (which starts the GitHub release workflow), and
# publish the crate to crates.io.
#
# Usage:
#   scripts/release.sh             # choose patch/minor/major interactively
#   scripts/release.sh 1.3.0       # explicit version (for scripts/CI)
#   scripts/release.sh --status    # report the latest release and exit
#   scripts/release.sh --status 1.3.0
#
# Options:
#   -y, --yes             skip the final confirmation prompt
#       --dry-run         run the checks and print the plan, change nothing
#       --skip-checks     skip fmt/clippy/test
#       --skip-publish    push the tag but do not run cargo publish
#       --watch           follow the GitHub release workflow (the default)
#       --no-watch        do not wait for the GitHub release workflow
#       --status [version]  print the workflow, GitHub release and Homebrew
#                         tap state of a release, then exit
#       --no-changelog    do not rewrite CHANGELOG.md
#       --branch <name>   branch to release from (default: main)
#   -h, --help            show this help
#
# The script ends with a status block covering the release workflow, the GitHub
# release and the Homebrew tap, so it says whether the release actually
# finished. `gh` is used when available; without it the URLs are still printed.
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
WATCH=1
STATUS=0
NO_CHANGELOG=0

usage() {
    cat <<'EOF'
Cut an ogee release: bump the version, commit "release: vX.Y.Z", tag it,
push the branch and tag (which starts the GitHub release workflow), and
publish the crate to crates.io.

Usage:
  scripts/release.sh             choose patch/minor/major interactively
  scripts/release.sh 1.3.0       explicit version (for scripts/CI)
  scripts/release.sh --status    report the latest release and exit
  scripts/release.sh --status 1.3.0

Options:
  -y, --yes             skip the final confirmation prompt
      --dry-run         run the checks and print the plan, change nothing
      --skip-checks     skip fmt/clippy/test
      --skip-publish    push the tag but do not run cargo publish
      --watch           follow the GitHub release workflow (the default)
      --no-watch        do not wait for the GitHub release workflow
      --status [version]  print the workflow, GitHub release and Homebrew
                        tap state of a release, then exit
      --no-changelog    do not rewrite CHANGELOG.md
      --branch <name>   branch to release from (default: main)
  -h, --help            show this help

The script ends with a status block covering the release workflow, the GitHub
release and the Homebrew tap, so it says whether the release actually finished.
`gh` is used when available; without it the URLs are still printed.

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
        --no-watch) WATCH=0 ;;
        --status) STATUS=1 ;;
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

latest_version() {
    local tag
    tag=$(git tag --list 'v[0-9]*' --sort=-v:refname | head -n 1)
    [[ -n $tag ]] || die "no release tags found"
    printf '%s\n' "${tag#v}"
}

find_run() {
    # Prints "<id>|<status>|<conclusion>|<url>" for a tag's release workflow
    # run, or nothing when `gh` is unavailable, unauthenticated or rate limited.
    local tag=$1
    command -v gh >/dev/null 2>&1 || return 0
    gh run list --workflow release.yml --limit 50 \
        --json databaseId,status,conclusion,displayTitle,url \
        --jq "map(select(.displayTitle == \"release: $tag\")) | .[0] // empty | \"\\(.databaseId)|\\(.status)|\\(.conclusion)|\\(.url)\"" \
        2>/dev/null || true
}

tap_formula() {
    # The tap's formula. curl + raw.githubusercontent.com avoids the GitHub API
    # rate limit that `gh api` shares with `gh run`.
    local owner=$1 branch body
    command -v curl >/dev/null 2>&1 || return 0
    for branch in main master; do
        if body=$(curl -fsS --max-time 10 \
            "https://raw.githubusercontent.com/$owner/homebrew-tap/$branch/Formula/ogee.rb" 2>/dev/null); then
            printf '%s\n' "$body"
            return 0
        fi
    done
    return 0
}

release_asset_exists() {
    # The release exists once its packaged asset is downloadable.
    local url=$1
    command -v curl >/dev/null 2>&1 || return 1
    curl -fsSIL --max-time 15 -o /dev/null "$url" 2>/dev/null
}

report_release() {
    local version=$1
    local tag="v$1"
    local slug owner tap tap_version release_url asset
    REPORT_STATE=unknown
    REPORT_TAP=
    slug=$(repo_slug)
    owner=${slug%%/*}

    if command -v gh >/dev/null 2>&1; then
        RUN=$(find_run "$tag")
        RUN_ID= RUN_STATUS= RUN_CONCLUSION= RUN_URL=
        if [[ -n $RUN ]]; then
            IFS='|' read -r RUN_ID RUN_STATUS RUN_CONCLUSION RUN_URL <<<"$RUN"
            echo "  workflow:       $RUN_STATUS${RUN_CONCLUSION:+ ($RUN_CONCLUSION)}"
            echo "                  $RUN_URL"
            if [[ -n $RUN_CONCLUSION ]]; then
                REPORT_STATE=$RUN_CONCLUSION
            else
                REPORT_STATE=$RUN_STATUS
            fi
        else
            echo "  workflow:       unknown (gh could not read the run)"
            if [[ -n $slug ]]; then
                echo "                  https://github.com/$slug/actions/workflows/release.yml"
            fi
        fi
    else
        echo "  workflow:       unknown (gh is not installed)"
    fi

    release_url="https://github.com/$slug/releases/tag/$tag"
    asset="https://github.com/$slug/releases/download/$tag/ogee-$tag-universal-apple-darwin.tar.gz"
    if [[ -z $slug ]]; then
        echo "  GitHub release: unknown (no GitHub origin)"
    elif release_asset_exists "$asset"; then
        echo "  GitHub release: $release_url (assets ready)"
    else
        echo "  GitHub release: not found yet"
    fi

    if [[ -z $owner ]]; then
        echo "  Homebrew tap:   unknown"
        return 0
    fi
    tap=$(tap_formula "$owner")
    if [[ -n $tap ]]; then
        tap_version=$(printf '%s\n' "$tap" | sed -n 's|.*releases/download/v\([0-9][0-9.]*\)/.*|\1|p' | head -n 1)
        REPORT_TAP=$tap_version
        if [[ $tap_version == "$version" ]]; then
            echo "  Homebrew tap:   $tap_version (ready)"
        elif [[ -n $tap_version ]]; then
            echo "  Homebrew tap:   $tap_version (expected $version; not updated)"
        else
            echo "  Homebrew tap:   formula has no recognizable version"
        fi
    else
        echo "  Homebrew tap:   unknown (could not read the formula)"
    fi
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
    # Leave a fresh Unreleased heading behind, so the next change has somewhere
    # to go instead of piling into a released section.
    perl -0pi -e "s/^## \[$new\]/## [Unreleased]\n\n## [$new]/m" "$file"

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
        "GitHub Actions" | "Release status")
            echo "  The tag was pushed. Check the workflow by hand:"
            echo "    scripts/release.sh --status $NEW"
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
git rev-parse --is-inside-work-tree >/dev/null 2>&1 || die "not a git repository"
[[ -f Cargo.toml ]] || die "Cargo.toml not found; run from the ogee checkout"

if [[ $STATUS -eq 1 ]]; then
    if [[ -z $VERSION_ARG ]]; then
        VERSION_ARG=$(latest_version)
    fi
    [[ $VERSION_ARG =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] ||
        die "invalid version '$VERSION_ARG' (expected x.y.z)"
    echo "ogee $VERSION_ARG"
    report_release "$VERSION_ARG"
    exit 0
fi

command -v cargo >/dev/null || die "cargo is required"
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
LOG="$LOG_ROOT/ogee-release-$TAG-$(date +%Y%m%d-%H%M%S).log"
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
  8. follow the release workflow and print the workflow, GitHub release and Homebrew tap status (skipped with --no-watch)
  9. or run './scripts/release.sh --status $NEW' later to check the outcome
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
    printf 'Release ogee %s%s? [y/N] ' "$TAG" \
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

step "GitHub Actions"
if [[ $WATCH -eq 0 ]]; then
    echo "not following the workflow (--no-watch); open ${ACTIONS_URL:-GitHub Actions} to check it"
elif ! command -v gh >/dev/null 2>&1; then
    echo "gh is not installed; open ${ACTIONS_URL:-GitHub Actions} to check the workflow"
else
    RUN=
    for _ in $(seq 1 12); do
        RUN=$(find_run "$TAG")
        [[ -n $RUN ]] && break
        sleep 5
    done
    if [[ -z $RUN ]]; then
        echo "the workflow has not appeared (gh may be rate limited); open ${ACTIONS_URL:-GitHub Actions}"
    else
        IFS='|' read -r RUN_ID _ _ _ <<<"$RUN"
        if ! gh run watch "$RUN_ID" --exit-status; then
            echo "gh run watch stopped early (failure or rate limit); the status below is authoritative"
        fi
    fi
fi

step "Release status"
report_release "$NEW"
if [[ $SKIP_PUBLISH -eq 0 ]]; then
    echo "  crates.io:      https://crates.io/crates/ogee/$NEW"
else
    echo "  crates.io:      not published (--skip-publish)"
fi

case $REPORT_STATE in
    failure | cancelled | timed_out | action_required | startup_failure | stale)
        echo
        echo "release: the GitHub release workflow did not succeed ($REPORT_STATE)"
        if [[ -n ${RUN_URL:-} ]]; then
            echo "  run:     $RUN_URL"
        elif [[ -n $ACTIONS_URL ]]; then
            echo "  actions: $ACTIONS_URL"
        fi
        echo "  inspect: gh run view ${RUN_ID:-<run id>} --log-failed"
        echo "  The tag is already pushed; fix the workflow or update the tap by hand."
        exit 1
        ;;
    success | skipped | neutral) ;;
    *)
        echo
        echo "  note: the release could not be confirmed from here."
        echo "  check again with: scripts/release.sh --status $NEW"
        ;;
esac

echo
if [[ $REPORT_STATE == success ]]; then
    if [[ -n $REPORT_TAP && $REPORT_TAP != "$NEW" ]]; then
        echo "Released $TAG (Homebrew tap still at $REPORT_TAP)"
    else
        echo "Released $TAG"
    fi
else
    echo "Release $TAG: $REPORT_STATE"
fi
echo "  log: $LOG"
if [[ -n $ACTIONS_URL ]]; then
    echo "  GitHub Actions: $ACTIONS_URL"
fi
echo "  status: scripts/release.sh --status $NEW"
