//! `gh0st-helper os-update`: fetch ZeroSpace's newest bundle from the
//! fork's GitHub release, check its checksum, and run its system part.
//! Settings' "ZeroSpace update" calls it; the shell restarts after.

use std::process::Command;

/// The fork's rolling release, rebuilt on every push (stock-bundle.yml).
pub const RELEASE: &str =
    "https://github.com/Niclaw456/CardPuterZeroOS/releases/download/stock-test";

const SCRIPT: &str = r#"set -eu
echo "== Downloading ZeroSpace"
d=/var/cache/zerospace
rm -rf "$d"; mkdir -p "$d"; cd "$d"
curl -fsSL --retry 2 -o zs.tar.gz "$1/zerospace-stock-test.tar.gz"
curl -fsSL --retry 2 -o zs.sha256 "$1/zerospace-stock-test.tar.gz.sha256"
want=$(cut -d' ' -f1 zs.sha256)
got=$(sha256sum zs.tar.gz | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "the download is damaged" >&2; exit 3; }
echo "== Unpacking"
tar xzf zs.tar.gz
sh zerospace-stock-test/install-system.sh
cd /; rm -rf "$d"
"#;

pub fn update() -> Result<(), String> {
    // A unit of its own, so closing Settings can't cut an install short.
    let out = Command::new("systemd-run")
        .args([
            "--unit=zerospace-update",
            "--collect",
            "--wait",
            "--pipe",
            "--quiet",
            "sh",
            "-c",
            SCRIPT,
            "sh",
            RELEASE,
        ])
        // Each step's `== ` line reaches Settings as it comes, for its card.
        .stdout(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .and_then(|c| c.wait_with_output())
        .map_err(|e| format!("sh: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let err = String::from_utf8_lossy(&out.stderr);
    Err(err
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("the update failed")
        .to_string())
}
