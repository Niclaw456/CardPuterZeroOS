# deb-install

Installs a `.deb` from the user's own folders, as root, after the user's
password. It is the door File Commander uses in place of `sudo apt install`.

## Who can use it

An app outside its sandbox. A sandboxed app can't reach `pkexec`, so it
can't reach the helper (`docs/isolation.md`). In Settings > Apps, switch
Isolation off for the app. The password is the only guard: a package runs
scripts as root, so this is as strong as sudo.

## Call it

```sh
pkexec /usr/libexec/gh0st-helper deb-install [--update] /full/path/app.deb
```

- `--update` runs `apt update` first, so missing dependencies can be found.
- The password goes on stdin as one line. Never in the arguments.
- Inside the 5 minutes after a right password, the call needs no password.
  The grace holds for the same calling process only.

The call returns as soon as the install is queued. Exit codes:

| Code | Meaning |
|---|---|
| 0 | Queued. Read the log for progress. |
| 1 | Refused. The last stderr line says why. |
| 2 | Usage. The path is not an absolute `.deb`. |
| 10 | Password needed. |
| 11 | Wrong password. |
| 12 | Locked. stderr says for how many seconds. |

Refusals you may see: `an install is running`, `that is not a Debian
package`, `that package is for amd64, this device is arm64`, `that file is
too big` (over 512 MB), `no space left on the card`, `not during setup`.

## What the helper checks

1. The path is absolute, ends in `.deb`, has no control characters.
2. It opens the file with the user's own rights, so root never reads a
   file the user can't.
3. It is a regular file of at most 512 MB. It is copied into root's cache,
   so the user can't swap it after the checks.
4. It starts with the `ar` header, `dpkg-deb` can read it, its package name
   and version are valid, and its architecture is `all` or the device's.
5. No other install runs.

## Follow the install

`gh0st-deb.service` runs the install in its own unit, so a package that
restarts the shell, or closes your app, never cuts dpkg off.

| File | What |
|---|---|
| `/run/gh0st-deb/log` | apt's output, readable by all. |
| `/run/gh0st-deb/rc` | Appears when the job ends. Holds the exit code. |

The log has the same shape `apt-get -o APT::Status-Fd=1` gives, plus a
`$ ` line before each step: `$ dpkg --configure -a` (only if an earlier
install was cut off), `$ apt update` (with `--update`), `$ apt install
./NAME`. Progress lines are `dlstatus:` and `pmstatus:`. A step that
starts a `$ ` line resets a progress bar.

The old `rc` and log go when the next job starts. Wait for `rc` to appear
before you call again. If the unit can't start, `rc` never appears: stop
waiting when neither the log nor `rc` shows within 30 seconds. A job that
nobody took within 2 minutes is dropped, so the next call goes through.

## What package scripts see

The job runs as `sudo apt install` would: `SUDO_USER`, `SUDO_UID`,
`SUDO_GID` and `SUDO_COMMAND` are set to the user who asked. `HOME` is
`/root`. `DEBIAN_FRONTEND` is `noninteractive`. Config files the user
changed stay as they are.

## Files in the repo

- `crates/gh0st/src/deb.rs`: the intake and the engine, with tests.
- `crates/gh0st/src/helper.rs`: the verb.
- `packaging/systemd/deb/`: the unit and its folders.

## Not covered yet

Removing a package, `dpkg --configure -a` on its own, USB mode and the
web page's root file jobs are separate verbs, still to come.
