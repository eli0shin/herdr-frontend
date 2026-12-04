use std::collections::BTreeMap;

use herdr_proto::{StatusState, Terminal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Displayed {
    Idle,
    Working,
    Done,
    Blocked,
}

impl Displayed {
    pub fn as_str(self) -> &'static str {
        match self {
            Displayed::Idle => "idle",
            Displayed::Working => "working",
            Displayed::Done => "done",
            Displayed::Blocked => "blocked",
        }
    }
}

pub fn rollup(statuses: impl IntoIterator<Item = Option<Displayed>>) -> Option<Displayed> {
    statuses.into_iter().flatten().max()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Blocked,
    Done,
}

fn blocked(word: Option<&StatusState>) -> bool {
    matches!(word, Some(StatusState::Blocked | StatusState::Error))
}

fn busy(word: Option<&StatusState>) -> bool {
    matches!(
        word,
        Some(StatusState::Working | StatusState::Blocked | StatusState::Error)
    )
}

pub fn alert(
    prev: Option<&StatusState>,
    new: Option<&StatusState>,
    looking: bool,
) -> Option<Alert> {
    if blocked(new) && !blocked(prev) {
        Some(Alert::Blocked)
    } else if busy(prev) && new.is_some() && !busy(new) && !looking {
        Some(Alert::Done)
    } else {
        None
    }
}

pub fn alert_for(
    in_pane: bool,
    sub_agent: bool,
    prev: Option<&StatusState>,
    new: Option<&StatusState>,
    looking: bool,
) -> Option<Alert> {
    if sub_agent || !in_pane {
        return None;
    }
    alert(prev, new, looking)
}

pub fn toast(looking: bool) -> bool {
    !looking
}

pub fn root_agent<'a>(address: &'a str, parent: impl Fn(&str) -> Option<&'a str>) -> &'a str {
    let mut current = address;
    for _ in 0..32 {
        match parent(current) {
            Some(up) => current = up,
            None => break,
        }
    }
    current
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub word: Option<StatusState>,
    pub seen: bool,
    pub turn: u64,
    pub seen_turn: Option<u64>,
}

impl Default for Agent {
    fn default() -> Self {
        Agent {
            word: None,
            seen: true,
            turn: 0,
            seen_turn: None,
        }
    }
}

impl Agent {
    pub fn set_word(&mut self, word: Option<StatusState>, looking: bool) -> bool {
        if self.word == word {
            return false;
        }
        let was_busy = matches!(self.word, Some(StatusState::Working | StatusState::Blocked));
        match &word {
            Some(StatusState::Working | StatusState::Blocked) => self.seen = true,
            Some(_) if was_busy => self.seen = looking,
            _ => {}
        }
        self.word = word;
        true
    }

    pub fn set_turn(&mut self, turn: u64, seen_turn: Option<u64>) -> bool {
        let changed = (self.turn, self.seen_turn) != (turn, seen_turn);
        (self.turn, self.seen_turn) = (turn, seen_turn);
        changed
    }

    pub fn mark_seen(&mut self) -> bool {
        !std::mem::replace(&mut self.seen, true)
    }

