//! What the Desktop app's page asks of the TV side: the session, its
//! windows, and the keys and pointer it types with. `Real` runs sway;
//! `fake::Fake` stands in for tests and mockups.

use crate::menu::Entry;
use crate::session::Mode;
pub use gh0st_wayland::{Window, WindowId};
use std::os::fd::RawFd;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Phase {
    /// No display on the HDMI port.
    Unplugged,
    /// A display, no session.
    Off,
    /// sway is starting; the app connects once it says where.
    Starting,
    On,
    /// Asked to end; waiting for sway and its apps to go.
    Stopping,
}

/// Where a device app shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// In a window of its own, on a virtual panel.
    Window,
    /// On the device, with the panel mirrored on the TV: the page opens it.
    Mirror,
}

pub trait Tv {
    fn phase(&self) -> Phase;
    /// The open windows, in the order they opened.
    fn windows(&self) -> Vec<Window>;
    /// Why the last start or the session failed, for the page to say.
    fn error(&self) -> Option<String>;
    fn start(&mut self, mode: Mode);
    /// Asks sway and its apps to end. `exited` and `kill_rest` finish it.
    fn stop(&mut self);
    /// Pids to adopt: sway once started, and device apps.
    fn take_pids(&mut self) -> Vec<i32>;
    /// A child exited. True if it was sway: the session is over.
    fn exited(&mut self, pid: i32) -> bool;
    /// The grace after `stop` ran out: kill what is left.
    fn kill_rest(&mut self);
    /// The app is quitting after `stop`: wait up to `grace_ms` for sway
    /// to end, then kill what is left.
    fn finish(&mut self, grace_ms: u64);
    fn launch(&mut self, app: &Entry) -> Result<(), String>;
    /// The device's own apps that can show on the TV: (desktop file, name).
    fn device_apps(&self) -> Vec<(String, String)>;
    /// Opens a device app in a window, on a virtual panel and keyboard;
    /// or, without them, mirrors the device's panel for the page to open
    /// the app there.
    fn launch_device(&mut self, file: &str) -> Result<Shown, String>;
    /// The device's panel in a window, where there are no virtual panels:
    /// the shell's start for a screen on HDMI.
    fn mirror(&mut self) -> Result<(), String>;
    /// The App scale changed: `None` is auto. The mirror takes it at once.
    fn set_scale(&mut self, scale: Option<u32>);
    /// A device app's window has the keyboard: keys go to it as they are.
    fn panel_focused(&self) -> bool;
    fn panel_key(&mut self, code: u16, down: bool);
    fn focus(&mut self, id: WindowId);
    fn close(&mut self, id: WindowId);
    /// Floats a tiled window, or tiles a floating one.
    fn float(&mut self, id: WindowId);
    /// Fills the TV with the window, or gives it back its place.
    fn fullscreen(&mut self, id: WindowId);
    fn key(&mut self, code: u16, down: bool);
    fn release_keys(&mut self);
    /// Whether Shift is down on the TV now.
    fn shift_held(&self) -> bool;
    fn pointer_move(&mut self, dx: f64, dy: f64);
    fn pointer_button(&mut self, button: u32, down: bool);
    fn pointer_scroll(&mut self, notches: i32);
    /// Turns the display off or on.
    fn set_power(&mut self, on: bool);
    /// Locks the session while the device is locked: black on the TV, and
    /// no app gets input, a plugged-in keyboard's included.
    fn lock(&mut self, locked: bool);
    /// The TV is in use: input reached the session within the panel's dark
    /// time, or an app holds idle off (a video playing).
    fn in_use(&self) -> bool;
    /// The minute turned: the TV's clock moves on.
    fn tick(&mut self);
    /// Stop desktop was picked on the TV. Asking clears it.
    fn take_stop(&mut self) -> bool;
    /// Where the device's keys go now: the TV (true) or the panel. The
    /// bar's marker shows it.
    fn keys_on_tv(&mut self, on: bool);
    /// A password typed on the TV's lock screen, to unlock the device.
    /// Taking it clears it; the page wipes it once sent.
    fn take_unlock(&mut self) -> Option<Vec<u8>>;
    /// The shell refused that password; `wait_ms` before the next try.
    fn unlock_refused(&mut self, wait_ms: u64);
    /// Lock was picked on the TV: the device locks. Asking clears it.
    fn take_lock(&mut self) -> bool;
    /// The fds to watch now; the page follows this after every call.
    fn fds(&self) -> Vec<RawFd>;
    /// `fd` is readable. True if what the page shows may have changed.
    fn ready(&mut self, fd: RawFd) -> bool;
}
