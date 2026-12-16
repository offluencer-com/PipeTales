//! Vim-style editing: Normal, Insert, Visual and Command (`:` and `/`) modes.
//!
//! This file only changes a `Buffer`; it draws nothing. Things the rest of
//! the app must do (open the tree, compile, save...) come back as `Action`s.
//!
//! Moving up and down (`j`/`k`) goes by *screen rows* inside long wrapped
//! paragraphs, like `gj`/`gk` in your Neovim writing setup. Where the rows
//! are depends on the font and window width, so that knowledge comes in
//! through the `Rows` trait (the editor view implements it).

use crate::buffer::{Buffer, Pos, char_len};

/// A key press, already translated from the window system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Esc,
    Enter,
    Backspace,
    Delete,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub ctrl: bool,
    /// Shift with an arrow, Home, End or a page key (selects in Standard
    /// typing). Letters come already big or small, without it.
    pub shift: bool,
}

impl KeyPress {
    pub fn plain(key: Key) -> Self {
        KeyPress { key, ctrl: false, shift: false }
    }
    pub fn ch(c: char) -> Self {
        KeyPress { key: Key::Char(c), ctrl: false, shift: false }
    }
    pub fn new(key: Key, ctrl: bool, shift: bool) -> Self {
        KeyPress { key, ctrl, shift }
    }
    #[cfg(test)]
    pub fn ctrl(c: char) -> Self {
        KeyPress { key: Key::Char(c), ctrl: true, shift: false }
    }
    #[cfg(test)]
    pub fn shifted(key: Key) -> Self {
        KeyPress { key, ctrl: false, shift: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Insert,
    Visual,
    VisualLine,
    /// Typing a `:` command or a `/` / `?` search.
    Command,
}

/// Things the editor asks the app to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    ToggleTree,
    Compile,
    ViewPdf,
    Save,
    Quit,
    EditGoal,
    OpenBook,
    /// Space p: the plot board.
    PlotBoard,
    /// Space m: the map page.
    Map,
    /// Space h: earlier versions of the open file.
    History,
    /// Space s: the Settings page.
    Settings,
    /// Ctrl+H / Ctrl+L: keys go to the tree / the text.
    FocusTree,
    FocusText,
    /// Space b: copy the book into the backup folder now.
    Backup,
    /// Copy this text to the system clipboard.
    Yank(String),
    /// Show a short message at the bottom.
    Message(String),
    SetGoal(u32),
}

/// Screen-row knowledge supplied by the editor view (see module docs).
/// `x` is a horizontal position on screen, used to keep the cursor in the
/// same column when moving up and down.
pub trait Rows {
    /// Column one row higher inside the same paragraph, or `None` on its first row.
    fn row_up(&mut self, buf: &Buffer, line: usize, col: usize, x: f32) -> Option<usize>;
    /// Column one row lower inside the same paragraph, or `None` on its last row.
    fn row_down(&mut self, buf: &Buffer, line: usize, col: usize, x: f32) -> Option<usize>;
    /// Column on the first row of `line` closest to `x`.
    fn first_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize;
    /// Column on the last row of `line` closest to `x`.
    fn last_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize;
    /// Horizontal position of a column.
    fn x_of(&mut self, buf: &Buffer, line: usize, col: usize) -> f32;
    /// First column of the screen row that contains `col`.
    fn row_start(&mut self, buf: &Buffer, line: usize, col: usize) -> usize;
    /// Last column of the screen row that contains `col`.
    fn row_end(&mut self, buf: &Buffer, line: usize, col: usize) -> usize;
    /// How many rows Ctrl-d / Ctrl-u move.
    fn half_page(&self) -> usize;
}

/// The simplest `Rows`: every line is one row. Used in tests.
#[cfg(test)]
pub struct OneRowPerLine;

#[cfg(test)]
impl Rows for OneRowPerLine {
    fn row_up(&mut self, _: &Buffer, _: usize, _: usize, _: f32) -> Option<usize> {
        None
    }
    fn row_down(&mut self, _: &Buffer, _: usize, _: usize, _: f32) -> Option<usize> {
        None
    }
    fn first_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize {
        (x.max(0.0) as usize).min(buf.line_len(line))
    }
    fn last_row_col(&mut self, buf: &Buffer, line: usize, x: f32) -> usize {
        self.first_row_col(buf, line, x)
    }
    fn x_of(&mut self, _: &Buffer, _: usize, col: usize) -> f32 {
        col as f32
    }
    fn row_start(&mut self, _: &Buffer, _: usize, _: usize) -> usize {
        0
    }
    fn row_end(&mut self, buf: &Buffer, line: usize, _: usize) -> usize {
        buf.line_len(line).saturating_sub(1)
    }
    fn half_page(&self) -> usize {
        10
    }
}

// ----------------------------------------------------------------------
// Parsing Normal-mode key sequences such as "3dw", "ciw", "gg", " ll"
// ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Left,
    Right,
    Down,
    Up,
    WordFwd(bool),
    WordBack(bool),
    WordEnd(bool),
    RowStart,
    FirstNonBlank,
    RowEnd,
    FileStart,
    FileEnd,
    NextPara,
    PrevPara,
    Find { c: char, forward: bool, till: bool },
    RepeatFind(bool),
    Search(bool),
    NextLine,
    PrevLine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Delete,
    Change,
    Yank,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Motion(Motion),
    /// `dd`, `cc`, `yy`
    Line,
    /// `iw`, `aw`, `is`, `as`, `ip`, `ap`
    Object { inner: bool, kind: char },
}

#[derive(Clone, Debug, PartialEq)]
enum Cmd {
    Move(Motion),
    Operate(Op, Target),
    Simple(char),
    Replace(char),
    Nothing,
}

#[derive(Debug, PartialEq)]
enum Parse {
    Incomplete,
    Invalid,
    Done(Option<usize>, Cmd),
}

/// Reads a count like "12" (a count never starts with 0, that is a motion).
fn read_count(keys: &[char]) -> (Option<usize>, usize) {
    let mut n = 0usize;
    let mut used = 0;
    for &c in keys {
        let Some(d) = c.to_digit(10) else { break };
        if used == 0 && d == 0 {
            break;
        }
        n = n.saturating_mul(10).saturating_add(d as usize).min(100_000);
        used += 1;
    }
    (if used > 0 { Some(n) } else { None }, used)
}

enum MotionParse {
    Incomplete,
    Invalid,
    Done(Motion),
}

fn parse_motion(c: char, rest: &[char]) -> MotionParse {
    use Motion::*;
    let m = match c {
        'h' => Left,
        'l' => Right,
        'j' => Down,
        'k' => Up,
        'w' => WordFwd(false),
        'W' => WordFwd(true),
        'b' => WordBack(false),
        'B' => WordBack(true),
        'e' => WordEnd(false),
        'E' => WordEnd(true),
        '0' => RowStart,
        '^' => FirstNonBlank,
        '$' => RowEnd,
        'G' => FileEnd,
        '}' => NextPara,
        '{' => PrevPara,
        ';' => RepeatFind(false),
        ',' => RepeatFind(true),
        'n' => Search(false),
        'N' => Search(true),
        '+' => NextLine,
        '-' => PrevLine,
        'g' => match rest.first() {
            None => return MotionParse::Incomplete,
            Some('g') => FileStart,
            Some('j') => Down,
            Some('k') => Up,
            Some('0') => RowStart,
            Some('$') => RowEnd,
            Some(_) => return MotionParse::Invalid,
        },
        'f' | 'F' | 't' | 'T' => match rest.first() {
            None => return MotionParse::Incomplete,
            Some(&ch) => Find { c: ch, forward: c == 'f' || c == 't', till: c == 't' || c == 'T' },
        },
        _ => return MotionParse::Invalid,
    };
    MotionParse::Done(m)
}

