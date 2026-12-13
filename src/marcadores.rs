//! Marcadores del navegador en el buscador: los de Chrome, Edge, Brave, Vivaldi y Opera (su archivo
//! `Bookmarks` es JSON; se lee en este equipo y no sale de él). Firefox los guarda en SQLite: no entra.

use std::sync::Mutex;

/// (nombre, dirección) de todos los navegadores; se relee si pasó un minuto.
static CACHE: Mutex<Option<(std::time::Instant, Vec<(String, String)>)>> = Mutex::new(None);

/// Archivos `Bookmarks` de cada perfil de cada navegador Chromium instalado.
fn archivos() -> Vec<std::path::PathBuf> {
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let roaming = std::env::var("APPDATA").unwrap_or_default();
    let mut bases: Vec<std::path::PathBuf> = ["Google\\Chrome", "Microsoft\\Edge", "BraveSoftware\\Brave-Browser", "Vivaldi", "Chromium"]
        .iter().map(|b| std::path::Path::new(&local).join(b).join("User Data")).collect();
    let mut v = vec![std::path::Path::new(&roaming).join("Opera Software\\Opera Stable\\Bookmarks")];
    for b in bases.drain(..) {
        let Ok(rd) = std::fs::read_dir(&b) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n == "Default" || n.starts_with("Profile ") { v.push(e.path().join("Bookmarks")); }
        }
    }
    v.into_iter().filter(|p| p.is_file()).collect()
}

/// Lee los marcadores del JSON de Chromium: por cada «"url": "…"», el «"name"» de su mismo objeto.
pub fn leer(json: &str) -> Vec<(String, String)> {
    let mut v = Vec::new();
    let mut desde = 0;
    while let Some(i) = json[desde..].find("\"url\": \"").map(|i| i + desde) {
        desde = i + 8;
        let url = crate::traducir::cadena_json(&json[desde..]);
        let obj = json[..i].rfind('{').unwrap_or(0);
        let Some(n) = json[obj..i].find("\"name\": \"").map(|k| obj + k + 9) else { continue };
        let name = crate::traducir::cadena_json(&json[n..]);
        if url.starts_with("http") { v.push((name, url)); }
    }
    v
}

pub fn todos() -> Vec<(String, String)> {
    let mut g = CACHE.lock().unwrap();
    if let Some((t, v)) = g.as_ref() { if t.elapsed().as_secs() < 60 { return v.clone(); } }
    let mut v: Vec<(String, String)> = Vec::new();
    for f in archivos() {
        if let Ok(s) = std::fs::read_to_string(&f) { for m in leer(&s) { if !v.iter().any(|x| x.1 == m.1) { v.push(m); } } }
    }
    *g = Some((std::time::Instant::now(), v.clone()));
    v
}

/// Los que casan con lo escrito (en el nombre o en la dirección), como mucho `max`.
pub fn buscar(q: &str, max: usize, fold: fn(&str) -> String) -> Vec<(String, String)> {
    let fq = fold(q.trim());
    if fq.chars().count() < 2 || crate::sys::demo() || crate::profiles::presenting() { return Vec::new(); }
    let palabras: Vec<&str> = fq.split_whitespace().collect();
    let mut r: Vec<(i32, (String, String))> = todos().into_iter().filter_map(|(n, u)| {
        let (fn_, fu) = (fold(&n), u.to_lowercase());
        if !palabras.iter().all(|p| fn_.contains(p) || fu.contains(p)) { return None; }
        // Primero los que empiezan por lo escrito
        let s = if fn_.starts_with(&fq) { 2 } else if fn_.split_whitespace().any(|w| w.starts_with(palabras[0])) { 1 } else { 0 };
        Some((s, (n, u)))
    }).collect();
    r.sort_by(|a, b| b.0.cmp(&a.0));
    r.into_iter().take(max).map(|x| x.1).collect()
}

#[cfg(test)]
mod tests {
    /// Real: cuenta los marcadores que se leen (sin enseñarlos).
    #[test]
    #[ignore]
    fn cuenta_real() { eprintln!("archivos {} marcadores {}", super::archivos().len(), super::todos().len()); }

    #[test]
    fn json_de_chromium() {
        let j = r#"{"roots":{"bookmark_bar":{"children":[{"date_added":"1","guid":"a","id":"5","name":"Rust \"docs\"","type":"url","url":"https://doc.rust-lang.org/"},{"children":[{"id":"7","name":"Correo","type":"url","url":"https://mail.example.com/"}],"name":"Carpeta","type":"folder"}],"name":"Barra"}}}"#;
        // Chromium escribe «": "» con espacio
        let j = j.replace("\":\"", "\": \"");
        assert_eq!(super::leer(&j), vec![("Rust \"docs\"".to_string(), "https://doc.rust-lang.org/".to_string()), ("Correo".to_string(), "https://mail.example.com/".to_string())]);
    }
}
