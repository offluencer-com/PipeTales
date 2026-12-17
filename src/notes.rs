//! The notes of a scene (Ctrl+N or Space n): free text above and a to-do
//! list below, in a panel at the right of the text. They are kept in a
//! hidden file beside the scene (`Polazak.txt` → `.Polazak.notes.txt`):
//! plain text that follows the scene when it is renamed, moved or deleted,
//! and is never printed or counted as words.
//!
//! ```text
//! pinned: yes
//! Check the date of the letter.
//!
//! [ ] give Mira a reason to stay
//! [x] the snow starts here
//! ```
//!
//! A pinned panel opens by itself with its scene and stays while you write.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::text::CCursor;
use eframe::egui::{Align2, Color32, FontFamily, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::buffer::{byte_idx, char_len};
use crate::icons;
use crate::input::{InputResult, LineInput};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

const PIN_LINE: &str = "pinned: yes";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Todo {
    pub done: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notes {
    pub pinned: bool,
    pub text: String,
    pub todos: Vec<Todo>,
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        !self.pinned && self.text.trim().is_empty() && self.todos.is_empty()
    }
}

/// The hidden file that holds a scene's notes.
pub fn sidecar(scene: &Path) -> PathBuf {
    let stem = scene.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    scene.with_file_name(format!(".{stem}.notes.txt"))
}

/// A `[ ]` or `[x]` line.
fn todo_line(line: &str) -> Option<Todo> {
    let l = line.trim_start();
    let (done, rest) = match l.strip_prefix("[ ]") {
        Some(r) => (false, r),
        None => (true, l.strip_prefix("[x]").or_else(|| l.strip_prefix("[X]"))?),
    };
    Some(Todo { done, text: rest.trim().to_string() })
}

pub fn parse(text: &str) -> Notes {
    let mut n = Notes::default();
    let mut lines: Vec<&str> = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if i == 0 && line.trim() == PIN_LINE {
            n.pinned = true;
        } else if let Some(t) = todo_line(line) {
            n.todos.push(t);
        } else {
            lines.push(line);
        }
    }
    while lines.first().is_some_and(|l| l.trim().is_empty()) {
        lines.remove(0);
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    n.text = lines.join("\n");
    n
}

pub fn to_text(n: &Notes) -> String {
    let mut out = String::new();
    if n.pinned {
        out.push_str(PIN_LINE);
        out.push('\n');
    }
    let text = n.text.trim_end();
    if !text.trim().is_empty() {
        out.push_str(text);
        out.push('\n');
    }
    if !n.todos.is_empty() {
        if !text.trim().is_empty() {
            out.push('\n');
        }
        for t in &n.todos {
            out.push_str(if t.done { "[x] " } else { "[ ] " });
            out.push_str(t.text.trim());
            out.push('\n');
        }
    }
    out
}

pub fn load(scene: &Path) -> Notes {
    fs::read_to_string(sidecar(scene)).map(|t| parse(&t)).unwrap_or_default()
}

/// Writes the notes (empty notes remove the file).
pub fn save(scene: &Path, n: &Notes) -> io::Result<()> {
    let path = sidecar(scene);
    if n.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    crate::stats::write_atomic(&path, to_text(n).as_bytes())
}

/// Tasks done and all tasks of a scene (None when it has none).
pub fn tasks(scene: &Path) -> Option<(usize, usize)> {
    let n = load(scene);
    (!n.todos.is_empty()).then(|| (n.todos.iter().filter(|t| t.done).count(), n.todos.len()))
}

fn icon(painter: &Painter, at: Pos2, ch: char, size: f32, colour: Color32) {
    painter.text(at, Align2::CENTER_CENTER, ch.to_string(), FontId::new(size, FontFamily::Name(crate::tree::ICONS.into())), colour);
}

/// A text field of several lines that wrap (the free notes).
pub struct TextBox {
    pub text: String,
    /// In characters.
    cursor: usize,
    /// Where Up / Down aim, kept while moving through short lines.
    h_pos: Option<f32>,
    /// The last drawn text, and where it was drawn (for the mouse and for
    /// Up / Down through wrapped lines).
    galley: Option<(Arc<Galley>, Pos2)>,
    scroll: f32,
}

impl TextBox {
    pub fn new(text: &str) -> Self {
        TextBox { text: text.to_string(), cursor: char_len(text), h_pos: None, galley: None, scroll: 0.0 }
    }

    fn chars(&self) -> Vec<char> {
        self.text.chars().collect()
    }

    fn insert(&mut self, s: &str) {
        let at = byte_idx(&self.text, self.cursor);
        self.text.insert_str(at, s);
        self.cursor += char_len(s);
    }

    fn remove(&mut self, from: usize, to: usize) {
        let (a, b) = (byte_idx(&self.text, from), byte_idx(&self.text, to));
        self.text.replace_range(a..b, "");
        self.cursor = from;
    }

    fn line_start(&self) -> usize {
        let c = self.chars();
        let mut i = self.cursor;
        while i > 0 && c[i - 1] != '\n' {
            i -= 1;
        }
        i
    }

    fn line_end(&self) -> usize {
        let c = self.chars();
        let mut i = self.cursor;
        while i < c.len() && c[i] != '\n' {
            i += 1;
        }
        i
    }

    fn word_left(&self) -> usize {
        let c = self.chars();
        let mut i = self.cursor;
        while i > 0 && c[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !c[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn word_right(&self) -> usize {
        let c = self.chars();
        let mut i = self.cursor;
        while i < c.len() && !c[i].is_whitespace() {
            i += 1;
        }
        while i < c.len() && c[i].is_whitespace() {
            i += 1;
        }
        i
    }

    /// Up or down one line: a wrapped line on screen, else a line of the text.
    fn vertical(&mut self, down: bool) {
        if let Some((g, _)) = &self.galley
            && g.text() == self.text
        {
            let at = CCursor::new(self.cursor);
            let (c, h) = if down { g.cursor_down_one_row(&at, self.h_pos) } else { g.cursor_up_one_row(&at, self.h_pos) };
            self.cursor = c.index.0.min(char_len(&self.text));
            self.h_pos = h;
            return;
        }
        let col = self.cursor - self.line_start();
        let c = self.chars();
        if down {
            let end = self.line_end();
            if end >= c.len() {
                self.cursor = c.len();
                return;
            }
            let start = end + 1;
            let mut i = start;
            while i < c.len() && c[i] != '\n' && i - start < col {
                i += 1;
            }
            self.cursor = i;
        } else {
            let start = self.line_start();
            if start == 0 {
                self.cursor = 0;
                return;
            }
            let prev_end = start - 1;
            let mut prev_start = prev_end;
            while prev_start > 0 && c[prev_start - 1] != '\n' {
                prev_start -= 1;
            }
            self.cursor = (prev_start + col).min(prev_end);
        }
    }

    /// Is the cursor on the last line (Down leaves the field)?
    fn on_last_line(&self) -> bool {
        if let Some((g, _)) = &self.galley
            && g.text() == self.text
        {
            let (c, _) = g.cursor_down_one_row(&CCursor::new(self.cursor), None);
            return c.index.0 >= char_len(&self.text) && g.pos_from_cursor(CCursor::new(self.cursor)).top() >= g.pos_from_cursor(g.end()).top() - 1.0;
        }
        self.line_end() >= char_len(&self.text)
    }

    /// A key; true when the text changed.
    pub fn key(&mut self, k: KeyPress) -> bool {
        let n = char_len(&self.text);
        if !matches!(k.key, Key::Up | Key::Down) {
            self.h_pos = None;
        }
        if k.ctrl {
            match k.key {
                Key::Backspace | Key::Char('w') => {
                    let from = self.word_left();
                    let changed = from < self.cursor;
                    self.remove(from, self.cursor);
                    return changed;
                }
                Key::Char('u') => {
                    let from = self.line_start();
                    let changed = from < self.cursor;
                    self.remove(from, self.cursor);
                    return changed;
                }
                Key::Left => self.cursor = self.word_left(),
                Key::Right => self.cursor = self.word_right(),
                Key::Home => self.cursor = 0,
                Key::End => self.cursor = n,
                _ => {}
            }
            return false;
        }
        match k.key {
            Key::Char(c) => {
                self.insert(&c.to_string());
                return true;
            }
            Key::Enter => {
                self.insert("\n");
                return true;
            }
            Key::Backspace if self.cursor > 0 => {
                self.remove(self.cursor - 1, self.cursor);
                return true;
            }
            Key::Delete if self.cursor < n => {
                let c = self.cursor;
                self.remove(c, c + 1);
                return true;
            }
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(n),
            Key::Home => self.cursor = self.line_start(),
            Key::End => self.cursor = self.line_end(),
            Key::Up => self.vertical(false),
            Key::Down => self.vertical(true),
            Key::PageUp => self.cursor = 0,
            Key::PageDown => self.cursor = n,
            _ => {}
        }
        false
    }

    pub fn paste(&mut self, s: &str) {
        self.insert(&s.replace("\r\n", "\n"));
    }

    /// Puts the cursor under the mouse.
    fn click(&mut self, pos: Pos2) {
        if let Some((g, origin)) = &self.galley {
            let c = g.cursor_from_pos(pos - *origin);
            self.cursor = c.index.0.min(char_len(&self.text));
            self.h_pos = None;
        } else {
            self.cursor = char_len(&self.text);
        }
    }

    fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).max(0.0);
    }

    fn draw(&mut self, painter: &Painter, rect: Rect, size: f32, focused: bool, placeholder: &str) {
        let t = theme::t();
        let inner = rect.shrink2(vec2(12.0, 10.0));
        let galley = painter.layout(self.text.clone(), FontId::proportional(size), t.text, inner.width());
        let caret = galley.pos_from_cursor(CCursor::new(self.cursor));
        // the cursor stays in sight
        if focused {
            if caret.top() < self.scroll {
                self.scroll = caret.top();
            } else if caret.bottom() > self.scroll + inner.height() {
                self.scroll = caret.bottom() - inner.height();
            }
        }
        self.scroll = self.scroll.clamp(0.0, (galley.size().y - inner.height()).max(0.0));
        let origin = pos2(inner.left(), inner.top() - self.scroll);
        let clip = painter.with_clip_rect(inner.expand2(vec2(2.0, 0.0)));
        if self.text.is_empty() {
            let g = painter.layout(placeholder.to_string(), FontId::proportional(size), t.faint, inner.width());
            clip.galley(origin, g, t.faint);
        }
        clip.galley(origin, galley.clone(), t.text);
        if focused {
            let c = caret.translate(origin.to_vec2());
            clip.rect_filled(Rect::from_min_size(pos2(c.left(), c.top()), vec2(2.0, c.height())), 0.0, t.accent);
        }
        self.galley = Some((galley, origin));
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Text,
    Todo,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Pin,
    Close,
    Text,
    Check(usize),
    Item(usize),
    Delete(usize),
    Add,
}

/// What the app must do after a key or click in the panel.
#[derive(Debug, PartialEq)]
pub enum NotesEvent {
    /// Back to the text (Esc).
    ToText,
    Closed,
    Say(String),
}

/// A row of the to-do list as drawn.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    Item(usize),
    /// A new task being typed (it goes in at this place).
    New,
    Add,
}

const ROW_H: f32 = 30.0;
const PAD: f32 = 16.0;
const HEAD_H: f32 = 64.0;

/// The notes panel at the right of the text.
pub struct Panel {
    pub open: bool,
    pub focused: bool,
    scene: Option<PathBuf>,
    pinned: bool,
    text: TextBox,
    todos: Vec<Todo>,
    part: Part,
    /// The selected row of the list (`todos.len()` = "Add a task").
    sel: usize,
    /// A task being typed: its place, whether it is new, the field.
    edit: Option<(usize, bool, LineInput)>,
    dirty: bool,
    /// The last task deleted, and where it was (`u` brings it back).
    deleted: Option<(usize, Todo)>,
    list_top: usize,
    hits: Vec<(Rect, Hit)>,
    text_rect: Rect,
    list_rect: Rect,
    /// The title bar, where the card is taken to move it.
    head_rect: Rect,
    pub rect: Rect,
}

impl Default for Panel {
    fn default() -> Self {
        Panel {
            open: false,
            focused: false,
            scene: None,
            pinned: false,
            text: TextBox::new(""),
            todos: Vec::new(),
            part: Part::Text,
            sel: 0,
            edit: None,
            dirty: false,
            deleted: None,
            list_top: 0,
            hits: Vec::new(),
            text_rect: Rect::NOTHING,
            list_rect: Rect::NOTHING,
            head_rect: Rect::NOTHING,
            rect: Rect::NOTHING,
        }
    }
}

impl Panel {
    /// Shows the notes of this scene (the last scene's are written first).
    /// A pinned scene opens the panel by itself.
    pub fn show_scene(&mut self, scene: Option<&Path>) -> io::Result<()> {
        if self.scene.as_deref() == scene {
            return Ok(());
        }
        let written = self.flush();
        let n = scene.map(load).unwrap_or_default();
        self.scene = scene.map(Path::to_path_buf);
        self.pinned = n.pinned;
        self.text = TextBox::new(&n.text);
        self.todos = n.todos;
        self.sel = 0;
        self.list_top = 0;
        self.edit = None;
        self.deleted = None;
        self.dirty = false;
        if self.pinned {
            self.open = true;
        }
        if scene.is_none() {
            self.open = false;
            self.focused = false;
        }
        written
    }

    /// Writes the notes if they changed (a task being typed counts too).
    pub fn flush(&mut self) -> io::Result<()> {
        if let Some((i, new, input)) = &self.edit {
            let s = input.text.trim().to_string();
            if *new && !s.is_empty() {
                self.todos.insert((*i).min(self.todos.len()), Todo { done: false, text: s });
                self.dirty = true;
            } else if !*new && !s.is_empty() && self.todos.get(*i).is_some_and(|t| t.text != s) {
                self.todos[*i].text = s;
                self.dirty = true;
            }
            self.edit = None;
        }
        let Some(scene) = &self.scene else { return Ok(()) };
        if !self.dirty {
            return Ok(());
        }
        self.dirty = false;
        save(scene, &self.notes())
    }

    fn notes(&self) -> Notes {
        Notes { pinned: self.pinned, text: self.text.text.clone(), todos: self.todos.clone() }
    }

    pub fn pinned(&self) -> bool {
        self.pinned && self.open
    }

    /// Ctrl+N: opens and goes in; when already in, closes.
    pub fn toggle(&mut self) {
        if self.open && self.focused {
            self.open = false;
            self.focused = false;
        } else {
            self.open = true;
            self.focused = true;
        }
    }

    /// How tall the card wants to be: the notes as long as they are (within
    /// limits) and the tasks (up to eight show, more scroll).
    pub fn height(&self, _width: f32) -> f32 {
        if self.scene.is_none() {
            return HEAD_H + 70.0;
        }
        let text_h = self.text.galley.as_ref().map_or(44.0, |(g, _)| g.size().y) + 20.0;
        let rows = self.rows().len().min(8) as f32;
        HEAD_H + text_h.clamp(84.0, 240.0) + 16.0 + 30.0 + rows * ROW_H + 16.0
    }

    /// Is `pos` on the card's title (to move it)?
    pub fn grab(&self, pos: Pos2) -> bool {
        self.head_rect.contains(pos) && !self.hits.iter().any(|(r, h)| matches!(h, Hit::Pin | Hit::Close) && r.contains(pos))
    }

    /// Space starts a shortcut (only in the list: in the text it is a space).
    pub fn is_idle(&self) -> bool {
        self.part == Part::Todo && self.edit.is_none()
    }

    pub fn paste(&mut self, s: &str) {
        if let Some((_, _, input)) = self.edit.as_mut() {
            input.paste(s);
        } else if self.part == Part::Text {
            self.text.paste(s);
            self.dirty = true;
        }
    }

    fn rows(&self) -> Vec<Row> {
        let mut rows: Vec<Row> = (0..self.todos.len()).map(Row::Item).collect();
        match &self.edit {
            Some((i, true, _)) => rows.insert((*i).min(rows.len()), Row::New),
            _ => rows.push(Row::Add),
        }
        rows
    }

    fn start_new(&mut self, at: usize) {
        self.commit_edit();
        self.part = Part::Todo;
        self.edit = Some((at.min(self.todos.len()), true, LineInput::new("", "")));
    }

    fn start_edit(&mut self, i: usize) {
        self.commit_edit();
        if let Some(t) = self.todos.get(i) {
            self.part = Part::Todo;
            self.sel = i;
            self.edit = Some((i, false, LineInput::new("", &t.text)));
        }
    }

    /// A task being typed is kept as it is (a click elsewhere).
    fn commit_edit(&mut self) {
        if let Some((i, new, input)) = self.edit.take() {
            self.finish_edit(i, new, input.text.trim().to_string(), false);
        }
    }

    /// `more`: after a new task, the next one is ready to type.
    fn finish_edit(&mut self, i: usize, new: bool, s: String, more: bool) -> Vec<NotesEvent> {
        if new {
            if s.is_empty() {
                return vec![];
            }
            let i = i.min(self.todos.len());
            self.todos.insert(i, Todo { done: false, text: s });
            self.sel = i + 1;
            self.dirty = true;
            if more {
                self.edit = Some((i + 1, true, LineInput::new("", "")));
            }
        } else if s.is_empty() {
            return self.delete(i);
        } else if self.todos.get(i).is_some_and(|t| t.text != s) {
            self.todos[i].text = s;
            self.dirty = true;
        }
        vec![]
    }

    fn delete(&mut self, i: usize) -> Vec<NotesEvent> {
        if i >= self.todos.len() {
            return vec![];
        }
        let t = self.todos.remove(i);
        self.deleted = Some((i, t));
        self.sel = self.sel.min(self.todos.len());
        self.dirty = true;
        vec![NotesEvent::Say("task deleted · u brings it back".into())]
    }

    fn toggle_done(&mut self, i: usize) {
        if let Some(t) = self.todos.get_mut(i) {
            t.done = !t.done;
            self.dirty = true;
        }
    }

    pub fn handle_key(&mut self, k: KeyPress) -> Vec<NotesEvent> {
        if let Some((i, new, input)) = self.edit.as_mut() {
            let (i, new) = (*i, *new);
            return match input.handle(k) {
                InputResult::Pending => vec![],
                InputResult::Cancel => {
                    self.edit = None;
                    vec![]
                }
                InputResult::Done(s) => {
                    self.edit = None;
                    self.finish_edit(i, new, s.trim().to_string(), true)
                }
            };
        }
        if k.key == Key::Esc {
            self.focused = false;
            return vec![NotesEvent::ToText];
        }
        if k.key == Key::Tab {
            self.part = if self.part == Part::Text { Part::Todo } else { Part::Text };
            return vec![];
        }
        match self.part {
            Part::Text => {
                if k.key == Key::Down && !k.ctrl && self.text.on_last_line() {
                    self.part = Part::Todo;
                    self.sel = 0;
                    return vec![];
                }
                if self.text.key(k) {
                    self.dirty = true;
                }
                vec![]
            }
            Part::Todo => self.list_key(k),
        }
    }

    fn list_key(&mut self, k: KeyPress) -> Vec<NotesEvent> {
        let n = self.todos.len();
        if k.ctrl {
            return vec![];
        }
        match k.key {
            Key::Char('j') | Key::Down => self.sel = (self.sel + 1).min(n),
            Key::Char('k') | Key::Up => {
                if self.sel == 0 {
                    self.part = Part::Text;
                } else {
                    self.sel -= 1;
                }
            }
            Key::Char('g') | Key::Home => self.sel = 0,
            Key::Char('G') | Key::End => self.sel = n,
            Key::Char('x') | Key::Char(' ') if self.sel < n => self.toggle_done(self.sel),
            Key::Enter | Key::Char('e') | Key::Char('i') => {
                if self.sel >= n {
                    self.start_new(n);
                } else {
                    self.start_edit(self.sel);
                }
            }
            Key::Char('a') | Key::Char('o') | Key::Char('+') => self.start_new((self.sel + 1).min(n)),
            Key::Char('O') => self.start_new(self.sel.min(n)),
            Key::Char('d') | Key::Delete if self.sel < n => return self.delete(self.sel),
            Key::Char('u') => {
                if let Some((i, t)) = self.deleted.take() {
                    let i = i.min(self.todos.len());
                    self.todos.insert(i, t);
                    self.sel = i;
                    self.dirty = true;
                }
            }
            Key::Char('J') if self.sel + 1 < n => {
                self.todos.swap(self.sel, self.sel + 1);
                self.sel += 1;
                self.dirty = true;
            }
            Key::Char('K') if self.sel > 0 && self.sel < n => {
                self.todos.swap(self.sel, self.sel - 1);
                self.sel -= 1;
                self.dirty = true;
            }
            _ => {}
        }
        vec![]
    }

    /// A click in the panel (the app checks it is inside `rect`).
    pub fn click(&mut self, pos: Pos2) -> Vec<NotesEvent> {
        let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, h)| *h);
        self.focused = true;
        // a click on the task being typed stays in it
        if let Some((i, new, _)) = &self.edit {
            let same = match hit {
                Some(Hit::Item(j)) => !*new && *i == j,
                Some(Hit::Add) => *new,
                _ => false,
            };
            if same {
                return vec![];
            }
            self.commit_edit();
        }
        match hit {
            Some(Hit::Pin) => {
                self.pinned = !self.pinned;
                self.dirty = true;
                let msg = if self.pinned { "pinned: these notes open with the scene and stay while you write" } else { "unpinned" };
                return vec![NotesEvent::Say(msg.into())];
            }
            Some(Hit::Close) => {
                self.open = false;
                self.focused = false;
                return vec![NotesEvent::Closed];
            }
            Some(Hit::Text) => {
                self.part = Part::Text;
                self.text.click(pos);
            }
            Some(Hit::Check(i)) => {
                self.part = Part::Todo;
                self.sel = i;
                self.toggle_done(i);
            }
            Some(Hit::Item(i)) => self.start_edit(i),
            Some(Hit::Delete(i)) => {
                self.part = Part::Todo;
                return self.delete(i);
            }
            Some(Hit::Add) => {
                self.sel = self.todos.len();
                self.start_new(self.todos.len());
            }
            None => {}
        }
        vec![]
    }

    pub fn scroll_by(&mut self, pos: Pos2, dy: f32) {
        if self.text_rect.contains(pos) {
            self.text.scroll_by(dy);
        } else if self.list_rect.contains(pos) {
            let rows = self.rows().len();
            self.list_top = if dy > 0.0 { (self.list_top + 1).min(rows.saturating_sub(1)) } else { self.list_top.saturating_sub(1) };
        }
    }

    pub fn draw(&mut self, painter: &Painter, rect: Rect, scene_name: &str) {
        let t = theme::t();
        self.rect = rect;
        self.hits.clear();
        let hover = painter.ctx().input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        // a card that floats over the page
        painter.rect_filled(rect.translate(vec2(0.0, 6.0)).expand(4.0), 14.0, Color32::from_black_alpha(if t.dark { 80 } else { 26 }));
        painter.rect(rect, 10.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.8)), StrokeKind::Inside);
        self.head_rect = Rect::from_min_size(rect.min, vec2(rect.width(), 56.0));

        // the title, the scene and the two buttons
        let left = rect.left() + PAD;
        painter.text(pos2(left, rect.top() + 24.0), Align2::LEFT_CENTER, "Notes", FontId::proportional(20.0), t.accent);
        let close = Rect::from_center_size(pos2(rect.right() - PAD - 10.0, rect.top() + 24.0), vec2(28.0, 28.0));
        let pin = close.translate(vec2(-34.0, 0.0));
        let hot = |r: Rect| hover.is_some_and(|p| r.contains(p));
        if self.pinned {
            painter.rect_filled(pin, 6.0, t.row);
        } else if hot(pin) {
            painter.rect_filled(pin, 6.0, t.row.gamma_multiply(0.6));
        }
        if hot(close) {
            painter.rect_filled(close, 6.0, t.row.gamma_multiply(0.6));
        }
        icon(painter, pin.center(), icons::PIN, 15.0, if self.pinned { t.accent } else if hot(pin) { t.text } else { t.faint });
        icon(painter, close.center(), icons::X, 16.0, if hot(close) { t.text } else { t.faint });
        self.hits.push((pin, Hit::Pin));
        self.hits.push((close, Hit::Close));
        let name_w = pin.left() - left - 8.0;
        let name = painter.layout(scene_name.to_string(), FontId::proportional(13.5), t.faint, f32::INFINITY);
        painter.with_clip_rect(Rect::from_min_size(pos2(left, rect.top() + 36.0), vec2(name_w.max(0.0), 22.0))).galley(pos2(left, rect.top() + 39.0), name, t.faint);

        if self.scene.is_none() {
            painter.text(pos2(rect.center().x, rect.top() + HEAD_H + 40.0), Align2::CENTER_CENTER, "Open a scene to write its notes", FontId::proportional(15.0), t.faint);
            self.text_rect = Rect::NOTHING;
            self.list_rect = Rect::NOTHING;
            return;
        }

        // the list takes what its tasks need (up to a bit over half)
        let rows = self.rows();
        let body = Rect::from_min_max(pos2(left, rect.top() + HEAD_H), pos2(rect.right() - PAD, rect.bottom() - 14.0));
        let list_h = (30.0 + rows.len() as f32 * ROW_H).min(body.height() - 100.0).max(30.0 + ROW_H);
        let split = body.bottom() - list_h;

        // free notes
        let text_rect = Rect::from_min_max(body.min, pos2(body.right(), split - 16.0));
        let in_text = self.focused && self.part == Part::Text && self.edit.is_none();
        painter.rect_filled(text_rect, 6.0, t.bg);
        painter.rect_stroke(text_rect, 6.0, Stroke::new(1.0, if in_text { t.accent.gamma_multiply(0.7) } else { t.row }), StrokeKind::Inside);
        self.text.draw(painter, text_rect, 15.5, in_text, "Anything about this scene: ideas, questions, what to check…");
        self.text_rect = text_rect;
        self.hits.push((text_rect, Hit::Text));

        // the to-do list
        let done = self.todos.iter().filter(|t| t.done).count();
        painter.text(pos2(left, split + 12.0), Align2::LEFT_CENTER, "To do", FontId::proportional(16.0), t.text);
        if !self.todos.is_empty() {
            let c = if done == self.todos.len() { t.green } else { t.faint };
            painter.text(pos2(body.right(), split + 12.0), Align2::RIGHT_CENTER, format!("{done}/{}", self.todos.len()), FontId::proportional(14.0), c);
        }
        let list = Rect::from_min_max(pos2(body.left(), split + 28.0), body.max);
        self.list_rect = list;
        let fits = ((list.height() / ROW_H).floor() as usize).max(1);
        let sel_row = match &self.edit {
            Some((i, true, _)) => rows.iter().position(|r| *r == Row::New).unwrap_or(*i),
            Some((i, false, _)) => *i,
            None => self.sel.min(rows.len().saturating_sub(1)),
        };
        if self.focused && self.part == Part::Todo {
            if sel_row < self.list_top {
                self.list_top = sel_row;
            } else if sel_row >= self.list_top + fits {
                self.list_top = sel_row + 1 - fits;
            }
        }
        self.list_top = self.list_top.min(rows.len().saturating_sub(fits));
        let clip = painter.with_clip_rect(list.expand2(vec2(8.0, 0.0)));
        let in_list = self.focused && self.part == Part::Todo;
        for (k, row) in rows.iter().enumerate().skip(self.list_top).take(fits + 1) {
            let y = list.top() + (k - self.list_top) as f32 * ROW_H;
            let r = Rect::from_min_size(pos2(list.left() - 6.0, y), vec2(list.width() + 12.0, ROW_H));
            if r.top() >= list.bottom() {
                break;
            }
            let row_hot = hot(r);
            if in_list && k == sel_row && self.edit.is_none() {
                clip.rect_filled(r.shrink2(vec2(0.0, 1.0)), 5.0, t.row);
            } else if row_hot {
                clip.rect_filled(r.shrink2(vec2(0.0, 1.0)), 5.0, t.row.gamma_multiply(0.5));
            }
            let box_r = Rect::from_center_size(pos2(list.left() + 8.0, r.center().y), vec2(15.0, 15.0));
            let text_r = Rect::from_min_max(pos2(box_r.right() + 10.0, r.top()), pos2(r.right() - 30.0, r.bottom()));
            match *row {
                Row::Item(i) => {
                    let todo = &self.todos[i];
                    if todo.done {
                        clip.rect_filled(box_r, 3.5, t.accent);
                        icon(&clip, box_r.center(), icons::CHECK, 12.0, t.bg);
                    } else {
                        clip.rect_stroke(box_r, 3.5, Stroke::new(1.3, if row_hot { t.text } else { t.faint }), StrokeKind::Inside);
                    }
                    self.hits.push((box_r.expand(6.0), Hit::Check(i)));
                    if let Some((j, false, input)) = &self.edit
                        && *j == i
                    {
                        clip.rect_filled(text_r.shrink2(vec2(-4.0, 3.0)), 4.0, t.bg);
                        input.draw_in(&clip, text_r, 15.0);
                    } else {
                        let colour = if todo.done { t.faint } else { t.text };
                        let g = clip.layout_no_wrap(todo.text.clone(), FontId::proportional(15.0), colour);
                        let w = g.size().x.min(text_r.width());
                        let at = pos2(text_r.left(), r.center().y - g.size().y / 2.0);
                        clip.with_clip_rect(text_r).galley(at, g, colour);
                        if todo.done {
                            clip.line_segment([pos2(text_r.left(), r.center().y + 1.0), pos2(text_r.left() + w, r.center().y + 1.0)], Stroke::new(1.0, t.faint));
                        }
                    }
                    self.hits.push((text_r, Hit::Item(i)));
                    if row_hot {
                        let del = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(22.0, 22.0));
                        icon(&clip, del.center(), icons::X, 14.0, if hot(del) { t.text } else { t.faint });
                        self.hits.push((del, Hit::Delete(i)));
                    }
                }
                Row::New => {
                    clip.rect_stroke(box_r, 3.5, Stroke::new(1.3, t.faint), StrokeKind::Inside);
                    clip.rect_filled(text_r.shrink2(vec2(-4.0, 3.0)), 4.0, t.bg);
                    if let Some((_, true, input)) = &self.edit {
                        input.draw_in(&clip, text_r, 15.0);
                    }
                    self.hits.push((r, Hit::Add));
                }
                Row::Add => {
                    let c = if row_hot || (in_list && k == sel_row) { t.accent } else { t.faint };
                    icon(&clip, box_r.center(), icons::PLUS, 15.0, c);
                    clip.text(pos2(text_r.left(), r.center().y), Align2::LEFT_CENTER, "Add a task", FontId::proportional(15.0), c);
                    self.hits.push((r, Hit::Add));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_read_and_write() {
        let text = "pinned: yes\nCheck the date.\n\nAnd the snow.\n\n[ ] give Mira a reason\n[x] the snow starts here\n";
        let n = parse(text);
        assert!(n.pinned);
        assert_eq!(n.text, "Check the date.\n\nAnd the snow.");
        assert_eq!(n.todos, vec![Todo { done: false, text: "give Mira a reason".into() }, Todo { done: true, text: "the snow starts here".into() }]);
        assert_eq!(to_text(&n), text);
        assert_eq!(parse(&to_text(&n)), n);
        // only tasks, only text, nothing
        assert_eq!(to_text(&parse("[X] done")), "[x] done\n");
        assert_eq!(to_text(&parse("\n\nhello\n\n")), "hello\n");
        assert!(parse("").is_empty());
        assert_eq!(sidecar(Path::new("/b/chapters/A/Jutro.txt")), Path::new("/b/chapters/A/.Jutro.notes.txt"));
    }

    fn keys(b: &mut TextBox, ks: &[KeyPress]) {
        for k in ks {
            b.key(*k);
        }
    }

    #[test]
    fn typing_in_the_notes() {
        let p = KeyPress::plain;
        let mut b = TextBox::new("");
        for c in "Ab".chars() {
            b.key(KeyPress::ch(c));
        }
        keys(&mut b, &[p(Key::Enter), KeyPress::ch('č'), p(Key::Up), p(Key::End), KeyPress::ch('!')]);
        assert_eq!(b.text, "Ab!\nč");
        keys(&mut b, &[p(Key::Down), p(Key::Backspace), p(Key::Backspace)]);
        assert_eq!(b.text, "Ab!");
        keys(&mut b, &[KeyPress::ch(' '), KeyPress::ch('x'), KeyPress::ch('y'), KeyPress::new(Key::Backspace, true, false)]);
        assert_eq!(b.text, "Ab! ");
        keys(&mut b, &[p(Key::Home), p(Key::Delete)]);
        assert_eq!(b.text, "b! ");
    }

    #[test]
    fn the_panel_keeps_tasks() {
        let dir = std::env::temp_dir().join(format!("pt-notes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let scene = dir.join("Jutro.txt");
        std::fs::write(&scene, "text").unwrap();
        let mut p = Panel::default();
        p.show_scene(Some(&scene)).unwrap();
        assert!(!p.open, "unpinned notes do not open by themselves");
        p.toggle();
        assert!(p.open && p.focused);
        for c in "check the date".chars() {
            p.handle_key(KeyPress::ch(c));
        }
        // to the list, two new tasks typed one after the other
        p.handle_key(KeyPress::plain(Key::Tab));
        p.handle_key(KeyPress::plain(Key::Enter));
        for c in "one".chars() {
            p.handle_key(KeyPress::ch(c));
        }
        p.handle_key(KeyPress::plain(Key::Enter));
        for c in "two".chars() {
            p.handle_key(KeyPress::ch(c));
        }
        p.handle_key(KeyPress::plain(Key::Enter));
        p.handle_key(KeyPress::plain(Key::Enter)); // an empty one ends the typing
        assert_eq!(p.todos.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        assert!(p.is_idle(), "Space works as a shortcut in the list");
        p.handle_key(KeyPress::ch('g'));
        p.handle_key(KeyPress::ch('x'));
        p.handle_key(KeyPress::ch('j'));
        p.handle_key(KeyPress::ch('K')); // "two" goes up
        assert_eq!(p.todos[0].text, "two");
        p.handle_key(KeyPress::ch('j'));
        assert_eq!(p.handle_key(KeyPress::ch('d')), vec![NotesEvent::Say("task deleted · u brings it back".into())]);
        assert_eq!(p.todos.len(), 1);
        p.handle_key(KeyPress::ch('u'));
        assert_eq!(p.todos[1], Todo { done: true, text: "one".into() });
        // pinned, written when going to another scene
        p.pinned = true;
        p.dirty = true;
        p.show_scene(None).unwrap();
        let n = load(&scene);
        assert_eq!(to_text(&n), "pinned: yes\ncheck the date\n\n[ ] two\n[x] one\n");
        assert_eq!(tasks(&scene), Some((1, 2)));
        // a pinned scene opens the panel by itself
        let mut p = Panel::default();
        p.show_scene(Some(&scene)).unwrap();
        assert!(p.open && !p.focused);
        assert_eq!(p.handle_key(KeyPress::plain(Key::Esc)), vec![NotesEvent::ToText]);
        // empty notes leave no file
        p.text = TextBox::new("");
        p.todos.clear();
        p.pinned = false;
        p.dirty = true;
        p.flush().unwrap();
        assert!(!sidecar(&scene).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
