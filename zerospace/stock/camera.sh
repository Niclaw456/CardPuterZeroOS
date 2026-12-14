#!/bin/sh
# Gh0st's Camera in place of M5's (docs/camera.md). Root. install-system.sh
# runs it on a device, the image's customize.sh in the chroot. The bundle
# holds the camera only when its helper built; it was built against
# Raspberry Pi's libcamera for trixie, and is installed only if every
# library it needs is here. `undo` brings M5's Camera back.
set -u
here=$(cd "$(dirname "$0")" && pwd)
c=$here/camera

if [ "${1:-}" = undo ]; then
    rm -f /usr/share/gh0st/applications/camera.desktop /usr/share/applications/gh0st-camera.desktop
    DEBIAN_FRONTEND=noninteractive apt-get install -y camera || echo "Couldn't reinstall M5's Camera."
    exit 0
fi

[ -x "$c/gh0st-camd" ] || { echo "== Camera: not in this update, M5's stays"; exit 0; }
echo "== Camera: Gh0st's, built against libcamera $(cat "$c/libcamera.version" 2>/dev/null)"
need="libpulse0 libjpeg62-turbo libavformat61 libavcodec61 libswscale8 libswresample5 libavutil59"
missing=
for p in $need; do dpkg -s "$p" >/dev/null 2>&1 || missing="$missing $p"; done
[ -z "$missing" ] || DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $missing || true
# A libcamera other than the one it was built against: keep M5's.
if ldd "$c/gh0st-camd" | grep -q "not found"; then
    echo "warning: this device's libraries don't match the camera's; M5's Camera stays"
    ldd "$c/gh0st-camd" | grep "not found"
    exit 0
fi
install -D -m 755 "$c/gh0st-camd" /usr/libexec/gh0st-camd
install -D -m 755 "$c/gh0st-camera" /usr/bin/gh0st-camera
install -D -m 644 "$c/vc4.yaml" /usr/share/gh0st-camera/vc4.yaml
install -D -m 644 "$c/vc4-photo.yaml" /usr/share/gh0st-camera/vc4-photo.yaml
install -D -m 644 "$c/camera.desktop" /usr/share/gh0st/applications/camera.desktop
install -d /usr/share/applications
ln -sf ../gh0st/applications/camera.desktop /usr/share/applications/gh0st-camera.desktop
# M5's goes: two Cameras on home would only confuse.
if dpkg -s camera >/dev/null 2>&1; then
    DEBIAN_FRONTEND=noninteractive apt-get remove -y camera || true
fi
