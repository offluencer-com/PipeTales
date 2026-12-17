//! Plot notes of a scene, kept in a hidden file next to it
//! (`.Jutro.plot.txt` beside `Jutro.txt`), so the text itself stays clean:
//!
//! ```text
//! pov: Vladis
//! status: draft
//! summary: Vladis saddles the horses before dawn.
//! plot: The letters | clue | A letter with no name, in his coat
//! plot: Mira | They meet at the fair
//! ```
//!
//! The tree moves the hidden file with the scene; backup, zip and sync
//! carry it like any file. Older books had the first three as `%% key:
//! value` lines at the top of the scene: `migrate` moves them once.
//! Lines starting with `%%` are still never printed and never counted.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub const PREFIX: &str = "%%";

pub fn is_meta_line(line: &str) -> bool {
    line.starts_with(PREFIX)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Status {
    #[default]
    None,
    Idea,
    Draft,
    Revised,
    Done,
}

impl Status {
    pub const ALL: [Status; 5] = [Status::None, Status::Idea, Status::Draft, Status::Revised, Status::Done];

    pub fn name(self) -> &'static str {
        match self {
            Status::None => "",
            Status::Idea => "idea",
            Status::Draft => "draft",
            Status::Revised => "revised",
            Status::Done => "done",
        }
    }

    pub fn parse(s: &str) -> Status {
        Status::ALL.into_iter().find(|st| st.name().eq_ignore_ascii_case(s.trim())).unwrap_or_default()
    }

    /// The next status (s on the plot page), back to none after done.
    pub fn next(self, forward: bool) -> Status {
        let i = Status::ALL.iter().position(|s| *s == self).unwrap_or(0) as i32;
        let n = Status::ALL.len() as i32;
        Status::ALL[(i + if forward { 1 } else { -1 }).rem_euclid(n) as usize]
    }
}

/// The part a scene plays in a plot line (Rowling writes clues in blue and
/// red herrings in red; Sanderson's promise and payoff).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Role {
    #[default]
    None,
    Setup,
    Clue,
    RedHerring,
    Payoff,
}

impl Role {
    pub const ALL: [Role; 5] = [Role::None, Role::Setup, Role::Clue, Role::RedHerring, Role::Payoff];

    pub fn name(self) -> &'static str {
        match self {
            Role::None => "",
            Role::Setup => "setup",
            Role::Clue => "clue",
            Role::RedHerring => "red herring",
            Role::Payoff => "payoff",
        }
    }

    /// A known role, or None when the text is not one.
    pub fn parse(s: &str) -> Option<Role> {
        let s = s.trim();
        Role::ALL.into_iter().skip(1).find(|r| r.name().eq_ignore_ascii_case(s))
    }

    /// The next role (r on the plot page), back to none after payoff.
    pub fn next(self) -> Role {
        let i = Role::ALL.iter().position(|r| *r == self).unwrap_or(0);
        Role::ALL[(i + 1) % Role::ALL.len()]
    }
}

/// A scene's place in one plot line: its role and one line about what
/// happens to that plot line here.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Thread {
    pub plot: String,
    pub role: Role,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SceneMeta {
    pub pov: String,
    pub status: Status,
    pub summary: String,
    /// When it happens in the story, in the writer's own words ("Day 3",
    /// "Year 412 of the Second Age"); never read as a date.
    pub when: String,
    /// Its place on the timeline, left to right (only the order counts;
    /// None: not placed yet, the timeline guesses from the book order).
    pub at: Option<f64>,
    /// The plot lines this scene belongs to, in the order they were added.
    pub threads: Vec<Thread>,
}

impl SceneMeta {
    pub fn is_empty(&self) -> bool {
        *self == SceneMeta::default()
    }

    /// Its place in plot line `plot` (names compare without case).
    pub fn thread(&self, plot: &str) -> Option<&Thread> {
        let lower = plot.to_lowercase();
        self.threads.iter().find(|t| t.plot.to_lowercase() == lower)
    }

