//! Fixture screens: recorded or generated program output (`fixtures/`), replayed through a real
//! terminal into the snapshot a pane draws. The scenes, the headless tests and the Ghostty pixel
//! diff all draw these.

use std::sync::Arc;

use terminal::{Config, Row, Snapshot, Theme, Vt};

use crate::config::settings::Settings;
use crate::view::terminal::font::{Face, Font};

/// A fixture: its name and the bytes a program wrote to a `COLS` × `ROWS` terminal.
pub struct Fixture {
    pub name: &'static str,
    pub bytes: &'static [u8],
}

/// Every fixture is 80 × 30, the size it was recorded or generated at.
pub const COLS: u16 = 80;
pub const ROWS: u16 = 30;

/// 16, 256 and 24-bit colors, SGR styles, wide characters and combining marks (`make.py`).
pub const COLORS: Fixture = Fixture {
    name: "colors",
    bytes: include_bytes!("../fixtures/colors.bin"),
};

/// Box drawing: lines, corners, tees and crosses in light, heavy and double; arcs, dashes,
/// blocks, braille and Powerline (`make.py`).
pub const BOXES: Fixture = Fixture {
    name: "boxes",
    bytes: include_bytes!("../fixtures/boxes.bin"),
};

/// Neovim 0.12 with three splits, line numbers, a cursorline and a visual selection
/// (`fixtures/README.md` has the command line).
pub const NVIM_SPLITS: Fixture = Fixture {
    name: "nvim-splits",
    bytes: include_bytes!("../fixtures/nvim-splits.bin"),
};

/// The Neovim checklist (`nvim-checklist.lua`): splits, a rounded float, undercurls in their
/// colors, a statusline with Nerd Font icons and Powerline separators, CJK, emoji, and the
/// cmdline with the cursor in it (`fixtures/README.md` has the command line).
pub const NVIM_CHECKLIST: Fixture = Fixture {
    name: "nvim-checklist",
    bytes: include_bytes!("../fixtures/nvim-checklist.bin"),
};

/// `kitten icat` drawing test images in each layer, scaled by icat and as unicode placeholders,
/// then a crop with an offset and zlib RGBA by hand, laid out for 17 × 37 px cells
/// (`crates/terminal/tests/suite/images.rs` has the command line).
pub const IMAGES: Fixture = Fixture {
    name: "images",
    bytes: include_bytes!("../../terminal/tests/streams/kitty-icat.bin"),
};

pub const ALL: [&Fixture; 5] = [&COLORS, &BOXES, &NVIM_SPLITS, &NVIM_CHECKLIST, &IMAGES];

impl Fixture {
    /// The fixture's screen, replayed into a fresh terminal with `theme`'s colors.
    pub fn snapshot(&self, theme: &Theme) -> Snapshot {
        replay(self.bytes, COLS, ROWS, theme)
    }

    /// [`Fixture::snapshot`] in a terminal sized with `face`'s cell, as a pane's terminal is:
    /// kitty images need one to be placed.
    pub fn snapshot_in(&self, theme: &Theme, face: &Face) -> Snapshot {
        replay_in(self.bytes, COLS, ROWS, theme, face)
    }
}

/// `bytes` written to a fresh `cols` × `rows` terminal with `theme`'s colors, with no cell size.
pub fn replay(bytes: &[u8], cols: u16, rows: u16, theme: &Theme) -> Snapshot {
    replay_at(bytes, cols, rows, theme, (0, 0))
}

/// [`replay`] in a terminal sized with `face`'s cell.
pub fn replay_in(bytes: &[u8], cols: u16, rows: u16, theme: &Theme, face: &Face) -> Snapshot {
    let cell = (face.metrics.cell_width, face.metrics.cell_height);
    replay_at(bytes, cols, rows, theme, cell)
}

fn replay_at(bytes: &[u8], cols: u16, rows: u16, theme: &Theme, cell: (u32, u32)) -> Snapshot {
    let mut vt = Vt::new(&Config {
        cols,
        rows,
        cell_width: cell.0,
        cell_height: cell.1,
        theme: theme.clone(),
        ..Config::default()
    });
    vt.write(bytes);
    vt.snapshot()
}

