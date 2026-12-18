//! Third batch of alternative widget designs, where real refracting glass is part of each object (logo
//! tiles, watch crystal, cassette, spectrum columns, drive tubes, orb); text is never under distorting glass.

use super::*;
use desk::{DFonts, Kind, Sz};
use deskw::Widget;
use popup::Ui;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;

fn ez(t: f32, delay: f32, dur: f32) -> f32 { popup::ease_out(((t - delay) / dur).clamp(0.0, 1.0)) }
fn ellipse(x: f32, y: f32, r: f32) -> D2D1_ELLIPSE { D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r } }
fn ell(x: f32, y: f32, rx: f32, ry: f32) -> D2D1_ELLIPSE { D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: rx, radiusY: ry } }
fn v2(x: f32, y: f32) -> Vector2 { Vector2 { X: x, Y: y } }
fn lerp(a: f32, b: f32, k: f32) -> f32 { a + (b - a) * k }

/// Smooth approach towards `target`. true while moving.
fn approach(x: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    if (target - *x).abs() < 0.002 { *x = target; return false; }
    *x += (target - *x) * (1.0 - (-dt / tau).exp());
    true
}

/// Text truncated with "…" to fit `maxw`.
fn fit(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String {
    if ui.p.width(f, s) <= maxw { return s.to_string(); }
    let mut cs: Vec<char> = s.chars().collect();
    while !cs.is_empty() {
        cs.pop();
        let t = cs.iter().collect::<String>().trim_end().to_string() + "…";
        if ui.p.width(f, &t) <= maxw { return t; }
    }
    "…".into()
}

thread_local! {
    /// Round-capped stroke, one per Direct2D factory
    static STROKES: RefCell<HashMap<usize, ID2D1StrokeStyle>> = RefCell::new(HashMap::new());
    /// Reduced motion? (rechecked every few seconds): (when, value)
    static REDUCED: std::cell::Cell<(f32, bool)> = const { std::cell::Cell::new((-100.0, false)) };
    /// Gradients already created, per render target (newest last) and by colours and geometry
    static GRADS: RefCell<Vec<(windows::core::IUnknown, HashMap<u64, ID2D1Brush>)>> = const { RefCell::new(Vec::new()) };
}

fn round_stroke(rt: &ID2D1RenderTarget) -> Option<ID2D1StrokeStyle> {
    use windows::core::Interface;
    unsafe {
        let f = rt.GetFactory().ok()?;
        let k = f.as_raw() as usize;
        if let Some(s) = STROKES.with(|m| m.borrow().get(&k).cloned()) { return Some(s); }
        let s = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None).ok()?;
        STROKES.with(|m| m.borrow_mut().insert(k, s.clone()));
        Some(s)
    }
}

/// Are Windows animations off? (Accessibility > Visual effects; MACBAR_REDUCED=1 simulates it.)
/// With reduced motion, spinning things stay still and Life advances slowly.
pub(crate) fn reduced() -> bool {
    let now = deskw2::ui_time();
    let (at, v) = REDUCED.with(|c| c.get());
    if now - at < 5.0 { return v; }
    let v = std::env::var_os("MACBAR_REDUCED").is_some() || crate::card::no_animations() || {
        let mut on = windows::core::BOOL(1);
        unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
        !on.as_bool()
    };
    REDUCED.with(|c| c.set((now, v)));
    v
}

/// Accent colour with opacity (only for tiny details: a dot, a 1-2 px line).
fn acc(a: f32) -> D2D1_COLOR_F { crate::profiles::accent(a) }
/// White with opacity (highlights: light is white even on light backgrounds).
fn wh(a: f32) -> D2D1_COLOR_F { rgba(1.0, 1.0, 1.0, a) }
/// Same colour with another opacity.
fn with_a(c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { a, ..c } }

/// Opacity rounded to 1/`n` steps (so brushes and gradients are reused from the cache).
fn q(a: f32, n: f32) -> f32 { (a.clamp(0.0, 1.0) * n).round() / n }

fn dot(rt: &ID2D1RenderTarget, x: f32, y: f32, r: f32, b: &ID2D1Brush) {
    if r > 0.05 { unsafe { rt.FillEllipse(&ellipse(x, y, r), b); } }
}

/// Current spectrum (in demo mode, a sample one if nothing arrives yet).
fn levels_now() -> [f32; audioviz::BANDS] {
    let src = *audioviz::LEVELS.lock().unwrap();
    if sys::demo() && src.iter().sum::<f32>() < 0.2 {
        let t = deskw2::ui_time();
        let mut l = [0.0; audioviz::BANDS];
        for (i, v) in l.iter_mut().enumerate() {
            let f = i as f32;
            *v = ((0.75 - 0.013 * f) * (0.55 + 0.45 * (t * 3.1 + f * 0.5).sin()) * (0.7 + 0.3 * (t * 1.7 + f * 0.23).sin())).clamp(0.0, 1.0);
        }
        return l;
    }
    src
}

/// Mean of spectrum bands [a, b).
fn band_mean(l: &[f32; audioviz::BANDS], a: usize, b: usize) -> f32 {
    let b = b.min(audioviz::BANDS);
    if b <= a { return 0.0; }
    l[a..b].iter().sum::<f32>() / (b - a) as f32
}

/// Level of column `c` of `cols` from the bands (interpolating between neighbours).
fn col_level(l: &[f32; audioviz::BANDS], c: usize, cols: usize) -> f32 {
    if cols < 2 { return l[0].clamp(0.0, 1.0); }
    let pos = c.min(cols - 1) as f32 * (audioviz::BANDS - 1) as f32 / (cols - 1) as f32;
    let (a, fr) = (pos.floor() as usize, pos.fract());
    let b = (a + 1).min(audioviz::BANDS - 1);
    (l[a.min(audioviz::BANDS - 1)] * (1.0 - fr) + l[b] * fr).clamp(0.0, 1.0)
}

/// Thin bar like the classic widgets': track and white fill.
fn bar(ui: &Ui, x: f32, y: f32, w: f32, h: f32, frac: f32) {
    unsafe {
        ui.rt.FillRoundedRectangle(&rrect(rect(x, y, x + w, y + h), h / 2.0), &ui.track);
        let fw = (w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { h } else { 0.0 });
        if fw > 0.0 { ui.rt.FillRoundedRectangle(&rrect(rect(x, y, x + fw, y + h), h / 2.0), &ui.white); }
    }
}

/// a · b (a first, then b) for Direct2D 2D transforms.
fn mulm(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21, M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21, M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31, M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}
fn cur_xf(ui: &Ui) -> Matrix3x2 { let mut m = Matrix3x2::default(); unsafe { ui.rt.GetTransform(&mut m); } m }

/// Puts the origin at (cx, cy) scaled (sx, sy) over `base`: draw in "unit space" (radius-1 circle) so
/// gradients defined once in that space work at any size and place.
fn place(ui: &Ui, base: &Matrix3x2, cx: f32, cy: f32, sx: f32, sy: f32) {
    unsafe { ui.rt.SetTransform(&mulm(&Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: cx, M32: cy }, base)); }
}
/// Scales by `k` around (cx, cy) without changing the widget's coordinate system.
fn scale_about(ui: &Ui, base: &Matrix3x2, cx: f32, cy: f32, k: f32) {
    unsafe { ui.rt.SetTransform(&mulm(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: cx * (1.0 - k), M32: cy * (1.0 - k) }, base)); }
}
fn reset(ui: &Ui, base: &Matrix3x2) { unsafe { ui.rt.SetTransform(base); } }

/// Gradient fingerprint: kind, stops and geometry.
fn gkey(kind: u32, stops: &[(f32, D2D1_COLOR_F)], geo: [f32; 4]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ kind as u64;
    let mut eat = |v: u32| { h ^= v as u64; h = h.wrapping_mul(0x0100_0000_01b3); };
    for (p, c) in stops { eat(p.to_bits()); eat(pack(c)); }
    for g in geo { eat(g.to_bits()); }
    h
}

/// Gradient from the current render target's cache (or freshly created with `make`).
fn grad_cached(ui: &Ui, key: u64, make: impl FnOnce(&ID2D1RenderTarget) -> Option<ID2D1Brush>) -> Option<ID2D1Brush> {
    use windows::core::Interface;
    let unk = ui.rt.cast::<windows::core::IUnknown>().ok()?;
    GRADS.with(|g| {
        let mut g = g.borrow_mut();
        let i = match g.iter().position(|e| e.0 == unk) {
            Some(i) => i,
            None => {
                // Few render targets at once (one per widget and its layer): unused ones age out
                if g.len() >= 16 { g.remove(0); }
                g.push((unk, HashMap::new()));
                g.len() - 1
            }
        };
        if let Some(b) = g[i].1.get(&key) { return Some(b.clone()); }
        let b = make(ui.rt)?;
        if g[i].1.len() > 320 { g[i].1.clear(); }
        g[i].1.insert(key, b.clone());
        Some(b)
    })
}

fn stop_coll(rt: &ID2D1RenderTarget, stops: &[(f32, D2D1_COLOR_F)]) -> Option<ID2D1GradientStopCollection> {
    let v: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: *c }).collect();
    unsafe { rt.CreateGradientStopCollection(&v, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok() }
}

/// Linear gradient from (x0, y0) to (x1, y1), cached.
fn lin(ui: &Ui, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, D2D1_COLOR_F)]) -> ID2D1Brush {
    grad_cached(ui, gkey(1, stops, [x0, y0, x1, y1]), |rt| unsafe {
        let col = stop_coll(rt, stops)?;
        rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(x0, y0), endPoint: v2(x1, y1) }, None, &col).ok().map(Into::into)
    }).unwrap_or_else(|| ui.brush(stops[0].1))
}

/// Radial gradient in unit space (centred at origin, radius 1; see `place`). (ox, oy) offsets the
/// focus, for off-centre highlights.
fn rad(ui: &Ui, ox: f32, oy: f32, stops: &[(f32, D2D1_COLOR_F)]) -> ID2D1Brush {
    grad_cached(ui, gkey(2, stops, [ox, oy, 0.0, 0.0]), |rt| unsafe {
        let col = stop_coll(rt, stops)?;
        let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v2(0.0, 0.0), gradientOriginOffset: v2(ox, oy), radiusX: 1.0, radiusY: 1.0 };
        rt.CreateRadialGradientBrush(&p, None, &col).ok().map(Into::into)
    }).unwrap_or_else(|| ui.brush(stops[0].1))
}

/// Soft glow: a circle of radius `r` whose colour fades towards the edge.
fn glow(ui: &Ui, base: &Matrix3x2, x: f32, y: f32, r: f32, c: D2D1_COLOR_F, a: f32) {
    if a < 0.005 || r < 0.5 { return; }
    place(ui, base, x, y, r, r);
    let b = rad(ui, 0.0, 0.0, &[(0.0, with_a(c, q(a, 40.0))), (0.45, with_a(c, q(a * 0.4, 40.0))), (1.0, with_a(c, 0.0))]);
    unsafe { ui.rt.FillEllipse(&ellipse(0.0, 0.0, 1.0), &b); }
    reset(ui, base);
}

/// Large thin type for these designs (like Minimal and Poster), created once per thread.
struct GFonts { clock: IDWriteTextFormat, face: IDWriteTextFormat, mid: IDWriteTextFormat }
thread_local! { static GF: std::cell::OnceCell<Rc<GFonts>> = const { std::cell::OnceCell::new() }; }

fn gfonts(ui: &Ui) -> Rc<GFonts> {
    GF.with(|c| c.get_or_init(|| {
        let dw = ui.p.dw;
        Rc::new(GFonts {
            clock: make_format(dw, FONT, 54.0, DWRITE_FONT_WEIGHT_LIGHT),
            face: make_format(dw, FONT, 40.0, DWRITE_FONT_WEIGHT_LIGHT),
            mid: make_format(dw, FONT, 21.0, DWRITE_FONT_WEIGHT_LIGHT),
        })
    }).clone())
}

// Refracting glass: the wallpaper behind (`wallpaper::under`) plus decor is drawn offscreen and bent with a
// DisplacementMap only in the bevel; R and B bend slightly more/less than G for a thin chromatic fringe.

/// Piece shape: circle (centre, radius) or rounded rect (x0, y0, x1, y1, radius).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape { Circle(f32, f32, f32), RRect(f32, f32, f32, f32, f32) }

