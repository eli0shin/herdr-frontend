// Portions of this file are ported from Herdr app (https://github.com/herdrdev/herdr-app at
// v0.1.18, 9a9ae13d998e6ed74c76e8eb13bdeb2e1420f50c), licensed under the Apache License 2.0
// (assets/programs/LICENSE-herdr-app.txt), and were modified for herdr-frontend. See
// THIRD-PARTY-NOTICES.md.

//! The app's state, and how core news, layout and input move it (`docs/research/rune.md` §8
//! "State and event flow").
//!
//! Each frame, [`State::pump`] runs the control socket's requests (`docs/cli.md`) and drains the
//! [`Link`] into [`Model::step`], and carries out the effects (calls and document rounds on the
//! link, focus, saving the view, answers to `do`). Then it keeps one
//! [`Viewer`] per terminal the shown tab draws, and applies the viewer policy of
//! `herdr-core-protocol.md` §4 ("Recommended viewer policy"):
//!
//! - Every terminal attaches `resumed: true`, so attaching takes no size: hidden panes never do,
//!   and a viewer that comes back after a dropped connection doesn't either.
//! - Every terminal drawn in the window while it is in front (the shown tab's panes, the peek)
//!   takes its pane's size: FACTS with the cell, then RESIZE with the pane's grid (§4 rule 4: the
//!   cell before the size, so a program woken by it asks for the new cell). Each change of its
//!   grid (a split, a close, a divider, the sidebar, the window, the zoom, the font) sends RESIZE
//!   again, at most every 25 ms per terminal and always the last one. One that stops being drawn
//!   in front (another tab, the window to the background) sends nothing more, and takes the size
//!   again when it is drawn in front again.
//! - The pane in use, the focused pane while the window is in front, also gets FOCUS(1), after
//!   its RESIZE, and FOCUS(0) when it stops being in use.
//! - A pane that becomes the pane in use re-asserts the size: RESIZE even at the grid told
//!   already, and the mode-2048 size report again when the program has that mode on, since such
//!   a program goes by the last report any viewer sent it (`docs/interop.md` "Two viewers and
//!   in-band size reports"). A program that turns that mode on in the pane in use gets the same
//!   re-assert a moment later, after every other viewer has answered the enable at its own grid
//!   ([`REASSERT_AFTER`]).
//! - A click in the pane in use takes the size back when the core holds it at another grid
//!   (Herdr app attached, refit or reattached it). Nothing else takes it back without real use
//!   or a change of the pane's grid.
//! - A terminal the window starts (`terminal.run`) starts at the grid its pane will hold, with
//!   the window's FACTS, never at the core's headless size.
//! - DATA from any other viewer (a paste into a window in the background) first reports the grid
//!   it should hold, so the core never applies a stale one.
//! - The engine's replies to queries go as AUTOMATIC_INPUT, which takes nothing, where the stream
//!   carries it; where it doesn't, only a terminal drawn in front answers, as DATA, and only
//!   while no other viewer has moved its grid.
//! - Each terminal is drawn at the core's grid (its record's `cols` × `rows`, which `size` events
//!   keep current), never the pane's: a pane bigger than it shows the background around it, a
//!   smaller one clips it. What the pane's height leaves under whole rows goes above the grid,
//!   so at the pane's size its bottom row is on the pane's bottom edge ([`State::place_grids`]).
//! - Except that a viewer whose frame makes the core apply a grid (RESIZE, or DATA after one)
//!   resizes its terminal to that grid as it sends it, as Ghostty resizes its terminal with the
//!   pty. The program redraws for the new grid as soon as the core applies it, and that output
//!   can arrive before the `size` event does, which comes on another channel: parsed at the old
//!   grid, it would tear the screen until the program next redraws. The event for a grid the
//!   viewer took is then its own; only another viewer's size moves the terminal.
//!
//! Viewers stay attached while their pane is in the layout, shown or not, so switching back is
//! instant and the program isn't sent to the headless size and back.
//!
//! Input goes to the terminals' workers, which encode it for the program's modes
//! (`docs/research/terminal-rendering.md` §3): keys with their physical key, consumed modifiers
//! and releases ([`keys`]), what an input method commits, mouse reports while the program tracks
//! the mouse and selections while it doesn't, the wheel, pastes and dropped files. Focus is never
//! encoded here: the FOCUS frames above are the core's to turn into `CSI I` and `CSI O`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ghostty_vt_sys::{GHOSTTY_KEY_C, GHOSTTY_KEY_V};
use herdr_proto::Display;
use herdr_proto::methods::{InitialSize, TerminalAttach, TerminalRun};
use model::agents::{self, Sort, Tracker};
use model::mode::PopupState;
use model::{
    Action, AppCommand, Effect, Event, Focus, Input, Level, Model, Pick, Popup, PopupAction,
    Request, TerminalAction, TerminalCommand, Toast, Token, View,
};
use rune::{
    ClipboardContent, Drag, Family, ImageCache, Ime, KeyEvent, Phase, PointerButton, PointerEvent,
    TextEdit, TextStyle, Tx, WheelEvent,
};
use serde_json::{Map, Value, json};
use terminal::{
    ActiveScreen, CellSize, GridSize, MouseAction, MouseButton, MouseEvent, OptionAsAlt, Output,
    Padding, PaddingBalance, ScreenSize, Scroll, SelectAction, SelectEvent, Size, Terminal, Theme,
    latency,
};

use crate::config::settings::{self, Settings, UI_FONT_SIZE};
use crate::config::theme::Chrome;
use crate::config::{Config, Sources, Stamp, Watcher as ConfigWatcher};
use crate::control::{self, Control, Probe};
use crate::e2e::{self, Tap};
use crate::home::{Home, SavedZoom, VIEW, ZOOM};
use crate::keyfile::{self, Loaded, Watcher};
use crate::keys::{KeyInfo, term_mods};
use crate::link::{Link, News, Offline, Out, Upload};
use crate::shared::{self, Shared};
use crate::toast::{self, Toasts};
use crate::update::{self, Updates};
use crate::view::terminal::TerminalPane;
use crate::view::terminal::centered::Centered;
use crate::view::terminal::font::{Face, Font};
use crate::view::terminal::look::Look;
use crate::view::top_bar::TopBar;
use crate::window::Keeper;
use crate::{chord, keys};

mod ios;
mod send;

/// Ghostty's and Herdr app's default terminal font size, 14 pt: the renderer's fixtures and the
/// Ghostty pixel diff draw at it ([`Settings::fixture`]).
pub const TERMINAL_POINTS: f32 = 14.0;

/// Lines of scrollback a terminal's first paint brings, as Herdr app asks.
pub const HISTORY: u64 = 2000;

/// Ghostty's resize coalescing: RESIZE goes at most this often while a pane changes size.
pub const RESIZE_EVERY: f64 = 0.025;

/// When the pane in use re-asserts its size after its program turns in-band size reports (mode
/// 2048) on, in seconds from the moment this window's terminal parsed the enable. Every viewer
/// gets the enable at about the same time and answers it with its own grid, and the program
/// goes by the last answer, so this window's has to come after the others'. Herdr app answers as
/// its UI thread takes in the output, within a frame or two; the second re-assert covers a
/// viewer slowed by a busy thread or a network (the Herdr iOS app).
pub const REASSERT_AFTER: [f64; 2] = [0.1, 1.0];

/// The gap between split panes, in points: Eli's layout's 1 px.
pub const SPLIT_GAP: f32 = 1.0;

/// How long a scene or test waits for a terminal to settle.
const SETTLE: Duration = Duration::from_secs(5);

/// How long an input handler waits for the terminal worker to encode a key or click it handed
/// over. Rune polls once more right after a handler, in the same frame: with the bytes there,
/// that poll sends them, instead of the next frame's a refresh later (`docs/latency.md`). An
/// idle worker answers in microseconds; this bounds the wait behind a flood of output.
const ENCODE_WAIT: Duration = Duration::from_millis(2);

/// The most a frame that sends keys, commits or clicks waits for the program's echoes, to draw
/// them (`Terminal::await_answer`), all its waits together. The core echoes in under a
/// millisecond on most keys; one that takes longer draws in a frame of its own, urgent
/// (`docs/latency.md`).
const ECHO_WAIT: Duration = Duration::from_millis(4);

/// The window points Rune gives a notched mouse wheel's step on macOS (its `LINE_POINTS`).
const WHEEL_NOTCH: f32 = 40.0;

/// Lines a notch scrolls: Ghostty's default wheel multiplier, which Herdr app keeps.
const LINES_PER_NOTCH: f32 = 3.0;

/// Where the core connection stands, as the window shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// No core to connect to: scenes and tests until they bring one.
    Offline,
    Connecting,
    Connected,
    /// The connection dropped or can't be made; the supervisor keeps trying.
    Down(String),
}

/// How a viewer's attach stream stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attach {
    /// Attach when connected. `fresh`: the screen is replaced by the repaint.
    Want {
        fresh: bool,
    },
    Attaching,
    Attached,
    /// The core ended the stream: the program is gone, or lost until it restarts.
    Ended,
    /// The attach failed; tried again on the next connection or restart.
    Failed,
}

/// One terminal as this window shows it: its worker, the pane drawing its snapshots, and what
/// its stream told the core.
pub struct Viewer {
    pub address: String,
    pub terminal: Terminal,
    /// The pane drawing it, from its first snapshot on.
    pub pane: Option<TerminalPane>,
    /// The pane's key and whether it shows focus.
    key: String,
    focused: bool,
    pub attach: Attach,
    /// The local terminal's grid and cell, in cells and device pixels.
    vt: (u16, u16, u32, u32),
    /// The core's grid as this window last saw it (the terminal's record).
    core: (u16, u16),
    /// Grids this viewer made the core apply (RESIZE, or DATA after one) whose `size` events
    /// haven't come in yet, oldest first. Its terminal went to each the moment it was sent.
    taken: Vec<(u16, u16)>,
    /// The core's `size` events for this terminal since the last frame, in order.
    heard: Vec<(u16, u16)>,
    /// The FACTS, RESIZE and FOCUS this viewer last sent.
    told_facts: Option<Display>,
    told_grid: Option<GridSize>,
    /// It's drawn in the window in front, so it holds its pane's grid ([`State::fit`]).
    sized: bool,
    /// When it last sent RESIZE (app clock).
    resized_at: f64,
    /// When it re-asserts its size (app clock), soonest first: its program turned in-band size
    /// reports on while it was the pane in use ([`REASSERT_AFTER`]).
    reasserts: Vec<f64>,
    /// The core's grid changed away from `told_grid` since it was told: another viewer took the
    /// size.
    moved: bool,
    focus_sent: bool,
    /// Its stream carries the engine's replies as AUTOMATIC_INPUT (rule 9).
    automatic_input: bool,
    /// What the input method is composing in this terminal.
    pub preedit: Option<String>,
    /// The find bar: open or not, and its query, which stays while it's closed.
    pub find: Option<FindBar>,
    /// Trackpad travel not yet a whole line, in points, while the wheel goes to the program.
    wheel: f32,
    /// Smooth scrolls sent to the worker that the shown snapshot doesn't show yet: each
    /// request's number and its rows, up for positive ([`Terminal::scroll_rows`]).
    scrolls: VecDeque<(u64, f32)>,
    /// Cmd is held over the grid, so the link under the pointer is underlined.
    hovering_link: bool,
    /// Pastes made while its stream was down (a file that landed while the iOS app was away,
    /// its pane detached) whose input the worker hasn't encoded yet ([`State::paste_when_attached`]).
    pastes_due: usize,
    /// Those pastes' input, as encoded: sent once the stream is up again, in order.
    held: Vec<Vec<u8>>,
    /// Input held while this window labels the terminal its owner (`herdr.owner`): sent, in
    /// order, once that write answers ([`State::own`]).
    owner_held: Vec<Vec<u8>>,
}

/// A terminal's find bar (`cmd-f`): its field's text is the query.
#[derive(Default)]
pub struct FindBar {
    pub open: bool,
    pub edit: TextEdit,
}

impl Viewer {
    fn show(&mut self, snapshot: terminal::Snapshot) {
        let scrolled = snapshot.scrolled;
        self.scrolls.retain(|&(seq, _)| seq > scrolled);
        match &mut self.pane {
            Some(pane) => pane.show(snapshot),
            None => {
                let mut pane = TerminalPane::new(self.key.clone(), snapshot);
                pane.terminal = self.terminal.id();
                pane.focused = self.focused;
                pane.preedit = self.preedit.clone();
                self.pane = Some(pane);
            }
        }
        self.ahead();
    }

    /// Scrolls the scrollback smoothly by `rows`, up for positive: the worker moves the
    /// viewport, and the pane draws the move at once, before the worker's snapshot shows it.
    fn scroll_rows(&mut self, rows: f32) {
        let seq = self.terminal.scroll_rows(rows);
        self.scrolls.push_back((seq, rows));
        self.ahead();
    }

    /// Tells the pane how far ahead of its snapshot the window has scrolled.
    fn ahead(&mut self) {
        if let Some(pane) = &mut self.pane {
            pane.ahead = self.scrolls.iter().map(|&(_, rows)| rows).sum();
        }
    }

    /// This viewer made the core apply `grid`: it sent RESIZE, or DATA that applies the grid it
    /// told. Its terminal goes there now, as Ghostty resizes its terminal with the pty, so the
    /// program's redraw for the new grid is parsed at it. The core's `size` event for it comes on
    /// another channel, often after that redraw: when it does, it's this viewer's own.
    fn take(&mut self, grid: GridSize, cell: CellSize) {
        let grid = (grid.columns, grid.rows);
        if self.taken.last().copied().unwrap_or(self.core) != grid {
            self.taken.push(grid);
        }
        self.resize_to(grid, cell);
    }

    /// Follows the core's grid: each `size` event heard since the last frame, in order, then
    /// `record`, the grid the terminal's record holds now (the same, unless a resync or a fake
    /// core changed it with no event). An event for a grid this viewer took is its own: its
    /// terminal stays at the grid it took last. Any other moves it there.
    fn follow(&mut self, record: (u16, u16), cell: CellSize) {
        for core in std::mem::take(&mut self.heard).into_iter().chain([record]) {
            if core == self.core {
                continue;
            }
            self.core = core;
            match self.taken.iter().position(|&g| g == core) {
                Some(i) => {
                    self.taken.drain(..=i);
                }
                // Another viewer took the size, or the core refit it.
                None => {
                    self.taken.clear();
                    self.moved = self.told_grid.is_some_and(|g| (g.columns, g.rows) != core);
                }
            }
        }
        let grid = self.taken.last().copied().unwrap_or(self.core);
        self.resize_to(grid, cell);
    }

    fn resize_to(&mut self, (cols, rows): (u16, u16), cell: CellSize) {
        let vt = (cols, rows, cell.width, cell.height);
        if vt != self.vt {
            self.vt = vt;
            self.terminal.resize(cols, rows, cell.width, cell.height);
        }
    }

    fn set_preedit(&mut self, preedit: Option<String>) {
        if let Some(pane) = &mut self.pane {
            pane.preedit = preedit.clone();
        }
        self.preedit = preedit;
    }

    /// The program's modes and screen as the last snapshot drew them.
    fn shown(&self) -> Option<&terminal::Snapshot> {
        self.pane.as_ref().map(|p| &p.snapshot)
    }

    fn tracks_mouse(&self) -> bool {
        self.shown().is_some_and(|s| s.modes.mouse_tracking)
    }

    /// The viewport cell `(col, row)` at the pixel `(x, y)` from the grid's corner, in the last
    /// snapshot.
    fn cell_at(&self, x: f32, y: f32) -> Option<(u16, u16)> {
        let s = self.shown()?;
        if s.cell_width == 0 || s.cell_height == 0 || x < 0.0 || y < 0.0 {
            return None;
        }
        let col = (x / s.cell_width as f32) as u16;
        let row = (y / s.cell_height as f32) as u16;
        (col < s.cols && row < s.rows).then_some((col, row))
    }

    /// Whether the pixel at `(x, y)` from the grid's corner is on the link underlined while Cmd
    /// is held.
    fn link_at(&self, x: f32, y: f32) -> bool {
        let (Some(s), Some((col, row))) = (self.shown(), self.cell_at(x, y)) else {
            return false;
        };
        s.link
            .iter()
            .any(|span| span.row == row && (span.start..=span.end).contains(&col))
    }

    /// The cell at the pixel `(x, y)` from the grid's corner, if it's part of an OSC 8
    /// hyperlink: the program marked a link there.
    fn hyperlink_at(&self, x: f32, y: f32) -> Option<(u16, u16)> {
        let (col, row) = self.cell_at(x, y)?;
        let cell = self
            .shown()?
            .screen
            .get(usize::from(row))?
            .cells
            .get(usize::from(col))?;
        cell.hyperlink.then_some((col, row))
    }

    /// Whether the text at the pixel `(x, y)` from the grid's corner reads as a URL this
    /// device's opener opens ([`model::links::device_opens`]).
    fn url_text_at(&self, x: f32, y: f32) -> bool {
        let (Some(s), Some((col, row))) = (self.shown(), self.cell_at(x, y)) else {
            return false;
        };
        s.found_link(col, row)
            .is_some_and(|link| model::links::device_opens(&link.target))
    }
}

/// What a plain click on a terminal on another machine, or a tap, opens on this device in a
/// program tracking the mouse: an OSC 8 hyperlink to a URL this device's opener opens
/// ([`model::links::device_opens`]). The program marked it a link, so Horde opens it here
/// rather than let the program open it on its own machine. Any other (`file:`, `ssh:`) stays
/// the program's.
pub(crate) fn hyperlinked_url(link: &terminal::Link) -> bool {
    link.hyperlink && model::links::device_opens(&link.target)
}

/// What a tap opens on this device in a program that leaves the mouse: any URL this device's
/// opener opens, marked with OSC 8 or found in the text.
pub(crate) fn any_url(link: &terminal::Link) -> bool {
    model::links::device_opens(&link.target)
}

/// What a mouse button held over a terminal is doing.
#[derive(Clone, Debug, PartialEq)]
enum Gesture {
    /// The program tracks the mouse: the press, motion and release are its.
    Report(MouseButton),
    /// A plain click on an OSC 8 link, in a program tracking the mouse on a terminal on another
    /// machine: the press, on cell `cell`, is held. Let go there, the link opens on this device
    /// (the program hears the click if it isn't a URL); moved off it, the program hears the
    /// press and the drag, as [`Gesture::Report`]. A `repeat` press (the second of a
    /// double-click) opens nothing: the first opened the link.
    Link {
        cell: (u16, u16),
        press: MouseEvent,
        repeat: bool,
    },
    /// Selecting text.
    Select,
}

#[derive(Clone, Debug, PartialEq)]
struct Press {
    address: String,
    gesture: Gesture,
}

/// What the next handler with a [`Tx`] carries out.
#[derive(Default)]
struct Ui {
    focus: Option<Focus>,
    /// The next frame to ask Rune for.
    wake: Option<f64>,
    /// Window commands for Rune: quit, close, maximize.
    window: Vec<AppCommand>,
    /// Keys a harness sent (`crate::e2e`), to deliver as typed.
    keys: Vec<KeyEvent>,
    /// Text for the clipboard: a selection copied.
    copy: Option<String>,
    /// Terminals to paste the clipboard into, once it's read.
    paste: Vec<String>,
    /// Terminals to paste the clipboard's image into, once it's read.
    paste_image: Vec<String>,
    /// An element to give the keyboard, by key: a find bar's field.
    focus_key: Option<String>,
    /// URLs and paths for the system's opener.
    open: Vec<String>,
    /// Links programs asked for on this device, as their URL, terminal and nonce
    /// ([`Effect::OpenFor`]).
    open_for: Vec<(String, String, String)>,
    /// A list row to scroll into view: the list's scroll viewport and the row's place in it.
    reveal: Option<(&'static str, String)>,
}

/// A divider being dragged: the sizes beside it before, put back if the drag is cancelled after
/// it moved them.
struct DividerDrag {
    container: String,
    index: usize,
    before: Vec<(String, herdr_shared::Size)>,
    moved: bool,
}

/// A pane's grip being dragged (`app:src/window/pane_drag.rs` `PaneDrag`).
#[derive(Clone, Debug, PartialEq)]
pub struct GripDrag {
    pub pane: String,
    /// The tab it started in: a drag ends if another tab shows.
    tab: String,
    /// Where the press was, in the tab area.
    from: (f32, f32),
    /// Past the 4 pt that make a press a drag.
    moving: bool,
    /// The pane under the pointer and where on it the pane would land.
    pub target: Option<(String, model::Edge)>,
}

/// A grip press moves this far before it is a drag, in view points.
const GRIP_SLOP: f32 = 4.0;

/// The sidebar: its width (200 to 600 pt) and whether `cmd-b` hid it. Kept in the shared state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sidebar {
    pub width: f32,
    pub hidden: bool,
    /// The width a divider drag started from.
    dragged_from: Option<f32>,
    /// Shown only for the agent-jump bar, to hide again when it goes: never saved.
    for_jump: bool,
}

