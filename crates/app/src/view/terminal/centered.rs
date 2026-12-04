use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use skrifa::raw::{FontRef, TableProvider};

use super::font::Face;
use crate::config::fonts::{self, Family, Slot};

const VERSION: u32 = 1;

type Key = (String, u64, u32);

enum Entry {
    Building,
    Ready(&'static str),
    Plain,
}

pub struct Centered {
    dir: Option<PathBuf>,
    inline: bool,
    wake: Option<rune::Waker>,
    waiting: Vec<Job>,
    entries: HashMap<Key, Entry>,
    done: (Sender<Built>, Receiver<Built>),
}

type Faces = Option<(String, Vec<Arc<[u8]>>)>;

struct Built {
    key: Key,
    families: String,
    faces: Result<Faces, String>,
}

impl Centered {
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

    pub fn start(&mut self, wake: rune::Waker) {
        self.wake = Some(wake);
        for job in std::mem::take(&mut self.waiting) {
            self.spawn(job);
        }
    }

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
            eprintln!("horde: centered faces of {}: no thread: {e}", key.0);
            self.entries.insert(key, Entry::Plain);
        }
    }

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
                    eprintln!("horde: centered faces of {}: not registered", built.key.0);
                    Entry::Plain
                }
            }
            Ok(None) => Entry::Plain,
            Err(why) => {
                eprintln!("horde: centered faces of {}: {why}", built.key.0);
                Entry::Plain
            }
        };
        let ready = matches!(entry, Entry::Ready(_));
        self.entries.insert(built.key, entry);
        ready
    }
}

struct Job {
    key: Key,
    name: String,
    families: String,
    family: Arc<Family>,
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
        if let Some(dir) = &self.dir
            && let Err(e) = save(
                dir,
                &stem,
                &format!("{stem}-{source:016x}-"),
                &file,
                &shifted,
            )
        {
            eprintln!("horde: centered faces: saving {file}: {e}");
        }
        Ok(shifted)
    }
}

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

fn shift(cell_width: f64, face_width: f64) -> f64 {
    if terminal::face::FREETYPE {
        font_shift::freetype_dx(cell_width, face_width.round())
    } else {
        font_shift::ghostty_dx(cell_width, face_width)
    }
}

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
