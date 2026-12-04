//! What the iOS app's host does to the state (`crate::ios`, `docs/ios.md`).

use rune::{Key, KeyEvent};

use super::{Attach, State};
use crate::config::fonts::files::SF_MONO_NAME;
use crate::config::{Config, SETTINGS};
use crate::ios::{Device, Edit, Ends, Handle, Ios, Machine, Modifier, Press, Request, machines};
use terminal::{MouseAction, MouseButton, MouseEvent, SelectAction, SelectEvent};

use super::TerminalCommand;
use crate::link::{Offline, Out};

/// What the core's own machine is called on iOS before any machine is connected: there's no core
/// then, but a list that names it never says "This computer".
pub const NO_MACHINE: &str = "No machine";

impl State {
    /// The iOS app's state, if this is it.
    pub fn ios(&self) -> Option<&Ios> {
        self.ios.as_deref()
    }

    /// Makes this the iOS app on `device`, with its machines and key; the core's machine is
    /// called by the name of the one connected to, never "This computer".
    pub fn set_ios(&mut self, ios: Ios) {
        let name = ios
            .connected
            .clone()
            .unwrap_or_else(|| NO_MACHINE.to_owned());
        self.model.set_local_name(Some(name));
        // Named for the device, before anything connects (`crate::owner`).
        let device = match ios.device {
            Device::Pad => "ipad",
            Device::Phone => "iphone",
        };
        self.model
            .set_window_id(crate::owner::window_id(Some(device)));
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

    /// Changes machine `old` (its name, where it is) and saves the list; why not, when it can't.
    pub fn ios_edit_machine(
        &mut self,
        old: &str,
        name: &str,
        destination: &str,
    ) -> Result<Machine, String> {
        let Some(ios) = self.ios.as_mut() else {
            return Err("not the iOS app".into());
        };
        let edited = ios.machines.edit(old, name, destination)?.clone();
        if ios.connected.as_deref() == Some(old) {
            ios.connected = Some(edited.name.clone());
            self.model.set_local_name(Some(edited.name.clone()));
        }
        self.ios_save_machines();
        Ok(edited)
    }

    /// What the native settings show: the font, the machines, the app's key.
    pub fn ios_settings(&self) -> Option<crate::ios::Settings> {
        let ios = self.ios.as_ref()?;
        use crate::ios::Line;
        let (status, line) = match &self.status {
            super::Status::Connected => ("Connected".to_owned(), Line::Up),
            super::Status::Connecting => ("Connecting…".to_owned(), Line::Connecting),
            super::Status::Down(why) => (why.clone(), Line::Down),
            super::Status::Offline => ("Not connected".to_owned(), Line::Down),
        };
        let mut fonts = crate::config::fonts::files::families();
        if !fonts.iter().any(|f| f == SF_MONO_NAME) {
            fonts.insert(0, SF_MONO_NAME.to_owned());
        }
        Some(crate::ios::Settings {
            font: self.config.settings.font.clone(),
            size: self.config.settings.font_size,
            fonts,
            machines: ios
                .machines
                .list
                .iter()
                .map(|m| {
                    let connected = ios.connected.as_deref() == Some(m.name.as_str());
                    crate::ios::MachineRow {
                        name: m.name.clone(),
                        destination: m.destination(),
                        connected,
                        status: if connected {
                            status.clone()
                        } else {
                            String::new()
                        },
                        line: if connected { line } else { Line::Down },
                    }
                })
                .collect(),
            connected: ios.connected.clone(),
            relayed: self
                .model
                .world()
                .machines()
                .filter_map(|(key, m)| Some((key.clone()?, m.reachable())))
                .collect(),
            key: ios.key.clone(),
        })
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
            eprintln!("horde: can't write {}: {e}", path.display());
            return;
        }
        let config = Config::load(&self.sources, Some(&self.config.settings));
        self.configure(config);
    }

    /// The key bar's Escape, Tab, End or an arrow.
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