fn parse(keys: &[char]) -> Parse {
    // (Space shortcuts are caught by the app before the editor sees them)
    if keys.first() == Some(&' ') {
        return Parse::Invalid;
    }
    let (count1, n) = read_count(keys);
    let mut i = n;
    let Some(&c) = keys.get(i) else { return Parse::Incomplete };
    i += 1;
    match c {
        'd' | 'c' | 'y' => {
            let op = match c {
                'd' => Op::Delete,
                'c' => Op::Change,
                _ => Op::Yank,
            };
            let (count2, n) = read_count(&keys[i..]);
            i += n;
            let count = match (count1, count2) {
                (None, None) => None,
                (a, b) => Some(a.unwrap_or(1) * b.unwrap_or(1)),
            };
            let Some(&t) = keys.get(i) else { return Parse::Incomplete };
            i += 1;
            if t == c {
                return Parse::Done(count, Cmd::Operate(op, Target::Line));
            }
            if t == 'i' || t == 'a' {
                return match keys.get(i) {
                    None => Parse::Incomplete,
                    Some(&k) if "wWsp".contains(k) => {
                        Parse::Done(count, Cmd::Operate(op, Target::Object { inner: t == 'i', kind: k }))
                    }
                    Some(_) => Parse::Invalid,
                };
            }
            match parse_motion(t, &keys[i..]) {
                MotionParse::Incomplete => Parse::Incomplete,
                MotionParse::Invalid => Parse::Invalid,
                MotionParse::Done(m) => Parse::Done(count, Cmd::Operate(op, Target::Motion(m))),
            }
        }
        'r' => match keys.get(i) {
            None => Parse::Incomplete,
            Some(&ch) => Parse::Done(count1, Cmd::Replace(ch)),
        },
        'z' => match keys.get(i) {
            None => Parse::Incomplete,
            Some(_) => Parse::Done(None, Cmd::Nothing),
        },
        'x' | 'X' | 'D' | 'C' | 's' | 'S' | 'Y' | 'i' | 'a' | 'I' | 'A' | 'o' | 'O' | 'p' | 'P'
        | 'u' | 'J' | '~' | 'v' | 'V' | ':' | '/' | '?' | '.' => Parse::Done(count1, Cmd::Simple(c)),
        _ => match parse_motion(c, &keys[i..]) {
            MotionParse::Incomplete => Parse::Incomplete,
            MotionParse::Invalid => Parse::Invalid,
            MotionParse::Done(m) => Parse::Done(count1, Cmd::Move(m)),
        },
    }
}

// ----------------------------------------------------------------------
// Characters, words, sentences
// ----------------------------------------------------------------------

/// 0 = blank (or line end), 1 = word character, 2 = punctuation.
/// With `big` (W, B, E) everything that is not blank is one class.
fn class(c: Option<char>, big: bool) -> u8 {
    match c {
        None => 0,
        Some(c) if c.is_whitespace() => 0,
        Some(_) if big => 1,
        Some(c) if c.is_alphanumeric() || c == '_' || c == '\'' || c == '’' => 1,
        Some(_) => 2,
    }
}

fn is_sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

fn is_closing(c: char) -> bool {
    matches!(c, '"' | '\'' | '”' | '“' | '’' | '»' | ')' | ']')
}

fn first_non_blank(buf: &Buffer, line: usize) -> usize {
    buf.line(line).chars().take_while(|c| c.is_whitespace()).count().min(buf.line_len(line))
}

fn next_word_start(buf: &Buffer, p: Pos, big: bool) -> Pos {
    let mut p = p;
    let start = class(buf.char_at(p), big);
    if start != 0 {
        while p.col < buf.line_len(p.line) && class(buf.char_at(p), big) == start {
            p.col += 1;
        }
    }
    loop {
        if p.col >= buf.line_len(p.line) {
            if p.line + 1 >= buf.line_count() {
                return p;
            }
            p = Pos::new(p.line + 1, 0);
            if buf.line_len(p.line) == 0 {
                return p;
            }
            continue;
        }
        if class(buf.char_at(p), big) == 0 {
            p.col += 1;
            continue;
        }
        return p;
    }
}

fn word_end(buf: &Buffer, p: Pos, big: bool) -> Pos {
    let Some(mut p) = buf.next_pos(p) else { return p };
    while class(buf.char_at(p), big) == 0 {
        match buf.next_pos(p) {
            Some(n) => p = n,
            None => return p,
        }
    }
    let c = class(buf.char_at(p), big);
    while let Some(n) = buf.next_pos(p) {
        if n.line != p.line || class(buf.char_at(n), big) != c {
            break;
        }
        p = n;
    }
    p
}

/// Last character of the word under `p` (stays on `p` for a one-letter word).
fn end_of_this_word(buf: &Buffer, p: Pos, big: bool) -> Pos {
    let c = class(buf.char_at(p), big);
    let mut p = p;
    while p.col + 1 < buf.line_len(p.line) && class(buf.char_at(Pos::new(p.line, p.col + 1)), big) == c {
        p.col += 1;
    }
    p
}

fn word_back(buf: &Buffer, p: Pos, big: bool) -> Pos {
    let Some(mut p) = buf.prev_pos(p) else { return p };
    loop {
        if buf.line_len(p.line) == 0 {
            return p;
        }
        if class(buf.char_at(p), big) == 0 {
            match buf.prev_pos(p) {
                Some(n) => p = n,
                None => return p,
            }
            continue;
        }
        break;
    }
    let c = class(buf.char_at(p), big);
    while p.col > 0 && class(buf.char_at(Pos::new(p.line, p.col - 1)), big) == c {
        p.col -= 1;
    }
    p
}

fn chars_eq(a: char, b: char, icase: bool) -> bool {
    a == b || (icase && a.to_lowercase().eq(b.to_lowercase()))
}

fn match_at(line: &[char], i: usize, pat: &[char], icase: bool) -> bool {
    i + pat.len() <= line.len() && pat.iter().zip(&line[i..]).all(|(&p, &c)| chars_eq(p, c, icase))
}

/// Finds `pat` after (or before) `from`, wrapping around the end of the file.
/// Ignores case unless the pattern has a capital letter (like `smartcase`).
fn search(buf: &Buffer, from: Pos, pat: &str, backward: bool) -> Option<Pos> {
    let pat: Vec<char> = pat.chars().collect();
    if pat.is_empty() {
        return None;
    }
    let icase = !pat.iter().any(|c| c.is_uppercase());
    let n = buf.line_count();
    for step in 0..=n {
        let line_idx = if backward { (from.line + n * 2 - step) % n } else { (from.line + step) % n };
        let chars: Vec<char> = buf.line(line_idx).chars().collect();
        let candidates: Vec<usize> = (0..chars.len()).filter(|&i| match_at(&chars, i, &pat, icase)).collect();
        let found = if step == 0 {
            if backward {
                candidates.iter().rev().find(|&&i| i < from.col).copied()
            } else {
                candidates.iter().find(|&&i| i > from.col).copied()
            }
        } else if step == n {
            // back on the starting line after wrapping around
            if backward {
                candidates.iter().rev().find(|&&i| i >= from.col).copied()
            } else {
                candidates.iter().find(|&&i| i <= from.col).copied()
            }
        } else if backward {
            candidates.last().copied()
        } else {
            candidates.first().copied()
        };
        if let Some(col) = found {
            return Some(Pos::new(line_idx, col));
        }
    }
    None
}

/// What an operator works on: characters `[start, end)` or whole lines.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Range {
    Chars(Pos, Pos),
    Lines(usize, usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Exclusive,
    Inclusive,
    Linewise,
}

#[derive(Clone, Default)]
struct Register {
    text: String,
    linewise: bool,
}

// ----------------------------------------------------------------------
// The editor state machine
// ----------------------------------------------------------------------

pub struct Vim {
    pub mode: Mode,
    /// Normal/Visual keys typed so far for a command that is not complete yet.
    pending: Vec<char>,
    /// Text typed after `:`, `/` or `?`.
    pub cmdline: String,
    cmd_prefix: char,
    /// The other end of the selection in Visual mode.
    pub anchor: Pos,
    register: Register,
    /// Horizontal screen position kept while moving up and down.
    want_x: Option<f32>,
    last_search: Option<(String, bool)>,
    last_find: Option<(char, bool, bool)>,
    /// Keys of the change being typed now, and of the last finished change (for `.`).
    recording: Option<Vec<KeyPress>>,
    last_change: Vec<KeyPress>,
    replaying: bool,
    /// The count typed before the current command (`5G`), if any.
    last_count: Option<usize>,
    /// Standard typing instead of Vim keys (see `standard.rs`).
    pub standard: bool,
    /// Standard typing: the other end of the selection.
    sel: Option<Pos>,
    /// Standard typing: the kind of the change going on (undo steps).
    edit: Option<standard::Edit>,
}

