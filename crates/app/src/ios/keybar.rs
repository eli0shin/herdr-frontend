//! The software key bar above the on-screen keyboard (`docs/ios.md` "Key bar"): Escape, and the
//! modifiers ctrl, option and cmd, the prefix (ctrl-g) and shift.
//!
//! A single tap on a modifier applies it to the next key only. A double tap latches it: every
//! key typed after carries it until it's tapped again (double-tap ctrl, then type `a s t` to send
//! ctrl-a ctrl-s ctrl-t). The prefix sends ctrl-g before the key it applies to. Shift types what
//! the key types with Shift on a US layout (`A` for `a`, `!` for `1`), as the desktop does.
//!
//! The on-screen keyboard's own Shift is a case key: UIKit hands over the capital it typed and no
//! modifier flags (`UIKeyInput` has none), and its Return and Backspace never say it was down. So
//! a capital or a shifted symbol it typed carries Shift here, as a hardware keyboard reports it,
//! and the bar's shift is the one that reaches Return, Tab, the arrows and End.

use rune::{Key, KeyEvent, Mods};

/// A second tap this soon after the first latches the modifier (seconds).
pub const DOUBLE_TAP: f64 = 0.4;

/// The key bar's modifiers, in the order the bar shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Modifier {
    Ctrl,
    Option,
    Cmd,
    /// The prefix, ctrl-g: sent before the key.
    Prefix,
    Shift,
}

impl Modifier {
    pub const ALL: [Modifier; 5] = [
        Modifier::Ctrl,
        Modifier::Option,
        Modifier::Cmd,
        Modifier::Prefix,
        Modifier::Shift,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Option => "opt",
            Modifier::Cmd => "cmd",
            Modifier::Prefix => "⌃G",
            Modifier::Shift => "shift",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Modifier::Ctrl => "keybar-ctrl",
            Modifier::Option => "keybar-opt",
            Modifier::Cmd => "keybar-cmd",
            Modifier::Prefix => "keybar-prefix",
            Modifier::Shift => "keybar-shift",
        }
    }
}

/// One modifier's state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hold {
    #[default]
    Off,
    /// For the next key, tapped at this time.
    Once(f64),
    /// For every key until tapped again.
    Latched,
}

/// The bar's modifiers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyBar {
    holds: [Hold; 5],
}

impl KeyBar {
    pub fn hold(&self, m: Modifier) -> Hold {
        self.holds[m as usize]
    }

    /// `m` was tapped at `now`: off to once, once to latched (if soon enough, else off), latched
    /// to off.
    pub fn tap(&mut self, m: Modifier, now: f64) {
        let hold = &mut self.holds[m as usize];
        *hold = match *hold {
            Hold::Off => Hold::Once(now),
            Hold::Once(at) if now - at <= DOUBLE_TAP => Hold::Latched,
            Hold::Once(_) | Hold::Latched => Hold::Off,
        };
    }

    /// Whether any modifier applies to the next key.
    pub fn active(&self) -> bool {
        self.holds.iter().any(|h| *h != Hold::Off)
    }

    /// The modifiers that apply to the next key, in the keymap's terms, and whether the prefix
    /// does: what the which-key popup lists at once (`model::Model::which_key_armed`).
    pub fn armed(&self) -> (model::Mods, bool) {
        let on = |m: Modifier| self.hold(m) != Hold::Off;
        let mods = model::Mods {
            cmd: on(Modifier::Cmd),
            ctrl: on(Modifier::Ctrl),
            alt: on(Modifier::Option),
            shift: on(Modifier::Shift),
        };
        (mods, on(Modifier::Prefix))
    }

