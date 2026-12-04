use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, Once};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use herdr_frontend::State;
use rune::Runtime;
use serde_json::Value;

use crate::support::{child, core_processes, stop_owned};

struct Step {
    test: String,
    thread: ThreadId,
    what: String,
    command: Option<String>,
    socket: Option<PathBuf>,
    window: Option<Window>,
    started: Instant,
    deadline: Instant,
    hung: bool,
}

struct Window {
    summary: String,
    frames: u64,
    at: Instant,
}

static STEPS: Mutex<BTreeMap<u64, Step>> = Mutex::new(BTreeMap::new());
static CHANGED: Condvar = Condvar::new();
static NEXT: Mutex<u64> = Mutex::new(0);
static START: Once = Once::new();
static REPORTS: Mutex<Vec<(ThreadId, String)>> = Mutex::new(Vec::new());
static REPORTED: Condvar = Condvar::new();
const REPORT_WAIT: Duration = Duration::from_secs(300);

fn steps() -> MutexGuard<'static, BTreeMap<u64, Step>> {
    STEPS.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Watched(u64);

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
    let thread = std::thread::current();
    let step = Step {
        test: thread.name().unwrap_or("?").to_owned(),
        thread: thread.id(),
        what: what.into(),
        command: None,
        socket: None,
        window: None,
        started: now,
        deadline: now + limit,
        hung: false,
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

    pub fn command(self, command: impl Into<String>) -> Watched {
        let command = command.into();
        self.with(|step| step.command = Some(command));
        self
    }

    pub fn socket(self, socket: &Path) -> Watched {
        self.with(|step| step.socket = Some(socket.to_owned()));
        self
    }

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
        text.push_str(&alive(std::thread::current().id()));
        text
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        let step = steps().remove(&self.0);
        CHANGED.notify_all();
        if step.is_some_and(|s| s.hung) && !std::thread::panicking() {
            panic!("{}", report(std::thread::current().id()));
        }
    }
}

fn report(thread: ThreadId) -> String {
    let reports = REPORTS.lock().unwrap_or_else(|e| e.into_inner());
    let (mut reports, _) = REPORTED
        .wait_timeout_while(reports, REPORT_WAIT, |r| {
            !r.iter().any(|(t, _)| *t == thread)
        })
        .unwrap_or_else(|e| e.into_inner());
    let found = reports.iter().position(|(t, _)| *t == thread);
    found.map(|i| reports.remove(i).1).unwrap_or_else(|| {
        format!("window test watchdog: a step never returned (no report after {REPORT_WAIT:?})")
    })
}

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

fn alive(thread: ThreadId) -> String {
    let mut alive = child::owned(thread);
    for process in core_processes(thread) {
        if !alive.iter().any(|(pid, _)| *pid == process.0) {
            alive.push(process);
        }
    }
    if alive.is_empty() {
        return "\n  the test's processes still alive: none".into();
    }
    let lines: Vec<String> = alive
        .iter()
        .map(|(pid, command)| format!("    {pid} {command}"))
        .collect();
    format!(
        "\n  the test's processes still alive:\n{}",
        lines.join("\n")
    )
}

fn guard() {
    let mut steps = steps();
    loop {
        let now = Instant::now();
        let waiting = steps.values().filter(|s| !s.hung);
        let Some(first) = waiting.map(|s| s.deadline).min() else {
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
        let Some(thread) = steps
            .values()
            .find(|s| !s.hung && s.deadline <= now)
            .map(|s| s.thread)
        else {
            continue;
        };
        let (late, running): (Vec<&Step>, Vec<&Step>) = steps
            .values()
            .filter(|s| s.thread == thread)
            .partition(|s| s.deadline <= now);
        let mut text = String::from("window test watchdog: a step never returned\n");
        for step in late {
            text.push_str(&format!("hung: {}\n", describe(step)));
        }
        for step in running {
            text.push_str(&format!("also running: {}\n", describe(step)));
        }
        for step in steps.values_mut().filter(|s| s.thread == thread) {
            step.hung = true;
        }
        drop(steps);
        text.push_str(alive(thread).trim_start_matches('\n'));
        text.push('\n');
        for line in stop_owned(thread) {
            text.push_str(&format!("{line}\n"));
        }
        child::kill_owned(thread);
        text.push_str("killed the test's child processes; it fails when the hung call returns\n");
        let _ = std::io::stderr().write_all(text.as_bytes());
        REPORTS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((thread, text));
        REPORTED.notify_all();
        steps = self::steps();
    }
}
