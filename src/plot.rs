//! The plot board (Space p): every chapter is a column, every scene a card
//! with its point-of-view character, status, one-line summary and words.
//! The notes live at the top of each scene file (see `meta`).
//!
//! Keys: h/l chapters, j/k scenes, Enter opens the scene, s / S next /
//! previous status, p point of view, e summary, J/K move the scene (this is
//! the order in the PDF), Esc, q or Space p closes.

use std::fs;
use std::path::PathBuf;

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::input::{InputResult, LineInput};
use crate::meta::{self, SceneMeta, Status};
use crate::project::{self, Book};
use crate::stats::{self, count_words};
use crate::view::theme;
use crate::vim::{Action, Key, KeyPress};

const COL_W: f32 = 250.0;
const COL_GAP: f32 = 18.0;
const CARD_GAP: f32 = 10.0;

pub struct Card {
    pub path: PathBuf,
    pub name: String,
    pub meta: SceneMeta,
    pub words: usize,
}

pub struct Column {
    pub title: String,
    pub cards: Vec<Card>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Pov,
    Summary,
}

pub enum BoardEvent {
    Open(PathBuf),
    Close,
    /// A scene file was rewritten on disk (reload it if it is open).
    Changed(PathBuf),
    /// Scenes were reordered.
    Reordered,
    Message(String),
    Action(Action),
}

pub struct Board {
    pub cols: Vec<Column>,
    col: usize,
    row: usize,
    scroll: Pos2,
    prompt: Option<(Field, LineInput)>,
    pending: String,
    /// Card rectangles from the last frame: (rect, column, row).
    hits: Vec<(Rect, usize, usize)>,
}

pub fn status_color(s: Status) -> Color32 {
    let t = theme::t();
    match s {
        Status::None => t.faint.gamma_multiply(0.6),
        Status::Idea => Color32::from_rgb(0x9a, 0x86, 0xc8),
        Status::Draft => t.accent,
        Status::Revised => Color32::from_rgb(0x5b, 0x8f, 0xd6),
        Status::Done => t.green,
    }
}

impl Board {
    /// Reads every scene of the book.
    pub fn load(book: &Book, select: Option<&std::path::Path>) -> Board {
        let cols: Vec<Column> = book
            .chapters()
            .into_iter()
            .map(|(title, scenes)| Column {
                title,
                cards: scenes
                    .into_iter()
                    .map(|path| {
                        let text = fs::read_to_string(&path).unwrap_or_default();
                        Card {
                            name: project::display_name(&path, false),
                            meta: meta::parse(&text),
                            words: count_words(&text),
                            path,
                        }
                    })
                    .collect(),
            })
            .collect();
        let mut b = Board { cols, col: 0, row: 0, scroll: Pos2::ZERO, prompt: None, pending: String::new(), hits: Vec::new() };
        // start on the first chapter that has scenes
        b.col = b.cols.iter().position(|c| !c.cards.is_empty()).unwrap_or(0);
        if let Some(p) = select {
            b.select(p);
        }
        b
    }

    fn select(&mut self, path: &std::path::Path) {
        for (c, col) in self.cols.iter().enumerate() {
            if let Some(r) = col.cards.iter().position(|k| k.path == path) {
                self.col = c;
                self.row = r;
            }
        }
    }

    fn selected(&self) -> Option<&Card> {
        self.cols.get(self.col)?.cards.get(self.row)
    }

    pub fn paste(&mut self, s: &str) {
        if let Some((_, input)) = self.prompt.as_mut() {
            input.paste(s);
        }
    }

    /// Writes one note into the selected scene file.
    fn write(&mut self, key: &str, value: &str) -> Vec<BoardEvent> {
        let Some(card) = self.cols.get_mut(self.col).and_then(|c| c.cards.get_mut(self.row)) else { return Vec::new() };
        let text = match fs::read_to_string(&card.path) {
            Ok(t) => t,
            Err(e) => return vec![BoardEvent::Message(format!("cannot read the scene: {e}"))],
        };
        let new = meta::set(&text, key, value);
        if let Err(e) = stats::write_atomic(&card.path, new.as_bytes()) {
            return vec![BoardEvent::Message(format!("cannot save the scene: {e}"))];
        }
        card.meta = meta::parse(&new);
        vec![BoardEvent::Changed(card.path.clone())]
    }

