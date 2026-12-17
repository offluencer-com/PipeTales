//! The plot page (Space p). Three views of the same notes:
//!
//! - **Grid**: every scene is a row (in book order, under its chapter) and
//!   every plot line a column, like J. K. Rowling's hand-drawn plot grids. A
//!   coloured cell means the scene belongs to that plot line; it holds one
//!   line about what happens to the plot line there, and maybe a role
//!   (setup, clue, red herring, payoff). Empty runs show where a plot line
//!   rests: a long one is marked quietly ("14 scenes").
//! - **One plot line**: only its scenes, in order, so it reads like a story.
//! - **Timeline**: story time, left to right (see `timeline`).
//!
//! Chapters fold (one, or all at once): a folded chapter is one row that
//! still shows how many of its scenes each plot line has.
//!
//! Everything is edited here, by mouse or keys; the notes are written to a
//! hidden file next to each scene (see `meta`), the plot lines to
//! `plots.txt` (see `plots`). Nothing is checked while the page is closed.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::input::{InputResult, LineInput};
use crate::meta::{self, Role, SceneMeta, Status, Thread};
use crate::plots::{self, Mark, PlotLine};
use crate::project::{self, Book, FileKind};
use crate::stats::{self, count_words};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

mod timeline;

// ----------------------------------------------------------------------
// Sizes (points)
// ----------------------------------------------------------------------

const PAD: f32 = 22.0;
const TOP: f32 = 54.0;
/// Room for the app's own status line under the page.
const FOOT: f32 = 30.0;
const HEAD_H: f32 = 50.0;
const ROW_H: f32 = 46.0;
const CHAPTER_H: f32 = 44.0;
/// Scenes sit this far in from their chapter.
const INDENT: f32 = 18.0;
const SCENE_W: f32 = 270.0;
const POV_W: f32 = 112.0;
const STATUS_W: f32 = 96.0;
const PLOT_W: f32 = 184.0;
const NEW_W: f32 = 150.0;
const ONE_W: f32 = 680.0;

// ----------------------------------------------------------------------
// Data
// ----------------------------------------------------------------------

pub struct Scene {
    pub path: PathBuf,
    pub name: String,
    pub chapter: usize,
    pub meta: SceneMeta,
    pub words: usize,
    /// Tasks done and all tasks in the scene's notes (Ctrl+N), if any.
    pub tasks: Option<(usize, usize)>,
}

pub struct Chapter {
    pub title: String,
    /// Its scenes: `first..first + len` in `Board::scenes`.
    pub first: usize,
    pub len: usize,
}

pub struct Plot {
    pub line: PlotLine,
    /// False for a plot line that scenes use but `plots.txt` does not list.
    pub listed: bool,
}

/// What the quiet checks found (computed after loading and every change).
#[derive(Default)]
struct Checks {
    /// Per plot line: its scene count.
    count: Vec<usize>,
    /// Per plot line: long empty runs between two of its scenes, as
    /// (first empty scene, first scene after the run).
    gaps: Vec<Vec<(usize, usize)>>,
    /// Setups with no payoff after them: (scene, plot line).
    unpaid: Vec<(usize, usize)>,
    /// Scenes in no plot line (only when there are plot lines).
    lonely: Vec<usize>,
    /// Plot lines with no scene.
    empty: Vec<usize>,
}

/// A run of this many scenes without a plot line, between two of its
/// scenes, is marked (at least 5, or a tenth of the book).
pub fn gap_limit(scenes: usize) -> usize {
    (scenes / 10).max(5)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum View {
    Grid,
    /// Only the scenes of one plot line.
    One(usize),
    Timeline,
}

/// A column of the grid.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Col {
    Scene,
    Pov,
    Status,
    Plot(usize),
}

#[derive(Clone, Debug, PartialEq)]
enum Edit {
    Note(usize, usize),
    Summary(usize),
    Pov(usize),
    /// None: a new plot line.
    PlotName(Option<usize>),
    Idea(usize),
    /// When a scene happens (timeline).
    When(usize),
    /// A landmark's name (None: a new one, at this place).
    Mark(Option<usize>, f64),
}

struct Editing {
    what: Edit,
    input: LineInput,
    /// Where it is drawn (the cell it belongs to).
    at: Rect,
}

#[derive(Clone, Debug, PartialEq)]
enum Act {
    Add(usize, usize),
    WriteNote(usize, usize),
    SetRole(usize, usize, Role),
    Remove(usize, usize),
    OnlyThis(usize),
    Rename(usize),
    ColourMenu(usize),
    SetColour(usize, Color32),
    Idea(usize),
    MoveLeft(usize),
    MoveRight(usize),
    AskDelete(usize),
    Delete(usize),
    Open(usize),
    Summary(usize),
    SetPov(usize, String),
    OtherPov(usize),
    SetStatus(usize, Status),
    NewPlot,
    When(usize),
    Nudge(usize, bool),
    Unplace(usize),
    AddMark(f64),
    RenameMark(usize),
    DeleteMark(usize),
    Nothing,
}

struct MenuItem {
    label: String,
    dot: Option<Color32>,
    act: Act,
    /// Shown as the current choice.
    on: bool,
}

struct Menu {
    title: String,
    items: Vec<MenuItem>,
    at: Pos2,
    sel: usize,
    rect: Rect,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Tab(View),
    NewPlot,
    /// A chapter's row (click: fold or unfold it).
    Chapter(usize),
    /// "fold all" / "unfold all".
    FoldAll,
    Header(usize),
    Cell(usize, Col),
    /// A footer note: lonely scenes, empty plot lines, setups without payoff.
    Foot(u8),
    Back,
    Idea,
    Entry(usize),
    TlCard(usize),
    TlMark(usize),
    PathToggle,
    /// The search button / field, and its ×.
    Filter,
    FilterClear,
}

pub enum BoardEvent {
    Open(PathBuf),
    Close,
    /// A file was written (back it up); the plot colours may have changed.
    Changed(PathBuf),
    /// Scenes were reordered.
    Reordered,
    Message(String),
}

pub struct Board {
    root: PathBuf,
    pub scenes: Vec<Scene>,
    pub chapters: Vec<Chapter>,
    pub plots: Vec<Plot>,
    characters: Vec<String>,
    pub view: View,
    /// The selected scene and grid column.
    pub row: usize,
    pub col: Col,
    /// In the one-plot view: the selected entry.
    one_sel: usize,
    scroll: Pos2,
    /// Keep the selection in view (after keys, not after the wheel).
    follow: bool,
    /// Grid rows: (top, chapter or scene), and the content height.
    layout: Vec<(f32, Row)>,
    height: f32,
    checks: Checks,
    edit: Option<Editing>,
    menu: Option<Menu>,
    pending: String,
    /// Earlier contents of the files each change wrote (None: no file).
    undo: Vec<Vec<(PathBuf, Option<Vec<u8>>)>>,
    hits: Vec<(Rect, Hit)>,
    hover: Option<Pos2>,
    /// The footer note last jumped to (to go on to the next one).
    foot_next: usize,
    /// Widths of the scene, point of view and status columns (narrower in
    /// a narrow window, so the plot lines keep room).
    w: [f32; 3],
    /// Width of a plot line column (it too gives way, down to 140).
    pw: f32,
    /// Folded chapters, by title (the app keeps them while it runs).
    pub collapsed: HashSet<String>,
    /// Only the scenes with these words are shown (`/`, or the search
    /// button), and the field while it is being typed.
    filter: String,
    filtering: Option<LineInput>,
    /// The folds changed (the app takes a copy).
    pub folds_changed: bool,
    /// The scene asked for when loading was found (its chapter stays open).
    picked: bool,
    /// The timeline: its landmarks, its layout (made again after changes),
    /// the reading path switch, a card being dragged, and where it is.
    marks: Vec<Mark>,
    tl: timeline::Tl,
    tl_dirty: bool,
    pub path_on: bool,
    drag: Option<timeline::Drag>,
    tl_scroll: Pos2,
    tl_x: f32,
    tl_y: f32,
    tl_view_h: f32,
    /// The width of a moment (it follows the window).
    tl_cw: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Chapter(usize),
    Scene(usize),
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

pub fn role_color(r: Role) -> Color32 {
    let t = theme::t();
    match r {
        Role::None => t.faint,
        Role::Setup => Color32::from_rgb(0xd9, 0x9a, 0x4f),
        Role::Clue => Color32::from_rgb(0x5b, 0x8f, 0xd6),
        Role::RedHerring => Color32::from_rgb(0xd0, 0x5c, 0x52),
        Role::Payoff => t.green,
    }
}

/// The names of the book's character pages (for the point of view).
fn characters(book: &Book) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![book.root.join(project::WORLDBUILD)];
    while let Some(dir) = stack.pop() {
        for e in project::list_dir(&dir, false) {
            if e.is_dir {
                stack.push(e.path);
            } else if book.kind_of(&e.path) == FileKind::Character {
                out.push(project::display_name(&e.path, false));
            }
        }
    }
    out.sort_by(|a, b| project::natural_cmp(a, b));
    out.dedup();
    out
}

/// The colours of the plot lines of every scene, for the tree (read from
/// the hidden notes files; no plot lines, nothing to read).
pub fn scene_colours(book: &Book) -> HashMap<PathBuf, Vec<Color32>> {
    let lines = plots::load(&book.root);
    let mut out = HashMap::new();
    for path in book.scene_files() {
        let m = meta::load(&path);
        let colours: Vec<Color32> = m
            .threads
            .iter()
            .map(|t| lines.iter().find(|p| p.name.to_lowercase() == t.plot.to_lowercase()).map_or(plots::UNLISTED, |p| p.colour))
            .collect();
        if !colours.is_empty() {
            out.insert(path, colours);
        }
    }
    out
}

impl Board {
    /// Reads every scene of the book and its notes (tests; the app passes
    /// the word counts it keeps).
    #[cfg(test)]
    pub fn load(book: &Book, select: Option<&Path>) -> Board {
        Self::load_with(book, select, &HashMap::new())
    }

    /// The same, with the word counts the app already keeps (a scene not
    /// among them is read and counted).
    pub fn load_with(book: &Book, select: Option<&Path>, words: &HashMap<PathBuf, usize>) -> Board {
        let mut scenes = Vec::new();
        let mut chapters = Vec::new();
        for (c, (title, files)) in book.chapters().into_iter().enumerate() {
            let first = scenes.len();
            for path in files {
                let words = words.get(&path).copied().unwrap_or_else(|| count_words(&fs::read_to_string(&path).unwrap_or_default()));
                let tasks = crate::notes::tasks(&path);
                scenes.push(Scene { name: project::display_name(&path, false), chapter: c, meta: meta::load(&path), words, tasks, path });
            }
            chapters.push(Chapter { title, first, len: scenes.len() - first });
        }
        let mut b = Board {
            root: book.root.clone(),
            scenes,
            chapters,
            plots: Vec::new(),
            characters: characters(book),
            view: View::Grid,
            row: 0,
            col: Col::Scene,
            one_sel: 0,
            scroll: Pos2::ZERO,
            follow: true,
            layout: Vec::new(),
            height: 0.0,
            checks: Checks::default(),
            edit: None,
            menu: None,
            pending: String::new(),
            undo: Vec::new(),
            hits: Vec::new(),
            hover: None,
            foot_next: 0,
            w: [SCENE_W, POV_W, STATUS_W],
            pw: PLOT_W,
            collapsed: HashSet::new(),
            filter: String::new(),
            filtering: None,
            folds_changed: false,
            picked: false,
            marks: plots::load_marks(&book.root),
            tl: timeline::Tl::default(),
            tl_dirty: true,
            path_on: false,
            drag: None,
            tl_scroll: Pos2::ZERO,
            tl_x: 0.0,
            tl_y: 0.0,
            tl_view_h: 0.0,
            tl_cw: 180.0,
        };
        b.read_plots();
        b.relayout();
        if let Some(p) = select
            && let Some(i) = b.scenes.iter().position(|s| s.path == p)
        {
            b.row = i;
            b.picked = true;
        }
        b
    }

    /// The folds of the last visit; the chapter of the scene being written
    /// stays open.
    pub fn set_collapsed(&mut self, folds: HashSet<String>) {
        self.collapsed = folds;
        if self.picked
            && let Some(sc) = self.scenes.get(self.row)
            && self.collapsed.remove(&self.chapters[sc.chapter].title)
        {
            self.folds_changed = true;
        }
        self.relayout();
    }

    /// Does scene `s` have every word of the filter (in its name, point of
    /// view, status, summary, time or plot lines)?
    fn matches(&self, s: usize) -> bool {
        if self.filter.trim().is_empty() {
            return true;
        }
        let Some(sc) = self.scenes.get(s) else { return false };
        let m = &sc.meta;
        let mut hay = format!("{} {} {} {} {}", sc.name, m.pov, m.status.name(), m.summary, m.when);
        for t in &m.threads {
            hay.push(' ');
            hay.push_str(&t.plot);
            hay.push(' ');
            hay.push_str(&t.note);
            hay.push(' ');
            hay.push_str(t.role.name());
        }
        let hay = hay.to_lowercase();
        self.filter.to_lowercase().split_whitespace().all(|w| hay.contains(w))
    }

    /// How many scenes the filter shows.
    fn shown(&self) -> usize {
        (0..self.scenes.len()).filter(|&s| self.matches(s)).count()
    }

    fn set_filter(&mut self, text: &str) {
        self.filter = text.to_string();
        self.relayout();
        // the selection moves to a scene that is shown
        if !self.matches(self.row)
            && let Some(&s) = self.stops().first()
        {
            self.row = s;
        }
        self.follow = true;
    }

