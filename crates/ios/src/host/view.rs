//! The view controller and its Metal view: the layer Rune draws into, the display link that
//! paces frames, and the touches, keys and text that go into the runtime.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel,
};
use objc2_core_foundation::{CGRect, CGSize};
use objc2_foundation::{
    NSArray, NSDefaultRunLoopMode, NSNotification, NSNotificationCenter, NSObject,
    NSObjectProtocol, NSRunLoop, NSSet, NSString, NSValue,
};
use objc2_game_controller::{
    GCKeyboard, GCKeyboardDidConnectNotification, GCKeyboardDidDisconnectNotification,
};
use objc2_quartz_core::{CADisplayLink, CAFrameRateRange, CAMetalLayer};
use objc2_ui_kit::{
    UIApplication, UIBackgroundTaskIdentifier, UIBackgroundTaskInvalid, UICoordinateSpace,
    UIDevice, UIEvent, UIGestureRecognizerState, UIKeyInput, UIKeyboardAppearance,
    UIKeyboardFrameEndUserInfoKey, UIKeyboardWillChangeFrameNotification, UIPanGestureRecognizer,
    UIPinchGestureRecognizer, UIPress, UIPressesEvent, UIResponder, UIScrollTypeMask,
    UISwipeGestureRecognizer, UISwipeGestureRecognizerDirection, UITextAutocapitalizationType,
    UITextAutocorrectionType, UITextInputTraits, UITextSmartDashesType,
    UITextSmartInsertDeleteType, UITextSmartQuotesType, UITextSpellCheckingType, UITouch,
    UITouchType, UITraitEnvironment, UIUserInterfaceIdiom, UIUserInterfaceStyle, UIView,
    UIViewController,
};
use rune::embed::LayerHost;
use rune::{GesturePhase, PhysicalInput, TouchPhase, WheelEvent};

use herdr_frontend::State;
use herdr_frontend::ios::{Device, Machine, Press, Request};
use herdr_frontend::state::Status;

use super::trace::Trace;
use crate::app::{Boot, Connection};
use crate::keys;
use crate::network::Path;

/// How long a hardware key is held before it repeats, and how often it repeats then (macOS's
/// defaults: `InitialKeyRepeat` 25 and `KeyRepeat` 6, in 15 ms ticks).
const REPEAT_DELAY: f64 = 0.375;
const REPEAT_EVERY: f64 = 0.09;

/// The background task keeping the core through a quick app switch, while it runs
/// ([`Host::keep_core`]); `UIBackgroundTaskInvalid` (0) when none does.
static KEEPING: AtomicUsize = AtomicUsize::new(0);

/// Ends the background task keeping the core, if one runs: back in front, or its time is up.
fn end_keeping(mtm: MainThreadMarker) {
    let task: UIBackgroundTaskIdentifier = KEEPING.swap(0, Ordering::AcqRel);
    // SAFETY: a constant UIKit defines.
    if task != unsafe { UIBackgroundTaskInvalid } {
        UIApplication::sharedApplication(mtm).endBackgroundTask(task);
    }
}

/// The app as the host runs it: the runtime on the view's layer, the display link, and the
/// connection it made.
pub struct Host {
    layer: LayerHost<State>,
    view: Retained<MetalView>,
    link: Retained<CADisplayLink>,
    boot: Boot,
    connection: Option<Connection>,
    /// The scene is in the background: Metal can't draw, and no frame is asked for.
    background: bool,
    /// The core was let go in the background ([`Host::let_go`]): back in front, it connects
    /// again.
    let_go: bool,
    /// `HORDE_IOS_TRACE`'s measurement under way.
    trace: Trace,
    /// A timer wake is queued for this deadline (seconds on the display link's clock).
    timer: Option<f64>,
    /// The font size a pinch started from.
    pinch_from: Option<f32>,
    /// How much of the view UIKit's keyboard covers (points).
    keyboard_height: f32,
    /// The hardware key held down, repeating, and the repeat's turn (a newer press or a release
    /// ends the turn).
    held: Option<(keys::Press, u64)>,
    /// A trackpad or mouse-wheel scroll's last translation, for its deltas.
    scrolled: (f32, f32),
    /// Where the finger (by its touch) or the pointer (0) went down, to tell a tap from a drag.
    landed: Option<(u64, f32, f32)>,
    /// The connection's status as an open settings page last showed it.
    status_seen: String,
    /// Which state the app is on: one more each time it connects to another machine, so items
    /// read for a terminal on the last one aren't sent to the same address on this one.
    era: u64,
    /// What items read in the background, or before the core connected, brought: sent once the
    /// app is in front and connected ([`Host::unwait`]), not into a core that was let go.
    waiting: Vec<Waiting>,
}

/// What [`Host::waiting`] holds.
enum Waiting {
    Files(u64, String, Vec<herdr_frontend::link::Upload>),
    Toast(u64, String, String),
}

/// Whether touch `id` lifting at `x`, `y` is a tap: it lifts near where it `landed`.
fn is_tap(landed: Option<(u64, f32, f32)>, id: u64, x: f32, y: f32) -> bool {
    /// UIKit's tap slop, about.
    const SLOP: f32 = 10.0;
    landed.is_some_and(|(i, lx, ly)| i == id && (x - lx).abs() < SLOP && (y - ly).abs() < SLOP)
}

impl Host {
    /// Asks for a frame on the next display refresh.
    pub fn wake(&mut self) {
        if !self.background {
            self.link.setPaused(false);
        }
    }

