//! Unified diff loading and parsing.
//!
//! Diffs are requested per file so the UI never has to hold a whole-tree diff
//! in memory. Untracked files have no diff in git, so their contents are read
//! from disk and synthesised as an all-added hunk.

use std::fs;

use anyhow::{Context, Result};

use super::Repo;
use super::status::{Change, Kind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Staged,
    Unstaged,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Add,
    Del,
    Note,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct Hunk {
    pub old_start: u32,
    pub old_count: u32,
    pub new_start: u32,
    pub new_count: u32,
    /// Text after the closing `@@`, usually the enclosing function.
    pub section: Option<String>,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Default)]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub binary: bool,
    pub mode_change: Option<String>,
    pub hunks: Vec<Hunk>,
    /// Number of lines in the file on each side; used by the overview ruler
    /// and the collapsed-context rows.
    pub old_total: usize,
    pub new_total: usize,
}

impl FileDiff {
    pub fn is_empty(&self) -> bool {
        !self.binary && self.hunks.iter().all(|hunk| hunk.lines.is_empty())
    }

    /// Total rendered lines including hunk headers.
    pub fn line_count(&self) -> usize {
        self.hunks
            .iter()
            .map(|hunk| 1 + hunk.lines.len())
            .sum::<usize>()
    }
}

/// Load the diff for one change. `side` decides whether the index or the
/// working tree is compared against HEAD.
pub fn load(repo: &Repo, change: &Change, side: Side, context: u32) -> Result<FileDiff> {
    if change.kind == Kind::Untracked && side == Side::Unstaged {
        return untracked(repo, change);
    }

    let context = format!("-U{context}");
    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--find-renames",
        context.as_str(),
    ];
    if side == Side::Staged {
        args.push("--cached");
    }
    args.push("--");
    args.push(&change.path);
    // A rename is invisible to `git diff` unless the original path is also in
    // the pathspec, and without it a rename shows up as a whole new file.
    if let Some(orig_path) = &change.orig_path {
        args.push(orig_path);
    }

    let stdout = repo.read(&args)?;
    let text = String::from_utf8_lossy(&stdout);
    let mut diff = parse(&text, &change.path);
    if diff.old_path.is_none() {
        diff.old_path = change.orig_path.clone();
    }
    let (old_total, new_total) = totals(repo, change, side);
    diff.old_total = old_total;
    diff.new_total = new_total;
    Ok(diff)
}

fn totals(repo: &Repo, change: &Change, side: Side) -> (usize, usize) {
    match (change.kind, side) {
        (Kind::Untracked, _) => (0, worktree_lines(repo, &change.path)),
        (_, Side::Staged) => {
            let old_path = change.orig_path.as_deref().unwrap_or(&change.path);
            (
                blob_lines(repo, &format!("HEAD:{old_path}")),
                blob_lines(repo, &format!(":{}", change.path)),
            )
        }
        (_, Side::Unstaged) => (
            blob_lines(repo, &format!(":{}", change.path)),
            worktree_lines(repo, &change.path),
        ),
    }
}

fn blob_lines(repo: &Repo, spec: &str) -> usize {
    repo.read(&["show", spec])
        .map(|bytes| String::from_utf8_lossy(&bytes).lines().count())
        .unwrap_or(0)
}

fn worktree_lines(repo: &Repo, path: &str) -> usize {
    fs::read(repo.root().join(path))
        .map(|bytes| String::from_utf8_lossy(&bytes).lines().count())
        .unwrap_or(0)
}

