//! A fake compositor on the other end of a socket pair, in a thread, plays
//! the server's side of each test.

use super::*;
use crate::wire;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::thread;

struct Fake {
    s: UnixStream,
    buf: Vec<u8>,
}

impl Fake {
    fn read(&mut self) -> Message {
        loop {
            if let Some((m, n)) = wire::split(&self.buf).unwrap() {
                self.buf.drain(..n);
                return m;
            }
            let mut chunk = [0u8; 4096];
            let n = self.s.read(&mut chunk).unwrap();
            assert!(n > 0, "client hung up");
            self.buf.extend_from_slice(&chunk[..n]);
        }
    }

    fn send(&mut self, w: Writer) {
        self.s.write_all(&w.finish().unwrap()).unwrap();
    }

    /// Answers a sync the client sent as `m`.
    fn done(&mut self, m: &Message) {
        assert_eq!((m.object, m.opcode), (DISPLAY, 0), "expected a sync");
        let cb = Args::new(&m.body).uint().unwrap();
        // One write: a client that is done after the callback may hang up
        // before a second write, which would then fail with EPIPE.
        let mut out = Writer::new(cb, 0).uint(0).finish().unwrap();
        out.extend(Writer::new(DISPLAY, 1).uint(cb).finish().unwrap());
        self.s.write_all(&out).unwrap();
    }

    fn global(&mut self, registry: u32, name: u32, iface: &str, version: u32) {
        self.send(
            Writer::new(registry, 0)
                .uint(name)
                .string(iface)
                .uint(version),
        );
    }

    fn window(&mut self, manager: u32, id: u32, title: &str, states: &[u32]) {
        self.send(Writer::new(manager, 0).uint(id));
        self.send(Writer::new(id, 0).string(title));
        self.send(Writer::new(id, 1).string(&title.to_lowercase()));
        let bytes: Vec<u8> = states.iter().flat_map(|s| s.to_ne_bytes()).collect();
        self.send(Writer::new(id, 4).array(&bytes));
        self.send(Writer::new(id, 5));
    }
}

#[derive(Debug, Default)]
struct Bound {
    by_iface: HashMap<String, (u32, u32)>,
    powers: Vec<(u32, u32)>,
    /// Every other request before the second sync.
    others: Vec<Message>,
}

/// The server side of connecting: globals, then the binds. Returns what the
/// client bound, by interface: (id, version).
fn serve_setup(f: &mut Fake, globals: &[(&str, u32)]) -> (u32, Bound) {
    let m = f.read();
    assert_eq!((m.object, m.opcode), (DISPLAY, 1), "get_registry first");
    let registry = Args::new(&m.body).uint().unwrap();
    let sync = f.read();
    for (i, (iface, v)) in globals.iter().enumerate() {
        f.global(registry, i as u32 + 1, iface, *v);
    }
    f.done(&sync);
    let mut b = Bound::default();
    loop {
        let m = f.read();
        if m.object == DISPLAY {
            return (registry, b).also(|_| f.done(&m));
        }
        let mut a = Args::new(&m.body);
        if m.object == registry {
            let _name = a.uint().unwrap();
            let iface = a.string().unwrap().unwrap();
            let version = a.uint().unwrap();
            let id = a.uint().unwrap();
            b.by_iface.insert(iface, (id, version));
        } else if b.by_iface.get(POWER_MANAGER).map(|x| x.0) == Some(m.object) {
            let p = a.uint().unwrap();
            let output = a.uint().unwrap();
            b.powers.push((p, output));
        } else {
            b.others.push(m);
        }
    }
}

trait Also: Sized {
    fn also(self, f: impl FnOnce(&Self)) -> Self {
        f(&self);
        self
    }
}
impl<T> Also for T {}

fn pair() -> (Conn, Fake) {
    let (a, b) = UnixStream::pair().unwrap();
    (
        Conn::from_fd(a.into()).unwrap(),
        Fake {
            s: b,
            buf: Vec::new(),
        },
    )
}

