//! Floating drop basket (like Dropover): shaking the cursor while dragging files shows a card
//! next to it; whatever is dropped goes to the island shelf.

// No hook of its own (it is woken by the faces mouse hook): a 25 ms thread counts horizontal direction changes of the held button and needs an OLE
// drag signal (or a longer shake), so selecting text or moving windows doesn't trigger it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::core::{implement, w, Ref, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::IDataObject;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

const POLL_MS: u64 = 25;
/// With the button up the watcher waits for the mouse hook (`mouse_down`); this is only a fallback.
const WAIT_MS: u64 = 300;
/// Minimum leg length (physical px) for a direction change to count.
const MIN_RUN: i32 = 40;
/// Normal shake (with a drag signal): this many turns within this window.
const FAST_TURNS: usize = 3;
const FAST_MS: u64 = 700;
/// Strict shake (no clear drag signal).
const STRICT_TURNS: usize = 5;
const STRICT_MS: u64 = 1000;

/// Card size (DIP).
const CARD_W: f32 = 150.0;
const CARD_H: f32 = 130.0;
const RADIUS: f32 = 18.0;
/// Transparent margin around the card for shadow, bounce and breathing.
const MARGIN: f32 = 26.0;
const OFFSET: f32 = 28.0;

const ENTER_MS: f32 = 200.0;
const EXIT_MS: f32 = 120.0;
/// Closes if the drag doesn't enter within this time.
const IDLE_MS: f32 = 4000.0;
/// How long the check mark stays before fading out.
const DONE_HOLD_MS: f32 = 420.0;
/// With the drag over the card and the button released, how long to wait for Drop.
const DROP_WAIT_MS: f32 = 600.0;
/// Breathing period (s).
const BREATH_S: f32 = 1.4;

const WM_BASKET_SHOW: u32 = WM_APP + 0x42;
const TIMER_ID: usize = 1;

/// Segoe Fluent Icons glyphs: tray and check.
const GLYPH_TRAY: &str = "\u{E8B7}";
const GLYPH_CHECK: &str = "\u{E73E}";

static STARTED: AtomicBool = AtomicBool::new(false);
static HWND_BASKET: AtomicIsize = AtomicIsize::new(0);
/// Basket on screen, so the watcher doesn't post again.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// Shake detector: counts horizontal direction changes with legs of at least `MIN_RUN`.
#[derive(Default, Debug)]
struct Shake {
    started: bool,
    /// Current leg direction (-1, 0 = none yet, 1).
    dir: i32,
    /// Farthest point of the current leg (or the start point while there's no direction).
    ext: i32,
    /// Timestamps (ms) of recent turns.
    turns: VecDeque<u64>,
}

impl Shake {
    fn reset(&mut self) { *self = Shake::default(); }

    /// Adds a sample (cursor x in physical px, t in ms).
    fn feed(&mut self, x: i32, t: u64) {
        while self.turns.front().is_some_and(|&o| t.saturating_sub(o) > STRICT_MS.max(FAST_MS)) { self.turns.pop_front(); }
        if !self.started {
            self.started = true;
            self.ext = x;
            return;
        }
        match self.dir {
            0 => {
                if (x - self.ext).abs() >= MIN_RUN { self.dir = (x - self.ext).signum(); self.ext = x; }
            }
            d => {
                if (x - self.ext) * d > 0 {
                    self.ext = x;
                } else if (self.ext - x) * d >= MIN_RUN {
                    // Came back MIN_RUN from the extreme: direction change
                    self.turns.push_back(t);
                    self.dir = -d;
                    self.ext = x;
                }
            }
        }
    }

    /// Turns within the last `window` ms.
    fn turns(&self, now: u64, window: u64) -> usize { self.turns.iter().filter(|&&o| now.saturating_sub(o) <= window).count() }
}

/// What the system says about what the held button is doing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Signal {
    /// OLE drag in progress (drag image or drag-and-drop cursor).
    Drag,
    /// Certainly not: standard cursor, hidden cursor or a window being moved.
    Plain,
    /// Unknown (some app's custom cursor).
    Unknown,
}

/// `fast`/`slow` = turns within `FAST_MS`/`STRICT_MS`.
fn should_show(fast: usize, slow: usize, sig: Signal) -> bool {
    match sig {
        Signal::Drag => fast >= FAST_TURNS,
        Signal::Unknown => slow >= STRICT_TURNS,
        Signal::Plain => false,
    }
}

/// Top-left of the `w`×`h` card for a cursor at (`cx`, `cy`): right of the cursor, or left if it
/// doesn't fit, then clamped to `area` = (left, top, right, bottom).
fn place(cx: i32, cy: i32, w: i32, h: i32, off: i32, area: (i32, i32, i32, i32)) -> (i32, i32) {
    let (l, t, r, b) = area;
    let mut x = cx + off;
    if x + w > r { x = cx - off - w; }
    let y = cy - h / 2;
    (x.min(r - w).max(l), y.min(b - h).max(t))
}

/// Whether to close without a drop. `up_ms` = time since the button was seen released.
fn close_now(shown_ms: f32, entered: bool, hover: bool, down: bool, up_ms: Option<f32>) -> bool {
    if !entered && shown_ms >= IDLE_MS { return true; }
    if down { return false; }
    // Released over the card: give Drop a moment to arrive
    !(hover && up_ms.unwrap_or(0.0) < DROP_WAIT_MS)
}

