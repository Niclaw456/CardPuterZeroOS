//! `gh0st-helper deb-install` and its engine, `gh0st deb job`.
//!
//! An app outside its sandbox asks to install a .deb from the user's own
//! folders. The helper (root, after the user's password) opens the file as
//! the user, copies it into root's cache, checks it is a Debian package for
//! this device, writes the job and starts `gh0st-deb.service`. The unit is
//! the engine: its own cgroup, so a package that restarts the shell never
//! cuts dpkg off. Its log and exit code land in `/run/gh0st-deb`, which any
//! app may read. Guide: `zerospace/docs/DEB_INSTALL.md`.

use gh0st_core::update;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const RUN_DIR: &str = "/run/gh0st-deb";
pub const CACHE_DIR: &str = "/var/cache/gh0st/deb";
/// The first line of a job file.
const MAGIC: &str = "gh0st-deb 1";
/// Bigger than this is not an app for a 512 MB device.
const MAX_DEB: u64 = 512 << 20;
const MAX_PATH: usize = 4096;
/// The engine takes a job within seconds. One older than this never will be
/// (the unit failed to start), and must not block every install after it.
const STALE: Duration = Duration::from_secs(120);
const PATH: &str = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// Where the engine keeps its files. Tests pass their own.
#[derive(Clone, Debug)]
pub struct Dirs {
    pub run: PathBuf,
    pub cache: PathBuf,
}

impl Dirs {
    /// The system's folders, or `$GH0ST_DEB_RUN` and `$GH0ST_DEB_CACHE`.
    pub fn system() -> Dirs {
        let get = |var: &str, default: &str| {
            std::env::var_os(var)
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(default))
        };
        Dirs {
            run: get("GH0ST_DEB_RUN", RUN_DIR),
            cache: get("GH0ST_DEB_CACHE", CACHE_DIR),
        }
    }

    pub fn job(&self) -> PathBuf {
        self.run.join("job")
    }

    pub fn log(&self) -> PathBuf {
        self.run.join("log")
    }

    /// Exists once the job is over, holding its exit code.
    pub fn rc(&self) -> PathBuf {
        self.run.join("rc")
    }

    /// Locked while the engine runs.
    pub fn busy(&self) -> PathBuf {
        self.run.join("busy")
    }

    pub fn deb(&self) -> PathBuf {
        self.cache.join("pkg.deb")
    }
}

/// The device user the job runs for: package scripts read `$SUDO_USER`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct User {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
}

/// What `dpkg-deb` says the file is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub package: String,
    pub version: String,
    pub arch: String,
}

/// The job file: what to install, for whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub update: bool,
    pub user: User,
    pub package: String,
    pub version: String,
}

impl Job {
    pub fn text(&self) -> String {
        format!(
            "{MAGIC}\nupdate {}\nuser {}\nuid {}\ngid {}\npackage {}\nversion {}\n",
            u8::from(self.update),
            self.user.name,
            self.user.uid,
            self.user.gid,
            self.package,
            self.version
        )
    }

    pub fn parse(text: &str) -> Option<Job> {
        let mut lines = text.lines();
        if lines.next()? != MAGIC {
            return None;
        }
        let (mut update, mut name, mut uid, mut gid, mut package, mut version) =
            (None, None, None, None, None, None);
        for line in lines {
            let (k, v) = line.split_once(' ')?;
            match k {
                "update" => update = Some(v == "1"),
                "user" => name = Some(v.to_string()),
                "uid" => uid = v.parse().ok(),
                "gid" => gid = v.parse().ok(),
                "package" => package = Some(v.to_string()),
                "version" => version = Some(v.to_string()),
                _ => return None,
            }
        }
        let job = Job {
            update: update?,
            user: User {
                name: name?,
                uid: uid?,
                gid: gid?,
            },
            package: package?,
            version: version?,
        };
        (valid_package(&job.package) && valid_version(&job.version) && valid_user(&job.user.name))
            .then_some(job)
    }
}

