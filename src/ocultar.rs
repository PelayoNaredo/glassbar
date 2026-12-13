//! Ocultar la barra automáticamente: sin hueco reservado (las ventanas usan toda la pantalla), la
//! barra se desliza fuera y vuelve al dejar el ratón un momento en su borde, o mientras haya algo
//! suyo abierto (un panel, un menú, la tarjeta o un aviso en la isla).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::sys;

/// Temporizador de cada barra mientras la opción está puesta.
pub const TIMER: usize = 17;
/// Cada cuánto se mira el ratón en reposo y cada cuánto se mueve la barra al deslizarse (ms).
const LENTO: u32 = 80;
const RAPIDO: u32 = 15;
/// Lo que tarda en salir o esconderse (s), lo que hay que dejar el ratón en el borde para que salga
/// (para no sacarla al ir a las pestañas de una ventana maximizada) y lo que aguanta al irse (s).
const DURA: f32 = 0.20;
const ESPERA_SALIR: f32 = 0.18;
const ESPERA_IRSE: f32 = 0.60;

static ON: AtomicU8 = AtomicU8::new(2);

pub fn activo() -> bool {
    match ON.load(Ordering::Relaxed) {
        2 => { let on = sys::config_value("barra_ocultar").is_some_and(|v| v.eq_ignore_ascii_case("si")); ON.store(on as u8, Ordering::Relaxed); on }
        v => v == 1,
    }
}

pub fn set(on: bool) {
    ON.store(on as u8, Ordering::Relaxed);
    sys::set_config_value("barra_ocultar", if on { "si" } else { "no" });
}

struct Est {
    /// 1 = a la vista, 0 = escondida del todo
    f: f32,
    /// Desde cuándo está el ratón en el borde (escondida) o fuera de la barra (a la vista)
    borde: Option<Instant>,
    fuera: Option<Instant>,
    ult: Instant,
    rapido: bool,
}

thread_local! { static EST: RefCell<HashMap<isize, Est>> = RefCell::new(HashMap::new()); }

/// Cuánto asoma la barra de `hwnd` (1 si la opción está quitada).
pub fn visible(hwnd: HWND) -> f32 {
    if !activo() { return 1.0; }
    EST.with(|e| e.borrow().get(&(hwnd.0 as isize)).map(|e| e.f).unwrap_or(1.0))
}

/// Píxeles que la barra (de alto `h`) lleva fuera de la pantalla.
pub fn fuera_px(f: f32, h: i32) -> i32 {
    let k = f.clamp(0.0, 1.0);
    let suave = k * k * (3.0 - 2.0 * k);
    ((1.0 - suave) * h as f32).round() as i32
}

/// Pone la barra en su borde, con lo que lleve escondido. `h` es su alto en píxeles.
pub fn colocar(hwnd: HWND, h: i32, con_tamano: bool) {
    let pm = crate::pantallas::de_ventana(hwnd);
    let off = fuera_px(visible(hwnd), h);
    let y = if crate::bar_bottom() { pm.rc.bottom - h + off } else { pm.rc.top - off };
    unsafe {
        if con_tamano { let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), pm.rc.left, y, pm.ancho(), h, SWP_NOACTIVATE); }
        else { let _ = SetWindowPos(hwnd, None, pm.rc.left, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    }
}

/// Pone o quita el temporizador de una barra según la opción.
pub fn arrancar(hwnd: HWND) {
    unsafe {
        if activo() {
            let ahora = Instant::now();
            EST.with(|e| { e.borrow_mut().insert(hwnd.0 as isize, Est { f: 1.0, borde: None, fuera: Some(ahora), ult: ahora, rapido: false }); });
            SetTimer(Some(hwnd), TIMER, LENTO, None);
        } else {
            let _ = KillTimer(Some(hwnd), TIMER);
            EST.with(|e| { e.borrow_mut().remove(&(hwnd.0 as isize)); });
        }
    }
}

/// Una barra que se cierra (se desconectó su pantalla).
pub fn olvidar(hwnd: HWND) { EST.with(|e| { e.borrow_mut().remove(&(hwnd.0 as isize)); }); }

/// ¿Hay algo de la barra abierto que no debe quedarse sin ella?
fn ocupada() -> bool {
    crate::popup::open_kind().is_some() || crate::card::is_open() || crate::popmenu::running() || crate::live::current().is_some()
}

