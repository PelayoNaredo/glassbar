//! Windows notifications on the island (`avisos_windows`, off by default), read from the notification
//! center database: unpackaged apps can't list other apps' toasts. No replies or toast buttons.

use std::sync::Mutex;
use std::time::Duration;
use crate::sys;

/// What the island shows: (app, text).
pub static NOTICE: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static TARGET: Mutex<Target> = Mutex::new(Target::Nothing);

#[derive(Clone, Debug, PartialEq)]
pub enum Target { Nothing, Link(String), App(String) }

pub fn enabled() -> bool { sys::config_value("avisos_windows").is_some_and(|v| v.trim() == "si") }
/// Are notifications enabled in Windows settings? If off, no app sends any.
pub fn windows_has_them() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut sz) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"), windows::core::w!("ToastEnabled"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)) };
    r.is_err() || v != 0
}

pub fn set(on: bool) { sys::set_config_value("avisos_windows", if on { "si" } else { "no" }); sys::invalidate_config_cache(); if on { wake(); } }

/// Off, the watcher sleeps until `set(true)` (or a slow recheck, for a hand-edited config.ini).
static WAKE: (std::sync::Mutex<()>, std::sync::Condvar) = (std::sync::Mutex::new(()), std::sync::Condvar::new());
const OFF_RECHECK: Duration = Duration::from_secs(60);
fn wake() { let _g = WAKE.0.lock(); WAKE.1.notify_all(); }

/// Value of an attribute of the `<toast …>` tag.
fn toast_attr(xml: &str, name: &str) -> Option<String> {
    let i = xml.find("<toast")?;
    let head = &xml[i..i + xml[i..].find('>')?];
    let pat = format!(" {name}=\"");
    let j = head.find(&pat)? + pat.len();
    let v = &head[j..j + head[j..].find('"')?];
    Some(crate::phone::unescape_xml(v))
}

/// Click target: the toast link only if web or mail (no files or other protocols), else the app.
pub fn target(xml: &str, aumid: &str) -> Target {
    if toast_attr(xml, "activationType").as_deref() == Some("protocol") {
        if let Some(l) = toast_attr(xml, "launch") {
            let low = l.to_ascii_lowercase();
            if ["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p)) && !l.contains(char::is_whitespace) { return Target::Link(l); }
        }
    }
    if aumid.is_empty() { Target::Nothing } else { Target::App(aumid.to_string()) }
}

/// Skips the phone's toasts (they have their own) and Glassbar's own.
pub fn ignored(aumid: &str) -> bool {
    let a = aumid.to_ascii_lowercase();
    a.is_empty() || a.contains("microsoft.yourphone") || a.contains("glassbar")
}

/// Island text: title, plus the body if any.
pub fn text(texts: &[String]) -> Option<String> {
    let t = texts.first()?.trim();
    if t.is_empty() { return None; }
    Some(match texts.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) { Some(c) => format!("{t}: {c}"), None => t.to_string() })
}

/// False with Do Not Disturb, fullscreen or presentation mode.
fn windows_accepts() -> bool {
    unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState().map(|s| s == windows::Win32::UI::Shell::QUNS_ACCEPTS_NOTIFICATIONS).unwrap_or(true) }
}

/// Start menu name of the sending app, cached.
fn app_name(aumid: &str, cache: &mut std::collections::HashMap<String, String>) -> String {
    if let Some(n) = cache.get(aumid) { return n.clone(); }
    let n = crate::dock::app_name(aumid).unwrap_or_else(|| {
        // «Microsoft.WindowsTerminal_8wekyb3d8bbwe!App» → «WindowsTerminal»; «…\app.exe» → «app»
        let base = aumid.split('!').next().unwrap_or(aumid);
        let base = base.rsplit(['\\', '/']).next().unwrap_or(base);
        let base = base.split('_').next().unwrap_or(base);
        let base = base.strip_suffix(".exe").unwrap_or(base);
        base.rsplit('.').next().unwrap_or(base).to_string()
    });
    cache.insert(aumid.to_string(), n.clone());
    n
}

