//! Holding Esc closes the app in front, as in stock
//! (`cp0_esc_exit_policy.hpp`): SIGTERM to its group at 3 s (Settings can
//! make it shorter), SIGKILL 3 s later. It is the one way to close an app, ours or stock. Pure timing,
//! so the event loop arms one timer for `next_at`, and nothing wakes while
//! Esc is up.

/// Held past a tap: the strip shows, its line already part filled.
pub const SHOW_MS: u64 = 500;
pub const TERMINATE_MS: u64 = 3000;
/// The hold times Settings offers.
pub const HOLD_CHOICES: [u64; 5] = [500, 1000, 1500, 2000, 3000];
/// The shortest hold: a tap stays shorter than this.
pub const HOLD_MIN_MS: u64 = 500;
pub const KILL_GRACE_MS: u64 = 3000;
/// How long the strip stays after an app says Esc reached its first page.
pub const HINT_MS: u64 = 2000;
/// The strip's line steps at most this often, and only while Esc is held.
pub const FRAME_MS: u64 = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Decision {
    pub terminate: bool,
    pub kill: bool,
}

/// What the strip shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Hidden,
    /// Held or hinted: how far toward SIGTERM, 0 to 1000.
    Holding(u16),
    /// SIGTERM sent.
    Closing,
    /// SIGKILL sent.
    Killing,
}

#[derive(Clone, Copy, Debug)]
pub struct EscHold {
    hold_ms: u64,
    pressed_at: Option<u64>,
    hint_until: Option<u64>,
    terminated_at: Option<u64>,
    killed: bool,
    /// Esc came up after the kill: the next press starts a new hold.
    up_since_kill: bool,
    /// The last update, for the next frame of the line.
    at: u64,
}

impl Default for EscHold {
    fn default() -> EscHold {
        EscHold::new(TERMINATE_MS)
    }
}

impl EscHold {
    /// Held this long, the app gets SIGTERM. Kept above the strip's start.
    pub fn new(hold_ms: u64) -> EscHold {
        EscHold {
            hold_ms: hold_ms.clamp(HOLD_MIN_MS, TERMINATE_MS),
            pressed_at: None,
            hint_until: None,
            terminated_at: None,
            killed: false,
            up_since_kill: false,
            at: 0,
        }
    }

    /// The strip shows from here, halfway at the latest, so a short hold
    /// still shows it before the close.
    fn show_ms(&self) -> u64 {
        SHOW_MS.min(self.hold_ms / 2)
    }

    pub fn update(&mut self, now: u64, esc_down: bool) -> Decision {
        let mut d = Decision::default();
        if self.killed && esc_down && self.up_since_kill {
            // An app that outlived both signals can be held for again.
            *self = EscHold::new(self.hold_ms);
        }
        self.at = now;
        if self.hint_until.is_some_and(|t| now >= t) {
            self.hint_until = None;
        }
        if let Some(t) = self.terminated_at {
            if !self.killed && now.saturating_sub(t) >= KILL_GRACE_MS {
                self.killed = true;
                d.kill = true;
            }
            self.up_since_kill |= self.killed && !esc_down;
            return d;
        }
        if !esc_down {
            // Let go once the strip showed for the hold: it goes at once.
            if self.pressed_at.is_some_and(|p| now >= p + self.show_ms()) {
                self.hint_until = None;
            }
            self.pressed_at = None;
            return d;
        }
        let since = *self.pressed_at.get_or_insert(now);
        if now.saturating_sub(since) >= self.hold_ms {
            self.terminated_at = Some(now);
            self.hint_until = None;
            d.terminate = true;
        }
        d
    }

    /// The app in front says Esc reached its first page: the strip says
    /// how to close it, for `HINT_MS` or while Esc is held.
    pub fn hint(&mut self, now: u64) {
        if self.terminated_at.is_none() {
            self.hint_until = Some(now + HINT_MS);
        }
    }

    /// What the strip shows at `now`, after `update` at the same time.
    pub fn phase(&self, now: u64) -> Phase {
        if self.terminated_at.is_some() {
            return if self.killed {
                Phase::Killing
            } else {
                Phase::Closing
            };
        }
        let hinted = self.hint_until.is_some_and(|t| now < t);
        match self.pressed_at {
            Some(p) if hinted || now >= p + self.show_ms() => {
                let held = now.saturating_sub(p).min(self.hold_ms);
                Phase::Holding((held * 1000 / self.hold_ms) as u16)
            }
            None if hinted => Phase::Holding(0),
            _ => Phase::Hidden,
        }
    }

