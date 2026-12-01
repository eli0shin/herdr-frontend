//! An in-process core for headless scenes and tests. It answers on the next [`Link::poll`], so a
//! step's effects and their answers settle within one pump of the app, with no threads.

use std::cell::{RefCell, RefMut};
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

use herdr_proto::methods::{DocGetResult, DocSetResult, ExecResult, ReadResult, TerminalAttach};
use herdr_proto::types::{Machine, MachineState, MachineView};
use herdr_proto::{ErrorKind, Reason, RpcError, StreamCaps, Terminal, TerminalState};
use herdr_shared::Round;
use model::machines::MachineCall;
use model::{Event, Request, TerminalUpdate, Token};
use serde_json::Value;

use super::{Attachment, Link, News, Out, PutFailed, Upload};

/// The fake core's state, open to the test that made it.
#[derive(Default)]
pub struct FakeCore {
    /// Each machine's `herdr-app` document and its version.
    pub docs: BTreeMap<Option<String>, (Value, u64)>,
    pub terminals: BTreeMap<String, Terminal>,
    /// What each terminal's program has drawn: its first paint on attach.
    pub screens: BTreeMap<String, Vec<u8>>,
    /// Typed input comes back as output, as a shell's line discipline echoes it.
    pub echo: bool,
    /// Document rounds fail, as on a machine that can't be reached.
    pub docs_down: bool,
    /// Streams can't carry AUTOMATIC_INPUT, as through a machine whose core predates it.
    pub no_automatic_input: bool,
    /// Every attach, in order.
    pub attaches: Vec<TerminalAttach>,
    /// Every frame sent on a stream, in order.
    pub sent: Vec<(String, Out)>,
    pub detached: Vec<String>,
    pub calls: Vec<Request>,
    /// Every [`Link::put`]: the terminal and the files. Each lands at `/there/<file name>`,
    /// but those named in `put_fails`, which fail with that reason.
    pub puts: Vec<(String, Vec<Upload>)>,
    pub put_fails: BTreeMap<String, String>,
    /// Puts stop halfway, as on a slow line, until [`FakeCore::finish_puts`].
    pub hold_puts: bool,
    held_puts: Vec<News>,
    /// Documents written (`doc.set` that took).
    pub writes: usize,
    /// What `machine.exec` answers, but those in `exec_by`; `None`: it exits 0 with no output.
    pub exec: Option<Result<ExecResult, RpcError>>,
    /// What a `machine.exec` of this argv answers.
    pub exec_by: BTreeMap<Vec<String>, Result<ExecResult, RpcError>>,
    /// Git checkouts, as (machine, top, branch): a folder at or under `top` is in one. Checkout
    /// lookups (`git -C <folder> rev-parse …`) are answered from these, as git would, and kept
    /// out of `calls`.
    pub repos: Vec<(Option<String>, String, Option<String>)>,
    /// The checkout lookups asked, as their folder and machine.
    pub git: Vec<(String, Option<String>)>,
    /// The machines `machine.list` has, posted on every connection and after each change.
    pub machines: Vec<MachineView>,
    /// Every [`Link::machine`] call, in order.
    pub machine_calls: Vec<MachineCall>,
    /// How many times [`Link::network_changed`] was called.
    pub network_changes: usize,
    /// What machine calls fail with, by target or machine name; the others work.
    pub machine_fails: BTreeMap<String, RpcError>,
    /// News waits instead of reaching the app, as on a slow link: what happens meanwhile comes
    /// in together once it's cleared.
    pub quiet: bool,
    connected: bool,
    news: VecDeque<News>,
    writers: BTreeMap<String, terminal::Writer>,
    next: u32,
}

/// A `machine.exec` answer that exited 0 and printed `stdout`.
pub fn printed(stdout: &str) -> Result<ExecResult, RpcError> {
    use base64::Engine;
    Ok(ExecResult {
        code: Some(0),
        stdout: base64::engine::general_purpose::STANDARD.encode(stdout),
        ..Default::default()
    })
}

