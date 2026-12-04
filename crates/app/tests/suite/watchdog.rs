use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use crate::support::IsolatedCore;
use crate::window::connect;
use crate::window::watchdog::watch;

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

    assert!(
        other_conn.lost().is_none(),
        "the other test's core was stopped"
    );
    assert!(other.hc(&["ls"]).status.success());
    let _ = std::fs::remove_dir_all(scratch_is.recv().unwrap());
}