/// ¿Debe estar a la vista? `p` es el ratón; `f`, cuánto asoma ahora.
pub fn raton_la_pide(p: (i32, i32), rc: (i32, i32, i32, i32), h: i32, bottom: bool, f: f32) -> bool {
    let (l, t, r, b) = rc;
    if p.0 < l || p.0 >= r || p.1 < t || p.1 >= b { return false; }
    // Escondida: solo la fila del borde. A la vista: toda la barra y un poco más
    let alcance = if f > 0.0 { fuera_px(1.0 - f, h).max(1) + 6 } else { 2 };
    if bottom { p.1 >= b - alcance } else { p.1 < t + alcance }
}

/// Tic del temporizador de `hwnd`: decide y mueve.
pub fn tic(hwnd: HWND, h: i32) {
    unsafe {
        if !activo() { let _ = KillTimer(Some(hwnd), TIMER); return; }
        if !IsWindowVisible(hwnd).as_bool() { return; }
        let pm = crate::pantallas::de_ventana(hwnd);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let ahora = Instant::now();
        let ocupada = ocupada();
        let reducido = crate::deskv3::reduced();
        let cambio = EST.with(|e| {
            let mut e = e.borrow_mut();
            let est = e.entry(hwnd.0 as isize).or_insert(Est { f: 1.0, borde: None, fuera: Some(ahora), ult: ahora, rapido: false });
            let dt = crate::card::paso(ahora.duration_since(est.ult).as_secs_f32().min(0.1));
            est.ult = ahora;
            let pide = raton_la_pide((p.x, p.y), (pm.rc.left, pm.rc.top, pm.rc.right, pm.rc.bottom), h, crate::bar_bottom(), est.f);
            let quiere = if ocupada { est.borde = None; est.fuera = None; true }
                else if pide {
                    est.fuera = None;
                    // Ya asomando no hay que esperar; escondida del todo, un momento en el borde
                    est.f > 0.0 || est.borde.get_or_insert(ahora).elapsed().as_secs_f32() >= ESPERA_SALIR
                } else {
                    est.borde = None;
                    est.f > 0.0 && est.fuera.get_or_insert(ahora).elapsed().as_secs_f32() < ESPERA_IRSE
                };
            let meta = if quiere { 1.0 } else { 0.0 };
            let antes = est.f;
            if reducido { est.f = meta; } else if est.f < meta { est.f = (est.f + dt / DURA).min(1.0); } else if est.f > meta { est.f = (est.f - dt / DURA).max(0.0); }
            let moviendo = est.f != meta;
            let rapido = moviendo || (pide && est.f == 0.0);
            let cambia_ritmo = rapido != est.rapido;
            est.rapido = rapido;
            (est.f != antes, cambia_ritmo.then_some(rapido))
        });
        if let Some(rapido) = cambio.1 { SetTimer(Some(hwnd), TIMER, if rapido { RAPIDO } else { LENTO }, None); }
        if cambio.0 { colocar(hwnd, h, false); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_barra_escondida_solo_sale_desde_el_borde_de_su_pantalla() {
        let rc = (0, 0, 1920, 1080);
        // Escondida arriba: la fila del borde sí, un poco más abajo no
        assert!(raton_la_pide((500, 0), rc, 60, false, 0.0));
        assert!(!raton_la_pide((500, 8), rc, 60, false, 0.0));
        // A la vista: toda la barra y un margen
        assert!(raton_la_pide((500, 62), rc, 60, false, 1.0));
        assert!(!raton_la_pide((500, 80), rc, 60, false, 1.0));
        // Abajo, y nunca desde otra pantalla
        assert!(raton_la_pide((500, 1079), rc, 60, true, 0.0));
        assert!(!raton_la_pide((500, 1000), rc, 60, true, 0.0));
        assert!(!raton_la_pide((2000, 0), rc, 60, false, 0.0));
        assert!(!raton_la_pide((500, -1), rc, 60, false, 1.0));
        // Escondida del todo queda entera fuera; a la vista, nada
        assert_eq!(fuera_px(0.0, 60), 60);
        assert_eq!(fuera_px(1.0, 60), 0);
    }
}
