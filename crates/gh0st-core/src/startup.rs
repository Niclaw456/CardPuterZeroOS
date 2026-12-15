//! What Store apps start at boot, for Settings > System > Start at boot.
//!
//! Only units that come in a package with a launcher `.desktop` file are
//! offered: an app's own service. The OS's units (NetworkManager, sound,
//! the launcher, ours) never are, so turning a row off can't break the
//! device. The helper runs the same scan as root before it acts, so a unit
//! name from anywhere else is refused.

use std::path::{Path, PathBuf};

/// Where launcher apps keep their `.desktop` files.
const APPS_DIR: &str = "usr/share/APPLaunch/applications/";
const SYSTEM_DIRS: [&str; 2] = ["usr/lib/systemd/system/", "lib/systemd/system/"];
const USER_DIRS: [&str; 2] = ["usr/lib/systemd/user/", "lib/systemd/user/"];
/// What the user turned off at boot, one `<desktop> <scope> <unit>` a line.
/// The helper writes it; the shell reads it to start them with their app.
pub const OFF_LIST: &str = "/var/lib/gh0st/boot-off";
/// Never offered, whatever package they come in.
const KEEP: [&str; 1] = ["APPLaunch.service"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unit {
    /// The unit file's name, as systemctl takes it.
    pub file: String,
    /// A user unit, enabled for every user (`systemctl --global`).
    pub user: bool,
    /// The app's name from its `.desktop` file.
    pub app: String,
    /// That file's name, as the shell knows the app.
    pub desktop: String,
    pub package: String,
    /// Linked into a target, so it starts at boot.
    pub on: bool,
}

impl Unit {
    /// The helper's word for where the unit lives.
    pub fn scope(&self) -> &'static str {
        if self.user { "user" } else { "system" }
    }
}

/// One line of `OFF_LIST`: the app's `.desktop` file, user scope, unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Off {
    pub desktop: String,
    pub user: bool,
    pub unit: String,
}

pub fn parse_off(text: &str) -> Vec<Off> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (desktop, scope, unit) = (w.next()?, w.next()?, w.next()?);
            let user = match scope {
                "user" => true,
                "system" => false,
                _ => return None,
            };
            (valid_name(unit) && crate::desktop::filename_valid(desktop)).then(|| Off {
                desktop: desktop.into(),
                user,
                unit: unit.into(),
            })
        })
        .collect()
}

/// `text` with `unit` taken out, and put back as off when `off` is given.
pub fn set_off(text: &str, unit: &str, user: bool, off: Option<&str>) -> String {
    let mut list: Vec<Off> = parse_off(text)
        .into_iter()
        .filter(|o| !(o.unit == unit && o.user == user))
        .collect();
    if let Some(desktop) = off {
        list.push(Off {
            desktop: desktop.into(),
            user,
            unit: unit.into(),
        });
    }
    list.iter()
        .map(|o| {
            let scope = if o.user { "user" } else { "system" };
            format!("{} {scope} {}\n", o.desktop, o.unit)
        })
        .collect()
}

/// A unit name the helper takes: a plain service or timer, no template.
pub fn valid_name(name: &str) -> bool {
    name.len() <= 128
        && !name.starts_with('.')
        && (name.ends_with(".service") || name.ends_with(".timer"))
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}

/// Every app unit on the system under `root`, from dpkg's file lists in
/// `info`. `home` adds the user's own links, under `~/.config/systemd/user`.
pub fn scan(root: &Path, info: &Path, home: Option<&Path>) -> Vec<Unit> {
    let Ok(dir) = std::fs::read_dir(info) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(package) = name.strip_suffix(".list") else {
            continue;
        };
        // Ours, and the image's, are the OS.
        let package = package.split(':').next().unwrap_or(package);
        if package.starts_with("gh0st") || package.starts_with("zerospace") {
            continue;
        }
        let Ok(list) = std::fs::read_to_string(e.path()) else {
            continue;
        };
        out.extend(units_of(root, package, &list, home));
    }
    out.sort_by(|a, b| {
        a.app
            .to_lowercase()
            .cmp(&b.app.to_lowercase())
            .then(a.file.cmp(&b.file))
    });
    out.dedup_by(|a, b| a.file == b.file && a.user == b.user);
    out
}

fn units_of(root: &Path, package: &str, list: &str, home: Option<&Path>) -> Vec<Unit> {
    let rel = |l: &str| l.trim().trim_start_matches('/').to_string();
    let Some(desktop) = list
        .lines()
        .map(rel)
        .find(|l| l.starts_with(APPS_DIR) && l.ends_with(".desktop"))
    else {
        return Vec::new();
    };
    let desktop_file = desktop.rsplit('/').next().unwrap_or_default().to_string();
    let app = std::fs::read_to_string(root.join(&desktop))
        .ok()
        .and_then(|t| crate::desktop::parse(&t))
        .map(|d| d.name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| package.to_string());
    let mut out = Vec::new();
    for l in list.lines().map(rel) {
        let (user, file) = match unit_in(&l) {
            Some(u) => u,
            None => continue,
        };
        if !valid_name(file) || KEEP.contains(&file) || file.starts_with("gh0st") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(&l)) else {
            continue;
        };
        // Without an [Install] target it can't be linked, so there is
        // nothing to turn on or off.
        if !installable(&text) {
            continue;
        }
        let on = linked(root, user, file, home);
        out.push(Unit {
            file: file.to_string(),
            user,
            app: app.clone(),
            desktop: desktop_file.clone(),
            package: package.to_string(),
            on,
        });
    }
    out
}