/// Glass piece: shape, bevel width (the bending rim; flat inside) and lens strength.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Piece { shape: Shape, bevel: f32, k: f32 }

impl Piece {
    fn disc(cx: f32, cy: f32, r: f32, bevel: f32, k: f32) -> Self { Piece { shape: Shape::Circle(cx, cy, r), bevel: bevel.max(0.5), k } }
    pub(crate) fn slab(x0: f32, y0: f32, x1: f32, y1: f32, rad: f32, bevel: f32, k: f32) -> Self {
        let rad = rad.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
        Piece { shape: Shape::RRect(x0, y0, x1, y1, rad), bevel: bevel.max(0.5), k }
    }
    /// Signed distance to the edge (negative inside) and outward normal.
    fn sdf(&self, x: f32, y: f32) -> (f32, f32, f32) {
        match self.shape {
            Shape::Circle(cx, cy, r) => {
                let (dx, dy) = (x - cx, y - cy);
                let l = (dx * dx + dy * dy).sqrt();
                if l < 1e-5 { return (-r, 0.0, 0.0); }
                (l - r, dx / l, dy / l)
            }
            Shape::RRect(x0, y0, x1, y1, rad) => {
                let (cx, cy, hx, hy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0);
                let (px, py) = (x - cx, y - cy);
                let (qx, qy) = (px.abs() - (hx - rad), py.abs() - (hy - rad));
                if qx > 0.0 && qy > 0.0 {
                    let l = (qx * qx + qy * qy).sqrt();
                    (l - rad, px.signum() * qx / l, py.signum() * qy / l)
                } else if qx > qy {
                    (qx - rad, px.signum(), 0.0)
                } else {
                    (qy - rad, 0.0, py.signum())
                }
            }
        }
    }
    /// Offset (DIP) to sample the background from (x, y); None outside the glass.
    pub(crate) fn disp(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let (d, nx, ny) = self.sdf(x, y);
        if d > 0.0 { return None; }
        let m = 1.0 - (-d / self.bevel).min(1.0);
        if m <= 0.0 { return Some((0.0, 0.0)); }
        let b = bend(m) * self.bevel * self.k;
        Some((nx * b, ny * b))
    }
    fn bounds(&self) -> (f32, f32, f32, f32) {
        match self.shape { Shape::Circle(cx, cy, r) => (cx - r, cy - r, cx + r, cy + r), Shape::RRect(x0, y0, x1, y1, _) => (x0, y0, x1, y1) }
    }
    /// Max sampling offset in this piece.
    pub(crate) fn max_disp(&self) -> f32 { -bend(1.0) * self.bevel * self.k }
    fn geometry(&self, fac: &ID2D1Factory) -> Option<ID2D1Geometry> {
        unsafe {
            Some(match self.shape {
                Shape::Circle(cx, cy, r) => fac.CreateEllipseGeometry(&ellipse(cx, cy, r)).ok()?.into(),
                Shape::RRect(x0, y0, x1, y1, rad) => fac.CreateRoundedRectangleGeometry(&rrect(rect(x0, y0, x1, y1), rad)).ok()?.into(),
            })
        }
    }
}

/// Deflection at bevel height `m` (0 at its start, 1 at the rim), in bevel units; negative = inward.
/// Almost none at the start, strong at the rim.
fn bend(m: f32) -> f32 { -(0.2 * m + 1.05 * m * m * m) }

/// Map colour for offset `d` (DIP) with `span` px total range and `s` px per DIP.
pub(crate) fn map_byte(d: f32, s: f32, span: f32) -> u8 { ((0.5 + d * s / span).clamp(0.0, 1.0) * 255.0).round() as u8 }

/// Colour of a solid brush (to recreate UI brushes on another render target).
fn col_of(b: &ID2D1Brush) -> D2D1_COLOR_F {
    use windows::core::Interface;
    b.cast::<ID2D1SolidColorBrush>().map(|s| unsafe { s.GetColor() }).unwrap_or(rgba(1.0, 1.0, 1.0, 1.0))
}

