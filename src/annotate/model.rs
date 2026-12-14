//! Window-free logic of the annotated screenshot: selection, annotations and undo, arrow geometry, BGRA
//! pixelation, toolbar placement and pinned image scaling. All in physical pixels.

/// Point in pixels (fractional: strokes are smoothed).
pub type P = (f32, f32);

/// Integer pixel rect, `r` and `b` exclusive.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct R { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

impl R {
    pub const fn new(l: i32, t: i32, r: i32, b: i32) -> R { R { l, t, r, b } }
    pub fn w(&self) -> i32 { (self.r - self.l).max(0) }
    pub fn h(&self) -> i32 { (self.b - self.t).max(0) }
    pub fn is_empty(&self) -> bool { self.w() == 0 || self.h() == 0 }
    pub fn contains(&self, p: P) -> bool { p.0 >= self.l as f32 && p.0 < self.r as f32 && p.1 >= self.t as f32 && p.1 < self.b as f32 }
    /// Rect covered by a drag from `a` to `b` (any direction).
    pub fn from_points(a: P, b: P) -> R {
        R { l: a.0.min(b.0).floor() as i32, t: a.1.min(b.1).floor() as i32, r: a.0.max(b.0).ceil() as i32, b: a.1.max(b.1).ceil() as i32 }
    }
    /// Intersection (empty if they do not overlap).
    pub fn inside(&self, o: R) -> R {
        let (l, t) = (self.l.max(o.l), self.t.max(o.t));
        R { l, t, r: self.r.min(o.r).max(l), b: self.b.min(o.b).max(t) }
    }
}

/// Toolbar tools, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool { Arrow, Rect, Text, Pixelate, Marker }
pub const TOOLS: [Tool; 5] = [Tool::Arrow, Tool::Rect, Tool::Text, Tool::Pixelate, Tool::Marker];

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    /// Tail to tip.
    Arrow(P, P),
    /// Two opposite corners.
    Rect(P, P),
    /// Top-left corner of the text.
    Text(P, String),
    /// Area to pixelate (applied to the image, not drawn on top).
    Pixelate(R),
    /// Freehand marker.
    Stroke(Vec<P>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Annotation {
    pub shape: Shape,
    /// 0xRRGGBB
    pub color: u32,
    /// Stroke width in physical pixels (text height is `stroke_width * TEXT_RATIO`).
    pub stroke_width: f32,
}

/// Text height relative to stroke width.
pub const TEXT_RATIO: f32 = 6.5;

impl Annotation {
    /// Worth keeping? (a click without dragging should not leave a one-pixel arrow)
    pub fn worth_keeping(&self) -> bool {
        let far = |a: P, b: P, d: f32| (a.0 - b.0).hypot(a.1 - b.1) >= d;
        match &self.shape {
            Shape::Arrow(a, b) => far(*a, *b, 6.0),
            Shape::Rect(a, b) => (a.0 - b.0).abs() >= 3.0 && (a.1 - b.1).abs() >= 3.0,
            Shape::Text(_, t) => !t.trim().is_empty(),
            Shape::Pixelate(r) => r.w() >= 2 && r.h() >= 2,
            Shape::Stroke(v) => v.len() >= 2,
        }
    }
}

/// The screenshot's annotations, in order; undo removes the last one.
#[derive(Clone, Default, Debug)]
pub struct Canvas { pub items: Vec<Annotation> }

impl Canvas {
    /// Adds the annotation if useful. `true` if it was added.
    pub fn push(&mut self, a: Annotation) -> bool {
        if !a.worth_keeping() { return false; }
        self.items.push(a);
        true
    }
    pub fn undo(&mut self) -> Option<Annotation> { self.items.pop() }
    /// Pixelated areas, in order (applied to the image before drawing the rest).
    pub fn pixelated(&self) -> impl Iterator<Item = R> + '_ {
        self.items.iter().filter_map(|a| if let Shape::Pixelate(r) = a.shape { Some(r) } else { None })
    }
}

// Arrow
/// Arrow tip and where its shaft ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ArrowHead {
    /// Shaft end (at the tip base, so the line does not poke through the point).
    pub end: P,
    /// Point, left wing and right wing.
    pub tri: [P; 3],
}

/// Geometry of the arrow from `a` to `b` with that width. `None` if too short to see.
pub fn arrow_head(a: P, b: P, width: f32) -> Option<ArrowHead> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 2.0 { return None; }
    let (ux, uy) = (dx / len, dy / len);
    // Tip scales with width, but never more than half the arrow
    let tip_len = (width * 4.5).max(10.0).min(len * 0.5);
    let half_w = tip_len * 0.62;
    let base = (b.0 - ux * tip_len, b.1 - uy * tip_len);
    let (nx, ny) = (-uy, ux);
    Some(ArrowHead {
        end: (base.0 + ux * tip_len * 0.25, base.1 + uy * tip_len * 0.25),
        tri: [b, (base.0 + nx * half_w, base.1 + ny * half_w), (base.0 - nx * half_w, base.1 - ny * half_w)],
    })
}

