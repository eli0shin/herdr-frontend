use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{self, NonNull};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt_sys::*;

use crate::input::{
    KeyAction, KeyEvent, Mods, MouseAction, MouseEvent, OptionAsAlt, PasteRejected,
};

mod copy;
mod find;
mod images;
mod link;
mod select;

use crate::snapshot::{
    ActiveScreen, Cell, CellFlags, Colors, Cursor, CursorStyle, Dirty, Grapheme, Modes, Rgb, Row,
    RowId, Scrollbar, Snapshot, Span, Underline, Width,
};
pub use images::STORAGE_LIMIT as IMAGE_STORAGE_LIMIT;
pub use link::Link;
pub use select::AUTOSCROLL_EVERY;

pub const OVERSCAN: u16 = 12;

pub const ON_ROW: f32 = 1e-3;

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub cols: u16,
    pub rows: u16,
    pub cell_width: u32,
    pub cell_height: u32,
    pub scrollback: Scrollback,
    pub theme: Theme,
    pub color_scheme: Option<ColorScheme>,
    pub clipboard_write: bool,
    pub clipboard_max_bytes: usize,
    pub option_as_alt: OptionAsAlt,
    pub render_hold_timeout: Duration,
    pub answer_within: Duration,
    pub image_storage_limit: u64,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            cols: 80,
            rows: 24,
            cell_width: 0,
            cell_height: 0,
            scrollback: Scrollback::default(),
            theme: Theme::default(),
            color_scheme: None,
            clipboard_write: true,
            clipboard_max_bytes: 1 << 20,
            option_as_alt: OptionAsAlt::default(),
            render_hold_timeout: Duration::from_secs(1),
            answer_within: crate::ANSWER_WITHIN,
            image_storage_limit: IMAGE_STORAGE_LIMIT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scrollback {
    pub max_lines: Option<usize>,
    pub max_bytes: Option<usize>,
}