/// Circle arc (radians, clockwise from 3 o'clock).
fn arc_geo(f: &ID2D1Factory, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Option<ID2D1Geometry> {
    unsafe {
        let path = f.CreatePathGeometry().ok()?;
        let sink = path.Open().ok()?;
        sink.BeginFigure(v2(cx + r * a0.cos(), cy + r * a0.sin()), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT { point: v2(cx + r * a1.cos(), cy + r * a1.sin()), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if a1 - a0 > PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
        Some(path.into())
    }
}

/// Refraction resources, rebuilt only when the render target, size or pieces change.
struct LensRes {
    key: (windows::core::IUnknown, u32, u32),
    /// Background (wallpaper + decor) and the bent result
    back: ID2D1BitmapRenderTarget,
    out: ID2D1BitmapRenderTarget,
    /// Brush with the bent image: filling any shape with it "puts glass" there
    brush: ID2D1BitmapBrush,
    geos: Vec<ID2D1Geometry>,
    /// Green, red (a bit more) and blue (a bit less) displacement, each on its own channel
    disp: [ID2D1Effect; 3],
    chan: [ID2D1Effect; 3],
    /// Area covered by pieces (the only part processed)
    clip: D2D_RECT_F,
    /// Specular arcs of round pieces: (geometry, width, opacity)
    arcs: Vec<(ID2D1Geometry, f32, f32)>,
}

/// One or more glass pieces bending the wallpaper (and whatever the object has behind).
#[derive(Default)]
pub(crate) struct Lens {
    pieces: Vec<Piece>,
    res: Option<LensRes>,
    /// Fingerprint of the last refraction (None: must redo)
    last: Option<u64>,
    /// Metrics and brush cache for the offscreen render target
    cache: RefCell<Caches>,
}

impl Lens {
    /// Changes the pieces (different ones rebuild the map and shapes).
    fn set(&mut self, pieces: &[Piece]) {
        if self.pieces != pieces { self.pieces = pieces.to_vec(); self.res = None; self.last = None; }
    }

    /// Prepares resources. false if impossible (no device context).
    fn prepare(&mut self, ui: &Ui, w: f32, h: f32) -> bool {
        use windows::core::Interface;
        if self.pieces.is_empty() { return false; }
        let Ok(unk) = ui.rt.cast::<windows::core::IUnknown>() else { return false };
        let s = ui.s.max(0.5);
        let (pw, ph) = ((w * s).ceil() as u32, (h * s).ceil() as u32);
        if self.res.as_ref().is_some_and(|r| r.key == (unk.clone(), pw, ph)) { return true; }
        self.last = None;
        self.res = self.build(ui, unk, w, h, pw, ph);
        self.res.is_some()
    }

    fn build(&self, ui: &Ui, unk: windows::core::IUnknown, w: f32, h: f32, pw: u32, ph: u32) -> Option<LensRes> {
        use windows::core::Interface;
        let s = ui.s.max(0.5);
        let fac = unsafe { ui.rt.GetFactory().ok()? };
        unsafe {
            let mk = || ui.rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w, height: h }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok();
            let (back, out) = (mk()?, mk()?);
            let odc: ID2D1DeviceContext = out.cast().ok()?;
            // Displacement map: red = x, green = y (0.5 = still)
            let span = 2.0 * 1.06 * self.pieces.iter().map(|p| p.max_disp()).fold(1.0, f32::max) * s + 4.0;
            let bb: Vec<(f32, f32, f32, f32)> = self.pieces.iter().map(|p| p.bounds()).collect();
            let mut px = vec![0u8; (pw * ph * 4) as usize];
            for j in 0..ph {
                for i in 0..pw {
                    let (x, y) = ((i as f32 + 0.5) / s, (j as f32 + 0.5) / s);
                    let (dx, dy) = self.pieces.iter().zip(&bb)
                        .filter(|(_, b)| x >= b.0 && x <= b.2 && y >= b.1 && y <= b.3)
                        .find_map(|(p, _)| p.disp(x, y)).unwrap_or((0.0, 0.0));
                    let o = ((j * pw + i) * 4) as usize;
                    px[o] = 128;
                    px[o + 1] = map_byte(dy, s, span);
                    px[o + 2] = map_byte(dx, s, span);
                    px[o + 3] = 255;
                }
            }
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * s, dpiY: 96.0 * s };
            let map = ui.rt.CreateBitmap(D2D_SIZE_U { width: pw, height: ph }, Some(px.as_ptr() as _), pw * 4, &bp).ok()?;
            // Green with the exact offset, red a bit more, blue a bit less: each only on its channel
            let mut disp = Vec::new();
            let mut chan = Vec::new();
            for (k, c) in [(1.0f32, 1usize), (1.06, 0), (0.94, 2)] {
                let e = odc.CreateEffect(&CLSID_D2D1DisplacementMap).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_SCALE.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(span * k).to_le_bytes()).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_R.0 as u32).to_le_bytes()).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_G.0 as u32).to_le_bytes()).ok()?;
                e.SetInput(1, &map, false);
                let m = odc.CreateEffect(&CLSID_D2D1ColorMatrix).ok()?;
                let mut mx = [0.0f32; 20];
                mx[c * 5] = 1.0;
                mx[15] = 1.0;
                let bytes: Vec<u8> = mx.iter().flat_map(|v| v.to_le_bytes()).collect();
                m.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, &bytes).ok()?;
                m.SetValue(D2D1_COLORMATRIX_PROP_ALPHA_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32).to_le_bytes()).ok()?;
                m.SetInput(0, &e.GetOutput().ok()?, false);
                disp.push(e);
                chan.push(m);
            }
            let bmp = out.GetBitmap().ok()?;
            let brush: ID2D1BitmapBrush = ui.rt.CreateBitmapBrush(&bmp, None, None).ok()?;
            let mut geos = Vec::new();
            let mut arcs = Vec::new();
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in &self.pieces {
                geos.push(p.geometry(&fac)?);
                let b = p.bounds();
                (x0, y0, x1, y1) = (x0.min(b.0), y0.min(b.1), x1.max(b.2), y1.max(b.3));
                if let Shape::Circle(cx, cy, r) = p.shape {
                    // Curved highlight top-left (where light hits) and a faint reflection bottom-right
                    arcs.push((arc_geo(&fac, cx, cy, r - p.bevel * 0.30, PI * 1.08, PI * 1.40)?, (r * 0.03).clamp(1.4, 2.6), 0.55));
                    arcs.push((arc_geo(&fac, cx, cy, r - p.bevel * 0.28, PI * 0.12, PI * 0.36)?, 1.1, 0.16));
                }
            }
            let clip = rect(x0 - 2.0, y0 - 2.0, x1 + 2.0, y1 + 2.0);
            Some(LensRes { key: (unk, pw, ph), back, out, brush, geos, disp: disp.try_into().ok()?, chan: chan.try_into().ok()?, clip, arcs })
        }
    }

    /// Redoes the refraction if `key` (what's behind the object) or the wallpaper changed: the offscreen
    /// image gets the wallpaper under the widget plus `behind`. false if no glass is possible.
    fn update(&mut self, ui: &Ui, w: f32, h: f32, key: u64, behind: impl FnOnce(&Ui)) -> bool {
        use windows::core::Interface;
        if !self.prepare(ui, w, h) { return false; }
        let wall = wallpaper::under(ui);
        let full = key.rotate_left(7) ^ wall.as_ref().map(|b| b.1).unwrap_or(0x5eed) ^ (ui.ink * 1000.0) as u64;
        if self.last == Some(full) { return true; }
        let Some(r) = &self.res else { return false };
        let brt: &ID2D1RenderTarget = &r.back;
        unsafe {
            brt.BeginDraw();
            brt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            brt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            // Only what falls under the pieces (plus what the bevel pulls in from around)
            let m = self.pieces.iter().map(|p| p.max_disp()).fold(0.0, f32::max) * 1.2 + 2.0;
            let c = r.clip;
            brt.PushAxisAlignedClip(&rect(c.left - m, c.top - m, c.right + m, c.bottom + m), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Some((b, _)) = &wall { brt.DrawBitmap(b, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        }
        {
            let p = Painter { rt: brt, dw: ui.p.dw, cache: &self.cache, h: ui.p.h, s: ui.s };
            let c = |b: &ID2D1Brush| p.brush(col_of(b));
            let (white, dim, faint, card, card_edge, off, on, hov, track) = (c(&ui.white), c(&ui.dim), c(&ui.faint), c(&ui.card), c(&ui.card_edge), c(&ui.off), c(&ui.on), c(&ui.hov), c(&ui.track));
            let shadow = ui.shadow.as_ref().map(|b| p.brush(col_of(b)));
            let sub = Ui { p, rt: brt, f: ui.f, w: ui.w, s: ui.s, hover: None, shadow, glow: HashMap::new(), hits: Vec::new(),
                white, dim, faint, card, card_edge, off, on, hov, track, ink: ui.ink };
            behind(&sub);
        }
        unsafe { brt.PopAxisAlignedClip(); }
        if unsafe { brt.EndDraw(None, None) }.is_err() { self.res = None; return false; }
        let Ok(bmp) = (unsafe { r.back.GetBitmap() }) else { return false };
        let Ok(odc) = r.out.cast::<ID2D1DeviceContext>() else { return false };
        let ort: &ID2D1RenderTarget = &r.out;
        unsafe {
            ort.BeginDraw();
            ort.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            ort.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            ort.PushAxisAlignedClip(&r.clip, D2D1_ANTIALIAS_MODE_ALIASED);
            for e in &r.disp { e.SetInput(0, &bmp, true); }
            // Normal green plus added red and blue: flat areas recompose the image as-is; in the bevel the
            // channels split a hair (the rim's colour fringe)
            for (i, m) in r.chan.iter().enumerate() {
                if let Ok(img) = m.GetOutput() {
                    odc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, if i == 0 { D2D1_COMPOSITE_MODE_SOURCE_OVER } else { D2D1_COMPOSITE_MODE_PLUS });
                }
            }
            ort.PopAxisAlignedClip();
        }
        if unsafe { ort.EndDraw(None, None) }.is_err() { self.res = None; return false; }
        self.last = Some(full);
        true
    }

    /// Brush with the already-bent background (widget coordinates).
    fn brush(&self) -> Option<ID2D1Brush> { self.res.as_ref().map(|r| r.brush.clone().into()) }

    /// Fills piece `i` with its glass.
    fn fill(&self, ui: &Ui, i: usize) {
        if let (Some(r), Some(b)) = (&self.res, self.brush()) {
            if let Some(g) = r.geos.get(i) { unsafe { crate::canvas::fill_geometry(&ui.rt, g, &b); } }
        }
    }

    /// Very soft shadow under a piece (drawn before everything else).
    fn shade(&self, ui: &Ui, base: &Matrix3x2, i: usize, a: f32) {
        let Some(p) = self.pieces.get(i) else { return };
        let a = a * (1.0 - 0.6 * ui.ink);
        match p.shape {
            Shape::Circle(cx, cy, r) => glow(ui, base, cx, cy + r * 0.10, r * 1.10, rgba(0.0, 0.0, 0.0, 1.0), 0.22 * a),
            Shape::RRect(x0, y0, x1, y1, rad) => {
                for (g, dy, al) in [(0.5f32, 2.0f32, 0.12f32), (3.0, 5.0, 0.06)] {
                    unsafe { ui.rt.FillRoundedRectangle(&rrect(rect(x0 - g, y0 + dy - g, x1 + g, y1 + dy + g), rad + g), &ui.brush(rgba(0.0, 0.0, 0.0, q(al * a, 100.0)))); }
                }
            }
        }
    }

    /// Rim of piece `i`: a brighter light edge on top and a specular highlight (curved on round pieces,
    /// a streak on elongated ones). `a` = intensity.
    fn rim(&self, ui: &Ui, i: usize, a: f32) {
        let Some(p) = self.pieces.get(i).copied() else { return };
        let st = round_stroke(ui.rt);
        let k = ui.ink;
        let (x0, y0, x1, y1) = p.bounds();
        let edge = lin(ui, 0.0, y0, 0.0, y1, &[(0.0, wh(q(lerp(0.50, 0.85, k) * a, 50.0))), (0.5, wh(q(lerp(0.08, 0.25, k) * a, 50.0))), (1.0, wh(q(lerp(0.22, 0.5, k) * a, 50.0)))]);
        unsafe {
            match p.shape {
                Shape::Circle(cx, cy, r) => {
                    ui.rt.DrawEllipse(&ellipse(cx, cy, r - 0.5), &edge, 1.0, None);
                    if let Some(res) = &self.res {
                        for (g, sw, al) in &res.arcs {
                            // Only this piece's arcs (same order, two per round piece)
                            if g.GetBounds(None).ok().filter(|bx| bx.left >= cx - r - 1.0 && bx.right <= cx + r + 1.0 && bx.top >= cy - r - 1.0 && bx.bottom <= cy + r + 1.0).is_some() {
                                ui.rt.DrawGeometry(g, &ui.brush(wh(q(al * a, 50.0))), *sw, st.as_ref());
                            }
                        }
                    }
                }
                Shape::RRect(_, _, _, _, rad) => {
                    // Near the rim thick glass darkens slightly (internal reflection) and the edge glints
                    let ins_d = (p.bevel * 0.22).clamp(1.5, 3.0);
                    ui.rt.DrawRoundedRectangle(&rrect(rect(x0 + ins_d, y0 + ins_d, x1 - ins_d, y1 - ins_d), (rad - ins_d).max(0.0)), &ui.brush(rgba(0.0, 0.0, 0.0, q(0.16 * a * (1.0 - 0.5 * k), 50.0))), 1.2, None);
                    ui.rt.DrawRoundedRectangle(&rrect(rect(x0 + 0.5, y0 + 0.5, x1 - 0.5, y1 - 0.5), (rad - 0.5).max(0.0)), &edge, 1.0, None);
                    let (w, h) = (x1 - x0, y1 - y0);
                    let ins = (p.bevel * 0.38).clamp(1.5, 5.0);
                    if w >= h {
                        // Elongated: long highlight along the top edge, fading towards the ends
                        let (a0, a1) = (x0 + rad.max(ins), x1 - rad.max(ins));
                        if a1 > a0 {
                            let fade = lin(ui, a0, 0.0, a1, 0.0, &[(0.0, wh(0.0)), (0.15, wh(q(0.50 * a, 50.0))), (0.7, wh(q(0.30 * a, 50.0))), (1.0, wh(0.0))]);
                            ui.rt.DrawLine(v2(a0, y0 + ins), v2(a1, y0 + ins), &fade, 1.3, st.as_ref());
                        }
                    } else {
                        // Column: vertical highlight along the left edge
                        let (b0, b1) = (y0 + rad.max(ins), y1 - rad.max(ins));
                        if b1 > b0 {
                            let fade = lin(ui, 0.0, b0, 0.0, b1, &[(0.0, wh(q(0.55 * a, 50.0))), (0.6, wh(q(0.25 * a, 50.0))), (1.0, wh(0.0))]);
                            ui.rt.DrawLine(v2(x0 + ins, b0), v2(x0 + ins, b1), &fade, 1.2, st.as_ref());
                        }
                    }
                }
            }
        }
    }
}

/// Fixed machine info (read once).
struct SysInfo { user: String, pc: String, os: String, cpu: String, model: String }

/// String value from the Windows registry.
pub(crate) fn reg_sz(root: windows::Win32::System::Registry::HKEY, key: &str, val: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut buf = vec![0u16; 256];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(val), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        let s = String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

/// "AMD Ryzen 7 5800H with Radeon Graphics" -> "AMD Ryzen 7 5800H"; "Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz" -> "Intel Core i7-9750H".
fn short_cpu(s: &str) -> String {
    let mut s = s.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    if let Some(i) = s.find(" @ ") { s.truncate(i); }
    for sep in [" with ", " w/ "] { if let Some(i) = s.find(sep) { s.truncate(i); } }
    let mut words: Vec<&str> = s.split_whitespace().collect();
    // Trailing "8-Core Processor", "Processor", "CPU" are noise
    if words.len() > 2 && words[words.len() - 1].eq_ignore_ascii_case("Processor") && words[words.len() - 2].to_ascii_lowercase().ends_with("-core") { words.truncate(words.len() - 2); }
    while words.len() > 1 && (words[words.len() - 1].eq_ignore_ascii_case("Processor") || words[words.len() - 1].eq_ignore_ascii_case("CPU")) { words.pop(); }
    words.join(" ")
}

/// "DESKTOP-ANA" -> "Desktop-Ana".
fn title_case(s: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for ch in s.chars() {
        if up { out.extend(ch.to_uppercase()); } else { out.extend(ch.to_lowercase()); }
        up = !ch.is_alphanumeric();
    }
    out
}

fn sysinfo() -> &'static SysInfo {
    static I: std::sync::OnceLock<SysInfo> = std::sync::OnceLock::new();
    I.get_or_init(|| {
        use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE as LM;
        let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
        let build: u32 = reg_sz(LM, nt, "CurrentBuildNumber").and_then(|b| b.parse().ok()).unwrap_or(0);
        let name = if build >= 22000 { "Windows 11" } else { "Windows 10" };
        let dv = reg_sz(LM, nt, "DisplayVersion").unwrap_or_default();
        let os = format!("{name} {dv}{}", if build > 0 { format!(" ({build})") } else { String::new() }).split_whitespace().collect::<Vec<_>>().join(" ");
        let cpu = reg_sz(LM, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", "ProcessorNameString").map(|c| short_cpu(&c)).unwrap_or_default();
        let (user, pc, model) = if sys::demo() { ("alex".to_string(), "desktop".to_string(), String::new()) } else {
            let bios = "HARDWARE\\DESCRIPTION\\System\\BIOS";
            let junk = |s: &String| { let l = s.to_lowercase(); l.contains("o.e.m") || l.contains("system product") || l.contains("default string") || l.contains("system manufacturer") };
            let mk = reg_sz(LM, bios, "SystemManufacturer").filter(|s| !junk(s)).unwrap_or_default();
            let pr = reg_sz(LM, bios, "SystemProductName").filter(|s| !junk(s)).unwrap_or_default();
            let model = if pr.to_lowercase().starts_with(&mk.to_lowercase()) || mk.is_empty() { pr } else { format!("{mk} {pr}") };
            (std::env::var("USERNAME").unwrap_or_default().to_lowercase(), std::env::var("COMPUTERNAME").unwrap_or_default().to_lowercase(), model.trim().to_string())
        };
        SysInfo { user, pc, os, cpu, model }
    })
}

/// "3 d 4 h 12 min", "4 h 12 min" or "12 min".
fn uptime_words(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 { format!("{d} d {h} h {m} min") } else if h > 0 { format!("{h} h {m} min") } else { format!("{m} min") }
}

/// Big uptime: "3:25" (hours:minutes) or, after a day, "2d 3h".
fn uptime_big(s: u64) -> String {
    let (d, h, m) = (s / 86400, s / 3600 % 24, s / 60 % 60);
    if d > 0 { format!("{d}d {h}h") } else { format!("{h}:{m:02}") }
}

/// Machine card: Windows logo of four glass tiles bending the wallpaper with big thin uptime below;
/// grey keys and white values on the right; CPU and memory as thin bars at the bottom.
#[derive(Default)]
pub struct TermW { cpu: f32, ram: f32, lens: Lens }

impl Widget for TermW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::System);
        let (w, h) = (l.w, l.h);
        let wide = l.sz == Sz::ExtraLarge;
        // Logo (corner, tile side), uptime (x, y) and the card (x, y, rows, step)
        let (lx, ly, ts) = if l.sz == Sz::Large { (20.0, 58.0, 26.0) } else { (22.0, 60.0, 38.0) };
        let (ux, uy) = if wide { (17.0, 145.0) } else if l.sz == Sz::Large { (88.0, 46.0) } else { (124.0, 52.0) };
        let (x0, ry, nrows, step) = match l.sz { Sz::ExtraLarge => (300.0, 64.0, 7, 26.0), Sz::Large => (20.0, 140.0, 6, 24.0), _ => (20.0, 170.0, 7, 28.0) };
        let info = sysinfo();
        let sd = deskdata::SYS.lock().unwrap().clone();
        let cpu_now = sd.as_ref().and_then(|s| s.cpu.last().copied()).unwrap_or(0.0);
        let ram_now = sd.as_ref().and_then(|s| s.ram.last().copied()).unwrap_or(0.0);
        let kin = ez(t, 0.1, 0.9);
        approach(&mut self.cpu, cpu_now * kin, dt.min(0.2), 0.3);
        approach(&mut self.ram, ram_now * kin, dt.min(0.2), 0.3);
        let rt = ui.rt;
        let base = cur_xf(ui);
        let gf = gfonts(ui);
        let pc = if info.pc.is_empty() { "equipo" } else { &info.pc };
        let user = if info.user.is_empty() { "usuario" } else { &info.user };
        deskw::header(ui, d, &title_case(pc), &format!("{user}@{pc}"), w);

        // Windows logo as four solid glass tiles bending the wallpaper
        let kl = ez(t, 0.05, 0.6);
        let gap = if ts < 30.0 { 4.0 } else { 5.0 };
        let tiles: Vec<Piece> = (0..4).map(|i| {
            let (x, y) = (lx + (i % 2) as f32 * (ts + gap), ly + (i / 2) as f32 * (ts + gap));
            Piece::slab(x, y, x + ts, y + ts, 6.0 * ts / 38.0, 15.0 * ts / 38.0, 1.5)
        }).collect();
        self.lens.set(&tiles);
        popup::push_alpha(rt, kl);
        for i in 0..4 { self.lens.shade(ui, &base, i, 1.0); }
        if self.lens.update(ui, w, h, 0, |_| {}) { for i in 0..4 { self.lens.fill(ui, i); } }
        for (i, p) in tiles.iter().enumerate() {
            let (x0, y0, x1, y1) = p.bounds();
            // Glass body: a veil brightening towards the top (where light hits)
            let body = lin(ui, 0.0, y0, 0.0, y1, &[(0.0, wh(q(lerp(0.07, 0.18, ui.ink), 50.0))), (0.6, wh(0.0)), (1.0, wh(q(lerp(0.03, 0.08, ui.ink), 50.0)))]);
            unsafe { rt.FillRoundedRectangle(&rrect(rect(x0, y0, x1, y1), 6.0 * ts / 38.0), &body); }
            self.lens.rim(ui, i, 1.0);
        }
        crate::popup::pop_layer(&rt);

        // Uptime, below (or beside) the logo, unobstructed
        let up = if sys::demo() { 3 * 3600 + 25 * 60 + 9 } else { (unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }) / 1000 };
        let ku = ez(t, 0.15, 0.6);
        popup::push_alpha(rt, ku);
        ui.text(&gf.clock, &uptime_big(up), ux, uy + 6.0 * (1.0 - ku), 66.0, &ui.white);
        crate::popup::pop_layer(&rt);
        // A tiny accent dot: the machine is still on
        dot(rt, ux + 6.0, uy + 77.0, 2.2, &ui.brush(acc(1.0)));
        ui.text(&ui.f.small, &fit(ui, &ui.f.small, &format!("{} · {}", i18n::t("encendido"), uptime_words(up)), w - ux - 34.0), ux + 14.0, uy + 68.0, 18.0, &ui.dim);

        // Card: grey keys, white values
        let st = deskdata::STORE.lock().unwrap().clone();
        let c_drive = st.as_ref().and_then(|s| s.drives.iter().find(|d| d.root.to_ascii_uppercase().starts_with("C:")).or(s.drives.first()).cloned());
        let media = MEDIA.lock().unwrap().clone();
        let mut rows: Vec<(&str, String)> = vec![
            (i18n::t("SO"), info.os.clone()),
            ("CPU", if info.cpu.is_empty() { "—".into() } else { info.cpu.clone() }),
            ("RAM", sd.as_ref().filter(|s| s.ram_total > 0).map(|s| format!("{} / {}", deskdata::fmt_bytes(s.ram_used), deskdata::fmt_bytes(s.ram_total))).unwrap_or_else(|| "—".into())),
        ];
        if let Some(dr) = &c_drive {
            let used = dr.total.saturating_sub(dr.free);
            let letter = dr.root.trim_end_matches('\\').to_string();
            let key: &str = if letter.eq_ignore_ascii_case("C:") { i18n::t("Disco C:") } else { i18n::t("Disco") };
            rows.push((key, format!("{} / {} ({:.0} %)", deskdata::fmt_bytes(used), deskdata::fmt_bytes(dr.total), used as f32 * 100.0 / dr.total.max(1) as f32)));
        }
        if let Some((p, ch)) = deskw::pc_battery() { rows.push((i18n::t("Batería"), if ch { i18n::tf("{} % · cargando", &[&p]) } else { format!("{p} %") })); }
        if !info.model.is_empty() { rows.push((i18n::t("Modelo"), info.model.clone())); }
        rows.push((i18n::t("Sonando"), media.as_ref().map(|m| if m.artist.is_empty() { m.title.clone() } else { format!("{} — {}", m.title, m.artist) }).unwrap_or_else(|| "—".into())));
        let kx = x0 + 80.0;
        let maxw = w - 20.0 - kx;
        let mut y = ry;
        for (i, (k, v)) in rows.iter().take(nrows).enumerate() {
            let ki = ez(t, 0.12 + 0.04 * i as f32, 0.35);
            popup::push_alpha(rt, ki);
            let dx = 6.0 * (1.0 - ki);
            ui.text(&ui.f.sub, k, x0 + dx, y, 20.0, &ui.dim);
            ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, v, maxw), kx + dx, y, 20.0, &ui.white);
            crate::popup::pop_layer(&rt);
            y += step;
        }

        // Column: last minute's CPU as a thin line
        if l.sz == Sz::Column {
            if let Some(s) = sd.as_ref().filter(|s| s.cpu.len() > 1) {
                let (gx0, gx1, gy0, gy1) = (20.0, w - 20.0, y + 30.0, h - 76.0);
                let pts: Vec<f32> = s.cpu.iter().rev().take(60).rev().copied().collect();
                // Scale by the reading (20 % steps): at a fixed 100 % scale an idle CPU hugged the floor and the
                // chart looked empty
                let top = ((pts.iter().copied().fold(0.0f32, f32::max) * 1.25 / 20.0).ceil() * 20.0).clamp(20.0, 100.0);
                ui.text(&ui.f.small, &format!("{} · 60 s · {:.0} %", i18n::t("Procesador"), top), gx0, y + 6.0, 18.0, &ui.faint);
                unsafe { rt.FillRectangle(&rect(gx0, gy1, gx1, gy1 + 1.0 / ui.s.max(0.5)), &ui.track); }
                unsafe { rt.FillRectangle(&rect(gx0, gy0, gx1, gy0 + 1.0 / ui.s.max(0.5)), &ui.wa(0.06)); }
                let n = pts.len();
                let kg = ez(t, 0.3, 0.6);
                let st = round_stroke(rt);
                let line = ui.wa(q(0.8 * kg, 20.0));
                let py = |v: f32| gy1 - (v / top).clamp(0.0, 1.0) * (gy1 - gy0) * kg;
                for i in 1..n {
                    let (xa, xb) = (gx1 - (n - i) as f32 * (gx1 - gx0) / 59.0, gx1 - (n - 1 - i) as f32 * (gx1 - gx0) / 59.0);
                    unsafe { rt.DrawLine(v2(xa, py(pts[i - 1])), v2(xb, py(pts[i])), &line, 1.3, st.as_ref()); }
                }
                if let Some(v) = pts.last() { dot(rt, gx1, py(*v), 2.2, &ui.brush(acc(1.0))); }
            }
        }

        // Bottom: CPU and memory as thin bars, plus the time (if it fits)
        ui.sep(h - 58.0);
        let fy = h - 42.0;
        let bw = if wide { 120.0 } else { 56.0 };
        let mut x = 20.0;
        for (lab, v) in [("CPU", self.cpu), ("RAM", self.ram)] {
            ui.text(&ui.f.small, lab, x, fy, 22.0, &ui.dim);
            let bx = x + ui.p.width(&ui.f.small, "RAM") + 10.0;
            bar(ui, bx, fy + 9.0, bw, 4.0, v / 100.0);
            ui.text(&ui.f.small, &format!("{:.0} %", v), bx + bw + 8.0, fy, 22.0, &ui.white);
            x = bx + bw + 8.0 + ui.p.width(&ui.f.small, "100 %") + if wide { 26.0 } else { 18.0 };
        }
        let now = unsafe { GetLocalTime() };
        let hm = format!("{:02}:{:02}", now.wHour, now.wMinute);
        if x - 8.0 + ui.p.width(&gf.mid, &hm) < w - 20.0 { ui.text_r(&gf.mid, &hm, w - 20.0, fy - 1.0, 24.0, &ui.white); }
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn animating(&self, t: f32) -> bool { t < 1.4 }
}

