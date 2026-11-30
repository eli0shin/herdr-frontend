//! Font fallback and rasterizing as Ghostty's FreeType face does on Linux
//! (`ghostty:src/font/face/freetype.zig` `renderGlyph` and `getGlyphSize`,
//! `font/SharedGridSet.zig`, `font/CodepointResolver.zig`, `font/discovery.zig` `Fontconfig`,
//! `font/Collection.zig` `scaleFactor`, at `v1.3.1`), with skrifa's outlines and bitmap strikes
//! and an exact-area rasterizer ([`super::coverage`]) where Ghostty has FreeType.
//!
//! - **Faces.** The terminal font, then the JetBrains Mono backup behind another terminal font
//!   (resized by its ideograph width), the Symbols Nerd Font, the color emoji font and the text
//!   one, then the faces fontconfig finds for a character (`discoverFallback`), resized as the
//!   backup is. Ghostty embeds Noto Color Emoji and Noto Emoji on Linux. The text one is embedded
//!   here too ([`NOTO_EMOJI`]); the color one is the installed Noto Color Emoji, found by family,
//!   which draws as Ghostty's does and spares the binary its 10 MB.
//! - **Outlines.** A glyph its constraint moves or sizes is loaded unhinted, since hinting would be
//!   undone by the move (`glyphLoadFlags`); any other is hinted as Ghostty's default
//!   `freetype-load-flags` hint it, light: CFF fonts by their own hinter, the rest autohinted. Its
//!   points are scaled and moved to the constrained box, centered by whole pixels in a cell
//!   wider than the face, and rasterized.
//! - **Color glyphs.** A bitmap strike's glyph (Noto Color Emoji's PNGs) is quantized to whole
//!   pixels, resized to its box as `stbir_resize_uint8` resizes it (Mitchell down, Catmull-Rom
//!   up, premultiplied), and handed over with the darker edges Ghostty's shader gives them.

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::path::{Path as FilePath, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use skrifa::bitmap::{BitmapData, BitmapStrikes};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{
    DrawSettings, Engine, HintingInstance, HintingOptions, OutlineGlyphCollection,
    OutlineGlyphFormat, OutlinePen, SmoothMode, Target,
};
use skrifa::raw::TableProvider;
use skrifa::{FontRef, GlyphId, MetadataProvider, Tag};
use terminal::{DesiredSize, Metrics};

use super::constraint::{self, Constraint, GlyphBox};
use super::coverage::Coverage;
use super::{NOTO_EMOJI, Presentation, SYMBOLS_NERD_FONT, ghostty_straight};
use crate::config::fonts::fontconfig::{Fontconfig, Query};
use crate::view::terminal::font::JETBRAINS_MONO;
use crate::view::terminal::font::{Face, FaceKey};

/// A glyph's pixels and place, as `renderGlyph` returns them.
pub(super) struct Rendered {
    pub x: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub color: bool,
    /// RGBA, straight alpha, for a color glyph; an alpha mask otherwise.
    pub data: Vec<u8>,
}

/// The faces fontconfig is asked for per character, at most.
const DISCOVERED: usize = 16;

/// The embedded fonts' bytes, shared by every size.
static NERD: LazyLock<Arc<[u8]>> = LazyLock::new(|| Arc::from(SYMBOLS_NERD_FONT));
static EMOJI_TEXT: LazyLock<Arc<[u8]>> = LazyLock::new(|| Arc::from(NOTO_EMOJI));
static BACKUP: LazyLock<Arc<[u8]>> = LazyLock::new(|| Arc::from(JETBRAINS_MONO));

/// Installed font files read so far, by path: each is read once, whatever sizes and zooms its
/// faces are drawn at (Noto Color Emoji is 10 MB, a CJK collection tens).
static FILES: LazyLock<Mutex<HashMap<PathBuf, Arc<[u8]>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The bytes of the font file at `path`, read the first time.
fn file(path: &FilePath) -> Option<Arc<[u8]>> {
    let mut files = FILES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(data) = files.get(path) {
        return Some(data.clone());
    }
    let data: Arc<[u8]> = Arc::from(std::fs::read(path).ok()?);
    files.insert(path.to_owned(), data.clone());
    Some(data)
}

/// One face of a font file at a size.
struct Font {
    data: Arc<[u8]>,
    index: u32,
    /// Pixels per em it's drawn at.
    px: f64,
    /// It has color glyphs (FreeType's `FT_HAS_COLOR`): a bitmap strike or color layers.
    color: bool,
    /// Its file and index, or what embeds it: a face found twice is opened once.
    name: String,
    /// Its light hinting at `px`, made the first time an unhinted glyph won't do.
    hinting: RefCell<Option<Option<HintingInstance>>>,
}

impl Font {
    fn new(data: Arc<[u8]>, index: u32, px: f64, name: String) -> Option<Font> {
        let font = FontRef::from_index(&data, index).ok()?;
        let color = [*b"CBDT", *b"sbix", *b"COLR"]
            .iter()
            .any(|t| font.table_data(Tag::new(t)).is_some());
        Some(Font {
            data,
            index,
            px,
            color,
            name,
            hinting: RefCell::new(None),
        })
    }

    /// The installed face of the file at `path`.
    fn open(path: &FilePath, index: u32, px: f64) -> Option<Font> {
        Font::new(
            file(path)?,
            index,
            px,
            format!("{}#{index}", path.display()),
        )
    }

    fn font(&self) -> Option<FontRef<'_>> {
        FontRef::from_index(&self.data, self.index).ok()
    }

    /// The glyph it has for `c`, if any.
    fn glyph(&self, c: char) -> Option<GlyphId> {
        self.font()?.charmap().map(c).filter(|g| g.to_u32() != 0)
    }

    /// Light hinting, as FreeType's light mode picks it: a CFF font by its own hinter, which its
    /// driver declares light, anything else by the autohinter.
    fn hinter(
        &self,
        outlines: &OutlineGlyphCollection,
    ) -> Option<std::cell::Ref<'_, HintingInstance>> {
        if self.hinting.borrow().is_none() {
            let engine = match outlines.format() {
                Some(OutlineGlyphFormat::Cff | OutlineGlyphFormat::Cff2) => Engine::Interpreter,
                _ => Engine::Auto(None),
            };
            let options = HintingOptions {
                engine,
                target: Target::Smooth {
                    mode: SmoothMode::Light,
                    symmetric_rendering: true,
                    preserve_linear_metrics: true,
                },
            };
            let made = HintingInstance::new(
                outlines,
                Size::new(self.px as f32),
                LocationRef::default(),
                options,
            )
            .ok();
            *self.hinting.borrow_mut() = Some(made);
        }
        std::cell::Ref::filter_map(self.hinting.borrow(), |h| {
            h.as_ref().and_then(Option::as_ref)
        })
        .ok()
    }
}

