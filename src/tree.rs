//! The side tree with chapters, ideas and worldbuild, using the same keys
//! as nvim-tree in your Neovim setup:
//!
//! | key            | action                                         |
//! |----------------|------------------------------------------------|
//! | j / k          | down / up                                      |
//! | Enter, o, l    | open file / open or close folder               |
//! | h              | close folder / go to parent                    |
//! | a              | add (name ending with / makes a folder)        |
//! | d              | delete (goes to .vwriter/trash)                |
//! | r              | rename                                         |
//! | x / c / p      | cut / copy / paste                             |
//! | y              | copy the name                                  |
//! | J / K          | move down / up (this is the order in the PDF)  |
//! | gg / G         | first / last                                   |
//! | R              | refresh                                        |
//! | q, Space e     | close the tree                                 |
//! | S / U          | settings / update (the buttons under the tree) |
//! | Esc            | back to the text, tree stays open              |

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{Align2, Color32, FontId, Painter, Rect, Shape, Stroke, pos2, vec2};

use crate::input::{InputResult, LineInput};
use crate::project::{self, Book, CHAPTERS, Entry};
use crate::view::theme;
use crate::vim::{Action, Key, KeyPress};

pub enum TreeEvent {
    Open(PathBuf),
    FocusEditor,
    /// A file or folder got a new path (rename, cut + paste).
    Moved { from: PathBuf, to: PathBuf },
    Deleted(PathBuf),
    /// Files were added, removed or reordered (word counts may change).
    Changed,
    Message(String),
    Action(Action),
}

enum PromptKind {
    Add { dir: PathBuf, after: Option<String> },
    Rename(PathBuf),
    Delete(PathBuf),
}

struct Item {
    entry: Entry,
    depth: usize,
}

pub struct Tree {
    pub open: bool,
    pub focused: bool,
    expanded: HashSet<PathBuf>,
    items: Vec<Item>,
    selected: usize,
    scroll: usize,
    prompt: Option<(PromptKind, LineInput)>,
    clip: Option<(PathBuf, bool)>,
    pending: String,
    /// Row rectangles from the last frame, for mouse clicks.
    rows: Vec<(Rect, usize)>,
}

const ROW_H: f32 = 25.0;
const FONT: f32 = 15.5;

impl Tree {
    pub fn new(book: &Book) -> Self {
        let mut t = Tree {
            open: false,
            focused: false,
            expanded: HashSet::new(),
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            prompt: None,
            clip: None,
            pending: String::new(),
            rows: Vec::new(),
        };
        for dir in [project::CHAPTERS, project::IDEAS, project::WORLDBUILD] {
            t.expanded.insert(book.root.join(dir));
        }
        t.refresh(book);
        t
    }

    /// Re-reads the folders from disk, keeping the selection on the same path.
    pub fn refresh(&mut self, book: &Book) {
        let keep = self.selected_path();
        self.items.clear();
        self.walk(&book.root, 0, true);
        if let Some(p) = keep {
            self.select_path(&p);
        }
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
    }

    fn walk(&mut self, dir: &Path, depth: usize, is_root: bool) {
        for entry in project::list_dir(dir, is_root) {
            let expanded = entry.is_dir && self.expanded.contains(&entry.path);
            let path = entry.path.clone();
            self.items.push(Item { entry, depth });
            if expanded {
                self.walk(&path, depth + 1, false);
            }
        }
    }

    pub fn selected_path(&self) -> Option<PathBuf> {
        self.items.get(self.selected).map(|i| i.entry.path.clone())
    }

    fn select_path(&mut self, path: &Path) -> bool {
        match self.items.iter().position(|i| i.entry.path == path) {
            Some(i) => {
                self.selected = i;
                true
            }
            None => false,
        }
    }

    /// Opens the folders above `path` and selects it (used when the tree opens).
    pub fn reveal(&mut self, book: &Book, path: &Path) {
        let mut p = path.parent();
        while let Some(dir) = p {
            if dir == book.root || !dir.starts_with(&book.root) {
                break;
            }
            self.expanded.insert(dir.to_path_buf());
            p = dir.parent();
        }
        self.refresh(book);
        self.select_path(path);
    }

    /// True while a name or a y/n question is being typed.
    pub fn prompting(&self) -> bool {
        self.prompt.is_some()
    }

