use std::collections::BTreeMap;
use std::ptr;

use copy_mode::{Buffer, Command, Pos, Range, Row, Session, Visual};
use ghostty_vt_sys::*;

use super::find::Finder;
use super::{Vt, read_meta, set, terminal_get};
use crate::snapshot::{ActiveScreen, CopyView, Cursor, CursorStyle, Match};

struct Tracked(GhosttyTrackedGridRef);

impl Tracked {
    fn new(term: GhosttyTerminal, at: Pos) -> Option<Tracked> {
        let mut out: GhosttyTrackedGridRef = ptr::null_mut();
        let result = unsafe { ghostty_terminal_grid_ref_track(term, screen_point(at), &mut out) };
        (result == GHOSTTY_SUCCESS && !out.is_null()).then_some(Tracked(out))
    }

    fn get(&self, tag: GhosttyPointTag) -> Option<Pos> {
        let mut at = GhosttyPointCoordinate::default();
        let result = unsafe { ghostty_tracked_grid_ref_point(self.0, tag, &mut at) };
        (result == GHOSTTY_SUCCESS).then(|| Pos::new(at.y as usize, usize::from(at.x)))
    }

    fn set(&mut self, term: GhosttyTerminal, at: Pos) {
        unsafe { ghostty_tracked_grid_ref_set(self.0, term, screen_point(at)) };
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        unsafe { ghostty_tracked_grid_ref_free(self.0) };
    }
}

fn screen_point(at: Pos) -> GhosttyPoint {
    GhosttyPoint {
        tag: GHOSTTY_POINT_TAG_SCREEN,
        value: GhosttyPointValue {
            coordinate: GhosttyPointCoordinate {
                x: at.col.min(usize::from(u16::MAX)) as u16,
                y: at.row.min(u32::MAX as usize) as u32,
            },
        },
    }
}

pub(super) struct Copying {
    session: Session,
    cursor: Tracked,
    anchor: Option<Tracked>,
    marks: BTreeMap<char, Tracked>,
    pin: Option<Tracked>,
    screen: ActiveScreen,
    message: Option<String>,
    search: Finder,
}

impl Copying {
    pub(super) unsafe fn free(&mut self) {
        unsafe { self.search.free() };
    }
}

struct Reader<'a> {
    term: GhosttyTerminal,
    cols: usize,
    total: usize,
    view: (usize, usize),
    search: &'a mut Finder,
}

impl Buffer for Reader<'_> {
    fn rows(&self) -> usize {
        self.total
    }

    fn cols(&self) -> usize {
        self.cols
    }

    fn row(&mut self, y: usize) -> Row {
        unsafe { read_row(self.term, y, self.cols) }
    }

    fn view(&self) -> (usize, usize) {
        self.view
    }

    fn matches(&mut self, query: &str) -> Vec<(Pos, Pos)> {
        self.search.set(query);
        unsafe { self.search.all(self.term) }
    }
}

unsafe fn read_row(term: GhosttyTerminal, y: usize, cols: usize) -> Row {
    let mut cells = Vec::with_capacity(cols);
    let mut wrapped = false;
    unsafe {
        for x in 0..cols {
            let mut r = GhosttyGridRef::default();
            if ghostty_terminal_grid_ref(term, screen_point(Pos::new(y, x)), &mut r)
                != GHOSTTY_SUCCESS
            {
                cells.push(Some(' '));
                continue;
            }
            if x == 0 {
                let mut row: GhosttyRow = 0;
                if ghostty_grid_ref_row(&r, &mut row) == GHOSTTY_SUCCESS {
                    ghostty_row_get(row, GHOSTTY_ROW_DATA_WRAP, (&raw mut wrapped).cast());
                }
            }
            let mut cell: GhosttyCell = 0;
            if ghostty_grid_ref_cell(&r, &mut cell) != GHOSTTY_SUCCESS {
                cells.push(Some(' '));
                continue;
            }
            let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
            ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, (&raw mut wide).cast());
            let mut codepoint = 0u32;
            ghostty_cell_get(
                cell,
                GHOSTTY_CELL_DATA_CODEPOINT,
                (&raw mut codepoint).cast(),
            );
            cells.push(match wide {
                GHOSTTY_CELL_WIDE_SPACER_TAIL | GHOSTTY_CELL_WIDE_SPACER_HEAD => None,
                _ => Some(
                    char::from_u32(codepoint)
                        .filter(|&c| c != '\0')
                        .unwrap_or(' '),
                ),
            });
        }
    }
    Row { cells, wrapped }
}

