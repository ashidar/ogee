//! Project-wide text search for the Search activity.
//!
//! The search itself is deliberately plain: literal text, an optional
//! case-sensitive match and comma-separated include/exclude globs. Results are
//! grouped by file and capped so a huge tree cannot stall the UI.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, bail};
use regex::{Regex, RegexBuilder};

use crate::git::Repo;
use crate::input::Input;

/// Files larger than this are skipped. They are rarely source files and
/// reading them would make a search feel like a freeze.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Keep enough matches to be useful without letting a one-letter query fill
/// memory on a large repository.
const MAX_MATCHES: usize = 5_000;
const MAX_MATCHES_PER_FILE: usize = 500;
const MAX_FILES: usize = 20_000;

/// One occurrence of the query inside a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    /// Zero-based line number.
    pub line: usize,
    /// Character column of the match in the original line.
    pub column: usize,
    /// Character offsets of the match inside [`SearchMatch::text`].
    pub start: usize,
    pub end: usize,
    /// The line, or a bounded window around the match for very long lines.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFile {
    pub path: String,
    pub matches: Vec<SearchMatch>,
    pub expanded: bool,
}

/// Which input in the Search sidebar has the keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchField {
    Query,
    Replace,
    Include,
    Exclude,
}

/// A row in the flattened result tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRow {
    File(usize),
    Match { file: usize, index: usize },
}

/// The inputs and results shown by the Search activity.
#[derive(Debug, Default)]
pub struct Search {
    pub query: Input,
    pub replace: Input,
    pub include: Input,
    pub exclude: Input,
    pub show_replace: bool,
    pub show_include: bool,
    pub show_exclude: bool,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub files: Vec<SearchFile>,
    pub total: usize,
    pub truncated: bool,
    /// Index into [`Search::rows`].
    pub selected: usize,
    pub offset: usize,
    pub view_height: usize,
    pub field: Option<SearchField>,
    pub rows: Vec<SearchRow>,
    /// Query the visible results were produced from.
    pub last_query: String,
    /// Whether a search has run since the query was last cleared.
    pub searched: bool,
    /// Whether a background search is currently running.
    pub searching: bool,
}

/// The inputs needed to run a search. Taken as a snapshot so the work can be
/// done without borrowing the whole app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub query: String,
    pub replacement: String,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Request {
    /// Whether two requests would find the same matches. The replacement text
    /// is ignored because it does not affect the search results.
    pub fn same_search(&self, other: &Self) -> bool {
        self.query == other.query
            && self.include == other.include
            && self.exclude == other.exclude
            && self.match_case == other.match_case
            && self.whole_word == other.whole_word
            && self.regex == other.regex
    }
}

#[derive(Debug, Default)]
pub struct Results {
    pub files: Vec<SearchFile>,
    pub total: usize,
    pub truncated: bool,
}

#[derive(Debug, Default)]
pub struct ReplaceReport {
    pub files: usize,
    pub occurrences: usize,
    /// Files skipped because an editor tab has unsaved changes.
    pub skipped: Vec<String>,
    pub errors: Vec<String>,
    /// Files written successfully, so open tabs can be refreshed.
    pub changed: Vec<String>,
    /// The search hit its result cap, so nothing was replaced.
    pub truncated: bool,
}

impl Search {
    pub fn request(&self) -> Request {
        Request {
            query: self.query.text(),
            replacement: self.replace.text(),
            include: parse_patterns(&self.include.text()),
            exclude: parse_patterns(&self.exclude.text()),
            match_case: self.match_case,
            whole_word: self.whole_word,
            regex: self.regex,
        }
    }

    pub fn apply(&mut self, results: Results, query: String) {
        let changed = query != self.last_query;
        self.files = results.files;
        self.total = results.total;
        self.truncated = results.truncated;
        self.last_query = query;
        self.searched = true;
        self.searching = false;
        if changed {
            self.selected = 0;
            self.offset = 0;
        }
        self.rebuild_rows();
    }

    pub fn clear_results(&mut self) {
        self.files.clear();
        self.rows.clear();
        self.total = 0;
        self.truncated = false;
        self.last_query.clear();
        self.searched = false;
        self.searching = false;
        self.selected = 0;
        self.offset = 0;
    }

    pub fn rebuild_rows(&mut self) {
        self.rows.clear();
        for (file_index, file) in self.files.iter().enumerate() {
            self.rows.push(SearchRow::File(file_index));
            if file.expanded {
                for match_index in 0..file.matches.len() {
                    self.rows.push(SearchRow::Match {
                        file: file_index,
                        index: match_index,
                    });
                }
            }
        }
        if self.rows.is_empty() {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(self.rows.len() - 1);
        }
        self.ensure_visible();
    }

