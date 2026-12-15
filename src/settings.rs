//! Settings panel (button "settings" under the tree): theme, font, font
//! size, line spacing, text width, this computer's name and the backup
//! folder. Every change shows at once in the text next to the panel and is
//! saved to the settings file.
//!
//! Keys: j/k choose a row, h/l (or ←/→, Enter) change it, r resets the row,
//! Esc or q closes. The mouse works too: click ‹ or ›. The name and the
//! folder are typed in the line at the bottom of the window.

use std::sync::Arc;

use eframe::egui::{self, Align2, FontId, Painter, Pos2, Rect, Stroke, pos2, vec2};

use crate::input::{InputResult, LineInput};
use crate::stats::{self, Config, DEFAULT_FONT_SIZE, DEFAULT_LINE_SPACING, DEFAULT_WIDTH};
use crate::view::theme;
use crate::vim::{Key, KeyPress};

pub use crate::view::theme::THEMES;

pub struct Font {
    pub name: &'static str,
    pub bytes: &'static [u8],
}

/// Built-in fonts. All of them have Latin (with č ć đ š ž), Serbian and
/// Russian Cyrillic. They sit inside the program file and only the chosen
/// one is loaded, so more fonts do not make the app slower or heavier.
pub const FONTS: [Font; 8] = [
    Font { name: "EB Garamond", bytes: include_bytes!("../assets/fonts/EBGaramond-Regular.otf") },
    Font { name: "Literata", bytes: include_bytes!("../assets/fonts/Literata.ttf") },
    Font { name: "PT Serif", bytes: include_bytes!("../assets/fonts/PTSerif-Regular.ttf") },
    Font { name: "Old Standard", bytes: include_bytes!("../assets/fonts/OldStandard-Regular.ttf") },
    Font { name: "Spectral", bytes: include_bytes!("../assets/fonts/Spectral-Regular.ttf") },
    Font { name: "Lora", bytes: include_bytes!("../assets/fonts/Lora.ttf") },
    Font { name: "PT Sans", bytes: include_bytes!("../assets/fonts/PTSans-Regular.ttf") },
    Font { name: "IBM Plex Mono", bytes: include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf") },
];

pub fn font_index(name: &str) -> Option<usize> {
    FONTS.iter().position(|f| f.name.eq_ignore_ascii_case(name))
}

pub fn theme_index(name: &str) -> Option<usize> {
    THEMES.iter().position(|t| t.name.eq_ignore_ascii_case(name))
}

/// Loads the chosen font into egui. A font file from `font = ...` in the
/// settings file wins over the built-in choice. EB Garamond stays behind it
/// for any letter the chosen font does not have.
pub fn apply_fonts(ctx: &egui::Context, config: &Config) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut fonts = FontDefinitions::empty();
    let mut family = Vec::new();
    if let Some(bytes) = config.font.as_ref().and_then(|p| std::fs::read(p).ok()) {
        fonts.font_data.insert("custom".into(), Arc::new(FontData::from_owned(bytes)));
        family.push("custom".to_string());
    }
    let chosen = font_index(&config.typeface).unwrap_or(0);
    fonts.font_data.insert("chosen".into(), Arc::new(FontData::from_static(FONTS[chosen].bytes)));
    family.push("chosen".into());
    if chosen != 0 {
        fonts.font_data.insert("fallback".into(), Arc::new(FontData::from_static(FONTS[0].bytes)));
        family.push("fallback".into());
    }
    fonts.families.insert(FontFamily::Proportional, family.clone());
    fonts.families.insert(FontFamily::Monospace, family);
    // icons of the tree (Lucide, 12 icons, 5 KB)
    fonts.font_data.insert(crate::tree::ICONS.into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/LucideIcons.ttf"))));
    fonts.families.insert(FontFamily::Name(crate::tree::ICONS.into()), vec![crate::tree::ICONS.into()]);
    ctx.set_fonts(fonts);
}

/// Applies the theme of the config (colours of the whole app).
pub fn apply_theme(ctx: &egui::Context, config: &Config) {
    let i = theme_index(&config.theme).unwrap_or(0);
    theme::set(i);
    ctx.set_visuals(if THEMES[i].dark { egui::Visuals::dark() } else { egui::Visuals::light() });
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Row {
    Theme,
    Font,
    Size,
    Spacing,
    Width,
    Device,
    Backup,
    Reset,
}

const ROWS: [Row; 8] = [Row::Theme, Row::Font, Row::Size, Row::Spacing, Row::Width, Row::Device, Row::Backup, Row::Reset];

/// Rows whose value is typed, not chosen with ‹ ›.
fn is_typed(row: Row) -> bool {
    matches!(row, Row::Device | Row::Backup)
}

/// What changed, so the app knows what to redo.
#[derive(Debug, PartialEq)]
pub enum Change {
    Nothing,
    Close,
    /// Saved; `fonts` says whether the font must be reloaded, `theme` the colours.
    Saved { fonts: bool, theme: bool },
    /// Something to tell (for example a folder that cannot be made).
    Message(String),
}

pub struct Settings {
    selected: usize,
    /// Clickable spots from the last frame: (area, row, step).
    hits: Vec<(Rect, usize, i32)>,
    /// Typing the device name or the backup folder (shown by the app at the
    /// bottom of the window, where long paths fit).
    prompt: Option<LineInput>,
}

impl Settings {
    pub fn new() -> Self {
        Settings { selected: 0, hits: Vec::new(), prompt: None }
    }

    /// Opens the panel on the backup folder, ready to type it.
    pub fn edit_backup(config: &Config) -> Self {
        let mut s = Settings::new();
        s.selected = ROWS.iter().position(|r| *r == Row::Backup).unwrap_or(0);
        s.start_typing(config);
        s
    }

    pub fn prompt(&self) -> Option<&LineInput> {
        self.prompt.as_ref()
    }

    pub fn paste(&mut self, text: &str) {
        if let Some(p) = self.prompt.as_mut() {
            p.paste(text);
        }
    }

    fn start_typing(&mut self, config: &Config) {
        self.prompt = match ROWS[self.selected] {
            Row::Device => Some(LineInput::new("device name:", &config.device)),
            Row::Backup => {
                let now = config.backup.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                Some(LineInput::new("backup folder:", &now))
            }
            _ => None,
        };
    }

    pub fn handle_key(&mut self, k: KeyPress, config: &mut Config) -> Change {
        if let Some(input) = self.prompt.as_mut() {
            return match input.handle(k) {
                InputResult::Pending => Change::Nothing,
                InputResult::Cancel => {
                    self.prompt = None;
                    Change::Nothing
                }
                InputResult::Done(text) => {
                    self.prompt = None;
                    set_typed(ROWS[self.selected], &text, config)
                }
            };
        }
        if is_typed(ROWS[self.selected]) && matches!((k.key, k.ctrl), (Key::Char('l') | Key::Right | Key::Enter | Key::Char(' '), false)) {
            self.start_typing(config);
            return Change::Nothing;
        }
        let step = match (k.key, k.ctrl) {
            (Key::Esc, _) | (Key::Char('q'), false) => return Change::Close,
            (Key::Char('j') | Key::Down | Key::Tab, false) => {
                self.selected = (self.selected + 1) % ROWS.len();
                return Change::Nothing;
            }
            (Key::Char('k') | Key::Up, false) => {
                self.selected = (self.selected + ROWS.len() - 1) % ROWS.len();
                return Change::Nothing;
            }
            (Key::Char('g'), false) => {
                self.selected = 0;
                return Change::Nothing;
            }
            (Key::Char('G'), false) => {
                self.selected = ROWS.len() - 1;
                return Change::Nothing;
            }
            (Key::Char('l') | Key::Right | Key::Enter | Key::Char(' '), false) => 1,
            (Key::Char('h') | Key::Left, false) => -1,
            (Key::Char('r'), false) => 0,
            _ => return Change::Nothing,
        };
        change(ROWS[self.selected], step, config)
    }

    /// A click inside the panel.
    pub fn click(&mut self, pos: Pos2, config: &mut Config) -> Change {
        let Some(&(_, row, step)) = self.hits.iter().find(|(r, _, _)| r.contains(pos)) else { return Change::Nothing };
        self.selected = row;
        self.prompt = None;
        if is_typed(ROWS[row]) {
            self.start_typing(config);
            return Change::Nothing;
        }
        if step == 0 && ROWS[row] != Row::Reset {
            return Change::Nothing; // a click on the name only selects the row
        }
        change(ROWS[row], if ROWS[row] == Row::Reset { 0 } else { step }, config)
    }

    pub fn draw(&mut self, painter: &Painter, rect: Rect, config: &Config) {
        let t = theme::t();
        painter.rect_filled(rect, 0.0, t.panel);
        painter.text(pos2(rect.left() + 16.0, rect.top() + 22.0), Align2::LEFT_CENTER, "Settings", FontId::proportional(13.0), t.faint);
        self.hits.clear();
        let row_h = 34.0;
        let mut y = rect.top() + 48.0;
        for (i, row) in ROWS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), row_h));
            if i == self.selected {
                painter.rect_filled(r.shrink2(vec2(6.0, 2.0)), 4.0, t.row);
            }
            let cy = r.center().y;
            let left = rect.left() + 18.0;
            if *row == Row::Reset {
                painter.text(pos2(left, cy), Align2::LEFT_CENTER, "reset to defaults", FontId::proportional(14.5), t.accent);
                self.hits.push((r, i, 0));
                y += row_h;
                continue;
            }
            let (name, value) = describe(*row, config);
            painter.text(pos2(left, cy), Align2::LEFT_CENTER, name, FontId::proportional(14.5), t.faint);
            if is_typed(*row) {
                // a typed value: no arrows, a click opens the typing line
                let value_r = Rect::from_min_max(pos2(rect.center().x - 10.0, r.top()), pos2(rect.right() - 16.0, r.bottom()));
                let color = if value == "off" { t.faint } else { t.text };
                painter.with_clip_rect(value_r).text(pos2(value_r.right(), cy), Align2::RIGHT_CENTER, value, FontId::proportional(14.5), color);
                self.hits.push((r, i, 0));
                y += row_h;
                continue;
            }
            // value with ‹ › arrows, right-aligned
            let right = rect.right() - 16.0;
            let next = Rect::from_center_size(pos2(right - 8.0, cy), vec2(24.0, row_h));
            let value_w = 132.0_f32.min(rect.width() * 0.5);
            let prev = Rect::from_center_size(pos2(right - 16.0 - value_w - 8.0, cy), vec2(24.0, row_h));
            arrow(painter, prev.center(), false, t.faint);
            arrow(painter, next.center(), true, t.faint);
            let value_center = pos2((prev.right() + next.left()) / 2.0, cy);
            let clipped = painter.with_clip_rect(Rect::from_min_max(pos2(prev.right(), r.top()), pos2(next.left(), r.bottom())));
            clipped.text(value_center, Align2::CENTER_CENTER, value, FontId::proportional(14.5), t.text);
            self.hits.push((prev, i, -1));
            self.hits.push((next, i, 1));
            self.hits.push((Rect::from_min_max(next.right_top(), r.right_bottom()), i, 1));
            self.hits.push((r, i, 0));
            y += row_h;
        }
        let hint = if self.prompt.is_some() { "type below  ·  Enter save  ·  Esc cancel" } else { "j k  ·  h l  ·  r reset  ·  Esc" };
        painter.text(pos2(rect.left() + 18.0, y + 22.0), Align2::LEFT_CENTER, hint, FontId::proportional(12.5), t.faint);
        let version = format!("Vwriter {}", env!("CARGO_PKG_VERSION"));
        painter.text(pos2(rect.left() + 18.0, y + 44.0), Align2::LEFT_CENTER, version, FontId::proportional(12.5), t.faint);
    }
}