fn untracked(repo: &Repo, change: &Change) -> Result<FileDiff> {
    let path = repo.root().join(&change.path);
    let metadata =
        fs::metadata(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let mut diff = FileDiff {
        path: change.path.clone(),
        ..FileDiff::default()
    };

    const MAX_BYTES: u64 = 1024 * 1024;
    if !metadata.is_file() || metadata.len() > MAX_BYTES {
        diff.binary = true;
        return Ok(diff);
    }

    let bytes = fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let sample = &bytes[..bytes.len().min(8000)];
    if sample.contains(&0) {
        diff.binary = true;
        return Ok(diff);
    }

    let text = String::from_utf8_lossy(&bytes);
    diff.new_total = text.lines().count();
    let mut hunk = Hunk {
        old_start: 0,
        old_count: 0,
        new_start: 1,
        new_count: 0,
        section: None,
        lines: Vec::new(),
    };
    let mut new_no = 1u32;
    for segment in text.split_inclusive('\n') {
        let line = segment.strip_suffix('\n').unwrap_or(segment);
        let line = line.strip_suffix('\r').unwrap_or(line);
        hunk.lines.push(DiffLine {
            kind: LineKind::Add,
            text: line.to_string(),
            old_no: None,
            new_no: Some(new_no),
        });
        new_no += 1;
    }
    hunk.new_count = new_no - 1;
    if !text.is_empty() && !text.ends_with('\n') {
        hunk.lines.push(DiffLine {
            kind: LineKind::Note,
            text: "\\ No newline at end of file".to_string(),
            old_no: None,
            new_no: None,
        });
    }
    if !hunk.lines.is_empty() {
        diff.hunks.push(hunk);
    }
    Ok(diff)
}

/// Parse unified diff text. Tolerant by design: anything that is not a hunk,
/// path or binary marker is skipped.
pub fn parse(text: &str, fallback_path: &str) -> FileDiff {
    let mut diff = FileDiff {
        path: fallback_path.to_string(),
        ..FileDiff::default()
    };
    let mut hunk: Option<Hunk> = None;
    let mut old_no = 0u32;
    let mut new_no = 0u32;

    for raw in text.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);

        if let Some(current) = hunk.as_mut() {
            let in_hunk = line.starts_with(' ')
                || line.starts_with('+')
                || line.starts_with('-')
                || line.starts_with('\\');
            if !in_hunk {
                diff.hunks.push(hunk.take().expect("hunk"));
            } else {
                match line.as_bytes()[0] {
                    b' ' => {
                        current.lines.push(DiffLine {
                            kind: LineKind::Context,
                            text: line[1..].to_string(),
                            old_no: Some(old_no),
                            new_no: Some(new_no),
                        });
                        old_no += 1;
                        new_no += 1;
                    }
                    b'+' => {
                        current.lines.push(DiffLine {
                            kind: LineKind::Add,
                            text: line[1..].to_string(),
                            old_no: None,
                            new_no: Some(new_no),
                        });
                        new_no += 1;
                    }
                    b'-' => {
                        current.lines.push(DiffLine {
                            kind: LineKind::Del,
                            text: line[1..].to_string(),
                            old_no: Some(old_no),
                            new_no: None,
                        });
                        old_no += 1;
                    }
                    b'\\' => {
                        current.lines.push(DiffLine {
                            kind: LineKind::Note,
                            text: line.to_string(),
                            old_no: None,
                            new_no: None,
                        });
                    }
                    _ => unreachable!("in_hunk only matches the cases above"),
                }
                continue;
            }
        }

        if line.starts_with("diff --git ") {
            continue;
        }
        if let Some(header) = parse_hunk_header(line) {
            let (old_start, old_count, new_start, new_count, section) = header;
            old_no = old_start;
            new_no = new_start;
            hunk = Some(Hunk {
                old_start,
                old_count,
                new_start,
                new_count,
                section,
                lines: Vec::new(),
            });
        } else if line.starts_with("Binary files ") || line.starts_with("GIT binary patch") {
            diff.binary = true;
        } else if let Some(rest) = line.strip_prefix("rename from ") {
            diff.old_path = Some(rest.to_string());
        } else if let Some(rest) = line.strip_prefix("rename to ") {
            diff.path = rest.to_string();
        } else if let Some(rest) = line.strip_prefix("old mode ") {
            diff.mode_change = Some(format!("mode {rest}"));
        } else if let Some(rest) = line.strip_prefix("new mode ") {
            diff.mode_change = Some(match diff.mode_change.take() {
                Some(old) => format!("{old} -> {rest}"),
                None => format!("mode {rest}"),
            });
        } else if let Some(rest) = line.strip_prefix("--- ") {
            if let Some(path) = strip_diff_path(rest) {
                diff.old_path = Some(path);
            }
        } else if let Some(path) = line.strip_prefix("+++ ").and_then(strip_diff_path) {
            diff.path = path;
        }
    }

    if let Some(current) = hunk {
        diff.hunks.push(current);
    }
    diff
}

