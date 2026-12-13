//! Actividad de GitHub Actions: la última ejecución de un repositorio («ci_repo = dueño/nombre»).
//!
//! Usa la API pública de GitHub sin clave (solo repositorios públicos; 60 consultas por hora y equipo):
//! cada minuto mientras hay una en marcha y cada 5 minutos si no. Al terminar una que se vio en marcha,
//! la isla dice si salió bien o mal. El repositorio se elige en el buscador («ci dueño/nombre»).
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::sys;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Run {
    pub id: u64,
    /// Nombre del workflow («CI») y rama («main»)
    pub name: String,
    pub branch: String,
    /// queued, in_progress, completed…
    pub status: String,
    /// success, failure, cancelled… (vacío si no ha terminado)
    pub conclusion: String,
    pub url: String,
}

impl Run {
    pub fn en_marcha(&self) -> bool { self.status != "completed" }
    pub fn bien(&self) -> bool { self.conclusion == "success" }
}

pub static ULTIMA: Mutex<Option<Run>> = Mutex::new(None);
/// Texto del último aviso («CI · main»).
pub static NOTA: Mutex<String> = Mutex::new(String::new());
static DESPIERTA: AtomicBool = AtomicBool::new(false);
static EN_MARCHA: AtomicBool = AtomicBool::new(false);

pub fn repo() -> Option<String> { sys::config_value("ci_repo").map(|s| s.trim().to_string()).filter(|s| valido(s)) }

/// «dueño/nombre» con caracteres de GitHub.
pub fn valido(s: &str) -> bool {
    let mut p = s.split('/');
    let ok = |x: Option<&str>| x.is_some_and(|x| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)));
    ok(p.next()) && ok(p.next()) && p.next().is_none()
}

pub fn set_repo(r: Option<&str>) {
    match r { Some(r) => sys::set_config_value("ci_repo", r), None => sys::remove_config_value("ci_repo") }
    *ULTIMA.lock().unwrap() = None;
    DESPIERTA.store(true, Ordering::Relaxed);
    empezar();
    crate::repaint_bars();
}

/// La ejecución más reciente de la respuesta de `/actions/runs`.
pub fn leer(json: &str) -> Option<Run> {
    let i = json.find("\"workflow_runs\"")?;
    let lista = &json[i..];
    let obj = crate::actualizar::objetos(&lista[lista.find('[')?..]).into_iter().next()?;
    let c = crate::actualizar::campos(obj);
    let v = |k: &str| c.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).filter(|v| v != "null").unwrap_or_default();
    Some(Run { id: v("id").parse().ok()?, name: v("name"), branch: v("head_branch"), status: v("status"), conclusion: v("conclusion"), url: v("html_url") })
}

/// Arranca el hilo (una vez; sin repositorio, espera a que se elija uno).
pub fn empezar() {
    if EN_MARCHA.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| loop {
        // Modo juego: con algo a pantalla completa no se consulta la red
        if crate::fullscreen() { std::thread::sleep(std::time::Duration::from_secs(30)); continue; }
        let espera = if let Some(r) = repo() {
            let nueva = if sys::demo() {
                Some(Run { id: 1, name: "CI".into(), branch: "main".into(), status: "completed".into(), conclusion: "success".into(), url: format!("https://github.com/{r}/actions") })
            } else {
                crate::net::get(&format!("https://api.github.com/repos/{r}/actions/runs?per_page=1")).and_then(|b| leer(&String::from_utf8_lossy(&b)))
            };
            let antes = std::mem::replace(&mut *ULTIMA.lock().unwrap(), nueva.clone());
            // Terminó una que estaba en marcha: la isla lo dice
            if let (Some(a), Some(n)) = (&antes, &nueva) {
                if a.id == n.id && a.en_marcha() && !n.en_marcha() {
                    *NOTA.lock().unwrap() = format!("{} · {}", n.name, n.branch);
                    crate::live::show(crate::live::Hud::Ci(n.bien()), 5000);
                }
            }
            if antes != nueva { crate::repaint_bars(); }
            if nueva.as_ref().is_some_and(Run::en_marcha) { 60 } else { 300 }
        } else { 300 };
        // Se duerme a trozos: elegir otro repositorio lo despierta
        for _ in 0..espera {
            std::thread::sleep(Duration::from_secs(1));
            if DESPIERTA.swap(false, Ordering::Relaxed) { break; }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ultima_ejecucion() {
        let j = r#"{"total_count":2,"workflow_runs":[{"id":123,"name":"CI","head_branch":"main","status":"in_progress","conclusion":null,"html_url":"https://github.com/a/b/actions/runs/123","actor":{"login":"x"}},{"id":122,"name":"CI"}]}"#;
        let r = leer(j).unwrap();
        assert_eq!((r.id, r.name.as_str(), r.branch.as_str()), (123, "CI", "main"));
        assert!(r.en_marcha() && !r.bien() && r.conclusion.is_empty());
        assert!(leer(r#"{"total_count":0,"workflow_runs":[]}"#).is_none());
        assert!(valido("PelayoNaredo/glassbar") && !valido("a/b/c") && !valido("a b/c") && !valido("/x"));
    }
}

#[cfg(test)]
mod real {
    /// Consulta de verdad (un repositorio público cualquiera): `cargo test -- --ignored ci_real --nocapture`.
    #[test]
    #[ignore]
    fn ci_real() {
        let b = crate::net::get("https://api.github.com/repos/rust-lang/rustlings/actions/runs?per_page=1").expect("sin respuesta");
        println!("{:?}", super::leer(&String::from_utf8_lossy(&b)));
    }
}
