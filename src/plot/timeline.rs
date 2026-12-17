//! The timeline view of the plot page: story time, left to right.
//!
//! Every scene can say when it happens (`when:`, the writer's own words in
//! any time system) and where it stands on the timeline (`at:`, a number
//! that only orders; the writer never types it, dragging sets it). The axis
//! is a row of equal columns, one per moment: scenes in one column happen at
//! the same time, and centuries between two columns take no room.
//!
//! Each plot line is a lane. A scene sits in the lane of its first plot
//! line, with a dot in the others.
//!
//! Branches are not drawn by hand: the "now" line is the longest run of
//! scenes that come in the same order in the book and in the story; any
//! other scene is told out of time, so an arc grows from the place it is
//! read to the past (a flashback) or the future (a flash-forward).
//!
//! A scene without a place gets a guessed one from the book order, drawn
//! hollow so it never looks like a choice.

use super::*;

/// The width of one moment (narrower in a narrow window, down to COL_MIN).
const COL_W: f32 = 180.0;
const COL_MIN: f32 = 136.0;
/// The lane names on the left (and in a narrow window).
const LANE_W: f32 = 150.0;
const LANE_W_NARROW: f32 = 112.0;
/// The moments' labels on top.
const HEAD: f32 = 50.0;
const CARD_H: f32 = 50.0;
const CARD_GAP: f32 = 6.0;
const LANE_PAD: f32 = 9.0;
/// Room under the cards of a lane for the branches and their names.
const ARC_PAD: f32 = 26.0;
/// Two places closer than this are the same moment.
const EPS: f64 = 1e-9;
/// Places closer than this are numbered again (1, 2, 3…).
const TIGHT: f64 = 1e-4;

/// A branch into the past, and one into the future.
pub const PAST: Color32 = Color32::from_rgb(0xa8, 0x8e, 0xd8);
pub const FUTURE: Color32 = Color32::from_rgb(0x4f, 0xb8, 0xaa);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lane {
    Plot(usize),
    /// Scenes in no plot line.
    Loose,
}

/// Scenes told out of time, one after another at one place of the book.
#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    /// The scene on the "now" line it grows from (None: told before the
    /// "now" line starts; it grows from its first scene).
    pub anchor: Option<usize>,
    pub scenes: Vec<usize>,
    pub past: bool,
    /// Before everything on the "now" line: backstory.
    pub before_start: bool,
}

/// What the timeline looks like now (made again after every change).
#[derive(Default)]
pub struct Tl {
    /// Per scene: its place (chosen, or guessed) and whether it is guessed.
    pub pos: Vec<f64>,
    pub guessed: Vec<bool>,
    /// The moments, in order: (place, only guessed scenes).
    pub cols: Vec<(f64, bool)>,
    pub col_of: Vec<usize>,
    pub mark_col: Vec<usize>,
    /// Per moment: the writer's words for it ("" when none).
    pub labels: Vec<String>,
    pub lanes: Vec<Lane>,
    pub lane_of: Vec<usize>,
    /// Per scene: its row inside its lane, when several share a moment.
    pub slot: Vec<usize>,
    pub lane_top: Vec<f32>,
    pub lane_h: Vec<f32>,
    pub height: f32,
    /// Per scene: on the "now" line.
    pub main: Vec<bool>,
    pub branches: Vec<Branch>,
}

/// A card being dragged along the timeline.
pub struct Drag {
    pub scene: usize,
    pub from: Pos2,
    pub now: Pos2,
    pub moving: bool,
}

/// Where a dragged card would land.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Drop {
    /// At the same time as moment k.
    Join(usize),
    /// Between moments k and k + 1.
    Between(usize),
    Before,
    After,
}

/// For each value: the longest run that ends with it, where each value is
/// at least the one before.
fn run_lengths(v: &[f64]) -> Vec<usize> {
    let mut tails: Vec<f64> = Vec::new();
    v.iter()
        .map(|&x| {
            let j = tails.partition_point(|&t| t <= x);
            if j == tails.len() {
                tails.push(x);
            } else {
                tails[j] = x;
            }
            j + 1
        })
        .collect()
}

/// The "now" line: the longest run of placed scenes whose book order is
/// also their story order (equal places may follow each other). Of runs
/// as long, the one that starts first in the book: the opening sets "now".
pub fn main_line(at: &[Option<f64>]) -> Vec<bool> {
    let idx: Vec<usize> = (0..at.len()).filter(|&i| at[i].is_some()).collect();
    let v: Vec<f64> = idx.iter().filter_map(|&i| at[i]).collect();
    let mut out = vec![false; at.len()];
    if v.is_empty() {
        return out;
    }
    // the longest run that starts with each value (backwards, mirrored)
    let back: Vec<f64> = v.iter().rev().map(|x| -x).collect();
    let mut from: Vec<usize> = run_lengths(&back);
    from.reverse();
    let longest = *from.iter().max().unwrap_or(&0);
    let Some(mut cur) = (0..v.len()).find(|&k| from[k] == longest) else { return out };
    out[idx[cur]] = true;
    for j in cur + 1..v.len() {
        if from[cur] > 1 && v[j] >= v[cur] && from[j] == from[cur] - 1 {
            cur = j;
            out[idx[cur]] = true;
        }
    }
    out
}

