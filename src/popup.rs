//! Floating glass panels: window creation, reveal animation and a shared frame; each panel
//! only describes its content.

use super::*;
use std::collections::HashMap;

pub const TIMER_REVEAL: usize = 90;
pub const TIMER_TICK_P: usize = 91;
const TIMER_ANIM_P: usize = 92;
const REVEAL_MS: f32 = 320.0;
pub const WM_PANEL_DATA: u32 = WM_USER + 40;

pub fn ease_out(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }

/// Eased progress (0..1) of an item that enters `delay` seconds after the panel opens.
pub fn stagger(since: f32, delay: f32, dur: f32) -> f32 { ease_out(((since - delay) / dur).clamp(0.0, 1.0)) }

/// Staggered block entry: rises 10 px while fading in. Returns the previous transform for `rise_end`.
pub fn rise(rt: &ID2D1RenderTarget, k: f32) -> Matrix3x2 {
    let mut base = Matrix3x2::default();
    unsafe {
        rt.GetTransform(&mut base);
        let mut m = base;
        // Reduced motion: fade only, no rise
        if !crate::deskv3::reduced() { m.M32 += 10.0 * (1.0 - k) * base.M22; }
        rt.SetTransform(&m);
    }
    push_alpha(rt, k);
    base
}

pub fn rise_end(rt: &ID2D1RenderTarget, base: Matrix3x2) {
    unsafe { crate::popup::pop_layer(&rt); rt.SetTransform(&base); }
}

#[repr(C)]
struct AccentPolicy { state: u32, flags: u32, color: u32, anim: u32 }
#[repr(C)]
struct CompAttr { attr: u32, data: *mut core::ffi::c_void, size: usize }

/// Blur-behind glass via SetWindowCompositionAttribute; unlike the system backdrop it works on
/// frameless popups.
pub fn set_glass(hwnd: HWND) -> bool {
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return false };
        let Some(f) = windows::Win32::System::LibraryLoader::GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute")) else { return false };
        let f: unsafe extern "system" fn(HWND, *mut CompAttr) -> i32 = std::mem::transmute(f);
        // Accent state comes from the glass editor: 3 = BLURBEHIND (default), 4 = acrylic, 2 = no blur.
        // Color is AABBGGRR
        let c = crate::glass_theme::current();
        let mut ap = AccentPolicy { state: c.blur().0, flags: 0, color: glass_veil(light_theme(), c.tint()), anim: 0 };
        let mut d = CompAttr { attr: 19, data: &mut ap as *mut _ as _, size: size_of::<AccentPolicy>() };
        // Windows corners follow the glass radius (small with «Menos»)
        let corner: i32 = if c.panel_radius() < 8.0 { 3 } else { 2 };
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        f(hwnd, &mut d) != 0
    }
}

/// Blur veil (AABBGGRR): 0x10282828 dark / 0x30F4F4F4 light, alpha scaled by the glass tint.
pub fn glass_veil(light: bool, tint: f32) -> u32 {
    let (a, rgb) = if light { (0x30 as f32, 0xF4F4F4) } else { (0x10 as f32, 0x282828) };
    (((a * tint).round().clamp(0.0, 255.0) as u32) << 24) | rgb
}

/// Reapplies the current glass to visible panels and repaints them.
pub fn reapply_glass() {
    let hs: Vec<HWND> = HWNDS.lock().unwrap().iter().map(|(_, h)| HWND(*h as _)).collect();
    for h in hs {
        if unsafe { IsWindowVisible(h).as_bool() } {
            set_glass(h);
            unsafe { let _ = InvalidateRect(Some(h), None, false); }
        }
    }
}

/// Glass popup with Windows 11 rounded corners; layered so the whole window can fade in and out.
pub fn create_window(class: PCWSTR, title: PCWSTR, proc: WNDPROC) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW { lpfnWndProc: proc, hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap(), ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, class, title, WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst.into()), None).unwrap();
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let round: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        if !set_glass(hwnd) {
            let backdrop: i32 = 3;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as _, 4);
        }
        hwnd
    }
}

/// Tint painted over the glass (light: the blur already darkens).
pub const TINT: D2D1_COLOR_F = D2D1_COLOR_F { r: 0.16, g: 0.17, b: 0.19, a: 0.22 };

/// Forced theme for offscreen `panelshot`: -1 = follow Windows, 0 = dark, 1 = light.
static SHOT_LIGHT: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
pub(crate) fn set_shot_light(v: Option<bool>) { SHOT_LIGHT.store(v.map(|b| b as i8).unwrap_or(-1), Ordering::Relaxed); }

/// Whether Windows apps use the light theme; panels follow it.
pub fn light_theme() -> bool {
    use windows::Win32::System::Registry::*;
    match SHOT_LIGHT.load(Ordering::Relaxed) { 0 => return false, 1 => return true, _ => {} }
    unsafe {
        let mut v = 0u32; let mut sz = 4u32;
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz));
        v == 1
    }
}
/// Panel ink for the Windows theme (see `Ui::ink`).
pub fn panel_ink() -> f32 { if light_theme() { 1.0 } else { 0.0 } }
pub fn tint() -> D2D1_COLOR_F {
    let c = if light_theme() { rgba(0.97, 0.97, 0.98, 0.62) } else { TINT };
    D2D1_COLOR_F { a: (c.a * crate::glass_theme::current().tint()).min(0.97), ..c }
}

