//! `gh0st-term --web`: the terminal on a phone's browser. A small HTTP
//! and WebSocket server, run by the user unit `gh0st-term-web.service`,
//! that keeps one shell on a PTY for every phone that logs in, and serves
//! SpaceTerm's page (xterm.js) and copy bank API unchanged.
//!
//! One `poll` loop, no threads. Settings are SpaceTerm's
//! (`~/.config/spaceterm/web.json`), so its access code still works.
//!
//! Safety, as SpaceTerm's: every phone needs the access code, five wrong
//! tries lock it out for a while and fifty from anywhere lock everyone;
//! only addresses, `.local` names and this host's name are answered, so a
//! renamed address can't reach the shell from another site; POSTs and the
//! WebSocket must come from the page's own origin. It is plain HTTP: the
//! page says not to use it on public Wi-Fi.

mod http;
mod settings;
mod sha1;

use crate::bank::{self, Bank, Saved};
use crate::pty::{self, Pty};
use gh0st_core::json::{self, Value};
use http::Response;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub use settings::{DEFAULT_PORT, WebSettings, local_ipv4, qr_url, valid_port};

/// Output kept for a phone that connects later or reloads.
const REPLAY: usize = 256 << 10;
/// A phone that stops reading is dropped past this much waiting for it.
const BACKLOG: usize = 4 << 20;
const MAX_HEAD: usize = 16 << 10;
const MAX_BODY: usize = 256 << 10;
const MAX_WS: usize = 1 << 20;
const COOKIE: &str = "spaceterm";
const COOKIE_DAYS: u64 = 30;
/// A request head must arrive within this.
const HEAD_TIMEOUT: Duration = Duration::from_secs(15);

pub const UNIT: &str = "gh0st-term-web.service";

fn web_dir() -> PathBuf {
    std::env::var_os("GH0ST_TERM_WEB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/usr/share/gh0st/term-web"))
}

const STATIC: &[(&str, &str)] = &[
    ("xterm.js", "application/javascript"),
    ("addon-fit.js", "application/javascript"),
    ("app.js", "application/javascript"),
    ("xterm.css", "text/css"),
    ("app.css", "text/css"),
    ("icon.png", "image/png"),
];