    pub fn selected_row(&self) -> Option<SearchRow> {
        self.rows.get(self.selected).copied()
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.rows.is_empty() {
            return;
        }
        let max = self.rows.len() - 1;
        self.selected = (self.selected as isize + delta).clamp(0, max as isize) as usize;
        self.ensure_visible();
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
        self.ensure_visible();
    }

    pub fn select_last(&mut self) {
        self.selected = self.rows.len().saturating_sub(1);
        self.ensure_visible();
    }

    pub fn toggle_file(&mut self, file: usize) {
        let Some(result) = self.files.get_mut(file) else {
            return;
        };
        result.expanded = !result.expanded;
        self.rebuild_rows();
        if let Some(index) = self
            .rows
            .iter()
            .position(|row| matches!(row, SearchRow::File(candidate) if *candidate == file))
        {
            self.selected = index;
            self.ensure_visible();
        }
    }

    /// Collapse the selected file row, or the file containing the selected
    /// match. This mirrors the left arrow in an editor tree.
    pub fn collapse_selected(&mut self) {
        let target = match self.selected_row() {
            Some(SearchRow::File(file)) => Some(file),
            Some(SearchRow::Match { file, .. }) => Some(file),
            None => None,
        };
        let Some(file) = target else {
            return;
        };
        if self.files.get(file).is_some_and(|result| result.expanded) {
            self.files[file].expanded = false;
            self.rebuild_rows();
            if let Some(index) = self
                .rows
                .iter()
                .position(|row| matches!(row, SearchRow::File(candidate) if *candidate == file))
            {
                self.selected = index;
            }
        }
        self.ensure_visible();
    }

    pub fn expand_selected(&mut self) {
        let Some(SearchRow::File(file)) = self.selected_row() else {
            return;
        };
        if self.files.get(file).is_some_and(|result| !result.expanded) {
            self.files[file].expanded = true;
            self.rebuild_rows();
        }
    }

    pub fn cycle_field(&mut self, backwards: bool) {
        let mut fields = vec![SearchField::Query];
        if self.show_replace {
            fields.push(SearchField::Replace);
        }
        if self.show_include {
            fields.push(SearchField::Include);
        }
        if self.show_exclude {
            fields.push(SearchField::Exclude);
        }
        let current = self
            .field
            .and_then(|field| fields.iter().position(|candidate| *candidate == field))
            .unwrap_or(0);
        let next = if backwards {
            (current + fields.len() - 1) % fields.len()
        } else {
            (current + 1) % fields.len()
        };
        self.field = Some(fields[next]);
    }

    pub fn ensure_visible(&mut self) {
        if self.view_height == 0 || self.rows.is_empty() {
            return;
        }
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + self.view_height {
            self.offset = self.selected + 1 - self.view_height;
        }
        let max = self.rows.len().saturating_sub(self.view_height);
        self.offset = self.offset.min(max);
    }
}

/// Search every file in the working tree for the literal `request.query`.
pub fn find(repo: &Repo, request: &Request) -> Result<Results> {
    find_with_cancel(repo, request, &AtomicBool::new(false))
}

/// Like [`find`], but stops early when `cancel` becomes true. The caller uses
/// this to abandon a search whose query has already changed.
/// The regex a request needs, or `None` when the literal path can serve it.
///
/// Case-insensitive matching always goes through `regex`: comparing single
/// characters disagrees with the crate's Unicode case folding (final sigma,
/// the Kelvin sign), which made literal and regex searches return different
/// results for the same query.
fn request_regex(request: &Request) -> Result<Option<Regex>> {
    let pattern = if request.regex {
        request.query.clone()
    } else if request.match_case {
        return Ok(None);
    } else {
        regex::escape(&request.query)
    };
    match RegexBuilder::new(&pattern)
        .case_insensitive(!request.match_case)
        .build()
    {
        Ok(regex) => Ok(Some(regex)),
        Err(err) if request.regex => bail!("invalid regular expression: {err}"),
        Err(_) => Ok(None),
    }
}

