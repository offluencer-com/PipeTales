//! The History page (`Space h`): every saved version of the open file on
//! the left, the chosen version's text on the right.
//!
//! Keys: j / k choose, Enter restores, J / K or Ctrl-d / Ctrl-u scroll the
//! text, gg / G first / last, Esc or q go back. The mouse works too: click a
//! version, double click or the "restore" button restores it.

use std::path::{Path, PathBuf};

use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use crate::history::{self, History, Version};
use crate::project;
use crate::view::theme;
use crate::vim::{Key, KeyPress};

pub enum HistoryEvent {
    Close,
    Restore(Version),
    Message(String),
}

pub struct HistoryView {
    /// The file whose history this is.
    pub path: PathBuf,
    name: String,
    versions: Vec<Version>,
    selected: usize,
    /// Text of the selected version: (object, text).
    preview: Option<(String, String)>,
    /// How far the text is scrolled, in points.
    scroll: f32,
    /// The height of every paragraph of the shown version: guessed at first,
    /// measured once it has been on screen (a long scene is never laid out
    /// whole), and for which width and font size.
    heights: Vec<(f32, bool)>,
    heights_for: (f32, f32),
    /// First row shown in the list.
    first_row: usize,
    pending: String,
    many_devices: bool,
    /// From the last frame, for the mouse.
    rows: Vec<(Rect, usize)>,
    restore_rect: Rect,
    view_height: f32,
}

const LIST_W: f32 = 290.0;
const ROW_H: f32 = 50.0;

impl HistoryView {
    pub fn new(history: &History, book_root: &Path, path: &Path) -> Self {
        let versions = history::rel_path(book_root, path).map(|rel| history.versions(&rel)).unwrap_or_default();
        let many_devices = versions.iter().any(|v| v.device != versions[0].device);
        HistoryView {
            path: path.to_path_buf(),
            name: project::display_name(path, false),
            versions,
            selected: 0,
            preview: None,
            scroll: 0.0,
            heights: Vec::new(),
            heights_for: (0.0, 0.0),
            first_row: 0,
            pending: String::new(),
            many_devices,
            rows: Vec::new(),
            restore_rect: Rect::NOTHING,
            view_height: 600.0,
        }
    }

    fn select(&mut self, i: usize) {
        let i = i.min(self.versions.len().saturating_sub(1));
        if i != self.selected {
            self.selected = i;
            self.scroll = 0.0;
        }
    }

    fn restore(&self) -> Vec<HistoryEvent> {
        match self.versions.get(self.selected) {
            None => Vec::new(),
            Some(_) if self.selected == 0 => vec![HistoryEvent::Message("this is the text you have now".into())],
            Some(v) => vec![HistoryEvent::Restore(v.clone())],
        }
    }

