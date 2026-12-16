//! Find and replace (`Space /` or `Ctrl+Shift+F`; `Space r` or
//! `Ctrl+Shift+R` starts in the "Replace with" field).
//!
//! A page like Settings: a "Find" field, a "Replace with" field, Match case
//! and Whole word, and the scope (this file or the whole book). Every place
//! found is listed under its file with the words around it; Enter or a click
//! opens it in the text. Replace changes the chosen place, Replace all every
//! one, and one Undo brings back all the files a Replace all changed.
//!
//! The rules for matching (`find_in_line`, `replace_in`) are plain functions,
//! so they are tested without a window.

use std::path::{Path, PathBuf};

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::input::{InputResult, LineInput};
use crate::project::{self, Book};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// "Vladis" finds only "Vladis", not "vladis".
    pub match_case: bool,
    /// "pas" does not find "pasti".
    pub whole_word: bool,
}

/// Every place `query` is in `line`, as character ranges.
pub fn find_in_line(line: &str, query: &str, o: Options) -> Vec<(usize, usize)> {
    if query.is_empty() {
        return Vec::new();
    }
    if o.match_case {
        return find_exact(line, query, o.whole_word);
    }
    // ignoring case: look in the lower-case line, when lowering keeps every
    // letter one letter (almost always; "İ" is one that does not)
    let (l, q) = (lower(line), lower(query));
    if l.chars().count() == line.chars().count() && q.chars().count() == query.chars().count() {
        find_exact(&l, &q, o.whole_word)
    } else {
        find_slow(line, query, o)
    }
}

/// Lower case letter by letter (unlike `str::to_lowercase`, a letter does not
/// depend on its neighbours: Σ is always σ), so it agrees with `find_slow`.
fn lower(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).collect()
}

