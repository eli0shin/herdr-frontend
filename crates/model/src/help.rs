// Portions of this file are ported from Herdr app (https://github.com/herdrdev/herdr-app at
// v0.1.18, 9a9ae13d998e6ed74c76e8eb13bdeb2e1420f50c), licensed under the Apache License 2.0
// (assets/programs/LICENSE-herdr-app.txt), and were modified for herdr-frontend. See
// THIRD-PARTY-NOTICES.md.

//! The keys help (`cmd-/`, `feature-inventory.md` §10): every binding that can run, grouped as
//! Herdr app's help groups them (spaces, tabs, panes, agents, terminal, window), with the keys
//! of non-global sections labelled, and filtered by typing. Built from the [`Keymap`], so a key
//! file's changes show at once.

use crate::action::{
    Action, AppCommand, CopyAction, Direction, Popup, PopupAction, Split, TerminalAction,
};
use crate::keys::{Chord, Context, Keymap};

/// The help's groups, in the order they show.
pub const GROUPS: [&str; 8] = [
    "spaces",
    "tabs",
    "panes",
    "agents",
    "terminal",
    "window",
    "popups",
    "copy mode",
];

/// The keys help's label for keys that do something else on the review: the machine filter's
/// open "Review on" there.
pub const REVIEW_SECTION: &str = "on the review";

/// One action and the keys that run it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpRow {
    /// One of [`GROUPS`].
    pub group: &'static str,
    /// The key file section, for keys outside `global` and `layout:eli`: `terminal`, `popup`,
    /// `copy`; or [`REVIEW_SECTION`] for the keys that do something else on the review.
    pub section: Option<&'static str>,
    pub title: String,
    /// The command name ([`Action::name`]).
    pub name: String,
    /// Each sequence, in Eli's syntax.
    pub keys: Vec<String>,
}

impl HelpRow {
    /// Whether the row shows for a typed filter: it is in the title, the command name, the
    /// group, the section or one of the keys (any case), as Herdr app's help filters.
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        let has = |field: &str| field.to_lowercase().contains(&query);
        has(&self.title)
            || has(&self.name)
            || has(self.group)
            || self.section.is_some_and(has)
            || self.keys.iter().any(|k| has(k))
    }
}

/// The rows for every action a binding runs, in [`GROUPS`] order. Bindings to `"terminal"` and
/// `global` keys `layout:eli` overrides are left out.
pub fn rows(keymap: &Keymap) -> Vec<HelpRow> {
    let mut rows: Vec<HelpRow> = Vec::new();
    for b in keymap.effective() {
        let Some(action) = &b.action else { continue };
        let Some(name) = action.name() else { continue };
        let section = match b.context {
            Context::Global | Context::Layout => None,
            other => Some(other.section()),
        };
        let keys = sequence(&b.keys);
        match rows
            .iter_mut()
            .find(|r| r.name == name && r.section == section)
        {
            Some(row) => {
                if !row.keys.contains(&keys) {
                    row.keys.push(keys);
                }
            }
            None => rows.push(HelpRow {
                group: group(action, b.context),
                section,
                title: title(action),
                name,
                keys: vec![keys],
            }),
        }
    }
    // On the review, the machine filter's keys open "Review on" ([`crate::review`]).
    let filter = Action::Open(Popup::AgentMachines);
    let mut on_review: Vec<String> = Vec::new();
    for b in keymap.effective() {
        let normal = matches!(
            b.context,
            Context::Global | Context::Layout | Context::Terminal
        );
        let keys = sequence(&b.keys);
        if normal && b.action.as_ref() == Some(&filter) && !on_review.contains(&keys) {
            on_review.push(keys);
        }
    }
    if !on_review.is_empty() {
        let review_on = Action::Open(Popup::ReviewOn);
        rows.push(HelpRow {
            group: group(&review_on, Context::Global),
            section: Some(REVIEW_SECTION),
            title: title(&review_on),
            name: review_on.name().unwrap_or_default(),
            keys: on_review,
        });
    }
    for row in &mut rows {
        row.keys.sort_by_key(|k| key_order(k));
    }
    rows.sort_by(|a, b| order(a).cmp(&order(b)));
    rows
}

