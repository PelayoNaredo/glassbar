//! Frame clock for the Dock and its preview, paced by the display refresh (`WaitForVBlank`), not by
//! 15 ms timers. Idle, the thread sleeps and no frames run; step sizes come from `model::FrameClock`.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};

/// Posted to the Dock window: time for a frame.
pub(super) const WM_DOCK_FRAME: u32 = WM_USER + 64;

static WANT: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
/// A post is unhandled; no more are queued, so a slow UI skips a refresh.
static PENDING: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);
/// Last vblank (ns since `epoch()`) and frame period (ns).
static VBLANK_NS: AtomicU64 = AtomicU64::new(0);
static PERIOD_NS: AtomicU64 = AtomicU64::new(16_666_667);

fn epoch() -> Instant {
    static E: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *E.get_or_init(Instant::now)
}

/// Primary monitor refresh rate (Hz), per DWM.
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

/// DXGI output (monitor) the Dock is on.
fn primary_output() -> Option<IDXGIOutput> {
    unsafe {
        let want = crate::pantallas::dock().hmonitor();
        let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut first = None;
        for a in 0.. {
            let Ok(ad) = f.EnumAdapters1(a) else { break };
            for o in 0.. {
                let Ok(out) = ad.EnumOutputs(o) else { break };
                if first.is_none() { first = Some(out.clone()); }
                if out.GetDesc().is_ok_and(|d| d.Monitor == want) { return Some(out); }
            }
            if a > 8 { break; }
        }
        first
    }
}

/// Start frames from the next refresh.
pub(super) fn wake(h: HWND) {
    TARGET.store(h.0 as isize, Ordering::Relaxed);
    if !STARTED.swap(true, Ordering::SeqCst) { start(); }
    let (m, cv) = &WANT;
    let mut w = m.lock().unwrap();
    // A stale unhandled post from a closed Dock must not block waking.
    if !*w { *w = true; PENDING.store(false, Ordering::Release); cv.notify_all(); }
}

/// Everything is still: the thread goes back to sleep.
pub(super) fn sleep() { *WANT.0.lock().unwrap() = false; }

/// Post handled: returns when this frame will be shown (s since `epoch`) and the period.
pub(super) fn took() -> (f64, f64) {
    PENDING.store(false, Ordering::Release);
    let p = PERIOD_NS.load(Ordering::Relaxed) as f64 / 1e9;
    let v = VBLANK_NS.load(Ordering::Relaxed) as f64 / 1e9;
    // What is painted now is composed on the refresh after the one that woke the thread.
    let v = if v > 0.0 { v } else { epoch().elapsed().as_secs_f64() };
    (v + p, p)
}

fn start() {
    let _ = epoch();
    let _ = std::thread::Builder::new().name("dock-fotogramas".into()).stack_size(256 * 1024).spawn(|| {
        let mut out = primary_output();
        let mut hz = refresh_hz();
        let mut every = model::frame_divisor(hz);
        let mut checked = Instant::now();
        let mut n: u64 = 0;
        loop {
            {
                let (m, cv) = &WANT;
                let mut w = m.lock().unwrap();
                if !*w {
                    // Sleep until something moves; on wake re-check the monitor (refresh rate, GPU or
                    // resume from sleep may have changed).
                    while !*w { w = cv.wait(w).unwrap(); }
                    drop(w);
                    if checked.elapsed() > Duration::from_secs(2) { out = primary_output(); hz = refresh_hz(); every = model::frame_divisor(hz); checked = Instant::now(); }
                    n = 0;
                }
            }
            PERIOD_NS.store((1e9 / hz * every as f64) as u64, Ordering::Relaxed);
            // With the display off WaitForVBlank returns at once: fall back to a timed sleep.
            let t = Instant::now();
            let ok = out.as_ref().is_some_and(|o| unsafe { o.WaitForVBlank().is_ok() });
            if !ok || t.elapsed() < Duration::from_micros(500) {
                if !ok { out = None; }
                std::thread::sleep(Duration::from_secs_f64((1.0 / hz).max(0.004)));
            }
            n += 1;
            if n % every as u64 != 0 { continue; }
            VBLANK_NS.store(epoch().elapsed().as_nanos() as u64, Ordering::Relaxed);
            if !PENDING.swap(true, Ordering::AcqRel) {
                let h = HWND(TARGET.load(Ordering::Relaxed) as _);
                if unsafe { PostMessageW(Some(h), WM_DOCK_FRAME, WPARAM(0), LPARAM(0)) }.is_err() { PENDING.store(false, Ordering::Release); }
            }
        }
    });
}
