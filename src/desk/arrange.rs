//! «Ordenar widgets»: coloca todos los widgets puestos, con SU tamaño (nunca lo cambia), en la rejilla de
//! celdas de 170 DIP y 20 de hueco del área de trabajo del monitor donde está cada uno (cada monitor por
//! separado), sin solapes y bien encajados.
//!
//! Cómo se empaqueta (funciones puras, con pruebas abajo):
//! 1. Rejilla: las celdas enteras que caben en el área de trabajo menos un margen de `MARGIN` (≈ 24 DIP
//!    reales, así queda aire respecto a la barra de macbar y a la de tareas).
//! 2. Qué entra: si caben todos, todos. Si no, por prioridad del orden de lectura actual (de arriba a la
//!    izquierda a abajo a la derecha, la intención del usuario): se van añadiendo y el que ya no cabe se
//!    queda fuera.
//! 3. Dónde: del más grande al más pequeño (área, alto, ancho y orden original para desempatar), primer
//!    hueco por columnas (de arriba abajo y de izquierda a derecha). Se prueba con todos los altos de
//!    bloque posibles y gana el bloque de menos área (y, a igualdad, el más estrecho): queda compacto,
//!    sin huecos sueltos, y deja libre el resto de la pantalla.
//! 4. Anclaje: desde la izquierda (por defecto), desde la derecha (el bloque en espejo, pegado al borde
//!    derecho) o centrado. Siempre arriba.
//! 5. Los que no entraron van al hueco libre más cercano a su sitio sin pisar a nadie (aunque se salgan
//!    de la rejilla); si ni así, se avisa en la isla.
//!
//! Lo de Windows: cada widget viaja a su sitio con el mismo muelle del cambio de tamaño, en cascada de
//! 30 ms (directo con «Reducir movimiento»), y al llegar el último se guardan las posiciones. La
//! disposición anterior se guarda para «Deshacer orden» hasta el siguiente cambio a mano.

use super::*;

/// Desde dónde se coloca el bloque al ordenar (`orden_anclaje` en widgets.ini).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anchor { Left, Center, Right }

impl Anchor {
    /// En el orden del selector de la Configuración.
    pub const ALL: [Anchor; 3] = [Anchor::Left, Anchor::Center, Anchor::Right];
    pub fn key(self) -> &'static str { match self { Anchor::Left => "izquierda", Anchor::Center => "centro", Anchor::Right => "derecha" } }
    pub fn from_key(s: &str) -> Option<Anchor> {
        match s.trim().to_lowercase().as_str() {
            "izquierda" | "left" => Some(Anchor::Left),
            "centro" | "centrado" | "center" => Some(Anchor::Center),
            "derecha" | "right" => Some(Anchor::Right),
            _ => None,
        }
    }
}

/// Margen exterior en DIP de widget (× `ZOOM` ≈ 24 DIP reales).
const MARGIN: f32 = 28.0;
/// Cascada entre widgets al moverse (s).
const STAGGER: f32 = 0.03;
const TIMER_SLIDE: usize = 7;
/// Retraso del orden automático: deja acabar la entrada, la salida o el cambio de tamaño del widget.
const AUTO_MS: u32 = 720;

// ---------------------------------------------------------------- empaquetado (puro)
/// Primer hueco por columnas en una rejilla de `gcols` × `h` celdas, en el orden dado. `None` si alguno
/// no cabe.
fn first_fit(items: &[(u32, u32)], gcols: u32, h: u32) -> Option<Vec<(u32, u32)>> {
    let mut occ = vec![false; (gcols * h) as usize];
    let mut out = Vec::with_capacity(items.len());
    for &(w, hh) in items {
        if w == 0 || hh == 0 || w > gcols || hh > h { return None; }
        let free = |x: u32, y: u32, occ: &[bool]| (0..w).all(|dx| (0..hh).all(|dy| !occ[((y + dy) * gcols + x + dx) as usize]));
        let (x, y) = (0..=gcols - w).flat_map(|x| (0..=h - hh).map(move |y| (x, y))).find(|&(x, y)| free(x, y, &occ))?;
        for dx in 0..w { for dy in 0..hh { occ[((y + dy) * gcols + x + dx) as usize] = true; } }
        out.push((x, y));
    }
    Some(out)
}

