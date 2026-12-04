pub mod files;
#[cfg(target_os = "linux")]
pub mod fontconfig;
pub mod sfnt;

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Slot {
    pub const ALL: [Slot; 4] = [Slot::Regular, Slot::Bold, Slot::Italic, Slot::BoldItalic];

    pub fn bold(self) -> bool {
        matches!(self, Slot::Bold | Slot::BoldItalic)
    }

    pub fn italic(self) -> bool {
        matches!(self, Slot::Italic | Slot::BoldItalic)
    }

    pub fn key(self) -> &'static str {
        match self {
            Slot::Regular => "font_style",
            Slot::Bold => "font_style_bold",
            Slot::Italic => "font_style_italic",
            Slot::BoldItalic => "font_style_bold_italic",
        }
    }
}

pub type Source = (PathBuf, Arc<[u8]>, u32);

#[derive(Clone, Debug, PartialEq)]
pub struct FaceFile {
    pub path: PathBuf,
    pub postscript: String,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub name: String,
    pub private: String,
    pub faces: [Option<FaceFile>; 4],
}

impl Family {
    pub fn from_faces(name: &str, faces: [Option<Source>; 4]) -> Option<Family> {
        faces[0].as_ref()?;
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        faces.hash(&mut hasher);
        let private = format!("{name} herdr-frontend {:016x}", hasher.finish());
        let mut made: [Option<FaceFile>; 4] = Default::default();
        for (slot, (face, out)) in Slot::ALL.into_iter().zip(faces.iter().zip(&mut made)) {
            let Some((path, data, index)) = face else {
                continue;
            };
            let postscript = postscript(data, *index).unwrap_or_default();
            let bytes = sfnt::private_face(data, *index, &private, slot.bold(), slot.italic())?;
            *out = Some(FaceFile {
                path: path.clone(),
                postscript,
                bytes: Arc::from(bytes),
            });
        }
        Some(Family {
            name: name.to_owned(),
            private,
            faces: made,
        })
    }

    pub fn regular(&self) -> &FaceFile {
        self.faces[0]
            .as_ref()
            .expect("a family has its regular face")
    }

    pub fn face(&self, slot: Slot) -> Option<&FaceFile> {
        self.faces[slot as usize].as_ref()
    }
}

fn postscript(data: &[u8], index: u32) -> Option<String> {
    use skrifa::MetadataProvider;
    let font = skrifa::FontRef::from_index(data, index).ok()?;
    let name = font
        .localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME)
        .english_or_first()?;
    Some(name.to_string())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub family: Option<Family>,
    pub unmatched: Vec<Slot>,
}

pub fn find(family: &str, styles: [Option<&str>; 4]) -> Found {
    let family = family.trim();
    let mut unmatched = Vec::new();
    let mut faces: [Option<Source>; 4] = Default::default();
    for (slot, out) in Slot::ALL.into_iter().zip(&mut faces) {
        let style = styles[slot as usize].map(str::trim);
        *out = files::find(family, style, slot).or_else(|| discover(family, style, slot));
        if out.is_none() && style.is_some() {
            unmatched.push(slot);
        }
    }
    Found {
        family: Family::from_faces(family, faces),
        unmatched,
    }
}

#[cfg(target_vendor = "apple")]
fn discover(family: &str, style: Option<&str>, slot: Slot) -> Option<Source> {
    use crate::view::terminal::glyph::discovery::{self, Descriptor};
    let want = Descriptor {
        family: Some(family),
        style,
        bold: style.is_none() && slot.bold(),
        italic: style.is_none() && slot.italic(),
        ..Descriptor::default()
    };
    let (descriptor, font) = discovery::discover(&want).into_iter().next()?;
    let (path, name) = unsafe {
        let url = descriptor.attribute(objc2_core_text::kCTFontURLAttribute)?;
        let url = url.downcast::<objc2_core_foundation::CFURL>().ok()?;
        (url.to_file_path()?, font.post_script_name().to_string())
    };
    let data: Arc<[u8]> = Arc::from(std::fs::read(&path).ok()?);
    let index = (0..face_count(&data)).find(|&i| postscript(&data, i).as_deref() == Some(&name))?;
    Some((path, data, index))
}

