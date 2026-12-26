#!/bin/sh
# ZeroSpace's system part, as root: programs, apps, services, the sandbox,
# the boot splash and launcher swap. install.sh runs it with sudo; Settings'
# ZeroSpace update runs it through gh0st-helper os-update.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
[ "$(id -u)" = 0 ] || { echo "Run as root."; exit 1; }
[ "$(uname -m)" = aarch64 ] || { echo "Run this on the CardputerZero."; exit 1; }

echo "== Installing Gh0st programs"
for b in bin/*; do install -m 755 "$b" "/usr/bin/$(basename "$b")"; done
ln -sf gh0st /usr/bin/xdg-open
ln -sf gh0st /usr/bin/gh0st-shell
install -d /usr/libexec
# pkexec runs the helper by this path: a hard link, not a symlink.
ln -f /usr/bin/gh0st /usr/libexec/gh0st-helper

echo "== Apps, palettes, services"
install -d /usr/share/gh0st/applications /usr/share/gh0st/palettes
install -m 644 applications/*.desktop /usr/share/gh0st/applications/
# The Terminal's phone page: its files and its user unit.
install -d /usr/share/gh0st/term-web
install -m 644 term-web/*.html term-web/*.js term-web/*.css term-web/*.png term-web/LICENSE.xterm \
    term-web/README.md /usr/share/gh0st/term-web/
install -D -m 644 term-web/gh0st-term-web.service /usr/lib/systemd/user/gh0st-term-web.service
for p in palettes/*.palette; do install -m 644 "$p" /usr/share/gh0st/palettes/; done
install -m 644 keyring/gh0st-keyring.tmpfiles /usr/lib/tmpfiles.d/gh0st-keyring.conf
install -m 644 -t /usr/lib/systemd/system update/*.service update/*.timer store/*.service deb/*.service
install -m 644 update/gh0st-update.tmpfiles /usr/lib/tmpfiles.d/gh0st-update.conf
install -m 644 store/gh0st-store.tmpfiles /usr/lib/tmpfiles.d/gh0st-store.conf
install -m 644 deb/gh0st-deb.tmpfiles /usr/lib/tmpfiles.d/gh0st-deb.conf
install -D -m 755 update/90-gh0st-update /usr/lib/NetworkManager/dispatcher.d/90-gh0st-update
systemd-tmpfiles --create gh0st-keyring.conf gh0st-update.conf gh0st-store.conf gh0st-deb.conf

echo "== Sandbox and sound rules (bubblewrap)"
# Only when missing, so an update offline from apt still goes through.
dpkg -s bubblewrap libspa-0.2-bluetooth >/dev/null 2>&1 ||
    apt-get install -y --no-install-recommends bubblewrap libspa-0.2-bluetooth
cp -r base/usr/. /usr/

echo "== Your apps start outside the sandbox (Settings > Apps > Isolation)"
# Root's file in a root-only folder, or the shell ignores it.
tmp=$(mktemp)
echo "# Apps outside the sandbox: Settings > Apps > Isolation." > "$tmp"
for d in /usr/share/APPLaunch/applications/*.desktop; do
    [ -e "$d" ] || continue
    stem=$(basename "$d" .desktop)
    case "$stem" in *[!A-Za-z0-9._+-]*|.*) continue ;; esac
    echo "$stem" >> "$tmp"
done
install -d -m 755 -o root -g root /etc/gh0st
install -m 644 -o root -g root "$tmp" /etc/gh0st/unsandboxed
rm -f "$tmp"

echo "== Keeping CardTerm working inside Gh0st's terminal"
# CardTerm refuses to start inside another terminal unless told to.
for d in /usr/share/APPLaunch/applications/*.desktop; do
    [ -e "$d" ] || continue
    grep -q '^Exec=[^ ]*cardterm\( \|$\)' "$d" || continue
    grep -q -- '--force' "$d" && continue
    [ -e "$d.gh0st-orig" ] || cp -p "$d" "$d.gh0st-orig"
    sed -i 's|^\(Exec=[^ ]*cardterm\)\( .*\)\?$|\1 --force\2|' "$d"
done

echo "== Boot splash and launcher swap"
install -D -m 644 systemd/APPLaunch-gh0st.conf /etc/systemd/user/APPLaunch.service.d/gh0st.conf
install -D -m 644 systemd/fb_load-gh0st.conf /etc/systemd/system/fb_load.service.d/gh0st.conf
# A restart from Settings shouldn't wait 90 s on an app that won't stop.
install -d /etc/systemd/user/APPLaunch.service.d
printf '[Service]\nTimeoutStopSec=8\n' > /etc/systemd/user/APPLaunch.service.d/zz-zerospace.conf
install -D -m 644 systemd/user1000-gh0st.conf /etc/systemd/system/user@1000.service.d/gh0st.conf
install -D -m 644 polkit/50-gh0st.rules /etc/polkit-1/rules.d/50-gh0st.rules
install -D -m 644 polkit/org.gh0st.policy /usr/share/polkit-1/actions/org.gh0st.policy
systemctl daemon-reload

echo "== Root access for apps (Settings > Apps > Root access)"
# An app's sudo shows the command and asks for the password. The sudoers
# file that makes every sudo ask, the user's own too, is kept off: turn it
# on with zerospace-sudo-asks (README, Root access).
install -m 644 -t /usr/lib/systemd/system root/gh0st-root.socket root/gh0st-root@.service
install -m 644 root/gh0st-root.tmpfiles /usr/lib/tmpfiles.d/gh0st-root.conf
install -d /usr/lib/gh0st/root
ln -sf ../../../bin/gh0st /usr/lib/gh0st/root/sudo
install -D -m 644 root/zzzz-gh0st /usr/share/gh0st/sudoers/zzzz-gh0st
install -m 755 root/zerospace-sudo-asks /usr/bin/zerospace-sudo-asks
systemd-tmpfiles --create gh0st-root.conf
systemctl daemon-reload
systemctl enable --now gh0st-root.socket >/dev/null 2>&1 || true

echo "== Wi-Fi and Bluetooth share the radio"
# The CYW43439 has one radio. Raspberry Pi's settings file leaves the
# sharing off (btc_mode=0), so a Bluetooth link drops while Wi-Fi saves
# power. Gh0st's values, from Pi's 43430 and 43436 files. The driver reads
# the board's own name first; it takes effect at the next restart.
nvram=""
for f in /usr/lib/firmware/cypress/cyfmac43439-sdio.txt /lib/firmware/cypress/cyfmac43439-sdio.txt \
         /usr/lib/firmware/brcm/brcmfmac43439-sdio.txt /lib/firmware/brcm/brcmfmac43439-sdio.txt; do
    [ -f "$f" ] && { nvram=$f; break; }
done
board=$(tr '\0' '\n' < /proc/device-tree/compatible 2>/dev/null | head -n 1)
[ -n "$board" ] || board=raspberrypi,0-compute-module
if [ -n "$nvram" ] && [ "$(grep -c '^btc_mode=0$' "$nvram")" = 1 ] && ! grep -q '^btc_params' "$nvram"; then
    sed 's/^btc_mode=0$/btc_mode=1\nbtc_params8=0x4e20\nbtc_params1=0x7530/' "$nvram" |
        install -D -m 644 /dev/stdin "/usr/lib/firmware/updates/brcm/brcmfmac43439-sdio.$board.txt"
else
    echo "   (left as it is: the chip's settings file isn't the one we know)"
fi


sh ./desktop.sh
sh ./camera.sh
sh ./kali.sh

install -d /usr/share/zerospace
install -m 644 VERSION /usr/share/zerospace/VERSION
