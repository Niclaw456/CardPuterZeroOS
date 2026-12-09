//! A pointer in the terminal: the wheel scrolls back through history, and
//! the keys printed on the bars take a press. Programs get no mouse yet.

use gh0st_app::Target;
use gh0st_app::gfx::Rect;
use gh0st_app::testing::Driver;
use gh0st_core::keys::code;
use gh0st_term::app::{Options, Term};

fn term(script: &str) -> Driver {
    let opts = Options {
        command: Some(vec!["/bin/sh".into(), "-c".into(), script.into()]),
        sysplause: false,
        dir: None,
    };
    let mut d = Driver::new(Term::new(opts));
    d.pump(300);
    d
}

fn copied(d: &Driver) -> String {
    String::from_utf8_lossy(d.clipboard().unwrap_or_default()).into_owned()
}

/// Where the frame marks `want`.
fn spot(d: &mut Driver, want: Target) -> Option<Rect> {
    d.hits()
        .into_iter()
        .find(|(_, t)| *t == want)
        .map(|(r, _)| r)
}

fn press(d: &mut Driver, r: Rect) {
    d.click(r.x + r.w / 2, r.y + r.h / 2);
    d.pump(50);
}

fn out(name: &str) -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!("gh0st-term-ptr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_file(&p);
    p
}

const LINES: &str = "i=1; while [ $i -le 60 ]; do echo line$i; i=$((i+1)); done";

#[test]
fn the_wheel_scrolls_back_and_never_reaches_the_program() {
    let o = out("wheel");
    let mut d = term(&format!(
        "{LINES}; stty raw -echo; exec cat > '{}'",
        o.display()
    ));
    assert_eq!(spot(&mut d, Target::Key(code::ESC)), None, "typing: no bar");
    // Down at the live screen does nothing.
    d.wheel(100, 80, 2).pump(50);
    assert_eq!(spot(&mut d, Target::Key(code::ESC)), None);
    // Up enters scroll mode: its bar's keys show, three rows a notch.
    d.wheel(100, 80, -7).pump(50);
    assert!(
        spot(&mut d, Target::Key(code::ESC)).is_some(),
        "scroll mode"
    );
    assert!(d.lint().is_empty(), "{:?}", d.lint());
    // The head starts at the top of the view, back in history. Copying
    // goes back to typing and the live screen.
    let n = |d: &Driver| {
        copied(d)
            .trim_start_matches("line")
            .parse::<i32>()
            .unwrap_or(0)
    };
    d.keys("v\nl\nenter");
    let seven = n(&d);
    assert!(seven > 0, "{}", copied(&d));
    d.wheel(100, 80, -6).pump(50).keys("v\nl\nenter");
    assert_eq!(n(&d), seven + 3, "a notch is three rows");
    d.wheel(100, 80, -8).wheel(100, 80, 1).pump(50);
    d.keys("v\nl\nenter");
    assert_eq!(n(&d), seven, "eight notches up, one down");
    d.pump(100);
    assert_eq!(std::fs::read(&o).unwrap_or_default(), b"", "nothing typed");
    let _ = std::fs::remove_file(&o);
}

#[test]
fn a_find_runs_from_the_keys_on_its_bar() {
    let mut d = term(r"printf 'alpha beta\r\ngamma delta\r\n'; exec cat");
    d.keys("fn+space\nn\ntype alp");
    let enter = spot(&mut d, Target::Key(code::ENTER)).expect("the find bar marks Enter");
    press(&mut d, enter);
    assert!(d.lint().is_empty(), "{:?}", d.lint());
    // Done with find: select mode starts on the match.
    d.keys("esc\nv\nl\nenter");
    assert_eq!(copied(&d), "alpha beta");
}

#[test]
fn esc_on_scroll_mode_s_bar_goes_back_to_typing() {
    let o = out("esc");
    let mut d = term(&format!("stty raw -echo; exec cat > '{}'", o.display()));
    d.keys("fn+space");
    let esc = spot(&mut d, Target::Key(code::ESC)).expect("scroll mode's bar marks Esc");
    press(&mut d, esc);
    assert_eq!(spot(&mut d, Target::Key(code::ESC)), None, "typing again");
    d.keys("type hi").pump(200);
    assert_eq!(std::fs::read(&o).unwrap_or_default(), b"hi");
    let _ = std::fs::remove_file(&o);
}

/// The middle of the cell at `col`, `row` of the text on screen.
fn cell(d: &mut Driver, col: i32, row: i32) -> (i32, i32) {
    let g = spot(d, Target::Raw(1)).expect("the text is marked");
    let c = gh0st_app::gfx::cells::CellGrid::sized(0);
    (g.x + col * c.cw + c.cw / 2 + 1, g.y + row * c.ch + c.ch / 2)
}

#[test]
fn a_mouse_drag_selects_and_select_mode_copies_it() {
    let mut d = term(r"printf 'alpha beta\r\ngamma delta\r\n'; exec cat");
    let (x, y) = cell(&mut d, 0, 0);
    // A click alone selects nothing.
    d.click(x, y).pump(50);
    assert_eq!(spot(&mut d, Target::Key(code::ESC)), None, "still typing");
    let (x2, y2) = cell(&mut d, 4, 1);
    d.press(x, y).move_to(x2, y2).release(x2, y2).pump(50);
    let enter = spot(&mut d, Target::Key(code::ENTER));
    assert!(enter.is_some(), "select mode's bar: {:?}", d.hits());
    assert!(d.lint().is_empty(), "{:?}", d.lint());
    d.keys("enter");
    assert_eq!(copied(&d), "alpha beta\ngamma");
    // The right button opens the menu while typing too; the middle closes it.
    d.keys(&format!("rclick {x} {y}"));
    assert!(d.menu_open());
    d.keys(&format!("mclick {x} {y}"));
    assert!(!d.menu_open());
}

#[test]
fn a_mouse_held_past_the_top_selects_back_through_history() {
    let mut d = term(&format!("{LINES}; exec cat"));
    let (x, y) = cell(&mut d, 0, 3);
    d.press(x, y).move_to(x, y - 40);
    let top = spot(&mut d, Target::Raw(1)).expect("text");
    d.move_to(x, top.y - 4).wait(400);
    // Past a toast's time, nothing wakes: the edge's timer went too.
    d.release(x, top.y - 4).wait(5000);
    assert_eq!(
        d.idle_wakes(3000),
        0,
        "the edge's timer went with the press"
    );
    d.keys("enter");
    let lines = copied(&d).lines().count();
    assert!(lines > 8, "ten rows a 400 ms, and more: {lines}");
}

#[test]
fn a_finger_drag_scrolls_as_the_wheel_does() {
    let head = |touch: bool| {
        let o = out(&format!("touch-{touch}"));
        let mut d = term(&format!(
            "{LINES}; stty raw -echo; exec cat > '{}'",
            o.display()
        ));
        let (x, y) = cell(&mut d, 2, 2);
        let ch = gh0st_app::gfx::cells::CellGrid::sized(0).ch;
        if touch {
            d.keys(&format!(
                "touch press {x} {y}\ntouch move {x} {}\ntouch release {x} {}",
                y + 6 * ch + 2,
                y + 6 * ch + 2
            ));
        } else {
            d.wheel(x, y, -2);
        }
        d.pump(50);
        assert!(
            spot(&mut d, Target::Key(code::ESC)).is_some(),
            "scroll mode"
        );
        d.keys("v\nl\nenter").pump(100);
        assert_eq!(std::fs::read(&o).unwrap_or_default(), b"", "nothing typed");
        copied(&d)
    };
    assert_eq!(head(true), head(false), "six rows each");
}