#[cfg(target_os = "linux")]
fn discover(family: &str, style: Option<&str>, slot: Slot) -> Option<Source> {
    let query = fontconfig::Query {
        family,
        style,
        bold: style.is_none() && slot.bold(),
        italic: style.is_none() && slot.italic(),
    };
    let (path, index) = fontconfig::Fontconfig::system()?
        .lock()
        .ok()?
        .discover(&query)?;
    let data: Arc<[u8]> = Arc::from(std::fs::read(&path).ok()?);
    Some((path, data, index))
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
fn discover(_: &str, _: Option<&str>, _: Slot) -> Option<Source> {
    None
}

#[cfg(target_vendor = "apple")]
fn face_count(data: &[u8]) -> u32 {
    match skrifa::raw::FileRef::new(data) {
        Ok(skrifa::raw::FileRef::Collection(c)) => c.len(),
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn file(path: &str) -> Source {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let data = Arc::from(std::fs::read(&path).unwrap());
        (path, data, 0)
    }

    #[test]
    fn a_family_needs_its_regular_face_and_names_itself_by_its_faces() {
        let regular = file("../../assets/fonts/JetBrainsMono-Variable.ttf");
        let italic = file("../../assets/fonts/JetBrainsMono-Italic-Variable.ttf");
        assert!(Family::from_faces("Mono", [None, None, Some(italic.clone()), None]).is_none());
        let both =
            Family::from_faces("Mono", [Some(regular.clone()), None, Some(italic), None]).unwrap();
        assert_eq!(both.regular().postscript, "JetBrainsMono-Regular");
        assert_eq!(
            both.face(Slot::Italic).map(|f| f.postscript.as_str()),
            Some("JetBrainsMono-Italic")
        );
        assert!(both.face(Slot::Bold).is_none());
        let alone = Family::from_faces("Mono", [Some(regular), None, None, None]).unwrap();
        assert!(both.private.starts_with("Mono herdr-frontend "));
        assert_ne!(both.private, alone.private);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn menlo_is_found_by_traits_and_a_missing_family_isnt() {
        let found = find("Menlo", [None; 4]);
        let family = found.family.expect("Menlo ships with macOS");
        let names: Vec<&str> = Slot::ALL
            .iter()
            .map(|s| family.face(*s).unwrap().postscript.as_str())
            .collect();
        assert_eq!(
            names,
            [
                "Menlo-Regular",
                "Menlo-Bold",
                "Menlo-Italic",
                "Menlo-BoldItalic"
            ]
        );
        assert!(found.unmatched.is_empty());
        assert!(
            family
                .faces
                .iter()
                .flatten()
                .all(|f| !f.bytes.starts_with(b"ttcf"))
        );

        let none = find("No Such Family Anywhere", [None; 4]);
        assert!(none.family.is_none());
        let styled = find("Menlo", [None, Some("Heavy"), None, None]);
        assert_eq!(styled.unmatched, [Slot::Bold]);
        assert!(styled.family.unwrap().face(Slot::Bold).is_none());
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn operator_mono_is_book_and_bold_by_style_name() {
        let settings = super::super::settings::Settings::default();
        let found = find(&settings.font, settings.font_styles());
        let Some(family) = found.family else {
            eprintln!("skipping: Operator Mono isn't installed");
            return;
        };
        let names: Vec<&str> = Slot::ALL
            .iter()
            .map(|s| family.face(*s).map_or("", |f| f.postscript.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                "OperatorMono-Book",
                "OperatorMono-Bold",
                "OperatorMono-BookItalic",
                "OperatorMono-BoldItalic"
            ]
        );
        assert!(found.unmatched.is_empty());
    }
}
