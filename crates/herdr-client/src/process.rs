//! Child processes that never hold each other's pipes, or herdr-frontend's sockets.
//!
//! On macOS, Rust's `Command` makes a child's pipes with `pipe()` and sets `FD_CLOEXEC` on them
//! only afterwards (there's no `pipe2`). A child another thread starts in between inherits them,
//! and reading the first child's output to its end then waits until that unrelated child exits:
//! an `hc connect` that runs for the whole session, say. Sockets are made the same way (there's
//! no `SOCK_CLOEXEC` or `accept4`): a child that inherits a listener keeps it listening after it
//! closes, and a window that died looks alive to the next launch. These rules close that:
//!
//! - every child herdr-frontend starts goes through [`spawn`], which holds one process-wide lock,
//!   so no child starts while another's pipes are still open without close-on-exec;
//! - listeners, and the connections they accept, are made under the same lock
//!   ([`without_children`], [`accept`]). A client's end (`UnixStream::connect`) needn't be: a
//!   copy keeps no listener listening, and an end that must be seen goes through `shutdown`,
//!   whatever holds a copy;
//! - a child whose output is read ([`output`]) writes it to scratch files, which open
//!   close-on-exec in one call and have no end to wait for, and is waited for with a deadline
//!   ([`wait_with_deadline`]). A secret goes through a pipe instead, never a file: a child's
//!   input ([`output_with_input`]), or a short output read once it has exited
//!   ([`secret_output`]). [`spawn`] makes the pipe, so it's close-on-exec before another child
//!   can start.
//!
//! A socket that closes can still answer for a moment, lock or not: a child that is starting
//! holds a copy of every descriptor until its exec closes the close-on-exec ones, and one that
//! failed to start (a program that isn't there) until the kernel has torn it down, which on
//! macOS ends after `posix_spawn` returns. Neither lasts. A test that needs a closed listener
//! gone waits until nothing answers on its path ([`unanswered`]).

use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Held while a child starts.
static SPAWNING: Mutex<()> = Mutex::new(());

/// Starts `command`, while no other thread starts a child ([`self`]).
pub fn spawn(command: &mut Command) -> io::Result<Child> {
    without_children(|| command.spawn())
}

/// Runs `f` while no child starts ([`self`]): making a socket (`UnixListener::bind`, say).
pub fn without_children<T>(f: impl FnOnce() -> T) -> T {
    let _held = SPAWNING.lock().unwrap_or_else(PoisonError::into_inner);
    f()
}

