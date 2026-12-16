//! Export and import of a whole book as one .zip file (book menu ›
//! Export project… / Import project…), to send a book to someone or to
//! another computer.
//!
//! The zip holds the book folder, without what can be made again (`build/`
//! and the book's PDF) and without the local history of versions (that is
//! what Backup is for). Importing never overwrites anything: the book is
//! unpacked into a new folder, and names that would leave it (`../`) are
//! refused.

use std::fs;
use std::path::{Path, PathBuf};

use crate::project::{BUILD, CHAPTERS, META};
use crate::zip;

/// Packs the book at `root` into the zip file `target`; returns how many
/// files went in. Written to a temporary file first, so a half-written zip
/// never has the real name.
pub fn export(root: &Path, target: &Path) -> Result<usize, String> {
    let top = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Book".into());
    let part = target.with_extension("zip.part");
    let mut files = 0;
    let result = (|| -> Result<(), String> {
        let file = fs::File::create(&part).map_err(|e| e.to_string())?;
        let mut zip = zip::Writer::new(std::io::BufWriter::new(file));
        zip.add(&zip::Entry { name: format!("{top}/"), data: Vec::new(), time: mtime(root) }).map_err(|e| e.to_string())?;
        add_dir(root, root, &top, target, &mut zip, &mut files)?;
        let mut out = zip.finish().map_err(|e| e.to_string())?;
        std::io::Write::flush(&mut out).map_err(|e| e.to_string())?;
        out.get_ref().sync_all().map_err(|e| e.to_string())?;
        fs::rename(&part, target).map_err(|e| e.to_string())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(format!("cannot write the zip: {e}"));
    }
    Ok(files)
}

/// Adds the folder's files to the zip one by one (each is read, written
/// and let go, so the book is never in memory whole).
fn add_dir<W: std::io::Write>(root: &Path, dir: &Path, top: &str, target: &Path, out: &mut zip::Writer<W>, files: &mut usize) -> Result<(), String> {
    let mut list: Vec<_> = fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().collect();
    list.sort_by_key(|e| e.file_name());
    for e in list {
        let path = e.path();
        let rel = path.strip_prefix(root).unwrap_or(&path);
        if left_out(rel) || path == target || path == target.with_extension("zip.part") {
            continue;
        }
        let name = format!("{top}/{}", rel.to_string_lossy().replace('\\', "/"));
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            out.add(&zip::Entry { name: format!("{name}/"), data: Vec::new(), time: mtime(&path) }).map_err(|e| e.to_string())?;
            add_dir(root, &path, top, target, out, files)?;
        } else if kind.is_file() {
            let data = fs::read(&path).map_err(|err| format!("cannot read {}: {err}", rel.display()))?;
            out.add(&zip::Entry { name, data, time: mtime(&path) }).map_err(|e| e.to_string())?;
            *files += 1;
        }
    }
    Ok(())
}

/// What a shared book does not need: things made again on every build,
/// the local history, and half-written temporary files.
fn left_out(rel: &Path) -> bool {
    let parts: Vec<String> = rel.iter().map(|p| p.to_string_lossy().to_string()).collect();
    let first = parts.first().map(String::as_str).unwrap_or("");
    let name = parts.last().map(String::as_str).unwrap_or("");
    first == BUILD
        || (first == META && parts.get(1).is_some_and(|p| p == crate::history::HISTORY))
        || (parts.len() == 1 && name.to_lowercase().ends_with(".pdf"))
        || name.ends_with(".tmp")
        || name.ends_with(".zip.part")
}

