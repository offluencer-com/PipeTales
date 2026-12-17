//! The app: connects the window, the keys, the text, the tree, saving,
//! word counting and compiling. Every frame (only when something happens:
//! a key, the mouse, a finished compile) `ui` runs once.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui::{self, Align2, Event, FontId, MouseWheelUnit, Pos2, Rect, ViewportCommand, pos2, vec2};

use crate::backup;
use crate::buffer::{Buffer, Pos};
use crate::history::{self, History, Version};
use crate::history_page::{HistoryEvent, HistoryView};
use crate::compile::{self, parse_image};
use crate::input::{InputResult, LineInput};
use crate::map::{MapEvent, MapView};
use crate::plot::{Board, BoardEvent};
use crate::project::{self, Book, FileKind};
use crate::archive;
use crate::keys::{self, Cmd, Keymap, LeaderMatch};
use crate::palette::{Popup, PopupResult};
use crate::settings;
use crate::settings_page::{Section, SettingsEvent, SettingsPage};
use crate::stats::{self, Align, Config, Daily, count_words};
use crate::tree::{Tree, TreeCmd, TreeEvent};
use crate::find::{FindEvent, FindPage};
use crate::update::{self, Updater};
use crate::view::{self, Editor, Pictures, Placed, TextLayout, theme};
use crate::vim::{Action, Key, KeyPress, Mode, Vim};

/// Save this long after the last change.
const AUTOSAVE_AFTER: Duration = Duration::from_millis(800);
/// How long `Space l` waits for a following `v` before compiling.
const LEADER_WAIT: Duration = Duration::from_millis(650);
/// After Space and a short pause, a reminder shows the keys that can follow.
const WHICH_KEY_AFTER: Duration = Duration::from_millis(500);
/// Height of the two buttons (update, settings) under the tree.
const FOOTER_H: f32 = 44.0;
/// A new version of the open file is kept after this long without typing.
const VERSION_AFTER: Duration = Duration::from_secs(120);
/// The longest the window waits for the backup when it closes.
const BACKUP_ON_EXIT_WAIT: Duration = Duration::from_secs(20);

/// What the big area right of the tree shows.
enum Page {
    Text,
    Plot(Box<Board>),
    Map(MapView),
    History(HistoryView),
    Settings(Box<SettingsPage>),
    Find(Box<FindPage>),
}

/// A backup running in the background.
struct BackupJob {
    rx: Receiver<Result<backup::Report, String>>,
    thread: JoinHandle<()>,
}

/// News from the background PDF build.
enum CompileMsg {
    Status(String),
    Done(Result<PathBuf, String>),
}

pub struct App {
    config: Config,
    book: Book,
    buf: Buffer,
    vim: Vim,
    file: Option<PathBuf>,
    kind: FileKind,
    saved_version: u64,
    seen_version: u64,
    last_change: Instant,
    file_mtime: Option<SystemTime>,
    /// Cursor positions of files opened in this session.
    positions: HashMap<PathBuf, Pos>,
    tree: Tree,
    scene_words: HashMap<PathBuf, usize>,
    counted_version: u64,
    daily: Daily,
    goal_input: Option<LineInput>,
    book_input: Option<LineInput>,
    message: Option<(String, Instant)>,
    compile_rx: Option<Receiver<CompileMsg>>,
    viewer: Option<Child>,
    leader_since: Option<Instant>,
    pictures: Pictures,
    placed: Vec<Placed>,
    /// The chapter title or scene break above the open scene.
    header: Option<project::SceneHeader>,
    /// Steady typing fades the tree and the counter away.
    focus: crate::focus::Focus,
    /// Was the daily goal reached at the last frame (None before the first),
    /// and when it was reached here (the pipe smokes for a moment).
    goal_done: Option<bool>,
    goal_lit: Option<Instant>,
    /// Where the notes card was dragged (None: the top right), and the
    /// grab point while it is being dragged.
    notes_pos: Option<Pos2>,
    notes_drag: Option<egui::Vec2>,
    /// Choosing a folder's icon (a small window over the page).
    icon_pick: Option<crate::icon_picker::IconPicker>,
    /// The notes of the open scene (a panel at the right).
    notes: crate::notes::Panel,
    notes_rect: Rect,
    /// The system clipboard (for Vim's `p`), and the last text this app
    /// copied: when the clipboard holds something else, another program
    /// copied it.
    clipboard: crate::clip::SystemClipboard,
    last_yank: String,
    /// What was looked for last (the Find page starts with it).
    last_find: String,
    /// The texts before the last Replace, for its Undo.
    find_undo: Option<Vec<(PathBuf, String)>>,
    counter_rect: Rect,
    tree_rect: Rect,
    /// The shortcuts (defaults + your changes).
    keys: Keymap,
    /// Space was pressed: the letters typed after it, while a shortcut is
    /// being typed.
    leader: Option<String>,
    /// The command palette or the book menu, when one is open.
    popup: Option<Popup>,
    /// Export or import of a book (.zip), running in the background.
    transfer_rx: Option<Receiver<Transfer>>,
    /// Colours of a theme being made or looked at are on screen (not saved).
    theme_preview: bool,
    /// The system's folder window is open (for the backup folder): its
    /// answer, and when it opened.
    folder_rx: Option<(Receiver<Option<PathBuf>>, Instant)>,
    updater: Updater,
    update_rect: Rect,
    settings_rect: Rect,
    /// Where a mouse drag started in the text (for selecting with the mouse).
    drag_from: Option<(Pos2, Pos)>,
    /// While the mouse button is held in the text: where the cursor's row
    /// stays on screen (the text does not jump to the middle under the mouse).
    hold_y: Option<f32>,
    /// After letting go: the row glides back to the middle from here.
    settle: Option<(f32, std::time::Instant)>,
    /// The last frame of a mouse selection (to scroll by time, not by frame).
    drag_tick: Option<std::time::Instant>,
    /// Rows still to run past the edge (less than one).
    drag_rows: f32,
    scroll_acc: f32,
    /// Book title and author (from book.txt), shown at the top of the tree.
    title: String,
    author: String,
    page: Page,
    /// Scenes that mention the open character / place.
    appears: Vec<(String, PathBuf)>,
    /// Where those scenes were drawn, for clicks.
    links: Vec<(Rect, PathBuf)>,
    /// Earlier versions of the book's files.
    history: History,
    /// The open file changed since its last version.
    history_dirty: bool,
    /// The device name the history and daily logs use right now.
    device: String,
    backup_job: Option<BackupJob>,
    /// The last backup failed with this message.
    backup_error: Option<String>,
    /// Copies every saved file to the backup folder at once (see backup::Live).
    live_backup: Option<backup::Live>,
    /// The tree's plot colours must be read again.
    colours_dirty: bool,
    /// The plot page was open (its memory is given back when it closes).
    plot_was_open: bool,
    /// The plot page's folded chapters, kept while the app runs.
    plot_folds: std::collections::HashSet<String>,
    /// To wake the window when something finished in the background.
    egui_ctx: egui::Context,
    /// The backup icon next to the word counter.
    backup_rect: Rect,
    #[cfg(debug_assertions)]
    script: Option<crate::script::Script>,
    /// Script mode: where a <DragHold> keeps the mouse button down.
    #[cfg(debug_assertions)]
    script_hold: Option<Pos2>,
    #[cfg(debug_assertions)]
    shot_done: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

fn mtime(p: &Path) -> Option<SystemTime> {
    fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// egui key → our key. Letters and other printable keys arrive as text
/// instead, except together with Ctrl.
fn translate(key: egui::Key, ctrl: bool, shift: bool) -> Option<KeyPress> {
    use egui::Key as K;
    let k = match key {
        K::Escape => Key::Esc,
        K::Enter => Key::Enter,
        K::Backspace => Key::Backspace,
        K::Delete => Key::Delete,
        K::Tab => Key::Tab,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::Home => Key::Home,
        K::End => Key::End,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::OpenBracket if ctrl => Key::Char('['),
        other if ctrl => {
            let name = other.name();
            let mut chars = name.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphabetic() => Key::Char(c.to_ascii_lowercase()),
                _ => return None,
            }
        }
        _ => return None,
    };
    // Shift counts only for moving keys (Shift+arrows select); with
    // letters it is already in the letter
    let moving = matches!(k, Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown);
    Some(KeyPress::new(k, ctrl, shift && (moving || ctrl)))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, book_arg: Option<PathBuf>) -> Self {
        let mut config = Config::load();
        settings::apply_fonts(&cc.egui_ctx, &config);
        settings::apply_theme(&cc.egui_ctx, &config);
        // the interface size is ours (saved per computer, Ctrl+= / Ctrl+-),
        // not egui's own zoom keys (which would also act in a test window)
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_zoom_factor(config.ui_scale as f32 / 100.0);

        let wanted = book_arg.or_else(|| config.book.clone()).unwrap_or_else(stats::default_book_dir);
        let book = Book::open(&wanted)
            .or_else(|_| Book::open(&stats::default_book_dir()))
            .unwrap_or(Book { root: wanted.clone() });
        if config.book.as_deref() != Some(book.root.as_path()) {
            config.file = None;
        }
        config.book = Some(book.root.clone());

        let daily = Daily::pending();
        let tree = Tree::new(&book);
        let mut history = History::new(&book.root, &config.device);
        let _ = history.prune(history::now());
        let device = config.device.clone();
        let mut app = App {
            config,
            book,
            buf: Buffer::new(),
            vim: Vim::new(),
            file: None,
            kind: FileKind::Note,
            saved_version: 0,
            seen_version: 0,
            last_change: Instant::now(),
            file_mtime: None,
            positions: HashMap::new(),
            tree,
            scene_words: HashMap::new(),
            counted_version: 0,
            daily,
            goal_input: None,
            book_input: None,
            message: None,
            compile_rx: None,
            viewer: None,
            leader_since: None,
            pictures: Pictures::default(),
            placed: Vec::new(),
            header: None,
            focus: Default::default(),
            clipboard: Default::default(),
            last_yank: String::new(),
            last_find: String::new(),
            find_undo: None,
            counter_rect: Rect::NOTHING,
            tree_rect: Rect::NOTHING,
            notes: Default::default(),
            notes_rect: Rect::NOTHING,
            icon_pick: None,
            notes_pos: None,
            notes_drag: None,
            goal_done: None,
            goal_lit: None,
            keys: Keymap::load(),
            leader: None,
            folder_rx: None,
            popup: None,
            theme_preview: false,
            transfer_rx: None,
            updater: Updater::new(),
            update_rect: Rect::NOTHING,
            settings_rect: Rect::NOTHING,
            drag_from: None,
            hold_y: None,
            settle: None,
            drag_tick: None,
            drag_rows: 0.0,
            scroll_acc: 0.0,
            title: String::new(),
            author: String::new(),
            page: Page::Text,
            appears: Vec::new(),
            links: Vec::new(),
            history,
            history_dirty: false,
            device,
            backup_job: None,
            backup_error: None,
            live_backup: None,
            colours_dirty: false,
            plot_was_open: false,
            plot_folds: Default::default(),
            egui_ctx: cc.egui_ctx.clone(),
            backup_rect: Rect::NOTHING,
            #[cfg(debug_assertions)]
            script: crate::script::Script::from_env(),
            #[cfg(debug_assertions)]
            script_hold: None,
            #[cfg(debug_assertions)]
            shot_done: Default::default(),
        };
        app.set_typing();
        app.book_opened();
        app.recount_all();
        app.daily = Daily::load(&app.book.root, &app.config.device, app.total_words());
        app.read_book_info();
        app.warn_if_newer_book();

        let last = app.config.file.clone().filter(|f| f.is_file() && f.starts_with(&app.book.root));
        match last {
            Some(f) => {
                let pos = Pos::new(app.config.line, app.config.col);
                app.positions.insert(f.clone(), pos);
                app.open_file(&f, &cc.egui_ctx);
            }
            None => {
                app.tree.open = true;
                app.tree.focused = true;
            }
        }
        app
    }

    // ------------------------------------------------------------------
    // Files
    // ------------------------------------------------------------------

    fn open_file(&mut self, path: &Path, ctx: &egui::Context) {
        if self.file.as_deref() == Some(path) {
            return;
        }
        let bytes = match fs::read(path) {
            Ok(b) => b,
            Err(e) => return self.say(format!("cannot open: {e}")),
        };
        self.save();
        self.keep_version();
        self.words_today(); // the last words of the old scene count too
        if let Some(old) = &self.file {
            self.positions.insert(old.clone(), self.buf.cursor);
        }
        self.buf = Buffer::from_text(&String::from_utf8_lossy(&bytes));
        self.vim.reset();
        self.kind = self.book.kind_of(path);
        let pos = self.positions.get(path).copied().unwrap_or_else(|| {
            if self.kind == FileKind::Scene {
                let last = self.buf.line_count() - 1;
                Pos::new(last, self.buf.line_len(last))
            } else {
                let line = (0..self.buf.line_count())
                    .find(|&i| parse_image(self.buf.line(i)).is_none() && !self.buf.line(i).is_empty())
                    .unwrap_or(0);
                Pos::new(line, self.buf.line_len(line))
            }
        });
        self.buf.cursor = self.buf.clamp(pos, false);
        self.saved_version = self.buf.version;
        self.seen_version = self.buf.version;
        self.file_mtime = mtime(path);
        self.file = Some(path.to_path_buf());
        self.config.file = self.file.clone();
        self.header = project::scene_header(&self.book.root, path);
        // the text as it is now is the first version (for files written
        // before there was a history, or changed by another program)
        self.history_dirty = true;
        self.keep_version();
        self.appears = if matches!(self.kind, FileKind::Character | FileKind::Location | FileKind::Region) {
            self.find_mentions(path)
        } else {
            Vec::new()
        };
        if let Err(e) = self.notes.show_scene(Some(path)) {
            self.say(format!("ERROR while saving the notes: {e}"));
        }
        let name = project::display_name(path, false);
        ctx.send_viewport_cmd(ViewportCommand::Title(format!("{name} — {}", crate::NAME)));
    }