/// Which of a terminal font's faces a character resolved to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Which {
    Primary,
    Backup,
    Nerd,
    Emoji,
    EmojiText,
    Fallback(usize),
}

/// The faces one terminal font falls back to, at its size, in Ghostty's collection's order.
struct Faces {
    primary: Font,
    /// The terminal font as `scaleFactor` reads it.
    measured: Measured,
    /// FreeType's whole-pixel ppem at the terminal font's size, which fallback faces are measured
    /// at before they're resized.
    ppem: f64,
    backup: Option<Font>,
    nerd: Font,
    /// The installed Noto Color Emoji, opened the first time a character is looked for in it.
    emoji: OnceCell<Option<Font>>,
    emoji_text: Option<Font>,
    /// The terminal font's size, which the emoji face is opened at (no size adjustment).
    px: f64,
    /// The faces discovery found, in the order it found them.
    fallbacks: Vec<Font>,
}

thread_local! {
    static FACES: RefCell<HashMap<FaceKey, Faces>> = RefCell::new(HashMap::new());
}

/// The installed face of `family`, by fontconfig.
fn installed(family: &str) -> Option<(std::path::PathBuf, u32)> {
    let fc = Fontconfig::system()?.lock().ok()?;
    fc.discover(&Query {
        family,
        ..Query::default()
    })
}

impl Faces {
    fn new(face: &Face) -> Option<Faces> {
        let px = face.pixels();
        let ppem = f64::from(DesiredSize::new(face.points, face.scale).freetype_ppem());
        let primary = Font::new(
            face.regular_data().clone(),
            face.index(),
            px,
            "primary".into(),
        )?;
        let measured = Measured::of(&primary, ppem).unwrap_or_default();
        let nerd = Font::new(NERD.clone(), 0, px, "nerd".into())?;
        let backup = face.backup().and_then(|_| {
            let font = Font::new(BACKUP.clone(), 0, px, "backup".into())?;
            Some(resized(font, &measured, ppem))
        });
        let emoji_text = Font::new(EMOJI_TEXT.clone(), 0, px, "emoji-text".into());
        Some(Faces {
            primary,
            measured,
            ppem,
            backup,
            nerd,
            emoji: OnceCell::new(),
            emoji_text,
            px,
            fallbacks: Vec::new(),
        })
    }

