//! The terminal's settings page, opened from the menu or `s` in scroll mode. Every
//! change saves at once; the terminal reads them back when the page closes.

use gh0st_app::gfx::theme::TERM_TERMINUS;
use gh0st_app::prelude::*;

pub mod key {
    pub const ZOOM: &str = "gh0st.term.zoom";
    pub const MODE: &str = "gh0st.term.mode";
    pub const WINDOW: &str = "gh0st.term.window";
    pub const BAR: &str = "gh0st.term.bar";
    pub const HISTORY: &str = "gh0st.term.history_kb";
    pub const ALT_ESC: &str = "gh0st.term.alt_esc";
    pub const CURSOR: &str = "gh0st.term.cursor";
    /// A tapped Esc goes to the program, as in stock's CLI; Fn+Esc opens the menu.
    pub const ESC_PROGRAM: &str = "gh0st.term.esc_program";
    /// The web UI's port, when the user picked one. 0 is none.
    pub const WEB_PORT: &str = "gh0st.term.web_port";
}

pub const WINDOWS: &[&str] = &["80x24", "100x30", "120x40", "132x43"];
pub const MODES: &[&str] = &["magnify", "fit"];
pub const HISTORY_KB: &[i64] = &[256, 1024, 4096];
pub const CURSORS: &[&str] = &["block", "underline", "bar"];

const LABELS: [&str; 8] = [
    "Cell size",
    "Grid",
    "Magnify grid",
    "Top bar",
    "History",
    "Cursor",
    "Alt sends Esc",
    "Esc goes to programs",
];

pub struct Prefs {
    list: List,
    s: Option<Settings>,
}

impl Prefs {
    pub fn new() -> Prefs {
        Prefs {
            list: List::new(),
            s: None,
        }
    }
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs::new()
    }
}

fn cell(zoom: usize) -> String {
    let face = &TERM_TERMINUS[zoom.min(TERM_TERMINUS.len() - 1)];
    format!("{}x{}", face.regular.measure("M"), face.regular.line)
}

fn grid(mode: &str) -> &'static str {
    if mode == "fit" { "Fit" } else { "Magnify" }
}

fn history(kb: i64) -> String {
    if kb >= 1024 {
        format!("{} MB", kb / 1024)
    } else {
        format!("{kb} KB")
    }
}

/// Every value of choice row `i` as the row shows it, and the place of the
/// one set. None for a switch.
fn choices(s: &Settings, i: usize) -> Option<(Vec<String>, Option<usize>)> {
    let named = |all: &[&str]| all.iter().map(|v| v.to_string()).collect();
    let at = |all: &[&str], v: &str| all.iter().position(|&x| x == v);
    Some(match i {
        0 => (
            (0..TERM_TERMINUS.len()).map(cell).collect(),
            Some(s.zoom.min(TERM_TERMINUS.len() - 1)),
        ),
        1 => (
            MODES.iter().map(|m| grid(m).to_string()).collect(),
            at(MODES, &s.mode),
        ),
        2 => (named(WINDOWS), at(WINDOWS, &s.window_size)),
        // A size set by hand may be none of these.
        4 => (
            HISTORY_KB.iter().map(|&kb| history(kb)).collect(),
            HISTORY_KB.iter().position(|&kb| kb == s.history_kb),
        ),
        5 => (named(CURSORS), at(CURSORS, &s.cursor)),
        _ => return None,
    })
}

/// Sets choice row `i` to its value `n`.
fn set(s: &mut gh0st_app::Settings, i: usize, n: usize) {
    match i {
        0 if n < TERM_TERMINUS.len() => s.set_int(key::ZOOM, n as i64),
        1 if n < MODES.len() => s.set_str(key::MODE, MODES[n]),
        2 if n < WINDOWS.len() => s.set_str(key::WINDOW, WINDOWS[n]),
        4 if n < HISTORY_KB.len() => s.set_int(key::HISTORY, HISTORY_KB[n]),
        5 if n < CURSORS.len() => s.set_str(key::CURSOR, CURSORS[n]),
        _ => {}
    }
}