/// The folder a checkout lookup asks about (`git -C <folder> rev-parse --show-toplevel …`).
fn checkout_lookup(argv: &[String]) -> Option<&str> {
    match argv {
        [git, c, cwd, rev_parse, top, ..]
            if git == "git"
                && c == "-C"
                && rev_parse == "rev-parse"
                && top == "--show-toplevel" =>
        {
            Some(cwd)
        }
        _ => None,
    }
}

impl FakeCore {
    /// The puts [`FakeCore::hold_puts`] held halfway finish.
    pub fn finish_puts(&mut self) {
        let held = std::mem::take(&mut self.held_puts);
        self.news.extend(held);
    }

    /// What git answers about `cwd` on `machine`: its checkout's top and branch, else "not a git
    /// repository".
    fn git_answer(&self, cwd: &str, machine: Option<&str>) -> Result<ExecResult, RpcError> {
        use base64::Engine;
        let b64 = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
        let found = self.repos.iter().find(|(m, top, _)| {
            m.as_deref() == machine
                && (cwd == top || cwd.starts_with(&format!("{}/", top.trim_end_matches('/'))))
        });
        Ok(match found {
            Some((_, top, branch)) => ExecResult {
                code: Some(0),
                stdout: b64(&format!("{top}\n{}\n", branch.as_deref().unwrap_or("HEAD"))),
                ..Default::default()
            },
            None => ExecResult {
                code: Some(128),
                stderr: b64(
                    "fatal: not a git repository (or any of the parent directories): .git\n",
                ),
                ..Default::default()
            },
        })
    }
}

/// A handle on a [`FakeCore`]: the app's link, and the test's view of it.
#[derive(Clone, Default)]
pub struct Fake(Rc<RefCell<FakeCore>>);

fn failure(kind: ErrorKind, message: &str) -> RpcError {
    RpcError {
        code: -32000,
        message: message.into(),
        kind,
        hint: None,
        data: Default::default(),
    }
}

fn not_found() -> RpcError {
    RpcError {
        code: -32000,
        message: "no such terminal".into(),
        kind: ErrorKind::NotFound,
        hint: None,
        data: Default::default(),
    }
}

impl Fake {
    /// A core with this machine's `herdr-app` document and these terminals, which connects as
    /// soon as the app starts it.
    pub fn new(doc: Value, terminals: Vec<Terminal>) -> Fake {
        let fake = Fake::default();
        {
            let mut core = fake.core();
            core.docs.insert(None, (doc, 1));
            core.terminals = terminals
                .into_iter()
                .map(|t| (t.address.clone(), t))
                .collect();
        }
        fake
    }

    pub fn core(&self) -> RefMut<'_, FakeCore> {
        self.0.borrow_mut()
    }

    /// The frames sent to one terminal, in order.
    pub fn sent_to(&self, address: &str) -> Vec<Out> {
        self.0
            .borrow()
            .sent
            .iter()
            .filter(|(a, _)| a == address)
            .map(|(_, out)| out.clone())
            .collect()
    }

    /// A terminal's program writes `bytes`.
    pub fn output(&self, address: &str, bytes: &[u8]) {
        let core = self.0.borrow();
        if let Some(writer) = core.writers.get(address) {
            writer.write(bytes.to_vec());
        }
    }

    /// A terminal changes (its status, labels, title): the core posts the new record.
    pub fn update(&self, t: Terminal) {
        let mut core = self.core();
        core.terminals.insert(t.address.clone(), t.clone());
        core.changed(t);
    }

    /// Another viewer resized a terminal: the core says so with a `size` event.
    pub fn resize_elsewhere(&self, address: &str, cols: u16, rows: u16) {
        self.core().set_size(address, cols, rows);
    }

    /// Another client writes this machine's document, and starts `terminals` for it: the core
    /// announces both, as its events do.
    pub fn write_elsewhere(&self, doc: Value, terminals: Vec<Terminal>) {
        let mut core = self.core();
        let version = {
            let entry = core.docs.entry(None).or_insert((Value::Null, 0));
            entry.0 = doc;
            entry.1 += 1;
            entry.1
        };
        for t in &terminals {
            core.terminals.insert(t.address.clone(), t.clone());
        }
        core.news
            .push_back(News::Event(Event::Terminals(TerminalUpdate {
                terminals,
                docs: vec![(None, version)],
                ..Default::default()
            })));
    }

    /// The machine list changes (a machine added elsewhere, or its line went up or down): the
    /// watcher posts it.
    pub fn set_machines(&self, machines: Vec<MachineView>) {
        let mut core = self.core();
        core.machines = machines;
        core.post_machines();
    }

    /// The connection drops; the next poll reconnects with a fresh snapshot.
    pub fn drop_connection(&self) {
        let mut core = self.core();
        core.connected = false;
        let ended: Vec<String> = core.writers.keys().cloned().collect();
        core.writers.clear();
        core.news.push_back(News::Lost("dropped".into()));
        for address in ended {
            core.news.push_back(News::Ended {
                address,
                reason: None,
            });
        }
        core.connect();
    }
}

