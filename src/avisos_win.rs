//! Notificaciones de Windows en la isla (opción `avisos_windows`, apagada de serie): cuando una app manda
//! un aviso, la isla lo enseña unos segundos con su nombre y su texto; un clic abre lo que abriría el
//! aviso (si es un enlace) o la app.
//!
//! Windows no deja a una app sin paquete escuchar los avisos de las demás (la API dice que sí y devuelve
//! la lista vacía), así que se leen, solo leyendo, de la base de datos del centro de notificaciones,
//! igual que hace `phone` con los del móvil. Responder desde la isla o pulsar los botones del aviso no
//! es posible: eso solo lo puede hacer la propia app que lo mandó.
//!
//! No avisa con «No molestar» ni en una presentación (`SHQueryUserNotificationState`), ni de los avisos
//! del móvil (esos ya tienen el suyo) ni de los del propio Glassbar.

use std::sync::Mutex;
use std::time::Duration;
use crate::sys;

/// Lo que enseña la isla: (app, texto) y adónde lleva el clic.
pub static AVISO: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
static DESTINO: Mutex<Destino> = Mutex::new(Destino::Nada);

#[derive(Clone, Debug, PartialEq)]
pub enum Destino { Nada, Enlace(String), App(String) }

pub fn activo() -> bool { sys::config_value("avisos_windows").is_some_and(|v| v.trim() == "si") }
/// ¿Tiene Windows los avisos encendidos? (Configuración → Sistema → Notificaciones). Apagados, ninguna app
/// manda avisos y aquí no llega nada.
pub fn windows_los_tiene() -> bool {
    use windows::Win32::System::Registry::*;
    let (mut v, mut sz) = (1u32, 4u32);
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications"), windows::core::w!("ToastEnabled"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)) };
    r.is_err() || v != 0
}

pub fn poner(on: bool) { sys::set_config_value("avisos_windows", if on { "si" } else { "no" }); }

// ---------------------------------------------------------------- lectura del aviso (puro)
/// Valor de un atributo de la etiqueta `<toast …>` del XML.
fn atributo_toast(xml: &str, nombre: &str) -> Option<String> {
    let i = xml.find("<toast")?;
    let cab = &xml[i..i + xml[i..].find('>')?];
    let pat = format!(" {nombre}=\"");
    let j = cab.find(&pat)? + pat.len();
    let v = &cab[j..j + cab[j..].find('"')?];
    Some(crate::phone::desescapar_xml(v))
}

