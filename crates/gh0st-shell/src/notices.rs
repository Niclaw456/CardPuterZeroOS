//! The notifications panel: every notice, newest first, opened from 5 in
//! the switcher or from home's menu. The cursor's notice grows to show all
//! its text; Up and Down scroll a text longer than its row, then move on.
//! Enter opens the notice's app, 8 or Del clears one, 4 held clears them
//! all (as in the switcher), Esc goes back.

use crate::hold::{HeldKey, HoldTick};
use crate::home::{self, Icon, Size};
use gh0st_core::notify::{self, Notice};
use gh0st_ui::Canvas;
use gh0st_ui::geom::Rect;
use gh0st_ui::text;
use gh0st_ui::theme::Theme;
use gh0st_ui::widgets::{self, Chip, Look, Message, Status};
use std::ops::Range;

/// A notice with the app it came from, as home shows that app.
#[derive(Clone)]
pub struct Row {
    pub notice: Notice,
    /// The app's name, or the poster's when no app answers to it.
    pub name: String,
    pub icon: Icon,
}

impl Row {
    /// What goes under the title: the body, or the app's name without one.
    fn note(&self) -> &str {
        if self.notice.body.is_empty() {
            &self.name
        } else {
            &self.notice.body
        }
    }
}

#[derive(Default)]
pub struct Panel {
    rows: Vec<Row>,
    selected: usize,
    top: usize,
    hold: HeldKey,
    /// The cursor's notice, wrapped. [`Panel::lay`] keeps it.
    grown: Grown,
    /// The first line of its body on screen.
    line: usize,
    /// The rows of the last frame and where each sat.
    drawn: Vec<(usize, Rect)>,
    /// Where the row under the pointer was when pressed: it may move as it
    /// grows.
    pressed: Option<Rect>,
    /// The press is on text that scrolls, so a drag scrolls that.
    on_text: bool,
    /// That drag has moved the text: it stays on it.
    text_moved: bool,
    /// The first row and the first line on screen at the press.
    from: (usize, usize),
}

/// The lines of the cursor's notice.
#[derive(Default)]
struct Grown {
    title: Vec<String>,
    body: Vec<String>,
}

