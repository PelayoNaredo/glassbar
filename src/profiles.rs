//! Perfiles, temas y modo presentación.
//!
//! - Perfil: una copia de `config.ini` y `widgets.ini` (qué widgets, dónde, ciudad, idioma, acento…).
//!   Cada perfil recuerda cómo lo dejaste: al cambiar a otro, el actual se guarda antes.
//! - Tema: el color de acento y el aspecto de los widgets, en un archivo `.glassbartema` para compartir (al importar se aceptan también los `.macbartema` de antes).
//! - Modo presentación: oculta los widgets y calla los avisos de la isla hasta que se apague.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32};

pub const NAMES: [&str; 3] = ["Trabajo", "Ocio", "Personal"];
const FILES: [&str; 2] = ["config.ini", "widgets.ini"];

fn root() -> String { sys::config_dir() + "\\perfiles" }
fn pdir(i: usize) -> String { format!("{}\\{}", root(), NAMES[i]) }
fn active_path() -> String { root() + "\\activo.txt" }

/// Perfil en uso (si se eligió alguno).
pub fn active() -> Option<usize> {
    let n = std::fs::read_to_string(active_path()).ok()?;
    NAMES.iter().position(|x| *x == n.trim())
}
fn set_active(i: usize) { let _ = std::fs::create_dir_all(root()); let _ = std::fs::write(active_path(), NAMES[i]); }

/// ¿Ya tiene algo guardado?
pub fn exists(i: usize) -> bool { FILES.iter().any(|f| std::path::Path::new(&format!("{}\\{f}", pdir(i))).exists()) }

fn copy_set(from: &str, to: &str) {
    let _ = std::fs::create_dir_all(to);
    for f in FILES {
        let (s, d) = (format!("{from}\\{f}"), format!("{to}\\{f}"));
        if std::path::Path::new(&s).exists() { let _ = std::fs::copy(&s, &d); } else { let _ = std::fs::remove_file(&d); }
    }
}

/// Clic en un perfil del menú. Vacío: se guarda en él lo de ahora. Con algo: se guarda el actual y se
/// carga ese (Glassbar se reinicia para aplicarlo todo de una vez).
pub fn choose(i: usize) {
    if i >= NAMES.len() { return; }
    let cur = active();
    if cur == Some(i) { return; }
    if let Some(a) = cur { copy_set(&sys::config_dir(), &pdir(a)); }
    if exists(i) {
        // El enfoque no es de un perfil: pasa tal cual al que se carga (y la vuelta pendiente también)
        let sigue: Vec<(&str, Option<String>)> = SIGUEN.iter().map(|k| (*k, sys::config_value(k))).collect();
        copy_set(&pdir(i), &sys::config_dir());
        for (k, v) in sigue { match v { Some(v) => sys::set_config_value(k, &v), None => sys::remove_config_value(k) } }
        set_active(i);
        relaunch();
    } else {
        copy_set(&sys::config_dir(), &pdir(i));
        set_active(i);
        live::show(live::Hud::Profile(i as u8), 1800);
    }
}

/// Claves de config.ini que no cambian al cambiar de perfil.
const SIGUEN: [&str; 3] = ["enfoque_hasta", "enfoque_perfil", "enfoque_volver"];

pub fn open_folder() {
    let _ = std::fs::create_dir_all(root());
    sys::open(&root());
}

/// Guarda lo de ahora en el perfil activo (ventana de Configuración), sin cambiar de perfil.
pub fn save_active() {
    let Some(a) = active() else { return };
    copy_set(&sys::config_dir(), &pdir(a));
    live::show(live::Hud::Profile(a as u8), 1800);
}

/// Cierra esta instancia y abre otra (que espera a que esta suelte el sitio).
pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(exe).arg("--reinicio").creation_flags(0x0000_0008 /* DETACHED_PROCESS */).spawn();
    }
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)); }
}

// ---------------------------------------------------------------- modo presentación
static PRESENT: AtomicBool = AtomicBool::new(false);
pub fn presenting() -> bool { PRESENT.load(Ordering::Relaxed) }
pub fn toggle_present() {
    let on = !presenting();
    PRESENT.store(on, Ordering::Relaxed);
    desk::set_hidden(on);
    live::dismiss();
    live::show(live::Hud::Present(on), 1600);
    unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
}