    /// When `update` next has something to do, if anything: the line's
    /// next frame while held, the hint's end, or the kill.
    pub fn next_at(&self) -> Option<u64> {
        if let Some(t) = self.terminated_at {
            return (!self.killed).then_some(t + KILL_GRACE_MS);
        }
        let Some(p) = self.pressed_at else {
            return self.hint_until;
        };
        let end = p + self.hold_ms;
        if self.hint_until.is_some() || self.at >= p + self.show_ms() {
            Some((self.at + FRAME_MS).min(end))
        } else {
            Some(p + self.show_ms())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hold_shows_the_strip_fills_its_line_then_terminates_then_kills() {
        let mut e = EscHold::default();
        assert_eq!(e.update(1000, true), Decision::default());
        assert_eq!(e.phase(1000), Phase::Hidden, "a tap shows nothing");
        assert_eq!(e.next_at(), Some(1000 + SHOW_MS));
        e.update(1500, true);
        assert_eq!(e.phase(1500), Phase::Holding(166));
        assert_eq!(e.next_at(), Some(1500 + FRAME_MS));
        e.update(3980, true);
        assert_eq!(e.next_at(), Some(4000), "the last frame is the signal");
        assert!(e.update(4000, true).terminate);
        assert_eq!(e.phase(4000), Phase::Closing);
        assert!(!e.update(6999, false).kill);
        assert_eq!(e.phase(6999), Phase::Closing, "it says so till the kill");
        assert!(
            e.update(7000, false).kill,
            "the grace runs even after release"
        );
        assert_eq!(e.phase(7000), Phase::Killing);
        assert_eq!(e.next_at(), None);
    }

    #[test]
    fn letting_go_early_hides_the_strip_and_starts_over() {
        let mut e = EscHold::default();
        e.update(0, true);
        e.update(1600, true);
        e.update(1700, false);
        assert_eq!(e.phase(1700), Phase::Hidden);
        assert_eq!(e.next_at(), None, "no deadline after a release");
        e.update(1800, true);
        assert!(
            !e.update(4500, true).terminate,
            "the clock restarted at 1800"
        );
    }

    #[test]
    fn frames_come_only_while_held() {
        let mut e = EscHold::default();
        let mut now = 0;
        let mut frames = 0;
        e.update(now, true);
        // Let go at 2 s, between two frames.
        while let Some(t) = e.next_at() {
            now = t.min(2010).max(now);
            e.update(now, now < 2010);
            frames += 1;
            assert!(frames < 100, "runs away");
        }
        assert_eq!(now, 2010, "the release is the last wake");
        assert!(frames <= 1 + (2010 - SHOW_MS) / FRAME_MS + 1, "{frames}");
    }

    #[test]
    fn an_apps_hint_shows_an_empty_line_for_a_while_then_goes() {
        let mut e = EscHold::default();
        e.update(0, true);
        e.hint(10);
        e.update(10, true);
        assert_eq!(e.phase(10), Phase::Holding(3), "shown at once");
        assert_eq!(e.next_at(), Some(10 + FRAME_MS));
        e.update(80, false);
        assert_eq!(e.phase(80), Phase::Holding(0), "a tap: it stays");
        assert_eq!(e.next_at(), Some(10 + HINT_MS));
        e.update(10 + HINT_MS, false);
        assert_eq!(e.phase(10 + HINT_MS), Phase::Hidden);
        assert_eq!(e.next_at(), None);
    }

    #[test]
    fn a_hint_hidden_by_a_hold_let_go_goes_with_it() {
        let mut e = EscHold::default();
        e.update(0, true);
        e.hint(0);
        e.update(1200, true);
        e.update(1300, false);
        assert_eq!(e.phase(1300), Phase::Hidden);
        assert_eq!(e.next_at(), None);
    }

    #[test]
    fn after_the_kill_a_new_press_starts_a_new_hold() {
        let mut e = EscHold::default();
        e.update(0, true);
        e.update(3000, true);
        assert!(e.update(6000, true).kill);
        assert_eq!(e.phase(6000), Phase::Killing, "still held");
        e.update(6100, false);
        assert_eq!(e.phase(6100), Phase::Killing, "until the app goes");
        e.update(7000, true);
        assert_eq!(e.phase(7000), Phase::Hidden);
        assert!(e.update(10_000, true).terminate, "a new hold works");
    }

    #[test]
    fn a_shorter_hold_closes_sooner() {
        let mut e = EscHold::new(1500);
        assert!(!e.update(0, true).terminate);
        e.update(750, true);
        assert_eq!(e.phase(750), Phase::Holding(500));
        assert!(!e.update(1499, true).terminate);
        assert!(e.update(1500, true).terminate);
        assert!(e.update(4500, true).kill);
    }

    #[test]
    fn a_hold_is_kept_in_range() {
        assert_eq!(EscHold::new(0).hold_ms, HOLD_MIN_MS);
        assert_eq!(EscHold::new(99_999).hold_ms, TERMINATE_MS);
    }

    #[test]
    fn a_half_second_hold_shows_its_strip_first() {
        let mut e = EscHold::new(500);
        e.update(0, true);
        assert_eq!(e.next_at(), Some(250));
        e.update(250, true);
        assert_eq!(e.phase(250), Phase::Holding(500));
        assert!(e.update(500, true).terminate);
    }
}
