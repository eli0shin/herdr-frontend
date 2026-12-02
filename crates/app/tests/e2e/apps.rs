//! The two apps the harness runs, each in a real window on an isolated core with an isolated
//! home: herdr-frontend (the debug build, `HORDE_E2E=1`) and Herdr app (`herdr-app`, its
//! home a copy of Eli's config). Both are driven through their own CLI (`ls`, `status`, `do`);
//! herdr-frontend also takes keys, and reports its tree and window number, over its control
//! socket (`herdr_frontend::e2e`). Nothing here sends OS-level input.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::isolated::Core;

/// How long an app has to open its window and list the seeded spaces.
const READY: Duration = Duration::from_secs(45);
/// How long a CLI call may take.
const CLI: Duration = Duration::from_secs(20);
/// How long the app must keep running once the `hc exec` that opened it ended
/// ([`App::launch_from_exec`]): herdr-core's sweep hangs up, terminates, then kills, in 3 s at most.
const SWEEP: Duration = Duration::from_secs(5);
/// Seconds between herdr-frontend's dead-space sweeps (`herdr_frontend::e2e::SWEEP_VAR`): a
/// deleted folder's space closes 2 to 4 s after, where a person's window takes 30 to 60 s.
const DEAD_SPACE_SWEEP_EVERY: &str = "2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Frontend,
    HerdrApp,
}

impl Which {
    /// The name in file names and the report.
    pub fn slug(self) -> &'static str {
        match self {
            Which::Frontend => "frontend",
            Which::HerdrApp => "herdr-app",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Which::Frontend => "Horde",
            Which::HerdrApp => "Herdr app",
        }
    }
}

/// Where each app comes from.
#[derive(Clone)]
pub struct Programs {
    pub frontend: PathBuf,
    /// `herdr-app` and the config folder its home copies, when both are there.
    pub herdr_app: Option<(PathBuf, PathBuf)>,
}

/// One app's window, running on a core.
pub struct App {
    pub which: Which,
    program: PathBuf,
    home: PathBuf,
    log: PathBuf,
    /// The window's process, while it runs.
    child: Option<Child>,
}

impl App {
    /// Makes the app's home under the core's scratch folder and opens its window.
    pub fn launch(
        which: Which,
        programs: &Programs,
        core: &Core,
        log: &Path,
    ) -> Result<App, String> {
        let (program, home) = match which {
            Which::Frontend => {
                let home = core.scratch.join("frontend");
                std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
                (programs.frontend.clone(), home)
            }
            Which::HerdrApp => {
                let (program, config) = programs
                    .herdr_app
                    .clone()
                    .ok_or("no herdr-app or no config to copy")?;
                let home = core.scratch.join("herdr-app");
                copy_config(&config, &home)?;
                (program, home)
            }
        };
        let mut app = App {
            which,
            program,
            home,
            log: log.to_owned(),
            child: None,
        };
        app.child = Some(app.spawn(core)?);
        Ok(app)
    }

    fn spawn(&self, core: &Core) -> Result<Child, String> {
        self.spawn_with(core, &[])
    }

