use herdr_proto::Terminal;
use herdr_shared::{Displayed, Space, Tab, labels, machine_of};

use crate::action::{Action, AppCommand, Direction, Popup, Split, TerminalAction};
use crate::filter;
use crate::folders::Folder;
use crate::mode::{Menu, MenuIcon, MenuItem, MenuTarget};
use crate::model::Model;
use crate::world::tab_name;

fn space_status(m: &Model, space: &Space) -> Option<Displayed> {
    let addresses: Vec<String> = space.tabs.iter().flat_map(|t| t.root.addresses()).collect();
    m.attention().rollup(addresses.iter().map(String::as_str))
}

fn tab_status(m: &Model, tab: &Tab) -> Option<Displayed> {
    let addresses = tab.root.addresses();
    m.attention().rollup(addresses.iter().map(String::as_str))
}

fn machine_name(id: &str) -> Option<String> {
    machine_of(id).map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceRow {
    pub id: String,
    pub number: Option<usize>,
    pub status: Option<Displayed>,
    pub name: String,
    pub machine: Option<String>,
    pub tabs: usize,
    pub shown: bool,
}

pub fn glyph(status: Option<Displayed>) -> &'static str {
    match status {
        Some(Displayed::Blocked | Displayed::Done) => "●",
        Some(Displayed::Working) => "◐",
        Some(Displayed::Idle) => "○",
        None => "·",
    }
}

pub fn space_branch(m: &Model, space: &Space) -> Option<String> {
    let world = m.world();
    let tab = m.view().selected_tab(world, space)?;
    let pane = m.view().focused_in(tab)?;
    let address = world.address_of(&pane)?;
    world.checkout(address)?.branch.clone()
}

pub fn space_rows(m: &Model, query: &str) -> Vec<SpaceRow> {
    let shown = m.active_space().map(|s| s.id.clone());
    let all: Vec<SpaceRow> = m
        .world()
        .spaces()
        .enumerate()
        .map(|(i, space)| SpaceRow {
            id: space.id.clone(),
            number: (i < 9).then_some(i + 1),
            status: space_status(m, space),
            name: m.world().space_name(space, m.home()),
            machine: machine_name(&space.id),
            tabs: space.tabs.len(),
            shown: shown.as_deref() == Some(space.id.as_str()),
        })
        .collect();
    let fields: Vec<(Option<String>, String)> = m
        .world()
        .spaces()
        .map(|s| {
            (
                space_branch(m, s),
                filter::display_path(&s.folder, m.home()),
            )
        })
        .collect();
    let order = filter::rank(query, &(0..all.len()).collect::<Vec<_>>(), |&i| {
        let row = &all[i];
        let (branch, folder) = &fields[i];
        let others = [branch.clone(), Some(folder.clone()), row.machine.clone()];
        (row.name.clone(), others.into_iter().flatten().collect())
    });
    order.into_iter().map(|i| all[i].clone()).collect()
}

pub fn space_cursor(rows: &[SpaceRow], query: &str) -> usize {
    if !query.trim().is_empty() {
        return 0;
    }
    rows.iter().position(|r| r.shown).unwrap_or(0)
}

pub fn terminal_tab(m: &Model, space: &Space) -> Option<String> {
    let selected = m.view().selected_tab(m.world(), space);
    if let Some(tab) = selected
        && !m.is_hidden_tab(tab)
    {
        return Some(tab.id.clone());
    }
    space
        .tabs
        .iter()
        .find(|t| !m.is_hidden_tab(t))
        .map(|t| t.id.clone())
}

pub fn new_space_rows(m: &Model, query: &str) -> Vec<Folder> {
    m.folder_picker()
        .map(|ns| ns.rows(query))
        .unwrap_or_default()
}

