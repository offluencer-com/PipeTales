//! Vwriter: a minimal, fast writing app with Vim keys.
//!
//! The code is split into small parts:
//! - `backup`  copy of the book in a backup folder
//! - `buffer`  the text of the open file, undo/redo
//! - `vim`     Vim keys (Normal, Insert, Visual, `:` commands)
//! - `project` the book on disk: chapters, scenes, ideas, worldbuild, order
//! - `compile` text → LaTeX → PDF
//! - `stats`   word count, daily goal, settings file
//! - `view`    drawing the text (typewriter scrolling, pictures)
//! - `tree`    the side tree (nvim-tree keys)
//! - `input`   one-line text field (names, goal)
//! - `keys`    every command with its shortcuts (Space and Ctrl keys)
//! - `settings` theme, fonts, sizes, device name, backup folder (the values)
//! - `settings_page` the Settings page (Page, Backup & Sync, Keys)
//! - `update`  the update button (new version from GitHub)
//! - `net`     downloads (through the curl program)
//! - `history` earlier versions of every file (scene history)
//! - `history_page` the History page (Space h)
//! - `meta`    plot notes at the top of a scene (pov, status, summary)
//! - `plot`    the plot board (Space p)
//! - `map`     the map page (world map and region cards)
//! - `app`     ties everything together

// On Windows: no black console window next to the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod backup;
mod buffer;
mod compile;
mod history;
mod history_page;
mod input;
mod map;
mod meta;
mod net;
mod plot;
mod project;
#[cfg(debug_assertions)]
mod script;
mod keys;
mod settings;
mod settings_page;
mod stats;
mod tree;
mod update;
mod view;
mod vim;

use std::path::PathBuf;

const HELP: &str = "Vwriter — a minimal writing app

usage: vwriter [book-folder]

Without an argument it opens the last book (or Documents/Vwriter/My Book).
Space e  tree   ·   Space l  PDF   ·   Space l v  view PDF   ·   Space g  daily goal
";

fn main() -> eframe::Result {
    let mut book = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("vwriter {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => book = Some(PathBuf::from(arg)),
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Vwriter")
            .with_app_id("vwriter")
            .with_inner_size([1000.0, 760.0])
            .with_min_inner_size([420.0, 300.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native("Vwriter", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, book)))))
}
