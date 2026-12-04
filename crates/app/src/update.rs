use std::cmp::Ordering;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering as Atomic};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime};

use herdr_client::process;
use model::{Action, AppCommand, Level, Toast};
use serde_json::Value;

use crate::config::settings::Settings;

const INSTALL_SH: &str = include_str!("../../../install.sh");

pub const RELEASE_URL: &str = "https://api.github.com/repos/eli0shin/horde/releases/latest";
pub const RELEASE_URL_VAR: &str = "HORDE_RELEASE_URL";

const LOOK_EVERY: Duration = Duration::from_secs(30);

const SLEPT: Duration = Duration::from_secs(60);

const OFFLINE_EXITS: [i32; 3] = [5, 6, 7];

const HTTP_ERROR_EXIT: i32 = 22;

const GH_TIMEOUT: Duration = Duration::from_secs(5);

const REQUEST_TIMEOUT_S: &str = "30";

const CHECK_TIMEOUT: Duration = Duration::from_secs(60);

const INSTALL_TIMEOUT: Duration = Duration::from_secs(30 * 60);

const RESTART_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_owned())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut parts = core.split('.').map(|p| {
            (!p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse::<u64>().ok())
                .flatten()
        });
        let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        Some(Version {
            major,
            minor,
            patch,
            pre,
        })
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("the crate's version is a version")
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => a.cmp(b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub ready: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Bundle,
    Folder,
}

impl Layout {
    pub const HERE: Layout = if cfg!(target_os = "macos") {
        Layout::Bundle
    } else {
        Layout::Folder
    };

    pub fn name(self) -> &'static str {
        match self {
            Layout::Bundle => "Horde.app",
            Layout::Folder => "horde",
        }
    }

    pub fn binary(self, app: &Path) -> PathBuf {
        match self {
            Layout::Bundle => app.join("Contents/MacOS/horde"),
            Layout::Folder => app.join("bin/horde"),
        }
    }

    pub fn app_of(self, exe: &Path) -> Option<PathBuf> {
        let mut app = exe.to_owned();
        let depth = match self {
            Layout::Bundle => 3,
            Layout::Folder => 2,
        };
        for _ in 0..depth {
            app = app.parent()?.to_owned();
        }
        (app.file_name()? == self.name() && self.binary(&app) == exe).then_some(app)
    }

    pub fn download(self, version: &Version) -> String {
        match self {
            Layout::Bundle => format!("horde-{version}-macos.dmg"),
            Layout::Folder => format!("horde-{version}-linux-x86_64.tar.gz"),
        }
    }
}

impl Release {
    pub fn parse(json: &str) -> Result<Release, String> {
        Release::parse_for(json, Layout::HERE)
    }

    pub fn parse_for(json: &str, layout: Layout) -> Result<Release, String> {
        let value: Value = serde_json::from_str(json)
            .map_err(|e| format!("GitHub's answer isn't a release: {e}"))?;
        let tag = value
            .get("tag_name")
            .and_then(Value::as_str)
            .ok_or("GitHub's answer has no tag_name")?;
        let version = Version::parse(tag)
            .ok_or_else(|| format!("the release's tag {tag:?} isn't a version"))?;
        let download = layout.download(&version);
        let sha = format!("{download}.sha256");
        let names: Vec<&str> = value
            .get("assets")
            .and_then(Value::as_array)
            .map(|assets| {
                assets
                    .iter()
                    .filter_map(|a| a.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        let ready = names.contains(&download.as_str()) && names.contains(&sha.as_str());
        Ok(Release { version, ready })
    }

    pub fn latest(scratch: &Path) -> Result<Release, CheckFailed> {
        let url = std::env::var(RELEASE_URL_VAR)
            .ok()
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| RELEASE_URL.to_owned());
        let token = takes_token(&url)
            .then(|| find_gh().and_then(|gh| github_token(&gh, GH_TIMEOUT)))
            .flatten();
        Release::read(&url, scratch, Path::new("curl"), token.as_deref())
    }

    fn read(
        url: &str,
        scratch: &Path,
        curl: &Path,
        token: Option<&str>,
    ) -> Result<Release, CheckFailed> {
        let mut out = Release::request(url, scratch, curl, token)?;
        if token.is_some() && out.status.code() == Some(HTTP_ERROR_EXIT) {
            out = Release::request(url, scratch, curl, None)?;
        }
        if !out.status.success() {
            let why = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(CheckFailed {
                why: format!("can't read the latest release from {url}: {why}"),
                offline: out
                    .status
                    .code()
                    .is_some_and(|code| OFFLINE_EXITS.contains(&code)),
            });
        }
        Ok(Release::parse(&String::from_utf8_lossy(&out.stdout))?)
    }

    fn request(
        url: &str,
        scratch: &Path,
        curl: &Path,
        token: Option<&str>,
    ) -> Result<process::Output, String> {
        let mut command = Command::new(curl);
        command
            .args(["-fsSL", "--max-time", REQUEST_TIMEOUT_S])
            .args(["-H", "Accept: application/vnd.github+json"])
            .args(["-H", &format!("User-Agent: horde/{}", Version::current())]);
        let out = match token {
            Some(token) => {
                command.args(["-H", "@-"]).arg(url);
                let header = format!("Authorization: Bearer {token}\n");
                process::output_with_input(&mut command, header.as_bytes(), scratch, CHECK_TIMEOUT)
            }
            None => process::output(command.arg(url), scratch, CHECK_TIMEOUT),
        };
        out.map_err(|e| match e.kind() {
            std::io::ErrorKind::TimedOut => {
                format!("can't read the latest release from {url}: {e}")
            }
            _ => format!("can't run curl: {e}"),
        })
    }
}

fn takes_token(url: &str) -> bool {
    url.starts_with("https://api.github.com/")
}

fn find_gh() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(
            home.as_deref()
                .map(herdr_client::usual_dirs)
                .unwrap_or_default(),
        )
        .map(|dir| dir.join("gh"))
        .find(|gh| gh.is_file())
}

fn github_token(gh: &Path, timeout: Duration) -> Option<String> {
    let mut command = Command::new(gh);
    command
        .args(["auth", "token", "--hostname", "github.com"])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1");
    let (status, out) = process::secret_output(&mut command, timeout).ok()?;
    if !status.success() {
        return None;
    }
    let token = String::from_utf8(out).ok()?.trim().to_owned();
    (!token.is_empty() && token.bytes().all(|b| b.is_ascii_graphic())).then_some(token)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckFailed {
    pub why: String,
    pub offline: bool,
}

impl From<String> for CheckFailed {
    fn from(why: String) -> CheckFailed {
        CheckFailed {
            why,
            offline: false,
        }
    }
}

impl From<&str> for CheckFailed {
    fn from(why: &str) -> CheckFailed {
        CheckFailed::from(why.to_owned())
    }
}

impl fmt::Display for CheckFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

pub fn installed_app() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("can't find this binary: {e}"))?;
    let exe = exe.canonicalize().unwrap_or(exe);
    Layout::HERE.app_of(&exe).ok_or_else(|| {
        let checkout = match Layout::HERE {
            Layout::Bundle => "a checkout updates with `just install`",
            Layout::Folder => "a checkout updates by building it again",
        };
        format!(
            "{} isn't in an installed {}; {checkout}",
            exe.display(),
            Layout::HERE.name()
        )
    })
}

