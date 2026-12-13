//! Diagnóstico para pegar en una issue (versión, Windows, pantallas y opciones; nada personal: ni
//! usuario, ni rutas, ni ciudad, ni anclas) y el aviso de «novedades» la primera vez que arranca una
//! versión nueva.

use crate::{i18n, sys};

/// Página de la versión que está corriendo.
pub fn url_novedades() -> String { format!("https://github.com/PelayoNaredo/glassbar/releases/tag/v{}", env!("CARGO_PKG_VERSION")) }

/// Texto del diagnóstico (siempre en inglés: es para quien lea la issue).
pub fn texto() -> String {
    let b = |v: bool| if v { "on" } else { "off" };
    let mut s = format!("Glassbar {} ({})\n", env!("CARGO_PKG_VERSION"), if crate::instalar::instalada() { "installed" } else { "portable" });
    s += &format!("Windows: {}\n", windows_txt());
    let (pantallas, ib, id) = crate::pantallas::eleccion();
    for (i, p) in pantallas.iter().enumerate() {
        s += &format!("Display {}: {}x{} at {},{} · {}%{}{}{}\n", i + 1, p.ancho(), p.rc.bottom - p.rc.top, p.rc.left, p.rc.top, escala(p),
            if p.principal { " · primary" } else { "" }, if i == ib { " · bar" } else { "" }, if i == id { " · dock" } else { "" });
    }
    let d = crate::dock::opts();
    s += &format!("Bar: {} · solid {} · autohide {} · all displays {}\n", if crate::bar_bottom() { "bottom" } else { "top" }, b(crate::solid_bar()), b(crate::ocultar::activo()), b(crate::pantallas::en_todas()));
    s += &format!("Dock: {} · {} · autohide {} · magnify {} · hide taskbar {}\n", b(d.on), match d.edge { crate::dock::model::Edge::Left => "left", crate::dock::model::Edge::Bottom => "bottom", crate::dock::model::Edge::Right => "right" }, b(d.autohide), b(d.magnify), b(d.hide_taskbar));
    s += &format!("Widgets: {} · language {} · reduced motion {}\n", b(crate::desk::enabled()), i18n::codigo(), b(crate::deskv3::reduced()));
    s += &format!("Alt+Tab: {}\n", b(crate::dock::alttab::activo()));
    for (nombre, n) in [("crash.log", 3usize), ("graficos.log", 2), ("bloqueos.log", 2)] {
        let cola = cola(&(sys::config_dir() + "\\" + nombre), n);
        if !cola.is_empty() { s += &format!("{nombre}:\n{cola}"); }
    }
    s
}

/// Copia el diagnóstico y lo dice en la isla.
pub fn copiar() {
    crate::deskw::copy_text(&texto());
    crate::live::show(crate::live::Hud::Copied, 1500);
}

fn windows_txt() -> String {
    use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE as LM;
    let nt = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let build = crate::deskv3::reg_sz(LM, nt, "CurrentBuildNumber").unwrap_or_default();
    let dv = crate::deskv3::reg_sz(LM, nt, "DisplayVersion").unwrap_or_default();
    format!("{} {dv} ({build})", if build.parse::<u32>().unwrap_or(0) >= 22000 { "11" } else { "10" })
}

/// Escala de una pantalla en tanto por ciento (100 si no se puede saber).
fn escala(p: &crate::pantallas::Pantalla) -> u32 {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    let (mut x, mut y) = (96u32, 96u32);
    if !p.es_prueba() { unsafe { let _ = GetDpiForMonitor(p.hmonitor(), MDT_EFFECTIVE_DPI, &mut x, &mut y); } }
    x * 100 / 96
}

/// Últimas `n` líneas de un registro, sin nada que parezca una ruta de usuario.
fn cola(path: &str, n: usize) -> String {
    let Ok(txt) = std::fs::read_to_string(path) else { return String::new() };
    let v: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
    v[v.len().saturating_sub(n)..].iter().map(|l| format!("  {}\n", limpia(l))).collect()
}

/// Quita el nombre de usuario de las rutas («C:\Users\ana\…» → «C:\Users\…\…»).
fn limpia(l: &str) -> String {
    let low = l.to_lowercase();
    let Some(i) = low.find("\\users\\") else { return l.to_string() };
    let ini = i + "\\users\\".len();
    let fin = l[ini..].find('\\').map(|k| ini + k).unwrap_or(l.len());
    format!("{}…{}", &l[..ini], &l[fin..])
}

/// Al arrancar la copia instalada: si es la primera vez con esta versión y antes hubo otra, la isla
/// avisa una vez (un clic abre las novedades). En una instalación nueva solo se apunta la versión.
pub fn novedades_al_arrancar() {
    if sys::demo() { return; }
    let ahora = env!("CARGO_PKG_VERSION");
    let antes = sys::config_value("version_vista");
    // Versión distinta de la última vista: copia de la configuración de antes (se recupera con «Importar toda
    // la configuración»)
    if let Some(v) = antes.as_deref().filter(|v| *v != ahora) { crate::profiles::copia_al_actualizar(v); }
    if !crate::instalar::instalada() {
        if antes.as_deref() != Some(ahora) { sys::set_config_value("version_vista", ahora); }
        return;
    }
    if antes.as_deref() == Some(ahora) { return; }
    sys::set_config_value("version_vista", ahora);
    if antes.is_none() { return; }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(5));
        if !crate::profiles::presenting() { crate::live::show(crate::live::Hud::Novedades, 7000); }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_diagnostico_no_lleva_el_nombre_de_usuario() {
        assert_eq!(limpia(r"hilo main: fallo (C:\Users\ana\Desktop\macbar\src\desk.rs:226)"), r"hilo main: fallo (C:\Users\…\Desktop\macbar\src\desk.rs:226)");
        assert_eq!(limpia("interfaz parada 2.0 s"), "interfaz parada 2.0 s");
        assert!(url_novedades().ends_with(concat!("/v", env!("CARGO_PKG_VERSION"))));
    }
}
