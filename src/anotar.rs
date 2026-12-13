//! Captura anotada: se congela la pantalla, se elige una zona (con sus medidas), se marca con flechas,
//! rectángulos, texto, pixelado o rotulador y se copia, se guarda en `Imágenes\Glassbar` o se fija en
//! pantalla como una ventanita siempre encima (arrastrable, rueda para escalar, doble clic o Esc la cierra).
//!
//! - La lógica (selección, anotaciones, deshacer, flecha, pixelado, barra) está en `modelo` sin ventanas.
//! - Aquí: la capa a pantalla completa (Direct2D sobre la ventana), la composición final (Direct2D sobre
//!   un DIB) y la ventana fijada (alfa por píxel con `UpdateLayeredWindow`).
//! - `MACBAR_ANNOTATESHOT=<carpeta>` lo pinta todo fuera de pantalla con una imagen de muestra (ver `shot`).

pub mod modelo;
pub mod shot;

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};

use crate::i18n::t;
use crate::picker::Surface;
use modelo::*;

/// Hay una capa abierta (no se abren dos a la vez).
static ABIERTA: AtomicBool = AtomicBool::new(false);

/// Abre la captura anotada (en su propio hilo, tras dejar cerrarse el menú o el buscador).
pub fn abrir() {
    if ABIERTA.swap(true, Ordering::AcqRel) { return; }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        // Coordenadas físicas en este hilo, pase lo que pase con el resto del proceso
        let prev = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let hecho = capa::correr();
        ABIERTA.store(false, Ordering::Release);
        if let Some(h) = hecho { terminar(h); }
        if !prev.0.is_null() { unsafe { SetThreadDpiAwarenessContext(prev); } }
    });
}

/// Resultado de la capa: la imagen compuesta y dónde estaba en la pantalla.
struct Hecho { accion: Accion, px: Vec<u8>, w: i32, h: i32, x: i32, y: i32 }

fn terminar(h: Hecho) {
    match h.accion {
        Accion::Copiar => {
            crate::compartir::copiar(h.w, h.h, &h.px);
            crate::live::nota("\u{E8C8}", t("Captura copiada"));
        }
        Accion::Guardar => guardar(&h.px, h.w, h.h),
        Accion::Fijar => fijada::abrir(h.px, h.w, h.h, h.x, h.y),
        Accion::Cerrar => {}
    }
}

/// Guarda en `Imágenes\Glassbar` y la isla enseña la miniatura (clic: la abre).
fn guardar(px: &[u8], w: i32, h: i32) {
    static VER: AtomicU64 = AtomicU64::new(1 << 40);
    let ruta = crate::compartir::ruta_nueva().and_then(|r| crate::desk::shot::save_png(&r, w as u32, h as u32, px).map(|_| r));
    match ruta {
        Some(r) => {
            let mini = crate::load_file_square(&r).map(Arc::new);
            *crate::live::LAST_FILE.lock().unwrap() = Some((r, mini, VER.fetch_add(1, Ordering::Relaxed)));
            crate::live::show(crate::live::Hud::Shot, 4000);
        }
        None => crate::live::nota("\u{E783}", t("No se pudo guardar la captura")),
    }
}

// ---------------------------------------------------------------- pintar (común a la capa y a las capturas)

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn color(c: u32, a: f32) -> D2D1_COLOR_F {
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    rgba(f(16), f(8), f(0), a)
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn v2(p: P) -> Vector2 { Vector2 { X: p.0, Y: p.1 } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn luz(c: u32) -> f32 {
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
}
const IDENT: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

/// El acento de Glassbar como 0xRRGGBB.
fn acento() -> u32 {
    let c = crate::profiles::accent(1.0);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c.r) << 16) | (q(c.g) << 8) | q(c.b)
}

/// Clases de letra que usa la captura.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Letra { Texto, Negrita, Iconos }

/// Fábricas, letras y estilos de trazo (uno por hilo).
pub(crate) struct Pintor {
    fac: ID2D1Factory,
    dw: IDWriteFactory,
    familia: Vec<u16>,
    fmts: RefCell<HashMap<(Letra, u32), IDWriteTextFormat>>,
    redondo: Option<ID2D1StrokeStyle>,
    discontinuo: Option<ID2D1StrokeStyle>,
}

