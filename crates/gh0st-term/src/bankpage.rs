//! The copy bank's page: Enter pastes an entry into the terminal, Pin
//! keeps it at the top and past the cap, Delete drops it.

use crate::bank::Bank;
use gh0st_app::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const PIN: u32 = 1;
const DELETE: u32 = 2;

pub struct BankPage {
    list: List,
    bank: Bank,
    /// The text picked, for the terminal to paste once this page closes.
    picked: Rc<RefCell<Option<String>>>,
}

impl BankPage {
    pub fn new(bank: Bank, picked: Rc<RefCell<Option<String>>>) -> BankPage {
        BankPage {
            list: List::new(),
            bank,
            picked,
        }
    }

    fn selected_id(&self) -> Option<i64> {
        self.bank.ordered().get(self.list.selected()).map(|e| e.id)
    }
}

/// An entry on one row: its first line, and how many more.
fn label(text: &str) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("").trim_end();
    let more = lines.count();
    match more {
        0 => first.to_string(),
        n => format!("{first} (+{n} lines)"),
    }
}

impl Page for BankPage {
    fn title(&self) -> &str {
        "Copy bank"
    }

    fn draw(&self, ui: &mut Ui) {
        let all = self.bank.ordered();
        if all.is_empty() {
            ui.message(
                "copy",
                "Nothing saved yet. Select text with Fn+V, then press b to save it here.",
            );
            return;
        }
        let labels: Vec<String> = all.iter().map(|e| label(&e.text)).collect();
        let uses: Vec<String> = all.iter().map(|e| format!("{}x", e.uses)).collect();
        let rows: Vec<Row> = all
            .iter()
            .zip(labels.iter().zip(&uses))
            .map(|(e, (l, u))| {
                let r = Row::info(l, u);
                if e.pinned { r.icon("pin") } else { r }
            })
            .collect();
        ui.list(&self.list, &rows);
    }

    fn key(&mut self, key: Key, cx: &mut Cx) {
        if let Some(Action::Open(_)) = self.list.key(key)
            && let Some(id) = self.selected_id()
        {
            *self.picked.borrow_mut() = self.bank.use_entry(id);
            cx.back();
        }
    }

    fn commands(&self, c: &mut Commands) {
        let any = !self.bank.entries.is_empty();
        if any {
            c.add(Command::action(PIN, "Pin").keys("i").chip(5, "pin", "Pin"));
            c.add(
                Command::action(DELETE, "Delete")
                    .keys("d")
                    .chip(7, "trash-2", "Delete"),
            );
        }
    }

    fn command(&mut self, id: u32, _: Step, cx: &mut Cx) {
        let Some(entry) = self.selected_id() else {
            return;
        };
        match id {
            PIN => self.bank.toggle_pin(entry),
            DELETE => {
                self.bank.delete(entry);
                let n = self.bank.entries.len();
                if self.list.selected() >= n && n > 0 {
                    self.list.select(n - 1);
                }
                cx.toast("Deleted");
            }
            _ => {}
        }
        cx.redraw();
    }
}
