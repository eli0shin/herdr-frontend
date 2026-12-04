use crate::State;
use crate::config::settings::Settings;
use crate::fixtures::{self, BOXES, COLORS, Fixture, IMAGES, NVIM_CHECKLIST, NVIM_SPLITS};
use crate::link::{Fake, Offline};
use crate::state::Status;
use crate::view::terminal::TerminalPane;

type Scene = (&'static str, fn(&mut State));

const SNAP_SCALE: f32 = 2.0;

pub(crate) const SCENES: &[Scene] = &[
    ("hello", |_| {}),
    ("terminal-colors", |s| one(s, &COLORS)),
    ("terminal-boxes", |s| one(s, &BOXES)),
    ("terminal-nvim", |s| one(s, &NVIM_SPLITS)),
    ("terminal-nvim-checklist", |s| one(s, &NVIM_CHECKLIST)),
    ("terminal-images", |s| one(s, &IMAGES)),
    ("terminal-selection", selection),
    ("terminal-panes", panes),
    ("terminal-scrolling", |s| scrolling(s, 0.0)),
    ("terminal-scrolling-ahead", |s| scrolling(s, -2.5)),
    ("screen-file", screen_file),
    ("shell", shell),
    ("shell-one-pane", shell_one_pane),
    ("shell-no-spaces", shell_no_spaces),
    ("shell-connecting", shell_connecting),
    ("shell-core-down", shell_core_down),
    ("shell-keys-help", shell_keys_help),
    ("shell-not-yet", shell_not_yet),
    ("shell-tabs", shell_tabs),
    ("shell-many-tabs", shell_many_tabs),
    ("shell-spaces", busy),
    ("shell-agents", shell_agents),
    ("shell-agents-grouped", shell_agents_grouped),
    ("shell-sort-menu", shell_sort_menu),
    ("shell-agent-jump", shell_agent_jump),
    ("shell-peek", shell_peek),
    ("shell-peek-find", shell_peek_find),
    ("shell-peek-menu", shell_peek_menu),
    ("shell-agents-empty", shell_agents_empty),
    ("shell-alerts", shell_alerts),
    ("shell-update", shell_update),
    ("shell-palette", shell_palette),
    ("shell-palette-typed", shell_palette_typed),
    ("shell-picker", shell_picker),
    ("shell-picker-earlier", shell_picker_earlier),
    ("shell-space-picker", shell_space_picker),
    ("shell-space-picker-typed", shell_space_picker_typed),
    ("shell-new-space", shell_new_space),
    ("shell-new-space-typed", shell_new_space_typed),
    ("shell-pr-finder", shell_pr_finder),
    ("shell-pr-finder-typed", shell_pr_finder_typed),
    ("shell-prompt", shell_prompt),
    ("shell-confirm", shell_confirm),
    ("shell-tab-menu", shell_tab_menu),
    ("shell-terminal-menu", shell_terminal_menu),
    ("shell-settings", shell_settings),
    ("shell-machine-filter", shell_machine_filter),
    ("shell-review-on", shell_review_on),
    ("shell-machines", shell_machines),
    ("shell-machine-add", shell_machine_add),
    ("shell-find", shell_find),
    ("shell-copy-mode", shell_copy_mode),
    ("shell-which-key", shell_which_key),
    ("shell-which-key-held", shell_which_key_held),
];

fn shell(s: &mut State) {
    s.connect(Box::new(fixtures::demo_core()));
    s.settle();
}

fn shell_one_pane(s: &mut State) {
    let doc = serde_json::json!({"spaces": [{
        "id": "sp-1", "name": "solo", "folder": "/tmp",
        "tabs": [fixtures::tab("tb-1", "colors", fixtures::split("tb-1", "row", vec![fixtures::pane("pn-1", "t1")]))],
    }]});
    let fake = Fake::new(
        doc,
        vec![fixtures::terminal("t1", fixtures::COLS, fixtures::ROWS)],
    );
    fake.core()
        .screens
        .insert("t1".into(), COLORS.bytes.to_vec());
    s.connect(Box::new(fake));
    s.settle();
}

fn shell_no_spaces(s: &mut State) {
    s.connect(Box::new(Fake::new(
        serde_json::json!({"spaces": []}),
        Vec::new(),
    )));
    s.settle();
}

fn shell_connecting(s: &mut State) {
    s.connect(Box::new(Offline));
}

fn shell_core_down(s: &mut State) {
    s.connect(Box::new(Offline));
    s.status = Status::Down("hc connect: no core is running".into());
}

fn shell_keys_help(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::Open(model::Popup::Help));
    s.popup_field.text = "pane".into();
    s.step(
        0.0,
        model::Action::Popup(model::PopupAction::Query("pane".into())),
    );
}

