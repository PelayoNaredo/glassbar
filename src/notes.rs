//! Floating note (like Raycast Notes): topmost window with a native EDIT, excluded from capture.
//! The EDIT is sized for the max height and clipped by the window, so it doesn't self-scroll as it grows.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Instant;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;

// Sizes in DIP.
const WIDTH: f32 = 300.0;
const HEADER: f32 = 30.0;
/// Inner padding on the sides and bottom.
const PAD: f32 = 12.0;
/// Gap between header and text (the header already has air).
const PAD_TOP: f32 = 2.0;
const MIN_H: f32 = 120.0;
const MAX_H: f32 = 420.0;
/// Width of the × hit area (right end of the header).
const CLOSE_W: f32 = 34.0;
/// First open: offset below the bar and from the right edge.
const FIRST_Y: f32 = 52.0;
const FIRST_RIGHT: f32 = 12.0;

const FADE_IN_MS: f32 = 150.0;
const FADE_OUT_MS: f32 = 100.0;
const GROW_MS: f32 = 140.0;
const SAVE_MS: u32 = 600;

const TIMER_ANIM: usize = 1;
const TIMER_SAVE: usize = 2;
const ID_EDIT: usize = 100;

// EDIT messages, defined here so we don't depend on where windows-rs exports them.
const EM_GETSEL: u32 = 0x00B0;
const EM_SETSEL: u32 = 0x00B1;
const EM_SCROLLCARET: u32 = 0x00B7;
const EM_GETLINECOUNT: u32 = 0x00BA;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETLIMITTEXT: u32 = 0x00C5;
const EM_SETMARGINS: u32 = 0x00D3;
const EC_LEFTMARGIN: usize = 1;
const EC_RIGHTMARGIN: usize = 2;
const EN_CHANGE: u32 = 0x0300;
const WM_MOUSELEAVE: u32 = 0x02A3;
const ES_MULTILINE: u32 = 0x0004;
const ES_AUTOVSCROLL: u32 = 0x0040;
const ES_WANTRETURN: u32 = 0x1000;

/// Colour in GDI order (0x00BBGGRR).
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF { COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16) }
const BG: COLORREF = rgb(0x1C, 0x1C, 0x1E);
const INK: COLORREF = rgb(0xF2, 0xF2, 0xF7);
const TITLE: COLORREF = rgb(0x8E, 0x8E, 0x93);
const DIM: COLORREF = rgb(0x63, 0x63, 0x66);
const BORDER: COLORREF = rgb(0x3A, 0x3A, 0x3C);

/// Opens the note (or closes it if open). Called from the UI thread (STA with the app's message loop).
pub fn toggle() {
    if is_open() { close(); return; }
    let h = st(|s| s.hwnd.get());
    if alive(h) {
        // It was fading out: fade back in from the current opacity.
        st(|s| s.fade.set(Some((Instant::now(), s.alpha.get(), false))));
        unsafe {
            SetTimer(Some(h), TIMER_ANIM, 15, None);
            let _ = SetForegroundWindow(h);
            let _ = SetFocus(Some(st(|s| s.edit.get())));
        }
        return;
    }
    open();
}

/// Is it open? A note fading out already counts as closed.
pub fn is_open() -> bool {
    let (h, fade) = st(|s| (s.hwnd.get(), s.fade.get()));
    alive(h) && !matches!(fade, Some((_, _, true)))
}

fn dip(v: f32, dpi: u32) -> i32 { (v * dpi as f32 / 96.0).round() as i32 }

/// Fixed top part (header + gap) in pixels: where the EDIT starts.
fn text_top(dpi: u32) -> i32 { dip(HEADER + PAD_TOP, dpi) }

/// Fixed EDIT height: the one it has at the note's max height.
fn edit_height(dpi: u32) -> i32 { dip(MAX_H, dpi) - text_top(dpi) - dip(PAD, dpi) }

/// Window height (physical px) for `lines` lines of `line_px`: header, padding and text, clamped to
/// 120..420 DIP.
fn note_height(lines: i32, line_px: i32, dpi: u32) -> i32 {
    let want = text_top(dpi) + lines.max(1) * line_px.max(1) + dip(PAD, dpi);
    want.clamp(dip(MIN_H, dpi), dip(MAX_H, dpi))
}

/// First-open position: top right of the primary monitor, below the bar.
/// `work` = work area, `mon` = whole monitor, as (left, top, right, bottom).
fn first_position(w: i32, dpi: u32, work: (i32, i32, i32, i32), mon: (i32, i32, i32, i32)) -> (i32, i32) {
    (work.2 - w - dip(FIRST_RIGHT, dpi), mon.1 + dip(FIRST_Y, dpi))
}

