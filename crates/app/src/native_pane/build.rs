//! A snapshot as the native pane's two passes draw it: one background color per cell, and quads
//! for glyphs, sprite boxes and the cursor. The rows come from [`rows::build`], the same port of
//! Ghostty's `rebuildRow` the grid draws from, so colors, selection, find hits, decorations and
//! sprites are the grid's. What differs is the text: every glyph comes from the glyph atlas
//! ([`glyph::render`]), rasterized as Ghostty rasterizes it, centered in its cell by
//! `(cell − advance) / 2` at its subpixel position, and drawn at whole device pixels. Rune's
//! shaped line can't take that offset (ticket 058).
//!
//! The prototype's limits: bold and italic text draws in the regular face (the atlas has only
//! that face), clusters of several code points other than a variation selector aren't drawn, and
//! neither are kitty images, the rows a smooth scroll shows above and below the screen, or the
//! input method's text.

use std::collections::HashMap;
use std::rc::Rc;

use rune::Color;
use terminal::{CursorStyle, Rgb, Snapshot};

use crate::view::terminal::cursor;
use crate::view::terminal::font::{Face, FaceKey};
use crate::view::terminal::glyph::{self, GlyphImage};
use crate::view::terminal::look::Look;
use crate::view::terminal::rows;
use crate::view::terminal::sprite::{self, AlphaBox};

/// One quad, as the shader's `Quad`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quad {
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub atlas: [f32; 2],
    pub color: [u8; 4],
    pub mode: u32,
}

pub const MASK: u32 = 0;
pub const COLOR: u32 = 1;
pub const SOLID: u32 = 2;

/// Where a glyph sits in its atlas, and where it draws from its cell's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub atlas: [u32; 2],
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub top: i32,
    pub color: bool,
}

/// Puts a glyph's pixels in an atlas: the mask atlas, or the color one for a color glyph.
pub trait Atlases {
    fn put(&mut self, glyph: &GlyphImage) -> Option<[u32; 2]>;
}

/// The glyphs already in the atlases, for one face.
#[derive(Default)]
pub struct Glyphs {
    face: Option<FaceKey>,
    chars: HashMap<char, Option<Slot>>,
    /// Atlas cells' glyphs, by the image the row built: the `Rc` keeps the address theirs.
    images: HashMap<*const GlyphImage, (Rc<GlyphImage>, Option<Slot>)>,
}

impl Glyphs {
    /// Forgets every glyph: a new face, or the atlases filled up and start again.
    pub fn clear(&mut self) {
        self.chars.clear();
        self.images.clear();
    }

    fn for_face(&mut self, face: &Face) {
        if self.face != Some(face.key()) {
            self.clear();
            self.face = Some(face.key());
        }
    }

    fn slot_of(glyph: &GlyphImage, atlases: &mut dyn Atlases) -> Option<Slot> {
        let atlas = atlases.put(glyph)?;
        Some(Slot {
            atlas,
            width: glyph.width,
            height: glyph.height,
            x: glyph.x,
            top: glyph.top,
            color: glyph.color,
        })
    }

    /// `c` in the regular face, through the glyph atlas.
    fn char(&mut self, c: char, face: &Face, atlases: &mut dyn Atlases) -> Option<Slot> {
        if let Some(hit) = self.chars.get(&c) {
            return *hit;
        }
        let mut buf = [0u8; 4];
        let slot = glyph::render(face, c.encode_utf8(&mut buf), false, 1)
            .and_then(|g| Self::slot_of(&g, atlases));
        self.chars.insert(c, slot);
        slot
    }

    fn image(&mut self, g: &Rc<GlyphImage>, atlases: &mut dyn Atlases) -> Option<Slot> {
        let key = Rc::as_ptr(g);
        if let Some((_, hit)) = self.images.get(&key) {
            return *hit;
        }
        let slot = Self::slot_of(g, atlases);
        self.images.insert(key, (g.clone(), slot));
        slot
    }
}