    pub fn handle_key(&mut self, book: &Book, k: KeyPress) -> Vec<BoardEvent> {
        if let Some((field, input)) = self.prompt.as_mut() {
            let field = *field;
            return match input.handle(k) {
                InputResult::Pending => Vec::new(),
                InputResult::Cancel => {
                    self.prompt = None;
                    Vec::new()
                }
                InputResult::Done(text) => {
                    self.prompt = None;
                    self.write(if field == Field::Pov { "pov" } else { "summary" }, &text)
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
                " p" => vec![BoardEvent::Close],
                " e" => vec![BoardEvent::Action(Action::ToggleTree)],
                " m" => vec![BoardEvent::Action(Action::Map)],
                " l" => vec![BoardEvent::Action(Action::Compile)],
                " b" => vec![BoardEvent::Action(Action::Backup)],
                "gg" => {
                    self.row = 0;
                    Vec::new()
                }
                _ => Vec::new(),
            };
        }
        let rows = |b: &Board, c: usize| b.cols.get(c).map_or(0, |c| c.cards.len());
        match c {
            ' ' | 'g' => self.pending = c.to_string(),
            'q' => return vec![BoardEvent::Close],
            'h' if self.col > 0 => {
                self.col -= 1;
                self.row = self.row.min(rows(self, self.col).saturating_sub(1));
            }
            'l' if self.col + 1 < self.cols.len() => {
                self.col += 1;
                self.row = self.row.min(rows(self, self.col).saturating_sub(1));
            }
            'j' => self.row = (self.row + 1).min(rows(self, self.col).saturating_sub(1)),
            'k' => self.row = self.row.saturating_sub(1),
            'G' => self.row = rows(self, self.col).saturating_sub(1),
            'o' => {
                if let Some(card) = self.selected() {
                    return vec![BoardEvent::Open(card.path.clone())];
                }
            }
            's' | 'S' => {
                if let Some(card) = self.selected() {
                    let next = card.meta.status.next(c == 's');
                    return self.write("status", next.name());
                }
            }
            'p' => {
                if let Some(card) = self.selected() {
                    self.prompt = Some((Field::Pov, LineInput::new("point of view:", &card.meta.pov)));
                }
            }
            'e' | 'i' | 'c' => {
                if let Some(card) = self.selected() {
                    self.prompt = Some((Field::Summary, LineInput::new("summary:", &card.meta.summary)));
                }
            }
            'J' | 'K' => {
                let Some(path) = self.selected().map(|c| c.path.clone()) else { return Vec::new() };
                return match project::move_in_order(book, &path, if c == 'J' { 1 } else { -1 }) {
                    Ok(()) => {
                        *self = Board::load(book, Some(&path));
                        vec![BoardEvent::Reordered]
                    }
                    Err(m) => vec![BoardEvent::Message(m)],
                };
            }
            _ => {}
        }
        Vec::new()
    }

    /// A click: select the card; a double click opens it.
    pub fn click(&mut self, pos: Pos2, double: bool) -> Vec<BoardEvent> {
        let Some(&(_, c, r)) = self.hits.iter().find(|(rect, _, _)| rect.contains(pos)) else { return Vec::new() };
        self.col = c;
        self.row = r;
        self.prompt = None;
        if double {
            return vec![BoardEvent::Open(self.cols[c].cards[r].path.clone())];
        }
        Vec::new()
    }

    pub fn scroll_by(&mut self, delta: eframe::egui::Vec2) {
        self.scroll.x = (self.scroll.x - delta.x).max(0.0);
        self.scroll.y = (self.scroll.y - delta.y).max(0.0);
    }

    fn card_height(painter: &Painter, card: &Card) -> (f32, Option<std::sync::Arc<eframe::egui::Galley>>) {
        let summary = (!card.meta.summary.is_empty()).then(|| {
            painter.layout(card.meta.summary.clone(), FontId::proportional(14.0), theme::t().text.gamma_multiply(0.8), COL_W - 28.0)
        });
        let h = 14.0 + 22.0 + 8.0 + 20.0 + summary.as_ref().map_or(0.0, |g| g.size().y + 8.0) + 22.0 + 6.0;
        (h, summary)
    }

    pub fn draw(&mut self, painter: &Painter, area: Rect) {
        let t = theme::t();
        painter.rect_filled(area, 0.0, t.bg);
        let header_h = 96.0;
        painter.text(pos2(area.left() + 28.0, area.top() + 30.0), Align2::LEFT_CENTER, "Plot", FontId::proportional(22.0), t.accent);
        let total: usize = self.cols.iter().flat_map(|c| &c.cards).map(|c| c.words).sum();
        let scenes: usize = self.cols.iter().map(|c| c.cards.len()).sum();
        painter.text(
            pos2(area.left() + 90.0, area.top() + 32.0),
            Align2::LEFT_CENTER,
            format!("{} chapters · {scenes} scenes · {total} words", self.cols.len()),
            FontId::proportional(13.0),
            t.faint,
        );
        let hint = "h j k l move · Enter open · s status · p point of view · e summary · J K reorder · Esc";
        let hint_g = painter.layout(hint.to_string(), FontId::proportional(12.5), t.faint, area.width() - 56.0);
        painter.galley(pos2(area.left() + 28.0, area.top() + 50.0), hint_g, t.faint);

        if self.cols.is_empty() {
            painter.text(area.center(), Align2::CENTER_CENTER, "no chapters yet: add one in the tree (a)", FontId::proportional(15.0), t.faint);
            return;
        }

        // keep the selected card in view
        let content = Rect::from_min_max(pos2(area.left(), area.top() + header_h), pos2(area.right(), area.bottom() - 44.0));
        let col_x = |c: usize| c as f32 * (COL_W + COL_GAP);
        // whole columns only: the first visible column moves with the selection
        let step = COL_W + COL_GAP;
        let fit = (((content.width() - 56.0 + COL_GAP) / step).floor() as usize).max(1);
        let mut first = (self.scroll.x / step).round() as usize;
        first = first.min(self.cols.len().saturating_sub(fit));
        if self.col < first {
            first = self.col;
        }
        if self.col >= first + fit {
            first = self.col + 1 - fit;
        }
        self.scroll.x = first as f32 * step;
        let mut sel_top = 46.0;
        let mut sel_h = 0.0;
        if let Some(col) = self.cols.get(self.col) {
            for (r, card) in col.cards.iter().enumerate() {
                let (h, _) = Self::card_height(painter, card);
                if r == self.row {
                    sel_h = h;
                    break;
                }
                sel_top += h + CARD_GAP;
            }
        }
        if sel_top < self.scroll.y {
            self.scroll.y = (sel_top - 46.0).max(0.0);
        }
        if sel_top + sel_h > self.scroll.y + content.height() - 12.0 {
            self.scroll.y = sel_top + sel_h - content.height() + 12.0;
        }

        let clip = painter.with_clip_rect(content);
        self.hits.clear();
        let origin = pos2(content.left() + 28.0 - self.scroll.x, content.top() - self.scroll.y);
        for (c, col) in self.cols.iter().enumerate() {
            let x = origin.x + col_x(c);
            if x > content.right() || x + COL_W < content.left() {
                continue;
            }
            let words: usize = col.cards.iter().map(|k| k.words).sum();
            let title = clip.layout(col.title.clone(), FontId::proportional(17.0), t.text, COL_W);
            clip.galley(pos2(x, origin.y + 4.0), title, t.text);
            clip.text(
                pos2(x, origin.y + 32.0),
                Align2::LEFT_CENTER,
                format!("{} scenes · {words} words", col.cards.len()),
                FontId::proportional(12.5),
                t.faint,
            );
            let mut y = origin.y + 46.0;
            for (r, card) in col.cards.iter().enumerate() {
                let (h, summary) = Self::card_height(painter, card);
                let rect = Rect::from_min_size(pos2(x, y), vec2(COL_W, h));
                y += h + CARD_GAP;
                if rect.bottom() < content.top() || rect.top() > content.bottom() {
                    continue;
                }
                self.hits.push((rect.intersect(content), c, r));
                let selected = c == self.col && r == self.row;
                clip.rect_filled(rect, 8.0, t.panel);
                let stroke = if selected { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.row) };
                clip.rect_stroke(rect, 8.0, stroke, StrokeKind::Inside);
                // status colour along the left edge
                let sc = status_color(card.meta.status);
                clip.rect_filled(Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(3.0, h - 20.0)), 1.5, sc);

                let left = rect.left() + 14.0;
                let mut cy = rect.top() + 14.0;
                let name = clip.layout(card.name.clone(), FontId::proportional(16.0), t.text, COL_W - 28.0);
                let name_h = name.size().y.min(22.0);
                clip.with_clip_rect(Rect::from_min_size(pos2(left, cy), vec2(COL_W - 28.0, 22.0)).intersect(content))
                    .galley(pos2(left, cy), name, t.text);
                cy += name_h.max(20.0) + 8.0;
                // status chip and point of view
                let status = if card.meta.status == Status::None { "no status" } else { card.meta.status.name() };
                let chip = clip.layout_no_wrap(status.to_string(), FontId::proportional(12.0), sc);
                let chip_rect = Rect::from_min_size(pos2(left, cy), vec2(chip.size().x + 16.0, 20.0));
                clip.rect_filled(chip_rect, 10.0, sc.gamma_multiply(0.18));
                clip.galley(chip_rect.center() - chip.size() / 2.0, chip, sc);
                if !card.meta.pov.is_empty() {
                    clip.text(
                        pos2(chip_rect.right() + 10.0, chip_rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("pov: {}", card.meta.pov),
                        FontId::proportional(13.0),
                        t.faint,
                    );
                }
                cy += 20.0 + 8.0;
                if let Some(g) = summary {
                    let gh = g.size().y;
                    clip.galley(pos2(left, cy), g, t.text);
                    cy += gh + 8.0;
                }
                let _ = cy;
                clip.text(
                    pos2(rect.right() - 14.0, rect.bottom() - 14.0),
                    Align2::RIGHT_CENTER,
                    format!("{} words", card.words),
                    FontId::proportional(12.0),
                    t.faint,
                );
            }
            if col.cards.is_empty() {
                clip.text(pos2(x, origin.y + 64.0), Align2::LEFT_CENTER, "no scenes", FontId::proportional(13.0), t.faint);
            }
        }

        if let Some((_, input)) = &self.prompt {
            let y = area.bottom() - 22.0;
            painter.rect_filled(Rect::from_min_max(pos2(area.left(), area.bottom() - 44.0), area.max), 0.0, t.panel);
            input.draw(painter, pos2(area.left() + 28.0, y), 15.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    fn keys(b: &mut Board, book: &Book, s: &str) -> Vec<BoardEvent> {
        let mut out = Vec::new();
        for c in s.chars() {
            let k = match c {
                '\n' => KeyPress::plain(Key::Enter),
                '\x1b' => KeyPress::plain(Key::Esc),
                c => KeyPress::ch(c),
            };
            out.extend(b.handle_key(book, k));
        }
        out
    }

    #[test]
    fn board_edits_notes_in_scene_files() {
        let root = temp_dir("plot");
        let book = Book::open(&root.join("B")).unwrap();
        let chs = book.root.join(project::CHAPTERS);
        let c1 = project::create(&book, &chs, None, "Polazak").unwrap();
        let s1 = project::create(&book, &c1, None, "Jutro").unwrap();
        let s2 = project::create(&book, &c1, None, "Veče").unwrap();
        fs::write(&s1, "Kao krivac pred sudom.\n").unwrap();
        let c2 = project::create(&book, &chs, Some("Polazak"), "Snijeg").unwrap();
        let _ = c2;

        let mut b = Board::load(&book, None);
        assert_eq!(b.cols.len(), 2);
        assert_eq!(b.cols[0].cards.len(), 2);
        assert_eq!(b.cols[0].cards[0].words, 4);

        keys(&mut b, &book, "ss");
        keys(&mut b, &book, "pVladis\n");
        keys(&mut b, &book, "eVladis leaves home.\n");
        let text = fs::read_to_string(&s1).unwrap();
        assert_eq!(text, "%% pov: Vladis\n%% status: draft\n%% summary: Vladis leaves home.\nKao krivac pred sudom.\n");
        assert_eq!(count_words(&text), 4, "notes are not words");

        // Esc in a prompt cancels only the prompt
        assert!(keys(&mut b, &book, "pX\x1b").is_empty());
        assert_eq!(meta::parse(&fs::read_to_string(&s1).unwrap()).pov, "Vladis");

        // J moves the scene down: the order of the book changes
        keys(&mut b, &book, "J");
        assert_eq!(book.scene_files(), vec![s2.clone(), s1.clone()]);
        assert_eq!(b.selected().unwrap().path, s1, "the moved scene stays selected");

        // moving to an empty chapter and back never panics
        keys(&mut b, &book, "ljjkhhll");
        assert!(matches!(keys(&mut b, &book, "q")[..], [BoardEvent::Close]));
        let mut b = Board::load(&book, Some(&s1));
        assert!(matches!(&keys(&mut b, &book, "\n")[..], [BoardEvent::Open(p)] if *p == s1));
    }
}
