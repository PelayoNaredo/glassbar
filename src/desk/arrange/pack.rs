//! Pure packing for "Arrange widgets" (no Windows, just rects; tests below). Deterministic and fast
//! (a few ms for 14 widgets at 4K).
//!
//! 1. **Zone**: work area minus `MARGIN`, then the used part (fit, a third, half or full) on the anchor
//!    side; it grows one cell at a time until everything fits.
//! 2. **Frame**: the grid of cells that fits in the zone, counted from the anchor corner (mirrored for
//!    right/bottom). Pinned widgets occupy their cells.
//! 3. **Candidates**: column-first, row-first, skyline and keep-previous-spot strategies, each with
//!    several orderings (area, height, width).
//! 4. **Score** (lower is better): interior holes, empty edge cells, ragged edges, aspect vs. the zone and
//!    offset from the anchor corner. Stability only breaks ties within `STAB`; a layout that is already
//!    a valid result stays as is.
//! 5. **Pixels**: cell × pitch; in third/half/full zones spare space is spread evenly as extra gaps (up to
//!    `STRETCH_MAX` pitches) so the longest row or column reaches the zone edge.

use super::*;

/// Outer margin in widget DIP (see `grid::MARGIN`; outside tests `grid::margin_px` is used).
#[cfg(test)]
pub(crate) use crate::desk::grid::MARGIN;
use crate::desk::grid;
/// Stability weight: breaks ties between layouts whose scores differ by less than this.
const STAB: f32 = 0.5;
/// Max growth of each gap when spreading over the zone (in grid pitches).
const STRETCH_MAX: f32 = 1.5;

/// Side of an axis the block rests against.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Start, Mid, End }

/// Where the block is placed from (`orden_anclaje` in widgets.ini).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anchor { TopLeft, Top, TopRight, Left, Center, Right, BottomLeft, BottomRight }

impl Anchor {
    /// In picker order (like numpad arrows).
    pub const ALL: [Anchor; 8] = [Anchor::TopLeft, Anchor::Top, Anchor::TopRight, Anchor::Left, Anchor::Center, Anchor::Right, Anchor::BottomLeft, Anchor::BottomRight];
    pub fn key(self) -> &'static str {
        match self {
            Anchor::TopLeft => "arriba-izquierda", Anchor::Top => "arriba", Anchor::TopRight => "arriba-derecha",
            Anchor::Left => "izquierda", Anchor::Center => "centro", Anchor::Right => "derecha",
            Anchor::BottomLeft => "abajo-izquierda", Anchor::BottomRight => "abajo-derecha",
        }
    }
    pub fn from_key(s: &str) -> Option<Anchor> {
        let s = s.trim().to_lowercase().replace([' ', '_'], "-");
        Some(match s.as_str() {
            "arriba-izquierda" | "top-left" | "topleft" => Anchor::TopLeft,
            "arriba" | "top" => Anchor::Top,
            "arriba-derecha" | "top-right" | "topright" => Anchor::TopRight,
            "izquierda" | "left" => Anchor::Left,
            "centro" | "centrado" | "center" | "centre" => Anchor::Center,
            "derecha" | "right" => Anchor::Right,
            "abajo-izquierda" | "bottom-left" | "bottomleft" => Anchor::BottomLeft,
            "abajo-derecha" | "bottom-right" | "bottomright" => Anchor::BottomRight,
            _ => return None,
        })
    }
    /// Spanish name (goes through `i18n::t` when shown).
    pub fn name(self) -> &'static str {
        match self {
            Anchor::TopLeft => "Arriba a la izquierda", Anchor::Top => "Arriba", Anchor::TopRight => "Arriba a la derecha",
            Anchor::Left => "Izquierda", Anchor::Center => "Centro", Anchor::Right => "Derecha",
            Anchor::BottomLeft => "Abajo a la izquierda", Anchor::BottomRight => "Abajo a la derecha",
        }
    }
    /// Picker arrow.
    pub fn glyph(self) -> &'static str {
        match self {
            Anchor::TopLeft => "↖", Anchor::Top => "↑", Anchor::TopRight => "↗", Anchor::Left => "←", Anchor::Center => "•",
            Anchor::Right => "→", Anchor::BottomLeft => "↙", Anchor::BottomRight => "↘",
        }
    }
    /// Horizontal and vertical side.
    pub fn sides(self) -> (Side, Side) {
        use Side::*;
        match self {
            Anchor::TopLeft => (Start, Start), Anchor::Top => (Mid, Start), Anchor::TopRight => (End, Start),
            Anchor::Left => (Start, Mid), Anchor::Center => (Mid, Mid), Anchor::Right => (End, Mid),
            Anchor::BottomLeft => (Start, End), Anchor::BottomRight => (End, End),
        }
    }
    /// The zone is measured in height, not width (only for Top).
    pub fn vertical(self) -> bool { self == Anchor::Top }
}

/// How much space the block takes (`orden_zona` in widgets.ini).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone { Fit, Third, Half, Full }