/// An absolute path to a `.deb`, with no control characters.
pub fn valid_path(p: &str) -> bool {
    let n = p.len();
    p.starts_with('/')
        && n > 5
        && n <= MAX_PATH
        && p[n - 4..].eq_ignore_ascii_case(".deb")
        && !p.chars().any(char::is_control)
}

/// Debian's rule for a package name: lower case, digits, `+ - .`, two or
/// more characters, starting with a letter or digit.
pub fn valid_package(p: &str) -> bool {
    let b = p.as_bytes();
    (2..=100).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || b"+-.".contains(c))
}

/// Debian's characters for a version, and a sane length.
pub fn valid_version(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 100
        && v.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+~:-".contains(&c))
}

fn valid_user(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 32
        && n.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
}

/// Reads `dpkg-deb -f FILE Package Version Architecture`.
pub fn parse_fields(out: &str) -> Option<Meta> {
    let (mut package, mut version, mut arch) = (None, None, None);
    for line in out.lines() {
        if let Some(v) = line.strip_prefix("Package:") {
            package = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("Version:") {
            version = Some(v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("Architecture:") {
            arch = Some(v.trim().to_string());
        }
    }
    let m = Meta {
        package: package?,
        version: version?,
        arch: arch?,
    };
    (valid_package(&m.package) && valid_version(&m.version)).then_some(m)
}

/// Copies at most `cap` bytes into `dest`, readable by all, through a
/// hidden file and a rename. Returns the size.
fn copy_limited(mut src: impl Read, dest: &Path, cap: u64) -> Result<u64, String> {
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("deb");
    let part = dest.with_file_name(format!(".{name}.part"));
    let fail = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::StorageFull => "no space left on the card".to_string(),
        _ => format!("{}: {e}", part.display()),
    };
    let _ = std::fs::remove_file(&part);
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(&part)
        .map_err(fail)?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    let r: Result<(), String> = loop {
        let n = match src.read(&mut buf) {
            Ok(0) => break Ok(()),
            Ok(n) => n,
            Err(e) => break Err(format!("read: {e}")),
        };
        total += n as u64;
        if total > cap {
            break Err("that file is too big".into());
        }
        if let Err(e) = out.write_all(&buf[..n]) {
            break Err(fail(e));
        }
    };
    let r = r.and_then(|()| out.sync_all().map_err(fail));
    drop(out);
    match r {
        Ok(()) => std::fs::rename(&part, dest).map(|()| total).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", dest.display())
        }),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// The device's package architecture, `arm64` on the CardputerZero.
fn native_arch() -> Result<String, String> {
    let out = Command::new("dpkg")
        .arg("--print-architecture")
        .env_clear()
        .env("PATH", PATH)
        .output()
        .map_err(|e| format!("dpkg: {e}"))?;
    let a = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && !a.is_empty() {
        Ok(a)
    } else {
        Err("dpkg could not say the device's architecture".into())
    }
}

/// Whether a package of this architecture installs here.
pub fn arch_fits(pkg: &str, native: &str) -> bool {
    pkg == "all" || pkg == native
}

/// Reads the deb's own control data.
fn inspect(deb: &Path) -> Result<Meta, String> {
    let mut head = [0u8; 8];
    File::open(deb)
        .and_then(|mut f| f.read_exact(&mut head))
        .map_err(|e| format!("{}: {e}", deb.display()))?;
    if &head != b"!<arch>\n" {
        return Err("that is not a Debian package".into());
    }
    let out = Command::new("dpkg-deb")
        .args(["-f"])
        .arg(deb)
        .args(["Package", "Version", "Architecture"])
        .env_clear()
        .env("PATH", PATH)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| format!("dpkg-deb: {e}"))?;
    if !out.status.success() {
        return Err("that is not a Debian package".into());
    }
    parse_fields(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "the package's name or version is not valid".into())
}

/// Whether a job waits for the engine. A stale one is removed.
fn queued(dirs: &Dirs) -> bool {
    match std::fs::metadata(dirs.job()).and_then(|m| m.modified()) {
        Ok(t) if t.elapsed().is_ok_and(|age| age >= STALE) => {
            let _ = std::fs::remove_file(dirs.job());
            false
        }
        Ok(_) => true,
        Err(_) => false,
    }
}

/// Copies `src` into root's cache, checks it, and writes the job. The
/// caller starts the unit. Cleans up after itself on any error.
pub fn stage(
    dirs: &Dirs,
    src: File,
    user: &User,
    update: bool,
    native: &str,
) -> Result<Meta, String> {
    let meta = src.metadata().map_err(|e| format!("stat: {e}"))?;
    if !meta.is_file() {
        return Err("that is not a file".into());
    }
    if meta.len() > MAX_DEB {
        return Err("that file is too big".into());
    }
    if update::engine_running() || update::engine_running_at(&dirs.busy()) || queued(dirs) {
        return Err("an install is running".into());
    }
    for d in [&dirs.run, &dirs.cache] {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let deb = dirs.deb();
    let _ = std::fs::remove_file(&deb);
    let r = copy_limited(src, &deb, MAX_DEB).and_then(|_| {
        let m = inspect(&deb)?;
        if !arch_fits(&m.arch, native) {
            return Err(format!(
                "that package is for {}, this device is {native}",
                m.arch
            ));
        }
        let job = Job {
            update,
            user: user.clone(),
            package: m.package.clone(),
            version: m.version.clone(),
        };
        update::write_atomic(&dirs.job(), &job.text())
            .map_err(|e| format!("{}: {e}", dirs.job().display()))?;
        Ok(m)
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&deb);
    }
    r
}

/// Opens `path` with the user's own rights, so root never reads what the
/// user may not. The helper is single-threaded, which `seteuid` needs.
fn open_as(user: &User, path: &str) -> Result<File, String> {
    let name = CString::new(user.name.as_str()).map_err(|_| "bad user name")?;
    // SAFETY: plain credential syscalls in a single-threaded process. The
    // order matters: groups need root, and the user id goes last.
    let dropped = unsafe {
        libc::initgroups(name.as_ptr(), user.gid as _) == 0
            && libc::setegid(user.gid) == 0
            && libc::seteuid(user.uid) == 0
    };
    let opened = if dropped {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOCTTY)
            .open(path)
            .map_err(|e| format!("{path}: {e}"))
    } else {
        Err("could not act as the user".to_string())
    };
    // SAFETY: back to root, in the reverse order. A helper that stays half
    // way is no helper: stop it.
    let back = unsafe {
        libc::seteuid(0) == 0 && libc::setegid(0) == 0 && libc::setgroups(1, [0].as_ptr()) == 0
    };
    if !back {
        eprintln!("gh0st-helper: could not return to root");
        std::process::abort();
    }
    opened
}

/// `gh0st-helper deb-install`: stage the file as the user, start the unit.
pub fn intake(caller: u32, name: &str, path: &str, update: bool) -> Result<(), String> {
    if !valid_path(path) {
        return Err("give the full path of a .deb file".into());
    }
    let (uid, gid, _) = crate::helper::passwd(name).ok_or("no such user")?;
    if uid != caller {
        return Err("the caller is not the device user".into());
    }
    let user = User {
        name: name.to_string(),
        uid,
        gid,
    };
    let dirs = Dirs::system();
    let src = open_as(&user, path)?;
    stage(&dirs, src, &user, update, &native_arch()?)?;
    let started = Command::new("systemctl")
        .args(["start", "--no-block", "gh0st-deb.service"])
        .status();
    if !matches!(started, Ok(s) if s.success()) {
        let _ = std::fs::remove_file(dirs.job());
        let _ = std::fs::remove_file(dirs.deb());
        return Err("systemctl could not start the install".into());
    }
    Ok(())
}

/// `gh0st deb job`, run by `gh0st-deb.service`.
pub fn main(args: &[String]) -> i32 {
    match args {
        [a] if a == "job" => job(&Dirs::system()),
        _ => {
            eprintln!("usage: gh0st deb job");
            2
        }
    }
}

/// Holds the busy lock until dropped.
fn lock_busy(path: &Path) -> Option<File> {
    use std::os::fd::AsRawFd;
    let f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o644)
        .open(path)
        .ok()?;
    // SAFETY: flock on a descriptor this function owns.
    (unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0).then_some(f)
}