/// Places for scenes that have none, from the book order: between the
/// "now" scenes around them (`now` holds only those places).
pub fn guess(now: &[Option<f64>]) -> Vec<f64> {
    let n = now.len();
    let mut out = vec![0.0; n];
    let mut i = 0;
    while i < n {
        if let Some(v) = now[i] {
            out[i] = v;
            i += 1;
            continue;
        }
        let start = i;
        while i < n && now[i].is_none() {
            i += 1;
        }
        let run = i - start;
        let lo = now[..start].iter().rev().find_map(|x| *x);
        let hi = match lo {
            Some(l) => now[i..].iter().find_map(|x| x.filter(|v| *v > l)),
            None => now[i..].iter().find_map(|x| *x),
        };
        for k in 0..run {
            let f = (k + 1) as f64;
            out[start + k] = match (lo, hi) {
                (Some(l), Some(h)) => l + (h - l) * f / (run as f64 + 1.0),
                (Some(l), None) => l + f,
                (None, Some(h)) => h - (run - k) as f64,
                (None, None) => (start + k) as f64,
            };
        }
    }
    out
}

/// The scenes told out of time, grouped by the place they are told.
pub fn branches(at: &[Option<f64>], main: &[bool]) -> Vec<Branch> {
    let Some(first) = (0..at.len()).find(|&i| main[i]) else { return Vec::new() };
    let start = (0..at.len()).filter(|&i| main[i]).filter_map(|i| at[i]).fold(f64::INFINITY, f64::min);
    let mut out: Vec<Branch> = Vec::new();
    let mut last_main = None;
    let mut open = false;
    for i in 0..at.len() {
        let Some(v) = at[i] else { continue };
        if main[i] {
            last_main = Some(i);
            open = false;
            continue;
        }
        let from = at[last_main.unwrap_or(first)].unwrap_or(start);
        let past = v < from;
        if open
            && let Some(b) = out.last_mut()
            && b.past == past
            && b.anchor == last_main
        {
            b.scenes.push(i);
            b.before_start &= v < start;
            continue;
        }
        out.push(Branch { anchor: last_main, scenes: vec![i], past, before_start: past && v < start });
        open = true;
    }
    out
}

/// The moment with this place (and kind).
fn find_col(cols: &[(f64, bool)], v: f64, guessed: bool) -> usize {
    let mut j = cols.partition_point(|c| c.0 < v - EPS);
    while j < cols.len() && cols[j].0 <= v + EPS {
        if cols[j].1 == guessed {
            return j;
        }
        j += 1;
    }
    cols.partition_point(|c| c.0 < v - EPS).min(cols.len().saturating_sub(1))
}

