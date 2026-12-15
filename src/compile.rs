//! Turning the book into a PDF with LaTeX.
//!
//! While you write, scenes are plain text. Only when you compile (`Space l`)
//! the text is converted to LaTeX and the PDF is built in the background,
//! so writing never waits for it.
//!
//! Conversion rules for scene text:
//! - every line is a paragraph
//! - `--` (or `---`) becomes the long dialogue dash —
//! - `*text*` becomes italic, `**text**` bold
//! - a line with only `***` or `* * *` is a scene break (the ornament)
//! - `![](images/x.png)` puts a picture in the book
//! - LaTeX special characters (`% & # $ _ { } ~ ^ \`) are printed as typed
//! - between scenes of a chapter comes `\scenebreak`
//! - the first letter of every chapter becomes a big drop cap (`\dropcap`)

use std::fs;
use std::path::{Path, PathBuf};

use crate::net::quiet_command;
use crate::project::{BUILD, Book, META};

pub const DEFAULT_TEMPLATE: &str = include_str!("template.tex");

/// Escapes one character for LaTeX (most characters stay as they are).
fn escape_char(c: char, out: &mut String) {
    match c {
        '\\' => out.push_str("\\textbackslash{}"),
        '{' => out.push_str("\\{"),
        '}' => out.push_str("\\}"),
        '$' => out.push_str("\\$"),
        '&' => out.push_str("\\&"),
        '#' => out.push_str("\\#"),
        '%' => out.push_str("\\%"),
        '_' => out.push_str("\\_"),
        '~' => out.push_str("\\textasciitilde{}"),
        '^' => out.push_str("\\textasciicircum{}"),
        '\t' => out.push(' '),
        c => out.push(c),
    }
}

/// Plain text (no markup) escaped for LaTeX, for titles and names.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        escape_char(c, &mut out);
    }
    out
}

/// Position of the closing `*` / `**` for an opening one ending at `from`.
fn find_closing(chars: &[char], from: usize, strong: bool) -> Option<usize> {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '*' {
            let double = j + 1 < chars.len() && chars[j + 1] == '*';
            if strong && double {
                return Some(j);
            }
            if !strong && !double {
                return Some(j);
            }
            if !strong && double {
                // skip a "**" pair inside italic text
                j += 2;
                continue;
            }
        }
        j += 1;
    }
    None
}

/// One paragraph of scene text to LaTeX: escaping, dashes and emphasis.
pub fn inline_to_latex(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 16);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '*' {
            let strong = i + 1 < chars.len() && chars[i + 1] == '*';
            let mark = if strong { 2 } else { 1 };
            let start = i + mark;
            if start < chars.len()
                && !chars[start].is_whitespace()
                && let Some(end) = find_closing(&chars, start, strong)
                && end > start
            {
                let inner: String = chars[start..end].iter().collect();
                out.push_str(if strong { "\\textbf{" } else { "\\emph{" });
                out.push_str(&inline_to_latex(&inner));
                out.push('}');
                i = end + mark;
                continue;
            }
            out.push('*');
            i += 1;
            continue;
        }
        if c == '-' {
            let mut n = 0;
            while i + n < chars.len() && chars[i + n] == '-' {
                n += 1;
            }
            out.push_str(if n >= 2 { "—" } else { "-" });
            i += n;
            continue;
        }
        escape_char(c, &mut out);
        i += 1;
    }
    out
}

fn is_scene_break(line: &str) -> bool {
    let t: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    t == "***" || t == "⁂"
}

/// `![alt](path)` → `(alt, path)`.
pub fn parse_image(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix("![")?;
    let (alt, rest) = rest.split_once("](")?;
    let path = rest.strip_suffix(')')?;
    Some((alt, path.trim()))
}

/// First paragraph of a chapter: the first letter becomes a drop cap and
/// the rest of the first word follows it in small capitals.
fn with_drop_cap(p: &str) -> String {
    let mut chars = p.chars();
    let Some(first) = chars.next() else { return String::new() };
    if !first.is_alphabetic() {
        return inline_to_latex(p);
    }
    let rest: String = chars.collect();
    let word_len = rest.chars().take_while(|c| c.is_alphabetic()).count();
    let byte = rest.char_indices().nth(word_len).map_or(rest.len(), |(i, _)| i);
    let (word, tail) = rest.split_at(byte);
    format!("\\dropcap{{{}}}{{{}}}{}", escape(&first.to_string()), escape(word), inline_to_latex(tail))
}

