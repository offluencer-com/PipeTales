//! The Settings page (`Space s`, `Ctrl+,` or the settings button under the
//! tree), in three parts:
//!
//! - **Page**: theme, font, font size, line spacing, text width, with a
//!   preview of your text;
//! - **Backup & Sync**: the backup folder (chosen in the system's folder
//!   window), "Back up now" and this computer's name;
//! - **Keys**: every shortcut, and changing it.
//!
//! Everything works with the mouse. Keys: `j`/`k` choose a row, `h`/`l`
//! change a value, `Enter` opens or presses, `r` resets the row, `Tab` (or
//! `1` `2` `3`) goes to the next part, `Esc` goes back to the text. Space is
//! never a setting key: `Space e`, `Space s`… work here as everywhere.

use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, text::LayoutJob, vec2};

use crate::input::{InputResult, LineInput};
use crate::keys::{self, Binding, COMMANDS, Cmd, Keymap};
use crate::settings::{self, Choice, Redo};
use crate::stats::{self, Config};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Section {
    Page,
    Backup,
    Keys,
}

const SECTIONS: [(Section, &str); 3] = [(Section::Page, "Page"), (Section::Backup, "Backup & Sync"), (Section::Keys, "Keys")];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Choice(Choice),
    ResetPage,
    BackupFolder,
    BackupNow,
    Device,
    /// A command, by its place in `keys::COMMANDS`.
    Key(usize),
    ResetKeys,
}

fn rows(section: Section) -> Vec<Row> {
    match section {
        Section::Page => {
            let mut v: Vec<Row> = [Choice::Theme, Choice::Font, Choice::Size, Choice::Spacing, Choice::Width].map(Row::Choice).into();
            v.push(Row::ResetPage);
            v
        }
        Section::Backup => vec![Row::BackupFolder, Row::BackupNow, Row::Device],
        Section::Keys => {
            let mut v: Vec<Row> = (0..COMMANDS.len()).map(Row::Key).collect();
            v.push(Row::ResetKeys);
            v
        }
    }
}

/// What the app must do after a key or click.
#[derive(Debug, PartialEq)]
pub enum SettingsEvent {
    Close,
    /// A setting changed and was saved.
    Saved(Redo),
    Message(String),
    /// Open the system's folder window for the backup folder.
    ChooseBackupFolder,
    BackupNow,
    /// The shortcuts changed (already saved).
    KeysChanged,
}

/// Something clickable from the last frame.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Back,
    Section(Section),
    /// A row; `step` -1 / +1 for the ‹ › arrows, 0 for the row itself.
    Row(usize, i32),
    /// The "Choose…" button of the backup folder.
    Choose,
    /// The typing field of a row.
    Field(usize),
}

/// Typing a new shortcut: `None` = waiting for the first key,
/// `Some(letters)` = Space was pressed, these letters came after it.
struct Capture {
    cmd: Cmd,
    letters: Option<String>,
}

pub struct SettingsPage {
    pub section: Section,
    selected: usize,
    /// Typing in a row's field (device name, backup folder path).
    edit: Option<(Row, LineInput)>,
    capture: Option<Capture>,
    scroll: f32,
    hits: Vec<(Rect, Hit)>,
    content: Rect,
}

const ROW_H: f32 = 42.0;
const FONT: f32 = 15.0;

impl SettingsPage {
    pub fn new(section: Section) -> Self {
        SettingsPage {
            section,
            selected: 0,
            edit: None,
            capture: None,
            scroll: 0.0,
            hits: Vec::new(),
            content: Rect::NOTHING,
        }
    }

    /// True when Space would start a shortcut (nothing is being typed).
    pub fn is_idle(&self) -> bool {
        self.edit.is_none() && self.capture.is_none()
    }

    /// True while a new shortcut is being pressed (Ctrl keys come here).
    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Typing the backup folder by hand (when the folder window cannot open).
    pub fn type_backup_folder(&mut self, config: &Config) {
        self.go(Section::Backup);
        self.selected = 0;
        self.start_edit(Row::BackupFolder, config);
    }

