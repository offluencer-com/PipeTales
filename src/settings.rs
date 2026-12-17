//! The settings values: built-in fonts and themes, and how each setting
//! moves one step, resets or is typed. Every change is saved to the settings
//! file at once. The Settings page that shows them is `settings_page`.

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;

use crate::stats::{self, Align, Config, DEFAULT_FONT_SIZE, DEFAULT_LINE_SPACING, DEFAULT_WIDTH};
use crate::themes;
use crate::view::theme::{self, THEMES};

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
    // icons (a part of Lucide, see icons.rs, 39 KB) and the pipe of the logo
    fonts.font_data.insert(crate::tree::ICONS.into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/LucideIcons.ttf"))));
    fonts.font_data.insert("pipe".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Pipe.ttf"))));
    fonts.families.insert(FontFamily::Name(crate::tree::ICONS.into()), vec![crate::tree::ICONS.into(), "pipe".into()]);
    ctx.set_fonts(fonts);
}

/// Applies the theme of the config (colours of the whole app).
/// A theme that is gone (deleted, or `themes.txt` not copied) means Dark.
pub fn apply_theme(ctx: &egui::Context, config: &Config) {
    show_theme(ctx, themes::find(&config.theme, &themes::load()).unwrap_or(THEMES[0]));
}

/// Shows these colours (also while a theme is being made, before it is saved).
pub fn show_theme(ctx: &egui::Context, t: theme::Theme) {
    theme::set(t);
    ctx.set_visuals(if t.dark { egui::Visuals::dark() } else { egui::Visuals::light() });
}

/// A setting chosen with ‹ ›.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Choice {
    /// Vim keys or Standard typing.
    Typing,
    Theme,
    Font,
    Size,
    Spacing,
    Width,
    /// Left, center or justify.
    Align,
    /// The size of the whole interface.
    UiScale,
}

/// What a change needs redone.
#[derive(Debug, PartialEq, Default)]
pub struct Redo {
    pub fonts: bool,
    pub theme: bool,
    /// Vim / Standard typing changed.
    pub typing: bool,
}

/// Name and value as shown in Settings.
pub fn describe(choice: Choice, c: &Config) -> (&'static str, String) {
    let default = |is: bool| if is { "  (default)" } else { "" };
    match choice {
        Choice::Typing => ("Typing", if c.standard { "Standard".into() } else { "Vim".into() }),
        Choice::Theme => ("Theme", c.theme.clone()),
        Choice::Font => ("Font", if c.font.is_some() { "custom file".into() } else { c.typeface.clone() }),
        Choice::Size => ("Font size", format!("{}{}", c.font_size, default(c.font_size == DEFAULT_FONT_SIZE))),
        Choice::Spacing => ("Line spacing", format!("{:.2}{}", c.line_spacing, default(c.line_spacing == DEFAULT_LINE_SPACING))),
        Choice::Width => ("Text width", format!("{}{}", c.width, default(c.width == DEFAULT_WIDTH))),
        Choice::Align => ("Alignment", format!("{}{}", c.align.name(), default(c.align == Align::Left))),
        Choice::UiScale => ("Interface size", format!("{}%{}", c.ui_scale, default(c.ui_scale == 100))),
    }
}

/// The interface sizes offered (Ctrl+= and Ctrl+- go through them).
pub const UI_SCALES: [u32; 9] = [90, 100, 110, 125, 140, 150, 175, 190, 200];

/// One interface size up or down (0 = back to 100%).
pub fn scale_step(now: u32, step: i32) -> u32 {
    match step {
        0 => 100,
        s if s > 0 => UI_SCALES.iter().copied().find(|v| *v > now).unwrap_or(stats::UI_SCALE_MAX),
        _ => UI_SCALES.iter().rev().copied().find(|v| *v < now).unwrap_or(stats::UI_SCALE_MIN),
    }
}