    fn get(&self, which: Which) -> Option<&Font> {
        match which {
            Which::Primary => Some(&self.primary),
            Which::Backup => self.backup.as_ref(),
            Which::Nerd => Some(&self.nerd),
            Which::Emoji => self
                .emoji
                .get_or_init(|| {
                    installed("Noto Color Emoji")
                        .and_then(|(path, index)| Font::open(&path, index, self.px))
                        .filter(|f| f.color)
                })
                .as_ref(),
            Which::EmojiText => self.emoji_text.as_ref(),
            Which::Fallback(i) => self.fallbacks.get(i),
        }
    }

    /// The collection's faces in order: the terminal font, then its fallbacks.
    fn in_order(&self) -> impl Iterator<Item = Which> + '_ {
        [
            Which::Primary,
            Which::Backup,
            Which::Nerd,
            Which::Emoji,
            Which::EmojiText,
        ]
        .into_iter()
        .chain((0..self.fallbacks.len()).map(Which::Fallback))
    }

    /// `CodepointResolver.getIndex`: the face for `c` in `presentation`.
    fn resolve(&mut self, face: &Face, c: char, presentation: Presentation) -> Option<Which> {
        let emoji_wanted = match presentation {
            Presentation::Emoji => true,
            Presentation::Text => false,
            Presentation::Default => super::is_emoji_presentation(c),
        };
        let has = |f: Option<&Font>| f.is_some_and(|f| f.glyph(c).is_some());
        // The terminal font comes first, in any presentation unless one is asked for: it isn't a
        // fallback face (`Entry.hasCodepoint`).
        if presentation != Presentation::Emoji && has(Some(&self.primary)) {
            return Some(Which::Primary);
        }
        // Then the fallback faces that have it in the presentation wanted, in order.
        let wanted = self.in_order().skip(1).find(|&w| {
            self.get(w)
                .is_some_and(|f| f.color == emoji_wanted && f.glyph(c).is_some())
        });
        if wanted.is_some() {
            return wanted;
        }
        if let Some(found) = self.discover(face, c, emoji_wanted) {
            return Some(found);
        }
        // Any presentation.
        self.in_order().find(|&w| has(self.get(w)))
    }

    /// The first face discovery finds for `c` that has it in the presentation wanted, resized so
    /// its ideograph width matches the terminal font's (color faces aren't resized).
    fn discover(&mut self, face: &Face, c: char, emoji: bool) -> Option<Which> {
        let found = {
            let fc = Fontconfig::system()?.lock().ok()?;
            fc.fallbacks(c, f64::from(face.points), DISCOVERED)
        };
        // A face in the other presentation isn't opened (`DeferredFace.hasCodepoint`).
        for f in found.into_iter().filter(|f| f.emoji == emoji) {
            let name = format!("{}#{}", f.file.display(), f.index);
            if self.fallbacks.iter().any(|loaded| loaded.name == name) {
                continue;
            }
            let Some(font) = Font::open(&f.file, f.index, face.pixels()) else {
                continue;
            };
            if font.glyph(c).is_none() {
                continue;
            }
            let font = if font.color {
                font
            } else {
                resized(font, &self.measured, self.ppem)
            };
            self.fallbacks.push(font);
            return Some(Which::Fallback(self.fallbacks.len() - 1));
        }
        None
    }
}

/// `font`, measured at the terminal font's size, resized to it by its ideograph width
/// (`default_fallback_adjustment`).
fn resized(font: Font, primary: &Measured, ppem: f64) -> Font {
    let scale = Measured::of(&font, ppem).map_or(1.0, |m| scale_factor(primary, &m));
    Font {
        px: font.px * scale,
        hinting: RefCell::new(None),
        ..font
    }
}

/// What `Collection.scaleFactor` reads of a face, as Ghostty's FreeType `getMetrics` measures it:
/// on its light-hinted glyphs, advances in whole pixels, per FreeType's whole-pixel ppem.
#[derive(Clone, Copy, Debug, Default)]
struct Measured {
    px_per_em: f64,
    /// The widest ASCII advance.
    cell_width: f64,
    /// The ASCII glyphs' bounding box's height.
    ascii_height: Option<f64>,
    cap_height: Option<f64>,
    ex_height: Option<f64>,
    /// `水`'s advance, unless its outline is wider than that.
    ic_width: Option<f64>,
    line_height: f64,
    ascent: f64,
}

