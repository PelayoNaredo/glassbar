//! The one low-level keyboard hook, on its own thread. It used to be three (key notices, own Start menu,
//! own Alt+Tab), so every key press in any app woke three threads. Each part only decides and posts
//! messages: Windows drops slow hooks.

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| { let _ = std::thread::Builder::new().name("teclado".into()).stack_size(512 * 1024).spawn(run); });
}

fn run() {
    unsafe {
        crate::live::keys_init();
        let Ok(_h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            // Keys to inject outside the hook callback
            if msg.hwnd.0.is_null() && (crate::start::on_thread_message(msg.message) || crate::dock::alttab::on_thread_message(msg.message)) { continue; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// A key goes through each part in turn; the first that takes it stops it there.
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let m = wp.0 as u32;
            let down = m == WM_KEYDOWN || m == WM_SYSKEYDOWN;
            if crate::live::on_key(k, down) || crate::start::on_key(k, down) || crate::dock::alttab::on_key(k, down) { return LRESULT(1); }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
