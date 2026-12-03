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
//! which-key's order ([`order`]). A run of keys that does one thing in turn is one row
//! ([`collapse`]): `1–9 ➜ Go to tab`, `h j k l ➜ Focus the pane`.

use crate::action::{Action, Direction};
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

/// One key that can come next, or a run of them ([`collapse`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The key in Eli's syntax: the next chord after a prefix (`t`, `shift-q`, `ctrl-s`), or
    /// the key held with the modifiers (`1`, `g`, `tab`). A run: its digits' range (`1–9`), or
    /// its four direction keys (`h j k l`, `← ↓ ↑ →`), other modifiers written once before it.
    pub key: String,
    pub what: What,
}

/// What a row's key does.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Runs `action`, called `title`. A run's is its first key's action and the run's title.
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
    WhichKey {
        title: help::sequence(&keys.iter().map(|p| p.chord).collect::<Vec<_>>()),
        rows: collapse(next_rows(keymap, contexts, keys, reachable, held)),
        prefix: true,
    }
}

/// [`following`]'s rows, each with its chord, runs not yet collapsed.
fn next_rows(
    keymap: &Keymap,
    contexts: &[Context],
    keys: &[Press],
    reachable: impl Fn(&Chord) -> bool,
    held: Mods,
) -> Vec<(Chord, Row)> {
    let starts =
        |b: &[Chord]| b.len() > keys.len() && b.iter().zip(keys).all(|(c, p)| p.matches(c));
    let next = keymap
        .bindings()
        .iter()
        .filter(|b| contexts.contains(&b.context) && starts(&b.keys))
        .map(|b| b.keys[keys.len()])
        .filter(|c| reachable(c));
    rows(keymap, contexts, keys, next, held)
}