/// Keeps the saved position if the header stays grabbable on some monitor (full height, enough
/// width); otherwise centres the note on the primary.
fn fit_position(pos: (i32, i32), w: i32, hdr: i32, h: i32, monitors: &[(i32, i32, i32, i32)], primary: (i32, i32, i32, i32)) -> (i32, i32) {
    let (x, y) = pos;
    let need = w.min(80);
    let ok = monitors.iter().any(|&(l, t, r, b)| {
        let width = (x + w).min(r) - x.max(l);
        width >= need && y >= t && y + hdr <= b
    });
    if ok { return pos; }
    let (l, t, r, b) = primary;
    (l + (r - l - w) / 2, t + (b - t - h) / 2)
}

/// Reads `x = …` and `y = …` from the position ini.
fn parse_pos(txt: &str) -> Option<(i32, i32)> {
    let (mut x, mut y) = (None, None);
    for line in txt.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().parse::<i32>().ok();
        match k.trim() { "x" => x = v, "y" => y = v, _ => {} }
    }
    Some((x?, y?))
}

/// File text -> EDIT (EDIT wants CRLF).
fn to_edit(s: &str) -> String {
    s.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n").replace('\n', "\r\n")
}

/// EDIT text -> file (plain LF).
fn from_edit(s: &str) -> String { s.replace("\r\n", "\n") }

/// Start of the word before `caret` (for Ctrl+Backspace): skips spaces, then the word; a line break
/// counts as its own word.
fn word_start(text: &[u16], caret: usize) -> usize {
    let caret = caret.min(text.len());
    let is_space = |c: u16| c == b' ' as u16 || c == b'\t' as u16;
    let is_nl = |c: u16| c == b'\r' as u16 || c == b'\n' as u16;
    let mut i = caret;
    while i > 0 && is_space(text[i - 1]) { i -= 1; }
    if i > 0 && is_nl(text[i - 1]) {
        // Delete the whole break (CRLF is two chars).
        i -= 1;
        if i > 0 && text[i] == b'\n' as u16 && text[i - 1] == b'\r' as u16 { i -= 1; }
        return i;
    }
    while i > 0 && !is_space(text[i - 1]) && !is_nl(text[i - 1]) { i -= 1; }
    i
}

fn ease_out(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }

/// UI-thread state, all in `Cell`: window procs re-enter (SetWindowPos sends WM_SIZE, etc.), so a
/// RefCell borrow could panic.
#[derive(Default)]
struct St {
    hwnd: Cell<HWND>,
    edit: Cell<HWND>,
    dpi: Cell<u32>,
    f_text: Cell<HFONT>,
    f_title: Cell<HFONT>,
    f_small: Cell<HFONT>,
    f_icon: Cell<HFONT>,
    line_px: Cell<i32>,
    bg: Cell<HBRUSH>,
    alpha: Cell<u8>,
    /// Fade in progress: (start, start opacity, fading out?).
    fade: Cell<Option<(Instant, u8, bool)>>,
    /// Height animation in progress: (start, from, to).
    grow: Cell<Option<(Instant, i32, i32)>>,
    /// Mouse over the × / button pressed on it.
    hot: Cell<bool>,
    down: Cell<bool>,
    dirty: Cell<bool>,
    /// nota.txt exists but couldn't be read: never overwrite it.
    unreadable: Cell<bool>,
    /// Setting the initial text: EN_CHANGE is ignored.
    loading: Cell<bool>,
    /// Capture exclusion succeeded (the header shows a notice).
    hidden: Cell<bool>,
}

thread_local! { static ST: St = St::default(); }

fn st<R>(f: impl FnOnce(&St) -> R) -> R { ST.with(f) }

fn alive(h: HWND) -> bool { !h.is_invalid() && unsafe { IsWindow(Some(h)).as_bool() } }

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")?;
    Some(PathBuf::from(crate::sys::config_dir()))
}

/// Writes to a temp file and renames it, so an interrupted write never empties the note.
fn write_atomic(name: &str, bytes: &[u8]) -> bool {
    let Some(dir) = data_dir() else { return false };
    crate::sys::write_atomic(dir.join(name), bytes).is_ok()
}

/// The note's text; None if nota.txt exists but couldn't be read.
fn load_text() -> Option<String> {
    let Some(d) = data_dir() else { return Some(String::new()) };
    crate::sys::read_text(d.join("nota.txt")).ok().map(|t| to_edit(&t))
}

