//! Widget gallery: one card per widget. Click adds or removes it; dropping a card outside the window places
//! the widget there. Previews are demo-data PNGs drawn once by a child process into `%APPDATA%\glassbar\galeria`.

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

// Layout in DIP
const WIDTH: f32 = 880.0;
const HEIGHT: f32 = 640.0;
const HEADER: f32 = 76.0;
const MARGIN: f32 = 24.0;
const COLS: usize = 4;
const GAP: f32 = 16.0;
const PREVIEW: f32 = 124.0;
const FOOTER: f32 = 52.0;
/// Posted by the thread that waits for the preview-rendering child process.
const WM_PREVIEWS_READY: u32 = WM_APP + 41;

struct Gallery {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    s: f32,
    light: bool,
    _dw: Option<IDWriteFactory>,
    fmt: Option<(IDWriteTextFormat, IDWriteTextFormat, IDWriteTextFormat)>,
    previews: Vec<Option<ID2D1Bitmap>>,
    scroll: f32,
    hover: Option<usize>,
    close_hover: bool,
    /// Pressed card and where (window px)
    pressed: Option<(usize, i32, i32)>,
    dragging: bool,
}

thread_local! { static G: RefCell<Option<Gallery>> = const { RefCell::new(None) }; }
static GALLERY_HWND: AtomicIsize = AtomicIsize::new(0);
static PREPARING: AtomicBool = AtomicBool::new(false);

fn with_gallery<R>(f: impl FnOnce(&mut Gallery) -> R) -> Option<R> { G.with(|g| g.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(l: f32, t: f32, w: f32, h: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: l + w, bottom: t + h } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }

/// Preview folder for this version, language and theme.
fn preview_dir(light: bool) -> String {
    format!("{}\\galeria\\{}-{}-{}", sys::config_dir(), env!("CARGO_PKG_VERSION"), i18n::code(), if light { "claro" } else { "oscuro" })
}

/// Box of card `i` (DIP, unscrolled).
fn card_rect(i: usize) -> D2D_RECT_F {
    let w = (WIDTH - 2.0 * MARGIN - GAP * (COLS as f32 - 1.0)) / COLS as f32;
    let (f, c) = (i / COLS, i % COLS);
    rect(MARGIN + c as f32 * (w + GAP), HEADER + f as f32 * (PREVIEW + FOOTER + GAP), w, PREVIEW + FOOTER)
}

fn content_height() -> f32 { let n = desk::ALL.len(); HEADER + n.div_ceil(COLS) as f32 * (PREVIEW + FOOTER + GAP) + MARGIN }

fn close_button() -> D2D_RECT_F { rect(WIDTH - MARGIN - 28.0, 22.0, 28.0, 28.0) }

/// Opens the gallery, or brings it forward if already open.
pub fn open() {
    if let Some(h) = with_gallery(|g| g.hwnd) { unsafe { let _ = SetForegroundWindow(h); } return; }
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let hm = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let s = dx as f32 / 96.0;
        let (w, h) = ((WIDTH * s) as i32, (HEIGHT * s) as i32);
        let wa = mi.rcWork;
        let (x, y) = (wa.left + (wa.right - wa.left - w) / 2, wa.top + (wa.bottom - wa.top - h) / 2);
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class = w!("GlassbarWidgetGallery");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, class, &HSTRING::from(i18n::t("Galería de widgets")), WS_POPUP, x, y, w, h, None, None, Some(hinst.into()), None) else { return };
        let light = popup::light_theme();
        let dark: i32 = (!light) as i32;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let dw: Option<IDWriteFactory> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();
        let fmt = dw.as_ref().and_then(|dw| {
            let f = |t: f32, weight, centered: bool| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(&crate::typeface(), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                if centered { let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER); }
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            Some((f(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?, f(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?, f(12.0, DWRITE_FONT_WEIGHT_NORMAL, false)?))
        });
        let gpu = desk::make_target_s(hwnd, s);
        G.with(|g| *g.borrow_mut() = Some(Gallery { hwnd, gpu, s, light, _dw: dw, fmt, previews: Vec::new(), scroll: 0.0, hover: None, close_hover: false, pressed: None, dragging: false }));
        GALLERY_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        load_previews();
        with_gallery(paint);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Loads existing previews; if any are missing, asks another Glassbar process to render them (once).
fn load_previews() {
    let Some((light, rt)) = with_gallery(|g| (g.light, g.gpu.as_ref().and_then(|p| p.dc.cast::<ID2D1RenderTarget>().ok()))) else { return };
    let dir = preview_dir(light);
    let ready = std::path::Path::new(&format!("{dir}\\listo")).exists();
    let previews: Vec<Option<ID2D1Bitmap>> = desk::ALL.iter().map(|k| rt.as_ref().and_then(|rt| png(rt, &format!("{dir}\\{}.png", k.key())))).collect();
    with_gallery(|g| g.previews = previews);
    if ready || PREPARING.swap(true, Ordering::Relaxed) { return; }
    let _ = std::fs::create_dir_all(&dir);
    std::thread::spawn(move || {
        // PREPARING goes back to false however this thread ends
        struct Done;
        impl Drop for Done { fn drop(&mut self) { PREPARING.store(false, Ordering::Relaxed); } }
        let _done = Done;
        if let Ok(exe) = std::env::current_exe() {
            use std::os::windows::process::CommandExt;
            let child = std::process::Command::new(exe)
                .env("MACBAR_WIDGETSHOT", &dir).env("MACBAR_WIDGETSHOT_GALERIA", "1").env("MACBAR_DEMO", "1")
                .env("MACBAR_WIDGETSHOT_IDIOMA", i18n::code()).env("MACBAR_WIDGETSHOT_ESTILO", "tarjeta")
                .env("MACBAR_WIDGETSHOT_TINTA", if light { "oscura" } else { "clara" })
                .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */).spawn();
            if let Ok(mut h) = child { let _ = crate::sys::wait_child(&mut h, std::time::Duration::from_secs(30)); }
        }
        PREPARING.store(false, Ordering::Relaxed);
        let h = GALLERY_HWND.load(Ordering::Relaxed);
        if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_PREVIEWS_READY, WPARAM(0), LPARAM(0)); } }
    });
}

