use std::collections::BTreeMap;

use herdr_proto::methods::TerminalLabel;
use herdr_shared::labels;

use crate::effect::{Effect, Effects, Request, Token};
use crate::links::is_url;
use crate::model::{Model, Pending};

#[derive(Clone, Debug, Default)]
pub(crate) struct Owner {
    pub(crate) id: String,
    pub(crate) claims: BTreeMap<String, Claim>,
    pub(crate) open_urls: BTreeMap<String, Option<String>>,
    pub(crate) away: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Claim {
    Pending(Token),
    Answered,
    Failed,
}

impl Model {
    pub fn set_window_id(&mut self, id: impl Into<String>) {
        self.owner.id = id.into();
    }

    pub fn window_id(&self) -> &str {
        &self.owner.id
    }

    pub fn set_away(&mut self, away: bool) {
        self.owner.away = away;
    }

    pub fn owned_elsewhere(&self, address: &str) -> bool {
        let id = self.owner.id.as_str();
        !id.is_empty()
            && !self.owner.claims.contains_key(address)
            && self
                .world
                .terminal(address)
                .is_some_and(|t| t.is_live() && labels::owner(&t.labels) != Some(id))
    }

    pub fn claim(&mut self, address: &str) -> Option<Effect> {
        if !self.owned_elsewhere(address) {
            return None;
        }
        let token = self.token();
        self.pending
            .insert(token, Pending::Owner(address.to_owned()));
        self.owner
            .claims
            .insert(address.to_owned(), Claim::Pending(token));
        Some(Effect::Call {
            token,
            request: Request::Label(TerminalLabel {
                terminal: address.to_owned(),
                labels: [(labels::OWNER.to_owned(), self.owner.id.clone())].into(),
                ..Default::default()
            }),
        })
    }

    pub(crate) fn claimed(&mut self, token: Token, address: &str, ok: bool) {
        if self.owner.claims.get(address) == Some(&Claim::Pending(token)) {
            let claim = if ok { Claim::Answered } else { Claim::Failed };
            self.owner.claims.insert(address.to_owned(), claim);
        }
    }

    pub(crate) fn owners_heard(&mut self, heard: &[String], resynced: bool) {
        self.owner.claims.retain(|address, claim| {
            matches!(claim, Claim::Pending(_)) || !(resynced || heard.contains(address))
        });
    }

    pub(crate) fn owners_lost(&mut self) {
        self.owner.claims.clear();
    }

    pub(crate) fn open_requests(&mut self, resynced: bool, fx: &mut Effects) {
        let world = &self.world;
        let (id, away) = (self.owner.id.as_str(), self.owner.away);
        let seen = &mut self.owner.open_urls;
        seen.retain(|a, _| world.is_live(a));
        for t in world.live() {
            let request = t
                .label(labels::OPEN_URL)
                .filter(|v| !v.is_empty())
                .map(str::to_owned);
            let Some(previous) = seen.insert(t.address.clone(), request.clone()) else {
                continue;
            };
            if resynced || request.is_none() || request == previous {
                continue;
            }
            if id.is_empty() || away || labels::owner(&t.labels) != Some(id) {
                continue;
            }
            let Some((nonce, url)) = labels::open_url(&t.labels) else {
                continue;
            };
            if !is_url(url) {
                continue;
            }
            fx.push(Effect::OpenFor {
                url: url.to_owned(),
                terminal: t.address.clone(),
                nonce: nonce.to_owned(),
            });
        }
    }

    pub fn link_opened(&mut self, terminal: &str, nonce: &str) -> Effect {
        Effect::Call {
            token: self.token(),
            request: Request::Label(TerminalLabel {
                terminal: terminal.to_owned(),
                labels: [(labels::OPENED.to_owned(), nonce.to_owned())].into(),
                ..Default::default()
            }),
        }
    }
}