impl Sidebar {
    /// Its width on screen, `None` while hidden.
    pub fn shown(&self) -> Option<f32> {
        (!self.hidden).then_some(self.width)
    }
}

/// The window's tab area, as laid out, in view points.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    w: f32,
    h: f32,
}

/// The app's state.
pub struct State {
    pub model: Model,
    link: Box<dyn Link>,
    started: bool,
    waker: Option<rune::Waker>,
    /// Wakes the UI for a frame that skips the display link's wait (Rune's
    /// `AppHandle::wake_urgent`): a terminal's echo of a key, a commit or a click draws in it
    /// ([`Terminal::spawn_urgent`], `docs/latency.md`). `None` headless, where the waker does.
    pub urgent_waker: Option<rune::Waker>,
    /// The frame (its clock) that waited for echoes, and how long: all its waits share
    /// [`ECHO_WAIT`], so a burst of keys in one frame doesn't hold it up key by key.
    echo_waited: (f64, Duration),
    pub status: Status,
    /// The iOS app is in the background, its core kept for a quick return
    /// ([`State::pause`]): no pane attaches until [`State::resume`].
    paused: bool,
    /// Terminals with a viewer, by address.
    pub viewers: BTreeMap<String, Viewer>,
    /// Fixture panes, drawn bare in a grid with no shell around them: the renderer's scenes and
    /// the Ghostty pixel diff.
    pub panes: Vec<TerminalPane>,
    pub font: Font,
    /// The panels' font family, when it's installed; Rune's sans otherwise.
    ui_family: Option<&'static str>,
    /// The colors terminals start with.
    pub theme: Theme,
    pub look: Look,
    /// The panels' colors.
    pub chrome: Chrome,
    /// What the files say (`docs/settings.md`).
    pub config: Config,
    sources: Sources,
    watcher: Option<ConfigWatcher>,
    /// The files as they were just before the first load, for the watcher to start from.
    stamp: Option<Stamp>,
    /// The zoom the zoom keys set (`zoom.json` in the state folder): drawn at while
    /// `settings.json`'s zoom stays the one it was set over ([`SavedZoom::applied`]).
    saved_zoom: Option<SavedZoom>,
    /// Program icons, rasterized per path and size in device pixels.
    images: Option<ImageCache>,
    icons: RefCell<BTreeMap<(String, u32), rune::Image>>,
    pub sidebar: Sidebar,
    /// The app-local shared state (`shared.json` in the home).
    pub shared: Shared,
    /// What the Agents list keeps between builds: times, folds, the held done agent.
    pub agents: Tracker,
    /// The Agents list as last built.
    pub list: agents::List,
    /// Something the list reads changed: build it again at the end of the pump.
    agents_stale: bool,
    /// When the list's times next refresh (app clock).
    agents_refresh_at: f64,
    /// The font at the display scale the last frame drew at.
    face: RefCell<Option<Face>>,
    /// The terminal font's faces centered in their cells, by size, made off the UI thread.
    centered: RefCell<Centered>,
    scale: f32,
    /// The tab area as laid out: the work column's width, and its height under the top bar.
    area: Option<Area>,
    /// The work column, the tab strip over the tab area, as laid out ([`State::laid_out`]).
    column: Option<Area>,
    /// The peek's terminal area, as laid out, in view points.
    peek_area: Option<Area>,
    /// The window's size in window points, as last reported.
    window_points: (f32, f32),
    window_active: bool,
    /// The terminal the keyboard is in, while the window is in front: it has FOCUS(1).
    in_use: Option<String>,
    /// Every pump settles each terminal before it returns ([`Terminal::snapshot_now`]): scenes
    /// and fake-core tests, so a frame never races a worker.
    synchronous: bool,
    home: Option<Home>,
    /// The control socket in the home, served from setup on ([`State::serve`]).
    control: Option<Control>,
    /// The last drawn frame's tree, in a window the end-to-end harness started: it then serves
    /// the harness requests too (`crate::e2e`).
    tap: Option<Tap>,
    pub window: Keeper,
    /// The window draws the working rings in layers of their own (`crate::spinners`): a live
    /// window on macOS, and on Linux once their Wayland subsurfaces exist
    /// (`spinners::became_ready`). Headless runs, scenes and tests draw them in Rune.
    pub native_spinners: bool,
    /// What Rune draws over the shell has a surface of its own above the rings' layers
    /// (`crate::over`), so the rings stay in their layers while a popup, copy mode's bar or the
    /// peek is open. False where that surface can't be made: Rune then draws the rings while one
    /// is.
    pub over_layer: bool,
    /// The last view drew the rings in Rune because a list was scrolling
    /// ([`State::spinners_native`]), for the frame after it stops to hand them back.
    rings_held: std::cell::Cell<bool>,
    /// The iOS app's own state (`crate::ios`); `None` on the desktop.
    pub ios: Option<Box<crate::ios::Ios>>,
    ui: Ui,
    /// When the model asked to be stepped with [`Event::Tick`] ([`Effect::WakeAt`]).
    tick_at: Option<f64>,
    now: f64,
    /// The in-app toasts on screen.
    pub toasts: Toasts,
    /// Files on their way to the machines terminals run on.
    sends: send::Sends,
    /// The checks for a newer release, and an update under way (`crate::update`).
    pub updates: Updates,
    /// The key file's thread, once the app is set up with a home.
    keys: Option<Watcher>,
    /// The key file's text as read at start, for that thread.
    keys_read: Option<String>,
    /// How often that thread reads the file.
    pub keys_every: Duration,
    /// The open popup's text field: its filter, or the prompt's name.
    pub popup_field: TextEdit,
    /// The open list's cursor when its row was last revealed: a cursor that moves brings its
    /// row into view, and the wheel's scrolling stays until it does.
    list_cursor: Option<usize>,
    /// The shown tab when the tab strip last scrolled it into view: another tab shown, by any
    /// means (a key, a click, the picker, a new tab, another space), is scrolled into view in
    /// the frame it shows, and the strip stays where the wheel left it until then.
    tab_revealed: Option<String>,
    /// The picker's quiet spaces are unfolded ("earlier").
    pub picker_earlier: bool,
    /// Where the last right-click was, in view points: where a menu opens.
    pub menu_at: Option<(f32, f32)>,
    /// What is wrong with `keys.json` now, for the settings dialog.
    keys_problem: Option<String>,
    /// Shows a folder in Finder: set for a live window only, so tests and scenes never open
    /// one ([`State::revealed`] records what was asked).
    pub reveal: Option<fn(&std::path::Path)>,
    /// The folders the settings dialog asked to show.
    pub revealed: Vec<std::path::PathBuf>,
    /// Something only the view shows changed (a toast): draw a frame.
    redraw: bool,
    /// Which Option keys act as Alt in terminals: both, as Eli's Ghostty has it
    /// (`macos-option-as-alt = true`).
    pub option_as_alt: OptionAsAlt,
    /// Keys whose press went to a terminal, so only their releases follow.
    keys_down: Vec<(String, terminal::Key)>,
    /// The mouse button held over a terminal.
    press: Option<Press>,
    /// The pane whose top strip the pointer is over: its grip shows.
    pub grip_hover: Option<String>,
    pub grip_drag: Option<GripDrag>,
    divider_drag: Option<DividerDrag>,
    /// What the connected core said in its `hello`: its version, for the Machines dialog.
    pub hello: Option<Box<herdr_proto::Hello>>,
    /// The machine dialogs' calls, failures and ssh hosts.
    pub machines: crate::machines::Machines,
    /// What a find field edits when its terminal is gone (Rune asks for a field's text by
    /// key).
    spare_edit: TextEdit,
    /// The pointer over a terminal, in points in its pane: where Cmd pressed with no motion
    /// underlines a link.
    pointer: Option<(String, f32, f32)>,
    /// Where Rune's own scroll viewports are scrolled to, for a wheel's notches
    /// ([`crate::view::wheel`]).
    pub wheel: crate::view::wheel::Offsets,
}

impl Default for State {
    fn default() -> State {
        State::new(Box::new(Offline), None, Keeper::default())
    }
}

/// A pane's element key: `pane-<id>`, with the `/` of a machine's ids (which separates key
/// paths) as `:`.
pub fn pane_key(id: &str) -> String {
    format!("pane-{}", id.replace('/', ":"))
}

/// What the pane handlers take in place of a pane id for the peek's terminal (no pane id has an
/// `@`).
pub const PEEK: &str = "@peek";

/// The peek's terminal element key: what has the keyboard while the peek does.
pub const PEEK_KEY: &str = "peek-terminal";

/// The element key of a pane, or of the peek's terminal for [`PEEK`].
pub fn surface_key(pane: &str) -> String {
    if pane == PEEK {
        PEEK_KEY.to_owned()
    } else {
        pane_key(pane)
    }
}

/// A tab pill's element key, as [`pane_key`].
pub fn tab_key(id: &str) -> String {
    format!("tab-{}", id.replace('/', ":"))
}

/// The wall clock, in ms since the epoch: the Agents list's times.
pub fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// Whether one kind of popup replaced another (both with a field: the help gave way to the
/// prompt, say), whose field is drawn anew.
fn box_changed(before: &model::Mode, now: &model::Mode) -> bool {
    use std::mem::discriminant;
    match (before, now) {
        (model::Mode::Popup(a), model::Mode::Popup(b)) => match (a, b) {
            (PopupState::List(a), PopupState::List(b)) => a.popup != b.popup,
            (a, b) => discriminant(a) != discriminant(b),
        },
        _ => false,
    }
}

/// The person's home folder, for the model's names and new spaces.
fn user_home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

