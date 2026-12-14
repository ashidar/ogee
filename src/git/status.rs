//! Parser for `git status --porcelain=v2 --branch -z`.
//!
//! The v2 format is stable and NUL-separated in `-z` mode, including the
//! `# branch.*` header records. Paths are never quoted in this mode, so
//! filenames with spaces, quotes or newlines are handled without extra work.

use anyhow::Result;

use super::Repo;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Rename,
    Copy,
    Unmerged,
    Untracked,
}

#[derive(Debug, Clone, Default)]
pub struct Branch {
    /// Current branch name, or `None` for a detached HEAD.
    pub head: Option<String>,
    pub oid: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub detached: bool,
}

#[derive(Debug, Clone)]
pub struct Change {
    /// Repository-relative path of the file in its current (new) location.
    pub path: String,
    /// Original path for renames and copies.
    pub orig_path: Option<String>,
    /// Index status letter (`.` when unchanged).
    pub index: char,
    /// Working tree status letter (`.` when unchanged).
    pub worktree: char,
    pub kind: Kind,
    pub submodule: bool,
}

impl Change {
    /// Appears under "Staged Changes".
    pub fn is_staged(&self) -> bool {
        self.kind != Kind::Unmerged && self.index != '.' && self.index != '?'
    }

    /// Appears under "Changes" (working tree, untracked and conflicted files).
    pub fn is_unstaged(&self) -> bool {
        self.kind == Kind::Unmerged || self.kind == Kind::Untracked || self.worktree != '.'
    }

    /// Status letter to show in the list for a given section.
    pub fn badge(&self, staged: bool) -> char {
        if staged {
            self.index
        } else if self.kind == Kind::Untracked {
            '?'
        } else if self.kind == Kind::Unmerged {
            'U'
        } else {
            self.worktree
        }
    }

    /// Human readable role of the change, e.g. "both modified".
    pub fn description(&self) -> &'static str {
        match (self.index, self.worktree) {
            ('A', 'A') => "added by both",
            ('D', 'D') => "deleted by both",
            ('U', 'U') => "both modified",
            ('A', 'U') => "added by us",
            ('D', 'U') => "deleted by us",
            ('U', 'D') => "deleted by them",
            ('U', 'A') => "added by them",
            _ => match self.kind {
                Kind::Untracked => "untracked",
                Kind::Rename => "renamed",
                Kind::Copy => "copied",
                Kind::Unmerged => "unmerged",
                Kind::Normal => "modified",
            },
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Status {
    pub branch: Branch,
    pub entries: Vec<Change>,
}

impl Status {
    pub fn load(repo: &Repo) -> Result<Self> {
        let raw = repo.read(&[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ])?;
        Ok(parse(&raw))
    }

    pub fn staged(&self) -> impl Iterator<Item = &Change> {
        self.entries.iter().filter(|c| c.is_staged())
    }

    pub fn unstaged(&self) -> impl Iterator<Item = &Change> {
        self.entries.iter().filter(|c| c.is_unstaged())
    }
}

/// Parse raw porcelain v2 output. Unknown records are ignored so that a newer
/// git version cannot break the UI.
pub fn parse(raw: &[u8]) -> Status {
    let mut status = Status::default();
    let mut tokens = raw.split(|byte| *byte == 0);

    while let Some(token) = tokens.next() {
        if token.is_empty() {
            continue;
        }
        let record = String::from_utf8_lossy(token);

        if let Some(rest) = record.strip_prefix("# branch.") {
            parse_header(&mut status.branch, rest);
            continue;
        }

        match record.as_bytes()[0] {
            b'1' => {
                if let Some(change) = parse_ordinary(&record) {
                    status.entries.push(change);
                }
            }
            b'2' => {
                // In -z mode the original path is the next NUL-separated token.
                let orig = tokens
                    .next()
                    .map(|path| String::from_utf8_lossy(path).into_owned());
                if let Some(mut change) = parse_rename(&record) {
                    change.orig_path = orig.filter(|orig| *orig != change.path);
                    status.entries.push(change);
                }
            }
            b'u' => {
                if let Some(change) = parse_unmerged(&record) {
                    status.entries.push(change);
                }
            }
            b'?' => {
                if let Some(path) = record.get(2..) {
                    status.entries.push(Change {
                        path: path.to_string(),
                        orig_path: None,
                        index: '.',
                        worktree: '?',
                        kind: Kind::Untracked,
                        submodule: false,
                    });
                }
            }
            // '!' ignored files are not requested, but tolerate them.
            _ => {}
        }
    }

    status
}

fn parse_header(branch: &mut Branch, rest: &str) {
    let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
    match key {
        "oid" => {
            if value != "(initial)" {
                branch.oid = Some(value.to_string());
            }
        }
        "head" => {
            if value == "(detached)" {
                branch.detached = true;
                branch.head = None;
            } else {
                branch.head = Some(value.to_string());
            }
        }
        "upstream" => branch.upstream = Some(value.to_string()),
        "ab" => {
            // "+<ahead> -<behind>"
            for part in value.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    branch.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    branch.behind = n.parse().unwrap_or(0);
                }
            }
        }
        _ => {}
    }
}

/// `1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>`
fn parse_ordinary(record: &str) -> Option<Change> {
    let parts: Vec<&str> = record.splitn(9, ' ').collect();
    let xy = parts.get(1)?;
    let sub = parts.get(2).copied().unwrap_or("N...");
    let path = *parts.get(8)?;
    if path.is_empty() {
        return None;
    }
    Some(Change {
        path: path.to_string(),
        orig_path: None,
        index: status_char(xy, 0),
        worktree: status_char(xy, 1),
        kind: Kind::Normal,
        submodule: sub.starts_with('S'),
    })
}

