//! The parts of the latency harness (`tests/latency/`, `docs/latency.md`) that need no window, as
//! plain tests: the `--idle` report, from phases made up in memory, and the files Ghostty's
//! control loop polls for. `just latency` runs the harness itself; it opens windows, so under
//! `cargo test` it only says it skipped.

#[path = "latency/publish.rs"]
mod publish;
#[path = "latency/report.rs"]
mod report;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use publish::publish;
use report::{Phase, report};
use serde_json::{Value, json};

fn phase(name: &str, frames: Option<Vec<Value>>) -> Phase {
    Phase {
        name: name.to_owned(),
        seconds: 10.0,
        app_ms: Some(292.0),
        server_ms: 195.0,
        busy: 46.0,
        frames,
        rune: Vec::new(),
    }
}

/// The table's row for `name`, split into its columns after the name.
fn columns(report: &str, name: &str) -> Vec<String> {
    let line = report
        .lines()
        .find(|l| l.trim_start().starts_with(name))
        .unwrap_or_else(|| panic!("no row {name:?} in\n{report}"));
    line.trim_start()[name.len()..]
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_phase_with_no_frame_trace_reports_its_frames_as_unknown() {
    // Ghostty writes no trace, so its frame rates weren't measured: not zero.
    let out = report(&[phase("Ghostty, yes", None)], None);
    assert_eq!(
        columns(&out, "Ghostty, yes"),
        ["-", "-", "-", "292", "195", "46%"],
        "{out}"
    );
    assert!(
        !out.contains("\nGhostty, yes\n"),
        "no per-frame section without frames:\n{out}"
    );
}

#[test]
fn a_traced_phase_that_drew_nothing_reports_zero_frames() {
    let out = report(&[phase("no agent working", Some(Vec::new()))], None);
    assert_eq!(
        columns(&out, "no agent working"),
        ["0.0", "0.0", "0.0", "292", "195", "46%"],
        "{out}"
    );
}

#[test]
fn a_traced_phase_reports_its_frame_rates() {
    let frames = (0..20)
        .map(|n| {
            let mut frame = json!({ "frame": n, "drawn": n as f64 * 16.7, "snapshots": n % 2 });
            if n % 4 != 0 {
                frame["presented"] = json!(n as f64 * 16.7 + 30.0);
            }
            if n == 3 {
                frame["urgent"] = json!(true);
            }
            frame
        })
        .collect();
    let out = report(&[phase("streaming yes", Some(frames))], None);
    assert_eq!(
        columns(&out, "streaming yes"),
        ["2.0", "1.5", "1.0", "292", "195", "46%"],
        "{out}"
    );
    assert!(
        out.contains(
            "\nstreaming yes\n  frames drawn urgent (for an echo): 1 of 20\n  \
             app GPU per frame drawn: 146.00 ms\n"
        ),
        "{out}"
    );
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-latency-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_published_file_replaces_the_old_one_and_leaves_nothing_else() {
    let dir = scratch("publish");
    let next = dir.join("next");
    publish(&next, "yes 0123").unwrap();
    assert_eq!(std::fs::read_to_string(&next).unwrap(), "yes 0123");
    publish(&next, "perl agent.pl").unwrap();
    assert_eq!(std::fs::read_to_string(&next).unwrap(), "perl agent.pl");
    assert_eq!(names(&dir), ["next"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_reader_polling_for_a_published_command_never_reads_it_empty() {
    // As Ghostty's control loop does: wait for `next`, read it, remove it. The reader polls with
    // no sleep, so a command written in place (created empty, then written) is caught empty.
    let dir = scratch("poll");
    let next = dir.join("next");
    let done = AtomicBool::new(false);
    let command = "while :; do cat '/tmp/stream.txt'; done";
    let empty = std::thread::scope(|s| {
        let reader = s.spawn(|| {
            let mut empty = 0;
            while !done.load(Ordering::Acquire) {
                if next.exists() {
                    let read = std::fs::read_to_string(&next).unwrap_or_default();
                    if read.is_empty() {
                        empty += 1;
                    }
                    let _ = std::fs::remove_file(&next);
                }
            }
            empty
        });
        for _ in 0..2000 {
            publish(&next, command).unwrap();
            let start = Instant::now();
            while next.exists() {
                assert!(start.elapsed() < Duration::from_secs(5), "never read");
                std::hint::spin_loop();
            }
        }
        done.store(true, Ordering::Release);
        reader.join().unwrap()
    });
    assert_eq!(empty, 0, "the reader read an empty command {empty} times");
    std::fs::remove_dir_all(&dir).unwrap();
}
