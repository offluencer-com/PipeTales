//! The plot lines of a book (main plot, subplots, a love story, a mystery…),
//! kept in `plots.txt` in the book folder, in the order they are shown:
//!
//! ```text
//! plot: The letters
//! colour: #5b8fd6
//! idea: Who writes to Vladis, and why now?
//!
//! plot: Mira
//! colour: #d4708a
//! ```
//!
//! Which scenes belong to which plot line is written next to each scene
//! (see `meta`), so the plan and the text never drift apart.

use std::fs;
use std::io;
use std::path::Path;

use eframe::egui::Color32;

pub const FILE: &str = "plots.txt";

/// Colours for new plot lines, chosen to stay apart on dark and light themes.
pub const COLOURS: [Color32; 10] = [
    Color32::from_rgb(0xd9, 0x8c, 0x5f), // amber
    Color32::from_rgb(0x5b, 0x8f, 0xd6), // blue
    Color32::from_rgb(0xd4, 0x70, 0x8a), // rose
    Color32::from_rgb(0x6f, 0xb0, 0x7a), // green
    Color32::from_rgb(0x9a, 0x86, 0xc8), // violet
    Color32::from_rgb(0xc9, 0xb0, 0x4f), // gold
    Color32::from_rgb(0x4f, 0xb3, 0xb3), // teal
    Color32::from_rgb(0xc8, 0x57, 0x4d), // red
    Color32::from_rgb(0x8f, 0x9a, 0xa8), // slate
    Color32::from_rgb(0xb0, 0x7d, 0x5a), // brown
];

/// A plot line that is used by scenes but missing from `plots.txt`.
pub const UNLISTED: Color32 = Color32::from_rgb(0x88, 0x88, 0x88);

#[derive(Clone, Debug, PartialEq)]
pub struct PlotLine {
    pub name: String,
    pub colour: Color32,
    /// The main idea, in one line (Dostoevsky's "main idea").
    pub idea: String,
}

pub fn hex(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// Reads `plots.txt` (no file: no plot lines). Names are unique, ignoring case.
pub fn parse(text: &str) -> Vec<PlotLine> {
    let mut out: Vec<PlotLine> = Vec::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_lowercase().as_str() {
            "plot" if !v.is_empty() => {
                if out.iter().any(|p| p.name.to_lowercase() == v.to_lowercase()) {
                    continue;
                }
                let colour = next_colour(&out);
                out.push(PlotLine { name: v.to_string(), colour, idea: String::new() });
            }
            "colour" | "color" => {
                if let (Some(p), Some(c)) = (out.last_mut(), parse_hex(v)) {
                    p.colour = c;
                }
            }
            "idea" => {
                if let Some(p) = out.last_mut() {
                    p.idea = v.to_string();
                }
            }
            _ => {}
        }
    }
    out
}

pub fn to_text(plots: &[PlotLine]) -> String {
    let mut out = String::new();
    for (i, p) in plots.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&format!("plot: {}\ncolour: {}\n", p.name, hex(p.colour)));
        if !p.idea.is_empty() {
            out.push_str(&format!("idea: {}\n", p.idea.replace(['\n', '\r'], " ")));
        }
    }
    out
}

pub fn load(book_root: &Path) -> Vec<PlotLine> {
    fs::read_to_string(book_root.join(FILE)).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(book_root: &Path, plots: &[PlotLine]) -> io::Result<()> {
    crate::stats::write_atomic(&book_root.join(FILE), to_text(plots).as_bytes())
}

/// The book's timeline landmarks (`timeline.txt`): moments every plot line
/// shares, like a full moon or a battle, drawn as a line across the lanes.
pub const TIMELINE: &str = "timeline.txt";

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub name: String,
    /// Its place on the timeline (as a scene's `at:`).
    pub at: f64,
}

/// `mark: Full moon | at: 12` lines; anything else is ignored.
pub fn parse_marks(text: &str) -> Vec<Mark> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        if k.trim().to_lowercase() != "mark" {
            continue;
        }
        let mut parts = v.split('|').map(str::trim);
        let name = parts.next().unwrap_or("").to_string();
        let at = parts.find_map(|p| p.strip_prefix("at:").and_then(|x| x.trim().parse::<f64>().ok())).filter(|x| x.is_finite());
        if let (false, Some(at)) = (name.is_empty(), at) {
            out.push(Mark { name, at });
        }
    }
    out
}

