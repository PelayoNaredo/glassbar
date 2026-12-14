//! Windows notifications shown on the island (`avisos_windows` option, off by default); a click opens
//! the toast's link or the app.
//!
//! Unpackaged apps cannot listen to other apps' toasts (the API returns an empty list), so they are read
//! from the notification center database, like `phone` does. Replying or pressing toast buttons is not possible.

use std::sync::Mutex;
use std::time::Duration;
use crate::sys;

/// What the island shows: (app, text).
pub static AVISO: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static TARGET: Mutex<Destino> = Mutex::new(Destino::Nada);

#[derive(Clone, Debug, PartialEq)]
pub enum Destino { Nada, Enlace(String), App(String) }

pub fn activo() -> bool { sys::config_value("avisos_windows").is_some_and(|v| v.trim() == "si") }
/// Are notifications enabled in Windows settings? If off, no app sends any.
pub fn windows_los_tiene() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut sz) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"), windows::core::w!("ToastEnabled"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)) };
    r.is_err() || v != 0
}

pub fn poner(on: bool) { sys::set_config_value("avisos_windows", if on { "si" } else { "no" }); }

/// Value of an attribute of the `<toast …>` tag.
fn toast_attr(xml: &str, name: &str) -> Option<String> {
    let i = xml.find("<toast")?;
    let head = &xml[i..i + xml[i..].find('>')?];
    let pat = format!(" {name}=\"");
    let j = head.find(&pat)? + pat.len();
    let v = &head[j..j + head[j..].find('"')?];
    Some(crate::phone::desescapar_xml(v))
}

/// Click target: the toast link only if web or mail (no files or other protocols), else the app.
pub fn destino(xml: &str, aumid: &str) -> Destino {
    if toast_attr(xml, "activationType").as_deref() == Some("protocol") {
        if let Some(l) = toast_attr(xml, "launch") {
            let low = l.to_ascii_lowercase();
            if ["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p)) && !l.contains(char::is_whitespace) { return Destino::Enlace(l); }
        }
    }
    if aumid.is_empty() { Destino::Nada } else { Destino::App(aumid.to_string()) }
}

/// Skips the phone's toasts (they have their own) and Glassbar's own.
pub fn ignorado(aumid: &str) -> bool {
    let a = aumid.to_ascii_lowercase();
    a.is_empty() || a.contains("microsoft.yourphone") || a.contains("glassbar")
}

/// Island text: title, plus the body if any.
pub fn texto(texts: &[String]) -> Option<String> {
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
    let n = crate::dock::nombre_de_app(aumid).unwrap_or_else(|| {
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

pub fn empezar() {
    std::thread::spawn(|| {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        // Only with MACBAR_DEMO: toasts from a test app (no personal data)
        let test_app = std::env::var("MACBAR_AVISOS_PRUEBA").ok().filter(|_| sys::demo());
        let mut last: Option<i64> = None;
        let mut names = std::collections::HashMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if !activo() || (sys::demo() && test_app.is_none()) { last = None; continue; }
            let Some(v) = crate::phone::avisos_recientes(15) else { continue };
            let max = v.iter().map(|a| a.1).max().unwrap_or(0);
            // The first pass only records how far we have seen
            let Some(since) = last.replace(max.max(last.unwrap_or(0))) else { continue };
            let newest = v.iter().filter(|a| a.1 > since)
                .filter(|a| match &test_app { Some(p) => a.3 == *p, None => !ignorado(&a.3) })
                .max_by_key(|a| a.1);
            let Some((_, _, xml, aumid)) = newest else { continue };
            let Some(txt) = texto(&crate::phone::textos_aviso(xml)) else { continue };
            // The test skips windows_accepts: with the screen locked it says no
            if (test_app.is_none() && !windows_accepts()) || crate::profiles::presenting() { continue; }
            *AVISO.lock().unwrap() = (app_name(aumid, &mut names), txt);
            *TARGET.lock().unwrap() = destino(xml, aumid);
            crate::live::show(crate::live::Hud::AvisoWin, 6000);
            // In test mode also write to a file so it can be checked without looking at the screen
            if test_app.is_some() { let a = AVISO.lock().unwrap().clone(); let _ = std::fs::write(std::env::temp_dir().join("glassbar_avisos.txt"), format!("{} | {} | {:?}", a.0, a.1, TARGET.lock().unwrap())); }
        }
    });
}

/// Click on the island notification.
pub fn abrir() {
    match TARGET.lock().unwrap().clone() {
        Destino::Enlace(u) => sys::open(&u),
        Destino::App(a) => sys::open(&format!("shell:AppsFolder\\{a}")),
        Destino::Nada => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_goes_to_safe_link_or_app() {
        let x = r#"<toast launch="https://ejemplo.com/a?b=1&amp;c=2" activationType="protocol"><visual/></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::Enlace("https://ejemplo.com/a?b=1&c=2".into()));
        // Files and odd protocols: open the app instead
        let x = r#"<toast launch="file:///C:/x.exe" activationType="protocol"></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::App("App!1".into()));
        let x = r#"<toast launch="action=abrir&amp;id=3"></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::App("App!1".into()));
        assert_eq!(destino(x, ""), Destino::Nada);
    }

    #[test]
    fn phone_and_glassbar_are_skipped() {
        assert!(ignorado("Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.whatsapp"));
        assert!(ignorado("PelayoNaredo.Glassbar"));
        assert!(!ignorado("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn text_joins_title_and_body() {
        assert_eq!(texto(&["Build".into(), "Todo verde".into()]).as_deref(), Some("Build: Todo verde"));
        assert_eq!(texto(&["Solo título".into()]).as_deref(), Some("Solo título"));
        assert_eq!(texto(&[]), None);
    }
}

/// `MACBAR_AVISOSTEST=<AUMID fragment>`: dumps that app's stored toasts to `%TEMP%\glassbar_avisos.txt`.
pub fn prueba_lectura(fragment: &str) {
    let t = fragment.to_ascii_lowercase();
    let mut log = String::new();
    match crate::phone::avisos_recientes(100) {
        None => log += "sin base de datos\n",
        Some(v) => {
            log += &format!("filas: {} tipos: {:?}\n", v.len(), crate::phone::avisos_tipos());
            for (id, when, xml, aumid) in v.iter().filter(|a| a.3.to_ascii_lowercase().contains(&t)) {
                log += &format!("{id} {when} {aumid} | {:?} | {:?}\n", texto(&crate::phone::textos_aviso(xml)), destino(xml, aumid));
            }
        }
    }
    let _ = std::fs::write(std::env::temp_dir().join("glassbar_avisos.txt"), log);
}
