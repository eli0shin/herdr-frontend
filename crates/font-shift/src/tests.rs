use std::path::Path;

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};

use super::*;

fn read(path: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn jetbrains_mono() -> Vec<u8> {
    read("../../assets/fonts/JetBrainsMono-Variable.ttf")
}

fn source_code_pro() -> Vec<u8> {
    read("tests/fonts/SourceCodePro-Regular.otf")
}

/// An outline's points in font units, each command's end points in order.
#[derive(Default)]
struct Points(Vec<(char, f32, f32)>);

impl OutlinePen for Points {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(('M', x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(('L', x, y));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.push(('q', cx, cy));
        self.0.push(('Q', x, y));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.push(('c', cx0, cy0));
        self.0.push(('c', cx1, cy1));
        self.0.push(('C', x, y));
    }
    fn close(&mut self) {
        self.0.push(('Z', 0.0, 0.0));
    }
}

/// At one pixel a unit: unscaled, skrifa rounds CFF points to whole units, as FreeType does.
fn outline(font: &FontRef, gid: u32, location: LocationRef) -> Points {
    let mut points = Points::default();
    let upem = f32::from(font.head().unwrap().units_per_em());
    if let Some(glyph) = font.outline_glyphs().get(GlyphId::new(gid)) {
        glyph
            .draw(
                DrawSettings::unhinted(Size::new(upem), location),
                &mut points,
            )
            .unwrap();
    }
    points
}

/// Every glyph of `shifted` is `original`'s, `dx` to the right, within `tolerance` font units,
/// with the same advance.
fn assert_moved(
    original: &[u8],
    shifted: &[u8],
    dx: f32,
    tolerance: f32,
    location: &[(&str, f32)],
) {
    let (a, b) = (
        FontRef::new(original).unwrap(),
        FontRef::new(shifted).unwrap(),
    );
    let (la, lb) = (a.axes().location(location), b.axes().location(location));
    let count = a.maxp().unwrap().num_glyphs();
    assert_eq!(b.maxp().unwrap().num_glyphs(), count);
    let (ma, mb) = (
        a.glyph_metrics(Size::unscaled(), &la),
        b.glyph_metrics(Size::unscaled(), &lb),
    );
    let mut drawn = 0;
    for gid in 0..u32::from(count) {
        let (pa, pb) = (
            outline(&a, gid, (&la).into()),
            outline(&b, gid, (&lb).into()),
        );
        assert_eq!(
            pa.0.len(),
            pb.0.len(),
            "glyph {gid}: a different number of points"
        );
        for (p, q) in pa.0.iter().zip(&pb.0) {
            assert_eq!(p.0, q.0, "glyph {gid}: a different command");
            if p.0 == 'Z' {
                continue;
            }
            assert!(
                (q.1 - (p.1 + dx)).abs() <= tolerance && (q.2 - p.2).abs() <= 1e-3,
                "glyph {gid}: {p:?} moved to {q:?}"
            );
        }
        drawn += usize::from(!pa.0.is_empty());
        let gid = GlyphId::new(gid);
        assert_eq!(
            ma.advance_width(gid),
            mb.advance_width(gid),
            "glyph {gid}: advance"
        );
    }
    assert!(drawn > 100, "{drawn} glyphs drawn");
}

#[test]
fn a_cff_font_moves_every_outline_by_whole_units() {
    let data = source_code_pro();
    // 6.46 units is 6: skrifa takes CFF points in whole units.
    let out = shift(&data, 0, 6.46).unwrap();
    assert_moved(&data, &out, 6.0, 0.0, &[]);
    let shifted = FontRef::new(&out).unwrap();
    // The character map and names are the font's own.
    let original = FontRef::new(&data).unwrap();
    for c in ['a', 'o', '0', '{', '\u{2192}'] {
        assert_eq!(shifted.charmap().map(c), original.charmap().map(c), "{c}");
    }
    assert_eq!(
        shifted.table_data(Tag::new(b"name")).unwrap().as_bytes(),
        original.table_data(Tag::new(b"name")).unwrap().as_bytes()
    );
    // Its bounding box moves by whole units.
    let (h0, h1) = (original.head().unwrap(), shifted.head().unwrap());
    assert_eq!(h1.x_min(), h0.x_min() + 6);
    assert_eq!(h1.y_min(), h0.y_min());
}

#[test]
fn a_cff_fonts_hints_stay_with_the_vertical_stems_moved() {
    use skrifa::raw::ps::cff::CffFontRef;
    let data = source_code_pro();
    let out = shift(&data, 0, -5.7).unwrap();
    let cff = |data: &[u8]| -> (Vec<u8>, i32) {
        let font = FontRef::new(data).unwrap();
        let upem = i32::from(font.head().unwrap().units_per_em());
        (
            font.table_data(Tag::new(b"CFF "))
                .unwrap()
                .as_bytes()
                .to_vec(),
            upem,
        )
    };
    let ((a, upem), (b, _)) = (cff(&data), cff(&out));
    let (fa, fb) = (
        CffFontRef::new_cff(&a, 0, Some(upem)).unwrap(),
        CffFontRef::new_cff(&b, 0, Some(upem)).unwrap(),
    );
    let (sa, sb) = (fa.subfont(0, &[]).unwrap(), fb.subfont(0, &[]).unwrap());
    let dx = skrifa::raw::types::Fixed::from_i32(-6);
    let mut masked = 0;
    for gid in 0..fa.num_glyphs() {
        let (mut ra, mut rb) = (cff::Recorder::default(), cff::Recorder::default());
        let wa = fa
            .evaluate_charstring(&sa, GlyphId::new(gid), &[], &mut ra)
            .unwrap();
        let wb = fb
            .evaluate_charstring(&sb, GlyphId::new(gid), &[], &mut rb)
            .unwrap();
        assert_eq!(
            wa.unwrap_or_default(),
            wb.unwrap_or_default(),
            "glyph {gid}: width"
        );
        assert_eq!(ra.hints(dx), rb.hints(Default::default()), "glyph {gid}");
        masked += usize::from(ra.hints(dx).iter().any(|h| h.starts_with("mask")));
    }
    assert!(masked > 10, "{masked} glyphs with hint masks");
}

#[test]
fn a_truetype_font_moves_every_outline_and_its_variations() {
    let data = jetbrains_mono();
    let out = shift(&data, 0, 6.6).unwrap();
    // TrueType points are whole units: 6.6 moves them 7.
    assert_moved(&data, &out, 7.0, 0.0, &[]);
    // Varied, implied on-curve points land on 1/64 units either side.
    assert_moved(&data, &out, 7.0, 1.0 / 32.0, &[("wght", 700.0)]);
}

#[test]
fn a_shift_left_moves_left() {
    let data = jetbrains_mono();
    let out = shift(&data, 0, -3.0).unwrap();
    assert_moved(&data, &out, -3.0, 0.0, &[]);
    let data = source_code_pro();
    let out = shift(&data, 0, -5.7).unwrap();
    assert_moved(&data, &out, -6.0, 0.0, &[]);
}

#[test]
fn a_composite_with_a_mirrored_component_moves_with_the_rest() {
    // A glyph made of one simple component (id 1) mirrored in x by a 2×2 transform.
    let mut glyph = vec![0xff, 0xff, 0, 0, 0, 0, 0, 100, 0, 100];
    glyph.extend_from_slice(&(0x0002u16 | 0x0001 | 0x0080).to_be_bytes());
    glyph.extend_from_slice(&1u16.to_be_bytes());
    glyph.extend_from_slice(&100i16.to_be_bytes());
    glyph.extend_from_slice(&0i16.to_be_bytes());
    for v in [-16384i16, 0, 0, 16384] {
        glyph.extend_from_slice(&v.to_be_bytes());
    }
    let out = glyf::shift_glyph(&glyph, 7).unwrap();
    // The component's own points move 7 right; mirrored, that's 7 left, so its offset takes 14.
    let offset = i16::from_be_bytes([out[14], out[15]]);
    assert_eq!(offset, 114);
    // The box moves 7.
    assert_eq!(i16::from_be_bytes([out[2], out[3]]), 7);
    assert_eq!(i16::from_be_bytes([out[6], out[7]]), 107);
}

#[test]
fn other_tables_are_kept_and_the_file_checks_out() {
    let data = source_code_pro();
    let out = shift(&data, 0, 3.0).unwrap();
    let (a, b) = (FontRef::new(&data).unwrap(), FontRef::new(&out).unwrap());
    for record in a.table_directory().table_records() {
        let tag = record.tag();
        if matches!(
            &tag.to_be_bytes(),
            b"CFF " | b"head" | b"hhea" | b"hmtx" | b"DSIG"
        ) {
            continue;
        }
        assert_eq!(
            a.table_data(tag).unwrap().as_bytes(),
            b.table_data(tag).unwrap().as_bytes(),
            "{tag}"
        );
    }
    // The whole file sums to the magic number head's adjustment makes it.
    let sum = out.chunks(4).fold(0u32, |s, w| {
        let mut word = [0u8; 4];
        word[..w.len()].copy_from_slice(w);
        s.wrapping_add(u32::from_be_bytes(word))
    });
    assert_eq!(sum, 0xB1B0_AFBA);
}

#[test]
fn not_a_font_or_cff2_is_an_error() {
    assert!(matches!(shift(b"nope", 0, 1.0), Err(Error::Read(_))));
}

#[test]
fn ghosttys_shift_is_half_the_cells_slack_less_whole_pixels_left() {
    assert_eq!(ghostty_dx(21.0, 20.5), 0.25);
    assert_eq!(ghostty_dx(22.0, 22.5), -0.25);
    // A cell made 3 px narrower than the face: −1.5, less its whole pixel.
    assert_eq!(ghostty_dx(20.0, 23.0), -0.5);
    // Wider by adjust-cell-width: every pixel of it.
    assert_eq!(ghostty_dx(25.0, 20.0), 2.5);
}

#[test]
fn freetypes_shift_is_whole_pixels_and_only_into_room() {
    // Operator Mono 18.7 pt at 1x: a 13.71 px face in a 14 px cell stays put (0.145 rounds to 0).
    assert_eq!(freetype_dx(14.0, 13.71), 0.0);
    // At 2x its face is 27 px (FreeType rounds the 27.43 px advance), its cell's width.
    assert_eq!(freetype_dx(27.0, 27.0), 0.0);
    // A face wider than its cell moves nothing either.
    assert_eq!(freetype_dx(27.0, 27.43), 0.0);
    // With a cell 20% wider (32 px), the 27 px face moves 2.5 px, rounded away from zero: 3.
    assert_eq!(freetype_dx(32.0, 27.0), 3.0);
    // Room for a pixel or more: whole pixels.
    assert_eq!(freetype_dx(25.0, 20.0), 3.0);
    assert_eq!(freetype_dx(22.0, 20.5), 1.0);
}