impl Pintor {
    pub(crate) fn new() -> Option<Pintor> {
        unsafe {
            let fac = crate::popup::factory()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let familia = crate::picker::pick_family(&dw);
            let redondo = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default()
            }, None).ok();
            let discontinuo = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default()
            }, Some(&[4.0, 3.0])).ok();
            Some(Pintor { fac, dw, familia, fmts: RefCell::new(HashMap::new()), redondo, discontinuo })
        }
    }

    fn formato(&self, l: Letra, tam: f32) -> Option<IDWriteTextFormat> {
        let k = (l, (tam * 10.0).round() as u32);
        if let Some(f) = self.fmts.borrow().get(&k) { return Some(f.clone()); }
        let f = unsafe {
            let (fam, peso) = match l {
                Letra::Iconos => (w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_REGULAR),
                Letra::Negrita => (PCWSTR(self.familia.as_ptr()), DWRITE_FONT_WEIGHT_SEMI_BOLD),
                Letra::Texto => (PCWSTR(self.familia.as_ptr()), DWRITE_FONT_WEIGHT_NORMAL),
            };
            let f = self.dw.CreateTextFormat(fam, None, peso, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, tam, w!("")).ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if l == Letra::Iconos {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            f
        };
        self.fmts.borrow_mut().insert(k, f.clone());
        Some(f)
    }

    /// Caja de un texto en una línea: (ancho, alto).
    fn medir(&self, l: Letra, tam: f32, s: &str) -> (f32, f32) {
        unsafe {
            let Some(f) = self.formato(l, tam) else { return (0.0, tam) };
            let Ok(lay) = self.dw.CreateTextLayout(&wide(s), &f, 10000.0, 1000.0) else { return (0.0, tam) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut m);
            (m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    fn texto(&self, rt: &ID2D1RenderTarget, l: Letra, tam: f32, s: &str, p: P, c: D2D1_COLOR_F) {
        unsafe {
            let (Some(f), Ok(b)) = (self.formato(l, tam), rt.CreateSolidColorBrush(&c, None)) else { return };
            if let Ok(lay) = self.dw.CreateTextLayout(&wide(s), &f, 10000.0, 1000.0) {
                rt.DrawTextLayout(v2(p), &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        }
    }

    fn icono(&self, rt: &ID2D1RenderTarget, glifo: &str, caja: [f32; 4], tam: f32, c: D2D1_COLOR_F) {
        unsafe {
            let (Some(f), Ok(b)) = (self.formato(Letra::Iconos, tam), rt.CreateSolidColorBrush(&c, None)) else { return };
            rt.DrawText(&wide(glifo), &f, &rect(caja[0], caja[1], caja[2], caja[3]), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Pastilla oscura con texto; `p` es su esquina. Devuelve su caja.
    fn pastilla(&self, rt: &ID2D1RenderTarget, s: f32, txt: &str, p: P) -> [f32; 4] {
        let (tw, th) = self.medir(Letra::Texto, 12.0 * s, txt);
        let (pw, ph) = ((tw + 18.0 * s).round(), (th + 9.0 * s).round());
        unsafe {
            let r = rect(p.0, p.1, p.0 + pw, p.1 + ph);
            if let Ok(b) = rt.CreateSolidColorBrush(&rgba(0.08, 0.08, 0.09, 0.84), None) { rt.FillRoundedRectangle(&rr(r, ph / 2.0), &b); }
            if let Ok(b) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.14), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), ph / 2.0 - 0.5), &b, 1.0, None);
            }
        }
        self.texto(rt, Letra::Texto, 12.0 * s, txt, ((p.0 + 9.0 * s).round(), (p.1 + (ph - th) / 2.0).round()), rgba(1.0, 1.0, 1.0, 0.95));
        [p.0, p.1, p.0 + pw, p.1 + ph]
    }

    fn camino(&self, puntos: &[P], cerrado: bool, off: P) -> Option<ID2D1PathGeometry> {
        unsafe {
            let g = self.fac.CreatePathGeometry().ok()?;
            let k = g.Open().ok()?;
            let mv = |q: &P| v2((q.0 + off.0, q.1 + off.1));
            k.BeginFigure(mv(puntos.first()?), if cerrado { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            let resto: Vec<Vector2> = puntos[1..].iter().map(mv).collect();
            k.AddLines(&resto);
            k.EndFigure(if cerrado { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            k.Close().ok()?;
            Some(g)
        }
    }

    /// Una anotación (desplazada `off`). El pixelado no se dibuja: ya está en la imagen.
    fn anotacion(&self, rt: &ID2D1RenderTarget, a: &Anotacion, off: P) {
        let g = a.grosor;
        // Sombra suave del lado contrario al color, para que se lea sobre cualquier fondo
        let sombra = if luz(a.color) > 0.5 { rgba(0.0, 0.0, 0.0, 0.32) } else { rgba(1.0, 1.0, 1.0, 0.4) };
        let d = (g * 0.35).max(1.0);
        for (c, o) in [(sombra, (off.0, off.1 + d)), (color(a.color, 1.0), off)] {
            self.forma(rt, a, c, o);
        }
    }

    fn forma(&self, rt: &ID2D1RenderTarget, a: &Anotacion, c: D2D1_COLOR_F, off: P) {
        let g = a.grosor;
        let mv = |q: P| v2((q.0 + off.0, q.1 + off.1));
        unsafe {
            let Ok(b) = rt.CreateSolidColorBrush(&c, None) else { return };
            match &a.forma {
                Forma::Flecha(p, q) => {
                    let Some(pu) = punta(*p, *q, g) else { return };
                    rt.DrawLine(mv(*p), mv(pu.fin), &b, g, self.redondo.as_ref());
                    if let Some(geo) = self.camino(&pu.tri, true, off) {
                        rt.FillGeometry(&geo, &b, None);
                        rt.DrawGeometry(&geo, &b, (g * 0.5).max(1.0), self.redondo.as_ref());
                    }
                }
                Forma::Rect(p, q) => {
                    let caja = rect(p.0.min(q.0) + off.0, p.1.min(q.1) + off.1, p.0.max(q.0) + off.0, p.1.max(q.1) + off.1);
                    rt.DrawRoundedRectangle(&rr(caja, g * 0.8), &b, g, self.redondo.as_ref());
                }
                Forma::Trazo(v) => {
                    if let Some(geo) = self.camino(v, false, off) { rt.DrawGeometry(&geo, &b, g * 1.3, self.redondo.as_ref()); }
                }
                Forma::Texto(p, s) => self.texto(rt, Letra::Negrita, g * TEXTO, s, (p.0 + off.0, p.1 + off.1), c),
                Forma::Pixelar(_) => {}
            }
        }
    }

    /// La capa: imagen congelada, velo fuera de la zona, medidas o pista, anotaciones y barra.
    pub(crate) fn editor(&self, rt: &ID2D1RenderTarget, ed: &Editor, base: Option<&ID2D1Bitmap>, claro: bool) {
        let (w, h) = (ed.w as f32, ed.h as f32);
        let s = ed.s;
        let sel = ed.sel;
        let (l, tp, r, b) = (sel.l as f32, sel.t as f32, sel.r as f32, sel.b as f32);
        unsafe {
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            if let Some(bmp) = base { rt.DrawBitmap(bmp, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
            if let Ok(velo) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.45), None) {
                if sel.vacio() { rt.FillRectangle(&rect(0.0, 0.0, w, h), &velo); } else {
                    for q in [rect(0.0, 0.0, w, tp), rect(0.0, b, w, h), rect(0.0, tp, l, b), rect(r, tp, w, b)] { rt.FillRectangle(&q, &velo); }
                }
            }
            if !sel.vacio() {
                if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.4), None) { rt.DrawRectangle(&rect(l - 0.5, tp - 0.5, r + 0.5, b + 0.5), &k, 1.0, None); }
                if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.92), None) { rt.DrawRectangle(&rect(l + 0.5, tp + 0.5, r - 0.5, b - 0.5), &k, 1.0, None); }
            }
            match ed.fase {
                Fase::Elegir => {
                    if ed.inicio.is_some() && !sel.vacio() {
                        let txt = medidas(sel);
                        let (tw, th) = self.medir(Letra::Texto, 12.0 * s, &txt);
                        let (pw, ph) = ((tw + 18.0 * s).round() as i32, (th + 9.0 * s).round() as i32);
                        let (x, y) = sitio_medidas(sel, pw, ph, ed.monitor_de(ed.raton), (6.0 * s) as i32);
                        self.pastilla(rt, s, &txt, (x as f32, y as f32));
                    } else if ed.inicio.is_none() {
                        let m = ed.monitor_de(ed.raton);
                        let txt = t("Arrastra para elegir una zona · Clic: pantalla entera · Esc: cancelar");
                        let (tw, _) = self.medir(Letra::Texto, 12.0 * s, txt);
                        let x = (m.l as f32 + (m.w() as f32 - tw - 18.0 * s) / 2.0).round();
                        self.pastilla(rt, s, txt, (x, m.t as f32 + 56.0 * s));
                    }
                }
                Fase::Editar => {
                    rt.PushAxisAlignedClip(&rect(l, tp, r, b), D2D1_ANTIALIAS_MODE_ALIASED);
                    for a in &ed.lienzo.items { self.anotacion(rt, a, (0.0, 0.0)); }
                    match &ed.actual {
                        Some(Anotacion { forma: Forma::Pixelar(q), .. }) if !q.vacio() => {
                            let qr = rect(q.l as f32 + 0.5, q.t as f32 + 0.5, q.r as f32 - 0.5, q.b as f32 - 0.5);
                            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.25), None) { rt.FillRectangle(&qr, &k); }
                            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.95), None) { rt.DrawRectangle(&qr, &k, 1.0, self.discontinuo.as_ref()); }
                        }
                        Some(a) => self.anotacion(rt, a, (0.0, 0.0)),
                        None => {}
                    }
                    if let Some((p, txt)) = &ed.texto {
                        let g = ed.grosor();
                        let a = Anotacion { forma: Forma::Texto(*p, txt.clone()), color: ed.tinta(), grosor: g };
                        self.anotacion(rt, &a, (0.0, 0.0));
                        // Cursor de texto al final
                        let (tw, _) = self.medir(Letra::Negrita, g * TEXTO, txt);
                        let x = p.0 + tw + 1.5 * s;
                        if let Ok(k) = rt.CreateSolidColorBrush(&color(ed.tinta(), 1.0), None) {
                            rt.FillRectangle(&rect(x, p.1 + 0.15 * g * TEXTO, x + (1.5 * s).max(1.0), p.1 + 1.2 * g * TEXTO), &k);
                        }
                    }
                    rt.PopAxisAlignedClip();
                    self.barra(rt, ed, claro);
                }
            }
        }
    }

    fn barra(&self, rt: &ID2D1RenderTarget, ed: &Editor, claro: bool) {
        let s = ed.s;
        let (bs, caja) = ed.barra();
        let fondo = rect(caja[0], caja[1], caja[2], caja[3]);
        let rad = 11.0 * s;
        let (fondo_c, borde, tinta, sutil, marcado) = if claro {
            (rgba(0.97, 0.97, 0.98, 0.95), rgba(0.0, 0.0, 0.0, 0.12), rgba(0.11, 0.11, 0.13, 0.9), rgba(0.0, 0.0, 0.0, 0.06), rgba(0.0, 0.0, 0.0, 0.10))
        } else {
            (rgba(0.14, 0.14, 0.15, 0.93), rgba(1.0, 1.0, 1.0, 0.13), rgba(1.0, 1.0, 1.0, 0.92), rgba(1.0, 1.0, 1.0, 0.09), rgba(1.0, 1.0, 1.0, 0.17))
        };
        let br = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None).ok() };
        unsafe {
            // Sombra: capas muy tenues, algo hacia abajo
            if let Some(k) = br(rgba(0.0, 0.0, 0.0, 0.04)) {
                for i in 0..8 {
                    let e = i as f32 * 1.3 * s;
                    rt.FillRoundedRectangle(&rr(rect(fondo.left - e, fondo.top - e + 3.0 * s, fondo.right + e, fondo.bottom + e + 3.0 * s), rad + e), &k);
                }
            }
            if let Some(k) = br(fondo_c) { rt.FillRoundedRectangle(&rr(fondo, rad), &k); }
            if let Some(k) = br(borde) { rt.DrawRoundedRectangle(&rr(rect(fondo.left + 0.5, fondo.top + 0.5, fondo.right - 0.5, fondo.bottom - 0.5), rad - 0.5), &k, 1.0, None); }
            // Separadores entre grupos
            if let Some(k) = br(borde) {
                for par in bs.windows(2) {
                    let (a, b) = (par[0].1, par[1].1);
                    if b[0] - a[2] > 6.0 * s {
                        let x = ((a[2] + b[0]) / 2.0).round() + 0.5;
                        rt.FillRectangle(&rect(x - 0.5, caja[1] + 13.0 * s, x + 0.5, caja[3] - 13.0 * s), &k);
                    }
                }
            }
            let vacio = ed.lienzo.items.is_empty() && ed.texto.is_none();
            for (b, r) in &bs {
                let hover = ed.hover == Some(*b);
                let caja_b = rr(rect(r[0], r[1], r[2], r[3]), 7.0 * s);
                match b {
                    Boton::Color(i) => {
                        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
                        let e = |rad: f32| D2D1_ELLIPSE { point: v2((cx, cy)), radiusX: rad, radiusY: rad };
                        if *i == ed.color { if let Some(k) = br(tinta) { rt.DrawEllipse(&e(10.0 * s), &k, 1.5 * s, None); } }
                        else if hover { if let Some(k) = br(sutil) { rt.FillEllipse(&e(11.0 * s), &k); } }
                        if let Some(k) = br(color(ed.paleta[*i], 1.0)) { rt.FillEllipse(&e(7.0 * s), &k); }
                        if let Some(k) = br(if claro { rgba(0.0, 0.0, 0.0, 0.22) } else { rgba(1.0, 1.0, 1.0, 0.28) }) { rt.DrawEllipse(&e(7.0 * s), &k, 1.0, None); }
                    }
                    _ => {
                        let elegida = matches!(b, Boton::Herr(h) if *h == ed.herr);
                        if elegida { if let Some(k) = br(marcado) { rt.FillRoundedRectangle(&caja_b, &k); } }
                        else if hover { if let Some(k) = br(sutil) { rt.FillRoundedRectangle(&caja_b, &k); } }
                        // El acento solo en la herramienta elegida
                        let c = if elegida { crate::profiles::accent(1.0) }
                            else if *b == Boton::Deshacer && vacio { D2D1_COLOR_F { a: 0.3, ..tinta } } else { tinta };
                        self.icono(rt, glifo(*b), *r, 16.0 * s, c);
                    }
                }
            }
        }
        // Nombre del botón bajo el ratón, encima de la barra (o debajo si no cabe)
        if let Some((b, r)) = ed.hover.and_then(|h| bs.iter().find(|(k, _)| *k == h)) {
            if let Some(txt) = etiqueta(*b) {
                let (tw, th) = self.medir(Letra::Texto, 12.0 * s, &txt);
                let (pw, ph) = (tw + 18.0 * s, th + 9.0 * s);
                let m = ed.monitor_de(ed.raton);
                let x = ((r[0] + r[2]) / 2.0 - pw / 2.0).clamp(m.l as f32 + 4.0, m.r as f32 - pw - 4.0).round();
                let arriba = caja[1] - 6.0 * s - ph;
                let y = if arriba >= m.t as f32 { arriba } else { caja[3] + 6.0 * s };
                self.pastilla(rt, s, &txt, (x, y.round()));
            }
        }
    }

    /// Imagen fijada: sombra, imagen con esquinas redondeadas y un filo fino. `m` = margen de la sombra.
    fn fijada(&self, rt: &ID2D1RenderTarget, bmp: &ID2D1Bitmap, iw: f32, ih: f32, m: f32, sd: f32) {
        let r = rect(m, m, m + iw, m + ih);
        let rad = (6.0 * sd).min(iw / 4.0).min(ih / 4.0);
        unsafe {
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.045), None) {
                for i in 0..10 {
                    let e = i as f32 * 1.2 * sd;
                    rt.FillRoundedRectangle(&rr(rect(r.left - e, r.top - e + 2.5 * sd, r.right + e, r.bottom + e + 2.5 * sd), rad + e), &k);
                }
            }
            let Ok(geo) = self.fac.CreateRoundedRectangleGeometry(&rr(r, rad)) else { return };
            let Ok(mask) = geo.cast::<ID2D1Geometry>() else { return };
            let mut lp = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
                geometricMask: ManuallyDrop::new(Some(mask)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: IDENT,
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            rt.PushLayer(&lp, None);
            ManuallyDrop::drop(&mut lp.geometricMask);
            rt.DrawBitmap(bmp, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            rt.PopLayer();
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.22), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad - 0.5), &k, 1.0, None);
            }
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.35), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 0.5), rad + 0.5), &k, 1.0, None);
            }
        }
    }
}