/// Empaqueta todos (columnas, filas) en una rejilla de `gcols` × `grows`: celda de cada uno, en el orden
/// de entrada, o `None` si no caben todos.
pub(crate) fn pack(items: &[(u32, u32)], gcols: u32, grows: u32) -> Option<Vec<(u32, u32)>> {
    if items.is_empty() { return Some(Vec::new()); }
    let mut ord: Vec<usize> = (0..items.len()).collect();
    ord.sort_by(|&a, &b| {
        let ((wa, ha), (wb, hb)) = (items[a], items[b]);
        (wb * hb).cmp(&(wa * ha)).then(hb.cmp(&ha)).then(wb.cmp(&wa)).then(a.cmp(&b))
    });
    let sorted: Vec<(u32, u32)> = ord.iter().map(|&i| items[i]).collect();
    let mut best: Option<((u32, u32, u32), Vec<(u32, u32)>)> = None;
    for h in 1..=grows {
        let Some(p) = first_fit(&sorted, gcols, h) else { continue };
        let bw = p.iter().zip(&sorted).map(|(p, s)| p.0 + s.0).max().unwrap_or(0);
        let bh = p.iter().zip(&sorted).map(|(p, s)| p.1 + s.1).max().unwrap_or(0);
        let key = (bw * bh, bw, bh);
        if best.as_ref().is_none_or(|b| key < b.0) { best = Some((key, p)); }
    }
    let (_, p) = best?;
    let mut out = vec![(0, 0); items.len()];
    for (k, &i) in ord.iter().enumerate() { out[i] = p[k]; }
    Some(out)
}

/// Los que entran en la rejilla: todos si caben; si no, por `priority` (índices en orden de lectura), y
/// el que ya no cabe se queda fuera. Devuelve los índices elegidos (en orden de prioridad) y sus celdas.
pub(crate) fn choose(items: &[(u32, u32)], priority: &[usize], gcols: u32, grows: u32) -> (Vec<usize>, Vec<(u32, u32)>) {
    if let Some(p) = pack(items, gcols, grows) { return (priority.to_vec(), priority.iter().map(|&i| p[i]).collect()); }
    let mut chosen: Vec<usize> = Vec::new();
    let mut cells: Vec<(u32, u32)> = Vec::new();
    for &i in priority {
        let mut tryv = chosen.clone();
        tryv.push(i);
        let sub: Vec<(u32, u32)> = tryv.iter().map(|&j| items[j]).collect();
        if let Some(p) = pack(&sub, gcols, grows) { chosen = tryv; cells = p; }
    }
    (chosen, cells)
}

/// Celdas que caben en `avail` píxeles con celdas de `CELL·s` y huecos de `CELL_GAP·s`.
fn cells_in(avail: i32, s: f32) -> u32 {
    let (pitch, gap) = ((CELL + CELL_GAP) * s, CELL_GAP * s);
    (((avail as f32 + gap) / pitch).floor().max(0.0)) as u32
}

