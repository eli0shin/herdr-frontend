use std::collections::BTreeMap;

use herdr_proto::{Labels, Terminal};

pub use herdr_proto::terminal_set::SEEN_LABEL as SEEN;

pub const SPACE: &str = "herdr.space";
pub const TAB: &str = "herdr.tab";
pub const FOCUS_FROM: &str = "herdr.focus_from";
pub const CLOSE_TO: &str = "herdr.close_to";
pub const TAB_NAME: &str = "herdr.tab_name";
pub const OWNER: &str = "herdr.owner";
pub const OPEN_URL: &str = "herdr.open_url";
pub const OPENED: &str = "herdr.opened";
pub const PINNED: &str = "herdr.pinned";
pub const RIGHT_CLICK: &str = "herdr.right-click";
pub const WHERE: &str = "where";

fn labels<const N: usize>(pairs: [(&str, String); N]) -> Labels {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

pub fn seen(labels: &Labels) -> Option<u64> {
    labels.get(SEEN).and_then(|v| v.parse().ok())
}

pub fn pinned(labels: &Labels) -> bool {
    labels.get(PINNED).is_some_and(|v| !v.is_empty())
}

pub fn right_click_to_program(labels: &Labels) -> bool {
    labels.get(RIGHT_CLICK).map(String::as_str) == Some("program")
}

pub fn space(labels: &Labels) -> Option<&str> {
    labels
        .get(SPACE)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

pub fn tab(labels: &Labels) -> Option<&str> {
    labels
        .get(TAB)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

pub fn focus_from(labels: &Labels) -> Option<&str> {
    labels
        .get(FOCUS_FROM)
        .and_then(|s| s.split('#').next())
        .filter(|s| !s.is_empty())
}

pub fn close_to(labels: &Labels) -> Option<&str> {
    labels
        .get(CLOSE_TO)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

pub fn owner(labels: &Labels) -> Option<&str> {
    labels
        .get(OWNER)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}

pub fn open_url(labels: &Labels) -> Option<(&str, &str)> {
    let (nonce, url) = labels.get(OPEN_URL)?.split_once(' ')?;
    let url = url.trim();
    (!nonce.is_empty() && !url.is_empty()).then_some((nonce, url))
}

pub fn tab_name(labels: &Labels) -> Option<&str> {
    labels
        .get(TAB_NAME)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
}

pub fn for_new_pane(space: &str, tab: &str) -> Labels {
    labels([
        (SPACE, space.to_owned()),
        (TAB, tab.to_owned()),
        (SEEN, "0".to_owned()),
    ])
}

pub fn for_keep(space: &str, tab: &str) -> Labels {
    labels([(SPACE, space.to_owned()), (TAB, tab.to_owned())])
}

pub fn for_park() -> Labels {
    labels([(SPACE, String::new()), (TAB, String::new())])
}

pub fn for_pin(pinned: bool) -> Labels {
    labels([(PINNED, if pinned { "1" } else { "" }.to_owned())])
}

pub fn for_seen(turn: u64) -> Labels {
    labels([(SEEN, turn.to_string())])
}

pub fn for_unread(turn: u64) -> Option<Labels> {
    (turn > 0).then(|| for_seen(turn - 1))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenWrite {
    pub terminal: String,
    pub turn: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenTracker {
    looked: BTreeMap<String, u64>,
    written: BTreeMap<String, u64>,
}

impl SeenTracker {
    pub fn seen_turn(&self, terminal: &Terminal) -> Option<u64> {
        seen(&terminal.labels).max(self.written.get(&terminal.address).copied())
    }

    pub fn echoed(&mut self, highs: &BTreeMap<String, u64>, resynced: bool) {
        if resynced {
            self.written.clear();
        } else {
            self.written
                .retain(|address, turn| highs.get(address).is_none_or(|high| high < turn));
        }
    }

    pub fn look<'a>(&mut self, looking: impl IntoIterator<Item = &'a Terminal>) -> Vec<SeenWrite> {
        let looking: Vec<&Terminal> = looking.into_iter().collect();
        self.looked
            .retain(|address, _| looking.iter().any(|t| &t.address == address));
        let mut writes = Vec::new();
        for terminal in looking {
            if terminal.status.is_none() || !terminal.is_live() {
                continue;
            }
            let turn = terminal.turn;
            if self.looked.get(&terminal.address) == Some(&turn) {
                continue;
            }
            self.looked.insert(terminal.address.clone(), turn);
            if self.seen_turn(terminal).is_some_and(|seen| seen >= turn) {
                continue;
            }
            self.written.insert(terminal.address.clone(), turn);
            writes.push(SeenWrite {
                terminal: terminal.address.clone(),
                turn,
            });
        }
        writes
    }

    pub fn failed(&mut self, write: &SeenWrite) {
        if self.written.get(&write.terminal) == Some(&write.turn) {
            self.written.remove(&write.terminal);
            self.looked.remove(&write.terminal);
        }
    }

    pub fn retain(&mut self, live: impl Fn(&str) -> bool) {
        self.written.retain(|address, _| live(address));
        self.looked.retain(|address, _| live(address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use herdr_proto::{Status, StatusState};

    fn agent(address: &str, turn: u64, seen: Option<u64>) -> Terminal {
        let mut t = Terminal {
            address: address.into(),
            turn,
            status: Some(Status {
                state: StatusState::Idle,
                ..Default::default()
            }),
            ..Default::default()
        };
        if let Some(seen) = seen {
            t.labels.insert(SEEN.into(), seen.to_string());
        }
        t
    }

    fn write(terminal: &str, turn: u64) -> SeenWrite {
        SeenWrite {
            terminal: terminal.into(),
            turn,
        }
    }

    #[test]
    fn label_values_read_as_herdr_app_reads_them() {
        let mut l = Labels::new();
        assert_eq!(seen(&l), None, "missing is not 0");
        l.insert(SEEN.into(), "x".into());
        assert_eq!(seen(&l), None);
        l.insert(SEEN.into(), "4".into());
        assert_eq!(seen(&l), Some(4));
        assert!(!pinned(&l));
        l.insert(PINNED.into(), "".into());
        assert!(!pinned(&l));
        l.insert(PINNED.into(), "1".into());
        assert!(pinned(&l));
        assert!(!right_click_to_program(&l));
        l.insert(RIGHT_CLICK.into(), "program".into());
        assert!(right_click_to_program(&l));
        l.insert(SPACE.into(), "".into());
        assert_eq!(space(&l), None);
        l.insert(SPACE.into(), "sp1".into());
        l.insert(TAB.into(), "tb1".into());
        assert_eq!((space(&l), tab(&l)), (Some("sp1"), Some("tb1")));
        assert_eq!((focus_from(&l), tab_name(&l)), (None, None));
        l.insert(FOCUS_FROM.into(), "".into());
        l.insert(TAB_NAME.into(), "  ".into());
        assert_eq!((focus_from(&l), tab_name(&l)), (None, None));
        l.insert(FOCUS_FROM.into(), "t7".into());
        l.insert(TAB_NAME.into(), " Diff ".into());
        assert_eq!((focus_from(&l), tab_name(&l)), (Some("t7"), Some("Diff")));
        l.insert(FOCUS_FROM.into(), "t7#a1b2".into());
        assert_eq!(focus_from(&l), Some("t7"));
        l.insert(FOCUS_FROM.into(), "#a1b2".into());
        assert_eq!(focus_from(&l), None);
        assert_eq!(close_to(&l), None);
        l.insert(CLOSE_TO.into(), "".into());
        assert_eq!(close_to(&l), None);
        l.insert(CLOSE_TO.into(), "t8".into());
        assert_eq!(close_to(&l), Some("t8"));
        assert_eq!((owner(&l), open_url(&l)), (None, None));
        l.insert(OWNER.into(), "".into());
        assert_eq!(owner(&l), None);
        l.insert(OWNER.into(), "mac-1a2b".into());
        assert_eq!(owner(&l), Some("mac-1a2b"));
        for bad in ["", "n1", "n1 ", " https://x.dev", "n1  "] {
            l.insert(OPEN_URL.into(), bad.into());
            assert_eq!(open_url(&l), None, "{bad:?}");
        }
        l.insert(OPEN_URL.into(), "n1 https://x.dev/a#b?c=d".into());
        assert_eq!(open_url(&l), Some(("n1", "https://x.dev/a#b?c=d")));
    }

    #[test]
    fn label_writes_match_herdr_app() {
        let pairs = |l: Labels| l.into_iter().collect::<Vec<_>>();
        let s = |v: &str| v.to_owned();
        assert_eq!(
            pairs(for_new_pane("sp1", "tb1")),
            [(s(SEEN), s("0")), (s(SPACE), s("sp1")), (s(TAB), s("tb1"))]
        );
        assert_eq!(
            pairs(for_keep("sp1", "tb1")),
            [(s(SPACE), s("sp1")), (s(TAB), s("tb1"))]
        );
        assert_eq!(pairs(for_park()), [(s(SPACE), s("")), (s(TAB), s(""))]);
        assert_eq!(pairs(for_pin(true)), [(s(PINNED), s("1"))]);
        assert_eq!(pairs(for_pin(false)), [(s(PINNED), s(""))]);
        assert_eq!(for_unread(0), None);
        assert_eq!(for_unread(3), Some(for_seen(2)));
    }

    #[test]
    fn a_look_writes_once_per_turn_and_only_raises() {
        let mut s = SeenTracker::default();
        let t = agent("t1", 3, Some(2));
        assert_eq!(s.look([&t]), [write("t1", 3)]);
        assert_eq!(s.seen_turn(&t), Some(3), "counted before the echo");
        assert_eq!(s.look([&t]), [], "once per turn");
        let mut s = SeenTracker::default();
        assert_eq!(s.look([&agent("t1", 3, Some(3))]), []);
        assert_eq!(s.look([&agent("t1", 3, Some(5))]), []);
        assert_eq!(s.look([&agent("t2", 0, None)]), [write("t2", 0)]);
    }

    #[test]
    fn a_mark_unread_elsewhere_holds_while_the_screen_stays_on_it() {
        let mut s = SeenTracker::default();
        let t = agent("t1", 4, Some(3));
        assert_eq!(s.look([&t]), [write("t1", 4)]);
        let mut highs = BTreeMap::new();
        highs.insert("t1".to_owned(), 4);
        s.echoed(&highs, false);
        let unread = agent("t1", 4, Some(3));
        assert_eq!(s.seen_turn(&unread), Some(3));
        assert_eq!(s.look([&unread]), []);
        assert_eq!(s.look([]), []);
        assert_eq!(s.look([&unread]), [write("t1", 4)]);
    }

    #[test]
    fn a_write_stays_known_under_a_later_lower_one_in_the_same_batch() {
        let mut s = SeenTracker::default();
        let t = agent("t1", 5, Some(4));
        assert_eq!(s.look([&t]), [write("t1", 5)]);
        let mut highs = BTreeMap::new();
        highs.insert("t1".to_owned(), 3);
        s.echoed(&highs, false);
        assert_eq!(s.seen_turn(&agent("t1", 5, Some(3))), Some(5));
        highs.insert("t1".to_owned(), 5);
        s.echoed(&highs, false);
        assert_eq!(s.seen_turn(&agent("t1", 5, Some(3))), Some(3));
    }

    #[test]
    fn a_resync_forgets_every_unechoed_write() {
        let mut s = SeenTracker::default();
        s.look([&agent("t1", 2, None)]);
        s.echoed(&BTreeMap::new(), false);
        assert_eq!(s.seen_turn(&agent("t1", 2, None)), Some(2));
        s.echoed(&BTreeMap::new(), true);
        assert_eq!(s.seen_turn(&agent("t1", 2, None)), None);
    }

    #[test]
    fn non_agents_finished_terminals_and_failed_writes() {
        let mut s = SeenTracker::default();
        let mut shell = agent("t1", 1, None);
        shell.status = None;
        let mut done = agent("t2", 1, None);
        done.state = herdr_proto::TerminalState::Finished;
        assert_eq!(s.look([&shell, &done]), []);
        let t = agent("t3", 1, None);
        let w = s.look([&t]);
        s.failed(&w[0]);
        assert_eq!(s.seen_turn(&t), None);
        assert_eq!(s.look([&t]), w, "tried again");
        s.retain(|_| false);
        assert_eq!(s, SeenTracker::default());
    }
}
