//! Editor de tema en vivo: cinco ajustes del cristal (desenfoque, tinte, borde de luz, esquinas y sombra)
//! que cambian al momento la barra, la isla, el Dock y los paneles. Cada uno es un selector de pocas
//! opciones; la de en medio («Normal», la que hay de serie) da exactamente el aspecto de siempre y no se
//! guarda: en config.ini solo aparece lo que el usuario cambia (`cristal_*`, sección «Aspecto»).
//!
//! Los factores se leen en cada fotograma (una cerradura sin espera): cambiar un ajuste solo tiene que
//! pedir que se repinte lo que está abierto (`aplicar`).

use std::sync::Mutex;

use crate::sys;

/// Desenfoque detrás de los paneles y menús: (nombre, estado del acento de Windows, desviación típica
/// del desenfoque fingido de las capturas). 2 = sin desenfoque (solo el velo), 3 = el suave de siempre,
/// 4 = el acrílico, que emborrona más.
pub const DESENFOQUE: [(&str, u32, f32); 3] = [("Nada", 2, 0.0), ("Suave", 3, 16.0), ("Intenso", 4, 30.0)];
/// Cuánto velo lleva el cristal (paneles y Dock): multiplica su opacidad.
pub const TINTE: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.6)];
/// Borde de luz: brillo del canto (paneles, Dock, isla) y refracción del Dock.
pub const BORDE: [(&str, f32, f32); 3] = [("Nada", 0.0, 0.0), ("Normal", 1.0, 1.0), ("Intenso", 1.9, 1.5)];
/// Radio de las esquinas del Dock y de la tarjeta de la isla (los paneles solo tienen las dos de Windows).
pub const RADIO: [(&str, f32); 3] = [("Menos", 0.5), ("Normal", 1.0), ("Más", 1.35)];
/// Sombra bajo el Dock y la tarjeta de la isla.
pub const SOMBRA: [(&str, f32); 4] = [("Nada", 0.0), ("Suave", 0.5), ("Normal", 1.0), ("Marcada", 1.8)];

/// (clave de config.ini, cuántas opciones, la de serie), en el orden de los campos de `Cristal`.
pub const CLAVES: [(&str, usize, usize); 5] = [
    ("cristal_desenfoque", DESENFOQUE.len(), 1),
    ("cristal_tinte", TINTE.len(), 1),
    ("cristal_borde", BORDE.len(), 1),
    ("cristal_radio", RADIO.len(), 1),
    ("cristal_sombra", SOMBRA.len(), 2),
];

/// Lo elegido en cada ajuste (índice de su tabla).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Cristal { pub v: [usize; 5] }

impl Default for Cristal {
    fn default() -> Self { Cristal { v: CLAVES.map(|c| c.2) } }
}

impl Cristal {
    /// Lee los cinco con `get` (una clave → su valor). Falta o no vale: el de serie.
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
    /// Esquinas de los paneles: las pequeñas de Windows (4 DIP) con «Menos»; si no, las normales (8).
    pub fn radio_panel(&self) -> f32 { if self.radio() < 1.0 { 4.0 } else { 8.0 } }
}

/// ¿`v` es un valor admitido para la clave `k`? (los temas importados solo pueden traer estos)
pub fn valido(k: &str, v: &str) -> bool {
    CLAVES.iter().find(|c| c.0 == k).is_some_and(|c| v.trim().parse::<usize>().is_ok_and(|n| n < c.1))
}

static ACTUAL: Mutex<Option<Cristal>> = Mutex::new(None);

/// Lo de ahora (se lee de config.ini la primera vez y tras cada cambio).
pub fn actual() -> Cristal { *ACTUAL.lock().unwrap().get_or_insert_with(|| Cristal::leer(sys::config_value)) }

/// Olvida lo leído (tras cambiar config.ini por otro camino, como al importar un tema).
pub fn recargar() { *ACTUAL.lock().unwrap() = None; }

/// Cambia el ajuste `i` (de `CLAVES`) y lo enseña ya. El valor de serie se quita de config.ini.
pub fn poner(i: usize, v: usize) {
    let Some(&(k, n, def)) = CLAVES.get(i) else { return };
    if v >= n { return; }
    if v == def { sys::remove_config_value(k) } else { sys::set_config_value(k, &v.to_string()) }
    recargar();
    aplicar();
}

/// Vuelve al cristal de siempre.
pub fn restablecer() {
    for (k, _, _) in CLAVES { sys::remove_config_value(k); }
    recargar();
    aplicar();
}

/// Repinta lo abierto con el cristal nuevo: las barras (y su isla), el Dock y los paneles (a estos se les
/// pone otra vez el desenfoque y las esquinas de Windows).
pub fn aplicar() {
    crate::repaint_bars();
    crate::dock::repintar();
    crate::popup::reaplicar_cristal();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn de(pares: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let m: HashMap<String, String> = pares.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        move |k| m.get(k).cloned()
    }

    #[test]
    fn de_serie_es_el_aspecto_de_siempre() {
        let c = Cristal::default();
        // Los factores de serie no cambian nada de lo que se pintaba antes
        assert_eq!((c.tinte(), c.borde(), c.lente(), c.radio(), c.sombra()), (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!(c.desenfoque(), (3, 16.0));
        assert_eq!(c.radio_panel(), 8.0);
        assert!(c.es_de_serie());
        // config.ini sin ninguna clave (el de antes de esta función): de serie
        assert_eq!(Cristal::leer(|_| None), c);
    }

    #[test]
    fn lee_lo_guardado_y_descarta_lo_raro() {
        let c = Cristal::leer(de(&[("cristal_desenfoque", "2"), ("cristal_tinte", " 0 "), ("cristal_sombra", "3"), ("cristal_radio", "0")]));
        assert_eq!(c.v, [2, 0, 1, 0, 3]);
        assert_eq!(c.desenfoque().0, 4);
        assert_eq!(c.radio_panel(), 4.0);
        assert!(!c.es_de_serie());
        // Fuera de rango, negativo o texto: el de serie (y los demás, intactos)
        let c = Cristal::leer(de(&[("cristal_tinte", "7"), ("cristal_borde", "-1"), ("cristal_radio", "mucho"), ("cristal_sombra", "0")]));
        assert_eq!(c.v, [1, 1, 1, 1, 0]);
    }

    #[test]
    fn valores_admitidos() {
        assert!(valido("cristal_sombra", "3"));
        assert!(!valido("cristal_tinte", "3"));
        assert!(!valido("cristal_tinte", "x"));
        assert!(!valido("acento", "1"));
        // Cada clave tiene su tabla y su valor de serie dentro de ella
        for (k, n, d) in CLAVES { assert!(d < n && valido(k, &d.to_string()), "{k}"); }
        // Todas van a la sección «Aspecto» de config.ini
        assert!(CLAVES.iter().all(|c| c.0.starts_with("cristal_")));
    }
}
