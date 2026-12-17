//! Word counting, words written today, and the app settings file.
//!
//! Words today = words in all scenes now − words in all scenes when the day
//! started. The start-of-day number is kept per book and per device in
//! `.vwriter/daily/<device>.txt` (one line per day: `2026-12-14 48211`), so
//! two computers sharing a book never write the same file.

use std::fs;
use std::path::{Path, PathBuf};

use crate::project::META;

/// Counts words: pieces of text between spaces that contain at least one
/// letter or digit (so "—" alone is not a word). Picture lines are skipped.
pub fn count_words(text: &str) -> usize {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("![") && !crate::meta::is_meta_line(l))
        .map(words_in_line)
        .sum()
}

/// Words in one line: pieces between spaces with a letter or digit in
/// them. Plain (ASCII) letters and spaces are checked byte by byte, which
/// is fast; only other characters are decoded.
fn words_in_line(line: &str) -> usize {
    let mut count = 0;
    let mut in_word = false;
    let mut has_letter = false;
    for c in line.chars() {
        let space = if c.is_ascii() { c.is_ascii_whitespace() } else { c.is_whitespace() };
        if space {
            if in_word && has_letter {
                count += 1;
            }
            in_word = false;
            has_letter = false;
        } else {
            in_word = true;
            if !has_letter {
                has_letter = if c.is_ascii() { c.is_ascii_alphanumeric() } else { c.is_alphanumeric() };
            }
        }
    }
    count + usize::from(in_word && has_letter)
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
    pub fn load(book_root: &Path, device: &str, current_total: usize) -> Daily {
        let dir = book_root.join(META).join("daily");
        let file = dir.join(format!("{}.txt", crate::history::safe_name(device)));
        // books from before 0.4 had one file for all devices: it becomes this device's
        let old = book_root.join(META).join("daily.txt");
        if !file.exists() && old.is_file() {
            let _ = fs::create_dir_all(&dir);
            let _ = fs::rename(&old, &file);
        }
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
        let _ = write_atomic(&self.file, text.as_bytes());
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

/// The interface size can go from 90% to 200%.
pub const UI_SCALE_MIN: u32 = 90;
pub const UI_SCALE_MAX: u32 = 200;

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
    /// Optional .ttf/.otf font file; when set it is used instead of `typeface`.
    pub font: Option<PathBuf>,
    /// Name of a built-in font (see `settings::FONTS`).
    pub typeface: String,
    /// Colour theme: a built-in one or yours (see `themes.rs`).
    pub theme: String,
    /// Name of this computer, used in the book's history and daily logs.
    pub device: String,
    /// Folder the book is backed up into (None = no backup).
    pub backup: Option<PathBuf>,
    /// Last finished backup: (seconds, book folder).
    pub last_backup: Option<(i64, PathBuf)>,
    /// Distance between lines, as a multiple of the font size.
    pub line_spacing: f32,
    /// Standard typing (like Word) instead of Vim keys.
    pub standard: bool,
    /// How the lines of a paragraph sit while you write.
    pub align: Align,
    /// The size of the whole interface, in percent (per computer: a laptop
    /// and a big screen want different sizes).
    pub ui_scale: u32,
}

/// Text alignment while writing (only the look: the file stays the same).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Center,
    /// Both edges straight, like a printed book.
    Justify,
}

impl Align {
    pub const ALL: [Align; 3] = [Align::Left, Align::Center, Align::Justify];

    pub fn name(self) -> &'static str {
        match self {
            Align::Left => "Left",
            Align::Center => "Center",
            Align::Justify => "Justify",
        }
    }

    pub fn parse(s: &str) -> Option<Align> {
        Align::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(s.trim()))
    }
}

pub const DEFAULT_FONT_SIZE: f32 = 21.0;
pub const DEFAULT_WIDTH: f32 = 680.0;
pub const DEFAULT_LINE_SPACING: f32 = 1.55;

impl Default for Config {
    fn default() -> Self {
        Config {
            book: None,
            file: None,
            line: 0,
            col: 0,
            goal: 0,
            font_size: DEFAULT_FONT_SIZE,
            width: DEFAULT_WIDTH,
            font: None,
            typeface: crate::settings::FONTS[0].name.to_string(),
            theme: crate::view::theme::THEMES[0].name.to_string(),
            line_spacing: DEFAULT_LINE_SPACING,
            device: String::new(),
            backup: None,
            last_backup: None,
            align: Align::Left,
            standard: false,
            ui_scale: 100,
        }
    }
}