fn scroll_state(term: GhosttyTerminal) -> (usize, usize, usize) {
    let bar: GhosttyTerminalScrollbar =
        unsafe { terminal_get(term, GHOSTTY_TERMINAL_DATA_SCROLLBAR) };
    (
        (bar.total as usize).max(1),
        bar.offset as usize,
        (bar.len as usize).max(1),
    )
}

impl Vt {
    pub fn copy_start(&mut self) {
        self.copy_end();
        let term = self.term;
        let (total, top, height) = scroll_state(term);
        let at = self.program_cursor(total, height);
        let at = match at {
            Some(at) if at.row >= top && at.row < top + height => at,
            _ => Pos::new((top + height - 1).min(total - 1), 0),
        };
        let Some(cursor) = Tracked::new(term, at) else {
            return;
        };
        let screen = unsafe { read_meta(term) }.active_screen;
        self.copying = Some(Copying {
            session: Session::new(at),
            cursor,
            anchor: None,
            marks: BTreeMap::new(),
            pin: None,
            screen,
            message: None,
            search: Finder::new(term),
        });
        self.clear_selection();
        self.scroll(crate::Scroll::Row(top));
    }

    pub(super) fn copy_pin(&mut self) {
        let term = self.term;
        let Some(copying) = self.copying.as_mut() else {
            return;
        };
        let (_, top, _) = scroll_state(term);
        let at = Pos::new(top, 0);
        match &mut copying.pin {
            Some(pin) => pin.set(term, at),
            None => copying.pin = Tracked::new(term, at),
        }
    }

    pub(super) fn copy_keep_pinned(&mut self) {
        let Some(row) = self
            .copying
            .as_ref()
            .and_then(|c| c.pin.as_ref())
            .and_then(|p| p.get(GHOSTTY_POINT_TAG_SCREEN))
            .map(|p| p.row)
        else {
            return;
        };
        let (_, top, _) = scroll_state(self.term);
        if row != top {
            self.scroll(crate::Scroll::Row(row));
        }
    }

    pub fn copying(&self) -> bool {
        self.copying.is_some()
    }

    pub fn copy_run(&mut self, command: &Command) -> Option<String> {
        let mut copying = self.copying.take()?;
        let term = self.term;
        let (total, top, height) = scroll_state(term);
        let cols = usize::from(self.effects().size.columns.max(1));
        let screen = unsafe { read_meta(term) }.active_screen;
        let cursor = copying.cursor.get(GHOSTTY_POINT_TAG_SCREEN);
        match cursor {
            Some(at) if screen == copying.screen => {
                copying.session.cursor = at;
                copying.session.anchor = copying
                    .anchor
                    .as_ref()
                    .and_then(|a| a.get(GHOSTTY_POINT_TAG_SCREEN));
                if copying.session.anchor.is_none() {
                    copying.session.visual = None;
                }
                copying
                    .marks
                    .retain(|_, m| m.get(GHOSTTY_POINT_TAG_SCREEN).is_some());
                copying.session.marks = copying
                    .marks
                    .iter()
                    .filter_map(|(&name, m)| Some((name, m.get(GHOSTTY_POINT_TAG_SCREEN)?)))
                    .collect();
            }
            _ => {
                let at = Pos::new((top + height - 1).min(total - 1), 0);
                copying.session = Session::new(at);
                copying.anchor = None;
                copying.marks.clear();
                copying.screen = screen;
                match Tracked::new(term, at) {
                    Some(cursor) => copying.cursor = cursor,
                    None => {
                        self.copying = Some(copying);
                        return None;
                    }
                }
            }
        }
        let out = {
            let mut reader = Reader {
                term,
                cols,
                total,
                view: (top, height),
                search: &mut copying.search,
            };
            copying.session.run(command, &mut reader)
        };
        let session = &copying.session;
        copying.cursor.set(term, session.cursor);
        copying.anchor = match (copying.anchor.take(), session.anchor) {
            (Some(mut tracked), Some(at)) => {
                tracked.set(term, at);
                Some(tracked)
            }
            (None, Some(at)) => Tracked::new(term, at),
            (_, None) => None,
        };
        let marks = std::mem::take(&mut copying.marks);
        copying.marks = session
            .marks
            .iter()
            .filter_map(|(&name, &at)| Some((name, Tracked::new(term, at)?)))
            .collect();
        drop(marks);
        copying.message = out.message;
        let (new_top, selection) = (session.top, session.selection(cols));
        self.copying = Some(copying);
        if new_top != top {
            self.scroll(crate::Scroll::Row(new_top));
        }
        match selection {
            Some(range) => self.install(range),
            None => self.clear_selection(),
        }
        let range = out.yank?;
        self.install(range);
        let text = self.selection_text();
        if text.is_none() {
            if let Some(copying) = self.copying.as_mut() {
                copying.message = Some("Nothing to copy".into());
            }
            match selection {
                Some(range) => self.install(range),
                None => self.clear_selection(),
            }
        }
        text
    }