/// Every binding in `contexts` whose first key is held with exactly `mods`.
pub fn held(keymap: &Keymap, contexts: &[Context], mods: Mods) -> WhichKey {
    let first = keymap
        .bindings()
        .iter()
        .filter(|b| contexts.contains(&b.context) && b.keys[0].mods == mods)
        .map(|b| b.keys[0]);
    WhichKey {
        title: mods_name(mods),
        rows: collapse(rows(keymap, contexts, &[], first, mods)),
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
/// is held with, left out of the rows' keys and their order. Sorted singles first, then groups,
/// each with its chord (`held` left out; a symbol bound both ways, the shifted key's,
/// `shift-1` for `!`), for [`collapse`].
fn rows(
    keymap: &Keymap,
    contexts: &[Context],
    keys: &[Press],
    next: impl Iterator<Item = Chord>,
    held: Mods,
) -> Vec<(Chord, Row)> {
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
    rows.into_iter()
        .map(|(chord, shifted, row)| (shifted.unwrap_or(chord), row))
        .collect()
}

/// H, J, K and L, and the arrows, in the order a run of them shows: left, down, up, right.
const DIRECTION_KEYS: [[Key; 4]; 2] = [
    [
        Key::Char('h'),
        Key::Char('j'),
        Key::Char('k'),
        Key::Char('l'),
    ],
    [Key::Left, Key::Down, Key::Up, Key::Right],
];

/// The directions [`DIRECTION_KEYS`] go in.
const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Down,
    Direction::Up,
    Direction::Right,
];

/// Rows, sorted, with each run of keys that does one thing in turn made one row, where its
/// first key's was (`docs/keys.md` "Which key"). `rows` pairs each row with its chord (held
/// modifiers left out; a symbol bound both ways, the key it's shifted from). Two runs:
///
/// - **Digits** bound to a numbered action at their own numbers (0 for 10), two or more in a
///   row: `1` to `9` on `tab.select:1` to `9` are `1–9 ➜ Go to tab`, `1` to `0` on the agent
///   rows `1–9 · 0 ➜ Go to agent row`, and their shifted symbols as they type,
///   `!–) ➜ Go to agent row` ([`numbered`]).
/// - **H, J, K and L**, or the **arrows**, bound to one pane action's left, down, up and right:
///   `h j k l ➜ Focus the pane` ([`directed`]).
///
/// A key bound to anything else keeps its own row and breaks the run.
fn collapse(rows: Vec<(Chord, Row)>) -> Vec<Row> {
    let action = |chord: Chord| {
        rows.iter()
            .find(|(c, _)| *c == chord)
            .and_then(|(_, r)| match &r.what {
                What::Run { action, .. } => Some(action),
                What::Group { .. } => None,
            })
    };
    let digit = |n: u8| Key::Char(char::from(b'0' + n % 10));
    let typed = |chord: Chord| rows.iter().find(|(c, _)| *c == chord).map(|(_, r)| &r.key);
    let mods = |c: &Chord| Chord::new(Key::Char('x'), c.mods).to_string();
    // Each run's chords, its row, and whether that's been placed.
    let mut runs: Vec<(Vec<Chord>, Row, bool)> = Vec::new();
    for (chord, row) in &rows {
        let What::Run { action: first, .. } = &row.what else {
            continue;
        };
        let at = |key: Key| Chord::new(key, chord.mods);
        if let Some((n, title, most)) = numbered(first)
            && chord.key == digit(n)
            && (n <= 1 || action(at(digit(n - 1))) != renumbered(first, n - 1).as_ref())
        {
            let mut last = n;
            while last < most && action(at(digit(last + 1))) == renumbered(first, last + 1).as_ref()
            {
                last += 1;
            }
            if last > n {
                let first_key = &row.key;
                let key = if *first_key != chord.to_string() {
                    // Symbols, as they type: the first and the last, other modifiers once.
                    let last = typed(at(digit(last))).expect("the run's last key has a row");
                    // (A shifted digit's symbol is never `-`.)
                    let other = first_key.rfind('-').map_or("", |i| &first_key[..=i]);
                    format!("{first_key}–{}", last.strip_prefix(other).unwrap_or(last))
                } else if last == 10 {
                    // 0 is 10, after 9, as the key hints write it.
                    match n {
                        9 => format!("{chord} · 0"),
                        _ => format!("{chord}–9 · 0"),
                    }
                } else {
                    format!("{chord}–{last}")
                };
                let what = What::Run {
                    action: first.clone(),
                    title: title.into(),
                };
                let chords = (n..=last).map(|m| at(digit(m))).collect();
                runs.push((chords, Row { key, what }, false));
            }
        }
        if let Some((Direction::Left, title)) = directed(first) {
            for keys in DIRECTION_KEYS.iter().filter(|keys| keys[0] == chord.key) {
                let all = keys
                    .iter()
                    .zip(DIRECTIONS)
                    .all(|(key, d)| action(at(*key)) == turned(first, d).as_ref());
                if all {
                    let names = keys.iter().map(|key| match key {
                        Key::Left => "←".to_owned(),
                        Key::Down => "↓".to_owned(),
                        Key::Up => "↑".to_owned(),
                        Key::Right => "→".to_owned(),
                        key => key.to_string(),
                    });
                    let key = format!(
                        "{}{}",
                        mods(chord).trim_end_matches('x'),
                        names.collect::<Vec<_>>().join(" ")
                    );
                    let what = What::Run {
                        action: first.clone(),
                        title: title.clone(),
                    };
                    let chords = keys.iter().map(|key| at(*key)).collect();
                    runs.push((chords, Row { key, what }, false));
                }
            }
        }
    }
    let mut out = Vec::new();
    for (chord, row) in rows.iter() {
        match runs
            .iter_mut()
            .find(|(chords, _, _)| chords.contains(chord))
        {
            Some((_, run, placed)) => {
                if !*placed {
                    *placed = true;
                    out.push(run.clone());
                }
            }
            None => out.push(row.clone()),
        }
    }
    out
}

/// A numbered action's number, what a run of them is called, and its highest number:
/// `tab.select:3` is 3, "Go to tab" (its title, `Tab 3`, without the number), up to 9.
fn numbered(action: &Action) -> Option<(u8, &'static str, u8)> {
    match action {
        Action::TabSelect(n) => Some((*n, "Go to tab", 9)),
        Action::SpaceSelect(n) => Some((*n, "Go to space", 9)),
        Action::AgentSelect(n) => Some((*n, "Go to agent row", 10)),
        _ => None,
    }
}

/// The numbered `action` at number `n` instead.
fn renumbered(action: &Action, n: u8) -> Option<Action> {
    match action {
        Action::TabSelect(_) => Some(Action::TabSelect(n)),
        Action::SpaceSelect(_) => Some(Action::SpaceSelect(n)),
        Action::AgentSelect(_) => Some(Action::AgentSelect(n)),
        _ => None,
    }
}

/// A pane action's direction, and its title without it: `pane.go:left` is left, "Focus the
/// pane".
fn directed(action: &Action) -> Option<(Direction, String)> {
    let d = match action {
        Action::PaneGo(d)
        | Action::PaneNavigate(d)
        | Action::PaneSwap(d)
        | Action::PaneResize(d) => *d,
        _ => return None,
    };
    let title = help::title(action).replacen(&format!(" {}", d.as_str()), "", 1);
    Some((d, title))
}

/// The pane `action` in direction `d` instead.
fn turned(action: &Action, d: Direction) -> Option<Action> {
    match action {
        Action::PaneGo(_) => Some(Action::PaneGo(d)),
        Action::PaneNavigate(_) => Some(Action::PaneNavigate(d)),
        Action::PaneSwap(_) => Some(Action::PaneSwap(d)),
        Action::PaneResize(_) => Some(Action::PaneResize(d)),
        _ => None,
    }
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
    next_rows(keymap, contexts, keys, |_| true, Mods::NONE)
        .iter()
        .map(|(_, r)| match r.what {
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

    fn label_of(w: &WhichKey, key: &str) -> Option<String> {
        w.rows.iter().find(|r| r.key == key).map(|r| r.what.label())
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
        assert_eq!(label("ctrl-l"), "Clear screen");
        let outside = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert!(outside.rows.iter().all(|r| r.key != "ctrl-l"));
        // The agent rows `layout:eli` binds both ways show once, as they type, in one row.
        assert_eq!(label("!–)"), "Go to agent row");
        let agents: Vec<&str> = w
            .rows
            .iter()
            .filter(|r| r.what.label().to_lowercase().contains("agent row"))
            .map(|r| r.key.as_str())
            .collect();
        assert_eq!(agents, ["!–)"]);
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
        assert_eq!(label(&ctrl, "1–9").as_deref(), Some("Go to space"));
        assert_eq!(label(&ctrl, "1"), None, "the digits are one row");
        assert_eq!(
            label(&ctrl, "tab").as_deref(),
            Some("Next tab / next agent on an agent's tab")
        );
        // `layout:eli`'s Ctrl+H/J/K/L, not `global`'s or the terminal's pass-through, one row.
        assert_eq!(
            label(&ctrl, "h j k l").as_deref(),
            Some("Focus the pane (Neovim-aware)")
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
        assert_eq!(label(&ctrl_shift, "1–9"), None);
        let cmd = held(&k, Context::normal(false), mods("cmd"));
        assert_eq!(label(&cmd, "t").as_deref(), Some("New tab"));
        assert_eq!(label(&cmd, "1–9").as_deref(), Some("Go to tab"));
        // Cmd+0 resets the zoom: not a tab, so its own row.
        assert_eq!(label(&cmd, "0").as_deref(), Some("Reset zoom"));
        assert_eq!(label(&cmd, "/").as_deref(), Some("Keys help"));
        // Ordered by the key alone: letters and digits before symbols, groups last.
        let order: Vec<&str> = ctrl.rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(order, ["1–9", "h j k l", "v", ";", "tab", "g"]);
        let alt_shift = held(&k, Context::normal(false), mods("alt-shift"));
        assert_eq!(
            shown(&alt_shift),
            [("h j k l", "Resize the pane")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        // The arrows: Cmd+Alt focuses, Cmd+Alt+Shift swaps.
        let cmd_alt = held(&k, Context::normal(false), mods("cmd-alt"));
        assert_eq!(
            label(&cmd_alt, "← ↓ ↑ →").as_deref(),
            Some("Focus the pane")
        );
        assert_eq!(label(&cmd_alt, "h").as_deref(), Some("Hide others"));
        let cmd_alt_shift = held(&k, Context::normal(false), mods("cmd-alt-shift"));
        assert_eq!(
            shown(&cmd_alt_shift),
            [("← ↓ ↑ →", "Swap the pane")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn eli_s_tab_digits_after_the_prefix_are_one_row() {
        let w = prefix(&mac(), Context::normal(true), &keys("ctrl-g"));
        assert!(
            w.rows
                .iter()
                .all(|r| !r.key.starts_with(|c: char| c.is_ascii_digit()) || r.key == "1–9"),
            "{:?}",
            shown(&w)
        );
        assert_eq!(w.rows[0].key, "1–9", "where 1 was");
        assert_eq!(
            w.rows[0].what,
            What::Run {
                action: Action::TabSelect(1),
                title: "Go to tab".into()
            }
        );
    }

    #[test]
    fn a_rebound_digit_keeps_its_row_and_splits_the_run() {
        let k = Keymap::from_json(
            r#"{"global": {
                "ctrl-g 1": "tab.select:1", "ctrl-g 2": "tab.select:2", "ctrl-g 3": "tab.select:3",
                "ctrl-g 4": "tab.select:4", "ctrl-g 5": "tab.select:5", "ctrl-g 6": "tab.select:6",
                "ctrl-g 7": "tab.select:7", "ctrl-g 8": "tab.select:8", "ctrl-g 9": "tab.select:9"
            },
            "layout:eli": {"ctrl-g 5": "tab.new"}}"#,
        )
        .unwrap();
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(
            shown(&w),
            [("1–4", "Go to tab"), ("5", "New tab"), ("6–9", "Go to tab"),]
                .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn only_digits_at_their_own_numbers_in_one_family_collapse() {
        let k = Keymap::from_json(
            r#"{"global": {
                "ctrl-g 1": "tab.select:1", "ctrl-g 2": "tab.select:2",
                "ctrl-g 3": "space.select:3", "ctrl-g 4": "space.select:4",
                "ctrl-g 6": "tab.select:6",
                "ctrl-g 7": "tab.select:8", "ctrl-g 8": "tab.select:9",
                "ctrl-g ctrl-1": "tab.select:1", "ctrl-g ctrl-2": "tab.select:2",
                "ctrl-g ctrl-3": "tab.select:3"
            }}"#,
        )
        .unwrap();
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(
            shown(&w),
            [
                ("1–2", "Go to tab"),
                ("3–4", "Go to space"),
                ("6", "Tab 6"),
                ("7", "Tab 8"),
                ("8", "Tab 9"),
                ("ctrl-1–3", "Go to tab"),
            ]
            .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn agent_rows_collapse_as_they_type_and_a_rebound_one_splits_them() {
        let mut agents = String::new();
        for (n, symbol) in (1..=10).zip("!@#$%^&*()".chars()) {
            let digit = n % 10;
            agents += &format!(
                r#""ctrl-g shift-{digit}": "agent.select:{n}", "ctrl-g {symbol}": "agent.select:{n}","#
            );
        }
        let k = Keymap::from_json(&format!(
            r#"{{"global": {{{agents} "ctrl-g ctrl-1": "agent.select:9",
                "ctrl-g ctrl-0": "agent.select:10"}},
                "layout:eli": {{"ctrl-g shift-4": "tab.new", "ctrl-g $": "tab.new"}}}}"#
        ))
        .unwrap();
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(
            shown(&w),
            [
                ("!–#", "Go to agent row"),
                ("$", "New tab"),
                ("%–)", "Go to agent row"),
                ("ctrl-1", "Agent row 9"),
                ("ctrl-0", "Agent row 10"),
            ]
            .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        // With other modifiers, written once.
        let k = Keymap::from_json(
            r#"{"global": {"alt-shift-1": "agent.select:1", "alt-!": "agent.select:1",
                "alt-shift-2": "agent.select:2", "alt-@": "agent.select:2"}}"#,
        )
        .unwrap();
        let w = prefix(&k, Context::normal(false), &[]);
        assert_eq!(label_of(&w, "alt-!–@").as_deref(), Some("Go to agent row"));
        assert_eq!(w.rows.len(), 2, "and the escape hatch: {:?}", shown(&w));
        // With Shift armed, the digits, and 9 and 0 alone written as a pair.
        let k = Keymap::from_json(
            r#"{"global": {"ctrl-g shift-9": "agent.select:9", "ctrl-g shift-0": "agent.select:10"}}"#,
        )
        .unwrap();
        let w = prefix_armed(&k, Context::normal(false), &keys("ctrl-g"), mods("shift"));
        assert_eq!(
            shown(&w),
            [("9 · 0", "Go to agent row")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn hjkl_or_the_arrows_collapse_only_when_all_four_turn_one_action() {
        let k = Keymap::from_json(
            r#"{"global": {
                "alt-h": "pane.go:left", "alt-j": "pane.go:down",
                "alt-k": "pane.go:up", "alt-l": "pane.go:right",
                "alt-left": "pane.resize:left", "alt-down": "pane.resize:down",
                "alt-up": "pane.resize:up", "alt-right": "pane.resize:right",
                "ctrl-h": "pane.go:left", "ctrl-j": "pane.go:down",
                "ctrl-k": "pane.go:up", "ctrl-l": "pane.swap:right",
                "ctrl-left": "pane.go:left", "ctrl-down": "pane.go:down",
                "ctrl-up": "pane.go:up",
                "cmd-h": "pane.go:right", "cmd-j": "pane.go:down",
                "cmd-k": "pane.go:up", "cmd-l": "pane.go:left"
            },
            "layout:eli": {"ctrl-g shift-h": "pane.go:left", "ctrl-g shift-j": "pane.go:down",
                "ctrl-g shift-k": "pane.go:up", "ctrl-g shift-l": "pane.go:right"}}"#,
        )
        .unwrap();
        let alt = held(&k, Context::normal(false), mods("alt"));
        assert_eq!(
            shown(&alt),
            [
                ("h j k l", "Focus the pane"),
                ("← ↓ ↑ →", "Resize the pane")
            ]
            .map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
        // One of the four on another action, or an arrow missing: each keeps its row.
        let ctrl = held(&k, Context::normal(false), mods("ctrl"));
        assert_eq!(
            ctrl.rows.len(),
            8,
            "the seven keys and ctrl-g: {:?}",
            shown(&ctrl)
        );
        assert_eq!(label_of(&ctrl, "l").as_deref(), Some("Swap the pane right"));
        // The four on one action but in other directions don't either.
        let cmd = held(&k, Context::normal(false), mods("cmd"));
        assert_eq!(cmd.rows.len(), 4, "{:?}", shown(&cmd));
        // After the prefix, with its other modifiers written once.
        let w = prefix(&k, Context::normal(false), &keys("ctrl-g"));
        assert_eq!(
            shown(&w),
            [("shift-h j k l", "Focus the pane")].map(|(k, l)| (k.to_owned(), l.to_owned()))
        );
    }

    #[test]
    fn a_group_counts_every_key_of_a_run() {
        let k = Keymap::from_json(
            r#"{"global": {
                "ctrl-g 1": "tab.select:1", "ctrl-g 2": "tab.select:2", "ctrl-g 3": "tab.select:3",
                "ctrl-g t": "tab.new"
            }}"#,
        )
        .unwrap();
        let ctrl = held(&k, Context::normal(false), mods("ctrl"));
        assert_eq!(
            shown(&ctrl),
            [("g", "+4 keymaps")].map(|(k, l)| (k.to_owned(), l.to_owned()))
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
        assert_eq!(label(&ctrl, "l").as_deref(), Some("Clear screen"));
        assert_eq!(label(&ctrl, "t"), None, "ctrl-g ctrl-t is unbound");
        assert_eq!(ctrl.rows.len(), 2);
        // ⌃G then shift: `q` is ctrl-g shift-q, and the digits are the agent rows, one row with
        // 0 for 10 as the key hints write it.
        let shift = shown("shift");
        assert_eq!(shift.title, "ctrl-g shift");
        assert_eq!(label(&shift, "q").as_deref(), Some("Close tab"));
        assert_eq!(label(&shift, "1–9 · 0").as_deref(), Some("Go to agent row"));
        assert_eq!(label(&shift, "1"), None);
        assert_eq!(label(&shift, "0"), None);
        assert_eq!(label(&shift, "s"), None);
        // ⌃G alone: plain keys, and the capitals and symbols the keyboard types with Shift.
        let plain = shown("");
        assert_eq!(plain.title, "ctrl-g");
        assert_eq!(label(&plain, "s").as_deref(), Some("Space picker"));
        assert_eq!(label(&plain, "shift-q").as_deref(), Some("Close tab"));
        assert_eq!(label(&plain, "!–)").as_deref(), Some("Go to agent row"));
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
