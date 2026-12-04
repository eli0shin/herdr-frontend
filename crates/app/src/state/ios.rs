use rune::{Key, KeyEvent};

use super::{Attach, State};
use crate::config::fonts::files::SF_MONO_NAME;
use crate::config::{Config, SETTINGS};
use crate::ios::{Device, Edit, Ends, Handle, Ios, Machine, Modifier, Press, Request, machines};
use terminal::{MouseAction, MouseButton, MouseEvent, SelectAction, SelectEvent};

use super::TerminalCommand;
use crate::link::{Offline, Out};

pub const NO_MACHINE: &str = "No machine";

impl State {
    pub fn ios(&self) -> Option<&Ios> {
        self.ios.as_deref()
    }

    pub fn set_ios(&mut self, ios: Ios) {
        let name = ios
            .connected
            .clone()
            .unwrap_or_else(|| NO_MACHINE.to_owned());
        self.model.set_local_name(Some(name));
        let device = match ios.device {
            Device::Pad => "ipad",
            Device::Phone => "iphone",
        };
        self.model
            .set_window_id(crate::owner::window_id(Some(device)));
        self.ios = Some(Box::new(ios));
    }

    pub fn ios_add_machine(&mut self, name: &str, destination: &str) -> Result<Machine, String> {
        let Some(ios) = self.ios.as_mut() else {
            return Err("not the iOS app".into());
        };
        let added = ios.machines.add(name, destination)?.clone();
        self.ios_save_machines();
        Ok(added)
    }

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

    pub fn ios_pinned(&mut self, name: &str, host_key: &str) {
        let changed = self
            .ios
            .as_mut()
            .is_some_and(|ios| ios.machines.pin(name, host_key));
        if changed {
            self.ios_save_machines();
        }
    }

    pub fn ios_save_machines(&self) {
        if let (Some(ios), Some(home)) = (self.ios.as_ref(), self.home.as_ref()) {
            home.save(machines::FILE, ios.machines.to_json());
        }
    }

    pub fn ios_font_size(&mut self, size: f32) {
        let size = (size * 2.0).round() / 2.0;
        let size = size.clamp(crate::ios::FONT_MIN, crate::ios::FONT_MAX);
        if size != self.config.settings.font_size {
            self.write_settings(&[("font_size", serde_json::json!(size))]);
        }
    }

    pub fn ios_pinch(&mut self, scale: f32) {
        if scale.is_finite() && scale > 0.0 {
            self.ios_font_size(self.config.settings.font_size * scale);
        }
    }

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

    pub fn ios_key_bar_key(&mut self, key: Key) {
        if let Some(ios) = self.ios.as_mut() {
            ios.key_bar_key(key);
        }
    }