#[cfg(test)]
thread_local! {
    static TEST_CONFIG_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Tests: this thread uses its own empty settings folder.
#[cfg(test)]
pub fn use_temp_config_dir() {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = crate::project::tests_support::temp_dir(&format!("config-{n}"));
    TEST_CONFIG_DIR.with(|d| *d.borrow_mut() = Some(dir));
}

pub fn config_dir() -> PathBuf {
    #[cfg(test)]
    {
        // tests never touch the real settings file
        return TEST_CONFIG_DIR
            .with(|d| d.borrow().clone())
            .unwrap_or_else(|| std::env::temp_dir().join("vwriter-test-config"));
    }
    #[allow(unreachable_code)]
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    settings_dir_in(&base.unwrap_or_else(std::env::temp_dir))
}

/// `<base>/pipetales`, made from `<base>/vwriter` the first time.
fn settings_dir_in(base: &Path) -> PathBuf {
    let dir = base.join(crate::ID);
    // the app was called Vwriter before 0.6: bring its settings along once
    let old = base.join("vwriter");
    if !dir.exists() && old.is_dir() {
        let _ = copy_dir(&old, &dir);
    }
    dir
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), target)?;
        }
    }
    Ok(())
}

/// Where new books go when none was opened before:
/// `Documents/PipeTales/My Book` in your home folder.
pub fn default_book_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    home.join("Documents").join(crate::NAME).join("My Book")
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
                "font_size" => c.font_size = value.parse().unwrap_or(DEFAULT_FONT_SIZE).clamp(10.0, 48.0),
                "width" => c.width = value.parse().unwrap_or(DEFAULT_WIDTH).clamp(300.0, 2000.0),
                "line_spacing" => c.line_spacing = value.parse().unwrap_or(DEFAULT_LINE_SPACING).clamp(1.0, 3.0),
                "font" => c.font = path(),
                "typeface" if crate::settings::font_index(value).is_some() => c.typeface = value.to_string(),
                "theme" if crate::themes::find(value, &crate::themes::load()).is_some() => c.theme = value.to_string(),
                "device" => c.device = value.to_string(),
                "typing" => c.standard = value.eq_ignore_ascii_case("standard"),
                "align" => c.align = Align::parse(value).unwrap_or_default(),
                "ui_scale" => c.ui_scale = value.trim_end_matches('%').trim().parse().unwrap_or(100).clamp(UI_SCALE_MIN, UI_SCALE_MAX),
                "backup" => c.backup = path(),
                "last_backup" => {
                    c.last_backup = value.split_once(' ').and_then(|(t, b)| Some((t.parse().ok()?, PathBuf::from(b))));
                }
                _ => {}
            }
        }
        if c.device.trim().is_empty() {
            c.device = computer_name();
        }
        c
    }

    pub fn to_text(&self) -> String {
        let p = |p: &Option<PathBuf>| p.as_ref().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        format!(
            "# PipeTales settings (also changed from the Settings button in the tree)\nbook = {}\nfile = {}\nline = {}\n\
             col = {}\ngoal = {}\n# vim or standard (like Word)\ntyping = {}\n# left, center or justify (both edges straight, like a book)\nalign = {}\ntheme = {}\ntypeface = {}\nfont_size = {}\nline_spacing = {}\nwidth = {}\n\
             # the whole interface, in percent ({UI_SCALE_MIN}–{UI_SCALE_MAX}; also Ctrl+= / Ctrl+- / Ctrl+0)\nui_scale = {}\n\
             # font = /path/to/font.ttf  (empty = the typeface above)\nfont = {}\n\
             # this computer's name (shown in the history of a scene)\ndevice = {}\n\
             # the book is copied into this folder on every close and on Space b\nbackup = {}\nlast_backup = {}\n",
            p(&self.book),
            p(&self.file),
            self.line,
            self.col,
            self.goal,
            if self.standard { "standard" } else { "vim" },
            self.align.name().to_lowercase(),
            self.theme,
            self.typeface,
            self.font_size,
            self.line_spacing,
            self.width,
            self.ui_scale,
            p(&self.font),
            self.device,
            p(&self.backup),
            self.last_backup.as_ref().map(|(t, b)| format!("{t} {}", b.to_string_lossy())).unwrap_or_default(),
        )
    }

    pub fn load() -> Config {
        fs::read_to_string(config_dir().join("config.txt")).map(|t| Config::parse(&t)).unwrap_or_else(|_| Config::parse(""))
    }

    pub fn save(&self) {
        let dir = config_dir();
        let _ = fs::create_dir_all(&dir);
        let _ = write_atomic(&dir.join("config.txt"), self.to_text().as_bytes());
    }
}

/// The computer's name (host name), or "Computer" when it cannot be found.
pub fn computer_name() -> String {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        ["/etc/hostname", "/proc/sys/kernel/hostname"]
            .iter()
            .find_map(|f| fs::read_to_string(f).ok())
            .or_else(|| std::env::var("HOSTNAME").ok())
    };
    name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Computer".into())
}

