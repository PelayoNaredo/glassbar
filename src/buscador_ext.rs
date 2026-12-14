//! Search box script extensions: `%APPDATA%\glassbar\buscador\<word>.<ext>` runs on «word query» and its
//! JSON output (Alfred Script Filter format) becomes the results:
//!
//! ```json
//! {"items": [{"title": "glassbar", "subtitle": "Rust · 12 ★", "arg": "https://github.com/PelayoNaredo/glassbar"}]}
//! ```
//!
//! A bare array also works. Enter opens `arg` if it is a web/mail address, otherwise copies it;
//! `"action": "copy"` or `"open"` forces it (open only for web or mail).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use crate::sys;

#[derive(Clone, Debug, PartialEq)]
pub struct Res { pub title: String, pub sub: String, pub arg: String, pub abrir: bool }

/// State of the last query.
#[derive(Clone, Default)]
pub struct Estado { pub q: String, pub res: Vec<Res>, pub buscando: bool, pub error: Option<String> }

static STATE: Mutex<Option<Estado>> = Mutex::new(None);
static ROUND: AtomicU64 = AtomicU64::new(0);
static LIST: Mutex<(Option<Instant>, Vec<(String, String)>)> = Mutex::new((None, Vec::new()));

pub fn carpeta() -> String { sys::config_dir() + "\\buscador" }

/// Keyword of an extension file: «gh.ps1» → «gh». Letters and digits only.
pub fn palabra(file: &str) -> Option<String> {
    let (stem, ext) = file.rsplit_once('.')?;
    if !["ps1", "cmd", "bat", "py", "js", "exe"].contains(&ext.to_ascii_lowercase().as_str()) { return None; }
    let p = stem.to_lowercase();
    (!p.is_empty() && p.len() <= 16 && p.chars().all(|c| c.is_alphanumeric())).then_some(p)
}

/// «gh glassbar» with keyword «gh» → Some("glassbar"). The space is required.
pub fn resto<'a>(q: &'a str, word: &str) -> Option<&'a str> {
    let q = q.trim_start();
    let (p, r) = q.split_once(' ')?;
    p.eq_ignore_ascii_case(word).then_some(r.trim_start())
}

fn is_address(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    (l.starts_with("https://") || l.starts_with("http://") || l.starts_with("mailto:")) && !s.contains(char::is_whitespace)
}

/// Results from the extension's JSON (at most 20).
pub fn leer(json: &str) -> Vec<Res> {
    let body = match json.find("\"items\"") { Some(i) => &json[i..], None => json };
    let start = match body.find('[') { Some(i) => i, None => return Vec::new() };
    crate::deskdata::json_objects(&body[start..]).iter().filter_map(|o| {
        let title = crate::deskdata::jstr(o, "title")?.trim().to_string();
        if title.is_empty() { return None; }
        let arg = crate::deskdata::jstr(o, "arg").unwrap_or_else(|| title.clone());
        let open = match crate::deskdata::jstr(o, "action").as_deref() { Some("copy") => false, _ => is_address(&arg) } && is_address(&arg);
        Some(Res { sub: crate::deskdata::jstr(o, "subtitle").unwrap_or_default(), title, arg, abrir: open })
    }).take(20).collect()
}

/// Extensions in the folder, rescanned at most every 5 s: (keyword, path).
fn list() -> Vec<(String, String)> {
    let mut l = LIST.lock().unwrap();
    if l.0.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
        l.1 = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            Some((palabra(&n)?, e.path().to_string_lossy().to_string()))
        }).collect()).unwrap_or_default();
        l.0 = Some(Instant::now());
    }
    l.1.clone()
}

/// Is this query for an extension? (keyword, path, rest of the query)
pub fn para(q: &str) -> Option<(String, String, String)> {
    list().into_iter().find_map(|(p, r)| resto(q, &p).map(|x| (p.clone(), r, x.to_string())))
}

/// Current results for `q` (requests them if new). None if no extension matches.
pub fn resultados(q: &str) -> Option<Estado> {
    let (_, path, arg) = para(q)?;
    {
        let e = STATE.lock().unwrap();
        if let Some(e) = e.as_ref().filter(|e| e.q == q) { return Some(e.clone()); }
    }
    // Debounced: only the last query while typing runs; the previous results stay meanwhile
    let v = ROUND.fetch_add(1, Ordering::Relaxed) + 1;
    let previous = STATE.lock().unwrap().as_ref().map(|e| e.res.clone()).unwrap_or_default();
    let st = Estado { q: q.to_string(), res: previous, buscando: true, error: None };
    *STATE.lock().unwrap() = Some(st.clone());
    let q2 = q.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(180));
        if ROUND.load(Ordering::Relaxed) != v { return; }
        let (prog, mut args) = crate::scripts::orden(&path);
        args.push(arg);
        let r = crate::scripts::ejecutar_con(&prog, &args, &carpeta(), 5);
        if ROUND.load(Ordering::Relaxed) != v { return; }
        let st = match r {
            Ok(t) => Estado { q: q2, res: leer(&t), buscando: false, error: None },
            Err(e) => Estado { q: q2, res: Vec::new(), buscando: false, error: Some(e) },
        };
        *STATE.lock().unwrap() = Some(st);
        crate::popup::notify(crate::popup::Kind::Search);
    });
    Some(st)
}

/// Opens or copies a result: `target` is «o:» (open) or «c:» (copy) plus the value.
pub fn usar(target: &str) {
    if let Some(u) = target.strip_prefix("o:") { if is_address(u) { sys::open(u); } }
    else if let Some(t) = target.strip_prefix("c:") { crate::deskw::copy_text(t); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyword_and_rest() {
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
    fn json_parses_like_alfred() {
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