    /// True when scene `s` is hidden in a folded chapter.
    fn folded(&self, s: usize) -> bool {
        self.scenes.get(s).is_some_and(|sc| self.collapsed.contains(&self.chapters[sc.chapter].title))
    }

    /// Where j and k stop: each scene, or a folded chapter (as its first scene).
    fn stops(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for ch in self.chapters.iter().filter(|ch| ch.len > 0) {
            let shown: Vec<usize> = (ch.first..ch.first + ch.len).filter(|&s| self.matches(s)).collect();
            if shown.is_empty() {
                continue;
            }
            if self.collapsed.contains(&ch.title) {
                out.push(shown[0]);
            } else {
                out.extend(shown);
            }
        }
        out
    }

    fn stop_of(&self, s: usize) -> usize {
        if self.folded(s) {
            let ch = &self.chapters[self.scenes[s].chapter];
            (ch.first..ch.first + ch.len).find(|&x| self.matches(x)).unwrap_or(ch.first)
        } else {
            s
        }
    }

    /// Moves the selection `by` stops (j: 1, k: -1).
    fn step(&mut self, by: isize) {
        let stops = self.stops();
        let here = self.stop_of(self.row);
        let i = stops.iter().position(|&x| x == here).unwrap_or(0) as isize;
        let j = (i + by).clamp(0, stops.len() as isize - 1).max(0) as usize;
        if let Some(&s) = stops.get(j) {
            self.row = s;
        }
    }

    /// Folds or unfolds chapter `c`.
    fn fold(&mut self, c: usize, on: bool) {
        let Some(ch) = self.chapters.get(c) else { return };
        let title = ch.title.clone();
        if on {
            self.collapsed.insert(title);
            if self.scenes.get(self.row).is_some_and(|s| s.chapter == c) {
                self.row = self.chapters[c].first;
            }
        } else {
            self.collapsed.remove(&title);
        }
        self.folds_changed = true;
        self.relayout();
    }

    /// Folds every chapter, or (when all are folded) opens them all.
    fn fold_all(&mut self) {
        if self.all_folded() {
            self.collapsed.clear();
        } else {
            self.collapsed = self.chapters.iter().filter(|ch| ch.len > 0).map(|ch| ch.title.clone()).collect();
            self.row = self.stop_of(self.row);
        }
        self.folds_changed = true;
        self.follow = true;
        self.relayout();
    }

    fn all_folded(&self) -> bool {
        self.chapters.iter().filter(|ch| ch.len > 0).all(|ch| self.collapsed.contains(&ch.title))
    }

    /// The plot lines of `plots.txt`, then those only scenes mention.
    fn read_plots(&mut self) {
        self.plots = plots::load(&self.root).into_iter().map(|line| Plot { line, listed: true }).collect();
        for s in &self.scenes {
            for t in &s.meta.threads {
                if self.plot_index(&t.plot).is_none() {
                    self.plots.push(Plot { line: PlotLine { name: t.plot.clone(), colour: plots::UNLISTED, idea: String::new() }, listed: false });
                }
            }
        }
    }

    fn plot_index(&self, name: &str) -> Option<usize> {
        let lower = name.to_lowercase();
        self.plots.iter().position(|p| p.line.name.to_lowercase() == lower)
    }

    /// The scene's place in plot line `p`.
    pub fn thread(&self, s: usize, p: usize) -> Option<&Thread> {
        self.scenes.get(s)?.meta.thread(&self.plots.get(p)?.line.name)
    }

    /// Rows of the grid and the quiet checks, after any change.
    fn relayout(&mut self) {
        self.layout.clear();
        let mut y = 0.0;
        let filtered = !self.filter.trim().is_empty();
        let mut layout = Vec::new();
        for (c, ch) in self.chapters.iter().enumerate() {
            let shown: Vec<usize> = (ch.first..ch.first + ch.len).filter(|&s| self.matches(s)).collect();
            // with a filter, a chapter shows only when some of its scenes do
            if filtered && shown.is_empty() {
                continue;
            }
            layout.push((y, Row::Chapter(c)));
            y += CHAPTER_H;
            if self.collapsed.contains(&ch.title) {
                continue;
            }
            for s in shown {
                layout.push((y, Row::Scene(s)));
                y += ROW_H;
            }
        }
        self.layout = layout;
        self.height = y;
        self.check();
        self.row = self.row.min(self.scenes.len().saturating_sub(1));
        if let Col::Plot(p) = self.col
            && p >= self.plots.len()
        {
            self.col = if self.plots.is_empty() { Col::Scene } else { Col::Plot(self.plots.len() - 1) };
        }
        if let View::One(p) = self.view
            && p >= self.plots.len()
        {
            self.view = View::Grid;
        }
    }

    fn check(&mut self) {
        let n = self.scenes.len();
        let limit = gap_limit(n);
        let mut c = Checks::default();
        for (p, plot) in self.plots.iter().enumerate() {
            let lower = plot.line.name.to_lowercase();
            let ins: Vec<(usize, Role)> = self
                .scenes
                .iter()
                .enumerate()
                .filter_map(|(i, s)| s.meta.threads.iter().find(|t| t.plot.to_lowercase() == lower).map(|t| (i, t.role)))
                .collect();
            c.count.push(ins.len());
            if ins.is_empty() {
                c.empty.push(p);
            }
            c.gaps.push(ins.windows(2).filter(|w| w[1].0 - w[0].0 > limit).map(|w| (w[0].0 + 1, w[1].0)).collect());
            // a setup is paid when a payoff of the same plot line comes later
            let mut paid = false;
            for &(i, role) in ins.iter().rev() {
                match role {
                    Role::Payoff => paid = true,
                    Role::Setup if !paid => c.unpaid.push((i, p)),
                    _ => {}
                }
            }
        }
        c.unpaid.sort();
        self.tl_dirty = true;
        if !self.plots.is_empty() {
            c.lonely = (0..n).filter(|&i| self.scenes[i].meta.threads.is_empty()).collect();
        }
        self.checks = c;
    }

    /// True when Space would start a shortcut (nothing typed, no menu open).
    pub fn is_idle(&self) -> bool {
        self.edit.is_none() && self.menu.is_none() && self.pending.is_empty() && self.filtering.is_none()
    }

    pub fn paste(&mut self, s: &str) {
        if let Some(e) = self.edit.as_mut() {
            e.input.paste(s);
        } else if let Some(f) = self.filtering.as_mut() {
            f.paste(s);
            let text = f.text.clone();
            self.set_filter(&text);
        }
    }

    // ------------------------------------------------------------------
    // Writing (every change can be undone)
    // ------------------------------------------------------------------

    fn remember(&mut self, paths: &[PathBuf]) {
        let snap = paths.iter().map(|p| (p.clone(), fs::read(p).ok())).collect();
        self.undo.push(snap);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
    }

    /// Writes a scene's notes (`before` is remembered for undo).
    fn save_scenes(&mut self, which: &[usize]) -> Vec<BoardEvent> {
        let mut out = Vec::new();
        for &i in which {
            let s = &self.scenes[i];
            match meta::save(&s.path, &s.meta) {
                Ok(()) => out.push(BoardEvent::Changed(meta::sidecar(&s.path))),
                Err(e) => out.push(BoardEvent::Message(format!("cannot save the notes of '{}': {e}", s.name))),
            }
        }
        self.check();
        out
    }

    fn save_plots(&mut self) -> Vec<BoardEvent> {
        let lines: Vec<PlotLine> = self.plots.iter().filter(|p| p.listed).map(|p| p.line.clone()).collect();
        match plots::save(&self.root, &lines) {
            Ok(()) => vec![BoardEvent::Changed(self.root.join(plots::FILE))],
            Err(e) => vec![BoardEvent::Message(format!("cannot save the plot lines: {e}"))],
        }
    }

    /// Changes one scene's notes, remembering them for undo.
    fn change_scene(&mut self, i: usize, f: impl FnOnce(&mut SceneMeta)) -> Vec<BoardEvent> {
        let Some(s) = self.scenes.get(i) else { return Vec::new() };
        let mut m = s.meta.clone();
        f(&mut m);
        if m == s.meta {
            return Vec::new();
        }
        self.remember(&[meta::sidecar(&s.path)]);
        self.scenes[i].meta = m;
        self.save_scenes(&[i])
    }

    /// Makes an unlisted plot line a real one (when the writer edits it).
    fn list(&mut self, p: usize) {
        if !self.plots[p].listed {
            let others: Vec<PlotLine> = self.plots.iter().filter(|p| p.listed).map(|p| p.line.clone()).collect();
            self.plots[p].listed = true;
            self.plots[p].line.colour = plots::next_colour(&others);
        }
    }

    fn add(&mut self, s: usize, p: usize) -> Vec<BoardEvent> {
        let name = self.plots[p].line.name.clone();
        let mut out = Vec::new();
        if !self.plots[p].listed {
            self.remember(&[self.root.join(plots::FILE)]);
            self.list(p);
            out.extend(self.save_plots());
        }
        out.extend(self.change_scene(s, |m| {
            if m.thread(&name).is_none() {
                m.threads.push(Thread { plot: name, role: Role::None, note: String::new() });
            }
        }));
        out
    }

    fn remove(&mut self, s: usize, p: usize) -> Vec<BoardEvent> {
        let name = self.plots[p].line.name.clone();
        let mut out = self.change_scene(s, |m| {
            m.leave(&name);
        });
        if !out.is_empty() {
            out.push(BoardEvent::Message(format!("'{}' left {} (u brings it back)", self.scenes[s].name, name)));
        }
        out
    }

    fn set_thread(&mut self, s: usize, p: usize, f: impl FnOnce(&mut Thread)) -> Vec<BoardEvent> {
        let name = self.plots[p].line.name.clone();
        let mut out = Vec::new();
        if self.thread(s, p).is_none() {
            out.extend(self.add(s, p));
        }
        out.extend(self.change_scene(s, |m| {
            if let Some(t) = m.thread_mut(&name) {
                f(t);
            }
        }));
        out
    }

    fn new_plot(&mut self, name: &str) -> Vec<BoardEvent> {
        let lines: Vec<PlotLine> = self.plots.iter().map(|p| p.line.clone()).collect();
        let name = match plots::check_name(&lines, name, None) {
            Ok(n) => n,
            Err(e) => return vec![BoardEvent::Message(e)],
        };
        self.remember(&[self.root.join(plots::FILE)]);
        let listed: Vec<PlotLine> = self.plots.iter().filter(|p| p.listed).map(|p| p.line.clone()).collect();
        let at = self.plots.iter().filter(|p| p.listed).count();
        self.plots.insert(at, Plot { line: PlotLine { name, colour: plots::next_colour(&listed), idea: String::new() }, listed: true });
        self.col = Col::Plot(at);
        self.follow = true;
        let out = self.save_plots();
        self.relayout();
        out
    }

    fn rename(&mut self, p: usize, name: &str) -> Vec<BoardEvent> {
        let lines: Vec<PlotLine> = self.plots.iter().map(|p| p.line.clone()).collect();
        let name = match plots::check_name(&lines, name, Some(p)) {
            Ok(n) => n,
            Err(e) => return vec![BoardEvent::Message(e)],
        };
        let old = self.plots[p].line.name.clone();
        if old == name {
            return Vec::new();
        }
        let members: Vec<usize> = (0..self.scenes.len()).filter(|&s| self.thread(s, p).is_some()).collect();
        let mut files: Vec<PathBuf> = members.iter().map(|&s| meta::sidecar(&self.scenes[s].path)).collect();
        files.push(self.root.join(plots::FILE));
        self.remember(&files);
        for &s in &members {
            if let Some(t) = self.scenes[s].meta.thread_mut(&old) {
                t.plot = name.clone();
            }
        }
        self.list(p);
        self.plots[p].line.name = name;
        let mut out = self.save_plots();
        out.extend(self.save_scenes(&members));
        out
    }

    fn delete(&mut self, p: usize) -> Vec<BoardEvent> {
        let name = self.plots[p].line.name.clone();
        let members: Vec<usize> = (0..self.scenes.len()).filter(|&s| self.thread(s, p).is_some()).collect();
        let mut files: Vec<PathBuf> = members.iter().map(|&s| meta::sidecar(&self.scenes[s].path)).collect();
        files.push(self.root.join(plots::FILE));
        self.remember(&files);
        for &s in &members {
            self.scenes[s].meta.leave(&name);
        }
        self.plots.remove(p);
        let mut out = self.save_plots();
        out.extend(self.save_scenes(&members));
        self.relayout();
        out.push(BoardEvent::Message(format!("plot line '{name}' deleted; its {} scenes stay (u brings it back)", members.len())));
        out
    }

    fn change_plot(&mut self, p: usize, f: impl FnOnce(&mut PlotLine)) -> Vec<BoardEvent> {
        self.remember(&[self.root.join(plots::FILE)]);
        self.list(p);
        f(&mut self.plots[p].line);
        self.save_plots()
    }

    fn move_plot(&mut self, p: usize, right: bool) -> Vec<BoardEvent> {
        let q = if right { p + 1 } else { p.wrapping_sub(1) };
        if q >= self.plots.len() || !self.plots[q].listed {
            return Vec::new();
        }
        self.remember(&[self.root.join(plots::FILE)]);
        self.list(p);
        self.plots.swap(p, q);
        if self.col == Col::Plot(p) {
            self.col = Col::Plot(q);
        }
        let out = self.save_plots();
        self.relayout();
        out
    }