/// "~/x" → the home folder + "/x".
pub fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(|h| PathBuf::from(h).join(rest))
            .unwrap_or_else(|| PathBuf::from(path)),
        None => PathBuf::from(path),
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

    #[test]
    fn quick_word_count_agrees_with_the_plain_one() {
        let plain = |l: &str| l.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count();
        let letters: Vec<char> = "ab šđ—–-… \t\u{a0}\u{2009}\u{3000}1.,!?«»ЧΣ\u{feff}\u{200b}".chars().collect();
        let mut seed: u32 = 3;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 8) as usize % n
        };
        for _ in 0..5000 {
            let line: String = (0..next(40)).map(|_| letters[next(letters.len())]).collect();
            assert_eq!(words_in_line(&line), plain(&line), "{line:?}");
        }
    }

    #[test]
    fn settings_of_vwriter_come_along_once() {
        let base = crate::project::tests_support::temp_dir("settings-move");
        fs::create_dir_all(base.join("vwriter/devices")).unwrap();
        fs::write(base.join("vwriter/config.txt"), "book = /x\n").unwrap();
        fs::write(base.join("vwriter/devices/a.txt"), "a").unwrap();
        let dir = settings_dir_in(&base);
        assert_eq!(dir, base.join("pipetales"));
        assert_eq!(fs::read_to_string(dir.join("config.txt")).unwrap(), "book = /x\n");
        assert!(dir.join("devices/a.txt").is_file());
        assert!(base.join("vwriter/config.txt").is_file(), "the old folder stays (an older version may still run)");
        // later changes are never overwritten by the old folder
        fs::write(dir.join("config.txt"), "book = /y\n").unwrap();
        settings_dir_in(&base);
        assert_eq!(fs::read_to_string(dir.join("config.txt")).unwrap(), "book = /y\n");
    }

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
        assert_eq!(count_words("%% pov: Vladis\n%% summary: four words right here\nJedna dvije"), 2);
    }

    #[test]
    fn daily_words_from_baseline() {
        let root = temp_dir("daily");
        let mut d = Daily::load(&root, "Laptop", 1000);
        assert_eq!(d.words_today(1000), 0);
        assert_eq!(d.words_today(1250), 250);
        assert_eq!(d.words_today(900), 0, "deleting more than written never goes negative");
        // reopening the same day keeps the morning number
        let mut d2 = Daily::load(&root, "Laptop", 1250);
        assert_eq!(d2.words_today(1300), 300);
        // an old day in the file does not count
        fs::write(root.join(META).join("daily/Laptop.txt"), "2000-01-01 5\n").unwrap();
        let mut d3 = Daily::load(&root, "Laptop", 77);
        assert_eq!(d3.words_today(80), 3);
        // another device has its own file and its own morning number
        let mut pc = Daily::load(&root, "PC", 500);
        assert_eq!(pc.words_today(510), 10);
        assert!(root.join(META).join("daily/PC.txt").is_file());
    }

    #[test]
    fn old_daily_file_moves_to_this_device() {
        let root = temp_dir("daily-old");
        fs::create_dir_all(root.join(META)).unwrap();
        fs::write(root.join(META).join("daily.txt"), format!("{} 100\n", today())).unwrap();
        let mut d = Daily::load(&root, "Laptop", 150);
        assert_eq!(d.words_today(150), 50, "this morning's number is kept");
        assert!(!root.join(META).join("daily.txt").exists());
        assert!(root.join(META).join("daily/Laptop.txt").is_file());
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
            typeface: "Literata".into(),
            theme: "Paper".into(),
            line_spacing: 1.8,
            device: "Vidan PC".into(),
            backup: Some(PathBuf::from("/home/x/Proton Drive/Backup")),
            last_backup: Some((1_800_000_000, PathBuf::from("/home/x/Knjiga"))),
            standard: true,
            align: Align::Justify,
            ui_scale: 125,
        };
        assert_eq!(Config::parse(&c.to_text()), c);
        assert_eq!(Config::parse("garbage\ngoal = x"), Config { device: computer_name(), ..Config::default() });
        assert!(!Config::parse("").device.is_empty(), "the device gets the computer's name");
        // unknown names and wild numbers fall back to safe values
        let c = Config::parse("theme = Neon\ntypeface = Comic\nline_spacing = 99\nfont_size = 1");
        assert_eq!((c.theme.as_str(), c.typeface.as_str()), ("Dark", "EB Garamond"));
        assert_eq!((c.line_spacing, c.font_size), (3.0, 10.0));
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
