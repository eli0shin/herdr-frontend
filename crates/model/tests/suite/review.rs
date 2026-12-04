//! Review on another machine (`docs/review-and-peek.md` "Review on another machine"): the
//! "Review on" dropdown `ctrl-g /` opens on the review, where a review starts on a machine with
//! none running, and `cmd-r` opening the review of the machine last reviewed, across a restart.

use crate::support;

use herdr_proto::types::{MachineState, MachineView};
use herdr_proto::{StatusState, TerminalState};
use model::machines::Line;
use model::review::{MachineRow, REVIEW_ARGV, REVIEW_NAME, machine_rows};
use model::which_key::What;
use model::{Action, Event, Model, Popup, PopupState, REVIEW_LABEL, View};
use support::*;

fn machine(name: &str, state: MachineState) -> MachineView {
    let mut view = MachineView {
        state,
        ..Default::default()
    };
    view.machine.name = name.into();
    view
}

fn review(address: &str) -> herdr_proto::Terminal {
    let mut t = shell(address, "/home/me/code/one");
    t.labels.insert(REVIEW_LABEL.into(), "1".into());
    t
}

/// This computer: sp1 (tb1: p1 t1, tb3: p3 the review t3). devbox: sp8 (tb8: p8 t8) and sp9
/// (tb9: p9 t9). omarchy is connected and has no space; nothing runs a review on either.
fn world() -> Core {
    let mut core = Core::new(
        doc(vec![space(
            "sp1",
            vec![
                tab("tb1", vec![pane("p1", "t1")]),
                tab("tb3", vec![pane("p3", "t3")]),
            ],
        )]),
        vec![
            shell("t1", "/home/me/code/one"),
            review("t3"),
            shell("devbox/t8", "/srv"),
            shell("devbox/t9", "/srv/api"),
        ],
    );
    core.docs.insert(
        Some("devbox".into()),
        (
            doc(vec![
                space("sp8", vec![tab("tb8", vec![pane("p8", "t8")])]),
                space("sp9", vec![tab("tb9", vec![pane("p9", "t9")])]),
            ]),
            1,
        ),
    );
    core.docs.insert(Some("omarchy".into()), (doc(vec![]), 1));
    core
}

fn machines() -> Event {
    Event::Machines(vec![
        machine("devbox", MachineState::Connected),
        machine("omarchy", MachineState::Connected),
    ])
}

fn connected_with_machines(core: &mut Core) -> Model {
    let mut m = connected(core);
    drive(&mut m, core, machines());
    m
}

fn open_popup(m: &Model) -> Option<Popup> {
    m.mode().popup().and_then(PopupState::popup)
}

/// Picks `machine`'s row in the open "Review on" with J/K and Enter, as a person would.
fn pick(m: &mut Model, core: &mut Core, machine: Option<&str>) {
    let rows = machine_rows(m);
    let to = rows
        .iter()
        .position(|r| r.machine.as_deref() == machine)
        .expect("a row for the machine");
    let Some(PopupState::List(list)) = m.mode().popup() else {
        panic!("Review on isn't open");
    };
    let from = list.cursor;
    for _ in from..to {
        key(m, core, "j", false);
    }
    for _ in to..from {
        key(m, core, "k", false);
    }
    key(m, core, "enter", false);
}

