//! What the iOS app's host does to the state (`crate::ios`, `docs/ios.md`).

use rune::{Key, KeyEvent};

use super::State;
use crate::config::fonts::files::SF_MONO_NAME;
use crate::config::{Config, SETTINGS};
use crate::ios::{Ios, Machine, Modifier, Press, Request, machines};
use crate::link::Offline;

impl State {
    /// The iOS app's state, if this is it.
    pub fn ios(&self) -> Option<&Ios> {
        self.ios.as_deref()
    }

    /// Makes this the iOS app on `device`, with its machines and key; the core's machine is
    /// called by the name of the one connected to, never "This computer".
    pub fn set_ios(&mut self, ios: Ios) {
        self.model.set_local_name(ios.connected.clone());
        self.ios = Some(Box::new(ios));
    }

    /// Adds a machine named `name` (empty: after its host) at `destination` (`user@host[:port]`)
    /// and saves the list; why not, when it can't be added.
    pub fn ios_add_machine(&mut self, name: &str, destination: &str) -> Result<Machine, String> {
        let Some(ios) = self.ios.as_mut() else {
            return Err("not the iOS app".into());
        };
        let added = ios.machines.add(name, destination)?.clone();
        self.ios_save_machines();
        Ok(added)
    }

    pub fn ios_remove_machine(&mut self, name: &str) {
        if let Some(ios) = self.ios.as_mut() {
            ios.machines.remove(name);
        }
        self.ios_save_machines();
    }

    /// The first connect to `name` pinned its host key: saved, so only that key works after.
    pub fn ios_pinned(&mut self, name: &str, host_key: &str) {
        let changed = self
            .ios
            .as_mut()
            .is_some_and(|ios| ios.machines.pin(name, host_key));
        if changed {
            self.ios_save_machines();
        }
    }

    /// Writes the machines to the state folder.
    pub fn ios_save_machines(&self) {
        if let (Some(ios), Some(home)) = (self.ios.as_ref(), self.home.as_ref()) {
            home.save(machines::FILE, ios.machines.to_json());
        }
    }

    /// The terminal font size, kept in its range, written to `settings.json` and applied.
    pub fn ios_font_size(&mut self, size: f32) {
        let size = (size * 2.0).round() / 2.0;
        let size = size.clamp(crate::ios::FONT_MIN, crate::ios::FONT_MAX);
        if size != self.config.settings.font_size {
            self.write_settings(&[("font_size", serde_json::json!(size))]);
        }
    }

