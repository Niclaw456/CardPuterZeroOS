#!/bin/sh
# The HDMI desktop: the Pi's LXDE desktop off, ZeroSpace's own on
# (docs/desktop.md). Root. install-system.sh runs it on a device, the
# image's customize.sh in the chroot. `undo` brings the Pi desktop back.
set -u
here=$(cd "$(dirname "$0")" && pwd)

if [ "${1:-}" = undo ]; then
    systemctl unmask lightdm.service 2>/dev/null || true
    systemctl enable lightdm.service 2>/dev/null || true
    echo "The Pi desktop is back after a restart."
    exit 0
fi

echo "== The Pi desktop off for good"
# Masked, not removed: its packages stay, so `desktop.sh undo` brings it back.
systemctl disable lightdm.service 2>/dev/null || true
systemctl mask lightdm.service 2>/dev/null || true
rm -f /etc/systemd/system/lightdm.service.d/gh0st-hdmi.conf
rmdir /etc/systemd/system/lightdm.service.d 2>/dev/null || true

echo "== ZeroSpace's desktop and its apps"
pkgs="sway swaybg xwayland grim adwaita-icon-theme fontconfig foot pcmanfm
netsurf-gtk mousepad abiword gnumeric zathura zathura-pdf-poppler imv mpv"
missing=
for p in $pkgs; do dpkg -s "$p" >/dev/null 2>&1 || missing="$missing $p"; done
if [ -n "$missing" ]; then
    # Offline, the rest of the update still goes through; the next one
    # tries again.
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $missing ||
        echo "warning: no internet for the desktop's apps; the next update tries again"
fi
install -D -m 644 "$here/fonts/Inter.ttf" /usr/share/fonts/truetype/gh0st/Inter.ttf
install -D -m 644 "$here/fonts/JetBrainsMono.ttf" /usr/share/fonts/truetype/gh0st/JetBrainsMono.ttf
install -d /usr/share/applications
ln -sf ../gh0st/applications/desktop.desktop /usr/share/applications/gh0st-desktop.desktop
fc-cache -f >/dev/null 2>&1 || true
