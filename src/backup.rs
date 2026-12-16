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

/// Copies one file of the book into the backup (after it was saved).
/// Returns whether it was copied. A book that was never backed up gets a
/// full backup first, so the copy is never just a few loose files.
pub fn copy_one(book_root: &Path, folder: &Path, path: &Path) -> Result<bool, String> {
    let target = target_of(book_root, folder);
    if target.starts_with(book_root) || book_root.starts_with(&target) {
        return Err("backup stopped: choose a backup folder outside the book".into());
    }
    let Ok(rel) = path.strip_prefix(book_root) else { return Ok(false) };
    if rel.starts_with(BUILD) || !path.is_file() {
        return Ok(false);
    }
    if !target.join(CHAPTERS).is_dir() {
        return run(book_root, folder).map(|_| true);
    }
    let to = target.join(rel);
    // the same bytes: nothing to do (size and time are not enough here: a
    // letter changed in the same second keeps both)
    if fs::metadata(&to).is_ok_and(|m| fs::metadata(path).is_ok_and(|n| n.len() == m.len()))
        && fs::read(path).ok() == fs::read(&to).ok()
    {
        return Ok(false);
    }
    copy_file(path, &to).map_err(|e| format!("backup failed at {}: {e}", rel.display()))?;
    Ok(true)
}

/// Copies files to the backup as soon as they are saved, in a thread of its
/// own, so writing never waits for the disk (or a slow USB stick or cloud
/// folder). It sleeps while there is nothing to copy.
pub struct Live {
    pub book_root: PathBuf,
    pub folder: PathBuf,
    tx: std::sync::mpsc::Sender<PathBuf>,
    rx: std::sync::mpsc::Receiver<Result<bool, String>>,
    thread: std::thread::JoinHandle<()>,
}

impl Live {
    pub fn start(book_root: &Path, folder: &Path, wake: impl Fn() + Send + 'static) -> Live {
        let (tx, jobs) = std::sync::mpsc::channel::<PathBuf>();
        let (done, rx) = std::sync::mpsc::channel();
        let (root, dir) = (book_root.to_path_buf(), folder.to_path_buf());
        let thread = std::thread::spawn(move || {
            // ends when the app lets go of `Live` (another book, or closing)
            while let Ok(first) = jobs.recv() {
                // several saves in a row: each file once
                let mut paths = vec![first];
                while let Ok(p) = jobs.try_recv() {
                    if !paths.contains(&p) {
                        paths.push(p);
                    }
                }
                for p in paths {
                    let _ = done.send(copy_one(&root, &dir, &p));
                }
                wake();
            }
        });
        Live { book_root: book_root.to_path_buf(), folder: folder.to_path_buf(), tx, rx, thread }
    }

    /// Lets the copies still waiting finish (when the app closes), so no
    /// half-copied file is left in the backup.
    pub fn finish(self) {
        let Live { tx, thread, .. } = self;
        drop(tx);
        let _ = thread.join();
    }

    /// Copy this file soon.
    pub fn saved(&self, path: &Path) {
        let _ = self.tx.send(path.to_path_buf());
    }

