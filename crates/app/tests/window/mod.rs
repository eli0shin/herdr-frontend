#![allow(dead_code)]

pub mod watchdog;

use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use herdr_client::{ConnectOptions, Connection};
use herdr_frontend::control::{HOME_VAR, SOCKET};
use herdr_frontend::home::Home;
use herdr_frontend::link::Live;
use herdr_frontend::{SIZE, State, live};
use herdr_proto::methods::{DocGet, DocSet, TerminalGet, TerminalRun};
use rune::{Env, Runtime};
use serde_json::{Value, json};

use crate::support::IsolatedCore;
use crate::support::child::Captured;
use watchdog::watch;

pub const WAIT: Duration = Duration::from_secs(30);
pub const HANG: Duration = Duration::from_secs(40);

pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Scratch {
        let dir = PathBuf::from(format!("/tmp/hf-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Window {
    rt: Option<Runtime<State>>,
    socket: Option<PathBuf>,
}

impl Window {
    pub fn new(rt: Runtime<State>) -> Window {
        let socket = rt.state.control_socket().map(Path::to_owned);
        Window {
            rt: Some(rt),
            socket,
        }
    }
}

impl Deref for Window {
    type Target = Runtime<State>;
    fn deref(&self) -> &Runtime<State> {
        self.rt.as_ref().expect("the window is open")
    }
}

impl DerefMut for Window {
    fn deref_mut(&mut self) -> &mut Runtime<State> {
        self.rt.as_mut().expect("the window is open")
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let mut closing = watch("closing the window", HANG);
        if let Some(socket) = &self.socket {
            closing = closing.socket(socket);
        }
        drop(self.rt.take());
        drop(closing);
    }
}

pub fn open(core: &IsolatedCore, home: &Path) -> Window {
    std::fs::write(
        home.join("settings.json"),
        r#"{"font": "JetBrains Mono", "ui_font": "JetBrains Mono"}"#,
    )
    .expect("settings.json");
    let socket = home.join(SOCKET);
    let opening = watch("opening the window", HANG).socket(&socket);
    let rt = live(Live::new(core.transport()), Some(Home::at(home)))
        .headless_runtime(SIZE, Env::new(true, 2.0));
    drop(opening);
    let window = Window::new(rt);
    assert_eq!(window.socket.as_deref(), Some(socket.as_path()));
    window
}

pub fn connect(core: &IsolatedCore) -> Connection {
    let _connecting = watch(format!("connecting to core {}", core.session()), HANG);
    Connection::open(&core.transport(), &ConnectOptions::default()).expect("connect")
}

pub fn run(conn: &Connection, core: &IsolatedCore) -> String {
    run_sh(conn, core, "exec cat")
}

pub fn run_sh(conn: &Connection, core: &IsolatedCore, script: &str) -> String {
    let _running = watch(format!("terminal.run {script:?} on the core"), HANG);
    conn.call(TerminalRun {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        cwd: Some(core.folder().display().to_string()),
        keep: true,
        ..Default::default()
    })
    .wait()
    .expect("terminal.run")
    .terminal
    .address
}

pub fn is_live(conn: &Connection, address: &str) -> bool {
    let _getting = watch(format!("terminal.get {address} on the core"), HANG);
    conn.call(TerminalGet {
        terminal: address.into(),
        ..Default::default()
    })
    .wait()
    .is_ok_and(|t| t.is_live())
}

pub fn layout(conn: &Connection) -> Value {
    let _reading = watch("doc.get herdr-app on the core", HANG);
    conn.call(DocGet {
        name: "herdr-app".into(),
        ..Default::default()
    })
    .wait()
    .expect("doc.get")
    .value
}

pub fn set_layout(conn: &Connection, doc: Value) {
    let _writing = watch("doc.get and doc.set herdr-app on the core", HANG);
    let read = conn
        .call(DocGet {
            name: "herdr-app".into(),
            ..Default::default()
        })
        .wait()
        .expect("doc.get");
    conn.call(DocSet {
        name: "herdr-app".into(),
        value: doc,
        version: read.version,
        ..Default::default()
    })
    .wait()
    .expect("doc.set");
}

pub fn layout_until(
    rt: &mut Runtime<State>,
    conn: &Connection,
    what: &str,
    done: impl Fn(&Value) -> bool,
) {
    until(rt, what, |_| done(&layout(conn)));
}

pub fn space_in<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    doc["spaces"].as_array()?.iter().find(|s| s["id"] == id)
}

pub fn until(
    rt: &mut Runtime<State>,
    what: &str,
    mut done: impl FnMut(&mut Runtime<State>) -> bool,
) {
    let mut watched = watch(format!("waiting for {what}"), HANG).window(rt);
    if let Some(socket) = rt.state.control_socket() {
        watched = watched.socket(socket);
    }
    let deadline = Instant::now() + WAIT;
    loop {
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

pub fn cli(rt: &mut Runtime<State>, home: &Path, args: &[&str]) -> Output {
    cli_with(rt, home, args, |_| {})
}

pub fn bare_launch(rt: &mut Runtime<State>, core: &IsolatedCore, home: &Path) -> Output {
    cli_with(rt, home, &[], |command| {
        core.isolate(command);
    })
}

fn cli_with(
    rt: &mut Runtime<State>,
    home: &Path,
    args: &[&str],
    setup: impl FnOnce(&mut Command),
) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_horde"));
    setup(&mut command);
    command.env(HOME_VAR, home).args(args);
    let socket = home.join(SOCKET);
    let watched = watch("the window's answer to the CLI", HANG)
        .command(command_line(home, args))
        .socket(&socket)
        .window(rt);
    let mut child = Captured::spawn(&mut command).expect("spawning horde");
    let deadline = Instant::now() + WAIT;
    while child.try_wait().is_none() {
        if Instant::now() >= deadline {
            panic!("timed out: {}", watched.report(Some(child.printed())));
        }
        rt.frame(1.0 / 60.0);
        watched.frame(rt);
        std::thread::sleep(Duration::from_millis(2));
    }
    child.finish()
}

pub fn cli_without_window(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_horde"));
    command.env(HOME_VAR, home).args(args);
    let watched = watch("the CLI, with no window", HANG)
        .command(command_line(home, args))
        .socket(&home.join(SOCKET));
    let mut child = Captured::spawn(&mut command).expect("spawning horde");
    let deadline = Instant::now() + WAIT;
    while child.try_wait().is_none() {
        if Instant::now() >= deadline {
            panic!("timed out: {}", watched.report(Some(child.printed())));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    child.finish()
}

fn command_line(home: &Path, args: &[&str]) -> String {
    format!("{HOME_VAR}={} horde {args:?}", home.display())
}

pub fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"))
}

pub fn ok(rt: &mut Runtime<State>, home: &Path, args: &[&str]) {
    let out = cli(rt, home, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {out:?}");
    assert_eq!(json_of(&out), json!({"ok": true}), "{args:?}");
}

pub fn fails(rt: &mut Runtime<State>, home: &Path, args: &[&str], error: &str) {
    let out = cli(rt, home, args);
    assert_eq!(out.status.code(), Some(1), "{args:?}: {out:?}");
    assert_eq!(json_of(&out), json!({ "error": error }), "{args:?}");
}

pub fn ls(rt: &mut Runtime<State>, home: &Path) -> Value {
    let out = cli(rt, home, &["ls"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    json_of(&out)
}

pub fn status(rt: &mut Runtime<State>, home: &Path) -> Value {
    let out = cli(rt, home, &["status"]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    json_of(&out)
}
