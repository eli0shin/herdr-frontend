//! Input-to-frame latency on this machine, macOS or Linux (`docs/latency.md`): herdr-frontend in a
//! real window on an isolated, seeded herdr-core, with its latency trace on (`terminal::latency`),
//! keys typed into a shell through its control socket, and a report of where each key's time went
//! on its way to the screen. Then programs flood the terminal ([`FLOODS`]: `yes`, `cat` of a big
//! file, a full-screen program repainting as fast as it can) and the report follows each flood's
//! frames stage by stage. The run fails if a flood showed a new frame on fewer than [`MIN_SHOWN`]
//! of the display's refreshes: the regression check for painting every refresh.
//!
//! `--idle <seconds>` measures the window at rest instead ([`idle`]): no keys and no floods, the
//! GPU time it and the compositor take with no agent working and then with two working. Each
//! `--stream <name>` adds a phase with a program streaming output into the shell
//! ([`streams`]), and `--ghostty` measures Ghostty.app running the same streams in a window of
//! the same size ([`ghostty`]) instead of the app.
//!
//! It opens a window on the person's display, so plain `cargo test` only builds it: it runs when
//! `HERDR_LATENCY=1` (`just latency`). Like the end-to-end harness it uses only its own core and
//! home, and sends no OS-level input. `--summarize <trace>` reports a trace recorded elsewhere
//! (`HERDR_FRONTEND_LATENCY=<file> herdr-frontend`, typing and clicking by hand) and opens nothing.
//!
//! ```text
//! just latency [--keys <n>] [--gap <ms>] [--flood <yes|cat|tui>]... [--no-flood]
//!              [--display <name>] [--fill] [--run <command>] [--app <herdr-frontend>]
//! just latency --idle <seconds> [--run <command> | --stream <yes|cat|tui|agent|cargo|all>...]
//!              [--display <name>] [--fill] [--app <herdr-frontend>]
//! just latency --idle <seconds> --ghostty [--no-shadow] [--stream <yes|cat|tui|agent|cargo|all>]...
//! just latency --summarize <trace.jsonl>
//! ```

#[allow(dead_code)]
#[path = "../e2e/apps.rs"]
mod apps;
#[allow(dead_code)]
#[path = "../e2e/isolated.rs"]
mod isolated;
#[allow(dead_code)]
#[path = "../e2e/seed.rs"]
mod seed;

mod ghostty;
mod gpu;
mod idle;
mod publish;
mod report;
mod streams;

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use apps::{App, Programs, Which};
use report::{header, row};

/// Runs it; without it the binary only says it skipped.
const RUN_VAR: &str = "HERDR_LATENCY";

/// Where `just latency` ran: relative paths in the arguments are from there, since Cargo runs
/// this from the package's folder.
const CWD_VAR: &str = "HERDR_LATENCY_CWD";

/// The app to measure when no `--app` is given: `just latency` sets it to the release build it
/// just made. It isn't passed as `--app`, so `--ghostty` can refuse an `--app` the person gave.
const APP_VAR: &str = "HERDR_LATENCY_APP";

/// The stages of one interaction, in order (`terminal::latency::Stage`).
const STAGES: [&str; 11] = [
    "os",
    "handler",
    "encoded",
    "sent",
    "echo",
    "parsed",
    "published",
    "taken",
    "built",
    "drawn",
    "presented",
];

/// What each step from the stage before means, for the report.
const STEPS: [(&str, &str); 10] = [
    ("handler", "OS event to the app's handler"),
    ("encoded", "handler to the worker's encoding"),
    ("sent", "encoded to DATA on the connection"),
    ("echo", "DATA to the program's echo arriving"),
    ("parsed", "echo to parsed by the worker"),
    ("published", "parsed to the snapshot published"),
    ("taken", "published to the UI taking it"),
    ("built", "taken to the pane's rows built"),
    ("drawn", "built to the frame encoded"),
    ("presented", "encoded to on screen"),
];

/// The floods, in the order they run: each prints faster than any display refreshes, so every
/// refresh while it runs has something new to show.
const FLOODS: [&str; 3] = ["yes", "cat", "tui"];

/// The share of a flood's refreshes that must show a new frame, or the run fails.
const MIN_SHOWN: f64 = 0.9;

/// A snapshot that folded in at least this much output is part of a flood; a typed key's echo
/// and a prompt are less.
const FLOOD_BYTES: u64 = 1024;

/// Snapshots of one flood come at most this far apart; a longer gap ends it. The harness leaves
/// more quiet than this between floods ([`BETWEEN_FLOODS`]), so a flood whose frames stall for
/// less stays one flood, and its stall counts as missed refreshes.
const FLOOD_GAP_MS: f64 = 1000.0;

/// The quiet the harness leaves after a flood ends, before the next one starts, on top of the
/// second [`wait_quiet`] waits.
const BETWEEN_FLOODS: Duration = Duration::from_secs(2);

/// A flood lasts at least this long, so a burst (a prompt redrawn, a `clear`) isn't one.
const FLOOD_MIN_MS: f64 = 500.0;

