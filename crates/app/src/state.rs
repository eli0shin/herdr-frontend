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

pub const TERMINAL_POINTS: f32 = 14.0;

pub const HISTORY: u64 = 2000;

pub const RESIZE_EVERY: f64 = 0.025;

pub const REASSERT_AFTER: [f64; 2] = [0.1, 1.0];

pub const SPLIT_GAP: f32 = 1.0;

const SETTLE: Duration = Duration::from_secs(5);

const ENCODE_WAIT: Duration = Duration::from_millis(2);

const ECHO_WAIT: Duration = Duration::from_millis(4);

const WHEEL_NOTCH: f32 = 40.0;

const LINES_PER_NOTCH: f32 = 3.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Offline,
    Connecting,
    Connected,
    Down(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attach {
    Want { fresh: bool },
    Attaching,
    Attached,
    Ended,
    Failed,
}

pub struct Viewer {
    pub address: String,
    pub terminal: Terminal,
    pub pane: Option<TerminalPane>,
    key: String,
    focused: bool,
    pub attach: Attach,
    vt: (u16, u16, u32, u32),
    core: (u16, u16),
    taken: Vec<(u16, u16)>,
    heard: Vec<(u16, u16)>,
    told_facts: Option<Display>,
    told_grid: Option<GridSize>,
    sized: bool,
    resized_at: f64,
    reasserts: Vec<f64>,
    moved: bool,
    focus_sent: bool,
    automatic_input: bool,
    pub preedit: Option<String>,
    pub find: Option<FindBar>,
    wheel: f32,
    scrolls: VecDeque<(u64, f32)>,
    hovering_link: bool,
    pastes_due: usize,
    held: Vec<Vec<u8>>,
}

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

    fn scroll_rows(&mut self, rows: f32) {
        let seq = self.terminal.scroll_rows(rows);
        self.scrolls.push_back((seq, rows));
        self.ahead();
    }

    fn ahead(&mut self) {
        if let Some(pane) = &mut self.pane {
            pane.ahead = self.scrolls.iter().map(|&(_, rows)| rows).sum();
        }
    }

    fn take(&mut self, grid: GridSize, cell: CellSize) {
        let grid = (grid.columns, grid.rows);
        if self.taken.last().copied().unwrap_or(self.core) != grid {
            self.taken.push(grid);
        }
        self.resize_to(grid, cell);
    }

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

    fn shown(&self) -> Option<&terminal::Snapshot> {
        self.pane.as_ref().map(|p| &p.snapshot)
    }

    fn tracks_mouse(&self) -> bool {
        self.shown().is_some_and(|s| s.modes.mouse_tracking)
    }

    fn cell_at(&self, x: f32, y: f32) -> Option<(u16, u16)> {
        let s = self.shown()?;
        if s.cell_width == 0 || s.cell_height == 0 || x < 0.0 || y < 0.0 {
            return None;
        }
        let col = (x / s.cell_width as f32) as u16;
        let row = (y / s.cell_height as f32) as u16;
        (col < s.cols && row < s.rows).then_some((col, row))
    }

    fn link_at(&self, x: f32, y: f32) -> bool {
        let (Some(s), Some((col, row))) = (self.shown(), self.cell_at(x, y)) else {
            return false;
        };
        s.link
            .iter()
            .any(|span| span.row == row && (span.start..=span.end).contains(&col))
    }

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

    fn url_text_at(&self, x: f32, y: f32) -> bool {
        let (Some(s), Some((col, row))) = (self.shown(), self.cell_at(x, y)) else {
            return false;
        };
        s.found_link(col, row)
            .is_some_and(|link| model::links::device_opens(&link.target))
    }
}

pub(crate) fn hyperlinked_url(link: &terminal::Link) -> bool {
    link.hyperlink && model::links::device_opens(&link.target)
}

pub(crate) fn any_url(link: &terminal::Link) -> bool {
    model::links::device_opens(&link.target)
}

#[derive(Clone, Debug, PartialEq)]
enum Gesture {
    Report(MouseButton),
    Link {
        cell: (u16, u16),
        press: MouseEvent,
        repeat: bool,
    },
    Select,
}

#[derive(Clone, Debug, PartialEq)]
struct Press {
    address: String,
    gesture: Gesture,
}

