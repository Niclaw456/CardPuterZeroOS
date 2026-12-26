//! A toast's life: its lines, how long it stays, and which show now. The
//! shell and the SDK both keep one of these.

use crate::Canvas;
use crate::geom::Rect;
use crate::theme::{Theme, Tone};
use crate::widgets::{self, TOAST_LINES};

/// What reading one more line takes.
const LINE_MS: u64 = 1200;

/// A message that passes. It stays longer for each line it wraps to, and
/// one too long for its card rolls up a line at a time.
pub struct Toast {
    lines: Vec<String>,
    /// The first line on screen.
    top: usize,
    since: u64,
    /// How long one line stays.
    stay: u64,
}

impl Toast {
    pub fn new(t: &Theme, text: &str, now: u64, stay: u64) -> Toast {
        Toast {
            lines: widgets::toast_lines(t, text),
            top: 0,
            since: now,
            stay,
        }
    }

    /// When it goes.
    pub fn until(&self) -> u64 {
        let more = self.lines.len().saturating_sub(1) as u64;
        self.since + self.stay + more * LINE_MS
    }

    /// When it rolls next, or goes.
    pub fn next_at(&self) -> u64 {
        if self.top < self.last_top() {
            self.since + self.stay + (self.top as u64 + 1) * LINE_MS
        } else {
            self.until()
        }
    }

    /// Rolls to what shows at `now`. True when that changed.
    pub fn roll(&mut self, now: u64) -> bool {
        let past = now.saturating_sub(self.since + self.stay) / LINE_MS;
        let top = (past as usize).min(self.last_top());
        std::mem::replace(&mut self.top, top) != top
    }

    /// Draws it above `bottom`. Returns where it went.
    pub fn draw(&self, c: &mut Canvas, t: &Theme, bottom: i32, tone: Tone) -> Rect {
        widgets::toast_card(c, t, bottom, tone, &self.lines, self.top, None)
    }

    fn last_top(&self) -> usize {
        self.lines.len().saturating_sub(TOAST_LINES)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_toast_stays_as_long_as_asked() {
        let t = Theme::default();
        let mut s = Toast::new(&t, "Saved", 100, 1500);
        assert_eq!((s.next_at(), s.until()), (1600, 1600));
        assert!(!s.roll(1599));
    }

    #[test]
    fn a_long_toast_rolls_to_its_last_line_before_it_goes() {
        let t = Theme::default();
        let mut s = Toast::new(&t, &"word ".repeat(28), 0, 1500);
        let n = s.lines.len();
        assert!(n > TOAST_LINES, "{n} lines");
        let mut rolls = 0;
        while s.next_at() < s.until() {
            let at = s.next_at();
            assert!(!s.roll(at - 1));
            assert!(s.roll(at));
            rolls += 1;
        }
        assert_eq!(rolls, n - TOAST_LINES);
        assert_eq!(s.top + TOAST_LINES, n);
        assert!(s.until() - s.next_at() == 0 && s.until() < 10_000);
    }

    #[test]
    fn a_toast_with_no_end_is_cut() {
        let t = Theme::default();
        let s = Toast::new(&t, &"word ".repeat(2000), 0, 1500);
        assert!(s.until() < 10_000);
    }
}
