#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::support::child;

pub const AT: f64 = 0.5;
pub const START: f64 = AT - 0.05;
pub const FRAMES: usize = 40;
pub const FPS: f64 = 60.0;
pub const HOLD: f64 = 0.08;

#[derive(PartialEq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl Pixels {
    pub fn count(&self, color: [u8; 3]) -> usize {
        self.rgb.chunks(3).filter(|p| *p == color).count()
    }

    pub fn differing(&self, other: &Pixels) -> usize {
        self.rgb
            .chunks(3)
            .zip(other.rgb.chunks(3))
            .filter(|(p, q)| p != q)
            .count()
    }

    fn difference(&self, other: &Pixels) -> Option<([usize; 4], u8)> {
        let mut found: Option<([usize; 4], u8)> = None;
        for (n, (p, q)) in self.rgb.chunks(3).zip(other.rgb.chunks(3)).enumerate() {
            let delta = p
                .iter()
                .zip(q)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            if delta == 0 {
                continue;
            }
            let (x, y) = (n % self.width, n / self.width);
            let ([x0, y0, x1, y1], most) = found.get_or_insert(([x, y, x, y], 0));
            (*x0, *y0, *x1, *y1) = ((*x0).min(x), (*y0).min(y), (*x1).max(x), (*y1).max(y));
            *most = (*most).max(delta);
        }
        found
    }

    fn write_png(&self, path: &Path) {
        let file =
            std::fs::File::create(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut encoder = png::Encoder::new(
            std::io::BufWriter::new(file),
            self.width as u32,
            self.height as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&self.rgb).unwrap();
    }
}

pub struct Run {
    pub frames: Vec<Pixels>,
    pub gap: [u8; 3],
    pub start: f64,
    name: String,
    scene: String,
    script: serde_json::Value,
    area: String,
    origin: [usize; 2],
}

impl Run {
    pub fn t(&self, i: usize) -> f64 {
        self.start + i as f64 / FPS
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-frontend-frames-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(path: &Path, rect: [usize; 4], masks: &[[usize; 4]]) -> Pixels {
    let file = std::fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let channels = info.color_type.samples();
    let [x, y, w, h] = rect;
    assert!(x + w <= info.width as usize && y + h <= info.height as usize);
    let mut rgb = Vec::with_capacity(w * h * 3);
    let masked = |col: usize, row: usize| {
        masks
            .iter()
            .any(|&[mx, my, mw, mh]| (mx..mx + mw).contains(&col) && (my..my + mh).contains(&row))
    };
    for row in y..y + h {
        for col in x..x + w {
            if masked(col, row) {
                rgb.extend_from_slice(&[0, 0, 0]);
                continue;
            }
            let at = (row * info.width as usize + col) * channels;
            rgb.extend_from_slice(&buf[at..at + 3]);
        }
    }
    Pixels {
        width: w,
        height: h,
        rgb,
    }
}

fn element<'a>(tree: &'a serde_json::Value, key: &str) -> &'a serde_json::Value {
    tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["key"] == key)
        .unwrap_or_else(|| panic!("no element keyed {key}"))
}

pub fn run(name: &str, scene: &str, script: serde_json::Value, area: &str) -> Run {
    run_from(name, scene, script, area, START)
}

