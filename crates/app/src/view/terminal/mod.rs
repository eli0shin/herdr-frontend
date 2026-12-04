pub mod centered;
pub mod cursor;
pub mod font;
pub mod glyph;
pub mod images;
pub mod look;
pub mod rows;
pub mod scrollbar;
pub mod sprite;

use std::cell::RefCell;
use std::sync::Arc;

use rune::{Color, El, OptionAsAlt, Shape, Transition, canvas, el, grid, text};
use terminal::{Padding, Row, Snapshot};

use self::font::Face;
use self::images::ImageCache;
use self::look::{Look, color};
use self::rows::RowCache;

pub struct TerminalPane {
    pub key: String,
    pub snapshot: Snapshot,
    pub focused: bool,
    pub padding: Padding,
    pub preedit: Option<String>,
    pub option_as_alt: OptionAsAlt,
    pub ahead: f32,
    pub terminal: u64,
    rows: RefCell<RowCache>,
    above: RefCell<RowCache>,
    below: RefCell<RowCache>,
    images: RefCell<ImageCache>,
}

impl TerminalPane {
    pub fn new(key: impl Into<String>, snapshot: Snapshot) -> TerminalPane {
        TerminalPane {
            key: key.into(),
            snapshot,
            focused: false,
            padding: Padding::default(),
            preedit: None,
            option_as_alt: OptionAsAlt::Both,
            ahead: 0.0,
            terminal: 0,
            rows: RefCell::new(RowCache::default()),
            above: RefCell::new(RowCache::default()),
            below: RefCell::new(RowCache::default()),
            images: RefCell::new(ImageCache::default()),
        }
    }

    pub fn show(&mut self, snapshot: Snapshot) {
        self.snapshot = snapshot;
    }

    pub fn rows_built(&self) -> usize {
        self.rows.borrow().built
    }

    pub fn nudge(&self) -> f32 {
        let s = &self.snapshot;
        let bar = s.scrollbar;
        let offset = bar.offset as f64;
        let bottom = bar.total.saturating_sub(bar.len).max(bar.offset) as f64;
        let top = (offset - f64::from(s.nudge) - f64::from(self.ahead)).clamp(0.0, bottom);
        ((offset - top) as f32).clamp(-(s.below.len() as f32), s.above.len() as f32)
    }

    pub fn nudge_px(&self, face: &Face) -> f32 {
        (self.nudge() * face.metrics.cell_height as f32).round()
    }

    pub fn worker_nudge_px(&self, face: &Face) -> f32 {
        let rows = (self.nudge() + terminal::ON_ROW).floor();
        self.nudge_px(face) - rows * face.metrics.cell_height as f32
    }

    pub fn images_held(&self) -> usize {
        self.images.borrow().len()
    }

    pub fn view(&self, face: &Face, look: &Look, under: Color) -> El {
        self.draw(
            &self.key,
            self.focused,
            self.padding,
            face,
            look,
            under,
            true,
        )
        .transition(Transition::none())
    }

    pub fn view_in(&self, pane_h: f32, face: &Face, look: &Look, under: Color) -> El {
        let padding = Padding {
            top: top_padding(pane_h, face),
            ..self.padding
        };
        self.draw(&self.key, self.focused, padding, face, look, under, true)
            .transition(Transition::none())
    }

