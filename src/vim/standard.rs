//! Standard typing (Settings › Keys › Typing: Standard), for people who do
//! not use Vim: it works like Word or Typora. You type at once (no modes),
//! arrows move, Shift+arrows select, Ctrl+arrows jump a word, typing over a
//! selection replaces it, Ctrl+Z / Ctrl+Y undo and redo, Ctrl+F finds.
//! Space is a space here; the app's shortcuts are the Ctrl ones.
//!
//! It uses the same text, undo and search as the Vim keys, so both ways of
//! typing always behave the same on the file.

use super::{Action, Key, KeyPress, Mode, Rows, Vim, order};
use crate::buffer::{Buffer, Pos};

/// The kind of the last change, so one undo step is one word typed or one
/// run of deleting (not one letter, not the whole afternoon).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edit {
    Typing,
    Deleting,
}

impl Vim {
    /// The selected part as `[start, end)`, when something is selected.
    pub(super) fn std_selection(&self, buf: &Buffer) -> Option<(Pos, Pos)> {
        let anchor = self.sel?;
        (anchor != buf.cursor).then(|| order(anchor, buf.cursor))
    }

    /// Starts a new undo step when the kind of change changes, after the
    /// cursor moved, or when a new word starts.
    fn begin(&mut self, buf: &mut Buffer, kind: Edit, word_start: bool) {
        if self.edit != Some(kind) || word_start || self.std_selection(buf).is_some() {
            buf.checkpoint();
        }
        self.edit = Some(kind);
    }

    /// Deletes the selection, if there is one; true when it did.
    fn delete_selection(&mut self, buf: &mut Buffer) -> bool {
        let Some((a, b)) = self.std_selection(buf) else {
            self.sel = None;
            return false;
        };
        buf.delete_range(a, b);
        buf.cursor = a;
        self.sel = None;
        true
    }

    pub(super) fn standard_key(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress, actions: &mut Vec<Action>) {
        // finding (Ctrl+F) uses the search line; afterwards, typing again
        if self.mode == Mode::Command {
            self.command_key(buf, k, actions);
            if self.mode != Mode::Command {
                self.mode = Mode::Insert;
                buf.cursor = buf.clamp(buf.cursor, true);
            }
            return;
        }
        self.mode = Mode::Insert;
        let moving = matches!(k.key, Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End | Key::PageUp | Key::PageDown);
        if moving {
            return self.std_move(buf, rows, k);
        }
        if k.ctrl {
            match k.key {
                Key::Char('z') if !k.shift => return self.std_undo(buf, false),
                Key::Char('y') | Key::Char('z') => return self.std_undo(buf, true),
                Key::Char('f') => {
                    self.sel = None;
                    self.edit = None;
                    self.mode = Mode::Command;
                    self.cmd_prefix = '/';
                    self.cmdline.clear();
                    return;
                }
                Key::Char('w') | Key::Char('u') | Key::Char('h') | Key::Backspace | Key::Delete => {
                    self.begin(buf, Edit::Deleting, false);
                    if !self.delete_selection(buf) {
                        self.insert_key(buf, rows, KeyPress::new(k.key, true, false));
                    }
                }
                Key::Char('j') | Key::Char('m') => {
                    self.begin(buf, Edit::Typing, true);
                    self.delete_selection(buf);
                    buf.cursor = buf.insert_text(buf.cursor, "\n");
                }
                _ => {}
            }
            return;
        }
        match k.key {
            Key::Esc => {
                self.sel = None;
                self.edit = None;
            }
            Key::Char(c) => {
                // a space after a word starts a new undo step (" pred"), as
                // in other writing apps
                let before = buf.prev_pos(buf.cursor).and_then(|p| buf.char_at(p));
                let word_start = c.is_whitespace() && !before.is_some_and(char::is_whitespace);
                self.begin(buf, Edit::Typing, word_start);
                self.delete_selection(buf);
                self.insert_key(buf, rows, KeyPress::ch(c));
            }
            Key::Enter => {
                self.begin(buf, Edit::Typing, true);
                self.delete_selection(buf);
                buf.cursor = buf.insert_text(buf.cursor, "\n");
            }
            Key::Backspace | Key::Delete => {
                self.begin(buf, Edit::Deleting, false);
                if !self.delete_selection(buf) {
                    self.insert_key(buf, rows, KeyPress::plain(k.key));
                }
            }
            _ => {}
        }
        self.want_x = None;
    }

    fn std_move(&mut self, buf: &mut Buffer, rows: &mut dyn Rows, k: KeyPress) {
        self.edit = None;
        if k.shift {
            if self.sel.is_none() {
                self.sel = Some(buf.cursor);
            }
        } else if let Some((a, b)) = self.std_selection(buf) {
            self.sel = None;
            // ← and → first go to that end of the selection
            if !k.ctrl && matches!(k.key, Key::Left | Key::Right) {
                buf.cursor = if k.key == Key::Left { a } else { b };
                return;
            }
        } else {
            self.sel = None;
        }
        // the moves themselves are those of typing in Vim's Insert mode
        self.insert_key(buf, rows, KeyPress::new(k.key, k.ctrl, false));
    }

    fn std_undo(&mut self, buf: &mut Buffer, redo: bool) {
        self.sel = None;
        self.edit = None;
        if redo { buf.redo() } else { buf.undo() };
        buf.cursor = buf.clamp(buf.cursor, true);
    }

    /// Text pasted or put in Standard typing: it replaces the selection.
    pub(super) fn std_paste(&mut self, buf: &mut Buffer, text: &str) {
        buf.checkpoint();
        self.delete_selection(buf);
        buf.cursor = buf.insert_text(buf.cursor, text);
        self.edit = None;
    }

    /// Copy (and cut) of the selection in Standard typing.
    pub(super) fn std_copy(&mut self, buf: &mut Buffer, cut: bool, actions: &mut Vec<Action>) {
        let Some((a, b)) = self.std_selection(buf) else { return };
        actions.push(Action::Yank(buf.text_range(a, b)));
        if cut {
            buf.checkpoint();
            self.delete_selection(buf);
            self.edit = None;
        }
    }
}
