//! Pintado del Dock (el mismo en pantalla y en el render fuera de pantalla): placa de cristal que dobla
//! el fondo real, con un velo muy suave para que los iconos se lean y un canto de luz fino; iconos
//! reales; un punto pequeño bajo las apps abiertas (con el acento solo en el de la app activa); avisos
//! en una píldora neutra; separadores de un píxel; y el nombre al pasar el ratón.

use super::*;
use super::model::Metrics;
use super::glass::Glass;
use windows::core::Interface;

/// Estado del punto bajo un icono.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dot { None, Open, Front, Launching }

/// Un icono ya colocado (DIP de la ventana).
pub(super) struct Tile {
    /// Centro en x y borde de abajo del icono
    pub cx: f32,
    pub bottom: f32,
    pub size: f32,
    pub icon: Option<ID2D1Bitmap>,
    /// Inicial del nombre (si no hay icono)
    pub letter: char,
    pub dot: Dot,
    /// Centro del punto (no se mueve con la ampliación ni al saltar)
    pub dot_x: f32,
    pub badge: u32,
    pub alpha: f32,
    /// Pulsado (0..1): se oscurece un poco
    pub press: f32,
    /// El que se está arrastrando (va encima de todo)
    pub lifted: bool,
}

pub(super) struct Scene {
    pub m: Metrics,
    pub slab: D2D_RECT_F,
    /// x de cada separador
    pub seps: Vec<(f32, f32)>,
    pub tiles: Vec<Tile>,
    /// Nombre al pasar el ratón: texto, centro en x, borde de abajo, opacidad
    pub tip: Option<(String, f32, f32, f32)>,
    /// Tema claro de Windows (velo y tinta claros)
    pub light: bool,
    /// Hay una ventana detrás: cristal opaco (no se finge el fondo)
    pub covered: bool,
    /// Opacidad de todo (al aparecer y esconderse)
    pub alpha: f32,
}

/// Recursos de pintado de una ventana del Dock (o del render fuera de pantalla).
pub(super) struct Res {
    pub glass: Glass,
    pub cache: RefCell<Caches>,
    pub dw: IDWriteFactory,
    tip: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    letter: IDWriteTextFormat,
}

