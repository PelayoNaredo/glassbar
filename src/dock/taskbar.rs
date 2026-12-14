//! Hides the Windows taskbar so the Dock replaces it (off by default). Always reversible: the original
//! auto-hide state is saved to `barra_windows_oculta.ini` first and restored on exit, crash or next start.

use super::*;
use std::sync::atomic::AtomicBool;

static HIDDEN: AtomicBool = AtomicBool::new(false);

fn marker() -> String { sys::config_dir() + "\\barra_windows_oculta.ini" }

/// State saved before hiding (None if there is no marker).
fn saved_state() -> Option<u32> {
    let txt = std::fs::read_to_string(marker()).ok()?;
    txt.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == "estado").and_then(|(_, v)| v.trim().parse().ok())).or(Some(0))
}

/// Explorer taskbars: the primary one and one per secondary monitor.
fn trays() -> Vec<(HWND, bool)> {
    let mut v: Vec<(HWND, bool)> = trayhost::explorer_tray().map(|h| (h, true)).into_iter().collect();
    unsafe {
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_SecondaryTrayWnd"), None) {
            if h.0.is_null() { break; }
            v.push((h, false));
            after = Some(h);
            if v.len() > 16 { break; }
        }
    }
    v
}

fn get_state() -> u32 {
    let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
    crate::appbar(ABM_GETSTATE, &mut abd) as u32
}

fn set_state(st: u32) {
    let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: trayhost::explorer_tray().unwrap_or_default(), lParam: LPARAM(st as isize), ..Default::default() };
    crate::appbar(ABM_SETSTATE, &mut abd);
}

pub(super) fn hidden() -> bool { HIDDEN.load(Ordering::Relaxed) }

/// Auto-hide makes Windows release the reserved strip, so maximized windows reach the Dock.
pub(super) fn hide() {
    if trayhost::explorer_tray().is_none() { return; }
    if saved_state().is_none() {
        let st = get_state();
        let _ = std::fs::create_dir_all(sys::config_dir());
        // Atomic write: never leave a half-written marker
        let tmp = marker() + ".tmp";
        if std::fs::write(&tmp, format!("; Glassbar ocultó la barra de tareas de Windows; al arrancar se deja como estaba\nestado = {st}\n")).is_err() || std::fs::rename(&tmp, marker()).is_err() { return; }
    }
    let orig = saved_state().unwrap_or(0);
    if orig & ABS_AUTOHIDE == 0 && get_state() & ABS_AUTOHIDE == 0 { set_state(orig | ABS_AUTOHIDE); }
    HIDDEN.store(true, Ordering::Relaxed);
    enforce();
}

/// Explorer shows it again (on restart, display change, mouse at the edge…), so hide it again.
pub(super) fn enforce() {
    if !hidden() { return; }
    for (h, _) in trays() {
        unsafe { if IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_HIDE); } }
    }
}

/// Restores the original state and deletes the marker. Safe to call anytime.
pub(crate) fn restore() {
    let saved = saved_state();
    if saved.is_none() && !hidden() { return; }
    HIDDEN.store(false, Ordering::Relaxed);
    if let Some(orig) = saved {
        if get_state() != orig { set_state(orig); }
    }
    for (h, primary) in trays() {
        // With Glassbar's bar at the bottom, the bar owns the primary taskbar (stays hidden)
        if primary && crate::bar_bottom() { continue; }
        unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    }
    let _ = std::fs::remove_file(marker());
}

/// On startup: fixes a taskbar left hidden by a previous unclean exit.
pub(super) fn recover() {
    if saved_state().is_some() { restore(); }
}
