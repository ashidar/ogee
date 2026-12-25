//! Minimal single-buffer text input for the commit message.

use unicode_width::UnicodeWidthChar;

/// Width of a tab stop in the editor. `Tab` inserts this many spaces and the
/// file viewer draws a tab as the spaces it occupies, because ratatui drops
/// control characters from spans.
pub const TAB_WIDTH: usize = 4;

/// Display width of `ch` when it starts at display column `column`.
fn display_width(ch: char, column: usize) -> usize {
    match ch {
        '\n' => 0,
        '\t' => TAB_WIDTH - column % TAB_WIDTH,
        _ => UnicodeWidthChar::width(ch).unwrap_or(0).max(1),
    }
}

/// One display line produced by wrapping the buffer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VisualLine {
    pub chars: Vec<char>,
    /// Logical (newline-separated) line this segment belongs to.
    pub logical: usize,
    /// Character offset inside the logical line where this segment starts.
    pub start: usize,
    /// Character offset in the whole buffer where this segment starts.
    pub index: usize,
}

const UNDO_LIMIT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditKind {
    Typing,
    InsertChunk,
    Backspace,
    Delete,
    Clear,
}

impl EditKind {
    fn mergeable(self) -> bool {
        matches!(
            self,
            EditKind::Typing | EditKind::Backspace | EditKind::Delete
        )
    }
}

/// One reversible edit. `removed` and `inserted` are stored as characters so
/// undo and redo never have to copy the whole buffer.
#[derive(Debug, Clone)]
struct Edit {
    start: usize,
    removed: Vec<char>,
    inserted: Vec<char>,
    cursor_before: usize,
    cursor_after: usize,
    kind: EditKind,
}

#[derive(Debug, Default, Clone)]
pub struct Input {
    chars: Vec<char>,
    cursor: usize,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    can_merge: bool,
}