struct Options {
    keys: usize,
    gap: Duration,
    floods: Vec<String>,
    /// The display to open the window on, by a part of its name; the main one if `None`.
    display: Option<String>,
    /// Open the window over all of the display but the menu bar and the Dock, rather than its
    /// middle.
    fill: bool,
    /// Measure the window at rest for this many seconds a phase ([`idle`]) instead of typing.
    idle: Option<f64>,
    /// With `idle`, a phase for each of these streams ([`streams`]).
    streams: Vec<String>,
    /// With `idle`, measure Ghostty.app running the streams instead of the app.
    ghostty: bool,
    /// With `ghostty`, turn its window's shadow off (`macos-window-shadow = false`), as the app's
    /// window has none.
    no_shadow: bool,
    run: Option<String>,
    /// With `idle`, the command palette is open while the window is measured: what's over the
    /// shell draws in the surface above the rings' layers (`src/over.rs`).
    popup: bool,
    app: Option<PathBuf>,
    summarize: Option<PathBuf>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `cargo test` hands every test binary its filter and flags: only a run or a summary reads them.
    if std::env::var_os(RUN_VAR).is_none() && !args.iter().any(|a| a == "--summarize") {
        // Still check the options, so a regression in them fails `cargo test`.
        match check_options() {
            Ok(n) => println!(
                "latency: {n} option checks passed; skipped measuring: it opens a window on \
                 your display (`just latency` runs it)"
            ),
            Err(e) => {
                eprintln!("latency: options: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let options = match parse(args.into_iter()) {
        Ok(options) => options,
        Err(e) => {
            eprintln!("latency: {e}");
            std::process::exit(2);
        }
    };
    if let Some(trace) = &options.summarize {
        match std::fs::read_to_string(trace) {
            Ok(text) => print!("{}", summarize(&text)),
            Err(e) => {
                eprintln!("latency: {}: {e}", trace.display());
                std::process::exit(1);
            }
        }
        return;
    }
    if let Err(e) = run(&options) {
        eprintln!("latency: {e}");
        std::process::exit(1);
    }
}

fn run(options: &Options) -> Result<(), String> {
    let hc = std::env::var_os("HERDR_TEST_HC")
        .map(PathBuf::from)
        .or_else(|| herdr_client::find_hc(None))
        .ok_or("no hc: install herdr-core or set HERDR_TEST_HC")?;
    let programs = Programs {
        frontend: frontend(options.app.as_deref(), std::env::var_os(APP_VAR)),
        herdr_app: None,
    };
    if !programs.frontend.is_file() {
        return Err(format!("no app at {}", programs.frontend.display()));
    }
    if cfg!(target_os = "linux") {
        // Both drive macOS: `place_on` asks AppKit for the displays, and `ghostty` opens
        // Ghostty.app. On Linux the window manager places the window, as for any app.
        if options.display.is_some() || options.fill {
            return Err("--display and --fill place the window on macOS only".into());
        }
        if options.ghostty {
            return Err("--ghostty measures Ghostty.app, on macOS only".into());
        }
    }
    let stamp = output("date", &["+%Y%m%d-%H%M%S"])?;
    let out = target_dir()?.join("latency");
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let trace = out.join(format!("{stamp}.jsonl"));
    let rune_log = out.join(format!("{stamp}.rune.jsonl"));
    let log = out.join(format!("{stamp}.log"));
    if options.ghostty {
        let seconds = options.idle.ok_or("--ghostty needs --idle")?;
        let phases = ghostty::run(options, seconds, &out.join(format!("{stamp}-ghostty")))?;
        print!("{}", report::report(&phases, None));
        return Ok(());
    }
    // The window inherits them; nothing else in this process has started yet. Rune writes its
    // frame log only in a build with the `frame-profile` feature.
    // SAFETY: no other thread is running to read the environment concurrently.
    unsafe {
        std::env::set_var(terminal::latency::VAR, &trace);
        std::env::set_var("RUNE_FRAME_LOG", &rune_log);
    }
    eprintln!(
        "latency: {} on an isolated core; trace {}",
        programs.frontend.display(),
        trace.display()
    );

    let core = isolated::Core::start(&hc)?;
    assert!(core.session().starts_with("test-"));
    let world = seed::World::seed(&core)?;
    if options.display.is_some() || options.fill {
        place_on(
            options.display.as_deref(),
            options.fill,
            &core.scratch.join("frontend"),
        )?;
    }
    let before = options.idle.map(idle::before).transpose()?;
    let mut app = App::launch(Which::Frontend, &programs, &core, &log)?;
    app.wait_ready(&core, Some(&world.space_ids()))?;
    if let (Some(seconds), Some(before)) = (options.idle, before) {
        let logs = idle::Logs {
            trace: &trace,
            rune: &rune_log,
        };
        let window = window_pixels(&app);
        if let Some((w, h)) = window {
            eprintln!("latency: the window is {w:.0} x {h:.0} px");
        }
        let measured = at_rest(options, &app, &core, &world, logs, seconds);
        app.quit(&core);
        let mut phases = vec![before];
        phases.extend(measured?);
        print!("{}", report::report(&phases, window));
        println!("trace: {}", trace.display());
        if rune_log.is_file() {
            println!("Rune's frame log: {}", rune_log.display());
        }
        return Ok(());
    }
    let measured = measure(options, &app, &core, &trace);
    // Time for the last frames to be shown and written.
    std::thread::sleep(Duration::from_millis(500));
    app.quit(&core);
    measured?;
    std::thread::sleep(Duration::from_millis(200));
    let text = std::fs::read_to_string(&trace).map_err(|e| format!("{}: {e}", trace.display()))?;
    print!("{}", summarize(&text));
    println!("trace: {}", trace.display());
    if options.floods.is_empty() {
        return Ok(());
    }
    check(&text, options.floods.len())
}

/// Opens the window on the display whose name has `name` in it (the main display if `None`),
/// without touching the displays' arrangement: a saved place for it (`window.json`) in the app's
/// isolated home, the middle 80% of that display, or with `fill` all of it but the menu bar and
/// the Dock. The window opens there as at any launch (`window::Keeper`).
fn place_on(name: Option<&str>, fill: bool, home: &Path) -> Result<(), String> {
    // NSScreen's frames and visible frames, in points from the main display's bottom left.
    let script = r#"ObjC.import("AppKit"); var s = $.NSScreen.screens; var out = [];
        for (var i = 0; i < s.count; i++) { var d = s.objectAtIndex(i); var f = d.frame;
          var v = d.visibleFrame;
          out.push({name: ObjC.unwrap(d.localizedName), x: f.origin.x, y: f.origin.y,
            w: f.size.width, h: f.size.height, vx: v.origin.x, vy: v.origin.y,
            vw: v.size.width, vh: v.size.height, scale: d.backingScaleFactor}); }
        JSON.stringify(out)"#;
    let text = output("osascript", &["-l", "JavaScript", "-e", script])?;
    let screens: Vec<Value> =
        serde_json::from_str(&text).map_err(|e| format!("the displays ({text:?}): {e}"))?;
    let names: Vec<&str> = screens.iter().filter_map(|s| s["name"].as_str()).collect();
    let main = screens.first().ok_or("no displays")?;
    let screen = match name {
        None => main,
        Some(name) => screens
            .iter()
            .find(|s| {
                s["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase().contains(&name.to_lowercase()))
            })
            .ok_or_else(|| format!("no display named {name:?} (displays: {})", names.join(", ")))?,
    };
    let name = screen["name"].as_str().unwrap_or("the main display");
    let f = |s: &Value, k: &str| s[k].as_f64().unwrap_or(0.0);
    // A window's place is in the main display's pixels, from its top left, as winit makes it.
    // The app checks it against each display in that display's own pixels, so a place on a
    // display of another scale would read as off every display and open on the main one.
    let scale = f(main, "scale");
    if f(screen, "scale") != scale {
        return Err(format!(
            "{} is at {}x and the main display at {scale}x: --display needs the same scale",
            screen["name"].as_str().unwrap_or(name),
            f(screen, "scale")
        ));
    }
    let (x, y, w, h, margin) = if fill {
        (
            f(screen, "vx"),
            f(screen, "vy"),
            f(screen, "vw"),
            f(screen, "vh"),
            0.0,
        )
    } else {
        (
            f(screen, "x"),
            f(screen, "y"),
            f(screen, "w"),
            f(screen, "h"),
            0.1,
        )
    };
    let top = f(main, "h") - (y + h);
    let placement = json!({
        "position": [((x + w * margin) * scale) as i32, ((top + h * margin) * scale) as i32],
        "size": [(w * (1.0 - 2.0 * margin) * scale) as u32, (h * (1.0 - 2.0 * margin) * scale) as u32],
    });
    std::fs::create_dir_all(home).map_err(|e| format!("{}: {e}", home.display()))?;
    let file = home.join(herdr_frontend::home::WINDOW);
    std::fs::write(&file, placement.to_string()).map_err(|e| format!("{}: {e}", file.display()))?;
    eprintln!("latency: the window opens on {name}");
    Ok(())
}

/// The regression check: the trace has as many floods as the run ran, and each showed a new
/// frame on at least [`MIN_SHOWN`] of its refreshes.
fn check(text: &str, expected: usize) -> Result<(), String> {
    let lines = parse_lines(text);
    let floods = floods(&lines);
    if floods.len() != expected {
        return Err(format!(
            "expected {expected} floods in the trace, found {}: a flood's frames stalled for over \
             a second, or the window was covered",
            floods.len()
        ));
    }
    let slow: Vec<String> = floods
        .iter()
        .filter(|f| f.shown_share() < MIN_SHOWN)
        .map(|f| {
            format!(
                "flood {} showed {:.0}% of its refreshes",
                f.index + 1,
                f.shown_share() * 100.0
            )
        })
        .collect();
    if slow.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} (needs {:.0}%)",
            slow.join(", "),
            MIN_SHOWN * 100.0
        ))
    }
}