/// The next connection to `listener`, accepted while no child starts ([`without_children`]).
/// The wait for one happens outside the lock: `listener` is made non-blocking and polled. The
/// connection blocks.
#[cfg(unix)]
pub fn accept(
    listener: &std::os::unix::net::UnixListener,
) -> io::Result<std::os::unix::net::UnixStream> {
    use std::os::fd::AsRawFd;
    listener.set_nonblocking(true)?;
    loop {
        let mut ready = libc::pollfd {
            fd: listener.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one pollfd that lives through the call.
        if unsafe { libc::poll(&mut ready, 1, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        match without_children(|| listener.accept()) {
            // macOS hands the listener's non-blocking flag on to the connection.
            Ok((stream, _)) => return stream.set_nonblocking(false).map(|()| stream),
            // Another accept took it first, or the client gave up.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
    }
}

/// Whether nothing answers on the socket at `path` within `timeout`: one that closed can still
/// answer for a moment ([`self`]). Each try that connects waits in the listener's queue, which
/// refuses once full (128 on macOS) as a closed one does, so the tries back off to 100 ms: 56
/// in 5 s.
#[cfg(unix)]
pub fn unanswered(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    let mut pause = Duration::from_millis(1);
    while std::os::unix::net::UnixStream::connect(path).is_ok() {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(100));
    }
    true
}

/// How long a process group [`end`] asked to stop has before it's killed.
const STOP_GRACE: Duration = Duration::from_secs(5);

/// Waits for `child`, ending it at the deadline ([`end`]): `None` then, or when it can't be
/// waited for.
pub fn wait_with_deadline(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().ok()? {
            return Some(status);
        }
        if Instant::now() > deadline {
            end(child);
            return None;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Kills `child`. One that leads a process group of its own (`process_group(0)`, `setsid`) is
/// a script that may have children of its own: the whole group is asked to stop (`SIGTERM`,
/// which runs a script's exit traps) and killed after [`STOP_GRACE`], so none is left behind.
fn end(child: &mut Child) {
    #[cfg(unix)]
    if let Ok(pid) = libc::pid_t::try_from(child.id())
        // SAFETY: getpgid only reads the process table.
        && unsafe { libc::getpgid(pid) } == pid
    {
        // The child is waited for without being reaped until the end, so its id, the group's,
        // can't go to another process meanwhile.
        let exited = || {
            // SAFETY: a zeroed siginfo_t is valid, and waitid only writes into it.
            let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
            // SAFETY: WNOWAIT leaves the child to `child.wait()`.
            let found = unsafe {
                libc::waitid(
                    libc::P_PID,
                    pid as libc::id_t,
                    &mut info,
                    libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
                )
            };
            // SAFETY: as above.
            found != 0 || unsafe { info.si_pid() } != 0
        };
        // SAFETY: killpg only signals, and the group is the unreaped child's.
        unsafe { libc::killpg(pid, libc::SIGTERM) };
        let grace = Instant::now() + STOP_GRACE;
        while Instant::now() < grace && !exited() {
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: as above. What's left of the group, the child too if it's still running.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
        let _ = child.wait();
        return;
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// What a child [`output`] ran wrote, and how it exited.
#[derive(Debug)]
pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Runs `command` with no input, its stdout and stderr in scratch files in `scratch` (created if
/// missing, the files removed before it starts), and returns them once it exits. A child still
/// running after `timeout` is killed, and is a `TimedOut` error. Neither stream has a size
/// limit, and a child the command leaves running doesn't hold the answer up.
pub fn output(command: &mut Command, scratch: &Path, timeout: Duration) -> io::Result<Output> {
    run(command, None, scratch, timeout)
}

/// The most input [`output_with_input`] takes: well inside any pipe's buffer (16 KB at least),
/// so writing it never waits for the child to read.
pub const INPUT_LIMIT: usize = 4096;

/// [`output`], with `input` on the child's stdin through a pipe, never a file: a secret (a
/// token, say) the child reads there stays off the disk and out of its arguments. `input` is at
/// most [`INPUT_LIMIT`] bytes, else it's an `InvalidInput` error; a child that exits without
/// reading it is no error.
pub fn output_with_input(
    command: &mut Command,
    input: &[u8],
    scratch: &Path,
    timeout: Duration,
) -> io::Result<Output> {
    if input.len() > INPUT_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} bytes of input is over {INPUT_LIMIT}", input.len()),
        ));
    }
    run(command, Some(input), scratch, timeout)
}

fn run(
    command: &mut Command,
    input: Option<&[u8]>,
    scratch: &Path,
    timeout: Duration,
) -> io::Result<Output> {
    std::fs::create_dir_all(scratch)?;
    let (mut stdout, child_stdout) = scratch_file(scratch, "stdout")?;
    let (mut stderr, child_stderr) = scratch_file(scratch, "stderr")?;
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(child_stdout)
        .stderr(child_stderr);
    let mut child = spawn(command)?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // It fits the pipe's buffer, so this doesn't wait; dropping `stdin` ends the input.
        match stdin.write_all(input) {
            Err(e) if e.kind() != io::ErrorKind::BrokenPipe => {
                end(&mut child);
                return Err(e);
            }
            _ => {}
        }
    }
    // The command holds its own `Stdio`s until it's dropped; the child has its copies.
    let status = wait_with_deadline(&mut child, timeout).ok_or_else(|| timed_out(timeout))?;
    Ok(Output {
        status,
        stdout: read_back(&mut stdout)?,
        stderr: read_back(&mut stderr)?,
    })
}

/// Runs `command` with no input and its stderr discarded, and returns how it exited and what it
/// wrote on stdout, read through a pipe rather than [`output`]'s scratch files: for a secret (a
/// token), which mustn't reach the disk. The pipe is read once the child has exited, so its
/// output must fit the pipe's buffer (16 KB at least); a child that writes more waits until
/// `timeout`. A child still running at `timeout` is killed, and is a `TimedOut` error. Nothing a
/// child it leaves running writes later is waited for.
pub fn secret_output(
    command: &mut Command,
    timeout: Duration,
) -> io::Result<(ExitStatus, Vec<u8>)> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = spawn(command)?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("the child has no stdout"))?;
    let status = wait_with_deadline(&mut child, timeout).ok_or_else(|| timed_out(timeout))?;
    // All the child wrote is in the pipe. A child of its own may still hold the other end, so
    // the read takes what's there and doesn't wait for the end.
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let fd = stdout.as_raw_fd();
        // SAFETY: fcntl only reads and sets the flags of a descriptor `stdout` owns.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        // SAFETY: as above.
        if flags == -1 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } == -1
        {
            return Err(io::Error::last_os_error());
        }
    }
    let mut bytes = Vec::new();
    match stdout.read_to_end(&mut bytes) {
        // What was read before it would wait is in `bytes`.
        Err(e) if e.kind() != io::ErrorKind::WouldBlock => Err(e),
        _ => Ok((status, bytes)),
    }
}

fn timed_out(timeout: Duration) -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        format!("it didn't finish within {} s", timeout.as_secs()),
    )
}

/// A new file in `dir`, already removed, open twice: to read back, and for the child.
fn scratch_file(dir: &Path, stream: &str) -> io::Result<(File, Stdio)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!(".output-{}-{n}.{stream}", std::process::id()));
    // `create_new` and `try_clone` both open close-on-exec in one call.
    let file = File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    let removed = std::fs::remove_file(&path);
    let child = file.try_clone()?;
    removed?;
    Ok((file, Stdio::from(child)))
}

