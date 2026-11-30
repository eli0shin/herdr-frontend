//! herdr-frontend on iPhone and iPad (`docs/ios.md`): what the iOS app adds to the app, as
//! plain Rust and Rune views, so every target builds it and the headless scenes draw it. The
//! UIKit host (`crates/ios`) runs it, and carries out the [`Request`]s it makes.
//!
//! - The layout: on iPad the desktop shell, its sidebar closable (ctrl-b, as on the desktop); on
//!   iPhone the Agents list as a page of its own, and the terminal as another ([`Page`]).
//! - The machines ([`machines`]), the app's SSH key, and connecting to one machine's core.
//! - The settings: the terminal font size, and a font file picked from Files.
//! - The key bar above the on-screen keyboard ([`keybar`]).
//!
//! It never shows "This computer": nothing runs on the device, so the core's machine is always
//! called by its name.

pub mod keybar;
pub mod machines;
pub mod view;

use rune::{Key, KeyEvent, Mods, TextEdit};

pub use keybar::{Hold, KeyBar, Modifier, Press};
pub use machines::{Machine, Machines};

/// Which device the app runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// iPad: the desktop's shell, sidebar and all.
    Pad,
    /// iPhone: the Agents list and the terminal as two pages.
    Phone,
}

/// What fills the screen besides the shell.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// The shell (iPad) or the page (iPhone).
    #[default]
    Main,
    /// The machines: connect, add, remove.
    Machines,
    /// The terminal font and its size, and the app's key.
    Settings,
}

/// The iPhone's two pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// The Agents list, full screen.
    #[default]
    List,
    /// The focused pane, full screen, with a way back.
    Terminal,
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
    /// Send these keys, as if typed (the key bar).
    Keys(Vec<Press>),
}

/// The app's SSH key, as the screens show it.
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
    pub screen: Screen,
    pub page: Page,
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
    /// The "Add machine" form's fields, and why the last add failed.
    pub add_name: TextEdit,
    pub add_destination: TextEdit,
    pub add_error: Option<String>,
    /// The terminal font's family, as the settings name it, for the settings screen.
    pub font: String,
}

/// The form fields' keys: a text field focused takes the on-screen keyboard.
pub const ADD_NAME: &str = "ios-add-name";
pub const ADD_DESTINATION: &str = "ios-add-destination";

impl Ios {
    pub fn new(device: Device, machines: Machines, key: AppKey) -> Ios {
        Ios {
            device,
            connected: machines.last.clone(),
            machines,
            key,
            screen: Screen::default(),
            page: Page::default(),
            keybar: KeyBar::default(),
            keyboard: false,
            finger: true,
            dragged: 0.0,
            moved: false,
            requests: Vec::new(),
            add_name: TextEdit::default(),
            add_destination: TextEdit::default(),
            add_error: None,
            font: String::new(),
        }
    }

    /// The name the core's own machine goes by: the machine connected to.
    pub fn local_name(&self) -> Option<&str> {
        self.connected.as_deref()
    }

    /// The form's machine, added and saved; the fields clear. `false` when it couldn't be added,
    /// and [`Ios::add_error`] says why.
    pub fn add_machine(&mut self) -> bool {
        let name = self.add_name.text.clone();
        let destination = self.add_destination.text.clone();
        match self.machines.add(&name, &destination) {
            Ok(_) => {
                self.add_error = None;
                self.add_name = TextEdit::default();
                self.add_destination = TextEdit::default();
                true
            }
            Err(why) => {
                self.add_error = Some(why);
                false
            }
        }
    }

    /// Asks the host to connect to `name`, and remembers it as the last.
    pub fn connect(&mut self, name: &str) {
        let Some(machine) = self.machines.get(name).cloned() else {
            return;
        };
        self.machines.last = Some(machine.name.clone());
        self.connected = Some(machine.name.clone());
        self.screen = Screen::Main;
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
        ios.screen = Screen::Machines;
        ios.connect("MacBook");
        assert_eq!(ios.connected.as_deref(), Some("MacBook"));
        assert_eq!(ios.machines.last.as_deref(), Some("MacBook"));
        assert_eq!(ios.screen, Screen::Main);
        assert!(matches!(&ios.requests[..], [Request::Connect(m)] if m.name == "MacBook"));
        ios.connect("nobody");
        assert_eq!(ios.requests.len(), 1);
    }

    #[test]
    fn the_add_form_adds_or_says_why_not() {
        let mut ios = ios();
        ios.add_destination.text = "devbox".into();
        assert!(!ios.add_machine());
        assert!(ios.add_error.is_some());
        ios.add_destination.text = "eli@devbox.local".into();
        assert!(ios.add_machine());
        assert!(ios.add_error.is_none());
        assert!(ios.add_destination.text.is_empty());
        assert!(ios.machines.get("devbox").is_some());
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
