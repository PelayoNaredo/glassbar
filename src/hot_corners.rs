//! Hot corners (as in macOS): resting the mouse in a screen corner triggers an action.
//! Keys `esquina_ti`, `esquina_td`, `esquina_bi`, `esquina_bd` (top/bottom, left/right).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_ESQUINA: u32 = WM_USER + 78;

/// (key in the config file, label).
pub const ACCIONES: [(&str, &str); 9] = [
    ("nada", "Nada"), ("escritorio", "Escritorio"), ("ventanas", "Ventanas"), ("buscar", "Buscar"), ("bloquear", "Bloquear"),
    ("control", "Centro de control"), ("mision", "Control de misiones"), ("avisos", "Notificaciones"), ("pantalla", "Apagar la pantalla"),
];
/// How many fit in the Settings picker; the rest only by editing the file.
pub const EN_AJUSTES: usize = 5;
pub const CLAVES: [&str; 4] = ["esquina_ti", "esquina_td", "esquina_bi", "esquina_bd"];
pub const NOMBRES: [&str; 4] = ["Arriba a la izquierda", "Arriba a la derecha", "Abajo a la izquierda", "Abajo a la derecha"];

static CONFIG: Mutex<Option<[u8; 4]>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn leer(v: &str) -> u8 { ACCIONES.iter().position(|a| a.0 == v.trim().to_ascii_lowercase()).unwrap_or(0) as u8 }

pub fn conf() -> [u8; 4] {
    let mut g = CONFIG.lock().unwrap();
    *g.get_or_insert_with(|| std::array::from_fn(|i| crate::sys::config_value(CLAVES[i]).map(|v| leer(&v)).unwrap_or(0)))
}

pub fn poner(corner: usize, action: u8) {
    let Some(k) = CLAVES.get(corner) else { return };
    if action == 0 { crate::sys::remove_config_value(k) } else { crate::sys::set_config_value(k, ACCIONES[action as usize % ACCIONES.len()].0) }
    *CONFIG.lock().unwrap() = None;
    arrancar();
}

/// Corner of `rc` the point is in, with a 2 px margin.
pub fn esquina_de(rc: RECT, x: i32, y: i32) -> Option<usize> {
    let (left, right) = (x <= rc.left + 1, x >= rc.right - 2);
    let (top, bottom) = (y <= rc.top + 1, y >= rc.bottom - 2);
    match (top, bottom, left, right) {
        (true, _, true, _) => Some(0), (true, _, _, true) => Some(1),
        (_, true, true, _) => Some(2), (_, true, _, true) => Some(3),
        _ => None,
    }
}

/// Polls the mouse every 80 ms (no hooks), only while some corner has an action.
pub fn arrancar() {
    if conf().iter().all(|a| *a == 0) || RUNNING.swap(true, Ordering::SeqCst) { return; }
    std::thread::Builder::new().name("esquinas".into()).spawn(|| {
        let mut inside: Option<(usize, std::time::Instant)> = None;
        let mut fired = false;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(80));
            let c = conf();
            if c.iter().all(|a| *a == 0) { RUNNING.store(false, Ordering::SeqCst); return; }
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_err() { continue; }
            // Ignore while a button is held (dragging) or a fullscreen game/video is up
            let button = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000 != 0 };
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let mon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
            let rc = if unsafe { GetMonitorInfoW(mon, &mut mi) }.as_bool() { mi.rcMonitor } else { continue };
            let e = esquina_de(rc, pt.x, pt.y).filter(|e| c[*e] != 0 && !button && !crate::fullscreen());
            match (e, inside) {
                (Some(e), Some((d, t))) if e == d => {
                    if !fired && t.elapsed().as_millis() >= 250 {
                        fired = true;
                        unsafe { let _ = PostMessageW(Some(crate::bar_hwnd()), WM_ESQUINA, WPARAM(c[e] as usize), LPARAM(0)); }
                    }
                }
                (Some(e), _) => { inside = Some((e, std::time::Instant::now())); fired = false; }
                (None, _) => { inside = None; fired = false; }
            }
        }
    }).ok();
}

/// Runs the action (on the bar thread).
pub fn hacer(action: usize) {
    use crate::sys::{combo, vk};
    match ACCIONES.get(action).map(|a| a.0) {
        Some("escritorio") => combo(&[VK_LWIN, vk(b'D')]),
        Some("ventanas") => combo(&[VK_LWIN, VK_TAB]),
        Some("buscar") => crate::search::toggle(),
        Some("bloquear") => unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); },
        Some("control") => crate::ccenter::toggle(crate::bar_hwnd()),
        Some("mision") => crate::mission::alternar(),
        Some("avisos") => combo(&[VK_LWIN, vk(b'N')]),
        Some("pantalla") => unsafe { let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2), SMTO_ABORTIFHUNG, 500, None); },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corners_and_keys() {
        let rc = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(esquina_de(rc, 0, 0), Some(0));
        assert_eq!(esquina_de(rc, 1919, 1), Some(1));
        assert_eq!(esquina_de(rc, 1, 1079), Some(2));
        assert_eq!(esquina_de(rc, 1918, 1078), Some(3));
        assert_eq!(esquina_de(rc, 960, 0), None);
        assert_eq!(esquina_de(rc, 5, 5), None);
        let rc2 = RECT { left: -1280, top: 200, right: 0, bottom: 920 };
        assert_eq!(esquina_de(rc2, -1280, 919), Some(2));
        assert_eq!(leer("Buscar"), 3);
        assert_eq!(leer("cosa rara"), 0);
    }
}
