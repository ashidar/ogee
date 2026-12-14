//! End-to-end tests against real repositories created in a temp directory.

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use ongit::git::Repo;
use ongit::git::diff::{self, LineKind, Side};
use ongit::git::graph::{CommitDetail, Graph};
use ongit::git::ops;
use ongit::git::patch::{self, Direction, HunkSelection};
use ongit::git::status::{Kind, Status};

struct Fixture {
    _dir: TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = TempDir::new().expect("temp dir");
        let root = dir.path().to_path_buf();
        let fixture = Self { _dir: dir, root };
        fixture.git(&["init", "-q", "-b", "main"]);
        fixture.git(&["config", "user.name", "ongit tests"]);
        fixture.git(&["config", "user.email", "tests@example.com"]);
        fixture
    }

    fn git(&self, args: &[&str]) {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn write(&self, path: &str, contents: &str) {
        let path = self.root.join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("mkdir");
        }
        std::fs::write(path, contents).expect("write");
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn repo(&self) -> Repo {
        Repo::discover(&self.root).expect("discover repo")
    }
}

#[test]
fn status_reports_staged_unstaged_and_untracked() {
    let fixture = Fixture::new();
    fixture.write("tracked.txt", "one\n");
    fixture.commit("initial");

    fixture.write("tracked.txt", "two\n");
    fixture.write("staged.txt", "staged\n");
    fixture.git(&["add", "staged.txt"]);
    fixture.write("untracked.txt", "untracked\n");

    let repo = fixture.repo();
    let status = Status::load(&repo).expect("status");

    assert_eq!(status.branch.head.as_deref(), Some("main"));

    let tracked = status
        .entries
        .iter()
        .find(|change| change.path == "tracked.txt")
        .expect("tracked entry");
    assert_eq!(tracked.worktree, 'M');
    assert!(!tracked.is_staged());
    assert!(tracked.is_unstaged());

    let staged = status
        .entries
        .iter()
        .find(|change| change.path == "staged.txt")
        .expect("staged entry");
    assert!(staged.is_staged());
    assert!(!staged.is_unstaged());

    let untracked = status
        .entries
        .iter()
        .find(|change| change.path == "untracked.txt")
        .expect("untracked entry");
    assert_eq!(untracked.kind, Kind::Untracked);
    assert_eq!(untracked.badge(false), '?');

    assert_eq!(status.staged().count(), 1);
    assert_eq!(status.unstaged().count(), 2);
}

#[test]
fn status_survives_files_with_spaces_and_unicode() {
    let fixture = Fixture::new();
    fixture.write("a file with spaces.txt", "x\n");
    fixture.write("日本語.txt", "y\n");
    fixture.commit("initial");
    fixture.write("a file with spaces.txt", "changed\n");
    fixture.write("日本語.txt", "changed\n");

    let status = Status::load(&fixture.repo()).expect("status");
    let paths: Vec<_> = status.entries.iter().map(|c| c.path.as_str()).collect();
    assert!(paths.contains(&"a file with spaces.txt"));
    assert!(paths.contains(&"日本語.txt"));
}

#[test]
fn working_tree_diff_has_expected_hunk() {
    let fixture = Fixture::new();
    fixture.write("greeting.txt", "hello\nworld\n");
    fixture.commit("initial");
    fixture.write("greeting.txt", "hello\nongit\n");

    let repo = fixture.repo();
    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "greeting.txt")
        .expect("entry");

    let diff = diff::load(&repo, change, Side::Unstaged, 3).expect("diff");
    assert!(!diff.binary);
    assert_eq!(diff.old_total, 2);
    assert_eq!(diff.new_total, 2);
    assert_eq!(diff.hunks.len(), 1);
    let hunk = &diff.hunks[0];
    assert_eq!(hunk.old_start, 1);
    assert_eq!(hunk.old_count, 2);
    assert_eq!(hunk.new_count, 2);

    let added: Vec<_> = hunk
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["ongit"]);
    let removed: Vec<_> = hunk
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Del)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(removed, vec!["world"]);
}

