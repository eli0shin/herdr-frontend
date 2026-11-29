//! `just latency --idle <seconds>`: what the window costs the GPU with nothing typed or streamed
//! (`docs/latency.md` "At rest"), first with no agent working, then with two working, each
//! turning its spinner. Each phase reports the frames the window drew, the GPU time
//! herdr-frontend and WindowServer took, and how busy the GPU was. Before the window opens it
//! measures WindowServer and the GPU alone for as long, so what the window adds shows apart from
//! what the rest of the screen costs.
//!
//! GPU time is each process's `accumulatedGPUTime` from its Metal clients in the I/O Registry
//! (`ioreg`'s `AGXDeviceUserClient` entries), and the GPU's busy share is the accelerator's
//! `Device Utilization %`, sampled every half second. Both are the system's own counters, so
//! anything else on screen (another app animating, a video) counts in WindowServer's time and the
//! busy share too.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::Value;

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

/// What one stretch of time cost.
pub struct Phase {
    name: String,
    seconds: f64,
    /// The measured app's GPU time, ms per second; `None` before the window opens.
    app_ms: Option<f64>,
    server_ms: f64,
    busy: f64,
    /// The frames the window drew meanwhile, as the trace has them.
    frames: Vec<Value>,
    /// The frames Rune logged meanwhile (`RUNE_FRAME_LOG`, in a build with the `frame-profile`
    /// feature): what each one redrew.
    rune: Vec<Value>,
}

/// Where the measured window logs its frames: the latency trace, and Rune's frame log.
#[derive(Clone, Copy)]
pub struct Logs<'a> {
    pub trace: &'a Path,
    pub rune: &'a Path,
}

/// Every Metal client's GPU time so far, ns, summed by process id, with the process's name.
fn gpu_times() -> Result<HashMap<u32, (String, u64)>, String> {
    let text = crate::output(
        "ioreg",
        &["-r", "-c", "AGXDeviceUserClient", "-w", "0", "-d", "1"],
    )?;
    let mut times: HashMap<u32, (String, u64)> = HashMap::new();
    // One entry per client: `+-o AGXDeviceUserClient <…> { "AppUsage" = (…) "IOUserClientCreator"
    // = "pid 430, WindowServer" … }`, its properties in no fixed order.
    for entry in text.split("+-o ").skip(1) {
        let Some(creator) = entry
            .lines()
            .find_map(|l| l.trim().strip_prefix("\"IOUserClientCreator\" = \"pid "))
        else {
            continue;
        };
        let Some((pid, name)) = creator.trim_end_matches('"').split_once(", ") else {
            continue;
        };
        let Ok(pid) = pid.parse() else { continue };
        let ns: u64 = entry
            .split("\"accumulatedGPUTime\"=")
            .skip(1)
            .filter_map(|rest| {
                let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<u64>().ok()
            })
            .sum();
        let slot = times.entry(pid).or_insert_with(|| (name.to_owned(), 0));
        slot.1 += ns;
    }
    Ok(times)
}

