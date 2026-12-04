use std::ptr;
use std::time::{Duration, Instant};

use ghostty_vt_sys::*;

use super::{Vt, ok, set};
use crate::input::{SelectAction, SelectEvent};

pub const AUTOSCROLL_EVERY: Duration = Duration::from_millis(15);

pub(super) struct Selector {
    gesture: GhosttySelectionGesture,
    press: GhosttySelectionGestureEvent,
    drag: GhosttySelectionGestureEvent,
    release: GhosttySelectionGestureEvent,
    tick: GhosttySelectionGestureEvent,
    extending: bool,
    last: Option<SelectEvent>,
    tick_at: Option<Instant>,
}

impl Selector {
    pub(super) fn new() -> Selector {
        unsafe {
            let mut gesture: GhosttySelectionGesture = ptr::null_mut();
            ok(
                ghostty_selection_gesture_new(ptr::null(), &mut gesture),
                "ghostty_selection_gesture_new",
            );
            let event = |kind| {
                let mut event: GhosttySelectionGestureEvent = ptr::null_mut();
                ok(
                    ghostty_selection_gesture_event_new(ptr::null(), &mut event, kind),
                    "ghostty_selection_gesture_event_new",
                );
                event
            };
            Selector {
                gesture,
                press: event(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_PRESS),
                drag: event(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_DRAG),
                release: event(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_RELEASE),
                tick: event(GHOSTTY_SELECTION_GESTURE_EVENT_TYPE_AUTOSCROLL_TICK),
                extending: false,
                last: None,
                tick_at: None,
            }
        }
    }

    pub(super) unsafe fn free(&mut self, term: GhosttyTerminal) {
        unsafe {
            ghostty_selection_gesture_event_free(self.tick);
            ghostty_selection_gesture_event_free(self.release);
            ghostty_selection_gesture_event_free(self.drag);
            ghostty_selection_gesture_event_free(self.press);
            ghostty_selection_gesture_free(self.gesture, term);
        }
    }
}

impl Vt {
    pub fn select(&mut self, event: &SelectEvent, now: Instant) {
        let Some((col, row)) = self.cell_at(event.x, event.y) else {
            return;
        };
        match event.action {
            SelectAction::Press if event.extend && self.has_selection() => {
                self.selector.extending = true;
                self.move_selection_end(col, row);
            }
            SelectAction::Drag if self.selector.extending => self.move_selection_end(col, row),
            SelectAction::Press => {
                self.selector.extending = false;
                self.selector.last = None;
                self.selector.tick_at = None;
                let behavior = match event.clicks {
                    0 | 1 => GHOSTTY_SELECTION_GESTURE_BEHAVIOR_CELL,
                    2 => GHOSTTY_SELECTION_GESTURE_BEHAVIOR_WORD,
                    _ => GHOSTTY_SELECTION_GESTURE_BEHAVIOR_LINE,
                };
                let behaviors = GhosttySelectionGestureBehaviors {
                    single_click: behavior,
                    double_click: behavior,
                    triple_click: behavior,
                };
                let e = self.selector.press;
                let selected = unsafe {
                    self.set_ref(e, col, row);
                    self.set_position(e, event);
                    ghostty_selection_gesture_event_set(
                        e,
                        GHOSTTY_SELECTION_GESTURE_EVENT_OPT_BEHAVIORS,
                        (&raw const behaviors).cast(),
                    );
                    self.apply(e)
                };
                if !selected {
                    self.clear_selection();
                }
            }
            SelectAction::Drag => {
                let e = self.selector.drag;
                unsafe {
                    self.set_ref(e, col, row);
                    self.set_position(e, event);
                    self.set_geometry(e);
                    self.apply(e);
                }
                self.selector.last = Some(*event);
                self.follow_autoscroll(now);
            }
            SelectAction::Release => {
                self.selector.extending = false;
                self.selector.last = None;
                self.selector.tick_at = None;
                let e = self.selector.release;
                unsafe {
                    self.set_ref(e, col, row);
                    self.apply(e);
                }
            }
        }
    }

    pub fn autoscroll_deadline(&self) -> Option<Instant> {
        self.selector.tick_at
    }