#[test]
fn staged_diff_compares_index_against_head() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "a\n");
    fixture.commit("initial");
    fixture.write("file.txt", "b\n");
    fixture.git(&["add", "file.txt"]);
    fixture.write("file.txt", "c\n");

    let repo = fixture.repo();
    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    assert!(change.is_staged());
    assert!(change.is_unstaged());

    let staged = diff::load(&repo, change, Side::Staged, 3).expect("staged diff");
    let added: Vec<_> = staged.hunks[0]
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["b"]);

    let unstaged = diff::load(&repo, change, Side::Unstaged, 3).expect("unstaged diff");
    let added: Vec<_> = unstaged.hunks[0]
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["c"]);
}

#[test]
fn untracked_file_is_synthesised_as_all_added() {
    let fixture = Fixture::new();
    fixture.write("notes.md", "first\nsecond\n");

    let repo = fixture.repo();
    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "notes.md")
        .expect("entry");

    let diff = diff::load(&repo, change, Side::Unstaged, 3).expect("diff");
    assert_eq!(diff.old_total, 0);
    assert_eq!(diff.new_total, 2);
    assert_eq!(diff.hunks.len(), 1);
    let hunk = &diff.hunks[0];
    assert_eq!((hunk.old_count, hunk.new_count), (0, 2));
    assert!(hunk.lines.iter().all(|line| line.kind == LineKind::Add));
    assert_eq!(hunk.lines[0].new_no, Some(1));
    assert_eq!(hunk.lines[1].text, "second");
}

#[test]
fn rename_is_reported_with_original_path() {
    let fixture = Fixture::new();
    fixture.write("old.txt", "content\n");
    fixture.commit("initial");
    fixture.git(&["mv", "old.txt", "new.txt"]);

    let repo = fixture.repo();
    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "new.txt")
        .expect("renamed entry");
    assert_eq!(change.kind, Kind::Rename);
    assert_eq!(change.orig_path.as_deref(), Some("old.txt"));
    assert_eq!(change.badge(true), 'R');

    // The diff must be recognised as a pure rename, not as a new file.
    let diff = diff::load(&repo, change, Side::Staged, 3).expect("diff");
    assert_eq!(diff.old_path.as_deref(), Some("old.txt"));
    assert_eq!(diff.path, "new.txt");
    assert!(diff.hunks.is_empty());
}

#[test]
fn repo_discovery_works_from_subdirectory() {
    let fixture = Fixture::new();
    fixture.write("src/deep/file.txt", "x\n");
    fixture.commit("initial");

    let repo = Repo::discover(&fixture.root.join("src/deep")).expect("discover");
    assert_eq!(
        std::fs::canonicalize(repo.root()).unwrap(),
        std::fs::canonicalize(&fixture.root).unwrap()
    );
    let _ = Path::new(repo.git_dir());
}

#[test]
fn stage_and_unstage_file_moves_between_groups() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    fixture.write("file.txt", "two\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");

    ops::stage(&repo, &change.path).expect("stage");
    let staged = Status::load(&repo).expect("status");
    let change = staged
        .entries
        .iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    assert!(change.is_staged());
    assert!(!change.is_unstaged());

    ops::unstage(&repo, change).expect("unstage");
    let unstaged = Status::load(&repo).expect("status");
    let change = unstaged
        .entries
        .iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    assert!(!change.is_staged());
    assert!(change.is_unstaged());
}

#[test]
fn unstage_works_before_the_first_commit() {
    let fixture = Fixture::new();
    fixture.write("new.txt", "content\n");

    let repo = fixture.repo();
    ops::stage(&repo, "new.txt").expect("stage");
    let status = Status::load(&repo).expect("status");
    assert_eq!(status.staged().count(), 1);

    let change = status
        .entries
        .iter()
        .find(|c| c.path == "new.txt")
        .expect("entry");
    ops::unstage(&repo, change).expect("unstage");
    let status = Status::load(&repo).expect("status");
    assert_eq!(status.staged().count(), 0);
    assert!(status.entries.iter().any(|c| c.kind == Kind::Untracked));
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("new.txt")).unwrap(),
        "content\n"
    );
}

