//! Varias pantallas: en cuál va la barra y en cuál el Dock.
//!
//! Cada uno guarda el nombre de dispositivo de Windows de su pantalla (`\\.\DISPLAY2`) en config.ini
//! (`pantalla_barra`, `pantalla_dock`). Sin valor, la barra va en la principal y el Dock con la barra. Si esa
//! pantalla no está conectada, van a la principal; al volver a conectarla, regresan solos (se resuelve
//! de nuevo con cada cambio de pantallas).
//!
//! La lista de pantallas se guarda hasta que Windows avisa de un cambio (`invalidar`): enumerarlas cuesta
//! poco, pero se pide en cada clic que abre un panel.

use std::sync::Mutex;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::BOOL;

#[derive(Clone, Debug, PartialEq)]
pub struct Pantalla {
    /// Nombre de dispositivo (`\\.\DISPLAY1`): lo que se guarda
    pub nombre: String,
    pub principal: bool,
    /// Rectángulo entero, en píxeles de escritorio virtual
    pub rc: RECT,
    pub hm: isize,
}

impl Pantalla {
    pub fn ancho(&self) -> i32 { self.rc.right - self.rc.left }
    pub fn hmonitor(&self) -> HMONITOR { HMONITOR(self.hm as _) }
    /// La pantalla imaginaria de MACBAR_PANTALLA_PRUEBA (una franja de la principal).
    pub fn es_prueba(&self) -> bool { self.nombre == PRUEBA }
    /// Área de trabajo ahora mismo (cambia al reservar sitio la barra o el Dock: no se guarda).
    pub fn work(&self) -> RECT {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if self.hm != 0 && unsafe { GetMonitorInfoW(self.hmonitor(), &mut mi) }.as_bool() { mi.rcWork } else { self.rc }
    }
}

/// Pantallas conectadas y la elección ya resuelta (índices de la barra y del Dock): se pide en cada
/// fotograma del Dock, así que no se lee config.ini más que al cambiar algo.
static CACHE: Mutex<Option<(Vec<Pantalla>, usize, usize)>> = Mutex::new(None);

const PRUEBA: &str = r"\\.\PRUEBA";

/// Las pantallas cambiaron (conectar, desconectar, resolución, escala, área de trabajo).
pub fn invalidar() { *CACHE.lock().unwrap() = None; }

/// Lo que se elige en Configuración: (pantallas conectadas —la principal primero y las demás de
/// izquierda a derecha—, la de la barra, la del Dock).
pub fn eleccion() -> (Vec<Pantalla>, usize, usize) {
    if let Some(c) = CACHE.lock().unwrap().as_ref() { return c.clone(); }
    let v = enumerar();
    let b = crate::sys::config_value("pantalla_barra");
    let d = crate::sys::config_value("pantalla_dock");
    let c = (v.clone(), indice_barra(&v, b.as_deref()), indice_dock(&v, b.as_deref(), d.as_deref()));
    // Sin pantallas (al volver de suspender puede pasar un instante): no se guarda
    if !v.is_empty() { *CACHE.lock().unwrap() = Some(c.clone()); }
    c
}

pub fn todas() -> Vec<Pantalla> { eleccion().0 }

fn enumerar() -> Vec<Pantalla> {
    unsafe extern "system" fn una(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        let v = unsafe { &mut *(lp.0 as *mut Vec<Pantalla>) };
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(hm, &mut mi as *mut _ as *mut MONITORINFO) }.as_bool() {
            let n = mi.szDevice.iter().position(|&c| c == 0).unwrap_or(mi.szDevice.len());
            v.push(Pantalla {
                nombre: String::from_utf16_lossy(&mi.szDevice[..n]),
                principal: mi.monitorInfo.dwFlags & 1 != 0,
                rc: mi.monitorInfo.rcMonitor,
                hm: hm.0 as isize,
            });
        }
        true.into()
    }
    let mut v: Vec<Pantalla> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(una), LPARAM(&mut v as *mut _ as isize)); }
    // Prueba sin segunda pantalla: una franja de la principal, 140 px más abajo, hace de otra pantalla
    if std::env::var_os("MACBAR_PANTALLA_PRUEBA").is_some() {
        if let Some(r) = v.iter().find(|p| p.principal).map(|p| p.rc) {
            v.push(Pantalla { nombre: PRUEBA.into(), principal: false, rc: RECT { left: r.left, top: r.top + 140, right: r.right, bottom: r.top + 700 }, hm: 0 });
        }
    }
    ordenar(&mut v);
    v
}

