// Portions of this file are ported from Herdr app (https://github.com/herdrdev/herdr-app at
// v0.1.18, 9a9ae13d998e6ed74c76e8eb13bdeb2e1420f50c), licensed under the Apache License 2.0
// (assets/programs/LICENSE-herdr-app.txt), and were modified for herdr-frontend. See
// THIRD-PARTY-NOTICES.md.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use model::{Call, CallId, Effect, Effects, Model};
use serde_json::{Map, Value, json};

pub const HOME_VAR: &str = "HORDE_HOME";
pub const SOCKET: &str = "horde.sock";
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);
const CLIENT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

pub const SUBCOMMANDS: [&str; 4] = ["ls", "do", "status", "commands"];

const USAGE: &str = "usage: horde ls | horde commands | horde status | horde do <command> \
                     [--arg value ... | json]";

pub fn config_home() -> PathBuf {
    xdg_home("XDG_CONFIG_HOME", ".config")
}

pub fn state_home() -> PathBuf {
    xdg_home("XDG_STATE_HOME", ".local/state")
}

fn xdg_home(xdg: &str, fallback: &str) -> PathBuf {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(home) = var(HOME_VAR) {
        return PathBuf::from(home);
    }
    var(xdg)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(var("HOME").unwrap_or_default()).join(fallback))
        .join("horde")
}

pub fn socket_path() -> PathBuf {
    state_home().join(SOCKET)
}

pub fn socket_paths() -> Vec<PathBuf> {
    let state = socket_path();
    let old = config_home().join(SOCKET);
    if old == state {
        vec![state]
    } else {
        vec![state, old]
    }
}

fn connect(sockets: &[PathBuf]) -> Result<UnixStream, (&Path, io::Error)> {
    let mut first = None;
    for socket in sockets {
        match UnixStream::connect(socket) {
            Ok(stream) => return Ok(stream),
            Err(e) => {
                first.get_or_insert((socket.as_path(), e));
            }
        }
    }
    Err(first.unwrap_or_else(|| {
        (
            Path::new(""),
            io::Error::new(io::ErrorKind::NotFound, "no socket to try"),
        )
    }))
}

struct Request {
    cmd: Value,
    reply: mpsc::Sender<Value>,
}

pub struct Probe {
    pub cmd: Value,
    reply: mpsc::Sender<Value>,
}

impl Probe {
    pub fn answer(self, reply: Value) {
        let _ = self.reply.send(reply);
    }
}

pub struct Control {
    path: PathBuf,
    requests: mpsc::Receiver<Request>,
    waiting: BTreeMap<CallId, mpsc::Sender<Value>>,
    next: u64,
    stop: Arc<AtomicBool>,
    probes: Option<Vec<Probe>>,
    raise: bool,
    restart: bool,
}

impl Control {
    pub fn listen(
        path: impl Into<PathBuf>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> io::Result<Control> {
        let path = path.into();
        if UnixStream::connect(&path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("another Horde window serves {}", path.display()),
            ));
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        match std::fs::remove_file(&path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        let listener = herdr_client::process::without_children(|| UnixListener::bind(&path))?;
        let (tx, requests) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let stopping = stop.clone();
        std::thread::Builder::new()
            .name("horde-control".into())
            .spawn(move || {
                loop {
                    let stream = herdr_client::process::accept(&listener);
                    if stopping.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let (tx, wake) = (tx.clone(), wake.clone());
                    std::thread::spawn(move || serve(stream, &tx, &*wake));
                }
            })?;
        Ok(Control {
            path,
            requests,
            waiting: BTreeMap::new(),
            next: 0,
            stop,
            probes: None,
            raise: false,
            restart: false,
        })
    }

    pub fn with_probes(mut self) -> Control {
        self.probes = Some(Vec::new());
        self
    }

    pub fn take_probes(&mut self) -> Vec<Probe> {
        self.probes.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn take_raise(&mut self) -> bool {
        std::mem::take(&mut self.raise)
    }

    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart)
    }