const DCOLS: usize = 20;

/// Spectrum as solid glass columns bending the wallpaper, height following the audio, with the peak
/// as a hairline (the highest one in the accent).
pub struct SpecDotsW { lv: [f32; MAXCOLS], peak: [f32; MAXCOLS], hold: [f32; MAXCOLS], alive: f32, moving: bool, lens: Lens }

/// Columns in wide sizes (Strip, Extra large); `DCOLS` elsewhere.
const MAXCOLS: usize = 40;

impl Default for SpecDotsW { fn default() -> Self { SpecDotsW { lv: [0.0; MAXCOLS], peak: [0.0; MAXCOLS], hold: [0.0; MAXCOLS], alive: 0.0, moving: false, lens: Lens::default() } } }

/// Column height for a level, slightly compressed (with music the spectrum rarely drops below half, so
/// columns would always be nearly full).
fn shape(v: f32) -> f32 { v.clamp(0.0, 1.0).powf(1.5) }

/// Advances a column's peak: rises with the level, holds briefly, then falls accelerating.
fn peak_step(peak: &mut f32, hold: &mut f32, lv: f32, dt: f32) {
    if lv >= *peak { *peak = lv; *hold = 0.0; return; }
    *hold += dt;
    if *hold > 0.35 { *peak = (*peak - dt * (0.15 + 0.9 * (*hold - 0.35))).max(lv).max(0.0); }
}

