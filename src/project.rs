//! A book on disk, and everything the tree can do with it.
//!
//! ```text
//! My Book/
//!   chapters/            one folder per chapter (the folder name is the chapter title)
//!     Polazak/           scenes are .txt files inside it
//!       Jutro.txt
//!   dedication.txt       printed on its own page after the title page
//!   book.txt             title, author, date for the PDF
//!   ideas/               free notes, may contain images     ("worldcraft" in the tree)
//!   worldbuild/
//!     characters/        new files get the character template (portrait)
//!     locations/         new files get the location template (banner)
//!     houses/            new files get the house template (banner, sigil colour)
//!     lore/
//!     map/               region cards; the world map picture is in map/.world-map
//!   images/              pictures dropped into the app are copied here
//!   build/               LaTeX output
//!   .vwriter/            app data: trash, history, daily word logs, LaTeX template,
//!                        format.txt (the version of this layout)
//! ```
//!
//! Order: every folder can hold a hidden `.order` file listing its entries
//! one per line. Moving a chapter or scene in the tree rewrites that list,
//! and the PDF follows it. Entries not in the list come after, sorted by name.

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const CHAPTERS: &str = "chapters";
pub const IDEAS: &str = "ideas";
pub const WORLDBUILD: &str = "worldbuild";
pub const BOOK_FILE: &str = "book.txt";
pub const DEDICATION_FILE: &str = "dedication.txt";
pub const MAP: &str = "map";
/// Inside the map folder: the path of the big world map picture.
pub const WORLD_MAP_FILE: &str = ".world-map";
pub const META: &str = ".vwriter";
pub const IMAGES: &str = "images";
pub const BUILD: &str = "build";
const ORDER_FILE: &str = ".order";
/// Version of the book layout on disk. It goes up when the layout changes in
/// a way older Vwriter versions would not understand.
/// 1 = Vwriter 0.4: history, daily logs per device.
pub const FORMAT_VERSION: u32 = 1;
const FORMAT_FILE: &str = "format.txt";

/// What kind of text a file is; decides the template and how it is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    /// A scene inside a chapter: part of the book.
    Scene,
    Character,
    Location,
    House,
    /// A region or city card in `worldbuild/map`.
    Region,
    Dedication,
    /// Ideas, lore and anything else.
    Note,
}

impl FileKind {
    /// Character, location, house and region files are drawn as sheets
    /// (picture, name, facts, sections), not as running text.
    pub fn is_sheet(self) -> bool {
        matches!(self, FileKind::Character | FileKind::Location | FileKind::House | FileKind::Region)
    }
}

/// One item in a folder listing.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    /// File name on disk, e.g. "Jutro.txt".
    pub file_name: String,
    pub is_dir: bool,
}

impl Entry {
    /// Name shown in the tree: without ".txt".
    pub fn display_name(&self) -> String {
        display_name(&self.path, self.is_dir)
    }
}

pub fn display_name(path: &Path, is_dir: bool) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if is_dir {
        return name;
    }
    match name.strip_suffix(".txt") {
        Some(stem) => stem.to_string(),
        None => name,
    }
}

/// Book information for the title page.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BookInfo {
    pub title: String,
    pub author: String,
    pub date: String,
}

pub struct Book {
    pub root: PathBuf,
}

impl Book {
    /// Opens a book folder, creating the standard folders if they are missing.
    pub fn open(root: &Path) -> io::Result<Book> {
        fs::create_dir_all(root)?;
        // absolute (not canonicalize): on Windows that would give "\\?\C:\..." paths
        let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
        for dir in [CHAPTERS, IDEAS, WORLDBUILD, META] {
            fs::create_dir_all(root.join(dir))?;
        }
        let wb = root.join(WORLDBUILD);
        // Only create the worldbuild sub-folders for a brand new book, so
        // ones you deleted on purpose do not come back. The map is always there.
        if fs::read_dir(&wb)?.next().is_none() {
            for dir in ["characters", "locations", "houses", "lore"] {
                fs::create_dir_all(wb.join(dir))?;
            }
        }
        fs::create_dir_all(wb.join(MAP))?;
        let dedication = root.join(DEDICATION_FILE);
        if !dedication.exists() {
            fs::write(&dedication, "")?;
        }
        let book_file = root.join(BOOK_FILE);
        if !book_file.exists() {
            let title = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            fs::write(&book_file, format!("title: {title}\nauthor: \ndate: \n"))?;
        }
        let format = root.join(META).join(FORMAT_FILE);
        if !format.exists() {
            crate::stats::write_atomic(&format, format!("{FORMAT_VERSION}\n").as_bytes())?;
        }
        Ok(Book { root })
    }

    /// The format version written in the book (`format.txt`).
    pub fn format_version(&self) -> u32 {
        fs::read_to_string(self.root.join(META).join(FORMAT_FILE)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(FORMAT_VERSION)
    }

    /// True when a newer Vwriter made this book.
    pub fn needs_newer_app(&self) -> bool {
        self.format_version() > FORMAT_VERSION
    }

    pub fn info(&self) -> BookInfo {
        let text = fs::read_to_string(self.root.join(BOOK_FILE)).unwrap_or_default();
        let mut info = BookInfo::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else { continue };
            let value = value.trim().to_string();
            match key.trim().to_lowercase().as_str() {
                "title" | "naslov" => info.title = value,
                "author" | "autor" => info.author = value,
                "date" | "datum" => info.date = value,
                _ => {}
            }
        }
        if info.title.is_empty() {
            info.title = self.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        }
        info
    }

