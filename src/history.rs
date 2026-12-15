//! Scene history: earlier versions of every text file of the book, so a
//! wrong key, a bad paste or a bad day never costs a chapter.
//!
//! ```text
//! .vwriter/history/
//!   objects/3f9a….txt   every distinct text is kept once, named by its content
//!   Laptop.log          one line per version written on this device:
//!                       seconds <tab> object <tab> words <tab> path in the book
//! ```
//!
//! Each device writes only its own log, so two computers that share the book
//! (backup, sync) never change the same file. The same text is stored once,
//! however many versions point to it.
//!
//! Cleaning (`prune`): every version of the last 2 days, then the last one
//! of each day for 30 days, then the last one of each week, forever.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, TimeZone};

use crate::project::META;
use crate::stats::{count_words, write_atomic};

pub const HISTORY: &str = "history";
const OBJECTS: &str = "objects";
const DAY: i64 = 24 * 3600;
/// Every version younger than this is kept.
const KEEP_ALL: i64 = 2 * DAY;
/// Up to this age one version per day is kept; after it one per week.
const KEEP_DAILY: i64 = KEEP_ALL + 30 * DAY;

/// One saved version of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    /// Seconds since 1970 (UTC).
    pub time: i64,
    pub object: String,
    pub words: usize,
    /// Path inside the book, with '/' on every system.
    pub path: String,
    pub device: String,
}

pub struct History {
    dir: PathBuf,
    device: String,
    /// Last object written for each path by this device (read on first use).
    last: Option<HashMap<String, String>>,
}

/// The current time in seconds.
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// A name that is safe as a file name on every system.
pub fn safe_name(name: &str) -> String {
    let s: String = name
        .trim()
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if s.trim_matches('-').is_empty() { "device".into() } else { s }
}