#[test]
fn ctrl_g_slash_on_the_review_opens_review_on_and_elsewhere_the_machine_filter() {
    let mut core = world();
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "ctrl-g /", true);
    assert_eq!(open_popup(&m), Some(Popup::AgentMachines), "off the review");
    key(&mut m, &mut core, "escape", false);
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t3"));
    assert!(m.on_review());
    key(&mut m, &mut core, "ctrl-g /", true);
    assert_eq!(open_popup(&m), Some(Popup::ReviewOn));
    // This computer, then each machine, with its line; the cursor on the review shown.
    let row = |machine: Option<&str>, label: &str, current: bool| MachineRow {
        machine: machine.map(str::to_owned),
        label: label.into(),
        line: Line::Up,
        current,
    };
    assert_eq!(
        machine_rows(&m),
        [
            row(None, "This computer", true),
            row(Some("devbox"), "devbox", false),
            row(Some("omarchy"), "omarchy", false),
        ]
    );
    let Some(PopupState::List(list)) = m.mode().popup() else {
        panic!("a list");
    };
    assert_eq!((list.cursor, list.rows), (0, 3));
    // J and K wrap, Q closes.
    key(&mut m, &mut core, "k", false);
    let Some(PopupState::List(list)) = m.mode().popup() else {
        panic!("a list");
    };
    assert_eq!(list.cursor, 2);
    key(&mut m, &mut core, "q", false);
    assert_eq!(open_popup(&m), None);
    // A machine that isn't up says so.
    drive(
        &mut m,
        &mut core,
        Event::Machines(vec![
            machine("devbox", MachineState::NeedsLogin),
            machine("omarchy", MachineState::Connecting),
        ]),
    );
    let lines: Vec<Line> = machine_rows(&m).iter().map(|r| r.line).collect();
    assert_eq!(lines, [Line::Up, Line::Down, Line::Connecting]);
}

#[test]
fn which_key_names_the_slash_on_the_review_review_on() {
    let mut core = world();
    let mut m = connected_with_machines(&mut core);
    let slash = |m: &Model| {
        m.which_key()
            .unwrap()
            .rows
            .into_iter()
            .find(|r| r.key == "/")
            .map(|r| r.what)
    };
    key(&mut m, &mut core, "ctrl-g", true);
    assert_eq!(
        slash(&m),
        Some(What::Run {
            action: Action::Open(Popup::AgentMachines),
            title: "Machine filter".into(),
        })
    );
    key(&mut m, &mut core, "escape", true);
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g", true);
    assert_eq!(
        slash(&m),
        Some(What::Run {
            action: Action::Open(Popup::ReviewOn),
            title: "Review on".into(),
        })
    );
}

#[test]
fn picking_a_machine_shows_its_review_and_cmd_r_then_opens_that_machines() {
    let mut core = world();
    core.terminals
        .insert("devbox/t4".into(), review("devbox/t4"));
    core.docs.insert(
        Some("devbox".into()),
        (
            doc(vec![space(
                "sp8",
                vec![
                    tab("tb8", vec![pane("p8", "t8")]),
                    tab("tb4", vec![pane("p4", "t4")]),
                ],
            )]),
            1,
        ),
    );
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t3"));
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    assert_eq!(m.focused_terminal(), Some("devbox/t4"), "devbox's review");
    assert!(core.runs().is_empty(), "found, not started");
    assert_eq!(m.view().reviewed.as_deref(), Some("devbox"));
    // On the review, cmd-r still goes back where the first review was opened from.
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t1"));
    // From this computer's space, cmd-r opens the machine last reviewed.
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("devbox/t4"));
    // The dropdown opens on it; switching back to this computer moves cmd-r with it.
    key(&mut m, &mut core, "ctrl-g /", true);
    let current: Vec<bool> = machine_rows(&m).iter().map(|r| r.current).collect();
    assert_eq!(current, [false, true, false]);
    pick(&mut m, &mut core, None);
    assert_eq!(m.focused_terminal(), Some("t3"));
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t1"));
    drive(&mut m, &mut core, Action::FocusPane("devbox/p8".into()));
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(
        m.focused_terminal(),
        Some("t3"),
        "the machine last reviewed, not the shown space's"
    );
    assert!(core.runs().is_empty());
}

