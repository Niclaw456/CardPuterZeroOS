//! The phone page's page in the Terminal: turn it on or off, and a QR code
//! that opens it logged in. The server is `gh0st-term --web`, under its
//! own user unit, so it keeps serving while the Terminal is behind.

use crate::web::{self, WebSettings};
use gh0st_app::prelude::*;

const TOGGLE: u32 = 1;
const NEW_CODE: u32 = 2;
/// How long a start gets before we look whether it stayed up.
const SETTLE_MS: u64 = 600;

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Asking,
    Off,
    On,
    /// It started and stopped: the port is taken, SpaceTerm's say.
    Failed,
}

pub struct Phone {
    state: State,
    settings: WebSettings,
    ip: Option<String>,
    check: Option<Job>,
    change: Option<Job>,
    settle: Option<Timer>,
    /// Shown as set, never asked: for mockups.
    fixed: bool,
}

impl Phone {
    pub fn new() -> Phone {
        Phone {
            state: State::Asking,
            settings: WebSettings::load_or_make(),
            ip: web::local_ipv4(),
            check: None,
            change: None,
            settle: None,
            fixed: false,
        }
    }

    /// On at `ip`, as the mockups show it.
    pub fn showing_on(ip: &str, port: u16, code: &str) -> Phone {
        let mut p = Phone::new();
        p.state = State::On;
        p.ip = Some(ip.to_string());
        p.settings = WebSettings {
            port,
            code: code.to_string(),
        };
        p.fixed = true;
        p
    }

    fn ask(&mut self, cx: &mut Cx) {
        self.check = Some(cx.spawn(&["systemctl", "--user", "is-active", "--quiet", web::UNIT]));
    }

    fn systemctl(&mut self, cx: &mut Cx, verb: &str) {
        self.change = Some(cx.spawn(&["systemctl", "--user", verb, web::UNIT]));
        cx.busy(if verb == "stop" {
            "Turning off"
        } else {
            "Turning on"
        });
    }
}

impl Default for Phone {
    fn default() -> Phone {
        Phone::new()
    }
}

impl Page for Phone {
    fn title(&self) -> &str {
        "Phone"
    }

    fn start(&mut self, cx: &mut Cx) {
        if !self.fixed {
            self.ask(cx);
        }
    }

    fn draw(&self, ui: &mut Ui) {
        match (self.state, &self.ip) {
            (State::Asking, _) => {}
            (State::On, Some(ip)) => {
                let url = web::qr_url(ip, self.settings.port, &self.settings.code);
                let addr = format!("http://{ip}:{}", self.settings.port);
                ui.qr(&url, &[("Scan, or open", &addr), ("Code", &self.settings.code)]);
            }
            (State::On, None) => ui.message(
                "wifi-off",
                "The phone page is on, but this device has no network. Join Wi-Fi first.",
            ),
            (State::Failed, _) => ui.message(
                "smartphone",
                "It didn't stay on: another program has the port. Turn off SpaceTerm's web UI, then try again.",
            ),
            (State::Off, _) => ui.message(
                "smartphone",
                "Use this shell from your phone's browser, on the same Wi-Fi. 5 turns it on.",
            ),
        }
    }

    fn commands(&self, c: &mut Commands) {
        if self.state == State::Asking {
            return;
        }
        let on = self.state == State::On;
        c.add(
            Command::action(TOGGLE, if on { "Turn off" } else { "Turn on" })
                .keys("Space")
                .chip(5, "power", if on { "Off" } else { "On" }),
        );
        c.add(
            Command::action(NEW_CODE, "New code")
                .keys("n")
                .chip(7, "refresh-cw", "New code"),
        );
    }

    fn command(&mut self, id: u32, _: Step, cx: &mut Cx) {
        if self.change.is_some() {
            return;
        }
        match id {
            TOGGLE => {
                let verb = if self.state == State::On {
                    "stop"
                } else {
                    "start"
                };
                self.systemctl(cx, verb);
            }
            NEW_CODE => {
                self.settings = WebSettings::renew();
                // A restart logs every phone out: sessions live in the server.
                if self.state == State::On {
                    self.systemctl(cx, "restart");
                }
                cx.toast("New code: every phone logs in again");
            }
            _ => {}
        }
        cx.redraw();
    }

    fn job(&mut self, job: Job, event: JobEvent, cx: &mut Cx) {
        let JobEvent::Done(code) = event else {
            return;
        };
        if self.check == Some(job) {
            self.check = None;
            let up = code == Some(0);
            self.state = match (self.state, up) {
                (_, true) => State::On,
                (State::Failed, false) => State::Failed,
                (_, false) => State::Off,
            };
            self.ip = web::local_ipv4();
            self.settings = WebSettings::load_or_make();
            cx.redraw();
        } else if self.change == Some(job) {
            self.change = None;
            cx.idle();
            // A start that can't bind ends at once: look again in a moment.
            self.settle = Some(cx.after(SETTLE_MS));
            if code != Some(0) {
                self.state = State::Failed;
            }
        }
    }

    fn timer(&mut self, timer: Timer, cx: &mut Cx) {
        if self.settle == Some(timer) {
            self.settle = None;
            let was = self.state;
            self.ask(cx);
            // Asked to be on and it isn't: say why.
            if was != State::On {
                self.state = State::Failed;
            }
        }
    }
}