    /// Puts back the files of the last change.
    fn undo(&mut self) -> Vec<BoardEvent> {
        let Some(snap) = self.undo.pop() else { return vec![BoardEvent::Message("nothing to undo".into())] };
        let mut out = Vec::new();
        for (path, old) in snap {
            let r = match &old {
                Some(bytes) => stats::write_atomic(&path, bytes),
                None => match fs::remove_file(&path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                    _ => Ok(()),
                },
            };
            match r {
                Ok(()) => out.push(BoardEvent::Changed(path)),
                Err(e) => out.push(BoardEvent::Message(format!("cannot undo: {e}"))),
            }
        }
        // read everything again (scenes, plot lines), keep the place
        for s in &mut self.scenes {
            s.meta = meta::load(&s.path);
        }
        self.read_plots();
        self.marks = plots::load_marks(&self.root);
        self.relayout();
        out.push(BoardEvent::Message("undone".into()));
        out
    }

    // ------------------------------------------------------------------
    // Menus and fields
    // ------------------------------------------------------------------

    fn open_menu(&mut self, title: &str, items: Vec<MenuItem>, at: Pos2) {
        if items.is_empty() {
            return;
        }
        let sel = items.iter().position(|i| i.on).unwrap_or(0);
        self.menu = Some(Menu { title: title.to_string(), items, at, sel, rect: Rect::NOTHING });
    }

    fn item(label: &str, act: Act) -> MenuItem {
        MenuItem { label: label.to_string(), dot: None, act, on: false }
    }

    /// The menu of a grid cell (right click, or m).
    fn cell_menu(&mut self, s: usize, col: Col, at: Pos2) {
        let name = self.scenes.get(s).map(|x| x.name.clone()).unwrap_or_default();
        match col {
            Col::Scene => {
                let items = vec![Self::item("Open the scene", Act::Open(s)), Self::item("Write the summary…", Act::Summary(s))];
                self.open_menu(&name, items, at);
            }
            Col::Pov => self.pov_menu(s, at),
            Col::Status => self.status_menu(s, at),
            Col::Plot(p) => {
                let plot = self.plots[p].line.name.clone();
                let mut items = Vec::new();
                match self.thread(s, p).cloned() {
                    None => items.push(Self::item(&format!("Put in {plot}"), Act::Add(s, p))),
                    Some(t) => {
                        items.push(Self::item("Write the line…", Act::WriteNote(s, p)));
                        for r in Role::ALL {
                            let label = if r == Role::None { "no role".to_string() } else { r.name().to_string() };
                            items.push(MenuItem { label, dot: (r != Role::None).then(|| role_color(r)), act: Act::SetRole(s, p, r), on: t.role == r });
                        }
                        items.push(Self::item(&format!("Take out of {plot}"), Act::Remove(s, p)));
                    }
                }
                self.open_menu(&format!("{name} · {plot}"), items, at);
            }
        }
    }

    fn pov_menu(&mut self, s: usize, at: Pos2) {
        let cur = self.scenes[s].meta.pov.clone();
        let mut names = self.characters.clone();
        // points of view already used in the book, also without a page
        for sc in &self.scenes {
            if !sc.meta.pov.is_empty() && !names.iter().any(|n| n.to_lowercase() == sc.meta.pov.to_lowercase()) {
                names.push(sc.meta.pov.clone());
            }
        }
        let mut items: Vec<MenuItem> =
            names.into_iter().map(|n| MenuItem { on: n == cur, act: Act::SetPov(s, n.clone()), label: n, dot: None }).collect();
        items.push(Self::item("Other…", Act::OtherPov(s)));
        if !cur.is_empty() {
            items.push(Self::item("No point of view", Act::SetPov(s, String::new())));
        }
        self.open_menu("Point of view", items, at);
    }

    fn status_menu(&mut self, s: usize, at: Pos2) {
        let cur = self.scenes[s].meta.status;
        let items = Status::ALL
            .into_iter()
            .map(|st| MenuItem {
                label: if st == Status::None { "no status".into() } else { st.name().into() },
                dot: Some(status_color(st)),
                act: Act::SetStatus(s, st),
                on: st == cur,
            })
            .collect();
        self.open_menu("Status", items, at);
    }

    fn header_menu(&mut self, p: usize, at: Pos2) {
        let name = self.plots[p].line.name.clone();
        let items = vec![
            Self::item("Show only this plot line", Act::OnlyThis(p)),
            Self::item("Rename…", Act::Rename(p)),
            Self::item("Colour…", Act::ColourMenu(p)),
            Self::item("Main idea…", Act::Idea(p)),
            Self::item("Move left", Act::MoveLeft(p)),
            Self::item("Move right", Act::MoveRight(p)),
            Self::item("Delete the plot line…", Act::AskDelete(p)),
        ];
        self.open_menu(&name, items, at);
    }

    fn start_edit(&mut self, what: Edit, at: Rect) {
        let (label, text) = match &what {
            Edit::Note(s, p) => ("line:", self.thread(*s, *p).map(|t| t.note.clone()).unwrap_or_default()),
            Edit::Summary(s) => ("summary:", self.scenes[*s].meta.summary.clone()),
            Edit::Pov(s) => ("point of view:", self.scenes[*s].meta.pov.clone()),
            Edit::PlotName(Some(p)) => ("name:", self.plots[*p].line.name.clone()),
            Edit::PlotName(None) => ("new plot line:", String::new()),
            Edit::Idea(p) => ("main idea:", self.plots[*p].line.idea.clone()),
            Edit::When(s) => ("when:", self.scenes[*s].meta.when.clone()),
            Edit::Mark(Some(m), _) => ("landmark:", self.marks[*m].name.clone()),
            Edit::Mark(None, _) => ("new landmark:", String::new()),
        };
        self.menu = None;
        self.edit = Some(Editing { what, input: LineInput::new(label, &text), at });
    }

    /// Where a field for the selected thing goes (the cell, else the top).
    fn anchor(&self, hit: Hit) -> Rect {
        self.hits.iter().find(|(_, h)| *h == hit).map(|(r, _)| *r).unwrap_or(Rect::from_min_size(pos2(PAD, TOP), vec2(400.0, 34.0)))
    }

    fn finish_edit(&mut self, what: Edit, text: String) -> Vec<BoardEvent> {
        let text = text.trim().to_string();
        match what {
            Edit::Note(s, p) => self.set_thread(s, p, |t| t.note = text),
            Edit::Summary(s) => self.change_scene(s, |m| m.summary = text),
            Edit::Pov(s) => self.change_scene(s, |m| m.pov = text),
            Edit::PlotName(Some(p)) => self.rename(p, &text),
            Edit::PlotName(None) => {
                if text.is_empty() {
                    return Vec::new();
                }
                self.new_plot(&text)
            }
            Edit::Idea(p) => self.change_plot(p, |l| l.idea = text),
            Edit::When(s) => self.set_when(s, text),
            Edit::Mark(Some(m), _) => {
                if text.is_empty() || m >= self.marks.len() {
                    return Vec::new();
                }
                self.change_marks(|ms| ms[m].name = text)
            }
            Edit::Mark(None, at) => self.add_mark(text, at),
        }
    }

    fn run(&mut self, act: Act, at: Pos2) -> Vec<BoardEvent> {
        self.menu = None;
        match act {
            Act::Add(s, p) => self.add(s, p),
            Act::WriteNote(s, p) => {
                let r = self.anchor(Hit::Cell(s, Col::Plot(p)));
                self.start_edit(Edit::Note(s, p), r);
                Vec::new()
            }
            Act::SetRole(s, p, r) => self.set_thread(s, p, |t| t.role = r),
            Act::Remove(s, p) => self.remove(s, p),
            Act::OnlyThis(p) => {
                self.show_one(p);
                Vec::new()
            }
            Act::Rename(p) => {
                let r = self.anchor(Hit::Header(p));
                self.start_edit(Edit::PlotName(Some(p)), r);
                Vec::new()
            }
            Act::ColourMenu(p) => {
                let cur = self.plots[p].line.colour;
                let items = plots::COLOURS
                    .iter()
                    .enumerate()
                    .map(|(i, c)| MenuItem { label: format!("colour {}", i + 1), dot: Some(*c), act: Act::SetColour(p, *c), on: *c == cur })
                    .collect();
                self.open_menu("Colour", items, at);
                Vec::new()
            }
            Act::SetColour(p, c) => self.change_plot(p, |l| l.colour = c),
            Act::Idea(p) => {
                let r = if self.view == View::One(p) { self.anchor(Hit::Idea) } else { self.anchor(Hit::Header(p)) };
                self.start_edit(Edit::Idea(p), r);
                Vec::new()
            }
            Act::MoveLeft(p) => self.move_plot(p, false),
            Act::MoveRight(p) => self.move_plot(p, true),
            Act::AskDelete(p) => {
                let n = self.checks.count.get(p).copied().unwrap_or(0);
                let items = vec![
                    Self::item(&format!("Delete — its {n} scenes stay"), Act::Delete(p)),
                    Self::item("Keep it", Act::Nothing),
                ];
                self.open_menu(&format!("Delete '{}'?", self.plots[p].line.name), items, at);
                Vec::new()
            }
            Act::Delete(p) => self.delete(p),
            Act::Open(s) => self.scenes.get(s).map(|x| vec![BoardEvent::Open(x.path.clone())]).unwrap_or_default(),
            Act::Summary(s) => {
                let r = self.anchor(Hit::Cell(s, Col::Scene));
                self.start_edit(Edit::Summary(s), r);
                Vec::new()
            }
            Act::SetPov(s, name) => self.change_scene(s, |m| m.pov = name),
            Act::OtherPov(s) => {
                let r = self.anchor(Hit::Cell(s, Col::Pov));
                self.start_edit(Edit::Pov(s), r);
                Vec::new()
            }
            Act::SetStatus(s, st) => self.change_scene(s, |m| m.status = st),
            Act::NewPlot => {
                let r = self.anchor(Hit::NewPlot);
                self.start_edit(Edit::PlotName(None), r);
                Vec::new()
            }
            Act::When(s) => {
                let r = self.anchor(Hit::TlCard(s));
                self.start_edit(Edit::When(s), r);
                Vec::new()
            }
            Act::Nudge(s, later) => self.nudge(s, later),
            Act::Unplace(s) => self.change_scene(s, |m| m.at = None),
            Act::AddMark(at) => {
                let r = self.anchor(Hit::TlCard(self.row));
                self.start_edit(Edit::Mark(None, at), r);
                Vec::new()
            }
            Act::RenameMark(m) => {
                let r = self.anchor(Hit::TlMark(m));
                self.start_edit(Edit::Mark(Some(m), 0.0), r);
                Vec::new()
            }
            Act::DeleteMark(m) => {
                if m >= self.marks.len() {
                    return Vec::new();
                }
                let name = self.marks[m].name.clone();
                let mut out = self.change_marks(|ms| {
                    ms.remove(m);
                });
                out.push(BoardEvent::Message(format!("landmark '{name}' deleted (u brings it back)")));
                out
            }
            Act::Nothing => Vec::new(),
        }
    }

    fn show_one(&mut self, p: usize) {
        self.view = View::One(p);
        self.scroll = Pos2::ZERO;
        self.follow = true;
        // start on the selected scene, if it is in the plot line
        let entries = self.entries(p);
        self.one_sel = entries.iter().position(|&s| s == self.row).unwrap_or(0);
    }

    /// The scenes of plot line `p`, in order.
    fn entries(&self, p: usize) -> Vec<usize> {
        (0..self.scenes.len()).filter(|&s| self.thread(s, p).is_some()).collect()
    }

    // ------------------------------------------------------------------
    // Keys
    // ------------------------------------------------------------------

    pub fn handle_key(&mut self, book: &Book, k: KeyPress) -> Vec<BoardEvent> {
        if let Some(e) = self.edit.as_mut() {
            return match e.input.handle(k) {
                InputResult::Pending => Vec::new(),
                InputResult::Cancel => {
                    self.edit = None;
                    Vec::new()
                }
                InputResult::Done(text) => {
                    let what = self.edit.take().map(|e| e.what);
                    what.map(|w| self.finish_edit(w, text)).unwrap_or_default()
                }
            };
        }
        if let Some(m) = self.menu.as_mut() {
            match k.key {
                Key::Esc | Key::Char('q') => self.menu = None,
                Key::Down | Key::Char('j') | Key::Tab => m.sel = (m.sel + 1) % m.items.len(),
                Key::Up | Key::Char('k') => m.sel = (m.sel + m.items.len() - 1) % m.items.len(),
                Key::Enter | Key::Char(' ') => {
                    let (act, at) = (m.items[m.sel].act.clone(), m.at);
                    return self.run(act, at);
                }
                _ => {}
            }
            return Vec::new();
        }
        if let Some(f) = self.filtering.as_mut() {
            match f.handle(k) {
                InputResult::Pending => {
                    let text = f.text.clone();
                    self.set_filter(&text);
                }
                InputResult::Done(_) => self.filtering = None,
                InputResult::Cancel => {
                    self.filtering = None;
                    self.set_filter("");
                }
            }
            return Vec::new();
        }
        // Esc first takes the filter away, then closes the page
        if k.key == Key::Esc && !self.filter.is_empty() && self.view != View::Timeline {
            self.set_filter("");
            return Vec::new();
        }
        if k.ctrl {
            if k.key == Key::Char('z') {
                return self.undo();
            }
            return Vec::new();
        }
        if k.key == Key::Char('/') && self.view != View::Timeline && self.edit.is_none() {
            self.filtering = Some(LineInput::new("", &self.filter));
            return Vec::new();
        }
        let c = match k.key {
            Key::Char(c) => c,
            Key::Left => 'h',
            Key::Right => 'l',
            Key::Up => 'k',
            Key::Down => 'j',
            Key::Enter => '\n',
            Key::Esc => 'q',
            Key::Tab => '\t',
            Key::Delete => 'x',
            _ => return Vec::new(),
        };
        self.follow = true;
        if !self.pending.is_empty() {
            let seq = format!("{}{c}", self.pending);
            self.pending.clear();
            if seq == "gg" {
                if self.view == View::Timeline {
                    self.tl_first();
                } else {
                    self.row = self.stops().first().copied().unwrap_or(0);
                }
                self.one_sel = 0;
            }
            return Vec::new();
        }
        match c {
            'g' => {
                self.pending = "g".into();
                return Vec::new();
            }
            'u' => return self.undo(),
            '\t' => {
                self.view = if self.view == View::Grid { View::Timeline } else { View::Grid };
                self.follow = true;
                return Vec::new();
            }
            'n' => {
                self.view = View::Grid;
                return self.run(Act::NewPlot, pos2(PAD, TOP));
            }
            _ => {}
        }
        match self.view {
            View::Grid => self.grid_key(book, c),
            View::One(p) => self.one_key(p, c),
            View::Timeline => self.timeline_key(c),
        }
    }

