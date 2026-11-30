use std::sync::Mutex;

use skrifa::MetadataProvider;

use super::*;
use crate::view::terminal::font::Font;

/// Source Code Pro's regular face (CFF), as an installed family of one face.
fn family() -> Family {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../font-shift/tests/fonts/SourceCodePro-Regular.otf");
    let data: Arc<[u8]> = Arc::from(std::fs::read(&path).unwrap());
    Family::from_faces("Source Code Pro", [Some((path, data, 0)), None, None, None]).unwrap()
}

/// A folder of its own for one test, empty.
fn state(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-centered-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn files(state: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(state.join("fonts/centered"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The shift the face wants at its size, in its font units.
fn units(face: &Face) -> i32 {
    let dx = super::shift(f64::from(face.metrics.cell_width), face.metrics.face_width);
    (dx * 1000.0 / face.pixels()).round() as i32
}

/// Source Code Pro at 17 pt, off center at `scale`. Under CoreText its own cell does it, by a
/// fraction of a pixel. FreeType moves glyphs only by whole pixels and only into room, which a
/// monospace face's own rounded cell never leaves, so there the cell is made 20% wider, as
/// `terminal_cell_width` would.
fn off_center(scale: f32) -> Face {
    let font = Font::from_family(&family(), 17.0).unwrap();
    let font = if terminal::face::FREETYPE {
        font.adjusted(1.0, 1.2)
    } else {
        font
    };
    font.at(scale).unwrap()
}

/// The left edge of `o`'s outline in a font file, in font units.
fn o_left(data: &[u8]) -> f32 {
    use skrifa::instance::{LocationRef, Size};
    use skrifa::outline::{DrawSettings, OutlinePen};
    struct Left(f32);
    impl OutlinePen for Left {
        fn move_to(&mut self, x: f32, _: f32) {
            self.0 = self.0.min(x);
        }
        fn line_to(&mut self, x: f32, _: f32) {
            self.0 = self.0.min(x);
        }
        fn quad_to(&mut self, _: f32, _: f32, x: f32, _: f32) {
            self.0 = self.0.min(x);
        }
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, x: f32, _: f32) {
            self.0 = self.0.min(x);
        }
        fn close(&mut self) {}
    }
    let font = FontRef::new(data).unwrap();
    let o = font.charmap().map('o').unwrap();
    let mut left = Left(f32::MAX);
    font.outline_glyphs()
        .get(o)
        .unwrap()
        .draw(
            DrawSettings::unhinted(Size::new(1000.0), LocationRef::default()),
            &mut left,
        )
        .unwrap();
    left.0
}

#[test]
fn an_installed_family_draws_from_faces_centered_once_and_kept() {
    let dir = state("kept");
    let face = off_center(2.2);
    let moved = units(&face);
    assert_ne!(moved, 0, "Source Code Pro at 17 pt, 2.2x, is off center");

    let centered = Centered::new(Some(&dir), true).face(face.clone());
    assert_ne!(centered.style().family, face.style().family);
    // The JetBrains Mono backup stays behind the centered family, as behind the installed one.
    let backup = format!(
        ", \"{}\"",
        crate::view::terminal::font::JETBRAINS_MONO_FAMILY
    );
    assert!(face.families().ends_with(&backup), "{}", face.families());
    assert!(
        centered.families().ends_with(&backup),
        "{}",
        centered.families()
    );
    let (a, b) = (centered.key(), face.key());
    assert_eq!((a.1, a.2, a.3, a.4), (b.1, b.2, b.3, b.4));
    assert_ne!(
        a.0, b.0,
        "rows built for the faces as they are are built again"
    );
    // The cell and what the atlas reads are the face's own.
    assert_eq!(centered.metrics, face.metrics);
    assert!(Arc::ptr_eq(centered.regular_data(), face.regular_data()));

    let saved = files(&dir);
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert!(saved[0].starts_with("SourceCodePro_Regular-") && saved[0].ends_with("u.otf"));
    let bytes = std::fs::read(dir.join("fonts/centered").join(&saved[0])).unwrap();
    let family = family();
    let original = &family.regular().bytes;
    assert_eq!(o_left(&bytes), o_left(original) + moved as f32);

    // A later run reads it back rather than making it again.
    let modified = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
    let at = dir.join("fonts/centered").join(&saved[0]);
    let before = modified(&at);
    let again = Centered::new(Some(&dir), true).face(face.clone());
    assert_ne!(again.style().family, face.style().family);
    assert_eq!(modified(&at), before);
    assert_eq!(files(&dir), saved);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bundled_font_and_a_size_with_nothing_to_move_draw_as_they_are() {
    let dir = state("plain");
    let mut centered = Centered::new(Some(&dir), true);
    let bundled = Font::jetbrains_mono(14.0).at(2.0).unwrap();
    assert_eq!(
        centered.face(bundled.clone()).style().family,
        bundled.style().family
    );
    // 17.5 pt at 2x is 35 px an em: Source Code Pro's 0.6 em advance is 21 px, the cell exactly.
    let still = Font::from_family(&family(), 17.5).unwrap().at(2.0).unwrap();
    assert_eq!(units(&still), 0);
    assert_eq!(
        centered.face(still.clone()).style().family,
        still.style().family
    );
    assert!(files(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_thread_makes_them_and_the_face_draws_from_them_once_taken() {
    let dir = state("thread");
    let face = off_center(2.4);
    assert_ne!(units(&face), 0);
    let (woke, wakes) = mpsc::channel();
    let woke = Mutex::new(woke);
    let wake: rune::Waker = Arc::new(move || {
        let _ = woke.lock().unwrap().send(());
    });
    let mut centered = Centered::new(Some(&dir), false);
    // Asked for before there's a waker, it draws as it is and nothing is built yet.
    let first = centered.face(face.clone());
    assert_eq!(first.style().family, face.style().family);
    let wait = |ms| wakes.recv_timeout(std::time::Duration::from_millis(ms));
    assert!(wait(200).is_err());
    assert!(!centered.take_built());
    assert!(files(&dir).is_empty());
    // With one, the build that waited for it starts.
    centered.start(wake);
    wait(10_000).unwrap();
    assert!(centered.take_built());
    assert!(!centered.take_built(), "taken once");
    let then = centered.face(face.clone());
    assert_ne!(then.style().family, face.style().family);
    assert_eq!(files(&dir).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_face_with_new_bytes_replaces_its_old_files() {
    let dir = state("replace").join("fonts/centered");
    save(
        &dir,
        "Mono_Book",
        "Mono_Book-0001-",
        "Mono_Book-0001-+6u.otf",
        b"one",
    )
    .unwrap();
    save(
        &dir,
        "Mono_BookItalic",
        "Mono_BookItalic-0001-",
        "Mono_BookItalic-0001-+6u.otf",
        b"i",
    )
    .unwrap();
    // Another shift of the same bytes stays; the same face's files for other bytes go.
    save(
        &dir,
        "Mono_Book",
        "Mono_Book-0001-",
        "Mono_Book-0001--5u.otf",
        b"two",
    )
    .unwrap();
    save(
        &dir,
        "Mono_Book",
        "Mono_Book-0002-",
        "Mono_Book-0002-+6u.otf",
        b"new",
    )
    .unwrap();
    let root = dir.parent().unwrap().parent().unwrap();
    assert_eq!(
        files(root),
        ["Mono_Book-0002-+6u.otf", "Mono_BookItalic-0001-+6u.otf"]
    );
    let _ = std::fs::remove_dir_all(root);
}

/// Operator Mono 18.7 pt × 2 in a cell 20% wider (32 px): FreeType's face is its rounded 27 px
/// advance, so Ghostty moves it 2.5 px rounded, 3; CoreText moves the exact fraction.
#[test]
fn the_shift_is_ghosttys_for_this_platforms_face() {
    let exact = super::shift(32.0, 27.43);
    if terminal::face::FREETYPE {
        assert_eq!(exact, 3.0);
    } else {
        assert_eq!(exact, font_shift::ghostty_dx(32.0, 27.43));
    }
}