/// Moves one setting a step (`step` 0 = back to its default) and saves.
/// None when nothing changed (for example already at the smallest size).
pub fn step(choice: Choice, step: i32, c: &mut Config) -> Option<Redo> {
    let before = c.clone();
    let cycle = |i: usize, n: usize| ((i as i32 + step).rem_euclid(n as i32)) as usize;
    match choice {
        Choice::Typing => c.standard = step != 0 && !c.standard,
        Choice::Theme => {
            let names = themes::names(&themes::load());
            let now = names.iter().position(|n| n.eq_ignore_ascii_case(&c.theme)).unwrap_or(0);
            let i = if step == 0 { 0 } else { cycle(now, names.len()) };
            c.theme = names[i].clone();
        }
        Choice::Font => {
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
        Choice::Size => {
            c.font_size = if step == 0 { DEFAULT_FONT_SIZE } else { (c.font_size.round() + step as f32).clamp(12.0, 40.0) };
        }
        Choice::Spacing => {
            c.line_spacing = if step == 0 {
                DEFAULT_LINE_SPACING
            } else {
                // steps of 0.05, kept exact (1.55, not 1.5500001)
                ((c.line_spacing * 20.0).round() + step as f32).clamp(20.0, 50.0) / 20.0
            };
        }
        Choice::Width => {
            c.width = if step == 0 { DEFAULT_WIDTH } else { ((c.width / 20.0).round() * 20.0 + step as f32 * 20.0).clamp(400.0, 1400.0) };
        }
        Choice::Align => {
            let now = Align::ALL.iter().position(|a| *a == c.align).unwrap_or(0);
            c.align = if step == 0 { Align::Left } else { Align::ALL[cycle(now, Align::ALL.len())] };
        }
        Choice::UiScale => c.ui_scale = scale_step(c.ui_scale, step),
    }
    saved(before, c)
}

/// What the dropdown of a setting offers, and which one is in use now.
pub fn options(choice: Choice, c: &Config) -> (Vec<String>, Option<usize>) {
    let numbers = |list: Vec<f32>, now: f32, decimals: usize| {
        let mut list = list;
        if !list.iter().any(|v| (v - now).abs() < 0.001) {
            list.push(now);
            list.sort_by(f32::total_cmp);
        }
        let i = list.iter().position(|v| (v - now).abs() < 0.001);
        (list.iter().map(|v| format!("{v:.decimals$}")).collect(), i)
    };
    match choice {
        Choice::Typing => (vec!["Vim".into(), "Standard".into()], Some(c.standard as usize)),
        Choice::Theme => {
            let names = themes::names(&themes::load());
            let i = names.iter().position(|n| n.eq_ignore_ascii_case(&c.theme));
            (names, i)
        }
        Choice::Font => {
            let i = if c.font.is_some() { None } else { font_index(&c.typeface) };
            (FONTS.iter().map(|f| f.name.to_string()).collect(), i)
        }
        Choice::Size => numbers((12..=40).map(|v| v as f32).collect(), c.font_size, 0),
        Choice::Spacing => numbers((20..=50).map(|v| v as f32 / 20.0).collect(), c.line_spacing, 2),
        Choice::Width => numbers((10..=35).map(|v| v as f32 * 40.0).collect(), c.width, 0),
        Choice::Align => (Align::ALL.iter().map(|a| a.name().to_string()).collect(), Align::ALL.iter().position(|a| *a == c.align)),
        Choice::UiScale => {
            let mut list = UI_SCALES.to_vec();
            if !list.contains(&c.ui_scale) {
                list.push(c.ui_scale);
                list.sort();
            }
            (list.iter().map(|v| format!("{v}%")).collect(), list.iter().position(|v| *v == c.ui_scale))
        }
    }
}

/// Sets a setting to one of its `options` and saves.
pub fn choose(choice: Choice, value: &str, c: &mut Config) -> Option<Redo> {
    let before = c.clone();
    let number = value.parse::<f32>().ok();
    match choice {
        Choice::Typing => c.standard = value == "Standard",
        Choice::Theme => c.theme = value.to_string(),
        Choice::Font => {
            font_index(value)?;
            c.font = None;
            c.typeface = value.to_string();
        }
        Choice::Size => c.font_size = number?.clamp(12.0, 40.0),
        Choice::Spacing => c.line_spacing = number?.clamp(1.0, 2.5),
        Choice::Width => c.width = number?.clamp(400.0, 1400.0),
        Choice::Align => c.align = Align::parse(value)?,
        Choice::UiScale => c.ui_scale = value.trim_end_matches('%').parse::<u32>().ok()?.clamp(stats::UI_SCALE_MIN, stats::UI_SCALE_MAX),
    }
    saved(before, c)
}

/// Theme, font and sizes back to their defaults (the device name and the
/// backup folder stay: they are not looks).
pub fn reset_page(c: &mut Config) -> Option<Redo> {
    let before = c.clone();
    let d = Config::default();
    c.theme = d.theme;
    c.font = None;
    c.typeface = d.typeface;
    c.font_size = d.font_size;
    c.line_spacing = d.line_spacing;
    c.width = d.width;
    c.align = d.align;
    c.ui_scale = d.ui_scale;
    saved(before, c)
}

/// The device name (empty = the computer's name).
pub fn set_device(text: &str, c: &mut Config) -> Option<Redo> {
    let before = c.clone();
    let name = text.trim();
    c.device = if name.is_empty() { stats::computer_name() } else { name.to_string() };
    saved(before, c)
}

/// The backup folder, typed or chosen (None = no backup). The folder is
/// made if it does not exist yet.
pub fn set_backup_folder(folder: Option<PathBuf>, c: &mut Config) -> Result<Option<Redo>, String> {
    let before = c.clone();
    if let Some(f) = &folder {
        if !f.is_absolute() {
            return Err("write the whole path of the folder, e.g. ~/Proton Drive/Backup".into());
        }
        std::fs::create_dir_all(f).map_err(|e| format!("cannot use that folder: {e}"))?;
    }
    c.backup = folder;
    Ok(saved(before, c))
}

fn saved(before: Config, c: &Config) -> Option<Redo> {
    if *c == before {
        return None;
    }
    c.save();
    Some(Redo { fonts: c.typeface != before.typeface || c.font != before.font, theme: c.theme != before.theme, typing: c.standard != before.standard })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings tests must not write the real settings file.
    fn isolated() -> Config {
        crate::stats::use_temp_config_dir();
        Config::default()
    }

    #[test]
    fn the_interface_size_steps_and_stays_in_range() {
        assert_eq!(scale_step(100, 1), 110);
        assert_eq!(scale_step(110, -1), 100);
        assert_eq!(scale_step(200, 1), 200);
        assert_eq!(scale_step(90, -1), 90);
        assert_eq!(scale_step(133, 1), 140, "a typed size goes to the next one offered");
        assert_eq!(scale_step(175, 0), 100);
        let mut c = isolated();
        assert_eq!(choose(Choice::UiScale, "150%", &mut c), Some(Redo::default()));
        assert_eq!(c.ui_scale, 150);
        assert_eq!(options(Choice::UiScale, &c).1, Some(UI_SCALES.iter().position(|v| *v == 150).unwrap()));
        assert_eq!(crate::stats::Config::parse("ui_scale = 500%").ui_scale, 200);
    }

    #[test]
    fn steps_wrap_stop_and_reset() {
        let mut c = isolated();
        assert_eq!(step(Choice::Theme, -1, &mut c), Some(Redo { fonts: false, theme: true, ..Default::default() }));
        assert_eq!(c.theme, "Paper", "left from the first theme wraps to the last");
        assert_eq!(step(Choice::Font, 1, &mut c), Some(Redo { fonts: true, theme: false, ..Default::default() }));
        assert_eq!(c.typeface, "Literata");
        step(Choice::Size, 1, &mut c);
        assert_eq!(c.font_size, DEFAULT_FONT_SIZE + 1.0);
        step(Choice::Size, 0, &mut c);
        assert_eq!(c.font_size, DEFAULT_FONT_SIZE);
        for _ in 0..3 {
            step(Choice::Spacing, 1, &mut c);
        }
        assert_eq!(c.line_spacing, 1.7);
        for _ in 0..100 {
            step(Choice::Spacing, -1, &mut c);
        }
        assert_eq!(c.line_spacing, 1.0, "stops at the smallest spacing");
        assert_eq!(step(Choice::Spacing, -1, &mut c), None);
        c.device = "Laptop".into();
        reset_page(&mut c);
        let d = Config::default();
        assert_eq!((c.theme.clone(), c.typeface.clone(), c.line_spacing), (d.theme, d.typeface, d.line_spacing));
        assert_eq!(c.device, "Laptop", "reset keeps the device name");
        assert_eq!(Config::load().line_spacing, DEFAULT_LINE_SPACING, "the choices were saved");
    }

    #[test]
    fn alignment_left_center_justify() {
        let mut c = Config::default();
        assert_eq!(describe(Choice::Align, &c).1, "Left  (default)");
        assert_eq!(options(Choice::Align, &c), (vec!["Left".to_string(), "Center".into(), "Justify".into()], Some(0)));
        let mut c2 = c.clone();
        assert!(choose(Choice::Align, "Justify", &mut c2).is_some());
        assert_eq!(c2.align, Align::Justify);
        assert!(choose(Choice::Align, "Sideways", &mut c2).is_none(), "unknown value");
        step(Choice::Align, 1, &mut c);
        assert_eq!(c.align, Align::Center);
        step(Choice::Align, -2, &mut c);
        assert_eq!(c.align, Align::Justify, "wraps around");
        step(Choice::Align, 0, &mut c);
        assert_eq!(c.align, Align::Left, "back to default");
        assert_eq!(Config::parse("align = JUSTIFY\n").align, Align::Justify);
        assert_eq!(Config::parse("align = nonsense\n").align, Align::Left);
    }

    #[test]
    fn dropdown_options_and_choosing() {
        let mut c = isolated();
        let (sizes, now) = options(Choice::Size, &c);
        assert_eq!(sizes[now.unwrap()], "21");
        assert_eq!(choose(Choice::Size, "28", &mut c), Some(Redo::default()));
        assert_eq!(c.font_size, 28.0);
        let (spacing, now) = options(Choice::Spacing, &c);
        assert_eq!(spacing[now.unwrap()], "1.55");
        c.width = 690.0; // a value between the steps is still shown, and chosen
        let (widths, now) = options(Choice::Width, &c);
        assert_eq!(widths[now.unwrap()], "690");
        assert_eq!(choose(Choice::Font, "Lora", &mut c), Some(Redo { fonts: true, theme: false, ..Default::default() }));
        assert_eq!(choose(Choice::Font, "Comic", &mut c), None);
        assert_eq!(choose(Choice::Theme, "Forest", &mut c), Some(Redo { fonts: false, theme: true, ..Default::default() }));
        let (themes, now) = options(Choice::Theme, &c);
        assert_eq!(themes[now.unwrap()], "Forest");
    }

    #[test]
    fn device_name_and_backup_folder() {
        let mut c = isolated();
        assert!(set_device("  Moj PC ", &mut c).is_some());
        assert_eq!(c.device, "Moj PC");
        set_device("", &mut c);
        assert_eq!(c.device, stats::computer_name());
        let folder = crate::project::tests_support::temp_dir("settings-backup").join("Proton Drive");
        assert!(set_backup_folder(Some(folder.clone()), &mut c).unwrap().is_some());
        assert!(folder.is_dir(), "the folder is made");
        assert!(set_backup_folder(Some("relative/path".into()), &mut c).is_err());
        assert_eq!(c.backup.as_deref(), Some(folder.as_path()), "a bad path changes nothing");
        set_backup_folder(None, &mut c).unwrap();
        assert_eq!(c.backup, None);
    }

    #[test]
    fn custom_font_file_leads_back_to_built_in_fonts() {
        let mut c = isolated();
        c.font = Some("/nema/takvog/fonta.ttf".into());
        step(Choice::Font, 1, &mut c);
        assert_eq!((c.font.clone(), c.typeface.as_str()), (None, "EB Garamond"));
        // a missing custom font file never breaks the font setup
        c.font = Some("/nema/takvog/fonta.ttf".into());
        let ctx = egui::Context::default();
        apply_fonts(&ctx, &c);
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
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
                    assert!(fonts.has_glyph(&egui::FontId::proportional(20.0), ch), "{} has no {ch}", f.name);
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
}
