//! Full-screen macOS-style Launchpad: every Start menu app in a paged, searchable grid.
//! Layout, filtering and selection logic is window-free and tested; the Dock icon is drawn by `icon`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};
use crate::{desk, i18n, popup, search, sys};


const ICON_SIZE: f32 = 72.0;
/// Minimum cell (icon, label and padding); determines how many fit.
const CELL_W: f32 = 128.0;
const CELL_H: f32 = 124.0;
/// Reserved space above (search field, below the bar) and below (page dots and the Dock).
const TOP_SPACE: f32 = 118.0;
const BOTTOM_SPACE: f32 = 124.0;
/// Side margin as a fraction of the width.
const SIDE_MARGIN: f32 = 0.08;
/// Column and row bounds (macOS uses 7 × 5).
const COLS: (usize, usize) = (3, 7);
const ROWS: (usize, usize) = (2, 5);
const FIELD_W: f32 = 260.0;
const FIELD_H: f32 = 34.0;
const FIELD_Y: f32 = 60.0;
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 11.0;
/// Background blur (std deviation, DIP).
const BLUR: f32 = 30.0;

const WM_LP_FRAME: u32 = WM_APP + 0x3B2;
const T_CARET: usize = 2;
const WM_LP_DATA: u32 = WM_APP + 0x3B1;


/// Grid placement for a `w` × `h` DIP screen: per-page columns/rows, first cell corner and cell step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay { pub cols: usize, pub rows: usize, pub x0: f32, pub y0: f32, pub dx: f32, pub dy: f32 }

impl Lay {
    pub fn for_size(w: f32, h: f32) -> Lay { Lay::for_size_b(w, h, BOTTOM_SPACE) }
    /// With `bottom` DIP kept free at the bottom (dots above a large Dock).
    pub fn for_size_b(w: f32, h: f32, bottom: f32) -> Lay {
        let aw = (w * (1.0 - 2.0 * SIDE_MARGIN)).max(CELL_W);
        let ah = (h - TOP_SPACE - bottom).max(CELL_H);
        let cols = ((aw / CELL_W).floor() as usize).clamp(COLS.0, COLS.1);
        let rows = ((ah / CELL_H).floor() as usize).clamp(ROWS.0, ROWS.1);
        // Cells share the space without spreading too far on very large screens
        let dx = (aw / cols as f32).min(CELL_W * 1.7);
        let dy = (ah / rows as f32).min(CELL_H * 1.35);
        Lay { cols, rows, x0: (w - dx * cols as f32) / 2.0, y0: TOP_SPACE + (ah - dy * rows as f32) / 2.0, dx, dy }
    }
    pub fn per_page(&self) -> usize { (self.cols * self.rows).max(1) }
    /// Icon centre of cell `k` within a page.
    pub fn center_of(&self, k: usize) -> (f32, f32) {
        let k = k % self.per_page();
        let (f, c) = (k / self.cols, k % self.cols);
        (self.x0 + self.dx * (c as f32 + 0.5), self.y0 + self.dy * f as f32 + self.dy * 0.42)
    }
    /// Cell under a point (icon and label only, not the padding around).
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        if x < self.x0 || y < self.y0 { return None; }
        let (c, f) = (((x - self.x0) / self.dx) as usize, ((y - self.y0) / self.dy) as usize);
        if c >= self.cols || f >= self.rows { return None; }
        let k = f * self.cols + c;
        let (cx, cy) = self.center_of(k);
        let half = (ICON_SIZE / 2.0 + 14.0).min(self.dx / 2.0);
        (x >= cx - half && x <= cx + half && y >= cy - ICON_SIZE / 2.0 - 8.0 && y <= cy + ICON_SIZE / 2.0 + 30.0).then_some(k)
    }
}

/// At least one, even when empty.
pub fn pages(n: usize, per: usize) -> usize { n.div_ceil(per.max(1)).max(1) }

/// Indices matching `q`, best first like the search box; loose letter matches only if nothing better.
/// `keys` are names already passed through `search::fold`.
pub fn filter(keys: &[String], q: &str) -> Vec<usize> {
    let fq = search::fold(q.trim());
    if fq.is_empty() { return (0..keys.len()).collect(); }
    let mut v: Vec<(i32, usize)> = keys.iter().enumerate().filter_map(|(i, k)| search::score(&fq, k).map(|s| (s, i))).collect();
    if v.iter().any(|x| x.0 >= 500) { v.retain(|x| x.0 >= 500); }
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    v.into_iter().map(|x| x.1).collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir { Left, Right, Up, Down }

/// Left/right follow the order (crossing pages); up/down move within the column on the same page.
pub fn move_sel(sel: usize, n: usize, lay: &Lay, d: Dir) -> usize {
    if n == 0 { return 0; }
    let sel = sel.min(n - 1);
    let per = lay.per_page();
    let (page, k) = (sel / per, sel % per);
    match d {
        Dir::Left => sel.saturating_sub(1),
        Dir::Right => (sel + 1).min(n - 1),
        Dir::Up => if k >= lay.cols { sel - lay.cols } else { sel },
        Dir::Down => {
            let to = sel + lay.cols;
            if k + lay.cols < per && to < n { to }
            // Nothing directly below, but the next row has items: go to the last one
            else if k + lay.cols < per && (page * per + (k / lay.cols + 1) * lay.cols) < n { n - 1 }
            else { sel }
        }
    }
}

/// Accumulates wheel delta; each full notch (120) turns a page. Returns pages to move (positive =
/// next) and keeps the remainder in `accum`.
pub fn wheel(accum: &mut i32, delta: i32) -> i32 {
    // Reset on direction change, or the old remainder eats the first notch
    if (*accum > 0 && delta < 0) || (*accum < 0 && delta > 0) { *accum = 0; }
    *accum += delta;
    let steps = *accum / 120;
    *accum -= steps * 120;
    // Scrolling down (negative) means next page
    -steps
}



/// Dock icon (`px` × `px`, premultiplied BGRA): light plate with nine coloured squares, 4×4
/// supersampled.
pub fn icon(px: u32) -> Vec<u8> {
    let n = px.max(1) as usize;
    let side = n as f32;
    let m = side * 0.06;
    let (l, r) = (m, side - m);
    let inner = r - l;
    let rad = inner * 0.225;
    let sq = inner * 0.175;
    let gap = sq * 0.36;
    let grid = 3.0 * sq + 2.0 * gap;
    let g0 = l + (inner - grid) / 2.0;
    // macOS system colours
    const C: [(f32, f32, f32); 9] = [(1.0, 0.27, 0.23), (1.0, 0.62, 0.04), (1.0, 0.80, 0.0), (0.20, 0.78, 0.35), (0.0, 0.78, 0.75), (0.0, 0.48, 1.0), (0.35, 0.34, 0.84), (0.69, 0.32, 0.87), (1.0, 0.18, 0.33)];
    // Signed distance to a rounded box (centre, half extents, radius)
    let sdf_box = |x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32| {
        let qx = (x - cx).abs() - hw + r;
        let qy = (y - cy).abs() - hh + r;
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let mut out = vec![0u8; n * n * 4];
    const SS: usize = 4;
    for py in 0..n {
        for px_ in 0..n {
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px_ as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    if sdf_box(x, y, side / 2.0, side / 2.0, inner / 2.0, inner / 2.0, rad) > 0.0 { continue; }
                    // Plate gradient: near-white top to light grey bottom
                    let t = ((y - l) / inner).clamp(0.0, 1.0);
                    let mut c = (0.97 - 0.12 * t, 0.97 - 0.11 * t, 0.98 - 0.09 * t);
                    let (gx, gy) = (((x - g0) / (sq + gap)).floor(), ((y - g0) / (sq + gap)).floor());
                    if (0.0..3.0).contains(&gx) && (0.0..3.0).contains(&gy) {
                        let cx = g0 + gx * (sq + gap) + sq / 2.0;
                        let cy = g0 + gy * (sq + gap) + sq / 2.0;
                        if sdf_box(x, y, cx, cy, sq / 2.0, sq / 2.0, sq * 0.3) <= 0.0 {
                            let k = C[(gy as usize) * 3 + gx as usize];
                            // Slightly lighter at the top
                            let u = ((y - (cy - sq / 2.0)) / sq).clamp(0.0, 1.0);
                            let lift = 0.10 * (1.0 - u);
                            c = (k.0 + (1.0 - k.0) * lift, k.1 + (1.0 - k.1) * lift, k.2 + (1.0 - k.2) * lift);
                        }
                    }
                    acc[0] += c.2; acc[1] += c.1; acc[2] += c.0; acc[3] += 1.0;
                }
            }
            let k = (SS * SS) as f32;
            let i = (py * n + px_) * 4;
            // Premultiplied: colour only accumulates where the plate is
            for (j, v) in acc.iter().enumerate() { out[i + j] = ((v / k) * 255.0).round().clamp(0.0, 255.0) as u8; }
        }
    }
    out
}


/// `key` is the folded name (for sorting and filtering); `target` is what gets opened.
#[derive(Clone)]
struct Ap { name: String, key: String, target: String, icon: Option<Arc<Vec<u8>>> }

