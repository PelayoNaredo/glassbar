//! Brillo de los monitores externos por DDC/CI (el mismo canal que los botones del monitor). La pantalla del
//! portátil va por WMI (`ccenter::Wmi`); estos se mueven a la vez con el mismo control.
//! Las llamadas tardan decenas de milisegundos por monitor: solo desde el hilo de trabajo.

use windows::core::BOOL;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

/// Escala de brillo de un monitor: (actual, mínimo, máximo) a 0..1.
pub fn a_unidad(cur: u32, min: u32, max: u32) -> f32 { if max <= min { 0.0 } else { (cur.clamp(min, max) - min) as f32 / (max - min) as f32 } }
pub fn de_unidad(x: f32, min: u32, max: u32) -> u32 { min + ((max.saturating_sub(min)) as f32 * x.clamp(0.0, 1.0)).round() as u32 }

fn fisicos() -> Vec<PHYSICAL_MONITOR> {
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

fn soltar(v: &[PHYSICAL_MONITOR]) { if !v.is_empty() { unsafe { let _ = DestroyPhysicalMonitors(v); } } }

/// Brillo medio de los monitores que responden por DDC/CI. None si ninguno.
pub fn leer() -> Option<f32> {
    let v = fisicos();
    let mut xs = Vec::new();
    for p in &v {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0 { xs.push(a_unidad(cur, min, max)); }
    }
    soltar(&v);
    (!xs.is_empty()).then(|| xs.iter().sum::<f32>() / xs.len() as f32)
}

/// Pone el mismo brillo en todos los que respondan. true si alguno lo aceptó.
pub fn poner(x: f32) -> bool {
    let v = fisicos();
    let mut ok = false;
    for p in &v {
        let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
        if unsafe { GetMonitorBrightness(p.hPhysicalMonitor, &mut min, &mut cur, &mut max) } == 0 { continue; }
        ok |= unsafe { SetMonitorBrightness(p.hPhysicalMonitor, de_unidad(x, min, max)) } != 0;
    }
    soltar(&v);
    ok
}

#[cfg(test)]
mod tests {
    #[test]
    fn escalas() {
        assert_eq!(super::a_unidad(50, 0, 100), 0.5);
        assert_eq!(super::a_unidad(200, 0, 100), 1.0);
        assert_eq!(super::a_unidad(5, 5, 5), 0.0);
        assert_eq!(super::de_unidad(0.5, 10, 30), 20);
        assert_eq!(super::de_unidad(2.0, 0, 100), 100);
    }

    /// Real: solo lee (no cambia ningún brillo).
    #[test]
    #[ignore]
    fn leer_real() {
        let v = super::fisicos();
        eprintln!("monitores físicos: {}", v.len());
        super::soltar(&v);
        eprintln!("brillo por DDC/CI: {:?}", super::leer());
    }
}
