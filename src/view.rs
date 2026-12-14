//! Drawing the text: one centered column, the cursor line always in the
//! middle of the window (typewriter scrolling), no menus, no bars.
//!
//! Only the paragraphs that fit on screen are laid out and drawn, starting
//! from the cursor's paragraph and going up and down until the window edge.
//! That keeps every frame fast no matter how long the chapter is.
//!
//! Pictures: a line `![portrait](path)`, `![banner](path)` or `![](path)` is
//! drawn as the picture, except when the cursor is on it, then you see and
//! edit the text of the line.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, FontId, Galley, Painter, Pos2, Rect, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Vec2, epaint::text::LayoutJob, pos2, text::CCursor, vec2,
};

use crate::buffer::{Buffer, Pos};
use crate::compile::parse_image;
use crate::vim::{Mode, Rows};

/// Colours of the app. The current theme is one number, read with `t()`;
/// changing it costs nothing, and egui notices the new colours by itself.
pub mod theme {
    use eframe::egui::Color32;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub struct Theme {
        pub name: &'static str,
        pub bg: Color32,
        pub panel: Color32,
        pub text: Color32,
        pub faint: Color32,
        pub accent: Color32,
        pub selection: Color32,
        pub green: Color32,
        pub row: Color32,
        pub dark: bool,
    }

    const fn rgb(hex: u32) -> Color32 {
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    pub const THEMES: [Theme; 4] = [
        Theme {
            name: "Dark",
            bg: rgb(0x161618),
            panel: rgb(0x1d1d20),
            text: rgb(0xd9d3c7),
            faint: rgb(0x6c6862),
            accent: rgb(0xc9a86a),
            selection: rgb(0x3b3945),
            green: rgb(0x39d353),
            row: rgb(0x2a292e),
            dark: true,
        },
        Theme {
            name: "Wood",
            bg: rgb(0x221810),
            panel: rgb(0x2b1f15),
            text: rgb(0xe6d6bd),
            faint: rgb(0x8a735b),
            accent: rgb(0xd9a55c),
            selection: rgb(0x4c3726),
            green: rgb(0x8fce5a),
            row: rgb(0x3a2a1d),
            dark: true,
        },
        Theme {
            name: "Forest",
            bg: rgb(0x111c16),
            panel: rgb(0x17241c),
            text: rgb(0xd5ddcf),
            faint: rgb(0x6c8172),
            accent: rgb(0xcdb470),
            selection: rgb(0x2a4133),
            green: rgb(0x5fd77a),
            row: rgb(0x213328),
            dark: true,
        },
        Theme {
            name: "Paper",
            bg: rgb(0xf3eee3),
            panel: rgb(0xe9e2d4),
            text: rgb(0x2b2620),
            faint: rgb(0x8f8678),
            accent: rgb(0x8c5a24),
            selection: rgb(0xd8ccb4),
            green: rgb(0x2f8a3c),
            row: rgb(0xddd3c1),
            dark: false,
        },
    ];

    static CURRENT: AtomicUsize = AtomicUsize::new(0);

    /// The theme in use.
    pub fn t() -> &'static Theme {
        &THEMES[CURRENT.load(Ordering::Relaxed)]
    }

    pub fn set(index: usize) {
        CURRENT.store(index.min(THEMES.len() - 1), Ordering::Relaxed);
    }
}

/// How the text is laid out this frame. Implements `Rows` for the Vim keys.
pub struct TextLayout {
    pub ctx: egui::Context,
    /// Width of the text column.
    pub width: f32,
    pub font_size: f32,
    /// Line height as a multiple of the font size.
    pub spacing: f32,
    /// First-line indent for paragraphs (scenes).
    pub indent: bool,
    /// Highlight "Key:" at the start of lines (character / location sheets).
    pub fields: bool,
    /// Height of the visible area, for Ctrl-d / Ctrl-u.
    pub view_height: f32,
}

impl TextLayout {
    pub fn line_height(&self) -> f32 {
        (self.font_size * self.spacing).round()
    }

