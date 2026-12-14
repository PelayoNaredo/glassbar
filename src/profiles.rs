//! Profiles (copies of `config.ini` + `widgets.ini`), shareable themes (`.glassbartema`), presentation
//! mode, and full-config export/import.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32};

pub const NAMES: [&str; 3] = ["Trabajo", "Ocio", "Personal"];
const FILES: [&str; 2] = ["config.ini", "widgets.ini"];

fn root() -> String { sys::config_dir() + "\\perfiles" }
fn pdir(i: usize) -> String { format!("{}\\{}", root(), NAMES[i]) }
fn active_path() -> String { root() + "\\activo.txt" }

/// Profile in use (if one was chosen).
pub fn active() -> Option<usize> {
    let n = std::fs::read_to_string(active_path()).ok()?;
    NAMES.iter().position(|x| *x == n.trim())
}
fn set_active(i: usize) { let _ = std::fs::create_dir_all(root()); let _ = std::fs::write(active_path(), NAMES[i]); }

/// Does it have anything saved yet?
pub fn exists(i: usize) -> bool { FILES.iter().any(|f| std::path::Path::new(&format!("{}\\{f}", pdir(i))).exists()) }

fn copy_set(from: &str, to: &str) {
    let _ = std::fs::create_dir_all(to);
    for f in FILES {
        let (s, d) = (format!("{from}\\{f}"), format!("{to}\\{f}"));
        if std::path::Path::new(&s).exists() { let _ = std::fs::copy(&s, &d); } else { let _ = std::fs::remove_file(&d); }
    }
}

/// Profile picked from the menu. Empty: save the current state into it. Otherwise save the current one
/// and load that one (Glassbar restarts to apply everything at once).
pub fn choose(i: usize) {
    if i >= NAMES.len() { return; }
    let cur = active();
    if cur == Some(i) { return; }
    if let Some(a) = cur { copy_set(&sys::config_dir(), &pdir(a)); }
    if exists(i) {
        // Focus mode isn't per profile: carry it over to the loaded one (pending restore too)
        let carried: Vec<(&str, Option<String>)> = CARRY_OVER_KEYS.iter().map(|k| (*k, sys::config_value(k))).collect();
        copy_set(&pdir(i), &sys::config_dir());
        sys::update_config_values(&carried.iter().map(|(k, v)| (*k, v.as_deref())).collect::<Vec<_>>());
        set_active(i);
        relaunch();
    } else {
        copy_set(&sys::config_dir(), &pdir(i));
        set_active(i);
        live::show(live::Hud::Profile(i as u8), 1800);
    }
}

/// config.ini keys kept when switching profile.
const CARRY_OVER_KEYS: [&str; 3] = ["enfoque_hasta", "enfoque_perfil", "enfoque_volver"];

pub fn open_folder() {
    let _ = std::fs::create_dir_all(root());
    sys::open(&root());
}

/// Saves the current state into the active profile, without switching.
pub fn save_active() {
    let Some(a) = active() else { return };
    copy_set(&sys::config_dir(), &pdir(a));
    live::show(live::Hud::Profile(a as u8), 1800);
}

/// Closes this instance and starts another (which waits for this one to release its slot).
pub fn relaunch() {
    if let Ok(exe) = std::env::current_exe() {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(exe).arg("--reinicio").creation_flags(0x0000_0008 /* DETACHED_PROCESS */).spawn();
    }
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CLOSE, WPARAM(0), LPARAM(0)); }
}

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

/// (name, color). The last two are computed: from the wallpaper (1) and Windows' accent (0).
pub const ACCENTS: [(&str, u32); 9] = [
    ("Azul", 0x3B82F5), ("Violeta", 0x8B5CF6), ("Rosa", 0xEC4899), ("Naranja", 0xF97316),
    ("Verde", 0x22C55E), ("Rojo", 0xEF4444), ("Grafito", 0x9CA3AF), ("Del fondo de pantalla", 1), ("Color de Windows", 0),
];
static ACCENT: AtomicU32 = AtomicU32::new(0x3B82F5);