    /// A hardware keyboard is connected (`true`), or the last one went away: the key bar hides
    /// while one is there, and comes back as it was, the on-screen keyboard wanted or not.
    pub fn ios_hardware_keyboard(&mut self, connected: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.hardware_keyboard = connected;
        }
    }

    /// The host saw a finger (`true`) or the pointer (`false`) touch the screen. Either catches
    /// the tab strip's coast, wherever it lands, as a touch on a UIScrollView does.
    pub fn ios_finger(&mut self, finger: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.finger = finger;
            ios.strip_coast = None;
        }
    }

    /// A swipe on a tab pill let go: the strip coasts on with `coast`, if it was still moving
    /// (`ios::StripCoast`).
    pub(crate) fn ios_strip_fling(&mut self, coast: Option<crate::ios::StripCoast>) {
        let Some(ios) = self.ios.as_mut() else {
            return;
        };
        ios.strip_coast = coast;
        if let Some(at) = ios.strip_coast.as_ref().map(|c| c.at) {
            self.wake_at(at);
        }
    }

    /// A frame of the tab strip's coast: it moves on, until it stops or reaches an end.
    pub(crate) fn ios_strip_coast(&mut self, tx: &mut rune::Tx) {
        use crate::view::{tabs::SCROLL, wheel::Axis};
        let now = tx.clock();
        let Some(ios) = self.ios.as_mut() else {
            return;
        };
        let step = ios.strip_coast.as_mut().and_then(|c| c.step(now));
        let at = self.wheel.offset(SCROLL, Axis::X);
        let (Some(d), Some(at)) = (step, at) else {
            ios.strip_coast = None;
            return;
        };
        self.wheel.scroll_to(SCROLL, Axis::X, at + d, tx);
        if self.wheel.offset(SCROLL, Axis::X) != Some(at + d) {
            // It reached an end.
            ios.strip_coast = None;
            return;
        }
        self.wake_at(now + 1.0 / 120.0);
    }

    /// A finger or the pointer tapped (it lifted where it landed): what it focuses gets the
    /// keyboard again if it wants one, after the dismiss key put it away. A drag, a scroll of the
    /// list behind a field, leaves it away.
    pub fn ios_tapped(&mut self) {
        if let Some(ios) = self.ios.as_mut() {
            ios.dismissed = None;
        }
    }

    /// A finger dragging on a terminal: it scrolls the terminal as the desktop's trackpad does
    /// (into history, or to a program that takes the wheel), and a flick coasts on with iOS's
    /// momentum, faster with each flick that catches it ([`crate::ios::Coast`]). A tap that didn't
    /// move brings up the keyboard and, for a program that takes the mouse, is a click at that
    /// cell ([`State::tap_click`]). False when the drag is the pointer's, for the desktop's
    /// selection.
    pub(crate) fn finger_drag(&mut self, pane: &str, d: &rune::Drag, tx: &mut rune::Tx) -> bool {
        /// A finger moving less than this is a tap.
        const SLOP: f32 = 8.0;
        let now = tx.clock();
        if d.phase == rune::Phase::Down
            && let Some(ios) = self.ios.as_mut()
        {
            // A new touch: a tap on a link that never got its answer is forgotten.
            ios.tapped_link = None;
        }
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
                ios.velocity = 0.0;
                ios.moved_at = now;
                // A finger on a coasting terminal stops it; a flick now goes faster.
                ios.caught = ios.coast.take().map(|c| c.velocity);
                return true;
            }
            rune::Phase::Move => {
                if !ios.moved && d.dy.abs() < SLOP && d.dx.abs() < SLOP {
                    return true;
                }
                ios.moved = true;
                wheel.dy = d.dy - ios.dragged;
                ios.dragged = d.dy;
                ios.track(wheel.dy, now);
                wheel.phase = rune::GesturePhase::Moved;
            }
            _ if d.cancelled() => {
                // The system took the touch (a pinch), or the hold became a long press: neither a
                // tap nor a flick.
                ios.moved = false;
                ios.caught = None;
                return true;
            }
            _ => {
                if !ios.moved {
                    ios.caught = None;
                    if ios.selection.is_some() {
                        // A tap puts a touch selection away, as on iOS.
                        self.ios_clear_selection();
                    } else if !self.tap_link(pane, d) {
                        // A tap: the pane is focused (the press did that), the keyboard comes
                        // up, and a program that takes the mouse hears a click there.
                        if let Some(ios) = self.ios.as_mut() {
                            ios.keyboard = true;
                        }
                        self.tap_click(pane, d);
                    }
                    self.after_input(tx);
                    return true;
                }
                wheel.phase = rune::GesturePhase::Ended;
                if let Some(coast) = ios.flick(pane, now) {
                    ios.coast = Some(coast);
                    self.wake_at(now);
                }
            }
        }
        self.pane_wheel(pane, &wheel, tx);
        true
    }

    /// A finger's tap on `pane` at the drag's point, as a click for a program tracking the mouse:
    /// the left button pressed and let go at that cell (`pane_drag` reports the pointer's the same
    /// way). A program that leaves the mouse hears nothing.
    fn tap_click(&mut self, pane: &str, d: &rune::Drag) {
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let (x, y) = self.grid_px(&address, d.x, d.y);
        let Some(viewer) = self.viewers.get(&address).filter(|v| v.tracks_mouse()) else {
            return;
        };
        // The program took the click: an old selection can't be copied again, as for the
        // pointer's.
        viewer.terminal.clear_selection();
        for event in left_click(x, y) {
            viewer.terminal.mouse(event);
        }
        // Its bytes go out in this frame, as a pointer's click's do.
        viewer.terminal.handled(super::ENCODE_WAIT);
    }

    /// A finger's tap on a link in `pane`, which opens it on this device, never the program on
    /// its machine (`docs/ios.md` "Touch"): an OSC 8 link whatever the program does with the
    /// mouse, and a URL in the text when the program leaves the mouse. True when the tap is on
    /// one, and its terminal's worker decides: the keyboard stays as it was if the link opens.
    /// An OSC 8 link that isn't a URL (a `file:` URI) opens nothing here: the tap is a tap, as
    /// anywhere ([`State::ios_tap_answered`]). The second tap of a double tap opens nothing.
    fn tap_link(&mut self, pane: &str, d: &rune::Drag) -> bool {
        let Some(address) = self.surface_address(pane) else {
            return false;
        };
        let (x, y) = self.grid_px(&address, d.x, d.y);
        let (sx, sy) = self.shown_px(&address, d.x, d.y);
        let Some(viewer) = self.viewers.get(&address) else {
            return false;
        };
        let tracks = viewer.tracks_mouse();
        let (takes, otherwise): (fn(&terminal::Link) -> bool, _) =
            if viewer.hyperlink_at(sx, sy).is_some() {
                if tracks {
                    (super::hyperlinked_url, left_click(x, y).to_vec())
                } else {
                    (super::any_url, Vec::new())
                }
            } else if !tracks && viewer.url_text_at(sx, sy) {
                (super::any_url, Vec::new())
            } else {
                return false;
            };
        viewer
            .terminal
            .click_link(x, y, takes, d.clicks > 1, otherwise);
        viewer.terminal.handled(super::ENCODE_WAIT);
        if let Some(ios) = self.ios.as_mut() {
            ios.tapped_link = Some(address);
        }
        true
    }

    /// Terminal `address`'s worker answered a click on a link: it `took` the link (it opens
    /// here), or the program heard the click. For a finger's tap on a link that didn't open,
    /// the keyboard comes up, as for any tap on a terminal.
    pub(crate) fn ios_tap_answered(&mut self, address: &str, took: bool) {
        let Some(ios) = self
            .ios
            .as_mut()
            .filter(|ios| ios.tapped_link.as_deref() == Some(address))
        else {
            return;
        };
        ios.tapped_link = None;
        if !took {
            ios.keyboard = true;
        }
    }

    /// One frame of a coasting flick: the terminal scrolls on as the momentum dies down.
    pub(crate) fn ios_coast(&mut self, tx: &mut rune::Tx) {
        let now = tx.clock();
        let Some(ios) = self.ios.as_mut() else {
            return;
        };
        let Some((pane, dy)) = ios.coast.as_mut().and_then(|c| c.step(now)) else {
            ios.coast = None;
            return;
        };
        let mut wheel = rune::WheelEvent::default();
        wheel.dy = dy;
        wheel.precise = true;
        wheel.momentum = true;
        self.pane_wheel(&pane, &wheel, tx);
        self.wake_at(now + 1.0 / 120.0);
    }

    /// A finger held on a terminal: selects the word under it and opens the edit menu, as text
    /// anywhere on iOS does, in place of the desktop's right-click menu (the menu's More… opens
    /// that). False for the pointer's right-click, which is the desktop's.
    pub(crate) fn ios_long_press(&mut self, pane: &str, p: rune::PointerEvent) -> bool {
        // The peek keeps the desktop's menu: it draws no touch selection.
        if pane == super::PEEK || !self.ios.as_ref().is_some_and(|ios| ios.finger) {
            return false;
        }
        let Some(address) = self.surface_address(pane) else {
            return false;
        };
        let (x, y) = self.grid_px(&address, p.x, p.y);
        if let Some(viewer) = self.viewers.get(&address) {
            for action in [SelectAction::Press, SelectAction::Release] {
                viewer.terminal.select(SelectEvent {
                    clicks: 2,
                    ..SelectEvent::new(action, x, y)
                });
            }
        }
        if let Some(ios) = self.ios.as_mut() {
            // The keyboard stays as it is: putting it away would move the terminal, and the
            // selection with it. Only its hide button puts it away.
            ios.selection = Some(pane.to_owned());
        }
        true
    }

    /// Where the touch selection in `pane` begins and ends, from the snapshot the pane shows.
    pub fn ios_selection_ends(&self, pane: &str) -> Option<Ends> {
        let address = self.surface_address(pane)?;
        let viewer = self.viewers.get(&address)?;
        let shown = viewer.pane.as_ref()?;
        let snap = &shown.snapshot;
        let face = self.face(self.scale);
        let rows: Vec<(usize, (u16, u16))> = snap
            .screen
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.selection.map(|cols| (i, cols)))
            .collect();
        let (first, (start_col, _)) = *rows.first()?;
        let (last, (_, end_col)) = *rows.last()?;
        let scale = self.scale;
        let left = shown.padding.left as f32;
        let top = shown.padding.top as f32 + shown.nudge_px(&face);
        let (cw, ch) = (snap.cell_width as f32, snap.cell_height as f32);
        Some(Ends {
            start: (
                (left + f32::from(start_col) * cw) / scale,
                (top + first as f32 * ch) / scale,
            ),
            end: (
                (left + (f32::from(end_col) + 1.0) * cw) / scale,
                (top + last as f32 * ch) / scale,
            ),
            height: ch / scale,
        })
    }

    /// A selection handle dragged by the finger: the other end stays, this one follows the
    /// finger.
    pub fn ios_handle_drag(
        &mut self,
        pane: &str,
        which: Handle,
        d: &rune::Drag,
        tx: &mut rune::Tx,
    ) {
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let Some(ends) = self.ios_selection_ends(pane) else {
            return;
        };
        let mid = ends.height / 2.0;
        let (tip, anchor) = match which {
            Handle::Start => (
                (ends.start.0, ends.start.1 + mid),
                (ends.end.0 - 0.5, ends.end.1 + mid),
            ),
            Handle::End => (
                (ends.end.0, ends.end.1 + mid),
                (ends.start.0 + 0.5, ends.start.1 + mid),
            ),
        };
        let Some(ios) = self.ios.as_mut() else {
            return;
        };
        let from = match d.phase {
            rune::Phase::Down => {
                ios.handle = Some((which, tip));
                tip
            }
            _ => match ios.handle {
                Some((_, from)) => from,
                None => return,
            },
        };
        let finger = (from.0 + d.dx, from.1 + d.dy);
        let (fx, fy) = self.grid_px(&address, finger.0, finger.1);
        let Some(viewer) = self.viewers.get(&address) else {
            return;
        };
        match d.phase {
            rune::Phase::Down => {
                let (ax, ay) = self.grid_px(&address, anchor.0, anchor.1);
                viewer
                    .terminal
                    .select(SelectEvent::new(SelectAction::Press, ax, ay));
                viewer
                    .terminal
                    .select(SelectEvent::new(SelectAction::Drag, fx, fy));
            }
            rune::Phase::Move => {
                viewer
                    .terminal
                    .select(SelectEvent::new(SelectAction::Drag, fx, fy))
            }
            _ => {
                viewer
                    .terminal
                    .select(SelectEvent::new(SelectAction::Release, fx, fy));
                if let Some(ios) = self.ios.as_mut() {
                    ios.handle = None;
                }
            }
        }
        self.after_input(tx);
    }

    /// An item of the edit menu over the touch selection.
    pub fn ios_edit(&mut self, edit: Edit, tx: &mut rune::Tx) {
        let Some(pane) = self.ios.as_ref().and_then(|ios| ios.selection.clone()) else {
            return;
        };
        let address = self.surface_address(&pane);
        match edit {
            Edit::Copy => {
                if let Some(viewer) = address.as_deref().and_then(|a| self.viewers.get(a)) {
                    viewer.terminal.copy(None);
                    viewer.terminal.clear_selection();
                }
                self.ios_end_selection();
            }
            Edit::Paste => {
                self.ios_clear_selection();
                self.ios_paste();
            }
            Edit::SelectAll => {
                if let Some(address) = address {
                    self.terminal_command(
                        &address,
                        TerminalCommand::Action(model::TerminalAction::SelectAll),
                    );
                }
            }
            Edit::More => {
                self.ios_clear_selection();
                self.step(tx.clock(), model::Action::TerminalMenu(pane));
            }
        }
        self.after_input(tx);
    }

    /// The touch selection goes, and its edit menu with it.
    pub(crate) fn ios_clear_selection(&mut self) {
        let pane = self.ios.as_ref().and_then(|ios| ios.selection.clone());
        if let Some(viewer) = pane
            .and_then(|p| self.surface_address(&p))
            .and_then(|a| self.viewers.get(&a))
        {
            viewer.terminal.clear_selection();
        }
        self.ios_end_selection();
    }

    fn ios_end_selection(&mut self) {
        if let Some(ios) = self.ios.as_mut() {
            ios.selection = None;
            ios.handle = None;
        }
    }

    /// The person put the on-screen keyboard away (its dismiss key): it stays away until the
    /// terminal is tapped again. A hardware keyboard taking its place isn't this: the host
    /// doesn't call it then, so the keyboard comes back as it was when that one goes away.
    /// `focused` is the element that had the focus then: a text field keeps the keyboard away too,
    /// until the next tap or until the focus moves.
    pub fn ios_keyboard_dismissed(&mut self, focused: Option<&str>) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keyboard = false;
            ios.dismissed = Some(focused.unwrap_or_default().to_owned());
        }
    }

    /// Whether the on-screen keyboard should be up, with `focused` the focused element: for a
    /// text field, and for a terminal the person tapped.
    pub fn wants_soft_keyboard(&self, focused: Option<&str>) -> bool {
        let Some(ios) = self.ios.as_ref() else {
            return false;
        };
        let put_away = ios.dismissed.as_deref() == Some(focused.unwrap_or_default());
        let field = !put_away
            && (focused == Some(crate::view::overlay::FIELD)
                || focused.is_some_and(|f| f.starts_with("find-")));
        let terminal = ios.keyboard && self.keyboard_surface().is_some();
        field || terminal
    }

    /// Whether the Agents sidebar is a drawer over the terminal ([`crate::ios::drawer`]).
    pub fn ios_drawer(&self) -> bool {
        self.ios
            .as_ref()
            .is_some_and(|ios| crate::ios::drawer(ios.device, self.window_points))
    }

    /// Shows or hides the Agents sidebar, as ctrl-b does (the sidebar button, the edge swipe,
    /// a tap beside the drawer).
    pub fn ios_sidebar(&mut self, shown: bool, tx: &mut rune::Tx) {
        if self.sidebar.shown().is_some() != shown {
            self.act(model::Action::App(model::AppCommand::ToggleSidebar), tx);
        }
    }

    /// The host saw a finger swipe to the left, starting `x` window points right of the safe
    /// area's left edge: across the open sidebar, a drawer or pushing the terminal aside, it
    /// closes it.
    pub fn ios_swiped_left(&mut self, x: f32, tx: &mut rune::Tx) {
        let Some(w) = self.sidebar.shown() else {
            return;
        };
        let wide = if self.ios_drawer() {
            crate::ios::view::drawer_width(self, w)
        } else {
            w
        };
        if x / self.zoom() <= wide {
            self.ios_sidebar(false, tx);
        }
    }

    /// An agent was opened (a row, a jump key): the drawer gets out of its way.
    pub(crate) fn ios_opened(&mut self) {
        if self.ios_drawer() && self.sidebar.shown().is_some() {
            self.app_command(model::AppCommand::ToggleSidebar);
        }
    }

    /// On iOS the desktop's settings and machines popups (the palette, cmd-,) are the native
    /// settings: a popup the model opened closes, and the host opens those instead.
    pub(crate) fn ios_native_popups(&mut self) {
        if self.ios.is_none() {
            return;
        }
        let popup = self
            .model
            .mode()
            .popup()
            .and_then(model::mode::PopupState::popup);
        let page = match popup {
            Some(model::Popup::Settings) => Request::OpenSettings,
            Some(model::Popup::Machines | model::Popup::MachineAdd) => Request::OpenMachines,
            _ => return,
        };
        self.step(self.now, model::Action::Popup(model::PopupAction::Close));
        self.ios_request(page);
    }

    /// Asks the host for `request` after this frame.
    pub fn ios_request(&mut self, request: Request) {
        if let Some(ios) = self.ios.as_mut() {
            ios.requests.push(request);
        }
    }

    /// The key bar's paste, and the edit menu's: the clipboard into the focused terminal.
    pub fn ios_paste(&mut self) {
        let Some(address) = self
            .keyboard_surface()
            .and_then(|pane| self.surface_address(&pane))
        else {
            return;
        };
        if let Some(ios) = self.ios.as_mut() {
            ios.requests.push(Request::Paste(address));
        }
    }

    /// The key bar's share: photos or files picked for the focused terminal, sent to its
    /// machine.
    pub fn ios_share(&mut self) {
        let Some(address) = self
            .keyboard_surface()
            .and_then(|pane| self.surface_address(&pane))
        else {
            return;
        };
        self.ios_request(Request::Share(address));
    }

    /// The clipboard's text, read by the host for a paste into `address`'s terminal.
    pub fn ios_pasted(&mut self, address: &str, text: &str, tx: &mut rune::Tx) {
        self.paste_text(address, text);
        self.after_input(tx);
    }

    /// Files the host read from the clipboard (or a picker) for `address`'s terminal: sent to
    /// its machine, and their paths there pasted (`docs/send-files.md`).
    pub fn ios_send(
        &mut self,
        address: &str,
        uploads: Vec<crate::link::Upload>,
        tx: &mut rune::Tx,
    ) {
        self.send(address, uploads);
        self.after_input(tx);
    }

    /// An error toast for something the host couldn't do (a paste iOS refused).
    pub fn ios_error(&mut self, title: &str, body: &str) {
        self.toast(model::Toast::new(model::Level::Error, title, body));
    }

    /// What the app asked the host to do since the last call.
    pub fn take_ios_requests(&mut self) -> Vec<Request> {
        self.ios
            .as_mut()
            .map(|ios| std::mem::take(&mut ios.requests))
            .unwrap_or_default()
    }

    /// Takes the state's core away, closing it off the UI thread, before the state itself goes
    /// (the host replaces the state to connect to another machine).
    pub fn release_link(&mut self) {
        std::mem::replace(&mut self.link, Box::new(Offline)).close_in_background();
    }

    /// The app went to the background, keeping its core for a quick return (`docs/ios.md` "In
    /// the background"): every pane detaches, telling the core first it lost focus, so the size
    /// goes back to the other viewers at once. That only queues frames; nothing waits on the
    /// network. The connection, the subscription and uploads under way carry on, and the panes
    /// stay detached until [`State::resume`].
    pub fn pause(&mut self) {
        self.paused = true;
        // Nothing opens on a device whose app is away (`model::Model::set_away`).
        self.model.set_away(true);
        self.in_use = None;
        for (address, viewer) in &mut self.viewers {
            if matches!(viewer.attach, Attach::Attaching | Attach::Attached) {
                if viewer.focus_sent && viewer.attach == Attach::Attached {
                    self.link.send(address, Out::Focus(false));
                }
                self.link.detach(address);
                viewer.attach = Attach::Want { fresh: true };
            }
            viewer.focus_sent = false;
            viewer.told_grid = None;
            viewer.told_facts = None;
            viewer.taken.clear();
            viewer.sized = false;
        }
    }

    /// Back in front: the panes attach again, over the core kept since [`State::pause`] or the
    /// one [`State::connect`] put back.
    pub fn resume(&mut self) {
        self.paused = false;
        self.model.set_away(false);
        self.redraw = true;
    }

    /// The device's network changed in a way that matters to the connection (another
    /// interface, or back after none): the core's connection is tested, or replaced at once
    /// if it can't carry on ([`crate::link::Link::network_changed`]).
    pub fn network_changed(&mut self) {
        self.link.network_changed();
    }

    /// Lets the core go: the app went to the background. Every pane reattaches when
    /// [`State::connect`] puts a core back, as after a dropped connection.
    pub fn disconnect(&mut self, why: &str) {
        std::mem::replace(&mut self.link, Box::new(Offline)).close_in_background();
        self.end_sends("the app went to the background before it was sent");
        self.started = false;
        self.lost(why.to_owned());
    }
}