pub fn start() {
    std::thread::spawn(|| {
        sys::background();
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        // Only with MACBAR_DEMO: toasts from a test app (no personal data)
        let test_app = std::env::var("MACBAR_AVISOS_PRUEBA").ok().filter(|_| sys::demo());
        let mut last: Option<i64> = None;
        let mut names = std::collections::HashMap::new();
        // The database isn't opened again until it changes (or after a minute, just in case)
        let mut read: Option<(crate::phone::DbStamp, std::time::Instant)> = None;
        loop {
            let off = || !enabled() || (sys::demo() && test_app.is_none());
            if off() {
                last = None;
                // Checked again under the lock so a `set(true)` in between is not missed
                if let Ok(g) = WAKE.0.lock() { if off() { let _ = WAKE.1.wait_timeout(g, OFF_RECHECK); } }
                continue;
            }
            std::thread::sleep(Duration::from_secs(3));
            let stamp = crate::phone::notices_stamp();
            if last.is_some() && read.is_some_and(|(s, t)| s == stamp && t.elapsed() < Duration::from_secs(60)) { continue; }
            let Some(v) = crate::phone::recent_notices(15) else { continue };
            read = Some((stamp, std::time::Instant::now()));
            let max = v.iter().map(|a| a.1).max().unwrap_or(0);
            // The first pass only records how far we have seen
            let Some(since) = last.replace(max.max(last.unwrap_or(0))) else { continue };
            let newest = v.iter().filter(|a| a.1 > since)
                .filter(|a| match &test_app { Some(p) => a.3 == *p, None => !ignored(&a.3) })
                .max_by_key(|a| a.1);
            let Some((_, _, xml, aumid)) = newest else { continue };
            let Some(txt) = text(&crate::phone::notice_texts(xml)) else { continue };
            // The test skips windows_accepts: with the screen locked it says no
            if (test_app.is_none() && !windows_accepts()) || crate::profiles::presenting() { continue; }
            *NOTICE.lock().unwrap() = (app_name(aumid, &mut names), txt);
            *TARGET.lock().unwrap() = target(xml, aumid);
            crate::live::show(crate::live::Hud::WinNotice, 6000);
            // In test mode also write to a file so it can be checked without looking at the screen
            if test_app.is_some() { let a = NOTICE.lock().unwrap().clone(); let _ = std::fs::write(std::env::temp_dir().join("glassbar_avisos.txt"), format!("{} | {} | {:?}", a.0, a.1, TARGET.lock().unwrap())); }
        }
    });
}

/// Click on the island notification.
pub fn open() {
    match TARGET.lock().unwrap().clone() {
        Target::Link(u) => sys::open(&u),
        Target::App(a) => sys::open(&format!("shell:AppsFolder\\{a}")),
        Target::Nothing => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_goes_to_safe_link_or_app() {
        let x = r#"<toast launch="https://ejemplo.com/a?b=1&amp;c=2" activationType="protocol"><visual/></toast>"#;
        assert_eq!(target(x, "App!1"), Target::Link("https://ejemplo.com/a?b=1&c=2".into()));
        // Files and odd protocols: open the app instead
        let x = r#"<toast launch="file:///C:/x.exe" activationType="protocol"></toast>"#;
        assert_eq!(target(x, "App!1"), Target::App("App!1".into()));
        let x = r#"<toast launch="action=abrir&amp;id=3"></toast>"#;
        assert_eq!(target(x, "App!1"), Target::App("App!1".into()));
        assert_eq!(target(x, ""), Target::Nothing);
    }

    #[test]
    fn phone_and_glassbar_are_skipped() {
        assert!(ignored("Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.whatsapp"));
        assert!(ignored("PelayoNaredo.Glassbar"));
        assert!(!ignored("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn text_joins_title_and_body() {
        assert_eq!(text(&["Build".into(), "Todo verde".into()]).as_deref(), Some("Build: Todo verde"));
        assert_eq!(text(&["Solo título".into()]).as_deref(), Some("Solo título"));
        assert_eq!(text(&[]), None);
    }
}

/// `MACBAR_AVISOSTEST=<AUMID fragment>`: dumps that app's stored toasts to `%TEMP%\glassbar_avisos.txt`.
pub fn test_read(fragment: &str) {
    let t = fragment.to_ascii_lowercase();
    let mut log = String::new();
    match crate::phone::recent_notices(100) {
        None => log += "sin base de datos\n",
        Some(v) => {
            log += &format!("filas: {} tipos: {:?}\n", v.len(), crate::phone::notice_kinds());
            for (id, when, xml, aumid) in v.iter().filter(|a| a.3.to_ascii_lowercase().contains(&t)) {
                log += &format!("{id} {when} {aumid} | {:?} | {:?}\n", text(&crate::phone::notice_texts(xml)), target(xml, aumid));
            }
        }
    }
    let _ = std::fs::write(std::env::temp_dir().join("glassbar_avisos.txt"), log);
}
