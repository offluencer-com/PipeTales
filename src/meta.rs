//! Plot notes of a scene, kept in the scene file itself, at the very top:
//!
//! ```text
//! %% pov: Vladis
//! %% status: draft
//! %% summary: Vladis saddles the horses before dawn.
//! ```
//!
//! Lines starting with `%%` are never printed in the PDF and never counted
//! as words. Keeping them in the scene means they move, sync and back up
//! together with it.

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

    /// The next status (s in the plot board), back to none after done.
    pub fn next(self, forward: bool) -> Status {
        let i = Status::ALL.iter().position(|s| *s == self).unwrap_or(0) as i32;
        let n = Status::ALL.len() as i32;
        Status::ALL[(i + if forward { 1 } else { -1 }).rem_euclid(n) as usize]
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct SceneMeta {
    pub pov: String,
    pub status: Status,
    pub summary: String,
}

/// The leading `%% key: value` lines of a text, in order.
fn leading(text: &str) -> Vec<(String, String)> {
    text.lines()
        .take_while(|l| is_meta_line(l))
        .filter_map(|l| {
            let (k, v) = l[PREFIX.len()..].split_once(':')?;
            Some((k.trim().to_lowercase(), v.trim().to_string()))
        })
        .collect()
}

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

/// The text with `key` set to `value` in its top lines (an empty value
/// removes the line). Other `%%` lines and the scene text stay as they are.
pub fn set(text: &str, key: &str, value: &str) -> String {
    let value = value.replace(['\n', '\r'], " ");
    let value = value.trim();
    let head: Vec<&str> = text.lines().take_while(|l| is_meta_line(l)).collect();
    let body: Vec<&str> = text.lines().skip(head.len()).collect();
    let mut out: Vec<String> = Vec::new();
    let mut done = false;
    for line in &head {
        let k = line[PREFIX.len()..].split_once(':').map(|(k, _)| k.trim().to_lowercase());
        if k.as_deref() == Some(key) {
            if !value.is_empty() {
                out.push(format!("{PREFIX} {key}: {value}"));
            }
            done = true;
        } else {
            out.push(line.to_string());
        }
    }
    if !done && !value.is_empty() {
        // keep the usual order: pov, status, summary
        let rank = |k: &str| ["pov", "status", "summary"].iter().position(|x| *x == k).unwrap_or(9);
        let at = out
            .iter()
            .position(|l| {
                let k = l[PREFIX.len()..].split_once(':').map(|(k, _)| k.trim().to_lowercase()).unwrap_or_default();
                rank(&k) > rank(key)
            })
            .unwrap_or(out.len());
        out.insert(at, format!("{PREFIX} {key}: {value}"));
    }
    let mut result = out.join("\n");
    if !out.is_empty() && !body.is_empty() {
        result.push('\n');
    }
    result.push_str(&body.join("\n"));
    if text.ends_with('\n') || !result.is_empty() {
        result.push('\n');
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_scene_notes() {
        let text = "%% pov: Vladis\n%% status: draft\nKao krivac pred sudom.\n%% not at the top: just text\n";
        let m = parse(text);
        assert_eq!((m.pov.as_str(), m.status, m.summary.as_str()), ("Vladis", Status::Draft, ""));

        let t = set(text, "summary", "Vladis saddles the horses.");
        assert_eq!(t, "%% pov: Vladis\n%% status: draft\n%% summary: Vladis saddles the horses.\nKao krivac pred sudom.\n%% not at the top: just text\n");
        let t = set(&t, "status", "done");
        assert_eq!(parse(&t).status, Status::Done);
        let t = set(&t, "pov", "");
        assert!(!t.contains("pov"));
        assert!(t.ends_with("Kao krivac pred sudom.\n%% not at the top: just text\n"));

        // a scene without notes gets them on top, in the usual order
        let t = set("Tekst.\n", "summary", "S");
        let t = set(&t, "pov", "Nikita");
        assert_eq!(t, "%% pov: Nikita\n%% summary: S\nTekst.\n");
        assert_eq!(set("", "status", "idea"), "%% status: idea\n");
        // new lines in a summary stay on one line
        assert_eq!(parse(&set("", "summary", "a\nb")).summary, "a b");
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