fn ease_out(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }
fn ease_back(t: f32) -> f32 { let t = t.clamp(0.0, 1.0) - 1.0; 1.0 + 2.70158 * t * t * t + 1.70158 * t * t }

/// Entry animation: (scale, opacity) `ms` after appearing (0.8 → 1 with a slight bounce, fade in).
fn enter(ms: f32) -> (f32, f32) { (0.8 + 0.2 * ease_back(ms / ENTER_MS), ease_out(ms / (ENTER_MS * 0.7))) }

/// Breathing scale multiplier while hovered (`k` = hover amount, 0..1).
fn breathe(t_s: f32, k: f32) -> f32 { 1.0 + 0.03 * k.clamp(0.0, 1.0) * (0.5 - 0.5 * (std::f32::consts::TAU * t_s / BREATH_S).cos()) }

/// FNV-1a hash, to compare other processes' cursors by their bits.
fn fnv(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes { h ^= b as u64; h = h.wrapping_mul(0x0000_0100_0000_01B3); }
    h
}
const FNV_SEED: u64 = 0xCBF2_9CE4_8422_2325;

/// Sizes in physical pixels for a monitor scale.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Geo { s: f32, cw: i32, ch: i32, m: i32, off: i32, w: i32, h: i32 }

impl Geo {
    fn new(s: f32) -> Geo {
        let px = |v: f32| (v * s).round() as i32;
        let (cw, ch, m) = (px(CARD_W), px(CARD_H), px(MARGIN));
        Geo { s, cw, ch, m, off: px(OFFSET), w: cw + 2 * m, h: ch + 2 * m }
    }
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, k: f32) -> D2D1_COLOR_F {
    let k = k.clamp(0.0, 1.0);
    rgba(a.r + (b.r - a.r) * k, a.g + (b.g - a.g) * k, a.b + (b.b - a.b) * k, a.a + (b.a - a.a) * k)
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rrect(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn ellipse(x: f32, y: f32, r: f32) -> D2D1_ELLIPSE { D2D1_ELLIPSE { point: windows_numerics::Vector2 { X: x, Y: y }, radiusX: r, radiusY: r } }
/// Scale by `k` around (`x`, `y`).
fn scale_about(k: f32, x: f32, y: f32) -> Matrix3x2 { Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x * (1.0 - k), M32: y * (1.0 - k) } }
/// `a` then `b`.
fn mul(a: &Matrix3x2, b: &Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

// ---- Watcher (own thread)

/// GetAsyncKeyState reads the physical button: with swapped buttons, the primary is the right one.
fn primary_down() -> bool {
    unsafe {
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(vk.0 as i32) < 0
    }
}

/// Known cursors used to read the drag signal.
struct Cursors {
    /// Standard system cursors (their handles are global).
    plain: Vec<isize>,
    /// ole32 drag cursors loaded in this process.
    drag: Vec<isize>,
    /// Sorted hashes of the ole32 drag cursors at several sizes.
    prints: Vec<u64>,
    /// Last cursor hashed and its result (cache).
    last: (isize, Signal),
}

impl Cursors {
    fn load() -> Cursors {
        let mut c = Cursors { plain: Vec::new(), drag: Vec::new(), prints: Vec::new(), last: (0, Signal::Unknown) };
        unsafe {
            for id in [IDC_ARROW, IDC_IBEAM, IDC_HAND, IDC_SIZEALL, IDC_SIZEWE, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZENESW, IDC_CROSS, IDC_WAIT, IDC_APPSTARTING, IDC_UPARROW, IDC_HELP, IDC_PIN, IDC_PERSON] {
                if let Ok(h) = LoadCursorW(None, id) { c.plain.push(h.0 as isize); }
            }
            // ole32 ships the DoDragDrop cursors as resources 1..7 (no, move, copy, link…)
            if let Ok(m) = GetModuleHandleW(w!("ole32.dll")) {
                let hi: HINSTANCE = m.into();
                for id in 1..=7usize {
                    let name = PCWSTR(id as *const u16);
                    if let Ok(h) = LoadCursorW(Some(hi), name) {
                        c.drag.push(h.0 as isize);
                        if let Some(p) = print(h) { c.prints.push(p); }
                    }
                    // Other processes load them at their own scale: hash the usual sizes
                    for sz in (16..=256).step_by(8) {
                        if let Ok(h) = LoadImageW(Some(hi), name, IMAGE_CURSOR, sz, sz, LR_DEFAULTCOLOR) {
                            let hc = HCURSOR(h.0);
                            if let Some(p) = print(hc) { c.prints.push(p); }
                            let _ = DestroyCursor(hc);
                        }
                    }
                }
            }
        }
        c.prints.sort_unstable();
        c.prints.dedup();
        c
    }

    fn signal(&mut self) -> Signal {
        unsafe {
            // Moving or resizing a window (shaking it is Windows' Aero Shake)
            let mut gi = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
            if GetGUIThreadInfo(0, &mut gi).is_ok() && gi.flags.0 & GUI_INMOVESIZE.0 != 0 { return Signal::Plain; }
            let mut ci = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut ci).is_err() { return Signal::Unknown; }
            let h = ci.hCursor.0 as isize;
            if ci.flags.0 & CURSOR_SHOWING.0 == 0 || h == 0 || self.plain.contains(&h) { return Signal::Plain; }
            if drag_image_visible() || self.drag.contains(&h) { return Signal::Drag; }
            if self.last.0 == h { return self.last.1; }
            let sig = match print(ci.hCursor) {
                Some(p) if self.prints.binary_search(&p).is_ok() => Signal::Drag,
                _ => Signal::Unknown,
            };
            self.last = (h, sig);
            sig
        }
    }
}

/// Whether a shell drag image is on screen (created by the drag source via DragDropHelper).
fn drag_image_visible() -> bool {
    unsafe {
        let mut after: Option<HWND> = None;
        for _ in 0..16 {
            match FindWindowExW(None, after, w!("SysDragImage"), None) {
                Ok(h) if !h.0.is_null() => {
                    if IsWindowVisible(h).as_bool() { return true; }
                    after = Some(h);
                }
                _ => return false,
            }
        }
        false
    }
}

/// Hash of a cursor's shape (mask, color and hotspot).
fn print(h: HCURSOR) -> Option<u64> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(HICON(h.0), &mut ii).ok()?;
        let mut hash = fnv(FNV_SEED, &[ii.xHotspot.to_le_bytes(), ii.yHotspot.to_le_bytes()].concat());
        let ok = bitmap_into(ii.hbmMask, &mut hash) && bitmap_into(ii.hbmColor, &mut hash);
        if !ii.hbmMask.is_invalid() { let _ = DeleteObject(ii.hbmMask.into()); }
        if !ii.hbmColor.is_invalid() { let _ = DeleteObject(ii.hbmColor.into()); }
        ok.then_some(hash)
    }
}