impl Widget for SpecDotsW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Visual);
        let (w, h) = (l.w, l.h);
        let ncols = if l.is_wide() && l.w > 400.0 { MAXCOLS } else { DCOLS };
        let dt = dt.min(0.1);
        let src = levels_now();
        let k = 1.0 - (-dt / 0.05).exp();
        let mut energy = 0.0;
        self.moving = false;
        for c in 0..ncols {
            let v = col_level(&src, c, ncols);
            self.lv[c] += (v - self.lv[c]) * k;
            energy += self.lv[c];
            let before = self.peak[c];
            peak_step(&mut self.peak[c], &mut self.hold[c], self.lv[c], dt);
            if self.peak[c] > 0.004 && (self.peak[c] - before).abs() > 1e-5 { self.moving = true; }
        }
        let on = energy / ncols as f32 > 0.02;
        self.alive += ((if on { 1.0 } else { 0.0 }) - self.alive) * (1.0 - (-dt / 0.3).exp());
        let rt = ui.rt;
        let base = cur_xf(ui);
        // Status line
        let live = self.alive > 0.5;
        dot(rt, 21.0, 19.0, 2.6, &ui.brush(if live { acc(1.0) } else { ui.ic(0.3) }));
        ui.text(&ui.f.small, if live { i18n::t("en vivo") } else { i18n::t("en pausa") }, 30.0, 10.0, 18.0, &ui.dim);
        let media = MEDIA.lock().unwrap().as_ref().map(|m| (m.title.clone(), m.artist.clone()));
        // Two-row sizes: song large on top; one-row sizes: title small on the right
        let tall = l.rows() >= 2;
        if let Some((tt, ar)) = &media {
            if tall {
                ui.text(&d.title, &fit(ui, &d.title, tt, w - 40.0), 20.0, 34.0, 22.0, &ui.white);
                ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, ar, w - 40.0), 20.0, 58.0, 18.0, &ui.dim);
            } else { let s = fit(ui, &ui.f.small, tt, w * 0.55); ui.text_r(&ui.f.small, &s, w - 18.0, 10.0, 18.0, &ui.faint); }
        }
        // Solid glass columns: the map covers full columns (built once) and each frame only fills the
        // current height with glass
        let (x0, x1, top, floor) = (20.0, w - 20.0, if tall { 96.0 } else { 40.0 }, h - 16.0);
        let pitch = (x1 - x0) / ncols as f32;
        let bw = (pitch * 0.64).round().max(4.0);
        let span = floor - top;
        let top_c = (0..ncols).fold(0, |a, c| if self.peak[c] > self.peak[a] { c } else { a });
        let xs: Vec<f32> = (0..ncols).map(|c| (x0 + c as f32 * pitch + (pitch - bw) / 2.0).round()).collect();
        let cols: Vec<Piece> = xs.iter().map(|&x| Piece::slab(x, top, x + bw, floor, bw / 2.0, bw / 2.0, 1.0)).collect();
        self.lens.set(&cols);
        let glass = self.lens.update(ui, w, h, 0, |_| {});
        let st = round_stroke(rt);
        let body = lin(ui, 0.0, top, 0.0, floor, &[(0.0, wh(q(lerp(0.16, 0.30, ui.ink), 50.0))), (1.0, wh(q(lerp(0.04, 0.10, ui.ink), 50.0)))]);
        let edge = ui.wa(q(lerp(0.38, 0.6, ui.ink), 50.0));
        let shine = wh(0.5);
        let (b_peak, a_peak) = (ui.wa(0.6), ui.brush(acc(1.0)));
        let gb = self.lens.brush();
        for (c, &x) in xs.iter().enumerate() {
            // On appear, columns rise left to right
            let kin = ez(t, 0.012 * c as f32, 0.5);
            let hh = (shape(self.lv[c]) * span * kin).max(bw);
            let r = rrect(rect(x, floor - hh, x + bw, floor), bw / 2.0);
            unsafe {
                if glass { if let Some(b) = &gb { rt.FillRoundedRectangle(&r, b); } }
                rt.FillRoundedRectangle(&r, &body);
                rt.DrawRoundedRectangle(&rrect(rect(x + 0.5, floor - hh + 0.5, x + bw - 0.5, floor - 0.5), bw / 2.0 - 0.5), &edge, 1.0, None);
                // Vertical highlight along the left edge
                if hh > bw + 4.0 { rt.DrawLine(v2(x + 2.2, floor - hh + bw / 2.0), v2(x + 2.2, floor - bw / 2.0), &ui.brush(shine), 1.0, st.as_ref()); }
            }
            let ph = shape(self.peak[c]) * span * kin;
            if ph > hh + 3.0 {
                let y = floor - ph;
                let b = if c == top_c && self.peak[c] > 0.06 { &a_peak } else { &b_peak };
                unsafe { rt.FillRectangle(&rect(x, y - 0.5, x + bw, y + 0.5), b); }
            }
        }
        let _ = base;
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool {
        if deskdata::VISIBLE.load(Ordering::Relaxed) { audioviz::want(); }
        true
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.alive > 0.01 || self.moving }
    fn smooth(&self) -> bool { self.alive > 0.01 }
    fn frame_ms(&self) -> u32 { if self.alive > 0.01 { 16 } else { 50 } }
}

const ORB_N: usize = 70;
const RING_N: usize = 84;
/// Golden angle (radians): spreads sphere points without clumping.
const GOLDEN: f32 = 2.399_963;
/// Particle ring: semi-axes relative to the orb radius.
const RING_RX: f32 = 1.55;
const RING_RY: f32 = 0.30;

/// Points evenly spread over a unit sphere (Fibonacci spiral).
fn fib_sphere(n: usize) -> Vec<[f32; 3]> {
    (0..n).map(|i| {
        let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
        let r = (1.0 - y * y).max(0.0).sqrt();
        let (s, c) = (i as f32 * GOLDEN).sin_cos();
        [c * r, y, s * r]
    }).collect()
}

/// Rotates a point: first around the vertical axis (`yaw`), then the horizontal (`pitch`).
fn rotate(p: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (x, z) = (p[0] * cy + p[2] * sy, -p[0] * sy + p[2] * cy);
    let (sp, cp) = pitch.sin_cos();
    [x, p[1] * cp - z * sp, p[1] * sp + z * cp]
}

/// Solid glass orb: a spinning particle cloud inside and a white core pulsing with the audio, with a
/// particle ring around; everything behind is seen through it, lens-bent, with a tiny accent moon.
pub struct OrbW { pts: Vec<[f32; 3]>, yaw: f32, energy: f32, alive: f32, lens: Lens }

impl Default for OrbW { fn default() -> Self { OrbW { pts: fib_sphere(ORB_N), yaw: 3.77, energy: 0.0, alive: 0.0, lens: Lens::default() } } }

/// Ring particles on one side (`front`: those in front of the orb), with fake blur.
#[allow(clippy::too_many_arguments)]
fn orbit_ring(u: &Ui, base: &Matrix3x2, cx: f32, cy: f32, r: f32, yaw: f32, ki: f32, front: bool) {
    for i in 0..RING_N {
        let a = i as f32 / RING_N as f32 * TAU + yaw * 0.6;
        let (s, c) = a.sin_cos();
        if (s >= 0.0) != front { continue; }
        let (x, y) = (cx + c * RING_RX * r * ki, cy + s * RING_RY * r * ki);
        let d = (s + 1.0) / 2.0;
        let hr = 2.0 + 2.5 * (1.0 - d);
        place(u, base, x, y, hr, hr);
        let b = rad(u, 0.0, 0.0, &[(0.0, u.ic(q((0.08 + 0.18 * d) * ki, 10.0))), (1.0, u.ic(0.0))]);
        unsafe { u.rt.FillEllipse(&ellipse(0.0, 0.0, 1.0), &b); }
        reset(u, base);
        dot(u.rt, x, y, 0.5 + 0.8 * d, &u.wa(q((0.30 + 0.6 * d) * ki, 10.0)));
    }
}

impl Widget for OrbW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Visual);
        let (w, h) = (l.w, l.h);
        let dt = dt.min(0.1);
        let src = levels_now();
        let e = band_mean(&src, 0, audioviz::BANDS);
        self.alive += ((if e > 0.02 { 1.0 } else { 0.0 }) - self.alive) * (1.0 - (-dt / 0.3).exp());
        let target = (band_mean(&src, 0, 8) * 0.7 + e * 0.6).min(1.0);
        self.energy += (target - self.energy) * (1.0 - (-dt / (if target > self.energy { 0.05 } else { 0.25 })).exp());
        if !reduced() { self.yaw = (self.yaw + dt * 0.42) % TAU; }
        let rt = ui.rt;
        let base = cur_xf(ui);
        let live = self.alive > 0.5;
        dot(rt, 21.0, 19.0, 2.6, &ui.brush(if live { acc(1.0) } else { ui.ic(0.3) }));
        ui.text(&ui.f.small, if live { i18n::t("en vivo") } else { i18n::t("en pausa") }, 30.0, 10.0, 18.0, &ui.dim);
        let ki = ez(t, 0.0, 0.8);
        let en = q(self.energy, 16.0);
        // The orb; in Tall and Large, the song below (outside the glass)
        let (cx, cy, r) = match l.sz {
            Sz::Tall => (w / 2.0, 150.0, (w * 0.30).round()),
            Sz::Large => (w / 2.0, h / 2.0 - 4.0, (w * 0.26).round()),
            _ => (w / 2.0, h / 2.0 + 10.0, (w.min(h) * 0.27).round()),
        };
        if l.sz != Sz::Small {
            if let Some((tt, ar)) = MEDIA.lock().unwrap().as_ref().map(|m| (m.title.clone(), m.artist.clone())) {
                let kt = ez(t, 0.2, 0.5);
                popup::push_alpha(rt, kt);
                let ty = if l.sz == Sz::Tall { 246.0 } else { h - 62.0 };
                ui.text_c(&d.title, &fit(ui, &d.title, &tt, w - 36.0), w / 2.0, ty, 22.0, &ui.white);
                ui.text_c(&ui.f.sub, &fit(ui, &ui.f.sub, &ar, w - 36.0), w / 2.0, ty + 24.0, 18.0, &ui.dim);
                crate::popup::pop_layer(&rt);
            }
        }
        let (yaw, pts) = (self.yaw, &self.pts);
        self.lens.set(&[Piece::disc(cx, cy, r, r, 0.55)]);
        // Behind: the wallpaper (from the lens), the back half of the ring, the inner cloud and the
        // pulsing core
        let back = |u: &Ui| {
            // The offscreen image has no transform: each render target uses its own
            let b0 = cur_xf(u);
            orbit_ring(u, &b0, cx, cy, r, yaw, ki, false);
            glow(u, &b0, cx, cy, r * (0.16 + 0.14 * en) * ki, u.ic(1.0), (0.35 + 0.35 * en) * ki);
            for p in pts {
                let p = rotate(*p, yaw, -0.36);
                let d = (p[2] + 1.0) / 2.0;
                dot(u.rt, cx + p[0] * r * 0.55, cy - p[1] * r * 0.55, 0.5 + 0.9 * d, &u.wa(q((0.15 + 0.6 * d) * ki, 10.0)));
            }
            dot(u.rt, cx, cy, 1.8 + 1.4 * en, &u.wa(0.9 * ki));
        };
        // Only re-refract if something inside moved
        let key = ((yaw.to_bits() as u64) << 32) | (en.to_bits() ^ ki.to_bits().rotate_left(11)) as u64;
        self.lens.shade(ui, &base, 0, ki);
        if self.lens.update(ui, w, h, key, back) {
            popup::push_alpha(rt, ki);
            self.lens.fill(ui, 0);
            unsafe { rt.FillEllipse(&ellipse(cx, cy, r), &ui.brush(wh(0.04))); }
            self.lens.rim(ui, 0, 1.0);
            crate::popup::pop_layer(&rt);
        }
        // Front half of the ring, above the glass
        orbit_ring(ui, &base, cx, cy, r, yaw, ki, true);
        // The moon orbits the ring; dimmed behind the orb
        let a = yaw * 1.3;
        let (mx, my) = (cx + a.cos() * RING_RX * r * ki, cy + a.sin() * RING_RY * r * ki);
        let behind = a.sin() < 0.0 && ((mx - cx).powi(2) + (my - cy).powi(2)).sqrt() < r;
        dot(rt, mx, my, 2.4, &ui.brush(acc(if behind { 0.35 } else { 1.0 } * ki)));
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool {
        if deskdata::VISIBLE.load(Ordering::Relaxed) { audioviz::want(); }
        true
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 || !reduced() || self.alive > 0.01 }
    fn smooth(&self) -> bool { self.alive > 0.01 }
    fn frame_ms(&self) -> u32 { if self.alive > 0.01 { 16 } else { 33 } }
}

/// Fraction of the minute (0..1) shown by the seconds arc.
fn sec_frac(s: u16) -> f32 { (s.min(59) as f32) / 60.0 }

/// Round watch with a glass dome over the whole face, flat in the centre (time and date read as-is),
/// bending only the wallpaper, minute marks and hairline seconds arc (accent tip) at the rim.
#[derive(Default)]
pub struct EyeW { sec: f32, moving: bool, lens: Lens }

