//! Every command of the app in one list, with its name, its group and its
//! shortcuts. The keys, the Keys page in Settings and (later) the command
//! palette and the book menu are all made from this list, so a command has
//! one name everywhere and two commands never share a key.
//!
//! Shortcuts are of two kinds:
//! - `Space` + letters (the leader, as in Neovim), e.g. `Space l v`;
//! - `Ctrl` (+ `Shift`) + a key, e.g. `Ctrl+Shift+P`.
//!
//! Changed shortcuts are kept in `keys.txt` in the settings folder, one line
//! per changed command: `history = Space h, Ctrl+Shift+H` (`none` = no key).

use std::fs;

use eframe::egui;

use crate::stats::{config_dir, write_atomic};
use crate::vim::Action;

/// A command of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cmd {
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
    Settings,
    Quit,
}

pub struct Info {
    pub cmd: Cmd,
    /// Stable name in `keys.txt`.
    pub id: &'static str,
    /// Shown in Settings (and later in the palette and menus).
    pub name: &'static str,
    pub group: &'static str,
    /// Default shortcuts, written like in `keys.txt`.
    pub default: &'static [&'static str],
}

/// All commands, in the order Settings shows them.
pub const COMMANDS: &[Info] = &[
    Info { cmd: Cmd::Save, id: "save", name: "Save", group: "Writing", default: &["Space w", "Ctrl+S"] },
    Info { cmd: Cmd::Goal, id: "goal", name: "Daily goal", group: "Writing", default: &["Space g", "Ctrl+G"] },
    Info { cmd: Cmd::History, id: "history", name: "History of this file", group: "Writing", default: &["Space h", "Ctrl+Shift+H"] },
    Info { cmd: Cmd::ToggleTree, id: "tree", name: "Show or hide the tree", group: "Moving around", default: &["Space e", "Ctrl+E"] },
    Info { cmd: Cmd::FocusTree, id: "focus_tree", name: "Go to the tree", group: "Moving around", default: &["Ctrl+H"] },
    Info { cmd: Cmd::FocusText, id: "focus_text", name: "Go to the text", group: "Moving around", default: &["Ctrl+L"] },
    Info { cmd: Cmd::Plot, id: "plot", name: "Plot board", group: "Moving around", default: &["Space p", "Ctrl+Shift+B"] },
    Info { cmd: Cmd::Map, id: "map", name: "Map", group: "Moving around", default: &["Space m", "Ctrl+Shift+M"] },
    Info { cmd: Cmd::Compile, id: "pdf", name: "Build the PDF", group: "Book", default: &["Space l", "Space l l", "Ctrl+P"] },
    Info { cmd: Cmd::ViewPdf, id: "view_pdf", name: "Open the PDF", group: "Book", default: &["Space l v", "Ctrl+Shift+P"] },
    Info { cmd: Cmd::Backup, id: "backup", name: "Back up now", group: "Book", default: &["Space b", "Ctrl+Shift+S"] },
    Info { cmd: Cmd::OpenBook, id: "open_book", name: "Open another book", group: "Book", default: &["Space o", "Ctrl+O"] },
    Info { cmd: Cmd::Settings, id: "settings", name: "Settings", group: "App", default: &["Space s", "Ctrl+Comma"] },
    Info { cmd: Cmd::Quit, id: "quit", name: "Quit", group: "App", default: &["Space q", "Ctrl+Q"] },
];

pub fn info(cmd: Cmd) -> &'static Info {
    COMMANDS.iter().find(|i| i.cmd == cmd).expect("every command is in the list")
}

impl Cmd {
    pub fn action(self) -> Action {
        match self {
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
        }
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
    egui::Key::B, // bold (later); page up in Vim
    egui::Key::I, // italic (later)
    egui::Key::W, // delete a word while typing a name
    egui::Key::OpenBracket, // Escape
    egui::Key::Plus,
    egui::Key::Minus,
    egui::Key::Equals, // zoom
];

impl Binding {
    pub fn parse(text: &str) -> Option<Binding> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix("Space") {
            let letters: String = rest.split_whitespace().collect();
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
                let letters: Vec<String> = s.chars().map(String::from).collect();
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
            Binding::Leader(s) if s.contains(' ') => Some("a Space shortcut cannot contain a space".into()),
            _ => None,
        }
    }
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
        let mut out = String::from("# Vwriter shortcuts that differ from the defaults (also changed in Settings › Keys)\n");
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

    /// "Space h · Ctrl+Shift+H" (the first of each kind), or "".
    pub fn label(&self, cmd: Cmd) -> String {
        let list = self.bindings(cmd);
        let leader = list.iter().find(|b| matches!(b, Binding::Leader(_)));
        let ctrl = list.iter().find(|b| matches!(b, Binding::Ctrl { .. }));
        [leader, ctrl].into_iter().flatten().map(Binding::label).collect::<Vec<_>>().join(" · ")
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
        let want = Binding::Ctrl { key, shift };
        self.keys.iter().find(|(_, list)| list.contains(&want)).map(|(c, _)| *c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(k.leader("z"), LeaderMatch::None);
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