/// One scene file to LaTeX. `book_root` is used to check that pictures exist.
pub fn scene_to_latex(text: &str, first_in_chapter: bool, book_root: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut need_drop_cap = first_in_chapter;
    for line in text.lines() {
        if crate::meta::is_meta_line(line) {
            continue; // plot notes (pov, status, summary) are not printed
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if is_scene_break(line) {
            parts.push("\\scenebreak".into());
            continue;
        }
        if let Some((_, path)) = parse_image(line) {
            let full = book_root.join(path);
            if !path.is_empty() && full.is_file() {
                // relative paths are found through \graphicspath{{../}} in the template
                let p = path.replace('\\', "/");
                parts.push(format!("\\begin{{center}}\\includegraphics[width=0.8\\linewidth,height=0.4\\textheight,keepaspectratio]{{{p}}}\\end{{center}}"));
            }
            continue;
        }
        if need_drop_cap {
            parts.push(with_drop_cap(line));
            need_drop_cap = false;
        } else {
            parts.push(inline_to_latex(line));
        }
    }
    parts.join("\n\n")
}

/// The body of the book: chapters with their scenes, in tree order.
pub fn book_body(book: &Book) -> String {
    let mut out = String::new();
    for (title, scenes) in book.chapters() {
        out.push_str(&format!("\\chapter{{{}}}\n", escape(&title)));
        let mut first = true;
        for scene in scenes {
            let text = fs::read_to_string(&scene).unwrap_or_default();
            let latex = scene_to_latex(&text, first, &book.root);
            if latex.trim().is_empty() {
                continue;
            }
            if !first {
                out.push_str("\n\\scenebreak\n\n");
            }
            out.push_str(&latex);
            out.push('\n');
            first = false;
        }
        out.push('\n');
    }
    out
}

/// The dedication on its own page, centered, in italics. Empty text: nothing.
pub fn dedication_to_latex(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty() && !crate::meta::is_meta_line(l) && parse_image(l).is_none())
        .map(|l| inline_to_latex(l.trim()))
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "\\cleardoublepage\\thispagestyle{{empty}}\n\\vspace*{{0.28\\textheight}}\n\
         \\begin{{center}}\\itshape\n{}\n\\end{{center}}\n\\cleardoublepage\n",
        lines.join("\\\\[0.6em]\n")
    )
}

/// The template of this book (created from the default the first time).
pub fn template_path(book: &Book) -> PathBuf {
    book.root.join(META).join("template.tex")
}

/// The part of a template that picks the font for LuaLaTeX/XeLaTeX/Tectonic.
fn font_block(t: &str) -> Option<std::ops::Range<usize>> {
    let start = t.find("  \\usepackage{fontspec}")?;
    let end = start + t[start..].find("  \\newcommand{\\spaced}[1]{{\\spacedfont #1}}")?;
    Some(start..end)
}

/// Templates made by Vwriter 0.1/0.2 looked fonts up by their system name,
/// which fails without that font installed (for example with the built-in
/// LaTeX on Windows: "Latin Modern Roman cannot be found"). Only that font
/// part is replaced; any other change you made to the template stays.
fn upgrade_font_block(t: &str) -> Option<String> {
    let old = font_block(t)?;
    let block = &t[old.clone()];
    // made by 0.1/0.2 (name lookup), or by 0.2.1 before the double check
    let outdated = block.contains("{\\def\\vwfont{Latin Modern Roman}")
        || (block.contains("\\IfFileExists{EBGaramond-Regular.otf}") && !block.contains("\\vwgaramond"));
    if !outdated {
        return None;
    }
    let new = font_block(DEFAULT_TEMPLATE)?;
    Some(format!("{}{}{}", &t[..old.start], &DEFAULT_TEMPLATE[new], &t[old.end..]))
}

