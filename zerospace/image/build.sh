#!/bin/sh
# Builds the clean ZeroSpace OS image on an arm64 Linux host, as root:
#   sudo ./build.sh BUNDLE.tar.gz OUTDIR
# M5's official image comes from the list M5 Imager reads; customize.sh
# runs inside it; PiShrink shrinks it; xz packs it.
set -eu
bundle=$(realpath "$1")
out=$(realpath -m "$2")
here=$(cd "$(dirname "$0")" && pwd)
list=https://cardputer-zero-repo.oss-cn-shenzhen.aliyuncs.com/os-list.json
work=$out/work
mkdir -p "$work"
cd "$work"

echo "== M5's official image"
curl -fsSL --retry 3 "$list" -o os-list.json
url=$(jq -r '[.os_list[] | select((.devices // []) | index("m5-cardputerzero")) | select(.url | test("img\\.xz$"))][0].url' os-list.json)
[ -n "$url" ] && [ "$url" != null ] || { echo "No CardputerZero image in $list"; exit 1; }
echo "$url" > base-url.txt
curl -fL --retry 3 -o base.img.xz "$url"
xz -d -T0 base.img.xz
mv base.img zerospace.img

echo "== Inside it"
loop=$(losetup -Pf --show zerospace.img)
trap 'umount -R /mnt/zs 2>/dev/null || true; losetup -d "$loop" 2>/dev/null || true' EXIT
mkdir -p /mnt/zs
mount "${loop}p2" /mnt/zs
mount "${loop}p1" /mnt/zs/boot/firmware
for d in dev dev/pts proc sys; do mount --bind "/$d" "/mnt/zs/$d"; done
mkdir -p /mnt/zs/tmp/zs
tar xzf "$bundle" -C /mnt/zs/tmp/zs --strip-components=1
cat /mnt/zs/tmp/zs/VERSION > zerospace-version.txt 2>/dev/null || echo dev > zerospace-version.txt
cp "$here/customize.sh" /mnt/zs/tmp/zs/customize.sh
mv /mnt/zs/etc/resolv.conf /mnt/zs/etc/resolv.conf.zs 2>/dev/null || true
cp /etc/resolv.conf /mnt/zs/etc/resolv.conf
# No service starts inside the chroot.
printf '#!/bin/sh\nexit 101\n' > /mnt/zs/usr/sbin/policy-rc.d
chmod 755 /mnt/zs/usr/sbin/policy-rc.d
chroot /mnt/zs /bin/sh /tmp/zs/customize.sh /tmp/zs
rm -f /mnt/zs/usr/sbin/policy-rc.d /mnt/zs/etc/resolv.conf
mv /mnt/zs/etc/resolv.conf.zs /mnt/zs/etc/resolv.conf 2>/dev/null || true
rm -rf /mnt/zs/tmp/zs
umount -R /mnt/zs
losetup -d "$loop"
trap - EXIT

echo "== Shrink and pack"
# -s: no PiShrink expander; M5's own first boot grows the root, as it does
# for the image we started from.
curl -fsSL --retry 3 -o pishrink.sh https://raw.githubusercontent.com/Drewsif/PiShrink/master/pishrink.sh
chmod +x pishrink.sh
./pishrink.sh -s -a -Z zerospace.img
name=zerospace-os-$(date +%Y%m%d).img.xz
mv zerospace.img.xz "$out/$name"
cd "$out"
sha256sum "$name" > "$name.sha256"
# Release files may be 2 GB at most: split a bigger one, numbered from 001
# for 7-Zip.
if [ "$(stat -c %s "$name")" -gt 1990000000 ]; then
    split -b 1900M --numeric-suffixes=1 -a 3 "$name" "$name."
    rm "$name"
fi
ls -la "$out"
