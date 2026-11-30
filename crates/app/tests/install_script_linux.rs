//! `install.sh` on Linux (`docs/release.md` "Installing and updating") against a release on disk:
//! a small `herdr-frontend-<version>-linux-x86_64.tar.gz` beside its `.sha256`, read through
//! `file://` URLs, installed into scratch folders. The install with its desktop entry, a second
//! run, the checksum check, the update's `stage` and `swap` modes, and the skip on a musl Linux.
//!
//! The machine is faked (`uname` says Linux on x86_64, `ldd` says glibc or musl), and the script
//! needs only `curl`, `tar` and `sha256sum`, so this runs on macOS too, as well as on Linux.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

const VERSION: &str = "9.9.9";
const TARBALL: &str = "herdr-frontend-9.9.9-linux-x86_64.tar.gz";
const ENTRY: &str = "share/applications/dev.herdr.frontend.desktop";
const ICON: &str = "share/icons/hicolor/scalable/apps/dev.herdr.frontend.svg";

fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../install.sh")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-install-linux-{name}-{}",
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

/// A `herdr-frontend` folder in `dir`, laid out as `scripts/release-linux` lays it out, whose
/// binary is a script reporting `version`.
fn fake_app(dir: &Path, version: &str) -> PathBuf {
    let app = dir.join("herdr-frontend");
    for sub in [
        "bin",
        "share/applications",
        "share/icons/hicolor/scalable/apps",
    ] {
        std::fs::create_dir_all(app.join(sub)).unwrap();
    }
    let bin = app.join("bin/herdr-frontend");
    std::fs::write(
        &bin,
        format!("#!/bin/sh\necho \"herdr-frontend {version}\"\n"),
    )
    .unwrap();
    ok(Command::new("chmod").arg("+x").arg(&bin));
    std::fs::write(
        app.join(ENTRY),
        "[Desktop Entry]\nType=Application\nName=herdr-frontend\nExec=herdr-frontend\n\
         Icon=dev.herdr.frontend\nStartupWMClass=dev.herdr.frontend\n",
    )
    .unwrap();
    std::fs::write(
        app.join(ICON),
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n",
    )
    .unwrap();
    app
}

/// The release, made once: `api/latest.json` (the tag, as GitHub writes it) and
/// `download/v9.9.9/` (the tarball and its .sha256).
fn release() -> &'static Path {
    static RELEASE: OnceLock<PathBuf> = OnceLock::new();
    RELEASE.get_or_init(|| {
        let dir = scratch("release");
        let stage = dir.join("stage");
        fake_app(&stage, VERSION);
        let files = dir.join(format!("download/v{VERSION}"));
        std::fs::create_dir_all(&files).unwrap();
        ok(Command::new("tar")
            .arg("-czf")
            .arg(files.join(TARBALL))
            .arg("-C")
            .arg(&stage)
            .arg("herdr-frontend"));
        ok(Command::new("sh").arg("-c").arg(format!(
            "cd '{}' && sha256sum {TARBALL} > {TARBALL}.sha256",
            files.display()
        )));
        std::fs::create_dir_all(dir.join("api")).unwrap();
        std::fs::write(
            dir.join("api/latest.json"),
            format!(
                "{{\n  \"url\": \"x\",\n  \"tag_name\": \"v{VERSION}\",\n  \"assets\": []\n}}\n"
            ),
        )
        .unwrap();
        dir
    })
}

/// A copy of [`release`] whose `.sha256` names another hash.
fn damaged_release() -> PathBuf {
    let dir = scratch("damaged");
    ok(Command::new("cp").arg("-R").arg(release()).arg(&dir));
    let copy = dir.join(release().file_name().unwrap());
    std::fs::write(
        copy.join(format!("download/v{VERSION}/{TARBALL}.sha256")),
        format!("{}  {TARBALL}\n", "0".repeat(64)),
    )
    .unwrap();
    copy
}