    pub fn view_as(&self, key: &str, focused: bool, face: &Face, look: &Look, under: Color) -> El {
        self.draw(key, focused, self.padding, face, look, under, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        key: &str,
        focused: bool,
        padding: Padding,
        face: &Face,
        look: &Look,
        under: Color,
        whole: bool,
    ) -> El {
        let snapshot = &self.snapshot;
        let cursor_focused = focused || snapshot.copy.is_some();
        let (cell_w, cell_h) = face.cell_pt();
        let (grid_w, grid_h) = (
            f32::from(snapshot.cols) * cell_w,
            f32::from(snapshot.rows) * cell_h,
        );
        let nudge = self.nudge();
        let above = &snapshot.above[snapshot.above.len() - nudge.max(0.0).ceil() as usize..];
        let below = &snapshot.below[..(-nudge).max(0.0).ceil() as usize];
        let layers = self.images.borrow_mut().layers(
            snapshot,
            face,
            (grid_w, grid_h),
            (above.len() as u16, below.len() as u16),
        );
        let (fills, rows, atlas, spill) = {
            let mut cache = self.rows.borrow_mut();
            let (fills, rows) = if layers.below_text.is_some() {
                let (fills, text) = cache.split(&snapshot.screen, &snapshot.colors, face, look);
                (Some(fills), text)
            } else {
                (
                    None,
                    cache.rows(&snapshot.screen, &snapshot.colors, face, look),
                )
            };
            (
                fills,
                rows,
                std::mem::take(&mut cache.atlas),
                std::mem::take(&mut cache.spill),
            )
        };
        terminal::latency::mark(terminal::latency::Stage::Built, self.terminal);
        let fills = fills.map(|rows| {
            grid(snapshot.cols, cell_w, cell_h, rows)
                .key("screen-backgrounds")
                .absolute(0.0, 0.0)
                .size(grid_w, grid_h)
                .a11y_hidden()
                .inert()
        });
        let mut screen = grid(snapshot.cols, cell_w, cell_h, rows)
            .key("screen")
            .label(if snapshot.title.is_empty() {
                "Terminal".to_owned()
            } else {
                snapshot.title.clone()
            })
            .size(grid_w, grid_h);
        if let Some(place) = cursor::place(snapshot, true) {
            screen = screen.grid_caret(place.col, place.row);
        }
        let s = face.scale;
        let mut at_grid = el()
            .absolute(
                padding.left as f32 / s,
                (padding.top as f32 + self.nudge_px(face)) / s,
            )
            .size(grid_w, grid_h)
            .instant_changes();
        if whole {
            at_grid = at_grid.transition(Transition::none());
        }
        let background = color(snapshot.colors.background);
        let pane = el().key(key.to_owned()).w_full().h_full();
        let pane = if background == under {
            pane
        } else {
            pane.fill(background)
        };
        pane.clip_soft(0.0)
            .child(
                at_grid
                    .children(layers.below_background)
                    .children(fills)
                    .children(layers.below_text)
                    .children(edge_rows(&self.above, snapshot, above, false, face, look))
                    .children(edge_rows(&self.below, snapshot, below, true, face, look))
                    .child(screen)
                    .children(spill_view(&spill, face, grid_w, grid_h))
                    .children(atlas.iter().map(|(row, cell)| cell.view(*row, face)))
                    .children(cursor::overlay(snapshot, cursor_focused, face, look))
                    .children(layers.above_text)
                    .children(self.ime(focused, face)),
            )
            .children(top_margin(snapshot, padding.top, face))
    }

    fn ime(&self, focused: bool, face: &Face) -> Option<El> {
        if !focused {
            return None;
        }
        let snapshot = &self.snapshot;
        let (col, row) = snapshot.cursor.position?;
        let (cell_w, cell_h) = face.cell_pt();
        let (x, y) = (f32::from(col) * cell_w, f32::from(row) * cell_h);
        let caret = el()
            .key("ime")
            .absolute(0.0, 0.0)
            .size(cell_w, cell_h)
            .a11y_hidden()
            .ime_cursor()
            .ime_option_as_alt_mode(self.option_as_alt);
        let mut at = el()
            .key("ime-at")
            .absolute(x, y)
            .inert()
            .instant_changes()
            .transition(Transition::none())
            .child(caret);
        if let Some(composing) = self.preedit.as_deref().filter(|t| !t.is_empty()) {
            let colors = &snapshot.colors;
            let line = 1.0 / face.scale;
            at = at.child(
                el().key("preedit")
                    .absolute(0.0, 0.0)
                    .h(cell_h)
                    .fill(color(colors.background))
                    .child(
                        text(composing.to_owned())
                            .key("preedit-text")
                            .font(face.style())
                            .color(color(colors.foreground)),
                    )
                    .child(
                        el().absolute(0.0, cell_h - line)
                            .w_full()
                            .h(line)
                            .fill(color(colors.foreground)),
                    ),
            );
        }
        Some(at)
    }
}

pub fn top_padding(pane_h: f32, face: &Face) -> u32 {
    let height = (pane_h * face.scale + 1e-3).floor().max(0.0) as u32;
    let cell = face.metrics.cell_height;
    if height >= cell {
        height % cell.max(1)
    } else {
        0
    }
}

fn top_margin(snapshot: &Snapshot, top: u32, face: &Face) -> Option<El> {
    (top > 0).then(|| {
        el().key("top-margin")
            .absolute(0.0, 0.0)
            .w_full()
            .h(top as f32 / face.scale)
            .fill(color(snapshot.colors.background))
            .a11y_hidden()
            .inert()
            .transition(Transition::none())
    })
}

fn edge_rows(
    cache: &RefCell<RowCache>,
    snapshot: &Snapshot,
    rows: &[Arc<Row>],
    below: bool,
    face: &Face,
    look: &Look,
) -> Option<El> {
    let mut cache = cache.borrow_mut();
    let built = cache.rows(rows, &snapshot.colors, face, look);
    if rows.is_empty() {
        return None;
    }
    let (atlas, spill) = (
        std::mem::take(&mut cache.atlas),
        std::mem::take(&mut cache.spill),
    );
    let (cell_w, cell_h) = face.cell_pt();
    let (w, h) = (
        f32::from(snapshot.cols) * cell_w,
        rows.len() as f32 * cell_h,
    );
    let y = if below {
        f32::from(snapshot.rows) * cell_h
    } else {
        -h
    };
    Some(
        el().key(if below { "below" } else { "above" })
            .absolute(0.0, y)
            .size(w, h)
            .a11y_hidden()
            .inert()
            .child(grid(snapshot.cols, cell_w, cell_h, built).size(w, h))
            .children(spill_view(&spill, face, w, h))
            .children(atlas.iter().map(|(row, cell)| cell.view(*row, face))),
    )
}

fn spill_view(spill: &[(u16, rows::Spill)], face: &Face, grid_w: f32, grid_h: f32) -> Option<El> {
    if spill.is_empty() {
        return None;
    }
    let cell_h = face.metrics.cell_height as i32;
    let mut shape = Shape::new();
    for (row, boxes) in spill {
        let dy = i32::from(*row) * cell_h;
        for &(b, color) in boxes.iter() {
            let b = sprite::AlphaBox {
                y0: b.y0 + dy,
                y1: b.y1 + dy,
                ..b
            };
            shape = shape.fill(sprite::alpha_box_pt(b, 0, face.scale), color);
        }
    }
    Some(
        canvas(shape)
            .key("spill")
            .absolute(0.0, 0.0)
            .size(grid_w, grid_h)
            .a11y_hidden()
            .inert(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::terminal::look::arctic;
    use terminal::{Config, OVERSCAN, Vt};

    fn scrolled(then: impl FnOnce(&mut Vt)) -> Snapshot {
        let mut vt = Vt::new(&Config {
            cols: 20,
            rows: 10,
            theme: arctic().0,
            ..Config::default()
        });
        let lines: String = (1..=100).map(|i| format!("line {i}\r\n")).collect();
        vt.write(lines.as_bytes());
        then(&mut vt);
        vt.snapshot()
    }

    #[test]
    fn the_workers_part_row_is_the_drawn_nudge_less_whole_rows() {
        let face = font::Font::jetbrains_mono(14.0).at(2.0).unwrap();
        let cell = face.metrics.cell_height as f32;
        let mut pane = TerminalPane::new("pane-1", scrolled(|vt| vt.scroll_rows(20.995, 1)));
        assert!((pane.nudge() - 0.995).abs() < 1e-4);
        assert_eq!(pane.nudge_px(&face), cell);
        assert_eq!(pane.worker_nudge_px(&face), pane.nudge_px(&face));
        pane.ahead = 2.0;
        assert_eq!(
            pane.worker_nudge_px(&face),
            pane.nudge_px(&face) - 2.0 * cell
        );
        assert_eq!(pane.worker_nudge_px(&face), cell);
        let mut pane = TerminalPane::new("pane-1", scrolled(|vt| vt.scroll_rows(20.0, 1)));
        pane.ahead = 1.999_999_9;
        assert_eq!(pane.worker_nudge_px(&face), 0.0);
        let mut pane = TerminalPane::new("pane-1", scrolled(|vt| vt.scroll_rows(20.25, 1)));
        pane.ahead = -3.0;
        assert_eq!(pane.nudge(), -2.75);
        assert_eq!(pane.worker_nudge_px(&face), (0.25 * cell).round());
    }

    #[test]
    fn the_nudge_runs_ahead_of_the_snapshot_as_far_as_its_rows_reach() {
        let mut pane = TerminalPane::new("pane-1", scrolled(|_| {}));
        assert_eq!(pane.nudge(), 0.0, "on its rows at the bottom");
        pane.ahead = 2.5;
        assert_eq!(pane.nudge(), 2.5);
        pane.ahead = -1.0;
        assert_eq!(pane.nudge(), 0.0);
        pane.ahead = 40.0;
        assert_eq!(pane.nudge(), f32::from(OVERSCAN));

        pane.show(scrolled(|vt| vt.scroll_rows(20.25, 1)));
        pane.ahead = 0.0;
        assert_eq!(pane.nudge(), 0.25);
        pane.ahead = -3.0;
        assert_eq!(pane.nudge(), -2.75, "rows below come into view");
        pane.ahead = -40.0;
        assert_eq!(pane.nudge(), -f32::from(OVERSCAN));

        pane.show(scrolled(|vt| vt.scroll(terminal::Scroll::Row(1))));
        pane.ahead = 5.0;
        assert_eq!(pane.nudge(), 1.0);
    }
}
