use std::sync::OnceLock;
use std::time::Instant;

use herdr_frontend::State;
use herdr_frontend::state::{Attach, Status};

const FOLLOW_SECS: f64 = 8.0;

static LAUNCHED: OnceLock<Instant> = OnceLock::new();

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        LAUNCHED.get_or_init(Instant::now);
        std::env::var_os("HORDE_IOS_TRACE").is_some()
    })
}

#[derive(Default)]
pub(crate) struct Trace {
    started: Option<Instant>,
    connected: bool,
    attached: bool,
    painted: Vec<(String, u64)>,
    status: String,
}

impl Trace {
    pub(crate) fn start(&mut self, what: &str, state: &State) {
        if !on() {
            return;
        }
        *self = Trace {
            started: Some(Instant::now()),
            connected: state.status == Status::Connected,
            attached: false,
            painted: Vec::new(),
            status: format!("{:?}", state.status),
        };
        self.say(&format!("{what} ({:?})", state.status));
    }

    pub(crate) fn note(&self, what: &str) {
        if on() {
            self.say(what);
        }
    }

    fn say(&self, what: &str) {
        let launched = *LAUNCHED.get_or_init(Instant::now);
        match self.started {
            Some(s) => eprintln!("trace {:.0} {what}", s.elapsed().as_secs_f64() * 1000.0),
            None => eprintln!("trace @{:.1} {what}", launched.elapsed().as_secs_f64()),
        }
    }

    pub(crate) fn frame(&mut self, state: &State) {
        if on() {
            let status = format!("{:?}", state.status);
            if status != self.status {
                self.say(&format!("status: {status}"));
                self.status = status;
            }
        }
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