/// Adónde lleva un clic: el enlace del aviso si es web o correo (nada de archivos ni otros protocolos),
/// si no, la app.
pub fn destino(xml: &str, aumid: &str) -> Destino {
    if atributo_toast(xml, "activationType").as_deref() == Some("protocol") {
        if let Some(l) = atributo_toast(xml, "launch") {
            let low = l.to_ascii_lowercase();
            if ["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p)) && !l.contains(char::is_whitespace) { return Destino::Enlace(l); }
        }
    }
    if aumid.is_empty() { Destino::Nada } else { Destino::App(aumid.to_string()) }
}

/// ¿Se salta este aviso por quién lo manda?
pub fn ignorado(aumid: &str) -> bool {
    let a = aumid.to_ascii_lowercase();
    a.is_empty() || a.contains("microsoft.yourphone") || a.contains("glassbar")
}

/// (app, texto) para la isla: el título y, si hay, el cuerpo detrás.
pub fn texto(textos: &[String]) -> Option<String> {
    let t = textos.first()?.trim();
    if t.is_empty() { return None; }
    Some(match textos.get(1).map(|s| s.trim()).filter(|s| !s.is_empty()) { Some(c) => format!("{t}: {c}"), None => t.to_string() })
}

// ---------------------------------------------------------------- hilo
/// ¿Windows deja avisar ahora? (no con «No molestar», pantalla completa ni presentación)
fn windows_acepta() -> bool {
    unsafe { windows::Win32::UI::Shell::SHQueryUserNotificationState().map(|s| s == windows::Win32::UI::Shell::QUNS_ACCEPTS_NOTIFICATIONS).unwrap_or(true) }
}

/// Nombre de la app que manda el aviso (el de Inicio), recordado.
fn nombre(aumid: &str, cache: &mut std::collections::HashMap<String, String>) -> String {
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
        // Solo con MACBAR_DEMO: los avisos de una app de prueba (sin datos de nadie)
        let prueba = std::env::var("MACBAR_AVISOS_PRUEBA").ok().filter(|_| sys::demo());
        let mut ultimo: Option<i64> = None;
        let mut nombres = std::collections::HashMap::new();
        loop {
            std::thread::sleep(Duration::from_secs(3));
            if !activo() || (sys::demo() && prueba.is_none()) { ultimo = None; continue; }
            let Some(v) = crate::phone::avisos_recientes(15) else { continue };
            let max = v.iter().map(|a| a.1).max().unwrap_or(0);
            // La primera vuelta solo apunta hasta dónde se ha visto
            let Some(desde) = ultimo.replace(max.max(ultimo.unwrap_or(0))) else { continue };
            let nuevo = v.iter().filter(|a| a.1 > desde)
                .filter(|a| match &prueba { Some(p) => a.3 == *p, None => !ignorado(&a.3) })
                .max_by_key(|a| a.1);
            let Some((_, _, xml, aumid)) = nuevo else { continue };
            let Some(txt) = texto(&crate::phone::textos_aviso(xml)) else { continue };
            // (la prueba no mira si Windows acepta avisos: con la pantalla bloqueada dice que no)
            if (prueba.is_none() && !windows_acepta()) || crate::profiles::presenting() { continue; }
            *AVISO.lock().unwrap() = (nombre(aumid, &mut nombres), txt);
            *DESTINO.lock().unwrap() = destino(xml, aumid);
            crate::live::show(crate::live::Hud::AvisoWin, 6000);
            // (en la prueba, también a un archivo: se puede comprobar sin mirar la pantalla)
            if prueba.is_some() { let a = AVISO.lock().unwrap().clone(); let _ = std::fs::write(std::env::temp_dir().join("glassbar_avisos.txt"), format!("{} | {} | {:?}", a.0, a.1, DESTINO.lock().unwrap())); }
        }
    });
}

/// Clic en el aviso de la isla.
pub fn abrir() {
    match DESTINO.lock().unwrap().clone() {
        Destino::Enlace(u) => sys::open(&u),
        Destino::App(a) => sys::open(&format!("shell:AppsFolder\\{a}")),
        Destino::Nada => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_clic_va_al_enlace_seguro_o_a_la_app() {
        let x = r#"<toast launch="https://ejemplo.com/a?b=1&amp;c=2" activationType="protocol"><visual/></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::Enlace("https://ejemplo.com/a?b=1&c=2".into()));
        // Archivos y protocolos raros: no; se abre la app
        let x = r#"<toast launch="file:///C:/x.exe" activationType="protocol"></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::App("App!1".into()));
        let x = r#"<toast launch="action=abrir&amp;id=3"></toast>"#;
        assert_eq!(destino(x, "App!1"), Destino::App("App!1".into()));
        assert_eq!(destino(x, ""), Destino::Nada);
    }

    #[test]
    fn se_saltan_el_movil_y_glassbar() {
        assert!(ignorado("Microsoft.YourPhone_8wekyb3d8bbwe!YourPhoneNotifications_com.whatsapp"));
        assert!(ignorado("PelayoNaredo.Glassbar"));
        assert!(!ignorado("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"));
    }

    #[test]
    fn el_texto_junta_titulo_y_cuerpo() {
        assert_eq!(texto(&["Build".into(), "Todo verde".into()]).as_deref(), Some("Build: Todo verde"));
        assert_eq!(texto(&["Solo título".into()]).as_deref(), Some("Solo título"));
        assert_eq!(texto(&[]), None);
    }
}

/// `MACBAR_AVISOSTEST=<trozo del AUMID>`: escribe en `%TEMP%\glassbar_avisos.txt` los avisos guardados de
/// esa app (y solo de esa), para comprobar la lectura con una app de prueba.
pub fn prueba_lectura(trozo: &str) {
    let t = trozo.to_ascii_lowercase();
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