/// Glass sheen: faint white veil at the top and a 1 px edge lit from above (strength and radius from
/// the glass settings).
pub fn glass_edge(rt: &ID2D1RenderTarget, w: f32, h: f32, s: f32) {
    let c = crate::glass_theme::current();
    let (k, rad) = (c.border(), c.panel_radius());
    if k <= 0.0 { return; }
    let stops = |a: f32, b: f32| [D2D1_GRADIENT_STOP { position: 0.0, color: rgba(1.0, 1.0, 1.0, (a * k).min(1.0)) }, D2D1_GRADIENT_STOP { position: 1.0, color: rgba(1.0, 1.0, 1.0, (b * k).min(1.0)) }];
    unsafe {
        let grad = |a: f32, b: f32, y1: f32| -> Option<ID2D1LinearGradientBrush> {
            let col = rt.CreateGradientStopCollection(&stops(a, b), D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: 0.0 }, endPoint: Vector2 { X: 0.0, Y: y1 } }, None, &col).ok()
        };
        if let Some(sheen) = grad(0.07, 0.0, h * 0.45) { rt.FillRectangle(&rect(0.0, 0.0, w, h), &sheen); }
        let px = 1.0 / s;
        if let Some(edge) = grad(0.30, 0.08, h) {
            rt.DrawRoundedRectangle(&rrect(rect(px / 2.0, px / 2.0, w - px / 2.0, h - px / 2.0), rad), &edge, px, None);
        }
    }
}

/// Panel canvas on the shared GPU device; end frames with `end_to_window`.
pub fn make_target(hwnd: HWND) -> Option<crate::canvas::GdiCanvas> { crate::canvas::GdiCanvas::for_window(hwnd, scale_of(hwnd)) }

thread_local! {
    /// One Direct2D factory per thread. A GPU device costs ~15 driver threads, ~20 MB and ~540 handles on
    /// integrated AMD: windows draw on the one in `desk::shared` (see `canvas`).
    static FACTORY: std::cell::RefCell<Option<ID2D1Factory1>> = const { std::cell::RefCell::new(None) };
}

pub fn factory1() -> Option<ID2D1Factory1> {
    FACTORY.with(|f| {
        let mut f = f.borrow_mut();
        if f.is_none() { *f = unsafe { D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok() }; }
        f.clone()
    })
}

/// The shared factory as the base interface.
pub fn factory() -> Option<ID2D1Factory> {
    use windows::core::Interface;
    factory1()?.cast().ok()
}

// Running animation per panel: (start, x, y, entering, starting opacity)
thread_local! { static REVEALS: RefCell<HashMap<isize, (Instant, i32, i32, bool, f32)>> = RefCell::new(HashMap::new()); }
const HIDE_MS: f32 = 160.0;

fn cur_alpha(hwnd: HWND) -> f32 {
    let mut a = 0u8;
    unsafe { let _ = GetLayeredWindowAttributes(hwnd, None, Some(&mut a), None); }
    a as f32 / 255.0
}

/// Shows the panel, fading the whole window in.
pub fn begin(hwnd: HWND, x: i32, y: i32, w: i32, h: i32) {
    let s = scale_of(hwnd);
    // If it was closing, reopen from its current opacity
    let from = if unsafe { IsWindowVisible(hwnd).as_bool() } { cur_alpha(hwnd) } else { 0.0 };
    // Theme may have changed: reapply the veil
    set_glass(hwnd);
    // And the Win11 frame too, or a panel created in dark mode keeps a dark border on light glass
    let dark: i32 = (!light_theme()) as i32;
    unsafe { let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4); }
    REVEALS.with(|r| r.borrow_mut().insert(hwnd.0 as isize, (Instant::now(), x, y, true, from)));
    unsafe {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (from * 255.0) as u8, LWA_ALPHA);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
        let _ = s;
        crate::vsync::animate(hwnd, TIMER_REVEAL);
        let _ = InvalidateRect(Some(bar_hwnd()), None, false);
    }
}

/// Fades the panel out quickly, then hides it.
pub fn dismiss(hwnd: HWND) {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || closing(hwnd) { return; }
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let from = cur_alpha(hwnd);
        REVEALS.with(|m| m.borrow_mut().insert(hwnd.0 as isize, (Instant::now(), r.left, r.top, false, from)));
        crate::vsync::animate(hwnd, TIMER_REVEAL);
        let _ = InvalidateRect(Some(bar_hwnd()), None, false);
    }
}

/// Whether it is fading out.
pub fn closing(hwnd: HWND) -> bool { REVEALS.with(|r| r.borrow().get(&(hwnd.0 as isize)).is_some_and(|e| !e.3)) }

/// Visible and not closing: counts as open.
pub fn shown(hwnd: HWND) -> bool { let v = unsafe { IsWindowVisible(hwnd).as_bool() }; v && !closing(hwnd) }

/// Advances the animation (from WM_TIMER). true while running.
pub fn step(hwnd: HWND) -> bool {
    let Some((t0, _x, _y, entering, from)) = REVEALS.with(|r| r.borrow().get(&(hwnd.0 as isize)).copied()) else { unsafe { crate::vsync::stop(hwnd, TIMER_REVEAL); } return false };
    let ms = t0.elapsed().as_secs_f32() * 1000.0;
    let dur = if entering { REVEAL_MS } else { HIDE_MS };
    let t = (ms / dur).min(1.0);
    unsafe {
        if entering {
            // Opacity reaches full in 150 ms; the scale finishes later with a slight overshoot
            let a = from + (1.0 - from) * ease_out(ms / 150.0);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a * 255.0) as u8, LWA_ALPHA);
            if t >= 1.0 { crate::vsync::stop(hwnd, TIMER_REVEAL); REVEALS.with(|r| r.borrow_mut().remove(&(hwnd.0 as isize))); }
        } else {
            let a = from * (1.0 - ease_out(t));
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (a * 255.0) as u8, LWA_ALPHA);
            if t >= 1.0 {
                crate::vsync::stop(hwnd, TIMER_REVEAL);
                REVEALS.with(|r| r.borrow_mut().remove(&(hwnd.0 as isize)));
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = InvalidateRect(Some(bar_hwnd()), None, false);
            }
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    t < 1.0
}

