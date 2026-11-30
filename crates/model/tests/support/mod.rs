//! A fake core for driving [`Model::step`]: it answers document rounds under compare-and-set and
//! terminal calls, and posts the events a real core would, so tests read back what was written.

#![allow(dead_code)]

use std::collections::{BTreeMap, VecDeque};

use herdr_proto::methods::{DocGetResult, DocSetResult, ExecResult, ReadResult};
use herdr_proto::{ErrorKind, RpcError, Status, StatusState, Terminal, TerminalState};
use herdr_shared::{Document, Round};
use model::{Chord, Effect, Event, Input, Model, Request, TerminalUpdate, Token};
use serde_json::{Value, json};

pub const HOME: &str = "/home/me";

pub struct Core {
    pub docs: BTreeMap<Option<String>, (Value, u64)>,
    pub terminals: BTreeMap<String, Terminal>,
    pub calls: Vec<Request>,
    next: u32,
    /// Fail every document read for these machines.
    pub down: Vec<Option<String>>,
    /// How a read on a machine in `down` fails.
    pub down_kind: ErrorKind,
    /// The `doc.get` calls answered.
    pub reads: usize,
    /// The app clock, in seconds, passed with every step.
    pub now: f64,
    /// What every `machine.exec` answers, but those in `exec_by`.
    pub exec: Result<ExecResult, RpcError>,
    /// What a `machine.exec` of this argv answers.
    pub exec_by: BTreeMap<Vec<String>, Result<ExecResult, RpcError>>,
    /// `machine.exec` calls left unanswered (the answers are held back).
    pub exec_held: bool,
    /// What `terminal.read` answers for each terminal.
    pub screens: BTreeMap<String, String>,
    /// Git checkouts on each machine, as (machine, top, branch): a folder at or under `top` is
    /// in it. Checkout lookups (`git -C <folder> rev-parse …`) are answered from these, as git
    /// would, and kept out of `calls`.
    pub repos: Vec<(Option<String>, String, Option<String>)>,
    /// The checkout lookups asked, as their folder and machine.
    pub git: Vec<(String, Option<String>)>,
    /// Checkout lookups left unanswered, as their token, folder and machine.
    pub git_held: Option<Vec<(Token, String, Option<String>)>>,
}

/// A `machine.exec` result that exited 0 and printed `stdout`.
pub fn printed(stdout: &str) -> Result<ExecResult, RpcError> {
    use base64::Engine;
    Ok(ExecResult {
        code: Some(0),
        stdout: base64::engine::general_purpose::STANDARD.encode(stdout),
        ..Default::default()
    })
}

/// A `machine.exec` result that exited with `code`.
pub fn exited(code: i32) -> Result<ExecResult, RpcError> {
    Ok(ExecResult {
        code: Some(code),
        ..Default::default()
    })
}

pub fn error(kind: ErrorKind, message: &str) -> RpcError {
    RpcError {
        code: -32000,
        message: message.into(),
        kind,
        hint: None,
        data: Default::default(),
    }
}

impl Core {
    pub fn new(doc: Value, terminals: Vec<Terminal>) -> Core {
        let mut docs = BTreeMap::new();
        docs.insert(None, (doc, 1));
        Core {
            docs,
            terminals: terminals
                .into_iter()
                .map(|t| (t.address.clone(), t))
                .collect(),
            calls: Vec::new(),
            next: 100,
            down: Vec::new(),
            down_kind: ErrorKind::Other("unreachable".into()),
            reads: 0,
            now: 0.0,
            exec: exited(0),
            exec_by: BTreeMap::new(),
            exec_held: false,
            screens: BTreeMap::new(),
            repos: Vec::new(),
            git: Vec::new(),
            git_held: None,
        }
    }

