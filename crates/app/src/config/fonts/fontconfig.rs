use std::ffi::{CStr, CString, c_char, c_int};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{LazyLock, Mutex};

use fontconfig_sys::constants::{
    FC_CHARSET, FC_FAMILY, FC_FILE, FC_INDEX, FC_LANG, FC_MONO, FC_SIZE, FC_SLANT, FC_SLANT_ITALIC,
    FC_SLANT_ROMAN, FC_SPACING, FC_STYLE, FC_WEIGHT, FC_WEIGHT_BOLD,
};
use fontconfig_sys::statics::LIB_RESULT;
use fontconfig_sys::{Fc, FcConfig, FcLangEqual, FcMatchPattern, FcPattern, FcResultMatch};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Query<'a> {
    pub family: &'a str,
    pub style: Option<&'a str>,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fallback {
    pub file: PathBuf,
    pub index: u32,
    pub emoji: bool,
}

pub struct Fontconfig {
    lib: &'static Fc,
    config: *mut FcConfig,
}

unsafe impl Send for Fontconfig {}

impl Fontconfig {
    pub fn system() -> Option<&'static Mutex<Fontconfig>> {
        static SYSTEM: LazyLock<Option<Mutex<Fontconfig>>> = LazyLock::new(|| {
            let lib = LIB_RESULT.as_ref().ok()?;
            let ready = unsafe { (lib.FcInit)() } != 0;
            ready.then(|| {
                Mutex::new(Fontconfig {
                    lib,
                    config: ptr::null_mut(),
                })
            })
        });
        SYSTEM.as_ref()
    }

    pub fn of_dir(dir: &Path) -> Option<Fontconfig> {
        let lib = LIB_RESULT.as_ref().ok()?;
        let dir = CString::new(dir.as_os_str().as_bytes()).ok()?;
        unsafe {
            let config = (lib.FcConfigCreate)();
            if config.is_null() {
                return None;
            }
            let made = Fontconfig { lib, config };
            let added = (lib.FcConfigAppFontAddDir)(config, dir.as_ptr().cast()) != 0;
            added.then_some(made)
        }
    }

    pub fn discover(&self, query: &Query) -> Option<(PathBuf, u32)> {
        let lib = self.lib;
        let family = CString::new(query.family).ok()?;
        let style = query.style.map(CString::new).transpose().ok()?;
        unsafe {
            if self.config.is_null() && (lib.FcConfigUptoDate)(ptr::null_mut()) == 0 {
                (lib.FcInitReinitialize)();
            }
            let pattern = (lib.FcPatternCreate)();
            if pattern.is_null() {
                return None;
            }
            let add_string = |key: &CStr, value: &CStr| {
                (lib.FcPatternAddString)(pattern, key.as_ptr(), value.as_ptr().cast());
            };
            let add_int = |key: &CStr, value: c_int| {
                (lib.FcPatternAddInteger)(pattern, key.as_ptr(), value);
            };
            add_string(FC_FAMILY, &family);
            if let Some(style) = &style {
                add_string(FC_STYLE, style);
            }
            if query.bold {
                add_int(FC_WEIGHT, FC_WEIGHT_BOLD);
            }
            if query.italic {
                add_int(FC_SLANT, FC_SLANT_ITALIC);
            }
            add_int(FC_SPACING, FC_MONO);
            (lib.FcConfigSubstitute)(self.config, pattern, FcMatchPattern);
            (lib.FcDefaultSubstitute)(pattern);
            let mut result = 0;
            let set = (lib.FcFontSort)(self.config, pattern, 0, ptr::null_mut(), &mut result);
            (lib.FcPatternDestroy)(pattern);
            if set.is_null() {
                return None;
            }
            let fonts: &[*mut FcPattern] = match (*set).fonts.is_null() {
                false if result == FcResultMatch => {
                    std::slice::from_raw_parts((*set).fonts, (*set).nfont.max(0) as usize)
                }
                _ => &[],
            };
            let found = fonts
                .iter()
                .find(|&&font| {
                    let face = |key| self.strings(font, key);
                    let traits = || {
                        let weight = integer(lib, font, FC_WEIGHT);
                        let slant = integer(lib, font, FC_SLANT);
                        (!query.bold || weight.is_some_and(|w| w >= FC_WEIGHT_BOLD))
                            && (!query.italic || slant.is_some_and(|s| s != FC_SLANT_ROMAN))
                    };
                    index(lib, font).is_some_and(|i| i <= 0xFFFF)
                        && face(FC_FAMILY).iter().any(|f| same_family(f, query.family))
                        && match query.style {
                            Some(style) => {
                                face(FC_STYLE).iter().any(|s| s.eq_ignore_ascii_case(style))
                            }
                            None => traits(),
                        }
                })
                .and_then(|&font| {
                    let file = self.strings(font, FC_FILE).into_iter().next()?;
                    Some((PathBuf::from(file), index(lib, font)? as u32))
                });
            (lib.FcFontSetDestroy)(set);
            found
        }
    }

    pub fn fallbacks(&self, c: char, points: f64, limit: usize) -> Vec<Fallback> {
        let lib = self.lib;
        let mut found = Vec::new();
        unsafe {
            let pattern = (lib.FcPatternCreate)();
            if pattern.is_null() {
                return found;
            }
            let chars = (lib.FcCharSetCreate)();
            if !chars.is_null() {
                (lib.FcCharSetAddChar)(chars, c as u32);
                (lib.FcPatternAddCharSet)(pattern, FC_CHARSET.as_ptr(), chars);
                (lib.FcCharSetDestroy)(chars);
            }
            (lib.FcPatternAddInteger)(pattern, FC_SIZE.as_ptr(), points.round() as c_int);
            (lib.FcPatternAddInteger)(pattern, FC_SPACING.as_ptr(), FC_MONO);
            (lib.FcConfigSubstitute)(self.config, pattern, FcMatchPattern);
            (lib.FcDefaultSubstitute)(pattern);
            let mut result = 0;
            let set = (lib.FcFontSort)(self.config, pattern, 0, ptr::null_mut(), &mut result);
            (lib.FcPatternDestroy)(pattern);
            if set.is_null() {
                return found;
            }
            let fonts: &[*mut FcPattern] = match (*set).fonts.is_null() {
                false if result == FcResultMatch => {
                    std::slice::from_raw_parts((*set).fonts, (*set).nfont.max(0) as usize)
                }
                _ => &[],
            };
            for &font in fonts {
                if found.len() == limit {
                    break;
                }
                let mut has: *mut fontconfig_sys::FcCharSet = ptr::null_mut();
                let covers = (lib.FcPatternGetCharSet)(font, FC_CHARSET.as_ptr(), 0, &mut has)
                    == FcResultMatch
                    && !has.is_null()
                    && (lib.FcCharSetHasChar)(has, c as u32) != 0;
                let Some(index) = index(lib, font).filter(|&i| i <= 0xFFFF) else {
                    continue;
                };
                if !covers {
                    continue;
                }
                let mut langs: *mut fontconfig_sys::FcLangSet = ptr::null_mut();
                let emoji = (lib.FcPatternGetLangSet)(font, FC_LANG.as_ptr(), 0, &mut langs)
                    == FcResultMatch
                    && !langs.is_null()
                    && (lib.FcLangSetHasLang)(langs, c"und-zsye".as_ptr().cast()) == FcLangEqual;
                if let Some(file) = self.strings(font, FC_FILE).into_iter().next() {
                    found.push(Fallback {
                        file: PathBuf::from(file),
                        index: index as u32,
                        emoji,
                    });
                }
            }
            (lib.FcFontSetDestroy)(set);
        }
        found
    }

    unsafe fn strings(&self, font: *mut FcPattern, key: &CStr) -> Vec<String> {
        let mut values = Vec::new();
        for n in 0.. {
            let mut value: *mut u8 = ptr::null_mut();
            let got = unsafe { (self.lib.FcPatternGetString)(font, key.as_ptr(), n, &mut value) };
            if got != FcResultMatch || value.is_null() {
                break;
            }
            let text = unsafe { CStr::from_ptr(value as *const c_char) };
            values.push(text.to_string_lossy().into_owned());
        }
        values
    }
}

