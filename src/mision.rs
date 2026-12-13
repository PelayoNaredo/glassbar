//! Mission Control: todas las ventanas a la vista. Con su atajo (Ctrl+Win+↑ de fábrica) sale una capa a
//! pantalla completa en el monitor del ratón: el fondo de escritorio se funde encima de todo, con un velo
//! oscuro, y cada ventana abierta viaja desde su sitio hasta su hueco en una rejilla (miniaturas en vivo
//! de `DwmRegisterThumbnail`: las compone Windows). Arriba, los escritorios virtuales: clic en uno para
//! ir a él, «+» para crear otro. Clic en una ventana: vuelve todo a su sitio y esa queda delante. Esc,
//! clic en el fondo o el atajo otra vez: todo vuelve a su sitio sin cambiar nada.
//!
//! Lo que se decide (dónde va cada miniatura) está en `rejilla`, sin ventanas, y tiene pruebas.

use std::cell::RefCell;
use std::time::Instant;
use windows::core::{w, Interface};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;
use crate::{desk, i18n, popup, sys};

/// (x, y, ancho, alto)
pub type Caja = [f32; 4];

/// Cuánto tarda en abrirse o cerrarse (s).
const DURA: f32 = 0.30;
/// Como mucho tantas ventanas.
const MAX: usize = 36;
/// Alto de la franja de los escritorios y márgenes (DIP).
const FRANJA: f32 = 64.0;
const MARGEN: f32 = 48.0;
const HUECO: f32 = 28.0;
/// Sitio bajo cada miniatura para su título (DIP).
const TITULO: f32 = 30.0;
const T_ANIM: usize = 1;
const T_PRUEBA: usize = 2;

// ---------------------------------------------------------------- dónde va cada una

/// Coloca ventanas de tamaño real `tam` (ancho, alto) en `area`: prueba cada número de filas y se queda
/// con el que deja las miniaturas más grandes (nunca más que la ventana de verdad). Cada una va centrada
/// en su celda, y la última fila, si tiene menos, centrada en el ancho. `pie`: hueco bajo cada una.
pub fn rejilla(tam: &[(f32, f32)], area: Caja, hueco: f32, pie: f32) -> Vec<Caja> {
    let n = tam.len();
    if n == 0 { return Vec::new(); }
    let celda = |filas: usize| {
        let cols = n.div_ceil(filas);
        let cw = (area[2] - hueco * (cols as f32 - 1.0)) / cols as f32;
        let ch = (area[3] - hueco * (filas as f32 - 1.0)) / filas as f32 - pie;
        (cols, cw.max(1.0), ch.max(1.0))
    };
    let escala = |(w, h): (f32, f32), cw: f32, ch: f32| (cw / w.max(1.0)).min(ch / h.max(1.0)).min(1.0);
    let mut mejor = (1usize, f32::MIN);
    for filas in 1..=n {
        let (_, cw, ch) = celda(filas);
        let total: f32 = tam.iter().map(|&t| { let k = escala(t, cw, ch); k * k * t.0 * t.1 }).sum();
        if total > mejor.1 * 1.0001 { mejor = (filas, total); }
    }
    let filas = mejor.0;
    let (cols, cw, ch) = celda(filas);
    let alto_total = filas as f32 * (ch + pie) + hueco * (filas as f32 - 1.0);
    let y0 = area[1] + (area[3] - alto_total) / 2.0;
    tam.iter().enumerate().map(|(i, &t)| {
        let (f, c) = (i / cols, i % cols);
        let en_fila = if f == filas - 1 { n - f * cols } else { cols };
        let ancho_fila = en_fila as f32 * cw + hueco * (en_fila as f32 - 1.0);
        let x0 = area[0] + (area[2] - ancho_fila) / 2.0;
        let k = escala(t, cw, ch);
        let (w, h) = (t.0 * k, t.1 * k);
        let (cx, cy) = (x0 + c as f32 * (cw + hueco) + cw / 2.0, y0 + f as f32 * (ch + pie + hueco) + ch / 2.0);
        [cx - w / 2.0, cy - h / 2.0, w, h]
    }).collect()
}

/// Suave al llegar (y al irse, al revés).
fn suave(p: f32) -> f32 { let q = 1.0 - p.clamp(0.0, 1.0); 1.0 - q * q * q }

