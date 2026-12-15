//! Backup: one copy of the book in a folder you choose (a USB disk, the
//! Proton Drive / Dropbox / Google Drive folder…), refreshed on every close
//! and on `Space b`.
//!
//! ```text
//! <backup folder>/Metanoja/     the same files as the book
//!   .vwriter/history/           the history travels with it, so the backup
//!                               also holds every older version
//!   .vwriter/removed/<time>/    files that were removed from the book
//! ```
//!
//! Only files that changed are copied (same size and time = the same file).
//! Nothing in the backup is ever deleted: a file that left the book moves
//! into `.vwriter/removed`. The `build/` folder (the PDF) is left out, it can
//! always be made again.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::project::{BUILD, CHAPTERS, META};

const REMOVED: &str = "removed";

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub copied: usize,
    pub removed: usize,
}

/// Where the copy of the book goes inside the backup folder.
pub fn target_of(book_root: &Path, folder: &Path) -> PathBuf {
    folder.join(book_root.file_name().unwrap_or_else(|| "Book".as_ref()))
}

/// Copies the book into `folder`. Errors are short sentences for the screen.
pub fn run(book_root: &Path, folder: &Path) -> Result<Report, String> {
    if !book_root.join(CHAPTERS).is_dir() {
        return Err("backup stopped: the book folder looks wrong (no chapters)".into());
    }
    let target = target_of(book_root, folder);
    if target.starts_with(book_root) || book_root.starts_with(&target) {
        return Err("backup stopped: choose a backup folder outside the book".into());
    }
    let (source_files, source_dirs) = walk(book_root, false);
    let has_scenes = |files: &[PathBuf]| files.iter().any(|f| f.starts_with(CHAPTERS) && f.extension().is_some_and(|e| e == "txt"));
    if !has_scenes(&source_files) && target.is_dir() && has_scenes(&walk(&target, true).0) {
        return Err("backup stopped: the book has no scenes but the backup has; nothing was changed".into());
    }
    fs::create_dir_all(&target).map_err(|e| format!("cannot reach the backup folder: {e}"))?;

    let mut report = Report::default();
    // folders too, so empty ones (a new chapter, "ideas") are in the copy
    for rel in &source_dirs {
        fs::create_dir_all(target.join(rel)).map_err(|e| format!("backup failed at {}: {e}", rel.display()))?;
    }
    for rel in &source_files {
        let (from, to) = (book_root.join(rel), target.join(rel));
        if same_file(&from, &to) {
            continue;
        }
        copy_file(&from, &to).map_err(|e| format!("backup failed at {}: {e}", rel.display()))?;
        report.copied += 1;
    }

    // files that left the book: keep them, but out of the way
    let keep: HashSet<&PathBuf> = source_files.iter().collect();
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
    for rel in walk(&target, true).0 {
        if keep.contains(&rel) {
            continue;
        }
        let to = target.join(META).join(REMOVED).join(&stamp).join(&rel);
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::rename(target.join(&rel), &to).map_err(|e| format!("backup failed at {}: {e}", rel.display()))?;
        report.removed += 1;
    }
    remove_empty_dirs(&target, book_root, &target);
    Ok(report)
}

/// All files and folders under `root`, as paths relative to it. Leaves out
/// `build/`, half-written temporary files and (in the backup) `.vwriter/removed`.
fn walk(root: &Path, in_backup: bool) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut out = Vec::new();
    let mut dirs = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(rel) = stack.pop() {
        let Ok(read) = fs::read_dir(root.join(&rel)) else { continue };
        for e in read.filter_map(Result::ok) {
            let name = e.file_name();
            let child = rel.join(&name);
            let name = name.to_string_lossy();
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                let skip = (rel.as_os_str().is_empty() && name == BUILD) || (in_backup && child == Path::new(META).join(REMOVED));
                if !skip {
                    dirs.push(child.clone());
                    stack.push(child);
                }
            } else if kind.is_file() && !name.ends_with("-tmp") {
                out.push(child);
            }
        }
    }
    out.sort();
    dirs.sort();
    (out, dirs)
}

/// Same size and (almost) the same time: already copied. Network and FAT
/// drives keep times only to 2 seconds.
fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    let (Ok(ta), Ok(tb)) = (ma.modified(), mb.modified()) else { return false };
    let diff = ta.duration_since(tb).or_else(|_| tb.duration_since(ta)).unwrap_or(Duration::MAX);
    ma.len() == mb.len() && diff <= Duration::from_secs(2)
}