fn load_pos() -> Option<(i32, i32)> {
    let txt = std::fs::read_to_string(data_dir()?.join("nota.ini")).ok()?;
    parse_pos(&txt)
}

fn edit_text(edit: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(edit).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(edit, &mut buf).max(0) as usize;
        String::from_utf16_lossy(&buf[..got.min(n)])
    }
}

fn save_text() {
    let (edit, dirty) = st(|s| (s.edit.get(), s.dirty.get()));
    if !dirty || !alive(edit) { return; }
    if st(|s| s.unreadable.get()) { crate::sys::log_error("nota.txt no se pudo leer (no se escribe)", &"lectura fallida"); st(|s| s.dirty.set(false)); return; }
    let txt = from_edit(&edit_text(edit));
    if write_atomic("nota.txt", txt.as_bytes()) { st(|s| s.dirty.set(false)); }
}

fn save_pos(hwnd: HWND) {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() { return; }
    let _ = write_atomic("nota.ini", format!("x = {}\ny = {}\n", rc.left, rc.top).as_bytes());
}

fn rect_tuple(r: RECT) -> (i32, i32, i32, i32) { (r.left, r.top, r.right, r.bottom) }

unsafe extern "system" fn enum_monitor(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
    unsafe {
        let v = &mut *(lp.0 as *mut Vec<(i32, i32, i32, i32)>);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(hm, &mut mi).as_bool() { v.push(rect_tuple(mi.rcWork)); }
    }
    BOOL(1)
}

/// Work areas of all monitors.
fn monitors() -> Vec<(i32, i32, i32, i32)> {
    let mut v: Vec<(i32, i32, i32, i32)> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(enum_monitor), LPARAM(&mut v as *mut _ as isize)); }
    v
}

/// (work area, whole monitor, dpi) of the monitor containing the point (or nearest).
fn monitor_at(pt: POINT, flags: MONITOR_FROM_FLAGS) -> ((i32, i32, i32, i32), (i32, i32, i32, i32), u32) {
    unsafe {
        let hm = MonitorFromPoint(pt, flags);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let ok = GetMonitorInfoW(hm, &mut mi).as_bool();
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        if !ok {
            let r = (0, 0, GetSystemMetrics(SM_CXSCREEN).max(1), GetSystemMetrics(SM_CYSCREEN).max(1));
            return (r, r, dx);
        }
        (rect_tuple(mi.rcWork), rect_tuple(mi.rcMonitor), dx)
    }
}

/// GDI font of `tenths` tenths of a point at this dpi.
fn make_font(face: &str, tenths: i32, weight: i32, dpi: u32) -> HFONT {
    let mut lf = LOGFONTW {
        lfHeight: -((tenths as i64 * dpi as i64 + 360) / 720) as i32,
        lfWeight: weight,
        lfCharSet: DEFAULT_CHARSET,
        lfQuality: CLEARTYPE_QUALITY,
        ..Default::default()
    };
    for (d, c) in lf.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) { *d = c; }
    unsafe { CreateFontIndirectW(&lf) }
}

/// Segoe Fluent Icons (Windows 11) if present, else Segoe MDL2 Assets (same glyphs).
fn icon_face() -> &'static str {
    const FLUENT: &str = "Segoe Fluent Icons";
    unsafe {
        let f = make_font(FLUENT, 100, 400, 96);
        if f.is_invalid() { return "Segoe MDL2 Assets"; }
        let dc = GetDC(None);
        let mut found = false;
        if !dc.is_invalid() {
            let old = SelectObject(dc, f.into());
            let mut name = [0u16; 64];
            let n = GetTextFaceW(dc, Some(&mut name)).max(0) as usize;
            let n = name[..n.min(64)].iter().position(|&c| c == 0).unwrap_or(n.min(64));
            found = String::from_utf16_lossy(&name[..n]).eq_ignore_ascii_case(FLUENT);
            SelectObject(dc, old);
            ReleaseDC(None, dc);
        }
        let _ = DeleteObject(f.into());
        if found { FLUENT } else { "Segoe MDL2 Assets" }
    }
}

fn delete_fonts(fonts: [HFONT; 4]) {
    for f in fonts {
        if !f.is_invalid() { unsafe { let _ = DeleteObject(f.into()); } }
    }
}

fn free_fonts() {
    let d = HFONT::default();
    delete_fonts(st(|s| [s.f_text.replace(d), s.f_title.replace(d), s.f_small.replace(d), s.f_icon.replace(d)]));
}

