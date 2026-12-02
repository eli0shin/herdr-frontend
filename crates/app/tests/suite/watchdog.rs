//! The window tests' watchdog (`tests/window/watchdog.rs`) on a hung test beside one that isn't:
//! the hung test fails with the watchdog's report even when stopping its core frees the call at
//! once, and the other test's core keeps running.
//!
//! The core is a `test-*` session with scratch dirs under `/tmp` (herdr-client's test support),
//! never the person's. Without an `hc` the test skips, except under CI.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use crate::support::IsolatedCore;
use crate::window::connect;
use crate::window::watchdog::watch;

/// A test's own thread, as the harness gives each test: the cores and processes it starts are
/// its own. Returns its panic message, if it panicked.
fn as_a_test(name: &str, test: impl FnOnce() + Send + 'static) -> Option<String> {
    let joined = std::thread::Builder::new()
        .name(name.into())
        .spawn(test)
        .unwrap()
        .join();
    joined.err().map(|panic| {
        panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| (*s).to_owned()))
            .unwrap_or_default()
    })
}

#[test]
fn a_hang_that_stopping_its_core_ends_still_fails_and_another_tests_core_runs_on() {
    let Some(other) = IsolatedCore::new() else {
        return;
    };
    let other_conn = connect(&other);

    // A step that waits for its connection to end: only stopping the core ends it, and the
    // connection's `hc connect` isn't a child the watchdog kills, so the core's stop is what
    // frees the call, as soon as it's stopped.
    let (scratch, scratch_is) = mpsc::channel::<PathBuf>();
    let failed = as_a_test("hung", move || {
        let core = IsolatedCore::new().unwrap();
        scratch.send(core.folder().to_owned()).unwrap();
        let conn = connect(&core);
        let _waiting = watch("waiting for the core to go", Duration::from_secs(2));
        assert!(
            conn.wait_lost(Duration::from_secs(60)),
            "the core never went"
        );
    });
    let report = failed.expect("the hung test failed");
    assert!(
        report.starts_with(
            "window test watchdog: a step never returned\nhung: hung: waiting for the core to go"
        ),
        "{report}"
    );
    assert!(
        report.contains(": stopped (its files are kept in"),
        "{report}"
    );

    // The core of the test beside it was left alone.
    assert!(
        other_conn.lost().is_none(),
        "the other test's core was stopped"
    );
    assert!(other.hc(&["ls"]).status.success());
    // A core the watchdog stopped keeps its files for the report.
    let _ = std::fs::remove_dir_all(scratch_is.recv().unwrap());
}
