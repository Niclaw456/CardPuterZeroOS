<div align="center">

# 🚀 ZeroSpace OS

**Gh0st OS's fast, private interface on the official M5Stack system, for the CardputerZero.**
M5's updates keep coming, every CardputerZero app keeps running, and the device boots faster with more memory free.

[⬇️ Download the image](https://github.com/Niclaw456/CardPuterZeroOS/releases/tag/zerospace-image) ·
[⚡ Flash it](#-flash-it) ·
[🔄 Update](#-updates) ·
[📝 What changed](zerospace/docs/CHANGES.md)

<img src="docs/screenshots/home.png" width="640" alt="The home screen on a CardputerZero">

</div>

ZeroSpace is a fork of [Gh0st OS](https://github.com/therezor/CardPuterZeroOS)
by therezor. Gh0st OS replaces M5's whole system. ZeroSpace keeps M5's
system underneath (its kernel, drivers, apt and updates) and puts Gh0st's
shell, apps and Settings on top, with features carried over from our own
Grid Home launcher.

## ✨ What you get

🏠 **Home, switcher and lock screen** from Gh0st OS: a grid, list or row,
search with S, pinned apps, folders, sorting by name or install date,
moving apps by hand (M), names that scroll when cut off, and Fn+Tab or
Alt+Tab to jump between apps.

🎨 **The ZeroSpace look.** A rocket logo, the Space wallpaper, palettes
including NOVA, and a choice of Inter or a pixel font everywhere.

⚙️ **Settings with more in it.**
- **Updates:** check GitHub and install the newest ZeroSpace in one go.
- **Sound:** microphone boost and level, kept after a restart.
- **Network:** Tailscale with a login QR code, SSH keys only, Wi-Fi
  networks joined first, Bluetooth devices connected first.
- **Apps:** uninstall, run in background, sandbox on or off per app,
  default apps for each kind of file.
- **ExtPort:** 5 V for the Grove port and the 14-pin header, kept after a
  restart, and the Grove port as UART or I2C.
- **USB and HDMI:** the desktop starting by itself on HDMI.
- **Root access:** a Store app that runs `sudo` shows the command and asks
  for your password once, until it closes. Settings > Apps > the app has
  Ask once, Never or Always. Your own `sudo` in SSH and the Terminal still
  asks for nothing; `zerospace-sudo-asks` makes it ask too (`off` undoes
  it).
- **Bluetooth stays off** after a restart when you turned it off.
- **Esc hold:** close an app after 0.5 s to 3 s, not only 3 s.
- **Start at boot:** System > Start at boot lists every Store app's
  service, with a switch to keep it from starting. Off, it starts when
  you open its app, and runs until the next boot. The OS's own services
  are never on the list.

🖥️ **A desktop on HDMI.** Plug in a TV or monitor and ZeroSpace's own
desktop starts (sway, with a browser, files, editor, office apps, PDF
viewer, pictures and video). A window mirrors the CardputerZero's screen,
so the device stays usable even if its screen breaks. 480p and 360p save
memory. The Raspberry Pi desktop is switched off.

💻 **Terminal** with tabs, history, find and select. **Fn+Y** opens the
copy bank (saved snippets, pinned and most used first). **Web UI** puts the
shell in any browser on your Wi-Fi through a QR code, in about 3 MB of memory.

📷 **Camera** (Gh0st's, built for M5's camera library): 8 MP photos, 1080p
and 720p video with sound, zoom, a timer, a grid and a gallery that plays
video. 25 film looks, 17 of them in the spirit of Fujifilm's (Provia,
Velvia, Classic Chrome, Acros and more). Time-lapse. In the gallery, try
any look on a photo or video you already took and save a copy with it.

🐉 **Kali Linux beside the OS.** `gh0st kali install` in the Terminal
fetches it (about 65 MB) from this repo's release, and its tile opens a
root shell. Kali's network tools (nmap, tcpdump, aircrack-ng and more)
install inside it with apt; an app can use them once you allow it in
Settings > Apps. It costs disk only, and never touches M5's system.

🎵 **Media keys.** A headset's buttons and Fn+Q, W and E play, pause and
skip, with the screen dark too.

🛍️ **Store, Files, Text, Media, Keyboard, Keyring** from Gh0st OS: M5's
app catalog, a two-sided file manager with servers, a code editor, a media
player, the device as a keyboard for a computer, and a password safe.

🔋 **Lighter and faster.** No M5 logo at boot, the boot no longer waits
for the network, services that only some people need start on demand, and
about 64 MB more memory free (`gpu_mem=64`).

## 📊 Compared with stock M5

| | Stock M5 | ZeroSpace |
|---|---|---|
| System underneath | M5's | M5's, unchanged: its updates still install |
| Launcher | M5's | Gh0st OS's shell, sandbox and switcher |
| Your apps | run | run (outside the sandbox by default) |
| HDMI | Raspberry Pi desktop | ZeroSpace desktop, with a mirror of the screen |
| Updating ZeroSpace | | Settings > Updates > Check GitHub |
| Going back | | `rollback.sh`, nothing removed |

## ⚡ Flash it

1. Download `zerospace-os-<date>.img.xz` from the
   [image release](https://github.com/Niclaw456/CardPuterZeroOS/releases/tag/zerospace-image).
2. Write it to a microSD card (16 GB or more is a safe size) with Raspberry Pi Imager:
   **Choose OS > Use custom**, then pick the file.
3. Put the card in the CardputerZero and turn it on. The first boot sets
   up your user and Wi-Fi, as M5's image does.

The image is M5's official CardputerZero image with ZeroSpace built in. It
is rebuilt by GitHub every time ZeroSpace changes, so it always holds the
newest version.

### Already on M5's system?

Install ZeroSpace on the card you have, without flashing:

```sh
cd /tmp && rm -rf zs && mkdir zs && cd zs
curl -LO https://github.com/Niclaw456/CardPuterZeroOS/releases/download/stock-test/zerospace-stock-test.tar.gz
tar xzf zerospace-stock-test.tar.gz && cd zerospace-stock-test && ./install.sh
```

`./rollback.sh` in the same folder brings M5's launcher back.

## 🔄 Updates

- **ZeroSpace:** Settings > Updates > **Check GitHub** > **Install**, then
  restart ZeroSpace when it asks. Every change pushed to this repo builds a
  new version within minutes.
- **M5's system:** Settings > Updates, as before. ZeroSpace leaves M5's
  packages alone.

## ⌨️ Keys

| Key | Does |
|---|---|
| Enter | Open the app |
| S | Search |
| Fn+Tab, Alt+Tab | Switch apps |
| Fn+K | Home |
| Esc held | Close the app (0.5 s to 3 s, Settings) |
| Tab, then Enter | Unlock |
| Fn+Y (Terminal) | Copy bank |
| Fn+V (Terminal) | Select text; b saves it to the bank |

## 🛠️ For developers

- The work is on the `zerospace` branch. `main` stays equal to upstream
  Gh0st OS, so its changes merge cleanly. How: `zerospace/README.md`.
- `zerospace/stock/`: the installer for M5's system. `zerospace/image/`:
  the image build. `.github/workflows/stock-bundle.yml` and
  `zerospace-image.yml` build both on GitHub.
- Every change to a file upstream owns is listed in
  `zerospace/docs/CHANGES.md`.
- Gh0st OS's own guides still apply: `docs/` (design, apps, SDK, testing),
  and `CLAUDE.md` for the code's layout and rules.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## 📜 Licenses

ZeroSpace keeps Gh0st OS's license (`LICENSE`). Fonts and icons keep
theirs (`assets/`). xterm.js, used by the Terminal's phone page, is MIT
(`packaging/term-web/LICENSE.xterm`). Film looks are home-made
approximations, not Fujifilm's colour science; Fujifilm's names belong to
Fujifilm.

Built on [Gh0st OS](https://github.com/therezor/CardPuterZeroOS) by
therezor, and on M5Stack's official CardputerZero system.
