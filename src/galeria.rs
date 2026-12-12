//! Galería de widgets: una ventana con una tarjeta por widget (su vista previa, su nombre y si está
//! puesto). Clic: lo pone o lo quita. Arrastrar una tarjeta fuera de la ventana y soltarla: el widget
//! aparece en ese sitio del escritorio (en la rejilla, sin pisar a otro).
//!
//! Las vistas previas son imágenes con los datos de la demo (sin nada personal): las pinta otra copia de
//! Glassbar en el modo `MACBAR_WIDGETSHOT_GALERIA` la primera vez que se abre (por versión, idioma y
//! tema) y quedan guardadas en `%APPDATA%\glassbar\galeria`. Mientras se preparan, cada tarjeta lo dice.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::{desk, i18n, popup, profiles, sys};

/// Medidas (DIP): ventana, cabecera, márgenes, columnas y tarjeta.
const ANCHO: f32 = 880.0;
const ALTO: f32 = 640.0;
const CABECERA: f32 = 76.0;
const MARGEN: f32 = 24.0;
const COLS: usize = 4;
const HUECO: f32 = 16.0;
const VISTA: f32 = 124.0;
const PIE: f32 = 52.0;
/// Las vistas previas ya están (las avisa el hilo que espera a la copia que las pinta).
const WM_LISTAS: u32 = WM_APP + 41;

struct Gal {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    s: f32,
    light: bool,
    _dw: Option<IDWriteFactory>,
    fmt: Option<(IDWriteTextFormat, IDWriteTextFormat, IDWriteTextFormat)>,
    vistas: Vec<Option<ID2D1Bitmap>>,
    scroll: f32,
    hover: Option<usize>,
    cerrar_hover: bool,
    /// Tarjeta pulsada (y dónde, px de la ventana) y si ya se está arrastrando
    abajo: Option<(usize, i32, i32)>,
    arrastrando: bool,
}

thread_local! { static G: RefCell<Option<Gal>> = const { RefCell::new(None) }; }
static HWND_G: AtomicIsize = AtomicIsize::new(0);
static PREPARANDO: AtomicBool = AtomicBool::new(false);

