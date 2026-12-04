use herdr_proto::Terminal;
use herdr_shared::machine_of;

use crate::action::{Action, Popup};
use crate::effect::Effects;
use crate::help;
use crate::machines::{self, Line};
use crate::model::{Model, REVIEW_LABEL};
use crate::which_key::{What, WhichKey};

pub const REVIEW_NAME: &str = "review";

pub const REVIEW_ARGV: [&str; 3] = [
    "/bin/sh",
    "-c",
    "hc label \"$HC_TERMINAL_ID\" dotfiles.review=1 >/dev/null 2>&1; review; hc kill \"$HC_TERMINAL_ID\"",
];

pub fn is_review(t: &Terminal) -> bool {
    t.is_live() && t.label(REVIEW_LABEL).is_some_and(|v| !v.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineRow {
    pub machine: Option<String>,
    pub label: String,
    pub line: Line,
    pub current: bool,
}

pub fn machine_rows(m: &Model) -> Vec<MachineRow> {
    let current = m
        .focused_review()
        .map(|t| machine_of(t).map(str::to_owned))
        .unwrap_or_else(|| m.review_machine());
    let mut rows = vec![MachineRow {
        machine: None,
        label: m.local_name().to_owned(),
        line: if m.connected { Line::Up } else { Line::Down },
        current: current.is_none(),
    }];
    rows.extend(m.world.machines().filter_map(|(key, machine)| {
        let name = key.clone()?;
        Some(MachineRow {
            label: name.clone(),
            line: machine
                .status
                .as_ref()
                .map_or(Line::Down, |s| machines::line(&s.state)),
            current: current.as_deref() == Some(name.as_str()),
            machine: Some(name),
        })
    }));
    rows
}

pub fn machine_cursor(rows: &[MachineRow]) -> usize {
    rows.iter().position(|r| r.current).unwrap_or(0)
}

impl Model {
    pub fn focused_review(&self) -> Option<&str> {
        self.focused_terminal()
            .filter(|a| self.world.terminal(a).is_some_and(is_review))
    }

    pub fn on_review(&self) -> bool {
        self.peek.is_none() && self.focused_review().is_some()
    }

    pub(crate) fn review_key(&self, action: Action) -> Action {
        match action {
            Action::Open(Popup::AgentMachines) if self.on_review() => Action::Open(Popup::ReviewOn),
            action => action,
        }
    }

    pub(crate) fn review_which_key(&self, mut popup: WhichKey) -> WhichKey {
        if self.mode.holds_keyboard() {
            return popup;
        }
        for row in &mut popup.rows {
            if let What::Run { action, title } = &mut row.what {
                let here = self.review_key(action.clone());
                if here != *action {
                    *title = help::title(&here);
                    *action = here;
                }
            }
        }
        popup
    }

    pub fn review_machine(&self) -> Option<String> {
        match self.view.reviewed.as_deref() {
            Some("") => None,
            Some(name) if self.world.machine(Some(name)).is_some() => Some(name.to_owned()),
            _ => self
                .active_space()
                .and_then(|s| machine_of(&s.id))
                .map(str::to_owned),
        }
    }

    fn reviewed_unknown_yet(&self) -> bool {
        !self.machines_listed
            && self
                .view
                .reviewed
                .as_deref()
                .is_some_and(|name| !name.is_empty() && self.world.machine(Some(name)).is_none())
    }

    pub(crate) fn review(&mut self, fx: &mut Effects) {
        if self.focused_review().is_some() {
            if let Some(back) = self.review_back.clone()
                && self.world.is_live(&back)
            {
                self.focus_terminal(&back);
            }
            return;
        }
        let saved = self.view.reviewed.clone();
        let keep = self.reviewed_unknown_yet();
        let machine = self.review_machine();
        self.review_on(machine, fx);
        if keep {
            self.view.reviewed = saved;
        }
    }

    pub(crate) fn review_on(&mut self, machine: Option<String>, fx: &mut Effects) {
        self.view.reviewed = Some(machine.clone().unwrap_or_default());
        let review = self
            .world
            .live()
            .find(|t| is_review(t) && machine_of(&t.address) == machine.as_deref())
            .map(|t| t.address.clone());
        if self.focused_review().is_none() {
            self.review_back = self.focused_terminal().map(str::to_owned);
        }
        match review {
            Some(review) => self.focus_terminal(&review),
            None => self.start_review(machine, fx),
        }
    }

    fn start_review(&mut self, machine: Option<String>, fx: &mut Effects) {
        let m = machine.as_deref();
        let on = |id: &str| machine_of(id) == m;
        let space = self
            .active_space()
            .filter(|s| on(&s.id))
            .or_else(|| {
                let last = self.view.machine_spaces.get(m.unwrap_or_default())?;
                self.world.space(last).filter(|s| on(&s.id))
            })
            .or_else(|| self.world.spaces().find(|s| on(&s.id)))
            .map(|s| s.id.clone());
        let argv = REVIEW_ARGV.iter().map(|a| (*a).to_owned()).collect();
        match space {
            Some(space) => self.new_tab_running(Some(&space), REVIEW_NAME, argv, fx),
            None => self.new_space_running(machine, None, REVIEW_NAME, argv, fx),
        }
    }

    fn focus_terminal(&mut self, address: &str) {
        if let Some(pane) = self.world.pane_of(address) {
            self.view.focus_pane(&self.world, &pane);
        }
    }
}
