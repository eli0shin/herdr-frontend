//! CFF outlines moved sideways: each charstring evaluated and written again.
//!
//! The table is written anew: the same name, Top DICT (but for the offsets it holds, `FontBBox`
//! moved, and the `UniqueID`, `XUID` and `Encoding` an OpenType font doesn't use), strings and
//! charset; no global subroutines; a CharStrings INDEX of the evaluated charstrings; and the
//! Private DICT without its local subroutines and with both widths 0, each charstring carrying
//! its own advance.

use skrifa::raw::ps::cff::CffFontRef;
use skrifa::raw::ps::cs::CommandSink;
use skrifa::raw::tables::cff::Cff;
use skrifa::raw::types::{Fixed, GlyphId};
use skrifa::raw::{FontData, FontRead};

use crate::Error;

fn bad(what: &str) -> Error {
    Error::Read(format!("CFF: {what}"))
}

// DICT operators (two-byte ones as 1200 + the second byte).
const FONT_BBOX: u16 = 5;
const UNIQUE_ID: u16 = 13;
const XUID: u16 = 14;
const CHARSET: u16 = 15;
const ENCODING: u16 = 16;
const CHAR_STRINGS: u16 = 17;
const PRIVATE: u16 = 18;
const SUBRS: u16 = 19;
const DEFAULT_WIDTH: u16 = 20;
const NOMINAL_WIDTH: u16 = 21;
const ROS: u16 = 1230;

// Charstring operators.
const HSTEM: u8 = 1;
const VSTEM: u8 = 3;
const RLINETO: u8 = 5;
const RRCURVETO: u8 = 8;
const ENDCHAR: u8 = 14;
const HSTEMHM: u8 = 18;
const HINTMASK: u8 = 19;
const CNTRMASK: u8 = 20;
const RMOVETO: u8 = 21;
const VSTEMHM: u8 = 23;

/// The `CFF ` table `data` of a font of `upem` units an em, every outline `dx` units right.
pub(crate) fn shift(data: &[u8], upem: i32, dx: i32) -> Result<Vec<u8>, Error> {
    let cff = Cff::read(FontData::new(data))?;
    if cff.top_dicts().count() != 1 {
        return Err(Error::Unsupported("a CFF font set of more than one font"));
    }
    let top = dict(cff.top_dicts().get(0)?)?;
    if top.iter().any(|(op, _)| *op == ROS) {
        return Err(Error::Unsupported("CID-keyed CFF"));
    }
    let operand = |op: u16| top.iter().find(|(o, _)| *o == op).map(|(_, v)| numbers(v));
    let (private_size, private_at) = match operand(PRIVATE).transpose()?.as_deref() {
        Some([size, at]) => (*size as usize, *at as usize),
        _ => return Err(bad("no Private DICT")),
    };
    let charset_at = operand(CHARSET)
        .transpose()?
        .and_then(|v| v.first().copied());

    let font = CffFontRef::new_cff(data, 0, Some(upem))?;
    let subfont = font.subfont(0, &[])?;
    let shift = Fixed::from_i32(dx);
    let mut charstrings = Vec::with_capacity(font.num_glyphs() as usize);
    for gid in 0..font.num_glyphs() {
        let mut recorded = Recorder::default();
        let width = font.evaluate_charstring(&subfont, GlyphId::new(gid), &[], &mut recorded)?;
        charstrings.push(recorded.encode(width.unwrap_or(Fixed::ZERO), shift));
    }

    // The charset: a predefined one (0 to 2) by its number, else every glyph's string id.
    let charset = match charset_at {
        Some(at) if at > 2.0 => {
            let set = font.charset().ok_or_else(|| bad("no charset"))?;
            let mut out = vec![0u8];
            for gid in 1..font.num_glyphs() {
                let sid = set.string_id(GlyphId::new(gid))?;
                out.extend_from_slice(&sid.to_u16().to_be_bytes());
            }
            Some(out)
        }
        _ => None,
    };

    let private_data = data
        .get(private_at..private_at + private_size)
        .ok_or_else(|| bad("Private DICT past the table"))?;
    let mut private = Vec::new();
    for (op, operands) in dict(private_data)? {
        if !matches!(op, SUBRS | DEFAULT_WIDTH | NOMINAL_WIDTH) {
            private.extend_from_slice(operands);
            push_op(&mut private, op);
        }
    }

    let names = index(&items(&cff.names())?);
    let strings = index(&items(&cff.strings())?);
    let global_subrs = index(&[]);
    let charstrings = index(&charstrings);
    // The Top DICT with its offsets as 5-byte integers, so its size is known before them.
    let top_dict = |charset_off: i32, charstrings_off: i32, private_off: i32| {
        let mut out = Vec::new();
        for (op, operands) in &top {
            match *op {
                CHARSET | ENCODING | CHAR_STRINGS | PRIVATE | UNIQUE_ID | XUID => {}
                FONT_BBOX => {
                    let b = numbers(operands).unwrap_or_default();
                    if let [x0, y0, x1, y1] = b[..] {
                        for v in [x0 as i32 + dx, y0 as i32, x1 as i32 + dx, y1 as i32] {
                            push_int(&mut out, v);
                        }
                        push_op(&mut out, FONT_BBOX);
                    }
                }
                op => {
                    out.extend_from_slice(operands);
                    push_op(&mut out, op);
                }
            }
        }
        match (&charset, charset_at) {
            (Some(_), _) => {
                push_int(&mut out, charset_off);
                push_op(&mut out, CHARSET);
            }
            (None, Some(predefined)) if predefined > 0.0 => {
                push_int(&mut out, predefined as i32);
                push_op(&mut out, CHARSET);
            }
            _ => {}
        }
        push_int(&mut out, charstrings_off);
        push_op(&mut out, CHAR_STRINGS);
        push_int(&mut out, private.len() as i32);
        push_int(&mut out, private_off);
        push_op(&mut out, PRIVATE);
        out
    };
    let top_len = index(&[top_dict(0, 0, 0)]).len();
    let charset_off = 4 + names.len() + top_len + strings.len() + global_subrs.len();
    let charstrings_off = charset_off + charset.as_ref().map_or(0, Vec::len);
    let private_off = charstrings_off + charstrings.len();
    let top_index = index(&[top_dict(
        charset_off as i32,
        charstrings_off as i32,
        private_off as i32,
    )]);
    debug_assert_eq!(top_index.len(), top_len);

    // Header: version 1.0, a 4-byte header, 4-byte offsets.
    let mut out = vec![1, 0, 4, 4];
    out.extend_from_slice(&names);
    out.extend_from_slice(&top_index);
    out.extend_from_slice(&strings);
    out.extend_from_slice(&global_subrs);
    out.extend_from_slice(charset.as_deref().unwrap_or_default());
    out.extend_from_slice(&charstrings);
    out.extend_from_slice(&private);
    Ok(out)
}