#[test]
fn discard_restores_tracked_file_from_index() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    fixture.write("file.txt", "two\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    ops::discard(&repo, &change).expect("discard");

    assert_eq!(
        std::fs::read_to_string(fixture.root.join("file.txt")).unwrap(),
        "one\n"
    );
}

#[test]
fn commit_runs_hooks_and_reports_failures() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    fixture.write("file.txt", "two\n");
    fixture.git(&["add", "file.txt"]);

    let hook = fixture.root.join(".git/hooks/pre-commit");
    std::fs::write(&hook, "#!/bin/sh\necho 'hook says no' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();

    let repo = fixture.repo();
    let error = ops::commit(&repo, "second", false).expect_err("hook should fail");
    assert!(
        error.to_string().contains("hook says no"),
        "unexpected error: {error}"
    );

    std::fs::remove_file(&hook).unwrap();
    let oid = ops::commit(&repo, "second", false).expect("commit");
    assert!(!oid.is_empty());
    let log = repo.read(&["log", "-1", "--format=%s"]).unwrap();
    assert_eq!(String::from_utf8_lossy(&log).trim(), "second");
}

#[test]
fn amend_replaces_head_commit() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("first");
    fixture.write("file.txt", "two\n");
    fixture.git(&["add", "file.txt"]);

    let repo = fixture.repo();
    ops::commit(&repo, "second", true).expect("amend");
    let count = repo.read(&["rev-list", "--count", "HEAD"]).unwrap();
    assert_eq!(String::from_utf8_lossy(&count).trim(), "1");
    let log = repo.read(&["log", "-1", "--format=%s"]).unwrap();
    assert_eq!(String::from_utf8_lossy(&log).trim(), "second");
}

#[test]
fn partial_staging_of_one_added_line() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "alpha\nbeta\nold\ndelta\n");
    fixture.commit("initial");
    fixture.write("file.txt", "alpha\nbeta\nnew\ndelta\nextra\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");

    let before = diff::load(&repo, &change, Side::Unstaged, 3).expect("diff");
    let new_index = before.hunks[0]
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Add && line.text == "new")
        .expect("new line");

    let patch = patch::build(
        &before,
        &[HunkSelection {
            hunk: 0,
            lines: Some(vec![new_index]),
        }],
        Direction::Stage,
    )
    .expect("patch");
    ops::apply_patch(&repo, &patch, true).expect("apply");

    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    assert!(change.is_staged());
    assert!(change.is_unstaged());

    let staged = diff::load(&repo, change, Side::Staged, 3).expect("staged diff");
    let added: Vec<_> = staged.hunks[0]
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["new"]);

    let unstaged = diff::load(&repo, change, Side::Unstaged, 3).expect("unstaged diff");
    let added: Vec<_> = unstaged.hunks[0]
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["extra"]);
}