impl Default for Scrollback {
    fn default() -> Scrollback {
        Scrollback {
            max_lines: Some(10_000),
            max_bytes: Some(10_000_000),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Theme {
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub cursor: Option<Rgb>,
    pub palette: Vec<(u8, Rgb)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme {
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Top,
    Bottom,
    Delta(isize),
    Row(usize),
    Prompts(isize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Bell,
    Title(String),
    Pwd(String),
    Clipboard {
        location: ClipboardLocation,
        text: Option<String>,
    },
    Notification {
        title: String,
        body: String,
    },
    Progress(Progress),
    Reset,
    PasteRejected(PasteRejected),
    SizeReportsOn,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardLocation {
    Standard,
    Selection,
    Primary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Remove,
    Set(u8),
    Error(Option<u8>),
    Indeterminate,
    Pause(Option<u8>),
}

const SYNCHRONIZED_OUTPUT: GhosttyMode = 2026;
const GRAPHEME_CLUSTER: GhosttyMode = 2027;
const BRACKETED_PASTE: GhosttyMode = 2004;
const FOCUS_EVENT: GhosttyMode = 1004;
const IN_BAND_SIZE_REPORTS: GhosttyMode = 2048;
const SIZE_REPORT: &[u8] = b"\x1b[48;";

struct Effects {
    pty: Vec<u8>,
    events: Vec<Event>,
    size: GhosttySizeReportSize,
    color_scheme: Option<ColorScheme>,
    clipboard_write: bool,
    clipboard_max_bytes: usize,
    state: GhosttyRenderState,
    meta: Meta,
    hold: Option<Instant>,
    captured: bool,
    smooth: Smooth,
    held_smooth: Smooth,
}

#[derive(Clone, Copy, Debug, Default)]
struct Smooth {
    nudge: f32,
    offset: u64,
    at_bottom: bool,
    scrolled: u64,
}

impl Smooth {
    fn holds_at(&self, bar: Scrollbar) -> bool {
        bar.offset == self.offset || (self.at_bottom && bar.at_bottom)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Meta {
    scrollbar: Scrollbar,
    active_screen: ActiveScreen,
    mouse_tracking: bool,
    bracketed_paste: bool,
    focus_reporting: bool,
    kitty_keyboard: u8,
}

pub struct Vt {
    term: GhosttyTerminal,
    effects: NonNull<Effects>,
    rows_iter: GhosttyRenderStateRowIterator,
    cells: GhosttyRenderStateRowCells,
    keys: GhosttyKeyEncoder,
    key_event: GhosttyKeyEvent,
    mouse: GhosttyMouseEncoder,
    mouse_event: GhosttyMouseEvent,
    selector: select::Selector,
    option_as_alt: OptionAsAlt,
    hold_timeout: Duration,
    rows_by_id: HashMap<RowId, Arc<Row>>,
    built_with: Option<(Colors, u16)>,
    generation: u64,
    finder: Option<find::Finder>,
    shown: Vec<Arc<Row>>,
    hovered: Option<(u16, u16)>,
    hovered_address: Option<String>,
    underlined: Vec<Span>,
    copying: Option<copy::Copying>,
    images: images::Images,
}

impl Vt {
    pub fn new(config: &Config) -> Vt {
        let cols = config.cols.max(1);
        let rows = config.rows.max(1);
        images::install_png_decoder();
        unsafe {
            let mut term: GhosttyTerminal = ptr::null_mut();
            ok(
                ghostty_terminal_new(ptr::null(), &mut term, cols, rows),
                "ghostty_terminal_new",
            );
            let mut state: GhosttyRenderState = ptr::null_mut();
            ok(
                ghostty_render_state_new(ptr::null(), &mut state),
                "ghostty_render_state_new",
            );
            let mut rows_iter: GhosttyRenderStateRowIterator = ptr::null_mut();
            ok(
                ghostty_render_state_row_iterator_new(ptr::null(), &mut rows_iter),
                "ghostty_render_state_row_iterator_new",
            );
            let overscan = GhosttyRenderStateOverscan {
                above: OVERSCAN,
                below: OVERSCAN,
            };
            ok(
                ghostty_render_state_set(
                    state,
                    GHOSTTY_RENDER_STATE_OPT_OVERSCAN,
                    (&raw const overscan).cast(),
                ),
                "RENDER_STATE_OPT_OVERSCAN",
            );
            let mut cells: GhosttyRenderStateRowCells = ptr::null_mut();
            ok(
                ghostty_render_state_row_cells_new(ptr::null(), &mut cells),
                "ghostty_render_state_row_cells_new",
            );
            let mut keys: GhosttyKeyEncoder = ptr::null_mut();
            ok(
                ghostty_key_encoder_new(ptr::null(), &mut keys),
                "ghostty_key_encoder_new",
            );
            let mut key_event: GhosttyKeyEvent = ptr::null_mut();
            ok(
                ghostty_key_event_new(ptr::null(), &mut key_event),
                "ghostty_key_event_new",
            );
            let mut mouse: GhosttyMouseEncoder = ptr::null_mut();
            ok(
                ghostty_mouse_encoder_new(ptr::null(), &mut mouse),
                "ghostty_mouse_encoder_new",
            );
            let mut mouse_event: GhosttyMouseEvent = ptr::null_mut();
            ok(
                ghostty_mouse_event_new(ptr::null(), &mut mouse_event),
                "ghostty_mouse_event_new",
            );
            let track_last_cell = true;
            ok(
                ghostty_mouse_encoder_set(
                    mouse,
                    GHOSTTY_MOUSE_ENCODER_OPT_TRACK_LAST_CELL,
                    (&raw const track_last_cell).cast(),
                ),
                "mouse TRACK_LAST_CELL",
            );

            let effects = NonNull::from(Box::leak(Box::new(Effects {
                pty: Vec::new(),
                events: Vec::new(),
                size: GhosttySizeReportSize {
                    rows,
                    columns: cols,
                    cell_width: config.cell_width,
                    cell_height: config.cell_height,
                },
                color_scheme: config.color_scheme,
                clipboard_write: config.clipboard_write,
                clipboard_max_bytes: config.clipboard_max_bytes,
                state,
                meta: Meta::default(),
                hold: None,
                captured: false,
                smooth: Smooth::default(),
                held_smooth: Smooth::default(),
            })));
            let userdata: *mut Effects = effects.as_ptr();
            set(
                term,
                GHOSTTY_TERMINAL_OPT_USERDATA,
                userdata.cast_const().cast(),
            );
            set_callbacks(term);

            let grapheme = GhosttyTerminalModeConfig {
                mode: GRAPHEME_CLUSTER,
                value: true,
            };
            set(
                term,
                GHOSTTY_TERMINAL_OPT_MODE_DEFAULT,
                (&raw const grapheme).cast(),
            );
            let clipboard_max = config.clipboard_max_bytes;
            set(
                term,
                GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE_MAX_BYTES,
                (&raw const clipboard_max).cast(),
            );
            let images: u64 = config.image_storage_limit;
            set(
                term,
                GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT,
                (&raw const images).cast(),
            );

            let mut vt = Vt {
                term,
                effects,
                rows_iter,
                cells,
                keys,
                key_event,
                mouse,
                mouse_event,
                selector: select::Selector::new(),
                option_as_alt: config.option_as_alt,
                hold_timeout: config.render_hold_timeout,
                rows_by_id: HashMap::new(),
                built_with: None,
                generation: 0,
                finder: None,
                shown: Vec::new(),
                hovered: None,
                hovered_address: None,
                underlined: Vec::new(),
                copying: None,
                images: images::Images::new(),
            };
            vt.set_scrollback(config.scrollback);
            vt.set_theme(&config.theme);
            if config.cell_width > 0 && config.cell_height > 0 {
                vt.resize(cols, rows, config.cell_width, config.cell_height);
            }
            vt
        }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        let was_on = unsafe { mode(self.term, IN_BAND_SIZE_REPORTS) };
        let replied = self.effects().pty.len();
        unsafe { ghostty_terminal_vt_write(self.term, bytes.as_ptr(), bytes.len()) };
        if unsafe { mode(self.term, IN_BAND_SIZE_REPORTS) } {
            let reported = self.effects().pty[replied..]
                .windows(SIZE_REPORT.len())
                .any(|w| w == SIZE_REPORT);
            if !was_on || reported {
                self.effects_mut().events.push(Event::SizeReportsOn);
            }
        }
        self.copy_keep_pinned();
    }

    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.effects_mut().pty)
    }

    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.effects_mut().events)
    }

    pub fn resize(&mut self, cols: u16, rows: u16, cell_width: u32, cell_height: u32) {
        let (cols, rows) = (cols.max(1), rows.max(1));
        self.effects_mut().size = GhosttySizeReportSize {
            rows,
            columns: cols,
            cell_width,
            cell_height,
        };
        let result =
            unsafe { ghostty_terminal_resize(self.term, cols, rows, cell_width, cell_height) };
        ok(result, "ghostty_terminal_resize");
    }

    pub fn report_size(&mut self) {
        if !unsafe { mode(self.term, IN_BAND_SIZE_REPORTS) } {
            return;
        }
        let size = self.effects().size;
        if size.cell_width == 0 || size.cell_height == 0 {
            return;
        }
        let mut buf = [0u8; 64];
        let mut written = 0;
        let result = unsafe {
            ghostty_size_report_encode(
                GHOSTTY_SIZE_REPORT_MODE_2048,
                &raw const size,
                buf.as_mut_ptr(),
                buf.len(),
                &raw mut written,
            )
        };
        ok(result, "ghostty_size_report_encode");
        self.effects_mut().pty.extend_from_slice(&buf[..written]);
    }

    pub fn set_scrollback(&mut self, limits: Scrollback) {
        let lines = limits.max_lines.unwrap_or(usize::MAX);
        let bytes = limits.max_bytes.unwrap_or(usize::MAX);
        unsafe {
            set(
                self.term,
                GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES,
                (&raw const lines).cast(),
            );
            set(
                self.term,
                GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES,
                (&raw const bytes).cast(),
            );
        }
    }

    pub fn set_theme(&mut self, theme: &Theme) {
        unsafe {
            let color = |rgb: Option<Rgb>| {
                rgb.map(|c| GhosttyColorRgb {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                })
            };
            let set_color = |option, rgb: Option<GhosttyColorRgb>| match rgb {
                Some(c) => set(self.term, option, (&raw const c).cast()),
                None => set(self.term, option, ptr::null()),
            };
            set_color(
                GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND,
                color(theme.foreground),
            );
            set_color(
                GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND,
                color(theme.background),
            );
            set_color(GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, color(theme.cursor));
            set(self.term, GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, ptr::null());
            if !theme.palette.is_empty() {
                let mut palette = [GhosttyColorRgb::default(); 256];
                ok(
                    ghostty_terminal_get(
                        self.term,
                        GHOSTTY_TERMINAL_DATA_COLOR_PALETTE_DEFAULT,
                        palette.as_mut_ptr().cast(),
                    ),
                    "COLOR_PALETTE_DEFAULT",
                );
                for &(index, c) in &theme.palette {
                    palette[usize::from(index)] = GhosttyColorRgb {
                        r: c.r,
                        g: c.g,
                        b: c.b,
                    };
                }
                set(
                    self.term,
                    GHOSTTY_TERMINAL_OPT_COLOR_PALETTE,
                    palette.as_ptr().cast(),
                );
            }
        }
    }

    pub fn scroll(&mut self, scroll: Scroll) {
        self.effects_mut().smooth.nudge = 0.0;
        self.move_viewport(scroll);
    }

    pub fn scroll_rows(&mut self, rows: f32, seq: u64) {
        self.effects_mut().smooth.scrolled = seq;
        if !rows.is_finite() {
            return;
        }
        let smooth = self.effects().smooth;
        let bar = self.scrollbar();
        let from = bar.offset;
        let held = if smooth.holds_at(bar) {
            smooth.nudge
        } else {
            0.0
        };
        let at = held + rows;
        let whole = (at + ON_ROW).floor();
        let mut nudge = at - whole;
        if nudge < ON_ROW {
            nudge = 0.0;
        }
        let whole = whole as i64;
        if whole != 0 {
            self.move_viewport(Scroll::Delta(-whole as isize));
        }
        let bar = self.scrollbar();
        if bar.offset == 0 || bar.offset as i64 != from as i64 - whole {
            nudge = 0.0;
        }
        let smooth = &mut self.effects_mut().smooth;
        smooth.nudge = nudge;
        smooth.offset = bar.offset;
        smooth.at_bottom = bar.at_bottom;
    }

    pub fn drop_nudge(&mut self) -> bool {
        std::mem::take(&mut self.effects_mut().smooth.nudge) != 0.0
    }

    fn scrollbar(&self) -> Scrollbar {
        unsafe { read_meta(self.term) }.scrollbar
    }

    fn move_viewport(&mut self, scroll: Scroll) {
        let (tag, value) = match scroll {
            Scroll::Top => (
                GHOSTTY_TERMINAL_SCROLL_VIEWPORT_TOP,
                GhosttyTerminalScrollViewportValue { delta: 0 },
            ),
            Scroll::Bottom => (
                GHOSTTY_TERMINAL_SCROLL_VIEWPORT_BOTTOM,
                GhosttyTerminalScrollViewportValue { delta: 0 },
            ),
            Scroll::Delta(delta) => (
                GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA,
                GhosttyTerminalScrollViewportValue { delta },
            ),
            Scroll::Row(row) => (
                GHOSTTY_TERMINAL_SCROLL_VIEWPORT_ROW,
                GhosttyTerminalScrollViewportValue { row },
            ),
            Scroll::Prompts(delta_prompt) => (
                GHOSTTY_TERMINAL_SCROLL_VIEWPORT_DELTA_PROMPT,
                GhosttyTerminalScrollViewportValue { delta_prompt },
            ),
        };
        let result = unsafe {
            ghostty_terminal_scroll_viewport(
                self.term,
                GhosttyTerminalScrollViewport { tag, value },
            )
        };
        ok(result, "ghostty_terminal_scroll_viewport");
        self.copy_pin();
    }

    pub fn reset(&mut self) {
        unsafe { ghostty_terminal_reset(self.term) };
    }

    pub fn hold_started(&self) -> Option<Instant> {
        self.effects().hold
    }

    pub fn animation_deadline(&self) -> Option<Instant> {
        self.images.next_frame()
    }

    pub fn hold_deadline(&self) -> Option<Instant> {
        self.effects().hold.map(|since| since + self.hold_timeout)
    }

    pub fn expire_hold(&mut self, now: Instant) -> bool {
        match self.hold_deadline() {
            Some(deadline) if now >= deadline => {
                let mode = GhosttyTerminalModeConfig {
                    mode: SYNCHRONIZED_OUTPUT,
                    value: false,
                };
                unsafe {
                    set(
                        self.term,
                        GHOSTTY_TERMINAL_OPT_MODE,
                        (&raw const mode).cast(),
                    )
                };
                self.effects_mut().hold = None;
                self.effects_mut().captured = false;
                true
            }
            _ => false,
        }
    }

    pub fn can_show(&self) -> bool {
        self.effects().hold.is_none() || self.effects().captured
    }

    pub fn snapshot(&mut self) -> Snapshot {
        unsafe {
            self.refresh_find();
            self.refresh_copy_search();
            let state = self.effects().state;
            if self.effects().hold.is_none() {
                self.images.tick(self.term, Instant::now());
                self.effects_mut().meta = update(state, self.term);
            }
            self.effects_mut().captured = false;
            let meta = self.effects().meta;

            let cols: u16 = state_get(state, GHOSTTY_RENDER_STATE_DATA_COLS);
            let rows: u16 = state_get(state, GHOSTTY_RENDER_STATE_DATA_ROWS);
            let mut raw_colors = GhosttyRenderStateColors {
                size: size_of::<GhosttyRenderStateColors>(),
                ..Default::default()
            };
            ok(
                ghostty_render_state_get(
                    state,
                    GHOSTTY_RENDER_STATE_DATA_COLORS,
                    (&raw mut raw_colors).cast(),
                ),
                "RENDER_STATE_DATA_COLORS",
            );
            let colors = Colors {
                foreground: rgb(raw_colors.foreground),
                background: rgb(raw_colors.background),
                cursor: raw_colors.cursor_has_value.then(|| rgb(raw_colors.cursor)),
                palette: raw_colors.palette.map(rgb),
            };
            let dirty: GhosttyRenderStateDirty = state_get(state, GHOSTTY_RENDER_STATE_DATA_DIRTY);
            let full =
                dirty == GHOSTTY_RENDER_STATE_DIRTY_FULL || self.built_with != Some((colors, cols));

            let mut screen = Vec::with_capacity(rows as usize);
            let (mut above, mut below) = (Vec::new(), Vec::new());
            let mut rows_by_id =
                HashMap::with_capacity(usize::from(rows) + 2 * usize::from(OVERSCAN));
            let mut rebuilt = false;
            ok(
                ghostty_render_state_get(
                    state,
                    GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR,
                    (&raw mut self.rows_iter).cast(),
                ),
                "RENDER_STATE_DATA_ROW_ITERATOR",
            );
            while ghostty_render_state_row_iterator_next(self.rows_iter) {
                let mut raw_id = GhosttyRenderStateRowId::default();
                let has_id = ghostty_render_state_row_get(
                    self.rows_iter,
                    GHOSTTY_RENDER_STATE_ROW_DATA_ID,
                    (&raw mut raw_id).cast(),
                ) == GHOSTTY_SUCCESS;
                let id = RowId(u128::from(raw_id.bits[0]) << 64 | u128::from(raw_id.bits[1]));
                let row_dirty: bool = row_get(self.rows_iter, GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY);
                let y: i32 = row_get(self.rows_iter, GHOSTTY_RENDER_STATE_ROW_DATA_VIEWPORT_Y);
                let mut range = GhosttyRenderStateRowSelection {
                    size: size_of::<GhosttyRenderStateRowSelection>(),
                    ..Default::default()
                };
                let selection = (ghostty_render_state_row_get(
                    self.rows_iter,
                    GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION,
                    (&raw mut range).cast(),
                ) == GHOSTTY_SUCCESS)
                    .then_some((range.start_x, range.end_x));

                let matches = match u16::try_from(y) {
                    Ok(y) if y < rows => self.matches_on(y),
                    _ => Vec::new(),
                };
                let kept = (has_id && !full && !row_dirty)
                    .then(|| self.rows_by_id.get(&id))
                    .flatten()
                    .filter(|row| row.selection == selection && row.matches == matches)
                    .cloned();
                let row = match kept {
                    Some(row) => row,
                    None => {
                        rebuilt = true;
                        Arc::new(self.read_row(id, selection, matches, &colors))
                    }
                };
                if has_id {
                    rows_by_id.insert(id, row.clone());
                }
                if y < 0 {
                    above.push(row);
                } else if y >= i32::from(rows) {
                    below.push(row);
                } else {
                    screen.push(row);
                }
            }
            self.rows_by_id = rows_by_id;
            self.built_with = Some((colors, cols));

            let mut raw_cursor = GhosttyRenderStateCursor {
                size: size_of::<GhosttyRenderStateCursor>(),
                ..Default::default()
            };
            ok(
                ghostty_render_state_get(
                    state,
                    GHOSTTY_RENDER_STATE_DATA_CURSOR,
                    (&raw mut raw_cursor).cast(),
                ),
                "RENDER_STATE_DATA_CURSOR",
            );
            let program_cursor = Cursor {
                position: raw_cursor
                    .viewport_has_value
                    .then_some((raw_cursor.viewport_x, raw_cursor.viewport_y)),
                wide_tail: raw_cursor.viewport_has_value && raw_cursor.wide_tail,
                visible: raw_cursor.visible,
                blinking: raw_cursor.blinking,
                password_input: raw_cursor.password_input,
                style: match raw_cursor.visual_style {
                    GHOSTTY_CURSOR_STYLE_BAR => CursorStyle::Bar,
                    GHOSTTY_CURSOR_STYLE_UNDERLINE => CursorStyle::Underline,
                    GHOSTTY_CURSOR_STYLE_BLOCK_HOLLOW => CursorStyle::BlockHollow,
                    _ => CursorStyle::Block,
                },
            };
            let cursor = self.copy_cursor().unwrap_or(program_cursor);
            let images = self.images.list(state, self.term);
            ok(
                ghostty_render_state_clean(state),
                "ghostty_render_state_clean",
            );

            let smooth = if self.effects().hold.is_none() {
                let smooth = &mut self.effects_mut().smooth;
                if smooth.holds_at(meta.scrollbar) && !above.is_empty() {
                    smooth.offset = meta.scrollbar.offset;
                } else {
                    smooth.nudge = 0.0;
                }
                *smooth
            } else {
                self.effects().held_smooth
            };
            self.generation += 1;
            self.shown = screen.clone();
            self.refresh_hover();
            for (y, row) in screen.iter_mut().enumerate() {
                let link = self
                    .underlined
                    .iter()
                    .find(|s| usize::from(s.row) == y)
                    .map(|s| (s.start, s.end));
                if row.link != link {
                    *row = Arc::new(Row {
                        link,
                        ..(**row).clone()
                    });
                    self.rows_by_id.insert(row.id, row.clone());
                    rebuilt = true;
                }
            }
            Snapshot {
                generation: self.generation,
                cols,
                rows,
                cell_width: self.effects().size.cell_width,
                cell_height: self.effects().size.cell_height,
                screen,
                above,
                below,
                nudge: smooth.nudge,
                scrolled: smooth.scrolled,
                dirty: if full {
                    Dirty::Full
                } else if rebuilt {
                    Dirty::Partial
                } else {
                    Dirty::Clean
                },
                cursor,
                colors,
                scrollbar: meta.scrollbar,
                active_screen: meta.active_screen,
                modes: Modes {
                    mouse_tracking: meta.mouse_tracking,
                    bracketed_paste: meta.bracketed_paste,
                    focus_reporting: meta.focus_reporting,
                    kitty_keyboard: meta.kitty_keyboard,
                    held: self.effects().hold.is_some(),
                },
                title: terminal_string(self.term, GHOSTTY_TERMINAL_DATA_TITLE),
                pwd: terminal_string(self.term, GHOSTTY_TERMINAL_DATA_PWD),
                find: self.found(),
                link: self.underlined.clone(),
                copy: self.copy_view(),
                images,
            }
        }
    }

    unsafe fn read_row(
        &mut self,
        id: RowId,
        selection: Option<(u16, u16)>,
        matches: Vec<crate::snapshot::Match>,
        colors: &Colors,
    ) -> Row {
        unsafe {
            let raw_row: GhosttyRow = row_get(self.rows_iter, GHOSTTY_RENDER_STATE_ROW_DATA_RAW);
            let mut wrapped = false;
            ghostty_row_get(raw_row, GHOSTTY_ROW_DATA_WRAP, (&raw mut wrapped).cast());
            ok(
                ghostty_render_state_row_get(
                    self.rows_iter,
                    GHOSTTY_RENDER_STATE_ROW_DATA_CELLS,
                    (&raw mut self.cells).cast(),
                ),
                "RENDER_STATE_ROW_DATA_CELLS",
            );
            let mut cells = Vec::new();
            while ghostty_render_state_row_cells_next(self.cells) {
                cells.push(read_cell(self.cells, colors));
            }
            Row {
                id,
                wrapped,
                cells,
                selection,
                matches,
                link: None,
            }
        }
    }

    pub fn encode_key(&mut self, event: &KeyEvent) -> Vec<u8> {
        let text = event.text.as_deref().unwrap_or("");
        let printable = !text.is_empty() && !text.chars().any(char::is_control);
        unsafe {
            ok(
                ghostty_key_encoder_set_from_terminal(self.keys, self.term),
                "ghostty_key_encoder_set_from_terminal",
            );
            let option_as_alt = self.option_as_alt.raw();
            ok(
                ghostty_key_encoder_set(
                    self.keys,
                    GHOSTTY_KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT,
                    (&raw const option_as_alt).cast(),
                ),
                "KEY_ENCODER_OPT_MACOS_OPTION_AS_ALT",
            );
            let e = self.key_event;
            ghostty_key_event_set_action(
                e,
                match event.action {
                    KeyAction::Press => GHOSTTY_KEY_ACTION_PRESS,
                    KeyAction::Repeat => GHOSTTY_KEY_ACTION_REPEAT,
                    KeyAction::Release => GHOSTTY_KEY_ACTION_RELEASE,
                },
            );
            ghostty_key_event_set_key(e, event.key);
            ghostty_key_event_set_mods(e, event.mods.0);
            ghostty_key_event_set_consumed_mods(
                e,
                if printable { event.consumed_mods.0 } else { 0 },
            );
            ghostty_key_event_set_composing(e, event.composing);
            let utf8 = if printable { text } else { "" };
            ghostty_key_event_set_utf8(
                e,
                GhosttyString {
                    ptr: utf8.as_ptr(),
                    len: utf8.len(),
                },
            );
            ghostty_key_event_set_unshifted_codepoint(e, event.unshifted.map_or(0, u32::from));
            let mut buf = vec![0u8; 128];
            loop {
                let mut written = 0usize;
                match ghostty_key_encoder_encode(
                    self.keys,
                    e,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut written,
                ) {
                    GHOSTTY_SUCCESS => {
                        buf.truncate(written);
                        break;
                    }
                    GHOSTTY_OUT_OF_SPACE if written > buf.len() => buf.resize(written, 0),
                    other => panic!("ghostty_key_encoder_encode returned {other}"),
                }
            }
            ghostty_key_event_set_utf8(
                e,
                GhosttyString {
                    ptr: ptr::null(),
                    len: 0,
                },
            );
            match self.legacy_control(event) {
                Some(alias) if !buf.starts_with(b"\x1b[27;") => alias.to_vec(),
                _ => buf,
            }
        }
    }

    fn legacy_control(&self, event: &KeyEvent) -> Option<&'static [u8]> {
        if event.composing || event.action == KeyAction::Release || self.modes().kitty_keyboard != 0
        {
            return None;
        }
        let ctrl = event.mods.0 & !(Mods::CAPS_LOCK.0 | Mods::NUM_LOCK.0);
        let shifted = ctrl == (Mods::CTRL | Mods::SHIFT).0;
        if ctrl != Mods::CTRL.0 && !shifted {
            return None;
        }
        match event.key {
            GHOSTTY_KEY_BRACKET_LEFT if !shifted => Some(b"\x1b"),
            GHOSTTY_KEY_I if !shifted => Some(b"\t"),
            GHOSTTY_KEY_M if !shifted => Some(b"\r"),
            GHOSTTY_KEY_MINUS => Some(b"\x1f"),
            _ => None,
        }
    }

    pub fn encode_mouse(&mut self, event: &MouseEvent) -> Vec<u8> {
        let size = self.effects().size;
        let (cell_width, cell_height) = (size.cell_width.max(1), size.cell_height.max(1));
        let geometry = GhosttyMouseEncoderSize {
            size: size_of::<GhosttyMouseEncoderSize>(),
            screen_width: u32::from(size.columns) * cell_width,
            screen_height: u32::from(size.rows) * cell_height,
            cell_width,
            cell_height,
            ..Default::default()
        };
        unsafe {
            ok(
                ghostty_mouse_encoder_set_from_terminal(self.mouse, self.term),
                "ghostty_mouse_encoder_set_from_terminal",
            );
            ok(
                ghostty_mouse_encoder_set(
                    self.mouse,
                    GHOSTTY_MOUSE_ENCODER_OPT_SIZE,
                    (&raw const geometry).cast(),
                ),
                "MOUSE_ENCODER_OPT_SIZE",
            );
            let pressed = event.any_button_pressed;
            ok(
                ghostty_mouse_encoder_set(
                    self.mouse,
                    GHOSTTY_MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED,
                    (&raw const pressed).cast(),
                ),
                "MOUSE_ENCODER_OPT_ANY_BUTTON_PRESSED",
            );
            let e = self.mouse_event;
            ghostty_mouse_event_set_action(
                e,
                match event.action {
                    MouseAction::Press => GHOSTTY_MOUSE_ACTION_PRESS,
                    MouseAction::Release => GHOSTTY_MOUSE_ACTION_RELEASE,
                    MouseAction::Motion => GHOSTTY_MOUSE_ACTION_MOTION,
                },
            );
            match event.button {
                Some(button) => ghostty_mouse_event_set_button(e, button.raw()),
                None => ghostty_mouse_event_clear_button(e),
            };
            ghostty_mouse_event_set_mods(e, event.mods.0);
            ghostty_mouse_event_set_position(
                e,
                GhosttyMousePosition {
                    x: event.x.max(0.0),
                    y: event.y.max(0.0),
                },
            );
            let mut buf = vec![0u8; 128];
            loop {
                let mut written = 0usize;
                match ghostty_mouse_encoder_encode(
                    self.mouse,
                    e,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut written,
                ) {
                    GHOSTTY_SUCCESS => {
                        buf.truncate(written);
                        return buf;
                    }
                    GHOSTTY_OUT_OF_SPACE if written > buf.len() => buf.resize(written, 0),
                    other => panic!("ghostty_mouse_encoder_encode returned {other}"),
                }
            }
        }
    }

    pub fn paste(&mut self, text: &str, allow_unsafe: bool) -> Result<Vec<u8>, PasteRejected> {
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let replies = std::mem::take(&mut self.effects_mut().pty);
        let mime = "text/plain";
        let mimes = [GhosttyString {
            ptr: mime.as_ptr(),
            len: mime.len(),
        }];
        let mut source: &str = text;
        let paste = GhosttyPaste {
            size: size_of::<GhosttyPaste>(),
            location: GHOSTTY_CLIPBOARD_LOCATION_STANDARD,
            source: GHOSTTY_PASTE_SOURCE_CLIPBOARD,
            mimes: mimes.as_ptr(),
            mimes_len: mimes.len(),
            reader: GhosttyMimeReader {
                read: Some(read_paste),
                userdata: (&raw mut source).cast(),
            },
            allow_unsafe,
        };
        let mut pasted = false;
        let result = unsafe { ghostty_terminal_paste(self.term, &paste, &mut pasted) };
        let bytes = std::mem::replace(&mut self.effects_mut().pty, replies);
        match result {
            GHOSTTY_SUCCESS => Ok(bytes),
            GHOSTTY_REJECTED => Err(PasteRejected {
                text: text.to_owned(),
            }),
            other => panic!("ghostty_terminal_paste returned {other}"),
        }
    }

    pub fn at_bottom(&self) -> bool {
        unsafe { terminal_get(self.term, GHOSTTY_TERMINAL_DATA_VIEWPORT_ACTIVE) }
    }

    pub fn modes(&self) -> Modes {
        let meta = unsafe { read_meta(self.term) };
        Modes {
            mouse_tracking: meta.mouse_tracking,
            bracketed_paste: meta.bracketed_paste,
            focus_reporting: meta.focus_reporting,
            kitty_keyboard: meta.kitty_keyboard,
            held: self.effects().hold.is_some(),
        }
    }
}

impl Vt {
    fn effects(&self) -> &Effects {
        unsafe { self.effects.as_ref() }
    }

    fn effects_mut(&mut self) -> &mut Effects {
        unsafe { self.effects.as_mut() }
    }
}

impl Drop for Vt {
    fn drop(&mut self) {
        unsafe {
            if let Some(finder) = &mut self.finder {
                finder.free();
            }
            if let Some(copying) = &mut self.copying {
                copying.free();
            }
            self.selector.free(self.term);
            self.images.free();
            ghostty_mouse_event_free(self.mouse_event);
            ghostty_mouse_encoder_free(self.mouse);
            ghostty_key_event_free(self.key_event);
            ghostty_key_encoder_free(self.keys);
            ghostty_render_state_row_cells_free(self.cells);
            ghostty_render_state_row_iterator_free(self.rows_iter);
            ghostty_render_state_free(self.effects().state);
            ghostty_terminal_free(self.term);
            drop(Box::from_raw(self.effects.as_ptr()));
        }
    }
}

unsafe fn read_cell(cells: GhosttyRenderStateRowCells, colors: &Colors) -> Cell {
    unsafe {
        let raw: GhosttyCell = cell_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_RAW);
        let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
        ghostty_cell_get(raw, GHOSTTY_CELL_DATA_WIDE, (&raw mut wide).cast());
        let mut hyperlink = false;
        ghostty_cell_get(
            raw,
            GHOSTTY_CELL_DATA_HAS_HYPERLINK,
            (&raw mut hyperlink).cast(),
        );
        let style: GhosttyStyle = cell_get(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE);
        Cell {
            text: grapheme(cells),
            width: match wide {
                GHOSTTY_CELL_WIDE_WIDE => Width::Wide,
                GHOSTTY_CELL_WIDE_SPACER_TAIL => Width::SpacerTail,
                GHOSTTY_CELL_WIDE_SPACER_HEAD => Width::SpacerHead,
                _ => Width::Narrow,
            },
            fg: cell_color(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_FG_COLOR),
            bg: cell_color(cells, GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_BG_COLOR),
            underline: match u32::from(style.flags) >> GHOSTTY_STYLE_UNDERLINE_SHIFT & 0x7 {
                GHOSTTY_SGR_UNDERLINE_SINGLE => Underline::Single,
                GHOSTTY_SGR_UNDERLINE_DOUBLE => Underline::Double,
                GHOSTTY_SGR_UNDERLINE_CURLY => Underline::Curly,
                GHOSTTY_SGR_UNDERLINE_DOTTED => Underline::Dotted,
                GHOSTTY_SGR_UNDERLINE_DASHED => Underline::Dashed,
                _ => Underline::None,
            },
            underline_color: style_color(style.underline_color, colors),
            flags: CellFlags::from_style_bits(style.flags),
            hyperlink,
        }
    }
}

unsafe fn grapheme(cells: GhosttyRenderStateRowCells) -> Grapheme {
    let mut bytes = [0u8; 64];
    let mut buf = GhosttyBuffer {
        ptr: bytes.as_mut_ptr(),
        cap: bytes.len(),
        len: 0,
    };
    let result = unsafe {
        ghostty_render_state_row_cells_get(
            cells,
            GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
            (&raw mut buf).cast(),
        )
    };
    match result {
        GHOSTTY_SUCCESS => Grapheme::new(&String::from_utf8_lossy(&bytes[..buf.len])),
        GHOSTTY_OUT_OF_SPACE => {
            let mut heap = vec![0u8; buf.len];
            let mut buf = GhosttyBuffer {
                ptr: heap.as_mut_ptr(),
                cap: heap.len(),
                len: 0,
            };
            ok(
                unsafe {
                    ghostty_render_state_row_cells_get(
                        cells,
                        GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8,
                        (&raw mut buf).cast(),
                    )
                },
                "ROW_CELLS_DATA_GRAPHEMES_UTF8",
            );
            Grapheme::new(&String::from_utf8_lossy(&heap[..buf.len]))
        }
        other => panic!("ROW_CELLS_DATA_GRAPHEMES_UTF8 returned {other}"),
    }
}

unsafe fn cell_color(
    cells: GhosttyRenderStateRowCells,
    key: GhosttyRenderStateRowCellsData,
) -> Option<Rgb> {
    let mut color = GhosttyColorRgb::default();
    match unsafe { ghostty_render_state_row_cells_get(cells, key, (&raw mut color).cast()) } {
        GHOSTTY_SUCCESS => Some(rgb(color)),
        GHOSTTY_NO_VALUE => None,
        other => panic!("row cell color {key} returned {other}"),
    }
}

fn style_color(color: GhosttyStyleColor, colors: &Colors) -> Option<Rgb> {
    match u32::from(color.tag) {
        GHOSTTY_STYLE_COLOR_PALETTE => {
            Some(colors.palette[unsafe { color.value.palette } as usize])
        }
        GHOSTTY_STYLE_COLOR_RGB => Some(rgb(unsafe { color.value.rgb })),
        _ => None,
    }
}

unsafe fn update(state: GhosttyRenderState, term: GhosttyTerminal) -> Meta {
    unsafe {
        ok(
            ghostty_render_state_update(state, term),
            "ghostty_render_state_update",
        );
        read_meta(term)
    }
}

unsafe fn read_meta(term: GhosttyTerminal) -> Meta {
    unsafe {
        let scrollbar: GhosttyTerminalScrollbar =
            terminal_get(term, GHOSTTY_TERMINAL_DATA_SCROLLBAR);
        let at_bottom: bool = terminal_get(term, GHOSTTY_TERMINAL_DATA_VIEWPORT_ACTIVE);
        let screen: GhosttyTerminalScreen = terminal_get(term, GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN);
        Meta {
            scrollbar: Scrollbar {
                total: scrollbar.total,
                offset: scrollbar.offset,
                len: scrollbar.len,
                at_bottom,
            },
            active_screen: if screen == GHOSTTY_TERMINAL_SCREEN_ALTERNATE {
                ActiveScreen::Alternate
            } else {
                ActiveScreen::Primary
            },
            mouse_tracking: terminal_get(term, GHOSTTY_TERMINAL_DATA_MOUSE_TRACKING),
            bracketed_paste: mode(term, BRACKETED_PASTE),
            focus_reporting: mode(term, FOCUS_EVENT),
            kitty_keyboard: terminal_get(term, GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS),
        }
    }
}

unsafe fn mode(term: GhosttyTerminal, mode: GhosttyMode) -> bool {
    let mut config = GhosttyTerminalModeConfig { mode, value: false };
    ok(
        unsafe { ghostty_terminal_get(term, GHOSTTY_TERMINAL_DATA_MODE, (&raw mut config).cast()) },
        "TERMINAL_DATA_MODE",
    );
    config.value
}

unsafe fn terminal_string(term: GhosttyTerminal, key: GhosttyTerminalData) -> String {
    let s: GhosttyString = unsafe { terminal_get(term, key) };
    unsafe { string(s) }
}

unsafe fn string(s: GhosttyString) -> String {
    if s.ptr.is_null() || s.len == 0 {
        return String::new();
    }
    String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(s.ptr, s.len) }).into_owned()
}

