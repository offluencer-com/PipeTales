//! Test helper, only in debug builds: types keys into the running app and
//! saves a screenshot, so the real window can be checked automatically.
//!
//! VWRITER_TEST_KEYS="<Space>e jj<CR>"   keys in Vim notation; <Wait> pauses 0.8 s;
//!                                       <Click 120 40> clicks at that point,
//!                                       <RClick 120 40> right-clicks,
//!                                       <Drag 20 100 20 300> drags and lets go,
//!                                       <DragHold …> drags and keeps holding
//!                                       (in the text: every frame, till <Release>)
//!                                       <Wheel 120 40 -60> turns the wheel there
//!                                       (points; minus = down the page)
//!                                       <Mark name> starts a measured step
//! VWRITER_TEST_SHOT=/path/shot.png      save a screenshot afterwards and quit
//!
//! With marks, a table is printed at the end: for every step the frames, the
//! time spent making them (all and the slowest) and the memory (RssAnon)
//! when it started. Build with `--profile heavy` (fast like a release) to
//! measure for real: see tools/heavy_book.py.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::vim::{Key, KeyPress};

pub enum Step {
    Key(KeyPress),
    Click(f32, f32),
    RightClick(f32, f32),
    /// from, to, and whether the button is let go at the end
    Drag([f32; 4], bool),
    /// the mouse wheel at a point, by so many points
    Wheel(f32, f32, f32),
    Wait,
    /// lets go of a held mouse button
    Release,
    Mark(String),
}

/// One measured step.
pub struct Mark {
    pub name: String,
    pub rss_kb: u64,
    pub frames: u32,
    pub total: Duration,
    pub slowest: Duration,
    pub started: Instant,
    /// Until the next step started (or the end).
    pub wall: Option<Duration>,
}

/// When the program started (set first thing in main).
pub static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// The memory the program itself uses (not the shared graphics libraries).
pub fn rss_anon_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("RssAnon:")).and_then(|l| l.split_whitespace().nth(1)?.parse().ok()))
        .unwrap_or(0)
}

pub struct Script {
    pub steps: VecDeque<Step>,
    pub resume: Option<Instant>,
    pub shot: Option<String>,
    pub shot_requested: bool,
    pub frames: u32,
    pub marks: Vec<Mark>,
    /// From the start of the program to the end of the first frame.
    pub first_frame: Option<Duration>,
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let keys = std::env::var("VWRITER_TEST_KEYS").ok();
        let shot = std::env::var("VWRITER_TEST_SHOT").ok();
        if keys.is_none() && shot.is_none() {
            return None;
        }
        Some(Script {
            steps: parse(&keys.unwrap_or_default()),
            resume: None,
            shot,
            shot_requested: false,
            frames: 0,
            marks: Vec::new(),
            first_frame: None,
        })
    }

    pub fn mark(&mut self, name: String) {
        if let Some(m) = self.marks.last_mut() {
            m.wall = Some(m.started.elapsed());
        }
        self.marks.push(Mark {
            name,
            rss_kb: rss_anon_kb(),
            frames: 0,
            total: Duration::ZERO,
            slowest: Duration::ZERO,
            started: Instant::now(),
            wall: None,
        });
    }

    /// A frame was made in `took`.
    pub fn frame_done(&mut self, took: Duration) {
        if self.first_frame.is_none() {
            self.first_frame = START.get().map(|s| s.elapsed());
        }
        if let Some(m) = self.marks.last_mut() {
            m.frames += 1;
            m.total += took;
            m.slowest = m.slowest.max(took);
        }
    }

    /// The table of the measured steps.
    pub fn report(&self) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let mut out = String::new();
        if let Some(f) = self.first_frame {
            out += &format!("first frame after {:.0} ms\n", ms(f));
        }
        out += &format!("{:<28} {:>9} {:>7} {:>11} {:>11} {:>9}\n", "step", "time s", "frames", "frames ms", "slowest ms", "RAM MB");
        for m in &self.marks {
            let wall = m.wall.unwrap_or_else(|| m.started.elapsed()).as_secs_f64();
            out += &format!(
                "{:<28} {:>9.2} {:>7} {:>11.1} {:>11.1} {:>9.1}\n",
                m.name,
                wall,
                m.frames,
                ms(m.total),
                ms(m.slowest),
                m.rss_kb as f64 / 1024.0
            );
        }
        out += &format!("{:<28} {:>9} {:>7} {:>11} {:>11} {:>9.1}\n", "end", "", "", "", "", rss_anon_kb() as f64 / 1024.0);
        out
    }

    /// Next key to type now, if any (respects <Wait>).
    pub fn next(&mut self) -> Option<Step> {
        if let Some(t) = self.resume {
            if Instant::now() < t {
                return None;
            }
            self.resume = None;
        }
        match self.steps.pop_front()? {
            Step::Wait => {
                self.resume = Some(Instant::now() + Duration::from_millis(800));
                None
            }
            step => Some(step),
        }
    }
}

fn parse(s: &str) -> VecDeque<Step> {
    let mut out = VecDeque::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '<'
            && let Some(len) = chars[i..].iter().position(|&c| c == '>')
        {
            let name: String = chars[i + 1..i + len].iter().collect();
            let key = match name.as_str() {
                "Esc" => Some(KeyPress::plain(Key::Esc)),
                "CR" => Some(KeyPress::plain(Key::Enter)),
                "BS" => Some(KeyPress::plain(Key::Backspace)),
                "Space" => Some(KeyPress::ch(' ')),
                "Tab" => Some(KeyPress::plain(Key::Tab)),
                "Up" => Some(KeyPress::plain(Key::Up)),
                "Down" => Some(KeyPress::plain(Key::Down)),
                n if n.starts_with("Click ") || n.starts_with("RClick ") || n.starts_with("Drag") || n.starts_with("Wheel ") => {
                    let (word, rest) = n.split_once(' ').unwrap_or((n, ""));
                    let v: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    match (word, &v[..]) {
                        ("Click", &[x, y]) => out.push_back(Step::Click(x, y)),
                        ("RClick", &[x, y]) => out.push_back(Step::RightClick(x, y)),
                        ("Drag", &[a, b, c, d]) => out.push_back(Step::Drag([a, b, c, d], true)),
                        ("DragHold", &[a, b, c, d]) => out.push_back(Step::Drag([a, b, c, d], false)),
                        ("Wheel", &[x, y, dy]) => out.push_back(Step::Wheel(x, y, dy)),
                        _ => {}
                    }
                    i += len + 1;
                    continue;
                }
                n if n.starts_with("Mark ") => {
                    out.push_back(Step::Mark(n[5..].trim().to_string()));
                    i += len + 1;
                    continue;
                }
                "Release" => {
                    out.push_back(Step::Release);
                    i += len + 1;
                    continue;
                }
                "Wait" => {
                    out.push_back(Step::Wait);
                    i += len + 1;
                    continue;
                }
                n if n.starts_with("C-") && n.chars().count() == 3 => {
                    Some(KeyPress::new(Key::Char(n.chars().nth(2).unwrap_or(' ')), true, false))
                }
                _ => None,
            };
            if let Some(k) = key {
                out.push_back(Step::Key(k));
                i += len + 1;
                continue;
            }
        }
        out.push_back(Step::Key(KeyPress::ch(chars[i])));
        i += 1;
    }
    out
}