fn ordenar(v: &mut [Pantalla]) {
    v.sort_by_key(|p| (!p.principal, p.rc.left, p.rc.top));
}

/// La pantalla guardada en `clave`, o `None` si no hay nada guardado o no está conectada.
fn guardada(v: &[Pantalla], nombre: Option<&str>) -> Option<usize> {
    let n = nombre?.trim();
    v.iter().position(|p| p.nombre.eq_ignore_ascii_case(n))
}

/// Índice (en `todas()`) de la pantalla de la barra.
fn indice_barra(v: &[Pantalla], barra: Option<&str>) -> usize {
    guardada(v, barra).unwrap_or(0)
}

/// Índice de la del Dock: la suya, o con la barra.
fn indice_dock(v: &[Pantalla], barra: Option<&str>, dock: Option<&str>) -> usize {
    guardada(v, dock).unwrap_or_else(|| indice_barra(v, barra))
}

/// Una pantalla de reserva, por si Windows no da ninguna (no debería pasar).
fn reserva() -> Pantalla {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    let rc = unsafe { RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN).max(1), bottom: GetSystemMetrics(SM_CYSCREEN).max(1) } };
    Pantalla { nombre: String::new(), principal: true, rc, hm: 0 }
}

/// Pantalla de la barra principal (la elegida en Configuración, o la principal de Windows).
pub fn principal() -> Pantalla {
    let (v, i, _) = eleccion();
    v.get(i).cloned().unwrap_or_else(reserva)
}

/// Pantalla de la barra ACTIVA (la de la pantalla donde se trabaja): ahí salen sus paneles, menús,
/// buscador y Configuración.
pub fn barra() -> Pantalla { de_ventana(crate::bar_hwnd()) }

/// Barras de las demás pantallas: (ventana, nombre de su pantalla).
static OTRAS: Mutex<Vec<(isize, String)>> = Mutex::new(Vec::new());

pub fn registrar(hwnd: isize, nombre: &str) { OTRAS.lock().unwrap().push((hwnd, nombre.to_string())); }
pub fn olvidar(hwnd: isize) { OTRAS.lock().unwrap().retain(|o| o.0 != hwnd); }
/// Las barras de las demás pantallas y la pantalla de cada una.
pub fn otras() -> Vec<(isize, String)> { OTRAS.lock().unwrap().clone() }

/// Pantalla de una ventana de barra: la suya si es de otra pantalla; si no, la de la principal.
pub fn de_ventana(hwnd: windows::Win32::Foundation::HWND) -> Pantalla {
    let n = OTRAS.lock().unwrap().iter().find(|o| o.0 == hwnd.0 as isize).map(|o| o.1.clone());
    match n {
        Some(n) => todas().into_iter().find(|p| p.nombre == n).unwrap_or_else(principal),
        None => principal(),
    }
}

/// ¿Una barra en cada pantalla? (como macOS; arra_en_todas = no en config.ini lo apaga)
pub fn en_todas() -> bool {
    !crate::sys::config_value("barra_en_todas").is_some_and(|v| v.trim().eq_ignore_ascii_case("no"))
}

/// Cuánto se atenúan las barras de las pantallas donde no se trabaja: fuerte, suave o nada
pub const ATENUAR: [(&str, f32); 3] = [("fuerte", 0.5), ("suave", 0.75), ("no", 1.0)];
static ATENUAR_I: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