    /// True while waiting to see if `Space l` becomes `Space l v`.
    pub fn waiting_after_leader_l(&self) -> bool {
        self.pending == " l"
    }

    pub fn leader_timeout(&mut self) -> Option<TreeEvent> {
        if self.waiting_after_leader_l() {
            self.pending.clear();
            return Some(TreeEvent::Action(Action::Compile));
        }
        None
    }

    pub fn paste_text(&mut self, s: &str) {
        if let Some((_, input)) = self.prompt.as_mut() {
            input.paste(s);
        }
    }

    /// A paths changed on disk elsewhere (for example the open file was moved).
    fn rename_expanded(&mut self, from: &Path, to: &Path) {
        let moved: Vec<PathBuf> = self.expanded.iter().filter(|p| p.starts_with(from)).cloned().collect();
        for p in moved {
            self.expanded.remove(&p);
            if let Ok(rest) = p.strip_prefix(from) {
                self.expanded.insert(to.join(rest));
            }
        }
    }

    // ------------------------------------------------------------------
    // Keys
    // ------------------------------------------------------------------

    pub fn handle_key(&mut self, book: &Book, k: KeyPress) -> Vec<TreeEvent> {
        let mut ev = Vec::new();
        if self.prompt.is_some() {
            self.prompt_key(book, k, &mut ev);
            return ev;
        }
        if k.ctrl {
            self.pending.clear();
            return ev;
        }
        let c = match k.key {
            Key::Char(c) => c,
            Key::Down => 'j',
            Key::Up => 'k',
            Key::Enter => 'o',
            Key::Right => 'l',
            Key::Left => 'h',
            Key::Home => {
                self.selected = 0;
                return ev;
            }
            Key::End => 'G',
            Key::Esc => {
                self.pending.clear();
                ev.push(TreeEvent::FocusEditor);
                return ev;
            }
            Key::Delete => 'd',
            _ => return ev,
        };

        // Space (leader) commands and gg
        if !self.pending.is_empty() {
            let seq = format!("{}{c}", self.pending);
            self.pending.clear();
            match seq.as_str() {
                " e" => ev.push(TreeEvent::Action(Action::ToggleTree)),
                " l" => self.pending = seq,
                " ll" => ev.push(TreeEvent::Action(Action::Compile)),
                " lv" => ev.push(TreeEvent::Action(Action::ViewPdf)),
                " g" => ev.push(TreeEvent::Action(Action::EditGoal)),
                " o" => ev.push(TreeEvent::Action(Action::OpenBook)),
                " q" => ev.push(TreeEvent::Action(Action::Quit)),
                "gg" => self.selected = 0,
                _ if seq.starts_with(" l") => ev.push(TreeEvent::Action(Action::Compile)),
                _ => {}
            }
            return ev;
        }

        let sel = self.items.get(self.selected).map(|i| i.entry.clone());
        match c {
            ' ' | 'g' => self.pending = c.to_string(),
            'j' => self.selected = (self.selected + 1).min(self.items.len().saturating_sub(1)),
            'k' => self.selected = self.selected.saturating_sub(1),
            'G' => self.selected = self.items.len().saturating_sub(1),
            'q' => ev.push(TreeEvent::Action(Action::ToggleTree)),
            'R' => {
                self.refresh(book);
                ev.push(TreeEvent::Changed);
            }
            'o' | 'l' => {
                if let Some(e) = sel {
                    if e.is_dir {
                        if c == 'l' || !self.expanded.remove(&e.path) {
                            self.expanded.insert(e.path);
                        }
                        self.refresh(book);
                    } else {
                        ev.push(TreeEvent::Open(e.path));
                    }
                }
            }
            'h' => {
                if let Some(e) = sel {
                    if e.is_dir && self.expanded.remove(&e.path) {
                        self.refresh(book);
                    } else if let Some(parent) = e.path.parent() {
                        self.select_path(parent);
                    }
                }
            }
            'a' => {
                let (dir, after) = match &sel {
                    Some(e) if e.is_dir => (e.path.clone(), None),
                    Some(e) => (e.path.parent().unwrap_or(&book.root).to_path_buf(), Some(e.file_name.clone())),
                    None => (book.root.join(CHAPTERS), None),
                };
                let label = if dir == book.root.join(CHAPTERS) {
                    "new chapter:"
                } else if book.is_chapter(&dir) {
                    "new scene:"
                } else {
                    "new (name/ = folder):"
                };
                self.prompt = Some((PromptKind::Add { dir, after }, LineInput::new(label, "")));
            }
            'r' => {
                if let Some(e) = sel {
                    if book.is_protected(&e.path) {
                        ev.push(TreeEvent::Message("this cannot be renamed".into()));
                    } else {
                        let name = e.display_name();
                        self.prompt = Some((PromptKind::Rename(e.path), LineInput::new("new name:", &name)));
                    }
                }
            }
            'd' => {
                if let Some(e) = sel {
                    if book.is_protected(&e.path) {
                        ev.push(TreeEvent::Message("this cannot be deleted".into()));
                    } else {
                        let label = format!("delete '{}'? y/n", e.display_name());
                        self.prompt = Some((PromptKind::Delete(e.path), LineInput::new(&label, "")));
                    }
                }
            }
            'x' | 'c' => {
                if let Some(e) = sel {
                    let what = if c == 'x' { "cut" } else { "copied" };
                    ev.push(TreeEvent::Message(format!("{what}: {}  (p = paste)", e.display_name())));
                    self.clip = Some((e.path, c == 'c'));
                }
            }
            'p' => {
                let Some((from, copy)) = self.clip.clone() else {
                    ev.push(TreeEvent::Message("nothing cut (x) or copied (c) yet".into()));
                    return ev;
                };
                let dir = match &sel {
                    Some(e) if e.is_dir => e.path.clone(),
                    Some(e) => e.path.parent().unwrap_or(&book.root).to_path_buf(),
                    None => return ev,
                };
                match project::paste(book, &from, &dir, copy) {
                    Ok(to) => {
                        if !copy {
                            self.clip = None;
                            self.rename_expanded(&from, &to);
                            ev.push(TreeEvent::Moved { from, to: to.clone() });
                        }
                        self.expanded.insert(dir);
                        self.refresh(book);
                        self.select_path(&to);
                        ev.push(TreeEvent::Changed);
                    }
                    Err(e) => ev.push(TreeEvent::Message(e)),
                }
            }
            'y' => {
                if let Some(e) = sel {
                    ev.push(TreeEvent::Action(Action::Yank(e.display_name())));
                    ev.push(TreeEvent::Message(format!("name copied: {}", e.display_name())));
                }
            }
            'J' | 'K' => {
                if let Some(e) = sel {
                    match project::move_in_order(book, &e.path, if c == 'J' { 1 } else { -1 }) {
                        Ok(()) => {
                            self.refresh(book);
                            self.select_path(&e.path);
                            ev.push(TreeEvent::Changed);
                        }
                        Err(m) => ev.push(TreeEvent::Message(m)),
                    }
                }
            }
            _ => {}
        }
        ev
    }

