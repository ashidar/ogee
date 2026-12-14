//! Patch construction for partial staging.
//!
//! Only the selected lines are turned into a patch; everything else in the
//! hunk is either dropped or converted into context, depending on whether it
//! exists in the side the patch is applied to:
//!
//! | direction | unselected `+` | unselected `-` |
//! |-----------|----------------|----------------|
//! | stage     | drop           | context        |
//! | unstage   | context        | drop           |
//! | discard   | context        | drop           |
//!
//! Unstage and discard build the *reverse* patch and apply it forwards, which
//! is why their rows are flipped (`+` becomes `-` and vice versa).

use super::diff::{FileDiff, Hunk, LineKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Stage,
    Unstage,
    Discard,
}

impl Direction {
    pub fn cached(self) -> bool {
        self != Direction::Discard
    }
}

/// One hunk to include. `lines: None` means the whole hunk.
#[derive(Debug, Clone)]
pub struct HunkSelection {
    pub hunk: usize,
    pub lines: Option<Vec<usize>>,
}

/// Build a unified patch for the selection, or `None` when nothing would be
/// applied.
pub fn build(diff: &FileDiff, selection: &[HunkSelection], direction: Direction) -> Option<String> {
    let mut hunks = String::new();
    let mut any = false;

    for selected in selection {
        let hunk = diff.hunks.get(selected.hunk)?;
        let (mut body, mut old_count, mut new_count, corrupt) =
            emit_hunk(hunk, selected.lines.as_deref(), direction);
        if corrupt {
            // A subset of the lines cannot express a hunk whose old side ends
            // without a newline: `git apply` would join the context line and
            // the following addition into one. Stage the whole hunk instead.
            (body, old_count, new_count, _) = emit_hunk(hunk, None, direction);
        }

        if old_count == 0 && new_count == 0 {
            continue;
        }

        let (old_start, new_start) = match direction {
            Direction::Stage => (hunk.old_start, hunk.new_start),
            Direction::Unstage | Direction::Discard => (hunk.new_start, hunk.old_start),
        };
        hunks.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@"
        ));
        if let Some(section) = &hunk.section {
            hunks.push(' ');
            hunks.push_str(section);
        }
        hunks.push('\n');
        hunks.push_str(&body);
        any = true;
    }

    if !any {
        return None;
    }

    let a = quote_path("a/", &diff.path);
    let b = quote_path("b/", &diff.path);
    Some(format!("diff --git {a} {b}\n--- {a}\n+++ {b}\n{hunks}"))
}

/// Render one hunk body. `lines` selects individual rows; `None` takes the
/// whole hunk. The flag is set when the body would put an added or removed
/// line after a context line that has no trailing newline, which `git apply`
/// silently joins.
fn emit_hunk(
    hunk: &Hunk,
    lines: Option<&[usize]>,
    direction: Direction,
) -> (String, u32, u32, bool) {
    let mut body = String::new();
    let mut old_count = 0u32;
    let mut new_count = 0u32;
    let mut last_emitted = false;
    let mut last_was_context = false;
    let mut after_context_note = false;
    let mut corrupt = false;

    for (index, line) in hunk.lines.iter().enumerate() {
        let wanted = lines.map(|lines| lines.contains(&index)).unwrap_or(true);
        match (line.kind, direction) {
            (LineKind::Note, _) => {
                // The marker belongs to the preceding line; keep it only when
                // that line is part of the patch.
                if last_emitted {
                    body.push_str("\\ No newline at end of file\n");
                    if last_was_context {
                        after_context_note = true;
                    }
                }
            }
            (LineKind::Context, _) => {
                push(&mut body, ' ', &line.text);
                old_count += 1;
                new_count += 1;
                last_emitted = true;
                last_was_context = true;
            }
            (LineKind::Add, Direction::Stage) => {
                if wanted {
                    corrupt |= after_context_note;
                    push(&mut body, '+', &line.text);
                    new_count += 1;
                }
                last_emitted = wanted;
                last_was_context = false;
            }
            (LineKind::Add, _) => {
                // Reverse patch: remove the line from the index, or keep it
                // as context when it was not selected.
                if wanted {
                    corrupt |= after_context_note;
                    push(&mut body, '-', &line.text);
                    old_count += 1;
                    last_was_context = false;
                } else {
                    push(&mut body, ' ', &line.text);
                    old_count += 1;
                    new_count += 1;
                    last_was_context = true;
                }
                last_emitted = true;
            }
            (LineKind::Del, Direction::Stage) => {
                if wanted {
                    corrupt |= after_context_note;
                    push(&mut body, '-', &line.text);
                    old_count += 1;
                    last_was_context = false;
                } else {
                    push(&mut body, ' ', &line.text);
                    old_count += 1;
                    new_count += 1;
                    last_was_context = true;
                }
                last_emitted = true;
            }
            (LineKind::Del, _) => {
                if wanted {
                    corrupt |= after_context_note;
                    push(&mut body, '+', &line.text);
                    new_count += 1;
                }
                last_emitted = wanted;
                last_was_context = false;
            }
        }
    }

    (body, old_count, new_count, corrupt)
}