/// A `PATH` whose `uname` reports Linux on x86_64 and whose `ldd` reports `libc` (glibc or
/// musl), ahead of the system's folders.
fn linux(root: &Path, libc: &str) -> String {
    let fake = root.join(format!("fake-bin-{libc}"));
    std::fs::create_dir_all(&fake).unwrap();
    let ldd = match libc {
        "musl" => "echo 'musl libc (x86_64)' >&2; exit 1",
        _ => "echo 'ldd (GNU libc) 2.44'",
    };
    for (name, body) in [
        (
            "uname",
            "case $1 in -s) echo Linux ;; -m) echo x86_64 ;; *) exit 1 ;; esac".to_owned(),
        ),
        ("ldd", ldd.to_owned()),
    ] {
        let path = fake.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        ok(Command::new("chmod").arg("+x").arg(&path));
    }
    format!("{}:/usr/bin:/bin:/usr/sbin:/sbin", fake.display())
}

/// `install.sh` from `release` on a glibc Linux, with a scratch home (so `~/.local/share` is
/// there), the command linked into `root`'s `bin`, and `env` on top.
fn install(root: &Path, release: &Path, env: &[(&str, &str)]) -> Output {
    let home = root.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut command = Command::new("/bin/bash");
    command
        .arg(script())
        .env("HOME", &home)
        .env("PATH", linux(root, "glibc"))
        .env("HERDR_FRONTEND_HOME", root.join("frontend-home"))
        .env(
            "HERDR_FRONTEND_RELEASE_URL",
            format!("file://{}", release.join("api/latest.json").display()),
        )
        .env(
            "HERDR_FRONTEND_DOWNLOAD_URL",
            format!("file://{}", release.join("download").display()),
        )
        .env("HERDR_FRONTEND_BIN_DIR", root.join("bin"))
        .env_remove("XDG_DATA_HOME")
        .env_remove("HERDR_FRONTEND_APP_DIR")
        .env_remove("HERDR_FRONTEND_VERSION")
        .env_remove("HERDR_FRONTEND_UPDATE")
        .env_remove("HERDR_FRONTEND_STAGE_DIR");
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().unwrap()
}

/// The version the app's binary reports.
fn reports(app: &Path) -> String {
    let out = Command::new(app.join("bin/herdr-frontend"))
        .arg("--version")
        .output()
        .unwrap();
    text(&out.stdout).trim().to_owned()
}

