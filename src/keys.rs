//! Every command of the app in one list, with its name, its group and its
//! shortcuts. The keys, the Keys page in Settings, the command palette, the
//! Space reminder (which-key) and the book menu are all made from this list,
//! so a command has one name everywhere and two commands never share a key.
//!
//! Shortcuts are of two kinds:
//! - `Space` + letters (the leader, as in Neovim), e.g. `Space l v`;
//! - `Ctrl` (+ `Shift`) + a key, e.g. `Ctrl+Shift+P`.
//!
//! Changed shortcuts are kept in `keys.txt` in the settings folder, one line
//! per changed command: `history = Space h, Ctrl+Shift+H` (`none` = no key).

use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui;

use crate::stats::{config_dir, write_atomic};
use crate::vim::Action;

/// A command of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmd {
    Find,
    Replace,
    Notes,
    NewScene,
    NewChapter,
    RenameItem,
    MoveUp,
    MoveDown,
    RevealItem,
    FolderIcon,
    DeleteItem,
    FullScreen,
    Bold,
    Italic,
    ToggleTree,
    FocusTree,
    FocusText,
    Save,
    Goal,
    History,
    Plot,
    Map,
    Compile,
    ViewPdf,
    Backup,
    OpenBook,
    ShowFolder,
    ExportProject,
    ImportProject,
    Settings,
    BackupSettings,
    KeysSettings,
    Palette,
    CheckUpdates,
    UiBigger,
    UiSmaller,
    UiNormal,
    Quit,
}

pub struct Info {
    pub cmd: Cmd,
    /// Stable name in `keys.txt`.
    pub id: &'static str,
    /// Shown in Settings (and later in the palette and menus).
    pub name: &'static str,
    pub group: &'static str,
    /// More words the palette finds it by ("export" finds "Build the PDF").
    pub words: &'static str,
    /// Default shortcuts, written like in `keys.txt`.
    pub default: &'static [&'static str],
}