impl Measured {
    /// `font` as Ghostty measures it at `ppem`, FreeType's whole-pixel size for its `px`.
    fn of(font: &Font, ppem: f64) -> Option<Measured> {
        let fref = font.font()?;
        let outlines = fref.outline_glyphs();
        let advances = fref.glyph_metrics(Size::new(font.px as f32), LocationRef::default());
        let hinter = font.hinter(&outlines);
        // A glyph's hinted outline's box and its advance, rounded as FreeType rounds a hinted one.
        let glyph = |c: char| -> Option<((f64, f64, f64, f64), f64)> {
            let g = font.glyph(c)?;
            let mut path = Path::default();
            let outline = outlines.get(g)?;
            match &hinter {
                Some(h) => outline
                    .draw(DrawSettings::hinted(h, false), &mut path)
                    .ok()?,
                None => outline
                    .draw(
                        DrawSettings::unhinted(Size::new(font.px as f32), LocationRef::default()),
                        &mut path,
                    )
                    .ok()?,
            };
            let advance = f64::from(advances.advance_width(g)?).round();
            Some((path.bounds().unwrap_or_default(), advance))
        };
        let (mut max, mut top, mut bottom) = (0.0f64, 0.0f64, 0.0f64);
        for c in (b' '..127).map(char::from) {
            if let Some(((_, y0, _, y1), advance)) = glyph(c) {
                max = max.max(advance);
                top = top.max(y1);
                bottom = bottom.min(y0);
            }
        }
        let upem = f64::from(fref.head().ok()?.units_per_em());
        let per_unit = ppem / upem;
        let os2 = fref.os2().ok().filter(|t| t.version() >= 2);
        let (cap_height, ex_height) = match os2 {
            Some(t) => (
                t.s_cap_height().map(|v| f64::from(v) * per_unit),
                t.sx_height().map(|v| f64::from(v) * per_unit),
            ),
            None => {
                let height = |c| glyph(c).map(|((_, y0, _, y1), _)| y1 - y0);
                (height('H'), height('x'))
            }
        };
        let ic_width = glyph('水')
            .and_then(|((x0, _, x1, _), advance)| (x1 - x0 <= advance).then_some(advance));
        let m = fref.metrics(Size::new(ppem as f32), LocationRef::default());
        Some(Measured {
            px_per_em: ppem,
            cell_width: max,
            ascii_height: Some(top - bottom).filter(|h| *h > 0.0),
            cap_height,
            ex_height,
            ic_width,
            line_height: f64::from(m.ascent - m.descent + m.leading),
            ascent: f64::from(m.ascent),
        })
    }

    fn cap(&self) -> f64 {
        self.cap_height
            .filter(|v| *v > 0.0)
            .unwrap_or(0.75 * self.ascent)
    }
    fn ex(&self) -> f64 {
        self.ex_height
            .filter(|v| *v > 0.0)
            .unwrap_or(0.75 * self.cap())
    }
    fn ascii(&self) -> f64 {
        self.ascii_height
            .filter(|v| *v > 0.0)
            .unwrap_or(1.5 * self.cap())
    }
    fn ic(&self) -> f64 {
        self.ic_width
            .filter(|v| *v > 0.0)
            .unwrap_or(self.ascii().min(2.0 * self.cell_width))
    }
}

/// `Collection.scaleFactor` with `ic_width`: the ratio of the terminal font's ideograph width to
/// the face's, each in ems, falling back to the ex height, the cap height and the line height
/// when the face doesn't have the one before. The terminal font's may be estimated.
fn scale_factor(primary: &Measured, face: &Measured) -> f64 {
    let (pe, fe) = (1.0 / primary.px_per_em, 1.0 / face.px_per_em);
    let has = |v: Option<f64>| v.is_some_and(|v| v > 0.0);
    let (p, f) = if has(face.ic_width) {
        (primary.ic() * pe, face.ic() * fe)
    } else if has(face.ex_height) {
        (primary.ex() * pe, face.ex() * fe)
    } else if has(face.cap_height) {
        (primary.cap() * pe, face.cap() * fe)
    } else {
        (primary.line_height * pe, face.line_height * fe)
    };
    if f > 0.0 { p / f } else { 1.0 }
}

