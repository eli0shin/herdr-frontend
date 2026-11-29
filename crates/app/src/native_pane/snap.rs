//! `herdr-frontend --native-snap <out.png> <width>x<height> <scale>`: the `screen-file` scene's
//! screen drawn by the native pane's renderer, offscreen, into a PNG `width` × `height` px with
//! the grid at its top left: what `pixel-diff` compares with Ghostty's capture, as it compares
//! the `--snap` of Rune's grid (`docs/research/native-panes.md` "Glyph positions").
//! `HERDR_FRONTEND_SCREEN`, `HERDR_FRONTEND_GRID` and `HERDR_FRONTEND_SETTINGS` say what it
//! draws, as for that scene.

use super::build::{self, Glyphs};
use super::metal::Gpu;
use crate::fixtures;
use crate::view::terminal::look::arctic;

pub fn snap(args: &[String]) -> Result<(), String> {
    let [out, size, scale] = args else {
        return Err(
            "usage: herdr-frontend --native-snap <out.png> <width>x<height> <scale>".into(),
        );
    };
    let (w, h) = size
        .split_once('x')
        .and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?)))
        .ok_or("the size is <width>x<height> in pixels")?;
    let scale: f32 = scale.parse().map_err(|_| "the scale is a number")?;
    let font = fixtures::screen_font()?;
    let face = font.at(scale).map_err(|e| e.to_string())?;
    let (theme, look) = arctic();
    let (bytes, cols, rows) =
        fixtures::screen_file().ok_or("HERDR_FRONTEND_SCREEN names no file")?;
    let snapshot = fixtures::replay_in(&bytes, cols, rows, &theme, &face);
    let mut gpu = Gpu::new().ok_or("no Metal device")?;
    let mut glyphs = Glyphs::default();
    let frame = build::frame(
        &snapshot,
        &face,
        &look,
        true,
        (0.0, (0, 0)),
        &mut glyphs,
        &mut gpu.textures,
    );
    let bg = snapshot.colors.background;
    let m = &face.metrics;
    let rgba = gpu
        .render(
            &frame,
            (cols, rows),
            (m.cell_width, m.cell_height),
            [bg.r, bg.g, bg.b, 255],
            (w, h),
        )
        .ok_or("the render failed")?;
    let file = std::fs::File::create(out).map_err(|e| format!("{out}: {e}"))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
    Ok(())
}
