//! Child processes for tests: their output goes to files instead of pipes, and one still running
//! when the test lets go of it (a timeout, a failed assertion) is killed.
//!
//! On macOS a pipe is made close-on-exec only after it is made (`pipe`, then `fcntl`: there is no
//! `pipe2`), so a child that another thread spawns in between inherits its write end. Reading the
//! pipe to its end then waits for that other child to exit as well. When that child is a window's
//! own `hc connect`, which lives until the test drops the window, the read never ends: the test
//! hangs with its core running. Files are opened close-on-exec at once, and reading one never
//! waits for a writer. Children start under herdr-client's spawn lock
//! ([`herdr_client::process::spawn`]), so none inherits a socket the test is making.
//!
//! Each child is the test's that started it (its thread, [`owned`]): a test that hangs has its
//! own children killed ([`kill_owned`]), never another test's in the same process.

#![allow(dead_code)]

use std::fs::File;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// The children running, by process id, with the thread (the test) that started each.
static RUNNING: Mutex<Vec<(u32, ThreadId)>> = Mutex::new(Vec::new());

fn running() -> MutexGuard<'static, Vec<(u32, ThreadId)>> {
    RUNNING.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running child whose stdout and stderr go to scratch files, removed when it's dropped.
pub struct Captured {
    child: Child,
    files: [PathBuf; 2],
    status: Option<ExitStatus>,
}