/// Waits for the fake to send something, then reads it.
fn settle(c: &mut Client) -> Vec<Change> {
    let mut pfd = libc::pollfd {
        fd: c.fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: one pollfd we own.
    unsafe { libc::poll(&mut pfd, 1, 2000) };
    c.dispatch().unwrap()
}

const ALL: &[(&str, u32)] = &[
    ("wl_seat", 7),
    ("zwlr_foreign_toplevel_manager_v1", 3),
    ("wl_output", 4),
    ("zwlr_output_power_manager_v1", 1),
];

#[test]
fn lists_the_windows_open_at_connect() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let m = f.read();
        let registry = Args::new(&m.body).uint().unwrap();
        let sync = f.read();
        for (i, (iface, v)) in ALL.iter().enumerate() {
            f.global(registry, i as u32 + 1, iface, *v);
        }
        f.done(&sync);
        // The binds, then the second sync: answer with two windows first.
        let mut manager = 0;
        loop {
            let m = f.read();
            if m.object == DISPLAY {
                f.window(manager, 0xff00_0001, "Foot", &[2]);
                f.window(manager, 0xff00_0002, "Mousepad", &[0]);
                f.done(&m);
                break;
            }
            if m.object == registry {
                let mut a = Args::new(&m.body);
                a.uint().unwrap();
                let iface = a.string().unwrap().unwrap();
                a.uint().unwrap();
                let id = a.uint().unwrap();
                if iface == TOPLEVEL_MANAGER {
                    manager = id;
                }
            }
        }
        f
    });
    let c = Client::start(conn).unwrap();
    let _f = server.join().unwrap();
    let w = c.windows();
    assert_eq!(w.len(), 2);
    assert_eq!(w[0].title, "Foot");
    assert_eq!(w[0].app_id, "foot");
    assert!(w[0].activated && !w[0].maximized);
    assert!(w[1].maximized && !w[1].activated);
    assert!(c.has_power());
}

#[test]
fn binds_known_versions_and_one_power_per_output() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || serve_setup(&mut f, ALL).1);
    let _c = Client::start(conn).unwrap();
    let b = server.join().unwrap();
    assert_eq!(b.by_iface[TOPLEVEL_MANAGER].1, 3);
    assert_eq!(b.by_iface[SEAT].1, 1);
    assert_eq!(b.by_iface[OUTPUT].1, 1);
    assert_eq!(b.powers.len(), 1);
    assert_eq!(b.powers[0].1, b.by_iface[OUTPUT].0);
}

#[test]
fn no_toplevel_manager_is_an_error() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let m = f.read();
        let registry = Args::new(&m.body).uint().unwrap();
        let sync = f.read();
        f.global(registry, 1, "wl_seat", 7);
        f.done(&sync);
    });
    assert!(matches!(
        Client::start(conn),
        Err(Error::Missing(TOPLEVEL_MANAGER))
    ));
    server.join().unwrap();
}

#[test]
fn a_protocol_error_ends_the_connection() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        f.read();
        f.read();
        f.send(Writer::new(DISPLAY, 0).uint(2).uint(1).string("bad"));
    });
    match Client::start(conn) {
        Err(Error::Protocol { code, message, .. }) => {
            assert_eq!((code, message.as_str()), (1, "bad"));
        }
        other => panic!("{:?}", other.err()),
    }
    server.join().unwrap();
}

