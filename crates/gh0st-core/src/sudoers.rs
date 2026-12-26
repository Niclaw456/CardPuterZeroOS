//! The part of sudoers root's helper reads, for an app's own package rules
//! (docs/isolation.md, Root access). A package such as a Cap's ships
//! `%gpio ALL=(root) NOPASSWD: /usr/share/APPLaunch/bin/ITS-BINARY`; an app
//! like Zero Net Mon writes one for its own helper when the user asks it
//! to. The helper lets such a command run unasked, in that app's sandbox
//! only, when the command is a file of the app's own package.
//!
//! The subset is small on purpose. A line that applies to the user and
//! holds anything else (an alias, `!`, a wildcard, a digest, another tag,
//! an include) stands for "unknown", which cancels a match before it, as
//! a `PASSWD` would: what we can't read never runs unasked.

use std::path::Path;

/// The OS's own file, last in the folder: the real sudo always asks the
/// user. Root's helper skips it, or no package rule would ever count.
pub const OURS: &str = "zzzz-gh0st";
pub const DIR: &str = "/etc/sudoers.d";
pub const DPKG_INFO: &str = "/var/lib/dpkg/info";

/// Who asks: the device user, as sudo matches a rule's user list.
#[derive(Clone, Debug)]
pub struct Who {
    pub user: String,
    pub uid: u32,
    pub groups: Vec<String>,
    pub host: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Args {
    /// No arguments in the rule: any.
    Any,
    /// `""`: none.
    None,
    Exact(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cmd {
    /// `ALL`: never unasked here, however it is tagged.
    All,
    Path {
        path: String,
        args: Args,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Cmd {
        nopasswd: bool,
        cmd: Cmd,
    },
    /// May apply to the user, and we can't read it.
    Unknown,
}

fn is_alias_name(w: &str) -> bool {
    w.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && w.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        && w != "ALL"
}

/// Whether a user list takes `who`: Some(true) or Some(false), None when
/// it can't be read.
fn users_take(list: &str, who: &Who) -> Option<bool> {
    let mut any = false;
    for u in list.split(',').map(str::trim) {
        if u.is_empty() || u.starts_with('!') || u.contains(['"', '\\', '*', '?', '[']) {
            return None;
        }
        let hit = if u == "ALL" {
            true
        } else if let Some(g) = u.strip_prefix('%') {
            if g.starts_with(':') || g.starts_with('#') {
                return None;
            }
            who.groups.iter().any(|x| x == g)
        } else if let Some(id) = u.strip_prefix('#') {
            id.parse::<u32>().ok()? == who.uid
        } else if is_alias_name(u) {
            return None;
        } else {
            u == who.user
        };
        any |= hit;
    }
    Some(any)
}

fn hosts_take(list: &str, who: &Who) -> Option<bool> {
    let mut any = false;
    for h in list.split(',').map(str::trim) {
        if h.is_empty() || h.starts_with('!') || is_alias_name(h) || h.contains(['*', '?', '[']) {
            return None;
        }
        any |= h == "ALL" || h == who.host;
    }
    Some(any)
}

/// Whether a runas spec, `(users[:groups])` or none, takes root.
fn runas_root(spec: Option<&str>) -> Option<bool> {
    let Some(spec) = spec else {
        return Some(true);
    };
    let (users, groups) = match spec.split_once(':') {
        Some((u, g)) => (u.trim(), Some(g.trim())),
        None => (spec.trim(), None),
    };
    let ok = |w: &str| matches!(w, "root" | "ALL" | "#0");
    if let Some(g) = groups
        && !g.is_empty()
        && !g.split(',').map(str::trim).any(ok)
    {
        // A group only: no user, so not root's commands.
        return Some(false);
    }
    if users.is_empty() {
        return None;
    }
    for u in users.split(',').map(str::trim) {
        if u.starts_with('!') || is_alias_name(u) {
            return None;
        }
        if ok(u) {
            return Some(true);
        }
    }
    Some(false)
}

/// One command of a rule, tags already taken off.
fn command(c: &str) -> Option<Cmd> {
    let c = c.trim();
    if c == "ALL" {
        return Some(Cmd::All);
    }
    if !c.starts_with('/') || c.contains(['*', '?', '[', '\\', '!']) {
        return None;
    }
    let mut words = c.split_whitespace();
    let path = words.next()?.to_string();
    if path.ends_with('/') {
        // A folder: any command in it.
        return None;
    }
    let rest: Vec<&str> = words.collect();
    let args = match rest.as_slice() {
        [] => Args::Any,
        ["\"\""] => Args::None,
        r if r.iter().any(|w| w.contains('"')) => return None,
        r => Args::Exact(r.iter().map(|w| w.to_string()).collect()),
    };
    Some(Cmd::Path { path, args })
}

/// The commands of one user spec's right side, each with its tag.
fn commands(right: &str) -> Option<Vec<Entry>> {
    let mut out = Vec::new();
    let mut nopasswd = false;
    for part in right.split(',') {
        let mut p = part.trim();
        while let Some((tag, rest)) = p.split_once(':') {
            match tag.trim() {
                "NOPASSWD" => nopasswd = true,
                "PASSWD" => nopasswd = false,
                t if t.chars().all(|c| c.is_ascii_uppercase() || c == '_') && !t.is_empty() => {
                    return None;
                }
                // A colon in the command, not a tag.
                _ => break,
            }
            p = rest.trim_start();
        }
        out.push(Entry::Cmd {
            nopasswd,
            cmd: command(p)?,
        });
    }
    Some(out)
}

/// Joins continued lines and drops comments.
fn lines(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for raw in text.lines() {
        if let Some(head) = raw.strip_suffix('\\') {
            cur.push_str(head);
            cur.push(' ');
            continue;
        }
        cur.push_str(raw);
        let line = std::mem::take(&mut cur);
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with("#include") || t.starts_with("@include") {
            out.push(t.to_string());
            continue;
        }
        // `#1000` is a user; any other `#` starts a comment.
        let mut keep = String::new();
        let mut prev_space = true;
        let chars: Vec<char> = t.chars().collect();
        for (i, &c) in chars.iter().enumerate() {
            if c == '#' && prev_space && !chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()) {
                break;
            }
            prev_space = c.is_whitespace();
            keep.push(c);
        }
        let keep = keep.trim();
        if !keep.is_empty() {
            out.push(keep.to_string());
        }
    }
    out
}

/// What one file says about `who`, in order.
pub fn entries(text: &str, who: &Who) -> Vec<Entry> {
    let mut out = Vec::new();
    for line in lines(text) {
        let first = line.split_whitespace().next().unwrap_or_default();
        if first.starts_with("Defaults") {
            continue;
        }
        if matches!(
            first,
            "Cmnd_Alias" | "Cmd_Alias" | "User_Alias" | "Host_Alias" | "Runas_Alias"
        ) {
            continue;
        }
        if line.starts_with("#include") || line.starts_with("@include") {
            out.push(Entry::Unknown);
            continue;
        }
        let Some((left, right)) = line.split_once('=') else {
            out.push(Entry::Unknown);
            continue;
        };
        if right.contains('=') {
            // Several host specs on one line.
            out.push(Entry::Unknown);
            continue;
        }
        let mut lw = left.split_whitespace();
        let (Some(users), Some(hosts), None) = (lw.next(), lw.next(), lw.next()) else {
            out.push(Entry::Unknown);
            continue;
        };
        let users_ok = users_take(users, who);
        if users_ok == Some(false) {
            continue;
        }
        let right = right.trim();
        let (runas, cmds) = match right.strip_prefix('(') {
            Some(r) => match r.split_once(')') {
                Some((spec, rest)) => (Some(spec), rest),
                None => {
                    out.push(Entry::Unknown);
                    continue;
                }
            },
            None => (None, right),
        };
        let read = (|| {
            if !users_ok? || !hosts_take(hosts, who)? || !runas_root(runas)? {
                return Some(Vec::new());
            }
            commands(cmds)
        })();
        match read {
            Some(v) => out.extend(v),
            None => out.push(Entry::Unknown),
        }
    }
    out
}

fn takes(cmd: &Cmd, path: &str, args: &[String]) -> bool {
    match cmd {
        Cmd::All => true,
        Cmd::Path { path: p, args: a } => {
            p == path
                && match a {
                    Args::Any => true,
                    Args::None => args.is_empty(),
                    Args::Exact(want) => want == args,
                }
        }
    }
}

/// Whether the last entry that matches `path` with `args` lets it run
/// unasked, as sudo takes the last match. `ALL` never does,
/// and an entry we can't read cancels what came before it.
pub fn unasked(entries: &[Entry], path: &str, args: &[String]) -> bool {
    let mut ok = false;
    for e in entries {
        match e {
            Entry::Unknown => ok = false,
            Entry::Cmd { nopasswd, cmd } if takes(cmd, path, args) => {
                ok = *nopasswd && matches!(cmd, Cmd::Path { .. });
            }
            Entry::Cmd { .. } => {}
        }
    }
    ok
}

/// The files of the folder sudo reads, in its order: names with a `.` or
/// ending in `~` are skipped, as sudo skips them, and so is ours.
pub fn files(dir: &Path) -> Vec<std::path::PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<_> = rd
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| !n.contains('.') && !n.ends_with('~') && n != OURS)
        })
        .map(|e| e.path())
        .collect();
    v.sort();
    v
}

