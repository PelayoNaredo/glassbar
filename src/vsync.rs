//! Frame clock paced by the display refresh (`WaitForVBlank`) for one window at a time: while woken, a
//! thread posts one message per refresh (never more than one queued, so a slow UI skips frames instead of
//! piling them up); idle, it sleeps. The Dock has its own (`dock::frames`); this one serves full-screen
//! animations such as the Launchpad.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, IDXGIOutput};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub(crate) struct Clock {
    name: &'static str,
    msg: u32,
    want: Mutex<bool>,
    cv: Condvar,
    pending: AtomicBool,
    target: AtomicIsize,
    started: AtomicBool,
    period_ns: AtomicU64,
}

impl Clock {
    /// `msg` is posted to the woken window once per refresh.
    pub const fn new(name: &'static str, msg: u32) -> Clock {
        Clock { name, msg, want: Mutex::new(false), cv: Condvar::new(), pending: AtomicBool::new(false), target: AtomicIsize::new(0), started: AtomicBool::new(false), period_ns: AtomicU64::new(16_666_667) }
    }

    /// Frames for `h` from the next refresh on.
    pub fn wake(&'static self, h: HWND) {
        let changed = self.target.swap(h.0 as isize, Ordering::Relaxed) != h.0 as isize;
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

    fn start(&'static self) {
        let _ = std::thread::Builder::new().name(self.name.into()).stack_size(256 * 1024).spawn(move || {
            let mut out: Option<IDXGIOutput> = None;
            let mut hz = 60.0;
            let mut checked: Option<Instant> = None;
            loop {
                {
                    let mut w = self.want.lock().unwrap();
                    if !*w {
                        while !*w { w = self.cv.wait(w).unwrap(); }
                        // The window may be on another monitor, or the refresh rate changed
                        if checked.is_none_or(|c| c.elapsed() > Duration::from_secs(1)) { checked = None; }
                    }
                }
                if checked.is_none() {
                    let h = HWND(self.target.load(Ordering::Relaxed) as _);
                    out = output_of(h);
                    hz = refresh_hz();
                    checked = Some(Instant::now());
                }
                self.period_ns.store((1e9 / hz) as u64, Ordering::Relaxed);
                // With the display off WaitForVBlank returns at once: fall back to a timed sleep
                let t = Instant::now();
                let ok = out.as_ref().is_some_and(|o| unsafe { o.WaitForVBlank().is_ok() });
                if !ok || t.elapsed() < Duration::from_micros(500) {
                    if !ok { out = None; }
                    std::thread::sleep(Duration::from_secs_f64((1.0 / hz).max(0.004)));
                }
                if !self.pending.swap(true, Ordering::AcqRel) {
                    let h = HWND(self.target.load(Ordering::Relaxed) as _);
                    if unsafe { PostMessageW(Some(h), self.msg, WPARAM(0), LPARAM(0)) }.is_err() { self.pending.store(false, Ordering::Release); }
                }
            }
        });
    }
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
