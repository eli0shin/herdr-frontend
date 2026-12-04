use ghostty_vt_sys::*;

pub type Key = GhosttyKey;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods(pub GhosttyMods);

impl Mods {
    pub const NONE: Mods = Mods(0);
    pub const SHIFT: Mods = Mods(GHOSTTY_MODS_SHIFT as GhosttyMods);
    pub const CTRL: Mods = Mods(GHOSTTY_MODS_CTRL as GhosttyMods);
    pub const ALT: Mods = Mods(GHOSTTY_MODS_ALT as GhosttyMods);
    pub const SUPER: Mods = Mods(GHOSTTY_MODS_SUPER as GhosttyMods);
    pub const CAPS_LOCK: Mods = Mods(GHOSTTY_MODS_CAPS_LOCK as GhosttyMods);
    pub const NUM_LOCK: Mods = Mods(GHOSTTY_MODS_NUM_LOCK as GhosttyMods);

    pub const fn contains(self, other: Mods) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Mods {
    type Output = Mods;

    fn bitor(self, rhs: Mods) -> Mods {
        Mods(self.0 | rhs.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyAction {
    #[default]
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyEvent {
    pub action: KeyAction,
    pub key: Key,
    pub mods: Mods,
    pub consumed_mods: Mods,
    pub text: Option<String>,
    pub unshifted: Option<char>,
    pub composing: bool,
}

impl KeyEvent {
    pub fn text(key: Key, text: &str) -> KeyEvent {
        KeyEvent {
            key,
            text: Some(text.to_owned()),
            unshifted: text.chars().next(),
            ..KeyEvent::default()
        }
    }

    pub fn press(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent {
            key,
            mods,
            ..KeyEvent::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OptionAsAlt {
    No,
    #[default]
    Both,
    Left,
    Right,
}

impl OptionAsAlt {
    pub(crate) fn raw(self) -> GhosttyOptionAsAlt {
        match self {
            OptionAsAlt::No => GHOSTTY_OPTION_AS_ALT_FALSE,
            OptionAsAlt::Both => GHOSTTY_OPTION_AS_ALT_TRUE,
            OptionAsAlt::Left => GHOSTTY_OPTION_AS_ALT_LEFT,
            OptionAsAlt::Right => GHOSTTY_OPTION_AS_ALT_RIGHT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
    Back,
    Forward,
}

impl MouseButton {
    pub(crate) fn raw(self) -> GhosttyMouseButton {
        match self {
            MouseButton::Left => GHOSTTY_MOUSE_BUTTON_LEFT,
            MouseButton::Middle => GHOSTTY_MOUSE_BUTTON_MIDDLE,
            MouseButton::Right => GHOSTTY_MOUSE_BUTTON_RIGHT,
            MouseButton::WheelUp => GHOSTTY_MOUSE_BUTTON_FOUR,
            MouseButton::WheelDown => GHOSTTY_MOUSE_BUTTON_FIVE,
            MouseButton::WheelLeft => GHOSTTY_MOUSE_BUTTON_SIX,
            MouseButton::WheelRight => GHOSTTY_MOUSE_BUTTON_SEVEN,
            MouseButton::Back => GHOSTTY_MOUSE_BUTTON_EIGHT,
            MouseButton::Forward => GHOSTTY_MOUSE_BUTTON_NINE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseEvent {
    pub action: MouseAction,
    pub button: Option<MouseButton>,
    pub mods: Mods,
    pub x: f32,
    pub y: f32,
    pub any_button_pressed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectAction {
    Press,
    Drag,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectEvent {
    pub action: SelectAction,
    pub x: f32,
    pub y: f32,
    pub clicks: u32,
    pub extend: bool,
    pub rectangle: bool,
}

impl SelectEvent {
    pub fn new(action: SelectAction, x: f32, y: f32) -> SelectEvent {
        SelectEvent {
            action,
            x,
            y,
            clicks: 1,
            extend: false,
            rectangle: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasteRejected {
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Gained,
    Lost,
}

pub fn encode_focus(focus: Focus) -> Vec<u8> {
    let event = match focus {
        Focus::Gained => GHOSTTY_FOCUS_GAINED,
        Focus::Lost => GHOSTTY_FOCUS_LOST,
    };
    let mut buf = [0u8; 8];
    let mut written = 0usize;
    let result = unsafe { ghostty_focus_encode(event, buf.as_mut_ptr(), buf.len(), &mut written) };
    assert_eq!(result, GHOSTTY_SUCCESS, "ghostty_focus_encode");
    buf[..written].to_vec()
}