/// Two hundred numbered lines in seven colors, in a `cols` × `rows` terminal with `face`'s
/// cell, scrolled smoothly `up` rows up from the bottom (part of a row included): what a
/// trackpad leaves on screen.
pub fn scrolled_in(cols: u16, rows: u16, theme: &Theme, face: &Face, up: f32) -> Snapshot {
    let mut vt = Vt::new(&Config {
        cols,
        rows,
        cell_width: face.metrics.cell_width,
        cell_height: face.metrics.cell_height,
        theme: theme.clone(),
        ..Config::default()
    });
    let lines: String = (1..=200)
        .map(|i| format!("\x1b[3{}mline {i}\x1b[0m of the scrollback\r\n", 1 + i % 7))
        .collect();
    vt.write(lines.as_bytes());
    vt.scroll_rows(up, 1);
    vt.snapshot()
}

/// The screen file and grid the `screen-file` scene shows, from `HORDE_SCREEN` (a file
/// of program output) and `HORDE_GRID` (`COLSxROWS`, 80x30 if unset): how the Ghostty
/// pixel diff draws what Ghostty drew.
pub fn screen_file() -> Option<(Vec<u8>, u16, u16)> {
    let path = std::env::var_os("HORDE_SCREEN")?;
    let bytes = std::fs::read(path).ok()?;
    let grid = std::env::var("HORDE_GRID").unwrap_or_default();
    let (cols, rows) = grid
        .split_once('x')
        .and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?)))
        .unwrap_or((COLS, ROWS));
    Some((bytes, cols, rows))
}

/// The settings the `screen-file` scene draws with, from `HORDE_SETTINGS` (a
/// `settings.json`), `None` when it's unset or empty: how the Ghostty pixel diff draws a screen in another
/// font than Ghostty's default (`scripts/ghostty-diff styles`).
pub fn screen_settings() -> Result<Option<Settings>, String> {
    let Some(path) = std::env::var_os("HORDE_SETTINGS").filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("{}: {e}", std::path::Path::new(&path).display()))?;
    let (settings, problems) = Settings::parse(&text)?;
    match problems.is_empty() {
        true => Ok(Some(settings)),
        false => Err(problems.join("; ")),
    }
}

/// The terminal font the `screen-file` scene draws with: [`screen_settings`]' installed family,
/// else Ghostty's default, JetBrains Mono at 14 pt.
pub fn screen_font() -> Result<Font, String> {
    let Some(settings) = screen_settings()? else {
        return Ok(Font::jetbrains_mono(crate::TERMINAL_POINTS));
    };
    let config = crate::config::Config::with_fonts(settings);
    let s = &config.settings;
    let family = config
        .font
        .as_ref()
        .ok_or_else(|| config.problems.join("; "))?;
    let font = Font::from_family(family, s.font_size).map_err(|e| e.to_string())?;
    Ok(font.adjusted(s.terminal_line_height, s.terminal_cell_width))
}

/// `snapshot` with columns `start..=end` of rows `rows` selected, as the terminal reports a
/// selection it holds.
pub fn select(
    snapshot: &mut Snapshot,
    rows: std::ops::RangeInclusive<usize>,
    start: u16,
    end: u16,
) {
    for y in rows {
        if let Some(row) = snapshot.screen.get_mut(y) {
            *row = Arc::new(Row {
                selection: Some((start, end)),
                ..(**row).clone()
            });
        }
    }
}

/// A pane showing `terminal`, as a `herdr-app` document writes one.
pub fn pane(id: &str, terminal: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "type": "block", "content": {"terminal": terminal}})
}

/// A split of `children` along `axis` (`"row"` or `"column"`).
pub fn split(id: &str, axis: &str, children: Vec<serde_json::Value>) -> serde_json::Value {
    serde_json::json!({"id": id, "type": axis, "children": children})
}

/// A tab named `name` whose root is `root`.
pub fn tab(id: &str, name: &str, root: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"id": id, "name": name, "root": root})
}

/// A live shell terminal at `cols` × `rows`.
pub fn terminal(address: &str, cols: u16, rows: u16) -> herdr_proto::Terminal {
    herdr_proto::Terminal {
        address: address.into(),
        cwd: "/tmp".into(),
        keep: true,
        cols,
        rows,
        ..Default::default()
    }
}

