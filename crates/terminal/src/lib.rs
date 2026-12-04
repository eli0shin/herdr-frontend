pub mod face;
pub mod latency;
pub mod links;
pub mod metrics;
pub mod size;

mod input;
mod snapshot;
mod vt;

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub use face::{DesiredSize, Engine, FaceError};
pub use metrics::{FaceMetrics, Metrics, Modifier, Modifiers};
pub use size::{CellSize, GridSize, Padding, PaddingBalance, ScreenSize, Size, SizeReport};

pub use input::{
    Focus, Key, KeyAction, KeyEvent, Mods, MouseAction, MouseButton, MouseEvent, OptionAsAlt,
    PasteRejected, SelectAction, SelectEvent, encode_focus,
};
pub use snapshot::{
    ActiveScreen, Cell, CellFlags, Colors, CopyView, Cursor, CursorStyle, Dirty, Found, Grapheme,
    Image, ImageLayer, ImageRect, Match, Modes, Placement, Rgb, Row, RowId, Scrollbar, Snapshot,
    Span, Underline, Width,
};
pub use vt::{
    AUTOSCROLL_EVERY, ClipboardLocation, ColorScheme, Config, Event, IMAGE_STORAGE_LIMIT, Link,
    ON_ROW, OVERSCAN, Progress, Scroll, Scrollback, Theme, Vt,
};

pub type Waker = Arc<dyn Fn() + Send + Sync>;

pub const ANSWER_WITHIN: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    Reply(Vec<u8>),
    Input(Vec<u8>),
    Selection(String),
    Link(Link),
    NoLink,
    Yanked(String),
    Event(Event),
}

const BATCH_BYTES: usize = 1 << 20;

pub type Parsed = Box<dyn FnOnce() + Send>;

enum Request {
    Write(Vec<u8>, Option<Parsed>),
    Resize {
        cols: u16,
        rows: u16,
        cell_width: u32,
        cell_height: u32,
    },
    ReportSize,
    Scroll(Scroll),
    ScrollRows {
        rows: f32,
        seq: u64,
    },
    Scrollback(Scrollback),
    Theme(Theme),
    Reset,
    Key(KeyEvent),
    Mouse(MouseEvent),
    Paste {
        text: String,
        allow_unsafe: bool,
    },
    Input(Vec<u8>),
    Select(SelectEvent),
    ClearSelection,
    SelectAll,
    Copy(Option<KeyEvent>),
    Find(String),
    FindNext {
        back: bool,
    },
    Hover(Option<(f32, f32)>, Option<String>),
    OpenLink {
        x: f32,
        y: f32,
    },
    ClickLink {
        x: f32,
        y: f32,
        takes: fn(&Link) -> bool,
        repeat: bool,
        otherwise: Vec<MouseEvent>,
    },
    CopyStart,
    CopyRun(copy_mode::Command),
    CopyEnd,
    Publish,
    Handled(Sender<()>),
    SnapshotNow(Sender<Snapshot>),
    Stop,
}

#[derive(Default)]
struct Handoff {
    snapshot: Option<Snapshot>,
    waiting: bool,
    awaiting: Option<Instant>,
    marked: u64,
    answer: bool,
    ui_waiting: bool,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct Terminal {
    id: u64,
    requests: Sender<Request>,
    pending: Arc<AtomicUsize>,
    stopping: Arc<AtomicBool>,
    handoff: Arc<Mutex<Handoff>>,
    published: Arc<Condvar>,
    waited: AtomicU64,
    answer_within: Duration,
    output: Receiver<Output>,
    worker: Option<JoinHandle<()>>,
    scrolls: AtomicU64,
}

impl Terminal {
    pub fn spawn(config: Config, waker: Waker) -> Terminal {
        Terminal::spawn_urgent(config, waker.clone(), waker)
    }

