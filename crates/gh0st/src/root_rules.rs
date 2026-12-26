//! A package's own NOPASSWD rules, for its app's sandboxed run
//! (`gh0st_core::sudoers`, docs/isolation.md). A command runs unasked when
//! the last rule for it in `/etc/sudoers.d` says NOPASSWD, the rule's file
//! is root's alone, and the command is a file of the package that installed
//! the app, root's, in folders only root can write. Anything else asks.
#![cfg_attr(not(target_os = "linux"), allow(dead_code, unused_imports))]

use std::os::fd::{FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use gh0st_core::root::{Request, SECURE_PATH};
use gh0st_core::sudoers;

/// The command a rule let run: the file, as the app's mount namespace
/// shows it, which the run checks again before it starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unasked {
    pub path: PathBuf,
    pub dev: u64,
    pub ino: u64,
}

/// Whether the file at `p` and every folder above it are root's and no one
/// else's to write.
pub fn root_only(p: &Path) -> bool {
    let mut cur = Some(p);
    while let Some(c) = cur {
        match std::fs::symlink_metadata(c) {
            Ok(m) if m.uid() == 0 && m.mode() & 0o022 == 0 && !m.file_type().is_symlink() => {}
            _ => return false,
        }
        cur = c.parent();
    }
    true
}

/// `argv0` found the way sudo finds it: a path as given (from `cwd` if
/// relative), a bare name on `secure_path`. Canonical, in the namespace the
/// caller is in.
pub fn resolve(argv0: &[u8], cwd: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::OsStr::from_bytes(argv0);
    let found = if argv0.contains(&b'/') {
        Path::new(std::ffi::OsStr::from_bytes(cwd)).join(name)
    } else {
        SECURE_PATH
            .split(':')
            .map(|d| Path::new(d).join(name))
            .find(|p| p.is_file())?
    };
    let real = std::fs::canonicalize(found).ok()?;
    real.is_file().then_some(real)
}

/// The device user as sudo matches them.
fn who(uid: u32) -> Option<sudoers::Who> {
    let user = gh0st_core::password::user_name(uid)?;
    // SAFETY: getpwuid returns NULL or static storage, read at once.
    let gid = unsafe {
        let pw = libc::getpwuid(uid);
        if pw.is_null() {
            return None;
        }
        (*pw).pw_gid
    };
    let groups = groups_of(
        &std::fs::read_to_string("/etc/group").unwrap_or_default(),
        &user,
        gid,
    );
    let mut host = [0u8; 256];
    // SAFETY: gethostname writes at most the buffer's length.
    unsafe { libc::gethostname(host.as_mut_ptr().cast(), host.len()) };
    let end = host.iter().position(|&b| b == 0).unwrap_or(host.len());
    Some(sudoers::Who {
        user,
        uid,
        groups,
        host: String::from_utf8_lossy(&host[..end]).into_owned(),
    })
}

/// The groups `user` is in, from `/etc/group`: the primary by its id, the
/// others by their member lists.
fn groups_of(text: &str, user: &str, gid: u32) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let mut f = l.split(':');
            let name = f.next()?;
            let _ = f.next()?;
            let id: u32 = f.next()?.parse().ok()?;
            let members = f.next().unwrap_or_default();
            (id == gid || members.split(',').any(|m| m == user)).then(|| name.to_string())
        })
        .collect()
}

/// Every rule `who` falls under, in sudo's order, from files root alone can
/// write. A file anyone else can write counts for nothing.
fn entries(dir: &Path, who: &sudoers::Who) -> Vec<sudoers::Entry> {
    let mut out = Vec::new();
    for f in sudoers::files(dir) {
        let Ok(m) = std::fs::symlink_metadata(&f) else {
            continue;
        };
        if !m.is_file() || m.uid() != 0 || m.mode() & 0o022 != 0 {
            continue;
        }
        if let Ok(t) = std::fs::read_to_string(&f) {
            out.extend(sudoers::entries(&t, who));
        }
    }
    // A rule's path as the file it names, so /bin/x and /usr/bin/x match.
    for e in &mut out {
        if let sudoers::Entry::Cmd {
            cmd: sudoers::Cmd::Path { path, .. },
            ..
        } = e
            && let Ok(real) = std::fs::canonicalize(&*path)
            && let Some(s) = real.to_str()
        {
            *path = s.to_string();
        }
    }
    out
}

/// The decision, apart from the system: `found` is the command as the
/// app's namespace resolved it, `owner` the package of the app.
fn decide(
    entries: &[sudoers::Entry],
    found: &Path,
    args: &[String],
    owned: &dyn Fn(&str) -> bool,
) -> bool {
    let Some(p) = found.to_str() else {
        return false;
    };
    sudoers::unasked(entries, p, args) && owned(p)
}

/// Whether app `stem`'s command `req` runs unasked under its own package's
/// rule. `caller` is a pidfd of the asking process, in the app's sandbox.
pub fn unasked(stem: &str, req: &Request, caller: RawFd, uid: u32) -> Option<Unasked> {
    let (path, dev, ino) = probe(caller, &req.argv[0], &req.cwd)?;
    if !root_only(&path) {
        return None;
    }
    let who = who(uid)?;
    let entries = entries(Path::new(sudoers::DIR), &who);
    let args: Vec<String> = req.argv[1..]
        .iter()
        .map(|a| String::from_utf8_lossy(a).into_owned())
        .collect();
    let desktop = gh0st_core::apps::Dirs::default()
        .stock
        .join(format!("{stem}.desktop"));
    let info = Path::new(sudoers::DPKG_INFO);
    let owned = |p: &str| {
        let Some(pkg) = desktop.to_str().and_then(|d| sudoers::package_of(info, d)) else {
            return false;
        };
        sudoers::package_has(info, &pkg, p)
            // A merged /usr: the list may name the file by its old path.
            || p.strip_prefix("/usr").is_some_and(|old| sudoers::package_has(info, &pkg, old))
    };
    decide(&entries, &path, &args, &owned).then_some(Unasked { path, dev, ino })
}