impl Panel {
    /// New rows, keeping the cursor on the same notice.
    pub fn set(&mut self, rows: Vec<Row>) {
        let keep = self.selected().map(|r| r.notice.id());
        self.rows = rows;
        let kept = keep.and_then(|id| self.rows.iter().position(|r| r.notice.id() == id));
        if kept.is_none() {
            self.line = 0;
        }
        self.selected = kept.unwrap_or(0);
        // A press before the next frame would land on the wrong one.
        self.drawn.clear();
        if self.rows.is_empty() {
            self.hold.cancel();
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn selected(&self) -> Option<&Row> {
        self.rows.get(self.selected)
    }

    /// Back to the newest, as the panel opens.
    pub fn reset(&mut self) {
        self.selected = 0;
        self.top = 0;
        self.line = 0;
        self.hold.cancel();
    }

    /// Up or Down: a page of the notice's text while it has more that way,
    /// then the next notice, from its first line.
    pub fn move_by(&mut self, t: &Theme, d: i32) {
        self.hold.cancel();
        let n = self.rows.len() as i32;
        if n == 0 {
            return;
        }
        self.lay(t);
        let end = self.last_line(t);
        // One line stays, to read on from.
        let page = (self.window(t) - 1).max(1);
        if d > 0 && self.line < end {
            self.line = (self.line + page).min(end);
        } else if d < 0 && self.line > 0 {
            self.line = self.line.saturating_sub(page);
        } else {
            self.go((self.selected as i32 + d).clamp(0, n - 1) as usize);
        }
    }

    /// The cursor to row `i`. Its text starts at the top.
    fn go(&mut self, i: usize) {
        if i != self.selected {
            self.selected = i;
            self.line = 0;
        }
    }

    /// Wraps the cursor's notice as `t` draws it. Call it before anything
    /// that asks how tall a row is.
    fn lay(&mut self, t: &Theme) {
        let w = widgets::body(t).w - 2 * t.m.margin - text_x(t) - 8;
        // The title ends before the age, at its widest.
        let age = t.f.small.measure("59 min") + 8;
        self.grown = self
            .rows
            .get(self.selected)
            .map_or(Grown::default(), |r| Grown {
                title: text::fold(t.f.body_bold, &r.notice.title, w - age),
                body: text::fold(t.f.small, r.note(), w),
            });
        self.line = self.line.min(self.last_line(t));
    }

    /// How many lines of the cursor's body its row shows: all, or as many
    /// as the screen holds.
    fn window(&self, t: &Theme) -> usize {
        let room = widgets::body(t).h - row_h(t) - more(self.grown.title.len()) * t.m.line_h;
        let lines = 1 + (room / t.m.tight_h).max(0) as usize;
        self.grown.body.len().min(lines)
    }

    fn last_line(&self, t: &Theme) -> usize {
        self.grown.body.len() - self.window(t)
    }

    /// A press at `(x, y)`: the notice there, as the last frame drew it.
    /// Call it before [`Panel::select`] grows the row.
    pub fn press(&mut self, t: &Theme, x: i32, y: i32) -> Option<usize> {
        let found = self.drawn.iter().find(|(_, r)| r.contains(x, y)).copied();
        self.pressed = found.map(|(_, r)| r);
        self.from = (self.top, self.line);
        self.text_moved = false;
        self.on_text = found.is_some_and(|(i, _)| i == self.selected) && self.last_line(t) > 0;
        found.map(|(i, _)| i)
    }

    /// Whether a release at `(x, y)` is still on the row that was pressed.
    pub fn on_pressed(&self, x: i32, y: i32) -> bool {
        self.pressed.is_some_and(|r| r.contains(x, y))
    }

    /// The rows on screen and where each sits.
    fn rects(&self, t: &Theme) -> Vec<(usize, Rect)> {
        let list = self.list(t);
        let mut y = list.y;
        let mut rects = Vec::new();
        for i in self.top..self.rows.len() {
            let h = self.height(t, i);
            if y + h > list.bottom() {
                break;
            }
            rects.push((i, Rect::new(t.m.margin, y, list.w - 2 * t.m.margin, h)));
            y += h;
        }
        rects
    }

    /// The part of the body that rows fill: whole collapsed rows, centred,
    /// or all of it while one is grown, so a neighbour stays in view where
    /// it can.
    fn list(&self, t: &Theme) -> Rect {
        let b = widgets::body(t);
        if self.height(t, self.selected) > row_h(t) {
            return b;
        }
        let h = Self::rows_on_screen(t) as i32 * row_h(t);
        Rect::new(0, b.y + (b.h - h) / 2, b.w, h)
    }

    fn height(&self, t: &Theme, i: usize) -> i32 {
        if i != self.selected {
            return row_h(t);
        }
        row_h(t) + more(self.grown.title.len()) * t.m.line_h + more(self.window(t)) * t.m.tight_h
    }

    /// Whether rows `from..=to` all fit on screen.
    fn fits(&self, t: &Theme, from: usize, to: usize) -> bool {
        (from..=to).map(|i| self.height(t, i)).sum::<i32>() <= self.list(t).h
    }

    /// Scrolls so the cursor's row is whole, with no room left under the
    /// last row while there are rows above.
    fn follow(&mut self, t: &Theme) {
        self.lay(t);
        let Some(last) = self.rows.len().checked_sub(1) else {
            self.top = 0;
            return;
        };
        self.top = self.top.min(self.selected);
        while self.top < self.selected && !self.fits(t, self.top, self.selected) {
            self.top += 1;
        }
        while self.top > 0 && self.fits(t, self.top - 1, last) {
            self.top -= 1;
        }
    }

    /// The cursor's notice, counted from the newest.
    pub fn index(&self) -> usize {
        self.selected
    }

    /// Puts the cursor on notice `i`, as a click does.
    pub fn select(&mut self, i: usize) {
        self.hold.cancel();
        self.go(i.min(self.rows.len().saturating_sub(1)));
    }

    /// How far a drag goes for one notice, or for one line of its text.
    pub fn pitch(&self, t: &Theme) -> i32 {
        if self.on_text { t.m.tight_h } else { row_h(t) }
    }

    /// The drag since [`Panel::press`] moved the list, or the text it is
    /// on, `steps` on: the cursor stays on a notice on screen. True when
    /// anything moved.
    pub fn scroll_to(&mut self, t: &Theme, steps: i32) -> bool {
        let n = self.rows.len();
        if n == 0 {
            return false;
        }
        self.lay(t);
        let was = (self.top, self.selected, self.line);
        if self.on_text {
            let end = self.last_line(t);
            let edge = if steps > 0 { end } else { 0 };
            if steps != 0 && !self.text_moved && self.line == edge {
                // Pulled on past the text's own end: the list's turn, from
                // the next step, as this one counts lines.
                self.on_text = false;
                return false;
            }
            self.line = (self.from.1 as i64 + steps as i64).clamp(0, end as i64) as usize;
            let moved = self.line != was.2;
            self.text_moved |= moved;
            return moved;
        }
        let want = self.from.0 as i64 + steps as i64;
        let per = Self::rows_on_screen(t);
        let last = n.saturating_sub(per) as i64;
        self.top = want.clamp(0, last) as usize;
        self.go(self
            .selected
            .clamp(self.top, (self.top + per - 1).min(n - 1)));
        self.lay(t);
        // Grown, it may not fit this far down.
        if !self.fits(t, self.top, self.selected) {
            self.go(self.top);
            self.lay(t);
        }
        // A grown row pushes the last ones off: the drag goes on to them.
        if want > last && !self.fits(t, self.top, n - 1) {
            self.top = want.min(n as i64 - 1) as usize;
            self.go(self.selected.max(self.top));
        }
        self.follow(t);
        self.hold.cancel();
        (self.top, self.selected, self.line) != was
    }

    /// Starts the hold that clears every notice, while key `code` is down.
    pub fn hold_all(&mut self, code: u16, now: u64) {
        if !self.rows.is_empty() {
            self.hold.start(code, now);
        }
    }

    pub fn holding(&self) -> bool {
        self.hold.holding()
    }

    pub fn cancel_hold(&mut self) {
        self.hold.cancel();
    }

    pub fn let_go(&mut self, code: u16) -> bool {
        self.hold.let_go(code)
    }

    pub fn hold_at(&self) -> Option<u64> {
        self.hold.at()
    }

    pub fn hold_tick(&mut self, now: u64) -> HoldTick {
        self.hold.tick(now)
    }

    fn rows_on_screen(t: &Theme) -> usize {
        (widgets::body(t).h / row_h(t)).max(1) as usize
    }

    pub fn draw(&mut self, c: &mut Canvas, t: &Theme, status: &Status, now_secs: u64) {
        c.clear(widgets::body(t), t.c.bg);
        widgets::status_bar(c, t, status);
        let none = Chip::default();
        self.follow(t);
        self.drawn = self.rects(t);
        if self.rows.is_empty() {
            let m = Message {
                icon: "bell",
                tone: None,
                text: "No notifications",
                note: "Apps and updates leave them here",
                keys: &[],
            };
            widgets::message(c, t, widgets::body(t), &m);
            widgets::action_bar(c, t, &[none; 5]);
            return;
        }
        for &(i, r) in &self.drawn {
            let grown = (i == self.selected).then(|| {
                let lines = self.line..self.line + self.window(t);
                (&self.grown, lines)
            });
            draw_row(c, t, r, &self.rows[i], grown, now_secs);
        }
        let list = self.list(t);
        let track = Rect::new(t.m.margin, list.y, list.w - 2 * t.m.margin, list.h);
        widgets::scrollbar(c, t, track, self.top, self.drawn.len(), self.rows.len());
        let all = Chip {
            icon: "copy-x",
            word: "All",
            look: match self.hold.fill() {
                Some(pc) => Look::Hold(pc),
                None => Look::Danger,
            },
        };
        let clear = Chip {
            icon: "check",
            word: "Clear",
            look: Look::Normal,
        };
        let mut bar = [all, none, none, none, clear];
        if let Some(row) = self.selected() {
            for (k, id) in action_keys(&row.notice).iter().enumerate() {
                if let Some(label) = id.and_then(|id| row.notice.action(id)) {
                    bar[k + 1] = Chip {
                        icon: "",
                        word: label,
                        look: Look::Normal,
                    };
                }
            }
        }
        widgets::action_bar(c, t, &bar);
    }
}

/// The action on keys 5, 6 and 7: one sits on 6, two on 5 and 7.
pub fn action_keys(n: &Notice) -> [Option<&str>; 3] {
    let ids: Vec<&str> = n.actions.iter().map(|(i, _)| i.as_str()).collect();
    match ids.as_slice() {
        [] => [None; 3],
        [a] => [None, Some(a), None],
        [a, b] => [Some(a), None, Some(b)],
        [a, b, c, ..] => [Some(a), Some(b), Some(c)],
    }
}

fn row_h(t: &Theme) -> i32 {
    t.m.app_row_h
}

/// The lines a text of `lines` has past its first.
fn more(lines: usize) -> i32 {
    lines.saturating_sub(1) as i32
}

/// Where a row's title and body start, from the row's left.
fn text_x(t: &Theme) -> i32 {
    6 + t.m.badge_small + 10
}

/// The app's badge, the title, the body under it, the age on the right.
/// `grown` is the cursor's: all its lines, and which of the body's show.
fn draw_row(
    c: &mut Canvas,
    t: &Theme,
    r: Rect,
    row: &Row,
    grown: Option<(&Grown, Range<usize>)>,
    now_secs: u64,
) {
    let selected = grown.is_some();
    if selected {
        widgets::selection(c, t, r);
    }
    let b = t.m.badge_small;
    let br = Rect::new(r.x + 6, r.y + (row_h(t) - b) / 2, b, b);
    let v = home::visual(t, &row.icon, &row.name, Size::Small);
    widgets::badge(c, t, br, &v, selected);
    let age = notify::age(row.notice.time, now_secs);
    let line = Rect::new(r.x, r.y + 2, r.w - 8, 16);
    let right = widgets::text_right(c, t.f.small, r.right() - 8, line, &age, t.c.muted) - 8;
    let x = r.x + text_x(t);
    let w = r.right() - 8 - x;
    let Some((all, shown)) = grown else {
        let soft = widgets::soft(t);
        let title = &row.notice.title;
        t.f.body.draw_elided(c, x, r.y + 15, title, right - x, soft);
        t.f.small
            .draw_elided(c, x, r.y + 29, row.note(), w, t.c.muted);
        return;
    };
    let mut y = r.y + 15;
    for line in &all.title {
        t.f.body_bold.draw(c, x, y, line, t.c.fg);
        y += t.m.line_h;
    }
    // As far under the title as in a row that isn't grown.
    y += 14 - t.m.line_h;
    let track = Rect::new(x, y - 11, w + 2, shown.len() as i32 * t.m.tight_h);
    widgets::scrollbar(c, t, track, shown.start, shown.len(), all.body.len());
    for line in &all.body[shown] {
        t.f.small.draw(c, x, y, line, t.c.muted);
        y += t.m.tight_h;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(tag: &str) -> Row {
        Row {
            notice: Notice {
                app: "a".into(),
                tag: tag.into(),
                title: tag.into(),
                ..Notice::default()
            },
            name: "A".into(),
            icon: Icon::Letter { tint: 0 },
        }
    }

    /// A panel showing `rows`, as after a frame.
    fn panel(t: &Theme, rows: Vec<Row>) -> Panel {
        let mut p = Panel::default();
        p.set(rows);
        frame(&mut p, t);
        p
    }

    fn frame(p: &mut Panel, t: &Theme) {
        p.follow(t);
        p.drawn = p.rects(t);
    }

    fn tags(p: &Panel) -> Vec<&str> {
        let tag = |(i, _): &(usize, Rect)| p.rows[*i].notice.tag.as_str();
        p.drawn.iter().map(tag).collect()
    }

    /// The lines of the cursor's body on screen.
    fn shown(p: &Panel, t: &Theme) -> Vec<String> {
        p.grown.body[p.line..p.line + p.window(t)].to_vec()
    }

    #[test]
    fn new_rows_keep_the_cursor_on_its_notice() {
        let t = Theme::default();
        let mut p = panel(&t, vec![row("x"), row("y"), row("z")]);
        p.move_by(&t, 2);
        p.set(vec![row("new"), row("x"), row("y"), row("z")]);
        assert_eq!(p.selected().unwrap().notice.tag, "z");
        p.set(vec![row("x")]);
        assert_eq!(p.selected().unwrap().notice.tag, "x");
        p.set(Vec::new());
        assert!(p.selected().is_none());
        frame(&mut p, &t);
    }

    #[test]
    fn a_point_finds_its_row_and_none_past_the_last() {
        let t = Theme::default();
        let mut p = panel(&t, vec![row("x"), row("y")]);
        let b = widgets::body(&t);
        let per = Panel::rows_on_screen(&t) as i32;
        let y0 = b.y + (b.h - per * row_h(&t)) / 2;
        assert_eq!(p.press(&t, 100, y0 + 2), Some(0));
        assert_eq!(p.press(&t, 100, y0 + row_h(&t) + 2), Some(1));
        assert_eq!(p.press(&t, 100, y0 + 2 * row_h(&t) + 2), None);
        assert_eq!(p.press(&t, 100, t.m.bar_h - 1), None, "not the bar");
        p.select(1);
        assert_eq!(p.selected().unwrap().notice.tag, "y");
    }

    const LONG: &str = "nmap is not installed in the Kali rootfs yet. Open the \
        Terminal and run gh0st kali install, then start the scan again.";

    fn long(tag: &str) -> Row {
        let mut r = row(tag);
        r.notice.body = LONG.into();
        r
    }

    /// Two lines, so its neighbour shows too.
    fn short(tag: &str) -> Row {
        let mut r = row(tag);
        r.notice.body = "Kali needs a package Gh0st OS lacks today".into();
        r
    }

    /// Too long for the screen.
    fn huge(tag: &str) -> Row {
        let mut r = row(tag);
        r.notice.body = [LONG; 8].join(" ");
        r
    }

    #[test]
    fn the_cursors_notice_grows_to_its_whole_text() {
        let t = Theme::default();
        let mut p = panel(&t, vec![long("x"), long("y")]);
        assert!(p.window(&t) > 1);
        assert_eq!(shown(&p, &t).join(" "), LONG);
        assert!(p.height(&t, 0) > row_h(&t));
        assert_eq!(p.height(&t, 1), row_h(&t), "the others stay one line");
        let title = "A title far too long for one line beside its age";
        let mut r = row("x");
        r.notice.title = title.into();
        p.set(vec![r]);
        frame(&mut p, &t);
        assert!(p.grown.title.len() > 1);
        assert_eq!(p.grown.title.join(" "), title);
    }

    #[test]
    fn a_grown_notice_is_always_whole_on_screen() {
        let t = Theme::default();
        let mut p = panel(
            &t,
            vec![row("a"), row("b"), row("c"), huge("huge"), row("e")],
        );
        for d in [1; 40].into_iter().chain([-1; 40]) {
            p.move_by(&t, d);
            frame(&mut p, &t);
            assert!(
                p.drawn.iter().any(|&(i, _)| i == p.index()),
                "{}",
                p.index()
            );
        }
        assert_eq!(p.index(), 0);
    }

    #[test]
    fn the_arrows_show_every_line_then_move_on() {
        let t = Theme::default();
        let mut p = panel(&t, vec![huge("x"), row("y")]);
        let all = p.grown.body.clone();
        let mut seen = shown(&p, &t);
        assert!(seen.len() < all.len());
        while p.index() == 0 {
            let from = p.line;
            p.move_by(&t, 1);
            if p.index() == 0 {
                assert!(
                    p.line > from && p.line < from + p.window(&t),
                    "no line is skipped"
                );
                seen.extend(all[from + p.window(&t)..p.line + p.window(&t)].to_vec());
            }
        }
        assert_eq!(seen, all);
        p.move_by(&t, -1);
        assert_eq!((p.index(), p.line), (0, 0), "back at its first line");
        p.move_by(&t, 1);
        p.set(vec![row("new"), huge("x"), row("y")]);
        frame(&mut p, &t);
        assert_eq!(p.index(), 1);
        assert!(p.line > 0, "a new notice leaves the text where it was");
    }

    /// Drags from the last row on screen `px` up, a frame every few
    /// pixels, as the shell does.
    fn drag(p: &mut Panel, t: &Theme, px: i32) {
        let (i, r) = *p.drawn.last().unwrap();
        assert_eq!(p.press(t, r.x + 1, r.y + 1), Some(i));
        p.select(i);
        frame(p, t);
        for d in (0..=px.abs()).step_by(5) {
            p.scroll_to(t, d * px.signum() / p.pitch(t));
            frame(p, t);
        }
    }

    #[test]
    fn drags_reach_both_ends_of_the_list() {
        let t = Theme::default();
        for make in [row as fn(&str) -> Row, short, long, huge] {
            for n in 1..8 {
                let mut rows: Vec<Row> = (0..n).map(|i| make(&format!("n{i}"))).collect();
                rows.push(short("two"));
                let mut p = panel(&t, rows);
                for (to, px) in [("two", 360), ("n0", -360), ("two", 45), ("n0", -45)] {
                    let mut left = 400;
                    while !tags(&p).contains(&to) {
                        drag(&mut p, &t, px);
                        left -= 1;
                        assert!(left > 0, "{to} by {px} of {n}: {:?}", tags(&p));
                    }
                }
            }
        }
        let mut p = panel(&t, vec![long("a"), long("b"), long("c"), long("d")]);
        drag(&mut p, &t, 360);
        assert!(
            tags(&p).contains(&"d"),
            "one drag does it where no text scrolls"
        );
    }

    #[test]
    fn a_drag_on_a_long_text_scrolls_it_then_the_list() {
        let t = Theme::default();
        let mut p = panel(&t, vec![huge("x"), row("y"), row("z")]);
        let r = p.drawn[0].1;
        p.press(&t, r.x + 1, r.y + 1);
        assert_eq!(p.pitch(&t), t.m.tight_h);
        assert!(p.scroll_to(&t, 3));
        assert_eq!((p.index(), p.line), (0, 3));
        p.scroll_to(&t, 1000);
        assert_eq!(shown(&p, &t).last(), p.grown.body.last());
        p.scroll_to(&t, 1001);
        assert_eq!(p.index(), 0, "the same drag stays on the text");
        drag(&mut p, &t, 45);
        assert_eq!(p.index(), 1, "the next one moves the list");
    }

    #[test]
    fn a_click_holds_though_the_row_moves_as_it_grows() {
        let t = Theme::default();
        let mut p = panel(&t, vec![short("x"), row("y"), row("z")]);
        assert_eq!(tags(&p), ["x", "y"], "a neighbour stays in view");
        let r = p.drawn[1].1;
        assert_eq!(p.press(&t, r.x + 1, r.y + 1), Some(1));
        p.select(1);
        frame(&mut p, &t);
        assert_ne!(p.drawn[1].1.y, r.y);
        assert!(p.on_pressed(r.x + 1, r.y + 1));
        assert!(!p.on_pressed(r.x + 1, r.bottom() + 1));
    }

    #[test]
    fn nothing_to_clear_nothing_to_hold() {
        let t = Theme::default();
        let mut p = Panel::default();
        p.hold_all(5, 0);
        assert!(!p.holding());
        p.set(vec![row("x")]);
        p.hold_all(5, 0);
        assert!(p.holding());
        p.move_by(&t, 1);
        assert!(!p.holding());
    }
}
