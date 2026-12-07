#!/bin/sh
# Frees RAM on the official M5 system. Reversible: ./trim.sh undo
#   ./trim.sh         apply, then reboot
#   ./trim.sh undo    put everything back
# Compare "free -m" before and after the reboot.
set -eu

drop=/etc/systemd/system/lightdm.service.d/gh0st-hdmi.conf

case "${1:-apply}" in
apply)
    echo "== Memory now"
    free -m
    echo "== The Pi desktop starts only when an HDMI screen is plugged in"
    sudo install -d -m 755 /etc/systemd/system/lightdm.service.d
    sudo tee "$drop" >/dev/null <<'CONF'
[Service]
ExecCondition=/bin/sh -c 'cat /sys/class/drm/card*-HDMI-A-*/status 2>/dev/null | grep -qx connected'
CONF
    echo "== First-boot setup (cloud-init) off"
    sudo install -d -m 755 /etc/cloud
    sudo touch /etc/cloud/cloud-init.disabled
    echo "== No waiting for the network at boot"
    sudo systemctl disable NetworkManager-wait-online.service 2>/dev/null || true
    echo "== Plymouth off (Gh0st draws the boot screen)"
    sudo systemctl mask plymouth-start.service plymouth-quit-wait.service \
        plymouth-quit.service plymouth-read-write.service 2>/dev/null || true
    sudo systemctl daemon-reload
    echo "Done. Reboot, then run: free -m"
    ;;
undo)
    sudo rm -f "$drop"
    sudo rmdir /etc/systemd/system/lightdm.service.d 2>/dev/null || true
    sudo rm -f /etc/cloud/cloud-init.disabled
    sudo systemctl enable NetworkManager-wait-online.service 2>/dev/null || true
    sudo systemctl unmask plymouth-start.service plymouth-quit-wait.service \
        plymouth-quit.service plymouth-read-write.service 2>/dev/null || true
    sudo systemctl daemon-reload
    echo "Undone. Reboot to finish."
    ;;
*)
    echo "usage: ./trim.sh [undo]" >&2
    exit 2
    ;;
esac
