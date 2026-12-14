//! "Arrange widgets": places every widget, keeping its size, on the 170 DIP grid (20 DIP gap) of its
//! monitor's work area, without overlaps. Packing lives in `pack.rs`; the preview in `preview.rs`.
//!
//! Visual test: `MACBAR_ARRANGE=izquierda,mitad` arranges 2 s after start without writing widgets.ini;
//! `MACBAR_ARRANGE_PREVIEW=1` shows the preview instead (`MACBAR_ARRANGE_ALT=n` picks option n).

use super::*;

mod pack;
mod preview;
/// Dropping a widget onto another: swap or minimal rearrangement (pure).
mod swap;
/// Widget profiles (full saved layouts).
pub mod perfiles;
pub use pack::{Anchor, Zone, Opts};
pub(crate) use pack::{It, Mon, plan};

/// Cascade delay between widgets (s).
const STAGGER: f32 = 0.03;
const TIMER_SLIDE: usize = 7;
/// Auto-arrange delay: lets the widget's enter, exit or resize animation finish.
const AUTO_MS: u32 = 720;
/// Delay after a display change (Windows sends several notifications and moves windows around).
const SCREENS_MS: u32 = 1500;

/// Chosen anchor and zone (`MACBAR_ARRANGE` wins during the visual test).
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

/// Auto-arrange when a widget is added, removed or resized (off by default).
pub fn auto_on() -> bool { ini_value("orden_solo").is_some_and(|v| v == "1") }
pub fn toggle_auto() { set_ini_value("orden_solo", if auto_on() { "0" } else { "1" }); }

/// Snap to the grid while moving by hand (on by default).
pub fn snap_on() -> bool { ini_value("iman_rejilla").is_none_or(|v| v != "0") }
pub fn toggle_snap() { set_ini_value("iman_rejilla", if snap_on() { "0" } else { "1" }); }

/// Pinned widgets stay put when arranging.
pub fn pinned(k: Kind) -> bool { ini_value(&format!("fijo_{}", k.key())).is_some_and(|v| v == "1") }
pub fn toggle_pin(k: Kind) { set_ini_value(&format!("fijo_{}", k.key()), if pinned(k) { "0" } else { "1" }); }
/// Locked: can't be dragged or resized by hand (and counts as pinned when arranging).
pub fn locked(k: Kind) -> bool { ini_value(&format!("bloqueado_{}", k.key())).is_some_and(|v| v == "1") }
pub fn toggle_lock(k: Kind) { set_ini_value(&format!("bloqueado_{}", k.key()), if locked(k) { "0" } else { "1" }); }

