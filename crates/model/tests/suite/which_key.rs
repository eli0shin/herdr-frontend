//! The which-key popup through `Model::step` (`docs/keys.md` "Which key"): a prefix shows its
//! next keys at once, Backspace goes back a level and Esc closes it; a modifier held alone shows
//! its keys after 100 ms, a tap shows nothing, and letting go closes it.

use crate::support;

use model::mode::PopupState;
use model::which_key::{HOLD_DELAY, WhichKey};
use model::{Action, Chord, Effect, Event, Mode, Mods, Popup};
use support::*;

fn one_tab() -> Core {
    Core::new(
        doc(vec![space("sp1", vec![tab("tb1", vec![pane("p1", "t1")])])]),
        vec![shell("t1", "/home/me")],
    )
}

fn at(m: &mut model::Model, now: f64, keys: &str) -> model::Effects {
    let mut last = model::Effects::default();
    for chord in Chord::parse_sequence(keys).unwrap() {
        last = m.step(now, Event::key(chord, true));
    }
    last
}

fn hold(m: &mut model::Model, now: f64, mods: &str) -> model::Effects {
    let mods = if mods.is_empty() {
        Mods::NONE
    } else {
        Chord::parse(&format!("{mods}-x")).unwrap().mods
    };
    m.step(
        now,
        Event::Modifiers {
            mods,
            terminal: true,
        },
    )
}

fn title(w: Option<WhichKey>) -> Option<String> {
    w.map(|w| w.title)
}

fn label(w: &WhichKey, key: &str) -> Option<String> {
    w.rows.iter().find(|r| r.key == key).map(|r| r.what.label())
}

#[test]
fn a_prefix_shows_its_next_keys_at_once() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    assert_eq!(m.which_key(), None);
    at(&mut m, 10.0, "ctrl-g");
    let w = m
        .which_key()
        .expect("shown with the prefix, in the same step");
    assert_eq!(w.title, "ctrl-g");
    assert!(w.prefix);
    assert_eq!(label(&w, "t").as_deref(), Some("New tab"));
    // The tab digits are one row.
    assert_eq!(label(&w, "1–9").as_deref(), Some("Go to tab"));
    assert_eq!(label(&w, "1"), None);
    // So are `layout:eli`'s agent rows, as they type.
    assert_eq!(label(&w, "!–)").as_deref(), Some("Go to agent row"));
    // `layout:eli`'s ctrl-g n, and the terminal section's ctrl-g ctrl-l (a terminal has the
    // keyboard).
    assert_eq!(
        label(&w, "n").as_deref(),
        Some("Next tab / next agent on an agent's tab")
    );
    assert_eq!(label(&w, "ctrl-l").as_deref(), Some("Clear screen"));
    // Pressing one runs it, and the popup goes with the prefix.
    at(&mut m, 10.2, "s");
    assert!(matches!(m.mode(), Mode::Popup(PopupState::List(l)) if l.popup == Popup::SpacePicker));
    assert_eq!(m.which_key(), None);
}

#[test]
fn backspace_goes_back_a_level_and_esc_closes() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    m.set_keymap(
        model::Keymap::from_json(
            r#"{"global": {"ctrl-g t": "tab.new", "ctrl-g w h": "pane.go:left"}}"#,
        )
        .unwrap(),
    );
    at(&mut m, 10.0, "ctrl-g w");
    assert_eq!(title(m.which_key()).as_deref(), Some("ctrl-g w"));
    let fx = at(&mut m, 10.1, "backspace");
    assert!(fx.handled, "Backspace doesn't reach the terminal");
    assert_eq!(title(m.which_key()).as_deref(), Some("ctrl-g"));
    assert!(matches!(m.mode(), Mode::Prefix { keys, .. } if keys.len() == 1));
    // Back from the first level leaves the prefix.
    at(&mut m, 10.2, "backspace");
    assert_eq!(*m.mode(), Mode::Normal);
    assert_eq!(m.which_key(), None);
    // Esc closes it, swallowed as any unbound key in a prefix is.
    at(&mut m, 11.0, "ctrl-g");
    let fx = at(&mut m, 11.1, "escape");
    assert!(fx.handled);
    assert_eq!(*m.mode(), Mode::Normal);
    assert_eq!(m.which_key(), None);
    // A Backspace the key file binds after the prefix runs its action instead.
    m.set_keymap(
        model::Keymap::from_json(r#"{"global": {"ctrl-g backspace": "tab.new"}}"#).unwrap(),
    );
    at(&mut m, 12.0, "ctrl-g");
    let fx = at(&mut m, 12.1, "backspace");
    assert!(
        fx.list.iter().any(|e| matches!(e, Effect::Call { .. })),
        "tab.new"
    );
}