    /// One display refresh: draws a frame, carries out what the app asked, then stops the link
    /// until something wakes it.
    fn tick(&mut self) {
        let frame = self.layer.frame();
        let asked = self.serve();
        self.unwait();
        // An open settings page follows the connection's news (Connecting…, Connected).
        let status = format!("{:?}", self.layer.runtime().state.status);
        if status != self.status_seen {
            self.status_seen = status;
            super::settings::refresh_soon();
        }
        self.keyboard();
        self.pinned();
        self.trace.frame(&self.layer.runtime().state);
        let busy = asked || frame.animating || self.layer.runtime().has_pending_input();
        if !busy {
            self.link.setPaused(true);
            if let Some(after) = frame.wake_after_secs {
                self.wake_after(after);
            }
        }
    }

    /// What the app asked for in the frame: true when it sent keys, which want another frame.
    fn serve(&mut self) -> bool {
        // The links the app opened (a tap on one, Cmd-click from a hardware keyboard): Rune
        // queues them for the host, which opens them on this device.
        for url in self.layer.runtime_mut().take_url_requests() {
            super::ui::open_url(MainThreadMarker::from(&*self.view), &url);
        }
        let requests = self.layer.runtime_mut().state.take_ios_requests();
        let mut more = false;
        for request in requests {
            match request {
                Request::Connect(machine) => {
                    self.switch(Some(machine));
                    more = true;
                }
                Request::Copy(text) => super::ui::copy(&text),
                Request::Paste(address) => more |= self.paste(address, false),
                Request::PasteImage(address) => more |= self.paste(address, true),
                Request::Share(address) => {
                    let from = self.layer.runtime().presented("keybar-share").map(|p| p.0);
                    let target = super::share::Target {
                        address,
                        era: self.era,
                    };
                    super::share::choose(&self.view, from, target);
                }
                Request::ImportFont => {
                    super::ui::pick_fonts(&self.view, crate::app::fonts(&self.boot.home));
                }
                Request::OpenSettings | Request::OpenMachines => {
                    // Opened once the frame is over: its pages read the state as they build.
                    let pad = self.boot.device == Device::Pad;
                    let machines = request == Request::OpenMachines;
                    dispatch2::DispatchQueue::main().exec_async(move || {
                        let root = super::with_host(|host| {
                            host.view.window().and_then(|w| w.rootViewController())
                        })
                        .flatten();
                        let pages = if machines {
                            vec![crate::settings::Page::Machines]
                        } else {
                            Vec::new()
                        };
                        if let Some(root) = root {
                            super::settings::open_at(&root, pad, &pages);
                        }
                    });
                }
                Request::Keys(presses) => {
                    for press in presses {
                        self.send(press);
                    }
                    more = true;
                }
            }
        }
        more
    }

    /// Connects to `machine`'s core in place of the one connected now: a fresh state, which
    /// keeps the screens and the key bar.
    fn switch(&mut self, machine: Option<Machine>) {
        let rt = self.layer.runtime_mut();
        // The old core goes off the UI thread: its connect may be waiting out a timeout.
        rt.state.release_link();
        let ios = rt.state.ios.take().map(|ios| *ios);
        let (_, state, connection) = self.boot.state(machine, ios);
        // The old state goes, and its connection with it.
        rt.state = state;
        State::setup(&mut rt.state, super::waker());
        self.connection = connection;
        self.era += 1;
        self.layout();
        super::settings::refresh_soon();
    }

    /// The first connect pinned the machine's host key: saved with the machine.
    fn pinned(&mut self) {
        let Some(connection) = &self.connection else {
            return;
        };
        let pinned = connection.host_key.lock().ok().and_then(|k| k.clone());
        if let Some(key) = pinned
            && connection.machine.host_key.as_deref() != Some(key.as_str())
        {
            let name = connection.machine.name.clone();
            self.layer.runtime_mut().state.ios_pinned(&name, &key);
            if let Some(connection) = self.connection.as_mut() {
                connection.machine.host_key = Some(key);
            }
        }
    }

    /// Shows the on-screen keyboard when the app wants it (a text field, a tapped terminal),
    /// and hides it otherwise. The view stays first responder, so hardware keys always arrive.
    fn keyboard(&mut self) {
        let rt = self.layer.runtime();
        let want = rt.state.wants_soft_keyboard(rt.presented_focus_key());
        if self.view.set_soft_keyboard(want) {
            self.apply_keyboard_inset();
        }
    }

    /// The keyboard's height as the app lays out under it: none while the app doesn't want the
    /// keyboard, whatever UIKit still shows (the empty input view's bar), so hiding it gives the
    /// terminal its rows back at once.
    fn apply_keyboard_inset(&mut self) {
        let inset = if self.view.ivars().soft.get() {
            self.keyboard_height
        } else {
            0.0
        };
        self.layer.runtime_mut().set_keyboard_inset(inset);
        self.wake();
    }

    /// Wakes the runtime `secs` from now, for its timers (a toast's end, a spinner's next turn).
    fn wake_after(&mut self, secs: f64) {
        let now = self.link.timestamp();
        let due = now + secs.max(0.0);
        if self.timer.is_some_and(|t| t <= due && t > now) {
            return;
        }
        self.timer = Some(due);
        let Ok(when) = dispatch2::DispatchTime::try_from(Duration::from_secs_f64(secs.max(0.001)))
        else {
            return;
        };
        let _ = dispatch2::DispatchQueue::main().after(when, || {
            super::with_host(|host| {
                host.timer = None;
                host.wake();
            });
        });
    }

    /// The view's size, scale and safe area changed (layout, rotation).
    fn layout(&mut self) {
        let bounds = self.view.bounds();
        let scale = self.view.contentScaleFactor() as f32;
        let insets = self.view.safeAreaInsets();
        let size = (bounds.size.width as f32, bounds.size.height as f32);
        self.layer.resize(size, scale);
        let rt = self.layer.runtime_mut();
        rt.set_safe_area([
            insets.top as f32,
            insets.right as f32,
            insets.bottom as f32,
            insets.left as f32,
        ]);
        rt.state.window_sized(size.0, size.1);
        self.wake();
    }

