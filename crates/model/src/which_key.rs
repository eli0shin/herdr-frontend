//! The which-key popup (`docs/keys.md` "Which key"): the keys that can come next, as Eli's
//! Neovim shows them (folke/which-key.nvim, `preset = 'helix'`). It shows in two cases:
//!
//! - a **prefix** part-way through (`ctrl-g`): the keys that can follow it, at once;
//! - a **held modifier** (Ctrl, Cmd, Alt), alone for [`HOLD_DELAY`]: every binding whose first
//!   key is held with exactly those modifiers.
//!
//! Rows come from the effective keymap through [`Keymap::lookup_in`], so they are what pressing
//! the key would do: `layout:eli` over `global`, `terminal` over both while a terminal has the
//! keyboard, and a popup's or copy mode's own section while one is open. Each row is the key, then
//! the action's title ([`crate::help::title`], the keys help's and palette's names), or a group:
//! a key that leads to more keys, `+N keymaps`. Single keys first, then groups, each in
//! which-key's order ([`order`]).

use crate::action::Action;
use crate::help;
use crate::keys::{Chord, Context, Key, Keymap, Lookup, Mods, Press};

/// How long a modifier is held alone before the popup shows its keys, in seconds.
pub const HOLD_DELAY: f64 = 0.1;

/// Whether holding `mods` alone shows the popup: any of Cmd, Ctrl or Alt, with or without
/// Shift. Shift alone doesn't: typing capitals holds it.
pub fn shows_held(mods: Mods) -> bool {
    mods.command_like()
}

/// The popup: its title and rows.
#[derive(Clone, Debug, PartialEq)]
pub struct WhichKey {
    /// The keys so far: the prefix (`ctrl-g`), or the held modifiers (`ctrl`, `cmd-shift`).
    pub title: String,
    pub rows: Vec<Row>,
    /// A prefix's popup: Esc closes it and Backspace goes back a level (its footer says so).
    /// A held modifier's closes when it's let go.
    pub prefix: bool,
}

/// One key that can come next.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The key in Eli's syntax: the next chord after a prefix (`t`, `shift-q`, `ctrl-s`), or
    /// the key held with the modifiers (`1`, `g`, `tab`).
    pub key: String,
    pub what: What,
}

/// What a row's key does.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Runs `action`, called `title`.
    Run { action: Action, title: String },
    /// Leads to `count` more bindings.
    Group { count: usize },
}

impl What {
    /// The row's text after the key: the action's title, or `+N keymaps`.
    pub fn label(&self) -> String {
        match self {
            What::Run { title, .. } => title.clone(),
            What::Group { count: 1 } => "+1 keymap".into(),
            What::Group { count } => format!("+{count} keymaps"),
        }
    }
}

/// The keys that can follow `keys` in `contexts` (most specific first).
pub fn prefix(keymap: &Keymap, contexts: &[Context], keys: &[Press]) -> WhichKey {
    following(keymap, contexts, keys, |_| true, Mods::NONE)
}

/// The keys that can follow `keys` when the next key comes with `armed`, the iOS key bar's
/// modifiers ([`crate::Model::which_key_armed`]): chords with exactly its Cmd, Ctrl and Alt, and
/// with Shift when it's armed (without it a capital the keyboard types still carries Shift, so
/// those stay). The armed modifiers are left out of the keys shown, as a held modifier's are
/// ([`held`]), and named after the prefix in the title (`ctrl-g ctrl`).
pub fn prefix_armed(
    keymap: &Keymap,
    contexts: &[Context],
    keys: &[Press],
    armed: Mods,
) -> WhichKey {
    let reachable = |c: &Chord| {
        let m = c.mods;
        (m.cmd, m.ctrl, m.alt) == (armed.cmd, armed.ctrl, armed.alt) && (m.shift || !armed.shift)
    };
    let mut popup = following(keymap, contexts, keys, reachable, armed);
    if !armed.is_empty() {
        popup.title = format!("{} {}", popup.title, mods_name(armed));
    }
    popup
}