/// Filled progressively by the loader thread.
struct Cache { px: u32, apps: Vec<Ap>, done: bool, at: Instant }
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static LOADING: AtomicBool = AtomicBool::new(false);
/// Open window to notify from the thread (0 if none).
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Tools that ship with every Windows, with generic names.
fn demo_apps() -> Vec<(&'static str, String)> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let s = |e: &str| format!("{win}\\System32\\{e}");
    let v = vec![
        ("Bloc de notas", s("notepad.exe")), ("Calculadora", s("calc.exe")), ("Símbolo del sistema", s("cmd.exe")),
        ("PowerShell", s("WindowsPowerShell\\v1.0\\powershell.exe")), ("Administrador de tareas", s("taskmgr.exe")), ("Panel de control", s("control.exe")),
        ("Mapa de caracteres", s("charmap.exe")), ("Lupa", s("magnify.exe")), ("Narrador", s("narrator.exe")), ("Teclado en pantalla", s("osk.exe")),
        ("Información del sistema", s("msinfo32.exe")), ("Monitor de rendimiento", s("perfmon.exe")), ("Monitor de recursos", s("resmon.exe")),
        ("Diagnóstico de DirectX", s("dxdiag.exe")), ("Liberador de espacio", s("cleanmgr.exe")), ("Escritorio remoto", s("mstsc.exe")),
        ("Asistencia remota", s("msra.exe")), ("Visor de eventos", s("eventvwr.exe")), ("Desfragmentar", s("dfrgui.exe")),
        ("Iniciador iSCSI", s("iscsicpl.exe")), ("Orígenes de datos", s("odbcad32.exe")), ("Unidad de recuperación", s("RecoveryDrive.exe")),
        ("Restaurar sistema", s("rstrui.exe")), ("Mezclador de volumen", s("sndvol.exe")), ("Propiedades del sistema", s("SystemPropertiesAdvanced.exe")),
        ("Explorador de archivos", format!("{win}\\explorer.exe")), ("Editor del Registro", format!("{win}\\regedit.exe")), ("Ayuda", format!("{win}\\hh.exe")),
        ("Configuración del sistema", s("msconfig.exe")), ("Consola de administración", s("mmc.exe")), ("Grabación de pasos", s("psr.exe")),
        ("Fax y zoománer", s("WFS.exe")), ("Firewall", s("WF.msc")), ("Servicios", s("services.msc")), ("Equipo", s("compmgmt.msc")),
        ("Discos", s("diskmgmt.msc")), ("Dispositivos", s("devmgmt.msc")),
    ];
    v.into_iter().filter(|(_, p)| std::path::Path::new(p).exists()).collect()
}

/// A thread re-reads the app list (new installs show at once; icons already loaded are kept) and
/// notifies the window.
fn request(px: u32) {
    let fresh = CACHE.lock().unwrap().as_ref().is_some_and(|c| c.px == px && c.done && c.at.elapsed() < Duration::from_secs(3));
    if fresh || LOADING.swap(true, Ordering::SeqCst) { return; }
    let ok = std::thread::Builder::new().name("launchpad-apps".into()).spawn(move || { load(px); LOADING.store(false, Ordering::SeqCst); notify(); });
    if ok.is_err() { LOADING.store(false, Ordering::SeqCst); }
}

/// Icons are dropped this long after closing, unless it reopened meanwhile.
const RELEASE_AFTER: Duration = Duration::from_secs(300);
static CLOSES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RELEASER: AtomicBool = AtomicBool::new(false);

/// One short-lived thread waits out the delay after the last close.
fn schedule_release() {
    CLOSES.fetch_add(1, Ordering::SeqCst);
    if RELEASER.swap(true, Ordering::SeqCst) { return; }
    let ok = std::thread::Builder::new().name("launchpad-release".into()).spawn(|| loop {
        let n = CLOSES.load(Ordering::SeqCst);
        std::thread::sleep(RELEASE_AFTER);
        if CLOSES.load(Ordering::SeqCst) != n { continue; }
        if WINDOW.load(Ordering::SeqCst) == 0 && !LOADING.load(Ordering::SeqCst) { *CACHE.lock().unwrap() = None; }
        RELEASER.store(false, Ordering::SeqCst);
        // A close that raced with the exit keeps the thread going
        if CLOSES.load(Ordering::SeqCst) == n || RELEASER.swap(true, Ordering::SeqCst) { break; }
    });
    if ok.is_err() { RELEASER.store(false, Ordering::SeqCst); }
}

fn notify() {
    let h = WINDOW.load(Ordering::Relaxed);
    if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_LP_DATA, WPARAM(0), LPARAM(0)); } }
}

fn publish(px: u32, apps: Vec<Ap>, done: bool) {
    *CACHE.lock().unwrap() = Some(Cache { px, apps, done, at: Instant::now() });
    notify();
}

enum IconSource { Item(windows::Win32::UI::Shell::IShellItem), Path(String) }

/// Detects Windows' "small icon inside a frame", returned when an app lacks a large icon: a thin
/// opaque ring along the edge with transparency just inside.
pub fn framed(v: &[u8], n: usize) -> bool {
    if n < 24 || v.len() != n * n * 4 { return false; }
    let a = |x: usize, y: usize| v[(y * n + x) * 4 + 3];
    // Fraction of the ring `k` px from the edge that satisfies `f`
    let ring = |k: usize, f: &dyn Fn(u8) -> bool| {
        let (lo, hi) = (k, n - 1 - k);
        let mut tot = 0;
        let mut hits = 0;
        for i in lo..=hi {
            for (x, y) in [(i, lo), (i, hi), (lo, i), (hi, i)] { tot += 1; if f(a(x, y)) { hits += 1; } }
        }
        hits as f32 / tot.max(1) as f32
    };
    // The frame is nearly transparent (alpha ~45), so a low threshold suffices
    let edge = (0..3).map(|k| ring(k, &|x| x > 20)).fold(0.0f32, f32::max);
    let inside = (4..(n / 8).max(5)).map(|k| ring(k, &|x| x < 8)).fold(1.0f32, f32::min);
    edge > 0.9 && inside > 0.75
}

/// Falls back to the 48 px icon when Windows returns a framed one (stretched when drawn).
fn icon_for(wic: &IWICImagingFactory, source: &IconSource, px: u32) -> Option<Vec<u8>> {
    let get = |p: u32| match source { IconSource::Item(it) => search::shell_icon_px(wic, it, p), IconSource::Path(r) => search::path_icon_px(wic, r, p) };
    let v = get(px)?;
    if px > 48 && framed(&v, px as usize) { return get(48).or(Some(v)); }
    Some(v)
}

fn load(px: u32) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
    let mut list: Vec<(Ap, IconSource)> = if sys::demo() {
        demo_apps().into_iter().map(|(n, p)| (Ap { name: n.into(), key: search::fold(n), target: p.clone(), icon: None }, IconSource::Path(p))).collect()
    } else {
        search::load_apps().into_iter().map(|a| (Ap { name: a.name, key: a.key, target: format!("shell:AppsFolder\\{}", a.parsing), icon: None }, IconSource::Item(a.item))).collect()
    };
    list.sort_by(|a, b| a.0.key.cmp(&b.0.key).then(a.0.target.cmp(&b.0.target)));
    list.dedup_by(|a, b| a.0.target == b.0.target);
    // Keep icons already loaded at this size; only fetch new apps
    let cached: HashMap<String, Arc<Vec<u8>>> = CACHE.lock().unwrap().as_ref().filter(|c| c.px == px)
        .map(|c| c.apps.iter().filter_map(|a| a.icon.clone().map(|i| (a.target.clone(), i))).collect()).unwrap_or_default();
    for (a, _) in &mut list { a.icon = cached.get(&a.target).cloned(); }
    publish(px, list.iter().map(|x| x.0.clone()).collect(), false);
    let Some(wic) = wic else { publish(px, list.into_iter().map(|x| x.0).collect(), true); return };
    let mut fetched = 0;
    for i in 0..list.len() {
        if list[i].0.icon.is_some() { continue; }
        list[i].0.icon = icon_for(&wic, &list[i].1, px).map(Arc::new);
        fetched += 1;
        // Publish in batches so the first page appears quickly
        if fetched % 14 == 0 { publish(px, list.iter().map(|x| x.0.clone()).collect(), false); }
    }
    publish(px, list.into_iter().map(|x| x.0).collect(), true);
}


struct Res { dw: IDWriteFactory, name: IDWriteTextFormat, field: IDWriteTextFormat, glyph: IDWriteTextFormat, notice: IDWriteTextFormat }

impl Res {
    fn new() -> Option<Res> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fam = crate::typeface();
            let f = |family: PCWSTR, t: f32, weight: DWRITE_FONT_WEIGHT, centered: bool| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetTextAlignment(if centered { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING });
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            let fp = PCWSTR(fam.as_ptr());
            Some(Res {
                name: f(fp, 12.5, DWRITE_FONT_WEIGHT_MEDIUM, true)?,
                field: f(fp, 14.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
                glyph: f(crate::ICONS, 13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
                notice: f(fp, 15.0, DWRITE_FONT_WEIGHT_MEDIUM, true)?,
                dw,
            })
        }
    }
}