fn shell_not_yet(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::App(model::AppCommand::Hide));
}

fn shell_tabs(s: &mut State) {
    s.connect(Box::new(fixtures::tab_strip_core()));
    s.settle();
    s.step(0.0, model::Action::PaneZoom);
    s.settle();
}

fn shell_many_tabs(s: &mut State) {
    s.connect(Box::new(fixtures::many_tabs_core()));
    s.settle();
    s.step(0.0, model::Action::ShowTab("tb-20".into()));
    s.settle();
}

fn shell_agents(s: &mut State) {
    let now = crate::state::wall_ms();
    let minutes = |m: u64| now - m * 60_000;
    for (address, state, at) in [
        ("t10", "working", minutes(12)),
        ("t11", "blocked", minutes(3)),
        ("t12", "idle", minutes(120)),
        ("t13", "working", minutes(25)),
        ("t14", "idle", minutes(40)),
        ("t15", "idle", minutes(3 * 24 * 60)),
    ] {
        s.agents.changed.insert(
            address.into(),
            model::agents::Changed {
                s: state.into(),
                at,
            },
        );
    }
    s.connect(Box::new(fixtures::agents_core()));
    s.settle();
    s.step(0.0, model::Action::FocusAgent("t13".into()));
    s.settle();
}

fn shell_agents_grouped(s: &mut State) {
    s.set_sort(model::agents::Sort::Grouped);
    shell_agents(s);
}

fn shell_sort_menu(s: &mut State) {
    shell_agents(s);
    s.step(0.0, model::Action::Open(model::Popup::SortMenu));
    s.settle();
}

fn shell_alerts(s: &mut State) {
    let fake = fixtures::agents_core();
    s.connect(Box::new(fake.clone()));
    s.settle();
    for (address, state, turn) in [
        ("t12", herdr_proto::StatusState::Blocked, 0),
        ("t10", herdr_proto::StatusState::Idle, 1),
    ] {
        let mut t = fake.core().terminals[address].clone();
        if let Some(status) = t.status.as_mut() {
            status.state = state;
        }
        t.turn = turn;
        fake.update(t);
        s.settle();
    }
}

fn shell_update(s: &mut State) {
    shell_agents(s);
    s.updates.ready = crate::update::Version::parse("0.2.0");
}

fn shell_agent_jump(s: &mut State) {
    shell_agents(s);
    s.step(0.0, model::Action::Open(model::Popup::AgentJump));
    s.settle();
}

fn shell_peek(s: &mut State) {
    shell_agents(s);
    s.step(0.0, model::Action::Peek("t20".into()));
    s.settle();
}

fn shell_peek_find(s: &mut State) {
    shell_peek(s);
    s.step(0.0, model::Action::Terminal(model::TerminalAction::Search));
    s.search("t20", "sidebar");
    if let Some(viewer) = s.viewers.get("t20") {
        viewer.terminal.find_next(false);
    }
    s.settle();
}

fn shell_peek_menu(s: &mut State) {
    shell_peek(s);
    s.menu_at = Some((560.0, 300.0));
    s.step(0.0, model::Action::PeekMenu);
}

fn shell_agents_empty(s: &mut State) {
    shell(s);
}

fn busy(s: &mut State) {
    s.connect(Box::new(fixtures::busy_core()));
    s.settle();
}

fn type_in(s: &mut State, text: &str) {
    s.popup_field = rune::TextEdit::new(text);
    s.step(
        0.0,
        model::Action::Popup(model::PopupAction::Query(text.into())),
    );
}