impl FakeCore {
    fn connect(&mut self) {
        self.connected = true;
        self.news.push_back(News::Connected(None));
        self.news
            .push_back(News::Event(Event::Terminals(TerminalUpdate {
                resynced: true,
                terminals: self.terminals.values().cloned().collect(),
                ..Default::default()
            })));
        if !self.machines.is_empty() {
            self.post_machines();
        }
    }

    fn post_machines(&mut self) {
        let list = self.machines.clone();
        self.news.push_back(News::Event(Event::Machines(list)));
    }

    /// A machine call, as the core would take it: the list changes, and is posted.
    fn machine(&mut self, call: &MachineCall) -> Result<(), RpcError> {
        if let Some(error) = self.machine_fails.get(call.machine()) {
            return Err(error.clone());
        }
        let unknown = || failure(ErrorKind::MachineUnknown, "no such machine");
        let find = |machines: &[MachineView], name: &str| {
            machines.iter().position(|m| m.machine.name == name)
        };
        match call {
            MachineCall::Add(target) => {
                if self.machines.iter().any(|m| m.machine.target == *target) {
                    return Err(failure(ErrorKind::AlreadyAdded, "already added"));
                }
                let host = target.rsplit('@').next().unwrap_or(target);
                let name = host.split(':').next().unwrap_or(host).to_owned();
                self.machines.push(MachineView {
                    state: MachineState::Connected,
                    since_ms: None,
                    why: None,
                    machine: Machine {
                        host: name.clone(),
                        name,
                        target: target.clone(),
                        version: herdr_proto::MIN_CORE.to_string(),
                        ..Default::default()
                    },
                });
            }
            MachineCall::Connect(name) => {
                let i = find(&self.machines, name).ok_or_else(unknown)?;
                self.machines[i].state = MachineState::Connected;
            }
            MachineCall::Rename { machine, to } => {
                let i = find(&self.machines, machine).ok_or_else(unknown)?;
                self.machines[i].machine.name = to.clone();
            }
            MachineCall::Remove(name) => {
                let i = find(&self.machines, name).ok_or_else(unknown)?;
                self.machines.remove(i);
            }
        }
        self.post_machines();
        Ok(())
    }

    fn changed(&mut self, t: Terminal) {
        // As a real core's batch says: the `herdr.seen` that went by.
        let seen = herdr_shared::labels::seen(&t.labels)
            .map(|turn| (t.address.clone(), turn))
            .into_iter()
            .collect();
        self.news
            .push_back(News::Event(Event::Terminals(TerminalUpdate {
                terminals: vec![t],
                seen,
                ..Default::default()
            })));
    }

    fn set_size(&mut self, address: &str, cols: u16, rows: u16) {
        let Some(t) = self.terminals.get_mut(address) else {
            return;
        };
        if (t.cols, t.rows) == (cols, rows) {
            return;
        }
        t.cols = cols;
        t.rows = rows;
        let t = t.clone();
        // As a real core's batch lists it, before the record it changed.
        self.news
            .push_back(News::Sizes(vec![(address.to_owned(), cols, rows)]));
        self.changed(t);
    }