impl Res {
    pub fn new() -> Self {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        Res {
            glass: Glass::default(), cache: RefCell::new(Caches::default()),
            tip: make_format(&dw, FONT, 12.5, DWRITE_FONT_WEIGHT_MEDIUM),
            badge: make_format(&dw, FONT, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            letter: make_format(&dw, FONT, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            dw,
        }
    }
}

/// Tinta: blanca con el tema oscuro, casi negra con el claro (como los paneles).
fn ink(light: bool, a: f32) -> D2D1_COLOR_F { popup::ink_color(if light { 1.0 } else { 0.0 }, a) }

/// Pinta la escena en `rt` (lienzo de `w` × `h` DIP a escala `s`), con `wall` como lo que hay detrás.
pub(super) fn draw(rt: &ID2D1RenderTarget, s: f32, res: &mut Res, sc: &Scene, wall: Option<&(ID2D1Bitmap, u64)>, w: f32, h: f32) {
    let glass = res.glass.brush(rt, s, w, h, sc.slab, sc.m.radius, if sc.covered { None } else { wall });
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let slab = sc.slab;
    let rad = sc.m.radius;
    let rr = rrect(slab, rad);
    let px = 1.0 / s;
    unsafe {
        popup::push_alpha(rt, sc.alpha);
        // Sombra suave alrededor (anillos por fuera de la placa: nunca oscurece el cristal por dentro)
        let sh = if sc.light { 0.55 } else { 1.0 };
        for i in 0..7 {
            let g = 0.8 + i as f32 * 1.9;
            let a = 0.05 * (1.0 - i as f32 / 7.0).powf(1.6) * sh;
            let dy = (i as f32 * 0.55).min(g * 0.45);
            let r = rect(slab.left - g, slab.top - g + dy, slab.right + g, slab.bottom + g + dy);
            rt.DrawRoundedRectangle(&rrect(r, rad + g), &p.brush(rgba(0.0, 0.0, 0.0, a)), 1.9, None);
        }
        // El cristal: lo de detrás doblado en el canto
        if let Some(b) = &glass { rt.FillRoundedRectangle(&rr, b); }
        // Velo: muy suave sobre el fondo; casi opaco si lo de detrás es una ventana
        let veil = match (sc.light, sc.covered) {
            (false, false) => rgba(0.07, 0.07, 0.08, 0.30),
            (true, false) => rgba(0.97, 0.97, 0.98, 0.62),
            (false, true) => rgba(0.13, 0.13, 0.14, 0.90),
            (true, true) => rgba(0.95, 0.95, 0.96, 0.92),
        };
        rt.FillRoundedRectangle(&rr, &p.brush(veil));
        // Brillo de vidrio: un poco de luz en la mitad de arriba
        rt.FillRoundedRectangle(&rr, &p.vgrad(slab.top, slab.top + (slab.bottom - slab.top) * 0.55, rgba(1.0, 1.0, 1.0, if sc.light { 0.10 } else { 0.05 }), rgba(1.0, 1.0, 1.0, 0.0)));
        // Canto: dentro, un filo oscuro (el grosor del vidrio); fuera, un filo de luz más vivo arriba
        let ins = 2.0;
        rt.DrawRoundedRectangle(&rrect(rect(slab.left + ins, slab.top + ins, slab.right - ins, slab.bottom - ins), (rad - ins).max(0.0)), &p.brush(rgba(0.0, 0.0, 0.0, if sc.light { 0.05 } else { 0.12 })), 1.0, None);
        let (e0, e1) = if sc.light { (0.95, 0.45) } else { (0.40, 0.10) };
        let edge_r = rrect(rect(slab.left + px / 2.0, slab.top + px / 2.0, slab.right - px / 2.0, slab.bottom - px / 2.0), rad - px / 2.0);
        rt.DrawRoundedRectangle(&edge_r, &p.vgrad(slab.top, slab.bottom, rgba(1.0, 1.0, 1.0, e0), rgba(1.0, 1.0, 1.0, e1)), px, None);
        // En el tema claro, un hilo oscuro por fuera para que la placa no se pierda sobre fondos claros
        if sc.light {
            rt.DrawRoundedRectangle(&rrect(rect(slab.left - px / 2.0, slab.top - px / 2.0, slab.right + px / 2.0, slab.bottom + px / 2.0), rad + px / 2.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.10)), px, None);
        }
        // Brillo especular a lo largo del canto de arriba, que se apaga hacia los extremos
        let (a0, a1, y) = (slab.left + rad, slab.right - rad, slab.top + 3.0);
        if a1 > a0 + 4.0 {
            let mid = (a0 + a1) / 2.0;
            let spec = if sc.light { 0.55 } else { 0.30 };
            rt.DrawLine(Vector2 { X: a0, Y: y }, Vector2 { X: mid, Y: y }, &p.gradient(Vector2 { X: a0, Y: 0.0 }, Vector2 { X: mid, Y: 0.0 }, rgba(1.0, 1.0, 1.0, 0.0), rgba(1.0, 1.0, 1.0, spec)), 1.0, None);
            rt.DrawLine(Vector2 { X: mid, Y: y }, Vector2 { X: a1, Y: y }, &p.gradient(Vector2 { X: mid, Y: 0.0 }, Vector2 { X: a1, Y: 0.0 }, rgba(1.0, 1.0, 1.0, spec), rgba(1.0, 1.0, 1.0, 0.0)), 1.0, None);
        }
        // Separadores: una línea de 1 px real
        for &(x, a) in &sc.seps {
            let x = p.snap(x) + px / 2.0;
            let inset = sc.m.pad_y + sc.m.icon * 0.12;
            rt.DrawLine(Vector2 { X: x, Y: slab.top + inset }, Vector2 { X: x, Y: slab.bottom - inset }, &p.brush(ink(sc.light, 0.22 * a)), px, None);
        }
        // Iconos (el que se arrastra, al final: por encima)
        let order: Vec<&Tile> = sc.tiles.iter().filter(|t| !t.lifted).chain(sc.tiles.iter().filter(|t| t.lifted)).collect();
        for t in order {
            if t.alpha < 0.01 || t.size < 1.0 { continue; }
            let k = 1.0 - 0.06 * t.press;
            let sz = t.size * k;
            // (al pulsarlo se encoge un pelo hacia su centro)
            let cy = t.bottom - t.size / 2.0;
            let r = rect(t.cx - sz / 2.0, cy - sz / 2.0, t.cx + sz / 2.0, cy + sz / 2.0);
            if t.lifted {
                // Levantado: una sombra corta debajo
                rt.FillRoundedRectangle(&rrect(rect(r.left + sz * 0.12, r.bottom - sz * 0.06, r.right - sz * 0.12, r.bottom + sz * 0.05), sz * 0.08), &p.brush(rgba(0.0, 0.0, 0.0, 0.18)));
            }
            match (&t.icon, &dc) {
                (Some(b), Some(dc)) => dc.DrawBitmap(b, Some(&r), t.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                (Some(b), None) => rt.DrawBitmap(b, Some(&r), t.alpha, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
                (None, _) => {
                    // Sin icono: una baldosa neutra con la inicial
                    let q = rect(r.left + sz * 0.08, r.top + sz * 0.08, r.right - sz * 0.08, r.bottom - sz * 0.08);
                    rt.FillRoundedRectangle(&rrect(q, sz * 0.2), &p.brush(ink(sc.light, 0.16 * t.alpha)));
                    let l = t.letter.to_uppercase().to_string();
                    let [lx, ly, lw, lh] = p.ink(&res.letter, &l);
                    let (cx, cy) = ((q.left + q.right) / 2.0, (q.top + q.bottom) / 2.0);
                    let kk = sz / 48.0;
                    let m0 = cur_transform(rt);
                    rt.SetTransform(&mul(&Matrix3x2 { M11: kk, M12: 0.0, M21: 0.0, M22: kk, M31: cx * (1.0 - kk), M32: cy * (1.0 - kk) }, &m0));
                    p.draw_at(&res.letter, &l, cx - lw / 2.0 - lx, cy - lh / 2.0 - ly, &p.brush(ink(sc.light, 0.85 * t.alpha)), None);
                    rt.SetTransform(&m0);
                }
            }
            // Pulsado: se oscurece el propio icono (no la caja)
            if t.press > 0.01 {
                if let Some(b) = &t.icon {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    rt.FillOpacityMask(b, &p.brush(rgba(0.0, 0.0, 0.0, 0.32 * t.press * t.alpha)), D2D1_OPACITY_MASK_CONTENT_GRAPHICS, Some(&r), None);
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
            }
            // Aviso: píldora neutra arriba a la derecha (sin bloques de color)
            if t.badge > 0 && !t.lifted {
                let txt = model::badge_text(t.badge);
                let bh = 16.0;
                let bw = (p.width(&res.badge, &txt) + 9.0).max(bh);
                let (bx, by) = (p.snap(r.right - sz * 0.10 - bw / 2.0), p.snap(r.top + sz * 0.02));
                let br = rect(bx - 0.0, by, bx + bw, by + bh);
                let (bg, fg) = if sc.light { (rgba(0.12, 0.12, 0.13, 0.94), rgba(1.0, 1.0, 1.0, 0.97)) } else { (rgba(0.97, 0.97, 0.98, 0.96), rgba(0.06, 0.06, 0.07, 0.95)) };
                rt.FillRoundedRectangle(&rrect(rect(br.left, br.top + 0.8, br.right, br.bottom + 0.8), bh / 2.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.22 * t.alpha)));
                rt.FillRoundedRectangle(&rrect(br, bh / 2.0), &p.brush(D2D1_COLOR_F { a: bg.a * t.alpha, ..bg }));
                let tw = p.width(&res.badge, &txt);
                p.draw_at(&res.badge, &txt, (br.left + br.right) / 2.0 - tw / 2.0, (br.top + br.bottom) / 2.0 + p.text_top(&res.badge) - 50.0, &p.brush(D2D1_COLOR_F { a: fg.a * t.alpha, ..fg }), None);
            }
            // Punto de app abierta: pequeño; con el acento solo el de la app activa
            if t.dot != Dot::None && !t.lifted {
                let dr = (sc.m.icon / 48.0 * 1.75).clamp(1.4, 2.2);
                let dy = slab.bottom - sc.m.pad_y * 0.48;
                let c = match t.dot {
                    Dot::Front => crate::profiles::accent(0.95 * t.alpha),
                    Dot::Launching => ink(sc.light, 0.75 * t.alpha * (0.35 + 0.65 * (crate::deskw2::ui_time() * 4.0).sin().abs())),
                    _ => ink(sc.light, 0.78 * t.alpha),
                };
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: t.dot_x, Y: dy }, radiusX: dr, radiusY: dr }, &p.brush(c));
            }
        }
        // Nombre de la app al pasar el ratón
        if let Some((name, cx, bottom, a)) = &sc.tip {
            if *a > 0.01 {
                let tw = p.width(&res.tip, name);
                let (th, padx) = (24.0, 10.0);
                let bw = tw + padx * 2.0;
                let x0 = p.snap((cx - bw / 2.0).clamp(4.0, (w - bw - 4.0).max(4.0)));
                let y1 = p.snap(*bottom);
                let r = rect(x0, y1 - th, x0 + bw, y1);
                let (bg, edge, fg) = if sc.light { (rgba(0.98, 0.98, 0.99, 0.92 * a), rgba(0.0, 0.0, 0.0, 0.10 * a), ink(true, 0.88 * a)) } else { (rgba(0.11, 0.11, 0.12, 0.86 * a), rgba(1.0, 1.0, 1.0, 0.13 * a), ink(false, 0.95 * a)) };
                rt.FillRoundedRectangle(&rrect(rect(r.left, r.top + 1.0, r.right, r.bottom + 1.5), 8.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.16 * a)));
                rt.FillRoundedRectangle(&rrect(r, 8.0), &p.brush(bg));
                rt.DrawRoundedRectangle(&rrect(rect(r.left + px / 2.0, r.top + px / 2.0, r.right - px / 2.0, r.bottom - px / 2.0), 8.0 - px / 2.0), &p.brush(edge), px, None);
                p.draw_at(&res.tip, name, r.left + padx, (r.top + r.bottom) / 2.0 + p.text_top(&res.tip) - 50.0, &p.brush(fg), None);
            }
        }
        rt.PopLayer();
    }
}

fn cur_transform(rt: &ID2D1RenderTarget) -> Matrix3x2 { let mut m = Matrix3x2::default(); unsafe { rt.GetTransform(&mut m); } m }

fn mul(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21, M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21, M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31, M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}