pub fn full_document(book: &Book) -> String {
    let path = template_path(book);
    let template = match fs::read_to_string(&path) {
        Ok(t) if t.contains("%%BODY%%") => match upgrade_font_block(&t) {
            Some(new) => {
                let _ = crate::stats::write_atomic(&path, new.as_bytes());
                new
            }
            None => t,
        },
        _ => {
            let _ = fs::create_dir_all(path.parent().unwrap_or(&book.root));
            let _ = crate::stats::write_atomic(&path, DEFAULT_TEMPLATE.as_bytes());
            DEFAULT_TEMPLATE.to_string()
        }
    };
    let info = book.info();
    let dedication = dedication_to_latex(&book.dedication());
    let template = if template.contains("%%DEDICATION%%") {
        template.replace("%%DEDICATION%%", &dedication)
    } else {
        // templates from before 0.3: the dedication goes before the contents
        let at = template.find("{\\pagestyle{empty}\\tableofcontents").or_else(|| template.find("%%BODY%%")).unwrap_or(0);
        format!("{}{}\n{}", &template[..at], dedication, &template[at..])
    };
    template
        .replace("%%TITLE%%", &escape(&info.title))
        .replace("%%AUTHOR%%", &escape(&info.author))
        .replace("%%DATE%%", &escape(&info.date))
        .replace("%%BODY%%", &book_body(book))
}

// ----------------------------------------------------------------------
// Running LaTeX
// ----------------------------------------------------------------------

/// A command that does not flash a console window on Windows.
fn program_exists(name: &str) -> bool {
    quiet_command(name).arg("--version").status().is_ok()
}

/// First error message from a LaTeX log ("! Undefined control sequence. l.42").
fn first_log_error(log: &str) -> Option<String> {
    let lines: Vec<&str> = log.lines().collect();
    let i = lines.iter().position(|l| l.starts_with("! "))?;
    let mut msg = lines[i][2..].trim().to_string();
    if let Some(l) = lines[i + 1..].iter().take(8).find(|l| l.starts_with("l.")) {
        let short: String = l.chars().take(60).collect();
        msg.push_str(&format!("  ({short})"));
    }
    Some(msg)
}

