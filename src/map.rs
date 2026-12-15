//! The map page (Space m, or the map folder in the tree): the world map as
//! one big picture, and under it a card for every region or city in
//! `worldbuild/map`. A card opens the region's own page (banner and facts).
//!
//! Keys: j/k/h/l move, Enter opens (on the world map: opens the picture in
//! the system viewer, to zoom), a adds a region, Esc, q or Space m closes.
//! Dropping a picture: on the world map it becomes the world map, on a card
//! it becomes that region's banner.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::compile::parse_image;
use crate::input::{InputResult, LineInput};
use crate::project::{self, Book};
use crate::view::{self, Pictures, theme};
use crate::vim::{Action, Key, KeyPress};

const CARD_W: f32 = 250.0;
const GAP: f32 = 18.0;

pub struct Region {
    pub path: PathBuf,
    pub name: String,
    pub banner: Option<String>,
    pub subtitle: String,
}

pub enum MapEvent {
    Open(PathBuf),
    /// Open this picture in the system viewer.
    OpenPicture(PathBuf),
    Close,
    Message(String),
    Action(Action),
    /// Files changed (a region was added).
    Changed,
}

pub struct MapView {
    pub regions: Vec<Region>,
    pub world: Option<String>,
    /// 0 = the world map, 1.. = region cards.
    selected: usize,
    scroll: f32,
    cols: usize,
    prompt: Option<LineInput>,
    pending: String,
    hits: Vec<(Rect, usize)>,
}

/// Reads a region file: its banner and "Type · Realm" for the card.
fn read_region(path: &Path) -> Region {
    let text = fs::read_to_string(path).unwrap_or_default();
    let banner = text.lines().find_map(|l| parse_image(l).map(|(_, p)| p.to_string())).filter(|p| !p.is_empty());
    let field = |key: &str| {
        text.lines()
            .find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.trim().eq_ignore_ascii_case(key).then(|| v.trim().to_string())
            })
            .unwrap_or_default()
    };
    let subtitle = [field("Type"), field("Realm")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    Region { name: project::display_name(path, false), path: path.to_path_buf(), banner, subtitle }
}

impl MapView {
    pub fn load(book: &Book) -> MapView {
        let regions = project::list_dir(&book.map_dir(), false)
            .into_iter()
            .filter(|e| !e.is_dir)
            .map(|e| read_region(&e.path))
            .collect();
        MapView { regions, world: book.world_map(), selected: 0, scroll: 0.0, cols: 1, prompt: None, pending: String::new(), hits: Vec::new() }
    }