    fn prompt_key(&mut self, book: &Book, k: KeyPress, ev: &mut Vec<TreeEvent>) {
        let Some((kind, input)) = self.prompt.as_mut() else { return };
        if let PromptKind::Delete(path) = kind {
            let path = path.clone();
            self.prompt = None;
            if k.key == Key::Char('y') || k.key == Key::Char('Y') {
                match project::delete(book, &path) {
                    Ok(_) => {
                        self.refresh(book);
                        ev.push(TreeEvent::Deleted(path));
                        ev.push(TreeEvent::Changed);
                        ev.push(TreeEvent::Message("deleted (moved to .vwriter/trash)".into()));
                    }
                    Err(e) => ev.push(TreeEvent::Message(e)),
                }
            }
            return;
        }
        let name = match input.handle(k) {
            InputResult::Pending => return,
            InputResult::Cancel => {
                self.prompt = None;
                return;
            }
            InputResult::Done(name) => name,
        };
        let Some((kind, _)) = self.prompt.take() else { return };
        match kind {
            PromptKind::Add { dir, after } => match project::create(book, &dir, after.as_deref(), &name) {
                Ok(path) => {
                    self.expanded.insert(dir);
                    self.refresh(book);
                    self.select_path(&path);
                    ev.push(TreeEvent::Changed);
                }
                Err(e) => ev.push(TreeEvent::Message(e)),
            },
            PromptKind::Rename(from) => match project::rename(book, &from, &name) {
                Ok(to) => {
                    self.rename_expanded(&from, &to);
                    self.refresh(book);
                    self.select_path(&to);
                    ev.push(TreeEvent::Moved { from, to });
                    ev.push(TreeEvent::Changed);
                }
                Err(e) => ev.push(TreeEvent::Message(e)),
            },
            PromptKind::Delete(_) => {}
        }
    }

