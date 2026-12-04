use std::sync::Arc;

use rune::{Family, TextStyle};
use skrifa::{FontRef, MetadataProvider};
use terminal::{DesiredSize, FaceError, FaceMetrics, Metrics, Modifier, Modifiers};

use crate::config::fonts;

pub const JETBRAINS_MONO_FAMILY: &str = "JetBrains Mono";

pub const JETBRAINS_MONO: &[u8] =
    include_bytes!("../../../../../assets/fonts/JetBrainsMono-Variable.ttf");
pub const JETBRAINS_MONO_ITALIC: &[u8] =
    include_bytes!("../../../../../assets/fonts/JetBrainsMono-Italic-Variable.ttf");

#[derive(Clone)]
pub struct Font {
    family: &'static str,
    families: &'static str,
    backup: bool,
    regular: Arc<[u8]>,
    index: u32,
    pub points: f32,
    pub modifiers: Modifiers,
    installed: Option<Arc<fonts::Family>>,
}

impl Font {
    pub fn new(faces: &[Arc<[u8]>], points: f32) -> Result<Font, FontError> {
        let regular = faces.first().cloned().ok_or(FontError::NoFaces)?;
        FontRef::new(&regular).map_err(|err| FontError::Face(FaceError::Font(err)))?;
        let mut family = None;
        for face in faces {
            let names = rune::text::add_font(face.clone());
            family = family.or_else(|| names.into_iter().next());
        }
        let family = family.ok_or(FontError::Unregistered)?;
        let family: &'static str = Box::leak(family.into_boxed_str());
        Ok(Font {
            family,
            families: family,
            backup: false,
            regular,
            index: 0,
            points,
            modifiers: Modifiers::default(),
            installed: None,
        })
    }

    pub fn from_family(family: &fonts::Family, points: f32) -> Result<Font, FontError> {
        let backup = Font::jetbrains_mono(points);
        let regular = family.regular();
        FontRef::new(&regular.bytes).map_err(|err| FontError::Face(FaceError::Font(err)))?;
        for face in family.faces.iter().flatten() {
            let names = rune::text::add_font(face.bytes.clone());
            if !names.contains(&family.private) {
                return Err(FontError::Unregistered);
            }
        }
        let private = family.private.replace('"', "");
        let families = format!("\"{private}\", \"{}\"", backup.family);
        Ok(Font {
            family: Box::leak(private.into_boxed_str()),
            families: Box::leak(families.into_boxed_str()),
            backup: true,
            regular: regular.bytes.clone(),
            index: 0,
            points,
            modifiers: Modifiers::default(),
            installed: Some(Arc::new(family.clone())),
        })
    }

    pub fn adjusted(mut self, line_height: f32, cell_width: f32) -> Font {
        let factor = |v: f32| (v != 1.0).then(|| Modifier::Percent(f64::from(v)));
        self.modifiers.cell_height = factor(line_height);
        self.modifiers.cell_width = factor(cell_width);
        self
    }

    pub fn jetbrains_mono(points: f32) -> Font {
        Font::new(
            &[Arc::from(JETBRAINS_MONO), Arc::from(JETBRAINS_MONO_ITALIC)],
            points,
        )
        .expect("the bundled JetBrains Mono registers")
    }

    pub fn family(&self) -> &'static str {
        self.family
    }

    pub fn families(&self) -> &'static str {
        self.families
    }

    pub fn at(&self, scale: f32) -> Result<Face, FontError> {
        let face = FaceMetrics::from_data(
            &self.regular,
            self.index,
            DesiredSize::new(self.points, scale),
        )
        .map_err(FontError::Face)?;
        let metrics = Metrics::with_modifiers(&face, &self.modifiers);
        let font = FontRef::from_index(&self.regular, self.index)
            .map_err(|err| FontError::Face(FaceError::Font(err)))?;
        let charmap = font.charmap();
        let mut latin = [false; 256];
        for (c, covered) in latin.iter_mut().enumerate() {
            *covered = charmap.map(c as u32).is_some();
        }
        Ok(Face {
            family: self.families,
            backup: self.backup,
            index: self.index,
            points: self.points,
            scale,
            metrics,
            advance_px: face.cell_width,
            face_metrics: face,
            latin,
            regular: self.regular.clone(),
            installed: self.installed.clone(),
        })
    }
}

#[derive(Debug)]
pub enum FontError {
    NoFaces,
    Face(FaceError),
    Unregistered,
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::NoFaces => write!(f, "a terminal font needs at least one face"),
            FontError::Face(err) => write!(f, "{err}"),
            FontError::Unregistered => write!(f, "the text system didn't register the font"),
        }
    }
}

