use std::ptr;

use ghostty_vt_sys::*;

use copy_mode::Pos;

use super::{Vt, ok};
use crate::snapshot::{Found, Match};

pub(super) struct Finder {
    search: GhosttySearch,
    needle: String,
    found: Found,
    hits: Vec<(u16, Match)>,
}

impl Finder {
    pub(super) fn new(term: GhosttyTerminal) -> Finder {
        let mut search: GhosttySearch = ptr::null_mut();
        ok(
            unsafe { ghostty_search_new(ptr::null(), &mut search, term) },
            "ghostty_search_new",
        );
        Finder {
            search,
            needle: String::new(),
            found: Found::default(),
            hits: Vec::new(),
        }
    }

    pub(super) fn needle(&self) -> &str {
        &self.needle
    }

    pub(super) fn set(&mut self, needle: &str) -> bool {
        if self.needle == needle {
            return false;
        }
        self.needle = needle.to_owned();
        let value = GhosttyString {
            ptr: needle.as_ptr(),
            len: needle.len(),
        };
        ok(
            unsafe {
                ghostty_search_set(
                    self.search,
                    GHOSTTY_SEARCH_OPT_NEEDLE,
                    (&raw const value).cast(),
                )
            },
            "SEARCH_OPT_NEEDLE",
        );
        if needle.is_empty() {
            self.found = Found::default();
            self.hits.clear();
        }
        true
    }

    pub(super) fn hits_on(&self, y: u16) -> Vec<Match> {
        if self.needle.is_empty() {
            return Vec::new();
        }
        self.hits
            .iter()
            .filter(|(row, _)| *row == y)
            .map(|(_, m)| *m)
            .collect()
    }

    pub(super) unsafe fn free(&mut self) {
        unsafe { ghostty_search_free(self.search) };
    }
}

impl Vt {
    pub fn find(&mut self, needle: &str) {
        if self.finder.is_none() {
            if needle.is_empty() {
                return;
            }
            self.finder = Some(Finder::new(self.term));
        }
        let finder = self.finder.as_mut().expect("made above");
        if finder.set(needle) && !needle.is_empty() {
            self.refresh_find();
        }
    }

    pub fn finding(&self) -> Option<&str> {
        self.finder
            .as_ref()
            .map(|f| f.needle.as_str())
            .filter(|n| !n.is_empty())
    }

    pub fn find_next(&mut self, back: bool) -> bool {
        let Some(search) = self.active_search() else {
            return false;
        };
        let result = unsafe {
            if back {
                ghostty_search_select_prev(search)
            } else {
                ghostty_search_select_next(search)
            }
        };
        self.refresh_find();
        result == GHOSTTY_SUCCESS
    }

    pub fn found(&self) -> Option<Found> {
        self.finding()?;
        self.finder.as_ref().map(|f| f.found)
    }

    pub(super) fn matches_on(&self, y: u16) -> Vec<Match> {
        if let Some(hits) = self.copy_matches_on(y) {
            return hits;
        }
        self.finder
            .as_ref()
            .map(|f| f.hits_on(y))
            .unwrap_or_default()
    }

    fn active_search(&self) -> Option<GhosttySearch> {
        self.finder
            .as_ref()
            .filter(|f| !f.needle.is_empty())
            .map(|f| f.search)
    }

    pub(super) fn refresh_find(&mut self) {
        let size = self.effects().size;
        if let Some(finder) = self.finder.as_mut().filter(|f| !f.needle.is_empty()) {
            unsafe { finder.refresh(self.term, size.columns, size.rows) };
        }
    }
}

impl Finder {
    pub(super) unsafe fn refresh(&mut self, term: GhosttyTerminal, cols: u16, rows: u16) {
        let search = self.search;
        unsafe {
            ok(ghostty_search_run(search), "ghostty_search_run");
            let mut status = GHOSTTY_SEARCH_STATUS_COMPLETE;
            ghostty_search_get(search, GHOSTTY_SEARCH_DATA_STATUS, (&raw mut status).cast());
            let mut total = 0usize;
            ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_TOTAL_MATCHES,
                (&raw mut total).cast(),
            );
            let mut index = 0usize;
            let selected = (ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_SELECTED_INDEX,
                (&raw mut index).cast(),
            ) == GHOSTTY_SUCCESS)
                .then_some(index);
            let mut chosen = GhosttySelection::default();
            let has_chosen = ghostty_search_get(
                search,
                GHOSTTY_SEARCH_DATA_SELECTED_MATCH,
                (&raw mut chosen).cast(),
            ) == GHOSTTY_SUCCESS;