pub fn find_with_cancel(repo: &Repo, request: &Request, cancel: &AtomicBool) -> Result<Results> {
    let mut results = Results::default();
    if request.query.is_empty() {
        return Ok(results);
    }

    let regex = request_regex(request)?;

    let files = list_files(repo);
    let mut scanned = 0usize;
    for path in files {
        if cancel.load(Ordering::Relaxed) {
            return Ok(results);
        }
        if !path_matches(&path, &request.include, &request.exclude) {
            continue;
        }
        if scanned >= MAX_FILES {
            results.truncated = true;
            break;
        }
        scanned += 1;
        let Some(text) = read_text(repo, &path) else {
            continue;
        };
        let matches = find_in_text_cancellable(
            &text,
            request,
            &mut results.total,
            &mut results.truncated,
            Some(cancel),
            regex.as_ref(),
        );
        if matches.is_empty() {
            continue;
        }
        results.files.push(SearchFile {
            path,
            matches,
            expanded: true,
        });
        if results.truncated {
            break;
        }
    }
    Ok(results)
}

/// Character ranges of every match in `text`, for highlighting a file opened
/// from the Search activity. The request's case, whole-word and regex options
/// are honoured so the highlights agree with the sidebar results.
pub fn match_ranges(text: &str, request: &Request) -> Vec<(usize, usize)> {
    if request.query.is_empty() {
        return Vec::new();
    }
    let regex = match request_regex(request) {
        Ok(regex) => regex,
        Err(_) => return Vec::new(),
    };
    let mut line_starts = Vec::new();
    let mut offset = 0usize;
    for chunk in text.split_inclusive('\n') {
        line_starts.push(offset);
        offset += chunk.chars().count();
    }
    let mut total = 0usize;
    let mut truncated = false;
    find_in_text_cancellable(
        text,
        request,
        &mut total,
        &mut truncated,
        None,
        regex.as_ref(),
    )
    .into_iter()
    .filter_map(|hit| {
        let start = line_starts.get(hit.line).copied()? + hit.column;
        let length = hit.end.saturating_sub(hit.start);
        (length > 0).then_some((start, start + length))
    })
    .collect()
}

/// Character offset of a zero-based line and character column in `text`.
/// Lines follow [`str::lines`] (a trailing newline does not add an empty
/// line), so this matches the offsets used by [`crate::input::Input`].
pub fn char_offset(text: &str, line: usize, column: usize) -> usize {
    let mut offset = 0usize;
    for (index, chunk) in text.split_inclusive('\n').enumerate() {
        if index == line {
            return offset + column.min(chunk.chars().count());
        }
        offset += chunk.chars().count();
    }
    offset
}

/// Replace every occurrence found by [`find`]. Files listed in `skip` (open
/// tabs with unsaved changes) are left untouched.
pub fn replace_all(repo: &Repo, request: &Request, skip: &[String]) -> ReplaceReport {
    let mut report = ReplaceReport::default();
    let results = match find(repo, request) {
        Ok(results) => results,
        Err(err) => {
            report.errors.push(err.to_string());
            return report;
        }
    };
    if results.truncated {
        report.truncated = true;
        return report;
    }
    let regex = match request_regex(request) {
        Ok(regex) => regex,
        Err(err) => {
            report.errors.push(err.to_string());
            return report;
        }
    };

    for file in results.files {
        if skip.iter().any(|path| path == &file.path) {
            report.skipped.push(file.path);
            continue;
        }
        let absolute = repo.root().join(&file.path);
        let text = match std::fs::read_to_string(&absolute) {
            Ok(text) => text,
            Err(err) => {
                report.errors.push(format!("{}: {err}", file.path));
                continue;
            }
        };
        let (replaced, count) = replace_in_text_with_regex(&text, request, regex.as_ref());
        if replaced == text || count == 0 {
            continue;
        }
        match std::fs::write(&absolute, &replaced) {
            Ok(()) => {
                report.files += 1;
                report.occurrences += count;
                report.changed.push(file.path);
            }
            Err(err) => report.errors.push(format!("{}: {err}", file.path)),
        }
    }
    report
}

/// Working-tree files, honouring `.gitignore` in a repository and falling back
/// to a bounded walk in a plain directory.
pub fn list_files(repo: &Repo) -> Vec<String> {
    if repo.is_repository()
        && let Ok(output) = repo.read(&["ls-files", "-co", "--exclude-standard", "-z"])
    {
        let mut files = Vec::new();
        for raw in output.split(|byte| *byte == 0) {
            if raw.is_empty() {
                continue;
            }
            let path = String::from_utf8_lossy(raw).into_owned();
            // Replacing must stay inside the working tree: reading through a
            // symlink and writing through it would rewrite files elsewhere on
            // disk. `symlink_metadata` does not follow the link, so tracked
            // links are skipped.
            let absolute = repo.root().join(&path);
            if std::fs::symlink_metadata(&absolute).is_ok_and(|metadata| metadata.is_file()) {
                files.push(path);
            }
        }
        return files;
    }

    let mut files = Vec::new();
    crate::explorer::walk_files(repo.root(), repo.root(), &mut files);
    files
}