    /// Lays out one paragraph (egui caches the result between frames).
    pub fn galley(&self, text: &str) -> Arc<Galley> {
        let size = self.font_size;
        let spacing = self.spacing;
        let mut job = LayoutJob::default();
        job.wrap.max_width = self.width;
        let fmt = |size: f32, color: Color32| egui::TextFormat {
            font_id: FontId::proportional(size),
            color,
            line_height: Some((size * spacing).round()),
            ..Default::default()
        };
        let hashes = text.chars().take_while(|&c| c == '#').count();
        if (1..=3).contains(&hashes) && text[hashes..].starts_with(' ') {
            let big = match hashes {
                1 => size * 1.6,
                2 => size * 1.25,
                _ => size * 1.1,
            };
            job.append(&text[..hashes + 1], 0.0, fmt(big, theme::t().faint));
            job.append(&text[hashes + 1..], 0.0, fmt(big, theme::t().accent));
        } else if self.fields
            && let Some(colon) = field_key_len(text)
        {
            job.append(&text[..colon], 0.0, fmt(size, theme::t().accent));
            job.append(&text[colon..], 0.0, fmt(size, theme::t().text));
        } else {
            let indent = if self.indent && !text.is_empty() { size * 1.5 } else { 0.0 };
            job.append(text, indent, fmt(size, theme::t().text));
        }
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }

    fn cc(col: usize) -> CCursor {
        CCursor { index: col.into(), prefer_next_row: true }
    }

    /// Which screen row of the galley holds `col`, and where that row starts.
    fn row_of(g: &Galley, col: usize) -> (usize, usize) {
        let mut start = 0;
        for (i, row) in g.rows.iter().enumerate() {
            let n: usize = row.char_count_including_newline().into();
            if col < start + n || i + 1 == g.rows.len() {
                return (i, start);
            }
            start += n;
        }
        (0, 0)
    }

    fn col_in_row(g: &Galley, row: usize, x: f32) -> usize {
        if row >= g.rows.len() {
            return 0;
        }
        let start: usize = g.rows[..row].iter().map(|r| usize::from(r.char_count_including_newline())).sum();
        let r = &g.rows[row];
        let c: usize = r.char_at(x - r.pos.x).into();
        start + c
    }
}

/// Length in bytes of "Role:" at the start of a sheet line, if there is one.
fn field_key_len(text: &str) -> Option<usize> {
    let colon = text.find(':')?;
    let key = &text[..colon];
    (colon > 0 && key.chars().count() <= 24 && key.chars().next()?.is_uppercase() && !key.contains("  ")).then_some(colon + 1)
}

impl Rows for TextLayout {
    fn row_up(&mut self, buf: &Buffer, line: usize, col: usize, x: f32) -> Option<usize> {
        let g = self.galley(buf.line(line));
        let (row, _) = Self::row_of(&g, col);
        (row > 0).then(|| Self::col_in_row(&g, row - 1, x))
    }
    fn row_down(&mut self, buf: &Buffer, line: usize, col: usize, x: f32) -> Option<usize> {
        let g = self.galley(buf.line(line));
        let (row, _) = Self::row_of(&g, col);
        (row + 1 < g.rows.len()).then(|| Self::col_in_row(&g, row + 1, x))
    }
    fn first_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize {
        let g = self.galley(buf.line(line));
        Self::col_in_row(&g, 0, x)
    }
    fn last_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize {
        let g = self.galley(buf.line(line));
        Self::col_in_row(&g, g.rows.len().saturating_sub(1), x)
    }
    fn x_of(&mut self, buf: &Buffer, line: usize, col: usize) -> f32 {
        let g = self.galley(buf.line(line));
        g.pos_from_cursor(Self::cc(col)).min.x
    }
    fn row_start(&mut self, buf: &Buffer, line: usize, col: usize) -> usize {
        let g = self.galley(buf.line(line));
        Self::row_of(&g, col).1
    }
    fn row_end(&mut self, buf: &Buffer, line: usize, col: usize) -> usize {
        let g = self.galley(buf.line(line));
        let (row, start) = Self::row_of(&g, col);
        let Some(r) = g.rows.get(row) else { return 0 };
        let n: usize = r.char_count_excluding_newline().into();
        (start + n).saturating_sub(1)
    }
    fn half_page(&self) -> usize {
        ((self.view_height / self.line_height()) / 2.0).max(1.0) as usize
    }
}