    pub fn handle_key(&mut self, k: KeyPress) -> Vec<HistoryEvent> {
        let half = (self.view_height / 2.0).max(100.0);
        if k.ctrl {
            match k.key {
                Key::Char('d') => self.scroll_by(half),
                Key::Char('u') => self.scroll_by(-half),
                _ => {}
            }
            return Vec::new();
        }
        let c = match k.key {
            Key::Char(c) => c,
            Key::Up => 'k',
            Key::Down => 'j',
            Key::Enter => 'o',
            Key::Esc => 'q',
            Key::PageDown => return self.scroll_then_nothing(half),
            Key::PageUp => return self.scroll_then_nothing(-half),
            _ => return Vec::new(),
        };
        if !self.pending.is_empty() {
            let seq = format!("{}{c}", self.pending);
            self.pending.clear();
            return match seq.as_str() {
                "gg" => {
                    self.select(0);
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        match c {
            'g' => self.pending = c.to_string(),
            'q' => return vec![HistoryEvent::Close],
            'j' => self.select(self.selected + 1),
            'k' => self.select(self.selected.saturating_sub(1)),
            'G' => self.select(usize::MAX),
            'J' => self.scroll_by(60.0),
            'K' => self.scroll_by(-60.0),
            'o' | 'r' => return self.restore(),
            _ => {}
        }
        Vec::new()
    }

    /// True when Space would start a shortcut (nothing half typed).
    pub fn is_idle(&self) -> bool {
        self.pending.is_empty()
    }

    fn scroll_then_nothing(&mut self, dy: f32) -> Vec<HistoryEvent> {
        self.scroll_by(dy);
        Vec::new()
    }

    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).max(0.0);
    }

    /// Mouse wheel: over the list it moves the list, elsewhere the text.
    pub fn wheel(&mut self, pos: Pos2, dy: f32, area: Rect) {
        if pos.x < area.left() + LIST_W {
            let rows = (dy.abs() / ROW_H).ceil() as usize;
            self.first_row = if dy > 0.0 { self.first_row + rows } else { self.first_row.saturating_sub(rows) };
            self.first_row = self.first_row.min(self.versions.len().saturating_sub(1));
        } else {
            self.scroll_by(dy);
        }
    }

    pub fn click(&mut self, pos: Pos2, double: bool) -> Vec<HistoryEvent> {
        if self.restore_rect.contains(pos) {
            return self.restore();
        }
        if let Some(&(_, i)) = self.rows.iter().find(|(r, _)| r.contains(pos)) {
            self.select(i);
            if double {
                return self.restore();
            }
        }
        Vec::new()
    }

    pub fn draw(&mut self, painter: &Painter, history: &History, area: Rect, font_size: f32, text_width: f32) {
        let t = theme::t();
        self.view_height = area.height();
        self.rows.clear();
        self.restore_rect = Rect::NOTHING;
        let now = history::now();

        // the list of versions
        let list = Rect::from_min_size(area.min, vec2(LIST_W.min(area.width() * 0.4), area.height()));
        painter.rect_filled(list, 0.0, t.panel);
        painter.text(pos2(list.left() + 18.0, list.top() + 26.0), Align2::LEFT_CENTER, "History", FontId::proportional(20.0), t.accent);
        painter.with_clip_rect(list).text(pos2(list.left() + 18.0, list.top() + 52.0), Align2::LEFT_CENTER, &self.name, FontId::proportional(13.0), t.faint);
        let hint = "j k  ·  Enter restore  ·  Esc";
        painter.with_clip_rect(list).text(pos2(list.left() + 18.0, list.bottom() - 20.0), Align2::LEFT_CENTER, hint, FontId::proportional(12.0), t.faint);
        let top = list.top() + 74.0;
        let bottom = list.bottom() - 40.0;
        painter.line_segment([pos2(list.left() + 16.0, top - 8.0), pos2(list.right() - 16.0, top - 8.0)], Stroke::new(1.0, t.row));
        let visible = (((bottom - top) / ROW_H).floor() as usize).max(1);
        if self.selected < self.first_row {
            self.first_row = self.selected;
        }
        if self.selected >= self.first_row + visible {
            self.first_row = self.selected + 1 - visible;
        }
        let clip = painter.with_clip_rect(Rect::from_min_max(pos2(list.left(), top), pos2(list.right(), bottom)));
        for (row, i) in (self.first_row..self.versions.len()).take(visible + 1).enumerate() {
            let v = &self.versions[i];
            let r = Rect::from_min_size(pos2(list.left(), top + row as f32 * ROW_H), vec2(list.width(), ROW_H));
            self.rows.push((r, i));
            if i == self.selected {
                clip.rect_filled(r.shrink2(vec2(8.0, 2.0)), 5.0, t.row);
            }
            let color = if i == self.selected { t.text } else { t.text.gamma_multiply(0.85) };
            clip.text(pos2(r.left() + 20.0, r.top() + 16.0), Align2::LEFT_CENTER, history::when(v.time, now), FontId::proportional(15.0), color);
            let mut info = format!("{} words", v.words);
            if let Some(older) = self.versions.get(i + 1) {
                let d = v.words as i64 - older.words as i64;
                if d != 0 {
                    info.push_str(&format!("  {d:+}"));
                }
            }
            if i == 0 {
                info.push_str("  · now");
            }
            if self.many_devices {
                info.push_str(&format!("  · {}", v.device));
            }
            clip.text(pos2(r.left() + 20.0, r.top() + 35.0), Align2::LEFT_CENTER, info, FontId::proportional(12.5), t.faint);
        }

        // the chosen version's text
        let right = Rect::from_min_max(pos2(list.right(), area.top()), area.max);
        let Some(v) = self.versions.get(self.selected).cloned() else {
            let msg = "No versions yet.\n\nA version is saved when you stop writing for 2 minutes,\nopen another file or close the app.";
            let g = painter.layout(msg.into(), FontId::proportional(15.0), t.faint, right.width() - 60.0);
            painter.galley(right.center() - g.size() / 2.0, g, t.faint);
            return;
        };
        if self.preview.as_ref().is_none_or(|(o, _)| *o != v.object) {
            let text = history.read(&v).unwrap_or_else(|e| format!("(this version cannot be read: {e})"));
            self.preview = Some((v.object.clone(), text));
            self.heights.clear();
        }
        let width = text_width.min(right.width() - 80.0).max(120.0);
        let left = right.center().x - width / 2.0;
        let head_y = right.top() + 30.0;
        let head = painter.layout_no_wrap(format!("{}  ·  {} words", history::when(v.time, now), v.words), FontId::proportional(14.0), t.faint);
        let head_w = head.size().x;
        painter.galley(pos2(left, head_y - head.size().y / 2.0), head, t.faint);
        let mut text_top = right.top() + 62.0;
        if self.selected > 0 {
            let label = painter.layout_no_wrap("restore this version".into(), FontId::proportional(13.5), t.accent);
            let size = label.size() + vec2(24.0, 14.0);
            // beside the time when there is room, else under it
            let fits = head_w + 20.0 + size.x <= width;
            let b = if fits {
                Rect::from_min_size(pos2(left + width - size.x, head_y - 15.0), size)
            } else {
                text_top += 40.0;
                Rect::from_min_size(pos2(left, head_y + 18.0), size)
            };
            let hot = painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| b.contains(p));
            painter.rect(b, 5.0, if hot { t.row } else { t.bg }, Stroke::new(1.0, t.row), eframe::egui::StrokeKind::Inside);
            painter.galley(b.min + vec2(12.0, 7.0), label, t.accent);
            self.restore_rect = b;
        }
        painter.line_segment([pos2(left, text_top - 10.0), pos2(left + width, text_top - 10.0)], Stroke::new(1.0, t.row));
        let text = self.preview.as_ref().map(|(_, s)| s.as_str()).unwrap_or_default();
        let font = FontId::proportional(font_size);
        let row_h = painter.ctx().fonts_mut(|f| f.row_height(&font));
        if self.heights_for != (width, font_size) || self.heights.len() != text.split('\n').count() {
            self.heights_for = (width, font_size);
            // a guess from the length: about half the font size per letter
            let per_row = (width / (font_size * 0.47)).max(1.0);
            self.heights = text.split('\n').map(|p| ((p.chars().count() as f32 / per_row).ceil().max(1.0) * row_h, false)).collect();
        }
        // (the bottom 50 points stay free for the word counter)
        let bottom = right.bottom() - 50.0;
        let view_h = bottom - text_top;
        let total: f32 = self.heights.iter().map(|h| h.0).sum();
        self.scroll = self.scroll.min((total - view_h + 20.0).max(0.0));
        let clip = painter.with_clip_rect(Rect::from_min_max(pos2(right.left(), text_top), pos2(right.right(), bottom)));
        // only the paragraphs on screen are laid out and drawn
        let mut y = text_top - self.scroll;
        for (i, para) in text.split('\n').enumerate() {
            if y > bottom {
                break;
            }
            let (h, exact) = self.heights[i];
            if !exact && y + h < text_top - view_h || exact && y + h < text_top {
                y += h;
                continue;
            }
            let galley = painter.layout(para.to_string(), font.clone(), t.text, width);
            let h = galley.size().y.max(row_h);
            self.heights[i] = (h, true);
            if y + h >= text_top {
                clip.galley(pos2(left, y), galley, t.text);
            }
            y += h;
        }
    }
}
