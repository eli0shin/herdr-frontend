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

const REPEAT_DELAY: f64 = 0.375;
const REPEAT_EVERY: f64 = 0.09;

static KEEPING: AtomicUsize = AtomicUsize::new(0);

fn end_keeping(mtm: MainThreadMarker) {
    let task: UIBackgroundTaskIdentifier = KEEPING.swap(0, Ordering::AcqRel);
    if task != unsafe { UIBackgroundTaskInvalid } {
        UIApplication::sharedApplication(mtm).endBackgroundTask(task);
    }
}

pub struct Host {
    layer: LayerHost<State>,
    view: Retained<MetalView>,
    link: Retained<CADisplayLink>,
    boot: Boot,
    connection: Option<Connection>,
    background: bool,
    let_go: bool,
    trace: Trace,
    timer: Option<f64>,
    pinch_from: Option<f32>,
    keyboard_height: f32,
    held: Option<(keys::Press, u64)>,
    scrolled: (f32, f32),
    landed: Option<(u64, f32, f32)>,
    status_seen: String,
    era: u64,
    waiting: Vec<Waiting>,
}

enum Waiting {
    Files(u64, String, Vec<herdr_frontend::link::Upload>),
    Toast(u64, String, String),
}

fn is_tap(landed: Option<(u64, f32, f32)>, id: u64, x: f32, y: f32) -> bool {
    const SLOP: f32 = 10.0;
    landed.is_some_and(|(i, lx, ly)| i == id && (x - lx).abs() < SLOP && (y - ly).abs() < SLOP)
}

impl Host {
    pub fn wake(&mut self) {
        if !self.background {
            self.link.setPaused(false);
        }
    }

    fn tick(&mut self) {
        let frame = self.layer.frame();
        let asked = self.serve();
        self.unwait();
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

    fn serve(&mut self) -> bool {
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

    fn switch(&mut self, machine: Option<Machine>) {
        let rt = self.layer.runtime_mut();
        rt.state.release_link();
        let ios = rt.state.ios.take().map(|ios| *ios);
        let (_, state, connection) = self.boot.state(machine, ios);
        rt.state = state;
        State::setup(&mut rt.state, super::waker());
        self.connection = connection;
        self.era += 1;
        self.layout();
        super::settings::refresh_soon();
    }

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

    fn keyboard(&mut self) {
        let rt = self.layer.runtime();
        let want = rt.state.wants_soft_keyboard(rt.presented_focus_key());
        if self.view.set_soft_keyboard(want) {
            self.apply_keyboard_inset();
        }
    }

    fn apply_keyboard_inset(&mut self) {
        let inset = if self.view.ivars().soft.get() {
            self.keyboard_height
        } else {
            0.0
        };
        self.layer.runtime_mut().set_keyboard_inset(inset);
        self.wake();
    }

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
            self.hardware_keyboard_changed();
        }
    }

    fn keep_core(&mut self, mtm: MainThreadMarker) {
        if self.connection.is_none() {
            self.let_go();
            return;
        }
        self.layer.runtime_mut().state.pause();
        let expired = RcBlock::new(move || {
            super::with_host(Host::let_go);
            end_keeping(mtm);
        });
        let name = NSString::from_str("horde: the core's connection");
        let task = UIApplication::sharedApplication(mtm)
            .beginBackgroundTaskWithName_expirationHandler(Some(&name), Some(&expired));
        if task == unsafe { UIBackgroundTaskInvalid } {
            self.let_go();
        } else {
            KEEPING.store(task, Ordering::Release);
        }
    }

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

    pub fn path_reported(&mut self, path: &Path, described: &str, matters: bool) {
        self.trace.note(&format!(
            "path: satisfied {}, interfaces [{}], {described}, matters {matters}",
            path.satisfied,
            path.interfaces.join(", ")
        ));
    }

    pub fn network_changed(&mut self, path: &Path) {
        let what = format!("network: {}", path.interfaces.join(", "));
        self.layer.runtime_mut().state.network_changed();
        self.trace.start(&what, &self.layer.runtime().state);
        self.wake();
    }

    pub fn active(&mut self, active: bool) {
        self.layer
            .runtime_mut()
            .update(|s, tx| State::on_focus(s, active, tx));
        self.layer.runtime_mut().window_focus(active);
        self.wake();
    }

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

    fn text(&mut self, text: &str) {
        for event in keys::typed(text) {
            let presses = self.layer.runtime_mut().state.ios_typed(event);
            for press in presses {
                self.send(press);
            }
        }
        self.wake();
    }

    pub fn settings(&self) -> Option<herdr_frontend::ios::Settings> {
        self.layer.runtime().state.ios_settings()
    }