#[test]
fn windows_change_close_and_get_destroyed() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, ALL);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    let manager = b.by_iface[TOPLEVEL_MANAGER].0;
    let seat = b.by_iface[SEAT].0;

    // A window appears; it shows only once `done` comes.
    f.send(Writer::new(manager, 0).uint(0xff00_0005));
    f.send(Writer::new(0xff00_0005, 0).string("Files"));
    assert_eq!(settle(&mut c), vec![]);
    assert!(c.windows().is_empty());
    f.send(Writer::new(0xff00_0005, 5));
    assert_eq!(settle(&mut c), vec![Change::Windows]);
    assert_eq!(c.windows()[0].title, "Files");

    // Focus asks to unminimize, then activate with our seat.
    c.activate(0xff00_0005).unwrap();
    c.close(0xff00_0005).unwrap();
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (0xff00_0005, 3));
    let m = f.read();
    assert_eq!((m.object, m.opcode), (0xff00_0005, 4));
    assert_eq!(Args::new(&m.body).uint().unwrap(), seat);
    let m = f.read();
    assert_eq!((m.object, m.opcode), (0xff00_0005, 5));

    // Closed: the client destroys the handle and forgets the window.
    f.send(Writer::new(0xff00_0005, 6));
    assert_eq!(settle(&mut c), vec![Change::Windows]);
    assert!(c.windows().is_empty());
    let m = f.read();
    assert_eq!((m.object, m.opcode), (0xff00_0005, 7));
    // Requests for a closed window send nothing.
    c.close(0xff00_0005).unwrap();
    assert!(!c.wants_write());
}

#[test]
fn power_off_and_its_answer() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, ALL);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    let power = b.powers[0].0;
    c.set_power(false).unwrap();
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (power, 0));
    assert_eq!(Args::new(&m.body).uint().unwrap(), 0);
    f.send(Writer::new(power, 0).uint(0));
    assert_eq!(settle(&mut c), vec![Change::Power { on: false }]);
    f.send(Writer::new(power, 1));
    assert_eq!(settle(&mut c), vec![Change::PowerFailed]);
    assert!(!c.has_power());
    assert!(c.set_power(true).is_err());
}

#[test]
fn long_titles_are_cut_on_a_char_boundary() {
    let s = "é".repeat(200);
    let t = cut(s);
    assert!(t.len() <= MAX_TEXT);
    assert!(t.chars().all(|c| c == 'é'));
}

#[test]
fn types_with_modifiers_and_lets_go_of_everything() {
    let mut globals = ALL.to_vec();
    globals.push(("zwp_virtual_keyboard_manager_v1", 1));
    globals.push(("zwlr_virtual_pointer_manager_v1", 2));
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    assert!(c.can_type() && c.can_point());
    let seat = b.by_iface[SEAT].0;
    let vk = b.by_iface[VIRTUAL_KEYBOARD].0;
    // create_virtual_keyboard(seat, id), then its keymap.
    let create = b.others.iter().find(|m| m.object == vk).unwrap();
    let mut a = Args::new(&create.body);
    assert_eq!(a.uint().unwrap(), seat);
    let kbd = a.uint().unwrap();
    let keymap = b.others.iter().find(|m| m.object == kbd).unwrap();
    assert_eq!(keymap.opcode, 0);
    let mut a = Args::new(&keymap.body);
    assert_eq!(a.uint().unwrap(), 1, "XKB v1 text");
    assert_eq!(a.uint().unwrap() as usize, KEYMAP.len());
    assert!(KEYMAP.ends_with('\0'));

    // Shift, A, release Shift: modifiers follow Shift only.
    c.key(42, true).unwrap();
    c.key(30, true).unwrap();
    c.key(30, true).unwrap(); // held already: nothing
    c.key(42, false).unwrap();
    c.release_keys().unwrap();
    c.dispatch().unwrap();
    let mut seen = Vec::new();
    for _ in 0..6 {
        let m = f.read();
        assert_eq!(m.object, kbd);
        let mut a = Args::new(&m.body);
        match m.opcode {
            1 => {
                a.uint().unwrap();
                seen.push(format!("key {} {}", a.uint().unwrap(), a.uint().unwrap()));
            }
            2 => seen.push(format!("mods {}", a.uint().unwrap())),
            o => panic!("opcode {o}"),
        }
    }
    assert_eq!(
        seen,
        [
            "key 42 1", "mods 1", "key 30 1", "key 42 0", "mods 0", "key 30 0"
        ]
    );
    assert!(c.held_keys().is_empty());
}