impl State {
    /// A state on `link`, restoring the view saved in `home`'s state folder and reading the
    /// settings in its config folder. With no home it has the built-in defaults: Eli's settings,
    /// arctic, no font files.
    pub fn new(link: Box<dyn Link>, home: Option<Home>, window: Keeper) -> State {
        let view = home
            .as_ref()
            .and_then(|h| h.read(VIEW))
            .and_then(|text| View::from_json(&text).ok())
            .unwrap_or_default();
        let mut model = Model::with_view(user_home(), view);
        model.set_window_id(crate::owner::window_id(None));
        model.set_shell(std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into()));
        if let Some(every) = crate::e2e::dead_space_sweep() {
            model.set_dead_space_sweep(every);
        }
        let mut toasts = Toasts::default();
        let mut keys_read = None;
        let mut keys_problem = None;
        if let Some(home) = &home {
            let start = keyfile::load(home.config());
            model.set_keymap(start.keymap);
            keys_problem = start.problem.clone();
            if let Some(why) = start.problem {
                toasts.push(
                    Toast::new(Level::Error, "keys.json can't be used", why),
                    0.0,
                );
            }
            keys_read = start.text;
        }
        let sources = match &home {
            Some(home) => Sources::new(Some(home.config().to_owned())),
            None => Sources::none(),
        };
        // Stamped before the load, so the watcher loads what changes during it.
        let stamp = home.as_ref().map(|_| sources.stamp());
        let config = match &home {
            Some(_) => Config::load(&sources, None),
            None => Config::default(),
        };
        // The shared state, the list's times and the zoom: the state folder's, else the defaults.
        let shared = Shared::load(home.as_ref().map(|h| h.state()));
        let times = shared::load_times(home.as_ref().map(|h| h.state()));
        // A saved zoom set over another settings.json zoom is gone: the file was edited since.
        let saved_zoom = home
            .as_ref()
            .and_then(|h| h.read(ZOOM))
            .and_then(|text| SavedZoom::from_json(&text));
        let stale_zoom = saved_zoom.is_some_and(|z| !z.holds(config.settings.zoom));
        let saved_zoom = saved_zoom.filter(|z| z.holds(config.settings.zoom));
        let sidebar = Sidebar {
            width: shared.sidebar_px(),
            hidden: shared.sidebar_hidden(),
            dragged_from: None,
            for_jump: false,
        };
        let mut s = State {
            model,
            link,
            started: false,
            waker: None,
            urgent_waker: None,
            echo_waited: (f64::NEG_INFINITY, Duration::ZERO),
            status: Status::Offline,
            paused: false,
            viewers: BTreeMap::new(),
            panes: Vec::new(),
            font: Font::jetbrains_mono(TERMINAL_POINTS),
            ui_family: None,
            theme: Theme::default(),
            look: Look::default(),
            chrome: config.theme.chrome(),
            config: Config::default(),
            sources,
            watcher: None,
            stamp,
            saved_zoom,
            images: None,
            icons: RefCell::new(BTreeMap::new()),
            sidebar,
            shared,
            agents: Tracker::with_times(times),
            list: agents::List::default(),
            agents_stale: true,
            agents_refresh_at: 0.0,
            face: RefCell::new(None),
            centered: RefCell::new(Centered::new(
                home.as_ref().map(|h| h.state()),
                rune::is_headless(),
            )),
            scale: 2.0,
            area: None,
            column: None,
            peek_area: None,
            window_points: crate::SIZE,
            window_active: true,
            in_use: None,
            synchronous: false,
            home,
            control: None,
            tap: None,
            window,
            native_spinners: false,
            over_layer: true,
            rings_held: std::cell::Cell::new(false),
            ios: None,
            ui: Ui::default(),
            tick_at: None,
            now: 0.0,
            toasts,
            sends: Default::default(),
            updates: Updates::default(),
            keys: None,
            keys_read,
            keys_every: keyfile::EVERY,
            popup_field: TextEdit::default(),
            list_cursor: None,
            tab_revealed: None,
            picker_earlier: false,
            menu_at: None,
            hello: None,
            machines: Default::default(),
            keys_problem: None,
            reveal: None,
            revealed: Vec::new(),
            redraw: false,
            option_as_alt: OptionAsAlt::Both,
            keys_down: Vec::new(),
            press: None,
            grip_hover: None,
            grip_drag: None,
            divider_drag: None,
            spare_edit: TextEdit::default(),
            pointer: None,
            wheel: Default::default(),
        };
        s.keys_problem = keys_problem;
        if stale_zoom {
            s.save_zoom_over(config.settings.zoom);
        }
        s.configure_all(config);
        s.window_sized(crate::SIZE.0, crate::SIZE.1);
        s
    }

    /// Whether this frame's working rings are layers of their own over the window
    /// (`view::spinner`): in a window that draws them so. What Rune draws over the shell, a
    /// popup or menu, a dialog, copy mode's bar or the peek, is in a surface above them
    /// (`crate::over`); where that surface can't be made, Rune draws them while one is open.
    /// The rings inside a popup (the picker's) are always Rune's (`view::spinner::over_ring`).
    ///
    /// Nor while the Agents list or the tab strip scrolls (`spinners::SCROLL_HANDOVER`): the
    /// layers move to where Rune laid their boxes out, which for a frame that scrolls is where
    /// they were before it (`docs/sidebar.md` "Spinners"). Rune draws them until the scroll has
    /// stopped for [`spinners::SCROLL_HOLD`](crate::spinners::SCROLL_HOLD), and the frame after
    /// that hands them back ([`State::rings_due_back`]).
    pub fn spinners_native(&self) -> bool {
        let scrolling =
            crate::spinners::SCROLL_HANDOVER && self.wheel.moving(crate::spinners::SCROLL_HOLD);
        self.rings_held.set(self.native_spinners && scrolling);
        self.native_spinners && !scrolling && (self.over_layer || !self.over_shell())
    }

    /// Whether something Rune draws over the shell is open: a popup or menu, a dialog, copy
    /// mode's bar or the peek.
    fn over_shell(&self) -> bool {
        matches!(
            self.model.mode(),
            model::Mode::Popup(_) | model::Mode::Copy(_)
        ) || self.model.peeked().is_some()
    }

    /// The view runs again at the next poll, which the app's waker brings on: for what a frame
    /// learned as it drew (`crate::over`).
    pub fn redraw_soon(&mut self) {
        self.redraw = true;
        if let Some(wake) = &self.urgent_waker {
            wake();
        }
    }

    /// Whether the last view drew the rings in Rune for a scroll that has since stopped: the
    /// view runs again ([`State::pump`]) to give them back to their layers.
    pub fn rings_due_back(&self) -> bool {
        self.rings_held.get() && !self.wheel.moving(crate::spinners::SCROLL_HOLD)
    }

    /// [`State::rings_due_back`], cleared as the poll takes it: the view it runs holds them
    /// again only if a list still moves, and one with no ring left never would.
    pub fn take_rings_due_back(&self) -> bool {
        let due = self.rings_due_back();
        if due {
            self.rings_held.set(false);
        }
        due
    }

    /// The window's size in its points, the zoom's included.
    pub fn window_points(&self) -> (f32, f32) {
        self.window_points
    }

    /// The window's size in view points (window points over the zoom).
    pub fn view_size(&self) -> (f32, f32) {
        let (w, h) = self.window_points;
        let k = self.zoom();
        (w / k, h / k)
    }

    /// The terminals' background: what text fields sit on, as Herdr app's do.
    pub fn background(&self) -> rune::Color {
        self.theme
            .background
            .map_or(self.chrome.canvas, crate::view::terminal::look::color)
    }

    /// herdr-frontend's config folder: where the files it reads are, or would be with no home.
    pub fn config_dir(&self) -> std::path::PathBuf {
        match &self.home {
            Some(home) => home.config().to_owned(),
            None => crate::control::config_home(),
        }
    }

    /// What is wrong with the home's files now: the look's and the key file's.
    pub fn file_problems(&self) -> Vec<String> {
        let mut out = self.config.problems.clone();
        out.extend(self.keys_problem.iter().map(|p| format!("keys.json: {p}")));
        out
    }

    /// Runs with `settings` and the built-in theme and programs, as if a file said so: scenes and
    /// tests ([`Settings::fixture`] for the renderer's fixtures and geometry tests).
    pub fn with_settings(&mut self, settings: Settings) {
        let config = Config::from_settings(settings);
        self.configure(config);
    }

    /// The zoom the window draws at: the zoom keys', else `settings.json`'s.
    pub fn zoom(&self) -> f32 {
        SavedZoom::applied(self.saved_zoom, self.config.settings.zoom)
    }

    /// Takes a new config: the font, theme and zoom it changes apply at once, to terminals
    /// already on screen too. A new `settings.json` zoom replaces the zoom keys' one.
    pub fn configure(&mut self, config: Config) {
        let zoom_before = self.zoom();
        let old = &self.config;
        let font_changed = old.font != config.font
            || old.settings.font != config.settings.font
            || old.settings.font_size != config.settings.font_size
            || old.settings.terminal_line_height != config.settings.terminal_line_height
            || old.settings.terminal_cell_width != config.settings.terminal_cell_width;
        let ui_changed =
            old.ui_font != config.ui_font || old.settings.ui_font != config.settings.ui_font;
        let look_changed = old.theme != config.theme
            || old.settings.minimum_contrast != config.settings.minimum_contrast;
        let settings_zoom_changed = old.settings.zoom != config.settings.zoom;
        self.apply_config(config, font_changed, ui_changed, look_changed);
        if settings_zoom_changed && self.saved_zoom.take().is_some() {
            self.save_zoom();
        }
        if self.zoom() != zoom_before {
            self.zoomed();
        }
    }

    /// Takes everything from `config`, whatever was there before.
    fn configure_all(&mut self, config: Config) {
        self.apply_config(config, true, true, true);
    }

    fn apply_config(&mut self, config: Config, font: bool, ui: bool, look: bool) {
        let s = &config.settings;
        if font {
            let base = match &config.font {
                Some(family) => Font::from_family(family, s.font_size).unwrap_or_else(|e| {
                    eprintln!("horde: font {:?}: {e}", s.font);
                    Font::jetbrains_mono(s.font_size)
                }),
                None => Font::jetbrains_mono(s.font_size),
            };
            self.font = base.adjusted(s.terminal_line_height, s.terminal_cell_width);
            *self.face.borrow_mut() = None;
            // Panes are whole cells of the new font, and the top bar lends them the row it
            // rounds to.
            if !self.rebar() {
                let area = self.model.geometry().area;
                self.set_geometry(self.now, area);
            }
        }
        if ui {
            self.ui_family = match &config.ui_font {
                Some(family) => Font::from_family(family, UI_FONT_SIZE)
                    .ok()
                    .map(|f| f.family()),
                None if s
                    .ui_font
                    .eq_ignore_ascii_case(crate::view::terminal::font::JETBRAINS_MONO_FAMILY) =>
                {
                    Some(Font::jetbrains_mono(UI_FONT_SIZE).family())
                }
                None => None,
            };
        }
        // The next update check is counted by the new interval.
        self.updates.check_every(s.update_check_every());
        // Icon files may have new bytes under the same paths.
        self.icons.borrow_mut().clear();
        if look {
            self.theme = config.theme.terminal();
            self.look = config.theme.look(s.minimum_contrast);
            self.chrome = config.theme.chrome();
            for viewer in self.viewers.values() {
                viewer.terminal.set_theme(self.theme.clone());
            }
        }
        // A program ending in front of the shell or an agent (a checkout, a commit) has its
        // folder's checkout looked up again.
        let programs = config.programs.clone();
        self.model.set_front(model::Front::new(move |t| {
            let p = programs.of_terminal(t);
            p.shell || p.agent
        }));
        self.config = config;
    }

    /// The panels' text at `size` points (before zoom).
    pub fn ui_font(&self, size: f32, weight: f32) -> TextStyle {
        let style = TextStyle::new(size, weight);
        match self.ui_family {
            Some(family) => style.family(Family::Named(family)),
            None => style,
        }
    }

    /// The zoom keys: `steps` tenths in or out, or back to 1 with 0. The new zoom is state,
    /// saved in `zoom.json`; `settings.json` is never written.
    pub fn zoom_by(&mut self, steps: i32) {
        let zoom = settings::next_zoom(self.zoom(), steps);
        if zoom == self.zoom() {
            return;
        }
        self.saved_zoom = Some(SavedZoom {
            zoom,
            settings: self.config.settings.zoom,
        });
        self.save_zoom();
        self.zoomed();
    }

    /// Writes the zoom keys' zoom to the state folder; with none, `settings.json`'s zoom.
    fn save_zoom(&self) {
        self.save_zoom_over(self.config.settings.zoom);
    }

    /// [`State::save_zoom`] with `settings.json`'s zoom `settings`.
    fn save_zoom_over(&self, settings: f32) {
        let Some(home) = &self.home else { return };
        let saved = self.saved_zoom.unwrap_or(SavedZoom {
            zoom: settings,
            settings,
        });
        home.save(ZOOM, saved.to_json());
    }

    /// The zoom changed. Once laid out, the tab area's next layout brings its new size in the
    /// new points; before that, the first frame's area comes from the window's size.
    fn zoomed(&mut self) {
        if self.area.is_none() {
            let (w, h) = self.window_points;
            self.window_sized_points(w, h, self.zoom());
        }
    }

    /// What only the window knows, for `status` ([`crate::control::Control::drain`]): the zoom,
    /// the font sizes and what's wrong with the files.
    pub fn window_status(&self) -> Map<String, Value> {
        let mut status = Map::new();
        // As the file has them (1.1, not the f32's 1.100000023841858).
        let short = |v: f32| (f64::from(v) * 1e4).round() / 1e4;
        status.insert("zoom".into(), json!(short(self.zoom())));
        status.insert(
            "font_size".into(),
            json!(short(self.config.settings.font_size)),
        );
        status.insert("ui_font_size".into(), json!(UI_FONT_SIZE));
        status.insert("errors".into(), json!(self.config.problems));
        status.insert("version".into(), json!(env!("CARGO_PKG_VERSION")));
        status
    }

    /// The image a program icon draws, rasterized for `size` points at `scale`. `None` before
    /// setup, which makes the image cache.
    pub fn icon_image(&self, path: &str, size: f32, scale: f32) -> Option<rune::Image> {
        let images = self.images.as_ref()?;
        let bytes = self.config.programs.icon(path)?;
        let px = (size * scale).ceil() as u32;
        let image = self
            .icons
            .borrow_mut()
            .entry((path.to_owned(), px))
            .or_insert_with(|| images.svg(bytes.clone(), size, scale))
            .clone();
        if self.synchronous {
            let _ = image.wait();
        }
        Some(image)
    }

    /// The window's size, in window points, before its first layout: the panes' first frame is
    /// laid out for the tab area it leaves (Rune reports where elements are only after a frame).
    pub fn window_sized(&mut self, w: f32, h: f32) {
        self.window_points = (w, h);
        if self.area.is_some() {
            return;
        }
        self.window_sized_points(w, h, self.zoom());
    }

    /// The tab area a `w` × `h` window leaves at zoom `k`: the view lays out in `1 / k` as many
    /// points.
    fn window_sized_points(&mut self, w: f32, h: f32, k: f32) {
        let beside = if self.ios_drawer() {
            0.0
        } else {
            self.sidebar.shown().unwrap_or(0.0)
        };
        let column = h / k;
        let area = model::Rect::new(
            0.0,
            0.0,
            (w / k - beside).max(0.0),
            (column - self.top_bar(column, self.scale).height).max(0.0),
        );
        self.set_geometry(self.now, area);
    }

    /// The work column's height before its first layout, in view points: the window's.
    pub fn window_column(&self) -> f32 {
        self.window_points.1 / self.zoom()
    }

    /// The top bar over a work column `column` points tall at display scale `scale`: what it
    /// lends the shown tab's panes for the row their height is nearest ([`TopBar::over`]).
    pub fn top_bar(&self, column: f32, scale: f32) -> TopBar {
        self.top_bar_with(column, scale, self.model.column_gaps())
    }

    /// [`State::top_bar`] over a tab with `gaps` split gaps down its column.
    fn top_bar_with(&self, column: f32, scale: f32, gaps: usize) -> TopBar {
        TopBar::over(
            column,
            gaps as f32 * SPLIT_GAP,
            self.face(scale).metrics.cell_height,
            scale,
        )
    }

    /// The tab area in a work column `column` points wide and tall at display scale `scale`:
    /// the column under the top bar.
    pub fn tab_area(&self, column: [f32; 2], scale: f32) -> model::Rect {
        self.tab_area_with(column, scale, self.model.column_gaps())
    }

    /// [`State::tab_area`] for a tab with `gaps` split gaps down its column.
    fn tab_area_with(&self, column: [f32; 2], scale: f32, gaps: usize) -> model::Rect {
        let [w, h] = column;
        let bar = self.top_bar_with(h, scale, gaps);
        model::Rect::new(0.0, 0.0, w, (h - bar.height).max(0.0))
    }

    /// The tab area as the model lays panes out in it.
    fn set_geometry(&mut self, now: f64, area: model::Rect) {
        let geometry = self.tab_geometry(area, self.scale);
        self.step(now, Event::Geometry(geometry));
    }

    /// How panes are laid out in the tab area `area` at display scale `scale`: with the split
    /// gap, and the terminal's cell in view points, so split panes are whole cells
    /// ([`model::geometry::snap`]).
    pub fn tab_geometry(&self, area: model::Rect, scale: f32) -> model::Geometry {
        model::Geometry {
            area,
            gap: SPLIT_GAP,
            zoom: 1.0,
            cell: self.face(scale).cell_pt(),
        }
    }

    /// The connection went: every pane wants attaching again once one is back.
    fn lost(&mut self, why: String) {
        self.status = Status::Down(why);
        for viewer in self.viewers.values_mut() {
            viewer.attach = Attach::Want { fresh: true };
            viewer.told_grid = None;
            viewer.taken.clear();
            viewer.told_facts = None;
            viewer.focus_sent = false;
        }
        self.in_use = None;
        self.step(self.now, Event::Lost);
    }

    /// Puts a core in: the link starts at once if the app is set up, else at setup.
    pub fn connect(&mut self, link: Box<dyn Link>) {
        self.link = link;
        self.started = false;
        self.status = Status::Connecting;
        if let Some(waker) = self.waker.clone() {
            self.link.start(waker);
            self.started = true;
        }
    }

    /// The terminal font at display scale `scale`, measured once per scale.
    pub fn face(&self, scale: f32) -> Face {
        let mut face = self.face.borrow_mut();
        match face.as_ref() {
            Some(f) if f.scale == scale => f.clone(),
            _ => {
                let made = self
                    .font
                    .at(scale)
                    .expect("the terminal font measures at every scale");
                // Its centered faces once a thread made them (at once in a headless snap).
                let made = self.centered.borrow_mut().face(made);
                *face = Some(made.clone());
                made
            }
        }
    }

    pub fn window_active(&self) -> bool {
        self.window_active
    }

    /// The terminal that holds the size.
    pub fn in_use(&self) -> Option<&str> {
        self.in_use.as_deref()
    }

    /// Steps the model and carries out what it asks. True when it used the key (always, for
    /// anything but a key).
    pub fn step(&mut self, now: f64, input: impl Into<Input>) -> bool {
        self.now = self.now.max(now);
        let before = self.model.mode().clone();
        let held_before = self.model.held_shown();
        let effects = self.model.step(self.now, input);
        self.agents_stale = true;
        let handled = effects.handled;
        // A pick runs what it leads to as steps of its own, after this step's other effects:
        // otherwise this step's focus move (back to the pane, as the list closes) would land
        // after, and undo, the focus of a popup the pick opens.
        let mut picks = Vec::new();
        for effect in effects {
            match effect {
                Effect::Pick { .. } => picks.push(effect),
                other => self.carry_out(other),
            }
        }
        if *self.model.mode() != before {
            self.redraw = true;
            self.mode_changed(&before);
        }
        // The which-key popup of held modifiers came or went (`view::which_key`).
        if self.model.held_shown() != held_before {
            self.redraw = true;
        }
        for pick in picks {
            self.carry_out(pick);
        }
        // The world may have changed under an open list (a tab made or closed elsewhere): its
        // rows are counted again, so the cursor and clicks reach exactly what it shows.
        self.relist(false);
        handled
    }

    /// The keyboard went to a new mode. A popup or copy mode the window doesn't draw yet would
    /// hold every key unseen, so it closes at once with a "not yet" toast. A list popup that
    /// opens starts with an empty field; each change tells the model its rows, and on opening
    /// or a new query where its cursor starts; the window follows the cursor. A prompt opens
    /// with its name in the field, selected. A hidden sidebar shows while the agent-jump bar is
    /// open, for its labels, and hides again when it closes (the mod's `layout.show` and
    /// `layout.hide`); that isn't saved.
    fn mode_changed(&mut self, before: &model::Mode) {
        let mode = self.model.mode().clone();
        // One popup replacing another in a step (a menu's "Rename" opening the prompt) is no
        // focus change to the model, but the keyboard must move to the new one's field or box.
        if let (model::Mode::Popup(_), model::Mode::Popup(_)) = (before, &mode) {
            let key = crate::view::popup::focus_key(&mode);
            if crate::view::popup::focus_key(before) != key || box_changed(before, &mode) {
                self.ui.focus = Some(Focus::Popup);
            }
        }
        let jumping = |m: &model::Mode| matches!(m, model::Mode::Popup(PopupState::Jump(_)));
        if jumping(before) && !jumping(&mode) && self.sidebar.for_jump {
            let was = self.sidebar.shown();
            self.sidebar.for_jump = false;
            self.sidebar.hidden = true;
            self.sidebar_resized(was);
        }
        match &mode {
            model::Mode::Popup(PopupState::List(list)) if crate::view::popup::drawn(list.popup) => {
                let was = match before {
                    model::Mode::Popup(PopupState::List(b)) if b.popup == list.popup => Some(b),
                    _ => None,
                };
                if was.is_none() {
                    self.popup_field = TextEdit::default();
                    self.list_cursor = None;
                    self.picker_earlier = false;
                    if list.popup == Popup::MachineAdd {
                        // Each opening starts fresh, as the mod does: a target that needed a
                        // terminal can be tried again once that's done.
                        self.machines.failed.clear();
                        let home = std::path::PathBuf::from(self.model.home());
                        self.machines.read_hosts(&home, self.waker.clone());
                        if self.synchronous {
                            self.machines.wait_hosts();
                        }
                    }
                }
                let new_query = was.is_none_or(|b| b.query != list.query);
                self.relist(new_query);
            }
            model::Mode::Popup(PopupState::Prompt(prompt)) => {
                if !matches!(before, model::Mode::Popup(PopupState::Prompt(_))) {
                    let mut field = TextEdit::new(prompt.value.clone());
                    field.set_selection(0, prompt.value.len());
                    self.popup_field = field;
                }
            }
            // The sort menu hangs under the sidebar's sort button: with the sidebar hidden there
            // is nothing to open it under. It opens on the current sort.
            model::Mode::Popup(PopupState::List(list)) if list.popup == Popup::SortMenu => {
                if self.sidebar.hidden {
                    self.step(self.now, Action::Popup(PopupAction::Close));
                } else if list.rows != Sort::ALL.len() {
                    self.step(self.now, Event::PopupRows(Sort::ALL.len()));
                    let at = Sort::ALL.iter().position(|s| *s == self.shared.sort());
                    for _ in 0..at.unwrap_or(0) {
                        self.step(self.now, Action::Popup(PopupAction::Down));
                    }
                }
            }
            model::Mode::Popup(PopupState::Confirm(_) | PopupState::Menu(_)) => {}
            model::Mode::Popup(PopupState::Jump(_)) => {
                if !jumping(before) && self.sidebar.hidden {
                    self.sidebar.hidden = false;
                    self.sidebar.for_jump = true;
                    self.sidebar_resized(None);
                }
            }
            model::Mode::Popup(PopupState::List(list)) => {
                self.not_yet(&Action::Open(list.popup));
                self.step(self.now, Action::Popup(PopupAction::Close));
            }
            // Its bar draws (`view::copy`); the terminal's worker runs it.
            model::Mode::Copy(_) => {}
            model::Mode::Normal | model::Mode::Prefix { .. } => {}
        }
    }

    /// Tells the model what the open list shows now, and reveals the cursor's row when the
    /// cursor moved, the list opened or its query changed (never otherwise, so where the wheel
    /// scrolled the list stays). `start`: the query is new (or the list just opened), so the
    /// cursor goes where it starts. With no drawn list open, nothing.
    fn relist(&mut self, start: bool) {
        let model::Mode::Popup(PopupState::List(list)) = self.model.mode().clone() else {
            return;
        };
        let Some(listing) = crate::view::popup::listing(self, &list) else {
            return;
        };
        let rows = listing.rows();
        if rows != list.rows {
            self.step(self.now, Event::PopupRows(rows));
        }
        if start {
            let cursor = match self.model.mode() {
                model::Mode::Popup(PopupState::List(l)) => l.cursor,
                _ => return,
            };
            if listing.start != cursor {
                self.step(self.now, Event::PopupCursor(listing.start));
            }
        }
        if let model::Mode::Popup(PopupState::List(l)) = self.model.mode()
            && (start || self.list_cursor != Some(l.cursor))
        {
            self.list_cursor = Some(l.cursor);
            self.ui.reveal = Some((listing.key, (listing.row_key)(l.cursor)));
        }
    }

    /// A list row was picked (`Effect::Pick`): run what it stands for. Enter already closed the
    /// list; Ctrl+D closes it here first.
    fn picked(&mut self, popup: Popup, how: model::Pick, cursor: usize, query: String) {
        use crate::view::{machines, palette, picker, pr_finder, settings, space_picker};
        let mut list = model::mode::ListPopup::new(popup);
        list.query = query.clone();
        let now = self.now;
        match (popup, how) {
            (Popup::Palette, model::Pick::Choose) => {
                if let Some(row) = palette::rows(self, &list).into_iter().nth(cursor) {
                    self.step(now, Action::FromPalette(Box::new(row.action)));
                }
            }
            (Popup::SpacePicker, model::Pick::Choose) => {
                if let Some(row) = space_picker::rows(self, &list).into_iter().nth(cursor) {
                    self.step(now, Action::ShowSpace(row.id));
                }
            }
            (Popup::NewSpace, model::Pick::Choose) => {
                if let Some(action) = model::popups::new_space_pick(&self.model, &query, cursor) {
                    self.step(now, action);
                }
            }
            (Popup::PrFinder, model::Pick::Choose) => {
                if let Some(row) = pr_finder::rows(self, &list).into_iter().nth(cursor) {
                    self.step(now, Action::FocusAgent(row.card.address));
                }
            }
            (Popup::Picker, how) => {
                let rows = picker::rows(self, &list);
                let Some(row) = model::popups::pickable(&rows)
                    .get(cursor)
                    .map(|r| (*r).clone())
                else {
                    return;
                };
                match how {
                    model::Pick::Choose => match row.action() {
                        Some(action) => {
                            self.step(now, action);
                        }
                        // "earlier": unfold or fold, and stay on it.
                        None => self.toggle_earlier(cursor, query),
                    },
                    model::Pick::CloseItem => {
                        if let Some(action) = row.close_item() {
                            self.step(now, Action::Popup(PopupAction::Close));
                            self.step(now, action);
                        }
                    }
                    model::Pick::Toggle => {}
                }
            }
            (Popup::AgentMachines, how) => {
                let rows = machines::filter_rows(self);
                let hidden = model::machines::hidden_after(
                    &rows,
                    &self.shared.hidden_machines(),
                    cursor,
                    how == model::Pick::Choose,
                );
                self.set_hidden_machines(hidden);
            }
            (Popup::Machines, model::Pick::Choose) => {
                match machines::machines_rows(self).into_iter().nth(cursor) {
                    Some(machines::MachinesRow::Machine(view)) => {
                        // Its menu opens over the dialog's middle, where the row was.
                        let (vw, vh) = self.view_size();
                        self.menu_at = Some((vw / 2.0 - 150.0, vh / 3.0));
                        let name = view.machine.name.clone();
                        self.machines.picked = Some(name.clone());
                        self.step(
                            now,
                            Action::Machine(model::machines::MachineAction::Menu(name)),
                        );
                    }
                    Some(machines::MachinesRow::Add) => {
                        self.step(now, Action::Open(Popup::MachineAdd));
                    }
                    Some(machines::MachinesRow::ThisComputer) | None => {}
                }
            }
            (Popup::MachineAdd, model::Pick::Choose) => {
                let Some(row) = machines::add_rows(self, &list).into_iter().nth(cursor) else {
                    return;
                };
                if self.machines.busy.contains_key(&row.target) {
                    return;
                }
                let copy = self
                    .machines
                    .failed
                    .get(&row.target)
                    .and_then(|f| f.command.clone());
                let action = match copy {
                    Some(command) => Action::CopyText(command),
                    None => Action::Machine(model::machines::MachineAction::Add(row.target)),
                };
                self.step(now, action);
            }
            (Popup::Settings, model::Pick::Choose) => {
                match settings::rows(self).into_iter().nth(cursor) {
                    Some(settings::Row::File { path, .. }) => {
                        self.step(now, Action::EditFile(path.to_string_lossy().into_owned()));
                    }
                    Some(settings::Row::Machines) => {
                        self.step(now, Action::Open(Popup::Machines));
                    }
                    Some(settings::Row::Reveal(dir)) => {
                        if let Some(reveal) = self.reveal {
                            reveal(&dir);
                        }
                        self.revealed.push(dir);
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }

    /// The picker's "earlier" row: it opens again with its quiet spaces unfolded (or folded),
    /// its query kept and its cursor still on that row.
    fn toggle_earlier(&mut self, cursor: usize, query: String) {
        let earlier = !self.picker_earlier;
        let field = self.popup_field.clone();
        self.step(self.now, Action::Open(Popup::Picker));
        self.picker_earlier = earlier;
        self.popup_field = field;
        if !query.is_empty() {
            self.step(self.now, Action::Popup(PopupAction::Query(query)));
        }
        self.relist(false);
        self.step(self.now, Event::PopupCursor(cursor));
        self.relist(false);
    }

    /// A press on row `i` of the open list or menu: the cursor goes there, then it is chosen.
    pub fn pick_row(&mut self, i: usize, tx: &mut Tx) {
        // The row drawn is the row picked, even if the rows changed since the model last heard.
        self.relist(false);
        self.step(tx.clock(), Event::PopupCursor(i));
        self.act(Action::Popup(PopupAction::Choose), tx);
    }

    /// A press on row `i` of the machine filter: the cursor goes there, and its machine shows or
    /// hides; the filter stays open.
    pub fn toggle_row(&mut self, i: usize, tx: &mut Tx) {
        self.relist(false);
        self.step(tx.clock(), Event::PopupCursor(i));
        self.act(Action::Popup(PopupAction::Toggle), tx);
    }

    /// The machine filter's choice: shared `dotfiles.agents.hidden-machines`, `null` when
    /// nothing is hidden, as the mod stores it.
    pub fn set_hidden_machines(&mut self, hidden: std::collections::BTreeSet<String>) {
        let value = if hidden.is_empty() {
            Value::Null
        } else {
            json!(hidden)
        };
        self.share(agents::HIDDEN_MACHINES_KEY, value);
        self.redraw = true;
    }

    /// A machine call answered: a toast says how it went; a failed add explains itself in the
    /// add dialog instead, and a working one empties its field.
    fn machine_answered(
        &mut self,
        call: model::machines::MachineCall,
        result: Result<(), herdr_proto::RpcError>,
    ) {
        use model::machines::MachineCall;
        self.machines.busy.remove(call.machine());
        self.redraw = true;
        match (&call, result) {
            (MachineCall::Add(target), Err(error)) => {
                let failure = model::machines::add_failure(target, &error);
                self.machines.failed.insert(target.clone(), failure);
            }
            (_, Err(error)) => {
                let verb = match &call {
                    MachineCall::Add(_) => "add",
                    MachineCall::Connect(_) => "connect to",
                    MachineCall::Rename { .. } => "rename",
                    MachineCall::Remove(_) => "remove",
                };
                self.toast(Toast::new(
                    Level::Error,
                    format!("Couldn't {verb} {}", call.machine()),
                    error.message,
                ));
            }
            (MachineCall::Add(target), Ok(())) => {
                self.toast(Toast::new(Level::Success, call.done(), ""));
                let adding = matches!(self.model.mode(),
                    model::Mode::Popup(PopupState::List(l)) if l.popup == Popup::MachineAdd);
                if adding && self.popup_field.text.trim() == target {
                    self.popup_field = TextEdit::default();
                    self.step(self.now, Action::Popup(PopupAction::Query(String::new())));
                }
            }
            (MachineCall::Connect(_), Ok(())) => {}
            (MachineCall::Rename { machine, to }, Ok(())) => {
                if self.machines.picked.as_ref() == Some(machine) {
                    self.machines.picked = Some(to.clone());
                }
                self.toast(Toast::new(Level::Success, call.done(), ""));
            }
            (_, Ok(())) => self.toast(Toast::new(Level::Success, call.done(), "")),
        }
        self.relist(false);
    }

    /// Shows a toast. One about an agent on a machine the Agents list hides closes at once, so
    /// that agent stays out of view (`cfg/mods/eli-toast/filter.js`).
    pub fn toast(&mut self, toast: Toast) {
        if toast::about_hidden_machine(&toast, &self.shared.hidden_machines()) {
            return;
        }
        let due = self.toasts.push(toast, self.now);
        self.wake_at(due);
        self.redraw = true;
    }

    /// A click on a toast: it goes, then its action runs.
    pub fn click_toast(&mut self, id: u64, tx: &mut Tx) {
        let Some(toast) = self.toasts.dismiss(id) else {
            return;
        };
        self.redraw = true;
        match toast.action {
            Some(action) => self.act(action, tx),
            None => {
                self.pump(tx.clock());
                self.apply_ui(tx);
            }
        }
    }

    /// A toast's Copy button: its command goes to the clipboard and the toast stays.
    pub fn copy_from_toast(&mut self, id: u64, tx: &mut Tx) {
        if let Some(text) = self.toasts.copied(id) {
            self.ui.copy = Some(text);
            self.redraw = true;
            self.apply_ui(tx);
        }
    }

    /// An agent's alert: its toast, unless the person is looking at it.
    fn alert(&mut self, raise: &herdr_shared::Raise) {
        let programs = &self.config.programs;
        let toast = self
            .model
            .alert_toast(raise, |app| programs.of(Some(app), &[]).name);
        if let Some(toast) = toast {
            self.toast(toast);
        }
    }

    /// Starts the terminal a launch makes at the grid its pane will hold, with this window's
    /// colors and cell, as a RESIZE and FACTS would tell them once it's shown. Without a size it
    /// would start at the core's headless 200×120, and another viewer that sizes a pane it
    /// doesn't show from the record (Herdr app does) would answer the program's in-band size
    /// query at 200×120 (`docs/interop.md`). Before the window is laid out there is no grid to
    /// give: the terminal starts headless and its pane's first RESIZE sizes it.
    fn size_run(&self, token: Token, run: &mut TerminalRun) {
        let Some(column) = self.column.filter(|_| self.area.is_some()) else {
            return;
        };
        // The tab area the launched tab will have: the top bar lends by its splits, not by the
        // shown tab's.
        let area = |gaps| self.tab_area_with([column.w, column.h], self.scale, gaps);
        if run.size.is_none()
            && let Some(rect) = self.model.launch_rect(token, area)
        {
            let grid = self.grid_for(rect);
            run.size = Some(InitialSize {
                cols: grid.columns.max(1),
                rows: grid.rows.max(1),
            });
        }
        if run.display.is_none() {
            run.display = Some(self.display());
        }
    }

    fn not_yet(&mut self, action: &Action) {
        self.toast(toast::not_yet(action));
    }

    fn carry_out(&mut self, effect: Effect) {
        match effect {
            Effect::Call { token, mut request } => {
                if let Request::Run(run) = &mut request {
                    self.size_run(token, run);
                }
                self.link.call(token, request)
            }
            Effect::Doc { machine, round } => self.link.doc(machine, round),
            Effect::Focus(focus) => self.ui.focus = Some(focus),
            Effect::WakeAt(at) => {
                self.tick_at = Some(self.tick_at.map_or(at, |t| t.min(at)));
                self.wake_at(at);
            }
            Effect::SaveView => {
                if let Some(home) = &self.home {
                    home.save(VIEW, self.model.saved_view().to_json());
                }
            }
            Effect::App(command) => self.app_command(command),
            Effect::Toast(toast) => self.toast(toast),
            Effect::NotYet(action) => self.not_yet(&action),
            Effect::Machine(call) => {
                let key = call.machine().to_owned();
                if self.machines.busy.contains_key(&key) {
                    return;
                }
                if let model::machines::MachineCall::Add(target) = &call {
                    self.machines.failed.remove(target);
                }
                self.machines.busy.insert(key, call.clone());
                self.link.machine(call);
                self.redraw = true;
            }
            Effect::Clipboard(text) => {
                self.ui.copy = Some(text.clone());
                self.toast(Toast::new(Level::Success, "Copied", text));
            }
            Effect::Open(target) => {
                self.ui.open.push(target);
                self.redraw = true;
            }
            Effect::OpenFor {
                url,
                terminal,
                nonce,
            } => {
                self.ui.open_for.push((url, terminal, nonce));
                self.redraw = true;
            }
            Effect::Terminal { address, command } => self.terminal_command(&address, command),
            // A `do` call's answer that came in a later step: `space.new`'s, once its terminal
            // runs.
            Effect::Answer { id, reply } => {
                if let Some(control) = &mut self.control {
                    control.answer(id, reply);
                }
            }
            Effect::Pick {
                popup: Popup::SortMenu,
                how: Pick::Choose,
                cursor,
                ..
            } => {
                if let Some(sort) = Sort::ALL.get(cursor) {
                    self.set_sort(*sort);
                }
            }
            Effect::Pick {
                popup,
                how,
                cursor,
                query,
            } => self.picked(popup, how, cursor, query),
            Effect::Alert(raise) => self.alert(&raise),
        }
    }

    /// An app command: the window's own are Rune's, the sidebar and the zoom are this state's,
    /// the escape hatch resets the key file, and switching layouts stays on `eli`; hiding is
    /// the macOS menu's.
    fn app_command(&mut self, command: AppCommand) {
        match command {
            AppCommand::Quit | AppCommand::CloseWindow | AppCommand::Maximize => {
                self.ui.window.push(command)
            }
            AppCommand::ToggleSidebar => {
                let before = self.sidebar.shown();
                self.sidebar.hidden = !self.sidebar.hidden;
                self.sidebar_resized(before);
                // Toggled by hand while the jump bar showed it: it stays as toggled.
                self.sidebar.for_jump = false;
                let sort_menu = self.model.mode().popup().and_then(PopupState::popup);
                if self.sidebar.hidden && sort_menu == Some(Popup::SortMenu) {
                    self.step(self.now, Action::Popup(PopupAction::Close));
                }
                self.share(shared::SIDEBAR_HIDDEN_KEY, json!(self.sidebar.hidden));
                self.redraw = true;
            }
            AppCommand::Reset => {
                self.model.set_keymap(model::Keymap::eli());
                match &self.keys {
                    // The file goes aside on the key thread; it says where.
                    Some(keys) => keys.reset(),
                    None => {
                        self.toast(Toast::new(Level::Info, "Keys reset", "Eli's keys are back"))
                    }
                }
            }
            AppCommand::ZoomIn => self.zoom_by(1),
            AppCommand::ZoomOut => self.zoom_by(-1),
            AppCommand::ZoomReset => self.zoom_by(0),
            // macOS's menu hides the app on ⌘H and ⌥⌘H before the window sees them.
            AppCommand::Hide | AppCommand::HideOthers => self.not_yet(&Action::App(command)),
            // `eli` is the only layout, so the next one is `eli` again (as `do layout.switch`).
            AppCommand::LayoutSwitch => {}
            AppCommand::Update => {
                if let Some(toast) = self.updates.update_now() {
                    self.toast(toast);
                }
                self.redraw = true;
            }
        }
    }

    /// What the update checks and installs found: their toasts, and the restart once an update
    /// is installed.
    fn hear_updates(&mut self) {
        for note in self.updates.drain() {
            match note {
                update::Note::Toast(toast) => self.toast(toast),
                update::Note::Restart => self.ui.window.push(AppCommand::Quit),
            }
            self.redraw = true;
        }
    }

    /// `herdr-frontend update` installed a new app: start it once this window has quit, on the
    /// same home and core, and quit.
    fn restart(&mut self) {
        match self.updates.relaunch() {
            Ok(()) => self.ui.window.push(AppCommand::Quit),
            Err(why) => self.toast(Toast::new(Level::Error, "Can't restart", why)),
        }
    }

    /// What the key file's thread found.
    fn hear_keys(&mut self) {
        let Some(keys) = &self.keys else { return };
        let news: Vec<Loaded> = std::iter::from_fn(|| keys.next()).collect();
        for loaded in news {
            match loaded {
                Loaded::Keys(keymap) => {
                    self.model.set_keymap(keymap);
                    self.keys_problem = None;
                    self.redraw = true;
                }
                Loaded::Bad(why) => {
                    self.keys_problem = Some(why.clone());
                    self.toast(Toast::new(Level::Error, "keys.json can't be used", why))
                }
                Loaded::Reset(Ok(aside)) => self.toast(Toast::new(
                    Level::Info,
                    "Keys reset",
                    format!("Eli's keys are back; yours are in {aside}"),
                )),
                Loaded::Reset(Err(why)) => self.toast(Toast::new(
                    Level::Info,
                    "Keys reset",
                    format!("Eli's keys are back ({why})"),
                )),
            }
        }
    }

    fn wake_at(&mut self, at: f64) {
        self.ui.wake = Some(self.ui.wake.map_or(at, |w| w.min(at)));
    }

    /// A `terminal` key binding's action, or another command for a terminal's view.
    fn terminal_command(&mut self, address: &str, command: TerminalCommand) {
        if command == TerminalCommand::Action(TerminalAction::Search) {
            self.open_find(address);
            return;
        }
        let Some(viewer) = self.viewers.get(address) else {
            return;
        };
        match command {
            // `send:` bindings: the text as it is (`alt-left` is `ESC b`).
            TerminalCommand::Action(TerminalAction::Send(text)) => {
                viewer.terminal.input(text.into_bytes())
            }
            TerminalCommand::Action(TerminalAction::Paste) => self.ui.paste.push(address.into()),
            // The selection, or with none, Cmd+C itself for the program.
            TerminalCommand::Action(TerminalAction::Copy) => {
                viewer.terminal.copy(Some(terminal::KeyEvent {
                    unshifted: Some('c'),
                    ..terminal::KeyEvent::press(GHOSTTY_KEY_C, terminal::Mods::SUPER)
                }))
            }
            // The clipboard's image, once it's read.
            TerminalCommand::Action(TerminalAction::PasteImage) => {
                self.ui.paste_image.push(address.into())
            }
            TerminalCommand::Action(TerminalAction::SelectAll) => viewer.terminal.select_all(),
            TerminalCommand::Action(TerminalAction::Search) => {}
            // Copy mode runs on the terminal's own buffer, on its worker; a yank comes back as
            // `Output::Selection`, for the clipboard.
            TerminalCommand::CopyStart => viewer.terminal.copy_mode_start(),
            TerminalCommand::Copy(command) => viewer.terminal.copy_mode(command),
            TerminalCommand::CopyEnd => viewer.terminal.copy_mode_end(),
        }
    }

    /// The surface terminal `address` is in front on, as the pane handlers name it: [`PEEK`]
    /// while it's peeked, else its pane.
    fn surface_of(&self, address: &str) -> Option<String> {
        if self.model.peeked() == Some(address) {
            Some(PEEK.to_owned())
        } else {
            self.model.world().pane_of(address)
        }
    }

    /// `cmd-f`: the terminal's find bar opens with the keyboard in its field, over the peek
    /// while it's peeked, else over its pane. Its query is the one it had, selected on reopening
    /// so typing replaces it, and searched again.
    fn open_find(&mut self, address: &str) {
        let Some(pane) = self.surface_of(address) else {
            return;
        };
        let Some(viewer) = self.viewers.get_mut(address) else {
            return;
        };
        let bar = viewer.find.get_or_insert_with(FindBar::default);
        if !bar.open {
            bar.open = true;
            bar.edit.anchor = 0;
            bar.edit.focus = bar.edit.text.len();
        }
        viewer.terminal.find(bar.edit.text.clone());
        self.ui.focus_key = Some(crate::view::find::field_key(&pane));
        self.redraw = true;
    }

    /// The find field's text changed: the terminal searches for it.
    pub fn find_typed(&mut self, address: &str, tx: &mut Tx) {
        if let Some(viewer) = self.viewers.get(address)
            && let Some(bar) = &viewer.find
        {
            viewer.terminal.find(bar.edit.text.clone());
        }
        self.after_input(tx);
    }

    /// Puts `query` in a terminal's find bar, as if typed, and searches for it: scenes.
    pub fn search(&mut self, address: &str, query: &str) {
        if let Some(viewer) = self.viewers.get_mut(address) {
            let bar = viewer.find.get_or_insert_with(FindBar::default);
            bar.edit = TextEdit::new(query);
            viewer.terminal.find(query);
        }
        self.redraw = true;
    }

    /// Enter (up into history) or Shift+Enter (back down) in the find bar, or its arrows. The
    /// keyboard stays in the field.
    pub fn find_next(&mut self, address: &str, back: bool, tx: &mut Tx) {
        if let Some(viewer) = self.viewers.get(address)
            && viewer
                .find
                .as_ref()
                .is_some_and(|b| b.open && !b.edit.text.is_empty())
        {
            viewer.terminal.find_next(back);
        }
        self.after_input(tx);
    }

    /// Escape in the find field, or its ×: the bar and its hits go, and the keyboard goes back
    /// to the terminal. The query stays for the next `cmd-f`.
    pub fn close_find(&mut self, address: &str, tx: &mut Tx) {
        let Some(viewer) = self.viewers.get_mut(address) else {
            return;
        };
        if let Some(bar) = &mut viewer.find {
            bar.open = false;
        }
        viewer.terminal.find("");
        if let Some(pane) = self.surface_of(address) {
            self.ui.focus_key = Some(surface_key(&pane));
        }
        self.redraw = true;
        self.after_input(tx);
    }

    /// The find field's text, for Rune to edit.
    pub fn find_edit(&mut self, address: &str) -> &mut TextEdit {
        match self.viewers.get_mut(address).and_then(|v| v.find.as_mut()) {
            Some(bar) => &mut bar.edit,
            None => &mut self.spare_edit,
        }
    }

    /// A URL or local path for the system's opener: Rune opens `http:`, `https:` and `mailto:`
    /// links and local paths; other schemes it refuses, and a toast says so. Headless runs and
    /// tests open nothing (Rune keeps the requests).
    fn open_externally(&mut self, target: &str, tx: &mut Tx) {
        let refused = if model::links::has_scheme(target) {
            tx.open_url(target).map_err(|e| e.to_string())
        } else {
            tx.open_path(target).map_err(|e| e.to_string())
        };
        if let Err(why) = refused {
            self.toast(Toast::new(Level::Warning, "Can't open the link", why));
        }
    }

    /// Opens a link a program asked for on this device (`herdr.open_url`), and answers
    /// `herdr.opened` once the system took it ([`model::Model::link_opened`]). One the opener
    /// refuses (a scheme it doesn't open) or fails to open gets no answer, so `horde-open` says
    /// nothing opened it, and the window says why.
    fn open_for(&mut self, url: &str, terminal: String, nonce: String, tx: &mut Tx) {
        let asked = tx.open_url_then(url, move |s: &mut State, result, _| match result {
            Ok(()) => {
                let answer = s.model.link_opened(&terminal, &nonce);
                s.carry_out(answer);
            }
            Err(why) => s.toast(Toast::new(
                Level::Warning,
                "Can't open the link",
                why.to_string(),
            )),
        });
        if let Err(why) = asked {
            self.toast(Toast::new(
                Level::Warning,
                "Can't open the link",
                why.to_string(),
            ));
        }
    }

    /// Hands the focus, the window commands, the clipboard and the wakes asked for to Rune.
    fn apply_ui(&mut self, tx: &mut Tx) {
        self.ios_native_popups();
        match self.ui.focus.take() {
            Some(Focus::Pane(pane)) => tx.focus_when_shown(pane_key(&pane), false),
            Some(Focus::Popup) => {
                tx.focus_when_shown(crate::view::popup::focus_key(self.model.mode()), false)
            }
            Some(Focus::Peek) => tx.focus_when_shown(PEEK_KEY, false),
            Some(Focus::None) | None => {}
        }
        if let Some(key) = self.ui.focus_key.take() {
            tx.focus_when_shown(key, false);
        }
        for target in std::mem::take(&mut self.ui.open) {
            self.open_externally(&target, tx);
        }
        for (url, terminal, nonce) in std::mem::take(&mut self.ui.open_for) {
            self.open_for(&url, terminal, nonce, tx);
        }
        for command in std::mem::take(&mut self.ui.window) {
            match command {
                AppCommand::Quit => tx.quit(),
                AppCommand::CloseWindow => tx.close_window(),
                AppCommand::Maximize => tx.toggle_maximized(),
                _ => {}
            }
        }
        // Rune has no clipboard on iOS: the host copies and pastes through UIPasteboard.
        if let Some(ios) = self.ios.as_mut() {
            if let Some(text) = self.ui.copy.take() {
                ios.requests.push(crate::ios::Request::Copy(text));
            }
            for address in std::mem::take(&mut self.ui.paste_image) {
                ios.requests.push(crate::ios::Request::PasteImage(address));
            }
            for address in std::mem::take(&mut self.ui.paste) {
                ios.requests.push(crate::ios::Request::Paste(address));
            }
        }
        if let Some(text) = self.ui.copy.take() {
            tx.copy(text);
        }
        for address in std::mem::take(&mut self.ui.paste_image) {
            tx.read_clipboard(move |s: &mut State, content, tx| {
                s.paste_image(&address, content.image());
                s.after_input(tx);
            });
        }
        for address in std::mem::take(&mut self.ui.paste) {
            tx.read_clipboard(move |s: &mut State, content, tx| {
                s.paste_content(&address, content);
                s.after_input(tx);
            });
        }
        if let Some(at) = self.ui.wake.take() {
            tx.wake_at(at);
        }
        if let Some((list, row)) = self.ui.reveal.take() {
            tx.scroll_into_view_in(list, row);
        }
        let shown = self.model.shown_tab().map(|t| t.id.clone());
        if shown != self.tab_revealed {
            if let Some(ios) = self.ios.as_mut() {
                ios.strip_coast = None;
            }
            if let Some(tab) = &shown {
                tx.scroll_into_view_in(crate::view::tabs::SCROLL, tab_key(tab));
            }
            self.tab_revealed = shown;
        }
        for key in self.ui.keys.drain(..) {
            tx.send_key(key);
        }
    }

    /// Drains the core and the terminals and keeps the viewers and their sizes right. True when
    /// something on screen changed.
    pub fn pump(&mut self, now: f64) -> bool {
        self.now = self.now.max(now);
        let now = self.now;
        let mut changed = false;
        if let Some(config) = self.watcher.as_ref().and_then(ConfigWatcher::latest) {
            self.configure(config);
            changed = true;
        }
        if let Some(due) = self.tick_at
            && now >= due
        {
            self.tick_at = None;
            self.step(now, Event::Tick);
        }
        self.hear_keys();
        self.hear_updates();
        // Centered faces another thread made: the face is made again to draw from them.
        if self.centered.borrow_mut().take_built() {
            *self.face.borrow_mut() = None;
            changed = true;
        }
        if self.machines.take_hosts() {
            self.redraw = true;
            self.relist(false);
        }
        if self.toasts.expire(now) {
            self.redraw = true;
        }
        self.show_sends();
        if let Some(due) = self.toasts.next_due() {
            self.wake_at(due);
        }
        // Before the link, so a fake core answers the calls a `do` made in this same pump.
        changed |= self.drain_control(now);
        // A fake core answers on the next poll, so keep going until it is quiet.
        for _ in 0..64 {
            let mut news = Vec::new();
            self.link.poll(&mut news);
            if news.is_empty() {
                break;
            }
            changed = true;
            for item in news {
                self.hear(now, item);
            }
        }
        changed |= self.rebar();
        changed |= self.keep_viewers();
        changed |= self.fit(now);
        changed |= self.drain_terminals();
        changed |= self.place_grids();
        changed |= self.refresh_agents(now);
        // The rings' layers came, or a scroll that held the rings in Rune stopped: the view lays
        // out their boxes again.
        if crate::spinners::became_ready() {
            self.native_spinners = true;
            changed = true;
        }
        changed |= self.take_rings_due_back();
        changed | std::mem::take(&mut self.redraw)
    }

    /// Builds the Agents list again when something it reads changed or its times are due, and
    /// publishes what changed: the order to the model, the order and space colors to the shared
    /// state, the times to the home. True when the list on screen changed.
    fn refresh_agents(&mut self, now: f64) -> bool {
        if now >= self.agents_refresh_at {
            self.agents_stale = true;
        }
        if !self.agents_stale {
            return false;
        }
        self.agents_stale = false;
        let hidden = self.shared.hidden_machines();
        let colors = self.shared.space_colors();
        let sort_value = self.shared.str(agents::SORT_KEY).map(str::to_owned);
        let programs = &self.config.programs;
        let program = |t: &herdr_proto::Terminal| {
            let p = programs.of_terminal(t);
            agents::Program {
                key: p.key,
                name: p.name,
                agent: p.agent,
            }
        };
        let input = agents::Input {
            sort: self.shared.sort(),
            sort_value: sort_value.as_deref(),
            hidden_machines: &hidden,
            space_colors: &colors,
            now_ms: wall_ms(),
            program: &program,
            peeked: self.model.peeked(),
        };
        let list = self.agents.build(&self.model, &input);
        if let Some(kept) = &list.space_colors {
            self.share(agents::SPACE_COLORS_KEY, json!(kept));
        }
        if self.model.listed() && self.shared.get(agents::ORDER_KEY) != Some(&list.published) {
            self.share(agents::ORDER_KEY, list.published.clone());
        }
        if std::mem::take(&mut self.agents.dirty)
            && let Some(home) = &self.home
        {
            home.save(shared::TIMES, shared::times_json(&self.agents.changed));
        }
        let publish = list.rows_order != self.list.rows_order || list.nav != self.list.nav;
        let changed = list != self.list;
        self.list = list;
        if publish {
            let (rows, order) = (self.list.rows_order.clone(), self.list.nav.clone());
            self.step(self.now, Event::AgentOrder { rows, order });
            // Publishing changes nothing the list reads.
            self.agents_stale = false;
        }
        // The PR finder lists from it: its rows are counted again.
        if changed && self.model.mode().popup().and_then(PopupState::popup) == Some(Popup::PrFinder)
        {
            self.relist(false);
            self.agents_stale = false;
        }
        // The times say minutes: build again in 30 s while the sidebar shows them.
        if !self.sidebar.hidden {
            self.agents_refresh_at = now + agents::REFRESH_EVERY;
            self.wake_at(self.agents_refresh_at);
        } else {
            self.agents_refresh_at = f64::INFINITY;
        }
        changed
    }

    /// Sets a shared key and saves the file when it changed.
    pub fn share(&mut self, key: &str, value: Value) {
        if self.shared.set(key, value) {
            shared::save(self.home.as_ref(), &self.shared);
            self.agents_stale = true;
        }
    }

    /// The sort menu's pick: shared `agents.sort`.
    pub fn set_sort(&mut self, sort: Sort) {
        self.share(agents::SORT_KEY, json!(sort.as_str()));
        self.redraw = true;
    }

    /// Folds or unfolds an agent's sub-agents.
    pub fn fold(&mut self, address: &str, tx: &mut Tx) {
        self.agents.toggle_fold(address);
        self.agents_stale = true;
        self.pump(tx.clock());
        self.apply_ui(tx);
    }

    /// A drag of the sidebar's edge: its width follows the pointer between 200 and 600 pt, and
    /// is kept when the drag ends (put back when it's cancelled).
    pub fn drag_sidebar(&mut self, drag: &rune::Drag) {
        let from = *self.sidebar.dragged_from.get_or_insert(self.sidebar.width);
        let was = self.sidebar.shown();
        match drag.phase {
            rune::Phase::Up if drag.cancelled() => self.sidebar.width = from,
            _ => self.sidebar.width = shared::clamp_sidebar(from + drag.dx),
        }
        self.sidebar_resized(was);
        if drag.phase == rune::Phase::Up {
            self.sidebar.dragged_from = None;
            let width = self.sidebar.width;
            self.share(shared::SIDEBAR_PX_KEY, json!(width));
        }
        self.redraw = true;
    }

    /// Runs the requests the control socket took (`ls`, `status`, `do`) through the model, and
    /// carries out their effects. True when any came in.
    fn drain_control(&mut self, now: f64) -> bool {
        if self.control.is_none() {
            return false;
        }
        let facts = self.window_status();
        let Some(control) = &mut self.control else {
            return false;
        };
        let before = self.model.mode().clone();
        let Some(fx) = control.drain(&mut self.model, now, &facts) else {
            return false;
        };
        let probes = control.take_probes();
        if control.take_raise() {
            self.window.raise();
        }
        let restart = control.take_restart();
        self.agents_stale = true;
        for effect in fx.list {
            self.carry_out(effect);
        }
        // A `do` can open a popup or copy mode as a key does, and change what a list shows.
        if *self.model.mode() != before {
            self.mode_changed(&before);
        }
        self.relist(false);
        for probe in probes {
            self.probe(probe);
        }
        if restart {
            self.restart();
        }
        true
    }

    /// Answers a harness request (`crate::e2e`): keys go out with the next handler's `Tx`.
    fn probe(&mut self, probe: Probe) {
        let cmd = &probe.cmd;
        let reply = if cmd.get("tree").is_some() {
            self.tap
                .as_ref()
                .and_then(Tap::tree)
                .unwrap_or_else(|| json!({ "error": "the window has drawn no frame yet" }))
        } else if cmd.get("window").is_some() {
            json!({ "window": self.window.window_number(), "pid": std::process::id() })
        } else {
            match e2e::key_events(cmd) {
                Ok(keys) => {
                    self.ui.keys.extend(keys);
                    // Delivered after the frame's handler; a waker makes sure one runs.
                    if let Some(waker) = &self.waker {
                        waker();
                    }
                    json!({ "ok": true })
                }
                Err(e) => json!({ "error": e }),
            }
        };
        probe.answer(reply);
    }

    /// Serves the end-to-end harness's requests (`crate::e2e`), with `tap` keeping the drawn
    /// frames' trees. Call before setup, where the socket opens.
    pub fn serve_harness(&mut self, tap: Tap) {
        self.tap = Some(tap);
    }

    /// Serves the control socket in the home, if there is one: the CLI's `ls | do | status`
    /// (`docs/cli.md`). Another window already serving it keeps it; this one goes on without.
    fn serve(&mut self, waker: rune::Waker) {
        let Some(home) = &self.home else { return };
        // The iOS app has no command line to answer (`docs/ios.md`).
        if self.control.is_some() || self.ios.is_some() {
            return;
        }
        match Control::listen(home.state().join(control::SOCKET), move || waker()) {
            Ok(control) if self.tap.is_some() => self.control = Some(control.with_probes()),
            Ok(control) => self.control = Some(control),
            Err(e) => eprintln!("horde: not serving ls, do and status: {e}"),
        }
    }

    /// The control socket's path, while the window serves it.
    pub fn control_socket(&self) -> Option<&std::path::Path> {
        self.control.as_ref().map(Control::path)
    }

    fn hear(&mut self, now: f64, news: News) {
        match news {
            News::Connected(hello) => {
                self.status = Status::Connected;
                for viewer in self.viewers.values_mut() {
                    viewer.attach = Attach::Want { fresh: true };
                }
                self.step(now, Event::Connected);
                if let Some(hello) = &hello {
                    self.step(now, Event::Core(hello.core.clone()));
                }
                self.hello = hello;
            }
            News::Machine { call, result } => self.machine_answered(call, result),
            News::Lost(why) => self.lost(why),
            News::Unavailable(why) => self.status = Status::Down(why),
            News::Sending { id, sent, total } => self.sending(id, sent, total),
            News::Put {
                id,
                address,
                paths,
                failed,
            } => self.sent(id, &address, &paths, &failed),
            News::Sizes(sizes) => {
                for (address, cols, rows) in sizes {
                    if let Some(viewer) = self.viewers.get_mut(&address) {
                        viewer.heard.push((cols.max(1), rows.max(1)));
                    }
                }
            }
            News::Event(event) => {
                self.step(now, event);
            }
            News::Restarted(addresses) => {
                for address in addresses {
                    if let Some(viewer) = self.viewers.get_mut(&address) {
                        viewer.attach = Attach::Want { fresh: true };
                    }
                }
            }
            News::Attached { address, result } => {
                let Some(viewer) = self.viewers.get_mut(&address) else {
                    return;
                };
                if viewer.attach != Attach::Attaching {
                    return;
                }
                (viewer.attach, viewer.automatic_input) = match result {
                    Ok(attachment) => (Attach::Attached, attachment.caps.automatic_input),
                    Err(_) => (Attach::Failed, false),
                };
                // A new stream has told the core nothing yet.
                viewer.told_facts = None;
                viewer.told_grid = None;
                viewer.taken.clear();
                viewer.focus_sent = false;
                if self.in_use.as_deref() == Some(address.as_str()) {
                    self.in_use = None;
                }
            }
            News::Ended { address, reason } => {
                if let Some(viewer) = self.viewers.get_mut(&address) {
                    viewer.attach = match reason {
                        Some(_) => Attach::Ended,
                        None => Attach::Want { fresh: true },
                    };
                    viewer.focus_sent = false;
                    viewer.told_grid = None;
                    viewer.taken.clear();
                }
                if self.in_use.as_deref() == Some(address.as_str()) {
                    self.in_use = None;
                }
                if let Some(reason) = reason {
                    self.step(now, Event::StreamClosed { address, reason });
                }
            }
        }
    }

    /// The panes on screen, where they sit in the tab area, and their terminals.
    pub fn shown_panes(&self) -> Vec<(String, model::Rect, Option<String>)> {
        let world = self.model.world();
        self.model
            .pane_rects()
            .into_iter()
            .map(|(pane, rect)| {
                let address = world.address_of(&pane).map(str::to_owned);
                (pane, rect, address)
            })
            .collect()
    }

    /// Makes viewers for the terminals the shown tab draws, attaches those waiting, and drops
    /// viewers whose terminal left the layout or ended.
    fn keep_viewers(&mut self) -> bool {
        let mut changed = false;
        let focused = self.model.focused_pane();
        let peeked = self.model.peeked().map(str::to_owned);
        if let Some(address) = &peeked
            && !self.viewers.contains_key(address)
            && let Some(record) = self.model.world().terminal(address)
        {
            let (cols, rows) = (record.cols.max(1), record.rows.max(1));
            let mut viewer = self.viewer(address, cols, rows);
            viewer.key = PEEK_KEY.to_owned();
            self.viewers.insert(address.clone(), viewer);
            changed = true;
        }
        for (pane, _, address) in self.shown_panes() {
            let Some(address) = address else { continue };
            let Some(record) = self.model.world().terminal(&address) else {
                continue;
            };
            if !self.model.world().is_live(&address) {
                continue;
            }
            let (cols, rows) = (record.cols.max(1), record.rows.max(1));
            if !self.viewers.contains_key(&address) {
                let viewer = self.viewer(&address, cols, rows);
                self.viewers.insert(address.clone(), viewer);
                changed = true;
            }
            let active = self.window_active;
            let viewer = self.viewers.get_mut(&address).expect("made above");
            let key = pane_key(&pane);
            // Behind the peek, or while a popup or copy mode holds the keyboard, the focused pane
            // doesn't show focus: its cursor goes hollow, as Herdr app's does under an overlay
            // (copy mode draws its own cursor solid).
            let has_focus = active
                && peeked.is_none()
                && !self.model.mode().holds_keyboard()
                && focused.as_deref() == Some(pane.as_str());
            if viewer.key != key || viewer.focused != has_focus {
                viewer.key = key;
                viewer.focused = has_focus;
                if let Some(p) = &mut viewer.pane {
                    p.key = viewer.key.clone();
                    p.focused = has_focus;
                }
                changed = true;
            }
        }
        let world = self.model.world();
        let gone: Vec<String> = self
            .viewers
            .keys()
            .filter(|a| {
                (world.pane_of(a).is_none() && peeked.as_ref() != Some(*a)) || !world.is_live(a)
            })
            .cloned()
            .collect();
        for address in gone {
            if let Some(viewer) = self.viewers.remove(&address)
                && matches!(viewer.attach, Attach::Attaching | Attach::Attached)
            {
                self.link.detach(&address);
            }
            if self.in_use.as_deref() == Some(address.as_str()) {
                self.in_use = None;
            }
            changed = true;
        }
        if self.status == Status::Connected && !self.paused {
            let display = self.display();
            for viewer in self.viewers.values_mut() {
                let Attach::Want { fresh } = viewer.attach else {
                    continue;
                };
                let (cols, rows, ..) = viewer.vt;
                viewer.attach = Attach::Attaching;
                self.link.attach(
                    TerminalAttach {
                        terminal: viewer.address.clone(),
                        cols,
                        rows,
                        history: HISTORY,
                        display: Some(display.clone()),
                        resumed: true,
                        ..Default::default()
                    },
                    viewer.terminal.writer(),
                    fresh,
                );
            }
        }
        changed
    }

    fn viewer(&self, address: &str, cols: u16, rows: u16) -> Viewer {
        let cell = self.face(self.scale).metrics.cell_size();
        let waker = self
            .waker
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(|| {}));
        let urgent = self.urgent_waker.clone().unwrap_or_else(|| waker.clone());
        let terminal = Terminal::spawn_urgent(
            terminal::Config {
                cols,
                rows,
                cell_width: cell.width,
                cell_height: cell.height,
                theme: self.theme.clone(),
                option_as_alt: self.option_as_alt,
                ..terminal::Config::default()
            },
            waker,
            urgent,
        );
        Viewer {
            address: address.to_owned(),
            terminal,
            pane: None,
            key: String::new(),
            focused: false,
            attach: Attach::Want { fresh: false },
            vt: (cols, rows, cell.width, cell.height),
            core: (cols, rows),
            taken: Vec::new(),
            heard: Vec::new(),
            told_facts: None,
            told_grid: None,
            sized: false,
            resized_at: f64::NEG_INFINITY,
            reasserts: Vec::new(),
            moved: false,
            focus_sent: false,
            automatic_input: false,
            preedit: None,
            find: None,
            wheel: 0.0,
            scrolls: VecDeque::new(),
            hovering_link: false,
            pastes_due: 0,
            held: Vec::new(),
            owner_held: Vec::new(),
        }
    }

    /// The colors and cell this window reports (FACTS, and the attach's `display`).
    pub fn display(&self) -> Display {
        let cell = self.face(self.scale).metrics.cell_size();
        let hex =
            |c: Option<terminal::Rgb>| c.map(|c| format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b));
        Display {
            fg: hex(self.theme.foreground),
            bg: hex(self.theme.background),
            cursor: hex(self
                .look
                .cursor
                .or(self.theme.cursor)
                .or(self.theme.foreground)),
            cell: Some([cell.width, cell.height]),
            ..Default::default()
        }
    }

    /// The whole device pixels in `points` at the window's scale. A pane the layout made a
    /// whole number of cells wide is that many cells of pixels, though the float product may
    /// fall a hair short of it.
    fn px(&self, points: f32) -> u32 {
        (points * self.scale + 1e-3).floor().max(0.0) as u32
    }

    /// The grid a pane of `rect` points holds at the window's scale.
    pub fn grid_for(&self, rect: model::Rect) -> GridSize {
        let cell = self.face(self.scale).metrics.cell_size();
        Size::new(
            ScreenSize {
                width: self.px(rect.w),
                height: self.px(rect.h),
            },
            cell,
            Padding::default(),
            PaddingBalance::False,
        )
        .report()
        .grid
    }

    /// Keeps each local terminal at the core's grid, lets every terminal drawn in the window in
    /// front take its pane's size, and gives the one the keyboard is in FOCUS(1).
    fn fit(&mut self, now: f64) -> bool {
        let cell = self.face(self.scale).metrics.cell_size();
        for viewer in self.viewers.values_mut() {
            let Some(record) = self.model.world().terminal(&viewer.address) else {
                continue;
            };
            viewer.follow((record.cols.max(1), record.rows.max(1)), cell);
        }

        let in_use = self
            .window_active
            .then(|| self.model.keyboard_terminal().map(str::to_owned))
            .flatten()
            .filter(|a| {
                self.viewers
                    .get(a)
                    .is_some_and(|v| v.attach == Attach::Attached)
            });
        // The terminal that just became the one in use: focus moved to its pane, the window
        // came to the front with it focused, or a tab or space switch showed it focused.
        let mut reassert = None;
        if self.in_use != in_use {
            if let Some(old) = self.in_use.take()
                && let Some(viewer) = self.viewers.get_mut(&old)
            {
                if viewer.focus_sent && viewer.attach == Attach::Attached {
                    self.link.send(&old, Out::Focus(false));
                }
                viewer.focus_sent = false;
                // A pane that isn't in use doesn't re-assert for its program's enable.
                viewer.reasserts.clear();
            }
            reassert.clone_from(&in_use);
            self.in_use = in_use;
        } else if let Some(address) = &self.in_use
            && let Some(viewer) = self.viewers.get_mut(address)
            && viewer.reasserts.first().is_some_and(|&at| now >= at)
        {
            // Its program turned in-band size reports on a moment ago, and the other viewers
            // have answered by now. One that took the size meanwhile (Herdr app attached or
            // refit it) keeps it, as it does with no real use: its answer is at the pty's grid.
            viewer.reasserts.retain(|&at| now < at);
            if viewer.moved {
                viewer.reasserts.clear();
            }
            if let Some(&next) = viewer.reasserts.first() {
                self.ui.wake = Some(self.ui.wake.map_or(next, |w| w.min(next)));
            }
            if !viewer.moved {
                reassert = Some(address.clone());
            }
        }

        // Every terminal drawn in the window in front holds its pane's grid. None does while the
        // window is in the background.
        let shown: Vec<(String, GridSize)> = if self.window_active {
            self.model
                .visible_terminals()
                .into_iter()
                .filter(|a| {
                    self.viewers
                        .get(a)
                        .is_some_and(|v| v.attach == Attach::Attached)
                })
                .filter_map(|a| {
                    let grid = self.grid_for(self.rect_of(&a)?);
                    Some((a, grid))
                })
                .collect()
        } else {
            Vec::new()
        };
        for (address, viewer) in &mut self.viewers {
            if viewer.sized && !shown.iter().any(|(a, _)| a == address) {
                viewer.sized = false;
                // It takes the size again when it's drawn in front again.
                viewer.told_grid = None;
            }
        }
        let display = self.display();
        // The `herdr.owner` writes for the sizes this window takes ([`State::own`]).
        let mut claims = Vec::new();
        for (address, grid) in shown {
            let viewer = self.viewers.get_mut(&address).expect("attached above");
            viewer.sized = true;
            if viewer.told_facts.as_ref() != Some(&display) {
                self.link.send(&address, Out::Facts(display.clone()));
                viewer.told_facts = Some(display.clone());
            }
            // Focusing a pane re-asserts this window's size for it, as Herdr app's focus and
            // mouse-down do: RESIZE even at the grid told last, so the core takes it back from
            // any other viewer, and the in-band size report again for a program with mode 2048
            // on. Such a program ignores SIGWINCH and lays out at the last report it heard,
            // which may be another viewer's at that viewer's grid (`docs/interop.md`). The
            // pane in use does the same a moment after its program turns that mode on.
            let reasserting = reassert.as_deref() == Some(address.as_str());
            if reasserting {
                viewer.told_grid = None;
            }
            if viewer.told_grid != Some(grid) {
                let due = viewer.resized_at + RESIZE_EVERY;
                if viewer.told_grid.is_some() && now < due {
                    self.ui.wake = Some(self.ui.wake.map_or(due, |w| w.min(due)));
                } else {
                    // The terminal first, so it's at the new grid before any output for it.
                    let before = viewer.vt;
                    viewer.take(grid, cell);
                    claims.extend(self.model.claim(&address));
                    self.link.send(
                        &address,
                        Out::Resize {
                            cols: grid.columns,
                            rows: grid.rows,
                        },
                    );
                    // A terminal that moved sent its report from inside the resize; one that
                    // didn't sends it now, after the RESIZE.
                    if reasserting && viewer.vt == before {
                        viewer.terminal.report_size();
                    }
                    viewer.told_grid = Some(grid);
                    viewer.moved = false;
                    viewer.resized_at = now;
                }
            }
        }
        for claim in claims {
            self.carry_out(claim);
        }
        if let Some(address) = self.in_use.clone()
            && let Some(viewer) = self.viewers.get_mut(&address)
            && !viewer.focus_sent
            && viewer.told_grid.is_some()
        {
            self.link.send(&address, Out::Focus(true));
            viewer.focus_sent = true;
            self.own(&address);
        }
        false
    }

    /// This window takes `address`'s size: RESIZE, typing or FOCUS(1) goes out on its stream.
    /// When the terminal's `herdr.owner` names another window, or none, it's labelled with this
    /// one's ([`model::Model::claim`]), and this window's typing for it waits for that write to
    /// answer ([`State::send_data`]), so a program that opens a link the typing asked for finds
    /// this window named (`docs/cli.md` "Opening a link where you are").
    fn own(&mut self, address: &str) {
        if let Some(claim) = self.model.claim(address) {
            self.carry_out(claim);
        }
    }

    /// Sends the input held for each terminal whose `herdr.owner` write answered (or failed:
    /// typing never waits on a label for longer than that).
    fn send_owner_held(&mut self) {
        let ready: Vec<(String, Vec<Vec<u8>>)> = self
            .viewers
            .iter_mut()
            .filter(|(a, v)| !v.owner_held.is_empty() && !self.model.claiming(a))
            .map(|(a, v)| (a.clone(), std::mem::take(&mut v.owner_held)))
            .collect();
        for (address, inputs) in ready {
            for bytes in inputs {
                self.link.send(&address, Out::Input(bytes));
            }
            if let Some(viewer) = self.viewers.get(&address) {
                latency::mark(latency::Stage::Sent, viewer.terminal.id());
            }
        }
    }

    /// Puts each drawn grid's rows where the pane's own grid has them: the pixels the pane's
    /// height doesn't fill with whole rows go above the grid, which stays at the pane's left. So
    /// a grid at the pane's size has its bottom row on the pane's bottom edge, and one at another
    /// size (another viewer holds it, or a resize hasn't landed) starts at the same row, so
    /// nothing jumps when the resize lands.
    ///
    /// It goes by the rects the view draws the panes at, laid out or not yet: unlike a RESIZE,
    /// drawing on the first frame's estimate takes nothing.
    fn place_grids(&mut self) -> bool {
        let face = self.face(self.scale);
        let peeked = self.model.peeked().map(str::to_owned);
        let mut drawn: Vec<(String, f32)> = self
            .shown_panes()
            .into_iter()
            .filter_map(|(_, rect, address)| Some((address?, rect.h)))
            .filter(|(address, _)| peeked.as_ref() != Some(address))
            .collect();
        if let (Some(address), Some(area)) = (peeked, self.peek_area) {
            drawn.push((address, area.h));
        }
        let mut changed = false;
        for (address, h) in drawn {
            let Some(pane) = self.viewers.get_mut(&address).and_then(|v| v.pane.as_mut()) else {
                continue;
            };
            let top = crate::view::terminal::top_padding(h, &face);
            if pane.padding.top != top {
                pane.padding.top = top;
                changed = true;
            }
        }
        changed
    }

    /// Sends what the terminals encoded (replies as AUTOMATIC_INPUT, typing as DATA) and shows
    /// the shown terminals' new snapshots.
    fn drain_terminals(&mut self) -> bool {
        self.send_owner_held();
        let shown: Vec<String> = self.model.visible_terminals();
        let mut changed = false;
        let mut links = Vec::new();
        // Which terminals answered a click on a link, and whether they took it.
        let mut tapped = Vec::new();
        let mut yanked = Vec::new();
        let mut reports_on = Vec::new();
        let mut typed_into = Vec::new();
        // Pastes that waited for their stream go now that it's up.
        let ready: Vec<(String, Vec<Vec<u8>>)> = self
            .viewers
            .iter_mut()
            .filter(|(_, v)| v.attach == Attach::Attached && !v.held.is_empty())
            .map(|(a, v)| (a.clone(), std::mem::take(&mut v.held)))
            .collect();
        for (address, inputs) in ready {
            for bytes in inputs {
                self.send_data(&address, bytes);
            }
        }
        let rounds = if self.synchronous { 4 } else { 1 };
        for _ in 0..rounds {
            if self.synchronous {
                for address in &shown {
                    if let Some(viewer) = self.viewers.get_mut(address)
                        && let Some(snapshot) = viewer.terminal.snapshot_now(SETTLE)
                    {
                        viewer.show(snapshot);
                        changed = true;
                    }
                }
            }
            let mut outputs = Vec::new();
            // A paste's input from a terminal whose stream is down, to hold, and the terminals
            // that encoded a paste due ([`Viewer::pastes_due`]).
            let mut holds = Vec::new();
            let mut encoded = Vec::new();
            for viewer in self.viewers.values() {
                let mut due = viewer.pastes_due;
                while let Ok(output) = viewer.terminal.output().try_recv() {
                    let paste = matches!(output, Output::Input(_)) && due > 0;
                    if paste {
                        due -= 1;
                        encoded.push(viewer.address.clone());
                    }
                    match output {
                        Output::Selection(text) => self.ui.copy = Some(text),
                        // Copy mode copied text: to the clipboard, and copy mode ends.
                        Output::Yanked(text) => {
                            self.ui.copy = Some(text);
                            yanked.push(viewer.address.clone());
                        }
                        Output::Link(link) => {
                            tapped.push((viewer.address.clone(), true));
                            links.push((viewer.address.clone(), link.target));
                        }
                        Output::NoLink => tapped.push((viewer.address.clone(), false)),
                        Output::Event(terminal::Event::SizeReportsOn) => {
                            reports_on.push(viewer.address.clone());
                        }
                        Output::Reply(_) | Output::Input(_)
                            if viewer.attach == Attach::Attached =>
                        {
                            outputs.push((viewer.address.clone(), output))
                        }
                        Output::Input(bytes) if paste => {
                            holds.push((viewer.address.clone(), bytes));
                        }
                        // Titles, bells and the clipboard come with their tickets.
                        _ => {}
                    }
                }
            }
            for address in encoded {
                if let Some(viewer) = self.viewers.get_mut(&address) {
                    viewer.pastes_due = viewer.pastes_due.saturating_sub(1);
                }
            }
            for (address, bytes) in holds {
                if let Some(viewer) = self.viewers.get_mut(&address) {
                    viewer.held.push(bytes);
                }
            }
            let sent = outputs.iter().any(|(_, o)| matches!(o, Output::Input(_)));
            for (address, output) in outputs {
                match output {
                    Output::Reply(bytes) => self.send_reply(&address, bytes),
                    Output::Input(bytes) => {
                        self.send_data(&address, bytes);
                        typed_into.push(address);
                    }
                    _ => {}
                }
            }
            if !sent {
                break;
            }
        }
        if !self.synchronous {
            // The program's echo of what was just sent usually comes within a millisecond: taken
            // now, it draws in this frame, a refresh sooner than in the next one
            // (`docs/latency.md` "An urgent frame for the echo").
            if self.echo_waited.0 != self.now {
                self.echo_waited = (self.now, Duration::ZERO);
            }
            for address in shown.iter().filter(|a| typed_into.contains(a)) {
                let left = ECHO_WAIT.saturating_sub(self.echo_waited.1);
                if let Some(viewer) = self.viewers.get(address)
                    && !left.is_zero()
                {
                    let started = Instant::now();
                    viewer.terminal.await_answer(left);
                    self.echo_waited.1 += started.elapsed();
                }
            }
            for address in &shown {
                if let Some(viewer) = self.viewers.get_mut(address)
                    && let Some(snapshot) = viewer.terminal.take_snapshot()
                {
                    viewer.show(snapshot);
                    changed = true;
                }
            }
        }
        for address in yanked {
            self.step(self.now, Event::CopyYanked(address));
            changed = true;
        }
        // The program in the pane in use turned in-band size reports on. This window's terminal
        // answered already (the reply above), but another viewer's answer may reach the program
        // after it: re-assert the size once the others have answered ([`State::fit`]). A pane
        // that isn't in use, or whose size another viewer took, leaves the answers be, as
        // before.
        for address in reports_on {
            if self.in_use.as_deref() != Some(address.as_str()) {
                continue;
            }
            let now = self.now;
            if let Some(viewer) = self.viewers.get_mut(&address)
                && !viewer.moved
            {
                viewer.reasserts = REASSERT_AFTER.iter().map(|after| now + after).collect();
                self.wake_at(now + REASSERT_AFTER[0]);
            }
        }
        for (address, took) in tapped {
            self.ios_tap_answered(&address, took);
        }
        // A Cmd-click found a link: the model decides what opens it.
        for (address, link) in links {
            if let Some(pane) = self.model.world().pane_of(&address) {
                self.step(self.now, Action::OpenLink { pane, link });
                changed = true;
            }
        }
        changed
    }

    /// A reply the terminal engine made to the program's query (rule 9): AUTOMATIC_INPUT, which
    /// never takes the size, on a stream that carries it. On one that doesn't (a machine whose
    /// core predates it), the reply would go as DATA, which takes the size. So only a terminal
    /// holding its size in the window in front answers, and only while the core still holds it
    /// at the grid this window told: once another viewer moved it, a reply (the mode-2048 report
    /// its resize brings) would take the size back with no real use, and contradict the leader's
    /// own reply. Such replies are dropped.
    fn send_reply(&mut self, address: &str, bytes: Vec<u8>) {
        let Some(viewer) = self.viewers.get(address) else {
            return;
        };
        if viewer.automatic_input {
            self.link.send(address, Out::Automatic(bytes));
        } else if viewer.sized && !viewer.moved {
            self.send_data(address, bytes);
        }
    }

    /// Input for the program, as DATA. DATA takes the size, and the core then applies the grid
    /// this viewer last reported (`herdr-core-protocol.md` §4), which may be stale. So a viewer
    /// that doesn't hold its size (a paste into a window in the background, a file landing after
    /// a `terminal.put`) reports first the grid it should hold: its pane's, or the core's own for
    /// a terminal no shown pane draws, which leaves the size where it is. A terminal drawn in the
    /// window in front told its grid already ([`State::fit`]). Either way the core then holds
    /// the grid told last, so the viewer is no longer `moved`.
    fn send_data(&mut self, address: &str, bytes: Vec<u8>) {
        let viewer = self.viewers.get(address);
        let sized = viewer.is_some_and(|v| v.sized);
        let told = viewer.and_then(|v| v.told_grid);
        let resize = if !(sized && told.is_some())
            && let Some(grid) = self.grid_to_hold(address)
            && told != Some(grid)
        {
            Some(grid)
        } else {
            None
        };
        let cell = self.face(self.scale).metrics.cell_size();
        // The grid the core applies with this DATA: the terminal goes there first, so it's at
        // that grid before any output for it.
        if let Some(viewer) = self.viewers.get_mut(address)
            && viewer.attach == Attach::Attached
            && let Some(grid) = resize.or(told)
        {
            viewer.take(grid, cell);
        }
        if let Some(grid) = resize {
            self.link.send(
                address,
                Out::Resize {
                    cols: grid.columns,
                    rows: grid.rows,
                },
            );
            if let Some(viewer) = self.viewers.get_mut(address) {
                viewer.told_grid = Some(grid);
            }
        }
        self.own(address);
        let viewer = self.viewers.get_mut(address);
        // Held behind this window's owner write, and behind input held before it.
        if let Some(viewer) = viewer
            && (self.model.claiming(address) || !viewer.owner_held.is_empty())
        {
            viewer.owner_held.push(bytes);
            viewer.moved = false;
            return;
        }
        self.link.send(address, Out::Input(bytes));
        if let Some(viewer) = self.viewers.get_mut(address) {
            latency::mark(latency::Stage::Sent, viewer.terminal.id());
            viewer.moved = false;
        }
    }

    /// The grid a terminal should have when this window takes its size: the peek's or its shown
    /// pane's, or the core's when nothing laid out draws it.
    fn grid_to_hold(&self, address: &str) -> Option<GridSize> {
        match self.rect_of(address) {
            Some(rect) => Some(self.grid_for(rect)),
            None => self.model.world().terminal(address).map(|t| GridSize {
                columns: t.cols.max(1),
                rows: t.rows.max(1),
            }),
        }
    }

    /// Settles everything at once, waiting on the terminals: for scenes and tests on a fake core,
    /// whose frames then never race a worker.
    pub fn settle(&mut self) {
        self.synchronous = true;
        if !self.started {
            let waker = self
                .waker
                .clone()
                .unwrap_or_else(|| std::sync::Arc::new(|| {}));
            self.link.start(waker);
            self.started = true;
        }
        for _ in 0..8 {
            if !self.pump(self.now) {
                break;
            }
        }
    }

    // ---- Rune hooks -------------------------------------------------------------------------

    /// `AppSpec::setup`: the waker other threads wake the UI with; the control socket, the link
    /// and the key file's thread start here. The socket goes first: macOS has no
    /// `SOCK_CLOEXEC`, so an `hc` the link spawned while the socket was being made would keep it
    /// open.
    pub fn setup(s: &mut State, waker: rune::Waker) {
        s.waker = Some(waker.clone());
        s.centered.borrow_mut().start(waker.clone());
        // A headless snap draws one frame, and Rune's text takes faces registered before it:
        // the face at the snap's scale, with its centered faces, is made now, not in that frame.
        if let Some(scale) = headless_scale() {
            s.face(scale);
        }
        s.serve(waker.clone());
        // `init` gave the window its updates after its config.
        s.updates
            .check_every(s.config.settings.update_check_every());
        s.updates.start(waker.clone());
        s.images = Some(ImageCache::new(waker.clone()));
        if s.sources.home.is_some() && s.watcher.is_none() {
            let wake = waker.clone();
            let seen = s.stamp.take().unwrap_or_else(|| s.sources.stamp());
            s.watcher = Some(ConfigWatcher::start(
                s.sources.clone(),
                seen,
                s.config.settings.clone(),
                move || wake(),
            ));
        }
        if !s.started {
            s.link.start(waker.clone());
            s.started = true;
        }
        if s.keys.is_none()
            && let Some(home) = &s.home
        {
            let known = s.keys_read.take();
            s.keys = Some(Watcher::start(
                home.config().to_owned(),
                home.state().to_owned(),
                known,
                s.keys_every,
                waker,
            ));
        }
    }

    /// `AppSpec::poll`.
    pub fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
        let mut changed = s.pump(now);
        if s.ios.as_ref().is_some_and(|ios| ios.coast.is_some()) {
            s.ios_coast(tx);
            changed = true;
        }
        if s.ios.as_ref().is_some_and(|ios| ios.strip_coast.is_some()) {
            s.ios_strip_coast(tx);
        }
        s.apply_ui(tx);
        changed
    }

    /// `App::on_focus`: the window became the foreground window, or stopped being it.
    pub fn on_focus(s: &mut State, active: bool, tx: &mut Tx) {
        s.window_active = active;
        s.step(tx.clock(), Event::WindowActive(active));
        if !active {
            // The window's composition ends with it; Rune's commit of it is dropped (`on_ime`).
            for viewer in s.viewers.values_mut() {
                viewer.set_preedit(None);
            }
        }
        s.pump(tx.clock());
        s.apply_ui(tx);
    }

    /// The tab area is `area`: the model's geometry, and so the panes' rects and grids.
    fn measured(&mut self, area: Area) {
        self.area = Some(area);
        self.set_geometry(self.now, model::Rect::new(0.0, 0.0, area.w, area.h));
    }

    /// The sidebar's width on screen was `before` (`None`: hidden). The tab area beside it
    /// takes or gives back the difference in the same step, so the panes are where they end up
    /// in the frame the sidebar changes: waiting for the area's next layout to report its size
    /// would draw one frame of panes at their old rects, with the split gaps' border color in
    /// the room between (no animations, `AGENTS.md`). That report then finds the area as it
    /// is.
    fn sidebar_resized(&mut self, before: Option<f32>) {
        // A drawer lies over the tab area, which keeps its size.
        if self.ios_drawer() {
            return;
        }
        let after = self.sidebar.shown();
        let Some(area) = self.area.filter(|_| before != after) else {
            return;
        };
        let w = (area.w + before.unwrap_or(0.0) - after.unwrap_or(0.0)).max(0.0);
        if let Some(column) = &mut self.column {
            column.w = w;
        }
        self.measured(Area { w, h: area.h });
    }

    /// The work column was laid out: the tab area under the top bar, the model's geometry, and
    /// the panes' grids.
    pub fn laid_out(&mut self, rect: [f32; 4], tx: &mut Tx) {
        let column = Area {
            w: rect[2],
            h: rect[3],
        };
        let scale = tx.scale();
        if self.column == Some(column) && self.scale == scale && self.area.is_some() {
            tx.live_only();
            return;
        }
        self.column = Some(column);
        self.scale = scale;
        self.now = self.now.max(tx.clock());
        self.rebar();
        self.pump(tx.clock());
        self.apply_ui(tx);
    }

    /// Keeps the tab area the laid-out work column leaves under the top bar, which lends the
    /// panes the row their height is nearest for the shown tab's splits, the font and the
    /// scale: a split, a close, a zoomed pane or a new font moves it in the step it happens,
    /// before any pane's grid is told, as the view draws it in that frame. True when the area
    /// changed.
    fn rebar(&mut self) -> bool {
        let Some(column) = self.column else {
            return false;
        };
        let rect = self.tab_area([column.w, column.h], self.scale);
        let area = Area {
            w: rect.w,
            h: rect.h,
        };
        if self.area == Some(area) {
            return false;
        }
        self.measured(area);
        true
    }

    /// The peek's terminal area was laid out: the peeked terminal's grid, while it is in use.
    pub fn peek_laid_out(&mut self, rect: [f32; 4], tx: &mut Tx) {
        let area = Area {
            w: rect[2],
            h: rect[3],
        };
        if self.peek_area == Some(area) && self.scale == tx.scale() {
            tx.live_only();
            return;
        }
        self.peek_area = Some(area);
        self.scale = tx.scale();
        self.pump(tx.clock());
        self.apply_ui(tx);
    }

    /// The peek's terminal area's width, in view points, once it's laid out.
    pub fn peek_area_w(&self) -> Option<f32> {
        self.peek_area.map(|a| a.w)
    }

    /// The terminal a pane handler's `pane` means: the pane's, or the peeked one for [`PEEK`].
    fn surface_address(&self, pane: &str) -> Option<String> {
        if pane == PEEK {
            self.model.peeked().map(str::to_owned)
        } else {
            self.model.world().address_of(pane).map(str::to_owned)
        }
    }

    /// A pane took or lost the keyboard: the model follows a click into another pane.
    pub fn pane_focus(&mut self, pane: &str, gained: bool, tx: &mut Tx) {
        if !gained {
            // Rune discards a composition when focus moves; the pane left behind must not keep
            // drawing it, or treat its keys as part of it.
            if let Some(address) = self.surface_address(pane)
                && let Some(viewer) = self.viewers.get_mut(&address)
            {
                viewer.set_preedit(None);
            }
            return;
        }
        if pane == PEEK {
            return;
        }
        if self.model.focused_pane().as_deref() != Some(pane) {
            self.step(tx.clock(), Action::FocusPane(pane.to_owned()));
            self.pump(tx.clock());
            self.apply_ui(tx);
        }
    }

    /// Where a terminal is drawn, laid out, in view points: the peek's area for the peeked one,
    /// else its pane's place in the tab area.
    fn rect_of(&self, address: &str) -> Option<model::Rect> {
        if self.model.peeked() == Some(address) {
            let area = self.peek_area?;
            return Some(model::Rect::new(0.0, 0.0, area.w, area.h));
        }
        self.area?;
        self.shown_panes()
            .into_iter()
            .find(|(_, _, a)| a.as_deref() == Some(address))
            .map(|(_, rect, _)| rect)
    }

    /// Makes pane `pane` the one in use before input it didn't get through the keyboard (a
    /// click, a drop): focused, so the window's in-use terminal takes its size first. True when
    /// its terminal is the one in use: only then may it send the program DATA, which would
    /// otherwise apply this viewer's stale size (`herdr-core-protocol.md` §4).
    fn use_pane(&mut self, pane: &str, address: &str, tx: &mut Tx) -> bool {
        if pane != PEEK && self.model.focused_pane().as_deref() != Some(pane) {
            self.step(tx.clock(), Action::FocusPane(pane.to_owned()));
        }
        self.reclaim(address);
        self.pump(tx.clock());
        self.in_use() == Some(address)
    }

    /// A click in the terminal in use, after the core moved it off the grid this window told
    /// (Herdr app attached, refit or reattached it): RESIZE again, so the click takes the size
    /// back, as a mouse-down in Herdr app does. Typing needs no such step: its DATA applies the
    /// grid told last. Nothing takes it back without real use.
    fn reclaim(&mut self, address: &str) {
        if self.in_use.as_deref() != Some(address) {
            return;
        }
        if let Some(viewer) = self.viewers.get_mut(address)
            && viewer.moved
        {
            viewer.told_grid = None;
        }
    }

    /// The pointer moved over `address`'s pane on the desktop, in the window in front: when
    /// another viewer moved its grid, or another window holds it (`herdr.owner`; the phone, say),
    /// RESIZE again ([`State::fit`]), so moving the mouse over the window takes the terminal
    /// back, and names this window its owner. True when it does.
    fn take_back(&mut self, address: &str) -> bool {
        let elsewhere = self.model.owned_elsewhere(address);
        let Some(viewer) = self.viewers.get_mut(address) else {
            return false;
        };
        let take = self.window_active
            && viewer.sized
            && viewer.told_grid.is_some()
            && (viewer.moved || elsewhere);
        if take {
            viewer.told_grid = None;
        }
        take
    }

    /// A key pressed in pane `pane`: it goes to its terminal. False for keys it leaves (chords
    /// with Cmd).
    pub fn typed(&mut self, pane: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let address = self.surface_address(pane);
        let composing = address
            .as_ref()
            .and_then(|a| self.viewers.get(a))
            .is_some_and(|v| v.preedit.is_some());
        let info = KeyInfo {
            composing,
            ..KeyInfo::pressed(tx, self.option_as_alt)
        };
        let Some(key) = keys::encode(ev, info) else {
            return false;
        };
        if pane != PEEK && self.model.focused_pane().as_deref() != Some(pane) {
            self.step(tx.clock(), Action::FocusPane(pane.to_owned()));
        }
        let Some(address) = address else {
            return true;
        };
        // Typing is using it: it takes the size first, if it hadn't.
        self.pump(tx.clock());
        if let Some(viewer) = self.viewers.get(&address) {
            let down = (address.clone(), key.key);
            if !self.keys_down.contains(&down) {
                self.keys_down.push(down);
            }
            latency::begin("key", viewer.terminal.id(), tx.input_time());
            viewer.terminal.key(key);
            viewer.terminal.handled(ENCODE_WAIT);
        }
        self.after_input(tx);
        true
    }

    /// A key let go in pane `pane`: its release goes to the terminal its press went to, which
    /// sends it only to a program that asked for releases (kitty's event types flag).
    pub fn released(&mut self, pane: &str, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let info = KeyInfo::released(tx, self.option_as_alt);
        let Some(key) = keys::encode(ev, info) else {
            return false;
        };
        let Some(address) = self.surface_address(pane) else {
            return false;
        };
        let down = (address.clone(), key.key);
        let Some(i) = self.keys_down.iter().position(|k| *k == down) else {
            return false;
        };
        self.keys_down.remove(i);
        if let Some(viewer) = self.viewers.get(&address) {
            viewer.terminal.key(key);
        }
        self.after_input(tx);
        true
    }

    /// After input reached a worker: in scenes and tests its answer is waited for, and what it
    /// asked of the UI (the clipboard, a frame) goes to Rune.
    fn after_input(&mut self, tx: &mut Tx) {
        if self.synchronous {
            self.pump(tx.clock());
        }
        self.apply_ui(tx);
    }

    /// The terminal the keyboard is in: the peeked one, else the focused pane's.
    fn typing_into(&self) -> Option<String> {
        let address = self.model.keyboard_terminal()?;
        self.viewers
            .contains_key(address)
            .then(|| address.to_owned())
    }

    /// `App::on_ime`: the input method composing for the focused terminal, whose caret the pane
    /// marks. A composition shows at the cursor; committed text goes to the program as it is,
    /// only from the terminal in use. Rune commits an open composition when the window goes to
    /// the background, after FOCUS(0): sent, that DATA would take the size back from the window
    /// in front (`herdr-core-protocol.md` §4), so it's dropped.
    pub fn on_ime(s: &mut State, ime: &Ime, tx: &mut Tx) -> bool {
        // The jump bar holds the keyboard: nothing composes into the terminal behind it.
        if matches!(s.model.mode(), model::Mode::Popup(PopupState::Jump(_))) {
            return false;
        }
        let Some(address) = s.typing_into() else {
            return false;
        };
        let in_use = s.in_use() == Some(address.as_str());
        let viewer = s.viewers.get_mut(&address).expect("typing into a viewer");
        match ime {
            Ime::Preedit(text, ..) => {
                viewer.set_preedit((!text.is_empty()).then(|| text.clone()));
                true
            }
            Ime::Commit(text) => {
                viewer.set_preedit(None);
                if in_use {
                    latency::begin("text", viewer.terminal.id(), tx.input_time());
                    viewer.terminal.input(text.as_bytes());
                    viewer.terminal.handled(ENCODE_WAIT);
                }
                s.after_input(tx);
                true
            }
            Ime::Disabled => {
                viewer.set_preedit(None);
                false
            }
            Ime::Select(_) | Ime::Enabled => false,
        }
    }

    /// The pointer over the tab area (in its points), or gone from it: a movable pane whose top
    /// [`model::geometry::GRIP_ROW`] points it is on shows its grip.
    pub fn tab_area_pointer(&mut self, at: Option<(f32, f32)>, tx: &mut Tx) {
        let row = model::geometry::GRIP_ROW;
        let over = at.and_then(|(x, y)| {
            self.model
                .pane_rects()
                .into_iter()
                .find(|(pane, r)| {
                    r.contains(x, y) && y < r.y + row.min(r.h) && self.model.pane_movable(pane)
                })
                .map(|(pane, _)| pane)
        });
        if over == self.grip_hover {
            // Nothing to draw: most moves land here.
            tx.live_only();
            return;
        }
        self.grip_hover = over;
    }

    /// A divider of the shown tab dragged: it follows the pointer, writing the sizes as it goes
    /// (each write waits for the one before it). `grab` is where along the split's axis, in the
    /// tab area, the press was; a cancelled drag puts the sizes back.
    pub fn divider_dragged(
        &mut self,
        container: &str,
        index: usize,
        phase: rune::Phase,
        at: f32,
        cancelled: bool,
        tx: &mut Tx,
    ) {
        let ours = |d: &DividerDrag| d.container == container && d.index == index;
        match phase {
            rune::Phase::Down => {
                self.divider_drag = None;
                // A layout that can't take the sizes says so once, here, not on every move; the
                // drag then does nothing.
                if let Some(refused) = self.model.edit_refused(container) {
                    self.toast(refused);
                    return;
                }
                let before = self
                    .model
                    .world()
                    .node(container)
                    .map(|n| {
                        n.children()
                            .iter()
                            .filter(|c| !c.hidden())
                            .skip(index)
                            .take(2)
                            .map(|c| {
                                let size = c.size().unwrap_or(herdr_shared::Size::Weight(1.0));
                                (c.id.clone(), size)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.divider_drag = Some(DividerDrag {
                    container: container.to_owned(),
                    index,
                    before,
                    moved: false,
                });
            }
            rune::Phase::Move => {
                let Some(drag) = self.divider_drag.as_mut().filter(|d| ours(d)) else {
                    return;
                };
                drag.moved = true;
                self.act(
                    Action::DragDivider {
                        container: container.to_owned(),
                        index,
                        at,
                    },
                    tx,
                );
            }
            rune::Phase::Up => {
                let drag = self.divider_drag.take();
                // A press that never moved wrote nothing: a click leaves the sizes alone, and a
                // cancel has nothing to put back.
                if let Some(drag) = drag.filter(|d| d.moved && ours(d)) {
                    if cancelled {
                        self.act(Action::ResizeSplit { sizes: drag.before }, tx);
                    } else {
                        self.act(
                            Action::DragDivider {
                                container: container.to_owned(),
                                index,
                                at,
                            },
                            tx,
                        );
                    }
                }
            }
        }
    }

    /// A pane's grip dragged: past a few points it picks the pane under the pointer and where on
    /// it the pane would land; the release moves it there (`app:src/window/pane_drag.rs`).
    /// `at` is the pointer in the tab area.
    pub fn grip_dragged(
        &mut self,
        pane: &str,
        phase: rune::Phase,
        at: (f32, f32),
        cancelled: bool,
        tx: &mut Tx,
    ) {
        let shown = self.model.shown_tab().map(|t| t.id.clone());
        match phase {
            rune::Phase::Down => {
                self.grip_drag = match shown {
                    Some(tab) if self.model.pane_movable(pane) => Some(GripDrag {
                        pane: pane.to_owned(),
                        tab,
                        from: at,
                        moving: false,
                        target: None,
                    }),
                    _ => None,
                };
            }
            rune::Phase::Move => {
                let rects = self.model.pane_rects();
                let Some(drag) = self.grip_drag.as_mut() else {
                    return;
                };
                if shown.as_ref() != Some(&drag.tab) {
                    self.grip_drag = None;
                    return;
                }
                let travel = (at.0 - drag.from.0).abs().max((at.1 - drag.from.1).abs());
                if !drag.moving && travel < GRIP_SLOP {
                    return;
                }
                drag.moving = true;
                drag.target =
                    rects
                        .iter()
                        .filter(|(id, _)| *id != drag.pane)
                        .find_map(|(id, r)| {
                            Some((id.clone(), model::geometry::drop_zone(*r, at.0, at.1)?))
                        });
            }
            rune::Phase::Up => {
                let Some(drag) = self.grip_drag.take() else {
                    return;
                };
                if cancelled || !drag.moving || shown.as_ref() != Some(&drag.tab) {
                    return;
                }
                let rects = self.model.pane_rects();
                let target = rects
                    .iter()
                    .filter(|(id, _)| *id != drag.pane)
                    .find_map(|(id, r)| {
                        Some((id.clone(), model::geometry::drop_zone(*r, at.0, at.1)?))
                    });
                if let Some((target, edge)) = target {
                    self.act(
                        Action::RearrangePane {
                            pane: drag.pane,
                            target,
                            edge,
                        },
                        tx,
                    );
                }
            }
        }
    }

    /// An action from the window (a click, the popup's field), stepped and carried out.
    pub fn act(&mut self, action: Action, tx: &mut Tx) {
        let opened = matches!(action, Action::FocusAgent(_) | Action::Peek(_));
        self.step(tx.clock(), action);
        self.pump(tx.clock());
        if opened {
            self.ios_opened();
        }
        self.apply_ui(tx);
    }

    /// A key through the one keymap and mode machine. `terminal`: a terminal pane has the
    /// keyboard. True when the model used it, so it goes no further.
    pub fn keymap_key(&mut self, ev: &KeyEvent, terminal: bool, tx: &mut Tx) -> bool {
        let Some(press) = chord::press(ev, tx.key_base()) else {
            return false;
        };
        let before = (
            self.model.focused_pane(),
            self.model.peeked().map(str::to_owned),
        );
        // A pick is a plain key: Escape and a chord (ctrl-; again) leave the jump bar without one.
        let plain = !(ev.mods.ctrl || ev.mods.alt || chord::command(ev.mods));
        let jumping = matches!(self.model.mode(), model::Mode::Popup(PopupState::Jump(_)))
            && ev.key != rune::Key::Escape
            && plain;
        let handled = self.step(tx.clock(), Event::Key { press, terminal });
        self.pump(tx.clock());
        // A jump key picked an agent (focused or peeked, even the one already focused): an iOS
        // drawer gets out of its way.
        let after = (
            self.model.focused_pane(),
            self.model.peeked().map(str::to_owned),
        );
        let picked =
            jumping && !matches!(self.model.mode(), model::Mode::Popup(PopupState::Jump(_)));
        if after != before || picked {
            self.ios_opened();
        }
        self.apply_ui(tx);
        handled
    }

    /// The root's `El::on_key_preview`: every key while something has focus, before the
    /// focused element sees it (`docs/research/rune.md` §4). With nothing focused previews
    /// don't run; [`State::on_key`] reads those keys instead, so none is read twice.
    pub fn preview_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(focused) = tx.focused() else {
            return false;
        };
        let terminal = focused.starts_with("pane-") || focused == PEEK_KEY;
        let target = crate::view::popup::focus_key(s.model.mode());
        let in_field = focused == crate::view::overlay::FIELD;
        let handled = s.keymap_key(ev, terminal, tx);
        if handled || !s.model.mode().holds_keyboard() {
            return handled;
        }
        // An open popup keeps the keyboard: its field types what the popup leaves, and nothing
        // else gets a key, nor does Tab move focus out of it to a pane behind.
        if in_field && ev.key != rune::Key::Tab {
            return false;
        }
        tx.focus(target, false);
        true
    }

    /// `AppSpec::on_key`: with nothing focused, the keymap, then typing into the model's focused
    /// pane, which takes the keyboard back. Keys a focused element passed on (`tx.focused()` is
    /// set) already went through the keymap in [`State::preview_key`], and go nowhere.
    pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if tx.focused().is_some() {
            return false;
        }
        let pane = s.keyboard_surface();
        if s.keymap_key(ev, pane.is_some(), tx) {
            return true;
        }
        // An open popup's typing goes to its field, never the terminal behind it.
        if s.model.mode().holds_keyboard() {
            return false;
        }
        let Some(pane) = s.keyboard_surface() else {
            return false;
        };
        let typed = s.typed(&pane, ev, tx);
        if typed {
            tx.focus(surface_key(&pane), false);
        }
        typed
    }

    /// Whether a key now would be a terminal's, as [`State::preview_key`] and [`State::on_key`]
    /// decide it: the focused element is a pane or the peek, or nothing is focused and there is a
    /// pane to type into.
    pub fn terminal_has_keyboard(&self, tx: &Tx) -> bool {
        match tx.focused() {
            Some(focused) => focused.starts_with("pane-") || focused == PEEK_KEY,
            None => self.keyboard_surface().is_some(),
        }
    }

    /// What the keyboard types into, as a pane handler names it: [`PEEK`] while the peek is
    /// open, else the focused pane.
    pub fn keyboard_surface(&self) -> Option<String> {
        if self.model.peeked().is_some() {
            Some(PEEK.to_owned())
        } else {
            self.model.focused_pane()
        }
    }

    /// The pointer in device pixels from the grid's top left, from points in the pane, for what
    /// goes to the worker (the mouse, selections, links). Scrolling smoothly, the screen is drawn
    /// where the worker's viewport is once it has every scroll sent so far, and requests reach it
    /// in order after them: only its own part row is left to take off.
    fn grid_px(&self, address: &str, x: f32, y: f32) -> (f32, f32) {
        self.px_from(address, x, y, TerminalPane::worker_nudge_px)
    }

    /// [`State::grid_px`] for what's looked up in the shown snapshot, whose screen the pane
    /// draws its whole nudge lower while the worker hasn't caught up.
    fn shown_px(&self, address: &str, x: f32, y: f32) -> (f32, f32) {
        self.px_from(address, x, y, TerminalPane::nudge_px)
    }

    fn px_from(
        &self,
        address: &str,
        x: f32,
        y: f32,
        nudge: fn(&TerminalPane, &crate::view::terminal::font::Face) -> f32,
    ) -> (f32, f32) {
        let pane = self.viewers.get(address).and_then(|v| v.pane.as_ref());
        let padding = pane.map_or(Padding::default(), |p| p.padding);
        let nudge = pane.map_or(0.0, |p| nudge(p, &self.face(self.scale)));
        (
            x * self.scale - padding.left as f32,
            y * self.scale - padding.top as f32 - nudge,
        )
    }

    /// A mouse button pressed, dragged or let go over pane `pane` (`El::on_drag`). A program
    /// that tracks the mouse gets it, unless Shift is held; otherwise the primary button
    /// selects (Shift extends, Alt makes a block) and the middle one pastes. Letting go of a
    /// selection copies it (`copy_on_select`). Cmd-click on a live terminal's address in the
    /// text peeks it, and goes no further.
    pub fn pane_drag(&mut self, pane: &str, d: &Drag, tx: &mut Tx) {
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let in_use = d.phase == Phase::Down && self.use_pane(pane, &address, tx);
        if self.finger_drag(pane, d, tx) {
            return;
        }
        if d.phase == Phase::Down && tx.button() == PointerButton::Primary && tx.mods().cmd {
            let (x, y) = self.shown_px(&address, d.x, d.y);
            if let Some((target, _)) = self.address_at(&address, x, y) {
                self.press = None;
                self.step(tx.clock(), Action::Peek(target));
                self.pump(tx.clock());
                self.apply_ui(tx);
                return;
            }
        }
        let Some(viewer) = self.viewers.get(&address) else {
            return;
        };
        let mods = tx.mods();
        let (x, y) = self.grid_px(&address, d.x, d.y);
        let shown = self.shown_px(&address, d.x, d.y);
        let button = match tx.button() {
            PointerButton::Middle => MouseButton::Middle,
            PointerButton::Secondary => MouseButton::Right,
            _ => MouseButton::Left,
        };
        let report = |action, button, any_button_pressed| MouseEvent {
            action,
            button,
            mods: term_mods(mods),
            x,
            y,
            any_button_pressed,
        };
        let select = |action| SelectEvent {
            clicks: d.clicks,
            extend: mods.shift,
            rectangle: mods.alt,
            ..SelectEvent::new(action, x, y)
        };
        // A plain click on an OSC 8 link the program would hear, on another machine: the program
        // would open it there, so the press waits to see whether it's a click on the link.
        let plain = !(mods.cmd || mods.shift || mods.alt || mods.ctrl || mods.logo);
        let link_cell = (d.phase == Phase::Down
            && in_use
            && plain
            && button == MouseButton::Left
            && viewer.tracks_mouse()
            && !self.model.runs_here(&address))
        .then(|| viewer.hyperlink_at(shown.0, shown.1))
        .flatten();
        match d.phase {
            // Cmd-click on the underlined link opens it, whatever the program does with the
            // mouse; anywhere else Cmd-click is a click (Ghostty's `mouseButtonCallback`).
            Phase::Down
                if mods.cmd && button == MouseButton::Left && viewer.link_at(shown.0, shown.1) =>
            {
                viewer.terminal.open_link(x, y);
                self.press = None;
            }
            Phase::Down if let Some(cell) = link_cell => {
                self.press = Some(Press {
                    address: address.clone(),
                    gesture: Gesture::Link {
                        cell,
                        press: report(MouseAction::Press, Some(button), false),
                        repeat: d.clicks > 1,
                    },
                });
            }
            Phase::Down => {
                let gesture = if in_use && viewer.tracks_mouse() && !mods.shift {
                    latency::begin("click", viewer.terminal.id(), tx.input_time());
                    // The program took the click: an old selection can't be copied again.
                    viewer.terminal.clear_selection();
                    viewer
                        .terminal
                        .mouse(report(MouseAction::Press, Some(button), false));
                    viewer.terminal.handled(ENCODE_WAIT);
                    Some(Gesture::Report(button))
                } else if button == MouseButton::Left {
                    viewer.terminal.select(select(SelectAction::Press));
                    Some(Gesture::Select)
                } else {
                    if button == MouseButton::Middle && in_use {
                        self.ui.paste.push(address.clone());
                    }
                    None
                };
                self.press = gesture.map(|gesture| Press {
                    address: address.clone(),
                    gesture,
                });
            }
            Phase::Move => {
                // Off the held link's cell, the click is a drag: the program's, from its press.
                if let Some(Press {
                    address: a,
                    gesture: Gesture::Link { cell, press, .. },
                }) = &self.press
                    && *a == address
                    && viewer.cell_at(shown.0, shown.1) != Some(*cell)
                {
                    viewer.terminal.clear_selection();
                    viewer.terminal.mouse(*press);
                    self.press = Some(Press {
                        address: address.clone(),
                        gesture: Gesture::Report(MouseButton::Left),
                    });
                }
                match self.press.as_ref().map(|p| (&p.address, &p.gesture)) {
                    Some((a, Gesture::Report(held))) if *a == address => viewer
                        .terminal
                        .mouse(report(MouseAction::Motion, Some(*held), true)),
                    Some((a, Gesture::Select)) if *a == address => {
                        viewer.terminal.select(select(SelectAction::Drag))
                    }
                    _ => {}
                }
            }
            Phase::Up => match self.press.take() {
                Some(Press {
                    address: a,
                    gesture: Gesture::Report(held),
                }) if a == address => {
                    viewer
                        .terminal
                        .mouse(report(MouseAction::Release, Some(held), false));
                    viewer.terminal.handled(ENCODE_WAIT);
                }
                // Let go on the held link's cell: it opens here if it's a URL; otherwise the
                // program hears the click.
                Some(Press {
                    address: a,
                    gesture: Gesture::Link { press, repeat, .. },
                }) if a == address => {
                    let release = report(MouseAction::Release, Some(MouseButton::Left), false);
                    viewer.terminal.click_link(
                        press.x,
                        press.y,
                        hyperlinked_url,
                        repeat,
                        vec![press, release],
                    );
                    viewer.terminal.handled(ENCODE_WAIT);
                }
                Some(Press {
                    address: a,
                    gesture: Gesture::Select,
                }) if a == address => {
                    viewer.terminal.select(select(SelectAction::Release));
                    if self.config.settings.copy_on_select {
                        viewer.terminal.copy(None);
                    }
                }
                _ => {}
            },
        }
        self.after_input(tx);
    }

    /// The live terminal whose address is under the pointer (device pixels from the grid's top
    /// left) in terminal `source`'s text, as its last snapshot shows it, and the word naming it.
    fn address_at(&self, source: &str, x: f32, y: f32) -> Option<(String, String)> {
        let snapshot = self.viewers.get(source)?.shown()?;
        let (word, _) = crate::view::peek::word_at(snapshot, x, y)?;
        let live = self.model.world().live().map(|t| t.address.as_str());
        let address = model::peek::terminal_address(&word, source, live)?;
        Some((address, word))
    }

    /// Cmd held with the pointer at `(x, y)` (points in the pane) over terminal `address`'s
    /// grid, or not: the link or terminal address there is underlined, the address first, as
    /// Cmd-click peeks it before opening a link. Without Cmd the underline goes.
    fn hover_link(&mut self, address: &str, at: Option<(f32, f32)>) {
        let word = at
            .and_then(|(x, y)| {
                let (x, y) = self.shown_px(address, x, y);
                self.address_at(address, x, y)
            })
            .map(|(_, word)| word);
        let at = at.map(|(x, y)| self.grid_px(address, x, y));
        if let Some(viewer) = self.viewers.get_mut(address) {
            viewer.terminal.hover(at, word);
            viewer.hovering_link = at.is_some();
        }
    }

    /// The pointer moving over pane `pane` with no button held: a program tracking every
    /// motion (mode 1003) hears it.
    pub fn pane_hover(&mut self, pane: &str, p: PointerEvent, tx: &mut Tx) {
        tx.live_only();
        if self.press.is_some() {
            return;
        }
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let mods = tx.mods();
        let (x, y) = self.grid_px(&address, p.x, p.y);
        if let Some((was, ..)) = self.pointer.clone()
            && was != address
            && self.viewers.get(&was).is_some_and(|v| v.hovering_link)
        {
            self.hover_link(&was, None);
        }
        self.pointer = Some((address.clone(), p.x, p.y));
        if self.ios.is_none() && self.take_back(&address) {
            self.pump(tx.clock());
        }
        // With Cmd held the link under the pointer is underlined, until Cmd or the pointer goes.
        if mods.cmd || self.viewers.get(&address).is_some_and(|v| v.hovering_link) {
            self.hover_link(&address, mods.cmd.then_some((p.x, p.y)));
        }
        if self.in_use() == Some(address.as_str())
            && let Some(viewer) = self.viewers.get(&address)
            && viewer.tracks_mouse()
            && !mods.shift
        {
            viewer.terminal.mouse(MouseEvent {
                action: MouseAction::Motion,
                button: None,
                mods: term_mods(mods),
                x,
                y,
                any_button_pressed: false,
            });
        }
    }

    /// The pointer left pane `pane`: no link of its is under the pointer any more.
    pub fn pane_left(&mut self, pane: &str, tx: &mut Tx) {
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        if self.pointer.as_ref().is_some_and(|(a, ..)| *a == address) {
            self.pointer = None;
        }
        if self.viewers.get(&address).is_some_and(|v| v.hovering_link) {
            self.hover_link(&address, None);
            self.after_input(tx);
        }
    }

    /// `App::on_modifiers`: Cmd pressed underlines the link under the pointer, as moving with it
    /// held does; let go, the underline goes. The model hears the modifiers too, in the keymap's
    /// terms ([`chord::command`]): held alone, they show the which-key popup
    /// (`docs/keys.md` "Which key").
    pub fn on_modifiers(s: &mut State, mods: rune::Mods, tx: &mut Tx) {
        let held = model::Mods {
            cmd: chord::command(mods),
            ctrl: mods.ctrl,
            alt: mods.alt,
            shift: mods.shift,
        };
        let terminal = s.terminal_has_keyboard(tx);
        s.step(
            tx.clock(),
            Event::Modifiers {
                mods: held,
                terminal,
            },
        );
        let over = s.pointer.clone().filter(|_| mods.cmd);
        let addresses: Vec<String> = s.viewers.keys().cloned().collect();
        for address in addresses {
            match &over {
                Some((a, x, y)) if *a == address => s.hover_link(&address, Some((*x, *y))),
                _ if s.viewers[&address].hovering_link => s.hover_link(&address, None),
                _ => {}
            }
        }
        s.after_input(tx);
    }

    /// The wheel over pane `pane`, as Herdr app and Ghostty count it: a notch is three lines,
    /// and trackpad travel is a line per cell height, both times `terminal_scroll_speed`. A
    /// program tracking the mouse hears wheel buttons (Shift keeps the wheel the terminal's); on
    /// the alternate screen, which has no scrollback, the arrows (xterm's alternate scroll);
    /// both in whole lines. Otherwise the scrollback moves: a notch by whole lines, a trackpad
    /// (and its momentum) or a free-spinning wheel smoothly, by the pixel, with part of a row in
    /// view between rows, in the frame the event lands. The wheel goes to the pane under the
    /// pointer, in use or not, and with the window in the background too, as Herdr app and every
    /// macOS terminal scroll: it never moves focus. Its DATA from a pane that doesn't hold its
    /// size tells the core the pane's grid first ([`State::send_data`]).
    pub fn pane_wheel(&mut self, pane: &str, ev: &WheelEvent, tx: &mut Tx) -> bool {
        let Some(address) = self.surface_address(pane) else {
            return false;
        };
        // macOS turns Shift with a notched wheel into horizontal scrolling.
        let dy = if ev.mods.shift && ev.dy == 0.0 {
            ev.dx
        } else {
            ev.dy
        };
        let speed = self.config.settings.terminal_scroll_speed;
        let line = self.face(self.scale).cell_pt().1;
        let zoom = self.zoom();
        let Some(viewer) = self.viewers.get_mut(&address) else {
            return true;
        };
        let alternate = viewer
            .shown()
            .is_some_and(|s| s.active_screen == ActiveScreen::Alternate);
        let to_program = viewer.tracks_mouse() && !ev.mods.shift;
        let notched = ev.notch || !ev.precise;
        if !notched && !alternate && !to_program {
            // Rune's delta and the cell are both in the zoomed view's points.
            let rows = dy * speed / line;
            if rows != 0.0 && rows.is_finite() {
                viewer.scroll_rows(rows);
                self.after_input(tx);
            }
            return true;
        }
        let lines = if notched {
            // Rune hands the delta over in the zoomed view's points; a notch is 40 window points.
            let ticks = dy * zoom / WHEEL_NOTCH;
            if ticks == 0.0 {
                0
            } else {
                // A slow notch still counts as one (Ghostty's `yoff_max = max(yoff, 1)`).
                let n = whole(ticks.abs().max(1.0) * LINES_PER_NOTCH * speed).max(1.0);
                (ticks.signum() * n) as i32
            }
        } else {
            viewer.wheel += dy * speed;
            let lines = whole(viewer.wheel / line);
            viewer.wheel -= lines * line;
            lines as i32
        };
        if lines == 0 {
            return true;
        }
        let viewer = self.viewers.get(&address).expect("found above");
        let (x, y) = self.grid_px(&address, ev.x, ev.y);
        let up = lines > 0;
        let n = lines.unsigned_abs();
        if to_program {
            let button = if up {
                MouseButton::WheelUp
            } else {
                MouseButton::WheelDown
            };
            for _ in 0..n {
                viewer.terminal.mouse(MouseEvent {
                    action: MouseAction::Press,
                    button: Some(button),
                    mods: term_mods(ev.mods),
                    x,
                    y,
                    any_button_pressed: false,
                });
            }
        } else if alternate {
            let arrow = if up {
                ghostty_vt_sys::GHOSTTY_KEY_ARROW_UP
            } else {
                ghostty_vt_sys::GHOSTTY_KEY_ARROW_DOWN
            };
            for _ in 0..n {
                viewer
                    .terminal
                    .key(terminal::KeyEvent::press(arrow, terminal::Mods::NONE));
            }
        } else {
            // Whole lines from wherever a trackpad left the screen, drawn at once too.
            let viewer = self.viewers.get_mut(&address).expect("found above");
            viewer.scroll_rows(lines as f32);
        }
        self.after_input(tx);
        true
    }

    /// A press or drag on a pane's scrollbar, a `track`-point lane: the thumb follows the
    /// pointer (held where it was pressed, or by its middle when the press was beside it) and
    /// the viewport with it. All the way down follows the program's output again.
    pub fn scrollbar_drag(&mut self, address: &str, d: &mut Drag, track: f32, tx: &mut Tx) {
        use crate::view::terminal::scrollbar::{grab_at, row_at, thumb};
        let line = self.face(self.scale).cell_pt().1;
        let Some(viewer) = self.viewers.get(address) else {
            return;
        };
        let Some(sb) = viewer.shown().map(|s| s.scrollbar) else {
            return;
        };
        if d.phase == Phase::Down {
            let Some((top, len)) = thumb(sb.total, sb.offset, sb.len, track, line) else {
                return;
            };
            d.data = grab_at(top, len, d.y);
        }
        let row = row_at(sb.total, sb.len, track, line, d.y - d.data);
        let bottom = sb.total.saturating_sub(sb.len);
        viewer.terminal.scroll(if row >= bottom {
            Scroll::Bottom
        } else {
            Scroll::Row(row as usize)
        });
        self.after_input(tx);
    }

    /// A right-click on pane `pane`: the program's, when its terminal is labelled to send
    /// right-clicks there (`herdr.right-click=program`) and it tracks the mouse, unless Shift is
    /// held; otherwise the terminal's menu (ticket 026), without the pane items in the peek.
    pub fn pane_right_click(&mut self, pane: &str, p: PointerEvent, tx: &mut Tx) {
        if self.ios_long_press(pane, p) {
            self.after_input(tx);
            return;
        }
        let Some(address) = self.surface_address(pane) else {
            return;
        };
        let to_program = self
            .model
            .world()
            .terminal(&address)
            .is_some_and(|t| herdr_shared::labels::right_click_to_program(&t.labels));
        let mods = tx.mods();
        let (x, y) = self.grid_px(&address, p.x, p.y);
        let for_program = to_program
            && !mods.shift
            && self.viewers.get(&address).is_some_and(Viewer::tracks_mouse);
        // The label decides, not the focus: a right-click for the program takes its pane, as
        // a click does.
        let in_use = for_program && self.use_pane(pane, &address, tx);
        match self.viewers.get(&address) {
            Some(viewer) if in_use => {
                for action in [MouseAction::Press, MouseAction::Release] {
                    viewer.terminal.mouse(MouseEvent {
                        action,
                        button: Some(MouseButton::Right),
                        mods: term_mods(mods),
                        x,
                        y,
                        any_button_pressed: false,
                    });
                }
            }
            // The peek's terminal: its menu, with no pane items.
            _ if pane == PEEK => {
                self.step(tx.clock(), Action::PeekMenu);
            }
            _ => {
                self.step(tx.clock(), Action::TerminalMenu(pane.to_owned()));
            }
        }
        self.after_input(tx);
    }

    /// Files dropped on pane `pane`: their paths typed in, quoted for the shell, as a paste.
    /// The pane takes focus first, as a click would. In a window in the background no pane is
    /// in use, and the paste goes anyway, as in Herdr app: the person asked for it. It takes
    /// the pane's grid with it ([`State::send_data`]), so the core doesn't apply a stale one.
    pub fn pane_dropped(&mut self, pane: &str, paths: &[PathBuf], tx: &mut Tx) {
        if let Some(address) = self.surface_address(pane) {
            self.use_pane(pane, &address, tx);
            self.drop_files(&address, paths.to_vec());
        }
        self.after_input(tx);
    }

    /// The root's `on_paste_content`: a paste Rune delivers (its Edit menu, a script) goes to
    /// the terminal the keyboard is in.
    pub fn pasted(&mut self, content: &ClipboardContent, tx: &mut Tx) {
        if let Some(address) = self.typing_into() {
            self.paste_content(&address, content);
        }
        self.after_input(tx);
    }

    /// What the clipboard held, pasted into a terminal as Herdr app pastes it: copied files as
    /// if dropped, else the text, else (an image alone) Ctrl+V for the program to read it.
    pub fn paste_content(&mut self, address: &str, content: &ClipboardContent) {
        if !content.files().is_empty() {
            self.drop_files(address, content.files().to_vec());
        } else if !content.text().is_empty() {
            self.paste_text(address, content.text());
        } else if let Some(image) = content.image() {
            self.paste_image(address, Some(image));
        }
    }

    /// An image for a terminal's program. One on another machine reads that machine's
    /// clipboard, so the image is sent beside it as a PNG and its path pasted; a local program
    /// reads the clipboard itself when it hears Ctrl+V (Herdr app's `paste_image`).
    fn paste_image(&mut self, address: &str, image: Option<&rune::ClipboardImage>) {
        if self.on_this_device(address) {
            if let Some(viewer) = self.viewers.get(address) {
                viewer.terminal.key(ctrl_v());
            }
        } else if let Some(image) = image {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            self.send(
                address,
                vec![Upload::Bytes {
                    name: format!("herdr-paste-{stamp}.png"),
                    data: image.png().into(),
                }],
            );
        }
    }

    /// Text pasted into a terminal, framed for its modes (bracketed paste). Like Herdr app it
    /// never asks before pasting text that could run commands; unsafe control bytes are still
    /// replaced.
    fn paste_text(&mut self, address: &str, text: &str) {
        if let Some(viewer) = self.viewers.get(address) {
            viewer.terminal.paste(text, true);
        }
    }

    /// [`State::paste_text`], also into a terminal whose stream is down for now (its pane
    /// detached while the iOS app was away): its input then waits for the stream
    /// ([`Viewer::held`]), as input for a stream that isn't up is otherwise dropped. It's
    /// encoded now, for the program's modes as the terminal last had them: attaching again
    /// resets the terminal first, and the repaint brings the modes back only partway through,
    /// so a paste encoded after the reset could miss bracketed paste. The reset is queued only
    /// once the core answers the attach, so a paste for a detached pane comes before it; one
    /// made in the frame between that answer and the app hearing it can come after.
    fn paste_when_attached(&mut self, address: &str, text: String) {
        let Some(viewer) = self.viewers.get_mut(address) else {
            return;
        };
        if matches!(viewer.attach, Attach::Want { .. } | Attach::Attaching) {
            viewer.pastes_due += 1;
        }
        viewer.terminal.paste(&text, true);
    }

    /// `App::on_close` and `App::on_quit`: the last save of the window's place and the view.
    pub fn on_close(s: &mut State, _tx: &mut Tx) {
        s.window.save();
        if let Some(home) = &s.home {
            home.save_now(VIEW, s.model.saved_view().to_json());
        }
        // The socket goes with the window, even when the process ends before the state drops.
        s.control = None;
        latency::finish();
    }
}

/// The device scale of a headless run (`--snap` and the like), Rune's `--scale` (2 by default),
/// or `None` in a window.
fn headless_scale() -> Option<f32> {
    if !rune::is_headless() {
        return None;
    }
    let args: Vec<String> = std::env::args().collect();
    let value = args.iter().enumerate().find_map(|(i, arg)| {
        arg.strip_prefix("--scale=").map(str::to_owned).or_else(|| {
            (arg == "--scale")
                .then(|| args.get(i + 1).cloned())
                .flatten()
        })
    });
    Some(
        value
            .and_then(|v| v.parse().ok())
            .filter(|s: &f32| *s > 0.0)
            .unwrap_or(2.0),
    )
}

/// The whole lines in `lines`, toward zero. Rune divides the wheel's points by the zoom and
/// [`State::pane_wheel`] multiplies them back, so 27 lines can come back as 26.99997: lines are
/// counted to a thousandth first.
pub fn whole(lines: f32) -> f32 {
    ((lines * 1000.0).round() / 1000.0).trunc()
}

/// Ctrl+V, for a program to read the clipboard's image itself.
fn ctrl_v() -> terminal::KeyEvent {
    terminal::KeyEvent {
        unshifted: Some('v'),
        ..terminal::KeyEvent::press(GHOSTTY_KEY_V, terminal::Mods::CTRL)
    }
}

/// Paths as a shell reads them, each followed by a space: as they are when plain, else
/// single-quoted, as Herdr app types a drop (`quote_paths`). Agents read a dropped image that
/// way.
pub fn quote_paths(paths: &[String]) -> String {
    let plain = |p: &str| {
        !p.is_empty()
            && p.chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-+=,:@%~".contains(c))
    };
    let mut out = String::new();
    for p in paths {
        if plain(p) {
            out.push_str(p);
        } else {
            out.push('\'');
            out.push_str(&p.replace('\'', "'\\''"));
            out.push('\'');
        }
        out.push(' ');
    }
    out
}
