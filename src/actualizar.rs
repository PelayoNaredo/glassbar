//! Buscar actualizaciones: lee la última versión publicada en GitHub (su API de releases), avisa en la
//! isla una vez por versión y, solo cuando el usuario pulsa «Actualizar» en Configuración → Acerca de,
//! descarga `glassbar.exe`, comprueba su tamaño y su SHA-256 contra lo que dice GitHub y lo abre con
//! `--instalar --silencioso --mantener-arranque` (el camino de siempre de la instalación: cierra esta
//! barra, cambia el exe y la vuelve a abrir). Nunca se instala nada sin que se pida.
//!
//! Solo lo hace la copia instalada (no la de «probar» ni un exe recién compilado), una vez al día como
//! mucho, y se puede apagar (`buscar_actualizaciones = no` en config.ini).

use crate::{i18n, instalar, sys};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const API: &str = "https://api.github.com/repos/PelayoNaredo/glassbar/releases/latest";
/// Canal beta: las últimas publicadas, también las previas.
const API_BETA: &str = "https://api.github.com/repos/PelayoNaredo/glassbar/releases?per_page=10";

/// ¿Ofrecer también las versiones previas (beta)?
pub fn beta() -> bool { sys::config_value("canal_beta").is_some_and(|v| v == "1") }
pub fn set_beta(on: bool) {
    if on { sys::set_config_value("canal_beta", "1"); } else { sys::remove_config_value("canal_beta"); }
    comprobar(false);
}

/// La más nueva de una lista de `releases` (con previas): la de versión más alta que sea válida.
pub fn leer_beta(json: &str) -> Option<Release> {
    objetos(json).into_iter().filter_map(|o| leer_rel(o, true)).max_by(|a, b| {
        if mas_nueva(&a.version, &b.version) { std::cmp::Ordering::Greater } else if mas_nueva(&b.version, &a.version) { std::cmp::Ordering::Less } else { std::cmp::Ordering::Equal }
    })
}
const EXE: &str = "glassbar.exe";
/// Entre comprobaciones automáticas.
const CADA: u64 = 24 * 3600;
/// Tras arrancar, se espera un poco (que no compita con lo demás al iniciar sesión).
const ESPERA_INICIAL: Duration = Duration::from_secs(90);

/// Una versión publicada con su `glassbar.exe`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// «0.10.0» (sin la v)
    pub version: String,
    pub url: String,
    pub size: u64,
    /// SHA-256 en hexadecimal, en minúsculas
    pub sha256: String,
}

// ---------------------------------------------------------------- lectura del JSON (pura)
/// Campos del nivel de arriba de un objeto JSON (`{…}`): nombre y valor en crudo (las cadenas, sin comillas
/// ni escapes que no sean `\"` y `\\`). Lo de dentro de objetos y listas se devuelve en crudo.
pub(crate) fn campos(obj: &str) -> Vec<(String, String)> {
    let b = obj.as_bytes();
    let mut out = Vec::new();
    let Some(mut i) = obj.find('{').map(|p| p + 1) else { return out };
    // Lee una cadena que empieza en `i` (en la comilla): (contenido, índice tras la comilla de cierre)
    let cadena = |mut i: usize| -> Option<(String, usize)> {
        let mut s = String::new();
        i += 1;
        let mut ini = i;
        while i < b.len() {
            match b[i] {
                b'\\' if i + 1 < b.len() => { s.push_str(&obj[ini..i]); s.push(b[i + 1] as char); i += 2; ini = i; }
                b'"' => { s.push_str(&obj[ini..i]); return Some((s, i + 1)); }
                _ => i += 1,
            }
        }
        None
    };
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') { i += 1; }
        if i >= b.len() || b[i] == b'}' || b[i] != b'"' { break; }
        let Some((k, j)) = cadena(i) else { break };
        i = j;
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b':') { i += 1; }
        if i >= b.len() { break; }
        if b[i] == b'"' {
            let Some((v, j)) = cadena(i) else { break };
            out.push((k, v));
            i = j;
        } else {
            // Número, true/false/null, objeto o lista: hasta la coma o la llave del nivel de arriba
            let ini = i;
            let mut prof = 0i32;
            let mut en_cadena = false;
            while i < b.len() {
                let c = b[i];
                if en_cadena {
                    if c == b'\\' { i += 1; } else if c == b'"' { en_cadena = false; }
                } else {
                    match c {
                        b'"' => en_cadena = true,
                        b'{' | b'[' => prof += 1,
                        b'}' | b']' if prof == 0 => break,
                        b'}' | b']' => prof -= 1,
                        b',' if prof == 0 => break,
                        _ => {}
                    }
                }
                i += 1;
            }
            out.push((k, obj[ini..i.min(b.len())].trim().to_string()));
        }
    }
    out
}