    pub fn spawn_urgent(config: Config, waker: Waker, urgent: Waker) -> Terminal {
        let (requests, inbox) = mpsc::channel();
        let (outbox, output) = mpsc::channel();
        let handoff = Arc::new(Mutex::new(Handoff::default()));
        let shared = handoff.clone();
        let published = Arc::new(Condvar::new());
        let worker_published = published.clone();
        let pending = Arc::new(AtomicUsize::new(0));
        let stopping = Arc::new(AtomicBool::new(false));
        let (worker_pending, worker_stopping) = (pending.clone(), stopping.clone());
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let answer_within = config.answer_within;
        let worker = thread::Builder::new()
            .name("terminal".into())
            .spawn(move || {
                Worker {
                    id,
                    vt: Vt::new(&config),
                    inbox,
                    outbox,
                    handoff: shared,
                    published: worker_published,
                    waker,
                    urgent,
                    answer_within,
                    answering: None,
                    changed: true,
                    unshown: 0,
                    pending: worker_pending,
                    stopping: worker_stopping,
                }
                .run()
            })
            .expect("spawn the terminal worker");
        Terminal {
            id,
            requests,
            pending,
            stopping,
            handoff,
            published,
            waited: AtomicU64::new(0),
            answer_within,
            output,
            worker: Some(worker),
            scrolls: AtomicU64::new(0),
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        self.writer().write(bytes);
    }

    pub fn writer(&self) -> Writer {
        Writer {
            id: self.id,
            requests: self.requests.clone(),
            pending: self.pending.clone(),
            handoff: self.handoff.clone(),
        }
    }

    pub fn pending_bytes(&self) -> usize {
        self.pending.load(Ordering::Acquire)
    }

    pub fn resize(&self, cols: u16, rows: u16, cell_width: u32, cell_height: u32) {
        self.send(Request::Resize {
            cols,
            rows,
            cell_width,
            cell_height,
        });
    }

    pub fn report_size(&self) {
        self.send(Request::ReportSize);
    }

    pub fn scroll(&self, scroll: Scroll) {
        self.send(Request::Scroll(scroll));
    }

    pub fn scroll_rows(&self, rows: f32) -> u64 {
        let seq = self.scrolls.fetch_add(1, Ordering::Relaxed) + 1;
        self.send(Request::ScrollRows { rows, seq });
        seq
    }

    pub fn set_scrollback(&self, limits: Scrollback) {
        self.send(Request::Scrollback(limits));
    }

    pub fn set_theme(&self, theme: Theme) {
        self.send(Request::Theme(theme));
    }

    pub fn reset(&self) {
        self.send(Request::Reset);
    }

    pub fn key(&self, event: KeyEvent) {
        self.send(Request::Key(event));
    }

    pub fn mouse(&self, event: MouseEvent) {
        self.send(Request::Mouse(event));
    }

    pub fn paste(&self, text: impl Into<String>, allow_unsafe: bool) {
        self.send(Request::Paste {
            text: text.into(),
            allow_unsafe,
        });
    }

    pub fn input(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.send(Request::Input(bytes));
        }
    }

    pub fn select(&self, event: SelectEvent) {
        self.send(Request::Select(event));
    }

    pub fn clear_selection(&self) {
        self.send(Request::ClearSelection);
    }

    pub fn select_all(&self) {
        self.send(Request::SelectAll);
    }

    pub fn find(&self, needle: impl Into<String>) {
        self.send(Request::Find(needle.into()));
    }

    pub fn find_next(&self, back: bool) {
        self.send(Request::FindNext { back });
    }

    pub fn hover(&self, at: Option<(f32, f32)>, address: Option<String>) {
        self.send(Request::Hover(at, address));
    }

    pub fn open_link(&self, x: f32, y: f32) {
        self.send(Request::OpenLink { x, y });
    }

    pub fn click_link(
        &self,
        x: f32,
        y: f32,
        takes: fn(&Link) -> bool,
        repeat: bool,
        otherwise: Vec<MouseEvent>,
    ) {
        self.send(Request::ClickLink {
            x,
            y,
            takes,
            repeat,
            otherwise,
        });
    }

    pub fn copy(&self, or_key: Option<KeyEvent>) {
        self.send(Request::Copy(or_key));
    }

    pub fn copy_mode_start(&self) {
        self.send(Request::CopyStart);
    }

    pub fn copy_mode(&self, command: copy_mode::Command) {
        self.send(Request::CopyRun(command));
    }

    pub fn copy_mode_end(&self) {
        self.send(Request::CopyEnd);
    }

