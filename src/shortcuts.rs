//! Configurable global hotkeys, stored in config.ini as `atajo_<id>`
//! ("Ctrl+Alt+Left"; "no" = none; missing key = factory default).

use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::{i18n, sys};

/// First `WM_HOTKEY` id (desktop faces use 0xB0).
pub const ID0: i32 = 0x4B00;

const ALT: u32 = 1;
const CTRL: u32 = 2;
const SHIFT: u32 = 4;
const WIN: u32 = 8;

/// What a hotkey does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Que { Buscar, Ajustes, Control, Mision, Launchpad, Orden(u32), Ventana(&'static str) }

/// (config.ini id, name, factory default, action). The first `PROPIOS` are Glassbar's; the rest place windows.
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
    ("v_abajo", "Mitad de down", "Ctrl+Alt+Down", Que::Ventana("bottom")),
    ("v_maximizar", "Maximizar", "Ctrl+Alt+Enter", Que::Ventana("max")),
    ("v_centrar", "Centrar", "", Que::Ventana("center")),
    ("v_tercio1", "Tercio izquierdo", "", Que::Ventana("l3")),
    ("v_tercio2", "Tercio central", "", Que::Ventana("c3")),
    ("v_tercio3", "Tercio derecho", "", Que::Ventana("r3")),
    ("v_dostercios1", "Dos tercios a la izquierda", "", Que::Ventana("l23")),
    ("v_dostercios2", "Dos tercios a la derecha", "", Que::Ventana("r23")),
];
pub const PROPIOS: usize = 11;

/// Named keys (as stored in config.ini).
const KEYS: &[(&str, u16)] = &[
    ("Space", VK_SPACE.0), ("Enter", VK_RETURN.0), ("Tab", VK_TAB.0), ("Left", VK_LEFT.0), ("Right", VK_RIGHT.0),
    ("Up", VK_UP.0), ("Down", VK_DOWN.0), ("Home", VK_HOME.0), ("End", VK_END.0), ("PageUp", VK_PRIOR.0),
    ("PageDown", VK_NEXT.0), ("Insert", VK_INSERT.0), ("Delete", VK_DELETE.0),
];

/// "Ctrl+Alt+Left" → (modifiers, key). Needs a key and a modifier (except F1–F24).
pub fn leer(s: &str) -> Option<(u32, u16)> {
    let (mut m, mut vk) = (0u32, None);
    for p in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match p.to_ascii_lowercase().as_str() {
            "alt" => m |= ALT, "ctrl" | "control" => m |= CTRL, "shift" | "mayus" => m |= SHIFT, "win" => m |= WIN,
            k => {
                if vk.is_some() { return None; }
                vk = Some(if let Some((_, v)) = KEYS.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)) { *v }
                    else if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() { k.as_bytes()[0].to_ascii_uppercase() as u16 }
                    else if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()).filter(|n| (1..=24).contains(n)) { VK_F1.0 + n - 1 }
                    else { return None });
            }
        }
    }
    let vk = vk?;
    let function_key = (VK_F1.0..=VK_F24.0).contains(&vk);
    (m != 0 || function_key).then_some((m, vk))
}

fn key_name(vk: u16) -> Option<String> {
    if let Some((n, _)) = KEYS.iter().find(|(_, v)| *v == vk) { return Some(n.to_string()); }
    if (VK_F1.0..=VK_F24.0).contains(&vk) { return Some(format!("F{}", vk - VK_F1.0 + 1)); }
    let c = vk as u8;
    (vk < 128 && c.is_ascii_alphanumeric()).then(|| (c as char).to_string())
}

/// (modifiers, key) → stored text.
pub fn escribir(m: u32, vk: u16) -> Option<String> {
    let mut v: Vec<String> = Vec::new();
    for (bit, n) in [(CTRL, "Ctrl"), (ALT, "Alt"), (SHIFT, "Shift"), (WIN, "Win")] { if m & bit != 0 { v.push(n.into()); } }
    v.push(key_name(vk)?);
    Some(v.join("+"))
}

/// Display form: arrow glyphs and key names in the UI language.
pub fn bonito(s: &str) -> String {
    s.split('+').map(|p| match p {
        "Left" => "←".to_string(), "Right" => "→".to_string(), "Up" => "↑".to_string(), "Down" => "↓".to_string(),
        "Space" => i18n::t("Espacio").to_string(), "Enter" => i18n::t("Intro").to_string(), "Shift" => i18n::t("Mayús").to_string(),
        "Delete" => i18n::t("Supr").to_string(), "Home" => i18n::t("Inicio").to_string(), "End" => i18n::t("Fin").to_string(),
        o => o.to_string(),
    }).collect::<Vec<_>>().join(" + ")
}

/// Current hotkey of action `i` (empty = none).
pub fn de(i: usize) -> String {
    let (id, _, default, _) = TODOS[i];
    match sys::config_value(&format!("atajo_{id}")) {
        Some(v) if v.eq_ignore_ascii_case("no") => String::new(),
        Some(v) if leer(&v).is_some() => v,
        _ => default.to_string(),
    }
}

/// Per action: `Some(true)` registered, `Some(false)` taken by another app, `None` no hotkey.
static STATUS: Mutex<Vec<Option<bool>>> = Mutex::new(Vec::new());
/// Action whose hotkey Settings is recording (−1 = none).
static RECORDING: AtomicI32 = AtomicI32::new(-1);

pub fn estado(i: usize) -> Option<bool> { STATUS.lock().unwrap().get(i).copied().flatten() }
pub fn grabando() -> Option<usize> { usize::try_from(RECORDING.load(Ordering::Relaxed)).ok() }