/// All commands, in the order Settings shows them.
pub const COMMANDS: &[Info] = &[
    Info { cmd: Cmd::Find, id: "find", name: "Find in the book", group: "Writing", words: "search look for where word name", default: &["Space /", "Ctrl+Shift+F"] },
    Info { cmd: Cmd::Replace, id: "replace", name: "Find and replace", group: "Writing", words: "replace change rename substitute swap every word", default: &["Space r", "Ctrl+Shift+R"] },
    Info { cmd: Cmd::Notes, id: "notes", name: "Notes of this scene", group: "Writing", words: "notes to do todo tasks list checklist pin sticky remember", default: &["Space n", "Ctrl+N"] },
    Info { cmd: Cmd::Bold, id: "bold", name: "Bold", group: "Writing", words: "strong heavy emphasis format", default: &["Ctrl+B"] },
    Info { cmd: Cmd::Italic, id: "italic", name: "Italic", group: "Writing", words: "emphasis slanted cursive format kurziv", default: &["Ctrl+I"] },
    Info { cmd: Cmd::Save, id: "save", name: "Save", group: "Writing", words: "write", default: &["Space w", "Ctrl+S"] },
    Info { cmd: Cmd::Goal, id: "goal", name: "Daily goal", group: "Writing", words: "words target count", default: &["Space g", "Ctrl+G"] },
    Info { cmd: Cmd::History, id: "history", name: "History of this file", group: "Writing", words: "versions restore undo older scene", default: &["Space h", "Ctrl+Shift+H"] },
    Info { cmd: Cmd::FullScreen, id: "full_screen", name: "Full screen (F11)", group: "Moving around", words: "fullscreen zen focus distraction free window maximize", default: &["Space z"] },
    Info { cmd: Cmd::ToggleTree, id: "tree", name: "Show or hide the tree", group: "Moving around", words: "files chapters scenes sidebar explorer", default: &["Space e", "Ctrl+E"] },
    Info { cmd: Cmd::FocusTree, id: "focus_tree", name: "Go to the tree", group: "Moving around", words: "files sidebar", default: &["Ctrl+H"] },
    Info { cmd: Cmd::FocusText, id: "focus_text", name: "Go to the text", group: "Moving around", words: "editor writing", default: &["Ctrl+L"] },
    Info { cmd: Cmd::Plot, id: "plot", name: "Plot page", group: "Moving around", words: "plot lines threads grid cards outline story board", default: &["Space p", "Ctrl+Shift+B"] },
    Info { cmd: Cmd::Map, id: "map", name: "Map", group: "Moving around", words: "atlas world picture", default: &["Space m", "Ctrl+Shift+M"] },
    Info { cmd: Cmd::Compile, id: "pdf", name: "Build the PDF", group: "Book", words: "export compile print latex make", default: &["Space l", "Space l l", "Ctrl+P"] },
    Info { cmd: Cmd::ViewPdf, id: "view_pdf", name: "Open the PDF", group: "Book", words: "show view read export", default: &["Space l v", "Ctrl+Shift+P"] },
    Info { cmd: Cmd::Backup, id: "backup", name: "Back up now", group: "Book", words: "backup copy save sync safety", default: &["Space b", "Ctrl+Shift+S"] },
    Info { cmd: Cmd::OpenBook, id: "open_book", name: "Open another book", group: "Book", words: "books new create switch project folder", default: &["Space o", "Ctrl+O"] },
    Info { cmd: Cmd::NewScene, id: "new_scene", name: "New scene", group: "Book", words: "add create file write", default: &[] },
    Info { cmd: Cmd::NewChapter, id: "new_chapter", name: "New chapter", group: "Book", words: "add create folder part", default: &[] },
    Info { cmd: Cmd::RenameItem, id: "rename", name: "Rename", group: "Book", words: "name title change scene chapter", default: &[] },
    Info { cmd: Cmd::MoveUp, id: "move_up", name: "Move up", group: "Book", words: "order earlier reorder scene chapter", default: &[] },
    Info { cmd: Cmd::MoveDown, id: "move_down", name: "Move down", group: "Book", words: "order later reorder scene chapter", default: &[] },
    Info { cmd: Cmd::RevealItem, id: "show_in_folder", name: "Show in folder", group: "Book", words: "file manager explorer finder open location", default: &[] },
    Info { cmd: Cmd::FolderIcon, id: "folder_icon", name: "Change icon…", group: "Book", words: "icon folder picture symbol look", default: &[] },
    Info { cmd: Cmd::DeleteItem, id: "delete", name: "Delete…", group: "Book", words: "remove trash scene chapter", default: &[] },
    Info { cmd: Cmd::ExportProject, id: "export_project", name: "Export project (.zip)…", group: "Book", words: "zip archive share send copy move", default: &[] },
    Info { cmd: Cmd::ImportProject, id: "import_project", name: "Import project (.zip)…", group: "Book", words: "zip archive unpack open receive", default: &[] },
    Info { cmd: Cmd::ShowFolder, id: "show_folder", name: "Show the book folder", group: "Book", words: "files explorer finder open location", default: &[] },
    Info { cmd: Cmd::Settings, id: "settings", name: "Settings", group: "App", words: "preferences options theme font size spacing width", default: &["Space s", "Ctrl+Comma"] },
    Info { cmd: Cmd::BackupSettings, id: "backup_settings", name: "Backup settings", group: "App", words: "backup folder sync device name computer", default: &[] },
    Info { cmd: Cmd::KeysSettings, id: "keys_settings", name: "Keyboard shortcuts", group: "App", words: "keys keybindings hotkeys change", default: &[] },
    Info { cmd: Cmd::Palette, id: "palette", name: "Find a command", group: "App", words: "palette search commands", default: &["Space Space", "Ctrl+K"] },
    Info { cmd: Cmd::CheckUpdates, id: "update", name: "Check for updates", group: "App", words: "update new version upgrade", default: &[] },
    Info { cmd: Cmd::UiBigger, id: "ui_bigger", name: "Bigger interface", group: "App", words: "zoom in scale ui size larger magnify", default: &["Ctrl+=", "Ctrl+Plus"] },
    Info { cmd: Cmd::UiSmaller, id: "ui_smaller", name: "Smaller interface", group: "App", words: "zoom out scale ui size", default: &["Ctrl+-"] },
    Info { cmd: Cmd::UiNormal, id: "ui_normal", name: "Interface back to 100%", group: "App", words: "zoom reset scale ui size normal", default: &["Ctrl+0"] },
    Info { cmd: Cmd::Quit, id: "quit", name: "Quit", group: "App", words: "exit close", default: &["Space q", "Ctrl+Q"] },
];

