//! Settings > ExtPort: Enter switches 5 V on the EXT header and the Grove
//! port, and what an app switched shows once Settings is in front again.

use gh0st_app::testing::Driver;
use gh0st_core::ports::Ports;
use gh0st_settings::app::{Embed, Settings};
use gh0st_settings::model::PageId;
use std::path::{Path, PathBuf};

mod common;
use common::stub_tools;

const LEDS: [&str; 3] = ["ext_5v_out", "grove_5v_out", "grove_fun"];

/// The kernel's switches, off as at boot.
fn leds(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("gh0st-extport-{name}-{}", std::process::id()));
    for led in LEDS {
        std::fs::create_dir_all(root.join(led)).unwrap();
        std::fs::write(root.join(led).join("brightness"), "0").unwrap();
    }
    root
}

/// What each reads: Ext 5V, Grove 5V, the Grove switch.
fn now(root: &Path) -> String {
    LEDS.map(|l| std::fs::read_to_string(root.join(l).join("brightness")).unwrap())
        .concat()
}

fn open(root: &Path) -> Driver {
    stub_tools();
    let page = Settings::embedded(Embed {
        page: PageId::ExtPort,
        label: "ExtPort".into(),
        skip: false,
        done: false,
    });
    let mut d = Driver::new(page.with_ports(Ports::new(root)));
    d.wait(5_000);
    d
}

#[test]
fn enter_switches_each_5v_on_and_off() {
    let root = leds("switch");
    let mut d = open(&root);
    assert_eq!(now(&root), "000", "opening the page switches nothing");
    d.keys("enter");
    assert_eq!(now(&root), "100");
    d.keys("down\nenter");
    assert_eq!(now(&root), "110");
    d.keys("enter");
    assert_eq!(now(&root), "100");
    d.keys("up\nenter");
    assert_eq!(now(&root), "000");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_switch_an_app_changed_shows_on_the_way_back() {
    let root = leds("behind");
    let mut d = open(&root);
    d.pause();
    std::fs::write(root.join("ext_5v_out/brightness"), "1").unwrap();
    d.resume();
    d.keys("enter");
    assert_eq!(now(&root), "000", "it showed on, so Enter turns it off");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_switch_that_fails_says_so() {
    let root = leds("fail");
    let mut d = open(&root);
    std::fs::remove_dir_all(&root).unwrap();
    d.keys("enter");
    assert_eq!(d.toast(), Some("Couldn't switch Ext 5V"));
}

#[test]
fn grove_mode_waits_for_power_and_goes_back_to_uart_with_it() {
    let root = leds("mode");
    let mut d = open(&root);
    d.keys("down\ndown\nenter\nright");
    assert_eq!(now(&root), "000", "no mode without power");
    d.keys("up\nenter\ndown\nright");
    assert_eq!(now(&root), "011");
    d.keys("right");
    assert_eq!(now(&root), "010");
    // Enter lists both, on the one in use.
    d.keys("enter\ndown\nenter");
    assert_eq!(now(&root), "011");
    d.keys("up\nenter");
    assert_eq!(now(&root), "000");
    d.keys("enter");
    assert_eq!(now(&root), "010", "power alone never picks I2C");
    std::fs::remove_dir_all(&root).unwrap();
}
