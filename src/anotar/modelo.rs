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
    pub fn vacio(&self) -> bool { self.w() == 0 || self.h() == 0 }
    pub fn contiene(&self, p: P) -> bool { p.0 >= self.l as f32 && p.0 < self.r as f32 && p.1 >= self.t as f32 && p.1 < self.b as f32 }
    /// Rect covered by a drag from `a` to `b` (any direction).
    pub fn desde(a: P, b: P) -> R {
        R { l: a.0.min(b.0).floor() as i32, t: a.1.min(b.1).floor() as i32, r: a.0.max(b.0).ceil() as i32, b: a.1.max(b.1).ceil() as i32 }
    }
    /// Intersection (empty if they do not overlap).
    pub fn dentro_de(&self, o: R) -> R {
        let (l, t) = (self.l.max(o.l), self.t.max(o.t));
        R { l, t, r: self.r.min(o.r).max(l), b: self.b.min(o.b).max(t) }
    }
}

/// Toolbar tools, in order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Herramienta { Flecha, Rect, Texto, Pixelar, Rotulador }
pub const HERRAMIENTAS: [Herramienta; 5] = [Herramienta::Flecha, Herramienta::Rect, Herramienta::Texto, Herramienta::Pixelar, Herramienta::Rotulador];

#[derive(Clone, PartialEq, Debug)]
pub enum Forma {
    /// Tail to tip.
    Flecha(P, P),
    /// Two opposite corners.
    Rect(P, P),
    /// Top-left corner of the text.
    Texto(P, String),
    /// Area to pixelate (applied to the image, not drawn on top).
    Pixelar(R),
    /// Freehand marker.
    Trazo(Vec<P>),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Anotacion {
    pub forma: Forma,
    /// 0xRRGGBB
    pub color: u32,
    /// Stroke width in physical pixels (text height is `grosor * TEXTO`).
    pub grosor: f32,
}

/// Text height relative to stroke width.
pub const TEXTO: f32 = 6.5;

impl Anotacion {
    /// Worth keeping? (a click without dragging should not leave a one-pixel arrow)
    pub fn util(&self) -> bool {
        let far = |a: P, b: P, d: f32| (a.0 - b.0).hypot(a.1 - b.1) >= d;
        match &self.forma {
            Forma::Flecha(a, b) => far(*a, *b, 6.0),
            Forma::Rect(a, b) => (a.0 - b.0).abs() >= 3.0 && (a.1 - b.1).abs() >= 3.0,
            Forma::Texto(_, t) => !t.trim().is_empty(),
            Forma::Pixelar(r) => r.w() >= 2 && r.h() >= 2,
            Forma::Trazo(v) => v.len() >= 2,
        }
    }
}

/// The screenshot's annotations, in order; undo removes the last one.
#[derive(Clone, Default, Debug)]
pub struct Lienzo { pub items: Vec<Anotacion> }

impl Lienzo {
    /// Adds the annotation if useful. `true` if it was added.
    pub fn poner(&mut self, a: Anotacion) -> bool {
        if !a.util() { return false; }
        self.items.push(a);
        true
    }
    pub fn deshacer(&mut self) -> Option<Anotacion> { self.items.pop() }
    /// Pixelated areas, in order (applied to the image before drawing the rest).
    pub fn pixelados(&self) -> impl Iterator<Item = R> + '_ {
        self.items.iter().filter_map(|a| if let Forma::Pixelar(r) = a.forma { Some(r) } else { None })
    }
}

// Arrow
/// Arrow tip and where its shaft ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Punta {
    /// Shaft end (at the tip base, so the line does not poke through the point).
    pub fin: P,
    /// Point, left wing and right wing.
    pub tri: [P; 3],
}

/// Geometry of the arrow from `a` to `b` with that width. `None` if too short to see.
pub fn punta(a: P, b: P, width: f32) -> Option<Punta> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy);
    if len < 2.0 { return None; }
    let (ux, uy) = (dx / len, dy / len);
    // Tip scales with width, but never more than half the arrow
    let tip_len = (width * 4.5).max(10.0).min(len * 0.5);
    let half_w = tip_len * 0.62;
    let base = (b.0 - ux * tip_len, b.1 - uy * tip_len);
    let (nx, ny) = (-uy, ux);
    Some(Punta {
        fin: (base.0 + ux * tip_len * 0.25, base.1 + uy * tip_len * 0.25),
        tri: [b, (base.0 + nx * half_w, base.1 + ny * half_w), (base.0 - nx * half_w, base.1 - ny * half_w)],
    })
}