impl std::error::Error for FontError {}

pub type FaceKey = (usize, u32, u32, u32, u32);

#[derive(Clone)]
pub struct Face {
    family: &'static str,
    backup: bool,
    index: u32,
    pub points: f32,
    pub scale: f32,
    pub metrics: Metrics,
    pub advance_px: f64,
    pub face_metrics: FaceMetrics,
    latin: [bool; 256],
    regular: Arc<[u8]>,
    installed: Option<Arc<fonts::Family>>,
}

impl Face {
    pub fn cell_pt(&self) -> (f32, f32) {
        (
            self.metrics.cell_width as f32 / self.scale,
            self.metrics.cell_height as f32 / self.scale,
        )
    }

    pub fn style(&self) -> TextStyle {
        let (cell_w, cell_h) = self.cell_pt();
        let advance = (self.advance_px / f64::from(self.scale)) as f32;
        TextStyle::new(self.text_points(), 400.0)
            .family(Family::Named(self.family))
            .lh(cell_h)
            .tracking(cell_w - advance)
            .features("'calt' 0, 'liga' 0")
    }

    pub fn covers(&self, c: char) -> bool {
        match self.latin.get(c as usize) {
            Some(&covered) => covered,
            None => FontRef::from_index(&self.regular, self.index)
                .map(|font| font.charmap().map(c).is_some())
                .unwrap_or(false),
        }
    }

    pub fn families(&self) -> &'static str {
        self.family
    }

    pub fn installed(&self) -> Option<&Arc<fonts::Family>> {
        self.installed.as_ref()
    }

    pub fn families_with(&self, family: &str) -> String {
        if self.backup {
            format!(
                "\"{}\", \"{JETBRAINS_MONO_FAMILY}\"",
                family.replace('"', "")
            )
        } else {
            family.to_owned()
        }
    }

    pub fn drawn_from(&self, families: &'static str) -> Face {
        Face {
            family: families,
            ..self.clone()
        }
    }

    pub fn backup(&self) -> Option<&'static [u8]> {
        self.backup.then_some(JETBRAINS_MONO)
    }

    pub fn regular_data(&self) -> &Arc<[u8]> {
        &self.regular
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn pixels(&self) -> f64 {
        f64::from(DesiredSize::new(self.points, self.scale).pixels())
    }

    pub fn text_points(&self) -> f32 {
        (self.pixels() / f64::from(self.scale)) as f32
    }

    pub fn key(&self) -> FaceKey {
        (
            self.family.as_ptr() as usize,
            self.points.to_bits(),
            self.scale.to_bits(),
            self.metrics.cell_width,
            self.metrics.cell_height,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_family_registers_under_its_private_name_with_jetbrains_mono_behind_it() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../terminal/tests/fonts/GeistMono-Variable.ttf");
        let data = Arc::from(std::fs::read(&path).unwrap());
        let family =
            fonts::Family::from_faces("Geist Mono", [Some((path, data, 0)), None, None, None])
                .expect("the test font");
        let font = Font::from_family(&family, 17.0).unwrap();
        assert_eq!(font.family(), family.private);
        assert_eq!(
            font.families(),
            format!("\"{}\", \"JetBrains Mono\"", family.private)
        );
        assert_eq!(font.points, 17.0);
        assert_eq!(Font::jetbrains_mono(14.0).families(), JETBRAINS_MONO_FAMILY);
    }

    #[test]
    fn line_height_and_cell_width_scale_the_cell() {
        let plain = Font::jetbrains_mono(14.0).at(2.0).unwrap().metrics;
        let same = Font::jetbrains_mono(14.0)
            .adjusted(1.0, 1.0)
            .at(2.0)
            .unwrap()
            .metrics;
        assert_eq!(same, plain, "1 leaves the cell as the face makes it");
        let face = Font::jetbrains_mono(14.0)
            .adjusted(1.5, 1.2)
            .at(2.0)
            .unwrap();
        let m = face.metrics;
        assert_eq!(
            m.cell_height,
            (f64::from(plain.cell_height) * 1.5).round() as u32
        );
        assert_eq!(
            m.cell_width,
            (f64::from(plain.cell_width) * f64::from(1.2f32)).round() as u32
        );
        assert_ne!(
            face.key(),
            Font::jetbrains_mono(14.0).at(2.0).unwrap().key()
        );
    }
}