fn con<R>(f: impl FnOnce(&mut Gal) -> R) -> Option<R> { G.with(|g| g.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(l: f32, t: f32, w: f32, h: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: l + w, bottom: t + h } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }

/// Carpeta de las vistas previas de esta versión, idioma y tema.
fn carpeta(light: bool) -> String {
    format!("{}\\galeria\\{}-{}-{}", sys::config_dir(), env!("CARGO_PKG_VERSION"), i18n::codigo(), if light { "claro" } else { "oscuro" })
}

/// Caja de la tarjeta `i` (DIP, sin el desplazamiento).
fn tarjeta(i: usize) -> D2D_RECT_F {
    let w = (ANCHO - 2.0 * MARGEN - HUECO * (COLS as f32 - 1.0)) / COLS as f32;
    let (f, c) = (i / COLS, i % COLS);
    rect(MARGEN + c as f32 * (w + HUECO), CABECERA + f as f32 * (VISTA + PIE + HUECO), w, VISTA + PIE)
}

fn alto_contenido() -> f32 { let n = desk::ALL.len(); CABECERA + n.div_ceil(COLS) as f32 * (VISTA + PIE + HUECO) + MARGEN }

/// Botón de cerrar (DIP).
fn boton_cerrar() -> D2D_RECT_F { rect(ANCHO - MARGEN - 28.0, 22.0, 28.0, 28.0) }

/// Abre la galería (o la trae delante si ya estaba).
pub fn abrir() {
    if let Some(h) = con(|g| g.hwnd) { unsafe { let _ = SetForegroundWindow(h); } return; }
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let s = dx as f32 / 96.0;
        let (w, h) = ((ANCHO * s) as i32, (ALTO * s) as i32);
        let wa = mi.rcWork;
        let (x, y) = (wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2);
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let clase = w!("GlassbarWidgetGallery");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, clase, &HSTRING::from(i18n::t("Galería de widgets")), WS_POPUP, x, y, w, h, None, None, Some(hinst.into()), None) else { return };
        let light = popup::light_theme();
        let dark: i32 = (!light) as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let dw: Option<IDWriteFactory> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();
        let fmt = dw.as_ref().and_then(|dw| {
            let f = |t: f32, peso, centro: bool| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(w!("Segoe UI Variable Display"), None, peso, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if centro { let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER); }
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            Some((f(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?, f(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?, f(12.0, DWRITE_FONT_WEIGHT_NORMAL, false)?))
        });
        let gpu = desk::make_target_s(hwnd, s);
        G.with(|g| *g.borrow_mut() = Some(Gal { hwnd, gpu, s, light, _dw: dw, fmt, vistas: Vec::new(), scroll: 0.0, hover: None, cerrar_hover: false, abajo: None, arrastrando: false }));
        HWND_G.store(hwnd.0 as isize, Ordering::Relaxed);
        cargar();
        con(pintar);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Lee las vistas previas que haya; si faltan, las encarga (una vez) a otra copia de Glassbar.
fn cargar() {
    let Some((light, rt)) = con(|g| (g.light, g.gpu.as_ref().and_then(|p| p.dc.cast::<ID2D1RenderTarget>().ok()))) else { return };
    let dir = carpeta(light);
    let listo = std::path::Path::new(&format!("{dir}\\listo")).exists();
    let vistas: Vec<Option<ID2D1Bitmap>> = desk::ALL.iter().map(|k| rt.as_ref().and_then(|rt| png(rt, &format!("{dir}\\{}.png", k.key())))).collect();
    con(|g| g.vistas = vistas);
    if listo || PREPARANDO.swap(true, Ordering::Relaxed) { return; }
    let _ = std::fs::create_dir_all(&dir);
    std::thread::spawn(move || {
        if let Ok(exe) = std::env::current_exe() {
            use std::os::windows::process::CommandExt;
            let hijo = std::process::Command::new(exe)
                .env("MACBAR_WIDGETSHOT", &dir).env("MACBAR_WIDGETSHOT_GALERIA", "1").env("MACBAR_DEMO", "1")
                .env("MACBAR_WIDGETSHOT_IDIOMA", i18n::codigo()).env("MACBAR_WIDGETSHOT_ESTILO", "tarjeta")
                .env("MACBAR_WIDGETSHOT_TINTA", if light { "oscura" } else { "clara" })
                .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).spawn();
            if let Ok(mut h) = hijo { let _ = h.wait(); }
        }
        PREPARANDO.store(false, Ordering::Relaxed);
        let h = HWND_G.load(Ordering::Relaxed);
        if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_LISTAS, WPARAM(0), LPARAM(0)); } }
    });
}

/// Una imagen PNG como mapa de bits de Direct2D.
fn png(rt: &ID2D1RenderTarget, path: &str) -> Option<ID2D1Bitmap> {
    if !std::path::Path::new(path).exists() { return None; }
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad).ok()?;
        let src: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        cv.GetSize(&mut w, &mut h).ok()?;
        let mut px = vec![0u8; (w * h * 4) as usize];
        cv.CopyPixels(std::ptr::null(), w * 4, &mut px).ok()?;
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &bp).ok()
    }
}