    pub fn drain(
        &mut self,
        model: &mut Model,
        now: f64,
        window: &Map<String, Value>,
    ) -> Option<Effects> {
        let mut fx = Effects {
            list: Vec::new(),
            handled: true,
        };
        let mut any = false;
        while let Ok(Request { cmd, reply }) = self.requests.try_recv() {
            any = true;
            if let Some(name) = cmd.get("do").and_then(Value::as_str) {
                self.next += 1;
                let id = CallId(self.next);
                self.waiting.insert(id, reply);
                let call = Call {
                    id,
                    name: name.to_owned(),
                    args: cmd.get("args").cloned().unwrap_or(Value::Null),
                };
                for effect in model.step(now, call) {
                    match effect {
                        Effect::Answer { id, reply } => self.answer(id, reply),
                        other => fx.push(other),
                    }
                }
                continue;
            }
            if let Some(probes) = &mut self.probes
                && crate::e2e::is_request(&cmd)
            {
                probes.push(Probe { cmd, reply });
                continue;
            }
            let answer = if cmd.get("ls").is_some() {
                model.ls()
            } else if cmd.get("status").is_some() {
                Value::Object(status(model, window))
            } else if cmd.get("commands").is_some() {
                model::control::listing()
            } else if cmd.get("raise").is_some() {
                self.raise = true;
                json!({ "ok": true })
            } else if cmd.get("restart").is_some() {
                self.restart = true;
                json!({ "ok": true, "pid": std::process::id() })
            } else {
                json!({
                    "error": "expected { do }, { ls }, { commands }, { status }, { raise } or { restart }"
                })
            };
            let _ = reply.send(answer);
        }
        any.then_some(fx)
    }

    pub fn answer(&mut self, id: CallId, reply: Value) {
        if let Some(waiting) = self.waiting.remove(&id) {
            let _ = waiting.send(reply);
        }
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn status(model: &Model, window: &Map<String, Value>) -> Map<String, Value> {
    let mut status = model.status();
    for (key, value) in window {
        if key == "errors"
            && let (Some(Value::Array(model_errors)), Value::Array(errors)) =
                (status.get("errors"), value)
        {
            let all: Vec<Value> = errors.iter().chain(model_errors).cloned().collect();
            status.insert(key.clone(), Value::Array(all));
        } else {
            status.insert(key.clone(), value.clone());
        }
    }
    status
}

fn serve(stream: UnixStream, tx: &mpsc::Sender<Request>, wake: &(dyn Fn() + Send + Sync)) {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let answer = match serde_json::from_str::<Value>(&line) {
        Ok(cmd) => {
            let (reply, answer) = mpsc::channel();
            if tx.send(Request { cmd, reply }).is_err() {
                return;
            }
            wake();
            answer
                .recv_timeout(ANSWER_TIMEOUT)
                .unwrap_or_else(|_| json!({ "error": "the window did not answer" }))
        }
        Err(e) => json!({ "error": format!("bad request: {e}") }),
    };
    let _ = (&stream).write_all(format!("{answer}\n").as_bytes());
}

pub fn raise_running() -> bool {
    raise_running_at(&socket_paths())
}

fn raise_running_at(sockets: &[PathBuf]) -> bool {
    let Ok(mut stream) = connect(sockets) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
    if stream
        .write_all(format!("{}\n", json!({ "raise": true })).as_bytes())
        .is_ok()
    {
        let _ = BufReader::new(&stream).read_line(&mut String::new());
    }
    true
}

pub fn window_version() -> Option<Option<String>> {
    let status = request(&socket_paths(), &json!({ "status": true })).ok()?;
    Some(
        status
            .get("version")
            .and_then(Value::as_str)
            .map(str::to_owned),
    )
}

#[derive(Debug, PartialEq)]
pub enum Restart {
    Refused,
    Failed(String),
}

pub fn restart_running(
    timeout: Duration,
    start: Option<(&Path, Duration)>,
) -> Result<Option<String>, Restart> {
    restart_running_at(&socket_paths(), timeout, start)
}

pub fn window_binary() -> Option<Option<PathBuf>> {
    peer_binary(&connect(&socket_paths()).ok()?)
}

#[cfg(target_os = "macos")]
fn peer_binary(stream: &UnixStream) -> Option<Option<PathBuf>> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStringExt;
    let mut pid: libc::pid_t = 0;
    let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
    let got = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERPID,
            (&raw mut pid).cast(),
            &mut len,
        )
    };
    if got != 0 || pid <= 0 {
        return None;
    }
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let n = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    if n <= 0 {
        return Some(None);
    }
    path.truncate(n as usize);
    Some(Some(PathBuf::from(std::ffi::OsString::from_vec(path))))
}