#[test]
fn partial_unstaging_and_discarding_selected_lines() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "alpha\nbeta\nold\ndelta\n");
    fixture.commit("initial");
    fixture.write("file.txt", "alpha\nbeta\nnew\ndelta\nextra\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");

    // Stage everything first.
    ops::stage(&repo, &change.path).expect("stage");
    let staged_change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");

    let staged_diff = diff::load(&repo, &staged_change, Side::Staged, 3).expect("staged diff");
    let new_index = staged_diff.hunks[0]
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Add && line.text == "new")
        .expect("new line");
    let patch = patch::build(
        &staged_diff,
        &[HunkSelection {
            hunk: 0,
            lines: Some(vec![new_index]),
        }],
        Direction::Unstage,
    )
    .expect("patch");
    ops::apply_patch(&repo, &patch, true).expect("unstage selected");

    let status = Status::load(&repo).expect("status");
    let change = status
        .entries
        .iter()
        .find(|c| c.path == "file.txt")
        .expect("entry");
    let staged = diff::load(&repo, change, Side::Staged, 3).expect("staged diff");
    let added: Vec<_> = staged.hunks[0]
        .lines
        .iter()
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(added, vec!["extra"]);

    // Discard the remaining staged addition from the working tree as well.
    let unstaged = diff::load(&repo, change, Side::Unstaged, 3).expect("unstaged diff");
    let new_index = unstaged.hunks[0]
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Add && line.text == "new")
        .expect("new line");
    let patch = patch::build(
        &unstaged,
        &[HunkSelection {
            hunk: 0,
            lines: Some(vec![new_index]),
        }],
        Direction::Discard,
    )
    .expect("patch");
    ops::apply_patch(&repo, &patch, false).expect("discard selected");
    let contents = std::fs::read_to_string(fixture.root.join("file.txt")).unwrap();
    assert!(!contents.contains("new"), "contents: {contents}");
}

fn bare_remote(fixture: &Fixture) -> TempDir {
    let remote = TempDir::new().expect("remote dir");
    let output = Command::new("git")
        .args(["init", "--bare", "-q"])
        .arg(remote.path())
        .output()
        .expect("init bare remote");
    assert!(output.status.success());
    let output = Command::new("git")
        .arg("-C")
        .arg(remote.path())
        .args(["symbolic-ref", "HEAD", "refs/heads/main"])
        .output()
        .expect("set bare HEAD");
    assert!(output.status.success());
    fixture.git(&[
        "remote",
        "add",
        "origin",
        remote.path().to_str().expect("utf-8 path"),
    ]);
    fixture.git(&["push", "-q", "-u", "origin", "main"]);
    remote
}

#[test]
fn fetch_updates_remote_tracking_branch() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    let remote = bare_remote(&fixture);

    let clone = TempDir::new().expect("clone dir");
    let output = Command::new("git")
        .args(["clone", "-q"])
        .arg(remote.path())
        .arg(clone.path())
        .output()
        .expect("clone");
    assert!(output.status.success());
    let clone = clone.path();
    Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["config", "user.name", "other"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["config", "user.email", "other@example.com"])
        .output()
        .unwrap();
    std::fs::write(clone.join("file.txt"), "two\n").unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["commit", "-q", "-am", "second"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["push", "-q", "origin", "main"])
        .output()
        .unwrap();

    let repo = fixture.repo();
    ops::fetch(&repo).expect("fetch");
    let local = repo
        .read(&["rev-parse", "origin/main"])
        .expect("remote ref");
    let other = Command::new("git")
        .arg("-C")
        .arg(clone)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("other head");
    assert_eq!(local, other.stdout);
    let status = Status::load(&repo).expect("status");
    assert_eq!(status.branch.behind, 1);
}

#[test]
fn pull_fast_forwards_the_current_branch() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    let remote = bare_remote(&fixture);

    let clone = TempDir::new().expect("clone dir");
    Command::new("git")
        .args(["clone", "-q"])
        .arg(remote.path())
        .arg(clone.path())
        .output()
        .expect("clone");
    Command::new("git")
        .arg("-C")
        .arg(clone.path())
        .args(["config", "user.name", "other"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone.path())
        .args(["config", "user.email", "other@example.com"])
        .output()
        .unwrap();
    std::fs::write(clone.path().join("file.txt"), "two\n").unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone.path())
        .args(["commit", "-q", "-am", "second"])
        .output()
        .unwrap();
    Command::new("git")
        .arg("-C")
        .arg(clone.path())
        .args(["push", "-q", "origin", "main"])
        .output()
        .unwrap();

    let repo = fixture.repo();
    ops::pull(&repo).expect("pull");
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("file.txt")).unwrap(),
        "two\n"
    );
    let status = Status::load(&repo).expect("status");
    assert_eq!(status.branch.behind, 0);
}

