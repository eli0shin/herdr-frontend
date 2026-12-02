//! `install.sh` (`docs/release.md` "Installing and updating") against a release on disk: a
//! small signed `Horde.app` in a `.dmg` beside its `.sha256`, read through `file://`
//! URLs, installed into scratch folders. The install, a second run, the checksum and signature
//! checks, the skip on another platform (a fake `uname`), and the update's `stage` and `swap`
//! modes. macOS only: the release needs `hdiutil` and `codesign`.
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use crate::support::child;

const VERSION: &str = "9.9.9";
const DMG: &str = "horde-9.9.9-macos.dmg";

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("horde-install-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ok(command: &mut Command) {
    let out = child::output(command);
    assert!(out.status.success(), "{command:?}: {}", text(&out.stderr));
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// A `Horde.app` at `dir` whose binary is a script reporting `version`; signed ad hoc
/// when `sign`. Run with `status`, or `restart` from 0.2.2 on, it notes its arguments in
/// `$HOME/calls` and succeeds when `$HOME/window` is there, as when a window is open. Anything
/// else is what an old binary does with a command it doesn't know: it opens a second window,
/// noted as `window: <arguments>`.
fn fake_app(dir: &Path, version: &str, sign: bool) -> PathBuf {
    let app = dir.join("Horde.app");
    let macos = app.join("Contents/MacOS");
    std::fs::create_dir_all(&macos).unwrap();
    let bin = macos.join("horde");
    std::fs::write(
        &bin,
        format!(
            "#!/bin/sh\ncase $1 in\n--version) echo \"horde {version}\" ;;\n\
             {known}) echo \"$*\" >>\"$HOME/calls\"; [ -e \"$HOME/window\" ] ;;\n\
             *) echo \"window: $*\" >>\"$HOME/calls\" ;;\nesac\n",
            known = if has_restart(version) {
                "status|restart"
            } else {
                "status"
            }
        ),
    )
    .unwrap();
    ok(Command::new("chmod").arg("+x").arg(&bin));
    std::fs::write(
        app.join("Contents/Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>horde</string>
<key>CFBundleIdentifier</key><string>com.eli0shin.horde.install-test</string>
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

/// Whether `version` has `restart`: 0.2.2 and later.
fn has_restart(version: &str) -> bool {
    let parts: Vec<u64> = version
        .split(['.', '-'])
        .take(3)
        .map(|p| p.parse().unwrap())
        .collect();
    parts.as_slice() > [0, 2, 1].as_slice()
}

/// The release, made once: `api/latest.json` (the tag) and `download/v9.9.9/` (the .dmg and
/// its .sha256), as GitHub serves them.
fn release() -> &'static Path {
    static RELEASE: OnceLock<PathBuf> = OnceLock::new();
    RELEASE.get_or_init(|| make_release(VERSION))
}

/// [`release`] at 0.2.1, the latest release before `restart`.
fn release_0_2_1() -> &'static Path {
    static RELEASE: OnceLock<PathBuf> = OnceLock::new();
    RELEASE.get_or_init(|| make_release("0.2.1"))
}

/// A release of `version`, as [`release`] describes.
fn make_release(version: &str) -> PathBuf {
    let dir = scratch(&format!("release-{version}"));
    let stage = dir.join("stage");
    fake_app(&stage, version, true);
    std::os::unix::fs::symlink("/Applications", stage.join("Applications")).unwrap();
    let files = dir.join(format!("download/v{version}"));
    let dmg = format!("horde-{version}-macos.dmg");
    std::fs::create_dir_all(&files).unwrap();
    ok(Command::new("hdiutil")
        .args([
            "create", "-quiet", "-volname", "Horde", "-format", "UDZO", "-ov",
        ])
        .arg("-srcfolder")
        .arg(&stage)
        .arg(files.join(&dmg)));
    ok(Command::new("sh").arg("-c").arg(format!(
        "cd '{}' && shasum -a 256 {dmg} > {dmg}.sha256",
        files.display()
    )));
    std::fs::create_dir_all(dir.join("api")).unwrap();
    std::fs::write(
        dir.join("api/latest.json"),
        format!(r#"{{"tag_name": "v{version}", "assets": []}}"#),
    )
    .unwrap();
    dir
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

/// `install.sh` from `release` into the scratch home's `Applications` ([`home_apps`]) and
/// `root`'s `bin`, with `root`'s `Applications` standing in for `/Applications`, where older
/// installs put the app ([`old_apps`]), a `PATH` of the system's folders only (no herdr-core
/// there), and `env` on top.
fn install(root: &Path, release: &Path, env: &[(&str, &str)]) -> Output {
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new("/bin/bash");
    command
        .arg(script())
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .env("HORDE_HOME", root.join("frontend-home"))
        .env(
            "HORDE_RELEASE_URL",
            format!("file://{}", release.join("api/latest.json").display()),
        )
        .env(
            "HORDE_DOWNLOAD_URL",
            format!("file://{}", release.join("download").display()),
        )
        .env("HORDE_OLD_APP_DIR", old_apps(root))
        .env("HORDE_BIN_DIR", root.join("bin"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("HORDE_APP_DIR")
        .env_remove("HORDE_VERSION")
        .env_remove("HORDE_UPDATE")
        .env_remove("HORDE_STAGE_DIR");
    for (key, value) in env {
        command.env(key, value);
    }
    child::output(&mut command)
}

/// `~/Applications` in [`install`]'s scratch home: where the app goes.
fn home_apps(root: &Path) -> PathBuf {
    root.join("home/Applications")
}

/// What stands in for `/Applications` in [`install`].
fn old_apps(root: &Path) -> PathBuf {
    root.join("Applications")
}

/// Where `bin/horde` points, and `bin/herdr-frontend` with it.
fn linked(root: &Path) -> PathBuf {
    let horde = std::fs::read_link(root.join("bin/horde")).unwrap();
    let old_name = std::fs::read_link(root.join("bin/herdr-frontend")).unwrap();
    assert_eq!(horde, old_name, "both commands run the one binary");
    horde
}

/// The version the installed app's binary reports.
fn reports(app: &Path) -> String {
    let out = child::output(Command::new(app.join("Contents/MacOS/horde")).arg("--version"));
    text(&out.stdout).trim().to_owned()
}

#[test]
fn it_installs_the_latest_release_over_an_older_app_and_links_the_command() {
    let root = scratch("over-older");
    fake_app(&home_apps(&root), "1.0.0", true);
    let app = home_apps(&root).join("Horde.app");
    assert_eq!(reports(&app), "horde 1.0.0");

    let out = install(&root, release(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    assert!(
        stdout.contains(&format!("Installed Horde {VERSION} at {}", app.display())),
        "{stdout}"
    );
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert!(!home_apps(&root).join("Horde.app.new").exists());
    assert!(!home_apps(&root).join("Horde.app.old").exists());
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));
    assert!(!old_apps(&root).exists(), "nothing goes in /Applications");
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
        stdout.contains(&format!("Horde {VERSION} is already installed")),
        "{stdout}"
    );
    assert!(!stdout.contains("Downloading"), "{stdout}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_fails_its_checksum_installs_nothing() {
    let root = scratch("damaged-install");
    fake_app(&home_apps(&root), "1.0.0", true);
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
        reports(&home_apps(&root).join("Horde.app")),
        "horde 1.0.0",
        "the installed app is untouched"
    );
    assert!(!root.join("bin").exists(), "nothing linked");

    // The update's download checks it the same way, and stages nothing.
    let stage = root.join("stage");
    let out = install(
        &root,
        &damaged,
        &[
            ("HORDE_UPDATE", "stage"),
            ("HORDE_VERSION", VERSION),
            ("HORDE_STAGE_DIR", stage.to_str().unwrap()),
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
fn a_fresh_install_goes_into_home_applications_making_it() {
    let root = scratch("fresh");
    assert!(!home_apps(&root).exists());
    let out = install(&root, release(), &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let app = home_apps(&root).join("Horde.app");
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));
    assert!(!old_apps(&root).exists(), "nothing goes in /Applications");
    assert_eq!(text(&out.stderr), "");
    assert!(
        !text(&out.stdout).contains("horde migrate"),
        "nothing to migrate"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_older_herdr_frontend_is_left_where_it_is_with_a_word_about_horde_migrate() {
    for old in [
        "home/Applications/herdr-frontend.app",
        "home/.config/herdr-frontend",
        "home/.local/state/herdr-frontend",
    ] {
        let root = scratch("old-name");
        std::fs::create_dir_all(root.join(old)).unwrap();
        let out = install(&root, release(), &[]);
        assert!(out.status.success(), "{}", text(&out.stderr));
        assert!(
            text(&out.stdout).contains(
                "herdr-frontend is now Horde. Quit herdr-frontend, then run `horde migrate` once"
            ),
            "{old}: {}",
            text(&out.stdout)
        );
        assert!(root.join(old).is_dir(), "{old} stays for `horde migrate`");
        assert_eq!(
            reports(&home_apps(&root).join("Horde.app")),
            format!("horde {VERSION}")
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn an_older_copy_in_applications_moves_to_home_applications() {
    let root = scratch("move");
    let old = fake_app(&old_apps(&root), "1.0.0", true);
    // An older install linked the command to its copy.
    std::fs::create_dir_all(root.join("bin")).unwrap();
    std::os::unix::fs::symlink(
        old.join("Contents/MacOS/horde"),
        root.join("bin/herdr-frontend"),
    )
    .unwrap();

    // A window from that copy is open.
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::write(root.join("home/window"), "").unwrap();

    let out = install(&root, release(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    let app = home_apps(&root).join("Horde.app");
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert!(!old.exists(), "the /Applications copy is gone");
    // It can't start itself again from there: the new app restarts it.
    assert_eq!(
        std::fs::read_to_string(root.join("home/calls")).unwrap(),
        "status\nrestart\n"
    );
    assert!(!stdout.contains("`horde update`"), "{stdout}");
    assert!(
        stdout.contains(&format!("Removed the older copy at {}.", old.display())),
        "{stdout}"
    );
    assert_eq!(
        std::fs::read_dir(old_apps(&root)).unwrap().count(),
        0,
        "nothing left aside"
    );
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));
    assert_eq!(text(&out.stderr), "");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_release_without_restart_says_to_reopen_the_window_instead() {
    let root = scratch("move-0.2.1");
    let old = fake_app(&old_apps(&root), "0.2.0", true);
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::write(root.join("home/window"), "").unwrap();

    let out = install(&root, release_0_2_1(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{stdout}{}", text(&out.stderr));
    assert!(!old.exists(), "the /Applications copy is gone");
    // 0.2.1 would take `restart` for a window's arguments.
    assert_eq!(
        std::fs::read_to_string(root.join("home/calls")).unwrap(),
        "status\n"
    );
    assert!(
        stdout.contains(&format!(
            "Quit and reopen Horde to run 0.2.1 from {}.",
            home_apps(&root).join("Horde.app").display()
        )),
        "{stdout}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_older_copy_in_an_unwritable_applications_is_left_in_place_and_nothing_fails() {
    let root = scratch("unwritable");
    let old = fake_app(&old_apps(&root), "1.0.0", true);
    // /Applications without admin rights: no sudo, so it can't change. Writable again at the
    // end, failed or not, so the scratch folder can go.
    struct Writable(PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            let _ = child::output(Command::new("chmod").arg("755").arg(&self.0));
            let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
        }
    }
    let _writable = Writable(old_apps(&root));
    ok(Command::new("chmod").arg("555").arg(old_apps(&root)));
    let left = format!(
        "horde: left the older copy at {} in place: removing it needs sudo (sudo rm -rf '{}')\n",
        old.display(),
        old.display()
    );

    // A window is open; it can start itself again from the copy left in place.
    std::fs::create_dir_all(root.join("home")).unwrap();
    std::fs::write(root.join("home/window"), "").unwrap();
    let out = install(&root, release(), &[]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), left, "one line says so");
    assert_eq!(
        std::fs::read_to_string(root.join("home/calls")).unwrap(),
        "status\n"
    );
    assert!(
        text(&out.stdout).contains(&format!(
            "quit it and open Horde\nfrom {} to run {VERSION}.",
            home_apps(&root).join("Horde.app").display()
        )),
        "{}",
        text(&out.stdout)
    );
    std::fs::remove_file(root.join("home/window")).unwrap();
    let app = home_apps(&root).join("Horde.app");
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert_eq!(reports(&old), "horde 1.0.0", "left as it was");
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));

    // The update run from that copy installs into ~/Applications the same way, and links the
    // command there again.
    std::fs::remove_dir_all(&app).unwrap();
    std::fs::remove_file(root.join("bin/horde")).unwrap();
    std::fs::remove_file(root.join("bin/herdr-frontend")).unwrap();
    let stage = root.join("state/update");
    for mode in ["stage", "swap"] {
        let out = install(
            &root,
            release(),
            &[
                ("HORDE_UPDATE", mode),
                ("HORDE_VERSION", VERSION),
                ("HORDE_STAGE_DIR", stage.to_str().unwrap()),
            ],
        );
        assert!(out.status.success(), "{mode}: {}", text(&out.stderr));
        if mode == "swap" {
            assert_eq!(text(&out.stderr), left);
        }
    }
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert_eq!(reports(&old), "horde 1.0.0");
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));
}

#[test]
fn an_update_downloads_beside_the_app_then_swaps_it_in() {
    let root = scratch("update");
    // The running copy is an older install's, in /Applications: the update moves it.
    let old = fake_app(&old_apps(&root), "1.0.0", true);
    let app = home_apps(&root).join("Horde.app");
    let stage = root.join("state/update");
    std::fs::create_dir_all(stage.join("1.0.0")).unwrap();
    let update = |mode: &str| {
        install(
            &root,
            release(),
            &[
                ("HORDE_UPDATE", mode),
                ("HORDE_VERSION", VERSION),
                ("HORDE_STAGE_DIR", stage.to_str().unwrap()),
            ],
        )
    };

    let out = update("stage");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let staged = stage.join(VERSION).join("Horde.app");
    assert_eq!(reports(&staged), format!("horde {VERSION}"));
    assert_eq!(reports(&old), "horde 1.0.0", "staging leaves the app alone");
    assert!(!app.exists());
    assert!(!stage.join("1.0.0").exists(), "an older download goes");
    assert!(!root.join("bin").exists(), "staging links nothing");
    let out = update("stage");
    assert!(
        text(&out.stdout).contains("downloaded already"),
        "{}",
        text(&out.stdout)
    );

    let out = update("swap");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "");
    assert_eq!(reports(&app), format!("horde {VERSION}"));
    assert!(
        !stage.join(VERSION).exists(),
        "the download moved into place"
    );
    assert!(!old.exists(), "the /Applications copy is gone");
    assert_eq!(linked(&root), app.join("Contents/MacOS/horde"));

    // A download changed after its checks isn't swapped in.
    fake_app(&stage.join(VERSION), VERSION, true);
    std::fs::write(
        staged.join("Contents/MacOS/horde"),
        format!("#!/bin/sh\necho \"horde {VERSION}\"\n# changed\n"),
    )
    .unwrap();
    let out = update("swap");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("isn't a validly signed Horde 9.9.9"),
        "{}",
        text(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn an_unknown_mode_or_a_missing_version_is_refused() {
    let root = scratch("modes");
    let out = install(&root, release(), &[("HORDE_UPDATE", "later")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("stage, swap or unset"));
    let out = install(&root, release(), &[("HORDE_UPDATE", "swap")]);
    assert_eq!(out.status.code(), Some(1));
    assert!(text(&out.stderr).contains("needs HORDE_VERSION and HORDE_STAGE_DIR"));
    let out = install(&root, release(), &[("HORDE_VERSION", "latest")]);
    assert!(text(&out.stderr).contains("\"latest\" isn't a version"));
    assert!(!home_apps(&root).exists());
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
                "horde: macOS on Apple silicon and Linux on x86_64 only; skipping install on {os}/{arch}.\n"
            )
        );
        assert_eq!(text(&out.stderr), "");
        assert!(!home_apps(&root).exists(), "nothing installed");
        assert!(!root.join("bin").exists(), "nothing linked");

        // The app's update stays strict.
        let stage = root.join("stage");
        for mode in ["stage", "swap"] {
            let out = install(
                &root,
                release(),
                &[
                    ("PATH", &path),
                    ("HORDE_UPDATE", mode),
                    ("HORDE_VERSION", VERSION),
                    ("HORDE_STAGE_DIR", stage.to_str().unwrap()),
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
        text(&out.stdout).contains(&format!("Installed Horde {VERSION}")),
        "{}",
        text(&out.stdout)
    );
    let _ = std::fs::remove_dir_all(&root);
}
