//! Keys as UIKit reports them, as the Rune key events the desktop app gets on macOS, so the
//! keymap and the terminal's encoder read them the same way (`docs/ios.md` "Keys").
//!
//! A hardware key arrives as a `UIKey`: its HID usage, the characters it typed, the characters
//! it types with no modifiers, and the modifier flags. On macOS Rune reports ⌘ as `cmd` (and
//! `logo`) and Control as `ctrl`; this does the same, so `ctrl-b`, `ctrl-;` and the `ctrl-g`
//! prefix are the desktop's chords. A character typed with ⌘ is `Key::Command`, as winit makes
//! it on macOS; with Control alone it's the key's own character (`a` for Ctrl+A, not `\x01`).
//!
//! Plain on purpose: no UIKit here, so it's tested on every platform.

use rune::{Key, KeyEvent, Mods, PhysicalKeyCode};

/// `UIKeyModifierFlags`.
pub mod flags {
    pub const SHIFT: u32 = 1 << 17;
    pub const CONTROL: u32 = 1 << 18;
    pub const ALTERNATE: u32 = 1 << 19;
    pub const COMMAND: u32 = 1 << 20;
}

/// A `UIKey`, read out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    /// `keyCode`: the key's HID usage (keyboard page).
    pub usage: u32,
    /// `characters`: what the key typed with the modifiers held.
    pub characters: String,
    /// `charactersIgnoringModifiers`: what it types with none.
    pub unmodified: String,
    /// `modifierFlags`.
    pub flags: u32,
}

/// What a hardware press is for the runtime.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// A key: the event, where the key sits, and what it types unmodified (`Tx::key_base`).
    Key {
        event: KeyEvent,
        physical: PhysicalKeyCode,
        base: Option<char>,
    },
    /// A modifier went down or up on its own: the modifiers held now.
    Modifiers(Mods),
}

/// The modifiers `flags` holds, as Rune reports them on macOS.
pub fn mods(flags: u32) -> Mods {
    let command = flags & flags::COMMAND != 0;
    Mods {
        shift: flags & flags::SHIFT != 0,
        cmd: command,
        alt: flags & flags::ALTERNATE != 0,
        ctrl: flags & flags::CONTROL != 0,
        logo: command,
    }
}

/// The press `raw` is, or `None` for a key the app has no use for (Caps Lock, an unknown key).
pub fn press(raw: &Raw) -> Option<Press> {
    let mods = mods(raw.flags);
    if is_modifier(raw.usage) {
        return Some(Press::Modifiers(mods));
    }
    let physical = physical(raw.usage)?;
    let base = single(&raw.unmodified);
    let key = match named(raw.usage) {
        Some(key) => key,
        None => {
            let typed = Some(raw.characters.as_str())
                .filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                .unwrap_or(&raw.unmodified);
            if typed.is_empty() {
                return None;
            }
            match single(typed) {
                Some(c) if mods.cmd && c != ' ' => Key::Command(c.to_ascii_lowercase()),
                _ => Key::Text(typed.to_owned()),
            }
        }
    };
    Some(Press::Key {
        event: KeyEvent { key, mods },
        physical,
        base,
    })
}

/// What text from the on-screen keyboard (or dictation, or a paste through it) types: Return,
/// Backspace and Tab as their keys, the rest as text, in order.
pub fn typed(text: &str) -> Vec<KeyEvent> {
    let mut events = Vec::new();
    let mut run = String::new();
    let flush = |run: &mut String, events: &mut Vec<KeyEvent>| {
        if !run.is_empty() {
            events.push(KeyEvent {
                key: Key::Text(std::mem::take(run)),
                mods: Mods::default(),
            });
        }
    };
    for c in text.chars() {
        let key = match c {
            '\n' | '\r' => Key::Enter,
            '\u{8}' | '\u{7f}' => Key::Backspace,
            '\t' => Key::Tab,
            '\u{1b}' => Key::Escape,
            c => {
                run.push(c);
                continue;
            }
        };
        flush(&mut run, &mut events);
        events.push(KeyEvent {
            key,
            mods: Mods::default(),
        });
    }
    flush(&mut run, &mut events);
    events
}

fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

/// Shift, Control, Option and ⌘, left and right, and Caps Lock.
fn is_modifier(usage: u32) -> bool {
    (0xE0..=0xE7).contains(&usage) || usage == 0x39
}

/// The keys Rune names (`UIKeyboardHIDUsage`).
fn named(usage: u32) -> Option<Key> {
    Some(match usage {
        0x28 | 0x58 => Key::Enter,
        0x29 => Key::Escape,
        0x2A => Key::Backspace,
        0x2B => Key::Tab,
        0x49 => Key::Insert,
        0x4A => Key::Home,
        0x4B => Key::PageUp,
        0x4C => Key::Delete,
        0x4D => Key::End,
        0x4E => Key::PageDown,
        0x4F => Key::Right,
        0x50 => Key::Left,
        0x51 => Key::Down,
        0x52 => Key::Up,
        0x3A..=0x45 => Key::Function((usage - 0x3A + 1) as u8),
        0x68..=0x73 => Key::Function((usage - 0x68 + 13) as u8),
        _ => return None,
    })
}

