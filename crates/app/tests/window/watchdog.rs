//! The window tests' hard timeout. Every step that can block runs watched ([`watch`]): opening
//! or closing the window, a frame loop, a CLI call, a call to the core. A step past its limit is
//! stuck in a call that doesn't return (a frame, a drop, a read), so no assertion of its own can
//! fail it. This thread then prints what it was waiting on (the command, the socket, the
//! window's state, the processes still alive), stops every isolated core in the process, kills
//! every process the tests started, and exits the test binary, so nothing is left running.
//!
//! Steps that loop have their own, shorter deadline and fail the test with the same report
//! ([`Watched::report`]); the watchdog is for the call that never returns.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use herdr_frontend::State;
use rune::Runtime;
use serde_json::Value;

use crate::support::{child, stop_all};

struct Step {
    test: String,
    what: String,
    command: Option<String>,
    socket: Option<PathBuf>,
    window: Option<Window>,
    started: Instant,
    deadline: Instant,
}

/// The window as a step last saw it.
struct Window {
    summary: String,
    frames: u64,
    at: Instant,
}

static STEPS: Mutex<BTreeMap<u64, Step>> = Mutex::new(BTreeMap::new());
static CHANGED: Condvar = Condvar::new();
static NEXT: Mutex<u64> = Mutex::new(0);
static START: Once = Once::new();

fn steps() -> MutexGuard<'static, BTreeMap<u64, Step>> {
    STEPS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A step being watched, until dropped.
pub struct Watched(u64);

/// Watches `what` for `limit`.
pub fn watch(what: impl Into<String>, limit: Duration) -> Watched {
    START.call_once(|| {
        std::thread::Builder::new()
            .name("window-test-watchdog".into())
            .spawn(guard)
            .expect("spawning the watchdog");
    });
    let id = {
        let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
        *next += 1;
        *next
    };
    let now = Instant::now();
    let step = Step {
        test: std::thread::current().name().unwrap_or("?").to_owned(),
        what: what.into(),
        command: None,
        socket: None,
        window: None,
        started: now,
        deadline: now + limit,
    };
    steps().insert(id, step);
    CHANGED.notify_all();
    Watched(id)
}

impl Watched {
    fn with(&self, f: impl FnOnce(&mut Step)) {
        if let Some(step) = steps().get_mut(&self.0) {
            f(step);
        }
    }

    /// The command line it runs.
    pub fn command(self, command: impl Into<String>) -> Watched {
        let command = command.into();
        self.with(|step| step.command = Some(command));
        self
    }

    /// The control socket it talks to.
    pub fn socket(self, socket: &Path) -> Watched {
        self.with(|step| step.socket = Some(socket.to_owned()));
        self
    }

    /// The window drew a frame: counts it, and reads its state again at most every 100 ms.
    pub fn frame(&self, rt: &Runtime<State>) {
        let now = Instant::now();
        let stale = steps()
            .get(&self.0)
            .and_then(|s| s.window.as_ref())
            .is_none_or(|w| now - w.at >= Duration::from_millis(100));
        let summary = stale.then(|| window_summary(rt));
        self.with(|step| {
            let window = step.window.get_or_insert_with(|| Window {
                summary: String::new(),
                frames: 0,
                at: now,
            });
            window.frames += 1;
            if let Some(summary) = summary {
                window.summary = summary;
                window.at = now;
            }
        });
    }

    /// The window's state now, before the first frame.
    pub fn window(self, rt: &Runtime<State>) -> Watched {
        let summary = window_summary(rt);
        self.with(|step| {
            step.window = Some(Window {
                summary,
                frames: 0,
                at: Instant::now(),
            })
        });
        self
    }

    /// What it waits on, the processes still alive and, given, the output of the CLI it ran:
    /// the message a step that timed out fails with.
    pub fn report(&self, printed: Option<(String, String)>) -> String {
        let mut text = steps()
            .get(&self.0)
            .map(describe)
            .unwrap_or_else(|| "a step that already ended".into());
        if let Some((out, err)) = printed {
            text.push_str(&format!(
                "\n  its stdout: {:?}\n  its stderr: {:?}",
                out.trim(),
                err.trim()
            ));
        }
        text.push_str(&alive());
        text
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        steps().remove(&self.0);
        CHANGED.notify_all();
    }
}

/// What the window shows: its core connection, its spaces, and its `status`.
fn window_summary(rt: &Runtime<State>) -> String {
    let spaces = rt.state.model.ls()["spaces"].as_array().map_or(0, Vec::len);
    format!(
        "core {:?}, {spaces} spaces, status {}",
        rt.state.status,
        Value::Object(rt.state.model.status())
    )
}

fn describe(step: &Step) -> String {
    let now = Instant::now();
    let mut text = format!(
        "{}: {} for {:.1} s",
        step.test,
        step.what,
        (now - step.started).as_secs_f64()
    );
    if let Some(command) = &step.command {
        text.push_str(&format!("\n  command: {command}"));
    }
    if let Some(socket) = &step.socket {
        let there = if socket.exists() { "there" } else { "missing" };
        text.push_str(&format!("\n  socket: {} ({there})", socket.display()));
    }
    if let Some(window) = &step.window {
        text.push_str(&format!(
            "\n  window, {} frames drawn in the step, as of {:.1} s ago: {}",
            window.frames,
            (now - window.at).as_secs_f64(),
            window.summary
        ));
    }
    text
}

/// The processes this one started that still run, as report lines.
fn alive() -> String {
    let alive = child::descendants();
    if alive.is_empty() {
        return "\n  child processes still alive: none".into();
    }
    let lines: Vec<String> = alive
        .iter()
        .map(|(pid, command)| format!("    {pid} {command}"))
        .collect();
    format!("\n  child processes still alive:\n{}", lines.join("\n"))
}

/// The watchdog's thread: waits for the first deadline, and ends the binary when one passes.
fn guard() {
    let mut steps = steps();
    loop {
        let now = Instant::now();
        let Some(first) = steps.values().map(|s| s.deadline).min() else {
            steps = CHANGED.wait(steps).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        if first > now {
            steps = CHANGED
                .wait_timeout(steps, first - now)
                .unwrap_or_else(|e| e.into_inner())
                .0;
            continue;
        }
        let (late, running): (Vec<&Step>, Vec<&Step>) =
            steps.values().partition(|s| s.deadline <= now);
        let mut text = String::from("window test watchdog: a step never returned\n");
        for step in late {
            text.push_str(&format!("hung: {}\n", describe(step)));
        }
        for step in running {
            text.push_str(&format!("also running: {}\n", describe(step)));
        }
        drop(steps);
        text.push_str(alive().trim_start_matches('\n'));
        text.push('\n');
        // The cores first, so their programs end as `hc server stop` ends them, then whatever
        // this process started: `hc connect`s, CLI calls.
        for line in stop_all() {
            text.push_str(&format!("{line}\n"));
        }
        child::kill_descendants();
        text.push_str("killed every child process; exiting\n");
        // Past the test harness's capture, which would keep this until the test ends.
        let _ = std::io::stderr().write_all(text.as_bytes());
        std::process::exit(101);
    }
}