    /// The scene went to the background, or came back. In the background every pane detaches,
    /// so the size goes back to the desktop at once, and the core stays for a quick return
    /// ([`Host::keep_core`]); back, the panes attach again, over it if it's still there, else
    /// over a new connection (`docs/ios.md` "In the background").
    pub fn background(&mut self, background: bool) {
        if self.background == background {
            return;
        }
        self.background = background;
        let mtm = MainThreadMarker::from(&*self.view);
        if background {
            self.held = None;
            self.link.setPaused(true);
            self.trace.start("background", &self.layer.runtime().state);
            self.keep_core(mtm);
        } else {
            end_keeping(mtm);
            let let_go = std::mem::take(&mut self.let_go);
            let rt = self.layer.runtime_mut();
            if let_go && let Some(connection) = &self.connection {
                rt.state.connect(connection.link());
            }
            rt.state.resume();
            let what = if let_go {
                "back, connecting"
            } else {
                "back, core kept"
            };
            self.trace.start(what, &self.layer.runtime().state);
            self.layout();
            // A keyboard that came or went while away may have sent its notification then.
            self.hardware_keyboard_changed();
        }
    }

    /// Going to the background: the panes detach now, and a background task keeps the core and
    /// its connection, so a return within its time only reattaches them (Apple's TN2277, "keep
    /// the socket open … the user switches … and then quickly switches back"). When the task's
    /// time is up, the core goes ([`Host::let_go`]). With no core to keep, or no task to keep
    /// it with, it goes now.
    fn keep_core(&mut self, mtm: MainThreadMarker) {
        if self.connection.is_none() {
            self.let_go();
            return;
        }
        self.layer.runtime_mut().state.pause();
        // Its handler runs on the main thread, and must not wait on the network: letting the
        // core go closes it on a thread of its own.
        let expired = RcBlock::new(move || {
            super::with_host(Host::let_go);
            end_keeping(mtm);
        });
        let name = NSString::from_str("horde: the core's connection");
        let task = UIApplication::sharedApplication(mtm)
            .beginBackgroundTaskWithName_expirationHandler(Some(&name), Some(&expired));
        // SAFETY: a constant UIKit defines.
        if task == unsafe { UIBackgroundTaskInvalid } {
            self.let_go();
        } else {
            KEEPING.store(task, Ordering::Release);
        }
    }

    /// The core goes, in the background: the connection closes off the UI thread, and uploads
    /// under way end and say so when the app is back (`State::disconnect`).
    fn let_go(&mut self) {
        if !self.background || self.let_go {
            return;
        }
        self.let_go = true;
        self.layer
            .runtime_mut()
            .state
            .disconnect("in the background");
        self.trace.note("core let go");
    }

    /// The path monitor reported `path` (`described` for the trace): `HORDE_IOS_TRACE`
    /// notes every report, whether it `matters` or not.
    pub fn path_reported(&mut self, path: &Path, described: &str, matters: bool) {
        self.trace.note(&format!(
            "path: satisfied {}, interfaces [{}], {described}, matters {matters}",
            path.satisfied,
            path.interfaces.join(", ")
        ));
    }

    /// The device's network changed in a way that matters ([`crate::network::matters`]): the
    /// core's connection is tested, or replaced at once if it can't carry on.
    pub fn network_changed(&mut self, path: &Path) {
        let what = format!("network: {}", path.interfaces.join(", "));
        self.layer.runtime_mut().state.network_changed();
        self.trace.start(&what, &self.layer.runtime().state);
        self.wake();
    }

    /// The scene became active or stopped being active: the window's focus, as on the desktop.
    pub fn active(&mut self, active: bool) {
        self.layer
            .runtime_mut()
            .update(|s, tx| State::on_focus(s, active, tx));
        self.layer.runtime_mut().window_focus(active);
        self.wake();
    }