    /// Keeps the open file's text as a new version, if it changed since
    /// the last one.
    fn keep_version(&mut self) {
        let Some(f) = &self.file else { return };
        if !self.history_dirty && self.buf.version == self.seen_version {
            return;
        }
        let Some(rel) = history::rel_path(&self.book.root, f) else { return };
        match self.history.record(&rel, &self.buf.to_text(), history::now()) {
            Ok(_) => self.history_dirty = false,
            Err(e) => self.say(format!("ERROR while keeping a version: {e}")),
        }
    }

    fn warn_if_newer_book(&mut self) {
        if self.book.needs_newer_app() {
            self.say(format!("this book was made by a newer {}: please update before writing (ERROR)", crate::NAME));
        }
    }

    fn read_book_info(&mut self) {
        let info = self.book.info();
        self.title = info.title;
        self.author = info.author;
    }

    /// Scenes that mention a character or place: its name (without the
    /// last letter of longer names, so "Nikitom" and "Golgoroda" count).
    fn find_mentions(&self, path: &Path) -> Vec<(String, PathBuf)> {
        let open = self.file.as_deref().map(|f| (f, self.buf.to_text()));
        project::scenes_mentioning(&self.book, path, open.as_ref().map(|(f, t)| (*f, t.as_str())))
    }

    /// Reloads the open file from disk after the plot page changed it.
    fn reload_open_file(&mut self) {
        let Some(f) = self.file.clone() else { return };
        if let Ok(text) = fs::read_to_string(&f) {
            self.keep_version();
            let cur = self.buf.cursor;
            self.buf = Buffer::from_text(&text);
            self.buf.cursor = self.buf.clamp(cur, false);
            self.vim.reset();
            self.saved_version = self.buf.version;
            self.seen_version = self.buf.version;
            self.file_mtime = mtime(&f);
            self.history_dirty = true;
        }
    }

    fn open_page(&mut self, plot: bool) {
        self.save();
        self.page = if plot { Page::Plot(Box::new(Board::load_with(&self.book, self.file.as_deref(), &self.scene_words))) } else { Page::Map(MapView::load(&self.book)) };
        self.plot_was_open |= plot;
        if let Page::Plot(b) = &mut self.page {
            b.set_collapsed(self.plot_folds.clone());
        }
        self.tree.focused = false;
    }

    fn board_events(&mut self, events: Vec<BoardEvent>, ctx: &egui::Context) {
        for ev in events {
            match ev {
                BoardEvent::Open(p) => {
                    self.page = Page::Text;
                    self.open_file(&p, ctx);
                }
                BoardEvent::Close => self.page = Page::Text,
                BoardEvent::Changed(p) => {
                    if self.file.as_deref() == Some(p.as_path()) {
                        self.reload_open_file();
                    }
                    self.back_up_saved(&p);
                    self.colours_dirty = true;
                }
                BoardEvent::Reordered => {
                    self.tree.refresh(&self.book);
                    self.colours_dirty = true;
                }
                BoardEvent::Message(m) => self.say(m),
            }
        }
    }

    fn map_events(&mut self, events: Vec<MapEvent>, ctx: &egui::Context) {
        for ev in events {
            match ev {
                MapEvent::Open(p) => {
                    self.page = Page::Text;
                    self.open_file(&p, ctx);
                }
                MapEvent::OpenPicture(p) => {
                    if let Err(e) = compile::open_with_system(&p) {
                        self.say(e);
                    }
                }
                MapEvent::Close => self.page = Page::Text,
                MapEvent::Changed => self.tree.refresh(&self.book),
                MapEvent::Message(m) => self.say(m),
            }
        }
    }

    fn close_file(&mut self) {
        self.file = None;
        self.header = None;
        self.buf = Buffer::new();
        self.vim.reset();
        self.config.file = None;
    }

    /// Writes the open file if it changed.
    fn save(&mut self) {
        if let Err(e) = self.notes.flush() {
            self.say(format!("ERROR while saving the notes: {e}"));
        }
        let Some(f) = &self.file else { return };
        if self.buf.version == self.saved_version {
            return;
        }
        match stats::write_atomic(f, self.buf.to_text().as_bytes()) {
            Ok(()) => {
                self.saved_version = self.buf.version;
                self.file_mtime = mtime(f);
                let f = f.clone();
                if f.ends_with(project::BOOK_FILE) {
                    self.read_book_info();
                }
                self.back_up_saved(&f);
            }
            Err(e) => {
                let msg = format!("ERROR while saving: {e}");
                self.say(msg);
            }
        }
    }

    /// After coming back to the window: reload the file if another program
    /// changed it and there are no unsaved changes here.
    fn check_external_change(&mut self) {
        let Some(f) = self.file.clone() else { return };
        let now = mtime(&f);
        if now.is_none() || now == self.file_mtime {
            return;
        }
        if self.buf.version != self.saved_version {
            self.say("warning: this file was also changed by another program".into());
            return;
        }
        if let Ok(text) = fs::read_to_string(&f) {
            self.keep_version();
            let cur = self.buf.cursor;
            self.buf = Buffer::from_text(&text);
            self.buf.cursor = self.buf.clamp(cur, false);
            self.vim.reset();
            self.saved_version = self.buf.version;
            self.seen_version = self.buf.version;
            self.file_mtime = now;
            self.history_dirty = true;
            self.recount_all();
        }
    }

    fn open_book(&mut self, path: &str, ctx: &egui::Context) {
        let path = stats::expand_home(path);
        if path.as_os_str().is_empty() {
            return;
        }
        match Book::open(&path) {
            Ok(book) => {
                self.save();
                self.keep_version();
                self.close_file();
                self.page = Page::Text;
                self.book = book;
                self.plot_folds.clear();
                self.history = History::new(&self.book.root, &self.config.device);
                let _ = self.history.prune(history::now());
                self.backup_error = None;
                self.config.book = Some(self.book.root.clone());
                self.tree = Tree::new(&self.book);
                self.tree.open = true;
                self.tree.focused = true;
                self.pictures.clear();
                self.positions.clear();
                self.book_opened();
                self.recount_all();
                self.daily = Daily::load(&self.book.root, &self.config.device, self.total_words());
                self.config.save();
                ctx.send_viewport_cmd(ViewportCommand::Title(crate::NAME.into()));
                self.read_book_info();
                self.say(format!("book: {}", self.title));
                self.warn_if_newer_book();
            }
            Err(e) => self.say(format!("cannot open the book: {e}")),
        }
    }

    // ------------------------------------------------------------------
    // Words
    // ------------------------------------------------------------------

    fn recount_all(&mut self) {
        self.scene_words.clear();
        for p in self.book.scene_files() {
            let n = if self.file.as_deref() == Some(p.as_path()) {
                count_words(&self.buf.to_text())
            } else {
                fs::read_to_string(&p).map(|t| count_words(&t)).unwrap_or(0)
            };
            self.scene_words.insert(p, n);
        }
        self.counted_version = self.buf.version;
    }

    fn total_words(&self) -> usize {
        self.scene_words.values().sum()
    }

    fn words_today(&mut self) -> usize {
        if self.kind == FileKind::Scene
            && self.counted_version != self.buf.version
            && let Some(f) = &self.file
        {
            let n: usize = self.buf.lines().map(count_words).sum();
            self.scene_words.insert(f.clone(), n);
            self.counted_version = self.buf.version;
        }
        let total = self.total_words();
        self.daily.words_today(total)
    }

    // ------------------------------------------------------------------
    // Messages, compiling, PDF
    // ------------------------------------------------------------------

    fn say(&mut self, text: String) {
        let secs = if text.contains("error") || text.contains("ERROR") || text.contains("LaTeX") { 10 } else { 4 };
        self.message = Some((text, Instant::now() + Duration::from_secs(secs)));
    }

