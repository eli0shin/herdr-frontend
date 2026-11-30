//! herdr-frontend on iPhone and iPad (`docs/ios.md`): the iOS app's state and rules, as plain
//! Rust, so every target builds and tests them. The UIKit host (`crates/ios`) runs the app, and
//! carries out the [`Request`]s it makes.
//!
//! - The machines ([`machines`]), the app's SSH key, and connecting to one machine's core.
//! - The settings the app writes: the terminal font and its size (`State::ios_font`).
//! - The key bar's modifiers ([`keybar`]), which apply to what the on-screen keyboard types.
//! - Touch on terminals (`State::finger_drag`) and when the on-screen keyboard is up.
//!
//! The screens are to come from an approved spec; until then the app shows the desktop's shell
//! inside the safe area ([`view`]). It never shows "This computer": nothing runs on the device,
//! so the core's machine is always called by its name.

pub mod keybar;
pub mod machines;
pub mod view;

use rune::{Key, KeyEvent, Mods};

pub use keybar::{Hold, KeyBar, Modifier, Press};
pub use machines::{Machine, Machines};

/// The terminal font sizes the app sets (points), as a pinch or the settings step through them.
pub const FONT_MIN: f32 = 8.0;
pub const FONT_MAX: f32 = 32.0;

/// Which device the app runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Pad,
    Phone,
}

/// What the app asks the host to do, after a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Connect to this machine's core, in place of the one connected now.
    Connect(Machine),
    /// Put this text on the clipboard.
    Copy(String),
    /// Read the clipboard's text and paste it into this terminal (`State::ios_pasted`).
    Paste(String),
    /// Let the person pick font files in Files, and import them.
    ImportFont,
    /// Send these keys, as if typed (the key bar's).
    Keys(Vec<Press>),
}

/// The app's SSH key, as a person adds it to a machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppKey {
    /// The public key, as an `authorized_keys` line.
    pub public: String,
    /// The command that adds it to a machine's `authorized_keys`.
    pub authorize: String,
}

/// The iOS app's own state, beside the shell's.
#[derive(Clone, Debug)]
pub struct Ios {
    pub device: Device,
    pub machines: Machines,
    pub key: AppKey,
    /// The machine whose core the app is connected to, or connecting to.
    pub connected: Option<String>,
    pub keybar: KeyBar,
    /// The person wants the on-screen keyboard for the terminal: they tapped it.
    pub keyboard: bool,
    /// The last touch was a finger, not the iPad's pointer: a drag on a terminal scrolls it, as
    /// a trackpad's two fingers do on the desktop, and a tap brings up the keyboard.
    pub finger: bool,
    /// How far the finger on a terminal has moved (points), and whether it moved past a tap.
    pub dragged: f32,
    pub moved: bool,
    pub requests: Vec<Request>,
}

impl Ios {
    pub fn new(device: Device, machines: Machines, key: AppKey) -> Ios {
        Ios {
            device,
            connected: machines.last.clone(),
            machines,
            key,
            keybar: KeyBar::default(),
            keyboard: false,
            finger: true,
            dragged: 0.0,
            moved: false,
            requests: Vec::new(),
        }
    }

    /// The name the core's own machine goes by: the machine connected to.
    pub fn local_name(&self) -> Option<&str> {
        self.connected.as_deref()
    }

    /// Asks the host to connect to `name`, and remembers it as the last.
    pub fn connect(&mut self, name: &str) {
        let Some(machine) = self.machines.get(name).cloned() else {
            return;
        };
        self.machines.last = Some(machine.name.clone());
        self.connected = Some(machine.name.clone());
        self.requests.push(Request::Connect(machine));
    }

    /// What typing `event` on the on-screen keyboard sends, with the key bar's modifiers.
    pub fn typed(&mut self, event: KeyEvent) -> Vec<Press> {
        self.keybar.apply(event)
    }

    /// The key bar's Escape, Tab or an arrow: sends it with the bar's modifiers.
    pub fn key_bar_key(&mut self, key: Key) {
        let presses = self.keybar.apply(KeyEvent {
            key,
            mods: Mods::default(),
        });
        self.requests.push(Request::Keys(presses));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ios() -> Ios {
        let mut machines = Machines::default();
        machines.add("MacBook", "eli@macbook.local").unwrap();
        Ios::new(Device::Phone, machines, AppKey::default())
    }

    #[test]
    fn connecting_asks_the_host_and_remembers_the_machine() {
        let mut ios = ios();
        ios.connect("MacBook");
        assert_eq!(ios.connected.as_deref(), Some("MacBook"));
        assert_eq!(ios.machines.last.as_deref(), Some("MacBook"));
        assert!(matches!(&ios.requests[..], [Request::Connect(m)] if m.name == "MacBook"));
        ios.connect("nobody");
        assert_eq!(ios.requests.len(), 1);
    }

    #[test]
    fn the_key_bar_keys_carry_its_modifiers() {
        let mut ios = ios();
        ios.keybar.tap(Modifier::Ctrl, 0.0);
        ios.key_bar_key(Key::Escape);
        let [Request::Keys(presses)] = &ios.requests[..] else {
            panic!("{:?}", ios.requests)
        };
        assert_eq!(presses[0].event.key, Key::Escape);
        assert!(presses[0].event.mods.ctrl);
        assert!(!ios.keybar.active());
    }
}