#[test]
fn no_virtual_keyboard_means_no_typing() {
    let (conn, mut f) = pair();
    let server = thread::spawn(move || serve_setup(&mut f, ALL).1);
    let mut c = Client::start(conn).unwrap();
    server.join().unwrap();
    assert!(!c.can_type());
    assert!(matches!(c.key(30, true), Err(Error::Missing(_))));
}

#[test]
fn fixed_is_24_8() {
    assert_eq!(fixed(1.0), 256);
    assert_eq!(fixed(-0.5), -128);
}

#[test]
fn locks_and_unlocks_the_session() {
    let mut globals = ALL.to_vec();
    globals.push(("ext_session_lock_manager_v1", 1));
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    assert!(c.can_lock());
    let manager = b.by_iface[SESSION_LOCK].0;

    c.lock().unwrap();
    c.lock().unwrap(); // already asked: nothing more
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (manager, 1));
    let lock = Args::new(&m.body).uint().unwrap();
    assert!(!c.is_locked());
    f.send(Writer::new(lock, 0));
    assert_eq!(settle(&mut c), vec![Change::Locked]);
    assert!(c.is_locked());

    c.unlock().unwrap();
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (lock, 2), "unlock_and_destroy");
    assert!(!c.is_locked());
}

#[test]
fn a_lock_screen_per_output_drawn_at_its_size_and_gone_at_the_unlock() {
    let mut globals = ALL.to_vec();
    globals.extend([
        ("ext_session_lock_manager_v1", 1),
        ("wl_compositor", 6),
        ("wl_shm", 1),
        ("xdg_wm_base", 5),
    ]);
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    let output = b.by_iface["wl_output"].0;
    assert!(c.lock_screens().unwrap().is_empty(), "no lock, no screens");
    c.lock().unwrap();
    let ids = c.lock_screens().unwrap();
    assert_eq!(ids.len(), 1);
    let id = ids[0];
    c.dispatch().unwrap();
    let m = loop {
        let m = f.read();
        if m.opcode == 1 && Args::new(&m.body).uint().ok() == Some(id) {
            break m;
        }
    };
    let mut a = Args::new(&m.body);
    a.uint().unwrap();
    let surface = a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), output);
    f.send(Writer::new(id, 0).uint(3).uint(64).uint(36));
    assert_eq!(settle(&mut c), vec![Change::WindowReady(id)]);
    let ack = f.read();
    assert_eq!((ack.object, ack.opcode), (id, 1));
    assert_eq!(c.window_frame(id).unwrap().len(), 64 * 36);
    c.unlock().unwrap();
    assert!(c.lock_surfaces().is_empty());
    c.dispatch().unwrap();
    let gone = loop {
        let m = f.read();
        if m.object == id {
            break m;
        }
    };
    assert_eq!(gone.opcode, 0, "the lock screen goes first");
    let _ = surface;
}

#[test]
fn a_refused_lock_is_destroyed_not_unlocked() {
    let mut globals = ALL.to_vec();
    globals.push(("ext_session_lock_manager_v1", 1));
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, _) = server.join().unwrap();
    c.lock().unwrap();
    c.dispatch().unwrap();
    let lock = Args::new(&f.read().body).uint().unwrap();
    f.send(Writer::new(lock, 1));
    assert_eq!(settle(&mut c), vec![Change::LockFailed]);
    let m = f.read();
    assert_eq!((m.object, m.opcode), (lock, 0), "destroy");
    assert!(!c.is_locked());
    // An unlock after it sends nothing.
    c.unlock().unwrap();
    assert!(!c.wants_write());
}