/// Random bytes from the kernel.
fn random(n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    let mut got = 0;
    while got < n {
        // SAFETY: getrandom fills the rest of a live buffer.
        let r = unsafe { libc::getrandom(b[got..].as_mut_ptr().cast(), n - got, 0) };
        if r <= 0 {
            break;
        }
        got += r as usize;
    }
    b
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Equal in time whatever the bytes: a guess can't learn the code by
/// timing.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// Wrong codes, per phone and in all.
#[derive(Default)]
struct Guard {
    /// ip -> (fails in a row, locked until, lockouts so far)
    fails: HashMap<IpAddr, (u32, Option<Instant>, u32)>,
    recent: Vec<Instant>,
    all_until: Option<Instant>,
}

impl Guard {
    fn wait(&self, ip: IpAddr) -> u64 {
        let now = Instant::now();
        let left = |t: Option<Instant>| t.filter(|t| *t > now).map(|t| (t - now).as_secs() + 1);
        left(self.all_until)
            .or_else(|| self.fails.get(&ip).and_then(|f| left(f.1)))
            .unwrap_or(0)
    }

    fn failed(&mut self, ip: IpAddr) {
        let now = Instant::now();
        let f = self.fails.entry(ip).or_default();
        f.0 += 1;
        if f.0 >= 5 {
            f.2 += 1;
            // 1, 2, 4 ... 30 minutes.
            let mins = (1u64 << (f.2 - 1).min(5)).min(30);
            f.1 = Some(now + Duration::from_secs(mins * 60));
            f.0 = 0;
        }
        self.recent
            .retain(|t| now.duration_since(*t) < Duration::from_secs(600));
        self.recent.push(now);
        if self.recent.len() >= 50 {
            self.all_until = Some(now + Duration::from_secs(300));
        }
    }
}

/// The one shell every phone shares, kept across page reloads.
struct Shell {
    pty: Option<Pty>,
    /// Typed, waiting for the PTY to take it.
    input: Vec<u8>,
    replay: Vec<u8>,
    size: (u16, u16),
}

impl Shell {
    fn start(&mut self) {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let sh = pty::shell();
        let argv = [
            "/usr/bin/env".to_string(),
            "TERM=xterm-256color".to_string(),
            "SPACETERM=web".to_string(),
            sh,
            "-l".to_string(),
        ];
        self.replay.clear();
        self.input.clear();
        match Pty::spawn(&argv, None, home.as_deref(), self.size.0, self.size.1) {
            Ok(p) => self.pty = Some(p),
            Err(e) => eprintln!("gh0st-term --web: no shell: {e}"),
        }
    }

    fn resize(&mut self, cols: i64, rows: i64) {
        self.size = (cols.clamp(10, 500) as u16, rows.clamp(3, 300) as u16);
        if let Some(p) = &self.pty {
            let _ = p.resize(self.size.0, self.size.1);
        }
    }

    fn keep(&mut self, data: &[u8]) {
        self.replay.extend_from_slice(data);
        if self.replay.len() > REPLAY {
            let from = self.replay.len() - REPLAY;
            // From a line start, so the phone doesn't get half an escape.
            let cut = self.replay[from..]
                .iter()
                .position(|&b| b == b'\n')
                .map(|i| from + i + 1)
                .unwrap_or(from);
            self.replay.drain(..cut);
        }
    }

    fn flush(&mut self) {
        let Some(p) = &self.pty else {
            self.input.clear();
            return;
        };
        while !self.input.is_empty() {
            let n = self.input.len().min(4096);
            // SAFETY: writing from a live buffer of at least n bytes.
            let w = unsafe { libc::write(p.fd(), self.input.as_ptr().cast(), n) };
            if w <= 0 {
                if w < 0 && io::Error::last_os_error().kind() != io::ErrorKind::WouldBlock {
                    self.input.clear();
                }
                return;
            }
            self.input.drain(..w as usize);
        }
    }
}

enum State {
    /// Reading the request head, then its body.
    Http,
    /// Answered: send what is queued, then close.
    Closing,
    Ws(Ws),
}

#[derive(Default)]
struct Ws {
    /// A message in pieces: its opcode and what came so far.
    parts: Option<(u8, Vec<u8>)>,
}

struct Client {
    sock: TcpStream,
    ip: IpAddr,
    inbuf: Vec<u8>,
    out: Vec<u8>,
    state: State,
    since: Instant,
}

impl Client {
    fn queue_frame(&mut self, op: u8, payload: &[u8]) {
        self.out.push(0x80 | op);
        let n = payload.len();
        if n < 126 {
            self.out.push(n as u8);
        } else if n < 65536 {
            self.out.push(126);
            self.out.extend_from_slice(&(n as u16).to_be_bytes());
        } else {
            self.out.push(127);
            self.out.extend_from_slice(&(n as u64).to_be_bytes());
        }
        self.out.extend_from_slice(payload);
    }

    /// Writes what it can; false when the phone has gone.
    fn flush(&mut self) -> bool {
        while !self.out.is_empty() {
            match self.sock.write(&self.out) {
                Ok(0) => return false,
                Ok(n) => {
                    self.out.drain(..n);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return true,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        !matches!(self.state, State::Closing)
    }
}

/// Ports tried after the user's own, when another program has it:
/// SpaceTerm's web UI shares ours.
const SPARE_PORTS: u16 = 20;

fn listen(first: u16) -> io::Result<(TcpListener, u16)> {
    let mut busy = None;
    for port in first..=first.saturating_add(SPARE_PORTS) {
        match TcpListener::bind(("0.0.0.0", port)) {
            Ok(l) => return Ok((l, port)),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => busy = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(busy.unwrap_or_else(|| io::ErrorKind::AddrInUse.into()))
}

/// How the last start went, for the Terminal's Web UI page. A file in the
/// user's runtime folder.
#[derive(Debug, PartialEq)]
pub enum Status {
    Port(u16),
    Error(String),
}

impl Status {
    fn path() -> std::path::PathBuf {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(
            // SAFETY: getuid has no failure mode.
            || format!("/run/user/{}", unsafe { libc::getuid() }).into(),
            std::path::PathBuf::from,
        );
        dir.join("gh0st-term-web")
    }

    fn parse(s: &str) -> Option<Status> {
        match s.trim().split_once(' ')? {
            ("port", n) => n.parse().ok().map(Status::Port),
            ("error", e) => Some(Status::Error(e.to_string())),
            _ => None,
        }
    }

    pub fn read() -> Option<Status> {
        Status::parse(&std::fs::read_to_string(Status::path()).ok()?)
    }

    fn write(&self) {
        let line = match self {
            Status::Port(n) => format!("port {n}\n"),
            Status::Error(e) => format!("error {e}\n"),
        };
        let _ = std::fs::write(Status::path(), line);
    }

    /// Before a start, so an old run's word isn't taken for the new one's.
    pub fn clear() {
        let _ = std::fs::remove_file(Status::path());
    }
}

pub struct Server {
    listener: TcpListener,
    clients: Vec<Client>,
    shell: Shell,
    settings: WebSettings,
    sessions: Vec<(String, std::time::SystemTime)>,
    guard: Guard,
    bank: Bank,
    host_name: String,
}

impl Server {
    pub fn bind() -> io::Result<Server> {
        let mut settings = WebSettings::load_or_make();
        let (listener, port) = listen(settings.port)?;
        // For this run only: the file keeps the port the user chose.
        settings.port = port;
        listener.set_nonblocking(true)?;
        let mut name = [0u8; 256];
        // SAFETY: gethostname fills a live buffer of its stated size.
        unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len()) };
        let host_name = String::from_utf8_lossy(&name)
            .trim_end_matches('\0')
            .to_ascii_lowercase();
        Ok(Server {
            listener,
            clients: Vec::new(),
            shell: Shell {
                pty: None,
                input: Vec::new(),
                replay: Vec::new(),
                size: (80, 24),
            },
            settings,
            sessions: Vec::new(),
            guard: Guard::default(),
            bank: Bank::open(bank::default_path()),
            host_name,
        })
    }

    pub fn port(&self) -> u16 {
        self.settings.port
    }

    /// Serves until SIGTERM ends the process.
    pub fn run(mut self) -> ! {
        loop {
            self.turn();
        }
    }

    fn turn(&mut self) {
        let mut fds = vec![libc::pollfd {
            fd: self.listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        let pty_fd = self.shell.pty.as_ref().map(|p| p.fd());
        if let Some(fd) = pty_fd {
            let mut ev = libc::POLLIN;
            if !self.shell.input.is_empty() {
                ev |= libc::POLLOUT;
            }
            fds.push(libc::pollfd {
                fd,
                events: ev,
                revents: 0,
            });
        }
        let base = fds.len();
        for c in &self.clients {
            let mut ev = libc::POLLIN;
            if !c.out.is_empty() {
                ev |= libc::POLLOUT;
            }
            fds.push(libc::pollfd {
                fd: c.sock.as_raw_fd(),
                events: ev,
                revents: 0,
            });
        }
        // A request head still coming wakes us at its deadline; nothing
        // else needs a timer.
        let timeout = self
            .clients
            .iter()
            .filter(|c| matches!(c.state, State::Http))
            .map(|c| HEAD_TIMEOUT.saturating_sub(c.since.elapsed()).as_millis() as i32 + 1)
            .min()
            .unwrap_or(-1);
        // SAFETY: poll on a live array of its stated length.
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, timeout) };
        if n < 0 {
            return;
        }
        if fds[0].revents & libc::POLLIN != 0 {
            self.accept();
        }
        if pty_fd.is_some() {
            let r = fds[1].revents;
            if r & libc::POLLOUT != 0 {
                self.shell.flush();
            }
            if r & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                self.read_shell();
            }
        }
        reap();
        let mut gone = Vec::new();
        for (i, f) in fds[base..].iter().enumerate() {
            if i >= self.clients.len() {
                break;
            }
            let r = f.revents;
            if r & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 && !self.read_client(i) {
                gone.push(i);
                continue;
            }
            let pending =
                !self.clients[i].out.is_empty() || matches!(self.clients[i].state, State::Closing);
            if pending && !self.clients[i].flush() {
                gone.push(i);
            }
        }
        for (i, c) in self.clients.iter().enumerate() {
            if matches!(c.state, State::Http) && c.since.elapsed() >= HEAD_TIMEOUT {
                gone.push(i);
            }
        }
        gone.sort_unstable();
        gone.dedup();
        for i in gone.into_iter().rev() {
            self.clients.remove(i);
        }
    }

    fn accept(&mut self) {
        while let Ok((sock, addr)) = self.listener.accept() {
            if sock.set_nonblocking(true).is_err() || self.clients.len() >= 32 {
                continue;
            }
            self.clients.push(Client {
                sock,
                ip: addr.ip(),
                inbuf: Vec::new(),
                out: Vec::new(),
                state: State::Http,
                since: Instant::now(),
            });
        }
    }

    fn read_shell(&mut self) {
        let mut buf = [0u8; 65536];
        let mut ended = false;
        loop {
            let Some(p) = &self.shell.pty else {
                return;
            };
            match p.read(&mut buf) {
                Ok(0) => {
                    ended = true;
                    break;
                }
                Ok(n) => {
                    let data = buf[..n].to_vec();
                    self.shell.keep(&data);
                    self.broadcast(0x2, &data);
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => {
                    ended = true;
                    break;
                }
            }
        }
        if ended {
            self.shell.pty = None;
            self.broadcast(0x1, br#"{"t":"x"}"#);
        }
    }

    fn broadcast(&mut self, op: u8, data: &[u8]) {
        self.clients.retain_mut(|c| {
            if !matches!(c.state, State::Ws(_)) {
                return true;
            }
            if c.out.len() > BACKLOG {
                return false;
            }
            c.queue_frame(op, data);
            true
        });
    }

    /// Reads and handles what came; false when the phone has gone.
    fn read_client(&mut self, i: usize) -> bool {
        let mut buf = [0u8; 16384];
        loop {
            match self.clients[i].sock.read(&mut buf) {
                Ok(0) => return false,
                Ok(n) => self.clients[i].inbuf.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
            if self.clients[i].inbuf.len() > MAX_WS + MAX_HEAD {
                return false;
            }
        }
        match self.clients[i].state {
            State::Http => self.http(i),
            State::Ws(_) => self.ws(i),
            State::Closing => true,
        }
    }

    fn http(&mut self, i: usize) -> bool {
        let req = match http::parse(&self.clients[i].inbuf, MAX_HEAD, MAX_BODY) {
            http::Parsed::More => return true,
            http::Parsed::Bad => return false,
            http::Parsed::TooLarge => {
                self.answer(i, Response::text(413, "too large"));
                return true;
            }
            http::Parsed::Done(r) => r,
        };
        let ip = self.clients[i].ip;
        if !self.host_ok(req.header("host")) {
            self.answer(
                i,
                Response::text(
                    403,
                    "Open the address shown on the Cardputer: Terminal, Esc, Web UI.",
                ),
            );
            return true;
        }
        let authed = req.cookie(COOKIE).is_some_and(|c| self.session_ok(c));
        let host = req.header("host").unwrap_or("");
        let same_origin = req
            .header("origin")
            .is_some_and(|o| o == format!("http://{host}") || o == format!("https://{host}"));
        if req.method == "POST" && !same_origin {
            self.answer(i, Response::text(403, "cross-site request blocked"));
            return true;
        }
        let path = req.path.clone();
        let lower = path.to_ascii_lowercase();

        if let Some(name) = path.strip_prefix("/static/") {
            let Some(&(_, ty)) = STATIC.iter().find(|(n, _)| *n == name) else {
                self.answer(i, Response::text(404, "not found"));
                return true;
            };
            let r = match std::fs::read(web_dir().join(name)) {
                Ok(b) => Response::new(200, ty, b)
                    .cache(name.starts_with("xterm") || name.starts_with("addon")),
                Err(_) => Response::text(404, "not found"),
            };
            self.answer(i, r);
            return true;
        }
        if path == "/login" && req.method == "POST" {
            let code = http::form_value(&req.body, "code").unwrap_or_default();
            let to = self.log_in(ip, &code, "Strict");
            self.answer(i, to);
            return true;
        }
        if path == "/logout" && req.method == "POST" {
            let r = Response::redirect("/")
                .header("Set-Cookie", &format!("{COOKIE}=; Path=/; Max-Age=0"));
            self.answer(i, r);
            return true;
        }
        let qr_key = lower.starts_with("/k/").then(|| path[3..].to_string());
        if qr_key.is_some() && req.method == "GET" && authed {
            self.answer(i, Response::redirect("/"));
            return true;
        }
        if (path == "/" || qr_key.is_some()) && req.method == "GET" && !authed {
            let key = qr_key.or_else(|| req.query("k")).unwrap_or_default();
            if !key.is_empty() {
                let r = self.log_in(ip, &key, "Lax");
                self.answer(i, r);
                return true;
            }
        }
        if path == "/" {
            let r = if authed {
                self.page("index.html", "")
            } else {
                let wait = self.guard.wait(ip);
                let e = req.query("e").unwrap_or_default();
                let msg = if e == "lock" || wait > 0 {
                    format!(
                        "Too many wrong codes. Wait {} seconds and try again.",
                        wait.max(1)
                    )
                } else if e == "bad" {
                    "Wrong code. Check Terminal &gt; Esc &gt; Web UI on the Cardputer.".to_string()
                } else {
                    String::new()
                };
                self.page("login.html", &msg)
            };
            self.answer(i, r);
            return true;
        }
        if !authed {
            self.answer(i, Response::text(403, "log in first"));
            return true;
        }
        if path == "/ws" {
            let upgrade = req
                .header("upgrade")
                .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
            let Some(key) = req
                .header("sec-websocket-key")
                .filter(|_| same_origin && upgrade)
            else {
                self.answer(i, Response::text(403, "bad websocket request"));
                return true;
            };
            let accept = sha1::ws_accept(key);
            let c = &mut self.clients[i];
            c.inbuf.drain(..req.consumed);
            c.out.extend_from_slice(
                format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\
                     Connection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                )
                .as_bytes(),
            );
            c.state = State::Ws(Ws::default());
            if self.shell.pty.is_none() {
                self.shell.start();
            }
            if !self.shell.replay.is_empty() {
                let replay = self.shell.replay.clone();
                self.clients[i].queue_frame(0x2, &replay);
            }
            // Frames may have come with the upgrade.
            return self.ws(i);
        }
        if path == "/api/bank" && req.method == "GET" {
            self.bank.load();
            let mut out = String::from("[");
            for (n, e) in self.bank.ordered().iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                out.push_str(&format!("{{\"id\":{},\"text\":", e.id));
                bank::quote(&e.text, &mut out);
                out.push_str(&format!(
                    ",\"uses\":{},\"pinned\":{},\"new\":{}}}",
                    e.uses,
                    e.pinned,
                    n == 0
                ));
            }
            out.push(']');
            self.answer(i, Response::new(200, "application/json", out.into_bytes()));
            return true;
        }
        if let Some(act) = path
            .strip_prefix("/api/bank/")
            .filter(|_| req.method == "POST")
        {
            let v = json::parse(&req.body).unwrap_or(Value::Null);
            let id = v.get("id").and_then(Value::as_int);
            let ok = match (act, id) {
                ("add", _) => match v.str("text").filter(|t| !t.trim().is_empty()) {
                    Some(t) => match self.bank.add(&t.replace("\r\n", "\n")) {
                        Saved::TooLarge => {
                            self.answer(
                                i,
                                Response::new(
                                    413,
                                    "application/json",
                                    br#"{"ok":false,"error":"too big"}"#.to_vec(),
                                ),
                            );
                            return true;
                        }
                        _ => true,
                    },
                    None => false,
                },
                ("use", Some(id)) => {
                    self.bank.use_entry(id);
                    true
                }
                ("delete", Some(id)) => {
                    self.bank.delete(id);
                    true
                }
                ("pin", Some(id)) => {
                    self.bank.toggle_pin(id);
                    true
                }
                _ => false,
            };
            let (code, body): (u16, &[u8]) = if ok {
                (200, br#"{"ok":true}"#)
            } else {
                (400, br#"{"ok":false}"#)
            };
            self.answer(i, Response::new(code, "application/json", body.to_vec()));
            return true;
        }
        let code = if req.method == "GET" { 404 } else { 405 };
        self.answer(i, Response::text(code, "not found"));
        true
    }

    fn answer(&mut self, i: usize, r: Response) {
        let c = &mut self.clients[i];
        c.inbuf.clear();
        c.out.extend_from_slice(&r.bytes());
        c.state = State::Closing;
    }

    fn page(&self, name: &str, error: &str) -> Response {
        match std::fs::read_to_string(web_dir().join(name)) {
            Ok(t) => Response::new(
                200,
                "text/html; charset=utf-8",
                t.replace("{{v}}", env!("CARGO_PKG_VERSION"))
                    .replace("{{error}}", error)
                    .into_bytes(),
            ),
            Err(_) => Response::text(404, "the page's files are missing"),
        }
    }

    fn log_in(&mut self, ip: IpAddr, code: &str, same_site: &str) -> Response {
        if self.guard.wait(ip) > 0 {
            return Response::redirect("/?e=lock");
        }
        self.settings = WebSettings::load_or_make();
        if !same(
            settings::norm_code(code).as_bytes(),
            settings::norm_code(&self.settings.code).as_bytes(),
        ) {
            self.guard.failed(ip);
            let e = if self.guard.wait(ip) > 0 {
                "lock"
            } else {
                "bad"
            };
            return Response::redirect(&format!("/?e={e}"));
        }
        self.guard.fails.remove(&ip);
        let token = hex(&random(24));
        let until = std::time::SystemTime::now() + Duration::from_secs(COOKIE_DAYS * 86400);
        self.sessions
            .retain(|(_, t)| *t > std::time::SystemTime::now());
        self.sessions.push((token.clone(), until));
        let cookie = format!(
            "{COOKIE}={token}; Path=/; HttpOnly; SameSite={same_site}; Max-Age={}",
            COOKIE_DAYS * 86400
        );
        Response::redirect("/").header("Set-Cookie", &cookie)
    }

    fn session_ok(&self, token: &str) -> bool {
        let now = std::time::SystemTime::now();
        self.sessions
            .iter()
            .any(|(t, until)| *until > now && same(t.as_bytes(), token.as_bytes()))
    }

    /// Addresses, `.local` names and this host's name only.
    fn host_ok(&self, host: Option<&str>) -> bool {
        let h = host.unwrap_or("").trim().to_ascii_lowercase();
        let h = if let Some(rest) = h.strip_prefix('[') {
            rest.split(']').next().unwrap_or("").to_string()
        } else if h.matches(':').count() == 1 {
            h.rsplit_once(':').map(|(a, _)| a.to_string()).unwrap_or(h)
        } else {
            h
        };
        if h.is_empty() {
            return false;
        }
        h.parse::<IpAddr>().is_ok()
            || h == "localhost"
            || h == self.host_name
            || h.ends_with(".local")
    }

    fn ws(&mut self, i: usize) -> bool {
        loop {
            let c = &mut self.clients[i];
            let frame = match http::ws_frame(&c.inbuf, MAX_WS) {
                http::Frame::More => return true,
                http::Frame::Bad => return false,
                http::Frame::Done {
                    fin,
                    op,
                    payload,
                    consumed,
                } => {
                    c.inbuf.drain(..consumed);
                    (fin, op, payload)
                }
            };
            let (fin, op, payload) = frame;
            match op {
                0x8 => {
                    c.queue_frame(0x8, &[]);
                    c.state = State::Closing;
                    return true;
                }
                0x9 => {
                    c.queue_frame(0xA, &payload);
                    continue;
                }
                0xA => continue,
                _ => {}
            }
            let State::Ws(ws) = &mut c.state else {
                return true;
            };
            let msg = match (&mut ws.parts, op) {
                (None, 0) => return false,
                (None, op) if fin => (op, payload),
                (None, op) => {
                    ws.parts = Some((op, payload));
                    continue;
                }
                (Some((_, buf)), 0) => {
                    buf.extend_from_slice(&payload);
                    if buf.len() > MAX_WS {
                        return false;
                    }
                    if !fin {
                        continue;
                    }
                    let Some(whole) = ws.parts.take() else {
                        return false;
                    };
                    whole
                }
                (Some(_), _) => return false,
            };
            if msg.0 == 0x1 {
                self.message(&msg.1);
            }
        }
    }

    /// `{"t":"i","d":text}` types, `{"t":"r","c":cols,"r":rows}` resizes,
    /// `{"t":"restart"}` starts a new shell after the last ended.
    fn message(&mut self, data: &[u8]) {
        let Some(v) = json::parse(data) else {
            return;
        };
        match v.str("t") {
            Some("i") => {
                if let Some(d) = v.str("d") {
                    if self.shell.pty.is_none() {
                        self.shell.start();
                    }
                    self.shell.input.extend_from_slice(d.as_bytes());
                    self.shell.flush();
                }
            }
            Some("r") => {
                let c = v.get("c").and_then(Value::as_int).unwrap_or(80);
                let r = v.get("r").and_then(Value::as_int).unwrap_or(24);
                self.shell.resize(c, r);
            }
            Some("restart") if self.shell.pty.is_none() => self.shell.start(),
            _ => {}
        }
    }
}

/// Reaps the shells that ended.
fn reap() {
    loop {
        let mut status = 0;
        // SAFETY: waitpid on any child, without blocking.
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid <= 0 {
            return;
        }
    }
}

/// `gh0st-term --web`: serve until stopped.
pub fn main() -> i32 {
    match Server::bind() {
        Ok(s) => {
            eprintln!("gh0st-term --web: listening on port {}", s.port());
            Status::Port(s.port()).write();
            s.run()
        }
        Err(e) => {
            Status::Error(e.to_string()).write();
            eprintln!("gh0st-term --web: can't use the port: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests;
