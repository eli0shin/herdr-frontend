use std::collections::BTreeMap;

use crate::buffer::{Buffer, Pos, Spot, Text};
use crate::command::{Command, Motion, Object, Reach, Visual};

const GROW_LIMIT: usize = 64;
use crate::{motion, object};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Col(usize),
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Search {
    pub query: String,
    pub backward: bool,
    pub whole: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub start: Pos,
    pub end: Pos,
    pub kind: Visual,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub yank: Option<Range>,
    pub message: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub cursor: Pos,
    pub anchor: Option<Pos>,
    pub visual: Option<Visual>,
    pub want: Want,
    pub marks: BTreeMap<char, Pos>,
    pub(crate) search: Option<Search>,
    pub top: usize,
    pub height: usize,
}

impl Session {
    pub fn new(cursor: Pos) -> Session {
        Session {
            cursor,
            anchor: None,
            visual: None,
            want: Want::Col(cursor.col),
            marks: BTreeMap::new(),
            search: None,
            top: 0,
            height: 1,
        }
    }

    pub fn query(&self) -> Option<&str> {
        self.search.as_ref().map(|s| s.query.as_str())
    }

    pub fn selection(&self, cols: usize) -> Option<Range> {
        let (anchor, kind) = (self.anchor?, self.visual?);
        let (a, b) = (anchor.min(self.cursor), anchor.max(self.cursor));
        Some(match kind {
            Visual::Chars => Range {
                start: a,
                end: b,
                kind,
            },
            Visual::Lines => Range {
                start: Pos::new(a.row, 0),
                end: Pos::new(b.row, cols.saturating_sub(1)),
                kind,
            },
            Visual::Block => Range {
                start: anchor,
                end: self.cursor,
                kind,
            },
        })
    }

    pub fn run<B: Buffer + ?Sized>(&mut self, command: &Command, buffer: &mut B) -> Outcome {
        let (top, height) = buffer.view();
        self.top = top;
        self.height = height.max(1);
        let mut t = Text::new(buffer);
        self.cursor = t.clamp(self.cursor);
        self.anchor = self.anchor.map(|a| t.clamp(a));
        let mut out = Outcome::default();
        match command {
            Command::Move { motion, count } => match motion::go(motion, *count, self, &mut t) {
                Ok(moved) => {
                    if motion.jumps() && moved.to != self.cursor {
                        self.marks.insert('\'', self.cursor);
                    }
                    self.cursor = moved.to;
                    self.want = moved.want;
                    if let Some(top) = moved.top {
                        self.top = top;
                    }
                }
                Err(message) => out.message = message,
            },
            Command::Visual(Some(kind)) => {
                if self.visual.is_none() {
                    self.anchor = Some(self.cursor);
                }
                self.visual = Some(*kind);
            }
            Command::Visual(None) => {
                self.visual = None;
                self.anchor = None;
            }
            Command::SwapEnds => {
                if let Some(anchor) = self.anchor {
                    self.anchor = Some(self.cursor);
                    self.cursor = anchor;
                    self.want = Want::Col(anchor.col);
                }
            }
            Command::Select {
                object,
                inner,
                count,
            } => {
                if let Some((start, end)) = self.grow(&mut t, *object, *inner, *count) {
                    if self.visual.is_none() {
                        self.visual = Some(if object.linewise() {
                            Visual::Lines
                        } else {
                            Visual::Chars
                        });
                    }
                    self.anchor = Some(start);
                    self.cursor = end;
                    self.want = Want::Col(end.col);
                }
            }
            Command::Mark(name) => {
                self.marks.insert(*name, self.cursor);
            }
            Command::Yank => out.yank = self.selection(t.cols),
            Command::YankMotion { motion, count } => {
                let mut probe = self.clone();
                match motion::go(motion, *count, &mut probe, &mut t) {
                    Ok(moved) => {
                        self.search = probe.search;
                        out.yank = reach(&mut t, motion, self.cursor, moved.to);
                    }
                    Err(message) => out.message = message,
                }
            }
            Command::YankObject {
                object,
                inner,
                count,
            } => {
                out.yank = object::find(&mut t, self.cursor, *object, *inner, *count).map(
                    |(start, end)| Range {
                        start,
                        end,
                        kind: if object.linewise() {
                            Visual::Lines
                        } else {
                            Visual::Chars
                        },
                    },
                );
            }
            Command::YankLines { count } => {
                let end = (self.cursor.row + count.max(&1) - 1).min(t.last_row());
                out.yank = Some(Range {
                    start: Pos::new(self.cursor.row, 0),
                    end: Pos::new(end, t.cols - 1),
                    kind: Visual::Lines,
                });
            }
        }
        if command.yanks() && out.yank.is_none() && out.message.is_none() {
            out.message = Some("Nothing to copy".into());
        }
        self.follow(t.total);
        out
    }

