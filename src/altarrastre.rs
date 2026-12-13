//! Mover y redimensionar ventanas con Alt+arrastre desde cualquier punto (como en Linux):
//! Alt + botón izquierdo mueve; Alt + botón derecho cambia el tamaño desde la esquina más cercana.
//! Apagado de salida (`alt_arrastre = 1`): Alt+clic es de algunas apps (varios cursores en editores).

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static ON: AtomicU8 = AtomicU8::new(0);
static HILO: AtomicBool = AtomicBool::new(false);

/// Arrastre en curso: ventana, si es tamaño, punto inicial, rectángulo inicial y esquina (x, y: -1/1).
struct Arr { h: isize, tam: bool, p0: POINT, r0: RECT, ex: i32, ey: i32 }
static ARR: Mutex<Option<Arr>> = Mutex::new(None);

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
    arrancar();
}

/// El gancho del ratón solo se pone si está encendido (y se queda: quitarlo exige su hilo).
pub fn arrancar() {
    if !on() || HILO.swap(true, Ordering::SeqCst) { return; }
    std::thread::Builder::new().name("alt-arrastre".into()).spawn(|| unsafe {
        let Ok(_h) = SetWindowsHookExW(WH_MOUSE_LL, Some(gancho), None, 0) else { HILO.store(false, Ordering::SeqCst); return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
    }).ok();
}

fn abajo(vk: VIRTUAL_KEY) -> bool { unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 } }

/// Nueva posición y tamaño: mover suma el desplazamiento; redimensionar estira la esquina agarrada.
pub fn calcular(r0: RECT, dx: i32, dy: i32, tam: bool, ex: i32, ey: i32) -> RECT {
    if !tam { return RECT { left: r0.left + dx, top: r0.top + dy, right: r0.right + dx, bottom: r0.bottom + dy }; }
    const MIN: i32 = 160;
    let mut r = r0;
    if ex < 0 { r.left = (r0.left + dx).min(r0.right - MIN); } else { r.right = (r0.right + dx).max(r0.left + MIN); }
    if ey < 0 { r.top = (r0.top + dy).min(r0.bottom - MIN); } else { r.bottom = (r0.bottom + dy).max(r0.top + MIN); }
    r
}

/// Ventana de app que se puede mover bajo el punto (no el escritorio, la barra de tareas ni Glassbar).
fn ventana_en(pt: POINT) -> Option<HWND> {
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

/// Una tecla muda tras Alt: así soltar Alt no abre el menú de la app.
fn tecla_muda() {
    let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), ..Default::default() } } };
    let u = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } };
    unsafe { SendInput(&[i, u], std::mem::size_of::<INPUT>() as i32); }
}

unsafe extern "system" fn gancho(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code < 0 || !on() { return CallNextHookEx(None, code, wp, lp); }
        let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
        // Lo que inyecta otro programa (o este) no se toca
        if m.flags & LLMHF_INJECTED != 0 { return CallNextHookEx(None, code, wp, lp); }
        let msg = wp.0 as u32;
        let mut g = ARR.lock().unwrap();
        match msg {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN if g.is_none() && abajo(VK_MENU) && !abajo(VK_CONTROL) && !abajo(VK_LWIN) && !crate::fullscreen() => {
                let Some(h) = ventana_en(m.pt) else { return CallNextHookEx(None, code, wp, lp) };
                // Maximizada: se restaura primero (como al arrastrar su título)
                if IsZoomed(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
                let mut r0 = RECT::default();
                let _ = GetWindowRect(h, &mut r0);
                let tam = msg == WM_RBUTTONDOWN;
                let ex = if m.pt.x < (r0.left + r0.right) / 2 { -1 } else { 1 };
                let ey = if m.pt.y < (r0.top + r0.bottom) / 2 { -1 } else { 1 };
                *g = Some(Arr { h: h.0 as isize, tam, p0: m.pt, r0, ex, ey });
                drop(g);
                tecla_muda();
                return LRESULT(1);
            }
            WM_MOUSEMOVE => {
                // Si se perdió el soltar (otro gancho, bloqueo de pantalla…), el arrastre acaba
                if g.as_ref().is_some_and(|a| !abajo(if a.tam { VK_RBUTTON } else { VK_LBUTTON })) { *g = None; }
                if let Some(a) = g.as_ref() {
                    let r = calcular(a.r0, m.pt.x - a.p0.x, m.pt.y - a.p0.y, a.tam, a.ex, a.ey);
                    let fl = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS | if a.tam { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOSIZE };
                    let _ = SetWindowPos(HWND(a.h as _), None, r.left, r.top, r.right - r.left, r.bottom - r.top, fl);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some(a) = g.as_ref() {
                    if a.tam == (msg == WM_RBUTTONUP) { *g = None; return LRESULT(1); }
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
    fn mover_y_estirar() {
        let r0 = RECT { left: 100, top: 100, right: 600, bottom: 500 };
        assert_eq!(calcular(r0, 30, -20, false, 1, 1), RECT { left: 130, top: 80, right: 630, bottom: 480 });
        // Esquina de abajo a la derecha
        assert_eq!(calcular(r0, 50, 40, true, 1, 1), RECT { left: 100, top: 100, right: 650, bottom: 540 });
        // Arriba a la izquierda, sin bajar del mínimo
        assert_eq!(calcular(r0, 1000, 1000, true, -1, -1), RECT { left: 440, top: 340, right: 600, bottom: 500 });
    }
}

// ---------------------------------------------------------------- esquinas redondeadas para apps viejas
/// ¿Redondear las esquinas de las ventanas que no las piden? (`esquinas_redondas = 1`; de salida, no)
static RED: AtomicU8 = AtomicU8::new(0);
pub fn set_redondear(on: bool) {
    if on { crate::sys::set_config_value("esquinas_redondas", "1") } else { crate::sys::remove_config_value("esquinas_redondas") }
    RED.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}
pub fn redondear_on() -> bool {
    let v = RED.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = crate::sys::config_value("esquinas_redondas").is_some_and(|v| v.trim() == "1");
    RED.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

/// Pide a DWM esquinas redondeadas para esa ventana si no eligió ninguna (Windows deja hacerlo desde
/// fuera). Las que pidieron esquinas cuadradas a propósito se respetan.
pub fn redondear(h: HWND) {
    use windows::Win32::Graphics::Dwm::*;
    if !redondear_on() || h.0.is_null() { return; }
    unsafe {
        let st = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        if st & WS_CAPTION.0 == 0 && st & WS_THICKFRAME.0 == 0 { return; }
        let mut v = 0i32;
        if DwmGetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &mut v as *mut _ as *mut _, 4).is_ok() && v != DWMWCP_DEFAULT.0 { return; }
        let r = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &r as *const _ as *const _, 4);
    }
}
