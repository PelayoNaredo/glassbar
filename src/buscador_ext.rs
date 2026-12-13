//! Extensiones del buscador por script: un archivo `%APPDATA%\glassbar\buscador\<palabra>.<ext>`
//! (`.ps1`, `.cmd`, `.bat`, `.py`, `.js` o `.exe`) se llama al escribir «palabra lo que sea» en el buscador,
//! con «lo que sea» como argumento, y lo que devuelve en JSON sale como resultados:
//!
//! ```json
//! {"items": [{"title": "glassbar", "subtitle": "Rust · 12 ★", "arg": "https://github.com/PelayoNaredo/glassbar"}]}
//! ```
//!
//! (también vale el array suelto, sin `items`). Intro con un resultado: si `arg` es una dirección web o de
//! correo, se abre; si no, se copia. `"action": "copy"` u `"open"` lo fuerza (abrir solo web o correo).
//! Es el formato de los «Script Filter» de Alfred, así que muchos se aprovechan tal cual.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use crate::sys;

#[derive(Clone, Debug, PartialEq)]
pub struct Res { pub title: String, pub sub: String, pub arg: String, pub abrir: bool }

/// Estado de la última consulta: (consulta, resultados, ¿aún buscando?, error).
#[derive(Clone, Default)]
pub struct Estado { pub q: String, pub res: Vec<Res>, pub buscando: bool, pub error: Option<String> }

static ESTADO: Mutex<Option<Estado>> = Mutex::new(None);
static VUELTA: AtomicU64 = AtomicU64::new(0);
static LISTA: Mutex<(Option<Instant>, Vec<(String, String)>)> = Mutex::new((None, Vec::new()));

pub fn carpeta() -> String { sys::config_dir() + "\\buscador" }

// ---------------------------------------------------------------- puro
/// Palabra de un archivo de extensión: «gh.ps1» → «gh». Solo letras y números.
pub fn palabra(archivo: &str) -> Option<String> {
    let (stem, ext) = archivo.rsplit_once('.')?;
    if !["ps1", "cmd", "bat", "py", "js", "exe"].contains(&ext.to_ascii_lowercase().as_str()) { return None; }
    let p = stem.to_lowercase();
    (!p.is_empty() && p.len() <= 16 && p.chars().all(|c| c.is_alphanumeric())).then_some(p)
}

/// «gh glassbar» con la extensión «gh» → Some("glassbar"). Hace falta el espacio.
pub fn resto<'a>(q: &'a str, palabra: &str) -> Option<&'a str> {
    let q = q.trim_start();
    let (p, r) = q.split_once(' ')?;
    p.eq_ignore_ascii_case(palabra).then_some(r.trim_start())
}

fn es_direccion(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:")) && !s.contains(char::is_whitespace)
}

/// Resultados del JSON que devuelve la extensión (como mucho 20).
pub fn leer(json: &str) -> Vec<Res> {
    let cuerpo = match json.find("\"items\"") { Some(i) => &json[i..], None => json };
    let ini = match cuerpo.find('[') { Some(i) => i, None => return Vec::new() };
    crate::deskdata::json_objects(&cuerpo[ini..]).iter().filter_map(|o| {
        let title = crate::deskdata::jstr(o, "title")?.trim().to_string();
        if title.is_empty() { return None; }
        let arg = crate::deskdata::jstr(o, "arg").unwrap_or_else(|| title.clone());
        let abrir = match crate::deskdata::jstr(o, "action").as_deref() { Some("copy") => false, _ => es_direccion(&arg) } && es_direccion(&arg);
        Some(Res { sub: crate::deskdata::jstr(o, "subtitle").unwrap_or_default(), title, arg, abrir })
    }).take(20).collect()
}

// ---------------------------------------------------------------- ejecución
/// Extensiones de la carpeta (vuelve a mirar cada 5 s como mucho): (palabra, ruta).
fn lista() -> Vec<(String, String)> {
    let mut l = LISTA.lock().unwrap();
    if l.0.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
        l.1 = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            Some((palabra(&n)?, e.path().to_string_lossy().to_string()))
        }).collect()).unwrap_or_default();
        l.0 = Some(Instant::now());
    }
    l.1.clone()
}