#[test]
fn idle_and_back() {
    let mut globals = ALL.to_vec();
    globals.push(("ext_idle_notifier_v1", 1));
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    assert!(c.can_watch_idle());
    c.watch_idle(30_000).unwrap();
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (b.by_iface[IDLE].0, 1));
    let mut a = Args::new(&m.body);
    let id = a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), 30_000);
    assert_eq!(a.uint().unwrap(), b.by_iface[SEAT].0);
    f.send(Writer::new(id, 0));
    assert_eq!(settle(&mut c), vec![Change::Idle(true)]);
    f.send(Writer::new(id, 1));
    assert_eq!(settle(&mut c), vec![Change::Idle(false)]);
    // A new timeout replaces the notification.
    c.watch_idle(60_000).unwrap();
    c.dispatch().unwrap();
    let m = f.read();
    assert_eq!((m.object, m.opcode), (id, 0), "the old one destroyed");
}

#[test]
fn a_window_of_ours_draws_in_two_buffers_and_hears_its_keys() {
    let mut globals = ALL.to_vec();
    globals.push(("wl_compositor", 6));
    globals.push(("wl_shm", 1));
    globals.push(("xdg_wm_base", 5));
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let mut c = Client::start(conn).unwrap();
    let (mut f, b) = server.join().unwrap();
    assert!(c.can_make_windows());
    assert_eq!(b.by_iface[window::COMPOSITOR].1, 4);
    let wm = b.by_iface[window::WM_BASE].0;

    let id = c
        .open_window("Files", "gh0st-files", (8, 4), (8, 4))
        .unwrap();
    assert!(c.window_frame(id).is_none(), "not before its configure");
    c.dispatch().unwrap();
    let kb = Args::new(&f.read().body).uint().unwrap(); // seat.get_keyboard
    let surface = Args::new(&f.read().body).uint().unwrap(); // create_surface
    let m = f.read(); // get_xdg_surface(id, surface)
    let mut a = Args::new(&m.body);
    let xdg = a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), surface);
    let m = f.read(); // get_toplevel
    assert_eq!(Args::new(&m.body).uint().unwrap(), id);
    assert_eq!(
        Args::new(&f.read().body).string().unwrap().as_deref(),
        Some("Files")
    );
    assert_eq!(
        Args::new(&f.read().body).string().unwrap().as_deref(),
        Some("gh0st-files")
    );
    for _ in 0..3 {
        f.read(); // max, min, commit
    }
    let m = f.read(); // create_pool(id, fd, size): two frames of 8x4x4
    let mut a = Args::new(&m.body);
    a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), 8 * 4 * 4 * 2);
    let mut bufs = Vec::new();
    for i in 0..2 {
        let m = f.read();
        let mut a = Args::new(&m.body);
        bufs.push(a.uint().unwrap());
        assert_eq!(a.uint().unwrap(), i * 8 * 4 * 4, "offset");
        assert_eq!(
            (a.uint().unwrap(), a.uint().unwrap(), a.uint().unwrap()),
            (8, 4, 32)
        );
    }

    // Configure: acked, then drawable.
    f.send(Writer::new(xdg, 0).uint(9));
    assert_eq!(settle(&mut c), vec![Change::WindowReady(id)]);
    let m = f.read();
    assert_eq!((m.object, m.opcode), (xdg, 4));
    c.window_frame(id).unwrap().fill(0x00ff_0000);
    c.present(id, 0..4).unwrap();
    c.window_frame(id).unwrap().fill(0x0000_ff00);
    c.present(id, 1..2).unwrap();
    assert!(c.window_frame(id).is_none(), "both with the compositor");
    c.dispatch().unwrap();
    let attach = f.read();
    assert_eq!((attach.object, attach.opcode), (surface, 1));
    assert_eq!(Args::new(&attach.body).uint().unwrap(), bufs[0]);
    let dmg = f.read();
    let mut a = Args::new(&dmg.body);
    assert_eq!(
        (
            a.uint().unwrap(),
            a.uint().unwrap(),
            a.uint().unwrap(),
            a.uint().unwrap()
        ),
        (0, 0, 8, 4)
    );
    f.read(); // commit
    assert_eq!(Args::new(&f.read().body).uint().unwrap(), bufs[1]);
    f.read();
    f.read();
    f.send(Writer::new(bufs[0], 0));
    assert_eq!(settle(&mut c), vec![Change::WindowFree(id)]);
    assert!(c.window_frame(id).is_some());

    // A new size from the compositor: new buffers at its configure.
    let tl = id;
    f.send(Writer::new(tl, 0).int(16).int(6).array(&[]));
    f.send(Writer::new(xdg, 0).uint(10));
    assert_eq!(settle(&mut c), vec![Change::WindowReady(id)]);
    assert_eq!(c.surface_size(id), Some((16, 6)));
    // Zero is ours to pick: nothing changes.
    f.send(Writer::new(tl, 0).int(0).int(0).array(&[]));
    f.send(Writer::new(xdg, 0).uint(11));
    assert_eq!(settle(&mut c), vec![]);
    assert_eq!(c.surface_size(id), Some((16, 6)));

    // Ping, focus, keys, close.
    f.send(Writer::new(wm, 0).uint(77));
    f.send(Writer::new(kb, 1).uint(1).uint(surface).array(&[]));
    f.send(Writer::new(kb, 3).uint(2).uint(0).uint(30).uint(1));
    f.send(Writer::new(kb, 3).uint(3).uint(0).uint(30).uint(0));
    f.send(Writer::new(kb, 3).uint(4).uint(0).uint(30).uint(1));
    f.send(Writer::new(id, 1));
    assert_eq!(
        settle(&mut c),
        vec![
            Change::WindowFocus(id, true),
            Change::WindowKey(30, true),
            Change::WindowKey(30, false),
            Change::WindowKey(30, true),
            Change::WindowClosed(id),
        ]
    );
    // Past the acks and the new buffers.
    let pong = loop {
        let m = f.read();
        if m.object == wm {
            break m;
        }
    };
    assert_eq!((pong.object, pong.opcode), (wm, 3));
    assert_eq!(Args::new(&pong.body).uint().unwrap(), 77);
    c.close_window(id).unwrap();
    assert!(c.window_frame(id).is_none());
}