    fn answer(&mut self, request: &Request) -> Result<Box<Terminal>, RpcError> {
        match request {
            Request::Run(run) => {
                // A fresh address: never one a terminal already has.
                let address = loop {
                    self.next += 1;
                    let address = match &run.on {
                        Some(m) => format!("{m}/t{}", self.next),
                        None => format!("t{}", self.next),
                    };
                    if !self.terminals.contains_key(&address) {
                        break address;
                    }
                };
                let t = Terminal {
                    address: address.clone(),
                    labels: run.labels.clone(),
                    cwd: run.cwd.clone().unwrap_or_default(),
                    keep: run.keep,
                    cols: 80,
                    rows: 24,
                    ..Default::default()
                };
                self.terminals.insert(address, t.clone());
                self.changed(t.clone());
                Ok(Box::new(t))
            }
            Request::Get(get) => self
                .terminals
                .get(&get.terminal)
                .cloned()
                .map(Box::new)
                .ok_or_else(not_found),
            Request::Kill(kill) => {
                let t = self
                    .terminals
                    .get_mut(&kill.terminal)
                    .ok_or_else(not_found)?;
                t.state = TerminalState::Finished;
                t.reason = Some(Reason::Killed);
                let t = t.clone();
                self.changed(t.clone());
                Ok(Box::new(t))
            }
            Request::Keep(keep) => {
                let t = self
                    .terminals
                    .get_mut(&keep.terminal)
                    .ok_or_else(not_found)?;
                t.keep = keep.keep;
                let t = t.clone();
                self.changed(t.clone());
                Ok(Box::new(t))
            }
            Request::Exec(_) => unreachable!("answered with Event::Executed"),
            Request::Read(_) => unreachable!("answered with Event::Read"),
            Request::Label(label) => {
                let t = self
                    .terminals
                    .get_mut(&label.terminal)
                    .ok_or_else(not_found)?;
                for (k, v) in &label.labels {
                    if v.is_empty() {
                        t.labels.remove(k);
                    } else {
                        t.labels.insert(k.clone(), v.clone());
                    }
                }
                let t = t.clone();
                self.changed(t.clone());
                Ok(Box::new(t))
            }
        }
    }
}

impl Link for Fake {
    fn start(&mut self, _wake: rune::Waker) {
        let mut core = self.core();
        if !core.connected {
            core.connect();
        }
    }

    fn poll(&mut self, news: &mut Vec<News>) {
        let mut core = self.core();
        if !core.quiet {
            news.extend(core.news.drain(..));
        }
    }

    fn call(&mut self, token: Token, request: Request) {
        let mut core = self.core();
        if let Request::Exec(exec) = &request
            && let Some(cwd) = checkout_lookup(&exec.argv)
        {
            core.git.push((cwd.to_owned(), exec.on.clone()));
            let result = core.git_answer(cwd, exec.on.as_deref());
            core.news
                .push_back(News::Event(Event::Executed { token, result }));
            return;
        }
        core.calls.push(request.clone());
        if let Request::Exec(exec) = &request {
            let result = core
                .exec_by
                .get(&exec.argv)
                .or(core.exec.as_ref())
                .cloned()
                .unwrap_or_else(|| {
                    Ok(ExecResult {
                        code: Some(0),
                        ..Default::default()
                    })
                });
            core.news
                .push_back(News::Event(Event::Executed { token, result }));
            return;
        }
        if let Request::Read(read) = &request {
            // What the terminal drew, as text.
            let result = match core.screens.get(&read.terminal) {
                Some(bytes) => Ok(ReadResult {
                    text: String::from_utf8_lossy(bytes).into_owned(),
                    complete: true,
                    ..Default::default()
                }),
                None => Err(not_found()),
            };
            core.news
                .push_back(News::Event(Event::Read { token, result }));
            return;
        }
        let result = core.answer(&request);
        core.news
            .push_back(News::Event(Event::Reply { token, result }));
    }

