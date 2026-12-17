//! Focus while writing. The panels over the page (the tree, unpinned
//! notes) step back as soon as you type in the text; after a while of
//! steady typing the rest around it (the word counter, the backup sign)
//! fades too, so only the page is left. The text itself never moves.
//! Moving the mouse, or Esc, brings it all back.
//!
//! This is only the clock; the app tells it when you type and when to wake,
//! and asks how far faded the surroundings are.

use std::time::{Duration, Instant};

/// Steady typing for this long hides the surroundings.
pub const AFTER: Duration = Duration::from_secs(15);
/// `AFTER`, or in a debug build `VWRITER_TEST_FOCUS_MS` (window tests).
fn after() -> Duration {
    #[cfg(debug_assertions)]
    if let Some(ms) = std::env::var("VWRITER_TEST_FOCUS_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    AFTER
}

/// A pause this long means the typing starts again from zero.
pub const PAUSE: Duration = Duration::from_secs(10);
/// How long the fading takes.
pub const FADE: Duration = Duration::from_millis(800);
/// How quickly the panels step back once you type.
pub const PANELS_FADE: Duration = Duration::from_millis(350);

#[derive(Default)]
pub struct Focus {
    /// When this run of typing began, and the last key of it.
    typing_since: Option<Instant>,
    last_typed: Option<Instant>,
    /// When the surroundings started to fade.
    hidden_at: Option<Instant>,
    /// When the panels started to step back (the first key typed).
    panels_at: Option<Instant>,
}

impl Focus {
    /// A change to the text was typed.
    pub fn typed(&mut self, now: Instant) {
        let fresh = self.last_typed.is_none_or(|t| now.saturating_duration_since(t) > PAUSE);
        if fresh {
            self.typing_since = Some(now);
        }
        self.last_typed = Some(now);
        if self.panels_at.is_none() {
            self.panels_at = Some(now);
        }
        if self.hidden_at.is_none()
            && let Some(since) = self.typing_since
            && now.saturating_duration_since(since) >= after()
        {
            self.hidden_at = Some(now);
        }
    }

    /// The mouse moved, Esc, a page or a menu opened: show everything.
    pub fn wake(&mut self) {
        *self = Focus::default();
    }

    /// 0 = everything shown, 1 = the surroundings are gone.
    pub fn amount(&self, now: Instant) -> f32 {
        match self.hidden_at {
            None => 0.0,
            Some(t) => (now.saturating_duration_since(t).as_secs_f32() / FADE.as_secs_f32()).min(1.0),
        }
    }

    /// 0 = the panels are shown, 1 = they have stepped back.
    pub fn panels(&self, now: Instant) -> f32 {
        match self.panels_at {
            None => 0.0,
            Some(t) => (now.saturating_duration_since(t).as_secs_f32() / PANELS_FADE.as_secs_f32()).min(1.0),
        }
    }

    /// Still fading (the app keeps drawing until it is done).
    pub fn fading(&self, now: Instant) -> bool {
        let a = self.amount(now);
        let p = self.panels(now);
        (a > 0.0 && a < 1.0) || (p > 0.0 && p < 1.0)
    }

    #[cfg(test)]
    pub fn hidden(&self) -> bool {
        self.hidden_at.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: f32) -> Duration {
        Duration::from_secs_f32(s)
    }

    /// Typing one key every `every` seconds for `total` seconds.
    fn type_for(f: &mut Focus, start: Instant, total: f32, every: f32) -> Instant {
        let mut t = 0.0;
        while t <= total {
            f.typed(start + secs(t));
            t += every;
        }
        start + secs(total)
    }

    #[test]
    fn steady_typing_fades_the_surroundings() {
        let t0 = Instant::now();
        let mut f = Focus::default();
        let now = type_for(&mut f, t0, 14.0, 0.3);
        assert!(!f.hidden() && f.amount(now) == 0.0, "not yet at 14 s");
        let now = type_for(&mut f, now, 1.5, 0.3);
        assert!(f.hidden(), "after 15 s");
        // it fades over a moment, then stays gone
        assert!(f.fading(now) || f.amount(now) > 0.0);
        let later = now + FADE + secs(0.1);
        assert_eq!(f.amount(later), 1.0);
        assert!(!f.fading(later), "nothing left to draw: idle");
        // more typing changes nothing
        f.typed(later + secs(1.0));
        assert_eq!(f.amount(later + secs(1.0)), 1.0);
    }

    #[test]
    fn the_panels_step_back_at_the_first_key() {
        let t0 = Instant::now();
        let mut f = Focus::default();
        assert_eq!(f.panels(t0), 0.0);
        f.typed(t0);
        assert!(f.fading(t0 + secs(0.1)));
        assert_eq!(f.panels(t0 + PANELS_FADE + secs(0.05)), 1.0, "gone at once");
        assert_eq!(f.amount(t0 + secs(1.0)), 0.0, "the counter waits for steady typing");
        f.wake();
        assert_eq!(f.panels(t0 + secs(2.0)), 0.0, "the mouse brings them back");
    }

    #[test]
    fn a_pause_starts_the_count_again() {
        let t0 = Instant::now();
        let mut f = Focus::default();
        let now = type_for(&mut f, t0, 12.0, 0.5);
        // a long pause (thinking), then typing again
        let back = now + PAUSE + secs(1.0);
        let now = type_for(&mut f, back, 10.0, 0.5);
        assert!(!f.hidden(), "only 10 s since the pause: {now:?}");
        type_for(&mut f, now, 6.0, 0.5);
        assert!(f.hidden());
        // short pauses (under 10 s) do not reset it
        let mut g = Focus::default();
        let mut t = t0;
        for _ in 0..4 {
            t = type_for(&mut g, t, 3.0, 0.5) + secs(4.0);
        }
        g.typed(t);
        assert!(g.hidden(), "4 × (3 s typing + 4 s pause) = steady writing");
    }

    #[test]
    fn the_mouse_or_esc_brings_everything_back() {
        let t0 = Instant::now();
        let mut f = Focus::default();
        let now = type_for(&mut f, t0, 16.0, 0.5);
        assert!(f.hidden());
        f.wake();
        assert!(!f.hidden());
        assert_eq!(f.amount(now + secs(5.0)), 0.0);
        // and the count starts from zero again
        let now = type_for(&mut f, now + secs(1.0), 10.0, 0.5);
        assert!(!f.hidden(), "{now:?}");
    }
}