/// The demo core the shell scenes and tests run on: one space with two tabs. The first splits
/// Neovim beside the colors and box-drawing screens (`t1 | t2 / t3`), the second holds one
/// more shell. Each terminal shows its fixture screen, at the fixtures' 80 × 30.
pub fn demo_core() -> crate::link::Fake {
    let work = tab(
        "tb-work",
        "work",
        split(
            "tb-work",
            "row",
            vec![
                pane("pn-1", "t1"),
                split(
                    "c-1",
                    "column",
                    vec![pane("pn-2", "t2"), pane("pn-3", "t3")],
                ),
            ],
        ),
    );
    let logs = tab(
        "tb-logs",
        "logs",
        split("tb-logs", "row", vec![pane("pn-4", "t4")]),
    );
    let doc = serde_json::json!({"spaces": [{
        "id": "sp-1",
        "name": "herdr-frontend",
        "folder": "/tmp",
        "tabs": [work, logs],
    }]});
    // What runs in each, for the tabs' program icons: Neovim, then shells.
    let terminals = [("t1", "nvim"), ("t2", "zsh"), ("t3", "zsh"), ("t4", "zsh")]
        .into_iter()
        .map(|(a, program)| herdr_proto::Terminal {
            argv: vec![program.into()],
            ..terminal(a, COLS, ROWS)
        })
        .collect();
    let fake = crate::link::Fake::new(doc, terminals);
    {
        let mut core = fake.core();
        for (address, fixture) in [("t1", &NVIM_SPLITS), ("t2", &COLORS), ("t3", &BOXES)] {
            core.screens.insert(address.into(), fixture.bytes.to_vec());
        }
        core.screens.insert("t4".into(), b"$ ".to_vec());
    }
    fake
}

/// The tab strip's core: one space whose tabs show each kind of pill. `work` splits Neovim
/// beside a shell; an unnamed Pi tab goes by its session; an agent's tab (Claude, working) is
/// left out of the strip; an unnamed shell is numbered among the shown tabs (3, not its own 4);
/// a long name is cut short at 170 pt.
pub fn tab_strip_core() -> crate::link::Fake {
    let work = tab(
        "tb-work",
        "work",
        split(
            "tb-work",
            "row",
            vec![pane("pn-1", "t1"), pane("pn-2", "t2")],
        ),
    );
    let one = |id: &str, name: &str, pane_id: &str, address: &str| {
        tab(id, name, split(id, "row", vec![pane(pane_id, address)]))
    };
    let doc = serde_json::json!({"spaces": [{
        "id": "sp-1",
        "name": "herdr-frontend",
        "folder": "/tmp",
        "tabs": [
            work,
            one("tb-pi", "", "pn-3", "t3"),
            one("tb-agent", "", "pn-4", "t4"),
            one("tb-shell", "", "pn-5", "t5"),
            one("tb-long", "a tab whose name is longer than the strip lets a pill be", "pn-6", "t6"),
        ],
    }]});
    let mut terminals: Vec<herdr_proto::Terminal> =
        [("t1", "nvim"), ("t2", "zsh"), ("t5", "zsh"), ("t6", "zsh")]
            .into_iter()
            .map(|(a, program)| herdr_proto::Terminal {
                argv: vec![program.into()],
                ..terminal(a, COLS, ROWS)
            })
            .collect();
    terminals.push(herdr_proto::Terminal {
        argv: vec!["pi".into()],
        title: "π - tab strip - herdr-frontend".into(),
        cwd: "/code/herdr-frontend".into(),
        ..terminal("t3", COLS, ROWS)
    });
    terminals.push(herdr_proto::Terminal {
        argv: vec!["claude".into()],
        status: Some(herdr_proto::Status {
            state: herdr_proto::StatusState::Working,
            app: "claude".into(),
            ..Default::default()
        }),
        ..terminal("t4", COLS, ROWS)
    });
    let fake = crate::link::Fake::new(doc, terminals);
    {
        let mut core = fake.core();
        core.screens.insert("t1".into(), NVIM_SPLITS.bytes.to_vec());
        for address in ["t2", "t3", "t4", "t5", "t6"] {
            core.screens.insert(address.into(), b"$ ".to_vec());
        }
    }
    fake
}

