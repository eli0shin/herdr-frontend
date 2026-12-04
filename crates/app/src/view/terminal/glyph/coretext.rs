use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFArray, CFData, CFRetained, CFString, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, kCGColorSpaceLinearGray, kCGColorSpaceSRGB,
};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontManagerCreateFontDescriptorFromData,
    CTFontManagerCreateFontDescriptorsFromData, CTFontOrientation, CTFontSymbolicTraits,
    kCTFontNameAttribute,
};
use terminal::Metrics;

use skrifa::MetadataProvider;

use super::constraint::{self, Constraint, GlyphBox};
use super::discovery;
use super::{Presentation, SYMBOLS_NERD_FONT, ghostty_straight};
use crate::view::terminal::font::{Face, FaceKey};

pub(super) struct Rendered {
    pub x: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub color: bool,
    pub data: Vec<u8>,
}

struct Faces {
    backup: Option<CFRetained<CTFont>>,
    nerd: CFRetained<CTFont>,
    emoji: Option<CFRetained<CTFont>>,
    primary: CFRetained<CTFont>,
    fallbacks: Vec<(String, CFRetained<CTFont>)>,
}

thread_local! {
    static FACES: RefCell<HashMap<FaceKey, Faces>> = RefCell::new(HashMap::new());
}

fn from_data(data: &[u8], index: u32, px: f64) -> Option<CFRetained<CTFont>> {
    let bytes = CFData::from_bytes(data);
    unsafe {
        let single = || CTFontManagerCreateFontDescriptorFromData(&bytes);
        let descriptor = if data.starts_with(b"ttcf") {
            let name = skrifa::FontRef::from_index(data, index)
                .ok()
                .and_then(|f| {
                    f.localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME)
                        .english_or_first()
                })
                .map(|n| n.to_string());
            let descriptors = CFRetained::cast_unchecked::<CFArray<CTFontDescriptor>>(
                CTFontManagerCreateFontDescriptorsFromData(&bytes),
            );
            name.and_then(|name| {
                descriptors.iter().find(|d| {
                    d.attribute(kCTFontNameAttribute)
                        .and_then(|n| n.downcast::<CFString>().ok())
                        .is_some_and(|n| n.to_string() == name)
                })
            })
            .or_else(single)
        } else {
            single()
        }?;
        Some(CTFont::with_font_descriptor(
            &descriptor,
            px,
            std::ptr::null(),
        ))
    }
}

pub(super) fn glyph(font: &CTFont, c: char) -> Option<u16> {
    let mut units = [0u16; 2];
    let encoded = c.encode_utf16(&mut units);
    let n = encoded.len();
    let mut glyphs = [0u16; 2];
    let mapped = unsafe {
        font.glyphs_for_characters(
            NonNull::new_unchecked(units.as_mut_ptr()),
            NonNull::new_unchecked(glyphs.as_mut_ptr()),
            n as isize,
        )
    };
    (mapped && glyphs[0] != 0).then_some(glyphs[0])
}

fn is_color(font: &CTFont) -> bool {
    unsafe { font.symbolic_traits() }.contains(CTFontSymbolicTraits::TraitColorGlyphs)
}

impl Faces {
    fn new(face: &Face) -> Option<Faces> {
        let px = face.pixels();
        let primary = from_data(face.regular_data(), face.index(), px)?;
        let nerd = from_data(SYMBOLS_NERD_FONT, 0, px)?;
        let name = CFString::from_static_str("AppleColorEmoji");
        let emoji = unsafe { CTFont::with_name(&name, px, std::ptr::null()) };
        let emoji = is_color(&emoji).then_some(emoji);
        let backup = face.backup().and_then(|data| {
            let found = from_data(data, 0, px)?;
            let scale = scale_factor(face, &found);
            Some(unsafe { found.copy_with_attributes(px * scale, std::ptr::null(), None) })
        });
        Some(Faces {
            backup,
            nerd,
            emoji,
            primary,
            fallbacks: Vec::new(),
        })
    }

