use rune::{Key, KeyEvent, Mods};

pub const DOUBLE_TAP: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Modifier {
    Ctrl,
    Option,
    Cmd,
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Hold {
    #[default]
    Off,
    Once(f64),
    Latched,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyBar {
    holds: [Hold; 5],
}

impl KeyBar {
    pub fn hold(&self, m: Modifier) -> Hold {
        self.holds[m as usize]
    }

    pub fn tap(&mut self, m: Modifier, now: f64) {
        let hold = &mut self.holds[m as usize];
        *hold = match *hold {
            Hold::Off => Hold::Once(now),
            Hold::Once(at) if now - at <= DOUBLE_TAP => Hold::Latched,
            Hold::Once(_) | Hold::Latched => Hold::Off,
        };
    }

    pub fn active(&self) -> bool {
        self.holds.iter().any(|h| *h != Hold::Off)
    }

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

fn shifted(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if u != c => u,
        _ => crate::chord::us_shifted(c).unwrap_or(c),
    }
}

fn typed_with_shift(key: &Key) -> bool {
    match single(key) {
        Some(c) => c.is_uppercase() || crate::chord::us_unshifted(c).is_some(),
        None => false,
    }
}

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

#[derive(Clone, Debug, PartialEq)]
pub struct Press {
    pub event: KeyEvent,
    pub base: Option<char>,
}

impl Press {
    pub fn chord(c: char, mods: Mods) -> Press {
        Press::of(Key::Text(c.to_string()), mods)
    }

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

        for (plain, with_shift) in [("1", '!'), (";", ':'), ("/", '?'), ("'", '"')] {
            bar.tap(Modifier::Shift, 2.0);
            let p = &bar.apply(typed(plain))[0];
            assert_eq!(p.event.key, Key::Text(with_shift.to_string()), "{plain}");
            assert!(p.event.mods.shift);
            assert_eq!(p.base, plain.chars().next(), "{plain}");
        }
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
        let mut bar = KeyBar::default();
        let p = &bar.apply(typed("A"))[0];
        assert!(p.event.mods.shift);
        assert_eq!(p.base, Some('a'));
        let p = &bar.apply(typed(":"))[0];
        assert!(p.event.mods.shift);
        assert_eq!(p.base, Some(';'));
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