/// Where the key sits, as winit names it (`rune::PhysicalKeyCode`), from its HID usage.
fn physical(usage: u32) -> Option<PhysicalKeyCode> {
    use PhysicalKeyCode as K;
    const LETTERS: [K; 26] = [
        K::KeyA,
        K::KeyB,
        K::KeyC,
        K::KeyD,
        K::KeyE,
        K::KeyF,
        K::KeyG,
        K::KeyH,
        K::KeyI,
        K::KeyJ,
        K::KeyK,
        K::KeyL,
        K::KeyM,
        K::KeyN,
        K::KeyO,
        K::KeyP,
        K::KeyQ,
        K::KeyR,
        K::KeyS,
        K::KeyT,
        K::KeyU,
        K::KeyV,
        K::KeyW,
        K::KeyX,
        K::KeyY,
        K::KeyZ,
    ];
    const DIGITS: [K; 10] = [
        K::Digit1,
        K::Digit2,
        K::Digit3,
        K::Digit4,
        K::Digit5,
        K::Digit6,
        K::Digit7,
        K::Digit8,
        K::Digit9,
        K::Digit0,
    ];
    const FUNCTIONS: [K; 12] = [
        K::F1,
        K::F2,
        K::F3,
        K::F4,
        K::F5,
        K::F6,
        K::F7,
        K::F8,
        K::F9,
        K::F10,
        K::F11,
        K::F12,
    ];
    Some(match usage {
        0x04..=0x1D => LETTERS[(usage - 0x04) as usize],
        0x1E..=0x27 => DIGITS[(usage - 0x1E) as usize],
        0x28 => K::Enter,
        0x29 => K::Escape,
        0x2A => K::Backspace,
        0x2B => K::Tab,
        0x2C => K::Space,
        0x2D => K::Minus,
        0x2E => K::Equal,
        0x2F => K::BracketLeft,
        0x30 => K::BracketRight,
        0x31 => K::Backslash,
        0x33 => K::Semicolon,
        0x34 => K::Quote,
        0x35 => K::Backquote,
        0x36 => K::Comma,
        0x37 => K::Period,
        0x38 => K::Slash,
        0x3A..=0x45 => FUNCTIONS[(usage - 0x3A) as usize],
        0x49 => K::Insert,
        0x4A => K::Home,
        0x4B => K::PageUp,
        0x4C => K::Delete,
        0x4D => K::End,
        0x4E => K::PageDown,
        0x4F => K::ArrowRight,
        0x50 => K::ArrowLeft,
        0x51 => K::ArrowDown,
        0x52 => K::ArrowUp,
        0x58 => K::NumpadEnter,
        0x64 => K::IntlBackslash,
        _ => return None,
    })
}

/// Where the key that types `c` unmodified sits on a US keyboard: for the keys the on-screen
/// keyboard and the key bar type, which have no physical key of their own.
pub fn physical_of(c: char) -> Option<PhysicalKeyCode> {
    let usage = match c.to_ascii_lowercase() {
        c @ 'a'..='z' => 0x04 + (c as u32 - 'a' as u32),
        '0' => 0x27,
        c @ '1'..='9' => 0x1E + (c as u32 - '1' as u32),
        ' ' => 0x2C,
        '-' => 0x2D,
        '=' => 0x2E,
        '[' => 0x2F,
        ']' => 0x30,
        '\\' => 0x31,
        ';' => 0x33,
        '\'' => 0x34,
        '`' => 0x35,
        ',' => 0x36,
        '.' => 0x37,
        '/' => 0x38,
        _ => return None,
    };
    physical(usage)
}

