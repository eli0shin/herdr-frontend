use crate::buffer::{Buffer, Pos, Spot, Text, class};
use crate::command::Object;
use crate::motion::pair;

pub(crate) fn find<B: Buffer + ?Sized>(
    t: &mut Text<B>,
    c: Pos,
    object: Object,
    inner: bool,
    count: usize,
) -> Option<(Pos, Pos)> {
    let count = count.max(1);
    match object {
        Object::Word { big } => word(t, c, big, inner, count),
        Object::Paragraph => paragraph(t, c, inner, count),
        Object::Quote(q) => quote(t, c, q, inner),
        Object::Bracket(open) => bracket(t, c, open, inner, count),
    }
}

fn word<B: Buffer + ?Sized>(
    t: &mut Text<B>,
    c: Pos,
    big: bool,
    inner: bool,
    count: usize,
) -> Option<(Pos, Pos)> {
    let line = t.line(c.row);
    let at = line.iter().position(|(p, _)| *p == c)?;
    let cls = |i: usize| class(line[i].1, big);
    let run_end = |i: usize| {
        let mut j = i;
        while j + 1 < line.len() && cls(j + 1) == cls(i) {
            j += 1;
        }
        j
    };
    let mut start = at;
    while start > 0 && cls(start - 1) == cls(at) {
        start -= 1;
    }
    let mut end = run_end(at);
    if inner {
        for _ in 1..count {
            if end + 1 >= line.len() {
                break;
            }
            end = run_end(end + 1);
        }
        return Some((line[start].0, line[end].0));
    }
    let on_blank = cls(at) == 0;
    for i in 0..count {
        if i > 0 && end + 1 >= line.len() {
            break;
        }
        if i > 0 {
            end = run_end(end + 1);
        }
        if end + 1 < line.len() {
            let next = run_end(end + 1);
            if on_blank || cls(end + 1) == 0 {
                end = next;
            } else if i == 0 && !on_blank {
                while start > 0 && cls(start - 1) == 0 {
                    start -= 1;
                }
            }
        } else if i == 0 && !on_blank {
            while start > 0 && cls(start - 1) == 0 {
                start -= 1;
            }
        }
    }
    Some((line[start].0, line[end].0))
}

fn paragraph<B: Buffer + ?Sized>(
    t: &mut Text<B>,
    c: Pos,
    inner: bool,
    count: usize,
) -> Option<(Pos, Pos)> {
    let last = t.last_row();
    let (mut start, mut end) = t.line_rows(c.row);
    let empty = t.line_empty(start);
    let grow_down = |t: &mut Text<B>, mut end: usize, kind: bool| {
        while end < last && t.line_empty(end + 1) == kind {
            end = t.line_rows(end + 1).1;
        }
        end
    };
    while start > 0 && t.line_empty(start - 1) == empty {
        start = t.line_rows(start - 1).0;
    }
    end = grow_down(t, end, empty);
    let mut kind = empty;
    let runs = if inner { count } else { count * 2 };
    let mut taken = 1;
    while taken < runs && end < last {
        kind = !kind;
        let next = t.line_rows(end + 1).1;
        end = grow_down(t, next, kind);
        taken += 1;
    }
    if !inner && taken < runs && !empty {
        while start > 0 && t.line_empty(start - 1) {
            start = t.line_rows(start - 1).0;
        }
    }
    Some((Pos::new(start, 0), Pos::new(end, t.cols - 1)))
}

fn quote<B: Buffer + ?Sized>(t: &mut Text<B>, c: Pos, q: char, inner: bool) -> Option<(Pos, Pos)> {
    let line = t.line(c.row);
    let at = line.partition_point(|(p, _)| *p < c);
    let quotes: Vec<usize> = (0..line.len())
        .filter(|&i| line[i].1 == q && (i == 0 || line[i - 1].1 != '\\'))
        .collect();
    let before = quotes.iter().filter(|&&i| i < at).count();
    let on = quotes.contains(&at);
    let (open, close) = if before % 2 == 1 {
        (quotes[before - 1], *quotes.get(before)?)
    } else if on {
        (at, *quotes.get(before + 1)?)
    } else {
        let first = *quotes.get(before)?;
        (first, *quotes.get(before + 1)?)
    };
    if inner {
        if close == open + 1 {
            return None;
        }
        return Some((line[open + 1].0, line[close - 1].0));
    }
    let blank = |i: usize| class(line[i].1, false) == 0;
    let mut end = close;
    while end + 1 < line.len() && blank(end + 1) {
        end += 1;
    }
    let mut start = open;
    if end == close {
        while start > 0 && blank(start - 1) {
            start -= 1;
        }
    }
    Some((line[start].0, line[end].0))
}

fn bracket<B: Buffer + ?Sized>(
    t: &mut Text<B>,
    c: Pos,
    open: char,
    inner: bool,
    count: usize,
) -> Option<(Pos, Pos)> {
    let close = match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        _ => return None,
    };
    let start = t.spot(c);
    let here = t.char_at(start);
    let mut from = if here == open {
        start
    } else {
        pair(t, start, open, close, false)?
    };
    for _ in 1..count {
        from = pair(t, from, open, close, false)?;
    }
    let to = pair(t, from, open, close, true)?;
    if !inner {
        return Some((t.pos(from), t.pos(to)));
    }
    let mut first = t.next(from)?;
    if matches!(first, Spot::End(_)) {
        first = t.next(first)?;
    }
    let mut last = t.prev(to)?;
    if matches!(last, Spot::End(_)) && last != first {
        last = t.prev(last)?;
    }
    if first == to {
        return None;
    }
    Some((t.pos(first), t.pos(last)))
}