fn rgb(c: GhosttyColorRgb) -> Rgb {
    Rgb::new(c.r, c.g, c.b)
}

#[track_caller]
fn ok(result: GhosttyResult, what: &str) {
    assert_eq!(result, GHOSTTY_SUCCESS, "{what} returned {result}");
}

#[track_caller]
unsafe fn set(term: GhosttyTerminal, option: GhosttyTerminalOption, value: *const c_void) {
    ok(
        unsafe { ghostty_terminal_set(term, option, value) },
        "ghostty_terminal_set",
    );
}

unsafe fn terminal_get<T: Default>(term: GhosttyTerminal, key: GhosttyTerminalData) -> T {
    let mut out = T::default();
    ok(
        unsafe { ghostty_terminal_get(term, key, (&raw mut out).cast()) },
        "ghostty_terminal_get",
    );
    out
}

unsafe fn state_get<T: Default>(state: GhosttyRenderState, key: GhosttyRenderStateData) -> T {
    let mut out = T::default();
    ok(
        unsafe { ghostty_render_state_get(state, key, (&raw mut out).cast()) },
        "ghostty_render_state_get",
    );
    out
}

unsafe fn row_get<T: Default>(
    rows: GhosttyRenderStateRowIterator,
    key: GhosttyRenderStateRowData,
) -> T {
    let mut out = T::default();
    ok(
        unsafe { ghostty_render_state_row_get(rows, key, (&raw mut out).cast()) },
        "ghostty_render_state_row_get",
    );
    out
}

