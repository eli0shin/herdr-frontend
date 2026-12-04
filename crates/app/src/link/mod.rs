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

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Connected(Option<Box<Hello>>),
    Lost(String),
    Unavailable(String),
    Event(model::Event),
    Restarted(Vec<String>),
    Sizes(Vec<(String, u16, u16)>),
    Attached {
        address: String,
        result: Result<Attachment, String>,
    },
    Ended {
        address: String,
        reason: Option<CloseReason>,
    },
    Sending {
        id: u64,
        sent: u64,
        total: u64,
    },
    Put {
        id: u64,
        address: String,
        paths: Vec<String>,
        failed: Vec<PutFailed>,
    },
    Machine {
        call: MachineCall,
        result: Result<(), RpcError>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Attachment {
    pub terminal: Box<Terminal>,
    pub caps: StreamCaps,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Input(Vec<u8>),
    Automatic(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Focus(bool),
    Facts(Display),
}

pub trait Link {
    fn start(&mut self, wake: rune::Waker);

    fn poll(&mut self, news: &mut Vec<News>);

    fn call(&mut self, token: Token, request: Request);

    fn doc(&mut self, machine: Option<String>, round: Round);

    fn attach(&mut self, params: TerminalAttach, writer: terminal::Writer, fresh: bool);

    fn send(&mut self, address: &str, out: Out);

    fn detach(&mut self, address: &str);

    fn put(&mut self, id: u64, address: &str, uploads: Vec<Upload>);

    fn machine(&mut self, call: MachineCall);

    fn network_changed(&mut self) {}

    fn close_in_background(self: Box<Self>) {
        drop(self);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upload {
    File(std::path::PathBuf),
    Bytes {
        name: String,
        data: std::sync::Arc<[u8]>,
    },
}

impl Upload {
    pub fn name(&self) -> Option<String> {
        match self {
            Upload::File(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned()),
            Upload::Bytes { name, .. } => Some(name.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PutFailed {
    pub name: String,
    pub why: String,
}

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

pub(crate) fn unavailable(message: impl Into<String>) -> RpcError {
    RpcError {
        code: -32000,
        message: message.into(),
        kind: ErrorKind::Unavailable,
        hint: None,
        data: Default::default(),
    }
}