    /// What git answers about `cwd` on `machine`: its checkout's top and branch, else "not a git
    /// repository".
    pub fn git_answer(&self, cwd: &str, machine: Option<&str>) -> Result<ExecResult, RpcError> {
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

    pub fn doc(&self, machine: Option<&str>) -> Document {
        let value = self.docs[&machine.map(str::to_owned)].0.clone();
        Document::from_value(value).expect("a document herdr-app can read")
    }

    pub fn version(&self, machine: Option<&str>) -> u64 {
        self.docs[&machine.map(str::to_owned)].1
    }

    /// Another client writes the document.
    pub fn write_elsewhere(&mut self, machine: Option<&str>, value: Value) -> Event {
        let entry = self.docs.get_mut(&machine.map(str::to_owned)).unwrap();
        entry.0 = value;
        entry.1 += 1;
        Event::Terminals(TerminalUpdate {
            docs: vec![(machine.map(str::to_owned), entry.1)],
            ..Default::default()
        })
    }

    pub fn snapshot(&self) -> Event {
        Event::Terminals(TerminalUpdate {
            resynced: true,
            terminals: self.terminals.values().cloned().collect(),
            ..Default::default()
        })
    }

    pub fn kills(&self) -> Vec<String> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Request::Kill(k) => Some(k.terminal.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn runs(&self) -> Vec<herdr_proto::methods::TerminalRun> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Request::Run(r) => Some((**r).clone()),
                _ => None,
            })
            .collect()
    }

    /// The `machine.exec` calls made, as their argv and machine.
    pub fn execs(&self) -> Vec<(Vec<String>, Option<String>)> {
        self.calls
            .iter()
            .filter_map(|c| match c {
                Request::Exec(e) => Some((e.argv.clone(), e.on.clone())),
                _ => None,
            })
            .collect()
    }

    /// Another client (Neovim, say) sets a terminal's label; the event the core posts.
    pub fn label_elsewhere(&mut self, address: &str, key: &str, value: &str) -> Event {
        let t = self.terminals.get_mut(address).expect("a terminal");
        t.labels.insert(key.into(), value.into());
        Event::Terminals(TerminalUpdate {
            terminals: vec![t.clone()],
            ..Default::default()
        })
    }

    /// A terminal's program reports a new status word at `turn`; the event the core posts. Its
    /// labels stay.
    pub fn report(&mut self, address: &str, state: StatusState, turn: u64) -> Event {
        let t = self.terminals.get_mut(address).expect("a terminal");
        t.status = Some(Status {
            state,
            ..t.status.clone().unwrap_or_default()
        });
        t.turn = turn;
        Event::Terminals(TerminalUpdate {
            terminals: vec![t.clone()],
            ..Default::default()
        })
    }

    fn update(t: Terminal) -> Input {
        Event::Terminals(TerminalUpdate {
            terminals: vec![t],
            ..Default::default()
        })
        .into()
    }

    /// The reply to a call, and the event the core posts with it (sent first).
    fn answer(&mut self, request: &Request) -> (Result<Box<Terminal>, RpcError>, Option<Input>) {
        match request {
            Request::Run(run) => {
                self.next += 1;
                let address = match &run.on {
                    Some(m) => format!("{m}/t{}", self.next),
                    None => format!("t{}", self.next),
                };
                let t = Terminal {
                    address: address.clone(),
                    labels: run.labels.clone(),
                    cwd: run.cwd.clone().unwrap_or_default(),
                    keep: run.keep,
                    ..Default::default()
                };
                self.terminals.insert(address, t.clone());
                (Ok(Box::new(t.clone())), Some(Core::update(t)))
            }
            Request::Get(get) => match self.terminals.get(&get.terminal) {
                Some(t) => (Ok(Box::new(t.clone())), None),
                None => (Err(error(ErrorKind::NotFound, "no such terminal")), None),
            },
            Request::Kill(kill) => match self.terminals.get_mut(&kill.terminal) {
                Some(t) => {
                    t.state = TerminalState::Finished;
                    t.reason = Some(herdr_proto::Reason::Killed);
                    let t = t.clone();
                    (Ok(Box::new(t.clone())), Some(Core::update(t)))
                }
                None => (Err(error(ErrorKind::NotFound, "no such terminal")), None),
            },
            Request::Keep(keep) => match self.terminals.get_mut(&keep.terminal) {
                Some(t) => {
                    t.keep = keep.keep;
                    let t = t.clone();
                    (Ok(Box::new(t.clone())), Some(Core::update(t)))
                }
                None => (Err(error(ErrorKind::NotFound, "no such terminal")), None),
            },
            Request::Exec(_) => unreachable!("answered with Event::Executed"),
            Request::Read(_) => unreachable!("answered with Event::Read"),
            Request::Label(label) => match self.terminals.get_mut(&label.terminal) {
                Some(t) => {
                    for (k, v) in &label.labels {
                        if v.is_empty() {
                            t.labels.remove(k);
                        } else {
                            t.labels.insert(k.clone(), v.clone());
                        }
                    }
                    let t = t.clone();
                    let seen = herdr_shared::labels::seen(&label.labels)
                        .map(|turn| (t.address.clone(), turn))
                        .into_iter()
                        .collect();
                    let event = Event::Terminals(TerminalUpdate {
                        terminals: vec![t.clone()],
                        seen,
                        ..Default::default()
                    });
                    (Ok(Box::new(t)), Some(event.into()))
                }
                None => (Err(error(ErrorKind::NotFound, "no such terminal")), None),
            },
        }
    }
}