/// Accent color with opacity `a`.
pub fn accent(a: f32) -> D2D1_COLOR_F {
    let c = ACCENT.load(Ordering::Relaxed);
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a }
}

/// The wallpaper changed: recompute the accent if it comes from it.
pub fn wallpaper_changed() {
    if sys::config_value("acento").is_some_and(|v| v.trim().eq_ignore_ascii_case("fondo")) {
        load_accent();
        unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
        desk::repaint_all();
    }
}

pub fn load_accent() { ACCENT.store(resolve(&sys::config_value("acento").unwrap_or_default()), Ordering::Relaxed); }

/// "#RRGGBB", "windows", "fondo" or empty (blue) → color.
fn resolve(v: &str) -> u32 {
    let v = v.trim();
    if v.eq_ignore_ascii_case("windows") { return windows_accent().unwrap_or(0x3B82F5); }
    if v.eq_ignore_ascii_case("fondo") { return crate::wallpaper::wallpaper_accent().unwrap_or(0x3B82F5); }
    u32::from_str_radix(v.trim_start_matches('#'), 16).ok().filter(|_| v.trim_start_matches('#').len() == 6).unwrap_or(0x3B82F5)
}

/// The accent chosen in Windows Personalization.
fn windows_accent() -> Option<u32> {
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut sz = 4u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut sz)).ok().ok()?;
    }
    // Stored as 0xAABBGGRR
    Some(((v & 0xFF) << 16) | (v & 0xFF00) | ((v >> 16) & 0xFF))
}

/// Index of the current accent in ACCENTS (None for a custom one).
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

/// (key, lives in widgets.ini). Keys after the first three (glass and font) came later: an older theme
/// without them resets them to defaults.
const THEME_KEYS: [(&str, bool); 9] = [
    ("acento", false), ("texto", true), ("estilo", true),
    ("cristal_desenfoque", false), ("cristal_tinte", false), ("cristal_borde", false), ("cristal_radio", false), ("cristal_sombra", false),
    ("tipografia", false),
];
/// How many of `THEME_KEYS` are the original ones.
const THEME_KEYS_V1: usize = 3;

/// A theme's effect on config.ini/widgets.ini: (key, Some(value) to set, None to remove = default).
/// Unknown keys or invalid values are ignored; missing newer keys are removed. No valid key: empty.
fn theme_changes(txt: &str) -> Vec<(&'static str, Option<String>)> {
    let mut v: Vec<(&'static str, Option<String>)> = Vec::new();
    for l in txt.lines() {
        let Some((k, val)) = l.split_once('=') else { continue };
        let (k, val) = (k.trim(), val.trim());
        let Some(&(kk, _)) = THEME_KEYS.iter().find(|x| x.0 == k) else { continue };
        if !valid(kk, val) || v.iter().any(|c| c.0 == kk) { continue; }
        // (defaults aren't written: they're removed, as when chosen in Settings)
        let is_default = crate::glass_theme::KEYS.iter().any(|c| c.0 == kk && val.parse::<usize>().ok() == Some(c.2))
            || (kk == "tipografia" && val.eq_ignore_ascii_case(crate::TYPEFACES[0].1));
        v.push((kk, (!is_default).then(|| val.to_string())));
    }
    if v.is_empty() { return v; }
    for &(k, _) in &THEME_KEYS[THEME_KEYS_V1..] {
        if !v.iter().any(|c| c.0 == k) { v.push((k, None)); }
    }
    v
}

fn theme_text() -> String {
    let w = std::fs::read_to_string(sys::config_dir() + "\\widgets.ini").unwrap_or_default();
    let get_w = |k: &str| w.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()));
    let mut s = String::from("# Tema de Glassbar\n");
    for (k, in_widgets) in THEME_KEYS {
        let v = if in_widgets { get_w(k) } else { sys::config_value(k) };
        // (defaults aren't in the files: not written, and importing restores the default)
        if let Some(v) = v.filter(|v| !v.is_empty() && valid(k, v)) { s += &format!("{k} = {v}\n"); }
    }
    s
}

