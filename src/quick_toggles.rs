//! Bar quick settings: power mode, night light and VPN.
//!
//! - Power mode: the Windows 11 slider (overlays of the Balanced plan). `powrprof.dll` exports them
//!   undocumented, so they are loaded by hand; if missing (or the plan isn't Balanced) the item is hidden.
//! - Night light: a CloudStore blob Windows reacts to. Byte 18 = 0x15 on / 0x13 off, two extra bytes
//!   (0x10 0x00 at 22-23) when on, and the timestamp (10-14) bumped so Windows notices.
//! - VPN: Windows RAS entries. Connecting uses `rasdial` with saved credentials; otherwise Settings opens.
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR};
use windows::Win32::NetworkManagement::Rras::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::*;

use crate::sys;

/// Power modes in order: (name, overlay).
pub const MODES: [(&str, GUID); 3] = [
    ("Máxima eficiencia", GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a)),
    ("Equilibrado", GUID::zeroed()),
    ("Máximo rendimiento", GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238)),
];

#[derive(Clone, Default)]
pub struct State {
    /// Index into MODES (None if this machine lacks the slider).
    pub power_mode: Option<usize>,
    /// None if Windows has no saved state (night light never touched).
    pub night_light: Option<bool>,
    /// Configured VPNs: (name, connected).
    pub vpns: Vec<(String, bool)>,
}

static CACHE: Mutex<Option<(Instant, State)>> = Mutex::new(None);

/// Read at most once per second (the bar asks every frame).
pub fn state() -> State {
    let mut c = CACHE.lock().unwrap();
    if let Some((t, e)) = c.as_ref() { if t.elapsed() < Duration::from_secs(1) { return e.clone(); } }
    let e = if sys::demo() {
        State { power_mode: Some(1), night_light: Some(false), vpns: vec![("Oficina".into(), false)] }
    } else {
        State { power_mode: power_mode(), night_light: night_light(), vpns: vpns() }
    };
    *c = Some((Instant::now(), e.clone()));
    e
}

fn invalidate() { *CACHE.lock().unwrap() = None; crate::repaint_bars(); }

type GetOverlay = unsafe extern "system" fn(*mut GUID) -> u32;
type SetOverlay = unsafe extern "system" fn(GUID) -> u32;

fn powrprof(name: &[u8]) -> Option<unsafe extern "system" fn() -> isize> {
    unsafe {
        let m = LoadLibraryW(windows::core::w!("powrprof.dll")).ok()?;
        GetProcAddress(m, windows::core::PCSTR(name.as_ptr()))
    }
}

fn power_mode() -> Option<usize> {
    let f: GetOverlay = unsafe { std::mem::transmute(powrprof(b"PowerGetEffectiveOverlayScheme\0")?) };
    let mut g = GUID::zeroed();
    if unsafe { f(&mut g) } != 0 { return None; }
    MODES.iter().position(|(_, m)| *m == g)
}

pub fn set_power_mode(i: usize) {
    if sys::demo() { return; }
    if let Some(p) = powrprof(b"PowerSetActiveOverlayScheme\0") {
        let f: SetOverlay = unsafe { std::mem::transmute(p) };
        unsafe { f(MODES[i.min(2)].1); }
    }
    invalidate();
}

const NIGHT_LIGHT_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate";

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

fn read_night_light() -> Option<Vec<u8>> {
    let (k, v) = (wide(NIGHT_LIGHT_KEY), wide("Data"));
    let mut b = vec![0u8; 256];
    let mut n = b.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), PCWSTR(v.as_ptr()), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr() as _), Some(&mut n)) };
    if r.is_err() { return None; }
    b.truncate(n as usize);
    Some(b)
}

/// Is it on, according to the blob?
pub fn night_light_on(d: &[u8]) -> Option<bool> { (d.len() > 24).then(|| d[18] == 0x15) }