fn with_layers() -> (Client, Fake, Bound) {
    let mut globals = ALL.to_vec();
    globals.extend([
        ("wl_compositor", 6),
        ("wl_shm", 1),
        ("xdg_wm_base", 5),
        ("zwlr_layer_shell_v1", 4),
        ("wp_cursor_shape_manager_v1", 1),
        ("wp_viewporter", 1),
        ("wp_single_pixel_buffer_manager_v1", 1),
    ]);
    let (conn, mut f) = pair();
    let server = thread::spawn(move || {
        let (_, b) = serve_setup(&mut f, &globals);
        (f, b)
    });
    let c = Client::start(conn).unwrap();
    let (f, b) = server.join().unwrap();
    (c, f, b)
}

#[test]
fn a_layer_surface_gets_buffers_at_the_size_it_is_given() {
    let (mut c, mut f, b) = with_layers();
    assert!(c.can_make_layers() && c.can_catch());
    let ls = b.by_iface[window::LAYER_SHELL].0;
    let spec = LayerSpec {
        namespace: "gh0st-bar",
        layer: Layer::Top,
        anchor: anchor::TOP | anchor::LEFT | anchor::RIGHT,
        width: 0,
        height: 32,
        exclusive: 32,
        margin: [0; 4],
        keys: Keys::None,
    };
    let id = c.open_layer(&spec).unwrap();
    assert!(c.window_frame(id).is_none(), "no buffers before configure");
    c.dispatch().unwrap();
    f.read(); // seat.get_keyboard
    let surface = Args::new(&f.read().body).uint().unwrap();
    let m = f.read();
    assert_eq!(m.object, ls);
    let mut a = Args::new(&m.body);
    assert_eq!(a.uint().unwrap(), id);
    assert_eq!(a.uint().unwrap(), surface);
    assert_eq!(a.uint().unwrap(), 0, "no output: the one in use");
    assert_eq!(a.uint().unwrap(), Layer::Top as u32);
    assert_eq!(a.string().unwrap().as_deref(), Some("gh0st-bar"));
    let size = f.read();
    let mut a = Args::new(&size.body);
    assert_eq!((a.uint().unwrap(), a.uint().unwrap()), (0, 32));
    for _ in 0..5 {
        f.read(); // anchor, zone, margin, keyboard, commit
    }

    f.send(Writer::new(id, 0).uint(5).uint(1280).uint(32));
    assert_eq!(settle(&mut c), vec![Change::WindowReady(id)]);
    let ack = f.read();
    assert_eq!((ack.object, ack.opcode), (id, 6));
    let pool = f.read();
    let mut a = Args::new(&pool.body);
    a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), 1280 * 32 * 4 * 2);
    f.read();
    f.read();
    assert_eq!(c.surface_size(id), Some((1280, 32)));
    assert_eq!(c.window_frame(id).unwrap().len(), 1280 * 32);

    // The same size again: acked, nothing new.
    f.send(Writer::new(id, 0).uint(6).uint(1280).uint(32));
    assert_eq!(settle(&mut c), vec![]);
    // A new size: new buffers, ready again.
    f.send(Writer::new(id, 0).uint(7).uint(1920).uint(32));
    assert_eq!(settle(&mut c), vec![Change::WindowReady(id)]);
    assert_eq!(c.window_frame(id).unwrap().len(), 1920 * 32);

    // A new size asked for: set_size and a commit.
    c.resize_layer(id, 1920, 40).unwrap();
    c.dispatch().unwrap();
    let m = loop {
        let m = f.read();
        if (m.object, m.opcode) == (id, 0) {
            break m;
        }
    };
    let mut a = Args::new(&m.body);
    assert_eq!((a.uint().unwrap(), a.uint().unwrap()), (1920, 40));
    assert_eq!(f.read().opcode, 6);

    // Over a window that fills the screen, and back.
    c.set_layer(id, Layer::Overlay).unwrap();
    c.dispatch().unwrap();
    // Past the acks and the new buffers.
    let m = loop {
        let m = f.read();
        if (m.object, m.opcode) == (id, 8) {
            break m;
        }
    };
    assert_eq!(Args::new(&m.body).uint().unwrap(), Layer::Overlay as u32);
    let commit = f.read();
    assert_eq!((commit.object, commit.opcode), (surface, 6));

    f.send(Writer::new(id, 1));
    assert_eq!(settle(&mut c), vec![Change::WindowClosed(id)]);
    c.close_window(id).unwrap();
    assert_eq!(c.surface_size(id), None);
}