fn unit_in(line: &str) -> Option<(bool, &str)> {
    for (dirs, user) in [(SYSTEM_DIRS, false), (USER_DIRS, true)] {
        for d in dirs {
            if let Some(f) = line.strip_prefix(d)
                && !f.contains('/')
                && !f.is_empty()
            {
                return Some((user, f));
            }
        }
    }
    None
}

fn installable(text: &str) -> bool {
    let mut install = false;
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            install = l == "[Install]";
        } else if install && (l.starts_with("WantedBy=") || l.starts_with("RequiredBy=")) {
            return true;
        }
    }
    false
}

/// A link to the unit in any `.wants` or `.requires` folder.
fn linked(root: &Path, user: bool, file: &str, home: Option<&Path>) -> bool {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if user {
        dirs.push(root.join("etc/systemd/user"));
        if let Some(h) = home {
            dirs.push(h.join(".config/systemd/user"));
        }
    } else {
        dirs.push(root.join("etc/systemd/system"));
    }
    dirs.iter().any(|d| {
        std::fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten().any(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                (n.ends_with(".wants") || n.ends_with(".requires"))
                    && e.path().join(file).symlink_metadata().is_ok()
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree() -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let r = std::env::temp_dir().join(format!("gh0st-startup-{}-{n}", std::process::id()));
        fs::create_dir_all(&r).unwrap();
        r
    }

    fn put(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    const SVC: &str = "[Unit]\nDescription=x\n[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=multi-user.target\n";

    #[test]
    fn only_app_units_with_a_target_are_offered() {
        let r = tree();
        let info = r.join("var/lib/dpkg/info");
        put(
            &r,
            "var/lib/dpkg/info/blacklight.list",
            "/.\n/usr/lib/systemd/system/blacklight.service\n/usr/share/APPLaunch/applications/blacklight.desktop\n",
        );
        put(&r, "usr/lib/systemd/system/blacklight.service", SVC);
        put(
            &r,
            "usr/share/APPLaunch/applications/blacklight.desktop",
            "[Desktop Entry]\nType=Application\nName=BlackLight\nExec=/bin/true\n",
        );
        fs::create_dir_all(r.join("etc/systemd/system/multi-user.target.wants")).unwrap();
        std::os::unix::fs::symlink(
            "/usr/lib/systemd/system/blacklight.service",
            r.join("etc/systemd/system/multi-user.target.wants/blacklight.service"),
        )
        .unwrap();
        // The OS's: no launcher entry.
        put(
            &r,
            "var/lib/dpkg/info/network-manager.list",
            "/usr/lib/systemd/system/NetworkManager.service\n",
        );
        put(&r, "usr/lib/systemd/system/NetworkManager.service", SVC);
        // The launcher's own, and ours, even with entries.
        put(
            &r,
            "var/lib/dpkg/info/applaunch.list",
            "/usr/lib/systemd/user/APPLaunch.service\n/usr/share/APPLaunch/applications/a.desktop\n",
        );
        put(&r, "usr/lib/systemd/user/APPLaunch.service", SVC);
        put(
            &r,
            "var/lib/dpkg/info/gh0st-kali.list",
            "/usr/lib/systemd/system/k.service\n/usr/share/APPLaunch/applications/kali.desktop\n",
        );
        // An app's user unit, no [Install]: static, left out.
        put(
            &r,
            "var/lib/dpkg/info/saver:arm64.list",
            "/usr/lib/systemd/user/saver.service\n/usr/lib/systemd/user/saver-idle.service\n/usr/share/APPLaunch/applications/saver.desktop\n",
        );
        put(
            &r,
            "usr/lib/systemd/user/saver.service",
            &SVC.replace("multi-user", "default"),
        );
        put(
            &r,
            "usr/lib/systemd/user/saver-idle.service",
            "[Service]\nExecStart=/bin/true\n",
        );

        let got = scan(&r, &info, None);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(
            got[0],
            Unit {
                file: "blacklight.service".into(),
                user: false,
                app: "BlackLight".into(),
                desktop: "blacklight.desktop".into(),
                package: "blacklight".into(),
                on: true,
            }
        );
        // No .desktop to read: the package names it. Not linked: off.
        assert_eq!(
            (got[1].app.as_str(), got[1].user, got[1].on),
            ("saver", true, false)
        );
        assert_eq!(got[1].scope(), "user");

        // The user's own link counts.
        let home = r.join("home");
        fs::create_dir_all(home.join(".config/systemd/user/default.target.wants")).unwrap();
        std::os::unix::fs::symlink(
            "/x",
            home.join(".config/systemd/user/default.target.wants/saver.service"),
        )
        .unwrap();
        assert!(scan(&r, &info, Some(&home))[1].on);
        fs::remove_dir_all(&r).unwrap();
    }

    #[test]
    fn the_off_list_keeps_one_line_a_unit() {
        let t = set_off("", "blacklight.service", false, Some("blacklight.desktop"));
        assert_eq!(t, "blacklight.desktop system blacklight.service\n");
        let t = set_off(&t, "saver.service", true, Some("saver.desktop"));
        let t = set_off(&t, "blacklight.service", false, Some("blacklight.desktop"));
        assert_eq!(parse_off(&t).len(), 2);
        let t = set_off(&t, "blacklight.service", false, None);
        assert_eq!(
            parse_off(&t),
            vec![Off {
                desktop: "saver.desktop".into(),
                user: true,
                unit: "saver.service".into()
            }]
        );
        assert!(parse_off("x.desktop root a.service\nbad\n../x system a.service\n").is_empty());
    }

    #[test]
    fn names() {
        assert!(valid_name("blacklight.service"));
        assert!(valid_name("updoit.timer"));
        for bad in [
            "a@b.service",
            "../x.service",
            ".service",
            "x.socket",
            "a b.service",
        ] {
            assert!(!valid_name(bad), "{bad}");
        }
    }
}