/// The folder a checkout lookup asks about (`git -C <folder> rev-parse --show-toplevel …`).
fn checkout_lookup(argv: &[String]) -> Option<String> {
    match argv {
        [git, c, cwd, rev_parse, top, ..]
            if git == "git"
                && c == "-C"
                && rev_parse == "rev-parse"
                && top == "--show-toplevel" =>
        {
            Some(cwd.clone())
        }
        _ => None,
    }
}

/// Steps `input`, then answers every round and call it asks for until none is left. Returns
/// every other effect, in order.
pub fn drive(m: &mut Model, core: &mut Core, input: impl Into<Input>) -> Vec<Effect> {
    let effects = m.step(core.now, input).list;
    run_effects(m, core, effects)
}

/// Answers the rounds and calls among `effects` (from a step made elsewhere), and every one
/// those answers ask for, until none is left. Returns every other effect, in order.
pub fn run_effects(m: &mut Model, core: &mut Core, effects: Vec<Effect>) -> Vec<Effect> {
    // More steps than any test takes: rounds that never settle fail instead of hanging.
    const STEPS: usize = 10_000;
    let mut steps = 0;
    let mut queue: VecDeque<Input> = VecDeque::new();
    let mut out = Vec::new();
    let mut next = Some(effects);
    while let Some(effects) = next.take().or_else(|| {
        let input = queue.pop_front()?;
        steps += 1;
        assert!(steps <= STEPS, "the model never settled: {input:?}");
        Some(m.step(core.now, input).list)
    }) {
        for effect in effects {
            match effect {
                Effect::Doc { machine, round } => {
                    let down = core.down.contains(&machine);
                    match round {
                        Round::Read(_) => {
                            core.reads += 1;
                            let result = if down {
                                Err(error(core.down_kind.clone(), "machine down"))
                            } else {
                                let (value, version) =
                                    core.docs.get(&machine).cloned().unwrap_or((Value::Null, 0));
                                Ok(DocGetResult {
                                    value,
                                    version,
                                    ..Default::default()
                                })
                            };
                            queue.push_back(Event::DocRead { machine, result }.into());
                        }
                        Round::Write(set) => {
                            let entry =
                                core.docs.entry(machine.clone()).or_insert((Value::Null, 0));
                            let result = if set.version != entry.1 {
                                Err(error(ErrorKind::Conflict, "conflict"))
                            } else {
                                entry.0 = set.value;
                                entry.1 += 1;
                                Ok(DocSetResult {
                                    version: entry.1,
                                    ..Default::default()
                                })
                            };
                            queue.push_back(Event::DocWritten { machine, result }.into());
                        }
                    }
                }
                Effect::Call {
                    token,
                    request: request @ Request::Exec(_),
                } => {
                    let (argv, on) = match &request {
                        Request::Exec(e) => (e.argv.clone(), e.on.clone()),
                        _ => unreachable!(),
                    };
                    if let Some(cwd) = checkout_lookup(&argv) {
                        core.git.push((cwd.clone(), on.clone()));
                        match &mut core.git_held {
                            Some(held) => held.push((token, cwd, on)),
                            None => {
                                let result = core.git_answer(&cwd, on.as_deref());
                                queue.push_back(Event::Executed { token, result }.into());
                            }
                        }
                        continue;
                    }
                    core.calls.push(request);
                    if core.exec_held {
                        continue;
                    }
                    let result = core
                        .exec_by
                        .get(&argv)
                        .cloned()
                        .unwrap_or_else(|| core.exec.clone());
                    queue.push_back(Event::Executed { token, result }.into());
                }
                Effect::Call {
                    token,
                    request: Request::Read(read),
                } => {
                    let result = match core.screens.get(&read.terminal) {
                        Some(text) => Ok(ReadResult {
                            text: text.clone(),
                            complete: true,
                            ..Default::default()
                        }),
                        None => Err(error(ErrorKind::NotFound, "no such terminal")),
                    };
                    core.calls.push(Request::Read(read));
                    queue.push_back(Event::Read { token, result }.into());
                }
                Effect::Call { token, request } => {
                    core.calls.push(request.clone());
                    let (result, event) = core.answer(&request);
                    if let Some(event) = event {
                        queue.push_back(event);
                    }
                    queue.push_back(Event::Reply { token, result }.into());
                }
                other => out.push(other),
            }
        }
    }
    out
}