// ---------------------------------------------------------------- color de acento
/// (nombre, color). Los dos últimos se calculan: el del fondo de pantalla (1) y el de Windows (0).
pub const ACCENTS: [(&str, u32); 9] = [
    ("Azul", 0x3B82F5), ("Violeta", 0x8B5CF6), ("Rosa", 0xEC4899), ("Naranja", 0xF97316),
    ("Verde", 0x22C55E), ("Rojo", 0xEF4444), ("Grafito", 0x9CA3AF), ("Del fondo de pantalla", 1), ("Color de Windows", 0),
];
static ACCENT: AtomicU32 = AtomicU32::new(0x3B82F5);

/// Color de acento con opacidad `a` (lo usan interruptores, cursor, selección, avisos…).
pub fn accent(a: f32) -> D2D1_COLOR_F {
    let c = ACCENT.load(Ordering::Relaxed);
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a }
}

/// Lee `acento` de config.ini (al arrancar y al cambiarlo).
/// Cambió el fondo de pantalla: si el acento sale de él, se recalcula.
pub fn fondo_cambiado() {
    if sys::config_value("acento").is_some_and(|v| v.trim().eq_ignore_ascii_case("fondo")) {
        load_accent();
        unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
        desk::repaint_all();
    }
}

pub fn load_accent() { ACCENT.store(resolve(&sys::config_value("acento").unwrap_or_default()), Ordering::Relaxed); }

/// «#RRGGBB», «windows» o vacío (azul) → color.
fn resolve(v: &str) -> u32 {
    let v = v.trim();
    if v.eq_ignore_ascii_case("windows") { return windows_accent().unwrap_or(0x3B82F5); }
    if v.eq_ignore_ascii_case("fondo") { return crate::fondo::acento_del_fondo().unwrap_or(0x3B82F5); }
    u32::from_str_radix(v.trim_start_matches('#'), 16).ok().filter(|_| v.trim_start_matches('#').len() == 6).unwrap_or(0x3B82F5)
}

/// El acento elegido en Personalización de Windows.
fn windows_accent() -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut sz = 4u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)).ok().ok()?;
    }
    // Se guarda como 0xAABBGGRR
    Some(((v & 0xFF) << 16) | (v & 0xFF00) | ((v >> 16) & 0xFF))
}

/// Índice del acento actual en ACCENTS (None si es uno propio puesto a mano).
pub fn accent_index() -> Option<usize> {
    let v = sys::config_value("acento").unwrap_or_default();
    if v.eq_ignore_ascii_case("windows") { return Some(ACCENTS.len() - 1); }
    if v.eq_ignore_ascii_case("fondo") { return Some(ACCENTS.len() - 2); }
    let c = resolve(&v);
    ACCENTS.iter().position(|a| a.1 == c && a.1 > 1)
}

pub fn set_accent(i: usize) {
    let Some(&(_, c)) = ACCENTS.get(i) else { return };
    sys::set_config_value("acento", &match c { 0 => "windows".to_string(), 1 => "fondo".to_string(), _ => format!("#{c:06X}") });
    load_accent();
    unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
    desk::repaint_all();
}

// ---------------------------------------------------------------- temas (archivo para compartir)
const THEME_KEYS: [(&str, bool); 3] = [("acento", false), ("texto", true), ("estilo", true)];

fn theme_text() -> String {
    let w = std::fs::read_to_string(sys::config_dir() + "\\widgets.ini").unwrap_or_default();
    let get_w = |k: &str| w.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()));
    let mut s = String::from("# Tema de Glassbar\n");
    for (k, in_widgets) in THEME_KEYS {
        let v = if in_widgets { get_w(k) } else { sys::config_value(k) };
        if let Some(v) = v.filter(|v| !v.is_empty()) { s += &format!("{k} = {v}\n"); }
    }
    s
}

/// Valores admitidos de un tema importado (lo demás se ignora: un archivo ajeno no puede tocar nada más).
fn valid(k: &str, v: &str) -> bool {
    match k {
        "acento" => v.eq_ignore_ascii_case("windows") || (v.starts_with('#') && v.len() == 7 && v[1..].chars().all(|c| c.is_ascii_hexdigit())),
        "texto" => matches!(v, "auto" | "oscuro" | "claro"),
        "estilo" => matches!(v, "flotante" | "tarjeta"),
        _ => false,
    }
}

