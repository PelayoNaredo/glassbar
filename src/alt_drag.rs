//! Move and resize windows with Alt+drag from anywhere (as on Linux): Alt+left moves, Alt+right resizes
//! from the nearest corner. Off by default (`alt_arrastre = 1`): some apps use Alt+click (multi-cursor).


use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ON: AtomicU8 = AtomicU8::new(0);
static HOOK_THREAD: AtomicBool = AtomicBool::new(false);

/// Drag in progress: window, resize or move, start point, start rect and grabbed corner (x, y: -1/1).
struct Drag { h: isize, resize: bool, p0: POINT, r0: RECT, ex: i32, ey: i32 }
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);

pub fn on() -> bool {
    let v = ON.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = crate::sys::config_value("alt_arrastre").is_some_and(|v| v.trim() == "1");
    ON.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

pub fn set_on(v: bool) {
    if v { crate::sys::set_config_value("alt_arrastre", "1") } else { crate::sys::remove_config_value("alt_arrastre") }
    ON.store(if v { 1 } else { 2 }, Ordering::Relaxed);
    start();
}

/// The mouse hook is only installed when enabled, and then stays (removing it needs its thread).
pub fn start() {
    if !on() || HOOK_THREAD.swap(true, Ordering::SeqCst) { return; }
    std::thread::Builder::new().name("alt-arrastre".into()).spawn(|| unsafe {
        let Ok(_h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0) else { HOOK_THREAD.store(false, Ordering::SeqCst); return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }).ok();
}

fn is_down(vk: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 } }

/// Moving offsets the rect; resizing stretches the grabbed corner.
pub fn compute(r0: RECT, dx: i32, dy: i32, resize: bool, ex: i32, ey: i32) -> RECT {
    if !resize { return RECT { left: r0.left + dx, top: r0.top + dy, right: r0.right + dx, bottom: r0.bottom + dy }; }
    const MIN: i32 = 160;
    let mut r = r0;
    if ex < 0 { r.left = (r0.left + dx).min(r0.right - MIN); } else { r.right = (r0.right + dx).max(r0.left + MIN); }
    if ey < 0 { r.top = (r0.top + dy).min(r0.bottom - MIN); } else { r.bottom = (r0.bottom + dy).max(r0.top + MIN); }
    r
}

/// Movable app window under the point (not the desktop, taskbar or Glassbar).
fn window_at(pt: POINT) -> Option<HWND> {
    unsafe {
        let h = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        if h.0.is_null() || crate::sys::is_shell_window(h) { return None; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() { return None; }
        let st = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        if st & WS_CAPTION.0 == 0 && st & WS_THICKFRAME.0 == 0 { return None; }
        Some(h)
    }
}

/// Dummy key after Alt so releasing Alt does not open the app menu.
fn send_dummy_key() {
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), ..Default::default() } } };
    let u = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } };
    unsafe { SendInput(&[i, u], std::mem::size_of::<INPUT>() as i32); }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code < 0 || !on() { return CallNextHookEx(None, code, wp, lp); }
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        // Leave injected input (ours or other programs') alone
        if m.flags & LLMHF_INJECTED != 0 { return CallNextHookEx(None, code, wp, lp); }
        let msg = wp.0 as u32;
        let mut g = DRAG.lock().unwrap();
        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN if g.is_none() && is_down(VK_MENU) && !is_down(VK_CONTROL) && !is_down(VK_LWIN) && !crate::fullscreen() => {
                let Some(h) = window_at(m.pt) else { return CallNextHookEx(None, code, wp, lp) };
                // Restore a maximized window first, as dragging its title bar does
                if IsZoomed(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
                let mut r0 = RECT::default();
                let _ = GetWindowRect(h, &mut r0);
                let resize = msg == WM_RBUTTONDOWN;
                let ex = if m.pt.x < (r0.left + r0.right) / 2 { -1 } else { 1 };
                let ey = if m.pt.y < (r0.top + r0.bottom) / 2 { -1 } else { 1 };
                *g = Some(Drag { h: h.0 as isize, resize, p0: m.pt, r0, ex, ey });
                drop(g);
                send_dummy_key();
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                // If the button-up was missed (another hook, lock screen...), end the drag
                if g.as_ref().is_some_and(|a| !is_down(if a.resize { VK_RBUTTON } else { VK_LBUTTON })) { *g = None; }
                if let Some(a) = g.as_ref() {
                    let r = compute(a.r0, m.pt.x - a.p0.x, m.pt.y - a.p0.y, a.resize, a.ex, a.ey);
                    let fl = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if a.resize { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
                    let _ = SetWindowPos(HWND(a.h as _), None, r.left, r.top, r.right - r.left, r.bottom - r.top, fl);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some(a) = g.as_ref() {
                    if a.resize == (msg == WM_RBUTTONUP) { *g = None; return LRESULT(1); }
                }
            }
            _ => {}
        }
        drop(g);
        CallNextHookEx(None, code, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_and_stretch() {
        let r0 = RECT { left: 100, top: 100, right: 600, bottom: 500 };
        assert_eq!(compute(r0, 30, -20, false, 1, 1), RECT { left: 130, top: 80, right: 630, bottom: 480 });
        // Bottom-right corner
        assert_eq!(compute(r0, 50, 40, true, 1, 1), RECT { left: 100, top: 100, right: 650, bottom: 540 });
        // Top-left, clamped to the minimum size
        assert_eq!(compute(r0, 1000, 1000, true, -1, -1), RECT { left: 440, top: 340, right: 600, bottom: 500 });
    }
}

// Rounded corners for old apps
/// Round corners of windows that do not ask for any (`esquinas_redondas = 1`; off by default).
static ROUND: AtomicU8 = AtomicU8::new(0);
pub fn set_round_corners(on: bool) {
    if on { crate::sys::set_config_value("esquinas_redondas", "1") } else { crate::sys::remove_config_value("esquinas_redondas") }
    ROUND.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}
pub fn round_corners_on() -> bool {
    let v = ROUND.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = crate::sys::config_value("esquinas_redondas").is_some_and(|v| v.trim() == "1");
    ROUND.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

/// Asks DWM for rounded corners on a window that chose no preference (allowed from outside).
/// Windows that explicitly asked for square corners are left alone.
pub fn round_corners(h: HWND) {
    use windows::Win32::Graphics::Dwm::*;
    if !round_corners_on() || h.0.is_null() { return; }
    unsafe {
        let st = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        if st & WS_CAPTION.0 == 0 && st & WS_THICKFRAME.0 == 0 { return; }
        let mut v = 0i32;
        if DwmGetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &mut v as *mut _ as *mut _, 4).is_ok() && v != DWMWCP_DEFAULT.0 { return; }
        let r = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &r as *const _ as *const _, 4);
    }
}
