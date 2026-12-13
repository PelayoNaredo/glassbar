//! Atajos de teclado globales y configurables: el buscador, las herramientas y colocar la ventana
//! que está delante (mitades, tercios, maximizar…). Se guardan en config.ini como `atajo_<id>`
//! («Ctrl+Alt+Left»; «no» = sin atajo; sin la clave, el de fábrica).

use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::{i18n, sys};

/// Primer identificador de `WM_HOTKEY` (el de las caras del escritorio es 0xB0).
pub const ID0: i32 = 0x4B00;

const ALT: u32 = 1;
const CTRL: u32 = 2;
const SHIFT: u32 = 4;
const WIN: u32 = 8;

/// Qué hace un atajo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Que { Buscar, Ajustes, Control, Mision, Launchpad, Orden(u32), Ventana(&'static str) }

/// (id de config.ini, nombre, atajo de fábrica, qué hace). Los 10 primeros son de Glassbar; el resto, ventanas.
pub const TODOS: &[(&str, &str, &str, Que)] = &[
    ("buscador", "Buscador", "Alt+Space", Que::Buscar),
    ("ajustes", "Configuración", "", Que::Ajustes),
    ("control", "Centro de control", "", Que::Control),
    ("mision", "Mission Control", "Ctrl+Win+Up", Que::Mision),
    ("cafeina", "Cafeína", "", Que::Orden(crate::BAR_CAFFEINE)),
    ("pomodoro", "Pomodoro", "", Que::Orden(crate::BAR_POMODORO)),
    ("cuentagotas", "Cuentagotas de color", "", Que::Orden(crate::BAR_PICKER)),
    ("anotar", "Captura anotada", "", Que::Orden(crate::BAR_ANOTAR)),
    ("nota", "Nota rápida", "", Que::Orden(crate::BAR_NOTE)),
    ("presentacion", "Modo presentación", "", Que::Orden(crate::BAR_PRESENT)),
    ("launchpad", "Launchpad", "", Que::Launchpad),
    ("v_izquierda", "Mitad izquierda", "Ctrl+Alt+Left", Que::Ventana("left")),
    ("v_derecha", "Mitad derecha", "Ctrl+Alt+Right", Que::Ventana("right")),
    ("v_arriba", "Mitad de arriba", "Ctrl+Alt+Up", Que::Ventana("top")),
    ("v_abajo", "Mitad de abajo", "Ctrl+Alt+Down", Que::Ventana("bottom")),
    ("v_maximizar", "Maximizar", "Ctrl+Alt+Enter", Que::Ventana("max")),
    ("v_centrar", "Centrar", "", Que::Ventana("center")),
    ("v_tercio1", "Tercio izquierdo", "", Que::Ventana("l3")),
    ("v_tercio2", "Tercio central", "", Que::Ventana("c3")),
    ("v_tercio3", "Tercio derecho", "", Que::Ventana("r3")),
    ("v_dostercios1", "Dos tercios a la izquierda", "", Que::Ventana("l23")),
    ("v_dostercios2", "Dos tercios a la derecha", "", Que::Ventana("r23")),
];
/// Cuántos de `TODOS` son de Glassbar (los demás colocan ventanas).
pub const PROPIOS: usize = 10;

/// Teclas con nombre (el que se guarda en config.ini).
const TECLAS: &[(&str, u16)] = &[
    ("Space", VK_SPACE.0), ("Enter", VK_RETURN.0), ("Tab", VK_TAB.0), ("Left", VK_LEFT.0), ("Right", VK_RIGHT.0),
    ("Up", VK_UP.0), ("Down", VK_DOWN.0), ("Home", VK_HOME.0), ("End", VK_END.0), ("PageUp", VK_PRIOR.0),
    ("PageDown", VK_NEXT.0), ("Insert", VK_INSERT.0), ("Delete", VK_DELETE.0),
];

/// «Ctrl+Alt+Left» → (modificadores, tecla). Sin tecla o sin modificador (salvo F1–F24) no vale.
pub fn leer(s: &str) -> Option<(u32, u16)> {
    let (mut m, mut vk) = (0u32, None);
    for p in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match p.to_ascii_lowercase().as_str() {
            "alt" => m |= ALT, "ctrl" | "control" => m |= CTRL, "shift" | "mayus" => m |= SHIFT, "win" => m |= WIN,
            k => {
                if vk.is_some() { return None; }
                vk = Some(if let Some((_, v)) = TECLAS.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)) { *v }
                    else if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() { k.as_bytes()[0].to_ascii_uppercase() as u16 }
                    else if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) { VK_F1.0 + n - 1 }
                    else { return None });
            }
        }
    }
    let vk = vk?;
    let funcion = (VK_F1.0..=VK_F24.0).contains(&vk);
    (m != 0 || funcion).then_some((m, vk))
}