fn read_text(repo: &Repo, path: &str) -> Option<String> {
    let absolute = repo.root().join(path);
    let metadata = std::fs::metadata(&absolute).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(&absolute).ok()?;
    // A NUL in the first few KiB is the usual cheap binary-file test.
    if bytes.iter().take(8_192).any(|byte| *byte == 0) {
        return None;
    }
    // Replacement writes the file back as UTF-8, so only search files that can
    // be round-tripped safely.
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
fn find_in_text(
    text: &str,
    request: &Request,
    total: &mut usize,
    truncated: &mut bool,
) -> Vec<SearchMatch> {
    let regex = request_regex(request).ok().flatten();
    find_in_text_cancellable(text, request, total, truncated, None, regex.as_ref())
}

fn find_in_text_cancellable(
    text: &str,
    request: &Request,
    total: &mut usize,
    truncated: &mut bool,
    cancel: Option<&AtomicBool>,
    regex: Option<&Regex>,
) -> Vec<SearchMatch> {
    if request.query.is_empty() {
        return Vec::new();
    }
    if let Some(regex) = regex {
        return find_regex_matches(text, request, total, truncated, cancel, regex);
    }

    let query: Vec<char> = request.query.chars().collect();
    let query_lower = (!request.match_case && request.query.is_ascii())
        .then(|| request.query.to_ascii_lowercase());
    let mut matches = Vec::new();

    for (line_number, line) in text.lines().enumerate() {
        if cancelled(cancel) {
            return matches;
        }
        if line.len() < request.query.len() {
            continue;
        }
        // Skip the expensive character scan for lines that cannot match. This
        // is the common case in a large tree.
        if request.match_case {
            if !line.contains(&request.query) {
                continue;
            }
        } else if let Some(lower) = &query_lower
            && !line.to_ascii_lowercase().contains(lower)
        {
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() < query.len() {
            continue;
        }
        let mut index = 0;
        let mut checked = 0usize;
        while index + query.len() <= chars.len() {
            checked += 1;
            if checked.is_multiple_of(2_048) && cancelled(cancel) {
                return matches;
            }
            let hit = chars[index..index + query.len()]
                .iter()
                .zip(&query)
                .all(|(left, right)| chars_equal(*left, *right, request.match_case));
            let boundary_ok =
                !request.whole_word || whole_word_ok(&chars, index, index + query.len());
            if hit && boundary_ok {
                if *total >= MAX_MATCHES || matches.len() >= MAX_MATCHES_PER_FILE {
                    *truncated = true;
                    return matches;
                }
                let (text, start, end) = snippet(line, index, index + query.len());
                matches.push(SearchMatch {
                    line: line_number,
                    column: index,
                    start,
                    end,
                    text,
                });
                *total += 1;
                index += query.len();
            } else {
                index += 1;
            }
        }
    }
    matches
}

fn find_regex_matches(
    text: &str,
    request: &Request,
    total: &mut usize,
    truncated: &mut bool,
    cancel: Option<&AtomicBool>,
    regex: &Regex,
) -> Vec<SearchMatch> {
    let mut matches = Vec::new();
    for (line_number, line) in text.lines().enumerate() {
        if cancelled(cancel) {
            return matches;
        }
        let chars: Vec<char> = line.chars().collect();
        let mut checked = 0usize;
        for found in regex.find_iter(line) {
            checked += 1;
            if checked.is_multiple_of(512) && cancelled(cancel) {
                return matches;
            }
            // Empty matches are kept: `^`, `\b` and `^\s*$` (a blank-line
            // search) are useful and would otherwise look like "no results".
            let start = line[..found.start()].chars().count();
            let end = line[..found.end()].chars().count();
            if request.whole_word && !whole_word_ok(&chars, start, end) {
                continue;
            }
            if *total >= MAX_MATCHES || matches.len() >= MAX_MATCHES_PER_FILE {
                *truncated = true;
                return matches;
            }
            // `column` is the line offset; `start`/`end` index the snippet.
            let column = start;
            let (text, start, end) = snippet(line, start, end);
            matches.push(SearchMatch {
                line: line_number,
                column,
                start,
                end,
                text,
            });
            *total += 1;
        }
    }
    matches
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn whole_word_ok(chars: &[char], start: usize, end: usize) -> bool {
    let before = start == 0 || !chars.get(start - 1).is_some_and(|ch| is_word_char(*ch));
    let after = end >= chars.len() || !chars.get(end).is_some_and(|ch| is_word_char(*ch));
    before && after
}

fn cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|cancel| cancel.load(Ordering::Relaxed))
}

fn chars_equal(left: char, right: char, match_case: bool) -> bool {
    if match_case {
        left == right
    } else if left.is_ascii() && right.is_ascii() {
        left.eq_ignore_ascii_case(&right)
    } else {
        left.to_lowercase().eq(right.to_lowercase())
    }
}

/// Keep enough context around a match to render it, even when the source line
/// is a minified megabyte. Offsets are returned relative to the snippet.
fn snippet(line: &str, start: usize, end: usize) -> (String, usize, usize) {
    const CONTEXT: usize = 120;
    const MAX: usize = 512;
    if line.len() <= MAX {
        return (line.to_string(), start, end);
    }
    let chars: Vec<char> = line.chars().collect();
    if chars.len() <= MAX {
        return (line.to_string(), start, end);
    }
    let window_start = start.saturating_sub(CONTEXT);
    let window_end = (end + CONTEXT).min(chars.len());
    let text: String = chars[window_start..window_end].iter().collect();
    (text, start - window_start, end - window_start)
}

#[cfg(test)]
fn replace_in_text(text: &str, request: &Request) -> (String, usize) {
    let regex = request_regex(request).ok().flatten();
    replace_in_text_with_regex(text, request, regex.as_ref())
}

fn replace_in_text_with_regex(
    text: &str,
    request: &Request,
    regex: Option<&Regex>,
) -> (String, usize) {
    if let Some(regex) = regex {
        return replace_regex_in_text(text, request, regex);
    }

    let query: Vec<char> = request.query.chars().collect();
    if query.is_empty() {
        return (text.to_string(), 0);
    }
    let mut out = String::with_capacity(text.len());
    let mut replaced = 0usize;

    for chunk in text.split_inclusive('\n') {
        let (body, ending) = split_line_ending(chunk);
        let chars: Vec<char> = body.chars().collect();
        let mut index = 0usize;
        let mut cursor = 0usize;
        while index + query.len() <= chars.len() {
            let hit = chars[index..index + query.len()]
                .iter()
                .zip(&query)
                .all(|(left, right)| chars_equal(*left, *right, request.match_case));
            let boundary_ok =
                !request.whole_word || whole_word_ok(&chars, index, index + query.len());
            if hit && boundary_ok {
                out.extend(chars[cursor..index].iter());
                out.push_str(&request.replacement);
                index += query.len();
                cursor = index;
                replaced += 1;
            } else {
                index += 1;
            }
        }
        out.extend(chars[cursor..].iter());
        out.push_str(ending);
    }
    (out, replaced)
}

fn replace_regex_in_text(text: &str, request: &Request, regex: &Regex) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut replaced = 0usize;

    for chunk in text.split_inclusive('\n') {
        let (body, ending) = split_line_ending(chunk);
        let chars: Vec<char> = body.chars().collect();
        let mut cursor = 0usize;
        for found in regex.find_iter(body) {
            // Zero-width matches insert the replacement in place, which is
            // what `^` or `\b` searches ask for.
            let start = body[..found.start()].chars().count();
            let end = body[..found.end()].chars().count();
            if request.whole_word && !whole_word_ok(&chars, start, end) {
                continue;
            }
            out.push_str(&body[cursor..found.start()]);
            out.push_str(&request.replacement);
            cursor = found.end();
            replaced += 1;
        }
        out.push_str(&body[cursor..]);
        out.push_str(ending);
    }
    (out, replaced)
}

