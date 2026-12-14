//! Vwriter: a minimal, fast writing app with Vim keys.
//!
//! The code is split into small parts:
//! - `buffer`  the text of the open file, undo/redo
//! - `vim`     Vim keys (Normal, Insert, Visual, `:` commands)
//! - `project` the book on disk: chapters, scenes, ideas, worldbuild, order
//! - `compile` text → LaTeX → PDF
//! - `stats`   word count, daily goal, settings file
//! - `view`    drawing the text (typewriter scrolling, pictures)
//! - `tree`    the side tree (nvim-tree keys)
//! - `input`   one-line text field (names, goal)
//! - `app`     ties everything together

// On Windows: no black console window next to the app.
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod buffer;
mod compile;
mod input;
mod project;
#[cfg(debug_assertions)]
mod script;
mod stats;
mod tree;
mod view;
mod vim;

use std::path::PathBuf;

const HELP: &str = "Vwriter — minimalna aplikacija za pisanje

upotreba: vwriter [folder-knjige]

Bez argumenta otvara posljednju knjigu (ili Documents/Vwriter/Nova knjiga).
Space e  tree   ·   Space l  PDF   ·   Space l v  pogledaj PDF   ·   Space g  dnevni cilj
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