/// Feeds a bitmap's size and bits into the hash (a null bitmap adds nothing).
fn bitmap_into(hb: HBITMAP, hash: &mut u64) -> bool {
    if hb.is_invalid() { return true; }
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(hb.into(), size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _)) == 0 { return false; }
        let n = (bm.bmWidthBytes.max(0) as usize).saturating_mul(bm.bmHeight.max(0) as usize);
        if n == 0 || n > 4 << 20 { return false; }
        let mut buf = vec![0u8; n];
        let got = GetBitmapBits(hb, n as i32, buf.as_mut_ptr() as *mut _);
        if got <= 0 { return false; }
        *hash = fnv(*hash, &[bm.bmWidth.to_le_bytes(), bm.bmHeight.to_le_bytes(), (bm.bmBitsPixel as i32).to_le_bytes()].concat());
        *hash = fnv(*hash, &buf[..got as usize]);
        true
    }
}

static WAITING: AtomicBool = AtomicBool::new(false);
static WAKE: (std::sync::Mutex<bool>, std::sync::Condvar) = (std::sync::Mutex::new(false), std::sync::Condvar::new());

/// A mouse button went down (from the low-level hook): wakes the idle watcher.
pub fn mouse_down() {
    if !WAITING.load(Ordering::Relaxed) { return; }
    if let Ok(mut g) = WAKE.0.lock() { *g = true; WAKE.1.notify_one(); }
}

/// Button up: blocks until the hook reports a press (or the fallback timeout).
fn idle_wait() {
    let Ok(mut g) = WAKE.0.lock() else { return };
    if !*g {
        WAITING.store(true, Ordering::Relaxed);
        if let Ok((ng, _)) = WAKE.1.wait_timeout(g, Duration::from_millis(WAIT_MS)) { g = ng; } else { WAITING.store(false, Ordering::Relaxed); return; }
        WAITING.store(false, Ordering::Relaxed);
    }
    *g = false;
}

/// Watcher loop: with the button released it waits for a press; held, it samples every `POLL_MS`.
fn watch() {
    let t0 = Instant::now();
    let mut shake = Shake::default();
    let (mut was_down, mut fired) = (false, false);
    let mut cursors: Option<Cursors> = None;
    loop {
        if !was_down { idle_wait(); }
        std::thread::sleep(Duration::from_millis(POLL_MS));
        if !primary_down() {
            if was_down { shake.reset(); was_down = false; fired = false; }
            continue;
        }
        if !was_down { was_down = true; shake.reset(); }
        // Once per press
        if fired || SHOWN.load(Ordering::Relaxed) { continue; }
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() { continue; }
        let now = t0.elapsed().as_millis() as u64;
        shake.feed(p.x, now);
        let fast = shake.turns(now, FAST_MS);
        if fast < FAST_TURNS { continue; }
        if crate::profiles::presenting() || crate::fullscreen() { fired = true; continue; }
        let sig = cursors.get_or_insert_with(Cursors::load).signal();
        if !should_show(fast, shake.turns(now, STRICT_MS), sig) { continue; }
        fired = true;
        let hwnd = HWND(HWND_BASKET.load(Ordering::Relaxed) as *mut _);
        if hwnd.0.is_null() { continue; }
        unsafe { let _ = PostMessageW(Some(hwnd), WM_BASKET_SHOW, WPARAM(p.x as isize as usize), LPARAM(p.y as isize)); }
    }
}

// ---- Drop target

/// State reported by the OLE drop target (same thread as the window).
struct Flags { hover: Cell<bool>, entered: Cell<bool>, dropped: Cell<bool> }