#[derive(Default)]
struct Ui {
    focus: Option<Focus>,
    wake: Option<f64>,
    window: Vec<AppCommand>,
    keys: Vec<KeyEvent>,
    copy: Option<String>,
    paste: Vec<String>,
    paste_image: Vec<String>,
    focus_key: Option<String>,
    open: Vec<String>,
    open_for: Vec<(String, String, String)>,
    reveal: Option<(&'static str, String)>,
}

struct DividerDrag {
    container: String,
    index: usize,
    before: Vec<(String, herdr_shared::Size)>,
    moved: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GripDrag {
    pub pane: String,
    tab: String,
    from: (f32, f32),
    moving: bool,
    pub target: Option<(String, model::Edge)>,
}

const GRIP_SLOP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sidebar {
    pub width: f32,
    pub hidden: bool,
    dragged_from: Option<f32>,
    for_jump: bool,
}

impl Sidebar {
    pub fn shown(&self) -> Option<f32> {
        (!self.hidden).then_some(self.width)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    w: f32,
    h: f32,
}

pub struct State {
    pub model: Model,
    link: Box<dyn Link>,
    started: bool,
    waker: Option<rune::Waker>,
    pub urgent_waker: Option<rune::Waker>,
    echo_waited: (f64, Duration),
    pub status: Status,
    paused: bool,
    pub viewers: BTreeMap<String, Viewer>,
    pub panes: Vec<TerminalPane>,
    pub font: Font,
    ui_family: Option<&'static str>,
    pub theme: Theme,
    pub look: Look,
    pub chrome: Chrome,
    pub config: Config,
    sources: Sources,
    watcher: Option<ConfigWatcher>,
    stamp: Option<Stamp>,
    saved_zoom: Option<SavedZoom>,
    images: Option<ImageCache>,
    icons: RefCell<BTreeMap<(String, u32), rune::Image>>,
    pub sidebar: Sidebar,
    pub shared: Shared,
    pub agents: Tracker,
    pub list: agents::List,
    agents_stale: bool,
    agents_refresh_at: f64,
    face: RefCell<Option<Face>>,
    centered: RefCell<Centered>,
    scale: f32,
    area: Option<Area>,
    column: Option<Area>,
    peek_area: Option<Area>,
    window_points: (f32, f32),
    window_active: bool,
    in_use: Option<String>,
    synchronous: bool,
    home: Option<Home>,
    control: Option<Control>,
    tap: Option<Tap>,
    pub window: Keeper,
    pub native_spinners: bool,
    pub over_layer: bool,
    rings_held: std::cell::Cell<bool>,
    pub ios: Option<Box<crate::ios::Ios>>,
    ui: Ui,
    tick_at: Option<f64>,
    now: f64,
    pub toasts: Toasts,
    sends: send::Sends,
    pub updates: Updates,
    keys: Option<Watcher>,
    keys_read: Option<String>,
    pub keys_every: Duration,
    pub popup_field: TextEdit,
    list_cursor: Option<usize>,
    tab_revealed: Option<String>,
    pub picker_earlier: bool,
    pub menu_at: Option<(f32, f32)>,
    keys_problem: Option<String>,
    pub reveal: Option<fn(&std::path::Path)>,
    pub revealed: Vec<std::path::PathBuf>,
    redraw: bool,
    pub option_as_alt: OptionAsAlt,
    keys_down: Vec<(String, terminal::Key)>,
    press: Option<Press>,
    pub grip_hover: Option<String>,
    pub grip_drag: Option<GripDrag>,
    divider_drag: Option<DividerDrag>,
    pub hello: Option<Box<herdr_proto::Hello>>,
    pub machines: crate::machines::Machines,
    spare_edit: TextEdit,
    pointer: Option<(String, f32, f32)>,
    pub wheel: crate::view::wheel::Offsets,
}

impl Default for State {
    fn default() -> State {
        State::new(Box::new(Offline), None, Keeper::default())
    }
}

pub fn pane_key(id: &str) -> String {
    format!("pane-{}", id.replace('/', ":"))
}

pub const PEEK: &str = "@peek";

pub const PEEK_KEY: &str = "peek-terminal";

pub fn surface_key(pane: &str) -> String {
    if pane == PEEK {
        PEEK_KEY.to_owned()
    } else {
        pane_key(pane)
    }
}

pub fn tab_key(id: &str) -> String {
    format!("tab-{}", id.replace('/', ":"))
}

pub fn wall_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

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

fn user_home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

impl State {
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
        let stamp = home.as_ref().map(|_| sources.stamp());
        let config = match &home {
            Some(_) => Config::load(&sources, None),
            None => Config::default(),
        };
        let shared = Shared::load(home.as_ref().map(|h| h.state()));
        let times = shared::load_times(home.as_ref().map(|h| h.state()));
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

