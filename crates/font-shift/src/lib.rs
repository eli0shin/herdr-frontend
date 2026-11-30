//! A font with every glyph's outline moved sideways by the same amount, its advances and
//! everything else left as they are.
//!
//! Ghostty draws each glyph `(cell − face width) / 2` right of its cell's left edge, a fraction of
//! a pixel. Rune draws a terminal row's glyphs on whole-pixel pens and has no offset to add, so
//! herdr-frontend draws the line from a copy of the face whose outlines already carry that offset
//! (`docs/research/native-panes.md` "Cheaper routes"). Rune rasterizes the outline where it is,
//! so the ink lands where Ghostty's does.
//!
//! The outlines move by `dx` rounded to whole font units. Rune reads outlines through skrifa,
//! which, as FreeType does, drops the fractions of a CFF point, so a fraction would be lost; the
//! rounding costs at most half a unit, 0.02 px for a 40 px em.
//!
//! - **CFF** (`.otf`): every glyph's charstring is evaluated (subroutines, flex and `seac`
//!   resolved) and written again with its points and vertical stem hints moved, its horizontal
//!   hints and hint masks kept.
//! - **TrueType** (`glyf`): every simple glyph's points move; composite glyphs move with their
//!   components, scaled ones corrected so they move by the same amount. Instructions and `gvar`
//!   deltas stay valid: every point moves alike.
//!
//! `head`'s and each glyph's bounding box and `hmtx`'s left side bearings move with the outlines.
//! A `DSIG` no longer matches and is dropped. CFF2 and CID-keyed CFF aren't handled.

mod cff;
mod glyf;
mod sfnt;

use skrifa::Tag;
use skrifa::raw::{FontRef, TableProvider};

/// Why a face couldn't be shifted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The data isn't a font, or a table it needs is unreadable.
    Read(String),
    /// A font this doesn't rewrite: CFF2, CID-keyed CFF, or no outlines it knows.
    Unsupported(&'static str),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Read(why) => write!(f, "can't read the font: {why}"),
            Error::Unsupported(what) => write!(f, "{what} isn't supported"),
        }
    }
}

impl std::error::Error for Error {}

impl From<skrifa::raw::ReadError> for Error {
    fn from(e: skrifa::raw::ReadError) -> Error {
        Error::Read(e.to_string())
    }
}

impl From<skrifa::raw::ps::error::Error> for Error {
    fn from(e: skrifa::raw::ps::error::Error) -> Error {
        Error::Read(e.to_string())
    }
}

/// Face `index` of `data` (a collection holds several) as a font file of its own, every glyph's
/// outline `dx` font units to the right (left when negative), rounded to whole units.
pub fn shift(data: &[u8], index: u32, dx: f64) -> Result<Vec<u8>, Error> {
    let font = FontRef::from_index(data, index)?;
    let whole = dx.round() as i32;
    let mut tables = Vec::new();
    let mut outlines = false;
    let mut long_loca = false;
    for record in font.table_directory().table_records() {
        let tag = record.tag();
        let bytes = font
            .table_data(tag)
            .ok_or_else(|| Error::Read(format!("no {tag} table data")))?
            .as_bytes();
        let rewritten = match &tag.to_be_bytes() {
            b"DSIG" => continue,
            b"CFF2" => return Err(Error::Unsupported("CFF2")),
            b"CFF " => {
                outlines = true;
                cff::shift(bytes, i32::from(font.head()?.units_per_em()), whole)?
            }
            b"glyf" => {
                outlines = true;
                let (glyf, loca) = glyf::shift(&font, whole)?;
                tables.push((Tag::new(b"loca"), loca));
                long_loca = true;
                glyf
            }
            b"loca" => continue,
            b"head" => sfnt::shift_head(bytes, whole)?,
            b"hhea" => sfnt::shift_hhea(bytes, whole)?,
            b"hmtx" => sfnt::shift_hmtx(&font, bytes, whole)?,
            _ => bytes.to_vec(),
        };
        tables.push((tag, rewritten));
    }
    if !outlines {
        return Err(Error::Unsupported("a font without CFF or glyf outlines"));
    }
    if long_loca && let Some((_, head)) = tables.iter_mut().find(|(t, _)| *t == Tag::new(b"head")) {
        // indexToLocFormat: the rewritten `loca` has 32-bit offsets.
        head[50..52].copy_from_slice(&1i16.to_be_bytes());
    }
    Ok(sfnt::write(font.table_directory().sfnt_version(), tables))
}

/// The shift Ghostty gives every glyph, in device pixels, for a cell `cell_width` pixels wide
/// and a face `face_width` pixels wide: `(cell − face) / 2`, less any whole pixels when it's
/// negative (`renderGlyph` in `ghostty:src/font/face/coretext.zig`).
pub fn ghostty_dx(cell_width: f64, face_width: f64) -> f64 {
    let dx = (cell_width - face_width) / 2.0;
    if dx < 0.0 { dx - dx.trunc() } else { dx }
}

/// The shift Ghostty's FreeType face gives every glyph, as on Linux: half the room a face narrower
/// than its cell leaves, rounded to a whole pixel so the hinted outlines stay on the grid, and
/// nothing for a face as wide as the cell or wider (`renderGlyph` in
/// `ghostty:src/font/face/freetype.zig`). FreeType's `face_width` is its hinted advance, a whole
/// number of pixels.
pub fn freetype_dx(cell_width: f64, face_width: f64) -> f64 {
    if face_width < cell_width {
        ((cell_width - face_width) / 2.0).round()
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests;