thread_local! {
    static FLAGS: Flags = const { Flags { hover: Cell::new(false), entered: Cell::new(false), dropped: Cell::new(false) } };
    static STATE: RefCell<Option<Basket>> = const { RefCell::new(None) };
}

fn reset_flags() { FLAGS.with(|f| { f.hover.set(false); f.entered.set(false); f.dropped.set(false); }); }

#[implement(IDropTarget)]
struct Target { files: Cell<bool> }

fn set_effect(effect: *mut DROPEFFECT, ok: bool) {
    if !effect.is_null() { unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE }; } }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let files = data.as_ref().is_some_and(crate::dnd::has_files);
        self.files.set(files);
        FLAGS.with(|f| { f.entered.set(true); f.hover.set(files); });
        set_effect(effect, files);
        Ok(())
    }
    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        set_effect(effect, self.files.get());
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        FLAGS.with(|f| f.hover.set(false));
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let paths = data.as_ref().map(crate::dnd::paths_of).unwrap_or_default();
        let ok = !paths.is_empty();
        FLAGS.with(|f| f.hover.set(false));
        if ok {
            crate::live::shelf_add(paths);
            FLAGS.with(|f| f.dropped.set(true));
        }
        set_effect(effect, ok);
        Ok(())
    }
}

// ---- Basket (UI thread)

/// Top-down 32-bit DIB selected into a memory DC.
struct Surface { dc: HDC, bmp: HBITMAP, old: HGDIOBJ }

impl Surface {
    fn new(w: i32, h: i32) -> Option<Surface> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() { return None; }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                Ok(b) => { let _ = DeleteObject(b.into()); let _ = DeleteDC(dc); return None; }
                Err(_) => { let _ = DeleteDC(dc); return None; }
            };
            let old = SelectObject(dc, bmp.into());
            Some(Surface { dc, bmp, old })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Basket {
    hwnd: HWND,
    fac: ID2D1Factory,
    dw: IDWriteFactory,
    family: Vec<u16>,
    rt: Option<ID2D1DCRenderTarget>,
    canvas: Option<Surface>,
    geo: Geo,
    text: Option<IDWriteTextFormat>,
    icon: Option<IDWriteTextFormat>,
    check: Option<IDWriteTextFormat>,
    dash: Option<ID2D1StrokeStyle>,
    /// Window corner (physical px).
    pos: POINT,
    visible: bool,
    t0: Instant,
    last: Instant,
    /// Smoothed hover amount (0..1).
    hover_k: f32,
    up_at: Option<Instant>,
    done_at: Option<Instant>,
    /// Exit in progress: (start, starting scale, starting opacity).
    exit: Option<(Instant, f32, f32)>,
}

fn ms_since(t: Instant) -> f32 { t.elapsed().as_secs_f32() * 1000.0 }