/// sRGB bytes for a Rune color (linear light), its alpha times `alpha`.
fn bytes(c: Color, alpha: f32) -> [u8; 4] {
    let k = |v: f32| (rune::color::srgb_encode(v.clamp(0.0, 1.0)) * 255.0).round() as u8;
    [
        k(c.r),
        k(c.g),
        k(c.b),
        ((c.a * alpha).clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

fn rgb(c: Rgb, alpha: f32) -> [u8; 4] {
    [c.r, c.g, c.b, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8]
}

/// What one frame of a pane draws.
#[derive(Default)]
pub struct Frame {
    /// Each cell's background, row by row; alpha 0 for the terminal's default.
    pub cells: Vec<[u8; 4]>,
    /// How many rows [`Frame::cells`] has: the screen's, and the rows a smooth scroll shows
    /// above and below it.
    pub rows: u32,
    /// Where the first of them starts, px from the screen's place: above it while a smooth
    /// scroll shows rows there.
    pub origin: f32,
    pub quads: Vec<Quad>,
}

/// The frame for `snapshot`, its screen `scroll.0` device px below its place with
/// `scroll.1`'s rows of the snapshot's above and below it showing, as the grid draws them
/// (`TerminalPane::nudge_px`).
pub fn frame(
    snapshot: &Snapshot,
    face: &Face,
    look: &Look,
    focused: bool,
    scroll: (f32, (usize, usize)),
    glyphs: &mut Glyphs,
    atlases: &mut dyn Atlases,
) -> Frame {
    glyphs.for_face(face);
    let m = &face.metrics;
    let (cw, ch) = (m.cell_width as f32, m.cell_height as f32);
    let cols = usize::from(snapshot.cols);
    let (nudge, (up, down)) = scroll;
    let up = up.min(snapshot.above.len());
    let down = down.min(snapshot.below.len());
    let rows: Vec<_> = snapshot.above[snapshot.above.len() - up..]
        .iter()
        .chain(&snapshot.screen)
        .chain(&snapshot.below[..down])
        .collect();
    let origin = nudge - up as f32 * ch;
    let mut out = Frame {
        cells: vec![[0; 4]; cols * rows.len()],
        rows: rows.len() as u32,
        origin,
        quads: Vec::with_capacity(cols * rows.len() / 2),
    };
    let glyph_quad = |slot: Slot, x0: f32, y0: f32, color: [u8; 4]| Quad {
        position: [x0 + slot.x as f32, y0 + slot.top as f32],
        size: [slot.width as f32, slot.height as f32],
        atlas: [slot.atlas[0] as f32, slot.atlas[1] as f32],
        color,
        mode: if slot.color { COLOR } else { MASK },
    };
    let solid = |b: &AlphaBox, color: Color, y0: f32| Quad {
        position: [b.x0 as f32, y0 + b.y0 as f32],
        size: [(b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32],
        atlas: [0.0; 2],
        color: bytes(color, 1.0),
        mode: SOLID,
    };
    let mut spill = Vec::new();
    for (y, row) in rows.into_iter().enumerate() {
        let built = rows::build(row, &snapshot.colors, face, look);
        let y0 = origin + y as f32 * ch;
        for &(start, end, color) in &built.fills {
            let c = bytes(color, 1.0);
            for x in usize::from(start)..usize::from(end).min(cols) {
                out.cells[y * cols + x] = c;
            }
        }
        // The row's line: one character a column, its color from the span it's in.
        let mut span = 0;
        for (col, (at, c)) in built.text.char_indices().enumerate() {
            if c == ' ' {
                continue;
            }
            while span < built.spans.len() && built.spans[span].end as usize <= at {
                span += 1;
            }
            let Some(color) = built
                .spans
                .get(span)
                .filter(|s| s.start as usize <= at)
                .and_then(|s| s.color)
            else {
                continue;
            };
            if color.a <= 0.0 {
                continue;
            }
            if let Some(slot) = glyphs.char(c, face, atlases) {
                out.quads
                    .push(glyph_quad(slot, col as f32 * cw, y0, bytes(color, 1.0)));
            }
        }
        for cell in &built.atlas {
            if let Some(slot) = glyphs.image(&cell.glyph, atlases) {
                let color = if slot.color {
                    [255, 255, 255, (cell.alpha * 255.0).round() as u8]
                } else {
                    rgb(cell.ink, cell.alpha)
                };
                out.quads
                    .push(glyph_quad(slot, f32::from(cell.col) * cw, y0, color));
            }
        }
        for (b, color) in &built.boxes {
            out.quads.push(solid(b, *color, y0));
        }
        spill.extend(built.spill.iter().map(|(b, color)| solid(b, *color, y0)));
    }
    // Drawn over the next row's background, as Ghostty draws every background first.
    out.quads.extend(spill);
    cursor_quads(
        snapshot,
        face,
        look,
        (focused, nudge),
        glyphs,
        atlases,
        &mut out.quads,
    );
    out
}

/// The cursor in Ghostty's shapes, and under a block cursor its glyph again in the cursor-text
/// color.
fn cursor_quads(
    snapshot: &Snapshot,
    face: &Face,
    look: &Look,
    (focused, nudge): (bool, f32),
    glyphs: &mut Glyphs,
    atlases: &mut dyn Atlases,
    quads: &mut Vec<Quad>,
) {
    let cursor_focused = focused || snapshot.copy.is_some();
    let Some(place) = cursor::place(snapshot, cursor_focused) else {
        return;
    };
    let m = &face.metrics;
    let (x0, y0) = (
        f32::from(place.col) * m.cell_width as f32,
        nudge + f32::from(place.row) * m.cell_height as f32,
    );
    let colors = &snapshot.colors;
    let ink = rgb(
        colors.cursor.or(look.cursor).unwrap_or(colors.foreground),
        1.0,
    );
    for b in cursor::boxes(&place, face) {
        quads.push(Quad {
            position: [x0 + b.x0 as f32, y0 + b.y0 as f32],
            size: [(b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32],
            atlas: [0.0; 2],
            color: ink,
            mode: SOLID,
        });
    }
    if place.style != CursorStyle::Block {
        return;
    }
    let Some(cell) = snapshot
        .screen
        .get(usize::from(place.row))
        .and_then(|r| r.cells.get(usize::from(place.col)))
    else {
        return;
    };
    let text = cell.text.as_str();
    if text.is_empty() || text == " " || cell.flags.contains(terminal::CellFlags::INVISIBLE) {
        return;
    }
    let under = rgb(look.cursor_text.unwrap_or(colors.background), 1.0);
    let mut chars = text.chars();
    let Some(c) = chars.next() else { return };
    if chars.next().is_none()
        && let Some(sprite) = sprite::glyph(c, place.width as u8, m)
    {
        for b in &sprite.boxes {
            let mut color = under;
            color[3] = b.alpha;
            quads.push(Quad {
                position: [x0 + b.x0 as f32, y0 + b.y0 as f32],
                size: [(b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32],
                atlas: [0.0; 2],
                color,
                mode: SOLID,
            });
        }
        return;
    }
    if let Some(slot) = glyphs.char(c, face, atlases) {
        quads.push(Quad {
            position: [x0 + slot.x as f32, y0 + slot.top as f32],
            size: [slot.width as f32, slot.height as f32],
            atlas: [slot.atlas[0] as f32, slot.atlas[1] as f32],
            color: under,
            mode: if slot.color { COLOR } else { MASK },
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures;
    use crate::view::terminal::font::Font;
    use crate::view::terminal::look::arctic;

    /// Packs glyphs side by side, as the atlas does, without a GPU.
    struct Row(u32);

    impl Atlases for Row {
        fn put(&mut self, glyph: &GlyphImage) -> Option<[u32; 2]> {
            let at = [self.0, 0];
            self.0 += glyph.width + 1;
            Some(at)
        }
    }

    #[test]
    fn glyphs_sit_where_the_atlas_centers_them_over_their_backgrounds() {
        let face = Font::jetbrains_mono(14.0).at(2.0).unwrap();
        let (theme, look) = arctic();
        let snapshot = fixtures::replay_in(b"\x1b[41mab\x1b[0m", 4, 2, &theme, &face);
        let frame = frame(
            &snapshot,
            &face,
            &look,
            true,
            (0.0, (0, 0)),
            &mut Glyphs::default(),
            &mut Row(0),
        );
        let red = terminal::Rgb::new(0xf4, 0x47, 0x47);
        assert_eq!(frame.cells[0], [red.r, red.g, red.b, 255]);
        assert_eq!(frame.cells[1], [red.r, red.g, red.b, 255]);
        assert_eq!(frame.cells[2][3], 0, "the default background");
        let m = &face.metrics;
        let glyphs: Vec<&Quad> = frame.quads.iter().filter(|q| q.mode == MASK).collect();
        for (col, c) in ["a", "b"].into_iter().enumerate() {
            let g = glyph::render(&face, c, false, 1).expect("the terminal font has it");
            let x = (col as u32 * m.cell_width) as f32 + g.x as f32;
            assert!(
                glyphs.iter().any(|q| q.position == [x, g.top as f32]
                    && q.size == [g.width as f32, g.height as f32]),
                "{c} at {x}: {glyphs:?}"
            );
        }
        // The block cursor after them, a cell wide.
        let cursor = frame
            .quads
            .iter()
            .find(|q| q.mode == SOLID)
            .expect("the cursor");
        assert_eq!(cursor.position, [2.0 * m.cell_width as f32, 0.0]);
        assert_eq!(cursor.size, [m.cell_width as f32, m.cell_height as f32]);
    }
}