/// The constraint Ghostty gives this glyph: every emoji covers its cells; anything else takes
/// its Nerd Font rule, `fit` if it's another symbol, or none.
fn constraint_for(c: char, color: bool) -> Constraint {
    if color {
        Constraint::EMOJI
    } else {
        constraint::for_text(c as u32)
    }
}

/// Resolves and rasterizes `c` for a cell.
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
        let which = faces.resolve(face, c, presentation)?;
        let font = faces.get(which)?;
        let g = font.glyph(c)?;
        let constraint = constraint_for(c, font.color);
        // FreeType's face is as wide as its hinted advance, a whole number of pixels.
        let mut m = face.metrics;
        m.face_width = m.face_width.round();
        if font.color {
            bitmap(font, g, constraint, &m, constraint_width)
        } else {
            outline(font, g, constraint, &m, constraint_width)
        }
    })
}

/// An outline's path, in pixels from the glyph's origin, y up.
#[derive(Default)]
struct Path(Vec<Segment>);

#[derive(Clone, Copy)]
enum Segment {
    Move(f64, f64),
    Line(f64, f64),
    Quad(f64, f64, f64, f64),
    Cubic(f64, f64, f64, f64, f64, f64),
    Close,
}

impl OutlinePen for Path {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push(Segment::Move(x.into(), y.into()));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push(Segment::Line(x.into(), y.into()));
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0
            .push(Segment::Quad(cx.into(), cy.into(), x.into(), y.into()));
    }
    fn curve_to(&mut self, c0x: f32, c0y: f32, c1x: f32, c1y: f32, x: f32, y: f32) {
        self.0.push(Segment::Cubic(
            c0x.into(),
            c0y.into(),
            c1x.into(),
            c1y.into(),
            x.into(),
            y.into(),
        ));
    }
    fn close(&mut self) {
        self.0.push(Segment::Close);
    }
}

