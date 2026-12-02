//! An isolated herdr-core for integration tests (`docs/plan.md` "Testing rules").
//!
//! Each core gets its own `HC_SESSION=test-*` and scratch XDG directories under `/tmp` (short, as
//! socket paths must be), with every inherited `HC_*` variable removed, so it never touches the
//! person's core. Dropping it runs `hc server stop` under the same environment. Each core is the
//! test's that made it (its thread): [`stop_owned`] stops the cores of a test that hung (the window
//! tests' watchdog), never another test's in the same process.
//!
//! `hc` comes from `HERDR_TEST_HC`, else wherever `find_hc` finds it. Without one the tests skip,
//! except under CI (`CI` set), where that is a failure.

#![allow(dead_code)]

pub mod child;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use herdr_client::{HcCommand, Transport, find_hc, hc_version};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// How long `hc <args>` may take before it's killed.
const HC_WAIT: Duration = Duration::from_secs(60);

/// A core alive in this process, for [`stop_owned`].
struct Live {
    session: String,
    hc: HcCommand,
    scratch: PathBuf,
    /// The thread, the test, that made it.
    owner: ThreadId,
}

static LIVE: Mutex<Vec<Live>> = Mutex::new(Vec::new());

fn live() -> std::sync::MutexGuard<'static, Vec<Live>> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct IsolatedCore {
    hc: HcCommand,
    scratch: PathBuf,
    session: String,
}

/// The scratch directories each core gets, by variable.
const XDG: [(&str, &str); 5] = [
    ("XDG_STATE_HOME", "state"),
    ("XDG_CONFIG_HOME", "config"),
    ("XDG_RUNTIME_DIR", "run"),
    ("XDG_DATA_HOME", "data"),
    ("XDG_CACHE_HOME", "cache"),
];

/// The `hc` to test with, or `None` to skip.
fn test_hc() -> Option<PathBuf> {
    if let Some(hc) = std::env::var_os("HERDR_TEST_HC") {
        let hc = PathBuf::from(hc);
        assert!(
            hc_version(&hc).is_some(),
            "HERDR_TEST_HC={} is not a working hc",
            hc.display()
        );
        return Some(hc);
    }
    let found = find_hc(None);
    assert!(
        found.is_some() || std::env::var_os("CI").is_none(),
        "no hc to test against: set HERDR_TEST_HC"
    );
    found
}