#[test]
fn with_no_machine_reviewed_cmd_r_opens_the_shown_spaces_machines() {
    let mut core = world();
    core.terminals
        .insert("devbox/t4".into(), review("devbox/t4"));
    core.docs.insert(
        Some("devbox".into()),
        (
            doc(vec![space(
                "sp8",
                vec![
                    tab("tb8", vec![pane("p8", "t8")]),
                    tab("tb4", vec![pane("p4", "t4")]),
                ],
            )]),
            1,
        ),
    );
    let mut m = connected_with_machines(&mut core);
    assert_eq!(m.view().reviewed, None);
    drive(&mut m, &mut core, Action::FocusPane("devbox/p8".into()));
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("devbox/t4"));
    assert_eq!(m.view().reviewed.as_deref(), Some("devbox"));
}

#[test]
fn a_review_starts_in_the_space_last_shown_on_its_machine() {
    let mut core = world();
    let mut m = connected_with_machines(&mut core);
    drive(&mut m, &mut core, Action::FocusPane("devbox/p9".into()));
    drive(&mut m, &mut core, Action::FocusPane("p1".into()));
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    let run = core.runs().pop().expect("a review started");
    assert_eq!(run.on.as_deref(), Some("devbox"));
    assert_eq!(
        run.argv,
        model::shell::remote(REVIEW_ARGV.map(str::to_owned).to_vec())
    );
    assert_eq!(run.labels["herdr.space"], "sp9", "shown there last");
    assert_eq!(
        run.cwd.as_deref(),
        Some("/home/me/code/x"),
        "the space's folder"
    );
    assert_eq!(m.active_space().unwrap().id, "devbox/sp9");
    assert_eq!(m.shown_tab().unwrap().name, REVIEW_NAME);
    // Once it labels itself, cmd-r goes back to this computer's review's opener.
    let address = m.focused_terminal().unwrap().to_owned();
    let labelled = core.label_elsewhere(&address, REVIEW_LABEL, "1");
    drive(&mut m, &mut core, labelled);
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t1"));
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some(address.as_str()));
    assert_eq!(core.runs().len(), 1, "found, not started again");
}

#[test]
fn a_review_starts_in_its_machines_first_space_when_none_was_shown_there() {
    let mut core = world();
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    let run = core.runs().pop().expect("a review started");
    assert_eq!(run.on.as_deref(), Some("devbox"));
    assert_eq!(run.labels["herdr.space"], "sp8", "its first space");
    assert_eq!(m.active_space().unwrap().id, "devbox/sp8");
}

#[test]
fn a_review_starts_in_a_new_space_on_a_machine_with_none() {
    let mut core = world();
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("omarchy"));
    let run = core.runs().pop().expect("a review started");
    assert_eq!(run.on.as_deref(), Some("omarchy"));
    assert_eq!(
        run.argv,
        model::shell::remote(REVIEW_ARGV.map(str::to_owned).to_vec())
    );
    assert_eq!(run.cwd, None, "its home folder: the core's default there");
    let space = m.active_space().unwrap();
    assert!(space.id.starts_with("omarchy/"), "{}", space.id);
    assert_eq!(core.doc(Some("omarchy")).spaces.len(), 1);
    assert_eq!(m.shown_tab().unwrap().name, REVIEW_NAME);
}

#[test]
fn this_computer_with_no_space_starts_its_review_in_a_new_space_at_home() {
    let mut core = world();
    core.docs.insert(None, (doc(vec![]), 1));
    core.terminals.remove("t1");
    core.terminals.remove("t3");
    core.terminals
        .insert("devbox/t4".into(), review("devbox/t4"));
    core.docs.insert(
        Some("devbox".into()),
        (
            doc(vec![space(
                "sp8",
                vec![
                    tab("tb8", vec![pane("p8", "t8")]),
                    tab("tb4", vec![pane("p4", "t4")]),
                ],
            )]),
            1,
        ),
    );
    let mut m = connected_with_machines(&mut core);
    m.set_shell("/bin/zsh");
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("devbox/t4"));
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, None);
    let run = core.runs().pop().expect("a review started");
    assert_eq!(run.on, None);
    assert_eq!(
        run.argv,
        model::shell::login("/bin/zsh", REVIEW_ARGV.map(str::to_owned).to_vec())
    );
    assert_eq!(run.cwd.as_deref(), Some(HOME));
    assert_eq!(core.doc(None).spaces.len(), 1);
    assert_eq!(m.shown_tab().unwrap().name, REVIEW_NAME);
}