/// Los objetos de una lista JSON (`[{…},{…}]`), en crudo.
pub(crate) fn objetos(lista: &str) -> Vec<&str> {
    let b = lista.as_bytes();
    let mut out = Vec::new();
    let (mut prof, mut ini, mut en_cadena, mut i) = (0i32, 0usize, false, 0usize);
    while i < b.len() {
        let c = b[i];
        if en_cadena {
            if c == b'\\' { i += 1; } else if c == b'"' { en_cadena = false; }
        } else {
            match c {
                b'"' => en_cadena = true,
                b'{' => { if prof == 0 { ini = i; } prof += 1; }
                b'}' => { prof -= 1; if prof == 0 { out.push(&lista[ini..=i]); } }
                _ => {}
            }
        }
        i += 1;
    }
    out
}

/// La release de la respuesta de `releases/latest`, si trae `glassbar.exe` con su SHA-256. Los borradores y
/// las versiones previas no cuentan.
pub fn leer(json: &str) -> Option<Release> { leer_rel(json, false) }

fn leer_rel(json: &str, previas: bool) -> Option<Release> {
    let top = campos(json);
    let get = |k: &str| top.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    if get("draft") == Some("true") || (!previas && get("prerelease") == Some("true")) { return None; }
    let tag = get("tag_name")?;
    instalar::version(tag)?;
    let assets = get("assets")?;
    for a in objetos(assets) {
        let f = campos(a);
        let g = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        if g("name").as_deref() != Some(EXE) { continue; }
        let url = g("browser_download_url")?;
        // Solo de las descargas de este repositorio en GitHub
        if !url.starts_with("https://github.com/PelayoNaredo/glassbar/releases/download/") { return None; }
        let size = g("size")?.parse().ok()?;
        let sha = g("digest")?.strip_prefix("sha256:")?.to_lowercase();
        if sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
        return Some(Release { version: tag.trim().trim_start_matches(['v', 'V']).to_string(), url, size, sha256: sha });
    }
    None
}

/// ¿`otra` es más nueva que `propia`?
pub fn mas_nueva(otra: &str, propia: &str) -> bool {
    // A igual número, la final es más nueva que su beta (0.13.0 > 0.13.0-beta.2)
    let previa = |s: &str| s.trim().trim_start_matches(['v', 'V']).contains('-');
    matches!((instalar::version(otra), instalar::version(propia)), (Some(a), Some(b)) if a > b || (a == b && previa(propia) && !previa(otra)))
}

/// SHA-256 en hexadecimal.
pub fn sha256(datos: &[u8]) -> String {
    use windows::Win32::Security::Cryptography::*;
    let mut h = [0u8; 32];
    unsafe { let _ = BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, datos, &mut h); }
    h.iter().map(|b| format!("{b:02x}")).collect()
}