    /// A finger on the screen: Rune's touch (taps, long presses, scrolling lists), and on a
    /// terminal a scroll (`State::finger_drag`).
    fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32, time: f64) {
        let rt = self.layer.runtime_mut();
        match phase {
            TouchPhase::Started => {
                rt.state.ios_finger(true);
                self.landed = Some((id, x, y));
            }
            TouchPhase::Ended if is_tap(self.landed, id, x, y) => rt.state.ios_tapped(),
            _ => {}
        }
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            self.landed = None;
        }
        rt.touch(id, phase, x, y, time);
        self.wake();
    }

    /// The iPad's pointer (a trackpad or a mouse), which UIKit reports as touches: a mouse, as
    /// on the desktop, so a drag on a terminal selects.
    fn pointer(&mut self, phase: TouchPhase, x: f32, y: f32) {
        let rt = self.layer.runtime_mut();
        match phase {
            TouchPhase::Started => {
                rt.state.ios_finger(false);
                self.landed = Some((0, x, y));
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
            }
            TouchPhase::Moved => rt.pointer_move(x, y),
            TouchPhase::Ended => {
                if is_tap(self.landed.take(), 0, x, y) {
                    rt.state.ios_tapped();
                }
                rt.pointer_up(x, y)
            }
            TouchPhase::Cancelled => rt.cancel_pointer(),
        }
        self.wake();
    }

    /// A trackpad's two fingers or a mouse wheel on the iPad: scrolls point by point, as the
    /// desktop's trackpad does (UIKit reports both as translations in points).
    fn scroll(&mut self, state: UIGestureRecognizerState, at: (f32, f32), moved: (f32, f32)) {
        let rt = self.layer.runtime_mut();
        let (phase, delta) = match state {
            UIGestureRecognizerState::Began => {
                rt.state.ios_finger(false);
                (GesturePhase::Began, moved)
            }
            UIGestureRecognizerState::Changed => (
                GesturePhase::Moved,
                (moved.0 - self.scrolled.0, moved.1 - self.scrolled.1),
            ),
            _ => (GesturePhase::Ended, (0.0, 0.0)),
        };
        self.scrolled = if phase == GesturePhase::Ended {
            (0.0, 0.0)
        } else {
            moved
        };
        rt.wheel_event(
            WheelEvent::new(delta.0, delta.1)
                .at(at.0, at.1)
                .precise(true)
                .phase(phase),
        );
        self.wake();
    }

    /// A pinch on the screen: the terminal font size follows it, from where it started.
    fn pinch(&mut self, state: UIGestureRecognizerState, scale: f32) {
        let s = &mut self.layer.runtime_mut().state;
        match state {
            UIGestureRecognizerState::Began => self.pinch_from = Some(s.config.settings.font_size),
            UIGestureRecognizerState::Changed => {
                if let Some(from) = self.pinch_from {
                    s.ios_font_size(from * scale);
                }
            }
            _ => self.pinch_from = None,
        }
        self.wake();
    }

    /// A hardware key went down or up. UIKit doesn't repeat a held key, so a key held down
    /// repeats here, after macOS's delay and at its rate, as on the desktop.
    fn key(&mut self, press: keys::Press, down: bool) {
        if let keys::Press::Key { physical, .. } = &press {
            if down {
                let turn = self.held.as_ref().map_or(0, |(_, t)| t + 1);
                self.held = Some((press.clone(), turn));
                self.repeat_after(turn, REPEAT_DELAY);
            } else if self.held.as_ref().is_some_and(
                |(p, _)| matches!(p, keys::Press::Key { physical: h, .. } if h == physical),
            ) {
                self.held = None;
            }
        }
        self.deliver(press, down, false);
    }

    fn deliver(&mut self, press: keys::Press, down: bool, repeat: bool) {
        let rt = self.layer.runtime_mut();
        match press {
            keys::Press::Key {
                event,
                physical,
                base,
            } => {
                let input = PhysicalInput::Key {
                    key: physical,
                    mods: event.mods,
                    pressed: down,
                    repeat,
                    text: None,
                    consumed_mods: Default::default(),
                };
                rt.physical_key_input(input, event, base);
            }
            keys::Press::Modifiers(mods) => rt.update(|s, tx| State::on_modifiers(s, mods, tx)),
        }
        self.wake();
    }

    /// The held key's next repeat, `secs` from now, if it's still the same press then.
    fn repeat_after(&self, turn: u64, secs: f64) {
        let Ok(when) = dispatch2::DispatchTime::try_from(Duration::from_secs_f64(secs)) else {
            return;
        };
        let _ = dispatch2::DispatchQueue::main().after(when, move || {
            super::with_host(|host| {
                let Some((press, t)) = host.held.clone() else {
                    return;
                };
                if t != turn || host.background {
                    return;
                }
                host.deliver(press, true, true);
                host.repeat_after(turn, REPEAT_EVERY);
            });
        });
    }

    /// A key the key bar or the on-screen keyboard typed.
    fn send(&mut self, press: Press) {
        let rt = self.layer.runtime_mut();
        match press
            .base
            .and_then(keys::physical_of)
            .or_else(|| keys::physical_of_key(&press.event.key))
        {
            Some(physical) => rt.key_with(press.event, physical, press.base),
            None => rt.key(press.event),
        }
    }

    /// Text from the on-screen keyboard, dictation or a paste through the keyboard, with the key
    /// bar's modifiers on it.
    fn text(&mut self, text: &str) {
        for event in keys::typed(text) {
            let presses = self.layer.runtime_mut().state.ios_typed(event);
            for press in presses {
                self.send(press);
            }
        }
        self.wake();
    }

    /// What the native settings show.
    pub fn settings(&self) -> Option<herdr_frontend::ios::Settings> {
        self.layer.runtime().state.ios_settings()
    }

    /// A saved machine, for its form.
    pub fn machine(&self, name: &str) -> Option<Machine> {
        self.layer
            .runtime()
            .state
            .ios()?
            .machines
            .get(name)
            .cloned()
    }

    /// The machine form's Add (`old` is `None`) or Save.
    pub fn save_machine(
        &mut self,
        old: Option<&str>,
        name: &str,
        destination: &str,
    ) -> Result<(), String> {
        let s = &mut self.layer.runtime_mut().state;
        let saved = match old {
            None => s.ios_add_machine(name, destination),
            Some(old) => s.ios_edit_machine(old, name, destination),
        }?;
        // The machine connected to, edited: a new address reconnects there; a rename alone
        // (or nothing changed) keeps the session and only follows the name.
        if let Some(c) = self
            .connection
            .as_mut()
            .filter(|c| Some(c.machine.name.as_str()) == old)
        {
            let m = &c.machine;
            if (&m.user, &m.host, m.port) == (&saved.user, &saved.host, saved.port) {
                c.machine.name = saved.name;
            } else {
                self.switch(Some(saved));
            }
        }
        self.wake();
        Ok(())
    }

    pub fn delete_machine(&mut self, name: &str) {
        self.layer.runtime_mut().state.ios_remove_machine(name);
        // The machine connected to, deleted: its session ends with it.
        if self
            .connection
            .as_ref()
            .is_some_and(|c| c.machine.name == name)
        {
            self.switch(None);
        }
        self.wake();
    }

    /// The terminal font size, from the settings' stepper.
    pub fn font_size(&mut self, size: f32) {
        self.layer.runtime_mut().state.ios_font_size(size);
        self.wake();
    }

    /// Opens Files over the settings page `page`, to add font files.
    pub fn pick_fonts_from(&self, page: &objc2_ui_kit::UIViewController) {
        super::ui::pick_fonts_over(page, crate::app::fonts(&self.boot.home));
    }

    /// The rest of what a settings row does.
    pub fn settings_act(&mut self, act: &crate::settings::Act) {
        use crate::settings::Act;
        let s = &mut self.layer.runtime_mut().state;
        match act {
            Act::PickFont(family) => s.ios_font(Some(family.clone())),
            Act::CopyKey => {
                if let Some(ios) = s.ios() {
                    super::ui::copy(&ios.key.public);
                }
            }
            Act::CopySetup => {
                if let Some(ios) = s.ios() {
                    super::ui::copy(&ios.key.authorize);
                }
            }
            Act::Connect(name) => {
                if let Some(ios) = s.ios.as_mut() {
                    ios.connect(name);
                }
            }
            _ => {}
        }
        self.wake();
    }

    /// The clipboard into `address`'s terminal: its text pasted now (true), else its images and
    /// files read and sent there ([`super::send::paste`]).
    fn paste(&mut self, address: String, image_only: bool) -> bool {
        let Some(text) = super::send::paste(address.clone(), image_only, self.era) else {
            return false;
        };
        self.layer
            .runtime_mut()
            .update(|s, tx| s.ios_pasted(&address, &text, tx));
        true
    }

    /// Whether what [`Host::waiting`] holds can go: the app is in front and its core connected,
    /// or failing to connect (the files then say so, rather than wait with no sign).
    fn can_send(&self) -> bool {
        !self.background
            && matches!(
                self.layer.runtime().state.status,
                Status::Connected | Status::Down(_)
            )
    }

    /// Sends what waited, once it can go; after a frame, so a toast's time starts now.
    fn unwait(&mut self) {
        if self.waiting.is_empty() || !self.can_send() {
            return;
        }
        for waiting in std::mem::take(&mut self.waiting) {
            match waiting {
                Waiting::Files(era, address, uploads) => self.send_files(era, &address, uploads),
                Waiting::Toast(era, title, body) => self.toast_error(era, &title, &body),
            }
        }
    }

    /// Files read for `address`'s terminal (`super::send`) in `era`: sent to its machine, unless
    /// the app has connected to another one since. While the app is in the background, or its
    /// core is still connecting, they wait ([`Host::unwait`]).
    pub fn send_files(
        &mut self,
        era: u64,
        address: &str,
        uploads: Vec<herdr_frontend::link::Upload>,
    ) {
        if era != self.era {
            return;
        }
        if !self.can_send() {
            self.waiting
                .push(Waiting::Files(era, address.to_owned(), uploads));
            self.wake();
            return;
        }
        self.layer
            .runtime_mut()
            .update(|s, tx| s.ios_send(address, uploads, tx));
        self.wake();
    }

    /// An in-app error toast (what the host couldn't do).
    pub fn toast_error(&mut self, era: u64, title: &str, body: &str) {
        if era != self.era {
            return;
        }
        if self.background {
            self.waiting
                .push(Waiting::Toast(era, title.to_owned(), body.to_owned()));
            return;
        }
        self.layer.runtime_mut().state.ios_error(title, body);
        self.wake();
    }

    /// Font files were picked in Files and copied in: the first one's family draws the
    /// terminals.
    pub fn fonts_imported(&mut self, family: String) {
        self.layer.runtime_mut().state.ios_font(Some(family));
        self.wake();
    }

    /// UIKit moved the keyboard: `points` of it cover the view now. Going away while the app
    /// wanted it means the person put it away (its dismiss key), so the app stops asking for it
    /// instead of bringing it straight back. Not when a hardware keyboard took its place: that
    /// one going away brings it back as it was.
    fn keyboard_inset(&mut self, points: f32) {
        self.keyboard_height = points;
        if points <= 0.0 && self.view.ivars().soft.get() && !hardware_keyboard() {
            let rt = self.layer.runtime_mut();
            let focused = rt.presented_focus_key().map(str::to_owned);
            rt.state.ios_keyboard_dismissed(focused.as_deref());
        }
        self.apply_keyboard_inset();
    }

    /// A hardware keyboard connected or the last one went away (`GCKeyboard`'s notifications),
    /// or the app is starting: the key bar hides while one is there.
    fn hardware_keyboard_changed(&mut self) {
        let connected = hardware_keyboard();
        let rt = self.layer.runtime_mut();
        if rt
            .state
            .ios()
            .is_some_and(|i| i.hardware_keyboard != connected)
        {
            rt.update(|s, _| s.ios_hardware_keyboard(connected));
            self.wake();
        }
    }
}

