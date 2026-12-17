//! Choosing a folder's icon (right-click a folder › Change icon…, and right
//! after making a folder): every icon in a grid, with a field to find one
//! by name. The choice is kept in the folder itself, in a hidden `.icon`
//! file with the icon's name, so it travels with the book.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use eframe::egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::icons::FOLDER;
use crate::input::LineInput;
use crate::view::theme;
use crate::vim::{Key, KeyPress};

const FILE: &str = ".icon";
const COLS: usize = 8;
const CELL: f32 = 46.0;
const PAD: f32 = 18.0;

/// The icon a folder was given, if any.
pub fn read(dir: &Path) -> Option<char> {
    fs::read_to_string(dir.join(FILE)).ok().and_then(|s| crate::icons::by_name(&s))
}

/// Gives a folder an icon (`None`: back to the usual one).
pub fn write(dir: &Path, name: Option<&str>) -> io::Result<()> {
    let path = dir.join(FILE);
    match name {
        Some(n) => crate::stats::write_atomic(&path, format!("{n}\n").as_bytes()),
        None => match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

#[derive(Debug, PartialEq)]
pub enum PickResult {
    Pending,
    Cancel,
    /// An icon's name, or `None` for the usual icon.
    Chosen(Option<&'static str>),
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Icon(usize),
    Default,
    Cancel,
}

pub struct IconPicker {
    pub folder: PathBuf,
    name: String,
    /// Just made: Esc means "no icon, thanks".
    fresh: bool,
    query: LineInput,
    /// The icons shown (places in `FOLDER`).
    list: Vec<usize>,
    selected: usize,
    current: Option<char>,
    top_row: usize,
    /// The view follows the chosen icon (after a key, not after the wheel).
    follow: bool,
    hover_name: Option<&'static str>,
    hits: Vec<(Rect, Hit)>,
    pub rect: Rect,
}

impl IconPicker {
    pub fn new(folder: &Path, fresh: bool) -> Self {
        let current = read(folder);
        let list: Vec<usize> = (0..FOLDER.len()).collect();
        let selected = current.and_then(|c| FOLDER.iter().position(|(_, ch)| *ch == c)).unwrap_or(0);
        IconPicker {
            folder: folder.to_path_buf(),
            name: crate::project::display_name(folder, true),
            fresh,
            query: LineInput::new("", ""),
            list,
            selected,
            current,
            top_row: 0,
            follow: true,
            hover_name: None,
            hits: Vec::new(),
            rect: Rect::NOTHING,
        }
    }

    fn search(&mut self) {
        let q = self.query.text.trim().to_lowercase();
        self.list = (0..FOLDER.len()).filter(|&i| q.is_empty() || FOLDER[i].0.replace('-', " ").contains(&q) || FOLDER[i].0.contains(&q)).collect();
        self.selected = 0;
        self.top_row = 0;
    }

    fn chosen(&self) -> PickResult {
        match self.list.get(self.selected) {
            Some(&i) => PickResult::Chosen(Some(FOLDER[i].0)),
            None => PickResult::Pending,
        }
    }

    pub fn handle_key(&mut self, k: KeyPress) -> PickResult {
        self.follow = true;
        let n = self.list.len();
        let mv = |s: &mut Self, d: i32| {
            if n > 0 {
                s.selected = (s.selected as i32 + d).clamp(0, n as i32 - 1) as usize;
            }
        };
        match k.key {
            Key::Esc => return PickResult::Cancel,
            Key::Char('[') | Key::Char('c') if k.ctrl => return PickResult::Cancel,
            Key::Enter => return self.chosen(),
            Key::Left => mv(self, -1),
            Key::Right | Key::Tab => mv(self, 1),
            Key::Up => mv(self, -(COLS as i32)),
            Key::Down => mv(self, COLS as i32),
            Key::Char('p' | 'k') if k.ctrl => mv(self, -(COLS as i32)),
            Key::Char('n' | 'j') if k.ctrl => mv(self, COLS as i32),
            _ => {
                let before = self.query.text.clone();
                self.query.handle(k);
                if self.query.text != before {
                    self.search();
                }
            }
        }
        PickResult::Pending
    }

    pub fn paste(&mut self, text: &str) {
        self.query.paste(text);
        self.search();
    }

    pub fn click(&mut self, pos: Pos2) -> PickResult {
        if !self.rect.contains(pos) {
            return PickResult::Cancel;
        }
        match self.hits.iter().find(|(r, _)| r.contains(pos)).map(|(_, h)| *h) {
            Some(Hit::Icon(k)) => {
                self.selected = k;
                self.chosen()
            }
            Some(Hit::Default) => PickResult::Chosen(None),
            Some(Hit::Cancel) => PickResult::Cancel,
            None => PickResult::Pending,
        }
    }

    pub fn scroll_by(&mut self, rows: i32) {
        let all_rows = self.list.len().div_ceil(COLS);
        self.follow = false;
        self.top_row = (self.top_row as i32 + rows).clamp(0, all_rows.saturating_sub(1) as i32) as usize;
    }

    pub fn draw(&mut self, painter: &Painter, area: Rect, hover: Option<Pos2>) {
        let t = theme::t();
        self.hits.clear();
        // (room at the right for the scroll bar)
        let width = COLS as f32 * CELL + 2.0 * PAD + 14.0;
        let all_rows = self.list.len().div_ceil(COLS).max(1);
        let fit_rows = (((area.height() - 220.0) / CELL).floor() as usize).clamp(2, 9);
        let rows = all_rows.min(fit_rows);
        // the selected icon stays in sight
        let sel_row = self.selected / COLS;
        if self.follow {
            if sel_row < self.top_row {
                self.top_row = sel_row;
            } else if sel_row >= self.top_row + rows {
                self.top_row = sel_row + 1 - rows;
            }
        }
        self.top_row = self.top_row.min(all_rows.saturating_sub(rows));
        let height = 46.0 + 44.0 + rows as f32 * CELL + 56.0;
        let rect = Rect::from_center_size(pos2(area.center().x, area.top() + (area.height() * 0.12).min(90.0) + height / 2.0), vec2(width, height));
        self.rect = rect;
        painter.rect_filled(rect.translate(vec2(0.0, 6.0)).expand(4.0), 12.0, Color32::from_black_alpha(if t.dark { 90 } else { 30 }));
        painter.rect(rect, 8.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.8)), StrokeKind::Inside);

        let left = rect.left() + PAD;
        let title = if self.fresh { format!("An icon for “{}”?", self.name) } else { format!("Icon for “{}”", self.name) };
        painter.text(pos2(left, rect.top() + 26.0), Align2::LEFT_CENTER, title, FontId::proportional(17.0), t.accent);

        // the search field
        let field = Rect::from_min_size(pos2(left, rect.top() + 46.0), vec2(COLS as f32 * CELL, 32.0));
        painter.rect(field, 5.0, t.bg, Stroke::new(1.0, t.row), StrokeKind::Inside);
        let inner = field.shrink2(vec2(10.0, 0.0));
        if self.query.text.is_empty() {
            painter.text(pos2(inner.left() + 8.0, inner.center().y), Align2::LEFT_CENTER, "Find an icon: castle, sword, ship…", FontId::proportional(15.0), t.faint);
        }
        self.query.draw_in(painter, inner, 15.0);

        // the grid
        let grid_top = field.bottom() + 12.0;
        self.hover_name = None;
        if self.list.is_empty() {
            painter.text(pos2(left, grid_top + CELL / 2.0), Align2::LEFT_CENTER, "No icon has that name", FontId::proportional(14.5), t.faint);
        }
        let font = FontId::new(22.0, FontFamily::Name(crate::tree::ICONS.into()));
        for (k, &i) in self.list.iter().enumerate().skip(self.top_row * COLS).take(rows * COLS) {
            let (r, c) = (k / COLS - self.top_row, k % COLS);
            let cell = Rect::from_min_size(pos2(left + c as f32 * CELL, grid_top + r as f32 * CELL), vec2(CELL, CELL)).shrink(3.0);
            let hot = hover.is_some_and(|p| cell.contains(p));
            let (name, ch) = FOLDER[i];
            if k == self.selected {
                painter.rect_filled(cell, 6.0, t.row);
            } else if hot {
                painter.rect_filled(cell, 6.0, t.row.gamma_multiply(0.6));
            }
            if self.current == Some(ch) {
                painter.rect_stroke(cell, 6.0, Stroke::new(1.2, t.accent.gamma_multiply(0.7)), StrokeKind::Inside);
            }
            let colour = if k == self.selected || self.current == Some(ch) { t.accent } else if hot { t.text } else { t.text.gamma_multiply(0.8) };
            painter.text(cell.center(), Align2::CENTER_CENTER, ch.to_string(), font.clone(), colour);
            if hot {
                self.hover_name = Some(name);
            }
            self.hits.push((cell, Hit::Icon(k)));
        }
        // more icons than fit: a scroll bar beside the grid, and the edge
        // that hides more fades out (the wheel scrolls)
        if all_rows > rows {
            let grid = Rect::from_min_size(pos2(left, grid_top), vec2(COLS as f32 * CELL, rows as f32 * CELL));
            let track = Rect::from_min_max(pos2(grid.right() + 8.0, grid.top() + 3.0), pos2(grid.right() + 13.0, grid.bottom() - 3.0));
            painter.rect_filled(track, 2.5, t.row);
            let h = (track.height() * rows as f32 / all_rows as f32).max(24.0);
            let y = track.top() + (track.height() - h) * self.top_row as f32 / (all_rows - rows) as f32;
            painter.rect_filled(Rect::from_min_size(pos2(track.left(), y), vec2(track.width(), h)), 2.5, t.faint);
            for (edge, more) in [(grid.bottom(), self.top_row + rows < all_rows), (grid.top(), self.top_row > 0)] {
                if !more {
                    continue;
                }
                let down = edge == grid.bottom();
                for k in 0..12 {
                    let a = (k as f32 + 1.0) / 12.0;
                    let y = if down { edge - 24.0 + k as f32 * 2.0 } else { edge + 22.0 - k as f32 * 2.0 };
                    painter.rect_filled(Rect::from_min_size(pos2(grid.left(), y), vec2(grid.width(), 2.0)), 0.0, t.panel.gamma_multiply(a * 0.85));
                }
            }
        }

        // the name of the icon under the mouse (or chosen), and two buttons
        let foot_y = rect.bottom() - 28.0;
        let shown = self.hover_name.or_else(|| self.list.get(self.selected).map(|&i| FOLDER[i].0));
        if let Some(n) = shown {
            painter.text(pos2(left, foot_y), Align2::LEFT_CENTER, n.replace('-', " "), FontId::proportional(14.0), t.faint);
        }
        let cancel_label = if self.fresh { "Skip" } else { "Cancel" };
        let cancel = Rect::from_min_size(pos2(rect.right() - PAD - 84.0, foot_y - 15.0), vec2(84.0, 30.0));
        let default = Rect::from_min_size(pos2(cancel.left() - 10.0 - 116.0, foot_y - 15.0), vec2(116.0, 30.0));
        let buttons: &[(Rect, &str, Hit)] =
            if self.fresh { &[(cancel, cancel_label, Hit::Cancel)] } else { &[(default, "Usual icon", Hit::Default), (cancel, cancel_label, Hit::Cancel)] };
        for &(r, label, hit) in buttons {
            let hot = hover.is_some_and(|p| r.contains(p));
            painter.rect(r, 5.0, if hot { t.row } else { t.panel }, Stroke::new(1.0, t.row.gamma_multiply(1.8)), StrokeKind::Inside);
            painter.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), if hot { t.text } else { t.faint });
            self.hits.push((r, hit));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_keeps_its_icon() {
        let dir = std::env::temp_dir().join(format!("pt-icon-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(read(&dir), None);
        write(&dir, Some("castle")).unwrap();
        assert_eq!(read(&dir), crate::icons::by_name("castle"));
        assert_eq!(fs::read_to_string(dir.join(".icon")).unwrap(), "castle\n");
        write(&dir, None).unwrap();
        assert!(!dir.join(".icon").exists());
        // an unknown name is no icon (an older or newer app may know it)
        fs::write(dir.join(".icon"), "dragon").unwrap();
        assert_eq!(read(&dir), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finding_an_icon_by_name() {
        let dir = std::env::temp_dir().join(format!("pt-icon-find-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut p = IconPicker::new(&dir, false);
        for c in "tree".chars() {
            p.handle_key(KeyPress::ch(c));
        }
        let names: Vec<&str> = p.list.iter().map(|&i| FOLDER[i].0).collect();
        assert_eq!(names, ["trees", "tree-pine", "tree-deciduous"]);
        p.handle_key(KeyPress::plain(Key::Right));
        assert_eq!(p.handle_key(KeyPress::plain(Key::Enter)), PickResult::Chosen(Some("tree-pine")));
        assert_eq!(p.handle_key(KeyPress::plain(Key::Esc)), PickResult::Cancel);
        fs::remove_dir_all(&dir).unwrap();
    }
}