    pub fn spinners_native(&self) -> bool {
        let scrolling =
            crate::spinners::SCROLL_HANDOVER && self.wheel.moving(crate::spinners::SCROLL_HOLD);
        self.rings_held.set(self.native_spinners && scrolling);
        self.native_spinners && !scrolling && (self.over_layer || !self.over_shell())
    }

    fn over_shell(&self) -> bool {
        matches!(
            self.model.mode(),
            model::Mode::Popup(_) | model::Mode::Copy(_)
        ) || self.model.peeked().is_some()
    }

    pub fn redraw_soon(&mut self) {
        self.redraw = true;
        if let Some(wake) = &self.urgent_waker {
            wake();
        }
    }

    pub fn rings_due_back(&self) -> bool {
        self.rings_held.get() && !self.wheel.moving(crate::spinners::SCROLL_HOLD)
    }

    pub fn take_rings_due_back(&self) -> bool {
        let due = self.rings_due_back();
        if due {
            self.rings_held.set(false);
        }
        due
    }

    pub fn window_points(&self) -> (f32, f32) {
        self.window_points
    }

    pub fn view_size(&self) -> (f32, f32) {
        let (w, h) = self.window_points;
        let k = self.zoom();
        (w / k, h / k)
    }

    pub fn background(&self) -> rune::Color {
        self.theme
            .background
            .map_or(self.chrome.canvas, crate::view::terminal::look::color)
    }

    pub fn config_dir(&self) -> std::path::PathBuf {
        match &self.home {
            Some(home) => home.config().to_owned(),
            None => crate::control::config_home(),
        }
    }

    pub fn file_problems(&self) -> Vec<String> {
        let mut out = self.config.problems.clone();
        out.extend(self.keys_problem.iter().map(|p| format!("keys.json: {p}")));
        out
    }

    pub fn with_settings(&mut self, settings: Settings) {
        let config = Config::from_settings(settings);
        self.configure(config);
    }

    pub fn zoom(&self) -> f32 {
        SavedZoom::applied(self.saved_zoom, self.config.settings.zoom)
    }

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
        self.updates.check_every(s.update_check_every());
        self.icons.borrow_mut().clear();
        if look {
            self.theme = config.theme.terminal();
            self.look = config.theme.look(s.minimum_contrast);
            self.chrome = config.theme.chrome();
            for viewer in self.viewers.values() {
                viewer.terminal.set_theme(self.theme.clone());
            }
        }
        let programs = config.programs.clone();
        self.model.set_front(model::Front::new(move |t| {
            let p = programs.of_terminal(t);
            p.shell || p.agent
        }));
        self.config = config;
    }

    pub fn ui_font(&self, size: f32, weight: f32) -> TextStyle {
        let style = TextStyle::new(size, weight);
        match self.ui_family {
            Some(family) => style.family(Family::Named(family)),
            None => style,
        }
    }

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

    fn save_zoom(&self) {
        self.save_zoom_over(self.config.settings.zoom);
    }

    fn save_zoom_over(&self, settings: f32) {
        let Some(home) = &self.home else { return };
        let saved = self.saved_zoom.unwrap_or(SavedZoom {
            zoom: settings,
            settings,
        });
        home.save(ZOOM, saved.to_json());
    }

    fn zoomed(&mut self) {
        if self.area.is_none() {
            let (w, h) = self.window_points;
            self.window_sized_points(w, h, self.zoom());
        }
    }