fn mezcla(a: Caja, b: Caja, k: f32) -> Caja { [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, a[3] + (b[3] - a[3]) * k] }

// ---------------------------------------------------------------- estado

struct Vent {
    hwnd: HWND,
    titulo: String,
    id: Option<isize>,
    /// Recorte de la miniatura (sin el borde invisible de Windows 11)
    src: Option<RECT>,
    /// Dónde está la ventana y adónde va (píxeles de la capa)
    desde: Caja,
    hasta: Caja,
}

/// Qué hacer al terminar de cerrarse.
#[derive(Clone, Copy, PartialEq)]
enum Luego { Nada, Activar(isize), Escritorio(i32), Nuevo }

struct Mc {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    s: f32,
    /// Tamaño de la capa (px)
    tam: (f32, f32),
    vents: Vec<Vent>,
    escritorios: Vec<(String, bool)>,
    /// Caja de cada chip de escritorio y la del «+» (DIP)
    chips: Vec<Caja>,
    /// Avance 0..1 y hacia dónde va
    p: f32,
    abriendo: bool,
    ultimo: Instant,
    luego: Luego,
    hover: Option<usize>,
    hover_chip: Option<usize>,
    fondo: Option<ID2D1Bitmap>,
    texto: Option<(IDWriteTextFormat, IDWriteTextFormat)>,
    dw: Option<IDWriteFactory>,
}

static PRUEBA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static PASO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! { static MC: RefCell<Option<Mc>> = const { RefCell::new(None) }; }

fn con<R>(f: impl FnOnce(&mut Mc) -> R) -> Option<R> { MC.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

/// ¿Está a la vista?
pub fn abierto() -> bool { con(|_| ()).is_some() }

/// El atajo: abre, o cierra si ya estaba.
pub fn alternar() { if abierto() { cerrar(Luego::Nada); } else { abrir(); } }

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(c: Caja) -> D2D_RECT_F { D2D_RECT_F { left: c[0], top: c[1], right: c[0] + c[2], bottom: c[1] + c[3] } }

/// Rectángulo visible de una ventana (sin su borde invisible) y el recorte de su miniatura.
fn marco(h: HWND, id: isize) -> (RECT, Option<RECT>) {
    unsafe {
        let (mut wr, mut ef) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(h, &mut wr);
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut ef as *mut _ as _, size_of::<RECT>() as u32).is_err() { ef = wr; }
        let Ok(sz) = DwmQueryThumbnailSourceSize(id) else { return (ef, None) };
        let (ww, wh) = ((wr.right - wr.left).max(1) as f32, (wr.bottom - wr.top).max(1) as f32);
        let (kx, ky) = (sz.cx as f32 / ww, sz.cy as f32 / wh);
        let c = RECT { left: ((ef.left - wr.left) as f32 * kx) as i32, top: ((ef.top - wr.top) as f32 * ky) as i32, right: ((ef.right - wr.left) as f32 * kx) as i32, bottom: ((ef.bottom - wr.top) as f32 * ky) as i32 };
        let ok = c.left >= 0 && c.top >= 0 && c.right <= sz.cx && c.bottom <= sz.cy && c.right - c.left > 40 && c.bottom - c.top > 40;
        (ef, ok.then_some(c))
    }
}