/// A space with more tabs than the tab strip fits: `tb-01` to `tb-20`, each one shell named
/// "tab 01" to "tab 20", the first shown.
pub fn many_tabs_core() -> crate::link::Fake {
    let ids: Vec<String> = (1..=20).map(|i| format!("{i:02}")).collect();
    let tabs: Vec<serde_json::Value> = ids
        .iter()
        .map(|i| {
            let id = format!("tb-{i}");
            tab(
                &id,
                &format!("tab {i}"),
                split(&id, "row", vec![pane(&format!("pn-{i}"), &format!("t{i}"))]),
            )
        })
        .collect();
    let doc = serde_json::json!({"spaces": [{
        "id": "sp-1", "name": "many", "folder": "/tmp", "tabs": tabs,
    }]});
    let terminals = ids
        .iter()
        .map(|i| herdr_proto::Terminal {
            argv: vec!["zsh".into()],
            ..terminal(&format!("t{i}"), COLS, ROWS)
        })
        .collect();
    let fake = crate::link::Fake::new(doc, terminals);
    {
        let mut core = fake.core();
        for i in &ids {
            core.screens.insert(format!("t{i}"), b"$ ".to_vec());
        }
    }
    fake
}

/// An agent: a terminal whose program `app` reports `state` (OSC 7501), titled `title`.
pub fn agent(
    address: &str,
    app: &str,
    state: herdr_proto::StatusState,
    title: &str,
) -> herdr_proto::Terminal {
    herdr_proto::Terminal {
        title: title.into(),
        status: Some(herdr_proto::Status {
            state,
            app: app.into(),
            ..Default::default()
        }),
        ..terminal(address, COLS, ROWS)
    }
}

/// A Pi session with Eli's PR-watch label (`dotfiles.pi_pr_watch`).
pub fn pi(
    address: &str,
    state: herdr_proto::StatusState,
    title: &str,
    watch: serde_json::Value,
) -> herdr_proto::Terminal {
    let mut t = agent(address, "pi", state, title);
    t.labels
        .insert(model::agents::WATCH_LABEL.into(), watch.to_string());
    t
}

/// The agents core the sidebar scenes and tests run on: the demo core's `work` tab, then agents
/// in three spaces.
///
/// - `herdr-frontend`: Claude working on the sidebar (`t10`) with two sub-agents (`t20`
///   exploring, `t21` idle under it with `t22`), and Codex needing you (`t11`, tab "review").
/// - `dotfiles`: a Pi orchestrator (`t12`, ticket HF-23, watching #21) and its two workers,
///   `t13` working (#22, #23) and `t14` done.
/// - `notes`: a pinned Claude, idle (`t15`).
pub fn agents_core() -> crate::link::Fake {
    use herdr_proto::StatusState::*;
    let one = |tab_id: &str, name: &str, pane_id: &str, address: &str| {
        tab(
            tab_id,
            name,
            split(tab_id, "row", vec![pane(pane_id, address)]),
        )
    };
    let work = tab(
        "tb-work",
        "work",
        split("tb-work", "row", vec![pane("pn-1", "t1")]),
    );
    let doc = serde_json::json!({"spaces": [
        {"id": "sp-1", "name": "herdr-frontend", "folder": "/tmp", "tabs": [
            work,
            one("tb-a1", "", "pn-10", "t10"),
            one("tb-a2", "review", "pn-11", "t11"),
        ]},
        {"id": "sp-2", "name": "dotfiles", "folder": "/tmp", "tabs": [
            one("tb-o", "orchestrate", "pn-12", "t12"),
            one("tb-w1", "", "pn-13", "t13"),
            one("tb-w2", "fonts", "pn-14", "t14"),
        ]},
        {"id": "sp-3", "name": "notes", "folder": "/tmp", "tabs": [
            one("tb-n", "", "pn-15", "t15"),
        ]},
    ]});
    let sub = |address: &str, parent: &str, name: &str, state, created| herdr_proto::Terminal {
        parent: Some(parent.into()),
        name: Some(name.into()),
        created_ms: created,
        ..agent(address, "claude", state, "")
    };
    let mut done = pi(
        "t14",
        Idle,
        "π - font weights - dotfiles",
        serde_json::json!({"role": "worker", "orchestration": "o1"}),
    );
    // Finished, and no client has looked since: done.
    done.turn = 2;
    done.labels.insert("herdr.seen".into(), "1".into());
    let mut pinned = agent("t15", "claude", Idle, "✳ Meeting notes");
    pinned.labels.insert("herdr.pinned".into(), "1".into());
    let terminals = vec![
        herdr_proto::Terminal {
            argv: vec!["nvim".into()],
            ..terminal("t1", COLS, ROWS)
        },
        agent("t10", "claude", Working, "✳ Port the agents sidebar"),
        agent("t11", "codex", Blocked, "codex"),
        pi(
            "t12",
            Idle,
            "π - orchestrate - dotfiles",
            serde_json::json!({"role": "orchestrator", "orchestration": "o1", "ticket": "HF-23", "prs": ["#21"]}),
        ),
        pi(
            "t13",
            Working,
            "π - sidebar rows - dotfiles",
            serde_json::json!({"role": "worker", "orchestration": "o1", "prs": ["#22", "#23"]}),
        ),
        done,
        pinned,
        sub("t20", "t10", "explore", Working, 1),
        sub("t21", "t10", "tests", Idle, 2),
        sub("t22", "t21", "fixtures", Blocked, 3),
    ];
    let fake = crate::link::Fake::new(doc, terminals);
    {
        let mut core = fake.core();
        core.screens.insert("t1".into(), NVIM_SPLITS.bytes.to_vec());
        for t in ["t10", "t11", "t12", "t13", "t14"] {
            core.screens.insert(t.into(), b"$ ".to_vec());
        }
        // The pinned notes agent's own screen, so showing it changes what the pane draws.
        core.screens.insert(
            "t15".into(),
            b"# Meeting notes\r\n\r\n- ship the agents sidebar\r\n\r\n> ".to_vec(),
        );
        // What a peek at the explore sub-agent shows.
        core.screens.insert(
            "t20".into(),
            b"Exploring crates/app/src/view\r\n  read 12 files, found the sidebar in sidebar.rs\r\n"
                .to_vec(),
        );
    }
    fake
}

