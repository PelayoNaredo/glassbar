//! Live theme editor: five glass settings (blur, tint, light edge, corners, shadow). The middle option
//! is the default look and is never saved; config.ini only holds changed `cristal_*` keys.

use std::sync::Mutex;

use crate::sys;

/// Blur behind panels and menus: (name, Windows accent state, sigma of the faked blur in captures).
/// Accent state 2 = no blur (tint only), 3 = soft blur, 4 = acrylic.
pub const BLUR: [(&str, u32, f32); 3] = [("Nada", 2, 0.0), ("Suave", 3, 16.0), ("Intenso", 4, 30.0)];
/// Glass tint opacity multiplier (panels and Dock).
pub const TINT: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.6)];
/// Light edge: (name, edge brightness, Dock refraction).
pub const BORDER: [(&str, f32, f32); 3] = [("Nada", 0.0, 0.0), ("Normal", 1.0, 1.0), ("Intenso", 1.9, 1.5)];
/// Corner radius of the Dock and island card (panels only have the two Windows radii).
pub const RADIUS: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.35)];
/// Shadow under the Dock and island card.
pub const SHADOW: [(&str, f32); 4] = [("Nada", 0.0), ("Suave", 0.5), ("Normal", 1.0), ("Marcada", 1.8)];

/// (config.ini key, option count, default index), in the order of `GlassTheme::v`.
pub const KEYS: [(&str, usize, usize); 5] = [
    ("cristal_desenfoque", BLUR.len(), 1),
    ("cristal_tinte", TINT.len(), 1),
    ("cristal_borde", BORDER.len(), 1),
    ("cristal_radio", RADIUS.len(), 1),
    ("cristal_sombra", SHADOW.len(), 2),
];

/// Chosen option index for each setting.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GlassTheme { pub v: [usize; 5] }

impl Default for GlassTheme {
    fn default() -> Self { GlassTheme { v: KEYS.map(|c| c.2) } }
}

impl GlassTheme {
    /// Reads all five through `get`; missing or invalid values fall back to the default.
    pub fn parse(get: impl Fn(&str) -> Option<String>) -> GlassTheme {
        let mut c = GlassTheme::default();
        for (i, (k, n, _)) in KEYS.iter().enumerate() {
            if let Some(v) = get(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| v < n) { c.v[i] = v; }
        }
        c
    }
    pub fn is_default(&self) -> bool { *self == GlassTheme::default() }
    pub fn blur(&self) -> (u32, f32) { let d = BLUR[self.v[0]]; (d.1, d.2) }
    pub fn tint(&self) -> f32 { TINT[self.v[1]].1 }
    pub fn border(&self) -> f32 { BORDER[self.v[2]].1 }
    pub fn lens(&self) -> f32 { BORDER[self.v[2]].2 }
    pub fn radius(&self) -> f32 { RADIUS[self.v[3]].1 }
    pub fn shadow(&self) -> f32 { SHADOW[self.v[4]].1 }
    /// Panel corners: small Windows corners (4 DIP) with "Menos", otherwise the normal ones (8).
    pub fn panel_radius(&self) -> f32 { if self.radius() < 1.0 { 4.0 } else { 8.0 } }
}

/// Is `v` an allowed value for key `k`? Imported themes may only carry these.
pub fn valid(k: &str, v: &str) -> bool {
    KEYS.iter().find(|c| c.0 == k).is_some_and(|c| v.trim().parse::<usize>().is_ok_and(|n| n < c.1))
}

static CURRENT: Mutex<Option<GlassTheme>> = Mutex::new(None);

/// Read from config.ini on first use and after each change.
pub fn current() -> GlassTheme { *CURRENT.lock().unwrap().get_or_insert_with(|| GlassTheme::parse(sys::config_value)) }

/// Drops the cached value (after config.ini changed another way, e.g. a theme import).
pub fn reload() { *CURRENT.lock().unwrap() = None; }

/// Sets setting `i` (from `KEYS`) and applies it. The default value is removed from config.ini.
pub fn set(i: usize, v: usize) {
    let Some(&(k, n, def)) = KEYS.get(i) else { return };
    if v >= n { return; }
    if v == def { sys::remove_config_value(k) } else { sys::set_config_value(k, &v.to_string()) }
    reload();
    apply();
}

pub fn reset() {
    for (k, _, _) in KEYS { sys::remove_config_value(k); }
    reload();
    apply();
}

/// Repaints bars, Dock and panels; panels also get blur and Windows corners reapplied.
pub fn apply() {
    crate::repaint_bars();
    crate::dock::repaint();
    crate::popup::reapply_glass();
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
        let c = GlassTheme::default();
        assert_eq!((c.tint(), c.border(), c.lens(), c.radius(), c.shadow()), (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(c.blur(), (3, 16.0));
        assert_eq!(c.panel_radius(), 8.0);
        assert!(c.is_default());
        assert_eq!(GlassTheme::parse(|_| None), c);
    }

    #[test]
    fn reads_saved_and_rejects_invalid() {
        let c = GlassTheme::parse(from_pairs(&[("cristal_desenfoque", "2"), ("cristal_tinte", " 0 "), ("cristal_sombra", "3"), ("cristal_radio", "0")]));
        assert_eq!(c.v, [2, 0, 1, 0, 3]);
        assert_eq!(c.blur().0, 4);
        assert_eq!(c.panel_radius(), 4.0);
        assert!(!c.is_default());
        // Out of range, negative or text: default, others untouched
        let c = GlassTheme::parse(from_pairs(&[("cristal_tinte", "7"), ("cristal_borde", "-1"), ("cristal_radio", "mucho"), ("cristal_sombra", "0")]));
        assert_eq!(c.v, [1, 1, 1, 1, 0]);
    }

    #[test]
    fn allowed_values() {
        assert!(valid("cristal_sombra", "3"));
        assert!(!valid("cristal_tinte", "3"));
        assert!(!valid("cristal_tinte", "x"));
        assert!(!valid("acento", "1"));
        for (k, n, d) in KEYS { assert!(d < n && valid(k, &d.to_string()), "{k}"); }
        assert!(KEYS.iter().all(|c| c.0.starts_with("cristal_")));
    }
}