fn glifo(b: Boton) -> &'static str {
    match b {
        Boton::Herr(Herramienta::Flecha) => "\u{E72A}",
        Boton::Herr(Herramienta::Rect) => "\u{E739}",
        Boton::Herr(Herramienta::Texto) => "\u{E8D2}",
        Boton::Herr(Herramienta::Pixelar) => "\u{F0E2}",
        Boton::Herr(Herramienta::Rotulador) => "\u{E70F}",
        Boton::Deshacer => "\u{E7A7}",
        Boton::Copiar => "\u{E8C8}",
        Boton::Guardar => "\u{E74E}",
        Boton::Fijar => "\u{E718}",
        Boton::Cerrar => "\u{E711}",
        Boton::Color(_) => "",
    }
}

fn etiqueta(b: Boton) -> Option<String> {
    Some(match b {
        Boton::Herr(Herramienta::Flecha) => t("Flecha").into(),
        Boton::Herr(Herramienta::Rect) => t("Rectángulo").into(),
        Boton::Herr(Herramienta::Texto) => t("Texto").into(),
        Boton::Herr(Herramienta::Pixelar) => t("Pixelar").into(),
        Boton::Herr(Herramienta::Rotulador) => t("Rotulador").into(),
        Boton::Deshacer => format!("{} · Ctrl+Z", t("Deshacer")),
        Boton::Copiar => format!("{} · Ctrl+C", t("Copiar")),
        Boton::Guardar => format!("{} · Ctrl+S", t("Guardar")),
        Boton::Fijar => t("Fijar en pantalla").into(),
        Boton::Cerrar => format!("{} · Esc", t("Cerrar")),
        Boton::Color(_) => return None,
    })
}

