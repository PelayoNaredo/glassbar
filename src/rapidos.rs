//! Ajustes rápidos de la barra: modo de energía, luz nocturna y VPN.
//!
//! - Modo de energía: el «control deslizante» de Windows 11 (eficiencia, equilibrado, rendimiento), que son
//!   superposiciones del plan Equilibrado. `powrprof.dll` las exporta sin documentar: se cargan a mano y, si no
//!   están (o el plan no es Equilibrado), el elemento no sale.
//! - Luz nocturna: Windows guarda su estado en un blob de CloudStore y reacciona al escribirlo. El formato es el
//!   que usan las herramientas conocidas: byte 18 = 0x15 encendida / 0x13 apagada, con dos bytes de más
//!   (0x10 0x00 en 22-23) al encenderla, y la marca de tiempo (10-14) adelantada para que Windows lo note.
//! - VPN: las conexiones de Windows (RAS). Conectar usa `rasdial` con las credenciales guardadas; si pide
//!   algo, se abre la página de VPN de Configuración.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR};
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::*;

use crate::sys;

/// Modos de energía en orden: (nombre, superposición).
pub const MODOS: [(&str, GUID); 3] = [
    ("Máxima eficiencia", GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a)),
    ("Equilibrado", GUID::zeroed()),
    ("Máximo rendimiento", GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238)),
];

#[derive(Clone, Default)]
pub struct Estado {
    /// Índice en MODOS (None si este equipo no tiene el control).
    pub energia: Option<usize>,
    /// None si Windows no guarda el estado (nunca se ha tocado la luz nocturna).
    pub luz: Option<bool>,
    /// VPN configuradas: (nombre, ¿conectada?).
    pub vpns: Vec<(String, bool)>,
}

static CACHE: Mutex<Option<(Instant, Estado)>> = Mutex::new(None);

/// Estado actual, leído como mucho una vez por segundo (la barra lo pide en cada fotograma).
pub fn estado() -> Estado {
    let mut c = CACHE.lock().unwrap();
    if let Some((t, e)) = c.as_ref() { if t.elapsed() < Duration::from_secs(1) { return e.clone(); } }
    let e = if sys::demo() {
        Estado { energia: Some(1), luz: Some(false), vpns: vec![("Oficina".into(), false)] }
    } else {
        Estado { energia: energia(), luz: luz_nocturna(), vpns: vpns() }
    };
    *c = Some((Instant::now(), e.clone()));
    e
}

fn olvidar() { *CACHE.lock().unwrap() = None; crate::repaint_bars(); }

// ---------------------------------------------------------------- modo de energía
type GetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type SetOverlay = unsafe extern "system" fn(GUID) -> u32;

fn powrprof(nombre: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let m = LoadLibraryW(windows::core::w!("powrprof.dll")).ok()?;
        GetProcAddress(m, windows::core::PCSTR(nombre.as_ptr()))
    }
}

fn energia() -> Option<usize> {
    let f: GetOverlay = unsafe { std::mem::transmute(powrprof(b"PowerGetEffectiveOverlayScheme\0")?) };
    let mut g = GUID::zeroed();
    if unsafe { f(&mut g) } != 0 { return None; }
    MODOS.iter().position(|(_, m)| *m == g)
}

pub fn set_energia(i: usize) {
    if sys::demo() { return; }
    if let Some(p) = powrprof(b"PowerSetActiveOverlayScheme\0") {
        let f: SetOverlay = unsafe { std::mem::transmute(p) };
        unsafe { f(MODOS[i.min(2)].1); }
    }
    olvidar();
}

// ---------------------------------------------------------------- luz nocturna
const LUZ: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

fn leer_luz() -> Option<Vec<u8>> {
    let (k, v) = (wide(LUZ), wide("Data"));
    let mut b = vec![0u8; 256];
    let mut n = b.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    if r.is_err() { return None; }
    b.truncate(n as usize);
    Some(b)
}

/// ¿Encendida? (según el blob).
pub fn luz_en(d: &[u8]) -> Option<bool> { (d.len() > 24).then(|| d[18] == 0x15) }

