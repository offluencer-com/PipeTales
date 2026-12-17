//! The heavy test, without a window: how long the work behind every
//! feature takes on a huge book. Only run by hand:
//!
//!   python3 tools/heavy_book.py /tmp/HeavyBook
//!   PIPETALES_HEAVY_BOOK=/tmp/HeavyBook cargo test --profile heavy heavy_book -- --ignored --nocapture
//!
//! It writes into the book (history, a replace that is put back) and next
//! to it (a backup folder and a .zip), so use a copy.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use crate::project::{self, Book};
use crate::{archive, backup, compile, find, history, map, plot, stats, tree};

fn time<T>(rows: &mut Vec<(String, f64, String)>, name: &str, f: impl FnOnce() -> (T, String)) -> T {
    let t = Instant::now();
    let (v, note) = f();
    rows.push((name.to_string(), t.elapsed().as_secs_f64() * 1000.0, note));
    v
}

#[test]
#[ignore]
fn heavy_book() {
    let Some(root) = std::env::var_os("PIPETALES_HEAVY_BOOK").map(PathBuf::from) else {
        eprintln!("set PIPETALES_HEAVY_BOOK to a book made by tools/heavy_book.py");
        return;
    };
    let mut rows = Vec::new();
    let book = time(&mut rows, "open the book", || (Book::open(&root).unwrap(), String::new()));
    let scenes: Vec<PathBuf> = book.chapters().into_iter().flat_map(|(_, s)| s).collect();
    let texts: Vec<String> = time(&mut rows, "read every scene", || {
        let t: Vec<String> = scenes.iter().map(|p| fs::read_to_string(p).unwrap()).collect();
        let mb = t.iter().map(|s| s.len()).sum::<usize>() as f64 / 1e6;
        (t, format!("{} scenes, {mb:.1} MB", scenes.len()))
    });
    time(&mut rows, "count the words", || {
        let n: usize = texts.iter().map(|t| stats::count_words(t)).sum();
        ((), format!("{n} words"))
    });
    time(&mut rows, "tree", || {
        let t = tree::Tree::new(&book);
        drop(t);
        ((), String::new())
    });
    time(&mut rows, "old %% notes move next to the scenes", || {
        let n = crate::meta::migrate_book(&scenes);
        ((), format!("{n} scenes"))
    });
    time(&mut rows, "the same, a second time (nothing left)", || {
        let n = crate::meta::migrate_book(&scenes);
        ((), format!("{n} scenes"))
    });
    // eight plot lines, each scene in some of them (about 30 %)
    let names = ["Crown", "Exile", "Letters", "Mira", "Winter", "War", "Faith", "Debt"];
    let lines: Vec<crate::plots::PlotLine> = names
        .iter()
        .enumerate()
        .map(|(i, n)| crate::plots::PlotLine { name: n.to_string(), colour: crate::plots::COLOURS[i], idea: String::new() })
        .collect();
    crate::plots::save(&book.root, &lines).unwrap();
    time(&mut rows, "put scenes in plot lines (writes notes)", || {
        let mut seed: u32 = 7;
        for path in &scenes {
            let mut m = crate::meta::load(path);
            for (i, n) in names.iter().enumerate() {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                if (seed >> 8) % 100 < 30 {
                    let role = [crate::meta::Role::None, crate::meta::Role::Setup, crate::meta::Role::Clue, crate::meta::Role::Payoff][(seed as usize >> 4) % 4];
                    m.threads.push(crate::meta::Thread { plot: n.to_string(), role, note: format!("what happens to {n} here, line {i}") });
                }
            }
            crate::meta::save(path, &m).unwrap();
        }
        ((), format!("{} scenes", scenes.len()))
    });
    time(&mut rows, "give scenes a time (writes notes)", || {
        // most scenes in order, every eighth a flashback, a few with none
        let mut n = 0;
        for (i, path) in scenes.iter().enumerate() {
            let mut m = crate::meta::load(path);
            match i % 8 {
                7 => m.at = Some(-(i as f64)),
                5 => continue,
                _ => m.at = Some(i as f64),
            }
            m.when = format!("Day {}", i + 1);
            crate::meta::save(path, &m).unwrap();
            n += 1;
        }
        ((), format!("{n} scenes"))
    });
    let mut board = time(&mut rows, "plot page: open", || {
        let b = plot::Board::load(&book, None);
        let n: usize = b.scenes.iter().map(|s| s.meta.threads.len()).sum();
        (b, format!("{} cells filled", n))
    });
    time(&mut rows, "timeline: layout and branches", || {
        let (placed, guessed, branches) = board.tl_counts();
        ((), format!("{placed} placed, {guessed} guessed, {branches} branches"))
    });
    time(&mut rows, "plot page: colours for the tree", || {
        let c = plot::scene_colours(&book);
        ((), format!("{} scenes", c.len()))
    });
    time(&mut rows, "plot page: a cell changes (write + checks)", || {
        let k = crate::vim::KeyPress::ch;
        board.handle_key(&book, crate::vim::KeyPress::plain(crate::vim::Key::Right));
        let ev = board.handle_key(&book, k('l'));
        let ev2 = board.handle_key(&book, k('l'));
        let ev3 = board.handle_key(&book, k('l'));
        let ev4 = board.handle_key(&book, k('r'));
        ((), format!("{} events", ev.len() + ev2.len() + ev3.len() + ev4.len()))
    });
    drop(board);
    time(&mut rows, "map page", || {
        let m = map::MapView::load(&book);
        drop(m);
        ((), String::new())
    });
    let character = fs::read_dir(root.join("worldbuild/characters/main")).unwrap().next().unwrap().unwrap().path();
    time(&mut rows, "\"Appears in\" of a character", || {
        let found = project::scenes_mentioning(&book, &character, None);
        ((), format!("{} scenes", found.len()))
    });
    let mut page = time(&mut rows, "find: open the page (reads all)", || {
        let mut p = find::FindPage::new(&book, None, false, "");
        p.scope = find::Scope::Book;
        (p, String::new())
    });
    for q in ["k", "kr", "kralj", "Rine"] {
        time(&mut rows, &format!("find: search \"{q}\""), || {
            // typing one more letter, or (for a new word) starting again
            if q.starts_with(page.query()) {
                let more = q[page.query().len()..].to_string();
                page.paste(&more);
            } else {
                page = find::FindPage::new(&book, None, false, q);
                page.scope = find::Scope::Book;
                page.search();
            }
            ((), format!("{} places in {} files", page.found.len(), page.file_count()))
        });
    }
    drop(page);
    time(&mut rows, "replace all (in memory)", || {
        let o = find::Options { match_case: false, whole_word: true };
        let n: usize = texts.iter().map(|t| find::replace_in(t, "kralj", "car", o).1).sum();
        ((), format!("{n} places"))
    });
    time(&mut rows, "the book as LaTeX", || {
        let doc = compile::full_document(&book);
        ((), format!("{:.1} MB", doc.len() as f64 / 1e6))
    });
    let huge = scenes.iter().zip(&texts).max_by_key(|(_, t)| t.len()).unwrap();
    time(&mut rows, "keep a version of the longest scene", || {
        let mut h = history::History::new(&root, "bench");
        let rel = history::rel_path(&root, huge.0).unwrap();
        h.record(&rel, &format!("{}x", huge.1), history::now()).unwrap();
        ((), format!("{} kB", huge.1.len() / 1000))
    });
    let out = root.with_file_name("HeavyBook-bench-out");
    let _ = fs::remove_dir_all(&out);
    fs::create_dir_all(&out).unwrap();
    time(&mut rows, "first backup", || {
        let r = backup::run(&root, &out).unwrap();
        ((), format!("{} copied", r.copied))
    });
    time(&mut rows, "backup again (nothing changed)", || {
        let r = backup::run(&root, &out).unwrap();
        ((), format!("{} copied", r.copied))
    });
    time(&mut rows, "export the project (.zip)", || {
        let zip = out.join("book.zip");
        let n = archive::export(&root, &zip).unwrap();
        ((), format!("{n} files, {:.0} MB", fs::metadata(&zip).unwrap().len() as f64 / 1e6))
    });
    eprintln!("\n{:<38} {:>10}  ", "heavy book", "ms");
    for (name, ms, note) in &rows {
        eprintln!("{name:<38} {ms:>10.1}  {note}");
    }
}