    pub fn paste(&mut self, s: &str) {
        if let Some(input) = self.prompt.as_mut() {
            input.paste(s);
        }
    }

    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll - dy).max(0.0);
    }

    /// A picture was dropped on the page (already copied into the book).
    pub fn picture_dropped(&mut self, book: &Book, rel: &str) -> Result<(), String> {
        if self.selected == 0 || self.regions.is_empty() {
            book.set_world_map(rel).map_err(|e| e.to_string())?;
            self.world = Some(rel.to_string());
            return Ok(());
        }
        let region = &mut self.regions[self.selected - 1];
        let text = fs::read_to_string(&region.path).map_err(|e| e.to_string())?;
        let mut done = false;
        let mut lines: Vec<String> = text
            .lines()
            .map(|l| match parse_image(l) {
                Some((alt, _)) if !done => {
                    done = true;
                    format!("![{}]({rel})", if alt.is_empty() { "banner" } else { alt })
                }
                _ => l.to_string(),
            })
            .collect();
        if !done {
            lines.insert(0, format!("![banner]({rel})"));
        }
        crate::stats::write_atomic(&region.path, (lines.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string())?;
        region.banner = Some(rel.to_string());
        Ok(())
    }

    pub fn handle_key(&mut self, book: &Book, k: KeyPress) -> Vec<MapEvent> {
        if let Some(input) = self.prompt.as_mut() {
            return match input.handle(k) {
                InputResult::Pending => Vec::new(),
                InputResult::Cancel => {
                    self.prompt = None;
                    Vec::new()
                }
                InputResult::Done(name) => {
                    self.prompt = None;
                    match project::create(book, &book.map_dir(), None, &name) {
                        Ok(path) => vec![MapEvent::Changed, MapEvent::Open(path)],
                        Err(e) => vec![MapEvent::Message(e)],
                    }
                }
            };
        }
        if k.ctrl {
            return Vec::new();
        }
        let c = match k.key {
            Key::Char(c) => c,
            Key::Left => 'h',
            Key::Right => 'l',
            Key::Up => 'k',
            Key::Down => 'j',
            Key::Enter => 'o',
            Key::Esc => 'q',
            _ => return Vec::new(),
        };
        if !self.pending.is_empty() {
            let seq = format!("{}{c}", self.pending);
            self.pending.clear();
            return match seq.as_str() {
                " m" => vec![MapEvent::Close],
                " e" => vec![MapEvent::Action(Action::ToggleTree)],
                " p" => vec![MapEvent::Action(Action::PlotBoard)],
                " b" => vec![MapEvent::Action(Action::Backup)],
                "gg" => {
                    self.selected = 0;
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        let n = self.regions.len();
        let cols = self.cols.max(1);
        match c {
            ' ' | 'g' => self.pending = c.to_string(),
            'q' => return vec![MapEvent::Close],
            'G' => self.selected = n,
            'j' => {
                self.selected = if self.selected == 0 { (n > 0) as usize } else { (self.selected + cols).min(n) };
            }
            'k' => {
                self.selected = self.selected.saturating_sub(cols);
            }
            'l' if self.selected < n => self.selected += 1,
            'h' if self.selected > 0 => self.selected -= 1,
            'a' => self.prompt = Some(LineInput::new("new region:", "")),
            'o' => {
                if self.selected == 0 {
                    return match &self.world {
                        Some(w) => vec![MapEvent::OpenPicture(book.root.join(w))],
                        None => vec![MapEvent::Message("drop the world map picture on this page".into())],
                    };
                }
                if let Some(r) = self.regions.get(self.selected - 1) {
                    return vec![MapEvent::Open(r.path.clone())];
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Click selects; a click on a card or a double click on the map opens.
    pub fn click(&mut self, book: &Book, pos: Pos2, double: bool) -> Vec<MapEvent> {
        let Some(&(_, i)) = self.hits.iter().find(|(r, _)| r.contains(pos)) else { return Vec::new() };
        self.selected = i;
        if i > 0 || double {
            return self.handle_key(book, KeyPress::plain(Key::Enter));
        }
        Vec::new()
    }

    pub fn draw(&mut self, painter: &Painter, pictures: &mut Pictures, ctx: &egui::Context, book_root: &Path, area: Rect) {
        let t = theme::t();
        painter.rect_filled(area, 0.0, t.bg);
        let cw = (area.width() - 64.0).clamp(200.0, 1100.0);
        let left = (area.center().x - cw / 2.0).round();

        // layout first (sheet coordinates), then scroll so the selection shows
        let title_h = 74.0;
        let world_path = self.world.as_ref().map(|w| book_root.join(w));
        let map_h = match world_path.as_ref().and_then(|p| pictures.size_of(p, ctx)) {
            Some(size) => (cw * size.y / size.x).round(),
            None => (cw * 0.5).round(),
        };
        let cols = (((cw + GAP) / (CARD_W + GAP)).floor() as usize).max(1);
        self.cols = cols;
        let card_w = ((cw - GAP * (cols as f32 - 1.0)) / cols as f32).floor();
        let banner_h = (card_w * 0.45).round();
        let card_h = banner_h + 64.0;
        let regions_top = title_h + map_h + 46.0;
        let card_top = |i: usize| regions_top + 34.0 + (i / cols) as f32 * (card_h + GAP);
        let n = self.regions.len();
        let total = card_top(n) + card_h + 40.0;
        let (sel_top, sel_bottom) =
            if self.selected == 0 { (0.0, title_h + map_h.min(area.height() * 0.6)) } else { (card_top(self.selected - 1), card_top(self.selected - 1) + card_h) };
        if sel_top < self.scroll {
            self.scroll = sel_top;
        }
        if sel_bottom > self.scroll + area.height() - 50.0 {
            self.scroll = sel_bottom - area.height() + 50.0;
        }
        self.scroll = self.scroll.min((total - area.height()).max(0.0));
        let top = area.top() + 24.0 - self.scroll;
        self.hits.clear();

        painter.text(pos2(left, top + 18.0), Align2::LEFT_CENTER, "Map", FontId::proportional(24.0), t.accent);
        let hint = "h j k l move · Enter open · a new region · drop a picture: world map / region banner · Esc";
        let hint_g = painter.layout(hint.to_string(), FontId::proportional(12.5), t.faint, cw);
        painter.galley(pos2(left, top + 36.0), hint_g, t.faint);

        // the world map
        let map_rect = Rect::from_min_size(pos2(left, top + title_h), vec2(cw, map_h));
        if map_rect.intersects(area) {
            view::paint_picture(painter, pictures, ctx, map_rect, world_path.as_deref(), false, 8, "drop the world map picture here");
        }
        if self.selected == 0 {
            painter.rect_stroke(map_rect.expand(4.0), 10.0, Stroke::new(1.5, t.accent), StrokeKind::Outside);
        }
        self.hits.push((map_rect, 0));

        // region and city cards
        let rt = top + regions_top;
        painter.text(pos2(left, rt + 12.0), Align2::LEFT_CENTER, "Regions and cities", FontId::proportional(15.0), t.faint);
        painter.line_segment([pos2(left, rt + 26.0), pos2(left + cw, rt + 26.0)], Stroke::new(1.0, t.row));
        let hover = ctx.input(|i| i.pointer.hover_pos());
        for (i, r) in self.regions.iter().enumerate() {
            let x = left + (i % cols) as f32 * (card_w + GAP);
            let y = top + card_top(i);
            let rect = Rect::from_min_size(pos2(x, y), vec2(card_w, card_h));
            self.hits.push((rect, i + 1));
            if !rect.intersects(area) {
                continue;
            }
            let selected = self.selected == i + 1;
            let hot = hover.is_some_and(|p| rect.contains(p));
            painter.rect_filled(rect, 10.0, t.panel);
            let banner = Rect::from_min_size(rect.min, vec2(card_w, banner_h));
            let path = r.banner.as_ref().map(|b| book_root.join(b));
            view::paint_picture(painter, pictures, ctx, banner.shrink(1.0), path.as_deref(), true, 9, "no banner");
            painter.text(pos2(x + 14.0, banner.bottom() + 20.0), Align2::LEFT_CENTER, &r.name, FontId::proportional(17.0), t.text);
            let sub = if r.subtitle.is_empty() { "region" } else { &r.subtitle };
            painter.text(pos2(x + 14.0, banner.bottom() + 44.0), Align2::LEFT_CENTER, sub, FontId::proportional(13.0), t.faint);
            let stroke = if selected {
                Stroke::new(1.5, t.accent)
            } else if hot {
                Stroke::new(1.0, t.faint)
            } else {
                Stroke::new(1.0, t.row)
            };
            painter.rect_stroke(rect, 10.0, stroke, StrokeKind::Inside);
        }
        if n == 0 {
            painter.text(pos2(left, rt + 56.0), Align2::LEFT_CENTER, "no regions yet: press a to add one", FontId::proportional(14.0), t.faint);
        }

        if let Some(input) = &self.prompt {
            painter.rect_filled(Rect::from_min_max(pos2(area.left(), area.bottom() - 44.0), area.max), 0.0, t.panel);
            input.draw(painter, pos2(area.left() + 28.0, area.bottom() - 22.0), 15.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    #[test]
    fn map_regions_and_pictures() {
        let root = temp_dir("map");
        let book = Book::open(&root.join("B")).unwrap();
        assert!(book.map_dir().is_dir(), "every book has a map folder");
        let mut m = MapView::load(&book);
        assert!(m.regions.is_empty() && m.world.is_none());

        // a: new region, with the region template
        for c in "aSjever\n".chars() {
            let k = if c == '\n' { KeyPress::plain(Key::Enter) } else { KeyPress::ch(c) };
            m.handle_key(&book, k);
        }
        let file = book.map_dir().join("Sjever.txt");
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("![banner]()\n# Sjever\n"));
        assert!(text.contains("Ruled by: "));
        assert_eq!(book.kind_of(&file), project::FileKind::Region);

        let mut m = MapView::load(&book);
        assert_eq!(m.regions.len(), 1);
        // picture on the world map, then on the region card
        m.picture_dropped(&book, "images/world.png").unwrap();
        assert_eq!(MapView::load(&book).world.as_deref(), Some("images/world.png"));
        m.handle_key(&book, KeyPress::ch('j'));
        m.picture_dropped(&book, "images/north.png").unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with("![banner](images/north.png)\n# Sjever\n"));
        assert_eq!(MapView::load(&book).regions[0].banner.as_deref(), Some("images/north.png"));
        // the hidden world map file is not listed as a region
        assert_eq!(project::list_dir(&book.map_dir(), false).len(), 1);
        assert!(matches!(&m.handle_key(&book, KeyPress::plain(Key::Enter))[..], [MapEvent::Open(p)] if *p == file));
        // moving around an almost empty page never panics
        for c in "kkkhhhjjjlllGgg".chars() {
            m.handle_key(&book, KeyPress::ch(c));
        }
    }
}
