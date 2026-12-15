//! Test helper, only in debug builds: types keys into the running app and
//! saves a screenshot, so the real window can be checked automatically.
//!
//! VWRITER_TEST_KEYS="<Space>e jj<CR>"   keys in Vim notation; <Wait> pauses 0.8 s;
//!                                       <Click 120 40> clicks at that point
//! VWRITER_TEST_SHOT=/path/shot.png      save a screenshot afterwards and quit

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::vim::{Key, KeyPress};

pub enum Step {
    Key(KeyPress),
    Click(f32, f32),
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
                "Up" => Some(KeyPress::plain(Key::Up)),
                "Down" => Some(KeyPress::plain(Key::Down)),
                n if n.starts_with("Click ") => {
                    let xy: Vec<f32> = n[6..].split_whitespace().filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = xy[..] {
                        out.push_back(Step::Click(x, y));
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