fn nombre_tecla(vk: u16) -> Option<String> {
    if let Some((n, _)) = TECLAS.iter().find(|(_, v)| *v == vk) { return Some(n.to_string()); }
    if (VK_F1.0..=VK_F24.0).contains(&vk) { return Some(format!("F{}", vk - VK_F1.0 + 1)); }
    let c = vk as u8;
    (vk < 128 && c.is_ascii_alphanumeric()).then(|| (c as char).to_string())
}

/// (modificadores, tecla) → lo que se guarda.
pub fn escribir(m: u32, vk: u16) -> Option<String> {
    let mut v: Vec<String> = Vec::new();
    for (bit, n) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] { if m & bit != 0 { v.push(n.into()); } }
    v.push(nombre_tecla(vk)?);
    Some(v.join("+"))
}

/// Lo que se enseña: flechas dibujadas y las teclas con nombre en el idioma de la interfaz.
pub fn bonito(s: &str) -> String {
    s.split('+').map(|p| match p {
        "Left" => "←".to_string(), "Right" => "→".to_string(), "Up" => "↑".to_string(), "Down" => "↓".to_string(),
        "Space" => i18n::t("Espacio").to_string(), "Enter" => i18n::t("Intro").to_string(), "Shift" => i18n::t("Mayús").to_string(),
        "Delete" => i18n::t("Supr").to_string(), "Home" => i18n::t("Inicio").to_string(), "End" => i18n::t("Fin").to_string(),
        o => o.to_string(),
    }).collect::<Vec<_>>().join(" + ")
}

/// Atajo vigente de la acción `i` (vacío = ninguno).
pub fn de(i: usize) -> String {
    let (id, _, fabrica, _) = TODOS[i];
    match sys::config_value(&format!("atajo_{id}")) {
        Some(v) if v.eq_ignore_ascii_case("no") => String::new(),
        Some(v) if leer(&v).is_some() => v,
        _ => fabrica.to_string(),
    }
}

/// Por acción: `Some(true)` registrado, `Some(false)` lo tiene otra app, `None` sin atajo.
static ESTADO: Mutex<Vec<Option<bool>>> = Mutex::new(Vec::new());
/// Acción cuyo atajo se está grabando en Configuración (−1 = ninguna).
static GRABANDO: AtomicI32 = AtomicI32::new(-1);

pub fn estado(i: usize) -> Option<bool> { ESTADO.lock().unwrap().get(i).copied().flatten() }
pub fn grabando() -> Option<usize> { usize::try_from(GRABANDO.load(Ordering::Relaxed)).ok() }

fn quitar_todos() {
    let bar = crate::bar_hwnd();
    for i in 0..TODOS.len() { unsafe { let _ = UnregisterHotKey(Some(bar), ID0 + i as i32); } }
}

/// (Re)registra todos los atajos en la ventana de la barra. Solo desde el hilo de la interfaz.
pub fn registrar() {
    quitar_todos();
    if sys::demo() { return; }
    let bar = crate::bar_hwnd();
    let v = (0..TODOS.len()).map(|i| {
        let (m, vk) = leer(&de(i))?;
        Some(unsafe { RegisterHotKey(Some(bar), ID0 + i as i32, HOT_KEY_MODIFIERS(m) | MOD_NOREPEAT, vk as u32).is_ok() })
    }).collect();
    *ESTADO.lock().unwrap() = v;
}

/// Guarda el atajo de `i` («» lo quita) y lo aplica.
pub fn poner(i: usize, combo: &str) {
    let (id, _, fabrica, _) = TODOS[i];
    // Quien ya lo tuviera se queda sin él: un atajo solo puede hacer una cosa
    if !combo.is_empty() {
        for j in (0..TODOS.len()).filter(|j| *j != i) {
            if de(j).eq_ignore_ascii_case(combo) { sys::set_config_value(&format!("atajo_{}", TODOS[j].0), "no"); }
        }
    }
    let valor = if combo.is_empty() { "no" } else { combo };
    // Igual que el de fábrica: se guarda igualmente, para que un cambio futuro de fábrica no lo mueva
    let _ = fabrica;
    sys::set_config_value(&format!("atajo_{id}"), valor);
    registrar();
}