fn strip_diff_path(raw: &str) -> Option<String> {
    // Strip the trailing tab that git adds for paths containing spaces,
    // e.g. "+++ b/my file\t2024-01-01". Quoted paths have no tab.
    let path = raw.split('\t').next().unwrap_or(raw);
    // git writes the a/ b/ prefix inside the quotes, so unquote first.
    let path = unquote(path);
    if path == "/dev/null" {
        return None;
    }
    let path = path
        .strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(&path);
    Some(path.to_string())
}

/// Decode a C-quoted path such as `"a/\346\227\245.txt"`.
///
/// Git quotes paths that contain non-ASCII bytes (the `core.quotePath`
/// default), quotes, backslashes and control characters. Escapes are defined
/// over bytes, so this collects bytes and only decodes UTF-8 at the end; a
/// path that is not valid UTF-8 falls back to a lossy conversion.
fn unquote(path: &str) -> String {
    let Some(inner) = path
        .strip_prefix('"')
        .and_then(|path| path.strip_suffix('"'))
    else {
        return path.to_string();
    };
    let bytes = inner.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' || index + 1 >= bytes.len() {
            out.push(bytes[index]);
            index += 1;
            continue;
        }
        let escaped = bytes[index + 1];
        match escaped {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'a' => out.push(0x07),
            b'b' => out.push(0x08),
            b'f' => out.push(0x0c),
            b'v' => out.push(0x0b),
            b'"' => out.push(b'"'),
            b'\\' => out.push(b'\\'),
            b'0'..=b'7' => {
                // Up to three octal digits encode one byte.
                let mut value = u32::from(escaped - b'0');
                let mut digits = 1;
                while digits < 3 {
                    let Some(&next) = bytes.get(index + 1 + digits) else {
                        break;
                    };
                    if !next.is_ascii_digit() || next > b'7' {
                        break;
                    }
                    value = value * 8 + u32::from(next - b'0');
                    digits += 1;
                }
                out.push(value as u8);
                index += 1 + digits;
                continue;
            }
            other => {
                out.push(b'\\');
                out.push(other);
            }
        }
        index += 2;
    }
    match String::from_utf8(out) {
        Ok(path) => path,
        Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
    }
}

fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32, Option<String>)> {
    let rest = line.strip_prefix("@@ ")?;
    let (ranges, section) = match rest.split_once(" @@") {
        Some((ranges, section)) => (ranges, section.trim()),
        None => (rest, ""),
    };
    let mut parts = ranges.split_whitespace();
    let old = parts.next()?.strip_prefix('-')?;
    let new = parts.next()?.strip_prefix('+')?;
    let (old_start, old_count) = parse_range(old)?;
    let (new_start, new_count) = parse_range(new)?;
    let section = (!section.is_empty()).then(|| section.to_string());
    Some((old_start, old_count, new_start, new_count, section))
}

