//! The terminal font's faces centered in their cells as Ghostty centers glyphs: copies of an
//! installed family's faces with every outline moved `(cell − face width) / 2` ([`font_shift`]),
//! which Rune draws the row's line from (`docs/research/native-panes.md` "Cheaper routes").
//!
//! The shift is a fraction of a pixel that depends on the pixel size, so each size has faces of
//! its own: zoom 1.1 at 2x wants +0.24 px, 1.2 wants −0.23. The first time a face is drawn at a
//! size, a thread builds its four styles from the installed faces into the state folder
//! (`fonts/centered/`), or reads them back from an earlier run; until they're registered, the line
//! draws from the faces as they are. No frame waits on one, and nothing is built before the app
//! has a waker to hear back with ([`Centered::start`]): a face asked for before that waits for
//! it. A headless snap, which draws one frame, builds them at once instead. A face that can't be centered (a font
//! [`font_shift`] doesn't rewrite, an unwritable folder) is logged once and keeps its faces.
//!
//! A file is named by its face's PostScript name, a hash of the face's bytes and the shift in
//! font units: the same face at another size with the same shift shares it, a changed font file
//! (other bytes) makes a new one, and the face's files for its old bytes are removed then.
//!
//! Only the faces the line draws from change. The cell, the character map and the glyph atlas
//! (`super::glyph`, which centers its own glyphs) keep reading the installed faces.
//!
//! On Linux the shift is Ghostty's FreeType one ([`shift`]): a whole number of pixels, and only
//! for a face narrower than its cell, so the hinted outlines stay on the pixel grid.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use skrifa::raw::{FontRef, TableProvider};

use super::font::Face;
use crate::config::fonts::{self, Family, Slot};

/// Bumped when [`font_shift`] writes other bytes for the same face and shift, so files an older
/// version wrote are made again.
const VERSION: u32 = 1;

/// One size of one family: the family's private name, the pixel size and the cell.
type Key = (String, u64, u32);

enum Entry {
    Building,
    /// The families a style names to draw from the centered faces.
    Ready(&'static str),
    /// Nothing to center (the shift rounds to no font unit), or it failed: the faces as they are.
    Plain,
}

/// The centered faces made so far, and those being made.
pub struct Centered {
    /// `fonts/centered/` in the state folder, or `None` to keep them in memory only.
    dir: Option<PathBuf>,
    /// Build where they're asked for (a headless snap) rather than on a thread.
    inline: bool,
    /// What a thread calls when its faces are done; `None` until the app has one.
    wake: Option<rune::Waker>,
    /// Builds asked for before there was a waker.
    waiting: Vec<Job>,
    entries: HashMap<Key, Entry>,
    done: (Sender<Built>, Receiver<Built>),
}

/// The centered faces' private family and their files, or `None` when nothing moves.
type Faces = Option<(String, Vec<Arc<[u8]>>)>;

/// A build's outcome: the centered faces, or why there are none, and the families a style names
/// to draw from them.
struct Built {
    key: Key,
    families: String,
    faces: Result<Faces, String>,
}

impl Centered {
    /// Centered faces kept in `state`'s `fonts/centered/` (none: in memory only), built on
    /// threads, or where they're asked for when `inline`.
    pub fn new(state: Option<&Path>, inline: bool) -> Centered {
        Centered {
            dir: state.map(|s| s.join("fonts").join("centered")),
            inline,
            wake: None,
            waiting: Vec::new(),
            entries: HashMap::new(),
            done: mpsc::channel(),
        }
    }

    /// Builds go on threads that call `wake` when they're done, those asked for already first.
    pub fn start(&mut self, wake: rune::Waker) {
        self.wake = Some(wake);
        for job in std::mem::take(&mut self.waiting) {
            self.spawn(job);
        }
    }

    /// `face`, drawn from its centered faces once they're made. The first ask at a size starts
    /// making them.
    pub fn face(&mut self, face: Face) -> Face {
        let Some(family) = face.installed().cloned() else {
            return face;
        };
        let key = (
            family.private.clone(),
            face.pixels().to_bits(),
            face.metrics.cell_width,
        );
        match self.entries.get(&key) {
            Some(Entry::Ready(families)) => return face.drawn_from(families),
            Some(_) => return face,
            None => {}
        }
        let dx = shift(f64::from(face.metrics.cell_width), face.metrics.face_width);
        let name = format!("{} centered {:x}", family.private, hash(&(key.1, key.2)));
        let job = Job {
            key: key.clone(),
            families: face.families_with(&name),
            name,
            family,
            dx_px: dx,
            ppem: face.pixels(),
            dir: self.dir.clone(),
        };
        self.entries.insert(key, Entry::Building);
        if self.inline {
            let built = job.run();
            self.land(built);
            return self.face(face);
        }
        if self.wake.is_some() {
            self.spawn(job);
        } else {
            self.waiting.push(job);
        }
        face
    }

    fn spawn(&mut self, job: Job) {
        let Some(wake) = self.wake.clone() else {
            return self.waiting.push(job);
        };
        let done = self.done.0.clone();
        let key = job.key.clone();
        let spawned = std::thread::Builder::new()
            .name("centered-faces".into())
            .spawn(move || {
                let _ = done.send(job.run());
                wake();
            });
        if let Err(e) = spawned {
            eprintln!(
                "herdr-frontend: centered faces of {}: no thread: {e}",
                key.0
            );
            self.entries.insert(key, Entry::Plain);
        }
    }