pub fn atenuar() -> usize {
    use std::sync::atomic::Ordering;
    let v = ATENUAR_I.load(Ordering::Relaxed);
    if v > 0 { return (v - 1) as usize; }
    let i = crate::sys::config_value("barra_atenuar").and_then(|s| ATENUAR.iter().position(|a| a.0.eq_ignore_ascii_case(s.trim()))).unwrap_or(0);
    ATENUAR_I.store(1 + i as u8, Ordering::Relaxed);
    i
}

pub fn set_atenuar(i: usize) {
    let i = i.min(ATENUAR.len() - 1);
    ATENUAR_I.store(1 + i as u8, std::sync::atomic::Ordering::Relaxed);
    if i == 0 { crate::sys::remove_config_value("barra_atenuar") } else { crate::sys::set_config_value("barra_atenuar", ATENUAR[i].0) }
    crate::repaint_bars();
}

pub fn set_en_todas(on: bool) {
    if on { crate::sys::remove_config_value("barra_en_todas") } else { crate::sys::set_config_value("barra_en_todas", "no") }
    crate::otras_barras();
}

/// Pantalla del Dock (la elegida o, si sigue al ratón, a la que se llevó).
pub fn dock() -> Pantalla {
    let (v, _, i) = eleccion();
    if sigue() {
        if let Some(n) = SIGUE.lock().unwrap().clone() { if let Some(p) = v.iter().find(|p| p.nombre == n) { return p.clone(); } }
    }
    v.get(i).cloned().unwrap_or_else(reserva)
}

/// Pantalla a la que se llevó el Dock empujando el ratón contra su borde (solo en memoria).
static SIGUE: Mutex<Option<String>> = Mutex::new(None);
static SIGUE_ON: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// ¿El Dock sigue al ratón de pantalla en pantalla, como en macOS? («dock_sigue = 1»)
pub fn sigue() -> bool {
    use std::sync::atomic::Ordering;
    let v = SIGUE_ON.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = crate::sys::config_value("dock_sigue").is_some_and(|v| v.trim() == "1");
    SIGUE_ON.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}

pub fn set_sigue(on: bool) {
    SIGUE_ON.store(if on { 1 } else { 2 }, std::sync::atomic::Ordering::Relaxed);
    if on { crate::sys::set_config_value("dock_sigue", "1") } else { crate::sys::remove_config_value("dock_sigue"); *SIGUE.lock().unwrap() = None; }
    crate::dock::pantalla_cambiada();
}

/// Lleva el Dock a esa pantalla (empujando el ratón contra su borde).
pub fn llevar_dock(nombre: &str) {
    *SIGUE.lock().unwrap() = Some(nombre.to_string());
    crate::dock::pantalla_cambiada();
}

/// ¿Está el punto contra ese borde de la pantalla? `borde`: 0 izquierda, 1 abajo, 2 derecha.
pub fn al_borde(rc: RECT, x: i32, y: i32, borde: u8) -> bool {
    if x < rc.left || x >= rc.right || y < rc.top || y >= rc.bottom { return false; }
    match borde { 0 => x <= rc.left + 1, 2 => x >= rc.right - 2, _ => y >= rc.bottom - 2 }
}

/// Nombre corto para el selector: «Principal», «Pantalla 2»…
pub fn etiqueta(v: &[Pantalla], i: usize) -> String {
    if v.get(i).is_some_and(|p| p.principal) { crate::i18n::t("Principal").into() } else { crate::i18n::tf("Pantalla {}", &[&(i + 1).to_string()]) }
}

/// Lleva la barra a la pantalla `i` (Glassbar se reinicia para colocarlo todo de nuevo). El Dock que iba
/// con ella, la sigue; el que tenía su propia pantalla, se queda.
pub fn set_barra(i: usize) {
    let (v, ib, _) = eleccion();
    let Some(p) = v.get(i) else { return };
    if i == ib { return; }
    if p.principal { crate::sys::remove_config_value("pantalla_barra") } else { crate::sys::set_config_value("pantalla_barra", &p.nombre) }
    // El Dock fijado justo en la pantalla nueva de la barra vuelve a «con la barra»
    if crate::sys::config_value("pantalla_dock").is_some_and(|d| d.eq_ignore_ascii_case(&p.nombre)) { crate::sys::remove_config_value("pantalla_dock"); }
    invalidar();
    crate::card::close(crate::card::Why::BarMoved);
    crate::profiles::relaunch();
}