// ---------------------------------------------------------------- red
/// GET por HTTPS (sigue las redirecciones, como la de GitHub a su almacén de ficheros). Solo vale una
/// respuesta 200; `max`: tope de bytes.
fn get(url: &str, max: usize) -> Result<Vec<u8>, String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;
    let rest = url.strip_prefix("https://").ok_or("url")?;
    let (host, path) = rest.split_at(rest.find('/').ok_or("url")?);
    let ua = HSTRING::from(format!("Glassbar/{}", env!("CARGO_PKG_VERSION")));
    unsafe {
        let s = WinHttpOpen(&ua, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if s.is_null() { return Err("WinHttpOpen".into()); }
        let _ = WinHttpSetTimeouts(s, 10_000, 10_000, 15_000, 30_000);
        let c = WinHttpConnect(s, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let r = if c.is_null() { std::ptr::null_mut() } else {
            WinHttpOpenRequest(c, &HSTRING::from("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)
        };
        let cab: Vec<u16> = "Accept: application/vnd.github+json, application/octet-stream\r\n".encode_utf16().collect();
        let mut res = Err(i18n::t("Sin conexión").to_string());
        if !r.is_null() && WinHttpSendRequest(r, Some(&cab), None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(r, std::ptr::null_mut()).is_ok() {
            let mut code = 0u32;
            let mut len = 4u32;
            let _ = WinHttpQueryHeaders(r, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut u32 as _), &mut len, std::ptr::null_mut());
            if code != 200 {
                res = Err(format!("HTTP {code}"));
            } else {
                let mut out = Vec::new();
                res = loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(r, &mut avail).is_err() { break Err(i18n::t("Se cortó la descarga").to_string()); }
                    if avail == 0 { break Ok(std::mem::take(&mut out)); }
                    let mut buf = vec![0u8; avail as usize];
                    let mut read = 0u32;
                    if WinHttpReadData(r, buf.as_mut_ptr() as _, avail, &mut read).is_err() { break Err(i18n::t("Se cortó la descarga").to_string()); }
                    out.extend_from_slice(&buf[..read as usize]);
                    if out.len() > max { break Err(i18n::t("La descarga es demasiado grande").to_string()); }
                };
            }
        }
        for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
        res
    }
}

// ---------------------------------------------------------------- estado
/// 0 = nada; 1 = comprobando; 2 = al día; 3 = hay una nueva; 4 = descargando; 5 = falló
static ESTADO: AtomicU8 = AtomicU8::new(0);
static NUEVA: Mutex<Option<Release>> = Mutex::new(None);
static ERROR: Mutex<String> = Mutex::new(String::new());

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Estado { #[default] Nada, Comprobando, AlDia, Nueva(String), Descargando, Fallo(String) }

pub fn estado() -> Estado {
    match ESTADO.load(Ordering::Relaxed) {
        1 => Estado::Comprobando,
        2 => Estado::AlDia,
        3 => NUEVA.lock().unwrap().as_ref().map(|r| Estado::Nueva(r.version.clone())).unwrap_or(Estado::Nada),
        4 => Estado::Descargando,
        5 => Estado::Fallo(ERROR.lock().unwrap().clone()),
        _ => Estado::Nada,
    }
}

/// Versión nueva que hay (para el aviso de la isla).
pub fn nueva() -> Option<String> { NUEVA.lock().unwrap().as_ref().map(|r| r.version.clone()) }

/// «Buscar actualizaciones» (activado si no se dice lo contrario).
pub fn activo() -> bool { !sys::config_value("buscar_actualizaciones").is_some_and(|v| v.eq_ignore_ascii_case("no")) }
pub fn set_activo(on: bool) {
    if on { sys::remove_config_value("buscar_actualizaciones"); } else { sys::set_config_value("buscar_actualizaciones", "no"); }
    if on { comprobar(false); }
}

/// ¿Puede actualizarse sola esta copia? (la instalada; no un exe suelto ni uno recién compilado)
pub fn puede() -> bool { FINGIDA.load(Ordering::Relaxed) || (instalar::instalada() && !instalar::de_desarrollo(&instalar::exe_actual().to_string_lossy())) }

/// Render fuera de pantalla (`panelshot`): como si esta copia estuviera instalada y hubiera salido `v`.
static FINGIDA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn fingir(v: Option<&str>) {
    FINGIDA.store(true, Ordering::Relaxed);
    match v {
        Some(v) => {
            *NUEVA.lock().unwrap() = Some(Release { version: v.into(), url: String::new(), size: 0, sha256: String::new() });
            ESTADO.store(3, Ordering::Relaxed);
        }
        None => { *NUEVA.lock().unwrap() = None; ESTADO.store(2, Ordering::Relaxed); }
    }
}

fn ahora() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

fn avisar_config() { crate::repaint_bar(); crate::settings::refresh(); }

/// Comprueba ahora (en otro hilo). `aviso`: enseñar el aviso de la isla si hay una nueva que no se avisó.
pub fn comprobar(aviso: bool) {
    // Ni dos a la vez ni en mitad de una descarga
    if ESTADO.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |e| (e != 1 && e != 4).then_some(1)).is_err() { return; }
    avisar_config();
    std::thread::spawn(move || {
        let b = beta();
        let r = get(if b { API_BETA } else { API }, 2 * 1024 * 1024).and_then(|b| String::from_utf8(b).map_err(|e| e.to_string()));
        let leida = r.ok().as_deref().map(|j| if b { leer_beta(j) } else { leer(j) });
        // Solo cuenta si GitHub contestó: sin red al arrancar, se reintenta en la próxima hora
        if leida.is_some() { sys::set_config_value("actualizacion_comprobada", &ahora().to_string()); }
        match leida.flatten() {
            Some(rel) if mas_nueva(&rel.version, env!("CARGO_PKG_VERSION")) => {
                let v = rel.version.clone();
                *NUEVA.lock().unwrap() = Some(rel);
                ESTADO.store(3, Ordering::Relaxed);
                // Una vez por versión
                // (en modo presentación no se enseña: queda para la próxima)
                if aviso && !crate::profiles::presenting() && sys::config_value("actualizacion_avisada").as_deref() != Some(v.as_str()) {
                    sys::set_config_value("actualizacion_avisada", &v);
                    crate::live::show(crate::live::Hud::Update, 6000);
                }
            }
            Some(_) => ESTADO.store(2, Ordering::Relaxed),
            // Si ya se sabía de una nueva, se sigue ofreciendo
            None if NUEVA.lock().unwrap().is_some() => ESTADO.store(3, Ordering::Relaxed),
            None => { *ERROR.lock().unwrap() = i18n::t("No se pudo comprobar").to_string(); ESTADO.store(5, Ordering::Relaxed); }
        }
        avisar_config();
    });
}

/// Al arrancar: si toca, comprueba tras un rato y luego una vez al día.
pub fn empezar() {
    if !puede() { return; }
    std::thread::spawn(|| {
        std::thread::sleep(ESPERA_INICIAL);
        loop {
            let ultima = sys::config_value("actualizacion_comprobada").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
            if activo() && ahora().saturating_sub(ultima) >= CADA { comprobar(true); }
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

/// «Actualizar»: descarga, comprueba y abre el exe nuevo, que cierra esta barra y se instala en su sitio.
pub fn actualizar() {
    let Some(rel) = NUEVA.lock().unwrap().clone() else { return };
    if !puede() || ESTADO.swap(4, Ordering::Relaxed) == 4 { return; }
    avisar_config();
    std::thread::spawn(move || {
        let res = (|| -> Result<(), String> {
            let datos = get(&rel.url, 64 * 1024 * 1024)?;
            if datos.len() as u64 != rel.size || sha256(&datos) != rel.sha256 {
                return Err(i18n::t("La descarga no coincide con la publicada").to_string());
            }
            let dir = std::env::temp_dir().join(format!("glassbar-{}", rel.version));
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let exe = dir.join(EXE);
            std::fs::write(&exe, &datos).map_err(|e| e.to_string())?;
            // Se vuelve a leer del disco: lo que se abre es exactamente lo comprobado
            if std::fs::read(&exe).map(|d| sha256(&d)).ok().as_deref() != Some(rel.sha256.as_str()) {
                return Err(i18n::t("La descarga no coincide con la publicada").to_string());
            }
            std::process::Command::new(&exe).current_dir(&dir).args(["--instalar", "--silencioso", "--mantener-arranque"]).spawn().map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = res {
            *ERROR.lock().unwrap() = e;
            ESTADO.store(5, Ordering::Relaxed);
            avisar_config();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{"url":"x","tag_name":"v0.10.0","name":"Glassbar v0.10.0","draft":false,"prerelease":false,
      "author":{"login":"a","name":"no"},"body":"llaves {sueltas} y \"comillas\", y una coma",
      "assets":[{"name":"glassbar-v0.10.0-windows-x64.zip","size":10,"digest":"sha256:00","browser_download_url":"https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/g.zip"},
        {"url":"u","uploader":{"login":"b","name":"glassbar.exe"},"name":"glassbar.exe","size":3458560,
         "digest":"sha256:71798232CD027E276A11A3163290BDFFDBDB84D3BCF17F57742FBD7B12C40AA1",
         "browser_download_url":"https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/glassbar.exe"}]}"#;

    #[test]
    fn canal_beta() {
        let beta = JSON.replace("v0.10.0", "v0.11.0-beta.1").replace("\"prerelease\":false", "\"prerelease\":true");
        // Sin beta, una previa no cuenta; con beta, gana la más alta de la lista
        assert!(leer(&beta).is_none());
        let lista = format!("[{JSON},{beta}]");
        assert_eq!(leer_beta(&lista).unwrap().version, "0.11.0-beta.1");
        // La final es más nueva que su beta, y no al revés
        assert!(mas_nueva("0.11.0", "0.11.0-beta.1"));
        assert!(!mas_nueva("0.11.0-beta.1", "0.11.0"));
        assert!(mas_nueva("0.11.0-beta.1", "0.10.0"));
    }

    #[test]
    fn lee_la_release() {
        let r = leer(JSON).unwrap();
        assert_eq!(r.version, "0.10.0");
        assert_eq!(r.size, 3458560);
        assert_eq!(r.sha256, "71798232cd027e276a11a3163290bdffdbdb84d3bcf17f57742fbd7b12c40aa1");
        assert!(r.url.ends_with("/glassbar.exe"));
    }

    #[test]
    fn rechaza_lo_raro() {
        // Previa, sin SHA-256 o desde otro sitio: nada
        assert!(leer(&JSON.replace("\"prerelease\":false", "\"prerelease\":true")).is_none());
        assert!(leer(&JSON.replace("sha256:71798232", "md5:71798232")).is_none());
        assert!(leer(&JSON.replace("https://github.com/PelayoNaredo/glassbar/releases/download/v0.10.0/glassbar.exe", "https://evil.example/glassbar.exe")).is_none());
        assert!(leer("no es json").is_none());
    }

    #[test]
    fn versiones() {
        assert!(mas_nueva("0.10.0", "0.9.0"));
        assert!(mas_nueva("v1.0", "0.9.9"));
        assert!(!mas_nueva("0.9.0", "0.9.0"));
        assert!(!mas_nueva("0.8.1", "0.9.0"));
        assert!(!mas_nueva("raro", "0.9.0"));
    }

    /// Contra GitHub de verdad (red): `cargo test -- --ignored red_real`
    #[test]
    #[ignore]
    fn red_real() {
        let json = String::from_utf8(get(API, 512 * 1024).unwrap()).unwrap();
        let r = leer(&json).expect("la última release trae glassbar.exe con su SHA-256");
        let datos = get(&r.url, 64 * 1024 * 1024).unwrap();
        assert_eq!(datos.len() as u64, r.size);
        assert_eq!(sha256(&datos), r.sha256);
        assert!(&datos[..2] == b"MZ");
    }

    #[test]
    fn sha() {
        assert_eq!(sha256(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