/// The keys `reachable` keeps of those that can follow `keys`, with `held` left out of them.
fn following(
    keymap: &Keymap,
    contexts: &[Context],
    keys: &[Press],
    reachable: impl Fn(&Chord) -> bool,
    held: Mods,
) -> WhichKey {
    let starts =
        |b: &[Chord]| b.len() > keys.len() && b.iter().zip(keys).all(|(c, p)| p.matches(c));
    let next = keymap
        .bindings()
        .iter()
        .filter(|b| contexts.contains(&b.context) && starts(&b.keys))
        .map(|b| b.keys[keys.len()])
        .filter(|c| reachable(c));
    let rows = rows(keymap, contexts, keys, next, held);
    WhichKey {
        title: help::sequence(&keys.iter().map(|p| p.chord).collect::<Vec<_>>()),
        rows,
        prefix: true,
    }
}

/// Every binding in `contexts` whose first key is held with exactly `mods`.
pub fn held(keymap: &Keymap, contexts: &[Context], mods: Mods) -> WhichKey {
    let first = keymap
        .bindings()
        .iter()
        .filter(|b| contexts.contains(&b.context) && b.keys[0].mods == mods)
        .map(|b| b.keys[0]);
    let rows = rows(keymap, contexts, &[], first, mods);
    WhichKey {
        title: mods_name(mods),
        rows,
        prefix: false,
    }
}

/// Held modifiers as Eli's syntax writes them before a key, without the last `-`: `cmd-shift`.
pub fn mods_name(mods: Mods) -> String {
    let probe = Chord::new(Key::Char('x'), mods).to_string();
    probe.trim_end_matches('x').trim_end_matches('-').to_owned()
}

/// A row per distinct chord in `next`, as pressing it after `keys` would go: a whole binding
/// runs, a longer one makes a group, and a key the terminal's program gets (or nothing) is left
/// out. A shifted symbol bound both ways (`ctrl-g shift-1` and `ctrl-g !`, as `layout:eli`
/// binds the agent rows) is one row, as it types (`!`). `held`: modifiers every chord in `next`
/// is held with, left out of the rows' keys and their order. Sorted singles first, then groups.
fn rows(
    keymap: &Keymap,
    contexts: &[Context],
    keys: &[Press],
    next: impl Iterator<Item = Chord>,
    held: Mods,
) -> Vec<Row> {
    let unheld = |c: &Chord| {
        let m = c.mods;
        Chord::new(
            c.key,
            Mods {
                cmd: m.cmd && !held.cmd,
                ctrl: m.ctrl && !held.ctrl,
                alt: m.alt && !held.alt,
                shift: m.shift && !held.shift,
            },
        )
    };
    let mut chords: Vec<Chord> = Vec::new();
    for chord in next {
        if !chords.contains(&chord) {
            chords.push(chord);
        }
    }
    let found: Vec<(Chord, What)> = chords
        .into_iter()
        .filter_map(|chord| {
            let mut sequence = keys.to_vec();
            sequence.push(Press::new(chord));
            let what = match keymap.lookup_in(contexts, &sequence) {
                Lookup::Action(action) => What::Run {
                    action: action.clone(),
                    title: help::title(action),
                },
                Lookup::Pending => What::Group {
                    count: leaves(keymap, contexts, &sequence),
                },
                Lookup::Program | Lookup::None => return None,
            };
            Some((chord, what))
        })
        .collect();
    let mut rows: Vec<(Chord, Option<Chord>, Row)> = found
        .iter()
        .filter(|(chord, what)| {
            !found
                .iter()
                .any(|(other, w)| typed_as(chord, other) && w == what)
        })
        .map(|(chord, what)| {
            let shifted = found
                .iter()
                .find(|(other, w)| typed_as(other, chord) && w == what)
                .map(|(other, _)| *other);
            let row = Row {
                key: unheld(chord).to_string(),
                what: what.clone(),
            };
            (unheld(chord), shifted.map(|c| unheld(&c)), row)
        })
        .collect();
    rows.sort_by_key(|(a, sa, ra)| order(a, *sa, ra));
    rows.into_iter().map(|(_, _, row)| row).collect()
}

