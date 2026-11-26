//! Medidas de la rejilla de los widgets en píxeles físicos: la única cuenta de celdas, huecos y tamaños.
//! La usan la ventana de cada widget, «Ordenar widgets» (`arrange::pack`), el imán al soltar, el
//! intercambio al arrastrar encima de otro, los perfiles, el contorno del asa y el reajuste al cambiar
//! de DPI.
//!
//! Reglas (todo en píxeles enteros, sin acumular decimales):
//! - Celda y hueco se pasan a píxeles **una vez** por escala (`cell_px`; `s` = DPI del monitor × `ZOOM`).
//!   El hueco es el mismo en horizontal y en vertical, entre widgets de cualquier tamaño.
//! - Un widget de N celdas mide `N·celda + (N−1)·hueco` (`span_px`): un Grande (2×2) mide justo lo que
//!   dos Pequeños apilados con su hueco, y una Banda lo que cuatro Pequeños en fila.
//! - Cada borde sale del origen del marco: `origen + k·paso` con `paso = celda + hueco` entero (nunca
//!   sumando anchos sucesivos ni redondeando cada widget por su cuenta).
//! - La ventana es exactamente el rectángulo de sus celdas (sin margen para sombras): el hueco que se ve
//!   entre dos tarjetas es el de la rejilla. Lo que se dibuja (DIP) es esa ventana entre la escala
//!   (`dims_at`), que se aparta de `Sz::dims` menos de 2 DIP.

use super::{Sz, CELL, CELL_GAP};

/// Margen exterior en DIP de widget (× `ZOOM` ≈ 24 DIP reales) entre la rejilla y el borde del área de
/// trabajo (que ya descuenta la barra y la barra de tareas): el mismo a cada lado.
pub const MARGIN: f32 = 28.0;

/// Margen exterior en píxeles.
pub fn margin_px(s: f32) -> i32 { (MARGIN * s).round() as i32 }

/// Celda y hueco en píxeles para una escala: de los enteros de arriba y de abajo de cada uno, la pareja
/// que menos se aparta de la medida ideal en los tramos de 1 a 4 celdas (p. ej. a 125 %, 183 + 21 en vez
/// de 183 + 22, que haría una Banda 2,5 px más ancha de lo que toca). Empata a favor del redondeo normal.
pub fn cell_px(s: f32) -> (i32, i32) {
    let (ic, ig) = (CELL * s, CELL_GAP * s);
    let both = |v: f32| { let r = v.round(); [r, if r > v { v.floor() } else { v.ceil() }] };
    let err = |c: f32, g: f32| (1..=4).map(|n| { let n = n as f32; ((n * c + (n - 1.0) * g) - (n * ic + (n - 1.0) * ig)).abs() }).fold(0.0f32, f32::max);
    let mut best = (ic.round(), ig.round(), f32::MAX);
    for c in both(ic) {
        for g in both(ig) {
            let e = err(c, g);
            if e < best.2 - 1e-3 { best = (c, g, e); }
        }
    }
    ((best.0 as i32).max(1), (best.1 as i32).max(1))
}

/// Hueco entre widgets (píxeles).
pub fn gap_px(s: f32) -> i32 { cell_px(s).1 }

/// Paso de la rejilla: del principio de una celda al de la siguiente (píxeles).
pub fn pitch_px(s: f32) -> i32 { let (c, g) = cell_px(s); c + g }

/// Largo en píxeles de `n` celdas seguidas (con sus `n − 1` huecos).
pub fn span_px(n: u32, s: f32) -> i32 {
    let (c, g) = cell_px(s);
    let n = n.max(1) as i32;
    n * c + (n - 1) * g
}

/// Ventana de un tamaño (píxeles).
pub fn size_px(z: Sz, s: f32) -> (i32, i32) { let (c, r) = z.cells(); (span_px(c, s), span_px(r, s)) }