/// Allowed values in an imported theme (anything else is ignored: a foreign file can't touch more).
fn valid(k: &str, v: &str) -> bool {
    match k {
        "acento" => v.eq_ignore_ascii_case("windows") || (v.starts_with('#') && v.len() == 7 && v[1..].chars().all(|c| c.is_ascii_hexdigit())),
        "texto" => matches!(v, "auto" | "oscuro" | "claro"),
        "estilo" => matches!(v, "flotante" | "tarjeta"),
        // Only fonts from the Settings list (an arbitrary name might not be installed)
        "tipografia" => crate::TYPEFACES.iter().any(|t| t.1.eq_ignore_ascii_case(v)),
        _ => crate::glass_theme::valid(k, v),
    }
}

fn apply_theme(txt: &str) -> bool {
    let changes = theme_changes(txt);
    // One write per file (not one per key)
    let mut widgets: Vec<(String, String)> = Vec::new();
    let mut config: Vec<(&str, Option<&str>)> = Vec::new();
    for (k, v) in &changes {
        let in_widgets = THEME_KEYS.iter().any(|x| x.0 == *k && x.1);
        match (v, in_widgets) {
            (Some(v), true) => widgets.push((k.to_string(), v.clone())),
            (v, _) => config.push((k, v.as_deref())),
        }
    }
    if !widgets.is_empty() { desk::set_ini_values(&widgets); }
    if !config.is_empty() { sys::update_config_values(&config); }
    crate::glass_theme::reload();
    !changes.is_empty()
}

fn dialog(save: bool) -> Option<String> {
    // Import also accepts themes exported back when the app was called macbar
    file_dialog(save, i18n::t("Tema de Glassbar"), if save { "*.glassbartema" } else { "*.glassbartema;*.macbartema" }, "mi-tema.glassbartema", "glassbartema",
        i18n::t(if save { "Exportar tema" } else { "Importar tema" }))
}

fn file_dialog(save: bool, filter_name: &str, pattern: &str, file_name: &str, ext: &str, title: &str) -> Option<String> {
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    unsafe {
        let name = HSTRING::from(filter_name);
        let pat = HSTRING::from(pattern);
        let spec = [COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pat.as_ptr()) }];
        let dlg: IFileDialog = if save {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let _ = d.SetFileName(&HSTRING::from(file_name));
            let _ = d.SetDefaultExtension(&HSTRING::from(ext));
            d.into()
        } else {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            d.into()
        };
        let _ = dlg.SetFileTypes(&spec);
        let _ = dlg.SetTitle(&HSTRING::from(title));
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
        // A theme is a small file: a huge one isn't a theme
        if std::fs::metadata(&p).map(|m| m.len() > 4096).unwrap_or(true) { return; }
        let Ok(txt) = std::fs::read_to_string(&p) else { return };
        if apply_theme(&txt) { relaunch(); }
    });
}

/// Files that don't travel: caches, logs, this machine's taskbar state and local-only data (the clipboard
/// history is encrypted per account and not text, so it isn't listed).
fn stays_local(n: &str) -> bool {
    n.ends_with("_cache.txt") || n.starts_with("barra_windows") || ["search_recent.txt", "aprendido.txt"].contains(&n)
}

/// Allowed name in a backup? Only top-level `.ini` and `.txt` with simple names.
pub fn is_copy_name(n: &str) -> bool {
    let (base, ext) = n.rsplit_once('.').unwrap_or((n, ""));
    (ext == "ini" || ext == "txt") && !base.is_empty() && base.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') && !stays_local(n)
}

const HEADER: &str = "glassbar-config 1\n";

/// Files → text: "=== name bytes" followed by the raw content.
pub fn pack(files: &[(String, String)]) -> String {
    let mut s = HEADER.to_string();
    for (n, c) in files { s += &format!("=== {n} {}\n{c}\n", c.len()); }
    s
}

