//! The command palette (`Space Space`, `Ctrl+K`) and the book menu (a click
//! on the book's title). Both are one small list of commands over the page,
//! made from `keys::COMMANDS`, so they show the same names and the
//! shortcuts next to them (that is how the shortcuts are learned).

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::input::LineInput;
use crate::keys::{self, Cmd, Keymap};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// A search field on top; every command can be found.
    Palette,
    /// The book menu: a short fixed list under the book's title.
    Menu,
}

#[derive(Debug, PartialEq)]
pub enum PopupResult {
    Pending,
    Close,
    Run(Cmd),
}

pub struct Popup {
    pub kind: Kind,
    query: LineInput,
    /// The rows; `None` is a line between groups (menu only).
    list: Vec<Option<Cmd>>,
    selected: usize,
    /// First row shown (the palette scrolls when the list is long).
    top: usize,
    /// Menu: its top-left corner (under the title).
    anchor: Pos2,
    /// Row rectangles from the last frame, for the mouse.
    hits: Vec<(Rect, usize)>,
    /// The whole popup, from the last frame: a click outside closes it.
    pub rect: Rect,
}

/// Rows shown at once in the palette.
const ROWS: usize = 9;
const ROW_H: f32 = 34.0;

impl Popup {
    pub fn palette() -> Popup {
        let list = keys::find("").into_iter().map(Some).collect();
        Popup::new(Kind::Palette, list, Pos2::ZERO)
    }

    pub fn menu(anchor: Pos2) -> Popup {
        Popup::new(Kind::Menu, keys::MENU.to_vec(), anchor)
    }

    /// A right-click menu with its own list (lines = `None`).
    pub fn context(anchor: Pos2, list: Vec<Option<Cmd>>) -> Popup {
        Popup::new(Kind::Menu, list, anchor)
    }

    fn new(kind: Kind, list: Vec<Option<Cmd>>, anchor: Pos2) -> Popup {
        Popup { kind, query: LineInput::new("", ""), list, selected: 0, top: 0, anchor, hits: Vec::new(), rect: Rect::NOTHING }
    }

    /// The command of the chosen row.
    pub fn chosen(&self) -> Option<Cmd> {
        self.list.get(self.selected).copied().flatten()
    }

    /// Moves the choice up or down, past the lines between groups.
    fn step(&mut self, down: bool) {
        let n = self.list.len();
        if n == 0 {
            return;
        }
        let mut i = self.selected;
        for _ in 0..n {
            i = if down { (i + 1) % n } else { (i + n - 1) % n };
            if self.list[i].is_some() {
                break;
            }
        }
        self.selected = i;
    }

    pub fn handle_key(&mut self, k: KeyPress) -> PopupResult {
        let menu = self.kind == Kind::Menu;
        match k.key {
            Key::Esc => return PopupResult::Close,
            Key::Char('[') | Key::Char('c') if k.ctrl => return PopupResult::Close,
            Key::Enter => return self.chosen().map_or(PopupResult::Pending, PopupResult::Run),
            Key::Down | Key::Tab => self.step(true),
            Key::Up => self.step(false),
            Key::Char('n' | 'j') if k.ctrl => self.step(true),
            Key::Char('p' | 'k') if k.ctrl => self.step(false),
            Key::Char('j') if menu => self.step(true),
            Key::Char('k') if menu => self.step(false),
            Key::Char('q') if menu => return PopupResult::Close,
            _ if menu => {}
            _ => {
                let before = self.query.text.clone();
                self.query.handle(k);
                if self.query.text != before {
                    self.search();
                }
            }
        }
        PopupResult::Pending
    }

    pub fn paste(&mut self, text: &str) {
        if self.kind == Kind::Palette {
            self.query.paste(text);
            self.search();
        }
    }

    fn search(&mut self) {
        self.list = keys::find(&self.query.text).into_iter().map(Some).collect();
        self.selected = 0;
        self.top = 0;
    }