/// Where a named key sits (Escape, Tab, End, the arrows), for the key bar's keys.
pub fn physical_of_key(key: &Key) -> Option<PhysicalKeyCode> {
    let usage = match key {
        Key::Enter => 0x28,
        Key::Escape => 0x29,
        Key::Backspace => 0x2A,
        Key::Tab => 0x2B,
        Key::End => 0x4D,
        Key::Right => 0x4F,
        Key::Left => 0x50,
        Key::Down => 0x51,
        Key::Up => 0x52,
        _ => return None,
    };
    physical(usage)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(usage: u32, characters: &str, unmodified: &str, flags: u32) -> Raw {
        Raw {
            usage,
            characters: characters.into(),
            unmodified: unmodified.into(),
            flags,
        }
    }

    fn event(raw: &Raw) -> (KeyEvent, Option<char>) {
        match press(raw) {
            Some(Press::Key { event, base, .. }) => (event, base),
            other => panic!("not a key: {other:?}"),
        }
    }

    #[test]
    fn control_chords_are_the_keys_own_character_with_ctrl() {
        // Ctrl+B types U+0002; the keymap reads `ctrl-b`, as on the Mac.
        let (ev, base) = event(&raw(0x05, "\u{2}", "b", flags::CONTROL));
        assert_eq!(ev.key, Key::Text("b".into()));
        assert!(ev.mods.ctrl && !ev.mods.cmd && !ev.mods.logo);
        assert_eq!(base, Some('b'));
        // Ctrl+; and the prefix, Ctrl+G.
        let (ev, base) = event(&raw(0x33, ";", ";", flags::CONTROL));
        assert_eq!((ev.key.clone(), base), (Key::Text(";".into()), Some(';')));
        let (ev, _) = event(&raw(0x0A, "\u{7}", "g", flags::CONTROL));
        assert_eq!(ev.key, Key::Text("g".into()));
    }

    #[test]
    fn command_is_cmd_and_logo_and_types_a_command_key() {
        let (ev, base) = event(&raw(0x17, "t", "t", flags::COMMAND));
        assert_eq!(ev.key, Key::Command('t'));
        assert!(ev.mods.cmd && ev.mods.logo && !ev.mods.ctrl);
        assert_eq!(base, Some('t'));
        // ⇧⌘] arrives as `}` with its key's base `]`, so `cmd-shift-]` matches.
        let (ev, base) = event(&raw(0x30, "}", "]", flags::COMMAND | flags::SHIFT));
        assert_eq!(ev.key, Key::Command('}'));
        assert_eq!(base, Some(']'));
    }

    #[test]
    fn option_keeps_what_it_typed_and_its_base() {
        let (ev, base) = event(&raw(0x0B, "˙", "h", flags::ALTERNATE));
        assert_eq!(ev.key, Key::Text("˙".into()));
        assert!(ev.mods.alt);
        assert_eq!(base, Some('h'));
    }

    #[test]
    fn named_keys_are_named() {
        assert_eq!(event(&raw(0x29, "\u{1b}", "\u{1b}", 0)).0.key, Key::Escape);
        assert_eq!(event(&raw(0x28, "\r", "\r", 0)).0.key, Key::Enter);
        assert_eq!(event(&raw(0x2A, "\u{8}", "\u{8}", 0)).0.key, Key::Backspace);
        assert_eq!(event(&raw(0x50, "", "", 0)).0.key, Key::Left);
        assert_eq!(event(&raw(0x3A, "", "", 0)).0.key, Key::Function(1));
        assert_eq!(event(&raw(0x45, "", "", 0)).0.key, Key::Function(12));
        let (ev, _) = event(&raw(0x2B, "\t", "\t", flags::SHIFT));
        assert_eq!(ev.key, Key::Tab);
        assert!(ev.mods.shift);
    }

    #[test]
    fn shifted_letters_type_capitals() {
        let (ev, base) = event(&raw(0x04, "A", "a", flags::SHIFT));
        assert_eq!(ev.key, Key::Text("A".into()));
        assert_eq!(base, Some('a'));
    }

    #[test]
    fn modifiers_alone_report_the_modifiers_held() {
        assert_eq!(
            press(&raw(0xE0, "", "", flags::CONTROL)),
            Some(Press::Modifiers(Mods {
                ctrl: true,
                ..Mods::default()
            }))
        );
        assert_eq!(
            press(&raw(0xE3, "", "", 0)),
            Some(Press::Modifiers(Mods::default()))
        );
    }

    #[test]
    fn physical_keys_follow_the_hid_usage() {
        let Some(Press::Key { physical, .. }) = press(&raw(0x04, "a", "a", 0)) else {
            panic!()
        };
        assert_eq!(physical, PhysicalKeyCode::KeyA);
        let Some(Press::Key { physical, .. }) = press(&raw(0x27, "0", "0", 0)) else {
            panic!()
        };
        assert_eq!(physical, PhysicalKeyCode::Digit0);
        assert_eq!(press(&raw(0xFFFF, "x", "x", 0)), None);
    }

    #[test]
    fn typed_characters_and_named_keys_find_their_us_keys() {
        assert_eq!(physical_of('a'), Some(PhysicalKeyCode::KeyA));
        assert_eq!(physical_of('G'), Some(PhysicalKeyCode::KeyG));
        assert_eq!(physical_of('0'), Some(PhysicalKeyCode::Digit0));
        assert_eq!(physical_of('9'), Some(PhysicalKeyCode::Digit9));
        assert_eq!(physical_of(';'), Some(PhysicalKeyCode::Semicolon));
        assert_eq!(physical_of('é'), None);
        assert_eq!(physical_of_key(&Key::Escape), Some(PhysicalKeyCode::Escape));
        assert_eq!(physical_of_key(&Key::Up), Some(PhysicalKeyCode::ArrowUp));
        assert_eq!(physical_of_key(&Key::End), Some(PhysicalKeyCode::End));
        assert_eq!(physical_of_key(&Key::Home), None);
    }

    #[test]
    fn on_screen_typing_splits_out_return_backspace_and_tab() {
        let text = |s: &str| KeyEvent {
            key: Key::Text(s.into()),
            mods: Mods::default(),
        };
        let key = |key| KeyEvent {
            key,
            mods: Mods::default(),
        };
        assert_eq!(typed("ls -la"), [text("ls -la")]);
        assert_eq!(typed("\n"), [key(Key::Enter)]);
        assert_eq!(
            typed("ab\u{8}c\n"),
            [text("ab"), key(Key::Backspace), text("c"), key(Key::Enter)]
        );
        assert_eq!(typed(""), []);
    }
}
