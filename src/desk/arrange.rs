//! «Ordenar widgets»: coloca todos los widgets puestos, con SU tamaño (nunca lo cambia), en la rejilla de
//! celdas de 170 DIP y 20 de hueco del área de trabajo del monitor donde está cada uno (cada monitor por
//! separado), sin solapes y bien encajados. El empaquetado (puro, con pruebas) está en `pack.rs`; la
//! vista previa con alternativas, en `preview.rs`.
//!
//! - Opciones: anclaje (`orden_anclaje`: ocho esquinas y lados más el centro), zona (`orden_zona`: lo
//!   justo, un tercio, la mitad o toda la pantalla), «Ordenar solos» (`orden_solo`) e imán a la rejilla
//!   al mover a mano (`iman_rejilla`, encendido por defecto).
//! - Fijados (`fijo_<clave> = 1`): no se mueven al ordenar; los demás se colocan alrededor.
//! - Bloqueados (`bloqueado_<clave> = 1`): además, ni se arrastran ni cambian de tamaño a mano.
//! - Desde el menú y la Configuración se ve antes una vista previa (contornos y una barra con «Aplicar»,
//!   «Otra opción», anclaje, zona y «Cancelar»); desde el buscador y con «Ordenar solos», directo.
//! - Cada widget viaja a su sitio con el mismo muelle del cambio de tamaño, en cascada de 30 ms (directo
//!   con «Reducir movimiento»), y al llegar el último se guardan las posiciones. La disposición anterior
//!   se guarda para «Deshacer orden» hasta el siguiente cambio a mano.
//! - Cambios de pantalla (resolución, DPI, monitores, barra de tareas): se recuerda la disposición de
//!   cada configuración de monitores (`pantallas_<clave>`) y se restaura al volver a ella; si no hay, con
//!   «Ordenar solos» se reordena y si no solo se meten dentro (sin solapes) los que se salen o se pisan.
//!
//! Prueba visual: `MACBAR_ARRANGE=izquierda,mitad` ordena a los 2 s de arrancar sin escribir widgets.ini;
//! con `MACBAR_ARRANGE_PREVIEW=1` enseña la vista previa en vez de ordenar (y `MACBAR_ARRANGE_ALT=n`
//! elige la opción n).

use super::*;

mod pack;
mod preview;
/// Soltar un widget encima de otro: intercambio o reacomodo mínimo (puro).
mod swap;
/// Perfiles de widgets (disposiciones completas guardadas).
pub mod perfiles;
pub use pack::{Anchor, Zone, Opts};
pub(crate) use pack::{It, Mon, plan};

/// Cascada entre widgets al moverse (s).
const STAGGER: f32 = 0.03;
const TIMER_SLIDE: usize = 7;
/// Retraso del orden automático: deja acabar la entrada, la salida o el cambio de tamaño del widget.
const AUTO_MS: u32 = 720;
/// Retraso tras un cambio de pantalla (Windows manda varios avisos seguidos y recoloca las ventanas).
const SCREENS_MS: u32 = 1500;

// ---------------------------------------------------------------- opciones
/// Anclaje y zona elegidos (`MACBAR_ARRANGE` manda en la prueba visual).
pub fn opts() -> Opts {
    if let Ok(v) = std::env::var("MACBAR_ARRANGE") { if !v.trim().is_empty() { return Opts::parse(&v); } }
    Opts {
        anchor: ini_value("orden_anclaje").and_then(|v| Anchor::from_key(&v)).unwrap_or(Anchor::TopLeft),
        zone: ini_value("orden_zona").and_then(|v| Zone::from_key(&v)).unwrap_or(Zone::Fit),
    }
}
pub fn anchor() -> Anchor { opts().anchor }
pub fn zone() -> Zone { opts().zone }
pub fn set_anchor(a: Anchor) { set_ini_value("orden_anclaje", a.key()); }
pub fn set_zone(z: Zone) { set_ini_value("orden_zona", z.key()); }

/// «Ordenar solos»: se reordena al poner, quitar o cambiar de tamaño un widget (apagado por defecto).
pub fn auto_on() -> bool { ini_value("orden_solo").is_some_and(|v| v == "1") }
pub fn toggle_auto() { set_ini_value("orden_solo", if auto_on() { "0" } else { "1" }); }