fn shell_palette(s: &mut State) {
    shell(s);
    s.step(
        0.0,
        model::Action::FromPalette(Box::new(model::Action::PaneZoom)),
    );
    s.step(
        0.0,
        model::Action::FromPalette(Box::new(model::Action::PaneZoom)),
    );
    s.step(0.0, model::Action::Open(model::Popup::Palette));
}

fn shell_palette_typed(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::Open(model::Popup::Palette));
    type_in(s, "split");
}

fn shell_picker(s: &mut State) {
    busy(s);
    s.step(0.0, model::Action::Open(model::Popup::Picker));
}

fn shell_picker_earlier(s: &mut State) {
    busy(s);
    s.step(0.0, model::Action::Open(model::Popup::Picker));
    s.step(0.0, model::Event::PopupCursor(5));
    s.step(0.0, model::Action::Popup(model::PopupAction::Choose));
}

fn shell_space_picker(s: &mut State) {
    busy(s);
    s.step(0.0, model::Action::Open(model::Popup::SpacePicker));
}

fn shell_space_picker_typed(s: &mut State) {
    busy(s);
    s.step(0.0, model::Action::Open(model::Popup::SpacePicker));
    type_in(s, "re");
}

fn shell_new_space(s: &mut State) {
    s.connect(Box::new(fixtures::folders_core()));
    s.settle();
    s.step(0.0, model::Action::Open(model::Popup::NewSpace));
    s.settle();
}

fn shell_new_space_typed(s: &mut State) {
    shell_new_space(s);
    type_in(s, "/code/new");
}

fn shell_pr_finder(s: &mut State) {
    s.connect(Box::new(fixtures::agents_core()));
    s.settle();
    s.step(0.0, model::Action::Open(model::Popup::PrFinder));
    s.settle();
}

fn shell_pr_finder_typed(s: &mut State) {
    shell_pr_finder(s);
    type_in(s, "22");
}

fn shell_prompt(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::TabRename);
}

fn shell_confirm(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::SpaceClose);
}

fn shell_tab_menu(s: &mut State) {
    shell(s);
    s.menu_at = Some((420.0, 30.0));
    s.step(0.0, model::Action::TabMenu("tb-work".into()));
}

fn shell_terminal_menu(s: &mut State) {
    shell(s);
    s.menu_at = Some((560.0, 220.0));
    s.step(0.0, model::Action::TerminalMenu("pn-1".into()));
}

fn shell_settings(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::Open(model::Popup::Settings));
}

fn machines(s: &mut State) {
    s.connect(Box::new(fixtures::machines_core()));
    s.settle();
}

fn shell_machine_filter(s: &mut State) {
    machines(s);
    s.set_hidden_machines(["devbox".to_owned()].into());
    s.step(0.0, model::Action::Open(model::Popup::AgentMachines));
    s.step(0.0, model::Action::Popup(model::PopupAction::Down));
    s.step(0.0, model::Action::Popup(model::PopupAction::Down));
}

fn shell_review_on(s: &mut State) {
    s.connect(Box::new(fixtures::review_core()));
    s.settle();
    s.step(0.0, model::Action::Review);
    s.step(0.0, model::Action::Open(model::Popup::ReviewOn));
    s.step(0.0, model::Action::Popup(model::PopupAction::Down));
}

fn shell_machines(s: &mut State) {
    machines(s);
    s.step(0.0, model::Action::Open(model::Popup::Machines));
}

