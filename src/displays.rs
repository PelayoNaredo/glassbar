//! Multiple monitors: which one holds the bar and which the Dock. Each stores the Windows device name
//! (`\\.\DISPLAY2`) in `pantalla_barra` / `pantalla_dock`; a disconnected monitor falls back to the primary.

use std::sync::Mutex;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// Device name (`\\.\DISPLAY1`), which is what gets saved
    pub name: String,
    pub primary: bool,
    /// Full rect, in virtual desktop pixels
    pub rc: RECT,
    pub hm: isize,
}

impl Display {
    pub fn width(&self) -> i32 { self.rc.right - self.rc.left }
    pub fn hmonitor(&self) -> HMONITOR { HMONITOR(self.hm as _) }
    /// The fake monitor from MACBAR_PANTALLA_PRUEBA (a strip of the primary).
    pub fn is_test(&self) -> bool { self.name == TEST_SCREEN }
    /// Current work area (changes as the bar or Dock reserve space, so it is not cached).
    pub fn work(&self) -> RECT {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if self.hm != 0 && unsafe { GetMonitorInfoW(self.hmonitor(), &mut mi) }.as_bool() { mi.rcWork } else { self.rc }
    }
}

/// Connected monitors plus the resolved bar and Dock indices. Queried every Dock frame, so config.ini
/// is only read again after a change (`invalidate`).
static CACHE: Mutex<Option<(Vec<Display>, usize, usize)>> = Mutex::new(None);

const TEST_SCREEN: &str = r"\\.\PRUEBA";

/// Monitors changed (connected, disconnected, resolution, scale, work area).
pub fn invalidate() { *CACHE.lock().unwrap() = None; }

/// (connected monitors, primary first then left to right; bar index; Dock index).
pub fn selection() -> (Vec<Display>, usize, usize) {
    if let Some(c) = CACHE.lock().unwrap().as_ref() { return c.clone(); }
    let v = enumerate();
    let b = crate::sys::config_value("pantalla_barra");
    let d = crate::sys::config_value("pantalla_dock");
    let c = (v.clone(), bar_index(&v, b.as_deref()), dock_index(&v, b.as_deref(), d.as_deref()));
    // Can briefly be empty when resuming from sleep: do not cache that
    if !v.is_empty() { *CACHE.lock().unwrap() = Some(c.clone()); }
    c
}

pub fn all() -> Vec<Display> { selection().0 }

fn enumerate() -> Vec<Display> {
    unsafe extern "system" fn each_monitor(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let v = unsafe { &mut *(lp.0 as *mut Vec<Display>) };
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hm, &mut mi as *mut _ as *mut MONITORINFO) }.as_bool() {
            let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            v.push(Display {
                name: String::from_utf16_lossy(&mi.szDevice[..n]),
                primary: mi.monitorInfo.dwFlags & 1 != 0,
                rc: mi.monitorInfo.rcMonitor,
                hm: hm.0 as isize,
            });
        }
        true.into()
    }
    let mut v: Vec<Display> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each_monitor), LPARAM(&mut v as *mut _ as isize)); }
    // Testing without a second monitor: a strip of the primary, 140 px down, acts as one
    if std::env::var_os("MACBAR_PANTALLA_PRUEBA").is_some() {
        if let Some(r) = v.iter().find(|p| p.primary).map(|p| p.rc) {
            v.push(Display { name: TEST_SCREEN.into(), primary: false, rc: RECT { left: r.left, top: r.top + 140, right: r.right, bottom: r.top + 700 }, hm: 0 });
        }
    }
    sort_screens(&mut v);
    v
}

fn sort_screens(v: &mut [Display]) {
    v.sort_by_key(|p| (!p.primary, p.rc.left, p.rc.top));
}

/// Index of the saved monitor, or `None` if nothing is saved or it is not connected.
fn saved_index(v: &[Display], name: Option<&str>) -> Option<usize> {
    let n = name?.trim();
    v.iter().position(|p| p.name.eq_ignore_ascii_case(n))
}

fn bar_index(v: &[Display], bar: Option<&str>) -> usize {
    saved_index(v, bar).unwrap_or(0)
}

/// The Dock's own monitor, or the bar's.
fn dock_index(v: &[Display], bar: Option<&str>, dock: Option<&str>) -> usize {
    saved_index(v, dock).unwrap_or_else(|| bar_index(v, bar))
}

/// Fallback in case Windows reports no monitor (should not happen).
fn fallback() -> Display {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    let rc = unsafe { RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN).max(1), bottom: GetSystemMetrics(SM_CYSCREEN).max(1) } };
    Display { name: String::new(), primary: true, rc, hm: 0 }
}