    pub fn thread_mut(&mut self, plot: &str) -> Option<&mut Thread> {
        let lower = plot.to_lowercase();
        self.threads.iter_mut().find(|t| t.plot.to_lowercase() == lower)
    }

    /// Takes the scene out of plot line `plot`; true when it was in it.
    pub fn leave(&mut self, plot: &str) -> bool {
        let lower = plot.to_lowercase();
        let before = self.threads.len();
        self.threads.retain(|t| t.plot.to_lowercase() != lower);
        self.threads.len() != before
    }
}

/// One line of text: no line breaks, no '|' (it separates the parts).
fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ").replace('|', "¦").trim().to_string()
}

/// The hidden file next to a scene that holds its notes:
/// `.Jutro.plot.txt` beside `Jutro.txt`. The scene's text stays clean, and
/// the tree carries the file along when the scene is renamed or moved.
pub fn sidecar(scene: &Path) -> PathBuf {
    let stem = scene.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    scene.with_file_name(format!(".{stem}.plot.txt"))
}

/// Reads the notes of the hidden file (see `to_text`).
pub fn parse_sidecar(text: &str) -> SceneMeta {
    let mut m = SceneMeta::default();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let v = v.trim();
        match k.trim().to_lowercase().as_str() {
            "pov" => m.pov = v.to_string(),
            "status" => m.status = Status::parse(v),
            "summary" => m.summary = v.to_string(),
            "when" => m.when = v.to_string(),
            "at" => m.at = v.parse::<f64>().ok().filter(|x| x.is_finite()),
            "plot" => {
                let mut parts = v.splitn(3, '|').map(str::trim);
                let plot = parts.next().unwrap_or("").to_string();
                if plot.is_empty() || m.thread(&plot).is_some() {
                    continue;
                }
                let (role, note) = match (parts.next(), parts.next()) {
                    (Some(a), Some(b)) => match Role::parse(a) {
                        Some(r) => (r, b.to_string()),
                        None => (Role::None, format!("{a} | {b}")),
                    },
                    (Some(a), None) => (Role::None, a.to_string()),
                    _ => (Role::None, String::new()),
                };
                m.threads.push(Thread { plot, role, note });
            }
            _ => {}
        }
    }
    m
}

/// The hidden file's text: `key: value` lines, one `plot:` line a plot line
/// (`plot: Name | note` or `plot: Name | role | note`).
pub fn to_text(m: &SceneMeta) -> String {
    let mut out = String::new();
    let mut put = |k: &str, v: &str| {
        if !v.is_empty() {
            out.push_str(&format!("{k}: {v}\n"));
        }
    };
    put("pov", &one_line(&m.pov));
    put("status", m.status.name());
    put("summary", &one_line(&m.summary));
    put("when", &one_line(&m.when));
    if let Some(at) = m.at {
        put("at", &number(at));
    }
    for t in &m.threads {
        let plot = one_line(&t.plot);
        if plot.is_empty() {
            continue;
        }
        let note = one_line(&t.note);
        let line = match (t.role, note.is_empty()) {
            (Role::None, true) => plot,
            (Role::None, false) => format!("{plot} | {note}"),
            (r, _) => format!("{plot} | {} | {note}", r.name()).trim_end().to_string(),
        };
        out.push_str(&format!("plot: {line}\n"));
    }
    out
}

/// A place on the timeline as short text ("3", "3.5", "-12.25").
pub fn number(x: f64) -> String {
    let s = format!("{x:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".to_string() } else { s.to_string() }
}

/// The notes of a scene (empty when it has none).
pub fn load(scene: &Path) -> SceneMeta {
    fs::read_to_string(sidecar(scene)).map(|t| parse_sidecar(&t)).unwrap_or_default()
}