/// The blob switched on or off, with the timestamp bumped.
pub fn night_light_set(d: &[u8], on: bool) -> Option<Vec<u8>> {
    if night_light_on(d)? == on { return None; }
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

fn night_light() -> Option<bool> { night_light_on(&read_night_light()?) }

pub fn set_night_light(on: bool) {
    if sys::demo() { return; }
    let Some(n) = read_night_light().and_then(|d| night_light_set(&d, on)) else {
        // No saved state yet: let Windows turn it on the first time.
        sys::open("ms-settings:nightlight");
        return;
    };
    let k = wide(NIGHT_LIGHT_KEY);
    unsafe {
        let mut h = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(k.as_ptr()), None, KEY_SET_VALUE, &mut h).is_ok() {
            let _ = RegSetValueExW(h, windows::core::w!("Data"), None, REG_BINARY, Some(&n));
            let _ = RegCloseKey(h);
        }
    }
    invalidate();
}

fn entry_name(w: &[u16]) -> String { String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())]) }

fn vpns() -> Vec<(String, bool)> {
    unsafe {
        let mut n = 0u32;
        let mut e = vec![RASENTRYNAMEW { dwSize: size_of::<RASENTRYNAMEW>() as u32, ..Default::default() }; 16];
        let mut cb = (e.len() * size_of::<RASENTRYNAMEW>()) as u32;
        if RasEnumEntriesW(PCWSTR::null(), PCWSTR::null(), Some(e.as_mut_ptr()), &mut cb, &mut n) != 0 { return Vec::new(); }
        e.truncate(n as usize);
        let mut c = vec![RASCONNW { dwSize: size_of::<RASCONNW>() as u32, ..Default::default() }; 8];
        let (mut cb2, mut n2) = ((c.len() * size_of::<RASCONNW>()) as u32, 0u32);
        let live: Vec<String> = if RasEnumConnectionsW(Some(c.as_mut_ptr()), &mut cb2, &mut n2) == 0 {
            c[..n2 as usize].iter().map(|x| entry_name(&x.szEntryName)).collect()
        } else { Vec::new() };
        let mut out: Vec<(String, bool)> = e.iter().map(|x| { let s = entry_name(&x.szEntryName); let on = live.contains(&s); (s, on) }).collect();
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }
}

/// Connects or disconnects a VPN in the background (`rasdial` is slow).
pub fn toggle_vpn(name: String, connected: bool) {
    if sys::demo() { return; }
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let mut c = std::process::Command::new("rasdial");
        c.arg(&name);
        if connected { c.arg("/disconnect"); }
        let ok = c.creation_flags(0x0800_0000).status().is_ok_and(|s| s.success());
        // No saved credentials (or another problem): let Windows connect it.
        if !ok && !connected { sys::open("ms-settings:network-vpn"); }
        invalidate();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn night_light_roundtrip() {
        // Real-shaped "off" blob; timestamp at 10-14.
        let mut off = vec![0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x10, 0x20, 0x30, 0x40, 0x05, 0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00];
        off.extend([0xCA, 0x14, 0x0E, 0x15, 0x00, 0xCA, 0x1E, 0x0E, 0x07, 0x00, 0xCF, 0x28, 0xBC, 0x3E, 0xCA, 0x32, 0x00]);
        assert_eq!(off.len(), 40);
        assert_eq!(night_light_on(&off), Some(false));
        let on = night_light_set(&off, true).unwrap();
        assert_eq!(on.len(), off.len() + 2);
        assert_eq!(night_light_on(&on), Some(true));
        assert_eq!(&on[22..24], &[0x10, 0x00]);
        assert_eq!(on[10], 0x11);
        let back = night_light_set(&on, false).unwrap();
        assert_eq!(back.len(), off.len());
        assert_eq!(night_light_on(&back), Some(false));
        assert_eq!(&back[19..], &off[19..]);
        assert!(night_light_set(&off, false).is_none());
    }
}

#[cfg(test)]
mod real {
    /// Read-only: `cargo test -- --ignored real_read --nocapture`.
    #[test]
    #[ignore]
    fn real_read() {
        println!("energia={:?} luz={:?} vpns={:?}", super::power_mode(), super::night_light(), super::vpns());
    }
}
