//! Horde on iPhone and iPad (`docs/ios.md`): the iOS app's state and rules, as plain
//! Rust, so every target builds and tests them. The UIKit host (`crates/ios`) runs the app, and
//! carries out the [`Request`]s it makes.
//!
//! - The machines ([`machines`]), the app's SSH key, and connecting to one machine's core.
//! - The settings the app writes: the terminal font and its size (`State::ios_font`).
//! - The key bar's modifiers ([`keybar`]), which apply to what the on-screen keyboard types.
//! - Touch on terminals (`State::finger_drag`), on tab pills ([`TabTouch`]) and when the
//!   on-screen keyboard is up.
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

/// Puts the Mac's default `keys.json` in `config` where the first iOS builds left the Linux one
/// (they took the Linux defaults; the keys are the Mac's, `docs/ios.md` "Keys"). A file the person
/// edited is left alone: only one that is exactly the Linux default is replaced.
pub fn fix_default_keys(config: &std::path::Path) {
    let path = config.join(model::KEY_FILE);
    if std::fs::read_to_string(&path).is_ok_and(|text| text == model::keys::ELI_LINUX_KEYS) {
        let _ = std::fs::write(&path, model::ELI_KEYS);
    }
}

/// Whether the Agents sidebar is a drawer over the terminal, which keeps its size, rather than
/// pushing it aside: always on iPhone, and on iPad in portrait (a `w` × `h` window taller than
/// wide). iPad landscape keeps the desktop's push layout.
pub fn drawer(device: Device, (w, h): (f32, f32)) -> bool {
    device == Device::Phone || h > w
}

/// The terminal font sizes the app sets (points), as a pinch or the settings step through them.
pub const FONT_MIN: f32 = 8.0;
pub const FONT_MAX: f32 = 32.0;

/// Which device the app runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Pad,
    Phone,
}

/// One of a touch selection's two handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

/// What the edit menu over a touch selection does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Paste,
    SelectAll,
    /// The terminal's own menu (rename, split, zoom, …), as a right-click opens it.
    More,
}

/// Where a touch selection's ends are in its pane, in points: each end's cell edge (the start's
/// left, the end's right), top and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub height: f32,
}

/// A flick coasting on after the finger let go, as a UIScrollView's does: its speed falls by
/// iOS's normal deceleration rate (0.998 a millisecond) until it stops.
#[derive(Clone, Debug, PartialEq)]
pub struct Coast {
    pub pane: String,
    /// Points a second, positive moving the content down.
    pub velocity: f32,
    /// When it last moved.
    pub at: f64,
}

impl Coast {
    /// UIScrollView's `decelerationRate.normal`, a millisecond.
    pub const DECELERATION: f32 = 0.998;
    /// Slower than this, a let-go isn't a flick, and a coast stops.
    pub const MIN_FLICK: f32 = 60.0;
    pub const STOP: f32 = 15.0;
    /// The fastest a coast goes, however many flicks add up.
    pub const MAX_SPEED: f32 = 30_000.0;

    /// The scroll from the last step to `now`, and where: `None` once it has stopped.
    pub fn step(&mut self, now: f64) -> Option<(String, f32)> {
        let dt = ((now - self.at) as f32).clamp(0.0, 0.1);
        self.at = now;
        let decay = Self::DECELERATION.powf(dt * 1000.0);
        // The distance travelled over `dt` as the speed decays exponentially.
        let ln = Self::DECELERATION.ln() * 1000.0;
        let dy = self.velocity * (decay - 1.0) / ln;
        self.velocity *= decay;
        (self.velocity.abs() >= Self::STOP).then(|| (self.pane.clone(), dy))
    }
}

/// What the native settings show (`State::ios_settings`).
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// The terminal font's family, and its size in points.
    pub font: String,
    pub size: f32,
    /// The families to pick from: SF Mono's and the files picked in Files.
    pub fonts: Vec<String>,
    pub machines: Vec<MachineRow>,
    /// The machine connected to, and the machines its core has added (relayed by it), each with
    /// whether it's up.
    pub connected: Option<String>,
    pub relayed: Vec<(String, bool)>,
    pub key: AppKey,
}

