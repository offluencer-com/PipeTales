//! Your own colour themes, made in Settings › Page › Theme › New theme…
//! Each one has a name and four colours; they are kept in `themes.txt` in
//! the settings folder (a plain text file you can copy to another computer):
//!
//! ```text
//! [Night sea]
//! background = #101820
//! tree = #16202a
//! text = #d0d8e0
//! accent = #c9a86a
//! ```

use std::fs;

use eframe::egui::Color32;

use crate::stats::{config_dir, write_atomic};
use crate::view::theme::{self, THEMES, Theme};

/// The four colours, in this order everywhere.
pub const PARTS: [&str; 4] = ["Background", "Tree", "Text", "Accent"];
const KEYS: [&str; 4] = ["background", "tree", "text", "accent"];

#[derive(Clone, Debug, PartialEq)]
pub struct CustomTheme {
    pub name: String,
    pub colors: [Color32; 4],
}

impl CustomTheme {
    /// A new theme starts from the colours of `from`.
    pub fn from_theme(name: &str, from: Theme) -> CustomTheme {
        CustomTheme { name: name.to_string(), colors: [from.bg, from.panel, from.text, from.accent] }
    }

    pub fn theme(&self) -> Theme {
        let [bg, panel, text, accent] = self.colors;
        theme::derive(bg, panel, text, accent)
    }
}

pub fn load() -> Vec<CustomTheme> {
    parse(&fs::read_to_string(config_dir().join("themes.txt")).unwrap_or_default())
}

pub fn save(list: &[CustomTheme]) -> Result<(), String> {
    let dir = config_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    write_atomic(&dir.join("themes.txt"), to_text(list).as_bytes()).map_err(|e| e.to_string())
}

/// Reads `themes.txt`; a broken line or colour is skipped, never fatal.
pub fn parse(text: &str) -> Vec<CustomTheme> {
    let mut out: Vec<CustomTheme> = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = name.trim();
            if !name.is_empty() && !exists(&out, name) {
                // a new theme starts as Dark, so a missing colour is never black
                out.push(CustomTheme::from_theme(name, THEMES[0]));
            }
            continue;
        }
        let (Some(t), Some((key, value))) = (out.last_mut(), line.split_once('=')) else { continue };
        if let (Some(i), Some(c)) = (KEYS.iter().position(|k| *k == key.trim()), parse_hex(value)) {
            t.colors[i] = c;
        }
    }
    out
}

pub fn to_text(list: &[CustomTheme]) -> String {
    let mut s = String::from("# Your own colour themes (Settings › Page › Theme)\n");
    for t in list {
        s.push_str(&format!("\n[{}]\n", t.name));
        for (key, c) in KEYS.iter().zip(t.colors) {
            s.push_str(&format!("{key} = {}\n", hex(c)));
        }
    }
    s
}

/// "#1d1d20"
pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// "#1d1d20", "1d1d20" or "#abc".
pub fn parse_hex(text: &str) -> Option<Color32> {
    let h = text.trim().trim_start_matches('#');
    let h: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let v = u32::from_str_radix(&h, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

fn exists(list: &[CustomTheme], name: &str) -> bool {
    list.iter().any(|t| t.name.eq_ignore_ascii_case(name))
}

/// Every theme name: the built-in ones, then yours.
pub fn names(custom: &[CustomTheme]) -> Vec<String> {
    THEMES.iter().map(|t| t.name.to_string()).chain(custom.iter().map(|t| t.name.clone())).collect()
}

/// The theme with this name (built-in or yours).
pub fn find(name: &str, custom: &[CustomTheme]) -> Option<Theme> {
    THEMES
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(name))
        .copied()
        .or_else(|| custom.iter().find(|t| t.name.eq_ignore_ascii_case(name)).map(CustomTheme::theme))
}

pub fn is_built_in(name: &str) -> bool {
    THEMES.iter().any(|t| t.name.eq_ignore_ascii_case(name))
}

/// Why this name cannot be used for a theme (`old` = the theme's own name
/// while it is being edited).
pub fn name_problem(name: &str, old: Option<&str>, custom: &[CustomTheme]) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return Some("give the theme a name".into());
    }
    if name.contains(['[', ']', '\n']) {
        return Some("a theme name cannot contain [ or ]".into());
    }
    let same = old.is_some_and(|o| o.eq_ignore_ascii_case(name));
    if !same && (is_built_in(name) || exists(custom, name)) {
        return Some(format!("there is already a theme called “{name}”"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn themes_file_round_trip_and_broken_lines() {
        let list = vec![
            CustomTheme { name: "Night sea".into(), colors: [Color32::from_rgb(16, 24, 32), Color32::from_rgb(22, 32, 42), Color32::WHITE, Color32::GOLD] },
            CustomTheme::from_theme("Paper 2", THEMES[3]),
        ];
        assert_eq!(parse(&to_text(&list)), list);
        let odd = parse("text = #fff\n[A]\ntext = #abc\nbackground = nope\nwhat\n[a]\n[]\n[B]\naccent=#00ff00");
        assert_eq!(odd.len(), 2, "same name twice and an empty name are skipped");
        assert_eq!(odd[0].colors[2], Color32::from_rgb(0xaa, 0xbb, 0xcc));
        assert_eq!(odd[0].colors[0], THEMES[0].bg, "a bad colour keeps the starting one");
        assert_eq!(odd[1].colors[3], Color32::from_rgb(0, 255, 0));
    }

    #[test]
    fn names_finding_and_name_checks() {
        let custom = parse("[Night sea]\nbackground = #ffffff");
        assert_eq!(names(&custom), vec!["Dark", "Wood", "Forest", "Paper", "Night sea"]);
        assert_eq!(find("paper", &custom), Some(THEMES[3]));
        let night = find("Night sea", &custom).unwrap();
        assert!(!night.dark, "a white background makes a light theme");
        assert_eq!(find("Neon", &custom), None);
        assert!(name_problem("Dark", None, &custom).is_some());
        assert!(name_problem("night SEA", None, &custom).is_some());
        assert!(name_problem("Night sea", Some("Night sea"), &custom).is_none(), "keeping its own name");
        assert!(name_problem("  ", None, &custom).is_some());
        assert!(name_problem("Moja tema", None, &custom).is_none());
    }

    #[test]
    fn built_in_themes_are_close_to_their_four_colours() {
        // the rule that makes your themes look as finished as ours
        for t in THEMES {
            let d = theme::derive(t.bg, t.panel, t.text, t.accent);
            assert_eq!(d.dark, t.dark, "{}", t.name);
            let near = |a: Color32, b: Color32| (a.r() as i32 - b.r() as i32).abs() < 40 && (a.g() as i32 - b.g() as i32).abs() < 40;
            assert!(near(d.faint, t.faint), "{}: faint", t.name);
            assert!(near(d.row, t.row), "{}: row", t.name);
        }
    }
}