fn items(index: &skrifa::raw::ps::cff::index::Index1) -> Result<Vec<Vec<u8>>, Error> {
    (0..usize::from(index.count()))
        .map(|i| Ok(index.get(i)?.to_vec()))
        .collect()
}

/// A CFF INDEX of `items`.
fn index(items: &[Vec<u8>]) -> Vec<u8> {
    let mut out = (items.len() as u16).to_be_bytes().to_vec();
    if items.is_empty() {
        return out;
    }
    let last = 1 + items.iter().map(Vec::len).sum::<usize>();
    let size = match last {
        0..=0xff => 1,
        0x100..=0xffff => 2,
        0x1_0000..=0xff_ffff => 3,
        _ => 4,
    };
    out.push(size as u8);
    let mut at = 1usize;
    for offset in std::iter::once(1).chain(items.iter().map(|item| {
        at += item.len();
        at
    })) {
        out.extend_from_slice(&(offset as u32).to_be_bytes()[4 - size..]);
    }
    for item in items {
        out.extend_from_slice(item);
    }
    out
}

/// A DICT's entries: each operator and the raw bytes of its operands.
fn dict(data: &[u8]) -> Result<Vec<(u16, &[u8])>, Error> {
    let mut out = Vec::new();
    let (mut i, mut start) = (0, 0);
    while i < data.len() {
        match data[i] {
            12 => {
                let op = 1200 + u16::from(*data.get(i + 1).ok_or_else(|| bad("cut-off DICT"))?);
                out.push((op, &data[start..i]));
                i += 2;
                start = i;
            }
            b @ 0..=21 => {
                out.push((u16::from(b), &data[start..i]));
                i += 1;
                start = i;
            }
            28 => i += 3,
            29 => i += 5,
            30 => {
                i += 1;
                loop {
                    let b = *data.get(i).ok_or_else(|| bad("cut-off real"))?;
                    i += 1;
                    if b & 0x0f == 0x0f || b >> 4 == 0x0f {
                        break;
                    }
                }
            }
            32..=246 => i += 1,
            247..=254 => i += 2,
            _ => return Err(bad("a reserved DICT byte")),
        }
    }
    if i != data.len() {
        return Err(bad("cut-off DICT"));
    }
    Ok(out)
}

