//! `gh0st-helper app-remove STEM`: uninstall the package behind an app on
//! home. Only a package that owns the app's desktop file in the stock
//! folder, that no part of the system needs, and that takes nothing else
//! with it.

use std::process::Command;

const DIR: &str = "/usr/share/APPLaunch/applications";

/// The system, the launcher and us: never removed from Settings.
fn protected(pkg: &str) -> bool {
    const NAMES: [&str; 6] = ["applaunch", "gh0st", "base-files", "systemd", "dpkg", "apt"];
    NAMES.contains(&pkg) || pkg.starts_with("gh0st-") || pkg.starts_with("applaunch")
}

/// The package from `dpkg-query -S PATH`: "pkg: path", or "pkg:arch: path".
fn owner(out: &str) -> Option<String> {
    let line = out.lines().next()?;
    let (pkgs, _) = line.split_once(": ")?;
    // A file two packages share (", ") is not one app's to remove.
    if pkgs.contains(", ") {
        return None;
    }
    let name = pkgs.split(':').next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Packages apt's simulation would remove.
fn removes(sim: &str) -> Vec<String> {
    sim.lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|r| r.split_whitespace().next())
        .map(String::from)
        .collect()
}

/// `Essential: yes` or a required or important priority.
fn system_part(fields: &str) -> bool {
    fields.lines().any(|l| {
        let l = l.trim();
        l == "yes" || l == "required" || l == "important"
    })
}

fn output(argv: &[&str]) -> Result<String, String> {
    let o = Command::new(argv[0])
        .args(&argv[1..])
        .env("LC_ALL", "C")
        .output()
        .map_err(|e| format!("{}: {e}", argv[0]))?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

pub fn remove(stem: &str) -> Result<(), String> {
    let path = format!("{DIR}/{stem}.desktop");
    if !std::path::Path::new(&path).is_file() {
        return Err(format!("no app {stem}"));
    }
    let pkg = output(&["dpkg-query", "-S", &path])
        .ok()
        .and_then(|o| owner(&o))
        .ok_or("it came with no package, or shares one")?;
    if protected(&pkg) {
        return Err(format!("{pkg} is part of the system"));
    }
    let fields = output(&[
        "dpkg-query",
        "-W",
        "-f",
        "${Essential}\n${Priority}\n",
        &pkg,
    ])?;
    if system_part(&fields) {
        return Err(format!("{pkg} is part of the system"));
    }
    let sim = output(&["apt-get", "-s", "-q", "remove", &pkg])?;
    if let Some(other) = removes(&sim).into_iter().find(|n| *n != pkg) {
        return Err(format!("it would remove {other} too"));
    }
    let ok = Command::new("apt-get")
        .args(["remove", "-y", "-q", &pkg])
        .env("DEBIAN_FRONTEND", "noninteractive")
        .status()
        .map_err(|e| format!("apt-get: {e}"))?
        .success();
    if ok {
        Ok(())
    } else {
        Err(format!("apt-get remove {pkg} failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_owner_comes_from_dpkg_query() {
        assert_eq!(
            owner("cardterm: /usr/share/APPLaunch/applications/cardterm.desktop\n").as_deref(),
            Some("cardterm")
        );
        assert_eq!(
            owner("zerolabs:arm64: /x.desktop").as_deref(),
            Some("zerolabs")
        );
        assert_eq!(owner("a, b: /x.desktop"), None);
        assert_eq!(owner(""), None);
    }

    #[test]
    fn the_system_and_we_stay() {
        assert!(protected("gh0st") && protected("gh0st-term") && protected("applaunch"));
        assert!(!protected("cardterm"));
        assert!(system_part("yes\noptional\n") && system_part("no\nrequired\n"));
        assert!(!system_part("no\noptional\n") && !system_part("\noptional\n"));
    }

    #[test]
    fn a_removal_that_takes_more_is_seen() {
        let sim = "Remv cardterm [0.2.9]\nRemv python3-pyte [0.8]\n";
        assert_eq!(removes(sim), ["cardterm", "python3-pyte"]);
    }
}