/// The window's size in pixels, from the tree of the last frame it drew.
fn window_pixels(app: &App) -> Option<(f64, f64)> {
    let tree = app.probe(&json!({ "tree": true })).ok()?;
    let tree = tree.get("tree").unwrap_or(&tree);
    let scale = tree["scale"].as_f64()?;
    let viewport = tree["viewport"].as_array()?;
    let (w, h) = match viewport.as_slice() {
        [w, h] | [_, _, w, h] => (w.as_f64()?, h.as_f64()?),
        _ => return None,
    };
    Some((w * scale, h * scale))
}

/// Brings the window forward on the first space, as [`measure`] does, types `--run`'s command
/// into the split tab's shell if there is one (a program streaming output, say), and measures
/// the window ([`idle::phases`]), then each `--stream` with no agent working.
fn at_rest(
    options: &Options,
    app: &App,
    core: &isolated::Core,
    world: &seed::World,
    logs: idle::Logs,
    seconds: f64,
) -> Result<Vec<report::Phase>, String> {
    app.probe(&json!({ "raise": true }))?;
    let (code, reply) = app.cli(core, &["do", "space.select", r#"{"index":1}"#])?;
    if code != 0 {
        return Err(format!("space.select: {reply}"));
    }
    app.settle(Duration::from_secs(3));
    if let Some(command) = &options.run {
        app.probe(&json!({ "type": format!("{command}\n") }))?;
    }
    if options.popup {
        app.probe(&json!({ "keys": "cmd-shift-p" }))?;
        app.settle(Duration::from_secs(1));
    }
    let pid = app.pid().ok_or("the window isn't running")?;
    let mut phases = idle::phases(world, pid, logs, seconds)?;
    if options.streams.is_empty() {
        return Ok(phases);
    }
    idle::set_working(world, false)?;
    for name in &options.streams {
        let command = streams::command(name, &core.scratch)?;
        eprintln!("latency: measuring {seconds} s streaming {name}");
        app.probe(&json!({ "type": format!("{command}\n") }))?;
        std::thread::sleep(idle::STREAM_WARMUP);
        let phase = idle::measure(&format!("streaming {name}"), seconds, Some(pid), Some(logs));
        app.probe(&json!({ "keys": "ctrl-c" }))?;
        std::thread::sleep(Duration::from_millis(500));
        app.probe(&json!({ "type": "clear\n" }))?;
        std::thread::sleep(Duration::from_secs(2));
        phases.push(phase?);
    }
    Ok(phases)
}

/// Types into the split tab's shell: keys one at a time with a gap, then the floods, with keys
/// typed during the first.
fn measure(
    options: &Options,
    app: &App,
    core: &isolated::Core,
    trace: &Path,
) -> Result<(), String> {
    // A covered window draws nothing, so nothing would reach the screen: bring it forward, as
    // a second launch does. A tiling window manager may still leave it under others; the
    // report then counts the frames macOS skipped.
    app.probe(&json!({ "raise": true }))?;
    let (code, reply) = app.cli(core, &["do", "space.select", r#"{"index":1}"#])?;
    if code != 0 {
        return Err(format!("space.select: {reply}"));
    }
    app.settle(Duration::from_secs(3));
    if let Some(command) = &options.run {
        app.probe(&json!({ "type": format!("{command}\n") }))?;
        app.settle(Duration::from_secs(3));
    }
    let letters = "abcdefghijklmnopqrstuvwxyz";
    let mut typed = 0;
    for i in 0..options.keys {
        // A fresh line every 40 keys, so the line never wraps.
        let key = if i % 40 == 39 {
            "ctrl-u".to_owned()
        } else {
            letters[i % 26..i % 26 + 1].to_owned()
        };
        app.probe(&json!({ "keys": key }))?;
        typed += 1;
        // Spread the keys across the display's refresh, as a person's are.
        let jitter = Duration::from_micros((i as u64 * 7919) % 16_667);
        std::thread::sleep(options.gap + jitter);
    }
    app.probe(&json!({ "keys": "ctrl-u" }))?;
    std::thread::sleep(Duration::from_millis(300));
    for (n, flood) in options.floods.iter().enumerate() {
        let command = flood_command(flood, &core.scratch)?;
        eprintln!("latency: flood {}: {flood}", n + 1);
        app.probe(&json!({ "type": format!("{command}\n") }))?;
        if n == 0 {
            // Keys typed while it floods: what typing behind a busy program costs.
            std::thread::sleep(Duration::from_millis(200));
            for i in 0..10 {
                app.probe(&json!({ "keys": &letters[i..i + 1] }))?;
                typed += 1;
                std::thread::sleep(Duration::from_millis(150));
            }
        }
        // Wait on the trace rather than the window: asking for its element tree while it
        // floods would take UI time from the very frames being measured.
        if !wait_quiet(trace, Duration::from_secs(60)) {
            return Err(format!("flood {flood} didn't end within a minute"));
        }
        app.probe(&json!({ "keys": "ctrl-u" }))?;
        app.probe(&json!({ "type": "clear\n" }))?;
        app.settle(Duration::from_secs(3));
        std::thread::sleep(BETWEEN_FLOODS);
    }
    eprintln!("latency: typed {typed} keys");
    Ok(())
}

/// What's typed into the shell to run a flood, with the files it needs written under `dir`.
fn flood_command(name: &str, dir: &Path) -> Result<String, String> {
    let write = |file: &str, body: &[u8]| -> Result<String, String> {
        let path = dir.join(file);
        std::fs::write(&path, body).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(format!("'{}'", path.display()))
    };
    Ok(match name {
        // About 75 MB, as fast as the pipe goes: a few seconds.
        "yes" => "yes 0123456789abcdefghijklmnopqrstuvwxyz | head -n 2000000".to_owned(),
        // About 14 MB of numbered lines in colors, read ten times over: a few seconds.
        "cat" => {
            let file = write("flood.txt", &numbered_lines())?;
            format!("cat {}", vec![file; 10].join(" "))
        }
        // A full-screen program on the alternate screen, repainting every row with new text
        // inside synchronized output (mode 2026) as fast as it can, for four seconds.
        "tui" => format!("perl {}", write("repaint.pl", REPAINT.as_bytes())?),
        other => {
            return Err(format!(
                "no flood {other:?} (floods: {})",
                FLOODS.join(", ")
            ));
        }
    })
}

/// The `cat` flood's file: about 14 MB of numbered lines in colors.
fn numbered_lines() -> Vec<u8> {
    let mut body = Vec::with_capacity(15 << 20);
    for n in 0..200_000u32 {
        let line = format!(
            "\x1b[3{}m{n:>8}\x1b[0m the quick brown fox jumps over the lazy dog {:08x}\n",
            n % 8,
            n.wrapping_mul(2_654_435_761)
        );
        body.extend_from_slice(line.as_bytes());
    }
    body
}

/// The `tui` flood: four seconds of repaints, or as many as its argument says, until
/// interrupted.
const REPAINT: &str = r#"$| = 1;
my ($rows, $cols) = split ' ', `stty size`;
my $run = 1;
$SIG{INT} = sub { $run = 0 };
print "\e[?1049h\e[?25l";
my $end = time + ($ARGV[0] || 4);
for (my $n = 0; $run && time < $end; $n++) {
    my $frame = "\e[?2026h";
    for my $y (1 .. $rows) {
        my $text = sprintf("frame %7d row %3d ", $n, $y) x 20;
        $frame .= sprintf("\e[%d;1H\e[3%dm%s", $y, ($n + $y) % 8, substr($text, 0, $cols));
    }
    print $frame . "\e[0m\e[?2026l";
}
print "\e[?25h\e[?1049l";
"#;

/// Waits until the trace has had no flood-sized snapshot for a second, at most `max`: true once
/// it has.
fn wait_quiet(trace: &Path, max: Duration) -> bool {
    let start = std::time::Instant::now();
    let mut read = 0;
    let mut last_busy = std::time::Instant::now();
    while start.elapsed() < max {
        std::thread::sleep(Duration::from_millis(200));
        let Ok(text) = std::fs::read_to_string(trace) else {
            continue;
        };
        // Only whole lines: the last may still be being written.
        let end = text.rfind('\n').map_or(0, |i| i + 1);
        let busy = text[read.min(end)..end]
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .any(|l| l["bytes"].as_u64().is_some_and(|b| b >= FLOOD_BYTES));
        read = end;
        if busy {
            last_busy = std::time::Instant::now();
        } else if last_busy.elapsed() >= Duration::from_secs(1) {
            return true;
        }
    }
    false
}

/// The report: each stage's share of an interaction's time, the totals, and the frame pacing.
fn summarize(text: &str) -> String {
    let lines = parse_lines(text);
    let probes: Vec<&Value> = lines.iter().filter(|l| l.get("input").is_some()).collect();
    let frames: Vec<&Value> = lines.iter().filter(|l| l.get("frame").is_some()).collect();
    let mut out = String::new();
    let complete: Vec<&&Value> = probes
        .iter()
        .filter(|p| p.get("presented").is_some())
        .collect();
    let skipped = frames.iter().filter(|f| f.get("skipped").is_some()).count();
    let urgent = frames.iter().filter(|f| f["urgent"] == true).count();
    out.push_str(&format!(
        "{} interactions, {} reached the screen; {} frames drawn, {urgent} of them urgent \
         (for an echo), {skipped} skipped (the window was covered)\n\n",
        probes.len(),
        complete.len(),
        frames.len() - skipped,
    ));
    // Each step over every interaction that got that far; the totals over those that reached
    // the screen.
    for input in ["key", "click", "text"] {
        let these: Vec<&Value> = probes
            .iter()
            .filter(|p| p["input"] == input)
            .copied()
            .collect();
        if these.is_empty() {
            continue;
        }
        out.push_str(&header(&format!("{input}s ({}), ms", these.len())));
        for (i, (stage, what)) in STEPS.iter().enumerate() {
            let before = STAGES[i];
            let gaps: Vec<f64> = these
                .iter()
                .filter_map(|p| Some(p[stage].as_f64()? - p[before].as_f64()?))
                .collect();
            if gaps.is_empty() {
                continue;
            }
            out.push_str(&row(what, &gaps));
        }
        // A frame that drew without building rows (or a trace from before `built`) still has
        // a frame: the UI's whole part of it, from the snapshot taken.
        let frame: Vec<f64> = these
            .iter()
            .filter_map(|p| Some(p["drawn"].as_f64()? - p["taken"].as_f64()?))
            .collect();
        if !frame.is_empty() {
            out.push_str(&row("taken to the frame encoded, in all", &frame));
        }
        let total = |from: &str| -> Vec<f64> {
            complete
                .iter()
                .filter(|p| p["input"] == input)
                .filter_map(|p| Some(p["presented"].as_f64()? - p[from].as_f64()?))
                .collect()
        };
        let ours: Vec<f64> = complete
            .iter()
            .filter(|p| p["input"] == input)
            .filter_map(|p| {
                let all = p["presented"].as_f64()? - p["handler"].as_f64()?;
                let theirs = p["echo"].as_f64()? - p["sent"].as_f64()?;
                Some(all - theirs)
            })
            .collect();
        let handler = total("handler");
        if !handler.is_empty() {
            out.push_str(&row("handler to on screen", &handler));
            out.push_str(&row("  of which ours (not DATA to echo)", &ours));
        }
        let os = total("os");
        if !os.is_empty() {
            out.push_str(&row("OS event to on screen", &os));
        }
        out.push('\n');
    }
    out.push_str(&pacing(&frames));
    out.push_str(&flood_report(&lines));
    out
}

fn parse_lines(text: &str) -> Vec<Value> {
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// One flood found in a trace: a run of flood-sized snapshots of one terminal
/// ([`FLOOD_BYTES`], [`FLOOD_GAP_MS`], [`FLOOD_MIN_MS`]), and the frames drawn meanwhile.
struct Flood<'a> {
    index: usize,
    terminal: u64,
    /// From its first snapshot published to its last, ms on the trace's clock.
    from: f64,
    to: f64,
    period: f64,
    publishes: Vec<&'a Value>,
    /// The frames that took a snapshot from it, drawn in the run (and up to a refresh after).
    frames: Vec<&'a Value>,
}

impl Flood<'_> {
    fn refreshes(&self) -> f64 {
        (self.to - self.from) / self.period
    }

    /// The frames that reached the screen.
    fn shown(&self) -> Vec<f64> {
        self.frames
            .iter()
            .filter_map(|f| f["presented"].as_f64())
            .collect()
    }

    /// The share of its refreshes that showed a new frame: frames shown over refreshes.
    fn shown_share(&self) -> f64 {
        let shown = self.shown();
        match (shown.first(), shown.last()) {
            (Some(first), Some(last)) if shown.len() > 1 => {
                (shown.len() - 1) as f64 / ((last - first) / self.period)
            }
            _ => 0.0,
        }
    }
}

/// The floods in a trace, in the order they ran.
fn floods(lines: &[Value]) -> Vec<Flood<'_>> {
    let hz = lines
        .iter()
        .filter_map(|l| l["hz"].as_f64())
        .next_back()
        .unwrap_or(60.0);
    let period = 1000.0 / hz;
    let frames: Vec<&Value> = lines.iter().filter(|l| l.get("frame").is_some()).collect();
    let busy: Vec<&Value> = lines
        .iter()
        .filter(|l| l["bytes"].as_u64().is_some_and(|b| b >= FLOOD_BYTES))
        .collect();
    let mut runs: Vec<Vec<&Value>> = Vec::new();
    for publish in busy {
        let at = publish["publish"].as_f64().unwrap_or(0.0);
        match runs.last_mut() {
            Some(run)
                if run.last().is_some_and(|last| {
                    last["terminal"] == publish["terminal"]
                        && at - last["publish"].as_f64().unwrap_or(0.0) <= FLOOD_GAP_MS
                }) =>
            {
                run.push(publish)
            }
            _ => runs.push(vec![publish]),
        }
    }
    runs.into_iter()
        .filter_map(|run| {
            let from = run.first()?["publish"].as_f64()?;
            let to = run.last()?["publish"].as_f64()?;
            (to - from >= FLOOD_MIN_MS).then_some((from, to, run))
        })
        .enumerate()
        .map(|(index, (from, to, publishes))| Flood {
            index,
            terminal: publishes[0]["terminal"].as_u64().unwrap_or(0),
            from,
            to,
            period,
            frames: frames
                .iter()
                .filter(|f| f["snapshots"].as_u64().is_some_and(|n| n > 0))
                .filter(|f| {
                    f["drawn"]
                        .as_f64()
                        .is_some_and(|d| d >= from && d <= to + period)
                })
                .copied()
                .collect(),
            publishes,
        })
        .collect()
}

/// Each flood's frames stage by stage: how many of the display's refreshes got a snapshot
/// published, a frame drawn and a frame shown, and the gaps between them.
fn flood_report(lines: &[Value]) -> String {
    let mut out = String::new();
    for flood in floods(lines) {
        let span = flood.to - flood.from;
        let refreshes = flood.refreshes();
        let published: Vec<f64> = flood
            .publishes
            .iter()
            .filter_map(|p| p["publish"].as_f64())
            .collect();
        let bytes: u64 = flood
            .publishes
            .iter()
            .filter_map(|p| p["bytes"].as_u64())
            .sum();
        let drawn: Vec<f64> = flood
            .frames
            .iter()
            .filter_map(|f| f["drawn"].as_f64())
            .collect();
        let shown = flood.shown();
        out.push_str(&format!(
            "\nflood {} (terminal {}): {:.1} s, {:.1} MB/s parsed, {refreshes:.0} refreshes\n",
            flood.index + 1,
            flood.terminal,
            span / 1e3,
            bytes as f64 / span / 1e3,
        ));
        out.push_str(&format!(
            "{:<45}{:>5}  {:>7}  {:>8}\n",
            "  stage", "fps", "count", "missed"
        ));
        let fps = |times: &[f64]| match (times.first(), times.last()) {
            (Some(a), Some(b)) if b > a => (times.len() - 1) as f64 * 1e3 / (b - a),
            _ => 0.0,
        };
        for (what, times) in [
            ("snapshots published", &published),
            ("frames drawn with a snapshot", &drawn),
            ("frames shown", &shown),
        ] {
            let missed = (refreshes - times.len() as f64).max(0.0);
            out.push_str(&format!(
                "  {what:<43}{:>5.1}  {:>7}  {missed:>8.0}\n",
                fps(times),
                times.len()
            ));
        }
        out.push_str(&format!(
            "  shown on {:.0}% of the refreshes between its first and last frame shown\n",
            flood.shown_share() * 100.0
        ));
        out.push_str(&header("  ms"));
        let gaps = |times: &[f64]| -> Vec<f64> { times.windows(2).map(|w| w[1] - w[0]).collect() };
        for (what, values) in [
            ("between snapshots published", gaps(&published)),
            ("between frames drawn", gaps(&drawn)),
            ("between frames shown", gaps(&shown)),
        ] {
            if !values.is_empty() {
                out.push_str(&row(what, &values));
            }
        }
        let field = |name: &str| -> Vec<f64> {
            flood
                .frames
                .iter()
                .filter_map(|f| f[name].as_f64())
                .collect()
        };
        let between = |a: &str, b: &str| -> Vec<f64> {
            flood
                .frames
                .iter()
                .filter_map(|f| Some(f[b].as_f64()? - f[a].as_f64()?))
                .collect()
        };
        let build: Vec<f64> = flood
            .publishes
            .iter()
            .filter_map(|p| p["build_ms"].as_f64())
            .collect();
        let kib: Vec<f64> = flood
            .publishes
            .iter()
            .filter_map(|p| Some(p["bytes"].as_f64()? / 1024.0))
            .collect();
        for (what, values) in [
            ("output per snapshot, KiB", kib),
            ("snapshot build", build),
            (
                "frame start to its target refresh",
                between("started", "target"),
            ),
            ("update (poll, view, paint)", field("update_ms")),
            ("encode", field("encode_ms")),
            ("encoded to on screen", between("drawn", "presented")),
        ] {
            if !values.is_empty() {
                out.push_str(&row(what, &values));
            }
        }
    }
    out
}

/// The frame pacing: the display's refresh, the gaps between frames shown back to back, how
/// many refreshes were missed while drawing continuously, and the frames' CPU time.
fn pacing(frames: &[&Value]) -> String {
    let mut out = String::new();
    let hz: Vec<f64> = frames.iter().filter_map(|f| f["hz"].as_f64()).collect();
    let refresh = hz.last().copied();
    match refresh {
        Some(hz) => out.push_str(&format!("display refresh: {hz:.1} Hz\n")),
        None => out.push_str("display refresh: not reported\n"),
    }
    let period = 1000.0 / refresh.unwrap_or(60.0);
    let presented: Vec<f64> = frames
        .iter()
        .filter_map(|f| f["presented"].as_f64())
        .collect();
    // Frames shown back to back: a gap under three refreshes is the window drawing continuously.
    let gaps: Vec<f64> = presented
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|g| *g < 3.0 * period)
        .collect();
    if !gaps.is_empty() {
        out.push_str(&header("frames, ms"));
        out.push_str(&row("between frames shown in a run", &gaps));
        let missed = gaps.iter().filter(|g| **g > 1.5 * period).count();
        out.push_str(&format!(
            "  {missed} of {} gaps in a run missed a refresh\n",
            gaps.len()
        ));
    }
    let lag: Vec<f64> = frames
        .iter()
        .filter_map(|f| Some(f["presented"].as_f64()? - f["drawn"].as_f64()?))
        .collect();
    if !lag.is_empty() {
        out.push_str(&row("encoded to on screen", &lag));
    }
    for (name, what) in [
        ("update_ms", "update (poll, view, paint)"),
        ("encode_ms", "encode"),
    ] {
        let values: Vec<f64> = frames.iter().filter_map(|f| f[name].as_f64()).collect();
        if !values.is_empty() {
            out.push_str(&row(what, &values));
        }
    }
    out
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        keys: 60,
        gap: Duration::from_millis(150),
        floods: Vec::new(),
        display: None,
        fill: false,
        idle: None,
        streams: Vec::new(),
        ghostty: false,
        no_shadow: false,
        run: None,
        popup: false,
        app: None,
        summarize: None,
    };
    let mut args = args.peekable();
    let mut all_floods = true;
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--keys" => options.keys = value()?.parse().map_err(|_| "--keys takes a count")?,
            "--gap" => {
                let ms: u64 = value()?.parse().map_err(|_| "--gap takes milliseconds")?;
                options.gap = Duration::from_millis(ms);
            }
            "--no-flood" => all_floods = false,
            "--flood" => {
                let name = value()?;
                if !FLOODS.contains(&name.as_str()) {
                    return Err(format!("no flood {name:?} (floods: {})", FLOODS.join(", ")));
                }
                options.floods.push(name);
                all_floods = false;
            }
            "--display" => options.display = Some(value()?),
            "--fill" => options.fill = true,
            "--idle" => {
                let seconds: f64 = value()?.parse().map_err(|_| "--idle takes seconds")?;
                if seconds.is_nan() || seconds < 1.0 {
                    return Err("--idle takes at least 1 second".into());
                }
                options.idle = Some(seconds);
            }
            "--stream" => {
                let name = value()?;
                if name == "all" {
                    options.streams = streams::STREAMS.iter().map(|s| s.to_string()).collect();
                } else if streams::STREAMS.contains(&name.as_str()) {
                    options.streams.push(name);
                } else {
                    return Err(format!(
                        "no stream {name:?} (streams: {}, all)",
                        streams::STREAMS.join(", ")
                    ));
                }
            }
            "--ghostty" => options.ghostty = true,
            "--no-shadow" => options.no_shadow = true,
            "--run" => options.run = Some(value()?),
            "--popup" => options.popup = true,
            "--app" => options.app = Some(from_cwd(value()?)),
            "--summarize" => options.summarize = Some(from_cwd(value()?)),
            other => return Err(format!("unknown argument {other:?} (see docs/latency.md)")),
        }
    }
    if !options.streams.is_empty() && options.idle.is_none() {
        return Err("--stream needs --idle".into());
    }
    if options.popup && (options.idle.is_none() || options.ghostty) {
        return Err("--popup needs --idle, and measures herdr-frontend only".into());
    }
    if options.no_shadow && !options.ghostty {
        return Err("--no-shadow needs --ghostty".into());
    }
    // `--run`'s program doesn't end: the first stream's command would be typed into it rather
    // than the shell, and its phase would measure `--run`'s program under the stream's name.
    if options.run.is_some() && !options.streams.is_empty() {
        return Err(
            "--run and --stream can't go together: --run's program would still be \
                    running when the first stream is typed"
                .into(),
        );
    }
    if options.ghostty {
        if options.idle.is_none() {
            return Err("--ghostty needs --idle".into());
        }
        // The Ghostty run would ignore these, so it wouldn't measure what they ask for.
        let ignored = [
            (
                options.run.is_some(),
                "--run",
                "its shell runs only the streams",
            ),
            (
                options.display.is_some(),
                "--display",
                "its window always opens on the main display",
            ),
            (
                options.fill,
                "--fill",
                "its window always covers the display",
            ),
            (
                options.app.is_some(),
                "--app",
                "it measures Ghostty.app, not herdr-frontend",
            ),
        ];
        if let Some((_, flag, why)) = ignored.iter().find(|(given, ..)| *given) {
            return Err(format!("--ghostty doesn't take {flag}: {why}"));
        }
    }
    if all_floods {
        options.floods = FLOODS.iter().map(|f| f.to_string()).collect();
    }
    Ok(options)
}