/// File name for the finished PDF, from the book title.
fn pdf_name(title: &str) -> String {
    let clean: String = title.chars().filter(|c| !r#"/\:*?"<>|"#.contains(*c) && !c.is_control()).collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() { "book.pdf".into() } else { format!("{clean}.pdf") }
}

/// Where the last compiled PDF of a book is.
pub fn pdf_path(book: &Book) -> PathBuf {
    book.root.join(pdf_name(&book.info().title))
}

/// Builds the PDF. Blocks until done, so call it from a background thread.
/// Returns the path of the PDF (a copy next to `book.txt`).
///
/// A LaTeX installed on the computer is used first (pdflatex, lualatex,
/// xelatex). Without one, Vwriter uses its own LaTeX, Tectonic: it is
/// downloaded once (about 15 MB), and on the first PDF it fetches the LaTeX
/// packages the book needs. After that it works offline. `status` gets short
/// messages about that first-time download.
pub fn build_pdf(book: &Book, status: &dyn Fn(String)) -> Result<PathBuf, String> {
    let build = book.root.join(BUILD);
    fs::create_dir_all(&build).map_err(|e| e.to_string())?;
    fs::write(build.join("main.tex"), full_document(book)).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(build.join("main.pdf"));

    let engine = ["pdflatex", "lualatex", "xelatex"].into_iter().find(|e| program_exists(e));
    #[cfg(debug_assertions)]
    let engine = engine.filter(|_| std::env::var_os("VWRITER_FORCE_TECTONIC").is_none());
    let Some(engine) = engine else {
        let tectonic = tectonic::ensure(status)?;
        status("building PDF (the first time LaTeX downloads its packages, a few minutes)…".into());
        tectonic::run(&tectonic, &build)?;
        return finish(book, &build);
    };
    let args = ["-interaction=nonstopmode", "-halt-on-error", "main.tex"];
    let use_latexmk = !cfg!(windows) && program_exists("latexmk");
    if use_latexmk {
        quiet_command("latexmk")
            .current_dir(&build)
            .arg(format!("-{engine}"))
            .args(args)
            .status()
            .map_err(|e| e.to_string())?;
    } else {
        // Twice for the table of contents, a third time only if asked to.
        for run in 0..3 {
            quiet_command(engine).current_dir(&build).args(args).status().map_err(|e| e.to_string())?;
            let log = fs::read_to_string(build.join("main.log")).unwrap_or_default();
            if first_log_error(&log).is_some() || (run >= 1 && !log.contains("Rerun to get")) {
                break;
            }
        }
    }

    finish(book, &build)
}

/// Checks the LaTeX log and copies the PDF next to book.txt.
fn finish(book: &Book, build: &Path) -> Result<PathBuf, String> {
    let log = fs::read_to_string(build.join("main.log")).unwrap_or_default();
    let pdf = build.join("main.pdf");
    if let Some(err) = first_log_error(&log) {
        return Err(format!("LaTeX error: {err}"));
    }
    if !pdf.is_file() {
        return Err("no PDF was made, see build/main.log".into());
    }
    let out = pdf_path(book);
    fs::copy(&pdf, &out).map_err(|_| "cannot overwrite the PDF: close it in the other program and try again".to_string())?;
    Ok(out)
}

/// Vwriter's own LaTeX, for computers without one.
mod tectonic {
    use std::fs;
    use std::path::{Path, PathBuf};

    use crate::net;

    const VERSION: &str = "0.17.0";

    fn archive_name() -> String {
        if cfg!(windows) {
            format!("tectonic-{VERSION}-x86_64-pc-windows-msvc.zip")
        } else if cfg!(target_os = "macos") {
            format!("tectonic-{VERSION}-x86_64-apple-darwin.tar.gz")
        } else {
            format!("tectonic-{VERSION}-x86_64-unknown-linux-musl.tar.gz")
        }
    }

    fn program_path() -> PathBuf {
        let name = if cfg!(windows) { "tectonic.exe" } else { "tectonic" };
        crate::stats::config_dir().join("tectonic").join(name)
    }

    /// The Tectonic program, downloaded the first time it is needed.
    pub fn ensure(status: &dyn Fn(String)) -> Result<PathBuf, String> {
        if super::program_exists("tectonic") {
            return Ok(PathBuf::from("tectonic"));
        }
        let exe = program_path();
        if exe.is_file() {
            return Ok(exe);
        }
        status("first PDF: downloading LaTeX (Tectonic, once, ~15 MB)…".into());
        let dir = exe.parent().expect("has a parent").to_path_buf();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let archive = dir.join(archive_name());
        let url = format!(
            "https://github.com/tectonic-typesetting/tectonic/releases/download/tectonic%40{VERSION}/{}",
            archive_name()
        );
        net::download(&url, &archive).map_err(|e| format!("LaTeX is not installed and the {e}"))?;
        let unpacked = net::unpack(&archive, &dir);
        let _ = fs::remove_file(&archive);
        unpacked?;
        if !exe.is_file() {
            return Err("Tectonic was not unpacked correctly".into());
        }
        Ok(exe)
    }

    /// Builds build/main.tex into build/main.pdf (Tectonic reruns by itself).
    pub fn run(exe: &Path, build: &Path) -> Result<(), String> {
        let out = net::quiet_command(&exe.to_string_lossy())
            .current_dir(build)
            .args(["--keep-logs", "--chatter", "minimal", "main.tex"])
            .stderr(std::process::Stdio::piped())
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            return Ok(());
        }
        let log = fs::read_to_string(build.join("main.log")).unwrap_or_default();
        if super::first_log_error(&log).is_some() {
            return Ok(()); // finish() reports the LaTeX error from the log
        }
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err.lines().find(|l| l.contains("error")).unwrap_or("").trim().to_string();
        Err(if line.is_empty() { "Tectonic failed (it needs internet the first time)".into() } else { format!("Tectonic: {line}") })
    }
}

