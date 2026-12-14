//! A device app on the TV: its virtual panel and keyboard (`gh0st-vfb`,
//! `os/kernel/gh0st-vfb`), the window that shows the panel at a whole-number
//! scale, and the sandbox that puts the pair where the app looks for the
//! device's own.
//!
//! Without `gh0st-vfb` (ZeroSpace on M5's kernel), a [`Pair::mirror`]
//! shows the device's own panel instead: the app opens there, as from
//! home, and its window on the TV copies the panel ten times a second.

use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::path::{Path, PathBuf};

pub const W: u32 = 320;
pub const H: u32 = 170;
pub const CONTROL: &str = "/dev/gh0st-vfb";
/// The device's own panel, which a mirror copies.
pub const PANEL_FB: &str = "/dev/fb_lcd";
/// A mirror's frames a second: enough to read by, little enough for the CPU.
const MIRROR_HZ: i64 = 10;
/// `_IOR('G', 1, struct gh0st_vfb_info)`: an s32 and 32 bytes.
const INFO: libc::c_ulong = 0x8024_4701;
/// `_IOW('G', 2, struct gh0st_vfb_size)`: two u32s, asked before `INFO`.
const SIZE: libc::c_ulong = 0x4008_4702;
/// The device keyboard's names, which stock apps open by path.
pub const KEYBOARD_BY_PATH: &str = "/dev/input/by-path/platform-3f804000.i2c-event";
pub const KEYBOARD_ALIAS: &str = "/dev/input/cardputer-zero-internal";

/// The scale a panel app's window takes on a display of `w` by `h`: the
/// largest whole number that leaves room for the bar and the gaps.
pub fn scale_for(w: u32, h: u32) -> u32 {
    let (w, h) = space(w, h);
    (w / W).min(h / H).clamp(1, 6)
}

/// The room a window of ours takes on a display of `w` by `h`: the bar and
/// the gaps left out, as `scale_for` leaves them.
pub fn space(w: u32, h: u32) -> (u32, u32) {
    (w.saturating_sub(24), h.saturating_sub(64))
}

/// A virtual panel and keyboard, for as long as this is open.
pub struct Pair {
    ctl: OwnedFd,
    /// The panel's size: the device's, or a window's at the user's scale.
    pub w: u32,
    pub h: u32,
    pub fb: PathBuf,
    pub event: PathBuf,
    map: *const u16,
    map_len: usize,
    _fb_fd: OwnedFd,
    /// A mirror of the device's panel: `ctl` is a timer, and the last
    /// frame drawn, to skip one that didn't change.
    mirror: Option<std::cell::RefCell<Vec<u16>>>,
}

impl Pair {
    /// Makes a pair. The keyboard's node may lag its device by a moment
    /// while udev makes it: wait up to half a second.
    pub fn open() -> std::io::Result<Pair> {
        Pair::open_sized(None)
    }

