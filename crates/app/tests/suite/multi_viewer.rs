use std::time::{Duration, Instant};

use crate::support::{IsolatedCore, eventually};
use herdr_client::{AttachStream, ConnectOptions, Connection};
use herdr_frontend::config::settings::Settings;
use herdr_frontend::fixtures::{pane, split, tab};
use herdr_frontend::link::Live;
use herdr_frontend::state::{Attach, Status};
use herdr_frontend::{SIZE, State, app};
use herdr_proto::methods::{DocGet, DocSet, InitialSize, TerminalAttach, TerminalGet, TerminalRun};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

const WAIT: Duration = Duration::from_secs(30);

const QUIET: Duration = Duration::from_millis(500);

const HERDR: (u16, u16) = (100, 30);

const START: (u16, u16) = (90, 20);

fn connect(core: &IsolatedCore) -> Connection {
    Connection::open(&core.transport(), &ConnectOptions::default()).expect("connect")
}

fn run(conn: &Connection, core: &IsolatedCore, script: &str, (cols, rows): (u16, u16)) -> String {
    conn.call(TerminalRun {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        cwd: Some(core.folder().display().to_string()),
        keep: true,
        size: Some(InitialSize { cols, rows }),
        ..Default::default()
    })
    .wait()
    .expect("terminal.run")
    .terminal
    .address
}

fn herdr_attach(conn: &Connection, terminal: &str, (cols, rows): (u16, u16)) -> AttachStream {
    conn.attach(TerminalAttach {
        terminal: terminal.into(),
        cols,
        rows,
        history: 2000,
        ..Default::default()
    })
    .wait()
    .expect("terminal.attach")
}

fn size(conn: &Connection, terminal: &str) -> (u16, u16) {
    let t = conn
        .call(TerminalGet {
            terminal: terminal.into(),
            ..Default::default()
        })
        .wait()
        .expect("terminal.get");
    (t.cols, t.rows)
}