// BGRA buffers
/// Pixelates area `r` (clipped to the image) of a `w`x`h` BGRA buffer: each `block`x`block` cell takes the
/// average of its pixels. Cells start at the area's corner.
pub fn pixelar(px: &mut [u8], w: usize, h: usize, r: R, block: usize) {
    let r = r.dentro_de(R::new(0, 0, w as i32, h as i32));
    if r.vacio() || px.len() < w * h * 4 { return; }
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
pub fn recortar(px: &[u8], w: usize, h: usize, r: R) -> Vec<u8> {
    let r = r.dentro_de(R::new(0, 0, w as i32, h as i32));
    let mut out = Vec::with_capacity(r.w() as usize * r.h() as usize * 4);
    for y in r.t as usize..r.b as usize {
        out.extend_from_slice(&px[(y * w + r.l as usize) * 4..(y * w + r.r as usize) * 4]);
    }
    out
}

/// Pixelation block side at a given display scale.
pub fn bloque(s: f32) -> usize { (10.0 * s).round().max(6.0) as usize }

// Placement
/// "1280 × 720"
pub fn medidas(r: R) -> String { format!("{} × {}", r.w(), r.h()) }

/// Toolbar corner (`bw`x`bh`) for selection `sel` on monitor `mon`: centered below; if it does not fit, above;
/// otherwise inside at the bottom. Always within the monitor.
pub fn sitio_barra(sel: R, bw: i32, bh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = (sel.l + sel.w() / 2 - bw / 2).min(mon.r - gap - bw).max(mon.l + gap);
    let y = if sel.b + gap + bh <= mon.b - gap { sel.b + gap }
        else if sel.t - gap - bh >= mon.t + gap { sel.t - gap - bh }
        else { (sel.b - gap - bh).min(mon.b - gap - bh) };
    (x, y.max(mon.t + gap))
}

/// Size label corner (`lw`x`lh`): above the selection on the left; if it does not fit, inside at the top left.
pub fn sitio_medidas(sel: R, lw: i32, lh: i32, mon: R, gap: i32) -> (i32, i32) {
    let x = sel.l.min(mon.r - lw).max(mon.l);
    let y = if sel.t - gap - lh >= mon.t { sel.t - gap - lh } else { sel.t + gap };
    (x, y)
}

// Toolbar
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Boton { Herr(Herramienta), Color(usize), Deshacer, Copiar, Guardar, Fijar, Cerrar }

/// Toolbar buttons with their box (left, top, right, bottom) relative to the toolbar, and its size.
pub fn barra(s: f32, colors: usize) -> (Vec<(Boton, [f32; 4])>, f32, f32) {
    let (pad, side, gap, sep, swatch) = (6.0 * s, 32.0 * s, 2.0 * s, 13.0 * s, 24.0 * s);
    let mut v = Vec::new();
    let mut x = pad;
    let mut push_btn = |b: Boton, w: f32, x: &mut f32| { v.push((b, [*x, pad, *x + w, pad + side])); *x += w + gap; };
    for h in HERRAMIENTAS { push_btn(Boton::Herr(h), side, &mut x); }
    x += sep;
    for i in 0..colors { push_btn(Boton::Color(i), swatch, &mut x); }
    x += sep;
    push_btn(Boton::Deshacer, side, &mut x);
    x += sep;
    for b in [Boton::Copiar, Boton::Guardar, Boton::Fijar, Boton::Cerrar] { push_btn(b, side, &mut x); }
    (v, (x - gap + pad).round(), (side + 2.0 * pad).round())
}

/// Button under the point (relative to the toolbar).
pub fn boton_en(buttons: &[(Boton, [f32; 4])], p: P) -> Option<Boton> {
    buttons.iter().find(|(_, r)| p.0 >= r[0] && p.0 < r[2] && p.1 >= r[1] && p.1 < r[3]).map(|(b, _)| *b)
}

/// Colors: the accent first, then red, yellow, white and black. If the accent is already reddish, red is
/// swapped for green (to avoid two near-identical swatches).
pub fn paleta(accent: u32) -> [u32; 5] {
    const RED: u32 = 0xFF3B30;
    let d = |a: u32, b: u32| (0..3).map(|i| (((a >> (i * 8)) & 0xFF) as i32 - ((b >> (i * 8)) & 0xFF) as i32).abs()).sum::<i32>();
    let second = if d(accent, RED) < 120 { 0x34C759 } else { RED };
    [accent & 0xFF_FFFF, second, 0xFFCC00, 0xFFFFFF, 0x1C1C1E]
}

// Pinned image
/// Max side of the pinned image when zooming in (pixels).
pub const LADO_MAX: f32 = 8192.0;

/// Scale after `notches` wheel notches (positive zooms in) for a `w`x`h` image: 10 % per notch, between 10 %
/// and 8x, and never more than `LADO_MAX` per side.
pub fn escala_rueda(s: f32, notches: f32, w: u32, h: u32) -> f32 {
    let max_scale = (LADO_MAX / w.max(h).max(1) as f32).min(8.0);
    (s * 1.1f32.powf(notches)).clamp(0.1, max_scale.max(0.1))
}

/// New window corner so the point under the cursor stays put when scaling from `s0` to `s1`.
pub fn ancla(pos: (i32, i32), cursor: (i32, i32), s0: f32, s1: f32) -> (i32, i32) {
    let k = s1 / s0;
    let f = |p: i32, c: i32| (c as f32 - (c - p) as f32 * k).round() as i32;
    (f(pos.0, cursor.0), f(pos.1, cursor.1))
}

// The editor (window-free)
/// Keys the editor handles (Windows virtual-key codes).
pub mod vk {
    pub const ESC: u16 = 0x1B;
    pub const INTRO: u16 = 0x0D;
    pub const RETROCESO: u16 = 0x08;
    pub const C: u16 = 0x43;
    pub const S: u16 = 0x53;
    pub const Z: u16 = 0x5A;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fase { Elegir, Editar }

/// What the editor asks for when it finishes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accion { Cerrar, Copiar, Guardar, Fijar }

/// Overlay state: pick the area and annotate it. Coordinates of the frozen image.
#[derive(Clone, Debug)]
pub struct Editor {
    pub w: i32,
    pub h: i32,
    /// Monitors (in image coordinates); the first is the fallback.
    pub monitores: Vec<R>,
    /// UI scale (DPI / 96).
    pub s: f32,
    pub fase: Fase,
    pub sel: R,
    /// Selection drag in progress (start point).
    pub inicio: Option<P>,
    pub herr: Herramienta,
    pub color: usize,
    pub paleta: [u32; 5],
    pub lienzo: Lienzo,
    /// Annotation being drawn.
    pub actual: Option<Anotacion>,
    /// Text being typed (corner and content).
    pub texto: Option<(P, String)>,
    pub hover: Option<Boton>,
    pub raton: P,
    /// Where the current annotation started.
    pub ancla: P,
}

impl Editor {
    pub fn new(w: i32, h: i32, monitors: Vec<R>, s: f32, palette: [u32; 5]) -> Editor {
        let monitors = if monitors.is_empty() { vec![R::new(0, 0, w, h)] } else { monitors };
        Editor {
            w, h, monitores: monitors, s, fase: Fase::Elegir, sel: R::default(), inicio: None, herr: Herramienta::Flecha, color: 0, paleta: palette,
            lienzo: Lienzo::default(), actual: None, texto: None, hover: None, raton: (0.0, 0.0), ancla: (0.0, 0.0),
        }
    }

    pub fn monitor_de(&self, p: P) -> R { *self.monitores.iter().find(|m| m.contiene(p)).unwrap_or(&self.monitores[0]) }
    pub fn grosor(&self) -> f32 { (3.0 * self.s).max(2.0) }
    pub fn tinta(&self) -> u32 { self.paleta[self.color.min(self.paleta.len() - 1)] }

    /// Toolbar buttons in image coordinates, and the toolbar box.
    pub fn barra(&self) -> (Vec<(Boton, [f32; 4])>, [f32; 4]) {
        let (b, bw, bh) = barra(self.s, self.paleta.len());
        let c = (self.sel.l as f32 + self.sel.w() as f32 / 2.0, self.sel.t as f32 + self.sel.h() as f32 / 2.0);
        let (x, y) = sitio_barra(self.sel, bw as i32, bh as i32, self.monitor_de(c), (8.0 * self.s).round() as i32);
        let (x, y) = (x as f32, y as f32);
        (b.into_iter().map(|(k, r)| (k, [r[0] + x, r[1] + y, r[2] + x, r[3] + y])).collect(), [x, y, x + bw, y + bh])
    }

    fn toolbar_hit(&self, p: P) -> Option<Option<Boton>> {
        if self.fase != Fase::Editar { return None; }
        let (b, bbox) = self.barra();
        (p.0 >= bbox[0] && p.0 < bbox[2] && p.1 >= bbox[1] && p.1 < bbox[3]).then(|| boton_en(&b, p))
    }

    /// Is the mouse over the toolbar? (for the cursor)
    pub fn sobre_barra(&self, p: P) -> bool { self.toolbar_hit(p).is_some() }

    fn commit_text(&mut self) {
        if let Some((p, t)) = self.texto.take() {
            let a = Anotacion { forma: Forma::Texto(p, t), color: self.tinta(), grosor: self.grosor() };
            self.lienzo.poner(a);
        }
    }

    fn clamp_to_sel(&self, p: P) -> P {
        (p.0.clamp(self.sel.l as f32, self.sel.r as f32 - 1.0), p.1.clamp(self.sel.t as f32, self.sel.b as f32 - 1.0))
    }

    pub fn abajo(&mut self, p: P) -> Option<Accion> {
        self.raton = p;
        if self.fase == Fase::Elegir { self.inicio = Some(p); self.sel = R::default(); return None; }
        if let Some(b) = self.toolbar_hit(p) {
            match b? {
                Boton::Herr(h) => { self.commit_text(); self.herr = h; }
                Boton::Color(i) => self.color = i,
                Boton::Deshacer => self.deshacer(),
                Boton::Copiar => { self.commit_text(); return Some(Accion::Copiar); }
                Boton::Guardar => { self.commit_text(); return Some(Accion::Guardar); }
                Boton::Fijar => { self.commit_text(); return Some(Accion::Fijar); }
                Boton::Cerrar => return Some(Accion::Cerrar),
            }
            return None;
        }
        let had_text = self.texto.is_some();
        self.commit_text();
        if !self.sel.contiene(p) {
            // Outside the area with nothing drawn: pick again
            if self.lienzo.items.is_empty() && !had_text { self.fase = Fase::Elegir; self.inicio = Some(p); self.sel = R::default(); }
            return None;
        }
        let shape = match self.herr {
            Herramienta::Texto => { self.texto = Some((p, String::new())); return None; }
            Herramienta::Flecha => Forma::Flecha(p, p),
            Herramienta::Rect => Forma::Rect(p, p),
            Herramienta::Pixelar => Forma::Pixelar(R::desde(p, p)),
            Herramienta::Rotulador => Forma::Trazo(vec![p]),
        };
        self.ancla = p;
        self.actual = Some(Anotacion { forma: shape, color: self.tinta(), grosor: self.grosor() });
        None
    }

    /// Mouse moved. `true` if a repaint is needed.
    pub fn mueve(&mut self, p: P) -> bool {
        self.raton = p;
        let hover = self.toolbar_hit(p).flatten();
        let mut changed = hover != self.hover;
        self.hover = hover;
        if self.fase == Fase::Elegir {
            if let Some(a) = self.inicio {
                self.sel = R::desde(a, p).dentro_de(R::new(0, 0, self.w, self.h));
                changed = true;
            }
            // No drag: the hint follows the mouse's monitor
            return changed || self.inicio.is_none();
        }
        let q = self.clamp_to_sel(p);
        if let Some(a) = &mut self.actual {
            match &mut a.forma {
                Forma::Flecha(_, b) | Forma::Rect(_, b) => *b = q,
                // Use the unclamped pointer clipped to the area so it reaches the last pixel
                // (`q` stops at `sel.r - 1` and would leave a 1 px strip uncovered)
                Forma::Pixelar(r) => *r = R::desde(self.ancla, p).dentro_de(self.sel),
                Forma::Trazo(v) => if v.last().is_none_or(|u| (u.0 - q.0).hypot(u.1 - q.1) >= 1.5) { v.push(q) },
                Forma::Texto(..) => {}
            }
            changed = true;
        }
        changed
    }

    pub fn arriba(&mut self, p: P) {
        self.raton = p;
        if self.fase == Fase::Elegir {
            if self.inicio.take().is_some() {
                // A click without dragging: the whole monitor
                if self.sel.w() < 6 || self.sel.h() < 6 { self.sel = self.monitor_de(p).dentro_de(R::new(0, 0, self.w, self.h)); }
                self.fase = Fase::Editar;
            }
            return;
        }
        if let Some(a) = self.actual.take() { self.lienzo.poner(a); }
    }

    pub fn deshacer(&mut self) {
        if self.texto.take().is_some() { return; }
        self.lienzo.deshacer();
    }

    /// Key pressed (`ctrl`: with Control).
    pub fn tecla(&mut self, k: u16, ctrl: bool) -> Option<Accion> {
        match (k, ctrl) {
            (vk::ESC, _) => {
                if self.texto.take().is_some() || self.actual.take().is_some() { return None; }
                return Some(Accion::Cerrar);
            }
            (vk::RETROCESO, false) => if let Some((_, t)) = &mut self.texto { t.pop(); },
            (vk::INTRO, false) => {
                if self.texto.is_some() { self.commit_text(); } else if self.fase == Fase::Editar { return Some(Accion::Copiar); }
            }
            (vk::Z, true) => self.deshacer(),
            (vk::C, true) if self.fase == Fase::Editar => { self.commit_text(); return Some(Accion::Copiar); }
            (vk::S, true) if self.fase == Fase::Editar => { self.commit_text(); return Some(Accion::Guardar); }
            _ => {}
        }
        None
    }

    /// Typed character (only counts while typing a text).
    pub fn caracter(&mut self, c: char) -> bool {
        match &mut self.texto {
            Some((_, t)) if !c.is_control() && t.chars().count() < 200 => { t.push(c); true }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(f: Forma) -> Anotacion { Anotacion { forma: f, color: 0xFF0000, grosor: 3.0 } }

    #[test]
    fn drag_works_in_any_direction() {
        assert_eq!(R::desde((10.0, 20.0), (50.5, 80.0)), R::new(10, 20, 51, 80));
        assert_eq!(R::desde((50.0, 80.0), (10.0, 20.0)), R::new(10, 20, 50, 80));
        assert_eq!(R::new(10, 20, 50, 80).w(), 40);
        assert!(R::desde((5.0, 5.0), (5.0, 9.0)).vacio());
        assert_eq!(R::new(-10, -10, 30, 30).dentro_de(R::new(0, 0, 20, 20)), R::new(0, 0, 20, 20));
        assert!(R::new(0, 0, 5, 5).dentro_de(R::new(10, 10, 20, 20)).vacio());
    }

    #[test]
    fn undo_removes_last_and_useless_is_rejected() {
        let mut l = Lienzo::default();
        assert!(l.poner(a(Forma::Flecha((0.0, 0.0), (40.0, 30.0)))));
        assert!(l.poner(a(Forma::Pixelar(R::new(0, 0, 20, 20)))));
        assert!(l.poner(a(Forma::Texto((5.0, 5.0), "Hola".into()))));
        // A click without drag, blank text or a one-point stroke do not count
        assert!(!l.poner(a(Forma::Flecha((3.0, 3.0), (4.0, 4.0)))));
        assert!(!l.poner(a(Forma::Texto((5.0, 5.0), "  ".into()))));
        assert!(!l.poner(a(Forma::Trazo(vec![(1.0, 1.0)]))));
        assert!(!l.poner(a(Forma::Rect((0.0, 0.0), (50.0, 1.0)))));
        assert_eq!(l.items.len(), 3);
        assert_eq!(l.pixelados().collect::<Vec<_>>(), vec![R::new(0, 0, 20, 20)]);
        assert!(matches!(l.deshacer().map(|a| a.forma), Some(Forma::Texto(..))));
        assert!(matches!(l.deshacer().map(|a| a.forma), Some(Forma::Pixelar(..))));
        assert_eq!(l.pixelados().count(), 0);
        assert!(l.deshacer().is_some());
        assert!(l.deshacer().is_none());
    }

    #[test]
    fn tip_is_placed_and_symmetric() {
        let p = punta((0.0, 0.0), (100.0, 0.0), 4.0).unwrap();
        assert_eq!(p.tri[0], (100.0, 0.0));
        let tip_len = 18.0;
        // Wings equidistant from the axis, on each side, `tip_len` from the point
        assert!((p.tri[1].0 - (100.0 - tip_len)).abs() < 1e-4 && (p.tri[2].0 - (100.0 - tip_len)).abs() < 1e-4);
        assert!((p.tri[1].1 + p.tri[2].1).abs() < 1e-4 && p.tri[1].1.abs() > 5.0);
        // The shaft ends inside the tip, before the point
        assert!(p.fin.0 > 100.0 - tip_len && p.fin.0 < 100.0);
        // Diagonal: the point is still the target and the wings are equidistant from it
        let q = punta((10.0, 10.0), (70.0, 90.0), 3.0).unwrap();
        let d = |a: P, b: P| (a.0 - b.0).hypot(a.1 - b.1);
        assert_eq!(q.tri[0], (70.0, 90.0));
        assert!((d(q.tri[0], q.tri[1]) - d(q.tri[0], q.tri[2])).abs() < 1e-3);
    }

    #[test]
    fn short_arrow_tip_is_capped() {
        assert!(punta((0.0, 0.0), (1.0, 1.0), 3.0).is_none());
        // Tip at most half the arrow
        let p = punta((0.0, 0.0), (12.0, 0.0), 10.0).unwrap();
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
        pixelar(&mut px, w, h, R::new(2, 2, 6, 6), 2);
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
        pixelar(&mut px, w, h, R::new(3, 3, 50, 50), 4);
        // Area 3..5 x 3..5 (one partial 2x2 block): average 3.5 -> 4
        assert_eq!(&px[(4 * w + 4) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(3 * w + 3) * 4..][..4], &[4, 4, 7, 255]);
        assert_eq!(&px[(2 * w + 2) * 4..][..4], &[2, 2, 7, 255]);
        // Area outside the image or short buffer: no effect
        let copy = px.clone();
        pixelar(&mut px, w, h, R::new(20, 20, 30, 30), 4);
        pixelar(&mut px[..8], w, h, R::new(0, 0, 5, 5), 4);
        assert_eq!(px, copy);
    }

    #[test]
    fn crop_copies_the_area() {
        let (w, h) = (6, 4);
        let px = img(w, h);
        let c = recortar(&px, w, h, R::new(2, 1, 4, 3));
        assert_eq!(c.len(), 2 * 2 * 4);
        assert_eq!(&c[..4], &[2, 1, 7, 255]);
        assert_eq!(&c[12..16], &[3, 2, 7, 255]);
        assert_eq!(recortar(&px, w, h, R::new(5, 3, 99, 99)).len(), 4);
    }

    const MON: R = R::new(0, 0, 1920, 1080);

    #[test]
    fn toolbar_goes_below_above_or_inside() {
        // Below, centered
        assert_eq!(sitio_barra(R::new(500, 200, 900, 500), 400, 44, MON, 10), (500, 510));
        // At the bottom edge: above
        assert_eq!(sitio_barra(R::new(500, 600, 900, 1075), 400, 44, MON, 10), (500, 546));
        // Full screen: inside, at the bottom
        assert_eq!(sitio_barra(MON, 400, 44, MON, 10), (760, 1026));
        // Against the left or right edge: stays inside
        assert_eq!(sitio_barra(R::new(0, 100, 40, 140), 400, 44, MON, 10).0, 10);
        assert_eq!(sitio_barra(R::new(1900, 100, 1920, 140), 400, 44, MON, 10).0, 1510);
        // Monitor on the left, with negative coordinates
        let m2 = R::new(-1280, 0, 0, 1024);
        let (x, y) = sitio_barra(R::new(-1280, 0, 0, 1024), 400, 44, m2, 10);
        assert!(x >= m2.l && x + 400 <= m2.r && y >= m2.t && y + 44 <= m2.b);
    }

    #[test]
    fn size_label_above_or_inside() {
        assert_eq!(medidas(R::new(10, 10, 1290, 730)), "1280 × 720");
        assert_eq!(sitio_medidas(R::new(100, 100, 300, 300), 80, 24, MON, 6), (100, 70));
        assert_eq!(sitio_medidas(R::new(100, 10, 300, 300), 80, 24, MON, 6), (100, 16));
        assert_eq!(sitio_medidas(R::new(1900, 100, 1920, 300), 80, 24, MON, 6).0, 1840);
    }

    #[test]
    fn toolbar_has_all_buttons_without_overlap() {
        for s in [1.0, 1.5, 2.0] {
            let (b, w, h) = barra(s, 5);
            assert_eq!(b.len(), 5 + 5 + 1 + 4);
            for (i, (_, r)) in b.iter().enumerate() {
                assert!(r[0] >= 0.0 && r[2] <= w && r[1] >= 0.0 && r[3] <= h);
                if let Some((_, n)) = b.get(i + 1) { assert!(n[0] >= r[2], "se solapan"); }
            }
            let (_, r) = b[0];
            assert_eq!(boton_en(&b, ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)), Some(Boton::Herr(Herramienta::Flecha)));
            let (_, r) = b[b.len() - 1];
            assert_eq!(boton_en(&b, (r[0] + 1.0, r[1] + 1.0)), Some(Boton::Cerrar));
            assert_eq!(boton_en(&b, (1.0, 1.0)), None);
        }
    }

    #[test]
    fn palette_with_accent_without_duplicate_red() {
        let p = paleta(0x3B82F5);
        assert_eq!(p[0], 0x3B82F5);
        assert_eq!(p[1], 0xFF3B30);
        // Glassbar red accent: the second becomes green
        assert_eq!(paleta(0xEF4444)[1], 0x34C759);
        assert_eq!(paleta(0xFF3B30)[0], 0xFF3B30);
    }

    #[test]
    fn wheel_scale_is_clamped() {
        assert!((escala_rueda(1.0, 1.0, 800, 600) - 1.1).abs() < 1e-5);
        assert!((escala_rueda(1.0, -1.0, 800, 600) - 1.0 / 1.1).abs() < 1e-5);
        assert_eq!(escala_rueda(0.1, -5.0, 800, 600), 0.1);
        assert_eq!(escala_rueda(7.9, 5.0, 800, 600), 8.0);
        // Large image: never more than LADO_MAX per side
        assert!((escala_rueda(2.0, 3.0, 4096, 2160) - 2.0).abs() < 1e-5);
    }

    #[test]
    fn scaling_keeps_point_under_cursor() {
        // Window at (100, 100), cursor at (300, 200): when doubling, what was under the cursor stays there
        assert_eq!(ancla((100, 100), (300, 200), 1.0, 2.0), (-100, 0));
        assert_eq!(ancla((100, 100), (100, 100), 1.0, 3.0), (100, 100));
        assert_eq!(ancla((-100, 0), (300, 200), 2.0, 1.0), (100, 100));
    }

    fn editor() -> Editor { Editor::new(1920, 1080, vec![MON], 1.0, paleta(0x3B82F5)) }

    /// Drag from `a` to `b` (down, move, up).
    fn drag(e: &mut Editor, a: P, b: P) -> Option<Accion> {
        let r = e.abajo(a);
        e.mueve(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0));
        e.mueve(b);
        e.arriba(b);
        r
    }

    fn press(e: &mut Editor, b: Boton) -> Option<Accion> {
        let (bs, _) = e.barra();
        let r = bs.iter().find(|(k, _)| *k == b).unwrap().1;
        let p = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        e.mueve(p);
        let x = e.abajo(p);
        e.arriba(p);
        x
    }

    #[test]
    fn pick_area_by_drag_or_click() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (500.0, 400.0));
        assert_eq!((e.fase, e.sel), (Fase::Editar, R::new(100, 100, 500, 400)));
        // A click: the whole monitor
        let mut e = editor();
        drag(&mut e, (300.0, 300.0), (301.0, 301.0));
        assert_eq!(e.sel, MON);
        // The drag stays within the image
        let mut e = editor();
        drag(&mut e, (1800.0, 1000.0), (2500.0, 1500.0));
        assert_eq!(e.sel, R::new(1800, 1000, 1920, 1080));
        // Esc before picking closes
        assert_eq!(editor().tecla(vk::ESC, false), Some(Accion::Cerrar));
    }

    #[test]
    fn draw_undo_and_finish() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (900.0, 700.0));
        // Arrow (default tool) leaving the area: clamped to the edge
        drag(&mut e, (200.0, 200.0), (1500.0, 300.0));
        assert_eq!(e.lienzo.items.len(), 1);
        assert!(matches!(e.lienzo.items[0].forma, Forma::Flecha(_, (x, _)) if x == 899.0));
        assert_eq!(e.lienzo.items[0].color, 0x3B82F5);
        // Pixelate with another color, bottom to top
        press(&mut e, Boton::Herr(Herramienta::Pixelar));
        press(&mut e, Boton::Color(1));
        drag(&mut e, (400.0, 400.0), (300.0, 350.0));
        assert_eq!(e.lienzo.pixelados().collect::<Vec<_>>(), vec![R::new(300, 350, 400, 400)]);
        // Marker
        press(&mut e, Boton::Herr(Herramienta::Rotulador));
        drag(&mut e, (150.0, 600.0), (250.0, 650.0));
        assert!(matches!(&e.lienzo.items[2].forma, Forma::Trazo(v) if v.len() == 3));
        assert_eq!(e.lienzo.items[2].color, 0xFF3B30);
        // Ctrl+Z and the button both undo
        e.tecla(vk::Z, true);
        press(&mut e, Boton::Deshacer);
        assert_eq!(e.lienzo.items.len(), 1);
        // Copy, save and pin finish; so does Esc
        assert_eq!(e.tecla(vk::C, true), Some(Accion::Copiar));
        assert_eq!(e.tecla(vk::S, true), Some(Accion::Guardar));
        assert_eq!(press(&mut e, Boton::Fijar), Some(Accion::Fijar));
        assert_eq!(e.tecla(vk::ESC, false), Some(Accion::Cerrar));
    }

    #[test]
    fn pixelate_past_edge_covers_last_row_and_column() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (400.0, 300.0));
        press(&mut e, Boton::Herr(Herramienta::Pixelar));
        // Down-right, leaving the area
        drag(&mut e, (350.0, 250.0), (900.0, 800.0));
        // Up-left, also leaving it
        drag(&mut e, (150.0, 150.0), (-50.0, -50.0));
        assert_eq!(e.lienzo.pixelados().collect::<Vec<_>>(), vec![R::new(350, 250, 400, 300), R::new(100, 100, 150, 150)]);
        // Rasterized: right and bottom edges are exclusive, so the area's last pixel (399, 299) is covered
        // and the outside one (400, 300) is not
        let (w, h) = (420usize, 320usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h { for x in 0..w { px[(y * w + x) * 4] = ((x * 7 + y * 13) % 256) as u8; } }
        let before = px.clone();
        for r in e.lienzo.pixelados() { pixelar(&mut px, w, h, r, 10); }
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
        press(&mut e, Boton::Herr(Herramienta::Texto));
        e.abajo((300.0, 300.0));
        e.arriba((300.0, 300.0));
        for c in "Holaa".chars() { e.caracter(c); }
        // Ctrl+Z also arrives as a control character: not typed
        assert!(!e.caracter('\u{1A}'));
        e.tecla(vk::RETROCESO, false);
        // Esc with a half-typed text only discards it
        let mut e2 = e.clone();
        assert_eq!(e2.tecla(vk::ESC, false), None);
        assert!(e2.lienzo.items.is_empty() && e2.texto.is_none());
        // Enter commits it; a click elsewhere starts another
        e.tecla(vk::INTRO, false);
        assert!(matches!(&e.lienzo.items[0].forma, Forma::Texto(p, t) if *p == (300.0, 300.0) && t == "Hola"));
        e.abajo((400.0, 500.0));
        e.caracter('x');
        // Copy commits the half-typed text
        assert_eq!(e.tecla(vk::C, true), Some(Accion::Copiar));
        assert_eq!(e.lienzo.items.len(), 2);
        // With no text, Enter copies
        assert_eq!(e.tecla(vk::INTRO, false), Some(Accion::Copiar));
    }

    #[test]
    fn click_outside_repicks_only_without_drawings() {
        let mut e = editor();
        drag(&mut e, (100.0, 100.0), (400.0, 400.0));
        drag(&mut e, (600.0, 600.0), (900.0, 800.0));
        assert_eq!((e.fase, e.sel), (Fase::Editar, R::new(600, 600, 900, 800)));
        drag(&mut e, (650.0, 650.0), (700.0, 700.0));
        assert_eq!(e.lienzo.items.len(), 1);
        // With something drawn, a click outside does not lose the work
        drag(&mut e, (100.0, 100.0), (200.0, 200.0));
        assert_eq!((e.fase, e.sel, e.lienzo.items.len()), (Fase::Editar, R::new(600, 600, 900, 800), 1));
    }

    #[test]
    fn block_grows_with_scale() {
        assert_eq!(bloque(1.0), 10);
        assert_eq!(bloque(1.5), 15);
        assert_eq!(bloque(0.3), 6);
    }
}