            let matches = selections(search, GHOSTTY_SEARCH_DATA_VIEWPORT_MATCHES);
            let (cols, rows) = (cols.max(1), rows.max(1));
            let mut hits = Vec::new();
            for m in &matches {
                let mut equal = false;
                if has_chosen {
                    ghostty_terminal_selection_equal(term, m, &chosen, &mut equal);
                }
                let mut start = GhosttyPointCoordinate::default();
                let mut end = GhosttyPointCoordinate::default();
                let ends = (
                    ghostty_terminal_point_from_grid_ref(
                        term,
                        &m.start,
                        GHOSTTY_POINT_TAG_VIEWPORT,
                        &mut start,
                    ),
                    ghostty_terminal_point_from_grid_ref(
                        term,
                        &m.end,
                        GHOSTTY_POINT_TAG_VIEWPORT,
                        &mut end,
                    ),
                );
                if ends != (GHOSTTY_SUCCESS, GHOSTTY_SUCCESS) {
                    continue;
                }
                let mut last_ref = m.end;
                if (start.y, start.x) > (end.y, end.x) {
                    std::mem::swap(&mut start, &mut end);
                    last_ref = m.start;
                }
                if wide_at(&last_ref) {
                    end.x += 1;
                }
                let last_row = end.y.min(u32::from(rows) - 1);
                for y in start.y..=last_row {
                    let first = if y == start.y { start.x } else { 0 };
                    let last = if y == end.y { end.x } else { cols - 1 };
                    if first <= last && first < cols {
                        hits.push((
                            y as u16,
                            Match {
                                start: first,
                                end: last.min(cols - 1),
                                selected: equal,
                            },
                        ));
                    }
                }
            }
            hits.sort_by_key(|(y, m)| (*y, m.start));
            self.found = Found {
                total,
                selected,
                complete: status == GHOSTTY_SEARCH_STATUS_COMPLETE,
            };
            self.hits = hits;
        }
    }

    pub(super) unsafe fn all(&mut self, term: GhosttyTerminal) -> Vec<(Pos, Pos)> {
        unsafe {
            ok(ghostty_search_run(self.search), "ghostty_search_run");
            let matches = selections(self.search, GHOSTTY_SEARCH_DATA_MATCHES);
            let point = |r: &GhosttyGridRef| {
                let mut at = GhosttyPointCoordinate::default();
                (ghostty_terminal_point_from_grid_ref(term, r, GHOSTTY_POINT_TAG_SCREEN, &mut at)
                    == GHOSTTY_SUCCESS)
                    .then(|| Pos::new(at.y as usize, usize::from(at.x)))
            };
            let mut all: Vec<(Pos, Pos)> = matches
                .iter()
                .filter_map(|m| {
                    let (a, b) = (point(&m.start)?, point(&m.end)?);
                    Some((a.min(b), a.max(b)))
                })
                .collect();
            all.sort();
            all
        }
    }
}

unsafe fn selections(search: GhosttySearch, what: GhosttySearchData) -> Vec<GhosttySelection> {
    let mut buffer = GhosttySelectionBuffer {
        ptr: ptr::null_mut(),
        cap: 0,
        len: 0,
    };
    unsafe {
        match ghostty_search_get(search, what, (&raw mut buffer).cast()) {
            GHOSTTY_OUT_OF_SPACE if buffer.len > 0 => {
                let mut matches = vec![GhosttySelection::default(); buffer.len];
                buffer = GhosttySelectionBuffer {
                    ptr: matches.as_mut_ptr(),
                    cap: matches.len(),
                    len: 0,
                };
                if ghostty_search_get(search, what, (&raw mut buffer).cast()) != GHOSTTY_SUCCESS {
                    buffer.len = 0;
                }
                matches.truncate(buffer.len);
                matches
            }
            _ => Vec::new(),
        }
    }
}

unsafe fn wide_at(r: &GhosttyGridRef) -> bool {
    let mut cell: GhosttyCell = 0;
    unsafe {
        if ghostty_grid_ref_cell(r, &mut cell) != GHOSTTY_SUCCESS {
            return false;
        }
        let mut wide: GhosttyCellWide = GHOSTTY_CELL_WIDE_NARROW;
        ghostty_cell_get(cell, GHOSTTY_CELL_DATA_WIDE, (&raw mut wide).cast());
        wide == GHOSTTY_CELL_WIDE_WIDE
    }
}
