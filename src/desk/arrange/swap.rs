//! Soltar un widget encima de otro (puro, sin Windows; pruebas abajo), como en iOS y macOS:
//!
//! - Cuenta como «encima» si el centro del arrastrado cae dentro del otro o si se solapan más del 40 %
//!   del menor de los dos. Si no, no hay plan y se suelta como siempre (hueco libre más cercano).
//! - Mismo tamaño en celdas (y en píxeles) y el otro no está fijado: **intercambio** directo (el otro va
//!   al sitio de donde salió el arrastrado).
//! - Si no: el arrastrado se queda donde se suelta, ajustado a la rejilla (si ahí pisa a un fijado, al
//!   hueco válido de la rejilla más cercano a donde se soltó; a su sitio de antes solo si no hay otro). Los
//!   que pisa se apartan al hueco libre más cercano a su sitio (rejilla, el hueco que deja el arrastrado o
//!   pegados a los demás); los que no pisa no se mueven y los fijados nunca.

use super::*;
use crate::desk::grid;

/// Plan de un soltar encima de otro: rectángulo nuevo de cada uno (en el orden de `items`), si es un
/// intercambio, a quién pisaba y si todos quedaron sin pisarse dentro del área.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DropPlan { pub to: Vec<RECT>, pub swap: bool, pub target: usize, pub ok: bool }

fn area(r: &RECT) -> i64 { ((r.right - r.left).max(0) as i64) * ((r.bottom - r.top).max(0) as i64) }
fn inter(a: &RECT, b: &RECT) -> i64 {
    let (w, h) = ((a.right.min(b.right) - a.left.max(b.left)).max(0) as i64, (a.bottom.min(b.bottom) - a.top.max(b.top)).max(0) as i64);
    w * h
}
fn at(r: &RECT, x: i32, y: i32) -> RECT { RECT { left: x, top: y, right: x + r.right - r.left, bottom: y + r.bottom - r.top } }
fn grow(r: &RECT, d: i32) -> RECT { RECT { left: r.left - d, top: r.top - d, right: r.right + d, bottom: r.bottom + d } }
fn inside(r: &RECT, a: &RECT) -> bool { r.left >= a.left && r.top >= a.top && r.right <= a.right && r.bottom <= a.bottom }

/// ¿A quién pisa claramente el arrastrado (con su rectángulo de ahora `now`)? Al que más pisa.
pub(crate) fn target_of(items: &[It], drag: usize, now: RECT) -> Option<usize> {
    let (cx, cy) = ((now.left + now.right) / 2, (now.top + now.bottom) / 2);
    let mut best: Option<(i64, usize)> = None;
    for (j, it) in items.iter().enumerate() {
        if j == drag { continue; }
        let r = it.r;
        let i = inter(&now, &r);
        if i == 0 { continue; }
        let centre = cx >= r.left && cx < r.right && cy >= r.top && cy < r.bottom;
        let frac = i as f32 / area(&now).min(area(&r)).max(1) as f32;
        if (centre || frac > 0.4) && best.is_none_or(|b| i > b.0) { best = Some((i, j)); }
    }
    best.map(|b| b.1)
}

/// Esquinas de la rejilla (desde la izquierda y la derecha, desde arriba y abajo del área con margen)
/// donde cabe un widget de `w`×`h` píxeles dentro de `wa`.
fn lattice(wa: RECT, s: f32, w: i32, h: i32) -> Vec<(i32, i32)> {
    // Paso y margen en píxeles enteros: la misma rejilla que al ordenar y que el imán (`grid`)
    let p = grid::pitch_px(s);
    let m = grid::margin_px(s);
    let axis = |a: i32, b: i32, len: i32| -> Vec<i32> {
        let mut v = Vec::new();
        let n = ((b - a - len) as f32 / p as f32).floor().max(0.0) as i32;
        for k in 0..=n {
            v.push(a + k * p);
            v.push(b - len - k * p);
        }
        v.sort();
        v.dedup();
        v.retain(|&x| x >= a && x + len <= b);
        v
    };
    let xs = axis(wa.left + m, wa.right - m, w);
    let ys = axis(wa.top + m, wa.bottom - m, h);
    xs.iter().flat_map(|&x| ys.iter().map(move |&y| (x, y))).collect()
}

