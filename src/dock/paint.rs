//! Pintado del Dock (el mismo en pantalla y en el render fuera de pantalla): placa de cristal que dobla
//! el fondo real con el tinte de Liquid Glass (poco: humo con el tema oscuro, lechoso con el claro) y un
//! canto especular fino, vivo arriba y en las curvas; iconos reales; un punto gris neutro de 4 pt bajo
//! las apps abiertas; avisos en el círculo rojo de macOS; separadores de un píxel; y el nombre en una
//! cápsula al pasar el ratón. Al arrastrar archivos encima, el icono de destino se resalta con un
//! hueco de cristal detrás y la cápsula dice qué pasará al soltar. La placa (`plate`) es la misma que
//! usa la tarjeta de la vista previa de las ventanas.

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
    /// Destino de los archivos que se arrastran (0..1: el resalte entra y sale suave)
    pub target: f32,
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
    /// Nada se amplía ni se mueve: los iconos de tamaño justo caen en píxeles enteros (más nítidos)
    pub crisp: bool,
}

/// Recursos de pintado de una ventana del Dock (o del render fuera de pantalla).
pub(super) struct Res {
    pub glass: Glass,
    pub cache: RefCell<Caches>,
    pub dw: IDWriteFactory,
    tip: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    letter: IDWriteTextFormat,
    /// Degradados del canto (lienzo, cuál, pincel)
    stops: RefCell<Vec<(usize, u8, ID2D1LinearGradientBrush)>>,
}

impl Res {
    pub fn new() -> Self {
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
        Res {
            glass: Glass::default(), cache: RefCell::new(Caches::default()),
            tip: make_format(&dw, FONT, 13.0, DWRITE_FONT_WEIGHT_MEDIUM),
            badge: make_format(&dw, FONT, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            letter: make_format(&dw, FONT, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            dw, stops: RefCell::new(Vec::new()),
        }
    }

    /// Degradado blanco de varias paradas (posición, opacidad) de `a` a `b`. Se crea una vez por lienzo
    /// y luego solo se mueven sus extremos (la placa cambia de ancho a cada fotograma al ampliar).
    fn stops(&self, rt: &ID2D1RenderTarget, id: u8, stops: &[(f32, f32)], a: Vector2, b: Vector2) -> Option<ID2D1Brush> {
        let key = rt.as_raw() as usize;
        let mut v = self.stops.borrow_mut();
        if v.first().is_some_and(|e| e.0 != key) { v.clear(); }
        let br = match v.iter().find(|e| e.1 == id) {
            Some(e) => e.2.clone(),
            None => unsafe {
                let st: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|&(p, al)| D2D1_GRADIENT_STOP { position: p, color: rgba(1.0, 1.0, 1.0, al) }).collect();
                let col = rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
                let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: a, endPoint: b };
                let br = rt.CreateLinearGradientBrush(&lp, None, &col).ok()?;
                v.push((key, id, br.clone()));
                br
            },
        };
        unsafe { br.SetStartPoint(a); br.SetEndPoint(b); }
        Some(br.into())
    }
}

/// Tinta: blanca con el tema oscuro, casi negra con el claro (como los paneles).
fn ink(light: bool, a: f32) -> D2D1_COLOR_F { popup::ink_color(if light { 1.0 } else { 0.0 }, a) }

