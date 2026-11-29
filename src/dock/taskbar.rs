//! Ocultar la barra de tareas de Windows para que el Dock la sustituya (opción apagada de serie).
//!
//! Se hace como lo hacen las barras alternativas, y siempre de forma reversible: se pone la barra en
//! «ocultar automáticamente» (así Windows deja de reservarle su hueco y las ventanas maximizadas llegan
//! hasta el Dock) y se esconden sus ventanas (la principal y las de los demás monitores). Antes de tocar
//! nada se apunta en `barra_windows_oculta.ini` cómo estaba. Al salir, al apagar la opción, al cerrar la
//! sesión o si Glassbar se cae (aviso de fallo), se deja como estaba y se borra la nota; si Glassbar se cerró
//! sin poder hacerlo (lo mataron, se fue la luz), al arrancar encuentra la nota y lo arregla. No se
//! escribe nada en el registro: el estado de «ocultar automáticamente» lo guarda Windows por su cuenta y
//! se le devuelve el que tenía.

use super::*;
use std::sync::atomic::AtomicBool;

static HIDDEN: AtomicBool = AtomicBool::new(false);

fn marker() -> String { sys::config_dir() + "\\barra_windows_oculta.ini" }

/// Estado que se apuntó antes de ocultarla (None si no hay nota).
fn saved_state() -> Option<u32> {
    let txt = std::fs::read_to_string(marker()).ok()?;
    txt.lines().find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == "estado").and_then(|(_, v)| v.trim().parse().ok())).or(Some(0))
}

/// Barras de tareas del Explorador: la principal y la de cada monitor secundario.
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

/// ¿Está oculta por el Dock?
pub(super) fn hidden() -> bool { HIDDEN.load(Ordering::Relaxed) }

/// La oculta (apuntando antes cómo estaba).
pub(super) fn hide() {
    if trayhost::explorer_tray().is_none() { return; }
    if saved_state().is_none() {
        let st = get_state();
        let _ = std::fs::create_dir_all(sys::config_dir());
        // Escritura atómica: nunca queda una nota a medias
        let tmp = marker() + ".tmp";
        if std::fs::write(&tmp, format!("; Glassbar ocultó la barra de tareas de Windows; al arrancar se deja como estaba\nestado = {st}\n")).is_err() || std::fs::rename(&tmp, marker()).is_err() { return; }
    }
    let orig = saved_state().unwrap_or(0);
    if orig & ABS_AUTOHIDE == 0 && get_state() & ABS_AUTOHIDE == 0 { set_state(orig | ABS_AUTOHIDE); }
    HIDDEN.store(true, Ordering::Relaxed);
    enforce();
}

/// Mientras está oculta: el Explorador la vuelve a enseñar (al reiniciarse, al cambiar de pantalla, con
/// el ratón en el borde…) y se esconde otra vez.
pub(super) fn enforce() {
    if !hidden() { return; }
    for (h, _) in trays() {
        unsafe { if IsWindowVisible(h).as_bool() { let _ = ShowWindow(h, SW_HIDE); } }
    }
}

/// La deja como estaba y borra la nota. Se puede llamar siempre (sin nota y sin ocultar, no hace nada).
pub(crate) fn restore() {
    let saved = saved_state();
    if saved.is_none() && !hidden() { return; }
    HIDDEN.store(false, Ordering::Relaxed);
    if let Some(orig) = saved {
        if get_state() != orig { set_state(orig); }
    }
    for (h, primary) in trays() {
        // Con la barra de Glassbar abajo, la principal la gestiona ella (sigue escondida)
        if primary && crate::bar_bottom() { continue; }
        unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
    }
    let _ = std::fs::remove_file(marker());
}

/// Al arrancar: si un cierre anterior la dejó oculta, se arregla.
pub(super) fn recover() {
    if saved_state().is_some() { restore(); }
}
