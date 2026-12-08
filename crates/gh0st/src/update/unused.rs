//! Unused packages: what `apt-get autoremove` would take. The check lists
//! them; the install the user starts removes them after the upgrade, and
//! only the ones the check showed (docs/updates.md, Unused packages).

/// Never unused, nor anything they need: ZeroSpace OS itself, and the kernel
/// set, since removing a kernel rewrites `/boot/firmware`.
const KEEP: &[&str] = &["^gh0st", "^linux-image-", "^raspi-firmware$"];

/// apt options that keep [`KEEP`] out of autoremove. apt keeps what a
/// kept package needs too.
pub fn keep_args() -> Vec<String> {
    KEEP.iter()
        .flat_map(|p| ["-o".to_string(), format!("APT::NeverAutoRemove::={p}")])
        .collect()
}

/// Every package the Store ever installed beside an app that used it
/// without asking (mirror.py's TOOLS and MODULES, which were the only
/// source). The new ones went in marked auto, kept from autoremove by
/// the installed apps' catalog lines, which no longer name them.
#[rustfmt::skip]
const OLD_EXTRAS: &[&str] = &[
    "7zip", "alsa-utils", "bc", "bzip2", "cpio", "curl", "dirmngr", "dos2unix", "espeak-ng",
    "ethtool", "exfatprogs", "fbset", "gdisk", "gettext-base", "git", "gpg", "gpgv",
    "inotify-tools", "iputils-arping", "iw", "jq", "lsb-release", "mpg123", "net-tools", "ntfs-3g",
    "parted", "patch", "pciutils", "python-is-python3", "python3-aiohttp", "python3-bleak",
    "python3-bs4", "python3-cairo", "python3-cryptography", "python3-dbus", "python3-evdev",
    "python3-flask", "python3-gi", "python3-gpiozero", "python3-jinja2", "python3-lgpio",
    "python3-libcamera", "python3-lxml", "python3-netifaces", "python3-numpy", "python3-opencv",
    "python3-paho-mqtt", "python3-pexpect", "python3-picamera2", "python3-pil", "python3-pip",
    "python3-psutil", "python3-pulsectl", "python3-pyaudio", "python3-pygame", "python3-pyte",
    "python3-pyudev", "python3-qrcode", "python3-requests", "python3-rich", "python3-rpi-lgpio",
    "python3-serial", "python3-smbus", "python3-smbus2", "python3-spidev", "python3-tqdm",
    "python3-urllib3", "python3-venv", "python3-virtualenv", "python3-websockets", "python3-yaml",
    "socat", "sox", "sqlite3", "unzip", "v4l-utils", "wget", "whiptail", "wireless-tools",
    "xdg-utils", "xmlstarlet", "xz-utils", "zip", "zstd",
];

/// Of what autoremove would take, the Store's old extras.
pub fn old_extras(removes: &[(String, String)]) -> Vec<String> {
    removes
        .iter()
        .filter(|(n, _)| OLD_EXTRAS.contains(&n.as_str()))
        .map(|(n, _)| n.clone())
        .collect()
}

/// `Remv name [version]` lines of a simulation: (name, version).
pub fn removes(sim: &str) -> Vec<(String, String)> {
    sim.lines()
        .filter_map(|l| l.strip_prefix("Remv "))
        .filter_map(|r| {
            let mut w = r.split_whitespace();
            let name = w.next()?.to_string();
            let version = w
                .next()
                .map(|v| v.trim_start_matches('[').trim_end_matches(']'))
                .unwrap_or("")
                .to_string();
            Some((name, version))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_simulation_names_what_it_removes() {
        let sim = "Reading package lists...\nRemv libavcodec61 [7:7.1.1-1]\nRemv gpgconf [2.4.7]\n";
        assert_eq!(
            removes(sim),
            [
                ("libavcodec61".to_string(), "7:7.1.1-1".to_string()),
                ("gpgconf".to_string(), "2.4.7".to_string())
            ]
        );
        assert!(removes("0 upgraded, 0 newly installed, 0 to remove\n").is_empty());
    }

    #[test]
    fn only_the_stores_old_extras_are_kept() {
        let r = |n: &str| (n.to_string(), "1".to_string());
        assert_eq!(
            old_extras(&[r("zstd"), r("libfoo1"), r("python3-numpy")]),
            ["zstd", "python3-numpy"]
        );
        assert!(
            OLD_EXTRAS.windows(2).all(|w| w[0] < w[1]),
            "sorted, no twice"
        );
        let args = keep_args();
        assert_eq!(args.len(), 2 * KEEP.len());
        assert!(args.contains(&"APT::NeverAutoRemove::=^gh0st".to_string()));
    }
}