/// Finds `query` as it is, quickly (byte search), and counts in characters.
fn find_exact(line: &str, query: &str, whole_word: bool) -> Vec<(usize, usize)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let q_chars = query.chars().count();
    let mut out = Vec::new();
    let mut from = 0; // bytes
    let (mut counted_to, mut chars_before) = (0, 0); // char index of byte `counted_to`
    while let Some(i) = line[from..].find(query) {
        let start = from + i;
        let end = start + query.len();
        let bounded = !whole_word
            || line[..start].chars().next_back().is_none_or(|c| !word(c)) && line[end..].chars().next().is_none_or(|c| !word(c));
        if bounded {
            chars_before += line[counted_to..start].chars().count();
            counted_to = start;
            out.push((chars_before, chars_before + q_chars));
            from = end; // places never overlap
        } else {
            from = start + line[start..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// The same, letter by letter (for the rare letters that change length
/// when lowered).
fn find_slow(line: &str, query: &str, o: Options) -> Vec<(usize, usize)> {
    let text: Vec<char> = line.chars().collect();
    let q: Vec<char> = query.chars().collect();
    if q.is_empty() || q.len() > text.len() {
        return Vec::new();
    }
    let same = |a: char, b: char| a == b || !o.match_case && a.to_lowercase().eq(b.to_lowercase());
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut i = 0;
    while i + q.len() <= text.len() {
        let hit = q.iter().enumerate().all(|(k, &c)| same(text[i + k], c));
        let end = i + q.len();
        let bounded = !o.whole_word || (i == 0 || !word(text[i - 1])) && (end == text.len() || !word(text[end]));
        if hit && bounded {
            out.push((i, end));
            i = end; // places never overlap
        } else {
            i += 1;
        }
    }
    out
}

/// The text with every place replaced, and how many there were.
pub fn replace_in(text: &str, query: &str, with: &str, o: Options) -> (String, usize) {
    let mut count = 0;
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let hits = find_in_line(line, query, o);
            count += hits.len();
            replace_hits(line, &hits, with)
        })
        .collect();
    (lines.join("\n"), count)
}

/// `line` with the given character ranges replaced.
fn replace_hits(line: &str, hits: &[(usize, usize)], with: &str) -> String {
    if hits.is_empty() {
        return line.to_string();
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    for &(a, b) in hits {
        out.extend(&chars[at..a]);
        out.push_str(with);
        at = b;
    }
    out.extend(&chars[at..]);
    out
}

/// One place found.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Which file (index into the page's files).
    pub file: usize,
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    ThisFile,
    Book,
}

/// What the page asks the app to do.
#[derive(Debug, PartialEq)]
pub enum FindEvent {
    /// Show this place in the text (and close the page).
    Open { path: PathBuf, line: usize, start: usize, end: usize },
    /// Replace one place, or every place listed, in these files:
    /// (file, its new text, how many).
    Write { changes: Vec<(PathBuf, String, usize)> },
    Undo,
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Back,
    Field(usize),
    MatchCase,
    WholeWord,
    Scope(Scope),
    Replace,
    ReplaceAll,
    Undo,
    Row(usize),
}

pub struct FindPage {
    fields: [LineInput; 2],
    /// 0 = Find, 1 = Replace with.
    field: usize,
    pub options: Options,
    pub scope: Scope,
    /// The book's text files and their text (the open file as it is in the
    /// editor, saved or not).
    files: Vec<(PathBuf, String)>,
    /// The same texts in lower case, to skip files without the word quickly.
    lower: Vec<String>,
    /// Lowering kept every letter one letter (almost always).
    same_len: Vec<bool>,
    /// The open file, if any (for "this file").
    open: Option<PathBuf>,
    pub found: Vec<Found>,
    selected: usize,
    top: usize,
    /// A Replace all can be taken back (the app keeps the old texts).
    pub can_undo: bool,
    hits: Vec<(Rect, Hit)>,
    rows_shown: usize,
}

impl FindPage {
    /// `replacing`: start in the "Replace with" field.
    pub fn new(book: &Book, open: Option<(&Path, String)>, replacing: bool, initial: &str) -> FindPage {
        let mut page = FindPage {
            fields: [LineInput::new("", initial), LineInput::new("", "")],
            field: if replacing && !initial.is_empty() { 1 } else { 0 },
            options: Options::default(),
            scope: if open.is_some() { Scope::ThisFile } else { Scope::Book },
            files: Vec::new(),
            lower: Vec::new(),
            same_len: Vec::new(),
            open: open.as_ref().map(|(p, _)| p.to_path_buf()),
            found: Vec::new(),
            selected: 0,
            top: 0,
            can_undo: false,
            hits: Vec::new(),
            rows_shown: 10,
        };
        page.reload(book, open);
        page
    }

    /// Reads the book's files again (after a replace, or a change).
    pub fn reload(&mut self, book: &Book, open: Option<(&Path, String)>) {
        let mut files = Vec::new();
        collect(&book.root, true, &mut files);
        self.files = files
            .into_iter()
            .filter_map(|p| {
                if let Some((o, text)) = &open
                    && *o == p.as_path()
                {
                    return Some((p, text.clone()));
                }
                std::fs::read_to_string(&p).ok().map(|t| (p, t))
            })
            .collect();
        self.lower = self.files.iter().map(|(_, t)| lower(t)).collect();
        self.same_len = self.files.iter().zip(&self.lower).map(|((_, t), l)| t.chars().count() == l.chars().count()).collect();
        self.search();
    }

    pub fn query(&self) -> &str {
        &self.fields[0].text
    }

    pub fn replacement(&self) -> &str {
        &self.fields[1].text
    }

    /// Finds every place again (after typing, or a change of options).
    pub fn search(&mut self) {
        self.found.clear();
        let q = self.fields[0].text.clone();
        if q.is_empty() {
            return;
        }
        let lower_q = lower(&q);
        for (i, (path, text)) in self.files.iter().enumerate() {
            if self.scope == Scope::ThisFile && self.open.as_deref() != Some(path.as_path()) {
                continue;
            }
            // most files do not have the word at all
            let has = if self.options.match_case { text.contains(q.as_str()) } else { self.lower[i].contains(lower_q.as_str()) };
            if !has && lower_q.chars().count() == q.chars().count() {
                continue;
            }
            // ignoring case, the lower-case copy is searched as it is when
            // it has the same letters (positions then agree)
            let quick = !self.options.match_case && self.same_len[i] && lower_q.chars().count() == q.chars().count();
            let source = if quick { &self.lower[i] } else { text };
            for (n, line) in source.split('\n').enumerate() {
                let hits = if quick { find_exact(line, &lower_q, self.options.whole_word) } else { find_in_line(line, &q, self.options) };
                for (a, b) in hits {
                    self.found.push(Found { file: i, line: n, start: a, end: b });
                }
            }
        }
        self.selected = self.selected.min(self.found.len().saturating_sub(1));
    }

    /// How many files have places found.
    pub fn file_count(&self) -> usize {
        let mut files: Vec<usize> = self.found.iter().map(|f| f.file).collect();
        files.dedup();
        files.len()
    }

    /// The new text of every file with places found (Replace all).
    fn replace_all(&self) -> Vec<(PathBuf, String, usize)> {
        let (q, with) = (self.query(), self.replacement());
        let mut out = Vec::new();
        let mut done: Vec<usize> = Vec::new();
        for f in &self.found {
            if done.contains(&f.file) {
                continue;
            }
            done.push(f.file);
            let (path, text) = &self.files[f.file];
            let (new, n) = replace_in(text, q, with, self.options);
            out.push((path.clone(), new, n));
        }
        out
    }

    /// The new text of the selected place's file, with only that place changed.
    fn replace_one(&self) -> Option<(PathBuf, String, usize)> {
        let f = self.found.get(self.selected)?;
        let (path, text) = &self.files[f.file];
        let lines: Vec<String> = text
            .split('\n')
            .enumerate()
            .map(|(n, l)| if n == f.line { replace_hits(l, &[(f.start, f.end)], self.replacement()) } else { l.to_string() })
            .collect();
        Some((path.clone(), lines.join("\n"), 1))
    }

    fn open_selected(&self) -> Vec<FindEvent> {
        match self.found.get(self.selected) {
            Some(f) => vec![FindEvent::Open { path: self.files[f.file].0.clone(), line: f.line, start: f.start, end: f.end }],
            None => Vec::new(),
        }
    }

    pub fn is_idle(&self) -> bool {
        false // always typing in a field
    }

    pub fn paste(&mut self, text: &str) {
        self.fields[self.field].paste(text);
        if self.field == 0 {
            self.search();
        }
    }

    pub fn handle_key(&mut self, k: KeyPress) -> Vec<FindEvent> {
        let step = |s: &mut Self, d: i32| {
            if !s.found.is_empty() {
                s.selected = (s.selected as i32 + d).clamp(0, s.found.len() as i32 - 1) as usize;
            }
        };
        match k.key {
            Key::Esc => return vec![FindEvent::Close],
            Key::Tab => self.field = 1 - self.field,
            Key::Down => step(self, 1),
            Key::Up => step(self, -1),
            Key::Char('j' | 'n') if k.ctrl => step(self, 1),
            Key::Char('k' | 'p') if k.ctrl => step(self, -1),
            // Ctrl+Enter: replace all
            Key::Enter if k.ctrl => return self.write_all(),
            // in Find: show the place; in Replace with: replace it, go on
            Key::Enter if self.field == 0 => return self.open_selected(),
            Key::Enter => return self.write_one(),
            _ => {
                let before = self.fields[0].text.clone();
                if let InputResult::Cancel = self.fields[self.field].handle(k) {
                    return vec![FindEvent::Close];
                }
                if self.fields[0].text != before {
                    self.selected = 0;
                    self.top = 0;
                    self.search();
                }
            }
        }
        Vec::new()
    }

    fn write_one(&self) -> Vec<FindEvent> {
        match self.replace_one() {
            Some(c) => vec![FindEvent::Write { changes: vec![c] }],
            None => Vec::new(),
        }
    }

    fn write_all(&self) -> Vec<FindEvent> {
        if self.found.is_empty() {
            return Vec::new();
        }
        vec![FindEvent::Write { changes: self.replace_all() }]
    }

    pub fn click(&mut self, pos: Pos2) -> Vec<FindEvent> {
        let Some(&(_, hit)) = self.hits.iter().find(|(r, _)| r.contains(pos)) else { return Vec::new() };
        match hit {
            Hit::Back => return vec![FindEvent::Close],
            Hit::Field(i) => self.field = i,
            Hit::MatchCase => {
                self.options.match_case = !self.options.match_case;
                self.search();
            }
            Hit::WholeWord => {
                self.options.whole_word = !self.options.whole_word;
                self.search();
            }
            Hit::Scope(s) => {
                self.scope = s;
                self.selected = 0;
                self.top = 0;
                self.search();
            }
            Hit::Replace => return self.write_one(),
            Hit::ReplaceAll => return self.write_all(),
            Hit::Undo => return vec![FindEvent::Undo],
            Hit::Row(i) => {
                self.selected = i;
                return self.open_selected();
            }
        }
        Vec::new()
    }

    pub fn scroll_by(&mut self, rows: i32) {
        let max = self.found.len().saturating_sub(self.rows_shown);
        self.top = (self.top as i32 + rows).clamp(0, max as i32) as usize;
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    pub fn draw(&mut self, painter: &Painter, area: Rect, book_root: &Path) {
        let t = theme::t();
        self.hits.clear();
        painter.rect_filled(area, 0.0, t.bg);
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        let hot = |r: Rect| hover.is_some_and(|p| r.contains(p));
        let width = (area.width() - 64.0).clamp(200.0, 700.0);
        let left = area.center().x - width / 2.0;
        let right = left + width;

        // ← Find and replace
        let back = Rect::from_min_size(pos2(left - 8.0, area.top() + 18.0), vec2(36.0, 36.0));
        if hot(back) {
            painter.rect_filled(back, 6.0, t.row);
        }
        crate::settings_page::arrow_left(painter, back.center(), t.text);
        self.hits.push((back, Hit::Back));
        painter.text(pos2(back.right() + 8.0, back.center().y), Align2::LEFT_CENTER, "Find and replace", FontId::proportional(22.0), t.accent);

        // the two fields
        let mut y = area.top() + 74.0;
        for (i, label) in ["Find", "Replace with"].into_iter().enumerate() {
            painter.text(pos2(left, y + 17.0), Align2::LEFT_CENTER, label, FontId::proportional(14.0), t.faint);
            let field = Rect::from_min_max(pos2(left + 110.0, y), pos2(right, y + 34.0));
            let on = self.field == i;
            painter.rect(field, 6.0, t.panel, Stroke::new(1.0, if on { t.accent.gamma_multiply(0.8) } else { t.row }), StrokeKind::Inside);
            if self.fields[i].text.is_empty() && !on {
                let hint = if i == 0 { "a word or a name" } else { "(empty: the places are removed)" };
                painter.text(pos2(field.left() + 10.0, field.center().y), Align2::LEFT_CENTER, hint, FontId::proportional(15.0), t.faint.gamma_multiply(0.7));
            }
            if on {
                self.fields[i].draw_in(painter, field.shrink2(vec2(10.0, 0.0)), 16.0);
            } else {
                painter.with_clip_rect(field.shrink2(vec2(10.0, 0.0))).text(
                    pos2(field.left() + 10.0, field.center().y),
                    Align2::LEFT_CENTER,
                    &self.fields[i].text,
                    FontId::proportional(16.0),
                    t.text,
                );
            }
            self.hits.push((field, Hit::Field(i)));
            y += 44.0;
        }

        // options and scope, as small switches
        let mut x = left + 110.0;
        let chip = |painter: &Painter, x: &mut f32, label: &str, on: bool, hits: &mut Vec<(Rect, Hit)>, hit: Hit| {
            let g = painter.layout_no_wrap(label.to_string(), FontId::proportional(13.5), if on { t.accent } else { t.faint });
            let r = Rect::from_min_size(pos2(*x, y), vec2(g.size().x + 22.0, 28.0));
            let fill = if on { t.row } else if hover.is_some_and(|p| r.contains(p)) { t.panel } else { t.bg };
            painter.rect(r, 14.0, fill, Stroke::new(1.0, if on { t.accent.gamma_multiply(0.6) } else { t.row }), StrokeKind::Inside);
            painter.galley(pos2(r.left() + 11.0, r.center().y - g.size().y / 2.0), g, Color32::PLACEHOLDER);
            hits.push((r, hit));
            *x = r.right() + 8.0;
        };
        chip(painter, &mut x, "Match case", self.options.match_case, &mut self.hits, Hit::MatchCase);
        chip(painter, &mut x, "Whole word", self.options.whole_word, &mut self.hits, Hit::WholeWord);
        x += 14.0;
        if self.open.is_some() {
            chip(painter, &mut x, "This file", self.scope == Scope::ThisFile, &mut self.hits, Hit::Scope(Scope::ThisFile));
        }
        chip(painter, &mut x, "Whole book", self.scope == Scope::Book, &mut self.hits, Hit::Scope(Scope::Book));
        y += 44.0;

        // how many, and the buttons
        let n = self.found.len();
        let summary = match (n, self.file_count()) {
            _ if self.query().is_empty() => String::new(),
            (0, _) => "nothing found".into(),
            (1, _) => "1 place".into(),
            (n, 1) => format!("{n} places"),
            (n, f) => format!("{n} places in {f} files"),
        };
        painter.text(pos2(left, y + 15.0), Align2::LEFT_CENTER, summary, FontId::proportional(14.0), t.faint);
        let mut bx = right;
        let mut button = |painter: &Painter, label: &str, hit: Hit, enabled: bool| {
            let g = painter.layout_no_wrap(label.to_string(), FontId::proportional(14.0), t.text);
            let r = Rect::from_min_size(pos2(bx - g.size().x - 24.0, y), vec2(g.size().x + 24.0, 30.0));
            let color = if enabled { t.text } else { t.faint.gamma_multiply(0.6) };
            painter.rect(r, 5.0, if enabled && hover.is_some_and(|p| r.contains(p)) { t.row } else { t.panel }, Stroke::new(1.0, t.row), StrokeKind::Inside);
            painter.galley(pos2(r.left() + 12.0, r.center().y - g.size().y / 2.0), g, color);
            if enabled {
                self.hits.push((r, hit));
            }
            bx = r.left() - 8.0;
        };
        button(painter, "Replace all", Hit::ReplaceAll, n > 0);
        button(painter, "Replace", Hit::Replace, n > 0);
        if self.can_undo {
            button(painter, "Undo", Hit::Undo, true);
        }
        y += 42.0;
        painter.line_segment([pos2(left, y), pos2(right, y)], Stroke::new(1.0, t.row));
        y += 8.0;

        // the places, under the name of their file
        let row_h = 30.0;
        let bottom = area.bottom() - 40.0;
        self.rows_shown = (((bottom - y) / row_h).floor() as usize).max(1);
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + self.rows_shown {
            self.top = self.selected + 1 - self.rows_shown;
        }
        let mut last_file = None;
        for i in self.top..self.found.len() {
            let f = &self.found[i];
            if last_file != Some(f.file) {
                if y + row_h * 2.0 > bottom {
                    break;
                }
                let name = file_label(book_root, &self.files[f.file].0);
                painter.text(pos2(left, y + row_h / 2.0), Align2::LEFT_CENTER, name, FontId::proportional(13.0), t.accent.gamma_multiply(0.85));
                y += row_h;
                last_file = Some(f.file);
            }
            if y + row_h > bottom {
                break;
            }
            let r = Rect::from_min_size(pos2(left - 8.0, y), vec2(width + 16.0, row_h));
            if i == self.selected || hot(r) {
                painter.rect_filled(r, 5.0, if i == self.selected { t.row } else { t.row.gamma_multiply(0.5) });
            }
            let line = self.files[f.file].1.split('\n').nth(f.line).unwrap_or("");
            let job = snippet(line, f.start, f.end, width - 60.0, t.text, t.accent);
            let g = painter.layout_job(job);
            painter.with_clip_rect(r).galley(pos2(left + 16.0, r.center().y - g.size().y / 2.0), g, t.text);
            self.hits.push((r, Hit::Row(i)));
            y += row_h;
        }

        let hint = "Tab next field · ↑ ↓ choose · Enter show / replace · Ctrl+Enter replace all · Esc back";
        painter.with_clip_rect(area).text(pos2(area.left() + 18.0, area.bottom() - 23.0), Align2::LEFT_CENTER, hint, FontId::proportional(13.0), t.faint);
    }
}

/// Every text file of the book, in the tree's order (not the history,
/// the build folder or pictures).
fn collect(dir: &Path, is_root: bool, out: &mut Vec<PathBuf>) {
    for e in project::list_dir(dir, is_root) {
        if e.is_dir {
            collect(&e.path, false, out);
        } else {
            out.push(e.path);
        }
    }
}

/// "chapters › Polazak › Cvijet" for a file of the book.
fn file_label(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    let parts: Vec<String> = rel.iter().map(|p| p.to_string_lossy().trim_end_matches(".txt").to_string()).collect();
    parts.join(" › ")
}

/// The words around a place, the place itself standing out.
fn snippet(line: &str, start: usize, end: usize, width: f32, text: Color32, accent: Color32) -> eframe::egui::text::LayoutJob {
    use eframe::egui::text::{LayoutJob, TextFormat};
    let chars: Vec<char> = line.chars().collect();
    let from = start.saturating_sub(40);
    let to = (end + 80).min(chars.len());
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    let f = |color: Color32| TextFormat { font_id: FontId::proportional(15.0), color, ..Default::default() };
    let before: String = chars[from..start].iter().collect();
    job.append(&format!("{}{before}", if from > 0 { "…" } else { "" }), 0.0, f(text.gamma_multiply(0.8)));
    let mut hit = f(accent);
    hit.background = accent.gamma_multiply(0.18);
    job.append(&chars[start..end].iter().collect::<String>(), 0.0, hit);
    job.append(&chars[end..to].iter().collect::<String>(), 0.0, f(text.gamma_multiply(0.8)));
    job
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;
    use std::fs;

    const CASE: Options = Options { match_case: true, whole_word: false };
    const WORD: Options = Options { match_case: false, whole_word: true };

    #[test]
    fn finding_ignores_case_unless_asked() {
        let o = Options::default();
        assert_eq!(find_in_line("Vladis i vladis, VLADIS", "vladis", o), [(0, 6), (9, 15), (17, 23)]);
        assert_eq!(find_in_line("Vladis i vladis, VLADIS", "Vladis", CASE), [(0, 6)]);
        // Serbian and Russian letters, by characters (not bytes)
        assert_eq!(find_in_line("Šuma i ŠUMA, đak Đak", "šuma", o), [(0, 4), (7, 11)]);
        assert_eq!(find_in_line("Чаша и чаша", "ЧАША", o), [(0, 4), (7, 11)]);
        assert_eq!(find_in_line("đak Đak", "đak", CASE), [(0, 3)]);
        // nothing for an empty or too long query
        assert!(find_in_line("abc", "", o).is_empty());
        assert!(find_in_line("ab", "abc", o).is_empty());
        // places never overlap
        assert_eq!(find_in_line("aaaa", "aa", o), [(0, 2), (2, 4)]);
    }

    #[test]
    fn the_quick_search_finds_exactly_what_the_slow_one_does() {
        // many random lines of Serbian, Russian and odd letters, every option
        let letters: Vec<char> = "aAšŠđĐčČćĆžŽ ijIJ.,—_İıßẞЧчΣσς1 ".chars().collect();
        let mut seed: u32 = 7;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) as usize % n
        };
        for _ in 0..4000 {
            let line: String = (0..next(30)).map(|_| letters[next(letters.len())]).collect();
            let query: String = (0..1 + next(3)).map(|_| letters[next(letters.len())]).collect();
            for o in [Options::default(), CASE, WORD, Options { match_case: true, whole_word: true }] {
                assert_eq!(find_in_line(&line, &query, o), find_slow(&line, &query, o), "{line:?} {query:?} {o:?}");
            }
        }
    }

    #[test]
    fn whole_word_leaves_longer_words_alone() {
        assert_eq!(find_in_line("pas, pasti, opasan Pas", "pas", WORD), [(0, 3), (19, 22)]);
        assert_eq!(find_in_line("— Pas! (pas)", "pas", WORD), [(2, 5), (8, 11)]);
        assert_eq!(find_in_line("čovjek čovjeka", "čovjek", WORD), [(0, 6)]);
    }

    #[test]
    fn replacing_keeps_everything_else() {
        let text = "Vladis je ustao.\n\n*Vladis* spava, a vladisov konj ne.\n";
        let (new, n) = replace_in(text, "vladis", "Radagast", Options::default());
        assert_eq!(n, 3);
        assert_eq!(new, "Radagast je ustao.\n\n*Radagast* spava, a Radagastov konj ne.\n");
        let (new, n) = replace_in(text, "vladis", "Radagast", WORD);
        assert_eq!(n, 2, "not inside vladisov");
        assert!(new.contains("vladisov"));
        // an empty replacement removes the places; nothing found = same text
        assert_eq!(replace_in("a, b, a", "a, ", "", Options::default()), ("b, a".to_string(), 1));
        assert_eq!(replace_in(text, "Nikita", "X", Options::default()), (text.to_string(), 0));
        // the new text may contain the old one (no endless replacing)
        assert_eq!(replace_in("pas pas", "pas", "pas pas", Options::default()).0, "pas pas pas pas");
    }

    fn book_with_scenes(name: &str) -> Book {
        let root = temp_dir(name);
        let book = Book::open(&root).unwrap();
        let ch = project::create(&book, &root.join(project::CHAPTERS), None, "Polazak").unwrap();
        let a = project::create(&book, &ch, None, "Jutro").unwrap();
        let b = project::create(&book, &ch, None, "Noć").unwrap();
        fs::write(&a, "Vladis je ustao.\nVladis i Nikita.\n").unwrap();
        fs::write(&b, "Noću je Vladis spavao.\n").unwrap();
        fs::write(root.join("worldbuild/characters/Vladis.txt"), "# Vladis\n").unwrap();
        book
    }

    fn typed(p: &mut FindPage, text: &str) {
        for c in text.chars() {
            p.handle_key(KeyPress::ch(c));
        }
    }

    #[test]
    fn the_page_finds_in_this_file_or_the_whole_book() {
        let book = book_with_scenes("find-page");
        let jutro = book.root.join("chapters/Polazak/Jutro.txt");
        // the open file as it is in the editor (not yet saved)
        let mut p = FindPage::new(&book, Some((&jutro, "Vladis je ustao.\nVladis i Nikita. Vladis!\n".into())), false, "");
        typed(&mut p, "vladis");
        assert_eq!(p.scope, Scope::ThisFile);
        assert_eq!(p.found.len(), 3, "the unsaved text counts");
        p.scope = Scope::Book;
        p.search();
        assert_eq!((p.found.len(), p.file_count()), (5, 3), "two scenes and the character page");
        // Enter shows the chosen place
        p.handle_key(KeyPress::plain(Key::Down));
        let ev = p.handle_key(KeyPress::plain(Key::Enter));
        assert_eq!(ev, vec![FindEvent::Open { path: jutro.clone(), line: 1, start: 0, end: 6 }]);
        // Esc closes; no open file means the whole book
        assert_eq!(p.handle_key(KeyPress::plain(Key::Esc)), vec![FindEvent::Close]);
        let p = FindPage::new(&book, None, false, "x");
        assert_eq!(p.scope, Scope::Book);
    }

    #[test]
    fn replace_one_and_replace_all() {
        let book = book_with_scenes("find-replace");
        let mut p = FindPage::new(&book, None, false, "Vladis");
        p.options.whole_word = true;
        p.search();
        p.handle_key(KeyPress::plain(Key::Tab));
        typed(&mut p, "Vlado");
        // Enter in "Replace with": only the chosen place
        let ev = p.handle_key(KeyPress::plain(Key::Enter));
        let FindEvent::Write { changes } = &ev[0] else { panic!("{ev:?}") };
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].1, "Vlado je ustao.\nVladis i Nikita.\n");
        // Ctrl+Enter: every place, each file once, with its count
        let ev = p.handle_key(KeyPress::new(Key::Enter, true, false));
        let FindEvent::Write { changes } = &ev[0] else { panic!("{ev:?}") };
        let counts: Vec<usize> = changes.iter().map(|c| c.2).collect();
        assert_eq!(counts, [2, 1, 1]);
        assert!(changes.iter().all(|c| !c.1.contains("Vladis")));
        // the page itself never writes: the app does (with history and undo)
        assert!(fs::read_to_string(book.root.join("chapters/Polazak/Noć.txt")).unwrap().contains("Vladis"));
        // nothing to replace: nothing asked
        let mut q = FindPage::new(&book, None, false, "Zmaj");
        assert!(q.handle_key(KeyPress::new(Key::Enter, true, false)).is_empty());
    }
}