/// A model connected to `core`, its layout read.
pub fn connected(core: &mut Core) -> Model {
    let mut m = Model::new(HOME);
    drive(&mut m, core, Event::Connected);
    let snapshot = core.snapshot();
    drive(&mut m, core, snapshot);
    m
}

pub fn key(m: &mut Model, core: &mut Core, keys: &str, terminal: bool) -> Vec<Effect> {
    let mut out = Vec::new();
    for chord in Chord::parse_sequence(keys).unwrap() {
        out.extend(drive(m, core, Event::key(chord, terminal)));
    }
    out
}

pub fn shell(address: &str, cwd: &str) -> Terminal {
    Terminal {
        address: address.into(),
        cwd: cwd.into(),
        keep: true,
        ..Default::default()
    }
}

pub fn agent(address: &str, state: StatusState) -> Terminal {
    Terminal {
        address: address.into(),
        cwd: "/home/me/code/x".into(),
        keep: true,
        status: Some(Status {
            state,
            ..Default::default()
        }),
        ..Default::default()
    }
}

pub fn pane(id: &str, terminal: &str) -> Value {
    json!({"id": id, "type": "block", "content": {"terminal": terminal}})
}

/// A tab whose root row holds `children`.
pub fn tab(id: &str, children: Vec<Value>) -> Value {
    json!({"id": id, "name": "", "root": {"id": id, "type": "row", "children": children}})
}

pub fn space(id: &str, tabs: Vec<Value>) -> Value {
    json!({"id": id, "name": "", "folder": "/home/me/code/x", "tabs": tabs})
}

pub fn doc(spaces: Vec<Value>) -> Value {
    json!({ "spaces": spaces })
}

/// The ids of a space's tabs in the document.
pub fn tab_ids(doc: &Document, space: &str) -> Vec<String> {
    doc.space(space)
        .map(|s| s.tabs.iter().map(|t| t.id.clone()).collect())
        .unwrap_or_default()
}
