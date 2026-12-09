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

sudo ./install-system.sh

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