fn arrow(painter: &Painter, c: Pos2, right: bool, color: egui::Color32) {
    let (a, b) = if right { (-3.0, 3.0) } else { (3.0, -3.0) };
    painter.line_segment([pos2(c.x + a, c.y - 5.0), pos2(c.x + b, c.y)], Stroke::new(1.4, color));
    painter.line_segment([pos2(c.x + b, c.y), pos2(c.x + a, c.y + 5.0)], Stroke::new(1.4, color));
}

fn describe(row: Row, c: &Config) -> (&'static str, String) {
    let default = |is: bool| if is { "  (default)" } else { "" };
    match row {
        Row::Theme => ("Theme", c.theme.clone()),
        Row::Font => ("Font", if c.font.is_some() { "custom file".into() } else { c.typeface.clone() }),
        Row::Size => ("Font size", format!("{}{}", c.font_size, default(c.font_size == DEFAULT_FONT_SIZE))),
        Row::Spacing => ("Line spacing", format!("{:.2}{}", c.line_spacing, default(c.line_spacing == DEFAULT_LINE_SPACING))),
        Row::Width => ("Text width", format!("{}{}", c.width, default(c.width == DEFAULT_WIDTH))),
        Row::Device => ("Device name", c.device.clone()),
        Row::Backup => (
            "Backup folder",
            c.backup.as_ref().map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())).unwrap_or_else(|| "off".into()),
        ),
        Row::Reset => ("", String::new()),
    }
}