    /// A mouse click on a row: select it, and open the file / toggle the folder.
    pub fn click(&mut self, book: &Book, pos: eframe::egui::Pos2) -> Vec<TreeEvent> {
        let Some(&(_, i)) = self.rows.iter().find(|(r, _)| r.contains(pos)) else { return Vec::new() };
        self.selected = i;
        self.pending.clear();
        self.prompt = None;
        self.handle_key(book, KeyPress::ch('o'))
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    pub fn draw(&mut self, painter: &Painter, rect: Rect, title: &str, open_file: Option<&Path>) {
        painter.rect_filled(rect, 0.0, theme::t().panel);
        let font = FontId::proportional(FONT);
        painter.text(
            pos2(rect.left() + 16.0, rect.top() + 22.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(13.0),
            theme::t().faint,
        );
        let top = rect.top() + 44.0;
        let prompt_h = if self.prompt.is_some() { 40.0 } else { 0.0 };
        let visible = (((rect.bottom() - prompt_h - top) / ROW_H).floor() as usize).max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
        self.scroll = self.scroll.min(self.items.len().saturating_sub(visible));

        self.rows.clear();
        let clip_path = self.clip.as_ref().map(|c| c.0.clone());
        for (row, idx) in (self.scroll..self.items.len()).take(visible).enumerate() {
            let item = &self.items[idx];
            let y = top + row as f32 * ROW_H;
            let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW_H));
            self.rows.push((row_rect, idx));
            if idx == self.selected {
                let color = if self.focused { theme::t().row } else { theme::t().row.gamma_multiply(0.5) };
                painter.rect_filled(row_rect.shrink2(vec2(6.0, 1.0)), 4.0, color);
            }
            let x = rect.left() + 18.0 + item.depth as f32 * 16.0;
            let cy = y + ROW_H / 2.0;
            let is_open_file = open_file == Some(item.entry.path.as_path());
            if item.entry.is_dir {
                let open = self.expanded.contains(&item.entry.path);
                let s = 4.0;
                let pts = if open {
                    vec![pos2(x - s, cy - s * 0.6), pos2(x + s, cy - s * 0.6), pos2(x, cy + s * 0.7)]
                } else {
                    vec![pos2(x - s * 0.6, cy - s), pos2(x + s * 0.7, cy), pos2(x - s * 0.6, cy + s)]
                };
                painter.add(Shape::convex_polygon(pts, theme::t().faint, Stroke::NONE));
            } else if is_open_file {
                painter.circle_filled(pos2(x, cy), 2.5, theme::t().accent);
            }
            let color: Color32 = if clip_path.as_deref() == Some(item.entry.path.as_path()) {
                theme::t().faint.gamma_multiply(0.6)
            } else if is_open_file {
                theme::t().accent
            } else if item.depth == 0 {
                theme::t().text
            } else {
                theme::t().text.gamma_multiply(0.85)
            };
            let name = item.entry.display_name();
            let max_w = rect.right() - x - 22.0;
            let galley = painter.layout(name, font.clone(), color, f32::INFINITY);
            let clipped = painter.with_clip_rect(Rect::from_min_max(pos2(x, y), pos2(x + 12.0 + max_w, y + ROW_H)));
            clipped.galley(pos2(x + 12.0, cy - galley.size().y / 2.0), galley, color);
        }

        if let Some((_, input)) = &self.prompt {
            let y = rect.bottom() - prompt_h / 2.0;
            painter.line_segment(
                [pos2(rect.left() + 10.0, rect.bottom() - prompt_h), pos2(rect.right() - 10.0, rect.bottom() - prompt_h)],
                Stroke::new(1.0, theme::t().row),
            );
            input.draw(&painter.with_clip_rect(rect), pos2(rect.left() + 16.0, y), 14.5);
        }
    }
}