/// Visual test running: widgets.ini is not written (see `ini_write`).
pub(crate) fn env_test() -> bool {
    std::env::var_os("MACBAR_ARRANGE").is_some() || env_preview() || std::env::var_os("MACBAR_DRAGTEST").is_some() || std::env::var_os("MACBAR_WPROFILE").is_some()
}
fn env_preview() -> bool { std::env::var("MACBAR_ARRANGE_PREVIEW").is_ok_and(|v| v.trim() == "1") }
fn env_alt() -> usize { std::env::var("MACBAR_ARRANGE_ALT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0) }

/// What can be undone: positions before an arrange or a drop, or the full layout before a profile.
pub(crate) enum Undo { Moves(Vec<(Kind, i32, i32)>), Full(Vec<perfiles::Target>) }

thread_local! {
    /// State before the last arrange, until the next manual change.
    static UNDO: RefCell<Option<Undo>> = const { RefCell::new(None) };
}

pub fn can_undo() -> bool { UNDO.with(|u| u.borrow().is_some()) }

/// A manual change (drag, resize, add or remove) drops the pending undo.
pub(crate) fn forget() { UNDO.with(|u| *u.borrow_mut() = None); }

/// Restores the layout from before the last arrange (or the last profile).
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

/// Input for arranging: live widgets (window, kind, rect), their monitors and the `pack` items.
pub(crate) struct Scene { pub live: Vec<(HWND, Kind, RECT)>, pub mons: Vec<Mon>, pub items: Vec<It> }

/// Current scene (`None` with no widgets or mid-drag / mid-resize).
pub(crate) fn scene() -> Option<Scene> {
    let busy = DESKS.with(|d| d.borrow().iter().any(|w| w.drag.is_some_and(|d| d.2) || w.resize.is_some()));
    if busy { return None; }
    let live: Vec<(HWND, Kind, RECT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| (w.hwnd, w.kind, win_rect(w.hwnd))).collect());
    if live.is_empty() { return None; }
    let mut mons: Vec<(isize, Mon)> = Vec::new();
    for (_, _, r) in &live {
        let (hm, mon) = monitor_of(*r);
        if !mons.iter().any(|m| m.0 == hm) { mons.push((hm, mon)); }
    }
    let mons: Vec<Mon> = mons.into_iter().map(|m| m.1).collect();
    let items: Vec<It> = live.iter().map(|(_, k, r)| It { r: *r, sz: sz(*k), pin: pinned(*k) || locked(*k) }).collect();
    Some(Scene { live, mons, items })
}

/// From the menu or Settings: preview first.
pub fn now() { preview::open(opts(), 0); }

/// Direct arrange (search box).
pub fn now_direct() { run(true); }

pub(crate) fn cancel_preview() { preview::close(); }

/// `user`: requested by the user (shows the island notice with undo).
fn run(user: bool) {
    let Some(sc) = scene() else { return };
    let (to, ok, _) = pack::plan(&sc.mons, &sc.items, opts(), 0);
    apply(&sc.live, &to, ok, user);
}

/// Moves each widget to its new rect (saving the previous layout for undo) and notifies.
pub(crate) fn apply(live: &[(HWND, Kind, RECT)], to: &[RECT], ok: bool, user: bool) {
    let moves: Vec<(HWND, POINT)> = live.iter().zip(to).filter(|((_, _, r), t)| r.left != t.left || r.top != t.top).map(|((h, _, _), t)| (*h, POINT { x: t.left, y: t.top })).collect();
    if !moves.is_empty() {
        UNDO.with(|u| *u.borrow_mut() = Some(Undo::Moves(live.iter().map(|(_, k, r)| (*k, r.left, r.top)).collect())));
        move_all(moves);
    }
    if !ok { live::show(live::Hud::Arrange(1), 4000); }
    else if user && can_undo() { live::show(live::Hud::Arrange(0), 5000); }
}

/// Monitor holding most of the rect: (handle, bounds, work area and scale).
fn monitor_of(r: RECT) -> (isize, Mon) {
    unsafe {
        let hm = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let (mon, _) = mon_info(hm);
        (hm.0 as isize, mon)
    }
}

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

/// All connected monitors with their DPI.
fn monitors() -> Vec<(Mon, u32)> {
    unsafe extern "system" fn each(hm: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        unsafe { (*(lp.0 as *mut Vec<HMONITOR>)).push(hm); }
        true.into()
    }
    let mut v: Vec<HMONITOR> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)); }
    v.into_iter().map(mon_info).collect()
}

/// Springs each window to its new corner in a top-to-bottom cascade, or jumps there with reduced
/// motion or when hidden. Positions are saved when the last one lands.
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

/// One frame of a window's slide (`TIMER_SLIDE`). Returns `true` if the timer was ours.
pub(crate) fn tick(hwnd: HWND, id: usize) -> bool {
    if id != TIMER_SLIDE { return false; }
    let Some((a, b, t0)) = with_dw(hwnd, |w| w.slide).flatten() else {
        unsafe { let _ = KillTimer(Some(hwnd), TIMER_SLIDE); }
        return true;
    };
    // Waits until its turn in the cascade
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
        // The last to land saves; positions during a drag are provisional
        if !dragging() && !DESKS.with(|d| d.borrow().iter().any(|w| w.slide.is_some())) { save(true); }
    }
    true
}

/// A widget drag in progress: everyone's start state, the current plan and each one's goal.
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

/// Drag timer (polls Esc: the widget has no keyboard focus).
pub(crate) const TIMER_DRAGESC: usize = 8;

/// While dragging, the other widgets' positions are provisional.
pub(crate) fn dragging() -> bool { LIVE.with(|l| l.borrow().is_some()) }

/// Springs a window from where it is now (jumps with reduced motion).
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