impl Widget for EyeW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, _d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Clocks);
        let (w, h) = (l.w, l.h);
        let big = l.sz == Sz::Large;
        let rt = ui.rt;
        let base = cur_xf(ui);
        let gf = gfonts(ui);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let now = unsafe { GetLocalTime() };
        let kt = ez(t, 0.1, 0.5);
        let hm = format!("{:02}:{:02}", now.wHour, now.wMinute);
        let date = format!("{} {}", i18n::weekday(now.wDayOfWeek as usize), now.wDay);
        // Seconds hand (under the glass)
        let target = sec_frac(now.wSecond);
        if target < self.sec - 0.01 || reduced() { self.sec = target; self.moving = false; }
        else { self.moving = approach(&mut self.sec, target, dt.min(0.1), 0.09); }
        let ka = ez(t, 0.25, 0.5);
        let frac = self.sec * ka;
        // The watch crystal covers the whole face; flat in the centre (time reads as-is), bending only at
        // the rim where the minute marks and wallpaper are
        let cr = (w.min(h) / 2.0 - 4.0).round();
        // The dome magnifies towards the edge: marks sit slightly inward (up to 0.87 r) and the glass
        // carries them to the rim; the seconds arc stays in the flat part
        let mk = cr * 0.87;
        let ar = cr * 0.66;
        self.lens.set(&[Piece::disc(cx, cy, cr, cr * 0.28, 0.4)]);
        let dial = |u: &Ui| {
            // Minute marks (hour marks longer)
            for i in 0..60 {
                let a = i as f32 / 60.0 * TAU;
                let (s, c) = a.sin_cos();
                let (r0, sw, al) = if i % 5 == 0 { (mk - 9.0, 1.4, 0.62) } else { (mk - 5.0, 1.0, 0.30) };
                unsafe { u.rt.DrawLine(v2(cx + r0 * s, cy - r0 * c), v2(cx + mk * s, cy - mk * c), &u.wa(q(al * ka, 50.0)), sw, None); }
            }
            // Seconds: hairline track, white arc and accent tip
            unsafe { u.rt.DrawEllipse(&ellipse(cx, cy, ar), &u.wa(q(0.10 * ka, 100.0)), 1.0, None); }
            let pt = |a: f32| v2(cx + ar * a.sin(), cy - ar * a.cos());
            const SEG: f32 = 120.0;
            let n = (frac * SEG).ceil() as usize;
            let arc_b = u.wa(0.55);
            for i in 0..n {
                let (a0, a1) = (i as f32 / SEG * TAU, ((i + 1) as f32 / SEG).min(frac) * TAU);
                unsafe { u.rt.DrawLine(pt(a0), pt(a1), &arc_b, 1.5, None); }
            }
            let head = pt(frac * TAU);
            dot(u.rt, head.X, head.Y, 2.4 * ka, &u.brush(acc(1.0)));
        };
        let kc = ez(t, 0.0, 0.5);
        popup::push_alpha(rt, kc);
        self.lens.shade(ui, &base, 0, 0.8);
        let key = ((frac * 4000.0) as u64) << 8 | (ka * 100.0) as u64;
        if self.lens.update(ui, w, h, key, dial) { self.lens.fill(ui, 0); }
        // A faint veil inside the glass so the time reads on any background
        let veil = rgba(lerp(0.0, 1.0, ui.ink), lerp(0.0, 1.0, ui.ink), lerp(0.0, 1.0, ui.ink), q(lerp(0.16, 0.22, ui.ink), 50.0));
        unsafe { rt.FillEllipse(&ellipse(cx, cy, cr), &ui.brush(veil)); }
        crate::popup::pop_layer(&rt);

        // Time and date on top, undistorted (in the flat part of the glass)
        popup::push_alpha(rt, kt);
        if big {
            // Large: time in the bigger thin font and the four cardinal hours in the flat part
            ui.text_c(&gf.clock, &hm, cx, cy - 42.0 + 6.0 * (1.0 - kt), 66.0, &ui.white);
            ui.text_c(&ui.f.sub, &date, cx, cy + 24.0, 18.0, &ui.dim);
            let rn = cr * 0.50;
            for (i, n) in ["12", "3", "6", "9"].iter().enumerate() {
                let a = i as f32 * PI / 2.0;
                let (nx, ny) = (cx + rn * a.sin(), cy - rn * a.cos());
                ui.text_c(&ui.f.small, n, nx, ny - 8.0, 16.0, &ui.faint);
            }
        } else {
            ui.text_c(&gf.face, &hm, cx, cy - 32.0 + 6.0 * (1.0 - kt), 50.0, &ui.white);
            ui.text_c(&ui.f.sub, &date, cx, cy + 15.0, 18.0, &ui.dim);
        }
        crate::popup::pop_layer(&rt);
        // Glass sheen: thin rim and a curved reflection top-left
        popup::push_alpha(rt, kc);
        self.lens.rim(ui, 0, 1.0);
        crate::popup::pop_layer(&rt);
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.moving }
}

const WN: usize = 72;
const HUB: f32 = 11.0;
const PACK: f32 = 27.0;

/// Tape radius on each reel (left, right) for progress 0..1: tape passed is area, so the radius goes
/// with the square root (left empties, right fills).
fn reel_radii(prog: f32) -> (f32, f32) {
    let p = prog.clamp(0.0, 1.0);
    let span = PACK * PACK - HUB * HUB;
    ((HUB * HUB + span * (1.0 - p)).sqrt(), (HUB * HUB + span * p).sqrt())
}

/// Base cassette size (the Strip one); other sizes scale it whole.
const TAPE_W: f32 = 226.0;
const TAPE_H: f32 = 118.0;

/// Cassette layout: scale and corner of the cassette, and the song column (x0, xr, title, wave centre
/// and amplitude, progress and controls).
struct TapeLay { s: f32, ox: f32, oy: f32, x0: f32, xr: f32, ty: f32, mid: f32, amp: f32, py: f32, bcx: f32, cyb: f32 }

fn tape_lay(l: desk::Lay) -> TapeLay {
    let (w, h) = (l.w, l.h);
    match l.sz {
        // Large: cassette on top at full width, song below
        Sz::Large => { let s = (w - 60.0) / TAPE_W; TapeLay { s, ox: 30.0, oy: 14.0, x0: 20.0, xr: w - 20.0, ty: 186.0, mid: 250.0, amp: 16.0, py: 280.0, bcx: w / 2.0, cyb: h - 30.0 } }
        // Extra large: big cassette on the left, song to its right
        Sz::ExtraLarge => { let s = 380.0 / TAPE_W; TapeLay { s, ox: 22.0, oy: (h - TAPE_H * s) / 2.0, x0: 438.0, xr: w - 22.0, ty: 70.0, mid: 170.0, amp: 30.0, py: 240.0, bcx: (438.0 + w - 22.0) / 2.0, cyb: 300.0 } }
        // Strip (default): song in the middle, controls on the right at mid height
        _ => TapeLay { s: 1.0, ox: 14.0, oy: 26.0, x0: 262.0, xr: w - 214.0, ty: 22.0, mid: 88.0, amp: 20.0, py: 126.0, bcx: w - 112.0, cyb: h / 2.0 },
    }
}

/// "1:14" (or "61:05" past the hour).
fn mmss(s: u32) -> String { format!("{}:{:02}", s / 60, s % 60) }

/// Smoked plastic cassette (shows the wallpaper darkened and rim-bent) with a clear window onto two reels
/// that pass tape by real progress and spin only while playing; song, wave, progress and controls beside it.
pub struct TapeW { ang: [f32; 2], spin: f32, phase: [f32; 6], lv: [f32; audioviz::BANDS], wave: [f32; WN], alive: f32, playing: bool, moving: bool, body: Lens, win: Lens }

impl Default for TapeW {
    fn default() -> Self { TapeW { ang: [0.0, 1.1], spin: 0.0, phase: [0.0; 6], lv: [0.0; audioviz::BANDS], wave: [0.0; WN], alive: 0.0, playing: false, moving: false, body: Lens::default(), win: Lens::default() } }
}

impl TapeW {
    /// A reel: wound tape (near black, with a diagonal sheen like real tape), the white hub with six
    /// inner teeth that spin, and the spindle hole.
    fn reel(ui: &Ui, base: &Matrix3x2, cx: f32, cy: f32, r: f32, ang: f32) {
        let rt = ui.rt;
        let st = round_stroke(rt);
        place(ui, base, cx, cy, r, r);
        let tape = rad(ui, 0.0, 0.0, &[(0.0, rgba(0.09, 0.075, 0.07, 1.0)), (0.85, rgba(0.15, 0.12, 0.11, 1.0)), (1.0, rgba(0.24, 0.20, 0.18, 1.0))]);
        let sheen = lin(ui, -0.8, -0.8, 0.8, 0.8, &[(0.0, wh(0.13)), (0.42, wh(0.0)), (0.58, wh(0.0)), (1.0, wh(0.07))]);
        unsafe {
            rt.FillEllipse(&ellipse(0.0, 0.0, 1.0), &tape);
            rt.FillEllipse(&ellipse(0.0, 0.0, 1.0), &sheen);
        }
        reset(ui, base);
        let hub = ui.brush(rgba(0.90, 0.90, 0.92, 1.0));
        unsafe {
            rt.FillEllipse(&ellipse(cx, cy, HUB - 1.0), &hub);
            rt.FillEllipse(&ellipse(cx, cy, HUB - 4.5), &ui.brush(rgba(0.10, 0.10, 0.11, 1.0)));
        }
        for i in 0..6 {
            let a = ang + i as f32 / 6.0 * TAU;
            let (s, c) = a.sin_cos();
            unsafe { rt.DrawLine(v2(cx + c * (HUB - 5.0), cy + s * (HUB - 5.0)), v2(cx + c * (HUB - 7.2), cy + s * (HUB - 7.2)), &hub, 1.6, st.as_ref()); }
        }
    }
}

