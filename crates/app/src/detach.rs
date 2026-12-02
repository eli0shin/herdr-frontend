//! A window opened from inside a herdr-core terminal or `hc exec` isn't that terminal's.
//!
//! `open Horde.app` hands the caller's environment to the app, so a window opened from a pane or
//! an `hc exec` carries its `HC_*` variables. When an exec ends, or a terminal's holder is lost,
//! herdr-core ends every process whose environment holds that one's `HC_SCOPE` token, wherever
//! it runs (`core:crates/herdr-core/src/sweep.rs`): the window quit a moment after the exec that
//! opened it ended. With `HC_TERMINAL_ID`, the `hc` it runs would also call itself that terminal.
//!
//! herdr-core reads a process's environment as it was when the process started
//! (`/proc/<pid>/environ`, `KERN_PROCARGS2`), so removing the variables inside the process isn't
//! enough. The window starts itself again without them ([`leave_terminal`]): the same binary
//! and arguments in the same process (`execve`), before anything else runs. herdr-core does the
//! same for the cores and holders it starts from inside a terminal (`core:crates/herdr-core/src/client.rs`).
//!
//! The CLI (`ls`, `do`, `status`, ...) keeps them: it runs and ends with the terminal it's typed
//! in, and the tools that call it read `HC_TERMINAL_ID` themselves.

/// What ties a process to the terminal or exec it was started from: herdr-core's cleanup token,
/// the terminal's id and its core's socket, and its resume token (OSC 7577,
/// `docs/research/osc-7577.md`).
pub const TERMINAL_VARS: [&str; 4] = [
    "HC_SCOPE",
    "HC_TERMINAL_ID",
    "HC_TERMINAL_SOCKET",
    "OSC7577_TOKEN",
];

/// Starts this process again without [`TERMINAL_VARS`] if it has any. Returns when it has none,
/// or when it can't start again, which it reports on stderr: the window then runs as it was.
#[cfg(unix)]
pub fn leave_terminal() {
    use std::os::unix::process::CommandExt;
    if !TERMINAL_VARS
        .iter()
        .any(|var| std::env::var_os(var).is_some())
    {
        return;
    }
    let error = match std::env::current_exe() {
        Ok(exe) => without_terminal(exe, std::env::args_os()).exec(),
        Err(e) => e,
    };
    eprintln!("horde: can't start again outside the terminal it was opened from: {error}");
}

/// Nothing to leave: herdr-frontend runs on macOS, Linux and iOS.
#[cfg(not(unix))]
pub fn leave_terminal() {}

/// `exe` with these arguments (the program's name first), without [`TERMINAL_VARS`].
#[cfg(unix)]
fn without_terminal(
    exe: std::path::PathBuf,
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> std::process::Command {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(exe);
    if let Some(name) = args.next() {
        command.arg0(name);
    }
    command.args(args);
    for var in TERMINAL_VARS {
        command.env_remove(var);
    }
    command
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::ffi::{OsStr, OsString};
    use std::path::PathBuf;

    #[test]
    fn it_starts_the_same_program_without_the_terminals_variables() {
        let args = ["horde", "--flag", "x y"].map(OsString::from);
        let command = without_terminal(PathBuf::from("/app/horde"), args.into_iter());
        assert_eq!(command.get_program(), "/app/horde");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [OsStr::new("--flag"), OsStr::new("x y")]
        );
        let removed: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key)
            .collect();
        assert_eq!(removed.len(), TERMINAL_VARS.len());
        for var in TERMINAL_VARS {
            assert!(removed.contains(&OsStr::new(var)), "{var}");
        }
    }
}