impl Default for Vim {
    fn default() -> Self {
        Self::new()
    }
}

impl Vim {
    pub fn new() -> Self {
        Vim {
            mode: Mode::Normal,
            pending: Vec::new(),
            cmdline: String::new(),
            cmd_prefix: ':',
            anchor: Pos::default(),
            register: Register::default(),
            want_x: None,
            last_search: None,
            last_find: None,
            recording: None,
            last_change: Vec::new(),
            replaying: false,
            last_count: None,
            standard: false,
            sel: None,
            edit: None,
        }
    }

    /// Switches between Vim keys and Standard typing.
    pub fn set_standard(&mut self, standard: bool) {
        self.standard = standard;
        self.reset();
    }

    /// Back to Normal mode with nothing pending (used when another file opens).
    pub fn reset(&mut self) {
        self.mode = if self.standard { Mode::Insert } else { Mode::Normal };
        self.sel = None;
        self.edit = None;
        self.pending.clear();
        self.cmdline.clear();
        self.want_x = None;
        self.recording = None;
    }

    /// The command line as it should be shown (":w", "/word"), if typing one.
    pub fn cmdline_display(&self) -> Option<String> {
        (self.mode == Mode::Command).then(|| format!("{}{}", self.cmd_prefix, self.cmdline))
    }

    /// True when a key now starts a new command (Normal mode, nothing
    /// half typed): then Space is the start of a shortcut.
    /// (Never in Standard typing: there Space is always a space.)
    /// `p` / `P` would put now (Normal mode with at most a count, or a
    /// selection).
    pub fn can_put(&self) -> bool {
        !self.standard
            && match self.mode {
                Mode::Normal => self.pending.iter().all(char::is_ascii_digit),
                Mode::Visual | Mode::VisualLine => true,
                _ => false,
            }
    }

    pub fn is_idle(&self) -> bool {
        !self.standard && self.mode == Mode::Normal && self.pending.is_empty()
    }

    /// The selected text range in Visual modes: `(start, end)` inclusive,
    /// or whole lines for Visual Line.
    pub fn selection(&self, buf: &Buffer) -> Option<(Pos, Pos, bool)> {
        if self.standard {
            let (a, b) = self.std_selection(buf)?;
            return Some((a, buf.prev_pos(b).unwrap_or(a), false));
        }
        match self.mode {
            Mode::Visual | Mode::VisualLine => {
                let (a, b) = order(self.anchor, buf.cursor);
                Some((a, b, self.mode == Mode::VisualLine))
            }
            _ => None,
        }
    }

    // ------------------------------------------------------------------

    pub fn handle_key(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress, actions: &mut Vec<Action>) {
        if self.standard {
            return self.standard_key(buf, rows, k, actions);
        }
        // Ctrl-[ and Ctrl-c work as Escape everywhere
        let k = if k.ctrl && matches!(k.key, Key::Char('[') | Key::Char('c')) { KeyPress::plain(Key::Esc) } else { k };

        if !self.replaying {
            if self.mode == Mode::Normal && self.pending.is_empty() {
                self.recording = Some(vec![k]);
            } else if let Some(r) = self.recording.as_mut() {
                r.push(k);
            }
        }

        match self.mode {
            Mode::Normal => self.normal_key(buf, rows, k, actions),
            Mode::Insert => self.insert_key(buf, rows, k),
            Mode::Visual | Mode::VisualLine => self.visual_key(buf, rows, k, actions),
            Mode::Command => self.command_key(buf, k, actions),
        }
    }

    /// Mouse wheel: moves the cursor `n` screen rows (the text follows it).
    pub fn scroll(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, n: usize, down: bool) {
        let m = if down { Motion::Down } else { Motion::Up };
        if let Some((p, _)) = self.motion(buf, rows, m, n, false) {
            buf.cursor = self.clamp_for_mode(buf, p);
        }
    }

    /// Mouse click: puts the cursor at `p`.
    pub fn click(&mut self, buf: &mut Buffer, p: Pos) {
        self.pending.clear();
        self.want_x = None;
        self.sel = None;
        self.edit = None;
        if self.mode == Mode::Command {
            self.mode = Mode::Normal;
        }
        buf.cursor = self.clamp_for_mode(buf, p);
    }

    /// The selected words, if a part of one paragraph is selected.
    pub fn selected_text(&self, buf: &Buffer) -> Option<String> {
        let (a, b, linewise) = self.selection(buf)?;
        if linewise || a.line != b.line {
            return None;
        }
        Some(buf.text_range(a, Pos::new(b.line, b.col + 1)))
    }

    /// A place found with Find: Standard typing selects it (typing replaces
    /// it); Vim puts the cursor on its first letter, in Normal mode.
    pub fn show_found(&mut self, buf: &mut Buffer, a: Pos, b: Pos) {
        if self.standard {
            self.select(buf, a, b);
        } else {
            self.reset();
            buf.cursor = buf.clamp(a, false);
        }
    }

    pub fn select(&mut self, buf: &mut Buffer, from: Pos, to: Pos) {
        self.pending.clear();
        self.want_x = None;
        if self.standard {
            self.edit = None;
            self.sel = Some(buf.clamp(from, true));
            buf.cursor = buf.clamp(to, true);
            return;
        }
        self.leave_insert(buf);
        self.mode = Mode::Visual;
        self.anchor = buf.clamp(from, false);
        buf.cursor = buf.clamp(to, false);
    }

    /// Double click: select the word under `p`.
    pub fn select_word(&mut self, buf: &mut Buffer, p: Pos) {
        let p = buf.clamp(p, false);
        let chars: Vec<char> = buf.line(p.line).chars().collect();
        if chars.is_empty() {
            return self.click(buf, p);
        }
        let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '_';
        let kind = is_word(chars[p.col]);
        let mut a = p.col;
        while a > 0 && is_word(chars[a - 1]) == kind && !chars[a - 1].is_whitespace() == !chars[p.col].is_whitespace() {
            a -= 1;
        }
        let mut b = p.col;
        while b + 1 < chars.len() && is_word(chars[b + 1]) == kind && !chars[b + 1].is_whitespace() == !chars[p.col].is_whitespace() {
            b += 1;
        }
        // (Standard typing selects up to the cursor, not including it)
        let end = if self.standard { b + 1 } else { b };
        self.select(buf, Pos::new(p.line, a), Pos::new(p.line, end));
    }

    /// Ends Insert mode like Esc does (keeps undo and `.` correct).
    fn leave_insert(&mut self, buf: &mut Buffer) {
        if self.mode == Mode::Insert {
            buf.drop_checkpoint_if_unchanged();
            if !self.replaying
                && let Some(r) = self.recording.take()
            {
                self.last_change = r;
            }
        }
    }