/// Lleva el Dock a la pantalla `i` (en la de la barra = «con la barra»).
pub fn set_dock(i: usize) {
    let (v, ib, id) = eleccion();
    let Some(p) = v.get(i) else { return };
    if i == id { return; }
    if i == ib { crate::sys::remove_config_value("pantalla_dock") } else { crate::sys::set_config_value("pantalla_dock", &p.nombre) }
    invalidar();
    crate::dock::pantalla_cambiada();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(nombre: &str, principal: bool, left: i32) -> Pantalla {
        let rc = RECT { left, top: 0, right: left + 1920, bottom: 1080 };
        Pantalla { nombre: nombre.into(), principal, rc, hm: 0 }
    }

    #[test]
    fn la_principal_primero_y_luego_de_izquierda_a_derecha() {
        let mut v = vec![p(r"\\.\DISPLAY3", false, 1920), p(r"\\.\DISPLAY2", false, -1920), p(r"\\.\DISPLAY1", true, 0)];
        ordenar(&mut v);
        let n: Vec<&str> = v.iter().map(|x| x.nombre.as_str()).collect();
        assert_eq!(n, [r"\\.\DISPLAY1", r"\\.\DISPLAY2", r"\\.\DISPLAY3"]);
    }

    #[test]
    fn borde_de_cada_pantalla() {
        let rc = RECT { left: 1920, top: 0, right: 3840, bottom: 1080 };
        assert!(al_borde(rc, 2500, 1079, 1) && al_borde(rc, 2500, 1078, 1) && !al_borde(rc, 2500, 1070, 1));
        assert!(al_borde(rc, 1920, 500, 0) && !al_borde(rc, 1919, 500, 0));
        assert!(al_borde(rc, 3839, 500, 2) && !al_borde(rc, 3000, 500, 2));
        // (en otra pantalla, no)
        assert!(!al_borde(rc, 100, 1079, 1));
    }

    #[test]
    fn eleccion_con_pantallas_que_van_y_vienen() {
        let v = vec![p(r"\\.\DISPLAY1", true, 0), p(r"\\.\DISPLAY2", false, 1920)];
        // Sin nada guardado: barra en la principal y Dock con ella
        assert_eq!(indice_barra(&v, None), 0);
        assert_eq!(indice_dock(&v, None, None), 0);
        // Barra en la 2: el Dock la sigue
        assert_eq!(indice_barra(&v, Some(r"\\.\display2")), 1);
        assert_eq!(indice_dock(&v, Some(r"\\.\DISPLAY2"), None), 1);
        // Dock fijado en la principal con la barra en la 2
        assert_eq!(indice_dock(&v, Some(r"\\.\DISPLAY2"), Some(r"\\.\DISPLAY1")), 0);
        // La 2 desconectada: los dos vuelven a la principal (sin perder lo guardado)
        let solo = vec![p(r"\\.\DISPLAY1", true, 0)];
        assert_eq!(indice_barra(&solo, Some(r"\\.\DISPLAY2")), 0);
        assert_eq!(indice_dock(&solo, Some(r"\\.\DISPLAY2"), Some(r"\\.\DISPLAY2")), 0);
    }
}

/// Render fuera de pantalla: una segunda pantalla imaginaria a la derecha (la barra, en la principal).
pub fn fingir_dos() {
    let mut v = enumerar();
    if v.len() < 2 {
        let r = v.first().map(|p| p.rc).unwrap_or(RECT { left: 0, top: 0, right: 1920, bottom: 1080 });
        v.push(Pantalla { nombre: r"\\.\DISPLAY9".into(), principal: false, rc: RECT { left: r.right, top: 0, right: r.right + 2560, bottom: 1440 }, hm: 0 });
    }
    *CACHE.lock().unwrap() = Some((v, 0, 0));
}