/// Mapa de bits de Direct2D con un búfer BGRA opaco.
fn mapa(rt: &ID2D1RenderTarget, px: &[u8], w: i32, h: i32) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(px.as_ptr() as _), (w * 4) as u32, &props).ok() }
}

/// Render target sobre DC de memoria, en píxeles físicos.
fn rt_dc(fac: &ID2D1Factory) -> Option<ID2D1DCRenderTarget> {
    unsafe {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0, dpiY: 96.0, ..Default::default()
        };
        let rt = fac.CreateDCRenderTarget(&props).ok()?;
        rt.SetDpi(96.0, 96.0);
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Some(rt)
    }
}

/// Pinta con `f` sobre un DIB nuevo de `w`×`h` y devuelve sus píxeles BGRA (premultiplicados).
pub(crate) fn pintar_en(pt: &Pintor, w: i32, h: i32, f: impl FnOnce(&ID2D1RenderTarget)) -> Option<Vec<u8>> {
    let sf = Surface::new(w, h)?;
    let rt = rt_dc(&pt.fac)?;
    unsafe {
        rt.BindDC(sf.dc, &RECT { left: 0, top: 0, right: w, bottom: h }).ok()?;
        rt.BeginDraw();
        f(&rt);
        rt.EndDraw(None, None).ok()?;
        let _ = GdiFlush();
        Some(std::slice::from_raw_parts(sf.bits as *const u8, (w * h * 4) as usize).to_vec())
    }
}