/// Placa de Liquid Glass (la del Dock y la de la tarjeta de la vista previa): sombra corta por fuera,
/// el fondo doblado en el canto (`glass`, si se puede), el tinte del tema (casi opaco si detrás hay una
/// ventana: no se finge el fondo), luz por dentro arriba, el canto especular de 1 px y su labio.
pub(super) fn plate(rt: &ID2D1RenderTarget, res: &Res, s: f32, r: D2D_RECT_F, rad: f32, light: bool, covered: bool, glass: Option<&ID2D1Brush>) {
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let rr = rrect(r, rad);
    let px = 1.0 / s;
    unsafe {
        // Sombra: muy suave y corta, algo más marcada abajo (anillos por fuera de la placa: nunca oscurece
        // el cristal por dentro)
        let sh = if light { 0.45 } else { 1.0 };
        for i in 0..7 {
            let g = 0.8 + i as f32 * 1.9;
            let a = 0.045 * (1.0 - i as f32 / 7.0).powf(1.6) * sh;
            let dy = (i as f32 * 0.6).min(g * 0.5);
            let q = rect(r.left - g, r.top - g + dy, r.right + g, r.bottom + g + dy);
            rt.DrawRoundedRectangle(&rrect(q, rad + g), &p.brush(rgba(0.0, 0.0, 0.0, a)), 1.9, None);
        }
        // El cristal: lo de detrás doblado en el canto
        if let Some(b) = glass { rt.FillRoundedRectangle(&rr, b); }
        // Tinte de Liquid Glass: poco (Tahoe tiñe menos con el tema que los Dock de antes): un velo humo
        // con el oscuro y uno lechoso con el claro, limpio, que deja ver el fondo; casi opaco si detrás hay
        // una ventana (no se finge el fondo)
        let veil = match (light, covered) {
            (false, false) => rgba(0.08, 0.08, 0.09, 0.30),
            (true, false) => rgba(1.0, 1.0, 1.0, 0.40),
            (false, true) => rgba(0.13, 0.13, 0.14, 0.88),
            (true, true) => rgba(0.97, 0.97, 0.98, 0.90),
        };
        rt.FillRoundedRectangle(&rr, &p.brush(veil));
        // Luz de dentro: el vidrio más claro arriba (la luz le llega desde arriba)
        let lh = (r.bottom - r.top).min(110.0) * 0.6;
        rt.FillRoundedRectangle(&rr, &p.vgrad(r.top, r.top + lh, rgba(1.0, 1.0, 1.0, if light { 0.16 } else { 0.05 }), rgba(1.0, 1.0, 1.0, 0.0)));
        // En el tema claro, un hilo gris muy tenue por fuera para que la placa no se pierda sobre fondos
        // claros (sin el filo oscuro de dentro: era lo que la dejaba gris turbia)
        if light {
            rt.DrawRoundedRectangle(&rrect(rect(r.left - px / 2.0, r.top - px / 2.0, r.right + px / 2.0, r.bottom + px / 2.0), rad + px / 2.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.07)), px, None);
        }
        // Canto especular: un filo de luz de 1 px, vivo en el borde de arriba y en las curvas de los lados
        // (donde el vidrio se dobla y refleja más), casi apagado en el borde de abajo
        let edge_r = rrect(rect(r.left + px / 2.0, r.top + px / 2.0, r.right - px / 2.0, r.bottom - px / 2.0), rad - px / 2.0);
        let (top_stops, cap_stops): (&[(f32, f32)], &[(f32, f32)]) = if light {
            (&[(0.0, 0.95), (0.4, 0.55), (1.0, 0.40)], &[(0.0, 0.55), (0.10, 0.0), (0.90, 0.0), (1.0, 0.40)])
        } else {
            (&[(0.0, 0.42), (0.35, 0.12), (1.0, 0.06)], &[(0.0, 0.38), (0.10, 0.0), (0.90, 0.0), (1.0, 0.26)])
        };
        let id = if light { 2 } else { 0 };
        let v0 = Vector2 { X: 0.0, Y: r.top };
        let v1 = Vector2 { X: 0.0, Y: r.bottom };
        if let Some(b) = res.stops(rt, id, top_stops, v0, v1) { rt.DrawRoundedRectangle(&edge_r, &b, px, None); }
        let w0 = Vector2 { X: r.left, Y: 0.0 };
        let w1 = Vector2 { X: r.left + (r.right - r.left).max(1.0), Y: 0.0 };
        if let Some(b) = res.stops(rt, id + 1, cap_stops, w0, w1) { rt.DrawRoundedRectangle(&edge_r, &b, px, None); }
        // Un labio de luz justo por dentro del filo de arriba (el grosor del vidrio)
        let lip = rrect(rect(r.left + 1.5 * px, r.top + 1.5 * px, r.right - 1.5 * px, r.bottom - 1.5 * px), (rad - 1.5 * px).max(0.0));
        rt.DrawRoundedRectangle(&lip, &p.vgrad(r.top, r.top + rad, rgba(1.0, 1.0, 1.0, if light { 0.30 } else { 0.08 }), rgba(1.0, 1.0, 1.0, 0.0)), px, None);
    }
}