/// A Pi reporting `state`, run as `pi`.
fn pi_agent(address: &str, state: herdr_proto::StatusState) -> herdr_proto::Terminal {
    herdr_proto::Terminal {
        argv: vec!["pi".into()],
        ..agent(address, "pi", state, "")
    }
}

/// The demo core with work in other spaces, for the pickers: `dotfiles` holds a Pi that needs
/// you, `repos` a working Pi with a sub-agent and a finished one, and `scratch` is quiet.
/// The demo's `herdr-frontend` space stays shown.
pub fn busy_core() -> crate::link::Fake {
    use herdr_proto::StatusState;
    let demo = demo_core();
    let mut doc = demo.core().docs[&None].0.clone();
    let space = |id: &str, name: &str, folder: &str, tabs: Vec<serde_json::Value>| serde_json::json!({"id": id, "name": name, "folder": folder, "tabs": tabs});
    let one = |tab_id: &str, name: &str, pane_id: &str, address: &str| {
        tab(
            tab_id,
            name,
            split(tab_id, "row", vec![pane(pane_id, address)]),
        )
    };
    let spaces = doc["spaces"].as_array_mut().expect("the demo's spaces");
    spaces.push(space(
        "sp-2",
        "dotfiles",
        "/tmp/dotfiles",
        vec![
            one("tb-review", "review the stow", "pn-a1", "a1"),
            one("tb-dot", "shell", "pn-5", "t5"),
        ],
    ));
    spaces.push(space(
        "sp-3",
        "repos",
        "/tmp/repos",
        vec![
            one("tb-fix", "fix the rebase", "pn-a2", "a2"),
            one("tb-docs", "docs", "pn-a3", "a3"),
        ],
    ));
    spaces.push(space(
        "sp-4",
        "scratch",
        "/tmp/scratch",
        vec![one("tb-scratch", "", "pn-6", "t6")],
    ));
    let mut terminals: Vec<herdr_proto::Terminal> =
        demo.core().terminals.values().cloned().collect();
    let mut kid = pi_agent("a4", StatusState::Working);
    kid.parent = Some("a2".into());
    kid.keep = false;
    terminals.extend([
        pi_agent("a1", StatusState::Blocked),
        terminal("t5", COLS, ROWS),
        pi_agent("a2", StatusState::Working),
        pi_agent("a3", StatusState::Done),
        kid,
        terminal("t6", COLS, ROWS),
    ]);
    let fake = crate::link::Fake::new(doc, terminals);
    {
        let mut core = fake.core();
        let screens = demo.core().screens.clone();
        core.screens = screens;
    }
    fake
}