fn job(dirs: &Dirs) -> i32 {
    let path = std::env::var("GH0ST_DEB_PATH").unwrap_or_else(|_| PATH.into());
    job_with(dirs, &path)
}

fn job_with(dirs: &Dirs, path: &str) -> i32 {
    if std::fs::create_dir_all(&dirs.run).is_err() {
        eprintln!("gh0st deb: {}: no folder", dirs.run.display());
        return 1;
    }
    let Some(_lock) = lock_busy(&dirs.busy()) else {
        eprintln!("gh0st deb: another install is running");
        return 1;
    };
    let text = std::fs::read_to_string(dirs.job()).unwrap_or_default();
    // Taken, so a job never runs twice.
    let _ = std::fs::remove_file(dirs.job());
    let Some(job) = Job::parse(&text) else {
        eprintln!("gh0st deb: no job");
        return 1;
    };
    let _ = std::fs::remove_file(dirs.rc());
    let log = match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o644)
        .open(dirs.log())
    {
        Ok(f) => f,
        Err(e) => {
            eprintln!("gh0st deb: {}: {e}", dirs.log().display());
            return 1;
        }
    };
    let rc = run_steps(dirs, &job, &log, path);
    let _ = std::fs::remove_file(dirs.deb());
    let _ = update::write_atomic(&dirs.rc(), &format!("{rc}\n"));
    rc
}