/// The package whose dpkg list holds `path`, from `info` (one scan).
pub fn package_of(info: &Path, path: &str) -> Option<String> {
    let rd = std::fs::read_dir(info).ok()?;
    for e in rd.flatten() {
        let name = e.file_name();
        let Some(pkg) = name.to_str().and_then(|n| n.strip_suffix(".list")) else {
            continue;
        };
        let Ok(text) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        if text.lines().any(|l| l == path) {
            // `name:arch` is the package's name too.
            return Some(pkg.split(':').next().unwrap_or(pkg).to_string());
        }
    }
    None
}

/// Whether package `pkg`'s list in `info` holds `path`.
pub fn package_has(info: &Path, pkg: &str, path: &str) -> bool {
    let Ok(rd) = std::fs::read_dir(info) else {
        return false;
    };
    rd.flatten().any(|e| {
        let name = e.file_name();
        let Some(n) = name.to_str().and_then(|n| n.strip_suffix(".list")) else {
            return false;
        };
        n.split(':').next() == Some(pkg)
            && std::fs::read_to_string(e.path()).is_ok_and(|t| t.lines().any(|l| l == path))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who() -> Who {
        Who {
            user: "pi".into(),
            uid: 1000,
            groups: vec!["pi".into(), "sudo".into(), "gpio".into()],
            host: "cardputer".into(),
        }
    }

    const NFC: &str = "/usr/share/APPLaunch/bin/M5CardputerZero-Cap-CC1101-NFC";

    fn ok(text: &str, path: &str, args: &[&str]) -> bool {
        let a: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        unasked(&entries(text, &who()), path, &a)
    }

    #[test]
    fn a_caps_rule_lets_its_binary_run() {
        let t = format!("%gpio ALL=(root) NOPASSWD: {NFC}\n");
        assert!(ok(&t, NFC, &[]));
        assert!(ok(&t, NFC, &["-x"]), "no args in the rule: any");
        assert!(!ok(&t, "/usr/bin/id", &[]));
        let t = format!("%gpio ALL=(ALL:ALL) NOPASSWD:{NFC}\n");
        assert!(ok(&t, NFC, &[]));
        let t = format!("%video ALL=(root) NOPASSWD: {NFC}\n");
        assert!(!ok(&t, NFC, &[]), "a group the user isn't in");
    }

    #[test]
    fn an_apps_own_helper_rule_reads_too() {
        let t = "pi ALL=(root) NOPASSWD: /usr/bin/zero-net-mon-wifiscan\n";
        assert!(ok(t, "/usr/bin/zero-net-mon-wifiscan", &["scan", "wlan1"]));
        let t = "#1000 cardputer = NOPASSWD: /usr/bin/w scan, /usr/bin/w stop\n";
        assert!(ok(t, "/usr/bin/w", &["scan"]));
        assert!(!ok(t, "/usr/bin/w", &["rm"]), "args as written");
        let t = "pi ALL = NOPASSWD: /usr/bin/w \"\"\n";
        assert!(ok(t, "/usr/bin/w", &[]));
        assert!(!ok(t, "/usr/bin/w", &["x"]));
        let t = "pi ALL=(root) NOPASSWD: /a, \\\n  /usr/bin/b # the second\n";
        assert!(ok(t, "/usr/bin/b", &[]), "a continued line, a comment");
    }

    #[test]
    fn tags_carry_and_the_last_match_wins() {
        let t = "pi ALL=(root) NOPASSWD: /a, PASSWD: /b, /c\n";
        assert!(ok(t, "/a", &[]));
        assert!(!ok(t, "/b", &[]));
        assert!(!ok(t, "/c", &[]), "PASSWD carries on");
        let t = "pi ALL=(root) NOPASSWD: /a\npi ALL=(root) PASSWD: /a\n";
        assert!(!ok(t, "/a", &[]));
        let t = "pi ALL=(root) NOPASSWD: /a\n%sudo ALL=(ALL:ALL) ALL\n";
        assert!(!ok(t, "/a", &[]), "a later ALL asks");
    }

    #[test]
    fn what_cant_be_read_never_runs_unasked() {
        for t in [
            "pi ALL=(root) NOPASSWD: ALL\n",
            "pi ALL=(root) NOPASSWD: /usr/bin/*\n",
            "pi ALL=(root) NOPASSWD: /usr/bin/\n",
            "pi ALL=(root) NOPASSWD: sha256:abc /a\n",
            "pi ALL=(root) NOPASSWD: !/a\n",
            "pi ALL=(root) NOPASSWD: /a x*\n",
            "pi ALL=(root) NOPASSWD:SETENV: /a\n",
            "pi ALL=(www-data) NOPASSWD: /a\n",
            "pi ALL=(:gpio) NOPASSWD: /a\n",
            "pi otherhost=(root) NOPASSWD: /a\n",
            "pi ALL=(root) NOPASSWD: a\n",
        ] {
            assert!(!ok(t, "/a", &[]), "{t}");
        }
        // Read nothing for us, then something we can't read: the match
        // before it goes.
        for later in [
            "APPS ALL=(root) PASSWD: /a\n",
            "pi ALL=(OPS) PASSWD: /a\n",
            "@includedir /x\n",
            "pi ALL=/a : other=/b\n",
        ] {
            let t = format!("pi ALL=(root) NOPASSWD: /a\n{later}");
            assert!(!ok(&t, "/a", &[]), "{later}");
        }
        let t = "Defaults env_keep += \"http_proxy\"\nCmnd_Alias X = /b\n\
                 # a comment\npi ALL=(root) NOPASSWD: /a\n";
        assert!(
            ok(t, "/a", &[]),
            "defaults, aliases defined and comments pass"
        );
        let t = "bob ALL=(root) ALL\npi ALL=(root) NOPASSWD: /a\n";
        assert!(ok(t, "/a", &[]), "another user's line is no concern");
    }

    #[test]
    fn files_come_in_sudos_order_without_ours() {
        let d = std::env::temp_dir().join(format!("gh0st-sudoers-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["b", "a", "c.bak", "d~", OURS] {
            std::fs::write(d.join(n), "").unwrap();
        }
        let names: Vec<String> = files(&d)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a", "b"]);
        let info = d.join("info");
        std::fs::create_dir_all(&info).unwrap();
        std::fs::write(
            info.join("cap-nfc:arm64.list"),
            format!(
                "/.\n/etc/sudoers.d/cap\n{NFC}\n/usr/share/APPLaunch/applications/nfc.desktop\n"
            ),
        )
        .unwrap();
        std::fs::write(info.join("other.list"), "/usr/bin/x\n").unwrap();
        assert_eq!(
            package_of(&info, "/usr/share/APPLaunch/applications/nfc.desktop").as_deref(),
            Some("cap-nfc")
        );
        assert!(package_has(&info, "cap-nfc", NFC));
        assert!(!package_has(&info, "cap-nfc", "/usr/bin/x"));
        assert_eq!(package_of(&info, "/nope"), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