/// Whether a hardware keyboard is connected: all of them are one coalesced keyboard.
fn hardware_keyboard() -> bool {
    // SAFETY: a class property read on the main thread.
    unsafe { GCKeyboard::coalescedKeyboard() }.is_some()
}

define_class!(
    // SAFETY: `UIViewController` has no subclassing requirements, and `Controller` has no `Drop`.
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrViewController"]
    pub struct Controller;

    impl Controller {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            let view = MetalView::new(self.mtm());
            // SAFETY: `setView:` takes a `UIView`.
            let _: () = unsafe { msg_send![self, setView: &*view] };
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn view_did_layout_subviews(&self) {
            // SAFETY: `UIViewController`'s `viewDidLayoutSubviews` has this signature.
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            if let Some(view) = self.view().and_then(|v| v.downcast::<MetalView>().ok()) {
                view.start();
            }
            super::with_host(Host::layout);
        }

        #[unsafe(method(viewSafeAreaInsetsDidChange))]
        fn view_safe_area_insets_did_change(&self) {
            // SAFETY: `UIViewController`'s `viewSafeAreaInsetsDidChange` has this signature.
            let _: () = unsafe { msg_send![super(self), viewSafeAreaInsetsDidChange] };
            super::with_host(Host::layout);
        }

        #[unsafe(method(viewDidAppear:))]
        fn view_did_appear(&self, animated: bool) {
            // SAFETY: `UIViewController`'s `viewDidAppear:` has this signature.
            let _: () = unsafe { msg_send![super(self), viewDidAppear: animated] };
            if let Some(view) = self.view() {
                view.becomeFirstResponder();
            }
        }

        #[unsafe(method(prefersHomeIndicatorAutoHidden))]
        fn prefers_home_indicator_auto_hidden(&self) -> bool {
            true
        }
    }
);

