//! Enter on a choice opens its full list, and a pick sets that value:
//! on the settings page and on the menu's Grid row.

use gh0st_app::testing::Driver;
use gh0st_core::config::Config;
use gh0st_term::app::{Options, Term};
use gh0st_term::prefs::{Prefs, key};

fn config(d: &Driver) -> Config {
    Config::load(&d.home().with_file_name("config.json"))
}

#[test]
fn a_settings_choice_opens_its_list_and_a_pick_saves() {
    let mut d = Driver::new(Prefs::new());
    d.wait(100);
    // Down to Cursor, then Enter: the list opens on block, nothing saved.
    d.keys("fn+x\nfn+x\nfn+x\nfn+x\nfn+x\nenter");
    assert_eq!(config(&d).get_str(key::CURSOR), None);
    // Bar is the third.
    d.keys("3");
    assert_eq!(config(&d).get_str(key::CURSOR), Some("bar"));
    // Right still steps, wrapping to block.
    d.keys("fn+c");
    assert_eq!(config(&d).get_str(key::CURSOR), Some("block"));
    assert!(d.lint().is_empty(), "{:?}", d.lint());
}

#[test]
fn a_switch_row_still_flips_on_enter() {
    let mut d = Driver::new(Prefs::new());
    d.wait(100);
    d.keys("fn+x\nfn+x\nfn+x\nenter");
    assert_eq!(config(&d).get_bool(key::BAR), Some(false));
}

#[test]
fn a_grid_pick_sets_it_and_the_one_set_changes_nothing() {
    let opts = Options {
        command: Some(vec!["/bin/sh".into(), "-c".into(), "exec cat".into()]),
        sysplause: false,
        dir: None,
    };
    let mut d = Driver::new(Term::new(opts));
    d.pump(300);
    // The menu's fifth row is Grid. Magnify is set and first.
    let grid = "esc\nfn+x\nfn+x\nfn+x\nfn+x\nenter";
    d.keys(grid);
    assert!(!d.menu_open(), "the list stands in for the menu");
    d.keys("1").pump(100);
    assert!(!d.menu_open());
    assert_eq!(config(&d).get_str(key::MODE), None, "Magnify was set");
    assert!(!d.toast().is_some_and(|t| t.starts_with("Magnify")));
    d.keys(grid).keys("2").pump(100);
    assert_eq!(config(&d).get_str(key::MODE), Some("fit"));
    assert!(d.toast().is_some_and(|t| t.starts_with("Fit")));
}
