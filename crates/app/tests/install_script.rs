//! `install.sh` (`docs/release.md` "Installing and updating") against a release on disk: a
//! small signed `herdr-frontend.app` in a `.dmg` beside its `.sha256`, read through `file://`
//! URLs, installed into scratch folders. The install, a second run, the checksum and signature
//! checks, the skip on another platform (a fake `uname`), and the update's `stage` and `swap`
//! modes. macOS only: the release needs `hdiutil` and `codesign`.
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const VERSION: &str = "9.9.9";
const DMG: &str = "herdr-frontend-9.9.9-macos.dmg";

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-install-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ok(command: &mut Command) {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{command:?}: {}", text(&out.stderr));
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A `herdr-frontend.app` at `dir` whose binary is a script reporting `version`; signed ad hoc
/// when `sign`.
fn fake_app(dir: &Path, version: &str, sign: bool) -> PathBuf {
    let app = dir.join("herdr-frontend.app");
    let macos = app.join("Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    let bin = macos.join("herdr-frontend");
    std::fs::write(
        &bin,
        format!("#!/bin/sh\necho \"herdr-frontend {version}\"\n"),
    )
    .unwrap();
    ok(Command::new("chmod").arg("+x").arg(&bin));
    std::fs::write(
        app.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>herdr-frontend</string>
<key>CFBundleIdentifier</key><string>dev.herdr.frontend.install-test</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>
"#,
    )
    .unwrap();
    if sign {
        ok(Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&app));
    }
    app
}

/// The release, made once: `api/latest.json` (the tag) and `download/v9.9.9/` (the .dmg and
/// its .sha256), as GitHub serves them.
fn release() -> &'static Path {
    static RELEASE: OnceLock<PathBuf> = OnceLock::new();
    RELEASE.get_or_init(|| {
        let dir = scratch("release");
        let stage = dir.join("stage");
        fake_app(&stage, VERSION, true);
        std::os::unix::fs::symlink("/Applications", stage.join("Applications")).unwrap();
        let files = dir.join(format!("download/v{VERSION}"));
        std::fs::create_dir_all(&files).unwrap();
        ok(Command::new("hdiutil")
            .args([
                "create",
                "-quiet",
                "-volname",
                "herdr-frontend",
                "-format",
                "UDZO",
                "-ov",
            ])
            .arg("-srcfolder")
            .arg(&stage)
            .arg(files.join(DMG)));
        ok(Command::new("sh").arg("-c").arg(format!(
            "cd '{}' && shasum -a 256 {DMG} > {DMG}.sha256",
            files.display()
        )));
        std::fs::create_dir_all(dir.join("api")).unwrap();
        std::fs::write(
            dir.join("api/latest.json"),
            format!(r#"{{"tag_name": "v{VERSION}", "assets": []}}"#),
        )
        .unwrap();
        dir
    })
}

/// A copy of [`release`] whose `.sha256` names another hash.
fn damaged_release() -> PathBuf {
    let dir = scratch("damaged");
    ok(Command::new("ditto").arg(release()).arg(&dir));
    std::fs::write(
        dir.join(format!("download/v{VERSION}/{DMG}.sha256")),
        format!("{}  {DMG}\n", "0".repeat(64)),
    )
    .unwrap();
    dir
}

/// `install.sh` from `release` into `root`'s `Applications` and `bin`, with a scratch home and
/// a `PATH` of the system's folders only (no herdr-core there), and `env` on top.
fn install(root: &Path, release: &Path, env: &[(&str, &str)]) -> Output {
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new("/bin/bash");
    command
        .arg(script())
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("HERDR_FRONTEND_HOME", root.join("frontend-home"))
        .env(
            "HERDR_FRONTEND_RELEASE_URL",
            format!("file://{}", release.join("api/latest.json").display()),
        )
        .env(
            "HERDR_FRONTEND_DOWNLOAD_URL",
            format!("file://{}", release.join("download").display()),
        )
        .env("HERDR_FRONTEND_APP_DIR", root.join("Applications"))
        .env("HERDR_FRONTEND_BIN_DIR", root.join("bin"))
        .env_remove("HERDR_FRONTEND_VERSION")
        .env_remove("HERDR_FRONTEND_UPDATE")
        .env_remove("HERDR_FRONTEND_STAGE_DIR");
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().unwrap()
}

/// The version the installed app's binary reports.
fn reports(app: &Path) -> String {
    let out = Command::new(app.join("Contents/MacOS/herdr-frontend"))
        .arg("--version")
        .output()
        .unwrap();
    text(&out.stdout).trim().to_owned()
}

#[test]
fn it_installs_the_latest_release_over_an_older_app_and_links_the_command() {
    let root = scratch("fresh");
    fake_app(&root.join("Applications"), "1.0.0", true);
    let app = root.join("Applications/herdr-frontend.app");
    assert_eq!(reports(&app), "herdr-frontend 1.0.0");

    let out = install(&root, release(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    assert!(
        stdout.contains(&format!(
            "Installed herdr-frontend {VERSION} at {}",
            app.display()
        )),
        "{stdout}"
    );
    assert_eq!(reports(&app), format!("herdr-frontend {VERSION}"));
    assert!(!root.join("Applications/herdr-frontend.app.new").exists());
    assert!(!root.join("Applications/herdr-frontend.app.old").exists());
    let link = root.join("bin/herdr-frontend");
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        app.join("Contents/MacOS/herdr-frontend")
    );
    assert!(stdout.contains("is not on PATH"), "{stdout}");
    // No herdr-core on PATH or in the scratch home's usual places: it says how to get one, and
    // installs nothing else. (Skipped where Homebrew's folders hold one.)
    let shared = ["/opt/homebrew/bin", "/usr/local/bin"]
        .iter()
        .any(|d| Path::new(d).join("hc").exists() || Path::new(d).join("herdr-core").exists());
    if !shared {
        assert!(
            stdout.contains("curl -fsSL https://releases.herdr.dev/core/install.sh | sh"),
            "{stdout}"
        );
    }

    // Again: the same version stays as it is.
    let out = install(&root, release(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        stdout.contains(&format!("herdr-frontend {VERSION} is already installed")),
        "{stdout}"
    );
    assert!(!stdout.contains("Downloading"), "{stdout}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_fails_its_checksum_installs_nothing() {
    let root = scratch("damaged-install");
    fake_app(&root.join("Applications"), "1.0.0", true);
    let damaged = damaged_release();
    let out = install(&root, &damaged, &[]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!("{DMG} doesn't match its checksum")),
        "{stderr}"
    );
    assert!(stderr.contains("nothing was installed"), "{stderr}");
    assert_eq!(
        reports(&root.join("Applications/herdr-frontend.app")),
        "herdr-frontend 1.0.0",
        "the installed app is untouched"
    );
    assert!(!root.join("bin").exists(), "nothing linked");

    // The update's download checks it the same way, and stages nothing.
    let stage = root.join("stage");
    let out = install(
        &root,
        &damaged,
        &[
            ("HERDR_FRONTEND_UPDATE", "stage"),
            ("HERDR_FRONTEND_VERSION", VERSION),
            ("HERDR_FRONTEND_STAGE_DIR", stage.to_str().unwrap()),
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("doesn't match its checksum"));
    assert_eq!(
        std::fs::read_dir(&stage).unwrap().count(),
        0,
        "no partial download left"
    );
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&damaged);
}

#[test]
fn an_update_downloads_beside_the_app_then_swaps_it_in() {
    let root = scratch("update");
    fake_app(&root.join("Applications"), "1.0.0", true);
    let app = root.join("Applications/herdr-frontend.app");
    let stage = root.join("state/update");
    std::fs::create_dir_all(stage.join("1.0.0")).unwrap();
    let update = |mode: &str| {
        install(
            &root,
            release(),
            &[
                ("HERDR_FRONTEND_UPDATE", mode),
                ("HERDR_FRONTEND_VERSION", VERSION),
                ("HERDR_FRONTEND_STAGE_DIR", stage.to_str().unwrap()),
            ],
        )
    };

    let out = update("stage");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let staged = stage.join(VERSION).join("herdr-frontend.app");
    assert_eq!(reports(&staged), format!("herdr-frontend {VERSION}"));
    assert_eq!(
        reports(&app),
        "herdr-frontend 1.0.0",
        "staging leaves the app alone"
    );
    assert!(!stage.join("1.0.0").exists(), "an older download goes");
    assert!(!root.join("bin").exists(), "an update links nothing");
    let out = update("stage");
    assert!(
        text(&out.stdout).contains("downloaded already"),
        "{}",
        text(&out.stdout)
    );

    let out = update("swap");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(reports(&app), format!("herdr-frontend {VERSION}"));
    assert!(
        !stage.join(VERSION).exists(),
        "the download moved into place"
    );

    // A download changed after its checks isn't swapped in.
    fake_app(&stage.join(VERSION), VERSION, true);
    std::fs::write(
        staged.join("Contents/MacOS/herdr-frontend"),
        format!("#!/bin/sh\necho \"herdr-frontend {VERSION}\"\n# changed\n"),
    )
    .unwrap();
    let out = update("swap");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("isn't a validly signed herdr-frontend 9.9.9"),
        "{}",
        text(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unknown_mode_or_a_missing_version_is_refused() {
    let root = scratch("modes");
    let out = install(&root, release(), &[("HERDR_FRONTEND_UPDATE", "later")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("stage, swap or unset"));
    let out = install(&root, release(), &[("HERDR_FRONTEND_UPDATE", "swap")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("needs HERDR_FRONTEND_VERSION and HERDR_FRONTEND_STAGE_DIR")
    );
    let out = install(&root, release(), &[("HERDR_FRONTEND_VERSION", "latest")]);
    assert!(text(&out.stderr).contains("\"latest\" isn't a version"));
    assert!(!root.join("Applications").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A `PATH` whose `uname` reports `os` and `arch`, and whose `sysctl` reports `arm64` for
/// `hw.optional.arm64`, ahead of the system's folders.
fn machine(root: &Path, os: &str, arch: &str, arm64: &str) -> String {
    let fake = root.join("fake-bin");
    std::fs::create_dir_all(&fake).unwrap();
    for (name, body) in [
        (
            "uname",
            format!("case $1 in -s) echo {os} ;; -m) echo {arch} ;; *) exit 1 ;; esac"),
        ),
        ("sysctl", format!("echo {arm64}")),
    ] {
        let path = fake.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        ok(Command::new("chmod").arg("+x").arg(&path));
    }
    format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", fake.display())
}

#[test]
fn an_install_on_another_platform_says_so_and_succeeds_installing_nothing() {
    // Linux on x86_64 installs (`install_script_linux.rs`).
    for (os, arch, arm64) in [
        ("Linux", "aarch64", ""),
        ("Darwin", "x86_64", "0"),
        ("FreeBSD", "amd64", ""),
    ] {
        let root = scratch(&format!("skip-{os}-{arch}"));
        let path = machine(&root, os, arch, arm64);
        let out = install(&root, release(), &[("PATH", &path)]);
        assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
        assert_eq!(
            text(&out.stdout),
            format!(
                "herdr-frontend: macOS on Apple silicon and Linux on x86_64 only; skipping install on {os}/{arch}.\n"
            )
        );
        assert_eq!(text(&out.stderr), "");
        assert!(!root.join("Applications").exists(), "nothing installed");
        assert!(!root.join("bin").exists(), "nothing linked");

        // The app's update stays strict.
        let stage = root.join("stage");
        for mode in ["stage", "swap"] {
            let out = install(
                &root,
                release(),
                &[
                    ("PATH", &path),
                    ("HERDR_FRONTEND_UPDATE", mode),
                    ("HERDR_FRONTEND_VERSION", VERSION),
                    ("HERDR_FRONTEND_STAGE_DIR", stage.to_str().unwrap()),
                ],
            );
            assert_eq!(out.status.code(), Some(1), "{mode}");
            assert!(
                text(&out.stderr).contains(&format!("there's no build for {os}/{arch}")),
                "{}",
                text(&out.stderr)
            );
        }
        assert!(!stage.exists(), "nothing staged");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn a_shell_under_rosetta_on_apple_silicon_still_installs() {
    let root = scratch("rosetta");
    let path = machine(&root, "Darwin", "x86_64", "1");
    let out = install(&root, release(), &[("PATH", &path)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        text(&out.stdout).contains(&format!("Installed herdr-frontend {VERSION}")),
        "{}",
        text(&out.stdout)
    );
    let _ = std::fs::remove_dir_all(&root);
}