fn abrir() {
    if crate::profiles::presenting() { return; }
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(hm, &mut mi).as_bool() { return; }
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let s = dx as f32 / 96.0;
        let m = mi.rcMonitor;
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let clase = w!("GlassbarMissionControl");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, clase, w!("Mission Control"), WS_POPUP,
            m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, Some(hinst.into()), None) else { return };
        let tam = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
        // Las ventanas, de la de delante a la de atrás (sin las minimizadas: no tienen imagen)
        let mut vents = Vec::new();
        for v in sys::app_windows().into_iter().filter(|v| !IsIconic(*v).as_bool()).take(MAX) {
            let Ok(id) = DwmRegisterThumbnail(h, v) else { continue };
            let (r, src) = marco(v, id);
            if r.right - r.left < 60 || r.bottom - r.top < 40 { let _ = DwmUnregisterThumbnail(id); continue; }
            let desde = [(r.left - m.left) as f32, (r.top - m.top) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
            vents.push(Vent { hwnd: v, titulo: crate::search_extra::win_title(v), id: Some(id), src, desde, hasta: desde });
        }
        // Rejilla en lo que queda bajo la franja de escritorios
        let area = [MARGEN * s, (FRANJA + MARGEN * 0.6) * s, tam.0 - 2.0 * MARGEN * s, tam.1 - (FRANJA + MARGEN * 1.4) * s];
        let tams: Vec<(f32, f32)> = vents.iter().map(|v| (v.desde[2], v.desde[3])).collect();
        for (v, c) in vents.iter_mut().zip(rejilla(&tams, area, HUECO * s, TITULO * s)) { v.hasta = c; }
        let gpu = desk::make_target_s(h, s);
        let dw: Option<IDWriteFactory> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();
        let texto = dw.as_ref().and_then(|dw| {
            let f = |t: f32, peso| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(w!("Segoe UI Variable Display"), None, peso, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            Some((f(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?, f(12.5, DWRITE_FONT_WEIGHT_MEDIUM)?))
        });
        let escritorios = crate::live::escritorios();
        let chips = chips(&escritorios, tam.0 / s);
        MC.with(|c| *c.borrow_mut() = Some(Mc {
            hwnd: h, gpu, s, tam, vents, escritorios, chips, p: 0.0, abriendo: true, ultimo: Instant::now(),
            luego: Luego::Nada, hover: None, hover_chip: None, fondo: None, texto, dw,
        }));
        // Primer fotograma (todo transparente y cada miniatura encima de su ventana) antes de enseñarla
        con(|mc| { if let Some(g) = &mc.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { mc.fondo = crate::fondo::under_rt(&rt, s, Some(h)).map(|b| b.0); } } pintar(mc); });
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
        SetTimer(Some(h), T_ANIM, 8, None);
    }
}

/// Chips de los escritorios (y el «+») centrados arriba (DIP).
fn chips(esc: &[(String, bool)], ancho: f32) -> Vec<Caja> {
    let (w, h, hueco) = (150.0f32, 34.0f32, 10.0f32);
    let n = esc.len() + 1;
    let anchos: Vec<f32> = (0..n).map(|i| if i + 1 == n { h } else { w }).collect();
    let total: f32 = anchos.iter().sum::<f32>() + hueco * (n as f32 - 1.0);
    let mut x = (ancho - total) / 2.0;
    anchos.iter().map(|&a| { let c = [x, (FRANJA - h) / 2.0 + 8.0, a, h]; x += a + hueco; c }).collect()
}

/// Empieza a cerrarse (todo vuelve a su sitio) y, al acabar, hace `luego`.
fn cerrar(luego: Luego) {
    con(|mc| {
        if !mc.abriendo { return; }
        mc.abriendo = false;
        mc.luego = luego;
        // La que se elige, encima de las demás al volver
        if let Luego::Activar(h) = luego {
            if let Some(i) = mc.vents.iter().position(|v| v.hwnd.0 as isize == h) {
                let v = mc.vents.remove(i);
                if let Some(id) = v.id { unsafe { let _ = DwmUnregisterThumbnail(id); } }
                let id = unsafe { DwmRegisterThumbnail(mc.hwnd, v.hwnd).ok() };
                mc.vents.push(Vent { id, ..v });
            }
        }
        mc.hover = None;
        mc.hover_chip = None;
        mc.ultimo = Instant::now();
        unsafe { SetTimer(Some(mc.hwnd), T_ANIM, 8, None); }
    });
}

/// Ya cerrada: fuera la capa y sus miniaturas, y lo que se pidió.
fn terminar() {
    let Some(mc) = MC.with(|c| c.borrow_mut().take()) else { return };
    unsafe {
        for v in &mc.vents { if let Some(id) = v.id { let _ = DwmUnregisterThumbnail(id); } }
        let _ = DestroyWindow(mc.hwnd);
    }
    match mc.luego {
        Luego::Nada => {}
        Luego::Activar(h) => sys::activate(HWND(h as _)),
        Luego::Escritorio(d) => {
            let vk = if d < 0 { VK_LEFT } else { VK_RIGHT };
            for _ in 0..d.unsigned_abs().min(20) { teclas(&[VK_CONTROL, VK_LWIN, vk]); }
        }
        Luego::Nuevo => teclas(&[VK_CONTROL, VK_LWIN, VK_D]),
    }
}