#[test]
fn the_catcher_is_one_clear_pixel_stretched_over_the_screen() {
    let (mut c, mut f, b) = with_layers();
    let vp = b.by_iface[window::VIEWPORTER].0;
    let sp = b.by_iface[window::SINGLE_PIXEL].0;
    let id = c.open_catcher("gh0st-catch").unwrap();
    c.dispatch().unwrap();
    let surface = Args::new(&f.read().body).uint().unwrap();
    let m = f.read();
    let mut a = Args::new(&m.body);
    a.uint().unwrap();
    a.uint().unwrap();
    a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), Layer::Overlay as u32);
    let mut viewport = 0;
    let mut pixel = 0;
    loop {
        let m = f.read();
        if m.object == vp {
            viewport = Args::new(&m.body).uint().unwrap();
        } else if m.object == sp {
            let mut a = Args::new(&m.body);
            pixel = a.uint().unwrap();
            let rgba: Vec<u32> = (0..4).map(|_| a.uint().unwrap()).collect();
            assert_eq!(rgba, [0, 0, 0, 0], "clear");
        } else if (m.object, m.opcode) == (surface, 6) {
            break;
        }
    }
    assert!(viewport != 0 && pixel != 0);
    f.send(Writer::new(id, 0).uint(1).uint(1280).uint(720));
    assert_eq!(settle(&mut c), vec![]);
    f.read(); // ack
    let attach = f.read();
    assert_eq!((attach.object, attach.opcode), (surface, 1));
    assert_eq!(Args::new(&attach.body).uint().unwrap(), pixel);
    let dest = f.read();
    assert_eq!((dest.object, dest.opcode), (viewport, 2));
    let mut a = Args::new(&dest.body);
    assert_eq!((a.int().unwrap(), a.int().unwrap()), (1280, 720));
    assert!(c.window_frame(id).is_none(), "nothing of ours to draw");
}