// BGRA buffers
/// Pixelates area `r` (clipped to the image) of a `w`x`h` BGRA buffer: each `block`x`block` cell takes the
/// average of its pixels. Cells start at the area's corner.
pub fn pixelate(px: &mut [u8], w: usize, h: usize, r: R, block: usize) {
    let r = r.inside(R::new(0, 0, w as i32, h as i32));
    if r.is_empty() || px.len() < w * h * 4 { return; }
    let block = block.max(1);
    let mut y0 = r.t as usize;
    while y0 < r.b as usize {
        let y1 = (y0 + block).min(r.b as usize);
        let mut x0 = r.l as usize;
        while x0 < r.r as usize {
            let x1 = (x0 + block).min(r.r as usize);
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact(4) {
                    for c in 0..4 { sum[c] += p[c] as u64; }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            let avg = sum.map(|s| ((s + n / 2) / n) as u8);
            for y in y0..y1 {
                for p in px[(y * w + x0) * 4..(y * w + x1) * 4].chunks_exact_mut(4) { p.copy_from_slice(&avg); }
            }
            x0 = x1;
        }
        y0 = y1;
    }
}

/// Copies area `r` (clipped to the image) out of a `w`x`h` BGRA buffer.
pub fn crop_px(px: &[u8], w: usize, h: usize, r: R) -> Vec<u8> {
    let r = r.inside(R::new(0, 0, w as i32, h as i32));
    let mut out = Vec::with_capacity(r.w() as usize * r.h() as usize * 4);
    for y in r.t as usize..r.b as usize {
        out.extend_from_slice(&px[(y * w + r.l as usize) * 4..(y * w + r.r as usize) * 4]);
    }
    out
}

/// Pixelation block side at a given display scale.
pub fn block(s: f32) -> usize { (10.0 * s).round().max(6.0) as usize }

// Placement
/// "1280 × 720"
pub fn dimensions(r: R) -> String { format!("{} × {}", r.w(), r.h()) }

/// Toolbar corner (`bw`x`bh`) for selection `sel` on monitor `mon`: centered below; if it does not fit, above;
/// otherwise inside at the bottom. Always within the monitor.
pub fn toolbar_place(sel: R, bw: i32, bh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = (sel.l + sel.w() / 2 - bw / 2).min(mon.r - gap - bw).max(mon.l + gap);
    let y = if sel.b + gap + bh <= mon.b - gap { sel.b + gap }
        else if sel.t - gap - bh >= mon.t + gap { sel.t - gap - bh }
        else { (sel.b - gap - bh).min(mon.b - gap - bh) };
    (x, y.max(mon.t + gap))
}

/// Size label corner (`lw`x`lh`): above the selection on the left; if it does not fit, inside at the top left.
pub fn size_label_place(sel: R, lw: i32, lh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = sel.l.min(mon.r - lw).max(mon.l);
    let y = if sel.t - gap - lh >= mon.t { sel.t - gap - lh } else { sel.t + gap };
    (x, y)
}

// Toolbar
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button { Tool(Tool), Color(usize), Undo, CopyImage, Save, Pin, Close }

/// Toolbar buttons with their box (left, top, right, bottom) relative to the toolbar, and its size.
pub fn toolbar(s: f32, colors: usize) -> (Vec<(Button, [f32; 4])>, f32, f32) {
    let (pad, side, gap, sep, swatch) = (6.0 * s, 32.0 * s, 2.0 * s, 13.0 * s, 24.0 * s);
    let mut v = Vec::new();
    let mut x = pad;
    let mut push_btn = |b: Button, w: f32, x: &mut f32| { v.push((b, [*x, pad, *x + w, pad + side])); *x += w + gap; };
    for h in TOOLS { push_btn(Button::Tool(h), side, &mut x); }
    x += sep;
    for i in 0..colors { push_btn(Button::Color(i), swatch, &mut x); }
    x += sep;
    push_btn(Button::Undo, side, &mut x);
    x += sep;
    for b in [Button::CopyImage, Button::Save, Button::Pin, Button::Close] { push_btn(b, side, &mut x); }
    (v, (x - gap + pad).round(), (side + 2.0 * pad).round())
}

/// Button under the point (relative to the toolbar).
pub fn button_at(buttons: &[(Button, [f32; 4])], p: P) -> Option<Button> {
    buttons.iter().find(|(_, r)| p.0 >= r[0] && p.0 < r[2] && p.1 >= r[1] && p.1 < r[3]).map(|(b, _)| *b)
}

/// Colors: the accent first, then red, yellow, white and black. If the accent is already reddish, red is
/// swapped for green (to avoid two near-identical swatches).
pub fn palette(accent: u32) -> [u32; 5] {
    const RED: u32 = 0xFF3B30;
    let d = |a: u32, b: u32| (0..3).map(|i| (((a >> (i * 8)) & 0xFF) as i32 - ((b >> (i * 8)) & 0xFF) as i32).abs()).sum::<i32>();
    let second = if d(accent, RED) < 120 { 0x34C759 } else { RED };
    [accent & 0xFF_FFFF, second, 0xFFCC00, 0xFFFFFF, 0x1C1C1E]
}

// Pinned image
/// Max side of the pinned image when zooming in (pixels).
pub const MAX_SIDE: f32 = 8192.0;

/// Scale after `notches` wheel notches (positive zooms in) for a `w`x`h` image: 10 % per notch, between 10 %
/// and 8x, and never more than `MAX_SIDE` per side.
pub fn wheel_scale(s: f32, notches: f32, w: u32, h: u32) -> f32 {
    let max_scale = (MAX_SIDE / w.max(h).max(1) as f32).min(8.0);
    (s * 1.1f32.powf(notches)).clamp(0.1, max_scale.max(0.1))
}

/// New window corner so the point under the cursor stays put when scaling from `s0` to `s1`.
pub fn anchor(pos: (i32, i32), cursor: (i32, i32), s0: f32, s1: f32) -> (i32, i32) {
    let k = s1 / s0;
    let f = |p: i32, c: i32| (c as f32 - (c - p) as f32 * k).round() as i32;
    (f(pos.0, cursor.0), f(pos.1, cursor.1))
}

// The editor (window-free)
/// Keys the editor handles (Windows virtual-key codes).
pub mod vk {
    pub const ESC: u16 = 0x1B;
    pub const ENTER: u16 = 0x0D;
    pub const BACKSPACE: u16 = 0x08;
    pub const C: u16 = 0x43;
    pub const S: u16 = 0x53;
    pub const Z: u16 = 0x5A;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase { Select, Edit }

/// What the editor asks for when it finishes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action { Close, CopyImage, Save, Pin }

/// Overlay state: pick the area and annotate it. Coordinates of the frozen image.
#[derive(Clone, Debug)]
pub struct Editor {
    pub w: i32,
    pub h: i32,
    /// Monitors (in image coordinates); the first is the fallback.
    pub monitors: Vec<R>,
    /// UI scale (DPI / 96).
    pub s: f32,
    pub phase: Phase,
    pub sel: R,
    /// Selection drag in progress (start point).
    pub drag_start: Option<P>,
    pub tool: Tool,
    pub color: usize,
    pub palette: [u32; 5],
    pub canvas: Canvas,
    /// Annotation being drawn.
    pub current: Option<Annotation>,
    /// Text being typed (corner and content).
    pub texto: Option<(P, String)>,
    pub hover: Option<Button>,
    pub mouse: P,
    /// Where the current annotation started.
    pub anchor: P,
}

impl Editor {
    pub fn new(w: i32, h: i32, monitors: Vec<R>, s: f32, palette: [u32; 5]) -> Editor {
        let monitors = if monitors.is_empty() { vec![R::new(0, 0, w, h)] } else { monitors };
        Editor {
            w, h, monitors: monitors, s, phase: Phase::Select, sel: R::default(), drag_start: None, tool: Tool::Arrow, color: 0, palette: palette,
            canvas: Canvas::default(), current: None, texto: None, hover: None, mouse: (0.0, 0.0), anchor: (0.0, 0.0),
        }
    }

    pub fn monitor_of(&self, p: P) -> R { *self.monitors.iter().find(|m| m.contains(p)).unwrap_or(&self.monitors[0]) }
    pub fn stroke_width(&self) -> f32 { (3.0 * self.s).max(2.0) }
    pub fn ink(&self) -> u32 { self.palette[self.color.min(self.palette.len() - 1)] }

    /// Toolbar buttons in image coordinates, and the toolbar box.
    pub fn toolbar(&self) -> (Vec<(Button, [f32; 4])>, [f32; 4]) {
        let (b, bw, bh) = toolbar(self.s, self.palette.len());
        let c = (self.sel.l as f32 + self.sel.w() as f32 / 2.0, self.sel.t as f32 + self.sel.h() as f32 / 2.0);
        let (x, y) = toolbar_place(self.sel, bw as i32, bh as i32, self.monitor_of(c), (8.0 * self.s).round() as i32);
        let (x, y) = (x as f32, y as f32);
        (b.into_iter().map(|(k, r)| (k, [r[0] + x, r[1] + y, r[2] + x, r[3] + y])).collect(), [x, y, x + bw, y + bh])
    }

    fn toolbar_hit(&self, p: P) -> Option<Option<Button>> {
        if self.phase != Phase::Edit { return None; }
        let (b, bbox) = self.toolbar();
        (p.0 >= bbox[0] && p.0 < bbox[2] && p.1 >= bbox[1] && p.1 < bbox[3]).then(|| button_at(&b, p))
    }

    /// Is the mouse over the toolbar? (for the cursor)
    pub fn over_toolbar(&self, p: P) -> bool { self.toolbar_hit(p).is_some() }

    fn commit_text(&mut self) {
        if let Some((p, t)) = self.texto.take() {
            let a = Annotation { shape: Shape::Text(p, t), color: self.ink(), stroke_width: self.stroke_width() };
            self.canvas.push(a);
        }
    }

    fn clamp_to_sel(&self, p: P) -> P {
        (p.0.clamp(self.sel.l as f32, self.sel.r as f32 - 1.0), p.1.clamp(self.sel.t as f32, self.sel.b as f32 - 1.0))
    }

    pub fn mouse_down(&mut self, p: P) -> Option<Action> {
        self.mouse = p;
        if self.phase == Phase::Select { self.drag_start = Some(p); self.sel = R::default(); return None; }
        if let Some(b) = self.toolbar_hit(p) {
            match b? {
                Button::Tool(h) => { self.commit_text(); self.tool = h; }
                Button::Color(i) => self.color = i,
                Button::Undo => self.undo(),
                Button::CopyImage => { self.commit_text(); return Some(Action::CopyImage); }
                Button::Save => { self.commit_text(); return Some(Action::Save); }
                Button::Pin => { self.commit_text(); return Some(Action::Pin); }
                Button::Close => return Some(Action::Close),
            }
            return None;
        }
        let had_text = self.texto.is_some();
        self.commit_text();
        if !self.sel.contains(p) {
            // Outside the area with nothing drawn: pick again
            if self.canvas.items.is_empty() && !had_text { self.phase = Phase::Select; self.drag_start = Some(p); self.sel = R::default(); }
            return None;
        }
        let shape = match self.tool {
            Tool::Text => { self.texto = Some((p, String::new())); return None; }
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Rect => Shape::Rect(p, p),
            Tool::Pixelate => Shape::Pixelate(R::from_points(p, p)),
            Tool::Marker => Shape::Stroke(vec![p]),
        };
        self.anchor = p;
        self.current = Some(Annotation { shape: shape, color: self.ink(), stroke_width: self.stroke_width() });
        None
    }

    /// Mouse moved. `true` if a repaint is needed.
    pub fn mouse_move(&mut self, p: P) -> bool {
        self.mouse = p;
        let hover = self.toolbar_hit(p).flatten();
        let mut changed = hover != self.hover;
        self.hover = hover;
        if self.phase == Phase::Select {
            if let Some(a) = self.drag_start {
                self.sel = R::from_points(a, p).inside(R::new(0, 0, self.w, self.h));
                changed = true;
            }
            // No drag: the hint follows the mouse's monitor
            return changed || self.drag_start.is_none();
        }
        let q = self.clamp_to_sel(p);
        if let Some(a) = &mut self.current {
            match &mut a.shape {
                Shape::Arrow(_, b) | Shape::Rect(_, b) => *b = q,
                // Use the unclamped pointer clipped to the area so it reaches the last pixel
                // (`q` stops at `sel.r - 1` and would leave a 1 px strip uncovered)
                Shape::Pixelate(r) => *r = R::from_points(self.anchor, p).inside(self.sel),
                Shape::Stroke(v) => if v.last().is_none_or(|u| (u.0 - q.0).hypot(u.1 - q.1) >= 1.5) { v.push(q) },
                Shape::Text(..) => {}
            }
            changed = true;
        }
        changed
    }

    pub fn mouse_up(&mut self, p: P) {
        self.mouse = p;
        if self.phase == Phase::Select {
            if self.drag_start.take().is_some() {
                // A click without dragging: the whole monitor
                if self.sel.w() < 6 || self.sel.h() < 6 { self.sel = self.monitor_of(p).inside(R::new(0, 0, self.w, self.h)); }
                self.phase = Phase::Edit;
            }
            return;
        }
        if let Some(a) = self.current.take() { self.canvas.push(a); }
    }

    pub fn undo(&mut self) {
        if self.texto.take().is_some() { return; }
        self.canvas.undo();
    }

    /// Key pressed (`ctrl`: with Control).
    pub fn on_key(&mut self, k: u16, ctrl: bool) -> Option<Action> {
        match (k, ctrl) {
            (vk::ESC, _) => {
                if self.texto.take().is_some() || self.current.take().is_some() { return None; }
                return Some(Action::Close);
            }
            (vk::BACKSPACE, false) => if let Some((_, t)) = &mut self.texto { t.pop(); },
            (vk::ENTER, false) => {
                if self.texto.is_some() { self.commit_text(); } else if self.phase == Phase::Edit { return Some(Action::CopyImage); }
            }
            (vk::Z, true) => self.undo(),
            (vk::C, true) if self.phase == Phase::Edit => { self.commit_text(); return Some(Action::CopyImage); }
            (vk::S, true) if self.phase == Phase::Edit => { self.commit_text(); return Some(Action::Save); }
            _ => {}
        }
        None
    }

    /// Typed character (only counts while typing a text).
    pub fn on_char(&mut self, c: char) -> bool {
        match &mut self.texto {
            Some((_, t)) if !c.is_control() && t.chars().count() < 200 => { t.push(c); true }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(f: Shape) -> Annotation { Annotation { shape: f, color: 0xFF0000, stroke_width: 3.0 } }

    #[test]
    fn drag_works_in_any_direction() {
        assert_eq!(R::from_points((10.0, 20.0), (50.5, 80.0)), R::new(10, 20, 51, 80));
        assert_eq!(R::from_points((50.0, 80.0), (10.0, 20.0)), R::new(10, 20, 50, 80));
        assert_eq!(R::new(10, 20, 50, 80).w(), 40);
        assert!(R::from_points((5.0, 5.0), (5.0, 9.0)).is_empty());
        assert_eq!(R::new(-10, -10, 30, 30).inside(R::new(0, 0, 20, 20)), R::new(0, 0, 20, 20));
        assert!(R::new(0, 0, 5, 5).inside(R::new(10, 10, 20, 20)).is_empty());
    }

    #[test]
    fn undo_removes_last_and_useless_is_rejected() {
        let mut l = Canvas::default();
        assert!(l.push(a(Shape::Arrow((0.0, 0.0), (40.0, 30.0)))));
        assert!(l.push(a(Shape::Pixelate(R::new(0, 0, 20, 20)))));
        assert!(l.push(a(Shape::Text((5.0, 5.0), "Hola".into()))));
        // A click without drag, blank text or a one-point stroke do not count
        assert!(!l.push(a(Shape::Arrow((3.0, 3.0), (4.0, 4.0)))));
        assert!(!l.push(a(Shape::Text((5.0, 5.0), "  ".into()))));
        assert!(!l.push(a(Shape::Stroke(vec![(1.0, 1.0)]))));
        assert!(!l.push(a(Shape::Rect((0.0, 0.0), (50.0, 1.0)))));
        assert_eq!(l.items.len(), 3);
        assert_eq!(l.pixelated().collect::<Vec<_>>(), vec![R::new(0, 0, 20, 20)]);
        assert!(matches!(l.undo().map(|a| a.shape), Some(Shape::Text(..))));
        assert!(matches!(l.undo().map(|a| a.shape), Some(Shape::Pixelate(..))));
        assert_eq!(l.pixelated().count(), 0);
        assert!(l.undo().is_some());
        assert!(l.undo().is_none());
    }

    #[test]
    fn tip_is_placed_and_symmetric() {
        let p = arrow_head((0.0, 0.0), (100.0, 0.0), 4.0).unwrap();
        assert_eq!(p.tri[0], (100.0, 0.0));
        let tip_len = 18.0;
        // Wings equidistant from the axis, on each side, `tip_len` from the point
        assert!((p.tri[1].0 - (100.0 - tip_len)).abs() < 1e-4 && (p.tri[2].0 - (100.0 - tip_len)).abs() < 1e-4);
        assert!((p.tri[1].1 + p.tri[2].1).abs() < 1e-4 && p.tri[1].1.abs() > 5.0);
        // The shaft ends inside the tip, before the point
        assert!(p.end.0 > 100.0 - tip_len && p.end.0 < 100.0);
        // Diagonal: the point is still the target and the wings are equidistant from it
        let q = arrow_head((10.0, 10.0), (70.0, 90.0), 3.0).unwrap();
        let d = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
        assert_eq!(q.tri[0], (70.0, 90.0));
        assert!((d(q.tri[0], q.tri[1]) - d(q.tri[0], q.tri[2])).abs() < 1e-3);
    }

    #[test]
    fn short_arrow_tip_is_capped() {
        assert!(arrow_head((0.0, 0.0), (1.0, 1.0), 3.0).is_none());
        // Tip at most half the arrow
        let p = arrow_head((0.0, 0.0), (12.0, 0.0), 10.0).unwrap();
        assert!((p.tri[1].0 - 6.0).abs() < 1e-4);
    }

    /// Test image: each pixel B = x, G = y, R = 7, A = 255.
    fn img(w: usize, h: usize) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h { for x in 0..w { v.extend_from_slice(&[x as u8, y as u8, 7, 255]); } }
        v
    }

    #[test]
    fn pixelate_averages_blocks_and_leaves_outside_alone() {
        let (w, h) = (10, 8);
        let mut px = img(w, h);
        let before = px.clone();
        pixelate(&mut px, w, h, R::new(2, 2, 6, 6), 2);
        let at = |px: &[u8], x: usize, y: usize| px[(y * w + x) * 4..][..4].to_vec();
        // Block (2..4, 2..4): average x = 2.5 and y = 2.5 -> 3 (rounded)
        for (x, y) in [(2, 2), (3, 2), (2, 3), (3, 3)] { assert_eq!(at(&px, x, y), vec![3, 3, 7, 255]); }
        // Block (4..6, 4..6)
        assert_eq!(at(&px, 5, 5), vec![5, 5, 7, 255]);
        // Outside the area, unchanged
        for (x, y) in [(1, 2), (6, 2), (2, 1), (2, 6), (9, 7), (0, 0)] { assert_eq!(at(&px, x, y), at(&before, x, y)); }
    }

    #[test]
    fn pixelate_at_edge_clips_and_makes_partial_blocks() {
        let (w, h) = (5, 5);
        let mut px = img(w, h);
        pixelate(&mut px, w, h, R::new(3, 3, 50, 50), 4);
        // Area 3..5 x 3..5 (one partial 2x2 block): average 3.5 -> 4
        assert_eq!(&px[(4 * w + 4) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(3 * w + 3) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(2 * w + 2) * 4..][..4], &[2, 2, 7, 255]);
        // Area outside the image or short buffer: no effect
        let copy = px.clone();
        pixelate(&mut px, w, h, R::new(20, 20, 30, 30), 4);
        pixelate(&mut px[..8], w, h, R::new(0, 0, 5, 5), 4);
        assert_eq!(px, copy);
    }

    #[test]
    fn crop_copies_the_area() {
        let (w, h) = (6, 4);
        let px = img(w, h);
        let c = crop_px(&px, w, h, R::new(2, 1, 4, 3));
        assert_eq!(c.len(), 2 * 2 * 4);
        assert_eq!(&c[..4], &[2, 1, 7, 255]);
        assert_eq!(&c[12..16], &[3, 2, 7, 255]);
        assert_eq!(crop_px(&px, w, h, R::new(5, 3, 99, 99)).len(), 4);
    }

    const MON: R = R::new(0, 0, 1920, 1080);

    #[test]
    fn toolbar_goes_below_above_or_inside() {
        // Below, centered
        assert_eq!(toolbar_place(R::new(500, 200, 900, 500), 400, 44, MON, 10), (500, 510));
        // At the bottom edge: above
        assert_eq!(toolbar_place(R::new(500, 600, 900, 1075), 400, 44, MON, 10), (500, 546));
        // Full screen: inside, at the bottom
        assert_eq!(toolbar_place(MON, 400, 44, MON, 10), (760, 1026));
        // Against the left or right edge: stays inside
        assert_eq!(toolbar_place(R::new(0, 100, 40, 140), 400, 44, MON, 10).0, 10);
        assert_eq!(toolbar_place(R::new(1900, 100, 1920, 140), 400, 44, MON, 10).0, 1510);
        // Monitor on the left, with negative coordinates
        let m2 = R::new(-1280, 0, 0, 1024);
        let (x, y) = toolbar_place(R::new(-1280, 0, 0, 1024), 400, 44, m2, 10);
        assert!(x >= m2.l && x + 400 <= m2.r && y >= m2.t && y + 44 <= m2.b);
    }

    #[test]
    fn size_label_above_or_inside() {
        assert_eq!(dimensions(R::new(10, 10, 1290, 730)), "1280 × 720");
        assert_eq!(size_label_place(R::new(100, 100, 300, 300), 80, 24, MON, 6), (100, 70));
        assert_eq!(size_label_place(R::new(100, 10, 300, 300), 80, 24, MON, 6), (100, 16));
        assert_eq!(size_label_place(R::new(1900, 100, 1920, 300), 80, 24, MON, 6).0, 1840);
    }

    #[test]
    fn toolbar_has_all_buttons_without_overlap() {
        for s in [1.0, 1.5, 2.0] {
            let (b, w, h) = toolbar(s, 5);
            assert_eq!(b.len(), 5 + 5 + 1 + 4);
            for (i, (_, r)) in b.iter().enumerate() {
                assert!(r[0] >= 0.0 && r[2] <= w && r[1] >= 0.0 && r[3] <= h);
                if let Some((_, n)) = b.get(i + 1) { assert!(n[0] >= r[2], "se solapan"); }
            }
            let (_, r) = b[0];
            assert_eq!(button_at(&b, ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)), Some(Button::Tool(Tool::Arrow)));
            let (_, r) = b[b.len() - 1];
            assert_eq!(button_at(&b, (r[0] + 1.0, r[1] + 1.0)), Some(Button::Close));
            assert_eq!(button_at(&b, (1.0, 1.0)), None);
        }
    }

    #[test]
    fn palette_with_accent_without_duplicate_red() {
        let p = palette(0x3B82F5);
        assert_eq!(p[0], 0x3B82F5);
        assert_eq!(p[1], 0xFF3B30);
        // Glassbar red accent: the second becomes green
        assert_eq!(palette(0xEF4444)[1], 0x34C759);
        assert_eq!(palette(0xFF3B30)[0], 0xFF3B30);
    }

    #[test]
    fn wheel_scale_is_clamped() {
        assert!((wheel_scale(1.0, 1.0, 800, 600) - 1.1).abs() < 1e-5);
        assert!((wheel_scale(1.0, -1.0, 800, 600) - 1.0 / 1.1).abs() < 1e-5);
        assert_eq!(wheel_scale(0.1, -5.0, 800, 600), 0.1);
        assert_eq!(wheel_scale(7.9, 5.0, 800, 600), 8.0);
        // Large image: never more than MAX_SIDE per side
        assert!((wheel_scale(2.0, 3.0, 4096, 2160) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn scaling_keeps_point_under_cursor() {
        // Window at (100, 100), cursor at (300, 200): when doubling, what was under the cursor stays there
        assert_eq!(anchor((100, 100), (300, 200), 1.0, 2.0), (-100, 0));
        assert_eq!(anchor((100, 100), (100, 100), 1.0, 3.0), (100, 100));
        assert_eq!(anchor((-100, 0), (300, 200), 2.0, 1.0), (100, 100));
    }

    fn editor() -> Editor { Editor::new(1920, 1080, vec![MON], 1.0, palette(0x3B82F5)) }

    /// Drag from `a` to `b` (down, move, up).
    fn drag(e: &mut Editor, a: P, b: P) -> Option<Action> {
        let r = e.mouse_down(a);
        e.mouse_move(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        e.mouse_move(b);
        e.mouse_up(b);
        r
    }

    fn press(e: &mut Editor, b: Button) -> Option<Action> {
        let (bs, _) = e.toolbar();
        let r = bs.iter().find(|(k, _)| *k == b).unwrap().1;
        let p = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        e.mouse_move(p);
        let x = e.mouse_down(p);
        e.mouse_up(p);
        x
    }

    #[test]
    fn pick_area_by_drag_or_click() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (500.0, 400.0));
        assert_eq!((e.phase, e.sel), (Phase::Edit, R::new(100, 100, 500, 400)));
        // A click: the whole monitor
        let mut e = editor();
        drag(&mut e, (300.0, 300.0), (301.0, 301.0));
        assert_eq!(e.sel, MON);
        // The drag stays within the image
        let mut e = editor();
        drag(&mut e, (1800.0, 1000.0), (2500.0, 1500.0));
        assert_eq!(e.sel, R::new(1800, 1000, 1920, 1080));
        // Esc before picking closes
        assert_eq!(editor().on_key(vk::ESC, false), Some(Action::Close));
    }

    #[test]
    fn draw_undo_and_finish() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (900.0, 700.0));
        // Arrow (default tool) leaving the area: clamped to the edge
        drag(&mut e, (200.0, 200.0), (1500.0, 300.0));
        assert_eq!(e.canvas.items.len(), 1);
        assert!(matches!(e.canvas.items[0].shape, Shape::Arrow(_, (x, _)) if x == 899.0));
        assert_eq!(e.canvas.items[0].color, 0x3B82F5);
        // Pixelate with another color, bottom to top
        press(&mut e, Button::Tool(Tool::Pixelate));
        press(&mut e, Button::Color(1));
        drag(&mut e, (400.0, 400.0), (300.0, 350.0));
        assert_eq!(e.canvas.pixelated().collect::<Vec<_>>(), vec![R::new(300, 350, 400, 400)]);
        // Marker
        press(&mut e, Button::Tool(Tool::Marker));
        drag(&mut e, (150.0, 600.0), (250.0, 650.0));
        assert!(matches!(&e.canvas.items[2].shape, Shape::Stroke(v) if v.len() == 3));
        assert_eq!(e.canvas.items[2].color, 0xFF3B30);
        // Ctrl+Z and the button both undo
        e.on_key(vk::Z, true);
        press(&mut e, Button::Undo);
        assert_eq!(e.canvas.items.len(), 1);
        // Copy, save and pin finish; so does Esc
        assert_eq!(e.on_key(vk::C, true), Some(Action::CopyImage));
        assert_eq!(e.on_key(vk::S, true), Some(Action::Save));
        assert_eq!(press(&mut e, Button::Pin), Some(Action::Pin));
        assert_eq!(e.on_key(vk::ESC, false), Some(Action::Close));
    }

    #[test]
    fn pixelate_past_edge_covers_last_row_and_column() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (400.0, 300.0));
        press(&mut e, Button::Tool(Tool::Pixelate));
        // Down-right, leaving the area
        drag(&mut e, (350.0, 250.0), (900.0, 800.0));
        // Up-left, also leaving it
        drag(&mut e, (150.0, 150.0), (-50.0, -50.0));
        assert_eq!(e.canvas.pixelated().collect::<Vec<_>>(), vec![R::new(350, 250, 400, 300), R::new(100, 100, 150, 150)]);
        // Rasterized: right and bottom edges are exclusive, so the area's last pixel (399, 299) is covered
        // and the outside one (400, 300) is not
        let (w, h) = (420usize, 320usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { px[(y * w + x) * 4] = ((x * 7 + y * 13) % 256) as u8; } }
        let before = px.clone();
        for r in e.canvas.pixelated() { pixelate(&mut px, w, h, r, 10); }
        let b = |px: &[u8], x: usize, y: usize| px[(y * w + x) * 4];
        // Each 10x10 block of the area (350..400, 250..300) is uniform, including the one at the edge
        for (x, y) in [(399, 299), (399, 290), (390, 299)] { assert_eq!(b(&px, x, y), b(&px, 390, 290), "({x}, {y}) sin tapar"); }
        // (the block was not uniform before: the last pixel did change group)
        assert_ne!(b(&before, 399, 299), b(&before, 390, 290));
        // Outside the area, untouched
        for (x, y) in [(400, 299), (399, 300), (400, 300)] { assert_eq!(b(&px, x, y), b(&before, x, y)); }
    }

    #[test]
    fn type_text() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (900.0, 700.0));
        press(&mut e, Button::Tool(Tool::Text));
        e.mouse_down((300.0, 300.0));
        e.mouse_up((300.0, 300.0));
        for c in "Holaa".chars() { e.on_char(c); }
        // Ctrl+Z also arrives as a control character: not typed
        assert!(!e.on_char('\u{1A}'));
        e.on_key(vk::BACKSPACE, false);
        // Esc with a half-typed text only discards it
        let mut e2 = e.clone();
        assert_eq!(e2.on_key(vk::ESC, false), None);
        assert!(e2.canvas.items.is_empty() && e2.texto.is_none());
        // Enter commits it; a click elsewhere starts another
        e.on_key(vk::ENTER, false);
        assert!(matches!(&e.canvas.items[0].shape, Shape::Text(p, t) if *p == (300.0, 300.0) && t == "Hola"));
        e.mouse_down((400.0, 500.0));
        e.on_char('x');
        // Copy commits the half-typed text
        assert_eq!(e.on_key(vk::C, true), Some(Action::CopyImage));
        assert_eq!(e.canvas.items.len(), 2);
        // With no text, Enter copies
        assert_eq!(e.on_key(vk::ENTER, false), Some(Action::CopyImage));
    }

    #[test]
    fn click_outside_repicks_only_without_drawings() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (400.0, 400.0));
        drag(&mut e, (600.0, 600.0), (900.0, 800.0));
        assert_eq!((e.phase, e.sel), (Phase::Edit, R::new(600, 600, 900, 800)));
        drag(&mut e, (650.0, 650.0), (700.0, 700.0));
        assert_eq!(e.canvas.items.len(), 1);
        // With something drawn, a click outside does not lose the work
        drag(&mut e, (100.0, 100.0), (200.0, 200.0));
        assert_eq!((e.phase, e.sel, e.canvas.items.len()), (Phase::Edit, R::new(600, 600, 900, 800), 1));
    }

    #[test]
    fn block_grows_with_scale() {
        assert_eq!(block(1.0), 10);
        assert_eq!(block(1.5), 15);
        assert_eq!(block(0.3), 6);
    }
}
