# ZeroSpace OS

A fork of [Gh0st OS](https://github.com/therezor/CardPuterZeroOS) for the
M5Stack CardputerZero, with the features of Grid Home / ZeroSpace Launcher
carried over and a check that our own apps run on it.

All our work is on the `zerospace` branch. `main` stays equal to upstream, so
upstream changes merge without a fight:

```sh
git remote add upstream https://github.com/therezor/CardPuterZeroOS.git
git fetch upstream && git checkout main && git merge upstream/main
git checkout zerospace && git merge main
```

Our files live in `zerospace/`, plus a few small, named changes to upstream
files. Each change is listed in `zerospace/docs/CHANGES.md`.

## What is here

| Path | What |
|---|---|
| `zerospace/docs/AUDIT.md` | Grid Home features against Gh0st OS, checked in the code |
| `zerospace/docs/APP_COMPAT.md` | How our apps fare on Gh0st OS, and what to fix |
| `zerospace/docs/CHANGES.md` | Every change to an upstream file |
| `zerospace/tools/compat_check.py` | Checks an app folder, a .deb or a .desktop file |
| `packaging/palettes/NOVA.palette` | The NOVA theme, teal and cream on brown |

## Check an app

```sh
python3 zerospace/tools/compat_check.py path/to/app-folder
python3 zerospace/tools/compat_check.py path/to/app_1.0.0_all.deb
python3 zerospace/tools/test_compat_check.py      # the checker's own tests
```

BREAK means it fails as written. CHECK means test it on the device. INFO needs
no action.

## The hybrid: ZeroSpace on M5's system

`zerospace/stock/` installs Gh0st's shell and apps on M5's official system
(`install.sh`, root part `install-system.sh`, `desktop.sh`, `camera.sh`,
`trim.sh`, `rollback.sh`). `zerospace/image/` builds a flashable image from
M5's newest one with the same steps (`customize.sh`, `build.sh`).

GitHub builds both on every push to `zerospace`:

1. `stock-bundle.yml` builds the programs (and the camera helper against
   M5's libcamera, in Debian trixie) and publishes the `stock-test`
   release, which Settings > Updates installs.
2. It then starts `zerospace-image.yml`, which builds the image from that
   bundle and publishes the `zerospace-image` release.

So a change pushed here reaches both the update and the image.

## Done

NOVA palette, Tailscale, Bluetooth and Wi-Fi order, microphone pages, SSH
keys only, Alt+Tab, the Space look and pixel font, moving apps, uninstall,
Esc hold, keyring at start, port power, default apps, the HDMI desktop and
mirror, the Terminal's copy bank and phone page, the camera with film looks,
time-lapse and looks on shots already taken, updates from GitHub, the
image, Gh0st OS v0.7.1 merged in, and Kali Linux beside the OS.

## Next

- Stabilization for the camera (picture and gyro).
- Our own apps in the image.
