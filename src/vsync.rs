//! Frame clock paced by the display refresh (`WaitForVBlank`) for one window at a time: while woken, a
//! thread posts one message per frame (never more than one queued, so a slow UI skips frames instead of
//! piling them up); idle, it sleeps. The Dock and the Launchpad have one each; every other window shares
//! the one behind `animate`, which replaces the 8-15 ms timers (64 fps at best, out of step with the screen).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, UpdateWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) struct Clock {
    name: &'static str,
    msg: u32,
    max_fps: f64,
    want: Mutex<bool>,
    cv: Condvar,
    pending: AtomicBool,
    /// Window that gets the message, and the one whose monitor sets the pace.
    target: AtomicIsize,
    place: AtomicIsize,
    started: AtomicBool,
    /// Time between frames, and the last refresh (ns since `epoch`).
    period_ns: AtomicU64,
    vblank_ns: AtomicU64,
}

pub(crate) fn epoch() -> Instant {
    static E: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// Refreshes per frame so there are about `max_fps` at most (+1 Hz so 59.94/119.88 count as whole).
pub(crate) fn divisor(hz: f64, max_fps: f64) -> u32 { (((hz + 1.0) / max_fps).floor() as u32).max(1) }

impl Clock {
    /// `msg` is posted to the woken window once per frame, one every whole number of refreshes.
    pub const fn new(name: &'static str, msg: u32, max_fps: f64) -> Clock {
        Clock { name, msg, max_fps, want: Mutex::new(false), cv: Condvar::new(), pending: AtomicBool::new(false), target: AtomicIsize::new(0), place: AtomicIsize::new(0), started: AtomicBool::new(false), period_ns: AtomicU64::new(16_666_667), vblank_ns: AtomicU64::new(0) }
    }

    /// Frames for `h` from the next refresh on.
    pub fn wake(&'static self, h: HWND) { self.wake_for(h, h) }

    /// Frames posted to `h`, paced by the monitor showing `place`.
    fn wake_for(&'static self, h: HWND, place: HWND) {
        let changed = self.target.swap(h.0 as isize, Ordering::Relaxed) != h.0 as isize;
        self.place.store(place.0 as isize, Ordering::Relaxed);
        if !self.started.swap(true, Ordering::SeqCst) { self.start(); }
        let mut w = self.want.lock().unwrap();
        // A stale unhandled post (closed window, new target) must not block waking
        if !*w || changed { *w = true; self.pending.store(false, Ordering::Release); self.cv.notify_all(); }
    }

    /// Everything is still: the thread goes back to sleep.
    pub fn sleep(&self) { *self.want.lock().unwrap() = false; }

    /// Called when handling the message: allows the next one and returns the refresh period (s).
    pub fn took(&self) -> f32 {
        self.pending.store(false, Ordering::Release);
        self.period_ns.load(Ordering::Relaxed) as f32 / 1e9
    }

    /// When the frame being handled will be on screen (s since `epoch`): what is painted now is composed
    /// on the refresh after the one that woke the thread.
    pub fn shown_at(&self) -> f64 {
        let v = self.vblank_ns.load(Ordering::Relaxed) as f64 / 1e9;
        (if v > 0.0 { v } else { epoch().elapsed().as_secs_f64() }) + self.period_ns.load(Ordering::Relaxed) as f64 / 1e9
    }

    fn start(&'static self) {
        let _ = epoch();
        let _ = std::thread::Builder::new().name(self.name.into()).stack_size(256 * 1024).spawn(move || {
            let mut out: Option<IDXGIOutput> = None;
            let mut hz = 60.0;
            let mut checked: Option<Instant> = None;
            let mut n = 0u32;
            loop {
                {
                    let mut w = self.want.lock().unwrap();
                    if !*w {
                        while !*w { w = self.cv.wait(w).unwrap(); }
                        n = 0;
                        // The window may be on another monitor, or the refresh rate changed
                        if checked.is_none_or(|c| c.elapsed() > Duration::from_secs(1)) { checked = None; }
                    }
                }
                if checked.is_none() {
                    out = output_of(HWND(self.place.load(Ordering::Relaxed) as _));
                    hz = refresh_hz();
                    checked = Some(Instant::now());
                }
                let every = divisor(hz, self.max_fps);
                self.period_ns.store((1e9 / hz * every as f64) as u64, Ordering::Relaxed);
                // With the display off WaitForVBlank returns at once: fall back to a timed sleep
                let t = Instant::now();
                let ok = out.as_ref().is_some_and(|o| unsafe { o.WaitForVBlank().is_ok() });
                if !ok || t.elapsed() < Duration::from_micros(500) {
                    if !ok { out = None; }
                    std::thread::sleep(Duration::from_secs_f64((1.0 / hz).max(0.004)));
                }
                n = n.wrapping_add(1);
                if n % every != 0 { continue; }
                self.vblank_ns.store(epoch().elapsed().as_nanos() as u64, Ordering::Relaxed);
                if !self.pending.swap(true, Ordering::AcqRel) {
                    let h = HWND(self.target.load(Ordering::Relaxed) as _);
                    if unsafe { PostMessageW(Some(h), self.msg, WPARAM(0), LPARAM(0)) }.is_err() { self.pending.store(false, Ordering::Release); }
                }
            }
        });
    }
}

/// Frames for every animated window but the Dock and the Launchpad.
static UI: Clock = Clock::new("fotogramas", WM_UI_FRAME, 120.0);
const WM_UI_FRAME: u32 = WM_APP + 0x3C0;
/// An animation longer than this is ambient (a pulsing notice, music bars): half the frames are enough.
const LONG: Duration = Duration::from_millis(1500);
/// The UI thread (the first that animates something).
static UI_THREAD: AtomicU32 = AtomicU32::new(0);

thread_local! {
    /// Hidden window that receives the frames, created on first use.
    static PUMP: Cell<isize> = const { Cell::new(0) };
    /// (window, timer id) pairs that want frames.
    static ACTIVE: RefCell<Vec<(isize, usize)>> = const { RefCell::new(Vec::new()) };
    /// Since when each pair has been running, and its last frame.
    static RUNS: RefCell<HashMap<(isize, usize), (Instant, Instant)>> = RefCell::new(HashMap::new());
    static ODD: Cell<bool> = const { Cell::new(false) };
    static LAST: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Like `SetTimer(h, id, one frame)`: `WM_TIMER` with `id` on every frame until `stop`, then the window is
/// painted if the handler invalidated it.
pub(crate) fn animate(h: HWND, id: usize) {
    let me = unsafe { GetCurrentThreadId() };
    let owner = UI_THREAD.compare_exchange(0, me, Ordering::Relaxed, Ordering::Relaxed).unwrap_or_else(|o| o);
    let pump = if owner == 0 || owner == me { pump() } else { None };
    let Some(pump) = pump else { unsafe { SetTimer(Some(h), id, 15, None); } return };
    let key = (h.0 as isize, id);
    ACTIVE.with(|a| { let mut a = a.borrow_mut(); if !a.contains(&key) { a.push(key); } });
    UI.wake_for(pump, h);
}

/// Ends `animate`, and any plain timer with the same id.
pub(crate) fn stop(h: HWND, id: usize) {
    ACTIVE.with(|a| a.borrow_mut().retain(|k| *k != (h.0 as isize, id)));
    unsafe { let _ = KillTimer(Some(h), id); }
}

fn pump() -> Option<HWND> {
    let p = PUMP.get();
    if p != 0 { return Some(HWND(p as _)); }
    unsafe {
        let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let class = windows::core::w!("GlassbarFrames");
        let wc = WNDCLASSW { lpfnWndProc: Some(pump_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinst.into()), None).ok()?;
        PUMP.set(h.0 as isize);
        Some(h)
    }
}

unsafe extern "system" fn pump_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_UI_FRAME { run_frame(); return LRESULT(0); }
    unsafe { DefWindowProcW(h, msg, wp, lp) }
}

/// Once, when nothing has been animated for half a minute since the last animation.
pub(crate) fn just_settled() -> bool {
    let idle = LAST.get().is_some_and(|t| t.elapsed() > Duration::from_secs(30)) && ACTIVE.with(|a| a.borrow().is_empty());
    if idle { LAST.set(None); }
    idle
}

/// Is this frame skipped? Long animations get every other one (not on screens already near 60 Hz).
fn skips(running: Duration, odd: bool, period: f32) -> bool { odd && running > LONG && period < 0.011 }

fn run_frame() {
    let odd = !ODD.get();
    ODD.set(odd);
    let period = UI.period_ns.load(Ordering::Relaxed) as f32 / 1e9;
    let now = Instant::now();
    LAST.set(Some(now));
    let all = ACTIVE.with(|a| a.borrow().clone());
    let mut painted: Vec<isize> = Vec::new();
    for key in all {
        // Stopped by an earlier one in this same frame
        if !ACTIVE.with(|a| a.borrow().contains(&key)) { continue; }
        let h = HWND(key.0 as _);
        if !unsafe { IsWindow(Some(h)) }.as_bool() { ACTIVE.with(|a| a.borrow_mut().retain(|k| *k != key)); continue; }
        let running = RUNS.with(|r| {
            let mut r = r.borrow_mut();
            let e = r.entry(key).or_insert((now, now));
            if now - e.1 > Duration::from_millis(100) { e.0 = now; }
            e.1 = now;
            now - e.0
        });
        if skips(running, odd, period) { continue; }
        unsafe { SendMessageW(h, WM_TIMER, Some(WPARAM(key.1)), None); }
        if !painted.contains(&key.0) { painted.push(key.0); }
    }
    // Once per window, even with two animations on it
    for h in painted { unsafe { if IsWindow(Some(HWND(h as _))).as_bool() { let _ = UpdateWindow(HWND(h as _)); } } }
    if ACTIVE.with(|a| a.borrow().is_empty()) {
        UI.sleep();
        RUNS.with(|r| r.borrow_mut().retain(|_, e| now - e.1 < Duration::from_secs(1)));
    }
    // Last, so a slow frame lets input through before the next one
    UI.took();
}

/// Composition refresh rate (Hz), per DWM.
fn refresh_hz() -> f64 {
    unsafe {
        let mut ti = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
        if DwmGetCompositionTimingInfo(HWND::default(), &mut ti).is_ok() && ti.rateRefresh.uiDenominator > 0 && ti.rateRefresh.uiNumerator > 0 {
            let hz = ti.rateRefresh.uiNumerator as f64 / ti.rateRefresh.uiDenominator as f64;
            if (20.0..=1000.0).contains(&hz) { return hz; }
        }
    }
    60.0
}

/// DXGI output (monitor) showing `h`, or the first one.
fn output_of(h: HWND) -> Option<IDXGIOutput> {
    unsafe {
        let want = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut first = None;
        for a in 0..8 {
            let Ok(ad) = f.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(out) = ad.EnumOutputs(o) else { break };
                if first.is_none() { first = Some(out.clone()); }
                if out.GetDesc().is_ok_and(|d| d.Monitor == want) { return Some(out); }
            }
        }
        first
    }
}

/// Frame step from the refresh period: whole periods elapsed since the last frame (a skipped refresh
/// counts double), so motion keeps its speed without the jitter of measured times.
pub(crate) fn step(period: f32, elapsed: f32) -> f32 {
    let p = period.clamp(1.0 / 500.0, 0.1);
    ((elapsed / p).round().max(1.0) * p).min(0.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_per_screen() {
        // Dock: about 60 fps on any screen. The rest: up to 120
        assert_eq!([59.94, 60.0, 119.88, 144.0, 240.0].map(|hz| divisor(hz, 60.0)), [1, 1, 2, 2, 4]);
        assert_eq!([59.94, 60.0, 119.88, 144.0, 165.0, 240.0].map(|hz| divisor(hz, 120.0)), [1, 1, 1, 1, 1, 2]);
        assert_eq!(divisor(240.0, 1000.0), 1);
    }

    #[test]
    fn long_animations_run_at_half_rate() {
        let s = Duration::from_secs_f32;
        assert!(!skips(s(0.4), true, 1.0 / 120.0));
        assert!(skips(s(3.0), true, 1.0 / 120.0));
        assert!(!skips(s(3.0), false, 1.0 / 120.0));
        assert!(!skips(s(3.0), true, 1.0 / 60.0));
    }

    /// Real windows and clock: frames arrive paced, stop when asked, and repaint what was invalidated.
    #[test]
    #[ignore]
    fn animate_paces_frames() {
        static N: AtomicU32 = AtomicU32::new(0);
        unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            if m == WM_TIMER && w.0 == 7 { N.fetch_add(1, Ordering::Relaxed); return LRESULT(0); }
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            let hi = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap();
            let c = windows::core::w!("GlassbarFramesTest");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: c, ..Default::default() });
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), c, None, WS_POPUP, 0, 0, 10, 10, None, None, Some(hi.into()), None).unwrap();
            let run = |ms: u64| {
                let t = Instant::now();
                let mut m = MSG::default();
                while t.elapsed() < Duration::from_millis(ms) {
                    while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
                    std::thread::sleep(Duration::from_millis(1));
                }
            };
            animate(h, 7);
            run(300);
            N.store(0, Ordering::Relaxed);
            run(1000);
            let fast = N.swap(0, Ordering::Relaxed);
            run(700);
            N.store(0, Ordering::Relaxed);
            run(1000);
            let long = N.load(Ordering::Relaxed);
            stop(h, 7);
            run(50);
            N.store(0, Ordering::Relaxed);
            run(200);
            println!("{} Hz: {fast} frames/s, long {long}, stopped {}", refresh_hz(), N.load(Ordering::Relaxed));
            assert!(fast >= 50 && fast <= 170);
            assert_eq!(N.load(Ordering::Relaxed), 0);
            let _ = DestroyWindow(h);
        }
    }

    #[test]
    fn step_snaps_to_periods() {
        let p = 1.0 / 60.0;
        assert!((super::step(p, 0.0166) - p).abs() < 1e-6);
        assert!((super::step(p, 0.019) - p).abs() < 1e-6);
        assert!((super::step(p, 0.034) - 2.0 * p).abs() < 1e-6);
        // A long stall does not jump the animation to its end
        assert!((super::step(p, 2.0) - 0.1).abs() < 1e-6);
        // Even very early, at least one period
        assert!((super::step(p, 0.0) - p).abs() < 1e-6);
    }
}
