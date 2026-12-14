//! Mission Control: a fullscreen layer where every window flies into a grid (live DWM thumbnails) under
//! a strip of virtual desktops. Layout logic lives in `grid`, window-free and tested.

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

/// (x, y, width, height)
pub type Area = [f32; 4];

/// Open/close duration (s).
const DURATION: f32 = 0.30;
const MAX: usize = 36;
/// Height of the desktops strip and margins (DIP).
const STRIP: f32 = 64.0;
const MARGIN: f32 = 48.0;
const GAP: f32 = 28.0;
/// Room under each thumbnail for its title (DIP).
const TITLE_H: f32 = 30.0;
const T_ANIM: usize = 1;
const T_TEST: usize = 2;

/// Lays out windows of real size `sizes` in `area`: tries every row count and keeps the one giving the
/// largest thumbnails (never larger than the window). The last row is centered. `footer`: gap below each.
pub fn grid(sizes: &[(f32, f32)], area: Area, gap: f32, footer: f32) -> Vec<Area> {
    let n = sizes.len();
    if n == 0 { return Vec::new(); }
    let cell = |rows: usize| {
        let cols = n.div_ceil(rows);
        let cw = (area[2] - gap * (cols as f32 - 1.0)) / cols as f32;
        let ch = (area[3] - gap * (rows as f32 - 1.0)) / rows as f32 - footer;
        (cols, cw.max(1.0), ch.max(1.0))
    };
    let scale = |(w, h): (f32, f32), cw: f32, ch: f32| (cw / w.max(1.0)).min(ch / h.max(1.0)).min(1.0);
    let mut best = (1usize, f32::MIN);
    for rows in 1..=n {
        let (_, cw, ch) = cell(rows);
        let total: f32 = sizes.iter().map(|&t| { let k = scale(t, cw, ch); k * k * t.0 * t.1 }).sum();
        if total > best.1 * 1.0001 { best = (rows, total); }
    }
    let rows = best.0;
    let (cols, cw, ch) = cell(rows);
    let total_h = rows as f32 * (ch + footer) + gap * (rows as f32 - 1.0);
    let y0 = area[1] + (area[3] - total_h) / 2.0;
    sizes.iter().enumerate().map(|(i, &t)| {
        let (f, c) = (i / cols, i % cols);
        let in_row = if f == rows - 1 { n - f * cols } else { cols };
        let row_w = in_row as f32 * cw + gap * (in_row as f32 - 1.0);
        let x0 = area[0] + (area[2] - row_w) / 2.0;
        let k = scale(t, cw, ch);
        let (w, h) = (t.0 * k, t.1 * k);
        let (cx, cy) = (x0 + c as f32 * (cw + gap) + cw / 2.0, y0 + f as f32 * (ch + footer + gap) + ch / 2.0);
        [cx - w / 2.0, cy - h / 2.0, w, h]
    }).collect()
}

/// Ease-out cubic (reversed when closing).
fn ease(p: f32) -> f32 { let q = 1.0 - p.clamp(0.0, 1.0); 1.0 - q * q * q }

fn lerp_box(a: Area, b: Area, k: f32) -> Area { [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k, a[3] + (b[3] - a[3]) * k] }

struct Win {
    hwnd: HWND,
    title: String,
    id: Option<isize>,
    /// Thumbnail source crop (without the Windows 11 invisible border)
    src: Option<RECT>,
    /// Where the window is and where it goes (layer px)
    from: Area,
    to: Area,
}

/// What to do once closing finishes.
#[derive(Clone, Copy, PartialEq)]
enum Then { Nothing, Activate(isize), Desktop(i32), New }

struct Mc {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    s: f32,
    /// Layer size (px)
    size: (f32, f32),
    wins: Vec<Win>,
    desktops: Vec<(String, bool)>,
    /// Box of each desktop chip plus the "+" (DIP)
    chips: Vec<Area>,
    /// Progress 0..1 and direction
    p: f32,
    opening: bool,
    last: Instant,
    then: Then,
    hover: Option<usize>,
    hover_chip: Option<usize>,
    wallpaper: Option<ID2D1Bitmap>,
    fonts: Option<(IDWriteTextFormat, IDWriteTextFormat)>,
    dw: Option<IDWriteFactory>,
}

static TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static TEST_STEP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

thread_local! { static MC: RefCell<Option<Mc>> = const { RefCell::new(None) }; }