/// The book menu (a click on the book's title): the rare things, and the
/// same names as everywhere else. `None` is a line between groups.
pub const MENU: &[Option<Cmd>] = &[
    Some(Cmd::OpenBook),
    Some(Cmd::ShowFolder),
    None,
    Some(Cmd::ExportProject),
    Some(Cmd::ImportProject),
    None,
    Some(Cmd::Compile),
    Some(Cmd::ViewPdf),
    None,
    Some(Cmd::History),
    Some(Cmd::Backup),
    None,
    Some(Cmd::Settings),
    Some(Cmd::KeysSettings),
    Some(Cmd::CheckUpdates),
];

/// The tree's own key for a command (shown in the right-click menu).
pub fn tree_key(cmd: Cmd) -> Option<&'static str> {
    Some(match cmd {
        Cmd::NewScene | Cmd::NewChapter => "a",
        Cmd::RenameItem => "r",
        Cmd::MoveUp => "K",
        Cmd::MoveDown => "J",
        Cmd::DeleteItem => "d",
        _ => return None,
    })
}

pub fn info(cmd: Cmd) -> &'static Info {
    COMMANDS.iter().find(|i| i.cmd == cmd).expect("every command is in the list")
}

impl Cmd {
    /// The editor's action for this command, when it is one of those (the
    /// others are done by the app itself).
    pub fn action(self) -> Option<Action> {
        Some(match self {
            Cmd::ToggleTree => Action::ToggleTree,
            Cmd::FocusTree => Action::FocusTree,
            Cmd::FocusText => Action::FocusText,
            Cmd::Save => Action::Save,
            Cmd::Goal => Action::EditGoal,
            Cmd::History => Action::History,
            Cmd::Plot => Action::PlotBoard,
            Cmd::Map => Action::Map,
            Cmd::Compile => Action::Compile,
            Cmd::ViewPdf => Action::ViewPdf,
            Cmd::Backup => Action::Backup,
            Cmd::OpenBook => Action::OpenBook,
            Cmd::Settings => Action::Settings,
            Cmd::Quit => Action::Quit,
            Cmd::Find | Cmd::Replace | Cmd::Notes => return None,
            Cmd::NewScene | Cmd::NewChapter | Cmd::RenameItem | Cmd::MoveUp | Cmd::MoveDown | Cmd::RevealItem | Cmd::DeleteItem | Cmd::FolderIcon => return None,
            Cmd::FullScreen | Cmd::Bold | Cmd::Italic | Cmd::ShowFolder | Cmd::ExportProject | Cmd::ImportProject | Cmd::BackupSettings | Cmd::KeysSettings | Cmd::Palette | Cmd::CheckUpdates => return None,
            Cmd::UiBigger | Cmd::UiSmaller | Cmd::UiNormal => return None,
        })
    }
}

/// One shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Binding {
    /// The letters typed after Space.
    Leader(String),
    Ctrl { key: egui::Key, shift: bool },
}

/// Ctrl keys the app or the text already uses; they cannot be given away.
const RESERVED: &[egui::Key] = &[
    egui::Key::A, // select all
    egui::Key::C, // copy
    egui::Key::X, // cut
    egui::Key::V, // paste
    egui::Key::Z, // undo (Standard typing, later)
    egui::Key::Y, // redo (Standard typing, later)
    egui::Key::R, // redo (Vim)
    egui::Key::D, // half page down
    egui::Key::U, // half page up
    egui::Key::F, // page down
    egui::Key::W, // delete a word while typing a name
    egui::Key::OpenBracket, // Escape
];

