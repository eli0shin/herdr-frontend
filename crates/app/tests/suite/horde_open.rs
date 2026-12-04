//! A program's links open on the device that owns its pane (`docs/cli.md` "Opening a link where
//! you are"): the window that takes a terminal's size labels it `herdr.owner`, never holding its
//! input for that write; the mouse moving over a desktop pane takes the size back; only the
//! owner opens a `herdr.open_url` request and answers `herdr.opened`; and `horde-open`
//! (`assets/bin/horde-open`) asks for it, says when no window answered, and uses the machine's
//! own opener outside a herdr-core terminal.
//!
//! The first tests run on a fake core. The `horde-open` ones run the script against an isolated
//! core (a `test-*` session with scratch dirs under `/tmp`, never the person's) and real windows;
//! without an `hc` they skip, except under CI.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use herdr_client::Transport;
use herdr_frontend::fixtures::{demo_core, pane, split, tab};
use herdr_frontend::link::{Fake, Out};
use herdr_frontend::{SIZE, State, app};
use herdr_proto::methods::{TerminalGet, TerminalLabel};
use herdr_shared::labels::{OPEN_URL, OPENED, OWNER};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use crate::support::IsolatedCore;
use crate::support::child::Captured;
use crate::window::{Scratch, WAIT, Window, connect, open, run, set_layout, until};

const URL: &str = "https://example.com/a?b=c#d";

/// A runtime on the demo core, settled and laid out. `pn-1` (`t1`) has the keyboard.
fn runtime() -> (Runtime<State>, Fake) {
    let fake = demo_core();
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.connect(Box::new(fake.clone()));
    rt.state.settle();
    frames(&mut rt, 3);
    (rt, fake)
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

fn fake_label(fake: &Fake, address: &str, key: &str) -> Option<String> {
    fake.core().terminals[address].label(key).map(str::to_owned)
}

/// Another client sets `address`'s label `key` (another window, or `horde-open`).
fn label_elsewhere(fake: &Fake, address: &str, key: &str, value: &str) {
    let mut t = fake.core().terminals[address].clone();
    t.labels.insert(key.into(), value.into());
    fake.update(t);
}

fn sent_since(fake: &Fake, from: usize) -> Vec<Out> {
    fake.sent_to("t1")[from..].to_vec()
}

fn typed_since(fake: &Fake, from: usize) -> Vec<u8> {
    sent_since(fake, from)
        .into_iter()
        .filter_map(|o| match o {
            Out::Input(bytes) => Some(bytes),
            _ => None,
        })
        .flatten()
        .collect()
}

/// The middle of `pane`'s grid, in window points.
fn grid_middle(rt: &Runtime<State>, pane: &str) -> (f32, f32) {
    let grid = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("screen") && e.path.contains(&format!("pane-{pane}/")))
        .unwrap_or_else(|| panic!("{pane}'s grid"));
    (
        grid.rect[0] + grid.rect[2] / 2.0,
        grid.rect[1] + grid.rect[3] / 2.0,
    )
}

