//! Making or changing your own colour theme (Settings › Page › Theme ›
//! New theme… or edit). A theme is four colours: background, tree, text and
//! accent. Each is picked on a colour wheel (hue around, saturation from the
//! middle out) with three sliders under it (hue, saturation, brightness), or
//! typed as #rrggbb. The whole app shows the theme while you make it.
//!
//! Keys: `j`/`k` choose the colour, `h`/`l` hue, `H`/`L` saturation,
//! `-`/`+` brightness, `#` type the colour, `n` rename, `Enter` save,
//! `Esc` cancel, `d` delete (twice).

use std::f32::consts::TAU;

use eframe::egui::{
    Align2, Color32, FontId, Mesh, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, ecolor::HsvaGamma, pos2, vec2,
};

use crate::input::{InputResult, LineInput};
use crate::themes::{self, PARTS};
use crate::view::theme::{self, Theme};
use crate::vim::{Key, KeyPress};

#[derive(Debug, PartialEq)]
pub enum EditorResult {
    Nothing,
    /// The colours changed: show them.
    Changed,
    Save,
    Cancel,
    Delete,
    Message(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Drag {
    Wheel,
    /// One of the sliders: 0 hue, 1 saturation, 2 brightness.
    Bar(usize),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Name,
    Part(usize),
    Hex(usize),
    Save,
    Cancel,
    Delete,
}

pub struct ThemeEditor {
    /// The theme's name before editing; None for a new theme.
    pub old: Option<String>,
    name: LineInput,
    typing_name: bool,
    pub colors: [Color32; 4],
    /// Which of the four colours the wheel changes.
    part: usize,
    /// Hue, saturation, brightness (0..1) of that colour. Kept apart from
    /// the colour, so the hue stays put while the colour is grey.
    hsv: [f32; 3],
    hex: Option<LineInput>,
    drag: Option<Drag>,
    confirm_delete: bool,
    // where things were drawn, for the mouse
    wheel: (Pos2, f32),
    bars: [Rect; 3],
    hits: Vec<(Rect, Hit)>,
}

impl ThemeEditor {
    pub fn new(old: Option<String>, colors: [Color32; 4]) -> ThemeEditor {
        let name = old.clone().unwrap_or_default();
        let mut e = ThemeEditor {
            typing_name: old.is_none(), // a new theme starts with its name
            old,
            name: LineInput::new("", &name),
            colors,
            part: 0,
            hsv: [0.0; 3],
            hex: None,
            drag: None,
            confirm_delete: false,
            wheel: (Pos2::ZERO, 0.0),
            bars: [Rect::NOTHING; 3],
            hits: Vec::new(),
        };
        e.pick(0);
        e
    }

    pub fn name(&self) -> &str {
        self.name.text.trim()
    }

    pub fn theme(&self) -> Theme {
        let [bg, panel, text, accent] = self.colors;
        theme::derive(bg, panel, text, accent)
    }

    /// True while a name or a colour is being typed (Space is a letter then).
    pub fn typing(&self) -> bool {
        self.typing_name || self.hex.is_some()
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(h) = self.hex.as_mut() {
            h.paste(text);
        } else if self.typing_name {
            self.name.paste(text);
        }
    }

    fn pick(&mut self, part: usize) {
        let keep_hue = self.hsv[0];
        self.part = part;
        let c = HsvaGamma::from(self.colors[part]);
        self.hsv = [if c.s < 0.01 || c.v < 0.01 { keep_hue } else { c.h }, c.s, c.v];
        self.hex = None;
    }

    fn set_hsv(&mut self, hsv: [f32; 3]) -> EditorResult {
        self.hsv = [hsv[0].rem_euclid(1.0), hsv[1].clamp(0.0, 1.0), hsv[2].clamp(0.0, 1.0)];
        let c: Color32 = HsvaGamma { h: self.hsv[0], s: self.hsv[1], v: self.hsv[2], a: 1.0 }.into();
        if c == self.colors[self.part] {
            return EditorResult::Nothing;
        }
        self.colors[self.part] = c;
        EditorResult::Changed
    }

    pub fn handle_key(&mut self, k: KeyPress) -> EditorResult {
        if self.typing_name {
            if let InputResult::Done(_) | InputResult::Cancel = self.name.handle(k) {
                self.typing_name = false;
            }
            return EditorResult::Nothing;
        }
        if let Some(h) = self.hex.as_mut() {
            return match h.handle(k) {
                InputResult::Pending => EditorResult::Nothing,
                InputResult::Cancel => {
                    self.hex = None;
                    EditorResult::Nothing
                }
                InputResult::Done(text) => {
                    self.hex = None;
                    match themes::parse_hex(&text) {
                        Some(c) => {
                            self.colors[self.part] = c;
                            self.pick(self.part);
                            EditorResult::Changed
                        }
                        None => EditorResult::Message("write a colour like #1d1d20".into()),
                    }
                }
            };
        }
        if k.ctrl {
            return EditorResult::Nothing;
        }
        if !matches!(k.key, Key::Char('d') | Key::Delete) {
            self.confirm_delete = false;
        }
        let [h, s, v] = self.hsv;
        match k.key {
            Key::Esc | Key::Char('q') => EditorResult::Cancel,
            Key::Enter | Key::Char('s') => EditorResult::Save,
            Key::Char('j') | Key::Down | Key::Tab => {
                self.pick((self.part + 1) % 4);
                EditorResult::Nothing
            }
            Key::Char('k') | Key::Up => {
                self.pick((self.part + 3) % 4);
                EditorResult::Nothing
            }
            Key::Char('h') | Key::Left => self.set_hsv([h - 1.0 / 120.0, s, v]),
            Key::Char('l') | Key::Right => self.set_hsv([h + 1.0 / 120.0, s, v]),
            Key::Char('H') => self.set_hsv([h, s - 0.02, v]),
            Key::Char('L') => self.set_hsv([h, s + 0.02, v]),
            Key::Char('-') => self.set_hsv([h, s, v - 0.02]),
            Key::Char('+' | '=') => self.set_hsv([h, s, v + 0.02]),
            Key::Char('n') => {
                self.typing_name = true;
                EditorResult::Nothing
            }
            Key::Char('#') => {
                self.hex = Some(LineInput::new("", &themes::hex(self.colors[self.part])));
                EditorResult::Nothing
            }
            Key::Char('d') | Key::Delete => self.delete(),
            _ => EditorResult::Nothing,
        }
    }

    /// Delete asks once more first (only a saved theme can be deleted).
    fn delete(&mut self) -> EditorResult {
        let Some(old) = &self.old else { return EditorResult::Cancel };
        if self.confirm_delete {
            return EditorResult::Delete;
        }
        self.confirm_delete = true;
        EditorResult::Message(format!("delete the theme “{old}”? Press d (or click Delete) again"))
    }

    pub fn click(&mut self, pos: Pos2) -> EditorResult {
        let hit = self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, h)| *h);
        if hit != Some(Hit::Name) {
            self.typing_name = false;
        }
        if !matches!(hit, Some(Hit::Hex(_))) {
            self.hex = None;
        }
        if hit != Some(Hit::Delete) {
            self.confirm_delete = false;
        }
        match hit {
            None => EditorResult::Nothing,
            Some(Hit::Name) => {
                self.typing_name = true;
                EditorResult::Nothing
            }
            Some(Hit::Part(i)) => {
                self.pick(i);
                EditorResult::Nothing
            }
            Some(Hit::Hex(i)) => {
                if self.hex.is_none() {
                    self.pick(i);
                    self.hex = Some(LineInput::new("", &themes::hex(self.colors[i])));
                }
                EditorResult::Nothing
            }
            Some(Hit::Save) => EditorResult::Save,
            Some(Hit::Cancel) => EditorResult::Cancel,
            Some(Hit::Delete) => self.delete(),
        }
    }