/// Writes the notes of a scene (atomically); no notes, no file.
pub fn save(scene: &Path, m: &SceneMeta) -> io::Result<()> {
    let path = sidecar(scene);
    if m.is_empty() {
        return match fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    crate::stats::write_atomic(&path, to_text(m).as_bytes())
}

/// Older books kept the notes as `%% key: value` lines at the top of the
/// scene. Moves them into the hidden file (once) and takes them out of the
/// text. Returns whether the scene changed.
pub fn migrate(scene: &Path) -> io::Result<bool> {
    let text = fs::read_to_string(scene)?;
    let known = |l: &str| {
        is_meta_line(l)
            && l[PREFIX.len()..].split_once(':').is_some_and(|(k, _)| ["pov", "status", "summary"].contains(&k.trim().to_lowercase().as_str()))
    };
    let head = text.lines().take_while(|l| known(l)).count();
    if head == 0 {
        return Ok(false);
    }
    let old = parse(&text);
    let mut m = load(scene);
    if m.pov.is_empty() {
        m.pov = old.pov;
    }
    if m.status == Status::None {
        m.status = old.status;
    }
    if m.summary.is_empty() {
        m.summary = old.summary;
    }
    // the notes first: if writing the scene fails, nothing is lost
    save(scene, &m)?;
    let rest: String = text.split_inclusive('\n').skip(head).collect();
    crate::stats::write_atomic(scene, rest.as_bytes())?;
    Ok(true)
}

/// Moves the old `%%` notes of every scene of the book (see `migrate`).
/// Quick: only files that start with `%%` are read.
pub fn migrate_book(scenes: &[PathBuf]) -> usize {
    use std::io::Read;
    let mut moved = 0;
    for scene in scenes {
        let mut start = [0u8; 2];
        let starts = fs::File::open(scene).and_then(|mut f| f.read_exact(&mut start)).is_ok() && &start == b"%%";
        if starts && migrate(scene).unwrap_or(false) {
            moved += 1;
        }
    }
    moved
}

/// The old `%% key: value` lines at the top of a text.
fn leading(text: &str) -> Vec<(String, String)> {
    text.lines()
        .take_while(|l| is_meta_line(l))
        .filter_map(|l| {
            let (k, v) = l[PREFIX.len()..].split_once(':')?;
            Some((k.trim().to_lowercase(), v.trim().to_string()))
        })
        .collect()
}

/// Reads the old `%%` notes at the top of a scene text.
pub fn parse(text: &str) -> SceneMeta {
    let mut m = SceneMeta::default();
    for (k, v) in leading(text) {
        match k.as_str() {
            "pov" => m.pov = v,
            "status" => m.status = Status::parse(&v),
            "summary" => m.summary = v,
            _ => {}
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_notes_live_in_a_hidden_file_next_to_the_scene() {
        let dir = crate::project::tests_support::temp_dir("meta");
        let scene = dir.join("Jutro.txt");
        fs::write(&scene, "Kao krivac pred sudom.\n").unwrap();
        assert_eq!(sidecar(&scene), dir.join(".Jutro.plot.txt"));
        assert!(load(&scene).is_empty(), "no file: no notes");

        let mut m = SceneMeta { pov: "Vladis".into(), status: Status::Draft, summary: "He\nleaves.".into(), when: "Day 3, dawn".into(), at: Some(3.5), threads: Vec::new() };
        m.threads.push(Thread { plot: "Mira".into(), role: Role::None, note: "They meet".into() });
        m.threads.push(Thread { plot: "The letters".into(), role: Role::Clue, note: "A letter | no name".into() });
        m.threads.push(Thread { plot: "Snow".into(), role: Role::Payoff, note: String::new() });
        m.threads.push(Thread { plot: "Bare".into(), role: Role::None, note: String::new() });
        save(&scene, &m).unwrap();
        let text = fs::read_to_string(sidecar(&scene)).unwrap();
        assert_eq!(
            text,
            "pov: Vladis\nstatus: draft\nsummary: He leaves.\nwhen: Day 3, dawn\nat: 3.5\nplot: Mira | They meet\nplot: The letters | clue | A letter ¦ no name\nplot: Snow | payoff |\nplot: Bare\n"
        );
        let back = load(&scene);
        assert_eq!(back.threads.len(), 4);
        assert_eq!(back.thread("the LETTERS").unwrap().role, Role::Clue);
        assert_eq!(back.thread("Snow").unwrap().role, Role::Payoff);
        assert_eq!(back.thread("Mira").unwrap().note, "They meet");
        assert_eq!(back.summary, "He leaves.");
        assert_eq!((back.when.as_str(), back.at), ("Day 3, dawn", Some(3.5)));
        assert_eq!(parse_sidecar("at: soon\n").at, None, "a place that is no number is no place");
        assert_eq!([number(-12.0), number(0.125), number(-0.0), number(1.0 / 3.0)], ["-12", "0.125", "0", "0.333333"]);
        assert_eq!(fs::read_to_string(&scene).unwrap(), "Kao krivac pred sudom.\n", "the text is never touched");

        // a note that only looks like it has a role keeps all its words
        let odd = parse_sidecar("plot: A | not a role | rest\nplot: A | twice\n");
        assert_eq!(odd.threads.len(), 1, "a plot line once per scene");
        assert_eq!(odd.threads[0].note, "not a role | rest");

        // no notes left: the hidden file goes
        let mut m = back;
        m.pov.clear();
        m.status = Status::None;
        m.summary.clear();
        m.when.clear();
        m.at = None;
        for p in ["Mira", "The letters", "Snow", "Bare"] {
            assert!(m.leave(p));
        }
        save(&scene, &m).unwrap();
        assert!(!sidecar(&scene).exists());
        save(&scene, &m).unwrap(); // and again: no error
    }

    #[test]
    fn old_notes_at_the_top_of_a_scene_move_once() {
        let dir = crate::project::tests_support::temp_dir("meta-old");
        let a = dir.join("A.txt");
        let b = dir.join("B.txt");
        let c = dir.join("C.txt");
        fs::write(&a, "%% pov: Vladis\n%% status: draft\n%% summary: Leaves.\nKao krivac.\n%% later: text\n").unwrap();
        fs::write(&b, "%% my own comment\nTekst.\n").unwrap();
        fs::write(&c, "Tekst bez bilješki.\n").unwrap();
        assert_eq!(migrate_book(&[a.clone(), b.clone(), c.clone(), dir.join("missing.txt")]), 1);
        assert_eq!(fs::read_to_string(&a).unwrap(), "Kao krivac.\n%% later: text\n");
        let m = load(&a);
        assert_eq!((m.pov.as_str(), m.status, m.summary.as_str()), ("Vladis", Status::Draft, "Leaves."));
        assert_eq!(fs::read_to_string(&b).unwrap(), "%% my own comment\nTekst.\n", "other %% lines stay");
        assert!(!sidecar(&b).exists() && !sidecar(&c).exists());
        // done once: nothing more to move
        assert_eq!(migrate_book(std::slice::from_ref(&a)), 0);
        // notes only, no text
        fs::write(&c, "%% status: idea\n").unwrap();
        assert!(migrate(&c).unwrap());
        assert_eq!(fs::read_to_string(&c).unwrap(), "");
        assert_eq!(load(&c).status, Status::Idea);
    }

    #[test]
    fn roles_cycle() {
        assert_eq!(Role::None.next(), Role::Setup);
        assert_eq!(Role::Payoff.next(), Role::None);
        assert_eq!(Role::parse("Red Herring"), Some(Role::RedHerring));
        assert_eq!(Role::parse(""), None);
    }

    #[test]
    fn status_cycles() {
        assert_eq!(Status::None.next(true), Status::Idea);
        assert_eq!(Status::Done.next(true), Status::None);
        assert_eq!(Status::None.next(false), Status::Done);
        assert_eq!(Status::parse("Revised"), Status::Revised);
        assert_eq!(Status::parse("whatever"), Status::None);
    }
}
