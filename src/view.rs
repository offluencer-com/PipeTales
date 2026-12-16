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
use crate::project::{FileKind, SceneHeader};
use crate::stats::Align;
use crate::compile::parse_image;
use crate::vim::{Mode, Rows};

/// Colours of the app, read with `t()`. A theme is made from four colours
/// (background, tree, text, accent); the other shades come from them, so
/// your own themes (`themes.rs`) work exactly like the built-in ones.
pub mod theme {
    use eframe::egui::Color32;
    use std::sync::RwLock;

    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Theme {
        /// The name of a built-in theme ("" for your own; see `themes.rs`).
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

    static CURRENT: RwLock<Theme> = RwLock::new(THEMES[0]);

    /// The colours in use now.
    pub fn t() -> Theme {
        *CURRENT.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(theme: Theme) {
        *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = theme;
    }

    /// A whole theme from its four colours: the faint text, the selection and
    /// the chosen row are mixed from them (the built-in themes follow the
    /// same rule, give or take).
    pub fn derive(bg: Color32, panel: Color32, text: Color32, accent: Color32) -> Theme {
        let dark = luminance(bg) < 0.5;
        Theme {
            name: "",
            bg,
            panel,
            text,
            faint: mix(bg, text, 0.45),
            accent,
            selection: mix(bg, accent, 0.3),
            green: if dark { rgb(0x39d353) } else { rgb(0x2f8a3c) },
            row: mix(panel, text, 0.08),
            dark,
        }
    }

    /// `a` moved toward `b` by `k` (0 = a, 1 = b).
    pub fn mix(a: Color32, b: Color32, k: f32) -> Color32 {
        let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
        Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
    }

    /// How light a colour looks, 0 (black) to 1 (white).
    pub fn luminance(c: Color32) -> f32 {
        (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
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
    /// Left, center or justify (the dedication is always centred).
    pub align: Align,
    /// Height of the visible area, for Ctrl-d / Ctrl-u.
    pub view_height: f32,
}

impl TextLayout {
    pub fn line_height(&self) -> f32 {
        (self.font_size * self.spacing).round()
    }

    /// Lays out one paragraph (egui caches the result between frames).
    pub fn galley(&self, text: &str) -> Arc<Galley> {
        self.galley_w(text, self.width)
    }

    /// The name of a sheet written over its banner: light text, the "# "
    /// marks hidden unless the cursor is on the line.
    fn overlay_galley(&self, text: &str, color: Color32, show_marks: bool) -> Arc<Galley> {
        let size = (self.font_size * 1.9).round();
        let mut job = LayoutJob::default();
        job.wrap.max_width = self.width - 48.0;
        let fmt = |color: Color32| egui::TextFormat { font_id: FontId::proportional(size), color, ..Default::default() };
        let marks = text.chars().take_while(|&c| c == '#' || c == ' ').count().min(text.len());
        let mark_color = if show_marks { color.gamma_multiply(0.5) } else { Color32::TRANSPARENT };
        job.append(&text[..marks], 0.0, fmt(mark_color));
        job.append(&text[marks..], 0.0, fmt(color));
        self.ctx.fonts_mut(|f| f.layout_job(job))
    }

    /// Like `galley`, for a narrower column.
    fn galley_w(&self, text: &str, width: f32) -> Arc<Galley> {
        self.galley_full(text, width, true, None, Align::Left)
    }

    /// A paragraph away from the cursor: the stars of *italic* and **bold**
    /// almost vanish (they stay in the text, only drawn tiny and clear).
    fn galley_shown(&self, text: &str, cursor_here: bool) -> Arc<Galley> {
        self.galley_full(text, self.width, cursor_here, None, self.align)
    }

    /// The bold words once more, drawn a hair to the right of the paragraph:
    /// that makes them heavier without loading a second font file.
    fn bold_overlay(&self, text: &str, cursor_here: bool) -> Option<Arc<Galley>> {
        let spans = crate::emphasis::spans(text);
        spans.iter().any(|s| s.bold && !s.mark).then(|| self.galley_full(text, self.width, cursor_here, Some(&spans), self.align))
    }

    /// Lays out a paragraph. `bold_only`: draw only the bold words (see
    /// `bold_overlay`), with exactly the same layout.
    fn galley_full(&self, text: &str, width: f32, show_marks: bool, bold_only: Option<&[crate::emphasis::Span]>, align: Align) -> Arc<Galley> {
        let size = self.font_size;
        let spacing = self.spacing;
        let mut job = LayoutJob::default();
        job.wrap.max_width = width;
        // centred rows sit around x = 0 (see `Editor::draw`)
        if align == Align::Center {
            job.halign = egui::Align::Center;
        }
        let fmt = |size: f32, color: Color32| egui::TextFormat {
            font_id: FontId::proportional(size),
            color,
            line_height: Some((size * spacing).round()),
            ..Default::default()
        };
        let hashes = text.chars().take_while(|&c| c == '#').count();
        if crate::meta::is_meta_line(text) {
            // plot notes of a scene: small and quiet
            let small = (size * 0.72).round();
            job.append(text, 0.0, fmt(small, theme::t().faint));
        } else if (1..=3).contains(&hashes) && text[hashes..].starts_with(' ') {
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
            job.append(&text[..colon], 0.0, fmt((size * 0.86).round(), theme::t().faint));
            job.append(&text[colon..], 0.0, fmt(size, theme::t().text));
        } else {
            let indent = if self.indent && !text.is_empty() && align != Align::Center { size * 1.5 } else { 0.0 };
            let owned;
            let spans = match bold_only {
                Some(s) => s,
                None => {
                    owned = crate::emphasis::spans(text);
                    &owned
                }
            };
            if spans.is_empty() {
                job.append(text, indent, fmt(size, theme::t().text));
            } else {
                // how wide a tiny star really is in this font (egui does not
                // let a glyph be thinner than about a pixel or two)
                let tiny = |stars: &str| {
                    let g = self.ctx.fonts_mut(|f| f.layout_no_wrap(stars.into(), FontId::proportional(1.0), Color32::TRANSPARENT));
                    g.pos_from_cursor(CCursor::new(stars.len())).min.x / stars.len() as f32
                };
                // character → byte positions, to cut the text into pieces
                let bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
                for (n, sp) in spans.iter().enumerate() {
                    let piece = &text[bytes[sp.start]..bytes[sp.end]];
                    let hidden = sp.mark && !show_marks;
                    let mut color = if sp.mark { theme::t().faint } else { theme::t().text };
                    if hidden || bold_only.is_some() && !(sp.bold && !sp.mark) {
                        color = Color32::TRANSPARENT;
                    }
                    let mut f = fmt(if hidden { 1.0 } else { size }, color);
                    f.line_height = Some((size * spacing).round());
                    f.italics = sp.italic && !sp.mark;
                    if hidden {
                        // take the tiny stars' width back: no gap at all
                        f.extra_letter_spacing = -tiny(piece);
                    }
                    // a slanted word leans into the space after it: the
                    // closing stars give it a little room back
                    // (and a bold one is drawn a hair to the right: one pixel)
                    if n > 0 && sp.mark && !spans[n - 1].mark {
                        let word = spans[n - 1];
                        if word.italic {
                            f.extra_letter_spacing += (size * 0.08).round();
                        } else if word.bold {
                            f.extra_letter_spacing += 1.0;
                        }
                    }
                    job.append(piece, if n == 0 { indent } else { 0.0 }, f);
                }
            }
            if align == Align::Justify {
                let plain = self.ctx.fonts_mut(|f| f.layout_job(job.clone()));
                if let Some(wide) = justify(&job, &plain, width, size, |j| self.ctx.fonts_mut(|f| f.layout_job(j))) {
                    let g = self.ctx.fonts_mut(|f| f.layout_job(wide));
                    // the same rows, only wider spaces; else keep it plain
                    let rows = |g: &Galley| g.rows.iter().map(|r| r.char_count_including_newline()).collect::<Vec<_>>();
                    return if rows(&g) == rows(&plain) { g } else { plain };
                }
                return plain;
            }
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
/// Both edges straight: every row but the last gets its spare room spread
/// over the spaces inside it. egui's own `justify` would drop the first-line
/// indent, so this keeps the layout and only widens the spaces (the same
/// text laid out again, with extra letter spacing on those spaces).
/// `layout` lays out a job (egui keeps the results between frames).
/// The widest gap justify may make between two words; a row that would
/// need more stays as it is (a short row looks better than a hole).
pub fn max_gap(width: f32, font_size: f32) -> f32 {
    (width * 0.08).min(font_size * 1.2)
}

fn justify(job: &LayoutJob, g: &Galley, width: f32, font_size: f32, layout: impl Fn(LayoutJob) -> Arc<Galley>) -> Option<LayoutJob> {
    struct RowPlan {
        first: usize,
        /// the row's last letter (not a space)
        end: usize,
        spaces: Vec<usize>,
        /// where the row's first glyph starts (the indent on the first row)
        x0: f32,
        each: f32,
    }
    if g.rows.len() < 2 {
        return None;
    }
    // a pixel and a half short of the edge: letters snap to whole pixels,
    // and a row a hair too wide would wrap differently
    let target = width - 1.5;
    let mut plans = Vec::new();
    let mut trailing: Vec<(usize, f32)> = Vec::new();
    let mut start = 0usize;
    for (i, row) in g.rows.iter().enumerate() {
        let n = usize::from(row.char_count_including_newline());
        let glyphs = &row.glyphs;
        let first = glyphs.iter().position(|gl| !gl.chr.is_whitespace());
        let end = glyphs.iter().rposition(|gl| !gl.chr.is_whitespace());
        if i + 1 < g.rows.len()
            && let (Some(first), Some(end)) = (first, end)
        {
            let spaces: Vec<usize> = (first..end).filter(|&k| glyphs[k].chr == ' ').map(|k| start + k).collect();
            let room = target - (row.pos.x + glyphs[end].max_x());
            // a row cut short by a very long word stays as it is
            if !spaces.is_empty() && room > 0.0 && room / (spaces.len() as f32) < max_gap(width, font_size) {
                let each = room / spaces.len() as f32;
                plans.push(RowPlan { first: start + first, end: start + end, spaces, x0: row.pos.x + glyphs[first].pos.x, each });
                // egui counts the space a row breaks at: with the row now
                // full it would push the last word down, so that space
                // gives its own width back
                trailing.extend((end + 1..glyphs.len()).map(|k| (start + k, -glyphs[k].advance_width)));
            }
        }
        start += n;
    }
    if plans.is_empty() {
        return None;
    }
    let extras = |plans: &[RowPlan]| {
        let mut e: Vec<(usize, f32)> = plans.iter().flat_map(|p| p.spaces.iter().map(|&c| (c, p.each))).chain(trailing.iter().copied()).collect();
        e.sort_by_key(|x| x.0);
        e
    };
    // egui rounds at every piece of text: measure where each row really
    // ends (all on one long line) and take the difference back
    let mut long = spread(job, &extras(&plans));
    long.wrap.max_width = f32::INFINITY;
    let one = layout(long);
    if let Some(line) = one.rows.first() {
        let x = |c: usize| line.glyphs.get(c).map(|gl| gl.pos.x);
        let x_end = |c: usize| line.glyphs.get(c).map(|gl| gl.max_x());
        for p in &mut plans {
            if let (Some(a), Some(b)) = (x(p.first), x_end(p.end)) {
                let over = p.x0 + (b - a) - target;
                p.each -= over / p.spaces.len() as f32;
            }
        }
    }
    Some(spread(job, &extras(&plans)))
}

/// The job with extra letter spacing before the given characters (each of
/// them becomes a section of its own).
fn spread(job: &LayoutJob, extra: &[(usize, f32)]) -> LayoutJob {
    let text = &job.text;
    let byte_of: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
    let mut wide = LayoutJob { text: text.clone(), sections: Vec::new(), ..job.clone() };
    let mut e = extra.iter().copied().peekable();
    for sec in &job.sections {
        let (mut from, end) = (usize::from(sec.byte_range.start), usize::from(sec.byte_range.end));
        let mut leading = sec.leading_space;
        let mut push = |range: std::ops::Range<usize>, more: f32, leading: &mut f32| {
            if range.is_empty() {
                return;
            }
            let mut format = sec.format.clone();
            format.extra_letter_spacing += more;
            let mut section = egui::text::LayoutSection::new(range.start.into()..range.end.into(), format);
            section.leading_space = *leading;
            wide.sections.push(section);
            *leading = 0.0;
        };
        while let Some(&(c, more)) = e.peek() {
            let Some(&b) = byte_of.get(c) else { break };
            if b >= end {
                break;
            }
            e.next();
            if b < from {
                continue;
            }
            push(from..b, 0.0, &mut leading);
            push(b..byte_of[c + 1], more, &mut leading);
            from = byte_of[c + 1];
        }
        push(from..end, 0.0, &mut leading);
    }
    wide
}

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

/// One picture: its texture (once loaded) and how big it was loaded.
struct Picture {
    texture: Option<TextureHandle>,
    failed: bool,
    /// The longest side it was loaded at (pixels).
    side: u32,
    /// Being loaded at this side (0: not loading).
    loading: u32,
    /// Last drawn: pictures not drawn for a while are forgotten.
    used: std::time::Instant,
}

/// Sizes pictures are loaded at: the smallest that is sharp where it is
/// drawn, so a small card never holds a big picture in memory.
const SIDES: [u32; 4] = [256, 512, 1024, 1600];
/// A picture not drawn for this long is dropped from memory (it loads again
/// when it is needed).
const FORGET_AFTER: std::time::Duration = std::time::Duration::from_secs(30);

fn side_for(px: f32) -> u32 {
    SIDES.into_iter().find(|&s| s as f32 >= px).unwrap_or(SIDES[SIDES.len() - 1])
}

/// Decoding a big picture (a world map of 8000×5000 is 160 MB unpacked)
/// leaves freed memory that Linux's allocator keeps for later; this hands
/// it back, so the app stays small after a big picture was shown.
pub fn give_back_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: malloc_trim only returns unused memory to the system.
        unsafe {
            malloc_trim(0);
        }
    }
}

/// Loads pictures in a background thread so the window never freezes.
pub struct Pictures {
    items: HashMap<PathBuf, Picture>,
    tx: Sender<(PathBuf, u32, Option<ColorImage>)>,
    rx: Receiver<(PathBuf, u32, Option<ColorImage>)>,
}

impl Default for Pictures {
    fn default() -> Self {
        let (tx, rx) = channel();
        Pictures { items: HashMap::new(), tx, rx }
    }
}

impl Pictures {
    /// Takes finished pictures from the loader thread, and forgets the ones
    /// not drawn for a while.
    pub fn receive(&mut self, ctx: &egui::Context) {
        while let Ok((path, side, img)) = self.rx.try_recv() {
            let Some(p) = self.items.get_mut(&path) else { continue };
            if p.loading == side {
                p.loading = 0;
            }
            match img {
                Some(img) => {
                    p.texture = Some(ctx.load_texture(path.to_string_lossy(), img, TextureOptions::LINEAR));
                    p.side = side;
                    p.failed = false;
                }
                None => p.failed = true,
            }
        }
        self.items.retain(|_, p| p.loading != 0 || p.used.elapsed() < FORGET_AFTER);
    }

    /// Forget everything (another book was opened).
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// How many pictures are in memory (for tests).
    #[cfg(test)]
    pub fn loaded(&self) -> usize {
        self.items.values().filter(|p| p.texture.is_some()).count()
    }

    /// The picture, loaded big enough for its longest side to be `px`
    /// pixels (None while it loads; a smaller one is shown meanwhile).
    fn get_sized(&mut self, path: &Path, px: f32, ctx: &egui::Context) -> Option<&TextureHandle> {
        let max = ctx.input(|i| i.max_texture_side).min(SIDES[SIDES.len() - 1] as usize) as u32;
        let side = side_for(px).min(max);
        let p = self.items.entry(path.to_path_buf()).or_insert_with(|| Picture {
            texture: None,
            failed: false,
            side: 0,
            loading: 0,
            used: std::time::Instant::now(),
        });
        p.used = std::time::Instant::now();
        if p.side < side && p.loading < side && !p.failed {
            p.loading = side;
            let tx = self.tx.clone();
            let ctx = ctx.clone();
            let path = path.to_path_buf();
            std::thread::spawn(move || {
                let img = image::open(&path).ok().map(|img| {
                    let img = if img.width() > side || img.height() > side { img.thumbnail(side, side) } else { img };
                    let rgba = img.to_rgba8();
                    ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw())
                });
                let _ = tx.send((path, side, img));
                give_back_memory();
                ctx.request_repaint();
            });
        }
        self.items.get(path).and_then(|p| p.texture.as_ref())
    }

    /// The picture at its biggest size (for pictures shown at full width).
    fn get(&mut self, path: &Path, ctx: &egui::Context) -> Option<&TextureHandle> {
        self.get_sized(path, f32::MAX, ctx)
    }

    pub fn failed(&self, path: &Path) -> bool {
        self.items.get(path).is_some_and(|p| p.failed)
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
    /// Where the galley's (0, 0) is drawn: the rect's corner, or its middle
    /// for centred text.
    pub origin: Pos2,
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
    pub kind: FileKind,
    /// Scenes that mention this character / place: (label, file).
    pub appears: &'a [(String, PathBuf)],
    /// Filled by `draw`: where the "appears in" scenes were drawn, for clicks.
    pub links: Vec<(Rect, PathBuf)>,
    /// Above a scene: its chapter's title, or a scene break (only shown).
    pub header: Option<&'a SceneHeader>,
    /// Where the cursor's row is drawn: None for the middle of the window
    /// (typewriter); while the mouse selects, the row stays where it is.
    pub cursor_y: Option<f32>,
}

/// One paragraph of a sheet, placed in sheet coordinates (x from the left
/// of the text column, y from the top of the sheet).
struct SheetItem {
    line: usize,
    pos: Pos2,
    block: Block,
    deco: Deco,
}

#[derive(Clone, Copy, PartialEq)]
enum Deco {
    None,
    /// "## Heading": a thin line under it.
    Rule,
    /// "# Name" written over the banner.
    Overlay,
    /// "Role: Protagonist": the value in a coloured chip.
    Role,
}

/// Colour of a role chip: protagonists gold, antagonists red, others green.
fn role_color(value: &str) -> Color32 {
    let v = value.to_lowercase();
    if v.contains("antag") || v.contains("villain") || v.contains("negativ") {
        Color32::from_rgb(0xc0, 0x55, 0x4d)
    } else if v.contains("protag") || v.contains("main") || v.contains("hero") {
        theme::t().accent
    } else if v.trim().is_empty() {
        Color32::TRANSPARENT
    } else {
        Color32::from_rgb(0x6a, 0xa0, 0x72)
    }
}

/// "Color: red" or "Color: #8a2b2b" of a house, for the stripe by its banner.
fn parse_color(value: &str) -> Option<Color32> {
    let v = value.trim().to_lowercase();
    if let Some(hex) = v.strip_prefix('#')
        && hex.len() == 6
        && let Ok(n) = u32::from_str_radix(hex, 16)
    {
        return Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8));
    }
    let named = [
        ("red", 0xa83232),
        ("crimson", 0x9e1b32),
        ("orange", 0xd9822b),
        ("gold", 0xc9a227),
        ("yellow", 0xd8c13a),
        ("green", 0x3f8a4a),
        ("blue", 0x2f5f9e),
        ("purple", 0x6c3f8f),
        ("black", 0x222222),
        ("white", 0xe8e4da),
        ("grey", 0x8a8a8a),
        ("gray", 0x8a8a8a),
        ("silver", 0xb8bcc2),
        ("brown", 0x7a5232),
    ];
    let (_, n) = named.iter().find(|(name, _)| v.contains(name))?;
    Some(Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, *n as u8))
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
        Block::Text(self.layout.galley_shown(text, line == cursor_line))
    }

    fn height(block: &Block) -> f32 {
        match block {
            Block::Text(g) => g.size().y,
            Block::Picture { size, .. } => size.y + 16.0,
        }
    }

    /// Draws the visible text. Returns what was placed where (for clicks).
    pub fn draw(&mut self, buf: &Buffer, mode: Mode, selection: Option<(Pos, Pos, bool)>, area: Rect) -> Vec<Placed> {
        if self.kind.is_sheet() && self.layout.width >= 420.0 {
            return self.draw_sheet(buf, mode, selection, area);
        }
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
        let top = (self.cursor_y.unwrap_or(area.center().y) - cursor_rect.center().y).round();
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

        // the chapter's title or a scene break above the first paragraph
        if let (Some(header), Some((_, y0, _))) = (self.header, todo.iter().find(|t| t.0 == 0)) {
            self.draw_header(header, left, *y0, area);
        }

        for (line, y, block) in todo {
            let origin = pos2(left, y);
            match block {
                Block::Text(g) => {
                    let rect = Rect::from_min_size(origin, vec2(self.layout.width, g.size().y));
                    let origin = if self.layout.align == Align::Center { pos2((left + self.layout.width / 2.0).round(), y) } else { origin };
                    if let Some(sel) = selection {
                        self.draw_selection(buf, line, &g, origin, sel);
                    }
                    self.painter.galley(origin, g.clone(), theme::t().text);
                    if let Some(bold) = self.layout.bold_overlay(buf.line(line), line == cur.line) {
                        let dx = (self.layout.font_size / 36.0).max(0.45);
                        self.painter.galley(origin + vec2(dx, 0.0), bold, theme::t().text);
                    }
                    if line == cur.line {
                        self.draw_cursor(buf, &g, origin, mode);
                    }
                    placed.push(Placed { line, rect, galley: Some(g), origin });
                }
                Block::Picture { style, path, size } => {
                    let x = match style {
                        PicStyle::Banner => left,
                        _ => (area.center().x - size.x / 2.0).round(),
                    };
                    let rect = Rect::from_min_size(pos2(x, y + 8.0), size);
                    self.draw_picture(rect, style, path.as_deref());
                    placed.push(Placed { line, rect: rect.expand2(vec2(0.0, 8.0)), galley: None, origin: rect.min });
                }
            }
        }
        placed
    }

    /// Character, location, house and region files: the picture and the
    /// facts are laid out like a card. These files are short, so the whole
    /// sheet is laid out every frame (egui caches the text).
    fn draw_sheet(&mut self, buf: &Buffer, mode: Mode, selection: Option<(Pos, Pos, bool)>, area: Rect) -> Vec<Placed> {
        let w = self.layout.width;
        let fs = self.layout.font_size;
        let gap = (fs * 0.35).round();
        let cur = buf.cursor;
        let n = buf.line_count();
        let is_pic = |i: usize| i != cur.line && parse_image(buf.line(i)).is_some();
        let mut items: Vec<SheetItem> = Vec::new();
        let mut panels: Vec<Rect> = Vec::new();
        let mut stripe: Option<(Rect, Color32)> = None;
        let mut y = 0.0;
        let mut i = 0;
        while i < n {
            let text = buf.line(i);
            if is_pic(i) {
                let (alt, _) = parse_image(text).unwrap_or_default();
                match pic_style(alt) {
                    PicStyle::Portrait => {
                        // portrait on the left, the name and facts beside it
                        let p = (fs * 8.6).round().clamp(150.0, 220.0);
                        let block = self.block(buf, i, cur.line);
                        let block = match block {
                            Block::Picture { style, path, .. } => Block::Picture { style, path, size: vec2(p, p) },
                            b => b,
                        };
                        items.push(SheetItem { line: i, pos: pos2(0.0, y), block, deco: Deco::None });
                        let col_x = p + 30.0;
                        let col_w = w - col_x;
                        let mut cy = y + 2.0;
                        i += 1;
                        while i < n && !buf.line(i).starts_with("## ") && !is_pic(i) {
                            let t = buf.line(i);
                            let g = self.layout.galley_w(t, col_w);
                            let deco = if field_key_len(t).is_some_and(|c| t[..c].eq_ignore_ascii_case("role:")) { Deco::Role } else { Deco::None };
                            let h = if t.is_empty() { (fs * 0.6).round() } else { g.size().y };
                            items.push(SheetItem { line: i, pos: pos2(col_x, cy), block: Block::Text(g), deco });
                            cy += h + (gap * 0.4).round();
                            i += 1;
                        }
                        y = cy.max(y + p) + gap * 2.0;
                        continue;
                    }
                    PicStyle::Banner => {
                        let block = self.block(buf, i, cur.line);
                        let h = match &block {
                            Block::Picture { size, .. } => size.y,
                            _ => 0.0,
                        };
                        items.push(SheetItem { line: i, pos: pos2(0.0, y), block, deco: Deco::None });
                        // the name, a few lines below at most, goes over the banner
                        let mut j = i + 1;
                        while j < n && buf.line(j).trim().is_empty() && j - i <= 2 {
                            j += 1;
                        }
                        let banner_bottom = y + h;
                        y = banner_bottom + gap * 2.0;
                        if j < n && buf.line(j).starts_with("# ") {
                            let active = j == cur.line;
                            let g = self.layout.overlay_galley(buf.line(j), Color32::WHITE, active);
                            let pos = pos2(26.0, banner_bottom - g.size().y - 16.0);
                            for k in i + 1..j {
                                // empty lines between: keep them reachable, tiny, under the banner
                                let g = self.layout.galley_w("", w);
                                items.push(SheetItem { line: k, pos: pos2(0.0, y), block: Block::Text(g), deco: Deco::None });
                                y += (fs * 0.5).round();
                            }
                            items.push(SheetItem { line: j, pos, block: Block::Text(g), deco: Deco::Overlay });
                            i = j + 1;
                            // empty lines right after the name: small
                            while i < n && buf.line(i).trim().is_empty() && i != cur.line {
                                let g = self.layout.galley_w("", w);
                                items.push(SheetItem { line: i, pos: pos2(0.0, y), block: Block::Text(g), deco: Deco::None });
                                y += (fs * 0.3).round();
                                i += 1;
                            }
                        } else {
                            i += 1;
                        }
                        if self.kind == FileKind::House {
                            let color = (0..n).find_map(|k| {
                                let t = buf.line(k);
                                let c = field_key_len(t)?;
                                t[..c].eq_ignore_ascii_case("color:").then(|| parse_color(&t[c..])).flatten()
                            });
                            if let Some(c) = color {
                                stripe = Some((Rect::from_min_size(pos2(0.0, banner_bottom - 5.0), vec2(w, 5.0)), c));
                            }
                        }
                        continue;
                    }
                    PicStyle::Plain => {}
                }
            }
            // facts: "Key: value" lines next to each other, in two columns
            if field_key_len(text).is_some() && !text.starts_with('#') {
                let mut k = i;
                while k < n && field_key_len(buf.line(k)).is_some() && !buf.line(k).starts_with('#') {
                    k += 1;
                }
                let cols = if w >= 480.0 && k - i >= 3 { 2 } else { 1 };
                let col_w = ((w - 40.0) - 24.0 * (cols as f32 - 1.0)) / cols as f32;
                let rows = (k - i).div_ceil(cols);
                let top = y;
                y += 14.0;
                for r in 0..rows {
                    let mut row_h: f32 = 0.0;
                    for c in 0..cols {
                        // fill column by column, like a list
                        let idx = i + c * rows + r;
                        if idx >= k {
                            continue;
                        }
                        let t = buf.line(idx);
                        let g = self.layout.galley_w(t, col_w);
                        row_h = row_h.max(g.size().y);
                        let x = 20.0 + c as f32 * (col_w + 24.0);
                        items.push(SheetItem { line: idx, pos: pos2(x, y), block: Block::Text(g), deco: Deco::None });
                    }
                    y += row_h + (gap * 0.3).round();
                }
                y += 10.0;
                panels.push(Rect::from_min_max(pos2(0.0, top), pos2(w, y)));
                y += gap * 1.5;
                i = k;
                continue;
            }
            let block = self.block(buf, i, cur.line);
            let deco = if text.starts_with("## ") {
                y += gap * 1.5;
                Deco::Rule
            } else {
                Deco::None
            };
            let h = Self::height(&block);
            let x = match &block {
                Block::Picture { size, .. } => ((w - size.x) / 2.0).round(),
                _ => 0.0,
            };
            items.push(SheetItem { line: i, pos: pos2(x, y), block, deco });
            y += h + gap;
            if deco == Deco::Rule {
                y += (gap * 0.6).round();
            }
            i += 1;
        }
        let content_h = y;

        // "Appears in": scenes that mention this name
        let appears_top = y + gap * 2.0;
        let total_h = if self.appears.is_empty() { content_h } else { appears_top + 34.0 + self.appears.len() as f32 * 26.0 };

        // Scroll: the cursor stays in the middle, but the sheet never leaves
        // empty space above its top or below its end.
        let cursor_y = items
            .iter()
            .find(|it| it.line == cur.line)
            .map(|it| match &it.block {
                Block::Text(g) => it.pos.y + g.pos_from_cursor(TextLayout::cc(cur.col)).center().y,
                Block::Picture { size, .. } => it.pos.y + size.y / 2.0,
            })
            .unwrap_or(0.0);
        let pad = 48.0;
        let mut top = area.center().y - cursor_y;
        if total_h + 2.0 * pad <= area.height() {
            top = area.top() + pad;
        } else {
            top = top.min(area.top() + pad).max(area.bottom() - pad - total_h);
        }
        let origin = pos2((area.center().x - w / 2.0).round(), top.round());
        let visible = area.expand(40.0);

        let t = theme::t();
        for r in &panels {
            let r = r.translate(origin.to_vec2());
            if visible.intersects(r) {
                self.painter.rect_filled(r, 8.0, t.panel);
                self.painter.rect_stroke(r, 8.0, Stroke::new(1.0, t.row), StrokeKind::Inside);
            }
        }
        let mut placed = Vec::new();
        let mut banner_rects: Vec<Rect> = Vec::new();
        for it in items {
            let at = origin + it.pos.to_vec2();
            match it.block {
                Block::Text(g) => {
                    let rect = Rect::from_min_size(at, vec2(g.size().x.max(40.0), g.size().y));
                    if !visible.intersects(rect) {
                        placed.push(Placed { line: it.line, rect, galley: Some(g), origin: rect.min });
                        continue;
                    }
                    if it.deco == Deco::Role
                        && let Some(c) = field_key_len(buf.line(it.line))
                    {
                        let value = &buf.line(it.line)[c..];
                        let color = role_color(value);
                        let col0 = buf.line(it.line)[..c].chars().count() + (value.len() - value.trim_start().len());
                        let a = g.pos_from_cursor(TextLayout::cc(col0)).translate(at.to_vec2());
                        let b = g.pos_from_cursor(TextLayout::cc(buf.line_len(it.line))).translate(at.to_vec2());
                        let key_end = g.pos_from_cursor(TextLayout::cc(buf.line(it.line)[..c].chars().count())).translate(at.to_vec2());
                        if b.left() > a.left() + 2.0 {
                            let x0 = (a.left() - 8.0).max(key_end.left() + 5.0);
                            let chip = Rect::from_min_max(pos2(x0, a.top() + 3.0), pos2(b.left() + 9.0, a.bottom() - 2.0));
                            self.painter.rect_filled(chip, chip.height() / 2.0, color.gamma_multiply(0.22));
                            self.painter.rect_stroke(chip, chip.height() / 2.0, Stroke::new(1.0, color.gamma_multiply(0.6)), StrokeKind::Inside);
                        }
                    }
                    if it.deco == Deco::Overlay {
                        // darken the bottom of the banner so the name reads well
                        if let Some(b) = banner_rects.last() {
                            let fade = Rect::from_min_max(pos2(b.left(), at.y - 22.0), b.max);
                            let mut mesh = egui::Mesh::default();
                            let clear = Color32::from_black_alpha(0);
                            let dark = Color32::from_black_alpha(150);
                            mesh.colored_vertex(fade.left_top(), clear);
                            mesh.colored_vertex(fade.right_top(), clear);
                            mesh.colored_vertex(fade.right_bottom(), dark);
                            mesh.colored_vertex(fade.left_bottom(), dark);
                            mesh.add_triangle(0, 1, 2);
                            mesh.add_triangle(0, 2, 3);
                            self.painter.add(mesh);
                        }
                        let shadow = self.layout.overlay_galley(buf.line(it.line), Color32::from_black_alpha(170), false);
                        self.painter.galley(at + vec2(1.5, 1.5), shadow, Color32::BLACK);
                    }
                    if let Some(sel) = selection {
                        self.draw_selection(buf, it.line, &g, at, sel);
                    }
                    if it.deco == Deco::Rule {
                        let yb = rect.bottom() + (gap * 0.4).round();
                        self.painter.line_segment([pos2(origin.x, yb), pos2(origin.x + w, yb)], Stroke::new(1.0, t.row));
                    }
                    self.painter.galley(at, g.clone(), t.text);
                    if it.line == cur.line {
                        self.draw_cursor(buf, &g, at, mode);
                    }
                    placed.push(Placed { line: it.line, rect, galley: Some(g), origin: rect.min });
                }
                Block::Picture { style, path, size } => {
                    let rect = Rect::from_min_size(at, size);
                    if style == PicStyle::Banner {
                        banner_rects.push(rect);
                    }
                    if visible.intersects(rect) {
                        self.draw_picture(rect, style, path.as_deref());
                    }
                    placed.push(Placed { line: it.line, rect, galley: None, origin: rect.min });
                }
            }
        }
        if let Some((r, c)) = stripe {
            self.painter.rect_filled(r.translate(origin.to_vec2()), 0.0, c);
        }

        self.links.clear();
        if !self.appears.is_empty() {
            let y0 = origin.y + appears_top;
            self.painter.line_segment([pos2(origin.x, y0), pos2(origin.x + w, y0)], Stroke::new(1.0, t.row));
            let label = if self.kind == FileKind::Character { "Appears in" } else { "Scenes set here" };
            self.painter.text(pos2(origin.x, y0 + 18.0), Align2::LEFT_CENTER, label, FontId::proportional(13.0), t.faint);
            let hover = self.painter.ctx().input(|i| i.pointer.hover_pos());
            for (k, (name, path)) in self.appears.iter().enumerate() {
                let r = Rect::from_min_size(pos2(origin.x, y0 + 34.0 + k as f32 * 26.0), vec2(w, 24.0));
                let hot = hover.is_some_and(|p| r.contains(p));
                let color = if hot { t.accent } else { t.text.gamma_multiply(0.8) };
                self.painter.text(pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, name, FontId::proportional(15.0), color);
                self.links.push((r, path.clone()));
            }
        }
        placed
    }

    /// Above the first paragraph of a scene, like on a printed page: the
    /// chapter's name, or a small ornament for the scenes after the first.
    fn draw_header(&self, header: &SceneHeader, left: f32, y0: f32, area: Rect) {
        let t = theme::t();
        let size = self.layout.font_size;
        let cx = (left + self.layout.width / 2.0).round();
        match header {
            SceneHeader::Chapter(name) => {
                let bottom = y0 - size * 1.6;
                let g = self.painter.layout(name.clone(), FontId::proportional((size * 1.7).round()), t.accent, self.layout.width);
                let at = pos2(cx - g.size().x / 2.0, bottom - g.size().y);
                if at.y + g.size().y > area.top() {
                    self.painter.galley(at, g, t.accent);
                }
            }
            SceneHeader::Break => {
                let c = pos2(cx, (y0 - size * 1.4).round());
                if c.y < area.top() {
                    return;
                }
                let color = t.faint;
                let d = (size * 0.22).max(3.0);
                self.painter.add(egui::Shape::convex_polygon(
                    vec![c + vec2(0.0, -d), c + vec2(d, 0.0), c + vec2(0.0, d), c + vec2(-d, 0.0)],
                    t.accent.gamma_multiply(0.7),
                    Stroke::NONE,
                ));
                let (near, far) = (size * 0.7, size * 2.6);
                for side in [-1.0, 1.0] {
                    self.painter.line_segment([c + vec2(side * near, 0.0), c + vec2(side * far, 0.0)], Stroke::new(1.0, color));
                    self.painter.circle_filled(c + vec2(side * (far + 5.0), 0.0), 1.6, color);
                }
            }
        }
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
        let label = match (path, style) {
            (Some(p), _) if self.pictures.failed(p) => "picture not found",
            (Some(_), _) => "",
            (None, PicStyle::Portrait) => "portrait\ndrop a picture here",
            (None, PicStyle::Banner) => "banner — drop a picture here",
            (None, PicStyle::Plain) => "drop a picture here",
        };
        let round = if style == PicStyle::Portrait { 10 } else { 6 };
        paint_picture(self.painter, self.pictures, &self.layout.ctx, rect, path, style != PicStyle::Plain, round, label);
    }
}

/// Draws a picture into `rect`. `cover`: fill the box and cut off what does
/// not fit (portraits, banners, cards); otherwise stretch to the box. With
/// no picture (yet), a frame with `label` is drawn.
#[allow(clippy::too_many_arguments)]
pub fn paint_picture(
    painter: &Painter,
    pictures: &mut Pictures,
    ctx: &egui::Context,
    rect: Rect,
    path: Option<&Path>,
    cover: bool,
    round: u8,
    label: &str,
) {
    let round = CornerRadius::same(round);
    let ppp = ctx.pixels_per_point();
    let mut px = rect.width().max(rect.height()) * ppp;
    let mut tex = path.and_then(|p| pictures.get_sized(p, px, ctx)).map(|t| (t.id(), t.resolution()));
    // a cut-off picture must cover the box: its longest side may need to be
    // longer than the box's (a wide banner in a squarer card)
    if cover && let (Some(p), Some((_, [tw, th]))) = (path, tex) {
        let long = tw.max(th) as f32;
        let need = (rect.width() * ppp * long / tw as f32).max(rect.height() * ppp * long / th as f32);
        if need > px {
            px = need;
            tex = pictures.get_sized(p, px, ctx).map(|t| (t.id(), t.resolution()));
        }
    }
    match tex {
        Some((id, [tw, th])) => {
            let (bw, bh) = (rect.width(), rect.height());
            let (tw, th) = (tw as f32, th as f32);
            let mut uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            if cover {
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
            painter.add(egui::epaint::RectShape::filled(rect, round, Color32::WHITE).with_texture(id, uv));
            painter.rect_stroke(rect, round, Stroke::new(1.0, theme::t().row), StrokeKind::Outside);
        }
        None => {
            painter.rect_stroke(rect, round, Stroke::new(1.0, theme::t().faint.gamma_multiply(0.6)), StrokeKind::Inside);
            painter.text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), theme::t().faint);
        }
    }
}