impl Binding {
    pub fn parse(text: &str) -> Option<Binding> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("Space") {
            // "Space Space" is Space pressed twice
            let letters: String = rest.split_whitespace().map(|w| if w == "Space" { " " } else { w }).collect();
            let ok = !letters.is_empty() && letters.chars().all(|c| !c.is_control());
            return ok.then_some(Binding::Leader(letters));
        }
        let rest = text.strip_prefix("Ctrl+")?;
        let (shift, name) = match rest.strip_prefix("Shift+") {
            Some(n) => (true, n),
            None => (false, rest),
        };
        let key = egui::Key::from_name(name)?;
        Some(Binding::Ctrl { key, shift })
    }

    /// "Space l v", "Ctrl+Shift+P", "Ctrl+,".
    pub fn label(&self) -> String {
        match self {
            Binding::Leader(s) => {
                let letters: Vec<String> = s.chars().map(|c| if c == ' ' { "Space".into() } else { c.to_string() }).collect();
                format!("Space {}", letters.join(" "))
            }
            Binding::Ctrl { key, shift } => format!("Ctrl+{}{}", if *shift { "Shift+" } else { "" }, key.symbol_or_name()),
        }
    }

    /// Written in `keys.txt` (names, not symbols, so "," never splits a line).
    fn to_text(&self) -> String {
        match self {
            Binding::Leader(_) => self.label(),
            Binding::Ctrl { key, shift } => format!("Ctrl+{}{}", if *shift { "Shift+" } else { "" }, key.name()),
        }
    }

    /// Why this key cannot be used, if it cannot.
    pub fn refused(&self) -> Option<String> {
        match self {
            Binding::Ctrl { key, shift: false } if RESERVED.contains(key) => {
                Some(format!("{} is already used for writing; choose another key", self.label()))
            }
            Binding::Leader(s) if s.contains(' ') && s != " " => Some("a Space shortcut cannot contain a space".into()),
            _ => None,
        }
    }
}

/// Standard typing shows the Ctrl shortcuts first (Space is a space in the
/// text there); Vim shows the Space ones first.
static CTRL_FIRST: AtomicBool = AtomicBool::new(false);

pub fn set_ctrl_first(yes: bool) {
    CTRL_FIRST.store(yes, Ordering::Relaxed);
}

fn ctrl_first() -> bool {
    CTRL_FIRST.load(Ordering::Relaxed)
}

/// What the letters typed after Space mean so far.
#[derive(Debug, PartialEq)]
pub enum LeaderMatch {
    /// Nothing starts like this.
    None,
    /// Some shortcuts start like this; keep typing.
    Prefix,
    /// This is a whole shortcut. `longer` = another one starts with it too
    /// (like `Space l` and `Space l v`), so wait a moment for one more key.
    Exact { cmd: Cmd, longer: bool },
}

/// The shortcuts in use: the defaults with your changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Keymap {
    keys: Vec<(Cmd, Vec<Binding>)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Keymap { keys: COMMANDS.iter().map(|i| (i.cmd, defaults(i))).collect() }
    }
}

fn defaults(i: &Info) -> Vec<Binding> {
    i.default.iter().filter_map(|t| Binding::parse(t)).collect()
}

impl Keymap {
    pub fn load() -> Keymap {
        let text = fs::read_to_string(config_dir().join("keys.txt")).unwrap_or_default();
        Keymap::parse(&text)
    }