    /// The mouse held down on the wheel or a slider: the colour follows it.
    pub fn pointer(&mut self, pos: Pos2, pressed: bool, down: bool) -> EditorResult {
        if pressed {
            let (c, r) = self.wheel;
            self.drag = if c.distance(pos) <= r + 4.0 {
                Some(Drag::Wheel)
            } else {
                self.bars.iter().position(|b| b.expand2(vec2(6.0, 8.0)).contains(pos)).map(Drag::Bar)
            };
        }
        if !down {
            self.drag = None;
            return EditorResult::Nothing;
        }
        let [h, s, v] = self.hsv;
        match self.drag {
            None => EditorResult::Nothing,
            Some(Drag::Wheel) => {
                let (c, r) = self.wheel;
                let d = pos - c;
                let hue = (-d.y).atan2(d.x) / TAU;
                self.set_hsv([hue, (d.length() / r).min(1.0), v])
            }
            Some(Drag::Bar(i)) => {
                let b = self.bars[i];
                let k = ((pos.x - b.left()) / b.width()).clamp(0.0, 1.0);
                let mut hsv = [h, s, v];
                hsv[i] = if i == 0 { k.min(0.9999) } else { k };
                self.set_hsv(hsv)
            }
        }
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    /// Draws the editor from `top`, between `left` and `right`; returns the
    /// bottom of what was drawn.
    pub fn draw(&mut self, p: &Painter, left: f32, right: f32, top: f32, hover: Option<Pos2>) -> f32 {
        let t = theme::t();
        self.hits.clear();
        let font = FontId::proportional(15.0);
        let hot = |r: Rect| hover.is_some_and(|h| r.contains(h));
        let width = right - left;

        // title and name
        let title = if self.old.is_some() { "Edit theme" } else { "New theme" };
        p.text(pos2(left, top + 14.0), Align2::LEFT_CENTER, title, FontId::proportional(13.0), t.faint);
        let name_y = top + 46.0;
        p.text(pos2(left, name_y), Align2::LEFT_CENTER, "Name", font.clone(), t.text);
        let field = Rect::from_min_max(pos2(left + 90.0, name_y - 15.0), pos2(left + 90.0 + (width - 90.0).min(300.0), name_y + 15.0));
        let border = if self.typing_name { t.accent } else if hot(field) { t.faint } else { t.row.gamma_multiply(1.6) };
        p.rect(field, 5.0, t.panel, Stroke::new(1.0, border), StrokeKind::Inside);
        let inner = field.shrink2(vec2(10.0, 0.0));
        if self.typing_name {
            self.name.draw_in(&p.with_clip_rect(inner), inner, 14.5);
        } else if self.name().is_empty() {
            p.text(pos2(inner.left(), name_y), Align2::LEFT_CENTER, "click to name it", FontId::proportional(14.5), t.faint);
        } else {
            p.with_clip_rect(inner).text(pos2(inner.left(), name_y), Align2::LEFT_CENTER, self.name(), FontId::proportional(14.5), t.text);
        }
        self.hits.push((field, Hit::Name));

        // the four colours on the left, the wheel and sliders on the right
        let col_w = ((width - 30.0) / 2.0).max(150.0);
        let y0 = name_y + 34.0;
        for i in 0..4 {
            let row = Rect::from_min_size(pos2(left - 10.0, y0 + i as f32 * 46.0), vec2(col_w + 10.0, 40.0));
            if i == self.part {
                p.rect_filled(row, 6.0, t.row);
            } else if hot(row) {
                p.rect_filled(row, 6.0, t.row.gamma_multiply(0.5));
            }
            let swatch = Rect::from_center_size(pos2(left + 13.0, row.center().y), vec2(26.0, 26.0));
            p.rect(swatch, 5.0, self.colors[i], Stroke::new(1.0, t.faint), StrokeKind::Outside);
            p.text(pos2(left + 38.0, row.center().y), Align2::LEFT_CENTER, PARTS[i], font.clone(), t.text);
            self.hits.push((row, Hit::Part(i)));
            // the colour as text; a click types it
            let hex_r = Rect::from_min_max(pos2(row.right() - 92.0, row.top() + 7.0), pos2(row.right() - 8.0, row.bottom() - 7.0));
            match self.hex.as_ref().filter(|_| i == self.part) {
                Some(input) => {
                    p.rect(hex_r, 4.0, t.panel, Stroke::new(1.0, t.accent), StrokeKind::Inside);
                    let r = hex_r.shrink2(vec2(7.0, 0.0));
                    input.draw_in(&p.with_clip_rect(r), r, 13.5);
                }
                None => {
                    if hot(hex_r) {
                        p.rect(hex_r, 4.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.6)), StrokeKind::Inside);
                    }
                    p.text(pos2(hex_r.right() - 7.0, hex_r.center().y), Align2::RIGHT_CENTER, themes::hex(self.colors[i]), FontId::proportional(13.5), t.faint);
                }
            }
            self.hits.push((hex_r, Hit::Hex(i)));
        }

