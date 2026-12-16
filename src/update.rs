//! The update button: asks GitHub for the newest release, downloads the
//! program for this system and puts it in place of the running one. Then
//! the app restarts itself. All of it happens in a background thread.
//!
//! First click: check. If there is a newer version the button says
//! "install v…", and the second click installs it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;

use crate::net;

/// (Renamed from offluencer-com/vwriter; GitHub sends the old address here, so old versions still update.)
const REPO: &str = "offluencer-com/PipeTales";

/// Name of the program file in a GitHub release, for this system.
/// (Up to 0.6.1 releases also carried the old `vwriter-…` names for Vwriter 0.4–0.5.)
pub const ASSET: &str = if cfg!(windows) { "pipetales-windows-x86_64.exe" } else { "pipetales-linux-x86_64" };

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    Checking,
    UpToDate,
    Available { version: String, url: String },
    Installing,
    /// Installed; the app should restart with the new program.
    Installed(String),
}

pub enum Msg {
    State(State),
    Error(String),
}

pub struct Updater {
    pub state: State,
    rx: Option<Receiver<Msg>>,
}

pub fn current_version() -> String {
    #[cfg(debug_assertions)]
    if let Ok(v) = std::env::var("VWRITER_FAKE_VERSION") {
        return v; // tests: pretend to be an old version
    }
    env!("CARGO_PKG_VERSION").to_string()
}

impl Updater {
    pub fn new() -> Self {
        remove_leftovers();
        Updater { state: State::Idle, rx: None }
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    /// Text of the button.
    pub fn label(&self) -> String {
        match &self.state {
            State::Idle => "update".into(),
            State::Checking => "checking…".into(),
            State::UpToDate => "up to date ✓".into(),
            State::Available { version, .. } => format!("install {version}"),
            State::Installing => "installing…".into(),
            State::Installed(_) => "restart…".into(),
        }
    }

    /// The button was pressed: check, or install what the check found.
    pub fn press(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let (tx, rx) = channel();
        let ctx2 = ctx.clone();
        let send = move |m: Msg| {
            let _ = tx.send(m);
            ctx2.request_repaint();
        };
        match self.state.clone() {
            State::Available { version, url } => {
                self.state = State::Installing;
                std::thread::spawn(move || {
                    send(match install(&url) {
                        Ok(()) => Msg::State(State::Installed(version)),
                        Err(e) => Msg::Error(e),
                    })
                });
            }
            State::Installing | State::Installed(_) => return,
            _ => {
                self.state = State::Checking;
                std::thread::spawn(move || {
                    send(match check() {
                        Ok(s) => Msg::State(s),
                        Err(e) => Msg::Error(e),
                    })
                });
            }
        }
        self.rx = Some(rx);
    }

    /// Picks up the answer of the background thread. Returns an error
    /// message to show, if there was one.
    pub fn poll(&mut self) -> Option<String> {
        let rx = self.rx.as_ref()?;
        match rx.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.state = State::Idle;
                None
            }
            Ok(Msg::State(s)) => {
                self.rx = None;
                self.state = s;
                None
            }
            Ok(Msg::Error(e)) => {
                self.rx = None;
                self.state = State::Idle;
                Some(e)
            }
        }
    }
}

/// Asks GitHub for the newest release.
fn check() -> Result<State, String> {
    let json = net::fetch_text(&format!("https://api.github.com/repos/{REPO}/releases/latest"))?;
    decide(&json, &current_version())
}

/// From GitHub's answer: is there something newer for this system?
fn decide(json: &str, current: &str) -> Result<State, String> {
    let tag = net::json_string(json, "tag_name").ok_or("GitHub did not return a version")?;
    let newer = match (net::parse_version(&tag), net::parse_version(current)) {
        (Some(latest), Some(mine)) => latest > mine,
        _ => false,
    };
    if !newer {
        return Ok(State::UpToDate);
    }
    let url = net::json_strings(json, "browser_download_url")
        .into_iter()
        .find(|u| u.ends_with(&format!("/{ASSET}")))
        .ok_or_else(|| format!("{tag} has no download for this system yet"))?;
    Ok(State::Available { version: tag, url })
}

