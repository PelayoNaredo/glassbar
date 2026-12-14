//! Widget grid metrics in physical pixels: the single source for cells, gaps and sizes.
//! All integer pixels: cell and gap are rounded once per scale, and every edge is `origin + k·pitch`.

use super::{Sz, CELL, CELL_GAP};

/// Outer margin in widget DIP (× `ZOOM` ≈ 24 real DIP) between the grid and the work area edge.
pub const MARGIN: f32 = 28.0;

/// Outer margin in pixels.
pub fn margin_px(s: f32) -> i32 { (MARGIN * s).round() as i32 }

/// Cell and gap in pixels: of the floor/ceil candidates, the pair closest to ideal over 1-4 cell spans
/// (e.g. 183 + 21 at 125 %, not 183 + 22, which makes a Band 2.5 px too wide). Ties favour plain rounding.
pub fn cell_px(s: f32) -> (i32, i32) {
    let (ic, ig) = (CELL * s, CELL_GAP * s);
    let both = |v: f32| { let r = v.round(); [r, if r > v { v.floor() } else { v.ceil() }] };
    let err = |c: f32, g: f32| (1..=4).map(|n| { let n = n as f32; ((n * c + (n - 1.0) * g) - (n * ic + (n - 1.0) * ig)).abs() }).fold(0.0f32, f32::max);
    let mut best = (ic.round(), ig.round(), f32::MAX);
    for c in both(ic) {
        for g in both(ig) {
            let e = err(c, g);
            if e < best.2 - 1e-3 { best = (c, g, e); }
        }
    }
    ((best.0 as i32).max(1), (best.1 as i32).max(1))
}

pub fn gap_px(s: f32) -> i32 { cell_px(s).1 }

/// From the start of one cell to the next (pixels).
pub fn pitch_px(s: f32) -> i32 { let (c, g) = cell_px(s); c + g }

/// Length of `n` consecutive cells including their `n − 1` gaps.
pub fn span_px(n: u32, s: f32) -> i32 {
    let (c, g) = cell_px(s);
    let n = n.max(1) as i32;
    n * c + (n - 1) * g
}

pub fn size_px(z: Sz, s: f32) -> (i32, i32) { let (c, r) = z.cells(); (span_px(c, s), span_px(r, s)) }

/// DIP size a widget is drawn at for that scale: its whole window divided by the scale.
pub fn dims_at(z: Sz, s: f32) -> (f32, f32) { let (w, h) = size_px(z, s); (w as f32 / s, h as f32 / s) }

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::ZOOM;

    const SCALES: [f32; 4] = [1.0, 1.25, 1.5, 1.75];

    /// (left, top, right, bottom) of `nc`×`nr` cells at (c, r) on a grid with origin (ox, oy).
    fn cell(ox: i32, oy: i32, s: f32, c: i32, r: i32, nc: u32, nr: u32) -> (i32, i32, i32, i32) {
        let p = pitch_px(s);
        let (x, y) = (ox + c * p, oy + r * p);
        (x, y, x + span_px(nc, s), y + span_px(nr, s))
    }

    #[test]
    fn gaps_equal_horizontal_and_vertical() {
        for dpi in SCALES {
            let s = dpi * ZOOM;
            let g = gap_px(s);
            // Odd origin on purpose.
            for c in 0..12 {
                for r in 0..6 {
                    let a = cell(31, 47, s, c, r, 1, 1);
                    assert_eq!(cell(31, 47, s, c + 1, r, 1, 1).0 - a.2, g, "{dpi} col {c}");
                    assert_eq!(cell(31, 47, s, c, r + 1, 1, 1).1 - a.3, g, "{dpi} fila {r}");
                }
            }
            let large = cell(0, 0, s, 0, 0, 2, 2);
            assert_eq!(cell(0, 0, s, 2, 0, 1, 2).0 - large.2, g);
            assert_eq!(cell(0, 0, s, 0, 2, 4, 1).1 - large.3, g);
            assert_eq!(cell(0, 0, s, 4, 0, 4, 2).0 - cell(0, 0, s, 0, 0, 4, 2).2, g);
        }
    }

    #[test]
    fn large_equals_two_stacked_smalls() {
        for dpi in SCALES {
            let s = dpi * ZOOM;
            let (c, g) = cell_px(s);
            for z in Sz::ALL {
                let (nc, nr) = z.cells();
                assert_eq!(size_px(z, s), (nc as i32 * c + (nc as i32 - 1) * g, nr as i32 * c + (nr as i32 - 1) * g), "{dpi} {z:?}");
            }
            let large = cell(0, 0, s, 0, 0, 2, 2);
            let (p1, p2) = (cell(0, 0, s, 2, 0, 1, 1), cell(0, 0, s, 2, 1, 1, 1));
            assert_eq!((p1.1, p2.3), (large.1, large.3), "{dpi}");
            // A Band below spans Large + Small + Tall in a row.
            let tall = cell(0, 0, s, 3, 0, 1, 2);
            let band = cell(0, 0, s, 0, 2, 4, 1);
            assert_eq!((band.0, band.2), (large.0, tall.2), "{dpi}");
            assert_eq!(size_px(Sz::Extragrande, s).0, cell(0, 0, s, 2, 0, 2, 2).2 - large.0);
            assert_eq!(size_px(Sz::Columna, s).1, cell(0, 0, s, 0, 2, 2, 1).3 - large.1);
            assert_eq!(cell(0, 0, s, 0, 1, 2, 1).3 - cell(0, 0, s, 0, 0, 2, 1).1, size_px(Sz::Grande, s).1);
        }
    }

    #[test]
    fn per_scale_rounding_without_drift() {
        // 170 and 20 DIP at DPI × 0.86.
        let got: Vec<(i32, i32)> = SCALES.iter().map(|d| cell_px(d * ZOOM)).collect();
        assert_eq!(got, vec![(146, 17), (183, 21), (219, 26), (256, 30)]);
        for dpi in SCALES {
            let s = dpi * ZOOM;
            let p = pitch_px(s);
            for c in 0..20 { assert_eq!(cell(-1920, 0, s, c, 0, 1, 1).0, -1920 + c * p); }
            for z in Sz::ALL {
                let (dw, dh) = dims_at(z, s);
                assert_eq!(((dw * s).round() as i32, (dh * s).round() as i32), size_px(z, s));
                assert!((dw - z.dims().0).abs() < 2.0 && (dh - z.dims().1).abs() < 2.0, "{dpi} {z:?} {dw}×{dh}");
            }
        }
        // Odd scales too: a Band within 2.5 px of ideal, the gap within 1 px.
        for pct in 100..=300 {
            let s = pct as f32 / 100.0 * ZOOM;
            let (c, g) = cell_px(s);
            assert!(((4 * c + 3 * g) as f32 - (4.0 * CELL + 3.0 * CELL_GAP) * s).abs() <= 2.5, "{pct} %");
            assert!((g as f32 - CELL_GAP * s).abs() < 1.0, "{pct} %");
        }
    }
}