/// 64-bit FNV-1a: a small, fast fingerprint of the text.
fn fingerprint(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Path inside the book with '/' (None for files outside the book).
pub fn rel_path(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    (!parts.is_empty() && parts[0] != META).then(|| parts.join("/"))
}

impl History {
    pub fn new(book_root: &Path, device: &str) -> History {
        History { dir: book_root.join(META).join(HISTORY), device: safe_name(device), last: None }
    }

    fn log_file(&self) -> PathBuf {
        self.dir.join(format!("{}.log", self.device))
    }

    fn object_file(&self, object: &str) -> PathBuf {
        self.dir.join(OBJECTS).join(format!("{object}.txt"))
    }

    /// Saves `text` as a new version of `rel` unless it is the same as the
    /// last one. Returns true when a version was written.
    pub fn record(&mut self, rel: &str, text: &str, time: i64) -> io::Result<bool> {
        if self.last.is_none() {
            let mut last = HashMap::new();
            for v in read_log(&self.log_file(), &self.device) {
                last.insert(v.path, v.object);
            }
            self.last = Some(last);
        }
        let previous = self.last.as_ref().and_then(|l| l.get(rel)).cloned();
        if previous.is_none() && text.trim().is_empty() {
            return Ok(false); // a new empty file: nothing worth keeping yet
        }
        if let Some(p) = &previous
            && fs::read(self.object_file(p)).is_ok_and(|old| old == text.as_bytes())
        {
            return Ok(false);
        }
        let object = self.store(text)?;
        let line = format!("{time}\t{object}\t{}\t{rel}\n", count_words(text));
        let mut f = fs::OpenOptions::new().create(true).append(true).open(self.log_file())?;
        f.write_all(line.as_bytes())?;
        if let Some(l) = self.last.as_mut() {
            l.insert(rel.to_string(), object);
        }
        Ok(true)
    }

    /// Writes the text once; returns its object name.
    fn store(&self, text: &str) -> io::Result<String> {
        fs::create_dir_all(self.dir.join(OBJECTS))?;
        let base = format!("{:016x}", fingerprint(text.as_bytes()));
        let mut name = base.clone();
        let mut i = 2;
        loop {
            match fs::read(self.object_file(&name)) {
                Ok(old) if old == text.as_bytes() => return Ok(name),
                Ok(_) => {
                    // two different texts with the same fingerprint (very rare)
                    name = format!("{base}-{i}");
                    i += 1;
                }
                Err(_) => {
                    write_atomic(&self.object_file(&name), text.as_bytes())?;
                    return Ok(name);
                }
            }
        }
    }

    /// Every version of `rel` from every device, newest first.
    pub fn versions(&self, rel: &str) -> Vec<Version> {
        let mut out: Vec<Version> = self.all_versions().into_iter().filter(|v| v.path == rel).collect();
        out.sort_by_key(|v| std::cmp::Reverse(v.time));
        out
    }

    fn all_versions(&self) -> Vec<Version> {
        let Ok(read) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out = Vec::new();
        for e in read.filter_map(Result::ok) {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(device) = name.strip_suffix(".log") {
                out.extend(read_log(&e.path(), device));
            }
        }
        out
    }

    /// The text of one version.
    pub fn read(&self, v: &Version) -> io::Result<String> {
        fs::read_to_string(self.object_file(&v.object))
    }

    /// A file or folder got a new path: its versions follow it (in this
    /// device's log).
    pub fn rename(&mut self, from: &str, to: &str) -> io::Result<()> {
        let file = self.log_file();
        let Ok(text) = fs::read_to_string(&file) else { return Ok(()) };
        let mut changed = false;
        let mut out = String::with_capacity(text.len());
        for line in text.lines() {
            let mut parts: Vec<&str> = line.splitn(4, '\t').collect();
            let new_path;
            if let Some(p) = parts.get(3).copied() {
                let moved = if p == from {
                    Some(to.to_string())
                } else {
                    p.strip_prefix(from).filter(|rest| rest.starts_with('/')).map(|rest| format!("{to}{rest}"))
                };
                if let Some(n) = moved {
                    new_path = n;
                    parts[3] = &new_path;
                    changed = true;
                }
            }
            out.push_str(&parts.join("\t"));
            out.push('\n');
        }
        self.last = None;
        if changed { write_atomic(&file, out.as_bytes()) } else { Ok(()) }
    }

    /// Thins out old versions of this device (see the module docs) and
    /// deletes texts no log needs any more. Returns how many versions went.
    pub fn prune(&mut self, time: i64) -> io::Result<usize> {
        let file = self.log_file();
        let versions = read_log(&file, &self.device);
        let keep = keep_set(&versions, time);
        let removed = versions.len() - keep.len();
        if removed > 0 {
            let mut out = String::new();
            for (i, v) in versions.iter().enumerate() {
                if keep.contains(&i) {
                    out.push_str(&format!("{}\t{}\t{}\t{}\n", v.time, v.object, v.words, v.path));
                }
            }
            write_atomic(&file, out.as_bytes())?;
            self.last = None;
        }
        // texts no device points to any more (older than a day, so a text
        // whose log line is still on its way from another device stays)
        let used: HashSet<String> = self.all_versions().into_iter().map(|v| v.object).collect();
        if let Ok(read) = fs::read_dir(self.dir.join(OBJECTS)) {
            for e in read.filter_map(Result::ok) {
                let name = e.file_name().to_string_lossy().to_string();
                let Some(object) = name.strip_suffix(".txt") else { continue };
                let old = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|m| m.elapsed().ok())
                    .is_some_and(|age| age.as_secs() > DAY as u64);
                if !used.contains(object) && old {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
        Ok(removed)
    }
}

fn read_log(file: &Path, device: &str) -> Vec<Version> {
    let text = fs::read_to_string(file).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut p = line.splitn(4, '\t');
            let time = p.next()?.parse().ok()?;
            let object = p.next()?.to_string();
            let words = p.next()?.parse().ok()?;
            let path = p.next()?.to_string();
            Some(Version { time, object, words, path, device: device.to_string() })
        })
        .collect()
}

/// Which versions (indexes) the cleaning rule keeps.
fn keep_set(versions: &[Version], time: i64) -> HashSet<usize> {
    // for each path and each day / week: the newest version
    let mut newest: HashMap<(String, i32, u32, bool), usize> = HashMap::new();
    let mut keep = HashSet::new();
    let mut last_of_path: HashMap<&str, usize> = HashMap::new();
    for (i, v) in versions.iter().enumerate() {
        let age = time - v.time;
        match last_of_path.get(v.path.as_str()) {
            Some(&j) if versions[j].time > v.time => {}
            _ => {
                last_of_path.insert(&v.path, i);
            }
        }
        if age < KEEP_ALL {
            keep.insert(i);
            continue;
        }
        let date = Local.timestamp_opt(v.time, 0).single().map(|d| d.date_naive()).unwrap_or_default();
        let key = if age < KEEP_DAILY {
            (v.path.clone(), date.year(), date.ordinal(), false)
        } else {
            let w = date.iso_week();
            (v.path.clone(), w.year(), w.week(), true)
        };
        match newest.get(&key) {
            Some(&j) if versions[j].time >= v.time => {}
            _ => {
                newest.insert(key, i);
            }
        }
    }
    keep.extend(newest.values());
    // the newest version of every file always stays
    keep.extend(last_of_path.values());
    keep
}

/// "today 14:32", "yesterday 09:10", "Mon 12 Dec 18:44", "3 Mar 2025 10:00".
pub fn when(time: i64, now: i64) -> String {
    let (Some(t), Some(n)) = (Local.timestamp_opt(time, 0).single(), Local.timestamp_opt(now, 0).single()) else {
        return String::new();
    };
    let days = (n.date_naive() - t.date_naive()).num_days();
    match days {
        0 => t.format("today %H:%M").to_string(),
        1 => t.format("yesterday %H:%M").to_string(),
        2..=6 => t.format("%a %-d %b %H:%M").to_string(),
        _ if t.year() == n.year() => t.format("%-d %b %H:%M").to_string(),
        _ => t.format("%-d %b %Y %H:%M").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    #[test]
    fn same_text_is_kept_once() {
        let root = temp_dir("history-once");
        let mut h = History::new(&root, "Laptop");
        assert!(!h.record("chapters/a/s.txt", "  \n", 100).unwrap(), "an empty new file is not a version");
        assert!(h.record("chapters/a/s.txt", "jedan dva\n", 100).unwrap());
        assert!(!h.record("chapters/a/s.txt", "jedan dva\n", 200).unwrap(), "unchanged: no new version");
        assert!(h.record("chapters/a/s.txt", "jedan dva tri\n", 300).unwrap());
        assert!(h.record("chapters/a/s.txt", "jedan dva\n", 400).unwrap(), "back to an old text: a version");
        assert!(h.record("ideas/x.txt", "jedan dva\n", 500).unwrap());
        let v = h.versions("chapters/a/s.txt");
        assert_eq!(v.iter().map(|v| v.time).collect::<Vec<_>>(), vec![400, 300, 100]);
        assert_eq!(v[1].words, 3);
        assert_eq!(h.read(&v[1]).unwrap(), "jedan dva tri\n");
        let objects = fs::read_dir(root.join(".vwriter/history/objects")).unwrap().count();
        assert_eq!(objects, 2, "the same text is stored once");
        // a new History (next start of the app) knows the last version
        let mut h2 = History::new(&root, "Laptop");
        assert!(!h2.record("chapters/a/s.txt", "jedan dva\n", 600).unwrap());
    }

    #[test]
    fn every_device_writes_its_own_log() {
        let root = temp_dir("history-devices");
        let mut laptop = History::new(&root, "Laptop");
        let mut pc = History::new(&root, "my PC");
        laptop.record("s.txt", "a\n", 1).unwrap();
        pc.record("s.txt", "b\n", 2).unwrap();
        assert!(root.join(".vwriter/history/Laptop.log").is_file());
        assert!(root.join(".vwriter/history/my-PC.log").is_file());
        let v = laptop.versions("s.txt");
        assert_eq!(v.iter().map(|v| v.device.as_str()).collect::<Vec<_>>(), vec!["my-PC", "Laptop"]);
    }

    #[test]
    fn versions_follow_a_rename() {
        let root = temp_dir("history-rename");
        let mut h = History::new(&root, "d");
        h.record("chapters/Prvo/s.txt", "a\n", 1).unwrap();
        h.record("chapters/Prvo2/x.txt", "b\n", 2).unwrap();
        h.rename("chapters/Prvo", "chapters/Polazak").unwrap();
        assert_eq!(h.versions("chapters/Polazak/s.txt").len(), 1);
        assert_eq!(h.versions("chapters/Prvo2/x.txt").len(), 1, "a similar name is not touched");
        h.rename("chapters/Polazak/s.txt", "chapters/Polazak/Jutro.txt").unwrap();
        assert_eq!(h.versions("chapters/Polazak/Jutro.txt").len(), 1);
        assert!(!h.record("chapters/Polazak/Jutro.txt", "a\n", 3).unwrap());
    }

    #[test]
    fn cleaning_keeps_recent_daily_and_weekly() {
        let root = temp_dir("history-prune");
        let mut h = History::new(&root, "d");
        let now = 1_800_000_000;
        let hour = 3600;
        let mut t = now - 200 * DAY;
        let mut n = 0;
        // a version every 6 hours for 200 days
        while t < now {
            h.record("s.txt", &format!("text {n}\n"), t).unwrap();
            t += 6 * hour;
            n += 1;
        }
        h.record("other.txt", "old\n", now - 300 * DAY).unwrap();
        let removed = h.prune(now).unwrap();
        assert!(removed > 0);
        let v = h.versions("s.txt");
        let recent = v.iter().filter(|v| now - v.time < KEEP_ALL).count();
        assert_eq!(recent, 7, "every version of the last 2 days (6, 12 … 42 hours old)");
        let daily = v.iter().filter(|v| (KEEP_ALL..KEEP_DAILY).contains(&(now - v.time))).count();
        assert!((29..=31).contains(&daily), "about one per day for 30 days, got {daily}");
        let weekly = v.iter().filter(|v| now - v.time >= KEEP_DAILY).count();
        assert!((23..=25).contains(&weekly), "one per week after that, got {weekly}");
        assert_eq!(h.versions("other.txt").len(), 1, "the only version of a file stays");
        // the newest version is still there and readable
        assert_eq!(h.read(&v[0]).unwrap(), format!("text {}\n", n - 1));
    }

    #[test]
    fn paths_and_names() {
        let root = Path::new("/b");
        assert_eq!(rel_path(root, Path::new("/b/chapters/a/s.txt")).as_deref(), Some("chapters/a/s.txt"));
        assert_eq!(rel_path(root, Path::new("/b/.vwriter/trash/x.txt")), None);
        assert_eq!(rel_path(root, Path::new("/other/x.txt")), None);
        assert_eq!(safe_name("Vidan's PC"), "Vidan-s-PC");
        assert_eq!(safe_name("  "), "device");
        assert_eq!(safe_name("Računar"), "Računar");
    }

    #[test]
    fn human_times() {
        let now = Local.with_ymd_and_hms(2026, 12, 15, 18, 0, 0).unwrap().timestamp();
        let at = |d: u32, m: u32, y: i32| Local.with_ymd_and_hms(y, m, d, 9, 5, 0).unwrap().timestamp();
        assert_eq!(when(at(15, 12, 2026), now), "today 09:05");
        assert_eq!(when(at(14, 12, 2026), now), "yesterday 09:05");
        assert_eq!(when(at(12, 12, 2026), now), "Sat 12 Dec 09:05");
        assert_eq!(when(at(1, 3, 2026), now), "1 Mar 09:05");
        assert_eq!(when(at(1, 3, 2025), now), "1 Mar 2025 09:05");
    }
}