#[test]
fn the_pointer_over_our_surfaces_comes_with_an_arrow() {
    let (mut c, mut f, b) = with_layers();
    let seat = b.by_iface["wl_seat"].0;
    let shapes = b.by_iface[window::CURSOR_SHAPE].0;
    let spec = LayerSpec {
        namespace: "gh0st-bar",
        layer: Layer::Top,
        anchor: anchor::TOP,
        width: 100,
        height: 20,
        exclusive: 0,
        margin: [0; 4],
        keys: Keys::OnDemand,
    };
    let id = c.open_layer(&spec).unwrap();
    c.dispatch().unwrap();
    f.read(); // get_keyboard
    let surface = Args::new(&f.read().body).uint().unwrap();
    // The seat gains a pointer.
    f.send(Writer::new(seat, 0).uint(3));
    settle(&mut c);
    let ptr = loop {
        let m = f.read();
        if (m.object, m.opcode) == (seat, 0) {
            break Args::new(&m.body).uint().unwrap();
        }
    };
    let m = f.read();
    assert_eq!(m.object, shapes);
    let mut a = Args::new(&m.body);
    let device = a.uint().unwrap();
    assert_eq!(a.uint().unwrap(), ptr);

    let fx = |v: f64| (v * 256.0) as i32;
    f.send(
        Writer::new(ptr, 0)
            .uint(9)
            .uint(surface)
            .int(fx(10.5))
            .int(fx(4.0)),
    );
    f.send(Writer::new(ptr, 2).uint(0).int(fx(12.0)).int(fx(5.0)));
    f.send(Writer::new(ptr, 3).uint(10).uint(0).uint(0x110).uint(1));
    f.send(Writer::new(ptr, 4).uint(0).uint(0).int(fx(15.0)));
    f.send(Writer::new(ptr, 4).uint(0).uint(1).int(fx(15.0)));
    f.send(Writer::new(ptr, 1).uint(11).uint(surface));
    // Off our surfaces: nothing.
    f.send(Writer::new(ptr, 2).uint(0).int(0).int(0));
    assert_eq!(
        settle(&mut c),
        vec![
            Change::Pointer(id, Pointer::Enter { x: 10.5, y: 4.0 }),
            Change::Pointer(id, Pointer::Motion { x: 12.0, y: 5.0 }),
            Change::Pointer(
                id,
                Pointer::Button {
                    button: 0x110,
                    down: true
                }
            ),
            Change::Pointer(id, Pointer::Scroll(15.0)),
            Change::Pointer(id, Pointer::Leave),
        ]
    );
    let shape = f.read();
    assert_eq!((shape.object, shape.opcode), (device, 1));
    let mut a = Args::new(&shape.body);
    assert_eq!((a.uint().unwrap(), a.uint().unwrap()), (9, 1));
}
