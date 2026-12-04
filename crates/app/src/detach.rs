pub const TERMINAL_VARS: [&str; 4] = [
    "HC_SCOPE",
    "HC_TERMINAL_ID",
    "HC_TERMINAL_SOCKET",
    "OSC7577_TOKEN",
];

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

#[cfg(not(unix))]
pub fn leave_terminal() {}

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