pub fn new_space_pick(m: &Model, query: &str, cursor: usize) -> Option<Action> {
    let ns = m.folder_picker()?;
    Some(Action::NewSpaceIn {
        machine: ns.machine.clone(),
        folder: ns.rows(query).into_iter().nth(cursor).map(|f| f.path),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickerRow {
    Head {
        space: String,
        name: String,
    },
    Tab {
        space: String,
        tab: String,
        name: String,
        status: Option<Displayed>,
        here: bool,
        who: String,
        team: usize,
    },
    Earlier {
        count: usize,
        open: bool,
    },
    NewTab,
    NewSpace(Option<String>),
}

impl PickerRow {
    pub fn pickable(&self) -> bool {
        !matches!(self, PickerRow::Head { .. })
    }

    pub fn action(&self) -> Option<Action> {
        match self {
            PickerRow::Tab { tab, .. } => Some(Action::ShowTab(tab.clone())),
            PickerRow::NewTab => Some(Action::TabNew),
            PickerRow::NewSpace(machine) => Some(Action::SpaceNew(machine.clone())),
            PickerRow::Head { .. } | PickerRow::Earlier { .. } => None,
        }
    }

    pub fn close_item(&self) -> Option<Action> {
        match self {
            PickerRow::Tab { tab, .. } => Some(Action::CloseTabOf(tab.clone())),
            _ => None,
        }
    }
}

pub fn picker_rows(
    m: &Model,
    query: &str,
    earlier: bool,
    program: &dyn Fn(&Terminal) -> String,
) -> Vec<PickerRow> {
    let world = m.world();
    let terms = filter::terms(query);
    let shown_tab = m.shown_tab().map(|t| t.id.clone());
    let live: Vec<&Terminal> = world.live().collect();
    let team = |agents: &[String]| {
        let mut n = 0;
        let mut queue: Vec<String> = agents.to_vec();
        while let Some(a) = queue.pop() {
            for kid in live
                .iter()
                .filter(|t| t.parent.as_deref() == Some(a.as_str()))
            {
                n += 1;
                queue.push(kid.address.clone());
            }
        }
        n
    };
    struct Group {
        head: PickerRow,
        status: Option<Displayed>,
        tabs: Vec<PickerRow>,
    }
    let mut groups: Vec<Group> = Vec::new();
    for space in world.spaces() {
        let name = world.space_name(space, m.home());
        let tabs: Vec<PickerRow> = space
            .tabs
            .iter()
            .filter_map(|tab| {
                let agents: Vec<String> = tab
                    .root
                    .addresses()
                    .into_iter()
                    .filter(|a| world.is_agent(a))
                    .collect();
                let names: Vec<String> = agents
                    .iter()
                    .map(|a| world.terminal(a).map_or_else(|| "agent".into(), program))
                    .collect();
                let tab_label = tab_name(space, tab);
                if !terms.is_empty() {
                    let mut others = vec![name.clone()];
                    others.extend(names.iter().cloned());
                    let others: Vec<&str> = others.iter().map(String::as_str).collect();
                    filter::score(&terms, &tab_label, &others)?;
                }
                Some(PickerRow::Tab {
                    space: space.id.clone(),
                    tab: tab.id.clone(),
                    name: tab_label,
                    status: tab_status(m, tab),
                    here: shown_tab.as_deref() == Some(tab.id.as_str()),
                    who: names.join(" · "),
                    team: team(&agents),
                })
            })
            .collect();
        if tabs.is_empty() {
            continue;
        }
        groups.push(Group {
            head: PickerRow::Head {
                space: space.id.clone(),
                name,
            },
            status: space_status(m, space),
            tabs,
        });
    }
    let (mut busy, quiet): (Vec<Group>, Vec<Group>) =
        groups.into_iter().partition(|g| g.status.is_some());
    busy.sort_by_key(|g| g.status != Some(Displayed::Blocked));
    let mut out = Vec::new();
    let add = |g: Group, out: &mut Vec<PickerRow>| {
        out.push(g.head);
        out.extend(g.tabs);
    };
    for g in busy {
        add(g, &mut out);
    }
    if !quiet.is_empty() {
        out.push(PickerRow::Earlier {
            count: quiet.len(),
            open: earlier,
        });
        if earlier || !terms.is_empty() {
            for g in quiet {
                add(g, &mut out);
            }
        }
    }
    out.push(PickerRow::NewTab);
    out.push(PickerRow::NewSpace(None));
    for (key, machine) in world.machines() {
        if let Some(name) = key
            && machine.reachable()
        {
            out.push(PickerRow::NewSpace(Some(name.clone())));
        }
    }
    out
}

pub fn pickable(rows: &[PickerRow]) -> Vec<&PickerRow> {
    rows.iter().filter(|r| r.pickable()).collect()
}

pub fn picker_cursor(rows: &[PickerRow], query: &str) -> usize {
    let rows = pickable(rows);
    let at = if query.is_empty() {
        rows.iter()
            .position(|r| matches!(r, PickerRow::Tab { here: true, .. }))
    } else {
        rows.iter().position(|r| matches!(r, PickerRow::Tab { .. }))
    };
    at.unwrap_or(0)
}

pub fn avatar(name: &str) -> String {
    let mut chars = name.chars().peekable();
    let Some(first) = chars.next() else {
        return "?".into();
    };
    if !is_pictograph(first) {
        return first.to_uppercase().collect();
    }
    let mut out = String::from(first);
    while let Some(&c) = chars.peek() {
        let joins = c == '\u{200d}';
        if joins || c == '\u{fe0f}' || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c) {
            out.push(c);
            chars.next();
            if joins && let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            break;
        }
    }
    out
}

fn is_pictograph(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}')
}

pub const PALETTE_GROUPS: [&str; 10] = [
    "Recent", "Tab", "Pane", "Space", "Layout", "Terminal", "Agent", "Window", "Mod", "App",
];

pub const PALETTE_RECENT_SHOWN: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteRow {
    pub action: Action,
    pub group: &'static str,
    pub title: String,
    pub head: &'static str,
    pub key: Option<String>,
}

fn entries() -> Vec<(Action, &'static str, String, &'static str)> {
    let dir = |d: Direction| d.as_str();
    let mut list: Vec<(Action, &'static str, String, &'static str)> = vec![
        (
            Action::TabNew,
            "Tab",
            "New tab".into(),
            "tab agent new task",
        ),
        (
            Action::Open(Popup::Picker),
            "Tab",
            "Go to space or tab…".into(),
            "switch jump find picker",
        ),
        (Action::TabRename, "Tab", "Rename tab".into(), "tab"),
        (Action::TabClose, "Tab", "Close tab".into(), "tab kill"),
        (Action::TabNext, "Tab", "Next tab".into(), "tab"),
        (Action::TabPrev, "Tab", "Previous tab".into(), "tab"),
        (
            Action::JumpBack,
            "Tab",
            "Back in the tab jump list".into(),
            "jump history",
        ),
        (
            Action::JumpForward,
            "Tab",
            "Forward in the tab jump list".into(),
            "jump history",
        ),
        (
            Action::PaneSplit(Split::Right),
            "Pane",
            "Split right".into(),
            "vertical",
        ),
        (
            Action::PaneSplit(Split::Down),
            "Pane",
            "Split down".into(),
            "horizontal",
        ),
        (Action::PaneClose, "Pane", "Close pane".into(), "kill"),
        (
            Action::PaneZoom,
            "Pane",
            "Zoom pane".into(),
            "maximize fullscreen",
        ),
    ];
    for d in Direction::ALL {
        list.push((
            Action::PaneGo(d),
            "Pane",
            format!("Focus pane {}", dir(d)),
            "move go",
        ));
    }
    for d in Direction::ALL {
        list.push((
            Action::PaneSwap(d),
            "Pane",
            format!("Swap pane {}", dir(d)),
            "move",
        ));
    }
    list.extend([
        (
            Action::SpaceNew(None),
            "Space",
            "New space".into(),
            "workspace",
        ),
        (
            Action::Open(Popup::NewSpace),
            "Space",
            "New space in a folder…".into(),
            "workspace folder worktree",
        ),
        (
            Action::Open(Popup::SpacePicker),
            "Space",
            "Go to space…".into(),
            "workspace switch picker",
        ),
        (
            Action::SpaceRename,
            "Space",
            "Rename space".into(),
            "workspace",
        ),
        (
            Action::SpaceClose,
            "Space",
            "Close space".into(),
            "workspace kill",
        ),
        (Action::SpaceNext, "Space", "Next space".into(), "workspace"),
        (
            Action::SpacePrev,
            "Space",
            "Previous space".into(),
            "workspace",
        ),
        (
            Action::App(AppCommand::LayoutSwitch),
            "Layout",
            "Next layout".into(),
            "look switch",
        ),
        (
            Action::App(AppCommand::ToggleSidebar),
            "Layout",
            "Toggle sidebar".into(),
            "agents panel hide show",
        ),
        (
            Action::Terminal(TerminalAction::Copy),
            "Terminal",
            "Copy".into(),
            "clipboard",
        ),
        (
            Action::Terminal(TerminalAction::Paste),
            "Terminal",
            "Paste".into(),
            "clipboard",
        ),
        (
            Action::Terminal(TerminalAction::PasteImage),
            "Terminal",
            "Paste an image".into(),
            "clipboard picture",
        ),
        (
            Action::Terminal(TerminalAction::SelectAll),
            "Terminal",
            "Select all".into(),
            "selection",
        ),
        (
            Action::Terminal(TerminalAction::Search),
            "Terminal",
            "Find in screen and scrollback".into(),
            "search",
        ),
        (
            Action::CopyMode,
            "Terminal",
            "Copy mode".into(),
            "vim select keyboard",
        ),
        (Action::AgentNext, "Agent", "Next agent".into(), ""),
        (Action::AgentPrev, "Agent", "Previous agent".into(), ""),
        (
            Action::Open(Popup::AgentJump),
            "Agent",
            "Jump to an agent by label".into(),
            "jump",
        ),
        (
            Action::Open(Popup::AgentMachines),
            "Agent",
            "Machine filter".into(),
            "machines hide show",
        ),
        (
            Action::Open(Popup::PrFinder),
            "Agent",
            "Find a PR's agent".into(),
            "pull request github",
        ),
        (
            Action::Review,
            "Agent",
            "Review view".into(),
            "diff changes",
        ),
        (
            Action::App(AppCommand::CloseWindow),
            "Window",
            "Close window".into(),
            "terminals keep running",
        ),
        (
            Action::Open(Popup::Settings),
            "App",
            "Settings".into(),
            "preferences options config look font theme keys",
        ),
        (
            Action::Open(Popup::Machines),
            "App",
            "Machines".into(),
            "ssh remote servers login connect rename remove status",
        ),
        (
            Action::Open(Popup::MachineAdd),
            "App",
            "Add a machine".into(),
            "ssh remote server new",
        ),
        (
            Action::Open(Popup::Help),
            "App",
            "Keys".into(),
            "keybindings shortcuts help",
        ),
        (
            Action::App(AppCommand::ZoomIn),
            "App",
            "Zoom in".into(),
            "bigger font size",
        ),
        (
            Action::App(AppCommand::ZoomOut),
            "App",
            "Zoom out".into(),
            "smaller font size",
        ),
        (
            Action::App(AppCommand::ZoomReset),
            "App",
            "Reset zoom".into(),
            "font size",
        ),
        (
            Action::App(AppCommand::Update),
            "App",
            "Update Horde".into(),
            "update now upgrade new version release install restart",
        ),
        (
            Action::App(AppCommand::Quit),
            "App",
            "Quit Horde".into(),
            "exit",
        ),
    ]);
    list
}

pub fn palette_rows(m: &Model, query: &str) -> Vec<PaletteRow> {
    let keys = crate::help::rows(m.keymap());
    let key = |action: &Action| {
        let name = action.name()?;
        keys.iter()
            .find(|r| r.name == name && r.section.is_none())
            .and_then(|r| r.keys.first().cloned())
    };
    let recent = &m.view().palette;
    let rank_of = |action: &Action| {
        action
            .name()
            .and_then(|n| recent.iter().position(|r| *r == n))
    };
    let row = |(action, group, title, _): &(Action, &'static str, String, &str), head| PaletteRow {
        key: key(action),
        action: action.clone(),
        group,
        title: title.clone(),
        head,
    };
    let all = entries();
    if query.trim().is_empty() {
        let mut recent_rows: Vec<(usize, &_)> = all
            .iter()
            .filter_map(|e| rank_of(&e.0).map(|r| (r, e)))
            .collect();
        recent_rows.sort_by_key(|(r, _)| *r);
        recent_rows.truncate(PALETTE_RECENT_SHOWN);
        let shown: Vec<&Action> = recent_rows.iter().map(|(_, e)| &e.0).collect();
        let mut out: Vec<PaletteRow> = recent_rows.iter().map(|(_, e)| row(e, "Recent")).collect();
        for group in &PALETTE_GROUPS[1..] {
            out.extend(
                all.iter()
                    .filter(|e| e.1 == *group && !shown.contains(&&e.0))
                    .map(|e| row(e, e.1)),
            );
        }
        return out;
    }
    let mut ordered: Vec<&_> = all.iter().collect();
    ordered.sort_by_key(|e| rank_of(&e.0).unwrap_or(usize::MAX));
    filter::rank(query, &ordered, |e| {
        let name = e.0.name().unwrap_or_default();
        (e.2.clone(), vec![e.1.to_owned(), name, e.3.to_owned()])
    })
    .into_iter()
    .map(|i| row(ordered[i], ordered[i].1))
    .collect()
}

pub fn terminal_menu(m: &Model, pane: &str) -> Option<Menu> {
    let world = m.world();
    let in_tab = world
        .tab_of(pane)
        .is_some_and(|t| t.root.find(pane).is_some());
    let record = world.address_of(pane).and_then(|a| world.terminal(a));
    if !in_tab && record.is_none() {
        return None;
    }
    let items = terminal_items(m, in_tab.then_some(pane), record);
    Some(Menu::new(MenuTarget::Pane(pane.to_owned()), items, 220.0))
}

pub fn peek_menu(m: &Model) -> Option<Menu> {
    let record = m.world().terminal(m.peeked()?)?;
    let items = terminal_items(m, None, Some(record));
    Some(Menu::new(
        MenuTarget::Terminal(record.address.clone()),
        items,
        220.0,
    ))
}

fn terminal_items(m: &Model, pane: Option<&str>, record: Option<&Terminal>) -> Vec<MenuItem> {
    let world = m.world();
    let on = |pane: &str, action: Action| vec![Action::FocusPane(pane.into()), action];
    let mut items = Vec::new();
    if let Some(pane) = pane {
        items.extend([
            MenuItem::new(
                "Rename",
                MenuIcon::Rename,
                vec![Action::RenamePaneOf(pane.into())],
            ),
            MenuItem::new(
                "Split right",
                MenuIcon::SplitRight,
                on(pane, Action::PaneSplit(Split::Right)),
            )
            .hint(Action::PaneSplit(Split::Right)),
            MenuItem::new(
                "Split down",
                MenuIcon::SplitDown,
                on(pane, Action::PaneSplit(Split::Down)),
            )
            .hint(Action::PaneSplit(Split::Down)),
            MenuItem::new("Zoom", MenuIcon::Zoom, on(pane, Action::PaneZoom))
                .hint(Action::PaneZoom),
        ]);
    }
    if let Some(record) = record {
        let to_program = labels::right_click_to_program(&record.labels);
        let label = if to_program {
            "Use Herdr right-click menu"
        } else {
            "Send right-clicks to pane"
        };
        items.push(MenuItem::new(
            label,
            MenuIcon::Terminal,
            vec![Action::RightClicks {
                terminal: record.address.clone(),
                to_program: !to_program,
            }],
        ));
        let parent = record.parent.as_deref().and_then(|p| world.terminal(p));
        if let Some(parent) = parent {
            let name = parent
                .name
                .clone()
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| parent.address.clone());
            items.push(MenuItem::new(
                format!("Send back to {name}"),
                MenuIcon::Terminal,
                vec![Action::Park(record.address.clone())],
            ));
        }
    }
    if let Some(pane) = pane {
        items.push(
            MenuItem::new("Close pane", MenuIcon::Close, on(pane, Action::PaneClose))
                .hint(Action::PaneClose),
        );
    }
    items
}
