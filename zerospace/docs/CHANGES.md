# Changes to upstream files

Every edit to a file upstream owns is listed here. Read this list when you
merge upstream's changes into `zerospace`: these are the places a conflict
can come from.

## deb-install (see `DEB_INSTALL.md`)

- `crates/gh0st/src/helper.rs`: the `deb-install` verb. A doc line, the
  `DebInstall` variant, its `gated` line, two `parse` lines, one arm in
  `act`, `caller_uid`, the usage line, a test, and `passwd` is `pub(crate)`.
- `crates/gh0st/src/main.rs`: `mod deb;` and the `deb` program.
- `os/packages/gh0st/stage.sh`: installs the unit and its folders.
- `os/packages/gh0st/DEBIAN/postinst`: `gh0st-deb.conf` joins the
  tmpfiles line.
- `scripts/deploy.sh`: copies and installs the unit like the Store's.

## Start at boot

- `crates/gh0st-core/src/startup.rs` (new) and its `pub mod` line in
  `lib.rs`: the scan of app units.
- `crates/gh0st/src/helper.rs`: the `boot` verb. Its variant, `gated` line,
  `parse` arm, `act` arm, `fn boot`, the `startup` import and tests.
- `crates/gh0st-settings`: `PageId::Startup`, `Setting::Boot`, its icon,
  `State.boot`, the System row and page, `scan_boot`, the toggle, the
  helper's result, the details panel, a test and a mockup.
- `crates/gh0st-shell/src/run.rs`: `start_services` before a launch, its
  `JobKind::BootStart`, and the `startup` import. The helper's `boot-start`
  verb starts only what `/var/lib/gh0st/boot-off` lists.

## Bluetooth keeps its off

- Settings writes `gh0st.bluetooth` (`config.rs`, `app.rs`). The session
  blocks the radio at its start, and when an adapter powers on within 180 s
  of boot against that off (`rfkill::hold_bluetooth_off`, `bluetooth.rs`).

## The Terminal's Web UI

- Was "Phone". `gh0st-term --web` takes the next free port when 8080 is
  busy, and leaves `port N` or `error ...` in `$XDG_RUNTIME_DIR/gh0st-term-web`
  for the page (`src/phone.rs`, `web::Status`). Port in its menu is
  `gh0st.term.web_port`. Its messages wrap now.

## Merge of Gh0st OS v0.7.2

- Conflicts: README kept ours, with ExtPort and Root access added.
  Terminal settings: their list, plus our "Esc goes to programs" row 8.
  Camera: their lists on every choice, with our 26 looks and Time-lapse.
  Desktop scale: their `pick`, our live `set_scale` (no "next start" toast).
  Pop-ups: their three rolling lines replace our two. Helper: both
  `alsa-store` and their store mirror. Runtime: our `Menu` and their
  `Choose`. Settings tests: Uninstall stays under Root access, and the
  main list has 14 rows without ports.
- Ports: their ExtPort page and `gh0st_core::ports` switch the 5 V (no
  password, Grove off I2C first). Our "USB and ports" rows went; the page
  is "USB and HDMI". `gh0st-helper port save` (was `port grove|ext on|off`)
  writes the udev rule after each switch, so ZeroSpace keeps them over a
  restart.
- `install-system.sh`: Root access's socket, shim and tmpfiles; its sudoers
  file only in `/usr/share`, turned on by `zerospace-sudo-asks` (new). The
  CYW43439's radio sharing file, made from the device's own, under the
  board's name. `stock-bundle.yml` packs `root/`.

## Bluetooth in Network details, whole short values

- `crates/gh0st-settings/src/bluez.rs`: the adapter's `address` and its
  getter. `app.rs` copies it to `State.bt_address`.
- `crates/gh0st-settings/src/model/pages.rs`: `bt_info` under `net_info`,
  `State.bt_address`, and a test. The mockups name the Xbox pad.
- `crates/gh0st-ui/src/widgets.rs`: `row_body`'s `value_max` keeps a value
  up to `SHORT_VALUE` (84 px) whole, so the label is cut instead.

## The front page

- `README.md`: ZeroSpace's, in place of Gh0st OS's (which credits it).
  Take upstream's README changes by hand, or keep ours on merge.

## New files only

- `packaging/palettes/NOVA.palette`: the NOVA theme. It passes upstream's own
  readability test (`cargo test -p gh0st-ui shipped_schemes`).
- `crates/gh0st/src/deb.rs`: deb-install's intake and engine.
- `packaging/systemd/deb/`: its unit and tmpfiles.
- `zerospace/`: tools and docs.