/// Copies through a temporary file, so the backup never holds half a file,
/// and gives the copy the time of the original.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let name = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let tmp = to.with_file_name(format!(".{name}.backup-tmp"));
    fs::copy(from, &tmp)?;
    let time = fs::metadata(from)?.modified().unwrap_or_else(|_| SystemTime::now());
    fs::File::options().write(true).open(&tmp)?.set_modified(time)?;
    if fs::rename(&tmp, to).is_err() {
        // some network drives refuse rename-over
        let _ = fs::remove_file(to);
        fs::rename(&tmp, to)?;
    }
    Ok(())
}

/// Removes folders of the backup that are empty and not in the book any more
/// (for example a renamed chapter).
fn remove_empty_dirs(dir: &Path, book_root: &Path, target: &Path) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for e in read.filter_map(Result::ok) {
        if e.file_type().is_ok_and(|t| t.is_dir()) {
            let path = e.path();
            remove_empty_dirs(&path, book_root, target);
            let Ok(rel) = path.strip_prefix(target) else { continue };
            let empty = fs::read_dir(&path).is_ok_and(|mut r| r.next().is_none());
            if empty && !book_root.join(rel).exists() {
                let _ = fs::remove_dir(&path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;
    use crate::project::{self, Book};

    fn book(root: &Path) -> Book {
        let book = Book::open(&root.join("Metanoja")).unwrap();
        let ch = project::create(&book, &book.root.join(CHAPTERS), None, "Polazak").unwrap();
        fs::write(ch.join("Jutro.txt"), "Kao krivac pred sudom.\n").unwrap();
        fs::create_dir_all(book.root.join(BUILD)).unwrap();
        fs::write(book.root.join(BUILD).join("book.pdf"), "pdf").unwrap();
        book
    }

    #[test]
    fn copies_the_book_then_only_changes() {
        let root = temp_dir("backup-copy");
        let book = book(&root);
        let folder = root.join("Proton Drive");
        let first = run(&book.root, &folder).unwrap();
        assert!(first.copied >= 4);
        let copy = folder.join("Metanoja");
        assert_eq!(fs::read_to_string(copy.join("chapters/Polazak/Jutro.txt")).unwrap(), "Kao krivac pred sudom.\n");
        assert!(!copy.join(BUILD).exists(), "the PDF folder is left out");
        assert!(copy.join("ideas").is_dir() && copy.join("worldbuild/lore").is_dir(), "empty folders too");
        assert_eq!(run(&book.root, &folder).unwrap(), Report::default(), "nothing changed, nothing copied");
        fs::write(book.root.join("chapters/Polazak/Jutro.txt"), "Kao krivac pred sudom, na sjeveru.\n").unwrap();
        assert_eq!(run(&book.root, &folder).unwrap(), Report { copied: 1, removed: 0 });
        assert!(fs::read_to_string(copy.join("chapters/Polazak/Jutro.txt")).unwrap().contains("sjeveru"));
        let leftovers = fs::read_dir(copy.join("chapters/Polazak")).unwrap().count();
        assert_eq!(leftovers, 1, "no temporary file left behind");
    }

    #[test]
    fn removed_files_are_kept_aside() {
        let root = temp_dir("backup-removed");
        let book = book(&root);
        let folder = root.join("usb");
        run(&book.root, &folder).unwrap();
        project::rename(&book, &book.root.join("chapters/Polazak"), "Odlazak").unwrap();
        let r = run(&book.root, &folder).unwrap();
        assert_eq!(r.removed, 1, "the scene under the old chapter name");
        let copy = folder.join("Metanoja");
        assert!(copy.join("chapters/Odlazak/Jutro.txt").is_file());
        assert!(!copy.join("chapters/Polazak").exists(), "the empty old chapter folder goes");
        let removed = fs::read_dir(copy.join(".vwriter/removed")).unwrap().next().unwrap().unwrap().path();
        assert!(removed.join("chapters/Polazak/Jutro.txt").is_file(), "nothing is ever deleted");
        // the next backup does not touch what was removed before
        assert_eq!(run(&book.root, &folder).unwrap(), Report::default());
    }

    #[test]
    fn refuses_dangerous_folders() {
        let root = temp_dir("backup-refuse");
        let book = book(&root);
        assert!(run(&book.root, &book.root.join("ideas")).is_err(), "inside the book");
        assert!(run(&book.root, &root).is_err(), "the copy would be the book itself");
        assert!(run(&root.join("nema"), &root.join("b")).is_err(), "not a book");
        // a book that suddenly has no scenes never empties a good backup
        let folder = root.join("b");
        run(&book.root, &folder).unwrap();
        fs::remove_dir_all(book.root.join("chapters/Polazak")).unwrap();
        assert!(run(&book.root, &folder).is_err());
        assert!(folder.join("Metanoja/chapters/Polazak/Jutro.txt").is_file());
    }
}
