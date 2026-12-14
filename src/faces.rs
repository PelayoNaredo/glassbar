//! Two desktop "faces": widgets (icons hidden) or icons (widgets slide away). Toggled by double-click on
//! empty desktop, Win+Alt+W, the bar menu or «widgets»/«iconos» in the search box.

use super::*;
use std::sync::atomic::AtomicBool;

/// Icons face: widgets are moved away.
pub static AWAY: AtomicBool = AtomicBool::new(false);
static AWAY_AT: Mutex<Option<Instant>> = Mutex::new(None);
/// Per-widget slide duration and delay between widgets (cascade).
pub const SLIDE_S: f32 = 0.34;
pub const STAGGER_S: f32 = 0.045;
pub const HOTKEY_ID: i32 = 0xB0;

/// Progress of widget `i` (0 = in place, 1 = away). The compositor animates; this is for tests.
#[allow(dead_code)]
pub fn away_k(i: usize) -> f32 {
    let away = AWAY.load(Ordering::Relaxed);
    let Some(at) = *AWAY_AT.lock().unwrap() else { return if away { 1.0 } else { 0.0 } };
    let t = ((at.elapsed().as_secs_f32() - i as f32 * STAGGER_S) / SLIDE_S).clamp(0.0, 1.0);
    // Ease in when leaving, ease out when coming back
    if away { t * t * (3.0 - 2.0 * t) } else { 1.0 - popup::ease_out(t) }
}

/// Is the transition still running? (to request frames)
pub fn moving(n: usize) -> bool {
    AWAY_AT.lock().unwrap().is_some_and(|at| at.elapsed().as_secs_f32() < SLIDE_S + n as f32 * STAGGER_S + 0.05)
}

/// Are desktop icons hidden? (View → Show desktop icons)
pub fn icons_hidden() -> bool {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut sz = 4u32;
    unsafe { let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("HideIcons"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)); }
    v != 0
}

/// Shows or hides icons with the same command as the Windows desktop menu.
fn set_icons(visible: bool) {
    if icons_hidden() != visible { return; }
    unsafe {
        let Some(view) = desk::shell_view() else { return };
        let _ = PostMessageW(Some(view), WM_COMMAND, WPARAM(0x7402), LPARAM(0));
    }
}

fn save() { desk::set_ini_value("cara", if AWAY.load(Ordering::Relaxed) { "iconos" } else { "widgets" }); }

/// Switches to the icons face (`away` = true) or the widgets face.
pub fn set(away: bool) {
    if AWAY.swap(away, Ordering::Relaxed) == away { return; }
    // Switching mid-transition starts the new one from where the old one was
    *AWAY_AT.lock().unwrap() = Some(Instant::now());
    save();
    if away {
        // Icons appear once widgets have moved a bit; at the end widget windows are hidden so the
        // icons underneath are clickable
        let end = ((SLIDE_S + desk::count() as f32 * STAGGER_S) * 1000.0) as u64 + 60;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(140));
            unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACE, WPARAM(1), LPARAM(0)); }
            std::thread::sleep(Duration::from_millis(end.saturating_sub(140)));
            unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACE, WPARAM(3), LPARAM(0)); }
        });
    } else {
        set_icons(false);
        desk::show_all();
    }
    desk::animate_all();
    live::show(live::Hud::Face(away), 1400);
}

pub fn toggle() { set(!AWAY.load(Ordering::Relaxed)); }

/// Message to the bar so icons are shown from the UI thread.
pub const WM_FACE: u32 = WM_USER + 61;
pub fn on_face_msg(wp: WPARAM) {
    if !AWAY.load(Ordering::Relaxed) { return; }
    match wp.0 {
        1 => set_icons(true),
        // Only if the transition finished (not if it was toggled again meanwhile)
        3 if !moving(desk::count()) => desk::hide_all(),
        _ => {}
    }
}

/// Double-click on desktop toggles faces? (`doble_clic_escritorio`, default yes)
pub fn dblclick_on() -> bool { !sys::config_value("doble_clic_escritorio").is_some_and(|v| v.eq_ignore_ascii_case("no")) }

pub fn toggle_dblclick() {
    let on = !dblclick_on();
    sys::set_config_value("doble_clic_escritorio", if on { "si" } else { "no" });
    DBL_ON.store(on, Ordering::Relaxed);
}
static DBL_ON: AtomicBool = AtomicBool::new(true);