/// Monitor of the main bar (chosen in Settings, or the Windows primary).
pub fn primary() -> Display {
    let (v, i, _) = selection();
    v.get(i).cloned().unwrap_or_else(fallback)
}

/// Monitor of the ACTIVE bar (where the user is working): its panels, menus, search and Settings open there.
pub fn bar_display() -> Display { of_window(crate::bar_hwnd()) }

/// Bars on the other monitors: (window, monitor name).
static OTHER_BARS: Mutex<Vec<(isize, String)>> = Mutex::new(Vec::new());

pub fn register(hwnd: isize, name: &str) { OTHER_BARS.lock().unwrap().push((hwnd, name.to_string())); }
pub fn forget(hwnd: isize) { OTHER_BARS.lock().unwrap().retain(|o| o.0 != hwnd); }
pub fn others() -> Vec<(isize, String)> { OTHER_BARS.lock().unwrap().clone() }

/// Monitor of a bar window: its own if it is a secondary bar, otherwise the main one.
pub fn of_window(hwnd: windows::Win32::Foundation::HWND) -> Display {
    let n = OTHER_BARS.lock().unwrap().iter().find(|o| o.0 == hwnd.0 as isize).map(|o| o.1.clone());
    match n {
        Some(n) => all().into_iter().find(|p| p.name == n).unwrap_or_else(primary),
        None => primary(),
    }
}

/// One bar per monitor, as in macOS (`barra_en_todas = no` turns it off).
pub fn on_all() -> bool {
    !crate::sys::config_value("barra_en_todas").is_some_and(|v| v.trim().eq_ignore_ascii_case("no"))
}

/// How much bars on inactive monitors are dimmed.
pub const DIM_LEVELS: [(&str, f32); 3] = [("fuerte", 0.5), ("suave", 0.75), ("no", 1.0)];
static DIM_INDEX: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn dim() -> usize {
    use std::sync::atomic::Ordering;
    let v = DIM_INDEX.load(Ordering::Relaxed);
    if v > 0 { return (v - 1) as usize; }
    let i = crate::sys::config_value("barra_atenuar").and_then(|s| DIM_LEVELS.iter().position(|a| a.0.eq_ignore_ascii_case(s.trim()))).unwrap_or(0);
    DIM_INDEX.store(1 + i as u8, Ordering::Relaxed);
    i
}

pub fn set_dim(i: usize) {
    let i = i.min(DIM_LEVELS.len() - 1);
    DIM_INDEX.store(1 + i as u8, std::sync::atomic::Ordering::Relaxed);
    if i == 0 { crate::sys::remove_config_value("barra_atenuar") } else { crate::sys::set_config_value("barra_atenuar", DIM_LEVELS[i].0) }
    crate::repaint_bars();
}

pub fn set_on_all(on: bool) {
    if on { crate::sys::remove_config_value("barra_en_todas") } else { crate::sys::set_config_value("barra_en_todas", "no") }
    crate::other_bars();
}

/// Dock monitor: the chosen one, or the one it was pushed to if it follows the mouse.
pub fn dock() -> Display {
    let (v, _, i) = selection();
    if follows() {
        if let Some(n) = FOLLOWED.lock().unwrap().clone() { if let Some(p) = v.iter().find(|p| p.name == n) { return p.clone(); } }
    }
    v.get(i).cloned().unwrap_or_else(fallback)
}

