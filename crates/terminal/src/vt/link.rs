use std::ops::Range;
use std::sync::Arc;

use ghostty_vt_sys::*;

use super::Vt;
use crate::snapshot::{Row, Snapshot, Span, Width};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: String,
    pub hyperlink: bool,
    pub spans: Vec<Span>,
}

impl Vt {
    pub fn link_at(&self, x: f32, y: f32) -> Option<Link> {
        let (col, row) = self.cell_at(x, y)?;
        self.link_at_cell(col, row)
    }

    pub fn link_at_cell(&self, col: u16, row: u16) -> Option<Link> {
        let screen = &self.shown;
        let cell = screen.get(usize::from(row))?.cells.get(usize::from(col))?;
        if cell.hyperlink {
            return self.hyperlink(col, row);
        }
        found_in(screen, col, row)
    }

    pub fn hover(&mut self, at: Option<(f32, f32)>, address: Option<String>) -> bool {
        self.hovered = at.and_then(|(x, y)| self.cell_at(x, y));
        self.hovered_address = address.filter(|_| self.hovered.is_some());
        let spans = self.hovered_spans();
        let changed = spans != self.underlined;
        self.underlined = spans;
        changed
    }

    pub(super) fn refresh_hover(&mut self) {
        if self.hovered.is_some() {
            self.underlined = self.hovered_spans();
        }
    }

    fn hovered_spans(&self) -> Vec<Span> {
        let Some((col, row)) = self.hovered else {
            return Vec::new();
        };
        let address = self.hovered_address.as_deref().and_then(|word| {
            let line = Line::through(&self.shown, col, row)?;
            let range = crate::links::word(&line.text, line.at)?;
            (line.text[range.clone()] == *word).then(|| line.spans(range))
        });
        address
            .or_else(|| self.link_at_cell(col, row).map(|l| l.spans))
            .unwrap_or_default()
    }

    fn hyperlink(&self, col: u16, row: u16) -> Option<Link> {
        let uri = self.uri_at(col, row)?;
        let cells = &self.shown.get(usize::from(row))?.cells;
        let same = |c: u16| {
            cells.get(usize::from(c)).is_some_and(|cell| cell.hyperlink)
                && self.uri_at(c, row).as_deref() == Some(uri.as_str())
        };
        let mut start = col;
        while start > 0 && same(start - 1) {
            start -= 1;
        }
        let mut end = col;
        while usize::from(end) + 1 < cells.len() && same(end + 1) {
            end += 1;
        }
        Some(Link {
            target: uri,
            hyperlink: true,
            spans: vec![Span { row, start, end }],
        })
    }

    fn uri_at(&self, col: u16, row: u16) -> Option<String> {
        let r = self.grid_ref(col, row)?;
        let mut len = 0usize;
        unsafe {
            match ghostty_grid_ref_hyperlink_uri(&r, std::ptr::null_mut(), 0, &mut len) {
                GHOSTTY_OUT_OF_SPACE if len > 0 => {}
                _ => return None,
            }
            let mut buf = vec![0u8; len];
            if ghostty_grid_ref_hyperlink_uri(&r, buf.as_mut_ptr(), buf.len(), &mut len)
                != GHOSTTY_SUCCESS
            {
                return None;
            }
            buf.truncate(len);
            String::from_utf8(buf).ok().filter(|u| !u.is_empty())
        }
    }
}

impl Snapshot {
    pub fn found_link(&self, col: u16, row: u16) -> Option<Link> {
        found_in(&self.screen, col, row)
    }
}

fn found_in(screen: &[Arc<Row>], col: u16, row: u16) -> Option<Link> {
    let line = Line::through(screen, col, row)?;
    let range = crate::links::find(&line.text, line.at)?;
    Some(Link {
        target: line.text[range.clone()].to_owned(),
        hyperlink: false,
        spans: line.spans(range),
    })
}

struct Line {
    text: String,
    places: Vec<(usize, u16, u16, u16)>,
    at: usize,
}

impl Line {
    fn through(screen: &[Arc<Row>], col: u16, row: u16) -> Option<Line> {
        let row = usize::from(row);
        if row >= screen.len() {
            return None;
        }
        let mut first = row;
        while first > 0 && screen[first - 1].wrapped {
            first -= 1;
        }
        let mut last = row;
        while last + 1 < screen.len() && screen[last].wrapped {
            last += 1;
        }
        let mut text = String::new();
        let mut places: Vec<(usize, u16, u16, u16)> = Vec::new();
        let mut at = None;
        for (y, r) in screen.iter().enumerate().take(last + 1).skip(first) {
            for (x, cell) in r.cells.iter().enumerate() {
                let x = x as u16;
                if matches!(cell.width, Width::SpacerTail | Width::SpacerHead) {
                    if y == row && x == col && cell.width == Width::SpacerTail {
                        at = places.last().map(|p| p.0);
                    }
                    continue;
                }
                if y == row && x == col {
                    at = Some(text.len());
                }
                let width = if cell.width == Width::Wide { 2 } else { 1 };
                places.push((text.len(), y as u16, x, width));
                match cell.text.as_str() {
                    "" => text.push(' '),
                    t => text.push_str(t),
                }
            }
        }
        Some(Line {
            text,
            places,
            at: at?,
        })
    }

    fn spans(&self, range: Range<usize>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for &(byte, y, x, width) in &self.places {
            if !range.contains(&byte) {
                continue;
            }
            let end = x + width - 1;
            match spans.last_mut() {
                Some(span) if span.row == y => span.end = end,
                _ => spans.push(Span {
                    row: y,
                    start: x,
                    end,
                }),
            }
        }
        spans
    }
}