impl Controller {
    pub fn new(mtm: MainThreadMarker) -> Retained<Controller> {
        // SAFETY: `UIViewController`'s `init` has this signature.
        unsafe { msg_send![Controller::alloc(mtm), init] }
    }
}

/// The Metal view's own state.
pub struct ViewIvars {
    started: Cell<bool>,
    /// The on-screen keyboard is wanted: `inputView` is UIKit's keyboard, not [`Self::none`].
    soft: Cell<bool>,
    /// An empty input view, standing in for the keyboard while it's hidden.
    none: RefCell<Option<Retained<UIView>>>,
}

define_class!(
    // SAFETY: `UIView` has no subclassing requirements, and `MetalView` has no `Drop`.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrMetalView"]
    #[ivars = ViewIvars]
    pub struct MetalView;

    impl MetalView {
        #[unsafe(method(layerClass))]
        fn layer_class() -> &'static AnyClass {
            CAMetalLayer::class()
        }

        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            true
        }

        /// UIKit's keyboard while it's wanted, else an empty view in its place.
        #[unsafe(method_id(inputView))]
        fn input_view(&self) -> Option<Retained<UIView>> {
            if self.ivars().soft.get() {
                None
            } else {
                self.ivars().none.borrow().clone()
            }
        }

        /// The display link's callback.
        #[unsafe(method(step:))]
        fn step(&self, _link: &CADisplayLink) {
            super::with_host(Host::tick);
        }

        #[unsafe(method(pinch:))]
        fn pinch(&self, recognizer: &UIPinchGestureRecognizer) {
            let state = recognizer.state();
            let scale = recognizer.scale() as f32;
            super::with_host(|host| host.pinch(state, scale));
        }

        #[unsafe(method(scroll:))]
        fn scroll(&self, recognizer: &UIPanGestureRecognizer) {
            let state = recognizer.state();
            let at = recognizer.locationInView(Some(self));
            let moved = recognizer.translationInView(Some(self));
            super::with_host(|host| {
                host.scroll(
                    state,
                    (at.x as f32, at.y as f32),
                    (moved.x as f32, moved.y as f32),
                )
            });
        }

        #[unsafe(method(swipeLeft:))]
        fn swipe_left(&self, recognizer: &UISwipeGestureRecognizer) {
            let at = recognizer.locationInView(Some(self));
            let x = (at.x - self.safeAreaInsets().left) as f32;
            super::with_host(|host| {
                host.layer
                    .runtime_mut()
                    .update(|s, tx| s.ios_swiped_left(x, tx));
                host.wake();
            });
        }

        #[unsafe(method(keyboardWillChange:))]
        fn keyboard_will_change(&self, note: &NSNotification) {
            let inset = self.keyboard_overlap(note);
            super::with_host(|host| host.keyboard_inset(inset));
        }

        #[unsafe(method(hardwareKeyboard:))]
        fn hardware_keyboard(&self, _note: &NSNotification) {
            super::with_host(Host::hardware_keyboard_changed);
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.touches(touches, TouchPhase::Started);
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.touches(touches, TouchPhase::Moved);
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.touches(touches, TouchPhase::Ended);
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, _event: Option<&UIEvent>) {
            self.touches(touches, TouchPhase::Cancelled);
        }

        #[unsafe(method(pressesBegan:withEvent:))]
        fn presses_began(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !self.presses(presses, true) {
                // SAFETY: `UIResponder`'s `pressesBegan:withEvent:` has this signature.
                let _: () = unsafe { msg_send![super(self), pressesBegan: presses, withEvent: event] };
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn presses_ended(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !self.presses(presses, false) {
                // SAFETY: `UIResponder`'s `pressesEnded:withEvent:` has this signature.
                let _: () = unsafe { msg_send![super(self), pressesEnded: presses, withEvent: event] };
            }
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn presses_cancelled(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !self.presses(presses, false) {
                // SAFETY: `UIResponder`'s `pressesCancelled:withEvent:` has this signature.
                let _: () =
                    unsafe { msg_send![super(self), pressesCancelled: presses, withEvent: event] };
            }
        }
    }

    // SAFETY: `NSObjectProtocol` has no safety requirements.
    unsafe impl NSObjectProtocol for MetalView {}

    // SAFETY: each method has the selector's signature. The on-screen keyboard types as a
    // terminal wants: nothing corrected, capitalized, or made smart.
    unsafe impl UITextInputTraits for MetalView {
        #[unsafe(method(autocapitalizationType))]
        fn autocapitalization_type(&self) -> UITextAutocapitalizationType {
            UITextAutocapitalizationType::None
        }

        #[unsafe(method(autocorrectionType))]
        fn autocorrection_type(&self) -> UITextAutocorrectionType {
            UITextAutocorrectionType::No
        }

        #[unsafe(method(spellCheckingType))]
        fn spell_checking_type(&self) -> UITextSpellCheckingType {
            UITextSpellCheckingType::No
        }

        #[unsafe(method(smartQuotesType))]
        fn smart_quotes_type(&self) -> UITextSmartQuotesType {
            UITextSmartQuotesType::No
        }

        #[unsafe(method(smartDashesType))]
        fn smart_dashes_type(&self) -> UITextSmartDashesType {
            UITextSmartDashesType::No
        }

        #[unsafe(method(smartInsertDeleteType))]
        fn smart_insert_delete_type(&self) -> UITextSmartInsertDeleteType {
            UITextSmartInsertDeleteType::No
        }

        #[unsafe(method(keyboardAppearance))]
        fn keyboard_appearance(&self) -> UIKeyboardAppearance {
            UIKeyboardAppearance::Dark
        }
    }

    // SAFETY: each method has the selector's signature.
    unsafe impl UIKeyInput for MetalView {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
            // Always: so Backspace on an empty line still reaches the terminal.
            true
        }

        #[unsafe(method(insertText:))]
        fn insert_text(&self, text: &NSString) {
            let text = text.to_string();
            super::with_host(|host| host.text(&text));
        }

        #[unsafe(method(deleteBackward))]
        fn delete_backward(&self) {
            super::with_host(|host| host.text("\u{8}"));
        }
    }
);