fn parse_range(raw: &str) -> Option<(u32, u32)> {
    let (start, count) = raw.split_once(',').unwrap_or((raw, "1"));
    Some((start.parse().ok()?, count.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
diff --git a/src/main.rs b/src/main.rs
index 1111111..2222222 100644
--- a/src/main.rs
+++ b/src/main.rs
@@ -1,3 +1,4 @@ fn main() {
 fn main() {
-    println!(\"old\");
+    println!(\"new\");
+    println!(\"extra\");
 }
";

    #[test]
    fn parses_hunk_with_numbers() {
        let diff = parse(SAMPLE, "src/main.rs");
        assert_eq!(diff.hunks.len(), 1);
        let hunk = &diff.hunks[0];
        assert_eq!((hunk.old_start, hunk.old_count), (1, 3));
        assert_eq!((hunk.new_start, hunk.new_count), (1, 4));
        assert_eq!(hunk.section.as_deref(), Some("fn main() {"));

        let kinds: Vec<_> = hunk.lines.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            vec![
                LineKind::Context,
                LineKind::Del,
                LineKind::Add,
                LineKind::Add,
                LineKind::Context,
            ]
        );
        assert_eq!(hunk.lines[0].old_no, Some(1));
        assert_eq!(hunk.lines[0].new_no, Some(1));
        assert_eq!(hunk.lines[1].old_no, Some(2));
        assert_eq!(hunk.lines[1].new_no, None);
        assert_eq!(hunk.lines[2].old_no, None);
        assert_eq!(hunk.lines[2].new_no, Some(2));
        assert_eq!(hunk.lines[5 - 1].old_no, Some(3));
        assert_eq!(hunk.lines[5 - 1].new_no, Some(4));
    }

    #[test]
    fn parses_new_file_hunk() {
        let text = "\
diff --git a/new.txt b/new.txt
new file mode 100644
index 0000000..2222222
--- /dev/null
+++ b/new.txt
@@ -0,0 +1,2 @@
+hello
+world
";
        let diff = parse(text, "new.txt");
        assert_eq!(diff.path, "new.txt");
        assert_eq!(diff.hunks.len(), 1);
        let hunk = &diff.hunks[0];
        assert_eq!(hunk.old_start, 0);
        assert_eq!(hunk.old_count, 0);
        assert_eq!(hunk.new_count, 2);
        assert_eq!(hunk.lines[0].new_no, Some(1));
    }

    #[test]
    fn parses_rename_and_binary() {
        let rename = "\
diff --git a/old.txt b/new.txt
similarity index 100%
rename from old.txt
rename to new.txt
";
        let diff = parse(rename, "new.txt");
        assert_eq!(diff.old_path.as_deref(), Some("old.txt"));
        assert_eq!(diff.path, "new.txt");

        let binary = "\
diff --git a/logo.png b/logo.png
index 1111111..2222222 100644
Binary files a/logo.png and b/logo.png differ
";
        assert!(parse(binary, "logo.png").binary);
    }

    #[test]
    fn parses_multiple_hunks() {
        let text = "\
--- a/f
+++ b/f
@@ -1,2 +1,2 @@
-a
+b
@@ -10,2 +10,3 @@
 c
+d
 e
";
        let diff = parse(text, "f");
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[1].old_start, 10);
        assert_eq!(diff.hunks[1].lines.len(), 3);
        assert_eq!(diff.hunks[1].lines[1].new_no, Some(11));
    }

    #[test]
    fn parses_no_newline_note() {
        let text = "\
--- a/f
+++ b/f
@@ -1 +1 @@
-a
\\ No newline at end of file
+b
\\ No newline at end of file
";
        let diff = parse(text, "f");
        let kinds: Vec<_> = diff.hunks[0].lines.iter().map(|l| l.kind).collect();
        assert_eq!(
            kinds,
            vec![LineKind::Del, LineKind::Note, LineKind::Add, LineKind::Note]
        );
    }

    #[test]
    fn mode_change_is_captured() {
        let text = "\
diff --git a/run.sh b/run.sh
old mode 100644
new mode 100755
";
        let diff = parse(text, "run.sh");
        assert_eq!(diff.mode_change.as_deref(), Some("mode 100644 -> 100755"));
    }

    #[test]
    fn decodes_quoted_non_ascii_paths() {
        // git quotes paths that contain non-ASCII bytes (core.quotePath is on
        // by default), with the a/ b/ prefix inside the quotes.
        let text = "\
diff --git \"a/\\346\\227\\245.txt\" \"b/\\346\\227\\245.txt\"
--- \"a/\\346\\227\\245.txt\"
+++ \"b/\\346\\227\\245.txt\"
@@ -1 +1 @@
-old
+new
";
        let diff = parse(text, "\\346\\227\\245.txt");
        assert_eq!(diff.path, "日.txt");
        assert_eq!(diff.old_path.as_deref(), Some("日.txt"));
    }

    #[test]
    fn decodes_quoted_paths_with_escapes() {
        let text = "+++ \"b/quote\\\"name\\tfile.txt\"\n";
        let diff = parse(text, "fallback");
        assert_eq!(diff.path, "quote\"name\tfile.txt");
    }

    #[test]
    fn strips_the_prefix_from_an_unquoted_path_with_spaces() {
        let text = "+++ b/my file.txt\t2026-01-01\n";
        let diff = parse(text, "fallback");
        assert_eq!(diff.path, "my file.txt");
    }
}