impl Zone {
    pub const ALL: [Zone; 4] = [Zone::Fit, Zone::Third, Zone::Half, Zone::Full];
    pub fn key(self) -> &'static str { match self { Zone::Fit => "justo", Zone::Third => "tercio", Zone::Half => "mitad", Zone::Full => "toda" } }
    pub fn from_key(s: &str) -> Option<Zone> {
        Some(match s.trim().to_lowercase().as_str() {
            "justo" | "lo justo" | "compacto" | "fit" | "compact" => Zone::Fit,
            "tercio" | "un tercio" | "1/3" | "third" => Zone::Third,
            "mitad" | "la mitad" | "1/2" | "half" => Zone::Half,
            "toda" | "todo" | "toda la pantalla" | "pantalla" | "full" | "all" => Zone::Full,
            _ => return None,
        })
    }
    /// Spanish name (goes through `i18n::t`).
    pub fn name(self) -> &'static str { match self { Zone::Fit => "Lo justo", Zone::Third => "Un tercio", Zone::Half => "La mitad", Zone::Full => "Toda la pantalla" } }
    /// Short name for the picker.
    pub fn short(self) -> &'static str { match self { Zone::Fit => "Lo justo", Zone::Third => "⅓", Zone::Half => "½", Zone::Full => "Todo" } }
    fn frac(self) -> f32 { match self { Zone::Fit => 0.0, Zone::Third => 1.0 / 3.0, Zone::Half => 0.5, Zone::Full => 1.0 } }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opts { pub anchor: Anchor, pub zone: Zone }

impl Default for Opts { fn default() -> Self { Opts { anchor: Anchor::TopLeft, zone: Zone::Fit } } }

impl Opts {
    /// "izquierda,mitad" (any order; missing parts take the default).
    pub fn parse(s: &str) -> Opts {
        let mut o = Opts::default();
        for p in s.split([',', ';', '+']) {
            if let Some(a) = Anchor::from_key(p) { o.anchor = a; }
            else if let Some(z) = Zone::from_key(p) { o.zone = z; }
        }
        o
    }
}

/// A widget to arrange: rect (px), size and whether it's pinned.
#[derive(Clone, Copy, Debug)]
pub(crate) struct It { pub r: RECT, pub sz: Sz, pub pin: bool }

/// Occupied cells of a frame.
#[derive(Clone)]
struct Grid { cols: u32, rows: u32, occ: Vec<bool> }

impl Grid {
    fn new(cols: u32, rows: u32) -> Grid { Grid { cols, rows, occ: vec![false; (cols * rows) as usize] } }
    fn free(&self, x: u32, y: u32, w: u32, h: u32) -> bool {
        if x + w > self.cols || y + h > self.rows { return false; }
        (y..y + h).all(|yy| (x..x + w).all(|xx| !self.occ[(yy * self.cols + xx) as usize]))
    }
    fn put(&mut self, x: u32, y: u32, w: u32, h: u32) {
        for yy in y..y + h { for xx in x..x + w { self.occ[(yy * self.cols + xx) as usize] = true; } }
    }
    fn at(&self, x: u32, y: u32) -> bool { self.occ[(y * self.cols + x) as usize] }
}

type Cells = Vec<(u32, u32)>;

/// First fit column by column (top-down, then left-right), at most `lim_h` rows.
fn place_col(sz: &[(u32, u32)], order: &[usize], base: &Grid, lim_h: u32) -> Option<Cells> {
    let mut g = base.clone();
    let mut out = vec![(0, 0); sz.len()];
    let lim_h = lim_h.min(g.rows);
    for &i in order {
        let (w, h) = sz[i];
        if h > lim_h || w > g.cols { return None; }
        let (x, y) = (0..=g.cols - w).flat_map(|x| (0..=lim_h - h).map(move |y| (x, y))).find(|&(x, y)| g.free(x, y, w, h))?;
        g.put(x, y, w, h);
        out[i] = (x, y);
    }
    Some(out)
}

/// First fit row by row (left-right, then top-down), at most `lim_w` columns.
fn place_row(sz: &[(u32, u32)], order: &[usize], base: &Grid, lim_w: u32) -> Option<Cells> {
    let mut g = base.clone();
    let mut out = vec![(0, 0); sz.len()];
    let lim_w = lim_w.min(g.cols);
    for &i in order {
        let (w, h) = sz[i];
        if w > lim_w || h > g.rows { return None; }
        let (x, y) = (0..=g.rows - h).flat_map(|y| (0..=lim_w - w).map(move |x| (x, y))).find(|&(x, y)| g.free(x, y, w, h))?;
        g.put(x, y, w, h);
        out[i] = (x, y);
    }
    Some(out)
}

/// Skyline: each goes to the spot that grows the block least (ties: closest to `aspect`, then
/// topmost, then leftmost).
fn place_best(sz: &[(u32, u32)], order: &[usize], base: &Grid, aspect: f32) -> Option<Cells> {
    let mut g = base.clone();
    let mut out = vec![(0, 0); sz.len()];
    let (mut bw, mut bh) = (0u32, 0u32);
    for &i in order {
        let (w, h) = sz[i];
        if w > g.cols || h > g.rows { return None; }
        let mut best: Option<((u32, u32, u32, u32), u32, u32)> = None;
        for y in 0..=g.rows - h {
            for x in 0..=g.cols - w {
                if !g.free(x, y, w, h) { continue; }
                let (nw, nh) = (bw.max(x + w), bh.max(y + h));
                let dev = (block_aspect(nw, nh) / aspect).ln().abs();
                let key = (nw * nh, (dev * 1000.0) as u32, y, x);
                if best.is_none_or(|b| key < b.0) { best = Some((key, x, y)); }
            }
        }
        let (_, x, y) = best?;
        g.put(x, y, w, h);
        bw = bw.max(x + w);
        bh = bh.max(y + h);
        out[i] = (x, y);
    }
    Some(out)
}

/// Each one, in `order`, to the free spot nearest its wanted cell (`want`).
fn place_near(sz: &[(u32, u32)], order: &[usize], base: &Grid, want: &[(f32, f32)]) -> Option<Cells> {
    let mut g = base.clone();
    let mut out = vec![(0, 0); sz.len()];
    for &i in order {
        let (w, h) = sz[i];
        if w > g.cols || h > g.rows { return None; }
        let mut best: Option<(f32, u32, u32)> = None;
        for y in 0..=g.rows - h {
            for x in 0..=g.cols - w {
                if !g.free(x, y, w, h) { continue; }
                let (dx, dy) = (x as f32 - want[i].0, y as f32 - want[i].1);
                let d = dx * dx + dy * dy + 0.001 * (x + y) as f32;
                if best.is_none_or(|b| d < b.0) { best = Some((d, x, y)); }
            }
        }
        let (_, x, y) = best?;
        g.put(x, y, w, h);
        out[i] = (x, y);
    }
    Some(out)
}

/// Pixel aspect ratio of a `w`×`h` cell block.
fn block_aspect(w: u32, h: u32) -> f32 {
    let px = |n: u32| (n.max(1) as f32 * (CELL + CELL_GAP) - CELL_GAP).max(1.0);
    px(w) / px(h)
}

/// Layout score (lower is better), without stability.
fn score(sz: &[(u32, u32)], cells: &Cells, base: &Grid, aspect: f32, sides: (Side, Side)) -> f32 {
    if cells.is_empty() { return 0.0; }
    let x0 = cells.iter().map(|c| c.0).min().unwrap_or(0);
    let y0 = cells.iter().map(|c| c.1).min().unwrap_or(0);
    let x1 = cells.iter().zip(sz).map(|(c, s)| c.0 + s.0).max().unwrap_or(0);
    let y1 = cells.iter().zip(sz).map(|(c, s)| c.1 + s.1).max().unwrap_or(0);
    let (bw, bh) = (x1 - x0, y1 - y0);
    // Block occupancy (pinned cells count as full)
    let mut occ = vec![false; (bw * bh) as usize];
    for (c, s) in cells.iter().zip(sz) { for y in c.1..c.1 + s.1 { for x in c.0..c.0 + s.0 { occ[((y - y0) * bw + x - x0) as usize] = true; } } }
    for y in y0..y1 { for x in x0..x1 { if base.at(x, y) { occ[((y - y0) * bw + x - x0) as usize] = true; } } }
    let empty = occ.iter().filter(|o| !**o).count() as f32;
    // Empty cells reachable from a free edge (far from the anchor; both on a centered axis); the rest
    // are interior holes
    let mut seen = vec![false; occ.len()];
    let mut stack: Vec<(u32, u32)> = Vec::new();
    let open = |x: u32, y: u32| x + 1 == bw || y + 1 == bh || (sides.0 == Side::Mid && x == 0) || (sides.1 == Side::Mid && y == 0);
    for y in 0..bh { for x in 0..bw { if open(x, y) && !occ[(y * bw + x) as usize] { stack.push((x, y)); } } }
    while let Some((x, y)) = stack.pop() {
        let k = (y * bw + x) as usize;
        if seen[k] || occ[k] { continue; }
        seen[k] = true;
        if x > 0 { stack.push((x - 1, y)); }
        if y > 0 { stack.push((x, y - 1)); }
        if x + 1 < bw { stack.push((x + 1, y)); }
        if y + 1 < bh { stack.push((x, y + 1)); }
    }
    let edge = seen.iter().filter(|s| **s).count() as f32;
    // Edge gaps are better grouped in the far corner (one notch) than halfway along
    let far: u32 = (0..bh).flat_map(|y| (0..bw).map(move |x| (x, y))).filter(|&(x, y)| seen[(y * bw + x) as usize]).map(|(x, y)| (bw - 1 - x) + (bh - 1 - y)).sum();
    let holes = empty - edge;
    // Steps: gap depth changes along the bottom edge (per column) and the side edge (per row)
    let depth_col = |x: u32| (0..bh).rev().take_while(|&y| !occ[(y * bw + x) as usize]).count();
    let depth_row = |y: u32| (0..bw).rev().take_while(|&x| !occ[(y * bw + x) as usize]).count();
    let cols: Vec<usize> = (0..bw).map(depth_col).collect();
    let rows: Vec<usize> = (0..bh).map(depth_row).collect();
    let steps = cols.windows(2).filter(|p| p[0] != p[1]).count() + rows.windows(2).filter(|p| p[0] != p[1]).count();
    let shape = (block_aspect(bw, bh) / aspect).ln().abs();
    // Block should start at the anchor corner (pinned widgets may push it)
    let off = if sides.0 == Side::Mid { 0 } else { x0 } + if sides.1 == Side::Mid { 0 } else { y0 };
    1.6 * holes + 0.5 * (empty - holes) + 0.35 * steps as f32 + 2.5 * shape + 0.8 * off as f32 + 0.06 * far as f32
}

/// How much widgets move relative to each other (0 = unchanged, 1 = fully shuffled).
fn instability(sz: &[(u32, u32)], cells: &Cells, old: &[(f32, f32)]) -> f32 {
    if cells.is_empty() { return 0.0; }
    let (ox, oy) = (old.iter().map(|o| o.0).fold(f32::MAX, f32::min), old.iter().map(|o| o.1).fold(f32::MAX, f32::min));
    let (nx, ny) = (cells.iter().map(|c| c.0).min().unwrap_or(0) as f32, cells.iter().map(|c| c.1).min().unwrap_or(0) as f32);
    let mut t = 0.0;
    for (i, c) in cells.iter().enumerate() {
        let (a, b) = (old[i].0 - ox + sz[i].0 as f32 / 2.0, old[i].1 - oy + sz[i].1 as f32 / 2.0);
        let (x, y) = (c.0 as f32 - nx + sz[i].0 as f32 / 2.0, c.1 as f32 - ny + sz[i].1 as f32 / 2.0);
        t += (((x - a).powi(2) + (y - b).powi(2)).sqrt() / 3.0).min(1.0);
    }
    t / cells.len() as f32
}

/// Cells of side `CELL` that fit in `avail` pixels.
fn cells_in(avail: f32, p: f32, g: f32) -> u32 { ((avail + g) / p).floor().max(0.0) as u32 }

/// Zone, frame and scale of one arrange.
#[derive(Clone, Copy, Debug)]
struct Geo {
    /// Pitch (cell + gap) and gap in pixels
    p: f32, g: f32,
    /// Zone (pixels)
    zl: f32, zt: f32, zr: f32, zb: f32,
    cols: u32, rows: u32,
    sides: (Side, Side),
    /// Stretch the pitch to spread the block over the zone (horizontal, vertical)
    stretch: (bool, bool),
    aspect: f32,
}

impl Geo {
    /// Frame's left/top (the `cols`×`rows` grid placed in the zone by the anchor).
    fn frame_origin(&self) -> (f32, f32) {
        let fw = self.cols as f32 * self.p - self.g;
        let fh = self.rows as f32 * self.p - self.g;
        let pos = |s: Side, a: f32, b: f32, len: f32| match s { Side::Start => a, Side::End => b - len, Side::Mid => a + (((b - a) - len) / 2.0).floor() };
        (pos(self.sides.0, self.zl, self.zr, fw), pos(self.sides.1, self.zt, self.zb, fh))
    }
    /// Pixel rect of logical cell (x, y), mirrored on End axes.
    fn cell_px(&self, x: u32, y: u32) -> (f32, f32, f32, f32) {
        let c = self.p - self.g;
        let (fx, fy) = self.frame_origin();
        let fw = self.cols as f32 * self.p - self.g;
        let fh = self.rows as f32 * self.p - self.g;
        let l = if self.sides.0 == Side::End { fx + fw - x as f32 * self.p - c } else { fx + x as f32 * self.p };
        let t = if self.sides.1 == Side::End { fy + fh - y as f32 * self.p - c } else { fy + y as f32 * self.p };
        (l, t, l + c, t + c)
    }
    /// Frame with cells covered by pinned widgets (plus their surrounding gap) marked occupied.
    fn grid(&self, pins: &[RECT]) -> Grid {
        let mut g = Grid::new(self.cols, self.rows);
        let m = self.g - 1.0;
        for y in 0..self.rows {
            for x in 0..self.cols {
                let (l, t, r, b) = self.cell_px(x, y);
                if pins.iter().any(|p| l < p.right as f32 + m && p.left as f32 - m < r && t < p.bottom as f32 + m && p.top as f32 - m < b) { g.put(x, y, 1, 1); }
            }
        }
        g
    }
}

/// Geometry with a zone of `main` cells along its axis (or the option's zone if `main` is 0).
fn geo(wa: RECT, s: f32, o: Opts, main: u32) -> Geo {
    // Integer pixel pitch and gap (`grid`): every edge lands on origin + k·pitch
    let (p, g) = (grid::pitch_px(s) as f32, grid::gap_px(s) as f32);
    let m = grid::margin_px(s) as f32;
    let (il, it, ir, ib) = (wa.left as f32 + m, wa.top as f32 + m, wa.right as f32 - m, wa.bottom as f32 - m);
    let (iw, ih) = ((ir - il).max(0.0), (ib - it).max(0.0));
    let sides = o.anchor.sides();
    let vert = o.anchor.vertical();
    // Zone length on its axis: the requested fraction, or as many cells as needed
    let full_len = if vert { ih } else { iw };
    let mut len = match o.zone { Zone::Fit | Zone::Full => full_len, z => full_len * z.frac() };
    if main > 0 { len = len.max(main as f32 * p - g); }
    // Whole pixels so the frame and every widget start on an exact pixel
    let len = len.min(full_len).floor();
    let side = if vert { sides.1 } else { sides.0 };
    let span = |a: f32, b: f32| match side { Side::Start => (a, a + len), Side::End => (b - len, b), Side::Mid => { let c = (a + b) / 2.0; (c - len / 2.0, c + len / 2.0) } };
    let ((zl, zr), (zt, zb)) = if vert { ((il, ir), span(it, ib)) } else { (span(il, ir), (it, ib)) };
    let (zl, zt, zr, zb) = (zl.floor(), zt.floor(), zr.floor(), zb.floor());
    let (cols, rows) = (cells_in(zr - zl, p, g), cells_in(zb - zt, p, g));
    // Target aspect: the zone's; for Fit, one that looks right per anchor
    let aspect = match o.zone {
        Zone::Fit => match o.anchor { Anchor::Top => 3.0, Anchor::Center => (iw / ih.max(1.0)).clamp(1.0, 2.0), _ => 1.25 },
        _ => ((zr - zl) / (zb - zt).max(1.0)).clamp(0.3, 4.0),
    };
    let stretch = match o.zone { Zone::Fit => (false, false), Zone::Full => (true, true), _ => (!vert, vert) };
    Geo { p, g, zl, zt, zr, zb, cols, rows, sides, stretch, aspect }
}

/// Requested zone in pixels (before growing to fit), for the preview.
pub(crate) fn zone_rect(wa: RECT, s: f32, o: Opts) -> RECT {
    let g = geo(wa, s, o, 0);
    RECT { left: g.zl.round() as i32, top: g.zt.round() as i32, right: g.zr.round() as i32, bottom: g.zb.round() as i32 }
}

/// Pixel rects of the free widgets from their logical cells (`pinned`: this monitor has pinned ones).
fn to_px(geo: &Geo, cells: &Cells, dims: &[(i32, i32)], grid: &Grid, pinned: bool) -> Vec<RECT> {
    let n = cells.len();
    if n == 0 { return Vec::new(); }
    // Offset per axis = cell × pitch, plus (when spreading) one extra gap per widget ahead in the same
    // band, so all gaps grow equally and the longest chain reaches the zone edge
    let spans: Vec<(u32, u32)> = (0..n).map(|i| (cell_span(dims[i].0, geo), cell_span(dims[i].1, geo))).collect();
    let spread = |on: bool, avail: f32, vert: bool| -> Vec<f32> {
        let pos = |i: usize| if vert { cells[i].1 } else { cells[i].0 };
        let len = |i: usize| if vert { dims[i].1 } else { dims[i].0 };
        let base: Vec<f32> = (0..n).map(|i| pos(i) as f32 * geo.p).collect();
        if !on || pinned { return base; }
        // Band on the other axis (cells) and who follows whom
        let band = |i: usize| if vert { (cells[i].0, cells[i].0 + spans[i].0) } else { (cells[i].1, cells[i].1 + spans[i].1) };
        let end = |i: usize| pos(i) + if vert { spans[i].1 } else { spans[i].0 };
        let mut ord: Vec<usize> = (0..n).collect();
        ord.sort_by_key(|&i| (pos(i), i));
        let mut k = vec![0u32; n];
        for (a, &j) in ord.iter().enumerate() {
            for &i in &ord[..a] {
                let (b1, b2) = (band(i), band(j));
                if b1.0 < b2.1 && b2.0 < b1.1 && end(i) <= pos(j) { k[j] = k[j].max(k[i] + 1); }
            }
        }
        let kmax = k.iter().copied().max().unwrap_or(0);
        if kmax == 0 { return base; }
        // Largest extra that keeps everyone inside the zone
        let extra = (0..n).filter(|&i| k[i] > 0).map(|i| (avail - base[i] - len(i) as f32) / k[i] as f32).fold(f32::MAX, f32::min);
        // Whole pixels so every grown gap grows by exactly the same amount
        let extra = extra.clamp(0.0, geo.p * STRETCH_MAX).floor();
        (0..n).map(|i| base[i] + extra * k[i] as f32).collect()
    };
    let ox = spread(geo.stretch.0, geo.zr - geo.zl, false);
    let oy = spread(geo.stretch.1, geo.zb - geo.zt, true);
    // With pinned widgets on a centered axis: the most centered whole-cell shift that overlaps none
    let (mut sx, mut sy) = (0u32, 0u32);
    if pinned && (geo.sides.0 == Side::Mid || geo.sides.1 == Side::Mid) {
        let bw = cells.iter().enumerate().map(|(i, c)| c.0 + cell_span(dims[i].0, geo)).max().unwrap_or(0);
        let bh = cells.iter().enumerate().map(|(i, c)| c.1 + cell_span(dims[i].1, geo)).max().unwrap_or(0);
        let x0 = cells.iter().map(|c| c.0).min().unwrap_or(0);
        let y0 = cells.iter().map(|c| c.1).min().unwrap_or(0);
        let rx: Vec<u32> = if geo.sides.0 == Side::Mid { (0..=geo.cols.saturating_sub(bw)).collect() } else { vec![0] };
        let ry: Vec<u32> = if geo.sides.1 == Side::Mid { (0..=geo.rows.saturating_sub(bh)).collect() } else { vec![0] };
        let want = |r: &[u32], lo: u32, hi: u32, tot: u32| -> Vec<u32> {
            let ideal = (tot as f32 - (hi - lo) as f32) / 2.0 - lo as f32;
            let mut v = r.to_vec();
            v.sort_by(|a, b| ((*a as f32 - ideal).abs()).total_cmp(&(*b as f32 - ideal).abs()).then(a.cmp(b)));
            v
        };
        let (cx, cy) = (want(&rx, x0, bw, geo.cols), want(&ry, y0, bh, geo.rows));
        'f: for &dx in &cx {
            for &dy in &cy {
                let ok = cells.iter().enumerate().all(|(i, c)| { let (w, h) = (cell_span(dims[i].0, geo), cell_span(dims[i].1, geo)); grid.free(c.0 + dx, c.1 + dy, w, h) });
                if ok { sx = dx; sy = dy; break 'f; }
            }
        }
        if geo.sides.0 != Side::Mid { sx = 0; }
        if geo.sides.1 != Side::Mid { sy = 0; }
    }
    let (fx, fy) = geo.frame_origin();
    let bwx = (0..n).map(|i| ox[i] + dims[i].0 as f32).fold(0.0, f32::max);
    let bhy = (0..n).map(|i| oy[i] + dims[i].1 as f32).fold(0.0, f32::max);
    let axis = |side: Side, a: f32, b: f32, f0: f32, blen: f32, off: f32, len: i32, shift: u32| -> i32 {
        match side {
            Side::Start => (a + off).round() as i32,
            Side::End => (b - off - len as f32).round() as i32,
            Side::Mid if pinned => (f0 + off + shift as f32 * geo.p).round() as i32,
            Side::Mid => (a + (((b - a) - blen) / 2.0).floor() + off).round() as i32,
        }
    };
    (0..n).map(|i| {
        let x = axis(geo.sides.0, geo.zl, geo.zr, fx, bwx, ox[i], dims[i].0, sx);
        let y = axis(geo.sides.1, geo.zt, geo.zb, fy, bhy, oy[i], dims[i].1, sy);
        RECT { left: x, top: y, right: x + dims[i].0, bottom: y + dims[i].1 }
    }).collect()
}

/// Cells spanned by a widget length in pixels (n cells and n-1 gaps).
fn cell_span(len: i32, geo: &Geo) -> u32 { ((len as f32 + geo.g) / geo.p).round().max(1.0) as u32 }

/// Approximate (fractional) logical cells of each rect in the frame.
fn to_cells_f(geo: &Geo, rs: &[RECT]) -> Vec<(f32, f32)> {
    let (fx, fy) = geo.frame_origin();
    let fw = geo.cols as f32 * geo.p - geo.g;
    let fh = geo.rows as f32 * geo.p - geo.g;
    rs.iter().map(|r| {
        let x = if geo.sides.0 == Side::End { (fx + fw - r.right as f32) / geo.p } else { (r.left as f32 - fx) / geo.p };
        let y = if geo.sides.1 == Side::End { (fy + fh - r.bottom as f32) / geo.p } else { (r.top as f32 - fy) / geo.p };
        (x, y)
    }).collect()
}

/// If the current layout is already a valid result, its cells.
fn current_cells(geo: &Geo, rs: &[RECT], dims: &[(i32, i32)], grid: &Grid, pinned: bool) -> Option<Cells> {
    let n = rs.len();
    if n == 0 { return None; }
    // Positions on the logical axis (from the anchor corner; on centered axes, from the first one)
    let lens = |vert: bool| -> Vec<f32> {
        let side = if vert { geo.sides.1 } else { geo.sides.0 };
        let (a, b) = if vert { (geo.zt, geo.zb) } else { (geo.zl, geo.zr) };
        let v: Vec<f32> = rs.iter().map(|r| {
            let (lo, hi) = if vert { (r.top, r.bottom) } else { (r.left, r.right) };
            match side { Side::Start => lo as f32 - a, Side::End => b - hi as f32, Side::Mid => lo as f32 }
        }).collect();
        if side == Side::Mid && !pinned { let m = v.iter().copied().fold(f32::MAX, f32::min); v.iter().map(|x| x - m).collect() } else { v }
    };
    let opts = |v: &[f32], vert: bool| -> Vec<Vec<u32>> {
        let side = if vert { geo.sides.1 } else { geo.sides.0 };
        let base: Vec<f32> = if side == Side::Mid && pinned { let f = if vert { geo.frame_origin().1 } else { geo.frame_origin().0 }; v.iter().map(|x| x - f).collect() } else { v.to_vec() };
        // Spread layouts have no fixed pitch; those are recognized by comparing with the candidates
        let q = geo.p;
        if base.iter().any(|x| *x < -1.5) { return Vec::new(); }
        let c: Vec<u32> = base.iter().map(|x| (x / q).round().max(0.0) as u32).collect();
        if base.iter().zip(&c).all(|(x, c)| (x - *c as f32 * q).abs() <= 1.5) { vec![c] } else { Vec::new() }
    };
    let (xs, ys) = (opts(&lens(false), false), opts(&lens(true), true));
    for cx in &xs {
        for cy in &ys {
            let cells: Cells = cx.iter().zip(cy).map(|(a, b)| (*a, *b)).collect();
            // Inside the frame, overlapping neither each other nor pinned widgets
            let mut g = grid.clone();
            let ok = cells.iter().enumerate().all(|(i, c)| {
                let (w, h) = (cell_span(dims[i].0, geo), cell_span(dims[i].1, geo));
                let f = g.free(c.0, c.1, w, h);
                if f { g.put(c.0, c.1, w, h); }
                f
            });
            if !ok { continue; }
            let back = to_px(geo, &cells, dims, grid, pinned);
            if back.iter().zip(rs).all(|(a, b)| (a.left - b.left).abs() <= 1 && (a.top - b.top).abs() <= 1) { return Some(cells); }
        }
    }
    None
}

/// Distinct candidate layouts of the free widgets in a frame.
fn candidates(sz: &[(u32, u32)], grid: &Grid, aspect: f32, want: Option<(&[(f32, f32)], &[usize])>) -> Vec<Cells> {
    let n = sz.len();
    let idx: Vec<usize> = (0..n).collect();
    let by = |key: &dyn Fn(usize) -> (u32, u32, u32)| -> Vec<usize> { let mut v = idx.clone(); v.sort_by(|&a, &b| key(b).cmp(&key(a)).then(a.cmp(&b))); v };
    let orders = [
        by(&|i| (sz[i].0 * sz[i].1, sz[i].1, sz[i].0)),
        by(&|i| (sz[i].1, sz[i].0, 0)),
        by(&|i| (sz[i].0, sz[i].1, 0)),
    ];
    let hmin = sz.iter().map(|s| s.1).max().unwrap_or(1);
    let wmin = sz.iter().map(|s| s.0).max().unwrap_or(1);
    let mut out: Vec<Cells> = Vec::new();
    let mut push = |c: Option<Cells>| { if let Some(c) = c { if !out.contains(&c) { out.push(c); } } };
    for o in &orders {
        for h in hmin..=grid.rows { push(place_col(sz, o, grid, h)); }
        for w in wmin..=grid.cols { push(place_row(sz, o, grid, w)); }
        push(place_best(sz, o, grid, aspect));
    }
    // Keep-previous-spot layout (reading order); skipped when spreading, where positions aren't on
    // cells and couldn't be recognized as "already arranged"
    if let Some((want, reading)) = want { push(place_near(sz, reading, grid, want)); }
    out
}

/// Arranges one monitor (`wa` work area, `s` widget scale = DPI × `ZOOM`). Returns up to `max` distinct
/// layouts, best first: new rects in input order (pinned unchanged) and whether none overlap.
pub(crate) fn layouts(wa: RECT, s: f32, items: &[It], o: Opts, max: usize) -> Vec<(Vec<RECT>, bool)> {
    let n = items.len();
    if n == 0 { return vec![(Vec::new(), true)]; }
    let pins: Vec<RECT> = items.iter().filter(|i| i.pin).map(|i| i.r).collect();
    let free: Vec<usize> = (0..n).filter(|&i| !items[i].pin).collect();
    if free.is_empty() { return vec![(items.iter().map(|i| i.r).collect(), true)]; }
    let pinned = !pins.is_empty();
    let sz: Vec<(u32, u32)> = free.iter().map(|&i| items[i].sz.cells()).collect();
    let dims: Vec<(i32, i32)> = free.iter().map(|&i| { let r = items[i].r; (r.right - r.left, r.bottom - r.top) }).collect();
    let rs: Vec<RECT> = free.iter().map(|&i| items[i].r).collect();
    // Reading order from the anchor corner (priority when not all fit, and for keep-previous-spot)
    let g0 = geo(wa, s, o, 0);
    let old = to_cells_f(&g0, &rs);
    let mut reading: Vec<usize> = (0..free.len()).collect();
    reading.sort_by(|&a, &b| ((old[a].1 * 2.0).floor(), old[a].0).partial_cmp(&((old[b].1 * 2.0).floor(), old[b].0)).unwrap_or(std::cmp::Ordering::Equal).then(a.cmp(&b)));
    // Grow the zone until everything fits (or it's the whole area)
    let full = geo(wa, s, Opts { zone: Zone::Full, ..o }, 0);
    let main_full = if o.anchor.vertical() { full.rows } else { full.cols };
    let start = if o.anchor.vertical() { g0.rows } else { g0.cols };
    let mut found: Option<(Geo, Grid, Vec<Cells>)> = None;
    for main in start.max(1)..=main_full.max(start).max(1) {
        let gm = if main == start { g0 } else { geo(wa, s, o, main) };
        let grid = gm.grid(&pins);
        let want = to_cells_f(&gm, &rs);
        let spreads = (gm.stretch.0 || gm.stretch.1) && !pinned;
        let c = candidates(&sz, &grid, gm.aspect, (!spreads).then_some((&want[..], &reading[..])));
        if !c.is_empty() { found = Some((gm, grid, c)); break; }
    }
    let Some((gm, grid, mut cands)) = found else { return vec![fallback(wa, s, items, o, &free, &reading)] };
    // Without pinned widgets the block always starts at the frame corner
    if !pinned {
        for c in cands.iter_mut() {
            let (x0, y0) = (c.iter().map(|p| p.0).min().unwrap_or(0), c.iter().map(|p| p.1).min().unwrap_or(0));
            for p in c.iter_mut() { p.0 -= x0; p.1 -= y0; }
        }
        let mut uniq: Vec<Cells> = Vec::new();
        for c in cands { if !uniq.contains(&c) { uniq.push(c); } }
        cands = uniq;
    }
    let want = to_cells_f(&gm, &rs);
    // Score with stability as tie-breaker
    let mut scored: Vec<(f32, f32, Cells)> = cands.into_iter().map(|c| {
        let b = score(&sz, &c, &grid, gm.aspect, gm.sides);
        let t = b + STAB * instability(&sz, &c, &want);
        (t, b, c)
    }).collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    // If the current layout is valid and not clearly worse, keep it (nothing moves)
    let cur = current_cells(&gm, &rs, &dims, &grid, pinned).or_else(|| scored.iter().find(|x| to_px(&gm, &x.2, &dims, &grid, pinned) == rs).map(|x| x.2.clone()));
    if let Some(cur) = cur {
        let b = score(&sz, &cur, &grid, gm.aspect, gm.sides);
        if b <= scored[0].0 + STAB + 1e-4 { scored.retain(|x| x.2 != cur); scored.insert(0, (b, b, cur)); }
    }
    // Best ones, distinct block shapes first (so "another option" is visibly different)
    let shape = |c: &Cells| -> (u32, u32) {
        (c.iter().zip(&sz).map(|(p, s)| p.0 + s.0).max().unwrap_or(0), c.iter().zip(&sz).map(|(p, s)| p.1 + s.1).max().unwrap_or(0))
    };
    let limit = scored[0].0 + 4.0;
    let mut pick: Vec<usize> = vec![0];
    for (k, x) in scored.iter().enumerate().skip(1) {
        if pick.len() >= max || x.0 > limit { break; }
        if !pick.iter().any(|&j| shape(&scored[j].2) == shape(&x.2)) { pick.push(k); }
    }
    for (k, x) in scored.iter().enumerate().skip(1) {
        if pick.len() >= max || x.0 > limit { break; }
        if !pick.contains(&k) { pick.push(k); }
    }
    pick.truncate(max.max(1));
    let mut res: Vec<(Vec<RECT>, bool)> = Vec::new();
    for k in pick {
        let px = to_px(&gm, &scored[k].2, &dims, &grid, pinned);
        let mut out: Vec<RECT> = items.iter().map(|i| i.r).collect();
        for (j, &i) in free.iter().enumerate() { out[i] = px[j]; }
        if !res.iter().any(|r| r.0 == out) { res.push((out, true)); }
    }
    res
}

#[cfg(test)]
pub(crate) fn layout(wa: RECT, s: f32, items: &[It], o: Opts) -> (Vec<RECT>, bool) { layouts(wa, s, items, o, 1).swap_remove(0) }

/// Not everything fits even in the whole area: pack what fits in reading order; the rest go to the
/// nearest free spot without overlapping (even off-grid).
fn fallback(wa: RECT, s: f32, items: &[It], o: Opts, free: &[usize], reading: &[usize]) -> (Vec<RECT>, bool) {
    let gm = geo(wa, s, Opts { zone: Zone::Full, ..o }, 0);
    let pins: Vec<RECT> = items.iter().filter(|i| i.pin).map(|i| i.r).collect();
    let grid = gm.grid(&pins);
    let sz: Vec<(u32, u32)> = free.iter().map(|&i| items[i].sz.cells()).collect();
    let dims: Vec<(i32, i32)> = free.iter().map(|&i| { let r = items[i].r; (r.right - r.left, r.bottom - r.top) }).collect();
    let fits = |sel: &[usize]| -> Option<Cells> {
        let sub: Vec<(u32, u32)> = sel.iter().map(|&j| sz[j]).collect();
        let mut ord: Vec<usize> = (0..sub.len()).collect();
        ord.sort_by(|&a, &b| (sub[b].0 * sub[b].1, sub[b].1).cmp(&(sub[a].0 * sub[a].1, sub[a].1)).then(a.cmp(&b)));
        place_col(&sub, &ord, &grid, grid.rows).or_else(|| place_row(&sub, &ord, &grid, grid.cols))
    };
    let mut chosen: Vec<usize> = Vec::new();
    let mut cells: Cells = Vec::new();
    for &j in reading {
        let mut t = chosen.clone();
        t.push(j);
        if let Some(c) = fits(&t) { chosen = t; cells = c; }
    }
    let mut out: Vec<Option<RECT>> = items.iter().map(|i| if i.pin { Some(i.r) } else { None }).collect();
    let cd: Vec<(i32, i32)> = chosen.iter().map(|&j| dims[j]).collect();
    let px = to_px(&Geo { stretch: (false, false), ..gm }, &cells, &cd, &grid, !pins.is_empty());
    for (k, &j) in chosen.iter().enumerate() { out[free[j]] = Some(px[k]); }
    let m = grid::margin_px(s);
    let inner = RECT { left: wa.left + m, top: wa.top + m, right: wa.right - m, bottom: wa.bottom - m };
    let g = grid::gap_px(s);
    let mut ok = true;
    for &j in reading {
        let i = free[j];
        if out[i].is_some() { continue; }
        let placed: Vec<RECT> = out.iter().flatten().copied().collect();
        let (w, h) = dims[j];
        let (sx, sy) = snap_near(wa, s, items[i].r, &placed);
        let want = RECT { left: sx, top: sy, right: sx + w, bottom: sy + h };
        // Fallbacks: gap + margin, gap without margin, no gap, then anywhere in the area
        let fits_in = |a: &RECT| w <= a.right - a.left && h <= a.bottom - a.top;
        let try_at = |area: &RECT, sep: i32| if fits_in(area) { resolve_sep(want, *area, &placed, g, sep) } else { None };
        let (x, y) = try_at(&inner, g).or_else(|| try_at(&wa, g)).or_else(|| try_at(&inner, 0)).or_else(|| try_at(&wa, 0)).unwrap_or_else(|| resolve(want, wa, &placed, g));
        let r = RECT { left: x, top: y, right: x + w, bottom: y + h };
        if placed.iter().any(|o| overlaps(&r, o)) { ok = false; }
        out[i] = Some(r);
    }
    (out.into_iter().map(|r| r.unwrap_or_default()).collect(), ok)
}

/// A monitor: bounds, work area and widget scale.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mon { pub bounds: RECT, pub work: RECT, pub s: f32 }

/// Monitor of each rect: the one holding its center, else the nearest.
fn owners(mons: &[Mon], rs: &[RECT]) -> Vec<usize> {
    rs.iter().map(|r| {
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let d = |b: &RECT| { let dx = (b.left - cx).max(0).max(cx - b.right + 1) as i64; let dy = (b.top - cy).max(0).max(cy - b.bottom + 1) as i64; dx * dx + dy * dy };
        (0..mons.len()).min_by_key(|&k| (d(&mons[k].bounds), k)).unwrap_or(0)
    }).collect()
}

/// Arranges each monitor separately. `alt` picks the layout (0 = best, clamped per monitor). Returns
/// new rects in `items` order, whether none overlap, and the max number of distinct layouts.
pub(crate) fn plan(mons: &[Mon], items: &[It], o: Opts, alt: usize) -> (Vec<RECT>, bool, usize) {
    let mut out = items.iter().map(|i| i.r).collect::<Vec<_>>();
    if mons.is_empty() { return (out, true, 1); }
    let owner = owners(mons, &out);
    let mut all_ok = true;
    let mut n_alt = 1;
    for (k, mon) in mons.iter().enumerate() {
        let idx: Vec<usize> = (0..items.len()).filter(|&i| owner[i] == k).collect();
        if idx.is_empty() { continue; }
        let sub: Vec<It> = idx.iter().map(|&i| items[i]).collect();
        let ls = layouts(mon.work, mon.s, &sub, o, 4);
        n_alt = n_alt.max(ls.len());
        let (rs, ok) = &ls[alt.min(ls.len() - 1)];
        all_ok &= *ok;
        for (j, &i) in idx.iter().enumerate() { out[i] = rs[j]; }
    }
    (out, all_ok, n_alt)
}

/// Nearest grid corner to `r` (grid counted from either edge) if within `near` px. Test-only; the real
/// snap is `snap_near`, which also follows the neighbour's grid.
#[cfg(test)]
pub(crate) fn snap_grid(wa: RECT, s: f32, r: RECT, near: f32) -> Option<(i32, i32)> {
    let p = grid::pitch_px(s);
    let m = grid::margin_px(s);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let best = |pos: i32, a: i32, b: i32, len: i32| -> i32 {
        // From the start (a + k·p) and from the end (b − len − k·p)
        let k1 = ((pos - a) as f32 / p as f32).round().max(0.0) as i32;
        let k2 = ((b - len - pos) as f32 / p as f32).round().max(0.0) as i32;
        let (c1, c2) = (a + k1 * p, b - len - k2 * p);
        if (c1 - pos).abs() <= (c2 - pos).abs() { c1 } else { c2 }
    };
    let x = best(r.left, wa.left + m, wa.right - m, w);
    let y = best(r.top, wa.top + m, wa.bottom - m, h);
    let d = (((x - r.left) as f32).powi(2) + ((y - r.top) as f32).powi(2)).sqrt();
    (d <= near).then_some((x, y))
}

/// Snap to the nearest grid corner, using per axis the grid (from start or end) of the nearest
/// neighbour; the two grids differ by a few px, which would leave uneven gaps.
pub(crate) fn snap_near(wa: RECT, s: f32, r: RECT, others: &[RECT]) -> (i32, i32) {
    let p = grid::pitch_px(s);
    let m = grid::margin_px(s);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let dist = |o: &RECT| { let dx = (o.left - r.right).max(r.left - o.right).max(0) as i64; let dy = (o.top - r.bottom).max(r.top - o.bottom).max(0) as i64; dx * dx + dy * dy };
    let near = others.iter().min_by_key(|o| dist(o));
    let axis = |pos: i32, a: i32, b: i32, len: i32, lo: Option<(i32, i32)>| -> i32 {
        let k1 = ((pos - a) as f32 / p as f32).round().max(0.0) as i32;
        let k2 = ((b - len - pos) as f32 / p as f32).round().max(0.0) as i32;
        let (c1, c2) = (a + k1 * p, b - len - k2 * p);
        match lo.map(|(l, h)| ((l - a).rem_euclid(p) == 0, (b - h).rem_euclid(p) == 0)) {
            Some((true, false)) => c1,
            Some((false, true)) => c2,
            _ => if (c1 - pos).abs() <= (c2 - pos).abs() { c1 } else { c2 },
        }
    };
    let x = axis(r.left, wa.left + m, wa.right - m, w, near.map(|o| (o.left, o.right)));
    let y = axis(r.top, wa.top + m, wa.bottom - m, h, near.map(|o| (o.top, o.bottom)));
    (x, y)
}

/// After a display change, without re-arranging: widgets inside a work area and not overlapping stay;
/// the rest go to the nearest free spot on their monitor. With `snap`, all snap to their monitor's grid.
pub(crate) fn rescue(mons: &[Mon], rs: &[RECT], snap: bool) -> Vec<RECT> {
    let mut out: Vec<Option<RECT>> = vec![None; rs.len()];
    if mons.is_empty() { return rs.to_vec(); }
    let owner = owners(mons, rs);
    let mut rs: Vec<RECT> = rs.to_vec();
    if snap {
        for i in 0..rs.len() {
            let mon = mons[owner[i]];
            let r = rs[i];
            let (x, y) = snap_near(mon.work, mon.s, r, &rs[..i]);
            rs[i] = RECT { left: x, top: y, right: x + r.right - r.left, bottom: y + r.bottom - r.top };
        }
    }
    let inside = |r: &RECT| mons.iter().any(|m| r.left >= m.work.left && r.top >= m.work.top && r.right <= m.work.right && r.bottom <= m.work.bottom);
    let mut kept: Vec<RECT> = Vec::new();
    for (i, r) in rs.iter().enumerate() {
        if inside(r) && !kept.iter().any(|k| overlaps(k, r)) { kept.push(*r); out[i] = Some(*r); }
    }
    for (i, r) in rs.iter().enumerate() {
        if out[i].is_some() { continue; }
        let mon = mons[owner[i]];
        let m = grid::margin_px(mon.s);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let inner = RECT { left: mon.work.left + m, top: mon.work.top + m, right: mon.work.right - m, bottom: mon.work.bottom - m };
        let area = if w <= inner.right - inner.left && h <= inner.bottom - inner.top { inner } else { mon.work };
        let placed: Vec<RECT> = out.iter().flatten().copied().collect();
        let (x, y) = resolve(*r, area, &placed, grid::gap_px(mon.s));
        out[i] = Some(RECT { left: x, top: y, right: x + w, bottom: y + h });
    }
    out.into_iter().map(|r| r.unwrap_or_default()).collect()
}
/// Monitor setup key: resolution and DPI of each, by position ("2560x1600_144+1920x1080_96").
pub(crate) fn screens_key(mons: &[(RECT, u32)]) -> String {
    let mut v = mons.to_vec();
    v.sort_by_key(|(b, _)| (b.left, b.top));
    v.iter().map(|(b, dpi)| format!("{}x{}_{}", b.right - b.left, b.bottom - b.top, dpi)).collect::<Vec<_>>().join("+")
}

/// "tiempo:100,200;musica:-5,40" ↔ list of (key, x, y).
pub(crate) fn layout_to_str(v: &[(&str, i32, i32)]) -> String { v.iter().map(|(k, x, y)| format!("{k}:{x},{y}")).collect::<Vec<_>>().join(";") }
pub(crate) fn layout_from_str(s: &str) -> Vec<(String, i32, i32)> {
    s.split(';').filter_map(|p| {
        let (k, xy) = p.split_once(':')?;
        let (x, y) = xy.split_once(',')?;
        Some((k.trim().to_string(), x.trim().parse().ok()?, y.trim().parse().ok()?))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, w: i32, h: i32) -> RECT { RECT { left: l, top: t, right: l + w, bottom: t + h } }
    /// A widget of size `z` with its corner at (x, y) at scale `s` (as `place` creates it).
    fn wid(x: i32, y: i32, z: Sz, s: f32) -> It { let (w, h) = grid::size_px(z, s); It { r: r(x, y, w, h), sz: z, pin: false } }
    fn o(a: Anchor, z: Zone) -> Opts { Opts { anchor: a, zone: z } }
    fn bbox(v: &[RECT]) -> RECT { RECT { left: v.iter().map(|a| a.left).min().unwrap(), top: v.iter().map(|a| a.top).min().unwrap(), right: v.iter().map(|a| a.right).max().unwrap(), bottom: v.iter().map(|a| a.bottom).max().unwrap() } }

    /// Common checks: no overlaps, inside the margin, sizes unchanged.
    fn check(wa: RECT, s: f32, items: &[It], out: &[RECT]) {
        assert_eq!(items.len(), out.len());
        let m = (MARGIN * s).round() as i32;
        for (i, a) in out.iter().enumerate() {
            assert_eq!((a.right - a.left, a.bottom - a.top), (items[i].r.right - items[i].r.left, items[i].r.bottom - items[i].r.top), "size of {i}");
            if !items[i].pin { assert!(a.left >= wa.left + m - 1 && a.right <= wa.right - m + 1 && a.top >= wa.top + m - 1 && a.bottom <= wa.bottom - m + 1, "{i} outside: {a:?}"); }
            for (j, b) in out.iter().enumerate().skip(i + 1) { assert!(!overlaps(a, b), "{i} overlaps {j}: {a:?} {b:?}"); }
        }
    }

    /// Eight widgets of mixed sizes, scattered and overlapping.
    fn demo(s: f32) -> Vec<It> {
        vec![wid(900, 300, Sz::Extragrande, s), wid(100, 100, Sz::Grande, s), wid(1200, 80, Sz::Mediano, s), wid(140, 140, Sz::Pequeno, s),
            wid(600, 500, Sz::Columna, s), wid(1500, 700, Sz::Alto, s), wid(300, 900, Sz::Mediano, s), wid(1800, 200, Sz::Pequeno, s)]
    }

    /// Text drawing of a layout (debug: `cargo test -- --nocapture --ignored dibujo`).
    fn ascii(wa: RECT, s: f32, out: &[RECT]) -> String {
        let p = (CELL + CELL_GAP) * s;
        let (cols, rows) = (((wa.right - wa.left) as f32 / p * 2.0) as usize + 1, ((wa.bottom - wa.top) as f32 / p * 2.0) as usize + 1);
        let mut g = vec![vec!['.'; cols]; rows];
        for (i, a) in out.iter().enumerate() {
            let ch = (b'A' + i as u8) as char;
            let (x0, y0) = (((a.left - wa.left) as f32 / p * 2.0).round() as usize, ((a.top - wa.top) as f32 / p * 2.0).round() as usize);
            let (x1, y1) = (((a.right - wa.left) as f32 / p * 2.0).round() as usize, ((a.bottom - wa.top) as f32 / p * 2.0).round() as usize);
            for row in g.iter_mut().take(y1.min(rows)).skip(y0) { for c in row.iter_mut().take(x1.min(cols)).skip(x0) { *c = ch; } }
        }
        g.iter().map(|r| r.iter().collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    #[ignore]
    fn dibujo() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let items = demo(s);
        // With `MACBAR_DIBUJO=<file>` also dumps the rects (one line per widget)
        let mut dump = String::new();
        for z in Zone::ALL { for a in Anchor::ALL {
            let ls = layouts(wa, s, &items, o(a, z), 4);
            for (k, l) in ls.iter().enumerate() {
                println!("== {a:?} {z:?} option {k}\n{}\n", ascii(wa, s, &l.0));
                dump += &format!("== {a:?} {z:?} {k}\n");
                for (i, q) in l.0.iter().enumerate() { dump += &format!("{} {} {} {} {} {}\n", i, items[i].sz.key(), q.left, q.top, q.right, q.bottom); }
            }
        } }
        if let Ok(f) = std::env::var("MACBAR_DIBUJO") { let _ = std::fs::write(f, dump); }
    }

    #[test]
    fn all_options_without_overlaps() {
        for (s, wa) in [(1.5 * ZOOM, r(0, 56, 2560, 1544)), (1.0 * ZOOM, r(0, 0, 1920, 1040)), (1.25 * ZOOM, r(0, 48, 1920, 1032)), (2.0 * ZOOM, r(0, 0, 3840, 2100))] {
            let items = demo(s);
            for z in Zone::ALL { for a in Anchor::ALL {
                let ls = layouts(wa, s, &items, o(a, z), 4);
                assert!(!ls.is_empty());
                for (l, ok) in &ls { assert!(ok, "{s} {a:?} {z:?}"); check(wa, s, &items, l); }
            } }
        }
    }

    #[test]
    fn compact_rectangular_block() {
        // Same example as the screenshot: the left column used to be much longer than the right
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let items = demo(s);
        let (l, ok) = layout(wa, s, &items, o(Anchor::TopLeft, Zone::Fit));
        assert!(ok);
        let b = bbox(&l);
        let area: i64 = l.iter().map(|a| ((a.right - a.left) as i64) * ((a.bottom - a.top) as i64)).sum();
        let fill = area as f32 / ((b.right - b.left) as f32 * (b.bottom - b.top) as f32);
        assert!(fill > 0.72, "fill {fill}");
        // Neither too tall nor too wide, and clear of the taskbar
        let asp = (b.right - b.left) as f32 / (b.bottom - b.top) as f32;
        assert!((0.8..=2.0).contains(&asp), "aspect {asp}");
        let m = (MARGIN * s).round() as i32;
        assert!(b.bottom < wa.bottom - m - 100, "touches bottom: {b:?}");
        // Starts at the corner
        assert_eq!((b.left, b.top), (wa.left + m, wa.top + m));
    }

    #[test]
    fn score_prefers_rectangles() {
        let g = Grid::new(10, 6);
        let sz = [(2, 2), (2, 2), (2, 2), (2, 2)];
        // Perfect 4×4 vs 8×2 vs a staircase
        let sq: Cells = vec![(0, 0), (2, 0), (0, 2), (2, 2)];
        let row: Cells = vec![(0, 0), (2, 0), (4, 0), (6, 0)];
        let stair: Cells = vec![(0, 0), (2, 0), (0, 2), (0, 4)];
        let sides = (Side::Start, Side::Start);
        let (a, b, c) = (score(&sz, &sq, &g, 1.0, sides), score(&sz, &row, &g, 1.0, sides), score(&sz, &stair, &g, 1.0, sides));
        assert!(a < b && a < c, "{a} {b} {c}");
        // An interior hole costs more than an edge one
        let sz2 = [(1, 1); 8];
        let hole: Cells = vec![(0, 0), (1, 0), (2, 0), (0, 1), (2, 1), (0, 2), (1, 2), (2, 2)];
        let notch: Cells = vec![(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1), (0, 2), (1, 2)];
        assert!(score(&sz2, &notch, &g, 1.0, sides) < score(&sz2, &hole, &g, 1.0, sides));
        // Aspect wins: with a wide zone the row is better
        assert!(score(&sz, &row, &g, 6.0, sides) < score(&sz, &sq, &g, 6.0, sides));
    }

    #[test]
    fn deterministic_fast_and_stable() {
        let s = 2.0 * ZOOM;
        let wa = r(0, 0, 3840, 2100);
        // All 14 at 4K
        let szs = [Sz::Extragrande, Sz::Grande, Sz::Mediano, Sz::Pequeno, Sz::Columna, Sz::Alto, Sz::Banda, Sz::Mediano, Sz::Pequeno, Sz::Grande, Sz::Alto, Sz::Mediano, Sz::Pequeno, Sz::Grande];
        let items: Vec<It> = szs.iter().enumerate().map(|(i, z)| wid(100 + (i as i32 * 211) % 3000, 100 + (i as i32 * 137) % 1500, *z, s)).collect();
        let t = std::time::Instant::now();
        let a = layouts(wa, s, &items, Opts::default(), 4);
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        // Debug builds are ~10× slower
        assert!(ms < if cfg!(debug_assertions) { 400.0 } else { 40.0 }, "{ms} ms");
        assert_eq!(a, layouts(wa, s, &items, Opts::default(), 4));
        for (l, ok) in &a { assert!(ok); check(wa, s, &items, l); }
        // Arranging an arranged layout moves nothing, for every option
        for z in Zone::ALL { for an in Anchor::ALL {
            let op = o(an, z);
            let (l, _) = layout(wa, s, &items, op);
            let again: Vec<It> = l.iter().zip(&items).map(|(r, i)| It { r: *r, ..*i }).collect();
            assert_eq!(layout(wa, s, &again, op).0, l, "{an:?} {z:?}");
        } }
    }

    #[test]
    fn small_change_keeps_layout() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let items = demo(s);
        let (l, _) = layout(wa, s, &items, Opts::default());
        // Swapping a small one for another small one: the rest stay
        let mut v: Vec<It> = l.iter().zip(&items).map(|(r, i)| It { r: *r, ..*i }).collect();
        v[3].sz = Sz::Pequeno;
        let (l2, _) = layout(wa, s, &v, Opts::default());
        assert_eq!(l2, l);
        // Removing a small one: almost all stay
        let v2: Vec<It> = v.iter().enumerate().filter(|(i, _)| *i != 7).map(|(_, x)| *x).collect();
        let (l3, ok) = layout(wa, s, &v2, Opts::default());
        assert!(ok);
        let same = l3.iter().zip(v2.iter()).filter(|(a, b)| a.left == b.r.left && a.top == b.r.top).count();
        assert!(same >= 5, "only {same} stayed");
    }

    #[test]
    fn anchors_and_zones() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let items = demo(s);
        let m = (MARGIN * s).round() as i32;
        let inner = RECT { left: wa.left + m, top: wa.top + m, right: wa.right - m, bottom: wa.bottom - m };
        for a in Anchor::ALL {
            let (l, ok) = layout(wa, s, &items, o(a, Zone::Fit));
            assert!(ok);
            let b = bbox(&l);
            let (h, v) = a.sides();
            match h {
                Side::Start => assert_eq!(b.left, inner.left, "{a:?}"),
                Side::End => assert!((b.right - inner.right).abs() <= 1, "{a:?}"),
                Side::Mid => assert!(((b.left - inner.left) - (inner.right - b.right)).abs() <= 2, "{a:?}"),
            }
            match v {
                Side::Start => assert_eq!(b.top, inner.top, "{a:?}"),
                Side::End => assert!((b.bottom - inner.bottom).abs() <= 1, "{a:?}"),
                Side::Mid => assert!(((b.top - inner.top) - (inner.bottom - b.bottom)).abs() <= 2, "{a:?}"),
            }
        }
        // Full: the block reaches all four edges with equal gaps
        let (l, _) = layout(wa, s, &items, o(Anchor::TopLeft, Zone::Full));
        let b = bbox(&l);
        assert_eq!((b.left, b.top), (inner.left, inner.top));
        assert!((b.right - inner.right).abs() <= 2 && (b.bottom - inner.bottom).abs() <= 2, "{b:?} {inner:?}");
        // Half from the right: all in the right half, up to (almost) its left edge
        let (l, _) = layout(wa, s, &items, o(Anchor::Right, Zone::Half));
        let b = bbox(&l);
        let half = inner.left + (inner.right - inner.left) / 2;
        assert!(b.left >= half - 2, "{b:?}");
        assert!((b.right - inner.right).abs() <= 1);
        // Third with a widget wider than a third: the zone grows just enough
        let (l, ok) = layout(wa, s, &items, o(Anchor::TopLeft, Zone::Third));
        assert!(ok);
        check(wa, s, &items, &l);
        // Top with half: in the top half, edge to edge
        let (l, _) = layout(wa, s, &items, o(Anchor::Top, Zone::Half));
        let b = bbox(&l);
        assert!(b.bottom <= inner.top + (inner.bottom - inner.top) / 2 + 2, "{b:?}");
    }

    #[test]
    fn distinct_alternatives() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let ls = layouts(wa, s, &demo(s), Opts::default(), 4);
        assert!(ls.len() >= 3, "{}", ls.len());
        for (i, a) in ls.iter().enumerate() { for b in ls.iter().skip(i + 1) { assert_ne!(a.0, b.0); } }
        // `plan` with alternatives: 0 is the best and the index is clamped
        let mons = [Mon { bounds: r(0, 0, 2560, 1600), work: wa, s }];
        let (p0, _, n) = plan(&mons, &demo(s), Opts::default(), 0);
        assert_eq!(n, ls.len());
        assert_eq!(p0, ls[0].0);
        assert_eq!(plan(&mons, &demo(s), Opts::default(), 99).0, ls[n - 1].0);
    }

