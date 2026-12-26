//! SIGHUP end to end: the real shell under `--sim` reads config.json again
//! when another program changed it.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Sim {
    dir: PathBuf,
    shell: Child,
}

impl Sim {
    fn start(name: &str, dark_secs: u32) -> Sim {
        let dir = std::env::temp_dir().join(format!("gh0st-reload-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in [
            "home/.config/cardputerzero",
            "frames",
            "ours",
            "stock",
            "icons",
        ] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        write_config(&dir, dark_secs);
        // Its stdin stays open: the script's end would end the shell.
        let shell = Command::new(env!("CARGO_BIN_EXE_gh0st"))
            .args(["shell", "--sim"])
            .arg(dir.join("frames"))
            .env("HOME", dir.join("home"))
            .env("XDG_CONFIG_HOME", dir.join("home/.config"))
            .env("GH0ST_APPS_OURS", dir.join("ours"))
            .env("GH0ST_APPS_STOCK", dir.join("stock"))
            .env("GH0ST_ICON_ROOT", dir.join("icons"))
            .env("GH0ST_LOG", "debug")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(dir.join("log")).unwrap())
            .spawn()
            .unwrap();
        Sim { dir, shell }
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap()
    }

    fn wait_for(&self, text: &str) {
        let end = Instant::now() + Duration::from_secs(20);
        while !self.log().contains(text) {
            assert!(Instant::now() < end, "never saw {text:?}:\n{}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn hup(&self) {
        // SAFETY: kill(2) on our own child, which is not reaped yet.
        assert_eq!(
            unsafe { libc::kill(self.shell.id() as i32, libc::SIGHUP) },
            0
        );
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        let _ = self.shell.kill();
        let _ = self.shell.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn write_config(dir: &std::path::Path, dark_secs: u32) {
    std::fs::write(
        dir.join("home/.config/cardputerzero/config.json"),
        format!("{{\"dark_time\": {dark_secs}, \"gh0st.lock.password\": false}}"),
    )
    .unwrap();
}

/// The screen was always on and nobody pressed a key for longer than the
/// new timeout: it still goes dark a full timeout after the signal.
#[test]
fn a_new_dark_time_counts_from_the_signal() {
    let s = Sim::start("dark", 0);
    s.wait_for("flushed");
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!s.log().contains("gh0st shell: dark"), "{}", s.log());
    write_config(&s.dir, 2);
    let sent = Instant::now();
    s.hup();
    s.wait_for("gh0st shell: dark");
    let took = sent.elapsed();
    assert!(took >= Duration::from_millis(1900), "dark after {took:?}");
}