/// Startup: restores the saved face and sets up the hotkey and the double-click watcher.
pub fn start(bar: HWND) {
    let away = desk::ini_value("cara").is_some_and(|v| v == "iconos");
    AWAY.store(away, Ordering::Relaxed);
    DBL_ON.store(dblclick_on(), Ordering::Relaxed);
    unsafe { let _ = RegisterHotKey(Some(bar), HOTKEY_ID, MOD_WIN | MOD_ALT | MOD_NOREPEAT, 'W' as u32); }
    std::thread::spawn(mouse_thread);
}

static LAST_DOWN: Mutex<(u32, i32, i32)> = Mutex::new((0, 0, 0));

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// Is the point on the desktop itself (not a window or widget)?
fn on_desktop(pt: POINT) -> bool {
    let h = unsafe { WindowFromPoint(pt) };
    if h.0.is_null() { return false; }
    matches!(class_of(h).as_str(), "SysListView32" | "SHELLDLL_DefView" | "WorkerW" | "Progman")
}

unsafe extern "system" fn mouse_hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wp.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) { crate::basket::mouse_down(); }
    unsafe {
        if code >= 0 && wp.0 as u32 == WM_LBUTTONDOWN && DBL_ON.load(Ordering::Relaxed) {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let mut last = LAST_DOWN.lock().unwrap();
            let (t0, x0, y0) = *last;
            let (dx, dy) = (GetSystemMetrics(SM_CXDOUBLECLK) / 2, GetSystemMetrics(SM_CYDOUBLECLK) / 2);
            let dbl = m.time.wrapping_sub(t0) <= GetDoubleClickTime() && (m.pt.x - x0).abs() <= dx && (m.pt.y - y0).abs() <= dy;
            *last = if dbl { (0, 0, 0) } else { (m.time, m.pt.x, m.pt.y) };
            drop(last);
            // The UI thread decides (it checks for an icon under the cursor); the hook only notifies
            if dbl && on_desktop(m.pt) {
                let _ = PostMessageW(Some(bar_hwnd()), WM_FACE, WPARAM(2), LPARAM(((m.pt.y as i64) << 32 | (m.pt.x as u32 as i64)) as isize));
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

fn mouse_thread() {
    unsafe {
        let Ok(_h) = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }
}

/// Desktop double-click (from the hook): toggles faces unless it was on an icon.
pub fn on_dblclick(_lp: LPARAM) {
    if crate::profiles::presenting() || crate::fullscreen() { return; }
    // With icons visible, the first click selects an icon or clears the selection on empty space.
    // UI Automation does not see desktop icons on every Windows version, so use the selection count
    if !icons_hidden() && icons_selected() > 0 { return; }
    toggle();
}

/// Desktop icons currently selected.
fn icons_selected() -> usize {
    unsafe {
        let Some(view) = desk::shell_view() else { return 1 };
        let Ok(lv) = FindWindowExW(Some(view), None, w!("SysListView32"), None) else { return 1 };
        // LVM_GETSELECTEDCOUNT; if it does not answer assume one is selected (safer not to toggle)
        let mut out = 0usize;
        let r = SendMessageTimeoutW(lv, 0x1032, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 200, Some(&mut out));
        if r.0 == 0 { 1 } else { out }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curtain_progress() {
        // No transition: fully in place or fully away
        AWAY.store(false, Ordering::Relaxed);
        *AWAY_AT.lock().unwrap() = None;
        assert_eq!(away_k(0), 0.0);
        AWAY.store(true, Ordering::Relaxed);
        assert_eq!(away_k(3), 1.0);
        // Just started: the first one has moved more than the fourth (cascade)
        *AWAY_AT.lock().unwrap() = Some(Instant::now() - Duration::from_millis(120));
        assert!(away_k(0) > away_k(3));
        assert!(moving(4));
        *AWAY_AT.lock().unwrap() = Some(Instant::now() - Duration::from_secs(5));
        assert_eq!(away_k(5), 1.0);
        assert!(!moving(6));
        AWAY.store(false, Ordering::Relaxed);
        *AWAY_AT.lock().unwrap() = None;
    }
}