pub fn marks_text(marks: &[Mark]) -> String {
    marks.iter().map(|m| format!("mark: {} | at: {}\n", m.name.replace(['|', '\n', '\r'], " ").trim(), crate::meta::number(m.at))).collect()
}

pub fn load_marks(book_root: &Path) -> Vec<Mark> {
    std::fs::read_to_string(book_root.join(TIMELINE)).map(|t| parse_marks(&t)).unwrap_or_default()
}

/// Writes the landmarks; none left, no file.
pub fn save_marks(book_root: &Path, marks: &[Mark]) -> io::Result<()> {
    let path = book_root.join(TIMELINE);
    if marks.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    crate::stats::write_atomic(&path, marks_text(marks).as_bytes())
}

/// The first colour no plot line has yet (they repeat after ten).
pub fn next_colour(plots: &[PlotLine]) -> Color32 {
    COLOURS.iter().copied().find(|c| !plots.iter().any(|p| p.colour == *c)).unwrap_or(COLOURS[plots.len() % COLOURS.len()])
}

/// Checks a plot line name typed by the user.
pub fn check_name(plots: &[PlotLine], name: &str, except: Option<usize>) -> Result<String, String> {
    let name = name.replace(['|', '\n', '\r'], " ").trim().to_string();
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    let lower = name.to_lowercase();
    if plots.iter().enumerate().any(|(i, p)| Some(i) != except && p.name.to_lowercase() == lower) {
        return Err(format!("there is already a plot line '{name}'"));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn landmarks_read_and_write() {
        let marks = parse_marks("mark: Full moon | at: 12\nmark: Battle|at:-3.5\nmark: no place\nplot: x\n");
        assert_eq!(marks, vec![Mark { name: "Full moon".into(), at: 12.0 }, Mark { name: "Battle".into(), at: -3.5 }]);
        assert_eq!(marks_text(&marks), "mark: Full moon | at: 12\nmark: Battle | at: -3.5\n");
        let dir = crate::project::tests_support::temp_dir("marks");
        save_marks(&dir, &marks).unwrap();
        assert_eq!(load_marks(&dir), marks);
        save_marks(&dir, &[]).unwrap();
        assert!(!dir.join(TIMELINE).exists());
    }

    #[test]
    fn plot_lines_read_and_write() {
        let text = "plot: The letters\ncolour: #5b8fd6\nidea: Who writes?\n\nplot: Mira\n\nplot: mira\nplot: Snow\ncolour: nonsense\n";
        let plots = parse(text);
        assert_eq!(plots.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["The letters", "Mira", "Snow"]);
        assert_eq!(plots[0].colour, Color32::from_rgb(0x5b, 0x8f, 0xd6));
        assert_eq!(plots[0].idea, "Who writes?");
        // plot lines without a colour get ones not used yet
        assert_ne!(plots[1].colour, plots[0].colour);
        assert_ne!(plots[2].colour, plots[1].colour);
        assert_eq!(parse(&to_text(&plots)), plots, "written and read back the same");
        assert!(parse("").is_empty());

        assert_eq!(check_name(&plots, "  New | one ", None).unwrap(), "New   one");
        assert!(check_name(&plots, "MIRA", None).is_err());
        assert_eq!(check_name(&plots, "mira", Some(1)).unwrap(), "mira", "renaming itself is fine");
        assert!(check_name(&plots, " ", None).is_err());
        assert_eq!(parse_hex("#FFaa00"), Some(Color32::from_rgb(255, 170, 0)));
        assert_eq!(parse_hex("#ffaa0"), None);
        assert_eq!(parse_hex("#ššš"), None);
    }

    #[test]
    fn colours_do_not_repeat_until_all_are_used() {
        let mut plots = Vec::new();
        for i in 0..COLOURS.len() {
            let c = next_colour(&plots);
            assert!(!plots.iter().any(|p: &PlotLine| p.colour == c));
            plots.push(PlotLine { name: i.to_string(), colour: c, idea: String::new() });
        }
        let _ = next_colour(&plots); // the eleventh repeats one, without a panic
    }
}
