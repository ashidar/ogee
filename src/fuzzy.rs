//! Fuzzy matching for the command palette and the file picker.
//!
//! The match is a case-insensitive subsequence. A contiguous run scores higher
//! than scattered characters, and a character at the start of a word scores
//! higher still, so `wr` prefers `Word Wrap` over `sword`.

/// The matched character indices and the score. `None` when `query` is not a
/// subsequence of `text`.
pub fn matches(query: &str, text: &str) -> Option<(i64, Vec<usize>)> {
    if query.is_empty() {
        return Some((0, Vec::new()));
    }

    let hay: Vec<char> = text.chars().collect();
    let low: Vec<char> = hay.iter().map(|c| lower(*c)).collect();
    let needle: Vec<char> = query.chars().map(lower).collect();

    // A contiguous hit is always the better match and highlights as one block.
    if let Some(start) = contiguous(&low, &needle) {
        let indices = (start..start + needle.len()).collect();
        let boundary = u32::from(word_start(&hay, start)) * 4;
        return Some((100 + needle.len() as i64 * 2 + i64::from(boundary), indices));
    }

    let mut indices = Vec::with_capacity(needle.len());
    let mut score = 0i64;
    let mut from = 0usize;
    for want in needle {
        let found = (from..low.len()).find(|&index| low[index] == want)?;
        let consecutive = indices
            .last()
            .is_some_and(|&last: &usize| last + 1 == found);
        score += if consecutive {
            8
        } else if word_start(&hay, found) {
            4
        } else {
            1
        };
        indices.push(found);
        from = found + 1;
    }
    Some((score, indices))
}

/// First position where `needle` appears in `hay` in one piece.
fn contiguous(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&start| hay[start..start + needle.len()] == *needle)
}

/// Whether the character at `index` begins a word: the start of the text, after
/// a separator, or a camel-case hump.
fn word_start(text: &[char], index: usize) -> bool {
    let Some(&current) = text.get(index) else {
        return false;
    };
    if index == 0 {
        return true;
    }
    let previous = text[index - 1];
    matches!(previous, ' ' | '/' | ':' | '-' | '_' | '.' | '(' | '[')
        || (current.is_uppercase() && previous.is_lowercase())
}

/// Single-character lowercase folding. Multi-character expansions (such as `ß`)
/// keep their first character, which is enough for interactive matching.
fn lower(c: char) -> char {
    let mut lowered = c.to_lowercase();
    let first = lowered.next().unwrap_or(c);
    if lowered.next().is_some() {
        c.to_ascii_lowercase()
    } else {
        first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_query_matches_everything() {
        assert_eq!(matches("", "View: Toggle Word Wrap"), Some((0, Vec::new())));
    }

    #[test]
    fn contiguous_match_highlights_one_block() {
        let (score, indices) = matches("toggle", "View: Toggle Word Wrap").expect("match");
        assert_eq!(&indices, &[6, 7, 8, 9, 10, 11]);
        assert!(score > 100);
    }

    #[test]
    fn scattered_subsequence_matches() {
        let (_, indices) = matches("vtw", "View: Toggle Word Wrap").expect("match");
        assert_eq!(indices.len(), 3);
    }

    #[test]
    fn matching_ignores_case() {
        assert!(matches("VIEW", "View: Toggle Word Wrap").is_some());
        assert!(matches("view", "VIEW").is_some());
    }

    #[test]
    fn order_matters() {
        assert!(matches("wrap", "View: Toggle Word Wrap").is_some());
        assert!(matches("parw", "View: Toggle Word Wrap").is_none());
    }

    #[test]
    fn word_start_matches_beat_mid_word_matches() {
        let (word, _) = matches("wr", "Word Wrap").expect("word match");
        let (mid, _) = matches("wr", "sword").expect("mid-word match");
        assert!(word > mid);
    }

    #[test]
    fn contiguous_beats_scattered() {
        let (contiguous, _) = matches("word", "Word").expect("contiguous");
        let (scattered, _) = matches("word", "w-o-r-d").expect("scattered");
        assert!(contiguous > scattered);
    }

    #[test]
    fn non_ascii_paths_match() {
        assert!(matches("接続", "src/接続.rs").is_some());
    }
}