    /// Results since the last look: copied anything, and the last error.
    pub fn results(&self) -> (bool, Option<String>) {
        let (mut copied, mut error) = (false, None);
        while let Ok(r) = self.rx.try_recv() {
            match r {
                Ok(c) => {
                    copied |= c;
                    error = None;
                }
                Err(e) => error = Some(e),
            }
        }
        (copied, error)
    }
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
    // a name of its own: the copy after a save and a full backup may run at once
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = to.with_file_name(format!(".{name}.{}-{n}.backup-tmp", std::process::id()));
    // read with a plain open, not fs::copy: on Windows CopyFile keeps the
    // book's file locked while it copies, and saving it at that moment fails
    let mut source = fs::File::open(from)?;
    let time = source.metadata()?.modified().unwrap_or_else(|_| SystemTime::now());
    let mut copy = fs::File::create(&tmp)?;
    io::copy(&mut source, &mut copy)?;
    copy.set_modified(time)?;
    drop(copy);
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
    fn a_saved_file_goes_to_the_backup_at_once() {
        let tmp = temp_dir("backup-live");
        let book = book(&tmp);
        let folder = tmp.join("usb");
        let scene = book.root.join("chapters/Polazak/Jutro.txt");
        let copy = target_of(&book.root, &folder).join("chapters/Polazak/Jutro.txt");
        // never backed up before: the whole book is copied first
        assert!(copy_one(&book.root, &folder, &scene).unwrap());
        assert!(target_of(&book.root, &folder).join("dedication.txt").is_file());
        // a change: only that file; nothing changed: nothing copied
        std::thread::sleep(Duration::from_millis(10));
        fs::write(&scene, "Kao krivac pred sudom, na sjeveru.\n").unwrap();
        assert!(copy_one(&book.root, &folder, &scene).unwrap());
        assert_eq!(fs::read_to_string(&copy).unwrap(), "Kao krivac pred sudom, na sjeveru.\n");
        assert!(!copy_one(&book.root, &folder, &scene).unwrap());
        // one letter changed at once: same size, same second, still copied
        fs::write(&scene, "Kao krivac pred sudom, na sjeveru!\n").unwrap();
        assert!(copy_one(&book.root, &folder, &scene).unwrap());
        assert_eq!(fs::read_to_string(&copy).unwrap(), "Kao krivac pred sudom, na sjeveru!\n");
        // the build folder and files outside the book are never copied
        assert!(!copy_one(&book.root, &folder, &book.root.join("build/book.pdf")).unwrap());
        assert!(!copy_one(&book.root, &folder, &tmp.join("elsewhere.txt")).unwrap());
        // a backup folder inside the book is refused
        assert!(copy_one(&book.root, &book.root.join("ideas"), &scene).is_err());
        // no temporary files are left behind
        let left: Vec<_> = fs::read_dir(copy.parent().unwrap()).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with("-tmp")).collect();
        assert!(left.is_empty());
    }

    #[test]
    fn the_backup_thread_copies_while_writing_goes_on() {
        let tmp = temp_dir("backup-thread");
        let book = book(&tmp);
        let folder = tmp.join("cloud");
        run(&book.root, &folder).unwrap();
        let scene = book.root.join("chapters/Polazak/Jutro.txt");
        let copy = target_of(&book.root, &folder).join("chapters/Polazak/Jutro.txt");
        let woke = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = woke.clone();
        let live = Live::start(&book.root, &folder, move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        // many saves in a row, while a full backup runs too: the last text wins, no errors
        let full = {
            let (root, folder) = (book.root.clone(), folder.clone());
            std::thread::spawn(move || (0..20).map(|_| run(&root, &folder)).all(|r| r.is_ok()))
        };
        for i in 0..50 {
            fs::write(&scene, format!("verzija {i}\n")).unwrap();
            live.saved(&scene);
        }
        assert!(full.join().unwrap(), "a full backup at the same time never fails");
        let mut error = None;
        for _ in 0..300 {
            let (_, e) = live.results();
            error = error.or(e);
            if fs::read_to_string(&copy).is_ok_and(|t| t == "verzija 49\n") {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            live.saved(&scene);
        }
        assert_eq!(error, None);
        assert_eq!(fs::read_to_string(&copy).unwrap(), "verzija 49\n");
        // closing: what was saved last is copied before the app goes
        fs::write(&scene, "zadnja rečenica\n").unwrap();
        live.saved(&scene);
        let woke_before = woke.load(std::sync::atomic::Ordering::SeqCst);
        live.finish();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "zadnja rečenica\n");
        assert!(woke.load(std::sync::atomic::Ordering::SeqCst) > woke_before);
        assert!(woke.load(std::sync::atomic::Ordering::SeqCst) > 0, "the window is woken to show it");
        // a folder that cannot be written: an error, and writing is not stopped
        let bad = Live::start(&book.root, &tmp.join("ne/postoji/\0"), || {});
        bad.saved(&scene);
        let mut err = None;
        for _ in 0..300 {
            if let (_, Some(e)) = bad.results() {
                err = Some(e);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(err.is_some());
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
