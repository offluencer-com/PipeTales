//! The text of one open file, plus undo/redo.
//!
//! The text is kept as a list of lines. In a scene every line is one paragraph
//! (Enter starts a new paragraph), so a line can be long and wrap on screen.
//!
//! Columns (`Pos::col`) count characters, not bytes: "č" is one character but
//! two bytes in UTF-8, and counting characters keeps the cursor logic simple.
//!
//! Lines are stored as `Rc<String>` (a shared pointer). An undo snapshot only
//! copies the pointers, not the text, and `Rc::make_mut` copies a line only
//! when it is changed while a snapshot still shares it. So undo history costs
//! almost no memory, even for long chapters.

use std::rc::Rc;

/// A place in the text: line number and character column, both from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

impl Pos {
    pub fn new(line: usize, col: usize) -> Self {
        Pos { line, col }
    }
}

#[derive(Clone)]
struct Snapshot {
    lines: Vec<Rc<String>>,
    cursor: Pos,
}

/// How many undo steps are kept.
const UNDO_LIMIT: usize = 1000;

pub struct Buffer {
    lines: Vec<Rc<String>>,
    pub cursor: Pos,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Goes up by one on every change; used to notice "the text changed".
    pub version: u64,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new()
    }
}

/// Byte offset of character number `col` in `s` (or the end of `s`).
pub fn byte_idx(s: &str, col: usize) -> usize {
    s.char_indices().nth(col).map_or(s.len(), |(i, _)| i)
}

/// Number of characters in `s`.
pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

impl Buffer {
    /// An empty buffer: one empty line.
    pub fn new() -> Self {
        Buffer {
            lines: vec![Rc::new(String::new())],
            cursor: Pos::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            version: 0,
        }
    }

    pub fn from_text(text: &str) -> Self {
        let mut b = Buffer::new();
        b.lines = split_lines(text);
        b
    }

