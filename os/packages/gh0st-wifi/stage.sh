#!/bin/bash
# Firmware for USB Wi-Fi adapters whose drivers do monitor mode, and the
# built-in chip's settings, from the firmware packages pinned in lock.json.
# It goes under firmware/updates, which the kernel searches first, so a full
# firmware-* package still installs beside it without a file conflict.
set -euo pipefail
dest=$1
fw=$dest/usr/lib/firmware/updates
src=$(mktemp -d)
trap 'rm -rf "$src"' EXIT

# take PACKAGE FILE...: FILE as it sits under /usr/lib/firmware.
take() {
    local pkg=$1 url f
    shift
    url=$(jq -r --arg p "$pkg" '.rpt[] | select(.name == $p) | .url' "$LOCK")
    rm -rf "$src/x"
    dpkg-deb -x "$CACHE/debs/$(basename "$url")" "$src/x"
    for f in "$@"; do
        install -D -m 644 "$src/x/usr/lib/firmware/$f" "$fw/$f"
    done
}

take firmware-atheros htc_9271.fw htc_7010.fw
take firmware-mediatek rt2870.bin mediatek/mt7601u.bin mediatek/mt7610u.bin \
    mediatek/mt7662.bin mediatek/mt7662_rom_patch.bin \
    mediatek/WIFI_MT7961_patch_mcu_1_2_hdr.bin mediatek/WIFI_RAM_CODE_MT7961_1.bin
take firmware-realtek rtw88/rtw8723d_fw.bin rtw88/rtw8812a_fw.bin rtw88/rtw8814a_fw.bin \
    rtw88/rtw8821a_fw.bin rtw88/rtw8821c_fw.bin rtw88/rtw8822b_fw.bin rtw88/rtw8822c_fw.bin
# mt7601u and mt76x2u ask for these names at the top of the folder.
ln -s mediatek/mt7601u.bin "$fw/mt7601u.bin"
ln -s mediatek/mt7662.bin "$fw/mt7662.bin"
ln -s mediatek/mt7662_rom_patch.bin "$fw/mt7662_rom_patch.bin"

# The built-in CYW43439 has one radio for Wi-Fi and Bluetooth, and Raspberry
# Pi's file for it leaves their sharing off: a Bluetooth link drops while
# Wi-Fi saves power. These are the values in their 43430 and 43436 files. The
# driver asks for the board's own name first.
take firmware-brcm80211 cypress/cyfmac43439-sdio.txt
nvram=$fw/cypress/cyfmac43439-sdio.txt
if [ "$(grep -c '^btc_mode=0$' "$nvram")" != 1 ] || grep -q '^btc_params' "$nvram"; then
    echo "error: the CYW43439's settings changed upstream: look at btc_mode again" >&2
    exit 1
fi
sed 's/^btc_mode=0$/btc_mode=1\nbtc_params8=0x4e20\nbtc_params1=0x7530/' "$nvram" |
    install -D -m 644 /dev/stdin "$fw/brcm/brcmfmac43439-sdio.raspberrypi,0-compute-module.txt"
rm -r "$fw/cypress"
# One source package (firmware-nonfree), one licence file for all of them.
install -D -m 644 "$src/x/usr/share/doc/firmware-brcm80211/copyright" \
    "$dest/usr/share/doc/gh0st-wifi/copyright"