/// «Ajustar a la rejilla al mover» (encendido por defecto).
pub fn snap_on() -> bool { ini_value("iman_rejilla").is_none_or(|v| v != "0") }
pub fn toggle_snap() { set_ini_value("iman_rejilla", if snap_on() { "0" } else { "1" }); }

/// ¿Está fijado en su sitio? (no se mueve al ordenar)
pub fn pinned(k: Kind) -> bool { ini_value(&format!("fijo_{}", k.key())).is_some_and(|v| v == "1") }
pub fn toggle_pin(k: Kind) { set_ini_value(&format!("fijo_{}", k.key()), if pinned(k) { "0" } else { "1" }); }
/// Bloqueado: no se arrastra ni cambia de tamaño a mano (y al ordenar cuenta como fijado).
pub fn locked(k: Kind) -> bool { ini_value(&format!("bloqueado_{}", k.key())).is_some_and(|v| v == "1") }
pub fn toggle_lock(k: Kind) { set_ini_value(&format!("bloqueado_{}", k.key()), if locked(k) { "0" } else { "1" }); }

/// Prueba visual (`MACBAR_ARRANGE` o `MACBAR_ARRANGE_PREVIEW`): no se escribe widgets.ini (ver `ini_write`).
pub(crate) fn env_test() -> bool {
    std::env::var_os("MACBAR_ARRANGE").is_some() || env_preview() || std::env::var_os("MACBAR_DRAGTEST").is_some() || std::env::var_os("MACBAR_WPROFILE").is_some()
}
fn env_preview() -> bool { std::env::var("MACBAR_ARRANGE_PREVIEW").is_ok_and(|v| v.trim() == "1") }
fn env_alt() -> usize { std::env::var("MACBAR_ARRANGE_ALT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0) }

// ---------------------------------------------------------------- deshacer
/// Lo que se puede deshacer: el sitio de cada uno antes de un orden o de soltar encima de otro, o la
/// disposición completa antes de aplicar un perfil.
pub(crate) enum Undo { Moves(Vec<(Kind, i32, i32)>), Full(Vec<perfiles::Target>) }

thread_local! {
    /// Lo de antes del último orden, hasta el siguiente cambio a mano.
    static UNDO: RefCell<Option<Undo>> = const { RefCell::new(None) };
}

/// ¿Se puede deshacer el último orden?
pub fn can_undo() -> bool { UNDO.with(|u| u.borrow().is_some()) }

/// Un cambio a mano (arrastrar, cambiar de tamaño, poner o quitar): ya no hay orden que deshacer.
pub(crate) fn forget() { UNDO.with(|u| *u.borrow_mut() = None); }

/// Vuelve a la disposición de antes del último orden (o del último perfil).
pub fn undo() {
    let Some(prev) = UNDO.with(|u| u.borrow_mut().take()) else { return };
    match prev {
        Undo::Moves(prev) => {
            let moves: Vec<(HWND, POINT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).filter_map(|w| {
                prev.iter().find(|p| p.0 == w.kind).map(|p| (w.hwnd, POINT { x: p.1, y: p.2 }))
            }).collect());
            move_all(moves);
        }
        Undo::Full(t) => perfiles::transition(&t, false),
    }
    live::show(live::Hud::Arrange(2), 1600);
}

// ---------------------------------------------------------------- ordenar (Windows)
/// Lo que hace falta para ordenar: los widgets puestos (ventana, clase y rectángulo), sus monitores y
/// lo que se le pasa a `pack`.
pub(crate) struct Scene { pub live: Vec<(HWND, Kind, RECT)>, pub mons: Vec<Mon>, pub items: Vec<It> }

/// La escena de ahora (`None` sin widgets o a mitad de un arrastre o de un cambio de tamaño).
pub(crate) fn scene() -> Option<Scene> {
    let busy = DESKS.with(|d| d.borrow().iter().any(|w| w.drag.is_some_and(|d| d.2) || w.resize.is_some()));
    if busy { return None; }
    let live: Vec<(HWND, Kind, RECT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| (w.hwnd, w.kind, win_rect(w.hwnd))).collect());
    if live.is_empty() { return None; }
    // Monitores de los widgets (cada uno con su área de trabajo y su DPI)
    let mut mons: Vec<(isize, Mon)> = Vec::new();
    for (_, _, r) in &live {
        let (hm, mon) = monitor_of(*r);
        if !mons.iter().any(|m| m.0 == hm) { mons.push((hm, mon)); }
    }
    let mons: Vec<Mon> = mons.into_iter().map(|m| m.1).collect();
    let items: Vec<It> = live.iter().map(|(_, k, r)| It { r: *r, sz: sz(*k), pin: pinned(*k) || locked(*k) }).collect();
    Some(Scene { live, mons, items })
}

