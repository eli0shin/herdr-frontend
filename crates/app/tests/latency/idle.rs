use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::gpu;
use crate::report::Phase;
use crate::seed::World;

const SPINNERS: [(&str, &str, &str); 2] = [
    ("pi", "state=idle:app=pi", "state=working:app=pi"),
    (
        "explore",
        "state=idle:app=claude",
        "state=working:app=claude",
    ),
];

const LANDS: Duration = Duration::from_secs(3);

#[derive(Clone, Copy)]
pub struct Logs<'a> {
    pub trace: &'a Path,
    pub rune: &'a Path,
}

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

pub fn before(seconds: f64) -> Result<Phase, String> {
    eprintln!("latency: measuring the GPU for {seconds} s before the window opens");
    measure("before the window opens", seconds, None, None)
}

pub fn phases(world: &World, pid: u32, logs: Logs, seconds: f64) -> Result<Vec<Phase>, String> {
    let mut phases = Vec::new();
    for (name, working) in [("no agent working", false), ("two agents working", true)] {
        set_working(world, working)?;
        eprintln!("latency: measuring {seconds} s with {name}");
        phases.push(measure(name, seconds, Some(pid), Some(logs))?);
    }
    Ok(phases)
}

pub fn set_working(world: &World, working: bool) -> Result<(), String> {
    for (agent, stopped, started) in SPINNERS {
        world.set_status(agent, if working { started } else { stopped })?;
    }
    std::thread::sleep(LANDS);
    Ok(())
}

pub const STREAM_WARMUP: Duration = Duration::from_secs(2);