    pub fn window_status(&self) -> Map<String, Value> {
        let mut status = Map::new();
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

    pub fn window_sized(&mut self, w: f32, h: f32) {
        self.window_points = (w, h);
        if self.area.is_some() {
            return;
        }
        self.window_sized_points(w, h, self.zoom());
    }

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

    pub fn window_column(&self) -> f32 {
        self.window_points.1 / self.zoom()
    }

    pub fn top_bar(&self, column: f32, scale: f32) -> TopBar {
        self.top_bar_with(column, scale, self.model.column_gaps())
    }

    fn top_bar_with(&self, column: f32, scale: f32, gaps: usize) -> TopBar {
        TopBar::over(
            column,
            gaps as f32 * SPLIT_GAP,
            self.face(scale).metrics.cell_height,
            scale,
        )
    }

    pub fn tab_area(&self, column: [f32; 2], scale: f32) -> model::Rect {
        self.tab_area_with(column, scale, self.model.column_gaps())
    }

    fn tab_area_with(&self, column: [f32; 2], scale: f32, gaps: usize) -> model::Rect {
        let [w, h] = column;
        let bar = self.top_bar_with(h, scale, gaps);
        model::Rect::new(0.0, 0.0, w, (h - bar.height).max(0.0))
    }

    fn set_geometry(&mut self, now: f64, area: model::Rect) {
        let geometry = self.tab_geometry(area, self.scale);
        self.step(now, Event::Geometry(geometry));
    }

    pub fn tab_geometry(&self, area: model::Rect, scale: f32) -> model::Geometry {
        model::Geometry {
            area,
            gap: SPLIT_GAP,
            zoom: 1.0,
            cell: self.face(scale).cell_pt(),
        }
    }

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

    pub fn connect(&mut self, link: Box<dyn Link>) {
        self.link = link;
        self.started = false;
        self.status = Status::Connecting;
        if let Some(waker) = self.waker.clone() {
            self.link.start(waker);
            self.started = true;
        }
    }

    pub fn face(&self, scale: f32) -> Face {
        let mut face = self.face.borrow_mut();
        match face.as_ref() {
            Some(f) if f.scale == scale => f.clone(),
            _ => {
                let made = self
                    .font
                    .at(scale)
                    .expect("the terminal font measures at every scale");
                let made = self.centered.borrow_mut().face(made);
                *face = Some(made.clone());
                made
            }
        }
    }

    pub fn window_active(&self) -> bool {
        self.window_active
    }

    pub fn in_use(&self) -> Option<&str> {
        self.in_use.as_deref()
    }

    pub fn step(&mut self, now: f64, input: impl Into<Input>) -> bool {
        self.now = self.now.max(now);
        let before = self.model.mode().clone();
        let held_before = self.model.held_shown();
        let effects = self.model.step(self.now, input);
        self.agents_stale = true;
        let handled = effects.handled;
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
        if self.model.held_shown() != held_before {
            self.redraw = true;
        }
        for pick in picks {
            self.carry_out(pick);
        }
        self.relist(false);
        handled
    }

    fn mode_changed(&mut self, before: &model::Mode) {
        let mode = self.model.mode().clone();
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
            model::Mode::Copy(_) => {}
            model::Mode::Normal | model::Mode::Prefix { .. } => {}
        }
    }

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

    pub fn pick_row(&mut self, i: usize, tx: &mut Tx) {
        self.relist(false);
        self.step(tx.clock(), Event::PopupCursor(i));
        self.act(Action::Popup(PopupAction::Choose), tx);
    }

    pub fn toggle_row(&mut self, i: usize, tx: &mut Tx) {
        self.relist(false);
        self.step(tx.clock(), Event::PopupCursor(i));
        self.act(Action::Popup(PopupAction::Toggle), tx);
    }

    pub fn set_hidden_machines(&mut self, hidden: std::collections::BTreeSet<String>) {
        let value = if hidden.is_empty() {
            Value::Null
        } else {
            json!(hidden)
        };
        self.share(agents::HIDDEN_MACHINES_KEY, value);
        self.redraw = true;
    }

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

    pub fn toast(&mut self, toast: Toast) {
        if toast::about_hidden_machine(&toast, &self.shared.hidden_machines()) {
            return;
        }
        let due = self.toasts.push(toast, self.now);
        self.wake_at(due);
        self.redraw = true;
    }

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

    pub fn copy_from_toast(&mut self, id: u64, tx: &mut Tx) {
        if let Some(text) = self.toasts.copied(id) {
            self.ui.copy = Some(text);
            self.redraw = true;
            self.apply_ui(tx);
        }
    }