fn unregister_all() {
    let bar = crate::bar_hwnd();
    for i in 0..TODOS.len() { unsafe { let _ = UnregisterHotKey(Some(bar), ID0 + i as i32); } }
}

/// (Re)registers all hotkeys on the bar window. UI thread only.
pub fn registrar() {
    unregister_all();
    if sys::demo() { return; }
    let bar = crate::bar_hwnd();
    let v = (0..TODOS.len()).map(|i| {
        let (m, vk) = leer(&de(i))?;
        Some(unsafe { RegisterHotKey(Some(bar), ID0 + i as i32, HOT_KEY_MODIFIERS(m) | MOD_NOREPEAT, vk as u32).is_ok() })
    }).collect();
    *STATUS.lock().unwrap() = v;
}

/// Saves and applies the hotkey of `i` ("" removes it).
pub fn poner(i: usize, combo: &str) {
    let (id, _, default, _) = TODOS[i];
    // A combo can only do one thing: whoever had it loses it
    if !combo.is_empty() {
        for j in (0..TODOS.len()).filter(|j| *j != i) {
            if de(j).eq_ignore_ascii_case(combo) { sys::set_config_value(&format!("atajo_{}", TODOS[j].0), "no"); }
        }
    }
    let value = if combo.is_empty() { "no" } else { combo };
    // Saved even when equal to the default, so a future default change doesn't move it
    let _ = default;
    sys::set_config_value(&format!("atajo_{id}"), value);
    registrar();
}

/// Starts recording the hotkey of `i`. All hotkeys are off meanwhile so an existing one can be pressed.
pub fn grabar(i: usize) { unregister_all(); RECORDING.store(i as i32, Ordering::Relaxed); }

/// Stops recording without changes.
pub fn dejar() { if RECORDING.swap(-1, Ordering::Relaxed) >= 0 { registrar(); } }

/// Key pressed while recording. `true` if the key was consumed (finished or not).
pub fn tecla(vk: u16) -> bool {
    let Some(i) = grabando() else { return false };
    let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
    match VIRTUAL_KEY(vk) {
        VK_ESCAPE => { dejar(); return true; }
        VK_BACK => { RECORDING.store(-1, Ordering::Relaxed); poner(i, ""); return true; }
        VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LSHIFT | VK_RSHIFT => return true,
        _ => {}
    }
    let m = if down(VK_CONTROL) { CTRL } else { 0 } | if down(VK_MENU) { ALT } else { 0 } | if down(VK_SHIFT) { SHIFT } else { 0 }
        | if down(VK_LWIN) || down(VK_RWIN) { WIN } else { 0 };
    // No modifier, or an unnamed key: keep waiting
    let Some(combo) = escribir(m, vk).filter(|c| leer(c).is_some()) else { return true };
    RECORDING.store(-1, Ordering::Relaxed);
    poner(i, &combo);
    true
}

/// Can this window be placed? (not Glassbar's own, the desktop or the taskbar)
fn placeable(h: HWND) -> bool {
    unsafe {
        if h.0.is_null() || !IsWindowVisible(h).as_bool() { return false; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() { return false; }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        !matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
    }
}

pub fn pulsado(id: i32) {
    let Some(&(_, _, _, que)) = usize::try_from(id - ID0).ok().and_then(|i| TODOS.get(i)) else { return };
    match que {
        Que::Buscar => crate::search::toggle(),
        Que::Ajustes => crate::settings::open(),
        Que::Control => crate::ccenter::toggle(crate::bar_hwnd()),
        Que::Mision => crate::mission::alternar(),
        Que::Launchpad => crate::launchpad::alternar(),
        Que::Orden(c) => crate::bar_action(crate::bar_hwnd(), c),
        Que::Ventana(code) => { let h = unsafe { GetForegroundWindow() }; if placeable(h) { crate::search_extra::win_apply(code, h); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse_and_format() {
        assert_eq!(leer("Ctrl+Alt+Left"), Some((CTRL | ALT, VK_LEFT.0)));
        assert_eq!(leer("alt+space"), Some((ALT, VK_SPACE.0)));
        assert_eq!(leer("Win+Shift+k"), Some((WIN | SHIFT, 'K' as u16)));
        assert_eq!(leer("F9"), Some((0, VK_F9.0)));
        // No modifier, no key, or two keys: invalid
        assert_eq!(leer("K"), None);
        assert_eq!(leer("Ctrl+Alt"), None);
        assert_eq!(leer("Ctrl+A+B"), None);
        assert_eq!(escribir(CTRL | ALT, VK_LEFT.0).as_deref(), Some("Ctrl+Alt+Left"));
        assert_eq!(escribir(ALT, VK_SPACE.0).as_deref(), Some("Alt+Space"));
        assert_eq!(escribir(CTRL, VK_OEM_1.0), None);
    }

    #[test]
    fn default_shortcuts_are_valid_and_unique() {
        let mut seen = Vec::new();
        for (id, _, default, _) in TODOS {
            if default.is_empty() { continue; }
            let c = leer(default).unwrap_or_else(|| panic!("{id}: {default}"));
            assert!(!seen.contains(&c), "{id} repeats {default}");
            assert_eq!(escribir(c.0, c.1).as_deref(), Some(*default));
            seen.push(c);
        }
        assert!(matches!(TODOS[PROPIOS].3, Que::Ventana(_)) && !matches!(TODOS[PROPIOS - 1].3, Que::Ventana(_)));
    }
}
