//! The system's GPU counters `--idle` reads ([`idle`](crate::idle)): each process's GPU time so
//! far, which process composites the screen, and how busy the GPU was.
//!
//! - **macOS:** each process's `accumulatedGPUTime` from its Metal clients in the I/O Registry
//!   (`ioreg`'s `AGXDeviceUserClient` entries); the compositor is WindowServer; the busy share is
//!   the accelerator's `Device Utilization %`, sampled every half second.
//! - **Linux:** each process's DRM clients' time on the engine that draws, from
//!   `/proc/<pid>/fdinfo` (the kernel's `drm-usage-stats`: i915's and v3d's `render`, amdgpu's
//!   `gfx`, msm's `gpu`); the compositor is the process serving `$WAYLAND_DISPLAY`; the busy share
//!   is every client's time on that engine over the time measured. Only the person's own
//!   processes can be read, which on a desktop is every process that draws. A driver that
//!   publishes GPU cycles instead of time (Intel's xe: `drm-cycles-*`) isn't read yet: the
//!   measurement stops rather than report nothing as no cost.
//!
//! The fdinfo parts are Linux's (`linux::times`); `tests/suite/latency_harness.rs` checks them on
//! every OS.

use std::collections::HashMap;

/// Each GPU client process's GPU time so far, ns, by process id, with the process's name.
pub type Times = HashMap<u32, (String, u64)>;

/// The busy share of the GPU over a phase, percent: the mean of `samples` where the system has
/// an instant counter (macOS), or every client's time over the phase's `seconds` (Linux): what
/// each process still running took since `before`, from 0 for one that started meanwhile. One
/// that quit meanwhile isn't in `after`, and its last part goes uncounted.
pub fn busy(samples: &[f64], before: &Times, after: &Times, seconds: f64) -> f64 {
    if cfg!(target_os = "linux") {
        let took: u64 = after
            .iter()
            .map(|(pid, (_, ns))| ns.saturating_sub(before.get(pid).map_or(0, |t| t.1)))
            .sum();
        took as f64 / 1e7 / seconds
    } else {
        samples.iter().sum::<f64>() / samples.len().max(1) as f64
    }
}

/// The `drm-engine-<name>` that draws, per driver: the engine a renderer's and a compositor's
/// work runs on.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
const DRAWING_ENGINES: [&str; 3] = ["render", "gfx", "gpu"];

/// A DRM client's `(device, id)` and its drawing engine's time, ns, from an fdinfo file: `None`
/// for the time when the client's driver publishes none (xe's `drm-cycles-*`).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn drm_client(text: &str) -> Option<((String, u64), Option<u64>)> {
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key)?.strip_prefix(':'))
            .map(str::trim)
    };
    let id = field("drm-client-id")?.parse().ok()?;
    let device = field("drm-pdev").unwrap_or_default().to_owned();
    let times: Vec<u64> = DRAWING_ENGINES
        .iter()
        .filter_map(|e| field(&format!("drm-engine-{e}")))
        .filter_map(|v| v.strip_suffix(" ns")?.trim().parse::<u64>().ok())
        .collect();
    Some((
        (device, id),
        (!times.is_empty()).then(|| times.iter().sum()),
    ))
}

#[cfg(not(target_os = "linux"))]
pub use macos::{compositor, sample, times};

#[cfg(target_os = "linux")]
pub use linux::{compositor, sample, times};

#[cfg(not(target_os = "linux"))]
mod macos {
    use super::Times;