    fn resolve(
        &mut self,
        face: &Face,
        c: char,
        presentation: Presentation,
    ) -> Option<(CFRetained<CTFont>, u16)> {
        let emoji_has = self.emoji.as_ref().and_then(|e| glyph(e, c));
        let emoji_wanted = match presentation {
            Presentation::Emoji => true,
            Presentation::Text => false,
            Presentation::Default => super::is_emoji_presentation(c),
        };
        if presentation != Presentation::Emoji
            && let Some(g) = glyph(&self.primary, c)
        {
            return Some((self.primary.clone(), g));
        }
        if !emoji_wanted
            && let Some(backup) = &self.backup
            && let Some(g) = glyph(backup, c)
        {
            return Some((backup.clone(), g));
        }
        if !emoji_wanted && let Some(g) = glyph(&self.nerd, c) {
            return Some((self.nerd.clone(), g));
        }
        if emoji_wanted && let (Some(e), Some(g)) = (&self.emoji, emoji_has) {
            return Some((e.clone(), g));
        }
        if !emoji_wanted
            && let Some(found) = self
                .fallbacks
                .iter()
                .filter(|(_, f)| !is_color(f))
                .find_map(|(_, f)| glyph(f, c).map(|g| (f.clone(), g)))
        {
            return Some(found);
        }
        if let Some(found) = self.discover(face, c, emoji_wanted) {
            return Some(found);
        }
        if let (Some(e), Some(g)) = (&self.emoji, emoji_has) {
            return Some((e.clone(), g));
        }
        glyph(&self.nerd, c).map(|g| (self.nerd.clone(), g))
    }

    fn discover(&mut self, face: &Face, c: char, emoji: bool) -> Option<(CFRetained<CTFont>, u16)> {
        let found = discovery::candidates(&self.primary, c, f64::from(face.points))
            .into_iter()
            .find(|f| is_color(f) == emoji && glyph(f, c).is_some())?;
        let name = unsafe { found.post_script_name() }.to_string();
        let font = match self.fallbacks.iter().find(|(n, _)| *n == name) {
            Some((_, f)) => f.clone(),
            None => {
                let scale = if is_color(&found) {
                    1.0
                } else {
                    scale_factor(face, &found)
                };
                let resized = unsafe {
                    found.copy_with_attributes(face.pixels() * scale, std::ptr::null(), None)
                };
                self.fallbacks.push((name, resized.clone()));
                resized
            }
        };
        let g = glyph(&font, c)?;
        Some((font, g))
    }
}

fn scale_factor(face: &Face, font: &CTFont) -> f64 {
    let p = &face.face_metrics;
    let p_em = 1.0 / p.px_per_em;
    let (size, x_height, cap_height, line) = unsafe {
        (
            font.size(),
            font.x_height(),
            font.cap_height(),
            font.ascent() + font.descent() + font.leading(),
        )
    };
    let f_em = 1.0 / size;
    let ic = glyph(font, '水').map(|g| {
        let mut glyphs = [g];
        let mut advance = [CGSize {
            width: 0.0,
            height: 0.0,
        }];
        unsafe {
            font.advances_for_glyphs(
                CTFontOrientation::Horizontal,
                NonNull::new_unchecked(glyphs.as_mut_ptr()),
                advance.as_mut_ptr(),
                1,
            );
        }
        advance[0].width
    });
    let (primary, own) = match ic {
        Some(ic) if ic > 0.0 => (p.ic_width() * p_em, ic * f_em),
        _ if x_height > 0.0 => (p.ex_height() * p_em, x_height * f_em),
        _ if cap_height > 0.0 => (p.cap_height() * p_em, cap_height * f_em),
        _ => (p.line_height() * p_em, line * f_em),
    };
    if own > 0.0 { primary / own } else { 1.0 }
}

fn constraint_for(c: char, color: bool) -> Constraint {
    if color {
        Constraint::EMOJI
    } else {
        constraint::for_text(c as u32)
    }
}

pub(super) fn render(
    face: &Face,
    c: char,
    presentation: Presentation,
    constraint_width: u32,
) -> Option<Rendered> {
    FACES.with(|faces| {
        let mut faces = faces.borrow_mut();
        let faces = match faces.entry(face.key()) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Faces::new(face)?),
        };
        let (font, g) = faces.resolve(face, c, presentation)?;
        let color = is_color(&font);
        rasterize(
            &font,
            g,
            color,
            constraint_for(c, color),
            &face.metrics,
            constraint_width,
        )
    })
}