    /// As [`open`](Pair::open), with a panel of `size` for an app that
    /// lays out on any screen. A module too old to size one gives the
    /// device's.
    pub fn open_sized(size: Option<(u32, u32)>) -> std::io::Result<Pair> {
        let ctl = open(Path::new(CONTROL), libc::O_RDWR | libc::O_NONBLOCK)?;
        let (mut w, mut h) = (W, H);
        if let Some((sw, sh)) = size.filter(|&s| s != (W, H)) {
            let arg = [sw, sh];
            // SAFETY: the ioctl reads two u32s from arg.
            if unsafe { libc::ioctl(ctl.as_raw_fd(), SIZE as _, arg.as_ptr()) } == 0 {
                (w, h) = (sw, sh);
            }
        }
        let mut info = [0u8; 36];
        // SAFETY: the ioctl fills 36 bytes, the size of info.
        if unsafe { libc::ioctl(ctl.as_raw_fd(), INFO as _, info.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let fb_n = i32::from_ne_bytes([info[0], info[1], info[2], info[3]]);
        let input: String = info[4..]
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect();
        let fb = PathBuf::from(format!("/dev/fb{fb_n}"));
        let sys = Path::new("/sys/class/input").join(&input);
        let event = std::fs::read_dir(&sys)?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .find(|n| n.starts_with("event"))
            .map(|n| PathBuf::from("/dev/input").join(n))
            .ok_or_else(|| std::io::Error::other("the panel's keyboard has no event node"))?;
        // The kernel makes the nodes root's; udev gives them to video and
        // input a moment later.
        let raced = |r: &std::io::Result<OwnedFd>| {
            matches!(r, Err(e) if matches!(e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied))
        };
        let mut fb_fd = Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        for _ in 0..50 {
            fb_fd = open(&fb, libc::O_RDONLY);
            // The app opens the keyboard as soon as it starts: it must be
            // openable before then.
            let kb = open(&event, libc::O_RDONLY | libc::O_NONBLOCK);
            if !raced(&fb_fd) && !raced(&kb) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let fb_fd = fb_fd?;
        let map_len = (w * h * 2) as usize;
        // SAFETY: a read-only shared mapping of the panel, unmapped in Drop.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                map_len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fb_fd.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Pair {
            ctl,
            w,
            h,
            fb,
            event,
            map: map.cast(),
            map_len,
            _fb_fd: fb_fd,
            mirror: None,
        })
    }

    /// The device's own panel, copied on a timer: for a kernel without
    /// `gh0st-vfb`. Keys go to the app on the device as they always do.
    pub fn mirror() -> std::io::Result<Pair> {
        let fb = PathBuf::from(PANEL_FB);
        let fb_fd = open(&fb, libc::O_RDONLY)?;
        let mut v = [0u32; 40];
        // SAFETY: FBIOGET_VSCREENINFO fills 160 bytes, the size of v.
        if unsafe { libc::ioctl(fb_fd.as_raw_fd(), 0x4600 as _, v.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let (w, h, stride, bpp) = (v[0], v[1], v[2], v[6]);
        if bpp != 16 || w == 0 || h == 0 || stride != w {
            return Err(std::io::Error::other(format!(
                "the panel is {w}x{h} at {bpp} bits, {stride} wide"
            )));
        }
        let map_len = (w * h * 2) as usize;
        // SAFETY: a read-only shared mapping of the panel, unmapped in Drop.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                map_len,
                libc::PROT_READ,
                libc::MAP_SHARED,
                fb_fd.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: a plain timerfd, owned at once.
        let t = unsafe {
            libc::timerfd_create(
                libc::CLOCK_MONOTONIC,
                libc::TFD_NONBLOCK | libc::TFD_CLOEXEC,
            )
        };
        if t < 0 {
            // SAFETY: unmapping what was just mapped.
            unsafe { libc::munmap(map, map_len) };
            return Err(std::io::Error::last_os_error());
        }
        use std::os::fd::FromRawFd;
        // SAFETY: t is a new descriptor of ours.
        let ctl = unsafe { OwnedFd::from_raw_fd(t) };
        let tick = libc::timespec {
            tv_sec: 0,
            tv_nsec: 1_000_000_000 / MIRROR_HZ,
        };
        let spec = libc::itimerspec {
            it_interval: tick,
            it_value: tick,
        };
        // SAFETY: arming the timer with a local spec.
        unsafe { libc::timerfd_settime(ctl.as_raw_fd(), 0, &spec, std::ptr::null_mut()) };
        Ok(Pair {
            ctl,
            w,
            h,
            fb,
            event: PathBuf::new(),
            map: map.cast(),
            map_len,
            _fb_fd: fb_fd,
            mirror: Some(std::cell::RefCell::new(Vec::new())),
        })
    }

    pub fn is_mirror(&self) -> bool {
        self.mirror.is_some()
    }

    pub fn fd(&self) -> RawFd {
        self.ctl.as_raw_fd()
    }

    /// The rows that changed since the last call, merged; None if none.
    pub fn damage(&self) -> Option<(u32, u32)> {
        if let Some(last) = &self.mirror {
            let mut b = [0u8; 8];
            // SAFETY: draining the timer into a local buffer of its size.
            unsafe { libc::read(self.fd(), b.as_mut_ptr().cast(), b.len()) };
            let now = self.pixels();
            let mut last = last.borrow_mut();
            if last.as_slice() == now {
                return None;
            }
            last.clear();
            last.extend_from_slice(now);
            return Some((0, self.h));
        }
        let mut out: Option<(u32, u32)> = None;
        loop {
            let mut b = [0u8; 8];
            // SAFETY: reading into a local buffer of its size.
            let n = unsafe { libc::read(self.fd(), b.as_mut_ptr().cast(), b.len()) };
            if n != 8 {
                return out;
            }
            let y0 = u32::from_ne_bytes([b[0], b[1], b[2], b[3]]);
            let y1 = u32::from_ne_bytes([b[4], b[5], b[6], b[7]]);
            out = Some(match out {
                Some((a, z)) => (a.min(y0), z.max(y1)),
                None => (y0, y1),
            });
        }
    }

    /// Types into the panel's keyboard: 1 down, 0 up.
    pub fn key(&self, code: u16, value: i32) {
        if self.mirror.is_some() {
            return;
        }
        let mut b = [0u8; 8];
        b[0..2].copy_from_slice(&1u16.to_ne_bytes());
        b[2..4].copy_from_slice(&code.to_ne_bytes());
        b[4..8].copy_from_slice(&value.to_ne_bytes());
        // SAFETY: writing a local buffer of its size. A code the keyboard
        // doesn't have is refused, and that is all.
        unsafe { libc::write(self.fd(), b.as_ptr().cast(), b.len()) };
    }

    /// The panel's pixels, RGB565.
    pub fn pixels(&self) -> &[u16] {
        // SAFETY: the mapping holds w * h u16s and lives as long as self.
        unsafe { std::slice::from_raw_parts(self.map, (self.w * self.h) as usize) }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        // SAFETY: unmapping what open mapped, once.
        unsafe { libc::munmap(self.map as *mut libc::c_void, self.map_len) };
    }
}

fn open(p: &Path, flags: i32) -> std::io::Result<OwnedFd> {
    use std::os::fd::FromRawFd;
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::other)?;
    // SAFETY: open with a NUL-terminated path; the fd is ours.
    let fd = unsafe { libc::open(c.as_ptr(), flags | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: a new descriptor we own.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

/// The scale a panel of `sw` by `sh` takes in a window of `w` by `h`: the
/// largest whole number that fits, at least 1.
pub fn fit(w: u32, h: u32, sw: u32, sh: u32) -> u32 {
    (w / sw.max(1)).min(h / sh.max(1)).max(1)
}

/// Where window point `(x, y)` lands on a panel of `sw` by `sh` drawn
/// into a window of `dw` by `dh` as `draw` draws it, and whether it is on
/// the picture rather than the black around it. Off it, the nearest edge.
pub fn to_panel(x: f64, y: f64, sw: u32, sh: u32, dw: u32, dh: u32) -> ((i32, i32), bool) {
    let s = fit(dw, dh, sw, sh) as f64;
    let x0 = (dw as f64 - (sw as f64 * s).min(dw as f64)) / 2.0;
    let y0 = (dh as f64 - (sh as f64 * s).min(dh as f64)) / 2.0;
    let (px, py) = ((x - x0) / s, (y - y0) / s);
    let on = px >= 0.0 && py >= 0.0 && px < sw as f64 && py < sh as f64;
    let clamp = |v: f64, n: u32| (v.floor() as i32).clamp(0, n as i32 - 1);
    ((clamp(px, sw), clamp(py, sh)), on)
}

/// The pointer over a device app's window, as the shell's link says it to
/// the app: a press and its release with moves while the button is down,
/// the wheel, the right button as the menu and the middle or a side one as
/// back. A press on the black around the picture does nothing.
#[derive(Debug, Default)]
pub struct Pointer {
    at: (i32, i32),
    on: bool,
    held: bool,
    /// A move not yet sent: moves go once a batch, before the next button.
    moved: bool,
}

/// Linux button codes.
const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;
const BTN_SIDE: u32 = 0x113;
const BTN_BACK: u32 = 0x116;

impl Pointer {
    /// The pointer moved to window point `(x, y)`.
    pub fn moved(&mut self, x: f64, y: f64, panel: (u32, u32), window: (u32, u32)) {
        let (at, on) = to_panel(x, y, panel.0, panel.1, window.0, window.1);
        self.on = on;
        if at != self.at {
            self.at = at;
            self.moved |= self.held;
        }
    }

    /// The pointer left the window. A press held stays the app's, as the
    /// shell's does, until its release.
    pub fn left(&mut self) {
        self.on = false;
    }

    /// A button: what to tell the app, oldest first.
    pub fn button(&mut self, button: u32, down: bool) -> Vec<gh0st_core::pointer::Event> {
        use gh0st_core::pointer::Kind;
        let mut out = self.flush();
        let kind = match (button, down) {
            (BTN_LEFT, true) if self.on && !self.held => {
                self.held = true;
                Some(Kind::Press)
            }
            (BTN_LEFT, false) if self.held => {
                self.held = false;
                Some(Kind::Release)
            }
            (BTN_RIGHT, true) if self.on && !self.held => Some(Kind::Menu),
            (BTN_MIDDLE | BTN_SIDE | BTN_BACK, true) if self.on && !self.held => Some(Kind::Back),
            _ => None,
        };
        out.extend(kind.map(|k| self.event(k)));
        out
    }

    /// The wheel, down positive: a notch a step.
    pub fn scroll(&mut self, v: f64) -> Vec<gh0st_core::pointer::Event> {
        let mut out = self.flush();
        if self.on && v != 0.0 {
            let n = if v > 0.0 { 1 } else { -1 };
            out.push(self.event(gh0st_core::pointer::Kind::Wheel(n)));
        }
        out
    }

    /// The move waiting, if any: at the end of a batch of events.
    pub fn flush(&mut self) -> Vec<gh0st_core::pointer::Event> {
        if std::mem::take(&mut self.moved) && self.held {
            vec![self.event(gh0st_core::pointer::Kind::Move)]
        } else {
            Vec::new()
        }
    }

    /// The window closed or the app went with a press held: end it with
    /// no click.
    pub fn cancel(&mut self) -> Option<gh0st_core::pointer::Event> {
        self.moved = false;
        std::mem::take(&mut self.held).then(|| self.event(gh0st_core::pointer::Kind::Cancel))
    }

    fn event(&self, kind: gh0st_core::pointer::Kind) -> gh0st_core::pointer::Event {
        gh0st_core::pointer::Event {
            kind,
            x: self.at.0,
            y: self.at.1,
            cursor: true,
        }
    }
}

/// A panel of `sw` by `sh` into a window of `dw` by `dh`, XRGB8888: at the
/// largest whole scale that fits, centred, the rest black.
pub fn draw(src: &[u16], sw: u32, sh: u32, dst: &mut [u32], dw: u32, dh: u32) {
    let (w, h) = (sw as usize, sh as usize);
    let (dw, dh) = (dw as usize, dh as usize);
    if src.len() < w * h || dst.len() < dw * dh {
        return;
    }
    let s = fit(dw as u32, dh as u32, sw, sh) as usize;
    let (pw, ph) = ((w * s).min(dw), (h * s).min(dh));
    let (x0, y0) = ((dw - pw) / 2, (dh - ph) / 2);
    dst[..dw * dh].fill(0);
    for y in 0..h {
        let top = (y0 + y * s) * dw + x0;
        if y0 + y * s >= dh {
            break;
        }
        let row = &src[y * w..(y + 1) * w];
        {
            let out = &mut dst[top..top + pw];
            for (x, &p) in row.iter().enumerate().take(pw / s) {
                let r = ((p >> 11) & 0x1f) as u32;
                let g = ((p >> 5) & 0x3f) as u32;
                let b = (p & 0x1f) as u32;
                let px = ((r << 3 | r >> 2) << 16) | ((g << 2 | g >> 4) << 8) | (b << 3 | b >> 2);
                out[x * s..(x + 1) * s].fill(px);
            }
        }
        for k in 1..s {
            if y0 + y * s + k >= dh {
                break;
            }
            dst.copy_within(top..top + pw, top + k * dw);
        }
    }
}

/// What a panel app's sandbox shows: the pair over the device's
/// framebuffers and keyboard, under every name apps open them by, and no
/// other display.
pub struct Layout {
    pub hide: Vec<PathBuf>,
    pub empty: Vec<PathBuf>,
    pub dirs: Vec<PathBuf>,
    pub devices: Vec<(PathBuf, PathBuf)>,
    pub symlinks: Vec<(PathBuf, PathBuf)>,
}

/// `keyboard` is the event node's name the device keyboard has now
/// (`event1`), so an app that opens it by number finds the pair there.
pub fn layout(fb: &Path, event: &Path, keyboard: &str, hide: Vec<PathBuf>) -> Layout {
    let input = Path::new("/dev/input");
    let mut devices = vec![
        (fb.to_path_buf(), PathBuf::from("/dev/fb0")),
        (fb.to_path_buf(), PathBuf::from("/dev/fb1")),
        (event.to_path_buf(), input.join(keyboard)),
    ];
    // Some stock apps open event3 by number.
    if keyboard != "event3" {
        devices.push((event.to_path_buf(), input.join("event3")));
    }
    Layout {
        hide,
        empty: vec![input.to_path_buf()],
        dirs: vec![input.join("by-path")],
        devices,
        symlinks: vec![
            (
                Path::new("..").join(keyboard),
                PathBuf::from(KEYBOARD_BY_PATH),
            ),
            (PathBuf::from(keyboard), PathBuf::from(KEYBOARD_ALIAS)),
        ],
    }
}

/// The device keyboard's event node name now, `event1`, from its by-path
/// link.
pub fn keyboard_node() -> String {
    std::fs::read_link(KEYBOARD_BY_PATH)
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "event0".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_leaves_room_for_the_title_bar() {
        assert_eq!(scale_for(1280, 720), 3);
        assert_eq!(scale_for(1920, 1080), 5);
        assert_eq!(scale_for(800, 480), 2);
        assert_eq!(scale_for(320, 170), 1);
    }

    #[test]
    fn rgb565_widens_and_scales() {
        let mut src = vec![0u16; (W * H) as usize];
        src[0] = 0xf800; // red
        src[1] = 0x07e0; // green
        src[(W * H - 1) as usize] = 0x001f; // blue
        let (dw, dh) = (W * 2, H * 2);
        let mut dst = vec![0u32; (dw * dh) as usize];
        draw(&src, W, H, &mut dst, dw, dh);
        let dw = dw as usize;
        assert_eq!(dst[0], 0x00ff_0000);
        assert_eq!(dst[1], 0x00ff_0000);
        assert_eq!(dst[dw], 0x00ff_0000, "the row repeats");
        assert_eq!(dst[2], 0x0000_ff00);
        assert_eq!(*dst.last().unwrap(), 0x0000_00ff);
    }

    #[test]
    fn a_bigger_window_centres_the_panel_on_black() {
        let src = vec![0xffffu16; (W * H) as usize];
        // Room for 2 across, 3 down: 2 it is, with black above and below.
        let (dw, dh) = (W * 2 + 10, H * 3);
        let mut dst = vec![7u32; (dw * dh) as usize];
        draw(&src, W, H, &mut dst, dw, dh);
        let at = |x: u32, y: u32| dst[(y * dw + x) as usize];
        let y0 = (dh - H * 2) / 2;
        assert_eq!(at(0, 0), 0, "black around");
        assert_eq!(at(4, y0), 0, "left of the panel");
        assert_eq!(at(5, y0), 0x00ff_ffff, "the panel starts centred");
        assert_eq!(at(5 + W * 2 - 1, y0 + H * 2 - 1), 0x00ff_ffff);
        assert_eq!(at(5 + W * 2, y0), 0, "and ends");
        assert_eq!(at(dw / 2, dh - 1), 0);
        assert_eq!(fit(W - 1, H, W, H), 1, "never under 1");
    }

    #[test]
    fn the_pair_stands_in_for_every_name() {
        let l = layout(
            Path::new("/dev/fb2"),
            Path::new("/dev/input/event9"),
            "event1",
            vec!["/dev/fb0".into(), "/dev/fb1".into()],
        );
        let dst: Vec<_> = l
            .devices
            .iter()
            .map(|(_, d)| d.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            dst,
            [
                "/dev/fb0",
                "/dev/fb1",
                "/dev/input/event1",
                "/dev/input/event3"
            ]
        );
        assert!(
            l.devices
                .iter()
                .take(2)
                .all(|(s, _)| s == Path::new("/dev/fb2"))
        );
        assert_eq!(
            l.symlinks[0],
            (PathBuf::from("../event1"), PathBuf::from(KEYBOARD_BY_PATH))
        );
        assert_eq!(l.empty, [PathBuf::from("/dev/input")]);
        // When the keyboard is event3, it isn't bound twice.
        let l = layout(
            Path::new("/dev/fb2"),
            Path::new("/dev/input/event9"),
            "event3",
            vec![],
        );
        assert_eq!(l.devices.len(), 3);
    }

    #[test]
    fn a_window_point_lands_on_the_panel_at_its_scale() {
        // 320x170 at 3x in 1000x600: 960x510, 20 px and 45 px of black.
        assert_eq!(to_panel(20.0, 45.0, W, H, 1000, 600), ((0, 0), true));
        assert_eq!(to_panel(979.0, 554.0, W, H, 1000, 600), ((319, 169), true));
        assert_eq!(to_panel(500.0, 300.0, W, H, 1000, 600), ((160, 85), true));
        // On the black, the nearest edge.
        assert_eq!(to_panel(5.0, 5.0, W, H, 1000, 600), ((0, 0), false));
        assert_eq!(to_panel(999.0, 599.0, W, H, 1000, 600), ((319, 169), false));
    }

    #[test]
    fn the_pointer_speaks_as_the_shell_does() {
        use gh0st_core::pointer::Kind;
        let (panel, win) = ((W, H), (960, 510));
        let kinds = |v: Vec<gh0st_core::pointer::Event>| {
            v.into_iter()
                .map(|e| (e.kind, e.x, e.y))
                .collect::<Vec<_>>()
        };
        let mut p = Pointer::default();
        p.moved(30.0, 30.0, panel, win);
        // No button down: no move goes.
        assert!(p.flush().is_empty());
        assert_eq!(kinds(p.button(BTN_LEFT, true)), [(Kind::Press, 10, 10)]);
        p.moved(60.0, 30.0, panel, win);
        p.moved(90.0, 30.0, panel, win);
        assert_eq!(
            kinds(p.button(BTN_LEFT, false)),
            [(Kind::Move, 30, 10), (Kind::Release, 30, 10)]
        );
        assert_eq!(kinds(p.scroll(15.0)), [(Kind::Wheel(1), 30, 10)]);
        assert_eq!(kinds(p.button(BTN_RIGHT, true)), [(Kind::Menu, 30, 10)]);
        assert!(p.button(BTN_RIGHT, false).is_empty());
        assert_eq!(kinds(p.button(BTN_MIDDLE, true)), [(Kind::Back, 30, 10)]);
        // A press held past the window's edge stays the app's.
        p.button(BTN_LEFT, true);
        p.left();
        assert_eq!(kinds(p.button(BTN_LEFT, false)), [(Kind::Release, 30, 10)]);
        // A press on the black does nothing, and neither does its release.
        let mut p = Pointer::default();
        p.moved(-5.0, -5.0, panel, (1000, 600));
        assert!(p.button(BTN_LEFT, true).is_empty());
        assert!(p.button(BTN_LEFT, false).is_empty());
        // A window gone mid-press cancels it.
        p.moved(500.0, 300.0, panel, (1000, 600));
        p.button(BTN_LEFT, true);
        assert_eq!(p.cancel().map(|e| e.kind), Some(Kind::Cancel));
        assert_eq!(p.cancel(), None);
    }
}