    pub fn parse(text: &str) -> Keymap {
        let mut map = Keymap::default();
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            let Some((id, value)) = line.split_once('=') else { continue };
            let Some(info) = COMMANDS.iter().find(|i| i.id == id.trim()) else { continue };
            let value = value.trim();
            let list: Vec<Binding> =
                if value == "none" { Vec::new() } else { value.split(',').filter_map(Binding::parse).collect() };
            map.set_all(info.cmd, list);
        }
        map
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from("# PipeTales shortcuts that differ from the defaults (also changed in Settings › Keys)\n");
        for (cmd, list) in &self.keys {
            let i = info(*cmd);
            if *list != defaults(i) {
                let value = if list.is_empty() { "none".to_string() } else { list.iter().map(Binding::to_text).collect::<Vec<_>>().join(", ") };
                out.push_str(&format!("{} = {value}\n", i.id));
            }
        }
        out
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = fs::create_dir_all(&dir);
        let _ = write_atomic(&dir.join("keys.txt"), self.to_text().as_bytes());
    }

    pub fn bindings(&self, cmd: Cmd) -> &[Binding] {
        self.keys.iter().find(|(c, _)| *c == cmd).map(|(_, l)| l.as_slice()).unwrap_or(&[])
    }

    /// "Space h · Ctrl+Shift+H" (the first of each kind), or "". With
    /// Standard typing the Ctrl key comes first ("Ctrl+Shift+H · Space h").
    pub fn label(&self, cmd: Cmd) -> String {
        let list = self.bindings(cmd);
        let leader = list.iter().find(|b| matches!(b, Binding::Leader(_)));
        let ctrl = list.iter().find(|b| matches!(b, Binding::Ctrl { .. }));
        let both = if ctrl_first() { [ctrl, leader] } else { [leader, ctrl] };
        both.into_iter().flatten().map(Binding::label).collect::<Vec<_>>().join(" · ")
    }

    /// All shortcuts of a command, in the order they are shown.
    pub fn shown(&self, cmd: Cmd) -> Vec<&Binding> {
        let mut list: Vec<&Binding> = self.bindings(cmd).iter().collect();
        if ctrl_first() {
            list.sort_by_key(|b| matches!(b, Binding::Leader(_)));
        }
        list
    }

    fn set_all(&mut self, cmd: Cmd, list: Vec<Binding>) {
        for b in &list {
            self.take_away(b, cmd);
        }
        if let Some(entry) = self.keys.iter_mut().find(|(c, _)| *c == cmd) {
            entry.1 = list;
        }
    }

    /// Removes `b` from every command but `keep`; returns the one that had it.
    fn take_away(&mut self, b: &Binding, keep: Cmd) -> Option<Cmd> {
        let mut lost = None;
        for (cmd, list) in self.keys.iter_mut().filter(|(c, _)| *c != keep) {
            let before = list.len();
            list.retain(|x| x != b);
            if list.len() != before {
                lost = Some(*cmd);
            }
        }
        lost
    }

    /// Gives `cmd` the shortcut `b`, in place of its others of the same kind
    /// (Space or Ctrl). Returns the command that had `b` before, if any.
    pub fn assign(&mut self, cmd: Cmd, b: Binding) -> Result<Option<Cmd>, String> {
        if let Some(why) = b.refused() {
            return Err(why);
        }
        let lost = self.take_away(&b, cmd);
        if let Some(entry) = self.keys.iter_mut().find(|(c, _)| *c == cmd) {
            let leader = matches!(b, Binding::Leader(_));
            entry.1.retain(|x| matches!(x, Binding::Leader(_)) != leader);
            entry.1.push(b);
            entry.1.sort_by_key(|x| matches!(x, Binding::Ctrl { .. }));
        }
        Ok(lost)
    }

    /// No shortcut for `cmd`.
    pub fn clear(&mut self, cmd: Cmd) {
        self.set_all(cmd, Vec::new());
    }

    /// Back to the default shortcuts of `cmd` (taking them from others).
    pub fn reset(&mut self, cmd: Cmd) {
        self.set_all(cmd, defaults(info(cmd)));
    }

    pub fn leader(&self, typed: &str) -> LeaderMatch {
        let mut exact = None;
        let mut longer = false;
        for (cmd, list) in &self.keys {
            for b in list {
                if let Binding::Leader(s) = b {
                    if s == typed {
                        exact = Some(*cmd);
                    } else if s.starts_with(typed) {
                        longer = true;
                    }
                }
            }
        }
        match exact {
            Some(cmd) => LeaderMatch::Exact { cmd, longer },
            None if longer => LeaderMatch::Prefix,
            None => LeaderMatch::None,
        }
    }

    pub fn ctrl(&self, key: egui::Key, shift: bool) -> Option<Cmd> {
        // "+" needs Shift on many keyboards: it is the same key either way
        let shift = shift && key != egui::Key::Plus;
        let want = Binding::Ctrl { key, shift };
        self.keys.iter().find(|(_, list)| list.contains(&want)).map(|(c, _)| *c)
    }

    /// For the Space reminder: the keys that may come after `typed`, each
    /// with the command it runs (if it is a whole shortcut) and whether
    /// longer shortcuts go on from it.
    pub fn next_keys(&self, typed: &str) -> Vec<Next> {
        let mut out: Vec<Next> = Vec::new();
        for (cmd, list) in &self.keys {
            for b in list {
                let Binding::Leader(s) = b else { continue };
                let Some(rest) = s.strip_prefix(typed) else { continue };
                let mut chars = rest.chars();
                let Some(key) = chars.next() else { continue };
                let whole = chars.next().is_none();
                let i = match out.iter().position(|n| n.key == key) {
                    Some(i) => i,
                    None => {
                        out.push(Next { key, cmd: None, more: false });
                        out.len() - 1
                    }
                };
                if whole {
                    out[i].cmd = Some(*cmd);
                } else {
                    out[i].more = true;
                }
            }
        }
        out.sort_by_key(|n| (n.key != ' ', n.key.to_ascii_lowercase(), n.key));
        out
    }
}

