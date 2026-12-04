//! Which Horde window holds a terminal's size, and the links programs open on that window's
//! device (`docs/cli.md` "Opening a link where you are").
//!
//! - A window takes a terminal's size whenever it sends RESIZE, typing (DATA) or FOCUS(1) on the
//!   terminal's stream (`docs/interop.md`). Then, when [`labels::OWNER`] names another window or
//!   none, it labels the terminal with its own id ([`Model::claim`]). The app holds this window's
//!   typing for that terminal until the write answers ([`Model::claiming`]): `terminal.label`
//!   runs beside the stream's DATA in the core, and the label must lead the input that could make
//!   the program open something.
//! - `horde-open <url>` labels its terminal [`labels::OPEN_URL`] `<nonce> <url>`. The window the
//!   owner label names opens the URL on its device and, once the system took it, answers
//!   [`labels::OPENED`] `<nonce>` ([`Model::link_opened`]). No other window acts, nor one that first sees the request in a resync: that request is from
//!   before this window connected, and `horde-open` has given up on it.

use std::collections::BTreeMap;

use herdr_proto::methods::TerminalLabel;
use herdr_shared::labels;

use crate::effect::{Effect, Effects, Request, Token};
use crate::links::has_scheme;
use crate::model::{Model, Pending};

/// This window's side of [`labels::OWNER`] and [`labels::OPEN_URL`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Owner {
    /// This window's id: what it writes as [`labels::OWNER`]. Empty: it writes nothing and
    /// opens nothing (a model with no window, as in most tests).
    pub(crate) id: String,
    /// Terminals whose owner label this window wrote or is writing, until the core's next news
    /// of them: the label it reads may not show the write yet.
    pub(crate) claims: BTreeMap<String, Claim>,
    /// Each live terminal's last [`labels::OPEN_URL`], so a request is acted on once.
    pub(crate) open_urls: BTreeMap<String, Option<String>>,
    /// The app is away (the iOS app in the background): it opens nothing.
    pub(crate) away: bool,
}

/// An owner label write and where it stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Claim {
    /// Under way: the window holds its typing for the terminal.
    Pending(Token),
    /// The core wrote it.
    Answered,
    /// It failed: tried again after the core's next news of the terminal, so a write that
    /// keeps failing can't repeat on every key.
    Failed,
}

impl Model {
    /// Sets this window's id, which it writes as [`labels::OWNER`]: unique across devices and
    /// the same for the window's life.
    pub fn set_window_id(&mut self, id: impl Into<String>) {
        self.owner.id = id.into();
    }

    pub fn window_id(&self) -> &str {
        &self.owner.id
    }

    /// The app went away (the iOS app to the background, where it can't open a link) or came
    /// back. While it's away it answers no link request, even one its owner label names, so
    /// `horde-open` says that nothing opened it.
    pub fn set_away(&mut self, away: bool) {
        self.owner.away = away;
    }

    /// Whether `address`'s owner label names another window, or none, with no write of this
    /// window's to it under way or unheard: taking its size would write it.
    pub fn owned_elsewhere(&self, address: &str) -> bool {
        let id = self.owner.id.as_str();
        !id.is_empty()
            && !self.owner.claims.contains_key(address)
            && self
                .world
                .terminal(address)
                .is_some_and(|t| t.is_live() && labels::owner(&t.labels) != Some(id))
    }

    /// This window takes `address`'s size (RESIZE, DATA or FOCUS(1) is going out on its
    /// stream): the label write that names it the owner, when [`Model::owned_elsewhere`]. The
    /// app holds its typing for `address` while [`Model::claiming`].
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

    /// Whether this window's owner label write to `address` is under way.
    pub fn claiming(&self, address: &str) -> bool {
        matches!(self.owner.claims.get(address), Some(Claim::Pending(_)))
    }

    /// The owner label write `token` to `address` answered.
    pub(crate) fn claimed(&mut self, token: Token, address: &str, ok: bool) {
        if self.owner.claims.get(address) == Some(&Claim::Pending(token)) {
            let claim = if ok { Claim::Answered } else { Claim::Failed };
            self.owner.claims.insert(address.to_owned(), claim);
        }
    }

    /// The core's news of `heard` (every terminal, when `resynced`): what they say about their
    /// owner is current from now on, but for writes still under way.
    pub(crate) fn owners_heard(&mut self, heard: &[String], resynced: bool) {
        self.owner.claims.retain(|address, claim| {
            matches!(claim, Claim::Pending(_)) || !(resynced || heard.contains(address))
        });
    }

    /// The connection dropped: no write under way will answer on it.
    pub(crate) fn owners_lost(&mut self) {
        self.owner.claims.clear();
    }

    /// A terminal's [`labels::OPEN_URL`] changed to a request, outside a resync, and its owner
    /// label names this window: the URL opens on this device ([`Effect::OpenFor`]), and the
    /// window answers once the system took it. A request this window can't open (no scheme, or
    /// a `file:` URI, which names a file on the terminal's machine) gets no answer, so
    /// `horde-open` says so.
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
            if !has_scheme(url)
                || url
                    .get(..5)
                    .is_some_and(|s| s.eq_ignore_ascii_case("file:"))
            {
                continue;
            }
            fx.push(Effect::OpenFor {
                url: url.to_owned(),
                terminal: t.address.clone(),
                nonce: nonce.to_owned(),
            });
        }
    }

    /// The system took the link [`Effect::OpenFor`] asked for: the answer to `horde-open`,
    /// [`labels::OPENED`] `<nonce>` on `terminal`.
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