/// Pasa al escritorio virtual de al lado (`-1` = el de la izquierda).
pub fn escritorio(d: i32) { teclas(&[VK_CONTROL, VK_LWIN, if d < 0 { VK_LEFT } else { VK_RIGHT }]); }

/// Pulsa una combinación (las teclas en orden y se sueltan al revés): así cambia Windows de escritorio.
fn teclas(vk: &[VIRTUAL_KEY]) {
    let ev = |k: VIRTUAL_KEY, arriba: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
        wVk: k, dwFlags: if arriba { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if matches!(k, VK_LEFT | VK_RIGHT | VK_LWIN) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
        ..Default::default() } } };
    let mut v: Vec<INPUT> = vk.iter().map(|k| ev(*k, false)).collect();
    v.extend(vk.iter().rev().map(|k| ev(*k, true)));
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

impl Mc {
    fn k(&self) -> f32 { suave(self.p) }
    /// Caja de una miniatura ahora (px).
    fn caja(&self, v: &Vent) -> Caja { mezcla(v.desde, v.hasta, self.k()) }

    fn avanzar(&mut self) -> bool {
        let ahora = Instant::now();
        let dt = crate::card::paso(ahora.duration_since(self.ultimo).as_secs_f32().min(0.05));
        self.ultimo = ahora;
        let dur = if crate::deskv3::reduced() { 0.001 } else { DURA };
        let antes = self.p;
        self.p = if self.abriendo { (self.p + dt / dur).min(1.0) } else { (self.p - dt / dur).max(0.0) };
        self.p != antes
    }

    fn sobre(&self, x: f32, y: f32) -> (Option<usize>, Option<usize>) {
        let ven = self.vents.iter().rposition(|v| { let c = self.caja(v); x >= c[0] && x <= c[0] + c[2] && y >= c[1] && y <= c[1] + c[3] });
        let (dx, dy) = (x / self.s, y / self.s);
        let chip = self.chips.iter().position(|c| dx >= c[0] && dx <= c[0] + c[2] && dy >= c[1] && dy <= c[1] + c[3]);
        (ven, chip)
    }
}

