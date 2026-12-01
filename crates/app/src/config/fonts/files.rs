//! Font files the app finds by reading them, not through the system's font list: the files the
//! iOS app copied in from Files, and SF Mono's files on iOS, which CoreText doesn't list by
//! family (`docs/ios.md` "Fonts").
//!
//! Each file's name table says its family and style. A style named in the settings picks the face
//! by that style name; with none, the face whose bold and italic match the style, nearest to a
//! regular weight (400) or a bold one (700).

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use skrifa::raw::TableProvider;
use skrifa::string::StringId;
use skrifa::{FontRef, MetadataProvider};

use super::{Slot, Source};

/// Folders [`find`] reads every font file in, besides the built-in files.
static FOLDERS: RwLock<Vec<PathBuf>> = RwLock::new(Vec::new());

/// SF Mono on iOS: the system's monospaced font, in files of its own that CoreText knows by
/// a hidden name. Regular and italic, each with every weight.
#[cfg(target_os = "ios")]
const SF_MONO: &[&str] = &[
    "/System/Library/Fonts/Core/SFUIMono.ttf",
    "/System/Library/Fonts/Core/SFUIMonoItalic.ttf",
];

/// What the settings call SF Mono.
pub const SF_MONO_NAME: &str = "SF Mono";

/// Reads the font files in `folder` too, from now on (the iOS app's imported fonts).
pub fn add_folder(folder: impl Into<PathBuf>) {
    let folder = folder.into();
    let mut folders = FOLDERS.write().unwrap_or_else(PoisonError::into_inner);
    if !folders.contains(&folder) {
        folders.push(folder);
    }
}

/// One face in a file.
#[derive(Clone, Debug)]
pub struct Face {
    pub path: PathBuf,
    pub data: Arc<[u8]>,
    pub index: u32,
    /// The typographic family ("Operator Mono"), else the legacy one.
    pub family: String,
    /// The typographic style ("Book Italic"), else the legacy one.
    pub style: String,
    pub weight: u16,
    pub bold: bool,
    pub italic: bool,
}

/// The faces in the file at `path`, or none if it isn't a font.
pub fn faces(path: &Path) -> Vec<Face> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    faces_in(path, Arc::from(bytes))
}

fn faces_in(path: &Path, data: Arc<[u8]>) -> Vec<Face> {
    let count = match skrifa::raw::FileRef::new(&data) {
        Ok(skrifa::raw::FileRef::Collection(c)) => c.len(),
        Ok(skrifa::raw::FileRef::Font(_)) => 1,
        Err(_) => 0,
    };
    (0..count)
        .filter_map(|index| {
            let font = FontRef::from_index(&data, index).ok()?;
            let name = |ids: [StringId; 2]| {
                ids.iter().find_map(|id| {
                    font.localized_strings(*id)
                        .english_or_first()
                        .map(|s| s.to_string())
                        .filter(|s| !s.trim().is_empty())
                })
            };
            let family = name([StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME])?;
            let style = name([
                StringId::TYPOGRAPHIC_SUBFAMILY_NAME,
                StringId::SUBFAMILY_NAME,
            ])
            .unwrap_or_else(|| "Regular".into());
            let os2 = font.os2().ok();
            let weight = os2.as_ref().map_or(400, |t| t.us_weight_class());
            let selection = os2.as_ref().map_or(0, |t| t.fs_selection().bits());
            let lower = style.to_lowercase();
            Some(Face {
                path: path.to_owned(),
                data: data.clone(),
                index,
                family,
                weight,
                bold: selection & (1 << 5) != 0 || weight >= 600,
                italic: selection & 1 != 0 || lower.contains("italic") || lower.contains("oblique"),
                style,
            })
        })
        .collect()
}

/// Every face in the folders [`add_folder`] named, and SF Mono's on iOS.
fn known() -> Vec<Face> {
    let folders = FOLDERS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let mut paths: Vec<PathBuf> = folders
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| is_font_file(path))
        .collect();
    paths.sort();
    #[cfg_attr(not(target_os = "ios"), expect(unused_mut))]
    let mut found: Vec<Face> = paths.iter().flat_map(|p| faces(p)).collect();
    #[cfg(target_os = "ios")]
    found.extend(SF_MONO.iter().flat_map(|p| {
        faces(Path::new(p)).into_iter().map(|mut face| {
            face.family = SF_MONO_NAME.into();
            face
        })
    }));
    found
}