/// Whether `shifted` (Shift and a symbol key, `shift-1`) looks like the key that types
/// `typed` (a symbol with no Shift, `!`), with the same other modifiers.
fn typed_as(shifted: &Chord, typed: &Chord) -> bool {
    let symbol = |c: &Chord| matches!(c.key, Key::Char(ch) if !ch.is_ascii_alphabetic());
    shifted.mods.shift
        && !typed.mods.shift
        && symbol(shifted)
        && matches!(typed.key, Key::Char(ch) if !ch.is_ascii_alphanumeric())
        && Mods {
            shift: false,
            ..shifted.mods
        } == typed.mods
}

/// How many bindings a group leads to, as its levels show them.
fn leaves(keymap: &Keymap, contexts: &[Context], keys: &[Press]) -> usize {
    prefix(keymap, contexts, keys)
        .rows
        .iter()
        .map(|r| match r.what {
            What::Run { .. } => 1,
            What::Group { count } => count,
        })
        .sum()
}

/// which-key's order (its `alphanum` then `mod` sorts): single keys before groups; then
/// letters and digits, then a symbol bound both ways (`!`, by the key it's shifted from, so
/// `ctrl-g`'s agent rows go 1 to 10), then other keys, and keys held with Cmd, Ctrl or Alt last;
/// then by the key, digits as the keyboard has them (0 after 9), a letter and its capital
/// (Shift) together, the lowercase first.
fn order(chord: &Chord, shifted: Option<Chord>, row: &Row) -> (bool, u8, String, bool, String) {
    let group = matches!(row.what, What::Group { .. });
    let alphanum = matches!(chord.key, Key::Char(c) if c.is_ascii_alphanumeric());
    let class = if chord.mods.command_like() {
        3
    } else if alphanum {
        0
    } else if shifted.is_some() {
        1
    } else {
        2
    };
    let key = match shifted.unwrap_or(*chord).key {
        Key::Char('0') => ":".to_owned(),
        key => key.to_string(),
    };
    (group, class, key, chord.mods.shift, row.key.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(text: &str) -> Vec<Press> {
        Chord::parse_sequence(text)
            .unwrap()
            .into_iter()
            .map(Press::new)
            .collect()
    }

    fn mods(text: &str) -> Mods {
        Chord::parse(&format!("{text}-x")).unwrap().mods
    }

    fn shown(w: &WhichKey) -> Vec<(String, String)> {
        w.rows
            .iter()
            .map(|r| (r.key.clone(), r.what.label()))
            .collect()
    }

    fn mac() -> Keymap {
        Keymap::from_json(crate::keys::ELI_MAC_KEYS).unwrap()
    }

    #[test]
    fn modifiers_are_named_as_keys_write_them() {
        assert_eq!(mods_name(mods("ctrl")), "ctrl");
        assert_eq!(mods_name(mods("cmd-shift")), "cmd-shift");
        assert_eq!(mods_name(mods("shift-alt-ctrl-cmd")), "cmd-ctrl-alt-shift");
    }

    #[test]
    fn only_cmd_ctrl_or_alt_held_shows_the_popup() {
        assert!(shows_held(mods("ctrl")));
        assert!(shows_held(mods("cmd")));
        assert!(shows_held(mods("alt")));
        assert!(shows_held(mods("ctrl-shift")));
        assert!(!shows_held(mods("shift")));
        assert!(!shows_held(Mods::NONE));
    }

    #[test]
    fn the_prefix_lists_what_can_follow_it_singles_then_groups() {
        let k = Keymap::from_json(
            r#"{"global": {
                "ctrl-g t": "tab.new", "ctrl-g shift-q": "tab.close", "ctrl-g q": "pane.close",
                "ctrl-g 1": "tab.select:1", "ctrl-g [": "mod.open:copy-mode",
                "ctrl-g ctrl-s": "mod.open:new-space",
                "ctrl-g w h": "pane.go:left", "ctrl-g w l": "pane.go:right",
                "ctrl-g a b": "app.quit",
                "cmd-t": "tab.new"
            }}"#,
        )
        .unwrap();
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(w.title, "ctrl-g");
        assert!(w.prefix);
        assert_eq!(
            shown(&w),
            [
                ("1", "Tab 1"),
                ("q", "Close pane"),
                ("shift-q", "Close tab"),
                ("t", "New tab"),
                ("[", "Copy mode"),
                ("ctrl-s", "New space in a picked folder"),
                ("a", "+1 keymap"),
                ("w", "+2 keymaps"),
            ]
            .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        assert_eq!(
            w.rows[3].what,
            What::Run {
                action: Action::TabNew,
                title: "New tab".into()
            }
        );
        // A level further down: its own keys, titled with the keys so far.
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g w"));
        assert_eq!(w.title, "ctrl-g w");
        assert_eq!(
            shown(&w),
            [("h", "Focus the pane left"), ("l", "Focus the pane right")]
                .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn eli_s_prefix_shows_layout_eli_s_rebinds_and_the_terminal_s_keys() {
        let k = mac();
        let w = prefix(&k, Context::normal(true), &keys("ctrl-g"));
        let label = |key: &str| {
            w.rows
                .iter()
                .find(|r| r.key == key)
                .map(|r| r.what.label())
                .unwrap_or_else(|| panic!("no row {key}: {:?}", shown(&w)))
        };
        assert_eq!(label("t"), "New tab");
        assert_eq!(label("s"), "Space picker");
        assert_eq!(label("shift-q"), "Close tab");
        // `layout:eli` binds ctrl-g n and p to the next and previous tab.
        assert_eq!(label("n"), "Next tab / next agent on an agent's tab");
        assert_eq!(label("p"), "Previous tab / previous agent");
        // The terminal section's ctrl-g ctrl-l, only while a terminal has the keyboard.
        assert_eq!(label("ctrl-l"), "Send \\u{c}");
        let outside = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert!(outside.rows.iter().all(|r| r.key != "ctrl-l"));
        // The agent rows `layout:eli` binds both ways show once, as they type.
        assert_eq!(label("!"), "Agent row 1");
        assert_eq!(label(")"), "Agent row 10");
        let agents: Vec<&str> = w
            .rows
            .iter()
            .filter(|r| r.what.label().starts_with("Agent row"))
            .map(|r| r.key.as_str())
            .collect();
        assert_eq!(agents, ["!", "@", "#", "$", "%", "^", "&", "*", "(", ")"]);
        assert!(
            w.rows
                .iter()
                .all(|r| !r.key.starts_with("shift-") || r.key == "shift-q")
        );
        // Each key once, every row a single key: Eli's prefix has no deeper levels.
        let mut seen: Vec<&str> = w.rows.iter().map(|r| r.key.as_str()).collect();
        seen.dedup();
        assert_eq!(seen.len(), w.rows.len());
        assert!(w.rows.iter().all(|r| matches!(r.what, What::Run { .. })));
    }

    #[test]
    fn a_held_modifier_lists_the_bindings_held_with_exactly_it() {
        let k = mac();
        let ctrl = held(&k, Context::normal(true), mods("ctrl"));
        assert_eq!(ctrl.title, "ctrl");
        assert!(!ctrl.prefix);
        let label =
            |w: &WhichKey, key: &str| w.rows.iter().find(|r| r.key == key).map(|r| r.what.label());
        assert_eq!(label(&ctrl, "1").as_deref(), Some("Space 1"));
        assert_eq!(
            label(&ctrl, "tab").as_deref(),
            Some("Next tab / next agent on an agent's tab")
        );
        // `layout:eli`'s Ctrl+H, not `global`'s or the terminal's pass-through.
        assert_eq!(
            label(&ctrl, "h").as_deref(),
            Some("Focus the pane left (Neovim-aware)")
        );
        // The prefix is a group, after the single keys.
        let g = ctrl.rows.iter().position(|r| r.key == "g").unwrap();
        assert!(matches!(ctrl.rows[g].what, What::Group { count } if count > 20));
        assert!(
            ctrl.rows[g..]
                .iter()
                .all(|r| matches!(r.what, What::Group { .. }))
        );
        // Ctrl+Shift+Tab is Ctrl and Shift's.
        let ctrl_shift = held(&k, Context::normal(true), mods("ctrl-shift"));
        assert_eq!(ctrl_shift.title, "ctrl-shift");
        assert_eq!(
            label(&ctrl_shift, "tab").as_deref(),
            Some("Previous tab / previous agent")
        );
        assert_eq!(label(&ctrl_shift, "1"), None);
        let cmd = held(&k, Context::normal(false), mods("cmd"));
        assert_eq!(label(&cmd, "t").as_deref(), Some("New tab"));
        assert_eq!(label(&cmd, "/").as_deref(), Some("Keys help"));
        // Ordered by the key alone: letters and digits before symbols, groups last.
        let order: Vec<&str> = ctrl.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(
            order,
            [
                "1", "2", "3", "4", "5", "6", "7", "8", "9", "h", "j", "k", "l", "v", ";", "tab",
                "g"
            ]
        );
        let alt_shift = held(&k, Context::normal(false), mods("alt-shift"));
        assert_eq!(
            label(&alt_shift, "h").as_deref(),
            Some("Resize the pane left")
        );
    }

    #[test]
    fn an_armed_modifier_after_the_prefix_lists_only_the_keys_it_reaches() {
        let k = mac();
        let shown = |armed: &str| {
            let armed = if armed.is_empty() {
                Mods::NONE
            } else {
                mods(armed)
            };
            prefix_armed(&k, Context::normal(true), &keys("ctrl-g"), armed)
        };
        let label =
            |w: &WhichKey, key: &str| w.rows.iter().find(|r| r.key == key).map(|r| r.what.label());
        // ⌃G then ctrl: `s` sends ctrl-g ctrl-s, the new-space picker, not the space picker.
        let ctrl = shown("ctrl");
        assert_eq!(ctrl.title, "ctrl-g ctrl");
        assert_eq!(
            label(&ctrl, "s").as_deref(),
            Some("New space in a picked folder")
        );
        assert_eq!(label(&ctrl, "l").as_deref(), Some("Send \\u{c}"));
        assert_eq!(label(&ctrl, "t"), None, "ctrl-g ctrl-t is unbound");
        assert_eq!(ctrl.rows.len(), 2);
        // ⌃G then shift: `q` is ctrl-g shift-q, and the digits are the agent rows.
        let shift = shown("shift");
        assert_eq!(shift.title, "ctrl-g shift");
        assert_eq!(label(&shift, "q").as_deref(), Some("Close tab"));
        assert_eq!(label(&shift, "1").as_deref(), Some("Agent row 1"));
        assert_eq!(label(&shift, "0").as_deref(), Some("Agent row 10"));
        assert_eq!(label(&shift, "s"), None);
        // ⌃G alone: plain keys, and the capitals and symbols the keyboard types with Shift.
        let plain = shown("");
        assert_eq!(plain.title, "ctrl-g");
        assert_eq!(label(&plain, "s").as_deref(), Some("Space picker"));
        assert_eq!(label(&plain, "shift-q").as_deref(), Some("Close tab"));
        assert_eq!(label(&plain, "!").as_deref(), Some("Agent row 1"));
        assert_eq!(label(&plain, "ctrl-s"), None);
    }

    #[test]
    fn a_popup_or_copy_mode_lists_its_own_section() {
        let k = Keymap::from_json(
            r#"{"global": {"ctrl-1": "space.select:1"},
                "popup": {"ctrl-j": "popup.down", "ctrl-k": "popup.up"},
                "copy": {"ctrl-y": "copy_mode.yank"}}"#,
        )
        .unwrap();
        let popup = held(&k, &[Context::Popup], mods("ctrl"));
        assert_eq!(
            shown(&popup),
            [("j", "Down"), ("k", "Up")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        let copy = held(&k, &[Context::Copy], mods("ctrl"));
        assert_eq!(
            shown(&copy),
            [("y", "Copy and leave")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        assert!(held(&k, &[Context::Copy], mods("cmd")).rows.is_empty());
    }

    #[test]
    fn a_layout_eli_rebind_of_a_prefix_key_shows_under_its_new_action() {
        let k = Keymap::from_json(
            r#"{"global": {"ctrl-g n": "tab.new", "ctrl-g x": "space.close"},
                "layout:eli": {"ctrl-g n": "tab.next"}}"#,
        )
        .unwrap();
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(
            shown(&w),
            [
                ("n", "Next tab / next agent on an agent's tab"),
                ("x", "Close space")
            ]
            .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        let ctrl = held(&k, Context::normal(false), mods("ctrl"));
        assert_eq!(
            shown(&ctrl),
            [("g", "+2 keymaps")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }
}