fn pintar(mc: &mut Mc) {
    let s = mc.s;
    let k = mc.k();
    let Some(g) = mc.gpu.clone() else { return };
    let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() else { return };
    let (w, h) = (mc.tam.0 / s, mc.tam.1 / s);
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        // El fondo de escritorio se funde encima de todo, con un velo oscuro
        let full = rect([0.0, 0.0, w, h]);
        match &mc.fondo {
            Some(b) => rt.DrawBitmap(b, Some(&full), k, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            None => if let Ok(br) = rt.CreateSolidColorBrush(&rgba(0.08, 0.08, 0.10, k), None) { rt.FillRectangle(&full, &br); },
        }
        if let Ok(br) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.38 * k), None) { rt.FillRectangle(&full, &br); }
        let brocha = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        // Escritorios: bajan un poco mientras se funden
        let baja = (1.0 - k) * -14.0;
        if let Some((f_chip, f_tit)) = &mc.texto {
            for (i, c) in mc.chips.iter().enumerate() {
                let c = [c[0], c[1] + baja, c[2], c[3]];
                let actual = mc.escritorios.get(i).is_some_and(|e| e.1);
                let enc = mc.hover_chip == Some(i);
                let fondo = if actual { 0.30 } else if enc { 0.22 } else { 0.12 };
                let rr = D2D1_ROUNDED_RECT { rect: rect(c), radiusX: c[3] / 2.0, radiusY: c[3] / 2.0 };
                if let Some(b) = brocha(rgba(1.0, 1.0, 1.0, fondo * k)) { rt.FillRoundedRectangle(&rr, &b); }
                if actual { if let Some(b) = brocha(rgba(1.0, 1.0, 1.0, 0.35 * k)) { rt.DrawRoundedRectangle(&rr, &b, 1.0, None); } }
                let t = mc.escritorios.get(i).map(|e| e.0.clone()).unwrap_or_else(|| "+".into());
                let wide: Vec<u16> = t.encode_utf16().collect();
                if let Some(b) = brocha(rgba(1.0, 1.0, 1.0, 0.95 * k)) {
                    rt.DrawText(&wide, f_chip, &rect([c[0] + 10.0, c[1], (c[2] - 20.0).max(10.0), c[3]]), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
            // Bajo la ventana de debajo del ratón: un filo claro y su título
            if let Some(v) = mc.hover.and_then(|i| mc.vents.get(i)) {
                let c = mc.caja(v);
                let c = [c[0] / s, c[1] / s, c[2] / s, c[3] / s];
                let filo = D2D1_ROUNDED_RECT { rect: rect([c[0] - 5.0, c[1] - 5.0, c[2] + 10.0, c[3] + 10.0]), radiusX: 10.0, radiusY: 10.0 };
                if let Some(b) = brocha(rgba(1.0, 1.0, 1.0, 0.85 * k)) { rt.DrawRoundedRectangle(&filo, &b, 2.5, None); }
                let t: Vec<u16> = (if v.titulo.trim().is_empty() { i18n::t("Sin título").to_string() } else { v.titulo.clone() }).encode_utf16().collect();
                let tw = (c[2] + 40.0).max(160.0);
                let tr = [c[0] + c[2] / 2.0 - tw / 2.0, c[1] + c[3] + 10.0, tw, 24.0];
                if let Some(Ok(lay)) = mc.dw.as_ref().map(|dw| dw.CreateTextLayout(&t, f_tit, tw, 24.0)) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = lay.GetMetrics(&mut m);
                    let pw = (m.width + 22.0).min(tw);
                    let pill = D2D1_ROUNDED_RECT { rect: rect([tr[0] + (tw - pw) / 2.0, tr[1], pw, tr[3]]), radiusX: 12.0, radiusY: 12.0 };
                    if let Some(b) = brocha(rgba(0.10, 0.10, 0.12, 0.78 * k)) { rt.FillRoundedRectangle(&pill, &b); }
                    if let Some(b) = brocha(rgba(1.0, 1.0, 1.0, 0.95 * k)) { rt.DrawTextLayout(Vector2 { X: tr[0], Y: tr[1] }, &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE); }
                }
            }
        }
        if rt.EndDraw(None, None).is_err() || g.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { mc.gpu = None; }
        // Las miniaturas, en el mismo fotograma
        for v in &mc.vents {
            let Some(id) = v.id else { continue };
            let c = mc.caja(v);
            let mut pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: c[0].round() as i32, top: c[1].round() as i32, right: (c[0] + c[2]).round() as i32, bottom: (c[1] + c[3]).round() as i32 },
                opacity: 255, fVisible: true.into(), fSourceClientAreaOnly: false.into(), ..Default::default()
            };
            if let Some(src) = v.src { pr.dwFlags |= DWM_TNP_RECTSOURCE; pr.rcSource = src; }
            let _ = DwmUpdateThumbnailProperties(id, &pr);
        }
    }
}