/// What one frame draws on top of the cached pages.
struct Frame<'a> {
    w: f32, h: f32, bottom: f32,
    /// Open amount (0..1, already eased) and visible page (fractional while sliding)
    open: f32, closing: bool, off: f32,
    light: bool,
    text: &'a str,
    /// Field caret and selection in UTF-16 units; None = caret hidden (blink)
    caret: Option<usize>, sel_txt: (usize, usize),
    /// Apps shown and pages they take
    n: usize, total: usize,
    loading: bool,
    /// Highlights behind icons: (rect in screen DIP, alpha)
    marks: Vec<(D2D_RECT_F, f32)>,
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rc(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn ink(light: bool, a: f32) -> D2D1_COLOR_F { if light { rgba(0.07, 0.07, 0.09, a) } else { rgba(1.0, 1.0, 1.0, a) } }
fn utf16(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

/// Pre-rendered once per open: blurred wallpaper with a theme veil, or a flat theme colour if there
/// is no usable wallpaper.
fn render_backdrop(dc: &ID2D1DeviceContext, wall: Option<&ID2D1Bitmap>, w: f32, h: f32, s: f32, light: bool) -> Option<ID2D1Bitmap1> {
    let (pw, ph) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let b = desk::shot::bitmap(dc, pw, ph, 96.0 * s, D2D1_BITMAP_OPTIONS_TARGET)?;
    unsafe {
        let prev = dc.GetTarget().ok();
        let (mut dx, mut dy) = (96.0f32, 96.0f32);
        dc.GetDpi(&mut dx, &mut dy);
        dc.SetTarget(&b);
        // Everything in DIP at the canvas DPI, whatever the context's DPI
        dc.SetDpi(96.0 * s, 96.0 * s);
        dc.BeginDraw();
        dc.SetTransform(&popup::IDENTITY);
        dc.Clear(Some(&if light { rgba(0.90, 0.90, 0.92, 1.0) } else { rgba(0.10, 0.10, 0.12, 1.0) }));
        if let Some(wb) = wall {
            if let Ok(blur) = dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &BLUR.to_le_bytes());
                let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes());
                // The wallpaper crop is in screen pixels: scale it to the window size
                let sz = wb.GetSize();
                let (kx, ky) = (w / sz.width.max(1.0), h / sz.height.max(1.0));
                let scale = dc.CreateEffect(&CLSID_D2D1Scale).ok();
                match scale {
                    Some(sc) if (kx - 1.0).abs() > 0.002 || (ky - 1.0).abs() > 0.002 => {
                        let v = [kx, ky];
                        let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
                        let _ = sc.SetValue(D2D1_SCALE_PROP_SCALE.0 as u32, D2D1_PROPERTY_TYPE_VECTOR2, &bytes);
                        sc.SetInput(0, wb, true);
                        if let Ok(o) = sc.GetOutput() { blur.SetInput(0, &o, true); }
                    }
                    _ => blur.SetInput(0, wb, true),
                }
                if let Ok(img) = blur.GetOutput() { dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER); }
            }
        }
        // The veil darkens (dark theme) or lightens (light) so labels read on any wallpaper
        if let Ok(v) = dc.CreateSolidColorBrush(&if light { rgba(1.0, 1.0, 1.0, 0.42) } else { rgba(0.0, 0.0, 0.0, 0.32) }, None) { dc.FillRectangle(&rc(0.0, 0.0, w, h), &v); }
        let ok = dc.EndDraw(None, None).is_ok();
        match prev { Some(t) => dc.SetTarget(&t), None => dc.SetTarget(None) }
        dc.SetDpi(dx, dy);
        ok.then_some(b)
    }
}

/// Vertical band of the grid that a page bitmap covers (labels included).
fn band(lay: &Lay) -> (f32, f32) { (lay.y0 - 12.0, lay.y0 + lay.dy * lay.rows as f32 + 8.0) }