#[cfg(not(target_os = "macos"))]
fn peer_binary(_stream: &UnixStream) -> Option<Option<PathBuf>> {
    None
}

fn restart_running_at(
    sockets: &[PathBuf],
    timeout: Duration,
    start: Option<(&Path, Duration)>,
) -> Result<Option<String>, Restart> {
    let reply = request(sockets, &json!({ "restart": true })).map_err(Restart::Failed)?;
    if let Some(error) = reply.get("error") {
        let error = error
            .as_str()
            .map_or_else(|| error.to_string(), str::to_owned);
        return Err(if error.starts_with("expected {") {
            Restart::Refused
        } else {
            Restart::Failed(error)
        });
    }
    let pid = reply.get("pid").and_then(Value::as_u64);
    let deadline = std::time::Instant::now() + timeout;
    let mut gone = pid.is_none();
    let mut gone_at = None;
    let mut start = start;
    loop {
        gone = gone || pid.is_some_and(|pid| !alive(pid));
        if gone {
            let since = *gone_at.get_or_insert_with(std::time::Instant::now);
            if let Some((binary, after)) = start
                && since.elapsed() >= after
            {
                start = None;
                start_window(binary).map_err(Restart::Failed)?;
            }
        }
        if gone && let Ok(status) = request(sockets, &json!({ "status": true })) {
            return Ok(status
                .get("version")
                .and_then(Value::as_str)
                .map(str::to_owned));
        }
        if std::time::Instant::now() > deadline {
            return Err(Restart::Failed(if gone {
                format!("no window answered within {} s", timeout.as_secs())
            } else {
                format!("it was still running after {} s", timeout.as_secs())
            }));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn start_window(binary: &Path) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut window = std::process::Command::new(binary);
    window
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0);
    herdr_client::process::spawn(&mut window)
        .map(drop)
        .map_err(|e| format!("can't start {}: {e}", binary.display()))
}

fn alive(pid: u64) -> bool {
    herdr_client::process::spawn(
        std::process::Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null()),
    )
    .and_then(|mut kill| kill.wait())
    .is_ok_and(|s| s.success())
}

fn request(sockets: &[PathBuf], cmd: &Value) -> Result<Value, String> {
    let mut stream = connect(sockets)
        .map_err(|(socket, e)| format!("no Herdr window at {}: {e}", socket.display()))?;
    let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
    let mut line = String::new();
    if stream.write_all(format!("{cmd}\n").as_bytes()).is_err()
        || BufReader::new(&stream).read_line(&mut line).is_err()
        || line.is_empty()
    {
        return Err("the window hung up".into());
    }
    serde_json::from_str(&line).map_err(|e| format!("the window's answer isn't JSON: {e}"))
}

pub fn is_subcommand(args: &[String]) -> bool {
    args.first()
        .is_some_and(|a| SUBCOMMANDS.contains(&a.as_str()))
}

pub fn client(args: &[String]) -> i32 {
    client_at(&socket_paths(), args, &mut io::stdout(), &mut io::stderr())
}