    fn alert(&mut self, raise: &herdr_shared::Raise) {
        let programs = &self.config.programs;
        let toast = self
            .model
            .alert_toast(raise, |app| programs.of(Some(app), &[]).name);
        if let Some(toast) = toast {
            self.toast(toast);
        }
    }

    fn size_run(&self, token: Token, run: &mut TerminalRun) {
        let Some(column) = self.column.filter(|_| self.area.is_some()) else {
            return;
        };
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

    fn app_command(&mut self, command: AppCommand) {
        match command {
            AppCommand::Quit | AppCommand::CloseWindow | AppCommand::Maximize => {
                self.ui.window.push(command)
            }
            AppCommand::ToggleSidebar => {
                let before = self.sidebar.shown();
                self.sidebar.hidden = !self.sidebar.hidden;
                self.sidebar_resized(before);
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
                    Some(keys) => keys.reset(),
                    None => {
                        self.toast(Toast::new(Level::Info, "Keys reset", "Eli's keys are back"))
                    }
                }
            }
            AppCommand::ZoomIn => self.zoom_by(1),
            AppCommand::ZoomOut => self.zoom_by(-1),
            AppCommand::ZoomReset => self.zoom_by(0),
            AppCommand::Hide | AppCommand::HideOthers => self.not_yet(&Action::App(command)),
            AppCommand::LayoutSwitch => {}
            AppCommand::Update => {
                if let Some(toast) = self.updates.update_now() {
                    self.toast(toast);
                }
                self.redraw = true;
            }
        }
    }

    fn hear_updates(&mut self) {
        for note in self.updates.drain() {
            match note {
                update::Note::Toast(toast) => self.toast(toast),
                update::Note::Restart => self.ui.window.push(AppCommand::Quit),
            }
            self.redraw = true;
        }
    }

    fn restart(&mut self) {
        match self.updates.relaunch() {
            Ok(()) => self.ui.window.push(AppCommand::Quit),
            Err(why) => self.toast(Toast::new(Level::Error, "Can't restart", why)),
        }
    }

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

    fn terminal_command(&mut self, address: &str, command: TerminalCommand) {
        if command == TerminalCommand::Action(TerminalAction::Search) {
            self.open_find(address);
            return;
        }
        let Some(viewer) = self.viewers.get(address) else {
            return;
        };
        match command {
            TerminalCommand::Action(TerminalAction::Send(text)) => {
                viewer.terminal.input(text.into_bytes())
            }
            TerminalCommand::Action(TerminalAction::Paste) => self.ui.paste.push(address.into()),
            TerminalCommand::Action(TerminalAction::Copy) => {
                viewer.terminal.copy(Some(terminal::KeyEvent {
                    unshifted: Some('c'),
                    ..terminal::KeyEvent::press(GHOSTTY_KEY_C, terminal::Mods::SUPER)
                }))
            }
            TerminalCommand::Action(TerminalAction::PasteImage) => {
                self.ui.paste_image.push(address.into())
            }
            TerminalCommand::Action(TerminalAction::SelectAll) => viewer.terminal.select_all(),
            TerminalCommand::Action(TerminalAction::Search) => {}
            TerminalCommand::CopyStart => viewer.terminal.copy_mode_start(),
            TerminalCommand::Copy(command) => viewer.terminal.copy_mode(command),
            TerminalCommand::CopyEnd => viewer.terminal.copy_mode_end(),
        }
    }

    fn surface_of(&self, address: &str) -> Option<String> {
        if self.model.peeked() == Some(address) {
            Some(PEEK.to_owned())
        } else {
            self.model.world().pane_of(address)
        }
    }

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

    pub fn find_typed(&mut self, address: &str, tx: &mut Tx) {
        if let Some(viewer) = self.viewers.get(address)
            && let Some(bar) = &viewer.find
        {
            viewer.terminal.find(bar.edit.text.clone());
        }
        self.after_input(tx);
    }

    pub fn search(&mut self, address: &str, query: &str) {
        if let Some(viewer) = self.viewers.get_mut(address) {
            let bar = viewer.find.get_or_insert_with(FindBar::default);
            bar.edit = TextEdit::new(query);
            viewer.terminal.find(query);
        }
        self.redraw = true;
    }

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

