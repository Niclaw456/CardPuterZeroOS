//! The copy bank: `s` in select mode saves the selection to SpaceTerm's
//! bank file, and Enter on the bank's page pastes it.

use gh0st_app::testing::Driver;
use gh0st_term::app::{Options, Term};
use gh0st_term::bank::Bank;

#[test]
fn save_from_select_mode_then_paste_from_the_bank() {
    let home = std::env::temp_dir().join(format!("gh0st-term-bank-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: the other test here reads no HOME of its own.
    unsafe { std::env::set_var("HOME", &home) };
    let opts = Options {
        command: Some(vec![
            "/bin/sh".into(),
            "-c".into(),
            r"printf 'alpha beta\r\ngamma delta\r\n'; exec cat".into(),
        ]),
        sysplause: false,
        dir: None,
    };
    let mut d = Driver::new(Term::new(opts));
    d.pump(300);
    d.keys("fn+v\nf\nl");
    if let Some(dir) = std::env::var_os("GH0ST_SHOTS") {
        d.save(&std::path::Path::new(&dir).join("select.png"))
            .unwrap();
    }
    d.keys("b");
    assert_eq!(d.toast(), Some("Saved to the copy bank"));
    let file = home.join(".local/share/spaceterm/bank.json");
    let bank = Bank::open(file.clone());
    assert_eq!(bank.entries.len(), 1);
    assert_eq!(bank.entries[0].text, "gamma delta");

    d.keys("fn+y");
    assert_eq!(d.title(), "Copy bank");
    // A list learns its rows when drawn.
    d.wait(50);
    d.keys("enter");
    d.pump(200);
    assert_ne!(d.title(), "Copy bank");
    assert_eq!(Bank::open(file).entries[0].uses, 1);
    std::fs::remove_dir_all(&home).unwrap();
}

#[test]
fn the_phone_page_opens_from_scroll_mode() {
    let opts = Options {
        command: Some(vec!["/bin/sh".into(), "-c".into(), "exec cat".into()]),
        sysplause: false,
        dir: None,
    };
    let mut d = Driver::new(Term::new(opts));
    d.pump(200);
    d.keys("fn+space\na");
    assert_eq!(d.title(), "Web UI");
    d.pump(500);
    assert!(d.lint().is_empty(), "{:?}", d.lint());
}

#[test]
fn the_phone_page_shows_a_qr_code_when_on() {
    let mut d = Driver::new(gh0st_term::phone::Phone::showing_on(
        "192.168.1.42",
        8080,
        "abcd-efgh",
    ));
    d.pump(100);
    assert!(d.lint().is_empty(), "{:?}", d.lint());
    if let Some(dir) = std::env::var_os("GH0ST_SHOTS") {
        d.save(&std::path::Path::new(&dir).join("phone.png"))
            .unwrap();
    }
}