unsafe fn cell_get<T: Default>(
    cells: GhosttyRenderStateRowCells,
    key: GhosttyRenderStateRowCellsData,
) -> T {
    let mut out = T::default();
    ok(
        unsafe { ghostty_render_state_row_cells_get(cells, key, (&raw mut out).cast()) },
        "ghostty_render_state_row_cells_get",
    );
    out
}

unsafe fn effects<'a>(userdata: *mut c_void) -> &'a mut Effects {
    unsafe { &mut *userdata.cast::<Effects>() }
}

unsafe fn set_callbacks(term: GhosttyTerminal) {
    type Bare = unsafe extern "C" fn(GhosttyTerminal, *mut c_void);
    unsafe {
        set(
            term,
            GHOSTTY_TERMINAL_OPT_WRITE_PTY,
            (on_write_pty as unsafe extern "C" fn(_, _, _, _)) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_SIZE,
            (on_size as unsafe extern "C" fn(_, _, _) -> _) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_RENDER_HOLD,
            (on_render_hold as unsafe extern "C" fn(_, _, _)) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_BELL,
            (on_bell as Bare) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_TITLE_CHANGED,
            (on_title as Bare) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_PWD_CHANGED,
            (on_pwd as Bare) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_RESET,
            (on_reset as Bare) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_COLOR_SCHEME,
            (on_color_scheme as unsafe extern "C" fn(_, _, _) -> _) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE,
            (on_clipboard_write as unsafe extern "C" fn(_, _, _)) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION,
            (on_notification as unsafe extern "C" fn(_, _, _)) as *const c_void,
        );
        set(
            term,
            GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT,
            (on_progress as unsafe extern "C" fn(_, _, _)) as *const c_void,
        );
    }
}