    pub fn take_snapshot(&self) -> Option<Snapshot> {
        let mut handoff = self.handoff.lock().expect("handoff lock");
        let snapshot = handoff.snapshot.take();
        handoff.answer = false;
        if snapshot.is_some() && std::mem::take(&mut handoff.waiting) {
            drop(handoff);
            self.send(Request::Publish);
        }
        if snapshot.is_some() {
            latency::mark(latency::Stage::Taken, self.id);
            latency::taken();
        }
        snapshot
    }

    pub fn snapshot_now(&self, timeout: Duration) -> Option<Snapshot> {
        let (tx, rx) = mpsc::channel();
        self.send(Request::SnapshotNow(tx));
        rx.recv_timeout(timeout).ok()
    }

    pub fn handled(&self, timeout: Duration) -> bool {
        let (tx, rx) = mpsc::channel();
        self.send(Request::Handled(tx));
        rx.recv_timeout(timeout).is_ok()
    }

    pub fn await_answer(&self, timeout: Duration) -> bool {
        let mut handoff = self.handoff.lock().expect("handoff lock");
        if self.waited.swap(handoff.marked, Ordering::Relaxed) == handoff.marked {
            return handoff.answer;
        }
        handoff.ui_waiting = true;
        let within = self.answer_within;
        let (mut handoff, _) = self
            .published
            .wait_timeout_while(handoff, timeout, |h| {
                let awaiting = h.awaiting.is_some_and(|t| t.elapsed() <= within);
                awaiting && h.snapshot.is_none()
            })
            .expect("handoff lock");
        handoff.ui_waiting = false;
        handoff.answer
    }

    pub fn output(&self) -> &Receiver<Output> {
        &self.output
    }

    fn send(&self, request: Request) {
        let _ = self.requests.send(request);
    }
}

#[derive(Clone)]
pub struct Writer {
    id: u64,
    requests: Sender<Request>,
    pending: Arc<AtomicUsize>,
    handoff: Arc<Mutex<Handoff>>,
}

impl Writer {
    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let bytes = bytes.into();
        if !bytes.is_empty() {
            self.send(bytes, None);
        }
    }

    pub fn write_then(&self, bytes: impl Into<Vec<u8>>, parsed: Parsed) {
        self.send(bytes.into(), Some(parsed));
    }

    fn send(&self, bytes: Vec<u8>, parsed: Option<Parsed>) {
        let n = bytes.len();
        if n > 0 {
            latency::mark(latency::Stage::Echo, self.id);
        }
        self.pending.fetch_add(n, Ordering::AcqRel);
        if self.requests.send(Request::Write(bytes, parsed)).is_err() {
            self.pending.fetch_sub(n, Ordering::AcqRel);
        }
    }

    pub fn reset(&self) {
        let _ = self.requests.send(Request::Reset);
    }