fn split_line_ending(chunk: &str) -> (&str, &str) {
    if let Some(body) = chunk.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = chunk.strip_suffix('\n') {
        (body, "\n")
    } else {
        (chunk, "")
    }
}

/// Split a comma (or newline) separated glob list.
pub fn parse_patterns(text: &str) -> Vec<String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty())
        .map(|pattern| pattern.trim_start_matches("./").trim_start_matches('/'))
        .filter(|pattern| !pattern.is_empty())
        .map(str::to_string)
        .collect()
}

fn path_matches(path: &str, include: &[String], exclude: &[String]) -> bool {
    let included = include.is_empty() || include.iter().any(|pattern| glob_match(pattern, path));
    let excluded = exclude.iter().any(|pattern| glob_match(pattern, path));
    included && !excluded
}

/// A small glob matcher: `*` and `?` stay within a path segment, `**` crosses
/// segments. A pattern without a slash matches a file name or any directory
/// segment, so `src` and `node_modules` behave the way people expect.
fn glob_match(pattern: &str, path: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('/') {
        return glob_match(&format!("{prefix}/**"), path);
    }
    if !pattern.contains('/') {
        let name = path.rsplit('/').next().unwrap_or(path);
        if wildcard_match(pattern, name) {
            return true;
        }
        return path
            .split('/')
            .any(|segment| wildcard_match(pattern, segment));
    }

    let pattern: Vec<&str> = pattern.split('/').filter(|part| !part.is_empty()).collect();
    let path: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    match_segments(&pattern, &path)
}