/// Moves one setting a step (`step` 0 = back to default) and saves.
fn change(row: Row, step: i32, c: &mut Config) -> Change {
    let before = c.clone();
    let cycle = |i: usize, n: usize| ((i as i32 + step).rem_euclid(n as i32)) as usize;
    match row {
        Row::Theme => {
            let i = if step == 0 { 0 } else { cycle(theme_index(&c.theme).unwrap_or(0), THEMES.len()) };
            c.theme = THEMES[i].name.into();
        }
        Row::Font => {
            let i = if step == 0 {
                0
            } else if c.font.is_some() {
                // leave the custom file, go to the built-in list
                if step > 0 { 0 } else { FONTS.len() - 1 }
            } else {
                cycle(font_index(&c.typeface).unwrap_or(0), FONTS.len())
            };
            c.font = None;
            c.typeface = FONTS[i].name.into();
        }
        Row::Size => {
            c.font_size = if step == 0 { DEFAULT_FONT_SIZE } else { (c.font_size.round() + step as f32).clamp(12.0, 40.0) };
        }
        Row::Spacing => {
            c.line_spacing = if step == 0 {
                DEFAULT_LINE_SPACING
            } else {
                // steps of 0.05, kept exact (1.55, not 1.5500001)
                ((c.line_spacing * 20.0).round() + step as f32).clamp(20.0, 50.0) / 20.0
            };
        }
        Row::Width => {
            c.width = if step == 0 { DEFAULT_WIDTH } else { ((c.width / 20.0).round() * 20.0 + step as f32 * 20.0).clamp(400.0, 1400.0) };
        }
        Row::Device => {
            if step == 0 {
                c.device = stats::computer_name();
            }
        }
        Row::Backup => {
            if step == 0 {
                c.backup = None;
            }
        }
        Row::Reset => {
            // (the device name and the backup folder stay: they are not looks)
            c.theme = THEMES[0].name.into();
            c.font = None;
            c.typeface = FONTS[0].name.into();
            c.font_size = DEFAULT_FONT_SIZE;
            c.line_spacing = DEFAULT_LINE_SPACING;
            c.width = DEFAULT_WIDTH;
        }
    }
    if *c == before {
        return Change::Nothing;
    }
    c.save();
    Change::Saved { fonts: c.typeface != before.typeface || c.font != before.font, theme: c.theme != before.theme }
}