// ----------------------------------------------------------------------
// Pictures
// ----------------------------------------------------------------------

enum Picture {
    Loading,
    Ready(TextureHandle),
    Failed,
}

/// Loads pictures in a background thread so the window never freezes.
pub struct Pictures {
    items: HashMap<PathBuf, Picture>,
    tx: Sender<(PathBuf, Option<ColorImage>)>,
    rx: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl Default for Pictures {
    fn default() -> Self {
        let (tx, rx) = channel();
        Pictures { items: HashMap::new(), tx, rx }
    }
}

impl Pictures {
    /// Takes finished pictures from the loader thread.
    pub fn receive(&mut self, ctx: &egui::Context) {
        while let Ok((path, img)) = self.rx.try_recv() {
            let pic = match img {
                Some(img) => Picture::Ready(ctx.load_texture(path.to_string_lossy(), img, TextureOptions::LINEAR)),
                None => Picture::Failed,
            };
            self.items.insert(path, pic);
        }
    }

    /// Forget everything (another book was opened).
    pub fn clear(&mut self) {
        self.items.clear();
    }

    fn get(&mut self, path: &Path, ctx: &egui::Context) -> Option<&TextureHandle> {
        if !self.items.contains_key(path) {
            self.items.insert(path.to_path_buf(), Picture::Loading);
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let path = path.to_path_buf();
            let max = ctx.input(|i| i.max_texture_side).min(1600) as u32;
            std::thread::spawn(move || {
                let img = image::open(&path).ok().map(|img| {
                    let img = if img.width() > max || img.height() > max { img.thumbnail(max, max) } else { img };
                    let rgba = img.to_rgba8();
                    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
                });
                let _ = tx.send((path, img));
                ctx.request_repaint();
            });
        }
        match self.items.get(path) {
            Some(Picture::Ready(t)) => Some(t),
            _ => None,
        }
    }

    fn failed(&self, path: &Path) -> bool {
        matches!(self.items.get(path), Some(Picture::Failed))
    }
}

// ----------------------------------------------------------------------
// One frame of the editor
// ----------------------------------------------------------------------

/// A paragraph drawn on screen, remembered for mouse clicks.
pub struct Placed {
    pub line: usize,
    pub rect: Rect,
    pub galley: Option<Arc<Galley>>,
}

#[derive(Clone, Copy, PartialEq)]
enum PicStyle {
    Portrait,
    Banner,
    Plain,
}

fn pic_style(alt: &str) -> PicStyle {
    match alt.trim().to_lowercase().as_str() {
        "portrait" | "portret" => PicStyle::Portrait,
        "banner" | "baner" => PicStyle::Banner,
        _ => PicStyle::Plain,
    }
}

pub struct Editor<'a> {
    pub layout: &'a TextLayout,
    pub painter: &'a Painter,
    pub pictures: &'a mut Pictures,
    pub book_root: &'a Path,
}

enum Block {
    Text(Arc<Galley>),
    Picture { style: PicStyle, path: Option<PathBuf>, size: Vec2 },
}

