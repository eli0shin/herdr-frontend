//! An outline's coverage of each pixel, by exact area, as FreeType's smooth rasterizer reckons it
//! (`ftgrays.c`): each line between two points adds the signed area it closes to the right of
//! it to the cells it crosses, row by row, and a running sum along each row gives a pixel's
//! coverage, non-zero winding clamped to full. Curves are flattened into lines first.
//!
//! zeno, which Rune's text stack carries, rasterizes this way too, in FreeType's own fixed point;
//! it isn't one of the app's dependencies, and this one is measured against Ghostty's pixels
//! (`docs/research/linux.md` "The glyph atlas on Linux").

/// A `width` × `height` pixel mask an outline is drawn into, y down.
pub struct Coverage {
    width: usize,
    height: usize,
    /// Per row, `width + 1` cells: what each pixel adds to the running sum along the row.
    cells: Vec<f64>,
}

/// Lines a curve is cut into per pixel of its rough length: fine enough that the flattened
/// curve's coverage is within a level of the curve's.
const PER_PIXEL: f64 = 1.0;

impl Coverage {
    pub fn new(width: usize, height: usize) -> Coverage {
        Coverage {
            width,
            height,
            cells: vec![0.0; (width + 1) * height],
        }
    }

    /// A line from `(x0, y0)` to `(x1, y1)`, in pixels.
    pub fn line(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        if y0 == y1 || !(y0.is_finite() && y1.is_finite() && x0.is_finite() && x1.is_finite()) {
            return;
        }
        // Down the rows, the winding is the line's direction.
        let (dir, (xa, ya), (xb, yb)) = if y0 < y1 {
            (1.0, (x0, y0), (x1, y1))
        } else {
            (-1.0, (x1, y1), (x0, y0))
        };
        let dxdy = (xb - xa) / (yb - ya);
        let first = ya.floor().max(0.0) as usize;
        let last = (yb.ceil().max(0.0) as usize).min(self.height);
        for row in first..last {
            let top = ya.max(row as f64);
            let bottom = yb.min(row as f64 + 1.0);
            if bottom <= top {
                continue;
            }
            let xt = xa + (top - ya) * dxdy;
            let xbt = xa + (bottom - ya) * dxdy;
            self.row(row, xt, xbt, (bottom - top) * dir);
        }
    }

    /// The part of a line within `row`, from `x0` at its top to `x1` at its bottom, `dy` tall
    /// (signed by its winding): split where it crosses a pixel's side, each piece adding to the
    /// pixel it's in.
    fn row(&mut self, row: usize, x0: f64, x1: f64, dy: f64) {
        let (l, r) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
        let start = l.floor();
        if r - start <= 1.0 || r - l < 1e-12 {
            self.cell(row, start, (l + r) / 2.0, dy);
            return;
        }
        let per_x = dy / (r - l);
        let mut from = l;
        let mut edge = start + 1.0;
        while from < r {
            let to = edge.min(r);
            self.cell(row, edge - 1.0, (from + to) / 2.0, per_x * (to - from));
            from = to;
            edge += 1.0;
        }
    }

    /// A piece `dy` tall in the pixel whose left side is at `left`, its middle at `x`: the part of
    /// the pixel right of it is covered, and every pixel after it in the row.
    fn cell(&mut self, row: usize, left: f64, x: f64, dy: f64) {
        let at = row * (self.width + 1);
        if left < 0.0 {
            self.cells[at] += dy;
            return;
        }
        let i = left as usize;
        if i >= self.width {
            return;
        }
        let f = (x - left).clamp(0.0, 1.0);
        self.cells[at + i] += dy * (1.0 - f);
        self.cells[at + i + 1] += dy * f;
    }