    pub fn ui_awaits_answer(&self) -> bool {
        self.handoff.lock().expect("handoff lock").ui_waiting
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        self.send(Request::Stop);
        let (closed, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.requests, closed));
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Worker {
    id: u64,
    vt: Vt,
    inbox: Receiver<Request>,
    outbox: Sender<Output>,
    handoff: Arc<Mutex<Handoff>>,
    published: Arc<Condvar>,
    waker: Waker,
    urgent: Waker,
    answer_within: Duration,
    answering: Option<Answering>,
    changed: bool,
    unshown: usize,
    pending: Arc<AtomicUsize>,
    stopping: Arc<AtomicBool>,
}

impl Worker {
    fn run(mut self) {
        self.publish();
        loop {
            let deadline = [
                self.vt.hold_deadline(),
                self.vt.autoscroll_deadline(),
                self.vt.animation_deadline().filter(|_| !self.changed),
            ]
            .into_iter()
            .flatten()
            .min();
            let first = match deadline {
                Some(deadline) => {
                    match self
                        .inbox
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    {
                        Ok(request) => Some(request),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                None => match self.inbox.recv() {
                    Ok(request) => Some(request),
                    Err(_) => return,
                },
            };
            let mut parsed = 0;
            let mut next = first;
            while let Some(request) = next {
                if self.stopping.load(Ordering::Acquire) {
                    return;
                }
                match &request {
                    Request::Write(bytes, _) => parsed += bytes.len(),
                    Request::Stop => return,
                    _ => {}
                }
                self.handle(request);
                next = if parsed < BATCH_BYTES {
                    self.inbox.try_recv().ok()
                } else {
                    None
                };
            }
            if self.vt.expire_hold(Instant::now()) {
                self.changed = true;
            }
            if self.vt.autoscroll(Instant::now()) {
                self.changed = true;
            }
            if self
                .vt
                .animation_deadline()
                .is_some_and(|due| due <= Instant::now())
            {
                self.changed = true;
            }
            self.flush();
            self.publish();
        }
    }

    fn handle(&mut self, request: Request) {
        let changed = match request {
            Request::Write(bytes, parsed) => {
                self.vt.write(&bytes);
                if !bytes.is_empty() {
                    latency::mark(latency::Stage::Parsed, self.id);
                    self.answered();
                }
                self.unshown += bytes.len();
                self.pending.fetch_sub(bytes.len(), Ordering::AcqRel);
                if let Some(parsed) = parsed {
                    parsed();
                }
                !bytes.is_empty()
            }
            Request::Resize {
                cols,
                rows,
                cell_width,
                cell_height,
            } => {
                self.vt.resize(cols, rows, cell_width, cell_height);
                true
            }
            Request::ReportSize => {
                self.vt.report_size();
                false
            }
            Request::Scroll(scroll) => {
                self.vt.scroll(scroll);
                true
            }
            Request::ScrollRows { rows, seq } => {
                self.vt.scroll_rows(rows, seq);
                true
            }
            Request::Scrollback(limits) => {
                self.vt.set_scrollback(limits);
                true
            }
            Request::Theme(theme) => {
                self.vt.set_theme(&theme);
                true
            }
            Request::Reset => {
                self.vt.reset();
                true
            }
            Request::Key(event) => {
                self.flush();
                let bytes = self.vt.encode_key(&event);
                let typed = !bytes.is_empty() && event.action != KeyAction::Release;
                if typed {
                    self.await_answer();
                }
                self.input(bytes);
                typed && self.typed_answers()
            }
            Request::Mouse(event) => {
                self.mouse(&event);
                false
            }
            Request::Paste { text, allow_unsafe } => {
                self.flush();
                match self.vt.paste(&text, allow_unsafe) {
                    Ok(bytes) if !bytes.is_empty() => {
                        self.input(bytes);
                        self.typed()
                    }
                    Ok(_) => false,
                    Err(rejected) => {
                        self.out(Output::Event(Event::PasteRejected(rejected)));
                        false
                    }
                }
            }
            Request::Input(bytes) => {
                self.flush();
                self.await_answer();
                self.input(bytes);
                self.typed_answers()
            }
            Request::Select(event) => {
                self.vt.select(&event, Instant::now());
                true
            }
            Request::ClearSelection => {
                let had = self.vt.has_selection();
                self.vt.clear_selection();
                had
            }
            Request::SelectAll => {
                self.vt.select_all();
                true
            }
            Request::Find(needle) => {
                let was = self.vt.finding().map(str::to_owned);
                self.vt.find(&needle);
                was.as_deref() != self.vt.finding()
            }
            Request::FindNext { back } => {
                self.vt.find_next(back);
                true
            }
            Request::Hover(at, address) => self.vt.hover(at, address),
            Request::OpenLink { x, y } => {
                if let Some(link) = self.vt.link_at(x, y) {
                    self.out(Output::Link(link));
                }
                false
            }
            Request::ClickLink {
                x,
                y,
                takes,
                repeat,
                otherwise,
            } => match self.vt.link_at(x, y).filter(takes) {
                Some(_) if repeat => false,
                Some(link) => {
                    self.out(Output::Link(link));
                    false
                }
                None => {
                    self.out(Output::NoLink);
                    let had = !otherwise.is_empty() && self.vt.has_selection();
                    if had {
                        self.vt.clear_selection();
                    }
                    for event in &otherwise {
                        self.mouse(event);
                    }
                    had
                }
            },
            Request::Copy(or_key) => {
                self.flush();
                match (self.vt.selection_text(), or_key) {
                    (Some(text), _) => self.out(Output::Selection(text)),
                    (None, Some(key)) => {
                        let bytes = self.vt.encode_key(&key);
                        self.input(bytes);
                    }
                    (None, None) => {}
                }
                false
            }
            Request::CopyStart => {
                self.vt.copy_start();
                true
            }
            Request::CopyRun(command) => {
                if let Some(text) = self.vt.copy_run(&command) {
                    self.out(Output::Yanked(text));
                }
                true
            }
            Request::CopyEnd => {
                let was = self.vt.copying();
                self.vt.copy_end();
                was
            }
            Request::Handled(reply) => {
                let _ = reply.send(());
                false
            }
            Request::Publish | Request::Stop => false,
            Request::SnapshotNow(reply) => {
                self.flush();
                {
                    let mut handoff = self.handoff.lock().expect("handoff lock");
                    handoff.snapshot = None;
                    handoff.waiting = false;
                    handoff.answer = false;
                }
                self.changed = false;
                let _ = reply.send(self.vt.snapshot());
                return;
            }
        };
        self.changed |= changed;
        self.flush();
    }

    fn flush(&mut self) {
        let replies = self.vt.take_replies();
        let events = self.vt.take_events();
        if !replies.is_empty() {
            self.out(Output::Reply(replies));
        }
        for event in events {
            self.out(Output::Event(event));
        }
    }

    fn mouse(&mut self, event: &MouseEvent) {
        self.flush();
        let bytes = self.vt.encode_mouse(event);
        let wheel = matches!(
            event.button,
            Some(
                MouseButton::WheelUp
                    | MouseButton::WheelDown
                    | MouseButton::WheelLeft
                    | MouseButton::WheelRight
            )
        );
        if !bytes.is_empty() && event.action != MouseAction::Motion && !wheel {
            self.await_answer();
        }
        self.input(bytes);
    }

    fn input(&mut self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            latency::mark(latency::Stage::Encoded, self.id);
            self.out(Output::Input(bytes));
        }
    }

    fn await_answer(&mut self) {
        let now = Instant::now();
        self.answering = Some(Answering::since(now));
        let mut handoff = self.handoff.lock().expect("handoff lock");
        handoff.awaiting = Some(now);
        handoff.marked += 1;
    }

    fn typed_answers(&mut self) -> bool {
        let changed = self.typed();
        if changed {
            self.answered();
        }
        changed
    }

    fn answered(&mut self) {
        if let Some(answering) = &mut self.answering {
            answering.answered = true;
        }
    }

    fn urgent(&mut self, now: Instant) -> bool {
        let Some(answering) = self.answering else {
            return false;
        };
        let in_time = now.saturating_duration_since(answering.since) <= self.answer_within;
        if !in_time || answering.answered {
            self.answering = None;
        }
        in_time && answering.answered
    }

    fn typed(&mut self) -> bool {
        let nudged = self.vt.drop_nudge();
        let selected = self.vt.has_selection();
        if selected {
            self.vt.clear_selection();
        }
        let scrolled = !self.vt.at_bottom();
        if scrolled {
            self.vt.scroll(Scroll::Bottom);
        }
        selected || scrolled || nudged
    }

    fn out(&mut self, output: Output) {
        let _ = self.outbox.send(output);
        (self.waker)();
    }

    fn publish(&mut self) {
        if !self.changed || !self.vt.can_show() {
            return;
        }
        {
            let mut handoff = self.handoff.lock().expect("handoff lock");
            if handoff.snapshot.is_some() {
                handoff.waiting = true;
                return;
            }
        }
        let started = latency::enabled().then(Instant::now);
        let snapshot = self.vt.snapshot();
        self.changed = false;
        let urgent = self.urgent(Instant::now());
        let ui_waiting = {
            let mut handoff = self.handoff.lock().expect("handoff lock");
            handoff.snapshot = Some(snapshot);
            handoff.answer = urgent;
            handoff.awaiting = self.answering.map(|a| a.since);
            handoff.ui_waiting
        };
        latency::mark(latency::Stage::Published, self.id);
        if let Some(started) = started {
            latency::published(
                self.id,
                std::mem::take(&mut self.unshown),
                started.elapsed(),
            );
        }
        if ui_waiting {
            self.published.notify_all();
        } else if urgent {
            (self.urgent)();
        } else {
            (self.waker)();
        }
    }
}

#[derive(Clone, Copy)]
struct Answering {
    since: Instant,
    answered: bool,
}

impl Answering {
    fn since(since: Instant) -> Answering {
        Answering {
            since,
            answered: false,
        }
    }
}

impl Metrics {
    pub fn cell_size(&self) -> CellSize {
        CellSize {
            width: self.cell_width,
            height: self.cell_height,
        }
    }
}
