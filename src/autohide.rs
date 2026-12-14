//! Bar auto-hide: no reserved space; the bar slides out and returns when the mouse rests on its edge,
//! or while something of its own is open (panel, menu, card or an island notice).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Instant;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::sys;

/// Per-bar timer while the option is on.
pub const TIMER: usize = 17;
/// Idle mouse polling and slide step intervals (ms).
const SLOW: u32 = 80;
const FAST: u32 = 15;
/// Slide duration (s); edge dwell before showing, so reaching for a maximized window's tabs doesn't
/// pop it (s); and linger after the mouse leaves (s).
const DURATION: f32 = 0.20;
const SHOW_DELAY: f32 = 0.18;
const HIDE_DELAY: f32 = 0.60;

static ON: AtomicU8 = AtomicU8::new(2);

pub fn enabled() -> bool {
    match ON.load(Ordering::Relaxed) {
        2 => { let on = sys::config_value("barra_ocultar").is_some_and(|v| v.eq_ignore_ascii_case("si")); ON.store(on as u8, Ordering::Relaxed); on }
        v => v == 1,
    }
}

pub fn set(on: bool) {
    ON.store(on as u8, Ordering::Relaxed);
    sys::set_config_value("barra_ocultar", if on { "si" } else { "no" });
}

struct State {
    /// 1 = shown, 0 = fully hidden.
    f: f32,
    /// Since when the mouse has been on the edge (hidden) or off the bar (shown).
    edge: Option<Instant>,
    away: Option<Instant>,
    last: Instant,
    fast: bool,
}

thread_local! { static STATE: RefCell<HashMap<isize, State>> = RefCell::new(HashMap::new()); }

/// How much of the bar shows (1 if the option is off).
pub fn visible(hwnd: HWND) -> f32 {
    if !enabled() { return 1.0; }
    STATE.with(|e| e.borrow().get(&(hwnd.0 as isize)).map(|e| e.f).unwrap_or(1.0))
}

/// Pixels of a bar of height `h` that are off screen.
pub fn hidden_px(f: f32, h: i32) -> i32 {
    let k = f.clamp(0.0, 1.0);
    let smooth = k * k * (3.0 - 2.0 * k);
    ((1.0 - smooth) * h as f32).round() as i32
}

/// Places the bar on its edge with its current hidden amount. `h` is its height in pixels.
pub fn place(hwnd: HWND, h: i32, with_size: bool) {
    let pm = crate::displays::of_window(hwnd);
    let off = hidden_px(visible(hwnd), h);
    let y = if crate::bar_bottom() { pm.rc.bottom - h + off } else { pm.rc.top - off };
    unsafe {
        if with_size { let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), pm.rc.left, y, pm.width(), h, SWP_NOACTIVATE); }
        else { let _ = SetWindowPos(hwnd, None, pm.rc.left, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
    }
}

/// Starts or stops a bar's timer according to the option.
pub fn start(hwnd: HWND) {
    unsafe {
        if enabled() {
            let now = Instant::now();
            STATE.with(|e| { e.borrow_mut().insert(hwnd.0 as isize, State { f: 1.0, edge: None, away: Some(now), last: now, fast: false }); });
            SetTimer(Some(hwnd), TIMER, SLOW, None);
        } else {
            let _ = KillTimer(Some(hwnd), TIMER);
            STATE.with(|e| { e.borrow_mut().remove(&(hwnd.0 as isize)); });
        }
    }
}

/// A bar closing (its display was disconnected).
pub fn forget(hwnd: HWND) { STATE.with(|e| { e.borrow_mut().remove(&(hwnd.0 as isize)); }); }

/// Is something of the bar's open that must not lose it?
fn busy() -> bool {
    crate::popup::open_kind().is_some() || crate::card::is_open() || crate::popmenu::running() || crate::live::current().is_some()
}

/// Should the bar be shown? `p` is the mouse; `f`, how much it shows now.
pub fn mouse_wants_it(p: (i32, i32), rc: (i32, i32, i32, i32), h: i32, bottom: bool, f: f32) -> bool {
    let (l, t, r, b) = rc;
    if p.0 < l || p.0 >= r || p.1 < t || p.1 >= b { return false; }
    // Hidden: only the edge row. Shown: the whole bar plus a margin.
    let reach = if f > 0.0 { hidden_px(1.0 - f, h).max(1) + 6 } else { 2 };
    if bottom { p.1 >= b - reach } else { p.1 < t + reach }
}

pub fn tick(hwnd: HWND, h: i32) {
    unsafe {
        if !enabled() { let _ = KillTimer(Some(hwnd), TIMER); return; }
        if !IsWindowVisible(hwnd).as_bool() { return; }
        let pm = crate::displays::of_window(hwnd);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let now = Instant::now();
        let busy = busy();
        let reduced = crate::deskv3::reduced();
        let change = STATE.with(|e| {
            let mut e = e.borrow_mut();
            let st = e.entry(hwnd.0 as isize).or_insert(State { f: 1.0, edge: None, away: Some(now), last: now, fast: false });
            let dt = crate::card::step(now.duration_since(st.last).as_secs_f32().min(0.1));
            st.last = now;
            let asks = mouse_wants_it((p.x, p.y), (pm.rc.left, pm.rc.top, pm.rc.right, pm.rc.bottom), h, crate::bar_bottom(), st.f);
            let wants = if busy { st.edge = None; st.away = None; true }
                else if asks {
                    st.away = None;
                    // Already peeking: no wait. Fully hidden: dwell on the edge first.
                    st.f > 0.0 || st.edge.get_or_insert(now).elapsed().as_secs_f32() >= SHOW_DELAY
                } else {
                    st.edge = None;
                    st.f > 0.0 && st.away.get_or_insert(now).elapsed().as_secs_f32() < HIDE_DELAY
                };
            let target = if wants { 1.0 } else { 0.0 };
            let before = st.f;
            if reduced { st.f = target; } else if st.f < target { st.f = (st.f + dt / DURATION).min(1.0); } else if st.f > target { st.f = (st.f - dt / DURATION).max(0.0); }
            let moving = st.f != target;
            let fast = moving || (asks && st.f == 0.0);
            let pace_changed = fast != st.fast;
            st.fast = fast;
            (st.f != before, pace_changed.then_some(fast))
        });
        if let Some(fast) = change.1 { SetTimer(Some(hwnd), TIMER, if fast { FAST } else { SLOW }, None); }
        if change.0 { place(hwnd, h, false); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_bar_only_shows_from_its_own_display_edge() {
        let rc = (0, 0, 1920, 1080);
        assert!(mouse_wants_it((500, 0), rc, 60, false, 0.0));
        assert!(!mouse_wants_it((500, 8), rc, 60, false, 0.0));
        assert!(mouse_wants_it((500, 62), rc, 60, false, 1.0));
        assert!(!mouse_wants_it((500, 80), rc, 60, false, 1.0));
        assert!(mouse_wants_it((500, 1079), rc, 60, true, 0.0));
        assert!(!mouse_wants_it((500, 1000), rc, 60, true, 0.0));
        assert!(!mouse_wants_it((2000, 0), rc, 60, false, 0.0));
        assert!(!mouse_wants_it((500, -1), rc, 60, false, 1.0));
        assert_eq!(hidden_px(0.0, 60), 60);
        assert_eq!(hidden_px(1.0, 60), 0);
    }
}
