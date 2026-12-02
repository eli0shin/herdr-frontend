//! `horde migrate` from the command line (`docs/cli.md` "migrate"), on a scratch home: it moves
//! the old folders where the app then finds them, through the `herdr-frontend` link as well.
//! `src/migrate.rs` tests each rule.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::support::child;

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(format!(
        "/tmp/horde-migrate-cli-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `binary migrate <args>` with `home` as `HOME` and nothing else naming a place.
fn migrate(binary: &Path, home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(binary);
    command.arg("migrate").args(args).env("HOME", home);
    for var in [
        "XDG_CONFIG_HOME",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
        "HORDE_HOME",
        "HORDE_APP_DIR",
        "HORDE_BIN_DIR",
    ] {
        command.env_remove(var);
    }
    child::output(&mut command)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn migrate_moves_the_old_folders_to_hordes() {
    let home = scratch("moves");
    let config = home.join(".config");
    let state = home.join(".local/state");
    std::fs::create_dir_all(config.join("herdr-frontend")).unwrap();
    std::fs::write(config.join("herdr-frontend/settings.json"), "{}").unwrap();
    std::fs::create_dir_all(state.join("herdr-frontend")).unwrap();
    std::fs::write(state.join("herdr-frontend/view.json"), "{}").unwrap();

    // Eli's tools call `herdr-frontend`: the link runs the same command.
    let link = home.join("herdr-frontend");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_horde"), &link).unwrap();
    let out = migrate(&link, &home, &[]);
    assert!(out.status.success(), "{out:?}");
    let stdout = text(&out.stdout);
    assert!(
        stdout.contains(&format!(
            "Moved {} to {}.",
            config.join("herdr-frontend").display(),
            config.join("horde").display()
        )),
        "{stdout}"
    );
    assert!(config.join("horde/settings.json").is_file());
    assert!(state.join("horde/view.json").is_file());
    assert!(!config.join("herdr-frontend").exists());
    assert!(!state.join("herdr-frontend").exists());

    // An old folder again, into a full new one: refused, with the reason.
    std::fs::create_dir_all(state.join("herdr-frontend")).unwrap();
    let out = migrate(Path::new(env!("CARGO_BIN_EXE_horde")), &home, &[]);
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert!(
        text(&out.stderr).starts_with(&format!(
            "horde: {} already exists and isn't an empty folder",
            state.join("horde").display()
        )),
        "{out:?}"
    );

    let out = migrate(Path::new(env!("CARGO_BIN_EXE_horde")), &home, &["now"]);
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert_eq!(text(&out.stderr), "horde: usage: horde migrate\n");
    let _ = std::fs::remove_dir_all(&home);
}
