<div align="center">

# 🚀 ZeroSpace OS

**A fast, private home screen and app set for the M5Stack CardputerZero.**
It runs on M5's official system, so every CardputerZero app still works.

[⬇️ Download the image](https://github.com/Niclaw456/CardPuterZeroOS/releases/tag/zerospace-image) ·
[⚡ Flash it](#-flash-it) ·
[🔁 Install on a running device](#-install-on-a-device-you-already-use) ·
[🔄 Updates](#-updates)

</div>

ZeroSpace OS is a fork of [Gh0st OS](https://github.com/therezor/CardPuterZeroOS)
by [therezor](https://github.com/therezor). Gh0st OS ships a whole Debian
image of its own. ZeroSpace takes Gh0st's Rust shell and apps and installs
them on top of **M5's official CardputerZero system**, then adds the
features of Grid Home and the ZeroSpace Launcher, a rocket for its mark and
a space look.

## ✨ What you get

Everything Gh0st OS gives you: the 320x170 home screen with search, pins and
folders, the app switcher (Fn+K), a real lock screen, Store, Camera, Files,
Text, Media, Keyboard, Keyring, a terminal with tabs, Bluetooth audio, a
sandbox for every app and the mouse. The [Gh0st OS README](https://github.com/therezor/CardPuterZeroOS#readme)
describes each.

ZeroSpace adds:

🚀 **ZeroSpace branding.** A rocket on the boot splash, the bar, the switcher
and setup. The name reads ZeroSpace OS everywhere you see it.

🌌 **A space look.** The NOVA palette (teal and cream on brown), a Space
wallpaper with stars and a ringed planet, and a font choice in Settings >
Appearance: Inter, or Pixel for Terminus everywhere.

⚙️ **More in Settings.**
- **Updates > Check GitHub:** installs the newest ZeroSpace from this repo
  in one press. See [Updates](#-updates).
- **USB and ports:** Auto-mount drives, USB power saving, and on/off
  switches for the 5 V on the Grove port and the 14-pin header. Each switch
  stays set after a restart.
- **Default apps:** pick the app that opens text, pictures, video, music
  and folders. Terminal is a choice for folders, and opens a terminal in
  the folder.
- **Tailscale:** its own page.
- **SSH:** a keys-only switch.
- **Wi-Fi:** a network to join first.
- **Bluetooth:** a device that connects first when Bluetooth turns on.
- **Sound:** Mic boost and Mic level.
- **Apps:** uninstall an app from here.
- **Esc:** how long to hold Esc to close an app (from 0.5 s), and a
  terminal option that gives Esc to the program inside.

🏠 **Home touches.** Alt+Tab switches apps. Move tiles by hand. A name too long
for its tile slides so you can read it. Notices too long for one line wrap
to two.

⚡ **Lighter boot and more free RAM.** No M5 logo or boot delay, gpu_mem 64,
no Plymouth splash, and the shell doesn't wait for Wi-Fi. The HDMI desktop
starts only with a screen plugged in. Services the shell doesn't need start
only when something asks for them.

🧩 **Your apps keep working.** M5's own apps start outside the sandbox, as
they did on stock. `gh0st-helper deb-install` installs a `.deb` for an app
outside its sandbox. `zerospace/tools/compat_check.py` checks an app folder,
`.deb` or `.desktop` file before you put it on the device.

## ⚡ Flash it

You need a CardputerZero, a microSD card of 8 GB or more, and
[Raspberry Pi Imager](https://www.raspberrypi.com/software/) or M5 Imager.
Flashing erases the card.

1. ⬇️ From the [ZeroSpace OS image release](https://github.com/Niclaw456/CardPuterZeroOS/releases/tag/zerospace-image),
   download `zerospace-os-DATE.img.xz`. If it comes in parts
   (`.xz.001`, `.002`), download them all and open `.001` with 7-Zip to join
   them.
2. 🍓 In Raspberry Pi Imager, pick **Raspberry Pi Zero 2 W** as the device,
   then **Use custom** as the OS, and choose the `.img.xz`. Don't unpack it.
3. 💳 Pick the microSD card as the storage. Check its size, because Imager
   erases what you pick.
4. ✍️ When Imager offers OS customisation, set your user name, password and
   Wi-Fi there. ZeroSpace is built on M5's image, which reads them on first
   boot.
5. ✅ Write, and let Imager verify.
6. 🔌 Put the card in the CardputerZero and power it on. The first boot
   grows the card and takes a little longer.

Each release lists the M5 image it was built from and the ZeroSpace version
inside it.

## 🔁 Install on a device you already use

On a CardputerZero running M5's official system, in its terminal:

```sh
cd /tmp && rm -rf zs && mkdir zs && cd zs
curl -LO https://github.com/Niclaw456/CardPuterZeroOS/releases/download/stock-test/zerospace-stock-test.tar.gz
tar xzf zerospace-stock-test.tar.gz && cd zerospace-stock-test && ./install.sh
```

`./trim.sh` adds the boot and RAM changes. `./rollback.sh` puts M5's
launcher back.

## 🔄 Updates

- **ZeroSpace:** Settings > Updates > **Check GitHub**. It compares your
  build with the newest one here and offers **Install ZeroSpace update**.
  Install asks for your password, downloads the bundle, checks it, installs
  it, then offers to restart ZeroSpace. It keeps going if you close Settings.
- **The system:** the same Updates page installs Debian, Raspberry Pi and
  M5Stack updates from the servers M5's system already uses.

Every push to the `zerospace` branch rebuilds the update bundle (the
`stock-test` release). The image rebuilds from that same bundle, so a fresh
card and an updated device run the same build.

## ⌨️ Keys

| Key | Does |
|---|---|
| Enter / Esc | Open / back |
| 4 to 8 | The action named above the key. 8 opens the menu |
| F, Z, X, C or the Fn arrows | Move |
| S | Search |
| Fn+H | Help for the screen in front |
| Fn+K or Alt+Tab | Switch apps |
| Hold Esc | Close the app in front |
| Hold Tab | Lock |
| Tab, then Enter | Unlock |

## 🚧 Status

ZeroSpace OS is a work in progress. It runs on our test device, but it can
still break. Some newer pieces are checked in tests, not yet on a device.
To report a bug, open an issue with the build from Settings > Updates.

## 🛠️ For developers

| Branch | What |
|---|---|
| `zerospace` | ZeroSpace OS. All our work is here. |
| `main` | Gh0st OS from upstream, with updates from this fork's apt repo. |

Our files live in [`zerospace/`](https://github.com/Niclaw456/CardPuterZeroOS/tree/zerospace/zerospace).
Every change to an upstream file is listed in
[`zerospace/docs/CHANGES.md`](https://github.com/Niclaw456/CardPuterZeroOS/blob/zerospace/zerospace/docs/CHANGES.md),
so upstream merges stay easy.

| Workflow | Builds |
|---|---|
| `stock-bundle` | The update bundle, release `stock-test` |
| `zerospace-image` | The flashable image, release `zerospace-image` |
| `os` | Upstream's Gh0st OS image, from `main` |

```sh
cargo test --workspace
cargo build --release --target aarch64-unknown-linux-musl   # static, no cross compiler
cargo run -p gh0st -- shell --sim DIR                       # the shell on any host
python3 zerospace/tools/compat_check.py path/to/app         # will an app run?
```

Gh0st's developer docs apply unchanged: [docs/sdk.md](docs/sdk.md) to write
an app, [docs/design.md](docs/design.md) for the design system and
[docs/updates.md](docs/updates.md) for updates.

## 🙏 Credits

ZeroSpace OS stands on [Gh0st OS](https://github.com/therezor/CardPuterZeroOS)
by [therezor](https://github.com/therezor): the shell, the apps, the SDK and
the panel driver work are theirs. The base system is M5Stack's official
CardputerZero image.

## 📜 Licenses

The Rust code is MIT, see [LICENSE](LICENSE). The panel driver is GPL-2.0,
from M5Stack and Noralf Trønnes. Inter, JetBrains Mono and Terminus are under
the SIL Open Font License, and the Lucide icons, the rocket mark included,
under ISC. The terminal's icons are a subset of Symbols Nerd Font, MIT,
whose icon sets keep their own licences: CC BY 4.0, MIT, Apache-2.0, OFL and
the Unlicense ([assets/fonts/nerd/README.md](assets/fonts/nerd/README.md)).
