//! Tokens de los asistentes por día y por proyecto, de sus propios registros en el equipo (nada sale de él):
//! - Claude Code: `~/.claude/projects/<proyecto>/*.jsonl`, el `usage` de cada respuesta (sin repetir el mismo
//!   mensaje, que se guarda troceado en varias líneas). Cuenta entrada + escritura de caché + salida; las
//!   lecturas de caché, que son casi gratis, aparte.
//! - Codex: `~/.codex/sessions/AAAA/MM/DD/*.jsonl`, el último `total_token_usage` de cada sesión.
//! Sin precios: con suscripción el coste no es por token, y con API depende del modelo.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uso {
    /// Tokens de Claude por día (0 = hoy … 6 = hace seis días).
    pub claude: [u64; 7],
    pub codex: [u64; 7],
    /// Lecturas de caché de Claude, hoy.
    pub cache_hoy: u64,
    /// Proyectos de hoy (Claude), de más a menos.
    pub proyectos: Vec<(String, u64)>,
}

/// Número que sigue a `"clave":` en `s`.
fn num(s: &str, clave: &str) -> u64 {
    let k = format!("\"{clave}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start().chars().take_while(char::is_ascii_digit).collect::<String>()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn cadena<'a>(s: &'a str, clave: &str) -> Option<&'a str> {
    let k = format!("\"{clave}\":\"");
    let i = s.find(&k)? + k.len();
    let fin = s[i..].find('"')?;
    Some(&s[i..i + fin])
}

/// Día local de una marca ISO («2026-12-13T09:15:00Z»), contado hacia atrás desde `hoy` (días Unix locales).
fn dia(iso: &str, hoy: i64, desfase: i64) -> Option<usize> {
    let t = crate::deskdata::iso_to_unix(iso) as i64;
    if t == 0 { return None; }
    let d = hoy - (t + desfase).div_euclid(86_400);
    (0..7).contains(&d).then_some(d as usize)
}

/// Una línea de Claude Code → (id del mensaje, día, tokens, caché leída, proyecto).
pub fn linea_claude(l: &str, hoy: i64, desfase: i64) -> Option<(String, usize, u64, u64, String)> {
    let u = l.find("\"usage\":{")?;
    if !l.contains("\"type\":\"assistant\"") { return None; }
    let us = &l[u..(u + 600).min(l.len())];
    let tokens = num(us, "input_tokens") + num(us, "cache_creation_input_tokens") + num(us, "output_tokens");
    let id = cadena(l, "id").filter(|i| i.starts_with("msg_")).unwrap_or("").to_string();
    let d = dia(cadena(l, "timestamp")?, hoy, desfase)?;
    let cwd = cadena(l, "cwd").unwrap_or("");
    let proyecto = cwd.trim_end_matches('\\').rsplit("\\\\").next().unwrap_or(cwd).to_string();
    Some((id, d, tokens, num(us, "cache_read_input_tokens"), proyecto))
}

/// Archivos `.jsonl` modificados en la última semana, en carpetas de hasta `hondo` niveles.
fn recientes(dir: &Path, hondo: u32, desde: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() { if hondo > 0 { recientes(&p, hondo - 1, desde, out); } }
        else if p.extension().is_some_and(|x| x == "jsonl") && m.modified().is_ok_and(|t| t >= desde) { out.push(p); }
    }
}

