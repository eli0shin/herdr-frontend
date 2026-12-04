use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use herdr_proto::methods::{
    DocGetResult, DocSetResult, ExecResult, MachineExec, ReadResult, TerminalGet, TerminalKeep,
    TerminalKill, TerminalLabel, TerminalRead, TerminalRun,
};
use herdr_proto::types::{CoreInfo, MachineState, MachineView};
use herdr_proto::{Changes, CloseReason, RpcError, Terminal, TerminalSet};
use herdr_shared::attention::Seen;
use herdr_shared::{Alert, Raise};
use herdr_shared::{
    Attention, Axis, Content, DOCUMENT, EditError, Intent, Layout, Orphan, SeenTracker, SeenWrite,
    Space, Tab, adoption, closed, labels, local, machine_of, qualify,
};

use crate::action::{Action, AppCommand, Direction};
use crate::checkouts::{self, Check, Front};
use crate::control::{Call, CallId, answer_call};
use crate::dead_spaces::{self, Candidate, DeadSpaces};
use crate::effect::{Effect, Effects, Focus, Level, Request, TerminalCommand, Toast, Token};
use crate::folders::{self, NewSpace};
use crate::geometry::{self, Geometry, Rect};
use crate::keys::{Chord, Context, Key, Keymap, Lookup, Mods, Press};
use crate::mode::{self, Mode};
use crate::owner::Owner;
use crate::view::{Before, SeenRecord, View};
use crate::which_key::{self, WhichKey};
use crate::world::{SpaceExt, World, tab_name};

pub const REVIEW_LABEL: &str = "dotfiles.review";
pub const EDITOR_LABEL: &str = "dotfiles.navigator.editor";
pub const NAVIGATOR_LABEL: &str = "dotfiles.navigator";
pub const NAVIGATE_TIMEOUT: f64 = 2.0;
pub const RETRY: f64 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Event(Event),
    Action(Action),
    Control(Call),
}

impl From<Event> for Input {
    fn from(event: Event) -> Self {
        Input::Event(event)
    }
}

impl From<Action> for Input {
    fn from(action: Action) -> Self {
        Input::Action(action)
    }
}

