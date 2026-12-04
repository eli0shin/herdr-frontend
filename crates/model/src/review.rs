//! The review view (`feature-inventory.md` §13, `cfg/mods/navigator-status/review-view.js`):
//! Eli's review TUI (`review`) as a view of the window instead of a tab to hunt for.
//!
//! - There is one review terminal per machine: a live terminal labeled [`REVIEW_LABEL`].
//! - `cmd-r` focuses the review of the machine this screen reviewed last
//!   ([`Model::review_machine`]), else of the shown space's machine. On the review, `cmd-r`
//!   goes back to the terminal it came from, if that still runs.
//! - On the review, the machine filter's key (`ctrl-g /`) opens "Review on" instead: this
//!   computer and each machine the core has ([`machine_rows`]). Picking one shows its review.
//! - With none running on the machine, a review starts in a new tab named "review", running
//!   [`REVIEW_ARGV`]: the terminal labels itself, runs `review`, and ends when `review` quits, so
//!   the next press starts a fresh one and no shell is left behind. It lives in a space because
//!   `review` opens its Review and Diff tabs in the space and folder it runs in: the shown space
//!   when it is on that machine, else the space last shown there, else its first space, else a
//!   new space in its home folder.
//! - Its tab stays out of the tab bar and the tab keys ([`Model::is_hidden_tab`]). A review
//!   started by hand isn't labeled and stays an ordinary tab.

use herdr_proto::Terminal;
use herdr_shared::machine_of;

use crate::action::{Action, Popup};
use crate::effect::Effects;
use crate::help;
use crate::machines::{self, Line};
use crate::model::{Model, REVIEW_LABEL};
use crate::which_key::{What, WhichKey};

/// The review tab's name.
pub const REVIEW_NAME: &str = "review";

/// What the review terminal runs: it labels itself, runs `review`, then ends itself.
pub const REVIEW_ARGV: [&str; 3] = [
    "/bin/sh",
    "-c",
    "hc label \"$HC_TERMINAL_ID\" dotfiles.review=1 >/dev/null 2>&1; review; hc kill \"$HC_TERMINAL_ID\"",
];

/// Whether a terminal is a running review: live, with a non-empty [`REVIEW_LABEL`].
pub fn is_review(t: &Terminal) -> bool {
    t.is_live() && t.label(REVIEW_LABEL).is_some_and(|v| !v.is_empty())
}

/// One row of "Review on".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineRow {
    /// `None` for this computer.
    pub machine: Option<String>,
    pub label: String,
    /// Its status dot.
    pub line: Line,
    /// The machine whose review is shown, else the one `cmd-r` would show.
    pub current: bool,
}

/// "Review on"'s rows: this computer, then each machine the connected core has (by name, as
/// their spaces are), as the machine filter lists them.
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

/// Where "Review on"'s cursor starts: on the current machine.
pub fn machine_cursor(rows: &[MachineRow]) -> usize {
    rows.iter().position(|r| r.current).unwrap_or(0)
}

impl Model {
    /// The focused pane's terminal, when it is a running review.
    pub fn focused_review(&self) -> Option<&str> {
        self.focused_terminal()
            .filter(|a| self.world.terminal(a).is_some_and(is_review))
    }

    /// Whether the keyboard is on the review: its pane is focused and no peek is open.
    pub fn on_review(&self) -> bool {
        self.peek.is_none() && self.focused_review().is_some()
    }

    /// What a key's action does where the keyboard is: on the review, the machine filter's key
    /// opens "Review on".
    pub(crate) fn review_key(&self, action: Action) -> Action {
        match action {
            Action::Open(Popup::AgentMachines) if self.on_review() => Action::Open(Popup::ReviewOn),
            action => action,
        }
    }

    /// The which-key popup as keys run here: on the review, the machine filter's key reads
    /// "Review on" ([`Model::review_key`]).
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

    /// The machine `cmd-r` shows the review of (`None` is this computer): the one this screen
    /// reviewed last while the core still has it, else the shown space's.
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

    /// Whether the machine reviewed last is one the world doesn't know yet because no
    /// `machine.list` has arrived (right after a start): `cmd-r` falls back without forgetting it.
    fn reviewed_unknown_yet(&self) -> bool {
        !self.machines_listed
            && self
                .view
                .reviewed
                .as_deref()
                .is_some_and(|name| !name.is_empty() && self.world.machine(Some(name)).is_none())
    }

    /// `cmd-r` (`navigator-status.review`): back from the review, else the review of
    /// [`Model::review_machine`], started when none runs there.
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

    /// Shows `machine`'s review ("Review on"'s pick, and `cmd-r`), or starts one there, and
    /// remembers the machine as the one reviewed. Coming from another terminal, `cmd-r` goes back
    /// there; from a review, it still goes back where that review was opened from.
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

    /// A new review on `machine`: a tab after the selected one in the shown space when it is on
    /// that machine, else in the space last shown there, else in its first space; with none, a
    /// new space in its home folder.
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

    /// Focuses a terminal's pane, showing its tab and space (`pane.focus {terminal}`); nothing
    /// for one without a pane.
    fn focus_terminal(&mut self, address: &str) {
        if let Some(pane) = self.world.pane_of(address) {
            self.view.focus_pane(&self.world, &pane);
        }
    }
}
