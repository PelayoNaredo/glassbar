//! Battery health (design capacity, real capacity and cycles, from the battery driver's WMI classes) and
//! an optional notice at 80 % while charging.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Salud { pub fabrica: u32, pub real: u32, pub ciclos: Option<u32> }

impl Salud {
    /// Remaining capacity relative to design, in %.
    pub fn pct(&self) -> u32 { if self.fabrica == 0 { 0 } else { (self.real as u64 * 100 / self.fabrica as u64).min(100) as u32 } }
}

static CACHE: Mutex<Option<(Instant, Option<Salud>)>> = Mutex::new(None);

/// Read at most every ten minutes (it changes over weeks).
pub fn salud() -> Option<Salud> {
    if crate::sys::demo() { return Some(Salud { fabrica: 70_000, real: 64_400, ciclos: Some(143) }); }
    let mut c = CACHE.lock().unwrap();
    if let Some((t, s)) = c.as_ref() { if t.elapsed() < Duration::from_secs(600) { return *s; } }
    let s = read();
    *c = Some((Instant::now(), s));
    s
}

fn read() -> Option<Salud> {
    let w = crate::ccenter::Wmi::new()?;
    let design = w.u32("SELECT DesignedCapacity FROM BatteryStaticData", "DesignedCapacity")?;
    let real = w.u32("SELECT FullChargedCapacity FROM BatteryFullChargedCapacity", "FullChargedCapacity")?;
    // Many laptops leave this at 0
    let cycles = w.u32("SELECT CycleCount FROM BatteryCycleCount", "CycleCount").filter(|c| *c > 0);
    (design > 0 && real > 0).then_some(Salud { fabrica: design, real, ciclos: cycles })
}

pub fn aviso_80() -> bool { crate::sys::config_value("aviso_80").as_deref() == Some("1") }
pub fn set_aviso_80(on: bool) { if on { crate::sys::set_config_value("aviso_80", "1"); } else { crate::sys::remove_config_value("aviso_80"); } }

/// Already notified this charge; rearmed when unplugged or below 75 %.
static NOTIFIED: AtomicBool = AtomicBool::new(false);

/// Called on every battery state change.
pub fn vigilar(pct: u8, cargando: bool) {
    if !cargando || pct < 75 { NOTIFIED.store(false, Ordering::Relaxed); return; }
    if pct >= 80 && aviso_80() && !NOTIFIED.swap(true, Ordering::Relaxed) {
        crate::live::nota("\u{E83E}", &crate::i18n::tf("Batería al {} %: ya puedes desenchufar", &[&pct]));
    }
}

#[cfg(test)]
mod tests {
    use super::Salud;

    #[test]
    fn health_percentage() {
        assert_eq!(Salud { fabrica: 70_000, real: 64_400, ciclos: None }.pct(), 92);
        assert_eq!(Salud { fabrica: 0, real: 1, ciclos: None }.pct(), 0);
        // Freshly calibrated batteries sometimes exceed design capacity
        assert_eq!(Salud { fabrica: 50_000, real: 51_000, ciclos: None }.pct(), 100);
    }

    /// Real system: reads this machine's battery (read-only).
    #[test]
    #[ignore]
    fn real_health() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        eprintln!("health: {:?}", super::read().map(|s| (s, s.pct())));
    }
}
