//! Live theme editor: five glass settings (blur, tint, light edge, corners, shadow). The middle option
//! is the default look and is never saved; config.ini only holds changed `cristal_*` keys.

use std::sync::Mutex;

use crate::sys;

/// Blur behind panels and menus: (name, Windows accent state, sigma of the faked blur in captures).
/// Accent state 2 = no blur (tint only), 3 = soft blur, 4 = acrylic.
pub const DESENFOQUE: [(&str, u32, f32); 3] = [("Nada", 2, 0.0), ("Suave", 3, 16.0), ("Intenso", 4, 30.0)];
/// Glass tint opacity multiplier (panels and Dock).
pub const TINTE: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.6)];
/// Light edge: (name, edge brightness, Dock refraction).
pub const BORDE: [(&str, f32, f32); 3] = [("Nada", 0.0, 0.0), ("Normal", 1.0, 1.0), ("Intenso", 1.9, 1.5)];
/// Corner radius of the Dock and island card (panels only have the two Windows radii).
pub const RADIO: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.35)];
/// Shadow under the Dock and island card.
pub const SOMBRA: [(&str, f32); 4] = [("Nada", 0.0), ("Suave", 0.5), ("Normal", 1.0), ("Marcada", 1.8)];

/// (config.ini key, option count, default index), in the order of `Cristal::v`.
pub const CLAVES: [(&str, usize, usize); 5] = [
    ("cristal_desenfoque", DESENFOQUE.len(), 1),
    ("cristal_tinte", TINTE.len(), 1),
    ("cristal_borde", BORDE.len(), 1),
    ("cristal_radio", RADIO.len(), 1),
    ("cristal_sombra", SOMBRA.len(), 2),
];

/// Chosen option index for each setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cristal { pub v: [usize; 5] }

impl Default for Cristal {
    fn default() -> Self { Cristal { v: CLAVES.map(|c| c.2) } }
}

impl Cristal {
    /// Reads all five through `get`; missing or invalid values fall back to the default.
    pub fn leer(get: impl Fn(&str) -> Option<String>) -> Cristal {
        let mut c = Cristal::default();
        for (i, (k, n, _)) in CLAVES.iter().enumerate() {
            if let Some(v) = get(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| v < n) { c.v[i] = v; }
        }
        c
    }
    pub fn es_de_serie(&self) -> bool { *self == Cristal::default() }
    pub fn desenfoque(&self) -> (u32, f32) { let d = DESENFOQUE[self.v[0]]; (d.1, d.2) }
    pub fn tinte(&self) -> f32 { TINTE[self.v[1]].1 }
    pub fn borde(&self) -> f32 { BORDE[self.v[2]].1 }
    pub fn lente(&self) -> f32 { BORDE[self.v[2]].2 }
    pub fn radio(&self) -> f32 { RADIO[self.v[3]].1 }
    pub fn sombra(&self) -> f32 { SOMBRA[self.v[4]].1 }
    /// Panel corners: small Windows corners (4 DIP) with "Menos", otherwise the normal ones (8).
    pub fn radio_panel(&self) -> f32 { if self.radio() < 1.0 { 4.0 } else { 8.0 } }
}

/// Is `v` an allowed value for key `k`? Imported themes may only carry these.
pub fn valido(k: &str, v: &str) -> bool {
    CLAVES.iter().find(|c| c.0 == k).is_some_and(|c| v.trim().parse::<usize>().is_ok_and(|n| n < c.1))
}

static CURRENT: Mutex<Option<Cristal>> = Mutex::new(None);

/// Read from config.ini on first use and after each change.
pub fn actual() -> Cristal { *CURRENT.lock().unwrap().get_or_insert_with(|| Cristal::leer(sys::config_value)) }

/// Drops the cached value (after config.ini changed another way, e.g. a theme import).
pub fn recargar() { *CURRENT.lock().unwrap() = None; }

/// Sets setting `i` (from `CLAVES`) and applies it. The default value is removed from config.ini.
pub fn poner(i: usize, v: usize) {
    let Some(&(k, n, def)) = CLAVES.get(i) else { return };
    if v >= n { return; }
    if v == def { sys::remove_config_value(k) } else { sys::set_config_value(k, &v.to_string()) }
    recargar();
    aplicar();
}

pub fn restablecer() {
    for (k, _, _) in CLAVES { sys::remove_config_value(k); }
    recargar();
    aplicar();
}

/// Repaints bars, Dock and panels; panels also get blur and Windows corners reapplied.
pub fn aplicar() {
    crate::repaint_bars();
    crate::dock::repintar();
    crate::popup::reaplicar_cristal();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn from_pairs(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn default_is_the_original_look() {
        let c = Cristal::default();
        assert_eq!((c.tinte(), c.borde(), c.lente(), c.radio(), c.sombra()), (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(c.desenfoque(), (3, 16.0));
        assert_eq!(c.radio_panel(), 8.0);
        assert!(c.es_de_serie());
        assert_eq!(Cristal::leer(|_| None), c);
    }

    #[test]
    fn reads_saved_and_rejects_invalid() {
        let c = Cristal::leer(from_pairs(&[("cristal_desenfoque", "2"), ("cristal_tinte", " 0 "), ("cristal_sombra", "3"), ("cristal_radio", "0")]));
        assert_eq!(c.v, [2, 0, 1, 0, 3]);
        assert_eq!(c.desenfoque().0, 4);
        assert_eq!(c.radio_panel(), 4.0);
        assert!(!c.es_de_serie());
        // Out of range, negative or text: default, others untouched
        let c = Cristal::leer(from_pairs(&[("cristal_tinte", "7"), ("cristal_borde", "-1"), ("cristal_radio", "mucho"), ("cristal_sombra", "0")]));
        assert_eq!(c.v, [1, 1, 1, 1, 0]);
    }

    #[test]
    fn allowed_values() {
        assert!(valido("cristal_sombra", "3"));
        assert!(!valido("cristal_tinte", "3"));
        assert!(!valido("cristal_tinte", "x"));
        assert!(!valido("acento", "1"));
        for (k, n, d) in CLAVES { assert!(d < n && valido(k, &d.to_string()), "{k}"); }
        assert!(CLAVES.iter().all(|c| c.0.starts_with("cristal_")));
    }
}
