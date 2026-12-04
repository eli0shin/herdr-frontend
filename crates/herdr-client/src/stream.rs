use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, TryRecvError};
use std::time::Duration;

use herdr_proto::methods::AttachResult;
use herdr_proto::{
    CloseReason, Display, EventLines, Frame, Kind, Notification, StreamCaps, Terminal,
};

use crate::connection::Inner;

#[derive(Clone, Debug, PartialEq)]
pub enum StreamItem {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
    Closed(CloseReason),
    Lost,
}

impl StreamItem {
    pub(crate) fn len(&self) -> usize {
        match self {
            StreamItem::Data(bytes) => bytes.len(),
            _ => 0,
        }
    }

    pub fn is_end(&self) -> bool {
        matches!(self, StreamItem::Closed(_) | StreamItem::Lost)
    }
}

struct Items {
    rx: mpsc::Receiver<StreamItem>,
    ended: bool,
}

impl Items {
    fn seen(&mut self, item: StreamItem) -> StreamItem {
        if item.is_end() {
            self.ended = true;
        }
        item
    }

    fn try_recv(&mut self) -> Option<StreamItem> {
        if self.ended {
            return None;
        }
        match self.rx.try_recv() {
            Ok(item) => Some(self.seen(item)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(self.seen(StreamItem::Lost)),
        }
    }

    fn recv_timeout(&mut self, timeout: Duration) -> Option<StreamItem> {
        if self.ended {
            return None;
        }
        match self.rx.recv_timeout(timeout) {
            Ok(item) => Some(self.seen(item)),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(self.seen(StreamItem::Lost)),
        }
    }
}

#[derive(Clone)]
pub struct StreamControl {
    inner: Arc<Inner>,
    channel: u32,
    caps: StreamCaps,
}

impl StreamControl {
    pub fn channel(&self) -> u32 {
        self.channel
    }

    pub fn caps(&self) -> StreamCaps {
        self.caps
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }

    pub fn input(&self, bytes: &[u8]) {
        self.inner.send_split(self.channel, Kind::Data, bytes);
    }

    pub fn automatic(&self, bytes: &[u8]) {
        let kind = if self.caps.automatic_input {
            Kind::AutomaticInput
        } else {
            Kind::Data
        };
        self.inner.send_split(self.channel, kind, bytes);
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.inner.send(Frame::resize(self.channel, cols, rows));
    }

    pub fn focus(&self, gained: bool) {
        self.inner.send(Frame::focus(self.channel, gained));
    }

    pub fn facts(&self, display: &Display) {
        self.inner.send(Frame::facts(self.channel, display));
    }

    pub fn credit(&self, bytes: usize) {
        credit(&self.inner, self.channel, bytes);
    }
}

fn credit(inner: &Inner, channel: u32, mut bytes: usize) {
    while bytes > 0 {
        let n = bytes.min(u32::MAX as usize);
        inner.send(Frame::credit(channel, n as u32));
        bytes -= n;
    }
}

pub struct AttachStream {
    control: StreamControl,
    terminal: Terminal,
    items: Items,
}

impl AttachStream {
    pub(crate) fn new(
        inner: Arc<Inner>,
        result: AttachResult,
        caps: StreamCaps,
        rx: mpsc::Receiver<StreamItem>,
    ) -> Self {
        AttachStream {
            control: StreamControl {
                inner,
                channel: result.channel,
                caps,
            },
            terminal: result.terminal,
            items: Items { rx, ended: false },
        }
    }

    pub fn channel(&self) -> u32 {
        self.control.channel
    }

    pub fn terminal(&self) -> &Terminal {
        &self.terminal
    }

    pub fn caps(&self) -> StreamCaps {
        self.control.caps
    }

    pub fn generation(&self) -> u64 {
        self.control.generation()
    }

    pub fn control(&self) -> StreamControl {
        self.control.clone()
    }

    pub fn try_recv(&mut self) -> Option<StreamItem> {
        self.items.try_recv()
    }

    pub fn recv_timeout(&mut self, timeout: Duration) -> Option<StreamItem> {
        self.items.recv_timeout(timeout)
    }

    pub fn is_ended(&self) -> bool {
        self.items.ended
    }

    pub fn input(&self, bytes: &[u8]) {
        self.control.input(bytes);
    }

    pub fn automatic(&self, bytes: &[u8]) {
        self.control.automatic(bytes);
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        self.control.resize(cols, rows);
    }

    pub fn focus(&self, gained: bool) {
        self.control.focus(gained);
    }

    pub fn facts(&self, display: &Display) {
        self.control.facts(display);
    }

    pub fn credit(&self, bytes: usize) {
        self.control.credit(bytes);
    }

    pub fn close(self) {}
}

impl Drop for AttachStream {
    fn drop(&mut self) {
        if !self.items.ended {
            self.control.inner.detach(self.control.channel);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EventItem {
    Notification(Notification),
    Malformed(String),
    Closed(CloseReason),
    Lost,
}

pub struct EventStream {
    inner: Arc<Inner>,
    channel: u32,
    items: Items,
    lines: EventLines,
    end: Option<EventItem>,
}

impl EventStream {
    pub(crate) fn new(inner: Arc<Inner>, channel: u32, rx: mpsc::Receiver<StreamItem>) -> Self {
        EventStream {
            inner,
            channel,
            items: Items { rx, ended: false },
            lines: EventLines::new(),
            end: None,
        }
    }

    pub fn channel(&self) -> u32 {
        self.channel
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }

    pub fn try_next(&mut self) -> Option<EventItem> {
        self.next_with(|items| items.try_recv())
    }

    pub fn next_timeout(&mut self, timeout: Duration) -> Option<EventItem> {
        self.next_with(|items| items.recv_timeout(timeout))
    }

    fn next_with(
        &mut self,
        mut recv: impl FnMut(&mut Items) -> Option<StreamItem>,
    ) -> Option<EventItem> {
        loop {
            if let Some(next) = self.lines.next_notification() {
                return Some(match next {
                    Ok(notification) => EventItem::Notification(notification),
                    Err(e) => EventItem::Malformed(e.to_string()),
                });
            }
            if let Some(end) = self.end.take() {
                return Some(end);
            }
            match recv(&mut self.items)? {
                StreamItem::Data(bytes) => {
                    self.lines.push(&bytes);
                    credit(&self.inner, self.channel, bytes.len());
                }
                StreamItem::Resize { .. } => {}
                StreamItem::Closed(reason) => self.end = Some(EventItem::Closed(reason)),
                StreamItem::Lost => self.end = Some(EventItem::Lost),
            }
        }
    }
}

impl Drop for EventStream {
    fn drop(&mut self) {
        if !self.items.ended {
            self.inner.detach(self.channel);
        }
    }
}