/// The numbers in a DICT entry's operand bytes.
fn numbers(data: &[u8]) -> Result<Vec<f64>, Error> {
    let mut out = Vec::new();
    let mut i = 0;
    let byte = |i: usize| data.get(i).copied().ok_or_else(|| bad("cut-off number"));
    while i < data.len() {
        let b0 = data[i];
        let (v, n) = match b0 {
            28 => (
                f64::from(i16::from_be_bytes([byte(i + 1)?, byte(i + 2)?])),
                3,
            ),
            29 => (
                f64::from(i32::from_be_bytes([
                    byte(i + 1)?,
                    byte(i + 2)?,
                    byte(i + 3)?,
                    byte(i + 4)?,
                ])),
                5,
            ),
            30 => {
                let mut text = String::new();
                let mut j = i + 1;
                'real: loop {
                    let b = byte(j)?;
                    j += 1;
                    for nibble in [b >> 4, b & 0x0f] {
                        match nibble {
                            0..=9 => text.push(char::from(b'0' + nibble)),
                            0xa => text.push('.'),
                            0xb => text.push('E'),
                            0xc => text.push_str("E-"),
                            0xe => text.push('-'),
                            0xf => break 'real,
                            _ => return Err(bad("a reserved real nibble")),
                        }
                    }
                }
                (text.parse().map_err(|_| bad("an unreadable real"))?, j - i)
            }
            32..=246 => (f64::from(i32::from(b0) - 139), 1),
            247..=250 => (
                (f64::from(b0 - 247) * 256.0) + f64::from(byte(i + 1)?) + 108.0,
                2,
            ),
            251..=254 => (
                -(f64::from(b0 - 251) * 256.0) - f64::from(byte(i + 1)?) - 108.0,
                2,
            ),
            _ => return Err(bad("not a DICT number")),
        };
        out.push(v);
        i += n;
    }
    Ok(out)
}

fn push_int(out: &mut Vec<u8>, v: i32) {
    out.push(29);
    out.extend_from_slice(&v.to_be_bytes());
}

fn push_op(out: &mut Vec<u8>, op: u16) {
    if op >= 1200 {
        out.extend_from_slice(&[12, (op - 1200) as u8]);
    } else {
        out.push(op as u8);
    }
}

/// What a charstring drew, in order, in font units.
#[derive(Default)]
pub(crate) struct Recorder {
    ops: Vec<Op>,
}

enum Op {
    HStem(Fixed, Fixed),
    VStem(Fixed, Fixed),
    HintMask(Vec<u8>),
    CounterMask(Vec<u8>),
    Move(Fixed, Fixed),
    Line(Fixed, Fixed),
    Curve([Fixed; 6]),
}

impl CommandSink for Recorder {
    fn move_to(&mut self, x: Fixed, y: Fixed) {
        self.ops.push(Op::Move(x, y));
    }
    fn line_to(&mut self, x: Fixed, y: Fixed) {
        self.ops.push(Op::Line(x, y));
    }
    fn curve_to(&mut self, cx0: Fixed, cy0: Fixed, cx1: Fixed, cy1: Fixed, x: Fixed, y: Fixed) {
        self.ops.push(Op::Curve([cx0, cy0, cx1, cy1, x, y]));
    }
    // A charstring's subpaths close by themselves.
    fn close(&mut self) {}
    fn hstem(&mut self, y: Fixed, end: Fixed) {
        self.ops.push(Op::HStem(y, end));
    }
    fn vstem(&mut self, x: Fixed, end: Fixed) {
        self.ops.push(Op::VStem(x, end));
    }
    fn hint_mask(&mut self, mask: &[u8]) {
        self.ops.push(Op::HintMask(mask.to_vec()));
    }
    fn counter_mask(&mut self, mask: &[u8]) {
        self.ops.push(Op::CounterMask(mask.to_vec()));
    }
}

#[cfg(test)]
impl Recorder {
    /// The hints recorded, in order, the vertical stems `dx` to the right.
    pub(crate) fn hints(&self, dx: Fixed) -> Vec<String> {
        self.ops
            .iter()
            .filter_map(|op| match op {
                Op::HStem(a, b) => Some(format!("h {a} {b}")),
                Op::VStem(a, b) => Some(format!("v {} {}", *a + dx, *b + dx)),
                Op::HintMask(m) => Some(format!("mask {m:?}")),
                Op::CounterMask(m) => Some(format!("counter {m:?}")),
                _ => None,
            })
            .collect()
    }
}

