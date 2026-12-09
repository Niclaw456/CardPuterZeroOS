#!/bin/sh
# Frees RAM on the official M5 system. Reversible: ./trim.sh undo
#   ./trim.sh         apply, then reboot
#   ./trim.sh undo    put everything back
# Compare "free -m" before and after the reboot.
set -eu

drop=/etc/systemd/system/lightdm.service.d/gh0st-hdmi.conf
cfg=/boot/firmware/config.txt
us=/etc/systemd/system/systemd-user-sessions.service
# Jobs that ran at boot and slowed it: apt's own daily check (Updates does
# that), the swap file's resize, the filesystem scrub's cleanup.
quiet="apt-daily.timer apt-daily-upgrade.timer rpi-resize-swap-file.service e2scrub_reap.service"
rj_desktop=/usr/share/APPLaunch/applications/raspyjack.desktop
rj_run=/usr/share/APPLaunch/apps/raspyjack/run-raspyjack.sh
rj_wrap=/usr/local/bin/raspyjack-ondemand
rj_rule=/etc/polkit-1/rules.d/49-gh0st-raspyjack.rules
# Started on demand over D-Bus when something asks; Gh0st uses neither.
lazy="accounts-daemon.service upower.service udisks2.service"
rj_units="raspyjack-caddy-autoconfig.service caddy.service raspyjack-webui.service raspyjack-device.service"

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
    if [ -f "$cfg" ] && grep -q "^splash_screen=\|^gpu_mem=128" "$cfg"; then
        echo "== No M5 logo from the firmware; 64 MB more RAM (gpu_mem 64, as Gh0st)"
        [ -e "$cfg.before-gh0st" ] || sudo cp -p "$cfg" "$cfg.before-gh0st"
        sudo sed -i -e 's/^splash_screen=/#splash_screen=/' -e 's/^gpu_mem=128/gpu_mem=64/' "$cfg"
        grep -q "^disable_splash=" "$cfg" || sudo sed -i '/^gpu_mem=/a disable_splash=1\nboot_delay=0' "$cfg"
    fi
    if [ -f "$cfg" ] && grep -q "^auto_initramfs=1" "$cfg"; then
        echo "== No startup image (initramfs): a faster boot"
        [ -e "$cfg.before-gh0st" ] || sudo cp -p "$cfg" "$cfg.before-gh0st"
        sudo sed -i 's/^auto_initramfs=1/auto_initramfs=0/' "$cfg"
    fi
    echo "== The home screen doesn't wait for the network (as ZeroSpace OS)"
    {
        echo "# systemd's unit without network.target, as ZeroSpace OS ships it: the"
        echo "# shell's session no longer waits about 8 s for NetworkManager."
        sed '/^After=/s/ network\.target//' /usr/lib/systemd/system/systemd-user-sessions.service
    } | sudo tee "$us" >/dev/null
    echo "== Boot-time background jobs off"
    sudo systemctl disable $quiet 2>/dev/null || true
    # Something else still pulls the swap resize in: mask it outright.
    sudo systemctl mask rpi-resize-swap-file.service 2>/dev/null || true
    echo "== accounts-daemon and upower start only when asked; adb off"
    sudo systemctl disable $lazy 2>/dev/null || true
    if systemctl is-enabled adbd.service >/dev/null 2>&1; then
        sudo systemctl disable adbd.service
        sudo touch /etc/gh0st-adbd-was-on
    fi
    if [ -e "$rj_desktop" ] && [ -x "$rj_run" ]; then
        echo "== RaspyJack starts only when you open it"
        sudo tee "$rj_wrap" >/dev/null <<WRAP
#!/bin/sh
# RaspyJack's web server and helpers run only while the app is open.
systemctl start $rj_units
$rj_run "\$@"
rc=\$?
systemctl stop $(echo "$rj_units" | cut -d' ' -f2-)
exit \$rc
WRAP
        sudo chmod 755 "$rj_wrap"
        user=$(id -un)
        sudo tee "$rj_rule" >/dev/null <<RULE
// $user may start and stop RaspyJack's services without a password.
polkit.addRule(function (action, subject) {
    if (action.id != "org.freedesktop.systemd1.manage-units" || subject.user != "$user")
        return polkit.Result.NOT_HANDLED;
    var units = "$rj_units".split(" ");
    var verb = action.lookup("verb");
    if (units.indexOf(action.lookup("unit")) >= 0 && (verb == "start" || verb == "stop"))
        return polkit.Result.YES;
    return polkit.Result.NOT_HANDLED;
});
RULE
        [ -e "$rj_desktop.gh0st-orig" ] || sudo cp -p "$rj_desktop" "$rj_desktop.gh0st-orig"
        sudo sed -i "s|^Exec=.*|Exec=$rj_wrap|" "$rj_desktop"
        sudo systemctl disable --now $rj_units phpsessionclean.timer 2>/dev/null || true
    fi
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
    [ -e "$cfg.before-gh0st" ] && sudo mv -f "$cfg.before-gh0st" "$cfg"
    sudo rm -f "$us"
    sudo systemctl unmask rpi-resize-swap-file.service 2>/dev/null || true
    sudo systemctl enable $quiet 2>/dev/null || true
    sudo systemctl enable $lazy 2>/dev/null || true
    if [ -e /etc/gh0st-adbd-was-on ]; then
        sudo systemctl enable adbd.service
        sudo rm -f /etc/gh0st-adbd-was-on
    fi
    if [ -e "$rj_desktop.gh0st-orig" ]; then
        sudo mv -f "$rj_desktop.gh0st-orig" "$rj_desktop"
        sudo rm -f "$rj_wrap" "$rj_rule"
        sudo systemctl enable $rj_units phpsessionclean.timer 2>/dev/null || true
    fi
    sudo systemctl daemon-reload
    echo "Undone. Reboot to finish."
    ;;
*)
    echo "usage: ./trim.sh [undo]" >&2
    exit 2
    ;;
esac