    pub fn copy_end(&mut self) {
        let Some(mut copying) = self.copying.take() else {
            return;
        };
        unsafe { copying.free() };
        self.clear_selection();
        let (total, _, height) = scroll_state(self.term);
        if total > height {
            self.scroll(crate::Scroll::Bottom);
        }
    }

    fn program_cursor(&self, total: usize, height: usize) -> Option<Pos> {
        let (x, y): (u16, u16) = unsafe {
            (
                terminal_get(self.term, GHOSTTY_TERMINAL_DATA_CURSOR_X),
                terminal_get(self.term, GHOSTTY_TERMINAL_DATA_CURSOR_Y),
            )
        };
        let row = total.saturating_sub(height) + usize::from(y);
        (row < total).then(|| Pos::new(row, usize::from(x)))
    }

    fn install(&mut self, range: Range) {
        let point = |at: Pos| {
            let mut out = GhosttyGridRef::default();
            (unsafe { ghostty_terminal_grid_ref(self.term, screen_point(at), &mut out) }
                == GHOSTTY_SUCCESS)
                .then_some(out)
        };
        let (Some(start), Some(end)) = (point(range.start), point(range.end)) else {
            return;
        };
        let selection = GhosttySelection {
            start,
            end,
            rectangle: range.kind == Visual::Block,
        };
        unsafe {
            set(
                self.term,
                GHOSTTY_TERMINAL_OPT_SELECTION,
                (&raw const selection).cast(),
            )
        };
    }

    pub(super) fn copy_cursor(&self) -> Option<Cursor> {
        let copying = self.copying.as_ref()?;
        let at = copying.cursor.get(GHOSTTY_POINT_TAG_VIEWPORT);
        Some(Cursor {
            position: at.map(|p| (p.col as u16, p.row as u16)),
            wide_tail: false,
            visible: true,
            blinking: false,
            password_input: false,
            style: CursorStyle::Block,
        })
    }

    pub(super) fn copy_view(&self) -> Option<CopyView> {
        let copying = self.copying.as_ref()?;
        let (total, _, _) = scroll_state(self.term);
        let row = copying
            .cursor
            .get(GHOSTTY_POINT_TAG_SCREEN)
            .map_or(copying.session.cursor.row, |p| p.row);
        Some(CopyView {
            row: row + 1,
            total,
            message: copying.message.clone(),
        })
    }

    pub(super) fn refresh_copy_search(&mut self) {
        let size = self.effects().size;
        let term = self.term;
        if let Some(copying) = self.copying.as_mut()
            && !copying.search.needle().is_empty()
        {
            unsafe { copying.search.refresh(term, size.columns, size.rows) };
        }
    }

    pub(super) fn copy_matches_on(&self, y: u16) -> Option<Vec<Match>> {
        let copying = self.copying.as_ref()?;
        if copying.search.needle().is_empty() {
            return None;
        }
        let cursor = copying.cursor.get(GHOSTTY_POINT_TAG_VIEWPORT);
        let mut hits = copying.search.hits_on(y);
        for hit in &mut hits {
            hit.selected = cursor.is_some_and(|c| {
                c.row == usize::from(y)
                    && (usize::from(hit.start)..=usize::from(hit.end)).contains(&c.col)
            });
        }
        Some(hits)
    }
}