#[test]
fn a_modifier_held_alone_shows_its_keys_after_the_delay() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    let fx = hold(&mut m, 20.0, "ctrl");
    assert!(fx.list.contains(&Effect::WakeAt(20.0 + HOLD_DELAY)));
    assert_eq!(m.which_key(), None, "not before the delay");
    m.step(20.05, Event::Tick);
    assert_eq!(m.which_key(), None, "still not");
    m.step(20.0 + HOLD_DELAY, Event::Tick);
    let w = m.which_key().expect("shown after the delay");
    assert_eq!(w.title, "ctrl");
    assert!(!w.prefix);
    // The space digits and the pane keys are a row each.
    assert_eq!(label(&w, "1–9").as_deref(), Some("Go to space"));
    assert_eq!(label(&w, "1"), None);
    assert_eq!(
        label(&w, "h j k l").as_deref(),
        Some("Focus the pane (Neovim-aware)")
    );
    assert_eq!(
        label(&w, "g").as_deref().map(|l| l.starts_with('+')),
        Some(true)
    );
    // Shift too: the combination's keys, at once.
    hold(&mut m, 20.5, "ctrl-shift");
    let w = m.which_key().expect("still shown");
    assert_eq!(w.title, "ctrl-shift");
    assert_eq!(
        label(&w, "tab").as_deref(),
        Some("Previous tab / previous agent")
    );
    // Letting go closes it.
    hold(&mut m, 21.0, "");
    assert_eq!(m.which_key(), None);
}

#[test]
fn the_window_going_to_the_background_lets_go_of_held_keys() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    hold(&mut m, 60.0, "cmd");
    m.step(60.0 + HOLD_DELAY, Event::Tick);
    assert_eq!(title(m.which_key()).as_deref(), Some("cmd"));
    m.step(61.0, Event::WindowActive(false));
    assert_eq!(m.which_key(), None);
    m.step(62.0, Event::WindowActive(true));
    m.step(63.0, Event::Tick);
    assert_eq!(m.which_key(), None, "not back until held again");
}

#[test]
fn a_tap_shows_nothing_and_shift_alone_never_shows() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    hold(&mut m, 30.0, "cmd");
    hold(&mut m, 30.05, "");
    m.step(30.0 + HOLD_DELAY, Event::Tick);
    m.step(31.0, Event::Tick);
    assert_eq!(m.which_key(), None);
    let fx = hold(&mut m, 32.0, "shift");
    assert!(fx.list.iter().all(|e| !matches!(e, Effect::WakeAt(_))));
    m.step(33.0, Event::Tick);
    assert_eq!(m.which_key(), None);
}

#[test]
fn a_key_while_held_hides_it_until_held_on_again() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    // A quick Ctrl+C: pressed before the delay, the popup doesn't show at the old due time.
    hold(&mut m, 40.0, "ctrl");
    let fx = at(&mut m, 40.05, "ctrl-c");
    assert!(!fx.handled, "Ctrl+C goes to the terminal as ever");
    assert!(fx.list.contains(&Effect::WakeAt(40.05 + HOLD_DELAY)));
    m.step(40.1, Event::Tick);
    assert_eq!(m.which_key(), None);
    // Held on another 100 ms after the key, it shows.
    m.step(40.05 + HOLD_DELAY, Event::Tick);
    assert_eq!(title(m.which_key()).as_deref(), Some("ctrl"));
    // A key while it shows runs as ever and hides it for another delay.
    at(&mut m, 41.0, "ctrl-1");
    assert_eq!(m.which_key(), None);
    m.step(41.0 + HOLD_DELAY, Event::Tick);
    assert_eq!(title(m.which_key()).as_deref(), Some("ctrl"));
}