fn redibujar() { con(pintar); }

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_TIMER if wp.0 == T_ANIM => {
            let estado = con(|mc| { let mov = mc.avanzar(); pintar(mc); (mov, mc.abriendo, mc.p) });
            match estado {
                Some((_, false, p)) if p <= 0.0 => terminar(),
                Some((false, true, _)) => unsafe { let _ = KillTimer(Some(h), T_ANIM); },
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_PRUEBA => {
            // Prueba: el ratón sobre la primera ventana y, a la siguiente, cerrar
            let primera = !PASO.swap(true, std::sync::atomic::Ordering::Relaxed);
            let paso = primera && con(|mc| { if !mc.vents.is_empty() { mc.hover = Some(0); } }).is_some();
            if paso { redibujar(); } else { unsafe { let _ = KillTimer(Some(h), T_PRUEBA); } cerrar(Luego::Nada); }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            if PRUEBA.load(std::sync::atomic::Ordering::Relaxed) { return LRESULT(0); }
            let cambio = con(|mc| {
                if !mc.abriendo || mc.p < 1.0 { return false; }
                let (v, c) = mc.sobre(x, y);
                let cambio = v != mc.hover || c != mc.hover_chip;
                mc.hover = v; mc.hover_chip = c;
                cambio
            }).unwrap_or(false);
            if cambio { redibujar(); }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            let que = con(|mc| {
                let (v, c) = mc.sobre(x, y);
                if let Some(i) = v { return Luego::Activar(mc.vents[i].hwnd.0 as isize); }
                if let Some(i) = c {
                    if i >= mc.escritorios.len() { return Luego::Nuevo; }
                    let actual = mc.escritorios.iter().position(|e| e.1).unwrap_or(0);
                    return if i == actual { Luego::Nada } else { Luego::Escritorio(i as i32 - actual as i32) };
                }
                Luego::Nada
            }).unwrap_or(Luego::Nada);
            cerrar(que);
            LRESULT(0)
        }
        WM_RBUTTONUP => { cerrar(Luego::Nada); LRESULT(0) }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => cerrar(Luego::Nada),
                VK_RETURN => { let h = con(|mc| mc.hover.map(|i| mc.vents[i].hwnd.0 as isize)).flatten(); cerrar(h.map(Luego::Activar).unwrap_or(Luego::Nada)); }
                k @ (VK_LEFT | VK_RIGHT | VK_TAB) => {
                    con(|mc| {
                        let n = mc.vents.len();
                        if n == 0 { return; }
                        let atras = k == VK_LEFT || (k == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                        mc.hover = Some(match mc.hover { None => 0, Some(i) if atras => (i + n - 1) % n, Some(i) => (i + 1) % n });
                    });
                    redibujar();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && !PRUEBA.load(std::sync::atomic::Ordering::Relaxed) => { cerrar(Luego::Nada); LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// `MACBAR_MISIONTEST=1`: abre Mission Control, a los 2,5 s pone el ratón (de mentira) sobre una ventana
/// y a los 4,5 s se cierra; sale al terminar. No toca el ratón ni el teclado de verdad.
pub fn prueba() {
    // (lanzada desde una consola no puede ponerse delante: perder el foco no la cierra)
    PRUEBA.store(true, std::sync::atomic::Ordering::Relaxed);
    abrir();
    let Some(h) = con(|mc| mc.hwnd) else { return };
    unsafe {
        SetTimer(Some(h), T_PRUEBA, 2500, None);
        let mut msg = MSG::default();
        while abierto() && GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_rejilla_no_se_sale_ni_se_pisa_ni_agranda() {
        let area = [0.0, 0.0, 1920.0, 1000.0];
        for n in 1..=20 {
            let tam: Vec<(f32, f32)> = (0..n).map(|i| if i % 3 == 0 { (1600.0, 900.0) } else if i % 3 == 1 { (800.0, 1000.0) } else { (300.0, 200.0) }).collect();
            let r = rejilla(&tam, area, 20.0, 30.0);
            assert_eq!(r.len(), n);
            for (i, c) in r.iter().enumerate() {
                assert!(c[0] >= -0.01 && c[1] >= -0.01 && c[0] + c[2] <= 1920.01 && c[1] + c[3] <= 1000.01, "n={n} {i} sale: {c:?}");
                assert!(c[2] <= tam[i].0 + 0.01 && c[3] <= tam[i].1 + 0.01, "n={n} {i} agranda");
                // Misma proporción
                assert!((c[2] / c[3] - tam[i].0 / tam[i].1).abs() < 0.01);
                for d in &r[..i] {
                    let pisa = c[0] < d[0] + d[2] && d[0] < c[0] + c[2] && c[1] < d[1] + d[3] + 30.0 && d[1] < c[1] + c[3] + 30.0;
                    assert!(!pisa, "n={n}: {c:?} pisa {d:?} (o su título)");
                }
            }
        }
    }

    #[test]
    fn la_rejilla_elige_bien_las_filas() {
        // Cuatro ventanas anchas en una pantalla ancha: dos filas de dos
        let r = rejilla(&[(1600.0, 900.0); 4], [0.0, 0.0, 1920.0, 1080.0], 20.0, 0.0);
        let filas: std::collections::BTreeSet<i32> = r.iter().map(|c| c[1] as i32).collect();
        assert_eq!(filas.len(), 2);
        // Una sola: centrada y sin agrandar
        let r = rejilla(&[(400.0, 300.0)], [0.0, 0.0, 1000.0, 800.0], 20.0, 0.0);
        assert_eq!(r[0], [300.0, 250.0, 400.0, 300.0]);
        // La última fila, centrada
        let r = rejilla(&[(1000.0, 1000.0); 3], [0.0, 0.0, 1000.0, 1000.0], 0.0, 0.0);
        if r[2][1] > r[0][1] { assert!((r[2][0] + r[2][2] / 2.0 - 500.0).abs() < 0.5); }
    }
}
