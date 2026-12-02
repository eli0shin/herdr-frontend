//! `horde --version` prints the released version: the one changesets keeps in the root
//! package.json and `scripts/sync-version` copies into the workspace Cargo.toml (`docs/release.md`).
//! The `herdr-frontend` command, a link to the same binary, says the same.

use std::path::Path;
use std::process::Command;

use crate::support::child;

#[test]
fn version_prints_the_released_version() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let package: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root.join("package.json")).unwrap()).unwrap();
    let released = package["version"]
        .as_str()
        .expect("package.json has a version");

    // The link the release and install.sh put beside `horde`.
    let dir = std::env::temp_dir().join(format!("horde-version-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let link = dir.join("herdr-frontend");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_horde"), &link).unwrap();

    for command in [Path::new(env!("CARGO_BIN_EXE_horde")), &link] {
        let output = child::output(Command::new(command).arg("--version"));
        assert!(output.status.success(), "{output:?}");
        assert!(output.stderr.is_empty(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("horde {released}\n")
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