/// Monitor the Dock was pushed to with the mouse (memory only).
static FOLLOWED: Mutex<Option<String>> = Mutex::new(None);
static FOLLOW_ON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Dock follows the mouse between monitors, as in macOS (`dock_sigue = 1`).
pub fn follows() -> bool {
    use std::sync::atomic::Ordering;
    let v = FOLLOW_ON.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = crate::sys::config_value("dock_sigue").is_some_and(|v| v.trim() == "1");
    FOLLOW_ON.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

pub fn set_follows(on: bool) {
    FOLLOW_ON.store(if on { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
    if on { crate::sys::set_config_value("dock_sigue", "1") } else { crate::sys::remove_config_value("dock_sigue"); *FOLLOWED.lock().unwrap() = None; }
    crate::dock::display_changed();
}

/// Moves the Dock to that monitor (mouse pushed against its edge).
pub fn move_dock(name: &str) {
    *FOLLOWED.lock().unwrap() = Some(name.to_string());
    crate::dock::display_changed();
}

/// Is the point against that edge of the monitor? `edge`: 0 left, 1 bottom, 2 right.
pub fn at_edge(rc: RECT, x: i32, y: i32, edge: u8) -> bool {
    if x < rc.left || x >= rc.right || y < rc.top || y >= rc.bottom { return false; }
    match edge { 0 => x <= rc.left + 1, 2 => x >= rc.right - 2, _ => y >= rc.bottom - 2 }
}

/// Short name for the picker: "Principal", "Pantalla 2"...
pub fn label(v: &[Display], i: usize) -> String {
    if v.get(i).is_some_and(|p| p.primary) { crate::i18n::t("Principal").into() } else { crate::i18n::tf("Pantalla {}", &[&(i + 1).to_string()]) }
}

/// Moves the bar to monitor `i` (Glassbar relaunches to lay everything out). A Dock that followed the
/// bar moves with it; one with its own monitor stays.
pub fn set_bar(i: usize) {
    let (v, ib, _) = selection();
    let Some(p) = v.get(i) else { return };
    if i == ib { return; }
    if p.primary { crate::sys::remove_config_value("pantalla_barra") } else { crate::sys::set_config_value("pantalla_barra", &p.name) }
    // A Dock pinned to the bar's new monitor goes back to "with the bar"
    if crate::sys::config_value("pantalla_dock").is_some_and(|d| d.eq_ignore_ascii_case(&p.name)) { crate::sys::remove_config_value("pantalla_dock"); }
    invalidate();
    crate::card::close(crate::card::Why::BarMoved);
    crate::profiles::relaunch();
}

/// Moves the Dock to monitor `i` (the bar's monitor means "with the bar").
pub fn set_dock(i: usize) {
    let (v, ib, id) = selection();
    let Some(p) = v.get(i) else { return };
    if i == id { return; }
    if i == ib { crate::sys::remove_config_value("pantalla_dock") } else { crate::sys::set_config_value("pantalla_dock", &p.name) }
    invalidate();
    crate::dock::display_changed();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(name: &str, primary: bool, left: i32) -> Display {
        let rc = RECT { left, top: 0, right: left + 1920, bottom: 1080 };
        Display { name: name.into(), primary: primary, rc, hm: 0 }
    }

    #[test]
    fn primary_first_then_left_to_right() {
        let mut v = vec![p(r"\\.\DISPLAY3", false, 1920), p(r"\\.\DISPLAY2", false, -1920), p(r"\\.\DISPLAY1", true, 0)];
        sort_screens(&mut v);
        let n: Vec<&str> = v.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(n, [r"\\.\DISPLAY1", r"\\.\DISPLAY2", r"\\.\DISPLAY3"]);
    }

    #[test]
    fn edge_of_each_monitor() {
        let rc = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(at_edge(rc, 2500, 1079, 1) && at_edge(rc, 2500, 1078, 1) && !at_edge(rc, 2500, 1070, 1));
        assert!(at_edge(rc, 1920, 500, 0) && !at_edge(rc, 1919, 500, 0));
        assert!(at_edge(rc, 3839, 500, 2) && !at_edge(rc, 3000, 500, 2));
        // Not on another monitor
        assert!(!at_edge(rc, 100, 1079, 1));
    }

    #[test]
    fn choice_with_monitors_coming_and_going() {
        let v = vec![p(r"\\.\DISPLAY1", true, 0), p(r"\\.\DISPLAY2", false, 1920)];
        // Nothing saved: bar on the primary, Dock with it
        assert_eq!(bar_index(&v, None), 0);
        assert_eq!(dock_index(&v, None, None), 0);
        // Bar on monitor 2: the Dock follows
        assert_eq!(bar_index(&v, Some(r"\\.\display2")), 1);
        assert_eq!(dock_index(&v, Some(r"\\.\DISPLAY2"), None), 1);
        // Dock pinned to the primary with the bar on 2
        assert_eq!(dock_index(&v, Some(r"\\.\DISPLAY2"), Some(r"\\.\DISPLAY1")), 0);
        // Monitor 2 disconnected: both fall back to the primary (saved values kept)
        let only = vec![p(r"\\.\DISPLAY1", true, 0)];
        assert_eq!(bar_index(&only, Some(r"\\.\DISPLAY2")), 0);
        assert_eq!(dock_index(&only, Some(r"\\.\DISPLAY2"), Some(r"\\.\DISPLAY2")), 0);
    }
}

/// Offscreen render: a fake second monitor on the right (bar on the primary).
pub fn fake_two() {
    let mut v = enumerate();
    if v.len() < 2 {
        let r = v.first().map(|p| p.rc).unwrap_or(RECT { left: 0, top: 0, right: 1920, bottom: 1080 });
        v.push(Display { name: r"\\.\DISPLAY9".into(), primary: false, rc: RECT { left: r.right, top: 0, right: r.right + 2560, bottom: 1440 }, hm: 0 });
    }
    *CACHE.lock().unwrap() = Some((v, 0, 0));
}