    pub fn find_edit(&mut self, address: &str) -> &mut TextEdit {
        match self.viewers.get_mut(address).and_then(|v| v.find.as_mut()) {
            Some(bar) => &mut bar.edit,
            None => &mut self.spare_edit,
        }
    }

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
        changed |= self.drain_control(now);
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
        if crate::spinners::became_ready() {
            self.native_spinners = true;
            changed = true;
        }
        changed |= self.take_rings_due_back();
        changed | std::mem::take(&mut self.redraw)
    }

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
            self.agents_stale = false;
        }
        if changed && self.model.mode().popup().and_then(PopupState::popup) == Some(Popup::PrFinder)
        {
            self.relist(false);
            self.agents_stale = false;
        }
        if !self.sidebar.hidden {
            self.agents_refresh_at = now + agents::REFRESH_EVERY;
            self.wake_at(self.agents_refresh_at);
        } else {
            self.agents_refresh_at = f64::INFINITY;
        }
        changed
    }

    pub fn share(&mut self, key: &str, value: Value) {
        if self.shared.set(key, value) {
            shared::save(self.home.as_ref(), &self.shared);
            self.agents_stale = true;
        }
    }

    pub fn set_sort(&mut self, sort: Sort) {
        self.share(agents::SORT_KEY, json!(sort.as_str()));
        self.redraw = true;
    }

    pub fn fold(&mut self, address: &str, tx: &mut Tx) {
        self.agents.toggle_fold(address);
        self.agents_stale = true;
        self.pump(tx.clock());
        self.apply_ui(tx);
    }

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

    pub fn serve_harness(&mut self, tap: Tap) {
        self.tap = Some(tap);
    }

    fn serve(&mut self, waker: rune::Waker) {
        let Some(home) = &self.home else { return };
        if self.control.is_some() || self.ios.is_some() {
            return;
        }
        match Control::listen(home.state().join(control::SOCKET), move || waker()) {
            Ok(control) if self.tap.is_some() => self.control = Some(control.with_probes()),
            Ok(control) => self.control = Some(control),
            Err(e) => eprintln!("horde: not serving ls, do and status: {e}"),
        }
    }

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
        }
    }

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

    fn px(&self, points: f32) -> u32 {
        (points * self.scale + 1e-3).floor().max(0.0) as u32
    }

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
        let mut reassert = None;
        if self.in_use != in_use {
            if let Some(old) = self.in_use.take()
                && let Some(viewer) = self.viewers.get_mut(&old)
            {
                if viewer.focus_sent && viewer.attach == Attach::Attached {
                    self.link.send(&old, Out::Focus(false));
                }
                viewer.focus_sent = false;
                viewer.reasserts.clear();
            }
            reassert.clone_from(&in_use);
            self.in_use = in_use;
        } else if let Some(address) = &self.in_use
            && let Some(viewer) = self.viewers.get_mut(address)
            && viewer.reasserts.first().is_some_and(|&at| now >= at)
        {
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
                viewer.told_grid = None;
            }
        }
        let display = self.display();
        let mut claims = Vec::new();
        for (address, grid) in shown {
            let viewer = self.viewers.get_mut(&address).expect("attached above");
            viewer.sized = true;
            if viewer.told_facts.as_ref() != Some(&display) {
                self.link.send(&address, Out::Facts(display.clone()));
                viewer.told_facts = Some(display.clone());
            }
            let reasserting = reassert.as_deref() == Some(address.as_str());
            if reasserting {
                viewer.told_grid = None;
            }
            if viewer.told_grid != Some(grid) {
                let due = viewer.resized_at + RESIZE_EVERY;
                if viewer.told_grid.is_some() && now < due {
                    self.ui.wake = Some(self.ui.wake.map_or(due, |w| w.min(due)));
                } else {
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

    fn own(&mut self, address: &str) {
        if let Some(claim) = self.model.claim(address) {
            self.carry_out(claim);
        }
    }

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

    fn drain_terminals(&mut self) -> bool {
        let shown: Vec<String> = self.model.visible_terminals();
        let mut changed = false;
        let mut links = Vec::new();
        let mut tapped = Vec::new();
        let mut yanked = Vec::new();
        let mut reports_on = Vec::new();
        let mut typed_into = Vec::new();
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
        for (address, link) in links {
            if let Some(pane) = self.model.world().pane_of(&address) {
                self.step(self.now, Action::OpenLink { pane, link });
                changed = true;
            }
        }
        changed
    }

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
        self.link.send(address, Out::Input(bytes));
        if let Some(viewer) = self.viewers.get_mut(address) {
            latency::mark(latency::Stage::Sent, viewer.terminal.id());
            viewer.moved = false;
        }
    }

    fn grid_to_hold(&self, address: &str) -> Option<GridSize> {
        match self.rect_of(address) {
            Some(rect) => Some(self.grid_for(rect)),
            None => self.model.world().terminal(address).map(|t| GridSize {
                columns: t.cols.max(1),
                rows: t.rows.max(1),
            }),
        }
    }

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

    pub fn setup(s: &mut State, waker: rune::Waker) {
        s.waker = Some(waker.clone());
        s.centered.borrow_mut().start(waker.clone());
        if let Some(scale) = headless_scale() {
            s.face(scale);
        }
        s.serve(waker.clone());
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

    pub fn on_focus(s: &mut State, active: bool, tx: &mut Tx) {
        s.window_active = active;
        s.step(tx.clock(), Event::WindowActive(active));
        if !active {
            for viewer in s.viewers.values_mut() {
                viewer.set_preedit(None);
            }
        }
        s.pump(tx.clock());
        s.apply_ui(tx);
    }

    fn measured(&mut self, area: Area) {
        self.area = Some(area);
        self.set_geometry(self.now, model::Rect::new(0.0, 0.0, area.w, area.h));
    }

    fn sidebar_resized(&mut self, before: Option<f32>) {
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

    pub fn peek_area_w(&self) -> Option<f32> {
        self.peek_area.map(|a| a.w)
    }

    fn surface_address(&self, pane: &str) -> Option<String> {
        if pane == PEEK {
            self.model.peeked().map(str::to_owned)
        } else {
            self.model.world().address_of(pane).map(str::to_owned)
        }
    }

    pub fn pane_focus(&mut self, pane: &str, gained: bool, tx: &mut Tx) {
        if !gained {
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

    fn use_pane(&mut self, pane: &str, address: &str, tx: &mut Tx) -> bool {
        if pane != PEEK && self.model.focused_pane().as_deref() != Some(pane) {
            self.step(tx.clock(), Action::FocusPane(pane.to_owned()));
        }
        self.reclaim(address);
        self.pump(tx.clock());
        self.in_use() == Some(address)
    }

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

    fn after_input(&mut self, tx: &mut Tx) {
        if self.synchronous {
            self.pump(tx.clock());
        }
        self.apply_ui(tx);
    }

    fn typing_into(&self) -> Option<String> {
        let address = self.model.keyboard_terminal()?;
        self.viewers
            .contains_key(address)
            .then(|| address.to_owned())
    }

    pub fn on_ime(s: &mut State, ime: &Ime, tx: &mut Tx) -> bool {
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
            tx.live_only();
            return;
        }
        self.grip_hover = over;
    }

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

    pub fn act(&mut self, action: Action, tx: &mut Tx) {
        let opened = matches!(action, Action::FocusAgent(_) | Action::Peek(_));
        self.step(tx.clock(), action);
        self.pump(tx.clock());
        if opened {
            self.ios_opened();
        }
        self.apply_ui(tx);
    }

    pub fn keymap_key(&mut self, ev: &KeyEvent, terminal: bool, tx: &mut Tx) -> bool {
        let Some(press) = chord::press(ev, tx.key_base()) else {
            return false;
        };
        let before = (
            self.model.focused_pane(),
            self.model.peeked().map(str::to_owned),
        );
        let plain = !(ev.mods.ctrl || ev.mods.alt || chord::command(ev.mods));
        let jumping = matches!(self.model.mode(), model::Mode::Popup(PopupState::Jump(_)))
            && ev.key != rune::Key::Escape
            && plain;
        let handled = self.step(tx.clock(), Event::Key { press, terminal });
        self.pump(tx.clock());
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
        if in_field && ev.key != rune::Key::Tab {
            return false;
        }
        tx.focus(target, false);
        true
    }

    pub fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if tx.focused().is_some() {
            return false;
        }
        let pane = s.keyboard_surface();
        if s.keymap_key(ev, pane.is_some(), tx) {
            return true;
        }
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

    pub fn terminal_has_keyboard(&self, tx: &Tx) -> bool {
        match tx.focused() {
            Some(focused) => focused.starts_with("pane-") || focused == PEEK_KEY,
            None => self.keyboard_surface().is_some(),
        }
    }

    pub fn keyboard_surface(&self) -> Option<String> {
        if self.model.peeked().is_some() {
            Some(PEEK.to_owned())
        } else {
            self.model.focused_pane()
        }
    }

    fn grid_px(&self, address: &str, x: f32, y: f32) -> (f32, f32) {
        self.px_from(address, x, y, TerminalPane::worker_nudge_px)
    }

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

    fn address_at(&self, source: &str, x: f32, y: f32) -> Option<(String, String)> {
        let snapshot = self.viewers.get(source)?.shown()?;
        let (word, _) = crate::view::peek::word_at(snapshot, x, y)?;
        let live = self.model.world().live().map(|t| t.address.as_str());
        let address = model::peek::terminal_address(&word, source, live)?;
        Some((address, word))
    }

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

    pub fn pane_wheel(&mut self, pane: &str, ev: &WheelEvent, tx: &mut Tx) -> bool {
        let Some(address) = self.surface_address(pane) else {
            return false;
        };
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
            let rows = dy * speed / line;
            if rows != 0.0 && rows.is_finite() {
                viewer.scroll_rows(rows);
                self.after_input(tx);
            }
            return true;
        }
        let lines = if notched {
            let ticks = dy * zoom / WHEEL_NOTCH;
            if ticks == 0.0 {
                0
            } else {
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
            let viewer = self.viewers.get_mut(&address).expect("found above");
            viewer.scroll_rows(lines as f32);
        }
        self.after_input(tx);
        true
    }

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
            _ if pane == PEEK => {
                self.step(tx.clock(), Action::PeekMenu);
            }
            _ => {
                self.step(tx.clock(), Action::TerminalMenu(pane.to_owned()));
            }
        }
        self.after_input(tx);
    }

    pub fn pane_dropped(&mut self, pane: &str, paths: &[PathBuf], tx: &mut Tx) {
        if let Some(address) = self.surface_address(pane) {
            self.use_pane(pane, &address, tx);
            self.drop_files(&address, paths.to_vec());
        }
        self.after_input(tx);
    }

    pub fn pasted(&mut self, content: &ClipboardContent, tx: &mut Tx) {
        if let Some(address) = self.typing_into() {
            self.paste_content(&address, content);
        }
        self.after_input(tx);
    }

    pub fn paste_content(&mut self, address: &str, content: &ClipboardContent) {
        if !content.files().is_empty() {
            self.drop_files(address, content.files().to_vec());
        } else if !content.text().is_empty() {
            self.paste_text(address, content.text());
        } else if let Some(image) = content.image() {
            self.paste_image(address, Some(image));
        }
    }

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

    fn paste_text(&mut self, address: &str, text: &str) {
        if let Some(viewer) = self.viewers.get(address) {
            viewer.terminal.paste(text, true);
        }
    }

    fn paste_when_attached(&mut self, address: &str, text: String) {
        let Some(viewer) = self.viewers.get_mut(address) else {
            return;
        };
        if matches!(viewer.attach, Attach::Want { .. } | Attach::Attaching) {
            viewer.pastes_due += 1;
        }
        viewer.terminal.paste(&text, true);
    }

    pub fn on_close(s: &mut State, _tx: &mut Tx) {
        s.window.save();
        if let Some(home) = &s.home {
            home.save_now(VIEW, s.model.saved_view().to_json());
        }
        s.control = None;
        latency::finish();
    }
}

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

pub fn whole(lines: f32) -> f32 {
    ((lines * 1000.0).round() / 1000.0).trunc()
}

fn ctrl_v() -> terminal::KeyEvent {
    terminal::KeyEvent {
        unshifted: Some('v'),
        ..terminal::KeyEvent::press(GHOSTTY_KEY_V, terminal::Mods::CTRL)
    }
}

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
