//! Reaching the device from elsewhere: SSH that takes keys only, and
//! Tailscale. Run by gh0st-helper as root.

use std::path::Path;
use std::process::Command;

/// Our sshd drop-in. sshd takes the first value it reads, and `10-` comes
/// before Debian's and cloud-init's own.
const KEYS_ONLY: &str = "/etc/ssh/sshd_config.d/10-gh0st-keys-only.conf";
const KEYS_ONLY_TEXT: &str = "# Settings > System > SSH keys only. No passwords over SSH.\n\
PasswordAuthentication no\nKbdInteractiveAuthentication no\n";

/// A line that looks like a public key: a type, then base64.
fn has_key(text: &str) -> bool {
    text.lines().map(str::trim).any(|l| {
        !l.starts_with('#')
            && l.split_whitespace()
                .any(|w| w.starts_with("ssh-") || w.starts_with("ecdsa-") || w.starts_with("sk-"))
    })
}

fn status(argv: &[&str]) -> Result<(), String> {
    let ok = Command::new(argv[0])
        .args(&argv[1..])
        .status()
        .map_err(|e| format!("{}: {e}", argv[0]))?
        .success();
    if ok {
        Ok(())
    } else {
        Err(format!("{} failed", argv.join(" ")))
    }
}

pub fn ssh_keys(on: bool, home: Option<&Path>) -> Result<(), String> {
    if on {
        // Never lock the owner out: a key must be there first.
        let keys = home
            .map(|h| h.join(".ssh/authorized_keys"))
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        if !has_key(&keys) {
            return Err("add a key to ~/.ssh/authorized_keys first".into());
        }
        std::fs::write(KEYS_ONLY, KEYS_ONLY_TEXT).map_err(|e| format!("{KEYS_ONLY}: {e}"))?;
    } else {
        match std::fs::remove_file(KEYS_ONLY) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{KEYS_ONLY}: {e}")),
        }
    }
    // A running sshd rereads its config; one that isn't running reads it at start.
    let _ = Command::new("systemctl")
        .args(["try-reload-or-restart", "ssh"])
        .status();
    Ok(())
}

/// On: tailscaled runs, and `up` connects or leaves a login link waiting
/// in `tailscale status`. The device user becomes its operator, so status
/// and the link need no password after.
pub fn tailscale(on: bool, user: Option<&str>) -> Result<(), String> {
    if Command::new("tailscale").arg("version").output().is_err() {
        return Err("Tailscale isn't installed".into());
    }
    if !on {
        // Down alone leaves tailscaled running, about 40 MB: stop it too.
        status(&["tailscale", "down"])?;
        return status(&["systemctl", "disable", "--now", "tailscaled"]);
    }
    let _ = status(&["systemctl", "enable", "--now", "tailscaled"]);
    let op = user.map(|u| format!("--operator={u}"));
    let mut args = vec!["up", "--ssh", "--timeout=10s"];
    if let Some(op) = &op {
        args.push(op);
    }
    let out = Command::new("tailscale")
        .args(&args)
        .output()
        .map_err(|e| format!("tailscale: {e}"))?;
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    if out.status.success() {
        return Ok(());
    }
    // Flags differ from the last `up` (Grid Home's, say): take ours.
    if text.contains("non-default flags") {
        args.push("--reset");
        let again = Command::new("tailscale").args(&args).status();
        if again.is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }
    // A timeout waiting for a login is fine: the link is in status now.
    if text.contains("timeout") || text.contains("timed out") || text.contains("login") {
        return Ok(());
    }
    Err(text
        .lines()
        .next()
        .unwrap_or("tailscale up failed")
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_seen_and_a_comment_is_not() {
        assert!(has_key("ssh-ed25519 AAAAC3Nz phone\n"));
        assert!(has_key("from=\"10.0.0.1\" ssh-rsa AAAAB3 pc"));
        assert!(!has_key("# ssh-ed25519 AAAA old\n\n"));
        assert!(!has_key(""));
    }
}