    pub fn click(&mut self, pos: Pos2) -> PopupResult {
        if !self.rect.contains(pos) {
            return PopupResult::Close;
        }
        match self.hits.iter().find(|(r, _)| r.contains(pos)) {
            Some(&(_, i)) => self.list[i].map_or(PopupResult::Pending, PopupResult::Run),
            None => PopupResult::Pending,
        }
    }

    pub fn scroll_by(&mut self, rows: i32) {
        let max = self.list.len().saturating_sub(ROWS);
        self.top = (self.top as i32 + rows).clamp(0, max as i32) as usize;
    }

    /// Draws the popup over `area` (the window). `hover` is the mouse.
    pub fn draw(&mut self, painter: &Painter, area: Rect, keymap: &Keymap, hover: Option<Pos2>) {
        let t = theme::t();
        self.hits.clear();
        let width = match self.kind {
            Kind::Palette => (area.width() - 40.0).min(520.0),
            Kind::Menu => 300.0,
        };
        // the rows shown
        let shown: Vec<usize> = match self.kind {
            Kind::Menu => (0..self.list.len()).collect(),
            Kind::Palette => {
                if self.selected < self.top {
                    self.top = self.selected;
                } else if self.selected >= self.top + ROWS {
                    self.top = self.selected + 1 - ROWS;
                }
                (self.top..self.list.len().min(self.top + ROWS)).collect()
            }
        };
        let row_h = |i: usize| if self.list[i].is_some() { ROW_H } else { 11.0 };
        let field_h = if self.kind == Kind::Palette { 48.0 } else { 0.0 };
        let empty_h = if self.list.is_empty() { ROW_H } else { 0.0 };
        let height = field_h + shown.iter().map(|&i| row_h(i)).sum::<f32>() + empty_h + 12.0;
        let min = match self.kind {
            Kind::Palette => pos2(area.center().x - width / 2.0, area.top() + (area.height() * 0.14).min(110.0)),
            // (a menu near the bottom opens upwards, so it is never cut off)
            Kind::Menu => pos2(
                self.anchor.x.max(area.left() + 6.0).min(area.right() - width - 6.0),
                self.anchor.y.min(area.bottom() - height - 8.0).max(area.top() + 6.0),
            ),
        };
        let rect = Rect::from_min_size(min, vec2(width, height));
        self.rect = rect;

        // a soft shadow, then the box
        painter.rect_filled(rect.translate(vec2(0.0, 6.0)).expand(4.0), 12.0, Color32::from_black_alpha(if t.dark { 90 } else { 30 }));
        painter.rect(rect, 8.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.8)), StrokeKind::Inside);

        let mut y = rect.top() + 6.0;
        if self.kind == Kind::Palette {
            let field = Rect::from_min_size(pos2(rect.left() + 18.0, y + 6.0), vec2(width - 36.0, 30.0));
            if self.query.text.is_empty() {
                painter.text(pos2(field.left() + 3.0, field.center().y), Align2::LEFT_CENTER, "Type to find a command…", FontId::proportional(16.0), t.faint);
            }
            self.query.draw_in(painter, field, 16.0);
            y += field_h - 6.0;
            painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], Stroke::new(1.0, t.row.gamma_multiply(1.8)));
            y += 6.0;
        }
        if self.list.is_empty() {
            painter.text(pos2(rect.left() + 18.0, y + ROW_H / 2.0), Align2::LEFT_CENTER, "Nothing found", FontId::proportional(14.5), t.faint);
        }
        for i in shown {
            let h = row_h(i);
            let Some(cmd) = self.list[i] else {
                painter.line_segment([pos2(rect.left() + 12.0, y + h / 2.0), pos2(rect.right() - 12.0, y + h / 2.0)], Stroke::new(1.0, t.row.gamma_multiply(1.5)));
                y += h;
                continue;
            };
            let row = Rect::from_min_size(pos2(rect.left() + 6.0, y), vec2(width - 12.0, h));
            let hot = hover.is_some_and(|p| row.contains(p));
            if i == self.selected || hot {
                painter.rect_filled(row, 5.0, if i == self.selected { t.row } else { t.row.gamma_multiply(0.6) });
            }
            let info = keys::info(cmd);
            let name = painter.text(pos2(row.left() + 12.0, row.center().y), Align2::LEFT_CENTER, info.name, FontId::proportional(15.0), if cmd == Cmd::DeleteItem { DANGER } else { t.text });
            // the shortcut on the right (the palette shows the group when there is none)
            let mut keys_text = keymap.label(cmd);
            if keys_text.is_empty() && self.kind == Kind::Menu {
                keys_text = keys::tree_key(cmd).unwrap_or_default().to_string();
            }
            let (right, color) = if keys_text.is_empty() && self.kind == Kind::Palette { (info.group.to_string(), t.faint.gamma_multiply(0.8)) } else { (keys_text, t.faint) };
            let room = row.right() - 12.0 - name.right() - 16.0;
            let g = painter.layout_no_wrap(right, FontId::proportional(13.0), color);
            if g.size().x <= room {
                painter.galley(pos2(row.right() - 12.0 - g.size().x, row.center().y - g.size().y / 2.0), g, color);
            }
            self.hits.push((row, i));
            y += h;
        }
    }
}