    /// [`App::spawn`] with these variables set too.
    fn spawn_with(&self, core: &Core, vars: &[(String, String)]) -> Result<Child, String> {
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .map_err(|e| format!("{}: {e}", self.log.display()))?;
        let mut cmd = self.command(core);
        cmd.envs(vars.iter().map(|(k, v)| (k, v)));
        cmd.stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log);
        cmd.spawn()
            .map_err(|e| format!("starting {}: {e}", self.program.display()))
    }

    /// The app's program with its home and the core's environment.
    fn command(&self, core: &Core) -> Command {
        let mut cmd = Command::new(&self.program);
        core.apply(&mut cmd);
        match self.which {
            Which::Frontend => {
                cmd.env(herdr_frontend::control::HOME_VAR, &self.home)
                    .env(herdr_frontend::e2e::VAR, "1")
                    .env(herdr_frontend::e2e::SWEEP_VAR, DEAD_SPACE_SWEEP_EVERY);
                if let Some(display) = wayland_display() {
                    cmd.env("WAYLAND_DISPLAY", display);
                }
            }
            Which::HerdrApp => {
                // No update checks or telemetry from the copy: both go to a closed port.
                cmd.env("HERDR_APP_HOME", &self.home)
                    .env("HERDR_RELEASES_URL", "http://127.0.0.1:9")
                    .env("HERDR_TELEMETRY_URL", "http://127.0.0.1:9")
                    .env("HERDR_APP_NO_SOUND", "1");
            }
        }
        cmd
    }

    /// The window's process id, while it runs (for `just latency --idle`; no scenario reads it).
    #[allow(dead_code)]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// Runs `<app> <args>` against this window: its exit code and the JSON it printed.
    pub fn cli(&self, core: &Core, args: &[&str]) -> Result<(i32, Value), String> {
        let mut child = self
            .command(core)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let deadline = Instant::now() + CLI;
        while child.try_wait().map_err(|e| e.to_string())?.is_none() {
            if Instant::now() > deadline {
                let _ = child.kill();
                return Err(format!("{} {args:?} hangs", self.which.title()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let code = out.status.code().unwrap_or(-1);
        let json = serde_json::from_slice(&out.stdout).unwrap_or_else(|_| {
            json!({ "stdout": String::from_utf8_lossy(&out.stdout),
                    "stderr": String::from_utf8_lossy(&out.stderr).trim() })
        });
        Ok((code, json))
    }

    /// Waits for the window to list exactly the seeded `spaces`. Anything else means it isn't on
    /// the isolated core, and the app is stopped before it does anything. With no `spaces` (a
    /// restart mid-scenario, after steps made or closed some), any listing will do.
    pub fn wait_ready(&mut self, core: &Core, spaces: Option<&[String]>) -> Result<(), String> {
        let deadline = Instant::now() + READY;
        let title = self.which.title();
        loop {
            if let Some(status) = self.exited()? {
                return Err(format!(
                    "{title} exited ({status}); see {}",
                    self.log.display()
                ));
            }
            let waiting = match self.cli(core, &["ls"]) {
                Ok((0, listed)) => {
                    let ids: Vec<&str> = listed["spaces"]
                        .as_array()
                        .map(|s| s.iter().filter_map(|s| s["id"].as_str()).collect())
                        .unwrap_or_default();
                    let listed_all = match spaces {
                        Some(spaces) => {
                            if ids.iter().any(|id| !spaces.iter().any(|s| s == id)) {
                                self.kill();
                                return Err(format!(
                                    "{title} lists spaces the seed didn't make ({ids:?}): \
                                     not the isolated core; stopped"
                                ));
                            }
                            ids.len() == spaces.len()
                        }
                        None => true,
                    };
                    match self.window_ready(core) {
                        Ok(()) if listed_all => return Ok(()),
                        Ok(()) => format!("ls lists {ids:?}"),
                        Err(e) => e,
                    }
                }
                Ok((code, reply)) => format!("ls exited {code}: {reply}"),
                Err(e) => format!("ls: {e}"),
            };
            if Instant::now() > deadline {
                return Err(format!(
                    "{title} never showed the seeded spaces (last: {waiting}); see {}",
                    self.log.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// herdr-frontend: `status` answers on its socket, its window has drawn a frame and, on
    /// macOS, has a window number for `screencapture`; under sway it is mapped with
    /// herdr-frontend's app id. Herdr app answering `ls` is enough. Else what it still waits for.
    fn window_ready(&self, core: &Core) -> Result<(), String> {
        if self.which == Which::HerdrApp {
            return Ok(());
        }
        match self.cli(core, &["status"])? {
            (0, _) => {}
            (code, reply) => return Err(format!("status exited {code}: {reply}")),
        }
        if cfg!(target_os = "macos") {
            let window = self.probe(&json!({"window": true}))?;
            if window["window"].as_u64().is_none() {
                return Err(format!("no window number: {window}"));
            }
        } else if std::env::var_os("SWAYSOCK").is_some() {
            let pid = self.child.as_ref().map(Child::id).ok_or("not running")?;
            let window = sway_tree()
                .and_then(|tree| sway_window(&tree, pid))
                .ok_or("sway has no window of the app's process")?;
            if window["app_id"] != herdr_frontend::APP_ID {
                return Err(format!(
                    "its sway window's app id is {}, not {}",
                    window["app_id"],
                    herdr_frontend::APP_ID
                ));
            }
        }
        self.tree().map(drop).map_err(|e| format!("tree: {e}"))
    }

    /// One harness request on herdr-frontend's control socket (`herdr_frontend::e2e`).
    pub fn probe(&self, request: &Value) -> Result<Value, String> {
        let socket = self.home.join(herdr_frontend::control::SOCKET);
        let mut stream =
            UnixStream::connect(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|e| e.to_string())?;
        stream
            .write_all(format!("{request}\n").as_bytes())
            .map_err(|e| e.to_string())?;
        let mut line = String::new();
        BufReader::new(&stream)
            .read_line(&mut line)
            .map_err(|e| e.to_string())?;
        let reply: Value = serde_json::from_str(&line).map_err(|e| format!("{e}: {line:?}"))?;
        match reply.get("error") {
            Some(error) => Err(error.as_str().unwrap_or("error").to_owned()),
            None => Ok(reply),
        }
    }

    /// herdr-frontend's tree of its last drawn frame.
    pub fn tree(&self) -> Result<Value, String> {
        self.probe(&json!({"tree": true}))
    }

    /// Waits for the window to come to rest, as `just latency` does before it measures: the
    /// tree of herdr-frontend's drawn frames the same for half a second (up to `max`), leaving
    /// out the working spinners' frames ([`at_rest`]); Herdr app gets `max`. True when it came
    /// to rest.
    #[allow(dead_code)]
    pub fn settle(&self, max: Duration) -> bool {
        self.settle_until(max, Rest::QUIET, |_| true)
    }

    /// Waits for herdr-frontend's window to come to rest as `rest` says, and for its drawn tree
    /// to meet `wanted` (a step's `expect`), up to `max`; Herdr app gets `max`. While the tree
    /// doesn't meet `wanted` it keeps waiting, so a step whose effect lands late (output from
    /// the core, a redraw) is captured once it has. True when the window was at rest at the end.
    pub fn settle_until(&self, max: Duration, rest: Rest, wanted: impl Fn(&Value) -> bool) -> bool {
        if self.which == Which::HerdrApp {
            std::thread::sleep(max);
            return true;
        }
        let start = Instant::now();
        let mut last: Option<Vec<Value>> = None;
        let mut since = Instant::now();
        let mut met = false;
        std::thread::sleep(rest.first);
        while start.elapsed() < max.max(Duration::from_secs(1)) {
            let tree = self.tree().ok();
            let elements = tree.as_ref().map(at_rest);
            if elements.is_some() && elements == last {
                if met && since.elapsed() >= rest.quiet {
                    return true;
                }
            } else {
                met = tree.as_ref().is_some_and(&wanted);
                last = elements;
                since = Instant::now();
            }
            std::thread::sleep(rest.poll);
        }
        last.is_some() && since.elapsed() >= rest.quiet
    }

    /// Saves the whole window as a PNG: `screencapture -l <window>` for herdr-frontend on macOS
    /// and `grim` of its window on Wayland (`screenshot_wayland`), the app's own `herdr-app shot`
    /// for Herdr app.
    pub fn capture(&self, core: &Core, png: &Path) -> Result<(), String> {
        match self.which {
            Which::Frontend if cfg!(target_os = "macos") => {
                let window = self.probe(&json!({"window": true}))?["window"]
                    .as_u64()
                    .ok_or("the window has no number")?;
                let out = Command::new("/usr/sbin/screencapture")
                    .args(["-x", "-o", "-l", &window.to_string()])
                    .arg(png)
                    .output()
                    .map_err(|e| format!("screencapture: {e}"))?;
                if !out.status.success() || !png.exists() {
                    return Err(format!(
                        "screencapture failed: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    ));
                }
            }
            Which::Frontend => {
                let pid = self.child.as_ref().map(Child::id).ok_or("not running")?;
                screenshot_wayland(pid, png)?;
            }
            Which::HerdrApp => {
                let png = png.display().to_string();
                let (code, reply) = self.cli(core, &["shot", &png])?;
                if code != 0 || !Path::new(&png).exists() {
                    return Err(format!("herdr-app shot failed: {reply}"));
                }
            }
        }
        Ok(())
    }

    /// Quits the window. herdr-frontend is sent SIGTERM (it saves as it goes); Herdr app is
    /// asked to quit. Either is killed if it hasn't gone in 5 s.
    pub fn quit(&mut self, core: &Core) {
        match self.which {
            Which::Frontend => {
                if let Some(child) = &self.child {
                    let _ = Command::new("/bin/kill")
                        .arg(child.id().to_string())
                        .status();
                }
            }
            Which::HerdrApp => {
                let _ = self.cli(core, &["do", "app.quit"]);
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(self.exited(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        self.kill();
    }

    /// Quits and opens the window again on the same home and core.
    pub fn restart(&mut self, core: &Core) -> Result<(), String> {
        self.quit(core);
        self.child = Some(self.spawn(core)?);
        Ok(())
    }

    /// Quits the window and opens it again as `open Horde.app` does from inside an `hc exec` or
    /// a pane: a process outside the exec's process tree, with the exec's environment, its
    /// `HC_*` variables included (LaunchServices hands the caller's environment to the app).
    /// Once the window is ready the exec ends, and herdr-core ends every process that still
    /// carries the exec's `HC_SCOPE` (`core:crates/herdr-core/src/sweep.rs`). The window must
    /// keep running after that. Returns what was done.
    pub fn launch_from_exec(&mut self, core: &Core) -> Result<String, String> {
        self.quit(core);
        let dir = core.scratch.join("exec");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (vars, go) = (dir.join("vars"), dir.join("go"));
        let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', r"'\''"));
        // Writes its `HC_*` variables, then runs until the harness makes `go`.
        let script = format!(
            "env | grep '^HC_' > {vars}.tmp && mv {vars}.tmp {vars}; \
             while [ ! -e {go} ]; do sleep 0.1; done",
            vars = quote(&vars),
            go = quote(&go),
        );
        let mut exec = core
            .hc_command(&["exec", "--timeout", "300", "/bin/sh", "-c", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("hc exec: {e}"))?;
        let launched = self.launch_in_exec(core, &mut exec, &vars);
        // Whatever happened, the exec ends here, and the window must outlive that.
        let _ = std::fs::write(&go, "");
        let deadline = Instant::now() + Duration::from_secs(30);
        while matches!(exec.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = exec.kill();
        let ended = exec.wait_with_output().map_err(|e| e.to_string())?;
        let names = launched?;
        if !ended.status.success() {
            return Err(format!(
                "hc exec exited {}: {}",
                ended.status,
                String::from_utf8_lossy(&ended.stderr).trim()
            ));
        }
        let deadline = Instant::now() + SWEEP;
        while Instant::now() < deadline {
            if let Some(status) = self.exited()? {
                return Err(format!(
                    "{} exited ({status}) when the hc exec that opened it ended; see {}",
                    self.which.title(),
                    self.log.display()
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(format!(
            "opened from an hc exec with its {names}; the exec ended and {} kept running",
            self.which.title()
        ))
    }

    /// Opens the window with the `HC_*` variables `exec` wrote to `vars`, and waits for it to be
    /// ready. Returns the variables' names.
    fn launch_in_exec(
        &mut self,
        core: &Core,
        exec: &mut Child,
        vars: &Path,
    ) -> Result<String, String> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !vars.exists() {
            if let Some(status) = exec.try_wait().map_err(|e| e.to_string())? {
                return Err(format!("hc exec exited ({status}) before it started"));
            }
            if Instant::now() > deadline {
                return Err("hc exec never started its program".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = std::fs::read_to_string(vars).map_err(|e| format!("{}: {e}", vars.display()))?;
        let vars: Vec<(String, String)> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        if !vars.iter().any(|(k, _)| k == "HC_SCOPE") {
            return Err(format!(
                "the exec's environment has no HC_SCOPE ({text:?}): this core ends nothing by it"
            ));
        }
        self.child = Some(self.spawn_with(core, &vars)?);
        self.wait_ready(core, None)?;
        if let Some(status) = exec.try_wait().map_err(|e| e.to_string())? {
            return Err(format!(
                "hc exec exited ({status}) before the window was ready"
            ));
        }
        let names: Vec<&str> = vars.iter().map(|(k, _)| k.as_str()).collect();
        Ok(names.join(", "))
    }

    /// Whether the window is still open: an error saying how it ended, once it has.
    pub fn running(&mut self) -> Result<(), String> {
        match self.exited()? {
            None => Ok(()),
            Some(status) => Err(format!(
                "{} exited ({status}); see {}",
                self.which.title(),
                self.log.display()
            )),
        }
    }

    /// How the window's process ended, once it has; `None` while it runs.
    fn exited(&mut self) -> Result<Option<std::process::ExitStatus>, String> {
        match &mut self.child {
            Some(child) => child.try_wait().map_err(|e| e.to_string()),
            None => Err("not running".into()),
        }
    }

    fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.kill();
    }
}

/// When a window counts as at rest ([`App::settle_until`]).
#[derive(Clone, Copy)]
pub struct Rest {
    /// Before the first look at the tree.
    pub first: Duration,
    /// How long the tree must stay the same.
    pub quiet: Duration,
    /// Between looks.
    pub poll: Duration,
}

impl Rest {
    /// A scenario step's capture: the tree the same for 200 ms, looked at every 50 ms, from the
    /// start. A step's `expect` covers what lands later ([`App::settle_until`]).
    pub const STEP: Rest = Rest {
        first: Duration::ZERO,
        quiet: Duration::from_millis(200),
        poll: Duration::from_millis(50),
    };
    /// Half a second without a change, for `just latency` to measure from.
    pub const QUIET: Rest = Rest {
        first: Duration::from_millis(250),
        quiet: Duration::from_millis(500),
        poll: Duration::from_millis(100),
    };
}

/// The elements of a drawn `tree` that settle compares: all but the working spinners' frames.
/// A ring Rune draws (the sidebar's, the pickers', the tab bar's) is arc elements keyed `arc-N`:
/// always off macOS, and on macOS while a popup, copy mode or the peek is open
/// (`State::spinners_native`; otherwise it is a native layer, not in the tree). The peek bar's
/// braille glyph is frames keyed `frame-N` (`view::spinner`). Their opacity changes every frame
/// while an agent works, and the spinner is the one motion allowed, so they never come to rest.
fn at_rest(tree: &Value) -> Vec<Value> {
    tree["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| !e["path"].as_str().is_some_and(spinner_frame))
        .cloned()
        .collect()
}

/// Whether `path` is a spinner's frame: its last part is `arc-<n>` or `frame-<n>`.
fn spinner_frame(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or(path);
    ["arc-", "frame-"].iter().any(|prefix| {
        last.strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The compositor's socket as an absolute path, when `WAYLAND_DISPLAY` names one relative to
/// `XDG_RUNTIME_DIR`: the isolated core gives the app a scratch `XDG_RUNTIME_DIR`
/// (`Core::apply`), where the compositor's socket isn't.
fn wayland_display() -> Option<PathBuf> {
    let display = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY")?);
    if display.is_absolute() {
        return None;
    }
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(display))
}

/// Saves the window of process `pid` as a PNG with `grim`, on a compositor with
/// wlr-screencopy. Its place comes from the compositor: `swaymsg -t get_tree` under sway (the
/// CI's headless one, `scripts/headless-wayland`) or `hyprctl clients -j` under Hyprland;
/// anywhere else `grim` saves the whole screen.
fn screenshot_wayland(pid: u32, png: &Path) -> Result<(), String> {
    let place = if std::env::var_os("SWAYSOCK").is_some() {
        sway_tree()
            .and_then(|tree| sway_window(&tree, pid))
            .map(|w| {
                let r = &w["rect"];
                (
                    r["x"].clone(),
                    r["y"].clone(),
                    r["width"].clone(),
                    r["height"].clone(),
                )
            })
    } else if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        json_of("hyprctl", &["clients", "-j"]).and_then(|clients| {
            let c = clients
                .as_array()?
                .iter()
                .find(|c| c["pid"].as_u64() == Some(u64::from(pid)))?;
            Some((
                c["at"][0].clone(),
                c["at"][1].clone(),
                c["size"][0].clone(),
                c["size"][1].clone(),
            ))
        })
    } else {
        None
    };
    let mut grim = Command::new("grim");
    if let Some((x, y, w, h)) = place {
        grim.args(["-g", &format!("{x},{y} {w}x{h}")]);
    }
    let out = grim.arg(png).output().map_err(|e| format!("grim: {e}"))?;
    if !out.status.success() || !png.exists() {
        return Err(format!(
            "grim failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

/// What `program args` printed, as JSON, when it succeeded.
fn json_of(program: &str, args: &[&str]) -> Option<Value> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| serde_json::from_slice(&out.stdout).ok())
        .flatten()
}

/// sway's tree of outputs, workspaces and windows (`swaymsg -t get_tree`).
fn sway_tree() -> Option<Value> {
    json_of("swaymsg", &["-t", "get_tree"])
}

/// The node of the sway window whose process is `pid`: its `app_id`, its `rect`.
fn sway_window(node: &Value, pid: u32) -> Option<Value> {
    if node["pid"].as_u64() == Some(u64::from(pid)) {
        return Some(node.clone());
    }
    ["nodes", "floating_nodes"]
        .iter()
        .filter_map(|k| node[*k].as_array())
        .flatten()
        .find_map(|n| sway_window(n, pid))
}

/// Copies Eli's Herdr app config into `home`, minus what belongs to his running window (its
/// socket, its view, its window place and its seen marks) and what his use of it left behind:
/// the mods' stores (`data/`: the Agents list's times, the palette's recent commands) and the
/// shared state, which starts from his tracked `shared.defaults.json` (so his hidden machines
/// and space colors stay out). Both apps then start from their defaults. The window opens at
/// 1200 × 800, as herdr-frontend's does. The source is only read.
fn copy_config(config: &Path, home: &Path) -> Result<(), String> {
    const SKIP: [&str; 7] = [
        "herdr-app.sock",
        "view.json",
        "window.json",
        "seen.json",
        "data",
        "shared.json",
        "shared.defaults.json",
    ];
    copy_dir(config, home, &SKIP)?;
    let defaults = config.join("shared.defaults.json");
    if defaults.is_file() {
        std::fs::copy(&defaults, home.join("shared.json"))
            .map_err(|e| format!("{}: {e}", defaults.display()))?;
        std::fs::copy(&defaults, home.join("shared.defaults.json"))
            .map_err(|e| format!("{}: {e}", defaults.display()))?;
    }
    let window = json!({"state": "windowed", "bounds": [120.0, 60.0, 1200.0, 800.0]});
    std::fs::write(home.join("window.json"), window.to_string()).map_err(|e| e.to_string())
}

fn copy_dir(from: &Path, to: &Path, skip: &[&str]) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    for entry in std::fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if skip.iter().any(|s| name == *s) {
            continue;
        }
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let (src, dst) = (entry.path(), to.join(&name));
        if kind.is_dir() {
            copy_dir(&src, &dst, &[])?;
        } else if kind.is_file() || kind.is_symlink() {
            // Follows links, so the copy never points back into the source.
            if std::fs::metadata(&src).is_ok_and(|m| m.is_file()) {
                std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
            }
        }
    }
    Ok(())
}