unsafe extern "C" fn on_write_pty(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    len: usize,
) {
    unsafe {
        effects(userdata)
            .pty
            .extend_from_slice(std::slice::from_raw_parts(data, len))
    };
}

unsafe extern "C" fn on_size(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut GhosttySizeReportSize,
) -> bool {
    unsafe {
        let size = effects(userdata).size;
        if size.cell_width == 0 || size.cell_height == 0 {
            return false;
        }
        *out = size;
    }
    true
}

unsafe extern "C" fn on_render_hold(term: GhosttyTerminal, userdata: *mut c_void, held: bool) {
    unsafe {
        let effects = effects(userdata);
        if held {
            effects.meta = update(effects.state, term);
            effects.held_smooth = effects.smooth;
            effects.hold = Some(Instant::now());
            effects.captured = true;
        } else {
            effects.hold = None;
            effects.captured = false;
        }
    }
}

unsafe extern "C" fn on_bell(_: GhosttyTerminal, userdata: *mut c_void) {
    unsafe { effects(userdata).events.push(Event::Bell) };
}

unsafe extern "C" fn on_title(term: GhosttyTerminal, userdata: *mut c_void) {
    unsafe {
        let title = terminal_string(term, GHOSTTY_TERMINAL_DATA_TITLE);
        effects(userdata).events.push(Event::Title(title));
    }
}