/// One key in the Space reminder.
#[derive(Debug, PartialEq)]
pub struct Next {
    pub key: char,
    pub cmd: Option<Cmd>,
    /// Longer shortcuts start with this key.
    pub more: bool,
}

/// The commands that match what was typed in the palette, best first.
/// Words of the name count most, then the extra words ("export"), then
/// letters in order ("bpdf" finds "Build the PDF").
pub fn find(query: &str) -> Vec<Cmd> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return COMMANDS.iter().map(|i| i.cmd).collect();
    }
    let mut found: Vec<(u8, usize, Cmd)> = Vec::new();
    for (n, i) in COMMANDS.iter().enumerate() {
        let name = i.name.to_lowercase();
        let mut words = name.split_whitespace().chain(i.words.split_whitespace());
        let score = if name.starts_with(&q) {
            0
        } else if name.split_whitespace().any(|w| w.starts_with(&q)) {
            1
        } else if q.split_whitespace().all(|w| words.clone().any(|x| x.starts_with(w))) {
            2
        } else if words.any(|x| x.contains(&q)) {
            3
        } else if in_order(&q, &name) {
            4
        } else {
            continue;
        };
        found.push((score, n, i.cmd));
    }
    found.sort_by_key(|&(score, n, _)| (score, n));
    found.into_iter().map(|(_, _, c)| c).collect()
}

