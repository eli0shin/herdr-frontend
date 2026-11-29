//! The whole app as the window runs it ([`live`], its home and core link), headless, on an
//! isolated herdr-core and an isolated home, and the real `herdr-frontend` binary as the CLI that
//! drives it (`docs/cli.md`). Shared by `window_control.rs`, `tool_calls.rs` and
//! `harness_probes.rs`; each declares herdr-client's `support` module, which this one uses for
//! the core.
//!
//! Every step that can block is watched ([`watchdog`]): one that times out fails with what it
//! was waiting on, and one stuck in a call that never returns ends the test binary with the
//! same report, its cores stopped and its child processes killed. A CLI call's output goes to
//! files, not pipes (`support::child`).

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

/// How long a step waits for what it's waiting on before it fails.
pub const WAIT: Duration = Duration::from_secs(30);
/// How long a step may block before the watchdog ends the test binary: a step still in one
/// call this long after its own timeout is stuck in it.
pub const HANG: Duration = Duration::from_secs(40);

/// A scratch herdr-frontend home under `/tmp` (socket paths must stay short), removed when
/// dropped. `tag` keeps the tests of one binary, which share a process id, apart.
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

/// A window: the app's runtime, closed (dropped) under the watchdog.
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

/// The window on `core`, serving `home`'s socket. The bundled font, so the settings have
/// nothing to report whatever fonts the machine has installed; the zoom and size stay Eli's
/// defaults.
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

/// A connection of the test's own to `core`, as another client's.
pub fn connect(core: &IsolatedCore) -> Connection {
    let _connecting = watch(format!("connecting to core {}", core.session()), HANG);
    Connection::open(&core.transport(), &ConnectOptions::default()).expect("connect")
}

/// Starts `cat` under `sh` on the core: a terminal that stays up until it's ended.
pub fn run(conn: &Connection, core: &IsolatedCore) -> String {
    run_sh(conn, core, "exec cat")
}

/// Starts `sh -c <script>` on the core, in its scratch folder, kept.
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

/// Whether the core still runs `address`.
pub fn is_live(conn: &Connection, address: &str) -> bool {
    let _getting = watch(format!("terminal.get {address} on the core"), HANG);
    conn.call(TerminalGet {
        terminal: address.into(),
        ..Default::default()
    })
    .wait()
    .is_ok_and(|t| t.is_live())
}

/// The layout document on the core.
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

/// Writes the layout document as another client (Herdr app, say) would.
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

/// Frames until the core's layout satisfies `done`. A `do` answers once the model made its
/// edit; the link writes it to the core just after, on its own connection.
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

/// Frames, as the window draws them while its wakers fire, until `done` holds.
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

/// Runs `herdr-frontend <args>` against `home`, the window drawing frames until it exits.
pub fn cli(rt: &mut Runtime<State>, home: &Path, args: &[&str]) -> Output {
    cli_with(rt, home, args, |_| {})
}

/// Runs `herdr-frontend` with no arguments against `home` and `core`'s environment, the window
/// drawing frames until it exits. Should the launch open a window instead of raising this one,
/// that window is on the isolated core, and it's killed when the wait times out.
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
    let mut command = Command::new(env!("CARGO_BIN_EXE_herdr-frontend"));
    setup(&mut command);
    command.env(HOME_VAR, home).args(args);
    let socket = home.join(SOCKET);
    let watched = watch("the window's answer to the CLI", HANG)
        .command(command_line(home, args))
        .socket(&socket)
        .window(rt);
    let mut child = Captured::spawn(&mut command).expect("spawning herdr-frontend");
    let deadline = Instant::now() + WAIT;
    while child.try_wait().is_none() {
        if Instant::now() >= deadline {
            // Reported while it still runs; dropping it kills it.
            panic!("timed out: {}", watched.report(Some(child.printed())));
        }
        rt.frame(1.0 / 60.0);
        watched.frame(rt);
        std::thread::sleep(Duration::from_millis(2));
    }
    child.finish()
}

/// Runs `herdr-frontend <args>` against `home` with no window drawing.
pub fn cli_without_window(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_herdr-frontend"));
    command.env(HOME_VAR, home).args(args);
    let watched = watch("the CLI, with no window", HANG)
        .command(command_line(home, args))
        .socket(&home.join(SOCKET));
    let mut child = Captured::spawn(&mut command).expect("spawning herdr-frontend");
    let deadline = Instant::now() + WAIT;
    while child.try_wait().is_none() {
        if Instant::now() >= deadline {
            panic!("timed out: {}", watched.report(Some(child.printed())));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    child.finish()
}

/// `HERDR_FRONTEND_HOME=<home> herdr-frontend <args>`, as a report shows it.
fn command_line(home: &Path, args: &[&str]) -> String {
    format!("{HOME_VAR}={} herdr-frontend {args:?}", home.display())
}

pub fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|e| panic!("{e}: {output:?}"))
}

/// `herdr-frontend <args>`, which must exit 0 and print `{"ok": true}`.
pub fn ok(rt: &mut Runtime<State>, home: &Path, args: &[&str]) {
    let out = cli(rt, home, args);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {out:?}");
    assert_eq!(json_of(&out), json!({"ok": true}), "{args:?}");
}

/// `herdr-frontend <args>`, which must exit 1 and print `{"error": error}`.
pub fn fails(rt: &mut Runtime<State>, home: &Path, args: &[&str], error: &str) {
    let out = cli(rt, home, args);
    assert_eq!(out.status.code(), Some(1), "{args:?}: {out:?}");
    assert_eq!(json_of(&out), json!({ "error": error }), "{args:?}");
}

/// `herdr-frontend ls`, which must exit 0.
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