fn until(rt: &mut Runtime<State>, what: &str, mut done: impl FnMut(&mut Runtime<State>) -> bool) {
    let deadline = Instant::now() + WAIT;
    loop {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        if done(rt) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn idle(rt: &mut Runtime<State>) {
    let deadline = Instant::now() + QUIET;
    while Instant::now() < deadline {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn text_of(rt: &Runtime<State>, address: &str) -> String {
    rt.state
        .viewers
        .get(address)
        .and_then(|v| v.pane.as_ref())
        .map(|p| p.snapshot.text())
        .unwrap_or_default()
}

fn drawn(rt: &Runtime<State>, address: &str) -> Option<(u16, u16)> {
    let pane = rt.state.viewers.get(address)?.pane.as_ref()?;
    Some((pane.snapshot.cols, pane.snapshot.rows))
}

fn grid(rt: &Runtime<State>, pane: &str) -> (u16, u16) {
    let (_, rect, _) = rt
        .state
        .shown_panes()
        .into_iter()
        .find(|(p, ..)| p == pane)
        .expect("a shown pane");
    let g = rt.state.grid_for(rect);
    (g.columns, g.rows)
}

fn type_line(rt: &mut Runtime<State>, text: &str) {
    for c in text.chars() {
        rt.key(KeyEvent {
            key: Key::Text(c.to_string()),
            mods: Mods::default(),
        });
        rt.frame(1.0 / 60.0);
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_app_and_herdr_app_share_terminals_without_fighting_over_the_size() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let herdr = connect(&core);
    let a = run(&herdr, &core, "printf 'cat-ready\\n'; exec cat", START);
    let b = run(
        &herdr,
        &core,
        "stty -echo; printf 'query-ready\\n'; read go; stty -icanon min 1; \
         printf '\\033[?2048h'; reply=; \
         while c=$(dd bs=1 count=1 2>/dev/null) && [ \"$c\" != t ]; do reply=\"$reply$c\"; done; \
         printf 'reply=%s|\\n' \"${reply#?}\"; exec cat",
        START,
    );

    let herdr_a = herdr_attach(&herdr, &a, HERDR);
    eventually(WAIT, "Herdr app's grid", || {
        (size(&herdr, &a) == HERDR).then_some(())
    });

    let doc = json!({"spaces": [{
        "id": "sp-1", "name": "isolated", "folder": core.folder().display().to_string(),
        "tabs": [tab("tb-1", "work", split("tb-1", "row", vec![pane("pn-a", &a), pane("pn-b", &b)]))],
    }]});
    let read = herdr
        .call(DocGet {
            name: "herdr-app".into(),
            ..Default::default()
        })
        .wait()
        .expect("doc.get");
    herdr
        .call(DocSet {
            name: "herdr-app".into(),
            value: doc,
            version: read.version,
            ..Default::default()
        })
        .wait()
        .expect("doc.set");

    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.with_settings(Settings::fixture());
    rt.state.connect(Box::new(Live::new(core.transport())));
    until(&mut rt, "both panes to draw", |rt| {
        text_of(rt, &a).contains("cat-ready") && text_of(rt, &b).contains("query-ready")
    });
    let (mine, mine_b) = (grid(&rt, "pn-a"), grid(&rt, "pn-b"));
    assert!(
        ![HERDR, START].contains(&mine) && ![HERDR, START].contains(&mine_b),
        "the test needs the grids to differ"
    );

    until(&mut rt, "the shown panes to take their sizes", |rt| {
        rt.state.in_use() == Some(a.as_str())
            && size(&herdr, &a) == mine
            && drawn(rt, &a) == Some(mine)
            && size(&herdr, &b) == mine_b
            && drawn(rt, &b) == Some(mine_b)
    });

    let herdr_b = herdr_attach(&herdr, &b, HERDR);
    until(&mut rt, "the app to follow Herdr app's grid", |rt| {
        drawn(rt, &b) == Some(HERDR)
    });
    idle(&mut rt);
    assert_eq!(
        size(&herdr, &b),
        HERDR,
        "the unfocused pane took the size back"
    );

    herdr_b.input(b"go\r");
    until(&mut rt, "the app's mode-2048 report", |rt| {
        text_of(rt, &b).contains("reply=")
    });
    let report = format!("reply=[48;{};{};", HERDR.1, HERDR.0);
    assert!(text_of(&rt, &b).contains(&report), "{}", text_of(&rt, &b));
    idle(&mut rt);
    assert_eq!(size(&herdr, &b), HERDR, "the app's reply took the size");

    for _ in 0..2 {
        rt.key(KeyEvent {
            key: Key::Text("b".into()),
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        });
        rt.frame(1.0 / 60.0);
    }
    until(&mut rt, "a grid change to take the size", |rt| {
        size(&herdr, &b) == mine_b && drawn(rt, &b) == Some(mine_b)
    });

    herdr_a.input(b"from-herdr\r");
    until(&mut rt, "the app to draw at Herdr app's grid", |rt| {
        drawn(rt, &a) == Some(HERDR) && text_of(rt, &a).contains("from-herdr")
    });
    idle(&mut rt);
    assert_eq!(size(&herdr, &a), HERDR, "the app took the size back unused");

    let (x, y) = rt.find("pane-pn-a").expect("pane a");
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    until(&mut rt, "the click to take the size", |rt| {
        size(&herdr, &a) == mine && drawn(rt, &a) == Some(mine)
    });

    herdr_a.resize(HERDR.0, HERDR.1);
    until(&mut rt, "Herdr app's refit", |rt| {
        drawn(rt, &a) == Some(HERDR)
    });
    type_line(&mut rt, "typed");
    until(&mut rt, "typing to take the size", |rt| {
        size(&herdr, &a) == mine && text_of(rt, &a).matches("typed").count() >= 2
    });

    rt.window_focus(false);
    idle(&mut rt);
    herdr_a.resize(HERDR.0, HERDR.1);
    herdr_b.resize(HERDR.0, HERDR.1);
    until(&mut rt, "Herdr app's refit", |rt| {
        drawn(rt, &a) == Some(HERDR) && drawn(rt, &b) == Some(HERDR)
    });
    idle(&mut rt);
    for t in [&a, &b] {
        assert_eq!(
            size(&herdr, t),
            HERDR,
            "a window in the background took the size"
        );
    }
    rt.window_focus(true);
    until(&mut rt, "the window in front to take the sizes", |_| {
        size(&herdr, &a) == mine && size(&herdr, &b) == mine_b
    });

    rt.window_focus(false);
    idle(&mut rt);
    drop((herdr_a, herdr_b));
    core.restart();
    let herdr = eventually(WAIT, "Herdr app to reconnect", || {
        Connection::open(&core.transport(), &ConnectOptions::default()).ok()
    });
    let moved = (HERDR.0 + 10, HERDR.1 + 2);
    let _again = [&a, &b].map(|t| herdr_attach(&herdr, t, moved));
    for t in [&a, &b] {
        eventually(WAIT, "Herdr app's reattach", || {
            (size(&herdr, t) == moved).then_some(())
        });
    }
    let viewers_attached = |rt: &Runtime<State>| {
        [&a, &b]
            .iter()
            .all(|t| rt.state.viewers[t.as_str()].attach == Attach::Attached)
    };
    until(&mut rt, "the app to lose the old connection", |rt| {
        matches!(rt.state.status, Status::Down(_)) || !viewers_attached(rt)
    });
    until(&mut rt, "the app to reattach", |rt| {
        rt.state.status == Status::Connected && viewers_attached(rt)
    });
    idle(&mut rt);
    for t in [&a, &b] {
        assert_eq!(size(&herdr, t), moved, "the app's reattach took the size");
    }
    until(&mut rt, "the app to draw at the new grid", |rt| {
        drawn(rt, &a) == Some(moved) && drawn(rt, &b) == Some(moved)
    });

    rt.window_focus(true);
    until(&mut rt, "the shown panes to take their sizes", |rt| {
        size(&herdr, &a) == mine
            && drawn(rt, &a) == Some(mine)
            && size(&herdr, &b) == mine_b
            && drawn(rt, &b) == Some(mine_b)
    });
    drop(rt);
}