/// The GPU's busy share right now, percent.
fn gpu_busy() -> Result<f64, String> {
    let text = crate::output(
        "ioreg",
        &["-r", "-c", "IOAccelerator", "-w", "0", "-d", "1"],
    )?;
    let at = text
        .find("\"Device Utilization %\"=")
        .ok_or("ioreg reports no GPU utilization")?;
    let digits: String = text[at + "\"Device Utilization %\"=".len()..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits
        .parse()
        .map_err(|_| "ioreg's GPU utilization isn't a number".into())
}

/// WindowServer's process id.
fn window_server(times: &HashMap<u32, (String, u64)>) -> Result<u32, String> {
    times
        .iter()
        .find(|(_, (name, _))| name == "WindowServer")
        .map(|(pid, _)| *pid)
        .ok_or_else(|| "no WindowServer among the GPU's clients".into())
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

/// Measures `seconds`: the GPU time `app` (if any) and WindowServer took, the GPU's mean busy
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
    let before = gpu_times()?;
    let start = Instant::now();
    let mut busy = Vec::new();
    while start.elapsed().as_secs_f64() < seconds {
        std::thread::sleep(Duration::from_millis(500));
        busy.push(gpu_busy()?);
    }
    let after = gpu_times()?;
    let elapsed = start.elapsed().as_secs_f64();
    // A frame's line is written once it's shown, a few refreshes after it's drawn.
    let to = trace.map_or(0, |t| read(t).len());
    let frames = match trace {
        Some(t) => {
            let text = read(t);
            text.get(from..to.min(text.len()))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| serde_json::from_str::<Value>(l).ok())
                .filter(|l| l.get("frame").is_some() && l.get("skipped").is_none())
                .collect()
        }
        None => Vec::new(),
    };
    let rate = |pid: u32| {
        let was = before.get(&pid).map_or(0, |t| t.1);
        let is = after.get(&pid).map_or(was, |t| t.1);
        is.saturating_sub(was) as f64 / 1e6 / elapsed
    };
    let server = window_server(&after)?;
    let rune = logs.map_or_else(Vec::new, |l| {
        lines_between(l.rune, rune_from, length(l.rune))
    });
    Ok(Phase {
        name: name.to_owned(),
        seconds: elapsed,
        app_ms: app.map(rate),
        server_ms: rate(server),
        busy: busy.iter().sum::<f64>() / busy.len().max(1) as f64,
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

/// The phases as a table, and each phase's frames: how far apart they were drawn, what the GPU
/// spent on each, and what each redrew. `window` is the window's size in pixels, for the share
/// of it a frame redrew.
pub fn report(phases: &[Phase], window: Option<(f64, f64)>) -> String {
    let mut out = String::from(
        "\nper second            frames drawn  shown  with output  app GPU ms  \
         WindowServer GPU ms  GPU busy\n",
    );
    for p in phases {
        let per_s = |n: usize| n as f64 / p.seconds;
        let shown = p
            .frames
            .iter()
            .filter(|f| f.get("presented").is_some())
            .count();
        let output = p
            .frames
            .iter()
            .filter(|f| f["snapshots"].as_u64().is_some_and(|n| n > 0))
            .count();
        let app = p
            .app_ms
            .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.0}"));
        out.push_str(&format!(
            "  {:<20}{:>12.1}{:>7.1}{:>13.1}{:>12}{:>21.0}{:>9.0}%\n",
            p.name,
            per_s(p.frames.len()),
            per_s(shown),
            per_s(output),
            app,
            p.server_ms,
            p.busy,
        ));
    }
    for p in phases.iter().filter(|p| !p.frames.is_empty()) {
        let drawn: Vec<f64> = p
            .frames
            .iter()
            .filter_map(|f| f["drawn"].as_f64())
            .collect();
        let gaps: Vec<f64> = drawn.windows(2).map(|w| w[1] - w[0]).collect();
        let shown = p
            .frames
            .iter()
            .filter(|f| f.get("presented").is_some())
            .count();
        out.push_str(&format!("\n{}\n", p.name));
        if let Some(ms) = p.app_ms {
            out.push_str(&format!(
                "  app GPU per frame drawn: {:.2} ms\n",
                ms * p.seconds / p.frames.len() as f64
            ));
        }
        if shown > 0 {
            out.push_str(&format!(
                "  WindowServer GPU per frame shown: {:.2} ms\n",
                p.server_ms * p.seconds / shown as f64
            ));
        }
        out.push_str(&redrawn(&p.rune, window));
        if !gaps.is_empty() {
            out.push_str(&crate::header("  ms"));
            out.push_str(&crate::row("between frames drawn", &gaps));
        }
        let update: Vec<f64> = p
            .frames
            .iter()
            .filter_map(|f| f["update_ms"].as_f64())
            .collect();
        if !update.is_empty() {
            out.push_str(&crate::row("update (poll, view, paint)", &update));
        }
    }
    out
}

/// What Rune's logged frames redrew: how many it drew whole and why, and how much of the window
/// the others redrew.
fn redrawn(rune: &[Value], window: Option<(f64, f64)>) -> String {
    if rune.is_empty() {
        return String::new();
    }
    let mut whole: Vec<(String, usize)> = Vec::new();
    let mut parts = Vec::new();
    for f in rune {
        match f["damage"].as_array() {
            None => {
                let why = f["whole"].as_str().unwrap_or("no reason given").to_owned();
                match whole.iter_mut().find(|(w, _)| *w == why) {
                    Some((_, n)) => *n += 1,
                    None => whole.push((why, 1)),
                }
            }
            Some(rects) => {
                let area: f64 = rects
                    .iter()
                    .filter_map(|r| {
                        let r: Vec<f64> = r.as_array()?.iter().filter_map(Value::as_f64).collect();
                        (r.len() == 4).then(|| (r[2] - r[0]).max(0.0) * (r[3] - r[1]).max(0.0))
                    })
                    .sum();
                parts.push(area);
            }
        }
    }
    let n = rune.len();
    let mut out = format!("  Rune's frames: {n} logged, ");
    let whole_n: usize = whole.iter().map(|(_, k)| k).sum();
    out.push_str(&format!("{whole_n} drawn whole"));
    if !whole.is_empty() {
        let why: Vec<String> = whole.iter().map(|(w, k)| format!("{k} {w}")).collect();
        out.push_str(&format!(" ({})", why.join(", ")));
    }
    if !parts.is_empty() {
        let mean = parts.iter().sum::<f64>() / parts.len() as f64;
        out.push_str(&format!(
            ", {} in part: {:.2} Mpx each",
            parts.len(),
            mean / 1e6
        ));
        if let Some((w, h)) = window {
            out.push_str(&format!(" ({:.1}% of the window)", 100.0 * mean / (w * h)));
        }
    }
    out.push('\n');
    out
}