/// The command's file as the app's mount namespace shows it, with its
/// device and inode, from a child that enters that namespace.
#[cfg(target_os = "linux")]
fn probe(caller: RawFd, argv0: &[u8], cwd: &[u8]) -> Option<(PathBuf, u64, u64)> {
    use std::io::{Read, Write};
    use std::os::unix::ffi::OsStrExt;
    let mut p = [0; 2];
    // SAFETY: a two-int array for pipe2.
    if unsafe { libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    // SAFETY: both ends are fresh and ours.
    let (rd, wr) = unsafe { (OwnedFd::from_raw_fd(p[0]), OwnedFd::from_raw_fd(p[1])) };
    // SAFETY: fork in a single-threaded process.
    let child = unsafe { libc::fork() };
    if child < 0 {
        return None;
    }
    if child == 0 {
        drop(rd);
        // SAFETY: setns on a pidfd we hold; the child only stats and writes.
        if unsafe { libc::setns(caller, libc::CLONE_NEWNS) } != 0 {
            std::process::exit(1);
        }
        let mut out = Vec::new();
        if let Some(path) = resolve(argv0, cwd)
            && root_only(&path)
            && let Ok(m) = std::fs::metadata(&path)
        {
            out.extend_from_slice(format!("{} {} ", m.dev(), m.ino()).as_bytes());
            out.extend_from_slice(path.as_os_str().as_bytes());
        }
        let mut w = std::fs::File::from(wr);
        let _ = w.write_all(&out);
        std::process::exit(0);
    }
    drop(wr);
    let mut buf = Vec::new();
    let _ = std::fs::File::from(rd).take(8192).read_to_end(&mut buf);
    let mut st = 0;
    // SAFETY: waitpid on our own child.
    unsafe { libc::waitpid(child, &mut st, 0) };
    let mut f = buf.splitn(3, |&b| b == b' ');
    let dev = std::str::from_utf8(f.next()?).ok()?.parse().ok()?;
    let ino = std::str::from_utf8(f.next()?).ok()?.parse().ok()?;
    let path = PathBuf::from(std::ffi::OsStr::from_bytes(f.next()?));
    Some((path, dev, ino))
}

#[cfg(not(target_os = "linux"))]
fn probe(_: RawFd, _: &[u8], _: &[u8]) -> Option<(PathBuf, u64, u64)> {
    None
}

/// In the run's child, after it entered the app's namespaces: the file a
/// rule let run is still the one the probe saw.
pub fn still(u: &Unasked) -> bool {
    std::fs::metadata(&u.path).is_ok_and(|m| m.dev() == u.dev && m.ino() == u.ino)
        && root_only(&u.path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NFC: &str = "/usr/share/APPLaunch/bin/M5CardputerZero-Cap-CC1101-NFC";

    fn who() -> sudoers::Who {
        sudoers::Who {
            user: "pi".into(),
            uid: 1000,
            groups: vec!["gpio".into()],
            host: "x".into(),
        }
    }

    #[test]
    fn a_rule_counts_only_for_its_own_packages_file() {
        let e = sudoers::entries(&format!("%gpio ALL=(root) NOPASSWD: {NFC}\n"), &who());
        let mine = |p: &str| p == NFC;
        assert!(decide(&e, Path::new(NFC), &[], &mine));
        assert!(
            !decide(&e, Path::new(NFC), &[], &|_| false),
            "another package's file asks"
        );
        let e = sudoers::entries("pi ALL=(root) NOPASSWD: /usr/bin/python3\n", &who());
        assert!(
            !decide(&e, Path::new("/usr/bin/python3"), &[], &mine),
            "an interpreter of another package asks"
        );
        let e = sudoers::entries("pi ALL=(root) NOPASSWD: ALL\n", &who());
        assert!(!decide(&e, Path::new(NFC), &[], &mine), "ALL asks");
    }

    #[test]
    fn groups_come_by_id_and_by_member_list() {
        let t = "root:x:0:\npi:x:1000:\ngpio:x:989:pi,bob\nvideo:x:44:bob\nsudo:x:27:pi\n";
        assert_eq!(groups_of(t, "pi", 1000), ["pi", "gpio", "sudo"]);
    }

    #[test]
    fn a_command_resolves_on_secure_path_or_as_given() {
        let sh = resolve(b"sh", b"/").expect("sh on secure_path");
        assert!(sh.is_absolute());
        assert_eq!(resolve(b"./nope-not-here", b"/"), None);
        assert_eq!(resolve(b"no-such-command-gh0st", b"/"), None);
    }

    #[test]
    fn only_root_writes_up_the_tree() {
        // The test's own temp folder is not root's.
        let d = std::env::temp_dir().join(format!("gh0st-rules-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("x");
        std::fs::write(&f, "").unwrap();
        // SAFETY: getuid has no failure mode.
        if unsafe { libc::getuid() } != 0 {
            assert!(!root_only(&f));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