impl Captured {
    /// Spawns `command`, its stdin `/dev/null`.
    pub fn spawn(command: &mut Command) -> std::io::Result<Captured> {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let base = format!("/tmp/hfo-{}-{n}", std::process::id());
        let files = [
            PathBuf::from(format!("{base}.out")),
            PathBuf::from(format!("{base}.err")),
        ];
        let spawned = File::create(&files[0])
            .and_then(|out| Ok((out, File::create(&files[1])?)))
            .and_then(|(out, err)| {
                herdr_client::process::spawn(command.stdin(Stdio::null()).stdout(out).stderr(err))
            });
        match spawned {
            Ok(child) => {
                running().push((child.id(), std::thread::current().id()));
                Ok(Captured {
                    child,
                    files,
                    status: None,
                })
            }
            Err(e) => {
                for file in &files {
                    let _ = std::fs::remove_file(file);
                }
                Err(e)
            }
        }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Its exit status, once it has exited.
    pub fn try_wait(&mut self) -> Option<ExitStatus> {
        if self.status.is_none() {
            self.status = self.child.try_wait().ok().flatten();
            if self.status.is_some() {
                // Reaped: its id may go to another process.
                let id = self.child.id();
                running().retain(|(pid, _)| *pid != id);
            }
        }
        self.status
    }

    /// What it has printed so far.
    pub fn printed(&self) -> (String, String) {
        let read = |file: &PathBuf| {
            String::from_utf8_lossy(&std::fs::read(file).unwrap_or_default()).into_owned()
        };
        (read(&self.files[0]), read(&self.files[1]))
    }

    /// Its output, killing it first if it still runs.
    pub fn finish(mut self) -> Output {
        let status = match self.try_wait() {
            Some(status) => status,
            None => {
                let _ = self.child.kill();
                self.child.wait().expect("waiting for a killed child")
            }
        };
        self.status = Some(status);
        let read = |file: &PathBuf| std::fs::read(file).unwrap_or_default();
        Output {
            status,
            stdout: read(&self.files[0]),
            stderr: read(&self.files[1]),
        }
    }
}

impl Drop for Captured {
    fn drop(&mut self) {
        if self.try_wait().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        let id = self.child.id();
        running().retain(|(pid, _)| *pid != id);
        for file in &self.files {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Runs `command` to its end, calling `tick` between checks. `Err` holds what it printed when
/// it was still running after `timeout` and was killed.
pub fn run_for(
    command: &mut Command,
    timeout: Duration,
    mut tick: impl FnMut(),
) -> Result<Output, Output> {
    let mut child =
        Captured::spawn(command).unwrap_or_else(|e| panic!("spawning {command:?}: {e}"));
    let deadline = Instant::now() + timeout;
    while child.try_wait().is_none() {
        if Instant::now() >= deadline {
            return Err(child.finish());
        }
        tick();
    }
    Ok(child.finish())
}

/// How long [`output`] lets a child run.
const OUTPUT_TIMEOUT: Duration = Duration::from_secs(300);

/// Runs `command` to its end and returns its output, as `Command::output` does, but started under
/// the spawn lock with its output in files ([`Captured`]), so no other test's child holds its
/// pipes and it holds no other test's sockets. Fails the test when it still runs after 5 min.
pub fn output(command: &mut Command) -> Output {
    run_for(command, OUTPUT_TIMEOUT, || {
        std::thread::sleep(Duration::from_millis(2))
    })
    .unwrap_or_else(|out| panic!("{command:?} still ran after {OUTPUT_TIMEOUT:?}: {out:?}"))
}

/// `pid ppid command` for every process, from `ps`.
fn processes() -> Vec<(u32, u32, String)> {
    let mut ps = Command::new("/bin/ps");
    ps.args(["-A", "-o", "pid=,ppid=,command="]);
    let Ok(out) = run_for(&mut ps, Duration::from_secs(10), || {
        std::thread::sleep(Duration::from_millis(5))
    }) else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let ppid = words.next()?.parse().ok()?;
            Some((pid, ppid, words.collect::<Vec<_>>().join(" ")))
        })
        .collect()
}

/// Process `pid` and its children and theirs, as `pid command` lines, `ps` itself left out.
pub fn tree(pid: u32) -> Vec<(u32, String)> {
    trees(&processes(), [pid])
}

/// The children the test on `thread` started that still run, and theirs, as `pid command` lines.
pub fn owned(thread: ThreadId) -> Vec<(u32, String)> {
    let started: Vec<u32> = running()
        .iter()
        .filter(|(_, owner)| *owner == thread)
        .map(|(pid, _)| *pid)
        .collect();
    trees(&processes(), started)
}

/// `roots` that are in `all`, and their descendants.
fn trees(all: &[(u32, u32, String)], roots: impl IntoIterator<Item = u32>) -> Vec<(u32, String)> {
    let mut found = Vec::new();
    let mut parents = Vec::new();
    for root in roots {
        if let Some((pid, _, command)) = all.iter().find(|(pid, ..)| *pid == root) {
            found.push((*pid, command.clone()));
            parents.push(*pid);
        }
    }
    while let Some(parent) = parents.pop() {
        for (pid, ppid, command) in all {
            if *ppid == parent && !command.starts_with("/bin/ps ") {
                found.push((*pid, command.clone()));
                parents.push(*pid);
            }
        }
    }
    found
}

/// The processes whose command line names `needle` (a core's scratch folder, say), as
/// `pid command` lines.
pub fn naming(needle: &str) -> Vec<(u32, String)> {
    processes()
        .into_iter()
        .filter(|(_, _, command)| command.contains(needle) && !command.starts_with("/bin/ps "))
        .map(|(pid, _, command)| (pid, command))
        .collect()
}

/// Kills the children the test on `thread` started, and theirs ([`owned`]).
pub fn kill_owned(thread: ThreadId) {
    kill(owned(thread).into_iter().map(|(pid, _)| pid));
}

/// Sends SIGKILL to `pids`.
pub fn kill(pids: impl IntoIterator<Item = u32>) {
    let pids: Vec<String> = pids.into_iter().map(|pid| pid.to_string()).collect();
    if pids.is_empty() {
        return;
    }
    let mut kill = Command::new("/bin/kill");
    kill.arg("-9").args(&pids);
    let _ = run_for(&mut kill, Duration::from_secs(10), || {
        std::thread::sleep(Duration::from_millis(5))
    });
}
