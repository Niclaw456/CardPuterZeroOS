//! The full list of a choice: Enter on a `‹ value ›` row opens it over the
//! page, the one set checked (docs/design.md, Lists and rows). Up and Down
//! move, Enter or a digit from 1 to 7 picks, Esc or 8 goes back without a
//! change. The pick reaches the page as [`Step::Nth`](crate::Step::Nth) on
//! the choice's command id, as a key from a range would.

use crate::hit::{HitMap, Target};
use crate::menu::Menu;
use gh0st_core::keys::{Key as RawKey, Nav, State, code};
use gh0st_ui::marquee::Marquee;
use gh0st_ui::widgets;
use gh0st_ui::{Canvas, Rect, Theme};
use std::cell::Cell;

/// The list number a picker's rows carry as pointer targets.
pub(crate) const PICK_LIST: u8 = u8::MAX - 1;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Nothing,
    /// Esc: back to the page, or to the menu it came from.
    Back,
    Picked(usize),
}

pub(crate) struct Picker {
    pub owner: usize,
    pub id: u32,
    title: String,
    options: Vec<String>,
    /// The one set now, checked.
    current: Option<usize>,
    sel: usize,
    first: Cell<usize>,
    /// The menu it came from, to go back to.
    pub menu: Option<Menu>,
}

impl Picker {
    pub fn new(
        owner: usize,
        id: u32,
        title: &str,
        options: Vec<String>,
        current: Option<usize>,
        menu: Option<Menu>,
    ) -> Picker {
        let current = current.filter(|&c| c < options.len());
        Picker {
            owner,
            id,
            title: title.into(),
            sel: current.unwrap_or(0),
            options,
            current,
            first: Cell::new(0),
            menu,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.options.is_empty()
    }

    /// Rows past the selection, down or up: as far as a wheel goes.
    pub fn room(&self, down: bool) -> usize {
        match down {
            true => self.options.len().saturating_sub(self.sel + 1),
            false => self.sel,
        }
    }

    pub fn key(&mut self, k: &RawKey) -> Out {
        if k.state == State::Release {
            return Out::Nothing;
        }
        let n = self.options.len();
        if n == 0 {
            return Out::Back;
        }
        match (!k.ctrl && !k.alt).then(|| k.nav(true)).flatten() {
            Some(Nav::Up) => self.sel = (self.sel + n - 1) % n,
            Some(Nav::Down) => self.sel = (self.sel + 1) % n,
            Some(Nav::Left | Nav::Right) => {}
            None if k.state == State::Repeat => {}
            None => match (k.code, k.ch) {
                (code::ESC, _) => return Out::Back,
                (code::ENTER, _) => return Out::Picked(self.sel),
                // 8 is the menu's key: it goes back, as it closes the menu.
                (_, Some('8')) if !k.ctrl && !k.alt && !k.fn_ => return Out::Back,
                // 1 to 7 pick by place, as the rows read.
                (_, Some(c @ '1'..='7')) if !k.ctrl && !k.alt && !k.fn_ => {
                    let i = c as usize - '1' as usize;
                    if i < n {
                        return Out::Picked(i);
                    }
                }
                _ => {}
            },
        }
        Out::Nothing
    }

    /// The list over `panel`, its rows marked in `hits` for a pointer.
    pub fn draw(
        &self,
        c: &mut Canvas,
        t: &Theme,
        panel: Rect,
        hits: &mut HitMap,
        slide: Option<&Marquee>,
    ) {
        let p = widgets::PickList {
            title: &self.title,
            options: &self.options,
            sel: self.sel,
            current: self.current,
            first: self.first.get(),
        };
        let (first, rows) = widgets::pick_list(c, t, panel, &p, slide);
        self.first.set(first);
        for (i, r) in rows {
            let at = self.sel;
            hits.add(
                r,
                Target::Row {
                    list: PICK_LIST,
                    i,
                    at,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: u16, ch: Option<char>) -> RawKey {
        RawKey {
            code,
            state: State::Press,
            ch,
            text: ch,
            shift: false,
            ctrl: false,
            alt: false,
            fn_: false,
        }
    }

    fn picker() -> Picker {
        let opts = ["Never", "Ask once", "Always"].map(String::from).to_vec();
        Picker::new(0, 7, "Root access", opts, Some(1), None)
    }

    #[test]
    fn it_opens_on_the_one_set_and_picks_by_enter_or_digit() {
        let mut p = picker();
        assert_eq!(p.key(&key(code::ENTER, None)), Out::Picked(1));
        assert_eq!(p.key(&key(0, Some('3'))), Out::Picked(2));
        assert_eq!(p.key(&key(0, Some('7'))), Out::Nothing, "no seventh");
        assert_eq!(p.key(&key(0, Some('8'))), Out::Back, "8 as the menu's key");
        assert_eq!(p.key(&key(code::ESC, None)), Out::Back);
    }

    #[test]
    fn a_missing_current_starts_at_the_top() {
        let p = Picker::new(0, 7, "x", vec!["a".into()], Some(5), None);
        assert_eq!(p.sel, 0);
        assert_eq!(p.current, None);
    }
}