    pub fn paste(&mut self, text: &str) {
        if let Some((_, input)) = self.edit.as_mut() {
            input.paste(text.lines().next().unwrap_or_default());
        }
    }

    pub fn scroll_by(&mut self, dy: f32) {
        self.scroll = (self.scroll + dy).max(0.0);
    }

    fn go(&mut self, section: Section) {
        if self.section != section {
            self.section = section;
            self.selected = 0;
            self.scroll = 0.0;
        }
        self.edit = None;
        self.capture = None;
    }

    fn row(&self) -> Option<Row> {
        rows(self.section).get(self.selected).copied()
    }

    fn start_edit(&mut self, row: Row, config: &Config) {
        let text = match row {
            Row::Device => config.device.clone(),
            Row::BackupFolder => config.backup.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            _ => return,
        };
        self.edit = Some((row, LineInput::new("", &text)));
    }

    // ------------------------------------------------------------------
    // Keys
    // ------------------------------------------------------------------

    pub fn handle_key(&mut self, k: KeyPress, config: &mut Config, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        if self.edit.is_some() {
            return self.edit_key(k, config);
        }
        if self.capture.is_some() {
            return self.capture_key(k, keymap);
        }
        if k.ctrl {
            return Vec::new();
        }
        let n = rows(self.section).len();
        match k.key {
            Key::Esc | Key::Char('q') => return vec![SettingsEvent::Close],
            Key::Char('j') | Key::Down => self.selected = (self.selected + 1).min(n - 1),
            Key::Char('k') | Key::Up => self.selected = self.selected.saturating_sub(1),
            Key::Char('g') | Key::Home => self.selected = 0,
            Key::Char('G') | Key::End => self.selected = n - 1,
            Key::Tab => {
                let i = SECTIONS.iter().position(|(s, _)| *s == self.section).unwrap_or(0);
                self.go(SECTIONS[(i + 1) % SECTIONS.len()].0);
            }
            Key::Char(c @ '1'..='3') => self.go(SECTIONS[c as usize - '1' as usize].0),
            Key::Char('h') | Key::Left => return self.press(-1, config, keymap),
            Key::Char('l') | Key::Right => return self.press(1, config, keymap),
            Key::Enter => return self.press(0, config, keymap),
            Key::Char('r') => return self.reset_row(config, keymap),
            Key::Char('x') | Key::Delete | Key::Backspace => return self.clear_row(config, keymap),
            _ => {}
        }
        Vec::new()
    }

    /// Enter (`step` 0) or ‹ › (`step` -1 / +1) on the selected row.
    fn press(&mut self, step: i32, config: &mut Config, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        let Some(row) = self.row() else { return Vec::new() };
        match row {
            Row::Choice(c) => settings::step(c, if step == 0 { 1 } else { step }, config).map(SettingsEvent::Saved).into_iter().collect(),
            _ if step != 0 => Vec::new(),
            Row::ResetPage => settings::reset_page(config).map(SettingsEvent::Saved).into_iter().collect(),
            Row::BackupFolder => vec![SettingsEvent::ChooseBackupFolder],
            Row::BackupNow => vec![SettingsEvent::BackupNow],
            Row::Device => {
                self.start_edit(row, config);
                Vec::new()
            }
            Row::Key(i) => {
                self.capture = Some(Capture { cmd: COMMANDS[i].cmd, letters: None });
                Vec::new()
            }
            Row::ResetKeys => {
                *keymap = Keymap::default();
                keymap.save();
                vec![SettingsEvent::KeysChanged, SettingsEvent::Message("all shortcuts are back to the defaults".into())]
            }
        }
    }

    fn reset_row(&mut self, config: &mut Config, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        match self.row() {
            Some(Row::Choice(c)) => settings::step(c, 0, config).map(SettingsEvent::Saved).into_iter().collect(),
            Some(Row::Device) => settings::set_device("", config).map(SettingsEvent::Saved).into_iter().collect(),
            Some(Row::Key(i)) => {
                keymap.reset(COMMANDS[i].cmd);
                keymap.save();
                vec![SettingsEvent::KeysChanged]
            }
            _ => Vec::new(),
        }
    }