    /// A pinch on a terminal: the font size times `scale`.
    pub fn ios_pinch(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.ios_font_size(self.config.settings.font_size * scale);
        }
    }

    /// The terminal font: a family picked from Files, or SF Mono with `None`.
    pub fn ios_font(&mut self, family: Option<String>) {
        let family = family.unwrap_or_else(|| SF_MONO_NAME.to_owned());
        let none = serde_json::Value::Null;
        self.write_settings(&[
            ("font", serde_json::json!(family)),
            ("font_style", none.clone()),
            ("font_style_bold", none.clone()),
            ("font_style_italic", none.clone()),
            ("font_style_bold_italic", none),
        ]);
    }

    /// Sets `keys` in `settings.json` (a null removes the key) and applies the file at once.
    /// On iOS the config folder is the app's own, and only these screens write it.
    fn write_settings(&mut self, keys: &[(&str, serde_json::Value)]) {
        let Some(home) = self.home.as_ref() else {
            return;
        };
        let path = home.config().join(SETTINGS);
        let mut object = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text).ok()
            })
            .unwrap_or_default();
        for (key, value) in keys {
            if value.is_null() {
                object.remove(*key);
            } else {
                object.insert((*key).to_owned(), value.clone());
            }
        }
        let text = serde_json::to_string_pretty(&object).expect("a JSON object serializes");
        if let Err(e) =
            std::fs::create_dir_all(home.config()).and_then(|()| std::fs::write(&path, text))
        {
            eprintln!("herdr-frontend: can't write {}: {e}", path.display());
            return;
        }
        let config = Config::load(&self.sources, Some(&self.config.settings));
        self.configure(config);
    }

    /// The key bar's Escape, Tab or an arrow.
    pub fn ios_key_bar_key(&mut self, key: Key) {
        if let Some(ios) = self.ios.as_mut() {
            ios.key_bar_key(key);
        }
    }

    /// A modifier on the key bar was tapped at `now`.
    pub fn ios_tap_modifier(&mut self, m: Modifier, now: f64) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keybar.tap(m, now);
        }
    }

    /// What typing `event` on the on-screen keyboard sends, with the key bar's modifiers.
    pub fn ios_typed(&mut self, event: KeyEvent) -> Vec<Press> {
        match self.ios.as_mut() {
            Some(ios) => ios.typed(event),
            None => vec![Press::of(event.key.clone(), event.mods)],
        }
    }

    /// The person wants the on-screen keyboard for the terminal, or doesn't.
    pub fn ios_keyboard(&mut self, on: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keyboard = on;
        }
    }

    /// The host saw a finger (`true`) or the pointer (`false`) touch the screen.
    pub fn ios_finger(&mut self, finger: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.finger = finger;
        }
    }

    /// A finger dragging on a terminal: it scrolls the terminal as the desktop's trackpad does
    /// (into history, or to a program that takes the wheel), and a tap that didn't move brings
    /// up the keyboard. False when the drag is the pointer's, for the desktop's selection.
    pub(crate) fn finger_drag(&mut self, pane: &str, d: &rune::Drag, tx: &mut rune::Tx) -> bool {
        /// A finger moving less than this is a tap.
        const SLOP: f32 = 8.0;
        let Some(ios) = self.ios.as_mut().filter(|ios| ios.finger) else {
            return false;
        };
        let mut wheel = rune::WheelEvent::default();
        wheel.x = d.x;
        wheel.y = d.y;
        wheel.precise = true;
        match d.phase {
            rune::Phase::Down => {
                ios.dragged = 0.0;
                ios.moved = false;
                return true;
            }
            rune::Phase::Move => {
                if !ios.moved && d.dy.abs() < SLOP && d.dx.abs() < SLOP {
                    return true;
                }
                ios.moved = true;
                wheel.dy = d.dy - ios.dragged;
                ios.dragged = d.dy;
                wheel.phase = rune::GesturePhase::Moved;
            }
            _ => {
                if !ios.moved {
                    // A tap: the pane is focused (the press did that), and the keyboard comes up.
                    ios.keyboard = true;
                    self.after_input(tx);
                    return true;
                }
                wheel.phase = rune::GesturePhase::Ended;
            }
        }
        self.pane_wheel(pane, &wheel, tx);
        true
    }

    /// Whether the on-screen keyboard should be up, with `focused` the focused element: for a
    /// text field, and for a terminal the person tapped.
    pub fn wants_soft_keyboard(&self, focused: Option<&str>) -> bool {
        let Some(ios) = self.ios.as_ref() else {
            return false;
        };
        let field = focused == Some(crate::view::overlay::FIELD)
            || focused.is_some_and(|f| f.starts_with("find-"));
        let terminal = ios.keyboard && self.keyboard_surface().is_some();
        field || terminal
    }

    /// The clipboard's text, read by the host for a paste into `address`'s terminal.
    pub fn ios_pasted(&mut self, address: &str, text: &str, tx: &mut rune::Tx) {
        self.paste_text(address, text);
        self.after_input(tx);
    }

    /// What the app asked the host to do since the last call.
    pub fn take_ios_requests(&mut self) -> Vec<Request> {
        self.ios
            .as_mut()
            .map(|ios| std::mem::take(&mut ios.requests))
            .unwrap_or_default()
    }

    /// Lets the core go: the app went to the background. Every pane reattaches when
    /// [`State::connect`] puts a core back, as after a dropped connection.
    pub fn disconnect(&mut self, why: &str) {
        self.link = Box::new(Offline);
        self.started = false;
        self.lost(why.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ios::{AppKey, Device, Machines};

    fn state() -> State {
        let mut s = State::default();
        let mut machines = Machines::default();
        machines.add("MacBook", "eli@macbook.local").unwrap();
        machines.last = Some("MacBook".into());
        s.set_ios(Ios::new(Device::Pad, machines, AppKey::default()));
        s
    }

    #[test]
    fn the_core_goes_by_the_connected_machines_name() {
        assert_eq!(state().model.local_name(), "MacBook");
        assert_eq!(State::default().model.local_name(), "This computer");
    }

    #[test]
    fn a_text_field_takes_the_keyboard_and_a_terminal_only_when_tapped() {
        let mut s = state();
        let field = Some(crate::view::overlay::FIELD);
        assert!(s.wants_soft_keyboard(field));
        assert!(!s.wants_soft_keyboard(Some("pane-1")));
        s.ios_keyboard(true);
        // No pane has the keyboard without a core.
        assert!(!s.wants_soft_keyboard(Some("pane-1")));
        assert!(!State::default().wants_soft_keyboard(field));
    }

    #[test]
    fn a_machine_is_added_or_refused_with_why() {
        let mut s = state();
        assert!(s.ios_add_machine("", "devbox").is_err());
        assert_eq!(
            s.ios_add_machine("", "eli@devbox.local").unwrap().name,
            "devbox"
        );
        assert!(s.ios_add_machine("devbox", "eli@other").is_err());
        assert!(State::default().ios_add_machine("", "eli@x").is_err());
    }

    #[test]
    fn connecting_and_the_key_bar_ask_the_host_once() {
        let mut s = state();
        s.ios_key_bar_key(Key::Escape);
        s.ios.as_mut().unwrap().connect("MacBook");
        let requests = s.take_ios_requests();
        assert!(
            matches!(&requests[..], [Request::Keys(_), Request::Connect(m)] if m.name == "MacBook")
        );
        assert!(s.take_ios_requests().is_empty());
    }
}