fn push(body: &mut String, sign: char, text: &str) {
    body.push(sign);
    body.push_str(text);
    body.push('\n');
}

/// Quote paths the way git expects in patch headers. Whitespace, quotes,
/// backslashes and control characters are escaped; plain UTF-8 paths work
/// unquoted and are left alone.
fn quote_path(prefix: &str, path: &str) -> String {
    let needs_quotes = path
        .chars()
        .any(|ch| ch.is_whitespace() || ch == '"' || ch == '\\' || ch.is_ascii_control());
    if !needs_quotes {
        return format!("{prefix}{path}");
    }

    let mut out = format!("\"{prefix}");
    for ch in path.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            ch if ch.is_ascii_control() => out.push_str(&format!("\\{:03o}", ch as u32)),
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::{DiffLine, Hunk};

    fn line(kind: LineKind, text: &str) -> DiffLine {
        DiffLine {
            kind,
            text: text.to_string(),
            old_no: None,
            new_no: None,
        }
    }

    fn diff() -> FileDiff {
        FileDiff {
            path: "file.txt".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 5,
                new_start: 1,
                new_count: 6,
                section: None,
                lines: vec![
                    line(LineKind::Context, "one"),
                    line(LineKind::Del, "two"),
                    line(LineKind::Add, "TWO"),
                    line(LineKind::Add, "extra"),
                    line(LineKind::Context, "three"),
                ],
            }],
            ..FileDiff::default()
        }
    }

    #[test]
    fn stage_whole_hunk() {
        let patch = build(
            &diff(),
            &[HunkSelection {
                hunk: 0,
                lines: None,
            }],
            Direction::Stage,
        )
        .expect("patch");
        assert!(patch.contains("@@ -1,3 +1,4 @@"));
        assert!(patch.contains("-two"));
        assert!(patch.contains("+TWO"));
        assert!(patch.contains("+extra"));
        assert!(patch.contains(" one"));
    }

    #[test]
    fn stage_selected_lines_keeps_other_changes_out() {
        // Stage only "extra": "TWO" is dropped, "two" becomes context.
        let patch = build(
            &diff(),
            &[HunkSelection {
                hunk: 0,
                lines: Some(vec![3]),
            }],
            Direction::Stage,
        )
        .expect("patch");
        assert!(patch.contains("@@ -1,3 +1,4 @@"));
        assert!(!patch.contains("TWO"));
        assert!(!patch.contains("-two"));
        assert!(patch.contains(" two"));
        assert!(patch.contains("+extra"));
    }

    #[test]
    fn unstage_selected_addition_is_removed() {
        let patch = build(
            &diff(),
            &[HunkSelection {
                hunk: 0,
                lines: Some(vec![2]),
            }],
            Direction::Unstage,
        )
        .expect("patch");
        // Reverse header: old side is the index (new side of the diff).
        assert!(patch.contains("@@ -1,4 +1,3 @@"));
        assert!(patch.contains("-TWO"));
        assert!(!patch.contains("+two"));
        assert!(patch.contains(" extra"));
    }

    #[test]
    fn discard_selected_addition_is_removed_from_worktree() {
        let patch = build(
            &diff(),
            &[HunkSelection {
                hunk: 0,
                lines: Some(vec![3]),
            }],
            Direction::Discard,
        )
        .expect("patch");
        assert!(patch.contains("-extra"));
        assert!(!patch.contains("+two"));
        assert!(patch.contains(" TWO"));
    }

    #[test]
    fn keeps_no_newline_marker_only_with_its_line() {
        let diff = FileDiff {
            path: "f".to_string(),
            hunks: vec![Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 2,
                section: None,
                lines: vec![
                    line(LineKind::Context, "a"),
                    line(LineKind::Add, "b"),
                    line(LineKind::Note, "\\ No newline at end of file"),
                ],
            }],
            ..FileDiff::default()
        };

        let whole = build(
            &diff,
            &[HunkSelection {
                hunk: 0,
                lines: None,
            }],
            Direction::Stage,
        )
        .expect("patch");
        assert!(whole.contains("\\ No newline at end of file"));

        let context_only = build(
            &diff,
            &[HunkSelection {
                hunk: 0,
                lines: Some(vec![0]),
            }],
            Direction::Stage,
        )
        .expect("patch");
        assert!(!context_only.contains("No newline"));
    }

    #[test]
    fn quotes_paths_with_spaces() {
        let mut diff = diff();
        diff.path = "my file.txt".to_string();
        let patch = build(
            &diff,
            &[HunkSelection {
                hunk: 0,
                lines: None,
            }],
            Direction::Stage,
        )
        .expect("patch");
        assert!(patch.contains("diff --git \"a/my file.txt\" \"b/my file.txt\""));
    }
}
