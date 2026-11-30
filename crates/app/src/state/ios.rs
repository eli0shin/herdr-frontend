//! What the iOS app's screens and its host do to the state (`crate::ios`, `docs/ios.md`).

use rune::{Key, KeyEvent};

use super::State;
use crate::config::fonts::files::SF_MONO_NAME;
use crate::config::{Config, SETTINGS};
use crate::ios::{Device, Ios, Modifier, Page, Press, Request, Screen, machines};
use crate::link::Offline;

impl State {
    /// The iOS app's state, if this is it.
    pub fn ios(&self) -> Option<&Ios> {
        self.ios.as_deref()
    }

    /// Makes this the iOS app on `device`, with its machines and key; the core's machine is
    /// called by the name of the one connected to, never "This computer".
    pub fn set_ios(&mut self, mut ios: Ios) {
        ios.font = match self.config.settings.font.as_str() {
            SF_MONO_NAME => String::new(),
            font => font.to_owned(),
        };
        self.model.set_local_name(ios.connected.clone());
        if ios.device == Device::Phone {
            // The iPhone's terminal page has no room for it.
            self.sidebar.hidden = true;
        }
        self.ios = Some(Box::new(ios));
    }

    /// Shows a screen (the machines, the settings) or goes back to the shell.
    pub fn ios_screen(&mut self, screen: Screen) {
        if let Some(ios) = self.ios.as_mut() {
            ios.screen = screen;
            ios.add_error = None;
        }
    }

    /// The iPhone's page.
    pub fn ios_page(&mut self, page: Page) {
        if let Some(ios) = self.ios.as_mut() {
            ios.page = page;
            if page == Page::List {
                ios.keyboard = false;
            }
        }
    }

    /// An agent was opened (a row, a jump key): on the iPhone, its terminal's page shows.
    pub(crate) fn ios_opened_agent(&mut self) {
        if let Some(ios) = self.ios.as_mut()
            && ios.device == Device::Phone
        {
            ios.page = Page::Terminal;
        }
    }

    /// Adds the form's machine and saves the list.
    pub fn ios_add_machine(&mut self) {
        let added = self.ios.as_mut().is_some_and(|ios| ios.add_machine());
        if added {
            self.ios_save_machines();
        }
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
        let size = size.clamp(crate::ios::view::FONT_MIN, crate::ios::view::FONT_MAX);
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
        if let Some(ios) = self.ios.as_mut() {
            ios.font = if family == SF_MONO_NAME {
                String::new()
            } else {
                family.clone()
            };
        }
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
        let field = matches!(
            focused,
            Some(crate::ios::ADD_NAME | crate::ios::ADD_DESTINATION | crate::view::overlay::FIELD)
        ) || focused.is_some_and(|f| f.starts_with("find-"));
        let terminal = ios.keyboard
            && ios.screen == Screen::Main
            && (ios.device == Device::Pad || ios.page == Page::Terminal)
            && self.keyboard_surface().is_some();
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
    use crate::ios::{AppKey, Machines};

    fn state(device: Device) -> State {
        let mut s = State::default();
        let mut machines = Machines::default();
        machines.add("MacBook", "eli@macbook.local").unwrap();
        machines.last = Some("MacBook".into());
        s.set_ios(Ios::new(device, machines, AppKey::default()));
        s
    }

    #[test]
    fn the_iphone_opens_an_agents_terminal_on_its_own_page() {
        let mut s = state(Device::Phone);
        assert!(s.sidebar.hidden);
        assert_eq!(s.ios().unwrap().page, Page::List);
        s.ios_opened_agent();
        assert_eq!(s.ios().unwrap().page, Page::Terminal);
        s.ios_page(Page::List);
        assert_eq!(s.ios().unwrap().page, Page::List);

        let mut pad = state(Device::Pad);
        assert!(!pad.sidebar.hidden);
        pad.ios_opened_agent();
        assert_eq!(pad.ios().unwrap().page, Page::List);
    }

    #[test]
    fn the_core_goes_by_the_connected_machines_name() {
        let s = state(Device::Pad);
        assert_eq!(s.model.local_name(), "MacBook");
    }

    #[test]
    fn a_text_field_takes_the_keyboard_and_a_terminal_only_when_tapped() {
        let mut s = state(Device::Pad);
        assert!(s.wants_soft_keyboard(Some(crate::ios::ADD_NAME)));
        assert!(!s.wants_soft_keyboard(Some("pane-1")));
        s.ios_keyboard(true);
        // No pane has the keyboard without a core.
        assert!(!s.wants_soft_keyboard(Some("pane-1")));
        assert!(!State::default().wants_soft_keyboard(Some(crate::ios::ADD_NAME)));
    }

    #[test]
    fn requests_are_taken_once() {
        let mut s = state(Device::Phone);
        s.ios_key_bar_key(Key::Escape);
        assert_eq!(s.take_ios_requests().len(), 1);
        assert!(s.take_ios_requests().is_empty());
    }
}