/// (Re)creates fonts for this dpi, hands them to the EDIT and measures line height. Old fonts are
/// deleted afterwards so the EDIT never holds a deleted font.
fn set_fonts(dpi: u32) {
    let icons = icon_face();
    let f_text = make_font("Segoe UI", 105, 400, dpi);
    let old = st(|s| {
        s.dpi.set(dpi);
        [s.f_text.replace(f_text), s.f_title.replace(make_font("Segoe UI", 90, 600, dpi)),
         s.f_small.replace(make_font("Segoe UI", 80, 400, dpi)), s.f_icon.replace(make_font(icons, 80, 400, dpi))]
    });
    let edit = st(|s| s.edit.get());
    let mut line = dip(19.0, dpi);
    if alive(edit) {
        unsafe {
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(f_text.0 as usize)), Some(LPARAM(1)));
            // No own margins: the 12 DIP come from the EDIT's placement.
            SendMessageW(edit, EM_SETMARGINS, Some(WPARAM(EC_LEFTMARGIN | EC_RIGHTMARGIN)), Some(LPARAM(0)));
            let dc = GetDC(Some(edit));
            if !dc.is_invalid() {
                let old = SelectObject(dc, f_text.into());
                let mut tm = TEXTMETRICW::default();
                if GetTextMetricsW(dc, &mut tm).as_bool() && tm.tmHeight > 0 { line = tm.tmHeight; }
                SelectObject(dc, old);
                ReleaseDC(Some(edit), dc);
            }
        }
    }
    st(|s| s.line_px.set(line));
    delete_fonts(old);
}

fn open() {
    unsafe {
        let Ok(hm) = GetModuleHandleW(None) else { return };
        let hinst: HINSTANCE = hm.into();
        let class = w!("GlassbarNote");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(note_proc),
            hInstance: hinst,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            ..Default::default()
        };
        // Fails harmlessly if already registered.
        RegisterClassW(&wc);

        // Saved position (if still visible) or top right of the primary.
        let pr = crate::displays::bar_display().rc;
        let (pwork, pmon, pdpi) = monitor_at(POINT { x: pr.left + 1, y: pr.top + 1 }, MONITOR_DEFAULTTOPRIMARY);
        let saved = load_pos();
        let mut dpi = match saved { Some((x, y)) => monitor_at(POINT { x, y }, MONITOR_DEFAULTTONEAREST).2, None => pdpi };
        let (mut x, mut y) = match saved {
            Some(p) => fit_position(p, dip(WIDTH, dpi), dip(HEADER, dpi), dip(MIN_H, dpi), &monitors(), pwork),
            None => first_position(dip(WIDTH, dpi), dpi, pwork, pmon),
        };
        // The dpi that counts is the one of the monitor the header lands on.
        let d2 = monitor_at(POINT { x: x + dip(WIDTH, dpi) / 2, y: y + dip(HEADER, dpi) / 2 }, MONITOR_DEFAULTTONEAREST).2;
        if d2 != dpi {
            dpi = d2;
            if saved.is_none() { (x, y) = first_position(dip(WIDTH, dpi), dpi, pwork, pmon); }
        }

        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED, class, w!("Nota"), WS_POPUP | WS_CLIPCHILDREN,
            x, y, dip(WIDTH, dpi), dip(MIN_H, dpi), None, None, Some(hinst), None) else { return };
        // Invisible until the fade-in.
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let round: i32 = 2; // DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &BORDER as *const _ as _, 4);
        // MACBAR_NOTE_SHOW=1 keeps it visible in captures (for visual checks).
        let hidden = std::env::var_os("MACBAR_NOTE_SHOW").is_none() && SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE).is_ok();

        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN);
        let edit = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), PCWSTR::null(), style, 0, 0, 10, 10,
            Some(hwnd), Some(HMENU(ID_EDIT as _)), Some(hinst), None);
        let Ok(edit) = edit else { let _ = DestroyWindow(hwnd); return };

        let old_bg = st(|s| {
            s.hwnd.set(hwnd);
            s.edit.set(edit);
            s.hidden.set(hidden);
            s.alpha.set(0);
            s.hot.set(false);
            s.down.set(false);
            s.dirty.set(false);
            s.grow.set(None);
            s.bg.replace(CreateSolidBrush(BG))
        });
        if !old_bg.is_invalid() { let _ = DeleteObject(old_bg.into()); }
        let _ = SetWindowSubclass(edit, Some(edit_proc), 1, 0);
        SendMessageW(edit, EM_SETLIMITTEXT, Some(WPARAM(0)), Some(LPARAM(0)));
        let real = GetDpiForWindow(hwnd);
        set_fonts(if real == 0 { dpi } else { real });
        place_edit();

        let loaded = load_text();
        st(|s| s.unreadable.set(loaded.is_none()));
        let txt = wide(&loaded.unwrap_or_default());
        st(|s| s.loading.set(true));
        let _ = SetWindowTextW(edit, PCWSTR(txt.as_ptr()));
        st(|s| s.loading.set(false));
        // Height for the text, instantly (not visible yet).
        let h = target_height();
        resize_height(hwnd, h);
        // Caret at the end.
        let n = GetWindowTextLengthW(edit).max(0) as usize;
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(n)), Some(LPARAM(n as isize)));
        SendMessageW(edit, EM_SCROLLCARET, None, None);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(edit));
        st(|s| s.fade.set(Some((Instant::now(), 0, false))));
        SetTimer(Some(hwnd), TIMER_ANIM, 15, None);
    }
}