    pub fn machine(&self, name: &str) -> Option<Machine> {
        self.layer
            .runtime()
            .state
            .ios()?
            .machines
            .get(name)
            .cloned()
    }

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
        if self
            .connection
            .as_ref()
            .is_some_and(|c| c.machine.name == name)
        {
            self.switch(None);
        }
        self.wake();
    }

    pub fn font_size(&mut self, size: f32) {
        self.layer.runtime_mut().state.ios_font_size(size);
        self.wake();
    }

    pub fn pick_fonts_from(&self, page: &objc2_ui_kit::UIViewController) {
        super::ui::pick_fonts_over(page, crate::app::fonts(&self.boot.home));
    }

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

    fn paste(&mut self, address: String, image_only: bool) -> bool {
        let Some(text) = super::send::paste(address.clone(), image_only, self.era) else {
            return false;
        };
        self.layer
            .runtime_mut()
            .update(|s, tx| s.ios_pasted(&address, &text, tx));
        true
    }

    fn can_send(&self) -> bool {
        !self.background
            && matches!(
                self.layer.runtime().state.status,
                Status::Connected | Status::Down(_)
            )
    }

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

    pub fn fonts_imported(&mut self, family: String) {
        self.layer.runtime_mut().state.ios_font(Some(family));
        self.wake();
    }

    fn keyboard_inset(&mut self, points: f32) {
        self.keyboard_height = points;
        if points <= 0.0 && self.view.ivars().soft.get() && !hardware_keyboard() {
            let rt = self.layer.runtime_mut();
            let focused = rt.presented_focus_key().map(str::to_owned);
            rt.state.ios_keyboard_dismissed(focused.as_deref());
        }
        self.apply_keyboard_inset();
    }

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

fn hardware_keyboard() -> bool {
    unsafe { GCKeyboard::coalescedKeyboard() }.is_some()
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "HerdrViewController"]
    pub struct Controller;

    impl Controller {
        #[unsafe(method(loadView))]
        fn load_view(&self) {
            let view = MetalView::new(self.mtm());
            let _: () = unsafe { msg_send![self, setView: &*view] };
        }

        #[unsafe(method(viewDidLayoutSubviews))]
        fn view_did_layout_subviews(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidLayoutSubviews] };
            if let Some(view) = self.view().and_then(|v| v.downcast::<MetalView>().ok()) {
                view.start();
            }
            super::with_host(Host::layout);
        }

        #[unsafe(method(viewSafeAreaInsetsDidChange))]
        fn view_safe_area_insets_did_change(&self) {
            let _: () = unsafe { msg_send![super(self), viewSafeAreaInsetsDidChange] };
            super::with_host(Host::layout);
        }

        #[unsafe(method(viewDidAppear:))]
        fn view_did_appear(&self, animated: bool) {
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
        unsafe { msg_send![Controller::alloc(mtm), init] }
    }
}

pub struct ViewIvars {
    started: Cell<bool>,
    soft: Cell<bool>,
    none: RefCell<Option<Retained<UIView>>>,
}

define_class!(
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

        #[unsafe(method_id(inputView))]
        fn input_view(&self) -> Option<Retained<UIView>> {
            if self.ivars().soft.get() {
                None
            } else {
                self.ivars().none.borrow().clone()
            }
        }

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
                let _: () = unsafe { msg_send![super(self), pressesBegan: presses, withEvent: event] };
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn presses_ended(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !self.presses(presses, false) {
                let _: () = unsafe { msg_send![super(self), pressesEnded: presses, withEvent: event] };
            }
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn presses_cancelled(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if !self.presses(presses, false) {
                let _: () =
                    unsafe { msg_send![super(self), pressesCancelled: presses, withEvent: event] };
            }
        }
    }

    unsafe impl NSObjectProtocol for MetalView {}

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

    unsafe impl UIKeyInput for MetalView {
        #[unsafe(method(hasText))]
        fn has_text(&self) -> bool {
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
        let view: Retained<MetalView> = unsafe { msg_send![super(this), init] };
        view.setMultipleTouchEnabled(true);
        view
    }

    fn set_soft_keyboard(&self, on: bool) -> bool {
        let changed = self.ivars().soft.replace(on) != on;
        if !self.isFirstResponder() {
            self.becomeFirstResponder();
        } else if changed {
            self.reloadInputViews();
        }
        changed
    }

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
        let link =
            unsafe { CADisplayLink::displayLinkWithTarget_selector(self.as_ref(), sel!(step:)) };
        link.setPreferredFrameRateRange(CAFrameRateRange {
            minimum: 60.0,
            maximum: 120.0,
            preferred: 120.0,
        });
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSDefaultRunLoopMode) };
        let center = NSNotificationCenter::defaultCenter();
        unsafe {
            center.addObserver_selector_name_object(
                self.as_ref(),
                sel!(keyboardWillChange:),
                Some(UIKeyboardWillChangeFrameNotification),
                None,
            );
        }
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
        let pinch = unsafe {
            UIPinchGestureRecognizer::initWithTarget_action(
                UIPinchGestureRecognizer::alloc(mtm),
                Some(self.as_ref()),
                Some(sel!(pinch:)),
            )
        };
        self.addGestureRecognizer(&pinch);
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
        super::with_host(Host::hardware_keyboard_changed);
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

    fn keyboard_overlap(&self, note: &NSNotification) -> f32 {
        let Some(info) = note.userInfo() else {
            return 0.0;
        };
        let key = unsafe { UIKeyboardFrameEndUserInfoKey };
        let Some(value) = info
            .objectForKey(key)
            .and_then(|v| v.downcast::<NSValue>().ok())
        else {
            return 0.0;
        };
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
