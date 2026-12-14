#!/bin/sh
# Kali Linux beside ZeroSpace (docs/kali.md): what Gh0st's gh0st-kali
# package holds, from the bundle, since M5's system has no Gh0st apt
# repo. The rootfs itself comes later, with `gh0st kali install` in the
# Terminal, from this repo's release. Root. install-system.sh and the
# image's customize.sh run it.
set -u
here=$(cd "$(dirname "$0")" && pwd)
k=$here/kali
[ -f "$k/rootfs" ] || { echo "== Kali: not in this update"; exit 0; }
echo "== Kali (install it from the Terminal: gh0st kali install)"
install -D -m 644 "$k/rootfs" /usr/share/gh0st/kali/rootfs
install -D -m 644 "$k/net-tools" /usr/share/gh0st/kali/net-tools
install -D -m 644 "$k/kali.desktop" /usr/share/gh0st/applications/kali.desktop
install -d /usr/share/applications
ln -sf ../gh0st/applications/kali.desktop /usr/share/applications/gh0st-kali.desktop
install -m 644 "$k/gh0st-nettools.socket" "$k/gh0st-nettools@.service" /usr/lib/systemd/system/
install -D -m 644 "$k/gh0st-nettools.tmpfiles" /usr/lib/tmpfiles.d/gh0st-nettools.conf
systemd-tmpfiles --create gh0st-nettools.conf 2>/dev/null || true
# The download is .tar.zst.
dpkg -s zstd >/dev/null 2>&1 ||
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends zstd || true
systemctl daemon-reload 2>/dev/null || true
systemctl enable gh0st-nettools.socket 2>/dev/null || true
# Running now on a device; in the image's chroot, enable is enough.
[ -d /run/systemd/system ] && systemctl start gh0st-nettools.socket 2>/dev/null || true