    fn output(program: &str, args: &[&str]) -> Result<String, String> {
        let out = std::process::Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("{program}: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "{program} failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// Every Metal client's GPU time so far, summed by process.
    pub fn times() -> Result<Times, String> {
        let text = output(
            "ioreg",
            &["-r", "-c", "AGXDeviceUserClient", "-w", "0", "-d", "1"],
        )?;
        let mut times = Times::new();
        // One entry per client: `+-o AGXDeviceUserClient <…> { "AppUsage" = (…)
        // "IOUserClientCreator" = "pid 430, WindowServer" … }`, its properties in no fixed order.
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
    pub fn sample() -> Result<Option<f64>, String> {
        let text = output(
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
            .map(Some)
            .map_err(|_| "ioreg's GPU utilization isn't a number".into())
    }

    /// WindowServer's process id.
    pub fn compositor(times: &Times) -> Result<u32, String> {
        times
            .iter()
            .find(|(_, (name, _))| name == "WindowServer")
            .map(|(pid, _)| *pid)
            .ok_or_else(|| "no WindowServer among the GPU's clients".into())
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashSet;
    use std::path::PathBuf;

    use super::Times;

    /// Every DRM client's time on its drawing engine so far, summed by process. A client
    /// (`drm-client-id` on a device, `drm-pdev`) is counted once, under the first process found
    /// holding it, however many descriptors share it. An error when no client publishes that
    /// time, which would read as a GPU costing nothing.
    pub fn times() -> Result<Times, String> {
        let mut times = Times::new();
        let mut seen = HashSet::new();
        let (mut clients, mut timed) = (0, 0);
        let procs = std::fs::read_dir("/proc").map_err(|e| format!("/proc: {e}"))?;
        for entry in procs.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|n| n.parse::<u32>().ok())
            else {
                continue;
            };
            let Ok(fds) = std::fs::read_dir(entry.path().join("fdinfo")) else {
                continue;
            };
            for fd in fds.flatten() {
                let Ok(text) = std::fs::read_to_string(fd.path()) else {
                    continue;
                };
                let Some(client) = super::drm_client(&text) else {
                    continue;
                };
                if !seen.insert(client.0) {
                    continue;
                }
                clients += 1;
                let Some(ns) = client.1 else { continue };
                timed += 1;
                let name = std::fs::read_to_string(entry.path().join("comm"))
                    .map(|n| n.trim().to_owned())
                    .unwrap_or_default();
                let slot = times.entry(pid).or_insert_with(|| (name, 0));
                slot.1 += ns;
            }
        }
        if clients == 0 {
            return Err(
                "no DRM clients in /proc/*/fdinfo: the GPU's driver publishes no usage \
                        stats, or they can't be read"
                    .into(),
            );
        }
        if timed == 0 {
            return Err(format!(
                "{clients} DRM clients, and none publishes its drawing engine's time \
                 (drm-engine-render, -gfx or -gpu, in ns): a driver that counts cycles instead, \
                 like Intel's xe (drm-cycles-*), isn't supported yet"
            ));
        }
        Ok(times)
    }

    /// No instant counter: [`busy`](super::busy) reads every client's time instead.
    pub fn sample() -> Result<Option<f64>, String> {
        Ok(None)
    }

    /// The process serving `$WAYLAND_DISPLAY`: the peer of a connection to its socket.
    pub fn compositor(_: &Times) -> Result<u32, String> {
        use std::os::fd::AsRawFd;
        let display = std::env::var_os("WAYLAND_DISPLAY").ok_or("no WAYLAND_DISPLAY")?;
        let mut path = PathBuf::from(&display);
        if path.is_relative() {
            let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or("no XDG_RUNTIME_DIR")?;
            path = PathBuf::from(dir).join(display);
        }
        let socket = std::os::unix::net::UnixStream::connect(&path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let mut cred = libc::ucred {
            pid: 0,
            uid: 0,
            gid: 0,
        };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: `cred` and `len` are valid for writes of a `ucred`, which SO_PEERCRED fills.
        let rc = unsafe {
            libc::getsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut len,
            )
        };
        if rc != 0 || cred.pid <= 0 {
            return Err(format!(
                "{}: no peer process: {}",
                path.display(),
                std::io::Error::last_os_error()
            ));
        }
        Ok(cred.pid as u32)
    }
}