/// What a package's setup scripts see, as under `sudo apt install`: many
/// read `$SUDO_USER` to find the person who asked.
fn envs(job: &Job, path: &str) -> Vec<(String, String)> {
    let kv = |k: &str, v: &str| (k.to_string(), v.to_string());
    vec![
        kv("PATH", path),
        kv("HOME", "/root"),
        kv("USER", "root"),
        kv("LOGNAME", "root"),
        kv("SHELL", "/bin/sh"),
        kv("LANG", "C.UTF-8"),
        kv("TERM", "xterm"),
        kv("DEBIAN_FRONTEND", "noninteractive"),
        kv("SUDO_USER", &job.user.name),
        kv("SUDO_UID", &job.user.uid.to_string()),
        kv("SUDO_GID", &job.user.gid.to_string()),
        kv("SUDO_COMMAND", "/usr/bin/apt install ./package.deb"),
    ]
}

/// One command into the log, after a `$` line the app shows as the step.
fn step(log: &File, env: &[(String, String)], say: &str, argv: &[&str]) -> i32 {
    let mut w = log;
    let _ = writeln!(w, "$ {say}");
    let (Ok(out), Ok(err)) = (log.try_clone(), log.try_clone()) else {
        return 1;
    };
    match Command::new(argv[0])
        .args(&argv[1..])
        .env_clear()
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .status()
    {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            let _ = writeln!(w, "{}: {e}", argv[0]);
            127
        }
    }
}

