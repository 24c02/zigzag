//! View › Density Map: where stitches pile up. Needle penetrations are
//! counted in 1 mm cells (smoothed over their neighbours) and the cells
//! with too many are tinted, yellow then red, over the design, as
//! Ink/Stitch's density map does. Heavy spots stiffen the fabric, break
//! needles and pucker thin cotton.

use crate::canvas::View;
use eframe::egui::{self, Color32, Rect};
use zigzag::design::Design;
use zigzag::geom::P;

/// Cell size, units (1 mm).
const CELL: f64 = 10.0;
/// Cap the density grid so outlier coordinates can't OOM.
const MAX_CELLS: usize = 250_000;
/// Needle penetrations per mm² that count as heavy, and as too heavy.
/// A single tatami fill runs about 1 per mm², a satin about 2; fills
/// stacked three deep pass 2.5, satin over two fills 4.
pub const HEAVY: f64 = 2.5;
pub const TOO_HEAVY: f64 = 4.0;

pub struct DensityMap {
    origin: P,
    cell: f64,
    cols: usize,
    rows: usize,
    /// Penetrations per mm² at each cell, smoothed.
    per_mm2: Vec<f32>,
}

impl DensityMap {
    pub fn of(d: &Design) -> DensityMap {
        let b = d.bounds();
        if b.is_empty()
            || !b.min.x.is_finite()
            || !b.min.y.is_finite()
            || !b.max.x.is_finite()
            || !b.max.y.is_finite()
        {
            return DensityMap {
                origin: P::default(),
                cell: CELL,
                cols: 0,
                rows: 0,
                per_mm2: Vec::new(),
            };
        }
        let mut cell = CELL;
        let (mut origin, cols, rows);
        loop {
            origin = P::new(
                (b.min.x / cell).floor() * cell,
                (b.min.y / cell).floor() * cell,
            );
            let cf = ((b.max.x - origin.x) / cell).ceil().max(1.0);
            let rf = ((b.max.y - origin.y) / cell).ceil().max(1.0);
            if cf.is_finite()
                && rf.is_finite()
                && cf < MAX_CELLS as f64
                && rf < MAX_CELLS as f64
                && (cf as usize + 1)
                    .checked_mul(rf as usize + 1)
                    .is_some_and(|n| n <= MAX_CELLS)
            {
                cols = cf as usize + 1;
                rows = rf as usize + 1;
                break;
            }
            let span_x = (b.max.x - b.min.x).max(cell);
            let span_y = (b.max.y - b.min.y).max(cell);
            let next = ((span_x * span_y) / (MAX_CELLS as f64 * 0.85))
                .sqrt()
                .max(span_x.max(span_y) / (MAX_CELLS as f64 * 0.5))
                .max(cell * 1.5);
            if !next.is_finite() {
                return DensityMap {
                    origin: P::default(),
                    cell: CELL,
                    cols: 0,
                    rows: 0,
                    per_mm2: Vec::new(),
                };
            }
            cell = next;
        }
        let mut counts = vec![0u32; cols * rows];
        for p in d.blocks.iter().flat_map(|b| &b.runs).flat_map(|r| &r.pts) {
            if !p.x.is_finite() || !p.y.is_finite() {
                continue;
            }
            let cx = ((p.x - origin.x) / cell).floor();
            let cy = ((p.y - origin.y) / cell).floor();
            if cx >= 0.0 && cy >= 0.0 && (cx as usize) < cols && (cy as usize) < rows {
                counts[cy as usize * cols + cx as usize] += 1;
            }
        }
        // Smooth over the eight neighbours, so a cell on a stitch boundary
        // reads like its surroundings, normalized by cell area (mm²).
        let cell_mm2 = ((cell / 10.0) * (cell / 10.0)) as f32;
        let mut per_mm2 = vec![0.0f32; cols * rows];
        for y in 0..rows {
            for x in 0..cols {
                let (mut sum, mut n) = (0u32, 0u32);
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                        if xx >= 0 && yy >= 0 && (xx as usize) < cols && (yy as usize) < rows {
                            sum += counts[yy as usize * cols + xx as usize];
                            n += 1;
                        }
                    }
                }
                per_mm2[y * cols + x] = sum as f32 / (n.max(1) as f32 * cell_mm2);
            }
        }
        DensityMap {
            origin,
            cell,
            cols,
            rows,
            per_mm2,
        }
    }

    /// The heaviest cell, per mm².
    pub fn peak(&self) -> f32 {
        self.per_mm2.iter().copied().fold(0.0, f32::max)
    }

    /// Cells at or above `HEAVY`.
    pub fn heavy_cells(&self) -> usize {
        self.per_mm2.iter().filter(|&&v| v >= HEAVY as f32).count()
    }

    pub fn draw(&self, painter: &egui::Painter, rect: Rect, view: &View) {
        if self.cols == 0 || self.rows == 0 || !self.cell.is_finite() || self.cell <= 0.0 {
            return;
        }
        let lo = view.to_design(rect, rect.min);
        let hi = view.to_design(rect, rect.max);
        let (min_x, max_x) = (lo.x.min(hi.x), lo.x.max(hi.x));
        let (min_y, max_y) = (lo.y.min(hi.y), lo.y.max(hi.y));
        if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
            return;
        }
        let x0 = ((min_x - self.origin.x) / self.cell).floor().max(0.0) as usize;
        let y0 = ((min_y - self.origin.y) / self.cell).floor().max(0.0) as usize;
        let x1 = (((max_x - self.origin.x) / self.cell).ceil().max(0.0) as usize).min(self.cols);
        let y1 = (((max_y - self.origin.y) / self.cell).ceil().max(0.0) as usize).min(self.rows);
        for y in y0..y1 {
            for x in x0..x1 {
                let v = self.per_mm2[y * self.cols + x] as f64;
                if v < HEAVY {
                    continue;
                }
                let t = ((v - HEAVY) / (TOO_HEAVY - HEAVY)).clamp(0.0, 1.0) as f32;
                let c = Color32::from_rgba_unmultiplied(
                    255,
                    (210.0 * (1.0 - t)) as u8 + 20,
                    20,
                    (90.0 + 90.0 * t) as u8,
                );
                let a = view.to_screen(
                    rect,
                    P::new(
                        self.origin.x + x as f64 * self.cell,
                        self.origin.y + y as f64 * self.cell,
                    ),
                );
                let b = view.to_screen(
                    rect,
                    P::new(
                        self.origin.x + (x + 1) as f64 * self.cell,
                        self.origin.y + (y + 1) as f64 * self.cell,
                    ),
                );
                let r = Rect::from_two_pos(a, b);
                if r.intersects(rect) {
                    painter.rect_filled(r, 0.0, c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zigzag::design::{Block, Run};

    fn grid(spacing: f64, passes: usize) -> Design {
        // A 10 × 10 mm area stitched in rows `spacing` apart, `passes` times over.
        let mut pts = Vec::new();
        for _ in 0..passes {
            let mut y = 0.0;
            while y <= 100.0 {
                let mut x = 0.0;
                while x <= 100.0 {
                    pts.push(P::new(x, y));
                    x += 30.0;
                }
                y += spacing;
            }
        }
        Design {
            blocks: vec![Block {
                color: [0; 3],
                runs: vec![Run {
                    pts,
                    trim_before: false,
                }],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn one_fill_is_fine_and_three_on_top_of_each_other_are_heavy() {
        let one = DensityMap::of(&grid(3.0, 1));
        assert!(one.peak() < HEAVY as f32, "{}", one.peak());
        assert_eq!(one.heavy_cells(), 0);
        let three = DensityMap::of(&grid(3.0, 3));
        assert!(three.peak() >= HEAVY as f32, "{}", three.peak());
        assert!(three.heavy_cells() > 20);
    }

    #[test]
    fn empty_and_outlier_designs_do_not_oom_or_panic() {
        let empty = DensityMap::of(&Design::default());
        assert_eq!(empty.peak(), 0.0);
        assert_eq!(empty.heavy_cells(), 0);
        let outlier = Design {
            blocks: vec![Block {
                color: [0; 3],
                runs: vec![Run {
                    pts: vec![P::new(0.0, 0.0), P::new(1e6, 1e6)],
                    trim_before: false,
                }],
            }],
            ..Default::default()
        };
        let m = DensityMap::of(&outlier);
        assert!(m.cols * m.rows <= MAX_CELLS);
        assert!(m.peak().is_finite());
    }
}
