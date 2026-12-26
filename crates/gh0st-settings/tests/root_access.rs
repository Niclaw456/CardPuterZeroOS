//! Settings > Apps > an app > Root access: Ask once by default. Never
//! blocks the app's sudo at once, with no dialog; Always warns first.
//! Enter lists all three. A
//! logging pkexec stands in for the helper, which here writes no list.

use std::os::unix::fs::PermissionsExt;

use gh0st_app::testing::Driver;
use gh0st_settings::app::{Embed, Settings};
use gh0st_settings::model::PageId;

mod common;
use common::stub_tools;

#[test]
fn root_access_asks_by_default_and_never_blocks_at_once() {
    stub_tools();
    let dir = std::env::temp_dir().join(format!("gh0st-settings-root-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for sub in ["ours", "stock", "bin"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(
        dir.join("stock/zero-net-mon.desktop"),
        "[Desktop Entry]\nType=Application\nName=Zero Net Mon\nExec=/bin/sh -c x\n",
    )
    .unwrap();
    let log = dir.join("log");
    let pkexec = dir.join("bin/pkexec");
    std::fs::write(
        &pkexec,
        format!("#!/bin/sh\necho \"$*\" >> {}\nexit 0\n", log.display()),
    )
    .unwrap();
    std::fs::set_permissions(&pkexec, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        dir.join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    // SAFETY: this test binary runs this one test, before any thread reads
    // the environment.
    unsafe {
        std::env::set_var("PATH", path);
        std::env::set_var("GH0ST_APPS_OURS", dir.join("ours"));
        std::env::set_var("GH0ST_APPS_STOCK", dir.join("stock"));
        std::env::set_var("GH0ST_ICON_ROOT", dir.join("icons"));
    }
    let mut d = Driver::new(Settings::embedded(Embed {
        page: PageId::App("zero-net-mon.desktop".into()),
        label: "Apps".into(),
        skip: false,
        done: false,
    }));
    d.wait(5_000);
    let ran = || std::fs::read_to_string(&log).unwrap_or_default();
    // Root access is the row above ZeroSpace's Uninstall: one step left of
    // Ask once is Never.
    d.keys(&"down\n".repeat(30));
    d.keys("up");
    assert!(d.lint().is_empty(), "{:?}", d.lint());
    d.keys("left").jobs(2_000);
    assert_eq!(d.dialog(), None, "no warning: blocking is safe");
    assert!(
        ran().contains("gh0st-helper root zero-net-mon never"),
        "{}",
        ran()
    );
    // The helper wrote no list, so it reads Ask once again. One step right
    // is Always: a warning first, and nothing run yet.
    d.keys("right").jobs(500);
    assert!(d.dialog().is_some(), "Always warns first");
    assert!(!ran().contains(" always"), "{}", ran());
    d.keys("esc").jobs(500);
    assert_eq!(d.dialog(), None);
    // Enter: the full list, on Ask once. Esc changes nothing; 1 is Never.
    let before = ran();
    d.keys("enter\nesc").jobs(500);
    assert_eq!(ran(), before, "Esc picks nothing");
    d.keys("enter\n3").jobs(500);
    assert!(d.dialog().is_some(), "Always from the list warns too");
    d.keys("esc\nenter\n1").jobs(2_000);
    assert_eq!(ran().matches(" never").count(), 2, "{}", ran());
    let _ = std::fs::remove_dir_all(&dir);
}