impl Drop for Fontconfig {
    fn drop(&mut self) {
        if !self.config.is_null() {
            unsafe { (self.lib.FcConfigDestroy)(self.config) };
        }
    }
}

unsafe fn index(lib: &Fc, font: *mut FcPattern) -> Option<c_int> {
    unsafe { integer(lib, font, FC_INDEX) }.filter(|&index| index >= 0)
}

unsafe fn integer(lib: &Fc, font: *mut FcPattern, key: &CStr) -> Option<c_int> {
    let mut value = 0;
    let got = unsafe { (lib.FcPatternGetInteger)(font, key.as_ptr(), 0, &mut value) };
    (got == FcResultMatch).then_some(value)
}

fn same_family(a: &str, b: &str) -> bool {
    let squeeze = |s: &str| {
        s.chars()
            .filter(|c| *c != ' ')
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    squeeze(a) == squeeze(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(test: &str) -> Option<(Fontconfig, PathBuf)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let dir = std::env::temp_dir().join(format!("hf-fontconfig-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for file in [
            "crates/font-shift/tests/fonts/SourceCodePro-Regular.otf",
            "assets/fonts/SymbolsNerdFont-Regular.ttf",
        ] {
            let from = root.join(file);
            std::fs::copy(&from, dir.join(from.file_name().unwrap())).unwrap();
        }
        let Some(fc) = Fontconfig::of_dir(&dir) else {
            eprintln!("skipping: no libfontconfig");
            return None;
        };
        Some((fc, dir))
    }

    #[test]
    fn fallbacks_are_the_faces_that_have_the_character() {
        let Some((fc, dir)) = fixture("fallbacks") else {
            return;
        };
        let found = fc.fallbacks('\u{f015}', 14.0, 4);
        let names: Vec<_> = found
            .iter()
            .map(|f| {
                (
                    f.file.file_name().unwrap().to_string_lossy().into_owned(),
                    f.index,
                    f.emoji,
                )
            })
            .collect();
        assert_eq!(
            names,
            [("SymbolsNerdFont-Regular.ttf".to_owned(), 0, false)]
        );
        assert!(fc.fallbacks('\u{10FFFD}', 14.0, 4).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    fn query(family: &str) -> Query<'_> {
        Query {
            family,
            ..Query::default()
        }
    }

    fn file_of(found: Option<(PathBuf, u32)>) -> Option<String> {
        found.map(|(path, index)| {
            assert_eq!(index, 0);
            path.file_name().unwrap().to_string_lossy().into_owned()
        })
    }

    #[test]
    fn a_family_is_found_by_any_spelling_and_a_missing_one_nowhere() {
        let Some((fc, dir)) = fixture("spelling") else {
            return;
        };
        let source = Some("SourceCodePro-Regular.otf".to_owned());
        assert_eq!(file_of(fc.discover(&query("Source Code Pro"))), source);
        assert_eq!(file_of(fc.discover(&query("source code  PRO"))), source);
        assert_eq!(
            file_of(fc.discover(&query("No Such Family Anywhere"))),
            None
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_traits_and_a_style_name_must_match() {
        let Some((fc, dir)) = fixture("traits") else {
            return;
        };
        let source = Some("SourceCodePro-Regular.otf".to_owned());
        assert_eq!(file_of(fc.discover(&query("Source Code Pro"))), source);
        for (bold, italic) in [(true, false), (false, true), (true, true)] {
            let styled = Query {
                bold,
                italic,
                ..query("Source Code Pro")
            };
            assert_eq!(file_of(fc.discover(&styled)), None, "{styled:?}");
        }
        let named = |style| Query {
            style: Some(style),
            ..query("Source Code Pro")
        };
        assert_eq!(file_of(fc.discover(&named("regular"))), source);
        assert_eq!(file_of(fc.discover(&named("Heavy"))), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn family_names_compare_blanks_and_case_aside() {
        assert!(same_family("Operator Mono", "operatormono"));
        assert!(same_family("JetBrains Mono", "JETBRAINS MONO"));
        assert!(!same_family("Operator Mono", "Operator Mono Book"));
    }
}