        // buttons under the colours
        let by = y0 + 4.0 * 46.0 + 22.0;
        let mut x = left;
        let delete_text = if self.confirm_delete { "Really delete?" } else { "Delete" };
        let mut buttons = vec![("Save theme", Hit::Save, true), ("Cancel", Hit::Cancel, false)];
        if self.old.is_some() {
            buttons.push((delete_text, Hit::Delete, false));
        }
        for (text, hit, main) in buttons {
            let g = p.layout_no_wrap(text.to_string(), FontId::proportional(14.0), t.accent);
            let r = Rect::from_min_size(pos2(x, by - 15.0), vec2(g.size().x + 26.0, 30.0));
            let fill = if main { t.accent.gamma_multiply(if hot(r) { 0.32 } else { 0.22 }) } else if hot(r) { t.row } else { t.bg };
            p.rect(r, 5.0, fill, Stroke::new(1.0, if main { t.accent } else { t.row.gamma_multiply(1.6) }), StrokeKind::Inside);
            let color = if hit == Hit::Delete && self.confirm_delete { t.accent } else if main { t.text } else { t.accent };
            p.galley(pos2(r.left() + 13.0, by - g.size().y / 2.0), g, color);
            self.hits.push((r, hit));
            x = r.right() + 10.0;
        }