pub fn destination(running: &Path) -> Result<PathBuf, String> {
    destination_for(
        Layout::HERE,
        running,
        std::env::var_os("HORDE_APP_DIR"),
        std::env::var_os("HOME"),
    )
}

pub fn destination_for(
    layout: Layout,
    running: &Path,
    app_dir: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    if layout == Layout::Folder {
        return Ok(running.to_owned());
    }
    let apps = match (app_dir.filter(|d| !d.is_empty()), home) {
        (Some(dir), _) => PathBuf::from(dir),
        (None, Some(home)) if !home.is_empty() => Path::new(&home).join("Applications"),
        (None, _) => {
            return Err("HOME isn't set, so there's no ~/Applications to update into".into());
        }
    };
    Ok(apps.join(layout.name()))
}

pub fn stage_dir(state: &Path) -> PathBuf {
    state.join("update")
}

pub fn staged(dir: &Path) -> Option<Version> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| {
            let app = e.path().join(Layout::HERE.name());
            Layout::HERE.binary(&app).is_file()
        })
        .filter_map(|e| Version::parse(e.file_name().to_str()?))
        .max()
}

pub fn stage(dir: &Path, version: &Version) -> Result<(), String> {
    run_install(
        dir,
        &[
            ("HORDE_UPDATE", "stage".as_ref()),
            ("HORDE_STAGE_DIR", dir.as_os_str()),
            ("HORDE_VERSION", version.to_string().as_ref()),
        ],
    )
    .map(drop)
}

pub fn swap(app: &Path, dir: &Path, version: &Version) -> Result<Vec<String>, String> {
    let apps = app
        .parent()
        .ok_or_else(|| format!("{} has no folder", app.display()))?;
    run_install(
        dir,
        &[
            ("HORDE_UPDATE", "swap".as_ref()),
            ("HORDE_STAGE_DIR", dir.as_os_str()),
            ("HORDE_VERSION", version.to_string().as_ref()),
            ("HORDE_APP_DIR", apps.as_os_str()),
        ],
    )
}