impl Pictures {
    /// Width and height of a loaded picture (None while it loads).
    pub fn size_of(&mut self, path: &Path, ctx: &egui::Context) -> Option<Vec2> {
        self.get(path, ctx).map(|t| {
            let [w, h] = t.resolution();
            vec2(w as f32, h as f32)
        })
    }
}

/// Like `hit_test`, but below the last paragraph it gives the end of the
/// text and above the first its start (dragging a selection there).
pub fn hit_test_nearest(placed: &[Placed], pos: Pos2) -> Option<Pos> {
    hit_test(placed, pos).or_else(|| {
        let first = placed.iter().min_by(|a, b| a.rect.top().total_cmp(&b.rect.top()))?;
        let last = placed.iter().max_by(|a, b| a.rect.bottom().total_cmp(&b.rect.bottom()))?;
        if pos.y >= last.rect.bottom() {
            Some(Pos::new(last.line, last.galley.as_ref().map_or(0, |g| g.job.text.chars().count())))
        } else if pos.y <= first.rect.top() {
            Some(Pos::new(first.line, 0))
        } else {
            None // between paragraphs
        }
    })
}

/// The middle height of the row holding `pos` on screen, if it was drawn.
pub fn row_y(placed: &[Placed], pos: Pos) -> Option<f32> {
    let p = placed.iter().find(|p| p.line == pos.line)?;
    match &p.galley {
        Some(g) => Some(p.origin.y + g.pos_from_cursor(TextLayout::cc(pos.col)).center().y),
        None => Some(p.rect.center().y),
    }
}

