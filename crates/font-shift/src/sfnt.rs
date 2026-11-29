//! The tables that record where outlines sit, moved with them, and the font file written again.

use skrifa::Tag;
use skrifa::raw::{FontRef, TableProvider};

use crate::Error;

fn too_short(table: &str) -> Error {
    Error::Read(format!("the {table} table is too short"))
}

/// Adds `by` to the big-endian `i16` at `at`.
pub(crate) fn add_i16(bytes: &mut [u8], at: usize, by: i32) {
    let v = i32::from(i16::from_be_bytes([bytes[at], bytes[at + 1]])) + by;
    let v = v.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
    bytes[at..at + 2].copy_from_slice(&v.to_be_bytes());
}

/// `head` with its bounding box `dx` to the right, and checkSumAdjustment cleared for the file to
/// set.
pub(crate) fn shift_head(bytes: &[u8], dx: i32) -> Result<Vec<u8>, Error> {
    if bytes.len() < 54 {
        return Err(too_short("head"));
    }
    let mut out = bytes.to_vec();
    out[8..12].fill(0);
    add_i16(&mut out, 36, dx);
    add_i16(&mut out, 40, dx);
    Ok(out)
}

/// `hhea` with its side bearing extremes and widest extent moved with the outlines.
pub(crate) fn shift_hhea(bytes: &[u8], dx: i32) -> Result<Vec<u8>, Error> {
    if bytes.len() < 36 {
        return Err(too_short("hhea"));
    }
    let mut out = bytes.to_vec();
    add_i16(&mut out, 12, dx);
    add_i16(&mut out, 14, -dx);
    add_i16(&mut out, 16, dx);
    Ok(out)
}

/// `hmtx` with every left side bearing `dx` more; the advances stay.
pub(crate) fn shift_hmtx(font: &FontRef, bytes: &[u8], dx: i32) -> Result<Vec<u8>, Error> {
    let metrics = usize::from(font.hhea()?.number_of_h_metrics());
    let glyphs = usize::from(font.maxp()?.num_glyphs());
    let mut out = bytes.to_vec();
    let bearings = (0..metrics)
        .map(|i| 4 * i + 2)
        .chain((0..glyphs.saturating_sub(metrics)).map(|i| 4 * metrics + 2 * i));
    for at in bearings {
        if at + 2 > out.len() {
            return Err(too_short("hmtx"));
        }
        add_i16(&mut out, at, dx);
    }
    Ok(out)
}

/// The sum of `data` as big-endian 32-bit words, zero-padded to a whole word.
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, word| {
        let mut w = [0u8; 4];
        w[..word.len()].copy_from_slice(word);
        sum.wrapping_add(u32::from_be_bytes(w))
    })
}

/// An sfnt file of `tables`: the table directory sorted by tag, each table on a 4-byte boundary,
/// with its checksum, and `head`'s checkSumAdjustment for the whole file.
pub(crate) fn write(sfnt_version: u32, mut tables: Vec<(Tag, Vec<u8>)>) -> Vec<u8> {
    tables.sort_by_key(|(tag, _)| *tag);
    let n = tables.len() as u16;
    let entry_selector = (u16::BITS - 1).saturating_sub(n.leading_zeros()) as u16;
    let search_range = (1u16 << entry_selector) * 16;
    let mut out = Vec::new();
    out.extend_from_slice(&sfnt_version.to_be_bytes());
    for v in [n, search_range, entry_selector, n * 16 - search_range] {
        out.extend_from_slice(&v.to_be_bytes());
    }
    let mut offset = 12 + 16 * u32::from(n);
    let mut head_at = None;
    let mut data = Vec::new();
    for (tag, bytes) in &tables {
        out.extend_from_slice(&tag.to_be_bytes());
        out.extend_from_slice(&checksum(bytes).to_be_bytes());
        out.extend_from_slice(&offset.to_be_bytes());
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        if tag == &Tag::new(b"head") {
            head_at = Some(offset as usize);
        }
        data.extend_from_slice(bytes);
        let padded = bytes.len().next_multiple_of(4);
        data.resize(data.len() + padded - bytes.len(), 0);
        offset += padded as u32;
    }
    out.extend_from_slice(&data);
    if let Some(at) = head_at {
        let adjustment = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[at + 8..at + 12].copy_from_slice(&adjustment.to_be_bytes());
    }
    out
}