    /// Chapters in tree order: (title, scene files in order).
    pub fn chapters(&self) -> Vec<(String, Vec<PathBuf>)> {
        list_dir(&self.root.join(CHAPTERS), false)
            .into_iter()
            .filter(|e| e.is_dir)
            .map(|ch| {
                let scenes = list_dir(&ch.path, false)
                    .into_iter()
                    .filter(|s| !s.is_dir && s.file_name.ends_with(".txt"))
                    .map(|s| s.path)
                    .collect();
                (ch.file_name, scenes)
            })
            .collect()
    }

    /// The map folder (`worldbuild/map`).
    pub fn map_dir(&self) -> PathBuf {
        self.root.join(WORLDBUILD).join(MAP)
    }

    /// The world map picture, as written in the book (relative path).
    pub fn world_map(&self) -> Option<String> {
        let text = fs::read_to_string(self.map_dir().join(WORLD_MAP_FILE)).ok()?;
        let p = text.trim();
        (!p.is_empty()).then(|| p.to_string())
    }

    pub fn set_world_map(&self, rel: &str) -> io::Result<()> {
        fs::create_dir_all(self.map_dir())?;
        crate::stats::write_atomic(&self.map_dir().join(WORLD_MAP_FILE), format!("{rel}\n").as_bytes())
    }

    /// The dedication text (empty when there is none).
    pub fn dedication(&self) -> String {
        fs::read_to_string(self.root.join(DEDICATION_FILE)).unwrap_or_default()
    }

    /// All scene files of the book, in order.
    pub fn scene_files(&self) -> Vec<PathBuf> {
        self.chapters().into_iter().flat_map(|(_, s)| s).collect()
    }

    pub fn kind_of(&self, path: &Path) -> FileKind {
        kind_of(&self.root, path)
    }

    /// True for the folders and files the tree must never delete or rename.
    pub fn is_protected(&self, path: &Path) -> bool {
        path == self.root
            || [CHAPTERS, IDEAS, WORLDBUILD, BOOK_FILE, DEDICATION_FILE].iter().any(|n| path == self.root.join(n))
            || path == self.map_dir()
    }

    /// True for a chapter folder (a folder directly inside `chapters/`).
    pub fn is_chapter(&self, path: &Path) -> bool {
        path.parent() == Some(&self.root.join(CHAPTERS)) && path.is_dir()
    }
}

/// True for top-level entries that belong to the manuscript (above the
/// "worldcraft" line in the tree).
pub fn is_manuscript(root: &Path, path: &Path) -> bool {
    [CHAPTERS, DEDICATION_FILE, BOOK_FILE].iter().any(|n| path == root.join(n))
}

/// Kind of a file from where it lives in the book.
pub fn kind_of(root: &Path, path: &Path) -> FileKind {
    let Ok(rel) = path.strip_prefix(root) else { return FileKind::Note };
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect();
    match parts.first().map(String::as_str) {
        Some(CHAPTERS) => FileKind::Scene,
        Some(DEDICATION_FILE) if parts.len() == 1 => FileKind::Dedication,
        Some(WORLDBUILD) => {
            let folders = &parts[..parts.len().saturating_sub(1)];
            let has = |names: &[&str]| folders.iter().any(|p| names.contains(&p.as_str()));
            if has(&["characters", "likovi"]) {
                FileKind::Character
            } else if has(&["locations", "lokacije"]) {
                FileKind::Location
            } else if has(&["houses", "kuce", "kuće", "factions"]) {
                FileKind::House
            } else if folders.get(1).map(String::as_str) == Some(MAP) {
                FileKind::Region
            } else {
                FileKind::Note
            }
        }
        _ => FileKind::Note,
    }
}

/// Text a new file starts with.
pub fn template(kind: FileKind, name: &str) -> String {
    match kind {
        FileKind::Scene => String::new(),
        FileKind::Dedication => String::new(),
        FileKind::Note => format!("# {name}\n\n"),
        FileKind::Character => format!(
            "![portrait]()\n\n# {name}\n\nRole: \nAge: \nHouse: \nOrigin: \nOccupation: \n\n\
             ## Appearance\n\n\n## Personality\n\n\n## Backstory\n\n\n## Motivation\n\n\n\
             ## Arc\n\n\n## Relationships\n\n"
        ),
        FileKind::Location => format!(
            "![banner]()\n# {name}\n\nKind: \nRegion: \nRuler: \nPopulation: \nClimate: \n\n\
             ## Description\n\n\n## History\n\n\n## Significance to the Story\n\n\n\
             ## Points of Interest\n\n"
        ),
        FileKind::House => format!(
            "![banner]()\n# {name}\n\nWords: \nSigil: \nColor: \nSeat: \nRuler: \nRegion: \nAllies: \nRivals: \n\n\
             ## Overview\n\n\n## History\n\n\n## Lands and Livelihood\n\n\n## Military\n\n\n\
             ## Faith and Customs\n\n\n## Notable Members\n\n"
        ),
        FileKind::Region => format!(
            "![banner]()\n# {name}\n\nType: \nRealm: \nRuled by: \nCapital: \nPopulation: \nClimate: \nTerrain: \nResources: \n\n\
             ## Overview\n\n\n## Geography\n\n\n## History\n\n\n## People and Culture\n\n\n\
             ## Places of Note\n\n"
        ),
    }
}

