//! The copy bank: text saved on purpose from select mode, kept across
//! restarts, most used first. Its file is SpaceTerm's
//! (`~/.local/share/spaceterm/bank.json`), in its format and with its
//! lock, so what was saved there is here, and the phone page shares it.
//!
//! Only what the user saves goes in, never every copy: a password copied
//! once stays out of a file that outlives the lock.

use gh0st_core::json::{self, Value};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

/// Entries kept; past it the least used unpinned one goes.
pub const CAP: usize = 50;
/// The most one entry holds.
pub const MAX_ENTRY: usize = 64 << 10;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub text: String,
    pub uses: i64,
    pub pinned: bool,
    /// Seconds since 1970 when saved and when last pasted, as Python's
    /// `time.time()` writes them.
    pub copied: f64,
    pub used: f64,
}

#[derive(Debug, PartialEq)]
pub enum Saved {
    New,
    Again,
    TooLarge,
    Failed,
}

pub struct Bank {
    path: PathBuf,
    pub entries: Vec<Entry>,
    next_id: i64,
    /// "used" or "new", as SpaceTerm keeps it.
    sort: String,
}

pub fn default_path() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".local/share/spaceterm/bank.json")
}

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

fn num(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Num(n)) => n.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// A JSON string, escaped.
pub fn quote(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A float as JSON: finite, and with a point so it reads back as one.
fn float(f: f64) -> String {
    if f.is_finite() {
        format!("{f:.3}")
    } else {
        "0.0".into()
    }
}

/// The bank's lock, which SpaceTerm takes too: held while read, changed
/// and written, so neither overwrites what the other just saved.
struct Lock(Option<std::fs::File>);

impl Lock {
    fn take(path: &Path) -> Lock {
        let mut p = path.as_os_str().to_owned();
        p.push(".lock");
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&p)
            .ok();
        if let Some(f) = &f {
            // SAFETY: flock on a descriptor this File owns.
            unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX) };
        }
        Lock(f)
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        if let Some(f) = &self.0 {
            // SAFETY: as in take.
            unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
        }
    }
}

impl Bank {
    pub fn open(path: PathBuf) -> Bank {
        let mut b = Bank {
            path,
            entries: Vec::new(),
            next_id: 1,
            sort: "used".into(),
        };
        b.load();
        b
    }

    pub fn load(&mut self) {
        self.entries.clear();
        self.next_id = 1;
        let Some(v) = std::fs::read(&self.path).ok().and_then(|b| json::parse(&b)) else {
            return;
        };
        for e in v.get("entries").map(|a| a.as_arr()).unwrap_or(&[]) {
            let Some(text) = e.str("text") else {
                continue;
            };
            self.entries.push(Entry {
                id: e.get("id").and_then(Value::as_int).unwrap_or(0),
                text: text.to_string(),
                uses: e.get("uses").and_then(Value::as_int).unwrap_or(0),
                pinned: e.get("pinned").is_some_and(Value::truthy),
                copied: num(e.get("copied")),
                used: num(e.get("used")),
            });
        }
        let top = self.entries.iter().map(|e| e.id + 1).max().unwrap_or(1);
        self.next_id = v
            .get("next_id")
            .and_then(Value::as_int)
            .unwrap_or(1)
            .max(top);
        if let Some(s) = v.str("sort").filter(|s| *s == "used" || *s == "new") {
            self.sort = s.to_string();
        }
    }

