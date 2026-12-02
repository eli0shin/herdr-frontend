//! The parts of the latency harness (`tests/latency/`, `docs/latency.md`) that need no window, as
//! plain tests: the `--idle` report, from phases made up in memory, Linux's GPU counters read from
//! made-up fdinfo files, and the files Ghostty's control loop polls for. `just latency` runs the harness itself; it opens windows, so under
//! `cargo test` it only says it skipped.

#[allow(dead_code, unused_imports)]
#[path = "../latency/gpu.rs"]
mod gpu;
#[path = "../latency/publish.rs"]
mod publish;
#[path = "../latency/report.rs"]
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

/// A DRM client's fdinfo (`drm-usage-stats`): its device and id, and its time on the engine that
/// draws, whatever the driver calls it. Anything else open isn't a client.
#[test]
fn a_drm_client_is_its_device_id_and_drawing_time() {
    let i915 = "drm-driver:\ti915\ndrm-client-id:\t11\ndrm-pdev:\t0000:00:02.0\n\
                drm-engine-render:\t1500 ns\ndrm-engine-copy:\t7 ns\n\
                drm-engine-capacity-video:\t2\n";
    assert_eq!(
        gpu::drm_client(i915),
        Some((("0000:00:02.0".to_owned(), 11), Some(1500)))
    );
    let amdgpu = "drm-driver:\tamdgpu\ndrm-client-id:\t4\ndrm-engine-gfx:\t42 ns\n";
    assert_eq!(
        gpu::drm_client(amdgpu),
        Some(((String::new(), 4), Some(42)))
    );
    // xe counts cycles, not time: a client with no time, which `times` won't read as none.
    let xe = "drm-driver:\txe\ndrm-client-id:\t3\ndrm-cycles-rcs:\t123\n\
              drm-total-cycles-rcs:\t456\n";
    assert_eq!(gpu::drm_client(xe), Some(((String::new(), 3), None)));
    assert_eq!(gpu::drm_client("pos:\t0\nflags:\t02\n"), None);
}

/// Where the system has no instant busy counter (Linux), a phase's busy share is every client's
/// time over it: 3 s of drawing in a 10 s phase is 30%.
#[test]
fn the_busy_share_is_the_samples_or_every_clients_time() {
    let at =
        |ns: u64| gpu::Times::from([(7, ("app".to_owned(), ns)), (9, ("hypr".to_owned(), ns))]);
    let busy = gpu::busy(&[20.0, 40.0], &at(0), &at(1_500_000_000), 10.0);
    assert!((busy - 30.0).abs() < 1e-9, "{busy}");
    // A client that quits doesn't take its time so far with it.
    if cfg!(target_os = "linux") {
        let quit = gpu::Times::from([(7, ("app".to_owned(), 9_000_000_000))]);
        let left = gpu::Times::from([(8, ("new".to_owned(), 500_000_000))]);
        assert!((gpu::busy(&[], &quit, &left, 10.0) - 5.0).abs() < 1e-9);
    }
}