    pub fn autoscroll(&mut self, now: Instant) -> bool {
        let (Some(due), Some(last)) = (self.selector.tick_at, self.selector.last) else {
            return false;
        };
        if now < due {
            return false;
        }
        let Some((col, row)) = self.cell_at(last.x, last.y) else {
            self.selector.tick_at = None;
            return false;
        };
        let e = self.selector.tick;
        let coordinate = GhosttyPointCoordinate {
            x: col,
            y: u32::from(row),
        };
        let ticked = unsafe {
            ghostty_selection_gesture_event_set(
                e,
                GHOSTTY_SELECTION_GESTURE_EVENT_OPT_VIEWPORT,
                (&raw const coordinate).cast(),
            );
            self.set_position(e, &last);
            self.set_geometry(e);
            self.apply(e)
        };
        if ticked {
            self.selector.tick_at = None;
            self.follow_autoscroll(now);
        } else {
            self.selector.tick_at = None;
        }
        ticked
    }

    pub fn has_selection(&self) -> bool {
        self.selection().is_some()
    }

    pub fn select_all(&mut self) {
        let mut selection = GhosttySelection::default();
        unsafe {
            if ghostty_terminal_select_all(self.term, &mut selection) == GHOSTTY_SUCCESS {
                set(
                    self.term,
                    GHOSTTY_TERMINAL_OPT_SELECTION,
                    (&raw const selection).cast(),
                );
            }
        }
    }

    pub fn clear_selection(&mut self) {
        unsafe { set(self.term, GHOSTTY_TERMINAL_OPT_SELECTION, ptr::null()) };
    }

    pub fn selection_text(&self) -> Option<String> {
        let selection = self.selection()?;
        let yes = true;
        unsafe {
            let mut formatter: GhosttyFormatter = ptr::null_mut();
            ok(
                ghostty_formatter_terminal_new(ptr::null(), &mut formatter, self.term),
                "ghostty_formatter_terminal_new",
            );
            ok(
                ghostty_formatter_set(
                    formatter,
                    GHOSTTY_FORMATTER_OPT_SELECTION,
                    (&raw const selection).cast(),
                ),
                "FORMATTER_OPT_SELECTION",
            );
            ok(
                ghostty_formatter_set(
                    formatter,
                    GHOSTTY_FORMATTER_OPT_UNWRAP,
                    (&raw const yes).cast(),
                ),
                "FORMATTER_OPT_UNWRAP",
            );
            ok(
                ghostty_formatter_set(
                    formatter,
                    GHOSTTY_FORMATTER_OPT_TRIM,
                    (&raw const yes).cast(),
                ),
                "FORMATTER_OPT_TRIM",
            );
            let (mut out, mut len) = (ptr::null_mut::<u8>(), 0usize);
            let result = ghostty_formatter_format_alloc(formatter, ptr::null(), &mut out, &mut len);
            ghostty_formatter_free(formatter);
            ok(result, "ghostty_formatter_format_alloc");
            let text = if out.is_null() || len == 0 {
                String::new()
            } else {
                String::from_utf8_lossy(std::slice::from_raw_parts(out, len)).into_owned()
            };
            ghostty_free(ptr::null(), out, len);
            (!text.is_empty()).then_some(text)
        }
    }

    fn selection(&self) -> Option<GhosttySelection> {
        let mut selection = GhosttySelection::default();
        let result = unsafe {
            ghostty_terminal_get(
                self.term,
                GHOSTTY_TERMINAL_DATA_SELECTION,
                (&raw mut selection).cast(),
            )
        };
        match result {
            GHOSTTY_SUCCESS => Some(selection),
            GHOSTTY_NO_VALUE => None,
            other => panic!("TERMINAL_DATA_SELECTION returned {other}"),
        }
    }

    pub(super) fn cell_at(&self, x: f32, y: f32) -> Option<(u16, u16)> {
        let size = self.effects().size;
        if size.cell_width == 0 || size.cell_height == 0 {
            return None;
        }
        let along = |px: f32, cell: u32, cells: u16| {
            let n = (px.max(0.0) / cell as f32).floor() as u32;
            n.min(u32::from(cells.max(1)) - 1) as u16
        };
        Some((
            along(x, size.cell_width, size.columns),
            along(y, size.cell_height, size.rows),
        ))
    }

