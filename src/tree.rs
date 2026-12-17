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
//!
//! With the mouse: drag a scene or chapter to move it (a line shows where it
//! lands; on a chapter's name it goes into that chapter; Esc cancels), and
//! right-click for a menu (see `app.rs`, `TreeCmd`). Renaming, adding and the
//! delete question happen right on the row, not at the bottom.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use eframe::egui::{Align2, Color32, FontFamily, FontId, Painter, Rect, Shape, Stroke, pos2, vec2};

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
    /// The map folder was opened: show the map page.
    OpenMap,
    /// A folder was made: offer it an icon.
    FolderMade(PathBuf),
}

/// What the right-click menu and the palette can do to the selected row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TreeCmd {
    NewScene,
    NewChapter,
    Rename,
    MoveUp,
    MoveDown,
    Delete,
}

/// A row being dragged with the mouse.
struct Drag {
    item: usize,
    start: eframe::egui::Pos2,
    /// moved far enough to be a drag (not a click)
    active: bool,
    at: eframe::egui::Pos2,
}

/// Where a dragged row would land.
#[derive(Clone, Debug, PartialEq)]
enum Drop {
    /// into this folder, before the item at this place of its order
    At { dir: PathBuf, index: usize, line_y: f32, depth: usize },
    /// onto a folder's name: into it, last
    Into { dir: PathBuf, row: Rect },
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
    /// The book's title from the last frame (a click opens the book menu).
    pub title_rect: Rect,
    /// The Plot and Map buttons under the title (last frame), and which of
    /// the two pages is open (set by the app: 1 plot, 2 map).
    pub page_rects: [Rect; 2],
    pub open_page: u8,
    drag: Option<Drag>,
    /// The two buttons of the delete question, from the last frame.
    confirm_rects: (Rect, Rect),
    /// The colours of each scene's plot lines (small dots after its name).
    pub colours: std::collections::HashMap<PathBuf, Vec<Color32>>,
    /// Folders given an icon of their own (read when the tree is refreshed).
    custom: std::collections::HashMap<PathBuf, char>,
}

/// Name of the small icon font (Lucide icons, ISC licence).
pub const ICONS: &str = "icons";

