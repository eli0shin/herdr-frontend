use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use herdr_proto::{CloseReason, Reason, RpcError, Terminal, Version, rpc::ErrorKind};

use crate::document::Document;
use crate::labels;

pub const BIRTH_GRACE: Duration = Duration::from_secs(5);
pub const BIRTH_MEMORY: Duration = Duration::from_secs(30);
pub const CHILD_LIFETIME_CORE: Version = Version::new(0, 1, 13);

pub fn stream_closed(reason: &CloseReason) -> bool {
    matches!(
        reason.reason,
        Some(Reason::Exited | Reason::Killed | Reason::Finished)
    )
}

pub fn closed_by_lookup(result: Result<&Terminal, &RpcError>) -> bool {
    match result {
        Ok(record) => matches!(record.reason, Some(Reason::Exited | Reason::Killed)),
        Err(error) => error.kind == ErrorKind::NotFound,
    }
}

pub fn missing(
    doc: &Document,
    live: impl Fn(&str) -> bool,
    just_born: impl Fn(&str) -> bool,
) -> Vec<(String, String)> {
    doc.tabs()
        .flat_map(|t| t.root.terminals())
        .filter_map(|n| {
            let address = n.terminal()?;
            (!live(address) && !just_born(address)).then(|| (n.id.clone(), address.to_owned()))
        })
        .collect()
}

#[derive(Clone, Debug, Default)]
pub struct Births {
    born: BTreeMap<String, Instant>,
}

impl Births {
    pub fn born(&mut self, address: &str, now: Instant) {
        self.born.insert(address.to_owned(), now);
    }

    pub fn just_born(&mut self, address: &str, now: Instant) -> bool {
        self.born
            .retain(|_, at| now.saturating_duration_since(*at) < BIRTH_MEMORY);
        self.born
            .get(address)
            .is_some_and(|at| now.saturating_duration_since(*at) < BIRTH_GRACE)
    }

    pub fn take(&mut self, address: &str) -> bool {
        self.born.remove(address).is_some()
    }
}

pub const LAUNCH_FAILURE: Duration = Duration::from_secs(2);

pub fn launch_failure(reason: &CloseReason, elapsed: Option<Duration>) -> Option<i32> {
    let code = reason.exit_code.filter(|c| *c != 0)?;
    let quick = elapsed? <= LAUNCH_FAILURE;
    (reason.reason == Some(Reason::Exited) && quick).then_some(code)
}

pub fn ran_for(reason: &CloseReason, created_ms: Option<u64>) -> Option<Duration> {
    let ms = reason.finished_ms?.checked_sub(created_ms?)?;
    Some(Duration::from_millis(ms))
}

pub fn launch_failure_body(code: i32, output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let tail = &lines[lines.len().saturating_sub(5)..];
    std::iter::once(format!("Exit code {code}"))
        .chain(tail.iter().map(|l| (*l).to_owned()))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn legacy_child_lifetime(version: Option<Version>) -> bool {
    version.is_some_and(|v| v < CHILD_LIFETIME_CORE)
}

pub fn kill_targets<'a>(
    mut doomed: Vec<String>,
    live: impl IntoIterator<Item = &'a Terminal> + Clone,
    placed: impl Fn(&str) -> bool,
    walk: impl Fn(&str) -> bool,
) -> Vec<String> {
    let mut i = 0;
    while i < doomed.len() {
        let parent = doomed[i].clone();
        i += 1;
        if !walk(&parent) {
            continue;
        }
        for child in live.clone() {
            if child.parent.as_deref() == Some(parent.as_str())
                && walk(&child.address)
                && !doomed.contains(&child.address)
                && !placed(&child.address)
                && labels::space(&child.labels).is_none()
            {
                doomed.push(child.address.clone());
            }
        }
    }
    doomed
}

pub fn close_targets<'a>(
    addresses: Vec<String>,
    live: impl IntoIterator<Item = &'a Terminal> + Clone,
    placed: impl Fn(&str) -> bool,
    legacy: impl Fn(&str) -> bool,
) -> Vec<String> {
    kill_targets(addresses, live, placed, legacy)
}

