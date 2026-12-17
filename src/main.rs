//! PipeTales: a minimal, fast writing app with Vim keys.
//!
//! The code is split into small parts:
//! - `backup`  copy of the book in a backup folder
//! - `archive` export / import a whole book as a .zip
//! - `zip`     reading and writing .zip files
//! - `buffer`  the text of the open file, undo/redo
//! - `vim`     Vim keys (Normal, Insert, Visual, `:` commands)
//! - `project` the book on disk: chapters, scenes, ideas, worldbuild, order
//! - `compile` text → LaTeX → PDF
//! - `emphasis` *italic* and **bold**: the rule, and Ctrl+I / Ctrl+B
//! - `stats`   word count, daily goal, settings file
//! - `view`    drawing the text (typewriter scrolling, pictures)
//! - `tree`    the side tree (nvim-tree keys)
//! - `input`   one-line text field (names, goal)
//! - `keys`    every command with its shortcuts (Space and Ctrl keys)
//! - `palette` the command palette and the book menu
//! - `settings` theme, fonts, sizes, device name, backup folder (the values)
//! - `settings_page` the Settings page (Page, Backup & Sync, Keys)
//! - `themes`  your own colour themes (`themes.txt`)
//! - `theme_editor` making one: colour wheel, sliders, name
//! - `update`  the update button (new version from GitHub)
//! - `net`     downloads (through the curl program)
//! - `history` earlier versions of every file (scene history)
//! - `history_page` the History page (Space h)
//! - `meta`    plot notes at the top of a scene (pov, status, summary)
//! - `plot`    the plot page (Space p)
//! - `map`     the map page (world map and region cards)
//! - `app`     ties everything together

// On Windows: no black console window next to the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod archive;
mod backup;
mod buffer;
mod clip;
mod compile;
mod emphasis;
mod find;
mod focus;
mod history;
mod icon;
mod icon_picker;
mod icons;
mod history_page;
mod input;
mod map;
mod meta;
mod net;
mod notes;
mod palette;
mod plot;
mod plots;
mod project;
#[cfg(debug_assertions)]
mod script;
mod keys;
mod settings;
mod settings_page;
mod stats;
mod theme_editor;
mod themes;
mod tree;
mod update;
mod view;
mod vim;
mod zip;
#[cfg(test)]
mod bench;

use std::path::PathBuf;

/// The app's name, as people see it. The only place it is written.
pub const NAME: &str = "PipeTales";
/// The same, for file and folder names (the program, the settings folder).
pub const ID: &str = "pipetales";

const HELP: &str = "PipeTales — a minimal writing app

usage: pipetales [book-folder]

Without an argument it opens the last book (or Documents/PipeTales/My Book).
Space e  tree   ·   Space l  PDF   ·   Space l v  view PDF   ·   Space g  daily goal
";

fn main() -> eframe::Result {
    #[cfg(debug_assertions)]
    let _ = script::START.set(std::time::Instant::now());
    let mut book = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(());
            }
            "-V" | "--version" => {
                println!("{ID} {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => book = Some(PathBuf::from(arg)),
        }
    }

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(NAME)
            .with_app_id(ID)
            .with_icon(icon::window_icon())
            .with_inner_size([1000.0, 760.0])
            .with_min_inner_size([420.0, 300.0])
            // a test window never takes the keyboard from what you are doing
            .with_active(!(cfg!(debug_assertions) && std::env::var_os("VWRITER_TEST_KEYS").is_some())),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(NAME, options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, book)))))
}