        // the wheel
        let cx = left + col_w + 30.0;
        let cw = right - cx;
        let radius = (cw.min(200.0) / 2.0 - 4.0).max(40.0);
        let center = pos2(cx + cw.min(200.0) / 2.0, y0 + radius);
        let [h, s, v] = self.hsv;
        wheel(p, center, radius, v);
        let angle = h * TAU;
        let at = center + vec2(angle.cos(), -angle.sin()) * s * radius;
        p.circle(at, 7.0, self.colors[self.part], Stroke::new(2.0, if v > 0.6 { Color32::BLACK } else { Color32::WHITE }));
        self.wheel = (center, radius);

        // the three sliders
        let mut y = center.y + radius + 26.0;
        let names = ["Hue", "Saturation", "Brightness"];
        for (i, name) in names.iter().enumerate() {
            p.text(pos2(cx, y), Align2::LEFT_CENTER, *name, FontId::proportional(13.5), t.faint);
            let bar = Rect::from_min_max(pos2(cx + 86.0, y - 6.0), pos2(right, y + 6.0));
            let stops: Vec<Color32> = match i {
                0 => (0..=12).map(|k| HsvaGamma { h: k as f32 / 12.0, s: 1.0, v: 1.0, a: 1.0 }.into()).collect(),
                1 => vec![HsvaGamma { h, s: 0.0, v, a: 1.0 }.into(), HsvaGamma { h, s: 1.0, v, a: 1.0 }.into()],
                _ => vec![Color32::BLACK, HsvaGamma { h, s, v: 1.0, a: 1.0 }.into()],
            };
            gradient(p, bar, &stops);
            p.rect_stroke(bar, 3.0, Stroke::new(1.0, t.row.gamma_multiply(1.6)), StrokeKind::Outside);
            let kx = bar.left() + self.hsv[i] * bar.width();
            p.rect(Rect::from_center_size(pos2(kx, y), vec2(6.0, 20.0)), 2.0, t.text, Stroke::new(1.0, t.bg), StrokeKind::Outside);
            self.bars[i] = bar;
            y += 34.0;
        }
        (by + 24.0).max(y)
    }
}

/// A colour wheel: hue around, from grey in the middle to full colour at the edge.
fn wheel(p: &Painter, c: Pos2, r: f32, v: f32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(c, HsvaGamma { h: 0.0, s: 0.0, v, a: 1.0 }.into());
    let n = 96;
    for i in 0..=n {
        let h = i as f32 / n as f32;
        let a = h * TAU;
        mesh.colored_vertex(c + vec2(a.cos(), -a.sin()) * r, HsvaGamma { h, s: 1.0, v, a: 1.0 }.into());
    }
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 2 + i);
    }
    p.add(Shape::mesh(mesh));
}