/// All letters of `q` appear in `text` in the same order (spaces ignored).
fn in_order(q: &str, text: &str) -> bool {
    let mut it = text.chars();
    q.chars().filter(|c| *c != ' ').all(|c| it.any(|t| t == c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_finds_commands_by_name_and_by_meaning() {
        assert_eq!(find("").len(), COMMANDS.len());
        let back = find("back");
        assert_eq!(&back[..2], &[Cmd::Backup, Cmd::BackupSettings]);
        assert_eq!(find("export")[..3], [Cmd::ExportProject, Cmd::Compile, Cmd::ViewPdf]);
        assert_eq!(find("zip")[..2], [Cmd::ExportProject, Cmd::ImportProject]);
        assert_eq!(find("open pdf")[0], Cmd::ViewPdf);
        assert_eq!(find("PDF")[0], Cmd::Compile);
        assert_eq!(find("keys")[0], Cmd::KeysSettings);
        assert_eq!(find("bpdf"), vec![Cmd::Compile]);
        assert!(find("zzzz").is_empty());
        // every command in the menu has a name, and nothing is there twice
        let menu: Vec<Cmd> = MENU.iter().flatten().copied().collect();
        for (i, c) in menu.iter().enumerate() {
            assert!(!menu[i + 1..].contains(c));
            assert!(!info(*c).name.is_empty());
        }
    }

    #[test]
    fn space_reminder_and_space_space() {
        let k = Keymap::default();
        let next = k.next_keys("");
        assert_eq!(next[0], Next { key: ' ', cmd: Some(Cmd::Palette), more: false }, "Space Space first");
        let l = next.iter().find(|n| n.key == 'l').unwrap();
        assert_eq!((l.cmd, l.more), (Some(Cmd::Compile), true));
        let after_l = k.next_keys("l");
        assert_eq!(after_l.iter().map(|n| (n.key, n.cmd)).collect::<Vec<_>>(), vec![('l', Some(Cmd::Compile)), ('v', Some(Cmd::ViewPdf))]);
        assert_eq!(k.leader(" "), LeaderMatch::Exact { cmd: Cmd::Palette, longer: false });
        assert_eq!(Binding::parse("Space Space"), Some(Binding::Leader(" ".into())));
        assert_eq!(Binding::Leader(" ".into()).label(), "Space Space");
        assert_eq!(Binding::Leader(" ".into()).refused(), None);
        assert!(Binding::Leader("a b".into()).refused().is_some());
    }

    #[test]
    fn defaults_never_share_a_key() {
        let mut seen: Vec<Binding> = Vec::new();
        for i in COMMANDS {
            for b in defaults(i) {
                assert!(!seen.contains(&b), "{} is used twice", b.label());
                assert!(b.refused().is_none(), "{} is reserved", b.label());
                seen.push(b);
            }
            assert_eq!(defaults(i).len(), i.default.len(), "{}: a default does not parse", i.id);
        }
        // every command is listed once
        for i in COMMANDS {
            assert_eq!(COMMANDS.iter().filter(|j| j.cmd == i.cmd || j.id == i.id).count(), 1);
        }
    }

    #[test]
    fn space_shortcuts() {
        let k = Keymap::default();
        assert_eq!(k.leader("e"), LeaderMatch::Exact { cmd: Cmd::ToggleTree, longer: false });
        assert_eq!(k.leader("l"), LeaderMatch::Exact { cmd: Cmd::Compile, longer: true });
        assert_eq!(k.leader("lv"), LeaderMatch::Exact { cmd: Cmd::ViewPdf, longer: false });
        assert_eq!(k.leader("ll"), LeaderMatch::Exact { cmd: Cmd::Compile, longer: false });
        assert_eq!(k.leader("y"), LeaderMatch::None);
        assert_eq!(k.leader("z"), LeaderMatch::Exact { cmd: Cmd::FullScreen, longer: false });
        assert_eq!(k.ctrl(egui::Key::P, true), Some(Cmd::ViewPdf));
        assert_eq!(k.ctrl(egui::Key::Comma, false), Some(Cmd::Settings));
        assert_eq!(k.label(Cmd::Settings), "Space s · Ctrl+,");
        assert_eq!(k.label(Cmd::Compile), "Space l · Ctrl+P");
    }

    #[test]
    fn changing_a_key_takes_it_from_the_other_command() {
        let mut k = Keymap::default();
        let lost = k.assign(Cmd::History, Binding::parse("Space e").unwrap()).unwrap();
        assert_eq!(lost, Some(Cmd::ToggleTree));
        assert_eq!(k.leader("e"), LeaderMatch::Exact { cmd: Cmd::History, longer: false });
        assert_eq!(k.leader("h"), LeaderMatch::None, "the old Space h is gone");
        assert_eq!(k.label(Cmd::ToggleTree), "Ctrl+E");
        assert!(k.assign(Cmd::Map, Binding::parse("Ctrl+V").unwrap()).is_err(), "paste stays paste");
        assert!(k.assign(Cmd::Map, Binding::parse("Ctrl+Shift+V").unwrap()).is_ok());
        // saved and read back
        let text = k.to_text();
        assert!(text.contains("history = Space e, Ctrl+Shift+H"), "{text}");
        assert!(text.contains("tree = Ctrl+E"), "{text}");
        assert_eq!(Keymap::parse(&text), k);
        // reset gives the defaults back
        k.reset(Cmd::ToggleTree);
        k.reset(Cmd::History);
        k.reset(Cmd::Map);
        assert_eq!(k, Keymap::default());
        assert_eq!(k.to_text().lines().count(), 1, "only the comment");
        k.clear(Cmd::Quit);
        assert_eq!(Keymap::parse(&k.to_text()).label(Cmd::Quit), "");
    }

    #[test]
    fn reading_keys_files() {
        let k = Keymap::parse("# x\nsettings = Ctrl+Shift+Comma\nnope = Space z\nmap = Space x x, garbage\n");
        assert_eq!(k.ctrl(egui::Key::Comma, true), Some(Cmd::Settings));
        assert_eq!(k.leader("xx"), LeaderMatch::Exact { cmd: Cmd::Map, longer: false });
        assert_eq!(k.leader("m"), LeaderMatch::None);
        assert_eq!(Binding::parse("Ctrl+Shift+P").unwrap().label(), "Ctrl+Shift+P");
        assert_eq!(Binding::parse("Space l v").unwrap(), Binding::Leader("lv".into()));
        assert_eq!(Binding::parse("Ctrl+"), None);
    }
}