/// Opens a file (a picture) in the program the system uses for it, or a
/// folder in the file manager.
pub fn open_with_system(path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("not found: {}", path.display()));
    }
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    quiet_command(program).arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Opens a PDF in the system viewer. On Linux zathura is used when it is
/// installed (it reloads by itself after every compile). Returns the
/// viewer process when it can be followed, to avoid opening it twice.
pub fn open_pdf(path: &Path) -> Result<Option<std::process::Child>, String> {
    if !path.is_file() {
        return Err("no PDF yet: build it with Space l".into());
    }
    #[cfg(windows)]
    {
        // explorer opens the file with the default PDF program
        quiet_command("explorer").arg(path).spawn().map_err(|e| e.to_string())?;
        Ok(None)
    }
    #[cfg(target_os = "macos")]
    {
        quiet_command("open").arg(path).spawn().map_err(|e| e.to_string())?;
        Ok(None)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        if let Ok(child) = quiet_command("zathura").arg(path).spawn() {
            return Ok(Some(child));
        }
        quiet_command("xdg-open").arg(path).spawn().map_err(|e| e.to_string())?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project;

    #[test]
    fn dedication_and_scene_notes_in_the_pdf() {
        assert_eq!(dedication_to_latex(""), "");
        assert_eq!(dedication_to_latex("\n  \n"), "", "an empty dedication makes no page");
        let d = dedication_to_latex("Mojoj majci,\nkoja je čuvala vatru.\n");
        assert!(d.contains("Mojoj majci,\\\\[0.6em]") && d.contains("\\cleardoublepage"), "{d}");
        let scene = scene_to_latex("%% pov: Vladis\n%% status: draft\nSnijeg je padao.\n", true, Path::new("/"));
        assert!(!scene.contains("Vladis") && !scene.contains("draft") && scene.contains("je padao."), "{scene}");
    }

    #[test]
    fn old_templates_get_a_font_block_that_always_works() {
        for old in [include_str!("../tests/old-templates/0.1.tex"), include_str!("../tests/old-templates/0.2.tex")] {
            let edited = old.replace("\\setstretch{1.15}", "\\setstretch{1.3}");
            let new = upgrade_font_block(&edited).expect("old template is upgraded");
            assert!(!new.contains("Latin Modern Roman"));
            assert!(new.contains("\\IfFileExists{EBGaramond-Regular.otf}"));
            assert!(new.contains("\\setstretch{1.3}"), "the user's own change stays");
            assert_eq!(upgrade_font_block(&new), None, "upgraded only once");
        }
        assert_eq!(upgrade_font_block(DEFAULT_TEMPLATE), None);
    }

    #[test]
    fn dashes_become_em_dash() {
        assert_eq!(inline_to_latex("-- Stoj! -- reče."), "— Stoj! — reče.");
        assert_eq!(inline_to_latex("a---b"), "a—b");
        assert_eq!(inline_to_latex("dvo-spratna"), "dvo-spratna");
    }

    #[test]
    fn special_characters_are_escaped() {
        assert_eq!(inline_to_latex("100% & #1 $5 a_b {x} ~ ^ \\"), "100\\% \\& \\#1 \\$5 a\\_b \\{x\\} \\textasciitilde{} \\textasciicircum{} \\textbackslash{}");
        assert_eq!(escape("Ko ide?"), "Ko ide?");
    }

    #[test]
    fn emphasis() {
        assert_eq!(inline_to_latex("*Znači istina je*, pomisli."), "\\emph{Znači istina je}, pomisli.");
        assert_eq!(inline_to_latex("**jako** i *malo*"), "\\textbf{jako} i \\emph{malo}");
        assert_eq!(inline_to_latex("*a **b** c*"), "\\emph{a \\textbf{b} c}");
        assert_eq!(inline_to_latex("2 * 3 = 6"), "2 * 3 = 6");
        assert_eq!(inline_to_latex("zvjezdica* sama"), "zvjezdica* sama");
        assert_eq!(inline_to_latex("**"), "**");
    }

    #[test]
    fn drop_cap_on_first_paragraph_of_chapter() {
        let root = Path::new("/nonexistent");
        let s = scene_to_latex("Kao krivac pred sudom.\n\nDrugi pasus.", true, root);
        assert_eq!(s, "\\dropcap{K}{ao} krivac pred sudom.\n\nDrugi pasus.");
        assert_eq!(scene_to_latex("Čovjek.", true, root), "\\dropcap{Č}{ovjek}.");
        assert_eq!(scene_to_latex("A onda.", true, root), "\\dropcap{A}{} onda.");
        assert_eq!(scene_to_latex("-- Ustaj!", true, root), "— Ustaj!");
        assert_eq!(scene_to_latex("Kao.", false, root), "Kao.");
    }

    #[test]
    fn scene_breaks_and_missing_images() {
        let root = Path::new("/nonexistent");
        assert_eq!(scene_to_latex("a\n***\nb\n* * *\nc", false, root), "a\n\n\\scenebreak\n\nb\n\n\\scenebreak\n\nc");
        assert_eq!(scene_to_latex("a\n![](images/nema.png)\nb", false, root), "a\n\nb");
        assert_eq!(parse_image("![portrait](images/a b.png)"), Some(("portrait", "images/a b.png")));
        assert_eq!(parse_image("![banner]()"), Some(("banner", "")));
        assert_eq!(parse_image("nije slika"), None);
    }

    #[test]
    fn whole_book_in_tree_order() {
        let root = project::tests_support::temp_dir("compile-body");
        let book = Book::open(&root).unwrap();
        let chs = book.root.join(project::CHAPTERS);
        let c1 = project::create(&book, &chs, None, "Polazak").unwrap();
        let c2 = project::create(&book, &chs, Some("Polazak"), "Tinta & snijeg").unwrap();
        let s1 = project::create(&book, &c1, None, "jutro").unwrap();
        let s2 = project::create(&book, &c1, Some("jutro.txt"), "put").unwrap();
        let s3 = project::create(&book, &c2, None, "x").unwrap();
        fs::write(&s1, "Danas je poseban dan.\n-- Konji su spremni!\n").unwrap();
        fs::write(&s2, "Put je bio dug.\n").unwrap();
        fs::write(&s3, "Iz daljine.\n").unwrap();
        let body = book_body(&book);
        assert_eq!(
            body,
            "\\chapter{Polazak}\n\\dropcap{D}{anas} je poseban dan.\n\n— Konji su spremni!\n\n\\scenebreak\n\nPut je bio dug.\n\n\
             \\chapter{Tinta \\& snijeg}\n\\dropcap{I}{z} daljine.\n\n"
        );
        project::move_in_order(&book, &s2, -1).unwrap();
        assert!(book_body(&book).starts_with("\\chapter{Polazak}\n\\dropcap{P}{ut} je bio dug."));
        let doc = full_document(&book);
        assert!(doc.contains("\\newcommand{\\booktitle}{"));
        assert!(!doc.contains("%%"));
        assert!(template_path(&book).is_file());
    }

    /// Builds a real PDF when LaTeX is installed (skipped otherwise).
    #[test]
    fn real_pdf_build() {
        if !program_exists("lualatex") && !program_exists("pdflatex") {
            eprintln!("LaTeX not installed, skipping");
            return;
        }
        let root = project::tests_support::temp_dir("compile-pdf");
        let book = Book::open(&root.join("Probna knjiga")).unwrap();
        let chs = book.root.join(project::CHAPTERS);
        let c1 = project::create(&book, &chs, None, "Polazak").unwrap();
        let s1 = project::create(&book, &c1, None, "jutro").unwrap();
        let s2 = project::create(&book, &c1, None, "veče").unwrap();
        fs::write(&s1, "Kao krivac pred sudom, *na sjeveru* zima čeka. Đurđevdan, ćup, žar, šuma.\n-- Ustaj! -- reče 100% & #1.\n").unwrap();
        fs::create_dir_all(book.root.join("images")).unwrap();
        image::RgbaImage::from_pixel(40, 30, image::Rgba([200, 100, 50, 255])).save(book.root.join("images/mapa sjevera.png")).unwrap();
        fs::write(&s2, "Drugi dio.\n***\n![](images/mapa sjevera.png)\nTreći dio.\n").unwrap();
        let pdf = build_pdf(&book, &|_| {}).unwrap();
        assert!(pdf.is_file());
        assert_eq!(pdf.file_name().unwrap(), "Probna knjiga.pdf");
        assert!(fs::metadata(&pdf).unwrap().len() > 1000);
        let tex = fs::read_to_string(book.root.join("build/main.tex")).unwrap();
        assert!(tex.contains("{images/mapa sjevera.png}"));
        let log = fs::read_to_string(book.root.join("build/main.log")).unwrap();
        assert!(log.contains("mapa sjevera.png"), "the picture was included");
    }
}
