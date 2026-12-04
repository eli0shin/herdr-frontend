use crate::support;

use herdr_proto::ErrorKind;
use herdr_shared::labels::{OPEN_URL, OPENED, OWNER};
use model::{Effect, Event, Model, Request, TerminalUpdate};
use support::*;

fn one_pane() -> Core {
    Core::new(
        doc(vec![space("sp1", vec![tab("tb1", vec![pane("p1", "t1")])])]),
        vec![shell("t1", "/home/me/code/one")],
    )
}

fn window(core: &mut Core, id: &str) -> Model {
    let mut m = connected(core);
    m.set_window_id(id);
    m
}

fn news(core: &Core, address: &str) -> Event {
    Event::Terminals(TerminalUpdate {
        terminals: vec![core.terminals[address].clone()],
        ..Default::default()
    })
}

fn hear(m: &mut Model, core: &mut Core) {
    let event = news(core, "t1");
    drive(m, core, event);
}

fn label<'c>(core: &'c Core, address: &str, key: &str) -> Option<&'c str> {
    core.terminals[address].label(key)
}

fn take(m: &mut Model, core: &mut Core) {
    let claim = m.claim("t1").expect("an owner write");
    run_effects(m, core, vec![claim]);
}

fn opened(m: &mut Model, core: &mut Core, fx: &[Effect]) -> Vec<String> {
    let mut urls = Vec::new();
    for e in fx {
        if let Effect::OpenFor {
            url,
            terminal,
            nonce,
        } = e
        {
            urls.push(url.clone());
            let answer = m.link_opened(terminal, nonce);
            run_effects(m, core, vec![answer]);
        }
    }
    urls
}

fn ask(m: &mut Model, core: &mut Core, event: Event) -> Vec<String> {
    let fx = drive(m, core, event);
    opened(m, core, &fx)
}

fn answers(core: &Core) -> Vec<String> {
    core.calls
        .iter()
        .filter_map(|c| match c {
            Request::Label(l) => l.labels.get(OPENED).cloned(),
            _ => None,
        })
        .collect()
}

#[test]
fn the_owner_label_follows_the_window_that_takes_the_size() {
    let mut core = one_pane();
    let mut mac = window(&mut core, "mac-1");
    let mut phone = window(&mut core, "iphone-2");
    assert!(mac.owned_elsewhere("t1"), "no window owns it yet");

    take(&mut mac, &mut core);
    assert_eq!(label(&core, "t1", OWNER), Some("mac-1"));
    assert_eq!(mac.claim("t1"), None, "the label names it already");

    hear(&mut phone, &mut core);
    assert!(phone.owned_elsewhere("t1"));
    take(&mut phone, &mut core);
    assert_eq!(label(&core, "t1", OWNER), Some("iphone-2"));
    assert_eq!(phone.claim("t1"), None);

    hear(&mut mac, &mut core);
    assert!(mac.owned_elsewhere("t1"));
    take(&mut mac, &mut core);
    assert_eq!(label(&core, "t1", OWNER), Some("mac-1"));

    let mut bare = connected(&mut core);
    assert_eq!(bare.claim("t1"), None);
    assert!(!bare.owned_elsewhere("t1"));
}

#[test]
fn one_write_at_a_time_and_a_failed_one_waits_for_news() {
    let mut core = one_pane();
    let mut mac = window(&mut core, "mac-1");
    let Some(Effect::Call { token, .. }) = mac.claim("t1") else {
        panic!("an owner write");
    };
    assert_eq!(mac.claim("t1"), None, "one write at a time");

    let failed = Err(error(ErrorKind::Unavailable, "down"));
    mac.step(
        core.now,
        Event::Reply {
            token,
            result: failed,
        },
    );
    assert_eq!(mac.claim("t1"), None, "not again on every key");
    hear(&mut mac, &mut core);
    assert!(
        mac.claim("t1").is_some(),
        "tried again after the core's news"
    );

    assert_eq!(mac.claim("t1"), None, "the retry is under way");
    mac.step(core.now, Event::Lost);
    assert!(
        mac.claim("t1").is_some(),
        "the write under way died with the connection"
    );
}

#[test]
fn only_the_owner_opens_a_link_and_answers() {
    let mut core = one_pane();
    let mut mac = window(&mut core, "mac-1");
    let mut phone = window(&mut core, "iphone-2");
    take(&mut phone, &mut core);
    hear(&mut mac, &mut core);

    let asked = core.label_elsewhere("t1", OPEN_URL, "n1 https://x.dev/a#b");
    assert_eq!(
        ask(&mut mac, &mut core, asked.clone()),
        Vec::<String>::new()
    );
    assert_eq!(
        answers(&core),
        Vec::<String>::new(),
        "the Mac doesn't answer"
    );
    let fx = drive(&mut phone, &mut core, asked);
    assert_eq!(
        answers(&core),
        Vec::<String>::new(),
        "not before the system took it"
    );
    assert_eq!(opened(&mut phone, &mut core, &fx), ["https://x.dev/a#b"]);
    assert_eq!(label(&core, "t1", OPENED), Some("n1"));
    assert_eq!(answers(&core), ["n1"]);
}

#[test]
fn a_fresh_nonce_asks_again_and_nothing_else_does() {
    let mut core = one_pane();
    let mut mac = window(&mut core, "mac-1");
    take(&mut mac, &mut core);
    let url = "https://x.dev";

    for nonce in ["n1", "n2"] {
        let asked = core.label_elsewhere("t1", OPEN_URL, &format!("{nonce} {url}"));
        assert_eq!(ask(&mut mac, &mut core, asked), [url], "{nonce}");
    }
    assert_eq!(answers(&core), ["n1", "n2"]);

    let other = core.label_elsewhere("t1", "x", "1");
    assert!(ask(&mut mac, &mut core, other).is_empty());
    core.terminals
        .get_mut("t1")
        .unwrap()
        .labels
        .insert(OPEN_URL.into(), format!("n3 {url}"));
    let snapshot = core.snapshot();
    assert!(ask(&mut mac, &mut core, snapshot).is_empty());

    mac.set_away(true);
    let asked = core.label_elsewhere("t1", OPEN_URL, &format!("n4 {url}"));
    assert!(ask(&mut mac, &mut core, asked).is_empty());
    mac.set_away(false);

    for (nonce, target) in [
        ("n5", "/tmp/a.txt"),
        ("n6", "FILE:///tmp/a.txt"),
        ("n7", ""),
    ] {
        let asked = core.label_elsewhere("t1", OPEN_URL, &format!("{nonce} {target}"));
        assert!(ask(&mut mac, &mut core, asked).is_empty(), "{target}");
    }
    assert_eq!(answers(&core), ["n1", "n2"]);
}