impl Path {
    /// Its exact bounds (`FT_Outline_Get_BBox`): `(x0, y0, x1, y1)`.
    fn bounds(&self) -> Option<(f64, f64, f64, f64)> {
        let points = self.points();
        let mut it = points.iter();
        let &(x, y) = it.next()?;
        Some(it.fold((x, y, x, y), |(x0, y0, x1, y1), &(x, y)| {
            (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
        }))
    }

    /// Every point on it, curves sampled finely: for its exact bounds.
    fn points(&self) -> Vec<(f64, f64)> {
        let mut out = Vec::new();
        let mut at = (0.0, 0.0);
        for s in &self.0 {
            match *s {
                Segment::Move(x, y) | Segment::Line(x, y) => {
                    at = (x, y);
                    out.push(at);
                }
                Segment::Quad(cx, cy, x, y) => {
                    for i in 1..=32 {
                        let t = f64::from(i) / 32.0;
                        let u = 1.0 - t;
                        out.push((
                            u * u * at.0 + 2.0 * u * t * cx + t * t * x,
                            u * u * at.1 + 2.0 * u * t * cy + t * t * y,
                        ));
                    }
                    at = (x, y);
                }
                Segment::Cubic(c0x, c0y, c1x, c1y, x, y) => {
                    for i in 1..=32 {
                        let t = f64::from(i) / 32.0;
                        let u = 1.0 - t;
                        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                        out.push((
                            a * at.0 + b * c0x + c * c1x + d * x,
                            a * at.1 + b * c0y + c * c1y + d * y,
                        ));
                    }
                    at = (x, y);
                }
                Segment::Close => {}
            }
        }
        out
    }

    /// Fills it into `cov`, each point mapped by `map`.
    fn fill(&self, cov: &mut Coverage, map: impl Fn(f64, f64) -> (f64, f64)) {
        let mut start = (0.0, 0.0);
        let mut at = (0.0, 0.0);
        let mut open = false;
        for s in &self.0 {
            match *s {
                Segment::Move(x, y) => {
                    if open {
                        cov.line(at.0, at.1, start.0, start.1);
                    }
                    start = map(x, y);
                    at = start;
                    open = true;
                }
                Segment::Line(x, y) => {
                    let p = map(x, y);
                    cov.line(at.0, at.1, p.0, p.1);
                    at = p;
                }
                Segment::Quad(cx, cy, x, y) => {
                    let (c, p) = (map(cx, cy), map(x, y));
                    cov.quad(at, c, p);
                    at = p;
                }
                Segment::Cubic(c0x, c0y, c1x, c1y, x, y) => {
                    let (c0, c1, p) = (map(c0x, c0y), map(c1x, c1y), map(x, y));
                    cov.cubic(at, c0, c1, p);
                    at = p;
                }
                Segment::Close => {
                    cov.line(at.0, at.1, start.0, start.1);
                    at = start;
                    open = false;
                }
            }
        }
        if open {
            cov.line(at.0, at.1, start.0, start.1);
        }
    }
}

/// Where a glyph goes once constrained: its box, moved to the middle of a cell wider than the
/// face by whole pixels, as FreeType hints by whole pixels.
fn place(constraint: Constraint, glyph: GlyphBox, m: &Metrics, width: u32) -> GlyphBox {
    let mut sized = constraint.constrain(glyph, m, width);
    let cell_w = f64::from(m.cell_width);
    if constraint.size != constraint::Size::Stretch && m.face_width < cell_w {
        sized.x += ((cell_w - m.face_width) / 2.0).round();
    }
    sized
}

/// `renderGlyph` for an outline: loaded unhinted when its constraint moves it, its points moved
/// to the constrained box, rasterized into a bitmap just big enough for it.
fn outline(
    font: &Font,
    g: GlyphId,
    constraint: Constraint,
    m: &Metrics,
    width: u32,
) -> Option<Rendered> {
    let fref = font.font()?;
    let outlines = fref.outline_glyphs();
    let glyph = outlines.get(g)?;
    let mut path = Path::default();
    let unhinted = DrawSettings::unhinted(Size::new(font.px as f32), LocationRef::default());
    let hinter = (!constraint.does_anything())
        .then(|| font.hinter(&outlines))
        .flatten();
    match &hinter {
        Some(h) => glyph.draw(DrawSettings::hinted(h, false), &mut path).ok()?,
        None => glyph.draw(unhinted, &mut path).ok()?,
    };
    drop(hinter);
    let (x0, y0, x1, y1) = path.bounds()?;
    let (rw, rh) = (x1 - x0, y1 - y0);
    if rw < 0.25 || rh < 0.25 {
        return None;
    }
    let baseline = f64::from(m.cell_baseline);
    let sized = place(
        constraint,
        GlyphBox {
            width: rw,
            height: rh,
            x: x0,
            y: y0 + baseline,
        },
        m,
        width,
    );
    let (sx, sy) = (sized.width / rw, sized.height / rh);
    // The outline from its origin (y up, on the baseline): scaled and moved to the box.
    let moved = |x: f64, y: f64| ((x - x0) * sx + sized.x, (y - y0) * sy + sized.y - baseline);
    let left = sized.x.floor();
    let right = (sized.x + sized.width).ceil();
    let bottom = (sized.y - baseline).floor();
    let top = (sized.y - baseline + sized.height).ceil();
    let (pw, ph) = ((right - left) as usize, (top - bottom) as usize);
    if pw == 0 || ph == 0 {
        return None;
    }
    let mut cov = Coverage::new(pw, ph);
    path.fill(&mut cov, |x, y| {
        let (x, y) = moved(x, y);
        (x - left, top - y)
    });
    Some(Rendered {
        x: left as i32,
        // From the cell's top to the bitmap's: the bitmap's top is `top` above the baseline.
        top: m.cell_height as i32 - (top as i32 + m.cell_baseline as i32),
        width: pw as u32,
        height: ph as u32,
        color: false,
        data: cov.alpha(),
    })
}

/// `renderGlyph` for a bitmap strike's glyph: its box quantized to whole pixels, the bitmap
/// resized to it.
fn bitmap(
    font: &Font,
    g: GlyphId,
    constraint: Constraint,
    m: &Metrics,
    width: u32,
) -> Option<Rendered> {
    let fref = font.font()?;
    let strikes = BitmapStrikes::new(&fref);
    let b = strikes.glyph_for_size(Size::new(font.px as f32), g)?;
    let (bw, bh) = (b.width as usize, b.height as usize);
    // Premultiplied RGBA, 0 to 1.
    let source: Vec<[f32; 4]> = match b.data {
        BitmapData::Png(bytes) => png_premultiplied(bytes, bw, bh)?,
        BitmapData::Bgra(bytes) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let k = |v: u8| f32::from(v) / 255.0;
                [k(p[2]), k(p[1]), k(p[0]), k(p[3])]
            })
            .collect(),
        BitmapData::Mask(_) => return None,
    };
    if source.len() < bw * bh || bw == 0 || bh == 0 {
        return None;
    }
    let baseline = f64::from(m.cell_baseline);
    let (cell_w, cell_h) = (f64::from(m.cell_width), f64::from(m.cell_height));
    let sized = place(
        constraint,
        GlyphBox {
            width: bw as f64,
            height: bh as f64,
            x: 0.0,
            y: baseline,
        },
        m,
        width,
    );
    let (mut x, mut y) = (sized.x, sized.y);
    let w = cell_w - (cell_w - sized.width - x).round() - x.round();
    let h = cell_h - (cell_h - sized.height - y).round() - y.round();
    x = x.round();
    y = y.round();
    let (tw, th) = (w.round().max(0.0) as usize, h.round().max(0.0) as usize);
    if tw == 0 || th == 0 {
        return None;
    }
    let resized = resize(&source[..bw * bh], bw, bh, tw, th);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let data = resized
        .iter()
        .flat_map(|p| {
            let a = byte(p[3]);
            [
                ghostty_straight(byte(p[0]), a),
                ghostty_straight(byte(p[1]), a),
                ghostty_straight(byte(p[2]), a),
                a,
            ]
        })
        .collect();
    let bitmap_top = (y - baseline + h).floor() as i32;
    Some(Rendered {
        x: x.floor() as i32,
        top: m.cell_height as i32 - (bitmap_top + m.cell_baseline as i32),
        width: tw as u32,
        height: th as u32,
        color: true,
        data,
    })
}