/// The demo core whose machine answers the new-space picker's lookups: Neovim runs in
/// `/code/herdr-frontend`, zoxide knows four folders, and the repos config lists two (one
/// zoxide hasn't seen).
pub fn folders_core() -> crate::link::Fake {
    use crate::link::printed;
    use model::folders::Lookup;
    let fake = demo_core();
    {
        let mut core = fake.core();
        if let Some(t1) = core.terminals.get_mut("t1") {
            t1.cwd = "/code/herdr-frontend".into();
        }
        core.exec_by.insert(
            Lookup::Zoxide.argv(),
            printed("/code/herdr-frontend\n/code/herdr-core\n/code/dotfiles\n/code/repos\n"),
        );
        core.exec_by.insert(
            Lookup::Repos.argv(),
            printed(r#"{"repos": [{"path": "/code/dotfiles"}, {"path": "/code/ffs-mono-repo"}]}"#),
        );
    }
    fake
}

/// A machine `machine.list` reports: `name`, reached as `target`, in `state`.
pub fn machine(
    name: &str,
    target: &str,
    state: herdr_proto::types::MachineState,
) -> herdr_proto::types::MachineView {
    herdr_proto::types::MachineView {
        state,
        since_ms: None,
        why: None,
        machine: herdr_proto::types::Machine {
            name: name.into(),
            id: format!("{name}-id"),
            host: format!("host-{name}"),
            target: target.into(),
            version: herdr_proto::MIN_CORE.to_string(),
            ..Default::default()
        },
    }
}

/// The agents core with two other machines (the machine scenes and tests):
///
/// - `devbox`, connected, with its own `herdr-app` document: the space `api` with Claude working
///   (`devbox/t1`) and a shell (`devbox/t2`), and a Codex sub-agent of that Claude whose
///   `parent` names devbox by its host (`host-devbox/t1`).
/// - `omarchy`, needing a login, whose agents stop when it's disconnected (no lingering).
/// - `work-mac`, a temporary sandbox: left out everywhere.
pub fn machines_core() -> crate::link::Fake {
    use herdr_proto::StatusState::*;
    use herdr_proto::types::MachineState;
    let fake = agents_core();
    let remote = serde_json::json!({"spaces": [
        {"id": "sp-api", "name": "api", "folder": "/home/eli/api", "tabs": [
            tab("tb-api", "", split("tb-api", "row", vec![pane("pn-api", "t1")])),
            tab("tb-sh", "shell", split("tb-sh", "row", vec![pane("pn-sh", "t2")])),
        ]},
    ]});
    let mut omarchy = machine("omarchy", "eli@omarchy", MachineState::NeedsLogin);
    omarchy.machine.keeps_running_after_logout = Some(false);
    omarchy.machine.logout_linger_user = Some("eli".into());
    let mut sandbox = machine("work-mac", "work-mac", MachineState::Connected);
    sandbox.machine.temporary = true;
    let mut sub = agent("devbox/t3", "codex", Working, "codex");
    sub.parent = Some("host-devbox/t1".into());
    sub.name = Some("tests".into());
    {
        let mut core = fake.core();
        core.docs.insert(Some("devbox".into()), (remote, 1));
        core.machines = vec![
            machine("devbox", "devbox", MachineState::Connected),
            omarchy,
            sandbox,
        ];
        for t in [
            agent("devbox/t1", "claude", Working, "✳ Serve the API"),
            terminal("devbox/t2", COLS, ROWS),
            sub,
        ] {
            core.screens.insert(t.address.clone(), b"$ ".to_vec());
            core.terminals.insert(t.address.clone(), t);
        }
    }
    fake
}

/// [`machines_core`] with this computer's review running: `t-review`, labelled
/// `dotfiles.review`, in a hidden tab of the `herdr-frontend` space (the review scenes and
/// tests).
pub fn review_core() -> crate::link::Fake {
    let fake = machines_core();
    {
        let mut core = fake.core();
        let doc = &mut core
            .docs
            .get_mut(&None)
            .expect("this computer's document")
            .0;
        let tabs = doc["spaces"][0]["tabs"]
            .as_array_mut()
            .expect("the first space's tabs");
        tabs.push(tab(
            "tb-review",
            "review",
            split("tb-review", "row", vec![pane("pn-review", "t-review")]),
        ));
        let mut review = terminal("t-review", COLS, ROWS);
        review.labels.insert(model::REVIEW_LABEL.into(), "1".into());
        core.screens.insert(
            "t-review".into(),
            b"Review Queue\r\n\r\n  #188  ci: the macos e2e runs last, alone\r\n  #187  ci: re-run jobs github cancelled\r\n"
                .to_vec(),
        );
        core.terminals.insert(review.address.clone(), review);
    }
    fake
}
