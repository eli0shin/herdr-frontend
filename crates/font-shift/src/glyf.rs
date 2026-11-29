//! TrueType outlines (`glyf`, `loca`) moved sideways by whole font units.

use skrifa::Tag;
use skrifa::raw::{FontRef, TableProvider};

use crate::Error;
use crate::sfnt::add_i16;

// Simple glyph point flags.
const ON_CURVE: u8 = 0x01;
const X_SHORT: u8 = 0x02;
const Y_SHORT: u8 = 0x04;
const REPEAT: u8 = 0x08;
const X_SAME: u8 = 0x10;
const Y_SAME: u8 = 0x20;
const OVERLAP: u8 = 0x40;

// Composite glyph component flags.
const ARG_WORDS: u16 = 0x0001;
const ARGS_ARE_XY: u16 = 0x0002;
const SCALE: u16 = 0x0008;
const MORE: u16 = 0x0020;
const XY_SCALE: u16 = 0x0040;
const TWO_BY_TWO: u16 = 0x0080;
const INSTRUCTIONS: u16 = 0x0100;

fn bad(what: &str) -> Error {
    Error::Read(format!("glyf: {what}"))
}

/// `glyf` with every glyph `dx` units to the right, and its `loca` with 32-bit offsets.
pub(crate) fn shift(font: &FontRef, dx: i32) -> Result<(Vec<u8>, Vec<u8>), Error> {
    let glyf = font
        .table_data(Tag::new(b"glyf"))
        .ok_or_else(|| bad("no table"))?;
    let glyf = glyf.as_bytes();
    let loca = font
        .table_data(Tag::new(b"loca"))
        .ok_or_else(|| bad("no loca"))?;
    let loca = loca.as_bytes();
    let long = font.head()?.index_to_loc_format() != 0;
    let glyphs = usize::from(font.maxp()?.num_glyphs());
    let offset = |i: usize| -> Result<usize, Error> {
        if long {
            let b = loca
                .get(4 * i..4 * i + 4)
                .ok_or_else(|| bad("short loca"))?;
            Ok(u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize)
        } else {
            let b = loca
                .get(2 * i..2 * i + 2)
                .ok_or_else(|| bad("short loca"))?;
            Ok(2 * usize::from(u16::from_be_bytes([b[0], b[1]])))
        }
    };
    let mut out = Vec::with_capacity(glyf.len() + glyphs * 8);
    let mut offsets = Vec::with_capacity(4 * (glyphs + 1));
    for gid in 0..glyphs {
        offsets.extend_from_slice(&(out.len() as u32).to_be_bytes());
        let (start, end) = (offset(gid)?, offset(gid + 1)?);
        if end <= start {
            continue;
        }
        let data = glyf
            .get(start..end)
            .ok_or_else(|| bad("glyph past the table"))?;
        out.extend_from_slice(&shift_glyph(data, dx)?);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    offsets.extend_from_slice(&(out.len() as u32).to_be_bytes());
    Ok((out, offsets))
}

/// One glyph's data, `dx` to the right.
pub(crate) fn shift_glyph(data: &[u8], dx: i32) -> Result<Vec<u8>, Error> {
    if data.len() < 10 {
        return Err(bad("glyph header too short"));
    }
    let contours = i16::from_be_bytes([data[0], data[1]]);
    let mut out = if contours >= 0 {
        simple(data, contours as usize, dx)?
    } else {
        composite(data, dx)?
    };
    add_i16(&mut out, 2, dx);
    add_i16(&mut out, 6, dx);
    Ok(out)
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let b = self
            .data
            .get(self.at..self.at + n)
            .ok_or_else(|| bad("glyph data too short"))?;
        self.at += n;
        Ok(b)
    }

    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, Error> {
        let b = self.bytes(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }

    fn i16(&mut self) -> Result<i16, Error> {
        Ok(self.u16()? as i16)
    }
}

/// A simple glyph decoded and written again, its first point (the rest are relative to it)
/// `dx` to the right.
fn simple(data: &[u8], contours: usize, dx: i32) -> Result<Vec<u8>, Error> {
    let mut r = Reader { data, at: 10 };
    let ends = r.bytes(2 * contours)?;
    let points = if contours == 0 {
        0
    } else {
        usize::from(u16::from_be_bytes([
            ends[2 * contours - 2],
            ends[2 * contours - 1],
        ])) + 1
    };
    let instructions = usize::from(r.u16()?);
    let program = r.bytes(instructions)?;
    let mut flags = Vec::with_capacity(points);
    while flags.len() < points {
        let f = r.u8()?;
        flags.push(f);
        if f & REPEAT != 0 {
            for _ in 0..r.u8()? {
                flags.push(f);
            }
        }
    }
    flags.truncate(points);
    let mut coords = |short: u8, same: u8| -> Result<Vec<i32>, Error> {
        let mut v = 0i32;
        let mut out = Vec::with_capacity(points);
        for &f in &flags {
            v += if f & short != 0 {
                let d = i32::from(r.u8()?);
                if f & same != 0 { d } else { -d }
            } else if f & same != 0 {
                0
            } else {
                i32::from(r.i16()?)
            };
            out.push(v);
        }
        Ok(out)
    };
    let xs = coords(X_SHORT, X_SAME)?;
    let ys = coords(Y_SHORT, Y_SAME)?;

    let mut out = data[..10].to_vec();
    out.extend_from_slice(ends);
    out.extend_from_slice(&(instructions as u16).to_be_bytes());
    out.extend_from_slice(program);
    let (mut new_flags, mut x_bytes, mut y_bytes) = (Vec::new(), Vec::new(), Vec::new());
    let (mut px, mut py) = (0i32, 0i32);
    for (i, &f) in flags.iter().enumerate() {
        let (x, y) = (xs[i] + dx, ys[i]);
        let mut flag = f & (ON_CURVE | OVERLAP);
        flag |= delta(x - px, X_SHORT, X_SAME, &mut x_bytes)?;
        flag |= delta(y - py, Y_SHORT, Y_SAME, &mut y_bytes)?;
        (px, py) = (x, y);
        new_flags.push(flag);
    }
    // Runs of the same flag, as REPEAT and a count.
    let mut i = 0;
    while i < new_flags.len() {
        let f = new_flags[i];
        let run = new_flags[i..]
            .iter()
            .take(256)
            .take_while(|&&g| g == f)
            .count();
        if run > 1 {
            out.extend_from_slice(&[f | REPEAT, (run - 1) as u8]);
        } else {
            out.push(f);
        }
        i += run;
    }
    out.extend_from_slice(&x_bytes);
    out.extend_from_slice(&y_bytes);
    Ok(out)
}

/// One coordinate delta in its shortest form: its flag bits, its bytes pushed to `out`.
fn delta(d: i32, short: u8, same: u8, out: &mut Vec<u8>) -> Result<u8, Error> {
    Ok(if d == 0 {
        same
    } else if d.abs() <= 255 {
        out.push(d.unsigned_abs() as u8);
        if d > 0 { short | same } else { short }
    } else {
        let d = i16::try_from(d).map_err(|_| bad("a coordinate out of range"))?;
        out.extend_from_slice(&d.to_be_bytes());
        0
    })
}

/// A composite glyph: each component moves with its own glyph, so only one whose transform
/// scales or skews x needs its offset corrected, to move by `dx` too.
fn composite(data: &[u8], dx: i32) -> Result<Vec<u8>, Error> {
    let mut r = Reader { data, at: 10 };
    let mut out = data[..10].to_vec();
    // Any component may say instructions follow the last one.
    let mut instructions = false;
    loop {
        let flags = r.u16()?;
        instructions |= flags & INSTRUCTIONS != 0;
        let glyph = r.u16()?;
        let (a, b) = if flags & ARG_WORDS != 0 {
            (i32::from(r.i16()?), i32::from(r.i16()?))
        } else if flags & ARGS_ARE_XY != 0 {
            (i32::from(r.u8()? as i8), i32::from(r.u8()? as i8))
        } else {
            (i32::from(r.u8()?), i32::from(r.u8()?))
        };
        let transform = if flags & SCALE != 0 {
            r.bytes(2)?
        } else if flags & XY_SCALE != 0 {
            r.bytes(4)?
        } else if flags & TWO_BY_TWO != 0 {
            r.bytes(8)?
        } else {
            &[]
        };
        let f2dot14 = |i: usize| {
            f64::from(i16::from_be_bytes([transform[2 * i], transform[2 * i + 1]])) / 16384.0
        };
        // The component's points p land at M·p + offset; moved by dx, at M·p + dx·(xx, yx) +
        // offset. The offset makes up the difference from (dx, 0).
        let (xx, yx) = match transform.len() {
            2 | 4 => (f2dot14(0), 0.0),
            8 => (f2dot14(0), f2dot14(1)),
            _ => (1.0, 0.0),
        };
        let (mut a, mut b) = (a, b);
        let mut flags = flags;
        if flags & ARGS_ARE_XY != 0 && (xx != 1.0 || yx != 0.0) {
            a += (f64::from(dx) * (1.0 - xx)).round() as i32;
            b -= (f64::from(dx) * yx).round() as i32;
            flags |= ARG_WORDS;
        }
        out.extend_from_slice(&flags.to_be_bytes());
        out.extend_from_slice(&glyph.to_be_bytes());
        if flags & ARG_WORDS != 0 {
            for v in [a, b] {
                let v = i16::try_from(v).map_err(|_| bad("a component offset out of range"))?;
                out.extend_from_slice(&v.to_be_bytes());
            }
        } else {
            out.extend_from_slice(&[a as u8, b as u8]);
        }
        out.extend_from_slice(transform);
        if flags & MORE == 0 {
            if instructions {
                let n = usize::from(r.u16()?);
                out.extend_from_slice(&(n as u16).to_be_bytes());
                out.extend_from_slice(r.bytes(n)?);
            }
            return Ok(out);
        }
    }
}