fn apply_theme(txt: &str) -> bool {
    let mut any = false;
    for l in txt.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        let Some(&(_, in_widgets)) = THEME_KEYS.iter().find(|x| x.0 == k) else { continue };
        if !valid(k, v) { continue; }
        if in_widgets { desk::set_ini_value(k, v); } else { sys::set_config_value(k, v); }
        any = true;
    }
    any
}

fn dialog(save: bool) -> Option<String> {
    // Al importar también se aceptan los temas exportados cuando la app se llamaba macbar
    dialogo(save, i18n::t("Tema de Glassbar"), if save { "*.glassbartema" } else { "*.glassbartema;*.macbartema" }, "mi-tema.glassbartema", "glassbartema",
        i18n::t(if save { "Exportar tema" } else { "Importar tema" }))
}

fn dialogo(save: bool, filtro: &str, patron: &str, archivo: &str, ext: &str, titulo: &str) -> Option<String> {
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    unsafe {
        let name = HSTRING::from(filtro);
        let pat = HSTRING::from(patron);
        let spec = [COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pat.as_ptr()) }];
        let dlg: IFileDialog = if save {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = d.SetFileName(&HSTRING::from(archivo));
            let _ = d.SetDefaultExtension(&HSTRING::from(ext));
            d.into()
        } else {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            d.into()
        };
        let _ = dlg.SetFileTypes(&spec);
        let _ = dlg.SetTitle(&HSTRING::from(titulo));
        dlg.Show(None).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        (!path.is_empty()).then_some(path)
    }
}

pub fn export_theme() {
    let txt = theme_text();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Some(p) = dialog(true) { let _ = std::fs::write(p, txt); }
    });
}

pub fn import_theme() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(p) = dialog(false) else { return };
        // Un tema es un archivo pequeño: uno enorme no es un tema
        if std::fs::metadata(&p).map(|m| m.len() > 4096).unwrap_or(true) { return; }
        let Ok(txt) = std::fs::read_to_string(&p) else { return };
        if apply_theme(&txt) { relaunch(); }
    });
}

// ---------------------------------------------------------------- toda la configuración en un archivo
/// Lo que no viaja: cachés, registros, el estado de la barra de Windows de este equipo y lo que es
/// privado o solo vale aquí (el portapapeles va cifrado con esta cuenta y no está en la lista: no es texto).
fn no_viaja(n: &str) -> bool {
    n.ends_with("_cache.txt") || n.starts_with("barra_windows") || ["search_recent.txt", "aprendido.txt"].contains(&n)
}

/// ¿Nombre admitido en una copia? Solo `.ini` y `.txt` sueltos con nombre sencillo.
pub fn nombre_de_copia(n: &str) -> bool {
    let (base, ext) = n.rsplit_once('.').unwrap_or((n, ""));
    (ext == "ini" || ext == "txt") && !base.is_empty() && base.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !no_viaja(n)
}

const CABECERA: &str = "glassbar-config 1\n";

/// Archivos → texto: «=== nombre bytes» y el contenido tal cual.
pub fn empaquetar(archivos: &[(String, String)]) -> String {
    let mut s = CABECERA.to_string();
    for (n, c) in archivos { s += &format!("=== {n} {}\n{c}\n", c.len()); }
    s
}

pub fn desempaquetar(s: &str) -> Option<Vec<(String, String)>> {
    let mut r = s.strip_prefix(CABECERA)?;
    let mut out = Vec::new();
    while !r.is_empty() {
        let (cab, resto) = r.split_once('\n')?;
        let (n, len) = cab.strip_prefix("=== ")?.rsplit_once(' ')?;
        let len: usize = len.parse().ok()?;
        if !nombre_de_copia(n) || len > 1 << 20 || resto.len() < len + 1 || !resto.is_char_boundary(len) { return None; }
        out.push((n.to_string(), resto[..len].to_string()));
        r = &resto[len + 1..];
    }
    Some(out)
}

pub fn exportar_todo() {
    let txt = empaquetar(&archivos_de_copia(&sys::config_dir()));
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Some(p) = dialogo(true, i18n::t("Configuración de Glassbar"), "*.glassbarconfig", "glassbar.glassbarconfig", "glassbarconfig", i18n::t("Exportar toda la configuración")) {
            let _ = std::fs::write(p, txt);
        }
    });
}

