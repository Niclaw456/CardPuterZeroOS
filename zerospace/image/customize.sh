#!/bin/sh
# Runs inside the official M5 image (chroot, as root) with the ZeroSpace
# bundle unpacked at $1. The same steps as ../stock/install.sh and
# ../stock/trim.sh, for a card nobody has booted yet. Left as stock on
# purpose, since first boot needs them: cloud-init (M5 Imager's user and
# Wi-Fi), the swap file's sizing and the initramfs.
set -eu
b=$1
cd "$b"

echo "== Programs"
for f in bin/*; do install -m 755 "$f" "/usr/bin/$(basename "$f")"; done
ln -sf gh0st /usr/bin/xdg-open
ln -sf gh0st /usr/bin/gh0st-shell
install -d /usr/libexec
ln -f /usr/bin/gh0st /usr/libexec/gh0st-helper

echo "== Apps, palettes, services"
install -d /usr/share/gh0st/applications /usr/share/gh0st/palettes
install -m 644 applications/*.desktop /usr/share/gh0st/applications/
# The Terminal's phone page: its files and its user unit.
install -d /usr/share/gh0st/term-web
install -m 644 term-web/*.html term-web/*.js term-web/*.css term-web/*.png term-web/LICENSE.xterm \
    term-web/README.md /usr/share/gh0st/term-web/
install -D -m 644 term-web/gh0st-term-web.service /usr/lib/systemd/user/gh0st-term-web.service
install -m 644 palettes/*.palette /usr/share/gh0st/palettes/
install -m 644 keyring/gh0st-keyring.tmpfiles /usr/lib/tmpfiles.d/gh0st-keyring.conf
install -m 644 -t /usr/lib/systemd/system update/*.service update/*.timer store/*.service deb/*.service
install -m 644 update/gh0st-update.tmpfiles /usr/lib/tmpfiles.d/gh0st-update.conf
install -m 644 store/gh0st-store.tmpfiles /usr/lib/tmpfiles.d/gh0st-store.conf
install -m 644 deb/gh0st-deb.tmpfiles /usr/lib/tmpfiles.d/gh0st-deb.conf
install -D -m 755 update/90-gh0st-update /usr/lib/NetworkManager/dispatcher.d/90-gh0st-update

echo "== Sandbox"
export DEBIAN_FRONTEND=noninteractive
apt-get update -q
apt-get install -y -q --no-install-recommends bubblewrap libspa-0.2-bluetooth
apt-get clean
cp -r base/usr/. /usr/

echo "== Stock apps start outside the sandbox"
install -d -m 755 -o root -g root /etc/gh0st
{
    echo "# Apps outside the sandbox: Settings > Apps > Isolation."
    for d in /usr/share/APPLaunch/applications/*.desktop; do
        [ -e "$d" ] || continue
        s=$(basename "$d" .desktop)
        case "$s" in *[!A-Za-z0-9._+-]*|.*) continue ;; esac
        echo "$s"
    done
} > /etc/gh0st/unsandboxed
chmod 644 /etc/gh0st/unsandboxed

echo "== Each new user's terminal: real size, Esc to the app"
install -d /etc/skel/.config/cardputerzero
cat > /etc/skel/.config/cardputerzero/config.json <<'JSON'
{
  "gh0st": {
    "term": { "mode": "fit", "esc_program": true }
  }
}
JSON

echo "== Shell, boot splash, polkit"
install -D -m 644 systemd/APPLaunch-gh0st.conf /etc/systemd/user/APPLaunch.service.d/gh0st.conf
install -D -m 644 systemd/fb_load-gh0st.conf /etc/systemd/system/fb_load.service.d/gh0st.conf
install -d /etc/systemd/user/APPLaunch.service.d
printf '[Service]\nTimeoutStopSec=8\n' > /etc/systemd/user/APPLaunch.service.d/zz-zerospace.conf
install -D -m 644 systemd/user1000-gh0st.conf /etc/systemd/system/user@1000.service.d/gh0st.conf
install -D -m 644 polkit/50-gh0st.rules /etc/polkit-1/rules.d/50-gh0st.rules
install -D -m 644 polkit/org.gh0st.policy /usr/share/polkit-1/actions/org.gh0st.policy

echo "== Boot and RAM"
sh ./desktop.sh
sh ./camera.sh
sh ./kali.sh
{
    echo "# systemd's unit without network.target: the shell doesn't wait for Wi-Fi."
    sed '/^After=/s/ network\.target//' /usr/lib/systemd/system/systemd-user-sessions.service
} > /etc/systemd/system/systemd-user-sessions.service
off() { for u in "$@"; do systemctl disable "$u" 2>/dev/null || true; done; }
off NetworkManager-wait-online.service apt-daily.timer apt-daily-upgrade.timer \
    e2scrub_reap.service accounts-daemon.service upower.service udisks2.service adbd.service
systemctl mask plymouth-start.service plymouth-quit-wait.service \
    plymouth-quit.service plymouth-read-write.service 2>/dev/null || true

cfg=/boot/firmware/config.txt
if [ -f "$cfg" ]; then
    echo "== No M5 logo; gpu_mem 64"
    sed -i -e 's/^splash_screen=/#splash_screen=/' -e 's/^gpu_mem=.*/gpu_mem=64/' "$cfg"
    grep -q '^gpu_mem=' "$cfg" || sed -i '1i gpu_mem=64' "$cfg"
    grep -q '^disable_splash=' "$cfg" || sed -i '/^gpu_mem=/a disable_splash=1\nboot_delay=0' "$cfg"
fi

echo "== Name"
echo "ZeroSpace OS ($(cat "$b/VERSION" 2>/dev/null || echo dev))" > /etc/zerospace-release
# Settings' ZeroSpace update compares this with GitHub's.
[ -f "$b/VERSION" ] && install -D -m 644 "$b/VERSION" /usr/share/zerospace/VERSION