impl Editor<'_> {
    fn block(&mut self, buf: &Buffer, line: usize, cursor_line: usize) -> Block {
        let text = buf.line(line);
        if line != cursor_line
            && let Some((alt, path)) = parse_image(text)
        {
            let style = pic_style(alt);
            let full = (!path.is_empty()).then(|| {
                let p = Path::new(path);
                if p.is_absolute() { p.to_path_buf() } else { self.book_root.join(p) }
            });
            let w = self.layout.width;
            let size = match style {
                PicStyle::Portrait => vec2(200.0, 200.0),
                PicStyle::Banner => vec2(w, (w * 0.34).round()),
                PicStyle::Plain => {
                    let tex = full.as_ref().and_then(|p| self.pictures.get(p, &self.layout.ctx));
                    match tex {
                        Some(t) => {
                            let [tw, th] = t.resolution();
                            let scale = (w / tw as f32).min(480.0 / th as f32).min(1.0);
                            vec2(tw as f32 * scale, th as f32 * scale)
                        }
                        None => vec2(w, 120.0),
                    }
                }
            };
            return Block::Picture { style, path: full, size };
        }
        Block::Text(self.layout.galley(text))
    }

    fn height(block: &Block) -> f32 {
        match block {
            Block::Text(g) => g.size().y,
            Block::Picture { size, .. } => size.y + 16.0,
        }
    }

    /// Draws the visible text. Returns what was placed where (for clicks).
    pub fn draw(&mut self, buf: &Buffer, mode: Mode, selection: Option<(Pos, Pos, bool)>, area: Rect) -> Vec<Placed> {
        let gap = (self.layout.font_size * 0.35).round();
        let left = (area.center().x - self.layout.width / 2.0).round();
        let cur = buf.cursor;
        let mut placed = Vec::new();

        // The cursor's paragraph goes first, with the cursor row in the middle.
        let first = self.block(buf, cur.line, cur.line);
        let cursor_rect = match &first {
            Block::Text(g) => g.pos_from_cursor(TextLayout::cc(cur.col)),
            Block::Picture { .. } => Rect::from_min_size(Pos2::ZERO, vec2(0.0, self.layout.line_height())),
        };
        let top = (area.center().y - cursor_rect.center().y).round();
        let mut todo = vec![(cur.line, top, first)];

        let mut y = top;
        let mut i = cur.line;
        while i > 0 && y > area.top() {
            i -= 1;
            let b = self.block(buf, i, cur.line);
            y -= Self::height(&b) + gap;
            todo.push((i, y, b));
        }
        let mut y = top + Self::height(&todo[0].2) + gap;
        let mut i = cur.line + 1;
        while i < buf.line_count() && y < area.bottom() {
            let b = self.block(buf, i, cur.line);
            let h = Self::height(&b);
            todo.push((i, y, b));
            y += h + gap;
            i += 1;
        }

        for (line, y, block) in todo {
            let origin = pos2(left, y);
            match block {
                Block::Text(g) => {
                    if let Some(sel) = selection {
                        self.draw_selection(buf, line, &g, origin, sel);
                    }
                    let rect = Rect::from_min_size(origin, vec2(self.layout.width, g.size().y));
                    self.painter.galley(origin, g.clone(), theme::t().text);
                    if line == cur.line {
                        self.draw_cursor(buf, &g, origin, mode);
                    }
                    placed.push(Placed { line, rect, galley: Some(g) });
                }
                Block::Picture { style, path, size } => {
                    let x = match style {
                        PicStyle::Banner => left,
                        _ => (area.center().x - size.x / 2.0).round(),
                    };
                    let rect = Rect::from_min_size(pos2(x, y + 8.0), size);
                    self.draw_picture(rect, style, path.as_deref());
                    placed.push(Placed { line, rect: rect.expand2(vec2(0.0, 8.0)), galley: None });
                }
            }
        }
        placed
    }

    fn draw_selection(&self, buf: &Buffer, line: usize, g: &Galley, origin: Pos2, sel: (Pos, Pos, bool)) {
        let (a, b, linewise) = sel;
        if line < a.line || line > b.line {
            return;
        }
        let len = buf.line_len(line);
        let (s, e) = if linewise {
            (0, len + 1)
        } else {
            let s = if line == a.line { a.col } else { 0 };
            let e = if line == b.line { b.col + 1 } else { len + 1 };
            (s, e)
        };
        let mut start = 0usize;
        for row in &g.rows {
            let n: usize = row.char_count_including_newline().into();
            let (rs, re) = (s.max(start), e.min(start + n.max(1)));
            if rs < re || (n == 0 && s <= start && e > start) {
                let x0 = row.pos.x + row.x_offset((rs - start).into());
                let x1 = if re > start + n {
                    row.pos.x + row.size.x + self.layout.font_size * 0.3
                } else {
                    row.pos.x + row.x_offset((re - start).into())
                };
                let r = Rect::from_min_max(pos2(x0, row.min_y()), pos2(x1.max(x0 + 3.0), row.max_y()));
                self.painter.rect_filled(r.translate(origin.to_vec2()), 2.0, theme::t().selection);
            }
            start += n;
        }
    }

    fn draw_cursor(&self, buf: &Buffer, g: &Galley, origin: Pos2, mode: Mode) {
        let cur = buf.cursor;
        let r = g.pos_from_cursor(TextLayout::cc(cur.col)).translate(origin.to_vec2());
        let h = r.height();
        let y0 = r.top() + h * 0.12;
        let y1 = r.bottom() - h * 0.08;
        if mode == Mode::Insert {
            let rect = Rect::from_min_max(pos2(r.left() - 1.0, y0), pos2(r.left() + 1.0, y1));
            self.painter.rect_filled(rect, 0.0, theme::t().accent);
        } else {
            let next = g.pos_from_cursor(TextLayout::cc(cur.col + 1)).translate(origin.to_vec2());
            let w = if cur.col < buf.line_len(cur.line) && (next.top() - r.top()).abs() < 1.0 && next.left() > r.left() {
                next.left() - r.left()
            } else {
                self.layout.font_size * 0.45
            };
            let rect = Rect::from_min_max(pos2(r.left(), y0), pos2(r.left() + w, y1));
            self.painter.rect_filled(rect, 1.0, theme::t().accent.gamma_multiply(0.55));
        }
    }

    fn draw_picture(&mut self, rect: Rect, style: PicStyle, path: Option<&Path>) {
        let round = CornerRadius::same(if style == PicStyle::Portrait { 10 } else { 6 });
        let tex = path.and_then(|p| self.pictures.get(p, &self.layout.ctx)).map(|t| (t.id(), t.resolution()));
        match tex {
            Some((id, [tw, th])) => {
                // cover: fill the box, cut off what does not fit
                let (bw, bh) = (rect.width(), rect.height());
                let (tw, th) = (tw as f32, th as f32);
                let mut uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                if style != PicStyle::Plain {
                    if tw / th > bw / bh {
                        let keep = (bw / bh) / (tw / th);
                        uv.min.x = (1.0 - keep) / 2.0;
                        uv.max.x = 1.0 - uv.min.x;
                    } else {
                        let keep = (tw / th) / (bw / bh);
                        uv.min.y = (1.0 - keep) / 2.0;
                        uv.max.y = 1.0 - uv.min.y;
                    }
                }
                self.painter.add(egui::epaint::RectShape::filled(rect, round, Color32::WHITE).with_texture(id, uv));
                self.painter.rect_stroke(rect, round, Stroke::new(1.0, theme::t().row), StrokeKind::Outside);
            }
            None => {
                self.painter.rect_stroke(rect, round, Stroke::new(1.0, theme::t().faint.gamma_multiply(0.6)), StrokeKind::Inside);
                let label = match (path, style) {
                    (Some(p), _) if self.pictures.failed(p) => "picture not found",
                    (Some(_), _) => "",
                    (None, PicStyle::Portrait) => "portrait\ndrop a picture here",
                    (None, PicStyle::Banner) => "banner — drop a picture here",
                    (None, PicStyle::Plain) => "drop a picture here",
                };
                self.painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), theme::t().faint);
            }
        }
    }
}

/// Character column under a mouse click, if it hit a paragraph.
pub fn hit_test(placed: &[Placed], pos: Pos2) -> Option<Pos> {
    let p = placed.iter().find(|p| p.rect.y_range().contains(pos.y))?;
    let col = match &p.galley {
        Some(g) => usize::from(g.cursor_from_pos(pos - p.rect.min).index),
        None => 0,
    };
    Some(Pos::new(p.line, col))
}