pub fn kill_tree_targets<'a>(
    address: &str,
    live: impl IntoIterator<Item = &'a Terminal> + Clone,
    placed: impl Fn(&str) -> bool,
) -> Vec<String> {
    kill_targets(vec![address.to_owned()], live, placed, |_| true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Node;
    use crate::document::{Axis, Content, Space, Tab};
    use crate::intent::Intent;

    fn ended(reason: Option<Reason>) -> CloseReason {
        CloseReason {
            reason,
            ..Default::default()
        }
    }

    #[test]
    fn a_stream_closes_its_pane_only_when_the_program_ended() {
        assert!(stream_closed(&ended(Some(Reason::Exited))));
        assert!(stream_closed(&ended(Some(Reason::Killed))));
        assert!(stream_closed(&ended(Some(Reason::Finished))));
        assert!(!stream_closed(&ended(Some(Reason::ServerStop))));
        assert!(!stream_closed(&ended(Some(Reason::Other(
            "vanished".into()
        )))));
        assert!(!stream_closed(&ended(None)), "a broken stream");
    }

    #[test]
    fn a_lookup_closes_exited_killed_and_unknown_terminals() {
        let record = |reason| Terminal {
            reason,
            ..Default::default()
        };
        assert!(closed_by_lookup(Ok(&record(Some(Reason::Exited)))));
        assert!(closed_by_lookup(Ok(&record(Some(Reason::Killed)))));
        assert!(!closed_by_lookup(Ok(&record(Some(Reason::Finished)))));
        assert!(!closed_by_lookup(Ok(&record(Some(Reason::HolderLost)))));
        assert!(
            !closed_by_lookup(Ok(&record(None))),
            "lost, a shell follows"
        );
        let error = |kind| RpcError {
            code: -32000,
            message: "x".into(),
            kind,
            hint: None,
            data: Default::default(),
        };
        assert!(closed_by_lookup(Err(&error(ErrorKind::NotFound))));
        assert!(!closed_by_lookup(Err(&error(ErrorKind::Unavailable))));
    }

    fn doc() -> Document {
        let mut tab = Tab::with_pane("c1", "", Node::pane("x1", "t1"));
        tab.root
            .split("x1", Axis::Row, Node::pane("x2", "t2"), "k".into());
        tab.root.split(
            "x2",
            Axis::Row,
            Node::block("m", Content::mod_block("board", None)),
            "k2".into(),
        );
        Document {
            spaces: vec![Space {
                id: "s1".into(),
                tabs: vec![tab],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn missing_panes_skip_live_and_just_born_terminals_and_mods() {
        let d = doc();
        assert_eq!(
            missing(&d, |a| a == "t1", |_| false),
            [("x2".to_owned(), "t2".to_owned())]
        );
        assert_eq!(missing(&d, |a| a == "t1", |a| a == "t2"), []);
        let mut d = d;
        assert!(d.apply(&Intent::RemovePane { pane: "x2".into() }));
        assert!(
            !d.apply(&Intent::RemovePane { pane: "x2".into() }),
            "converges"
        );
    }

    #[test]
    fn only_this_screens_births_get_five_seconds() {
        let t0 = Instant::now();
        let mut b = Births::default();
        b.born("t1", t0);
        assert!(b.just_born("t1", t0 + Duration::from_secs(4)));
        assert!(!b.just_born("t1", t0 + Duration::from_secs(5)));
        assert!(!b.just_born("t2", t0), "another client's");
        assert!(b.take("t1"));
        b.born("t3", t0);
        assert!(!b.just_born("t3", t0 + BIRTH_MEMORY));
        assert!(!b.take("t3"), "forgotten after 30 s");
    }

    #[test]
    fn a_quick_failing_exit_is_a_launch_failure() {
        let ended = |reason, code, finished| CloseReason {
            reason: Some(reason),
            exit_code: code,
            finished_ms: finished,
            ..Default::default()
        };
        let ms = |ms| Some(Duration::from_millis(ms));
        let quick = ended(Reason::Exited, Some(127), Some(1_500));
        assert_eq!(ran_for(&quick, Some(1_000)), ms(500));
        assert_eq!(launch_failure(&quick, ran_for(&quick, Some(0))), Some(127));
        let at_two = ended(Reason::Exited, Some(1), Some(2_000));
        assert_eq!(
            launch_failure(&at_two, ms(2_000)),
            Some(1),
            "2 s still counts"
        );
        let late = ended(Reason::Exited, Some(1), Some(2_001));
        assert_eq!(launch_failure(&late, ms(2_001)), None);
        let ok = ended(Reason::Exited, Some(0), Some(100));
        assert_eq!(launch_failure(&ok, ms(100)), None, "a zero exit");
        let killed = ended(Reason::Killed, Some(1), Some(100));
        assert_eq!(launch_failure(&killed, ms(100)), None);
        assert_eq!(
            launch_failure(&quick, None),
            None,
            "how long it ran isn't known"
        );
        assert_eq!(ran_for(&quick, None), None);
        assert_eq!(
            launch_failure_body(127, "\nzsh: no such file\n\n  \n"),
            "Exit code 127 · zsh: no such file"
        );
        assert_eq!(launch_failure_body(1, ""), "Exit code 1");
        let many = (1..=8).map(|i| format!("line {i}\n")).collect::<String>();
        assert_eq!(
            launch_failure_body(2, &many),
            "Exit code 2 · line 4 · line 5 · line 6 · line 7 · line 8"
        );
    }

    #[test]
    fn legacy_cores_are_before_0_1_13() {
        assert!(legacy_child_lifetime(Version::parse("0.1.12")));
        assert!(!legacy_child_lifetime(Version::parse("0.1.13")));
        assert!(!legacy_child_lifetime(Version::parse("hc 0.1.22")));
        assert!(!legacy_child_lifetime(None));
    }

    fn child(address: &str, parent: &str, space: Option<&str>) -> Terminal {
        let mut t = Terminal {
            address: address.into(),
            parent: Some(parent.into()),
            ..Default::default()
        };
        if let Some(space) = space {
            t.labels.insert(labels::SPACE.into(), space.into());
        }
        t
    }

    #[test]
    fn closing_kills_only_the_panes_terminals_on_a_new_core() {
        let live = [child("t2", "t1", None), child("t3", "t2", None)];
        assert_eq!(
            close_targets(vec!["t1".into()], &live, |_| false, |_| false),
            ["t1"]
        );
    }

    #[test]
    fn closing_on_an_old_core_walks_unplaced_unlabeled_children() {
        let live = [
            child("t2", "t1", None),
            child("t3", "t2", None),
            child("t4", "t1", Some("sp1")),
            child("t5", "t1", None),
            child("t6", "t5", None),
            child("t7", "t1", Some("")),
        ];
        let placed = |a: &str| a == "t5";
        let targets = close_targets(vec!["t1".into()], &live, placed, |_| true);
        assert_eq!(targets, ["t1", "t2", "t7", "t3"]);
        let remote = [
            child("devbox/t2", "devbox/t1", None),
            child("t2", "t1", None),
        ];
        let legacy = |a: &str| a.starts_with("devbox/");
        let targets = close_targets(
            vec!["devbox/t1".into(), "t1".into()],
            &remote,
            |_| false,
            legacy,
        );
        assert_eq!(targets, ["devbox/t1", "t1", "devbox/t2"]);
    }

    #[test]
    fn an_explicit_kill_walks_on_any_core() {
        let live = [child("t2", "t1", None), child("t3", "t1", Some("sp1"))];
        assert_eq!(kill_tree_targets("t1", &live, |_| false), ["t1", "t2"]);
    }

    #[test]
    fn parking_keeps_the_program_and_takes_the_pane_out() {
        assert_eq!(labels::for_park().values().collect::<Vec<_>>(), ["", ""]);
        let mut d = doc();
        assert!(d.apply(&Intent::RemovePane { pane: "x1".into() }));
        assert_eq!(d.addresses(), ["t2"]);
    }
}
