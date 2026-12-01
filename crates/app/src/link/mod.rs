//! How the app reaches herdr-core: a [`Link`] the UI thread drives without blocking, and drains
//! once a frame (`docs/research/rune.md` §8 "State and event flow").
//!
//! [`Live`] is the real core, through herdr-client's supervisor (connect, subscribe, reconnect),
//! its machine watcher, and calls answered through `Pending::try_take`. Attach streams are read
//! on one thread of their own, which writes a terminal's output straight into its terminal
//! worker; the worker returns the credit once it parsed the bytes. A hidden terminal's output
//! never wakes the UI, and a backlog never outgrows the core's credit window.
//!
//! [`Fake`] is an in-process core for headless scenes and tests: it answers document rounds
//! under compare-and-set and terminal calls, shows each terminal's recorded screen on attach,
//! and keeps every frame the app sent so a test can read them back.

mod fake;
mod live;
mod put;

pub use fake::{Fake, FakeCore, printed};
pub use live::Live;
pub use put::MAX_BYTES as PUT_MAX_BYTES;

use herdr_proto::methods::TerminalAttach;
use herdr_proto::{CloseReason, Display, ErrorKind, Hello, RpcError, StreamCaps, Terminal};
use herdr_shared::Round;
use model::machines::MachineCall;
use model::{Request, Token};

/// What the core said, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// A connection is up, to the core that said this `hello` (`None` from a fake core). Its
    /// snapshot follows as a resynced [`model::Event::Terminals`].
    Connected(Option<Box<Hello>>),
    /// The connection dropped; the supervisor reconnects.
    Lost(String),
    /// A connect attempt failed; the next one comes on its own.
    Unavailable(String),
    /// For the model: terminals, machines, document rounds and call replies.
    Event(model::Event),
    /// Kept terminals whose program came back: attach them again.
    Restarted(Vec<String>),
    /// The `size` events of one batch, in order: a terminal and its new `cols` × `rows`. The
    /// terminals' records, which [`News::Event`] updates, keep only the last.
    Sizes(Vec<(String, u16, u16)>),
    /// A [`Link::attach`] finished: the stream, or why it failed.
    Attached {
        address: String,
        result: Result<Attachment, String>,
    },
    /// An attach stream ended. `None`: the connection dropped under it.
    Ended {
        address: String,
        reason: Option<CloseReason>,
    },
    /// How far [`Link::put`]'s batch `id` has got: bytes sent of all its files'.
    Sending { id: u64, sent: u64, total: u64 },
    /// [`Link::put`]'s batch `id` is over: where its files landed beside the terminal, on its
    /// machine, in order, and the ones that couldn't be sent.
    Put {
        id: u64,
        address: String,
        paths: Vec<String>,
        failed: Vec<PutFailed>,
    },
    /// A [`Link::machine`] call answered.
    Machine {
        call: MachineCall,
        result: Result<(), RpcError>,
    },
}

/// A stream the core attached.
#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    /// The terminal's record at attach time.
    pub terminal: Box<Terminal>,
    /// What the stream may use: AUTOMATIC_INPUT only when its `hello` and its attach reply both
    /// said so (rule 9).
    pub caps: StreamCaps,
}

/// A frame for one terminal's attach stream (`herdr-core-protocol.md` §4 and rule 9).
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Human input, DATA: it takes the size.
    Input(Vec<u8>),
    /// The terminal engine's replies, AUTOMATIC_INPUT: not activity. Only on a stream whose
    /// [`Attachment::caps`] allow it.
    Automatic(Vec<u8>),
    /// The pane's grid: it takes the size.
    Resize {
        cols: u16,
        rows: u16,
    },
    Focus(bool),
    /// Colors and the cell size, for the program's queries.
    Facts(Display),
}

/// The app's way to the core. Every method returns at once; answers come back through
/// [`Link::poll`].
pub trait Link {
    /// Starts connecting. `wake` is called from other threads when there is news.
    fn start(&mut self, wake: rune::Waker);

    /// Moves what arrived since the last call into `news`.
    fn poll(&mut self, news: &mut Vec<News>);

    /// A call the model asked for; answered as [`model::Event::Reply`].
    fn call(&mut self, token: Token, request: Request);

    /// A document round; answered as [`model::Event::DocRead`] or [`model::Event::DocWritten`].
    fn doc(&mut self, machine: Option<String>, round: Round);

    /// Attaches a terminal. Its output goes into `writer` (after a reset of the screen when
    /// `fresh`, for a repaint that replaces what it shows); the answer is [`News::Attached`].
    fn attach(&mut self, params: TerminalAttach, writer: terminal::Writer, fresh: bool);

    /// Sends a frame on a terminal's stream; dropped while it isn't attached.
    fn send(&mut self, address: &str, out: Out);

    /// Detaches a terminal.
    fn detach(&mut self, address: &str);

    /// Sends files beside a terminal on its machine (`terminal.put`), off the UI thread, as
    /// batch `id`: [`News::Sending`] while it goes, then [`News::Put`].
    fn put(&mut self, id: u64, address: &str, uploads: Vec<Upload>);

    /// Adds, dials, renames or forgets a machine; the answer is [`News::Machine`], and the
    /// machine list is read again right after.
    fn machine(&mut self, call: MachineCall);

    /// The device's network changed: test the connection, replacing it if it can't carry on,
    /// and start a connect waiting out a backoff now (`SupervisorHandle::network_changed`).
    fn network_changed(&mut self) {}

    /// Lets the core go without waiting for it: a connect under way can take its whole timeout
    /// to give up (an SSH dial to a machine that sleeps), which the UI thread must never wait
    /// out (iOS ends an app that takes seconds to go to the background).
    fn close_in_background(self: Box<Self>) {
        drop(self);
    }
}

/// A file for [`Link::put`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upload {
    /// A local file, read off the UI thread.
    File(std::path::PathBuf),
    /// Bytes already in hand (a clipboard image), under this file name.
    Bytes {
        name: String,
        data: std::sync::Arc<[u8]>,
    },
}

impl Upload {
    /// The file name it lands under.
    pub fn name(&self) -> Option<String> {
        match self {
            Upload::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Upload::Bytes { name, .. } => Some(name.clone()),
        }
    }
}

/// A file [`Link::put`] couldn't send, and why, in a few words ("over 8 MB").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutFailed {
    pub name: String,
    pub why: String,
}

/// A link that never connects: what scenes and tests start with until they put a core in.
#[derive(Default)]
pub struct Offline;

impl Link for Offline {
    fn start(&mut self, _wake: rune::Waker) {}
    fn poll(&mut self, _news: &mut Vec<News>) {}
    fn call(&mut self, _token: Token, _request: Request) {}
    fn doc(&mut self, _machine: Option<String>, _round: Round) {}
    fn attach(&mut self, _params: TerminalAttach, _writer: terminal::Writer, _fresh: bool) {}
    fn send(&mut self, _address: &str, _out: Out) {}
    fn detach(&mut self, _address: &str) {}
    fn put(&mut self, _id: u64, _address: &str, _uploads: Vec<Upload>) {}
    fn machine(&mut self, _call: MachineCall) {}
}

/// An error that isn't the core's own, in the shape the model reads: the layout or call is
/// unavailable for now.
pub(crate) fn unavailable(message: impl Into<String>) -> RpcError {
    RpcError {
        code: -32000,
        message: message.into(),
        kind: ErrorKind::Unavailable,
        hint: None,
        data: Default::default(),
    }
}