/// Lo que se lleva una copia: los archivos de la carpeta que viajan, por nombre.
fn archivos_de_copia(dir: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        (e.path().is_file() && nombre_de_copia(&n) && e.metadata().is_ok_and(|m| m.len() <= 1 << 20)).then(|| Some((n, std::fs::read_to_string(e.path()).ok()?))).flatten()
    }).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Al cambiar de versión: `copias\antes_de_<versión>.glassbarconfig`, quedándose con las 3 últimas.
pub fn copia_al_actualizar(version_anterior: &str) { copia_en(&sys::config_dir(), version_anterior) }

fn copia_en(base: &str, version_anterior: &str) {
    let v = archivos_de_copia(base);
    if v.is_empty() || !version_anterior.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') { return; }
    let dir = format!("{base}\\copias");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(format!("{dir}\\antes_de_{version_anterior}.glassbarconfig"), empaquetar(&v));
    let mut viejas: Vec<_> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".glassbarconfig"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect()).unwrap_or_default();
    viejas.sort();
    while viejas.len() > 3 { let _ = std::fs::remove_file(viejas.remove(0).1); }
}

/// Pone la configuración de un archivo (la de ahora queda en `antes_de_importar\`) y reabre Glassbar.
pub fn importar_todo() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(p) = dialogo(false, i18n::t("Configuración de Glassbar"), "*.glassbarconfig", "", "glassbarconfig", i18n::t("Importar toda la configuración")) else { return };
        if std::fs::metadata(&p).map(|m| m.len() > 8 << 20).unwrap_or(true) { return; }
        let Some(v) = std::fs::read_to_string(&p).ok().and_then(|t| desempaquetar(&t)) else { return };
        if v.is_empty() { return; }
        let dir = sys::config_dir();
        let copia = format!("{dir}\\antes_de_importar");
        let _ = std::fs::create_dir_all(&copia);
        for (n, c) in &v {
            let destino = format!("{dir}\\{n}");
            let _ = std::fs::copy(&destino, format!("{copia}\\{n}"));
            let _ = std::fs::write(&destino, c);
        }
        relaunch();
    });
}