pub fn run_from(name: &str, scene: &str, script: serde_json::Value, area: &str, start: f64) -> Run {
    let dir = scratch(name);
    let redo = script.clone();
    let script_path = dir.join("script.json");
    std::fs::write(&script_path, script.to_string()).unwrap();
    let (out, tree) = (dir.join("frames"), dir.join("tree.json"));
    let status = child::output(
        Command::new(env!("CARGO_BIN_EXE_horde"))
            .args(["--scene", scene, "--scale", "1", "--fps", &FPS.to_string()])
            .arg("--script")
            .arg(&script_path)
            .args([
                "--start",
                &start.to_string(),
                "--frames",
                &FRAMES.to_string(),
            ])
            .arg("--out")
            .arg(&out)
            .arg("--tree")
            .arg(&tree),
    )
    .status;
    assert!(status.success(), "{scene}: {status}");

    let tree: serde_json::Value = serde_json::from_slice(&std::fs::read(&tree).unwrap()).unwrap();
    let scale = tree["scale"].as_f64().unwrap();
    let points = |e: &serde_json::Value| -> Vec<f64> {
        e["rect"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap() * scale)
            .collect()
    };
    let r = points(element(&tree, area));
    let (x0, y0) = (r[0].ceil(), r[1].ceil());
    let (x1, y1) = ((r[0] + r[2]).floor(), (r[1] + r[3]).floor());
    let rect = [x0, y0, x1 - x0, y1 - y0].map(|v| v as usize);
    let masks: Vec<[usize; 4]> = tree["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| !e["loopPhase"].is_null())
        .map(|e| {
            let r = points(e);
            let (cx, cy, radius) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, r[2].hypot(r[3]) / 2.0);
            let (x0, y0) = ((cx - radius).floor() - 1.0, (cy - radius).floor() - 1.0);
            let (x1, y1) = ((cx + radius).ceil() + 1.0, (cy + radius).ceil() + 1.0);
            [x0, y0, x1 - x0, y1 - y0].map(|v| v.max(0.0) as usize)
        })
        .collect();
    let elements = tree["elements"].as_array().unwrap();
    let gap = elements
        .iter()
        .find(|e| e["key"].as_str().is_some_and(|k| k.starts_with("gap-")))
        .or_else(|| elements.iter().find(|e| e["key"] == "main"))
        .and_then(|e| e["fill"].as_str())
        .map_or([0; 3], |fill| {
            let hex = |i: usize| u8::from_str_radix(&fill[i..i + 2], 16).unwrap();
            [hex(1), hex(3), hex(5)]
        });

    let frames = (0..FRAMES)
        .map(|i| read(&out.join(format!("frame_{i:04}.png")), rect, &masks))
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    Run {
        frames,
        gap,
        start,
        name: name.to_owned(),
        scene: scene.to_owned(),
        script: redo,
        area: area.to_owned(),
        origin: [rect[0], rect[1]],
    }
}

pub fn assert_swaps(what: &str, run: &Run, acts: f64) {
    let frames = &run.frames;
    let (before, after) = (&frames[0], &frames[frames.len() - 1]);
    assert!(
        before != after,
        "{what}: the input changed nothing on screen"
    );
    let mut swapped = None;
    for (i, frame) in frames.iter().enumerate() {
        let t = run.t(i);
        if frame == after {
            swapped.get_or_insert(i);
            continue;
        }
        assert!(
            frame == before,
            "{what}: frame {i} (t = {t:.3} s) is neither the look before the input nor after it, \
             {} of {} pixels differ from after; {}",
            frame.differing(after),
            frame.width * frame.height,
            explain(run, i),
        );
        assert!(
            swapped.is_none(),
            "{what}: frame {i} went back to before after the swap"
        );
    }
    let first = swapped.expect("the new look shows");
    assert!(
        run.t(first) <= acts + 1.5 / FPS,
        "{what}: the swap waited until frame {first}"
    );
}

fn explain(run: &Run, i: usize) -> String {
    let frames = &run.frames;
    let (before, after, frame) = (&frames[0], &frames[frames.len() - 1], &frames[i]);
    let [ox, oy] = run.origin;
    let place = |other: &Pixels| match frame.difference(other) {
        Some(([x0, y0, x1, y1], most)) => format!(
            "{} px in x {}..={}, y {}..={} of the window, by up to {most} a channel",
            frame.differing(other),
            ox + x0,
            ox + x1,
            oy + y0,
            oy + y1,
        ),
        None => "none".into(),
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("frames-failures")
        .join(&run.name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    before.write_png(&dir.join("before.png"));
    after.write_png(&dir.join("after.png"));
    frame.write_png(&dir.join(format!("frame-{i}.png")));
    let again = std::panic::catch_unwind(|| {
        let name = format!("{}-again", run.name);
        run_from(&name, &run.scene, run.script.clone(), &run.area, run.start)
    });
    let drawn_again = match again {
        Ok(again) => {
            let (first, last) = (&again.frames[0], &again.frames[again.frames.len() - 1]);
            first.write_png(&dir.join("again-before.png"));
            again.frames[i].write_png(&dir.join(format!("again-frame-{i}.png")));
            last.write_png(&dir.join("again-after.png"));
            let same = |a: &Pixels, b: &Pixels| if a == b { "the same" } else { "different" };
            format!(
                "drawn again, frame {i} is {}, the first frame {} and the last frame {}",
                same(&again.frames[i], frame),
                same(first, before),
                same(last, after),
            )
        }
        Err(_) => "drawing it again failed".into(),
    };
    format!(
        "from after: {}; from before: {}; {drawn_again}; the frames are in {}",
        place(after),
        place(before),
        dir.display(),
    )
}