fn close() {
    let h = st(|s| s.hwnd.get());
    if !alive(h) { return; }
    save_text();
    save_pos(h);
    unsafe {
        let _ = KillTimer(Some(h), TIMER_SAVE);
        st(|s| s.fade.set(Some((Instant::now(), s.alpha.get(), true))));
        SetTimer(Some(h), TIMER_ANIM, 15, None);
    }
}

fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rc) };
    (rc.right - rc.left, rc.bottom - rc.top)
}

/// EDIT 12 DIP from the sides, below the header, with its fixed height.
fn place_edit() {
    let (hwnd, edit, dpi) = st(|s| (s.hwnd.get(), s.edit.get(), s.dpi.get()));
    if !alive(edit) { return; }
    let (w, _) = client_size(hwnd);
    let pad = dip(PAD, dpi);
    unsafe { let _ = MoveWindow(edit, pad, text_top(dpi), (w - 2 * pad).max(1), edit_height(dpi), true); }
}

fn target_height() -> i32 {
    let (edit, dpi, line) = st(|s| (s.edit.get(), s.dpi.get(), s.line_px.get()));
    let lines = if alive(edit) { unsafe { SendMessageW(edit, EM_GETLINECOUNT, None, None).0 as i32 } } else { 1 };
    note_height(lines, line, dpi)
}

fn resize_height(hwnd: HWND, h: i32) {
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() { return; }
    if rc.bottom - rc.top == h { return; }
    unsafe { let _ = SetWindowPos(hwnd, None, 0, 0, rc.right - rc.left, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
}

/// After a text change: animate towards the new height if it differs.
fn retarget() {
    let hwnd = st(|s| s.hwnd.get());
    if !alive(hwnd) { return; }
    let to = target_height();
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rc) }.is_err() { return; }
    let cur = rc.bottom - rc.top;
    let goal = st(|s| s.grow.get()).map(|g| g.2).unwrap_or(cur);
    if goal == to { return; }
    if cur == to { st(|s| s.grow.set(None)); return; }
    st(|s| s.grow.set(Some((Instant::now(), cur, to))));
    unsafe { SetTimer(Some(hwnd), TIMER_ANIM, 15, None); }
}

/// One animation step (fade and height).
fn tick(hwnd: HWND) {
    if let Some((t0, from, out)) = st(|s| s.fade.get()) {
        let dur = if out { FADE_OUT_MS } else { FADE_IN_MS };
        let k = ease_out(t0.elapsed().as_secs_f32() * 1000.0 / dur);
        let to = if out { 0.0 } else { 255.0 };
        let a = (from as f32 + (to - from as f32) * k).round().clamp(0.0, 255.0) as u8;
        st(|s| s.alpha.set(a));
        unsafe { let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), a, LWA_ALPHA); }
        if k >= 1.0 {
            st(|s| s.fade.set(None));
            if out { unsafe { let _ = DestroyWindow(hwnd); } return; }
        }
    }
    if let Some((t0, from, to)) = st(|s| s.grow.get()) {
        let k = ease_out(t0.elapsed().as_secs_f32() * 1000.0 / GROW_MS);
        resize_height(hwnd, from + ((to - from) as f32 * k).round() as i32);
        if k >= 1.0 { st(|s| s.grow.set(None)); }
    }
    if st(|s| s.fade.get().is_none() && s.grow.get().is_none()) {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_ANIM); }
    }
}

fn close_rect(w: i32, dpi: u32) -> RECT {
    RECT { left: w - dip(CLOSE_W, dpi), top: 0, right: w, bottom: dip(HEADER, dpi) }
}

