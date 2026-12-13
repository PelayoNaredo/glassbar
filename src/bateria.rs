//! Salud de la batería (capacidad de fábrica, capacidad real y ciclos, de las clases de WMI del controlador de
//! batería) y aviso al llegar al 80 % cargando, para quien quiera desenchufar ahí y alargarle la vida.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Salud { pub fabrica: u32, pub real: u32, pub ciclos: Option<u32> }

impl Salud {
    /// Lo que le queda respecto a la de fábrica, en %.
    pub fn pct(&self) -> u32 { if self.fabrica == 0 { 0 } else { (self.real as u64 * 100 / self.fabrica as u64).min(100) as u32 } }
}

static CACHE: Mutex<Option<(Instant, Option<Salud>)>> = Mutex::new(None);

/// Leída como mucho cada diez minutos (cambia en semanas).
pub fn salud() -> Option<Salud> {
    if crate::sys::demo() { return Some(Salud { fabrica: 70_000, real: 64_400, ciclos: Some(143) }); }
    let mut c = CACHE.lock().unwrap();
    if let Some((t, s)) = c.as_ref() { if t.elapsed() < Duration::from_secs(600) { return *s; } }
    let s = leer();
    *c = Some((Instant::now(), s));
    s
}

fn leer() -> Option<Salud> {
    let w = crate::ccenter::Wmi::new()?;
    let fabrica = w.u32("SELECT DesignedCapacity FROM BatteryStaticData", "DesignedCapacity")?;
    let real = w.u32("SELECT FullChargedCapacity FROM BatteryFullChargedCapacity", "FullChargedCapacity")?;
    // Muchos portátiles no lo rellenan (0)
    let ciclos = w.u32("SELECT CycleCount FROM BatteryCycleCount", "CycleCount").filter(|c| *c > 0);
    (fabrica > 0 && real > 0).then_some(Salud { fabrica, real, ciclos })
}

pub fn aviso_80() -> bool { crate::sys::config_value("aviso_80").as_deref() == Some("1") }
pub fn set_aviso_80(on: bool) { if on { crate::sys::set_config_value("aviso_80", "1"); } else { crate::sys::remove_config_value("aviso_80"); } }

/// Ya se avisó en esta carga (se rearma al desenchufar o al bajar del 75 %).
static AVISADO: AtomicBool = AtomicBool::new(false);

/// Con cada cambio de estado de la batería.
pub fn vigilar(pct: u8, cargando: bool) {
    if !cargando || pct < 75 { AVISADO.store(false, Ordering::Relaxed); return; }
    if pct >= 80 && aviso_80() && !AVISADO.swap(true, Ordering::Relaxed) {
        crate::live::nota("\u{E83E}", &crate::i18n::tf("Batería al {} %: ya puedes desenchufar", &[&pct]));
    }
}

#[cfg(test)]
mod tests {
    use super::Salud;

    #[test]
    fn porcentaje_de_salud() {
        assert_eq!(Salud { fabrica: 70_000, real: 64_400, ciclos: None }.pct(), 92);
        assert_eq!(Salud { fabrica: 0, real: 1, ciclos: None }.pct(), 0);
        // Recién calibradas a veces pasan de la de fábrica
        assert_eq!(Salud { fabrica: 50_000, real: 51_000, ciclos: None }.pct(), 100);
    }

    /// Real: lee la batería de este equipo (solo lectura).
    #[test]
    #[ignore]
    fn salud_real() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        eprintln!("salud: {:?}", super::leer().map(|s| (s, s.pct())));
    }
}