pub fn unpack(s: &str) -> Option<Vec<(String, String)>> {
    let mut r = s.strip_prefix(HEADER)?;
    let mut out = Vec::new();
    while !r.is_empty() {
        let (head, rest) = r.split_once('\n')?;
        let (n, len) = head.strip_prefix("=== ")?.rsplit_once(' ')?;
        let len: usize = len.parse().ok()?;
        if !is_copy_name(n) || len > 1 << 20 || rest.len() < len + 1 || !rest.is_char_boundary(len) { return None; }
        out.push((n.to_string(), rest[..len].to_string()));
        r = &rest[len + 1..];
    }
    Some(out)
}

pub fn export_all() {
    let txt = pack(&backup_files(&sys::config_dir()));
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Some(p) = file_dialog(true, i18n::t("Configuración de Glassbar"), "*.glassbarconfig", "glassbar.glassbarconfig", "glassbarconfig", i18n::t("Exportar toda la configuración")) {
            let _ = std::fs::write(p, txt);
        }
    });
}

/// The folder's files that go into a backup, sorted by name.
fn backup_files(dir: &str) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        (e.path().is_file() && is_copy_name(&n) && e.metadata().is_ok_and(|m| m.len() <= 1 << 20)).then(|| Some((n, std::fs::read_to_string(e.path()).ok()?))).flatten()
    }).collect()).unwrap_or_default();
    v.sort();
    v
}

/// On version change: `copias\antes_de_<version>.glassbarconfig`, keeping the last 3.
pub fn backup_on_update(prev_version: &str) { backup_into(&sys::config_dir(), prev_version) }

fn backup_into(base: &str, prev_version: &str) {
    let v = backup_files(base);
    if v.is_empty() || !prev_version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') { return; }
    let dir = format!("{base}\\copias");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(format!("{dir}\\antes_de_{prev_version}.glassbarconfig"), pack(&v));
    let mut old: Vec<_> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".glassbarconfig"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect()).unwrap_or_default();
    old.sort();
    while old.len() > 3 { let _ = std::fs::remove_file(old.remove(0).1); }
}

/// Applies a config file (current one saved in `antes_de_importar\`) and restarts Glassbar.
pub fn import_all() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Some(p) = file_dialog(false, i18n::t("Configuración de Glassbar"), "*.glassbarconfig", "", "glassbarconfig", i18n::t("Importar toda la configuración")) else { return };
        if std::fs::metadata(&p).map(|m| m.len() > 8 << 20).unwrap_or(true) { return; }
        let Some(v) = std::fs::read_to_string(&p).ok().and_then(|t| unpack(&t)) else { return };
        if v.is_empty() { return; }
        let dir = sys::config_dir();
        let backup = format!("{dir}\\antes_de_importar");
        let _ = std::fs::create_dir_all(&backup);
        for (n, c) in &v {
            let dest = format!("{dir}\\{n}");
            let _ = std::fs::copy(&dest, format!("{backup}\\{n}"));
            let _ = std::fs::write(&dest, c);
        }
        relaunch();
    });
}

