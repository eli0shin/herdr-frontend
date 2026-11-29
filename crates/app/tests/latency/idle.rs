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
    name: &'static str,
    seconds: f64,
    /// herdr-frontend's GPU time, ms per second; `None` before the window opens.
    app_ms: Option<f64>,
    server_ms: f64,
    busy: f64,
    /// The frames the window drew meanwhile, as the trace has them.
    frames: Vec<Value>,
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

/// Measures `seconds`: the GPU time `app` (if any) and WindowServer took, the GPU's mean busy
/// share, and the frames appended to `trace` (if any) meanwhile.
fn measure(
    name: &'static str,
    seconds: f64,
    app: Option<u32>,
    trace: Option<&Path>,
) -> Result<Phase, String> {
    let read = |trace: &Path| std::fs::read_to_string(trace).unwrap_or_default();
    let from = trace.map_or(0, |t| read(t).len());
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
    Ok(Phase {
        name,
        seconds: elapsed,
        app_ms: app.map(rate),
        server_ms: rate(server),
        busy: busy.iter().sum::<f64>() / busy.len().max(1) as f64,
        frames,
    })
}

/// The screen without the window, for `seconds`: run before it opens.
pub fn before(seconds: f64) -> Result<Phase, String> {
    eprintln!("latency: measuring the GPU for {seconds} s before the window opens");
    measure("before the window opens", seconds, None, None)
}

/// The window at rest for `seconds` with no agent working, then for `seconds` with two working.
pub fn phases(world: &World, pid: u32, trace: &Path, seconds: f64) -> Result<Vec<Phase>, String> {
    let mut phases = Vec::new();
    for (name, working) in [("no agent working", false), ("two agents working", true)] {
        for (agent, stopped, started) in SPINNERS {
            world.set_status(agent, if working { started } else { stopped })?;
        }
        std::thread::sleep(LANDS);
        eprintln!("latency: measuring {seconds} s with {name}");
        phases.push(measure(name, seconds, Some(pid), Some(trace))?);
    }
    Ok(phases)
}

/// The phases as a table, and each phase's frames: how far apart they were drawn and what the
/// GPU spent on each.
pub fn report(phases: &[Phase]) -> String {
    let mut out = String::from(
        "\nat rest, per second   frames drawn  shown  with output  herdr-frontend GPU ms  \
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
            "  {:<20}{:>12.1}{:>7.1}{:>13.1}{:>23}{:>21.0}{:>9.0}%\n",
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
        out.push_str(&format!("\n{}\n", p.name));
        if let Some(ms) = p.app_ms {
            out.push_str(&format!(
                "  herdr-frontend GPU per frame drawn: {:.2} ms\n",
                ms * p.seconds / p.frames.len() as f64
            ));
        }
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