#[test]
fn the_window_names_itself_owner_and_typing_never_waits() {
    let (mut rt, fake) = runtime();
    let id = rt.state.model.window_id().to_owned();
    assert!(!id.is_empty());
    // Every pane it shows took its size, and names it.
    for t in ["t1", "t2", "t3"] {
        assert_eq!(
            fake_label(&fake, t, OWNER).as_deref(),
            Some(id.as_str()),
            "{t}"
        );
    }
    assert_eq!(
        fake_label(&fake, "t4", OWNER),
        None,
        "a hidden tab's isn't taken"
    );

    // Typing goes out at once while the label names this window.
    let from = fake.sent_to("t1").len();
    rt.key(KeyEvent {
        key: Key::Text("a".into()),
        mods: Mods::default(),
    });
    frames(&mut rt, 2);
    assert_eq!(typed_since(&fake, from), b"a");

    // The phone took the size. The next key labels the terminal again, and goes out at once,
    // before the core has answered the label.
    label_elsewhere(&fake, "t1", OWNER, "iphone-1");
    frames(&mut rt, 2);
    fake.core().quiet = true;
    let from = fake.sent_to("t1").len();
    for key in ["b", "c"] {
        rt.key(KeyEvent {
            key: Key::Text(key.into()),
            mods: Mods::default(),
        });
        frames(&mut rt, 2);
    }
    assert_eq!(fake_label(&fake, "t1", OWNER).as_deref(), Some(id.as_str()));
    assert_eq!(typed_since(&fake, from), b"bc", "never held for the label");
    fake.core().quiet = false;
    frames(&mut rt, 3);
    let writes = fake
        .core()
        .calls
        .iter()
        .filter(|c| matches!(c, model::Request::Label(l) if l.labels.contains_key(OWNER)))
        .count();
    assert_eq!(
        writes, 4,
        "t1, t2 and t3 once, and t1 when the phone had it"
    );
}

#[test]
fn the_mouse_over_a_pane_takes_it_back() {
    let (mut rt, fake) = runtime();
    let id = rt.state.model.window_id().to_owned();
    let (x, y) = grid_middle(&rt, "pn-2");
    rt.pointer_move(x, y);
    frames(&mut rt, 2);

    // Nothing to take back: the pointer moving sends nothing.
    let from = fake.sent_to("t2").len();
    rt.pointer_move(x + 8.0, y);
    frames(&mut rt, 2);
    assert_eq!(fake.sent_to("t2").len(), from);

    // The phone has it: moving the mouse over the pane takes it back.
    label_elsewhere(&fake, "t2", OWNER, "iphone-1");
    frames(&mut rt, 2);
    rt.pointer_move(x, y + 8.0);
    frames(&mut rt, 3);
    assert!(
        fake.sent_to("t2")[from..]
            .iter()
            .any(|o| matches!(o, Out::Resize { .. })),
        "RESIZE again"
    );
    assert_eq!(fake_label(&fake, "t2", OWNER).as_deref(), Some(id.as_str()));
}

#[test]
fn only_the_owner_opens_a_link() {
    let (mut rt, fake) = runtime();
    label_elsewhere(&fake, "t1", OPEN_URL, &format!("n1 {URL}"));
    frames(&mut rt, 3);
    assert_eq!(rt.take_url_requests(), [URL]);
    assert_eq!(fake_label(&fake, "t1", OPENED).as_deref(), Some("n1"));

    // The same link again, with a fresh nonce.
    label_elsewhere(&fake, "t1", OPEN_URL, &format!("n2 {URL}"));
    frames(&mut rt, 3);
    assert_eq!(rt.take_url_requests(), [URL]);
    assert_eq!(fake_label(&fake, "t1", OPENED).as_deref(), Some("n2"));

    // A link the system's opener refuses (only http, https and mailto open) gets no answer, so
    // `horde-open` says nothing opened it.
    label_elsewhere(&fake, "t1", OPEN_URL, "n3 slack://open");
    frames(&mut rt, 3);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(fake_label(&fake, "t1", OPENED).as_deref(), Some("n2"));

    // Owned by another window: that one opens it, not this one.
    label_elsewhere(&fake, "t1", OWNER, "iphone-1");
    label_elsewhere(&fake, "t1", OPEN_URL, &format!("n4 {URL}"));
    frames(&mut rt, 3);
    assert!(rt.take_url_requests().is_empty());
    assert_eq!(fake_label(&fake, "t1", OPENED).as_deref(), Some("n2"));
}

/// The script, as Eli's dotfiles install it.
fn script() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/bin/horde-open")
}