impl IsolatedCore {
    /// A new isolated core's environment. The core itself starts on the first `hc connect`.
    pub fn new() -> Option<IsolatedCore> {
        let Some(program) = test_hc() else {
            eprintln!("skipped: no hc found (set HERDR_TEST_HC to run against an isolated core)");
            return None;
        };
        let id = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let scratch = PathBuf::from(format!("/tmp/hfc-{id}"));
        let _ = std::fs::remove_dir_all(&scratch);
        let mut hc = HcCommand::new(program);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("HC_") {
                hc = hc.env_remove(key);
            }
        }
        let session = format!("test-hfc{id}");
        assert!(session.starts_with("test-"));
        hc = hc.env("HC_SESSION", &session).env("SHELL", "/bin/sh");
        for (var, dir) in XDG {
            let path = scratch.join(dir);
            std::fs::create_dir_all(&path).unwrap();
            hc = hc.env(var, path);
        }
        live().push(Live {
            session: session.clone(),
            hc: hc.clone(),
            scratch: scratch.clone(),
            owner: std::thread::current().id(),
        });
        Some(IsolatedCore {
            hc,
            scratch,
            session,
        })
    }

    /// A command that reaches this core as another machine, for
    /// `hc machine add --via <it> --name <name>` on a second isolated core: like ssh, it runs
    /// the shell line it is given, here under this core's session and scratch directories, with
    /// this `hc` first on `PATH`. A fake second machine, on this computer.
    pub fn via(&self) -> String {
        let quote = |v: &str| format!("'{}'", v.replace('\'', r"'\''"));
        let bin = self.hc.program().parent().unwrap_or(Path::new("/"));
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut words = vec![
            "env".to_owned(),
            format!("PATH={}", quote(&path)),
            format!("HC_SESSION={}", quote(&self.session)),
            "SHELL=/bin/sh".to_owned(),
        ];
        for (var, dir) in XDG {
            let dir = self.scratch.join(dir);
            words.push(format!("{var}={}", quote(&dir.to_string_lossy())));
        }
        words.push("sh -c".to_owned());
        words.join(" ")
    }

    /// Points `command` at this core, as `hc connect` from it would reach it: inherited `HC_*`
    /// variables removed, this core's session and scratch directories set, and this `hc` first on
    /// `PATH`. For a program that finds its core itself (the app's own binary).
    pub fn isolate<'c>(&self, command: &'c mut Command) -> &'c mut Command {
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("HC_") {
                command.env_remove(key);
            }
        }
        let bin = self.hc.program().parent().unwrap_or(Path::new("/"));
        let mut path = vec![bin.to_path_buf()];
        path.extend(std::env::split_paths(
            &std::env::var_os("PATH").unwrap_or_default(),
        ));
        command
            .env("PATH", std::env::join_paths(path).unwrap())
            .env("HC_SESSION", &self.session)
            .env("SHELL", "/bin/sh");
        for (var, dir) in XDG {
            command.env(var, self.scratch.join(dir));
        }
        command
    }

    pub fn transport(&self) -> Transport {
        Transport::Hc(self.hc.clone())
    }

    /// A scratch folder for terminals to start in.
    pub fn folder(&self) -> &Path {
        &self.scratch
    }

    /// The session, `test-*`.
    pub fn session(&self) -> &str {
        &self.session
    }

    /// Runs `hc <args>` against this core. After 60 s it's killed, and its stderr ends with a
    /// line that says so.
    pub fn hc(&self, args: &[&str]) -> Output {
        hc_for(&self.hc, args, HC_WAIT)
    }

    /// A planned restart of this core: programs keep running and the next core adopts them.
    pub fn restart(&self) {
        let out = self.hc(&["server", "restart"]);
        assert!(
            out.status.success(),
            "hc server restart: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

impl Drop for IsolatedCore {
    fn drop(&mut self) {
        let alive = {
            let mut live = live();
            let before = live.len();
            live.retain(|core| core.session != self.session);
            live.len() < before
        };
        // One the watchdog stopped ([`stop_owned`]) keeps its files, for its report.
        if !alive {
            return;
        }
        if let Err(why) = stop(&self.hc, &self.session, &self.scratch) {
            eprintln!("{why}");
        }
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

/// `hc <args>` under `hc`'s environment, killed after `timeout`.
fn hc_for(hc: &HcCommand, args: &[&str], timeout: Duration) -> Output {
    child::run_for(&mut hc.command(args), timeout, || {
        std::thread::sleep(Duration::from_millis(20))
    })
    .unwrap_or_else(|mut killed| {
        killed.stderr.extend_from_slice(
            format!("\n[hc {args:?} was still running after {timeout:?} and was killed]\n")
                .as_bytes(),
        );
        killed
    })
}

/// `hc server stop` for one core. `Err` says what still runs when it fails: the core's
/// processes, found by its scratch folder (its holder's socket is in it).
fn stop(hc: &HcCommand, session: &str, scratch: &Path) -> Result<(), String> {
    let out = hc_for(hc, &["server", "stop"], HC_WAIT);
    if out.status.success() {
        return Ok(());
    }
    let left: Vec<String> = child::naming(&scratch.display().to_string())
        .into_iter()
        .map(|(pid, command)| format!("  {pid} {command}"))
        .collect();
    Err(format!(
        "isolated core {session}: `hc server stop` failed ({}): {}\n  its processes still running:\n{}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim(),
        if left.is_empty() {
            "  none found".to_owned()
        } else {
            left.join("\n")
        }
    ))
}

/// Stops the cores the test on `thread` made that are still alive, for a test that hung: its
/// programs end as `hc server stop` ends them. Returns a line per core. Another test's cores are
/// left alone.
pub fn stop_owned(thread: ThreadId) -> Vec<String> {
    let cores: Vec<Live> = {
        let mut live = live();
        let (owned, others) = std::mem::take(&mut *live)
            .into_iter()
            .partition(|core| core.owner == thread);
        *live = others;
        owned
    };
    cores
        .iter()
        .map(|core| match stop(&core.hc, &core.session, &core.scratch) {
            Ok(()) => format!(
                "isolated core {}: stopped (its files are kept in {})",
                core.session,
                core.scratch.display()
            ),
            Err(why) => why,
        })
        .collect()
}

/// The processes of the cores the test on `thread` made, found by their scratch folders (a
/// holder's socket is in one), as `pid command` lines.
pub fn core_processes(thread: ThreadId) -> Vec<(u32, String)> {
    let scratches: Vec<String> = live()
        .iter()
        .filter(|core| core.owner == thread)
        .map(|core| core.scratch.display().to_string())
        .collect();
    scratches
        .iter()
        .flat_map(|scratch| child::naming(scratch))
        .collect()
}

/// Polls `f` until it returns `Some`, for up to `timeout`.
pub fn eventually<T>(timeout: Duration, what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(value) = f() {
            return value;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
