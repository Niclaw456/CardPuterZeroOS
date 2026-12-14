//! A TV for tests and mockups: windows in memory, and a log of what the
//! page sent.

use crate::menu::Entry;
use crate::session::Mode;
use crate::tv::{Phase, Tv, Window, WindowId};
use std::cell::RefCell;
use std::os::fd::RawFd;
use std::rc::Rc;

/// What the page did, in order, for a test to read.
pub type Log = Rc<RefCell<Vec<String>>>;

pub struct Fake {
    pub phase: Phase,
    pub windows: Vec<Window>,
    pub error: Option<String>,
    pub log: Log,
    pub in_use: bool,
    /// The device's apps: (desktop file, name).
    pub device: Vec<(String, String)>,
    /// A device app's window has the keyboard.
    pub panel: bool,
    /// No virtual panels: device apps open mirrored.
    pub mirror: bool,
    /// A password, as if typed on the TV's lock screen: set it from a test.
    pub unlock_typed: Option<Vec<u8>>,
    /// Lock, as if picked on the TV: set it from a test.
    pub lock_asked: Rc<std::cell::Cell<bool>>,
    /// Where the page last said the keys go.
    pub keys_tv: Rc<std::cell::Cell<Option<bool>>>,
    /// Stop desktop, as if picked on the TV: set it from a test.
    pub stop_asked: Rc<std::cell::Cell<bool>>,
    shift: bool,
    pid: Option<i32>,
}

impl Fake {
    /// A display plugged in, no session yet.
    pub fn new() -> Fake {
        Fake {
            phase: Phase::Off,
            windows: Vec::new(),
            error: None,
            log: Rc::new(RefCell::new(Vec::new())),
            in_use: false,
            device: Vec::new(),
            panel: false,
            mirror: false,
            stop_asked: Rc::new(std::cell::Cell::new(false)),
            keys_tv: Rc::new(std::cell::Cell::new(None)),
            lock_asked: Rc::new(std::cell::Cell::new(false)),
            unlock_typed: None,
            shift: false,
            pid: None,
        }
    }

    pub fn unplugged() -> Fake {
        Fake {
            phase: Phase::Unplugged,
            ..Fake::new()
        }
    }

    /// A session up, with these windows: (app id, title).
    pub fn running(windows: &[(&str, &str)]) -> Fake {
        let mut f = Fake::new();
        f.phase = Phase::On;
        f.windows = windows
            .iter()
            .enumerate()
            .map(|(i, (app, title))| Window {
                id: 0xff00_0000 + i as u32,
                app_id: app.to_string(),
                title: title.to_string(),
                activated: i == 0,
                ..Window::default()
            })
            .collect();
        f
    }

    fn note(&self, s: String) {
        self.log.borrow_mut().push(s);
    }
}

impl Default for Fake {
    fn default() -> Fake {
        Fake::new()
    }
}

impl Tv for Fake {
    fn phase(&self) -> Phase {
        self.phase
    }

    fn windows(&self) -> Vec<Window> {
        self.windows.clone()
    }

    fn error(&self) -> Option<String> {
        self.error.clone()
    }

    fn start(&mut self, mode: Mode) {
        self.note(format!("start {mode:?}"));
        self.phase = Phase::On;
        self.pid = Some(4242);
    }

    fn stop(&mut self) {
        self.note("stop".into());
        self.phase = Phase::Off;
        self.windows.clear();
    }

    fn take_pids(&mut self) -> Vec<i32> {
        self.pid.take().into_iter().collect()
    }

    fn exited(&mut self, _: i32) -> bool {
        false
    }

    fn kill_rest(&mut self) {}

    fn finish(&mut self, _: u64) {
        self.note("finish".into());
    }

    fn launch(&mut self, app: &Entry) -> Result<(), String> {
        self.note(format!("launch {}", app.label));
        Ok(())
    }

    fn device_apps(&self) -> Vec<(String, String)> {
        self.device.clone()
    }

    fn launch_device(&mut self, file: &str) -> Result<crate::tv::Shown, String> {
        self.note(format!("device {file}"));
        if self.mirror {
            return Ok(crate::tv::Shown::Mirror);
        }
        self.panel = true;
        Ok(crate::tv::Shown::Window)
    }

    fn set_scale(&mut self, scale: Option<u32>) {
        self.note(format!("scale {scale:?}"));
    }

    fn mirror(&mut self) -> Result<(), String> {
        self.note("mirror".to_string());
        Ok(())
    }

    fn panel_focused(&self) -> bool {
        self.panel
    }

    fn panel_key(&mut self, code: u16, down: bool) {
        self.note(format!("panel {code} {}", if down { "down" } else { "up" }));
    }

    fn focus(&mut self, id: WindowId) {
        self.note(format!("focus {id:x}"));
        for w in &mut self.windows {
            w.activated = w.id == id;
            if w.id == id {
                w.minimized = false;
            }
        }
    }

    fn close(&mut self, id: WindowId) {
        self.note(format!("close {id:x}"));
        self.windows.retain(|w| w.id != id);
    }

    fn tick(&mut self) {
        self.note("tick".into());
    }

    fn keys_on_tv(&mut self, on: bool) {
        self.keys_tv.set(Some(on));
    }

    fn take_unlock(&mut self) -> Option<Vec<u8>> {
        self.unlock_typed.take()
    }

    fn unlock_refused(&mut self, wait_ms: u64) {
        self.note(format!("refused {wait_ms}"));
    }

    fn take_lock(&mut self) -> bool {
        self.lock_asked.replace(false)
    }

    fn take_stop(&mut self) -> bool {
        self.stop_asked.replace(false)
    }

    fn float(&mut self, id: WindowId) {
        self.note(format!("float {id:x}"));
    }

    fn fullscreen(&mut self, id: WindowId) {
        self.note(format!("fullscreen {id:x}"));
        for w in &mut self.windows {
            if w.id == id {
                w.fullscreen = !w.fullscreen;
            }
        }
    }

    fn key(&mut self, code: u16, down: bool) {
        if matches!(code, 42 | 54) {
            self.shift = down;
        }
        self.note(format!("key {code} {}", if down { "down" } else { "up" }));
    }

    fn release_keys(&mut self) {
        self.shift = false;
        self.note("release".into());
    }

    fn shift_held(&self) -> bool {
        self.shift
    }

    fn pointer_move(&mut self, dx: f64, dy: f64) {
        self.note(format!("move {dx} {dy}"));
    }

    fn pointer_button(&mut self, button: u32, down: bool) {
        self.note(format!(
            "button {button:x} {}",
            if down { "down" } else { "up" }
        ));
    }

    fn pointer_scroll(&mut self, notches: i32) {
        self.note(format!("scroll {notches}"));
    }

    fn set_power(&mut self, on: bool) {
        self.note(format!("power {on}"));
    }

    fn lock(&mut self, locked: bool) {
        self.note(format!("lock {locked}"));
    }

    fn in_use(&self) -> bool {
        self.in_use
    }

    fn fds(&self) -> Vec<RawFd> {
        Vec::new()
    }

    fn ready(&mut self, _: RawFd) -> bool {
        false
    }
}