    pub(super) fn grid_ref(&self, col: u16, row: u16) -> Option<GhosttyGridRef> {
        let point = GhosttyPoint {
            tag: GHOSTTY_POINT_TAG_VIEWPORT,
            value: GhosttyPointValue {
                coordinate: GhosttyPointCoordinate {
                    x: col,
                    y: u32::from(row),
                },
            },
        };
        let mut out = GhosttyGridRef::default();
        (unsafe { ghostty_terminal_grid_ref(self.term, point, &mut out) } == GHOSTTY_SUCCESS)
            .then_some(out)
    }

    fn move_selection_end(&mut self, col: u16, row: u16) {
        let (Some(mut selection), Some(end)) = (self.selection(), self.grid_ref(col, row)) else {
            return;
        };
        selection.end = end;
        unsafe {
            set(
                self.term,
                GHOSTTY_TERMINAL_OPT_SELECTION,
                (&raw const selection).cast(),
            )
        };
    }

    unsafe fn apply(&mut self, e: GhosttySelectionGestureEvent) -> bool {
        let mut selection = GhosttySelection::default();
        unsafe {
            match ghostty_selection_gesture_event(
                self.selector.gesture,
                self.term,
                e,
                &mut selection,
            ) {
                GHOSTTY_SUCCESS => {
                    set(
                        self.term,
                        GHOSTTY_TERMINAL_OPT_SELECTION,
                        (&raw const selection).cast(),
                    );
                    true
                }
                _ => false,
            }
        }
    }

    unsafe fn set_ref(&self, e: GhosttySelectionGestureEvent, col: u16, row: u16) {
        let r = self.grid_ref(col, row);
        let value = r.as_ref().map_or(ptr::null(), |r| ptr::from_ref(r).cast());
        unsafe {
            ghostty_selection_gesture_event_set(e, GHOSTTY_SELECTION_GESTURE_EVENT_OPT_REF, value)
        };
    }

    unsafe fn set_position(&self, e: GhosttySelectionGestureEvent, event: &SelectEvent) {
        let position = GhosttySurfacePosition {
            x: f64::from(event.x),
            y: f64::from(event.y),
        };
        let rectangle = event.rectangle;
        unsafe {
            ghostty_selection_gesture_event_set(
                e,
                GHOSTTY_SELECTION_GESTURE_EVENT_OPT_POSITION,
                (&raw const position).cast(),
            );
            if e != self.selector.press {
                ghostty_selection_gesture_event_set(
                    e,
                    GHOSTTY_SELECTION_GESTURE_EVENT_OPT_RECTANGLE,
                    (&raw const rectangle).cast(),
                );
            }
        }
    }

    unsafe fn set_geometry(&self, e: GhosttySelectionGestureEvent) {
        let size = self.effects().size;
        let geometry = GhosttySelectionGestureGeometry {
            columns: u32::from(size.columns.max(1)),
            cell_width: size.cell_width.max(1),
            padding_left: 0,
            screen_height: (u32::from(size.rows.max(1)) * size.cell_height).max(1),
        };
        unsafe {
            ghostty_selection_gesture_event_set(
                e,
                GHOSTTY_SELECTION_GESTURE_EVENT_OPT_GEOMETRY,
                (&raw const geometry).cast(),
            )
        };
    }

    fn follow_autoscroll(&mut self, now: Instant) {
        let mut direction = GHOSTTY_SELECTION_GESTURE_AUTOSCROLL_NONE;
        let result = unsafe {
            ghostty_selection_gesture_get(
                self.selector.gesture,
                self.term,
                GHOSTTY_SELECTION_GESTURE_DATA_AUTOSCROLL,
                (&raw mut direction).cast(),
            )
        };
        let scrolling =
            result == GHOSTTY_SUCCESS && direction != GHOSTTY_SELECTION_GESTURE_AUTOSCROLL_NONE;
        self.selector.tick_at = match (scrolling, self.selector.tick_at) {
            (false, _) => None,
            (true, Some(due)) => Some(due),
            (true, None) => Some(now + AUTOSCROLL_EVERY),
        };
    }
}
