use std::collections::HashMap;

use rune::{El, Pixels, PixelsWrap, el};
use terminal::{ImageLayer, Placement, Snapshot};

use super::font::Face;

#[derive(Default)]
pub struct ImageCache {
    pixels: HashMap<u64, Pixels>,
}

#[derive(Default)]
pub struct Layers {
    pub below_background: Option<El>,
    pub below_text: Option<El>,
    pub above_text: Option<El>,
}

impl ImageCache {
    pub fn len(&self) -> usize {
        self.pixels.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pixels.is_empty()
    }

    pub fn layers(
        &mut self,
        snapshot: &Snapshot,
        face: &Face,
        grid: (f32, f32),
        edge: (u16, u16),
    ) -> Layers {
        self.pixels
            .retain(|g, _| snapshot.images.iter().any(|p| p.image.generation == *g));
        if snapshot.images.is_empty() || snapshot.cell_width == 0 || snapshot.cell_height == 0 {
            return Layers::default();
        }
        let k = (
            face.metrics.cell_width as f32 / snapshot.cell_width as f32,
            face.metrics.cell_height as f32 / snapshot.cell_height as f32,
        );
        let cell_h = face.metrics.cell_height as f32 / face.scale;
        let top = f32::from(edge.0) * cell_h;
        let height = grid.1 + top + f32::from(edge.1) * cell_h;
        let mut layers = Layers::default();
        for (layer, key) in [
            (ImageLayer::BelowBackground, "images-below-background"),
            (ImageLayer::BelowText, "images-below-text"),
            (ImageLayer::AboveText, "images-above-text"),
        ] {
            let mut images = snapshot
                .images
                .iter()
                .filter(|p| p.layer == layer)
                .peekable();
            if images.peek().is_none() {
                continue;
            }
            let children: Vec<El> = images
                .map(|p| {
                    let pixels = self.pixels(p);
                    placed(p, &pixels, face, k, top)
                })
                .collect();
            let group = el()
                .key(key)
                .absolute(0.0, -top)
                .size(grid.0, height)
                .clip_soft(0.0)
                .a11y_hidden()
                .inert()
                .children(children);
            match layer {
                ImageLayer::BelowBackground => layers.below_background = Some(group),
                ImageLayer::BelowText => layers.below_text = Some(group),
                ImageLayer::AboveText => layers.above_text = Some(group),
            }
        }
        layers
    }

    fn pixels(&mut self, p: &Placement) -> Pixels {
        self.pixels
            .entry(p.image.generation)
            .or_insert_with(|| {
                let pixels = Pixels::new();
                pixels.set(p.image.width, p.image.height, p.image.rgba.to_vec());
                pixels
            })
            .clone()
    }
}

fn placed(p: &Placement, pixels: &Pixels, face: &Face, k: (f32, f32), top: f32) -> El {
    let (cell_w, cell_h) = (
        face.metrics.cell_width as f32,
        face.metrics.cell_height as f32,
    );
    let s = face.scale;
    let x = (p.col as f32 * cell_w + p.offset_x as f32 * k.0) / s;
    let y = (p.row as f32 * cell_h + p.offset_y as f32 * k.1) / s + top;
    let (w, h) = (p.width as f32 * k.0 / s, p.height as f32 * k.1 / s);
    let image = el().absolute(x, y).size(w, h);
    let src = p.source;
    if (src.x, src.y, src.width, src.height) == (0, 0, p.image.width, p.image.height) {
        return image.pixels(pixels);
    }
    let (fx, fy) = (w / src.width as f32, h / src.height as f32);
    image.clip_soft(0.0).pixels_wrap(
        pixels,
        [
            -(src.x as f32) * fx,
            -(src.y as f32) * fy,
            p.image.width as f32 * fx,
            p.image.height as f32 * fy,
        ],
        PixelsWrap::Extend,
    )
}