/// A file name a font has: `.ttf`, `.otf`, `.ttc` or `.otc`.
pub fn is_font_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "ttf" | "otf" | "ttc" | "otc"
        )
    })
}

/// The face `family` draws `slot` with, among the known files: by `style` name when one is
/// given, else by its bold and italic.
pub fn find(family: &str, style: Option<&str>, slot: Slot) -> Option<Source> {
    pick(&known(), family, style, slot)
}

fn pick(faces: &[Face], family: &str, style: Option<&str>, slot: Slot) -> Option<Source> {
    let family = family.trim().to_lowercase();
    let mine = faces.iter().filter(|f| f.family.to_lowercase() == family);
    let face = match style {
        Some(style) => {
            let style = style.trim().to_lowercase();
            mine.into_iter().find(|f| f.style.to_lowercase() == style)
        }
        None => {
            let target: i32 = if slot.bold() { 700 } else { 400 };
            mine.filter(|f| f.bold == slot.bold() && f.italic == slot.italic())
                .min_by_key(|f| (i32::from(f.weight) - target).abs())
        }
    }?;
    Some((face.path.clone(), face.data.clone(), face.index))
}

/// The families of the known font files ([`add_folder`]'s, and SF Mono's on iOS), sorted, each
/// once: what the iOS settings offer.
pub fn families() -> Vec<String> {
    let mut families: Vec<String> = known().into_iter().map(|f| f.family).collect();
    families.sort_by_key(|f| f.to_lowercase());
    families.dedup();
    families
}

/// The family of the font file at `path`: what the settings name once it's picked.
pub fn family_of(path: &Path) -> Option<String> {
    faces(path).into_iter().next().map(|f| f.family)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGULAR: &[u8] = include_bytes!("../../../../../assets/fonts/JetBrainsMono-Variable.ttf");
    const ITALIC: &[u8] =
        include_bytes!("../../../../../assets/fonts/JetBrainsMono-Italic-Variable.ttf");

    fn jetbrains() -> Vec<Face> {
        let mut faces = faces_in(
            Path::new("/f/JetBrainsMono-Variable.ttf"),
            Arc::from(REGULAR),
        );
        faces.extend(faces_in(
            Path::new("/f/JetBrainsMono-Italic-Variable.ttf"),
            Arc::from(ITALIC),
        ));
        faces
    }

    #[test]
    fn a_files_family_and_style_come_from_its_name_table() {
        let faces = jetbrains();
        assert_eq!(faces.len(), 2);
        assert!(
            faces.iter().all(|f| f.family == "JetBrains Mono"),
            "{faces:?}"
        );
        assert!(!faces[0].italic && faces[1].italic);
    }

    #[test]
    fn styles_are_picked_by_their_traits_or_their_name() {
        let faces = jetbrains();
        let path = |slot, style| pick(&faces, "jetbrains mono", style, slot).map(|s| s.0);
        assert_eq!(
            path(Slot::Regular, None),
            Some(PathBuf::from("/f/JetBrainsMono-Variable.ttf"))
        );
        assert_eq!(
            path(Slot::Italic, None),
            Some(PathBuf::from("/f/JetBrainsMono-Italic-Variable.ttf"))
        );
        // No bold file: bold is drawn from the regular face.
        assert_eq!(path(Slot::Bold, None), None);
        assert_eq!(path(Slot::Regular, Some("Nope")), None);
        assert_eq!(pick(&faces, "Other", None, Slot::Regular), None);
    }

    #[test]
    fn only_font_files_are_read() {
        assert!(is_font_file(Path::new("OperatorMono-Book.otf")));
        assert!(is_font_file(Path::new("x.TTC")));
        assert!(!is_font_file(Path::new("notes.txt")));
        assert!(!is_font_file(Path::new("font")));
    }
}