/// `2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>`
fn parse_rename(record: &str) -> Option<Change> {
    let parts: Vec<&str> = record.splitn(10, ' ').collect();
    let xy = parts.get(1)?;
    let sub = parts.get(2).copied().unwrap_or("N...");
    let score = parts.get(8).copied().unwrap_or("");
    let path = *parts.get(9)?;
    if path.is_empty() {
        return None;
    }
    Some(Change {
        path: path.to_string(),
        orig_path: None,
        index: status_char(xy, 0),
        worktree: status_char(xy, 1),
        kind: if score.starts_with('C') {
            Kind::Copy
        } else {
            Kind::Rename
        },
        submodule: sub.starts_with('S'),
    })
}

/// `u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>`
fn parse_unmerged(record: &str) -> Option<Change> {
    let parts: Vec<&str> = record.splitn(11, ' ').collect();
    let xy = parts.get(1)?;
    let sub = parts.get(2).copied().unwrap_or("N...");
    let path = *parts.get(10)?;
    if path.is_empty() {
        return None;
    }
    Some(Change {
        path: path.to_string(),
        orig_path: None,
        index: status_char(xy, 0),
        worktree: status_char(xy, 1),
        kind: Kind::Unmerged,
        submodule: sub.starts_with('S'),
    })
}

fn status_char(xy: &str, index: usize) -> char {
    xy.chars().nth(index).unwrap_or('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_str(records: &[&str]) -> Status {
        let mut raw = Vec::new();
        for record in records {
            raw.extend_from_slice(record.as_bytes());
            raw.push(0);
        }
        parse(&raw)
    }

    #[test]
    fn parses_branch_headers() {
        let status = parse_str(&[
            "# branch.oid abc123",
            "# branch.head main",
            "# branch.upstream origin/main",
            "# branch.ab +2 -1",
        ]);
        assert_eq!(status.branch.head.as_deref(), Some("main"));
        assert_eq!(status.branch.upstream.as_deref(), Some("origin/main"));
        assert_eq!(status.branch.ahead, 2);
        assert_eq!(status.branch.behind, 1);
        assert!(!status.branch.detached);
    }

    #[test]
    fn parses_detached_head() {
        let status = parse_str(&["# branch.oid abc123", "# branch.head (detached)"]);
        assert!(status.branch.detached);
        assert_eq!(status.branch.head, None);
    }

    #[test]
    fn parses_modified_staged_and_untracked() {
        let status = parse_str(&[
            "# branch.head main",
            "1 .M N... 100644 100644 100644 aaa bbb src/main.rs",
            "1 M. N... 100644 100644 100644 aaa bbb README.md",
            "? notes.md",
        ]);
        assert_eq!(status.entries.len(), 3);

        let modified = &status.entries[0];
        assert_eq!(modified.path, "src/main.rs");
        assert_eq!(modified.index, '.');
        assert_eq!(modified.worktree, 'M');
        assert!(!modified.is_staged());
        assert!(modified.is_unstaged());

        let staged = &status.entries[1];
        assert!(staged.is_staged());
        assert!(!staged.is_unstaged());

        let untracked = &status.entries[2];
        assert_eq!(untracked.kind, Kind::Untracked);
        assert_eq!(untracked.badge(false), '?');
    }

    #[test]
    fn staged_and_unstaged_at_once_is_listed_twice() {
        let status = parse_str(&["1 MM N... 100644 100644 100644 aaa bbb file.txt"]);
        let change = &status.entries[0];
        assert!(change.is_staged());
        assert!(change.is_unstaged());
        assert_eq!(change.badge(true), 'M');
        assert_eq!(change.badge(false), 'M');
    }

    #[test]
    fn parses_rename_with_original_path() {
        let status = parse_str(&[
            "2 R. N... 100644 100644 100644 aaa bbb R100 new.txt",
            "old.txt",
        ]);
        let change = &status.entries[0];
        assert_eq!(change.path, "new.txt");
        assert_eq!(change.orig_path.as_deref(), Some("old.txt"));
        assert_eq!(change.kind, Kind::Rename);
        assert_eq!(change.badge(true), 'R');
    }

    #[test]
    fn parses_unmerged_entry() {
        let status = parse_str(&["u UU N... 100644 100644 100644 100644 aaa bbb ccc conflict.txt"]);
        let change = &status.entries[0];
        assert_eq!(change.kind, Kind::Unmerged);
        assert!(change.is_unstaged());
        assert!(!change.is_staged());
        assert_eq!(change.badge(false), 'U');
        assert_eq!(change.description(), "both modified");
    }

    #[test]
    fn keeps_paths_with_spaces() {
        let status = parse_str(&["1 .M N... 100644 100644 100644 aaa bbb a file with spaces.txt"]);
        assert_eq!(status.entries[0].path, "a file with spaces.txt");
    }

    #[test]
    fn ignores_unknown_records() {
        let status = parse_str(&[
            "# something.else value",
            "1 .M N... 100644 100644 100644 aaa bbb f",
        ]);
        assert_eq!(status.entries.len(), 1);
    }

    #[test]
    fn describes_both_added_sides_the_way_git_does() {
        let status = parse_str(&[
            "u AU N... 100644 100644 100644 100644 aaaa bbbb cccc ours.txt",
            "u UA N... 100644 100644 100644 100644 aaaa bbbb cccc theirs.txt",
        ]);
        assert_eq!(status.entries[0].description(), "added by us");
        assert_eq!(status.entries[1].description(), "added by them");
    }
}