/// «Ordenar widgets» desde el menú o la Configuración: primero la vista previa.
pub fn now() { preview::open(opts(), 0); }

/// «Ordenar widgets» directo (buscador).
pub fn now_direct() { run(true); }

/// Cierra la vista previa si estaba abierta (se empieza a arrastrar un widget, por ejemplo).
pub(crate) fn cancel_preview() { preview::close(); }

/// Ordena los widgets puestos. `user`: lo pidió el usuario (avisa en la isla con la opción de deshacer).
fn run(user: bool) {
    let Some(sc) = scene() else { return };
    let (to, ok, _) = pack::plan(&sc.mons, &sc.items, opts(), 0);
    apply(&sc.live, &to, ok, user);
}

/// Lleva cada widget a su rectángulo nuevo (guardando el orden de antes para deshacerlo) y avisa.
pub(crate) fn apply(live: &[(HWND, Kind, RECT)], to: &[RECT], ok: bool, user: bool) {
    let moves: Vec<(HWND, POINT)> = live.iter().zip(to).filter(|((_, _, r), t)| r.left != t.left || r.top != t.top).map(|((h, _, _), t)| (*h, POINT { x: t.left, y: t.top })).collect();
    if !moves.is_empty() {
        UNDO.with(|u| *u.borrow_mut() = Some(Undo::Moves(live.iter().map(|(_, k, r)| (*k, r.left, r.top)).collect())));
        move_all(moves);
    }
    if !ok { live::show(live::Hud::Arrange(1), 4000); }
    else if user && can_undo() { live::show(live::Hud::Arrange(0), 5000); }
}

/// Monitor que contiene más del rectángulo: (identificador, límites, área de trabajo y escala).
fn monitor_of(r: RECT) -> (isize, Mon) {
    unsafe {
        let hm = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let (mon, _) = mon_info(hm);
        (hm.0 as isize, mon)
    }
}

/// Datos de un monitor y su DPI.
fn mon_info(hm: HMONITOR) -> (Mon, u32) {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() { dx = 96; }
        (Mon { bounds: mi.rcMonitor, work: mi.rcWork, s: dx as f32 / 96.0 * ZOOM }, dx)
    }
}

/// Todos los monitores conectados, con su DPI.
fn monitors() -> Vec<(Mon, u32)> {
    unsafe extern "system" fn each(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        unsafe { (*(lp.0 as *mut Vec<HMONITOR>)).push(hm); }
        true.into()
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v.into_iter().map(mon_info).collect()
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
        // El último en llegar guarda las posiciones (a mitad de un arrastre son provisionales: no)
        if !dragging() && !DESKS.with(|d| d.borrow().iter().any(|w| w.slide.is_some())) { save(true); }
    }
    true
}

// ---------------------------------------------------------------- soltar encima de otro (en vivo)
/// Arrastre en curso de un widget: cómo estaban todos al empezar, el plan de ahora y adónde va cada uno.
struct Live {
    hwnd: HWND,
    all: Vec<(HWND, Kind, It)>,
    drag: usize,
    plan: Option<swap::DropPlan>,
    goal: Vec<RECT>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
}

/// Temporizador del arrastre (Esc cancela: el widget no tiene el foco del teclado).
pub(crate) const TIMER_DRAGESC: usize = 8;

/// ¿Se está arrastrando un widget? (entonces las posiciones de los demás son provisionales)
pub(crate) fn dragging() -> bool { LIVE.with(|l| l.borrow().is_some()) }