    fn start_compile(&mut self, ctx: &egui::Context) {
        if self.compile_rx.is_some() {
            return self.say("already building the PDF…".into());
        }
        self.save();
        let root = self.book.root.clone();
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let send = |m: CompileMsg| {
                let _ = tx.send(m);
                ctx2.request_repaint();
            };
            let result = compile::build_pdf(&Book { root }, &|s| send(CompileMsg::Status(s)));
            send(CompileMsg::Done(result));
        });
        self.compile_rx = Some(rx);
        self.message = Some(("building PDF…".into(), Instant::now() + Duration::from_secs(3600)));
    }

    fn poll_compile(&mut self) {
        let Some(rx) = &self.compile_rx else { return };
        match rx.try_recv() {
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.compile_rx = None;
                self.say("PDF build stopped".into());
            }
            Ok(CompileMsg::Status(s)) => {
                self.message = Some((s, Instant::now() + Duration::from_secs(3600)));
            }
            Ok(CompileMsg::Done(result)) => {
                self.compile_rx = None;
                match result {
                    Ok(pdf) => {
                        self.say("PDF ready".into());
                        self.show_pdf(&pdf, false);
                    }
                    Err(e) => self.say(e),
                }
            }
        }
    }

    fn viewer_running(&mut self) -> bool {
        match self.viewer.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(None)),
            None => false,
        }
    }

    /// Opens the PDF unless our viewer already shows it (it reloads by itself).
    fn show_pdf(&mut self, pdf: &Path, from_view_key: bool) {
        #[cfg(debug_assertions)]
        if self.script.is_some() {
            return; // automatic tests: never open a viewer
        }
        if self.viewer_running() {
            if from_view_key {
                self.say("the PDF is already open".into());
            }
            return;
        }
        match compile::open_pdf(pdf) {
            Ok(child) => self.viewer = child,
            Err(e) => self.say(e),
        }
    }

    // ------------------------------------------------------------------
    // Pictures dropped on the window
    // ------------------------------------------------------------------

    fn drop_picture(&mut self, source: &Path) {
        if self.file.is_none() {
            return self.say("open a file first, then drop the picture".into());
        }
        if !project::is_image_file(source) {
            return self.say("that is not a picture (png, jpg, webp)".into());
        }
        let rel = match project::import_image(&self.book, source) {
            Ok(r) => r,
            Err(e) => return self.say(format!("cannot copy the picture: {e}")),
        };
        let cur = self.buf.cursor.line;
        let target = if parse_image(self.buf.line(cur)).is_some() {
            Some(cur)
        } else {
            (0..self.buf.line_count()).find(|&i| matches!(parse_image(self.buf.line(i)), Some((_, ""))))
        };
        self.buf.checkpoint();
        match target {
            Some(i) => {
                let alt = parse_image(self.buf.line(i)).map(|(a, _)| a.to_string()).unwrap_or_default();
                self.buf.set_line(i, format!("![{alt}]({rel})"));
                if i == cur && cur + 1 < self.buf.line_count() {
                    self.buf.cursor = Pos::new(cur + 1, 0);
                }
            }
            None => {
                self.buf.insert_lines(cur + 1, &format!("![]({rel})"));
                if cur + 2 >= self.buf.line_count() {
                    self.buf.insert_lines(cur + 2, "");
                }
                self.buf.cursor = Pos::new(cur + 2, 0);
            }
        }
        self.buf.cursor = self.buf.clamp(self.buf.cursor, self.vim.mode == Mode::Insert);
    }

    // ------------------------------------------------------------------
    // Keys and actions
    // ------------------------------------------------------------------

    /// Ctrl shortcuts that work everywhere (also for people without Vim habits).
    fn ctrl_shortcut(&mut self, key: egui::Key, shift: bool, ctx: &egui::Context) -> bool {
        // pressing a new shortcut in Settings › Keys
        if let Page::Settings(page) = &mut self.page
            && page.capturing()
        {
            let events = page.capture_ctrl(key, shift, &mut self.keys);
            self.settings_events(events, ctx);
            return true;
        }
        if key == egui::Key::A && self.editor_has_keys() && self.file.is_some() {
            self.vim.select_all(&mut self.buf);
            return true;
        }
        let cmd = self.keys.ctrl(key, shift);
        if self.popup.is_some() {
            // the palette's own key closes it; other Ctrl keys move in it
            if cmd == Some(Cmd::Palette) {
                self.popup = None;
                return true;
            }
            return false;
        }
        match cmd {
            Some(cmd) => {
                self.leader = None;
                self.run_cmd(cmd, ctx);
                true
            }
            None => false,
        }
    }

    fn on_key(&mut self, k: KeyPress, ctx: &egui::Context, layout: &mut TextLayout) {
        // Esc brings the surroundings back (in Vim only a second Esc, the
        // first one just leaves Insert mode)
        if k.key == Key::Esc && (self.vim.standard || self.vim.mode == Mode::Normal) {
            self.focus.wake();
        }
        // Esc while dragging in the tree: nothing moves
        if k.key == Key::Esc && self.tree.cancel_drag() {
            return;
        }
        if let Some(popup) = self.popup.as_mut() {
            let result = popup.handle_key(k);
            return self.popup_result(result, ctx);
        }
        if let Some(p) = self.icon_pick.as_mut() {
            let result = p.handle_key(k);
            return self.pick_result(result);
        }
        if let Some(input) = self.goal_input.as_mut() {
            match input.handle(k) {
                InputResult::Pending => {}
                InputResult::Cancel => self.goal_input = None,
                InputResult::Done(s) => {
                    self.goal_input = None;
                    match s.trim().parse::<u32>() {
                        Ok(g) => self.run_action(Action::SetGoal(g), ctx),
                        Err(_) if s.trim().is_empty() => self.run_action(Action::SetGoal(0), ctx),
                        Err(_) => self.say("the goal must be a number".into()),
                    }
                }
            }
            return;
        }
        if let Some(input) = self.book_input.as_mut() {
            match input.handle(k) {
                InputResult::Pending => {}
                InputResult::Cancel => self.book_input = None,
                InputResult::Done(s) => {
                    self.book_input = None;
                    self.open_book(&s, ctx);
                }
            }
            return;
        }
        // Space shortcuts: caught here, the same everywhere
        if self.leader.is_some() {
            return self.leader_key(k, ctx);
        }
        if k == KeyPress::ch(' ') && self.space_starts_shortcut() {
            self.leader = Some(String::new());
            self.leader_since = Some(Instant::now());
            return;
        }
        if self.notes_shown() && self.notes.focused && !(self.tree.open && self.tree.focused) {
            let events = self.notes.handle_key(k);
            return self.notes_events(events);
        }
        if self.tree.open && self.tree.focused {
            if !self.tree.prompting() && k == KeyPress::ch('S') {
                return self.run_action(Action::Settings, ctx);
            }
            if !self.tree.prompting() && k == KeyPress::ch('U') {
                return self.updater.press(ctx);
            }
            self.save();
            let events = self.tree.handle_key(&self.book, k);
            self.tree_events(events, ctx);
            return;
        }
        match &mut self.page {
            Page::Plot(board) => {
                let events = board.handle_key(&self.book, k);
                return self.board_events(events, ctx);
            }
            Page::Map(map) => {
                let events = map.handle_key(&self.book, k);
                return self.map_events(events, ctx);
            }
            Page::History(view) => {
                let events = view.handle_key(k);
                return self.history_events(events);
            }
            Page::Settings(page) => {
                let events = page.handle_key(k, &mut self.config, &mut self.keys);
                return self.settings_events(events, ctx);
            }
            Page::Find(page) => {
                let events = page.handle_key(k);
                return self.find_events(events, ctx);
            }
            Page::Text => {}
        }
        // `p` puts what another program copied, if that is newer than our own yank
        if matches!(k.key, Key::Char('p' | 'P')) && !k.ctrl && self.vim.can_put()
            && let Some(text) = self.clipboard.read()
            && text != self.last_yank
        {
            self.vim.use_clipboard(crate::clip::clean(&text));
            self.last_yank = text;
        }
        let mut actions = Vec::new();
        self.vim.handle_key(&mut self.buf, layout, k, &mut actions);
        if self.file.is_none() && (self.buf.version != 0 || !self.vim.standard && self.vim.mode == Mode::Insert) {
            self.buf = Buffer::new();
            self.vim.reset();
            self.say("open or create a scene first: Space e".into());
        }
        for a in actions {
            self.run_action(a, ctx);
        }
    }

    /// Runs a command from the registry (a shortcut, the palette or the menu).
    fn run_cmd(&mut self, cmd: Cmd, ctx: &egui::Context) {
        self.popup = None;
        // any command but the writing ones shows the surroundings again
        if !matches!(cmd, Cmd::Bold | Cmd::Italic | Cmd::Save) {
            self.focus.wake();
        }
        // History from the tree's menu: of the scene right-clicked, not of
        // the one that happens to be open
        if cmd == Cmd::History
            && self.tree.open
            && self.tree.focused
            && let Some(p) = self.tree.selected_path().filter(|p| p.is_file())
        {
            self.open_file(&p, ctx);
        }
        if let Some(action) = cmd.action() {
            return self.run_action(action, ctx);
        }
        match cmd {
            Cmd::Palette => {
                self.save();
                self.popup = Some(Popup::palette());
            }
            Cmd::KeysSettings => self.show_settings(Section::Keys),
            Cmd::BackupSettings => self.show_settings(Section::Backup),
            Cmd::CheckUpdates => self.updater.press(ctx),
            Cmd::NewScene | Cmd::NewChapter | Cmd::RenameItem | Cmd::MoveUp | Cmd::MoveDown | Cmd::DeleteItem => {
                let tc = match cmd {
                    Cmd::NewScene => TreeCmd::NewScene,
                    Cmd::NewChapter => TreeCmd::NewChapter,
                    Cmd::RenameItem => TreeCmd::Rename,
                    Cmd::MoveUp => TreeCmd::MoveUp,
                    Cmd::MoveDown => TreeCmd::MoveDown,
                    _ => TreeCmd::Delete,
                };
                self.save();
                // from the palette, outside the tree: the open scene
                if !self.tree.focused
                    && let Some(f) = self.file.clone()
                {
                    self.tree.reveal(&self.book, &f);
                }
                self.tree.open = true;
                self.tree.focused = true;
                let events = self.tree.command(&self.book, tc);
                self.tree_events(events, ctx);
            }
            Cmd::FolderIcon => match self.tree.selected_path().filter(|p| p.is_dir()) {
                Some(p) => self.icon_pick = Some(crate::icon_picker::IconPicker::new(&p, false)),
                None => self.say("choose a folder in the tree first (right-click it)".into()),
            },
            Cmd::RevealItem => {
                let path = if self.tree.focused { self.tree.selected_path() } else { self.file.clone() };
                if let Some(p) = path {
                    // a file: its folder; a folder: itself
                    let dir = if p.is_dir() { p } else { p.parent().map(Path::to_path_buf).unwrap_or(p) };
                    #[cfg(debug_assertions)]
                    if self.script.is_some() {
                        return self.say(format!("(test: would show {})", dir.display()));
                    }
                    if let Err(e) = compile::open_with_system(&dir) {
                        self.say(e);
                    }
                }
            }
            Cmd::Find | Cmd::Replace => {
                // the selected words, else what was looked for last
                let picked = self.vim.selected_text(&self.buf).filter(|s| !s.contains('\n') && !s.trim().is_empty());
                let initial = picked.unwrap_or_else(|| self.last_find.clone());
                let open = self.file.clone().map(|f| (f, self.buf.to_text()));
                let mut page = FindPage::new(&self.book, open.as_ref().map(|(f, t)| (f.as_path(), t.clone())), cmd == Cmd::Replace, &initial);
                page.can_undo = self.find_undo.is_some();
                self.tree.focused = false;
                self.page = Page::Find(Box::new(page));
            }
            Cmd::Notes => {
                if self.file.is_none() {
                    return self.say("open a scene first: the notes belong to it".into());
                }
                if !matches!(self.page, Page::Text) {
                    self.page = Page::Text;
                    self.notes.open = false;
                }
                self.notes.toggle();
                if self.notes.focused {
                    self.tree.focused = false;
                    self.focus.wake();

                } else {
                    self.save();
                }
            }
            Cmd::UiBigger | Cmd::UiSmaller | Cmd::UiNormal => {
                let step = match cmd {
                    Cmd::UiBigger => 1,
                    Cmd::UiSmaller => -1,
                    _ => 0,
                };
                self.config.ui_scale = settings::scale_step(self.config.ui_scale, step);
                self.config.save();
                self.say(format!("interface: {}%", self.config.ui_scale));
            }
            Cmd::FullScreen => {
                let full = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            }
            Cmd::Bold | Cmd::Italic => {
                if !(self.editor_has_keys() && self.file.is_some()) {
                    return self.say("bold and italic are for the text: open a scene first".into());
                }
                let mut actions = Vec::new();
                self.vim.emphasis(&mut self.buf, cmd == Cmd::Bold, &mut actions);
                for a in actions {
                    self.run_action(a, ctx);
                }
            }
            Cmd::ExportProject => self.start_transfer(true, ctx),
            Cmd::ImportProject => self.start_transfer(false, ctx),
            Cmd::ShowFolder => {
                if let Err(e) = compile::open_with_system(&self.book.root) {
                    self.say(format!("cannot open the folder: {e}"));
                }
            }
            _ => {}
        }
    }

    fn pick_result(&mut self, result: crate::icon_picker::PickResult) {
        use crate::icon_picker::PickResult;
        let Some(folder) = self.icon_pick.as_ref().map(|p| p.folder.clone()) else { return };
        match result {
            PickResult::Pending => {}
            PickResult::Cancel => self.icon_pick = None,
            PickResult::Chosen(name) => {
                self.icon_pick = None;
                match crate::icon_picker::write(&folder, name) {
                    Ok(()) => {
                        self.tree.refresh(&self.book);
                        self.say(match name {
                            Some(n) => format!("icon: {}", n.replace('-', " ")),
                            None => "the usual icon again".into(),
                        });
                    }
                    Err(e) => self.say(format!("cannot save the icon: {e}")),
                }
            }
        }
    }

    fn popup_result(&mut self, result: PopupResult, ctx: &egui::Context) {
        match result {
            PopupResult::Pending => {}
            PopupResult::Close => self.popup = None,
            PopupResult::Run(cmd) => self.run_cmd(cmd, ctx),
        }
    }

    /// Export (`true`) or import of a whole book as a .zip: the system's
    /// file window, then the packing, all in the background.
    fn start_transfer(&mut self, export: bool, ctx: &egui::Context) {
        if self.transfer_rx.is_some() {
            return self.say("wait a moment: the last export or import is still running".into());
        }
        #[cfg(debug_assertions)]
        if self.script.is_some() {
            return self.say("(test: no file window)".into());
        }
        self.save();
        let root = self.book.root.clone();
        let parent = root.parent().map(Path::to_path_buf).unwrap_or_else(|| root.clone());
        let title = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Book".into());
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let dialog = rfd::FileDialog::new().add_filter("Zip", &["zip"]).set_directory(&parent);
            let done = if export {
                let date = chrono::Local::now().format("%Y-%m-%d");
                match dialog.set_title("Export the book").set_file_name(format!("{title} {date}.zip")).save_file() {
                    None => Transfer::Cancelled,
                    Some(mut target) => {
                        if target.extension().is_none_or(|e| !e.eq_ignore_ascii_case("zip")) {
                            target.set_extension("zip");
                        }
                        match archive::export(&root, &target) {
                            Ok(n) => Transfer::Exported(target, n),
                            Err(e) => Transfer::Failed(e),
                        }
                    }
                }
            } else {
                match dialog.set_title("Import a book (.zip)").pick_file() {
                    None => Transfer::Cancelled,
                    Some(zip) => match archive::import(&zip, &parent) {
                        Ok(book) => Transfer::Imported(book),
                        Err(e) => Transfer::Failed(e),
                    },
                }
            };
            let _ = tx.send(done);
            ctx2.request_repaint();
        });
        self.transfer_rx = Some(rx);
        let what = if export { "choose where to save the zip in the window that opened…" } else { "choose the book's .zip in the window that opened…" };
        self.message = Some((what.into(), Instant::now() + Duration::from_secs(3600)));
    }

    /// Open another book: the system's folder window, in the background.
    /// If that window cannot open (or in a test), the folder is typed.
    fn start_open_book(&mut self, ctx: &egui::Context) {
        #[cfg(debug_assertions)]
        let typed = self.script.is_some();
        #[cfg(not(debug_assertions))]
        let typed = false;
        if typed || self.transfer_rx.is_some() {
            let root = self.book.root.to_string_lossy().to_string();
            self.book_input = Some(LineInput::new("book folder:", &root));
            return;
        }
        self.save();
        let parent = self.book.root.parent().map(Path::to_path_buf).unwrap_or_else(|| self.book.root.clone());
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let asked = Instant::now();
            let answer = rfd::FileDialog::new().set_title("Open a book (its folder)").set_directory(&parent).pick_folder();
            let done = match answer {
                Some(folder) => match project::book_for_folder(&folder) {
                    Ok(book) => Transfer::Opened(book),
                    Err(e) => Transfer::Failed(e),
                },
                // no answer at once: the window could not open
                None if asked.elapsed() < Duration::from_millis(400) => Transfer::NoWindow,
                None => Transfer::Cancelled,
            };
            let _ = tx.send(done);
            ctx2.request_repaint();
        });
        self.transfer_rx = Some(rx);
        self.message = Some(("choose the book's folder in the window that opened…".into(), Instant::now() + Duration::from_secs(3600)));
    }

    fn poll_transfer(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.transfer_rx else { return };
        let done = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Transfer::Failed("the export stopped".into()),
            Ok(d) => d,
        };
        self.transfer_rx = None;
        self.message = None;
        match done {
            Transfer::Cancelled => {}
            Transfer::Failed(e) => self.say(e),
            Transfer::Exported(path, n) => {
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                self.say(format!("exported {n} files to {name}"));
            }
            Transfer::Imported(book) => {
                self.open_book(&book.to_string_lossy(), ctx);
                self.say(format!("imported: {}", book.display()));
            }
            Transfer::Opened(book) => self.open_book(&book.to_string_lossy(), ctx),
            Transfer::NoWindow => {
                let root = self.book.root.to_string_lossy().to_string();
                self.book_input = Some(LineInput::new("book folder:", &root));
                self.say("the folder window could not open: type the book's folder".into());
            }
        }
    }

    /// Opens Settings at one of its parts (it stays open if it already is).
    fn show_settings(&mut self, section: Section) {
        match &mut self.page {
            Page::Settings(p) => p.show(section),
            _ => {
                self.save();
                self.page = Page::Settings(Box::new(SettingsPage::new(section)));
                self.tree.focused = false;
            }
        }
    }

    /// True when Space now starts a shortcut: nothing is being typed and
    /// nothing is half done (in the text: Vim Normal mode).
    fn space_starts_shortcut(&self) -> bool {
        if self.goal_input.is_some() || self.book_input.is_some() || self.icon_pick.is_some() {
            return false;
        }
        if self.tree.open && self.tree.focused {
            return self.tree.is_idle();
        }
        if self.notes_shown() && self.notes.focused {
            return self.notes.is_idle();
        }
        match &self.page {
            Page::Plot(b) => b.is_idle(),
            Page::Map(m) => m.is_idle(),
            Page::History(h) => h.is_idle(),
            Page::Settings(p) => p.is_idle(),
            Page::Find(p) => p.is_idle(),
            Page::Text => self.file.is_none() || self.vim.is_idle(),
        }
    }

    /// A key after Space.
    fn leader_key(&mut self, k: KeyPress, ctx: &egui::Context) {
        let Some(mut typed) = self.leader.take() else { return };
        let c = match k.key {
            // Space Space is a shortcut too (the palette)
            Key::Char(c) if !k.ctrl && (c != ' ' || typed.is_empty()) => c,
            Key::Backspace if !typed.is_empty() => {
                typed.pop();
                self.leader = Some(typed);
                return;
            }
            _ => {
                // Esc or anything else: no shortcut. If the letters so far
                // were a whole one (Space l, then Enter), it runs.
                if let LeaderMatch::Exact { cmd, .. } = self.keys.leader(&typed)
                    && k.key == Key::Enter
                {
                    self.run_cmd(cmd, ctx);
                }
                return;
            }
        };
        typed.push(c);
        match self.keys.leader(&typed) {
            LeaderMatch::None => self.say(format!("no shortcut {}", crate::keys::Binding::Leader(typed).label())),
            LeaderMatch::Exact { cmd, longer: false } => self.run_cmd(cmd, ctx),
            LeaderMatch::Exact { longer: true, .. } | LeaderMatch::Prefix => {
                self.leader = Some(typed);
                self.leader_since = Some(Instant::now());
            }
        }
    }

    /// Opens the Settings page, or closes it when it is open.
    fn toggle_settings(&mut self, section: Section) {
        if let Page::Settings(_) = self.page {
            self.page = Page::Text;
            return;
        }
        self.save();
        self.page = Page::Settings(Box::new(SettingsPage::new(section)));
        self.tree.focused = false;
    }

    fn settings_events(&mut self, events: Vec<SettingsEvent>, ctx: &egui::Context) {
        for ev in events {
            match ev {
                SettingsEvent::Close => self.page = Page::Text,
                SettingsEvent::Message(m) => self.say(m),
                SettingsEvent::KeysChanged => {}
                SettingsEvent::Run(cmd) => self.run_cmd(cmd, ctx),
                SettingsEvent::ShowTheme(t) => {
                    settings::show_theme(ctx, t);
                    self.theme_preview = true;
                }
                SettingsEvent::RestoreTheme => {
                    settings::apply_theme(ctx, &self.config);
                    self.theme_preview = false;
                }
                SettingsEvent::BackupNow => self.start_backup(ctx),
                SettingsEvent::ChooseBackupFolder => self.choose_backup_folder(ctx),
                SettingsEvent::Saved(redo) => {
                    if redo.fonts {
                        settings::apply_fonts(ctx, &self.config);
                    }
                    if redo.theme || self.theme_preview {
                        settings::apply_theme(ctx, &self.config);
                        self.theme_preview = false;
                    }
                    if self.config.device != self.device {
                        self.device_renamed();
                    }
                    if redo.typing {
                        self.set_typing();
                        let how = if self.config.standard {
                            "Standard typing: type at once, Ctrl+Z undo, Ctrl+F find; shortcuts with Ctrl"
                        } else {
                            "Vim keys: i to type, Esc to stop; shortcuts with Space"
                        };
                        self.say(how.into());
                    }
                }
            }
        }
    }

    /// Opens the system's window for choosing a folder (in the background,
    /// so the app keeps drawing). The answer comes in `poll_folder`.
    fn choose_backup_folder(&mut self, ctx: &egui::Context) {
        if self.folder_rx.is_some() {
            return;
        }
        #[cfg(debug_assertions)]
        if self.script.is_some() {
            return self.say("(test: no folder window)".into());
        }
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        let start = self.config.backup.clone().or_else(|| self.book.root.parent().map(Path::to_path_buf));
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title("Choose the backup folder");
            if let Some(dir) = start {
                dialog = dialog.set_directory(dir);
            }
            let _ = tx.send(dialog.pick_folder());
            ctx2.request_repaint();
        });
        self.folder_rx = Some((rx, Instant::now()));
        self.message = Some(("choose the backup folder in the window that opened…".into(), Instant::now() + Duration::from_secs(3600)));
    }

    fn poll_folder(&mut self, ctx: &egui::Context) {
        let Some((rx, since)) = &self.folder_rx else { return };
        let answer = match rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => None,
            Ok(a) => a,
        };
        let quick = since.elapsed() < Duration::from_millis(400);
        self.folder_rx = None;
        self.message = None;
        match answer {
            Some(folder) => match settings::set_backup_folder(Some(folder), &mut self.config) {
                Ok(_) => {
                    self.backup_error = None;
                    self.start_backup(ctx); // the first copy, right away
                }
                Err(e) => self.say(e),
            },
            // no answer at once: the window could not open, so type it
            None if quick => {
                if !matches!(self.page, Page::Settings(_)) {
                    self.toggle_settings(Section::Backup);
                }
                if let Page::Settings(p) = &mut self.page {
                    p.type_backup_folder(&self.config);
                }
                self.say("the folder window could not open: type the folder and press Enter".into());
            }
            None => {} // cancelled
        }
    }

    /// Vim keys or Standard typing, as in the settings.
    fn set_typing(&mut self) {
        self.vim.set_standard(self.config.standard);
        keys::set_ctrl_first(self.config.standard);
        self.buf.cursor = self.buf.clamp(self.buf.cursor, self.vim.mode == Mode::Insert);
    }

    /// The device got a new name: this book's history and daily log follow it.
    fn device_renamed(&mut self) {
        self.keep_version();
        let (old, new) = (history::safe_name(&self.device), history::safe_name(&self.config.device));
        let meta = self.book.root.join(project::META);
        for (dir, ext) in [(meta.join(history::HISTORY), "log"), (meta.join("daily"), "txt")] {
            let (from, to) = (dir.join(format!("{old}.{ext}")), dir.join(format!("{new}.{ext}")));
            if from.exists() && !to.exists() {
                let _ = fs::rename(from, to);
            }
        }
        self.device = self.config.device.clone();
        self.history = History::new(&self.book.root, &self.device);
        self.daily = Daily::load(&self.book.root, &self.device, self.total_words());
    }

    // ------------------------------------------------------------------
    // History and backup
    // ------------------------------------------------------------------

    fn open_history(&mut self) {
        if let Page::History(_) = self.page {
            self.page = Page::Text;
            return;
        }
        let Some(f) = self.file.clone() else {
            return self.say("open a file first: its history is shown".into());
        };
        self.save();
        self.keep_version();
        self.page = Page::History(HistoryView::new(&self.history, &self.book.root, &f));
        self.tree.focused = false;
    }

    fn history_events(&mut self, events: Vec<HistoryEvent>) {
        for ev in events {
            match ev {
                HistoryEvent::Close => self.page = Page::Text,
                HistoryEvent::Message(m) => self.say(m),
                HistoryEvent::Restore(v) => self.restore(&v),
            }
        }
    }

    /// Puts an older version back. The text you had stays a version too,
    /// and `u` undoes the restore.
    fn restore(&mut self, v: &Version) {
        let same_file = matches!(&self.page, Page::History(h) if Some(&h.path) == self.file.as_ref());
        if !same_file {
            return;
        }
        let text = match self.history.read(v) {
            Ok(t) => t,
            Err(e) => return self.say(format!("cannot read that version: {e}")),
        };
        self.save();
        self.keep_version();
        self.buf.checkpoint();
        self.buf.set_text(&text);
        self.save();
        self.history_dirty = true;
        self.keep_version();
        self.page = Page::Text;
        self.recount_all();
        self.say(format!("restored the version from {} (u undoes it)", history::when(v.time, history::now())));
    }

    fn start_backup(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.config.backup.clone() else {
            // no folder yet: choose one (the first backup follows at once)
            return self.choose_backup_folder(ctx);
        };
        if self.backup_job.is_some() {
            return self.say("the backup is already running…".into());
        }
        self.save();
        self.keep_version();
        let root = self.book.root.clone();
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        let thread = std::thread::spawn(move || {
            let _ = tx.send(backup::run(&root, &folder));
            ctx2.request_repaint();
        });
        self.backup_job = Some(BackupJob { rx, thread });
    }

    /// A file was saved: copy it to the backup folder in the background.
    fn back_up_saved(&mut self, path: &Path) {
        let Some(folder) = self.config.backup.clone() else { return };
        #[cfg(debug_assertions)]
        if self.script.is_some() && std::env::var_os("VWRITER_TEST_BACKUP").is_none() {
            return; // automatic window tests: no backup unless asked
        }
        let stale = self.live_backup.as_ref().is_none_or(|l| l.book_root != self.book.root || l.folder != folder);
        if stale {
            let ctx = self.egui_ctx.clone();
            self.live_backup = Some(backup::Live::start(&self.book.root, &folder, move || ctx.request_repaint()));
        }
        if let Some(live) = &self.live_backup {
            live.saved(path);
        }
    }

    /// Results of the copies made after saving.
    fn poll_live_backup(&mut self) {
        let Some(live) = &self.live_backup else { return };
        let (copied, error) = live.results();
        match error {
            Some(e) => {
                // said once, writing goes on; the next save tries again
                if self.backup_error.as_deref() != Some(e.as_str()) {
                    // short: the reason without the system's error number
                    let why = e.split(" (os error").next().unwrap_or(&e);
                    self.say(format!("your text is saved, but the backup failed: {why}"));
                }
                self.backup_error = Some(e);
            }
            None if copied => {
                self.backup_error = None;
                // in memory only: the settings file is written when the app closes
                self.config.last_backup = Some((history::now(), self.book.root.clone()));
            }
            None => {}
        }
    }

    fn poll_backup(&mut self) {
        self.poll_live_backup();
        let Some(job) = &self.backup_job else { return };
        let result = match job.rx.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the backup stopped".into()),
            Ok(r) => r,
        };
        self.backup_job = None;
        let msg = self.backup_finished(result);
        self.say(msg);
    }

    /// Notes the result of a backup; returns a message for the screen.
    fn backup_finished(&mut self, result: Result<backup::Report, String>) -> String {
        match result {
            Ok(r) => {
                self.backup_error = None;
                self.config.last_backup = Some((history::now(), self.book.root.clone()));
                self.config.save();
                match r.copied {
                    0 => "backup: already up to date".into(),
                    1 => "backup done: 1 file copied".into(),
                    n => format!("backup done: {n} files copied"),
                }
            }
            Err(e) => {
                self.backup_error = Some(e.clone());
                e
            }
        }
    }

    /// When the app closes: wait for a running backup, then back up once
    /// more, so the copy has the last words too.
    fn backup_on_exit(&mut self) {
        if let Some(job) = self.backup_job.take() {
            let _ = job.thread.join();
        }
        if let Some(live) = self.live_backup.take() {
            live.finish();
        }
        if let Some(folder) = self.config.backup.clone() {
            #[cfg(debug_assertions)]
            if self.script.is_some() && std::env::var_os("VWRITER_TEST_BACKUP").is_none() {
                return; // automatic window tests: no backup unless asked
            }
            // A missing USB disk or a stuck network drive must never keep the
            // window from closing: wait at most a little while. What is not
            // copied now is copied next time.
            let root = self.book.root.clone();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(backup::run(&root, &folder));
            });
            if let Ok(result) = rx.recv_timeout(BACKUP_ON_EXIT_WAIT) {
                self.backup_finished(result);
            }
        }
    }

    /// The update button: a new version was installed, start it.
    fn poll_update(&mut self, ctx: &egui::Context) {
        if let Some(err) = self.updater.poll() {
            self.say(err);
        }
        if let update::State::Installed(v) = self.updater.state.clone() {
            self.updater.state = update::State::Idle;
            #[cfg(debug_assertions)]
            if self.script.is_some() {
                return self.say(format!("updated to {v}"));
            }
            self.save();
            self.on_exit_save();
            match update::restart(&self.book.root) {
                Ok(()) => ctx.send_viewport_cmd(ViewportCommand::Close),
                Err(e) => self.say(format!("updated to {v}, restart {} ({e})", crate::NAME)),
            }
        }
    }

    fn run_action(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::ToggleTree => {
                self.focus.wake();
                if self.tree.open && !self.tree.focused {
                    // visible but the text has the keys: go to the tree
                    self.save();
                    self.tree.focused = true;
                    if let Some(f) = self.file.clone() {
                        self.tree.reveal(&self.book, &f);
                    }
                } else if self.tree.open {
                    self.tree.open = false;
                    self.tree.focused = false;
                } else {
                    self.save();
                    self.tree.open = true;
                    self.tree.focused = true;
                    match self.file.clone() {
                        Some(f) => self.tree.reveal(&self.book, &f),
                        None => self.tree.refresh(&self.book),
                    }
                    self.focus.wake();
                }
            }
            Action::Compile => self.start_compile(ctx),
            Action::ViewPdf => {
                let pdf = compile::pdf_path(&self.book);
                self.show_pdf(&pdf, true);
            }
            Action::Save => {
                self.save();
                self.say("saved".into());
            }
            Action::Quit => {
                self.save();
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            Action::EditGoal => {
                let g = if self.config.goal > 0 { self.config.goal.to_string() } else { String::new() };
                self.goal_input = Some(LineInput::new("daily goal:", &g));
            }
            Action::OpenBook => self.start_open_book(ctx),
            Action::PlotBoard => match self.page {
                Page::Plot(_) => self.page = Page::Text,
                _ => self.open_page(true),
            },
            Action::Map => match self.page {
                Page::Map(_) => self.page = Page::Text,
                _ => self.open_page(false),
            },
            Action::History => self.open_history(),
            Action::Settings => self.toggle_settings(Section::Page),
            Action::FocusTree => {
                self.focus.wake();
                self.save();
                self.tree.open = true;
                self.tree.focused = true;
            }
            Action::FocusText => self.tree.focused = false,
            Action::Backup => self.start_backup(ctx),
            Action::Yank(text) => {
                self.last_yank = text.clone();
                ctx.copy_text(text);
            }
            Action::Message(m) => self.say(m),
            Action::SetGoal(g) => {
                self.config.goal = g;
                self.config.save();
                self.say(if g > 0 { format!("daily goal: {g} words") } else { "no daily goal".into() });
            }
        }
    }

    /// A book was opened: older notes move out of the scenes (once), and
    /// the tree learns the colours of the plot lines.
    fn book_opened(&mut self) {
        let moved = crate::meta::migrate_book(&self.book.scene_files());
        if moved > 0 {
            let what = if moved == 1 { "1 scene".to_string() } else { format!("{moved} scenes") };
            self.say(format!("the plot notes of {what} now live next to the text, not in it (see the plot page)"));
        }
        self.tree.colours = crate::plot::scene_colours(&self.book);
        self.colours_dirty = false;
    }

    fn tree_events(&mut self, events: Vec<TreeEvent>, ctx: &egui::Context) {
        // scenes may have been renamed or moved: their colours follow
        self.colours_dirty |= !events.is_empty();
        for ev in events {
            match ev {
                TreeEvent::OpenMap => self.open_page(false),
                TreeEvent::FolderMade(p) => self.icon_pick = Some(crate::icon_picker::IconPicker::new(&p, true)),
                TreeEvent::Open(p) => {
                    self.page = Page::Text;
                    self.open_file(&p, ctx);
                    self.tree.focused = false;
                }
                TreeEvent::FocusEditor => self.tree.focused = false,
                TreeEvent::Moved { from, to } => {
                    if let (Some(a), Some(b)) = (history::rel_path(&self.book.root, &from), history::rel_path(&self.book.root, &to))
                        && let Err(e) = self.history.rename(&a, &b)
                    {
                        self.say(format!("ERROR while moving the history: {e}"));
                    }
                    if let Some(f) = self.file.clone()
                        && let Ok(rest) = f.strip_prefix(&from)
                    {
                        let new = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
                        self.file = Some(new.clone());
                        self.config.file = Some(new.clone());
                        self.kind = self.book.kind_of(&new);
                        self.file_mtime = mtime(&new);
                    }
                }
                TreeEvent::Deleted(p) => {
                    if self.file.as_ref().is_some_and(|f| f.starts_with(&p)) {
                        self.close_file();
                    }
                }
                TreeEvent::Changed => {
                    self.recount_all();
                    // a scene moved to the top of its chapter gets the title
                    self.header = self.file.as_ref().and_then(|f| project::scene_header(&self.book.root, f));
                }
                TreeEvent::Message(m) => self.say(m),
                TreeEvent::Action(a) => self.run_action(a, ctx),
            }
        }
    }

    fn find_events(&mut self, events: Vec<FindEvent>, ctx: &egui::Context) {
        for ev in events {
            match ev {
                FindEvent::Close => {
                    if let Page::Find(p) = &self.page {
                        self.last_find = p.query().to_string();
                    }
                    self.page = Page::Text;
                    // the whole book was in memory for the search
                    crate::view::give_back_memory();
                }
                FindEvent::Open { path, line, start, end } => {
                    if let Page::Find(p) = &self.page {
                        self.last_find = p.query().to_string();
                    }
                    self.page = Page::Text;
                    crate::view::give_back_memory();
                    self.open_file(&path, ctx);
                    if self.file.as_deref() == Some(path.as_path()) {
                        self.vim.show_found(&mut self.buf, Pos::new(line, start), Pos::new(line, end));
                    }
                }
                FindEvent::Write { changes } => {
                    let mut undo = Vec::new();
                    let (mut places, mut files) = (0, 0);
                    for (path, new, n) in changes {
                        let old = if self.file.as_deref() == Some(path.as_path()) {
                            // the open file: one step back with u / Ctrl+Z too
                            let old = self.buf.to_text();
                            self.buf.checkpoint();
                            self.buf.set_text(&new);
                            old
                        } else {
                            let Ok(old) = fs::read_to_string(&path) else { continue };
                            // the text as it was stays in the file's history
                            if let Some(rel) = history::rel_path(&self.book.root, &path) {
                                let _ = self.history.record(&rel, &old, history::now());
                            }
                            if let Err(e) = stats::write_atomic(&path, new.as_bytes()) {
                                self.say(format!("ERROR while replacing in {}: {e}", path.display()));
                                continue;
                            }
                            old
                        };
                        self.back_up_saved(&path);
                        undo.push((path, old));
                        places += n;
                        files += 1;
                    }
                    self.save();
                    self.recount_all();
                    let s = |n: usize| if n == 1 { "" } else { "s" };
                    self.say(format!("replaced {places} place{} in {files} file{} · Undo brings it back", s(places), s(files)));
                    self.find_undo = Some(undo);
                    self.reload_find();
                }
                FindEvent::Undo => {
                    let Some(undo) = self.find_undo.take() else { continue };
                    for (path, old) in undo {
                        if self.file.as_deref() == Some(path.as_path()) {
                            self.buf.checkpoint();
                            self.buf.set_text(&old);
                        } else if let Err(e) = stats::write_atomic(&path, old.as_bytes()) {
                            self.say(format!("ERROR while undoing in {}: {e}", path.display()));
                        } else {
                            self.back_up_saved(&path);
                        }
                    }
                    self.save();
                    self.recount_all();
                    self.say("the replace was taken back".into());
                    self.reload_find();
                }
            }
        }
    }

    /// The Find page reads the files again (after a replace or its undo).
    fn reload_find(&mut self) {
        let open = self.file.clone().map(|f| (f, self.buf.to_text()));
        let can_undo = self.find_undo.is_some();
        if let Page::Find(p) = &mut self.page {
            p.reload(&self.book, open.as_ref().map(|(f, t)| (f.as_path(), t.clone())));
            p.can_undo = can_undo;
        }
    }

    /// The mouse over the tree: drag to move, right-click for a menu.
    fn tree_pointer(&mut self, pos: Pos2, pressed: bool, down: bool, secondary: bool, ctx: &egui::Context) {
        let in_tree = self.tree.open && self.tree_rect.contains(pos) && self.popup.is_none();
        // the plot page has menus of its own
        if secondary
            && !in_tree
            && self.popup.is_none()
            && let Page::Plot(b) = &mut self.page
        {
            self.tree.focused = false;
            let events = b.right_click(pos);
            return self.board_events(events, ctx);
        }
        // dragging a card along the plot page's timeline
        if !secondary
            && !in_tree
            && self.popup.is_none()
            && let Page::Plot(b) = &mut self.page
        {
            let events = b.pointer(pos, pressed, down);
            if !events.is_empty() {
                return self.board_events(events, ctx);
            }
        }
        if secondary && in_tree && !self.tree.title_rect.contains(pos) {
            self.save();
            self.tree.focused = true;
            let list = match self.tree.select_at(pos).and(self.tree.selected_kind(&self.book)) {
                // a scene
                Some((true, _)) => vec![
                    Some(Cmd::NewScene),
                    None,
                    Some(Cmd::RenameItem),
                    Some(Cmd::MoveUp),
                    Some(Cmd::MoveDown),
                    None,
                    Some(Cmd::RevealItem),
                    Some(Cmd::History),
                    None,
                    Some(Cmd::DeleteItem),
                ],
                // a chapter
                Some((_, true)) => vec![
                    Some(Cmd::NewScene),
                    Some(Cmd::NewChapter),
                    None,
                    Some(Cmd::RenameItem),
                    Some(Cmd::MoveUp),
                    Some(Cmd::MoveDown),
                    None,
                    Some(Cmd::RevealItem),
                    Some(Cmd::FolderIcon),
                    None,
                    Some(Cmd::DeleteItem),
                ],
                // ideas, worldbuild and the rest (a folder can get an icon)
                Some(_) if self.tree.selected_path().is_some_and(|p| p.is_dir()) => {
                    vec![Some(Cmd::NewScene), None, Some(Cmd::RenameItem), Some(Cmd::RevealItem), Some(Cmd::FolderIcon), None, Some(Cmd::DeleteItem)]
                }
                Some(_) => vec![Some(Cmd::NewScene), None, Some(Cmd::RenameItem), Some(Cmd::RevealItem), None, Some(Cmd::DeleteItem)],
                // empty space under the rows
                None => vec![Some(Cmd::NewChapter)],
            };
            self.popup = Some(Popup::context(pos, list));
            return;
        }
        if (pressed && in_tree) || self.tree.holding() {
            let events = self.tree.pointer(&self.book, pos, pressed && in_tree, down);
            self.tree_events(events, ctx);
        }
        if self.tree.dragging() {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            ctx.request_repaint();
        }
    }

    fn paste(&mut self, text: &str) {
        let cleaned = crate::clip::clean(text);
        let text = cleaned.as_str();
        if let Some(p) = self.popup.as_mut() {
            p.paste(text);
        } else if let Some(p) = self.icon_pick.as_mut() {
            p.paste(text);
        } else if let Some(i) = self.goal_input.as_mut() {
            i.paste(text);
        } else if let Some(i) = self.book_input.as_mut() {
            i.paste(text);
        } else if self.tree.open && self.tree.focused {
            self.tree.paste_text(text);
        } else if self.notes_shown() && self.notes.focused {
            self.notes.paste(text);
        } else if let Page::Plot(b) = &mut self.page {
            b.paste(text);
        } else if let Page::Map(m) = &mut self.page {
            m.paste(text);
        } else if let Page::Settings(p) = &mut self.page {
            p.paste(text);
        } else if let Page::Find(p) = &mut self.page {
            p.paste(text);
        } else if self.file.is_some() {
            self.vim.paste_text(&mut self.buf, text);
        }
    }

    /// The mouse in the text: click to place the cursor, drag to select (the
    /// text holds still; past the top or bottom it runs, slowly near the
    /// edge), double click selects a word.
    #[allow(clippy::too_many_arguments)]
    fn text_pointer(&mut self, pos: Option<Pos2>, pressed: bool, down: bool, double: bool, editor_area: Rect, layout: &mut TextLayout, ctx: &egui::Context) {
        let in_text = |app: &Self, p: Pos2| {
            matches!(app.page, Page::Text)
                && app.popup.is_none()
                && app.file.is_some()
                && editor_area.contains(p) && !app.counter_rect.contains(p) && !(app.tree.open && app.tree_rect.contains(p))
                && !(app.notes_shown() && app.notes_rect.contains(p))
        };
        let now = std::time::Instant::now();
        if let Some(pos) = pos {
            if pressed && in_text(self, pos) {
                self.drag_from = view::hit_test(&self.placed, pos).map(|at| (pos, at));
                // the row under the mouse stays where it is while the button is down
                self.hold_y = self.drag_from.and_then(|(_, at)| view::row_y(&self.placed, at));
                self.settle = None;
                self.drag_tick = Some(now);
            } else if down
                && let Some((start, from)) = self.drag_from
                && start.distance(pos) > 4.0
            {
                // past the top or bottom edge the text runs, by time, slowly near the edge
                let dt = self.drag_tick.map_or(0.0, |t| (now - t).as_secs_f32().min(0.05));
                self.drag_tick = Some(now);
                let edge = 28.0;
                let (top, bottom) = (editor_area.top() + edge, editor_area.bottom() - edge);
                let past = if pos.y > bottom { pos.y - bottom } else if pos.y < top { pos.y - top } else { 0.0 };
                // the row under the pointer (or at the edge) ends the selection
                let probe = pos2(pos.x, pos.y.clamp(top, bottom));
                if let Some(to) = view::hit_test_nearest(&self.placed, probe) {
                    self.tree.focused = false;
                    self.vim.select(&mut self.buf, from, to);
                    self.hold_y = view::row_y(&self.placed, to).or(self.hold_y);
                }
                if past == 0.0 {
                    self.drag_rows = 0.0;
                } else {
                    // whole rows, by time: the same speed on a slow or fast screen
                    self.drag_rows += past.signum() * view::select_scroll_rows(past.abs()) * dt;
                    let n = self.drag_rows.trunc();
                    if n != 0.0 {
                        self.drag_rows -= n;
                        self.vim.scroll(&mut self.buf, layout, n.abs() as usize, n > 0.0);
                    }
                    ctx.request_repaint();
                }
            }
            if double
                && in_text(self, pos)
                && let Some(at) = view::hit_test(&self.placed, pos)
            {
                self.vim.select_word(&mut self.buf, at);
            }
        }
        if !down {
            // let go: the row glides back to the middle
            if let Some(y) = self.hold_y.take() {
                self.settle = Some((y, now));
            }
            self.drag_from = None;
            self.drag_tick = None;
        }
    }

    /// The notes panel is on the text page, with a file open.
    fn notes_shown(&self) -> bool {
        self.notes.open && matches!(self.page, Page::Text) && self.file.is_some()
    }

    /// The notes card: at the top right, or where it was dragged to.
    fn notes_card(&self, full: Rect) -> Rect {
        if !self.notes_shown() {
            return Rect::NOTHING;
        }
        let w = 330.0f32.min(full.width() - 32.0);
        let h = self.notes.height(w).min(full.height() - 32.0);
        let at = self.notes_pos.unwrap_or(pos2(full.right() - 18.0 - w, full.top() + 18.0));
        let x = at.x.clamp(full.left() + 4.0, (full.right() - w - 4.0).max(full.left() + 4.0));
        let y = at.y.clamp(full.top() + 4.0, (full.bottom() - h - 4.0).max(full.top() + 4.0));
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    fn notes_events(&mut self, events: Vec<crate::notes::NotesEvent>) {
        for e in events {
            match e {
                crate::notes::NotesEvent::ToText => {}
                crate::notes::NotesEvent::Closed => self.save(),
                crate::notes::NotesEvent::Say(s) => self.say(s),
            }
        }
    }

    fn tree_width(&self, window: f32) -> f32 {
        if self.tree.open { (window * 0.28).clamp(220.0, 320.0) } else { 0.0 }
    }

    /// Where a page is drawn: the text stays in the middle of the window, the
    /// tree opens over its left side (other pages sit beside the tree).
    fn page_area(&self, full: Rect, tree_w: f32) -> Rect {
        if matches!(self.page, Page::Text) {
            // the text stays in the middle; the tree and the notes lie over it
            full
        } else {
            Rect::from_min_max(pos2(full.left() + tree_w, full.top()), full.max)
        }
    }

    fn editor_has_keys(&self) -> bool {
        self.goal_input.is_none()
            && self.book_input.is_none()
            && self.icon_pick.is_none()
            && !(self.tree.open && self.tree.focused)
            && !(self.notes_shown() && self.notes.focused)
            && matches!(self.page, Page::Text)
    }

    fn handle_input(&mut self, ctx: &egui::Context, layout: &mut TextLayout, editor_area: Rect) {
        // test mode: only the script types and clicks, never a real key or
        // mouse (the test window may show up under someone's hands)
        #[cfg(debug_assertions)]
        if self.script.is_some() {
            return;
        }
        let (events, dropped) = ctx.input(|i| (i.events.clone(), i.raw.dropped_files.clone()));
        for e in events {
            match e {
                Event::Key { key: egui::Key::F11, pressed: true, .. } => self.run_cmd(Cmd::FullScreen, ctx),
                Event::PointerMoved(_) => self.focus.wake(),
                Event::Key { key, pressed: true, modifiers, .. } => {
                    let ctrl = (modifiers.ctrl || modifiers.mac_cmd) && !modifiers.alt;
                    if ctrl && self.ctrl_shortcut(key, modifiers.shift, ctx) {
                        continue;
                    }
                    if let Some(k) = translate(key, ctrl, modifiers.shift) {
                        self.on_key(k, ctx, layout);
                    }
                }
                Event::Text(s) | Event::Ime(egui::ImeEvent::Commit(s)) => {
                    for c in s.chars().filter(|c| !c.is_control()) {
                        self.on_key(KeyPress::ch(c), ctx, layout);
                    }
                }
                Event::Paste(s) => self.paste(&s),
                Event::Copy | Event::Cut if self.editor_has_keys() && self.file.is_some() => {
                    if !self.vim.has_selection() {
                        self.say("select text first: drag the mouse, v, V or Ctrl+A".into());
                    } else {
                        let mut actions = Vec::new();
                        if matches!(e, Event::Cut) {
                            self.vim.cut_selection(&mut self.buf, &mut actions);
                        } else {
                            self.vim.copy_selection(&mut self.buf, &mut actions);
                        }
                        for a in actions {
                            self.run_action(a, ctx);
                        }
                    }
                }
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    let pointer_in_editor = ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| editor_area.contains(p));
                    let px = match unit {
                        MouseWheelUnit::Point => delta,
                        MouseWheelUnit::Line => delta * 40.0,
                        MouseWheelUnit::Page => delta * layout.view_height,
                    };
                    let at = ctx.input(|i| i.pointer.latest_pos());
                    if self.wheel(at, px, modifiers.shift, editor_area) {
                        // an overlay or a page took it
                    } else if pointer_in_editor && self.file.is_some() {
                        let lh = layout.line_height();
                        let dy = match unit {
                            MouseWheelUnit::Point => delta.y,
                            MouseWheelUnit::Line => delta.y * lh,
                            MouseWheelUnit::Page => delta.y * layout.view_height,
                        };
                        self.scroll_acc += dy;
                        let rows = (self.scroll_acc / lh).trunc();
                        if rows != 0.0 {
                            self.scroll_acc -= rows * lh;
                            self.vim.scroll(&mut self.buf, layout, rows.abs() as usize, rows < 0.0);
                        }
                    }
                }
                Event::WindowFocused(false) => self.save(),
                Event::WindowFocused(true) => self.check_external_change(),
                _ => {}
            }
        }

        // Mouse: click, drag to select, double click selects a word
        let (clicked, pressed, down, double, pos) = ctx.input(|i| {
            let p = &i.pointer;
            (p.primary_clicked(), p.primary_pressed(), p.primary_down(), p.button_double_clicked(egui::PointerButton::Primary), p.interact_pos())
        });
        if clicked && let Some(pos) = pos {
            self.click(pos, double, ctx);
        }
        // the notes card moves by its title (and then nothing under it does)
        if let Some(pos) = pos
            && self.notes_pointer(pos, pressed, down, ctx)
        {
            return;
        }
        // the tree: dragging a scene or chapter, and the right-click menu
        let secondary = ctx.input(|i| i.pointer.secondary_clicked());
        if let Some(pos) = pos {
            self.tree_pointer(pos, pressed, down, secondary, ctx);
        }
        // dragging on the colour wheel and sliders of a theme
        if let (Some(pos), Page::Settings(p)) = (pos, &mut self.page)
            && (pressed || down || p.previewing())
        {
            let events = p.pointer(pos, pressed, down);
            self.settings_events(events, ctx);
        }
        self.text_pointer(pos, pressed, down, double, editor_area, layout, ctx);

        for f in dropped {
            if let Page::Map(_) = self.page {
                self.drop_on_map(f.path());
            } else {
                self.drop_picture(f.path());
            }
        }
    }

    /// Moving the notes card by its title; true while it is being moved.
    fn notes_pointer(&mut self, pos: Pos2, pressed: bool, down: bool, ctx: &egui::Context) -> bool {
        if pressed && self.notes_shown() && self.popup.is_none() && self.notes.grab(pos) {
            self.notes_drag = Some(pos - self.notes_rect.min);
        }
        let Some(grab) = self.notes_drag else { return false };
        if down {
            self.notes_pos = Some(pos - grab);
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            ctx.request_repaint();
        } else {
            self.notes_drag = None;
        }
        true
    }

    /// The mouse wheel (`px` in points) over a menu, the icon window, the
    /// notes or a page; false when it is for the text.
    fn wheel(&mut self, at: Option<Pos2>, px: egui::Vec2, shift: bool, editor_area: Rect) -> bool {
        let in_editor = at.is_some_and(|p| editor_area.contains(p));
        if let Some(p) = self.popup.as_mut() {
            p.scroll_by(if px.y > 0.0 { -1 } else { 1 });
        } else if let Some(p) = self.icon_pick.as_mut() {
            p.scroll_by(if px.y > 0.0 { -1 } else { 1 });
        } else if let Some(at) = at.filter(|p| self.notes_shown() && self.notes_rect.contains(*p)) {
            self.notes.scroll_by(at, -px.y);
        } else if in_editor && let Page::Plot(b) = &mut self.page {
            // Shift + wheel scrolls sideways
            b.scroll_by(if shift { vec2(px.y, px.x) } else { px });
        } else if in_editor && let Page::Map(m) = &mut self.page {
            m.scroll_by(px.y);
        } else if in_editor && let Page::History(h) = &mut self.page {
            h.wheel(at.unwrap_or_default(), -px.y, editor_area);
        } else if in_editor && let Page::Settings(p) = &mut self.page {
            p.scroll_by(-px.y);
        } else if in_editor && let Page::Find(p) = &mut self.page {
            p.scroll_by(if px.y > 0.0 { -2 } else { 2 });
        } else {
            return false;
        }
        true
    }

    fn drop_on_map(&mut self, source: &Path) {
        if !project::is_image_file(source) {
            return self.say("that is not a picture (png, jpg, webp)".into());
        }
        let rel = match project::import_image(&self.book, source) {
            Ok(r) => r,
            Err(e) => return self.say(format!("cannot copy the picture: {e}")),
        };
        if let Page::Map(m) = &mut self.page
            && let Err(e) = m.picture_dropped(&self.book, &rel)
        {
            self.say(format!("cannot save the picture: {e}"));
        }
    }

    fn click(&mut self, pos: Pos2, double: bool, ctx: &egui::Context) {
        if let Some(popup) = self.popup.as_mut() {
            let result = popup.click(pos);
            return self.popup_result(result, ctx);
        }
        if let Some(p) = self.icon_pick.as_mut() {
            let result = p.click(pos);
            return self.pick_result(result);
        }
        if self.tree.open && self.tree.title_rect.contains(pos) {
            let r = self.tree.title_rect;
            self.save();
            self.popup = Some(Popup::menu(pos2(r.left() - 6.0, r.bottom() + 6.0)));
            return;
        }
        if self.counter_rect.contains(pos) {
            return self.run_action(Action::EditGoal, ctx);
        }
        if self.backup_rect.contains(pos) {
            return self.start_backup(ctx);
        }
        if self.tree.open && self.update_rect.contains(pos) {
            return self.updater.press(ctx);
        }
        if self.tree.open && self.settings_rect.contains(pos) {
            return self.toggle_settings(Section::Page);
        }
        if self.tree.open && self.tree.page_rects[0].contains(pos) {
            return if matches!(self.page, Page::Plot(_)) { self.page = Page::Text } else { self.open_page(true) };
        }
        if self.tree.open && self.tree.page_rects[1].contains(pos) {
            return if matches!(self.page, Page::Map(_)) { self.page = Page::Text } else { self.open_page(false) };
        }
        if self.tree.open && self.tree_rect.contains(pos) {
            self.tree.focused = true;
            self.notes.focused = false;
            self.save();
            let events = self.tree.click(&self.book, pos);
            return self.tree_events(events, ctx);
        }
        self.tree.focused = false;
        if self.notes_shown() && self.notes_rect.contains(pos) {
            let events = self.notes.click(pos);
            return self.notes_events(events);
        }
        if self.notes.focused {
            self.notes.focused = false;
            self.save();
        }
        match &mut self.page {
            Page::Plot(b) => {
                let events = b.click(pos, double);
                return self.board_events(events, ctx);
            }
            Page::Map(m) => {
                let events = m.click(&self.book, pos, double);
                return self.map_events(events, ctx);
            }
            Page::History(h) => {
                let events = h.click(pos, double);
                return self.history_events(events);
            }
            Page::Settings(p) => {
                let events = p.click(pos, &mut self.config, &mut self.keys);
                return self.settings_events(events, ctx);
            }
            Page::Find(p) => {
                let events = p.click(pos);
                return self.find_events(events, ctx);
            }
            Page::Text => {}
        }
        if let Some((_, path)) = self.links.iter().find(|(r, _)| r.contains(pos)).cloned() {
            return self.open_file(&path, ctx);
        }
        if self.file.is_some()
            && let Some(p) = view::hit_test(&self.placed, pos)
        {
            self.vim.click(&mut self.buf, p);
        }
    }

    /// Timers: autosave, `Space l` wait, message expiry.
    fn timers(&mut self, ctx: &egui::Context) {
        if self.buf.version != self.seen_version {
            self.seen_version = self.buf.version;
            self.last_change = Instant::now();
            self.history_dirty = true;
            if matches!(self.page, Page::Text) && self.popup.is_none() {
                self.focus.typed(self.last_change);
            }
        }
        if self.focus.fading(Instant::now()) {
            ctx.request_repaint();
        }
        // a pause in writing: keep a version
        if self.history_dirty && self.file.is_some() {
            let since = self.last_change.elapsed();
            if since >= VERSION_AFTER {
                self.save();
                self.keep_version();
            } else {
                ctx.request_repaint_after(VERSION_AFTER - since);
            }
        }
        if self.buf.version != self.saved_version {
            let since = self.last_change.elapsed();
            if since >= AUTOSAVE_AFTER {
                self.save();
            } else {
                ctx.request_repaint_after(AUTOSAVE_AFTER - since);
            }
        }

        // the Space reminder shows after a short pause
        if self.leader.is_some()
            && let Some(since) = self.leader_since
            && since.elapsed() < WHICH_KEY_AFTER
        {
            ctx.request_repaint_after(WHICH_KEY_AFTER - since.elapsed());
        }
        // Space l: wait a moment for a possible Space l v, then run Space l
        if let Some(typed) = &self.leader
            && let LeaderMatch::Exact { cmd, longer: true } = self.keys.leader(typed)
        {
            let since = *self.leader_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= LEADER_WAIT {
                self.leader = None;
                self.run_cmd(cmd, ctx);
            } else {
                ctx.request_repaint_after(LEADER_WAIT - since.elapsed());
            }
        }

        if let Some((_, until)) = &self.message {
            let now = Instant::now();
            if now >= *until {
                self.message = None;
            } else {
                ctx.request_repaint_after(*until - now);
            }
        }
    }

    /// Debug builds only: replay test keys and take a screenshot (see script.rs).
    #[cfg(debug_assertions)]
    fn run_script(&mut self, ctx: &egui::Context, layout: &mut TextLayout, area: Rect) {
        use std::sync::atomic::Ordering;
        // a held mouse button stays held, frame after frame (also while waiting)
        if let Some(p) = self.script_hold {
            self.text_pointer(Some(p), false, true, false, area, layout, ctx);
        }
        let Some(script) = self.script.as_mut() else { return };
        script.frames += 1;
        if script.frames < 3 {
            ctx.request_repaint();
            return;
        }
        let mut keys = Vec::new();
        while let Some(k) = script.next() {
            keys.push(k);
        }
        let waiting = script.resume.is_some() || !script.steps.is_empty();
        for step in keys {
            let k = match step {
                crate::script::Step::Key(k) => k,
                crate::script::Step::Click(x, y) => {
                    self.click(pos2(x, y), false, ctx);
                    continue;
                }
                crate::script::Step::RightClick(x, y) => {
                    self.tree_pointer(pos2(x, y), false, false, true, ctx);
                    continue;
                }
                crate::script::Step::Drag([x1, y1, x2, y2], let_go) => {
                    let (a, b) = (pos2(x1, y1), pos2(x2, y2));
                    if self.notes_pointer(a, true, true, ctx) {
                        self.notes_pointer(b, false, true, ctx);
                        self.notes_pointer(b, false, false, ctx);
                        continue;
                    }
                    self.tree_pointer(a, true, true, false, ctx);
                    self.text_pointer(Some(a), true, true, false, area, layout, ctx);
                    self.tree_pointer(a.lerp(b, 0.5), false, true, false, ctx);
                    self.text_pointer(Some(a.lerp(b, 0.5)), false, true, false, area, layout, ctx);
                    self.tree_pointer(b, false, true, false, ctx);
                    self.text_pointer(Some(b), false, true, false, area, layout, ctx);
                    if let_go {
                        self.tree_pointer(b, false, false, false, ctx);
                        self.text_pointer(Some(b), false, false, false, area, layout, ctx);
                    } else {
                        self.script_hold = Some(b);
                    }
                    continue;
                }
                crate::script::Step::Release => {
                    if let Some(b) = self.script_hold.take() {
                        self.tree_pointer(b, false, false, false, ctx);
                        self.text_pointer(Some(b), false, false, false, area, layout, ctx);
                    }
                    continue;
                }
                crate::script::Step::Wheel(x, y, dy) => {
                    self.wheel(Some(pos2(x, y)), vec2(0.0, dy), false, area);
                    continue;
                }
                crate::script::Step::Wait => continue,
                crate::script::Step::Mark(name) => {
                    if let Some(s) = self.script.as_mut() {
                        s.mark(name);
                    }
                    continue;
                }
            };
            let shortcut = k.ctrl
                && match k.key {
                    Key::Char(c) => egui::Key::from_name(&c.to_ascii_uppercase().to_string())
                        .is_some_and(|key| self.ctrl_shortcut(key, false, ctx)),
                    _ => false,
                };
            if !shortcut {
                self.on_key(k, ctx, layout);
            }
        }
        let Some(script) = self.script.as_mut() else { return };
        if waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        if self.shot_done.load(Ordering::SeqCst) {
            if !script.marks.is_empty() {
                eprint!("{}", script.report());
                script.marks.clear();
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if let Some(path) = script.shot.clone()
            && !script.shot_requested
            && self.compile_rx.is_none()
        {
            script.shot_requested = true;
            let done = self.shot_done.clone();
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let [w, h] = img.resolution();
                let bytes: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    let _ = buf.save(&path);
                }
                done.store(true, Ordering::SeqCst);
                ctx2.request_repaint();
            })));
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    fn draw(&mut self, ui: &mut egui::Ui, full: Rect, area: Rect, layout: &TextLayout) {
        let painter = ui.painter().clone();
        painter.rect_filled(full, 0.0, theme::t().bg);

        if let Page::Plot(b) = &mut self.page {
            self.placed.clear();
            self.links.clear();
            b.hover(ui.ctx().input(|i| i.pointer.hover_pos()));
            b.draw(&painter, area);
        } else if let Page::Map(m) = &mut self.page {
            self.placed.clear();
            self.links.clear();
            m.draw(&painter, &mut self.pictures, &layout.ctx, &self.book.root, area);
        } else if let Page::History(h) = &mut self.page {
            self.placed.clear();
            self.links.clear();
            h.draw(&painter, &self.history, area, self.config.font_size, self.config.width);
        } else if let Page::Find(p) = &mut self.page {
            self.placed.clear();
            self.links.clear();
            p.draw(&painter, area, &self.book.root);
        } else if let Page::Settings(p) = &mut self.page {
            self.placed.clear();
            self.links.clear();
            let line = backup_line(&self.config, &self.book.root, self.backup_job.is_some(), self.backup_error.as_deref());
            // the preview shows your own text (the open file), else a sample
            let own: String = if self.file.is_some() {
                self.buf.lines().filter(|l| !l.trim().is_empty() && !l.starts_with("![") && !l.starts_with("%%")).take(4).collect::<Vec<_>>().join("\n")
            } else {
                String::new()
            };
            let sample = "It was the kind of morning that makes promises. The snow had stopped in the night, and the road down to the river lay white and untouched.";
            p.draw(&painter, area, &self.config, &self.keys, &line, if own.is_empty() { sample } else { &own });
        } else if self.file.is_some() {
            let selection = self.vim.selection(&self.buf);
            let mut editor = Editor {
                layout,
                painter: &painter,
                pictures: &mut self.pictures,
                book_root: &self.book.root,
                kind: self.kind,
                appears: &self.appears,
                links: Vec::new(),
                header: self.header.as_ref(),
                cursor_y: self.hold_y.or_else(|| {
                    let (from, at) = self.settle?;
                    let t = at.elapsed().as_secs_f32() / 0.2;
                    if t >= 1.0 {
                        return None;
                    }
                    painter.ctx().request_repaint();
                    let eased = 1.0 - (1.0 - t).powi(3);
                    Some(from + (area.center().y - from) * eased)
                }),
            };
            self.placed = editor.draw(&self.buf, self.vim.mode, selection, area);
            self.links = editor.links;
        } else {
            self.placed.clear();
            // how to open the tree (with your own shortcut, if you changed it)
            let hint = self.keys.label(Cmd::ToggleTree).to_lowercase();
            let hint = if hint.is_empty() { "the tree has no shortcut: Settings › Keys".to_string() } else { format!("{hint}: the tree") };
            painter.text(area.center(), Align2::CENTER_CENTER, hint, FontId::proportional(16.0), theme::t().faint);
        }

        // the panels lie over the text; when you type they step back (the
        // text shows through), the mouse or Esc brings them again
        let now = Instant::now();
        let back = if matches!(self.page, Page::Text) { self.focus.panels(now).max(self.focus.amount(now)) } else { 0.0 };
        if self.tree.open && back >= 0.99 && matches!(self.page, Page::Text) {
            self.update_rect = Rect::NOTHING;
            self.settings_rect = Rect::NOTHING;
        } else if self.tree.open {
            let mut painter = painter.clone();
            painter.set_opacity(1.0 - back);
            let list = Rect::from_min_max(self.tree_rect.min, pos2(self.tree_rect.right(), self.tree_rect.bottom() - FOOTER_H));
            let open = self.file.clone();
            let words = group_thousands(self.total_words());
            let subtitle = if self.author.is_empty() { format!("{words} words") } else { format!("{} · {words} words", self.author) };
            self.tree.open_page = match self.page {
                Page::Plot(_) => 1,
                Page::Map(_) => 2,
                _ => 0,
            };
            self.tree.draw(&painter, list, &self.book, &self.title, &subtitle, open.as_deref());
            self.draw_footer(&painter);
            drop(painter);
        } else {
            self.update_rect = Rect::NOTHING;
            self.settings_rect = Rect::NOTHING;
        }

        // the notes card floats over everything on the page, the tree too
        if self.notes_shown() {
            let name = self.file.as_deref().map(|f| project::display_name(f, false)).unwrap_or_default();
            let mut p = painter.clone();
            // pinned notes stay while you write
            if !self.notes.pinned() {
                p.set_opacity(1.0 - back);
            }
            if p.opacity() > 0.01 {
                self.notes.draw(&p, self.notes_rect, &name);
            }
        }

        // Bottom right: words written today (green when the goal is reached)
        let corner = area.right_bottom() - vec2(18.0, 16.0);
        if let Some(input) = &self.goal_input {
            self.counter_rect = input.draw(&painter, pos2(corner.x - 200.0, corner.y - 7.0), 14.0);
        } else {
            let words = self.words_today();
            let done = self.config.goal > 0 && words as u64 >= self.config.goal as u64;
            // the moment the goal is reached (not a goal already reached at the start)
            if done && self.goal_done == Some(false) {
                self.goal_lit = Some(Instant::now());
            }
            self.goal_done = Some(done);
            let color = if done { theme::t().green } else { theme::t().faint };
            let galley = painter.layout_no_wrap(format!("words: {words}"), FontId::proportional(14.0), color);
            let r = Align2::RIGHT_BOTTOM.anchor_size(corner, galley.size());
            painter.rect_filled(Rect::from_min_max(pos2(r.left() - 58.0, r.top()), r.max).expand2(vec2(10.0, 4.0)), 4.0, theme::t().bg);
            painter.galley(r.min, galley, color);
            self.counter_rect = r.expand(6.0);
            self.draw_pipe(&painter, pos2(r.left() - 15.0, r.center().y), done);
            self.counter_rect = self.counter_rect.union(Rect::from_center_size(pos2(r.left() - 15.0, r.center().y), vec2(20.0, 20.0)));
            self.draw_backup_icon(&painter, pos2(r.left() - 42.0, r.center().y));
        }

        // Bottom left (right of the tree): command line, book prompt or a short message
        let left_edge = if self.tree.open { area.left().max(self.tree_rect.right()) } else { area.left() };
        let left = pos2(left_edge + 18.0, area.bottom() - 23.0);
        if let Some(cmd) = self.vim.cmdline_display().filter(|_| self.editor_has_keys()) {
            let mut input = LineInput::new("", &cmd);
            input.label.clear();
            input.draw(&painter, left, 15.0);
        } else if let Some(input) = &self.book_input {
            input.draw(&painter, left, 14.0);
        } else if let Some(typed) = &self.leader {
            // a Space shortcut being typed
            let shown = if typed.is_empty() { "Space …".to_string() } else { format!("{} …", crate::keys::Binding::Leader(typed.clone()).label()) };
            painter.text(left, Align2::LEFT_CENTER, shown, FontId::proportional(14.0), theme::t().accent);
        } else if let Some((msg, _)) = &self.message {
            let galley = painter.layout_no_wrap(msg.clone(), FontId::proportional(14.0), theme::t().faint);
            let r = Align2::LEFT_CENTER.anchor_size(left, galley.size());
            // the message covers a page's own hint on that line
            let strip = Rect::from_min_max(pos2(left_edge, r.top() - 6.0), pos2(self.backup_rect.left().min(self.counter_rect.left()) - 6.0, r.bottom() + 6.0));
            painter.rect_filled(strip, 0.0, theme::t().bg);
            painter.rect_filled(r.expand2(vec2(10.0, 4.0)), 4.0, theme::t().bg);
            painter.galley(r.min, galley, theme::t().faint);
        }

        // focus: the tree and the counter fade into the page
        let hide = self.focus.amount(Instant::now());
        if hide > 0.0 && matches!(self.page, Page::Text) {
            let veil = theme::t().bg.gamma_multiply(hide);
            painter.rect_filled(self.counter_rect.union(self.backup_rect).expand(8.0), 0.0, veil);
        }

        self.draw_which_key(&painter, area);
        if let Some(popup) = self.popup.as_mut() {
            let hover = painter.ctx().input(|i| i.pointer.hover_pos());
            popup.draw(&painter, full, &self.keys, hover);
        }
        if let Some(p) = self.icon_pick.as_mut() {
            let hover = painter.ctx().input(|i| i.pointer.hover_pos());
            p.draw(&painter, full, hover);
        }
    }

    /// After Space and a short pause: the keys that can come next, with
    /// what they do (like which-key in Neovim). Not shown while waiting for
    /// a possible longer shortcut (Space l, then maybe v).
    fn draw_which_key(&self, painter: &egui::Painter, area: Rect) {
        let (Some(typed), Some(since)) = (&self.leader, self.leader_since) else { return };
        if since.elapsed() < WHICH_KEY_AFTER || matches!(self.keys.leader(typed), LeaderMatch::Exact { .. }) {
            return;
        }
        let next = self.keys.next_keys(typed);
        if next.is_empty() {
            return;
        }
        let t = theme::t();
        let font = FontId::proportional(14.0);
        let col_w = 220.0;
        let row_h = 26.0;
        let inner_w = (area.width() - 60.0).min(4.0 * col_w);
        let cols = ((inner_w / col_w).floor() as usize).max(1);
        let rows = next.len().div_ceil(cols);
        let box_w = cols as f32 * col_w + 28.0;
        let box_h = rows as f32 * row_h + 22.0;
        let rect = Rect::from_min_size(pos2(area.center().x - box_w / 2.0, area.bottom() - 46.0 - box_h), vec2(box_w, box_h));
        painter.rect(rect, 8.0, t.panel, egui::Stroke::new(1.0, t.row.gamma_multiply(1.8)), egui::StrokeKind::Inside);
        for (n, item) in next.iter().enumerate() {
            let (col, row) = (n / rows, n % rows);
            let x = rect.left() + 14.0 + col as f32 * col_w;
            let y = rect.top() + 11.0 + row as f32 * row_h + row_h / 2.0;
            let key = if item.key == ' ' { "Space".to_string() } else { item.key.to_string() };
            painter.text(pos2(x, y), Align2::LEFT_CENTER, key, font.clone(), t.accent);
            let name = match (item.cmd, item.more) {
                (Some(cmd), true) => format!("{} …", keys::info(cmd).name),
                (Some(cmd), false) => keys::info(cmd).name.to_string(),
                (None, _) => "more …".to_string(),
            };
            let clip = Rect::from_min_size(pos2(x + 52.0, y - row_h / 2.0), vec2(col_w - 60.0, row_h));
            painter.with_clip_rect(clip).text(pos2(x + 52.0, y), Align2::LEFT_CENTER, name, font.clone(), t.text);
        }
    }
}