impl Page for Prefs {
    fn title(&self) -> &str {
        "Terminal"
    }

    fn start(&mut self, cx: &mut Cx) {
        self.s = Some(Settings::from(cx.settings()));
    }

    fn draw(&self, ui: &mut Ui) {
        let Some(s) = &self.s else {
            return;
        };
        let cell = cell(s.zoom);
        let history = history(s.history_kb);
        let rows = [
            Row::choice(LABELS[0], &cell),
            Row::choice(LABELS[1], grid(&s.mode)),
            Row::choice(LABELS[2], &s.window_size),
            Row::toggle(LABELS[3], s.bar),
            Row::choice(LABELS[4], &history),
            Row::choice(LABELS[5], &s.cursor),
            Row::toggle(LABELS[6], s.alt_esc),
            Row::toggle(LABELS[7], s.esc_program),
        ];
        ui.list(&self.list, &rows);
    }

    fn key(&mut self, key: Key, cx: &mut Cx) {
        let Some(action) = self.list.key(key) else {
            return;
        };
        // Enter opens a choice's full list; Left and Right step it.
        let (i, step) = match action {
            Action::Change(i, d) => (i, Some(d)),
            Action::Open(i) => (i, None),
            _ => return,
        };
        let s = cx.settings();
        let cur = Settings::from(s);
        match (choices(&cur, i), step) {
            (Some((all, at)), None) => {
                let all: Vec<&str> = all.iter().map(String::as_str).collect();
                return cx.choose(i as u32, LABELS[i], &all, at);
            }
            (Some((all, at)), Some(d)) => {
                set(s, i, gh0st_app::cycle(at.unwrap_or(0), d, all.len()))
            }
            (None, _) if i == 3 => s.set_bool(key::BAR, !cur.bar),
            (None, _) if i == 6 => s.set_bool(key::ALT_ESC, !cur.alt_esc),
            (None, _) if i == 7 => s.set_bool(key::ESC_PROGRAM, !cur.esc_program),
            _ => {}
        }
        self.s = Some(Settings::from(s));
    }

    /// A pick from a row's full list.
    fn command(&mut self, id: u32, step: Step, cx: &mut Cx) {
        if let Step::Nth(n) = step {
            let s = cx.settings();
            set(s, id as usize, n);
            self.s = Some(Settings::from(s));
        }
    }
}

/// The terminal's settings, with their defaults.
pub struct Settings {
    pub zoom: usize,
    /// `magnify`, `fit` or `window`.
    pub mode: String,
    pub window_size: String,
    pub bar: bool,
    pub history_kb: i64,
    pub cursor: String,
    pub alt_esc: bool,
    pub esc_program: bool,
}

impl Settings {
    pub fn from(s: &gh0st_app::Settings) -> Settings {
        let window_size = s
            .get_str(key::WINDOW)
            .filter(|w| WINDOWS.contains(w))
            .unwrap_or(WINDOWS[0])
            .to_string();
        Settings {
            zoom: s.get_int(key::ZOOM).unwrap_or(0).max(0) as usize,
            mode: s
                .get_str(key::MODE)
                .filter(|m| MODES.contains(m))
                .unwrap_or(MODES[0])
                .to_string(),
            window_size,
            bar: s.get_bool(key::BAR).unwrap_or(true),
            history_kb: s.get_int(key::HISTORY).unwrap_or(1024).clamp(64, 16 * 1024),
            cursor: s
                .get_str(key::CURSOR)
                .filter(|c| CURSORS.contains(c))
                .unwrap_or("block")
                .to_string(),
            alt_esc: s.get_bool(key::ALT_ESC).unwrap_or(true),
            esc_program: s.get_bool(key::ESC_PROGRAM).unwrap_or(false),
        }
    }
}
