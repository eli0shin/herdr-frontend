//! `just latency --idle <seconds> --ghostty`: the same phases in Ghostty.app, as the reference
//! (`docs/latency.md` "While streaming"). A separate Ghostty instance with only this file's config
//! (no user config): the font the app draws with on an isolated home (Operator Mono Book at
//! 17 pt and the default zoom of 1.1, so 18.7 pt), arctic colors, no padding and no window
//! decoration, and with `--no-shadow` no window shadow. Its window covers the display as the app's `--fill` window does, made fullscreen
//! in its AeroSpace workspace when AeroSpace runs, as `scripts/ghostty-capture` does. Its shell
//! runs each stream ([`streams`](crate::streams)) when told to through files in its folder, so
//! nothing is typed or clicked. Only this instance is killed at the end. Ghostty writes no frame
//! trace, so its phases report GPU time and busy share, and no frames.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::idle;
use crate::publish::publish;
use crate::report::Phase;
use crate::{Options, output, streams};

const CONFIG: &str = "font-family = Operator Mono
font-style = Book
font-style-bold = Bold
font-style-italic = Book Italic
font-style-bold-italic = Bold Italic
font-size = 18.7
font-feature = -calt
font-feature = -liga
window-padding-x = 0
window-padding-y = 0
window-padding-balance = false
window-decoration = false
window-save-state = never
background = 1e1e1e
foreground = d4d4d4
palette = 0=#1e1e1e
palette = 1=#f44747
palette = 2=#6a9955
palette = 3=#d7ba7d
palette = 4=#569cd6
palette = 5=#c586c0
palette = 6=#4dc9b0
palette = 7=#dddddd
palette = 8=#808080
palette = 9=#f55757
palette = 10=#80ad6b
palette = 11=#e1cb9e
palette = 12=#6fabdc
palette = 13=#d6a9d2
palette = 14=#70d3bf
palette = 15=#ffffff
cursor-style = block
cursor-style-blink = false
shell-integration = none
confirm-close-surface = false
quit-after-last-window-closed = true
";

/// The shell Ghostty runs: each command published to `next` ([`publish`]) runs in a process
/// group of its own until `stop` appears, then gets Ctrl-C's signal, as the app's shell does.
const CONTROL: &str = r#"cd "$(dirname "$0")"
set -m
touch ready
while :; do
    while [ ! -e next ]; do sleep 0.1; done
    cmd=$(cat next); rm -f next
    sh -c "$cmd" &
    job=$!
    while [ ! -e stop ]; do sleep 0.1; done
    rm -f stop
    kill -INT -$job 2>/dev/null
    wait $job 2>/dev/null
    printf '\033[0m\033[?25h'; clear
    touch stopped
done
"#;

/// The window of process `pid`: its CGWindowID and bounds in points.
const WINDOW: &str = r#"import CoreGraphics
let pid = Int32(CommandLine.arguments[1])!
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as! [[String: Any]]
for w in windows where (w[kCGWindowOwnerPID as String] as? Int32) == pid
    && (w[kCGWindowLayer as String] as? Int) == 0 {
    let b = w[kCGWindowBounds as String] as! [String: Any]
    print(w[kCGWindowNumber as String]!, b["Width"]!, b["Height"]!)
    break
}
"#;

/// Kills the instance when the run ends, however it ends.
struct Instance(u32);

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = std::process::Command::new("kill")
            .arg(self.0.to_string())
            .status();
    }
}

pub fn run(options: &Options, seconds: f64, dir: &Path) -> Result<Vec<Phase>, String> {
    let app = std::env::var("GHOSTTY_APP").unwrap_or_else(|_| "/Applications/Ghostty.app".into());
    if !Path::new(&app).is_dir() {
        return Err(format!("no Ghostty at {app} (set GHOSTTY_APP)"));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let write = |file: &str, body: &str| -> Result<String, String> {
        let path = dir.join(file);
        std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path.display().to_string())
    };
    let control = write("control.sh", CONTROL)?;
    // Ghostty's window keeps its shadow by default, as Eli's Ghostty config leaves it.
    let shadow = if options.no_shadow {
        "macos-window-shadow = false\n"
    } else {
        ""
    };
    let config = write(
        "config",
        &format!("{CONFIG}{shadow}command = /bin/sh {control}\n"),
    )?;
    let window_swift = write("window.swift", WINDOW)?;

    let mut phases = vec![idle::before(seconds)?];
    // Not `open -g`: Ghostty makes no window when it starts in the background.
    let status = std::process::Command::new("open")
        .args(["-n", "-a", &app, "--args", "--config-default-files=false"])
        .arg(format!("--config-file={config}"))
        .status()
        .map_err(|e| format!("open: {e}"))?;
    if !status.success() {
        return Err("open couldn't start Ghostty".into());
    }
    let pid = wait_for(Duration::from_secs(10), || {
        output(
            "pgrep",
            &["-n", "-f", "--", &format!("--config-file={config}")],
        )
        .ok()
        .and_then(|p| p.parse::<u32>().ok())
    })
    .ok_or("Ghostty didn't start")?;
    let _instance = Instance(pid);
    let window = wait_for(Duration::from_secs(10), || {
        let line = output("swift", &[&window_swift, &pid.to_string()]).ok()?;
        let mut parts = line.split_whitespace();
        Some(parts.next()?.to_owned())
    })
    .ok_or("no window for Ghostty")?;
    if output("which", &["aerospace"]).is_ok_and(|p| !p.is_empty()) {
        let _ = output(
            "aerospace",
            &[
                "fullscreen",
                "on",
                "--window-id",
                &window,
                "--no-outer-gaps",
            ],
        );
    }
    if wait_for(Duration::from_secs(10), || {
        dir.join("ready").is_file().then_some(())
    })
    .is_none()
    {
        return Err("Ghostty's shell didn't start".into());
    }
    std::thread::sleep(Duration::from_secs(2));
    let bounds = output("swift", &[&window_swift, &pid.to_string()]).unwrap_or_default();
    eprintln!("latency: Ghostty's window (id, width, height in points): {bounds}");
    eprintln!("latency: measuring Ghostty at rest for {seconds} s");
    phases.push(idle::measure("Ghostty at rest", seconds, Some(pid), None)?);
    for name in &options.streams {
        let command = streams::command(name, dir)?;
        let _ = std::fs::remove_file(dir.join("stopped"));
        publish(&dir.join("next"), &command)?;
        std::thread::sleep(idle::STREAM_WARMUP);
        eprintln!("latency: measuring Ghostty for {seconds} s streaming {name}");
        let phase = idle::measure(&format!("Ghostty, {name}"), seconds, Some(pid), None);
        publish(&dir.join("stop"), "")?;
        wait_for(Duration::from_secs(10), || {
            dir.join("stopped").is_file().then_some(())
        });
        std::thread::sleep(Duration::from_secs(2));
        phases.push(phase?);
    }
    Ok(phases)
}

/// Polls `f` every 100 ms until it gives something, for at most `max`.
fn wait_for<T>(max: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    while start.elapsed() < max {
        if let Some(v) = f() {
            return Some(v);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    None
}