#[test]
fn push_sends_the_current_branch_upstream() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "one\n");
    fixture.commit("initial");
    let remote = bare_remote(&fixture);

    fixture.write("file.txt", "two\n");
    fixture.commit("second");
    let repo = fixture.repo();
    ops::push(&repo).expect("push");

    let local = repo.read(&["rev-parse", "HEAD"]).expect("local head");
    let pushed = Command::new("git")
        .arg("-C")
        .arg(remote.path())
        .args(["rev-parse", "main"])
        .output()
        .expect("remote head");
    assert_eq!(local, pushed.stdout);
}

#[test]
fn graph_lists_commits_and_commit_detail_includes_patch() {
    let fixture = Fixture::new();
    fixture.write("first.txt", "one\n");
    fixture.commit("first");
    fixture.write("second.txt", "two\n");
    fixture.commit("second");
    fixture.write("third.txt", "three\n");
    fixture.commit("third");

    let repo = fixture.repo();
    let graph = Graph::load(&repo, 10).expect("graph");
    assert_eq!(graph.commit_count(), 3);
    assert!(graph.first_commit().is_some());
    assert_eq!(
        graph
            .lines
            .iter()
            .filter(|line| line.hash.is_some())
            .count(),
        3
    );

    let third = graph
        .lines
        .iter()
        .find(|line| line.subject == "third")
        .expect("third commit");
    let hash = third.hash.clone().expect("hash");
    let detail = CommitDetail::load(&repo, &hash).expect("detail");
    assert!(detail.message.contains("third"));
    let patch = detail.diff.join("\n");
    assert!(patch.contains("third.txt"));
    assert!(patch.contains("+three"));
}

#[test]
fn staging_and_discarding_ignore_wildcards_in_file_names() {
    let fixture = Fixture::new();
    fixture.write("report [final].txt", "one\n");
    fixture.write("report f.txt", "two\n");
    fixture.commit("initial");
    fixture.write("report [final].txt", "ONE\n");
    fixture.write("report f.txt", "TWO\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|change| change.path == "report [final].txt")
        .expect("entry");
    ops::stage(&repo, &change.path).expect("stage");

    // `report [final].txt` is a wildcard pathspec that also matches
    // `report f.txt`; git must see both names literally.
    let status = Status::load(&repo).expect("status");
    let staged: Vec<&str> = status.staged().map(|change| change.path.as_str()).collect();
    assert_eq!(staged, vec!["report [final].txt"]);

    let sibling = status
        .entries
        .iter()
        .find(|change| change.path == "report f.txt")
        .expect("sibling entry");
    assert!(sibling.is_unstaged());
    ops::discard(&repo, sibling).expect("discard");

    assert_eq!(
        std::fs::read_to_string(fixture.root.join("report [final].txt")).unwrap(),
        "ONE\n"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.root.join("report f.txt")).unwrap(),
        "two\n"
    );
}

#[test]
fn partial_staging_works_for_non_ascii_paths() {
    let fixture = Fixture::new();
    fixture.write("日本語 ファイル.txt", "hello\nworld\n");
    fixture.commit("initial");
    fixture.write("日本語 ファイル.txt", "hello\nchanged\n");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|change| change.path == "日本語 ファイル.txt")
        .expect("entry");

    // git quotes non-ASCII paths in diff headers; the parsed path must still
    // be the plain name the index knows about.
    let diff = diff::load(&repo, &change, Side::Unstaged, 3).expect("diff");
    assert_eq!(diff.path, "日本語 ファイル.txt");

    let added = diff.hunks[0]
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Add)
        .expect("added line");
    let patch = patch::build(
        &diff,
        &[HunkSelection {
            hunk: 0,
            lines: Some(vec![added]),
        }],
        Direction::Stage,
    )
    .expect("patch");
    ops::apply_patch(&repo, &patch, true).expect("apply");

    let blob = repo
        .read(&["cat-file", "-p", ":日本語 ファイル.txt"])
        .expect("index blob");
    assert_eq!(
        String::from_utf8_lossy(&blob),
        "hello\nworld\nchanged\n",
        "staging an added line must reach the file with the non-ASCII name"
    );
}