    /// Keys every view shares for the selected scene.
    fn scene_key(&mut self, book: &Book, c: char) -> Vec<BoardEvent> {
        let s = self.row;
        if s >= self.scenes.len() {
            return Vec::new();
        }
        let at = self.anchor(Hit::Cell(s, Col::Scene)).left_bottom();
        match c {
            'o' => vec![BoardEvent::Open(self.scenes[s].path.clone())],
            's' | 'S' => {
                let next = self.scenes[s].meta.status.next(c == 's');
                self.change_scene(s, |m| m.status = next)
            }
            'p' => {
                let at = self.anchor(Hit::Cell(s, Col::Pov)).left_bottom();
                self.pov_menu(s, at);
                Vec::new()
            }
            'e' | 'i' => self.run(Act::Summary(s), at),
            'J' | 'K' => {
                let path = self.scenes[s].path.clone();
                match project::move_in_order(book, &path, if c == 'J' { 1 } else { -1 }) {
                    Ok(()) => {
                        let view = self.view;
                        let (col, undo, folds) = (self.col, std::mem::take(&mut self.undo), std::mem::take(&mut self.collapsed));
                        let words: HashMap<PathBuf, usize> = self.scenes.iter().map(|s| (s.path.clone(), s.words)).collect();
                        *self = Board::load_with(book, Some(&path), &words);
                        (self.view, self.col, self.undo, self.collapsed) = (view, col, undo, folds);
                        self.relayout();
                        vec![BoardEvent::Reordered]
                    }
                    Err(m) => vec![BoardEvent::Message(m)],
                }
            }
            _ => Vec::new(),
        }
    }

    fn grid_key(&mut self, book: &Book, c: char) -> Vec<BoardEvent> {
        let n = self.scenes.len();
        let cols = 3 + self.plots.len();
        let ci = |c: Col| match c {
            Col::Scene => 0,
            Col::Pov => 1,
            Col::Status => 2,
            Col::Plot(p) => 3 + p,
        };
        let from = |i: usize| match i {
            0 => Col::Scene,
            1 => Col::Pov,
            2 => Col::Status,
            i => Col::Plot(i - 3),
        };
        // a folded chapter: Enter opens it; what works on one scene waits
        if self.folded(self.row) {
            match c {
                '\n' => {
                    let ch = self.scenes[self.row].chapter;
                    self.fold(ch, false);
                    return Vec::new();
                }
                'x' | 'a' | 'r' | 'm' | 'e' | 'i' | 's' | 'S' | 'p' | 'o' | 'J' | 'K' => return Vec::new(),
                _ => {}
            }
        }
        match c {
            'q' => return vec![BoardEvent::Close],
            'h' => self.col = from(ci(self.col).saturating_sub(1)),
            'l' => self.col = from((ci(self.col) + 1).min(cols - 1)),
            'j' => self.step(1),
            'k' => self.step(-1),
            'G' => self.row = self.stops().last().copied().unwrap_or(0),
            'c' | 'z' => {
                if let Some(sc) = self.scenes.get(self.row) {
                    let ch = sc.chapter;
                    let on = !self.folded(self.row);
                    self.fold(ch, on);
                }
            }
            'C' | 'Z' => self.fold_all(),
            '0' => self.col = Col::Scene,
            '$' => self.col = from(cols - 1),
            '\n' => {
                let s = self.row;
                if s >= n {
                    return Vec::new();
                }
                let cell = self.anchor(Hit::Cell(s, self.col));
                return match self.col {
                    Col::Scene => vec![BoardEvent::Open(self.scenes[s].path.clone())],
                    Col::Pov => {
                        self.pov_menu(s, cell.left_bottom());
                        Vec::new()
                    }
                    Col::Status => {
                        self.status_menu(s, cell.left_bottom());
                        Vec::new()
                    }
                    Col::Plot(p) => {
                        let mut out = Vec::new();
                        if self.thread(s, p).is_none() {
                            out = self.add(s, p);
                        }
                        self.start_edit(Edit::Note(s, p), cell);
                        out
                    }
                };
            }
            'x' => {
                if let Col::Plot(p) = self.col
                    && self.thread(self.row, p).is_some()
                {
                    return self.remove(self.row, p);
                }
            }
            'a' => {
                if let Col::Plot(p) = self.col
                    && self.row < n
                {
                    return self.add(self.row, p);
                }
            }
            'r' => {
                if let Col::Plot(p) = self.col
                    && self.row < n
                {
                    let next = self.thread(self.row, p).map_or(Role::Setup, |t| t.role.next());
                    return self.set_thread(self.row, p, |t| t.role = next);
                }
            }
            'm' => {
                if self.row < n {
                    let at = self.anchor(Hit::Cell(self.row, self.col)).left_bottom();
                    self.cell_menu(self.row, self.col, at);
                }
            }
            'f' | 'v' => {
                if let Col::Plot(p) = self.col {
                    self.show_one(p);
                }
            }
            'R' => {
                if let Col::Plot(p) = self.col {
                    return self.run(Act::Rename(p), Pos2::ZERO);
                }
            }
            'H' | 'L' => {
                if let Col::Plot(p) = self.col {
                    return self.move_plot(p, c == 'L');
                }
            }
            c => return self.scene_key(book, c),
        }
        Vec::new()
    }

    fn one_key(&mut self, p: usize, c: char) -> Vec<BoardEvent> {
        let entries = self.entries(p);
        self.one_sel = self.one_sel.min(entries.len().saturating_sub(1));
        let cur = entries.get(self.one_sel).copied();
        if let Some(s) = cur {
            self.row = s;
        }
        match c {
            'q' => {
                self.view = View::Grid;
                self.col = Col::Plot(p);
            }
            'j' => self.one_sel = (self.one_sel + 1).min(entries.len().saturating_sub(1)),
            'k' => self.one_sel = self.one_sel.saturating_sub(1),
            'G' => self.one_sel = entries.len().saturating_sub(1),
            '\n' | 'e' => {
                if let Some(s) = cur {
                    let r = self.anchor(Hit::Entry(s));
                    self.start_edit(Edit::Note(s, p), r);
                }
            }
            'o' => return cur.map(|s| vec![BoardEvent::Open(self.scenes[s].path.clone())]).unwrap_or_default(),
            'r' => {
                if let Some(s) = cur {
                    let next = self.thread(s, p).map_or(Role::Setup, |t| t.role.next());
                    return self.set_thread(s, p, |t| t.role = next);
                }
            }
            'x' => return cur.map(|s| self.remove(s, p)).unwrap_or_default(),
            'I' => return self.run(Act::Idea(p), Pos2::ZERO),
            _ => {}
        }
        Vec::new()
    }

    // ------------------------------------------------------------------
    // Mouse
    // ------------------------------------------------------------------

