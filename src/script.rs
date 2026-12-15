//! Test helper, only in debug builds: types keys into the running app and
//! saves a screenshot, so the real window can be checked automatically.
//!
//! VWRITER_TEST_KEYS="<Space>e jj<CR>"   keys in Vim notation; <Wait> pauses 0.8 s;
//!                                       <Click 120 40> clicks at that point,
//!                                       <RClick 120 40> right-clicks,
//!                                       <Drag 20 100 20 300> drags and lets go,
//!                                       <DragHold …> drags and keeps holding
//! VWRITER_TEST_SHOT=/path/shot.png      save a screenshot afterwards and quit

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::vim::{Key, KeyPress};

pub enum Step {
    Key(KeyPress),
    Click(f32, f32),
    RightClick(f32, f32),
    /// from, to, and whether the button is let go at the end
    Drag([f32; 4], bool),
    Wait,
}

pub struct Script {
    pub steps: VecDeque<Step>,
    pub resume: Option<Instant>,
    pub shot: Option<String>,
    pub shot_requested: bool,
    pub frames: u32,
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let keys = std::env::var("VWRITER_TEST_KEYS").ok();
        let shot = std::env::var("VWRITER_TEST_SHOT").ok();
        if keys.is_none() && shot.is_none() {
            return None;
        }
        Some(Script { steps: parse(&keys.unwrap_or_default()), resume: None, shot, shot_requested: false, frames: 0 })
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
                n if n.starts_with("Click ") || n.starts_with("RClick ") || n.starts_with("Drag") => {
                    let (word, rest) = n.split_once(' ').unwrap_or((n, ""));
                    let v: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    match (word, &v[..]) {
                        ("Click", &[x, y]) => out.push_back(Step::Click(x, y)),
                        ("RClick", &[x, y]) => out.push_back(Step::RightClick(x, y)),
                        ("Drag", &[a, b, c, d]) => out.push_back(Step::Drag([a, b, c, d], true)),
                        ("DragHold", &[a, b, c, d]) => out.push_back(Step::Drag([a, b, c, d], false)),
                        _ => {}
                    }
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