fn with<R>(f: impl FnOnce(&mut Mc) -> R) -> Option<R> { MC.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

pub fn is_open() -> bool { with(|_| ()).is_some() }

/// The hotkey: open, or close if already open.
pub fn toggle() { if is_open() { close(Then::Nothing); } else { open(); } }

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(c: Area) -> D2D_RECT_F { D2D_RECT_F { left: c[0], top: c[1], right: c[0] + c[2], bottom: c[1] + c[3] } }

/// Visible window rect (without its invisible border) and the thumbnail crop.
fn frame(h: HWND, id: isize) -> (RECT, Option<RECT>) {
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

fn open() {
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
        let class = w!("GlassbarMissionControl");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, class, w!("Mission Control"), WS_POPUP,
            m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, Some(hinst.into()), None) else { return };
        let size = ((m.right - m.left) as f32, (m.bottom - m.top) as f32);
        // Front to back, skipping minimized windows (they have no image)
        let mut wins = Vec::new();
        for v in sys::app_windows().into_iter().filter(|v| !IsIconic(*v).as_bool()).take(MAX) {
            let Ok(id) = DwmRegisterThumbnail(h, v) else { continue };
            let (r, src) = frame(v, id);
            if r.right - r.left < 60 || r.bottom - r.top < 40 { let _ = DwmUnregisterThumbnail(id); continue; }
            let from = [(r.left - m.left) as f32, (r.top - m.top) as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32];
            wins.push(Win { hwnd: v, title: crate::search_extra::win_title(v), id: Some(id), src, from, to: from });
        }
        // Grid in the space below the desktops strip
        let area = [MARGIN * s, (STRIP + MARGIN * 0.6) * s, size.0 - 2.0 * MARGIN * s, size.1 - (STRIP + MARGIN * 1.4) * s];
        let sizes: Vec<(f32, f32)> = wins.iter().map(|v| (v.from[2], v.from[3])).collect();
        for (v, c) in wins.iter_mut().zip(grid(&sizes, area, GAP * s, TITLE_H * s)) { v.to = c; }
        let gpu = desk::make_target_s(h, s);
        let dw: Option<IDWriteFactory> = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok();
        let fonts = dw.as_ref().and_then(|dw| {
            let f = |t: f32, weight| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(&crate::typeface(), None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            Some((f(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?, f(12.5, DWRITE_FONT_WEIGHT_MEDIUM)?))
        });
        let desktops = crate::live::desktops();
        let chips = chips(&desktops, size.0 / s);
        MC.with(|c| *c.borrow_mut() = Some(Mc {
            hwnd: h, gpu, s, size, wins, desktops, chips, p: 0.0, opening: true, last: Instant::now(),
            then: Then::Nothing, hover: None, hover_chip: None, wallpaper: None, fonts, dw,
        }));
        // First frame (transparent, each thumbnail over its window) before showing
        with(|mc| { if let Some(g) = &mc.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { mc.wallpaper = crate::wallpaper::under_rt(&rt, s, Some(h)).map(|b| b.0); } } paint(mc); });
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
        SetTimer(Some(h), T_ANIM, 8, None);
    }
}

/// Desktop chips (plus "+") centered at the top (DIP).
fn chips(desktops: &[(String, bool)], width: f32) -> Vec<Area> {
    let (w, h, gap) = (150.0f32, 34.0f32, 10.0f32);
    let n = desktops.len() + 1;
    let widths: Vec<f32> = (0..n).map(|i| if i + 1 == n { h } else { w }).collect();
    let total: f32 = widths.iter().sum::<f32>() + gap * (n as f32 - 1.0);
    let mut x = (width - total) / 2.0;
    widths.iter().map(|&a| { let c = [x, (STRIP - h) / 2.0 + 8.0, a, h]; x += a + gap; c }).collect()
}

/// Starts closing (everything flies back) and runs `then` when done.
fn close(then: Then) {
    with(|mc| {
        if !mc.opening { return; }
        mc.opening = false;
        mc.then = then;
        // The chosen window goes back on top of the others
        if let Then::Activate(h) = then {
            if let Some(i) = mc.wins.iter().position(|v| v.hwnd.0 as isize == h) {
                let v = mc.wins.remove(i);
                if let Some(id) = v.id { unsafe { let _ = DwmUnregisterThumbnail(id); } }
                let id = unsafe { DwmRegisterThumbnail(mc.hwnd, v.hwnd).ok() };
                mc.wins.push(Win { id, ..v });
            }
        }
        mc.hover = None;
        mc.hover_chip = None;
        mc.last = Instant::now();
        unsafe { SetTimer(Some(mc.hwnd), T_ANIM, 8, None); }
    });
}

/// Closed: drop the layer and thumbnails, then do what was asked.
fn finish() {
    let Some(mc) = MC.with(|c| c.borrow_mut().take()) else { return };
    unsafe {
        for v in &mc.wins { if let Some(id) = v.id { let _ = DwmUnregisterThumbnail(id); } }
        let _ = DestroyWindow(mc.hwnd);
    }
    crate::wallpaper::forget(mc.hwnd);
    match mc.then {
        Then::Nothing => {}
        Then::Activate(h) => sys::activate(HWND(h as _)),
        Then::Desktop(d) => {
            let vk = if d < 0 { VK_LEFT } else { VK_RIGHT };
            for _ in 0..d.unsigned_abs().min(20) { send_keys(&[VK_CONTROL, VK_LWIN, vk]); }
        }
        Then::New => send_keys(&[VK_CONTROL, VK_LWIN, VK_D]),
    }
}

/// Switches to the adjacent virtual desktop (`-1` = left).
pub fn switch_desktop(d: i32) { send_keys(&[VK_CONTROL, VK_LWIN, if d < 0 { VK_LEFT } else { VK_RIGHT }]); }

/// Presses a key combo (in order, released in reverse): how Windows switches desktops.
fn send_keys(vk: &[VIRTUAL_KEY]) {
    let ev = |k: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT {
        wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) } | if matches!(k, VK_LEFT | VK_RIGHT | VK_LWIN) { KEYEVENTF_EXTENDEDKEY } else { KEYBD_EVENT_FLAGS(0) },
        ..Default::default() } } };
    let mut v: Vec<INPUT> = vk.iter().map(|k| ev(*k, false)).collect();
    v.extend(vk.iter().rev().map(|k| ev(*k, true)));
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

