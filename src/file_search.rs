//! In-file find for the editor.
//!
//! The project-wide search in [`crate::search`] reads files from disk; this
//! helper works on the editor buffer instead, so unsaved edits are searchable
//! and only the active file is scanned.

/// Case-insensitive occurrences of `query` in `text`, as character offsets.
///
/// Offsets index the buffer's characters (not bytes) and matches do not
/// overlap, so each character is highlighted or replaced at most once.
pub fn matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let needle: Vec<char> = query.chars().collect();
    if needle.is_empty() || needle.len() > chars.len() {
        return Vec::new();
    }

    let mut found = Vec::new();
    let mut index = 0usize;
    while index + needle.len() <= chars.len() {
        if matches_at(&chars, index, &needle) {
            found.push((index, index + needle.len()));
            index += needle.len();
        } else {
            index += 1;
        }
    }
    found
}

fn matches_at(haystack: &[char], start: usize, needle: &[char]) -> bool {
    haystack[start..start + needle.len()]
        .iter()
        .zip(needle)
        .all(|(hay, pin)| chars_equal(*hay, *pin))
}

/// Compare one character at a time so the caller can map matches back to
/// character offsets. ASCII and the common Unicode case pairs both work.
fn chars_equal(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_occurrence_in_the_whole_text() {
        let text = "one needle\nfar below the first screen\nneedle again";
        assert_eq!(matches(text, "needle"), vec![(4, 10), (38, 44)]);
    }

    #[test]
    fn matching_is_case_insensitive() {
        assert_eq!(matches("Needle\nnEeDlE", "needle"), vec![(0, 6), (7, 13)]);
        assert_eq!(matches("KRÄHE", "krähe"), vec![(0, 5)]);
    }

    #[test]
    fn matches_do_not_overlap() {
        assert_eq!(matches("aaaa", "aa"), vec![(0, 2), (2, 4)]);
    }

    #[test]
    fn an_empty_query_matches_nothing() {
        assert!(matches("anything", "").is_empty());
    }
}