/// Ordena los widgets de un monitor: `wa` es su área de trabajo, `s` su escala de widget (DPI × `ZOOM`) e
/// `items` el rectángulo actual (píxeles) y el tamaño de cada uno. Devuelve el rectángulo nuevo de cada
/// uno (mismo orden y medidas) y si todos quedaron sin pisarse.
pub(crate) fn layout(wa: RECT, s: f32, items: &[(RECT, Sz)], anchor: Anchor) -> (Vec<RECT>, bool) {
    let n = items.len();
    if n == 0 { return (Vec::new(), true); }
    let m = (MARGIN * s).round() as i32;
    let (pitch, gap) = ((CELL + CELL_GAP) * s, CELL_GAP * s);
    let (aw, ah) = (wa.right - wa.left - 2 * m, wa.bottom - wa.top - 2 * m);
    let (gcols, grows) = (cells_in(aw, s), cells_in(ah, s));
    // Orden de lectura: por filas de media celda y, dentro, de izquierda a derecha
    let band = (pitch / 2.0).max(1.0);
    let mut priority: Vec<usize> = (0..n).collect();
    priority.sort_by_key(|&i| { let r = items[i].0; (((r.top - wa.top) as f32 / band).floor() as i64, r.left, i) });
    let cells: Vec<(u32, u32)> = items.iter().map(|it| it.1.cells()).collect();
    let (chosen, at) = choose(&cells, &priority, gcols, grows);
    let bw = chosen.iter().zip(&at).map(|(&i, p)| p.0 + cells[i].0).max().unwrap_or(0);
    let bwpx = if bw == 0 { 0.0 } else { bw as f32 * pitch - gap };
    let left = match anchor {
        Anchor::Left => (wa.left + m) as f32,
        Anchor::Right => (wa.right - m) as f32 - bwpx,
        Anchor::Center => wa.left as f32 + ((wa.right - wa.left) as f32 - bwpx) / 2.0,
    };
    let top = (wa.top + m) as f32;
    let size = |i: usize| { let r = items[i].0; (r.right - r.left, r.bottom - r.top) };
    let mut out: Vec<Option<RECT>> = vec![None; n];
    for (&i, &(cx, cy)) in chosen.iter().zip(&at) {
        let cx = if anchor == Anchor::Right { bw - cx - cells[i].0 } else { cx };
        let (x, y) = ((left + cx as f32 * pitch).round() as i32, (top + cy as f32 * pitch).round() as i32);
        let (w, h) = size(i);
        out[i] = Some(RECT { left: x, top: y, right: x + w, bottom: y + h });
    }
    // Los que no entraron: al hueco libre más cercano (dentro del margen y, si no, del área entera)
    let mut ok = true;
    let inner = RECT { left: wa.left + m, top: wa.top + m, right: wa.right - m, bottom: wa.bottom - m };
    let g = (GAP * s) as i32;
    for &i in &priority {
        if out[i].is_some() { continue; }
        let placed: Vec<RECT> = out.iter().flatten().copied().collect();
        let (w, h) = size(i);
        let want = items[i].0;
        let at = |area: RECT| { let (x, y) = resolve(want, area, &placed, g); RECT { left: x, top: y, right: x + w, bottom: y + h } };
        let mut r = at(inner);
        if placed.iter().any(|o| overlaps(&r, o)) || w > inner.right - inner.left || h > inner.bottom - inner.top { r = at(wa); }
        if placed.iter().any(|o| overlaps(&r, o)) { ok = false; }
        out[i] = Some(r);
    }
    (out.into_iter().map(|r| r.unwrap_or_default()).collect(), ok)
}

/// Un monitor: sus límites, su área de trabajo y su escala de widget.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mon { pub bounds: RECT, pub work: RECT, pub s: f32 }

/// Ordena cada monitor por separado: cada widget se queda en el monitor que contiene su centro (o el más
/// cercano). Devuelve los rectángulos nuevos en el orden de `items` y si todos caben sin pisarse.
pub(crate) fn plan(mons: &[Mon], items: &[(RECT, Sz)], anchor: Anchor) -> (Vec<RECT>, bool) {
    let mut out = items.iter().map(|i| i.0).collect::<Vec<_>>();
    if mons.is_empty() { return (out, true); }
    let home = |r: &RECT| -> usize {
        let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
        let d = |b: &RECT| { let dx = (b.left - cx).max(0).max(cx - b.right + 1) as i64; let dy = (b.top - cy).max(0).max(cy - b.bottom + 1) as i64; dx * dx + dy * dy };
        (0..mons.len()).min_by_key(|&k| (d(&mons[k].bounds), k)).unwrap_or(0)
    };
    let owner: Vec<usize> = items.iter().map(|i| home(&i.0)).collect();
    let mut all_ok = true;
    for (k, mon) in mons.iter().enumerate() {
        let idx: Vec<usize> = (0..items.len()).filter(|&i| owner[i] == k).collect();
        if idx.is_empty() { continue; }
        let sub: Vec<(RECT, Sz)> = idx.iter().map(|&i| items[i]).collect();
        let (rs, ok) = layout(mon.work, mon.s, &sub, anchor);
        all_ok &= ok;
        for (j, &i) in idx.iter().enumerate() { out[i] = rs[j]; }
    }
    (out, all_ok)
}