/// Loads a PNG as a Direct2D bitmap.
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

fn paint(g: &mut Gallery) {
    let Some(gpu) = g.gpu.clone() else { return };
    let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { return };
    let Some((f_title, f_name, f_foot)) = g.fmt.clone() else { return };
    let ink = |a: f32| popup::ink_color(if g.light { 1.0 } else { 0.0 }, a);
    let br = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None).ok() };
    let text = |t: &str, f: &IDWriteTextFormat, r: D2D_RECT_F, c: D2D1_COLOR_F| {
        let w: Vec<u16> = t.encode_utf16().collect();
        if let Some(b) = br(c) { unsafe { rt.DrawText(&w, f, &r, &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); } }
    };
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&if g.light { rgba(0.955, 0.955, 0.965, 1.0) } else { rgba(0.115, 0.115, 0.13, 1.0) }));
        // Cards scroll under the header
        rt.PushAxisAlignedClip(&rect(0.0, HEADER - 8.0, WIDTH, HEIGHT - HEADER + 8.0), D2D1_ANTIALIAS_MODE_ALIASED);
        for (i, k) in desk::ALL.iter().enumerate() {
            let mut c = card_rect(i);
            c.top -= g.scroll; c.bottom -= g.scroll;
            if c.bottom < HEADER - 8.0 || c.top > HEIGHT { continue; }
            let hovered = g.hover == Some(i);
            let pressed = g.pressed.is_some_and(|a| a.0 == i);
            if let Some(b) = br(ink(if pressed { 0.12 } else if hovered { 0.085 } else { 0.05 })) { rt.FillRoundedRectangle(&rr(c, 14.0), &b); }
            // Preview fitted into its slot
            let frame = rect(c.left + 10.0, c.top + 10.0, c.right - c.left - 20.0, PREVIEW - 14.0);
            match g.previews.get(i).cloned().flatten() {
                Some(bm) => {
                    let sz = bm.GetSize();
                    let k_ = ((frame.right - frame.left) / sz.width).min((frame.bottom - frame.top) / sz.height);
                    let (w, h) = (sz.width * k_, sz.height * k_);
                    let (x, y) = ((frame.left + frame.right - w) / 2.0, (frame.top + frame.bottom - h) / 2.0);
                    rt.DrawBitmap(&bm, Some(&rect(x, y, w, h)), if g.dragging && pressed { 0.5 } else { 1.0 }, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                None => {
                    if let Some(b) = br(ink(0.05)) { rt.FillRoundedRectangle(&rr(frame, 10.0), &b); }
                    let t = if PREPARING.load(Ordering::Relaxed) { i18n::t("Preparando vista previa…") } else { i18n::t("Sin vista previa") };
                    let mut fc = frame; fc.left += 8.0; fc.right -= 8.0;
                    let _ = f_foot.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    text(t, &f_foot, fc, ink(0.45));
                    let _ = f_foot.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                }
            }
            // Name and status (accent dot only when placed)
            let placed = desk::placed(i);
            text(k.label(), &f_name, rect(c.left + 14.0, c.top + PREVIEW, c.right - c.left - 28.0, 22.0), ink(0.92));
            let (status, x0) = if placed { (i18n::t("En el escritorio"), c.left + 26.0) } else { (if hovered { i18n::t("Clic para añadir · o arrástralo") } else { i18n::t("Añadir") }, c.left + 14.0) };
            if placed { rt.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: c.left + 18.0, Y: c.top + PREVIEW + 31.0 }, radiusX: 3.0, radiusY: 3.0 }, &br(profiles::accent(1.0)).unwrap()); }
            text(status, &f_foot, rect(x0, c.top + PREVIEW + 21.0, c.right - x0 - 14.0, 20.0), ink(0.55));
        }
        rt.PopAxisAlignedClip();
        // Fixed header
        text(i18n::t("Galería de widgets"), &f_title, rect(MARGIN + 4.0, 16.0, WIDTH - 2.0 * MARGIN - 40.0, 30.0), ink(0.95));
        text(i18n::t("Clic para poner o quitar un widget, o arrástralo a su sitio en el escritorio"), &f_foot, rect(MARGIN + 4.0, 44.0, WIDTH - 2.0 * MARGIN - 40.0, 20.0), ink(0.55));
        let bc = close_button();
        if g.close_hover { if let Some(b) = br(ink(0.10)) { rt.FillEllipse(&D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: (bc.left + bc.right) / 2.0, Y: (bc.top + bc.bottom) / 2.0 }, radiusX: 14.0, radiusY: 14.0 }, &b); } }
        if let Some(b) = br(ink(0.75)) {
            let (cx, cy, d) = ((bc.left + bc.right) / 2.0, (bc.top + bc.bottom) / 2.0, 4.5);
            rt.DrawLine(windows_numerics::Vector2 { X: cx - d, Y: cy - d }, windows_numerics::Vector2 { X: cx + d, Y: cy + d }, &b, 1.4, None);
            rt.DrawLine(windows_numerics::Vector2 { X: cx - d, Y: cy + d }, windows_numerics::Vector2 { X: cx + d, Y: cy - d }, &b, 1.4, None);
        }
        if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { g.gpu = None; }
    }
}

