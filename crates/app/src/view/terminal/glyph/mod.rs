pub mod constraint;
#[cfg(target_vendor = "apple")]
mod coretext;
#[cfg(target_os = "linux")]
mod coverage;
#[cfg(target_vendor = "apple")]
pub mod discovery;
#[cfg(target_os = "linux")]
mod freetype;
mod tables;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rune::Pixels;
use terminal::Rgb;

use super::font::Face;

#[cfg(target_os = "linux")]
pub const NOTO_EMOJI: &[u8] =
    include_bytes!("../../../../../../assets/fonts/NotoEmoji-Regular.ttf");

pub const SYMBOLS_NERD_FONT: &[u8] =
    include_bytes!("../../../../../../assets/fonts/SymbolsNerdFont-Regular.ttf");

pub struct GlyphImage {
    pub x: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub color: bool,
    data: Vec<u8>,
    tinted: RefCell<HashMap<(Rgb, u8), Pixels>>,
}

impl GlyphImage {
    pub fn pixels(&self, ink: Rgb, alpha: f32) -> Pixels {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        let key = if self.color {
            (Rgb::default(), a)
        } else {
            (ink, a)
        };
        if let Some(p) = self.tinted.borrow().get(&key) {
            return p.clone();
        }
        let scale = |v: u8| ((u16::from(v) * u16::from(a) + 127) / 255) as u8;
        let rgba: Vec<u8> = if self.color {
            self.data
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], scale(p[3])])
                .collect()
        } else {
            self.data
                .iter()
                .flat_map(|&m| [ink.r, ink.g, ink.b, scale(m)])
                .collect()
        };
        let pixels = Pixels::new();
        pixels.set(self.width, self.height, rgba);
        self.tinted.borrow_mut().insert(key, pixels.clone());
        pixels
    }
}

#[derive(Clone)]
pub struct AtlasCell {
    pub col: u16,
    pub glyph: Rc<GlyphImage>,
    pub pixels: Pixels,
}

impl std::fmt::Debug for AtlasCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AtlasCell")
            .field("col", &self.col)
            .field("x", &self.glyph.x)
            .field("top", &self.glyph.top)
            .field("size", &(self.glyph.width, self.glyph.height))
            .field("color", &self.glyph.color)
            .finish()
    }
}

impl PartialEq for AtlasCell {
    fn eq(&self, other: &AtlasCell) -> bool {
        self.col == other.col
            && Rc::ptr_eq(&self.glyph, &other.glyph)
            && self.pixels.signature() == other.pixels.signature()
    }
}

impl AtlasCell {
    pub fn view(&self, row: u16, face: &Face) -> rune::El {
        let m = &face.metrics;
        let s = face.scale;
        let x = (i32::from(self.col) * m.cell_width as i32 + self.glyph.x) as f32 / s;
        let y = (i32::from(row) * m.cell_height as i32 + self.glyph.top) as f32 / s;
        rune::el()
            .absolute(x, y)
            .size(self.glyph.width as f32 / s, self.glyph.height as f32 / s)
            .pixels(&self.pixels)
            .a11y_hidden()
            .inert()
    }
}

type Key = (super::font::FaceKey, String, bool, u32);

thread_local! {
    static GLYPHS: RefCell<HashMap<Key, Option<Rc<GlyphImage>>>> = RefCell::new(HashMap::new());
}

pub fn render(
    face: &Face,
    text: &str,
    wide: bool,
    constraint_width: u32,
) -> Option<Rc<GlyphImage>> {
    let key = (face.key(), text.to_owned(), wide, constraint_width);
    if let Some(hit) = GLYPHS.with(|g| g.borrow().get(&key).cloned()) {
        return hit;
    }
    let made = rasterize(face, text, constraint_width).map(Rc::new);
    GLYPHS.with(|g| g.borrow_mut().insert(key, made.clone()));
    made
}

#[cfg(target_vendor = "apple")]
fn rasterize(face: &Face, text: &str, constraint_width: u32) -> Option<GlyphImage> {
    let (c, presentation) = single(text)?;
    let r = coretext::render(face, c, presentation, constraint_width)?;
    Some(GlyphImage {
        x: r.x,
        top: r.top,
        width: r.width,
        height: r.height,
        color: r.color,
        data: r.data,
        tinted: RefCell::new(HashMap::new()),
    })
}

#[cfg(target_os = "linux")]
fn rasterize(face: &Face, text: &str, constraint_width: u32) -> Option<GlyphImage> {
    let (c, presentation) = single(text)?;
    let r = freetype::render(face, c, presentation, constraint_width)?;
    Some(GlyphImage {
        x: r.x,
        top: r.top,
        width: r.width,
        height: r.height,
        color: r.color,
        data: r.data,
        tinted: RefCell::new(HashMap::new()),
    })
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
fn rasterize(_: &Face, _: &str, _: u32) -> Option<GlyphImage> {
    None
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn ghostty_straight(v: u8, a: u8) -> u8 {
    if a == 0 {
        return 0;
    }
    let decode = |v: f64| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let encode = |v: f64| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            v.powf(1.0 / 2.4) * 1.055 - 0.055
        }
    };
    let linear = decode(f64::from(v) / 255.0) / (f64::from(a) / 255.0);
    (encode(linear.min(1.0)) * 255.0).round() as u8
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Default,
    Text,
    Emoji,
}

pub fn is_emoji_presentation(c: char) -> bool {
    let cp = c as u32;
    let at = tables::EMOJI_PRESENTATION.partition_point(|&(_, hi)| hi < cp);
    tables::EMOJI_PRESENTATION
        .get(at)
        .is_some_and(|&(lo, _)| lo <= cp)
}

#[cfg(any(target_vendor = "apple", target_os = "linux", test))]
fn single(text: &str) -> Option<(char, Presentation)> {
    let mut chars = text.chars();
    let c = chars.next()?;
    let presentation = match (chars.next(), chars.next()) {
        (None, _) => Presentation::Default,
        (Some('\u{FE0E}'), None) => Presentation::Text,
        (Some('\u{FE0F}'), None) => Presentation::Emoji,
        _ => return None,
    };
    Some((c, presentation))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variation_selector_sets_the_presentation_and_other_clusters_are_left_to_rune() {
        assert_eq!(single("a"), Some(('a', Presentation::Default)));
        assert_eq!(single("☺\u{FE0F}"), Some(('☺', Presentation::Emoji)));
        assert_eq!(single("☺\u{FE0E}"), Some(('☺', Presentation::Text)));
        assert_eq!(single("e\u{301}"), None);
        assert_eq!(single("👍🏽"), None);
    }

    #[test]
    fn emoji_presentation_is_unicodes() {
        assert!(is_emoji_presentation('🙂') && is_emoji_presentation('⌚'));
        assert!(!is_emoji_presentation('〰') && !is_emoji_presentation('㊙'));
        assert!(!is_emoji_presentation('☺') && !is_emoji_presentation('日'));
    }
}