    fn hit(&self, pos: Pos2) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, h)| *h)
    }

    /// A click: select; on an empty plot cell, put the scene in the plot
    /// line; a double click opens the scene or writes the line.
    pub fn click(&mut self, pos: Pos2, double: bool) -> Vec<BoardEvent> {
        if let Some(m) = &self.menu {
            if m.rect.contains(pos) {
                let row = ((pos.y - m.rect.top() - Self::menu_title_h(m)) / 30.0).floor();
                if row >= 0.0 && (row as usize) < m.items.len() {
                    let (act, at) = (m.items[row as usize].act.clone(), m.at);
                    return self.run(act, at);
                }
                return Vec::new();
            }
            self.menu = None;
            return Vec::new();
        }
        if let Some(e) = &self.edit {
            if e.at.contains(pos) {
                return Vec::new();
            }
            // clicking elsewhere keeps what was typed
            let e = self.edit.take().expect("checked");
            return self.finish_edit(e.what, e.input.text);
        }
        self.follow = false;
        let hit = self.hit(pos);
        if self.filtering.is_some() && hit != Some(Hit::Filter) {
            self.filtering = None;
        }
        let Some(hit) = hit else { return Vec::new() };
        match hit {
            Hit::Tab(v) => {
                self.view = v;
                self.follow = true;
            }
            Hit::TlCard(_) | Hit::TlMark(_) | Hit::PathToggle => return self.tl_click(hit, double),
            Hit::Filter => {
                if self.filtering.is_none() {
                    self.filtering = Some(LineInput::new("", &self.filter));
                }
            }
            Hit::FilterClear => {
                self.filtering = None;
                self.set_filter("");
            }
            Hit::Chapter(c) => {
                let on = !self.collapsed.contains(&self.chapters[c].title);
                if self.chapters[c].len > 0 {
                    self.fold(c, on);
                    self.row = self.chapters[c].first;
                }
            }
            Hit::FoldAll => self.fold_all(),
            Hit::NewPlot => return self.run(Act::NewPlot, pos),
            Hit::Header(p) => {
                self.col = Col::Plot(p);
                if double {
                    self.show_one(p);
                } else {
                    self.header_menu(p, pos);
                }
            }
            Hit::Cell(s, col) => {
                let was = (self.row, self.col);
                self.row = s;
                self.col = col;
                match col {
                    Col::Scene if double => return vec![BoardEvent::Open(self.scenes[s].path.clone())],
                    Col::Pov => self.pov_menu(s, pos),
                    Col::Status => self.status_menu(s, pos),
                    Col::Plot(p) => {
                        if self.thread(s, p).is_none() {
                            return self.add(s, p);
                        }
                        if double || was == (s, col) {
                            let r = self.anchor(Hit::Cell(s, col));
                            self.start_edit(Edit::Note(s, p), r);
                        }
                    }
                    _ => {}
                }
            }
            Hit::Foot(kind) => self.jump(kind),
            Hit::Back => {
                if let View::One(p) = self.view {
                    self.view = View::Grid;
                    self.col = Col::Plot(p);
                    self.follow = true;
                }
            }
            Hit::Idea => {
                if let View::One(p) = self.view {
                    return self.run(Act::Idea(p), pos);
                }
            }
            Hit::Entry(s) => {
                let View::One(p) = self.view else { return Vec::new() };
                let entries = self.entries(p);
                let was = self.row;
                self.one_sel = entries.iter().position(|&e| e == s).unwrap_or(0);
                self.row = s;
                if double || was == s {
                    let r = self.anchor(Hit::Entry(s));
                    self.start_edit(Edit::Note(s, p), r);
                }
            }
        }
        Vec::new()
    }

    /// A right click: the menu of what is under the pointer.
    pub fn right_click(&mut self, pos: Pos2) -> Vec<BoardEvent> {
        self.menu = None;
        if let Some(e) = self.edit.take() {
            return self.finish_edit(e.what, e.input.text);
        }
        if self.view == View::Timeline {
            return self.tl_right_click(pos);
        }
        match self.hit(pos) {
            Some(Hit::Cell(s, col)) => {
                self.row = s;
                self.col = col;
                self.cell_menu(s, col, pos);
            }
            Some(Hit::Header(p)) => self.header_menu(p, pos),
            Some(Hit::Entry(s)) => {
                if let View::One(p) = self.view {
                    self.row = s;
                    self.cell_menu(s, Col::Plot(p), pos);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Goes to the next scene a footer note is about.
    fn jump(&mut self, kind: u8) {
        let places: Vec<(usize, Col)> = match kind {
            0 => self.checks.lonely.iter().map(|&s| (s, Col::Scene)).collect(),
            1 => self.checks.empty.iter().map(|&p| (self.row, Col::Plot(p))).collect(),
            _ => self.checks.unpaid.iter().map(|&(s, p)| (s, Col::Plot(p))).collect(),
        };
        if places.is_empty() {
            return;
        }
        let (s, col) = places[self.foot_next % places.len()];
        self.foot_next += 1;
        if self.folded(s) {
            let ch = self.scenes[s].chapter;
            self.fold(ch, false);
        }
        self.view = View::Grid;
        self.row = s;
        self.col = col;
        self.follow = true;
    }

    /// The primary button: pressed, held, or let go (dragging on the timeline).
    pub fn pointer(&mut self, pos: Pos2, pressed: bool, down: bool) -> Vec<BoardEvent> {
        if self.view == View::Timeline {
            return self.tl_pointer(pos, pressed, down);
        }
        self.drag = None;
        Vec::new()
    }

    pub fn scroll_by(&mut self, delta: eframe::egui::Vec2) {
        if self.view == View::Timeline {
            return self.tl_scroll_by(delta);
        }
        self.follow = false;
        self.scroll.x = (self.scroll.x - delta.x).max(0.0);
        self.scroll.y = (self.scroll.y - delta.y).max(0.0);
    }

    /// Where the pointer is (for the faint + on an empty cell).
    pub fn hover(&mut self, pos: Option<Pos2>) {
        self.hover = pos;
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    pub fn draw(&mut self, painter: &Painter, area: Rect) {
        let t = theme::t();
        painter.rect_filled(area, 0.0, t.bg);
        self.hits.clear();
        self.draw_top(painter, area);
        let body = Rect::from_min_max(pos2(area.left(), area.top() + TOP), pos2(area.right(), area.bottom() - FOOT));
        if self.scenes.is_empty() {
            painter.text(body.center(), Align2::CENTER_CENTER, "no scenes yet: add a chapter and a scene in the tree (a)", FontId::proportional(15.0), t.faint);
            return;
        }
        match self.view {
            View::Grid => self.draw_grid(painter, body),
            View::One(p) => self.draw_one(painter, body, p),
            View::Timeline => self.draw_timeline(painter, body),
        }
        self.draw_edit(painter, area);
        self.draw_menu(painter, area);
    }

    /// The title line: what the book holds on the left, the quiet notes
    /// (click one to go there) on the right.
    fn draw_top(&mut self, painter: &Painter, area: Rect) {
        let t = theme::t();
        let x = area.left() + PAD;
        let y = area.top() + 28.0;
        let title = painter.text(pos2(x, y), Align2::LEFT_CENTER, "Plot", FontId::proportional(22.0), t.accent);
        // the two views, as one small switch
        let mut tx = title.right() + 18.0;
        for (label, v) in [("Grid", View::Grid), ("Timeline", View::Timeline)] {
            let on = self.view == v || (v == View::Grid && matches!(self.view, View::One(_)));
            let g = painter.layout_no_wrap(label.to_string(), FontId::proportional(13.5), if on { t.text } else { t.faint });
            let r = Rect::from_min_size(pos2(tx, y - 12.0), vec2(g.size().x + 22.0, 26.0));
            if on {
                painter.rect_filled(r, 13.0, t.panel);
                painter.rect_stroke(r, 13.0, Stroke::new(1.0, t.row), StrokeKind::Inside);
            }
            painter.galley(r.center() - g.size() / 2.0, g, t.text);
            self.hits.push((r, Hit::Tab(v)));
            tx = r.right() + 2.0;
        }
        // the filter: a search button, or the field with what is looked for
        if self.view != View::Timeline {
            tx += 8.0;
            let active = self.filtering.is_some() || !self.filter.is_empty();
            let w = if active { 210.0 } else { 30.0 };
            let r = Rect::from_min_size(pos2(tx, y - 13.0), vec2(w, 26.0));
            let hot = self.hover.is_some_and(|p| r.contains(p));
            if active {
                painter.rect(r, 13.0, t.bg, Stroke::new(1.0, if self.filtering.is_some() { t.accent.gamma_multiply(0.7) } else { t.row }), StrokeKind::Inside);
            } else if hot {
                painter.rect_filled(r, 13.0, t.panel);
            }
            let icon_font = FontId::new(13.0, eframe::egui::FontFamily::Name(crate::tree::ICONS.into()));
            painter.text(pos2(r.left() + 15.0, r.center().y), Align2::CENTER_CENTER, crate::icons::SEARCH.to_string(), icon_font.clone(), if active || hot { t.text } else { t.faint });
            if active {
                let field = Rect::from_min_max(pos2(r.left() + 28.0, r.top()), pos2(r.right() - 26.0, r.bottom()));
                match &self.filtering {
                    Some(f) => f.draw_in(painter, field, 13.5),
                    None => {
                        let g = Self::fit(painter, &self.filter, 13.5, t.text, field.width());
                        painter.galley(pos2(field.left(), field.center().y - g.size().y / 2.0), g, t.text);
                    }
                }
                let x = Rect::from_center_size(pos2(r.right() - 14.0, r.center().y), vec2(20.0, 20.0));
                painter.text(x.center(), Align2::CENTER_CENTER, crate::icons::X.to_string(), icon_font, t.faint);
                self.hits.push((x, Hit::FilterClear));
            }
            self.hits.push((r, Hit::Filter));
            tx = r.right();
        }
        let title = Rect::from_min_max(title.min, pos2(tx, title.max.y));
        let words: usize = self.scenes.iter().map(|s| s.words).sum();
        let plural = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let stats = if self.view == View::Timeline {
            // what the timeline knows: placed, still guessed, branches
            let (placed, guessed, branches) = self.tl_counts();
            let mut parts = vec![plural(self.scenes.len(), "scene", "scenes"), format!("{placed} placed")];
            if guessed > 0 {
                parts.push(format!("{guessed} not yet"));
            }
            parts.push(plural(branches, "branch", "branches"));
            parts.join(" · ")
        } else if !self.filter.trim().is_empty() {
            format!("{} of {}", self.shown(), plural(self.scenes.len(), "scene", "scenes"))
        } else {
            format!(
                "{} · {} · {} · {words} words",
                plural(self.chapters.len(), "chapter", "chapters"),
                plural(self.scenes.len(), "scene", "scenes"),
                plural(self.plots.len(), "plot line", "plot lines"),
            )
        };
        let s = painter.text(pos2(title.right() + 14.0, y + 2.0), Align2::LEFT_CENTER, stats, FontId::proportional(13.0), t.faint);
        if self.view == View::Timeline {
            return self.draw_tl_top(painter, area);
        }
        // the notes, from the right edge; those that do not fit wait
        let c = &self.checks;
        let notes: [(u8, usize, &str, &str); 3] = [
            (0, c.lonely.len(), "scene in no plot line", "scenes in no plot line"),
            (1, c.empty.len(), "plot line has no scenes", "plot lines have no scenes"),
            (2, c.unpaid.len(), "setup waits for a payoff", "setups wait for a payoff"),
        ];
        let mut right = area.right() - PAD;
        for (kind, n, one, many) in notes.into_iter().rev() {
            if n == 0 {
                continue;
            }
            let g = painter.layout_no_wrap(plural(n, one, many), FontId::proportional(12.5), t.faint);
            let left = right - g.size().x;
            if left < s.right() + 24.0 {
                break;
            }
            let r = Rect::from_min_size(pos2(left, y + 2.0 - g.size().y / 2.0), g.size());
            painter.galley(r.min, g, t.faint);
            painter.line_segment([pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())], Stroke::new(1.0, t.faint.gamma_multiply(0.4)));
            self.hits.push((r.expand(4.0), Hit::Foot(kind)));
            right = left - 22.0;
        }
    }

    /// The timeline's title line: the reading path switch on the right.
    fn draw_tl_top(&mut self, painter: &Painter, area: Rect) {
        let t = theme::t();
        let y = area.top() + 30.0;
        let g = painter.layout_no_wrap("reading path".to_string(), FontId::proportional(12.5), if self.path_on { t.text } else { t.faint });
        let r = Rect::from_min_size(pos2(area.right() - PAD - g.size().x - 30.0, y - 12.0), vec2(g.size().x + 30.0, 24.0));
        painter.rect_stroke(r, 12.0, Stroke::new(1.0, if self.path_on { t.accent } else { t.row }), StrokeKind::Inside);
        painter.circle_filled(pos2(r.left() + 13.0, r.center().y), 3.5, if self.path_on { t.accent } else { t.faint.gamma_multiply(0.5) });
        painter.galley(pos2(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, t.text);
        self.hits.push((r, Hit::PathToggle));
    }

    /// Text cut to the width of `rect`, with "…" when it does not fit.
    fn fit(painter: &Painter, text: &str, size: f32, color: Color32, width: f32) -> std::sync::Arc<eframe::egui::Galley> {
        let mut job = eframe::egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color);
        job.wrap = eframe::egui::text::TextWrapping { max_width: width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        painter.layout_job(job)
    }

    fn fit_rows(painter: &Painter, text: &str, size: f32, color: Color32, width: f32, rows: usize) -> std::sync::Arc<eframe::egui::Galley> {
        let mut job = eframe::egui::text::LayoutJob::simple(text.to_string(), FontId::proportional(size), color, width.max(1.0));
        job.wrap.max_rows = rows;
        job.wrap.overflow_character = Some('…');
        painter.layout_job(job)
    }

    fn chip(painter: &Painter, at: Pos2, text: &str, colour: Color32, right: bool) -> Rect {
        let g = painter.layout_no_wrap(text.to_string(), FontId::proportional(11.5), colour);
        let size = vec2(g.size().x + 14.0, 18.0);
        let min = if right { at - vec2(size.x, 0.0) } else { at };
        let r = Rect::from_min_size(min, size);
        painter.rect_filled(r, 9.0, colour.gamma_multiply(0.16));
        painter.galley(r.center() - g.size() / 2.0, g, colour);
        r
    }

    fn draw_grid(&mut self, painter: &Painter, body: Rect) {
        let t = theme::t();
        let left = body.left() + PAD;
        // the fixed columns give way first when the window is narrow
        let avail = body.width() - 2.0 * PAD;
        let wanted = self.plots.len().clamp(1, 3) as f32;
        let room = avail - wanted * PLOT_W;
        let k = (room / (SCENE_W + POV_W + STATUS_W)).clamp(0.55, 1.0);
        self.w = [(SCENE_W * k).round(), (POV_W * k).round(), (STATUS_W * k).round()];
        let rest = avail - self.w.iter().sum::<f32>() - 8.0;
        self.pw = (rest / wanted).clamp(140.0, PLOT_W).floor();
        let [scene_w, pov_w, _] = self.w;
        let fixed: f32 = self.w.iter().sum();
        let plots_x = left + fixed;
        let plots_view = Rect::from_min_max(pos2(plots_x, body.top()), pos2(body.right() - 8.0, body.bottom()));
        let rows_view = Rect::from_min_max(pos2(body.left(), body.top() + HEAD_H), body.max);
        let plots_w = self.plots.len() as f32 * self.pw + NEW_W;

        // keep the selection in view
        if self.follow {
            let target = match self.scenes.get(self.row) {
                Some(sc) if self.folded(self.row) => Row::Chapter(sc.chapter),
                _ => Row::Scene(self.row),
            };
            if let Some(&(top, _)) = self.layout.iter().find(|(_, r)| *r == target) {
                let h = rows_view.height();
                // its chapter title too, when it is the first scene
                let want_top = if target == Row::Scene(self.row) && self.scenes.get(self.row).is_some_and(|s| self.chapters[s.chapter].first == self.row) { top - CHAPTER_H } else { top };
                if want_top < self.scroll.y {
                    self.scroll.y = want_top.max(0.0);
                } else if top + ROW_H > self.scroll.y + h - 6.0 {
                    self.scroll.y = top + ROW_H - h + 6.0;
                }
            }
            if let Col::Plot(p) = self.col {
                let x0 = p as f32 * self.pw;
                let w = plots_view.width();
                if x0 < self.scroll.x {
                    self.scroll.x = x0;
                } else if x0 + self.pw > self.scroll.x + w {
                    self.scroll.x = x0 + self.pw - w;
                }
            }
        }
        self.scroll.y = self.scroll.y.min((self.height - rows_view.height() + 20.0).max(0.0));
        self.scroll.x = self.scroll.x.min((plots_w - plots_view.width()).max(0.0));

        // ---- column titles
        let head = Rect::from_min_size(pos2(body.left(), body.top()), vec2(body.width(), HEAD_H));
        painter.line_segment([pos2(left, head.bottom() - 0.5), pos2(body.right() - PAD, head.bottom() - 0.5)], Stroke::new(1.0, t.row));
        let pov_label = if pov_w < 100.0 { "POV" } else { "Point of view" };
        let label_y = head.center().y + 6.0;
        for (label, x) in [("Scenes", left), (pov_label, left + scene_w), ("Status", left + scene_w + pov_w)] {
            painter.text(pos2(x + 10.0, label_y), Align2::LEFT_CENTER, label, FontId::proportional(12.5), t.faint);
        }
        if self.chapters.iter().any(|ch| ch.len > 0) {
            let label = if self.all_folded() { "unfold all" } else { "fold all" };
            let r = painter.text(pos2(left + scene_w - 10.0, label_y), Align2::RIGHT_CENTER, label, FontId::proportional(12.0), t.accent.gamma_multiply(0.85));
            self.hits.push((r.expand(5.0), Hit::FoldAll));
        }
        let head_clip = painter.with_clip_rect(Rect::from_min_max(pos2(plots_x, head.top()), pos2(plots_view.right(), head.bottom())));
        for (p, plot) in self.plots.iter().enumerate() {
            let x = plots_x + p as f32 * self.pw - self.scroll.x;
            if x + self.pw < plots_x || x > plots_view.right() {
                continue;
            }
            let r = Rect::from_min_size(pos2(x + 3.0, head.top() + 4.0), vec2(self.pw - 6.0, HEAD_H - 8.0));
            let selected = self.col == Col::Plot(p);
            if selected {
                head_clip.rect_filled(r, 6.0, t.panel);
            }
            let c = plot.line.colour;
            head_clip.circle_filled(pos2(r.left() + 12.0, r.top() + 12.0), 5.0, c);
            let name = Self::fit(painter, &plot.line.name, 14.5, t.text, r.width() - 30.0);
            head_clip.galley(pos2(r.left() + 24.0, r.top() + 12.0 - name.size().y / 2.0), name, t.text);
            let count = self.checks.count.get(p).copied().unwrap_or(0);
            let unpaid = self.checks.unpaid.iter().filter(|u| u.1 == p).count();
            let mut sub = match count {
                0 => "no scenes yet".to_string(),
                1 => "1 scene".to_string(),
                n => format!("{n} scenes"),
            };
            if unpaid > 0 {
                sub.push_str(&format!(" · {unpaid} open setup{}", if unpaid == 1 { "" } else { "s" }));
            }
            if !plot.listed {
                sub = format!("{sub} · not in plots.txt");
            }
            let g = Self::fit(painter, &sub, 11.5, t.faint, r.width() - 14.0);
            head_clip.galley(pos2(r.left() + 7.0, r.top() + 22.0), g, t.faint);
            head_clip.rect_filled(Rect::from_min_size(pos2(r.left(), r.bottom() - 3.0), vec2(r.width(), 3.0)), 1.5, c.gamma_multiply(0.7));
            self.hits.push((r.intersect(plots_view), Hit::Header(p)));
        }
        // + plot line
        let nx = plots_x + self.plots.len() as f32 * self.pw - self.scroll.x;
        let nr = Rect::from_min_size(pos2(nx + 6.0, head.top() + 12.0), vec2(NEW_W - 12.0, 28.0));
        if nr.right() > plots_x && nr.left() < plots_view.right() {
            head_clip.rect_stroke(nr, 14.0, Stroke::new(1.0, t.row), StrokeKind::Inside);
            head_clip.text(nr.center(), Align2::CENTER_CENTER, "+ plot line", FontId::proportional(13.5), t.accent);
            self.hits.push((nr.intersect(plots_view), Hit::NewPlot));
        }

        // ---- rows (only those in view)
        let y0 = rows_view.top() - self.scroll.y;
        let first = self.layout.partition_point(|(top, _)| y0 + top + ROW_H < rows_view.top()).saturating_sub(1);
        let clip_rows = painter.with_clip_rect(rows_view);
        let clip_cells = painter.with_clip_rect(Rect::from_min_max(pos2(plots_x, rows_view.top()), pos2(plots_view.right(), rows_view.bottom())));
        let hover_cell = self.hover.and_then(|h| self.hit(h));
        let visible: Vec<(f32, Row)> = self.layout[first..].iter().copied().take_while(|(top, _)| y0 + top <= rows_view.bottom()).collect();
        for (top, row) in visible {
            let y = y0 + top;
            match row {
                Row::Chapter(c) => self.draw_chapter_row(painter, &clip_rows, &clip_cells, c, y, left, plots_x, plots_view),
                Row::Scene(s) => self.draw_scene_row(painter, &clip_rows, &clip_cells, s, y, left, plots_x, plots_view, hover_cell),
            }
        }

        // ---- quiet marks: long rests of a plot line
        for (p, gaps) in self.checks.gaps.iter().enumerate() {
            let x = plots_x + p as f32 * self.pw - self.scroll.x + self.pw / 2.0;
            let c = self.plots[p].line.colour.gamma_multiply(0.5);
            for &(a, b) in gaps {
                let (Some(ta), Some(tb)) = (self.top_of(a), self.top_of(b)) else { continue };
                let (ya, yb) = (y0 + ta + 8.0, y0 + tb - 8.0);
                if yb < rows_view.top() || ya > rows_view.bottom() {
                    continue;
                }
                let mut y = ya;
                while y < yb {
                    clip_cells.line_segment([pos2(x, y), pos2(x, (y + 5.0).min(yb))], Stroke::new(1.5, c));
                    y += 10.0;
                }
                let label = format!("{} scenes", b - a);
                let g = painter.layout_no_wrap(label, FontId::proportional(11.5), t.faint);
                let mid = pos2(x, ((ya + yb) / 2.0).clamp(rows_view.top() + 20.0, rows_view.bottom() - 20.0).clamp(ya, yb));
                let r = Rect::from_center_size(mid, g.size() + vec2(12.0, 6.0));
                clip_cells.rect_filled(r, 9.0, t.bg);
                clip_cells.rect_stroke(r, 9.0, Stroke::new(1.0, c), StrokeKind::Inside);
                clip_cells.galley(r.center() - g.size() / 2.0, g, t.faint);
            }
        }
        // a thin line where the plot columns start
        painter.line_segment([pos2(plots_x - 1.0, rows_view.top()), pos2(plots_x - 1.0, rows_view.bottom())], Stroke::new(1.0, t.row));

        if self.plots.is_empty() {
            let r = Rect::from_min_size(pos2(plots_x + 20.0, rows_view.top() + 30.0), vec2((plots_view.width() - 36.0).clamp(120.0, 460.0), 140.0));
            let g = painter.layout(
                "Plot lines are the stories inside your book: the main plot, a love story, a mystery, a character's change.\n\nAdd one with + plot line (or n), then click the scenes it runs through.".to_string(),
                FontId::proportional(14.0),
                t.faint,
                r.width(),
            );
            painter.with_clip_rect(plots_view).galley(r.min, g, t.faint);
        }
    }

    /// A chapter: a band across the page, a fold arrow and its title; when
    /// folded, each plot line shows how many of its scenes it has.
    #[allow(clippy::too_many_arguments)]
    fn draw_chapter_row(&mut self, painter: &Painter, rows: &Painter, cells: &Painter, c: usize, y: f32, left: f32, plots_x: f32, plots_view: Rect) {
        let t = theme::t();
        let ch = &self.chapters[c];
        let folded = self.collapsed.contains(&ch.title);
        let band = Rect::from_min_max(pos2(left, y + 8.0), pos2(plots_view.right(), y + CHAPTER_H - 2.0));
        let selected = folded && self.scenes.get(self.row).is_some_and(|s| s.chapter == c);
        rows.rect_filled(band, 6.0, if selected { t.panel } else { t.panel.gamma_multiply(0.55) });
        rows.rect_filled(Rect::from_min_size(band.min, vec2(band.width(), 1.0)), 0.0, t.accent.gamma_multiply(0.35));
        let cy = band.center().y;
        // the fold arrow (a small triangle)
        let ax = left + 14.0;
        let pts = if folded {
            vec![pos2(ax - 3.0, cy - 5.0), pos2(ax + 4.0, cy), pos2(ax - 3.0, cy + 5.0)]
        } else {
            vec![pos2(ax - 5.0, cy - 3.0), pos2(ax + 5.0, cy - 3.0), pos2(ax, cy + 4.0)]
        };
        if ch.len > 0 {
            rows.add(eframe::egui::Shape::convex_polygon(pts, t.accent, Stroke::NONE));
        }
        let words: usize = self.scenes[ch.first..ch.first + ch.len].iter().map(|s| s.words).sum();
        let n = match ch.len {
            0 => "no scenes".to_string(),
            1 => format!("1 scene · {words} words"),
            n => format!("{n} scenes · {words} words"),
        };
        // the title takes the room the counts leave (they go when it is tight)
        let ng = painter.layout_no_wrap(n, FontId::proportional(12.0), t.faint);
        let room = plots_x - left - 40.0;
        let show_n = room - ng.size().x - 12.0 > 90.0;
        let tw = if show_n { room - ng.size().x - 12.0 } else { room };
        let g = Self::fit(painter, &ch.title, 16.5, t.accent, tw);
        let gw = g.size().x;
        rows.galley(pos2(left + 28.0, cy - g.size().y / 2.0), g, t.accent);
        if show_n {
            rows.galley(pos2(left + 40.0 + gw, cy + 1.0 - ng.size().y / 2.0), ng, t.faint);
        }
        if selected {
            rows.rect_stroke(band, 6.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
        // folded: each plot line's share of the chapter
        if folded {
            for p in 0..self.plots.len() {
                let x = plots_x + p as f32 * self.pw - self.scroll.x;
                if x + self.pw < plots_view.left() || x > plots_view.right() {
                    continue;
                }
                let name = &self.plots[p].line.name;
                let k = (ch.first..ch.first + ch.len).filter(|&s| self.scenes[s].meta.thread(name).is_some()).count();
                if k == 0 {
                    continue;
                }
                let colour = self.plots[p].line.colour;
                let inner = Rect::from_min_max(pos2(x + 4.0, band.top() + 5.0), pos2(x + self.pw - 4.0, band.bottom() - 5.0));
                cells.rect_filled(inner, 5.0, colour.gamma_multiply(0.22));
                cells.rect_filled(Rect::from_min_size(inner.min, vec2(3.0, inner.height())), 1.5, colour);
                let label = if k == 1 { "1 scene".to_string() } else { format!("{k} scenes") };
                cells.text(pos2(inner.left() + 12.0, inner.center().y), Align2::LEFT_CENTER, label, FontId::proportional(12.0), t.text.gamma_multiply(0.8));
            }
        }
        self.hits.push((band.intersect(rows.clip_rect()), Hit::Chapter(c)));
    }

    fn top_of(&self, s: usize) -> Option<f32> {
        self.layout.iter().find(|(_, r)| *r == Row::Scene(s)).map(|(t, _)| *t)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_scene_row(
        &mut self,
        painter: &Painter,
        rows: &Painter,
        cells: &Painter,
        s: usize,
        y: f32,
        left: f32,
        plots_x: f32,
        plots_view: Rect,
        hover: Option<Hit>,
    ) {
        let t = theme::t();
        let [scene_w, pov_w, status_w] = self.w;
        let scene = &self.scenes[s];
        let selected_row = s == self.row;
        let row_rect = Rect::from_min_size(pos2(left, y), vec2(plots_view.right() - left, ROW_H));
        if selected_row {
            rows.rect_filled(row_rect, 6.0, t.panel);
        }
        rows.line_segment([pos2(left, y + ROW_H - 0.5), pos2(plots_view.right(), y + ROW_H - 0.5)], Stroke::new(1.0, t.row.gamma_multiply(0.6)));

        // scene: name, and the summary under it (in from the chapter)
        let r = Rect::from_min_size(pos2(left, y), vec2(scene_w, ROW_H));
        let sc = status_color(scene.meta.status);
        let lx = r.left() + INDENT;
        rows.rect_filled(Rect::from_min_size(pos2(lx + 2.0, r.top() + 10.0), vec2(3.0, ROW_H - 20.0)), 1.5, sc);
        // the tasks of its notes, at the right of the name ("1/3", green when all done)
        let tasks = scene.tasks.map(|(done, all)| {
            let c = if done == all { t.green.gamma_multiply(0.8) } else { t.faint };
            painter.layout_no_wrap(format!("{done}/{all}"), FontId::proportional(11.5), c)
        });
        let tasks_w = tasks.as_ref().map_or(0.0, |g| g.size().x + 8.0);
        let name = Self::fit(painter, &scene.name, 14.5, t.text, scene_w - INDENT - 24.0 - tasks_w);
        let has_summary = !scene.meta.summary.is_empty();
        let ny = if has_summary { r.top() + 5.0 } else { r.center().y - name.size().y / 2.0 };
        let name_h = name.size().y;
        rows.galley(pos2(lx + 12.0, ny), name, t.text);
        if let Some(g) = tasks {
            rows.galley(pos2(r.right() - 10.0 - g.size().x, ny + (name_h - g.size().y) / 2.0 + 1.0), g, t.faint);
        }
        if has_summary {
            let g = Self::fit(painter, &scene.meta.summary, 12.0, t.faint, scene_w - INDENT - 24.0);
            rows.galley(pos2(lx + 12.0, r.top() + 25.0), g, t.faint);
        }
        self.hits.push((r.intersect(rows.clip_rect()), Hit::Cell(s, Col::Scene)));

        // point of view
        let r = Rect::from_min_size(pos2(left + scene_w, y), vec2(pov_w, ROW_H));
        let (pov, c) = if scene.meta.pov.is_empty() { ("—", t.faint.gamma_multiply(0.6)) } else { (scene.meta.pov.as_str(), t.text) };
        let g = Self::fit(painter, pov, 13.5, c, pov_w - 16.0);
        rows.galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, c);
        self.hits.push((r.intersect(rows.clip_rect()), Hit::Cell(s, Col::Pov)));

        // status
        let r = Rect::from_min_size(pos2(left + scene_w + pov_w, y), vec2(status_w, ROW_H));
        let label = if scene.meta.status == Status::None { "—" } else { scene.meta.status.name() };
        if scene.meta.status == Status::None {
            rows.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), t.faint.gamma_multiply(0.6));
        } else {
            Self::chip(rows, pos2(r.left() + 8.0, r.center().y - 9.0), label, sc, false);
        }
        self.hits.push((r.intersect(rows.clip_rect()), Hit::Cell(s, Col::Status)));

        // plot lines
        for p in 0..self.plots.len() {
            let x = plots_x + p as f32 * self.pw - self.scroll.x;
            if x + self.pw < plots_view.left() || x > plots_view.right() {
                continue;
            }
            let cell = Rect::from_min_size(pos2(x, y), vec2(self.pw, ROW_H));
            let inner = cell.shrink2(vec2(4.0, 4.0));
            let colour = self.plots[p].line.colour;
            if let Some(th) = scene.meta.thread(&self.plots[p].line.name) {
                cells.rect_filled(inner, 6.0, colour.gamma_multiply(0.17));
                cells.rect_filled(Rect::from_min_size(inner.min, vec2(3.0, inner.height())), 1.5, colour);
                let mut text_w = inner.width() - 16.0;
                if th.role != Role::None {
                    let unpaid = th.role == Role::Setup && self.checks.unpaid.contains(&(s, p));
                    let label = if unpaid { "setup · no payoff yet" } else { th.role.name() };
                    let chip = Self::chip(cells, pos2(inner.right() - 5.0, inner.top() + 4.0), label, role_color(th.role), true);
                    if th.note.is_empty() {
                        text_w = 0.0;
                    } else {
                        // the line goes under the chip
                        let g = Self::fit(painter, &th.note, 12.5, t.text, text_w);
                        cells.galley(pos2(inner.left() + 10.0, chip.bottom() + 2.0), g, t.text);
                        text_w = 0.0;
                    }
                }
                if text_w > 0.0 && !th.note.is_empty() {
                    let g = Self::fit_rows(painter, &th.note, 12.5, t.text, text_w, 2);
                    cells.galley(pos2(inner.left() + 10.0, inner.center().y - g.size().y / 2.0), g, t.text);
                }
            } else if hover == Some(Hit::Cell(s, Col::Plot(p))) || (selected_row && self.col == Col::Plot(p)) {
                cells.text(inner.center(), Align2::CENTER_CENTER, "+", FontId::proportional(18.0), colour.gamma_multiply(0.8));
            }
            self.hits.push((cell.intersect(cells.clip_rect()), Hit::Cell(s, Col::Plot(p))));
        }

        // the selected cell
        if selected_row {
            let r = match self.col {
                Col::Scene => Rect::from_min_size(pos2(left, y), vec2(scene_w, ROW_H)),
                Col::Pov => Rect::from_min_size(pos2(left + scene_w, y), vec2(pov_w, ROW_H)),
                Col::Status => Rect::from_min_size(pos2(left + scene_w + pov_w, y), vec2(status_w, ROW_H)),
                Col::Plot(p) => Rect::from_min_size(pos2(plots_x + p as f32 * self.pw - self.scroll.x, y), vec2(self.pw, ROW_H)),
            };
            let p = if matches!(self.col, Col::Plot(_)) { cells } else { rows };
            p.rect_stroke(r.shrink(1.0), 6.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        }
    }

    fn draw_one(&mut self, painter: &Painter, body: Rect, p: usize) {
        let t = theme::t();
        let plot = &self.plots[p].line;
        let w = ONE_W.min(body.width() - 2.0 * PAD);
        let left = body.center().x - w / 2.0;
        // back, name, main idea
        let back = painter.text(pos2(left, body.top() + 14.0), Align2::LEFT_CENTER, "← all plot lines", FontId::proportional(13.5), t.faint);
        self.hits.push((back.expand(6.0), Hit::Back));
        painter.circle_filled(pos2(left + 7.0, body.top() + 48.0), 7.0, plot.colour);
        let name = painter.text(pos2(left + 22.0, body.top() + 48.0), Align2::LEFT_CENTER, &plot.name, FontId::proportional(22.0), t.text);
        let count = self.checks.count.get(p).copied().unwrap_or(0);
        painter.text(pos2(name.right() + 14.0, body.top() + 50.0), Align2::LEFT_CENTER, format!("{count} scenes"), FontId::proportional(13.0), t.faint);
        let idea_r = Rect::from_min_size(pos2(left, body.top() + 66.0), vec2(w, 26.0));
        let (idea, c) = if plot.idea.is_empty() { ("main idea: click to write it in one line", t.faint.gamma_multiply(0.7)) } else { (plot.idea.as_str(), t.text) };
        let g = Self::fit(painter, idea, 14.5, c, w);
        painter.galley(pos2(left, idea_r.center().y - g.size().y / 2.0), g, c);
        self.hits.push((idea_r, Hit::Idea));

        let list = Rect::from_min_max(pos2(body.left(), body.top() + 102.0), body.max);
        let clip = painter.with_clip_rect(list);
        let entries = self.entries(p);
        if entries.is_empty() {
            clip.text(pos2(left, list.top() + 24.0), Align2::LEFT_CENTER, "no scenes yet: in the grid, click the cells of the scenes it runs through", FontId::proportional(14.0), t.faint);
            return;
        }
        self.one_sel = self.one_sel.min(entries.len() - 1);
        let limit = gap_limit(self.scenes.len());
        // heights first (entries wrap), then only the visible ones are drawn
        let mut items = Vec::with_capacity(entries.len());
        let mut y = 0.0;
        for (k, &s) in entries.iter().enumerate() {
            if k > 0 && s - entries[k - 1] > limit {
                y += 30.0; // room for "… 14 scenes later"
            }
            let th = self.scenes[s].meta.thread(&plot.name).cloned().unwrap_or_default();
            let note = if th.note.is_empty() { "(no line yet: Enter to write one)".to_string() } else { th.note.clone() };
            let g = painter.layout(note, FontId::proportional(15.5), if th.note.is_empty() { t.faint } else { t.text }, w - 28.0);
            let summary = (!self.scenes[s].meta.summary.is_empty())
                .then(|| painter.layout(self.scenes[s].meta.summary.clone(), FontId::proportional(13.0), t.faint, w - 28.0));
            let h = 12.0 + 18.0 + 6.0 + g.size().y + summary.as_ref().map_or(0.0, |x| x.size().y + 6.0) + 14.0;
            items.push((y, h, s, th, g, summary));
            y += h + 8.0;
        }
        if self.follow
            && let Some((top, h, ..)) = items.get(self.one_sel)
        {
            if *top < self.scroll.y {
                self.scroll.y = *top;
            } else if top + h > self.scroll.y + list.height() - 10.0 {
                self.scroll.y = top + h - list.height() + 10.0;
            }
        }
        self.scroll.y = self.scroll.y.min((y - list.height() + 40.0).max(0.0));
        let y0 = list.top() - self.scroll.y;
        let mut prev: Option<usize> = None;
        for (k, (top, h, s, th, g, summary)) in items.into_iter().enumerate() {
            if let Some(q) = prev
                && s - q > limit
            {
                clip.text(pos2(left + 14.0, y0 + top - 16.0), Align2::LEFT_CENTER, format!("… {} scenes later", s - q - 1), FontId::proportional(12.5), t.faint);
            }
            prev = Some(s);
            let r = Rect::from_min_size(pos2(left, y0 + top), vec2(w, h));
            if r.bottom() < list.top() || r.top() > list.bottom() {
                continue;
            }
            let selected = k == self.one_sel;
            clip.rect_filled(r, 8.0, t.panel);
            clip.rect_stroke(r, 8.0, if selected { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.row) }, StrokeKind::Inside);
            clip.rect_filled(Rect::from_min_size(r.min + vec2(0.0, 10.0), vec2(3.0, h - 20.0)), 1.5, plot.colour);
            let sc = &self.scenes[s];
            let place = format!("{} · {}", self.chapters[sc.chapter].title, sc.name);
            let pg = Self::fit(painter, &place, 12.5, t.faint, w - 140.0);
            clip.galley(pos2(r.left() + 14.0, r.top() + 12.0), pg, t.faint);
            if th.role != Role::None {
                let unpaid = th.role == Role::Setup && self.checks.unpaid.contains(&(s, p));
                let label = if unpaid { "setup · no payoff yet" } else { th.role.name() };
                Self::chip(&clip, pos2(r.right() - 12.0, r.top() + 10.0), label, role_color(th.role), true);
            }
            let gy = r.top() + 36.0;
            let gh = g.size().y;
            clip.galley(pos2(r.left() + 14.0, gy), g, t.text);
            if let Some(sg) = summary {
                clip.galley(pos2(r.left() + 14.0, gy + gh + 6.0), sg, t.faint);
            }
            self.hits.push((r.intersect(list), Hit::Entry(s)));
        }
    }

    /// Where an open field belongs now (after this frame's layout).
    fn edit_anchor(&self, what: &Edit) -> Option<Rect> {
        let find = |h: Hit| self.hits.iter().find(|(_, x)| *x == h).map(|(r, _)| *r);
        match (what, self.view) {
            (Edit::Note(s, _), View::One(_)) => find(Hit::Entry(*s)),
            (Edit::Note(s, p), _) => find(Hit::Cell(*s, Col::Plot(*p))),
            (Edit::Summary(s), _) => find(Hit::Cell(*s, Col::Scene)),
            (Edit::Pov(s), _) => find(Hit::Cell(*s, Col::Pov)),
            (Edit::PlotName(Some(p)), _) => find(Hit::Header(*p)),
            (Edit::PlotName(None), _) => find(Hit::NewPlot),
            (Edit::Idea(p), View::One(q)) if *p == q => find(Hit::Idea),
            (Edit::Idea(p), _) => find(Hit::Header(*p)),
            (Edit::When(s), _) => find(Hit::TlCard(*s)),
            (Edit::Mark(Some(m), _), _) => find(Hit::TlMark(*m)),
            (Edit::Mark(None, _), _) => None,
        }
    }

    fn draw_edit(&mut self, painter: &Painter, area: Rect) {
        if let Some(at) = self.edit.as_ref().and_then(|e| self.edit_anchor(&e.what))
            && let Some(e) = self.edit.as_mut()
        {
            e.at = at;
        }
        let Some(e) = &self.edit else { return };
        let t = theme::t();
        let w = e.at.width().max(420.0).min(area.width() - 2.0 * PAD);
        let mut r = Rect::from_min_size(pos2(e.at.left(), e.at.center().y - 18.0), vec2(w, 36.0));
        if r.right() > area.right() - 8.0 {
            r = r.translate(vec2(area.right() - 8.0 - r.right(), 0.0));
        }
        if r.top() < area.top() + 4.0 {
            r = r.translate(vec2(0.0, area.top() + 4.0 - r.top()));
        }
        painter.rect_filled(r.expand(2.0), 8.0, t.bg);
        painter.rect_filled(r, 8.0, t.panel);
        painter.rect_stroke(r, 8.0, Stroke::new(1.5, t.accent), StrokeKind::Inside);
        e.input.draw_in(painter, r.shrink2(vec2(12.0, 0.0)), 14.5);
    }

    fn menu_title_h(m: &Menu) -> f32 {
        if m.title.is_empty() { 6.0 } else { 34.0 }
    }

    fn draw_menu(&mut self, painter: &Painter, area: Rect) {
        let Some(m) = self.menu.as_mut() else { return };
        let t = theme::t();
        let font = FontId::proportional(14.0);
        let mut w: f32 = 200.0;
        for it in &m.items {
            w = w.max(painter.layout_no_wrap(it.label.clone(), font.clone(), t.text).size().x + 60.0);
        }
        w = w.max(painter.layout_no_wrap(m.title.clone(), FontId::proportional(12.5), t.faint).size().x + 28.0).min(420.0);
        let th = Self::menu_title_h(m);
        let h = th + m.items.len() as f32 * 30.0 + 6.0;
        let mut r = Rect::from_min_size(m.at + vec2(2.0, 2.0), vec2(w, h));
        if r.right() > area.right() - 8.0 {
            r = r.translate(vec2(area.right() - 8.0 - r.right(), 0.0));
        }
        if r.bottom() > area.bottom() - 8.0 {
            r = r.translate(vec2(0.0, (area.bottom() - 8.0 - r.bottom()).max(area.top() + 8.0 - r.top())));
        }
        m.rect = r;
        painter.rect_filled(r.expand(1.0), 9.0, t.row);
        painter.rect_filled(r, 8.0, t.panel);
        if !m.title.is_empty() {
            let g = Self::fit(painter, &m.title, 12.5, t.faint, w - 28.0);
            painter.galley(pos2(r.left() + 14.0, r.top() + 17.0 - g.size().y / 2.0), g, t.faint);
        }
        for (i, it) in m.items.iter().enumerate() {
            let row = Rect::from_min_size(pos2(r.left() + 4.0, r.top() + th + i as f32 * 30.0), vec2(w - 8.0, 30.0));
            if i == m.sel {
                painter.rect_filled(row, 6.0, t.selection);
            }
            let mut x = row.left() + 12.0;
            if let Some(c) = it.dot {
                painter.circle_filled(pos2(x + 5.0, row.center().y), 5.5, c);
                x += 18.0;
            }
            let colour = if it.on { t.accent } else { t.text };
            let g = Self::fit(painter, &it.label, 14.0, colour, row.right() - x - 26.0);
            painter.galley(pos2(x, row.center().y - g.size().y / 2.0), g, colour);
            if it.on {
                painter.text(pos2(row.right() - 10.0, row.center().y), Align2::RIGHT_CENTER, "✓", FontId::proportional(13.0), t.accent);
            }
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
                '\t' => KeyPress::plain(Key::Tab),
                c => KeyPress::ch(c),
            };
            out.extend(b.handle_key(book, k));
        }
        out
    }

    /// A book with two chapters: Polazak (Jutro, Veče), Snijeg (Noć).
    fn book(name: &str) -> (Book, Vec<PathBuf>) {
        let root = temp_dir(name);
        let book = Book::open(&root.join("B")).unwrap();
        let chs = book.root.join(project::CHAPTERS);
        let c1 = project::create(&book, &chs, None, "Polazak").unwrap();
        let s1 = project::create(&book, &c1, None, "Jutro").unwrap();
        let s2 = project::create(&book, &c1, Some("Jutro.txt"), "Veče").unwrap();
        fs::write(&s1, "Kao krivac pred sudom.\n").unwrap();
        let c2 = project::create(&book, &chs, Some("Polazak"), "Snijeg").unwrap();
        let s3 = project::create(&book, &c2, None, "Noć").unwrap();
        (book, vec![s1, s2, s3])
    }

    #[test]
    fn notes_are_written_next_to_the_scene_never_into_it() {
        let (book, s) = book("plot-notes");
        let mut b = Board::load(&book, None);
        assert_eq!((b.chapters.len(), b.scenes.len()), (2, 3));
        assert_eq!(b.scenes[0].words, 4);
        keys(&mut b, &book, "ss");
        keys(&mut b, &book, "eVladis leaves home.\n");
        // point of view: from the menu ("Other…" types a name)
        keys(&mut b, &book, "p");
        assert!(b.menu.is_some());
        let other = b.menu.as_ref().unwrap().items.iter().position(|i| i.act == Act::OtherPov(0)).unwrap();
        b.menu.as_mut().unwrap().sel = other;
        keys(&mut b, &book, "\nVladis\n");
        assert_eq!(fs::read_to_string(&s[0]).unwrap(), "Kao krivac pred sudom.\n", "the text is never touched");
        let m = meta::load(&s[0]);
        assert_eq!((m.pov.as_str(), m.status, m.summary.as_str()), ("Vladis", Status::Draft, "Vladis leaves home."));
        // Esc in a field cancels only the field
        keys(&mut b, &book, "eX\x1b");
        assert_eq!(meta::load(&s[0]).summary, "Vladis leaves home.");
        // the next time, Vladis is offered in the menu
        keys(&mut b, &book, "jp");
        assert!(b.menu.as_ref().unwrap().items.iter().any(|i| i.label == "Vladis"));
        keys(&mut b, &book, "\x1b");
        // u undoes, one change at a time
        keys(&mut b, &book, "k");
        keys(&mut b, &book, "u");
        assert_eq!(meta::load(&s[0]).pov, "");
        keys(&mut b, &book, "uuu");
        assert!(meta::load(&s[0]).is_empty(), "everything undone: no notes file");
        assert!(!meta::sidecar(&s[0]).exists());
    }

    #[test]
    fn plot_lines_scenes_lines_and_roles() {
        let (book, s) = book("plot-lines");
        let mut b = Board::load(&book, None);
        keys(&mut b, &book, "nThe letters\n");
        keys(&mut b, &book, "nMira\n");
        assert_eq!(b.plots.iter().map(|p| p.line.name.as_str()).collect::<Vec<_>>(), ["The letters", "Mira"]);
        assert_eq!(b.col, Col::Plot(1), "a new plot line is selected");
        assert!(book.root.join(plots::FILE).is_file());
        // a name twice is refused
        let ev = keys(&mut b, &book, "nmira\n");
        assert!(ev.iter().any(|e| matches!(e, BoardEvent::Message(m) if m.contains("already"))));
        assert_eq!(b.plots.len(), 2);

        // Enter on a cell: the scene joins, and its line is written
        keys(&mut b, &book, "h\nA letter with no name\n");
        assert_eq!(b.col, Col::Plot(0));
        let m = meta::load(&s[0]);
        assert_eq!(m.thread("The letters").unwrap().note, "A letter with no name");
        // r: setup; the plot line's setup waits for a payoff
        keys(&mut b, &book, "r");
        assert_eq!(meta::load(&s[0]).thread("The letters").unwrap().role, Role::Setup);
        assert_eq!(b.checks.unpaid, vec![(0, 0)]);
        // the third scene pays it off
        keys(&mut b, &book, "jja");
        keys(&mut b, &book, "rrrr");
        assert_eq!(b.thread(2, 0).unwrap().role, Role::Payoff);
        assert!(b.checks.unpaid.is_empty());
        // one scene in two plot lines
        keys(&mut b, &book, "la");
        assert_eq!(meta::load(&s[2]).threads.len(), 2);
        assert_eq!(b.checks.lonely, vec![1], "Veče is in no plot line");
        assert!(b.checks.empty.is_empty());

        // rename: the scenes follow
        keys(&mut b, &book, "hR");
        b.edit.as_mut().unwrap().input.text = "Letters".into();
        keys(&mut b, &book, "\n");
        assert_eq!(b.plots[0].line.name, "Letters");
        assert_eq!(meta::load(&s[0]).thread("Letters").unwrap().note, "A letter with no name");
        assert!(meta::load(&s[2]).thread("The letters").is_none());
        // move it right and back
        keys(&mut b, &book, "L");
        assert_eq!(plots::load(&book.root)[1].name, "Letters");
        keys(&mut b, &book, "H");
        assert_eq!(plots::load(&book.root)[0].name, "Letters");

        // x takes the scene out (and u brings it back)
        keys(&mut b, &book, "x");
        assert!(meta::load(&s[2]).thread("Letters").is_none());
        keys(&mut b, &book, "u");
        assert!(meta::load(&s[2]).thread("Letters").is_some());

        // delete a plot line: the scenes stay, only the plot line leaves them
        let ev = b.run(Act::Delete(0), Pos2::ZERO);
        assert!(ev.iter().any(|e| matches!(e, BoardEvent::Message(m) if m.contains("stay"))));
        assert!(s.iter().all(|p| p.is_file()));
        assert!(meta::load(&s[0]).thread("Letters").is_none());
        assert_eq!(plots::load(&book.root).len(), 1);
        keys(&mut b, &book, "u");
        assert_eq!(plots::load(&book.root).len(), 2);
        assert_eq!(meta::load(&s[0]).thread("Letters").unwrap().role, Role::Setup);
        assert_eq!(b.plots.len(), 2);

        // the one-plot view lists its scenes in order
        keys(&mut b, &book, "gg0llllf");
        assert_eq!(b.view, View::One(1));
        assert_eq!(b.entries(1), vec![2]);
        keys(&mut b, &book, "\x1b");
        assert_eq!(b.view, View::Grid);

        // a plot line written by hand in a notes file shows up, unlisted
        fs::write(meta::sidecar(&s[1]), "plot: Snow\n").unwrap();
        let b = Board::load(&book, None);
        let snow = b.plot_index("snow").unwrap();
        assert!(!b.plots[snow].listed);
        assert_eq!(b.plots[snow].line.colour, plots::UNLISTED);
        let colours = scene_colours(&book);
        assert_eq!(colours.get(&s[2]).map(Vec::len), Some(2));
        assert_eq!(colours.get(&s[1]), Some(&vec![plots::UNLISTED]));
        assert!(!colours.contains_key(&s[0]) || colours[&s[0]].len() == 1);
    }

    #[test]
    fn long_rests_and_lonely_scenes_are_found() {
        let root = temp_dir("plot-gaps");
        let book = Book::open(&root.join("B")).unwrap();
        let ch = project::create(&book, &book.root.join(project::CHAPTERS), None, "Jedan").unwrap();
        let mut after: Option<String> = None;
        let mut scenes = Vec::new();
        for i in 0..20 {
            let name = format!("S{i:02}");
            scenes.push(project::create(&book, &ch, after.as_deref(), &name).unwrap());
            after = Some(format!("{name}.txt"));
        }
        plots::save(&book.root, &[PlotLine { name: "A".into(), colour: plots::COLOURS[0], idea: String::new() }]).unwrap();
        for i in [0, 2, 12, 13] {
            meta::save(&scenes[i], &SceneMeta { threads: vec![Thread { plot: "A".into(), ..Default::default() }], ..Default::default() }).unwrap();
        }
        let b = Board::load(&book, None);
        assert_eq!(gap_limit(20), 5);
        // 3..12 is a rest of 9 scenes (more than 5); 1 is a rest of one
        assert_eq!(b.checks.gaps, vec![vec![(3, 12)]]);
        assert_eq!(b.checks.lonely.len(), 16);
        assert_eq!(b.checks.count, vec![4]);
        assert_eq!(gap_limit(300), 30);
    }

    #[test]
    fn chapters_fold_and_scenes_reorder() {
        let (book, s) = book("plot-fold");
        let mut b = Board::load(&book, Some(&s[1]));
        assert_eq!(b.row, 1);
        // c folds the chapter: the selection sits on it, j goes to the next scene
        keys(&mut b, &book, "c");
        assert!(b.folded(1) && b.folded(0));
        assert_eq!(b.row, 0);
        assert!(b.layout.iter().all(|(_, r)| *r != Row::Scene(0)), "folded scenes are not drawn");
        keys(&mut b, &book, "j");
        assert_eq!(b.row, 2, "Snijeg's only scene");
        keys(&mut b, &book, "k");
        assert_eq!(b.row, 0);
        // on a folded chapter, scene keys wait and Enter opens it
        assert!(keys(&mut b, &book, "o").is_empty());
        keys(&mut b, &book, "\n");
        assert!(!b.folded(0));
        // C folds all, then opens all; the folds are kept for the next visit
        keys(&mut b, &book, "C");
        assert!(b.all_folded() && b.folds_changed);
        let folds = b.collapsed.clone();
        keys(&mut b, &book, "C");
        assert!(b.collapsed.is_empty());
        let mut again = Board::load(&book, Some(&s[2]));
        again.set_collapsed(folds);
        assert!(again.folded(0) && !again.folded(2), "the chapter being written stays open");
        // J moves the scene down: the order of the book changes
        keys(&mut b, &book, "gg");
        assert_eq!(b.row, 0);
        keys(&mut b, &book, "J");
        assert_eq!(book.scene_files(), vec![s[1].clone(), s[0].clone(), s[2].clone()]);
        assert_eq!(b.scenes[b.row].path, s[0], "the moved scene stays selected");
        assert!(matches!(keys(&mut b, &book, "q")[..], [BoardEvent::Close]));
    }

    #[test]
    fn the_timeline_places_scenes_and_grows_branches() {
        let (book, s) = book("plot-timeline");
        let mut b = Board::load(&book, Some(&s[0]));
        keys(&mut b, &book, "\t");
        assert_eq!(b.view, View::Timeline);
        b.tl_ready();
        // nothing placed yet: guessed places, in book order
        assert_eq!(b.tl.guessed, vec![true; 3]);
        assert!(b.tl.pos[0] < b.tl.pos[1] && b.tl.pos[1] < b.tl.pos[2]);

        // typing a time keeps the guessed place, now chosen
        keys(&mut b, &book, "\nDay 1\n");
        assert_eq!(b.scenes[0].meta.when, "Day 1");
        assert!(b.scenes[0].meta.at.is_some());
        assert_eq!(meta::load(&s[0]).when, "Day 1", "written next to the scene");
        // the same words as another moment: that moment
        b.row = 2;
        keys(&mut b, &book, "\nday 1\n");
        assert_eq!(b.scenes[2].meta.at, b.scenes[0].meta.at, "same words, same time");

        // L from a shared moment: a new one just after; H: back to it
        keys(&mut b, &book, "L");
        assert!(b.scenes[2].meta.at > b.scenes[0].meta.at);
        keys(&mut b, &book, "H");
        assert_eq!(b.scenes[2].meta.at, b.scenes[0].meta.at);
        // and before it: Noć is read last but happens first, a flashback
        keys(&mut b, &book, "H");
        assert!(b.scenes[2].meta.at < b.scenes[0].meta.at);
        b.tl_ready();
        assert!(b.tl.main[0] && !b.tl.main[2], "the opening sets now");
        assert_eq!(b.tl.branches.len(), 1);
        assert!(b.tl.branches[0].past && b.tl.branches[0].before_start);

        // a landmark at the earliest moment; undo takes it away again
        keys(&mut b, &book, "gg");
        assert_eq!(b.row, 2, "gg: the earliest card");
        keys(&mut b, &book, "mFull moon\n");
        assert_eq!(b.marks.len(), 1);
        assert_eq!(Some(b.marks[0].at), b.scenes[2].meta.at);
        assert_eq!(plots::load_marks(&book.root), b.marks);
        keys(&mut b, &book, "u");
        assert!(b.marks.is_empty() && !book.root.join(plots::TIMELINE).exists());

        // x: back to a guessed place; u: chosen again
        let at = b.scenes[2].meta.at;
        keys(&mut b, &book, "x");
        assert_eq!(b.scenes[2].meta.at, None);
        keys(&mut b, &book, "u");
        assert_eq!(b.scenes[2].meta.at, at);

        // where a dragged card lands
        b.tl_ready();
        (b.tl_x, b.tl_cw, b.tl_scroll) = (0.0, 100.0, Pos2::ZERO);
        let n = b.tl.cols.len();
        assert!(n >= 3);
        assert_eq!(b.drop_at(50.0), timeline::Drop::Before);
        assert_eq!(b.drop_at(150.0), timeline::Drop::Join(0));
        assert_eq!(b.drop_at(290.0), timeline::Drop::Between(1));
        assert_eq!(b.drop_at(100.0 * (n as f32 + 1.0) + 5.0), timeline::Drop::After);

        // places that got too close are numbered again, order kept
        b.scenes[0].meta.at = Some(1.0);
        b.scenes[2].meta.at = Some(1.00001);
        b.spread_if_tight();
        assert_eq!((b.scenes[0].meta.at, b.scenes[2].meta.at), (Some(1.0), Some(2.0)));
        assert_eq!(meta::load(&s[2]).at, Some(2.0));
        assert!(matches!(keys(&mut b, &book, "q")[..], [BoardEvent::Close]));
    }

    #[test]
    fn a_scene_with_its_notes_can_be_renamed_moved_and_deleted() {
        let (book, s) = book("plot-tree");
        meta::save(&s[0], &SceneMeta { pov: "Vladis".into(), ..Default::default() }).unwrap();
        let renamed = project::rename(&book, &s[0], "Zora").unwrap();
        assert_eq!(meta::load(&renamed).pov, "Vladis");
        assert!(!meta::sidecar(&s[0]).exists());
        let ch2 = s[2].parent().unwrap().to_path_buf();
        let copied = project::paste(&book, &renamed, renamed.parent().unwrap(), true).unwrap();
        assert_eq!(copied.file_name().unwrap(), "Zora 2.txt");
        assert_eq!(meta::load(&copied).pov, "Vladis", "a copy has the notes too");
        let moved = project::move_to(&book, &renamed, &ch2, 0).unwrap();
        assert_eq!(meta::load(&moved).pov, "Vladis");
        assert!(!meta::sidecar(&renamed).exists());
        let trash = project::delete(&book, &moved).unwrap();
        assert_eq!(meta::load(&trash).pov, "Vladis", "deleted scenes keep their notes in the trash");
        // the hidden files are never scenes
        assert!(book.scene_files().iter().all(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.')));
    }
}