/// Icon of a main folder or file of the book (Lucide code points).
fn icon_for(e: &Entry) -> Option<char> {
    let name = e.file_name.to_lowercase();
    Some(match name.as_str() {
        project::CHAPTERS => '\u{e05f}',             // book-open
        project::DEDICATION_FILE => '\u{e0be}',      // feather
        project::BOOK_FILE => '\u{e0f9}',            // info
        project::IDEAS => '\u{e1c2}',                // lightbulb
        project::WORLDBUILD => '\u{e0e8}',           // globe
        "characters" | "likovi" => '\u{e19f}',       // user
        "locations" | "lokacije" => '\u{e111}',      // map-pin
        "houses" | "kuce" | "kuće" | "factions" => '\u{e158}', // shield
        "lore" => '\u{e2ed}',                        // scroll
        project::MAP => '\u{e110}',                  // map
        _ if e.is_dir => '\u{e0d7}',                 // folder
        _ => return None,
    })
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
            title_rect: Rect::NOTHING,
            page_rects: [Rect::NOTHING; 2],
            open_page: 0,
            drag: None,
            confirm_rects: (Rect::NOTHING, Rect::NOTHING),
            colours: Default::default(),
            custom: Default::default(),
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
        self.custom = self.items.iter().filter(|i| i.entry.is_dir).filter_map(|i| Some((i.entry.path.clone(), crate::icon_picker::read(&i.entry.path)?))).collect();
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

    /// True when Space would start a shortcut (no name typed, nothing half typed).
    pub fn is_idle(&self) -> bool {
        self.prompt.is_none() && self.pending.is_empty()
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
    // Mouse and menu
    // ------------------------------------------------------------------

    /// The row under the pointer, made the selected one (right-click).
    pub fn select_at(&mut self, pos: eframe::egui::Pos2) -> Option<PathBuf> {
        let &(_, i) = self.rows.iter().find(|(r, _)| r.contains(pos))?;
        self.selected = i;
        self.pending.clear();
        self.prompt = None;
        self.selected_path()
    }

    /// Is the selected row a scene, a chapter, or something else?
    pub fn selected_kind(&self, book: &Book) -> Option<(bool, bool)> {
        let e = &self.items.get(self.selected)?.entry;
        let chapter = book.is_chapter(&e.path);
        let scene = !e.is_dir && e.path.parent().is_some_and(|p| book.is_chapter(p));
        Some((scene, chapter))
    }

    /// A right-click menu or palette command on the selected row.
    pub fn command(&mut self, book: &Book, cmd: TreeCmd) -> Vec<TreeEvent> {
        let sel = self.items.get(self.selected).map(|i| i.entry.clone());
        let chapters = book.root.join(CHAPTERS);
        match cmd {
            TreeCmd::NewScene => {
                let (dir, after) = match &sel {
                    Some(e) if book.is_chapter(&e.path) => (e.path.clone(), None),
                    Some(e) if e.path.parent().is_some_and(|p| book.is_chapter(p)) => {
                        (e.path.parent().unwrap_or(&chapters).to_path_buf(), Some(e.file_name.clone()))
                    }
                    // not in the manuscript: a new file where the row is
                    _ => return self.handle_key(book, KeyPress::ch('a')),
                };
                self.expanded.insert(dir.clone());
                self.refresh(book);
                self.prompt = Some((PromptKind::Add { dir, after }, LineInput::new("new scene:", "")));
            }
            TreeCmd::NewChapter => {
                // after the chapter of the selected row (or last)
                let after = sel.and_then(|e| e.path.ancestors().find(|p| p.parent() == Some(chapters.as_path())).map(|c| {
                    c.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
                }));
                self.prompt = Some((PromptKind::Add { dir: chapters, after }, LineInput::new("new chapter:", "")));
            }
            TreeCmd::Rename => return self.handle_key(book, KeyPress::ch('r')),
            TreeCmd::Delete => return self.handle_key(book, KeyPress::ch('d')),
            TreeCmd::MoveUp => return self.handle_key(book, KeyPress::ch('K')),
            TreeCmd::MoveDown => return self.handle_key(book, KeyPress::ch('J')),
        }
        Vec::new()
    }

    /// The left button: pressed on a row starts a possible drag; moving
    /// drags; letting go drops. Returns what changed (nothing for a click:
    /// the app handles clicks).
    pub fn pointer(&mut self, book: &Book, pos: eframe::egui::Pos2, pressed: bool, down: bool) -> Vec<TreeEvent> {
        if pressed && self.prompt.is_none() {
            self.drag = self.rows.iter().find(|(r, _)| r.contains(pos)).map(|&(_, item)| Drag { item, start: pos, active: false, at: pos });
            return Vec::new();
        }
        let Some(drag) = self.drag.as_mut() else { return Vec::new() };
        if down {
            drag.at = pos;
            if !drag.active && drag.start.distance(pos) > 6.0 {
                let path = &self.items[drag.item].entry.path;
                // the main folders and files of the book stay where they are
                if book.is_protected(path) {
                    self.drag = None;
                    return Vec::new();
                }
                drag.active = true;
            }
            return Vec::new();
        }
        // let go
        let Some(drag) = self.drag.take() else { return Vec::new() };
        if !drag.active {
            return Vec::new();
        }
        let Some(target) = self.drop_target(book, &drag) else { return Vec::new() };
        let from = self.items[drag.item].entry.path.clone();
        let (dir, index) = match target {
            Drop::At { dir, index, .. } => (dir, index),
            // onto a folder's name: first in it (where the eye is)
            Drop::Into { dir, .. } => (dir, 0),
        };
        let mut ev = Vec::new();
        match project::move_to(book, &from, &dir, index) {
            Ok(to) => {
                if to != from {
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
        ev
    }

    /// The button went down on a row (maybe the start of a drag).
    pub fn holding(&self) -> bool {
        self.drag.is_some()
    }

    /// Dragging right now (the app keeps the mouse for the tree).
    pub fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|d| d.active)
    }

    /// Esc while dragging: nothing moves.
    pub fn cancel_drag(&mut self) -> bool {
        self.drag.take().is_some_and(|d| d.active)
    }

    /// Where the dragged row would land if let go now.
    fn drop_target(&self, book: &Book, drag: &Drag) -> Option<Drop> {
        let from = &self.items.get(drag.item)?.entry;
        let &(row, i) = self.rows.iter().find(|(r, _)| r.y_range().contains(drag.at.y))?;
        let over = &self.items[i];
        if over.entry.path.starts_with(&from.path) {
            return None; // onto itself or inside itself
        }
        let chapters = book.root.join(CHAPTERS);
        let moving_scene = !from.is_dir;
        // on the middle of a folder's name: into it (a scene onto a chapter)
        let middle = (drag.at.y - row.top()) > row.height() * 0.3 && (drag.at.y - row.top()) < row.height() * 0.7;
        if over.entry.is_dir && (middle || moving_scene && book.is_chapter(&over.entry.path)) {
            let to = &over.entry.path;
            // the same rules as cut and paste: chapters only among chapters,
            // scenes never loose in chapters/, nothing into the book's root
            let ok = *to != book.root
                && !(from.is_dir && book.is_chapter(to))
                && !(moving_scene && *to == chapters)
                && (!book.is_chapter(&from.path) || *to == chapters);
            if ok {
                return Some(Drop::Into { dir: to.clone(), row });
            }
        }
        // between rows: next to the row under the pointer, in its folder
        let dir = over.entry.path.parent()?.to_path_buf();
        if dir == book.root {
            return None;
        }
        // chapters stay among chapters, scenes inside chapters
        if book.is_chapter(&from.path) != (dir == chapters) {
            return None;
        }
        let after = drag.at.y > row.center().y;
        let names: Vec<String> = project::list_dir(&dir, false).into_iter().map(|e| e.file_name).collect();
        let pos = names.iter().position(|n| *n == over.entry.file_name)?;
        let index = if after { pos + 1 } else { pos };
        let line_y = if after { row.bottom() } else { row.top() };
        Some(Drop::At { dir, index, line_y, depth: over.depth })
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

        // gg (Space shortcuts are caught by the app)
        if !self.pending.is_empty() {
            if format!("{}{c}", self.pending) == "gg" {
                self.selected = 0;
            }
            self.pending.clear();
            return ev;
        }

        let sel = self.items.get(self.selected).map(|i| i.entry.clone());
        match c {
            'g' => self.pending = c.to_string(),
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
                    if e.is_dir && c == 'o' && e.path == book.map_dir() {
                        self.expanded.insert(e.path);
                        self.refresh(book);
                        ev.push(TreeEvent::OpenMap);
                    } else if e.is_dir {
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
                        // (typed right on the row, so no label is needed)
                        self.prompt = Some((PromptKind::Rename(e.path), LineInput::new("", &name)));
                    }
                }
            }
            'd' => {
                if let Some(e) = sel {
                    if book.is_protected(&e.path) {
                        ev.push(TreeEvent::Message("this cannot be deleted".into()));
                    } else {
                        let label = "Delete?".to_string();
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
                    // a new folder (not a chapter) may get an icon at once
                    if path.is_dir() && !book.is_chapter(&path) {
                        ev.push(TreeEvent::FolderMade(path));
                    }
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
        // the two buttons of the delete question
        if matches!(self.prompt, Some((PromptKind::Delete(_), _))) {
            let (yes, no) = self.confirm_rects;
            if yes.contains(pos) {
                return self.handle_key(book, KeyPress::ch('y'));
            }
            if no.contains(pos) {
                self.prompt = None;
                return Vec::new();
            }
        }
        // a click on the row being typed in keeps typing
        if self.prompt.is_some() && self.rows.iter().any(|(r, i)| *i == self.selected && r.contains(pos)) {
            return Vec::new();
        }
        let Some(&(_, i)) = self.rows.iter().find(|(r, _)| r.contains(pos)) else {
            self.prompt = None;
            return Vec::new();
        };
        self.selected = i;
        self.pending.clear();
        self.prompt = None;
        self.handle_key(book, KeyPress::ch('o'))
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    pub fn draw(&mut self, painter: &Painter, rect: Rect, book: &Book, title: &str, subtitle: &str, open_file: Option<&Path>) {
        painter.rect_filled(rect, 0.0, theme::t().panel);
        let font = FontId::proportional(FONT);
        // the book's title, so it is always clear which book this is
        let t = theme::t();
        // (with a small ▾: a click on it opens the book menu)
        let title_g = painter.layout(title.to_string(), FontId::proportional(20.0), t.accent, rect.width() - 50.0);
        let title_h = title_g.size().y.min(52.0);
        let at = pos2(rect.left() + 16.0, rect.top() + 14.0);
        let last = title_g.rows.iter().take_while(|r| r.rect().bottom() <= title_h + 1.0).last().map_or(Rect::NOTHING, |r| r.rect());
        let size = title_g.size();
        let hot = painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| self.title_rect.contains(p));
        painter.with_clip_rect(Rect::from_min_size(rect.min, vec2(rect.width(), 16.0 + title_h)))
            .galley(at, title_g, t.accent);
        let chevron_at = pos2(at.x + last.right() + 12.0, at.y + last.center().y + 1.0);
        crate::palette::chevron(painter, chevron_at, if hot { t.accent } else { t.faint });
        self.title_rect = Rect::from_min_max(at, pos2((at.x + size.x).max(chevron_at.x) + 8.0, at.y + title_h)).expand(4.0);
        let sub_y = rect.top() + 14.0 + title_h + 10.0;
        painter.with_clip_rect(rect).text(pos2(rect.left() + 16.0, sub_y), Align2::LEFT_CENTER, subtitle, FontId::proportional(12.5), t.faint);
        // the pages of the book: Plot and Map
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        let mut x = rect.left() + 12.0;
        for (k, (ch, label)) in [(crate::icons::KANBAN, "Plot"), ('\u{e110}', "Map")].into_iter().enumerate() {
            let g = painter.layout_no_wrap(label.into(), FontId::proportional(14.0), t.text);
            let r = Rect::from_min_size(pos2(x, sub_y + 14.0), vec2(g.size().x + 40.0, 26.0));
            let on = self.open_page == k as u8 + 1;
            let hot = hover.is_some_and(|p| r.contains(p));
            if on || hot {
                painter.rect_filled(r, 13.0, if on { t.row } else { t.row.gamma_multiply(0.6) });
            }
            let c = if on { t.accent } else if hot { t.text } else { t.faint };
            painter.text(pos2(r.left() + 16.0, r.center().y), Align2::CENTER_CENTER, ch.to_string(), FontId::new(13.5, FontFamily::Name(ICONS.into())), c);
            painter.galley(pos2(r.left() + 28.0, r.center().y - g.size().y / 2.0), g, c);
            self.page_rects[k] = r;
            x = r.right() + 6.0;
        }
        let line_y = sub_y + 50.0;
        painter.line_segment([pos2(rect.left() + 16.0, line_y), pos2(rect.right() - 16.0, line_y)], Stroke::new(1.0, t.row));
        let top = line_y + 10.0;
        // (an "add" prompt is a row of its own, under the selected one)
        // (an "add" prompt and the delete buttons take a row of their own)
        let adding = matches!(self.prompt, Some((PromptKind::Add { .. }, _)));
        let extra_row = adding || matches!(self.prompt, Some((PromptKind::Delete(_), _)));
        let prompt_h = if extra_row { ROW_H } else { 0.0 };
        // the "worldcraft" line takes about one row
        let visible = (((rect.bottom() - prompt_h - top) / ROW_H).floor() as usize).saturating_sub(1).max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        if self.selected >= self.scroll + visible {
            self.scroll = self.selected + 1 - visible;
        }
        self.scroll = self.scroll.min(self.items.len().saturating_sub(visible));

        self.rows.clear();
        let clip_path = self.clip.as_ref().map(|c| c.0.clone());
        // the panel painter, kept for the prompt below the list
        let panel = painter;
        let list = painter.with_clip_rect(Rect::from_min_max(pos2(rect.left(), top), pos2(rect.right(), rect.bottom() - prompt_h)));
        let painter = &list;
        let mut extra = 0.0;
        let wb = book.root.join(project::WORLDBUILD);
        self.confirm_rects = (Rect::NOTHING, Rect::NOTHING);
        for (row, idx) in (self.scroll..self.items.len()).take(visible + 1).enumerate() {
            let item = &self.items[idx];
            // a line between the manuscript and everything else
            let worldcraft_start = item.depth == 0
                && !project::is_manuscript(&book.root, &item.entry.path)
                && (idx == 0 || self.items[..idx].iter().filter(|i| i.depth == 0).all(|i| project::is_manuscript(&book.root, &i.entry.path)));
            if worldcraft_start {
                let y = top + row as f32 * ROW_H + extra + 6.0;
                painter.line_segment([pos2(rect.left() + 16.0, y + 8.0), pos2(rect.right() - 16.0, y + 8.0)], Stroke::new(1.0, t.row));
                let label = painter.layout_no_wrap("WORLDCRAFT".into(), FontId::proportional(11.0), t.faint);
                let lr = Rect::from_min_size(pos2(rect.left() + 22.0, y + 8.0 - label.size().y / 2.0), label.size()).expand2(vec2(6.0, 0.0));
                painter.rect_filled(lr, 0.0, t.panel);
                painter.galley(lr.min + vec2(6.0, 0.0), label, t.faint);
                extra += 24.0;
            }
            let y = top + row as f32 * ROW_H + extra;
            let row_rect = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), ROW_H));
            self.rows.push((row_rect, idx));
            if idx == self.selected {
                let color = if self.focused { theme::t().row } else { theme::t().row.gamma_multiply(0.5) };
                painter.rect_filled(row_rect.shrink2(vec2(6.0, 1.0)), 4.0, color);
            }
            let x = rect.left() + 18.0 + item.depth as f32 * 16.0;
            let cy = y + ROW_H / 2.0;
            let is_open_file = open_file == Some(item.entry.path.as_path());
            let icon = self.custom.get(&item.entry.path).copied().or_else(|| {
                if item.depth == 0 || item.entry.path.parent() == Some(wb.as_path()) { icon_for(&item.entry) } else { None }
            });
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
            let mut tx = x + 12.0;
            if let Some(ch) = icon {
                let ic = if is_open_file { t.accent } else { t.faint };
                painter.text(pos2(tx + 1.0, cy), Align2::LEFT_CENTER, ch.to_string(), FontId::new(14.0, FontFamily::Name(ICONS.into())), ic);
                tx += 22.0;
            }
            let mut max_w = rect.right() - tx - 10.0;
            // the colours of a scene's plot lines, at the right end of its row
            if !item.entry.is_dir
                && let Some(cs) = self.colours.get(&item.entry.path)
            {
                let shown = cs.len().min(4);
                for (i, c) in cs.iter().take(shown).enumerate() {
                    painter.circle_filled(pos2(rect.right() - 16.0 - i as f32 * 9.0, cy), 3.0, *c);
                }
                max_w -= shown as f32 * 9.0 + 8.0;
            }
            let on_row = idx == self.selected && self.prompt.as_ref().is_some_and(|(k, _)| !matches!(k, PromptKind::Add { .. }));
            if on_row && let Some((kind, input)) = &self.prompt {
                let field = Rect::from_min_max(pos2(tx - 5.0, y + 2.0), pos2(rect.right() - 8.0, y + ROW_H - 2.0));
                if let PromptKind::Delete(_) = kind {
                    // the name in red, and under it a row with the two buttons
                    painter.rect_filled(row_rect.shrink2(vec2(6.0, 1.0)), 4.0, t.row);
                    let q = painter.layout(name.clone(), font.clone(), crate::palette::DANGER, f32::INFINITY);
                    painter.with_clip_rect(Rect::from_min_max(pos2(x, y), pos2(tx + max_w, y + ROW_H)))
                        .galley(pos2(tx, cy - q.size().y / 2.0), q, crate::palette::DANGER);
                    extra += ROW_H;
                    let by = y + ROW_H + 2.0;
                    let yes = Rect::from_min_size(pos2(tx - 4.0, by), vec2(64.0, ROW_H - 4.0));
                    let no = Rect::from_min_size(pos2(yes.right() + 8.0, by), vec2(64.0, ROW_H - 4.0));
                    let hover = painter.ctx().input(|i| i.pointer.hover_pos());
                    for (r, label, color) in [(yes, "Delete", crate::palette::DANGER), (no, "Cancel", t.faint)] {
                        let hot = hover.is_some_and(|p| r.contains(p));
                        painter.rect(r, 4.0, if hot { t.row } else { t.panel }, Stroke::new(1.0, color.gamma_multiply(0.7)), eframe::egui::StrokeKind::Inside);
                        painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), color);
                    }
                    if no.right() + 44.0 < rect.right() {
                        painter.text(pos2(no.right() + 10.0, no.center().y), Align2::LEFT_CENTER, "y / n", FontId::proportional(12.0), t.faint);
                    }
                    self.confirm_rects = (yes, no);
                } else {
                    painter.rect(field, 4.0, t.bg, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), eframe::egui::StrokeKind::Inside);
                    input.draw_in(painter, field.shrink2(vec2(5.0, 0.0)), FONT);
                }
                continue;
            }
            let galley = painter.layout(name, font.clone(), color, f32::INFINITY);
            let clipped = painter.with_clip_rect(Rect::from_min_max(pos2(x, y), pos2(tx + max_w, y + ROW_H)).intersect(painter.clip_rect()));
            clipped.galley(pos2(tx, cy - galley.size().y / 2.0), galley, color);
            // a new chapter or scene is typed in a row of its own, under this one
            if idx == self.selected
                && let Some((PromptKind::Add { dir, .. }, input)) = &self.prompt
            {
                extra += ROW_H;
                let inside = *dir == item.entry.path;
                let nx = x + if inside { 16.0 } else { 0.0 } + 12.0;
                let ny = y + ROW_H;
                let field = Rect::from_min_max(pos2(nx - 5.0, ny + 2.0), pos2(rect.right() - 8.0, ny + ROW_H - 2.0));
                painter.rect(field, 4.0, t.bg, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), eframe::egui::StrokeKind::Inside);
                input.draw_in(painter, field.shrink2(vec2(5.0, 0.0)), FONT);
            }
        }
        // an "add" with nothing selected (an empty book): at the top
        if adding && self.items.is_empty()
            && let Some((_, input)) = &self.prompt
        {
            let field = Rect::from_min_max(pos2(rect.left() + 12.0, top + 2.0), pos2(rect.right() - 8.0, top + ROW_H - 2.0));
            painter.rect(field, 4.0, t.bg, Stroke::new(1.0, t.accent.gamma_multiply(0.7)), eframe::egui::StrokeKind::Inside);
            input.draw_in(painter, field.shrink2(vec2(5.0, 0.0)), FONT);
        }

        // dragging: where it would land, and its name under the pointer
        if let Some(drag) = self.drag.as_ref().filter(|d| d.active) {
            match self.drop_target(book, drag) {
                Some(Drop::At { line_y, depth, .. }) => {
                    let lx = rect.left() + 12.0 + depth as f32 * 16.0;
                    painter.line_segment([pos2(lx, line_y), pos2(rect.right() - 12.0, line_y)], Stroke::new(2.0, t.accent));
                    painter.circle_stroke(pos2(lx, line_y), 3.0, Stroke::new(1.5, t.accent));
                }
                Some(Drop::Into { row, .. }) => {
                    painter.rect_stroke(row.shrink2(vec2(6.0, 1.0)), 4.0, Stroke::new(1.5, t.accent), eframe::egui::StrokeKind::Inside);
                }
                None => {}
            }
            let name = self.items[drag.item].entry.display_name();
            let g = panel.layout_no_wrap(name, FontId::proportional(14.0), t.text);
            let r = Rect::from_min_size(drag.at + vec2(14.0, 6.0), g.size()).expand2(vec2(8.0, 4.0));
            panel.rect(r, 5.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.8)), eframe::egui::StrokeKind::Outside);
            panel.galley(r.min + vec2(8.0, 4.0), g, t.text);
        }

    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;
    use eframe::egui::{self, Pos2};
    use std::fs;

    const PANEL: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(300.0, 900.0) };

    /// A book with two chapters, and a tree that was drawn once (so it
    /// knows where its rows are, as after a real frame).
    fn setup(name: &str) -> (Book, Tree, egui::Context) {
        let root = temp_dir(name);
        let book = Book::open(&root).unwrap();
        let chapters = root.join(CHAPTERS);
        for (ch, scenes) in [("Prvo", ["A", "B", "C"]), ("Drugo", ["D", "E", "F"])] {
            let dir = project::create(&book, &chapters, None, ch).unwrap();
            for s in scenes {
                project::create(&book, &dir, None, s).unwrap();
            }
        }
        let mut tree = Tree::new(&book);
        tree.expanded.insert(chapters.join("Prvo"));
        tree.expanded.insert(chapters.join("Drugo"));
        tree.refresh(&book);
        let ctx = egui::Context::default();
        draw(&mut tree, &book, &ctx);
        (book, tree, ctx)
    }

    fn draw(tree: &mut Tree, book: &Book, ctx: &egui::Context) {
        let mut out = ctx.run_ui(Default::default(), |ui| tree.draw(ui.painter(), PANEL, book, "Knjiga", "", None));
        out.textures_delta.clear();
    }

    /// The middle of the row showing this name.
    fn row(tree: &Tree, name: &str) -> Pos2 {
        let &(r, _) = tree.rows.iter().find(|(_, i)| tree.items[*i].entry.display_name() == name).expect(name);
        r.center()
    }

    fn order(book: &Book, ch: &str) -> Vec<String> {
        project::list_dir(&book.root.join(CHAPTERS).join(ch), false).into_iter().map(|e| e.display_name()).collect()
    }

    fn typed(tree: &mut Tree, book: &Book, text: &str) -> Vec<TreeEvent> {
        let mut ev = Vec::new();
        for c in text.chars() {
            ev.extend(tree.handle_key(book, KeyPress::ch(c)));
        }
        ev.extend(tree.handle_key(book, KeyPress::plain(Key::Enter)));
        ev
    }

    #[test]
    fn right_click_menu_new_scene_and_chapter() {
        let (book, mut tree, ctx) = setup("tree-menu");
        // right-click on B: B is selected and it is a scene
        assert!(tree.select_at(row(&tree, "B")).is_some());
        assert_eq!(tree.selected_kind(&book), Some((true, false)));
        // New scene: typed on a row of its own, and it lands after B
        tree.command(&book, TreeCmd::NewScene);
        draw(&mut tree, &book, &ctx);
        typed(&mut tree, &book, "Nova");
        assert_eq!(order(&book, "Prvo"), ["A", "B", "Nova", "C"]);
        assert!(tree.prompt.is_none());
        // on a chapter: New scene goes into it, New chapter after it
        tree.select_at(row(&tree, "Prvo"));
        assert_eq!(tree.selected_kind(&book), Some((false, true)));
        tree.command(&book, TreeCmd::NewScene);
        typed(&mut tree, &book, "Prva");
        assert_eq!(order(&book, "Prvo").last().unwrap(), "Prva");
        draw(&mut tree, &book, &ctx);
        tree.select_at(row(&tree, "Prvo"));
        tree.command(&book, TreeCmd::NewChapter);
        typed(&mut tree, &book, "Između");
        let chapters: Vec<String> = project::list_dir(&book.root.join(CHAPTERS), false).into_iter().map(|e| e.display_name()).collect();
        assert_eq!(chapters, ["Prvo", "Između", "Drugo"]);
        // Esc cancels: nothing made
        draw(&mut tree, &book, &ctx);
        tree.select_at(row(&tree, "A"));
        tree.command(&book, TreeCmd::NewScene);
        tree.handle_key(&book, KeyPress::ch('x'));
        tree.handle_key(&book, KeyPress::plain(Key::Esc));
        assert!(!order(&book, "Prvo").contains(&"x".to_string()));
    }

    #[test]
    fn rename_on_the_row_and_delete_with_buttons() {
        let (book, mut tree, ctx) = setup("tree-rename");
        tree.select_at(row(&tree, "C"));
        tree.command(&book, TreeCmd::Rename);
        // the old name is there to change; clicking the row keeps typing
        for _ in 0.."C".len() {
            tree.handle_key(&book, KeyPress::plain(Key::Backspace));
        }
        draw(&mut tree, &book, &ctx);
        assert!(tree.click(&book, row(&tree, "C")).is_empty());
        let ev = typed(&mut tree, &book, "Kraj");
        assert!(ev.iter().any(|e| matches!(e, TreeEvent::Moved { .. })), "the history follows");
        assert_eq!(order(&book, "Prvo"), ["A", "B", "Kraj"]);
        // delete: Cancel keeps it, Delete moves it to the trash
        draw(&mut tree, &book, &ctx);
        tree.select_at(row(&tree, "A"));
        tree.command(&book, TreeCmd::Delete);
        draw(&mut tree, &book, &ctx);
        let (_, no) = tree.confirm_rects;
        assert!(no.width() > 0.0, "the buttons are drawn");
        tree.click(&book, no.center());
        assert_eq!(order(&book, "Prvo"), ["A", "B", "Kraj"]);
        tree.select_at(row(&tree, "A"));
        tree.command(&book, TreeCmd::Delete);
        draw(&mut tree, &book, &ctx);
        let (yes, _) = tree.confirm_rects;
        let ev = tree.click(&book, yes.center());
        assert!(ev.iter().any(|e| matches!(e, TreeEvent::Deleted(_))));
        assert_eq!(order(&book, "Prvo"), ["B", "Kraj"]);
        assert!(fs::read_dir(book.root.join(".vwriter/trash")).unwrap().next().is_some(), "can be brought back");
        // and the keys still work: d then n keeps it
        draw(&mut tree, &book, &ctx);
        tree.select_at(row(&tree, "B"));
        tree.handle_key(&book, KeyPress::ch('d'));
        tree.handle_key(&book, KeyPress::ch('n'));
        assert_eq!(order(&book, "Prvo"), ["B", "Kraj"]);
    }

    /// Press on one row, move, let go on a point.
    fn drag(tree: &mut Tree, book: &Book, ctx: &egui::Context, from: &str, to: &str, dy: f32) -> Vec<TreeEvent> {
        let (from, to) = (row(tree, from), row(tree, to) + vec2(0.0, dy));
        drag_at(tree, book, ctx, from, to)
    }

    fn drag_at(tree: &mut Tree, book: &Book, ctx: &egui::Context, from: Pos2, to: Pos2) -> Vec<TreeEvent> {
        tree.pointer(book, from, true, true);
        tree.pointer(book, from.lerp(to, 0.5), false, true);
        tree.pointer(book, to, false, true);
        draw(tree, book, ctx); // the line where it lands is drawn
        tree.pointer(book, to, false, false)
    }

    #[test]
    fn dragging_scenes_and_chapters() {
        let (book, mut tree, ctx) = setup("tree-drag");
        // C onto the upper half of A: before A
        drag(&mut tree, &book, &ctx, "C", "A", -ROW_H * 0.4);
        assert_eq!(order(&book, "Prvo"), ["C", "A", "B"]);
        draw(&mut tree, &book, &ctx);
        // A onto the lower half of B: after B
        drag(&mut tree, &book, &ctx, "A", "B", ROW_H * 0.4);
        assert_eq!(order(&book, "Prvo"), ["C", "B", "A"]);
        draw(&mut tree, &book, &ctx);
        // B onto the other chapter's name: first in it
        let ev = drag(&mut tree, &book, &ctx, "B", "Drugo", 0.0);
        assert!(ev.iter().any(|e| matches!(e, TreeEvent::Moved { .. })));
        assert_eq!(order(&book, "Drugo"), ["B", "D", "E", "F"]);
        assert_eq!(order(&book, "Prvo"), ["C", "A"]);
        draw(&mut tree, &book, &ctx);
        // a whole chapter: Drugo before Prvo
        drag(&mut tree, &book, &ctx, "Drugo", "Prvo", -ROW_H * 0.45);
        let chapters: Vec<String> = project::list_dir(&book.root.join(CHAPTERS), false).into_iter().map(|e| e.display_name()).collect();
        assert_eq!(chapters, ["Drugo", "Prvo"]);
    }

    #[test]
    fn what_cannot_be_dragged_stays() {
        let (book, mut tree, ctx) = setup("tree-nodrag");
        let before = (order(&book, "Prvo"), order(&book, "Drugo"));
        // a chapter onto a scene of another chapter: nowhere to land
        drag(&mut tree, &book, &ctx, "Prvo", "E", 0.0);
        draw(&mut tree, &book, &ctx);
        // chapters/ itself and the book's files never move
        drag(&mut tree, &book, &ctx, "chapters", "E", 0.0);
        draw(&mut tree, &book, &ctx);
        assert!(!tree.dragging());
        // a short wobble is a click, not a drag
        let a = row(&tree, "A");
        assert!(drag_at(&mut tree, &book, &ctx, a, a + vec2(3.0, 2.0)).is_empty());
        // Esc while dragging: nothing moves
        tree.pointer(&book, row(&tree, "A"), true, true);
        tree.pointer(&book, row(&tree, "F"), false, true);
        assert!(tree.dragging());
        assert!(tree.cancel_drag());
        assert!(tree.pointer(&book, row(&tree, "F"), false, false).is_empty());
        assert_eq!((order(&book, "Prvo"), order(&book, "Drugo")), before);
        // a scene onto chapters/ (loose scenes are not allowed): nothing
        drag(&mut tree, &book, &ctx, "A", "chapters", 0.0);
        assert_eq!((order(&book, "Prvo"), order(&book, "Drugo")), before);
    }
}