impl From<Call> for Input {
    fn from(call: Call) -> Self {
        Input::Control(call)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalUpdate {
    pub resynced: bool,
    pub terminals: Vec<Terminal>,
    pub removed: Vec<String>,
    pub docs: Vec<(Option<String>, u64)>,
    pub seen: BTreeMap<String, u64>,
}

impl TerminalUpdate {
    pub fn from_changes(changes: &Changes, set: &TerminalSet) -> TerminalUpdate {
        let terminals = if changes.resynced {
            set.iter().cloned().collect()
        } else {
            changes
                .updated
                .iter()
                .chain(&changes.restarted)
                .filter_map(|a| set.get(a).cloned())
                .collect()
        };
        TerminalUpdate {
            resynced: changes.resynced,
            terminals,
            removed: changes.removed.iter().cloned().collect(),
            docs: changes
                .docs
                .iter()
                .filter(|(key, _)| key.name == DOCUMENT)
                .map(|(key, version)| (key.machine.clone(), *version))
                .collect(),
            seen: changes.seen.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Tick,
    Key {
        press: Press,
        terminal: bool,
    },
    Modifiers {
        mods: Mods,
        terminal: bool,
    },
    Connected,
    Lost,
    Terminals(TerminalUpdate),
    Machines(Vec<MachineView>),
    Core(CoreInfo),
    DocRead {
        machine: Option<String>,
        result: Result<DocGetResult, RpcError>,
    },
    DocWritten {
        machine: Option<String>,
        result: Result<DocSetResult, RpcError>,
    },
    Reply {
        token: Token,
        result: Result<Box<Terminal>, RpcError>,
    },
    Executed {
        token: Token,
        result: Result<ExecResult, RpcError>,
    },
    Read {
        token: Token,
        result: Result<ReadResult, RpcError>,
    },
    StreamClosed {
        address: String,
        reason: CloseReason,
    },
    WindowActive(bool),
    Geometry(Geometry),
    AgentOrder {
        rows: Vec<String>,
        order: Vec<String>,
    },
    CopyYanked(String),
    PopupRows(usize),
    PopupCursor(usize),
}

impl Event {
    pub fn key(press: impl Into<Press>, terminal: bool) -> Event {
        Event::Key {
            press: press.into(),
            terminal,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Launch {
    Space {
        space: String,
        name: String,
        folder: String,
        tab: String,
        tab_name: String,
        pane: String,
        focus: bool,
    },
    Tab {
        space: String,
        tab: String,
        name: String,
        pane: String,
        after: Option<String>,
    },
    Split {
        target: String,
        axis: Axis,
        pane: String,
        container: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Pending {
    Launch {
        machine: Option<String>,
        launch: Launch,
        answer: Option<CallId>,
    },
    Adopt(Orphan),
    Kill(String),
    CheckClosed {
        pane: String,
        address: String,
    },
    Keep(crate::peek::Keep),
    Navigate {
        address: String,
        pane: String,
        tab: Option<String>,
        direction: Direction,
    },
    Folders {
        opening: u64,
        lookup: folders::Lookup,
    },
    Park {
        pane: String,
        terminal: String,
        labelled: bool,
    },
    Seen(SeenWrite),
    Owner(String),
    Link {
        pane: String,
        local: bool,
        lookup: crate::links::Lookup,
    },
    LaunchFailed {
        code: i32,
    },
    Checkout {
        cwd: String,
        terminals: Vec<String>,
    },
    DeadSpaces {
        before: BTreeMap<String, Candidate>,
        paths: Vec<String>,
    },
}

#[derive(Clone, Debug)]
pub struct Model {
    pub(crate) world: World,
    pub(crate) view: View,
    pub(crate) mode: Mode,
    pub(crate) keymap: Keymap,
    pub(crate) attention: Attention,
    pub(crate) seen: SeenTracker,
    pub(crate) seen_failed: BTreeSet<String>,
    pub(crate) seen_restore: BTreeMap<String, SeenRecord>,
    pub(crate) home: String,
    pub(crate) now: f64,
    pub(crate) connected: bool,
    pub(crate) listed: bool,
    pub(crate) window_active: bool,
    pub(crate) geometry: Geometry,
    pub(crate) published_rows: Option<Vec<String>>,
    pub(crate) published_order: Option<Vec<String>>,
    pub(crate) pane_history: Vec<String>,
    pub(crate) close_to: Vec<(String, String)>,
    pub(crate) peek: Option<String>,
    pub(crate) review_back: Option<String>,
    pub(crate) machines_listed: bool,
    pub(crate) shell: String,
    pub(crate) local_name: Option<String>,
    pub(crate) navigator: BTreeMap<String, Option<String>>,
    pub(crate) owner: Owner,
    next_token: u64,
    pub(crate) pending: BTreeMap<Token, Pending>,
    pub(crate) busy: BTreeSet<String>,
    pub(crate) not_closed: BTreeSet<String>,
    pub(crate) closing: BTreeMap<String, bool>,
    pub(crate) births: BTreeMap<String, f64>,
    pub(crate) retry_at: BTreeMap<Option<String>, f64>,
    pub(crate) scan: bool,
    pub(crate) new_space: Option<NewSpace>,
    pub(crate) openings: u64,
    pub(crate) checks: BTreeMap<String, Check>,
    pub(crate) front: Front,
    checks_due: Option<f64>,
    pub(crate) dead_spaces: DeadSpaces,
    last_focus: Option<Focus>,
    last_saved: View,
    held: Option<Held>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    mods: Mods,
    terminal: bool,
    since: f64,
}

impl Held {
    fn due(&self) -> f64 {
        self.since + which_key::HOLD_DELAY
    }
}

impl Model {
    pub fn new(home: impl Into<String>) -> Model {
        Model::with_view(home, View::default())
    }

    pub fn with_view(home: impl Into<String>, mut view: View) -> Model {
        let seen_restore = std::mem::take(&mut view.seen);
        let mut last_saved = view.clone();
        last_saved.seen = seen_restore.clone();
        Model {
            world: World::new(),
            view,
            mode: Mode::Normal,
            keymap: Keymap::eli(),
            attention: Attention::default(),
            seen: SeenTracker::default(),
            seen_failed: BTreeSet::new(),
            seen_restore,
            home: home.into(),
            now: 0.0,
            connected: false,
            listed: false,
            window_active: true,
            geometry: Geometry::default(),
            published_rows: None,
            published_order: None,
            pane_history: Vec::new(),
            close_to: Vec::new(),
            peek: None,
            review_back: None,
            machines_listed: false,
            shell: "/bin/sh".into(),
            local_name: None,
            navigator: BTreeMap::new(),
            owner: Owner::default(),
            next_token: 0,
            pending: BTreeMap::new(),
            busy: BTreeSet::new(),
            not_closed: BTreeSet::new(),
            closing: BTreeMap::new(),
            births: BTreeMap::new(),
            retry_at: BTreeMap::new(),
            scan: false,
            new_space: None,
            openings: 0,
            checks: BTreeMap::new(),
            front: Front::default(),
            checks_due: None,
            dead_spaces: DeadSpaces::default(),
            last_focus: None,
            last_saved,
            held: None,
        }
    }

    pub fn set_local_name(&mut self, name: Option<String>) {
        self.local_name = name;
    }

    pub fn runs_here(&self, address: &str) -> bool {
        machine_of(address).is_none() && self.local_name.is_none()
    }

    pub fn local_name(&self) -> &str {
        self.local_name
            .as_deref()
            .unwrap_or(crate::machines::THIS_COMPUTER)
    }

    pub fn set_shell(&mut self, shell: impl Into<String>) {
        self.shell = shell.into();
    }

    pub fn set_dead_space_sweep(&mut self, every: f64) {
        self.dead_spaces.every = every;
    }

    pub fn set_keymap(&mut self, keymap: Keymap) {
        self.keymap = keymap;
    }

    pub fn set_front(&mut self, front: Front) {
        self.front = front;
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn mode(&self) -> &Mode {
        &self.mode
    }

    pub fn keymap(&self) -> &Keymap {
        &self.keymap
    }

    pub fn which_key(&self) -> Option<WhichKey> {
        let popup = match &self.mode {
            Mode::Prefix { keys, terminal, .. } => Some(which_key::prefix(
                &self.keymap,
                Context::normal(*terminal),
                keys,
            )),
            _ => self.held_shown().map(|(mods, terminal)| {
                which_key::held(&self.keymap, self.held_contexts(terminal), mods)
            }),
        };
        popup
            .map(|w| self.review_which_key(w))
            .filter(|w| !w.rows.is_empty())
    }

    pub fn which_key_armed(&self, mods: Mods, prefix: bool, terminal: bool) -> Option<WhichKey> {
        let ctrl_g = Press::new(Chord::ctrl('g'));
        let popup = match &self.mode {
            Mode::Prefix { keys, terminal } => {
                let mut keys = keys.clone();
                if prefix {
                    keys.push(ctrl_g);
                }
                let contexts = Context::normal(*terminal);
                which_key::prefix_armed(&self.keymap, contexts, &keys, mods)
            }
            _ if self.held_shown().is_some() => return self.which_key(),
            _ if prefix && !self.mode.holds_keyboard() => {
                which_key::prefix_armed(&self.keymap, Context::normal(terminal), &[ctrl_g], mods)
            }
            _ if which_key::shows_held(mods) => {
                which_key::held(&self.keymap, self.held_contexts(terminal), mods)
            }
            _ => return None,
        };
        Some(self.review_which_key(popup)).filter(|w| !w.rows.is_empty())
    }

    fn held_contexts(&self, terminal: bool) -> &'static [Context] {
        match self.mode {
            Mode::Popup(_) => &[Context::Popup],
            Mode::Copy(_) => &[Context::Copy],
            Mode::Normal | Mode::Prefix { .. } => Context::normal(terminal),
        }
    }

    pub fn held_shown(&self) -> Option<(Mods, bool)> {
        self.held
            .filter(|h| self.now >= h.due())
            .map(|h| (h.mods, h.terminal))
    }

    pub fn attention(&self) -> &Attention {
        &self.attention
    }

    pub fn now(&self) -> f64 {
        self.now
    }

    pub fn listed(&self) -> bool {
        self.connected && self.listed
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    pub fn geometry(&self) -> &Geometry {
        &self.geometry
    }

    pub fn folder_picker(&self) -> Option<&NewSpace> {
        self.new_space.as_ref()
    }

    pub fn active_space(&self) -> Option<&Space> {
        self.view.active_space(&self.world)
    }

    pub fn shown_tab(&self) -> Option<&Tab> {
        self.view.shown_tab(&self.world)
    }

    pub fn focused_pane(&self) -> Option<String> {
        self.view.focused(&self.world)
    }

    pub fn focused_terminal(&self) -> Option<&str> {
        let pane = self.focused_pane()?;
        self.world.address_of(&pane)
    }

    pub fn pane_rects(&self) -> Vec<(String, Rect)> {
        self.pane_rects_in(&self.geometry)
    }

    pub fn pane_rects_in(&self, geometry: &Geometry) -> Vec<(String, Rect)> {
        self.shown_tab()
            .map(|tab| geometry::blocks(self.view.shown_root(tab), geometry))
            .unwrap_or_default()
    }

    pub fn column_gaps(&self) -> usize {
        self.shown_tab().map_or(0, |tab| {
            geometry::gaps_along(self.view.shown_root(tab), herdr_shared::Axis::Column)
        })
    }

    pub fn launch_rect(&self, token: Token, area: impl Fn(usize) -> Rect) -> Option<Rect> {
        let Some(Pending::Launch { launch, .. }) = self.pending.get(&token) else {
            return None;
        };
        match launch {
            Launch::Space { .. } | Launch::Tab { .. } => Some(area(0)),
            Launch::Split {
                target,
                axis,
                pane,
                container,
            } => {
                let mut root = self.world.tab_of(target)?.root.clone();
                let block = herdr_shared::Node::block(pane.clone(), Content::terminal(""));
                if !root.split(target, *axis, block, container.clone()) {
                    return None;
                }
                let geometry = Geometry {
                    area: area(geometry::gaps_along(&root, herdr_shared::Axis::Column)),
                    ..self.geometry
                };
                geometry::blocks(&root, &geometry)
                    .into_iter()
                    .find(|(id, _)| id == pane)
                    .map(|(_, rect)| rect)
            }
        }
    }

    pub fn keyboard_terminal(&self) -> Option<&str> {
        self.peek.as_deref().or_else(|| self.focused_terminal())
    }

    pub fn visible_terminals(&self) -> Vec<String> {
        let mut shown = self
            .shown_tab()
            .map(|tab| self.view.shown_root(tab).addresses())
            .unwrap_or_default();
        if let Some(peek) = &self.peek
            && !shown.contains(peek)
        {
            shown.push(peek.clone());
        }
        shown
    }

    pub fn is_hidden_tab(&self, tab: &Tab) -> bool {
        tab.root.addresses().iter().any(|a| {
            self.world.is_agent(a) || self.world.terminal(a).is_some_and(crate::review::is_review)
        })
    }

    pub fn shown_tabs<'a>(&'a self, space: &'a Space) -> Vec<&'a Tab> {
        space
            .tabs
            .iter()
            .filter(|t| !self.is_hidden_tab(t))
            .collect()
    }

    pub fn agent_order(&self) -> Vec<String> {
        let placed: Vec<String> = self
            .world
            .tabs()
            .flat_map(|t| t.root.addresses())
            .filter(|a| self.world.is_agent(a))
            .collect();
        let Some(order) = &self.published_order else {
            return placed;
        };
        let mut out: Vec<String> = order
            .iter()
            .filter(|a| self.world.is_agent(a))
            .cloned()
            .collect();
        for a in placed {
            if !out.contains(&a) {
                out.push(a);
            }
        }
        out
    }

    pub(crate) fn root_agent(&self, address: &str) -> String {
        let mut at = address;
        for _ in 0..32 {
            let parent = self
                .world
                .terminal(at)
                .and_then(|t| crate::agents::parent_of(&self.world, t))
                .filter(|p| self.world.terminal(p).is_some_and(|t| t.is_live()));
            match parent {
                Some(p) => at = p,
                None => break,
            }
        }
        at.to_owned()
    }

    pub fn agent_rows(&self) -> Vec<String> {
        match &self.published_rows {
            Some(rows) => rows
                .iter()
                .filter(|a| self.world.is_agent(a))
                .cloned()
                .collect(),
            None => self.agent_order(),
        }
    }

    pub fn saved_view(&self) -> View {
        let mut view = self.view.clone();
        view.jumps = Default::default();
        view.seen = self.seen_restore.clone();
        for t in self.world.live() {
            if let Some(agent) = self.attention.get(&t.address)
                && agent.word.is_some()
            {
                view.seen.insert(
                    t.address.clone(),
                    SeenRecord {
                        word: agent.word.clone(),
                        seen: agent.seen,
                    },
                );
            }
        }
        view
    }

    pub fn step(&mut self, now: f64, input: impl Into<Input>) -> Effects {
        self.now = self.now.max(now);
        let before = self.before();
        let mut fx = Effects {
            list: Vec::new(),
            handled: true,
        };
        match input.into() {
            Input::Event(event) => self.event(event, &mut fx),
            Input::Action(action) => self.run(action, &mut fx),
            Input::Control(call) => self.control(call, &mut fx),
        }
        self.settle(&before, &mut fx);
        fx
    }

    pub(crate) fn token(&mut self) -> Token {
        self.next_token += 1;
        Token(self.next_token)
    }

    pub(crate) fn call(&mut self, fx: &mut Effects, request: Request, pending: Option<Pending>) {
        let token = self.token();
        if let Some(pending) = pending {
            self.pending.insert(token, pending);
        }
        fx.push(Effect::Call { token, request });
    }

    fn before(&self) -> Before {
        let mut before = Before::capture(&self.view, &self.world);
        before.agents = self
            .agent_order()
            .into_iter()
            .filter_map(|a| {
                let pane = self.world.pane_of(&a)?;
                let tab = self.world.tab_of(&pane)?.id.clone();
                Some((a, tab))
            })
            .collect();
        before.close_to = self.close_to.iter().map(|(_, to)| to.clone()).collect();
        before
    }

    pub(crate) fn edit(&mut self, intent: Intent, fx: &mut Effects) -> bool {
        let machine = intent_machine(&intent).map(str::to_owned);
        let Some(m) = self.world.machine_mut(machine.as_deref()) else {
            return false;
        };
        match m.mirror.edit(intent) {
            Ok(()) => {
                m.refresh();
                true
            }
            Err(EditError::NoEffect) => false,
            Err(EditError::Unavailable) => {
                fx.push(Effect::Toast(unavailable(m.mirror.layout())));
                false
            }
        }
    }

    pub(crate) fn layout_ready(&self, machine: Option<&str>, fx: &mut Effects) -> bool {
        if self.world.machine(machine).is_none() {
            return false;
        }
        match self.refused_on(machine) {
            None => true,
            Some(toast) => {
                fx.push(Effect::Toast(toast));
                false
            }
        }
    }

    fn refused_on(&self, machine: Option<&str>) -> Option<Toast> {
        let m = self.world.machine(machine)?;
        (*m.mirror.layout() != Layout::Ready)
            .then(|| self.login_or(machine, unavailable(m.mirror.layout())))
    }

    pub(crate) fn login_or(&self, machine: Option<&str>, toast: Toast) -> Toast {
        let needs_login = self
            .world
            .machine(machine)
            .and_then(|m| m.status.as_ref())
            .is_some_and(|v| v.state == MachineState::NeedsLogin);
        match machine {
            Some(name) if needs_login => Toast::login(name),
            _ => toast,
        }
    }

    pub fn edit_refused(&self, id: &str) -> Option<Toast> {
        self.refused_on(machine_of(id))
    }

    pub(crate) fn kill(&mut self, addresses: Vec<String>, fx: &mut Effects) {
        let world = &self.world;
        let targets = closed::close_targets(
            addresses,
            world.live(),
            |a| world.pane_of(a).is_some(),
            |_| false,
        );
        for terminal in targets {
            self.closing.insert(terminal.clone(), false);
            self.call(
                fx,
                Request::Kill(TerminalKill {
                    terminal: terminal.clone(),
                    ..Default::default()
                }),
                Some(Pending::Kill(terminal)),
            );
        }
    }

    pub(crate) fn launch(
        &mut self,
        machine: Option<String>,
        folder: &str,
        launch: Launch,
        argv: Vec<String>,
        answer: Option<CallId>,
        fx: &mut Effects,
    ) {
        if !self.layout_ready(machine.as_deref(), fx) {
            if let Some(id) = answer {
                answer_call(fx, id, Err("the layout can't take a new pane now".into()));
            }
            return;
        }
        let (space, tab) = match &launch {
            Launch::Space { space, tab, .. } | Launch::Tab { space, tab, .. } => {
                (space.clone(), tab.clone())
            }
            Launch::Split { target, .. } => {
                let tab = self.world.tab_of(target).map(|t| t.id.clone());
                let space = self.world.space_of(target).map(|s| s.id.clone());
                let (Some(space), Some(tab)) = (space, tab) else {
                    return;
                };
                (space, tab)
            }
        };
        let m = machine.as_deref();
        let env = [
            ("TERM", "xterm-256color"),
            ("COLORTERM", "truecolor"),
            ("TERM_PROGRAM", "herdr"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        let run = TerminalRun {
            argv,
            cwd: (!folder.is_empty()).then(|| folder.to_owned()),
            env,
            labels: labels::for_new_pane(local(&space, m), local(&tab, m)),
            keep: true,
            on: machine.clone(),
            ..Default::default()
        };
        self.call(
            fx,
            Request::Run(Box::new(run)),
            Some(Pending::Launch {
                machine,
                launch,
                answer,
            }),
        );
    }

    fn drop_answers(&mut self, fx: &mut Effects) {
        if let Some(ns) = &mut self.new_space {
            ns.waiting.clear();
        }
        for pending in self.pending.values_mut() {
            if let Pending::Launch { answer, .. } = pending
                && let Some(id) = answer.take()
            {
                answer_call(fx, id, Err("the connection to herdr-core dropped".into()));
            }
        }
    }

    fn event(&mut self, event: Event, fx: &mut Effects) {
        match event {
            Event::Tick => {
                self.checks_due = None;
                let next = self
                    .retry_at
                    .values()
                    .copied()
                    .chain(self.dead_spaces.due)
                    .chain(self.held.map(|h| h.due()))
                    .filter(|&due| due > self.now)
                    .reduce(f64::min);
                if let Some(due) = next {
                    fx.push(Effect::WakeAt(due));
                }
            }
            Event::Key { press, terminal } => {
                if let Some(held) = &mut self.held {
                    held.since = self.now;
                    fx.push(Effect::WakeAt(held.due()));
                }
                self.key(press, terminal, fx);
            }
            Event::Modifiers { mods, terminal } => self.modifiers(mods, terminal, fx),
            Event::Connected => {
                self.connected = true;
                self.listed = false;
                self.retry_at.clear();
                self.drop_answers(fx);
                self.pending.clear();
                self.busy.clear();
                self.closing.clear();
                self.seen = SeenTracker::default();
                self.seen_failed.clear();
                self.checks.clear();
                self.checks_due = None;
                for (_, m) in self.world.machines_mut() {
                    m.mirror.reconnected();
                    m.refresh();
                }
            }
            Event::Lost => {
                self.connected = false;
                self.listed = false;
                self.owners_lost();
                self.drop_answers(fx);
            }
            Event::Terminals(update) => self.terminals(update, fx),
            Event::Machines(list) => {
                self.machines_listed = true;
                self.world.set_machines(&list);
                self.scan = true;
            }
            Event::Core(core) => self.world.set_core(core),
            Event::DocRead { machine, result } => {
                let Some(m) = self.world.machine_mut(machine.as_deref()) else {
                    return;
                };
                m.mirror.finish_read(result);
                m.refresh();
                self.reported(machine, fx);
            }
            Event::DocWritten { machine, result } => {
                let Some(m) = self.world.machine_mut(machine.as_deref()) else {
                    return;
                };
                m.mirror.finish_write(result);
                m.refresh();
                self.reported(machine, fx);
            }
            Event::Reply { token, result } => self.reply(token, result, fx),
            Event::Executed { token, result } => self.executed(token, result, fx),
            Event::Read { token, result } => {
                if let Some(Pending::LaunchFailed { code }) = self.pending.remove(&token) {
                    let output = result.map(|r| r.text).unwrap_or_default();
                    fx.push(Effect::Toast(Toast::new(
                        Level::Error,
                        "Terminal failed to start",
                        closed::launch_failure_body(code, &output),
                    )));
                }
            }
            Event::StreamClosed { address, reason } => {
                if closed::stream_closed(&reason) {
                    let created = self.world.terminal(&address).map(|t| t.created_ms);
                    self.launch_failed(&address, &reason, created, fx);
                    if let Some(pane) = self.world.pane_of(&address) {
                        self.edit(Intent::RemovePane { pane }, fx);
                    }
                }
            }
            Event::WindowActive(active) => {
                self.window_active = active;
                if !active {
                    self.held = None;
                }
            }
            Event::Geometry(geometry) => self.geometry = geometry,
            Event::AgentOrder { rows, order } => {
                self.published_rows = Some(rows);
                self.published_order = Some(order);
            }
            Event::CopyYanked(address) => {
                if matches!(&self.mode, Mode::Copy(copy) if copy.address == address) {
                    self.close_mode(fx);
                }
            }
            Event::PopupRows(rows) => {
                if let Mode::Popup(mode::PopupState::List(list)) = &mut self.mode {
                    list.set_rows(rows);
                }
            }
            Event::PopupCursor(at) => match &mut self.mode {
                Mode::Popup(mode::PopupState::List(list)) => {
                    list.cursor = at.min(list.rows.saturating_sub(1));
                }
                Mode::Popup(mode::PopupState::Menu(menu)) => {
                    menu.cursor = at.min(menu.items.len().saturating_sub(1));
                }
                _ => {}
            },
        }
    }

    fn reported(&mut self, machine: Option<String>, fx: &mut Effects) {
        self.scan = true;
        let failing = self
            .world
            .machine(machine.as_deref())
            .is_some_and(|m| matches!(m.mirror.layout(), Layout::Unavailable(_)));
        if failing {
            let due = self.now + RETRY;
            self.retry_at.insert(machine, due);
            fx.push(Effect::WakeAt(due));
        } else {
            self.retry_at.remove(&machine);
        }
    }

    fn terminals(&mut self, update: TerminalUpdate, fx: &mut Effects) {
        let heard: Vec<String> = update
            .terminals
            .iter()
            .map(|t| t.address.clone())
            .chain(update.removed.iter().cloned())
            .collect();
        self.owners_heard(&heard, update.resynced);
        if update.resynced {
            self.world.replace_terminals(update.terminals);
            self.not_closed.clear();
            for (_, m) in self.world.machines_mut() {
                m.mirror.note_missed();
            }
            self.listed = true;
        } else {
            self.world
                .update_terminals(update.terminals, &update.removed);
        }
        for (machine, version) in update.docs {
            if let Some(m) = self.world.machine_mut(machine.as_deref()) {
                m.mirror.note_doc(version);
            }
        }
        let live: BTreeSet<&str> = self.world.live().map(|t| t.address.as_str()).collect();
        self.not_closed.retain(|a| !live.contains(a.as_str()));
        self.closing
            .retain(|a, answered| !*answered || live.contains(a.as_str()));
        self.seen.echoed(&update.seen, update.resynced);
        self.seen.retain(|a| live.contains(a));
        self.seen_failed.clear();
        self.scan = true;
        self.navigator_requests(update.resynced);
        self.open_requests(update.resynced, fx);

        let visible: BTreeSet<String> = if self.window_active {
            self.visible_terminals().into_iter().collect()
        } else {
            BTreeSet::new()
        };
        let (world, tracker) = (&self.world, &self.seen);
        let seen = world.live().map(|t| Seen {
            terminal: t,
            in_pane: world.pane_of(&t.address).is_some(),
            looking: visible.contains(&t.address),
            seen_turn: tracker.seen_turn(t),
        });
        let raises = self.attention.update(seen);
        let restore = std::mem::take(&mut self.seen_restore);
        for (address, record) in restore {
            if let Some(agent) = self.attention.get_mut(&address) {
                if agent.word == record.word {
                    agent.seen = record.seen;
                }
            } else if !self.reachable_for(&address) || !self.listed {
                self.seen_restore.insert(address, record);
            }
        }
        for raise in raises {
            if let Some(tab) = self
                .world
                .pane_of(&raise.terminal)
                .and_then(|p| self.world.tab_of(&p))
                .map(|t| t.id.clone())
            {
                self.view.unsettle(&tab);
            }
            fx.push(Effect::Alert(raise));
        }
    }

    pub fn alert_toast(
        &self,
        raise: &Raise,
        program_name: impl Fn(&str) -> String,
    ) -> Option<Toast> {
        if !raise.toast {
            return None;
        }
        let record = self.world.terminal(&raise.terminal);
        let name = record
            .and_then(|t| t.name.clone())
            .filter(|n| !n.is_empty())
            .or_else(|| {
                record
                    .and_then(|t| t.status.as_ref())
                    .map(|s| s.app.as_str())
                    .filter(|a| !a.is_empty())
                    .map(program_name)
            })
            .unwrap_or_else(|| "An agent".to_owned());
        let world = &self.world;
        let place = world.pane_of(&raise.terminal).and_then(|pane| {
            let (space, tab) = (world.space_of(&pane)?, world.tab_of(&pane)?);
            Some(format!(
                "{} / {}",
                world.space_name(space, &self.home),
                tab_name(space, tab)
            ))
        });
        let (title, level) = match raise.alert {
            Alert::Blocked => (format!("{name} needs you"), Level::Error),
            Alert::Done => (format!("{name} finished"), Level::Info),
        };
        Some(
            Toast::new(level, title, place.unwrap_or_default())
                .on_click(Action::FocusAgent(raise.terminal.clone())),
        )
    }

    fn reachable_for(&self, id: &str) -> bool {
        self.world
            .machine(machine_of(id))
            .is_some_and(|m| m.reachable())
    }

    fn reply(&mut self, token: Token, result: Result<Box<Terminal>, RpcError>, fx: &mut Effects) {
        let Some(pending) = self.pending.remove(&token) else {
            return;
        };
        match pending {
            Pending::Launch {
                machine,
                launch,
                answer,
            } => match result {
                Ok(record) => self.launched(machine, launch, *record, answer, fx),
                Err(error) => {
                    if let Some(id) = answer {
                        answer_call(fx, id, Err(error.message.clone()));
                    }
                    let toast = self.login_or(
                        machine.as_deref(),
                        Toast::new(Level::Error, "Couldn't start a terminal", error.message),
                    );
                    fx.push(Effect::Toast(toast));
                }
            },
            Pending::Kill(address) => match result {
                Ok(_) if self.world.is_live(&address) => {
                    self.closing.insert(address, true);
                }
                _ => {
                    self.closing.remove(&address);
                }
            },
            Pending::Adopt(orphan) => {
                self.busy.remove(&orphan.terminal);
                let Ok(record) = result else { return };
                if !adoption::adoptable(&record, &orphan)
                    || self.world.pane_of(&orphan.terminal).is_some()
                {
                    return;
                }
                if adoption::needs_keep(&record) {
                    self.call(
                        fx,
                        Request::Keep(TerminalKeep {
                            terminal: orphan.terminal.clone(),
                            keep: true,
                            ..Default::default()
                        }),
                        None,
                    );
                }
                let folder = adoption::folder(Some(&record), None, &self.home);
                let after = self.view.spaces.get(&orphan.space).cloned();
                let opener = after.clone().filter(|_| {
                    self.active_space().map(|s| s.id.as_str()) == Some(orphan.space.as_str())
                });
                let new_tab = orphan
                    .tab
                    .as_ref()
                    .is_none_or(|t| self.world.tab(t).is_none());
                if self.edit(orphan.intent(folder, after), fx)
                    && new_tab
                    && let Some(opener) = opener
                    && let Some(tab) = self
                        .world
                        .pane_of(&orphan.terminal)
                        .and_then(|p| self.world.tab_of(&p))
                        .map(|t| t.id.clone())
                        .filter(|t| *t != opener)
                {
                    self.view.opened_from(&tab, &opener);
                }
            }
            Pending::Park {
                pane,
                terminal,
                labelled,
            } => match result {
                Ok(_) if !labelled => self.call(
                    fx,
                    Request::Keep(TerminalKeep {
                        terminal: terminal.clone(),
                        keep: false,
                        ..Default::default()
                    }),
                    Some(Pending::Park {
                        pane,
                        terminal,
                        labelled: true,
                    }),
                ),
                Ok(_) => {
                    self.edit(Intent::RemovePane { pane }, fx);
                }
                Err(error) => fx.push(Effect::Toast(Toast::new(
                    Level::Error,
                    "Couldn't send it back",
                    error.message,
                ))),
            },
            Pending::CheckClosed { pane, address } => {
                self.busy.remove(&address);
                if closed::closed_by_lookup(result.as_deref()) {
                    if let Ok(record) = &result {
                        let reason = CloseReason {
                            reason: record.reason.clone(),
                            exit_code: record.exit_code,
                            finished_ms: record.finished_ms,
                            ..Default::default()
                        };
                        self.launch_failed(&address, &reason, Some(record.created_ms), fx);
                    }
                    self.edit(Intent::RemovePane { pane }, fx);
                } else {
                    self.not_closed.insert(address);
                }
            }
            Pending::Seen(write) => {
                if result.is_err() {
                    self.seen.failed(&write);
                    self.seen_failed.insert(write.terminal.clone());
                    if let Some(t) = self.world.terminal(&write.terminal) {
                        let seen_turn = self.seen.seen_turn(t);
                        if let Some(agent) = self.attention.get_mut(&write.terminal) {
                            agent.set_turn(t.turn, seen_turn);
                        }
                    }
                }
            }
            Pending::Keep(keep) => self.kept(keep, result, fx),
            Pending::Owner(address) => self.claimed(token, &address, result.is_ok()),
            Pending::Navigate { .. }
            | Pending::Folders { .. }
            | Pending::Link { .. }
            | Pending::LaunchFailed { .. }
            | Pending::Checkout { .. }
            | Pending::DeadSpaces { .. } => {}
        }
    }

    fn executed(&mut self, token: Token, result: Result<ExecResult, RpcError>, fx: &mut Effects) {
        let Some(pending) = self.pending.remove(&token) else {
            return;
        };
        match pending {
            Pending::Navigate {
                address,
                pane,
                tab,
                direction,
            } => self.navigated(address, pane, tab, direction, result, fx),
            Pending::Folders { opening, lookup } => {
                let output = match &result {
                    Ok(r) if r.succeeded() => r.stdout_text(),
                    _ => String::new(),
                };
                if let Some(ns) = self.new_space.as_mut().filter(|ns| ns.opening == opening) {
                    ns.answered(lookup, output);
                }
            }
            Pending::Link {
                pane,
                local,
                lookup,
            } => self.link_found(&pane, local, &lookup, result, fx),
            Pending::Checkout { cwd, terminals } => {
                let (checkout, repo) = checkouts::read(&result);
                self.checked(&cwd, &terminals, checkout, repo);
            }
            Pending::DeadSpaces { before, paths } => self.swept(before, &paths, &result, fx),
            Pending::Launch { .. }
            | Pending::Adopt(_)
            | Pending::Kill(_)
            | Pending::CheckClosed { .. }
            | Pending::Park { .. }
            | Pending::Seen(_)
            | Pending::Keep(_)
            | Pending::Owner(_)
            | Pending::LaunchFailed { .. } => {}
        }
    }

    fn launch_failed(
        &mut self,
        address: &str,
        reason: &CloseReason,
        created: Option<u64>,
        fx: &mut Effects,
    ) {
        let Some(born) = self.births.remove(address) else {
            return;
        };
        let ran = closed::ran_for(reason, created)
            .or_else(|| Duration::try_from_secs_f64(self.now - born).ok());
        let Some(code) = closed::launch_failure(reason, ran) else {
            return;
        };
        let read = TerminalRead {
            terminal: address.to_owned(),
            lines: 5,
            ..Default::default()
        };
        self.call(
            fx,
            Request::Read(read),
            Some(Pending::LaunchFailed { code }),
        );
    }

    fn sweep_dead_spaces(&mut self, fx: &mut Effects) {
        let sweep = match self.dead_spaces.due {
            Some(due) if self.now < due => return,
            Some(_) => true,
            None => false,
        };
        let next = self.now + self.dead_spaces.every;
        self.dead_spaces.due = Some(next);
        fx.push(Effect::WakeAt(next));
        let sweeping = self
            .pending
            .values()
            .any(|p| matches!(p, Pending::DeadSpaces { .. }));
        if !sweep || sweeping || self.refused_on(None).is_some() {
            return;
        }
        let shown = self.active_space().map(|s| s.id.clone());
        let before = dead_spaces::candidates(&self.world, shown.as_deref(), &self.home);
        if before.is_empty() {
            self.dead_spaces.none();
            return;
        }
        let paths = dead_spaces::paths(&before);
        self.call(
            fx,
            Request::Exec(dead_spaces::check(&paths)),
            Some(Pending::DeadSpaces { before, paths }),
        );
    }

    fn swept(
        &mut self,
        before: BTreeMap<String, Candidate>,
        paths: &[String],
        result: &Result<ExecResult, RpcError>,
        fx: &mut Effects,
    ) {
        let Some(exists) = dead_spaces::existing(paths, result) else {
            return;
        };
        let shown = self.active_space().map(|s| s.id.clone());
        let after = dead_spaces::candidates(&self.world, shown.as_deref(), &self.home);
        for (id, candidate) in self.dead_spaces.judge(before, &exists, &after) {
            let Some(name) = self
                .world
                .space(&id)
                .map(|s| self.world.space_name(s, &self.home))
            else {
                continue;
            };
            if self.close_space(&id, fx) {
                fx.push(Effect::Toast(Toast::new(
                    Level::Info,
                    format!("Closed space {name}"),
                    format!("Its folder no longer exists: {}", candidate.folders[0]),
                )));
            }
        }
    }

    fn share_seen(&mut self, fx: &mut Effects) {
        let looking: Vec<String> = if self.window_active {
            self.visible_terminals()
        } else {
            Vec::new()
        };
        let (world, failed) = (&self.world, &self.seen_failed);
        let writes = self.seen.look(
            looking
                .iter()
                .filter(|a| !failed.contains(*a))
                .filter_map(|a| world.terminal(a)),
        );
        for write in writes {
            if let Some(agent) = self.attention.get_mut(&write.terminal) {
                agent.set_turn(write.turn, Some(write.turn));
            }
            self.call(
                fx,
                Request::Label(TerminalLabel {
                    terminal: write.terminal.clone(),
                    labels: labels::for_seen(write.turn),
                    ..Default::default()
                }),
                Some(Pending::Seen(write)),
            );
        }
    }

    fn track_checkouts(&mut self, fx: &mut Effects) {
        let (world, checks) = (&self.world, &mut self.checks);
        checks.retain(|a, _| world.is_live(a));
        let mut todo: BTreeMap<(Option<String>, String), Vec<String>> = BTreeMap::new();
        for t in world.live() {
            let Some(cwd) = world.folder_of(&t.address) else {
                continue;
            };
            let machine = machine_of(&t.address);
            if !world.machine(machine).is_some_and(|m| m.reachable()) {
                continue;
            }
            let busy = checkouts::busy(t, &self.front);
            let last = checks.get(&t.address);
            if !checkouts::recheck(last, cwd, busy, self.window_active, self.now) {
                if let Some(last) = checks.get_mut(&t.address) {
                    last.busy = busy;
                }
                continue;
            }
            let repo = last.is_none_or(|l| l.cwd != cwd || l.repo);
            let check = Check {
                at: self.now,
                cwd: cwd.to_owned(),
                busy,
                repo,
            };
            checks.insert(t.address.clone(), check);
            todo.entry((machine.map(str::to_owned), cwd.to_owned()))
                .or_default()
                .push(t.address.clone());
        }
        for ((machine, cwd), terminals) in todo {
            if machine.is_none() && cwd == self.home {
                self.checked(&cwd, &terminals, None, false);
                continue;
            }
            let exec = MachineExec {
                argv: checkouts::argv(&cwd),
                on: machine,
                timeout: Some(checkouts::TIMEOUT),
                ..Default::default()
            };
            self.call(
                fx,
                Request::Exec(exec),
                Some(Pending::Checkout { cwd, terminals }),
            );
        }
        let now = self.now;
        let due = self
            .window_active
            .then(|| {
                self.checks
                    .values()
                    .filter_map(checkouts::due)
                    .filter(|&at| at > now)
                    .reduce(f64::min)
            })
            .flatten();
        if due != self.checks_due {
            self.checks_due = due;
            if let Some(at) = due {
                fx.push(Effect::WakeAt(at));
            }
        }
    }

    fn checked(
        &mut self,
        cwd: &str,
        terminals: &[String],
        checkout: Option<checkouts::Checkout>,
        repo: bool,
    ) {
        for address in terminals {
            let Some(check) = self.checks.get_mut(address).filter(|c| c.cwd == cwd) else {
                continue;
            };
            check.repo = repo;
            self.world.set_checkout(address, checkout.clone());
        }
    }

    fn navigated(
        &mut self,
        address: String,
        pane: String,
        tab: Option<String>,
        direction: Direction,
        result: Result<ExecResult, RpcError>,
        fx: &mut Effects,
    ) {
        let failed = match result {
            Err(error) => Some(error.message),
            Ok(r) if r.timed_out => Some(format!(
                "nvim took longer than {NAVIGATE_TIMEOUT} s and was stopped"
            )),
            Ok(r) if r.code == Some(0) => return,
            Ok(_) => None,
        };
        if let Some(why) = failed {
            fx.push(Effect::Toast(Toast::new(
                Level::Error,
                "Pane navigation failed",
                format!("Could not run nvim: {why}"),
            )));
            return;
        }
        self.call(
            fx,
            Request::Label(TerminalLabel {
                terminal: address.clone(),
                labels: [(EDITOR_LABEL.to_owned(), String::new())].into(),
                ..Default::default()
            }),
            None,
        );
        let same = self.focused_pane().as_deref() == Some(pane.as_str())
            && self.focused_terminal() == Some(address.as_str())
            && self.shown_tab().map(|t| &t.id) == tab.as_ref();
        if same {
            self.go(direction);
        }
    }

    fn navigator_requests(&mut self, resynced: bool) {
        let focused = self.focused_terminal().map(str::to_owned);
        let world = &self.world;
        self.navigator.retain(|a, _| world.is_live(a));
        let mut go = None;
        for t in world.live() {
            let token = t
                .label(NAVIGATOR_LABEL)
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            let Some(previous) = self.navigator.insert(t.address.clone(), token.clone()) else {
                continue;
            };
            if resynced || token.is_none() || token == previous {
                continue;
            }
            if focused.as_deref() != Some(t.address.as_str()) {
                continue;
            }
            go = token.as_deref().and_then(navigator_direction).or(go);
        }
        if let Some(direction) = go {
            self.go(direction);
        }
    }

    fn launched(
        &mut self,
        machine: Option<String>,
        launch: Launch,
        record: Terminal,
        answer: Option<CallId>,
        fx: &mut Effects,
    ) {
        let address = match machine.as_deref() {
            Some(m) if machine_of(&record.address) != Some(m) => qualify(&record.address, Some(m)),
            _ => record.address.clone(),
        };
        self.births.insert(address.clone(), self.now);
        let content = Content::terminal(address.clone());
        match launch {
            Launch::Space {
                space,
                name,
                folder,
                tab,
                tab_name,
                pane,
                focus,
            } => {
                let intent = Intent::NewSpace {
                    space: space.clone(),
                    name: name.clone(),
                    folder,
                    tab: tab.clone(),
                    tab_name,
                    pane: pane.clone(),
                    content,
                };
                let placed = self.edit(intent, fx);
                if placed {
                    self.view.recent.retain(|r| r.name != name);
                    if focus {
                        self.view.select_tab(&self.world, &tab);
                    }
                    self.view.focus(&tab, &pane);
                }
                self.launched_space(&space, &tab, &address, placed, answer, fx);
            }
            Launch::Tab {
                space,
                tab,
                name,
                pane,
                after,
            } => {
                let intent = Intent::NewTab {
                    space,
                    tab: tab.clone(),
                    name,
                    pane: pane.clone(),
                    content,
                    after,
                };
                if self.edit(intent, fx) {
                    self.view.select_tab(&self.world, &tab);
                    self.view.focus(&tab, &pane);
                }
            }
            Launch::Split {
                target,
                axis,
                pane,
                container,
            } => {
                let intent = Intent::Split {
                    target,
                    axis,
                    pane: pane.clone(),
                    content,
                    container,
                };
                if self.edit(intent, fx)
                    && let Some(tab) = self.world.tab_of(&pane).map(|t| t.id.clone())
                {
                    self.view.unzoom(&tab);
                    self.view.focus(&tab, &pane);
                }
            }
        }
    }

    fn key(&mut self, press: Press, terminal: bool, fx: &mut Effects) {
        let reset = Chord::new(
            Key::Escape,
            Mods {
                cmd: false,
                ctrl: true,
                alt: true,
                shift: true,
            },
        );
        if press.matches(&reset) {
            self.close_mode(fx);
            self.run(Action::App(AppCommand::Reset), fx);
            return;
        }
        match std::mem::take(&mut self.mode) {
            Mode::Normal => match self.keymap.lookup_in(Context::normal(terminal), &[press]) {
                Lookup::Action(action) => {
                    let action = action.clone();
                    self.run_key(action, fx);
                }
                Lookup::Pending => self.wait_for_more(vec![press], terminal),
                Lookup::Program | Lookup::None => fx.handled = false,
            },
            Mode::Prefix { .. } if press.matches(&Chord::new(Key::Escape, Mods::default())) => {}
            Mode::Prefix { mut keys, .. } => {
                keys.push(press);
                match self.keymap.lookup_in(Context::normal(terminal), &keys) {
                    Lookup::Action(action) => {
                        let action = action.clone();
                        self.run_key(action, fx);
                    }
                    Lookup::Pending => self.wait_for_more(keys, terminal),
                    Lookup::Program | Lookup::None
                        if press.matches(&Chord::plain(Key::Backspace)) =>
                    {
                        keys.truncate(keys.len().saturating_sub(2));
                        if !keys.is_empty() {
                            self.wait_for_more(keys, terminal);
                        }
                    }
                    Lookup::Program | Lookup::None => {}
                }
            }
            Mode::Popup(state) => {
                let jump = matches!(state, mode::PopupState::Jump(_));
                let typing = matches!(
                    state,
                    mode::PopupState::List(_) | mode::PopupState::Prompt(_)
                );
                let action = self
                    .bound(Context::Popup, press)
                    .or_else(|| press.first(|chord| mode::popup_key(&state, chord)));
                self.mode = Mode::Popup(state);
                match action.or_else(|| (!jump).then(|| self.global_key(press)).flatten()) {
                    Some(action) => self.run(action, fx),
                    None => fx.handled = !typing,
                }
            }
            Mode::Copy(state) => {
                self.mode = Mode::Copy(state);
                if let Some(action) = self
                    .bound(Context::Copy, press)
                    .or_else(|| press.first(mode::copy_key))
                {
                    self.run(action, fx);
                    return;
                }
                if let Some(key) = mode::vim_key(press)
                    && self.copy_key(key, fx)
                {
                    return;
                }
                if let Some(action) = self.global_key(press) {
                    self.run(action, fx);
                }
            }
        }
    }

    fn run_key(&mut self, action: Action, fx: &mut Effects) {
        let action = match action {
            Action::TabClose | Action::PaneClose if self.peek.is_some() => Action::ClosePeek,
            action => self.review_key(action),
        };
        self.run(action, fx);
    }

    fn bound(&self, context: Context, press: Press) -> Option<Action> {
        match self.keymap.lookup_in(&[context], &[press]) {
            Lookup::Action(action) => Some(action.clone()),
            _ => None,
        }
    }

    fn global_key(&self, press: Press) -> Option<Action> {
        match self.keymap.lookup_in(Context::normal(false), &[press]) {
            Lookup::Action(Action::TabClose | Action::PaneClose) => Some(match self.mode {
                Mode::Copy(_) => Action::Copy(crate::action::CopyAction::Quit),
                _ => Action::Popup(crate::action::PopupAction::Close),
            }),
            Lookup::Action(action) => Some(action.clone()),
            Lookup::Program | Lookup::Pending | Lookup::None => None,
        }
    }

    fn wait_for_more(&mut self, keys: Vec<Press>, terminal: bool) {
        self.mode = Mode::Prefix { keys, terminal };
    }

    fn modifiers(&mut self, mods: Mods, terminal: bool, fx: &mut Effects) {
        if !which_key::shows_held(mods) {
            self.held = None;
            return;
        }
        let since = match self.held {
            Some(held) if self.now >= held.due() => held.since,
            _ => self.now,
        };
        let held = Held {
            mods,
            terminal,
            since,
        };
        if self.now < held.due() {
            fx.push(Effect::WakeAt(held.due()));
        }
        self.held = Some(held);
    }

    pub(crate) fn close_mode(&mut self, fx: &mut Effects) {
        if let Mode::Copy(copy) = std::mem::take(&mut self.mode) {
            fx.push(Effect::Terminal {
                address: copy.address,
                command: TerminalCommand::CopyEnd,
            });
        }
    }

    fn settle(&mut self, before: &Before, fx: &mut Effects) {
        self.view.reconcile(&self.world, before);
        if !self.close_to(before) {
            self.close_focus(before);
        }
        self.landed(before, fx);
        self.focus_requests(before);
        if self.peek.as_ref().is_some_and(|a| !self.world.is_live(a)) {
            self.peek = None;
        }
        if let Mode::Copy(copy) = &self.mode
            && (!self.world.is_live(&copy.address)
                || self.keyboard_terminal() != Some(copy.address.as_str()))
        {
            self.close_mode(fx);
        }
        self.pin();
        self.record_close_to();
        if let Some(pane) = self.focused_pane() {
            geometry::remember(&mut self.pane_history, &pane);
        }
        let world = &self.world;
        self.pane_history
            .retain(|p| world.node(p).is_some() || !world.loaded_for(p));
        let shown = self.shown_tab().map(|t| t.id.clone());
        self.view.jumps.shown(shown.as_deref(), self.now);
        if self.window_active {
            let visible = self.visible_terminals();
            self.attention.mark_seen(visible.iter().map(String::as_str));
        }
        let focus = if self.mode.holds_keyboard() {
            Focus::Popup
        } else if self.peek.is_some() {
            Focus::Peek
        } else {
            self.focused_pane().map_or(Focus::None, Focus::Pane)
        };
        if self.last_focus.as_ref() != Some(&focus) {
            self.last_focus = Some(focus.clone());
            fx.push(Effect::Focus(focus));
        }
        if self.connected {
            if self.listed {
                self.share_seen(fx);
                self.track_checkouts(fx);
            }
            self.pump(fx);
            if self.listed && std::mem::take(&mut self.scan) {
                self.adopt_and_check(fx);
            }
            if self.listed {
                self.sweep_dead_spaces(fx);
            }
        }
        let saved = self.saved_view();
        if saved != self.last_saved {
            self.last_saved = saved;
            fx.push(Effect::SaveView);
        }
    }

    fn pin(&mut self) {
        let Some(space) = self.view.active_space(&self.world) else {
            return;
        };
        let space_id = space.id.clone();
        let Some(tab) = self.view.selected_tab(&self.world, space) else {
            return;
        };
        let tab_id = tab.id.clone();
        let pane = self.view.focused_in(tab);
        let waiting = self
            .view
            .active
            .as_deref()
            .is_some_and(|a| a != space_id && !self.world.loaded_for(a));
        if !waiting {
            self.view.active = Some(space_id.clone());
            let machine = machine_of(&space_id).unwrap_or_default().to_owned();
            self.view.machine_spaces.insert(machine, space_id.clone());
        }
        self.view.spaces.insert(space_id, tab_id.clone());
        if let Some(pane) = pane {
            let v = self.view.tabs.entry(tab_id).or_default();
            if v.focused.is_none() {
                v.focused = Some(pane);
            }
        }
    }

    fn close_focus(&mut self, before: &Before) {
        let Some(space_id) = before.active.as_deref() else {
            return;
        };
        if self.active_space().map(|s| s.id.as_str()) != Some(space_id) {
            return;
        }
        let Some(closed) = before.selected.get(space_id) else {
            return;
        };
        let Some(space) = self.world.space(space_id) else {
            return;
        };
        if space.tab(closed).is_some() {
            return;
        }
        if let Some(opener) = before.openers.get(closed)
            && space.tab(opener).is_some()
            && !self.view.settled(opener)
        {
            let opener = opener.clone();
            self.view.select_tab(&self.world, &opener);
            return;
        }
        if before.agents.iter().any(|(_, tab)| tab == closed) {
            let order = &before.agents;
            let at = order
                .iter()
                .rposition(|(_, tab)| tab == closed)
                .unwrap_or(0);
            let next = (1..=order.len())
                .map(|i| &order[(at + i) % order.len()])
                .find(|(a, tab)| {
                    tab != closed && self.world.pane_of(a).is_some() && self.world.is_agent(a)
                })
                .map(|(a, _)| a.clone());
            if let Some(pane) = next.and_then(|a| self.world.pane_of(&a)) {
                self.view.focus_pane(&self.world, &pane);
                return;
            }
        }
        let Some((_, tabs)) = before.spaces.iter().find(|(id, _)| id == space_id) else {
            return;
        };
        let at = tabs.iter().position(|t| t == closed).unwrap_or(0);
        let target = tabs[..at]
            .iter()
            .rev()
            .chain(&tabs[at + 1..])
            .find(|id| {
                space
                    .tab(id)
                    .is_some_and(|t| !self.view.settled(id) && !self.is_hidden_tab(t))
            })
            .cloned();
        if let Some(target) = target {
            self.view.select_tab(&self.world, &target);
        }
    }

    fn close_to(&mut self, before: &Before) -> bool {
        let Some(closed) = before
            .active
            .as_ref()
            .and_then(|space| before.selected.get(space))
        else {
            return false;
        };
        if self.world.tab(closed).is_some() || !self.world.loaded_for(closed) {
            return false;
        }
        let world = &self.world;
        before
            .close_to
            .iter()
            .find_map(|to| world.pane_of(to))
            .is_some_and(|pane| self.view.focus_pane(world, &pane))
    }

    fn record_close_to(&mut self) {
        let kept = std::mem::take(&mut self.close_to);
        let world = &self.world;
        let Some(tab) = self.shown_tab() else {
            return;
        };
        let record = tab
            .root
            .terminals()
            .into_iter()
            .filter_map(|n| {
                let address = n.terminal()?;
                let to = match world.terminal(address) {
                    Some(t) => {
                        let machine = machine_of(address);
                        qualify(local(labels::close_to(&t.labels)?, machine), machine)
                    }
                    None => kept.iter().find(|(a, _)| a == address)?.1.clone(),
                };
                Some((address.to_owned(), to))
            })
            .collect();
        self.close_to = record;
    }

    fn focus_requests(&mut self, before: &Before) {
        let Some(shown) = before
            .active
            .as_ref()
            .and_then(|space| before.selected.get(space))
        else {
            return;
        };
        let world = &self.world;
        let pane = world.terminals().find_map(|terminal| {
            let old = before.focus_from.get(&terminal.address)?;
            let new = terminal.labels.get(labels::FOCUS_FROM)?;
            if old == new {
                return None;
            }
            let machine = machine_of(&terminal.address);
            let from = qualify(
                local(labels::focus_from(&terminal.labels)?, machine),
                machine,
            );
            world
                .pane_of(&from)
                .and_then(|p| world.tab_of(&p))
                .is_some_and(|t| t.id == *shown)
                .then(|| world.pane_of(&terminal.address))?
        });
        if let Some(pane) = pane {
            self.view.focus_pane(world, &pane);
        }
    }

    fn landed(&mut self, before: &Before, fx: &mut Effects) {
        let world = &self.world;
        let known: BTreeSet<&str> = before
            .spaces
            .iter()
            .flat_map(|(_, tabs)| tabs.iter().map(String::as_str))
            .collect();
        let shown = before
            .active
            .as_ref()
            .and_then(|space| before.selected.get(space));
        let mut renames = Vec::new();
        let mut focus = None;
        for tab in world.tabs() {
            let machine = machine_of(&tab.id);
            if known.contains(tab.id.as_str())
                || !before.loaded.contains(&machine.map(str::to_owned))
            {
                continue;
            }
            for pane in tab.root.panes() {
                let Some(terminal) = pane.terminal().and_then(|a| world.terminal(a)) else {
                    continue;
                };
                if let Some(name) = labels::tab_name(&terminal.labels)
                    && tab.name.is_empty()
                {
                    renames.push((tab.id.clone(), name.to_owned()));
                }
                let from = labels::focus_from(&terminal.labels)
                    .map(|from| qualify(local(from, machine), machine));
                if focus.is_none()
                    && let Some(shown) = shown
                    && from
                        .and_then(|from| world.pane_of(&from))
                        .and_then(|p| world.tab_of(&p))
                        .is_some_and(|t| t.id == *shown)
                {
                    focus = Some((pane.id.clone(), shown.clone()));
                }
            }
        }
        for (tab, name) in renames {
            self.edit(Intent::RenameTab { tab, name }, fx);
        }
        if let Some((pane, opener)) = focus
            && self.view.focus_pane(&self.world, &pane)
            && let Some(tab) = self.world.tab_of(&pane).map(|t| t.id.clone())
        {
            self.view.opened_from(&tab, &opener);
        }
    }

    fn pump(&mut self, fx: &mut Effects) {
        let now = self.now;
        for (key, m) in self.world.machines_mut() {
            if !m.reachable() || self.retry_at.get(key).is_some_and(|due| now < *due) {
                continue;
            }
            if let Some(round) = m.mirror.next_round() {
                fx.push(Effect::Doc {
                    machine: key.clone(),
                    round,
                });
            }
        }
    }

    fn adopt_and_check(&mut self, fx: &mut Effects) {
        let world = &self.world;
        let ready = |machine: Option<&str>| {
            world.machine(machine).is_some_and(|m| {
                m.reachable() && *m.mirror.layout() == Layout::Ready && m.shown().is_some()
            })
        };
        let launching: BTreeSet<String> = self
            .pending
            .values()
            .filter_map(|p| match p {
                Pending::Launch {
                    launch: Launch::Space { tab, .. } | Launch::Tab { tab, .. },
                    ..
                } => Some(tab.clone()),
                Pending::Launch {
                    launch: Launch::Split { target, .. },
                    ..
                } => world.tab_of(target).map(|t| t.id.clone()),
                Pending::Keep(keep) => Some(keep.tab.clone()),
                _ => None,
            })
            .collect();
        let orphans: Vec<Orphan> = adoption::orphans(
            world.live(),
            |a| world.pane_of(a).is_some(),
            ready,
            |a| self.busy.contains(a) || self.closing.contains_key(a),
        )
        .into_iter()
        .filter(|o| o.tab.as_ref().is_none_or(|t| !launching.contains(t)))
        .collect();
        let now = self.now;
        let mut missing = Vec::new();
        for (key, m) in world.machines() {
            if !ready(key.as_deref()) {
                continue;
            }
            let Some(doc) = m.shown() else { continue };
            let just_born = |a: &str| {
                self.births
                    .get(a)
                    .is_some_and(|at| now - at < closed::BIRTH_GRACE.as_secs_f64())
            };
            missing.extend(
                closed::missing(doc, |a| world.is_live(a), just_born)
                    .into_iter()
                    .filter(|(_, a)| !self.busy.contains(a) && !self.not_closed.contains(a)),
            );
        }
        for orphan in orphans {
            self.busy.insert(orphan.terminal.clone());
            let terminal = orphan.terminal.clone();
            self.call(
                fx,
                Request::Get(TerminalGet {
                    terminal,
                    ..Default::default()
                }),
                Some(Pending::Adopt(orphan)),
            );
        }
        for (pane, address) in missing {
            self.busy.insert(address.clone());
            self.call(
                fx,
                Request::Get(TerminalGet {
                    terminal: address.clone(),
                    ..Default::default()
                }),
                Some(Pending::CheckClosed { pane, address }),
            );
        }
        let memory = closed::BIRTH_MEMORY.as_secs_f64();
        self.births.retain(|_, at| now - *at < memory);
    }
}

fn navigator_direction(token: &str) -> Option<Direction> {
    let mut parts = token.split(':');
    let digits =
        |p: Option<&str>| p.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    if !digits(parts.next()) || !digits(parts.next()) {
        return None;
    }
    let direction = Direction::parse(parts.next()?)?;
    parts.next().is_none().then_some(direction)
}

fn unavailable(layout: &Layout) -> Toast {
    let why = match layout {
        Layout::Unavailable(why) | Layout::Blocked(why) | Layout::Undecodable(why) => why.clone(),
        Layout::Loading => "not read yet".into(),
        Layout::Ready => String::new(),
    };
    Toast::new(Level::Warning, "Layout unavailable", why)
}

fn intent_machine(intent: &Intent) -> Option<&str> {
    let id = match intent {
        Intent::NewSpace { space, .. } | Intent::NewTab { space, .. } => space,
        Intent::Split { target, .. } => target,
        Intent::RemovePane { pane }
        | Intent::RenamePane { pane, .. }
        | Intent::SwapPanes { pane, .. }
        | Intent::MovePane { pane, .. } => pane,
        Intent::CloseTab { tab } | Intent::RenameTab { tab, .. } | Intent::MoveTab { tab, .. } => {
            tab
        }
        Intent::CloseSpace { space }
        | Intent::RenameSpace { space, .. }
        | Intent::MoveSpace { space, .. } => space,
        Intent::Resize { sizes } => &sizes.first()?.0,
        Intent::Adopt(adopt) => &adopt.space,
    };
    machine_of(id)
}