/// Saves a typed value (device name or backup folder).
fn set_typed(row: Row, text: &str, c: &mut Config) -> Change {
    let before = c.clone();
    match row {
        Row::Device => {
            let name = text.trim();
            c.device = if name.is_empty() { stats::computer_name() } else { name.to_string() };
        }
        Row::Backup => {
            let text = text.trim();
            if text.is_empty() {
                c.backup = None;
            } else {
                let folder = stats::expand_home(text);
                if !folder.is_absolute() {
                    return Change::Message("write the whole path of the folder, e.g. ~/Proton Drive/Backup".into());
                }
                if let Err(e) = std::fs::create_dir_all(&folder) {
                    return Change::Message(format!("cannot use that folder: {e}"));
                }
                c.backup = Some(folder);
            }
        }
        _ => {}
    }
    if *c == before {
        return Change::Nothing;
    }
    c.save();
    Change::Saved { fonts: false, theme: false }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: char) -> KeyPress {
        KeyPress::ch(c)
    }

    /// Settings tests must not write the real settings file.
    fn isolated() -> Config {
        crate::stats::use_temp_config_dir();
        Config::default()
    }

    #[test]
    fn every_font_loads_and_has_serbian_and_russian_letters() {
        use egui::{FontData, FontDefinitions, FontFamily};
        for f in FONTS.iter() {
            // only this font, no fallback, so a missing letter is noticed
            let ctx = egui::Context::default();
            let mut defs = FontDefinitions::empty();
            defs.font_data.insert("f".into(), Arc::new(FontData::from_static(f.bytes)));
            defs.families.insert(FontFamily::Proportional, vec!["f".into()]);
            ctx.set_fonts(defs);
            let mut out = ctx.run_ui(Default::default(), |_| {});
            out.textures_delta.clear();
            ctx.fonts_mut(|fonts| {
                for ch in "ĐđČčĆćŽžŠšЂђЋћЉљЊњЏџЈјЖжЫыЭэЁё—„“".chars() {
                    assert!(fonts.has_glyph(&FontId::proportional(20.0), ch), "{} has no {ch}", f.name);
                }
            });
        }
        // and the real setup (with fallback, or with a missing custom file) works
        for f in FONTS.iter() {
            let ctx = egui::Context::default();
            apply_fonts(&ctx, &Config { typeface: f.name.into(), ..Config::default() });
            let mut out = ctx.run_ui(Default::default(), |_| {});
            out.textures_delta.clear();
        }
    }

    #[test]
    fn keys_change_settings_and_wrap_around() {
        let mut c = isolated();
        let mut s = Settings::new();
        assert_eq!(s.handle_key(key('h'), &mut c), Change::Saved { fonts: false, theme: true });
        assert_eq!(c.theme, "Paper", "left from the first theme wraps to the last");
        s.handle_key(key('j'), &mut c);
        assert_eq!(s.handle_key(key('l'), &mut c), Change::Saved { fonts: true, theme: false });
        assert_eq!(c.typeface, "Literata");
        s.handle_key(key('j'), &mut c);
        s.handle_key(key('l'), &mut c);
        assert_eq!(c.font_size, DEFAULT_FONT_SIZE + 1.0);
        s.handle_key(key('r'), &mut c);
        assert_eq!(c.font_size, DEFAULT_FONT_SIZE);
        s.handle_key(key('j'), &mut c);
        for _ in 0..3 {
            s.handle_key(key('l'), &mut c);
        }
        assert_eq!(c.line_spacing, 1.7);
        for _ in 0..100 {
            s.handle_key(key('h'), &mut c);
        }
        assert_eq!(c.line_spacing, 1.0, "stops at the smallest spacing");
        assert_eq!(s.handle_key(key('h'), &mut c), Change::Nothing);
        s.handle_key(key('G'), &mut c);
        s.handle_key(KeyPress::plain(Key::Enter), &mut c);
        assert!(s.prompt().is_none(), "the last row is reset, not a typed value");
        let d = Config::default();
        assert_eq!((c.theme.clone(), c.typeface.clone(), c.line_spacing), (d.theme, d.typeface, d.line_spacing));
        assert_eq!(s.handle_key(KeyPress::plain(Key::Esc), &mut c), Change::Close);
        // the choices were saved
        let saved = Config::load();
        assert_eq!(saved.line_spacing, DEFAULT_LINE_SPACING);
    }

    #[test]
    fn typing_the_device_name_and_backup_folder() {
        let mut c = isolated();
        c.device = "Laptop".into();
        let mut s = Settings::new();
        for _ in 0..5 {
            s.handle_key(key('j'), &mut c);
        }
        s.handle_key(KeyPress::plain(Key::Enter), &mut c);
        assert_eq!(s.prompt().map(|p| p.text.as_str()), Some("Laptop"));
        s.handle_key(KeyPress::ctrl('u'), &mut c);
        for ch in "Moj PC".chars() {
            s.handle_key(key(ch), &mut c);
        }
        assert_eq!(s.handle_key(KeyPress::plain(Key::Enter), &mut c), Change::Saved { fonts: false, theme: false });
        assert_eq!(c.device, "Moj PC");
        // the backup folder: made when it does not exist yet
        let folder = crate::project::tests_support::temp_dir("settings-backup").join("Proton Drive");
        let mut s = Settings::edit_backup(&c);
        s.paste(&folder.to_string_lossy());
        assert!(matches!(s.handle_key(KeyPress::plain(Key::Enter), &mut c), Change::Saved { .. }));
        assert_eq!(c.backup.as_deref(), Some(folder.as_path()));
        assert!(folder.is_dir());
        let mut s = Settings::edit_backup(&c);
        s.handle_key(KeyPress::ctrl('u'), &mut c);
        for ch in "relative/path".chars() {
            s.handle_key(key(ch), &mut c);
        }
        assert!(matches!(s.handle_key(KeyPress::plain(Key::Enter), &mut c), Change::Message(_)));
        assert_eq!(c.backup.as_deref(), Some(folder.as_path()), "a bad path changes nothing");
        // r turns the backup off; "reset to defaults" keeps both values
        s.handle_key(key('r'), &mut c);
        assert_eq!(c.backup, None);
        s.handle_key(key('G'), &mut c);
        s.handle_key(KeyPress::plain(Key::Enter), &mut c);
        assert_eq!(c.device, "Moj PC");
    }

    #[test]
    fn custom_font_file_leads_back_to_built_in_fonts() {
        let mut c = isolated();
        c.font = Some("/nema/takvog/fonta.ttf".into());
        let mut s = Settings::new();
        s.handle_key(key('j'), &mut c);
        s.handle_key(key('l'), &mut c);
        assert_eq!((c.font.clone(), c.typeface.as_str()), (None, "EB Garamond"));
        // a missing custom font file never breaks the font setup
        c.font = Some("/nema/takvog/fonta.ttf".into());
        let ctx = egui::Context::default();
        apply_fonts(&ctx, &c);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
    }
}
