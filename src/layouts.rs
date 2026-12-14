//! Window layouts: save and restore where each app is; one per display set is also saved and restored
//! automatically. `disenos.txt`: "[name]" then "path|state|left,top,right,bottom" per window.

use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Placement { pub exe: String, pub show_state: u32, pub rc: RECT }

fn file() -> String { crate::sys::config_dir() + "\\disenos.txt" }

pub fn parse_txt(s: &str) -> Vec<(String, Vec<Placement>)> {
    let mut v: Vec<(String, Vec<Placement>)> = Vec::new();
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { v.push((n.to_string(), Vec::new())); continue; }
        let mut p = l.rsplitn(3, '|');
        let (Some(r), Some(e), Some(exe)) = (p.next(), p.next(), p.next()) else { continue };
        let n: Vec<i32> = r.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let (Ok(show_state), &[a, b, c, d]) = (e.parse(), &n[..]) else { continue };
        if let Some(last) = v.last_mut() { last.1.push(Placement { exe: exe.to_string(), show_state, rc: RECT { left: a, top: b, right: c, bottom: d } }); }
    }
    v
}

pub fn write_txt(v: &[(String, Vec<Placement>)]) -> String {
    let mut s = String::new();
    for (n, places) in v {
        s += &format!("[{n}]\n");
        for x in places { s += &format!("{}|{}|{},{},{},{}\n", x.exe, x.show_state, x.rc.left, x.rc.top, x.rc.right, x.rc.bottom); }
    }
    s
}

static ALL: Mutex<Option<Vec<(String, Vec<Placement>)>>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Vec<(String, Vec<Placement>)>) -> R) -> R {
    let mut g = ALL.lock().unwrap();
    let v = g.get_or_insert_with(|| std::fs::read_to_string(file()).map(|s| parse_txt(&s)).unwrap_or_default());
    f(v)
}

fn save_file() { with(|v| { let _ = std::fs::write(file(), write_txt(v)); }); }

/// Named layouts (automatic per-display ones start with "pantallas:" and are hidden).
pub fn names() -> Vec<String> { with(|v| v.iter().filter(|x| !x.0.starts_with("pantallas:")).map(|x| x.0.clone()).collect()) }

/// Current place of a window: normal position (work area coords) and min/max state.
fn place_of(h: HWND) -> Option<Placement> {
    let exe = crate::sys::process_path(crate::sys::real_pid(h))?;
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut wp).ok()? };
    Some(Placement { exe, show_state: wp.showCmd, rc: wp.rcNormalPosition })
}

fn current_windows() -> Vec<(HWND, Placement)> {
    crate::sys::app_windows().into_iter().filter_map(|h| Some((h, place_of(h)?))).collect()
}

pub fn save(name: &str) -> usize {
    let s: Vec<Placement> = current_windows().into_iter().map(|x| x.1).collect();
    let n = s.len();
    // The per-display save runs every minute: only touch the disk if something moved
    if with(|v| upsert(v, name, s)) { save_file(); }
    n
}

/// Stores `s` as layout `name`. false if it was already exactly that.
fn upsert(v: &mut Vec<(String, Vec<Placement>)>, name: &str, s: Vec<Placement>) -> bool {
    if v.iter().any(|x| x.0 == name && x.1 == s) { return false; }
    v.retain(|x| x.0 != name);
    v.push((name.to_string(), s));
    true
}

pub fn delete(name: &str) { with(|v| v.retain(|x| x.0 != name)); save_file(); }

/// Matches saved places to current windows by program, in order.
pub fn pair<'a, T: Clone>(saved: &'a [Placement], now: &[(T, String)]) -> (Vec<(T, &'a Placement)>, Vec<&'a Placement>) {
    let mut free: HashMap<String, Vec<T>> = HashMap::new();
    for (h, exe) in now { free.entry(exe.to_lowercase()).or_default().push(h.clone()); }
    let (mut pairs, mut missing) = (Vec::new(), Vec::new());
    for s in saved {
        match free.get_mut(&s.exe.to_lowercase()).filter(|l| !l.is_empty()) { Some(l) => pairs.push((l.remove(0), s)), None => missing.push(s) }
    }
    (pairs, missing)
}

fn place(h: HWND, s: &Placement) {
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        if GetWindowPlacement(h, &mut wp).is_err() { return; }
        // Normal position first, then maximize, so it lands on the right display.
        wp.rcNormalPosition = s.rc;
        wp.showCmd = if s.show_state == SW_SHOWMINIMIZED.0 as u32 { SW_SHOWMINNOACTIVE.0 as u32 } else if s.show_state == SW_SHOWMAXIMIZED.0 as u32 { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 };
        wp.flags = WINDOWPLACEMENT_FLAGS(0);
        let _ = SetWindowPlacement(h, &wp);
    }
}