/// A bar going through the colours, left to right.
fn gradient(p: &Painter, r: Rect, stops: &[Color32]) {
    let mut mesh = Mesh::default();
    let n = stops.len().max(2) - 1;
    for (i, c) in stops.iter().enumerate() {
        let x = r.left() + r.width() * i as f32 / n as f32;
        mesh.colored_vertex(pos2(x, r.top()), *c);
        mesh.colored_vertex(pos2(x, r.bottom()), *c);
    }
    for i in 0..n as u32 {
        let k = i * 2;
        mesh.add_triangle(k, k + 1, k + 2);
        mesh.add_triangle(k + 1, k + 3, k + 2);
    }
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::theme::THEMES;

    fn colors() -> [Color32; 4] {
        let t = THEMES[0];
        [t.bg, t.panel, t.text, t.accent]
    }

    #[test]
    fn keys_change_the_chosen_colour() {
        let mut e = ThemeEditor::new(None, colors());
        assert!(e.typing(), "a new theme starts by typing its name");
        for c in "Noć".chars() {
            e.handle_key(KeyPress::ch(c));
        }
        e.handle_key(KeyPress::plain(Key::Enter));
        assert_eq!((e.name(), e.typing()), ("Noć", false));
        e.handle_key(KeyPress::ch('j'));
        e.handle_key(KeyPress::ch('j')); // Text
        let before = e.colors[2];
        assert_eq!(e.handle_key(KeyPress::ch('-')), EditorResult::Changed);
        assert!(theme::luminance(e.colors[2]) < theme::luminance(before), "darker");
        assert_eq!(e.colors[0], colors()[0], "only the chosen colour changes");
        // typed as #rrggbb
        e.handle_key(KeyPress::ch('#'));
        e.handle_key(KeyPress::ctrl('u'));
        for c in "#ff8000".chars() {
            e.handle_key(KeyPress::ch(c));
        }
        assert_eq!(e.handle_key(KeyPress::plain(Key::Enter)), EditorResult::Changed);
        assert_eq!(e.colors[2], Color32::from_rgb(255, 128, 0));
        assert_eq!(e.handle_key(KeyPress::plain(Key::Enter)), EditorResult::Save);
        // a new theme has nothing to delete: d is cancel
        assert_eq!(e.handle_key(KeyPress::ch('d')), EditorResult::Cancel);
    }

    #[test]
    fn delete_asks_first_and_grey_keeps_its_hue() {
        let mut e = ThemeEditor::new(Some("Moja".into()), colors());
        assert!(!e.typing());
        assert!(matches!(e.handle_key(KeyPress::ch('d')), EditorResult::Message(_)));
        assert_eq!(e.handle_key(KeyPress::ch('d')), EditorResult::Delete);
        // saturation to 0 and back: the hue is still there
        e.pick(3);
        let hue = e.hsv[0];
        for _ in 0..60 {
            e.handle_key(KeyPress::ch('H'));
        }
        assert_eq!(e.hsv[1], 0.0);
        for _ in 0..20 {
            e.handle_key(KeyPress::ch('L'));
        }
        assert!((e.hsv[0] - hue).abs() < 0.001);
    }

    #[test]
    fn dragging_on_the_wheel_and_sliders() {
        let mut e = ThemeEditor::new(Some("Moja".into()), colors());
        e.wheel = (pos2(100.0, 100.0), 50.0);
        e.bars = [Rect::from_min_size(pos2(0.0, 200.0), vec2(100.0, 12.0)); 3];
        e.bars[2] = Rect::from_min_size(pos2(0.0, 300.0), vec2(100.0, 12.0));
        // right edge of the wheel = red, full colour
        assert_eq!(e.pointer(pos2(150.0, 100.0), true, true), EditorResult::Changed);
        assert!(e.hsv[0] < 0.01 && e.hsv[1] > 0.99);
        // dragging goes on outside the wheel, and stops when let go
        e.pointer(pos2(100.0, 0.0), false, true);
        assert!((e.hsv[0] - 0.25).abs() < 0.01, "straight up is a quarter round");
        e.pointer(pos2(0.0, 0.0), false, false);
        assert_eq!(e.pointer(pos2(150.0, 100.0), false, true), EditorResult::Nothing, "not pressed again: no drag");
        // brightness slider, all the way left = black
        e.pointer(pos2(0.0, 306.0), true, true);
        assert_eq!(e.colors[0], Color32::BLACK);
    }
}