/// Medidas (DIP) con las que se dibuja un tamaño a esa escala: las de su ventana entera.
pub fn dims_at(z: Sz, s: f32) -> (f32, f32) { let (w, h) = size_px(z, s); (w as f32 / s, h as f32 / s) }

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::ZOOM;

    const ESCALAS: [f32; 4] = [1.0, 1.25, 1.5, 1.75];

    /// Rectángulo (izquierda, arriba, derecha, abajo) de `nc`×`nr` celdas con la esquina en (c, r) de una
    /// rejilla con origen en (ox, oy): la misma cuenta que hacen el orden y el imán.
    fn cell(ox: i32, oy: i32, s: f32, c: i32, r: i32, nc: u32, nr: u32) -> (i32, i32, i32, i32) {
        let p = pitch_px(s);
        let (x, y) = (ox + c * p, oy + r * p);
        (x, y, x + span_px(nc, s), y + span_px(nr, s))
    }

    #[test]
    fn huecos_iguales_en_horizontal_y_vertical() {
        for dpi in ESCALAS {
            let s = dpi * ZOOM;
            let g = gap_px(s);
            // Entre una celda y la siguiente, a la derecha o debajo, siempre el mismo hueco (con origen impar)
            for c in 0..12 {
                for r in 0..6 {
                    let a = cell(31, 47, s, c, r, 1, 1);
                    assert_eq!(cell(31, 47, s, c + 1, r, 1, 1).0 - a.2, g, "{dpi} col {c}");
                    assert_eq!(cell(31, 47, s, c, r + 1, 1, 1).1 - a.3, g, "{dpi} fila {r}");
                }
            }
            // Y entre widgets de tamaños distintos lado a lado y uno encima de otro
            let grande = cell(0, 0, s, 0, 0, 2, 2);
            assert_eq!(cell(0, 0, s, 2, 0, 1, 2).0 - grande.2, g);
            assert_eq!(cell(0, 0, s, 0, 2, 4, 1).1 - grande.3, g);
            assert_eq!(cell(0, 0, s, 4, 0, 4, 2).0 - cell(0, 0, s, 0, 0, 4, 2).2, g);
        }
    }

    #[test]
    fn un_grande_mide_lo_que_dos_pequenos_apilados() {
        for dpi in ESCALAS {
            let s = dpi * ZOOM;
            let (c, g) = cell_px(s);
            for z in Sz::ALL {
                let (nc, nr) = z.cells();
                assert_eq!(size_px(z, s), (nc as i32 * c + (nc as i32 - 1) * g, nr as i32 * c + (nr as i32 - 1) * g), "{dpi} {z:?}");
            }
            // Grande en (0,0) y dos Pequeños apilados en la columna 2: arriba y abajo alineados
            let grande = cell(0, 0, s, 0, 0, 2, 2);
            let (p1, p2) = (cell(0, 0, s, 2, 0, 1, 1), cell(0, 0, s, 2, 1, 1, 1));
            assert_eq!((p1.1, p2.3), (grande.1, grande.3), "{dpi}");
            // Una Banda debajo mide lo mismo que Grande + Pequeño + Alto en fila
            let alto = cell(0, 0, s, 3, 0, 1, 2);
            let banda = cell(0, 0, s, 0, 2, 4, 1);
            assert_eq!((banda.0, banda.2), (grande.0, alto.2), "{dpi}");
            // Un Extragrande, lo que dos Grandes; una Columna, lo que un Grande y un Mediano apilados
            assert_eq!(size_px(Sz::Extragrande, s).0, cell(0, 0, s, 2, 0, 2, 2).2 - grande.0);
            assert_eq!(size_px(Sz::Columna, s).1, cell(0, 0, s, 0, 2, 2, 1).3 - grande.1);
            // Y dos Medianos apilados, lo que un Grande
            assert_eq!(cell(0, 0, s, 0, 1, 2, 1).3 - cell(0, 0, s, 0, 0, 2, 1).1, size_px(Sz::Grande, s).1);
        }
    }

    #[test]
    fn redondeo_por_escala_sin_acumular() {
        // Celda y hueco de cada escala (DPI × 0,86): 170 y 20 DIP
        let got: Vec<(i32, i32)> = ESCALAS.iter().map(|d| cell_px(d * ZOOM)).collect();
        assert_eq!(got, vec![(146, 17), (183, 21), (219, 26), (256, 30)]);
        for dpi in ESCALAS {
            let s = dpi * ZOOM;
            // Cada borde sale del origen: la columna 20 está a 20 pasos exactos, sin deriva
            let p = pitch_px(s);
            for c in 0..20 { assert_eq!(cell(-1920, 0, s, c, 0, 1, 1).0, -1920 + c * p); }
            // Lo que se dibuja (DIP) por la escala da la ventana exacta y se aparta poco del nominal
            for z in Sz::ALL {
                let (dw, dh) = dims_at(z, s);
                assert_eq!(((dw * s).round() as i32, (dh * s).round() as i32), size_px(z, s));
                assert!((dw - z.dims().0).abs() < 2.0 && (dh - z.dims().1).abs() < 2.0, "{dpi} {z:?} {dw}×{dh}");
            }
        }
        // En escalas raras (110 %, 133 %, 225 %…) también: la pareja elegida nunca se aparta más de
        // 2,5 px de la ideal en una Banda, y el hueco nunca más de 1 px del suyo
        for pct in 100..=300 {
            let s = pct as f32 / 100.0 * ZOOM;
            let (c, g) = cell_px(s);
            assert!(((4 * c + 3 * g) as f32 - (4.0 * CELL + 3.0 * CELL_GAP) * s).abs() <= 2.5, "{pct} %");
            assert!((g as f32 - CELL_GAP * s).abs() < 1.0, "{pct} %");
        }
    }
}