    pub fn ios_tap_modifier(&mut self, m: Modifier, now: f64) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keybar.tap(m, now);
        }
    }

    pub fn ios_typed(&mut self, event: KeyEvent) -> Vec<Press> {
        match self.ios.as_mut() {
            Some(ios) => ios.typed(event),
            None => vec![Press::of(event.key.clone(), event.mods)],
        }
    }

    pub fn ios_keyboard(&mut self, on: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keyboard = on;
        }
    }

    pub fn ios_hardware_keyboard(&mut self, connected: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.hardware_keyboard = connected;
        }
    }

    pub fn ios_finger(&mut self, finger: bool) {
        if let Some(ios) = self.ios.as_mut() {
            ios.finger = finger;
            ios.strip_coast = None;
        }
    }

    pub(crate) fn ios_strip_fling(&mut self, coast: Option<crate::ios::StripCoast>) {
        let Some(ios) = self.ios.as_mut() else {
            return;
        };
        ios.strip_coast = coast;
        if let Some(at) = ios.strip_coast.as_ref().map(|c| c.at) {
            self.wake_at(at);
        }
    }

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
            ios.strip_coast = None;
            return;
        }
        self.wake_at(now + 1.0 / 120.0);
    }

    pub fn ios_tapped(&mut self) {
        if let Some(ios) = self.ios.as_mut() {
            ios.dismissed = None;
        }
    }

    pub(crate) fn finger_drag(&mut self, pane: &str, d: &rune::Drag, tx: &mut rune::Tx) -> bool {
        const SLOP: f32 = 8.0;
        let now = tx.clock();
        if d.phase == rune::Phase::Down
            && let Some(ios) = self.ios.as_mut()
        {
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
                ios.moved = false;
                ios.caught = None;
                return true;
            }
            _ => {
                if !ios.moved {
                    ios.caught = None;
                    if ios.selection.is_some() {
                        self.ios_clear_selection();
                    } else if !self.tap_link(pane, d) {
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

    fn tap_click(&mut self, pane: &str, d: &rune::Drag) {
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let (x, y) = self.grid_px(&address, d.x, d.y);
        let Some(viewer) = self.viewers.get(&address).filter(|v| v.tracks_mouse()) else {
            return;
        };
        viewer.terminal.clear_selection();
        for event in left_click(x, y) {
            viewer.terminal.mouse(event);
        }
        viewer.terminal.handled(super::ENCODE_WAIT);
    }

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

    pub(crate) fn ios_long_press(&mut self, pane: &str, p: rune::PointerEvent) -> bool {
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
            ios.selection = Some(pane.to_owned());
        }
        true
    }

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

    pub fn ios_keyboard_dismissed(&mut self, focused: Option<&str>) {
        if let Some(ios) = self.ios.as_mut() {
            ios.keyboard = false;
            ios.dismissed = Some(focused.unwrap_or_default().to_owned());
        }
    }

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

    pub fn ios_drawer(&self) -> bool {
        self.ios
            .as_ref()
            .is_some_and(|ios| crate::ios::drawer(ios.device, self.window_points))
    }

    pub fn ios_sidebar(&mut self, shown: bool, tx: &mut rune::Tx) {
        if self.sidebar.shown().is_some() != shown {
            self.act(model::Action::App(model::AppCommand::ToggleSidebar), tx);
        }
    }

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

    pub(crate) fn ios_opened(&mut self) {
        if self.ios_drawer() && self.sidebar.shown().is_some() {
            self.app_command(model::AppCommand::ToggleSidebar);
        }
    }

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

    pub fn ios_request(&mut self, request: Request) {
        if let Some(ios) = self.ios.as_mut() {
            ios.requests.push(request);
        }
    }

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

    pub fn ios_share(&mut self) {
        let Some(address) = self
            .keyboard_surface()
            .and_then(|pane| self.surface_address(&pane))
        else {
            return;
        };
        self.ios_request(Request::Share(address));
    }

    pub fn ios_pasted(&mut self, address: &str, text: &str, tx: &mut rune::Tx) {
        self.paste_text(address, text);
        self.after_input(tx);
    }

    pub fn ios_send(
        &mut self,
        address: &str,
        uploads: Vec<crate::link::Upload>,
        tx: &mut rune::Tx,
    ) {
        self.send(address, uploads);
        self.after_input(tx);
    }

    pub fn ios_error(&mut self, title: &str, body: &str) {
        self.toast(model::Toast::new(model::Level::Error, title, body));
    }

    pub fn take_ios_requests(&mut self) -> Vec<Request> {
        self.ios
            .as_mut()
            .map(|ios| std::mem::take(&mut ios.requests))
            .unwrap_or_default()
    }

    pub fn release_link(&mut self) {
        std::mem::replace(&mut self.link, Box::new(Offline)).close_in_background();
    }

    pub fn pause(&mut self) {
        self.paused = true;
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

    pub fn resume(&mut self) {
        self.paused = false;
        self.model.set_away(false);
        self.redraw = true;
    }

    pub fn network_changed(&mut self) {
        self.link.network_changed();
    }

    pub fn disconnect(&mut self, why: &str) {
        std::mem::replace(&mut self.link, Box::new(Offline)).close_in_background();
        self.end_sends("the app went to the background before it was sent");
        self.started = false;
        self.lost(why.to_owned());
    }
}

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
        s.ios_keyboard_dismissed(field);
        assert!(!s.wants_soft_keyboard(field));
        assert!(s.wants_soft_keyboard(Some("find-pane-1")));
        s.ios_finger(true);
        assert!(!s.wants_soft_keyboard(field));
        s.ios_tapped();
        assert!(s.wants_soft_keyboard(field));
        assert!(!s.wants_soft_keyboard(Some("pane-1")));
        s.ios_keyboard(true);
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