/// `horde-open <url>`, with `setup` making its environment, the windows drawing frames until it
/// exits.
fn horde_open(windows: &mut [&mut Window], url: &str, setup: impl FnOnce(&mut Command)) -> Output {
    let mut command = Command::new(script());
    command.env_remove("HC_TERMINAL_ID").arg(url);
    setup(&mut command);
    let mut child = Captured::spawn(&mut command).expect("spawning horde-open");
    let deadline = Instant::now() + WAIT;
    while child.try_wait().is_none() {
        assert!(
            Instant::now() < deadline,
            "horde-open: {:?}",
            child.printed()
        );
        for rt in windows.iter_mut() {
            rt.frame(1.0 / 60.0);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    child.finish()
}

/// `horde-open` run from inside `terminal` on `core`, with `core`'s `hc` first on `PATH` under
/// that name: the test's `hc` may be called something else (CI's is `herdr-core`).
fn inside<'c>(core: &'c IsolatedCore, terminal: &'c str) -> impl FnOnce(&mut Command) + 'c {
    move |command| {
        let Transport::Hc(hc) = core.transport() else {
            panic!("an isolated core is reached through hc");
        };
        let bin = core.folder().join("bin");
        let link = bin.join("hc");
        if !link.exists() {
            std::fs::create_dir_all(&bin).unwrap();
            std::os::unix::fs::symlink(hc.program(), &link).unwrap();
        }
        core.isolate(command).env("HC_TERMINAL_ID", terminal);
        let path = command
            .get_envs()
            .find(|(k, _)| *k == "PATH")
            .and_then(|(_, v)| v.map(ToOwned::to_owned))
            .unwrap_or_default();
        let mut dirs = vec![bin];
        dirs.extend(std::env::split_paths(&path));
        command.env("PATH", std::env::join_paths(dirs).unwrap());
    }
}

fn owner(conn: &herdr_client::Connection, terminal: &str) -> Option<String> {
    conn.call(TerminalGet {
        terminal: terminal.into(),
        ..Default::default()
    })
    .wait()
    .expect("terminal.get")
    .labels
    .get(OWNER)
    .cloned()
}

/// Two windows on one core showing the same terminal. The one that took its size last opens the
/// link, wherever the program runs; the mouse moving over the other takes it back.
#[test]
fn horde_open_opens_on_the_window_that_owns_the_pane() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let t = run(&conn, &core);
    set_layout(
        &conn,
        json!({"spaces": [{"id": "sp-1", "name": "work",
            "folder": core.folder().display().to_string(),
            "tabs": [tab("tb-1", "1", split("tb-1", "row", vec![pane("pn-1", &t)]))]}]}),
    );
    let (home_mac, home_linux) = (Scratch::new("own-mac"), Scratch::new("own-linux"));
    let mut mac = open(&core, &home_mac.0);
    let mac_id = mac.state.model.window_id().to_owned();
    until(&mut mac, "the Mac to own the pane", |_| {
        owner(&conn, &t).as_deref() == Some(mac_id.as_str())
    });

    let out = horde_open(&mut [&mut mac], URL, inside(&core, &t));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(mac.take_url_requests(), [URL]);

    // The other desktop shows it, and takes its size.
    let mut linux = open(&core, &home_linux.0);
    let linux_id = linux.state.model.window_id().to_owned();
    assert_ne!(linux_id, mac_id);
    until(&mut linux, "the Linux desktop to own the pane", |_| {
        owner(&conn, &t).as_deref() == Some(linux_id.as_str())
    });
    let out = horde_open(&mut [&mut mac, &mut linux], URL, inside(&core, &t));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(linux.take_url_requests(), [URL]);
    assert!(
        mac.take_url_requests().is_empty(),
        "only the owner opens it"
    );

    // The mouse over the Mac's pane takes it back.
    until(&mut mac, "the Mac to hear it lost the pane", |rt| {
        rt.state.model.owned_elsewhere(&t)
    });
    let (x, y) = grid_middle(&mac, "pn-1");
    mac.pointer_move(x, y);
    until(&mut mac, "the Mac to take the pane back", |_| {
        owner(&conn, &t).as_deref() == Some(mac_id.as_str())
    });
    until(&mut linux, "the Linux desktop to hear it", |rt| {
        rt.state.model.owned_elsewhere(&t)
    });
    let out = horde_open(&mut [&mut mac, &mut linux], URL, inside(&core, &t));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(mac.take_url_requests(), [URL]);
    assert!(linux.take_url_requests().is_empty());
}

/// The owner window is gone (closed, or an iPhone in the background): nothing opens anywhere,
/// and `horde-open` says so.
#[test]
fn horde_open_says_when_no_window_answers() {
    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let t = run(&conn, &core);
    conn.call(TerminalLabel {
        terminal: t.clone(),
        labels: [(OWNER.to_owned(), "iphone-gone".to_owned())].into(),
        ..Default::default()
    })
    .wait()
    .expect("terminal.label");
    let opener = Opener::new("no-answer");
    let started = Instant::now();
    let out = horde_open(&mut [], URL, |command| {
        inside(&core, &t)(command);
        opener.first_on_path(command);
        command.env("HORDE_OPEN_WAIT", "1");
    });
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    assert_eq!(
        String::from_utf8_lossy(&out.stderr),
        format!("horde-open: no Horde window opened it: {URL}\n")
    );
    assert!(started.elapsed() >= Duration::from_secs(1), "it waited");
    assert_eq!(opener.opened(), "", "not on this machine either");
    let labels = conn
        .call(TerminalGet {
            terminal: t.clone(),
            ..Default::default()
        })
        .wait()
        .expect("terminal.get")
        .labels;
    let request = labels.get(OPEN_URL).expect("the request");
    let (nonce, url) = request.split_once(' ').expect("<nonce> <url>");
    assert_eq!(url, URL);
    assert!(
        nonce.len() >= 8 && nonce.chars().all(|c| c.is_ascii_hexdigit()),
        "{nonce}"
    );
}

/// Outside a herdr-core terminal, in one no Horde window has used, and for paths, the machine's
/// own opener runs.
#[test]
fn horde_open_uses_the_machines_opener_otherwise() {
    let opener = Opener::new("outside");
    let out = horde_open(&mut [], URL, |command| opener.first_on_path(command));
    assert!(out.status.success(), "{out:?}");
    assert_eq!(opener.opened(), format!("{URL}\n"));

    let usage = horde_open(&mut [], "", |_| {});
    assert_eq!(usage.status.code(), Some(2), "{usage:?}");

    let Some(core) = IsolatedCore::new() else {
        return;
    };
    let conn = connect(&core);
    let t = run(&conn, &core);
    for target in [URL, "/tmp/notes.txt", "file:///tmp/notes.txt"] {
        let opener = Opener::new("unowned");
        let out = horde_open(&mut [], target, |command| {
            inside(&core, &t)(command);
            opener.first_on_path(command);
        });
        assert!(out.status.success(), "{target}: {out:?}");
        assert_eq!(opener.opened(), format!("{target}\n"), "{target}");
    }
}

/// `open` and `xdg-open` that write what they were asked to open to a file.
struct Opener(Scratch);

impl Opener {
    fn new(tag: &str) -> Opener {
        let dir = Scratch::new(&format!("opener-{tag}"));
        for name in ["open", "xdg-open"] {
            let path = dir.0.join(name);
            std::fs::write(
                &path,
                "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/opened\"\n",
            )
            .unwrap();
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Opener(dir)
    }

    /// Puts the openers first on the command's `PATH` (after [`IsolatedCore::isolate`]).
    fn first_on_path(&self, command: &mut Command) {
        let path = command
            .get_envs()
            .find(|(k, _)| *k == "PATH")
            .and_then(|(_, v)| v.map(ToOwned::to_owned))
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let mut dirs = vec![self.0.0.clone()];
        dirs.extend(std::env::split_paths(&path));
        command.env("PATH", std::env::join_paths(dirs).unwrap());
    }

    fn opened(&self) -> String {
        std::fs::read_to_string(self.0.0.join("opened")).unwrap_or_default()
    }
}