/// Content scale during the animation: grows 0.94 → 1 on open, shrinks slightly on close; pivots on
/// the bar-side edge.
pub fn content_matrix(hwnd: HWND, w: f32) -> Matrix3x2 {
    // Reduced motion: window fade only
    if crate::deskv3::reduced() { return IDENTITY; }
    let sc = REVEALS.with(|r| r.borrow().get(&(hwnd.0 as isize)).map(|(t0, _, _, entering, from)| {
        let ms = t0.elapsed().as_secs_f32() * 1000.0;
        // Reopened mid-close (`from` > 0): start near full size instead of jumping to 0.94
        let lo = 0.94 + 0.06 * from.clamp(0.0, 1.0);
        if *entering { lo + (1.0 - lo) * crate::ease_back(ms / REVEAL_MS) } else { 1.0 - 0.035 * ease_out(ms / HIDE_MS) }
    })).unwrap_or(1.0);
    let px = w / 2.0;
    let py = if crate::bar_bottom() {
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(hwnd, &mut rc); }
        (rc.bottom - rc.top) as f32 / scale_of(hwnd)
    } else { 0.0 };
    Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: px * (1.0 - sc), M32: py * (1.0 - sc) }
}

/// Seconds since opening started (only while opening).
pub fn reveal_elapsed(hwnd: HWND) -> Option<f32> {
    REVEALS.with(|r| r.borrow().get(&(hwnd.0 as isize)).filter(|e| e.3).map(|e| e.0.elapsed().as_secs_f32()))
}

pub const IDENTITY: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };
/// The window carries the opacity, so content is always painted opaque.
pub fn alpha(_hwnd: HWND) -> f32 { 1.0 }

thread_local! {
    /// Open layers, innermost last: whether each one is a real Direct2D layer.
    static LAYERS: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
}

/// Opens a Direct2D layer; close it with `pop_layer`.
pub fn push_layer(rt: &ID2D1RenderTarget, lp: &D2D1_LAYER_PARAMETERS) {
    LAYERS.with(|l| l.borrow_mut().push(true));
    unsafe { rt.PushLayer(lp, None); }
}

/// Closes the last layer opened with `push_layer`, `push_alpha` or `push_reveal`.
pub fn pop_layer(rt: &ID2D1RenderTarget) {
    if LAYERS.with(|l| l.borrow_mut().pop()) != Some(false) { unsafe { rt.PopLayer(); } }
}

/// Opacity for what is drawn until `pop_layer`. At full opacity there is no layer: each one takes
/// an offscreen image the size of the window, and at rest almost everything is opaque.
pub fn push_alpha(rt: &ID2D1RenderTarget, a: f32) {
    if a >= 0.9995 { return LAYERS.with(|l| l.borrow_mut().push(false)); }
    use std::mem::ManuallyDrop;
    let lp = D2D1_LAYER_PARAMETERS {
        contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
        geometricMask: ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
        opacity: a,
        opacityBrush: ManuallyDrop::new(None),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    crate::popup::push_layer(rt, &lp);
}

/// On open, a soft edge sweeps down the panel in 260 ms revealing rows; otherwise a plain layer
/// with opacity `a`.
pub fn push_reveal(rt: &ID2D1RenderTarget, hwnd: HWND, h: f32, a: f32) {
    use std::mem::ManuallyDrop;
    // No sweep when reopened mid-close (`from` > 0): content was already visible
    let t = REVEALS.with(|r| r.borrow().get(&(hwnd.0 as isize)).filter(|e| e.3 && e.4 <= 0.0).map(|e| e.0.elapsed().as_secs_f32() / 0.26));
    let Some(t) = t.filter(|t| *t < 1.0 && !crate::deskv3::reduced()) else { return push_alpha(rt, a) };
    const SOFT: f32 = 70.0;
    let edge = -SOFT + (h + 2.0 * SOFT) * ease_out(t);
    let brush: Option<ID2D1Brush> = unsafe {
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: rgba(1.0, 1.0, 1.0, 1.0) },
            D2D1_GRADIENT_STOP { position: 1.0, color: rgba(1.0, 1.0, 1.0, 0.0) },
        ];
        rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok().and_then(|col| {
            rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: edge - SOFT }, endPoint: Vector2 { X: 0.0, Y: edge } }, None, &col).ok()
        }).and_then(|b| windows::core::Interface::cast(&b).ok())
    };
    let Some(brush) = brush else { return push_alpha(rt, a) };
    let mut lp = D2D1_LAYER_PARAMETERS {
        contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
        geometricMask: ManuallyDrop::new(None),
        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
        maskTransform: IDENTITY,
        opacity: a,
        opacityBrush: ManuallyDrop::new(Some(brush)),
        layerOptions: D2D1_LAYER_OPTIONS_NONE,
    };
    unsafe { crate::popup::push_layer(&rt, &lp); ManuallyDrop::drop(&mut lp.opacityBrush); }
}