impl Widget for TapeW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let (w, h) = desk::Sz::dims(desk::sz(Kind::Music));
        let dt = dt.min(0.1);
        let m = MEDIA.lock().unwrap().clone();
        let playing = m.as_ref().is_some_and(|m| m.playing);
        self.playing = playing;
        let secs = m.as_ref().and_then(|m| media_secs(m.playing));
        let prog = secs.map(|(p, e)| (p / e.max(1.0)).clamp(0.0, 1.0)).unwrap_or(0.0);
        let mut moving = approach(&mut self.spin, if playing { 1.0 } else { 0.0 }, dt, 0.4);
        let (rl, rr) = reel_radii(prog);
        // Tape runs at constant speed: the smaller reel spins faster
        if !reduced() {
            let v = 26.0 * self.spin;
            self.ang[0] = (self.ang[0] + v / rl * dt) % TAU;
            self.ang[1] = (self.ang[1] + v / rr * dt) % TAU;
        }
        // Spectrum (only used while playing)
        let src = if playing { levels_now() } else { [0.0; audioviz::BANDS] };
        let k = 1.0 - (-dt / 0.06).exp();
        let mut energy = 0.0;
        for i in 0..audioviz::BANDS { self.lv[i] += (src[i] - self.lv[i]) * k; energy += self.lv[i]; }
        self.alive += ((if energy / audioviz::BANDS as f32 > 0.02 { 1.0 } else { 0.0 }) - self.alive) * (1.0 - (-dt / 0.3).exp());
        moving |= self.alive > 0.01 && self.alive < 0.99;

        let rt = ui.rt;
        let base = cur_xf(ui);
        let st = round_stroke(rt);

        // Smoked translucent cassette: the body is glass showing the darkened wallpaper, rim-bent; reels
        // are visible through the clear window
        let kc = ez(t, 0.0, 0.6);
        // The cassette is drawn at its base size (226 × 118) and scaled whole; glass pieces use widget
        // coordinates so the refraction map matches the real size
        let l = desk::lay(Kind::Music);
        let cl = tape_lay(l);
        let (s, ox, oy) = (cl.s, cl.ox, cl.oy);
        let mm = Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: ox, M32: oy };
        let on_tape = |u: &Ui, b: &Matrix3x2| unsafe { u.rt.SetTransform(&mulm(&mm, b)); };
        let wr = |x0: f32, y0: f32, x1: f32, y1: f32| (ox + x0 * s, oy + y0 * s, ox + x1 * s, oy + y1 * s);
        let (bx0, by0, bx1, by1) = (0.0, 0.0, TAPE_W, TAPE_H);
        popup::push_alpha(rt, kc);
        let (hx0, hy0, hx1, hy1) = wr(bx0, by0, bx1, by1);
        ui.hit(rect(hx0, hy0, hx1, hy1), 4);
        let hk = ui.heat(4);
        self.body.set(&[Piece::slab(hx0, hy0, hx1, hy1, 12.0 * s, 14.0 * s, 0.9)]);
        self.body.shade(ui, &base, 0, 1.0);
        if self.body.update(ui, w, h, 0, |_| {}) { self.body.fill(ui, 0); }
        on_tape(ui, &base);
        unsafe {
            // Smoked: darkens the background without hiding it
            rt.FillRoundedRectangle(&rrect(rect(bx0, by0, bx1, by1), 12.0), &ui.brush(rgba(0.04 + 0.02 * hk, 0.04 + 0.02 * hk, 0.05 + 0.02 * hk, 0.66)));
            let sheen = lin(ui, 0.0, by0, 0.0, by1, &[(0.0, wh(0.07)), (0.5, wh(0.0)), (1.0, wh(0.02))]);
            rt.FillRoundedRectangle(&rrect(rect(bx0, by0, bx1, by1), 12.0), &sheen);
        }
        reset(ui, &base);
        self.body.rim(ui, 0, 0.8);
        on_tape(ui, &base);
        for (sx, sy) in [(bx0 + 8.0, by0 + 8.0), (bx1 - 8.0, by0 + 8.0), (bx0 + 8.0, by1 - 8.0), (bx1 - 8.0, by1 - 8.0)] {
            dot(rt, sx, sy, 2.0, &ui.brush(wh(0.14)));
        }
        // Label: a light strip with side "A"
        unsafe { rt.FillRoundedRectangle(&rrect(rect(bx0 + 18.0, by0 + 10.0, bx1 - 18.0, by0 + 28.0), 4.0), &ui.brush(wh(0.08))); }
        ui.text(&ui.f.small, "A", bx0 + 25.0, by0 + 10.0, 18.0, &ui.brush(wh(0.55)));
        ui.text_r(&ui.f.small, "C60", bx1 - 25.0, by0 + 10.0, 18.0, &ui.brush(wh(0.30)));
        // Tape running from the reels down to the bottom guides
        let (wx0, wy0, wx1, wy1) = (bx0 + 26.0, by0 + 36.0, bx1 - 26.0, by0 + 100.0);
        let rcy = (wy0 + wy1) / 2.0;
        let (c1, c2) = (bx0 + 70.0, bx1 - 70.0);
        let (g1, g2, gy) = (wx0 + 8.0, wx1 - 8.0, wy1 + 8.0);
        let tape_path = |u: &Ui| {
            let tape = u.brush(rgba(0.36, 0.30, 0.26, 0.9));
            let st = round_stroke(u.rt);
            unsafe {
                u.rt.DrawLine(v2(c1 - rl * 0.75, rcy + rl * 0.66), v2(g1, gy), &tape, 1.2, st.as_ref());
                u.rt.DrawLine(v2(g1, gy), v2(g2, gy), &tape, 1.2, st.as_ref());
                u.rt.DrawLine(v2(g2, gy), v2(c2 + rr * 0.75, rcy + rr * 0.66), &tape, 1.2, st.as_ref());
            }
        };
        tape_path(ui);
        reset(ui, &base);
        // Clear plastic window: wallpaper, reels and tape behind, slightly bent at its edges
        let (a0, a1) = (self.ang[0], self.ang[1]);
        let reels = |u: &Ui| {
            let b0 = mulm(&mm, &cur_xf(u));
            unsafe { u.rt.SetTransform(&b0); }
            tape_path(u);
            Self::reel(u, &b0, c1, rcy, rl, a0);
            Self::reel(u, &b0, c2, rcy, rr, a1);
        };
        let (vx0, vy0, vx1, vy1) = wr(wx0, wy0, wx1, wy1);
        self.win.set(&[Piece::slab(vx0, vy0, vx1, vy1, 10.0 * s, 8.0 * s, 0.8)]);
        let key = ((a0 * 512.0) as u64) << 40 ^ ((a1 * 512.0) as u64) << 20 ^ ((rl * 64.0) as u64);
        if self.win.update(ui, w, h, key, reels) {
            self.win.fill(ui, 0);
        } else {
            let bm = mulm(&mm, &base);
            on_tape(ui, &base);
            Self::reel(ui, &bm, c1, rcy, rl, a0);
            Self::reel(ui, &bm, c2, rcy, rr, a1);
            reset(ui, &base);
        }
        on_tape(ui, &base);
        unsafe {
            rt.FillRoundedRectangle(&rrect(rect(wx0, wy0, wx1, wy1), 10.0), &ui.brush(rgba(0.0, 0.0, 0.0, 0.16)));
            rt.FillRoundedRectangle(&rrect(rect(wx0, wy0, wx1, wy1), 10.0), &lin(ui, 0.0, wy0, 0.0, wy1, &[(0.0, wh(0.08)), (0.45, wh(0.0)), (1.0, wh(0.0))]));
        }
        reset(ui, &base);
        self.win.rim(ui, 0, 0.9);
        on_tape(ui, &base);
        for gx in [g1, g2] { dot(rt, gx, gy, 2.2, &ui.brush(wh(0.35))); }
        let hx = (bx0 + bx1) / 2.0;
        unsafe { rt.FillRoundedRectangle(&rrect(rect(hx - 16.0, gy - 1.0, hx + 16.0, gy + 6.0), 2.5), &ui.brush(wh(0.16))); }
        reset(ui, &base);
        crate::popup::pop_layer(&rt);

        // The song (right of or below the cassette)
        let (x0, xr) = (cl.x0, cl.xr);
        let (title, artist) = match &m { Some(m) => (m.title.clone(), m.artist.clone()), None => (i18n::t("Nada sonando").to_string(), i18n::t("Pon algo de música").to_string()) };
        ui.text(&d.title, &fit(ui, &d.title, &title, xr - x0), x0, cl.ty, 22.0, &ui.white);
        ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &artist, xr - x0), x0, cl.ty + 22.0, 18.0, &ui.dim);

        // Wave: a thin line, sum of sines with bands as amplitudes
        let groups = [band_mean(&self.lv, 0, 4), band_mean(&self.lv, 4, 9), band_mean(&self.lv, 9, 15), band_mean(&self.lv, 15, 22), band_mean(&self.lv, 22, 29), band_mean(&self.lv, 29, 36)];
        const FREQ: [f32; 6] = [1.0, 2.0, 3.5, 5.0, 8.0, 13.0];
        const SPEED: [f32; 6] = [1.3, 2.1, 3.4, 4.6, 6.1, 8.3];
        if !reduced() { for i in 0..6 { self.phase[i] = (self.phase[i] + dt * SPEED[i]) % TAU; } }
        let kw = 1.0 - (-dt / 0.05).exp();
        for x in 0..WN {
            let u = x as f32 / (WN - 1) as f32;
            let mut v = 0.0;
            for i in 0..6 { v += groups[i] * (TAU * FREQ[i] * u + self.phase[i] + i as f32).sin() / (1.0 + i as f32 * 0.35); }
            // Fades softly towards the edges
            let edge = (u * (1.0 - u) * 4.0).min(1.0).sqrt();
            let target = (v * 0.55).clamp(-1.0, 1.0) * edge;
            self.wave[x] += (target - self.wave[x]) * kw;
        }
        let (mid, amp) = (cl.mid, cl.amp);
        let sw = (xr - x0) / (WN - 1) as f32;
        let ks = ez(t, 0.15, 0.6);
        let line = ui.wa(q(0.9 * ks, 20.0));
        unsafe { rt.FillRectangle(&rect(x0, mid, xr, mid + 1.0 / ui.s.max(0.5)), &ui.wa(q(0.10 * ks, 50.0))); }
        for x in 1..WN {
            let (xa, xb) = (x0 + (x - 1) as f32 * sw, x0 + x as f32 * sw);
            unsafe { rt.DrawLine(v2(xa, mid - self.wave[x - 1] * amp), v2(xb, mid - self.wave[x] * amp), &line, 1.4, st.as_ref()); }
        }

        // Progress (tip is a tiny accent dot) and times
        let py = cl.py;
        bar(ui, x0, py, xr - x0, 3.0, prog);
        if secs.is_some() { dot(rt, x0 + (xr - x0) * prog, py + 1.5, 2.6, &ui.brush(acc(1.0))); }
        if let Some((p, e)) = secs {
            ui.text(&ui.f.small, &mmss(p as u32), x0, py + 6.0, 16.0, &ui.faint);
            ui.text_r(&ui.f.small, &mmss(e as u32), xr, py + 6.0, 16.0, &ui.faint);
        }
        // Controls
        let cyb = cl.cyb;
        let ccx = cl.bcx;
        for (i, (g, id)) in [("\u{E892}", 1u32), (if playing { "\u{E769}" } else { "\u{E768}" }, 2), ("\u{E893}", 3)].into_iter().enumerate() {
            let bx = ccx + (i as f32 - 1.0) * 56.0;
            let hk = ui.heat(id);
            let pr = 1.0 - 0.12 * desk::press(id);
            scale_about(ui, &base, bx, cyb, pr);
            if hk > 0.01 || id == 2 { unsafe { rt.FillEllipse(&ellipse(bx, cyb, 17.0), &ui.wa(if id == 2 { 0.10 + 0.08 * hk } else { 0.08 * hk })); } }
            ui.glyph(&d.glyph_m, g, bx - 14.0, cyb - 14.0, 28.0, 28.0, &ui.white);
            reset(ui, &base);
            ui.hit(rect(bx - 18.0, cyb - 18.0, bx + 18.0, cyb + 18.0), id);
        }
        self.moving = moving;
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        if right { return None; }
        match id? {
            1 => Some(Box::new(|| crate::media(crate::Cmd::Prev))),
            2 | 4 => Some(Box::new(|| crate::media(crate::Cmd::Toggle))),
            3 => Some(Box::new(|| crate::media(crate::Cmd::Next))),
            _ => None,
        }
    }
    fn tick(&mut self) -> bool {
        if self.playing && deskdata::VISIBLE.load(Ordering::Relaxed) { audioviz::want(); }
        true
    }
    // Paints continuously only while playing (or reels slowing); idle, once a second
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.playing || self.moving || self.alive > 0.01 }
    fn frame_ms(&self) -> u32 { 33 }
}

/// Like the classic (icon, name and "free of" outside the glass), but each drive's usage is a white bar
/// inside a glass tube that bends the bar and wallpaper at its edges.
#[derive(Default)]
pub struct DriveDotsW { fills: Vec<f32>, moving: bool, lens: Lens, /// Recycle bin, largest items and free-up space (as in the classic)
    store: deskw::StorageW }