/// The part of segment a–b inside `r` (Liang–Barsky), if any.
fn clip_segment(a: Pos2, b: Pos2, r: Rect) -> Option<(Pos2, Pos2)> {
    let d = b - a;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (p, q) in [(-d.x, a.x - r.left()), (d.x, r.right() - a.x), (-d.y, a.y - r.top()), (d.y, r.bottom() - a.y)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let t = q / p;
            if p < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((a + d * t0, a + d * t1))
}

/// A dashed line through `pts`, made only where the painter shows it: a
/// branch can be thousands of points long, nearly all of it off screen.
fn dashed(painter: &Painter, pts: &[Pos2], stroke: Stroke) {
    const ON: f32 = 6.0;
    const OFF: f32 = 4.0;
    let clip = painter.clip_rect().expand(stroke.width + 2.0);
    let mut shapes = Vec::new();
    for w in pts.windows(2) {
        let Some((a, b)) = clip_segment(w[0], w[1], clip) else { continue };
        let len = (b - a).length();
        if len < 0.5 {
            continue;
        }
        let dir = (b - a) / len;
        // dashes counted from the segment's real start: they stay put while scrolling
        let mut d = -((a - w[0]).length() % (ON + OFF));
        while d < len {
            let (s0, s1) = (d.max(0.0), (d + ON).min(len));
            if s1 > s0 {
                shapes.push(eframe::egui::Shape::line_segment([a + dir * s0, a + dir * s1], stroke));
            }
            d += ON + OFF;
        }
    }
    painter.extend(shapes);
}

impl Board {
    // ------------------------------------------------------------------
    // Layout
    // ------------------------------------------------------------------

    /// Makes the timeline again (only after a change).
    pub(super) fn tl_layout(&mut self) {
        self.tl_dirty = false;
        let n = self.scenes.len();
        let at: Vec<Option<f64>> = self.scenes.iter().map(|s| s.meta.at).collect();
        let main = main_line(&at);
        let now: Vec<Option<f64>> = at.iter().zip(&main).map(|(a, m)| if *m { *a } else { None }).collect();
        let g = guess(&now);
        let pos: Vec<f64> = at.iter().zip(&g).map(|(a, g)| a.unwrap_or(*g)).collect();
        let guessed: Vec<bool> = at.iter().map(Option::is_none).collect();

        let mut cols: Vec<(f64, bool)> = (0..n).map(|i| (pos[i], guessed[i])).chain(self.marks.iter().map(|m| (m.at, false))).collect();
        cols.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        cols.dedup_by(|a, b| (a.0 - b.0).abs() < EPS && a.1 == b.1);
        let col_of: Vec<usize> = (0..n).map(|i| find_col(&cols, pos[i], guessed[i])).collect();
        let mark_col: Vec<usize> = self.marks.iter().map(|m| find_col(&cols, m.at, false)).collect();
        let mut labels = vec![String::new(); cols.len()];
        for i in 0..n {
            let w = &self.scenes[i].meta.when;
            if !guessed[i] && !w.is_empty() && labels[col_of[i]].is_empty() {
                labels[col_of[i]] = w.clone();
            }
        }

        // lanes: the plot lines, then the scenes in none
        let mut lanes: Vec<Lane> = (0..self.plots.len()).map(Lane::Plot).collect();
        let mut lane_of = vec![0; n];
        let mut loose = false;
        for (i, s) in self.scenes.iter().enumerate() {
            match s.meta.threads.iter().filter_map(|t| self.plot_index(&t.plot)).min() {
                Some(p) => lane_of[i] = p,
                None => {
                    loose = true;
                    lane_of[i] = self.plots.len();
                }
            }
        }
        if loose || lanes.is_empty() {
            lanes.push(Lane::Loose);
        }
        let mut count: HashMap<(usize, usize), usize> = HashMap::new();
        let mut slot = vec![0; n];
        let mut rows = vec![1usize; lanes.len()];
        for i in 0..n {
            let c = count.entry((lane_of[i], col_of[i])).or_insert(0);
            slot[i] = *c;
            *c += 1;
            rows[lane_of[i]] = rows[lane_of[i]].max(*c);
        }
        let lane_h: Vec<f32> = rows.iter().map(|&r| LANE_PAD + ARC_PAD + r as f32 * CARD_H + (r - 1) as f32 * CARD_GAP).collect();
        let mut lane_top = Vec::with_capacity(lanes.len());
        let mut y = 0.0;
        for h in &lane_h {
            lane_top.push(y);
            y += h;
        }
        let branches = branches(&at, &main);
        self.tl = Tl { pos, guessed, cols, col_of, mark_col, labels, lanes, lane_of, slot, lane_top, lane_h, height: y, main, branches };
    }

    pub(super) fn tl_ready(&mut self) {
        if self.tl_dirty || self.tl.pos.len() != self.scenes.len() {
            self.tl_layout();
        }
    }

    /// A card on the screen (after `draw_timeline` placed the timeline).
    fn card_rect(&self, s: usize) -> Rect {
        let tl = &self.tl;
        let x = self.tl_x + (tl.col_of[s] + 1) as f32 * self.tl_cw - self.tl_scroll.x + 8.0;
        let l = tl.lane_of[s];
        let y = self.tl_y + tl.lane_top[l] - self.tl_scroll.y + LANE_PAD + tl.slot[s] as f32 * (CARD_H + CARD_GAP);
        Rect::from_min_size(pos2(x, y), vec2(self.tl_cw - 16.0, CARD_H))
    }

    fn lane_colour(&self, l: usize) -> Color32 {
        match self.tl.lanes.get(l) {
            Some(Lane::Plot(p)) => self.plots[*p].line.colour,
            _ => theme::t().faint,
        }
    }

    /// The moment under screen position `x`, and how near its edges.
    pub(super) fn drop_at(&self, x: f32) -> Drop {
        let n = self.tl.cols.len();
        let f = (x - self.tl_x + self.tl_scroll.x) / self.tl_cw - 1.0;
        if f < 0.0 || n == 0 {
            return Drop::Before;
        }
        if f >= n as f32 {
            return Drop::After;
        }
        let k = f.floor() as usize;
        let frac = f - k as f32;
        if frac < 0.22 && k > 0 {
            Drop::Between(k - 1)
        } else if frac > 0.78 && k + 1 < n {
            Drop::Between(k)
        } else {
            Drop::Join(k)
        }
    }

    fn place_of(&self, d: Drop) -> f64 {
        let c = &self.tl.cols;
        match d {
            Drop::Join(k) => c[k].0,
            Drop::Between(k) => (c[k].0 + c[k + 1].0) / 2.0,
            Drop::Before => c.first().map_or(0.0, |x| x.0 - 1.0),
            Drop::After => c.last().map_or(0.0, |x| x.0 + 1.0),
        }
    }

    // ------------------------------------------------------------------
    // Changes
    // ------------------------------------------------------------------

    /// Puts scene `s` at place `v`; on a moment with a name it takes that
    /// name (it happens then); between moments it keeps its own words.
    fn set_place(&mut self, s: usize, v: f64, label: Option<String>) -> Vec<BoardEvent> {
        let mut out = self.change_scene(s, |m| {
            m.at = Some(v);
            if let Some(l) = label {
                m.when = l;
            }
        });
        out.extend(self.spread_if_tight());
        out
    }

    /// After many drops between the same two moments the places get too
    /// close: number them all again (1, 2, 3…), order kept. Rare.
    pub(super) fn spread_if_tight(&mut self) -> Vec<BoardEvent> {
        let mut vals: Vec<f64> = self.scenes.iter().filter_map(|s| s.meta.at).chain(self.marks.iter().map(|m| m.at)).collect();
        vals.sort_by(f64::total_cmp);
        vals.dedup_by(|a, b| (*a - *b).abs() < EPS);
        if !vals.windows(2).any(|w| w[1] - w[0] < TIGHT) {
            return Vec::new();
        }
        let new = |v: f64| (vals.partition_point(|x| *x < v - EPS) + 1) as f64;
        let which: Vec<usize> = (0..self.scenes.len()).filter(|&i| self.scenes[i].meta.at.is_some()).collect();
        let mut paths: Vec<PathBuf> = which.iter().map(|&i| meta::sidecar(&self.scenes[i].path)).collect();
        paths.push(self.root.join(plots::TIMELINE));
        self.remember(&paths);
        for &i in &which {
            let v = self.scenes[i].meta.at.unwrap_or(0.0);
            self.scenes[i].meta.at = Some(new(v));
        }
        for m in &mut self.marks {
            m.at = new(m.at);
        }
        let mut out = self.save_scenes(&which);
        out.extend(self.write_marks());
        out
    }

    fn write_marks(&mut self) -> Vec<BoardEvent> {
        self.tl_dirty = true;
        match plots::save_marks(&self.root, &self.marks) {
            Ok(()) => vec![BoardEvent::Changed(self.root.join(plots::TIMELINE))],
            Err(e) => vec![BoardEvent::Message(format!("cannot save the landmarks: {e}"))],
        }
    }

    pub(super) fn change_marks(&mut self, f: impl FnOnce(&mut Vec<Mark>)) -> Vec<BoardEvent> {
        self.remember(&[self.root.join(plots::TIMELINE)]);
        f(&mut self.marks);
        self.write_marks()
    }

    /// One step earlier or later, over the moments that are chosen (never
    /// the guessed ones): from a shared moment to a new one just beside it,
    /// from a moment of its own to the next one, at the same time.
    pub(super) fn nudge(&mut self, s: usize, later: bool) -> Vec<BoardEvent> {
        self.tl_ready();
        let v = self.tl.pos[s];
        let mut others: Vec<f64> = (0..self.scenes.len())
            .filter(|&i| i != s)
            .filter_map(|i| self.scenes[i].meta.at)
            .chain(self.marks.iter().map(|m| m.at))
            .collect();
        others.sort_by(f64::total_cmp);
        others.dedup_by(|a, b| (*a - *b).abs() < EPS);
        let shared = others.iter().any(|o| (o - v).abs() < EPS);
        let before = others.iter().rev().find(|o| **o < v - EPS).copied();
        let after = others.iter().find(|o| **o > v + EPS).copied();
        let (next, step) = if later { (after, 1.0) } else { (before, -1.0) };
        let (place, join) = match (shared, next) {
            (true, Some(n)) => ((v + n) / 2.0, false),
            (true, None) | (false, None) => (v + step, false),
            (false, Some(n)) => (n, true),
        };
        let label = join.then(|| self.tl.labels[find_col(&self.tl.cols, place, false)].clone()).filter(|l| !l.is_empty());
        self.set_place(s, place, label)
    }

    /// What was typed as a scene's time: a name another moment has moves
    /// it there; a scene without a place keeps its guessed one.
    pub(super) fn set_when(&mut self, s: usize, text: String) -> Vec<BoardEvent> {
        self.tl_ready();
        let own = self.tl.col_of[s];
        let lower = text.to_lowercase();
        let target = (!text.is_empty())
            .then(|| (0..self.tl.cols.len()).find(|&k| k != own && self.tl.labels[k].to_lowercase() == lower))
            .flatten()
            .map(|k| self.tl.cols[k].0);
        let guessed = self.tl.pos[s];
        let out = self.change_scene(s, |m| {
            m.when = text.clone();
            if let Some(v) = target {
                m.at = Some(v);
            } else if m.at.is_none() && !text.is_empty() {
                m.at = Some(guessed);
            }
        });
        let mut out = out;
        out.extend(self.spread_if_tight());
        out
    }

    pub(super) fn add_mark(&mut self, name: String, at: f64) -> Vec<BoardEvent> {
        if name.is_empty() {
            return Vec::new();
        }
        self.change_marks(|m| m.push(Mark { name, at }))
    }

    // ------------------------------------------------------------------
    // Keys
    // ------------------------------------------------------------------

    /// The cards of a lane, left to right.
    fn lane_cards(&self, l: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.scenes.len()).filter(|&s| self.tl.lane_of[s] == l).collect();
        v.sort_by_key(|&s| (self.tl.col_of[s], self.tl.slot[s]));
        v
    }

    /// The earliest card (gg).
    pub(super) fn tl_first(&mut self) {
        self.tl_ready();
        if let Some(s) = (0..self.scenes.len()).min_by_key(|&s| (self.tl.col_of[s], self.tl.lane_of[s], self.tl.slot[s])) {
            self.row = s;
        }
    }

    pub(super) fn timeline_key(&mut self, c: char) -> Vec<BoardEvent> {
        self.tl_ready();
        let n = self.scenes.len();
        if n == 0 {
            return if c == 'q' { vec![BoardEvent::Close] } else { Vec::new() };
        }
        let s = self.row.min(n - 1);
        let l = self.tl.lane_of[s];
        match c {
            'q' => return vec![BoardEvent::Close],
            'h' | 'l' => {
                let cards = self.lane_cards(l);
                let i = cards.iter().position(|&x| x == s).unwrap_or(0);
                let j = if c == 'l' { (i + 1).min(cards.len() - 1) } else { i.saturating_sub(1) };
                self.row = cards[j];
            }
            'j' | 'k' => {
                // the nearest card in the next lane that has one
                let col = self.tl.col_of[s];
                let mut m = l;
                loop {
                    m = if c == 'j' { m + 1 } else { m.wrapping_sub(1) };
                    if m >= self.tl.lanes.len() {
                        break;
                    }
                    let cards = self.lane_cards(m);
                    if let Some(&best) = cards.iter().min_by_key(|&&x| self.tl.col_of[x].abs_diff(col)) {
                        self.row = best;
                        break;
                    }
                }
            }
            'G' => {
                if let Some(x) = (0..n).max_by_key(|&x| (self.tl.col_of[x], self.tl.lane_of[x], self.tl.slot[x])) {
                    self.row = x;
                }
            }
            'H' | 'L' => return self.nudge(s, c == 'L'),
            '\n' | 'e' | 'i' => return self.run(Act::When(s), Pos2::ZERO),
            'o' => return vec![BoardEvent::Open(self.scenes[s].path.clone())],
            'x' => return self.run(Act::Unplace(s), Pos2::ZERO),
            'm' => {
                let v = self.tl.pos[s];
                return self.run(Act::AddMark(v), Pos2::ZERO);
            }
            'r' => self.path_on = !self.path_on,
            _ => {}
        }
        Vec::new()
    }

    // ------------------------------------------------------------------
    // Mouse
    // ------------------------------------------------------------------

    pub(super) fn tl_click(&mut self, hit: Hit, double: bool) -> Vec<BoardEvent> {
        match hit {
            Hit::TlCard(s) => {
                let was = self.row;
                self.row = s;
                if double || was == s {
                    return self.run(Act::When(s), Pos2::ZERO);
                }
            }
            Hit::TlMark(m) => {
                let r = self.anchor(Hit::TlMark(m));
                self.start_edit(Edit::Mark(Some(m), self.marks[m].at), r);
            }
            Hit::PathToggle => self.path_on = !self.path_on,
            _ => {}
        }
        Vec::new()
    }

    pub(super) fn tl_right_click(&mut self, pos: Pos2) -> Vec<BoardEvent> {
        self.tl_ready();
        match self.hit(pos) {
            Some(Hit::TlCard(s)) => {
                self.row = s;
                let mut items = vec![
                    Self::item("When does it happen…", Act::When(s)),
                    Self::item("Move earlier", Act::Nudge(s, false)),
                    Self::item("Move later", Act::Nudge(s, true)),
                ];
                if !self.tl.guessed[s] {
                    items.push(Self::item("Back to a guessed place", Act::Unplace(s)));
                }
                items.push(Self::item("Add a landmark at this moment…", Act::AddMark(self.tl.pos[s])));
                items.push(Self::item("Open the scene", Act::Open(s)));
                let name = self.scenes[s].name.clone();
                self.open_menu(&name, items, pos);
            }
            Some(Hit::TlMark(m)) => {
                let items = vec![Self::item("Rename…", Act::RenameMark(m)), Self::item("Delete the landmark", Act::DeleteMark(m))];
                let name = self.marks[m].name.clone();
                self.open_menu(&name, items, pos);
            }
            _ if pos.x > self.tl_x => {
                let at = match self.drop_at(pos.x) {
                    Drop::Join(k) => self.tl.cols[k].0,
                    d => self.place_of(d),
                };
                self.open_menu("This moment", vec![Self::item("Add a landmark here…", Act::AddMark(at))], pos);
            }
            _ => {}
        }
        Vec::new()
    }

    /// Press, hold and let go: dragging a card along the timeline.
    pub(super) fn tl_pointer(&mut self, pos: Pos2, pressed: bool, down: bool) -> Vec<BoardEvent> {
        if self.menu.is_some() || self.edit.is_some() {
            self.drag = None;
            return Vec::new();
        }
        if pressed {
            if let Some(Hit::TlCard(s)) = self.hit(pos) {
                self.drag = Some(Drag { scene: s, from: pos, now: pos, moving: false });
            }
            return Vec::new();
        }
        if down {
            if let Some(d) = self.drag.as_mut() {
                d.now = pos;
                d.moving |= (pos - d.from).length() > 6.0;
            }
            return Vec::new();
        }
        match self.drag.take() {
            Some(d) if d.moving => {
                self.tl_ready();
                let drop = self.drop_at(d.now.x);
                let v = self.place_of(drop);
                let label = match drop {
                    Drop::Join(k) => Some(self.tl.labels[k].clone()).filter(|l| !l.is_empty()),
                    _ => None,
                };
                self.row = d.scene;
                self.follow = false;
                self.set_place(d.scene, v, label)
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn tl_scroll_by(&mut self, delta: eframe::egui::Vec2) {
        self.follow = false;
        // a wheel goes sideways when the lanes fit on the screen
        let (dx, dy) = if self.tl.height + HEAD <= self.tl_view_h && delta.x == 0.0 { (delta.y, 0.0) } else { (delta.x, delta.y) };
        self.tl_scroll.x = (self.tl_scroll.x - dx).max(0.0);
        self.tl_scroll.y = (self.tl_scroll.y - dy).max(0.0);
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    pub(super) fn draw_timeline(&mut self, painter: &Painter, body: Rect) {
        self.tl_ready();
        let t = theme::t();
        let n = self.scenes.len();
        let left = body.left() + PAD;
        // narrow windows: narrower lane names and moments (4 or more show)
        let lw = if body.width() < 760.0 { LANE_W_NARROW } else { LANE_W };
        let cw = ((body.width() - 2.0 * PAD - lw) / 4.0).clamp(COL_MIN, COL_W).floor();
        self.tl_cw = cw;
        self.tl_x = left + lw;
        self.tl_y = body.top() + HEAD;
        self.tl_view_h = body.height();
        let ncols = self.tl.cols.len();
        let content_w = (ncols + 2) as f32 * cw;
        let view = Rect::from_min_max(pos2(self.tl_x, body.top()), pos2(body.right() - 8.0, body.bottom()));
        let rows_view = Rect::from_min_max(pos2(left, self.tl_y), pos2(body.right() - 8.0, body.bottom()));
        let cells_view = Rect::from_min_max(pos2(self.tl_x, self.tl_y), rows_view.max);

        // keep the selected card in view
        if self.follow && self.row < n {
            let cx = (self.tl.col_of[self.row] + 1) as f32 * cw;
            if cx < self.tl_scroll.x {
                self.tl_scroll.x = cx - 20.0;
            } else if cx + cw > self.tl_scroll.x + view.width() {
                self.tl_scroll.x = cx + cw - view.width() + 20.0;
            }
            let l = self.tl.lane_of[self.row];
            let (top, h) = (self.tl.lane_top[l], self.tl.lane_h[l]);
            if top < self.tl_scroll.y {
                self.tl_scroll.y = top;
            } else if top + h > self.tl_scroll.y + cells_view.height() {
                self.tl_scroll.y = top + h - cells_view.height();
            }
        }
        self.tl_scroll.x = self.tl_scroll.x.clamp(0.0, (content_w - view.width()).max(0.0));
        self.tl_scroll.y = self.tl_scroll.y.clamp(0.0, (self.tl.height - cells_view.height() + 20.0).max(0.0));

        let col_x = |k: usize, me: &Board| me.tl_x + (k + 1) as f32 * me.tl_cw - me.tl_scroll.x;
        let visible = |x: f32| x + cw >= view.left() && x <= view.right();
        let cells = painter.with_clip_rect(cells_view);
        let rows = painter.with_clip_rect(rows_view);
        let mut hits: Vec<(Rect, Hit)> = Vec::new();

        // lanes: a faint band each, a line between
        for l in 0..self.tl.lanes.len() {
            let y = self.tl_y + self.tl.lane_top[l] - self.tl_scroll.y;
            let r = Rect::from_min_size(pos2(left, y), vec2(rows_view.width(), self.tl.lane_h[l]));
            if l % 2 == 1 {
                rows.rect_filled(r, 0.0, t.panel.gamma_multiply(0.35));
            }
            rows.line_segment([pos2(left, r.bottom() - 0.5), pos2(rows_view.right(), r.bottom() - 0.5)], Stroke::new(1.0, t.row.gamma_multiply(0.6)));
        }

        // landmarks: a line across every lane
        for (m, mark) in self.marks.iter().enumerate() {
            let x = col_x(self.tl.mark_col[m], self) + cw / 2.0;
            if !visible(x - cw / 2.0) {
                continue;
            }
            dashed(&cells, &[pos2(x, cells_view.top()), pos2(x, cells_view.top() + self.tl.height - self.tl_scroll.y)], Stroke::new(1.2, t.accent.gamma_multiply(0.45)));
            let _ = mark;
        }

        // the reading path: the scenes in the order they are read
        if self.path_on && n > 1 {
            let pts: Vec<Pos2> = (0..n).map(|s| self.card_rect(s).center()).collect();
            for w in pts.windows(2) {
                let (a, b) = (w[0], w[1]);
                if !cells_view.intersects(Rect::from_two_pos(a, b).expand(20.0)) {
                    continue;
                }
                // a soft curve, level where it leaves and where it arrives
                let k = ((b.x - a.x).abs() * 0.45).max(30.0);
                let (c1, c2) = if b.x >= a.x { (a + vec2(k, 0.0), b - vec2(k, 0.0)) } else { (a - vec2(k, 0.0), b + vec2(k, 0.0)) };
                let curve: Vec<Pos2> = (0..=20)
                    .map(|i| {
                        let u = i as f32 / 20.0;
                        let v = (1.0 - u).powi(3) * a.to_vec2() + 3.0 * (1.0 - u).powi(2) * u * c1.to_vec2() + 3.0 * (1.0 - u) * u * u * c2.to_vec2() + u.powi(3) * b.to_vec2();
                        v.to_pos2()
                    })
                    .collect();
                dashed(&cells, &curve, Stroke::new(1.3, t.accent.gamma_multiply(0.45)));
            }
        }

        // a scene in more plot lines: a dot in each of the others
        let mut dots: Vec<(Pos2, Color32)> = Vec::new();
        for s in 0..n {
            let x = col_x(self.tl.col_of[s], self);
            if !visible(x) || self.scenes[s].meta.threads.len() < 2 {
                continue;
            }
            let card = self.card_rect(s);
            for th in &self.scenes[s].meta.threads {
                let Some(p) = self.plot_index(&th.plot) else { continue };
                if p == self.tl.lane_of[s] {
                    continue;
                }
                // over the cards, at the top of the other lane
                let y = self.tl_y + self.tl.lane_top[p] - self.tl_scroll.y + 4.5;
                let dot = pos2(card.center().x, y);
                let edge = if y > card.center().y { card.center_bottom() } else { card.center_top() };
                cells.line_segment([edge, dot], Stroke::new(1.2, t.faint.gamma_multiply(0.6)));
                dots.push((dot, self.plots[p].line.colour));
            }
        }

        // the cards
        let hover = self.hover.and_then(|h| self.hit(h));
        for s in 0..n {
            let r = self.card_rect(s);
            if !cells_view.intersects(r) {
                continue;
            }
            let colour = self.lane_colour(self.tl.lane_of[s]);
            let guessed = self.tl.guessed[s];
            let sc = &self.scenes[s];
            // solid, so the lines behind never show through
            cells.rect_filled(r, 6.0, t.bg);
            if guessed {
                let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                dashed(&cells, &pts, Stroke::new(1.0, t.faint.gamma_multiply(0.7)));
            } else {
                cells.rect_filled(r, 6.0, colour.gamma_multiply(0.18));
                cells.rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 1.5, colour);
            }
            let text_c = if guessed { t.faint } else { t.text };
            let name = Self::fit(painter, &sc.name, 13.5, text_c, r.width() - 46.0);
            cells.galley(pos2(r.left() + 10.0, r.top() + 6.0), name, text_c);
            // the chapter, as a small number on the right
            // its chapter; with the reading path on, its place in the book
            let ch = if self.path_on { format!("{}.", s + 1) } else { format!("{}", sc.chapter + 1) };
            let g = painter.layout_no_wrap(ch, FontId::proportional(10.5), t.faint);
            let badge = Rect::from_min_size(pos2(r.right() - g.size().x - 16.0, r.top() + 6.0), g.size() + vec2(10.0, 4.0));
            let ring = if self.path_on { t.accent.gamma_multiply(0.6) } else { t.faint.gamma_multiply(0.5) };
            cells.rect_stroke(badge, 4.0, Stroke::new(1.0, ring), StrokeKind::Inside);
            cells.galley(badge.center() - g.size() / 2.0, g, t.faint);
            // its own words for the time, or that it has none
            let (when, wc) = if guessed {
                ("no time yet".to_string(), t.faint.gamma_multiply(0.8))
            } else if sc.meta.when.is_empty() {
                ("—".to_string(), t.faint.gamma_multiply(0.7))
            } else {
                (sc.meta.when.clone(), t.faint)
            };
            let g = Self::fit(painter, &when, 12.0, wc, r.width() - 20.0);
            cells.galley(pos2(r.left() + 10.0, r.top() + 28.0), g, wc);
            if s == self.row {
                cells.rect_stroke(r.expand(1.0), 7.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
            } else if hover == Some(Hit::TlCard(s)) {
                cells.rect_stroke(r, 6.0, Stroke::new(1.0, t.faint.gamma_multiply(0.6)), StrokeKind::Inside);
            }
            hits.push((r.intersect(cells_view), Hit::TlCard(s)));
        }

        for (dot, c) in dots {
            cells.circle_filled(dot, 4.5, c);
            cells.circle_stroke(dot, 4.5, Stroke::new(1.5, t.bg));
        }

        // branches: an arc from where a scene is read to when it happens
        for b in &self.tl.branches {
            let from = b.anchor.or_else(|| (0..n).find(|&i| self.tl.main[i]));
            let Some(from) = from else { continue };
            let colour = if b.past { PAST } else { FUTURE };
            let a = self.card_rect(from).center_bottom();
            let first = self.card_rect(b.scenes[0]).center_bottom();
            // just under the lower card, in its lane's room for branches
            let dip = a.y.max(first.y) + ARC_PAD * 0.62;
            let bez = |u: f32| {
                let p0 = a.to_vec2();
                let p1 = vec2(a.x, dip);
                let p2 = vec2(first.x, dip);
                let p3 = first.to_vec2();
                let v = (1.0 - u).powi(3) * p0 + 3.0 * (1.0 - u).powi(2) * u * p1 + 3.0 * (1.0 - u) * u * u * p2 + u.powi(3) * p3;
                v.to_pos2()
            };
            let pts: Vec<Pos2> = (0..=28).map(|i| bez(i as f32 / 28.0)).collect();
            if !cells_view.intersects(Rect::from_points(&pts)) {
                continue;
            }
            dashed(&cells, &pts, Stroke::new(1.8, colour));
            // the arrow into the card
            let tip = first + vec2(0.0, 1.0);
            cells.add(eframe::egui::Shape::convex_polygon(vec![tip, tip + vec2(-5.0, 8.0), tip + vec2(5.0, 8.0)], colour, Stroke::NONE));
            cells.circle_filled(a, 3.5, colour);
            // the rest of the branch, card to card
            for w in b.scenes.windows(2) {
                let (p, q) = (self.card_rect(w[0]).center_bottom(), self.card_rect(w[1]).center_bottom());
                cells.line_segment([p + vec2(0.0, 4.0), q + vec2(0.0, 4.0)], Stroke::new(1.5, colour.gamma_multiply(0.8)));
            }
            let label = if b.before_start {
                "before the story"
            } else if b.past {
                "flashback"
            } else {
                "flash-forward"
            };
            // the name where the branch leaves the story, on its way out
            let g = painter.layout_no_wrap(label.to_string(), FontId::proportional(11.5), colour);
            let w = g.size().x + 14.0;
            let x = if b.past { a.x - 10.0 - w } else { a.x + 10.0 };
            Self::chip(&cells, pos2(x, a.y + 4.0), label, colour, false);
        }

        // a dragged card: where it would land
        if let Some(d) = self.drag.as_ref().filter(|d| d.moving) {
            let drop = self.drop_at(d.now.x);
            let x = match drop {
                Drop::Join(k) => col_x(k, self) + cw / 2.0,
                Drop::Between(k) => col_x(k, self) + cw,
                Drop::Before => col_x(0, self),
                Drop::After => col_x(ncols.saturating_sub(1), self) + cw,
            };
            let line = if matches!(drop, Drop::Join(_)) { t.accent.gamma_multiply(0.35) } else { t.accent };
            cells.line_segment([pos2(x, cells_view.top()), pos2(x, cells_view.bottom())], Stroke::new(2.0, line));
            let mut r = self.card_rect(d.scene);
            r = r.translate(vec2(d.now.x - d.from.x, 0.0));
            cells.rect_filled(r, 6.0, t.panel);
            cells.rect_stroke(r, 6.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
            let g = Self::fit(painter, &self.scenes[d.scene].name, 13.5, t.text, r.width() - 20.0);
            cells.galley(pos2(r.left() + 10.0, r.top() + 6.0), g, t.text);
        }

        // the lane names, over anything scrolled under them
        let names = painter.with_clip_rect(Rect::from_min_max(pos2(body.left(), self.tl_y), pos2(self.tl_x, body.bottom())));
        names.rect_filled(names.clip_rect(), 0.0, t.bg);
        for (l, lane) in self.tl.lanes.iter().enumerate() {
            let y = self.tl_y + self.tl.lane_top[l] - self.tl_scroll.y;
            let (name, c) = match lane {
                Lane::Plot(p) => (self.plots[*p].line.name.as_str(), self.plots[*p].line.colour),
                Lane::Loose if self.plots.is_empty() => ("Scenes", t.faint),
                Lane::Loose => ("In no plot line", t.faint),
            };
            names.circle_filled(pos2(left + 6.0, y + LANE_PAD + 14.0), 5.0, c);
            let g = Self::fit_rows(painter, name, 14.0, t.text, lw - 32.0, 2);
            names.galley(pos2(left + 18.0, y + LANE_PAD + 4.0), g, t.text);
        }
        painter.line_segment([pos2(self.tl_x - 1.0, self.tl_y), pos2(self.tl_x - 1.0, body.bottom())], Stroke::new(1.0, t.row));

        // the moments on top
        let head = painter.with_clip_rect(Rect::from_min_max(pos2(self.tl_x, body.top()), pos2(view.right(), self.tl_y)));
        painter.line_segment([pos2(left, self.tl_y - 0.5), pos2(view.right(), self.tl_y - 0.5)], Stroke::new(1.0, t.row));
        let first_x = col_x(0, self);
        if visible(first_x - cw) {
            head.text(pos2(first_x - 12.0, body.top() + 18.0), Align2::RIGHT_CENTER, "← earlier", FontId::proportional(12.0), t.faint.gamma_multiply(0.7));
        }
        let last_x = col_x(ncols, self);
        if visible(last_x) {
            head.text(pos2(last_x + 12.0, body.top() + 18.0), Align2::LEFT_CENTER, "later →", FontId::proportional(12.0), t.faint.gamma_multiply(0.7));
        }
        for k in 0..ncols {
            let x = col_x(k, self);
            if !visible(x) {
                continue;
            }
            head.line_segment([pos2(x, body.top() + 8.0), pos2(x, self.tl_y - 8.0)], Stroke::new(1.0, t.row.gamma_multiply(0.5)));
            let label = &self.tl.labels[k];
            if !label.is_empty() {
                let g = Self::fit(painter, label, 13.5, t.text, cw - 20.0);
                head.galley(pos2(x + 10.0, body.top() + 18.0 - g.size().y / 2.0), g, t.text);
            } else if self.tl.cols[k].1 {
                head.text(pos2(x + 10.0, body.top() + 18.0), Align2::LEFT_CENTER, "?", FontId::proportional(13.0), t.faint.gamma_multiply(0.6));
            }
        }
        for (m, mark) in self.marks.iter().enumerate() {
            let x = col_x(self.tl.mark_col[m], self);
            if !visible(x) {
                continue;
            }
            let y = body.top() + 38.0;
            let cx = x + 14.0;
            head.add(eframe::egui::Shape::convex_polygon(
                vec![pos2(cx, y - 5.0), pos2(cx + 5.0, y), pos2(cx, y + 5.0), pos2(cx - 5.0, y)],
                t.accent,
                Stroke::NONE,
            ));
            let g = Self::fit(painter, &mark.name, 12.0, t.accent, cw - 34.0);
            let r = Rect::from_min_size(pos2(cx + 10.0, y - g.size().y / 2.0), g.size());
            head.galley(r.min, g, t.accent);
            hits.push((r.union(Rect::from_center_size(pos2(cx, y), vec2(12.0, 12.0))).expand(3.0).intersect(head.clip_rect()), Hit::TlMark(m)));
        }

        // a summary under the card the mouse is on
        if let Some(Hit::TlCard(s)) = hover
            && self.drag.is_none()
            && self.menu.is_none()
            && !self.scenes[s].meta.summary.is_empty()
        {
            let r = self.card_rect(s);
            let g = Self::fit_rows(painter, &self.scenes[s].meta.summary, 12.5, t.text, 260.0, 4);
            let tip = Rect::from_min_size(pos2(r.left(), r.bottom() + 6.0), g.size() + vec2(20.0, 14.0));
            painter.rect_filled(tip, 6.0, t.panel);
            painter.rect_stroke(tip, 6.0, Stroke::new(1.0, t.row), StrokeKind::Inside);
            painter.galley(tip.min + vec2(10.0, 7.0), g, t.text);
        }
        self.hits.extend(hits);
    }

    /// The counts for the title line: placed, guessed, branches.
    pub(crate) fn tl_counts(&mut self) -> (usize, usize, usize) {
        self.tl_ready();
        let guessed = self.tl.guessed.iter().filter(|g| **g).count();
        (self.scenes.len() - guessed, guessed, self.tl.branches.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_now_line_is_the_longest_run_in_both_orders() {
        // book order: Day 1, Day 5 (told early: a flash-forward), Day 2, Day 3
        let at = [Some(1.0), Some(5.0), Some(2.0), Some(3.0)];
        assert_eq!(main_line(&at), vec![true, false, true, true]);
        let b = branches(&at, &main_line(&at));
        assert_eq!(b, vec![Branch { anchor: Some(0), scenes: vec![1], past: false, before_start: false }]);

        // two flashbacks told one after the other, from scene 1: one branch
        let at = [Some(10.0), Some(11.0), Some(-300.0), Some(-299.0), Some(12.0), None, Some(5.0)];
        let main = main_line(&at);
        assert_eq!(main, vec![true, true, false, false, true, false, false]);
        let b = branches(&at, &main);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0], Branch { anchor: Some(1), scenes: vec![2, 3], past: true, before_start: true });
        assert_eq!(b[1], Branch { anchor: Some(4), scenes: vec![6], past: true, before_start: true });

        // a book that opens with a flash-forward: it grows from the first scene
        let at = [Some(100.0), Some(1.0), Some(2.0)];
        let b = branches(&at, &main_line(&at));
        assert_eq!(b, vec![Branch { anchor: None, scenes: vec![0], past: false, before_start: false }]);

        // equal places are one moment, still in order
        assert_eq!(main_line(&[Some(2.0), Some(2.0), Some(3.0)]), vec![true, true, true]);
        assert!(branches(&[None, None], &[false, false]).is_empty());
    }

    #[test]
    fn scenes_without_a_place_get_one_from_the_book_order() {
        assert_eq!(guess(&[None, None, None]), vec![0.0, 1.0, 2.0]);
        assert_eq!(guess(&[Some(1.0), None, Some(2.0)]), vec![1.0, 1.5, 2.0]);
        assert_eq!(guess(&[Some(1.0), None, None, Some(4.0)]), vec![1.0, 2.0, 3.0, 4.0]);
        assert_eq!(guess(&[None, Some(10.0), None]), vec![9.0, 10.0, 11.0]);
    }
}
