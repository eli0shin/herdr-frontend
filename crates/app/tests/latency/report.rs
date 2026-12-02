//! What `just latency --idle` prints (`docs/latency.md` "At rest" and "While streaming"): each
//! phase's cost as a table, then its frames. It needs no window, so
//! `tests/suite/latency_harness.rs` checks it on phases made up in memory.

use serde_json::Value;

/// What the report calls the process that composites the screen (`gpu::compositor`).
pub const COMPOSITOR: &str = if cfg!(target_os = "linux") {
    "compositor"
} else {
    "WindowServer"
};

/// What one stretch of time cost.
pub struct Phase {
    pub name: String,
    pub seconds: f64,
    /// The measured app's GPU time, ms per second; `None` before the window opens.
    pub app_ms: Option<f64>,
    pub server_ms: f64,
    pub busy: f64,
    /// The frames the window drew meanwhile, as the trace has them; `None` with no trace to read
    /// them from (before the window opens, and in Ghostty), so they're unknown rather than none.
    pub frames: Option<Vec<Value>>,
    /// The frames Rune logged meanwhile (`RUNE_FRAME_LOG`, in a build with the `frame-profile`
    /// feature): what each one redrew.
    pub rune: Vec<Value>,
}

/// The phases as a table, and each phase's frames: how far apart they were drawn, what the GPU
/// spent on each, and what each redrew. `window` is the window's size in pixels, for the share
/// of it a frame redrew. A column nothing measured reads `-`.
pub fn report(phases: &[Phase], window: Option<(f64, f64)>) -> String {
    let mut out = format!(
        "\nper second            frames drawn  shown  with output  app GPU ms  {:>19}  GPU busy\n",
        format!("{COMPOSITOR} GPU ms")
    );
    for p in phases {
        let per_s = |n: Option<usize>| {
            n.map_or_else(
                || "-".to_owned(),
                |n| format!("{:.1}", n as f64 / p.seconds),
            )
        };
        let frames = p.frames.as_deref();
        let shown = frames.map(|f| f.iter().filter(|f| f.get("presented").is_some()).count());
        let output = frames.map(|f| {
            f.iter()
                .filter(|f| f["snapshots"].as_u64().is_some_and(|n| n > 0))
                .count()
        });
        let app = p
            .app_ms
            .map_or_else(|| "-".to_owned(), |ms| format!("{ms:.0}"));
        out.push_str(&format!(
            "  {:<20}{:>12}{:>7}{:>13}{:>12}{:>21.0}{:>9.0}%\n",
            p.name,
            per_s(frames.map(<[Value]>::len)),
            per_s(shown),
            per_s(output),
            app,
            p.server_ms,
            p.busy,
        ));
    }
    for p in phases {
        let Some(frames) = p.frames.as_deref().filter(|f| !f.is_empty()) else {
            continue;
        };
        let drawn: Vec<f64> = frames.iter().filter_map(|f| f["drawn"].as_f64()).collect();
        let gaps: Vec<f64> = drawn.windows(2).map(|w| w[1] - w[0]).collect();
        let shown = frames
            .iter()
            .filter(|f| f.get("presented").is_some())
            .count();
        let urgent = frames.iter().filter(|f| f["urgent"] == true).count();
        out.push_str(&format!("\n{}\n", p.name));
        out.push_str(&format!(
            "  frames drawn urgent (for an echo): {urgent} of {}\n",
            frames.len()
        ));
        if let Some(ms) = p.app_ms {
            out.push_str(&format!(
                "  app GPU per frame drawn: {:.2} ms\n",
                ms * p.seconds / frames.len() as f64
            ));
        }
        if shown > 0 {
            out.push_str(&format!(
                "  {COMPOSITOR} GPU per frame shown: {:.2} ms\n",
                p.server_ms * p.seconds / shown as f64
            ));
        }
        out.push_str(&redrawn(&p.rune, window));
        if !gaps.is_empty() {
            out.push_str(&header("  ms"));
            out.push_str(&row("between frames drawn", &gaps));
        }
        let update: Vec<f64> = frames
            .iter()
            .filter_map(|f| f["update_ms"].as_f64())
            .collect();
        if !update.is_empty() {
            out.push_str(&row("update (poll, view, paint)", &update));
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

/// A table's first line, its columns over [`row`]'s.
pub fn header(title: &str) -> String {
    format!("{title:<45}p50     p90     max      n\n")
}

pub fn row(what: &str, values: &[f64]) -> String {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q).round() as usize];
    format!(
        "  {what:<38} {:>7.1} {:>7.1} {:>7.1} {:>6}\n",
        at(0.5),
        at(0.9),
        sorted[sorted.len() - 1],
        sorted.len()
    )
}