impl MetalView {
    fn new(mtm: MainThreadMarker) -> Retained<MetalView> {
        let none = UIView::initWithFrame(
            UIView::alloc(mtm),
            CGRect::new(Default::default(), CGSize::new(0.0, 0.0)),
        );
        let this = MetalView::alloc(mtm).set_ivars(ViewIvars {
            started: Cell::new(false),
            soft: Cell::new(false),
            none: RefCell::new(Some(none)),
        });
        // SAFETY: `UIView`'s `init` has this signature.
        let view: Retained<MetalView> = unsafe { msg_send![super(this), init] };
        view.setMultipleTouchEnabled(true);
        view
    }

    /// Shows or hides the on-screen keyboard, staying first responder. True when that changed.
    fn set_soft_keyboard(&self, on: bool) -> bool {
        // The input view is decided before the view becomes first responder again (after the
        // keyboard's dismiss key resigned it), so UIKit brings back only what's wanted.
        let changed = self.ivars().soft.replace(on) != on;
        if !self.isFirstResponder() {
            self.becomeFirstResponder();
        } else if changed {
            self.reloadInputViews();
        }
        changed
    }

    /// Mounts the runtime on the layer and starts the display link, once the view has its size.
    fn start(&self) {
        let mtm = self.mtm();
        if self.ivars().started.get() || self.window().is_none() {
            return;
        }
        let bounds = self.bounds();
        if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
            return;
        }
        self.ivars().started.set(true);
        let layer = self.layer();
        let scale = self
            .window()
            .map(|w| w.screen().scale())
            .unwrap_or_else(|| self.contentScaleFactor());
        self.setContentScaleFactor(scale);
        layer.setContentsScale(scale);
        let viewport = (bounds.size.width as f32, bounds.size.height as f32);
        // SAFETY: a plain property read on the main thread.
        let style = unsafe { self.traitCollection().userInterfaceStyle() };
        let dark = style != UIUserInterfaceStyle::Light;
        let device = UIDevice::currentDevice(mtm);
        let kind = if device.userInterfaceIdiom() == UIUserInterfaceIdiom::Pad {
            Device::Pad
        } else {
            Device::Phone
        };
        let boot = Boot::new(kind, &device.name().to_string());
        let (spec, state, connection) = boot.state(None, None);
        let layer_ptr = Retained::as_ptr(&layer) as *mut c_void;
        // SAFETY: the layer is this view's `CAMetalLayer` (`layerClass`), which lives as long as
        // the view, and the view lives as long as the app; this runs on the main thread.
        let host = unsafe {
            LayerHost::from_core_animation_layer(
                layer_ptr,
                &spec,
                state,
                viewport,
                scale as f32,
                dark,
                super::waker(),
            )
        };
        let mut layer_host = match host {
            Ok(host) => host,
            Err(e) => {
                eprintln!("herdr-frontend-ios: can't draw: {e}");
                return;
            }
        };
        crate::app::started(layer_host.runtime_mut());
        // SAFETY: `step:` is this class's method taking the display link.
        let link =
            unsafe { CADisplayLink::displayLinkWithTarget_selector(self.as_ref(), sel!(step:)) };
        link.setPreferredFrameRateRange(CAFrameRateRange {
            minimum: 60.0,
            maximum: 120.0,
            preferred: 120.0,
        });
        // SAFETY: the main run loop, in its default mode.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSDefaultRunLoopMode) };
        let center = NSNotificationCenter::defaultCenter();
        // SAFETY: `keyboardWillChange:` is this class's method taking the notification; the view
        // lives as long as the app, so it never has to stop observing.
        unsafe {
            center.addObserver_selector_name_object(
                self.as_ref(),
                sel!(keyboardWillChange:),
                Some(UIKeyboardWillChangeFrameNotification),
                None,
            );
        }
        // SAFETY: `hardwareKeyboard:` is this class's method taking the notification, the names
        // are GameController's statics, and the view lives as long as the app.
        unsafe {
            for name in [
                GCKeyboardDidConnectNotification,
                GCKeyboardDidDisconnectNotification,
            ] {
                center.addObserver_selector_name_object(
                    self.as_ref(),
                    sel!(hardwareKeyboard:),
                    Some(name),
                    None,
                );
            }
        }
        // SAFETY: `pinch:` is this class's method taking the recognizer.
        let pinch = unsafe {
            UIPinchGestureRecognizer::initWithTarget_action(
                UIPinchGestureRecognizer::alloc(mtm),
                Some(self.as_ref()),
                Some(sel!(pinch:)),
            )
        };
        self.addGestureRecognizer(&pinch);
        // A trackpad's or a mouse wheel's scrolls, which come as no touches: only a pan with
        // scroll types gets them. It takes no touches, so a finger keeps Rune's touch path.
        // SAFETY: `scroll:` is this class's method taking the recognizer.
        let scroll = unsafe {
            UIPanGestureRecognizer::initWithTarget_action(
                UIPanGestureRecognizer::alloc(mtm),
                Some(self.as_ref()),
                Some(sel!(scroll:)),
            )
        };
        scroll.setAllowedScrollTypesMask(UIScrollTypeMask::All);
        scroll.setAllowedTouchTypes(&NSArray::new());
        self.addGestureRecognizer(&scroll);
        // A swipe to the left across the Agents drawer closes it (`State::ios_swiped_left`). The
        // touches still reach Rune, so the list under the finger scrolls as it would.
        // SAFETY: `swipeLeft:` is this class's method taking the recognizer.
        let swipe = unsafe {
            UISwipeGestureRecognizer::initWithTarget_action(
                UISwipeGestureRecognizer::alloc(mtm),
                Some(self.as_ref()),
                Some(sel!(swipeLeft:)),
            )
        };
        swipe.setDirection(UISwipeGestureRecognizerDirection::Left);
        swipe.setCancelsTouchesInView(false);
        self.addGestureRecognizer(&swipe);
        super::install(Host {
            layer: layer_host,
            view: self.retain(),
            link,
            boot,
            connection,
            background: false,
            let_go: false,
            trace: Trace::default(),
            timer: None,
            pinch_from: None,
            keyboard_height: 0.0,
            held: None,
            scrolled: (0.0, 0.0),
            landed: None,
            status_seen: String::new(),
            era: 0,
            waiting: Vec::new(),
        });
        super::with_host(Host::layout);
        // One connected at launch sends no notification.
        super::with_host(Host::hardware_keyboard_changed);
        // `HORDE_IOS_OPEN=settings|font|machines|add-machine`: opens that native page at
        // launch, for screenshots of the simulator, which has no touch to drive.
        let open = std::env::var("HORDE_IOS_OPEN").unwrap_or_default();
        if let Some(pages) = {
            use crate::settings::Page;
            match open.as_str() {
                "settings" => Some(vec![]),
                "font" => Some(vec![Page::Font]),
                "machines" => Some(vec![Page::Machines]),
                "add-machine" => Some(vec![Page::Machines, Page::Form(None)]),
                _ => None,
            }
        } {
            let pad = kind == Device::Pad;
            let when = dispatch2::DispatchTime::try_from(Duration::from_millis(800))
                .unwrap_or(dispatch2::DispatchTime::NOW);
            let _ = dispatch2::DispatchQueue::main().after(when, move || {
                let root = super::with_host(|host| {
                    host.view.window().and_then(|w| w.rootViewController())
                })
                .flatten();
                if let Some(root) = root {
                    super::settings::open_at(&root, pad, &pages);
                }
            });
        }
    }

    fn layer(&self) -> Retained<CAMetalLayer> {
        let layer = UIView::layer(self);
        layer
            .downcast::<CAMetalLayer>()
            .expect("the view's layer is a CAMetalLayer (`layerClass`)")
    }

    /// How far the keyboard in `note` covers this view from the bottom, in points.
    fn keyboard_overlap(&self, note: &NSNotification) -> f32 {
        let Some(info) = note.userInfo() else {
            return 0.0;
        };
        // SAFETY: the key is UIKit's own constant.
        let key = unsafe { UIKeyboardFrameEndUserInfoKey };
        let Some(value) = info
            .objectForKey(key)
            .and_then(|v| v.downcast::<NSValue>().ok())
        else {
            return 0.0;
        };
        // SAFETY: the end frame is an `NSValue` holding a `CGRect`, in screen coordinates.
        let frame: CGRect = unsafe { msg_send![&*value, CGRectValue] };
        let Some(window) = self.window() else {
            return 0.0;
        };
        let screen = window.screen();
        let space = screen.coordinateSpace();
        let local = self.convertRect_fromCoordinateSpace(frame, &space);
        let bounds = self.bounds();
        let top = local.origin.y.max(0.0);
        (bounds.size.height - top).max(0.0) as f32
    }

    fn touches(&self, touches: &NSSet<UITouch>, phase: TouchPhase) {
        for touch in touches.iter() {
            let at = touch.locationInView(Some(self));
            let (x, y) = (at.x as f32, at.y as f32);
            if touch.r#type() == UITouchType::IndirectPointer {
                super::with_host(|host| host.pointer(phase, x, y));
                continue;
            }
            let id = Retained::as_ptr(&touch) as u64;
            let time = touch.timestamp();
            super::with_host(|host| host.touch(id, phase, x, y, time));
        }
    }

    /// Hardware keys: true when every press was a key the runtime took.
    fn presses(&self, presses: &NSSet<UIPress>, down: bool) -> bool {
        let mtm = self.mtm();
        let mut all = true;
        for press in presses.iter() {
            let Some(key) = press.key(mtm) else {
                all = false;
                continue;
            };
            let raw = keys::Raw {
                usage: key.keyCode().0 as u32,
                characters: key.characters().to_string(),
                unmodified: key.charactersIgnoringModifiers().to_string(),
                flags: key.modifierFlags().0 as u32,
            };
            let Some(press) = keys::press(&raw) else {
                all = false;
                continue;
            };
            super::with_host(|host| host.key(press, down));
        }
        all
    }
}
