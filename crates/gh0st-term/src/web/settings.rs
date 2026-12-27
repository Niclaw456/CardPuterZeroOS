//! The phone page's settings: SpaceTerm's `~/.config/spaceterm/web.json`,
//! so the access code a phone already knows still works. Missing keys are
//! made and saved; keys of SpaceTerm's we don't use are kept.

use gh0st_core::config::{Config, default_path};
use gh0st_core::json::{self, Value};
use std::path::PathBuf;

pub const DEFAULT_PORT: u16 = 8080;
/// No 0/o or 1/l/i look-alikes.
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

pub struct WebSettings {
    pub port: u16,
    pub code: String,
}

/// Below 1024 is root's.
pub fn valid_port(n: i64) -> Option<u16> {
    u16::try_from(n).ok().filter(|n| *n >= 1024)
}

pub fn path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".config/spaceterm/web.json")
}

/// A new access code, `abcd-efgh`.
pub fn new_code() -> String {
    let r = super::random(8);
    let c: String = r
        .iter()
        .map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char)
        .collect();
    format!("{}-{}", &c[..4], &c[4..])
}

/// Spaces and dashes don't count, nor case.
pub fn norm_code(c: &str) -> String {
    c.chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

impl WebSettings {
    pub fn load_or_make() -> WebSettings {
        let p = path();
        let v = std::fs::read(&p).ok().and_then(|b| json::parse(&b));
        let mut kv: Vec<(String, Value)> = match v {
            Some(Value::Obj(kv)) => kv,
            _ => Vec::new(),
        };
        let get = |kv: &[(String, Value)], k: &str| {
            kv.iter()
                .rev()
                .find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        let mut changed = false;
        let port = match get(&kv, "port").and_then(|v| v.as_int()) {
            Some(n) if (1024..=65535).contains(&n) => n as u16,
            _ => {
                kv.retain(|(k, _)| k != "port");
                kv.push(("port".into(), Value::Num(DEFAULT_PORT.to_string())));
                changed = true;
                DEFAULT_PORT
            }
        };
        let code = match get(&kv, "code").and_then(|v| v.as_str().map(str::to_string)) {
            Some(c) if !norm_code(&c).is_empty() => c,
            _ => {
                let c = new_code();
                kv.retain(|(k, _)| k != "code");
                kv.push(("code".into(), Value::Str(c.clone())));
                changed = true;
                c
            }
        };
        if changed {
            save(&kv);
        }
        // The Web UI page's Port wins. It isn't written here, so SpaceTerm
        // keeps its own.
        let port = Config::load(&default_path())
            .get_int(crate::prefs::key::WEB_PORT)
            .and_then(valid_port)
            .unwrap_or(port);
        WebSettings { port, code }
    }

    /// A new code: every phone logs in again.
    pub fn renew() -> WebSettings {
        let p = path();
        let mut kv: Vec<(String, Value)> =
            match std::fs::read(&p).ok().and_then(|b| json::parse(&b)) {
                Some(Value::Obj(kv)) => kv,
                _ => Vec::new(),
            };
        kv.retain(|(k, _)| k != "code");
        kv.push(("code".into(), Value::Str(new_code())));
        save(&kv);
        WebSettings::load_or_make()
    }
}

fn write_value(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Num(n) => out.push_str(n),
        Value::Str(s) => crate::bank::quote(s, out),
        Value::Arr(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_value(x, out);
            }
            out.push(']');
        }
        Value::Obj(kv) => {
            out.push_str("{\n");
            for (i, (k, x)) in kv.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                out.push(' ');
                crate::bank::quote(k, out);
                out.push_str(": ");
                write_value(x, out);
            }
            out.push_str("\n}");
        }
    }
}

fn save(kv: &[(String, Value)]) {
    let p = path();
    let Some(dir) = p.parent() else {
        return;
    };
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let _ = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir);
    let mut text = String::new();
    write_value(&Value::Obj(kv.to_vec()), &mut text);
    let tmp = dir.join(format!(".web-{}.tmp", std::process::id()));
    let ok = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &p)
    })();
    if ok.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// The device's IPv4 address a phone on the same Wi-Fi reaches: wlan0's
/// first, else any up interface's but loopback.
pub fn local_ipv4() -> Option<String> {
    let mut found: Vec<(String, String)> = Vec::new();
    // SAFETY: getifaddrs fills a list freed below; each entry is read while
    // the list lives.
    unsafe {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) != 0 {
            return None;
        }
        let mut p = head;
        while !p.is_null() {
            let a = (*p).ifa_addr;
            if !a.is_null() && (*a).sa_family as i32 == libc::AF_INET {
                let sin = &*(a as *const libc::sockaddr_in);
                let ip = std::net::Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
                let name = std::ffi::CStr::from_ptr((*p).ifa_name)
                    .to_string_lossy()
                    .into_owned();
                if !ip.is_loopback() {
                    found.push((name, ip.to_string()));
                }
            }
            p = (*p).ifa_next;
        }
        libc::freeifaddrs(head);
    }
    found
        .iter()
        .find(|(n, _)| n.starts_with("wlan"))
        .or(found.first())
        .map(|(_, ip)| ip.clone())
}

/// The address the QR code holds: in capitals, so the QR takes its
/// smaller alphanumeric mode, and logging in at once.
pub fn qr_url(ip: &str, port: u16, code: &str) -> String {
    format!(
        "HTTP://{ip}:{port}/K/{}",
        norm_code(code).to_ascii_uppercase()
    )
}