    #[test]
    fn pinned_stay_put() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let mut items = demo(s);
        // Pin one where the block would go and another far away
        items[1].pin = true;
        items[1].r = r(250, 250, items[1].r.right - items[1].r.left, items[1].r.bottom - items[1].r.top);
        items[5].pin = true;
        for z in Zone::ALL { for a in Anchor::ALL {
            let (l, ok) = layout(wa, s, &items, o(a, z));
            assert!(ok, "{a:?} {z:?}");
            assert_eq!(l[1], items[1].r);
            assert_eq!(l[5], items[5].r);
            check(wa, s, &items, &l);
            // And keep their gap
            let g = (CELL_GAP * s) as i32 - 1;
            for (i, a2) in l.iter().enumerate() {
                if i == 1 || i == 5 { continue; }
                let e = RECT { left: a2.left - g, top: a2.top - g, right: a2.right + g, bottom: a2.bottom + g };
                assert!(!overlaps(&e, &items[1].r), "{i} touching the pinned one");
            }
        } }
        // All pinned: nothing moves
        let all: Vec<It> = demo(s).into_iter().map(|i| It { pin: true, ..i }).collect();
        assert_eq!(layout(wa, s, &all, Opts::default()).0, all.iter().map(|i| i.r).collect::<Vec<_>>());
    }

    #[test]
    fn when_not_all_fit() {
        let s = ZOOM;
        let wa = r(0, 40, 1280, 680);
        let items = vec![wid(10, 50, Sz::Extragrande, s), wid(700, 50, Sz::Columna, s), wid(10, 400, Sz::Extragrande, s), wid(900, 400, Sz::Grande, s), wid(1100, 500, Sz::Pequeno, s)];
        let (o2, ok) = layout(wa, s, &items, Opts::default());
        for (i, a) in o2.iter().enumerate() {
            assert!(a.left >= wa.left && a.right <= wa.right && a.top >= wa.top && a.bottom <= wa.bottom, "{i} outside");
            if ok { for b in o2.iter().skip(i + 1) { assert!(!overlaps(a, b)); } }
        }
        let m = (MARGIN * s).round() as i32;
        assert_eq!((o2[0].left, o2[0].top), (wa.left + m, wa.top + m));
        let items: Vec<It> = (0..6).map(|i| wid(10 + i * 5, 50, Sz::Extragrande, s)).collect();
        let (o3, ok) = layout(wa, s, &items, Opts::default());
        assert!(!ok);
        assert_eq!(o3.len(), 6);
    }

    #[test]
    fn multiple_monitors() {
        let (s1, s2) = (ZOOM, 1.5 * ZOOM);
        let mons = [Mon { bounds: r(0, 0, 1920, 1080), work: r(0, 40, 1920, 992), s: s1 }, Mon { bounds: r(1920, -200, 2560, 1440), work: r(1920, -200, 2560, 1392), s: s2 }];
        let items = vec![wid(100, 100, Sz::Grande, s1), wid(2500, 300, Sz::Extragrande, s2), wid(800, 600, Sz::Mediano, s1), wid(3000, 900, Sz::Pequeno, s2), wid(1700, 900, Sz::Alto, s1)];
        let (out, ok, _) = plan(&mons, &items, Opts::default(), 0);
        assert!(ok);
        for (k, mon) in mons.iter().enumerate() {
            let idx: Vec<usize> = (0..items.len()).filter(|&i| { let c = (items[i].r.left + items[i].r.right) / 2; (c >= 1920) == (k == 1) }).collect();
            let sub: Vec<It> = idx.iter().map(|&i| items[i]).collect();
            let outs: Vec<RECT> = idx.iter().map(|&i| out[i]).collect();
            check(mon.work, mon.s, &sub, &outs);
        }
    }

    #[test]
    fn equal_gaps_at_every_scale() {
        // With grid-sized windows, Fit puts every edge on a whole pitch: touching neighbours are exactly
        // one gap apart (both axes), any two are a gap plus whole pitches apart
        for dpi in [1.0f32, 1.25, 1.5, 1.75] {
            let s = dpi * ZOOM;
            let wa = r(0, (30.0 * dpi) as i32, (2560.0 * dpi) as i32, (1350.0 * dpi) as i32);
            let (g, p) = (grid::gap_px(s), grid::pitch_px(s));
            for a in Anchor::ALL {
                let items = demo(s);
                let (out, ok) = layout(wa, s, &items, o(a, Zone::Fit));
                assert!(ok, "{dpi} {a:?}");
                check(wa, s, &items, &out);
                let (mut hx, mut hy) = (0, 0);
                for (i, x) in out.iter().enumerate() {
                    for y in out.iter().skip(i + 1) {
                        let (l, rr) = if x.left < y.left { (x, y) } else { (y, x) };
                        let (t, b) = if x.top < y.top { (x, y) } else { (y, x) };
                        if t.bottom > b.top && rr.left >= l.right { assert_eq!((rr.left - l.right - g) % p, 0, "{dpi} {a:?} horizontal {l:?} {rr:?}"); if rr.left - l.right == g { hx += 1; } }
                        if l.right > rr.left && b.top >= t.bottom { assert_eq!((b.top - t.bottom - g) % p, 0, "{dpi} {a:?} vertical {t:?} {b:?}"); if b.top - t.bottom == g { hy += 1; } }
                    }
                }
                assert!(hx > 0 && hy > 0, "{dpi} {a:?}: neighbours one gap apart on both axes");
            }
            // Full grows the gaps, but in whole pixels and equally per neighbour
            let items = demo(s);
            let (out, _) = layout(wa, s, &items, o(Anchor::TopLeft, Zone::Full));
            check(wa, s, &items, &out);
        }
    }

    #[test]
    fn grid_snap() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 56, 2560, 1544);
        let m = (MARGIN * s).round() as i32;
        let p = grid::pitch_px(s);
        let near = 24.0 * 1.5;
        let (w, h) = grid::size_px(Sz::Grande, s);
        // Near column 2, row 1 from the top-left: snaps (whole pitch)
        let (gx, gy) = (m + 2 * p, 56 + m + p);
        assert_eq!(snap_grid(wa, s, r(gx + 12, gy - 9, w, h), near), Some((gx, gy)));
        // Far from any point: no snap (unless unlimited, as the real snap and arrange use)
        assert_eq!(snap_grid(wa, s, r(gx + p / 3, gy + p / 3, w, h), near), None);
        let (x, y) = snap_grid(wa, s, r(gx + p / 3, gy + p / 3, w, h), f32::MAX).unwrap();
        let on = |v: i32, a: i32, b: i32, len: i32| (v - a) % p == 0 || (b - len - v) % p == 0;
        assert!(on(x, m, wa.right - m, w) && on(y, 56 + m, wa.bottom - m, h), "{x},{y}");
        // Also the grid counted from the right and bottom
        let rx = wa.right - m - w;
        let by = wa.bottom - m - h;
        assert_eq!(snap_grid(wa, s, r(rx - 10, by + 8, w, h), near), Some((rx, by)));
        // With neighbours, each axis uses the nearest neighbour's grid: a Small next to a right-aligned
        // Large lands exactly one gap from it
        let g = grid::gap_px(s);
        let (pw, ph) = grid::size_px(Sz::Pequeno, s);
        let big = r(rx, m + 56, w, h);
        for dx in -40..=40 {
            let (x, y) = snap_near(wa, s, r(rx - g - pw + dx, m + 56 + dx / 3, pw, ph), &[big]);
            assert_eq!((rx - (x + pw), y), (g, m + 56), "{dx}");
        }
        // No neighbours: the nearer of the two
        assert_eq!(snap_near(wa, s, r(gx + 12, gy - 9, w, h), &[]), (gx, gy));
    }

    #[test]
    fn rescue_after_display_change() {
        let s = ZOOM;
        // From 2560×1440 to 1920×1080: right ones fall off; two overlap
        let mons = [Mon { bounds: r(0, 0, 1920, 1080), work: r(0, 0, 1920, 1040), s }];
        let rs = vec![r(40, 40, 300, 300), r(2100, 100, 300, 200), r(1800, 900, 400, 300), r(200, 200, 200, 200), r(600, 600, 200, 150)];
        let out = rescue(&mons, &rs, false);
        // Those already fine don't move
        assert_eq!(out[0], rs[0]);
        assert_eq!(out[4], rs[4]);
        for (i, a) in out.iter().enumerate() {
            assert!(a.left >= 0 && a.right <= 1920 && a.top >= 0 && a.bottom <= 1040, "{i} outside: {a:?}");
            assert_eq!((a.right - a.left, a.bottom - a.top), (rs[i].right - rs[i].left, rs[i].bottom - rs[i].top));
            for b in out.iter().skip(i + 1) { assert!(!overlaps(a, b), "{i}"); }
        }
        // The one off the right edge stays as close as possible
        assert!(out[1].right >= 1920 - (MARGIN * s) as i32 - 2);
        // Per-setup keys and stored layout
        let k = screens_key(&[(r(1920, 0, 1920, 1080), 96), (r(0, 0, 2560, 1600), 144)]);
        assert_eq!(k, "2560x1600_144+1920x1080_96");
        let v = layout_from_str(&layout_to_str(&[("tiempo", 100, -20), ("musica", 5, 6)]));
        assert_eq!(v, vec![("tiempo".to_string(), 100, -20), ("musica".to_string(), 5, 6)]);
        assert!(layout_from_str("basura;x:1").is_empty());
    }

    #[test]
    fn option_keys() {
        for a in Anchor::ALL { assert_eq!(Anchor::from_key(a.key()), Some(a)); }
        for z in Zone::ALL { assert_eq!(Zone::from_key(z.key()), Some(z)); }
        assert_eq!(Anchor::from_key(" Centrado "), Some(Anchor::Center));
        assert_eq!(Anchor::from_key("abajo"), None);
        assert_eq!(Opts::parse("izquierda,mitad"), o(Anchor::Left, Zone::Half));
        assert_eq!(Opts::parse("toda"), o(Anchor::TopLeft, Zone::Full));
        assert_eq!(Opts::parse("abajo-derecha"), o(Anchor::BottomRight, Zone::Fit));
    }
}