/// The left button pressed and let go at `(x, y)`, device pixels from the grid's corner: a tap,
/// as a program tracking the mouse hears it.
fn left_click(x: f32, y: f32) -> [MouseEvent; 2] {
    [MouseAction::Press, MouseAction::Release].map(|action| MouseEvent {
        action,
        button: Some(MouseButton::Left),
        mods: Default::default(),
        x,
        y,
        any_button_pressed: false,
    })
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
        let mut s = State::default();
        s.set_ios(Ios::new(
            Device::Pad,
            Machines::default(),
            AppKey::default(),
        ));
        assert_eq!(s.model.local_name(), NO_MACHINE);
    }

    #[test]
    fn a_text_field_takes_the_keyboard_and_a_terminal_only_when_tapped() {
        let mut s = state();
        let field = Some(crate::view::overlay::FIELD);
        assert!(s.wants_soft_keyboard(field));
        // Put away by the system while the field had the focus: it stays away for that field,
        // through touches that drag (a scroll of the list behind it), until a tap.
        s.ios_keyboard_dismissed(field);
        assert!(!s.wants_soft_keyboard(field));
        assert!(s.wants_soft_keyboard(Some("find-pane-1")));
        s.ios_finger(true);
        assert!(!s.wants_soft_keyboard(field));
        s.ios_tapped();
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
    fn the_settings_show_the_font_the_machines_and_an_edit_renames_the_connected_one() {
        let mut s = state();
        let settings = s.ios_settings().unwrap();
        assert!(settings.fonts.iter().any(|f| f == SF_MONO_NAME));
        assert_eq!(settings.machines.len(), 1);
        assert!(settings.machines[0].connected);
        assert_eq!(settings.machines[0].destination, "eli@macbook.local");
        s.ios_edit_machine("MacBook", "Laptop", "eli@laptop.local")
            .unwrap();
        assert_eq!(s.model.local_name(), "Laptop");
        let settings = s.ios_settings().unwrap();
        assert_eq!(settings.connected.as_deref(), Some("Laptop"));
        assert_eq!(settings.machines[0].destination, "eli@laptop.local");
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
