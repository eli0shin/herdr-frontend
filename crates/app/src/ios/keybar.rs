//! The software key bar above the on-screen keyboard (`docs/ios.md` "Key bar"): Escape, and the
//! modifiers ctrl, option and cmd and the prefix (ctrl-g).
//!
//! A single tap on a modifier applies it to the next key only. A double tap latches it: every
//! key typed after carries it until it's tapped again (double-tap ctrl, then type `a s t` to send
//! ctrl-a ctrl-s ctrl-t). The prefix sends ctrl-g before the key it applies to.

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
}

impl Modifier {
    pub const ALL: [Modifier; 4] = [
        Modifier::Ctrl,
        Modifier::Option,
        Modifier::Cmd,
        Modifier::Prefix,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Modifier::Ctrl => "ctrl",
            Modifier::Option => "opt",
            Modifier::Cmd => "cmd",
            Modifier::Prefix => "⌃G",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Modifier::Ctrl => "keybar-ctrl",
            Modifier::Option => "keybar-opt",
            Modifier::Cmd => "keybar-cmd",
            Modifier::Prefix => "keybar-prefix",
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
    holds: [Hold; 4],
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

    /// The presses typing `event` sends with the bar's modifiers on it, in order: ctrl-g first
    /// for the prefix. Modifiers held once are spent; latched ones stay.
    pub fn apply(&mut self, event: KeyEvent) -> Vec<Press> {
        let on = |m: Modifier| self.hold(m) != Hold::Off;
        let (ctrl, alt, cmd, prefix) = (
            on(Modifier::Ctrl),
            on(Modifier::Option),
            on(Modifier::Cmd),
            on(Modifier::Prefix),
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
        let mods = Mods {
            shift: event.mods.shift,
            ctrl: event.mods.ctrl || ctrl,
            alt: event.mods.alt || alt,
            cmd: event.mods.cmd || cmd,
            logo: event.mods.logo || cmd,
        };
        presses.push(Press::of(event.key.clone(), mods));
        presses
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

    /// `key` with `mods`. A single character typed with cmd becomes `Key::Command`, its
    /// lowercase base the character itself.
    pub fn of(key: Key, mods: Mods) -> Press {
        let single = match &key {
            Key::Text(t) => {
                let mut chars = t.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Some(c),
                    _ => None,
                }
            }
            Key::Command(c) => Some(*c),
            _ => None,
        };
        let base = single.map(|c| c.to_ascii_lowercase());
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
