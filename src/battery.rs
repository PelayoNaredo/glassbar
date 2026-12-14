//! Battery health (design capacity, real capacity and cycles, from the battery driver's WMI classes) and
//! an optional notice at 80 % while charging.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Health { pub design_capacity: u32, pub full_capacity: u32, pub cycles: Option<u32> }

impl Health {
    /// Remaining capacity relative to design, in %.
    pub fn pct(&self) -> u32 { if self.design_capacity == 0 { 0 } else { (self.full_capacity as u64 * 100 / self.design_capacity as u64).min(100) as u32 } }
}

static CACHE: Mutex<Option<(Instant, Option<Health>)>> = Mutex::new(None);

/// Read at most every ten minutes (it changes over weeks).
pub fn health() -> Option<Health> {
    if crate::sys::demo() { return Some(Health { design_capacity: 70_000, full_capacity: 64_400, cycles: Some(143) }); }
    let mut c = CACHE.lock().unwrap();
    if let Some((t, s)) = c.as_ref() { if t.elapsed() < Duration::from_secs(600) { return *s; } }
    let s = read();
    *c = Some((Instant::now(), s));
    s
}

fn read() -> Option<Health> {
    let w = crate::ccenter::Wmi::new()?;
    let design = w.u32("SELECT DesignedCapacity FROM BatteryStaticData", "DesignedCapacity")?;
    let full_capacity = w.u32("SELECT FullChargedCapacity FROM BatteryFullChargedCapacity", "FullChargedCapacity")?;
    // Many laptops leave this at 0
    let cycles = w.u32("SELECT CycleCount FROM BatteryCycleCount", "CycleCount").filter(|c| *c > 0);
    (design > 0 && full_capacity > 0).then_some(Health { design_capacity: design, full_capacity, cycles: cycles })
}

pub fn alert_80() -> bool { crate::sys::config_value("aviso_80").as_deref() == Some("1") }
pub fn set_alert_80(on: bool) { if on { crate::sys::set_config_value("aviso_80", "1"); } else { crate::sys::remove_config_value("aviso_80"); } }

/// Already notified this charge; rearmed when unplugged or below 75 %.
static NOTIFIED: AtomicBool = AtomicBool::new(false);

/// Called on every battery state change.
pub fn watch(pct: u8, charging: bool) {
    if !charging || pct < 75 { NOTIFIED.store(false, Ordering::Relaxed); return; }
    if pct >= 80 && alert_80() && !NOTIFIED.swap(true, Ordering::Relaxed) {
        crate::live::note("\u{E83E}", &crate::i18n::tf("Batería al {} %: ya puedes desenchufar", &[&pct]));
    }
}

#[cfg(test)]
mod tests {
    use super::Health;

    #[test]
    fn health_percentage() {
        assert_eq!(Health { design_capacity: 70_000, full_capacity: 64_400, cycles: None }.pct(), 92);
        assert_eq!(Health { design_capacity: 0, full_capacity: 1, cycles: None }.pct(), 0);
        // Freshly calibrated batteries sometimes exceed design capacity
        assert_eq!(Health { design_capacity: 50_000, full_capacity: 51_000, cycles: None }.pct(), 100);
    }

    /// Real system: reads this machine's battery (read-only).
    #[test]
    #[ignore]
    fn real_health() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        eprintln!("health: {:?}", super::read().map(|s| (s, s.pct())));
    }
}