/// `hwnd` is being dragged (already at its new spot): if it clearly covers another, the rest move
/// aside live. Returns where it would land if dropped now (for the guide).
pub(crate) fn drag_move(hwnd: HWND) -> Option<RECT> {
    if !LIVE.with(|l| l.borrow().as_ref().is_some_and(|x| x.hwnd == hwnd)) {
        // On start: everyone's rect (sliding ones at their target) and the dragged one's origin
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

/// Drop: with a plan, the rest settle, undo is armed and the dragged widget's spot is returned;
/// without one, `None` (normal drop).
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

/// Esc mid-drag: the others go back (`desk` returns the dragged one).
pub(crate) fn drag_cancel(hwnd: HWND) {
    let Some(lv) = LIVE.with(|l| l.borrow_mut().take()) else { return };
    unsafe { let _ = KillTimer(Some(hwnd), TIMER_DRAGESC); }
    for (i, (h, _, it)) in lv.all.iter().enumerate() {
        if i == lv.drag { continue; }
        let r = win_rect(*h);
        if (r.left, r.top) != (it.r.left, it.r.top) || with_dw(*h, |w| w.slide.is_some()).unwrap_or(false) { slide_to(*h, POINT { x: it.r.left, y: it.r.top }); }
    }
}

/// Visual test (`MACBAR_DRAGTEST=tiempo>musica`): drags the first onto the second's center in 0.8 s,
/// holds 2.4 s and drops. Doesn't write widgets.ini.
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
    /// Test drag: window, from, to and start time.
    static DT: RefCell<Option<(HWND, POINT, POINT, Instant)>> = const { RefCell::new(None) };
}

/// Nearest grid corner for a widget dropped (or dragged) at `r` in work area `wa` at scale `s`, among
/// `others`. Always snaps, so gaps to neighbours always match the grid (see `pack::snap_near`).
pub(crate) fn grid_spot(wa: RECT, s: f32, r: RECT, others: &[RECT]) -> (i32, i32) { pack::snap_near(wa, s, r, others) }

static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

unsafe extern "system" fn auto_fire(_: HWND, _: u32, id: usize, _: u32) {
    unsafe { let _ = KillTimer(None, id); }
    let _ = PENDING.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed);
    // Visual tests wait for this marker to start timing
    if env_test() { let _ = std::fs::write(std::env::temp_dir().join("glassbar_autofire.txt"), "1"); }
    if env_test() && START_TEST.swap(false, Ordering::Relaxed) {
        if std::env::var_os("MACBAR_DRAGTEST").is_some() { drag_test_start(); }
        else if perfiles::env_spec().is_some() { perfiles::env_fire(); }
        else if env_preview() { preview::open(opts(), env_alt()); } else { run(true); }
        return;
    }
    run(false);
}

static START_TEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Schedules an arrange in `ms`, replacing any pending one.
fn schedule(ms: u32) {
    unsafe {
        let old = PENDING.swap(0, Ordering::Relaxed);
        if old != 0 { let _ = KillTimer(None, old); }
        let id = SetTimer(None, 0, ms, Some(auto_fire));
        PENDING.store(id, Ordering::Relaxed);
    }
}

/// After adding, removing or resizing a widget: re-arranges if auto-arrange is on.
pub(crate) fn after_change() {
    forget();
    preview::close();
    if auto_on() && !env_test() { schedule(AUTO_MS); }
}

/// Visual test: arranges or shows the preview 2 s after start.
pub(crate) fn env_start() { if env_test() { START_TEST.store(true, Ordering::Relaxed); schedule(2000); } }

static SCREENS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Resolution, DPI, monitors or work area changed: debounced, since Windows sends one notice per window.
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

/// Key of the current monitor configuration.
fn screens_now() -> String {
    let m = monitors();
    pack::screens_key(&m.iter().map(|(m, d)| (m.bounds, *d)).collect::<Vec<_>>())
}

/// For `save`: the layout entry (key, value) for this monitor setup; `None` mid display change,
/// when windows aren't settled yet.
pub(crate) fn screens_entry() -> Option<(String, String)> {
    if SCREENS.load(Ordering::Relaxed) != 0 { return None; }
    let v: Vec<(&str, i32, i32)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| { let r = win_rect(w.hwnd); (w.kind.key(), r.left, r.top) }).collect());
    if v.is_empty() { return None; }
    Some((format!("pantallas_{}", screens_now()), pack::layout_to_str(&v)))
}

/// After a display change: restore the remembered layout for this setup (if any) and rescue widgets
/// that fall off or overlap; with none remembered and auto-arrange on, re-arrange.
fn on_screens() {
    // Something is moving: try again a bit later
    if DESKS.with(|d| d.borrow().iter().any(|w| w.slide.is_some() || w.glide.is_some() || w.drag.is_some() || w.resize.is_some() || w.morph.is_some())) { screens_changed(); return; }
    preview::close();
    let Some(sc) = scene() else { return };
    let mons: Vec<Mon> = monitors().into_iter().map(|m| m.0).collect();
    // Visual tests don't write widgets.ini, so a stored layout would predate the test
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