/// Configuración empieza a grabar el atajo de `i`: mientras, ninguno está activo (así se puede
/// pulsar uno que ya exista).
pub fn grabar(i: usize) { quitar_todos(); GRABANDO.store(i as i32, Ordering::Relaxed); }

/// Deja de grabar sin cambiar nada.
pub fn dejar() { if GRABANDO.swap(-1, Ordering::Relaxed) >= 0 { registrar(); } }

/// Tecla pulsada mientras se graba. `true` si la tecla era para esto (se haya terminado o no).
pub fn tecla(vk: u16) -> bool {
    let Some(i) = grabando() else { return false };
    let abajo = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    match VIRTUAL_KEY(vk) {
        VK_ESCAPE => { dejar(); return true; }
        VK_BACK => { GRABANDO.store(-1, Ordering::Relaxed); poner(i, ""); return true; }
        VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LSHIFT | VK_RSHIFT => return true,
        _ => {}
    }
    let m = if abajo(VK_CONTROL) { CTRL } else { 0 } | if abajo(VK_MENU) { ALT } else { 0 } | if abajo(VK_SHIFT) { SHIFT } else { 0 }
        | if abajo(VK_LWIN) || abajo(VK_RWIN) { WIN } else { 0 };
    // Sin modificador (o con una tecla que no se sabe nombrar) se sigue esperando
    let Some(combo) = escribir(m, vk).filter(|c| leer(c).is_some()) else { return true };
    GRABANDO.store(-1, Ordering::Relaxed);
    poner(i, &combo);
    true
}

/// ¿Es una ventana que se puede colocar? (ni las de Glassbar ni el escritorio ni la barra de tareas)
fn colocable(h: HWND) -> bool {
    unsafe {
        if h.0.is_null() || !IsWindowVisible(h).as_bool() { return false; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() { return false; }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        let clase = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        !matches!(clase.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

/// `WM_HOTKEY` con uno de nuestros identificadores.
pub fn pulsado(id: i32) {
    let Some(&(_, _, _, que)) = usize::try_from(id - ID0).ok().and_then(|i| TODOS.get(i)) else { return };
    match que {
        Que::Buscar => crate::search::toggle(),
        Que::Ajustes => crate::settings::open(),
        Que::Control => crate::ccenter::toggle(crate::bar_hwnd()),
        Que::Mision => crate::mision::alternar(),
        Que::Launchpad => crate::launchpad::alternar(),
        Que::Orden(c) => crate::bar_action(crate::bar_hwnd(), c),
        Que::Ventana(code) => { let h = unsafe { GetForegroundWindow() }; if colocable(h) { crate::search_extra::win_apply(code, h); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_atajos_se_leen_y_se_escriben() {
        assert_eq!(leer("Ctrl+Alt+Left"), Some((CTRL | ALT, VK_LEFT.0)));
        assert_eq!(leer("alt+space"), Some((ALT, VK_SPACE.0)));
        assert_eq!(leer("Win+Shift+k"), Some((WIN | SHIFT, 'K' as u16)));
        assert_eq!(leer("F9"), Some((0, VK_F9.0)));
        // Sin modificador, sin tecla o con dos teclas no vale
        assert_eq!(leer("K"), None);
        assert_eq!(leer("Ctrl+Alt"), None);
        assert_eq!(leer("Ctrl+A+B"), None);
        assert_eq!(escribir(CTRL | ALT, VK_LEFT.0).as_deref(), Some("Ctrl+Alt+Left"));
        assert_eq!(escribir(ALT, VK_SPACE.0).as_deref(), Some("Alt+Space"));
        assert_eq!(escribir(CTRL, VK_OEM_1.0), None);
    }

    #[test]
    fn los_atajos_de_fabrica_valen_y_no_se_repiten() {
        let mut vistos = Vec::new();
        for (id, _, fabrica, _) in TODOS {
            if fabrica.is_empty() { continue; }
            let c = leer(fabrica).unwrap_or_else(|| panic!("{id}: {fabrica}"));
            assert!(!vistos.contains(&c), "{id} repite {fabrica}");
            assert_eq!(escribir(c.0, c.1).as_deref(), Some(*fabrica));
            vistos.push(c);
        }
        assert!(matches!(TODOS[PROPIOS].3, Que::Ventana(_)) && !matches!(TODOS[PROPIOS - 1].3, Que::Ventana(_)));
    }
}