/// Lleva una ventana a su sitio con el muelle desde donde esté ahora (directo con «Reducir movimiento»).
fn slide_to(h: HWND, p: POINT) {
    if crate::card::reduced_motion() {
        with_dw(h, |w| { w.slide = None; w.glide = None; });
        unsafe { let _ = SetWindowPos(h, None, p.x, p.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
        return;
    }
    let from = win_rect(h);
    with_dw(h, |w| { w.glide = None; w.slide = Some((POINT { x: from.left, y: from.top }, p, Instant::now())); });
    unsafe { let _ = KillTimer(Some(h), TIMER_GLIDE); SetTimer(Some(h), TIMER_SLIDE, 10, None); }
}

/// El widget `hwnd` se arrastra (su ventana ya está en su sitio nuevo): si pisa claramente a otro, los
/// demás se apartan en vivo con el muelle; si deja de pisarlo, vuelven. Devuelve dónde caerá si se
/// suelta ahora (para la guía), si hay plan.
pub(crate) fn drag_move(hwnd: HWND) -> Option<RECT> {
    if !LIVE.with(|l| l.borrow().as_ref().is_some_and(|x| x.hwnd == hwnd)) {
        // Al empezar: cómo están todos (los que viajaban, en su destino) y el sitio de salida del arrastrado
        let start = with_dw(hwnd, |w| w.drag.map(|d| d.1)).flatten()?;
        let all: Vec<(HWND, Kind, It)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| {
            let mut r = win_rect(w.hwnd);
            if w.hwnd == hwnd { r = RECT { left: start.x, top: start.y, right: start.x + r.right - r.left, bottom: start.y + r.bottom - r.top }; }
            else if let Some((_, b, _)) = w.slide { r = RECT { left: b.x, top: b.y, right: b.x + r.right - r.left, bottom: b.y + r.bottom - r.top }; }
            (w.hwnd, w.kind, It { r, sz: sz(w.kind), pin: pinned(w.kind) || locked(w.kind) })
        }).collect());
        let drag = all.iter().position(|a| a.0 == hwnd)?;
        let goal = all.iter().map(|a| a.2.r).collect();
        LIVE.with(|l| *l.borrow_mut() = Some(Live { hwnd, all, drag, plan: None, goal }));
        unsafe { SetTimer(Some(hwnd), TIMER_DRAGESC, 30, None); }
    }
    let now = win_rect(hwnd);
    let (wa, s) = monitor_at((now.left + now.right) / 2, (now.top + now.bottom) / 2);
    let (moves, at) = LIVE.with(|l| {
        let mut b = l.borrow_mut();
        let lv = b.as_mut()?;
        let items: Vec<It> = lv.all.iter().map(|a| a.2).collect();
        let plan = swap::plan_drop(wa, s, &items, lv.drag, now);
        let goals: Vec<RECT> = match &plan { Some(p) => p.to.clone(), None => items.iter().map(|i| i.r).collect() };
        let moves: Vec<(HWND, POINT)> = goals.iter().enumerate().filter(|(i, g)| *i != lv.drag && **g != lv.goal[*i]).map(|(i, g)| (lv.all[i].0, POINT { x: g.left, y: g.top })).collect();
        let at = plan.as_ref().map(|p| p.to[lv.drag]);
        lv.goal = goals;
        lv.plan = plan;
        Some((moves, at))
    })?;
    for (h, p) in moves { slide_to(h, p); }
    at
}

/// Se suelta el arrastre: con plan, los demás acaban en su sitio, se puede deshacer y devuelve el sitio
/// del arrastrado; sin plan, `None` (se suelta como siempre).
pub(crate) fn drag_drop(hwnd: HWND) -> Option<RECT> {
    let lv = LIVE.with(|l| l.borrow_mut().take())?;
    unsafe { let _ = KillTimer(Some(hwnd), TIMER_DRAGESC); }
    let plan = lv.plan?;
    preview::close();
    UNDO.with(|u| *u.borrow_mut() = Some(Undo::Moves(lv.all.iter().map(|(_, k, it)| (*k, it.r.left, it.r.top)).collect())));
    for (i, (h, _, _)) in lv.all.iter().enumerate() {
        if i == lv.drag { continue; }
        let g = plan.to[i];
        let r = win_rect(*h);
        let going = with_dw(*h, |w| w.slide.map(|s| s.1)).flatten();
        if (r.left, r.top) != (g.left, g.top) && going != Some(POINT { x: g.left, y: g.top }) { slide_to(*h, POINT { x: g.left, y: g.top }); }
    }
    live::show(live::Hud::Arrange(if plan.ok { 3 } else { 1 }), if plan.ok { 5000 } else { 4000 });
    Some(plan.to[lv.drag])
}

