#!/bin/sh
# Back to the launcher you had before install.sh (Grid Home or stock).
# Removes the drop-ins and rules; the Gh0st programs stay in /usr/bin
# but nothing starts them.
set -u

sudo rm -f /etc/systemd/user/APPLaunch.service.d/gh0st.conf \
    /etc/systemd/user/APPLaunch.service.d/zz-zerospace.conf \
    /etc/systemd/system/fb_load.service.d/gh0st.conf \
    "/etc/systemd/system/user@1000.service.d/gh0st.conf" \
    /etc/polkit-1/rules.d/50-gh0st.rules \
    /usr/share/polkit-1/actions/org.gh0st.policy \
    /usr/share/dbus-1/session.d/gh0st.conf \
    /usr/share/wireplumber/wireplumber.conf.d/50-gh0st-streams.conf \
    /usr/share/wireplumber/wireplumber.conf.d/50-gh0st-bluetooth.conf \
    /usr/share/wireplumber/wireplumber.conf.d/50-gh0st-nomic.conf \
    /usr/share/wireplumber/scripts/gh0st-nomic.lua \
    /usr/share/pipewire/pipewire-pulse.conf.d/50-gh0st-nomic.conf \
    /usr/lib/systemd/user/pipewire-pulse.socket.d/gh0st.conf \
    /etc/gh0st/unsandboxed
sudo sh "$(dirname "$0")/desktop.sh" undo
sudo sh "$(dirname "$0")/camera.sh" undo
sudo systemctl daemon-reload

export XDG_RUNTIME_DIR="/run/user/$(id -u)"
for o in /usr/share/APPLaunch/applications/*.desktop.gh0st-orig; do
    [ -e "$o" ] || continue
    sudo mv -f "$o" "${o%.gh0st-orig}"
done
systemctl --user daemon-reload
systemctl --user reload dbus.service 2>/dev/null || true
systemctl --user try-restart pipewire-pulse.socket wireplumber.service || true
systemctl --user restart APPLaunch.service
echo "Previous launcher restored."