    pub fn displayed(&self) -> Option<Displayed> {
        Some(match self.word.as_ref()? {
            StatusState::Working => Displayed::Working,
            StatusState::Blocked | StatusState::Error => Displayed::Blocked,
            _ if self.seen_turn.map_or(!self.seen, |seen| self.turn > seen) => Displayed::Done,
            _ => Displayed::Idle,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub terminal: &'a Terminal,
    pub in_pane: bool,
    pub looking: bool,
    pub seen_turn: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Raise {
    pub terminal: String,
    pub alert: Alert,
    pub toast: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attention {
    agents: BTreeMap<String, Agent>,
    listed_once: bool,
}

impl Attention {
    pub fn get(&self, address: &str) -> Option<&Agent> {
        self.agents.get(address)
    }

    pub fn get_mut(&mut self, address: &str) -> Option<&mut Agent> {
        self.agents.get_mut(address)
    }

    pub fn displayed(&self, address: &str) -> Option<Displayed> {
        self.agents.get(address)?.displayed()
    }

    pub fn rollup<'a>(&self, addresses: impl IntoIterator<Item = &'a str>) -> Option<Displayed> {
        rollup(addresses.into_iter().map(|a| self.displayed(a)))
    }

    pub fn update<'a>(&mut self, live: impl IntoIterator<Item = Seen<'a>>) -> Vec<Raise> {
        let mut raises = Vec::new();
        let mut present = Vec::new();
        for seen in live {
            let terminal = seen.terminal;
            present.push(terminal.address.clone());
            let word = terminal.status.as_ref().map(|s| s.state.clone());
            let agent = self.agents.entry(terminal.address.clone()).or_default();
            let sub_agent = terminal.parent.as_deref().is_some_and(|p| !p.is_empty());
            let raised = alert_for(
                seen.in_pane,
                sub_agent,
                agent.word.as_ref(),
                word.as_ref(),
                seen.looking,
            );
            agent.set_word(word, seen.looking);
            agent.set_turn(terminal.turn, seen.seen_turn);
            if let Some(alert) = raised.filter(|_| self.listed_once) {
                raises.push(Raise {
                    terminal: terminal.address.clone(),
                    alert,
                    toast: toast(seen.looking),
                });
            }
        }
        self.agents.retain(|address, _| present.contains(address));
        self.listed_once = true;
        raises
    }

    pub fn mark_seen<'a>(&mut self, addresses: impl IntoIterator<Item = &'a str>) -> bool {
        let mut changed = false;
        for address in addresses {
            if let Some(agent) = self.agents.get_mut(address) {
                changed |= agent.mark_seen();
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use StatusState::*;
    use herdr_proto::Status;

    fn w(word: StatusState) -> Option<StatusState> {
        Some(word)
    }

    #[test]
    fn alerts_follow_herdr() {
        let a = |prev: Option<StatusState>, new: Option<StatusState>, looking| {
            alert(prev.as_ref(), new.as_ref(), looking)
        };
        assert_eq!(a(w(Working), w(Blocked), true), Some(Alert::Blocked));
        assert_eq!(a(None, w(Error), false), Some(Alert::Blocked));
        assert_eq!(a(w(Blocked), w(Error), false), None);
        assert_eq!(a(w(Working), w(Idle), false), Some(Alert::Done));
        assert_eq!(a(w(Blocked), w(Done), false), Some(Alert::Done));
        assert_eq!(
            a(w(Error), w(Other("thinking".into())), false),
            Some(Alert::Done)
        );
        assert_eq!(a(w(Working), w(Idle), true), None);
        assert_eq!(a(None, w(Idle), false), None);
        assert_eq!(a(w(Working), None, false), None);
    }

    #[test]
    fn only_this_screens_root_agents_alert() {
        let (prev, new) = (w(Working), w(Done));
        assert_eq!(
            alert_for(true, false, prev.as_ref(), new.as_ref(), false),
            Some(Alert::Done)
        );
        assert_eq!(
            alert_for(false, false, prev.as_ref(), new.as_ref(), false),
            None
        );
        assert_eq!(
            alert_for(true, true, prev.as_ref(), w(Blocked).as_ref(), false),
            None
        );
    }

    #[test]
    fn a_toast_shows_only_when_the_person_is_not_looking() {
        assert!(toast(false));
        assert!(!toast(true));
    }

    #[test]
    fn finishes_you_did_not_watch_are_done_until_seen() {
        let mut a = Agent::default();
        a.set_word(w(Working), false);
        assert_eq!(a.displayed(), Some(Displayed::Working));
        a.set_word(w(Idle), false);
        assert_eq!(a.displayed(), Some(Displayed::Done));
        assert!(a.mark_seen());
        assert!(!a.mark_seen());
        assert_eq!(a.displayed(), Some(Displayed::Idle));
        a.set_word(w(Working), true);
        a.set_word(w(Done), true);
        assert_eq!(a.displayed(), Some(Displayed::Idle));
        a.set_word(w(Error), true);
        assert_eq!(a.displayed(), Some(Displayed::Blocked));
        assert!(!a.set_word(w(Error), true));
        a.set_word(None, false);
        assert_eq!(a.displayed(), None, "not an agent");
    }

    #[test]
    fn a_shared_seen_turn_decides_over_this_screen() {
        let mut a = Agent::default();
        a.set_word(w(Working), true);
        a.set_word(w(Idle), true);
        assert_eq!(a.displayed(), Some(Displayed::Idle));
        assert!(a.set_turn(3, Some(2)));
        assert_eq!(a.displayed(), Some(Displayed::Done));
        assert!(!a.set_turn(3, Some(2)));
        a.set_word(w(Working), false);
        a.set_word(w(Idle), false);
        a.set_turn(4, Some(4));
        assert_eq!(a.displayed(), Some(Displayed::Idle));
        a.set_word(w(Blocked), false);
        assert_eq!(a.displayed(), Some(Displayed::Blocked));
        a.set_word(w(Idle), false);
        a.set_turn(5, None);
        assert_eq!(a.displayed(), Some(Displayed::Done));
    }

    #[test]
    fn rollups_take_the_most_urgent() {
        use Displayed::*;
        assert_eq!(rollup([Some(Idle), Some(Done), Some(Working)]), Some(Done));
        assert_eq!(
            rollup([Some(Working), Some(Blocked), Some(Done)]),
            Some(Blocked)
        );
        assert_eq!(rollup([Some(Idle), Some(Working)]), Some(Working));
        assert_eq!(rollup([None, Some(Idle)]), Some(Idle));
        assert_eq!(rollup([None, None]), None);
        assert_eq!(Blocked.as_str(), "blocked");
    }

    #[test]
    fn root_agents_follow_parents() {
        let parents = [("t3", "t2"), ("t2", "t1")];
        let parent = |a: &str| parents.iter().find(|(c, _)| *c == a).map(|(_, p)| *p);
        assert_eq!(root_agent("t3", parent), "t1");
        assert_eq!(root_agent("t1", parent), "t1");
        let cycle = |a: &str| Some(if a == "a" { "b" } else { "a" });
        assert!(
            ["a", "b"].contains(&root_agent("a", cycle)),
            "a cycle stops"
        );
    }

    fn terminal(address: &str, word: Option<StatusState>, parent: Option<&str>) -> Terminal {
        Terminal {
            address: address.into(),
            status: word.map(|state| Status {
                state,
                ..Default::default()
            }),
            parent: parent.map(str::to_owned),
            turn: 1,
            ..Default::default()
        }
    }

    fn seen(terminal: &Terminal, looking: bool) -> Seen<'_> {
        Seen {
            terminal,
            in_pane: true,
            looking,
            seen_turn: None,
        }
    }

    #[test]
    fn the_first_listing_raises_nothing_and_later_changes_do() {
        let mut at = Attention::default();
        let blocked = terminal("t1", w(Blocked), None);
        assert_eq!(at.update([seen(&blocked, false)]), []);
        let working = terminal("t1", w(Working), None);
        assert_eq!(at.update([seen(&working, false)]), []);
        let idle = terminal("t1", w(Idle), None);
        assert_eq!(
            at.update([seen(&idle, false)]),
            [Raise {
                terminal: "t1".into(),
                alert: Alert::Done,
                toast: true
            }]
        );
        assert_eq!(at.displayed("t1"), Some(Displayed::Done));
        assert_eq!(at.rollup(["t1", "t9"]), Some(Displayed::Done));
        assert!(at.mark_seen(["t1"]));
        assert_eq!(at.displayed("t1"), Some(Displayed::Idle));
        assert_eq!(
            at.update([seen(&blocked, true)]),
            [Raise {
                terminal: "t1".into(),
                alert: Alert::Blocked,
                toast: false
            }]
        );
        at.update([]);
        assert!(at.get("t1").is_none());
    }

    #[test]
    fn sub_agents_and_terminals_outside_the_layout_stay_quiet() {
        let mut at = Attention::default();
        let child = terminal("t2", w(Working), Some("t1"));
        let outside = terminal("t3", w(Working), None);
        let outside_seen = Seen {
            in_pane: false,
            ..seen(&outside, false)
        };
        at.update([seen(&child, false), outside_seen]);
        let child = terminal("t2", w(Blocked), Some("t1"));
        let outside = terminal("t3", w(Blocked), None);
        let outside_seen = Seen {
            in_pane: false,
            ..seen(&outside, false)
        };
        assert_eq!(at.update([seen(&child, false), outside_seen]), []);
        assert_eq!(at.displayed("t2"), Some(Displayed::Blocked), "still shown");
    }
}