impl Input {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The buffer contents between two character offsets, clamped to the text.
    pub fn text_range(&self, start: usize, end: usize) -> String {
        let start = start.min(self.chars.len());
        let end = end.min(self.chars.len()).max(start);
        self.chars[start..end].iter().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set(&mut self, text: &str) {
        self.chars = text.chars().collect();
        self.cursor = self.chars.len();
        self.undo.clear();
        self.redo.clear();
        self.can_merge = false;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(edit) = self.undo.pop() else {
            return false;
        };
        let end = (edit.start + edit.inserted.len()).min(self.chars.len());
        self.chars.splice(
            edit.start.min(self.chars.len())..end,
            edit.removed.iter().copied(),
        );
        self.cursor = edit.cursor_before.min(self.chars.len());
        self.redo.push(edit);
        self.can_merge = false;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(edit) = self.redo.pop() else {
            return false;
        };
        let end = (edit.start + edit.removed.len()).min(self.chars.len());
        self.chars.splice(
            edit.start.min(self.chars.len())..end,
            edit.inserted.iter().copied(),
        );
        self.cursor = edit.cursor_after.min(self.chars.len());
        self.undo.push(edit);
        self.can_merge = false;
        true
    }

    fn push_edit(&mut self, edit: Edit) {
        let kind = edit.kind;
        if self.can_merge
            && let Some(last) = self.undo.last_mut()
            && last.kind == kind
        {
            match kind {
                EditKind::Typing
                    if last.start + last.inserted.len() == edit.start
                        && last.removed.is_empty()
                        && edit.removed.is_empty() =>
                {
                    last.inserted.extend(edit.inserted);
                    last.cursor_after = edit.cursor_after;
                    self.redo.clear();
                    return;
                }
                EditKind::Backspace
                    if last.start == edit.start + 1
                        && last.cursor_after == edit.cursor_before
                        && last.inserted.is_empty()
                        && edit.inserted.is_empty() =>
                {
                    let mut removed = edit.removed;
                    removed.extend(last.removed.iter().copied());
                    last.start = edit.start;
                    last.removed = removed;
                    last.cursor_after = edit.cursor_after;
                    self.redo.clear();
                    return;
                }
                EditKind::Delete
                    if last.start == edit.start
                        && last.cursor_before == edit.cursor_before
                        && last.inserted.is_empty()
                        && edit.inserted.is_empty() =>
                {
                    last.removed.extend(edit.removed);
                    self.redo.clear();
                    return;
                }
                _ => {}
            }
        }
        self.undo.push(edit);
        let overflow = self.undo.len().saturating_sub(UNDO_LIMIT);
        if overflow > 0 {
            self.undo.drain(0..overflow);
        }
        self.redo.clear();
        self.can_merge = kind.mergeable();
    }

    fn break_merge(&mut self) {
        self.can_merge = false;
    }

    /// Move the cursor to a character offset, clamped to the buffer.
    pub fn move_to(&mut self, index: usize) {
        self.cursor = index.min(self.chars.len());
        self.break_merge();
    }

    pub fn clear(&mut self) {
        if self.chars.is_empty() {
            self.cursor = 0;
            return;
        }
        let removed = std::mem::take(&mut self.chars);
        let cursor_before = self.cursor;
        self.cursor = 0;
        self.push_edit(Edit {
            start: 0,
            removed,
            inserted: Vec::new(),
            cursor_before,
            cursor_after: 0,
            kind: EditKind::Clear,
        });
    }

    pub fn insert(&mut self, ch: char) {
        let kind = if ch == '\n' {
            EditKind::InsertChunk
        } else {
            EditKind::Typing
        };
        let start = self.cursor;
        self.push_edit(Edit {
            start,
            removed: Vec::new(),
            inserted: vec![ch],
            cursor_before: start,
            cursor_after: start + 1,
            kind,
        });
        self.chars.insert(start, ch);
        self.cursor = start + 1;
    }

    /// Insert a run of text (such as a tab's spaces) as one undo step.
    pub fn insert_str(&mut self, text: &str) {
        let length = text.chars().count();
        if length == 0 {
            return;
        }
        let start = self.cursor;
        self.push_edit(Edit {
            start,
            removed: Vec::new(),
            inserted: text.chars().collect(),
            cursor_before: start,
            cursor_after: start + length,
            kind: EditKind::InsertChunk,
        });
        self.chars.splice(start..start, text.chars());
        self.cursor = start + length;
    }

    /// Paste clipboard text as a single undo step, normalising line endings and
    /// dropping terminal control characters. Returns whether anything changed.
    pub fn insert_pasted(&mut self, text: &str) -> bool {
        let mut cleaned = String::new();
        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    cleaned.push('\n');
                }
                '\n' | '\t' => cleaned.push(ch),
                ch if ch.is_control() => {}
                ch => cleaned.push(ch),
            }
        }
        if cleaned.is_empty() {
            return false;
        }
        self.insert_str(&cleaned);
        true
    }

    pub fn insert_newline(&mut self) {
        self.insert('\n');
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let index = self.cursor - 1;
        let removed = vec![self.chars[index]];
        self.push_edit(Edit {
            start: index,
            removed,
            inserted: Vec::new(),
            cursor_before: self.cursor,
            cursor_after: index,
            kind: EditKind::Backspace,
        });
        self.chars.remove(index);
        self.cursor = index;
    }

    pub fn delete(&mut self) {
        if self.cursor >= self.chars.len() {
            return;
        }
        let index = self.cursor;
        let removed = vec![self.chars[index]];
        self.push_edit(Edit {
            start: index,
            removed,
            inserted: Vec::new(),
            cursor_before: index,
            cursor_after: index,
            kind: EditKind::Delete,
        });
        self.chars.remove(index);
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
        self.break_merge();
    }

    pub fn right(&mut self) {
        if self.cursor < self.chars.len() {
            self.cursor += 1;
        }
        self.break_merge();
    }

    pub fn up(&mut self) {
        self.move_vertical(-1);
    }

    pub fn down(&mut self) {
        self.move_vertical(1);
    }

    fn move_vertical(&mut self, delta: isize) {
        self.break_merge();
        let (line, column) = self.cursor_position();
        let target = line as isize + delta;
        if target < 0 || target as usize >= self.line_count() {
            return;
        }
        let mut current = 0usize;
        let mut start = 0usize;
        for (index, ch) in self.chars.iter().enumerate() {
            if current == target as usize {
                break;
            }
            if *ch == '\n' {
                current += 1;
                start = index + 1;
            }
        }
        let end = self.chars[start..]
            .iter()
            .position(|ch| *ch == '\n')
            .map(|offset| start + offset)
            .unwrap_or(self.chars.len());
        self.cursor = (start + column).min(end);
    }

    pub fn line_count(&self) -> usize {
        1 + self.chars.iter().filter(|ch| **ch == '\n').count()
    }

    /// Wrap the buffer into visual lines of the given display width, and
    /// return the cursor position as (line, display column).
    pub fn layout(&self, width: usize) -> (Vec<Vec<char>>, (usize, usize)) {
        let (lines, cursor) = self.layout_with_source(width);
        (lines.into_iter().map(|line| line.chars).collect(), cursor)
    }

    /// Like [`Input::layout`], but also reports which logical line each visual
    /// line belongs to and where it starts inside that line. The file viewer
    /// uses this to highlight wide lines without losing colours at the wrap.
    pub fn layout_with_source(&self, width: usize) -> (Vec<VisualLine>, (usize, usize)) {
        let width = width.max(1);
        let mut lines: Vec<VisualLine> = vec![VisualLine::default()];
        let mut column = 0usize;
        let mut cursor_position = (0usize, 0usize);
        let mut seen_cursor = false;
        let mut logical = 0usize;
        let mut logical_base = 0usize;

        for (index, ch) in self.chars.iter().enumerate() {
            let mut char_width = 0usize;
            if *ch != '\n' {
                // Tabs depend on the column, and a wrap resets it, so measure
                // again after starting a new visual line.
                char_width = display_width(*ch, column);
                if column + char_width > width
                    && !lines.last().is_some_and(|line| line.chars.is_empty())
                {
                    lines.push(VisualLine {
                        chars: Vec::new(),
                        logical,
                        start: index - logical_base,
                        index,
                    });
                    column = 0;
                    char_width = display_width(*ch, column);
                }
            }
            if index == self.cursor {
                cursor_position = (lines.len() - 1, column);
                seen_cursor = true;
            }
            if *ch == '\n' {
                logical += 1;
                logical_base = index + 1;
                lines.push(VisualLine {
                    chars: Vec::new(),
                    logical,
                    start: 0,
                    index: index + 1,
                });
                column = 0;
            } else {
                lines
                    .last_mut()
                    .expect("layout always has a line")
                    .chars
                    .push(*ch);
                column += char_width;
            }
        }

        if !seen_cursor || self.cursor >= self.chars.len() {
            cursor_position = (lines.len() - 1, column);
        }
        (lines, cursor_position)
    }

    /// Move the cursor to the closest character to a visual line and column.
    /// The mapping matches [`Input::layout`], so clicking a rendered cell puts
    /// the caret on the character that was clicked.
    pub fn move_to_visual(&mut self, width: usize, row: usize, column: usize) {
        self.break_merge();
        let width = width.max(1);
        let mut positions: Vec<(usize, usize)> = Vec::with_capacity(self.chars.len() + 1);
        let mut line = 0usize;
        let mut col = 0usize;

        for ch in &self.chars {
            let mut char_width = 0usize;
            if *ch != '\n' {
                char_width = display_width(*ch, col);
                if col + char_width > width && col > 0 {
                    line += 1;
                    col = 0;
                    char_width = display_width(*ch, col);
                }
            }
            positions.push((line, col));
            if *ch == '\n' {
                line += 1;
                col = 0;
            } else {
                col += char_width;
            }
        }
        positions.push((line, col));

        let last_line = positions.last().map(|(line, _)| *line).unwrap_or(0);
        if row > last_line {
            self.cursor = self.chars.len();
            return;
        }

        let mut cursor = None;
        for (index, (line, col)) in positions.iter().enumerate() {
            if *line > row {
                break;
            }
            if *line != row {
                continue;
            }
            if *col > column {
                break;
            }
            cursor = Some(index);
        }
        self.cursor = cursor.unwrap_or(0);
    }

    pub fn home(&mut self) {
        self.break_merge();
        self.cursor = self.chars[..self.cursor]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map(|index| index + 1)
            .unwrap_or(0);
    }

    /// Move the cursor to the start of a zero-based logical line.
    pub fn goto_line(&mut self, line: usize) {
        self.break_merge();
        let line = line.min(self.line_count().saturating_sub(1));
        let mut current = 0usize;
        let mut start = 0usize;
        for (index, ch) in self.chars.iter().enumerate() {
            if current == line {
                break;
            }
            if *ch == '\n' {
                current += 1;
                start = index + 1;
            }
        }
        self.cursor = start;
    }

    pub fn end(&mut self) {
        self.break_merge();
        self.cursor = self.chars[self.cursor..]
            .iter()
            .position(|ch| *ch == '\n')
            .map(|offset| self.cursor + offset)
            .unwrap_or(self.chars.len());
    }

    /// Cursor position as (line, column), counting `\n` as a line break.
    pub fn cursor_position(&self) -> (usize, usize) {
        let mut line = 0;
        let mut column = 0;
        for ch in &self.chars[..self.cursor] {
            if *ch == '\n' {
                line += 1;
                column = 0;
            } else {
                column += 1;
            }
        }
        (line, column)
    }

    /// Lines as character vectors, for cursor-aware rendering.
    pub fn lines(&self) -> Vec<Vec<char>> {
        let mut lines = vec![Vec::new()];
        for ch in &self.chars {
            if *ch == '\n' {
                lines.push(Vec::new());
            } else {
                lines.last_mut().expect("at least one line").push(*ch);
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inserts_and_deletes_at_cursor() {
        let mut input = Input::default();
        input.set("abc");
        input.home();
        input.insert('X');
        assert_eq!(input.text(), "Xabc");
        input.right();
        input.delete();
        assert_eq!(input.text(), "Xac");
        input.end();
        input.backspace();
        assert_eq!(input.text(), "Xa");
    }

    #[test]
    fn typing_is_undone_as_a_group_and_redone() {
        let mut input = Input::default();
        input.insert('a');
        input.insert('b');
        input.insert('c');
        assert_eq!(input.text(), "abc");
        assert!(input.undo());
        assert_eq!(input.text(), "");
        assert_eq!(input.cursor(), 0);
        assert!(input.redo());
        assert_eq!(input.text(), "abc");
        assert_eq!(input.cursor(), 3);
    }

    #[test]
    fn cursor_movement_breaks_typing_groups() {
        let mut input = Input::default();
        input.insert('a');
        input.left();
        input.right();
        input.insert('b');
        assert_eq!(input.text(), "ab");
        assert!(input.undo());
        assert_eq!(input.text(), "a");
        assert!(input.undo());
        assert_eq!(input.text(), "");
        assert!(!input.undo());
    }

    #[test]
    fn backspace_and_delete_runs_undo_together_with_the_cursor() {
        let mut input = Input::default();
        input.set("abcd");
        input.backspace();
        input.backspace();
        assert_eq!(input.text(), "ab");
        assert!(input.undo());
        assert_eq!(input.text(), "abcd");
        assert_eq!(input.cursor(), 4);

        input.home();
        input.delete();
        input.delete();
        assert_eq!(input.text(), "cd");
        assert!(input.undo());
        assert_eq!(input.text(), "abcd");
        assert_eq!(input.cursor(), 0);
    }

    #[test]
    fn newlines_tabs_and_clear_are_separate_undo_steps() {
        let mut input = Input::default();
        input.insert('a');
        input.insert_newline();
        input.insert('b');
        assert!(input.undo());
        assert_eq!(input.text(), "a\n");
        assert!(input.undo());
        assert_eq!(input.text(), "a");
        assert!(input.undo());
        assert_eq!(input.text(), "");

        input.set("hello");
        input.move_to(2);
        input.clear();
        assert_eq!(input.text(), "");
        assert!(input.undo());
        assert_eq!(input.text(), "hello");
        assert_eq!(input.cursor(), 2);

        input.set("");
        input.insert_str("    ");
        input.insert('x');
        assert!(input.undo());
        assert_eq!(input.text(), "    ");
        assert!(input.undo());
        assert_eq!(input.text(), "");
    }

    #[test]
    fn pasted_text_is_one_undo_step_and_drops_control_characters() {
        let mut input = Input::default();
        assert!(input.insert_pasted("one\r\ntwo\rthree\x07"));
        assert_eq!(input.text(), "one\ntwo\nthree");
        assert!(input.undo());
        assert_eq!(input.text(), "");
        assert!(!input.insert_pasted("\x00\x01"));
    }

    #[test]
    fn new_edits_drop_the_redo_history_and_set_clears_undo() {
        let mut input = Input::default();
        input.insert('a');
        input.undo();
        assert!(input.can_redo());
        input.insert('b');
        assert!(!input.can_redo());
        assert!(!input.redo());
        assert!(input.can_undo());

        input.set("loaded");
        assert!(!input.can_undo());
        assert!(!input.can_redo());
    }

    #[test]
    fn undo_history_is_bounded() {
        let mut input = Input::default();
        for _ in 0..(UNDO_LIMIT + 5) {
            input.insert_str("a");
        }
        let mut count = 0;
        while input.undo() {
            count += 1;
        }
        assert_eq!(count, UNDO_LIMIT);
        assert_eq!(input.text(), "aaaaa");
    }

    #[test]
    fn home_and_end_work_per_line() {
        let mut input = Input::default();
        input.set("one\ntwo\n");
        assert_eq!(input.cursor_position(), (2, 0));
        input.home();
        assert_eq!(input.cursor_position(), (2, 0));
        input.left();
        input.left();
        assert_eq!(input.cursor_position(), (1, 2));
        input.end();
        assert_eq!(input.cursor_position(), (1, 3));
    }

    #[test]
    fn multiline_cursor_position() {
        let mut input = Input::default();
        input.set("ab\ncde");
        assert_eq!(input.cursor_position(), (1, 3));
        assert_eq!(input.lines().len(), 2);
    }

    #[test]
    fn move_to_visual_places_the_caret_on_the_clicked_character() {
        let mut input = Input::default();
        input.set("abc\ndef");
        input.move_to_visual(20, 1, 2);
        assert_eq!(input.cursor_position(), (1, 2));

        input.move_to_visual(20, 0, 1);
        assert_eq!(input.cursor_position(), (0, 1));

        input.move_to_visual(20, 0, 99);
        assert_eq!(input.cursor_position(), (0, 3));
    }

    #[test]
    fn move_to_visual_follows_wrapped_lines() {
        let mut input = Input::default();
        input.set("abcdefgh");

        input.move_to_visual(5, 1, 2);
        let (_, (line, column)) = input.layout(5);
        assert_eq!((line, column), (1, 2));

        input.move_to_visual(5, 0, 4);
        let (_, (line, column)) = input.layout(5);
        assert_eq!((line, column), (0, 4));
    }

    #[test]
    fn move_to_visual_clamps_to_the_end_of_the_buffer() {
        let mut input = Input::default();
        input.set("ab");
        input.move_to_visual(20, 10, 3);
        assert_eq!(input.cursor(), 2);
    }

    #[test]
    fn layout_with_source_maps_wrapped_segments() {
        let mut input = Input::default();
        input.set("abcdefgh\nxy");
        let (lines, _) = input.layout_with_source(5);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].chars.iter().collect::<String>(), "abcde");
        assert_eq!((lines[0].logical, lines[0].start), (0, 0));
        assert_eq!(lines[1].chars.iter().collect::<String>(), "fgh");
        assert_eq!((lines[1].logical, lines[1].start), (0, 5));
        assert_eq!(lines[2].chars.iter().collect::<String>(), "xy");
        assert_eq!((lines[2].logical, lines[2].start), (1, 0));
        assert_eq!(
            lines.iter().map(|line| line.index).collect::<Vec<_>>(),
            vec![0, 5, 9]
        );
    }

    #[test]
    fn move_to_clamps_the_character_offset() {
        let mut input = Input::default();
        input.set("abcd");
        input.move_to(2);
        assert_eq!(input.cursor(), 2);
        input.move_to(99);
        assert_eq!(input.cursor(), 4);
    }

    #[test]
    fn text_range_is_clamped_to_the_buffer() {
        let mut input = Input::default();
        input.set("ab\ncd");
        assert_eq!(input.text_range(1, 4), "b\nc");
        assert_eq!(input.text_range(3, 99), "cd");
        assert_eq!(input.text_range(9, 10), "");
    }

    #[test]
    fn goto_line_moves_to_the_line_start_and_clamps() {
        let mut input = Input::default();
        input.set("one\ntwo\nthree");
        input.goto_line(1);
        assert_eq!(input.cursor_position(), (1, 0));
        input.goto_line(99);
        assert_eq!(input.cursor_position(), (2, 0));
    }

    #[test]
    fn tabs_take_the_width_of_a_tab_stop() {
        let mut input = Input::default();
        input.set("\tx");
        let (lines, (row, column)) = input.layout(80);
        assert_eq!(lines[0], vec!['\t', 'x']);
        assert_eq!((row, column), (0, TAB_WIDTH + 1));

        // Clicking at the first column after the tab lands on `x`.
        input.move_to_visual(80, 0, TAB_WIDTH);
        assert_eq!(input.cursor(), 1);
    }
}