impl App {
    /// The two buttons under the tree: update and settings.
    fn draw_footer(&mut self, painter: &egui::Painter) {
        let t = theme::t();
        let r = self.tree_rect;
        let footer = Rect::from_min_max(pos2(r.left(), r.bottom() - FOOTER_H), r.max);
        painter.rect_filled(footer, 0.0, t.panel);
        painter.line_segment([pos2(r.left() + 10.0, footer.top()), pos2(r.right() - 10.0, footer.top())], egui::Stroke::new(1.0, t.row));
        let half = (footer.width() - 30.0) / 2.0;
        let b1 = Rect::from_min_size(pos2(footer.left() + 10.0, footer.top() + 8.0), vec2(half, FOOTER_H - 16.0));
        let b2 = Rect::from_min_size(pos2(b1.right() + 10.0, b1.top()), b1.size());
        let available = matches!(self.updater.state, update::State::Available { .. });
        let buttons = [
            (b1, self.updater.label(), available),
            (b2, "settings".to_string(), matches!(self.page, Page::Settings(_))),
        ];
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        // the update button says its state with a sign too: ⟳ check, ✓ up to date, ↓ new version
        let sign = match self.updater.state {
            update::State::UpToDate => Some(crate::icons::CIRCLE_CHECK),
            update::State::Available { .. } => Some(crate::icons::ARROW_DOWN_TO_LINE),
            update::State::Idle | update::State::Checking | update::State::Installing | update::State::Installed(_) => Some(crate::icons::REFRESH_CW),
        };
        for (i, (rect, label, active)) in buttons.into_iter().enumerate() {
            let hot = hover.is_some_and(|p| rect.contains(p));
            let fill = if active || hot { t.row } else { t.panel };
            painter.rect(rect, 5.0, fill, egui::Stroke::new(1.0, t.row), egui::StrokeKind::Inside);
            let color = if active { t.accent } else if hot { t.text } else { t.faint };
            let clip = painter.with_clip_rect(rect);
            let g = painter.layout_no_wrap(label, FontId::proportional(13.5), color);
            let sign = if i == 0 { sign } else { None };
            let w = g.size().x + if sign.is_some() { 19.0 } else { 0.0 };
            let x = rect.center().x - w / 2.0;
            if let Some(ch) = sign {
                let ic = if matches!(self.updater.state, update::State::UpToDate) && !hot { t.green.gamma_multiply(0.8) } else { color };
                clip.text(pos2(x + 6.0, rect.center().y), Align2::CENTER_CENTER, ch.to_string(), FontId::new(13.0, egui::FontFamily::Name(crate::tree::ICONS.into())), ic);
            }
            clip.galley(pos2(rect.right().min(x + w) - g.size().x, rect.center().y - g.size().y / 2.0), g, color);
        }
        self.update_rect = b1;
        self.settings_rect = b2;
    }

