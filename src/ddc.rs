//! External monitor brightness over DDC/CI; the laptop panel goes through WMI (`ccenter::Wmi`).
//! Each call takes tens of ms per monitor: only call from the worker thread.

use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// Maps a monitor's (current, min, max) brightness to 0..1.
pub fn a_unidad(cur: u32, min: u32, max: u32) -> f32 { if max <= min { 0.0 } else { (cur.clamp(min, max) - min) as f32 / (max - min) as f32 } }
pub fn de_unidad(x: f32, min: u32, max: u32) -> u32 { min + ((max.saturating_sub(min)) as f32 * x.clamp(0.0, 1.0)).round() as u32 }

fn physical_monitors() -> Vec<PHYSICAL_MONITOR> {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
        unsafe { (*(lp.0 as *mut Vec<HMONITOR>)).push(m); }
        true.into()
    }
    let mut ms: Vec<HMONITOR> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut ms as *mut _ as isize)); }
    let mut out = Vec::new();
    for m in ms {
        let mut n = 0u32;
        if unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(m, &mut n) }.is_err() || n == 0 { continue; }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        if unsafe { GetPhysicalMonitorsFromHMONITOR(m, &mut v) }.is_ok() { out.extend(v); }
    }
    out
}

fn release(v: &[PHYSICAL_MONITOR]) { if !v.is_empty() { unsafe { let _ = DestroyPhysicalMonitors(v); } } }

/// Average brightness of the monitors that answer DDC/CI; None if none do.
pub fn leer() -> Option<f32> {
    let v = physical_monitors();
    let mut xs = Vec::new();
    for p in &v {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 { xs.push(a_unidad(cur, min, max)); }
    }
    release(&v);
    (!xs.is_empty()).then(|| xs.iter().sum::<f32>() / xs.len() as f32)
}

/// Sets the same brightness on every monitor that answers. true if any accepted it.
pub fn poner(x: f32) -> bool {
    let v = physical_monitors();
    let mut ok = false;
    for p in &v {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) } == 0 { continue; }
        ok |= unsafe { SetMonitorBrightness(p.hPhysicalMonitor, de_unidad(x, min, max)) } != 0;
    }
    release(&v);
    ok
}

#[cfg(test)]
mod tests {
    #[test]
    fn scales() {
        assert_eq!(super::a_unidad(50, 0, 100), 0.5);
        assert_eq!(super::a_unidad(200, 0, 100), 1.0);
        assert_eq!(super::a_unidad(5, 5, 5), 0.0);
        assert_eq!(super::de_unidad(0.5, 10, 30), 20);
        assert_eq!(super::de_unidad(2.0, 0, 100), 100);
    }

    /// Real hardware: read-only, changes no brightness.
    #[test]
    #[ignore]
    fn read_real() {
        let v = super::physical_monitors();
        eprintln!("monitores físicos: {}", v.len());
        super::release(&v);
        eprintln!("brillo por DDC/CI: {:?}", super::leer());
    }
}