/// Checks [`parse`] against invocations it must take and combinations it must refuse, so a
/// regression fails plain `cargo test`, which opens no window.
fn check_options() -> Result<usize, String> {
    const TAKEN: &[&[&str]] = &[
        &[],
        &[
            "--keys", "10", "--gap", "50", "--flood", "yes", "--run", "top",
        ],
        &["--no-flood", "--display", "LS27", "--fill"],
        &["--idle", "5"],
        &["--idle", "5", "--run", "top"],
        &["--idle", "5", "--popup", "--fill"],
        &["--idle", "5", "--stream", "yes", "--stream", "agent"],
        &["--idle", "5", "--stream", "all", "--fill"],
        &["--idle", "5", "--stream", "all", "--ghostty"],
        &["--idle", "5", "--stream", "cat", "--ghostty", "--no-shadow"],
        &["--idle", "5", "--no-shadow", "--ghostty"],
        &["--ghostty", "--idle", "5"],
        &["--app", "/tmp/herdr-frontend-fp"],
        &[
            "--idle",
            "5",
            "--stream",
            "all",
            "--fill",
            "--display",
            "LS27",
            "--app",
            "/tmp/herdr-frontend-fp",
        ],
        &["--summarize", "trace.jsonl"],
    ];
    const REFUSED: &[(&[&str], &str)] = &[
        (&["--stream", "yes"], "--stream needs --idle"),
        (&["--stream", "all", "--ghostty"], "--stream needs --idle"),
        (&["--no-shadow"], "--no-shadow needs --ghostty"),
        (&["--popup"], "--popup needs --idle"),
        (
            &["--idle", "5", "--popup", "--ghostty"],
            "--popup needs --idle",
        ),
        (
            &["--idle", "5", "--no-shadow"],
            "--no-shadow needs --ghostty",
        ),
        (
            &["--idle", "5", "--run", "top", "--stream", "yes"],
            "--run and --stream",
        ),
        (
            &["--idle", "5", "--stream", "all", "--run", "top"],
            "--run and --stream",
        ),
        (
            &[
                "--idle",
                "5",
                "--stream",
                "yes",
                "--ghostty",
                "--run",
                "top",
            ],
            "--run and --stream",
        ),
        (&["--ghostty"], "--ghostty needs --idle"),
        (&["--ghostty", "--no-shadow"], "--ghostty needs --idle"),
        (
            &["--ghostty", "--app", "/tmp/herdr-frontend-fp"],
            "--ghostty needs --idle",
        ),
        (
            &["--idle", "5", "--ghostty", "--run", "top"],
            "--ghostty doesn't take --run",
        ),
        (
            &["--idle", "5", "--ghostty", "--display", "LS27"],
            "--ghostty doesn't take --display",
        ),
        (
            &["--idle", "5", "--stream", "all", "--ghostty", "--fill"],
            "--ghostty doesn't take --fill",
        ),
        (
            &[
                "--app",
                "/tmp/herdr-frontend-fp",
                "--idle",
                "5",
                "--ghostty",
            ],
            "--ghostty doesn't take --app",
        ),
        (
            &[
                "--idle",
                "5",
                "--ghostty",
                "--no-shadow",
                "--app",
                "/tmp/herdr-frontend-fp",
            ],
            "--ghostty doesn't take --app",
        ),
    ];
    let parsed = |args: &[&str]| parse(args.iter().map(|a| a.to_string()));
    for args in TAKEN {
        if let Err(e) = parsed(args) {
            return Err(format!("{args:?} should be taken, but: {e}"));
        }
    }
    for (args, expected) in REFUSED {
        match parsed(args) {
            Ok(_) => return Err(format!("{args:?} should be refused ({expected})")),
            Err(e) if !e.contains(expected) => {
                return Err(format!(
                    "{args:?} should be refused with {expected:?}, not {e:?}"
                ));
            }
            Err(_) => {}
        }
    }
    // `just latency` names its release build in APP_VAR, not as `--app`, so a run without one
    // parses with none, and `--ghostty` takes it; the app comes from `--app`, then APP_VAR.
    let app = |args: &[&str]| parsed(args).map(|o| o.app);
    if app(&["--idle", "5", "--ghostty"])?.is_some() {
        return Err("a run without --app should parse with no app".into());
    }
    let given = Path::new("/tmp/given");
    if app(&["--app", "/tmp/given"])?.as_deref() != Some(given) {
        return Err("--app should name the app".into());
    }
    let default = || Some(std::ffi::OsString::from("/tmp/default"));
    let resolved = [
        (frontend(Some(given), default()), given.to_path_buf()),
        (frontend(None, default()), PathBuf::from("/tmp/default")),
        (
            frontend(None, None),
            PathBuf::from(env!("CARGO_BIN_EXE_herdr-frontend")),
        ),
    ];
    for (got, expected) in &resolved {
        if got != expected {
            return Err(format!(
                "the app should be {}, not {}",
                expected.display(),
                got.display()
            ));
        }
    }
    Ok(TAKEN.len() + REFUSED.len() + 2 + resolved.len())
}

/// The app to measure: `--app` if given, else the default `just latency` set ([`APP_VAR`]), else
/// the debug build `cargo test` made.
fn frontend(app: Option<&Path>, default: Option<std::ffi::OsString>) -> PathBuf {
    app.map(Path::to_path_buf)
        .or_else(|| default.map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_herdr-frontend")))
}

/// A path from the arguments, relative to where `just latency` ran ([`CWD_VAR`]).
fn from_cwd(path: String) -> PathBuf {
    match std::env::var_os(CWD_VAR) {
        Some(cwd) => Path::new(&cwd).join(path),
        None => PathBuf::from(path),
    }
}

/// The Cargo target folder this binary was built into (`target/debug/deps/latency-…`).
fn target_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    exe.ancestors()
        .nth(3)
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("no target folder above {}", exe.display()))
}

fn output(program: &str, args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new(program)
        .args(args)
        .output()
        .map_err(|e| format!("{program}: {e}"))?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
