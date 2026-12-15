//! A one-line text field: used for names in the tree, the daily goal and
//! the book folder. Drawn by whoever owns it.

use eframe::egui::{Align2, FontId, Painter, Pos2, Rect, pos2, vec2};

use crate::buffer::{byte_idx, char_len};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

pub enum InputResult {
    Pending,
    Done(String),
    Cancel,
}

pub struct LineInput {
    pub label: String,
    pub text: String,
    /// Cursor position in characters.
    cursor: usize,
}

impl LineInput {
    pub fn new(label: &str, initial: &str) -> Self {
        LineInput { label: label.to_string(), text: initial.to_string(), cursor: char_len(initial) }
    }

    pub fn handle(&mut self, k: KeyPress) -> InputResult {
        if k.ctrl {
            match k.key {
                Key::Char('u') => {
                    let at = byte_idx(&self.text, self.cursor);
                    self.text.replace_range(..at, "");
                    self.cursor = 0;
                }
                Key::Char('w') | Key::Backspace => {
                    let chars: Vec<char> = self.text.chars().collect();
                    let mut s = self.cursor;
                    while s > 0 && chars[s - 1] == ' ' {
                        s -= 1;
                    }
                    while s > 0 && chars[s - 1] != ' ' && chars[s - 1] != '/' {
                        s -= 1;
                    }
                    let (a, b) = (byte_idx(&self.text, s), byte_idx(&self.text, self.cursor));
                    self.text.replace_range(a..b, "");
                    self.cursor = s;
                }
                Key::Char('[') | Key::Char('c') => return InputResult::Cancel,
                _ => {}
            }
            return InputResult::Pending;
        }
        match k.key {
            Key::Esc => return InputResult::Cancel,
            Key::Enter => return InputResult::Done(self.text.clone()),
            Key::Char(c) => {
                let at = byte_idx(&self.text, self.cursor);
                self.text.insert(at, c);
                self.cursor += 1;
            }
            Key::Backspace if self.cursor > 0 => {
                let (a, b) = (byte_idx(&self.text, self.cursor - 1), byte_idx(&self.text, self.cursor));
                self.text.replace_range(a..b, "");
                self.cursor -= 1;
            }
            Key::Delete if self.cursor < char_len(&self.text) => {
                let (a, b) = (byte_idx(&self.text, self.cursor), byte_idx(&self.text, self.cursor + 1));
                self.text.replace_range(a..b, "");
            }
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(char_len(&self.text)),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = char_len(&self.text),
            _ => {}
        }
        InputResult::Pending
    }

    pub fn paste(&mut self, s: &str) {
        let line = s.lines().next().unwrap_or("");
        let at = byte_idx(&self.text, self.cursor);
        self.text.insert_str(at, line);
        self.cursor += char_len(line);
    }

    /// Draws "label text|" starting at `pos` (left-center anchor). Returns its rect.
    pub fn draw(&self, painter: &Painter, pos: Pos2, size: f32) -> Rect {
        let font = FontId::proportional(size);
        let label = painter.text(pos, Align2::LEFT_CENTER, &self.label, font.clone(), theme::t().faint);
        let tpos = pos2(label.right() + size * 0.4, pos.y);
        let rect = painter.text(tpos, Align2::LEFT_CENTER, &self.text, font.clone(), theme::t().text);
        let before: String = self.text.chars().take(self.cursor).collect();
        let w = painter.ctx().fonts_mut(|f| f.layout_no_wrap(before, font, theme::t().text).size().x);
        let x = tpos.x + w;
        painter.rect_filled(Rect::from_center_size(pos2(x + 1.0, pos.y), vec2(2.0, size * 1.1)), 0.0, theme::t().accent);
        label.union(rect)
    }

    /// Draws inside `rect` (left-center), moved left when the text is too
    /// long, so the cursor always shows.
    pub fn draw_in(&self, painter: &Painter, rect: Rect, size: f32) {
        let font = FontId::proportional(size);
        let width = |s: String| painter.ctx().fonts_mut(|f| f.layout_no_wrap(s, font.clone(), theme::t().text).size().x);
        let before: String = self.text.chars().take(self.cursor).collect();
        let caret = width(self.label.clone()) + size * 0.4 + width(before) + 4.0;
        let shift = (caret - rect.width()).max(0.0);
        self.draw(&painter.with_clip_rect(rect), pos2(rect.left() - shift, rect.center().y), size);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(initial: &str, keys: &[KeyPress]) -> (String, bool) {
        let mut i = LineInput::new("x", initial);
        for &k in keys {
            match i.handle(k) {
                InputResult::Done(s) => return (s, true),
                InputResult::Cancel => return (i.text, false),
                InputResult::Pending => {}
            }
        }
        (i.text, false)
    }

    #[test]
    fn editing_a_name() {
        let k = KeyPress::ch;
        let p = KeyPress::plain;
        assert_eq!(typed("", &[k('Š'), k('u'), k('m'), k('a'), p(Key::Enter)]), ("Šuma".into(), true));
        assert_eq!(typed("Šuma", &[p(Key::Backspace), p(Key::Home), k('X'), p(Key::Enter)]), ("XŠum".into(), true));
        assert_eq!(typed("ab cd", &[KeyPress::ctrl('w'), p(Key::Enter)]), ("ab ".into(), true));
        assert_eq!(typed("abc", &[p(Key::Esc)]), ("abc".into(), false));
        assert_eq!(typed("abc", &[p(Key::Left), p(Key::Delete), p(Key::Enter)]), ("ab".into(), true));
    }
}