fn shell_machine_add(s: &mut State) {
    machines(s);
    let dir = std::env::temp_dir().join(format!("herdr-frontend-scene-ssh-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let config = dir.join("config");
    let _ = std::fs::write(
        &config,
        "Host devbox
  HostName 10.0.0.7
Host box
  User eli
  HostName box.local
Host vps-eu vps
  User can
",
    );
    s.machines.ssh_config = Some(config);
    s.step(0.0, model::Action::Open(model::Popup::MachineAdd));
    s.machines.failed.insert(
        "box".into(),
        model::machines::add_failure(
            "box",
            &herdr_proto::RpcError {
                code: -32000,
                message: "Permission denied (publickey,password)".into(),
                kind: herdr_proto::ErrorKind::Unreachable,
                hint: None,
                data: Default::default(),
            },
        ),
    );
}

fn shell_find(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::FocusPane("pn-2".into()));
    s.settle();
    s.step(0.0, model::Action::Terminal(model::TerminalAction::Search));
    s.search("t2", "bg");
    if let Some(viewer) = s.viewers.get("t2") {
        viewer.terminal.find_next(false);
    }
    s.settle();
}

fn shell_copy_mode(s: &mut State) {
    shell(s);
    s.step(0.0, model::Action::FocusPane("pn-2".into()));
    s.settle();
    s.step(0.0, model::Action::CopyMode);
    for key in ["shift-h", "j", "w", "shift-v", "j", "j"] {
        let chord = model::Chord::parse(key).expect("a key");
        s.step(0.0, model::Event::key(chord, false));
    }
    s.settle();
}

fn shell_which_key(s: &mut State) {
    shell(s);
    s.step(0.0, model::Event::key(model::Chord::ctrl('g'), true));
    s.settle();
}

fn shell_which_key_held(s: &mut State) {
    shell(s);
    let ctrl = model::Mods {
        ctrl: true,
        ..model::Mods::NONE
    };
    s.step(
        0.0,
        model::Event::Modifiers {
            mods: ctrl,
            terminal: true,
        },
    );
    s.step(model::which_key::HOLD_DELAY, model::Event::Tick);
    s.settle();
}

fn one(s: &mut State, fixture: &Fixture) {
    s.with_settings(Settings::fixture());
    let face = s.face(SNAP_SCALE);
    let mut pane = TerminalPane::new("pane-1", fixture.snapshot_in(&s.theme, &face));
    pane.focused = true;
    s.panes = vec![pane];
}

fn selection(s: &mut State) {
    s.with_settings(Settings::fixture());
    let mut snapshot = COLORS.snapshot(&s.theme);
    fixtures::select(&mut snapshot, 15..=17, 8, 40);
    s.panes = vec![TerminalPane::new("pane-1", snapshot)];
}

fn scrolling(s: &mut State, ahead: f32) {
    s.with_settings(Settings::fixture());
    let face = s.face(SNAP_SCALE);
    let snapshot = fixtures::scrolled_in(fixtures::COLS, fixtures::ROWS, &s.theme, &face, 40.4);
    let mut pane = TerminalPane::new("pane-1", snapshot);
    pane.focused = true;
    pane.ahead = ahead;
    s.panes = vec![pane];
}

fn panes(s: &mut State) {
    s.with_settings(Settings::fixture());
    let mut selected = COLORS.snapshot(&s.theme);
    fixtures::select(&mut selected, 15..=17, 8, 40);
    let snapshots = [
        NVIM_SPLITS.snapshot(&s.theme),
        BOXES.snapshot(&s.theme),
        COLORS.snapshot(&s.theme),
        selected,
    ];
    s.panes = snapshots
        .into_iter()
        .enumerate()
        .map(|(i, snapshot)| {
            let mut pane = TerminalPane::new(format!("pane-{}", i + 1), snapshot);
            pane.focused = i == 0;
            pane
        })
        .collect();
}

fn screen_file(s: &mut State) {
    match fixtures::screen_settings() {
        Ok(Some(settings)) => s.configure(crate::config::Config::with_fonts(settings)),
        Ok(None) => s.with_settings(Settings::fixture()),
        Err(e) => {
            eprintln!("screen-file: {e}");
            s.with_settings(Settings::fixture());
        }
    }
    let (bytes, cols, rows) = fixtures::screen_file().unwrap_or_default();
    let (cols, rows) = if cols == 0 {
        (fixtures::COLS, fixtures::ROWS)
    } else {
        (cols, rows)
    };
    let face = s.face(SNAP_SCALE);
    let snapshot = fixtures::replay_in(&bytes, cols, rows, &s.theme, &face);
    let mut pane = TerminalPane::new("pane-1", snapshot);
    pane.focused = true;
    s.panes = vec![pane];
}
