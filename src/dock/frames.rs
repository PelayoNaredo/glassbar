//! Frame clock for the Dock and its preview (`vsync::Clock`), paced by the display refresh. Idle, the
//! thread sleeps and no frames run; step sizes come from `model::FrameClock`.

use super::*;

/// Posted to the Dock window: time for a frame.
pub(super) const WM_DOCK_FRAME: u32 = WM_USER + 64;

/// Up to ~60 fps (at 240 Hz, one refresh in four, so every frame lasts the same).
static CLOCK: crate::vsync::Clock = crate::vsync::Clock::new("dock-fotogramas", WM_DOCK_FRAME, 60.0);

/// Start frames from the next refresh.
pub(super) fn wake(h: HWND) { CLOCK.wake(h); }

/// Everything is still: the thread goes back to sleep.
pub(super) fn sleep() { CLOCK.sleep(); }

/// Post handled: returns when this frame will be shown (s) and the period.
pub(super) fn took() -> (f64, f64) {
    let p = CLOCK.took() as f64;
    (CLOCK.shown_at(), p)
}