// ---------------------------------------------------------------- opciones
/// Anclaje elegido (`MACBAR_ARRANGE` manda en la prueba visual).
pub fn anchor() -> Anchor {
    if let Some(a) = env_anchor() { return a; }
    ini_value("orden_anclaje").and_then(|v| Anchor::from_key(&v)).unwrap_or(Anchor::Left)
}
pub fn set_anchor(a: Anchor) { set_ini_value("orden_anclaje", a.key()); }

/// «Ordenar solos»: se reordena al poner, quitar o cambiar de tamaño un widget (apagado por defecto).
pub fn auto_on() -> bool { ini_value("orden_solo").is_some_and(|v| v == "1") }
pub fn toggle_auto() { set_ini_value("orden_solo", if auto_on() { "0" } else { "1" }); }

/// Prueba visual: `MACBAR_ARRANGE=izquierda|derecha|centro` ordena a los 2 s de arrancar sin escribir
/// widgets.ini (ver `ini_write`).
pub(crate) fn env_test() -> bool { std::env::var_os("MACBAR_ARRANGE").is_some() }
fn env_anchor() -> Option<Anchor> { std::env::var("MACBAR_ARRANGE").ok().and_then(|v| Anchor::from_key(&v)) }

// ---------------------------------------------------------------- deshacer
thread_local! {
    /// Disposición de antes del último orden (clase y esquina), hasta el siguiente cambio a mano.
    static UNDO: RefCell<Option<Vec<(Kind, i32, i32)>>> = const { RefCell::new(None) };
}

/// ¿Se puede deshacer el último orden?
pub fn can_undo() -> bool { UNDO.with(|u| u.borrow().is_some()) }

/// Un cambio a mano (arrastrar, cambiar de tamaño, poner o quitar): ya no hay orden que deshacer.
pub(crate) fn forget() { UNDO.with(|u| *u.borrow_mut() = None); }

/// Vuelve a la disposición de antes del último orden.
pub fn undo() {
    let Some(prev) = UNDO.with(|u| u.borrow_mut().take()) else { return };
    let moves: Vec<(HWND, POINT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).filter_map(|w| {
        prev.iter().find(|p| p.0 == w.kind).map(|p| (w.hwnd, POINT { x: p.1, y: p.2 }))
    }).collect());
    move_all(moves);
    live::show(live::Hud::Arrange(2), 1600);
}

// ---------------------------------------------------------------- ordenar (Windows)
/// «Ordenar widgets» desde el menú, la Configuración o el buscador.
pub fn now() { run(true); }

/// Ordena los widgets puestos. `user`: lo pidió el usuario (avisa en la isla con la opción de deshacer).
fn run(user: bool) {
    // A mitad de un arrastre o de un cambio de tamaño con el asa, no
    let busy = DESKS.with(|d| d.borrow().iter().any(|w| w.drag.is_some_and(|d| d.2) || w.resize.is_some()));
    if busy { return; }
    let live: Vec<(HWND, Kind, RECT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| (w.hwnd, w.kind, win_rect(w.hwnd))).collect());
    if live.is_empty() { return; }
    // Monitores de los widgets (cada uno con su área de trabajo y su DPI)
    let mut mons: Vec<(isize, Mon)> = Vec::new();
    for (_, _, r) in &live {
        let (hm, mon) = monitor_of(*r);
        if !mons.iter().any(|m| m.0 == hm) { mons.push((hm, mon)); }
    }
    let mons: Vec<Mon> = mons.into_iter().map(|m| m.1).collect();
    let items: Vec<(RECT, Sz)> = live.iter().map(|(_, k, r)| (*r, sz(*k))).collect();
    let (to, ok) = plan(&mons, &items, anchor());
    let moves: Vec<(HWND, POINT)> = live.iter().zip(&to).filter(|((_, _, r), t)| r.left != t.left || r.top != t.top).map(|((h, _, _), t)| (*h, POINT { x: t.left, y: t.top })).collect();
    if !moves.is_empty() {
        UNDO.with(|u| *u.borrow_mut() = Some(live.iter().map(|(_, k, r)| (*k, r.left, r.top)).collect()));
        move_all(moves);
    }
    if !ok { live::show(live::Hud::Arrange(1), 4000); }
    else if user && can_undo() { live::show(live::Hud::Arrange(0), 5000); }
}