/// The small ▾ next to the book's title (drawn, not a font letter).
/// Delete and other things that cannot be taken back at once.
pub const DANGER: Color32 = Color32::from_rgb(214, 98, 88);

pub fn chevron(painter: &Painter, c: Pos2, color: Color32) {
    let s = Stroke::new(1.5, color);
    painter.line_segment([pos2(c.x - 4.0, c.y - 2.0), pos2(c.x, c.y + 2.0)], s);
    painter.line_segment([pos2(c.x, c.y + 2.0), pos2(c.x + 4.0, c.y - 2.0)], s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(p: &mut Popup, s: &str) -> PopupResult {
        let mut last = PopupResult::Pending;
        for c in s.chars() {
            last = p.handle_key(match c {
                '\n' => KeyPress::plain(Key::Enter),
                '↓' => KeyPress::plain(Key::Down),
                '↑' => KeyPress::plain(Key::Up),
                '⌫' => KeyPress::plain(Key::Backspace),
                c => KeyPress::ch(c),
            });
        }
        last
    }

    #[test]
    fn palette_typing_finds_and_enter_runs() {
        let mut p = Popup::palette();
        assert_eq!(keys(&mut p, "pdf\n"), PopupResult::Run(Cmd::Compile));
        assert_eq!(keys(&mut p, "↓\n"), PopupResult::Run(Cmd::ViewPdf));
        // typing again searches again, from the first one
        assert_eq!(keys(&mut p, "⌫⌫⌫⌫⌫⌫keys\n"), PopupResult::Run(Cmd::KeysSettings));
        // j and k are letters in the palette
        let mut p = Popup::palette();
        keys(&mut p, "jk");
        assert_eq!(p.query.text, "jk");
        assert_eq!(Popup::palette().handle_key(KeyPress::plain(Key::Esc)), PopupResult::Close);
        // nothing found: Enter does nothing
        assert_eq!(keys(&mut Popup::palette(), "zzzz\n"), PopupResult::Pending);
    }

    #[test]
    fn menu_moves_over_the_lines_between_groups() {
        let mut m = Popup::menu(Pos2::ZERO);
        assert_eq!(m.chosen(), Some(Cmd::OpenBook));
        assert_eq!(keys(&mut m, "jj"), PopupResult::Pending);
        assert_eq!(m.chosen(), Some(Cmd::ExportProject), "the line is skipped");
        assert_eq!(keys(&mut m, "kkk"), PopupResult::Pending);
        assert_eq!(m.chosen(), Some(Cmd::CheckUpdates), "up from the first goes to the last");
        assert_eq!(keys(&mut m, "\n"), PopupResult::Run(Cmd::CheckUpdates));
        assert_eq!(keys(&mut m, "q"), PopupResult::Close);
    }
}