/// How fast the text runs while the mouse selects past an edge, in rows a
/// second: slowly near the edge, faster further away, never too fast.
pub fn select_scroll_rows(past_edge: f32) -> f32 {
    if past_edge <= 0.0 { 0.0 } else { (5.0 + past_edge / 150.0 * 25.0).min(30.0) }
}

/// Character column under a mouse click, if it hit a paragraph.
pub fn hit_test(placed: &[Placed], pos: Pos2) -> Option<Pos> {
    // a paragraph under the pointer, else one at the same height (sheets
    // have paragraphs side by side; text has them one under another)
    let p = placed
        .iter()
        .find(|p| p.rect.contains(pos))
        .or_else(|| placed.iter().find(|p| p.rect.y_range().contains(pos.y) && p.rect.left() <= pos.x))
        .or_else(|| placed.iter().find(|p| p.rect.y_range().contains(pos.y)))?;
    let col = match &p.galley {
        Some(g) => usize::from(g.cursor_from_pos(pos - p.origin).index),
        None => 0,
    };
    Some(Pos::new(p.line, col))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stats::Config;

    fn layout(font: &str) -> (TextLayout, egui::FullOutput) {
        let ctx = egui::Context::default();
        crate::settings::apply_fonts(&ctx, &Config { typeface: font.into(), ..Config::default() });
        let out = ctx.run_ui(Default::default(), |_| {});
        let l = TextLayout { ctx, width: 2000.0, font_size: 20.0, spacing: 1.5, indent: false, fields: false, align: Align::Left, view_height: 600.0 };
        (l, out)
    }

    /// Waits until the loader thread has sent the picture in.
    fn wait_for(pics: &mut Pictures, ctx: &egui::Context, path: &Path, side: u32) {
        for _ in 0..500 {
            pics.receive(ctx);
            if pics.items.get(path).is_some_and(|p| p.side >= side) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the picture did not load");
    }

    #[test]
    fn pictures_load_as_big_as_they_are_shown_and_are_let_go() {
        let dir = crate::project::tests_support::temp_dir("pictures");
        let path = dir.join("banner.png");
        image::RgbaImage::from_pixel(3000, 1000, image::Rgba([200, 120, 40, 255])).save(&path).unwrap();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        let mut pics = Pictures::default();
        // a small card: a small picture
        assert!(pics.get_sized(&path, 300.0, &ctx).is_none(), "loads in the background");
        wait_for(&mut pics, &ctx, &path, 512);
        assert_eq!(pics.get_sized(&path, 300.0, &ctx).unwrap().resolution(), [512, 171]);
        // shown bigger: loaded again, bigger (never more than 1600)
        pics.get_sized(&path, 1100.0, &ctx);
        wait_for(&mut pics, &ctx, &path, 1600);
        assert_eq!(pics.get_sized(&path, 1100.0, &ctx).unwrap().resolution(), [1600, 533]);
        assert_eq!(pics.get(&path, &ctx).unwrap().resolution(), [1600, 533]);
        assert_eq!(pics.loaded(), 1);
        // not shown for a while: let go
        pics.items.get_mut(&path).unwrap().used -= FORGET_AFTER;
        pics.receive(&ctx);
        assert_eq!(pics.loaded(), 0);
        // a missing picture fails once, quietly
        let gone = dir.join("gone.png");
        pics.get_sized(&gone, 100.0, &ctx);
        for _ in 0..500 {
            pics.receive(&ctx);
            if pics.failed(&gone) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(pics.failed(&gone));
        assert_eq!(side_for(10.0), 256);
        assert_eq!(side_for(5000.0), 1600);
    }

    /// The gap before and after an emphasised word, in pixels.
    fn gaps(l: &TextLayout, text: &str, word: (usize, usize), shown: bool) -> (f32, f32) {
        let g = l.galley_shown(text, shown);
        let x = |c: usize| g.pos_from_cursor(TextLayout::cc(c)).min.x;
        // "je" ends at 8; the word's letters are [word.0, word.1); "i" follows a space
        let after = text.chars().position(|c| c == 'i').map(|_| text.rfind(" i ").unwrap() + 1).unwrap();
        let after = text[..after].chars().count();
        (x(word.0) - x(8), x(after) - x(word.1))
    }

    const LONG: &str = "Danas je poseban dan. Dok su Nikita i Radagast još spavali u svojim krevetima, Vladis je uranio da osedla konje — zapravo nije ni spavao od uzbudjenja. Na ulaznim vratima čiji drveni prag je bio zatrpan snjegom mogao se osjetiti miris dima i *mokre vune* Vladisovih **čarapa**.";

    /// Left and right edge of every row of a paragraph.
    fn edges(g: &Galley) -> Vec<(f32, f32)> {
        g.rows
            .iter()
            .map(|r| {
                let first = r.glyphs.iter().find(|gl| !gl.chr.is_whitespace()).map_or(0.0, |gl| gl.pos.x);
                let last = r.glyphs.iter().rev().find(|gl| !gl.chr.is_whitespace()).map_or(0.0, |gl| gl.max_x());
                (r.pos.x + first, r.pos.x + last)
            })
            .collect()
    }

    fn row_chars(g: &Galley) -> Vec<usize> {
        g.rows.iter().map(|r| usize::from(r.char_count_including_newline())).collect()
    }

    #[test]
    fn justify_makes_both_edges_straight_and_keeps_the_indent() {
        for f in crate::settings::FONTS.iter() {
            let (mut l, mut out) = layout(f.name);
            l.width = 420.0;
            l.indent = true;
            let left = l.galley_shown(LONG, false);
            l.align = Align::Justify;
            let just = l.galley_shown(LONG, false);
            assert!(just.rows.len() >= 3, "{}: a long paragraph", f.name);
            assert_eq!(row_chars(&just), row_chars(&left), "{}: the same words on each row", f.name);
            let e = edges(&just);
            let indent = (l.font_size * 1.5).round();
            assert!((e[0].0 - indent).abs() <= 1.0, "{}: the first row keeps its indent: {:?}", f.name, e[0]);
            for (i, (a, b)) in e.iter().enumerate() {
                if i + 1 < e.len() {
                    // (a row with one gap and lots of room stays as it was:
                    // a huge hole looks worse than a short row)
                    let r = &left.rows[i];
                    let inner = r.glyphs.iter().map(|gl| gl.chr).skip_while(|c| c.is_whitespace()).collect::<String>().trim_end().matches(' ').count();
                    let room = l.width - edges(&left)[i].1;
                    if inner == 0 || room / inner as f32 >= max_gap(l.width, l.font_size) {
                        assert_eq!(e[i], edges(&left)[i], "{}: row {i} kept", f.name);
                        continue;
                    }
                    assert!((b - l.width).abs() <= 3.0, "{}: row {i} ends at {b}, not at the edge", f.name);
                    if i > 0 {
                        assert!(a.abs() <= 1.0, "{}: row {i} starts at {a}", f.name);
                    }
                } else {
                    // the last row stays as it is (like a book)
                    let (p, q) = (e[i], edges(&left)[i]);
                    assert!((p.0 - q.0).abs() <= 1.0 && (p.1 - q.1).abs() <= 1.0, "{}: the last row {p:?} vs {q:?}", f.name);
                }
            }
            // the bold words drawn over it fall on the same places
            let bold = l.bold_overlay(LONG, false).unwrap();
            assert_eq!(row_chars(&bold), row_chars(&just));
            let x = |g: &Galley, c: usize| g.pos_from_cursor(TextLayout::cc(c)).min.x;
            let star = LONG.chars().count() - 4;
            assert_eq!(x(&bold, star), x(&just, star), "{}", f.name);
            // and every letter is right of the one before it on its row
            let letters: Vec<usize> = LONG.chars().enumerate().filter(|(_, c)| c.is_alphanumeric()).map(|(i, _)| i).collect();
            let y = |c: usize| just.pos_from_cursor(TextLayout::cc(c)).min.y;
            for w in letters.windows(2) {
                if y(w[0]) == y(w[1]) {
                    assert!(x(&just, w[1]) > x(&just, w[0]), "{}: letters {} and {} overlap", f.name, w[0], w[1]);
                }
            }
            out.textures_delta.clear();
        }
    }

    #[test]
    fn short_paragraphs_and_headings_are_not_stretched() {
        let (mut l, mut out) = layout("EB Garamond");
        l.width = 420.0;
        l.align = Align::Justify;
        for text in ["— Starkelja još spava?", "# Polazak", ""] {
            let a = l.galley_shown(text, false);
            l.align = Align::Left;
            let b = l.galley_shown(text, false);
            l.align = Align::Justify;
            assert_eq!(edges(&a), edges(&b), "{text}");
        }
        out.textures_delta.clear();
    }

    #[test]
    fn centred_rows_sit_in_the_middle_and_clicks_find_them() {
        let (mut l, mut out) = layout("EB Garamond");
        l.width = 420.0;
        l.indent = true;
        l.align = Align::Center;
        let g = l.galley_shown(LONG, false);
        for (a, b) in edges(&g) {
            assert!((a + b).abs() <= 2.0, "row from {a} to {b} is not centred");
        }
        // a click on a word gives that word's place in the text
        let origin = pos2(100.0 + 210.0, 50.0);
        let placed = [Placed { line: 3, rect: Rect::from_min_size(pos2(100.0, 50.0), vec2(420.0, g.size().y)), galley: Some(g.clone()), origin }];
        let col = 30;
        let at = origin + g.pos_from_cursor(TextLayout::cc(col)).center().to_vec2() + vec2(0.5, 0.0);
        let hit = hit_test(&placed, at).unwrap();
        assert_eq!(hit.line, 3);
        assert!(hit.col.abs_diff(col) <= 1, "clicked {col}, got {}", hit.col);
        // the row of a place is found again (the text holds still while selecting)
        let y = row_y(&placed, hit).unwrap();
        assert!((y - at.y).abs() <= l.line_height() / 2.0);
        // dragging below the text selects to its end, above it from its start
        let end = hit_test_nearest(&placed, pos2(300.0, 50.0 + g.size().y + 40.0)).unwrap();
        assert_eq!(end, Pos::new(3, LONG.chars().count()));
        assert_eq!(hit_test_nearest(&placed, pos2(300.0, 10.0)).unwrap(), Pos::new(3, 0));
        assert_eq!(hit_test(&placed, pos2(300.0, 10.0)), None, "a click there still hits nothing");
        out.textures_delta.clear();
    }

    #[test]
    fn selecting_past_the_edge_runs_slowly_then_faster() {
        assert_eq!(select_scroll_rows(0.0), 0.0);
        assert_eq!(select_scroll_rows(-5.0), 0.0);
        let near = select_scroll_rows(1.0);
        assert!((5.0..6.0).contains(&near), "just past the edge: about 5 rows a second, got {near}");
        assert!(select_scroll_rows(60.0) > near && select_scroll_rows(60.0) < 30.0);
        assert_eq!(select_scroll_rows(150.0), 30.0);
        assert_eq!(select_scroll_rows(5000.0), 30.0, "never faster than 30 rows a second");
    }

    #[test]
    fn hidden_stars_leave_a_normal_space_around_the_word() {
        for f in crate::settings::FONTS.iter() {
            let (l, mut out) = layout(f.name);
            let (before, after) = gaps(&l, "Rekao je tiho i otišao", (9, 13), false);
            for text in ["Rekao je *tiho* i otišao", "Rekao je **tiho** i otišao", "Rekao je ***tiho*** i otišao"] {
                let n = text[9..].chars().take_while(|c| *c == '*').count();
                let word = (9 + n, 13 + n);
                let (b, a) = gaps(&l, text, word, false);
                assert!((b - before).abs() <= 1.0, "{}: {text}: before {b} vs {before}", f.name);
                // (±1 px: egui puts letters on whole pixels)
                assert!(a >= after - 1.0 && a <= after + l.font_size * 0.3, "{}: {text}: after {a} vs {after}", f.name);
            }
            out.textures_delta.clear();
        }
    }
}