    fn grow<B: Buffer + ?Sized>(
        &self,
        t: &mut Text<B>,
        object: Object,
        inner: bool,
        count: usize,
    ) -> Option<(Pos, Pos)> {
        let selected = self
            .anchor
            .filter(|_| self.visual.is_some())
            .map(|a| (a.min(self.cursor), a.max(self.cursor)));
        let Some((a, b)) = selected else {
            return object::find(t, self.cursor, object, inner, count);
        };
        let back = self.anchor.is_some_and(|anchor| self.cursor < anchor);
        let fresh = match object {
            Object::Paragraph => t.line_rows(a.row).0 == t.line_rows(b.row).0,
            _ => a == b,
        };
        let found = match object {
            Object::Word { .. } | Object::Paragraph if fresh => {
                return object::find(t, self.cursor, object, inner, count);
            }
            Object::Word { .. } => {
                let mut spot = Spot::Cell(self.cursor);
                let at = loop {
                    spot = if back { t.prev(spot)? } else { t.next(spot)? };
                    if let Spot::Cell(p) = spot {
                        break p;
                    }
                };
                object::find(t, at, object, inner, count)?
            }
            Object::Paragraph => {
                let (first, last) = t.line_rows(self.cursor.row);
                let row = if back {
                    first.checked_sub(1)?
                } else if last < t.last_row() {
                    last + 1
                } else {
                    return None;
                };
                object::find(t, Pos::new(row, 0), object, inner, count)?
            }
            Object::Bracket(_) | Object::Quote(_) => {
                let covered = |(start, end): (Pos, Pos)| a <= start && end <= b;
                let mut more = count;
                let mut found = object::find(t, self.cursor, object, inner, more)?;
                while covered(found) {
                    more += 1;
                    if more > count + GROW_LIMIT {
                        return None;
                    }
                    found = object::find(t, self.cursor, object, inner, more)?;
                }
                found
            }
        };
        if fresh {
            return Some(found);
        }
        Some((found.0.min(a), found.1.max(b)))
    }

    fn follow(&mut self, total: usize) {
        let height = self.height;
        let row = self.cursor.row;
        if row < self.top {
            self.top = if self.top - row > height / 2 {
                row.saturating_sub(height / 2)
            } else {
                row
            };
        } else if row >= self.top + height {
            let past = row + 1 - (self.top + height);
            self.top = if past > height / 2 {
                row.saturating_sub(height / 2)
            } else {
                row + 1 - height
            };
        }
        self.top = self.top.min(total.saturating_sub(height));
    }
}

fn reach<B: Buffer + ?Sized>(
    t: &mut Text<B>,
    motion: &Motion,
    from: Pos,
    to: Pos,
) -> Option<Range> {
    let (a, b) = (from.min(to), from.max(to));
    match motion.kind() {
        Reach::Lines => Some(Range {
            start: Pos::new(a.row, 0),
            end: Pos::new(b.row, t.cols - 1),
            kind: Visual::Lines,
        }),
        Reach::Inclusive => Some(Range {
            start: a,
            end: b,
            kind: Visual::Chars,
        }),
        Reach::Exclusive => {
            if a == b {
                return None;
            }
            let (a_line, _) = t.line_rows(a.row);
            let (b_line, _) = t.line_rows(b.row);
            let mut end = if matches!(motion, Motion::WordForward { .. }) && b_line > a_line {
                let (_, last) = t.line_rows(b_line - 1);
                t.last_text(last)
            } else {
                let spot = t.spot(b);
                match t.prev(spot)? {
                    Spot::End(y) => t.last_text(y),
                    s => t.pos(s),
                }
            };
            if end < a {
                end = a;
            }
            Some(Range {
                start: a,
                end,
                kind: Visual::Chars,
            })
        }
    }
}