/// El blob con la luz encendida o apagada (y la marca de tiempo adelantada).
pub fn luz_cambiada(d: &[u8], on: bool) -> Option<Vec<u8>> {
    if luz_en(d)? == on { return None; }
    let mut n = if on {
        let mut n = d[..22].to_vec();
        n.extend([0x10, 0x00]);
        n.extend(&d[22..]);
        n[18] = 0x15;
        n
    } else {
        let mut n = d[..22].to_vec();
        n.extend(&d[24..]);
        n[18] = 0x13;
        n
    };
    for i in 10..15 { if n[i] != 0xff { n[i] += 1; break; } }
    Some(n)
}

fn luz_nocturna() -> Option<bool> { luz_en(&leer_luz()?) }

pub fn set_luz(on: bool) {
    if sys::demo() { return; }
    let Some(n) = leer_luz().and_then(|d| luz_cambiada(&d, on)) else {
        // Sin estado guardado: que la encienda Windows la primera vez
        sys::open("ms-settings:nightlight");
        return;
    };
    let k = wide(LUZ);
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_SET_VALUE, &mut h).is_ok() {
            let _ = RegSetValueExW(h, windows::core::w!("Data"), None, REG_BINARY, Some(&n));
            let _ = RegCloseKey(h);
        }
    }
    olvidar();
}

// ---------------------------------------------------------------- VPN
fn nombre(w: &[u16]) -> String { String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())]) }

fn vpns() -> Vec<(String, bool)> {
    unsafe {
        // Configuradas
        let mut n = 0u32;
        let mut e = vec![RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() }; 16];
        let mut cb = (e.len() * size_of::<RASENTRYNAMEW>()) as u32;
        if RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(e.as_mut_ptr()), &mut cb, &mut n) != 0 { return Vec::new(); }
        e.truncate(n as usize);
        // Conectadas
        let mut c = vec![RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() }; 8];
        let (mut cb2, mut n2) = ((c.len() * size_of::<RASCONNW>()) as u32, 0u32);
        let vivas: Vec<String> = if RasEnumConnectionsW(Some(c.as_mut_ptr()), &mut cb2, &mut n2) == 0 {
            c[..n2 as usize].iter().map(|x| nombre(&x.szEntryName)).collect()
        } else { Vec::new() };
        let mut out: Vec<(String, bool)> = e.iter().map(|x| { let s = nombre(&x.szEntryName); let on = vivas.contains(&s); (s, on) }).collect();
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }
}

/// Conecta o desconecta una VPN (en segundo plano: `rasdial` tarda).
pub fn alternar_vpn(nombre: String, conectada: bool) {
    if sys::demo() { return; }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("rasdial");
        c.arg(&nombre);
        if conectada { c.arg("/disconnect"); }
        let ok = c.creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
        // Sin credenciales guardadas (o con otra pega): que la conecte Windows
        if !ok && !conectada { sys::open("ms-settings:network-vpn"); }
        olvidar();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luz_ida_y_vuelta() {
        // Blob apagado de 41 bytes (forma real; marca de tiempo en 10-14)
        let mut off = vec![0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x10, 0x20, 0x30, 0x40, 0x05, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00];
        off.extend([0xCA, 0x14, 0x0E, 0x15, 0x00, 0xCA, 0x1E, 0x0E, 0x07, 0x00, 0xCF, 0x28, 0xBC, 0x3E, 0xCA, 0x32, 0x00]);
        assert_eq!(off.len(), 40);
        assert_eq!(luz_en(&off), Some(false));
        let on = luz_cambiada(&off, true).unwrap();
        assert_eq!(on.len(), off.len() + 2);
        assert_eq!(luz_en(&on), Some(true));
        assert_eq!(&on[22..24], &[0x10, 0x00]);
        assert_eq!(on[10], 0x11);
        let back = luz_cambiada(&on, false).unwrap();
        assert_eq!(back.len(), off.len());
        assert_eq!(luz_en(&back), Some(false));
        assert_eq!(&back[19..], &off[19..]);
        assert!(luz_cambiada(&off, false).is_none());
    }
}

#[cfg(test)]
mod real {
    /// Solo lee (no cambia nada): `cargo test -- --ignored lectura_real --nocapture`.
    #[test]
    #[ignore]
    fn lectura_real() {
        println!("energia={:?} luz={:?} vpns={:?}", super::energia(), super::luz_nocturna(), super::vpns());
    }
}