/// Draws one page of icons and labels, at rest, into its own bitmap: frames then only move and fade
/// it, so sliding and opening cost a blit instead of re-laying out every label.
fn render_page(dc: &ID2D1DeviceContext, res: &Res, items: &[(&str, Option<ID2D1Bitmap>)], lay: &Lay, w: f32, s: f32, light: bool) -> Option<ID2D1Bitmap1> {
    let (top, bot) = band(lay);
    let (pw, ph) = ((w * s).round().max(1.0) as u32, ((bot - top) * s).round().max(1.0) as u32);
    let b = desk::shot::bitmap(dc, pw, ph, 96.0 * s, D2D1_BITMAP_OPTIONS_TARGET)?;
    unsafe {
        let prev = dc.GetTarget().ok();
        let (mut dx, mut dy) = (96.0f32, 96.0f32);
        dc.GetDpi(&mut dx, &mut dy);
        let aa = dc.GetTextAntialiasMode();
        dc.SetTarget(&b);
        dc.SetDpi(96.0 * s, 96.0 * s);
        // Transparent target: grayscale text (ClearType needs an opaque background)
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        dc.BeginDraw();
        dc.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -top });
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let shadow = dc.CreateSolidColorBrush(&if light { rgba(1.0, 1.0, 1.0, 0.45) } else { rgba(0.0, 0.0, 0.0, 0.45) }, None).ok();
        let text = dc.CreateSolidColorBrush(&ink(light, 0.94), None).ok();
        let empty = dc.CreateSolidColorBrush(&ink(light, 0.08), None).ok();
        for (j, (name, bmp)) in items.iter().enumerate() {
            let (x, y) = lay.center_of(j);
            let ir = rc(x - ICON_SIZE / 2.0, y - ICON_SIZE / 2.0, x + ICON_SIZE / 2.0, y + ICON_SIZE / 2.0);
            match bmp {
                Some(b) => dc.DrawBitmap(b, Some(&ir), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None),
                // No icon yet: faint placeholder
                None => if let Some(b) = &empty { dc.FillRoundedRectangle(&rr(rc(ir.left + 6.0, ir.top + 6.0, ir.right - 6.0, ir.bottom - 6.0), 14.0), b); },
            }
            let nr = rc(x - lay.dx / 2.0 + 6.0, ir.bottom + 6.0, x + lay.dx / 2.0 - 6.0, ir.bottom + 24.0);
            let t = utf16(name);
            if let Some(s) = &shadow { dc.DrawText(&t, &res.name, &rc(nr.left, nr.top + 1.0, nr.right, nr.bottom + 1.0), s, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            if let Some(b) = &text { dc.DrawText(&t, &res.name, &nr, b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
        }
        let ok = dc.EndDraw(None, None).is_ok();
        dc.SetTransform(&popup::IDENTITY);
        dc.SetTextAntialiasMode(aa);
        match prev { Some(t) => dc.SetTarget(&t), None => dc.SetTarget(None) }
        dc.SetDpi(dx, dy);
        ok.then_some(b)
    }
}

/// Draws a frame into `dc` (BeginDraw already called): backdrop, field, highlights, the cached pages
/// (`pages`: page number and bitmap) and the page dots.
fn paint_frame(dc: &ID2D1DeviceContext, res: &Res, backdrop: Option<&ID2D1Bitmap1>, pages: &[(usize, ID2D1Bitmap1)], f: &Frame, s: f32) {
    unsafe {
        dc.SetTransform(&popup::IDENTITY);
        dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let brush = |c: D2D1_COLOR_F| dc.CreateSolidColorBrush(&c, None).ok();
        let k = f.open.clamp(0.0, 1.0);
        // The blurred backdrop leads; the content follows a little behind
        let bg = (k * 1.35).min(1.0);
        let full = rc(0.0, 0.0, f.w, f.h);
        match backdrop {
            Some(b) => dc.DrawBitmap(b, Some(&full), bg, D2D1_INTERPOLATION_MODE_LINEAR, None, None),
            None => if let Some(b) = brush(if f.light { rgba(0.90, 0.90, 0.92, bg) } else { rgba(0.10, 0.10, 0.12, bg) }) { dc.FillRectangle(&full, &b); },
        }
        let c = ((k - 0.12) / 0.88).clamp(0.0, 1.0);
        if c <= 0.0 { return; }
        // Content settles from slightly larger when opening and grows a touch while leaving
        let zoom = 1.0 + if f.closing { 0.045 } else { 0.085 } * (1.0 - c);
        let (cx, cy) = (f.w / 2.0, f.h / 2.0);
        let m = Matrix3x2 { M11: zoom, M12: 0.0, M21: 0.0, M22: zoom, M31: cx * (1.0 - zoom), M32: cy * (1.0 - zoom) };
        dc.SetTransform(&m);
        // Search field: drops in from a few points above
        let fy = FIELD_Y - 10.0 * (1.0 - c);
        let cr = rc(cx - FIELD_W / 2.0, fy, cx + FIELD_W / 2.0, fy + FIELD_H);
        if let Some(b) = brush(if f.light { rgba(1.0, 1.0, 1.0, 0.55 * c) } else { rgba(1.0, 1.0, 1.0, 0.13 * c) }) { dc.FillRoundedRectangle(&rr(cr, 9.0), &b); }
        if let Some(b) = brush(ink(f.light, if f.light { 0.10 } else { 0.16 } * c)) { dc.DrawRoundedRectangle(&rr(rc(cr.left + 0.5, cr.top + 0.5, cr.right - 0.5, cr.bottom - 0.5), 8.5), &b, 1.0, None); }
        if let Some(b) = brush(ink(f.light, 0.62 * c)) { dc.DrawText(&utf16("\u{E721}"), &res.glyph, &rc(cr.left + 8.0, cr.top, cr.left + 30.0, cr.bottom), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
        let tx = cr.left + 34.0;
        let tw = cr.right - 10.0 - tx;
        let txt = utf16(f.text);
        if let Ok(lay) = res.dw.CreateTextLayout(&txt, &res.field, tw.max(1.0), FIELD_H) {
            // When it doesn't fit, show the end, where typing happens
            let mut mt = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut mt);
            let scroll = (mt.widthIncludingTrailingWhitespace - tw + 2.0).max(0.0);
            let pos_x = |i: usize| { let (mut x, mut y) = (0.0f32, 0.0f32); let mut hm = DWRITE_HIT_TEST_METRICS::default(); let _ = lay.HitTestTextPosition(i as u32, false, &mut x, &mut y, &mut hm); x };
            dc.PushAxisAlignedClip(&rc(tx - 1.0, cr.top, cr.right - 8.0, cr.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
            if f.sel_txt.0 != f.sel_txt.1 {
                let (a, b) = (pos_x(f.sel_txt.0) - scroll, pos_x(f.sel_txt.1) - scroll);
                if let Some(br) = brush(crate::profiles::accent(0.35 * c)) { dc.FillRectangle(&rc(tx + a, cr.top + 8.0, tx + b, cr.bottom - 8.0), &br); }
            }
            if txt.is_empty() {
                if let Some(b) = brush(ink(f.light, 0.45 * c)) { dc.DrawText(&utf16(i18n::t("Buscar")), &res.field, &rc(tx, cr.top, cr.right - 10.0, cr.bottom), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            } else if let Some(b) = brush(ink(f.light, 0.95 * c)) {
                dc.DrawTextLayout(Vector2 { X: tx - scroll, Y: cr.top }, &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            // Accent-coloured caret
            if let Some(i) = f.caret {
                let x = (tx + pos_x(i) - scroll).round() + 0.5;
                if let Some(b) = brush(crate::profiles::accent(c)) { dc.FillRectangle(&rc(x - 0.75, cr.top + 8.0, x + 0.75, cr.bottom - 8.0), &b); }
            }
            dc.PopAxisAlignedClip();
        }
        if f.n == 0 {
            let t = if f.loading { i18n::t("Cargando las apps…") } else if f.text.trim().is_empty() { i18n::t("No hay apps") } else { i18n::t("Sin resultados") };
            if let Some(b) = brush(ink(f.light, 0.62 * c)) { dc.DrawText(&utf16(t), &res.notice, &rc(0.0, f.h / 2.0 - 40.0, f.w, f.h / 2.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
        }
        // Hover and selection, behind the icons
        for (r, a) in &f.marks {
            if *a > 0.004 { if let Some(b) = brush(ink(f.light, a * c)) { dc.FillRoundedRectangle(&rr(*r, 16.0), &b); } }
        }
        // Cached pages, snapped to whole pixels so text stays sharp at rest
        let lay = Lay::for_size_b(f.w, f.h, f.bottom);
        let (top, bot) = band(&lay);
        for (page, bmp) in pages {
            let dx = ((*page as f32 - f.off) * f.w * s).round() / s;
            if dx.abs() >= f.w { continue; }
            dc.DrawBitmap(bmp, Some(&rc(dx, top, dx + f.w, bot)), c, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
        }
        // Page dots (none with a single page): the current one grows into a short pill
        if f.total > 1 {
            for (i, r) in dots(f.total, f.w, f.h, f.bottom).iter().enumerate() {
                let near = (1.0 - (i as f32 - f.off.clamp(0.0, (f.total - 1) as f32)).abs()).clamp(0.0, 1.0);
                let (mx, my) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                if let Some(b) = brush(ink(f.light, (0.30 + 0.62 * near) * c)) {
                    dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: mx, Y: my }, radiusX: DOT / 2.0 + 0.6 * near, radiusY: DOT / 2.0 + 0.6 * near }, &b);
                }
            }
        }
        dc.SetTransform(&popup::IDENTITY);
    }
}

/// Highlight box of app `i` (index into the shown list) in strip coordinates: page × width + x.
fn cell_box(lay: &Lay, w: f32, i: usize) -> [f32; 4] {
    let per = lay.per_page();
    let (x, y) = lay.center_of(i % per);
    let x = x + (i / per) as f32 * w;
    [x - ICON_SIZE / 2.0 - 14.0, y - ICON_SIZE / 2.0 - 10.0, x + ICON_SIZE / 2.0 + 14.0, y + ICON_SIZE / 2.0 + 30.0]
}

/// Page dot rects (DIP), just above the Dock (or the bottom space).
fn dots(total: usize, w: f32, h: f32, bottom: f32) -> Vec<D2D_RECT_F> {
    let width = total as f32 * DOT + (total as f32 - 1.0) * DOT_GAP;
    let (x0, y) = ((w - width) / 2.0, h - bottom + 22.0);
    (0..total).map(|i| { let x = x0 + i as f32 * (DOT + DOT_GAP); rc(x, y, x + DOT, y + DOT) }).collect()
}

/// Space kept free at the bottom: the page dots must sit above the Dock, whatever its size.
fn bottom_space() -> f32 {
    let reach = crate::dock::bottom_reach();
    if reach > 0.0 { (reach + 48.0).max(BOTTOM_SPACE) } else { BOTTOM_SPACE }
}

/// Mouse drag of the pages: where it started, and the speed (pages/s) at the last move.
struct Drag { x0: f32, off0: f32, live: bool, lx: f32, lt: Instant, v: f32 }

struct Lp {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    res: Option<Res>,
    s: f32,
    w: f32, h: f32, bottom: f32,
    /// Open progress (0..1, linear in time), direction and how open it was when closing started
    p: f32,
    opening: bool,
    close_from: f32,
    last: Instant,
    /// Selected page, visible offset (fractional while sliding) and its speed (pages/s)
    page: usize,
    off: f32,
    vel: f32,
    drag: Option<Drag>,
    field: crate::textfield::TextField,
    caret_on: bool,
    apps: Vec<Ap>,
    /// Filtered indices into `apps`
    vis: Vec<usize>,
    sel: Option<usize>,
    hover: Option<usize>,
    down: Option<Option<usize>>,
    accum: i32,
    loading: bool,
    px: u32,
    wallpaper: Option<ID2D1Bitmap>,
    backdrop: Option<ID2D1Bitmap1>,
    light: bool,
    /// Icons already on the GPU, keyed by target
    bmps: HashMap<String, ID2D1Bitmap>,
    /// Rendered pages with the content version they show
    pages: HashMap<usize, (u64, ID2D1Bitmap1)>,
    ver: u64,
    /// Hover glow per app (index into `vis`), fading in and out
    glow: HashMap<usize, f32>,
    /// Keyboard selection box (strip coordinates: page × width + x) sliding between apps, and its opacity
    sel_box: Option<[f32; 4]>,
    sel_a: f32,
    /// Previously focused window, restored when closing without launching anything
    prev_fg: HWND,
    target: Option<String>,
}

thread_local! { static LP: RefCell<Option<Lp>> = const { RefCell::new(None) }; }

/// One frame per display refresh while something moves.
static CLOCK: crate::vsync::Clock = crate::vsync::Clock::new("launchpad-fotogramas", WM_LP_FRAME, 1000.0);

fn with_lp<R>(f: impl FnOnce(&mut Lp) -> R) -> Option<R> { LP.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

pub fn is_open() -> bool { LP.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(true)) }

/// Opens or closes the Launchpad (Dock icon, search box and hotkey).
pub fn toggle() { if is_open() { close(None); } else { open(); } }

fn open() {
    let pm = crate::displays::dock();
    let m = pm.rc;
    if m.right <= m.left || m.bottom <= m.top { return; }
    unsafe {
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(HMONITOR(pm.hm as _), MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let s = dx as f32 / 96.0;
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class = w!("GlassbarLaunchpad");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let prev_fg = GetForegroundWindow();
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, class, w!("Launchpad"), WS_POPUP,
            m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, Some(hinst.into()), None) else { return };
        WINDOW.store(h.0 as isize, Ordering::Relaxed);
        let (w, hh) = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let px = (ICON_SIZE * s).ceil().clamp(16.0, 256.0) as u32;
        let mut field = crate::textfield::TextField::new("Buscar", 60);
        field.focus();
        let gpu = desk::make_target_s(h, s);
        let light = popup::light_theme();
        LP.with(|c| *c.borrow_mut() = Some(Lp {
            hwnd: h, gpu, res: Res::new(), s, w, h: hh, bottom: bottom_space(), p: 0.0, opening: true, close_from: 1.0, last: Instant::now(),
            page: 0, off: 0.0, vel: 0.0, drag: None,
            field, caret_on: true, apps: Vec::new(), vis: Vec::new(), sel: None, hover: None, down: None, accum: 0, loading: true, px,
            wallpaper: None, backdrop: None, light, bmps: HashMap::new(), pages: HashMap::new(), ver: 0, glow: HashMap::new(), sel_box: None, sel_a: 0.0,
            prev_fg, target: None,
        }));
        // Show cached data right away; the thread fetches what's missing or stale
        refresh_data();
        request(px);
        with_lp(|lp| {
            if let Some(g) = &lp.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { lp.wallpaper = crate::wallpaper::under_rt(&rt, s, Some(h)).map(|b| b.0); } }
            // First frame (fully transparent) and the costly parts ready before showing
            paint(lp);
        });
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
        // Keep the Dock on top, as in macOS, to launch another app or close the Launchpad
        crate::dock::bring_to_front();
        with_lp(|lp| lp.last = Instant::now());
        CLOCK.wake(h);
        SetTimer(Some(h), T_CARET, 530, None);
    }
}

/// Pulls what the thread loaded and rebuilds the list.
fn refresh_data() {
    let (apps, done, px) = {
        let c = CACHE.lock().unwrap();
        match c.as_ref() { Some(c) => (c.apps.clone(), c.done, c.px), None => (Vec::new(), false, 0) }
    };
    with_lp(|lp| {
        // Icons of another size (other screen) serve until the right ones arrive
        lp.apps = apps;
        lp.loading = !done || px != lp.px || LOADING.load(Ordering::SeqCst);
        refilter(lp, false);
    });
}

/// `reset`: the text changed, so go to page 1 and select the first match if anything is typed.
fn refilter(lp: &mut Lp, reset: bool) {
    let keys: Vec<String> = lp.apps.iter().map(|a| a.key.clone()).collect();
    let prev = lp.sel.and_then(|i| lp.vis.get(i)).and_then(|&i| lp.apps.get(i).map(|a| a.target.clone()));
    let before = lp.vis.clone();
    lp.vis = filter(&keys, &lp.field.text());
    if lp.vis != before { lp.ver += 1; lp.glow.clear(); }
    let typed = !lp.field.text().trim().is_empty();
    if reset {
        lp.sel = (typed && !lp.vis.is_empty()).then_some(0);
        // A new search starts on page 1 without sliding across every page
        lp.page = 0;
        lp.off = 0.0;
        lp.vel = 0.0;
        lp.sel_box = None;
    } else {
        lp.sel = prev.and_then(|a| lp.vis.iter().position(|&i| lp.apps[i].target == a)).or(if typed && !lp.vis.is_empty() { Some(0) } else { None });
        let total = pages(lp.vis.len(), lp.lay().per_page());
        if lp.page >= total { go_to(lp, total - 1); }
    }
    lp.hover = None;
}

/// Slides to page `p` (instantly with reduced motion).
fn go_to(lp: &mut Lp, p: usize) {
    let total = pages(lp.vis.len(), lp.lay().per_page());
    lp.page = p.min(total - 1);
    if crate::deskv3::reduced() { lp.off = lp.page as f32; lp.vel = 0.0; }
    kick(lp);
}

/// Something will move: frames from the next refresh.
fn kick(lp: &Lp) { CLOCK.wake(lp.hwnd); }

/// Starts closing; `target` is launched when done.
fn close(target: Option<String>) {
    with_lp(|lp| {
        if !lp.opening { return; }
        lp.close_from = lp.openness();
        lp.opening = false;
        lp.p = 1.0;
        lp.target = target;
        lp.hover = None;
        lp.drag = None;
        kick(lp);
    });
}

/// Fully closed: destroy the window, then launch the chosen app or refocus the previous window.
fn finish() {
    let Some(lp) = LP.with(|c| c.borrow_mut().take()) else { return };
    CLOCK.sleep();
    WINDOW.store(0, Ordering::Relaxed);
    unsafe { let _ = DestroyWindow(lp.hwnd); }
    crate::wallpaper::forget(lp.hwnd);
    schedule_release();
    match lp.target {
        Some(t) => sys::open(&t),
        None => unsafe { if !lp.prev_fg.0.is_null() && IsWindow(Some(lp.prev_fg)).as_bool() { let _ = SetForegroundWindow(lp.prev_fg); } },
    }
}

/// Fourth-power ease-out: quick start, long soft landing.
fn ease_out4(p: f32) -> f32 { let q = 1.0 - p.clamp(0.0, 1.0); 1.0 - q * q * q * q }

/// One step of the page spring (critically damped, ~0.34 s): `x` moves towards `to` with speed `v`.
/// Sub-steps keep it stable at any frame rate. Returns true while it still moves.
fn spring(x: &mut f32, v: &mut f32, to: f32, dt: f32) -> bool {
    const OMEGA: f32 = std::f32::consts::TAU / 0.34;
    const ZETA: f32 = 0.96;
    let n = (dt / (1.0 / 480.0)).ceil().max(1.0) as usize;
    let h = dt / n as f32;
    for _ in 0..n {
        let a = -OMEGA * OMEGA * (*x - to) - 2.0 * ZETA * OMEGA * *v;
        *v += a * h;
        *x += *v * h;
    }
    if (*x - to).abs() < 0.0008 && v.abs() < 0.02 { *x = to; *v = 0.0; return false; }
    true
}

/// Beyond the first or last page the strip gives way less and less (rubber band).
fn rubber(off: f32, last: f32) -> f32 {
    let band = |d: f32| 0.35 * d / (1.0 + d.abs() * 0.9);
    if off < 0.0 { band(off) } else if off > last { last + band(off - last) } else { off }
}

/// Page to settle on after a drag: by how far it was dragged and how fast it was flung.
fn fling(page: usize, off: f32, v: f32, total: usize) -> usize {
    let last = total.saturating_sub(1) as f32;
    let d = off - page as f32;
    let to = if v > 0.6 || d > 0.22 { page as f32 + 1.0 } else if v < -0.6 || d < -0.22 { page as f32 - 1.0 } else { page as f32 };
    to.clamp(0.0, last) as usize
}

/// Exponential approach of `x` to `to` with time constant `tau`. true while it moves.
fn approach(x: &mut f32, to: f32, dt: f32, tau: f32) -> bool {
    if (*x - to).abs() < 0.003 { *x = to; return false; }
    *x += (to - *x) * (1.0 - (-dt / tau).exp());
    true
}

impl Lp {
    fn lay(&self) -> Lay { Lay::for_size_b(self.w, self.h, self.bottom) }

    /// Eased open amount (0 closed, 1 open).
    fn openness(&self) -> f32 {
        if self.opening { ease_out4(self.p) } else { self.close_from * self.p * self.p }
    }

    fn cell_box(&self, i: usize) -> [f32; 4] { cell_box(&self.lay(), self.w, i) }

    /// Advances every animation by `dt` seconds. true while something moves.
    fn advance(&mut self, dt: f32) -> bool {
        let still = crate::deskv3::reduced();
        let mut moving = false;
        // Open and close
        let (open_s, close_s) = if still { (0.001, 0.001) } else { (0.36, 0.22) };
        if self.opening { if self.p < 1.0 { self.p = (self.p + dt / open_s).min(1.0); moving = true; } }
        else { self.p = (self.p - dt / close_s).max(0.0); moving = true; }
        // Pages
        if self.drag.as_ref().is_none_or(|d| !d.live) {
            let to = self.page as f32;
            if still { self.off = to; self.vel = 0.0; } else if spring(&mut self.off, &mut self.vel, to, dt) { moving = true; }
        }
        // Hover glow: quick in, softer out
        if let Some(h) = self.hover { self.glow.entry(h).or_insert(0.0); }
        let hov = self.hover;
        for (i, g) in self.glow.iter_mut() {
            let on = hov == Some(*i);
            if approach(g, if on { 1.0 } else { 0.0 }, dt, if on { 0.05 } else { 0.13 }) { moving = true; }
        }
        self.glow.retain(|_, g| *g > 0.0);
        // Selection box slides to the selected app and fades with it
        match self.sel {
            Some(i) if i < self.vis.len() => {
                let to = self.cell_box(i);
                let b = self.sel_box.get_or_insert(to);
                let k = if still { 1.0 } else { 1.0 - (-dt / 0.055).exp() };
                for (a, t) in b.iter_mut().zip(to) {
                    if (*a - t).abs() > 0.2 { *a += (t - *a) * k; moving = true; } else { *a = t; }
                }
                if approach(&mut self.sel_a, 1.0, dt, 0.06) { moving = true; }
            }
            _ => if approach(&mut self.sel_a, 0.0, dt, 0.09) { moving = true; } else { self.sel_box = None; },
        }
        moving
    }

    /// App under a point (index into `vis`), once the content is in place.
    fn app_at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.opening || self.p < 0.6 || (self.off - self.page as f32).abs() > 0.05 { return None; }
        let lay = self.lay();
        let k = lay.at(x, y)?;
        let i = self.page * lay.per_page() + k;
        (i < self.vis.len()).then_some(i)
    }

    /// Page dot under (x, y), with some slack.
    fn dot_at(&self, x: f32, y: f32) -> Option<usize> {
        let total = pages(self.vis.len(), self.lay().per_page());
        if total < 2 { return None; }
        dots(total, self.w, self.h, self.bottom).iter().position(|r| x >= r.left - 6.0 && x <= r.right + 6.0 && y >= r.top - 8.0 && y <= r.bottom + 8.0)
    }

    fn in_field(&self, x: f32, y: f32) -> bool {
        let cx = self.w / 2.0;
        x >= cx - FIELD_W / 2.0 && x <= cx + FIELD_W / 2.0 && y >= FIELD_Y && y <= FIELD_Y + FIELD_H
    }

    /// Selects `i` (index into `vis`) and goes to its page.
    fn select(&mut self, i: usize) {
        if self.vis.is_empty() { return; }
        let i = i.min(self.vis.len() - 1);
        self.sel = Some(i);
        let p = i / self.lay().per_page();
        if p != self.page { go_to(self, p); }
        kick(self);
    }
}

fn paint(lp: &mut Lp) {
    let Some(g) = lp.gpu.clone() else { return };
    let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() else { return };
    if lp.res.is_none() { return; }
    let (s, w, h) = (lp.s, lp.w, lp.h);
    if lp.backdrop.is_none() { lp.backdrop = render_backdrop(&g.dc, lp.wallpaper.as_ref(), w, h, s, lp.light); }
    let lay = lp.lay();
    let per = lay.per_page();
    let total = pages(lp.vis.len(), per);
    // Pages in view, plus the neighbours of the current one so a slide never waits for a render
    let shown = lp.off.clamp(0.0, (total - 1) as f32);
    let p0 = shown.floor() as usize;
    let mut want: Vec<usize> = vec![p0];
    if shown.fract() > 0.0005 && p0 + 1 < total { want.push(p0 + 1); }
    for q in [lp.page.saturating_sub(1), lp.page, lp.page + 1] { if q < total && !want.contains(&q) { want.push(q); } }
    // Icons for those pages onto the GPU; new ones mean the page must be drawn again
    for &q in &want {
        for j in (q * per)..((q + 1) * per).min(lp.vis.len()) {
            let a = &lp.apps[lp.vis[j]];
            if lp.bmps.contains_key(&a.target) { continue; }
            let Some(px) = a.icon.as_ref() else { continue };
            if let Some(b) = upload(&rt, px) { lp.bmps.insert(a.target.clone(), b); lp.pages.remove(&q); }
        }
    }
    let res = lp.res.as_ref().unwrap();
    lp.pages.retain(|q, (v, _)| want.contains(q) && *v == lp.ver);
    for &q in &want {
        if lp.pages.contains_key(&q) { continue; }
        let items: Vec<(&str, Option<ID2D1Bitmap>)> = lp.vis.iter().skip(q * per).take(per).map(|&i| { let a = &lp.apps[i]; (a.name.as_str(), lp.bmps.get(&a.target).cloned()) }).collect();
        if let Some(b) = render_page(&g.dc, res, &items, &lay, w, s, lp.light) { lp.pages.insert(q, (lp.ver, b)); }
    }
    let visible: Vec<(usize, ID2D1Bitmap1)> = lp.pages.iter().map(|(q, (_, b))| (*q, b.clone())).collect();
    // Highlights in screen coordinates
    let to_screen = |b: [f32; 4]| rc(b[0] - lp.off * w, b[1], b[2] - lp.off * w, b[3]);
    let mut marks: Vec<(D2D_RECT_F, f32)> = lp.glow.iter().filter(|(i, _)| **i < lp.vis.len()).map(|(i, g)| (to_screen(lp.cell_box(*i)), (if lp.light { 0.06 } else { 0.11 }) * g)).collect();
    if let Some(b) = lp.sel_box { marks.push((to_screen(b), (if lp.light { 0.10 } else { 0.19 }) * lp.sel_a)); }
    let text = lp.field.text();
    let (sa, sb) = lp.field.selection();
    let u = |i: usize| text.chars().take(i).map(char::len_utf16).sum::<usize>();
    let f = Frame {
        w, h, bottom: lp.bottom, open: lp.openness(), closing: !lp.opening, off: lp.off, light: lp.light, text: &text,
        caret: (lp.caret_on && lp.opening).then(|| u(lp.field.caret_pos())), sel_txt: (u(sa), u(sb)),
        n: lp.vis.len(), total, loading: lp.loading, marks,
    };
    unsafe {
        g.dc.BeginDraw();
        paint_frame(&g.dc, res, lp.backdrop.as_ref(), &visible, &f, s);
        if g.dc.EndDraw(None, None).is_err() || g.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() {
            // Device lost: rebuild everything next frame
            lp.gpu = desk::make_target_s(lp.hwnd, s);
            lp.backdrop = None;
            lp.bmps.clear();
            lp.pages.clear();
            if let Some(g) = &lp.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { lp.wallpaper = crate::wallpaper::under_rt(&rt, s, Some(lp.hwnd)).map(|b| b.0); } }
            kick(lp);
        }
    }
}

/// Repaint now (input that changes no animation, e.g. the caret).
fn redraw() { with_lp(paint); }

/// Uploads a square premultiplied BGRA icon of any size to the GPU.
fn upload(rt: &ID2D1RenderTarget, px: &[u8]) -> Option<ID2D1Bitmap> {
    let side = ((px.len() / 4) as f32).sqrt().round() as u32;
    if side == 0 || (side * side * 4) as usize != px.len() { return None; }
    let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: side, height: side }, Some(px.as_ptr() as _), side * 4, &bp).ok() }
}

fn open_app(i: usize) {
    let t = with_lp(|lp| lp.vis.get(i).and_then(|&j| lp.apps.get(j)).map(|a| a.target.clone())).flatten();
    if let Some(t) = t { close(Some(t)); }
}

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || with_lp(|l| (((lp.0 & 0xFFFF) as i16) as f32 / l.s, (((lp.0 >> 16) & 0xFFFF) as i16) as f32 / l.s)).unwrap_or((0.0, 0.0));
    match msg {
        WM_LP_FRAME => {
            let period = CLOCK.took();
            let state = with_lp(|l| {
                let now = Instant::now();
                let dt = crate::vsync::step(period, now.duration_since(l.last).as_secs_f32());
                l.last = now;
                let moving = l.advance(dt);
                paint(l);
                (moving, l.opening, l.p)
            });
            match state {
                Some((_, false, p)) if p <= 0.0 => finish(),
                Some((false, _, _)) => CLOCK.sleep(),
                None => CLOCK.sleep(),
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_CARET => {
            with_lp(|l| l.caret_on = !l.caret_on);
            redraw();
            LRESULT(0)
        }
        WM_LP_DATA => { refresh_data(); with_lp(|l| kick(l)); LRESULT(0) }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            with_lp(|l| {
                // Dragging the pages
                if let Some(d) = l.drag.as_mut() {
                    if !d.live && (x - d.x0).abs() > 7.0 { d.live = true; }
                    if d.live {
                        let now = Instant::now();
                        let dt = now.duration_since(d.lt).as_secs_f32().max(0.001);
                        let v = -(x - d.lx) / l.w / dt;
                        d.v = d.v * 0.6 + v * 0.4;
                        d.lx = x;
                        d.lt = now;
                        let last = (pages(l.vis.len(), Lay::for_size_b(l.w, l.h, l.bottom).per_page()) - 1) as f32;
                        l.off = rubber(d.off0 - (x - d.x0) / l.w, last);
                        l.down = Some(None);
                        l.hover = None;
                        kick(l);
                        return;
                    }
                }
                let a = l.app_at(x, y);
                if a != l.hover { l.hover = a; kick(l); }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            with_lp(|l| {
                l.down = Some(l.app_at(x, y));
                if !l.in_field(x, y) { l.drag = Some(Drag { x0: x, off0: l.off, live: false, lx: x, lt: Instant::now(), v: 0.0 }); }
            });
            unsafe { let _ = SetCapture(h); }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            unsafe { let _ = ReleaseCapture(); }
            // A drag lets go: settle on a page, keeping its momentum
            let flung = with_lp(|l| {
                let d = l.drag.take()?;
                if !d.live { return None; }
                let total = pages(l.vis.len(), l.lay().per_page());
                l.page = fling(l.page, l.off, d.v, total);
                l.vel = d.v.clamp(-12.0, 12.0);
                l.down = None;
                kick(l);
                Some(())
            }).flatten();
            if flung.is_some() { return LRESULT(0); }
            // Only if pressed here; otherwise the click that opened it from the Dock would close it on release
            let Some(Some((down, app, point, field))) = with_lp(|l| l.down.take().map(|d| (d, l.app_at(x, y), l.dot_at(x, y), l.in_field(x, y)))) else { return LRESULT(0) };
            match (down, app, point) {
                (Some(a), Some(b), _) if a == b => open_app(b),
                (_, _, Some(p)) => { with_lp(|l| go_to(l, p)); }
                _ if field => {}
                (None, None, None) => close(None),
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | 0x020E /* WM_MOUSEHWHEEL */ => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
            // Horizontal wheel is inverted: right means next
            let d = if msg == WM_MOUSEWHEEL { d } else { -d };
            with_lp(|l| {
                let step = wheel(&mut l.accum, d);
                if step != 0 {
                    let total = pages(l.vis.len(), l.lay().per_page()) as i32;
                    let p = (l.page as i32 + step).clamp(0, total - 1) as usize;
                    if p != l.page { l.hover = None; go_to(l, p); }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            match vk {
                VK_ESCAPE => {
                    // First Escape clears the search, the next one closes
                    let cleared = with_lp(|l| {
                        if l.field.text().is_empty() { return false; }
                        l.field.set_text("");
                        refilter(l, true);
                        kick(l);
                        true
                    }).unwrap_or(false);
                    if !cleared { close(None); }
                }
                VK_RETURN => {
                    let i = with_lp(|l| l.sel.or(if l.vis.is_empty() { None } else { Some(0) })).flatten();
                    if let Some(i) = i { open_app(i); }
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_TAB => {
                    with_lp(|l| {
                        let n = l.vis.len();
                        if n == 0 { return; }
                        let lay = l.lay();
                        let back = vk == VK_LEFT || (vk == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                        match l.sel {
                            // Nothing selected: ← → turn pages and ↑ ↓ select the first visible app
                            None if matches!(vk, VK_LEFT | VK_RIGHT) => {
                                let total = pages(n, lay.per_page());
                                let p = if back { l.page.saturating_sub(1) } else { (l.page + 1).min(total - 1) };
                                go_to(l, p);
                            }
                            None => l.select(l.page * lay.per_page()),
                            Some(s) => {
                                let d = match vk { VK_LEFT => Dir::Left, VK_RIGHT => Dir::Right, VK_UP => Dir::Up, VK_DOWN => Dir::Down, _ if back => Dir::Left, _ => Dir::Right };
                                l.select(move_sel(s, n, &lay, d));
                            }
                        }
                    });
                }
                VK_PRIOR | VK_NEXT | VK_HOME | VK_END => {
                    with_lp(|l| {
                        let total = pages(l.vis.len(), l.lay().per_page());
                        let p = match vk { VK_PRIOR => l.page.saturating_sub(1), VK_NEXT => (l.page + 1).min(total - 1), VK_HOME => 0, _ => total - 1 };
                        l.sel = None;
                        go_to(l, p);
                    });
                }
                _ => {
                    let changed = with_lp(|l| {
                        let ev = l.field.key(vk.0);
                        l.caret_on = true;
                        let c = ev == Some(crate::textfield::Ev::Changed);
                        if c { refilter(l, true); }
                        if ev.is_some() { kick(l); }
                        ev.is_some()
                    }).unwrap_or(false);
                    if !changed { return unsafe { DefWindowProcW(h, msg, wp, lp) }; }
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let Some(c) = char::from_u32(wp.0 as u32) else { return LRESULT(0) };
            with_lp(|l| {
                l.caret_on = true;
                if l.field.chr(c) == crate::textfield::Ev::Changed { refilter(l, true); }
                kick(l);
            });
            LRESULT(0)
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => { close(None); LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_SETTINGCHANGE => {
            // Theme changed: swap veil and ink
            with_lp(|l| { let lt = popup::light_theme(); if lt != l.light { l.light = lt; l.backdrop = None; l.ver += 1; kick(l); } });
            unsafe { DefWindowProcW(h, msg, wp, lp) }
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => { close(None); unsafe { DefWindowProcW(h, msg, wp, lp) } }
        WM_DESTROY => {
            unsafe { let _ = KillTimer(Some(h), T_CARET); }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}



/// `MACBAR_LAUNCHPADSHOT=<dir>`: renders the Launchpad offscreen over the primary monitor's wallpaper
/// with demo apps, one PNG per state plus `icono_dock.png`. `MACBAR_LAUNCHPADSHOT_IDIOMA=at`: English.
pub fn shot(dir: &str) -> i32 {
    use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    crate::profiles::load_accent();
    i18n::force(std::env::var("MACBAR_LAUNCHPADSHOT_IDIOMA").unwrap_or_default().eq_ignore_ascii_case("en"));
    let log = |s: &str| { let _ = std::fs::write(format!("{dir}\\launchpadshot.txt"), format!("{s}\n")); };
    let Some((dc, _dev)) = device() else { log("sin dispositivo de Direct2D"); return 2 };
    let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { return 2 };
    let Some(res) = Res::new() else { log("sin DirectWrite"); return 2 };
    // Reference screen: 1920 × 1080 at 150 %
    const S: f32 = 1.5;
    let (w, h) = (1280.0f32, 720.0f32);
    let (pw, ph) = ((w * S) as u32, (h * S) as u32);
    let mon = primary_monitor();
    let px = (ICON_SIZE * S).ceil() as u32;
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
    let mut apps: Vec<(String, String, Option<ID2D1Bitmap>)> = demo_apps().into_iter().map(|(n, p)| {
        let b = wic.as_ref().and_then(|wic| icon_for(wic, &IconSource::Path(p.clone()), px)).and_then(|v| upload(&rt, &v));
        (n.to_string(), search::fold(n), b)
    }).collect();
    apps.sort_by(|a, b| a.1.cmp(&b.1));
    let no_icon = apps.iter().filter(|a| a.2.is_none()).count();
    let keys: Vec<String> = apps.iter().map(|a| a.1.clone()).collect();
    // Wallpaper: the whole primary monitor, as if the window covered it
    crate::wallpaper::set_shot_window(Some((mon, mon)));
    let wall = crate::wallpaper::under_rt(&rt, S, None).map(|b| b.0);
    crate::wallpaper::set_shot_window(None);
    let mut backdrops: HashMap<bool, Option<ID2D1Bitmap1>> = HashMap::new();
    struct Case { name: &'static str, light: bool, q: &'static str, k: f32, off: f32, sel: Option<usize>, hover: Option<usize> }
    let cases = [
        Case { name: "oscuro", light: false, q: "", k: 1.0, off: 0.0, sel: None, hover: None },
        Case { name: "claro", light: true, q: "", k: 1.0, off: 0.0, sel: None, hover: Some(2) },
        Case { name: "buscar", light: false, q: "mo", k: 1.0, off: 0.0, sel: Some(0), hover: None },
        Case { name: "buscar_claro", light: true, q: "con", k: 1.0, off: 0.0, sel: Some(0), hover: None },
        Case { name: "sin_resultados", light: false, q: "zzz", k: 1.0, off: 0.0, sel: None, hover: None },
        Case { name: "pagina2", light: false, q: "", k: 1.0, off: 1.0, sel: None, hover: None },
        Case { name: "pasando", light: false, q: "", k: 1.0, off: 0.45, sel: None, hover: None },
        Case { name: "entrando", light: false, q: "", k: ease_out4(0.3), off: 0.0, sel: None, hover: None },
        Case { name: "seleccion", light: false, q: "", k: 1.0, off: 0.0, sel: Some(9), hover: Some(3) },
    ];
    let mut failures = Vec::new();
    let lay = Lay::for_size(w, h);
    let per = lay.per_page();
    for e in &cases {
        let wallpaper = backdrops.entry(e.light).or_insert_with(|| render_backdrop(&dc, wall.as_ref(), w, h, S, e.light)).clone();
        let vis = filter(&keys, e.q);
        let qn = e.q.chars().count();
        let total = pages(vis.len(), per);
        let first = (e.off.floor() as usize).min(total - 1);
        let page_bmps: Vec<(usize, ID2D1Bitmap1)> = (first..(first + 2).min(total)).filter_map(|q| {
            let items: Vec<(&str, Option<ID2D1Bitmap>)> = vis.iter().skip(q * per).take(per).map(|&i| (apps[i].0.as_str(), apps[i].2.clone())).collect();
            render_page(&dc, &res, &items, &lay, w, S, e.light).map(|b| (q, b))
        }).collect();
        let to_screen = |b: [f32; 4]| rc(b[0] - e.off * w, b[1], b[2] - e.off * w, b[3]);
        let mut marks = Vec::new();
        if let Some(i) = e.hover { marks.push((to_screen(cell_box(&lay, w, i)), if e.light { 0.06 } else { 0.11 })); }
        if let Some(i) = e.sel { marks.push((to_screen(cell_box(&lay, w, i)), if e.light { 0.10 } else { 0.19 })); }
        let f = Frame {
            w, h, bottom: BOTTOM_SPACE, open: e.k, closing: false, off: e.off, light: e.light, text: e.q, caret: Some(qn), sel_txt: (0, 0),
            n: vis.len(), total, loading: false, marks,
        };
        let ok = (|| unsafe {
            let target = bitmap(&dc, pw, ph, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
            dc.SetTarget(&target);
            dc.SetDpi(96.0 * S, 96.0 * S);
            rt.BeginDraw();
            // Underneath, what shows mid-entry: the plain desktop
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rc(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            let lpar = D2D1_LAYER_PARAMETERS { contentBounds: rc(-1e6, -1e6, 1e6, 1e6), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: popup::IDENTITY, opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS_NONE };
            // paint_frame clears its canvas, so draw it in a layer to composite over the desktop
            crate::popup::push_layer(&rt, &lpar);
            paint_frame(&dc, &res, wallpaper.as_ref(), &page_bmps, &f, S);
            crate::popup::pop_layer(&rt);
            rt.EndDraw(None, None).ok()?;
            dc.SetTarget(None);
            let bytes = read_back(&dc, &target, pw, ph)?;
            save_png(&format!("{dir}\\launchpad_{}.png", e.name), pw, ph, &bytes)
        })();
        if ok.is_none() { failures.push(e.name); }
    }
    // Dock icon at 40, 48, 58 and 80 DIP at 150 %, on dark and light
    let sizes = [40.0f32, 48.0, 58.0, 80.0];
    let (iw, ih) = (420.0f32, 220.0f32);
    let ok = (|| unsafe {
        let target = bitmap(&dc, (iw * S) as u32, (ih * S) as u32, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        rt.BeginDraw();
        rt.Clear(Some(&rgba(0.12, 0.12, 0.14, 1.0)));
        let b = rt.CreateSolidColorBrush(&rgba(0.93, 0.93, 0.95, 1.0), None).ok()?;
        rt.FillRectangle(&rc(0.0, ih / 2.0, iw, ih), &b);
        let mut x = 20.0;
        for t in sizes {
            let p = (t * S).round() as u32;
            let v = icon(p);
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let bm = rt.CreateBitmap(D2D_SIZE_U { width: p, height: p }, Some(v.as_ptr() as _), p * 4, &bp).ok()?;
            for y0 in [(ih / 2.0 - t) / 2.0, ih / 2.0 + (ih / 2.0 - t) / 2.0] {
                rt.DrawBitmap(&bm, Some(&rc(x, y0, x + t, y0 + t)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            }
            x += t + 24.0;
        }
        rt.EndDraw(None, None).ok()?;
        dc.SetTarget(None);
        let bytes = read_back(&dc, &target, (iw * S) as u32, (ih * S) as u32)?;
        save_png(&format!("{dir}\\icono_dock.png"), (iw * S) as u32, (ih * S) as u32, &bytes)
    })();
    if ok.is_none() { failures.push("icono_dock"); }
    let _ = &lay;
    log(&format!("{} apps ({} sin icono), {} × {} por página, {} páginas; fondo: {}; fallos: {}", apps.len(), no_icon, lay.cols, lay.rows,
        pages(apps.len(), lay.per_page()), if wall.is_some() { "sí" } else { "no" }, if failures.is_empty() { "ninguno".into() } else { failures.join(", ") }));
    if failures.is_empty() { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_per_page() {
        // 1920 × 1080 at 150 % (1280 × 720 DIP): 7 × 3
        let l = Lay::for_size(1280.0, 720.0);
        assert_eq!((l.cols, l.rows), (7, 3));
        // 1920 × 1080 at 100 %: the maximum, 7 × 5 (like macOS)
        let l = Lay::for_size(1920.0, 1080.0);
        assert_eq!((l.cols, l.rows), (7, 5));
        assert_eq!(l.per_page(), 35);
        // Small or narrow screens: never below 3 × 2
        let l = Lay::for_size(500.0, 300.0);
        assert_eq!((l.cols, l.rows), (3, 2));
        // Portrait (1080 × 1920 at 100 %): few columns, all rows
        let l = Lay::for_size(1080.0, 1920.0);
        assert!(l.cols <= 7 && l.rows == 5);
        // The grid fits and leaves the top field and bottom dots free
        for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0), (800.0, 600.0)] {
            let l = Lay::for_size(w, h);
            assert!(l.x0 >= 0.0 && l.x0 + l.dx * l.cols as f32 <= w + 0.01, "{w}×{h}");
            assert!(l.y0 >= TOP_SPACE - 0.01 && l.y0 + l.dy * l.rows as f32 <= h - BOTTOM_SPACE + 0.01, "{w}×{h}");
            assert!(l.dx >= ICON_SIZE && l.dy >= ICON_SIZE + 20.0, "{w}×{h}: celdas demasiado pequeñas");
            // Every cell is found by its centre
            for k in 0..l.per_page() { let (x, y) = l.center_of(k); assert_eq!(l.at(x, y), Some(k)); }
            // Between rows or outside the grid: nothing
            assert_eq!(l.at(1.0, 1.0), None);
        }
    }

    #[test]
    fn pages_per_app_count() {
        assert_eq!(pages(0, 35), 1);
        assert_eq!(pages(1, 35), 1);
        assert_eq!(pages(35, 35), 1);
        assert_eq!(pages(36, 35), 2);
        assert_eq!(pages(100, 21), 5);
        assert_eq!(pages(5, 0), 5);
    }

    #[test]
    fn filters_while_typing() {
        let names = ["Bloc de notas", "Calculadora", "Calendario", "Microsoft Edge", "Configuración", "Visual Studio Code", "Correo"];
        let mut keys: Vec<String> = names.iter().map(|n| search::fold(n)).collect();
        keys.sort();
        let name = |i: usize| keys[i].clone();
        // Nothing typed: all, in order
        assert_eq!(filter(&keys, "  "), (0..keys.len()).collect::<Vec<_>>());
        // Prefix matches first, ignoring accents and case
        // (between the two, like the search box: shorter first)
        let v = filter(&keys, "CAL");
        assert_eq!(v.iter().map(|&i| name(i)).collect::<Vec<_>>(), vec!["calendario", "calculadora"]);
        let v = filter(&keys, "configuracion");
        assert_eq!(name(v[0]), "configuracion");
        // By words and initials
        assert_eq!(name(filter(&keys, "edge")[0]), "microsoft edge");
        assert_eq!(name(filter(&keys, "vsc")[0]), "visual studio code");
        // Loose letters in order only if nothing better
        assert_eq!(name(filter(&keys, "vscode")[0]), "visual studio code");
        assert!(filter(&keys, "co").iter().all(|&i| { let n = name(i); n.starts_with("co") || n.split(' ').any(|w| w.starts_with("co")) }));
        // No match
        assert!(filter(&keys, "zzz").is_empty());
    }

    #[test]
    fn selection_moves_through_grid() {
        let l = Lay::for_size(1280.0, 720.0); // 7 × 3 = 21
        assert_eq!(l.per_page(), 21);
        let n = 30;
        assert_eq!(move_sel(0, n, &l, Dir::Left), 0);
        assert_eq!(move_sel(0, n, &l, Dir::Right), 1);
        // From the end of a page to the next
        assert_eq!(move_sel(20, n, &l, Dir::Right), 21);
        assert_eq!(move_sel(21, n, &l, Dir::Left), 20);
        assert_eq!(move_sel(29, n, &l, Dir::Right), 29);
        // Up and down stay in the column and page
        assert_eq!(move_sel(3, n, &l, Dir::Down), 10);
        assert_eq!(move_sel(10, n, &l, Dir::Up), 3);
        assert_eq!(move_sel(3, n, &l, Dir::Up), 3);
        assert_eq!(move_sel(17, n, &l, Dir::Down), 17);
        // Nothing directly below but the next row has items: the last one
        assert_eq!(move_sel(5, 9, &l, Dir::Down), 8);
        assert_eq!(move_sel(0, 0, &l, Dir::Right), 0);
    }

    #[test]
    fn wheel_turns_pages_by_notch() {
        let mut a = 0;
        assert_eq!(wheel(&mut a, -120), 1);
        assert_eq!(wheel(&mut a, 120), -1);
        // A touchpad sends small deltas: turns once a notch accumulates
        assert_eq!(wheel(&mut a, -40), 0);
        assert_eq!(wheel(&mut a, -40), 0);
        assert_eq!(wheel(&mut a, -40), 1);
        assert_eq!(a, 0);
        // Changing direction forgets the remainder
        assert_eq!(wheel(&mut a, -100), 0);
        assert_eq!(wheel(&mut a, 120), -1);
    }

    #[test]
    fn dock_icon() {
        for px in [16u32, 48, 72, 120] {
            let v = icon(px);
            assert_eq!(v.len(), (px * px * 4) as usize);
            let a = |x: u32, y: u32| v[((y * px + x) * 4 + 3) as usize];
            // Transparent corners, opaque centre
            assert_eq!(a(0, 0), 0);
            assert_eq!(a(px - 1, px - 1), 0);
            assert_eq!(a(px / 2, px / 2), 255);
            // Premultiplied: no channel above alpha
            assert!(v.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        }
        assert_eq!(icon(64), icon(64));
    }

    #[test]
    fn small_icon_in_frame() {
        let n = 108;
        let mut v = vec![0u8; n * n * 4];
        let mut set_alpha = |x: usize, y: usize, a: u8| v[(y * n + x) * 4 + 3] = a;
        // Nearly transparent 1 px frame (as Windows returns it) with a 32 px icon in the middle
        for i in 0..n { set_alpha(i, 1, 48); set_alpha(i, n - 2, 48); set_alpha(1, i, 48); set_alpha(n - 2, i, 48); }
        for y in 38..70 { for x in 38..70 { set_alpha(x, y, 255); } }
        assert!(framed(&v, n));
        // A real icon (filled almost to the edge, no frame) is not framed
        let mut w = vec![0u8; n * n * 4];
        for y in 6..n - 6 { for x in 6..n - 6 { w[(y * n + x) * 4 + 3] = 255; } }
        assert!(!framed(&w, n));
        // Neither is the Launchpad icon, an empty one, or a wrong size
        assert!(!framed(&icon(108), 108));
        assert!(!framed(&vec![0u8; n * n * 4], n));
        assert!(!framed(&v, 100));
    }
}

#[cfg(test)]
mod motion_tests {
    use super::*;

    #[test]
    fn page_spring_settles_without_overshoot() {
        let (mut x, mut v) = (0.0f32, 0.0f32);
        let mut t = 0.0;
        let mut peak = 0.0f32;
        // At 60 and at 144 Hz it lands on the page in about a third of a second, never past it
        for dt in [1.0 / 60.0, 1.0 / 144.0] {
            x = 0.0; v = 0.0; t = 0.0; peak = 0.0;
            while spring(&mut x, &mut v, 1.0, dt) { t += dt; peak = peak.max(x); assert!(t < 1.0, "no se asienta"); }
            assert_eq!(x, 1.0);
            assert!(t > 0.2 && t < 0.6, "{t}");
            assert!(peak < 1.01, "{peak}");
        }
        let _ = (x, v, t, peak);
    }

    #[test]
    fn fling_picks_page_by_distance_and_speed() {
        // A short slow drag stays; past a fifth of the screen, or a quick flick, turns
        assert_eq!(fling(1, 1.1, 0.0, 5), 1);
        assert_eq!(fling(1, 1.3, 0.0, 5), 2);
        assert_eq!(fling(1, 0.7, 0.0, 5), 0);
        assert_eq!(fling(1, 1.05, 2.0, 5), 2);
        assert_eq!(fling(1, 0.95, -2.0, 5), 0);
        // Never beyond the ends
        assert_eq!(fling(0, -0.3, -3.0, 5), 0);
        assert_eq!(fling(4, 4.4, 3.0, 5), 4);
    }

    #[test]
    fn rubber_band_resists_past_the_ends() {
        assert_eq!(rubber(1.5, 3.0), 1.5);
        let r = rubber(-0.5, 3.0);
        assert!(r < 0.0 && r > -0.2, "{r}");
        let r = rubber(3.5, 3.0);
        assert!(r > 3.0 && r < 3.2, "{r}");
        // The further it's pulled, the less it gives
        assert!(rubber(-2.0, 3.0) - rubber(-1.0, 3.0) > -0.12);
    }

    #[test]
    fn open_and_close_curves() {
        assert_eq!(ease_out4(0.0), 0.0);
        assert_eq!(ease_out4(1.0), 1.0);
        assert!(ease_out4(0.25) > 0.6, "arranque rápido");
        let mut x = 0.0f32;
        let mut n = 0;
        while approach(&mut x, 1.0, 1.0 / 60.0, 0.05) { n += 1; assert!(n < 100); }
        assert_eq!(x, 1.0);
    }

    #[test]
    fn dots_clear_a_large_dock() {
        // Space below grows with the Dock so the dots sit above it
        let l = Lay::for_size_b(1280.0, 720.0, 160.0);
        assert!(l.y0 + l.dy * l.rows as f32 <= 720.0 - 160.0 + 0.01);
        assert_eq!(Lay::for_size(1280.0, 720.0), Lay::for_size_b(1280.0, 720.0, BOTTOM_SPACE));
    }
}