fn read_back(file: &mut File) -> io::Result<Vec<u8>> {
    file.rewind()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("hfc-process-{name}-{}", std::process::id()))
    }

    #[test]
    fn output_reads_both_streams_past_a_pipe_buffer_and_leaves_no_files() {
        let dir = scratch("big");
        let out = output(
            Command::new("/bin/sh").args([
                "-c",
                "head -c 300000 /dev/zero | tr '\\0' x; echo oops >&2; exit 3",
            ]),
            &dir,
            Duration::from_secs(20),
        )
        .unwrap();
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stdout.len(), 300_000);
        assert!(out.stdout.iter().all(|&b| b == b'x'));
        assert_eq!(out.stderr, b"oops\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no files left");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_does_not_wait_for_a_child_left_running() {
        let dir = scratch("left");
        let started = Instant::now();
        // The background `sleep` keeps the child's stdout and stderr open after it exits.
        let out = output(
            Command::new("/bin/sh").args(["-c", "sleep 30 & echo $!"]),
            &dir,
            Duration::from_secs(20),
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        let left = String::from_utf8(out.stdout).unwrap();
        let _ = spawn(Command::new("/bin/kill").arg(left.trim())).and_then(|mut kill| kill.wait());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_kills_a_child_at_the_deadline() {
        let dir = scratch("slow");
        let started = Instant::now();
        let err = output(
            Command::new("/bin/sleep").arg("30"),
            &dir,
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn output_with_input_gives_the_child_its_input_on_stdin() {
        let dir = scratch("input");
        let out = output_with_input(
            Command::new("/bin/sh").args(["-c", "cat; echo"]),
            b"secret",
            &dir,
            Duration::from_secs(20),
        )
        .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(out.stdout, b"secret\n");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no files left");
        // A child that doesn't read it is fine.
        let out = output_with_input(
            &mut Command::new("/usr/bin/true"),
            b"secret",
            &dir,
            Duration::from_secs(20),
        )
        .unwrap();
        assert!(out.status.success());
        let err = output_with_input(
            &mut Command::new("/bin/cat"),
            &[b'x'; INPUT_LIMIT + 1],
            &dir,
            Duration::from_secs(20),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn secret_output_reads_stdout_without_waiting_for_a_child_left_running() {
        let started = Instant::now();
        // The background `sleep` keeps the pipe open after the child exits.
        let (status, out) = secret_output(
            Command::new("/bin/sh").args(["-c", "echo noise >&2; sleep 30 & echo $!; exit 4"]),
            Duration::from_secs(20),
        )
        .unwrap();
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(status.code(), Some(4));
        let left = String::from_utf8(out).unwrap();
        assert!(left.trim().parse::<u32>().is_ok(), "stdout only: {left:?}");
        let _ = spawn(Command::new("/bin/kill").arg(left.trim())).and_then(|mut kill| kill.wait());

        let err = secret_output(
            Command::new("/bin/sleep").arg("30"),
            Duration::from_millis(200),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
    }

    #[cfg(unix)]
    #[test]
    fn a_group_at_the_deadline_runs_its_exit_trap_and_leaves_no_child() {
        use std::os::unix::process::CommandExt;
        let dir = scratch("group");
        std::fs::create_dir_all(&dir).unwrap();
        let (trapped, left) = (dir.join("trapped"), dir.join("left"));
        let mut script = Command::new("/bin/bash");
        script
            .args([
                "-c",
                r#"trap 'echo yes > "$0"' EXIT; sleep 30 & echo $! > "$1"; wait"#,
            ])
            .arg(&trapped)
            .arg(&left)
            .process_group(0);
        let err = output(&mut script, &dir, Duration::from_millis(500)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(std::fs::read_to_string(&trapped).unwrap(), "yes\n");
        let left = std::fs::read_to_string(&left).unwrap();
        let alive = || {
            spawn(
                Command::new("/bin/kill")
                    .args(["-0", left.trim()])
                    .stderr(Stdio::null()),
            )
            .and_then(|mut kill| kill.wait())
            .is_ok_and(|s| s.success())
        };
        let gone = Instant::now() + Duration::from_secs(5);
        while alive() && Instant::now() < gone {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!alive(), "its sleep {left} still runs");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_listener_answers_until_it_closes_however_long_the_wait() {
        let path = std::path::PathBuf::from(format!("/tmp/hfc-live-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = without_children(|| std::os::unix::net::UnixListener::bind(&path)).unwrap();
        // Long enough for tries at a steady pace to fill its queue.
        assert!(!unanswered(&path, Duration::from_secs(1)));
        drop(listener);
        assert!(unanswered(&path, Duration::from_secs(5)));
        let _ = std::fs::remove_file(&path);
    }
}
