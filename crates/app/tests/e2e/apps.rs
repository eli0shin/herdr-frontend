use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::isolated::Core;

const READY: Duration = Duration::from_secs(45);
const CLI: Duration = Duration::from_secs(20);
const SWEEP: Duration = Duration::from_secs(5);
const DEAD_SPACE_SWEEP_EVERY: &str = "2";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Frontend,
    HerdrApp,
}

impl Which {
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

#[derive(Clone)]
pub struct Programs {
    pub frontend: PathBuf,
    pub herdr_app: Option<(PathBuf, PathBuf)>,
}

pub struct App {
    pub which: Which,
    program: PathBuf,
    home: PathBuf,
    log: PathBuf,
    child: Option<Child>,
}

impl App {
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
                cmd.env("HERDR_APP_HOME", &self.home)
                    .env("HERDR_RELEASES_URL", "http://127.0.0.1:9")
                    .env("HERDR_TELEMETRY_URL", "http://127.0.0.1:9")
                    .env("HERDR_APP_NO_SOUND", "1");
            }
        }
        cmd
    }

    #[allow(dead_code)]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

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

    pub fn tree(&self) -> Result<Value, String> {
        self.probe(&json!({"tree": true}))
    }

    #[allow(dead_code)]
    pub fn settle(&self, max: Duration) -> bool {
        self.settle_until(max, Rest::QUIET, |_| true)
    }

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

    pub fn restart(&mut self, core: &Core) -> Result<(), String> {
        self.quit(core);
        self.child = Some(self.spawn(core)?);
        Ok(())
    }

    pub fn launch_from_exec(&mut self, core: &Core) -> Result<String, String> {
        self.quit(core);
        let dir = core.scratch.join("exec");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let (vars, go) = (dir.join("vars"), dir.join("go"));
        let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', r"'\''"));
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

#[derive(Clone, Copy)]
pub struct Rest {
    pub first: Duration,
    pub quiet: Duration,
    pub poll: Duration,
}

impl Rest {
    pub const STEP: Rest = Rest {
        first: Duration::ZERO,
        quiet: Duration::from_millis(200),
        poll: Duration::from_millis(50),
    };
    pub const QUIET: Rest = Rest {
        first: Duration::from_millis(250),
        quiet: Duration::from_millis(500),
        poll: Duration::from_millis(100),
    };
}

fn at_rest(tree: &Value) -> Vec<Value> {
    tree["elements"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|e| !e["path"].as_str().is_some_and(spinner_frame))
        .cloned()
        .collect()
}

fn spinner_frame(path: &str) -> bool {
    let last = path.rsplit('/').next().unwrap_or(path);
    ["arc-", "frame-"].iter().any(|prefix| {
        last.strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn wayland_display() -> Option<PathBuf> {
    let display = PathBuf::from(std::env::var_os("WAYLAND_DISPLAY")?);
    if display.is_absolute() {
        return None;
    }
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(display))
}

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

fn json_of(program: &str, args: &[&str]) -> Option<Value> {
    let out = Command::new(program).args(args).output().ok()?;
    out.status
        .success()
        .then(|| serde_json::from_slice(&out.stdout).ok())
        .flatten()
}

fn sway_tree() -> Option<Value> {
    json_of("swaymsg", &["-t", "get_tree"])
}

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
        } else if (kind.is_file() || kind.is_symlink())
            && std::fs::metadata(&src).is_ok_and(|m| m.is_file())
        {
            std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}