    fn doc(&mut self, machine: Option<String>, round: Round) {
        let mut core = self.core();
        if core.docs_down {
            let result = Err(super::unavailable("the machine can't be reached"));
            let event = match round {
                Round::Read(_) => Event::DocRead { machine, result },
                Round::Write(_) => Event::DocWritten {
                    machine,
                    result: Err(super::unavailable("the machine can't be reached")),
                },
            };
            core.news.push_back(News::Event(event));
            return;
        }
        let event = match round {
            Round::Read(_) => {
                let (value, version) = core.docs.get(&machine).cloned().unwrap_or((Value::Null, 0));
                Event::DocRead {
                    machine,
                    result: Ok(DocGetResult {
                        value,
                        version,
                        ..Default::default()
                    }),
                }
            }
            Round::Write(set) => {
                let entry = core.docs.entry(machine.clone()).or_insert((Value::Null, 0));
                let result = if set.version == entry.1 {
                    entry.0 = set.value;
                    entry.1 += 1;
                    let version = entry.1;
                    core.writes += 1;
                    Ok(DocSetResult {
                        version,
                        ..Default::default()
                    })
                } else {
                    Err(RpcError {
                        code: -32000,
                        message: "conflict".into(),
                        kind: ErrorKind::Conflict,
                        hint: None,
                        data: Default::default(),
                    })
                };
                Event::DocWritten { machine, result }
            }
        };
        core.news.push_back(News::Event(event));
    }

    fn attach(&mut self, params: TerminalAttach, writer: terminal::Writer, fresh: bool) {
        let mut core = self.core();
        let address = params.terminal.clone();
        core.attaches.push(params);
        let result = match core.terminals.get(&address) {
            Some(t) if t.state == TerminalState::Live => {
                if fresh {
                    writer.reset();
                }
                if let Some(screen) = core.screens.get(&address) {
                    writer.write(screen.clone());
                }
                Ok(Attachment {
                    terminal: Box::new(t.clone()),
                    caps: StreamCaps {
                        automatic_input: !core.no_automatic_input,
                        resize_notifications: false,
                    },
                })
            }
            _ => Err("no such terminal".to_owned()),
        };
        if result.is_ok() {
            core.writers.insert(address.clone(), writer);
        }
        core.news.push_back(News::Attached { address, result });
    }

    fn send(&mut self, address: &str, out: Out) {
        let mut core = self.core();
        if !core.writers.contains_key(address) {
            return;
        }
        match &out {
            // One viewer: what it reports is the size.
            Out::Resize { cols, rows } => core.set_size(address, *cols, *rows),
            Out::Input(bytes) if core.echo => {
                let echoed: Vec<u8> = bytes
                    .iter()
                    .flat_map(|&b| {
                        if b == b'\r' {
                            vec![b'\r', b'\n']
                        } else {
                            vec![b]
                        }
                    })
                    .collect();
                if let Some(writer) = core.writers.get(address) {
                    writer.write(echoed);
                }
            }
            _ => {}
        }
        core.sent.push((address.to_owned(), out));
    }

    fn detach(&mut self, address: &str) {
        let mut core = self.core();
        if core.writers.remove(address).is_some() {
            core.detached.push(address.to_owned());
        }
    }

    fn put(&mut self, id: u64, address: &str, uploads: Vec<Upload>) {
        let mut core = self.core();
        let (mut paths, mut failed) = (Vec::new(), Vec::new());
        for name in uploads.iter().filter_map(Upload::name) {
            match core.put_fails.get(&name) {
                Some(why) => failed.push(PutFailed {
                    name,
                    why: why.clone(),
                }),
                None => paths.push(format!("/there/{name}")),
            }
        }
        let total = uploads
            .iter()
            .map(|upload| match upload {
                Upload::File(path) => std::fs::metadata(path).map_or(0, |m| m.len()),
                Upload::Bytes { data, .. } => data.len() as u64,
            })
            .sum();
        core.puts.push((address.to_owned(), uploads));
        let done = News::Put {
            id,
            address: address.to_owned(),
            paths,
            failed,
        };
        core.news.push_back(News::Sending { id, sent: 0, total });
        if core.hold_puts {
            let sent = total / 2;
            core.news.push_back(News::Sending { id, sent, total });
            core.held_puts.push(done);
        } else {
            core.news.push_back(News::Sending {
                id,
                sent: total,
                total,
            });
            core.news.push_back(done);
        }
    }

    fn network_changed(&mut self) {
        self.core().network_changes += 1;
    }

    fn machine(&mut self, call: MachineCall) {
        let mut core = self.core();
        core.machine_calls.push(call.clone());
        let result = core.machine(&call);
        // The answer comes before the list it changed, as the watcher's poll follows it.
        let list = result.is_ok().then(|| core.news.pop_back()).flatten();
        core.news.push_back(News::Machine { call, result });
        core.news.extend(list);
    }
}