/// `%XX` → byte (and `+` → space), as UTF-8.
fn url_decode(s: &str) -> String {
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

/// `glassbar://tema?name=Rosa&accent=%23EC4899&text=auto&estilo=flotante` → (name, valid keys).
/// Non-theme keys or invalid values are dropped; None if no key survives.
pub fn parse_link(url: &str) -> Option<(String, Vec<(&'static str, String)>)> {
    let rest = url.trim().trim_matches('"');
    let l = rest.to_ascii_lowercase();
    let q = if l.starts_with("glassbar://tema?") { &rest[16..] } else if l.starts_with("glassbar://tema/?") { &rest[17..] } else { return None };
    let mut name = String::new();
    let mut keys: Vec<(&'static str, String)> = Vec::new();
    for pair in q.split('&') {
        let Some((k, v)) = pair.split_once('=') else { continue };
        let (k, v) = (url_decode(k), url_decode(v));
        if k == "nombre" || k == "name" {
            name = v.chars().filter(|c| !c.is_control()).take(40).collect::<String>().trim().to_string();
            continue;
        }
        if let Some(&(kk, _)) = THEME_KEYS.iter().find(|x| x.0 == k) {
            if valid(kk, &v) && !keys.iter().any(|c| c.0 == kk) { keys.push((kk, v)); }
        }
    }
    (!keys.is_empty()).then_some((name, keys))
}

/// "Acento #EC4899", "Sombra Marcada"…: a theme key as shown before applying it.
fn theme_key_label(k: &str, v: &str) -> String {
    use crate::glass_theme::*;
    let option = |n: &[&'static str]| v.trim().parse::<usize>().ok().and_then(|i| n.get(i).copied()).map(|s| i18n::t(s).to_string()).unwrap_or_else(|| v.to_string());
    let (label, value) = match k {
        "acento" => ("Acento", v.to_string()),
        "texto" => ("Texto", v.to_string()),
        "estilo" => ("Estilo", v.to_string()),
        "tipografia" => ("Tipografía", v.to_string()),
        "cristal_desenfoque" => ("Desenfoque", option(&BLUR.map(|d| d.0))),
        "cristal_tinte" => ("Tinte", option(&TINT.map(|d| d.0))),
        "cristal_borde" => ("Borde de luz", option(&BORDER.map(|d| d.0))),
        "cristal_radio" => ("Esquinas", option(&RADIUS.map(|d| d.0))),
        _ => ("Sombra", option(&SHADOW.map(|d| d.0))),
    };
    format!("{} {value}", i18n::t(label))
}

/// `glassbar.exe --link <url>`: asks, then applies the theme and restarts the bar if it was running.
pub fn install_link(url: &str) -> i32 {
    unsafe {
        let Some((name, keys)) = parse_link(url) else {
            MessageBoxW(None, &HSTRING::from(i18n::t("Este enlace no es un tema de Glassbar.")), w!("Glassbar"), MB_OK | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND);
            return 1;
        };
        let details: Vec<String> = keys.iter().map(|(k, v)| theme_key_label(k, v)).collect();
        let title = if name.is_empty() { i18n::t("este tema").to_string() } else { format!("«{name}»") };
        let txt = format!("{}\n\n{}", i18n::tf("¿Poner {} en Glassbar?", &[&title]), details.join("\n"));
        if MessageBoxW(None, &HSTRING::from(txt), w!("Glassbar"), MB_YESNO | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND) != IDYES { return 0; }
        let txt: String = keys.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        if !apply_theme(&txt) { return 1; }
        // The running bar reads settings at startup: close it and reopen with the theme applied
        let running = crate::install::close_instances();
        for exe in running { crate::install::launch(&exe, true); }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_links() {
        let (n, c) = parse_link("glassbar://tema?nombre=Rosa%20pastel&acento=%23EC4899&texto=claro&estilo=tarjeta").unwrap();
        assert_eq!(n, "Rosa pastel");
        assert_eq!(c, vec![("acento", "#EC4899".to_string()), ("texto", "claro".to_string()), ("estilo", "tarjeta".to_string())]);
        // Quotes and the trailing slash some browsers add
        assert_eq!(parse_link("\"glassbar://tema/?acento=windows\"").unwrap().1, vec![("acento", "windows".to_string())]);
        // Non-theme keys or invalid values are dropped
        assert_eq!(parse_link("glassbar://tema?acento=%23EC4899&ciudad=Madrid&texto=rojo").unwrap().1.len(), 1);
        assert_eq!(parse_link("glassbar://tema?ciudad=Madrid"), None);
        assert_eq!(parse_link("glassbar://otra?acento=%23EC4899"), None);
        assert_eq!(parse_link("https://tema?acento=%23EC4899"), None);
        // A stray trailing % breaks nothing
        assert_eq!(parse_link("glassbar://tema?nombre=x%&acento=windows").unwrap().0, "x%");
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
        // Glass and font
        assert!(valid("cristal_sombra", "0"));
        assert!(!valid("cristal_sombra", "9"));
        assert!(valid("tipografia", "Bahnschrift"));
        assert!(!valid("tipografia", "Comic Sans MS"));
    }

    #[test]
    fn themes_with_glass() {
        // An old theme (accent, text, style only): glass and font reset to defaults
        let c = theme_changes("# Tema de Glassbar\nacento = #EC4899\ntexto = claro\nestilo = tarjeta\n");
        assert_eq!(&c[..3], &[("acento", Some("#EC4899".to_string())), ("texto", Some("claro".to_string())), ("estilo", Some("tarjeta".to_string()))]);
        let removed: Vec<&str> = c[3..].iter().map(|x| { assert!(x.1.is_none()); x.0 }).collect();
        assert_eq!(removed, ["cristal_desenfoque", "cristal_tinte", "cristal_borde", "cristal_radio", "cristal_sombra", "tipografia"]);
        // A new one: given values are set, defaults removed, missing ones default
        let c = theme_changes("acento = windows\ncristal_sombra = 3\ncristal_tinte = 1\ntipografia = Bahnschrift\ncristal_radio = 7\n");
        assert!(c.contains(&("cristal_sombra", Some("3".into()))));
        assert!(c.contains(&("cristal_tinte", None)));
        assert!(c.contains(&("tipografia", Some("Bahnschrift".into()))));
        // (an invalid value is ignored and the key stays default)
        assert!(c.contains(&("cristal_radio", None)));
        assert!(c.contains(&("cristal_desenfoque", None)) && c.contains(&("cristal_borde", None)));
        assert_eq!(c.len(), 7);
        // Not a theme: touches nothing (not even glass)
        assert!(theme_changes("ciudad = Madrid\nhola\n").is_empty());
        // A gallery link with glass: the new keys travel too
        let (_, cl) = parse_link("glassbar://tema?nombre=X&acento=%23EC4899&cristal_desenfoque=2&cristal_borde=0&cristal_sombra=x").unwrap();
        assert_eq!(cl, vec![("acento", "#EC4899".to_string()), ("cristal_desenfoque", "2".to_string()), ("cristal_borde", "0".to_string())]);
        // and are labelled before applying
        assert_eq!(theme_key_label("cristal_desenfoque", "2"), format!("{} {}", i18n::t("Desenfoque"), i18n::t("Intenso")));
    }
}

#[cfg(test)]
mod full_backup {
    #[test]
    fn round_trip() {
        let v = vec![("config.ini".to_string(), "acento=fondo\n=== falso 3\n".to_string()), ("notas.txt".to_string(), "¡Hola!\nsin salto final".to_string())];
        let t = super::pack(&v);
        assert_eq!(super::unpack(&t), Some(v));
        // Odd names, caches or paths: rejected
        assert!(super::unpack("glassbar-config 1\n=== ../x.ini 1\na\n").is_none());
        assert!(!super::is_copy_name("noticias_cache.txt") && !super::is_copy_name("barra_windows_oculta.ini") && !super::is_copy_name("a.exe"));
        assert!(super::is_copy_name("dock.ini") && super::is_copy_name("fragmentos.txt"));
        assert!(super::unpack("otra cosa").is_none());
    }
}

#[cfg(test)]
mod backup_on_update {
    #[test]
    fn keeps_three_and_is_importable() {
        let root = std::env::temp_dir().join("gb_copia_actualizar");
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("glassbar");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.ini"), "acento = azul\n").unwrap();
        std::fs::write(dir.join("noticias_cache.txt"), "no viaja").unwrap();
        for v in ["0.1.0", "0.2.0", "0.3.0", "0.4.0", "../malo"] {
            super::backup_into(&dir.to_string_lossy(), v);
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        let backups = dir.join("copias");
        let mut n: Vec<String> = std::fs::read_dir(&backups).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        n.sort();
        assert_eq!(n, ["antes_de_0.2.0.glassbarconfig", "antes_de_0.3.0.glassbarconfig", "antes_de_0.4.0.glassbarconfig"]);
        let v = super::unpack(&std::fs::read_to_string(backups.join("antes_de_0.4.0.glassbarconfig")).unwrap()).unwrap();
        assert_eq!(v, vec![("config.ini".to_string(), "acento = azul\n".to_string())]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