/// Esc a mitad del arrastre: los demás vuelven a su sitio (el arrastrado lo devuelve `desk`).
pub(crate) fn drag_cancel(hwnd: HWND) {
    let Some(lv) = LIVE.with(|l| l.borrow_mut().take()) else { return };
    unsafe { let _ = KillTimer(Some(hwnd), TIMER_DRAGESC); }
    for (i, (h, _, it)) in lv.all.iter().enumerate() {
        if i == lv.drag { continue; }
        let r = win_rect(*h);
        if (r.left, r.top) != (it.r.left, it.r.top) || with_dw(*h, |w| w.slide.is_some()).unwrap_or(false) { slide_to(*h, POINT { x: it.r.left, y: it.r.top }); }
    }
}

/// Prueba visual (`MACBAR_DRAGTEST=tiempo>musica`): arrastra el primero hasta centrarlo sobre el segundo
/// en 0,8 s (como con el ratón), lo deja ahí 2,4 s y lo suelta. No escribe widgets.ini.
fn drag_test_start() {
    let Ok(spec) = std::env::var("MACBAR_DRAGTEST") else { return };
    let Some((a, b)) = spec.split_once('>') else { return };
    let find = |k: &str| DESKS.with(|d| d.borrow().iter().find(|w| w.kind.key() == k.trim() && w.dying.is_none()).map(|w| w.hwnd));
    let (Some(ha), Some(hb)) = (find(a), find(b)) else { return };
    let (ra, rb) = (win_rect(ha), win_rect(hb));
    let to = POINT { x: (rb.left + rb.right) / 2 - (ra.right - ra.left) / 2, y: (rb.top + rb.bottom) / 2 - (ra.bottom - ra.top) / 2 };
    with_dw(ha, |w| w.drag = Some((POINT::default(), POINT { x: ra.left, y: ra.top }, true)));
    DT.with(|d| *d.borrow_mut() = Some((ha, POINT { x: ra.left, y: ra.top }, to, Instant::now())));
    unsafe extern "system" fn step(_: HWND, _: u32, id: usize, _: u32) {
        let Some((h, a, b, t0)) = DT.with(|d| *d.borrow()) else { unsafe { let _ = KillTimer(None, id); } return };
        let t = t0.elapsed().as_secs_f32();
        if t >= 0.8 + 2.4 {
            unsafe { let _ = KillTimer(None, id); }
            DT.with(|d| *d.borrow_mut() = None);
            drag_release(h);
            return;
        }
        let k = popup::ease_out((t / 0.8).min(1.0));
        let (x, y) = (a.x + ((b.x - a.x) as f32 * k).round() as i32, a.y + ((b.y - a.y) as f32 * k).round() as i32);
        unsafe { let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
        drag_step(h);
    }
    unsafe { SetTimer(None, 0, 15, Some(step)); }
}

thread_local! {
    /// Arrastre de prueba: ventana, desde, hasta y cuándo empezó
    static DT: RefCell<Option<(HWND, POINT, POINT, Instant)>> = const { RefCell::new(None) };
}

// ---------------------------------------------------------------- imán al mover a mano
/// Esquina de la rejilla más cercana para un widget que se suelta (o se arrastra) con su rectángulo en
/// `r` en el área de trabajo `wa` a la escala `s`, entre los widgets `others`: siempre la rejilla, la
/// misma de «Ordenar widgets» (y, en cada eje, la del vecino más cercano: ver `pack::snap_near`), así
/// los huecos con los vecinos son siempre el de la rejilla. (Antes solo encajaba a menos de ~24 DIP de
/// un punto y, más lejos, quedaba suelto con huecos de cualquier medida.)
pub(crate) fn grid_spot(wa: RECT, s: f32, r: RECT, others: &[RECT]) -> (i32, i32) { pack::snap_near(wa, s, r, others) }

// ---------------------------------------------------------------- orden automático
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn auto_fire(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { let _ = KillTimer(None, id); }
    let _ = PENDING.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
    // (las pruebas visuales esperan a esta marca para contar los tiempos)
    if env_test() { let _ = std::fs::write(std::env::temp_dir().join("glassbar_autofire.txt"), "1"); }
    // Prueba visual: la vista previa (o el orden) a los 2 s de arrancar; o el arrastre o el perfil
    if env_test() && START_TEST.swap(false, Ordering::Relaxed) {
        if std::env::var_os("MACBAR_DRAGTEST").is_some() { drag_test_start(); }
        else if perfiles::env_spec().is_some() { perfiles::env_fire(); }
        else if env_preview() { preview::open(opts(), env_alt()); } else { run(true); }
        return;
    }
    run(false);
}

static START_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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
    preview::close();
    if auto_on() && !env_test() { schedule(AUTO_MS); }
}

