//! `HERDR_FRONTEND_IOS_TRACE=1`: the host prints, on stderr, how long the core's connection
//! takes to come back after a return to the app or a network change, to measure on a device
//! (`docs/research/durable-transport.md` §10). Each line is `trace <ms> <what>`, `ms` from the
//! moment the measurement started: the core connected, every shown pane attached, and each pane
//! repainted (a new screen from the core), for a few seconds after. Going to the background
//! starts one too, so the core being let go shows how long the background task lasted. Off, it
//! costs a branch a frame.

use std::sync::OnceLock;
use std::time::Instant;

use herdr_frontend::State;
use herdr_frontend::state::{Attach, Status};

/// How long after it starts a measurement follows the panes' repaints.
const FOLLOW_SECS: f64 = 8.0;

/// Whether tracing is on.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HERDR_FRONTEND_IOS_TRACE").is_some())
}

/// One measurement: since when, and what it has seen.
#[derive(Default)]
pub(crate) struct Trace {
    started: Option<Instant>,
    connected: bool,
    attached: bool,
    /// Each shown pane's last snapshot generation.
    painted: Vec<(String, u64)>,
}

impl Trace {
    /// Starts a measurement: `what` happened now.
    pub(crate) fn start(&mut self, what: &str, state: &State) {
        if !on() {
            return;
        }
        *self = Trace {
            started: Some(Instant::now()),
            connected: state.status == Status::Connected,
            attached: false,
            painted: Vec::new(),
        };
        self.say(&format!("{what} ({:?})", state.status));
    }

    /// A message now, in the measurement's time.
    pub(crate) fn note(&self, what: &str) {
        if on() {
            self.say(what);
        }
    }

    fn say(&self, what: &str) {
        let ms = self
            .started
            .map_or(0.0, |s| s.elapsed().as_secs_f64() * 1000.0);
        eprintln!("trace {ms:.0} {what}");
    }

    /// After each frame: what changed since the last.
    pub(crate) fn frame(&mut self, state: &State) {
        let Some(started) = self.started else {
            return;
        };
        if started.elapsed().as_secs_f64() > FOLLOW_SECS {
            self.started = None;
            return;
        }
        if !self.connected && state.status == Status::Connected {
            self.connected = true;
            self.say("connected");
        }
        let shown = state.model.visible_terminals();
        let viewers: Vec<_> = shown
            .iter()
            .filter_map(|a| state.viewers.get(a).map(|v| (a, v)))
            .collect();
        if !self.attached
            && !viewers.is_empty()
            && viewers.iter().all(|(_, v)| v.attach == Attach::Attached)
        {
            self.attached = true;
            self.painted = viewers
                .iter()
                .map(|(a, v)| ((*a).clone(), generation(v)))
                .collect();
            self.say(&format!("attached {} panes", viewers.len()));
        }
        if !self.attached {
            return;
        }
        let mut lines = Vec::new();
        for (address, seen) in &mut self.painted {
            let Some(viewer) = state.viewers.get(address.as_str()) else {
                continue;
            };
            let now = generation(viewer);
            if now != *seen {
                *seen = now;
                lines.push(format!("painted {address}"));
            }
        }
        for line in lines {
            self.say(&line);
        }
    }
}

fn generation(viewer: &herdr_frontend::state::Viewer) -> u64 {
    viewer.pane.as_ref().map_or(0, |p| p.snapshot.generation)
}