impl Widget for DriveDotsW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Storage);
        let (w, h) = (l.w, l.h);
        let narrow = l.sz == Sz::Tall;
        let st = deskdata::STORE.lock().unwrap().clone();
        let n = st.as_ref().map(|s| s.drives.len()).unwrap_or(0);
        // Tall has no room for "n drives" next to the title
        let right = if narrow { String::new() } else { match n { 0 => String::new(), 1 => i18n::t("1 unidad").into(), n => i18n::tf("{} unidades", &[&n]) } };
        deskw::header(ui, d, i18n::t("Almacenamiento"), &right, w);
        let Some(st) = st else { return };
        let base = cur_xf(ui);
        let pad = 20.0;
        let tr = 9.0;
        // Rows that fit (Column reserves the footer for the total) and row height; in Tall, "free of" goes
        // on its own line under the name
        let rh0 = if narrow { 70.0 } else { 54.0 };
        let (mut rh, foot) = (rh0, if l.sz == Sz::Column { 44.0 } else { 0.0 });
        // Column with few drives: roomier rows (bin and extras go below; otherwise a gap was left at the
        // bottom)
        if l.sz == Sz::Column { rh = ((h - 56.0 - foot - 6.0 - 214.0) / n.max(1) as f32).clamp(54.0, 84.0); }
        let fit_n = (((h - 56.0 - foot - 6.0) / rh).floor() as usize).max(1);
        let shown = st.drives.len().min(fit_n).min(10);
        self.fills.resize(shown, 0.0);
        self.moving = false;
        let mut pieces = Vec::new();
        let mut rows = Vec::new();
        for (i, dr) in st.drives.iter().take(shown).enumerate() {
            let y = 56.0 + i as f32 * rh;
            let used = dr.total.saturating_sub(dr.free);
            let frac = used as f32 / dr.total.max(1) as f32;
            let letter = dr.root.trim_end_matches('\\');
            let name = if dr.label.is_empty() { i18n::tf("Disco ({})", &[&letter]) } else { format!("{} ({letter})", dr.label) };
            let id = 40 + i as u32;
            let hk = ui.heat(id);
            // (standard row; spare space goes between rows)
            let card = rect(pad - 8.0, y - 4.0, w - pad + 8.0, y + rh0 - 8.0);
            ui.card_k(card, hk);
            ui.glyph(&ui.f.icon_l, "\u{EDA2}", pad + 3.0 * hk, y, 20.0, 20.0, &ui.wa(0.72 + 0.25 * hk));
            let free = i18n::tf("{} libres de {}", &[&deskdata::fmt_bytes(dr.free), &deskdata::fmt_bytes(dr.total)]);
            if narrow {
                ui.text(&ui.f.name, &fit(ui, &ui.f.name, &name, w - 2.0 * pad - 30.0), pad + 28.0 + 4.0 * hk, y, 20.0, &ui.white);
                ui.text(&ui.f.small, &fit(ui, &ui.f.small, &free, w - 2.0 * pad), pad, y + 22.0, 16.0, &ui.dim);
            } else {
                let fw = ui.p.width(&ui.f.sub, &free);
                ui.text(&ui.f.name, &fit(ui, &ui.f.name, &name, w - 2.0 * pad - fw - 40.0), pad + 28.0 + 4.0 * hk, y, 20.0, &ui.white);
                ui.text_r(&ui.f.sub, &free, w - pad, y, 20.0, &ui.dim);
            }
            // Fills in cascade on appear; then follows the data smoothly
            let k = ez(t, 0.15 + i as f32 * 0.12, 0.9);
            if t < 1.1 { self.fills[i] = frac * k; } else { self.moving |= approach(&mut self.fills[i], frac, dt, 0.4); }
            // The tube, below the text (never on top)
            let cy = y + rh0 - 21.0;
            pieces.push(Piece::slab(pad, cy - tr, w - pad, cy + tr, tr, tr, 0.85));
            rows.push((cy, self.fills[i], frac >= 0.9));
            ui.hit(card, id);
        }
        // With room below the tubes (Tall, Large, Column with few drives), the classic extras: recycle bin
        // and, if it fits, largest items and free-up space
        let y_end = 56.0 + shown as f32 * rh;
        let bottom = h - foot - if foot > 0.0 { 8.0 } else { 0.0 };
        if bottom - y_end >= if narrow { 110.0 } else { 70.0 } {
            let by = y_end + 10.0;
            ui.sep(by - 8.0);
            self.store.bin(ui, d, &st, pad, w - pad, by, !narrow);
            if narrow {
                if by + 60.0 + 30.0 <= bottom { self.store.bin_buttons(ui, &st, pad, w - pad, bottom - 34.0); }
            } else {
                let fy = self.store.biggest(ui, &st, t, pad, w - pad, by + 62.0, bottom);
                self.store.free_up(ui, &st, pad, w - pad, fy, bottom - 4.0);
            }
        }
        // Column: total of all drives at the bottom
        if foot > 0.0 && !st.drives.is_empty() {
            let (free, total) = st.drives.iter().fold((0u64, 0u64), |a, d| (a.0 + d.free, a.1 + d.total));
            ui.sep(h - foot - 2.0);
            ui.text(&ui.f.small, &i18n::t("TOTAL").to_string(), pad, h - foot + 12.0, 18.0, &ui.faint);
            ui.text_r(&ui.f.sub, &i18n::tf("{} libres de {}", &[&deskdata::fmt_bytes(free), &deskdata::fmt_bytes(total)]), w - pad, h - foot + 12.0, 18.0, &ui.dim);
        }
        if pieces.is_empty() { return; }
        self.lens.set(&pieces);
        let draw_fill = |u: &Ui| {
            for &(cy, f, full) in &rows {
                let (x0, x1) = (pad + 3.0, w - pad - 3.0);
                let xe = x0 + ((x1 - x0) * f.clamp(0.0, 1.0)).max(if f > 0.0 { 7.0 } else { 0.0 });
                if xe > x0 { unsafe { u.rt.FillRoundedRectangle(&rrect(rect(x0, cy - 2.0, xe, cy + 2.0), 2.0), &u.wa(0.85)); } }
                // Nearly full: a tiny accent line at the tip
                if full && xe > x0 + 4.0 { unsafe { u.rt.FillRectangle(&rect(xe - 3.0, cy - 2.5, xe - 1.5, cy + 2.5), &u.brush(acc(1.0))); } }
            }
        };
        // Only re-refract when the fill changes
        let key = rows.iter().fold(0u64, |k, r| k.rotate_left(13) ^ (r.1 * 4000.0) as u64 ^ r.2 as u64);
        let glass = self.lens.update(ui, w, h, key, &draw_fill);
        for i in 0..rows.len() {
            self.lens.shade(ui, &base, i, 0.8);
            if glass { self.lens.fill(ui, i); } else { draw_fill(ui); }
            let (x0, y0, x1, y1) = pieces[i].bounds();
            unsafe { ui.rt.FillRoundedRectangle(&rrect(rect(x0, y0, x1, y1), tr), &ui.brush(wh(q(lerp(0.05, 0.14, ui.ink), 50.0)))); }
            self.lens.rim(ui, i, 1.0);
        }
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        // Right click is the widget menu (design, size, sort…), not its action
        if right { return None; }
        match id? {
            i @ 40..=49 => {
                let root = deskdata::STORE.lock().unwrap().as_ref().and_then(|s| s.drives.get((i - 40) as usize).map(|d| d.root.clone()))?;
                Some(Box::new(move || sys::open(&root)))
            }
            // Recycle bin and free-up space: as in the classic
            10..=12 => self.store.click(id, right, _pt),
            _ => None,
        }
    }
    fn animating(&self, t: f32) -> bool { t < 1.4 || self.moving }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fibonacci_sphere() {
        let p = fib_sphere(ORB_N);
        assert_eq!(p.len(), ORB_N);
        // All on the sphere and spread out (centre of mass near the centre)
        for v in &p { assert!(((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() - 1.0).abs() < 1e-4); }
        let c: [f32; 3] = p.iter().fold([0.0; 3], |a, v| [a[0] + v[0], a[1] + v[1], a[2] + v[2]]);
        for k in c { assert!((k / ORB_N as f32).abs() < 0.03); }
        // Rotation doesn't change the distance to the centre
        let r = rotate([0.3, 0.4, 0.866], 1.2, -0.36);
        assert!(((r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt() - 1.0).abs() < 1e-3);
    }

    #[test]
    fn glass_refraction() {
        // Nothing where the bevel starts, a lot at the rim; grows outward
        assert_eq!(bend(0.0), 0.0);
        assert!(bend(1.0) < -1.0);
        for i in 1..20 { assert!(bend(i as f32 / 20.0) < bend((i - 1) as f32 / 20.0)); }
        // Orb (bevel = radius): no offset outside; inside it points to the centre
        let o = Piece::disc(100.0, 100.0, 40.0, 40.0, 0.55);
        assert!(o.disp(150.0, 100.0).is_none());
        let (dx, dy) = o.disp(130.0, 100.0).unwrap();
        assert!(dx < 0.0 && dy.abs() < 1e-4);
        // Watch crystal (short bevel): the centre, where the time is, stays intact
        let c = Piece::disc(0.0, 0.0, 80.0, 27.0, 0.6);
        assert_eq!(c.disp(30.0, 20.0), Some((0.0, 0.0)));
        assert!(c.disp(75.0, 0.0).unwrap().0 < -1.0);
        // Tile: flat inside, bends inward near each edge, nothing outside
        let b = Piece::slab(0.0, 0.0, 46.0, 46.0, 7.0, 10.0, 0.9);
        assert_eq!(b.disp(23.0, 23.0), Some((0.0, 0.0)));
        let (dx, dy) = b.disp(44.0, 23.0).unwrap();
        assert!(dx < 0.0 && dy.abs() < 1e-4);
        let (dx, dy) = b.disp(23.0, 1.0).unwrap();
        assert!(dy > 0.0 && dx.abs() < 1e-4);
        assert!(b.disp(47.0, 23.0).is_none());
        // Rounded corner: outside the rounding isn't glass
        assert!(b.disp(0.5, 0.5).is_none());
        // Thin column (bevel = half width): only horizontal offset along the straight part
        let col = Piece::slab(0.0, 0.0, 11.0, 150.0, 5.5, 5.5, 1.0);
        let (dx, dy) = col.disp(9.0, 75.0).unwrap();
        assert!(dx < 0.0 && dy.abs() < 1e-4);
        // Map: 0.5 is still and saturates at the extremes
        assert_eq!(map_byte(0.0, 1.5, 100.0), 128);
        assert_eq!(map_byte(1000.0, 1.5, 100.0), 255);
        assert_eq!(map_byte(-1000.0, 1.5, 100.0), 0);
        assert!((Piece::disc(0.0, 0.0, 10.0, 10.0, 1.0).max_disp() - 12.5).abs() < 1e-4);
    }

    #[test]
    fn watch_and_times() {
        assert_eq!(sec_frac(0), 0.0);
        assert!((sec_frac(30) - 0.5).abs() < 1e-6);
        assert!(sec_frac(59) < 1.0);
        assert!(sec_frac(61) < 1.0);
        assert_eq!(mmss(74), "1:14");
        assert_eq!(mmss(3665), "61:05");
    }

    #[test]
    fn cassette_reels() {
        // At start all tape on the left; at the end on the right; area is conserved
        let (l, r) = reel_radii(0.0);
        assert!((l - PACK).abs() < 1e-4 && (r - HUB).abs() < 1e-4);
        let (l, r) = reel_radii(1.0);
        assert!((l - HUB).abs() < 1e-4 && (r - PACK).abs() < 1e-4);
        for p in [0.1, 0.37, 0.5, 0.9] {
            let (l, r) = reel_radii(p);
            assert!((l * l + r * r - (PACK * PACK + HUB * HUB)).abs() < 1e-2);
        }
        assert_eq!(reel_radii(-3.0), reel_radii(0.0));
    }

    #[test]
    fn peaks_and_columns() {
        // Peak rises with the level, holds briefly, then falls without going below the level
        let (mut p, mut h) = (0.0, 0.0);
        peak_step(&mut p, &mut h, 0.8, 0.016);
        assert_eq!(p, 0.8);
        peak_step(&mut p, &mut h, 0.2, 0.2);
        assert_eq!(p, 0.8);
        for _ in 0..200 { peak_step(&mut p, &mut h, 0.2, 0.05); }
        assert!((p - 0.2).abs() < 1e-6);
        // Columns: the ends are the first and last band
        let mut l = [0.0f32; audioviz::BANDS];
        for (i, v) in l.iter_mut().enumerate() { *v = i as f32 / (audioviz::BANDS - 1) as f32; }
        assert!(col_level(&l, 0, DCOLS).abs() < 1e-6);
        assert!((col_level(&l, DCOLS - 1, DCOLS) - 1.0).abs() < 1e-6);
        for c in 1..DCOLS { assert!(col_level(&l, c, DCOLS) >= col_level(&l, c - 1, DCOLS)); }
        assert!((band_mean(&l, 0, audioviz::BANDS) - 0.5).abs() < 1e-5);
        assert_eq!(band_mean(&l, 5, 5), 0.0);
    }

    #[test]
    fn gradient_fingerprint() {
        // Same colours and geometry: same fingerprint; any change, a different one
        let s = [(0.0, rgba(1.0, 1.0, 1.0, 0.5)), (1.0, rgba(1.0, 1.0, 1.0, 0.0))];
        assert_eq!(gkey(1, &s, [0.0, 0.0, 0.0, 1.0]), gkey(1, &s, [0.0, 0.0, 0.0, 1.0]));
        assert_ne!(gkey(1, &s, [0.0, 0.0, 0.0, 1.0]), gkey(2, &s, [0.0, 0.0, 0.0, 1.0]));
        assert_ne!(gkey(1, &s, [0.0, 0.0, 0.0, 1.0]), gkey(1, &s, [0.0, 0.0, 0.0, 2.0]));
        let s2 = [(0.0, rgba(1.0, 1.0, 1.0, 0.6)), (1.0, rgba(1.0, 1.0, 1.0, 0.0))];
        assert_ne!(gkey(1, &s, [0.0; 4]), gkey(1, &s2, [0.0; 4]));
        assert_eq!(q(0.53, 10.0), 0.5);
    }

    #[test]
    fn machine_texts() {
        assert_eq!(short_cpu("AMD Ryzen 7 5800H with Radeon Graphics"), "AMD Ryzen 7 5800H");
        assert_eq!(short_cpu("Intel(R) Core(TM) i7-9750H CPU @ 2.60GHz"), "Intel Core i7-9750H");
        assert_eq!(short_cpu("AMD Ryzen 9 5900X 12-Core Processor"), "AMD Ryzen 9 5900X");
        assert_eq!(short_cpu("AMD Ryzen AI 7 350 w/ Radeon 860M"), "AMD Ryzen AI 7 350");
        assert_eq!(title_case("DESKTOP-ANA"), "Desktop-Ana");
        assert_eq!(uptime_big(3 * 3600 + 25 * 60 + 9), "3:25");
        assert_eq!(uptime_big(2 * 86400 + 3 * 3600), "2d 3h");
        assert_eq!(uptime_words(90), "1 min");
        assert_eq!(uptime_words(2 * 86400 + 3 * 3600 + 4 * 60), "2 d 3 h 4 min");
    }
}
