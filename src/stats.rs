//! Word counting, words written today, and the app settings file.
//!
//! Words today = words in all scenes now − words in all scenes when the day
//! started. The start-of-day number is kept per book in
//! `.vwriter/daily.txt` (one line per day: `2026-12-14 48211`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::project::META;

/// Counts words: pieces of text between spaces that contain at least one
/// letter or digit (so "—" alone is not a word). Picture lines are skipped.
pub fn count_words(text: &str) -> usize {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("!["))
        .map(|l| l.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count())
        .sum()
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Start-of-day word totals of one book.
pub struct Daily {
    file: PathBuf,
    pub date: String,
    pub baseline: usize,
}

impl Daily {
    /// A stand-in until the book's words are counted; writes nothing.
    pub fn pending() -> Daily {
        Daily { file: PathBuf::new(), date: today(), baseline: 0 }
    }

    /// Loads today's starting total; if today is new, `current_total`
    /// becomes the start and is written down.
    pub fn load(book_root: &Path, current_total: usize) -> Daily {
        let file = book_root.join(META).join("daily.txt");
        let date = today();
        let text = fs::read_to_string(&file).unwrap_or_default();
        let found = text.lines().rev().find_map(|l| {
            let (d, n) = l.split_once(' ')?;
            (d == date).then(|| n.trim().parse::<usize>().ok()).flatten()
        });
        let mut daily = Daily { file, date, baseline: current_total };
        match found {
            Some(n) => daily.baseline = n,
            None => daily.write_today(&text),
        }
        daily
    }

    fn write_today(&self, old: &str) {
        if self.file.as_os_str().is_empty() {
            return;
        }
        let mut text = old.to_string();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&format!("{} {}\n", self.date, self.baseline));
        if let Some(dir) = self.file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let _ = fs::write(&self.file, text);
    }

    /// Words written today. Starts a new day after midnight.
    pub fn words_today(&mut self, current_total: usize) -> usize {
        let now = today();
        if now != self.date {
            self.date = now;
            self.baseline = current_total;
            let old = fs::read_to_string(&self.file).unwrap_or_default();
            self.write_today(&old);
        }
        current_total.saturating_sub(self.baseline)
    }
}

// ----------------------------------------------------------------------
// Settings
// ----------------------------------------------------------------------

/// App settings, kept in a small text file:
/// Linux `~/.config/vwriter/config.txt`, Windows `%APPDATA%\vwriter\config.txt`.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    /// The book that was open last time.
    pub book: Option<PathBuf>,
    /// The file that was open last time, and the cursor in it.
    pub file: Option<PathBuf>,
    pub line: usize,
    pub col: usize,
    /// Daily goal in words (0 = no goal).
    pub goal: u32,
    /// Text size in points.
    pub font_size: f32,
    /// Width of the text column in points.
    pub width: f32,
    /// Optional .ttf/.otf font file to use instead of the built-in EB Garamond.
    pub font: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config { book: None, file: None, line: 0, col: 0, goal: 0, font_size: 21.0, width: 680.0, font: None }
    }
}

pub fn config_dir() -> PathBuf {
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.unwrap_or_else(std::env::temp_dir).join("vwriter")
}

/// Where new books go when none was opened before:
/// `Documents/Vwriter/Nova knjiga` in your home folder.
pub fn default_book_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join("Vwriter").join("Nova knjiga")
}

impl Config {
    pub fn parse(text: &str) -> Config {
        let mut c = Config::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            let path = || (!value.is_empty()).then(|| PathBuf::from(value));
            match key.trim() {
                "book" => c.book = path(),
                "file" => c.file = path(),
                "line" => c.line = value.parse().unwrap_or(0),
                "col" => c.col = value.parse().unwrap_or(0),
                "goal" => c.goal = value.parse().unwrap_or(0),
                "font_size" => c.font_size = value.parse().unwrap_or(21.0f32).clamp(10.0, 48.0),
                "width" => c.width = value.parse().unwrap_or(680.0f32).clamp(300.0, 2000.0),
                "font" => c.font = path(),
                _ => {}
            }
        }
        c
    }

    pub fn to_text(&self) -> String {
        let p = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        format!(
            "# Vwriter settings\nbook = {}\nfile = {}\nline = {}\ncol = {}\ngoal = {}\nfont_size = {}\nwidth = {}\n\
             # font = /path/to/font.ttf  (empty = built-in EB Garamond)\nfont = {}\n",
            p(&self.book),
            p(&self.file),
            self.line,
            self.col,
            self.goal,
            self.font_size,
            self.width,
            p(&self.font)
        )
    }

    pub fn load() -> Config {
        fs::read_to_string(config_dir().join("config.txt")).map(|t| Config::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = fs::create_dir_all(&dir);
        let _ = write_atomic(&dir.join("config.txt"), self.to_text().as_bytes());
    }
}

/// Writes a file safely: first to a temporary file, then renamed over the
/// old one, so a crash or power cut never leaves a half-written file.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = path.with_file_name(format!(".{name}.vwriter-tmp"));
    fs::write(&tmp, data)?;
    match fs::rename(&tmp, path) {
        Ok(()) => Ok(()),
        Err(_) => {
            // some network drives refuse rename-over: write directly
            let _ = fs::remove_file(&tmp);
            fs::write(path, data)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    #[test]
    fn counts_words_like_a_writer() {
        assert_eq!(count_words(""), 0);
        assert_eq!(count_words("Kao krivac pred sudom, na sjeveru."), 6);
        assert_eq!(count_words("-- Stoj! -- Ko ide?"), 3);
        assert_eq!(count_words("jedan\n\ndva  tri\n"), 3);
        assert_eq!(count_words("Đurđevdan čćžšđ"), 2);
        assert_eq!(count_words("![portrait](images/a.png)\nIme"), 1);
    }

    #[test]
    fn daily_words_from_baseline() {
        let root = temp_dir("daily");
        let mut d = Daily::load(&root, 1000);
        assert_eq!(d.words_today(1000), 0);
        assert_eq!(d.words_today(1250), 250);
        assert_eq!(d.words_today(900), 0, "deleting more than written never goes negative");
        // reopening the same day keeps the morning number
        let mut d2 = Daily::load(&root, 1250);
        assert_eq!(d2.words_today(1300), 300);
        // an old day in the file does not count
        fs::write(root.join(META).join("daily.txt"), "2000-01-01 5\n").unwrap();
        let mut d3 = Daily::load(&root, 77);
        assert_eq!(d3.words_today(80), 3);
    }

    #[test]
    fn config_round_trip() {
        let c = Config {
            book: Some(PathBuf::from("/home/x/Knjiga")),
            file: Some(PathBuf::from("/home/x/Knjiga/chapters/a/b.txt")),
            line: 4,
            col: 7,
            goal: 1500,
            font_size: 22.0,
            width: 700.0,
            font: None,
        };
        assert_eq!(Config::parse(&c.to_text()), c);
        assert_eq!(Config::parse("garbage\ngoal = x"), Config::default());
    }

    #[test]
    fn atomic_write_replaces_file() {
        let root = temp_dir("atomic");
        let f = root.join("a.txt");
        write_atomic(&f, b"one").unwrap();
        write_atomic(&f, b"two").unwrap();
        assert_eq!(fs::read_to_string(&f).unwrap(), "two");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1, "no temp file left behind");
    }
}