/// The rows a filter leaves.
pub fn filtered<'a>(rows: &'a [HelpRow], query: &str) -> Vec<&'a HelpRow> {
    rows.iter().filter(|r| r.matches(query)).collect()
}

/// The key shown beside a command that runs `action` (a context menu's items; the palette's
/// rows take the same key from [`rows`]): its first `global` or `layout:eli` key in
/// [`key_order`], so its prefix sequence when it has one (`ctrl-g t`, not `cmd-t`).
pub fn hint(keymap: &Keymap, action: &Action) -> Option<String> {
    keymap
        .effective()
        .filter(|b| matches!(b.context, Context::Global | Context::Layout))
        .filter(|b| b.action.as_ref() == Some(action))
        .map(|b| sequence(&b.keys))
        .min_by_key(|k| key_order(k))
}

/// The order a command's keys show in, wherever keys are shown (the keys help, the palette,
/// menus): sequences first, as Eli drives almost everything by his prefix (`ctrl-g t` before
/// `cmd-t`), then single keys; alphabetically within each.
fn key_order(keys: &str) -> (bool, String) {
    (!keys.contains(' '), keys.to_owned())
}

/// A sequence in Eli's syntax: `ctrl-g s`.
pub fn sequence(keys: &[Chord]) -> String {
    keys.iter()
        .map(Chord::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Rows sort by group, section, then command name with its number read as a number
/// (`tab.select:2` before `tab.select:10`).
fn order(row: &HelpRow) -> (usize, Option<&'static str>, String, u32) {
    let group = GROUPS.iter().position(|g| *g == row.group).unwrap_or(0);
    let split = row.name.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = row.name[split.len()..].parse().unwrap_or(0);
    (group, row.section, split.to_owned(), number)
}

/// Which help group an action is in.
fn group(action: &Action, context: Context) -> &'static str {
    match context {
        Context::Popup => return "popups",
        Context::Copy => return "copy mode",
        Context::Terminal => return "terminal",
        Context::Global | Context::Layout => {}
    }
    match action {
        Action::SpaceNew(_)
        | Action::SpaceNext
        | Action::SpacePrev
        | Action::SpaceSelect(_)
        | Action::SpaceRename
        | Action::SpaceClose
        | Action::Open(Popup::SpacePicker | Popup::NewSpace) => "spaces",
        Action::TabNew
        | Action::TabClose
        | Action::TabNext
        | Action::TabPrev
        | Action::TabSelect(_)
        | Action::TabRename
        | Action::JumpBack
        | Action::JumpForward
        | Action::Open(Popup::Picker) => "tabs",
        Action::PaneSplit(_)
        | Action::PaneClose
        | Action::PaneZoom
        | Action::PaneGo(_)
        | Action::PaneNavigate(_)
        | Action::PaneSwap(_)
        | Action::PaneResize(_) => "panes",
        Action::AgentNext
        | Action::AgentPrev
        | Action::AgentSelect(_)
        | Action::Review
        | Action::Open(
            Popup::AgentJump
            | Popup::AgentMachines
            | Popup::PrFinder
            | Popup::SortMenu
            | Popup::ReviewOn,
        ) => "agents",
        Action::Terminal(_) | Action::CopyMode => "terminal",
        Action::Popup(_) | Action::AgentJumpKey(_) => "popups",
        Action::Copy(_) => "copy mode",
        _ => "window",
    }
}

/// What an action does, in a few words (§22's "What" column).
pub fn title(action: &Action) -> String {
    let dir = |d: &Direction| d.as_str();
    match action {
        Action::App(command) => match command {
            AppCommand::Quit => "Quit",
            AppCommand::Hide => "Hide app",
            AppCommand::HideOthers => "Hide others",
            AppCommand::Reset => "Escape hatch: default keys",
            AppCommand::ZoomIn => "Zoom in",
            AppCommand::ZoomOut => "Zoom out",
            AppCommand::ZoomReset => "Reset zoom",
            AppCommand::ToggleSidebar => "Toggle sidebar",
            AppCommand::LayoutSwitch => "Next layout",
            AppCommand::CloseWindow => "Close window (terminals keep running)",
            AppCommand::Maximize => "Maximize window",
            AppCommand::Update => "Update Horde",
        }
        .into(),
        Action::Open(popup) => match popup {
            Popup::Palette => "Command palette",
            Popup::Settings => "Settings",
            Popup::Help => "Keys help",
            Popup::Picker => "Tab and agent picker",
            Popup::SpacePicker => "Space picker",
            Popup::NewSpace => "New space in a picked folder",
            Popup::AgentMachines => "Machine filter",
            Popup::PrFinder => "Find a PR's agent",
            Popup::AgentJump => "Jump to an agent by label",
            Popup::SortMenu => "Sort agents",
            Popup::Machines => "Machines",
            Popup::MachineAdd => "Add a machine",
            Popup::ReviewOn => "Review on",
        }
        .into(),
        Action::CopyMode => "Copy mode".into(),
        Action::Review => "Review view / back".into(),
        Action::TabNew | Action::NewTabIn(_) => "New tab".into(),
        Action::TabMenu(_) => "Tab menu".into(),
        Action::TabClose => "Close tab".into(),
        Action::TabNext => "Next tab / next agent on an agent's tab".into(),
        Action::TabPrev => "Previous tab / previous agent".into(),
        Action::TabSelect(n) => format!("Tab {n}"),
        Action::TabRename => "Rename tab".into(),
        Action::JumpBack => "Back in the tab jump list".into(),
        Action::JumpForward => "Forward in the tab jump list".into(),
        Action::SpaceNew(None) => "New space".into(),
        Action::SpaceNew(Some(machine)) => format!("New space on {machine}"),
        Action::ShowSpace(_) => "Go to a space".into(),
        Action::FromPalette(action) => title(action),
        Action::RenamePaneOf(_) => "Rename pane".into(),
        Action::RightClicks { to_program, .. } => if *to_program {
            "Send right-clicks to the pane"
        } else {
            "Use the right-click menu"
        }
        .into(),
        Action::Park(_) => "Send back to its parent".into(),
        Action::EditFile(_) => "Edit a settings file".into(),
        Action::NewSpaceIn { machine: None, .. } => "New space in a folder".into(),
        Action::NewSpaceIn {
            machine: Some(machine),
            ..
        } => format!("New space on {machine} in a folder"),
        Action::Machine(m) => match m {
            crate::machines::MachineAction::Menu(name) => format!("{name}'s menu"),
            crate::machines::MachineAction::Connect(name) => format!("Connect to {name}"),
            crate::machines::MachineAction::Rename(name) => format!("Rename {name}"),
            crate::machines::MachineAction::Remove(name) => format!("Remove {name}"),
            crate::machines::MachineAction::Add(target) => format!("Add {target}"),
        },
        Action::CopyText(_) => "Copy a command".into(),
        Action::SpaceNext => "Next space".into(),
        Action::SpacePrev => "Previous space".into(),
        Action::SpaceSelect(n) => format!("Space {n}"),
        Action::SpaceRename => "Rename space".into(),
        Action::SpaceClose => "Close space".into(),
        Action::AgentNext => "Next agent".into(),
        Action::AgentPrev => "Previous agent".into(),
        Action::AgentSelect(n) => format!("Agent row {n}"),
        Action::PaneSplit(Split::Right) => "Split right".into(),
        Action::PaneSplit(Split::Down) => "Split down".into(),
        Action::PaneClose => "Close pane".into(),
        Action::PaneZoom => "Zoom pane".into(),
        Action::PaneGo(d) => format!("Focus the pane {}", dir(d)),
        Action::PaneNavigate(d) => format!("Focus the pane {} (Neovim-aware)", dir(d)),
        Action::PaneSwap(d) => format!("Swap the pane {}", dir(d)),
        Action::PaneResize(d) => format!("Resize the pane {}", dir(d)),
        Action::Terminal(t) => match t {
            TerminalAction::Search => "Find in screen and scrollback".into(),
            TerminalAction::Copy => "Copy the selection".into(),
            TerminalAction::Paste => "Paste".into(),
            TerminalAction::PasteImage => "Paste an image".into(),
            TerminalAction::SelectAll => "Select all".into(),
            TerminalAction::Send(text) => send_title(text),
        },
        Action::Popup(p) => match p {
            PopupAction::Up => "Up",
            PopupAction::Down => "Down",
            PopupAction::Choose => "Choose",
            PopupAction::Close => "Close",
            PopupAction::Toggle => "Show or hide",
            PopupAction::CloseItem => "Close the selected item",
            PopupAction::PageUp => "Page up",
            PopupAction::PageDown => "Page down",
            PopupAction::Query(_) => "Filter",
        }
        .into(),
        Action::Copy(c) => match c {
            CopyAction::Escape => "Drop the selection, else leave".into(),
            CopyAction::Yank => "Copy and leave".into(),
            CopyAction::Quit => "Leave".into(),
            other => other.as_str().replace('_', " "),
        },
        other => other.to_string(),
    }
}

/// A `send:<text>` binding's title: what Eli's sequences do in the shell, else "Send" and the
/// keys that type the text ([`typed_keys`]).
fn send_title(text: &str) -> String {
    match text {
        "\u{c}" => "Clear screen".into(),
        "\u{1b}b" => "Word back".into(),
        "\u{1b}f" => "Word forward".into(),
        "\u{17}" => "Delete word".into(),
        "\u{1}" => "Line start".into(),
        "\u{5}" => "Line end".into(),
        "\u{15}" => "Delete to line start".into(),
        _ => format!("Send {}", typed_keys(text)),
    }
}

/// The keys that type `text`, in the key hints' style: a control byte as its key (`ctrl-l`,
/// `esc`, `tab`, `enter`, `backspace`), a run of printable text as itself, each apart.
fn typed_keys(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run = String::new();
    for c in text.chars() {
        let key = match c {
            '\t' => "tab".to_owned(),
            '\r' => "enter".to_owned(),
            '\u{1b}' => "esc".to_owned(),
            '\u{7f}' => "backspace".to_owned(),
            '\u{0}' => "ctrl-space".to_owned(),
            '\u{1}'..='\u{1a}' => format!("ctrl-{}", char::from(b'a' + c as u8 - 1)),
            '\u{1c}'..='\u{1f}' => format!("ctrl-{}", char::from(b'\\' + (c as u8 - 0x1c))),
            c if c.is_control() => format!("U+{:04X}", c as u32),
            c => {
                run.push(c);
                continue;
            }
        };
        if !run.is_empty() {
            parts.push(std::mem::take(&mut run));
        }
        parts.push(key);
    }
    if !run.is_empty() {
        parts.push(run);
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row<'a>(rows: &'a [HelpRow], name: &str, section: Option<&str>) -> &'a HelpRow {
        rows.iter()
            .find(|r| r.name == name && r.section == section)
            .unwrap_or_else(|| panic!("no row {name} {section:?}"))
    }

    #[test]
    fn hints_are_the_prefix_key_else_another() {
        let keys = Keymap::eli();
        let hint = |action: Action| hint(&keys, &action);
        assert_eq!(hint(Action::TabRename).as_deref(), Some("ctrl-g r"));
        assert_eq!(hint(Action::TabNew).as_deref(), Some("ctrl-g t"));
        assert_eq!(hint(Action::TabClose).as_deref(), Some("ctrl-g shift-q"));
        // `layout:eli` binds ctrl-g n and ctrl-g p to the next and previous tab.
        assert_eq!(hint(Action::TabNext).as_deref(), Some("ctrl-g n"));
        assert_eq!(hint(Action::TabPrev).as_deref(), Some("ctrl-g p"));
        assert_eq!(
            hint(Action::Open(Popup::NewSpace)).as_deref(),
            Some("ctrl-g ctrl-s")
        );
        // No prefix key: the other one.
        assert_eq!(hint(Action::SpaceRename).as_deref(), Some("shift-f2"));
        assert_eq!(hint(Action::PaneZoom).as_deref(), Some("cmd-shift-enter"));
        // Keys outside `global` and `layout:eli` aren't hints.
        assert_eq!(hint(Action::Terminal(TerminalAction::Copy)), None);
        assert_eq!(hint(Action::RenameTabOf("tb1".into())), None);
    }

    /// Eli's macOS keys, whatever this platform's default is: the rows below are its table's.
    fn mac() -> Keymap {
        Keymap::from_json(crate::keys::ELI_MAC_KEYS).unwrap()
    }

    #[test]
    fn rows_list_each_action_once_with_all_its_keys() {
        let rows = rows(&mac());
        let new_tab = row(&rows, "tab.new", None);
        assert_eq!(new_tab.keys, ["ctrl-g t", "cmd-t"], "the prefix key first");
        assert_eq!(new_tab.group, "tabs");
        assert_eq!(new_tab.title, "New tab");
        // `global` and `layout:eli` both bind ctrl-tab to the next tab: one row, one key.
        let next = row(&rows, "tab.next", None);
        assert_eq!(next.keys, ["ctrl-g n", "cmd-shift-]", "ctrl-tab"]);
        let help = row(&rows, "popup.help", None);
        assert_eq!(help.keys, ["cmd-/", "cmd-shift-/"]);
        assert_eq!(help.group, "window");
    }

    #[test]
    fn keys_layout_eli_overrides_show_only_under_its_action() {
        let rows = rows(&mac());
        assert_eq!(row(&rows, "pane.navigate:left", None).keys, ["ctrl-h"]);
        assert_eq!(row(&rows, "pane.go:left", None).keys, ["cmd-alt-left"]);
    }

    #[test]
    fn other_sections_are_labelled_and_grouped_by_their_section() {
        let rows = rows(&Keymap::eli());
        let clear = row(&rows, "send:\u{c}", Some("terminal"));
        assert_eq!(clear.keys, ["ctrl-g ctrl-l"]);
        assert_eq!(clear.group, "terminal");
        assert_eq!(clear.title, "Clear screen");
        let escape = row(&rows, "copy_mode.escape", Some("copy"));
        assert_eq!(escape.group, "copy mode");
        assert_eq!(escape.keys, ["escape"]);
    }

    #[test]
    fn the_machine_filters_keys_are_review_on_on_the_review() {
        let rows = rows(&Keymap::eli());
        let review_on = row(&rows, "popup.review-on", Some(REVIEW_SECTION));
        assert_eq!(review_on.keys, ["ctrl-g /"]);
        assert_eq!(review_on.title, "Review on");
        assert_eq!(review_on.group, "agents");
        assert_eq!(row(&rows, "popup.agent-machines", None).keys, ["ctrl-g /"]);
        // A key file without the machine filter has no "Review on" row either.
        let k = Keymap::from_json(r#"{"global": {"cmd-k": "tab.new"}}"#).unwrap();
        assert!(super::rows(&k).iter().all(|r| r.name != "popup.review-on"));
    }

    #[test]
    fn eli_send_bindings_say_what_they_do() {
        let rows = rows(&mac());
        for (key, name, title) in [
            ("ctrl-g ctrl-l", "send:\u{c}", "Clear screen"),
            ("alt-left", "send:\u{1b}b", "Word back"),
            ("alt-right", "send:\u{1b}f", "Word forward"),
            ("alt-backspace", "send:\u{17}", "Delete word"),
            ("cmd-left", "send:\u{1}", "Line start"),
            ("cmd-right", "send:\u{5}", "Line end"),
            ("cmd-backspace", "send:\u{15}", "Delete to line start"),
        ] {
            let row = row(&rows, name, Some("terminal"));
            assert_eq!(row.keys, [key]);
            assert_eq!(row.title, title);
        }
        let linux = Keymap::from_json(crate::keys::ELI_LINUX_KEYS).unwrap();
        for row in super::rows(&linux).iter().chain(&rows) {
            assert!(!row.title.contains('\\'), "{row:?}");
        }
    }

    #[test]
    fn other_sends_are_titled_with_the_keys_that_type_them() {
        let send = |text: &str| title(&Action::Terminal(TerminalAction::Send(text.into())));
        assert_eq!(send("\u{b}"), "Send ctrl-k");
        assert_eq!(send("\u{1b}d"), "Send esc d");
        assert_eq!(send("\u{1b}"), "Send esc");
        assert_eq!(send("ls -la\r"), "Send ls -la enter");
        assert_eq!(send("\u{3}\u{3}"), "Send ctrl-c ctrl-c");
        assert_eq!(send("a\tb\u{7f}"), "Send a tab b backspace");
        assert_eq!(send("\u{0}\u{1c}\u{1f}"), "Send ctrl-space ctrl-\\ ctrl-_");
        assert_eq!(send("\u{1b}[A"), "Send esc [A");
        assert_eq!(send("\u{9b}"), "Send U+009B");
        assert_eq!(send("é"), "Send é");
    }

    #[test]
    fn rows_come_in_group_order_and_numbers_count() {
        let rows = rows(&Keymap::eli());
        let groups: Vec<usize> = rows
            .iter()
            .map(|r| GROUPS.iter().position(|g| *g == r.group).unwrap())
            .collect();
        assert!(groups.windows(2).all(|w| w[0] <= w[1]), "{groups:?}");
        let agents: Vec<&str> = rows
            .iter()
            .filter(|r| r.name.starts_with("agent.select:"))
            .map(|r| r.name.as_str())
            .collect();
        assert_eq!(agents.first(), Some(&"agent.select:1"));
        assert_eq!(agents.last(), Some(&"agent.select:10"));
    }

    #[test]
    fn typing_filters_by_every_word_over_titles_names_and_keys() {
        let rows = rows(&Keymap::eli());
        let names = |q: &str| -> Vec<String> {
            filtered(&rows, q)
                .into_iter()
                .map(|r| r.name.clone())
                .collect()
        };
        assert_eq!(
            names("ctrl-g /"),
            ["popup.agent-machines", "popup.review-on"]
        );
        assert_eq!(names("Space PICKER"), ["popup.space-picker"]);
        assert_eq!(names("split:right"), ["pane.split:right"]);
        // A key's start finds every key it begins.
        let prefix = names("ctrl-g s");
        assert!(prefix.contains(&"popup.space-picker".to_owned()));
        assert!(prefix.contains(&"tab.close".to_owned()), "ctrl-g shift-q");
        assert!(names("tab").len() > 10);
        assert!(names("nothing like this").is_empty());
        assert_eq!(filtered(&rows, "").len(), rows.len());
    }

    #[test]
    fn a_key_file_change_shows_in_the_rows() {
        let k = Keymap::from_json(
            r#"{"global": {"cmd-k": "tab.new"}, "terminal": {"ctrl-h": "terminal"}}"#,
        )
        .unwrap();
        let rows = rows(&k);
        assert_eq!(row(&rows, "tab.new", None).keys, ["cmd-k"]);
        // The built-in escape hatch is listed; the pass-through isn't.
        assert_eq!(
            row(&rows, "app.reset", None).keys,
            ["ctrl-alt-shift-escape"]
        );
        assert_eq!(rows.len(), 2);
    }
}