/// A strike's PNG as premultiplied RGBA, as FreeType hands a color bitmap over.
fn png_premultiplied(bytes: &[u8], w: usize, h: usize) -> Option<Vec<[f32; 4]>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (iw, ih) = (info.width as usize, info.height as usize);
    if iw != w || ih != h {
        return None;
    }
    let k = |v: u8| f32::from(v) / 255.0;
    let px: Vec<[f32; 4]> = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [k(p[0]), k(p[1]), k(p[2]), k(p[3])])
            .collect(),
        png::ColorType::Rgb => buf[..w * h * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [k(p[0]), k(p[1]), k(p[2]), 1.0])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf[..w * h * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| [k(p[0]), k(p[0]), k(p[0]), k(p[1])])
            .collect(),
        png::ColorType::Grayscale => buf[..w * h]
            .iter()
            .map(|&v| [k(v), k(v), k(v), 1.0])
            .collect(),
        png::ColorType::Indexed => return None,
    };
    Some(
        px.into_iter()
            .map(|[r, g, b, a]| [r * a, g * a, b * a, a])
            .collect(),
    )
}

/// `stbir_resize_uint8`'s defaults: Mitchell to make an image smaller, Catmull-Rom to make it
/// bigger, edges clamped, every channel alike (premultiplied in, premultiplied out).
fn resize(src: &[[f32; 4]], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<[f32; 4]> {
    let rows = resample(src, sw, sh, dw, true);
    resample(&rows, dw, sh, dh, false)
}

/// One pass of [`resize`]: along x into `to` columns, or along y into `to` rows.
fn resample(src: &[[f32; 4]], w: usize, h: usize, to: usize, along_x: bool) -> Vec<[f32; 4]> {
    let from = if along_x { w } else { h };
    let scale = to as f64 / from as f64;
    // Smaller: the kernel widens with the source pixels each destination pixel covers.
    let (b, c, support) = if scale < 1.0 {
        (1.0 / 3.0, 1.0 / 3.0, 2.0 / scale)
    } else {
        (0.0, 0.5, 2.0)
    };
    let stretch = if scale < 1.0 { scale } else { 1.0 };
    let weights: Vec<(isize, Vec<f64>)> = (0..to)
        .map(|i| {
            let centre = (i as f64 + 0.5) / scale - 0.5;
            let first = (centre - support).floor() as isize;
            let last = (centre + support).ceil() as isize;
            let mut ws: Vec<f64> = (first..=last)
                .map(|j| cubic_bc((j as f64 - centre) * stretch, b, c))
                .collect();
            let sum: f64 = ws.iter().sum();
            if sum != 0.0 {
                ws.iter_mut().for_each(|w| *w /= sum);
            }
            (first, ws)
        })
        .collect();
    let (ow, oh) = if along_x { (to, h) } else { (w, to) };
    let mut out = vec![[0.0f32; 4]; ow * oh];
    for y in 0..oh {
        for x in 0..ow {
            let (i, fixed) = if along_x { (x, y) } else { (y, x) };
            let (first, ws) = &weights[i];
            let mut acc = [0.0f64; 4];
            for (k, wgt) in ws.iter().enumerate() {
                let j = (*first + k as isize).clamp(0, from as isize - 1) as usize;
                let p = if along_x {
                    src[fixed * w + j]
                } else {
                    src[j * w + fixed]
                };
                for (a, v) in acc.iter_mut().zip(p) {
                    *a += f64::from(v) * wgt;
                }
            }
            out[y * ow + x] = acc.map(|v| v.clamp(0.0, 1.0) as f32);
        }
    }
    out
}

/// The Mitchell–Netravali cubic with parameters `b` and `c`, at `x`.
fn cubic_bc(x: f64, b: f64, c: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        ((12.0 - 9.0 * b - 6.0 * c) * x.powi(3)
            + (-18.0 + 12.0 * b + 6.0 * c) * x * x
            + (6.0 - 2.0 * b))
            / 6.0
    } else if x < 2.0 {
        ((-b - 6.0 * c) * x.powi(3)
            + (6.0 * b + 30.0 * c) * x * x
            + (-12.0 * b - 48.0 * c) * x
            + (8.0 * b + 24.0 * c))
            / 6.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::terminal::font::Font as TermFont;

    fn face() -> Face {
        TermFont::jetbrains_mono(14.0).at(2.0).unwrap()
    }

    #[test]
    fn a_nerd_font_icon_comes_from_the_symbols_font_as_a_mask() {
        let face = face();
        let r = render(&face, '\u{f015}', Presentation::Default, 1).expect("nf-fa-home");
        assert!(!r.color);
        assert!(r.data.contains(&255));
        assert_eq!(r.data.len(), (r.width * r.height) as usize);
        let m = face.metrics;
        assert!(r.width <= m.cell_width + 1, "{}", r.width);
        assert!(r.top >= 0 && r.top + r.height as i32 <= m.cell_height as i32 + 1);
    }

    #[test]
    fn an_emoji_covers_its_two_cells_less_its_padding() {
        let face = face();
        let Some(r) = render(&face, '🙂', Presentation::Default, 2) else {
            eprintln!("no color emoji font installed");
            return;
        };
        assert!(r.color);
        let m = face.metrics;
        assert!(r.x >= 0 && r.x <= 2, "{}", r.x);
        assert!(r.width as i32 + r.x <= 2 * m.cell_width as i32);
        assert!(r.width >= 2 * m.cell_width - 4, "{}", r.width);
        assert_eq!(r.data.len(), (r.width * r.height * 4) as usize);
        assert!(r.data.as_chunks::<4>().0.iter().any(|p| p[3] == 255));
    }

    /// `✔`, text by default and not in JetBrains Mono or the Nerd Font, draws from the embedded
    /// Noto Emoji, as in Ghostty, whatever else is installed.
    #[test]
    fn a_text_emoji_draws_from_noto_emoji() {
        let face = face();
        FACES.with(|faces| faces.borrow_mut().clear());
        let r = render(&face, '✔', Presentation::Default, 1).expect("a heavy check mark");
        assert!(!r.color);
        FACES.with(|faces| {
            let mut faces = faces.borrow_mut();
            let faces = faces.get_mut(&face.key()).expect("made");
            assert_eq!(
                faces.resolve(&face, '✔', Presentation::Default),
                Some(Which::EmojiText)
            );
        });
    }

    #[test]
    fn a_resize_keeps_a_flat_image_flat_and_its_size() {
        let src = vec![[0.5f32, 0.25, 0.0, 1.0]; 136 * 128];
        let out = resize(&src, 136, 128, 40, 38);
        assert_eq!(out.len(), 40 * 38);
        assert!(
            out.iter()
                .all(|p| (p[0] - 0.5).abs() < 1e-3 && (p[3] - 1.0).abs() < 1e-3)
        );
        let up = resize(&src[..4], 2, 2, 5, 5);
        assert!(up.iter().all(|p| (p[1] - 0.25).abs() < 1e-3));
    }

    #[test]
    fn cjk_falls_back_to_an_installed_face_on_the_baseline() {
        let face = face();
        let Some(r) = render(&face, '日', Presentation::Default, 2) else {
            eprintln!("no CJK font installed");
            return;
        };
        assert!(!r.color);
        let m = face.metrics;
        assert!(r.top >= -1 && r.top + (r.height as i32) <= m.cell_height as i32 + 1);
        assert!(r.x >= -1 && r.x + (r.width as i32) <= 2 * m.cell_width as i32 + 1);
    }
}
