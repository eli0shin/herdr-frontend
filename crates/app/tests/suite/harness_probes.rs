use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::support::IsolatedCore;
use crate::window::watchdog::watch;
use crate::window::{HANG, Scratch, WAIT, Window, connect, run, set_layout};
use herdr_frontend::control::SOCKET;
use herdr_frontend::fixtures::{pane, split, tab};
use herdr_frontend::home::Home;
use herdr_frontend::link::Live;
use herdr_frontend::{SIZE, State, live_with};
use rune::{Env, Runtime};
use serde_json::{Value, json};

fn open(core: &IsolatedCore, home: &Path, probes: bool) -> Window {
    let _opening = watch("opening the window", HANG).socket(&home.join(SOCKET));
    Window::new(
        live_with(Live::new(core.transport()), Some(Home::at(home)), probes)
            .headless_runtime(SIZE, Env::new(true, 2.0)),
    )
}

fn until(rt: &mut Runtime<State>, what: &str, mut done: impl FnMut(&mut Runtime<State>) -> bool) {
    let mut watched = watch(format!("waiting for {what}"), HANG).window(rt);
    if let Some(socket) = rt.state.control_socket() {
        watched = watched.socket(socket);
    }
    let deadline = Instant::now() + WAIT;
    loop {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        watched.frame(rt);
        if done(rt) {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out: {}", watched.report(None));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ask(rt: &mut Runtime<State>, home: &Path, request: Value) -> Value {
    let socket = home.join(SOCKET);
    let asking = std::thread::spawn(move || {
        let mut stream = UnixStream::connect(&socket).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.write_all(format!("{request}\n").as_bytes()).unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    });
    until(rt, "the window's answer", |_| asking.is_finished());
    asking.join().unwrap()
}

fn text_of(rt: &Runtime<State>, address: &str) -> String {
    rt.state
        .viewers
        .get(address)
        .and_then(|v| v.pane.as_ref())
        .map(|p| p.snapshot.text())
        .unwrap_or_default()
}

#[test]
fn a_harness_window_takes_keys_and_reports_itself() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let address = run(&conn, &core);
    let doc = json!({"spaces": [{"id": "sp-1", "name": "work", "tabs": [
        tab("tb-1", "1", split("tb-1", "row", vec![pane("pn-a", &address)])),
    ]}]});
    set_layout(&conn, doc);

    let scratch = Scratch::new("probe-on");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home, true);
    until(&mut rt, "the terminal attached", |rt| {
        rt.state.in_use() == Some(address.as_str())
    });

    assert_eq!(
        ask(&mut rt, home, json!({"type": "typed-by-harness\n"})),
        json!({"ok": true})
    );
    until(&mut rt, "the typed line on screen", |rt| {
        text_of(rt, &address).matches("typed-by-harness").count() >= 2
    });
    assert_eq!(
        ask(&mut rt, home, json!({"keys": "shift-o k enter"})),
        json!({"ok": true})
    );
    until(&mut rt, "the chords on screen", |rt| {
        text_of(rt, &address).matches("Ok").count() >= 2
    });
    assert_eq!(
        ask(&mut rt, home, json!({"keys": "hyper-x"})),
        json!({"error": "keys: can't read the key \"hyper-x\""})
    );

    let window = ask(&mut rt, home, json!({"window": true}));
    assert_eq!(window["window"], Value::Null);
    assert_eq!(window["pid"], json!(std::process::id()));
    assert_eq!(
        ask(&mut rt, home, json!({"tree": true})),
        json!({"error": "the window has drawn no frame yet"})
    );
}

#[test]
fn a_window_the_harness_didnt_start_refuses_its_requests() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let scratch = Scratch::new("probe-off");
    let home = scratch.0.as_path();
    let mut rt = open(&core, home, false);
    for request in [
        json!({"keys": "ctrl-c"}),
        json!({"type": "rm -rf ~\n"}),
        json!({"tree": true}),
        json!({"window": true}),
    ] {
        assert_eq!(
            ask(&mut rt, home, request),
            json!({
                "error": "expected { do }, { ls }, { commands }, { status }, { raise } or { restart }"
            })
        );
    }
}