/// ¿Esta consulta es para una extensión? (palabra, ruta, lo que va detrás)
pub fn para(q: &str) -> Option<(String, String, String)> {
    lista().into_iter().find_map(|(p, r)| resto(q, &p).map(|x| (p.clone(), r, x.to_string())))
}

/// Lo que hay para la consulta `q` (y la pide si es nueva). None si no es de una extensión.
pub fn resultados(q: &str) -> Option<Estado> {
    let (_, ruta, arg) = para(q)?;
    {
        let e = ESTADO.lock().unwrap();
        if let Some(e) = e.as_ref().filter(|e| e.q == q) { return Some(e.clone()); }
    }
    // Nueva: se pide tras un momento (si se sigue escribiendo, cuenta la última); mientras, lo anterior
    let v = VUELTA.fetch_add(1, Ordering::Relaxed) + 1;
    let previos = ESTADO.lock().unwrap().as_ref().map(|e| e.res.clone()).unwrap_or_default();
    let est = Estado { q: q.to_string(), res: previos, buscando: true, error: None };
    *ESTADO.lock().unwrap() = Some(est.clone());
    let q2 = q.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(180));
        if VUELTA.load(Ordering::Relaxed) != v { return; }
        let (prog, mut args) = crate::scripts::orden(&ruta);
        args.push(arg);
        let r = crate::scripts::ejecutar_con(&prog, &args, &carpeta(), 5);
        if VUELTA.load(Ordering::Relaxed) != v { return; }
        let est = match r {
            Ok(t) => Estado { q: q2, res: leer(&t), buscando: false, error: None },
            Err(e) => Estado { q: q2, res: Vec::new(), buscando: false, error: Some(e) },
        };
        *ESTADO.lock().unwrap() = Some(est);
        crate::popup::notify(crate::popup::Kind::Search);
    });
    Some(est)
}

/// Abre o copia un resultado (lo que va en `target`: «o:» abrir, «c:» copiar).
pub fn usar(target: &str) {
    if let Some(u) = target.strip_prefix("o:") { if es_direccion(u) { sys::open(u); } }
    else if let Some(t) = target.strip_prefix("c:") { crate::deskw::copy_text(t); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_palabra_y_lo_que_va_detras() {
        assert_eq!(palabra("gh.ps1").as_deref(), Some("gh"));
        assert_eq!(palabra("Npm.cmd").as_deref(), Some("npm"));
        assert_eq!(palabra("mi script.ps1"), None);
        assert_eq!(palabra("notas.txt"), None);
        assert_eq!(resto("gh glassbar", "gh"), Some("glassbar"));
        assert_eq!(resto("GH  dos palabras", "gh"), Some("dos palabras"));
        assert_eq!(resto("ghost", "gh"), None);
        assert_eq!(resto("gh", "gh"), None);
    }

    #[test]
    fn el_json_se_lee_como_en_alfred() {
        let j = r#"{"items": [
            {"title": "glassbar", "subtitle": "Rust", "arg": "https://github.com/PelayoNaredo/glassbar"},
            {"title": "Copiar esto", "arg": "texto \"con comillas\""},
            {"title": "Forzar copia", "arg": "https://x.com", "action": "copy"},
            {"title": "Archivo no", "arg": "file:///C:/x.exe", "action": "open"},
            {"subtitle": "sin título"}
        ]}"#;
        let r = leer(j);
        assert_eq!(r.len(), 4);
        assert!(r[0].abrir && r[0].sub == "Rust");
        assert!(!r[1].abrir && r[1].arg == "texto \"con comillas\"");
        assert!(!r[2].abrir);
        assert!(!r[3].abrir);
        assert_eq!(leer(r#"[{"title":"suelto"}]"#)[0].arg, "suelto");
        assert!(leer("nada").is_empty());
    }
}