    fn clear_row(&mut self, config: &mut Config, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        match self.row() {
            Some(Row::BackupFolder) if config.backup.is_some() => match settings::set_backup_folder(None, config) {
                Ok(_) => vec![SettingsEvent::Message("backup is off".into())],
                Err(e) => vec![SettingsEvent::Message(e)],
            },
            Some(Row::Key(i)) => {
                keymap.clear(COMMANDS[i].cmd);
                keymap.save();
                vec![SettingsEvent::KeysChanged]
            }
            _ => Vec::new(),
        }
    }

    fn edit_key(&mut self, k: KeyPress, config: &mut Config) -> Vec<SettingsEvent> {
        let Some((row, input)) = self.edit.as_mut() else { return Vec::new() };
        let row = *row;
        match input.handle(k) {
            InputResult::Pending => Vec::new(),
            InputResult::Cancel => {
                self.edit = None;
                Vec::new()
            }
            InputResult::Done(text) => {
                self.edit = None;
                match row {
                    Row::Device => settings::set_device(&text, config).map(SettingsEvent::Saved).into_iter().collect(),
                    Row::BackupFolder => {
                        let folder = (!text.trim().is_empty()).then(|| stats::expand_home(&text));
                        match settings::set_backup_folder(folder, config) {
                            Ok(r) => r.map(SettingsEvent::Saved).into_iter().collect(),
                            Err(e) => vec![SettingsEvent::Message(e)],
                        }
                    }
                    _ => Vec::new(),
                }
            }
        }
    }

    fn capture_key(&mut self, k: KeyPress, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        let Some(cap) = self.capture.as_mut() else { return Vec::new() };
        let cmd = cap.cmd;
        match (k.key, cap.letters.as_mut()) {
            (Key::Esc, _) => self.capture = None,
            (Key::Char(' '), None) => cap.letters = Some(String::new()),
            (Key::Backspace, Some(l)) => {
                l.pop();
            }
            (Key::Enter, Some(l)) if !l.is_empty() => {
                let b = Binding::Leader(l.clone());
                self.capture = None;
                return assign(keymap, cmd, b);
            }
            (Key::Char(c), Some(l)) if !k.ctrl && c != ' ' && l.chars().count() < 3 => l.push(c),
            (Key::Char(_), None) if !k.ctrl => {
                return vec![SettingsEvent::Message("press Space and then letters, or Ctrl with a key".into())];
            }
            _ => {}
        }
        Vec::new()
    }

    /// A Ctrl key while a new shortcut is being pressed.
    pub fn capture_ctrl(&mut self, key: egui::Key, shift: bool, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        let Some(cap) = self.capture.take() else { return Vec::new() };
        assign(keymap, cap.cmd, Binding::Ctrl { key, shift })
    }

    // ------------------------------------------------------------------
    // Mouse
    // ------------------------------------------------------------------