unsafe extern "C" fn on_pwd(term: GhosttyTerminal, userdata: *mut c_void) {
    unsafe {
        let pwd = terminal_string(term, GHOSTTY_TERMINAL_DATA_PWD);
        effects(userdata).events.push(Event::Pwd(pwd));
    }
}

unsafe extern "C" fn on_reset(_: GhosttyTerminal, userdata: *mut c_void) {
    unsafe { effects(userdata).events.push(Event::Reset) };
}

unsafe extern "C" fn on_color_scheme(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut GhosttyColorScheme,
) -> bool {
    unsafe {
        match effects(userdata).color_scheme {
            Some(scheme) => {
                *out = match scheme {
                    ColorScheme::Light => GHOSTTY_COLOR_SCHEME_LIGHT,
                    ColorScheme::Dark => GHOSTTY_COLOR_SCHEME_DARK,
                };
                true
            }
            None => false,
        }
    }
}

unsafe extern "C" fn on_clipboard_write(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    write: *const GhosttyClipboardWrite,
) {
    unsafe {
        let effects = effects(userdata);
        let write = &*write;
        let result = if effects.clipboard_write {
            let contents: &[GhosttyClipboardContent] = if write.contents_len == 0 {
                &[]
            } else {
                std::slice::from_raw_parts(write.contents, write.contents_len)
            };
            let content = contents
                .iter()
                .find(|c| string(c.mime).starts_with("text/plain"))
                .or_else(|| {
                    contents
                        .iter()
                        .find(|c| string(c.mime).starts_with("text/"))
                });
            if write.contents_len > 0 && content.is_none() {
                GHOSTTY_CLIPBOARD_WRITE_RESULT_UNSUPPORTED
            } else if content.is_some_and(|c| c.data.len > effects.clipboard_max_bytes) {
                GHOSTTY_CLIPBOARD_WRITE_RESULT_DENIED
            } else {
                let text = content.map(|c| string(c.data));
                effects.events.push(Event::Clipboard {
                    location: match write.location {
                        GHOSTTY_CLIPBOARD_LOCATION_SELECTION => ClipboardLocation::Selection,
                        GHOSTTY_CLIPBOARD_LOCATION_PRIMARY => ClipboardLocation::Primary,
                        _ => ClipboardLocation::Standard,
                    },
                    text,
                });
                GHOSTTY_CLIPBOARD_WRITE_RESULT_SUCCESS
            }
        } else {
            GHOSTTY_CLIPBOARD_WRITE_RESULT_DENIED
        };
        if let Some(reply) = write.reply {
            let answer = GhosttyClipboardWriteReply {
                size: size_of::<GhosttyClipboardWriteReply>(),
                result,
                remember: false,
            };
            reply(write, &answer);
        }
    }
}