fn match_segments(pattern: &[&str], path: &[&str]) -> bool {
    if pattern.is_empty() {
        return path.is_empty();
    }
    if pattern[0] == "**" {
        if match_segments(&pattern[1..], path) {
            return true;
        }
        return !path.is_empty() && match_segments(pattern, &path[1..]);
    }
    if path.is_empty() {
        return false;
    }
    wildcard_match(pattern[0], path[0]) && match_segments(&pattern[1..], &path[1..])
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let mut pattern_index = 0usize;
    let mut text_index = 0usize;
    let mut star: Option<(usize, usize)> = None;

    while text_index < text.len() {
        if pattern_index < pattern.len()
            && (pattern[pattern_index] == '?' || pattern[pattern_index] == text[text_index])
        {
            pattern_index += 1;
            text_index += 1;
        } else if pattern_index < pattern.len() && pattern[pattern_index] == '*' {
            star = Some((pattern_index, text_index));
            pattern_index += 1;
        } else if let Some((star_pattern, star_text)) = star {
            pattern_index = star_pattern + 1;
            text_index = star_text + 1;
            star = Some((star_pattern, star_text + 1));
        } else {
            return false;
        }
    }
    while pattern_index < pattern.len() && pattern[pattern_index] == '*' {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_request(query: &str) -> Request {
        Request {
            query: query.to_string(),
            replacement: String::new(),
            include: Vec::new(),
            exclude: Vec::new(),
            match_case: false,
            whole_word: false,
            regex: false,
        }
    }

    #[test]
    fn finds_literal_matches_and_reports_character_columns() {
        let mut total = 0;
        let mut truncated = false;
        let matches = find_in_text(
            "let foo = 1;\nfoo(foo);\n",
            &make_request("foo"),
            &mut total,
            &mut truncated,
        );
        assert_eq!(matches.len(), 3);
        assert_eq!(
            (
                matches[0].line,
                matches[0].column,
                matches[0].start,
                matches[0].end
            ),
            (0, 4, 4, 7)
        );
        assert_eq!((matches[1].line, matches[1].column), (1, 0));
        assert_eq!((matches[2].line, matches[2].column), (1, 4));
        assert_eq!(total, 3);
        assert!(!truncated);
    }

    #[test]
    fn case_sensitivity_can_be_toggled() {
        let mut total = 0;
        let mut truncated = false;
        let mut request = make_request("foo");
        assert_eq!(
            find_in_text("Foo foo", &request, &mut total, &mut truncated).len(),
            2
        );
        request.match_case = true;
        total = 0;
        assert_eq!(
            find_in_text("Foo foo", &request, &mut total, &mut truncated).len(),
            1
        );

        let mut unicode = make_request("é");
        total = 0;
        assert_eq!(
            find_in_text("É é", &unicode, &mut total, &mut truncated).len(),
            2
        );
        unicode.match_case = true;
        total = 0;
        assert_eq!(
            find_in_text("É é", &unicode, &mut total, &mut truncated).len(),
            1
        );
    }

    #[test]
    fn whole_word_matches_only_complete_words() {
        let mut total = 0;
        let mut truncated = false;
        let mut request = make_request("cat");
        request.whole_word = true;
        let matches = find_in_text("cat scatter cat", &request, &mut total, &mut truncated);
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].column, 0);
        assert_eq!(matches[1].column, 12);
    }

    #[test]
    fn regex_matches_patterns_case_and_whole_words() {
        let mut total = 0;
        let mut truncated = false;
        let mut request = make_request("c.t");
        request.regex = true;
        assert_eq!(
            find_in_text("cat cot cut", &request, &mut total, &mut truncated).len(),
            3
        );
        total = 0;
        assert_eq!(
            find_in_text("CAT cat", &request, &mut total, &mut truncated).len(),
            2
        );
        request.match_case = true;
        total = 0;
        assert_eq!(
            find_in_text("CAT cat", &request, &mut total, &mut truncated).len(),
            1
        );

        request = make_request("c.t");
        request.regex = true;
        request.whole_word = true;
        total = 0;
        let matches = find_in_text("cat scatter cot", &request, &mut total, &mut truncated);
        assert_eq!(matches.len(), 2);
    }

    #[test]
    fn invalid_regex_returns_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = crate::git::Repo::plain(dir.path()).expect("repo");
        let mut request = make_request("(");
        request.regex = true;
        assert!(find(&repo, &request).is_err());
    }

    #[test]
    fn include_and_exclude_globs_filter_paths() {
        let include = parse_patterns("src/**/*.rs, README.md");
        let exclude = parse_patterns("**/target/**");
        assert!(path_matches("src/main.rs", &include, &exclude));
        assert!(path_matches("src/ui/diff.rs", &include, &exclude));
        assert!(path_matches("README.md", &include, &exclude));
        assert!(!path_matches("Cargo.toml", &include, &exclude));

        let include = parse_patterns("*.rs");
        assert!(path_matches("src/main.rs", &include, &exclude));
        assert!(!path_matches("src/main.py", &include, &exclude));

        let include = Vec::new();
        let exclude = parse_patterns("node_modules");
        assert!(!path_matches(
            "node_modules/pkg/index.js",
            &include,
            &exclude
        ));
        assert!(path_matches("src/index.js", &include, &exclude));
    }

    #[test]
    fn replace_preserves_line_endings_and_replaces_every_match() {
        let text = "foo one\r\nbar foo\r\n";
        let mut request = make_request("foo");
        request.replacement = "baz".to_string();
        assert_eq!(
            replace_in_text(text, &request),
            ("baz one\r\nbar baz\r\n".to_string(), 2)
        );
        assert_eq!(replace_in_text("foo", &request), ("baz".to_string(), 1));
    }

    #[test]
    fn replace_is_case_insensitive_when_the_search_is() {
        let mut request = make_request("foo");
        request.replacement = "x".to_string();
        assert_eq!(replace_in_text("Foo fOO", &request), ("x x".to_string(), 2));
    }

    #[test]
    fn replace_respects_whole_word() {
        let mut request = make_request("cat");
        request.replacement = "dog".to_string();
        request.whole_word = true;
        assert_eq!(
            replace_in_text("cat scatter cat", &request),
            ("dog scatter dog".to_string(), 2)
        );
    }

    #[test]
    fn replace_supports_regular_expressions() {
        let mut request = make_request("c.t");
        request.replacement = "X".to_string();
        request.regex = true;
        assert_eq!(replace_in_text("cat cot", &request), ("X X".to_string(), 2));

        request.whole_word = true;
        assert_eq!(
            replace_in_text("cat scatter cot", &request),
            ("X scatter X".to_string(), 2)
        );
    }

    #[test]
    fn replace_supports_zero_width_matches() {
        // Prefixing every line is the common reason to search for `^`.
        let mut request = make_request("^");
        request.replacement = "- ".to_string();
        request.regex = true;
        assert_eq!(
            replace_in_text("one\ntwo", &request),
            ("- one\n- two".to_string(), 2)
        );
    }

    #[test]
    fn long_lines_are_stored_as_a_bounded_snippet() {
        let line = format!("{}needle{}", "a".repeat(1_000), "b".repeat(1_000));
        let mut total = 0;
        let mut truncated = false;
        let matches = find_in_text(&line, &make_request("needle"), &mut total, &mut truncated);
        assert_eq!(matches.len(), 1);
        let hit = &matches[0];
        assert_eq!(hit.column, 1_000);
        assert!(hit.text.chars().count() <= 512);
        let highlighted: String = hit
            .text
            .chars()
            .skip(hit.start)
            .take(hit.end - hit.start)
            .collect();
        assert_eq!(highlighted, "needle");
    }

    #[test]
    fn match_ranges_honour_case_word_and_regex_options() {
        let text = "needle Needle\nscatter cat cat\n";
        let request = make_request("needle");
        assert_eq!(match_ranges(text, &request), vec![(0, 6), (7, 13)]);
        let mut case = make_request("Needle");
        case.match_case = true;
        assert_eq!(match_ranges(text, &case), vec![(7, 13)]);

        let mut word = make_request("cat");
        word.whole_word = true;
        assert_eq!(match_ranges(text, &word), vec![(22, 25), (26, 29)]);

        let mut regex = make_request("c.t");
        regex.regex = true;
        assert_eq!(
            match_ranges(text, &regex),
            vec![(15, 18), (22, 25), (26, 29)]
        );
    }

    #[test]
    fn char_offset_follows_lines_and_character_columns() {
        let text = "one\r\ntwo\nthree";
        assert_eq!(char_offset(text, 0, 2), 2);
        assert_eq!(char_offset(text, 1, 0), 5);
        assert_eq!(char_offset(text, 2, 3), 12);
    }

    #[test]
    fn glob_star_stays_inside_a_segment_and_double_star_crosses() {
        assert!(glob_match("src/*.rs", "src/main.rs"));
        assert!(!glob_match("src/*.rs", "src/ui/diff.rs"));
        assert!(glob_match("src/**/*.rs", "src/ui/diff.rs"));
        assert!(glob_match("src/**/*.rs", "src/main.rs"));
        assert!(glob_match("**/*.rs", "main.rs"));
        assert!(glob_match("*.rs", "src/ui/diff.rs"));
        assert!(!glob_match("*.py", "src/ui/diff.rs"));
        assert!(glob_match("src/", "src/ui/diff.rs"));
        assert!(!glob_match("lib/", "src/ui/diff.rs"));
    }

    #[test]
    fn rows_follow_the_expanded_state() {
        let mut search = Search {
            files: vec![SearchFile {
                path: "a.rs".to_string(),
                matches: vec![
                    SearchMatch {
                        line: 0,
                        column: 0,
                        start: 0,
                        end: 1,
                        text: "a".to_string(),
                    },
                    SearchMatch {
                        line: 1,
                        column: 0,
                        start: 0,
                        end: 1,
                        text: "a".to_string(),
                    },
                ],
                expanded: true,
            }],
            ..Search::default()
        };
        search.rebuild_rows();
        assert_eq!(search.rows.len(), 3);
        search.selected = 1;
        search.collapse_selected();
        assert_eq!(search.rows.len(), 1);
        assert_eq!(search.selected, 0);
    }

    #[cfg(unix)]
    #[test]
    fn skips_symlinks_so_search_and_replace_stay_in_the_repository() {
        use std::process::Command;

        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join("repo");
        std::fs::create_dir_all(&root).expect("mkdir");
        std::fs::write(dir.path().join("outside.txt"), "SECRET\n").expect("outside file");
        std::fs::write(root.join("real.txt"), "SECRET\n").expect("real file");
        let init = Command::new("git")
            .args(["-C", root.to_str().expect("path"), "init", "-q"])
            .status()
            .expect("git init");
        assert!(init.success());
        std::os::unix::fs::symlink("../outside.txt", root.join("link.txt")).expect("symlink");
        let add = Command::new("git")
            .args(["-C", root.to_str().expect("path"), "add", "-A"])
            .status()
            .expect("git add");
        assert!(add.success());

        let repo = Repo::discover(&root).expect("repo");
        let results = find(&repo, &make_request("SECRET")).expect("find");
        let files: Vec<&str> = results
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        assert_eq!(files, vec!["real.txt"]);
    }

    #[test]
    fn keeps_zero_width_regex_matches() {
        let mut request = make_request("^");
        request.regex = true;
        let mut total = 0;
        let mut truncated = false;
        let matches = find_in_text("one\ntwo\n", &request, &mut total, &mut truncated);
        assert_eq!(matches.len(), 2, "line starts should be reported");
        assert_eq!((matches[0].line, matches[0].column), (0, 0));
        assert_eq!((matches[1].line, matches[1].column), (1, 0));

        let mut request = make_request("^\\s*$");
        request.regex = true;
        let mut total = 0;
        let matches = find_in_text("one\n\ntwo\n", &request, &mut total, &mut truncated);
        assert_eq!(matches.len(), 1, "the blank line should be found");
        assert_eq!(matches[0].line, 1);
    }

    #[test]
    fn case_insensitive_literal_search_uses_unicode_case_folding() {
        let mut total = 0;
        let mut truncated = false;
        // Greek final sigma: per-character lowercasing compares `Σ` with `σ`
        // and `ς` with `ς`, so this used to miss.
        let matches = find_in_text("ΟΔΟΣ\n", &make_request("οδος"), &mut total, &mut truncated);
        assert_eq!(matches.len(), 1);

        let mut total = 0;
        // U+212A KELVIN SIGN folds to `k`.
        let matches = find_in_text("\u{212a}\n", &make_request("k"), &mut total, &mut truncated);
        assert_eq!(matches.len(), 1);
    }

    #[test]
    fn regex_matches_report_the_line_column_for_long_lines() {
        let line = format!("{}needle{}", "a".repeat(1_000), "b".repeat(100));
        let mut request = make_request("needle");
        request.regex = true;
        let mut total = 0;
        let mut truncated = false;
        let matches = find_in_text(&line, &request, &mut total, &mut truncated);
        assert_eq!(matches.len(), 1);
        // `column` is the offset in the line even though `text` is a snippet.
        assert_eq!(matches[0].column, 1_000);
        assert!(matches[0].text.chars().count() <= 512);
    }
}