/// Hueco de cristal detrás de un icono (destino al soltar archivos, miniatura bajo el ratón): un velo de
/// tinta suave con el mismo canto de luz de 1 px que la placa, más vivo arriba.
pub(super) fn well(rt: &ID2D1RenderTarget, res: &Res, s: f32, r: D2D_RECT_F, rad: f32, light: bool, k: f32) {
    if k < 0.01 { return; }
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let px = 1.0 / s;
    unsafe {
        rt.FillRoundedRectangle(&rrect(r, rad), &p.brush(ink(light, (if light { 0.085 } else { 0.13 }) * k)));
        let e = rrect(rect(r.left + px / 2.0, r.top + px / 2.0, r.right - px / 2.0, r.bottom - px / 2.0), (rad - px / 2.0).max(0.0));
        let top = rgba(1.0, 1.0, 1.0, (if light { 0.75 } else { 0.30 }) * k);
        rt.DrawRoundedRectangle(&e, &p.vgrad(r.top, r.bottom, top, rgba(1.0, 1.0, 1.0, (if light { 0.25 } else { 0.06 }) * k)), px, None);
    }
}

/// Pinta la escena en `rt` (lienzo de `w` × `h` DIP a escala `s`), con `wall` como lo que hay detrás.
pub(super) fn draw(rt: &ID2D1RenderTarget, s: f32, res: &mut Res, sc: &Scene, wall: Option<&(ID2D1Bitmap, u64)>, w: f32, h: f32) {
    let glass = res.glass.brush(rt, s, w, h, sc.slab, sc.m.radius, if sc.covered { None } else { wall });
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let slab = sc.slab;
    let px = 1.0 / s;
    unsafe {
        popup::push_alpha(rt, sc.alpha);
        plate(rt, res, s, slab, sc.m.radius, sc.light, sc.covered, glass.as_ref());
        // Separadores: una línea vertical de 1 px real, gris neutro, algo más corta que los iconos
        for &(x, a) in &sc.seps {
            let x = p.snap(x) + px / 2.0;
            let inset = sc.m.pad_y + sc.m.icon * 0.10;
            rt.DrawLine(Vector2 { X: x, Y: slab.top + inset }, Vector2 { X: x, Y: slab.bottom - inset }, &p.brush(ink(sc.light, 0.26 * a)), px, None);
        }
        // Iconos (el que se arrastra, al final: por encima)
        let order: Vec<&Tile> = sc.tiles.iter().filter(|t| !t.lifted).chain(sc.tiles.iter().filter(|t| t.lifted)).collect();
        for t in order {
            if t.alpha < 0.01 || t.size < 1.0 { continue; }
            // (al pulsarlo no cambia de tamaño: en macOS solo se oscurece)
            let sz = t.size;
            // Quieto y a su tamaño, el icono cae en píxeles enteros (su imagen se pide justo a ese tamaño:
            // se copia tal cual, sin emborronar). Mientras se mueve no se redondea: saltaría de píxel en píxel.
            let (l0, b0) = if sc.crisp && (sz - sc.m.icon).abs() < 0.01 { (p.snap(t.cx - sz / 2.0), p.snap(t.bottom)) } else { (t.cx - sz / 2.0, t.bottom) };
            let r = rect(l0, b0 - sz, l0 + sz, b0);
            if t.lifted {
                // Levantado: una sombra corta debajo
                rt.FillRoundedRectangle(&rrect(rect(r.left + sz * 0.12, r.bottom - sz * 0.06, r.right - sz * 0.12, r.bottom + sz * 0.05), sz * 0.08), &p.brush(rgba(0.0, 0.0, 0.0, 0.18)));
            }
            // Destino de los archivos que se arrastran: un hueco de cristal detrás (esquinas concéntricas
            // con las del icono) y el icono un pelín más claro
            if t.target > 0.01 {
                let g = sz * 0.10;
                well(rt, res, s, rect(r.left - g, r.top - g, r.right + g, r.bottom + g), sz * 0.225 + g, sc.light, t.target * t.alpha);
            }
            match (&t.icon, &dc) {
                // Del tamaño justo: tal cual. Más grande que el sitio (ampliación): reducción multimuestra, que
                // no se pasa en los bordes (el cúbico dejaba un filo claro alrededor de los iconos con alfa)
                (Some(b), Some(dc)) => {
                    let bp = b.GetPixelSize().width as f32;
                    let mode = if bp > sz * s + 0.5 { D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR } else { D2D1_INTERPOLATION_MODE_LINEAR };
                    dc.DrawBitmap(b, Some(&r), t.alpha, mode, None, None)
                }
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
            // Pulsado: se oscurece el propio icono (no la caja), como al hacer clic en el Dock de macOS
            if t.press > 0.01 {
                if let Some(b) = &t.icon {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
                    rt.FillOpacityMask(b, &p.brush(rgba(0.0, 0.0, 0.0, 0.38 * t.press * t.alpha)), D2D1_OPACITY_MASK_CONTENT_GRAPHICS, Some(&r), None);
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
            }
            // Aviso: el círculo rojo de macOS (rojo del sistema, número blanco), arriba a la derecha y algo
            // por fuera del icono; crece con él al ampliar
            if t.badge > 0 && !t.lifted {
                let txt = model::badge_text(t.badge);
                let bh = (sz * 0.40).max(14.0);
                let kk = bh / 19.0;
                let bw = (p.width(&res.badge, &txt) * kk + bh * 0.52).max(bh);
                let (bcx, bcy) = (r.right - bh * 0.42, r.top + bh * 0.42);
                let br = rect(bcx - bw / 2.0, bcy - bh / 2.0, bcx + bw / 2.0, bcy + bh / 2.0);
                let red = if sc.light { rgba(1.0, 0.231, 0.188, 1.0) } else { rgba(1.0, 0.271, 0.227, 1.0) };
                rt.FillRoundedRectangle(&rrect(rect(br.left, br.top + 0.8, br.right, br.bottom + 0.8), bh / 2.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.20 * t.alpha)));
                rt.FillRoundedRectangle(&rrect(br, bh / 2.0), &p.brush(D2D1_COLOR_F { a: t.alpha, ..red }));
                let tw = p.width(&res.badge, &txt);
                let m0 = cur_transform(rt);
                rt.SetTransform(&mul(&Matrix3x2 { M11: kk, M12: 0.0, M21: 0.0, M22: kk, M31: bcx * (1.0 - kk), M32: bcy * (1.0 - kk) }, &m0));
                p.draw_at(&res.badge, &txt, bcx - tw / 2.0, bcy + p.text_top(&res.badge) - 50.0, &p.brush(rgba(1.0, 1.0, 1.0, t.alpha)), None);
                rt.SetTransform(&m0);
            }
            // Punto de app abierta: 4 pt, gris neutro como en macOS (igual en todas las apps abiertas, también la
            // activa: macOS no la distingue y el acento de macbar se queda para los detalles mínimos de la barra).
            // No crece con la ampliación ni salta con el icono: se queda en el suelo de la placa
            if t.dot != Dot::None && !t.lifted {
                let dr = (sc.m.icon / 48.0 * 2.0).clamp(1.6, 2.6);
                let dy = slab.bottom - sc.m.pad_y * 0.42;
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: t.dot_x, Y: dy }, radiusX: dr, radiusY: dr }, &p.brush(ink(sc.light, 0.62 * t.alpha)));
            }
        }
        // Nombre de la app al pasar el ratón: la cápsula de macOS, encima del icono
        if let Some((name, cx, bottom, a)) = &sc.tip {
            if *a > 0.01 {
                let tw = p.width(&res.tip, name);
                let (th, padx) = (26.0, 13.0);
                let bw = tw + padx * 2.0;
                let x0 = p.snap((cx - bw / 2.0).clamp(4.0, (w - bw - 4.0).max(4.0)));
                // (sube un poco al aparecer)
                let y1 = p.snap(*bottom + (1.0 - a) * 4.0);
                let r = rect(x0, y1 - th, x0 + bw, y1);
                let cap = th / 2.0;
                let (bg, edge, fg) = if sc.light { (rgba(0.97, 0.97, 0.98, 0.90 * a), rgba(0.0, 0.0, 0.0, 0.08 * a), ink(true, 0.88 * a)) } else { (rgba(0.14, 0.14, 0.15, 0.86 * a), rgba(1.0, 1.0, 1.0, 0.16 * a), ink(false, 0.95 * a)) };
                rt.FillRoundedRectangle(&rrect(rect(r.left, r.top + 1.0, r.right, r.bottom + 2.0), cap), &p.brush(rgba(0.0, 0.0, 0.0, 0.14 * a)));
                rt.FillRoundedRectangle(&rrect(r, cap), &p.brush(bg));
                rt.DrawRoundedRectangle(&rrect(rect(r.left + px / 2.0, r.top + px / 2.0, r.right - px / 2.0, r.bottom - px / 2.0), cap - px / 2.0), &p.vgrad(r.top, r.bottom, edge, D2D1_COLOR_F { a: edge.a * 0.4, ..edge }), px, None);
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
