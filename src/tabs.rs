//! "ir a …" in the search box: open windows and browser tabs with that title. Tabs are read via UI
//! Automation on a worker thread, only once "ir a" is typed: querying Chrome turns its accessibility on.

use std::sync::Mutex;
use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

/// "ir a correo", "go to inbox", "pestaña lista" -> "correo"...
pub fn query(q: &str) -> Option<String> {
    let l = q.trim();
    let low = l.to_lowercase();
    ["ir a ", "go to ", "pestaña ", "pestana ", "tab "].iter().find_map(|p| low.starts_with(p).then(|| l.get(p.len()..)).flatten().map(|r| r.trim().to_string()))
}

const BROWSERS: [&str; 7] = ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "firefox.exe", "chromium.exe"];

/// Last finished query and its (window, tab title) matches.
static DONE: Mutex<(String, Vec<(isize, String)>)> = Mutex::new((String::new(), Vec::new()));
static REQUEST: Mutex<Option<String>> = Mutex::new(None);
static WAKE: crate::sys::Signal = crate::sys::Signal::new();
static WORKER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Matches for `q` if ready; otherwise requests them (the search box repaints when they arrive).
pub fn result(q: &str) -> Option<Vec<(isize, String)>> {
    let h = DONE.lock().unwrap();
    if h.0 == q { return Some(h.1.clone()); }
    drop(h);
    *REQUEST.lock().unwrap() = Some(q.to_string());
    WAKE.set();
    if !WORKER.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::Builder::new().name("pestanas".into()).spawn(|| {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            let Ok(uia) = (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }) else { return };
            let mut cache: Option<(std::time::Instant, Vec<(isize, String)>)> = None;
            loop {
                let Some(q) = REQUEST.lock().unwrap().take() else { WAKE.wait(); continue };
                // Re-read all tabs at most every 3 s; filter on every keystroke
                if cache.as_ref().is_none_or(|c| c.0.elapsed().as_secs() >= 3) { cache = Some((std::time::Instant::now(), all_tabs(&uia))); }
                let f = q.to_lowercase();
                let v: Vec<(isize, String)> = cache.as_ref().unwrap().1.iter().filter(|(_, t)| t.to_lowercase().contains(&f)).take(5).cloned().collect();
                *DONE.lock().unwrap() = (q, v);
                crate::popup::notify(crate::popup::Kind::Search);
            }
        }).ok();
    }
    None
}

fn is_browser(h: HWND) -> bool {
    let exe = crate::sys::process_path(crate::sys::real_pid(h)).unwrap_or_default().to_lowercase();
    BROWSERS.iter().any(|n| exe.ends_with(&format!("\\{n}")))
}

fn all_tabs(uia: &IUIAutomation) -> Vec<(isize, String)> {
    let mut v = Vec::new();
    for h in crate::sys::app_windows().into_iter().filter(|h| is_browser(*h)) {
        for (n, _) in tabs_of(uia, h) { v.push((h.0 as isize, n)); }
    }
    v
}

/// Tabs of a window: walks the tree without descending into pages (Document elements).
fn tabs_of(uia: &IUIAutomation, h: HWND) -> Vec<(String, IUIAutomationElement)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(root) = uia.ElementFromHandle(h) else { return out };
        let Ok(w) = uia.ControlViewWalker() else { return out };
        let mut stack = vec![(root, 0u32)];
        let mut visited = 0;
        while let Some((e, d)) = stack.pop() {
            visited += 1;
            if visited > 1500 { break; }
            let kind = e.CurrentControlType().map(|t| t.0).unwrap_or(0);
            if kind == UIA_TabItemControlTypeId.0 {
                if let Ok(n) = e.CurrentName() { let n = n.to_string(); if !n.trim().is_empty() { out.push((n, e.clone())); } }
                continue;
            }
            if kind == UIA_DocumentControlTypeId.0 || d >= 14 { continue; }
            let mut child = w.GetFirstChildElement(&e).ok();
            while let Some(c) = child {
                let next = w.GetNextSiblingElement(&c).ok();
                stack.push((c, d + 1));
                child = next;
            }
        }
    }
    out
}

/// Brings the window forward and selects that tab.
pub fn go_to(h: isize, title: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let hw = HWND(h as _);
        crate::sys::activate(hw);
        if title.is_empty() { return; }
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return };
        if let Some((_, e)) = tabs_of(&uia, hw).into_iter().find(|(n, _)| *n == title) {
            if let Ok(p) = e.GetCurrentPattern(UIA_SelectionItemPatternId).and_then(|p| p.cast::<IUIAutomationSelectionItemPattern>()) { let _ = p.Select(); }
            else if let Ok(p) = e.GetCurrentPattern(UIA_LegacyIAccessiblePatternId).and_then(|p| p.cast::<IUIAutomationLegacyIAccessiblePattern>()) { let _ = p.DoDefaultAction(); }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Live: how many tabs are read and how long it takes (titles not printed).
    #[test]
    #[ignore]
    fn live_count() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let t = std::time::Instant::now();
        let v = all_tabs(&uia);
        eprintln!("pestañas {} en {} ms", v.len(), t.elapsed().as_millis());
    }

    #[test]
    fn go_to_query() {
        assert_eq!(super::query("Ir a Correo").as_deref(), Some("Correo"));
        assert_eq!(super::query("tab  docs").as_deref(), Some("docs"));
        assert!(super::query("irá").is_none());
    }
}