// ---------------------------------------------------------------- temas por enlace (galería de la web)
/// `%XX` → byte (y `+` → espacio), en UTF-8.
fn desescapar(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => { out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap_or(b'?')); i += 2; }
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Un enlace `glassbar://tema?nombre=Rosa&acento=%23EC4899&texto=auto&estilo=flotante` → (nombre, claves
/// válidas). Lo que no es del tema o no tiene un valor admitido se descarta; sin ninguna clave, None.
pub fn leer_enlace(url: &str) -> Option<(String, Vec<(&'static str, String)>)> {
    let resto = url.trim().trim_matches('"');
    let l = resto.to_ascii_lowercase();
    let q = if l.starts_with("glassbar://tema?") { &resto[16..] } else if l.starts_with("glassbar://tema/?") { &resto[17..] } else { return None };
    let mut nombre = String::new();
    let mut claves: Vec<(&'static str, String)> = Vec::new();
    for par in q.split('&') {
        let Some((k, v)) = par.split_once('=') else { continue };
        let (k, v) = (desescapar(k), desescapar(v));
        if k == "nombre" || k == "name" {
            nombre = v.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string();
            continue;
        }
        if let Some(&(kk, _)) = THEME_KEYS.iter().find(|x| x.0 == k) {
            if valid(kk, &v) && !claves.iter().any(|c| c.0 == kk) { claves.push((kk, v)); }
        }
    }
    (!claves.is_empty()).then_some((nombre, claves))
}

/// `glassbar.exe --enlace <url>`: pregunta y, si sí, pone el tema y reabre la barra (si estaba abierta).
pub fn instalar_enlace(url: &str) -> i32 {
    unsafe {
        let Some((nombre, claves)) = leer_enlace(url) else {
            MessageBoxW(None, &HSTRING::from(i18n::t("Este enlace no es un tema de Glassbar.")), w!("Glassbar"), MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);
            return 1;
        };
        let detalle: Vec<String> = claves.iter().map(|(k, v)| format!("{} {v}", i18n::t(match *k { "acento" => "Acento", "texto" => "Texto", _ => "Estilo" }))).collect();
        let titulo = if nombre.is_empty() { i18n::t("este tema").to_string() } else { format!("«{nombre}»") };
        let txt = format!("{}\n\n{}", i18n::tf("¿Poner {} en Glassbar?", &[&titulo]), detalle.join("\n"));
        if MessageBoxW(None, &HSTRING::from(txt), w!("Glassbar"), MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND) != IDYES { return 0; }
        let txt: String = claves.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        if !apply_theme(&txt) { return 1; }
        // La barra abierta lee los ajustes al arrancar: se cierra y se vuelve a abrir con el tema puesto
        let abiertas = crate::instalar::cerrar_instancias();
        for exe in abiertas { crate::instalar::lanzar(&exe, true); }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlaces_de_tema() {
        let (n, c) = leer_enlace("glassbar://tema?nombre=Rosa%20pastel&acento=%23EC4899&texto=claro&estilo=tarjeta").unwrap();
        assert_eq!(n, "Rosa pastel");
        assert_eq!(c, vec![("acento", "#EC4899".to_string()), ("texto", "claro".to_string()), ("estilo", "tarjeta".to_string())]);
        // Con comillas y la barra que añaden algunos navegadores
        assert_eq!(leer_enlace("\"glassbar://tema/?acento=windows\"").unwrap().1, vec![("acento", "windows".to_string())]);
        // Lo ajeno al tema o con valores no admitidos no pasa
        assert_eq!(leer_enlace("glassbar://tema?acento=%23EC4899&ciudad=Madrid&texto=rojo").unwrap().1.len(), 1);
        assert_eq!(leer_enlace("glassbar://tema?ciudad=Madrid"), None);
        assert_eq!(leer_enlace("glassbar://otra?acento=%23EC4899"), None);
        assert_eq!(leer_enlace("https://tema?acento=%23EC4899"), None);
        // Un % suelto al final no rompe nada
        assert_eq!(leer_enlace("glassbar://tema?nombre=x%&acento=windows").unwrap().0, "x%");
    }

    #[test]
    fn theme_values() {
        assert!(valid("acento", "#8B5CF6"));
        assert!(valid("acento", "windows"));
        assert!(!valid("acento", "#8B5CF"));
        assert!(!valid("acento", "rojo"));
        assert!(valid("texto", "oscuro"));
        assert!(!valid("ciudad", "Madrid"));
        assert_eq!(resolve("#EC4899"), 0xEC4899);
        assert_eq!(resolve("basura"), 0x3B82F5);
    }
}

#[cfg(test)]
mod copia_completa {
    #[test]
    fn ida_y_vuelta() {
        let v = vec![("config.ini".to_string(), "acento=fondo\n=== falso 3\n".to_string()), ("notas.txt".to_string(), "¡Hola!\nsin salto final".to_string())];
        let t = super::empaquetar(&v);
        assert_eq!(super::desempaquetar(&t), Some(v));
        // Nombres raros, cachés o rutas: fuera
        assert!(super::desempaquetar("glassbar-config 1\n=== ../x.ini 1\na\n").is_none());
        assert!(!super::nombre_de_copia("noticias_cache.txt") && !super::nombre_de_copia("barra_windows_oculta.ini") && !super::nombre_de_copia("a.exe"));
        assert!(super::nombre_de_copia("dock.ini") && super::nombre_de_copia("fragmentos.txt"));
        assert!(super::desempaquetar("otra cosa").is_none());
    }
}

#[cfg(test)]
mod copia_al_actualizar {
    #[test]
    fn deja_tres_y_se_puede_importar() {
        let raiz = std::env::temp_dir().join("gb_copia_actualizar");
        let _ = std::fs::remove_dir_all(&raiz);
        let dir = raiz.join("glassbar");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.ini"), "acento = azul\n").unwrap();
        std::fs::write(dir.join("noticias_cache.txt"), "no viaja").unwrap();
        for v in ["0.1.0", "0.2.0", "0.3.0", "0.4.0", "../malo"] {
            super::copia_en(&dir.to_string_lossy(), v);
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let copias = dir.join("copias");
        let mut n: Vec<String> = std::fs::read_dir(&copias).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        assert_eq!(n, ["antes_de_0.2.0.glassbarconfig", "antes_de_0.3.0.glassbarconfig", "antes_de_0.4.0.glassbarconfig"]);
        let v = super::desempaquetar(&std::fs::read_to_string(copias.join("antes_de_0.4.0.glassbarconfig")).unwrap()).unwrap();
        assert_eq!(v, vec![("config.ini".to_string(), "acento = azul\n".to_string())]);
        let _ = std::fs::remove_dir_all(&raiz);
    }
}
