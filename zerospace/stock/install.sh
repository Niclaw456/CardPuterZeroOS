#!/bin/sh
# ZeroSpace test: Gh0st's shell, boot splash and apps on the official M5
# system. Run on the CardputerZero from the unpacked bundle, as your user:
#   ./install.sh
# It asks for your password (sudo). Undo with ./rollback.sh.
#
# Same steps as scripts/deploy.sh, run on the device instead of over SSH.
# The stock applaunch package stays: a drop-in swaps its binary for gh0st.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
cd "$here"

[ "$(uname -m)" = aarch64 ] || { echo "Run this on the CardputerZero."; exit 1; }
[ -x /usr/share/APPLaunch/bin/M5CardputerZero-APPLaunch ] ||
    echo "Note: the stock launcher is missing. rollback.sh can't fall back to it."

echo "== Installing Gh0st programs"
for b in bin/*; do sudo install -m 755 "$b" "/usr/bin/$(basename "$b")"; done
sudo ln -sf gh0st /usr/bin/xdg-open
sudo ln -sf gh0st /usr/bin/gh0st-shell
sudo install -d /usr/libexec
# pkexec runs the helper by this path: a hard link, not a symlink.
sudo ln -f /usr/bin/gh0st /usr/libexec/gh0st-helper

echo "== Apps, palettes, services"
sudo install -d /usr/share/gh0st/applications /usr/share/gh0st/palettes
sudo install -m 644 applications/*.desktop /usr/share/gh0st/applications/
for p in palettes/*.palette; do sudo install -m 644 "$p" /usr/share/gh0st/palettes/; done
sudo install -m 644 keyring/gh0st-keyring.tmpfiles /usr/lib/tmpfiles.d/gh0st-keyring.conf
sudo install -m 644 -t /usr/lib/systemd/system update/*.service update/*.timer store/*.service deb/*.service
sudo install -m 644 update/gh0st-update.tmpfiles /usr/lib/tmpfiles.d/gh0st-update.conf
sudo install -m 644 store/gh0st-store.tmpfiles /usr/lib/tmpfiles.d/gh0st-store.conf
sudo install -m 644 deb/gh0st-deb.tmpfiles /usr/lib/tmpfiles.d/gh0st-deb.conf
sudo install -D -m 755 update/90-gh0st-update /usr/lib/NetworkManager/dispatcher.d/90-gh0st-update
sudo systemd-tmpfiles --create gh0st-keyring.conf gh0st-update.conf gh0st-store.conf gh0st-deb.conf

echo "== Sandbox and sound rules (bubblewrap)"
sudo apt-get install -y --no-install-recommends bubblewrap libspa-0.2-bluetooth
sudo cp -r base/usr/. /usr/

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
sudo install -d -m 755 -o root -g root /etc/gh0st
sudo install -m 644 -o root -g root "$tmp" /etc/gh0st/unsandboxed
rm -f "$tmp"

echo "== Keeping CardTerm working inside Gh0st's terminal"
# CardTerm refuses to start inside another terminal unless told to.
for d in /usr/share/APPLaunch/applications/*.desktop; do
    [ -e "$d" ] || continue
    grep -q '^Exec=[^ ]*cardterm\( \|$\)' "$d" || continue
    grep -q -- '--force' "$d" && continue
    [ -e "$d.gh0st-orig" ] || sudo cp -p "$d" "$d.gh0st-orig"
    sudo sed -i 's|^\(Exec=[^ ]*cardterm\)\( .*\)\?$|\1 --force\2|' "$d"
done

echo "== Terminal shows the real screen size, as stock does"
# Magnify (80x24 panned) makes terminal apps look different. Fit does not.
python3 - <<'PY'
import json, os, shutil
p = os.path.expanduser("~/.config/cardputerzero/config.json")
os.makedirs(os.path.dirname(p), exist_ok=True)
try:
    d = json.load(open(p))
except FileNotFoundError:
    d = {}
except ValueError:
    raise SystemExit("config.json is not valid JSON, left alone")
if os.path.exists(p):
    shutil.copy2(p, p + ".gh0st-orig")
d.pop("gh0st.term.mode", None)
d.pop("gh0st.term.esc_program", None)
g = d.setdefault("gh0st", {})
if not isinstance(g, dict):
    raise SystemExit("config.json has an odd gh0st key, left alone")
t = g.setdefault("term", {})
t["mode"] = "fit"
# A tapped Esc reaches the app, as in M5's CLI. Fn+Esc opens the menu.
t["esc_program"] = True
json.dump(d, open(p, "w"), indent=2)
PY

echo "== Boot splash and launcher swap"
sudo install -D -m 644 systemd/APPLaunch-gh0st.conf /etc/systemd/user/APPLaunch.service.d/gh0st.conf
sudo install -D -m 644 systemd/fb_load-gh0st.conf /etc/systemd/system/fb_load.service.d/gh0st.conf
sudo install -D -m 644 systemd/user1000-gh0st.conf /etc/systemd/system/user@1000.service.d/gh0st.conf
sudo install -D -m 644 polkit/50-gh0st.rules /etc/polkit-1/rules.d/50-gh0st.rules
sudo install -D -m 644 polkit/org.gh0st.policy /usr/share/polkit-1/actions/org.gh0st.policy
sudo systemctl daemon-reload

echo "== Restarting the launcher"
export XDG_RUNTIME_DIR="/run/user/$(id -u)"
systemctl --user daemon-reload
systemctl --user reload dbus.service 2>/dev/null || true
systemctl --user try-restart pipewire-pulse.socket wireplumber.service || true
systemctl --user restart APPLaunch.service

echo
echo "Done. The small screen shows Gh0st's lock screen."
echo "Unlock: Tab, then Enter, then your Linux password."
echo "Back to before: ./rollback.sh"
