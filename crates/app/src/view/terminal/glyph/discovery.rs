use objc2_core_foundation::{
    CFArray, CFCharacterSet, CFData, CFDictionary, CFNumber, CFRange, CFRetained, CFString, CFType,
};
use objc2_core_text::{
    CTFont, CTFontCollection, CTFontDescriptor, CTFontSymbolicTraits, CTFontTableOptions,
    kCTFontCharacterSetAttribute, kCTFontFamilyNameAttribute, kCTFontSizeAttribute,
    kCTFontStyleNameAttribute, kCTFontSymbolicTrait, kCTFontTableHead, kCTFontTableOS2,
    kCTFontTraitsAttribute, kCTFontVariationAttribute, kCTFontVariationAxesAttribute,
    kCTFontVariationAxisDefaultValueKey, kCTFontVariationAxisIdentifierKey,
    kCTFontVariationAxisNameKey,
};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Descriptor<'a> {
    pub family: Option<&'a str>,
    pub style: Option<&'a str>,
    pub codepoint: Option<char>,
    pub size: f64,
    pub bold: bool,
    pub italic: bool,
}

fn is_han(c: char) -> bool {
    ('\u{4E00}'..='\u{9FFF}').contains(&c)
}

pub(super) fn candidates(primary: &CTFont, c: char, points: f64) -> Vec<CFRetained<CTFont>> {
    if !is_han(c) {
        let matched = matching(c, points);
        if !matched.is_empty() {
            return matched;
        }
    }
    for_string(primary, c).into_iter().collect()
}

fn for_string(primary: &CTFont, c: char) -> Option<CFRetained<CTFont>> {
    let text = CFString::from_str(&c.to_string());
    let len = c.len_utf16() as isize;
    let found = unsafe { primary.for_string(&text, CFRange::new(0, len)) };
    let name = unsafe { found.post_script_name() }.to_string();
    (name != "LastResort").then_some(found)
}

fn matching(c: char, points: f64) -> Vec<CFRetained<CTFont>> {
    let want = Descriptor {
        codepoint: Some(c),
        size: points,
        ..Descriptor::default()
    };
    discover(&want).into_iter().map(|(_, f)| f).collect()
}

pub fn discover(want: &Descriptor) -> Vec<(CFRetained<CTFontDescriptor>, CFRetained<CTFont>)> {
    unsafe {
        let mut keys: Vec<&CFString> = Vec::new();
        let mut values: Vec<CFRetained<CFType>> = Vec::new();
        if let Some(family) = want.family {
            keys.push(kCTFontFamilyNameAttribute);
            values.push(CFString::from_str(family).into());
        }
        if let Some(style) = want.style {
            keys.push(kCTFontStyleNameAttribute);
            values.push(CFString::from_str(style).into());
        }
        if let Some(c) = want.codepoint {
            let Some(set) =
                CFCharacterSet::with_characters_in_range(None, CFRange::new(c as isize, 1))
            else {
                return Vec::new();
            };
            keys.push(kCTFontCharacterSetAttribute);
            values.push(set.into());
        }
        if want.size > 0.0 {
            keys.push(kCTFontSizeAttribute);
            values.push(CFNumber::new_i32(want.size.round() as i32).into());
        }
        let mut traits = CTFontSymbolicTraits(0);
        if want.bold {
            traits |= CTFontSymbolicTraits::TraitBold;
        }
        if want.italic {
            traits |= CTFontSymbolicTraits::TraitItalic;
        }
        if traits.0 != 0 {
            let symbolic = CFNumber::new_i32(traits.0 as i32);
            let dict = CFDictionary::<CFString, CFType>::from_slices(
                &[kCTFontSymbolicTrait],
                &[&*symbolic as &CFType],
            );
            keys.push(kCTFontTraitsAttribute);
            values.push(CFRetained::cast_unchecked::<CFType>(dict));
        }
        let values: Vec<&CFType> = values.iter().map(|v| &**v).collect();
        let attributes = CFDictionary::<CFString, CFType>::from_slices(&keys, &values);
        let descriptor = CTFontDescriptor::with_attributes(attributes.as_opaque());
        let query = CFArray::<CTFontDescriptor>::from_objects(&[&*descriptor]);
        let collection = CTFontCollection::with_font_descriptors(Some(query.as_opaque()), None);
        let Some(list) = collection.matching_font_descriptors() else {
            return Vec::new();
        };
        let list = CFRetained::cast_unchecked::<CFArray<CTFontDescriptor>>(list);
        let mut scored: Vec<(u32, CFRetained<CTFontDescriptor>, CFRetained<CTFont>)> = list
            .iter()
            .map(|d| {
                let font = CTFont::with_font_descriptor(&d, 12.0, std::ptr::null());
                (score(want, &d, &font), d, font)
            })
            .collect();
        scored.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
        scored.into_iter().map(|(_, d, f)| (d, f)).collect()
    }
}