    /// The pipe beside the word counter: grey while you write; gold when the
    /// daily goal is reached, and then a little smoke rises from it for a
    /// few seconds (only then does it ask for frames: idle stays idle).
    fn draw_pipe(&self, painter: &egui::Painter, c: Pos2, lit: bool) {
        let t = theme::t();
        let font = FontId::new(17.0, egui::FontFamily::Name(crate::tree::ICONS.into()));
        painter.text(c, Align2::CENTER_CENTER, crate::icons::PIPE.to_string(), font, if lit { t.accent } else { t.faint });
        if !lit {
            return;
        }
        const RISE: f32 = 7.0;
        let age = self.goal_lit.map_or(RISE, |at| at.elapsed().as_secs_f32());
        let bowl = c + vec2(4.5, -7.5);
        for k in 0..2 {
            // rising: each wisp climbs and fades, again and again; after: two still wisps
            let (p, alpha) = if age < RISE {
                let p = (age * 0.55 + k as f32 * 0.5).fract();
                (p, (1.0 - p) * (1.0 - age / RISE).max(0.35))
            } else {
                (0.25 + k as f32 * 0.35, 0.35)
            };
            let base = bowl + vec2(k as f32 * 2.5 - 1.0, -p * 9.0);
            let pts = [base, base + vec2(1.6, -2.5), base + vec2(-0.6, -5.0), base + vec2(1.0, -7.0)];
            painter.add(egui::Shape::line(pts.to_vec(), egui::Stroke::new(1.1, t.accent.gamma_multiply(alpha))));
        }
        if age < RISE {
            painter.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
    }

    /// The backup state, a small sign left of the word counter:
    /// ○ no backup folder · ◌ running · ✓ backed up · ! the last backup failed.
    /// Pointing at it says more; a click backs up now.
    fn draw_backup_icon(&mut self, painter: &egui::Painter, c: Pos2) {
        let t = theme::t();
        let r = Rect::from_center_size(c, vec2(18.0, 18.0));
        self.backup_rect = r.expand(3.0);
        let hot = painter.ctx().input(|i| i.pointer.hover_pos()).is_some_and(|p| self.backup_rect.contains(p));
        let color = if hot { t.text } else { t.faint };
        let stroke = egui::Stroke::new(1.3, color);
        let last = self.config.last_backup.as_ref().filter(|(_, b)| *b == self.book.root).map(|(time, _)| *time);
        let tip = if self.backup_job.is_some() {
            painter.circle_stroke(c, 5.5, egui::Stroke::new(1.3, t.accent));
            painter.circle_filled(c, 2.0, t.accent);
            "backing up…".to_string()
        } else if let Some(e) = &self.backup_error {
            painter.circle_stroke(c, 6.5, egui::Stroke::new(1.3, t.accent));
            painter.line_segment([c + vec2(0.0, -3.5), c + vec2(0.0, 1.0)], egui::Stroke::new(1.5, t.accent));
            painter.circle_filled(c + vec2(0.0, 3.3), 0.9, t.accent);
            format!("{e} · click to try again")
        } else if self.config.backup.is_none() {
            painter.circle_stroke(c, 5.5, stroke);
            "no backup yet · click to choose a backup folder".into()
        } else {
            painter.line_segment([c + vec2(-5.0, 0.5), c + vec2(-1.5, 4.0)], stroke);
            painter.line_segment([c + vec2(-1.5, 4.0), c + vec2(5.5, -4.0)], stroke);
            let when = last.map(|t| history::when(t, history::now())).unwrap_or_else(|| "not yet".into());
            format!("last backup: {when} · it runs when you close {} · click to back up now", crate::NAME)
        };
        if hot {
            let galley = painter.layout_no_wrap(tip, FontId::proportional(13.0), t.text);
            let at = Align2::RIGHT_BOTTOM.anchor_size(pos2(self.counter_rect.right() - 6.0, r.top() - 10.0), galley.size());
            painter.rect(at.expand2(vec2(10.0, 6.0)), 5.0, t.panel, egui::Stroke::new(1.0, t.row), egui::StrokeKind::Outside);
            painter.galley(at.min, galley, t.text);
        }
    }

    /// Writes the settings file with the open book, file and cursor.
    fn on_exit_save(&mut self) {
        self.config.book = Some(self.book.root.clone());
        self.config.file = self.file.clone();
        self.config.line = self.buf.cursor.line;
        self.config.col = self.buf.cursor.col;
        self.config.save();
    }
}

/// The dedication is always centred; character and other sheets keep their
/// card layout; everything else follows Settings › Page › Alignment.
fn text_align(kind: FileKind, chosen: Align) -> Align {
    match kind {
        FileKind::Dedication => Align::Center,
        k if k.is_sheet() => Align::Left,
        _ => chosen,
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(debug_assertions)]
        let started = std::time::Instant::now();
        self.frame(ui, frame);
        #[cfg(debug_assertions)]
        if let Some(s) = self.script.as_mut() {
            s.frame_done(started.elapsed());
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // (the whole window is painted every frame; this only shows while it opens)
        let c = theme::t().bg;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
        self.keep_version();
        self.backup_on_exit();
        self.on_exit_save();
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.pictures.receive(&ctx);
        self.poll_compile();
        self.poll_backup();
        self.poll_folder(&ctx);
        self.poll_transfer(&ctx);
        self.poll_update(&ctx);
        // the plot page closed: the tree's colours (if plot lines changed),
        // and the memory it used goes back to the system
        if let Page::Plot(b) = &mut self.page
            && b.folds_changed
        {
            b.folds_changed = false;
            self.plot_folds = b.collapsed.clone();
        }
        if !matches!(self.page, Page::Plot(_)) {
            if self.colours_dirty {
                self.tree.colours = crate::plot::scene_colours(&self.book);
                self.colours_dirty = false;
            }
            if self.plot_was_open {
                self.plot_was_open = false;
                crate::view::give_back_memory();
            }
        }
        // a theme only looked at (not saved) never stays after Settings
        if self.theme_preview && !matches!(&self.page, Page::Settings(p) if p.previewing()) {
            settings::apply_theme(&ctx, &self.config);
            self.theme_preview = false;
        }

        // the interface size (from Settings or Ctrl+= / Ctrl+-)
        let zoom = self.config.ui_scale as f32 / 100.0;
        if (ctx.zoom_factor() - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(zoom);
        }

        let full = ui.max_rect();
        let tree_w = self.tree_width(full.width());
        self.tree_rect = Rect::from_min_size(full.min, vec2(tree_w, full.height()));
        self.notes_rect = self.notes_card(full);
        let area = self.page_area(full, tree_w);
        let mut layout = TextLayout {
            ctx: ctx.clone(),
            width: self.config.width.min(area.width() - 80.0).max(120.0),
            font_size: self.config.font_size,
            spacing: self.config.line_spacing,
            indent: self.kind == FileKind::Scene,
            fields: self.kind.is_sheet(),
            align: text_align(self.kind, self.config.align),
            view_height: area.height(),
        };

        self.handle_input(&ctx, &mut layout, area);
        #[cfg(debug_assertions)]
        self.run_script(&ctx, &mut layout, area);
        // the tree may have opened or closed: recompute the text area
        let tree_w = self.tree_width(full.width());
        self.tree_rect = Rect::from_min_size(full.min, vec2(tree_w, full.height()));
        self.notes_rect = self.notes_card(full);
        let area = self.page_area(full, tree_w);
        layout.width = self.config.width.min(area.width() - 80.0).max(120.0);
        layout.indent = self.kind == FileKind::Scene;
        layout.fields = self.kind.is_sheet();
        layout.align = text_align(self.kind, self.config.align);

        self.timers(&ctx);
        self.draw(ui, full, area, &layout);
    }
}

/// How an export or import of a book ended.
enum Transfer {
    Cancelled,
    Failed(String),
    Exported(PathBuf, usize),
    Imported(PathBuf),
    /// A book chosen in the folder window.
    Opened(PathBuf),
    /// The folder window could not open.
    NoWindow,
}

/// How the backup stands, in one line for Settings.
fn backup_line(config: &stats::Config, book: &Path, running: bool, error: Option<&str>) -> String {
    if running {
        return "Backing up…".into();
    }
    if let Some(e) = error {
        return format!("Last backup failed: {e}");
    }
    if config.backup.is_none() {
        return "Choose a backup folder first".into();
    }
    match config.last_backup.as_ref().filter(|(_, b)| b == book) {
        Some((t, _)) => format!("Last backup: {} · also on every close", history::when(*t, history::now())),
        None => "Not backed up yet · it also runs on every close".into(),
    }
}

/// 24310 → "24,310"
fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands() {
        assert_eq!(super::group_thousands(0), "0");
        assert_eq!(super::group_thousands(999), "999");
        assert_eq!(super::group_thousands(24310), "24,310");
        assert_eq!(super::group_thousands(1234567), "1,234,567");
    }
}