/// Prueba visual (`MACBAR_ARRANGE`, `MACBAR_ARRANGE_PREVIEW`): ordena o enseña la vista previa a los 2 s.
pub(crate) fn env_start() { if env_test() { START_TEST.store(true, Ordering::Relaxed); schedule(2000); } }

// ---------------------------------------------------------------- cambios de pantalla
static SCREENS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Cambió la resolución, el DPI, los monitores o el área de trabajo: se mira en un momento (Windows
/// manda varios avisos seguidos, uno por ventana).
pub(crate) fn screens_changed() {
    unsafe extern "system" fn fire(_: HWND, _: u32, id: usize, _: u32) {
        unsafe { let _ = KillTimer(None, id); }
        if SCREENS.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() { on_screens(); }
    }
    unsafe {
        let old = SCREENS.swap(0, Ordering::Relaxed);
        if old != 0 { let _ = KillTimer(None, old); }
        let id = SetTimer(None, 0, SCREENS_MS, Some(fire));
        SCREENS.store(id, Ordering::Relaxed);
    }
}

/// Clave de la configuración de monitores de ahora.
fn screens_now() -> String {
    let m = monitors();
    pack::screens_key(&m.iter().map(|(m, d)| (m.bounds, *d)).collect::<Vec<_>>())
}

/// Para `save`: la línea con la disposición de esta configuración de monitores (clave y valor), salvo a
/// mitad de un cambio de pantalla (las ventanas aún no están en su sitio).
pub(crate) fn screens_entry() -> Option<(String, String)> {
    if SCREENS.load(Ordering::Relaxed) != 0 { return None; }
    let v: Vec<(&str, i32, i32)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| { let r = win_rect(w.hwnd); (w.kind.key(), r.left, r.top) }).collect());
    if v.is_empty() { return None; }
    Some((format!("pantallas_{}", screens_now()), pack::layout_to_str(&v)))
}

/// Tras un cambio de pantalla: la disposición recordada de esta configuración (si la hay) y, encima,
/// recolocar lo que se salga o se pise; sin recordada y con «Ordenar solos», se reordena.
fn on_screens() {
    // Con widgets en movimiento (un orden, un deslizamiento, un arrastre), se mira un poco después
    if DESKS.with(|d| d.borrow().iter().any(|w| w.slide.is_some() || w.glide.is_some() || w.drag.is_some() || w.resize.is_some() || w.morph.is_some())) { screens_changed(); return; }
    preview::close();
    let Some(sc) = scene() else { return };
    let mons: Vec<Mon> = monitors().into_iter().map(|m| m.0).collect();
    // (en las pruebas visuales widgets.ini no se escribe: lo recordado sería de antes de la prueba)
    let stored = ini_value(&format!("pantallas_{}", screens_now())).map(|v| pack::layout_from_str(&v)).filter(|v| !v.is_empty() && !env_test());
    if stored.is_none() && auto_on() { run(false); return; }
    let mut target: Vec<RECT> = sc.live.iter().map(|l| l.2).collect();
    if let Some(st) = &stored {
        for (i, (_, k, r)) in sc.live.iter().enumerate() {
            if let Some((_, x, y)) = st.iter().find(|e| e.0 == k.key()) { target[i] = RECT { left: *x, top: *y, right: x + r.right - r.left, bottom: y + r.bottom - r.top }; }
        }
    }
    let fixed = pack::rescue(&mons, &target, snap_on());
    let moves: Vec<(HWND, POINT)> = sc.live.iter().zip(&fixed).filter(|((_, _, r), t)| r.left != t.left || r.top != t.top).map(|((h, _, _), t)| (*h, POINT { x: t.left, y: t.top })).collect();
    if moves.is_empty() { save(true); return; }
    forget();
    move_all(moves);
}