    /// The whole text, every line ending with a newline.
    pub fn to_text(&self) -> String {
        let mut out = String::with_capacity(self.lines.iter().map(|l| l.len() + 1).sum());
        for l in &self.lines {
            out.push_str(l);
            out.push('\n');
        }
        out
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |l| l.as_str())
    }

    pub fn line_len(&self, i: usize) -> usize {
        char_len(self.line(i))
    }

    pub fn lines(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(|l| l.as_str())
    }

    /// Character at `p`. At the end of a line (not the last one) this is '\n'.
    pub fn char_at(&self, p: Pos) -> Option<char> {
        let line = self.lines.get(p.line)?;
        match line.chars().nth(p.col) {
            Some(c) => Some(c),
            None if p.line + 1 < self.lines.len() && p.col == char_len(line) => Some('\n'),
            None => None,
        }
    }

    /// The next position in reading order (the end of a line counts as one
    /// position, standing for the line break). `None` at the very end.
    pub fn next_pos(&self, p: Pos) -> Option<Pos> {
        if p.col < self.line_len(p.line) {
            Some(Pos::new(p.line, p.col + 1))
        } else if p.line + 1 < self.lines.len() {
            Some(Pos::new(p.line + 1, 0))
        } else {
            None
        }
    }

    /// The previous position in reading order. `None` at the very start.
    pub fn prev_pos(&self, p: Pos) -> Option<Pos> {
        if p.col > 0 {
            Some(Pos::new(p.line, p.col - 1))
        } else if p.line > 0 {
            Some(Pos::new(p.line - 1, self.line_len(p.line - 1)))
        } else {
            None
        }
    }

    /// Keeps `p` inside the text. With `past_end` the cursor may sit after
    /// the last character (Insert mode); without it, on the last character.
    pub fn clamp(&self, p: Pos, past_end: bool) -> Pos {
        let line = p.line.min(self.lines.len() - 1);
        let len = self.line_len(line);
        let max = if past_end || len == 0 { len } else { len - 1 };
        Pos::new(line, p.col.min(max))
    }

    // ------------------------------------------------------------------
    // Undo / redo
    // ------------------------------------------------------------------

    /// Remember the current state, so the next change can be undone.
    /// Call this once before every change (one undo step = one command).
    pub fn checkpoint(&mut self) {
        self.undo.push(Snapshot { lines: self.lines.clone(), cursor: self.cursor });
        if self.undo.len() > UNDO_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Throw away the last checkpoint if nothing changed since it (for
    /// example Insert mode entered and left without typing).
    pub fn drop_checkpoint_if_unchanged(&mut self) {
        if let Some(last) = self.undo.last()
            && last.lines.len() == self.lines.len()
            && last.lines.iter().zip(&self.lines).all(|(a, b)| Rc::ptr_eq(a, b) || a == b)
        {
            self.undo.pop();
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo.pop() else { return false };
        let current = Snapshot { lines: std::mem::replace(&mut self.lines, snap.lines), cursor: self.cursor };
        self.redo.push(current);
        self.cursor = snap.cursor;
        self.version += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo.pop() else { return false };
        let current = Snapshot { lines: std::mem::replace(&mut self.lines, snap.lines), cursor: self.cursor };
        self.undo.push(current);
        self.cursor = snap.cursor;
        self.version += 1;
        true
    }

    // ------------------------------------------------------------------
    // Editing. All functions below change the text; none of them make an
    // undo checkpoint by themselves.
    // ------------------------------------------------------------------

    fn line_mut(&mut self, i: usize) -> &mut String {
        self.version += 1;
        Rc::make_mut(&mut self.lines[i])
    }

    /// Replaces the whole text (for example with an older version). Make a
    /// checkpoint first, so `u` brings the text back.
    pub fn set_text(&mut self, text: &str) {
        self.version += 1;
        self.lines = split_lines(text);
        self.cursor = self.clamp(self.cursor, false);
    }

    pub fn set_line(&mut self, i: usize, text: String) {
        self.version += 1;
        self.lines[i] = Rc::new(text);
    }

    /// Inserts `text` (may contain newlines) at `p`; returns the position
    /// right after the inserted text.
    pub fn insert_text(&mut self, p: Pos, text: &str) -> Pos {
        let p = self.clamp(p, true);
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or("");
        let rest: Vec<&str> = parts.collect();

        let line = self.line_mut(p.line);
        let at = byte_idx(line, p.col);
        if rest.is_empty() {
            line.insert_str(at, first);
            return Pos::new(p.line, p.col + char_len(first));
        }
        // Split the line: the tail goes after the last inserted part.
        let tail = line.split_off(at);
        line.push_str(first);
        let mut new_lines: Vec<Rc<String>> = Vec::with_capacity(rest.len());
        for (i, part) in rest.iter().enumerate() {
            let mut s = part.to_string();
            if i == rest.len() - 1 {
                s.push_str(&tail);
            }
            new_lines.push(Rc::new(s));
        }
        let end_line = p.line + rest.len();
        let end_col = char_len(rest[rest.len() - 1]);
        self.lines.splice(p.line + 1..p.line + 1, new_lines);
        Pos::new(end_line, end_col)
    }

    pub fn insert_char(&mut self, p: Pos, c: char) -> Pos {
        let mut tmp = [0u8; 4];
        self.insert_text(p, c.encode_utf8(&mut tmp))
    }

    /// Text between `a` and `b` (b not included); line breaks become '\n'.
    pub fn text_range(&self, a: Pos, b: Pos) -> String {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let a = self.clamp(a, true);
        let b = self.clamp(b, true);
        if a.line == b.line {
            let l = self.line(a.line);
            return l[byte_idx(l, a.col)..byte_idx(l, b.col)].to_string();
        }
        let mut out = String::new();
        let first = self.line(a.line);
        out.push_str(&first[byte_idx(first, a.col)..]);
        for i in a.line + 1..b.line {
            out.push('\n');
            out.push_str(self.line(i));
        }
        out.push('\n');
        let last = self.line(b.line);
        out.push_str(&last[..byte_idx(last, b.col)]);
        out
    }

    /// Deletes the text between `a` and `b` (b not included) and returns it.
    pub fn delete_range(&mut self, a: Pos, b: Pos) -> String {
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        let a = self.clamp(a, true);
        let b = self.clamp(b, true);
        if a == b {
            return String::new();
        }
        let removed = self.text_range(a, b);
        if a.line == b.line {
            let line = self.line_mut(a.line);
            let (s, e) = (byte_idx(line, a.col), byte_idx(line, b.col));
            line.replace_range(s..e, "");
        } else {
            let last = self.line(b.line);
            let tail = last[byte_idx(last, b.col)..].to_string();
            let first = self.line_mut(a.line);
            let at = byte_idx(first, a.col);
            first.truncate(at);
            first.push_str(&tail);
            self.lines.drain(a.line + 1..=b.line);
        }
        removed
    }

    /// Deletes whole lines `from..=to` and returns them joined with '\n'.
    /// The buffer always keeps at least one (empty) line.
    pub fn delete_lines(&mut self, from: usize, to: usize) -> String {
        let to = to.min(self.lines.len() - 1);
        if from > to {
            return String::new();
        }
        self.version += 1;
        let removed: Vec<String> = self.lines.drain(from..=to).map(|l| l.to_string()).collect();
        if self.lines.is_empty() {
            self.lines.push(Rc::new(String::new()));
        }
        removed.join("\n")
    }

    /// Inserts whole lines (text split on '\n') before line `at`.
    pub fn insert_lines(&mut self, at: usize, text: &str) {
        self.version += 1;
        let at = at.min(self.lines.len());
        let new_lines = split_lines(text);
        self.lines.splice(at..at, new_lines);
    }

    /// Joins line `i` with the next one, with one space between (like `J`).
    /// Returns the column where the join happened.
    pub fn join_lines(&mut self, i: usize) -> Option<usize> {
        if i + 1 >= self.lines.len() {
            return None;
        }
        let next = self.lines.remove(i + 1);
        let next = next.trim_start();
        let line = self.line_mut(i);
        let trimmed_len = line.trim_end().len();
        line.truncate(trimmed_len);
        let col = char_len(line);
        if !line.is_empty() && !next.is_empty() {
            line.push(' ');
        }
        line.push_str(next);
        Some(col)
    }
}

/// Splits text into lines, accepting "\n" and "\r\n". A final newline does
/// not create an extra empty line.
fn split_lines(text: &str) -> Vec<Rc<String>> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    let text = text.strip_suffix('\r').unwrap_or(text);
    text.split('\n')
        .map(|l| Rc::new(l.strip_suffix('\r').unwrap_or(l).to_string()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_and_save_round_trip() {
        let b = Buffer::from_text("Prvi red\r\nDrugi čćžšđ\n");
        assert_eq!(b.line_count(), 2);
        assert_eq!(b.line(1), "Drugi čćžšđ");
        assert_eq!(b.to_text(), "Prvi red\nDrugi čćžšđ\n");
        assert_eq!(Buffer::from_text("").line_count(), 1);
    }

    #[test]
    fn insert_and_delete_unicode() {
        let mut b = Buffer::from_text("čaj");
        let end = b.insert_char(Pos::new(0, 1), 'š');
        assert_eq!(b.line(0), "čšaj");
        assert_eq!(end, Pos::new(0, 2));
        let removed = b.delete_range(Pos::new(0, 0), Pos::new(0, 2));
        assert_eq!(removed, "čš");
        assert_eq!(b.line(0), "aj");
    }

    #[test]
    fn insert_multiline_and_delete_across_lines() {
        let mut b = Buffer::from_text("abcdef");
        let end = b.insert_text(Pos::new(0, 3), "X\nY\nZ");
        assert_eq!(b.to_text(), "abcX\nY\nZdef\n");
        assert_eq!(end, Pos::new(2, 1));
        let removed = b.delete_range(Pos::new(0, 2), Pos::new(2, 1));
        assert_eq!(removed, "cX\nY\nZ");
        assert_eq!(b.to_text(), "abdef\n");
    }

    #[test]
    fn delete_lines_keeps_one_line() {
        let mut b = Buffer::from_text("a\nb\nc");
        assert_eq!(b.delete_lines(0, 1), "a\nb");
        assert_eq!(b.to_text(), "c\n");
        b.delete_lines(0, 0);
        assert_eq!(b.line_count(), 1);
        assert_eq!(b.line(0), "");
    }

    #[test]
    fn undo_redo_restores_text_and_cursor() {
        let mut b = Buffer::from_text("jedan");
        b.checkpoint();
        b.cursor = Pos::new(0, 5);
        b.insert_text(Pos::new(0, 5), " dva");
        b.checkpoint();
        b.insert_text(Pos::new(0, 9), " tri");
        assert_eq!(b.line(0), "jedan dva tri");
        assert!(b.undo());
        assert_eq!(b.line(0), "jedan dva");
        assert!(b.undo());
        assert_eq!(b.line(0), "jedan");
        assert_eq!(b.cursor, Pos::new(0, 0));
        assert!(!b.undo());
        assert!(b.redo());
        assert!(b.redo());
        assert_eq!(b.line(0), "jedan dva tri");
    }

    #[test]
    fn join_lines_like_vim() {
        let mut b = Buffer::from_text("prvi  \n   drugi");
        assert_eq!(b.join_lines(0), Some(4));
        assert_eq!(b.line(0), "prvi drugi");
        assert_eq!(b.join_lines(0), None);
    }

    #[test]
    fn positions_walk_over_line_breaks() {
        let b = Buffer::from_text("ab\nc");
        assert_eq!(b.char_at(Pos::new(0, 2)), Some('\n'));
        assert_eq!(b.next_pos(Pos::new(0, 2)), Some(Pos::new(1, 0)));
        assert_eq!(b.prev_pos(Pos::new(1, 0)), Some(Pos::new(0, 2)));
        assert_eq!(b.next_pos(Pos::new(1, 1)), None);
        assert_eq!(b.char_at(Pos::new(1, 1)), None);
    }
}