#[test]
fn the_prefix_comes_before_held_keys_and_popups_list_their_own() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    hold(&mut m, 50.0, "ctrl");
    m.step(50.0 + HOLD_DELAY, Event::Tick);
    at(&mut m, 50.5, "ctrl-g");
    assert_eq!(
        title(m.which_key()).as_deref(),
        Some("ctrl-g"),
        "the prefix's"
    );
    // In a popup, held keys are the key file's popup section; Eli's has none.
    at(&mut m, 50.6, "escape");
    m.step(51.0, Action::Open(Popup::Palette));
    hold(&mut m, 51.0, "ctrl");
    m.step(52.0, Event::Tick);
    assert_eq!(m.which_key(), None, "Eli's file has no popup keys");
    m.set_keymap(model::Keymap::from_json(r#"{"popup": {"ctrl-j": "popup.down"}}"#).unwrap());
    let w = m.which_key().expect("the popup section's");
    assert_eq!(label(&w, "j").as_deref(), Some("Down"));
    assert_eq!(w.rows.len(), 1);
}

#[test]
fn armed_key_bar_modifiers_show_at_once() {
    let mut core = one_tab();
    let mut m = connected(&mut core);
    let ctrl = Chord::parse("ctrl-x").unwrap().mods;
    assert_eq!(m.which_key_armed(Mods::NONE, false, true), None);
    let w = m
        .which_key_armed(Mods::NONE, true, true)
        .expect("the bar's ⌃G");
    assert_eq!(w.title, "ctrl-g");
    assert_eq!(label(&w, "t").as_deref(), Some("New tab"));
    let w = m.which_key_armed(ctrl, false, true).expect("ctrl armed");
    assert_eq!(w.title, "ctrl");
    let shift = Chord::parse("shift-x").unwrap().mods;
    assert_eq!(m.which_key_armed(shift, false, true), None);
    // ⌃G and ctrl armed together: `s` sends ctrl-g ctrl-s, the new-space picker.
    let w = m.which_key_armed(ctrl, true, true).expect("⌃G and ctrl");
    assert_eq!(w.title, "ctrl-g ctrl");
    assert_eq!(
        label(&w, "s").as_deref(),
        Some("New space in a picked folder")
    );
    assert_eq!(label(&w, "t"), None);
    // ⌃G and shift: `q` closes the tab.
    let w = m.which_key_armed(shift, true, true).expect("⌃G and shift");
    assert_eq!(label(&w, "q").as_deref(), Some("Close tab"));
    // A prefix part-way through while ctrl is latched on the bar, the next key coming from the
    // on-screen keyboard: the same.
    at(&mut m, 1.0, "ctrl-g");
    let w = m
        .which_key_armed(ctrl, false, true)
        .expect("the prefix with ctrl armed");
    assert_eq!(w.title, "ctrl-g ctrl");
    assert_eq!(
        label(&w, "s").as_deref(),
        Some("New space in a picked folder")
    );
    // With nothing armed, the keys the on-screen keyboard reaches: no Ctrl.
    let w = m
        .which_key_armed(Mods::NONE, false, true)
        .expect("the prefix");
    assert_eq!(label(&w, "s").as_deref(), Some("Space picker"));
    assert_eq!(label(&w, "ctrl-s"), None);
    at(&mut m, 1.1, "escape");
    // In a popup, the bar's prefix lists nothing: popups take single keys.
    m.step(1.0, Action::Open(Popup::Palette));
    assert_eq!(m.which_key_armed(Mods::NONE, true, true), None);
}