/// La imagen final: la zona `sel` de `base` (ya pixelada) con las anotaciones encima, opaca.
pub(crate) fn componer(pt: &Pintor, base: &[u8], w: i32, h: i32, sel: R, items: &[Anotacion]) -> Option<(Vec<u8>, i32, i32)> {
    let sel = sel.dentro_de(R::new(0, 0, w, h));
    if sel.vacio() { return None; }
    let (cw, ch) = (sel.w(), sel.h());
    let recorte = recortar(base, w as usize, h as usize, sel);
    let mut px = pintar_en(pt, cw, ch, |rt| unsafe {
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        if let Some(b) = mapa(rt, &recorte, cw, ch) { rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, cw as f32, ch as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
        for a in items { pt.anotacion(rt, a, (-sel.l as f32, -sel.t as f32)); }
    })?;
    for p in px.chunks_exact_mut(4) { p[3] = 255; }
    Some((px, cw, ch))
}

/// La imagen con todos los pixelados aplicados.
pub(crate) fn con_pixelado(orig: &[u8], w: i32, h: i32, ed: &Editor) -> Vec<u8> {
    let mut v = orig.to_vec();
    for r in ed.lienzo.pixelados() { pixelar(&mut v, w as usize, h as usize, r, bloque(ed.s)); }
    v
}

/// Escala (DPI / 96) del monitor que contiene el punto (físico).
fn escala_en(p: POINT) -> f32 {
    unsafe {
        let hm = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        dx as f32 / 96.0
    }
}

// ---------------------------------------------------------------- la capa a pantalla completa

mod capa {
    use super::*;

    struct Capa {
        hwnd: HWND,
        ed: Editor,
        orig: Vec<u8>,
        base: Vec<u8>,
        /// Pixelados ya aplicados a `base`.
        hechos: Vec<R>,
        rt: Option<ID2D1HwndRenderTarget>,
        bmp: Option<ID2D1Bitmap>,
        pt: Pintor,
        claro: bool,
        fin: Option<Accion>,
    }

    thread_local! { static CAPA: RefCell<Option<Capa>> = const { RefCell::new(None) }; }

    /// Con la capa (si ya está prestada por un mensaje reentrante, no se hace nada).
    fn con<T>(f: impl FnOnce(&mut Capa) -> T) -> Option<T> { CAPA.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f)) }

    impl Capa {
        /// Pone `base` al día con los pixelados del lienzo (el último se aplica sin rehacer todo).
        fn al_dia(&mut self) {
            let ahora: Vec<R> = self.ed.lienzo.pixelados().collect();
            if ahora == self.hechos { return; }
            let (w, h) = (self.ed.w as usize, self.ed.h as usize);
            if ahora.len() == self.hechos.len() + 1 && ahora.starts_with(&self.hechos) {
                pixelar(&mut self.base, w, h, ahora[ahora.len() - 1], bloque(self.ed.s));
            } else {
                self.base = con_pixelado(&self.orig, self.ed.w, self.ed.h, &self.ed);
            }
            self.hechos = ahora;
            self.bmp = None;
        }

        fn pintar(&mut self) {
            unsafe {
                if self.rt.is_none() {
                    let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, ..Default::default() };
                    let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: self.ed.w as u32, height: self.ed.h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                    self.rt = self.pt.fac.CreateHwndRenderTarget(&props, &hp).ok();
                    if let Some(rt) = &self.rt { rt.SetDpi(96.0, 96.0); rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
                    self.bmp = None;
                }
                let Some(rt) = self.rt.clone() else { return };
                if self.bmp.is_none() { self.bmp = mapa(&rt, &self.base, self.ed.w, self.ed.h); }
                rt.BeginDraw();
                self.pt.editor(&rt, &self.ed, self.bmp.as_ref(), self.claro);
                // Superficie perdida (cambio de tarjeta, bloqueo…): se rehace en el siguiente
                if rt.EndDraw(None, None).is_err() { self.rt = None; self.bmp = None; }
            }
        }
    }

    /// Captura, enseña la capa y espera. Devuelve lo que pidió el usuario con la imagen compuesta.
    pub(super) fn correr() -> Option<Hecho> {
        let (vx, vy, vw, vh) = crate::picker::virtual_screen();
        let orig = crate::compartir::pantalla(vx, vy, vw, vh, |_| {})?;
        let mut cur = POINT::default();
        unsafe { let _ = GetCursorPos(&mut cur); }
        let mut ed = Editor::new(vw, vh, monitores(vx, vy), escala_en(cur), paleta(acento()));
        ed.raton = ((cur.x - vx) as f32, (cur.y - vy) as f32);
        let pt = Pintor::new()?;
        let hwnd = unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let clase = w!("GlassbarAnotar");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_capa), hInstance: hinst, lpszClassName: clase, hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() });
            CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, clase, w!("Glassbar"), WS_POPUP, vx, vy, vw, vh, None, None, Some(hinst), None).ok()?
        };
        CAPA.with(|c| *c.borrow_mut() = Some(Capa {
            hwnd, base: orig.clone(), orig, ed, hechos: Vec::new(), rt: None, bmp: None, pt, claro: crate::popup::light_theme(), fin: None,
        }));
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            let mut msg = MSG::default();
            loop {
                if con(|c| c.fin.is_some()).unwrap_or(true) || !IsWindow(Some(hwnd)).as_bool() { break; }
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() { PostQuitMessage(msg.wParam.0 as i32); break; }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let c = CAPA.with(|c| c.borrow_mut().take())?;
        unsafe { let _ = DestroyWindow(hwnd); }
        let accion = c.fin?;
        if accion == Accion::Cerrar { return None; }
        let (px, w, h) = componer(&c.pt, &c.base, c.ed.w, c.ed.h, c.ed.sel, &c.ed.lienzo.items)?;
        Some(Hecho { accion, px, w, h, x: vx + c.ed.sel.l, y: vy + c.ed.sel.t })
    }

    /// Monitores en coordenadas de la imagen (el principal primero).
    fn monitores(vx: i32, vy: i32) -> Vec<R> {
        unsafe extern "system" fn cada(_: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
            unsafe {
                let r = *r;
                (*(lp.0 as *mut Vec<R>)).push(R::new(r.left, r.top, r.right, r.bottom));
            }
            true.into()
        }
        let mut v: Vec<R> = Vec::new();
        unsafe { let _ = EnumDisplayMonitors(None, None, Some(cada), LPARAM(&mut v as *mut _ as isize)); }
        // El principal (el que contiene el 0,0) primero
        v.sort_by_key(|m| !(m.l <= 0 && m.t <= 0 && m.r > 0 && m.b > 0));
        v.into_iter().map(|m| R::new(m.l - vx, m.t - vy, m.r - vx, m.b - vy)).collect()
    }

    fn punto(lp: LPARAM) -> P { ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32) }

    fn acabar(hwnd: HWND, a: Option<Accion>) {
        if let Some(a) = a {
            con(|c| c.fin = Some(a));
            unsafe { let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }

    unsafe extern "system" fn proc_capa(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            let repintar = || { let _ = InvalidateRect(Some(hwnd), None, false); };
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &mut ps);
                    con(|c| c.pintar());
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_ERASEBKGND => LRESULT(1),
                WM_SETCURSOR => {
                    let cur = con(|c| {
                        let p = c.ed.raton;
                        if c.ed.fase == Fase::Editar && c.ed.sobre_barra(p) { IDC_ARROW }
                        else if c.ed.fase == Fase::Editar && c.ed.herr == Herramienta::Texto && c.ed.sel.contiene(p) { IDC_IBEAM }
                        else { IDC_CROSS }
                    }).unwrap_or(IDC_ARROW);
                    if let Ok(k) = LoadCursorW(None, cur) { SetCursor(Some(k)); }
                    LRESULT(1)
                }
                WM_LBUTTONDOWN => {
                    SetCapture(hwnd);
                    let a = con(|c| { let a = c.ed.abajo(punto(lp)); c.al_dia(); a }).flatten();
                    repintar();
                    acabar(hwnd, a);
                    LRESULT(0)
                }
                WM_MOUSEMOVE => {
                    if con(|c| c.ed.mueve(punto(lp))).unwrap_or(false) { repintar(); }
                    LRESULT(0)
                }
                WM_LBUTTONUP => {
                    let _ = ReleaseCapture();
                    con(|c| { c.ed.arriba(punto(lp)); c.al_dia(); });
                    repintar();
                    LRESULT(0)
                }
                // Clic derecho: como Esc (descarta lo que se está haciendo o cierra)
                WM_RBUTTONUP => {
                    let a = con(|c| c.ed.tecla(vk::ESC, false)).flatten();
                    repintar();
                    acabar(hwnd, a);
                    LRESULT(0)
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let a = con(|c| { let a = c.ed.tecla(wp.0 as u16, ctrl); c.al_dia(); a }).flatten();
                    repintar();
                    acabar(hwnd, a);
                    LRESULT(0)
                }
                WM_CHAR => {
                    if let Some(ch) = char::from_u32(wp.0 as u32) { if con(|c| c.ed.caracter(ch)).unwrap_or(false) { repintar(); } }
                    LRESULT(0)
                }
                // Cambió la disposición de las pantallas: la imagen congelada ya no cuadra
                WM_DISPLAYCHANGE | WM_CLOSE => { acabar(hwnd, Some(Accion::Cerrar)); LRESULT(0) }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}

// ---------------------------------------------------------------- la imagen fijada

mod fijada {
    use super::*;

    struct Fijada {
        hwnd: HWND,
        px: Vec<u8>,
        w: i32,
        h: i32,
        esc: f32,
        /// Escala del monitor (para la sombra y las esquinas).
        sd: f32,
        /// Margen de la sombra alrededor de la imagen.
        m: i32,
        /// Esquina de la imagen en la pantalla.
        pos: (i32, i32),
        rt: Option<ID2D1DCRenderTarget>,
        bmp: Option<ID2D1Bitmap>,
        pt: Pintor,
    }

    thread_local! { static FIJ: RefCell<Option<Fijada>> = const { RefCell::new(None) }; }
    /// Con la ventana (`UpdateLayeredWindow` la mueve y manda `WM_MOVE` mientras se pinta: ese se ignora).
    fn con<T>(f: impl FnOnce(&mut Fijada) -> T) -> Option<T> { FIJ.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f)) }

    impl Fijada {
        fn tam(&self) -> (i32, i32) { ((self.w as f32 * self.esc).round().max(1.0) as i32, (self.h as f32 * self.esc).round().max(1.0) as i32) }

        fn pintar(&mut self) {
            let (iw, ih) = self.tam();
            let (ww, wh) = (iw + 2 * self.m, ih + 2 * self.m);
            let Some(sf) = Surface::new(ww, wh) else { return };
            if self.rt.is_none() { self.rt = rt_dc(&self.pt.fac); self.bmp = None; }
            let Some(rt) = self.rt.clone() else { return };
            unsafe {
                if rt.BindDC(sf.dc, &RECT { left: 0, top: 0, right: ww, bottom: wh }).is_err() { self.rt = None; return; }
                if self.bmp.is_none() { self.bmp = mapa(&rt, &self.px, self.w, self.h); }
                let Some(bmp) = self.bmp.clone() else { return };
                rt.BeginDraw();
                self.pt.fijada(&rt, &bmp, iw as f32, ih as f32, self.m as f32, self.sd);
                if rt.EndDraw(None, None).is_err() { self.rt = None; self.bmp = None; return; }
                let dst = POINT { x: self.pos.0 - self.m, y: self.pos.1 - self.m };
                let size = SIZE { cx: ww, cy: wh };
                let src = POINT::default();
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let pant = GetDC(None);
                let _ = UpdateLayeredWindow(self.hwnd, Some(pant), Some(&dst), Some(&size), Some(sf.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                ReleaseDC(None, pant);
            }
        }

        /// La ventana se movió arrastrándola: la esquina de la imagen va con ella.
        fn seguir(&mut self) {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() { self.pos = (r.left + self.m, r.top + self.m); }
        }
    }

    /// Abre la imagen fijada con su esquina en (`x`, `y`) y la atiende hasta que se cierre (bloquea el hilo).
    pub(super) fn abrir(px: Vec<u8>, w: i32, h: i32, x: i32, y: i32) {
        let Some(pt) = Pintor::new() else { return };
        let sd = escala_en(POINT { x, y });
        let m = (16.0 * sd).round() as i32;
        let Some(hwnd) = (unsafe {
            let Ok(hm) = GetModuleHandleW(None) else { return };
            let hinst: HINSTANCE = hm.into();
            let clase = w!("GlassbarFijada");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc_fijada), hInstance: hinst, lpszClassName: clase, hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(), ..Default::default() });
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, clase, w!("Glassbar"), WS_POPUP, x - m, y - m, 1, 1, None, None, Some(hinst), None).ok()
        }) else { return };
        FIJ.with(|c| *c.borrow_mut() = Some(Fijada { hwnd, px, w, h, esc: 1.0, sd, m, pos: (x, y), rt: None, bmp: None, pt }));
        con(|f| f.pintar());
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        FIJ.with(|c| c.borrow_mut().take());
    }

    unsafe extern "system" fn proc_fijada(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                // Se arrastra desde cualquier punto de la imagen
                WM_NCHITTEST => LRESULT(HTCAPTION as isize),
                WM_NCLBUTTONDBLCLK | WM_LBUTTONDBLCLK => { let _ = DestroyWindow(hwnd); LRESULT(0) }
                WM_MOVE => { con(|f| f.seguir()); LRESULT(0) }
                WM_MOUSEWHEEL => {
                    let muescas = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / WHEEL_DELTA as f32;
                    let cursor = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                    con(|f| {
                        f.seguir();
                        let e1 = escala_rueda(f.esc, muescas, f.w as u32, f.h as u32);
                        if (e1 - f.esc).abs() > 1e-4 {
                            f.pos = ancla(f.pos, cursor, f.esc, e1);
                            f.esc = e1;
                            f.pintar();
                        }
                    });
                    LRESULT(0)
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    match (wp.0 as u16, ctrl) {
                        (vk::ESC, _) => { let _ = DestroyWindow(hwnd); }
                        (vk::C, true) => {
                            if let Some((px, w, h)) = con(|f| (f.px.clone(), f.w, f.h)) {
                                crate::compartir::copiar(w, h, &px);
                                crate::live::nota("\u{E8C8}", t("Captura copiada"));
                            }
                        }
                        _ => {}
                    }
                    LRESULT(0)
                }
                WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}