pub struct Fonts {
    pub big: IDWriteTextFormat, pub name: IDWriteTextFormat, pub lbl: IDWriteTextFormat, pub sub: IDWriteTextFormat,
    pub small: IDWriteTextFormat, pub val: IDWriteTextFormat, pub icon: IDWriteTextFormat, pub icon_l: IDWriteTextFormat, pub icon_xl: IDWriteTextFormat,
    /// Typed text (search box).
    pub q: IDWriteTextFormat,
}

/// Ink color (see `Ui::ink`).
pub fn ink_color(ink: f32, a: f32) -> D2D1_COLOR_F {
    let c = 1.0 - 0.93 * ink;
    // Faint black barely shows: with dark ink, low opacities are boosted along a curve while high ones
    // barely change, keeping primary/secondary contrast
    let a = a.clamp(0.0, 1.0);
    rgba(c, c, c, if ink > 0.0 { a.powf(1.0 - 0.38 * ink) } else { a })
}

/// Panel response to input. `Run` executes outside the panel borrow and keeps it open (then repaints).
pub enum Re { Stay, Close, CloseRun(Box<dyn FnOnce()>), Run(Box<dyn FnOnce()>) }

pub trait Content {
    fn size(&self) -> (f32, f32);
    fn paint(&mut self, ui: &mut Ui);
    fn click(&mut self, id: u32, right: bool) -> Re;
    fn shown(&mut self) {}
    /// Every second while open. true = repaint.
    fn tick(&mut self) -> bool { false }
    /// Worker thread data arrived (WM_PANEL_DATA).
    fn data(&mut self) {}
    fn wheel(&mut self, _delta: i32) -> bool { false }
    /// true while the content runs its own animation (requests frames).
    fn animating(&self) -> bool { false }
    /// Key press. None = unused (Escape closes the panel).
    fn key(&mut self, _vk: u16) -> Option<Re> { None }
    /// Typed character (WM_CHAR). true = repaint.
    fn chr(&mut self, _c: char) -> bool { false }
    /// Typed character that may act (open, close…) outside the panel borrow; asked before `chr`.
    fn text(&mut self, _c: char) -> Option<Re> { None }
    /// Left button and mouse move in panel DIPs, for text fields and drags. Arrives before `click`.
    fn mouse(&mut self, _ev: Mouse, _x: f32, _y: f32) -> bool { false }
    /// Ms until the next frame needed while idle (caret blink, search debounce). None = none.
    fn wake_ms(&self) -> Option<u32> { None }
    /// Caret of the edited field (x, top y, height), to place the IME window.
    fn caret(&self) -> Option<(f32, f32, f32)> { None }
}

/// Left button event (see `Content::mouse`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mouse { Down, Move, Up }

pub struct Ui<'a> {
    pub p: Painter<'a>,
    pub rt: &'a ID2D1RenderTarget,
    pub f: &'a Fonts,
    #[allow(dead_code)]
    pub w: f32,
    pub s: f32,
    pub hover: Option<u32>,
    /// Shadow under text and icons (floating widgets without background, readable on any image)
    pub shadow: Option<ID2D1Brush>,
    /// Animated hover glow per zone (0..1).
    pub glow: HashMap<u32, f32>,
    pub hits: Vec<(D2D_RECT_F, u32)>,
    pub white: ID2D1Brush, pub dim: ID2D1Brush, pub faint: ID2D1Brush, pub card: ID2D1Brush, pub card_edge: ID2D1Brush,
    pub off: ID2D1Brush, pub on: ID2D1Brush, pub hov: ID2D1Brush, pub track: ID2D1Brush,
    /// Ink: 0 = white text (dark backgrounds), 1 = near-black text (light backgrounds).
    pub ink: f32,
}