    pub fn click(&mut self, pos: Pos2, config: &mut Config, keymap: &mut Keymap) -> Vec<SettingsEvent> {
        let Some(&(_, hit)) = self.hits.iter().rev().find(|(r, _)| r.contains(pos)) else {
            self.edit = None;
            self.capture = None;
            return Vec::new();
        };
        // a click anywhere else ends typing (an unfinished field is kept as it was)
        if !matches!(hit, Hit::Field(_)) {
            self.edit = None;
        }
        self.capture = None;
        match hit {
            Hit::Back => vec![SettingsEvent::Close],
            Hit::Section(s) => {
                self.go(s);
                Vec::new()
            }
            Hit::Choose => vec![SettingsEvent::ChooseBackupFolder],
            Hit::Field(i) => {
                self.selected = i;
                if self.edit.is_none()
                    && let Some(row) = self.row()
                {
                    self.start_edit(row, config);
                }
                Vec::new()
            }
            Hit::Row(i, step) => {
                self.selected = i;
                match self.row() {
                    // a click on the name of a ‹ › row only selects it
                    Some(Row::Choice(_)) if step == 0 => Vec::new(),
                    Some(Row::BackupFolder) => vec![SettingsEvent::ChooseBackupFolder],
                    _ => self.press(step, config, keymap),
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Drawing
    // ------------------------------------------------------------------

    /// `backup_line` says how the backup stands; `preview` is text to show
    /// in the chosen font (the open file, or a sample).
    pub fn draw(&mut self, painter: &Painter, area: Rect, config: &Config, keymap: &Keymap, backup_line: &str, preview: &str) {
        let t = theme::t();
        self.hits.clear();
        painter.rect_filled(area, 0.0, t.bg);
        let hover = painter.ctx().input(|i| i.pointer.hover_pos());
        let hot = |r: Rect| hover.is_some_and(|p| r.contains(p));

        let width = (area.width() - 64.0).clamp(200.0, 660.0);
        let left = area.center().x - width / 2.0;
        let right = left + width;

        // ← Settings
        let back = Rect::from_min_size(pos2(left - 8.0, area.top() + 18.0), vec2(36.0, 36.0));
        if hot(back) {
            painter.rect_filled(back, 6.0, t.row);
        }
        arrow_left(painter, back.center(), t.text);
        self.hits.push((back, Hit::Back));
        painter.text(pos2(back.right() + 8.0, back.center().y), Align2::LEFT_CENTER, "Settings", FontId::proportional(22.0), t.accent);

        // the three parts, as tabs
        let mut x = left;
        let tab_y = area.top() + 78.0;
        for (s, name) in SECTIONS {
            let g = painter.layout_no_wrap(name.to_string(), FontId::proportional(FONT), t.text);
            let r = Rect::from_min_size(pos2(x, tab_y - 16.0), vec2(g.size().x + 20.0, 34.0));
            let on = s == self.section;
            if hot(r) && !on {
                painter.rect_filled(r, 5.0, t.row);
            }
            let color = if on { t.accent } else if hot(r) { t.text } else { t.faint };
            painter.galley(pos2(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, color);
            if on {
                painter.line_segment([pos2(r.left() + 10.0, r.bottom()), pos2(r.right() - 10.0, r.bottom())], Stroke::new(2.0, t.accent));
            }
            self.hits.push((r, Hit::Section(s)));
            x = r.right() + 6.0;
        }
        let top = tab_y + 30.0;
        painter.line_segment([pos2(left, top), pos2(right, top)], Stroke::new(1.0, t.row));

        // rows (scrolled when they do not fit): first where each one goes
        let bottom = area.bottom() - 54.0;
        self.content = Rect::from_min_max(pos2(left - 12.0, top + 1.0), pos2(right + 12.0, bottom));
        let list = rows(self.section);
        let mut placed = Vec::with_capacity(list.len()); // (row, y, group title)
        let mut y = top + 16.0;
        let mut group = "";
        for (i, row) in list.iter().copied().enumerate() {
            let mut title = None;
            if let Row::Key(k) = row
                && COMMANDS[k].group != group
            {
                group = COMMANDS[k].group;
                y += if i == 0 { 2.0 } else { 14.0 };
                title = Some((group, y));
                y += 24.0;
            }
            if matches!(row, Row::ResetPage | Row::ResetKeys) {
                y += 10.0;
            }
            placed.push((row, y, title));
            y += ROW_H;
        }
        // keep the selected row in view, never scroll past the end
        if let Some(&(_, sy, title)) = placed.get(self.selected) {
            let first = title.map_or(sy, |(_, ty)| ty);
            if first - self.scroll < self.content.top() + 8.0 {
                self.scroll = first - self.content.top() - 8.0;
            } else if sy + ROW_H - self.scroll > bottom - 8.0 {
                self.scroll = sy + ROW_H - bottom + 8.0;
            }
        }
        self.scroll = self.scroll.min((y - bottom + 16.0).max(0.0)).max(0.0);
        let clip = painter.with_clip_rect(self.content);
        for (i, (row, ry, title)) in placed.into_iter().enumerate() {
            if let Some((g, ty)) = title {
                clip.text(pos2(left, ty - self.scroll + 10.0), Align2::LEFT_CENTER, g.to_uppercase(), FontId::proportional(11.5), t.faint);
            }
            let r = Rect::from_min_size(pos2(left - 12.0, ry - self.scroll), vec2(width + 24.0, ROW_H));
            if i == self.selected {
                clip.rect_filled(r, 6.0, t.row);
            } else if hot(r) && self.content.contains(hover.unwrap_or_default()) {
                clip.rect_filled(r, 6.0, t.row.gamma_multiply(0.5));
            }
            self.hits.push((r.intersect(self.content), Hit::Row(i, 0)));
            self.draw_row(&clip, row, i, r, left, right, config, keymap, backup_line, hover);
        }
        let y = y - self.scroll;

        // the preview of the page settings
        if self.section == Section::Page && y + 30.0 < bottom {
            self.draw_preview(painter, Rect::from_min_max(pos2(left, y + 24.0), pos2(right, bottom)), config, preview);
        }

        // what the keys do here
        let hint = if self.capture.as_ref().is_some_and(|c| c.letters.is_some()) {
            "type letters  ·  Enter save  ·  Backspace  ·  Esc cancel"
        } else if self.capture.is_some() {
            "press Space and letters, or Ctrl + a key  ·  Esc cancel"
        } else if self.edit.is_some() {
            "Enter save  ·  Esc cancel"
        } else {
            match self.section {
                Section::Keys => "j k choose  ·  Enter change  ·  r default  ·  x none  ·  Tab next  ·  Esc back",
                _ => "j k choose  ·  h l change  ·  Enter open  ·  r default  ·  Tab next  ·  Esc back",
            }
        };
        // as many whole tips as fit, clear of the word counter in the corner
        let room = area.right() - 160.0 - left;
        let mut shown = String::new();
        for part in hint.split("  ·  ") {
            let next = if shown.is_empty() { part.to_string() } else { format!("{shown}  ·  {part}") };
            if painter.layout_no_wrap(next.clone(), FontId::proportional(12.5), t.faint).size().x > room {
                break;
            }
            shown = next;
        }
        painter.text(pos2(left, area.bottom() - 26.0), Align2::LEFT_CENTER, shown, FontId::proportional(12.5), t.faint);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(
        &mut self,
        p: &Painter,
        row: Row,
        i: usize,
        r: Rect,
        left: f32,
        right: f32,
        config: &Config,
        keymap: &Keymap,
        backup_line: &str,
        hover: Option<Pos2>,
    ) {
        let t = theme::t();
        let cy = r.center().y;
        let font = FontId::proportional(FONT);
        let label = |text: &str, color| {
            p.text(pos2(left, cy), Align2::LEFT_CENTER, text, font.clone(), color);
        };
        let selected = i == self.selected;
        match row {
            Row::Choice(c) => {
                let (name, value) = settings::describe(c, config);
                label(name, t.text);
                let next = Rect::from_center_size(pos2(right - 12.0, cy), vec2(30.0, ROW_H));
                let value_w = 190.0_f32.min((right - left) * 0.45);
                let prev = Rect::from_center_size(pos2(next.left() - value_w - 15.0, cy), vec2(30.0, ROW_H));
                for (rect, right_side, step) in [(prev, false, -1), (next, true, 1)] {
                    let on = hover.is_some_and(|h| rect.contains(h));
                    arrow(p, rect.center(), right_side, if on { t.accent } else { t.faint });
                    self.hits.push((rect.intersect(self.content), Hit::Row(i, step)));
                }
                let mid = pos2((prev.right() + next.left()) / 2.0, cy);
                p.with_clip_rect(Rect::from_min_max(pos2(prev.right(), r.top()), pos2(next.left(), r.bottom())).intersect(p.clip_rect()))
                    .text(mid, Align2::CENTER_CENTER, value, font.clone(), t.text);
            }
            Row::ResetPage | Row::ResetKeys => {
                let text = if row == Row::ResetPage { "Reset page settings to the defaults" } else { "Reset all shortcuts to the defaults" };
                label(text, t.accent);
            }
            Row::Device => {
                label("Device name", t.text);
                let field = Rect::from_min_max(pos2(right - 240.0_f32.min((right - left) * 0.5), r.top() + 7.0), pos2(right, r.bottom() - 7.0));
                self.field(p, field, i, Row::Device, &config.device, false);
            }
            Row::BackupFolder => {
                label("Backup folder", t.text);
                let choose = button(p, "Choose…", right, cy, hover);
                self.hits.push((choose.intersect(self.content), Hit::Choose));
                let field = Rect::from_min_max(pos2(left + 130.0, r.top() + 7.0), pos2(choose.left() - 10.0, r.bottom() - 7.0));
                let (shown, faint) = match &config.backup {
                    Some(f) => (f.to_string_lossy().to_string(), false),
                    None => ("not set: the book is not backed up".to_string(), true),
                };
                self.field(p, field, i, Row::BackupFolder, &shown, faint);
            }
            Row::BackupNow => {
                p.with_clip_rect(Rect::from_min_max(r.min, pos2(right - 130.0, r.max.y)).intersect(p.clip_rect()))
                    .text(pos2(left, cy), Align2::LEFT_CENTER, backup_line, FontId::proportional(14.0), t.faint);
                let b = button(p, "Back up now", right, cy, hover);
                self.hits.push((b.intersect(self.content), Hit::Row(i, 0)));
            }
            Row::Key(k) => {
                let info = &COMMANDS[k];
                label(info.name, t.text);
                let capturing = selected && self.capture.as_ref().is_some_and(|c| c.cmd == info.cmd);
                if capturing {
                    let letters = self.capture.as_ref().and_then(|c| c.letters.clone());
                    let text = match letters {
                        None => "press the new shortcut…".to_string(),
                        Some(l) if l.is_empty() => "Space …".to_string(),
                        Some(l) => format!("{} …", Binding::Leader(l).label()),
                    };
                    p.text(pos2(right, cy), Align2::RIGHT_CENTER, text, font.clone(), t.accent);
                } else {
                    // the shortcuts as little keys, right to left
                    let mut x = right;
                    let list = keymap.bindings(info.cmd);
                    if list.is_empty() {
                        p.text(pos2(right, cy), Align2::RIGHT_CENTER, "none", FontId::proportional(14.0), t.faint);
                    }
                    for b in list.iter().rev() {
                        let g = p.layout_no_wrap(b.label(), FontId::proportional(13.5), t.text);
                        let chip = Rect::from_min_size(pos2(x - g.size().x - 16.0, cy - 12.0), vec2(g.size().x + 16.0, 24.0));
                        p.rect(chip, 4.0, t.panel, Stroke::new(1.0, t.row.gamma_multiply(1.6)), StrokeKind::Inside);
                        p.galley(pos2(chip.left() + 8.0, cy - g.size().y / 2.0), g, t.text);
                        x = chip.left() - 6.0;
                    }
                }
            }
        }
    }

    /// A box with text; while typing in it, the text field with its cursor.
    fn field(&mut self, p: &Painter, rect: Rect, i: usize, row: Row, value: &str, faint: bool) {
        let t = theme::t();
        let editing = self.edit.as_ref().filter(|(r, _)| *r == row);
        let border = if editing.is_some() { t.accent } else { t.row.gamma_multiply(1.6) };
        p.rect(rect, 5.0, t.panel, Stroke::new(1.0, border), StrokeKind::Inside);
        let inner = rect.shrink2(vec2(10.0, 0.0));
        match editing {
            Some((_, input)) => input.draw_in(&p.with_clip_rect(inner.intersect(p.clip_rect())), inner, 14.5),
            None => {
                // a long path shows its end (the folder name matters most)
                let color = if faint { t.faint } else { t.text };
                let g = p.layout_no_wrap(value.to_string(), FontId::proportional(14.5), color);
                let x = if g.size().x > inner.width() { inner.right() - g.size().x } else { inner.left() };
                p.with_clip_rect(inner.intersect(p.clip_rect())).galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
            }
        }
        self.hits.push((rect.intersect(self.content), Hit::Field(i)));
    }

    fn draw_preview(&self, p: &Painter, rect: Rect, config: &Config, text: &str) {
        let t = theme::t();
        p.text(pos2(rect.left(), rect.top() + 8.0), Align2::LEFT_CENTER, "PREVIEW", FontId::proportional(11.5), t.faint);
        let body = Rect::from_min_max(pos2(rect.left(), rect.top() + 24.0), rect.max);
        p.rect(body, 6.0, t.panel, Stroke::NONE, StrokeKind::Inside);
        let inner = body.shrink(22.0);
        let wrap = config.width.min(inner.width());
        let mut job = LayoutJob::single_section(
            text.to_string(),
            egui::TextFormat {
                font_id: FontId::proportional(config.font_size),
                color: t.text,
                line_height: Some((config.font_size * config.line_spacing).round()),
                ..Default::default()
            },
        );
        job.wrap.max_width = wrap;
        let g = p.layout_job(job);
        let x = inner.center().x - wrap / 2.0;
        // only whole lines
        let line_h = (config.font_size * config.line_spacing).round().max(1.0);
        let lines = (inner.height() / line_h).floor().max(1.0);
        let shown = Rect::from_min_size(inner.min - vec2(4.0, 2.0), vec2(inner.width() + 8.0, lines * line_h + 4.0));
        p.with_clip_rect(shown).galley(pos2(x, inner.top()), g, t.text);
    }
}

/// Gives `cmd` the shortcut and says what happened.
fn assign(keymap: &mut Keymap, cmd: Cmd, b: Binding) -> Vec<SettingsEvent> {
    let label = b.label();
    match keymap.assign(cmd, b) {
        Err(why) => vec![SettingsEvent::Message(why)],
        Ok(lost) => {
            keymap.save();
            let msg = match lost {
                Some(other) => format!("{label} now: {} (it was “{}”)", keys::info(cmd).name, keys::info(other).name),
                None => format!("{label} now: {}", keys::info(cmd).name),
            };
            vec![SettingsEvent::KeysChanged, SettingsEvent::Message(msg)]
        }
    }
}

/// A small button whose right edge is at `right`; returns its rectangle.
fn button(p: &Painter, text: &str, right: f32, cy: f32, hover: Option<Pos2>) -> Rect {
    let t = theme::t();
    let g = p.layout_no_wrap(text.to_string(), FontId::proportional(14.0), t.accent);
    let r = Rect::from_min_size(pos2(right - g.size().x - 24.0, cy - 14.0), vec2(g.size().x + 24.0, 28.0));
    let on = hover.is_some_and(|h| r.contains(h));
    p.rect(r, 5.0, if on { t.row } else { t.bg }, Stroke::new(1.0, t.row.gamma_multiply(1.6)), StrokeKind::Inside);
    p.galley(pos2(r.left() + 12.0, cy - g.size().y / 2.0), g, t.accent);
    r
}

fn arrow(painter: &Painter, c: Pos2, right: bool, color: egui::Color32) {
    let (a, b) = if right { (-3.0, 3.0) } else { (3.0, -3.0) };
    painter.line_segment([pos2(c.x + a, c.y - 5.0), pos2(c.x + b, c.y)], Stroke::new(1.5, color));
    painter.line_segment([pos2(c.x + b, c.y), pos2(c.x + a, c.y + 5.0)], Stroke::new(1.5, color));
}

fn arrow_left(painter: &Painter, c: Pos2, color: egui::Color32) {
    let s = Stroke::new(1.8, color);
    painter.line_segment([pos2(c.x - 7.0, c.y), pos2(c.x + 7.0, c.y)], s);
    painter.line_segment([pos2(c.x - 7.0, c.y), pos2(c.x - 1.5, c.y - 5.5)], s);
    painter.line_segment([pos2(c.x - 7.0, c.y), pos2(c.x - 1.5, c.y + 5.5)], s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn isolated() -> (Config, Keymap) {
        stats::use_temp_config_dir();
        (Config::default(), Keymap::default())
    }

    fn key(c: char) -> KeyPress {
        KeyPress::ch(c)
    }

    #[test]
    fn page_rows_change_with_h_l_and_never_with_space() {
        let (mut c, mut k) = isolated();
        let mut s = SettingsPage::new(Section::Page);
        assert!(s.handle_key(key(' '), &mut c, &mut k).is_empty(), "Space changes nothing");
        assert_eq!(c.theme, Config::default().theme);
        assert_eq!(s.handle_key(key('l'), &mut c, &mut k), vec![SettingsEvent::Saved(Redo { fonts: false, theme: true })]);
        s.handle_key(key('j'), &mut c, &mut k);
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert_eq!(c.typeface, "Literata");
        s.handle_key(key('r'), &mut c, &mut k);
        assert_eq!(c.typeface, "EB Garamond");
        assert_eq!(s.handle_key(KeyPress::plain(Key::Esc), &mut c, &mut k), vec![SettingsEvent::Close]);
        assert!(s.is_idle());
    }

    #[test]
    fn typing_the_device_name_in_its_row() {
        let (mut c, mut k) = isolated();
        c.device = "Laptop".into();
        let mut s = SettingsPage::new(Section::Page);
        s.handle_key(KeyPress::plain(Key::Tab), &mut c, &mut k);
        assert_eq!(s.section, Section::Backup);
        s.handle_key(key('G'), &mut c, &mut k);
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert!(!s.is_idle(), "typing: Space is a letter now");
        s.handle_key(KeyPress::ctrl('u'), &mut c, &mut k);
        for ch in "Moj PC".chars() {
            s.handle_key(key(ch), &mut c, &mut k);
        }
        assert!(matches!(s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k)[..], [SettingsEvent::Saved(_)]));
        assert_eq!(c.device, "Moj PC");
        assert!(s.is_idle());
        // the backup folder asks for the folder window; it can also be typed
        s.handle_key(key('g'), &mut c, &mut k);
        assert_eq!(s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k), vec![SettingsEvent::ChooseBackupFolder]);
        let folder = crate::project::tests_support::temp_dir("page-backup").join("Backup");
        s.type_backup_folder(&c);
        s.paste(&folder.to_string_lossy());
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert_eq!(c.backup.as_deref(), Some(folder.as_path()));
        s.handle_key(key('x'), &mut c, &mut k);
        assert_eq!(c.backup, None, "x turns the backup off");
    }

    #[test]
    fn changing_a_shortcut() {
        let (mut c, mut k) = isolated();
        let mut s = SettingsPage::new(Section::Keys);
        let history = COMMANDS.iter().position(|i| i.cmd == Cmd::History).unwrap();
        for _ in 0..history {
            s.handle_key(key('j'), &mut c, &mut k);
        }
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert!(s.capturing());
        for ch in [' ', 'v', 'h'] {
            s.handle_key(key(ch), &mut c, &mut k);
        }
        let ev = s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert_eq!(ev[0], SettingsEvent::KeysChanged);
        assert_eq!(k.label(Cmd::History), "Space v h · Ctrl+Shift+H");
        // a Ctrl key, taken from another command
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        let ev = s.capture_ctrl(egui::Key::P, false, &mut k);
        assert!(matches!(&ev[1], SettingsEvent::Message(m) if m.contains("Build the PDF")), "{ev:?}");
        assert_eq!(k.ctrl(egui::Key::P, false), Some(Cmd::History));
        // reserved keys are refused, and nothing changes
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert!(matches!(s.capture_ctrl(egui::Key::V, false, &mut k)[..], [SettingsEvent::Message(_)]));
        assert_eq!(k.ctrl(egui::Key::P, false), Some(Cmd::History));
        // saved, and r gives the default back
        assert_eq!(Keymap::load(), k);
        s.handle_key(key('r'), &mut c, &mut k);
        assert_eq!(k.label(Cmd::History), "Space h · Ctrl+Shift+H");
        s.handle_key(key('G'), &mut c, &mut k);
        s.handle_key(KeyPress::plain(Key::Enter), &mut c, &mut k);
        assert_eq!(k, Keymap::default());
    }
}