#[test]
fn a_restart_keeps_the_machine_last_reviewed() {
    let mut core = world();
    core.terminals
        .insert("devbox/t4".into(), review("devbox/t4"));
    core.docs.insert(
        Some("devbox".into()),
        (
            doc(vec![space(
                "sp8",
                vec![
                    tab("tb8", vec![pane("p8", "t8")]),
                    tab("tb4", vec![pane("p4", "t4")]),
                ],
            )]),
            1,
        ),
    );
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    drive(&mut m, &mut core, Action::FocusPane("p1".into()));
    let saved = m.saved_view().to_json();
    assert!(saved.contains("\"reviewed\": \"devbox\""), "{saved}");

    let mut m = Model::with_view(HOME, View::from_json(&saved).unwrap());
    drive(&mut m, &mut core, Event::Connected);
    let snapshot = core.snapshot();
    drive(&mut m, &mut core, snapshot);
    drive(&mut m, &mut core, machines());
    assert_eq!(m.focused_terminal(), Some("t1"));
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("devbox/t4"));
    // A machine the core no longer has falls back to the shown space's.
    drive(&mut m, &mut core, Action::FocusPane("p1".into()));
    drive(
        &mut m,
        &mut core,
        Event::Machines(vec![machine("omarchy", MachineState::Connected)]),
    );
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t3"));
}

#[test]
fn a_finished_review_on_the_picked_machine_is_started_again() {
    let mut core = world();
    let mut old = review("devbox/t4");
    old.state = TerminalState::Finished;
    core.terminals.insert("devbox/t4".into(), old);
    core.terminals
        .insert("devbox/a5".into(), agent("devbox/a5", StatusState::Working));
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    assert_eq!(core.runs().len(), 1);
    assert_eq!(core.runs()[0].on.as_deref(), Some("devbox"));
}

#[test]
fn cmd_r_before_the_machine_list_arrives_keeps_the_machine_last_reviewed() {
    let mut core = world();
    let view = View {
        reviewed: Some("devbox".into()),
        ..Default::default()
    };
    let mut m = Model::with_view(HOME, view);
    drive(&mut m, &mut core, Event::Connected);
    let snapshot = core.snapshot();
    drive(&mut m, &mut core, snapshot);
    // devbox isn't known yet: this press falls back to the shown space's machine.
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t3"));
    assert_eq!(
        m.view().reviewed.as_deref(),
        Some("devbox"),
        "not forgotten"
    );
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(m.focused_terminal(), Some("t1"));
    // Once the list has it, cmd-r goes there.
    drive(&mut m, &mut core, machines());
    key(&mut m, &mut core, "cmd-r", true);
    let run = core.runs().pop().expect("a review started on devbox");
    assert_eq!(run.on.as_deref(), Some("devbox"));
}

#[test]
fn a_review_in_another_machines_space_without_a_folder_takes_its_cores_default() {
    let mut core = world();
    let mut sp8 = space("sp8", vec![tab("tb8", vec![pane("p8", "t8")])]);
    sp8["folder"] = "".into();
    core.docs.insert(Some("devbox".into()), (doc(vec![sp8]), 1));
    let mut m = connected_with_machines(&mut core);
    key(&mut m, &mut core, "cmd-r", true);
    assert_eq!(
        m.active_space().unwrap().id,
        "sp1",
        "a local space is shown"
    );
    key(&mut m, &mut core, "ctrl-g /", true);
    pick(&mut m, &mut core, Some("devbox"));
    let run = core.runs().pop().expect("a review started");
    assert_eq!(run.on.as_deref(), Some("devbox"));
    assert_eq!(run.labels["herdr.space"], "sp8");
    assert_eq!(
        run.cwd, None,
        "not this computer's folder: devbox's default"
    );
}
