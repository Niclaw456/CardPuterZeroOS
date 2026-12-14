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

## The front page

- `README.md`: ZeroSpace's, in place of Gh0st OS's (which credits it).
  Take upstream's README changes by hand, or keep ours on merge.

## New files only

- `packaging/palettes/NOVA.palette`: the NOVA theme. It passes upstream's own
  readability test (`cargo test -p gh0st-ui shipped_schemes`).
- `crates/gh0st/src/deb.rs`: deb-install's intake and engine.
- `packaging/systemd/deb/`: its unit and tmpfiles.
- `zerospace/`: tools and docs.