fn mtime(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Unpacks the book in `zip_file` into a new folder in `into`; returns that
/// folder. Nothing that exists is ever overwritten: "Metanoja" becomes
/// "Metanoja (2)" when there already is one.
pub fn import(zip_file: &Path, into: &Path) -> Result<PathBuf, String> {
    let bytes = fs::read(zip_file).map_err(|e| format!("cannot read the zip: {e}"))?;
    let mut files = Vec::new();
    for (name, data) in zip::read(&bytes)? {
        let path = zip::safe_path(&name).ok_or_else(|| format!("the zip has a file name that is not safe (“{name}”); nothing was unpacked"))?;
        files.push((path, name.ends_with('/'), data));
    }
    // one folder around everything (as Export makes it): that is the book
    let first = |p: &PathBuf| p.iter().next().map(|s| s.to_os_string());
    let top = files.first().and_then(|(p, _, _)| first(p));
    let wrapped = top.is_some() && files.iter().all(|(p, dir, _)| first(p) == top && (p.iter().count() > 1 || *dir));
    let name = match (&top, wrapped) {
        (Some(t), true) => t.to_string_lossy().to_string(),
        _ => zip_file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "Book".into()),
    };
    let rel = |p: &PathBuf| -> PathBuf { if wrapped { p.iter().skip(1).collect() } else { p.clone() } };
    if !files.iter().any(|(p, _, _)| rel(p).iter().next().is_some_and(|f| f == CHAPTERS || f == "book.txt")) {
        return Err("there is no book in this zip (no chapters folder)".into());
    }
    let dest = free_name(into, &name);
    let result = (|| -> std::io::Result<()> {
        fs::create_dir_all(&dest)?;
        for (p, dir, data) in &files {
            let path = dest.join(rel(p));
            if *dir {
                fs::create_dir_all(&path)?;
            } else {
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&path, data)?;
            }
        }
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&dest); // the folder is new: nothing of yours is lost
        return Err(format!("cannot unpack the book: {e}"));
    }
    Ok(dest)
}

/// `dir/name`, or `dir/name (2)`, `(3)`… whichever does not exist yet.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let mut path = dir.join(name);
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name} ({n})"));
        n += 1;
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    #[test]
    fn export_and_import_a_book() {
        let dir = temp_dir("archive");
        let book = dir.join("Metanoja");
        for (f, text) in [
            ("book.txt", "title: Metanoja"),
            ("chapters/Prolog/Prolog.txt", "Kao krivac pred sudom…"),
            ("images/slika.png", "png"),
            (".vwriter/format.txt", "1"),
            (".vwriter/history/laptop.log", "old versions"),
            ("build/main.tex", "made again"),
            ("Metanoja.pdf", "made again"),
        ] {
            let p = book.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        fs::create_dir_all(book.join("ideas")).unwrap(); // an empty folder stays
        // saving the zip inside the book itself does not pack it into itself
        let zip_file = book.join("Metanoja.zip");
        assert_eq!(export(&book, &zip_file).unwrap(), 4);
        assert!(!book.join("Metanoja.zip.part").exists());

        let other = dir.join("other computer");
        fs::create_dir_all(&other).unwrap();
        let got = import(&zip_file, &other).unwrap();
        assert_eq!(got, other.join("Metanoja"));
        assert_eq!(fs::read_to_string(got.join("chapters/Prolog/Prolog.txt")).unwrap(), "Kao krivac pred sudom…");
        assert!(got.join("ideas").is_dir() && got.join(".vwriter/format.txt").is_file());
        for gone in ["build", "Metanoja.pdf", ".vwriter/history", "Metanoja.zip"] {
            assert!(!got.join(gone).exists(), "{gone} is left out");
        }
        // a second import never overwrites the first
        assert_eq!(import(&zip_file, &other).unwrap(), other.join("Metanoja (2)"));
    }

    #[test]
    fn unsafe_or_bookless_zips_are_refused() {
        let dir = temp_dir("archive-bad");
        let write = |name: &str, entries: Vec<zip::Entry>| {
            let path = dir.join(name);
            let mut out = Vec::new();
            zip::write(&mut out, &entries).unwrap();
            fs::write(&path, out).unwrap();
            path
        };
        let entry = |name: &str| zip::Entry { name: name.into(), data: b"x".to_vec(), time: 0 };
        let evil = write("evil.zip", vec![entry("Book/chapters/a.txt"), entry("../../evil.txt")]);
        assert!(import(&evil, &dir).unwrap_err().contains("not safe"));
        assert!(!dir.join("Book").exists(), "nothing was unpacked");
        let photos = write("photos.zip", vec![entry("a.jpg"), entry("b.jpg")]);
        assert!(import(&photos, &dir).unwrap_err().contains("no book"));
        // a zip without one folder around it: named after the zip
        let loose = write("Moja knjiga.zip", vec![entry("chapters/One/One.txt"), entry("book.txt")]);
        assert_eq!(import(&loose, &dir).unwrap(), dir.join("Moja knjiga"));
    }
}
