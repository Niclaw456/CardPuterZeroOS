//! The Web UI page in the Terminal: turn it on or off, and a QR code
//! that opens it logged in. The server is `gh0st-term --web`, under its
//! own user unit, so it keeps serving while the Terminal is behind.

use crate::prefs::key;
use crate::web::{self, WebSettings};
use gh0st_app::prelude::*;

const TOGGLE: u32 = 1;
const NEW_CODE: u32 = 2;
const PORT: u32 = 3;
const ASK_PORT: u32 = 1;
/// How long a start gets before we look whether it stayed up.
const SETTLE_MS: u64 = 600;

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Asking,
    Off,
    On,
    /// It didn't start, or stopped at once.
    Failed,
}

pub struct Phone {
    state: State,
    settings: WebSettings,
    ip: Option<String>,
    /// Why the last start failed, in the server's words.
    why: String,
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
            why: String::new(),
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

    /// The port it serves on now, which moves when another program has ours.
    fn reload(&mut self) {
        self.settings = WebSettings::load_or_make();
        self.why.clear();
        match web::Status::read() {
            Some(web::Status::Port(n)) => self.settings.port = n,
            Some(web::Status::Error(e)) => self.why = e,
            None => {}
        }
    }

    /// Empty goes back to the usual port.
    fn ask_port(&self, value: &str, error: Option<&str>, cx: &mut Cx) {
        let mut d = Dialog::text("Port", &web::DEFAULT_PORT.to_string())
            .value(value)
            .line("1024 to 65535. If it's busy, the next free one is used.")
            .yes("save");
        if let Some(why) = error {
            d = d.error(why);
        }
        cx.ask(ASK_PORT, d);
    }

    fn systemctl(&mut self, cx: &mut Cx, verb: &str) {
        if verb != "stop" {
            web::Status::clear();
        }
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
        "Web UI"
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
                ui.qr(
                    &url,
                    &[("Scan, or open", &addr), ("Code", &self.settings.code)],
                );
            }
            (State::On, None) => ui.notice(
                "wifi-off",
                None,
                "No network",
                "The web UI is on. Join Wi-Fi to use it.",
                &[],
            ),
            (State::Failed, _) => {
                let note = if self.why.is_empty() {
                    "It stopped at once. Press 5 to try again."
                } else {
                    &self.why
                };
                ui.notice("globe", None, "It didn't stay on", note, &[]);
            }
            (State::Off, _) => ui.notice(
                "globe",
                None,
                "The web UI is off",
                "Use this shell from any browser on the same Wi-Fi: a phone, tablet or PC. 5 turns it on.",
                &[],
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
        c.add(
            Command::action(PORT, format!("Port {}", self.settings.port))
                .keys("p")
                .opens(),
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
            PORT => self.ask_port(&self.settings.port.to_string(), None, cx),
            NEW_CODE => {
                self.settings = WebSettings::renew();
                // A restart logs every phone out: sessions live in the server.
                if self.state == State::On {
                    self.systemctl(cx, "restart");
                }
                cx.toast("New code: every device logs in again");
            }
            _ => {}
        }
        cx.redraw();
    }

    fn answer(&mut self, id: u32, answer: Answer, cx: &mut Cx) {
        let (ASK_PORT, Answer::Yes(text)) = (id, answer) else {
            return;
        };
        let text = text.trim();
        let port = if text.is_empty() {
            Some(web::DEFAULT_PORT)
        } else {
            text.parse().ok().and_then(web::valid_port)
        };
        let Some(port) = port else {
            self.ask_port(text, Some("A number from 1024 to 65535"), cx);
            return;
        };
        cx.settings().set_int(key::WEB_PORT, port.into());
        self.settings.port = port;
        if self.state == State::On {
            self.systemctl(cx, "restart");
        } else {
            cx.toast(&format!("Port {port}, once it's on"));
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
            self.reload();
            let want = WebSettings::load_or_make().port;
            if self.state == State::On && self.settings.port != want {
                cx.toast(&format!("{want} is busy: using {}", self.settings.port));
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use gh0st_app::testing::Driver;

    #[test]
    fn the_port_is_the_users() {
        let mut p = Phone::new();
        p.fixed = true;
        p.state = State::Off;
        p.settings.port = 8080;
        let mut d = Driver::new(p);
        d.pump(100);
        d.keys("p");
        d.pump(100);
        assert!(d.lint().is_empty(), "{:?}", d.lint());
        if let Some(dir) = std::env::var_os("GH0ST_SHOTS") {
            d.save(&std::path::Path::new(&dir).join("web-port.png"))
                .unwrap();
        }
        // Too low is refused and stays open; a good one is kept.
        d.keys(&"backspace\n".repeat(4));
        d.keys("type 80");
        d.keys("enter");
        d.pump(100);
        assert!(d.dialog().is_some(), "80 is refused");
        d.keys(&"backspace\n".repeat(2));
        d.keys("type 9000");
        d.keys("enter");
        d.pump(100);
        assert_eq!(d.toast(), Some("Port 9000, once it's on"));
        let file = d.home().with_file_name("config.json");
        let saved = gh0st_core::config::Config::load(&file);
        assert_eq!(saved.get_int(key::WEB_PORT), Some(9000));
        assert_eq!(web::valid_port(80), None);
        assert_eq!(web::valid_port(70000), None);
    }

    #[test]
    fn off_and_failed_fit() {
        for (name, state, why) in [
            ("off", State::Off, ""),
            ("failed", State::Failed, "Permission denied (os error 13)"),
        ] {
            let mut p = Phone::new();
            p.fixed = true;
            p.state = state;
            p.why = why.into();
            let mut d = Driver::new(p);
            d.pump(100);
            assert!(d.lint().is_empty(), "{name}: {:?}", d.lint());
            if let Some(dir) = std::env::var_os("GH0ST_SHOTS") {
                d.save(&std::path::Path::new(&dir).join(format!("web-{name}.png")))
                    .unwrap();
            }
        }
    }
}