#[test]
fn partial_staging_keeps_a_missing_final_newline() {
    let fixture = Fixture::new();
    fixture.write("file.txt", "a");
    fixture.commit("initial");
    fixture.write("file.txt", "a\nb");

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|change| change.path == "file.txt")
        .expect("entry");
    let diff = diff::load(&repo, &change, Side::Unstaged, 3).expect("diff");
    let added = diff.hunks[0]
        .lines
        .iter()
        .position(|line| line.kind == LineKind::Add && line.text == "b")
        .expect("added line");

    let patch = patch::build(
        &diff,
        &[HunkSelection {
            hunk: 0,
            lines: Some(vec![added]),
        }],
        Direction::Stage,
    )
    .expect("patch");
    ops::apply_patch(&repo, &patch, true).expect("apply");

    // A subset cannot express the newline that ends the first line, so the
    // whole hunk is staged; the result must be "a\nb", never "ab".
    let blob = repo
        .read(&["cat-file", "-p", ":file.txt"])
        .expect("index blob");
    assert_eq!(String::from_utf8_lossy(&blob), "a\nb");
}

#[test]
fn unstage_restores_a_staged_rename() {
    let fixture = Fixture::new();
    fixture.write("old.txt", "x\n");
    fixture.commit("initial");
    fixture.git(&["mv", "old.txt", "new.txt"]);

    let repo = fixture.repo();
    let change = Status::load(&repo)
        .expect("status")
        .entries
        .into_iter()
        .find(|change| change.path == "new.txt")
        .expect("entry");
    assert_eq!(change.kind, Kind::Rename);
    assert_eq!(change.orig_path.as_deref(), Some("old.txt"));

    ops::unstage(&repo, &change).expect("unstage");

    let status = Status::load(&repo).expect("status");
    assert_eq!(
        status.staged().count(),
        0,
        "the deletion must be unstaged too"
    );
    assert!(
        status
            .entries
            .iter()
            .any(|change| change.path == "old.txt" && !change.is_staged()),
        "old.txt should be an unstaged deletion, not a staged one"
    );
}

#[test]
fn unstage_all_works_before_the_first_commit() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "a\n");
    fixture.write("sub/b.txt", "b\n");
    fixture.git(&["add", "-A"]);

    let repo = fixture.repo();
    assert_eq!(Status::load(&repo).expect("status").staged().count(), 2);
    ops::unstage_all(&repo).expect("unstage all");
    let status = Status::load(&repo).expect("status");
    assert_eq!(status.staged().count(), 0);
    assert!(
        status
            .entries
            .iter()
            .all(|change| change.kind == Kind::Untracked)
    );
}

#[test]
fn commit_detail_shows_the_patch_of_a_merge() {
    let fixture = Fixture::new();
    fixture.write("a.txt", "a\n");
    fixture.commit("base");
    fixture.git(&["checkout", "-q", "-b", "side"]);
    fixture.write("b.txt", "b\n");
    fixture.commit("side");
    fixture.git(&["checkout", "-q", "main"]);
    fixture.write("c.txt", "c\n");
    fixture.commit("main");
    fixture.git(&["merge", "--no-ff", "side", "-m", "merge"]);

    let repo = fixture.repo();
    let head = repo.read(&["rev-parse", "HEAD"]).expect("head");
    let hash = String::from_utf8_lossy(&head).trim().to_string();
    let detail = CommitDetail::load(&repo, &hash).expect("detail");
    let patch = detail.diff.join("\n");
    assert!(
        patch.contains("b.txt") && patch.contains("+b"),
        "a merge should be diffed against its first parent:\n{patch}"
    );
}