    /// Registers the faces the threads finished with Rune. True when any became ready, so faces
    /// made before them are made again.
    pub fn take_built(&mut self) -> bool {
        let mut ready = false;
        while let Ok(built) = self.done.1.try_recv() {
            ready |= self.land(built);
        }
        ready
    }

    fn land(&mut self, built: Built) -> bool {
        let entry = match built.faces {
            Ok(Some((family, faces))) => {
                let registered = faces
                    .iter()
                    .all(|bytes| rune::text::add_font(bytes.clone()).contains(&family));
                if registered {
                    Entry::Ready(Box::leak(built.families.into_boxed_str()))
                } else {
                    eprintln!(
                        "herdr-frontend: centered faces of {}: not registered",
                        built.key.0
                    );
                    Entry::Plain
                }
            }
            Ok(None) => Entry::Plain,
            Err(why) => {
                eprintln!("herdr-frontend: centered faces of {}: {why}", built.key.0);
                Entry::Plain
            }
        };
        let ready = matches!(entry, Entry::Ready(_));
        self.entries.insert(built.key, entry);
        ready
    }
}

/// What a thread makes: one family's centered faces at one size.
struct Job {
    key: Key,
    /// The centered faces' private family, and the families a style names to draw from it.
    name: String,
    families: String,
    family: Arc<Family>,
    /// Ghostty's shift in device pixels, at `ppem` pixels an em.
    dx_px: f64,
    ppem: f64,
    dir: Option<PathBuf>,
}

impl Job {
    fn run(self) -> Built {
        let faces = self.faces();
        Built {
            key: self.key,
            families: self.families,
            faces,
        }
    }

    /// The centered faces in a private family of their own, or `None` when the shift is less than
    /// a font unit in every face.
    fn faces(&self) -> Result<Faces, String> {
        let name = &self.name;
        let mut out = Vec::new();
        let mut moved = false;
        for slot in Slot::ALL {
            let Some(face) = self.family.face(slot) else {
                continue;
            };
            let upem = FontRef::new(&face.bytes)
                .and_then(|f| f.head())
                .map(|h| f64::from(h.units_per_em()))
                .map_err(|e| format!("{}: {e}", face.postscript))?;
            let units = (self.dx_px * upem / self.ppem).round() as i32;
            moved |= units != 0;
            let shifted = self.shifted(face, units)?;
            let named = fonts::sfnt::private_face(&shifted, 0, name, slot.bold(), slot.italic())
                .ok_or_else(|| format!("{}: not a font once shifted", face.postscript))?;
            out.push(Arc::from(named));
        }
        Ok(moved.then(|| (name.clone(), out)))
    }

    /// `face` moved `units` font units: from the folder when an earlier run made it, else made
    /// and saved there, its files for other bytes removed.
    fn shifted(&self, face: &fonts::FaceFile, units: i32) -> Result<Vec<u8>, String> {
        if units == 0 {
            return Ok(face.bytes.to_vec());
        }
        let stem = file_stem(&face.postscript);
        let source = hash(&(VERSION, &face.bytes[..]));
        let ext = if face.bytes.starts_with(b"OTTO") {
            "otf"
        } else {
            "ttf"
        };
        let file = format!("{stem}-{source:016x}-{units:+}u.{ext}");
        if let Some(dir) = &self.dir
            && let Ok(bytes) = std::fs::read(dir.join(&file))
            && FontRef::new(&bytes).is_ok()
        {
            return Ok(bytes);
        }
        let shifted = font_shift::shift(&face.bytes, 0, f64::from(units))
            .map_err(|e| format!("{}: {e}", face.postscript))?;
        if let Some(dir) = &self.dir {
            // A failed save only costs making it again next time.
            if let Err(e) = save(
                dir,
                &stem,
                &format!("{stem}-{source:016x}-"),
                &file,
                &shifted,
            ) {
                eprintln!("herdr-frontend: centered faces: saving {file}: {e}");
            }
        }
        Ok(shifted)
    }
}

/// Writes `bytes` to `dir/file` whole (a temporary name renamed into place), and removes the
/// face's files for other bytes: those of `stem` not starting with `keep`.
fn save(dir: &Path, stem: &str, keep: &str, file: &str, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!(".{file}.{}", std::process::id()));
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, dir.join(file))?;
    for entry in std::fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&format!("{stem}-")) && !name.starts_with(keep) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Ghostty's shift for a face `face_width` pixels wide in a cell `cell_width` wide: CoreText's
/// fraction of a pixel on macOS, FreeType's whole pixels on Linux (`terminal::face::FREETYPE`).
/// FreeType's face is as wide as its hinted advance, which it rounds to a whole pixel
/// (`FT_PIX_ROUND`), so the face is rounded here; the cell's own `face_width` stays exact, for the
/// line's glyphs to step a cell apart.
fn shift(cell_width: f64, face_width: f64) -> f64 {
    if terminal::face::FREETYPE {
        font_shift::freetype_dx(cell_width, face_width.round())
    } else {
        font_shift::ghostty_dx(cell_width, face_width)
    }
}

/// A PostScript name as a file name: letters and digits, anything else `_`.
fn file_stem(postscript: &str) -> String {
    let stem: String = postscript
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if stem.is_empty() { "face".into() } else { stem }
}

fn hash(v: &impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests;