    /// Ctrl+B (`strong`) / Ctrl+I: bold or italic on the selection, on the
    /// word under the cursor (Vim Normal mode), or on and off while typing.
    /// Pressed again, it takes the stars away (see `emphasis.rs`).
    pub fn emphasis(&mut self, buf: &mut Buffer, strong: bool, actions: &mut Vec<Action>) {
        let range = if self.standard {
            self.std_selection(buf)
        } else if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
            Some(match self.visual_range(buf) {
                Range::Chars(a, b) => (a, b),
                Range::Lines(f, t) => (Pos::new(f, 0), Pos::new(t, buf.line_len(t))),
            })
        } else if self.mode == Mode::Normal {
            let p = buf.cursor;
            let chars: Vec<char> = buf.line(p.line).chars().collect();
            let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '-';
            if !chars.get(p.col).is_some_and(|c| is_word(*c)) {
                actions.push(Action::Message("put the cursor on a word, or select the text".into()));
                return;
            }
            let (mut a, mut b) = (p.col, p.col + 1);
            while a > 0 && is_word(chars[a - 1]) {
                a -= 1;
            }
            while b < chars.len() && is_word(chars[b]) {
                b += 1;
            }
            Some((Pos::new(p.line, a), Pos::new(p.line, b)))
        } else {
            None
        };
        match range {
            Some((a, mut b)) => {
                // a selection up to the end of its line reaches the next one's start
                if b.line == a.line + 1 && b.col == 0 {
                    b = Pos::new(a.line, buf.line_len(a.line));
                }
                if a.line != b.line {
                    actions.push(Action::Message("bold and italic work inside one paragraph: select less".into()));
                    return;
                }
                buf.checkpoint();
                let end = crate::emphasis::toggle(buf, a.line, a.col, b.col, strong);
                self.sel = None;
                self.edit = None;
                if self.standard {
                    buf.cursor = Pos::new(a.line, end);
                } else {
                    self.pending.clear();
                    self.mode = Mode::Normal;
                    buf.cursor = buf.clamp(Pos::new(a.line, end.saturating_sub(1)), false);
                }
            }
            None if self.mode == Mode::Insert => {
                if self.standard {
                    buf.checkpoint();
                    self.edit = None;
                }
                buf.cursor = crate::emphasis::toggle_typing(buf, buf.cursor, strong);
            }
            None => {}
        }
    }

    /// Ctrl+A: select the whole file.
    pub fn select_all(&mut self, buf: &mut Buffer) {
        if self.standard {
            let last = buf.line_count() - 1;
            self.sel = Some(Pos::new(0, 0));
            buf.cursor = Pos::new(last, buf.line_len(last));
            self.edit = None;
            return;
        }
        self.leave_insert(buf);
        self.pending.clear();
        self.mode = Mode::VisualLine;
        self.anchor = Pos::new(0, 0);
        let last = buf.line_count() - 1;
        buf.cursor = buf.clamp(Pos::new(last, buf.line_len(last)), false);
    }

    pub fn has_selection(&self) -> bool {
        if self.standard {
            return self.sel.is_some();
        }
        matches!(self.mode, Mode::Visual | Mode::VisualLine)
    }

    pub fn paste_text(&mut self, buf: &mut Buffer, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.standard && self.mode != Mode::Command {
            return self.std_paste(buf, text);
        }
        match self.mode {
            Mode::Insert => {
                buf.cursor = buf.insert_text(buf.cursor, text);
            }
            Mode::Normal => {
                buf.checkpoint();
                let at = if buf.line_len(buf.cursor.line) > 0 {
                    Pos::new(buf.cursor.line, buf.cursor.col + 1)
                } else {
                    buf.cursor
                };
                let end = buf.insert_text(at, text);
                buf.cursor = buf.clamp(buf.prev_pos(end).unwrap_or(end), false);
            }
            Mode::Visual | Mode::VisualLine => {
                let range = self.visual_range(buf);
                buf.checkpoint();
                let at = self.remove_range(buf, range);
                let end = buf.insert_text(at, text);
                buf.cursor = buf.clamp(buf.prev_pos(end).unwrap_or(end), false);
                self.mode = Mode::Normal;
            }
            Mode::Command => {
                self.cmdline.push_str(text.lines().next().unwrap_or(""));
            }
        }
    }

    /// Ctrl+C in Visual mode: copy the selection and leave Visual mode.
    pub fn copy_selection(&mut self, buf: &mut Buffer, actions: &mut Vec<Action>) {
        if self.standard {
            return self.std_copy(buf, false, actions);
        }
        if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
            let range = self.visual_range(buf);
            self.operate(buf, Op::Yank, range, actions);
            self.mode = Mode::Normal;
        }
    }

    /// Ctrl+X in Visual mode: copy the selection, delete it, leave Visual mode.
    pub fn cut_selection(&mut self, buf: &mut Buffer, actions: &mut Vec<Action>) {
        if self.standard {
            return self.std_copy(buf, true, actions);
        }
        if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
            let range = self.visual_range(buf);
            let text = match range {
                Range::Chars(a, b) => buf.text_range(a, b),
                Range::Lines(f, t) => (f..=t).map(|i| buf.line(i)).collect::<Vec<_>>().join("\n") + "\n",
            };
            actions.push(Action::Yank(text));
            self.operate(buf, Op::Delete, range, actions);
            self.mode = Mode::Normal;
            buf.cursor = buf.clamp(buf.cursor, false);
        }
    }

    // ------------------------------------------------------------------
    // Normal mode
    // ------------------------------------------------------------------

    /// Arrow keys and friends become their Vim letters.
    fn special_to_char(key: Key, pending_empty: bool) -> Option<char> {
        Some(match key {
            Key::Char(c) => c,
            Key::Left | Key::Backspace => 'h',
            Key::Right => 'l',
            Key::Up => 'k',
            Key::Down => 'j',
            Key::Home => '0',
            Key::End => '$',
            Key::Enter => '+',
            Key::Delete if pending_empty => 'x',
            _ => return None,
        })
    }

    fn normal_key(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress, actions: &mut Vec<Action>) {
        if k.key == Key::Esc {
            self.pending.clear();
            self.recording = None;
            return;
        }
        if k.ctrl {
            self.pending.clear();
            self.recording = None;
            match k.key {
                Key::Char('r') => {
                    buf.redo();
                    buf.cursor = buf.clamp(buf.cursor, false);
                }
                Key::Char('d') => self.move_rows(buf, rows, 1, true),
                Key::Char('u') => self.move_rows(buf, rows, 1, false),
                Key::Char('f') => self.move_rows(buf, rows, 2, true),
                Key::Char('b') => self.move_rows(buf, rows, 2, false),
                _ => {}
            }
            return;
        }
        match k.key {
            Key::PageDown => return self.move_rows(buf, rows, 2, true),
            Key::PageUp => return self.move_rows(buf, rows, 2, false),
            _ => {}
        }
        let Some(c) = Self::special_to_char(k.key, self.pending.is_empty()) else { return };
        self.pending.push(c);
        match parse(&self.pending) {
            Parse::Incomplete => {}
            Parse::Invalid => {
                self.pending.clear();
                self.recording = None;
            }
            Parse::Done(count, cmd) => {
                self.pending.clear();
                self.run(buf, rows, count, cmd, actions);
            }
        }
    }

    /// Moves `halves` half-screens down or up (Ctrl-d, Ctrl-u, Page Down...).
    fn move_rows(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, halves: usize, down: bool) {
        let n = rows.half_page() * halves;
        let m = if down { Motion::Down } else { Motion::Up };
        if let Some((p, _)) = self.motion(buf, rows, m, n, false) {
            buf.cursor = self.clamp_for_mode(buf, p);
        }
    }

    fn clamp_for_mode(&self, buf: &Buffer, p: Pos) -> Pos {
        buf.clamp(p, self.mode == Mode::Insert)
    }

    /// Runs a complete Normal-mode command.
    fn run(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, count: Option<usize>, cmd: Cmd, actions: &mut Vec<Action>) {
        let n = count.unwrap_or(1).max(1);
        self.last_count = count;
        let mut is_change = false;
        match cmd {
            Cmd::Nothing => {}
            Cmd::Move(m) => {
                if let Some((p, _)) = self.motion(buf, rows, m, n, false) {
                    buf.cursor = buf.clamp(p, false);
                } else if matches!(m, Motion::Search(_)) {
                    self.search_failed(actions);
                }
                if !matches!(m, Motion::Up | Motion::Down) {
                    self.want_x = None;
                }
            }
            Cmd::Operate(op, target) => {
                is_change = op != Op::Yank;
                if let Some(range) = self.target_range(buf, rows, op, target, n) {
                    self.operate(buf, op, range, actions);
                } else {
                    is_change = false;
                }
                self.want_x = None;
            }
            Cmd::Replace(ch) => {
                let p = buf.cursor;
                let line: Vec<char> = buf.line(p.line).chars().collect();
                if p.col + n <= line.len() {
                    buf.checkpoint();
                    let mut new_line = line.clone();
                    for c in new_line.iter_mut().skip(p.col).take(n) {
                        *c = ch;
                    }
                    buf.set_line(p.line, new_line.into_iter().collect());
                    buf.cursor = Pos::new(p.line, p.col + n - 1);
                    is_change = true;
                }
            }
            Cmd::Simple(c) => {
                is_change = self.simple(buf, rows, c, n, count, actions);
            }
        }
        self.finish_command(is_change);
    }

    /// Ends the recording of a command for `.`.
    fn finish_command(&mut self, is_change: bool) {
        if self.replaying {
            return;
        }
        if self.mode == Mode::Insert {
            return; // keep recording until Escape
        }
        if is_change {
            if let Some(r) = self.recording.take() {
                self.last_change = r;
            }
        } else {
            self.recording = None;
        }
    }

    /// Simple one-letter commands. Returns true if the text was changed.
    fn simple(
        &mut self,
        buf: &mut Buffer,
        rows: &mut dyn Rows,
        c: char,
        n: usize,
        count: Option<usize>,
        actions: &mut Vec<Action>,
    ) -> bool {
        let cur = buf.cursor;
        let len = buf.line_len(cur.line);
        self.want_x = None;
        match c {
            'x' => {
                if len == 0 {
                    return false;
                }
                let end = Pos::new(cur.line, (cur.col + n).min(len));
                self.operate(buf, Op::Delete, Range::Chars(cur, end), actions);
            }
            'X' => {
                if cur.col == 0 {
                    return false;
                }
                let start = Pos::new(cur.line, cur.col.saturating_sub(n));
                self.operate(buf, Op::Delete, Range::Chars(start, cur), actions);
            }
            'D' => self.operate(buf, Op::Delete, Range::Chars(cur, Pos::new(cur.line, len)), actions),
            'C' => self.operate(buf, Op::Change, Range::Chars(cur, Pos::new(cur.line, len)), actions),
            's' => {
                let end = Pos::new(cur.line, (cur.col + n).min(len));
                self.operate(buf, Op::Change, Range::Chars(cur, end), actions);
            }
            'S' => {
                let last = (cur.line + n - 1).min(buf.line_count() - 1);
                self.operate(buf, Op::Change, Range::Lines(cur.line, last), actions);
            }
            'Y' => {
                let last = (cur.line + n - 1).min(buf.line_count() - 1);
                self.operate(buf, Op::Yank, Range::Lines(cur.line, last), actions);
                return false;
            }
            'i' | 'a' | 'I' | 'A' | 'o' | 'O' => {
                buf.checkpoint();
                buf.cursor = match c {
                    'i' => cur,
                    'a' => Pos::new(cur.line, if len > 0 { cur.col + 1 } else { 0 }),
                    'I' => Pos::new(cur.line, first_non_blank(buf, cur.line)),
                    'A' => Pos::new(cur.line, len),
                    'o' => {
                        buf.insert_lines(cur.line + 1, "");
                        Pos::new(cur.line + 1, 0)
                    }
                    _ => {
                        buf.insert_lines(cur.line, "");
                        Pos::new(cur.line, 0)
                    }
                };
                self.mode = Mode::Insert;
            }
            'p' | 'P' => return self.put(buf, c == 'p', n),
            'u' => {
                for _ in 0..n {
                    if !buf.undo() {
                        break;
                    }
                }
                buf.cursor = buf.clamp(buf.cursor, false);
                return false;
            }
            'J' => {
                buf.checkpoint();
                let joins = n.max(2) - 1;
                for _ in 0..joins {
                    match buf.join_lines(cur.line) {
                        Some(col) => buf.cursor = Pos::new(cur.line, col),
                        None => break,
                    }
                }
                buf.drop_checkpoint_if_unchanged();
                buf.cursor = buf.clamp(buf.cursor, false);
            }
            '~' => {
                if len == 0 {
                    return false;
                }
                buf.checkpoint();
                let end = (cur.col + n).min(len);
                let toggled = toggle_case(&buf.text_range(cur, Pos::new(cur.line, end)));
                buf.delete_range(cur, Pos::new(cur.line, end));
                buf.insert_text(cur, &toggled);
                buf.cursor = buf.clamp(Pos::new(cur.line, end), false);
            }
            'v' => {
                self.mode = Mode::Visual;
                self.anchor = cur;
                return false;
            }
            'V' => {
                self.mode = Mode::VisualLine;
                self.anchor = cur;
                return false;
            }
            ':' | '/' | '?' => {
                self.mode = Mode::Command;
                self.cmd_prefix = c;
                self.cmdline.clear();
                if c == ':'
                    && let Some(cnt) = count
                {
                    self.cmdline = format!(".,.+{}", cnt - 1);
                }
                return false;
            }
            '.' => {
                self.recording = None;
                if self.replaying || self.last_change.is_empty() {
                    return false;
                }
                let keys = self.last_change.clone();
                self.replaying = true;
                for _ in 0..n {
                    for &k in &keys {
                        self.handle_key(buf, rows, k, actions);
                    }
                    if self.mode == Mode::Insert {
                        self.handle_key(buf, rows, KeyPress::plain(Key::Esc), actions);
                    }
                }
                self.replaying = false;
                return false;
            }
            _ => return false,
        }
        true
    }

    fn put(&mut self, buf: &mut Buffer, after: bool, n: usize) -> bool {
        if self.register.text.is_empty() && !self.register.linewise {
            return false;
        }
        buf.checkpoint();
        let cur = buf.cursor;
        if self.register.linewise {
            let text = vec![self.register.text.as_str(); n].join("\n");
            let at = if after { cur.line + 1 } else { cur.line };
            buf.insert_lines(at, &text);
            buf.cursor = Pos::new(at, first_non_blank(buf, at));
        } else {
            let text = self.register.text.repeat(n);
            let at = if after && buf.line_len(cur.line) > 0 { Pos::new(cur.line, cur.col + 1) } else { cur };
            let end = buf.insert_text(at, &text);
            buf.cursor = buf.clamp(buf.prev_pos(end).unwrap_or(end), false);
        }
        true
    }

    // ------------------------------------------------------------------
    // Motions and ranges
    // ------------------------------------------------------------------

    /// Where motion `m` (repeated `n` times) goes from the cursor.
    /// `for_op` is true when the motion follows an operator such as `d`.
    fn motion(&mut self, buf: &Buffer, rows: &mut dyn Rows, m: Motion, n: usize, for_op: bool) -> Option<(Pos, Kind)> {
        let cur = buf.cursor;
        let last_line = buf.line_count() - 1;
        let res = match m {
            Motion::Left => (Pos::new(cur.line, cur.col.saturating_sub(n)), Kind::Exclusive),
            Motion::Right => {
                let len = buf.line_len(cur.line);
                let max = if for_op || self.mode == Mode::Insert { len } else { len.saturating_sub(1) };
                (Pos::new(cur.line, (cur.col + n).min(max)), Kind::Exclusive)
            }
            Motion::Down | Motion::Up if for_op => {
                let line = if m == Motion::Down { cur.line + n } else { cur.line.checked_sub(n)? };
                if line > last_line || line == cur.line {
                    return None;
                }
                (Pos::new(line, cur.col), Kind::Linewise)
            }
            Motion::Down => {
                let x = self.want_x.unwrap_or_else(|| rows.x_of(buf, cur.line, cur.col));
                let mut p = cur;
                for _ in 0..n {
                    if let Some(c) = rows.row_down(buf, p.line, p.col, x) {
                        p.col = c;
                    } else if p.line < last_line {
                        p.line += 1;
                        p.col = rows.first_row_col(buf, p.line, x);
                    } else {
                        break;
                    }
                }
                self.want_x = Some(x);
                (p, Kind::Exclusive)
            }
            Motion::Up => {
                let x = self.want_x.unwrap_or_else(|| rows.x_of(buf, cur.line, cur.col));
                let mut p = cur;
                for _ in 0..n {
                    if let Some(c) = rows.row_up(buf, p.line, p.col, x) {
                        p.col = c;
                    } else if p.line > 0 {
                        p.line -= 1;
                        p.col = rows.last_row_col(buf, p.line, x);
                    } else {
                        break;
                    }
                }
                self.want_x = Some(x);
                (p, Kind::Exclusive)
            }
            Motion::WordFwd(big) => {
                let mut p = cur;
                for i in 0..n {
                    let next = next_word_start(buf, p, big);
                    // `dw` on the last word of a line stops at the line end
                    if for_op && i == n - 1 && next.line > p.line {
                        p = Pos::new(p.line, buf.line_len(p.line));
                        break;
                    }
                    p = next;
                }
                (p, Kind::Exclusive)
            }
            Motion::WordBack(big) => {
                let mut p = cur;
                for _ in 0..n {
                    p = word_back(buf, p, big);
                }
                (p, Kind::Exclusive)
            }
            Motion::WordEnd(big) => {
                let mut p = cur;
                for _ in 0..n {
                    p = word_end(buf, p, big);
                }
                (p, Kind::Inclusive)
            }
            Motion::RowStart if for_op => (Pos::new(cur.line, 0), Kind::Exclusive),
            Motion::RowStart => (Pos::new(cur.line, rows.row_start(buf, cur.line, cur.col)), Kind::Exclusive),
            Motion::FirstNonBlank => (Pos::new(cur.line, first_non_blank(buf, cur.line)), Kind::Exclusive),
            Motion::RowEnd if for_op => (Pos::new(cur.line, buf.line_len(cur.line)), Kind::Exclusive),
            Motion::RowEnd => (Pos::new(cur.line, rows.row_end(buf, cur.line, cur.col)), Kind::Exclusive),
            Motion::FileStart | Motion::FileEnd => {
                let line = match (m, self.last_count.map(|c| c.saturating_sub(1))) {
                    (_, Some(l)) => l.min(last_line),
                    (Motion::FileStart, None) => 0,
                    _ => last_line,
                };
                (Pos::new(line, first_non_blank(buf, line)), Kind::Linewise)
            }
            Motion::NextPara => {
                let line = cur.line + n;
                if line > last_line {
                    (Pos::new(last_line, buf.line_len(last_line)), Kind::Exclusive)
                } else {
                    (Pos::new(line, 0), Kind::Exclusive)
                }
            }
            Motion::PrevPara => {
                let back = if cur.col > 0 { n - 1 } else { n };
                (Pos::new(cur.line.saturating_sub(back), 0), Kind::Exclusive)
            }
            Motion::NextLine | Motion::PrevLine => {
                let line = if m == Motion::NextLine { cur.line + n } else { cur.line.checked_sub(n)? };
                if line > last_line {
                    return None;
                }
                (Pos::new(line, first_non_blank(buf, line)), Kind::Linewise)
            }
            Motion::Find { c, forward, till } => {
                self.last_find = Some((c, forward, till));
                (self.find_char(buf, c, forward, till, n, false)?, if forward { Kind::Inclusive } else { Kind::Exclusive })
            }
            Motion::RepeatFind(reverse) => {
                let (c, forward, till) = self.last_find?;
                let forward = forward != reverse;
                (self.find_char(buf, c, forward, till, n, true)?, if forward { Kind::Inclusive } else { Kind::Exclusive })
            }
            Motion::Search(reverse) => {
                let (pat, backward) = self.last_search.clone()?;
                let mut p = cur;
                for _ in 0..n {
                    p = search(buf, p, &pat, backward != reverse)?;
                }
                (p, Kind::Exclusive)
            }
        };
        Some(res)
    }

    fn find_char(&self, buf: &Buffer, c: char, forward: bool, till: bool, n: usize, repeat: bool) -> Option<Pos> {
        let cur = buf.cursor;
        let line: Vec<char> = buf.line(cur.line).chars().collect();
        let mut col = cur.col;
        for i in 0..n {
            // when repeating `t`, skip the character right next to the cursor
            let skip = if till && repeat && i == 0 { 1 } else { 0 };
            if forward {
                let start = col + 1 + skip;
                col = (start..line.len()).find(|&j| line[j] == c)?;
            } else {
                let end = col.checked_sub(skip)?;
                col = (0..end).rev().find(|&j| line[j] == c)?;
            }
        }
        if till {
            col = if forward { col - 1 } else { col + 1 };
        }
        Some(Pos::new(cur.line, col))
    }

    fn target_range(&mut self, buf: &Buffer, rows: &mut dyn Rows, op: Op, target: Target, n: usize) -> Option<Range> {
        let cur = buf.cursor;
        let last = buf.line_count() - 1;
        match target {
            Target::Line => Some(Range::Lines(cur.line, (cur.line + n - 1).min(last))),
            Target::Object { inner, kind } => self.object(buf, inner, kind),
            Target::Motion(m) => {
                // `cw` on a word changes only to the end of that word
                if let Motion::WordFwd(big) = m
                    && op == Op::Change
                    && class(buf.char_at(cur), big) != 0
                {
                    let mut p = end_of_this_word(buf, cur, big);
                    for _ in 1..n {
                        p = word_end(buf, p, big);
                    }
                    let end = if p.col < buf.line_len(p.line) { Pos::new(p.line, p.col + 1) } else { p };
                    return Some(Range::Chars(cur, end));
                }
                let (p, kind) = self.motion(buf, rows, m, n, true)?;
                Some(match kind {
                    Kind::Linewise => {
                        let (a, b) = if p.line < cur.line { (p.line, cur.line) } else { (cur.line, p.line) };
                        Range::Lines(a, b)
                    }
                    Kind::Exclusive => {
                        let (a, b) = order(cur, p);
                        if a == b {
                            return None;
                        }
                        Range::Chars(a, b)
                    }
                    Kind::Inclusive => {
                        let (a, b) = order(cur, p);
                        let end = if b.col < buf.line_len(b.line) { Pos::new(b.line, b.col + 1) } else { b };
                        Range::Chars(a, end)
                    }
                })
            }
        }
    }

    /// Text objects: word (`iw`/`aw`), sentence (`is`/`as`), paragraph (`ip`/`ap`).
    fn object(&self, buf: &Buffer, inner: bool, kind: char) -> Option<Range> {
        let cur = buf.cursor;
        let line: Vec<char> = buf.line(cur.line).chars().collect();
        match kind {
            'p' => {
                let mut last = cur.line;
                if !inner {
                    while last + 1 < buf.line_count() && buf.line(last + 1).trim().is_empty() {
                        last += 1;
                    }
                }
                Some(Range::Lines(cur.line, last))
            }
            'w' | 'W' => {
                if line.is_empty() {
                    return None;
                }
                let big = kind == 'W';
                let col = cur.col.min(line.len() - 1);
                let cls = class(Some(line[col]), big);
                let mut s = col;
                while s > 0 && class(Some(line[s - 1]), big) == cls {
                    s -= 1;
                }
                let mut e = col + 1;
                while e < line.len() && class(Some(line[e]), big) == cls {
                    e += 1;
                }
                if !inner {
                    if cls == 0 {
                        // on blanks: blanks plus the next word
                        if e < line.len() {
                            let c2 = class(Some(line[e]), big);
                            while e < line.len() && class(Some(line[e]), big) == c2 {
                                e += 1;
                            }
                        }
                    } else if e < line.len() && line[e].is_whitespace() {
                        while e < line.len() && line[e].is_whitespace() {
                            e += 1;
                        }
                    } else {
                        while s > 0 && line[s - 1].is_whitespace() {
                            s -= 1;
                        }
                    }
                }
                Some(Range::Chars(Pos::new(cur.line, s), Pos::new(cur.line, e)))
            }
            's' => {
                if line.is_empty() {
                    return None;
                }
                let col = cur.col.min(line.len() - 1);
                // start: after the previous sentence end + blanks
                let mut s = 0;
                let mut j = col;
                while j > 0 {
                    j -= 1;
                    if is_sentence_end(line[j]) && j < col && line.get(j + 1).is_some_and(|c| c.is_whitespace() || is_closing(*c)) {
                        let mut k = j + 1;
                        while k < line.len() && is_closing(line[k]) {
                            k += 1;
                        }
                        if k <= col && k < line.len() && line[k].is_whitespace() {
                            s = k;
                            break;
                        }
                    }
                }
                while s < line.len() && line[s].is_whitespace() && s < col {
                    s += 1;
                }
                // end: after the next sentence end (with closing quotes)
                let mut e = line.len();
                let mut k = col.max(s);
                while k < line.len() {
                    if is_sentence_end(line[k]) {
                        let mut m = k + 1;
                        while m < line.len() && (is_sentence_end(line[m]) || is_closing(line[m])) {
                            m += 1;
                        }
                        if m == line.len() || line[m].is_whitespace() {
                            e = m;
                            break;
                        }
                    }
                    k += 1;
                }
                if !inner {
                    while e < line.len() && line[e].is_whitespace() {
                        e += 1;
                    }
                }
                Some(Range::Chars(Pos::new(cur.line, s), Pos::new(cur.line, e)))
            }
            _ => None,
        }
    }

    /// Text another program copied becomes what `p` puts (a whole line when
    /// it ends with a line end, as Vim does).
    pub fn use_clipboard(&mut self, text: String) {
        let linewise = text.ends_with('\n');
        let text = if linewise { text.trim_end_matches('\n').to_string() } else { text };
        self.set_register(text, linewise);
    }

    fn set_register(&mut self, text: String, linewise: bool) {
        self.register = Register { text, linewise };
    }

    /// Removes a range and returns where the cursor should go.
    fn remove_range(&mut self, buf: &mut Buffer, range: Range) -> Pos {
        match range {
            Range::Chars(a, b) => {
                let t = buf.delete_range(a, b);
                self.set_register(t, false);
                a
            }
            Range::Lines(f, t) => {
                let text = buf.delete_lines(f, t);
                self.set_register(text, true);
                let line = f.min(buf.line_count() - 1);
                Pos::new(line, first_non_blank(buf, line))
            }
        }
    }

    fn operate(&mut self, buf: &mut Buffer, op: Op, range: Range, actions: &mut Vec<Action>) {
        match op {
            Op::Yank => {
                let (text, linewise, start) = match range {
                    Range::Chars(a, b) => (buf.text_range(a, b), false, a),
                    Range::Lines(f, t) => {
                        let text = (f..=t).map(|i| buf.line(i)).collect::<Vec<_>>().join("\n");
                        (text, true, Pos::new(f, buf.cursor.col))
                    }
                };
                let mut clip = text.clone();
                if linewise {
                    clip.push('\n');
                }
                actions.push(Action::Yank(clip));
                self.set_register(text, linewise);
                buf.cursor = buf.clamp(start.min(buf.cursor), false);
            }
            Op::Delete => {
                buf.checkpoint();
                let p = self.remove_range(buf, range);
                buf.cursor = buf.clamp(p, false);
            }
            Op::Change => {
                buf.checkpoint();
                let p = match range {
                    Range::Lines(f, t) => {
                        let text = (f..=t).map(|i| buf.line(i)).collect::<Vec<_>>().join("\n");
                        self.set_register(text, true);
                        if t > f {
                            buf.delete_lines(f + 1, t);
                        }
                        let indent: String = buf.line(f).chars().take_while(|c| c.is_whitespace()).collect();
                        let col = char_len(&indent);
                        buf.set_line(f, indent);
                        Pos::new(f, col)
                    }
                    chars => self.remove_range(buf, chars),
                };
                buf.cursor = buf.clamp(p, true);
                self.mode = Mode::Insert;
            }
        }
    }

    // ------------------------------------------------------------------
    // Insert mode
    // ------------------------------------------------------------------

    fn insert_key(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress) {
        let cur = buf.cursor;
        if k.ctrl {
            match k.key {
                Key::Char('w') | Key::Backspace => self.delete_word_back(buf),
                Key::Char('u') => {
                    if cur.col > 0 {
                        buf.delete_range(Pos::new(cur.line, 0), cur);
                        buf.cursor = Pos::new(cur.line, 0);
                    }
                }
                Key::Char('h') => self.backspace(buf),
                Key::Char('j') | Key::Char('m') => buf.cursor = buf.insert_text(cur, "\n"),
                Key::Delete => {
                    let end = next_word_start(buf, cur, false);
                    buf.delete_range(cur, end);
                }
                Key::Left => buf.cursor = word_back(buf, cur, false),
                Key::Right => buf.cursor = buf.clamp(next_word_start(buf, cur, false), true),
                Key::Home => buf.cursor = Pos::new(0, 0),
                Key::End => {
                    let l = buf.line_count() - 1;
                    buf.cursor = Pos::new(l, buf.line_len(l));
                }
                _ => {}
            }
            self.want_x = None;
            return;
        }
        match k.key {
            Key::Esc => {
                buf.drop_checkpoint_if_unchanged();
                self.mode = Mode::Normal;
                buf.cursor = buf.clamp(Pos::new(cur.line, cur.col.saturating_sub(1)), false);
                if !self.replaying
                    && let Some(r) = self.recording.take()
                {
                    self.last_change = r;
                }
            }
            // "--" becomes the long dialogue dash while typing
            Key::Char('-') if cur.col > 0 && buf.char_at(Pos::new(cur.line, cur.col - 1)) == Some('-') => {
                let start = Pos::new(cur.line, cur.col - 1);
                buf.delete_range(start, cur);
                buf.cursor = buf.insert_char(start, '—');
            }
            Key::Char(c) => buf.cursor = buf.insert_char(cur, c),
            Key::Tab => {}
            Key::Enter => buf.cursor = buf.insert_text(cur, "\n"),
            Key::Backspace => self.backspace(buf),
            Key::Delete => {
                if let Some(next) = buf.next_pos(cur) {
                    buf.delete_range(cur, next);
                }
            }
            Key::Left => buf.cursor = Pos::new(cur.line, cur.col.saturating_sub(1)),
            Key::Right => buf.cursor = buf.clamp(Pos::new(cur.line, cur.col + 1), true),
            Key::Home => buf.cursor = Pos::new(cur.line, rows.row_start(buf, cur.line, cur.col)),
            Key::End => {
                let end = rows.row_end(buf, cur.line, cur.col) + 1;
                buf.cursor = buf.clamp(Pos::new(cur.line, end), true);
            }
            Key::Up | Key::Down => {
                if let Some((p, _)) = self.motion(buf, rows, if k.key == Key::Up { Motion::Up } else { Motion::Down }, 1, false) {
                    buf.cursor = buf.clamp(p, true);
                }
                return;
            }
            Key::PageUp | Key::PageDown => {
                let m = if k.key == Key::PageUp { Motion::Up } else { Motion::Down };
                let n = rows.half_page() * 2;
                if let Some((p, _)) = self.motion(buf, rows, m, n, false) {
                    buf.cursor = buf.clamp(p, true);
                }
                return;
            }
        }
        self.want_x = None;
    }

    fn backspace(&mut self, buf: &mut Buffer) {
        let cur = buf.cursor;
        if let Some(prev) = buf.prev_pos(cur) {
            buf.delete_range(prev, cur);
            buf.cursor = prev;
        }
    }

    fn delete_word_back(&mut self, buf: &mut Buffer) {
        let cur = buf.cursor;
        if cur.col == 0 {
            return self.backspace(buf);
        }
        let line: Vec<char> = buf.line(cur.line).chars().collect();
        let mut s = cur.col.min(line.len());
        while s > 0 && line[s - 1].is_whitespace() {
            s -= 1;
        }
        if s > 0 {
            let cls = class(Some(line[s - 1]), false);
            while s > 0 && class(Some(line[s - 1]), false) == cls {
                s -= 1;
            }
        }
        buf.delete_range(Pos::new(cur.line, s), cur);
        buf.cursor = Pos::new(cur.line, s);
    }

    // ------------------------------------------------------------------
    // Visual mode
    // ------------------------------------------------------------------

    fn visual_range(&self, buf: &Buffer) -> Range {
        let (a, b) = order(self.anchor, buf.cursor);
        if self.mode == Mode::VisualLine {
            return Range::Lines(a.line, b.line);
        }
        let len = buf.line_len(b.line);
        let end = if b.col < len {
            Pos::new(b.line, b.col + 1)
        } else if b.line + 1 < buf.line_count() {
            Pos::new(b.line + 1, 0)
        } else {
            Pos::new(b.line, len)
        };
        Range::Chars(a, end)
    }

    fn visual_key(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress, actions: &mut Vec<Action>) {
        if k.key == Key::Esc {
            self.pending.clear();
            self.mode = Mode::Normal;
            buf.cursor = buf.clamp(buf.cursor, false);
            return;
        }
        if k.ctrl {
            match k.key {
                Key::Char('d') => self.move_rows(buf, rows, 1, true),
                Key::Char('u') => self.move_rows(buf, rows, 1, false),
                _ => {}
            }
            return;
        }
        if self.pending.is_empty()
            && let Key::Char(c) = k.key
        {
            let range = self.visual_range(buf);
            let lines = match range {
                Range::Chars(a, b) => Range::Lines(a.line, if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line }),
                r => r,
            };
            let done = match c {
                'v' | 'V' => {
                    let want = if c == 'v' { Mode::Visual } else { Mode::VisualLine };
                    if self.mode == want {
                        self.mode = Mode::Normal;
                        buf.cursor = buf.clamp(buf.cursor, false);
                    } else {
                        self.mode = want;
                    }
                    return;
                }
                'o' => {
                    std::mem::swap(&mut self.anchor, &mut buf.cursor);
                    return;
                }
                'd' | 'x' => {
                    self.operate(buf, Op::Delete, range, actions);
                    true
                }
                'D' | 'X' => {
                    self.operate(buf, Op::Delete, lines, actions);
                    true
                }
                'y' => {
                    self.operate(buf, Op::Yank, range, actions);
                    true
                }
                'Y' => {
                    self.operate(buf, Op::Yank, lines, actions);
                    true
                }
                'c' | 's' => {
                    self.mode = Mode::Normal;
                    self.operate(buf, Op::Change, range, actions);
                    return;
                }
                'C' | 'S' | 'R' => {
                    self.mode = Mode::Normal;
                    self.operate(buf, Op::Change, lines, actions);
                    return;
                }
                '~' | 'u' | 'U' => {
                    if let Range::Chars(a, b) = range {
                        buf.checkpoint();
                        let t = buf.text_range(a, b);
                        let new = match c {
                            '~' => toggle_case(&t),
                            'u' => t.to_lowercase(),
                            _ => t.to_uppercase(),
                        };
                        buf.delete_range(a, b);
                        buf.insert_text(a, &new);
                        buf.cursor = a;
                    } else if let Range::Lines(f, t) = range {
                        buf.checkpoint();
                        for i in f..=t {
                            let l = buf.line(i).to_string();
                            let new = match c {
                                '~' => toggle_case(&l),
                                'u' => l.to_lowercase(),
                                _ => l.to_uppercase(),
                            };
                            buf.set_line(i, new);
                        }
                        buf.cursor = Pos::new(f, 0);
                    }
                    true
                }
                'J' => {
                    if let Range::Lines(f, t) = lines {
                        buf.checkpoint();
                        for _ in f..t.max(f + 1) {
                            if let Some(col) = buf.join_lines(f) {
                                buf.cursor = Pos::new(f, col);
                            }
                        }
                    }
                    true
                }
                'p' | 'P' => {
                    let reg = self.register.clone();
                    buf.checkpoint();
                    let at = self.remove_range(buf, range);
                    if reg.linewise {
                        let line = if matches!(range, Range::Lines(..)) { at.line } else { at.line + 1 };
                        buf.insert_lines(line, &reg.text);
                        buf.cursor = Pos::new(line, 0);
                    } else {
                        let end = buf.insert_text(at, &reg.text);
                        buf.cursor = buf.prev_pos(end).unwrap_or(end);
                    }
                    self.register = reg;
                    true
                }
                _ => false,
            };
            if done {
                self.mode = Mode::Normal;
                buf.cursor = buf.clamp(buf.cursor, false);
                return;
            }
        }
        // Everything else is a motion that moves the cursor (and the selection)
        let Some(c) = Self::special_to_char(k.key, false) else { return };
        self.pending.push(c);
        match parse(&self.pending) {
            Parse::Incomplete => {}
            Parse::Invalid => self.pending.clear(),
            Parse::Done(count, cmd) => {
                self.pending.clear();
                if let Cmd::Move(m) = cmd {
                    let n = count.unwrap_or(1).max(1);
                    self.last_count = count;
                    if let Some((p, _)) = self.motion(buf, rows, m, n, false) {
                        buf.cursor = buf.clamp(p, false);
                    }
                    if !matches!(m, Motion::Up | Motion::Down) {
                        self.want_x = None;
                    }
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Command line (`:w`, `/word`)
    // ------------------------------------------------------------------

    fn command_key(&mut self, buf: &mut Buffer, k: KeyPress, actions: &mut Vec<Action>) {
        match k.key {
            Key::Esc => {
                self.mode = Mode::Normal;
                self.cmdline.clear();
            }
            Key::Backspace => {
                if self.cmdline.pop().is_none() {
                    self.mode = Mode::Normal;
                }
            }
            Key::Char(c) if !k.ctrl => self.cmdline.push(c),
            Key::Enter => {
                self.mode = Mode::Normal;
                let cmd = std::mem::take(&mut self.cmdline);
                if self.cmd_prefix == ':' {
                    self.ex_command(buf, cmd.trim(), actions);
                } else {
                    let backward = self.cmd_prefix == '?';
                    let pat = if cmd.is_empty() { self.last_search.as_ref().map(|s| s.0.clone()) } else { Some(cmd) };
                    if let Some(pat) = pat {
                        self.last_search = Some((pat.clone(), backward));
                        match search(buf, buf.cursor, &pat, backward) {
                            Some(p) => buf.cursor = p,
                            None => actions.push(Action::Message(format!("not found: {pat}"))),
                        }
                    }
                }
                self.recording = None;
            }
            _ => {}
        }
    }

    fn search_failed(&self, actions: &mut Vec<Action>) {
        let msg = match &self.last_search {
            Some((pat, _)) => format!("not found: {pat}"),
            None => "no previous search".to_string(),
        };
        actions.push(Action::Message(msg));
    }

    fn ex_command(&mut self, buf: &mut Buffer, cmd: &str, actions: &mut Vec<Action>) {
        match cmd {
            "" | "noh" | "nohlsearch" => {}
            "w" | "write" => actions.push(Action::Save),
            "q" | "q!" | "qa" | "qa!" | "quit" => actions.push(Action::Quit),
            "wq" | "x" | "wqa" | "xa" => {
                actions.push(Action::Save);
                actions.push(Action::Quit);
            }
            "goal" => actions.push(Action::EditGoal),
            _ => {
                if let Ok(n) = cmd.parse::<usize>() {
                    let line = n.saturating_sub(1).min(buf.line_count() - 1);
                    buf.cursor = Pos::new(line, first_non_blank(buf, line));
                } else if let Some(rest) = cmd.strip_prefix("goal ") {
                    match rest.trim().parse::<u32>() {
                        Ok(g) => actions.push(Action::SetGoal(g)),
                        Err(_) => actions.push(Action::Message("the goal must be a number".into())),
                    }
                } else {
                    actions.push(Action::Message(format!("unknown command: {cmd}")));
                }
            }
        }
    }
}

fn order(a: Pos, b: Pos) -> (Pos, Pos) {
    if a <= b { (a, b) } else { (b, a) }
}

fn toggle_case(s: &str) -> String {
    s.chars()
        .flat_map(|c| -> Box<dyn Iterator<Item = char>> {
            if c.is_uppercase() {
                Box::new(c.to_lowercase())
            } else if c.is_lowercase() {
                Box::new(c.to_uppercase())
            } else {
                Box::new(std::iter::once(c))
            }
        })
        .collect()
}

mod standard;

#[cfg(test)]
mod tests;
