use std::collections::{BTreeMap, BTreeSet};

use herdr_proto::StatusState;
use herdr_shared::{Node, Space, Tab, labels};
use serde::{Deserialize, Serialize};

use crate::world::{SpaceExt, World};

pub const FOCUS_HISTORY: usize = 32;
pub const RECENT_SPACES: usize = 20;

pub const PALETTE_RECENT: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focused: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoomed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settled: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opener: Option<String>,
}

impl TabView {
    fn is_empty(&self) -> bool {
        self == &TabView::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub name: String,
    pub folder: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenRecord {
    pub word: Option<StatusState>,
    pub seen: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct JumpList {
    list: Vec<String>,
    pos: usize,
    current: Option<String>,
    since: f64,
    pending: Option<String>,
}

impl JumpList {
    pub const DWELL: f64 = 1.0;
    pub const MAX: usize = 100;

    pub fn entries(&self) -> &[String] {
        &self.list
    }

    pub fn position(&self) -> usize {
        self.pos
    }

    fn push(&mut self, tab: &str) {
        self.list.retain(|t| t != tab);
        self.list.push(tab.to_owned());
        if self.list.len() > Self::MAX {
            self.list.drain(..self.list.len() - Self::MAX);
        }
    }

    pub fn shown(&mut self, tab: Option<&str>, now: f64) {
        let Some(tab) = tab else { return };
        if self.current.as_deref() == Some(tab) {
            return;
        }
        if self.pending.as_deref() == Some(tab) {
            self.pending = None;
        } else {
            self.pending = None;
            if let Some(current) = self.current.clone()
                && now - self.since >= Self::DWELL
            {
                self.push(&current);
            }
            self.pos = self.list.len();
        }
        self.current = Some(tab.to_owned());
        self.since = now;
    }

    fn jump(&mut self, from: isize, step: isize, live: &impl Fn(&str) -> bool) -> Option<String> {
        let mut i = from;
        while i >= 0 && (i as usize) < self.list.len() {
            let tab = &self.list[i as usize];
            if self.current.as_ref() != Some(tab) && live(tab) {
                self.pos = i as usize;
                self.pending = Some(tab.clone());
                return Some(tab.clone());
            }
            i += step;
        }
        None
    }

    pub fn back(&mut self, live: impl Fn(&str) -> bool) -> Option<String> {
        if self.pos >= self.list.len()
            && let Some(current) = self.current.clone()
        {
            self.list.retain(|t| live(t));
            if !self.list.iter().any(|t| *t != current) {
                return None;
            }
            self.push(&current);
            self.pos = self.list.len() - 1;
        }
        self.jump(self.pos as isize - 1, -1, &live)
    }

    pub fn forward(&mut self, live: impl Fn(&str) -> bool) -> Option<String> {
        self.jump(self.pos as isize + 1, 1, &live)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Before {
    pub spaces: Vec<(String, Vec<String>)>,
    pub active: Option<String>,
    pub selected: BTreeMap<String, String>,
    pub agents: Vec<(String, String)>,
    pub openers: BTreeMap<String, String>,
    pub loaded: BTreeSet<Option<String>>,
    pub close_to: Vec<String>,
    pub focus_from: BTreeMap<String, String>,
}

impl Before {
    pub fn capture(view: &View, world: &World) -> Before {
        Before {
            spaces: world
                .spaces()
                .map(|s| (s.id.clone(), s.tabs.iter().map(|t| t.id.clone()).collect()))
                .collect(),
            active: view.active_space(world).map(|s| s.id.clone()),
            selected: world
                .spaces()
                .filter_map(|s| Some((s.id.clone(), view.selected_tab(world, s)?.id.clone())))
                .collect(),
            agents: Vec::new(),
            openers: view
                .tabs
                .iter()
                .filter_map(|(tab, v)| Some((tab.clone(), v.opener.clone()?)))
                .collect(),
            loaded: world
                .machines()
                .filter(|(_, m)| m.shown().is_some())
                .map(|(key, _)| key.clone())
                .collect(),
            close_to: Vec::new(),
            focus_from: world
                .terminals()
                .map(|t| {
                    let label = t.labels.get(labels::FOCUS_FROM).cloned();
                    (t.address.clone(), label.unwrap_or_default())
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct View {
    pub active: Option<String>,
    pub spaces: BTreeMap<String, String>,
    pub tabs: BTreeMap<String, TabView>,
    pub recent: Vec<Recent>,
    pub seen: BTreeMap<String, SeenRecord>,
    pub palette: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewed: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub machine_spaces: BTreeMap<String, String>,
    #[serde(skip)]
    pub jumps: JumpList,
}

impl View {
    pub fn from_json(text: &str) -> Result<View, serde_json::Error> {
        serde_json::from_str(text)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a view always serializes")
    }

    pub fn active_space<'w>(&self, world: &'w World) -> Option<&'w Space> {
        self.active
            .as_deref()
            .and_then(|id| world.space(id))
            .or_else(|| world.spaces().next())
    }

    pub fn selected_tab<'w>(&self, _world: &'w World, space: &'w Space) -> Option<&'w Tab> {
        self.spaces
            .get(&space.id)
            .and_then(|id| space.tab(id))
            .or_else(|| space.tabs.first())
    }

    pub fn shown_tab<'w>(&self, world: &'w World) -> Option<&'w Tab> {
        self.selected_tab(world, self.active_space(world)?)
    }

    pub fn focused_in(&self, tab: &Tab) -> Option<String> {
        self.tabs
            .get(&tab.id)
            .and_then(|v| v.focused.as_deref())
            .filter(|id| tab.root.find(id).is_some_and(Node::is_pane))
            .map(str::to_owned)
            .or_else(|| tab.root.panes().first().map(|n| n.id.clone()))
    }

    pub fn focused(&self, world: &World) -> Option<String> {
        self.focused_in(self.shown_tab(world)?)
    }

    pub fn zoomed_in(&self, tab: &Tab) -> Option<String> {
        self.tabs
            .get(&tab.id)
            .and_then(|v| v.zoomed.as_deref())
            .filter(|id| tab.root.find(id).is_some_and(Node::is_pane))
            .filter(|_| tab.root.panes().len() > 1)
            .map(str::to_owned)
    }

    pub fn shown_root<'t>(&self, tab: &'t Tab) -> &'t Node {
        self.zoomed_in(tab)
            .and_then(|id| tab.root.find(&id))
            .unwrap_or(&tab.root)
    }

    pub fn settled(&self, tab: &str) -> bool {
        self.tabs.get(tab).is_some_and(|v| v.settled.is_some())
    }

    pub fn focus(&mut self, tab: &str, pane: &str) {
        let v = self.tabs.entry(tab.to_owned()).or_default();
        if v.zoomed.is_some() {
            v.zoomed = Some(pane.to_owned());
        }
        if let Some(old) = v.focused.take().filter(|o| o != pane) {
            v.before.retain(|p| *p != old && p != pane);
            v.before.push(old);
            if v.before.len() > FOCUS_HISTORY {
                v.before.remove(0);
            }
        }
        v.focused = Some(pane.to_owned());
    }

    pub fn select_tab(&mut self, world: &World, tab: &str) -> bool {
        let Some(space) = world.space_of(tab).filter(|s| s.tab(tab).is_some()) else {
            return false;
        };
        self.spaces.insert(space.id.clone(), tab.to_owned());
        self.active = Some(space.id.clone());
        self.unsettle(tab);
        true
    }

    pub fn focus_pane(&mut self, world: &World, pane: &str) -> bool {
        let Some(tab) = world
            .tab_of(pane)
            .filter(|t| t.root.find(pane).is_some_and(Node::is_pane))
        else {
            return false;
        };
        let tab = tab.id.clone();
        let current = world.tab(&tab).and_then(|t| self.focused_in(t));
        let v = self.tabs.entry(tab.clone()).or_default();
        if v.focused.is_none() {
            v.focused = current;
        }
        self.focus(&tab, pane);
        self.select_tab(world, &tab)
    }

    pub fn toggle_zoom(&mut self, world: &World, pane: &str) -> bool {
        let Some(tab) = world.tab_of(pane) else {
            return false;
        };
        if tab.root.panes().len() < 2 {
            return false;
        }
        let id = tab.id.clone();
        if self.zoomed_in(tab).as_deref() == Some(pane) {
            self.tabs.entry(id).or_default().zoomed = None;
            return false;
        }
        self.tabs.entry(id.clone()).or_default().zoomed = Some(pane.to_owned());
        self.focus(&id, pane);
        true
    }

    pub fn unzoom(&mut self, tab: &str) {
        if let Some(v) = self.tabs.get_mut(tab) {
            v.zoomed = None;
        }
    }

    pub fn settle(&mut self, tab: &str, now_ms: u64) {
        self.tabs.entry(tab.to_owned()).or_default().settled = Some(now_ms);
    }

    pub fn opened_from(&mut self, tab: &str, opener: &str) {
        self.tabs.entry(tab.to_owned()).or_default().opener = Some(opener.to_owned());
    }

    pub fn unsettle(&mut self, tab: &str) -> bool {
        self.tabs
            .get_mut(tab)
            .is_some_and(|v| v.settled.take().is_some())
    }

    pub fn remember_command(&mut self, name: &str) {
        self.palette.retain(|n| n != name);
        self.palette.insert(0, name.to_owned());
        self.palette.truncate(PALETTE_RECENT);
    }

    pub fn remember_closed(&mut self, name: &str, folder: &str) {
        self.recent.retain(|r| r.name != name);
        self.recent.insert(
            0,
            Recent {
                name: name.to_owned(),
                folder: folder.to_owned(),
            },
        );
        self.recent.truncate(RECENT_SPACES);
    }

    pub fn reconcile(&mut self, world: &World, before: &Before) {
        let gone = |id: &str, exists: bool| !exists && world.loaded_for(id);
        self.tabs.retain(|id, _| !gone(id, world.tab(id).is_some()));
        for (id, v) in self.tabs.iter_mut() {
            let Some(tab) = world.tab(id) else { continue };
            let here = |p: &str| tab.root.find(p).is_some_and(Node::is_pane);
            v.before.retain(|p| here(p));
            if v.focused.as_deref().is_some_and(|f| !here(f)) {
                v.focused = v.before.pop();
            }
            if v.zoomed.as_deref().is_some_and(|z| !here(z)) || tab.root.panes().len() < 2 {
                v.zoomed = None;
            }
            if v.opener
                .as_deref()
                .is_some_and(|o| gone(o, world.tab(o).is_some()))
            {
                v.opener = None;
            }
        }
        self.tabs.retain(|_, v| !v.is_empty());
        self.spaces
            .retain(|id, _| !gone(id, world.space(id).is_some()));
        for (space_id, tabs) in &before.spaces {
            let Some(space) = world.space(space_id) else {
                continue;
            };
            let Some(selected) = before.selected.get(space_id) else {
                continue;
            };
            if space.tab(selected).is_some() {
                continue;
            }
            let at = tabs.iter().position(|t| t == selected).unwrap_or(0);
            let next = tabs[at + 1..]
                .iter()
                .find(|t| space.tab(t).is_some())
                .or_else(|| tabs[..at].iter().rev().find(|t| space.tab(t).is_some()))
                .cloned()
                .or_else(|| space.tabs.last().map(|t| t.id.clone()));
            match next {
                Some(next) => self.spaces.insert(space_id.clone(), next),
                None => self.spaces.remove(space_id),
            };
        }
        self.spaces
            .retain(|space, tab| world.space(space).is_none_or(|s| s.tab(tab).is_some()));
        self.machine_spaces
            .retain(|_, id| !gone(id, world.space(id).is_some()));
        if let Some(active) = self.active.clone()
            && gone(&active, world.space(&active).is_some())
        {
            let order: Vec<&String> = before.spaces.iter().map(|(id, _)| id).collect();
            let at = order.iter().position(|id| **id == active);
            self.active = at
                .and_then(|at| {
                    order[at + 1..]
                        .iter()
                        .find(|id| world.space(id).is_some())
                        .or_else(|| {
                            order[..at]
                                .iter()
                                .rev()
                                .find(|id| world.space(id).is_some())
                        })
                })
                .map(|id| (*id).clone())
                .or_else(|| before.active.clone().filter(|id| world.space(id).is_some()))
                .or_else(|| world.spaces().next().map(|s| s.id.clone()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(tabs: &[&str]) -> impl Fn(&str) -> bool {
        let tabs: Vec<String> = tabs.iter().map(|s| s.to_string()).collect();
        move |t: &str| tabs.iter().any(|x| x == t)
    }

    fn visit(j: &mut JumpList, tabs: &[&str], now: &mut f64) {
        for tab in tabs {
            j.shown(Some(tab), *now);
            *now += 2.0;
        }
    }

    #[test]
    fn a_tab_joins_after_a_second_on_screen() {
        let mut j = JumpList::default();
        j.shown(Some("a"), 0.0);
        j.shown(Some("b"), 0.5);
        assert!(j.entries().is_empty(), "a was on screen for half a second");
        j.shown(Some("c"), 2.0);
        assert_eq!(j.entries(), ["b"]);
        j.shown(None, 5.0);
        assert_eq!(j.entries(), ["b"], "no tab shown changes nothing");
    }

    #[test]
    fn back_and_forward_walk_the_list_and_skip_closed_tabs() {
        let mut j = JumpList::default();
        let mut now = 0.0;
        visit(&mut j, &["a", "b", "c", "d"], &mut now);
        assert_eq!(j.entries(), ["a", "b", "c"]);
        let all = live(&["a", "b", "c", "d"]);
        assert_eq!(j.back(&all).as_deref(), Some("c"));
        assert_eq!(
            j.entries(),
            ["a", "b", "c", "d"],
            "leaving the end remembers d"
        );
        j.shown(Some("c"), now);
        assert_eq!(j.back(&all).as_deref(), Some("b"));
        j.shown(Some("b"), now);
        assert_eq!(j.forward(&all).as_deref(), Some("c"));
        j.shown(Some("c"), now);
        assert_eq!(j.forward(&all).as_deref(), Some("d"));
        j.shown(Some("d"), now);
        assert_eq!(j.forward(&all), None);
        let no_b = live(&["a", "c", "d"]);
        assert_eq!(j.back(&no_b).as_deref(), Some("c"));
        j.shown(Some("c"), now);
        assert_eq!(j.back(&no_b).as_deref(), Some("a"));
    }

    #[test]
    fn going_somewhere_new_after_jumping_back_drops_nothing() {
        let mut j = JumpList::default();
        let mut now = 0.0;
        visit(&mut j, &["a", "b", "c"], &mut now);
        let all = live(&["a", "b", "c", "x"]);
        assert_eq!(j.back(&all).as_deref(), Some("b"));
        j.shown(Some("b"), now);
        now += 2.0;
        j.shown(Some("x"), now);
        assert_eq!(j.entries(), ["a", "c", "b"], "b moved to the end; c stays");
        assert_eq!(j.position(), 3);
    }

    #[test]
    fn back_with_nowhere_to_go_does_nothing() {
        let mut j = JumpList::default();
        assert_eq!(j.back(|_| true), None);
        j.shown(Some("a"), 0.0);
        assert_eq!(j.back(|_| true), None);
        assert!(j.entries().is_empty(), "nothing happened, so a didn't join");
    }

    #[test]
    fn the_list_holds_a_hundred_tabs_each_once() {
        let mut j = JumpList::default();
        let mut now = 0.0;
        for i in 0..150 {
            j.shown(Some(&format!("t{i}")), now);
            now += 2.0;
        }
        j.shown(Some("t3"), now);
        now += 2.0;
        j.shown(Some("t149"), now);
        assert_eq!(j.entries().len(), JumpList::MAX);
        assert_eq!(j.entries().last().map(String::as_str), Some("t3"));
        assert_eq!(j.entries().iter().filter(|t| *t == "t149").count(), 1);
    }

    #[test]
    fn focus_history_remembers_each_pane_once_and_is_bounded() {
        let mut v = View::default();
        for p in ["a", "b", "a", "c"] {
            v.focus("t", p);
        }
        assert_eq!(v.tabs["t"].focused.as_deref(), Some("c"));
        assert_eq!(v.tabs["t"].before, ["b", "a"]);
        for i in 0..40 {
            v.focus("t", &format!("p{i}"));
        }
        assert_eq!(v.tabs["t"].before.len(), FOCUS_HISTORY);
    }

    #[test]
    fn focusing_in_a_zoomed_tab_moves_the_zoom() {
        let mut v = View::default();
        v.tabs.insert(
            "t".into(),
            TabView {
                focused: Some("a".into()),
                zoomed: Some("a".into()),
                ..Default::default()
            },
        );
        v.focus("t", "b");
        assert_eq!(v.tabs["t"].zoomed.as_deref(), Some("b"));
    }

    #[test]
    fn recent_spaces_are_most_recent_first_once_each_and_bounded() {
        let mut v = View::default();
        for i in 0..25 {
            v.remember_closed(&format!("s{i}"), "/f");
        }
        v.remember_closed("s10", "/g");
        assert_eq!(v.recent.len(), RECENT_SPACES);
        assert_eq!(
            v.recent[0],
            Recent {
                name: "s10".into(),
                folder: "/g".into()
            }
        );
        assert_eq!(v.recent.iter().filter(|r| r.name == "s10").count(), 1);
    }

    #[test]
    fn the_saved_view_reads_back_without_the_jump_list() {
        let mut v = View {
            active: Some("sp1".into()),
            ..Default::default()
        };
        v.spaces.insert("sp1".into(), "tb1".into());
        v.focus("tb1", "p1");
        v.settle("tb2", 7);
        v.remember_closed("old", "/old");
        v.seen.insert(
            "t1".into(),
            SeenRecord {
                word: Some(StatusState::Done),
                seen: false,
            },
        );
        v.reviewed = Some("devbox".into());
        v.machine_spaces
            .insert("devbox".into(), "devbox/sp8".into());
        v.jumps.shown(Some("tb1"), 0.0);
        let back = View::from_json(&v.to_json()).unwrap();
        assert_eq!(back.active, v.active);
        assert_eq!(back.spaces, v.spaces);
        assert_eq!(back.tabs, v.tabs);
        assert_eq!(back.recent, v.recent);
        assert_eq!(back.seen, v.seen);
        assert_eq!(back.reviewed, v.reviewed);
        assert_eq!(back.machine_spaces, v.machine_spaces);
        assert_eq!(back.jumps, JumpList::default());
    }

    #[test]
    fn a_saved_view_with_unknown_or_missing_fields_still_reads() {
        let v = View::from_json(r#"{"active":"sp1","future":{"x":1}}"#).unwrap();
        assert_eq!(v.active.as_deref(), Some("sp1"));
        assert!(v.tabs.is_empty());
        let v = View::from_json("{}").unwrap();
        assert_eq!(v, View::default());
        assert!(View::from_json("[").is_err());
    }
}