/// Repositions windows; with `launch`, starts missing apps and places them when they appear (up to 10 s).
pub fn apply(name: &str, launch: bool) -> bool {
    let Some(g) = with(|v| v.iter().find(|x| x.0 == name).map(|x| x.1.clone())) else { return false };
    let now: Vec<(isize, String)> = current_windows().into_iter().map(|(h, s)| (h.0 as isize, s.exe)).collect();
    let (pairs, missing) = pair(&g, &now);
    for (h, s) in pairs { place(HWND(h as _), s); }
    if launch {
        for s in missing.into_iter().filter(|s| !s.exe.to_lowercase().contains("\\windowsapps\\")).cloned() {
            crate::sys::open(&s.exe);
            std::thread::spawn(move || {
                let t0 = std::time::Instant::now();
                while t0.elapsed().as_secs() < 10 {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    if let Some((h, _)) = current_windows().into_iter().find(|(_, x)| x.exe.eq_ignore_ascii_case(&s.exe)) {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        place(h, &s);
                        return;
                    }
                }
            });
        }
    }
    true
}

/// Signature of the connected displays: their sorted rectangles.
pub fn signature() -> String {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        unsafe {
            let v = &mut *(lp.0 as *mut Vec<RECT>);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut mi).as_bool() { v.push(mi.rcMonitor); }
            TRUE
        }
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    let mut s: Vec<String> = v.iter().map(|r| format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)).collect();
    s.sort();
    s.join(";")
}

static LAST: Mutex<String> = Mutex::new(String::new());

/// Saves window places for the current display set every minute; when displays change, restores the
/// last layout for the new set (after 3 s so Windows finishes rearranging).
pub fn watch() {
    if crate::sys::config_value("recordar_ventanas").is_some_and(|v| v.trim() == "0") { return; }
    std::thread::Builder::new().name("disenos".into()).spawn(|| {
        *LAST.lock().unwrap() = signature();
        let mut n = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let f = signature();
            let before = std::mem::replace(&mut *LAST.lock().unwrap(), f.clone());
            if f != before {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if signature() == f { apply(&format!("pantallas:{f}"), false); }
                n = 0;
                continue;
            }
            n += 1;
            if n % 12 == 0 && !crate::fullscreen() { save(&format!("pantallas:{f}")); }
        }
    }).ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_roundtrip_and_matching() {
        let a = Placement { exe: "C:\\A\\code.exe".into(), show_state: 1, rc: RECT { left: 0, top: 0, right: 800, bottom: 600 } };
        let b = Placement { exe: "C:\\A\\code.exe".into(), show_state: 3, rc: RECT { left: -1280, top: 10, right: -200, bottom: 700 } };
        let c = Placement { exe: "C:\\B\\notas|raro.exe".into(), show_state: 1, rc: RECT { left: 5, top: 6, right: 7, bottom: 8 } };
        let v = vec![("trabajo".to_string(), vec![a.clone(), b.clone(), c.clone()]), ("vacío".to_string(), vec![])];
        assert_eq!(parse_txt(&write_txt(&v)), v);
        // Two code windows saved, one open: the second is missing, and so is c.
        let now = vec![(7, "c:\\a\\CODE.exe".to_string()), (9, "C:\\otra.exe".to_string())];
        let (pairs, missing) = pair(&v[0].1, &now);
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, 7);
        assert_eq!(missing, vec![&b, &c]);
        // Saving the same places again changes nothing (no disk write)
        let mut w = v.clone();
        assert!(!upsert(&mut w, "trabajo", vec![a.clone(), b.clone(), c.clone()]));
        assert!(upsert(&mut w, "trabajo", vec![a.clone()]));
        assert_eq!(w.last().unwrap().1, vec![a.clone()]);
    }
}
