//! `just latency --idle <seconds>`: what the window costs the GPU with nothing typed or streamed
//! (`docs/latency.md` "At rest"), first with no agent working, then with two working, each
//! turning its spinner. Each phase reports the frames the window drew, the GPU time
//! herdr-frontend and the compositor (WindowServer on macOS) took, and how busy the GPU was.
//! Before the window opens it measures the compositor and the GPU alone for as long, so what the
//! window adds shows apart from what the rest of the screen costs.
//!
//! The counters are the system's own ([`gpu`](crate::gpu)), so anything else on screen (another
//! app animating, a video) counts in the compositor's time and the busy share too.
//! [`report`](crate::report) prints what the phases cost.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::gpu;
use crate::report::Phase;
use crate::seed::World;

/// The seed's agents that turn a spinner while working: each with the status that stops it and
/// the one that starts it again.
const SPINNERS: [(&str, &str, &str); 2] = [
    ("pi", "state=idle:app=pi", "state=working:app=pi"),
    (
        "explore",
        "state=idle:app=claude",
        "state=working:app=claude",
    ),
];

/// How long a status change takes to reach the window: the fake agent reads it within 200 ms,
/// and the core and the window pass it on.
const LANDS: Duration = Duration::from_secs(3);

/// Where the measured window logs its frames: the latency trace, and Rune's frame log.
#[derive(Clone, Copy)]
pub struct Logs<'a> {
    pub trace: &'a Path,
    pub rune: &'a Path,
}

/// The JSON lines appended to `file` since it was `from` bytes long, up to `to`.
fn lines_between(file: &Path, from: usize, to: usize) -> Vec<Value> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    text.get(from..to.min(text.len()))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

fn length(file: &Path) -> usize {
    std::fs::metadata(file).map_or(0, |m| m.len() as usize)
}

/// Measures `seconds`: the GPU time `app` (if any) and the compositor took, the GPU's mean busy
/// share, and the frames appended to the logs (if any) meanwhile.
pub fn measure(
    name: &str,
    seconds: f64,
    app: Option<u32>,
    logs: Option<Logs>,
) -> Result<Phase, String> {
    let trace = logs.map(|l| l.trace);
    let read = |trace: &Path| std::fs::read_to_string(trace).unwrap_or_default();
    let from = trace.map_or(0, |t| read(t).len());
    let rune_from = logs.map_or(0, |l| length(l.rune));
    let before = gpu::times()?;
    let start = Instant::now();
    let mut busy = Vec::new();
    while start.elapsed().as_secs_f64() < seconds {
        std::thread::sleep(Duration::from_millis(500));
        busy.extend(gpu::sample()?);
    }
    let after = gpu::times()?;
    let elapsed = start.elapsed().as_secs_f64();
    // A frame's line is written once it's shown, a few refreshes after it's drawn.
    let to = trace.map_or(0, |t| read(t).len());
    let frames = trace.map(|t| {
        let text = read(t);
        text.get(from..to.min(text.len()))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|l| l.get("frame").is_some() && l.get("skipped").is_none())
            .collect()
    });
    let rate = |pid: u32| {
        let was = before.get(&pid).map_or(0, |t| t.1);
        let is = after.get(&pid).map_or(was, |t| t.1);
        is.saturating_sub(was) as f64 / 1e6 / elapsed
    };
    let server = gpu::compositor(&after)?;
    let rune = logs.map_or_else(Vec::new, |l| {
        lines_between(l.rune, rune_from, length(l.rune))
    });
    Ok(Phase {
        name: name.to_owned(),
        seconds: elapsed,
        app_ms: app.map(rate),
        server_ms: rate(server),
        busy: gpu::busy(&busy, &before, &after, elapsed),
        frames,
        rune,
    })
}

/// The screen without the window, for `seconds`: run before it opens.
pub fn before(seconds: f64) -> Result<Phase, String> {
    eprintln!("latency: measuring the GPU for {seconds} s before the window opens");
    measure("before the window opens", seconds, None, None)
}

/// The window at rest for `seconds` with no agent working, then for `seconds` with two working.
pub fn phases(world: &World, pid: u32, logs: Logs, seconds: f64) -> Result<Vec<Phase>, String> {
    let mut phases = Vec::new();
    for (name, working) in [("no agent working", false), ("two agents working", true)] {
        set_working(world, working)?;
        eprintln!("latency: measuring {seconds} s with {name}");
        phases.push(measure(name, seconds, Some(pid), Some(logs))?);
    }
    Ok(phases)
}

/// Starts or stops both spinners' agents, and waits for the window to show it.
pub fn set_working(world: &World, working: bool) -> Result<(), String> {
    for (agent, stopped, started) in SPINNERS {
        world.set_status(agent, if working { started } else { stopped })?;
    }
    std::thread::sleep(LANDS);
    Ok(())
}

/// How long a stream runs before it's measured, so the phase sees it going and not starting.
pub const STREAM_WARMUP: Duration = Duration::from_secs(2);