fn in_close(hwnd: HWND, x: i32, y: i32) -> bool {
    let dpi = st(|s| s.dpi.get());
    let (w, _) = client_size(hwnd);
    let r = close_rect(w, dpi);
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn draw_text(dc: HDC, font: HFONT, color: COLORREF, s: &str, rc: &mut RECT, fmt: DRAW_TEXT_FORMAT) {
    let mut t: Vec<u16> = s.encode_utf16().collect();
    if t.is_empty() { return; }
    unsafe {
        let old = SelectObject(dc, font.into());
        SetTextColor(dc, color);
        DrawTextW(dc, &mut t, rc, fmt);
        SelectObject(dc, old);
    }
}

/// Paints background and header (title, capture notice, ×), double-buffered.
fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        if dc.is_invalid() { return; }
        let (w, h) = client_size(hwnd);
        let (dpi, bg, hot, hidden) = st(|s| (s.dpi.get(), s.bg.get(), s.hot.get(), s.hidden.get()));
        let (f_title, f_small, f_icon) = st(|s| (s.f_title.get(), s.f_small.get(), s.f_icon.get()));
        let mem = CreateCompatibleDC(Some(dc));
        let bmp = CreateCompatibleBitmap(dc, w.max(1), h.max(1));
        if mem.is_invalid() || bmp.is_invalid() {
            if !bmp.is_invalid() { let _ = DeleteObject(bmp.into()); }
            if !mem.is_invalid() { let _ = DeleteDC(mem); }
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        let old_bmp = SelectObject(mem, bmp.into());
        let full = RECT { left: 0, top: 0, right: w, bottom: h };
        FillRect(mem, &full, bg);
        SetBkMode(mem, TRANSPARENT);

        let hdr = dip(HEADER, dpi);
        let pad = dip(PAD, dpi);
        let mut r = RECT { left: pad, top: 0, right: w, bottom: hdr };
        draw_text(mem, f_title, TITLE, crate::i18n::t("Nota"), &mut r, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);

        let cr = close_rect(w, dpi);
        let mut rc = cr;
        draw_text(mem, f_icon, if hot { INK } else { TITLE }, "\u{E8BB}", &mut rc, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);

        // Notice: crossed-out eye + "hidden when sharing", next to the ×
        if hidden {
            let label = crate::i18n::t("oculta al compartir");
            let mut m = RECT { left: 0, top: 0, right: w, bottom: hdr };
            draw_text(mem, f_small, DIM, label, &mut m, DT_SINGLELINE | DT_CALCRECT | DT_NOPREFIX);
            let tw = m.right - m.left;
            let right = cr.left - dip(2.0, dpi);
            let mut tr = RECT { left: right - tw, top: 0, right, bottom: hdr };
            draw_text(mem, f_small, DIM, label, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_LEFT | DT_NOPREFIX);
            let iw = dip(14.0, dpi);
            let mut ir = RECT { left: tr.left - dip(4.0, dpi) - iw, top: 0, right: tr.left - dip(4.0, dpi), bottom: hdr };
            draw_text(mem, f_icon, DIM, "\u{ED1A}", &mut ir, DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOPREFIX);
        }

        let _ = BitBlt(dc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(hwnd, &ps);
    }
}

fn invalidate_header(hwnd: HWND) {
    let dpi = st(|s| s.dpi.get());
    let (w, _) = client_size(hwnd);
    let r = RECT { left: 0, top: 0, right: w, bottom: dip(HEADER, dpi) };
    unsafe { let _ = InvalidateRect(Some(hwnd), Some(&r), false); }
}

fn lo(v: usize) -> u32 { (v & 0xFFFF) as u32 }
fn hi(v: usize) -> u32 { ((v >> 16) & 0xFFFF) as u32 }
/// Signed LPARAM coordinates (monitors to the left give negatives).
fn point_of(lp: LPARAM) -> (i32, i32) { ((lp.0 & 0xFFFF) as u16 as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as u16 as i16 as i32) }

unsafe extern "system" fn note_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let (sx, sy) = point_of(lp);
                let mut p = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut p);
                let hdr = dip(HEADER, st(|s| s.dpi.get()));
                // The header drags the window, except the ×.
                if p.y >= 0 && p.y < hdr && !in_close(hwnd, p.x, p.y) { return LRESULT(HTCAPTION as isize); }
                LRESULT(HTCLIENT as isize)
            }
            // Double-click on the header must not maximize.
            WM_NCLBUTTONDBLCLK => LRESULT(0),
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_CTLCOLOREDIT => {
                let dc = HDC(wp.0 as _);
                SetTextColor(dc, INK);
                SetBkColor(dc, BG);
                LRESULT(st(|s| s.bg.get()).0 as isize)
            }
            WM_COMMAND => {
                if hi(wp.0) == EN_CHANGE && lo(wp.0) as usize == ID_EDIT && !st(|s| s.loading.get()) {
                    st(|s| s.dirty.set(true));
                    // Save once typing pauses.
                    SetTimer(Some(hwnd), TIMER_SAVE, SAVE_MS, None);
                    retarget();
                }
                LRESULT(0)
            }
            WM_TIMER => {
                match wp.0 {
                    TIMER_ANIM => tick(hwnd),
                    TIMER_SAVE => { let _ = KillTimer(Some(hwnd), TIMER_SAVE); save_text(); }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_SIZE => { place_edit(); LRESULT(0) }
            WM_MOUSEMOVE => {
                let (x, y) = point_of(lp);
                let hot = in_close(hwnd, x, y);
                if hot != st(|s| s.hot.replace(hot)) { invalidate_header(hwnd); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if st(|s| s.hot.replace(false)) { invalidate_header(hwnd); }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point_of(lp);
                if in_close(hwnd, x, y) {
                    st(|s| s.down.set(true));
                    SetCapture(hwnd);
                } else {
                    // Click on the padding focuses the text.
                    let _ = SetFocus(Some(st(|s| s.edit.get())));
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if st(|s| s.down.replace(false)) {
                    let _ = ReleaseCapture();
                    let (x, y) = point_of(lp);
                    if in_close(hwnd, x, y) { close(); }
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED => { st(|s| s.down.set(false)); LRESULT(0) }
            WM_ACTIVATE => {
                if lo(wp.0) != WA_INACTIVE { let _ = SetFocus(Some(st(|s| s.edit.get()))); }
                LRESULT(0)
            }
            WM_SETFOCUS => { let _ = SetFocus(Some(st(|s| s.edit.get()))); LRESULT(0) }
            WM_EXITSIZEMOVE => { save_pos(hwnd); LRESULT(0) }
            WM_DPICHANGED => {
                let dpi = lo(wp.0).max(1);
                let r = &*(lp.0 as *const RECT);
                set_fonts(dpi);
                st(|s| s.grow.set(None));
                let _ = SetWindowPos(hwnd, None, r.left, r.top, dip(WIDTH, dpi), dip(MIN_H, dpi), SWP_NOZORDER | SWP_NOACTIVATE);
                place_edit();
                resize_height(hwnd, target_height());
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            // Session ending with the note open: don't lose the last edits.
            WM_ENDSESSION => { if wp.0 != 0 { save_text(); save_pos(hwnd); } LRESULT(0) }
            WM_CLOSE => { close(); LRESULT(0) }
            WM_DESTROY => {
                save_text();
                let edit = st(|s| s.edit.get());
                if alive(edit) { let _ = RemoveWindowSubclass(edit, Some(edit_proc), 1); }
                free_fonts();
                st(|s| {
                    s.hwnd.set(HWND::default());
                    s.edit.set(HWND::default());
                    s.fade.set(None);
                    s.grow.set(None);
                    let b = s.bg.replace(HBRUSH::default());
                    if !b.is_invalid() { let _ = DeleteObject(b.into()); }
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Keys the native EDIT lacks: Ctrl+A, Ctrl+Backspace and Esc (closes the note).
unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_KEYDOWN => {
                let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                let vk = wp.0 as u16;
                if vk == VK_ESCAPE.0 {
                    let _ = PostMessageW(Some(st(|s| s.hwnd.get())), WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
                if ctrl && vk == b'A' as u16 {
                    SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
                    return LRESULT(0);
                }
                if ctrl && vk == VK_BACK.0 {
                    let (mut a, mut b) = (0u32, 0u32);
                    SendMessageW(hwnd, EM_GETSEL, Some(WPARAM(&mut a as *mut u32 as usize)), Some(LPARAM(&mut b as *mut u32 as isize)));
                    if a == b {
                        let txt: Vec<u16> = edit_text(hwnd).encode_utf16().collect();
                        let start = word_start(&txt, b as usize);
                        SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(start)), Some(LPARAM(b as isize)));
                    }
                    let empty = [0u16; 1];
                    SendMessageW(hwnd, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(empty.as_ptr() as isize)));
                    return LRESULT(0);
                }
            }
            // Swallow the chars those keys would type (Esc, Ctrl+A, Ctrl+Backspace).
            WM_CHAR if matches!(wp.0, 0x1B | 0x01 | 0x7F) => return LRESULT(0),
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_height_with_little_text() {
        // 96 dpi, 19 px lines: 1 line -> 32 + 19 + 12 = 63 < 120
        assert_eq!(note_height(0, 19, 96), 120);
        assert_eq!(note_height(1, 19, 96), 120);
        assert_eq!(note_height(4, 19, 96), 120);
    }

    #[test]
    fn height_grows_with_lines() {
        // 32 top + n·19 + 12 bottom
        assert_eq!(note_height(5, 19, 96), 32 + 5 * 19 + 12);
        assert_eq!(note_height(10, 19, 96), 32 + 10 * 19 + 12);
        assert!(note_height(11, 19, 96) > note_height(10, 19, 96));
    }

    #[test]
    fn height_stops_at_max() {
        assert_eq!(note_height(19, 19, 96), 32 + 19 * 19 + 12);
        assert_eq!(note_height(20, 19, 96), 420);
        assert_eq!(note_height(500, 19, 96), 420);
        // At 150 % everything scales
        assert_eq!(note_height(1, 28, 144), 180);
        assert_eq!(note_height(500, 28, 144), 630);
    }

    #[test]
    fn edit_reaches_bottom_padding_at_max() {
        for dpi in [96, 120, 144, 168, 192] {
            assert_eq!(text_top(dpi) + edit_height(dpi) + dip(PAD, dpi), dip(MAX_H, dpi));
        }
    }

    const MON: (i32, i32, i32, i32) = (0, 0, 1920, 1040);

    #[test]
    fn first_open_top_right() {
        assert_eq!(first_position(300, 96, MON, (0, 0, 1920, 1080)), (1920 - 300 - 12, 52));
        assert_eq!(first_position(450, 144, (0, 0, 2880, 1560), (0, 0, 2880, 1620)), (2880 - 450 - 18, 78));
    }

    #[test]
    fn visible_saved_position_is_kept() {
        assert_eq!(fit_position((100, 200), 300, 30, 120, &[MON], MON), (100, 200));
        // Half off the right edge, but still grabbable
        assert_eq!(fit_position((1800, 200), 300, 30, 120, &[MON], MON), (1800, 200));
        // Secondary monitor on the left, negative coordinates
        let left = (-1280, -200, 0, 824);
        assert_eq!(fit_position((-900, -100), 300, 30, 120, &[MON, left], MON), (-900, -100));
    }

    #[test]
    fn lost_position_centres_on_primary() {
        let centre = ((1920 - 300) / 2, (1040 - 120) / 2);
        // Unplugged monitor
        assert_eq!(fit_position((-900, -100), 300, 30, 120, &[MON], MON), centre);
        // Header above the top edge (ungrabbable)
        assert_eq!(fit_position((100, -10), 300, 30, 120, &[MON], MON), centre);
        // Almost entirely off the right
        assert_eq!(fit_position((1880, 200), 300, 30, 120, &[MON], MON), centre);
        // Header below the work area
        assert_eq!(fit_position((100, 1030), 300, 30, 120, &[MON], MON), centre);
        // No monitors (shouldn't happen): primary
        assert_eq!(fit_position((100, 200), 300, 30, 120, &[], MON), centre);
    }

    #[test]
    fn position_ini() {
        assert_eq!(parse_pos("x = 10\ny = -20\n"), Some((10, -20)));
        assert_eq!(parse_pos("y=5\r\nx=7"), Some((7, 5)));
        assert_eq!(parse_pos("x = 10\n"), None);
        assert_eq!(parse_pos("x = a\ny = 2"), None);
        assert_eq!(parse_pos(""), None);
    }

    #[test]
    fn line_breaks_roundtrip() {
        assert_eq!(to_edit("a\nb\r\nc\rd"), "a\r\nb\r\nc\r\nd");
        assert_eq!(to_edit("\u{feff}hola"), "hola");
        assert_eq!(from_edit("a\r\nb\r\n"), "a\nb\n");
        assert_eq!(from_edit(&to_edit("uno\ndos\n\ntres")), "uno\ndos\n\ntres");
    }

    #[test]
    fn ctrl_backspace_deletes_word() {
        let t: Vec<u16> = "hola mundo  ".encode_utf16().collect();
        assert_eq!(word_start(&t, t.len()), 5);
        assert_eq!(word_start(&t, 4), 0);
        assert_eq!(word_start(&t, 0), 0);
        let t: Vec<u16> = "uno\r\ndos".encode_utf16().collect();
        assert_eq!(word_start(&t, 8), 5);
        // Right after the break: the whole CRLF goes
        assert_eq!(word_start(&t, 5), 3);
        assert_eq!(word_start(&t, 99), 5);
    }
}