/// One saved machine, as the native list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct MachineRow {
    pub name: String,
    pub destination: String,
    /// It's the one connected to, and what that connection is doing, in words and as a state.
    pub connected: bool,
    pub status: String,
    pub line: Line,
}

/// A machine's connection, for its status dot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    Up,
    Connecting,
    #[default]
    Down,
}

/// What the app asks the host to do, after a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Connect to this machine's core, in place of the one connected now.
    Connect(Machine),
    /// Put this text on the clipboard.
    Copy(String),
    /// Paste the clipboard into this terminal: its text (`State::ios_pasted`), else its images
    /// and files, sent to the terminal's machine (`State::ios_send`).
    Paste(String),
    /// Send the clipboard's image to this terminal's machine, even when it has text too.
    PasteImage(String),
    /// Let the person pick photos (Photos) or files (Files) and send them to this terminal's
    /// machine (`State::ios_send`).
    Share(String),
    /// Let the person pick font files in Files, and import them.
    ImportFont,
    /// Send these keys, as if typed (the key bar's).
    Keys(Vec<Press>),
    /// Open the settings, native: floating in the middle on iPad, full screen on iPhone.
    OpenSettings,
    /// Open the settings at their Machines page.
    OpenMachines,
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
    /// A hardware keyboard is connected: the key bar hides, giving the terminal its rows, and
    /// comes back with `keyboard` as it was when the last one goes away.
    pub hardware_keyboard: bool,
    /// The element that had the focus when the system put the keyboard away (its dismiss key):
    /// a text field there doesn't bring it back until the next tap or another focus.
    pub dismissed: Option<String>,
    /// The last touch was a finger, not the iPad's pointer: a drag on a terminal scrolls it, as
    /// a trackpad's two fingers do on the desktop, and a tap brings up the keyboard.
    pub finger: bool,
    /// How far the finger on a terminal has moved (points), and whether it moved past a tap.
    pub dragged: f32,
    pub moved: bool,
    /// The finger's speed (points a second) and when it last moved, for a flick.
    pub velocity: f32,
    pub moved_at: f64,
    /// The speed of the flick the finger caught, which a flick the same way adds to.
    pub caught: Option<f32>,
    /// A flick coasting on.
    pub coast: Option<Coast>,
    /// The terminal a tap on a link was sent to, until its worker answers: the keyboard comes
    /// up then unless the link opened ([`crate::State::ios_tap_answered`]).
    pub tapped_link: Option<String>,
    /// The pane a long press selected text in, with the edit menu over it.
    pub selection: Option<String>,
    /// A selection handle being dragged: which, and where its tip was when the drag began
    /// (points in the pane).
    pub handle: Option<(Handle, (f32, f32))>,
    /// A finger on a tab pill (`view::tabs`).
    pub tab_touch: Option<TabTouch>,
    /// A swipe on a tab pill coasting on.
    pub strip_coast: Option<StripCoast>,
    pub requests: Vec<Request>,
}

/// A finger on a tab pill, from when it landed (`view::tabs`): a swipe scrolls the strip, a hold
/// then a move drags the tab to another pill's place, a hold let go where it landed opens the
/// tab's menu, and a tap shows the tab.
#[derive(Clone, Debug, PartialEq)]
pub struct TabTouch {
    pub tab: String,
    /// When it landed (the runtime's clock, seconds).
    pub at: f64,
    /// Where the strip was scrolled to then.
    pub from: f32,
    pub gesture: TabGesture,
    /// The finger's sideways travel when it last moved, when that was, and its speed then
    /// (points a second), for the fling a swipe ends in.
    pub last: f32,
    pub moved_at: f64,
    pub velocity: f32,
    /// Its travel as of an earlier frame, and that frame's time: the speed's start. The
    /// handlers of a frame's moves all see that frame's clock, so a move in the same frame as
    /// the last one measures from the frame before, not from it.
    pub prev: f32,
    pub prev_at: f64,
}