#[test]
fn it_installs_the_latest_release_into_local_share_with_its_desktop_entry() {
    let root = scratch("fresh");
    let share = root.join("home/.local/share");
    fake_app(&share, "1.0.0");
    let app = share.join("herdr-frontend");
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
    assert!(!share.join("herdr-frontend.new").exists());
    assert!(!share.join("herdr-frontend.old").exists());
    let binary = app.join("bin/herdr-frontend");
    assert_eq!(
        std::fs::read_link(root.join("bin/herdr-frontend")).unwrap(),
        binary
    );
    // The desktop entry runs the installed binary, which a launcher's PATH may not reach, and
    // its icon sits in the icon theme.
    let entry =
        std::fs::read_to_string(share.join("applications/dev.herdr.frontend.desktop")).unwrap();
    assert!(
        entry.contains(&format!("\nExec=\"{}\"\n", binary.display())),
        "{entry}"
    );
    assert!(
        entry.contains("StartupWMClass=dev.herdr.frontend"),
        "{entry}"
    );
    assert!(
        share
            .join("icons/hicolor/scalable/apps/dev.herdr.frontend.svg")
            .is_file()
    );

    // Again: the same version stays as it is, and a desktop entry gone since (or never made, by
    // a tarball unpacked by hand) comes back.
    std::fs::remove_file(share.join("applications/dev.herdr.frontend.desktop")).unwrap();
    let out = install(&root, release(), &[]);
    let stdout = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(
        stdout.contains(&format!("herdr-frontend {VERSION} is already installed")),
        "{stdout}"
    );
    assert!(!stdout.contains("Downloading"), "{stdout}");
    assert!(
        share
            .join("applications/dev.herdr.frontend.desktop")
            .is_file()
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn xdg_data_home_and_the_app_dir_move_it() {
    let root = scratch("moved");
    let data = root.join("data");
    let apps = root.join("apps");
    let out = install(
        &root,
        release(),
        &[
            ("XDG_DATA_HOME", data.to_str().unwrap()),
            ("HERDR_FRONTEND_APP_DIR", apps.to_str().unwrap()),
        ],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        reports(&apps.join("herdr-frontend")),
        format!("herdr-frontend {VERSION}")
    );
    assert!(
        data.join("applications/dev.herdr.frontend.desktop")
            .is_file()
    );
    assert!(
        !root.join("home/.local/share").exists(),
        "nothing in the home's own"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_download_that_fails_its_checksum_installs_nothing() {
    let root = scratch("damaged-install");
    let share = root.join("home/.local/share");
    fake_app(&share, "1.0.0");
    let damaged = damaged_release();
    let out = install(&root, &damaged, &[]);
    let stderr = text(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&format!("{TARBALL} doesn't match its checksum")),
        "{stderr}"
    );
    assert!(stderr.contains("nothing was installed"), "{stderr}");
    assert_eq!(
        reports(&share.join("herdr-frontend")),
        "herdr-frontend 1.0.0",
        "the installed app is untouched"
    );
    assert!(!root.join("bin").exists(), "nothing linked");
    assert!(!share.join("applications").exists(), "no desktop entry");
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(damaged.parent().unwrap());
}

#[test]
fn an_update_downloads_beside_the_app_then_swaps_it_in() {
    let root = scratch("update");
    let share = root.join("home/.local/share");
    fake_app(&share, "1.0.0");
    let app = share.join("herdr-frontend");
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
                ("HERDR_FRONTEND_APP_DIR", share.to_str().unwrap()),
            ],
        )
    };

    let out = update("stage");
    assert!(out.status.success(), "{}", text(&out.stderr));
    let staged = stage.join(VERSION).join("herdr-frontend");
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
    assert!(
        share
            .join("applications/dev.herdr.frontend.desktop")
            .is_file(),
        "an update refreshes the desktop entry"
    );

    // A download that isn't the version any more isn't swapped in.
    fake_app(&stage.join(VERSION), "9.9.8");
    let out = update("swap");
    assert_eq!(out.status.code(), Some(1));
    assert!(
        text(&out.stderr).contains("isn't herdr-frontend 9.9.9"),
        "{}",
        text(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_musl_linux_says_so_and_succeeds_installing_nothing() {
    let root = scratch("musl");
    let path = linux(&root, "musl");
    let out = install(&root, release(), &[("PATH", &path)]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "herdr-frontend: macOS on Apple silicon and Linux on x86_64 only; skipping install on \
         Linux/x86_64 (musl).\n"
    );
    assert!(
        !root.join("home/.local/share").exists(),
        "nothing installed"
    );
    assert!(!root.join("bin").exists(), "nothing linked");
    let _ = std::fs::remove_dir_all(&root);
}

/// GitHub's API, which only gets the GitHub CLI's token.
const GITHUB_API: &str = "https://api.github.com/repos/eli0shin/herdr-frontend/releases/latest";

/// A glibc Linux `PATH` ([`linux`]) with a `gh` running `gh` ahead of it, and a `curl` that
/// answers [`GITHUB_API`] from `release` (failing as GitHub refusing a token does, for a request
/// with a header on stdin, when `refuse`), noting each request's arguments in `root/api-args` and
/// its stdin in `root/api-stdin`; anything else goes to the system's curl.
fn with_gh(root: &Path, release: &Path, gh: &str, refuse: bool) -> String {
    let fake = root.join("fake-bin-gh");
    std::fs::create_dir_all(&fake).unwrap();
    let refused = if refuse {
        "[ -s \"$notes/api-stdin\" ] && { echo 'curl: (22) The requested URL returned error: 401' >&2; exit 22; }"
    } else {
        ""
    };
    let curl = format!(
        r#"notes='{root}'
case " $* " in
*" {GITHUB_API} "*) ;;
*) exec /usr/bin/curl "$@" ;;
esac
printf '%s\n' "$@" >>"$notes/api-args"; echo -- >>"$notes/api-args"; cat >"$notes/api-stdin"
{refused}
while [ $# -gt 0 ]; do [ "$1" = -o ] && out=$2; shift; done
cp '{latest}' "$out""#,
        root = root.display(),
        latest = release.join("api/latest.json").display(),
    );
    for (name, body) in [("gh", gh), ("curl", curl.as_str())] {
        let path = fake.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        ok(Command::new("chmod").arg("+x").arg(&path));
    }
    format!("{}:{}", fake.display(), linux(root, "glibc"))
}

/// A `gh` logged in to github.com, whose token is `gho_secret123`.
const LOGGED_IN: &str = r#"[ "$*" = "auth token --hostname github.com" ] && echo gho_secret123"#;

#[test]
fn the_release_is_read_with_the_github_clis_token_on_stdin_never_in_arguments() {
    let root = scratch("token");
    let path = with_gh(&root, release(), LOGGED_IN, false);
    let out = install(
        &root,
        release(),
        &[("PATH", &path), ("HERDR_FRONTEND_RELEASE_URL", GITHUB_API)],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        std::fs::read_to_string(root.join("api-stdin")).unwrap(),
        "Authorization: Bearer gho_secret123\n"
    );
    let args = std::fs::read_to_string(root.join("api-args")).unwrap();
    assert_eq!(args.matches("\n--\n").count(), 1, "one request: {args}");
    assert!(args.contains("-H\n@-\n"), "{args}");
    assert!(
        !args.contains("gho_secret123"),
        "the token is in curl's arguments: {args}"
    );
    assert!(!text(&out.stdout).contains("gho_secret123"));
    assert!(!text(&out.stderr).contains("gho_secret123"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_gh_that_isnt_logged_in_reads_the_release_unauthenticated_and_quietly() {
    let root = scratch("logged-out");
    let gh = "echo 'You are not logged into any GitHub hosts. To log in, run: gh auth login' >&2; exit 1";
    let path = with_gh(&root, release(), gh, false);
    let out = install(
        &root,
        release(),
        &[("PATH", &path), ("HERDR_FRONTEND_RELEASE_URL", GITHUB_API)],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stderr), "", "nothing from gh");
    assert_eq!(std::fs::read_to_string(root.join("api-stdin")).unwrap(), "");
    let args = std::fs::read_to_string(root.join("api-args")).unwrap();
    assert!(!args.contains("@-"), "{args}");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_token_github_refuses_reads_the_release_again_without_it() {
    let root = scratch("refused");
    let path = with_gh(&root, release(), LOGGED_IN, true);
    let out = install(
        &root,
        release(),
        &[("PATH", &path), ("HERDR_FRONTEND_RELEASE_URL", GITHUB_API)],
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    let args = std::fs::read_to_string(root.join("api-args")).unwrap();
    assert_eq!(args.matches("\n--\n").count(), 2, "two requests: {args}");
    assert_eq!(std::fs::read_to_string(root.join("api-stdin")).unwrap(), "");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_release_url_off_github_never_gets_the_token() {
    let root = scratch("off-github");
    let gh = format!("touch '{}/gh-ran'; echo gho_secret123", root.display());
    let path = with_gh(&root, release(), &gh, false);
    // `install` points it at the release on disk.
    let out = install(&root, release(), &[("PATH", &path)]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!root.join("api-args").exists(), "GitHub's API wasn't asked");
    assert!(
        !root.join("gh-ran").exists(),
        "gh wasn't asked for the token"
    );
    let _ = std::fs::remove_dir_all(&root);
}