    /// The presses typing `event` sends with the bar's modifiers on it, in order: ctrl-g first
    /// for the prefix. Modifiers held once are spent; latched ones stay.
    pub fn apply(&mut self, event: KeyEvent) -> Vec<Press> {
        let on = |m: Modifier| self.hold(m) != Hold::Off;
        let (ctrl, alt, cmd, prefix, shift) = (
            on(Modifier::Ctrl),
            on(Modifier::Option),
            on(Modifier::Cmd),
            on(Modifier::Prefix),
            on(Modifier::Shift),
        );
        for hold in &mut self.holds {
            if matches!(hold, Hold::Once(_)) {
                *hold = Hold::Off;
            }
        }
        let mut presses = Vec::new();
        if prefix {
            presses.push(Press::chord(
                'g',
                Mods {
                    ctrl: true,
                    ..Mods::default()
                },
            ));
        }
        let key = match &event.key {
            Key::Text(text) if shift => Key::Text(text.chars().map(shifted).collect()),
            key => key.clone(),
        };
        let mods = Mods {
            shift: event.mods.shift || shift || typed_with_shift(&key),
            ctrl: event.mods.ctrl || ctrl,
            alt: event.mods.alt || alt,
            cmd: event.mods.cmd || cmd,
            logo: event.mods.logo || cmd,
        };
        presses.push(Press::of(key, mods));
        presses
    }
}

/// What `c` types with Shift on a US layout: its capital, or the shifted symbol on its key.
/// Anything else stays as it is.
fn shifted(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if u != c => u,
        _ => crate::chord::us_shifted(c).unwrap_or(c),
    }
}

/// Whether `key` is one character a keyboard types only with Shift: a capital, or a shifted
/// symbol on a US layout (`:`, `!`).
fn typed_with_shift(key: &Key) -> bool {
    match single(key) {
        Some(c) => c.is_uppercase() || crate::chord::us_unshifted(c).is_some(),
        None => false,
    }
}

/// The one character `key` types, if it's one.
fn single(key: &Key) -> Option<char> {
    match key {
        Key::Text(t) => {
            let mut chars = t.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        }
        Key::Command(c) => Some(*c),
        _ => None,
    }
}

/// A key as the host sends it: the event and the character its key types unmodified.
#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub event: KeyEvent,
    pub base: Option<char>,
}

impl Press {
    /// `c` with `mods`, as a hardware keyboard reports it on the Mac: a `Command` key with cmd.
    pub fn chord(c: char, mods: Mods) -> Press {
        Press::of(Key::Text(c.to_string()), mods)
    }