impl TabTouch {
    /// A finger held this long without moving holds the tab: a move drags it, letting go opens
    /// its menu (seconds; Rune's and UIKit's long press).
    pub const HOLD: f64 = 0.5;
    /// How far a finger moves before it's no longer a tap or a hold (points).
    pub const SLOP: f32 = 8.0;

    /// A finger landing on the pill of `tab` at `now`, the strip scrolled to `from`.
    pub fn new(tab: &str, now: f64, from: f32) -> TabTouch {
        TabTouch {
            tab: tab.to_owned(),
            at: now,
            from,
            gesture: TabGesture::Pending,
            last: 0.0,
            moved_at: now,
            velocity: 0.0,
            prev: 0.0,
            prev_at: now,
        }
    }

    /// The finger moved `(dx, dy)` from where it landed, at `now`: what the touch is from here.
    pub fn moved(&mut self, dx: f32, dy: f32, now: f64) -> TabGesture {
        // As Rune's touch pan tracks a finger, from frame to frame, and only a move sideways
        // counts: Rune repeats the last place as the finger lifts.
        if dx != self.last {
            if now > self.moved_at {
                (self.prev, self.prev_at) = (self.last, self.moved_at);
            }
            let dt = (now - self.prev_at) as f32;
            if dt > 0.0 {
                self.velocity = (dx - self.prev) / dt;
            }
            (self.last, self.moved_at) = (dx, now);
        }
        if self.gesture == TabGesture::Pending && dx.hypot(dy) > Self::SLOP {
            self.gesture = if now - self.at >= Self::HOLD {
                TabGesture::Drag
            } else {
                TabGesture::Scroll
            };
        }
        self.gesture
    }

    /// Whether a finger let go at `now` without moving held long enough for the menu.
    pub fn held(&self, now: f64) -> bool {
        now - self.at >= Self::HOLD
    }

    /// The coast a swipe let go at `now` flings the strip on with, if it was still moving: the
    /// finger's last speed, as Rune's touch pan throws one that starts between the pills.
    pub fn fling(&self, now: f64) -> Option<StripCoast> {
        let moving = self.gesture == TabGesture::Scroll && now - self.moved_at < StripCoast::HOLD;
        // The finger moving left moves the strip's offset right.
        let velocity = (-self.velocity).clamp(-StripCoast::MAX_SPEED, StripCoast::MAX_SPEED);
        (moving && velocity.abs() > StripCoast::STOP).then_some(StripCoast { velocity, at: now })
    }
}

/// A swipe on a tab pill coasting on after the finger let go, with the momentum of Rune's own
/// touch pan, which a swipe between the pills gets (`runtime/scroll/touch.rs`): its speed decays
/// as e^(−2.002 t) until it is under a point a second, or the strip reaches an end.
#[derive(Clone, Debug, PartialEq)]
pub struct StripCoast {
    /// Points a second added to the strip's offset (positive towards its end).
    pub velocity: f32,
    /// When it last moved.
    pub at: f64,
}

impl StripCoast {
    /// Rune's `SCROLL_DECAY`, a second.
    pub const DECAY: f32 = 2.002;
    /// Rune's fastest fling, and the speed under which a coast stops.
    pub const MAX_SPEED: f32 = 8000.0;
    pub const STOP: f32 = 1.0;
    /// A finger held this long after its last move before it lifts throws nothing (Rune's
    /// `FLING_HOLD`).
    pub const HOLD: f64 = 0.1;

    /// How far the offset moves from the last step to `now`: `None` once it has stopped.
    pub fn step(&mut self, now: f64) -> Option<f32> {
        let dt = ((now - self.at) as f32).clamp(0.0, 0.1);
        self.at = now;
        let decay = (-Self::DECAY * dt).exp();
        let d = self.velocity * (1.0 - decay) / Self::DECAY;
        self.velocity *= decay;
        (self.velocity.abs() > Self::STOP).then_some(d)
    }
}