unsafe extern "C" fn on_notification(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    notification: *const GhosttyTerminalDesktopNotification,
) {
    unsafe {
        let n = &*notification;
        effects(userdata).events.push(Event::Notification {
            title: string(n.title),
            body: string(n.body),
        });
    }
}

unsafe extern "C" fn on_progress(
    _: GhosttyTerminal,
    userdata: *mut c_void,
    report: *const GhosttyTerminalProgressReport,
) {
    unsafe {
        let report = &*report;
        let percent = u8::try_from(report.progress).ok().map(|p| p.min(100));
        let progress = match report.state {
            GHOSTTY_TERMINAL_PROGRESS_STATE_REMOVE => Progress::Remove,
            GHOSTTY_TERMINAL_PROGRESS_STATE_SET => Progress::Set(percent.unwrap_or(0)),
            GHOSTTY_TERMINAL_PROGRESS_STATE_ERROR => Progress::Error(percent),
            GHOSTTY_TERMINAL_PROGRESS_STATE_PAUSE => Progress::Pause(percent),
            _ => Progress::Indeterminate,
        };
        effects(userdata).events.push(Event::Progress(progress));
    }
}

unsafe extern "C" fn read_paste(
    userdata: *mut c_void,
    _mime: GhosttyString,
    writer: GhosttyWriter,
) -> bool {
    unsafe {
        let text: &str = *userdata.cast::<&str>();
        match writer.write {
            Some(write) if !text.is_empty() => write(writer.userdata, text.as_ptr(), text.len()),
            Some(_) => true,
            None => false,
        }
    }
}