/// Stem hints a stem operator holds at most: 48 operands, less the width.
const STEMS_AN_OP: usize = 23;

impl Recorder {
    /// The charstring of what was recorded, its advance `width` (the Private DICT's nominal
    /// width is 0), every point and vertical stem `dx` to the right.
    fn encode(&self, width: Fixed, dx: Fixed) -> Vec<u8> {
        let mut out = Vec::new();
        let mut width = (width != Fixed::ZERO).then_some(width);
        let mut first = |out: &mut Vec<u8>| {
            if let Some(w) = width.take() {
                push_number(out, w);
            }
        };
        // The stems lead, all of them before any mask or path. A glyph whose evaluation gives
        // them anywhere else keeps its outline and drops its hints.
        let lead = self
            .ops
            .iter()
            .take_while(|op| matches!(op, Op::HStem(..) | Op::VStem(..)))
            .count();
        let hinted = !self.ops[lead..]
            .iter()
            .any(|op| matches!(op, Op::HStem(..) | Op::VStem(..)));
        if hinted {
            let masks = self.ops[lead..]
                .iter()
                .any(|op| matches!(op, Op::HintMask(_) | Op::CounterMask(_)));
            let stems = |horizontal: bool| -> Vec<(Fixed, Fixed)> {
                self.ops[..lead]
                    .iter()
                    .filter_map(|op| match *op {
                        Op::HStem(a, b) if horizontal => Some((a, b)),
                        Op::VStem(a, b) if !horizontal => Some((a + dx, b + dx)),
                        _ => None,
                    })
                    .collect()
            };
            for (horizontal, op) in [
                (true, if masks { HSTEMHM } else { HSTEM }),
                (false, if masks { VSTEMHM } else { VSTEM }),
            ] {
                // Each operator's first edge counts from 0, the rest from the edge before.
                for chunk in stems(horizontal).chunks(STEMS_AN_OP - 1) {
                    first(&mut out);
                    let mut at = Fixed::ZERO;
                    for &(a, b) in chunk {
                        push_number(&mut out, a - at);
                        push_number(&mut out, b - a);
                        at = b;
                    }
                    out.push(op);
                }
            }
        }
        let (mut x, mut y) = (Fixed::ZERO, Fixed::ZERO);
        let mut to = |out: &mut Vec<u8>, px: Fixed, py: Fixed| {
            push_number(out, px + dx - x);
            push_number(out, py - y);
            (x, y) = (px + dx, py);
        };
        for op in &self.ops[lead..] {
            match op {
                Op::HintMask(mask) | Op::CounterMask(mask) if hinted => {
                    out.push(if matches!(op, Op::HintMask(_)) {
                        HINTMASK
                    } else {
                        CNTRMASK
                    });
                    out.extend_from_slice(mask);
                }
                Op::Move(px, py) => {
                    first(&mut out);
                    to(&mut out, *px, *py);
                    out.push(RMOVETO);
                }
                Op::Line(px, py) => {
                    to(&mut out, *px, *py);
                    out.push(RLINETO);
                }
                Op::Curve(c) => {
                    for pair in c.chunks(2) {
                        to(&mut out, pair[0], pair[1]);
                    }
                    out.push(RRCURVETO);
                }
                _ => {}
            }
        }
        first(&mut out);
        out.push(ENDCHAR);
        out
    }
}

/// A charstring operand: the shortest integer form, or 16.16 fixed for a fraction.
fn push_number(out: &mut Vec<u8>, v: Fixed) {
    let bits = v.to_bits();
    if bits & 0xffff != 0 {
        out.push(255);
        out.extend_from_slice(&bits.to_be_bytes());
        return;
    }
    let v = bits >> 16;
    match v {
        -107..=107 => out.push((v + 139) as u8),
        108..=1131 => {
            let v = v - 108;
            out.extend_from_slice(&[(v >> 8) as u8 + 247, v as u8]);
        }
        -1131..=-108 => {
            let v = -v - 108;
            out.extend_from_slice(&[(v >> 8) as u8 + 251, v as u8]);
        }
        _ => {
            out.push(28);
            out.extend_from_slice(&(v as i16).to_be_bytes());
        }
    }
}