fn pintar(g: &mut Gal) {
    let Some(gpu) = g.gpu.clone() else { return };
    let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { return };
    let Some((f_tit, f_nom, f_pie)) = g.fmt.clone() else { return };
    let tinta = |a: f32| popup::ink_color(if g.light { 1.0 } else { 0.0 }, a);
    let br = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None).ok() };
    let texto = |t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
        let w: Vec<u16> = t.encode_utf16().collect();
        if let Some(b) = br(c) { unsafe { rt.DrawText(&w, f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); } }
    };
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&if g.light { rgba(0.955, 0.955, 0.965, 1.0) } else { rgba(0.115, 0.115, 0.13, 1.0) }));
        // Tarjetas (se desplazan bajo la cabecera)
        rt.PushAxisAlignedClip(&rect(0.0, CABECERA - 8.0, ANCHO, ALTO - CABECERA + 8.0), D2D1_ANTIALIAS_MODE_ALIASED);
        for (i, k) in desk::ALL.iter().enumerate() {
            let mut c = tarjeta(i);
            c.top -= g.scroll; c.bottom -= g.scroll;
            if c.bottom < CABECERA - 8.0 || c.top > ALTO { continue; }
            let enc = g.hover == Some(i);
            let pulsada = g.abajo.is_some_and(|a| a.0 == i);
            if let Some(b) = br(tinta(if pulsada { 0.12 } else if enc { 0.085 } else { 0.05 })) { rt.FillRoundedRectangle(&rr(c, 14.0), &b); }
            // Vista previa encajada en su hueco
            let caja = rect(c.left + 10.0, c.top + 10.0, c.right - c.left - 20.0, VISTA - 14.0);
            match g.vistas.get(i).cloned().flatten() {
                Some(bm) => {
                    let sz = bm.GetSize();
                    let k_ = ((caja.right - caja.left) / sz.width).min((caja.bottom - caja.top) / sz.height);
                    let (w, h) = (sz.width * k_, sz.height * k_);
                    let (x, y) = ((caja.left + caja.right - w) / 2.0, (caja.top + caja.bottom - h) / 2.0);
                    rt.DrawBitmap(&bm, Some(&rect(x, y, w, h)), if g.arrastrando && pulsada { 0.5 } else { 1.0 }, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                None => {
                    if let Some(b) = br(tinta(0.05)) { rt.FillRoundedRectangle(&rr(caja, 10.0), &b); }
                    let t = if PREPARANDO.load(Ordering::Relaxed) { i18n::t("Preparando vista previa…") } else { i18n::t("Sin vista previa") };
                    let mut fc = caja; fc.left += 8.0; fc.right -= 8.0;
                    let _ = f_pie.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    texto(t, &f_pie, fc, tinta(0.45));
                    let _ = f_pie.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            // Nombre y estado (el punto de acento solo si está puesto)
            let puesto = desk::puesto(i);
            texto(k.label(), &f_nom, rect(c.left + 14.0, c.top + VISTA, c.right - c.left - 28.0, 22.0), tinta(0.92));
            let (est, x0) = if puesto { (i18n::t("En el escritorio"), c.left + 26.0) } else { (if enc { i18n::t("Clic para añadir · o arrástralo") } else { i18n::t("Añadir") }, c.left + 14.0) };
            if puesto { rt.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: c.left + 18.0, Y: c.top + VISTA + 31.0 }, radiusX: 3.0, radiusY: 3.0 }, &br(profiles::accent(1.0)).unwrap()); }
            texto(est, &f_pie, rect(x0, c.top + VISTA + 21.0, c.right - x0 - 14.0, 20.0), tinta(0.55));
        }
        rt.PopAxisAlignedClip();
        // Cabecera fija
        texto(i18n::t("Galería de widgets"), &f_tit, rect(MARGEN + 4.0, 16.0, ANCHO - 2.0 * MARGEN - 40.0, 30.0), tinta(0.95));
        texto(i18n::t("Clic para poner o quitar un widget, o arrástralo a su sitio en el escritorio"), &f_pie, rect(MARGEN + 4.0, 44.0, ANCHO - 2.0 * MARGEN - 40.0, 20.0), tinta(0.55));
        let bc = boton_cerrar();
        if g.cerrar_hover { if let Some(b) = br(tinta(0.10)) { rt.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: (bc.left + bc.right) / 2.0, Y: (bc.top + bc.bottom) / 2.0 }, radiusX: 14.0, radiusY: 14.0 }, &b); } }
        if let Some(b) = br(tinta(0.75)) {
            let (cx, cy, d) = ((bc.left + bc.right) / 2.0, (bc.top + bc.bottom) / 2.0, 4.5);
            rt.DrawLine(windows_numerics::Vector2 { X: cx - d, Y: cy - d }, windows_numerics::Vector2 { X: cx + d, Y: cy + d }, &b, 1.4, None);
            rt.DrawLine(windows_numerics::Vector2 { X: cx - d, Y: cy + d }, windows_numerics::Vector2 { X: cx + d, Y: cy - d }, &b, 1.4, None);
        }
        if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { g.gpu = None; }
    }
}

fn redibujar() { con(pintar); }

fn cerrar() {
    HWND_G.store(0, Ordering::Relaxed);
    if let Some(g) = G.with(|g| g.borrow_mut().take()) { unsafe { let _ = DestroyWindow(g.hwnd); } }
}

