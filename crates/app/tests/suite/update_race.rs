//! The updates' check and download finish while other threads start long-lived children
//! (`docs/release.md` "Waiting on children"). On macOS a child started while another thread
//! makes a child's pipes inherits them, as the window's `hc connect` once inherited `curl`'s, and
//! reading a pipe to its end then waits for that unrelated child.
//!
//! Each race runs in a process of its own (`own_process`): the spawner here starts children
//! without the process-wide lock on purpose, and those children would also hold the sockets and
//! pipes of any other test running in the same process. The release URL and the `PATH` each race
//! runs with go to that process, not this one's environment.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc;
use std::time::Duration;

use herdr_frontend::update::{RELEASE_URL_VAR, Release, Version, stage};

use crate::own_process;

/// Threads that keep starting children without `herdr_client::process::spawn`'s lock, as an
/// unrelated `hc connect` once did. Each child that inherited anything is kept running for a
/// minute (one that read such a pipe to its end would wait that long), the others end at once.
/// Stops, and ends the children, when dropped.
struct Spawner {
    stop: Arc<AtomicBool>,
    threads: Vec<std::thread::JoinHandle<Vec<Child>>>,
}

impl Spawner {
    /// Four threads, for more chances at the moment a pipe is open.
    fn start() -> Spawner {
        let stop = Arc::new(AtomicBool::new(false));
        let threads = (0..4)
            .map(|_| {
                let stopping = stop.clone();
                std::thread::spawn(move || {
                    let mut kept = Vec::new();
                    // Bounded well under the processes a user may run.
                    while !stopping.load(SeqCst) && kept.len() < 25 {
                        let Ok(mut child) = Command::new("/bin/sleep")
                            .arg("60")
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null())
                            .spawn()
                        else {
                            break;
                        };
                        if open_files(child.id()) > 3 {
                            kept.push(child);
                        } else {
                            let _ = child.kill();
                            let _ = child.wait();
                        }
                    }
                    kept
                })
            })
            .collect();
        Spawner { stop, threads }
    }
}

impl Drop for Spawner {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        for thread in self.threads.drain(..) {
            for mut child in thread.join().unwrap_or_default() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// How many files process `pid` has open (up to 64).
#[cfg(target_os = "macos")]
fn open_files(pid: u32) -> usize {
    let mut fds = [libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    }; 64];
    // SAFETY: the buffer is as long as the size passed.
    let bytes = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            std::mem::size_of_val(&fds) as libc::c_int,
        )
    };
    usize::try_from(bytes).unwrap_or(0) / std::mem::size_of::<libc::proc_fdinfo>()
}

#[cfg(not(target_os = "macos"))]
fn open_files(pid: u32) -> usize {
    std::fs::read_dir(format!("/proc/{pid}/fd")).map_or(0, Iterator::count)
}

/// Runs `job` `times` times while a [`Spawner`] runs, and fails if one takes 10 s: any that
/// read a pipe the spawner's children inherited would wait the 60 s they live.
fn races(times: usize, job: impl Fn() + Send + 'static) {
    let _spawner = Spawner::start();
    let (done, finished) = mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..times {
            job();
            if done.send(()).is_err() {
                return;
            }
        }
    });
    for i in 0..times {
        assert!(
            finished.recv_timeout(Duration::from_secs(10)).is_ok(),
            "run {i} of {times} never finished"
        );
    }
}

fn scratch() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("herdr-frontend-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Where each race stages: the folder its parent made, beside `latest.json`.
fn stage_dir() -> PathBuf {
    let json = std::env::var(RELEASE_URL_VAR).expect("the release URL, from the parent test");
    Path::new(json.strip_prefix("file://").expect("a file URL")).with_file_name("update")
}

/// Generous: each of a race's 300 runs fails its own test at 10 s.
const RACE_TIMEOUT: Duration = Duration::from_secs(600);

#[test]
fn the_check_and_the_download_finish_while_another_thread_starts_long_lived_children() {
    let dir = scratch();
    let json = dir.join("latest.json");
    // This platform's download: the .dmg on macOS, the tarball on Linux.
    let download = herdr_frontend::update::Layout::HERE
        .download(&herdr_frontend::update::Version::parse("0.1.5").unwrap());
    let release = serde_json::json!({
        "tag_name": "v0.1.5",
        "assets": [{ "name": download }, { "name": format!("{download}.sha256") }],
    });
    std::fs::write(&json, release.to_string()).unwrap();
    let url = format!("file://{}", json.display());
    let url = (RELEASE_URL_VAR, OsStr::new(&url));

    // The check: `curl` reads the release.
    own_process::run(
        "update_race::the_check_races_long_lived_children",
        &[url],
        RACE_TIMEOUT,
    );

    // The download: `install.sh` runs, and with no `PATH` fails at once, at its first check
    // (`uname`), so it can run as often as the check.
    let no_bin = dir.join("no-bin");
    own_process::run(
        "update_race::the_download_races_long_lived_children",
        &[url, ("PATH", no_bin.as_os_str())],
        RACE_TIMEOUT,
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "runs in a process of its own, from the_check_and_the_download_finish_…"]
fn the_check_races_long_lived_children() {
    if own_process::skip("update_race::the_check_races_long_lived_children") {
        return;
    }
    let stage_dir = stage_dir();
    races(300, move || {
        assert_eq!(
            Release::latest(&stage_dir),
            Ok(Release {
                version: Version::parse("0.1.5").unwrap(),
                ready: true,
            })
        );
    });
}

#[test]
#[ignore = "runs in a process of its own, from the_check_and_the_download_finish_…"]
fn the_download_races_long_lived_children() {
    if own_process::skip("update_race::the_download_races_long_lived_children") {
        return;
    }
    let stage_dir = stage_dir();
    races(300, move || {
        let why = stage(&stage_dir, &Version::parse("0.1.5").unwrap()).unwrap_err();
        assert!(why.starts_with("needs uname"), "{why}");
    });
}