fn rasterize(
    font: &CTFont,
    glyph: u16,
    color: bool,
    constraint: Constraint,
    m: &Metrics,
    constraint_width: u32,
) -> Option<Rendered> {
    let mut glyphs = [glyph];
    let rect: CGRect = unsafe {
        font.bounding_rects_for_glyphs(
            CTFontOrientation::Horizontal,
            NonNull::new_unchecked(glyphs.as_mut_ptr()),
            std::ptr::null_mut(),
            1,
        )
    };
    if rect.size.width < 0.25 || rect.size.height < 0.25 {
        return None;
    }
    let cell_w = f64::from(m.cell_width);
    let cell_h = f64::from(m.cell_height);
    let sized = constraint.constrain(
        GlyphBox {
            width: rect.size.width,
            height: rect.size.height,
            x: rect.origin.x,
            y: rect.origin.y + f64::from(m.cell_baseline),
        },
        m,
        constraint_width,
    );
    let (mut x, mut y, mut width, mut height) = (sized.x, sized.y, sized.width, sized.height);
    if constraint.size != constraint::Size::Stretch {
        let dx = (cell_w - m.face_width) / 2.0;
        x += dx;
        if dx < 0.0 {
            x -= dx.trunc();
        }
    }
    if color {
        width = cell_w - (cell_w - width - x).round() - x.round();
        height = cell_h - (cell_h - height - y).round() - y.round();
        x = x.round();
        y = y.round();
    }
    let px_x = x.floor() as i32;
    let px_y = y.floor() as i32;
    let frac_x = x - x.floor();
    let frac_y = y - y.floor();
    let px_w = (width + frac_x).ceil().max(0.0) as usize;
    let px_h = (height + frac_y).ceil().max(0.0) as usize;
    if px_w == 0 || px_h == 0 {
        return None;
    }
    let depth = if color { 4 } else { 1 };
    let mut buf = vec![0u8; px_w * px_h * depth];
    unsafe {
        let space = CGColorSpace::with_name(Some(if color {
            kCGColorSpaceSRGB
        } else {
            kCGColorSpaceLinearGray
        }));
        let info = if color { (2 << 12) | 2 } else { 7 };
        let data = buf.as_mut_ptr() as *mut c_void;
        let create = |space: Option<&CGColorSpace>| {
            CGBitmapContextCreate(data, px_w, px_h, 8, px_w * depth, space, info)
        };
        let ctx: CFRetained<CGContext> = create(space.as_deref()).or_else(|| create(None))?;
        let cg: &CGContext = &ctx;
        let ctx = Some(cg);
        let full = CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(px_w as f64, px_h as f64),
        );
        if color {
            CGContext::set_rgb_fill_color(ctx, 0.0, 0.0, 0.0, 0.0);
        } else {
            CGContext::set_gray_fill_color(ctx, 0.0, 0.0);
        }
        CGContext::fill_rect(ctx, full);
        CGContext::set_allows_font_smoothing(ctx, true);
        CGContext::set_should_smooth_fonts(ctx, false);
        CGContext::set_allows_font_subpixel_positioning(ctx, true);
        CGContext::set_should_subpixel_position_fonts(ctx, true);
        CGContext::set_allows_font_subpixel_quantization(ctx, false);
        CGContext::set_should_subpixel_quantize_fonts(ctx, false);
        CGContext::set_allows_antialiasing(ctx, true);
        CGContext::set_should_antialias(ctx, true);
        if color {
            CGContext::set_rgb_fill_color(ctx, 1.0, 1.0, 1.0, 1.0);
            CGContext::set_rgb_stroke_color(ctx, 1.0, 1.0, 1.0, 1.0);
        } else {
            CGContext::set_gray_fill_color(ctx, 1.0, 1.0);
            CGContext::set_gray_stroke_color(ctx, 1.0, 1.0);
        }
        CGContext::translate_ctm(ctx, frac_x, frac_y);
        CGContext::scale_ctm(ctx, width / rect.size.width, height / rect.size.height);
        let mut positions = [CGPoint::new(-rect.origin.x, -rect.origin.y)];
        font.draw_glyphs(
            NonNull::new_unchecked(glyphs.as_mut_ptr()),
            NonNull::new_unchecked(positions.as_mut_ptr()),
            1,
            cg,
        );
    }
    let data = if color {
        buf.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = p[3];
                [
                    ghostty_straight(p[2], a),
                    ghostty_straight(p[1], a),
                    ghostty_straight(p[0], a),
                    a,
                ]
            })
            .collect()
    } else {
        buf
    };
    let offset_y = px_y + px_h as i32;
    Some(Rendered {
        x: px_x,
        top: m.cell_height as i32 - offset_y,
        width: px_w as u32,
        height: px_h as u32,
        color,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::terminal::font::Font;

    fn face() -> Face {
        Font::jetbrains_mono(14.0).at(2.0).unwrap()
    }

    #[test]
    fn an_emoji_covers_its_two_cells_less_its_padding() {
        let face = face();
        let r = render(&face, '🙂', Presentation::Default, 2).expect("Apple Color Emoji");
        assert!(r.color);
        let m = face.metrics;
        assert!(r.x >= 0 && r.x <= 2, "{}", r.x);
        assert!(r.width as i32 + r.x <= 2 * m.cell_width as i32);
        assert!(r.width >= 2 * m.cell_width - 4, "{}", r.width);
        assert_eq!(r.data.len(), (r.width * r.height * 4) as usize);
    }

    #[test]
    fn a_collections_face_is_the_one_at_its_index() {
        let Ok(data) = std::fs::read("/System/Library/Fonts/Menlo.ttc") else {
            return;
        };
        let names: Vec<String> = (0..4)
            .map(|i| {
                let font = from_data(&data, i, 28.0).expect("a face at the index");
                unsafe { font.post_script_name() }.to_string()
            })
            .collect();
        assert_eq!(names[0], "Menlo-Regular");
        assert!(names[1..].iter().all(|n| n != "Menlo-Regular"), "{names:?}");
    }

    #[test]
    fn a_variable_font_loads_its_default_instance() {
        use crate::view::terminal::font::{JETBRAINS_MONO, JETBRAINS_MONO_ITALIC};
        let name = |data: &[u8]| {
            let font = from_data(data, 0, 28.0).expect("a face");
            unsafe { font.post_script_name() }.to_string()
        };
        assert_eq!(name(JETBRAINS_MONO), "JetBrainsMono-Regular");
        assert_eq!(name(JETBRAINS_MONO_ITALIC), "JetBrainsMono-Italic");
    }

    #[test]
    fn a_partly_covered_color_pixel_darkens_as_in_ghosttys_shader() {
        assert_eq!(ghostty_straight(200, 255), 200);
        assert_eq!(ghostty_straight(0, 0), 0);
        assert_eq!(ghostty_straight(128, 128), 175);
    }

    #[test]
    fn a_nerd_font_icon_comes_from_the_symbols_font_as_a_mask() {
        let face = face();
        let r = render(&face, '\u{f015}', Presentation::Default, 1).expect("nf-fa-home");
        assert!(!r.color);
        assert!(r.data.contains(&255));
        assert!(r.width <= face.metrics.cell_width + 1, "{}", r.width);
    }

    #[test]
    fn a_wide_character_thats_text_by_default_draws_as_text() {
        let face = face();
        let r = render(&face, '〰', Presentation::Default, 2).expect("a text face");
        assert!(!r.color);
        let r = render(&face, '〰', Presentation::Emoji, 2).expect("Apple Color Emoji");
        assert!(r.color);
    }

    #[test]
    fn cjk_falls_back_to_a_system_face_on_the_baseline() {
        let face = face();
        let r = render(&face, '日', Presentation::Default, 2).expect("a CJK fallback");
        assert!(!r.color);
        let m = face.metrics;
        assert!(r.top >= 0 && r.top + (r.height as i32) <= m.cell_height as i32);
        assert!(r.x >= 0 && r.x + (r.width as i32) <= 2 * m.cell_width as i32 + 1);
    }
}