/// What a finger on a tab pill turned out to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabGesture {
    /// Still where it landed: a tap, or a hold.
    Pending,
    /// It moved off before the hold: it scrolls the strip.
    Scroll,
    /// It moved off after the hold: it drags the tab.
    Drag,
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
            hardware_keyboard: false,
            dismissed: None,
            finger: true,
            dragged: 0.0,
            moved: false,
            velocity: 0.0,
            moved_at: 0.0,
            caught: None,
            coast: None,
            tapped_link: None,
            selection: None,
            handle: None,
            tab_touch: None,
            strip_coast: None,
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

    /// The finger moved `dy` points at `now`: its speed, smoothed over the last moves.
    pub fn track(&mut self, dy: f32, now: f64) {
        let dt = (now - self.moved_at) as f32;
        if dt > 0.0 {
            let speed = dy / dt;
            self.velocity = if dt > 0.1 {
                speed
            } else {
                0.6 * speed + 0.4 * self.velocity
            };
        }
        self.moved_at = now;
    }

    /// The finger let go of `pane` at `now`: the coast its speed starts, if it was a flick (it
    /// was still moving), at the speed of a flick it caught too when that went the same way.
    pub fn flick(&mut self, pane: &str, now: f64) -> Option<Coast> {
        let caught = self.caught.take();
        if now - self.moved_at > 0.05 || self.velocity.abs() < Coast::MIN_FLICK {
            return None;
        }
        let mut velocity = self.velocity;
        if let Some(c) = caught.filter(|c| c.signum() == velocity.signum()) {
            velocity += c;
        }
        Some(Coast {
            pane: pane.to_owned(),
            velocity: velocity.clamp(-Coast::MAX_SPEED, Coast::MAX_SPEED),
            at: now,
        })
    }

    /// What typing `event` on the on-screen keyboard sends, with the key bar's modifiers.
    pub fn typed(&mut self, event: KeyEvent) -> Vec<Press> {
        self.keybar.apply(event)
    }

    /// The key bar's Escape, Tab, End or an arrow: sends it with the bar's modifiers.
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

    /// A finger on a pill that moves off within the hold scrolls; one that moves after it drags;
    /// a jitter within the slop is neither; and what it became, it stays.
    #[test]
    fn a_finger_on_a_tab_scrolls_before_the_hold_and_drags_after_it() {
        let touch = |at| TabTouch::new("tb-1", at, 0.0);
        let mut quick = touch(1.0);
        assert_eq!(
            quick.moved(3.0, 4.0, 1.1),
            TabGesture::Pending,
            "within the slop"
        );
        assert_eq!(quick.moved(-20.0, 0.0, 1.2), TabGesture::Scroll);
        assert_eq!(quick.moved(-20.0, 0.0, 2.0), TabGesture::Scroll, "it stays");
        let mut held = touch(1.0);
        assert_eq!(held.moved(2.0, 0.0, 1.4), TabGesture::Pending);
        assert!(!held.held(1.4));
        assert!(held.held(1.5));
        assert_eq!(held.moved(0.0, 30.0, 1.6), TabGesture::Drag);
        assert_eq!(held.moved(0.0, 0.0, 1.7), TabGesture::Drag, "it stays");
    }

    /// A swipe let go while moving flings the strip on at the finger's last speed, the other
    /// way round in offset; one held still first, or the last place repeated as it lifts, keeps
    /// its speed or throws nothing as Rune's pan does; the coast decays as Rune's does and stops.
    #[test]
    fn a_swipe_on_a_tab_flings_the_strip_with_runes_momentum() {
        let mut touch = TabTouch::new("tb-1", 0.0, 0.0);
        touch.moved(-10.0, 0.0, 0.1);
        touch.moved(-30.0, 0.0, 0.11);
        touch.moved(-30.0, 0.0, 0.12);
        assert_eq!(
            touch.velocity, -2000.0,
            "the repeat at the lift isn't a stop"
        );
        // Two moves handled in one frame count as one, from the frame before.
        let mut batched = TabTouch::new("tb-1", 0.0, 0.0);
        batched.moved(-10.0, 0.0, 0.1);
        batched.moved(-20.0, 0.0, 0.11);
        batched.moved(-30.0, 0.0, 0.11);
        assert_eq!(
            batched.velocity, -2000.0,
            "20 points over the 10 ms since the frame before"
        );
        let mut coast = touch.fling(0.13).expect("a fling");
        assert_eq!(coast.velocity, 2000.0, "towards the strip's end");
        assert!(
            touch.fling(0.25).is_none(),
            "held still past Rune's FLING_HOLD"
        );
        let mut held = TabTouch::new("tb-1", 0.0, 0.0);
        held.moved(0.0, 20.0, 0.6);
        assert!(held.fling(0.61).is_none(), "a drag throws nothing");
        // Rune's: e^(-2.002 t) of the speed, the distance its integral.
        let d = coast.step(0.13 + 0.1).unwrap();
        let decay = (-StripCoast::DECAY * 0.1).exp();
        assert!((coast.velocity - 2000.0 * decay).abs() < 0.01);
        assert!((d - 2000.0 * (1.0 - decay) / StripCoast::DECAY).abs() < 0.01);
        let mut t = 0.23;
        while coast.step(t).is_some() {
            t += 0.1;
            assert!(t < 10.0, "it stops");
        }
    }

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
    fn a_flick_coasts_and_slows_and_a_second_flick_goes_faster() {
        let mut ios = ios();
        ios.moved_at = 0.0;
        ios.track(20.0, 0.01);
        ios.track(20.0, 0.02);
        let mut coast = ios.flick("p", 0.03).expect("a flick");
        assert!(coast.velocity > 1500.0, "{}", coast.velocity);
        let first = coast.step(0.03 + 1.0 / 60.0).unwrap().1;
        assert!(first > 0.0);
        let mut total = first;
        let mut t = 0.03 + 1.0 / 60.0;
        while let Some((_, dy)) = coast.step(t + 1.0 / 60.0) {
            t += 1.0 / 60.0;
            assert!(dy <= first + 0.01, "it only slows");
            total += dy;
        }
        // About v / (1000 ln(1/0.998)): the content travels half a second's speed and more.
        assert!(total > coast_distance(2000.0) * 0.5, "{total}");

        // Caught while coasting and flicked the same way: faster.
        ios.caught = Some(2000.0);
        ios.moved_at = 1.0;
        ios.track(20.0, 1.01);
        ios.track(20.0, 1.02);
        assert!(ios.flick("p", 1.03).unwrap().velocity > 3500.0);
        // A let-go after the finger stopped is no flick.
        ios.track(20.0, 2.0);
        assert_eq!(ios.flick("p", 2.5), None);
    }

    fn coast_distance(v: f32) -> f32 {
        v / (1000.0 * (1.0 / Coast::DECELERATION).ln())
    }

    #[test]
    fn the_linux_default_keys_become_the_macs_and_edited_keys_stay() {
        let dir = std::env::temp_dir().join(format!("hf-ios-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(model::KEY_FILE);
        std::fs::write(&file, model::keys::ELI_LINUX_KEYS).unwrap();
        fix_default_keys(&dir);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), model::ELI_KEYS);
        std::fs::write(&file, "{\"mine\": true}").unwrap();
        fix_default_keys(&dir);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"mine\": true}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_sidebar_is_a_drawer_on_iphone_and_in_ipad_portrait() {
        assert!(drawer(Device::Phone, (402.0, 874.0)));
        assert!(drawer(Device::Phone, (874.0, 402.0)));
        assert!(drawer(Device::Pad, (744.0, 1133.0)));
        assert!(!drawer(Device::Pad, (1133.0, 744.0)));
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