fn run_steps(dirs: &Dirs, job: &Job, log: &File, path: &str) -> i32 {
    let env = envs(job, path);
    // An earlier install that was cut off blocks apt until dpkg finishes it.
    let audit = Command::new("dpkg")
        .arg("--audit")
        .env_clear()
        .env("PATH", path)
        .output();
    if matches!(&audit, Ok(o) if !o.stdout.iter().all(u8::is_ascii_whitespace)) {
        step(
            log,
            &env,
            "dpkg --configure -a   (finishing an interrupted install)",
            &["dpkg", "--configure", "-a"],
        );
    }
    if job.update {
        let rc = step(
            log,
            &env,
            "apt update",
            &["apt-get", "update", "-o", "APT::Status-Fd=1"],
        );
        if rc != 0 {
            return rc;
        }
    }
    let deb = dirs.deb();
    let deb = deb.to_string_lossy();
    step(
        log,
        &env,
        &format!("apt install ./{}", job.package),
        &[
            "apt-get",
            "install",
            "--allow-downgrades",
            "-y",
            "-o",
            "APT::Status-Fd=1",
            "-o",
            "Dpkg::Options::=--force-confdef",
            "-o",
            "Dpkg::Options::=--force-confold",
            &deb,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn scratch(name: &str) -> Dirs {
        let base = std::env::temp_dir().join(format!("gh0st-deb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        Dirs {
            run: base.join("run"),
            cache: base.join("cache"),
        }
    }

    fn user() -> User {
        User {
            name: "nico".into(),
            uid: 1000,
            gid: 1000,
        }
    }

    /// A real deb built with dpkg-deb, or None where it is missing.
    fn build_deb(dir: &Path, package: &str, arch: &str) -> Option<PathBuf> {
        let root = dir.join(format!("{package}-tree"));
        std::fs::create_dir_all(root.join("DEBIAN")).ok()?;
        std::fs::write(
            root.join("DEBIAN/control"),
            format!(
                "Package: {package}\nVersion: 1.2.3\nArchitecture: {arch}\n\
                 Maintainer: Test <t@example.com>\nDescription: test\n"
            ),
        )
        .ok()?;
        let out = dir.join(format!("{package}.deb"));
        let ok = Command::new("dpkg-deb")
            .args(["--build"])
            .arg(&root)
            .arg(&out)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .ok()?
            .success();
        ok.then_some(out)
    }

    #[test]
    fn paths_are_absolute_debs() {
        assert!(valid_path("/home/nico/Downloads/app_1.0_arm64.deb"));
        assert!(valid_path("/media/usb/APP.DEB"));
        for bad in [
            "",
            "app.deb",
            "./app.deb",
            "/home/nico/app.txt",
            "/.deb",
            "/home/nico/app.deb\n",
            "/home/nico/a\u{1b}pp.deb",
            "/home/nico/",
        ] {
            assert!(!valid_path(bad), "{bad:?}");
        }
        assert!(!valid_path(&format!("/{}.deb", "a".repeat(MAX_PATH))));
    }

    #[test]
    fn package_names_and_versions_follow_debian() {
        for ok in ["gh0st", "file-commander", "libc6", "g++", "a1"] {
            assert!(valid_package(ok), "{ok}");
        }
        for bad in ["", "a", "Gh0st", "-app", "app name", "app;ls", "app_x"] {
            assert!(!valid_package(bad), "{bad}");
        }
        for ok in ["1.9.2", "1:2.0~rc1-3", "2024.01+git"] {
            assert!(valid_version(ok), "{ok}");
        }
        for bad in ["", "1 2", "1;2", "$(x)"] {
            assert!(!valid_version(bad), "{bad}");
        }
    }

    #[test]
    fn fields_are_read_and_checked() {
        let m = parse_fields("Package: file-commander\nVersion: 1.9.2\nArchitecture: arm64\n");
        assert_eq!(
            m,
            Some(Meta {
                package: "file-commander".into(),
                version: "1.9.2".into(),
                arch: "arm64".into()
            })
        );
        assert_eq!(parse_fields("Package: x\nVersion: 1\n"), None);
        assert_eq!(
            parse_fields("Package: Bad Name\nVersion: 1\nArchitecture: all\n"),
            None
        );
    }

    #[test]
    fn architecture_must_fit() {
        assert!(arch_fits("all", "arm64"));
        assert!(arch_fits("arm64", "arm64"));
        assert!(!arch_fits("amd64", "arm64"));
        assert!(!arch_fits("armhf", "arm64"));
    }

    #[test]
    fn a_job_survives_its_file() {
        let j = Job {
            update: true,
            user: user(),
            package: "file-commander".into(),
            version: "1.9.2".into(),
        };
        assert_eq!(Job::parse(&j.text()), Some(j.clone()));
        assert_eq!(Job::parse(""), None);
        assert_eq!(Job::parse(&j.text().replace(MAGIC, "gh0st-deb 2")), None);
        assert_eq!(Job::parse(&j.text().replace("1.9.2", "1;2")), None);
        assert_eq!(Job::parse(&format!("{}extra x\n", j.text())), None);
        assert_eq!(Job::parse(&j.text().replace("user nico\n", "")), None);
    }

    #[test]
    fn copying_stops_at_the_cap() {
        let d = scratch("cap");
        std::fs::create_dir_all(&d.cache).unwrap();
        let to = d.cache.join("x.deb");
        assert_eq!(copy_limited(&[7u8; 100][..], &to, 100), Ok(100));
        assert_eq!(std::fs::read(&to).unwrap().len(), 100);
        assert_eq!(
            std::fs::metadata(&to).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let big = d.cache.join("big.deb");
        assert!(copy_limited(&[7u8; 101][..], &big, 100).is_err());
        assert!(!big.exists());
        assert!(!d.cache.join(".big.deb.part").exists());
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn staging_takes_a_real_deb_and_writes_the_job() {
        let d = scratch("stage");
        std::fs::create_dir_all(&d.cache).unwrap();
        let Some(deb) = build_deb(&d.cache, "demo-app", "all") else {
            eprintln!("no dpkg-deb here, skipped");
            return;
        };
        let src = File::open(&deb).unwrap();
        let m = stage(&d, src, &user(), true, "arm64").unwrap();
        assert_eq!(m.package, "demo-app");
        let job = Job::parse(&std::fs::read_to_string(d.job()).unwrap()).unwrap();
        assert_eq!(job.package, "demo-app");
        assert_eq!(job.version, "1.2.3");
        assert!(job.update);
        assert!(d.deb().exists());
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn staging_refuses_the_wrong_machine_and_not_a_deb() {
        let d = scratch("refuse");
        std::fs::create_dir_all(&d.cache).unwrap();
        if let Some(deb) = build_deb(&d.cache, "intel-app", "amd64") {
            let e = stage(&d, File::open(&deb).unwrap(), &user(), false, "arm64").unwrap_err();
            assert!(e.contains("amd64") && e.contains("arm64"), "{e}");
            assert!(!d.deb().exists() && !d.job().exists());
        }
        let junk = d.cache.join("junk.deb");
        std::fs::write(&junk, b"hello, this is not a package").unwrap();
        let e = stage(&d, File::open(&junk).unwrap(), &user(), false, "arm64").unwrap_err();
        assert!(e.contains("not a Debian package"), "{e}");
        assert!(!d.deb().exists() && !d.job().exists());
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn staging_refuses_a_folder_and_a_second_job() {
        let d = scratch("busy");
        std::fs::create_dir_all(&d.cache).unwrap();
        let dir = File::open(&d.cache).unwrap();
        assert!(stage(&d, dir, &user(), false, "arm64").is_err());
        std::fs::create_dir_all(&d.run).unwrap();
        std::fs::write(d.job(), "queued").unwrap();
        let f = d.cache.join("a.deb");
        std::fs::write(&f, b"x").unwrap();
        let e = stage(&d, File::open(&f).unwrap(), &user(), false, "arm64").unwrap_err();
        assert!(e.contains("running"), "{e}");
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn a_job_nobody_took_stops_blocking_after_a_while() {
        let d = scratch("stale");
        std::fs::create_dir_all(&d.run).unwrap();
        std::fs::create_dir_all(&d.cache).unwrap();
        std::fs::write(d.job(), "queued").unwrap();
        assert!(queued(&d));
        let old = std::time::SystemTime::now() - Duration::from_secs(600);
        File::options()
            .write(true)
            .open(d.job())
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!queued(&d));
        assert!(!d.job().exists());
        assert!(!queued(&d), "no file, no job");
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    /// A PATH holding fake `apt-get` and `dpkg` that log what they get.
    fn fake_bin(d: &Dirs, apt_exit: i32, audit: &str) -> String {
        let bin = d.run.parent().unwrap().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = |name: &str, body: String| {
            let p = bin.join(name);
            std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        script(
            "apt-get",
            format!("echo \"apt-get $* SUDO_USER=$SUDO_USER SUDO_UID=$SUDO_UID\"; exit {apt_exit}"),
        );
        script(
            "dpkg",
            format!(
                "if [ \"$1\" = --audit ]; then printf '%s' '{audit}'; else echo \"dpkg $*\"; fi"
            ),
        );
        bin.to_string_lossy().into_owned()
    }

    fn queue(d: &Dirs, update: bool) {
        std::fs::create_dir_all(&d.run).unwrap();
        std::fs::create_dir_all(&d.cache).unwrap();
        std::fs::write(d.deb(), b"deb").unwrap();
        let j = Job {
            update,
            user: user(),
            package: "demo-app".into(),
            version: "1.2.3".into(),
        };
        std::fs::write(d.job(), j.text()).unwrap();
    }

    #[test]
    fn the_engine_installs_logs_and_writes_the_exit_code() {
        let d = scratch("engine");
        queue(&d, false);
        let path = fake_bin(&d, 0, "");
        assert_eq!(job_with(&d, &path), 0);
        let log = std::fs::read_to_string(d.log()).unwrap();
        assert!(log.contains("$ apt install ./demo-app"), "{log}");
        assert!(log.contains("--allow-downgrades"), "{log}");
        assert!(log.contains("SUDO_USER=nico SUDO_UID=1000"), "{log}");
        assert!(!log.contains("apt update"), "{log}");
        assert!(!log.contains("--configure"), "{log}");
        assert_eq!(std::fs::read_to_string(d.rc()).unwrap().trim(), "0");
        assert!(!d.job().exists(), "the job is taken");
        assert!(!d.deb().exists(), "the copy goes");
        assert_eq!(
            std::fs::metadata(d.log()).unwrap().permissions().mode() & 0o777,
            0o644
        );
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn a_failed_install_leaves_its_code_and_log() {
        let d = scratch("fail");
        queue(&d, false);
        let path = fake_bin(&d, 100, "");
        assert_eq!(job_with(&d, &path), 100);
        assert_eq!(std::fs::read_to_string(d.rc()).unwrap().trim(), "100");
        assert!(
            std::fs::read_to_string(d.log())
                .unwrap()
                .contains("apt-get install")
        );
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn update_and_interrupted_installs_run_first() {
        let d = scratch("steps");
        queue(&d, true);
        let path = fake_bin(&d, 0, "demo-app half-configured");
        assert_eq!(job_with(&d, &path), 0);
        let log = std::fs::read_to_string(d.log()).unwrap();
        let at = |s: &str| log.find(s).unwrap_or_else(|| panic!("{s} in {log}"));
        assert!(at("dpkg --configure -a") < at("$ apt update"));
        assert!(at("$ apt update") < at("$ apt install"));
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn a_failed_update_stops_before_the_install() {
        let d = scratch("noupdate");
        queue(&d, true);
        let path = fake_bin(&d, 100, "");
        assert_eq!(job_with(&d, &path), 100);
        let log = std::fs::read_to_string(d.log()).unwrap();
        assert!(
            log.contains("$ apt update") && !log.contains("$ apt install"),
            "{log}"
        );
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }

    #[test]
    fn the_engine_runs_only_with_a_job_and_never_twice_at_once() {
        let d = scratch("nojob");
        std::fs::create_dir_all(&d.run).unwrap();
        let path = fake_bin(&d, 0, "");
        assert_eq!(job_with(&d, &path), 1, "no job");
        assert!(!d.rc().exists());
        let held = lock_busy(&d.busy()).unwrap();
        queue(&d, false);
        assert_eq!(job_with(&d, &path), 1, "busy");
        assert!(d.job().exists(), "a busy engine leaves the job alone");
        drop(held);
        let _ = std::fs::remove_dir_all(d.run.parent().unwrap());
    }
}