/// Downloads the new program next to the running one and swaps them.
fn install(url: &str) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("cannot find the program file")?.to_path_buf();
    let new = dir.join(".vwriter-update");
    if fs::write(&new, b"").is_err() {
        return Err(format!(
            "no permission to write to {} (installed by a package manager? update it there)",
            dir.display()
        ));
    }
    net::download(url, &new)?;
    if let Err(e) = looks_like_program(&new) {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    replace_program(&new, &exe)
}

/// A small check that the download is a real program for this system,
/// not an error page.
fn looks_like_program(path: &Path) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    let magic: &[u8] = if cfg!(windows) { b"MZ" } else { b"\x7fELF" };
    if bytes.len() < 1_000_000 || !bytes.starts_with(magic) {
        return Err("the download is not a valid program; nothing was changed".into());
    }
    Ok(())
}

/// Puts `new` in place of `exe`. A running program can be renamed (Windows)
/// or replaced (Linux), so this works while the app is open.
pub fn replace_program(new: &Path, exe: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(new, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        fs::rename(new, exe).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let old = old_path(exe);
        let _ = fs::remove_file(&old);
        fs::rename(exe, &old).map_err(|e| e.to_string())?;
        if let Err(e) = fs::rename(new, exe) {
            let _ = fs::rename(&old, exe); // put the old one back
            return Err(e.to_string());
        }
        Ok(())
    }
}

#[cfg_attr(unix, allow(dead_code))]
fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("old")
}

/// Windows keeps the replaced program as `pipetales.old` until the next start.
fn remove_leftovers() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(old_path(&exe));
        if let Some(dir) = exe.parent() {
            let _ = fs::remove_file(dir.join(".vwriter-update"));
        }
    }
}

/// Starts the (new) program again with the same book.
pub fn restart(book: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    std::process::Command::new(exe).arg(book).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests_support::temp_dir;

    const JSON: &str = r#"{"tag_name":"v0.3.0","assets":[
        {"browser_download_url":"https://github.com/x/releases/download/v0.3.0/vwriter-linux-x86_64"},
        {"browser_download_url":"https://github.com/x/releases/download/v0.3.0/pipetales-linux-x86_64"},
        {"browser_download_url":"https://github.com/x/releases/download/v0.3.0/vwriter-windows-x86_64.exe"},
        {"browser_download_url":"https://github.com/x/releases/download/v0.3.0/pipetales-windows-x86_64.exe"}]}"#;

    #[test]
    fn newer_release_is_offered() {
        match decide(JSON, "0.2.0").unwrap() {
            State::Available { version, url } => {
                assert_eq!(version, "v0.3.0");
                assert!(url.ends_with(&format!("/{ASSET}")));
                assert!(url.contains("/pipetales-"), "the new name, not the one kept for old versions");
            }
            s => panic!("{s:?}"),
        }
        assert_eq!(decide(JSON, "0.3.0").unwrap(), State::UpToDate);
        assert_eq!(decide(JSON, "1.0.0").unwrap(), State::UpToDate, "never downgrade");
        assert!(decide(r#"{"tag_name":"v9.0.0","assets":[]}"#, "0.1.0").is_err());
        assert!(decide("{}", "0.1.0").is_err());
    }

    #[test]
    fn program_is_swapped() {
        let dir = temp_dir("update");
        let exe = dir.join(if cfg!(windows) { "vwriter.exe" } else { "vwriter" });
        let new = dir.join(".vwriter-update");
        fs::write(&exe, b"old").unwrap();
        fs::write(&new, b"new").unwrap();
        replace_program(&new, &exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"new");
        assert!(!new.exists());
    }

    #[test]
    fn error_pages_are_not_installed() {
        let dir = temp_dir("update-bad");
        let f = dir.join("x");
        fs::write(&f, b"<html>Not Found</html>").unwrap();
        assert!(looks_like_program(&f).is_err());
    }
}
