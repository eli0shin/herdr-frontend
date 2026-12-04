mod cff;
mod glyf;
mod sfnt;

use skrifa::Tag;
use skrifa::raw::{FontRef, TableProvider};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Read(String),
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
        head[50..52].copy_from_slice(&1i16.to_be_bytes());
    }
    Ok(sfnt::write(font.table_directory().sfnt_version(), tables))
}

pub fn ghostty_dx(cell_width: f64, face_width: f64) -> f64 {
    let dx = (cell_width - face_width) / 2.0;
    if dx < 0.0 { dx - dx.trunc() } else { dx }
}

pub fn freetype_dx(cell_width: f64, face_width: f64) -> f64 {
    if face_width < cell_width {
        ((cell_width - face_width) / 2.0).round()
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests;
