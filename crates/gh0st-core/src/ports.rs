//! The 5 V outputs of the EXT header and the Grove port, and what the
//! Grove port carries. The kernel has them as LEDs the `gpio` group may
//! write. They are off at boot, and nothing saves them.

use std::io::{ErrorKind, Write};
use std::path::PathBuf;

pub const LEDS: &str = "/sys/class/leds";
const EXT_5V: &str = "ext_5v_out";
const GROVE_5V: &str = "grove_5v_out";
/// Joins the Grove port to the board's own I2C bus. Off is the UART.
const GROVE_I2C: &str = "grove_fun";

pub struct Ports {
    leds: PathBuf,
}

/// None for a switch this board lacks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub ext_5v: Option<bool>,
    pub grove_5v: Option<bool>,
    /// The Grove port is on the I2C bus, not the UART.
    pub grove_i2c: Option<bool>,
}

impl State {
    pub fn any(&self) -> bool {
        self.ext_5v.is_some() || self.grove_5v.is_some()
    }
}

impl Ports {
    pub fn new(leds: impl Into<PathBuf>) -> Ports {
        Ports { leds: leds.into() }
    }

    pub fn read(&self) -> State {
        State {
            ext_5v: self.get(EXT_5V),
            grove_5v: self.get(GROVE_5V),
            grove_i2c: self.get(GROVE_I2C),
        }
    }

    pub fn set_ext_5v(&self, on: bool) -> std::io::Result<()> {
        self.set(EXT_5V, on)
    }

    /// The port leaves the I2C bus first: a unit losing or gaining power
    /// there holds the bus, and the keyboard and battery gauge are on it.
    pub fn set_grove_5v(&self, on: bool) -> std::io::Result<()> {
        match self.set(GROVE_I2C, false) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        self.set(GROVE_5V, on)
    }

    /// Only with the port's 5 V on: see `set_grove_5v`.
    pub fn set_grove_i2c(&self, on: bool) -> std::io::Result<()> {
        if on && self.get(GROVE_5V) != Some(true) {
            return Err(ErrorKind::NotConnected.into());
        }
        self.set(GROVE_I2C, on)
    }

    fn get(&self, led: &str) -> Option<bool> {
        let s = std::fs::read_to_string(self.leds.join(led).join("brightness")).ok()?;
        Some(s.trim().parse::<u32>().ok()? > 0)
    }

    fn set(&self, led: &str, on: bool) -> std::io::Result<()> {
        std::fs::OpenOptions::new()
            .write(true)
            .open(self.leds.join(led).join("brightness"))?
            .write_all(if on { b"1" } else { b"0" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn leds(name: &str, all: &[(&str, &str)]) -> PathBuf {
        let root = std::env::temp_dir().join(format!("gh0st-ports-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (led, v) in all {
            std::fs::create_dir_all(root.join(led)).unwrap();
            std::fs::write(root.join(led).join("brightness"), v).unwrap();
        }
        root
    }

    fn raw(root: &Path, led: &str) -> String {
        std::fs::read_to_string(root.join(led).join("brightness")).unwrap()
    }

    #[test]
    fn reads_each_switch_and_none_without_one() {
        let root = leds("read", &[(EXT_5V, "0\n"), (GROVE_5V, "255\n")]);
        let s = Ports::new(&root).read();
        assert_eq!((s.ext_5v, s.grove_5v), (Some(false), Some(true)));
        std::fs::remove_dir_all(&root).unwrap();
        let s = Ports::new(&root).read();
        assert_eq!(s, State::default());
        assert!(!s.any());
        assert!(Ports::new(&root).set_ext_5v(true).is_err());
        assert!(!root.exists(), "a missing switch is not made");
    }

    #[test]
    fn grove_power_takes_the_port_off_the_i2c_bus_first() {
        let root = leds("order", &[(GROVE_5V, "0"), (GROVE_I2C, "1")]);
        let p = Ports::new(&root);
        p.set_grove_5v(true).unwrap();
        assert_eq!(raw(&root, GROVE_I2C), "0");
        assert_eq!(raw(&root, GROVE_5V), "1");
        p.set_grove_i2c(true).unwrap();
        assert_eq!(p.read().grove_i2c, Some(true));
        p.set_grove_5v(false).unwrap();
        assert_eq!(raw(&root, GROVE_I2C), "0");
        assert!(p.set_grove_i2c(true).is_err(), "no unit without power");
        assert_eq!(raw(&root, GROVE_I2C), "0");
        p.set_grove_5v(true).unwrap();
        // The port can't leave the bus: the power stays as it is.
        let mux = root.join(GROVE_I2C).join("brightness");
        std::fs::remove_file(&mux).unwrap();
        std::fs::create_dir(&mux).unwrap();
        assert!(p.set_grove_5v(false).is_err());
        assert_eq!(raw(&root, GROVE_5V), "1");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
