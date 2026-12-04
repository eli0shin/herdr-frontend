pub mod keybar;
pub mod machines;
pub mod view;

use rune::{Key, KeyEvent, Mods};

pub use keybar::{Hold, KeyBar, Modifier, Press};
pub use machines::{Machine, Machines};

pub fn fix_default_keys(config: &std::path::Path) {
    let path = config.join(model::KEY_FILE);
    if std::fs::read_to_string(&path).is_ok_and(|text| text == model::keys::ELI_LINUX_KEYS) {
        let _ = std::fs::write(&path, model::ELI_KEYS);
    }
}

pub fn drawer(device: Device, (w, h): (f32, f32)) -> bool {
    device == Device::Phone || h > w
}

pub const FONT_MIN: f32 = 8.0;
pub const FONT_MAX: f32 = 32.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Pad,
    Phone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Start,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Paste,
    SelectAll,
    More,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ends {
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Coast {
    pub pane: String,
    pub velocity: f32,
    pub at: f64,
}

impl Coast {
    pub const DECELERATION: f32 = 0.998;
    pub const MIN_FLICK: f32 = 60.0;
    pub const STOP: f32 = 15.0;
    pub const MAX_SPEED: f32 = 30_000.0;

    pub fn step(&mut self, now: f64) -> Option<(String, f32)> {
        let dt = ((now - self.at) as f32).clamp(0.0, 0.1);
        self.at = now;
        let decay = Self::DECELERATION.powf(dt * 1000.0);
        let ln = Self::DECELERATION.ln() * 1000.0;
        let dy = self.velocity * (decay - 1.0) / ln;
        self.velocity *= decay;
        (self.velocity.abs() >= Self::STOP).then(|| (self.pane.clone(), dy))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub font: String,
    pub size: f32,
    pub fonts: Vec<String>,
    pub machines: Vec<MachineRow>,
    pub connected: Option<String>,
    pub relayed: Vec<(String, bool)>,
    pub key: AppKey,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MachineRow {
    pub name: String,
    pub destination: String,
    pub connected: bool,
    pub status: String,
    pub line: Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Line {
    Up,
    Connecting,
    #[default]
    Down,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Connect(Machine),
    Copy(String),
    Paste(String),
    PasteImage(String),
    Share(String),
    ImportFont,
    Keys(Vec<Press>),
    OpenSettings,
    OpenMachines,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppKey {
    pub public: String,
    pub authorize: String,
}

#[derive(Clone, Debug)]
pub struct Ios {
    pub device: Device,
    pub machines: Machines,
    pub key: AppKey,
    pub connected: Option<String>,
    pub keybar: KeyBar,
    pub keyboard: bool,
    pub hardware_keyboard: bool,
    pub dismissed: Option<String>,
    pub finger: bool,
    pub dragged: f32,
    pub moved: bool,
    pub velocity: f32,
    pub moved_at: f64,
    pub caught: Option<f32>,
    pub coast: Option<Coast>,
    pub tapped_link: Option<String>,
    pub selection: Option<String>,
    pub handle: Option<(Handle, (f32, f32))>,
    pub tab_touch: Option<TabTouch>,
    pub strip_coast: Option<StripCoast>,
    pub requests: Vec<Request>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TabTouch {
    pub tab: String,
    pub at: f64,
    pub from: f32,
    pub gesture: TabGesture,
    pub last: f32,
    pub moved_at: f64,
    pub velocity: f32,
    pub prev: f32,
    pub prev_at: f64,
}

impl TabTouch {
    pub const HOLD: f64 = 0.5;
    pub const SLOP: f32 = 8.0;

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

    pub fn moved(&mut self, dx: f32, dy: f32, now: f64) -> TabGesture {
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

    pub fn held(&self, now: f64) -> bool {
        now - self.at >= Self::HOLD
    }

    pub fn fling(&self, now: f64) -> Option<StripCoast> {
        let moving = self.gesture == TabGesture::Scroll && now - self.moved_at < StripCoast::HOLD;
        let velocity = (-self.velocity).clamp(-StripCoast::MAX_SPEED, StripCoast::MAX_SPEED);
        (moving && velocity.abs() > StripCoast::STOP).then_some(StripCoast { velocity, at: now })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StripCoast {
    pub velocity: f32,
    pub at: f64,
}

impl StripCoast {
    pub const DECAY: f32 = 2.002;
    pub const MAX_SPEED: f32 = 8000.0;
    pub const STOP: f32 = 1.0;
    pub const HOLD: f64 = 0.1;

    pub fn step(&mut self, now: f64) -> Option<f32> {
        let dt = ((now - self.at) as f32).clamp(0.0, 0.1);
        self.at = now;
        let decay = (-Self::DECAY * dt).exp();
        let d = self.velocity * (1.0 - decay) / Self::DECAY;
        self.velocity *= decay;
        (self.velocity.abs() > Self::STOP).then_some(d)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabGesture {
    Pending,
    Scroll,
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

    pub fn local_name(&self) -> Option<&str> {
        self.connected.as_deref()
    }

    pub fn connect(&mut self, name: &str) {
        let Some(machine) = self.machines.get(name).cloned() else {
            return;
        };
        self.machines.last = Some(machine.name.clone());
        self.connected = Some(machine.name.clone());
        self.requests.push(Request::Connect(machine));
    }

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

    pub fn typed(&mut self, event: KeyEvent) -> Vec<Press> {
        self.keybar.apply(event)
    }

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
        assert!(total > coast_distance(2000.0) * 0.5, "{total}");

        ios.caught = Some(2000.0);
        ios.moved_at = 1.0;
        ios.track(20.0, 1.01);
        ios.track(20.0, 1.02);
        assert!(ios.flick("p", 1.03).unwrap().velocity > 3500.0);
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