impl Ui<'_> {
    pub fn brush(&self, c: D2D1_COLOR_F) -> ID2D1Brush { self.p.brush(c) }
    /// Text vertically centred by cap height in [top, top+bh].
    pub fn text(&self, f: &IDWriteTextFormat, t: &str, x: f32, top: f32, bh: f32, b: &ID2D1Brush) {
        let cap = self.p.text_top(f) - 50.0;
        self.halo(f, t, x, top + bh / 2.0 + cap);
        self.p.draw_at(f, t, x, top + bh / 2.0 + cap, b, None);
    }
    /// Soft text shadow built from several faint offset passes. Floating widgets only.
    fn halo(&self, f: &IDWriteTextFormat, t: &str, x: f32, y: f32) {
        let Some(sh) = &self.shadow else { return };
        let o = 1.3 / self.s.max(0.5); // just over one physical pixel
        for (dx, dy) in [(-o, o * 0.5), (o, o * 0.5), (0.0, o), (0.0, o * 2.0)] {
            self.p.draw_at(f, t, x + dx, y + dy, sh, None);
        }
    }
    pub fn text_c(&self, f: &IDWriteTextFormat, t: &str, cx: f32, top: f32, bh: f32, b: &ID2D1Brush) {
        let w = self.p.width(f, t);
        self.text(f, t, cx - w / 2.0, top, bh, b);
    }
    pub fn text_r(&self, f: &IDWriteTextFormat, t: &str, right: f32, top: f32, bh: f32, b: &ID2D1Brush) {
        let w = self.p.width(f, t);
        self.text(f, t, right - w, top, bh, b);
    }
    pub fn glyph(&self, f: &IDWriteTextFormat, g: &str, x: f32, top: f32, bw: f32, bh: f32, b: &ID2D1Brush) {
        let [l, t, iw, ih] = self.p.ink(f, g);
        let (gx, gy) = (x + (bw - iw) / 2.0 - l, self.p.snap(top + bh / 2.0 - ih / 2.0 - t));
        self.halo(f, g, gx, gy);
        self.p.draw_at(f, g, gx, gy, b, None);
    }
    /// Content zone with no box, only a soft hover highlight.
    pub fn card(&self, r: D2D_RECT_F, hot: bool) {
        if hot { unsafe { self.rt.FillRoundedRectangle(&rrect(r, 10.0), &self.hov); } }
    }
    pub fn sep(&self, y: f32) {
        let px = 1.0 / self.s;
        unsafe { self.rt.FillRectangle(&rect(16.0, y, self.w - 16.0, y + px), &self.card_edge); }
    }
    pub fn hit(&mut self, r: D2D_RECT_F, id: u32) { self.hits.push((r, id)); }
    pub fn is_hot(&self, id: u32) -> bool { self.hover == Some(id) }
    /// Current animated hover glow of a zone (0..1).
    pub fn heat(&self, id: u32) -> f32 { self.glow.get(&id).copied().unwrap_or(0.0) }
    /// Ink brush with the given opacity.
    pub fn wa(&self, a: f32) -> ID2D1Brush { self.p.brush(self.ic(a)) }
    pub fn ic(&self, a: f32) -> D2D1_COLOR_F { ink_color(self.ink, a) }
    /// Background for labels floating over charts (contrasts with the ink).
    pub fn chip(&self) -> ID2D1Brush { let k = self.ink; self.p.brush(rgba(k, k, k, 0.5 + 0.3 * k)) }
    /// Boxless zone that fades in with `heat`.
    pub fn card_k(&self, r: D2D_RECT_F, k: f32) {
        if k > 0.01 { unsafe { self.rt.FillRoundedRectangle(&rrect(r, 10.0), &self.wa(0.07 * k)); } }
    }
    /// Rounded button with text and optional glyph.
    pub fn button(&mut self, r: D2D_RECT_F, glyph: Option<&str>, label: &str, id: u32, active: bool) {
        let k = self.heat(id);
        unsafe {
            let rad = ((r.bottom - r.top) / 2.0).min(10.0);
            if active { self.rt.FillRoundedRectangle(&rrect(r, rad), &self.on); }
            else { self.rt.FillRoundedRectangle(&rrect(r, rad), &self.wa(0.075 + 0.075 * k)); }
        }
        let lw = self.p.width(&self.f.lbl, label);
        let gw = match (glyph.is_some(), label.is_empty()) { (true, true) => 16.0, (true, false) => 20.0, _ => 0.0 };
        let x0 = (r.left + r.right) / 2.0 - (lw + gw) / 2.0;
        if let Some(g) = glyph { self.glyph(&self.f.icon, g, x0, r.top, 16.0, r.bottom - r.top, &self.white); }
        self.text(&self.f.lbl, label, x0 + gw, r.top, r.bottom - r.top, &self.white);
        self.hit(r, id);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind { Calendar, Weather, Wifi, Bluetooth, Search, Settings, Start }

struct Pw {
    hwnd: HWND,
    kind: Kind,
    target: Option<crate::canvas::GdiCanvas>,
    dw: IDWriteFactory,
    cache: RefCell<Caches>,
    f: Fonts,
    hits: Vec<(D2D_RECT_F, u32)>,
    hover: Option<u32>,
    content: Option<Box<dyn Content>>,
    anchor_right: i32,
    size: (f32, f32),
    hidden_at: Option<Instant>,
    return_to: HWND,
    glow: HashMap<u32, f32>,
    last_paint: Instant,
}

thread_local! { static PANELS: RefCell<Vec<Pw>> = const { RefCell::new(Vec::new()) }; }
static HWNDS: Mutex<Vec<(Kind, isize)>> = Mutex::new(Vec::new());

/// Panel window, so its worker thread can post WM_PANEL_DATA.
pub fn hwnd_of(k: Kind) -> Option<HWND> { HWNDS.lock().unwrap().iter().find(|(x, _)| *x == k).map(|(_, h)| HWND(*h as _)) }

pub fn notify(k: Kind) { if let Some(h) = hwnd_of(k) { unsafe { let _ = PostMessageW(Some(h), WM_PANEL_DATA, WPARAM(0), LPARAM(0)); } } }

/// Currently open panel (to highlight its bar button).
pub fn open_kind() -> Option<Kind> {
    PANELS.with(|p| p.borrow().iter().find(|w| shown(w.hwnd)).map(|w| w.kind))
}

fn new_content(k: Kind) -> Box<dyn Content> {
    match k {
        Kind::Calendar => Box::new(calendar::Calendar::new()),
        Kind::Weather => Box::new(weather::WeatherPanel::new()),
        Kind::Wifi => Box::new(wifi::WifiPanel::new()),
        Kind::Bluetooth => Box::new(bluetooth::BtPanel::new()),
        Kind::Search => Box::new(search::SearchPanel::new()),
        Kind::Settings => Box::new(settings::Settings::new()),
        Kind::Start => Box::new(start::StartPanel::new()),
    }
}

/// Creates the hidden windows up front so panels open instantly.
pub fn prewarm() { for k in [Kind::Calendar, Kind::Weather, Kind::Wifi, Kind::Bluetooth, Kind::Search] { ensure(k); } }

fn ensure(k: Kind) {
    if PANELS.with(|p| p.borrow().iter().any(|w| w.kind == k)) { return; }
    let hwnd = create_window(w!("GlassbarPanel"), w!("Glassbar"), Some(wndproc));
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
    let f = panel_fonts(&dw);
    HWNDS.lock().unwrap().push((k, hwnd.0 as isize));
    let pw = Pw { hwnd, kind: k, target: None, dw, cache: RefCell::new(Caches::default()), f, hits: Vec::new(), hover: None,
        content: Some(new_content(k)), anchor_right: 0, size: (300.0, 300.0), hidden_at: None, return_to: HWND::default(), glow: HashMap::new(), last_paint: Instant::now() };
    PANELS.with(|p| p.borrow_mut().push(pw));
}

/// Fresh panel content without a window (offscreen rendering).
pub(crate) fn shot_content(k: Kind) -> Box<dyn Content> { new_content(k) }

/// Paints a whole open panel into `rt` as its window would, with no hover (`panelshot`).
pub(crate) fn shot_paint(rt: &ID2D1RenderTarget, dw: &IDWriteFactory, cache: &RefCell<Caches>, f: &Fonts, c: &mut dyn Content, s: f32) {
    let (pw, ph) = c.size();
    let p = Painter { rt, dw, cache, h: 100.0, s };
    let ink = panel_ink();
    let mut ui = Ui {
        glow: HashMap::new(),
        white: p.brush(ink_color(ink, 0.95)), dim: p.brush(ink_color(ink, 0.55)), faint: p.brush(ink_color(ink, 0.30)),
        card: p.brush(ink_color(ink, 0.075)), card_edge: p.brush(ink_color(ink, 0.09)),
        off: p.brush(ink_color(ink, 0.13)), on: p.brush(crate::profiles::accent(1.0)),
        hov: p.brush(ink_color(ink, 0.07)), track: p.brush(ink_color(ink, 0.14)), ink,
        p, rt, f, w: pw, s, hover: None, hits: Vec::new(), shadow: None,
    };
    unsafe {
        let tint = ui.brush(tint());
        rt.FillRectangle(&rect(0.0, 0.0, pw, ph), &tint);
        glass_edge(rt, pw, ph, s);
        push_alpha(rt, 1.0);
        c.paint(&mut ui);
        crate::popup::pop_layer(&rt);
    }
}

pub(crate) fn panel_fonts(dw: &IDWriteFactory) -> Fonts {
    let mk = |fam, size, wt| make_format(dw, fam, size, wt);
    Fonts {
        big: mk(FONT, 30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        name: mk(FONT, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        lbl: mk(FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        sub: mk(FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL),
        small: mk(FONT, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        val: mk(FONT, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        icon: mk(ICONS, 14.0, DWRITE_FONT_WEIGHT_NORMAL),
        icon_l: mk(ICONS, 16.0, DWRITE_FONT_WEIGHT_NORMAL),
        icon_xl: mk(ICONS, 30.0, DWRITE_FONT_WEIGHT_NORMAL),
        q: mk(FONT, 19.0, DWRITE_FONT_WEIGHT_NORMAL),
    }
}

fn with_pw<R>(hwnd: HWND, f: impl FnOnce(&mut Pw) -> R) -> Option<R> {
    PANELS.with(|p| p.borrow_mut().iter_mut().find(|w| w.hwnd == hwnd).map(f))
}

/// Opens or closes a panel. `anchor_right`: button's right edge in screen pixels.
pub fn toggle(k: Kind, anchor_right: i32) {
    ensure(k);
    let Some(hwnd) = hwnd_of(k) else { return };
    let vis = shown(hwnd);
    if vis { hide(hwnd, true); return; }
    let just = with_pw(hwnd, |w| w.hidden_at.is_some_and(|t| t.elapsed() < Duration::from_millis(350))).unwrap_or(false);
    if just { return; }
    // One panel at a time
    let others: Vec<HWND> = PANELS.with(|p| p.borrow().iter().filter(|w| w.kind != k).map(|w| w.hwnd).collect());
    for o in others { hide(o, false); }
    let size = with_pw(hwnd, |w| {
        w.anchor_right = anchor_right;
        w.return_to = last_fg();
        w.hover = None;
        w.glow.clear();
        if let Some(c) = w.content.as_mut() { c.shown(); w.size = c.size(); }
        w.target = None;
        w.size
    });
    let Some((pw, ph)) = size else { return };
    let s = scale_of(bar_hwnd());
    let (wpx, hpx) = ((pw * s) as i32, (ph * s) as i32);
    let pm = crate::displays::bar_display();
    let x = (anchor_right - wpx).clamp(pm.rc.left + (8.0 * s) as i32, (pm.rc.right - wpx - (8.0 * s) as i32).max(pm.rc.left + (8.0 * s) as i32));
    begin(hwnd, x, crate::panel_y(hpx, s), wpx, hpx);
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER_TICK_P, 1000, None);
    }
}

pub fn hide_all() {
    let all: Vec<HWND> = PANELS.with(|p| p.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { hide(h, false); }
}

/// Win32 calls go outside the borrow: ShowWindow sends WM_ACTIVATE synchronously.
fn hide(hwnd: HWND, restore: bool) {
    crate::shortcuts::stop_recording();
    let ret = with_pw(hwnd, |w| { w.hidden_at = Some(Instant::now()); w.return_to });
    unsafe {
        if !shown(hwnd) { return; }
        let _ = KillTimer(Some(hwnd), TIMER_TICK_P);
        dismiss(hwnd);
        let _ = InvalidateRect(Some(bar_hwnd()), None, false);
        if restore {
            if let Some(r) = ret {
                let fg = GetForegroundWindow();
                if (fg.0.is_null() || sys::window_pid(fg) == std::process::id()) && !r.0.is_null() { let _ = SetForegroundWindow(r); }
            }
        }
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        let a = alpha(hwnd);
        with_pw(hwnd, |w| {
            if w.target.is_none() { w.target = make_target(hwnd); }
            let Some(rt) = w.target.clone() else { return };
            let s = scale_of(hwnd);
            let (pw, ph) = w.size;
            // Hover glow fade: fast in, slower out
            let dt = crate::card::step(w.last_paint.elapsed().as_secs_f32().min(1.0 / 30.0));
            w.last_paint = Instant::now();
            if let Some(h) = w.hover { w.glow.entry(h).or_insert(0.0); }
            let mut moving = false;
            for (id, v) in w.glow.iter_mut() {
                let t = if w.hover == Some(*id) { 1.0 } else { 0.0 };
                let tau = if t > *v { 0.05 } else { 0.14 };
                if (t - *v).abs() < 0.01 { *v = t; } else { *v += (t - *v) * (1.0 - (-dt / tau).exp()); moving = true; }
            }
            w.glow.retain(|_, v| *v > 0.0);
            let p = Painter { rt: &rt, dw: &w.dw, cache: &w.cache, h: 100.0, s };
            let ink = panel_ink();
            let mut ui = Ui {
                glow: w.glow.clone(),
                white: p.brush(ink_color(ink, 0.95)), dim: p.brush(ink_color(ink, 0.55)), faint: p.brush(ink_color(ink, 0.30)),
                card: p.brush(ink_color(ink, 0.075)), card_edge: p.brush(ink_color(ink, 0.09)),
                off: p.brush(ink_color(ink, 0.13)), on: p.brush(crate::profiles::accent(1.0)),
                hov: p.brush(ink_color(ink, 0.07)), track: p.brush(ink_color(ink, 0.14)), ink,
                p, rt: &rt, f: &w.f, w: pw, s, hover: w.hover, hits: Vec::new(), shadow: None,
            };
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let tint = ui.brush(tint());
            rt.FillRectangle(&rect(0.0, 0.0, pw, ph), &tint);
            glass_edge(&rt, pw, ph, s);
            rt.SetTransform(&content_matrix(hwnd, pw));
            push_reveal(&rt, hwnd, ph, a);
            if let Some(c) = w.content.as_mut() { c.paint(&mut ui); }
            crate::popup::pop_layer(&rt);
            if moving || w.content.as_ref().is_some_and(|c| c.animating()) || REVEALS.with(|r| r.borrow().contains_key(&(hwnd.0 as isize))) {
                crate::vsync::animate(hwnd, TIMER_ANIM_P);
            } else if let Some(ms) = w.content.as_ref().and_then(|c| c.wake_ms()) {
                SetTimer(Some(hwnd), TIMER_ANIM_P, ms.clamp(10, 5000), None);
            }
            rt.SetTransform(&IDENTITY);
            w.hits = std::mem::take(&mut ui.hits);
            drop(ui);
            // On failure, retry with a fresh target so stale content never stays on screen
            if rt.end_to_window(hwnd).is_err() { w.target = None; let _ = InvalidateRect(Some(hwnd), None, false); }
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

fn hit_at(hwnd: HWND, lp: LPARAM) -> Option<u32> {
    let s = scale_of(hwnd);
    let x = (lp.0 & 0xFFFF) as i16 as f32 / s;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s;
    with_pw(hwnd, |w| w.hits.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, i)| *i)).flatten()
}

/// Resizes the window to the content, anchored to its right edge.
fn resize_if_needed(hwnd: HWND) {
    let r = with_pw(hwnd, |w| {
        let n = w.content.as_ref().map(|c| c.size()).unwrap_or(w.size);
        let ch = n != w.size;
        if ch { w.size = n; }
        (ch, n, w.anchor_right)
    });
    let Some((true, (pw, ph), ar)) = r else { return };
    unsafe {
        let s = scale_of(hwnd);
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let (wpx, hpx) = ((pw * s) as i32, (ph * s) as i32);
        let pm = crate::displays::bar_display();
        let x = (ar - wpx).clamp(pm.rc.left + (8.0 * s) as i32, (pm.rc.right - wpx - (8.0 * s) as i32).max(pm.rc.left + (8.0 * s) as i32));
        // With the bar at the bottom, grow upwards keeping the bottom edge by the bar
        let top = if crate::bar_bottom() { wr.bottom - hpx } else { wr.top };
        let _ = SetWindowPos(hwnd, None, x, top, wpx, hpx, SWP_NOZORDER | SWP_NOACTIVATE);
        REVEALS.with(|r| if let Some(e) = r.borrow_mut().get_mut(&(hwnd.0 as isize)) { e.1 = x; e.2 = top; });
        // Resize the target instead of recreating it: recreating per keystroke stuttered and could
        // leave stale content if the first frame failed
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let sz = D2D_SIZE_U { width: (rc.right - rc.left) as u32, height: (rc.bottom - rc.top) as u32 };
        with_pw(hwnd, |w| if let Some(t) = &w.target { if !t.resize(sz.width, sz.height) { w.target = None; } });
        let _ = InvalidateRect(Some(hwnd), None, false);
        // Paint now, or DWM may show a frame with the new size and old content
        let _ = UpdateWindow(hwnd);
    }
}

/// Forwards the mouse to the content in panel DIPs. true = repaint.
fn mouse_to(hwnd: HWND, ev: Mouse, lp: LPARAM) -> bool {
    let s = scale_of(hwnd);
    let x = (lp.0 & 0xFFFF) as i16 as f32 / s;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s;
    with_pw(hwnd, |w| w.content.as_mut().map(|c| c.mouse(ev, x, y)).unwrap_or(false)).unwrap_or(false)
}

/// Places the IME composition and candidate windows at the edited field's caret.
fn ime_at_caret(hwnd: HWND) {
    use windows::Win32::UI::Input::Ime::*;
    let Some((x, y, h)) = with_pw(hwnd, |w| w.content.as_ref().and_then(|c| c.caret())).flatten() else { return };
    let s = scale_of(hwnd);
    let pt = POINT { x: (x * s) as i32, y: (y * s) as i32 };
    unsafe {
        let imc = ImmGetContext(hwnd);
        if imc.is_invalid() { return; }
        let cf = COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: pt, rcArea: RECT::default() };
        let _ = ImmSetCompositionWindow(imc, &cf);
        let cand = CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_CANDIDATEPOS, ptCurrentPos: POINT { x: pt.x, y: pt.y + (h * s) as i32 + 2 }, rcArea: RECT::default() };
        let _ = ImmSetCandidateWindow(imc, &cand);
        let _ = ImmReleaseContext(hwnd, imc);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_ACTIVATE => { if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE { hide(hwnd, false); } LRESULT(0) }
            // Fade-out finished: hidden panels keep no GPU target or text caches
            WM_SHOWWINDOW if wp.0 == 0 => {
                let _ = PANELS.try_with(|p| if let Ok(mut p) = p.try_borrow_mut() { if let Some(w) = p.iter_mut().find(|w| w.hwnd == hwnd) { w.target = None; w.cache.replace(Caches::default()); w.glow.clear(); } });
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            // Settings is recording a shortcut: the key (Alt included) goes there
            WM_KEYDOWN | WM_SYSKEYDOWN if crate::shortcuts::recording().is_some() => {
                crate::shortcuts::on_key(wp.0 as u16);
                crate::settings::refresh();
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let k = wp.0 as u16;
                let re = with_pw(hwnd, |w| w.content.as_mut().and_then(|c| c.key(k))).flatten();
                match re {
                    Some(Re::Close) => hide(hwnd, true),
                    Some(Re::CloseRun(f)) => { hide(hwnd, false); f(); }
                    Some(Re::Run(f)) => { f(); resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                    Some(Re::Stay) => { resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                    None => if k == VK_ESCAPE.0 { hide(hwnd, true); },
                }
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wp.0 as u32) {
                    match with_pw(hwnd, |w| w.content.as_mut().and_then(|x| x.text(c))).flatten() {
                        Some(Re::Close) => { hide(hwnd, true); return LRESULT(0); }
                        Some(Re::CloseRun(f)) => { hide(hwnd, false); f(); return LRESULT(0); }
                        Some(Re::Run(f)) => { f(); resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); return LRESULT(0); }
                        Some(Re::Stay) => return LRESULT(0),
                        None => {}
                    }
                    let r = with_pw(hwnd, |w| w.content.as_mut().map(|x| x.chr(c)).unwrap_or(false)).unwrap_or(false);
                    if r { resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                if wp.0 == TIMER_REVEAL { step(hwnd); }
                else if wp.0 == TIMER_ANIM_P { crate::vsync::stop(hwnd, TIMER_ANIM_P); let _ = InvalidateRect(Some(hwnd), None, false); }
                else if wp.0 == TIMER_TICK_P {
                    let r = with_pw(hwnd, |w| w.content.as_mut().map(|c| c.tick()).unwrap_or(false)).unwrap_or(false);
                    if r { resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                LRESULT(0)
            }
            WM_PANEL_DATA => {
                with_pw(hwnd, |w| if let Some(c) = w.content.as_mut() { c.data(); });
                resize_if_needed(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetCapture(hwnd);
                if mouse_to(hwnd, Mouse::Down, lp) { let _ = InvalidateRect(Some(hwnd), None, false); }
                LRESULT(0)
            }
            // Keep IME (Chinese, Japanese…) composition at the caret
            0x010D /* WM_IME_STARTCOMPOSITION */ | 0x010F /* WM_IME_COMPOSITION */ => {
                ime_at_caret(hwnd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_MOUSEMOVE => {
                if mouse_to(hwnd, Mouse::Move, lp) { let _ = InvalidateRect(Some(hwnd), None, false); }
                let h = hit_at(hwnd, lp);
                let ch = with_pw(hwnd, |w| { let c = w.hover != h; w.hover = h; c }).unwrap_or(false);
                if ch { let _ = InvalidateRect(Some(hwnd), None, false); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            0x02A3 => { with_pw(hwnd, |w| w.hover = None); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                let r = with_pw(hwnd, |w| w.content.as_mut().map(|c| c.wheel(d)).unwrap_or(false)).unwrap_or(false);
                if r { resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if msg == WM_LBUTTONUP {
                    let _ = windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture();
                    if mouse_to(hwnd, Mouse::Up, lp) { let _ = InvalidateRect(Some(hwnd), None, false); }
                }
                if let Some(id) = hit_at(hwnd, lp) {
                    // Content decides; Win32 calls happen afterwards, outside the borrow
                    let re = with_pw(hwnd, |w| w.content.as_mut().map(|c| c.click(id, msg == WM_RBUTTONUP))).flatten();
                    match re {
                        Some(Re::Close) => hide(hwnd, true),
                        Some(Re::CloseRun(f)) => { hide(hwnd, false); f(); }
                        Some(Re::Run(f)) => { f(); resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                        _ => { resize_if_needed(hwnd); let _ = InvalidateRect(Some(hwnd), None, false); }
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