fn client_at(
    sockets: &[PathBuf],
    args: &[String],
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let mut fail = |message: &str| {
        let _ = writeln!(err, "horde: {message}");
        2
    };
    if args == ["commands"] {
        let listing = model::control::listing();
        let _ = writeln!(out, "{}", pretty(&listing));
        return 0;
    }
    let cmd = match args {
        [verb] if verb == "ls" => json!({ "ls": true }),
        [verb] if verb == "status" => json!({ "status": true }),
        [verb, command, rest @ ..] if verb == "do" => match parse_args(rest) {
            Ok(args) => json!({ "do": command, "args": args }),
            Err(e) => return fail(&e),
        },
        _ => return fail(USAGE),
    };
    let mut stream = match connect(sockets) {
        Ok(stream) => stream,
        Err((socket, e)) => return fail(&format!("no Herdr window at {}: {e}", socket.display())),
    };
    let _ = stream.set_read_timeout(Some(CLIENT_TIMEOUT));
    let mut line = String::new();
    if stream.write_all(format!("{cmd}\n").as_bytes()).is_err()
        || BufReader::new(&stream).read_line(&mut line).is_err()
        || line.is_empty()
    {
        return fail("the window hung up");
    }
    let reply: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
    let _ = writeln!(out, "{}", pretty(&reply));
    if reply.get("error").is_some() { 1 } else { 0 }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn parse_args(rest: &[String]) -> Result<Value, String> {
    match rest {
        [] => Ok(Value::Null),
        [raw] if raw.trim_start().starts_with('{') => {
            serde_json::from_str(raw).map_err(|e| format!("args are not JSON: {e}"))
        }
        _ => {
            let mut out = Map::new();
            let mut it = rest.iter();
            while let Some(flag) = it.next() {
                let key = flag
                    .strip_prefix("--")
                    .ok_or_else(|| format!("expected --<arg>, got {flag:?}"))?;
                let value = it.next().ok_or_else(|| format!("--{key} needs a value"))?;
                let v = serde_json::from_str::<Value>(value)
                    .ok()
                    .filter(|v| !v.is_string())
                    .unwrap_or_else(|| Value::String(value.clone()));
                out.insert(key.to_owned(), v);
            }
            Ok(Value::Object(out))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn flag_values_that_parse_as_json_are_json() {
        let parsed = parse_args(&args(&[
            "--name",
            "eng-123",
            "--focus",
            "false",
            "--argv",
            r#"["claude"]"#,
            "--index",
            "3",
            "--id",
            "\"7\"",
        ]))
        .unwrap();
        assert_eq!(
            parsed,
            json!({"name": "eng-123", "focus": false, "argv": ["claude"], "index": 3, "id": "\"7\""})
        );
        assert_eq!(
            parse_args(&args(&[r#"{"id": "sp1", "confirmed": true}"#])).unwrap(),
            json!({"id": "sp1", "confirmed": true})
        );
        assert_eq!(parse_args(&[]).unwrap(), Value::Null);
    }

    #[test]
    fn malformed_flags_are_usage_errors() {
        assert_eq!(
            parse_args(&args(&["name", "x"])),
            Err("expected --<arg>, got \"name\"".into())
        );
        assert_eq!(
            parse_args(&args(&["--name"])),
            Err("--name needs a value".into())
        );
        assert!(
            parse_args(&args(&["{nope"]))
                .unwrap_err()
                .starts_with("args are not JSON")
        );
    }

    #[test]
    fn the_window_facts_go_into_status_and_their_errors_first() {
        let window: Map<String, Value> = serde_json::from_value(
            json!({"zoom": 1.1, "font_size": 14.0, "errors": ["keys: bad chord"]}),
        )
        .unwrap();
        let model = Model::new("/home/me");
        let status = status(&model, &window);
        assert_eq!(status["zoom"], 1.1);
        assert_eq!(status["layout"], "eli");
        assert_eq!(status["errors"], json!(["keys: bad chord"]));
    }

    fn fake_window(
        path: &Path,
        answer: impl Fn(&Value) -> Value + Send + 'static,
    ) -> std::thread::JoinHandle<()> {
        let _ = std::fs::remove_file(path);
        let listener =
            herdr_client::process::without_children(|| UnixListener::bind(path)).unwrap();
        std::thread::spawn(move || {
            loop {
                let Ok(stream) = herdr_client::process::accept(&listener) else {
                    return;
                };
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let Ok(cmd) = serde_json::from_str::<Value>(&line) else {
                    return;
                };
                let reply = answer(&cmd);
                if !reply.is_null() {
                    let _ = (&stream).write_all(format!("{reply}\n").as_bytes());
                }
            }
        })
    }

    #[test]
    fn the_window_restarts_on_request_and_answers_with_its_process() {
        let path = std::env::temp_dir().join(format!("hf-restart-{}.sock", std::process::id()));
        let mut control = Control::listen(&path, || {}).unwrap();
        let sockets = vec![path.clone()];
        let asking = std::thread::spawn(move || request(&sockets, &json!({ "restart": true })));
        let mut model = Model::new("/home/me");
        while !asking.is_finished() {
            control.drain(&mut model, 0.0, &Map::new());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(
            asking.join().unwrap(),
            Ok(json!({ "ok": true, "pid": std::process::id() }))
        );
        assert!(control.take_restart());
        assert!(!control.take_restart(), "once");
    }

    #[test]
    fn restart_running_waits_for_the_old_window_to_go_and_a_window_to_answer() {
        let path = std::env::temp_dir().join(format!("hf-restarted-{}.sock", std::process::id()));
        let mut old =
            herdr_client::process::spawn(std::process::Command::new("sleep").arg("0.3")).unwrap();
        let pid = old.id();
        std::thread::spawn(move || old.wait());
        let started = std::time::Instant::now();
        let _window = fake_window(&path, move |cmd| {
            if cmd.get("restart").is_some() {
                json!({ "ok": true, "pid": pid })
            } else {
                json!({ "space": null, "version": "9.9.9" })
            }
        });
        let sockets = vec![path.clone()];
        assert_eq!(
            restart_running_at(&sockets, Duration::from_secs(10), None),
            Ok(Some("9.9.9".into()))
        );
        assert!(
            started.elapsed() >= Duration::from_millis(250),
            "it waited for the old process"
        );

        let _old = fake_window(&path, |_| json!({ "error": "expected { do }, ..." }));
        assert_eq!(
            restart_running_at(&sockets, Duration::from_secs(1), None),
            Err(Restart::Refused)
        );
        let _slow = fake_window(&path, |_| json!({ "error": "the window did not answer" }));
        assert_eq!(
            restart_running_at(&sockets, Duration::from_secs(1), None),
            Err(Restart::Failed("the window did not answer".into()))
        );
        let _ = std::fs::remove_file(&path);
        let none = [PathBuf::from("/tmp/horde-no-such.sock")];
        assert!(matches!(
            restart_running_at(&none, Duration::from_secs(1), None),
            Err(Restart::Failed(why)) if why.starts_with("no Herdr window at")
        ));
    }

    #[test]
    fn a_window_that_cant_start_itself_again_is_started_once_it_has_gone() {
        let dir = std::env::temp_dir().join(format!("hf-stranded-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("horde.sock");
        let mut old =
            herdr_client::process::spawn(std::process::Command::new("sleep").arg("0.3")).unwrap();
        let pid = old.id();
        std::thread::spawn(move || old.wait());
        let started = dir.join("started");
        let binary = dir.join("horde");
        std::fs::write(
            &binary,
            format!(
                "#!/bin/sh\nkill -0 {pid} 2>/dev/null && exit 1\ntouch '{}'\n",
                started.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let up = started.clone();
        let _window = fake_window(&path, move |cmd| {
            if cmd.get("restart").is_some() {
                json!({ "ok": true, "pid": pid })
            } else if up.exists() {
                json!({ "space": null, "version": "9.9.9" })
            } else {
                Value::Null
            }
        });
        let sockets = vec![path.clone()];
        assert_eq!(
            restart_running_at(
                &sockets,
                Duration::from_secs(10),
                Some((&binary, Duration::ZERO))
            ),
            Ok(Some("9.9.9".into()))
        );
        assert!(started.exists(), "the installed app was started");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_window_that_starts_itself_again_within_the_wait_gets_no_second_start() {
        let dir = std::env::temp_dir().join(format!("hf-relaunches-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("horde.sock");
        let mut old =
            herdr_client::process::spawn(std::process::Command::new("sleep").arg("0.2")).unwrap();
        let pid = old.id();
        std::thread::spawn(move || old.wait());
        let started = dir.join("started");
        let binary = dir.join("horde");
        std::fs::write(
            &binary,
            format!("#!/bin/sh\ntouch '{}'\n", started.display()),
        )
        .unwrap();
        std::fs::set_permissions(&binary, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let _window = fake_window(&path, move |cmd| {
            if cmd.get("restart").is_some() {
                json!({ "ok": true, "pid": pid })
            } else if alive(pid.into()) {
                Value::Null
            } else {
                json!({ "space": null, "version": "9.9.9" })
            }
        });
        let sockets = vec![path.clone()];
        assert_eq!(
            restart_running_at(
                &sockets,
                Duration::from_secs(10),
                Some((&binary, Duration::from_secs(5)))
            ),
            Ok(Some("9.9.9".into()))
        );
        std::thread::sleep(Duration::from_millis(100));
        assert!(!started.exists(), "no second window");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_socket_tells_the_binary_of_the_process_serving_it() {
        let path = std::env::temp_dir().join(format!("hf-peer-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let _listener = UnixListener::bind(&path).unwrap();
        let stream = UnixStream::connect(&path).unwrap();
        let exe = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert_eq!(
            peer_binary(&stream)
                .flatten()
                .map(|b| b.canonicalize().unwrap()),
            Some(exe)
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn only_the_four_subcommands_skip_the_window() {
        for verb in SUBCOMMANDS {
            assert!(is_subcommand(&args(&[verb])));
        }
        for other in [&["--snap", "x.png"][..], &["shot"], &[]] {
            assert!(!is_subcommand(&args(other)), "{other:?}");
        }
    }

    #[test]
    fn usage_errors_and_a_missing_window_exit_2_on_stderr() {
        let socket = Path::new("/tmp/horde-no-such.sock");
        let sockets = [
            socket.to_owned(),
            PathBuf::from("/tmp/horde-no-such-old.sock"),
        ];
        for (list, want) in [
            (&["ls", "extra"][..], USAGE.to_owned()),
            (&["do"], USAGE.to_owned()),
            (
                &["do", "space.new", "name"],
                "expected --<arg>, got \"name\"".into(),
            ),
            (
                &["ls"],
                format!("no Herdr window at {}: ", socket.display()),
            ),
        ] {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            assert_eq!(client_at(&sockets, &args(list), &mut out, &mut err), 2);
            let err = String::from_utf8(err).unwrap();
            assert!(err.starts_with(&format!("horde: {want}")), "{err}");
            assert!(out.is_empty());
        }
    }

    #[test]
    fn a_bare_launch_asks_the_window_on_its_home_to_raise() {
        let path = std::env::temp_dir().join(format!("hf-raise-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert!(
            !raise_running_at(std::slice::from_ref(&path)),
            "no window: the launch opens one"
        );
        let mut control = Control::listen(&path, || {}).unwrap();
        let asking = {
            let path = path.clone();
            std::thread::spawn(move || raise_running_at(&[path]))
        };
        let mut model = Model::new("/home/me");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while !asking.is_finished() {
            assert!(std::time::Instant::now() < deadline, "the raise hangs");
            control.drain(&mut model, 0.0, &Map::new());
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(asking.join().unwrap(), "a window answered");
        assert!(control.take_raise(), "the window was asked to raise");
        assert!(!control.take_raise(), "once");
    }

    #[test]
    fn commands_print_without_a_window() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let socket = PathBuf::from("/tmp/horde-no-such.sock");
        assert_eq!(
            client_at(&[socket], &args(&["commands"]), &mut out, &mut err),
            0
        );
        let listed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(listed, model::control::listing());
    }

    #[test]
    fn a_window_of_an_older_version_still_answers_on_the_config_folders_socket() {
        let dir = PathBuf::from(format!("/tmp/hf-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (state, old) = (dir.join("state.sock"), dir.join("old.sock"));
        let sockets = [state.clone(), old.clone()];
        let mut control = Control::listen(&old, || {}).unwrap();
        let mut model = Model::new("/home/me");
        let mut pump = |done: &dyn Fn() -> bool, control: &mut Control| {
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !done() {
                assert!(
                    std::time::Instant::now() < deadline,
                    "the old window never answered"
                );
                control.drain(&mut model, 0.0, &Map::new());
                std::thread::sleep(Duration::from_millis(2));
            }
        };

        let asking = {
            let sockets = sockets.clone();
            std::thread::spawn(move || {
                let (mut out, mut err) = (Vec::new(), Vec::new());
                let code = client_at(&sockets, &args(&["ls"]), &mut out, &mut err);
                (code, out)
            })
        };
        pump(&|| asking.is_finished(), &mut control);
        let (code, out) = asking.join().unwrap();
        assert_eq!(code, 0);
        let listed: Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(listed, Model::new("/home/me").ls());

        let asking = {
            let sockets = sockets.clone();
            std::thread::spawn(move || raise_running_at(&sockets))
        };
        pump(&|| asking.is_finished(), &mut control);
        assert!(
            asking.join().unwrap(),
            "the old window raises; no second one opens"
        );
        assert!(control.take_raise());

        let mut current = Control::listen(&state, || {}).unwrap();
        let asking = std::thread::spawn(move || raise_running_at(&sockets));
        pump(&|| asking.is_finished(), &mut current);
        assert!(asking.join().unwrap());
        assert!(current.take_raise());
        assert!(!control.take_raise());
        drop((control, current));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