fn desired_styles(want: &Descriptor) -> Vec<String> {
    if let Some(style) = want.style {
        return vec![style.to_lowercase()];
    }
    let names: &[&str] = match (want.bold, want.italic) {
        (true, true) => &["bold italic", "bold", "italic", "oblique"],
        (true, false) => &["bold", "upright"],
        (false, true) => &["italic", "regular", "oblique"],
        (false, false) => &["regular", "upright"],
    };
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn score(want: &Descriptor, descriptor: &CTFontDescriptor, font: &CTFont) -> u32 {
    let (glyphs, traits, style) = unsafe {
        (
            font.glyph_count(),
            descriptor.attribute(kCTFontTraitsAttribute),
            descriptor.attribute(kCTFontStyleNameAttribute),
        )
    };
    let glyph_count = u32::try_from(glyphs).unwrap_or(0).min(u32::from(u16::MAX));
    let has = want
        .codepoint
        .is_some_and(|c| super::coretext::glyph(font, c).is_some());
    let symbolic = traits
        .and_then(|t| t.downcast::<CFDictionary>().ok())
        .and_then(|t| {
            let t = unsafe { CFRetained::cast_unchecked::<CFDictionary<CFString, CFType>>(t) };
            t.get(unsafe { kCTFontSymbolicTrait })
        })
        .and_then(|n| n.downcast::<CFNumber>().ok())
        .and_then(|n| n.as_i64())
        .map_or(CTFontSymbolicTraits(0), |n| CTFontSymbolicTraits(n as u32));
    let monospace = symbolic.contains(CTFontSymbolicTraits::TraitMonoSpace);
    let (bold, italic) = bold_italic(font, symbolic);
    let style = style
        .and_then(|s| s.downcast::<CFString>().ok())
        .map(|s| s.to_string().to_lowercase())
        .unwrap_or_default();
    let desired = desired_styles(want);
    let exact = style == desired[0];
    let mut fuzzy = style.len();
    for s in &desired {
        if style.contains(s.as_str()) {
            fuzzy = fuzzy.saturating_sub(s.len());
        }
    }
    let fuzzy = 255u32.saturating_sub(u32::try_from(fuzzy).unwrap_or(u32::MAX));
    glyph_count
        | fuzzy << 16
        | u32::from(want.bold == bold) << 24
        | u32::from(want.italic == italic) << 25
        | u32::from(exact) << 26
        | u32::from(monospace) << 27
        | u32::from(has) << 28
}

fn bold_italic(font: &CTFont, symbolic: CTFontSymbolicTraits) -> (bool, bool) {
    let mut bold = symbolic.contains(CTFontSymbolicTraits::TraitBold);
    let mut italic = symbolic.contains(CTFontSymbolicTraits::TraitItalic);
    let table = |tag| unsafe { font.table(tag, CTFontTableOptions(0)) }.map(|d| CFData::to_vec(&d));
    let be16 = |t: &[u8], at: usize| t.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    if let Some(mac_style) = table(kCTFontTableHead).and_then(|t| be16(&t, 44)) {
        bold |= mac_style & 1 != 0;
        italic |= mac_style & 2 != 0;
    }
    if let Some(selection) = table(kCTFontTableOS2).and_then(|t| be16(&t, 62)) {
        italic |= selection & 1 != 0;
        bold |= selection & (1 << 5) != 0;
    }
    unsafe {
        let axes = font
            .attribute(kCTFontVariationAxesAttribute)
            .and_then(|a| a.downcast::<CFArray>().ok());
        let values = font
            .attribute(kCTFontVariationAttribute)
            .and_then(|v| v.downcast::<CFDictionary>().ok());
        if let (Some(axes), Some(values)) = (axes, values) {
            let axes = CFRetained::cast_unchecked::<CFArray<CFDictionary<CFString, CFType>>>(axes);
            let values = CFRetained::cast_unchecked::<CFDictionary<CFNumber, CFNumber>>(values);
            let mut ital_seen = false;
            for axis in axes.iter() {
                let number =
                    |key: &CFString| axis.get(key).and_then(|n| n.downcast::<CFNumber>().ok());
                let name = axis
                    .get(kCTFontVariationAxisNameKey)
                    .and_then(|n| n.downcast::<CFString>().ok())
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                let default = number(kCTFontVariationAxisDefaultValueKey)
                    .and_then(|n| n.as_f64())
                    .unwrap_or(0.0);
                let value = number(kCTFontVariationAxisIdentifierKey)
                    .and_then(|id| values.get(&id))
                    .and_then(|n| n.as_f64())
                    .unwrap_or(default);
                match name.as_str() {
                    "wght" => bold = value > 600.0,
                    "ital" => {
                        italic = value > 0.5;
                        ital_seen = true;
                    }
                    "slnt" if !ital_seen => italic = value <= -5.0,
                    _ => {}
                }
            }
        }
    }
    (bold, italic)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn primary() -> CFRetained<CTFont> {
        let name = CFString::from_static_str("Menlo-Regular");
        unsafe { CTFont::with_name(&name, 14.0, std::ptr::null()) }
    }

    #[test]
    fn the_first_candidate_has_the_character() {
        for c in ['の', '한', 'Ω', '日'] {
            let found = candidates(&primary(), c, 14.0);
            let first = found.first().unwrap_or_else(|| panic!("no face for {c}"));
            assert!(super::super::coretext::glyph(first, c).is_some(), "{c}");
        }
    }

    #[test]
    fn han_takes_coretexts_fallback_alone() {
        assert_eq!(candidates(&primary(), '日', 14.0).len(), 1);
    }

    #[test]
    fn a_regular_face_outscores_a_bold_one_of_the_same_font() {
        let regular = CFString::from_static_str("Menlo-Regular");
        let bold = CFString::from_static_str("Menlo-Bold");
        let want = Descriptor {
            codepoint: Some('a'),
            ..Descriptor::default()
        };
        let (r, b) = unsafe {
            let r = CTFont::with_name(&regular, 12.0, std::ptr::null());
            let b = CTFont::with_name(&bold, 12.0, std::ptr::null());
            (
                score(&want, &r.font_descriptor(), &r),
                score(&want, &b.font_descriptor(), &b),
            )
        };
        assert!(r > b, "{r:x} {b:x}");
    }

    fn names(want: &Descriptor) -> Vec<String> {
        discover(want)
            .iter()
            .map(|(_, f)| unsafe { f.post_script_name() }.to_string())
            .collect()
    }

    #[test]
    fn a_family_is_found_by_traits_or_by_style_name() {
        let menlo = |style, bold, italic| Descriptor {
            family: Some("Menlo"),
            style,
            bold,
            italic,
            ..Descriptor::default()
        };
        assert_eq!(names(&menlo(None, false, false))[0], "Menlo-Regular");
        assert_eq!(names(&menlo(None, true, false))[0], "Menlo-Bold");
        assert_eq!(names(&menlo(None, false, true))[0], "Menlo-Italic");
        assert_eq!(names(&menlo(None, true, true))[0], "Menlo-BoldItalic");
        assert_eq!(
            names(&menlo(Some("Bold Italic"), false, false)),
            ["Menlo-BoldItalic"]
        );
        assert!(names(&menlo(Some("Book"), false, false)).is_empty());
        assert!(
            names(&Descriptor {
                family: Some("No Such Family Anywhere"),
                ..Descriptor::default()
            })
            .is_empty()
        );
    }
}