    fn save(&self) -> bool {
        let mut out = format!(
            "{{\"version\": 1, \"next_id\": {}, \"sort\": ",
            self.next_id
        );
        quote(&self.sort, &mut out);
        out.push_str(", \"entries\": [");
        for (i, e) in self.entries.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!("{{\"id\": {}, \"text\": ", e.id));
            quote(&e.text, &mut out);
            out.push_str(&format!(
                ", \"uses\": {}, \"pinned\": {}, \"copied\": {}, \"used\": {}}}",
                e.uses,
                e.pinned,
                float(e.copied),
                float(e.used)
            ));
        }
        out.push_str("]}");
        let Some(dir) = self.path.parent() else {
            return false;
        };
        let tmp = dir.join(format!(".bank-{}.tmp", std::process::id()));
        let wrote = (|| -> std::io::Result<()> {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?;
            f.write_all(out.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, &self.path)
        })();
        if wrote.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        wrote.is_ok()
    }

    /// Reads the file afresh under the lock, changes it and writes it.
    fn change<T>(&mut self, f: impl FnOnce(&mut Bank) -> T) -> Option<T> {
        if let Some(dir) = self.path.parent() {
            use std::os::unix::fs::DirBuilderExt;
            let _ = std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir);
        }
        let _lock = Lock::take(&self.path);
        self.load();
        let t = f(self);
        self.save().then_some(t)
    }

    pub fn add(&mut self, text: &str) -> Saved {
        if text.is_empty() {
            return Saved::Failed;
        }
        if text.len() > MAX_ENTRY {
            return Saved::TooLarge;
        }
        let r = self.change(|b| {
            let t = now();
            if let Some(e) = b.entries.iter_mut().find(|e| e.text == text) {
                e.copied = t;
                return Saved::Again;
            }
            let id = b.next_id;
            b.next_id += 1;
            b.entries.push(Entry {
                id,
                text: text.to_string(),
                uses: 0,
                pinned: false,
                copied: t,
                used: 0.0,
            });
            while b.entries.len() > CAP {
                let victim = b
                    .entries
                    .iter()
                    .filter(|e| !e.pinned && e.id != id)
                    .min_by(|a, c| {
                        (a.uses, a.copied.max(a.used))
                            .partial_cmp(&(c.uses, c.copied.max(c.used)))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|e| e.id);
                match victim {
                    Some(v) => b.entries.retain(|e| e.id != v),
                    None => break,
                }
            }
            Saved::New
        });
        r.unwrap_or(Saved::Failed)
    }

    /// Counts a paste, and gives the text.
    pub fn use_entry(&mut self, id: i64) -> Option<String> {
        self.change(|b| {
            let e = b.entries.iter_mut().find(|e| e.id == id)?;
            e.uses += 1;
            e.used = now();
            Some(e.text.clone())
        })
        .flatten()
    }

    pub fn toggle_pin(&mut self, id: i64) {
        self.change(|b| {
            if let Some(e) = b.entries.iter_mut().find(|e| e.id == id) {
                e.pinned = !e.pinned;
            }
        });
    }

    pub fn delete(&mut self, id: i64) {
        self.change(|b| b.entries.retain(|e| e.id != id));
    }

    /// The last saved first, then pinned, then most used, as SpaceTerm
    /// lists them.
    pub fn ordered(&self) -> Vec<&Entry> {
        let mut all: Vec<&Entry> = self.entries.iter().collect();
        let Some(last) = all.iter().copied().max_by(|a, b| {
            a.copied
                .partial_cmp(&b.copied)
                .unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            return all;
        };
        all.retain(|e| e.id != last.id);
        let newest = self.sort == "new";
        all.sort_by(|a, b| {
            let key = |e: &Entry| {
                if newest {
                    (!e.pinned, 0, -e.copied)
                } else {
                    (!e.pinned, -e.uses, -e.copied.max(e.used))
                }
            };
            key(a)
                .partial_cmp(&key(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        all.insert(0, last);
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "gh0st-bank-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&d);
        d.join("bank.json")
    }

    #[test]
    fn reads_what_spaceterm_wrote() {
        let p = scratch();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(
            &p,
            r#"{"version": 1, "next_id": 4, "sort": "used", "entries": [
            {"id": 1, "text": "ls -la", "uses": 5, "pinned": false, "copied": 1700000000.5, "used": 1700000100.0},
            {"id": 3, "text": "sudo reboot\n", "uses": 0, "pinned": true, "copied": 1700000200.25, "used": 0.0}]}"#,
        )
        .unwrap();
        let mut b = Bank::open(p.clone());
        assert_eq!(b.entries.len(), 2);
        assert!(b.entries[1].pinned);
        // Written back and read again, nothing is lost.
        assert_eq!(b.add("echo hi"), Saved::New);
        let again = Bank::open(p.clone());
        assert_eq!(again.entries.len(), 3);
        assert_eq!(again.entries[1].text, "sudo reboot\n");
        assert_eq!(again.entries[2].id, 4);
        let order: Vec<&str> = again.ordered().iter().map(|e| e.text.as_str()).collect();
        assert_eq!(order, ["echo hi", "sudo reboot\n", "ls -la"]);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn saving_twice_keeps_one_and_the_cap_drops_the_least_used() {
        let p = scratch();
        let mut b = Bank::open(p.clone());
        assert_eq!(b.add("a"), Saved::New);
        assert_eq!(b.add("a"), Saved::Again);
        assert_eq!(b.entries.len(), 1);
        let id = b.entries[0].id;
        assert_eq!(b.use_entry(id).as_deref(), Some("a"));
        b.toggle_pin(id);
        for i in 0..CAP + 5 {
            b.add(&format!("x{i}"));
        }
        assert_eq!(b.entries.len(), CAP);
        assert!(b.entries.iter().any(|e| e.text == "a" && e.pinned));
        b.delete(id);
        assert!(!b.entries.iter().any(|e| e.text == "a"));
        assert_eq!(b.add(&"y".repeat(MAX_ENTRY + 1)), Saved::TooLarge);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }

    #[test]
    fn text_survives_quotes_and_control_characters() {
        let p = scratch();
        let mut b = Bank::open(p.clone());
        let odd = "say \"hi\"\\ \t\u{1}é漢";
        b.add(odd);
        assert_eq!(Bank::open(p.clone()).entries[0].text, odd);
        std::fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
}
