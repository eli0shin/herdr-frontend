//! Files and images sent to the machine a terminal runs on (`docs/send-files.md`).
//!
//! Through Rune's real runtime with no window, on the fake core with other machines
//! ([`fixtures::machines_core`]): a terminal on devbox gets the paths where its files landed
//! pasted, a file that can't go says why in a toast, and an upload that takes a while shows how
//! far it got. Then the link itself against real, isolated herdr-cores: a file sent in pieces to a
//! terminal on the core the app is connected to, and whole to one on a machine that core added,
//! each landing there with its bytes. Without an `hc` those skip, except under CI.

#[path = "../../herdr-client/tests/support/mod.rs"]
mod support;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use herdr_client::{ConnectOptions, Connection};
use herdr_frontend::fixtures::machines_core;
use herdr_frontend::link::{Fake, Link, Live, News, Out, PUT_MAX_BYTES, PutFailed, Upload};
use herdr_frontend::{SIZE, State, app};
use herdr_proto::methods::TerminalRun;
use rune::{ClipboardContent, Env, Runtime};
use support::IsolatedCore;

/// The terminal on devbox the tests send to, in the space they show.
const THERE: &str = "devbox/t2";

/// A runtime on the machines core showing devbox's space, so `devbox/t2` has a viewer.
fn runtime() -> (Runtime<State>, Fake) {
    let fake = machines_core();
    let mut rt = app().headless_runtime(SIZE, Env::new(true, 2.0));
    rt.state.connect(Box::new(fake.clone()));
    rt.state.settle();
    frames(&mut rt, 3);
    rt.state
        .step(0.0, model::Action::ShowSpace("devbox/sp-api".into()));
    rt.state.settle();
    frames(&mut rt, 3);
    assert!(
        rt.state.viewers.contains_key(THERE),
        "devbox/t2 is shown: {:?} {:?}",
        rt.state.viewers.keys().collect::<Vec<_>>(),
        rt.state.model.world().space("devbox/sp-api").is_some()
    );
    (rt, fake)
}

fn frames(rt: &mut Runtime<State>, n: usize) {
    for _ in 0..n {
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }
}

