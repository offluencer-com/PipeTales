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
use std::process::{Command, Stdio};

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

/// The template of this book (created from the default the first time).
pub fn template_path(book: &Book) -> PathBuf {
    book.root.join(META).join("template.tex")
}

pub fn full_document(book: &Book) -> String {
    let path = template_path(book);
    let template = match fs::read_to_string(&path) {
        Ok(t) if t.contains("%%BODY%%") => t,
        _ => {
            let _ = fs::create_dir_all(path.parent().unwrap_or(&book.root));
            let _ = fs::write(&path, DEFAULT_TEMPLATE);
            DEFAULT_TEMPLATE.to_string()
        }
    };
    let info = book.info();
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
fn quiet_command(program: &str) -> Command {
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
pub fn build_pdf(book: &Book) -> Result<PathBuf, String> {
    let build = book.root.join(BUILD);
    fs::create_dir_all(&build).map_err(|e| e.to_string())?;
    fs::write(build.join("main.tex"), full_document(book)).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(build.join("main.pdf"));

    let engine = ["pdflatex", "lualatex", "xelatex"].into_iter().find(|e| program_exists(e));
    let Some(engine) = engine else {
        return Err("LaTeX nije instaliran (treba pdflatex, lualatex ili xelatex)".into());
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

    let log = fs::read_to_string(build.join("main.log")).unwrap_or_default();
    let pdf = build.join("main.pdf");
    if let Some(err) = first_log_error(&log) {
        return Err(format!("LaTeX greška: {err}"));
    }
    if !pdf.is_file() {
        return Err("PDF nije napravljen, pogledaj build/main.log".into());
    }
    let out = pdf_path(book);
    fs::copy(&pdf, &out).map_err(|_| "ne mogu da prepišem PDF: zatvori ga u drugom programu pa probaj opet".to_string())?;
    Ok(out)
}

/// Opens a PDF in the system viewer. On Linux zathura is used when it is
/// installed (it reloads by itself after every compile). Returns the
/// viewer process when it can be followed, to avoid opening it twice.
pub fn open_pdf(path: &Path) -> Result<Option<std::process::Child>, String> {
    if !path.is_file() {
        return Err("još nema PDF-a: kompajliraj sa Space l".into());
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
        let pdf = build_pdf(&book).unwrap();
        assert!(pdf.is_file());
        assert_eq!(pdf.file_name().unwrap(), "Probna knjiga.pdf");
        assert!(fs::metadata(&pdf).unwrap().len() > 1000);
        let tex = fs::read_to_string(book.root.join("build/main.tex")).unwrap();
        assert!(tex.contains("{images/mapa sjevera.png}"));
        let log = fs::read_to_string(book.root.join("build/main.log")).unwrap();
        assert!(log.contains("mapa sjevera.png"), "the picture was included");
    }
}