fn run_install(scratch: &Path, env: &[(&str, &std::ffi::OsStr)]) -> Result<Vec<String>, String> {
    use std::os::unix::process::CommandExt;
    let mut bash = Command::new("/bin/bash");
    bash.args(["-c", INSTALL_SH, "install.sh"])
        .envs(env.iter().copied())
        .process_group(0);
    let out = process::output(&mut bash, scratch, INSTALL_TIMEOUT)
        .map_err(|e| format!("can't run the installer: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    let mut lines = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(|l| l.strip_prefix("horde: ").unwrap_or(l).to_owned());
    if out.status.success() {
        return Ok(lines.collect());
    }
    Err(lines
        .next_back()
        .unwrap_or_else(|| format!("the installer failed ({})", out.status)))
}

pub fn relaunch_after_exit(exe: Option<&Path>) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let exe = match exe {
        Some(exe) => exe.to_owned(),
        None => std::env::current_exe().map_err(|e| format!("can't find this binary: {e}"))?,
    };
    let mut sh = Command::new("/bin/sh");
    sh.args([
            "-c",
            r#"i=0; while kill -0 "$1" 2>/dev/null && [ $i -lt 200 ]; do sleep 0.1; i=$((i + 1)); done; exec "$0""#,
        ])
        .arg(&exe)
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    process::spawn(&mut sh)
        .map(drop)
        .map_err(|e| format!("can't restart {}: {e}", exe.display()))
}

pub fn cli(args: &[String]) -> i32 {
    if args != ["update"] {
        eprintln!("horde: usage: horde update");
        return 2;
    }
    match update() {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("horde: {why}");
            1
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Plan {
    UpToDate,
    Install {
        version: Version,
        why: Option<String>,
    },
}

pub fn plan(
    current: &Version,
    latest: Result<Release, String>,
    staged: Option<Version>,
    moving: bool,
    to: &Path,
) -> Result<Plan, String> {
    match latest {
        Ok(latest) if latest.version <= *current && !moving => Ok(Plan::UpToDate),
        Ok(latest) if latest.version <= *current => Ok(Plan::Install {
            version: current.clone(),
            why: Some(format!(
                "Horde {current} is up to date; moving it to {}.",
                to.display()
            )),
        }),
        Ok(latest) if !latest.ready => Err(format!(
            "Horde {} is out, but its download isn't up yet (its build takes a few \
             minutes); try again then",
            latest.version
        )),
        Ok(latest) => Ok(Plan::Install {
            version: latest.version,
            why: None,
        }),
        Err(why) => match staged.filter(|v| v > current) {
            Some(v) => Ok(Plan::Install {
                why: Some(format!(
                    "Can't check ({why}); installing the {v} downloaded already."
                )),
                version: v,
            }),
            None => Err(why),
        },
    }
}

fn update() -> Result<(), String> {
    let current = Version::current();
    let running = installed_app()?;
    let app = destination(&running)?;
    let moving = app.canonicalize().unwrap_or_else(|_| app.clone()) != running;
    let dir = stage_dir(&crate::control::state_home());
    println!("Horde {current} at {}", running.display());
    println!("Checking for updates...");
    let latest = Release::latest(&dir).map_err(|e| e.why);
    let new = match plan(&current, latest, staged(&dir), moving, &app)? {
        Plan::UpToDate => {
            println!("Horde {current} is up to date.");
            return restart_older_window(&current, &app);
        }
        Plan::Install { version, why } => {
            if let Some(why) = why {
                println!("{why}");
            }
            version
        }
    };
    if staged(&dir).as_ref() != Some(&new) {
        println!("Downloading Horde {new}...");
        stage(&dir, &new)?;
    }
    let window = Open::now();
    for note in swap(&app, &dir, &new)? {
        eprintln!("horde: {note}");
    }
    if new == current {
        println!("Installed Horde {new} at {}.", app.display());
    } else {
        println!("Updated Horde {current} to {new} at {}.", app.display());
    }
    match window {
        Some(open) => restart_window(&new, &app, &open),
        None => Ok(()),
    }
}

const RESTARTS_AS_ITSELF_THROUGH: Version = Version {
    major: 0,
    minor: 2,
    patch: 1,
    pre: None,
};

const SELF_RESTART_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct Open {
    pub version: Option<String>,
    pub binary: Option<Option<PathBuf>>,
}

impl Open {
    fn now() -> Option<Open> {
        let version = crate::control::window_version()?;
        Some(Open {
            version,
            binary: crate::control::window_binary(),
        })
    }
}

pub fn start_after(layout: Layout, open: &Open) -> Option<Duration> {
    if layout != Layout::Bundle {
        return None;
    }
    let version = Version::parse(open.version.as_deref()?)?;
    if version > RESTARTS_AS_ITSELF_THROUGH {
        return None;
    }
    match &open.binary {
        Some(Some(binary)) if binary.exists() => None,
        Some(Some(_)) => Some(Duration::ZERO),
        _ => Some(SELF_RESTART_WAIT),
    }
}

pub fn restart_cli(args: &[String]) -> i32 {
    if args != ["restart"] {
        eprintln!("horde: usage: horde restart");
        return 2;
    }
    let restarted = installed_app()
        .and_then(|running| destination(&running))
        .and_then(|app| match Open::now() {
            Some(open) => restart_window(&Version::current(), &app, &open),
            None => Err("no Horde window is open".into()),
        });
    match restarted {
        Ok(()) => 0,
        Err(why) => {
            eprintln!("horde: {why}");
            1
        }
    }
}

fn restart_older_window(current: &Version, app: &Path) -> Result<(), String> {
    match Open::now() {
        Some(open)
            if open
                .version
                .as_deref()
                .and_then(Version::parse)
                .is_some_and(|v| v < *current) =>
        {
            restart_window(current, app, &open)
        }
        _ => Ok(()),
    }
}

fn restart_window(new: &Version, app: &Path, open: &Open) -> Result<(), String> {
    let binary = Layout::HERE.binary(app);
    let start = start_after(Layout::HERE, open).map(|after| (binary.as_path(), after));
    match crate::control::restart_running(RESTART_TIMEOUT, start) {
        Ok(Some(running)) => {
            println!("Restarted the Horde window: it runs {running}.");
            if Version::parse(&running).is_some_and(|v| v < *new) {
                println!(
                    "It started again from an older copy: quit it and open Horde from {} \
                     to run {new}.",
                    app.display()
                );
            }
            Ok(())
        }
        Ok(None) => {
            println!("Restarted the Horde window.");
            Ok(())
        }
        Err(crate::control::Restart::Refused) => {
            println!(
                "The open window is too old to restart itself: quit and reopen Horde to \
                 run {new}."
            );
            Ok(())
        }
        Err(crate::control::Restart::Failed(why)) => Err(format!(
            "Horde {new} is installed, but the window didn't restart on it: {why}"
        )),
    }
}

pub trait Source: Send + Sync {
    fn latest(&self) -> Result<Release, CheckFailed>;
    fn staged(&self) -> Option<Version>;
    fn stage(&self, version: &Version) -> Result<(), String>;
    fn swap(&self, version: &Version) -> Result<(), String>;
    fn relaunch(&self) -> Result<(), String>;
}

pub struct GitHub {
    pub app: PathBuf,
    pub stage: PathBuf,
}

impl Source for GitHub {
    fn latest(&self) -> Result<Release, CheckFailed> {
        Release::latest(&self.stage)
    }

    fn staged(&self) -> Option<Version> {
        staged(&self.stage)
    }

    fn stage(&self, version: &Version) -> Result<(), String> {
        stage(&self.stage, version)
    }

    fn swap(&self, version: &Version) -> Result<(), String> {
        for note in swap(&self.app, &self.stage, version)? {
            eprintln!("horde: {note}");
        }
        Ok(())
    }

    fn relaunch(&self) -> Result<(), String> {
        let exe = Layout::HERE.binary(&self.app);
        relaunch_after_exit(exe.is_file().then_some(exe.as_path()))
    }
}

enum Outcome {
    Checked {
        latest: Result<Release, CheckFailed>,
        by_hand: bool,
    },
    Staged(Result<Version, String>),
    Swapped(Result<(), String>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Busy {
    Checking,
    Downloading(Version),
    Restarting(Version),
}

#[derive(Debug, PartialEq)]
pub enum Note {
    Toast(Toast),
    Restart,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub text: String,
    pub restart: bool,
}

pub struct Updates {
    source: Option<Arc<dyn Source>>,
    why_not: String,
    current: Version,
    pub ready: Option<Version>,
    pub busy: Option<Busy>,
    restart_after: bool,
    told: Option<Version>,
    tx: mpsc::Sender<Outcome>,
    rx: mpsc::Receiver<Outcome>,
    wake: Option<rune::Waker>,
    every: Arc<AtomicU64>,
}

impl Default for Updates {
    fn default() -> Self {
        Updates::new(None, "this build doesn't update itself")
    }
}

impl Updates {
    pub fn new(source: Option<Arc<dyn Source>>, why_not: impl Into<String>) -> Updates {
        let (tx, rx) = mpsc::channel();
        Updates {
            source,
            why_not: why_not.into(),
            current: Version::current(),
            ready: None,
            busy: None,
            restart_after: false,
            told: None,
            tx,
            rx,
            wake: None,
            every: Arc::new(AtomicU64::new(
                Settings::default().update_check_every().as_secs(),
            )),
        }
    }

    pub fn check_every(&self, every: Duration) {
        self.every.store(every.as_secs(), Atomic::Relaxed);
    }

    pub fn every(&self) -> Duration {
        Duration::from_secs(self.every.load(Atomic::Relaxed))
    }

    pub fn installed(state: Option<&Path>) -> Updates {
        match (installed_app().and_then(|app| destination(&app)), state) {
            (Ok(app), Some(state)) => Updates::new(
                Some(Arc::new(GitHub {
                    app,
                    stage: stage_dir(state),
                })),
                "",
            ),
            (Ok(_), None) => Updates::new(None, "this window has no state folder to update from"),
            (Err(why), _) => Updates::new(None, why),
        }
    }

    pub fn running(mut self, version: Version) -> Updates {
        self.current = version;
        self
    }

    pub fn start(&mut self, wake: rune::Waker) {
        if self.wake.is_some() {
            return;
        }
        self.wake = Some(wake.clone());
        let Some(source) = self.source.clone() else {
            return;
        };
        let (tx, every) = (self.tx.clone(), self.every.clone());
        let started = std::thread::Builder::new()
            .name("horde-updates".into())
            .spawn(move || {
                if let Some(version) = source.staged() {
                    let _ = tx.send(Outcome::Staged(Ok(version)));
                }
                loop {
                    let latest = source.latest();
                    let offline = latest.as_ref().is_err_and(|e| e.offline);
                    let checked = Outcome::Checked {
                        latest,
                        by_hand: false,
                    };
                    if tx.send(checked).is_err() {
                        return;
                    }
                    wake();
                    let checked = Now::read();
                    let mut looked = checked;
                    loop {
                        std::thread::sleep(LOOK_EVERY);
                        let now = Now::read();
                        let every = Duration::from_secs(every.load(Atomic::Relaxed));
                        if due(every, now.since(checked), now.since(looked), offline) {
                            break;
                        }
                        looked = now;
                    }
                }
            });
        if let Err(e) = started {
            eprintln!("horde: can't start the update checks: {e}");
        }
    }

    pub fn notice(&self) -> Option<Notice> {
        let text = match (&self.busy, &self.ready) {
            (Some(Busy::Restarting(v)), _) => format!("Restarting on {v}…"),
            (Some(Busy::Downloading(v)), _) if self.restart_after => format!("Downloading {v}…"),
            (Some(Busy::Checking), _) => "Checking for updates…".into(),
            (None, Some(v)) => {
                return Some(Notice {
                    text: format!("Horde {v} is ready"),
                    restart: true,
                });
            }
            _ => return None,
        };
        Some(Notice {
            text,
            restart: false,
        })
    }

    pub fn update_now(&mut self) -> Option<Toast> {
        match &self.busy {
            Some(Busy::Downloading(_)) => {
                self.restart_after = true;
                return None;
            }
            Some(_) => return None,
            None => {}
        }
        let Some(source) = self.source.clone() else {
            return Some(Toast::new(
                Level::Warning,
                "Can't update",
                self.why_not.clone(),
            ));
        };
        self.restart_after = true;
        self.busy = Some(Busy::Checking);
        self.spawn(move || Outcome::Checked {
            latest: source.latest(),
            by_hand: true,
        });
        None
    }

    fn restart_on_ready(&mut self) -> bool {
        let (Some(source), Some(version)) = (self.source.clone(), self.ready.clone()) else {
            return false;
        };
        self.swap(source, version);
        true
    }

    fn download(&mut self, source: Arc<dyn Source>, version: Version) {
        self.busy = Some(Busy::Downloading(version.clone()));
        self.spawn(move || Outcome::Staged(source.stage(&version).map(|()| version)));
    }

    fn swap(&mut self, source: Arc<dyn Source>, version: Version) {
        self.busy = Some(Busy::Restarting(version.clone()));
        self.spawn(move || {
            Outcome::Swapped(source.swap(&version).and_then(|()| source.relaunch()))
        });
    }

    pub fn relaunch(&self) -> Result<(), String> {
        match &self.source {
            Some(source) => source.relaunch(),
            None => relaunch_after_exit(None),
        }
    }

    fn spawn(&self, job: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        let started = std::thread::Builder::new()
            .name("horde-update".into())
            .spawn(move || {
                let _ = tx.send(job());
                if let Some(wake) = wake {
                    wake();
                }
            });
        if let Err(e) = started {
            let _ = self.tx.send(Outcome::Swapped(Err(format!(
                "can't start the update: {e}"
            ))));
        }
    }

    pub fn drain(&mut self) -> Vec<Note> {
        let mut notes = Vec::new();
        while let Ok(outcome) = self.rx.try_recv() {
            match outcome {
                Outcome::Checked { latest, by_hand } => self.checked(latest, by_hand, &mut notes),
                Outcome::Staged(staged) => self.staged(staged, &mut notes),
                Outcome::Swapped(Ok(())) => notes.push(Note::Restart),
                Outcome::Swapped(Err(why)) => {
                    self.busy = None;
                    self.ready = None;
                    self.restart_after = false;
                    notes.push(Note::Toast(Toast::new(Level::Error, "Update failed", why)));
                }
            }
        }
        notes
    }

    fn checked(
        &mut self,
        latest: Result<Release, CheckFailed>,
        by_hand: bool,
        notes: &mut Vec<Note>,
    ) {
        if by_hand && self.busy == Some(Busy::Checking) {
            self.busy = None;
        }
        let release = match latest {
            Ok(release) => release,
            Err(CheckFailed { why, .. }) => {
                if by_hand && self.restart_on_ready() {
                    eprintln!("horde: checking for updates: {why}; restarting on the download");
                } else if by_hand {
                    self.restart_after = false;
                    notes.push(Note::Toast(Toast::new(
                        Level::Error,
                        "Can't check for updates",
                        why,
                    )));
                } else {
                    eprintln!("horde: checking for updates: {why}");
                }
                return;
            }
        };
        let version = release.version;
        if version <= self.current || !release.ready {
            if by_hand && !self.restart_on_ready() {
                self.restart_after = false;
                notes.push(Note::Toast(if version <= self.current {
                    Toast::new(
                        Level::Success,
                        "Up to date",
                        format!("Horde {} is the latest", self.current),
                    )
                } else {
                    Toast::new(
                        Level::Info,
                        format!("Horde {version} is on its way"),
                        "Its download isn't up yet; try again in a few minutes",
                    )
                }));
            }
            return;
        }
        let Some(source) = self.source.clone() else {
            return;
        };
        if self.ready.as_ref().is_some_and(|ready| *ready >= version) {
            if by_hand {
                self.restart_on_ready();
            }
        } else if self.busy.is_none() {
            self.download(source, version);
        }
    }

    fn staged(&mut self, staged: Result<Version, String>, notes: &mut Vec<Note>) {
        if matches!(self.busy, Some(Busy::Downloading(_))) {
            self.busy = None;
        }
        let version = match staged {
            Ok(version) if version <= self.current => return,
            Ok(version) => version,
            Err(why) if self.restart_after && self.busy.is_none() && self.restart_on_ready() => {
                eprintln!("horde: downloading the update: {why}; restarting on the download");
                return;
            }
            Err(why) => {
                self.restart_after = false;
                notes.push(Note::Toast(Toast::new(
                    Level::Error,
                    "Can't download the update",
                    why,
                )));
                return;
            }
        };
        self.ready = Some(version.clone());
        if self.restart_after && self.busy.is_none() {
            if let Some(source) = self.source.clone() {
                self.swap(source, version);
            }
        } else if self.told.as_ref() != Some(&version) {
            self.told = Some(version.clone());
            notes.push(Note::Toast(
                Toast::new(
                    Level::Info,
                    format!("Horde {version} is ready"),
                    "Click to restart to update",
                )
                .on_click(Action::App(AppCommand::Update)),
            ));
        }
    }
}

#[derive(Clone, Copy)]
struct Now {
    mono: Instant,
    wall: SystemTime,
}

impl Now {
    fn read() -> Now {
        Now {
            mono: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    fn since(&self, earlier: Now) -> Elapsed {
        Elapsed {
            mono: self.mono.saturating_duration_since(earlier.mono),
            wall: self.wall.duration_since(earlier.wall).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Elapsed {
    mono: Duration,
    wall: Duration,
}

fn due(every: Duration, since_check: Elapsed, since_look: Elapsed, offline: bool) -> bool {
    offline
        || since_check.mono.max(since_check.wall) >= every
        || since_look.wall > since_look.mono + SLEPT
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_compare_by_number_and_a_prerelease_comes_first() {
        assert!(v("0.1.10") > v("0.1.9"), "numbers, not text");
        assert!(v("0.2.0") > v("0.1.99"));
        assert!(v("1.0.0") > v("0.99.99"));
        assert_eq!(v("v0.1.4"), v("0.1.4"), "a tag reads as its version");
        assert!(v("0.2.0") > v("0.2.0-rc.1"));
        assert!(v("0.2.0-rc.2") > v("0.2.0-rc.1"));
        assert!(v("0.2.0-rc.1") > v("0.1.9"));
        assert_eq!(v("0.1.4").cmp(&v("0.1.4")), Ordering::Equal);
        assert_eq!(v("0.2.0-rc.1").to_string(), "0.2.0-rc.1");
        for bad in [
            "", "v", "0.1", "0.1.4.5", "0.1.x", "0..1", "0.1.4-", "-1.0.0", "+1.0.0",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    fn release(tag: &str, assets: &[&str]) -> String {
        let assets: Vec<Value> = assets
            .iter()
            .map(|name| serde_json::json!({ "name": name, "browser_download_url": "x" }))
            .collect();
        serde_json::json!({ "tag_name": tag, "draft": false, "assets": assets }).to_string()
    }

    #[test]
    fn a_release_is_ready_once_its_dmg_and_checksum_are_up() {
        let both = ["horde-0.1.5-macos.dmg", "horde-0.1.5-macos.dmg.sha256"];
        assert_eq!(
            Release::parse_for(&release("v0.1.5", &both), Layout::Bundle),
            Ok(Release {
                version: v("0.1.5"),
                ready: true
            })
        );
        let building = Release::parse_for(&release("v0.1.5", &[]), Layout::Bundle).unwrap();
        assert_eq!(building.version, v("0.1.5"));
        assert!(
            !building.ready,
            "a release whose build still runs has no files yet"
        );
        assert!(
            !Release::parse_for(&release("v0.1.5", &both[..1]), Layout::Bundle)
                .unwrap()
                .ready
        );
        let other = ["horde-0.1.4-macos.dmg", "horde-0.1.4-macos.dmg.sha256"];
        assert!(
            !Release::parse_for(&release("v0.1.5", &other), Layout::Bundle)
                .unwrap()
                .ready
        );
    }

    #[test]
    fn a_release_is_ready_on_linux_once_its_tarball_and_checksum_are_up() {
        let mut all = vec!["horde-0.1.5-macos.dmg", "horde-0.1.5-macos.dmg.sha256"];
        let ready = |names: &[&str]| {
            Release::parse_for(&release("v0.1.5", names), Layout::Folder)
                .unwrap()
                .ready
        };
        assert!(!ready(&all), "the macOS download isn't Linux's");
        all.push("horde-0.1.5-linux-x86_64.tar.gz");
        assert!(!ready(&all), "nor without its checksum");
        all.push("horde-0.1.5-linux-x86_64.tar.gz.sha256");
        assert!(ready(&all));
        let here = Layout::HERE.download(&v("0.1.5"));
        let sha = format!("{here}.sha256");
        assert!(
            Release::parse(&release("v0.1.5", &[&here, &sha]))
                .unwrap()
                .ready
        );
    }

    #[test]
    fn a_release_without_a_version_tag_is_an_error() {
        assert!(
            Release::parse("not json")
                .unwrap_err()
                .contains("isn't a release")
        );
        assert!(Release::parse("{}").unwrap_err().contains("no tag_name"));
        assert!(
            Release::parse(&release("nightly", &[]))
                .unwrap_err()
                .contains("\"nightly\" isn't a version")
        );
    }

    #[test]
    fn only_a_bundle_named_herdr_frontend_app_is_installed() {
        let app_of = |exe: &str| Layout::Bundle.app_of(Path::new(exe));
        assert_eq!(
            app_of("/Applications/Horde.app/Contents/MacOS/horde"),
            Some(PathBuf::from("/Applications/Horde.app"))
        );
        assert_eq!(app_of("/x/target/debug/horde"), None);
        assert_eq!(app_of("/Applications/Other.app/Contents/MacOS/horde"), None);
    }

    #[test]
    fn on_macos_an_update_installs_into_home_applications_wherever_it_runs_from() {
        let to = |running: &str, app_dir: Option<&str>, home: Option<&str>| {
            destination_for(
                Layout::Bundle,
                Path::new(running),
                app_dir.map(Into::into),
                home.map(Into::into),
            )
        };
        let home_app = Ok(PathBuf::from("/Users/eli/Applications/Horde.app"));
        assert_eq!(
            to("/Applications/Horde.app", None, Some("/Users/eli")),
            home_app,
            "one in /Applications moves"
        );
        assert_eq!(
            to(
                "/Users/eli/Applications/Horde.app",
                Some(""),
                Some("/Users/eli")
            ),
            home_app
        );
        assert_eq!(
            to("/Applications/Horde.app", Some("/x"), Some("/Users/eli")),
            Ok(PathBuf::from("/x/Horde.app")),
            "HORDE_APP_DIR, as for install.sh"
        );
        assert!(to("/Applications/Horde.app", None, None).is_err());
        assert_eq!(
            destination_for(
                Layout::Folder,
                Path::new("/home/eli/.local/share/horde"),
                Some("/x".into()),
                Some("/home/eli".into()),
            ),
            Ok(PathBuf::from("/home/eli/.local/share/horde"))
        );
    }

    #[test]
    fn an_update_installs_what_is_newer_and_moves_an_up_to_date_copy() {
        let to = Path::new("/Users/eli/Applications/Horde.app");
        let current = v("0.2.2");
        let latest = |tag: &str, ready: bool| {
            Ok(Release {
                version: v(tag),
                ready,
            })
        };
        let install = |tag: &str| Plan::Install {
            version: v(tag),
            why: None,
        };
        assert_eq!(
            plan(&current, latest("0.2.2", true), None, false, to),
            Ok(Plan::UpToDate)
        );
        assert_eq!(
            plan(&current, latest("0.2.3", true), None, false, to),
            Ok(install("0.2.3"))
        );
        assert!(
            plan(&current, latest("0.2.3", false), None, false, to)
                .unwrap_err()
                .contains("isn't up yet")
        );
        assert_eq!(
            plan(&current, latest("0.2.2", true), None, true, to),
            Ok(Plan::Install {
                version: v("0.2.2"),
                why: Some(
                    "Horde 0.2.2 is up to date; moving it to \
                     /Users/eli/Applications/Horde.app."
                        .into()
                ),
            })
        );
        assert_eq!(
            plan(&current, latest("0.2.3", true), None, true, to),
            Ok(install("0.2.3")),
            "a newer one moves it too"
        );
        assert_eq!(
            plan(&current, Err("offline".into()), Some(v("0.2.2")), false, to),
            Err("offline".into())
        );
        assert!(matches!(
            plan(&current, Err("offline".into()), Some(v("0.2.3")), true, to),
            Ok(Plan::Install { version, why: Some(_) }) if version == v("0.2.3")
        ));
    }

    #[test]
    fn only_an_old_window_whose_binary_is_gone_gets_the_app_started_for_it() {
        let here = std::env::current_exe().unwrap();
        let gone = PathBuf::from("/nonexistent/Horde.app/Contents/MacOS/horde");
        let open = |version: Option<&str>, binary: Option<Option<&Path>>| Open {
            version: version.map(Into::into),
            binary: binary.map(|b| b.map(Path::to_owned)),
        };
        let after = |o: &Open| start_after(Layout::Bundle, o);
        assert_eq!(
            after(&open(Some("0.2.1"), Some(Some(&here)))),
            None,
            "it's there"
        );
        assert_eq!(
            after(&open(Some("0.2.1"), Some(Some(&gone)))),
            Some(Duration::ZERO),
            "the update removed it"
        );
        assert_eq!(
            after(&open(Some("0.2.0"), Some(None))),
            Some(SELF_RESTART_WAIT),
            "gone before the update looked: it may be back in place"
        );
        assert_eq!(after(&open(Some("0.2.1"), None)), Some(SELF_RESTART_WAIT));
        assert_eq!(after(&open(Some("0.2.2"), Some(Some(&gone)))), None);
        assert_eq!(after(&open(Some("0.3.0"), Some(None))), None);
        assert_eq!(after(&open(None, Some(Some(&gone)))), None);
        assert_eq!(
            start_after(Layout::Folder, &open(Some("0.2.1"), Some(Some(&gone)))),
            None
        );
    }

    #[test]
    fn on_linux_only_the_tarballs_folder_is_installed() {
        let app_of = |exe: &str| Layout::Folder.app_of(Path::new(exe));
        assert_eq!(
            app_of("/home/eli/.local/share/horde/bin/horde"),
            Some(PathBuf::from("/home/eli/.local/share/horde"))
        );
        assert_eq!(
            Layout::Folder.binary(Path::new("/x/horde")),
            PathBuf::from("/x/horde/bin/horde")
        );
        assert_eq!(app_of("/x/target/release/horde"), None, "a checkout");
        assert_eq!(app_of("/home/eli/.local/bin/horde"), None);
        assert_eq!(app_of("/x/other/bin/horde"), None);
        assert_eq!(app_of("/x/horde/bin/other"), None);
    }

    #[test]
    fn the_newest_download_with_an_app_is_the_staged_one() {
        let dir = std::env::temp_dir().join(format!("horde-staged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(staged(&dir), None, "no folder, nothing staged");
        for (name, with_app) in [
            ("0.1.5", true),
            ("0.1.10", true),
            ("0.2.0", false),
            (".partial.x", true),
        ] {
            let binary = Layout::HERE.binary(&dir.join(name).join(Layout::HERE.name()));
            std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
            if with_app {
                std::fs::write(&binary, "").unwrap();
            }
        }
        assert_eq!(
            staged(&dir),
            Some(v("0.1.10")),
            "0.2.0 has no app; a partial isn't a version"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Default)]
    struct Fake {
        latest: Mutex<Option<Result<Release, CheckFailed>>>,
        stage: Mutex<Option<Result<(), String>>>,
        staged_before: Mutex<Option<Version>>,
        downloads: Mutex<Vec<Version>>,
        swaps: Mutex<Vec<Version>>,
        relaunched: AtomicUsize,
    }

    impl Source for Fake {
        fn latest(&self) -> Result<Release, CheckFailed> {
            self.latest
                .lock()
                .unwrap()
                .clone()
                .expect("a latest release")
        }
        fn staged(&self) -> Option<Version> {
            self.staged_before.lock().unwrap().clone()
        }
        fn stage(&self, version: &Version) -> Result<(), String> {
            self.downloads.lock().unwrap().push(version.clone());
            self.stage.lock().unwrap().clone().unwrap_or(Ok(()))
        }
        fn swap(&self, version: &Version) -> Result<(), String> {
            self.swaps.lock().unwrap().push(version.clone());
            Ok(())
        }
        fn relaunch(&self) -> Result<(), String> {
            self.relaunched.fetch_add(1, SeqCst);
            Ok(())
        }
    }

    fn updates(fake: &Arc<Fake>) -> Updates {
        let source: Arc<dyn Source> = fake.clone();
        Updates::new(Some(source), "").running(v("0.1.4"))
    }

    fn settle(u: &mut Updates) -> Vec<Note> {
        let mut notes = Vec::new();
        for _ in 0..500 {
            notes.extend(u.drain());
            let restarting = matches!(u.busy, Some(Busy::Restarting(_)));
            if u.busy.is_none() || (restarting && notes.contains(&Note::Restart)) {
                return notes;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the update job never reported: {:?}", u.busy);
    }

    fn ready(tag: &str) -> Release {
        Release {
            version: v(tag),
            ready: true,
        }
    }

    fn check(u: &mut Updates, latest: Result<Release, CheckFailed>) -> Vec<Note> {
        u.tx.send(Outcome::Checked {
            latest,
            by_hand: false,
        })
        .unwrap();
        settle(u)
    }

    #[test]
    fn a_newer_release_downloads_without_asking_and_says_it_is_ready_once() {
        let fake = Arc::new(Fake::default());
        let mut u = updates(&fake);
        assert_eq!(
            check(&mut u, Ok(ready("0.1.4"))),
            vec![],
            "up to date says nothing"
        );
        let building = Release {
            version: v("0.1.5"),
            ready: false,
        };
        assert_eq!(check(&mut u, Ok(building)), vec![]);
        assert!(
            fake.downloads.lock().unwrap().is_empty(),
            "nothing to download until its files are up"
        );
        assert_eq!(u.notice(), None);

        let notes = check(&mut u, Ok(ready("0.1.5")));
        assert_eq!(*fake.downloads.lock().unwrap(), vec![v("0.1.5")]);
        assert_eq!(u.ready, Some(v("0.1.5")));
        let [Note::Toast(toast)] = notes.as_slice() else {
            panic!("one toast: {notes:?}");
        };
        assert_eq!(toast.title, "Horde 0.1.5 is ready");
        assert_eq!(toast.action, Some(Action::App(AppCommand::Update)));
        assert_eq!(
            u.notice(),
            Some(Notice {
                text: "Horde 0.1.5 is ready".into(),
                restart: true
            })
        );
        assert_eq!(
            check(&mut u, Ok(ready("0.1.5"))),
            vec![],
            "told once, downloaded once"
        );
        assert_eq!(fake.downloads.lock().unwrap().len(), 1);
        assert_eq!(
            check(&mut u, Err("offline".into())),
            vec![],
            "a failed check is quiet"
        );
        assert_eq!(u.ready, Some(v("0.1.5")), "and keeps what it has");
        assert!(
            fake.swaps.lock().unwrap().is_empty(),
            "nothing is swapped in without a click"
        );
    }

    #[test]
    fn restart_to_update_swaps_in_the_download_when_it_is_the_latest() {
        let fake = Arc::new(Fake::default());
        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.5")));
        let mut u = updates(&fake);
        u.ready = Some(v("0.1.5"));
        assert_eq!(u.update_now(), None);
        assert_eq!(
            u.notice().map(|n| n.text),
            Some("Checking for updates…".into()),
            "it checks for a newer release first"
        );
        assert_eq!(
            u.update_now(),
            None,
            "a second click while it checks does nothing"
        );
        assert_eq!(settle(&mut u), vec![Note::Restart]);
        assert_eq!(
            u.notice().map(|n| n.text),
            Some("Restarting on 0.1.5…".into())
        );
        assert!(fake.downloads.lock().unwrap().is_empty());
        assert_eq!(*fake.swaps.lock().unwrap(), vec![v("0.1.5")]);
        assert_eq!(fake.relaunched.load(SeqCst), 1);
    }

    #[test]
    fn restart_to_update_downloads_a_release_newer_than_the_download_and_restarts_on_it() {
        let fake = Arc::new(Fake::default());
        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.6")));
        let mut u = updates(&fake);
        u.ready = Some(v("0.1.5"));
        u.update_now();
        assert_eq!(
            settle(&mut u),
            vec![Note::Restart],
            "no ready toast: it restarts"
        );
        assert_eq!(*fake.downloads.lock().unwrap(), vec![v("0.1.6")]);
        assert_eq!(
            *fake.swaps.lock().unwrap(),
            vec![v("0.1.6")],
            "one swap, onto the latest"
        );
        assert_eq!(fake.relaunched.load(SeqCst), 1);
    }

    #[test]
    fn restart_to_update_restarts_on_the_download_when_the_check_fails() {
        for latest in [
            Err(CheckFailed {
                why: "no network".into(),
                offline: true,
            }),
            Err("GitHub said 502".into()),
            Ok(Release {
                version: v("0.1.6"),
                ready: false,
            }),
        ] {
            let fake = Arc::new(Fake::default());
            *fake.latest.lock().unwrap() = Some(latest.clone());
            let mut u = updates(&fake);
            u.ready = Some(v("0.1.5"));
            u.update_now();
            assert_eq!(settle(&mut u), vec![Note::Restart], "{latest:?}");
            assert!(fake.downloads.lock().unwrap().is_empty());
            assert_eq!(*fake.swaps.lock().unwrap(), vec![v("0.1.5")]);
        }
    }

    #[test]
    fn restart_to_update_restarts_on_the_download_when_the_newer_one_fails_to_download() {
        let fake = Arc::new(Fake::default());
        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.6")));
        *fake.stage.lock().unwrap() = Some(Err("the download is damaged".into()));
        let mut u = updates(&fake);
        u.ready = Some(v("0.1.5"));
        u.update_now();
        assert_eq!(settle(&mut u), vec![Note::Restart]);
        assert_eq!(*fake.downloads.lock().unwrap(), vec![v("0.1.6")]);
        assert_eq!(*fake.swaps.lock().unwrap(), vec![v("0.1.5")]);
    }

    #[test]
    fn a_download_from_an_earlier_run_is_ready_at_startup() {
        let fake = Arc::new(Fake::default());
        *fake.staged_before.lock().unwrap() = Some(v("0.1.5"));
        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.5")));
        let mut u = updates(&fake);
        u.start(Arc::new(|| {}));
        let mut notes = Vec::new();
        for _ in 0..500 {
            notes.extend(u.drain());
            if !notes.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(100));
        notes.extend(settle(&mut u));
        assert_eq!(u.ready, Some(v("0.1.5")));
        assert_eq!(notes.len(), 1, "one ready toast: {notes:?}");
        assert!(
            fake.downloads.lock().unwrap().is_empty(),
            "the check finds it downloaded"
        );

        let fake = Arc::new(Fake::default());
        let mut u = updates(&fake);
        u.tx.send(Outcome::Staged(Ok(v("0.1.4")))).unwrap();
        assert_eq!(u.drain(), vec![]);
        assert_eq!(u.ready, None);
    }

    #[test]
    fn restart_to_update_with_nothing_ready_checks_downloads_and_restarts() {
        let fake = Arc::new(Fake::default());
        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.4")));
        let mut u = updates(&fake);
        u.update_now();
        let notes = settle(&mut u);
        assert!(
            matches!(notes.as_slice(), [Note::Toast(t)] if t.title == "Up to date"),
            "{notes:?}"
        );

        *fake.latest.lock().unwrap() = Some(Err("can't reach GitHub".into()));
        u.update_now();
        let notes = settle(&mut u);
        assert!(
            matches!(notes.as_slice(), [Note::Toast(t)] if t.level == Level::Error && t.body == "can't reach GitHub"),
            "{notes:?}"
        );

        *fake.latest.lock().unwrap() = Some(Ok(ready("0.1.6")));
        u.update_now();
        assert_eq!(
            settle(&mut u),
            vec![Note::Restart],
            "no ready toast: it restarts"
        );
        assert_eq!(*fake.downloads.lock().unwrap(), vec![v("0.1.6")]);
        assert_eq!(*fake.swaps.lock().unwrap(), vec![v("0.1.6")]);
    }

    #[test]
    fn a_click_during_the_download_restarts_once_it_is_ready() {
        let fake = Arc::new(Fake::default());
        let mut u = updates(&fake);
        u.busy = Some(Busy::Downloading(v("0.1.5")));
        assert_eq!(u.notice(), None, "a background download shows nothing");
        u.update_now();
        assert_eq!(
            u.notice().map(|n| n.text),
            Some("Downloading 0.1.5…".into())
        );
        u.tx.send(Outcome::Staged(Ok(v("0.1.5")))).unwrap();
        assert_eq!(settle(&mut u), vec![Note::Restart]);
        assert_eq!(*fake.swaps.lock().unwrap(), vec![v("0.1.5")]);
    }

    #[test]
    fn a_failed_download_is_an_error_toast_and_nothing_restarts() {
        let fake = Arc::new(Fake::default());
        *fake.stage.lock().unwrap() = Some(Err("the download is damaged".into()));
        let mut u = updates(&fake);
        let notes = check(&mut u, Ok(ready("0.1.5")));
        assert_eq!(
            notes,
            vec![Note::Toast(Toast::new(
                Level::Error,
                "Can't download the update",
                "the download is damaged"
            ))]
        );
        assert_eq!(
            (u.busy.clone(), u.ready.clone()),
            (None, None),
            "the next check tries again"
        );
        assert!(fake.swaps.lock().unwrap().is_empty());
        assert_eq!(fake.relaunched.load(SeqCst), 0);
    }

    fn elapsed(mono_s: u64, wall_s: u64) -> Elapsed {
        Elapsed {
            mono: Duration::from_secs(mono_s),
            wall: Duration::from_secs(wall_s),
        }
    }

    #[test]
    fn the_checks_run_every_hour_by_default() {
        let u = Updates::default();
        assert_eq!(u.every(), Duration::from_secs(60 * 60));
        u.check_every(Duration::from_secs(5 * 60));
        assert_eq!(u.every(), Duration::from_secs(5 * 60), "read live");
    }

    #[test]
    fn a_check_is_due_when_its_interval_is_up_by_either_clock() {
        let hour = Duration::from_secs(60 * 60);
        let look = elapsed(30, 30);
        assert!(!due(hour, elapsed(59 * 60, 59 * 60), look, false));
        assert!(due(hour, elapsed(60 * 60, 60 * 60), look, false));
        assert!(due(hour, elapsed(60 * 60, 0), look, false));
        let quarter = Duration::from_secs(15 * 60);
        assert!(!due(hour, elapsed(20 * 60, 20 * 60), look, false));
        assert!(due(quarter, elapsed(20 * 60, 20 * 60), look, false));
    }

    #[test]
    fn a_check_is_due_after_a_sleep_or_while_there_is_no_network() {
        let hour = Duration::from_secs(60 * 60);
        let since_check = elapsed(10 * 60, 10 * 60);
        assert!(due(hour, since_check, elapsed(30, 30 + 10 * 60), false));
        assert!(!due(hour, since_check, elapsed(30, 30 + 59), false));
        assert!(due(hour, since_check, elapsed(30, 30), true));
    }

    #[test]
    fn a_request_that_never_left_the_machine_is_offline() {
        let dir = std::env::temp_dir().join(format!("horde-offline-{}", std::process::id()));
        let refused =
            Release::read("http://127.0.0.1:1/latest", &dir, Path::new("curl"), None).unwrap_err();
        assert!(refused.offline, "{refused:?}");
        assert!(
            refused.why.contains("http://127.0.0.1:1/latest"),
            "{refused:?}"
        );
        let missing = dir.join("no-such-release.json");
        let failed = Release::read(
            &format!("file://{}", missing.display()),
            &dir,
            Path::new("curl"),
            None,
        )
        .unwrap_err();
        assert!(!failed.offline, "{failed:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("horde-update-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn fake_curl(dir: &Path, refuse: bool) -> PathBuf {
        let refused = if refuse {
            r#"[ -s "$d/stdin" ] && { echo 'curl: (22) The requested URL returned error: 401' >&2; exit 22; }"#
        } else {
            ""
        };
        script(
            dir,
            "curl",
            &format!(
                r#"d=$(dirname "$0"); printf '%s\n' "$@" >>"$d/args"; echo -- >>"$d/args"; cat >"$d/stdin"
{refused}
echo '{{"tag_name": "v9.9.9", "assets": []}}'"#
            ),
        )
    }

    #[test]
    fn the_check_sends_the_github_clis_token_on_stdin_never_in_arguments() {
        let dir = scratch("token");
        let gh = script(
            &dir,
            "gh",
            r#"[ "$*" = "auth token --hostname github.com" ] && echo gho_secret123"#,
        );
        let token = github_token(&gh, GH_TIMEOUT);
        assert_eq!(token.as_deref(), Some("gho_secret123"));
        let curl = fake_curl(&dir, false);
        let release = Release::read(RELEASE_URL, &dir, &curl, token.as_deref()).unwrap();
        assert_eq!(release.version, v("9.9.9"));
        assert_eq!(
            std::fs::read_to_string(dir.join("stdin")).unwrap(),
            "Authorization: Bearer gho_secret123\n"
        );
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("-H\n@-\n"), "{args}");
        assert!(
            !args.contains("gho_secret123"),
            "the token is in curl's arguments: {args}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_token_from_gh_the_check_goes_unauthenticated() {
        let dir = scratch("no-token");
        let long = Duration::from_secs(20);
        let logged_out = script(
            &dir,
            "gh-logged-out",
            "echo 'no oauth token found for github.com' >&2; exit 1",
        );
        assert_eq!(github_token(&logged_out, long), None);
        assert_eq!(github_token(&dir.join("no-gh"), long), None);
        let garbled = script(&dir, "gh-garbled", "printf 'gho_a\\nX-Other: b\\n'");
        assert_eq!(github_token(&garbled, long), None);
        let empty = script(&dir, "gh-empty", "true");
        assert_eq!(github_token(&empty, long), None);
        let hangs = script(&dir, "gh-hangs", "exec sleep 30");
        let started = Instant::now();
        assert_eq!(github_token(&hangs, Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(10));

        let curl = fake_curl(&dir, false);
        let release = Release::read(RELEASE_URL, &dir, &curl, None).unwrap();
        assert_eq!(release.version, v("9.9.9"));
        assert_eq!(std::fs::read_to_string(dir.join("stdin")).unwrap(), "");
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(
            !args.contains("@-") && !args.contains("Authorization"),
            "{args}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_token_github_refuses_is_dropped_for_an_unauthenticated_request() {
        let dir = scratch("refused");
        let curl = fake_curl(&dir, true);
        let release = Release::read(RELEASE_URL, &dir, &curl, Some("gho_revoked")).unwrap();
        assert_eq!(release.version, v("9.9.9"));
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert_eq!(args.matches("--\n").count(), 2, "two requests: {args}");
        assert_eq!(std::fs::read_to_string(dir.join("stdin")).unwrap(), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_githubs_api_gets_the_token() {
        assert!(takes_token(RELEASE_URL));
        assert!(!takes_token("http://127.0.0.1:8080/latest"));
        assert!(!takes_token("file:///tmp/latest.json"));
        assert!(!takes_token("https://api.github.com.example.com/latest"));
    }

    #[test]
    fn without_a_source_restart_to_update_says_why() {
        let mut u = Updates::new(None, "/x/horde isn't in an installed Horde.app");
        let toast = u.update_now().expect("a toast");
        assert_eq!(toast.title, "Can't update");
        assert!(toast.body.contains("isn't in an installed"));
    }
}