impl Mc {
    fn k(&self) -> f32 { ease(self.p) }
    /// Current thumbnail box (px).
    fn current_box(&self, v: &Win) -> Area { lerp_box(v.from, v.to, self.k()) }

    fn advance(&mut self) -> bool {
        let now = Instant::now();
        let dt = crate::card::step(now.duration_since(self.last).as_secs_f32().min(0.05));
        self.last = now;
        let dur = if crate::deskv3::reduced() { 0.001 } else { DURATION };
        let before = self.p;
        self.p = if self.opening { (self.p + dt / dur).min(1.0) } else { (self.p - dt / dur).max(0.0) };
        self.p != before
    }

    fn hit_test(&self, x: f32, y: f32) -> (Option<usize>, Option<usize>) {
        let win = self.wins.iter().rposition(|v| { let c = self.current_box(v); x >= c[0] && x <= c[0] + c[2] && y >= c[1] && y <= c[1] + c[3] });
        let (dx, dy) = (x / self.s, y / self.s);
        let chip = self.chips.iter().position(|c| dx >= c[0] && dx <= c[0] + c[2] && dy >= c[1] && dy <= c[1] + c[3]);
        (win, chip)
    }
}

fn paint(mc: &mut Mc) {
    let s = mc.s;
    let k = mc.k();
    let Some(g) = mc.gpu.clone() else { return };
    let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() else { return };
    let (w, h) = (mc.size.0 / s, mc.size.1 / s);
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        // Wallpaper fades in over everything, with a dark veil
        let full = rect([0.0, 0.0, w, h]);
        match &mc.wallpaper {
            Some(b) => rt.DrawBitmap(b, Some(&full), k, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            None => if let Ok(br) = rt.CreateSolidColorBrush(&rgba(0.08, 0.08, 0.10, k), None) { rt.FillRectangle(&full, &br); },
        }
        if let Ok(br) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.38 * k), None) { rt.FillRectangle(&full, &br); }
        let brush = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        // Desktops slide down a little while fading in
        let drop = (1.0 - k) * -14.0;
        if let Some((f_chip, f_title)) = &mc.fonts {
            for (i, c) in mc.chips.iter().enumerate() {
                let c = [c[0], c[1] + drop, c[2], c[3]];
                let current = mc.desktops.get(i).is_some_and(|e| e.1);
                let hovered = mc.hover_chip == Some(i);
                let bg = if current { 0.30 } else if hovered { 0.22 } else { 0.12 };
                let rr = D2D1_ROUNDED_RECT { rect: rect(c), radiusX: c[3] / 2.0, radiusY: c[3] / 2.0 };
                if let Some(b) = brush(rgba(1.0, 1.0, 1.0, bg * k)) { rt.FillRoundedRectangle(&rr, &b); }
                if current { if let Some(b) = brush(rgba(1.0, 1.0, 1.0, 0.35 * k)) { rt.DrawRoundedRectangle(&rr, &b, 1.0, None); } }
                let t = mc.desktops.get(i).map(|e| e.0.clone()).unwrap_or_else(|| "+".into());
                let wide: Vec<u16> = t.encode_utf16().collect();
                if let Some(b) = brush(rgba(1.0, 1.0, 1.0, 0.95 * k)) {
                    rt.DrawText(&wide, f_chip, &rect([c[0] + 10.0, c[1], (c[2] - 20.0).max(10.0), c[3]]), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
            // Hovered window: a light outline and its title
            if let Some(v) = mc.hover.and_then(|i| mc.wins.get(i)) {
                let c = mc.current_box(v);
                let c = [c[0] / s, c[1] / s, c[2] / s, c[3] / s];
                let outline = D2D1_ROUNDED_RECT { rect: rect([c[0] - 5.0, c[1] - 5.0, c[2] + 10.0, c[3] + 10.0]), radiusX: 10.0, radiusY: 10.0 };
                if let Some(b) = brush(rgba(1.0, 1.0, 1.0, 0.85 * k)) { rt.DrawRoundedRectangle(&outline, &b, 2.5, None); }
                let t: Vec<u16> = (if v.title.trim().is_empty() { i18n::t("Sin título").to_string() } else { v.title.clone() }).encode_utf16().collect();
                let tw = (c[2] + 40.0).max(160.0);
                let tr = [c[0] + c[2] / 2.0 - tw / 2.0, c[1] + c[3] + 10.0, tw, 24.0];
                if let Some(Ok(lay)) = mc.dw.as_ref().map(|dw| dw.CreateTextLayout(&t, f_title, tw, 24.0)) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = lay.GetMetrics(&mut m);
                    let pw = (m.width + 22.0).min(tw);
                    let pill = D2D1_ROUNDED_RECT { rect: rect([tr[0] + (tw - pw) / 2.0, tr[1], pw, tr[3]]), radiusX: 12.0, radiusY: 12.0 };
                    if let Some(b) = brush(rgba(0.10, 0.10, 0.12, 0.78 * k)) { rt.FillRoundedRectangle(&pill, &b); }
                    if let Some(b) = brush(rgba(1.0, 1.0, 1.0, 0.95 * k)) { rt.DrawTextLayout(Vector2 { X: tr[0], Y: tr[1] }, &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE); }
                }
            }
        }
        if rt.EndDraw(None, None).is_err() || g.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { mc.gpu = None; }
        // Thumbnails, in the same frame
        for v in &mc.wins {
            let Some(id) = v.id else { continue };
            let c = mc.current_box(v);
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

fn redraw() { with(paint); }

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32);
    match msg {
        WM_TIMER if wp.0 == T_ANIM => {
            let state = with(|mc| { let moved = mc.advance(); paint(mc); (moved, mc.opening, mc.p) });
            match state {
                Some((_, false, p)) if p <= 0.0 => finish(),
                Some((false, true, _)) => unsafe { let _ = KillTimer(Some(h), T_ANIM); },
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_TEST => {
            // Test: hover the first window, then close on the next tick
            let first = !TEST_STEP.swap(true, std::sync::atomic::Ordering::Relaxed);
            let step = first && with(|mc| { if !mc.wins.is_empty() { mc.hover = Some(0); } }).is_some();
            if step { redraw(); } else { unsafe { let _ = KillTimer(Some(h), T_TEST); } close(Then::Nothing); }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            if TEST.load(std::sync::atomic::Ordering::Relaxed) { return LRESULT(0); }
            let changed = with(|mc| {
                if !mc.opening || mc.p < 1.0 { return false; }
                let (v, c) = mc.hit_test(x, y);
                let changed = v != mc.hover || c != mc.hover_chip;
                mc.hover = v; mc.hover_chip = c;
                changed
            }).unwrap_or(false);
            if changed { redraw(); }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            let what = with(|mc| {
                let (v, c) = mc.hit_test(x, y);
                if let Some(i) = v { return Then::Activate(mc.wins[i].hwnd.0 as isize); }
                if let Some(i) = c {
                    if i >= mc.desktops.len() { return Then::New; }
                    let current = mc.desktops.iter().position(|e| e.1).unwrap_or(0);
                    return if i == current { Then::Nothing } else { Then::Desktop(i as i32 - current as i32) };
                }
                Then::Nothing
            }).unwrap_or(Then::Nothing);
            close(what);
            LRESULT(0)
        }
        WM_RBUTTONUP => { close(Then::Nothing); LRESULT(0) }
        WM_KEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_ESCAPE => close(Then::Nothing),
                VK_RETURN => { let h = with(|mc| mc.hover.map(|i| mc.wins[i].hwnd.0 as isize)).flatten(); close(h.map(Then::Activate).unwrap_or(Then::Nothing)); }
                k @ (VK_LEFT | VK_RIGHT | VK_TAB) => {
                    with(|mc| {
                        let n = mc.wins.len();
                        if n == 0 { return; }
                        let back = k == VK_LEFT || (k == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                        mc.hover = Some(match mc.hover { None => 0, Some(i) if back => (i + n - 1) % n, Some(i) => (i + 1) % n });
                    });
                    redraw();
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE && !TEST.load(std::sync::atomic::Ordering::Relaxed) => { close(Then::Nothing); LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

/// `MACBAR_MISIONTEST=1`: opens Mission Control, fakes a hover at 2.5 s and closes at 4.5 s, then exits.
/// Doesn't touch the real mouse or keyboard.
pub fn self_test() {
    // (launched from a console it can't take foreground, so losing focus must not close it)
    TEST.store(true, std::sync::atomic::Ordering::Relaxed);
    open();
    let Some(h) = with(|mc| mc.hwnd) else { return };
    unsafe {
        SetTimer(Some(h), T_TEST, 2500, None);
        let mut msg = MSG::default();
        while is_open() && GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_stays_inside_no_overlap_no_upscale() {
        let area = [0.0, 0.0, 1920.0, 1000.0];
        for n in 1..=20 {
            let sizes: Vec<(f32, f32)> = (0..n).map(|i| if i % 3 == 0 { (1600.0, 900.0) } else if i % 3 == 1 { (800.0, 1000.0) } else { (300.0, 200.0) }).collect();
            let r = grid(&sizes, area, 20.0, 30.0);
            assert_eq!(r.len(), n);
            for (i, c) in r.iter().enumerate() {
                assert!(c[0] >= -0.01 && c[1] >= -0.01 && c[0] + c[2] <= 1920.01 && c[1] + c[3] <= 1000.01, "n={n} {i} outside: {c:?}");
                assert!(c[2] <= sizes[i].0 + 0.01 && c[3] <= sizes[i].1 + 0.01, "n={n} {i} upscaled");
                // Same aspect ratio
                assert!((c[2] / c[3] - sizes[i].0 / sizes[i].1).abs() < 0.01);
                for d in &r[..i] {
                    let overlaps = c[0] < d[0] + d[2] && d[0] < c[0] + c[2] && c[1] < d[1] + d[3] + 30.0 && d[1] < c[1] + c[3] + 30.0;
                    assert!(!overlaps, "n={n}: {c:?} overlaps {d:?} (or its title)");
                }
            }
        }
    }

    #[test]
    fn grid_picks_row_count() {
        // Four wide windows on a wide screen: two rows of two
        let r = grid(&[(1600.0, 900.0); 4], [0.0, 0.0, 1920.0, 1080.0], 20.0, 0.0);
        let rows: std::collections::BTreeSet<i32> = r.iter().map(|c| c[1] as i32).collect();
        assert_eq!(rows.len(), 2);
        // A single one: centered, not upscaled
        let r = grid(&[(400.0, 300.0)], [0.0, 0.0, 1000.0, 800.0], 20.0, 0.0);
        assert_eq!(r[0], [300.0, 250.0, 400.0, 300.0]);
        // Last row centered
        let r = grid(&[(1000.0, 1000.0); 3], [0.0, 0.0, 1000.0, 1000.0], 0.0, 0.0);
        if r[2][1] > r[0][1] { assert!((r[2][0] + r[2][2] / 2.0 - 500.0).abs() < 0.5); }
    }
}