    /// `key` with `mods`. A single character typed with cmd becomes `Key::Command`. Its base is
    /// the character its key types unmodified on a US layout: `a` for `A`, `;` for `:`.
    pub fn of(key: Key, mods: Mods) -> Press {
        let single = single(&key);
        let base = single.map(|c| {
            let c = crate::chord::lower(c);
            crate::chord::us_unshifted(c).unwrap_or(c)
        });
        let key = match (single, mods.cmd) {
            (Some(c), true) if c != ' ' => Key::Command(c.to_ascii_lowercase()),
            _ => key,
        };
        Press {
            event: KeyEvent { key, mods },
            base,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(c: &str) -> KeyEvent {
        KeyEvent {
            key: Key::Text(c.into()),
            mods: Mods::default(),
        }
    }

    fn mods(p: &Press) -> (bool, bool, bool) {
        (p.event.mods.ctrl, p.event.mods.alt, p.event.mods.cmd)
    }

    #[test]
    fn a_single_tap_applies_to_the_next_key_only() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Ctrl, 1.0);
        assert_eq!(bar.hold(Modifier::Ctrl), Hold::Once(1.0));
        let first = bar.apply(typed("c"));
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].event.key, Key::Text("c".into()));
        assert_eq!(mods(&first[0]), (true, false, false));
        assert_eq!(first[0].base, Some('c'));
        let second = bar.apply(typed("c"));
        assert_eq!(mods(&second[0]), (false, false, false));
        assert!(!bar.active());
    }

    #[test]
    fn a_double_tap_latches_until_tapped_again() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Ctrl, 1.0);
        bar.tap(Modifier::Ctrl, 1.2);
        assert_eq!(bar.hold(Modifier::Ctrl), Hold::Latched);
        // ctrl-a ctrl-s ctrl-t.
        for c in ["a", "s", "t"] {
            let presses = bar.apply(typed(c));
            assert_eq!(presses[0].event.key, Key::Text(c.into()));
            assert!(presses[0].event.mods.ctrl, "{c}");
        }
        bar.tap(Modifier::Ctrl, 5.0);
        assert_eq!(bar.hold(Modifier::Ctrl), Hold::Off);
        assert!(!bar.apply(typed("a"))[0].event.mods.ctrl);
    }

    #[test]
    fn armed_modifiers_are_the_keymaps_until_spent() {
        let mut bar = KeyBar::default();
        assert_eq!(bar.armed(), (model::Mods::NONE, false));
        bar.tap(Modifier::Prefix, 1.0);
        bar.tap(Modifier::Option, 1.0);
        let (mods, prefix) = bar.armed();
        assert!(prefix);
        assert!(mods.alt && !mods.ctrl && !mods.cmd && !mods.shift);
        bar.apply(typed("a"));
        assert_eq!(bar.armed(), (model::Mods::NONE, false), "spent by the key");
        bar.tap(Modifier::Cmd, 2.0);
        bar.tap(Modifier::Cmd, 2.1);
        bar.apply(typed("a"));
        assert!(bar.armed().0.cmd, "latched stays");
    }

    #[test]
    fn a_second_tap_too_late_turns_it_off() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Option, 1.0);
        bar.tap(Modifier::Option, 1.0 + DOUBLE_TAP + 0.1);
        assert_eq!(bar.hold(Modifier::Option), Hold::Off);
    }

    #[test]
    fn cmd_makes_a_command_key_and_the_prefix_goes_first() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Cmd, 1.0);
        let presses = bar.apply(typed("t"));
        assert_eq!(presses[0].event.key, Key::Command('t'));
        assert!(presses[0].event.mods.cmd && presses[0].event.mods.logo);

        bar.tap(Modifier::Prefix, 2.0);
        let presses = bar.apply(typed("v"));
        assert_eq!(presses.len(), 2);
        assert_eq!(presses[0].event.key, Key::Text("g".into()));
        assert!(presses[0].event.mods.ctrl);
        assert_eq!(presses[1].event.key, Key::Text("v".into()));
        assert_eq!(mods(&presses[1]), (false, false, false));
    }

    fn named(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    #[test]
    fn shift_types_the_shifted_character_and_is_spent_like_the_others() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Shift, 1.0);
        assert!(bar.active());
        let presses = bar.apply(typed("a"));
        assert_eq!(presses[0].event.key, Key::Text("A".into()));
        assert!(presses[0].event.mods.shift);
        assert_eq!(presses[0].base, Some('a'));
        assert!(!bar.active(), "once is spent");
        assert!(!bar.apply(typed("a"))[0].event.mods.shift);

        // Symbols on a US layout: `!` from `1`, `:` from `;`, each with its key as the base.
        for (plain, with_shift) in [("1", '!'), (";", ':'), ("/", '?'), ("'", '"')] {
            bar.tap(Modifier::Shift, 2.0);
            let p = &bar.apply(typed(plain))[0];
            assert_eq!(p.event.key, Key::Text(with_shift.to_string()), "{plain}");
            assert!(p.event.mods.shift);
            assert_eq!(p.base, plain.chars().next(), "{plain}");
        }
        // Already shifted, or no shifted form: as typed, with Shift.
        bar.tap(Modifier::Shift, 3.0);
        let p = &bar.apply(typed("A"))[0];
        assert_eq!(
            (p.event.key.clone(), p.event.mods.shift),
            (Key::Text("A".into()), true)
        );
        bar.tap(Modifier::Shift, 4.0);
        let p = &bar.apply(typed("é"))[0];
        assert_eq!(p.event.key, Key::Text("É".into()));
    }

    #[test]
    fn a_latched_shift_goes_with_every_key_until_tapped_again() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Shift, 1.0);
        bar.tap(Modifier::Shift, 1.1);
        assert_eq!(bar.hold(Modifier::Shift), Hold::Latched);
        for (key, sent) in [
            (typed("h"), Key::Text("H".into())),
            (named(Key::End), Key::End),
            (named(Key::Left), Key::Left),
            (named(Key::Tab), Key::Tab),
            (named(Key::Enter), Key::Enter),
        ] {
            let p = &bar.apply(key)[0];
            assert_eq!(p.event.key, sent);
            assert!(p.event.mods.shift, "{sent:?}");
        }
        bar.tap(Modifier::Shift, 5.0);
        assert!(!bar.apply(named(Key::End))[0].event.mods.shift);
    }

    #[test]
    fn shift_goes_with_ctrl_option_and_cmd() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Shift, 1.0);
        bar.tap(Modifier::Ctrl, 1.0);
        let p = &bar.apply(typed("a"))[0];
        assert_eq!(p.event.key, Key::Text("A".into()));
        assert!(p.event.mods.shift && p.event.mods.ctrl);

        bar.tap(Modifier::Shift, 2.0);
        bar.tap(Modifier::Option, 2.0);
        let p = &bar.apply(named(Key::Right))[0];
        assert!(p.event.mods.shift && p.event.mods.alt);

        // ⇧⌘] as a hardware keyboard reports it: `}` as a command key, its base `]`.
        bar.tap(Modifier::Shift, 3.0);
        bar.tap(Modifier::Cmd, 3.0);
        let p = &bar.apply(typed("]"))[0];
        assert_eq!(p.event.key, Key::Command('}'));
        assert!(p.event.mods.shift && p.event.mods.cmd && p.event.mods.logo);
        assert_eq!(p.base, Some(']'));
        bar.tap(Modifier::Shift, 4.0);
        bar.tap(Modifier::Cmd, 4.0);
        let p = &bar.apply(typed("t"))[0];
        assert_eq!(
            (p.event.key.clone(), p.base),
            (Key::Command('t'), Some('t'))
        );
        assert!(p.event.mods.shift);

        // The prefix's ctrl-g goes first, unshifted.
        bar.tap(Modifier::Shift, 5.0);
        bar.tap(Modifier::Prefix, 5.0);
        let presses = bar.apply(typed("t"));
        assert_eq!(presses[0].event.key, Key::Text("g".into()));
        assert!(!presses[0].event.mods.shift);
        assert_eq!(presses[1].event.key, Key::Text("T".into()));
        assert!(presses[1].event.mods.shift);
    }

    #[test]
    fn a_capital_or_shifted_symbol_the_keyboard_typed_carries_shift() {
        // The on-screen keyboard's Shift hands over `A` and no flags: it goes as a hardware
        // keyboard's Shift+A, and `:` as Shift+;.
        let mut bar = KeyBar::default();
        let p = &bar.apply(typed("A"))[0];
        assert!(p.event.mods.shift);
        assert_eq!(p.base, Some('a'));
        let p = &bar.apply(typed(":"))[0];
        assert!(p.event.mods.shift);
        assert_eq!(p.base, Some(';'));
        // Lowercase, unshifted symbols, other scripts' letters with no case and runs of text
        // don't.
        for t in ["a", ";", "1", " ", "ש", "Hello"] {
            assert!(!bar.apply(typed(t))[0].event.mods.shift, "{t}");
        }
    }

    #[test]
    fn escape_takes_the_modifiers_too() {
        let mut bar = KeyBar::default();
        bar.tap(Modifier::Option, 1.0);
        let presses = bar.apply(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        assert_eq!(presses[0].event.key, Key::Escape);
        assert!(presses[0].event.mods.alt);
        assert_eq!(presses[0].base, None);
    }
}