/// Tarjeta bajo un punto de la ventana (px).
fn bajo(g: &Gal, x: i32, y: i32) -> Option<usize> {
    let (x, y) = (x as f32 / g.s, y as f32 / g.s);
    if y < CABECERA - 8.0 { return None; }
    (0..desk::ALL.len()).find(|&i| { let c = tarjeta(i); x >= c.left && x <= c.right && y + g.scroll >= c.top && y + g.scroll <= c.bottom })
}

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_LISTAS => { cargar(); redibujar(); LRESULT(0) }
        WM_NCHITTEST => {
            // La cabecera mueve la ventana (salvo el botón de cerrar)
            let r = unsafe { DefWindowProcW(h, msg, wp, lp) };
            if r.0 as u32 != HTCLIENT { return r; }
            let mut pt = POINT { x: xy().0, y: xy().1 };
            unsafe { let _ = ScreenToClient(h, &mut pt); }
            let s = con(|g| g.s).unwrap_or(1.0);
            let (x, y) = (pt.x as f32 / s, pt.y as f32 / s);
            let bc = boton_cerrar();
            if y < CABECERA - 12.0 && !(x >= bc.left - 4.0 && x <= bc.right + 4.0 && y >= bc.top - 4.0 && y <= bc.bottom + 4.0) { return LRESULT(HTCAPTION as isize); }
            r
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            let cambio = con(|g| {
                if let Some((_, x0, y0)) = g.abajo {
                    if !g.arrastrando && ((x - x0).abs() > 6 || (y - y0).abs() > 6) { g.arrastrando = true; }
                }
                let hv = if g.abajo.is_some() { g.hover } else { bajo(g, x, y) };
                let bc = boton_cerrar();
                let (fx, fy) = (x as f32 / g.s, y as f32 / g.s);
                let ch = fx >= bc.left && fx <= bc.right && fy >= bc.top && fy <= bc.bottom;
                let c = hv != g.hover || ch != g.cerrar_hover;
                g.hover = hv; g.cerrar_hover = ch;
                c || g.arrastrando
            }).unwrap_or(false);
            if con(|g| g.arrastrando).unwrap_or(false) { unsafe { SetCursor(LoadCursorW(None, IDC_SIZEALL).ok()); } }
            if cambio { redibujar(); }
            unsafe { let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut tme); }
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => { if con(|g| { let c = g.hover.is_some() && g.abajo.is_none(); if c { g.hover = None; } c }).unwrap_or(false) { redibujar(); } LRESULT(0) }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            con(|g| { if let Some(i) = bajo(g, x, y) { g.abajo = Some((i, x, y)); g.arrastrando = false; unsafe { SetCapture(h); } } });
            redibujar();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            let hecho = con(|g| { let a = g.abajo.take(); let arr = std::mem::replace(&mut g.arrastrando, false); (a, arr, boton_cerrar(), g.s) });
            unsafe { let _ = ReleaseCapture(); }
            if let Some((a, arr, bc, s)) = hecho {
                let (fx, fy) = (x as f32 / s, y as f32 / s);
                if a.is_none() && fx >= bc.left && fx <= bc.right && fy >= bc.top && fy <= bc.bottom { cerrar(); return LRESULT(0); }
                if let Some((i, _, _)) = a {
                    if arr {
                        // Soltado fuera de la galería: ahí va
                        let mut pt = POINT { x, y };
                        unsafe { let _ = ClientToScreen(h, &mut pt); }
                        let mut wr = RECT::default();
                        unsafe { let _ = GetWindowRect(h, &mut wr); }
                        let fuera = pt.x < wr.left || pt.x >= wr.right || pt.y < wr.top || pt.y >= wr.bottom;
                        if fuera { desk::soltar(i, pt.x, pt.y); }
                    } else if con(|g| bajo(g, x, y)).flatten() == Some(i) {
                        desk::toggle_kind(i);
                    }
                }
            }
            redibujar();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            con(|g| { let max = (alto_contenido() - ALTO).max(0.0); g.scroll = (g.scroll - d / 120.0 * 60.0).clamp(0.0, max); });
            redibujar();
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => { cerrar(); LRESULT(0) }
        WM_CLOSE => { cerrar(); LRESULT(0) }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// `MACBAR_GALERIATEST=<png>`: abre la galería, espera a las vistas previas, la captura en ese PNG y sale.
pub fn prueba(salida: &str) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    abrir();
    let Some(h) = con(|g| g.hwnd) else { return };
    let inicio = std::time::Instant::now();
    unsafe {
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            if con(|_| ()).is_none() { return; }
            let listas = !PREPARANDO.load(Ordering::Relaxed) && inicio.elapsed().as_secs_f32() > 1.0;
            if listas || inicio.elapsed().as_secs() > 60 { break; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Con el ratón (de mentira) sobre la segunda tarjeta
        con(|g| g.hover = Some(1));
        redibujar();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let _ = std::fs::write(salida.to_string() + ".rect", format!("{},{},{},{}", r.left, r.top, r.right, r.bottom));
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    cerrar();
}