/// Desfase de la hora local en segundos.
fn desfase() -> i64 {
    use windows::Win32::System::Time::*;
    let mut tz = TIME_ZONE_INFORMATION::default();
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

fn leer() -> Uso {
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    let ahora = crate::deskdata::now_unix() as i64;
    let des = desfase();
    let hoy = (ahora + des).div_euclid(86_400);
    let desde = SystemTime::now() - Duration::from_secs(8 * 86_400);
    let mut uso = Uso::default();
    let mut vistos = HashSet::new();
    let mut proy: HashMap<String, u64> = HashMap::new();
    let mut fs = Vec::new();
    recientes(&home.join(".claude").join("projects"), 2, desde, &mut fs);
    for f in fs {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        for l in t.lines() {
            let Some((id, d, n, cache, p)) = linea_claude(l, hoy, des) else { continue };
            if !id.is_empty() && !vistos.insert(id) { continue; }
            uso.claude[d] += n;
            if d == 0 { uso.cache_hoy += cache; *proy.entry(p).or_default() += n; }
        }
    }
    let mut fs = Vec::new();
    recientes(&home.join(".codex").join("sessions"), 3, desde, &mut fs);
    for f in fs {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        let Some(l) = t.lines().rev().find(|l| l.contains("\"total_token_usage\"")) else { continue };
        let u = &l[l.find("\"total_token_usage\"").unwrap_or(0)..];
        let n = (num(u, "input_tokens").saturating_sub(num(u, "cached_input_tokens"))) + num(u, "output_tokens");
        if let Some(d) = cadena(l, "timestamp").and_then(|ts| dia(ts, hoy, des)) { uso.codex[d] += n; }
    }
    let mut v: Vec<(String, u64)> = proy.into_iter().filter(|(_, n)| *n > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(5);
    uso.proyectos = v;
    uso
}

static CACHE: Mutex<Option<(Instant, Uso)>> = Mutex::new(None);
static LEYENDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lo último leído (como mucho de hace un minuto; si no, se relee en un hilo, porque recorrer los registros
/// de una semana tarda segundos, y el buscador se repinta al tenerlo). None mientras no haya nada.
pub fn uso() -> Option<Uso> {
    if crate::sys::demo() {
        return Uso { claude: [1_840_000, 2_300_000, 950_000, 0, 3_100_000, 1_200_000, 600_000], codex: [420_000, 0, 180_000, 0, 0, 90_000, 0], cache_hoy: 24_000_000,
            proyectos: vec![("web".into(), 1_100_000), ("api".into(), 740_000)] }.into();
    }
    let c = CACHE.lock().unwrap().clone();
    let viejo = c.as_ref().is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(60));
    if viejo && !LEYENDO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::spawn(|| {
            let u = leer();
            *CACHE.lock().unwrap() = Some((Instant::now(), u));
            LEYENDO.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::popup::notify(crate::popup::Kind::Search);
        });
    }
    c.map(|c| c.1)
}

/// Sesión de Claude Code en marcha: carpeta, última herramienta que usó y hace cuántos segundos escribió.
#[derive(Clone, Debug, PartialEq)]
pub struct Sesion { pub carpeta: String, pub herramienta: Option<String>, pub hace: u64 }

/// Del final de un registro: la carpeta (`cwd`) y la última herramienta (`"type":"tool_use",…,"name":"X"`).
pub fn de_la_cola(cola: &str) -> (Option<String>, Option<String>) {
    let cwd = cola.rmatch_indices("\"cwd\":\"").next().and_then(|(i, _)| cadena(&cola[i..], "cwd")).map(|c| c.replace("\\\\", "\\"));
    let h = cola.rmatch_indices("\"type\":\"tool_use\"").next().and_then(|(i, _)| cadena(&cola[i..(i + 300).min(cola.len())], "name")).map(str::to_string);
    (cwd, h)
}

/// Registros de Claude Code escritos en los últimos cinco minutos.
pub fn sesiones() -> Vec<Sesion> {
    if crate::sys::demo() { return vec![Sesion { carpeta: "C:\\Proyectos\\web".into(), herramienta: Some("Edit".into()), hace: 12 }]; }
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    let mut fs = Vec::new();
    recientes(&home.join(".claude").join("projects"), 2, SystemTime::now() - Duration::from_secs(300), &mut fs);
    let mut v: Vec<Sesion> = fs.iter().filter_map(|f| {
        use std::io::{Read, Seek, SeekFrom};
        let hace = std::fs::metadata(f).and_then(|m| m.modified()).ok()?.elapsed().map(|d| d.as_secs()).unwrap_or(0);
        let mut a = std::fs::File::open(f).ok()?;
        let n = a.metadata().ok()?.len();
        a.seek(SeekFrom::Start(n.saturating_sub(64 * 1024))).ok()?;
        let mut b = Vec::new();
        a.read_to_end(&mut b).ok()?;
        let (cwd, herramienta) = de_la_cola(&String::from_utf8_lossy(&b));
        Some(Sesion { carpeta: cwd?, herramienta, hace })
    }).collect();
    v.sort_by_key(|s| s.hace);
    // Una por carpeta (los subagentes escriben en otros archivos de la misma)
    let mut vistas = HashSet::new();
    v.retain(|s| vistas.insert(s.carpeta.to_lowercase()));
    v
}

/// Siete barritas de texto, de hace seis días a hoy.
pub fn grafico(dias: &[u64; 7]) -> String {
    const B: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = *dias.iter().max().unwrap_or(&0);
    dias.iter().rev().map(|&d| if max == 0 || d == 0 { '·' } else { B[((d * 7 + max / 2) / max).min(7) as usize] }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn lee_una_linea_y_dibuja() {
        // 2026-12-13 a mediodía UTC; desfase 0
        let hoy = 1_765_627_200 / 86_400;
        let l = r#"{"parentUuid":"x","cwd":"C:\\Proyectos\\web","type":"assistant","message":{"id":"msg_01A","usage":{"input_tokens":10,"cache_creation_input_tokens":200,"cache_read_input_tokens":5000,"output_tokens":30,"output_tokens_details":{"thinking_tokens":5}}},"timestamp":"2025-12-13T12:00:00.000Z"}"#;
        let (id, d, n, cache, p) = super::linea_claude(l, hoy, 0).unwrap();
        assert_eq!((id.as_str(), d, n, cache, p.as_str()), ("msg_01A", 0, 240, 5000, "web"));
        // Del usuario (sin usage) o de hace más de una semana: no cuentan
        assert!(super::linea_claude(r#"{"type":"user","timestamp":"2025-12-13T12:00:00Z"}"#, hoy, 0).is_none());
        assert!(super::linea_claude(&l.replace("2025-12-13", "2025-11-01"), hoy, 0).is_none());
        assert_eq!(super::grafico(&[8, 4, 0, 0, 0, 0, 1]), "▂····▅█");
        let cola = r#"{"cwd":"C:\\A"}
{"cwd":"C:\\Proyectos\\web","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Edit","input":{}}]}}"#;
        assert_eq!(super::de_la_cola(cola), (Some("C:\\Proyectos\\web".into()), Some("Edit".into())));
    }

    /// Real: solo lee los registros locales.
    #[test]
    #[ignore]
    fn sesiones_reales() { eprintln!("sesiones {:?}", super::sesiones().iter().map(|s| (s.herramienta.clone(), s.hace)).collect::<Vec<_>>()); }

    #[test]
    #[ignore]
    fn uso_real() { let u = super::leer(); eprintln!("claude {:?} codex {:?} cache {} proyectos {}", u.claude, u.codex, u.cache_hoy, u.proyectos.len()); }
}
