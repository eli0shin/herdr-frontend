//! A test that needs a process of its own runs in one: this test binary again, running that test
//! alone, with the environment it needs given to that process instead of set in this one, which
//! every other test shares. A test whose threads start children without herdr-client's spawn
//! lock (`update_race`) runs there too, so those children inherit nothing of another test's.
//!
//! The test that runs there is `#[ignore]`d, so the suite skips it, and starts with [`skip`],
//! so it does nothing when run by hand without its parent's environment.

use std::ffi::OsStr;
use std::process::Command;
use std::time::Duration;

use crate::support::child;

/// Names the test a process was started to run.
const VAR: &str = "HORDE_TEST_OWN_PROCESS";

/// Runs the suite's ignored test `test` (`module::name`) alone in a process of its own, with
/// `env` added to its environment, and fails with its output when it fails, doesn't report its
/// one test passed, or runs longer than `timeout`.
pub fn run(test: &str, env: &[(&str, &OsStr)], timeout: Duration) {
    let exe = std::env::current_exe().expect("this test binary");
    let mut command = Command::new(exe);
    command
        .args(["--exact", test, "--ignored", "--test-threads=1"])
        .env(VAR, test)
        .envs(env.iter().copied());
    let out = child::run_for(&mut command, timeout, || {
        std::thread::sleep(Duration::from_millis(20))
    })
    .unwrap_or_else(|out| {
        panic!(
            "{test} ran past {timeout:?} in its own process\n{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    });
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && stdout.contains("test result: ok. 1 passed"),
        "{test} in its own process ({}):\n{stdout}{}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
}

/// Whether to skip `test`: true unless this process was started to run it ([`run`]).
pub fn skip(test: &str) -> bool {
    let skip = std::env::var_os(VAR).is_none_or(|v| v != test);
    if skip {
        eprintln!("skipped: {test} runs in a process of its own, started by its parent test");
    }
    skip
}