// ----------------------------------------------------------------------
// Listing folders
// ----------------------------------------------------------------------

/// Compares names so that "Scena 2" comes before "Scena 10".
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut nx = String::new();
                while let Some(c) = a.peek().copied().filter(char::is_ascii_digit) {
                    nx.push(c);
                    a.next();
                }
                let mut ny = String::new();
                while let Some(c) = b.peek().copied().filter(char::is_ascii_digit) {
                    ny.push(c);
                    b.next();
                }
                let nx = nx.trim_start_matches('0');
                let ny = ny.trim_start_matches('0');
                let ord = nx.len().cmp(&ny.len()).then_with(|| nx.cmp(ny));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn read_order(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(ORDER_FILE))
        .map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

fn write_order(dir: &Path, names: &[String]) -> io::Result<()> {
    let mut text = names.join("\n");
    text.push('\n');
    // atomic: the order decides the book, it must never be half written
    crate::stats::write_atomic(&dir.join(ORDER_FILE), text.as_bytes())
}

fn is_text_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".txt") || lower.ends_with(".md")
}

/// Lists a folder in tree order. Hidden entries (starting with '.') and
/// files that are not text are left out. `is_root` lists the book folder
/// itself: chapters, ideas, worldbuild first and book.txt last.
pub fn list_dir(dir: &Path, is_root: bool) -> Vec<Entry> {
    let Ok(read) = fs::read_dir(dir) else { return Vec::new() };
    let mut entries: Vec<Entry> = read
        .filter_map(Result::ok)
        .filter_map(|e| {
            let file_name = e.file_name().to_string_lossy().to_string();
            let is_dir = e.file_type().ok()?.is_dir() || e.path().is_dir();
            if file_name.starts_with('.') {
                return None;
            }
            if is_root && is_dir && (file_name == BUILD || file_name == IMAGES) {
                return None;
            }
            if !is_dir && !is_text_file(&file_name) {
                return None;
            }
            Some(Entry { path: e.path(), file_name, is_dir })
        })
        .collect();

    if is_root {
        // the manuscript first (chapters, dedication, book), then worldcraft
        let rank = |e: &Entry| match e.file_name.as_str() {
            CHAPTERS => 0,
            DEDICATION_FILE => 1,
            BOOK_FILE => 2,
            IDEAS => 3,
            WORLDBUILD => 4,
            _ if e.is_dir => 5,
            _ => 6,
        };
        entries.sort_by(|a, b| rank(a).cmp(&rank(b)).then_with(|| natural_cmp(&a.file_name, &b.file_name)));
        return entries;
    }

    let order = read_order(dir);
    let pos = |e: &Entry| order.iter().position(|n| *n == e.file_name);
    entries.sort_by(|a, b| match (pos(a), pos(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => b.is_dir.cmp(&a.is_dir).then_with(|| natural_cmp(&a.file_name, &b.file_name)),
    });
    entries
}

fn names_in_order(dir: &Path) -> Vec<String> {
    list_dir(dir, false).into_iter().map(|e| e.file_name).collect()
}

// ----------------------------------------------------------------------
// Tree operations. Errors come back as short messages for the screen.
// ----------------------------------------------------------------------

/// Checks a name typed by the user. Characters that Windows does not allow
/// in file names are refused everywhere, so a book can move between systems.
pub fn check_name(name: &str) -> Result<String, String> {
    let name = name.trim().trim_end_matches('.').trim().to_string();
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    if name.starts_with('.') {
        return Err("a name cannot start with a dot".into());
    }
    if let Some(c) = name.chars().find(|c| r#"/\:*?"<>|"#.contains(*c) || c.is_control()) {
        return Err(format!("'{c}' is not allowed in a name"));
    }
    Ok(name)
}

/// Creates a file or folder in `dir`, placed after the entry `after` (a file
/// name in the same folder) if given. A name ending with '/' makes a folder.
/// Inside `chapters/` a new entry is always a chapter folder; inside a
/// chapter always a scene file. Returns the new path.
pub fn create(book: &Book, dir: &Path, after: Option<&str>, raw_name: &str) -> Result<PathBuf, String> {
    let wants_dir = raw_name.trim_end().ends_with('/') || raw_name.trim_end().ends_with('\\');
    let name = check_name(raw_name.trim_end().trim_end_matches(['/', '\\']))?;
    let chapters = book.root.join(CHAPTERS);
    let make_dir = if dir == chapters {
        true
    } else if dir.parent() == Some(chapters.as_path()) {
        false
    } else {
        wants_dir
    };
    let file_name = if make_dir || is_text_file(&name) { name.clone() } else { format!("{name}.txt") };
    let path = dir.join(&file_name);
    if path.exists() {
        return Err(format!("'{name}' already exists"));
    }
    if make_dir {
        fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    } else {
        let kind = kind_of(&book.root, &path);
        fs::write(&path, template(kind, &display_name(&path, false))).map_err(|e| e.to_string())?;
    }
    if dir != book.root {
        let mut names = names_in_order(dir);
        names.retain(|n| *n != file_name);
        let at = after.and_then(|a| names.iter().position(|n| n == a)).map_or(names.len(), |i| i + 1);
        names.insert(at, file_name);
        write_order(dir, &names).map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// Renames a file or folder (a file keeps its ".txt"). Returns the new path.
pub fn rename(book: &Book, path: &Path, raw_name: &str) -> Result<PathBuf, String> {
    if book.is_protected(path) {
        return Err("this cannot be renamed".into());
    }
    let name = check_name(raw_name)?;
    let is_dir = path.is_dir();
    let old_file_name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = if is_dir { None } else { path.extension().map(|e| e.to_string_lossy().to_string()) };
    let new_file_name = match ext {
        Some(ext) if !name.to_lowercase().ends_with(&format!(".{}", ext.to_lowercase())) => format!("{name}.{ext}"),
        _ => name.clone(),
    };
    if new_file_name == old_file_name {
        return Ok(path.to_path_buf());
    }
    let dir = path.parent().ok_or("there is no parent folder")?;
    let new_path = dir.join(&new_file_name);
    // On Windows "a" and "A" are the same name: allow changing only the case.
    if new_path.exists() && new_file_name.to_lowercase() != old_file_name.to_lowercase() {
        return Err(format!("'{name}' already exists"));
    }
    let names = names_in_order(dir);
    fs::rename(path, &new_path).map_err(|e| e.to_string())?;
    if !is_dir {
        carry_notes(path, &new_path, false);
    }
    let names: Vec<String> =
        names.into_iter().map(|n| if n == old_file_name { new_file_name.clone() } else { n }).collect();
    if dir != book.root {
        write_order(dir, &names).map_err(|e| e.to_string())?;
    }
    Ok(new_path)
}

/// "Deletes" by moving into `.vwriter/trash`, so nothing is ever lost by
/// one wrong key. Returns where it went.
pub fn delete(book: &Book, path: &Path) -> Result<PathBuf, String> {
    if book.is_protected(path) {
        return Err("this cannot be deleted".into());
    }
    let trash = book.root.join(META).join("trash");
    fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut target = trash.join(format!("{stamp} {name}"));
    let mut i = 2;
    while target.exists() {
        target = trash.join(format!("{stamp} {i} {name}"));
        i += 1;
    }
    let is_dir = path.is_dir();
    move_path(path, &target)?;
    if !is_dir {
        carry_notes(path, &target, false);
    }
    if let Some(dir) = path.parent()
        && dir != book.root
    {
        let mut names = read_order(dir);
        names.retain(|n| *n != name);
        write_order(dir, &names).map_err(|e| e.to_string())?;
    }
    Ok(target)
}

/// Moves an entry one place up (`delta` = -1) or down (+1) inside its folder.
pub fn move_in_order(book: &Book, path: &Path, delta: i32) -> Result<(), String> {
    let dir = path.parent().ok_or("there is no parent folder")?;
    if dir == book.root {
        return Err("this cannot be moved".into());
    }
    let mut names = names_in_order(dir);
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let Some(i) = names.iter().position(|n| *n == name) else { return Ok(()) };
    let j = i as i64 + delta as i64;
    if j < 0 || j >= names.len() as i64 {
        return Ok(());
    }
    names.swap(i, j as usize);
    write_order(dir, &names).map_err(|e| e.to_string())
}

/// Moves (cut + paste) or copies an entry into folder `dir`.
pub fn paste(book: &Book, path: &Path, dir: &Path, copy: bool) -> Result<PathBuf, String> {
    if !copy && book.is_protected(path) {
        return Err("this cannot be moved".into());
    }
    if dir.starts_with(path) {
        return Err("a folder cannot go inside itself".into());
    }
    let chapters = book.root.join(CHAPTERS);
    if path.is_dir() && dir.parent() == Some(chapters.as_path()) {
        return Err("only scenes go into a chapter".into());
    }
    if !path.is_dir() && dir == chapters {
        return Err("a scene must be inside a chapter".into());
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut target = dir.join(&name);
    if target == path && !copy {
        return Ok(target);
    }
    if target.exists() {
        if !copy {
            return Err(format!("'{name}' already exists there"));
        }
        let stem = display_name(path, path.is_dir());
        let ext = if path.is_dir() { String::new() } else { path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default() };
        let mut i = 2;
        loop {
            target = dir.join(format!("{stem} {i}{ext}"));
            if !target.exists() {
                break;
            }
            i += 1;
        }
    }
    let is_dir = path.is_dir();
    if copy {
        copy_recursive(path, &target).map_err(|e| e.to_string())?;
        if !is_dir {
            carry_notes(path, &target, true);
        }
    } else {
        move_path(path, &target)?;
        if !is_dir {
            carry_notes(path, &target, false);
        }
        if let Some(old_dir) = path.parent()
            && old_dir != book.root
        {
            let mut names = read_order(old_dir);
            names.retain(|n| *n != name);
            write_order(old_dir, &names).map_err(|e| e.to_string())?;
        }
    }
    if dir != book.root {
        let new_name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let mut names = names_in_order(dir);
        names.retain(|n| *n != new_name);
        names.push(new_name);
        write_order(dir, &names).map_err(|e| e.to_string())?;
    }
    Ok(target)
}

/// Drag and drop: puts `path` into `dir` (its own folder or another one)
/// just before the item now at `index` in that folder's order (`index` =
/// the count puts it last). Returns where it is now.
pub fn move_to(book: &Book, path: &Path, dir: &Path, index: usize) -> Result<PathBuf, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let same = path.parent() == Some(dir);
    if dir == book.root {
        return Err("this cannot be moved there".into());
    }
    let before = names_in_order(dir);
    // the name it goes before (found again after the move)
    let anchor = before.get(index).filter(|n| **n != name).cloned();
    let target = if same {
        if book.is_protected(path) {
            return Err("this cannot be moved".into());
        }
        path.to_path_buf()
    } else {
        paste(book, path, dir, false)?
    };
    let new_name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut names = names_in_order(dir);
    names.retain(|n| *n != new_name);
    let at = match &anchor {
        Some(a) => names.iter().position(|n| n == a).unwrap_or(names.len()),
        None => names.len(),
    };
    names.insert(at, new_name);
    write_order(dir, &names).map_err(|e| e.to_string())?;
    Ok(target)
}

/// A scene's hidden notes file (plot lines, summary…) goes where the scene
/// went. Best effort: the scene itself has already moved.
fn carry_notes(from: &Path, to: &Path, copy: bool) {
    // the plot notes and the scene's own notes
    for sidecar in [crate::meta::sidecar, crate::notes::sidecar] {
        let (old, new) = (sidecar(from), sidecar(to));
        if old == new || !old.is_file() {
            continue;
        }
        let _ = if copy { fs::copy(&old, &new).map(|_| ()) } else { move_path(&old, &new).map_err(io::Error::other) };
    }
}

fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // rename fails across drives: copy, then remove
    copy_recursive(from, to).map_err(|e| e.to_string())?;
    if from.is_dir() { fs::remove_dir_all(from) } else { fs::remove_file(from) }.map_err(|e| e.to_string())
}

fn copy_recursive(from: &Path, to: &Path) -> io::Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)? {
            let e = e?;
            copy_recursive(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

/// Copies an image into the book's `images/` folder and returns the path
/// to write in the text (relative to the book, with '/' on every system).
pub fn import_image(book: &Book, source: &Path) -> Result<String, String> {
    let images = book.root.join(IMAGES);
    if source.starts_with(&images) {
        let rel = source.strip_prefix(&book.root).map_err(|e| e.to_string())?;
        return Ok(rel.to_string_lossy().replace('\\', "/"));
    }
    fs::create_dir_all(&images).map_err(|e| e.to_string())?;
    let stem = source.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "picture".into());
    let stem: String = stem.chars().map(|c| if r#"/\:*?"<>|()[] "#.contains(c) { '-' } else { c }).collect();
    let ext = source.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
    let mut name = format!("{stem}.{ext}");
    let mut i = 2;
    while images.join(&name).exists() {
        // the very same file dropped twice: reuse it
        if fs::metadata(images.join(&name)).map(|m| m.len()).ok() == fs::metadata(source).map(|m| m.len()).ok() {
            break;
        }
        name = format!("{stem}-{i}.{ext}");
        i += 1;
    }
    let target = images.join(&name);
    if !target.exists() {
        fs::copy(source, &target).map_err(|e| e.to_string())?;
    }
    Ok(format!("{IMAGES}/{name}"))
}

pub fn is_image_file(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp")
}

/// What stands above a scene in the editor, like on a printed page: the
/// chapter's title above its first scene, a scene break above the others.
/// None for anything that is not a scene directly inside a chapter.
pub fn scene_header(root: &Path, path: &Path) -> Option<SceneHeader> {
    let chapter = path.parent()?;
    if chapter.parent()? != root.join(CHAPTERS) || path.is_dir() {
        return None;
    }
    let first = list_dir(chapter, false).into_iter().find(|e| !e.is_dir)?;
    Some(if first.path == path { SceneHeader::Chapter(display_name(chapter, true)) } else { SceneHeader::Break })
}

#[derive(Clone, Debug, PartialEq)]
pub enum SceneHeader {
    /// The first scene: its chapter's name.
    Chapter(String),
    Break,
}

/// The scenes that mention the name of this character / place file
/// ("Appears in"), with "Chapter  ›  Scene" labels. `open`: the open file
/// and its text as it is in the editor. A name matches with a short ending
/// too (Vladis, Vladisa, Vladisovih), as Serbian words change.
pub fn scenes_mentioning(book: &Book, path: &Path, open: Option<(&Path, &str)>) -> Vec<(String, PathBuf)> {
    let name = display_name(path, false);
    let Some(first) = name.split_whitespace().find(|w| w.chars().count() >= 3 && !["House", "Kuća", "Kralj", "King"].contains(w)) else {
        return Vec::new();
    };
    let n = first.chars().count();
    let stem: String = if n > 4 { first.chars().take(n - 1).collect() } else { first.to_string() };
    let stem_len = stem.chars().count();
    let mut out = Vec::new();
    for (chapter, scenes) in book.chapters() {
        for scene in scenes {
            let read;
            let text = match open {
                Some((f, t)) if f == scene.as_path() => t,
                _ => {
                    read = fs::read_to_string(&scene).unwrap_or_default();
                    read.as_str()
                }
            };
            // quick check first: most scenes do not have the stem at all
            if !text.contains(stem.as_str()) {
                continue;
            }
            let found = text.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&stem) && w.chars().count() <= stem_len + 4);
            if found {
                out.push((format!("{chapter}  ›  {}", display_name(&scene, false)), scene));
            }
        }
    }
    out
}

/// The book a folder chosen in the system's window belongs to: the folder
/// itself, or a book above it (someone picked `chapters` or a chapter). An
/// empty folder is a new book. Any other folder is refused, so a wrong click
/// (Documents, Desktop) never fills it with book folders.
pub fn book_for_folder(folder: &Path) -> Result<PathBuf, String> {
    let is_book = |d: &Path| d.join(BOOK_FILE).is_file() || d.join(CHAPTERS).is_dir();
    for d in folder.ancestors().take(4) {
        if is_book(d) {
            return Ok(d.to_path_buf());
        }
    }
    match fs::read_dir(folder).map(|mut d| d.next().is_none()) {
        Ok(true) => Ok(folder.to_path_buf()),
        Ok(false) => Err(format!(
            "{} is not a book: choose the book's folder (it has a chapters folder), or an empty folder for a new book",
            folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| folder.display().to_string())
        )),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
pub mod tests_support {
    use super::*;

    /// A fresh empty folder for one test.
    pub fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vwriter-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::temp_dir;
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        list_dir(dir, false).into_iter().map(|e| e.display_name()).collect()
    }

    #[test]
    fn drag_and_drop_moves_scenes_and_chapters() {
        let root = temp_dir("dragdrop");
        let book = Book::open(&root).unwrap();
        let chapters = root.join(CHAPTERS);
        for (ch, scenes) in [("Prvo", vec!["A", "B", "C"]), ("Drugo", vec!["D"])] {
            let dir = create(&book, &chapters, None, ch).unwrap();
            for s in scenes {
                create(&book, &dir, None, s).unwrap();
            }
        }
        let (prvo, drugo) = (chapters.join("Prvo"), chapters.join("Drugo"));
        // C before A, in the same chapter
        let to = move_to(&book, &prvo.join("C.txt"), &prvo, 0).unwrap();
        assert_eq!(to, prvo.join("C.txt"));
        assert_eq!(names(&prvo), ["C", "A", "B"]);
        // A to the end (index = count), and down by one place (after B)
        move_to(&book, &prvo.join("A.txt"), &prvo, 3).unwrap();
        assert_eq!(names(&prvo), ["C", "B", "A"]);
        move_to(&book, &prvo.join("C.txt"), &prvo, 2).unwrap();
        assert_eq!(names(&prvo), ["B", "C", "A"], "dropped before A = after B");
        // B into the other chapter, before D: the text goes with it
        fs::write(prvo.join("B.txt"), "tekst B").unwrap();
        let to = move_to(&book, &prvo.join("B.txt"), &drugo, 0).unwrap();
        assert_eq!(to, drugo.join("B.txt"));
        assert_eq!(fs::read_to_string(&to).unwrap(), "tekst B");
        assert_eq!(names(&prvo), ["C", "A"]);
        assert_eq!(names(&drugo), ["B", "D"]);
        // a whole chapter moves among chapters
        move_to(&book, &drugo, &chapters, 0).unwrap();
        assert_eq!(names(&chapters), ["Drugo", "Prvo"]);
        // and the rules stay: no chapter inside a chapter, no scene loose in
        // chapters/, no name taken twice, nothing above the book
        assert!(move_to(&book, &prvo, &drugo, 0).is_err());
        assert!(move_to(&book, &prvo.join("A.txt"), &chapters, 0).is_err());
        create(&book, &drugo, None, "A").unwrap();
        assert!(move_to(&book, &prvo.join("A.txt"), &drugo, 0).unwrap_err().contains("already exists"));
        assert!(prvo.join("A.txt").exists(), "nothing lost when refused");
        assert!(move_to(&book, &prvo, &root, 0).is_err());
        assert!(move_to(&book, &chapters, &chapters, 0).is_err(), "chapters/ itself stays");
    }

    #[test]
    fn a_scene_shows_its_chapter_title_or_a_break() {
        let root = temp_dir("header");
        let book = Book::open(&root).unwrap();
        let ch = root.join(CHAPTERS).join("Polazak");
        fs::create_dir_all(&ch).unwrap();
        for f in ["Jutro.txt", "Put.txt", "Noć.txt"] {
            fs::write(ch.join(f), "x").unwrap();
        }
        // the order is the tree's order (order file), not the alphabet
        fs::write(ch.join(".order"), "Put.txt\nJutro.txt\nNoć.txt\n").unwrap();
        let first = list_dir(&ch, false)[0].path.clone();
        assert_eq!(scene_header(&root, &first), Some(SceneHeader::Chapter("Polazak".into())));
        let other = list_dir(&ch, false)[1].path.clone();
        assert_eq!(scene_header(&root, &other), Some(SceneHeader::Break));
        // moving a scene to the top makes it the one with the title
        move_in_order(&book, &other, -1).unwrap();
        assert_eq!(scene_header(&root, &other), Some(SceneHeader::Chapter("Polazak".into())));
        assert_eq!(scene_header(&root, &first), Some(SceneHeader::Break));
        // not scenes: nothing above them
        assert_eq!(scene_header(&root, &root.join(DEDICATION_FILE)), None);
        assert_eq!(scene_header(&root, &root.join(IDEAS).join("x.txt")), None);
        assert_eq!(scene_header(&root, &ch), None, "a folder");
    }

    #[test]
    fn a_chosen_folder_must_be_a_book_or_empty() {
        let root = temp_dir("choose");
        let book = root.join("Metanoja");
        Book::open(&book).unwrap();
        fs::create_dir_all(book.join("chapters/Polazak")).unwrap();
        assert_eq!(book_for_folder(&book), Ok(book.clone()));
        assert_eq!(book_for_folder(&book.join("chapters/Polazak")), Ok(book.clone()), "inside a book");
        let empty = root.join("Nova");
        fs::create_dir_all(&empty).unwrap();
        assert_eq!(book_for_folder(&empty), Ok(empty.clone()), "a new book");
        let docs = root.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("racun.pdf"), "x").unwrap();
        assert!(book_for_folder(&docs).unwrap_err().contains("Documents is not a book"));
        assert!(!docs.join("chapters").exists(), "nothing was made there");
    }

    #[test]
    fn new_book_has_standard_structure() {
        let root = temp_dir("structure");
        let book = Book::open(&root.join("Moja knjiga")).unwrap();
        for d in [CHAPTERS, IDEAS, WORLDBUILD, "worldbuild/characters", "worldbuild/locations", "worldbuild/houses", "worldbuild/lore", "worldbuild/map"] {
            assert!(book.root.join(d).is_dir(), "{d}");
        }
        assert_eq!(book.info().title, "Moja knjiga");
        // the manuscript first, then worldcraft
        let top: Vec<String> = list_dir(&book.root, true).into_iter().map(|e| e.file_name).collect();
        assert_eq!(top, vec!["chapters", "dedication.txt", "book.txt", "ideas", "worldbuild"]);
        assert!(is_manuscript(&book.root, &book.root.join(DEDICATION_FILE)));
        assert!(!is_manuscript(&book.root, &book.root.join(IDEAS)));
        assert_eq!(book.kind_of(&book.root.join(DEDICATION_FILE)), FileKind::Dedication);
        assert!(book.is_protected(&book.map_dir()) && book.is_protected(&book.root.join(DEDICATION_FILE)));
        // an older book gets the map and the dedication, but deleted folders do not come back
        fs::remove_dir_all(book.root.join("worldbuild/houses")).unwrap();
        fs::remove_dir_all(book.map_dir()).unwrap();
        fs::remove_file(book.root.join(DEDICATION_FILE)).unwrap();
        let book = Book::open(&book.root).unwrap();
        assert!(book.map_dir().is_dir() && book.root.join(DEDICATION_FILE).is_file());
        assert!(!book.root.join("worldbuild/houses").exists());
        // the format version is written once and read back
        assert_eq!(book.format_version(), FORMAT_VERSION);
        assert!(!book.needs_newer_app());
        fs::write(book.root.join(META).join(FORMAT_FILE), "99\n").unwrap();
        let book = Book::open(&book.root).unwrap();
        assert!(book.needs_newer_app(), "a newer format is never overwritten");
    }

    #[test]
    fn chapters_and_scenes_follow_tree_order() {
        let root = temp_dir("order");
        let book = Book::open(&root).unwrap();
        let ch = book.root.join(CHAPTERS);
        let c1 = create(&book, &ch, None, "Polazak").unwrap();
        let c2 = create(&book, &ch, Some("Polazak"), "Tinta u snijegu").unwrap();
        assert!(c1.is_dir() && c2.is_dir());
        create(&book, &c1, None, "Jutro").unwrap();
        create(&book, &c1, Some("Jutro.txt"), "Put").unwrap();
        create(&book, &c1, Some("Jutro.txt"), "Između").unwrap();
        assert_eq!(names(&c1), vec!["Jutro", "Između", "Put"]);

        move_in_order(&book, &c1.join("Put.txt"), -1).unwrap();
        assert_eq!(names(&c1), vec!["Jutro", "Put", "Između"]);
        move_in_order(&book, &c2, -1).unwrap();
        let chapters = book.chapters();
        assert_eq!(chapters[0].0, "Tinta u snijegu");
        assert_eq!(chapters[1].0, "Polazak");
        let scenes: Vec<String> = chapters[1].1.iter().map(|p| display_name(p, false)).collect();
        assert_eq!(scenes, vec!["Jutro", "Put", "Između"]);
        // moving past the ends does nothing
        move_in_order(&book, &c1.join("Jutro.txt"), -1).unwrap();
        assert_eq!(names(&c1)[0], "Jutro");
    }

    #[test]
    fn templates_depend_on_folder() {
        let root = temp_dir("templates");
        let book = Book::open(&root).unwrap();
        let ch = create(&book, &book.root.join(CHAPTERS), None, "Prvo").unwrap();
        let scene = create(&book, &ch, None, "scena/").unwrap();
        assert!(scene.is_file(), "a chapter only holds scenes");
        assert_eq!(fs::read_to_string(&scene).unwrap(), "");
        let character = create(&book, &book.root.join("worldbuild/characters"), None, "Radagast").unwrap();
        let text = fs::read_to_string(&character).unwrap();
        assert!(text.starts_with("![portrait]()\n\n# Radagast\n"));
        let place = create(&book, &book.root.join("worldbuild/locations"), None, "Vorlje").unwrap();
        assert!(fs::read_to_string(&place).unwrap().starts_with("![banner]()"));
        let folder = create(&book, &book.root.join("worldbuild"), None, "factions/").unwrap();
        assert!(folder.is_dir());
        let house = create(&book, &book.root.join("worldbuild/houses"), None, "Dront").unwrap();
        let text = fs::read_to_string(&house).unwrap();
        assert!(text.starts_with("![banner]()\n# Dront\n") && text.contains("Sigil: ") && text.contains("Color: "));
        assert_eq!(book.kind_of(&house), FileKind::House);
        let region = create(&book, &book.map_dir(), None, "Sjever").unwrap();
        assert!(fs::read_to_string(&region).unwrap().contains("Capital: "));
        assert_eq!(book.kind_of(&region), FileKind::Region);
        let idea = create(&book, &book.root.join(IDEAS), None, "Misao").unwrap();
        assert_eq!(fs::read_to_string(&idea).unwrap(), "# Misao\n\n");
        assert!(create(&book, &book.root.join(IDEAS), None, "Misao").is_err());
        assert!(create(&book, &book.root.join(IDEAS), None, "a:b").is_err());
        assert!(create(&book, &book.root.join(IDEAS), None, "   ").is_err());
    }

    #[test]
    fn rename_keeps_order_and_extension() {
        let root = temp_dir("rename");
        let book = Book::open(&root).unwrap();
        let ch = create(&book, &book.root.join(CHAPTERS), None, "Prvo").unwrap();
        create(&book, &ch, None, "a").unwrap();
        create(&book, &ch, Some("a.txt"), "b").unwrap();
        let new = rename(&book, &ch.join("a.txt"), "zadnje").unwrap();
        assert_eq!(new, ch.join("zadnje.txt"));
        assert_eq!(names(&ch), vec!["zadnje", "b"]);
        let new_ch = rename(&book, &ch, "Polazak").unwrap();
        assert_eq!(book.chapters()[0].0, "Polazak");
        assert!(new_ch.join("zadnje.txt").exists());
        assert!(rename(&book, &book.root.join(CHAPTERS), "x").is_err());
    }

    #[test]
    fn delete_goes_to_trash() {
        let root = temp_dir("delete");
        let book = Book::open(&root).unwrap();
        let ch = create(&book, &book.root.join(CHAPTERS), None, "Prvo").unwrap();
        let s = create(&book, &ch, None, "scena").unwrap();
        fs::write(&s, "važan tekst").unwrap();
        let trashed = delete(&book, &s).unwrap();
        assert!(!s.exists());
        assert_eq!(fs::read_to_string(trashed).unwrap(), "važan tekst");
        assert!(names(&ch).is_empty());
        assert!(delete(&book, &book.root.join(IDEAS)).is_err());
        assert!(delete(&book, &book.root.join(BOOK_FILE)).is_err());
    }

    #[test]
    fn cut_and_paste_between_chapters() {
        let root = temp_dir("paste");
        let book = Book::open(&root).unwrap();
        let chs = book.root.join(CHAPTERS);
        let c1 = create(&book, &chs, None, "Jedan").unwrap();
        let c2 = create(&book, &chs, None, "Dva").unwrap();
        let s = create(&book, &c1, None, "scena").unwrap();
        create(&book, &c2, None, "postojeća").unwrap();
        let moved = paste(&book, &s, &c2, false).unwrap();
        assert_eq!(moved, c2.join("scena.txt"));
        assert_eq!(names(&c2), vec!["postojeća", "scena"]);
        assert!(names(&c1).is_empty());
        let copied = paste(&book, &moved, &c2, true).unwrap();
        assert_eq!(copied, c2.join("scena 2.txt"));
        assert!(paste(&book, &c1, &c2, false).is_err(), "chapter into chapter");
        assert!(paste(&book, &moved, &chs, false).is_err(), "scene outside a chapter");
        assert!(paste(&book, &c1, &c1, false).is_err(), "folder into itself");
    }

    #[test]
    fn natural_sorting() {
        let mut v = vec!["Scena 10", "scena 2", "Scena 1", "ab"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["ab", "Scena 1", "scena 2", "Scena 10"]);
    }

    #[test]
    fn kinds_and_book_info() {
        let root = temp_dir("kinds");
        let book = Book::open(&root).unwrap();
        assert_eq!(book.kind_of(&book.root.join("chapters/a/b.txt")), FileKind::Scene);
        assert_eq!(book.kind_of(&book.root.join("worldbuild/characters/main/x.txt")), FileKind::Character);
        assert_eq!(book.kind_of(&book.root.join("worldbuild/locations/x.txt")), FileKind::Location);
        assert_eq!(book.kind_of(&book.root.join("worldbuild/lore/x.txt")), FileKind::Note);
        assert_eq!(book.kind_of(&book.root.join("ideas/x.txt")), FileKind::Note);
        fs::write(book.root.join(BOOK_FILE), "title: Metanoja\nautor: Neko Nekić\ndate: Jesen, 2025.\n").unwrap();
        let info = book.info();
        assert_eq!(info, BookInfo { title: "Metanoja".into(), author: "Neko Nekić".into(), date: "Jesen, 2025.".into() });
    }

    #[test]
    fn image_import_copies_once() {
        let root = temp_dir("images");
        let book = Book::open(&root.join("b")).unwrap();
        let src = root.join("Moja slika.png");
        fs::write(&src, b"fake").unwrap();
        assert_eq!(import_image(&book, &src).unwrap(), "images/Moja-slika.png");
        assert_eq!(import_image(&book, &src).unwrap(), "images/Moja-slika.png");
        fs::write(&src, b"other content").unwrap();
        assert_eq!(import_image(&book, &src).unwrap(), "images/Moja-slika-2.png");
    }
}
