//! Downloads, through the `curl` program that Linux and Windows 10/11
//! already have. This keeps the app small: no HTTP or TLS library inside,
//! and nothing touches the network unless you ask for it (update button,
//! or the first PDF on a computer without LaTeX).

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// A command that never opens a console window on Windows.
pub fn quiet_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn curl() -> Command {
    let mut cmd = quiet_command("curl");
    // -f: fail on HTTP errors, -L: follow redirects, -sS: quiet but show errors
    cmd.args(["-fsSL", "--retry", "2", "--connect-timeout", "15"]);
    cmd
}

/// Reads a small text (like a JSON answer) from the internet.
pub fn fetch_text(url: &str) -> Result<String, String> {
    let out = curl()
        .args(["--max-time", "30", url])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| "the curl program is missing".to_string())?;
    if !out.status.success() {
        return Err(no_internet(&out.stderr));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

/// Downloads a file to `dest`.
pub fn download(url: &str, dest: &Path) -> Result<(), String> {
    let out = curl()
        .args(["--max-time", "900", "-o"])
        .arg(dest)
        .arg(url)
        .stderr(Stdio::piped())
        .output()
        .map_err(|_| "the curl program is missing".to_string())?;
    if !out.status.success() {
        let _ = fs::remove_file(dest);
        return Err(no_internet(&out.stderr));
    }
    Ok(())
}

fn no_internet(stderr: &[u8]) -> String {
    let msg = String::from_utf8_lossy(stderr);
    let first = msg.lines().next().unwrap_or("").trim_start_matches("curl: ").trim();
    if first.is_empty() { "no internet connection".into() } else { format!("download failed: {first}") }
}

/// The value of `"key": "value"` in a JSON text (first one).
pub fn json_string(json: &str, key: &str) -> Option<String> {
    json_strings(json, key).into_iter().next()
}

/// All values of `"key": "value"` in a JSON text, in order. Enough for the
/// GitHub answers we read; no JSON library needed.
pub fn json_strings(json: &str, key: &str) -> Vec<String> {
    let pat = format!("\"{key}\"");
    let mut out = Vec::new();
    let mut rest = json;
    while let Some(i) = rest.find(&pat) {
        rest = &rest[i + pat.len()..];
        let after = rest.trim_start();
        let Some(after) = after.strip_prefix(':') else { continue };
        let Some(after) = after.trim_start().strip_prefix('"') else { continue };
        let mut value = String::new();
        let mut chars = after.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => value.push('\n'),
                    Some(c) => value.push(c),
                    None => break,
                },
                c => value.push(c),
            }
        }
        out.push(value);
    }
    out
}

/// "v0.12.3" → (0, 12, 3). Missing parts are 0.
pub fn parse_version(v: &str) -> Option<(u32, u32, u32)> {
    let v = v.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
    let mut parts = v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).map(|p| p.parse::<u32>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().and_then(|p| p.ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.ok()).unwrap_or(0);
    Some((major, minor, patch))
}

/// Unpacks a .tar.gz or .zip with the `tar` program (Linux, and Windows 10/11
/// whose tar also reads zip files).
pub fn unpack(archive: &Path, into: &Path) -> Result<(), String> {
    let ok = quiet_command("tar")
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .status()
        .map_err(|_| "the tar program is missing".to_string())?
        .success();
    if ok { Ok(()) } else { Err("could not unpack the download".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_github_release_json() {
        let json = r#"{"url":"x","tag_name": "v0.3.1","assets":[
            {"name":"a","browser_download_url":"https://h/v0.3.1/vwriter-linux-x86_64"},
            {"name":"b","browser_download_url" : "https://h/v0.3.1/vwriter-windows-x86_64.exe"}],
            "body":"line \"quoted\"\nnext"}"#;
        assert_eq!(json_string(json, "tag_name").as_deref(), Some("v0.3.1"));
        let urls = json_strings(json, "browser_download_url");
        assert_eq!(urls.len(), 2);
        assert!(urls[1].ends_with("windows-x86_64.exe"));
        assert_eq!(json_string(json, "body").as_deref(), Some("line \"quoted\"\nnext"));
        assert_eq!(json_string(json, "missing"), None);
    }

    #[test]
    fn versions_compare() {
        assert_eq!(parse_version("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_version("tectonic@0.17.1"), Some((0, 17, 1)));
        assert_eq!(parse_version("1.10"), Some((1, 10, 0)));
        assert_eq!(parse_version("nightly"), None);
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
        assert!(parse_version("v1.0.0") > parse_version("0.99.99"));
    }
}