/// Plan al soltar (o mientras se arrastra) el widget `drag` con su rectángulo en `now`. `items[drag].r`
/// es su sitio de antes de arrastrar; los demás, los suyos de antes. `wa` y `s`: área de trabajo y
/// escala de widget del monitor donde se suelta. `None` si no pisa claramente a nadie.
pub(crate) fn plan_drop(wa: RECT, s: f32, items: &[It], drag: usize, now: RECT) -> Option<DropPlan> {
    let t = target_of(items, drag, now)?;
    let orig = items[drag].r;
    let mut to: Vec<RECT> = items.iter().map(|i| i.r).collect();
    let (dw, dh) = (orig.right - orig.left, orig.bottom - orig.top);
    let tr = items[t].r;
    // Intercambio: mismo tamaño (y mismas medidas: mismo monitor) y el otro no está fijado
    if !items[t].pin && items[t].sz.cells() == items[drag].sz.cells() && (tr.right - tr.left, tr.bottom - tr.top) == (dw, dh) {
        to[drag] = at(&orig, tr.left, tr.top);
        to[t] = at(&tr, orig.left, orig.top);
        return Some(DropPlan { to, swap: true, target: t, ok: true });
    }
    let g = grid::gap_px(s);
    // Holgura al comprobar si dos se pisan: el hueco de la rejilla, con margen para los redondeos
    let pad = (g / 2).max(1);
    let clash = |r: &RECT, others: &[RECT]| others.iter().any(|o| overlaps(&grow(r, pad), o));
    let pins: Vec<RECT> = items.iter().enumerate().filter(|(i, it)| *i != drag && it.pin).map(|(_, it)| it.r).collect();
    // Sitio del arrastrado: donde se suelta, en la rejilla y dentro del área
    let rest: Vec<RECT> = items.iter().enumerate().filter(|(i, _)| *i != drag).map(|(_, it)| it.r).collect();
    let (sx, sy) = pack::snap_near(wa, s, now, &rest);
    let clamp = |x: i32, y: i32| (x.min(wa.right - dw).max(wa.left), y.min(wa.bottom - dh).max(wa.top));
    let (sx, sy) = clamp(sx, sy);
    let mut d = at(&orig, sx, sy);
    if clash(&d, &pins) {
        // Pisa a un fijado: el hueco de la rejilla más cercano a donde se soltó (su sitio de antes, lo último)
        let d2 = |x: i32, y: i32| { let (a, b) = ((x - sx) as i64, (y - sy) as i64); a * a + b * b };
        let mut best: Option<(i64, i32, i32)> = None;
        for (x, y) in lattice(wa, s, dw, dh) {
            let r = at(&orig, x, y);
            if clash(&r, &pins) || (x, y) == (orig.left, orig.top) { continue; }
            if best.is_none_or(|b| d2(x, y) < b.0) { best = Some((d2(x, y), x, y)); }
        }
        d = match best {
            Some((_, x, y)) => at(&orig, x, y),
            None if !clash(&orig, &pins) => orig,
            None => { let (x, y) = resolve(d, wa, &pins, g); at(&orig, x, y) }
        };
    }
    to[drag] = d;
    let mut placed: Vec<RECT> = pins.clone();
    placed.push(d);
    // Los que no pisan al arrastrado ni a un fijado se quedan; el resto se aparta
    let mut moving: Vec<usize> = Vec::new();
    for (j, it) in items.iter().enumerate() {
        if j == drag || it.pin { continue; }
        if clash(&it.r, &[d]) { moving.push(j); }
    }
    for (j, it) in items.iter().enumerate() {
        if j != drag && !it.pin && !moving.contains(&j) { placed.push(it.r); }
    }
    // Primero los grandes (son los que menos sitios tienen) y, a igualdad, los más cercanos
    let dc = ((d.left + d.right) / 2, (d.top + d.bottom) / 2);
    moving.sort_by_key(|&j| { let r = items[j].r; let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2); (-area(&r), ((cx - dc.0) as i64).pow(2) + ((cy - dc.1) as i64).pow(2), j) });
    let mut ok = true;
    for j in moving {
        let r = items[j].r;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let d2 = |x: i32, y: i32| { let (a, b) = ((x - r.left) as i64, (y - r.top) as i64); a * a + b * b };
        let mut cands = lattice(wa, s, w, h);
        // El hueco que deja el arrastrado y el más cercano pegado a los demás
        cands.push((orig.left, orig.top));
        cands.push(resolve(r, wa, &placed, g));
        let mut best: Option<(i64, i32, i32)> = None;
        for (x, y) in cands {
            let c = at(&r, x, y);
            if !inside(&c, &wa) || clash(&c, &placed) { continue; }
            if best.is_none_or(|b| d2(x, y) < b.0) { best = Some((d2(x, y), x, y)); }
        }
        let n = match best {
            Some((_, x, y)) => at(&r, x, y),
            None => { ok = false; let (x, y) = resolve(r, wa, &placed, g); at(&r, x, y) }
        };
        placed.push(n);
        to[j] = n;
    }
    Some(DropPlan { to, swap: false, target: t, ok })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, w: i32, h: i32) -> RECT { RECT { left: l, top: t, right: l + w, bottom: t + h } }
    /// Un widget de tamaño `z` en la celda (cx, cy) de la rejilla desde arriba a la izquierda.
    fn cell(wa: RECT, s: f32, cx: i32, cy: i32, z: Sz) -> It {
        let p = (CELL + CELL_GAP) * s;
        let m = (pack::MARGIN * s).round();
        let (w, h) = z.dims();
        It { r: r((wa.left as f32 + m + cx as f32 * p).round() as i32, (wa.top as f32 + m + cy as f32 * p).round() as i32, (w * s) as i32, (h * s) as i32), sz: z, pin: false }
    }
    fn centre_on(a: &RECT, b: &RECT) -> RECT {
        let (cx, cy) = ((b.left + b.right) / 2, (b.top + b.bottom) / 2);
        let (w, h) = (a.right - a.left, a.bottom - a.top);
        r(cx - w / 2, cy - h / 2, w, h)
    }
    /// Sin solapes (con su hueco), dentro del área y con las medidas de siempre.
    fn check(wa: RECT, s: f32, items: &[It], to: &[RECT]) {
        let g = (CELL_GAP * s) as i32 / 2;
        for (i, a) in to.iter().enumerate() {
            assert_eq!((a.right - a.left, a.bottom - a.top), (items[i].r.right - items[i].r.left, items[i].r.bottom - items[i].r.top));
            assert!(inside(a, &wa), "{i} fuera: {a:?}");
            for (j, b) in to.iter().enumerate().skip(i + 1) { assert!(!overlaps(&grow(a, g - 1), b), "{i} pisa a {j}: {a:?} {b:?}"); }
        }
    }

    const S: f32 = 1.5 * ZOOM;
    fn wa() -> RECT { r(0, 56, 2560, 1544) }

    #[test]
    fn quien_queda_debajo() {
        let (wa, s) = (wa(), S);
        let items = vec![cell(wa, s, 0, 0, Sz::Grande), cell(wa, s, 3, 0, Sz::Grande), cell(wa, s, 6, 0, Sz::Mediano)];
        // Centro dentro del otro
        assert_eq!(target_of(&items, 0, centre_on(&items[0].r, &items[1].r)), Some(1));
        // Solo rozarlo no cuenta
        let a = items[0].r;
        let roce = r(items[1].r.left - (a.right - a.left) + 30, a.top, a.right - a.left, a.bottom - a.top);
        assert_eq!(target_of(&items, 0, roce), None);
        assert!(plan_drop(wa, s, &items, 0, roce).is_none());
        // Más del 40 % del menor aunque el centro quede fuera
        let m = items[2].r;
        let casi = r(m.left - 60, m.top + 10, items[0].r.right - items[0].r.left, items[0].r.bottom - items[0].r.top);
        assert_eq!(target_of(&items, 0, casi), Some(2));
    }

    #[test]
    fn mismo_tamano_se_intercambian() {
        let (wa, s) = (wa(), S);
        let items = vec![cell(wa, s, 0, 0, Sz::Mediano), cell(wa, s, 3, 1, Sz::Mediano), cell(wa, s, 0, 2, Sz::Grande)];
        let p = plan_drop(wa, s, &items, 0, centre_on(&items[0].r, &items[1].r)).unwrap();
        assert!(p.swap && p.ok);
        assert_eq!(p.to[0], items[1].r);
        assert_eq!(p.to[1], items[0].r);
        assert_eq!(p.to[2], items[2].r);
        check(wa, s, &items, &p.to);
        // Un fijado no se intercambia: el arrastrado busca otro hueco y él no se mueve
        let mut v = items.clone();
        v[1].pin = true;
        let p = plan_drop(wa, s, &v, 0, centre_on(&v[0].r, &v[1].r)).unwrap();
        assert!(!p.swap);
        assert_eq!(p.to[1], v[1].r);
        assert_ne!(p.to[0], v[0].r, "no vuelve a su sitio");
        check(wa, s, &v, &p.to);
    }

    #[test]
    fn distinto_tamano_reacomoda_lo_minimo() {
        let (wa, s) = (wa(), S);
        // Fila: Grande, Mediano, Pequeño, y debajo un Banda; se suelta el Pequeño encima del Grande
        let items = vec![cell(wa, s, 0, 0, Sz::Grande), cell(wa, s, 2, 0, Sz::Mediano), cell(wa, s, 4, 0, Sz::Pequeno), cell(wa, s, 0, 3, Sz::Banda), cell(wa, s, 6, 3, Sz::Alto)];
        let drop = items[0].r;
        let now = r(drop.left + 10, drop.top + 12, items[2].r.right - items[2].r.left, items[2].r.bottom - items[2].r.top);
        let p = plan_drop(wa, s, &items, 2, now).unwrap();
        assert!(!p.swap && p.ok);
        // El arrastrado, donde se soltó y en la rejilla
        assert_eq!((p.to[2].left, p.to[2].top), (items[0].r.left, items[0].r.top));
        // Los que no pisaba no se mueven
        for j in [1, 3, 4] { assert_eq!(p.to[j], items[j].r, "{j} se movió"); }
        // El Grande se aparta lo justo (cerca de su sitio)
        let d = ((p.to[0].left - items[0].r.left).abs() + (p.to[0].top - items[0].r.top).abs()) as f32;
        assert!(d <= 2.2 * (CELL + CELL_GAP) * s, "se fue lejos: {d}");
        check(wa, s, &items, &p.to);
    }

    #[test]
    fn soltar_sobre_un_fijado() {
        let (wa, s) = (wa(), S);
        let mut items = vec![cell(wa, s, 0, 0, Sz::Grande), cell(wa, s, 4, 0, Sz::Mediano), cell(wa, s, 4, 1, Sz::Pequeno)];
        items[0].pin = true;
        // El Mediano encima del Grande fijado: va al hueco válido más cercano a donde se soltó, no a su sitio
        let now = centre_on(&items[1].r, &items[0].r);
        let p = plan_drop(wa, s, &items, 1, now).unwrap();
        assert_eq!(p.to[0], items[0].r, "el fijado no se mueve");
        assert_ne!((p.to[1].left, p.to[1].top), (items[1].r.left, items[1].r.top));
        let near = ((p.to[1].left - now.left).abs() + (p.to[1].top - now.top).abs()) as f32;
        assert!(near <= 3.0 * (CELL + CELL_GAP) * s, "{near}");
        check(wa, s, &items, &p.to);
    }

    #[test]
    fn varios_apartados_sin_solapes_y_dentro() {
        // Pantalla pequeña y casi llena: un Extragrande encima de varios
        let s = ZOOM;
        let wa = r(0, 40, 1920, 1000);
        let items = vec![
            cell(wa, s, 0, 0, Sz::Extragrande), cell(wa, s, 5, 0, Sz::Grande), cell(wa, s, 7, 0, Sz::Pequeno), cell(wa, s, 8, 0, Sz::Pequeno),
            cell(wa, s, 7, 1, Sz::Mediano), cell(wa, s, 0, 3, Sz::Mediano), cell(wa, s, 2, 3, Sz::Alto), cell(wa, s, 9, 3, Sz::Pequeno),
        ];
        let now = r(items[1].r.left + 40, items[1].r.top + 30, items[0].r.right - items[0].r.left, items[0].r.bottom - items[0].r.top);
        let p = plan_drop(wa, s, &items, 0, now).unwrap();
        assert!(p.ok);
        check(wa, s, &items, &p.to);
        // Arrastrado hasta el borde: se queda dentro del área
        let fuera = r(wa.right - 100, items[7].r.top, items[6].r.right - items[6].r.left, items[6].r.bottom - items[6].r.top);
        if let Some(p) = plan_drop(wa, s, &items, 6, fuera) { check(wa, s, &items, &p.to); }
    }

    #[test]
    fn rejilla_de_huecos() {
        let s = ZOOM;
        let wa = r(0, 0, 1920, 1040);
        let (w, h) = ((Sz::Grande.dims().0 * s) as i32, (Sz::Grande.dims().1 * s) as i32);
        let l = lattice(wa, s, w, h);
        assert!(!l.is_empty());
        for (x, y) in &l { assert!(inside(&r(*x, *y, w, h), &wa)); }
        let m = (pack::MARGIN * s).round() as i32;
        assert!(l.contains(&(m, m)));
    }
}