    /// A quadratic curve from `p0` through control `c` to `p1`.
    pub fn quad(&mut self, p0: (f64, f64), c: (f64, f64), p1: (f64, f64)) {
        let length = dist(p0, c) + dist(c, p1);
        let n = ((length * PER_PIXEL).ceil() as usize).clamp(1, 256);
        let mut last = p0;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let p = (
                u * u * p0.0 + 2.0 * u * t * c.0 + t * t * p1.0,
                u * u * p0.1 + 2.0 * u * t * c.1 + t * t * p1.1,
            );
            self.line(last.0, last.1, p.0, p.1);
            last = p;
        }
    }

    /// A cubic curve from `p0` through controls `c0` and `c1` to `p1`.
    pub fn cubic(&mut self, p0: (f64, f64), c0: (f64, f64), c1: (f64, f64), p1: (f64, f64)) {
        let length = dist(p0, c0) + dist(c0, c1) + dist(c1, p1);
        let n = ((length * PER_PIXEL).ceil() as usize).clamp(1, 256);
        let mut last = p0;
        for i in 1..=n {
            let t = i as f64 / n as f64;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            let p = (
                a * p0.0 + b * c0.0 + c * c1.0 + d * p1.0,
                a * p0.1 + b * c0.1 + c * c1.1 + d * p1.1,
            );
            self.line(last.0, last.1, p.0, p.1);
            last = p;
        }
    }

    /// The mask, row by row: each pixel's coverage as 0 to 255.
    pub fn alpha(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * self.height);
        for row in self.cells.chunks_exact(self.width + 1) {
            let mut sum = 0.0;
            for cell in &row[..self.width] {
                sum += cell;
                out.push((sum.abs().min(1.0) * 255.0).round() as u8);
            }
        }
        out
    }
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(c: &mut Coverage, x0: f64, y0: f64, x1: f64, y1: f64) {
        c.line(x0, y0, x1, y0);
        c.line(x1, y0, x1, y1);
        c.line(x1, y1, x0, y1);
        c.line(x0, y1, x0, y0);
    }

    #[test]
    fn a_rectangle_covers_its_pixels_and_the_parts_of_its_edges() {
        let mut c = Coverage::new(4, 2);
        // From x 0.5 to 2.25, the whole of row 0 and half of row 1.
        rect(&mut c, 0.5, 0.0, 2.25, 1.5);
        let a = c.alpha();
        assert_eq!(&a[..4], &[128, 255, 64, 0]);
        assert_eq!(&a[4..], &[64, 128, 32, 0]);
    }

    #[test]
    fn either_winding_covers_and_overlaps_dont_overflow() {
        let mut c = Coverage::new(2, 1);
        rect(&mut c, 0.0, 0.0, 2.0, 1.0);
        // The same rectangle the other way round cancels; again the same way stays full.
        let mut twice = Coverage::new(2, 1);
        rect(&mut twice, 0.0, 0.0, 2.0, 1.0);
        rect(&mut twice, 0.0, 0.0, 2.0, 1.0);
        assert_eq!(c.alpha(), [255, 255]);
        assert_eq!(twice.alpha(), [255, 255]);
        let mut back = Coverage::new(2, 1);
        back.line(0.0, 0.0, 0.0, 1.0);
        back.line(0.0, 1.0, 2.0, 1.0);
        back.line(2.0, 1.0, 2.0, 0.0);
        back.line(2.0, 0.0, 0.0, 0.0);
        assert_eq!(back.alpha(), [255, 255]);
    }

    #[test]
    fn a_diagonal_edge_covers_by_area() {
        // The triangle below the diagonal of a 1-pixel square covers half of it.
        let mut c = Coverage::new(1, 1);
        c.line(0.0, 0.0, 1.0, 1.0);
        c.line(1.0, 1.0, 0.0, 1.0);
        c.line(0.0, 1.0, 0.0, 0.0);
        assert_eq!(c.alpha(), [128]);
    }

    #[test]
    fn a_disc_of_curves_covers_about_pi_r_squared() {
        let mut c = Coverage::new(20, 20);
        // Four quarter circles of radius 8 around (10, 10), as cubics.
        let k = 0.552_284_75 * 8.0;
        let (x, y, r) = (10.0, 10.0, 8.0);
        c.cubic((x + r, y), (x + r, y + k), (x + k, y + r), (x, y + r));
        c.cubic((x, y + r), (x - k, y + r), (x - r, y + k), (x - r, y));
        c.cubic((x - r, y), (x - r, y - k), (x - k, y - r), (x, y - r));
        c.cubic((x, y - r), (x + k, y - r), (x + r, y - k), (x + r, y));
        let area: f64 = c.alpha().iter().map(|&a| f64::from(a) / 255.0).sum();
        let want = std::f64::consts::PI * r * r;
        assert!((area - want).abs() < 0.5, "{area} for {want}");
    }
}
