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
    // SAFETY: this test binary runs one test, so nothing reads HOME meanwhile.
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
    d.keys("fn+v\nf\nl\ns");
    assert_eq!(d.toast(), Some("Saved to the copy bank"));
    let file = home.join(".local/share/spaceterm/bank.json");
    let bank = Bank::open(file.clone());
    assert_eq!(bank.entries.len(), 1);
    assert_eq!(bank.entries[0].text, "gamma delta");

    d.keys("fn+space\ny");
    assert_eq!(d.title(), "Copy bank");
    // A list learns its rows when drawn.
    d.wait(50);
    d.keys("enter");
    d.pump(200);
    assert_ne!(d.title(), "Copy bank");
    assert_eq!(Bank::open(file).entries[0].uses, 1);
    std::fs::remove_dir_all(&home).unwrap();
}