/// What `address` was typed since `from`, as text.
fn typed(fake: &Fake, address: &str, from: usize) -> String {
    let bytes: Vec<u8> = fake.sent_to(address)[from..]
        .iter()
        .filter_map(|o| match o {
            Out::Input(bytes) => Some(bytes.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    String::from_utf8(bytes).unwrap()
}

fn files(names: &[&str]) -> ClipboardContent {
    ClipboardContent::default().with_files(names.iter().map(|n| PathBuf::from(format!("/tmp/{n}"))))
}

/// The toasts on screen, as (title, body).
fn toasts(rt: &Runtime<State>) -> Vec<(String, String)> {
    rt.state
        .toasts
        .shown
        .iter()
        .map(|t| (t.toast.title.clone(), t.toast.body.clone()))
        .collect()
}

#[test]
fn a_terminal_on_another_machine_gets_the_paths_where_its_files_landed() {
    let (mut rt, fake) = runtime();
    let from = fake.sent_to(THERE).len();
    rt.update(|s: &mut State, _| s.paste_content(THERE, &files(&["a.png", "b c.txt"])));
    frames(&mut rt, 3);
    assert_eq!(
        fake.core().puts,
        [(
            THERE.to_owned(),
            vec![
                Upload::File("/tmp/a.png".into()),
                Upload::File("/tmp/b c.txt".into())
            ]
        )]
    );
    // Bracketed, as every paste into a shell that asks for it.
    let pasted = typed(&fake, THERE, from);
    assert!(
        pasted.contains("/there/a.png '/there/b c.txt' "),
        "{pasted:?}"
    );
    assert_eq!(toasts(&rt), [], "a quick upload shows no toast");
}

#[test]
fn a_file_that_cant_go_says_why_and_the_others_are_still_pasted() {
    let (mut rt, fake) = runtime();
    {
        let mut core = fake.core();
        core.put_fails
            .insert("big.mov".into(), "it's over 8 MB".into());
        core.put_fails
            .insert("photos".into(), "it's a folder".into());
    }
    let from = fake.sent_to(THERE).len();
    rt.update(|s: &mut State, _| s.paste_content(THERE, &files(&["a.png", "big.mov", "photos"])));
    frames(&mut rt, 3);
    let pasted = typed(&fake, THERE, from);
    assert!(pasted.contains("/there/a.png "), "{pasted:?}");
    assert!(!pasted.contains("big.mov"), "{pasted:?}");
    // One toast each: a toast shows one line of its body.
    assert_eq!(
        toasts(&rt),
        [
            (
                "Couldn't send big.mov to devbox".to_owned(),
                "It's over 8 MB".to_owned()
            ),
            (
                "Couldn't send photos to devbox".to_owned(),
                "It's a folder".to_owned()
            ),
        ]
    );
}

#[test]
fn an_upload_that_takes_a_while_shows_how_far_it_got_until_it_lands() {
    let (mut rt, fake) = runtime();
    fake.core().hold_puts = true;
    let from = fake.sent_to(THERE).len();
    let upload = Upload::Bytes {
        name: "shot.png".into(),
        data: vec![7u8; 3 << 20].into(),
    };
    rt.update(|s: &mut State, _| s.send(THERE, vec![upload]));
    frames(&mut rt, 3);
    assert_eq!(toasts(&rt), [], "not before it has gone on a while");
    // Past half a second (the runtime's clock moves a frame at a time).
    frames(&mut rt, 40);
    assert_eq!(
        toasts(&rt),
        [(
            "Sending shot.png to devbox".to_owned(),
            "1.5 of 3.0 MB".to_owned()
        )]
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("1.5 of 3.0 MB")),
        "the toast draws"
    );
    // It stays while the file goes, however long that takes.
    frames(&mut rt, 600);
    assert_eq!(toasts(&rt).len(), 1);
    assert_eq!(typed(&fake, THERE, from), "");

    fake.core().finish_puts();
    frames(&mut rt, 3);
    assert_eq!(toasts(&rt), [], "it goes once the file is there");
    assert!(typed(&fake, THERE, from).contains("/there/shot.png "));
}

#[test]
fn a_terminal_on_this_computer_gets_its_paths_with_nothing_sent() {
    let (mut rt, fake) = runtime();
    rt.update(|s: &mut State, _| {
        assert!(s.on_this_device("t1"));
        assert!(!s.on_this_device(THERE));
        s.paste_content("t1", &files(&["a.png"]));
    });
    frames(&mut rt, 3);
    assert!(fake.core().puts.is_empty());
}

// Against real cores.

const WAIT: Duration = Duration::from_secs(60);

/// A link to `core`, started and connected.
fn live(core: &IsolatedCore) -> Live {
    let mut link = Live::new(core.transport());
    link.start(Arc::new(|| {}));
    let deadline = Instant::now() + WAIT;
    loop {
        let mut news = Vec::new();
        link.poll(&mut news);
        if news.iter().any(|n| matches!(n, News::Connected(_))) {
            return link;
        }
        assert!(Instant::now() < deadline, "timed out connecting");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Puts `uploads` beside `address` as batch 1: each [`News::Sending`]'s `sent`, then where the
/// files landed and what failed.
fn put(
    link: &mut Live,
    address: &str,
    uploads: Vec<Upload>,
) -> (Vec<u64>, Vec<String>, Vec<PutFailed>) {
    link.put(1, address, uploads);
    let deadline = Instant::now() + WAIT;
    let mut sent = Vec::new();
    loop {
        let mut news = Vec::new();
        link.poll(&mut news);
        for item in news {
            match item {
                News::Sending { id: 1, sent: n, .. } => sent.push(n),
                News::Put {
                    id: 1,
                    paths,
                    failed,
                    ..
                } => return (sent, paths, failed),
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "timed out sending");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A shell that stays, started through `conn`, on `on` or the core's own machine.
fn shell(conn: &Connection, on: Option<&str>) -> String {
    conn.call(TerminalRun {
        argv: vec!["/bin/sh".into(), "-c".into(), "exec cat".into()],
        on: on.map(str::to_owned),
        ..Default::default()
    })
    .wait()
    .expect("terminal.run")
    .terminal
    .address
}

/// Bytes that aren't all one value, `n` of them.
fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 7 % 251) as u8).collect()
}

#[test]
fn files_land_beside_the_terminal_in_pieces_here_and_whole_on_another_machine() {
    let Some(here) = IsolatedCore::new() else {
        return;
    };
    let Some(there) = IsolatedCore::new() else {
        return;
    };
    let added = here.hc(&[
        "machine",
        "add",
        "--via",
        &there.via(),
        "--name",
        "devbox",
        "--json",
    ]);
    assert!(
        added.status.success(),
        "hc machine add: {}{}",
        String::from_utf8_lossy(&added.stdout),
        String::from_utf8_lossy(&added.stderr)
    );
    let conn = Connection::open(&here.transport(), &ConnectOptions::default()).expect("connect");
    let local = shell(&conn, None);
    let remote = shell(&conn, Some("devbox"));
    assert!(remote.starts_with("devbox/"), "{remote}");
    let mut link = live(&here);

    // On the connected core: in pieces, the progress moving with each.
    let scratch = std::env::temp_dir().join(format!("herdr-send-files-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let file = scratch.join("shot.png");
    let data = pattern(600 << 10);
    std::fs::write(&file, &data).unwrap();
    let big = scratch.join("big.bin");
    std::fs::write(&big, vec![0u8; PUT_MAX_BYTES as usize + 1]).unwrap();
    let (sent, paths, failed) = put(
        &mut link,
        &local,
        vec![Upload::File(file.clone()), Upload::File(big.clone())],
    );
    assert_eq!(paths.len(), 1, "{failed:?}");
    assert!(paths[0].ends_with("/shot.png"), "{}", paths[0]);
    assert!(
        paths[0].starts_with(&*here.folder().to_string_lossy()),
        "{}",
        paths[0]
    );
    assert_eq!(std::fs::read(&paths[0]).unwrap(), data);
    assert!(sent.len() > 3, "a few pieces: {sent:?}");
    assert!(sent.windows(2).all(|w| w[0] <= w[1]), "{sent:?}");
    assert_eq!(sent.last(), Some(&(data.len() as u64)));
    assert_eq!(
        failed,
        [PutFailed {
            name: "big.bin".into(),
            why: "it's over 8 MB".into(),
        }]
    );

    // The same name again lands beside the first, never over it.
    let (_, again, _) = put(&mut link, &local, vec![Upload::File(file.clone())]);
    assert_ne!(again, paths);
    assert_eq!(std::fs::read(&again[0]).unwrap(), data);

    // On devbox: whole, relayed by the core; the path is devbox's.
    let image = pattern(5000);
    let (sent, paths, failed) = put(
        &mut link,
        &remote,
        vec![Upload::Bytes {
            name: "herdr-paste-1.png".into(),
            data: image.clone().into(),
        }],
    );
    assert!(failed.is_empty(), "{failed:?}");
    assert_eq!(sent.last(), Some(&5000));
    assert!(
        paths[0].starts_with(&*there.folder().to_string_lossy()),
        "lands in devbox's own folder: {}",
        paths[0]
    );
    assert_eq!(std::fs::read(&paths[0]).unwrap(), image);

    // A terminal that isn't there: the core's reason.
    let (_, paths, failed) = put(&mut link, "t999", vec![Upload::File(file)]);
    assert!(paths.is_empty());
    assert_eq!(failed.len(), 1);
    assert!(!failed[0].why.is_empty());

    drop(link);
    drop(conn);
    let _ = std::fs::remove_dir_all(&scratch);
}