/// Monitor que contiene más del rectángulo: (identificador, límites, área de trabajo y escala).
fn monitor_of(r: RECT) -> (isize, Mon) {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let hm = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() { dx = 96; }
        (hm.0 as isize, Mon { bounds: mi.rcMonitor, work: mi.rcWork, s: dx as f32 / 96.0 * ZOOM })
    }
}

/// Lleva cada ventana a su esquina nueva: con el muelle y en cascada (de arriba abajo y de izquierda a
/// derecha), o directo con «Reducir movimiento» o si no se ven. Al acabar se guardan las posiciones.
fn move_all(mut moves: Vec<(HWND, POINT)>) {
    if moves.is_empty() { return; }
    moves.sort_by_key(|(_, p)| (p.y, p.x));
    let hidden = faces::AWAY.load(Ordering::Relaxed) || crate::profiles::presenting();
    if crate::card::reduced_motion() || hidden {
        for (h, p) in &moves {
            with_dw(*h, |w| { w.slide = None; w.glide = None; });
            unsafe { let _ = SetWindowPos(*h, None, p.x, p.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
        }
        save(true);
        return;
    }
    let t0 = Instant::now();
    for (i, (h, p)) in moves.into_iter().enumerate() {
        let from = win_rect(h);
        let at = t0 + Duration::from_secs_f32(STAGGER * i as f32);
        with_dw(h, |w| { w.glide = None; w.slide = Some((POINT { x: from.left, y: from.top }, p, at)); });
        unsafe { let _ = KillTimer(Some(h), TIMER_GLIDE); SetTimer(Some(h), TIMER_SLIDE, 10, None); }
    }
}

/// Fotograma del viaje de una ventana (temporizador `TIMER_SLIDE`). `true` si era suyo.
pub(crate) fn tick(hwnd: HWND, id: usize) -> bool {
    if id != TIMER_SLIDE { return false; }
    let Some((a, b, t0)) = with_dw(hwnd, |w| w.slide).flatten() else {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_SLIDE); }
        return true;
    };
    // Antes de su turno en la cascada se queda quieto
    let Some(t) = Instant::now().checked_duration_since(t0).map(|d| d.as_secs_f32()) else { return true };
    let k = spring_k(t);
    let (x, y) = (a.x + ((b.x - a.x) as f32 * k).round() as i32, a.y + ((b.y - a.y) as f32 * k).round() as i32);
    unsafe { let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    if t >= MORPH_S {
        unsafe {
            let _ = SetWindowPos(hwnd, None, b.x, b.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = KillTimer(Some(hwnd), TIMER_SLIDE);
        }
        with_dw(hwnd, |w| w.slide = None);
        // El último en llegar guarda las posiciones
        if !DESKS.with(|d| d.borrow().iter().any(|w| w.slide.is_some())) { save(true); }
    }
    true
}

// ---------------------------------------------------------------- orden automático
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn auto_fire(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { let _ = KillTimer(None, id); }
    let _ = PENDING.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
    run(false);
}

/// Programa un orden dentro de `ms` (si ya había uno pendiente, lo sustituye).
fn schedule(ms: u32) {
    unsafe {
        let old = PENDING.swap(0, Ordering::Relaxed);
        if old != 0 { let _ = KillTimer(None, old); }
        let id = SetTimer(None, 0, ms, Some(auto_fire));
        PENDING.store(id, Ordering::Relaxed);
    }
}

/// Tras poner, quitar o cambiar de tamaño un widget: se reordena si está activado «Ordenar solos».
pub(crate) fn after_change() {
    forget();
    if auto_on() && !env_test() { schedule(AUTO_MS); }
}

/// Prueba visual (`MACBAR_ARRANGE`): ordena a los 2 s de arrancar.
pub(crate) fn env_start() { if env_test() { schedule(2000); } }

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, w: i32, h: i32) -> RECT { RECT { left: l, top: t, right: l + w, bottom: t + h } }
    /// Un widget de tamaño `z` con la esquina en (x, y) a escala `s` (como lo crea `place`).
    fn wid(x: i32, y: i32, z: Sz, s: f32) -> (RECT, Sz) { let (w, h) = z.dims(); (r(x, y, (w * s) as i32, (h * s) as i32), z) }

    /// Comprobaciones comunes: sin solapes, dentro del área con margen, medidas intactas y en la rejilla.
    fn check(wa: RECT, s: f32, items: &[(RECT, Sz)], out: &[RECT], grid: bool) {
        assert_eq!(items.len(), out.len());
        let m = (MARGIN * s).round() as i32;
        for (i, a) in out.iter().enumerate() {
            assert_eq!((a.right - a.left, a.bottom - a.top), (items[i].0.right - items[i].0.left, items[i].0.bottom - items[i].0.top), "medidas de {i}");
            assert!(a.left >= wa.left + m && a.right <= wa.right - m && a.top >= wa.top + m && a.bottom <= wa.bottom - m, "{i} fuera: {a:?}");
            for (j, b) in out.iter().enumerate().skip(i + 1) { assert!(!overlaps(a, b), "{i} pisa a {j}: {a:?} {b:?}"); }
        }
        if grid {
            let pitch = (CELL + CELL_GAP) * s;
            let tops: Vec<i32> = out.iter().map(|a| a.top).collect();
            let y0 = *tops.iter().min().unwrap();
            assert_eq!(y0, wa.top + m, "arriba del todo");
            for a in out { let k = (a.top - y0) as f32 / pitch; assert!((k - k.round()).abs() * pitch <= 1.0, "fila fuera de la rejilla: {a:?}"); }
            let x0 = out.iter().map(|a| a.left).min().unwrap();
            for a in out { let k = (a.left - x0) as f32 / pitch; assert!((k - k.round()).abs() * pitch <= 1.0, "columna fuera de la rejilla: {a:?}"); }
        }
    }

    fn mezcla(s: f32) -> Vec<(RECT, Sz)> {
        // Repartidos a lo loco y pisándose (como si vinieran de otra resolución)
        vec![wid(900, 300, Sz::Extragrande, s), wid(100, 100, Sz::Grande, s), wid(1200, 80, Sz::Mediano, s), wid(140, 140, Sz::Pequeno, s), wid(600, 500, Sz::Columna, s), wid(1500, 700, Sz::Alto, s)]
    }

    #[test]
    fn empaqueta_sin_huecos_y_compacto() {
        // 4×2 + 2×3 + 2×2 + 2×1 + 1×2 + 1×1 = 23 celdas en un bloque de 4×6 = 24
        let items = [(4, 2), (2, 3), (2, 2), (2, 1), (1, 2), (1, 1)];
        let p = pack(&items, 11, 6).unwrap();
        let bw = p.iter().zip(&items).map(|(p, s)| p.0 + s.0).max().unwrap();
        let bh = p.iter().zip(&items).map(|(p, s)| p.1 + s.1).max().unwrap();
        assert!(bw * bh <= 24, "bloque {bw}×{bh}");
        // Sin solapes en celdas
        let mut occ = std::collections::HashSet::new();
        for (p, s) in p.iter().zip(&items) { for dx in 0..s.0 { for dy in 0..s.1 { assert!(occ.insert((p.0 + dx, p.1 + dy))); } } }
        // Iguales: bloque perfecto, y el más estrecho a igualdad de área
        let p = pack(&[(2, 2), (2, 2), (2, 2), (2, 2)], 10, 6).unwrap();
        let bw = p.iter().map(|p| p.0 + 2).max().unwrap();
        assert_eq!(bw, 4);
        assert!(pack(&[(5, 1)], 4, 3).is_none());
        assert_eq!(pack(&[], 4, 3), Some(vec![]));
    }

    #[test]
    fn determinista_y_por_tamano() {
        let items = [(1, 1), (4, 2), (1, 1), (2, 2)];
        let a = pack(&items, 10, 5).unwrap();
        assert_eq!(a, pack(&items, 10, 5).unwrap());
        // El más grande va primero, arriba a la izquierda
        assert_eq!(a[1], (0, 0));
    }

    #[test]
    fn anclajes() {
        let s = 1.5 * ZOOM;
        let wa = r(0, 60, 2560, 1380);
        let items = mezcla(s);
        let (l, ok) = layout(wa, s, &items, Anchor::Left);
        assert!(ok);
        check(wa, s, &items, &l, true);
        let m = (MARGIN * s).round() as i32;
        assert_eq!(l.iter().map(|a| a.left).min().unwrap(), wa.left + m);
        let (rr, ok) = layout(wa, s, &items, Anchor::Right);
        assert!(ok);
        check(wa, s, &items, &rr, true);
        assert!((rr.iter().map(|a| a.right).max().unwrap() - (wa.right - m)).abs() <= 1);
        let (c, ok) = layout(wa, s, &items, Anchor::Center);
        assert!(ok);
        check(wa, s, &items, &c, true);
        let (cl, cr) = (c.iter().map(|a| a.left).min().unwrap(), c.iter().map(|a| a.right).max().unwrap());
        assert!(((cl - wa.left) - (wa.right - cr)).abs() <= 2, "centrado: {cl} {cr}");
        // Derecha = izquierda en espejo (mismo bloque)
        let wl = l.iter().map(|a| a.right).max().unwrap() - l.iter().map(|a| a.left).min().unwrap();
        let wr = rr.iter().map(|a| a.right).max().unwrap() - rr.iter().map(|a| a.left).min().unwrap();
        assert!((wl - wr).abs() <= 1);
        // Determinista
        assert_eq!(layout(wa, s, &items, Anchor::Left).0, l);
        // Ordenar lo ya ordenado no mueve nada
        let again: Vec<(RECT, Sz)> = l.iter().zip(&items).map(|(a, i)| (*a, i.1)).collect();
        assert_eq!(layout(wa, s, &again, Anchor::Left).0, l);
    }

    #[test]
    fn varias_escalas() {
        for (s, wa) in [(1.0 * ZOOM, r(0, 0, 1920, 1040)), (1.25 * ZOOM, r(0, 48, 1920, 1032)), (2.0 * ZOOM, r(0, 0, 3840, 2100))] {
            let items = mezcla(s);
            for a in Anchor::ALL { let (o, ok) = layout(wa, s, &items, a); assert!(ok, "{s} {a:?}"); check(wa, s, &items, &o, true); }
        }
    }

    #[test]
    fn si_no_caben_todos() {
        // Pantalla pequeña: 1280×720 al 100 % (6 columnas × 3 filas de celdas)
        let s = ZOOM;
        let wa = r(0, 40, 1280, 680);
        let items = vec![wid(10, 50, Sz::Extragrande, s), wid(700, 50, Sz::Columna, s), wid(10, 400, Sz::Extragrande, s), wid(900, 400, Sz::Grande, s), wid(1100, 500, Sz::Pequeno, s)];
        let (o, ok) = layout(wa, s, &items, Anchor::Left);
        // Nadie sale del área de trabajo; si dice que caben, nadie se pisa
        for (i, a) in o.iter().enumerate() {
            assert!(a.left >= wa.left && a.right <= wa.right && a.top >= wa.top && a.bottom <= wa.bottom, "{i} fuera");
            if ok { for b in o.iter().skip(i + 1) { assert!(!overlaps(a, b)); } }
        }
        // Los de la rejilla (el primero de cada fila de lectura y el pequeño) nunca se pisan entre sí
        for (i, j) in [(0, 1), (0, 4), (1, 4)] { assert!(!overlaps(&o[i], &o[j]), "{i} pisa a {j}"); }
        // Con sitio de sobra, el que no entra en la rejilla va a un hueco libre sin pisar a nadie
        // (rejilla de 2×1 celdas y casi una columna más de sitio a la derecha)
        let wa2 = r(0, 40, 520, 248);
        let items2 = vec![wid(10, 50, Sz::Pequeno, s), wid(200, 50, Sz::Pequeno, s), wid(400, 50, Sz::Pequeno, s)];
        let (o2, ok2) = layout(wa2, s, &items2, Anchor::Left);
        assert!(ok2);
        for (i, a) in o2.iter().enumerate() {
            assert!(a.left >= wa2.left && a.right <= wa2.right && a.top >= wa2.top && a.bottom <= wa2.bottom, "{i} fuera");
            for b in o2.iter().skip(i + 1) { assert!(!overlaps(a, b), "{i}"); }
        }
        // Prioridad por orden de lectura: el primero (arriba a la izquierda) entra en la rejilla
        let m = (MARGIN * s).round() as i32;
        assert_eq!((o[0].left, o[0].top), (wa.left + m, wa.top + m));
        // Imposible: más widgets grandes que pantalla → se avisa
        let items: Vec<(RECT, Sz)> = (0..6).map(|i| wid(10 + i * 5, 50, Sz::Extragrande, s)).collect();
        let (o, ok) = layout(wa, s, &items, Anchor::Left);
        assert!(!ok);
        assert_eq!(o.len(), 6);
    }

    #[test]
    fn eleccion_por_prioridad() {
        // Rejilla 4×2: caben 4×1 + 2×1 + 2×1, o 4×2 solo. Prioridad: 2×1, 4×2, 4×1 → entra 2×1 y 4×1
        let items = [(4, 2), (4, 1), (2, 1)];
        let (ch, cells) = choose(&items, &[2, 0, 1], 4, 2);
        assert_eq!(ch, vec![2, 1]);
        assert_eq!(cells.len(), 2);
    }

    #[test]
    fn varios_monitores() {
        let s1 = ZOOM;
        let s2 = 1.5 * ZOOM;
        let mons = [Mon { bounds: r(0, 0, 1920, 1080), work: r(0, 40, 1920, 992), s: s1 }, Mon { bounds: r(1920, -200, 2560, 1440), work: r(1920, -200, 2560, 1392), s: s2 }];
        let items = vec![wid(100, 100, Sz::Grande, s1), wid(2500, 300, Sz::Extragrande, s2), wid(800, 600, Sz::Mediano, s1), wid(3000, 900, Sz::Pequeno, s2), wid(1700, 900, Sz::Alto, s1)];
        let (o, ok) = plan(&mons, &items, Anchor::Left);
        assert!(ok);
        // Cada uno sigue en su monitor y cada monitor está ordenado en su rejilla
        for (k, mon) in mons.iter().enumerate() {
            let idx: Vec<usize> = (0..items.len()).filter(|&i| { let c = (items[i].0.left + items[i].0.right) / 2; (c >= 1920) == (k == 1) }).collect();
            assert_eq!(idx.len(), if k == 0 { 3 } else { 2 });
            let sub: Vec<(RECT, Sz)> = idx.iter().map(|&i| items[i]).collect();
            let outs: Vec<RECT> = idx.iter().map(|&i| o[i]).collect();
            check(mon.work, mon.s, &sub, &outs, true);
        }
    }

    #[test]
    fn claves_del_anclaje() {
        for a in Anchor::ALL { assert_eq!(Anchor::from_key(a.key()), Some(a)); }
        assert_eq!(Anchor::from_key(" Centrado "), Some(Anchor::Center));
        assert_eq!(Anchor::from_key("abajo"), None);
    }
}