fn redraw() { with_gallery(paint); }

fn close() {
    GALLERY_HWND.store(0, Ordering::Relaxed);
    if let Some(g) = G.with(|g| g.borrow_mut().take()) { unsafe { let _ = DestroyWindow(g.hwnd); } }
}

/// Card under a window point (px).
fn card_at(g: &Gallery, x: i32, y: i32) -> Option<usize> {
    let (x, y) = (x as f32 / g.s, y as f32 / g.s);
    if y < HEADER - 8.0 { return None; }
    (0..desk::ALL.len()).find(|&i| { let c = card_rect(i); x >= c.left && x <= c.right && y + g.scroll >= c.top && y + g.scroll <= c.bottom })
}

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_PREVIEWS_READY => { load_previews(); redraw(); LRESULT(0) }
        WM_NCHITTEST => {
            // The header drags the window (except the close button)
            let r = unsafe { DefWindowProcW(h, msg, wp, lp) };
            if r.0 as u32 != HTCLIENT { return r; }
            let mut pt = POINT { x: xy().0, y: xy().1 };
            unsafe { let _ = ScreenToClient(h, &mut pt); }
            let s = with_gallery(|g| g.s).unwrap_or(1.0);
            let (x, y) = (pt.x as f32 / s, pt.y as f32 / s);
            let bc = close_button();
            if y < HEADER - 12.0 && !(x >= bc.left - 4.0 && x <= bc.right + 4.0 && y >= bc.top - 4.0 && y <= bc.bottom + 4.0) { return LRESULT(HTCAPTION as isize); }
            r
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            let changed = with_gallery(|g| {
                if let Some((_, x0, y0)) = g.pressed {
                    if !g.dragging && ((x - x0).abs() > 6 || (y - y0).abs() > 6) { g.dragging = true; }
                }
                let hv = if g.pressed.is_some() { g.hover } else { card_at(g, x, y) };
                let bc = close_button();
                let (fx, fy) = (x as f32 / g.s, y as f32 / g.s);
                let ch = fx >= bc.left && fx <= bc.right && fy >= bc.top && fy <= bc.bottom;
                let c = hv != g.hover || ch != g.close_hover;
                g.hover = hv; g.close_hover = ch;
                c || g.dragging
            }).unwrap_or(false);
            if with_gallery(|g| g.dragging).unwrap_or(false) { unsafe { SetCursor(LoadCursorW(None, IDC_SIZEALL).ok()); } }
            if changed { redraw(); }
            unsafe { let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 }; let _ = TrackMouseEvent(&mut tme); }
            LRESULT(0)
        }
        0x02A3 /* WM_MOUSELEAVE */ => { if with_gallery(|g| { let c = g.hover.is_some() && g.pressed.is_none(); if c { g.hover = None; } c }).unwrap_or(false) { redraw(); } LRESULT(0) }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            with_gallery(|g| { if let Some(i) = card_at(g, x, y) { g.pressed = Some((i, x, y)); g.dragging = false; unsafe { SetCapture(h); } } });
            redraw();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            let released = with_gallery(|g| { let a = g.pressed.take(); let was_dragging = std::mem::replace(&mut g.dragging, false); (a, was_dragging, close_button(), g.s) });
            unsafe { let _ = ReleaseCapture(); }
            if let Some((a, was_dragging, bc, s)) = released {
                let (fx, fy) = (x as f32 / s, y as f32 / s);
                if a.is_none() && fx >= bc.left && fx <= bc.right && fy >= bc.top && fy <= bc.bottom { close(); return LRESULT(0); }
                if let Some((i, _, _)) = a {
                    if was_dragging {
                        // Dropped outside the gallery: place it there
                        let mut pt = POINT { x, y };
                        unsafe { let _ = ClientToScreen(h, &mut pt); }
                        let mut wr = RECT::default();
                        unsafe { let _ = GetWindowRect(h, &mut wr); }
                        let outside = pt.x < wr.left || pt.x >= wr.right || pt.y < wr.top || pt.y >= wr.bottom;
                        if outside { desk::drop_at(i, pt.x, pt.y); }
                    } else if with_gallery(|g| card_at(g, x, y)).flatten() == Some(i) {
                        desk::toggle_kind(i);
                    }
                }
            }
            redraw();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            with_gallery(|g| { let max = (content_height() - HEIGHT).max(0.0); g.scroll = (g.scroll - d / 120.0 * 60.0).clamp(0.0, max); });
            redraw();
            LRESULT(0)
        }
        WM_KEYDOWN if wp.0 as u16 == VK_ESCAPE.0 => { close(); LRESULT(0) }
        WM_CLOSE => { close(); LRESULT(0) }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// `MACBAR_GALERIATEST=<png>`: opens the gallery, waits for previews, writes its rect next to that path and exits.
pub fn self_test(out_path: &str) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    open();
    let Some(h) = with_gallery(|g| g.hwnd) else { return };
    let start = std::time::Instant::now();
    unsafe {
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            if with_gallery(|_| ()).is_none() { return; }
            let ready = !PREPARING.load(Ordering::Relaxed) && start.elapsed().as_secs_f32() > 1.0;
            if ready || start.elapsed().as_secs() > 60 { break; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Fake hover over the second card
        with_gallery(|g| g.hover = Some(1));
        redraw();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let _ = std::fs::write(out_path.to_string() + ".rect", format!("{},{},{},{}", r.left, r.top, r.right, r.bottom));
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }
    close();
}