impl Basket {
    fn new(hwnd: HWND, fac: ID2D1Factory, dw: IDWriteFactory) -> Basket {
        let family = pick_family(&dw);
        let dash = unsafe {
            fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND,
                dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default()
            }, Some(&[2.6, 2.6])).ok()
        };
        let now = Instant::now();
        Basket {
            hwnd, fac, dw, family, rt: None, canvas: None, geo: Geo::new(1.0), text: None, icon: None, check: None, dash,
            pos: POINT::default(), visible: false, t0: now, last: now, hover_k: 0.0, up_at: None, done_at: None, exit: None,
        }
    }

    /// Rebuilds canvas and fonts for scale `s` if needed.
    fn rescale(&mut self, s: f32) -> bool {
        let geo = Geo::new(s);
        if geo == self.geo && self.canvas.is_some() && self.text.is_some() && self.icon.is_some() && self.check.is_some() { return true; }
        let Some(c) = Surface::new(geo.w, geo.h) else { return false };
        let fmt = |family: PCWSTR, weight: DWRITE_FONT_WEIGHT, size: f32| unsafe {
            let f = self.dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("")).ok()?;
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            Some(f)
        };
        self.text = fmt(PCWSTR(self.family.as_ptr()), DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0 * s);
        self.icon = fmt(w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_REGULAR, 32.0 * s);
        self.check = fmt(w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_REGULAR, 20.0 * s);
        self.canvas = Some(c);
        self.geo = geo;
        self.text.is_some() && self.icon.is_some() && self.check.is_some()
    }

    fn show(&mut self, cx: i32, cy: i32) {
        if self.visible && self.exit.is_none() { return; }
        if crate::profiles::presenting() || crate::fullscreen() { self.hide(); return; }
        unsafe {
            let hm = MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            if !GetMonitorInfoW(hm, &mut mi).as_bool() { self.hide(); return; }
            let (mut dx, mut dy) = (96u32, 96u32);
            if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
            if !self.rescale(dx as f32 / 96.0) { self.hide(); return; }
            let g = self.geo;
            let wa = mi.rcWork;
            let (x, y) = place(cx, cy, g.cw, g.ch, g.off, (wa.left, wa.top, wa.right, wa.bottom));
            self.pos = POINT { x: x - g.m, y: y - g.m };
            reset_flags();
            let now = Instant::now();
            (self.t0, self.last, self.hover_k, self.up_at, self.done_at, self.exit) = (now, now, 0.0, None, None, None);
            // First frame (opacity 0) before showing it
            self.render();
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetTimer(Some(self.hwnd), TIMER_ID, 15, None);
        }
        self.visible = true;
        SHOWN.store(true, Ordering::Relaxed);
    }

    fn hide(&mut self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), TIMER_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.visible = false;
        self.exit = None;
        self.done_at = None;
        reset_flags();
        SHOWN.store(false, Ordering::Relaxed);
    }

    fn start_exit(&mut self) {
        if self.exit.is_some() { return; }
        let (sc, a) = self.anim();
        self.exit = Some((Instant::now(), sc, a));
    }

    /// Current (scale, opacity).
    fn anim(&self) -> (f32, f32) {
        if let Some((t, s0, a0)) = self.exit {
            let k = ease_out(ms_since(t) / EXIT_MS);
            return (s0 * (1.0 - 0.04 * k), a0 * (1.0 - k));
        }
        let (sc, a) = enter(ms_since(self.t0));
        (sc * breathe(self.t0.elapsed().as_secs_f32(), self.hover_k), a)
    }

    fn tick(&mut self) {
        if !self.visible { unsafe { let _ = KillTimer(Some(self.hwnd), TIMER_ID); } return; }
        let dt = crate::card::step(self.last.elapsed().as_secs_f32().min(0.1));
        self.last = Instant::now();
        if let Some((t, _, _)) = self.exit {
            if ms_since(t) >= EXIT_MS { self.hide(); } else { self.render(); }
            return;
        }
        let (hover, entered, dropped) = FLAGS.with(|f| (f.hover.get(), f.entered.get(), f.dropped.get()));
        // Dropped: check mark, then fade out
        if dropped && self.done_at.is_none() { self.done_at = Some(Instant::now()); }
        if let Some(d) = self.done_at {
            if ms_since(d) >= DONE_HOLD_MS { self.start_exit(); }
            self.render();
            return;
        }
        // Visual test (MACBAR_BASKETTEST): fake an ongoing drag, hovering from 1.5 s to 3 s
        let test = std::env::var_os("MACBAR_BASKETTEST").is_some();
        if test { let ms = ms_since(self.t0); FLAGS.with(|f| { f.hover.set((1500.0..3000.0).contains(&ms)); f.entered.set(true); }); }
        let hover = if test { FLAGS.with(|f| f.hover.get()) } else { hover };
        let down = primary_down() || (test && ms_since(self.t0) < 3800.0);
        if down { self.up_at = None; } else if self.up_at.is_none() { self.up_at = Some(Instant::now()); }
        if crate::profiles::presenting() || crate::fullscreen() || close_now(ms_since(self.t0), entered, hover, down, self.up_at.map(ms_since)) {
            self.start_exit();
        }
        let target = if hover { 1.0 } else { 0.0 };
        let k = 1.0 - (-dt / 0.07).exp();
        self.hover_k += (target - self.hover_k) * k;
        if (target - self.hover_k).abs() < 0.002 { self.hover_k = target; }
        if ms_since(self.t0) < ENTER_MS + 30.0 || self.hover_k > 0.0 || self.exit.is_some() { self.render(); }
    }

    fn make_rt(&self) -> Option<ID2D1DCRenderTarget> {
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0, dpiY: 96.0,
                ..Default::default()
            };
            let rt = self.fac.CreateDCRenderTarget(&props).ok()?;
            // Paint in physical pixels; `Geo` applies the scale
            rt.SetDpi(96.0, 96.0);
            // ClearType leaves colored fringes on a transparent background
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Some(rt)
        }
    }

    fn render(&mut self) {
        if self.rt.is_none() { self.rt = self.make_rt(); }
        let (Some(rt), Some(c)) = (self.rt.clone(), self.canvas.as_ref()) else { return };
        let g = self.geo;
        let (sc, alpha) = self.anim();
        unsafe {
            let rc = RECT { left: 0, top: 0, right: g.w, bottom: g.h };
            if rt.BindDC(c.dc, &rc).is_err() { self.rt = None; return; }
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let base = scale_about(sc, g.w as f32 / 2.0, g.h as f32 / 2.0);
            rt.SetTransform(&base);
            let _ = self.draw(&rt, &base);
            rt.SetTransform(&scale_about(1.0, 0.0, 0.0));
            // If the frame fails, recreate the render target on the next one
            if rt.EndDraw(None, None).is_err() { self.rt = None; return; }
            let size = SIZE { cx: g.w, cy: g.h };
            let src = POINT::default();
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&self.pos), Some(&size), Some(c.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
    }

    /// Draws the card in window physical pixels (`base` = overall scale transform).
    fn draw(&self, rt: &ID2D1DCRenderTarget, base: &Matrix3x2) -> Option<()> {
        let g = &self.geo;
        let s = g.s;
        let hk = self.hover_k;
        let brush = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None).ok() };
        let (l, t) = (g.m as f32, g.m as f32);
        let (r, b) = (l + g.cw as f32, t + g.ch as f32);
        let (cx, cw, ch) = ((l + r) / 2.0, g.cw as f32, g.ch as f32);
        let rad = RADIUS * s;
        // After a drop: icon and text fade out, the check mark comes in
        let done_ms = self.done_at.map(ms_since);
        let fade = done_ms.map_or(1.0, |m| 1.0 - ease_out(m / 120.0));
        unsafe {
            // Soft shadow: faint layers, shifted down a bit
            if let Some(sh) = brush(rgba(0.0, 0.0, 0.0, 0.028)) {
                for i in 0..10 {
                    let e = i as f32 * 1.4 * s;
                    rt.FillRoundedRectangle(&rrect(rect(l - e, t - e + 3.0 * s, r + e, b + e + 3.0 * s), rad + e), &sh);
                }
            }
            // Accent glow while hovered
            if hk > 0.0 {
                if let Some(gl) = brush(crate::profiles::accent(0.05 * hk)) {
                    for i in 1..6 {
                        let e = i as f32 * 1.5 * s;
                        rt.FillRoundedRectangle(&rrect(rect(l - e, t - e, r + e, b + e), rad + e), &gl);
                    }
                }
            }
            let card = rect(l, t, r, b);
            rt.FillRoundedRectangle(&rrect(card, rad), &brush(rgba(28.0 / 255.0, 28.0 / 255.0, 30.0 / 255.0, 0.985))?);
            if let Some(edge) = brush(rgba(1.0, 1.0, 1.0, 0.09)) {
                rt.DrawRoundedRectangle(&rrect(rect(l + 0.5, t + 0.5, r - 0.5, b - 0.5), rad - 0.5), &edge, 1.0, None);
            }

            // Inner dashed border: gray at rest, accent while hovered
            let ins = 10.0 * s;
            let inner = rect(l + ins, t + ins, r - ins, b - ins);
            let irad = (rad - ins).max(6.0 * s);
            if hk > 0.0 {
                if let Some(f) = brush(crate::profiles::accent(0.12 * hk)) { rt.FillRoundedRectangle(&rrect(inner, irad), &f); }
            }
            let line = mix(rgba(1.0, 1.0, 1.0, 0.26), crate::profiles::accent(0.95), hk);
            if let Some(br) = brush(line) {
                rt.DrawRoundedRectangle(&rrect(inner, irad), &br, (1.5 + 0.5 * hk) * s, self.dash.as_ref());
            }

            // Tray icon and "Drop here" label
            let icy = t + ch * 0.42;
            if fade > 0.0 {
                if let (Some(fmt), Some(ib)) = (self.icon.as_ref(), brush(mix(rgba(1.0, 1.0, 1.0, 0.88), crate::profiles::accent(1.0), hk))) {
                    ib.SetOpacity(fade);
                    rt.DrawText(&wide(GLYPH_TRAY), fmt, &rect(l, icy - 24.0 * s, r, icy + 24.0 * s), &ib, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
                if let (Some(fmt), Some(tb)) = (self.text.as_ref(), brush(rgba(1.0, 1.0, 1.0, 0.70 + 0.25 * hk))) {
                    tb.SetOpacity(fade);
                    let ty = t + ch * 0.74;
                    rt.DrawText(&wide(crate::i18n::t("Suelta aquí")), fmt, &rect(l + 6.0 * s, ty - 10.0 * s, l + cw - 6.0 * s, ty + 10.0 * s), &tb, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }

            // Check mark: accent circle popping in with a small bounce
            if let Some(m) = done_ms {
                let pop = 0.5 + 0.5 * ease_back(m / 220.0);
                let a = ease_out(m / 120.0);
                let cy = t + ch * 0.5;
                rt.SetTransform(&mul(&scale_about(pop, cx, cy), base));
                if let Some(cb) = brush(crate::profiles::accent(a)) { rt.FillEllipse(&ellipse(cx, cy, 22.0 * s), &cb); }
                if let (Some(fmt), Some(wb)) = (self.check.as_ref(), brush(rgba(1.0, 1.0, 1.0, a))) {
                    rt.DrawText(&wide(GLYPH_CHECK), fmt, &rect(cx - 22.0 * s, cy - 22.0 * s, cx + 22.0 * s, cy + 22.0 * s), &wb, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
                rt.SetTransform(base);
            }
        }
        Some(())
    }
}

/// User font or Segoe UI Variable if installed, else Segoe UI. NUL-terminated for PCWSTR.
fn pick_family(dw: &IDWriteFactory) -> Vec<u16> {
    let chosen = crate::chosen_typeface();
    let want = chosen.as_deref().unwrap_or("Segoe UI Variable Text");
    let wide0 = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let found = unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        dw.GetSystemFontCollection(&mut col, false).ok().and(col).is_some_and(|c| {
            let (mut idx, mut ok) = (0u32, BOOL(0));
            let name = wide0(want);
            c.FindFamilyName(PCWSTR(name.as_ptr()), &mut idx, &mut ok).is_ok() && ok.as_bool()
        })
    };
    wide0(if found { want } else { "Segoe UI" })
}

fn with_state(f: impl FnOnce(&mut Basket)) {
    STATE.with(|s| if let Ok(mut g) = s.try_borrow_mut() { if let Some(b) = g.as_mut() { f(b); } });
}

unsafe extern "system" fn basket_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_BASKET_SHOW => { with_state(|b| b.show(wp.0 as isize as i32, lp.0 as i32)); LRESULT(0) }
            WM_TIMER if wp.0 == TIMER_ID => { with_state(|b| b.tick()); LRESULT(0) }
            // Never steal focus from the drag source app
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // UpdateLayeredWindow sets size and position at each monitor's scale
            WM_DPICHANGED => LRESULT(0),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Visual test: shows the basket at screen (x, y).
pub fn test_show(x: i32, y: i32) {
    let hwnd = HWND(HWND_BASKET.load(Ordering::Relaxed) as *mut _);
    if !hwnd.0.is_null() { unsafe { let _ = PostMessageW(Some(hwnd), WM_BASKET_SHOW, WPARAM(x as isize as usize), LPARAM(y as isize)); } }
}

/// Creates the basket window and starts the mouse watcher thread. Call once from the UI thread.
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) { return; }
    unsafe {
        // The OLE drop target lives on this thread (already initialized by the bar; repeating is harmless)
        let _ = OleInitialize(None);
        let Some(fac) = crate::popup::factory() else { return };
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return };
        let Ok(hm) = GetModuleHandleW(None) else { return };
        let hinst: HINSTANCE = hm.into();
        let class = w!("GlassbarBasket");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(basket_proc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() });
        let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("Glassbar basket"), WS_POPUP,
            0, 0, 1, 1, None, None, Some(hinst), None) else { return };
        let t: IDropTarget = Target { files: Cell::new(false) }.into();
        let _ = RegisterDragDrop(hwnd, &t);
        STATE.with(|s| if let Ok(mut g) = s.try_borrow_mut() { *g = Some(Basket::new(hwnd, fac, dw)); });
        HWND_BASKET.store(hwnd.0 as isize, Ordering::Relaxed);
    }
    let _ = std::thread::Builder::new().name("glassbar-cesta".into()).spawn(watch);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds an (x, ms) path to the detector and returns recent turns.
    fn run(path: &[(i32, u64)], window: u64) -> usize {
        let mut s = Shake::default();
        for &(x, t) in path { s.feed(x, t); }
        s.turns(path.last().map_or(0, |p| p.1), window)
    }

    /// Zigzag of `legs` legs of `amp` px, each taking `leg_ms`, sampled every 25 ms.
    fn zigzag(amp: i32, legs: usize, leg_ms: u64) -> Vec<(i32, u64)> {
        let steps = (leg_ms / 25).max(1) as i32;
        let mut out = vec![(0, 0)];
        let mut t = 0;
        for i in 0..legs {
            let (from, to) = if i % 2 == 0 { (0, amp) } else { (amp, 0) };
            for k in 1..=steps {
                t += 25;
                out.push((from + (to - from) * k / steps, t));
            }
        }
        out
    }

    #[test]
    fn fast_shake_counts_turns() {
        // 4 legs of 120 px at 125 ms: 3 turns in ~500 ms
        let p = zigzag(120, 4, 125);
        assert_eq!(run(&p, FAST_MS), 3);
        assert!(should_show(run(&p, FAST_MS), run(&p, STRICT_MS), Signal::Drag));
    }

    #[test]
    fn small_tremor_is_not_shake() {
        // 30 px legs (below MIN_RUN)
        let p = zigzag(30, 12, 75);
        assert_eq!(run(&p, FAST_MS), 0);
    }

    #[test]
    fn slow_sway_is_not_shake() {
        // 400 ms legs: at most 2 turns fit in 700 ms
        let p = zigzag(200, 6, 400);
        assert!(run(&p, FAST_MS) < FAST_TURNS);
    }

    #[test]
    fn straight_drag_does_not_count() {
        let p: Vec<(i32, u64)> = (0..40).map(|i| (i * 30, i as u64 * 25)).collect();
        assert_eq!(run(&p, FAST_MS), 0);
        // One round trip: one turn
        let mut p2 = p.clone();
        p2.extend((1..40).map(|i| (39 * 30 - i * 30, 975 + i as u64 * 25)));
        assert_eq!(run(&p2, STRICT_MS), 1);
    }

    #[test]
    fn old_turns_expire() {
        let mut s = Shake::default();
        for &(x, t) in &zigzag(120, 4, 125) { s.feed(x, t); }
        // Still for a long time
        s.feed(0, 5000);
        assert_eq!(s.turns(5000, FAST_MS), 0);
        assert_eq!(s.turns(5000, STRICT_MS), 0);
    }

    #[test]
    fn no_drag_signal_needs_longer_shake() {
        let p = zigzag(120, 4, 125);
        let (f, sl) = (run(&p, FAST_MS), run(&p, STRICT_MS));
        assert!(!should_show(f, sl, Signal::Unknown));
        assert!(!should_show(f, sl, Signal::Plain));
        let p = zigzag(120, 6, 125);
        let (f, sl) = (run(&p, FAST_MS), run(&p, STRICT_MS));
        assert_eq!(sl, 5);
        assert!(should_show(f, sl, Signal::Unknown));
        // Never with a standard cursor
        assert!(!should_show(f, sl, Signal::Plain));
    }

    const MON: (i32, i32, i32, i32) = (0, 0, 1920, 1040);

    #[test]
    fn basket_right_of_cursor_at_same_height() {
        assert_eq!(place(500, 400, 150, 130, 28, MON), (528, 335));
    }

    #[test]
    fn basket_flips_left_and_clamps() {
        // Right edge: left of the cursor
        assert_eq!(place(1900, 400, 150, 130, 28, MON), (1722, 335));
        // Top: does not go above
        assert_eq!(place(500, 10, 150, 130, 28, MON), (528, 0));
        // Bottom (work area without the taskbar)
        assert_eq!(place(500, 1039, 150, 130, 28, MON), (528, 910));
    }

    #[test]
    fn basket_stays_on_monitor_and_off_cursor() {
        // Secondary monitor on the left, negative coordinates, scale 1.5
        let g = Geo::new(1.5);
        let mon = (-1920, -300, 0, 780);
        for &(cx, cy) in &[(-1920, -300), (-1, 779), (-960, 200), (-1919, 779), (-1, -300), (-200, 0)] {
            let (x, y) = place(cx, cy, g.cw, g.ch, g.off, mon);
            assert!(x >= mon.0 && x + g.cw <= mon.2, "x out: {x} for {cx},{cy}");
            assert!(y >= mon.1 && y + g.ch <= mon.3, "y out: {y} for {cx},{cy}");
            let inside = cx >= x && cx < x + g.cw && cy >= y && cy < y + g.ch;
            assert!(!inside, "basket covers the cursor at {cx},{cy}");
        }
    }

    #[test]
    fn basket_clamps_on_tiny_monitor() {
        assert_eq!(place(50, 50, 150, 130, 28, (0, 0, 100, 100)), (0, 0));
    }

    #[test]
    fn entry_bounces_and_fades() {
        let (s0, a0) = enter(0.0);
        assert!((s0 - 0.8).abs() < 1e-4 && a0.abs() < 1e-6);
        let (s1, a1) = enter(ENTER_MS);
        assert!((s1 - 1.0).abs() < 1e-4 && (a1 - 1.0).abs() < 1e-4);
        // The bounce overshoots 1 slightly, but not much
        let peak = (0..=200).map(|i| enter(i as f32).0).fold(0.0f32, f32::max);
        assert!(peak > 1.0 && peak < 1.04, "peak {peak}");
    }

    #[test]
    fn breathing_only_while_hovered() {
        assert_eq!(breathe(0.37, 0.0), 1.0);
        assert_eq!(breathe(0.0, 1.0), 1.0);
        let max = (0..140).map(|i| breathe(i as f32 / 100.0, 1.0)).fold(0.0f32, f32::max);
        assert!(max > 1.02 && max <= 1.03 + 1e-6);
    }

    #[test]
    fn closes_on_timeout_and_release_outside() {
        // Just shown, button held: stays
        assert!(!close_now(100.0, false, false, true, None));
        // 4 s without the drag entering
        assert!(close_now(IDLE_MS, false, false, true, None));
        // Once entered, never times out while the button is held
        assert!(!close_now(9000.0, true, false, true, None));
        // Released outside: closes
        assert!(close_now(500.0, true, false, false, Some(0.0)));
        assert!(close_now(500.0, false, false, false, None));
        // Released over it: waits briefly for Drop, then gives up
        assert!(!close_now(500.0, true, true, false, Some(100.0)));
        assert!(close_now(500.0, true, true, false, Some(DROP_WAIT_MS)));
    }

    #[test]
    fn geometry_at_any_scale() {
        let g = Geo::new(1.0);
        assert_eq!((g.cw, g.ch, g.w, g.h), (150, 130, 202, 182));
        for s in [1.25, 1.5, 1.75, 2.0, 3.0] {
            let g = Geo::new(s);
            assert_eq!(g.w, g.cw + 2 * g.m);
            assert_eq!(g.h, g.ch + 2 * g.m);
        }
    }

    #[test]
    fn transforms_compose() {
        let a = scale_about(2.0, 10.0, 10.0);
        let b = scale_about(0.5, 0.0, 0.0);
        let m = mul(&a, &b);
        // (10,10) is fixed by `a`; then `b` maps it to (5,5)
        let (x, y) = (10.0 * m.M11 + 10.0 * m.M21 + m.M31, 10.0 * m.M12 + 10.0 * m.M22 + m.M32);
        assert!((x - 5.0).abs() < 1e-5 && (y - 5.0).abs() < 1e-5);
    }

    #[test]
    fn ole32_drag_cursors_have_hash() {
        // Only loads resources; does not touch the cursor
        let _ = unsafe { windows::Win32::System::LibraryLoader::LoadLibraryW(w!("ole32.dll")) };
        let c = Cursors::load();
        assert!(!c.drag.is_empty() && !c.prints.is_empty(), "no ole32 cursors");
        assert!(!c.plain.is_empty());
        // No standard cursor is mistaken for a drag cursor
        for &h in &c.plain {
            if let Some(p) = print(HCURSOR(h as *mut _)) { assert!(c.prints.binary_search(&p).is_err()); }
        }
        // The copy cursor loaded separately has the same hash
        let hi: HINSTANCE = unsafe { GetModuleHandleW(w!("ole32.dll")) }.unwrap().into();
        let h = unsafe { LoadCursorW(Some(hi), PCWSTR(3usize as *const u16)) }.unwrap();
        assert!(c.prints.binary_search(&print(h).unwrap()).is_ok());
    }

    #[test]
    fn hash_distinguishes_bits() {
        assert_eq!(fnv(FNV_SEED, b""), FNV_SEED);
        assert_ne!(fnv(FNV_SEED, b"ab"), fnv(FNV_SEED, b"ba"));
        assert_eq!(fnv(FNV_SEED, b"abc"), fnv(fnv(FNV_SEED, b"a"), b"bc"));
    }
}
