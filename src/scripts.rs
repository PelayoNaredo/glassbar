//! Scripts en la barra, como xbar o SwiftBar: cada archivo de `%APPDATA%\glassbar\scripts` llamado
//! `nombre.<cada cuánto>.<ext>` (p. ej. `bitcoin.5m.ps1`, `build.30s.cmd`) se ejecuta cada tanto y lo que
//! escribe se enseña en la barra:
//!
//! ```text
//! 3 tareas                  ← la primera línea va en la barra
//! ---                       ← lo que sigue, en su menú
//! Abrir el tablero | href=https://ejemplo.com
//! Volver a lanzar | shell=C:\ruta\lanzar.cmd param1=--rapido refresh=true
//! ---                       ← separador
//! Detalles
//! --Una línea dentro        ← «--» delante: dentro del submenú de la anterior
//! ```
//!
//! Parámetros: `href=` (web o correo), `shell=` (o `bash=`) con `param1=`, `param2=`… (se ejecuta sin
//! ventana), `refresh=true` (vuelve a ejecutar el script después) y `disabled=true`. El resto de los de
//! xbar (`color=`, `image=`…) se ignoran. Ejecutables: `.ps1`, `.cmd`, `.bat`, `.py`, `.js` y `.exe`.
//! Solo se ejecuta lo que el usuario pone en esa carpeta.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use crate::{i18n, sys};

const MAX: usize = 8;
const NO_WINDOW: u32 = 0x0800_0000;

/// Una línea del menú de un script.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Linea {
    pub texto: String,
    pub nivel: u8,
    pub sep: bool,
    pub href: Option<String>,
    pub shell: Option<(String, Vec<String>)>,
    pub refresh: bool,
    pub off: bool,
}

/// Lo que escribió un script: el título (la primera línea) y su menú.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Salida { pub titulo: String, pub menu: Vec<Linea> }

#[derive(Clone, Debug)]
pub struct Script { pub ruta: String, pub nombre: String, pub cada: Duration, pub salida: Option<Salida>, pub error: Option<String>, proxima: Instant }

static SCRIPTS: Mutex<Vec<Script>> = Mutex::new(Vec::new());
static AHORA: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn carpeta() -> String { sys::config_dir() + "\\scripts" }

// ---------------------------------------------------------------- nombre y salida (puro)
/// «bitcoin.5m.ps1» → («bitcoin», 5 min). Sin intervalo, cada minuto; nunca menos de 5 s.
pub fn leer_nombre(archivo: &str) -> Option<(String, Duration)> {
    let partes: Vec<&str> = archivo.split('.').collect();
    if partes.len() < 2 { return None; }
    let ext = partes.last()?.to_ascii_lowercase();
    if !["ps1", "cmd", "bat", "py", "js", "exe"].contains(&ext.as_str()) { return None; }
    let nombre = partes[0].to_string();
    if nombre.is_empty() { return None; }
    let cada = partes.get(1).filter(|_| partes.len() >= 3).and_then(|t| {
        let (n, u) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let n: u64 = n.parse().ok()?;
        Some(Duration::from_secs(n * match u { "s" => 1, "m" => 60, "h" => 3600, "d" => 86_400, _ => return None }))
    }).unwrap_or(Duration::from_secs(60));
    Some((nombre, cada.max(Duration::from_secs(5))))
}

/// «texto | a=1 b=dos» → (texto, [(a, 1), (b, dos)]). Admite comillas: `shell="C:\Mis cosas\x.cmd"`.
fn parametros(l: &str) -> (String, Vec<(String, String)>) {
    let Some((t, p)) = l.rsplit_once(" | ").or_else(|| l.rsplit_once('|').filter(|(_, p)| p.contains('='))) else { return (l.trim_end().to_string(), vec![]) };
    let mut out = Vec::new();
    let mut resto = p.trim();
    while let Some(eq) = resto.find('=') {
        let k = resto[..eq].trim().to_ascii_lowercase();
        let r = &resto[eq + 1..];
        let (v, sig) = if let Some(q) = r.strip_prefix('"') {
            let fin = q.find('"').unwrap_or(q.len());
            (q[..fin].to_string(), q.get(fin + 1..).unwrap_or(""))
        } else {
            let fin = r.find(char::is_whitespace).unwrap_or(r.len());
            (r[..fin].to_string(), &r[fin..])
        };
        if !k.is_empty() { out.push((k, v)); }
        resto = sig.trim_start();
    }
    (t.trim_end().to_string(), out)
}

pub fn leer_salida(txt: &str) -> Salida {
    let mut s = Salida::default();
    let mut en_menu = false;
    for l in txt.lines() {
        let l = l.trim_end_matches('\r');
        if l.trim() == "---" {
            if en_menu { s.menu.push(Linea { sep: true, ..Default::default() }); }
            en_menu = true;
            continue;
        }
        if !en_menu {
            if s.titulo.is_empty() && !l.trim().is_empty() { s.titulo = parametros(l).0.trim().to_string(); }
            continue;
        }
        let nivel = l.chars().take_while(|c| *c == '-').count() / 2;
        let cuerpo = &l[nivel * 2..];
        if nivel > 0 && cuerpo.trim() == "---" { continue; }
        let (texto, ps) = parametros(cuerpo);
        let get = |k: &str| ps.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let shell = get("shell").or_else(|| get("bash")).map(|c| {
            let mut args: Vec<(u32, String)> = ps.iter().filter_map(|(k, v)| k.strip_prefix("param").and_then(|n| n.parse().ok()).map(|n| (n, v.clone()))).collect();
            args.sort_by_key(|a| a.0);
            (c, args.into_iter().map(|a| a.1).collect())
        });
        s.menu.push(Linea {
            texto: texto.trim().to_string(), nivel: nivel.min(3) as u8, sep: false,
            href: get("href").filter(|h| { let h = h.to_ascii_lowercase(); h.starts_with("https://") || h.starts_with("http://") || h.starts_with("mailto:") }),
            shell, refresh: get("refresh").as_deref() == Some("true"), off: get("disabled").as_deref() == Some("true"),
        });
    }
    // Sin separadores al final ni repetidos
    s.menu.dedup_by(|a, b| a.sep && b.sep);
    while s.menu.last().is_some_and(|l| l.sep) { s.menu.pop(); }
    s
}

// ---------------------------------------------------------------- ejecución
/// Programa y argumentos para ejecutar un script según su extensión.
pub(crate) fn orden(ruta: &str) -> (String, Vec<String>) {
    let ext = ruta.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "ps1" => ("powershell.exe".into(), vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), ruta.into()]),
        "cmd" | "bat" => ("cmd.exe".into(), vec!["/c".into(), ruta.into()]),
        "py" => ("python".into(), vec![ruta.into()]),
        "js" => ("node".into(), vec![ruta.into()]),
        _ => (ruta.into(), vec![]),
    }
}

/// Ejecuta sin ventana y devuelve lo que escribe (hasta 64 KB, como mucho 30 s).
pub(crate) fn ejecutar(prog: &str, args: &[String], dir: &str) -> Result<String, String> { ejecutar_con(prog, args, dir, 30) }

/// Igual, con otro límite de tiempo (en segundos).
pub(crate) fn ejecutar_con(prog: &str, args: &[String], dir: &str, limite: u64) -> Result<String, String> {
    let mut c = std::process::Command::new(prog);
    c.args(args).current_dir(dir).creation_flags(NO_WINDOW)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut h = c.spawn().map_err(|e| e.to_string())?;
    let mut out = h.stdout.take().ok_or("sin salida")?;
    let lector = std::thread::spawn(move || { let mut b = Vec::new(); let _ = (&mut out).take(64 * 1024).read_to_end(&mut b); b });
    let ini = Instant::now();
    loop {
        if let Ok(Some(st)) = h.try_wait() {
            let b = lector.join().unwrap_or_default();
            let t = String::from_utf8(b.clone()).unwrap_or_else(|_| oem(&b));
            return if st.success() || !t.trim().is_empty() { Ok(t) } else { Err(format!("código {}", st.code().unwrap_or(-1))) };
        }
        if ini.elapsed() > Duration::from_secs(limite) { let _ = h.kill(); return Err(i18n::tf("Tardó más de {} s", &[&limite])); }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Mira qué scripts hay en la carpeta (los nuevos, a ejecutar ya; los que ya no están, fuera).
fn buscar(lista: &mut Vec<Script>) -> bool {
    let mut vistos: Vec<(String, String, Duration)> = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        if !e.file_type().ok()?.is_file() { return None; }
        let (nombre, cada) = leer_nombre(&n)?;
        Some((e.path().to_string_lossy().to_string(), nombre, cada))
    }).collect()).unwrap_or_default();
    vistos.sort();
    vistos.truncate(MAX);
    let antes = lista.len();
    lista.retain(|s| vistos.iter().any(|v| v.0 == s.ruta && v.2 == s.cada));
    let mut cambio = lista.len() != antes;
    for (ruta, nombre, cada) in vistos {
        if lista.iter().any(|s| s.ruta == ruta) { continue; }
        lista.push(Script { ruta, nombre, cada, salida: None, error: None, proxima: Instant::now() });
        cambio = true;
    }
    lista.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    cambio
}

pub fn empezar() {
    std::thread::spawn(|| {
        let mut vuelta = 0u32;
        loop {
            let ahora = AHORA.swap(false, std::sync::atomic::Ordering::Relaxed);
            let mut cambio = false;
            if vuelta % 5 == 0 || ahora { cambio |= buscar(&mut SCRIPTS.lock().unwrap()); }
            vuelta = vuelta.wrapping_add(1);
            let tocan: Vec<(usize, String)> = SCRIPTS.lock().unwrap().iter().enumerate().filter(|(_, s)| ahora || Instant::now() >= s.proxima).map(|(i, s)| (i, s.ruta.clone())).collect();
            for (i, ruta) in tocan {
                let (prog, args) = orden(&ruta);
                let r = ejecutar(&prog, &args, &carpeta());
                let mut l = SCRIPTS.lock().unwrap();
                let Some(s) = l.get_mut(i).filter(|s| s.ruta == ruta) else { continue };
                s.proxima = Instant::now() + s.cada;
                match r {
                    Ok(t) => { let n = leer_salida(&t); if s.salida.as_ref() != Some(&n) || s.error.is_some() { cambio = true; } s.salida = Some(n); s.error = None; }
                    Err(e) => { if s.error.as_ref() != Some(&e) { cambio = true; } s.error = Some(e); }
                }
            }
            if cambio { crate::repaint_bar(); }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Títulos para la barra (vacío si no hay scripts). El que falla enseña su nombre con un aviso.
pub fn titulos() -> Vec<String> {
    SCRIPTS.lock().unwrap().iter().map(|s| match (&s.salida, &s.error) {
        (_, Some(_)) => format!("⚠ {}", s.nombre),
        (Some(o), _) if !o.titulo.is_empty() => o.titulo.chars().take(40).collect(),
        (Some(_), _) => String::new(),
        (None, _) => "…".into(),
    }).collect()
}

/// Menú de un script (al hacer clic en su título).
pub fn menu(i: usize, x: i32, y: i32, owner: windows::Win32::Foundation::HWND, derecha: bool) {
    use crate::popmenu::{Align, Opts, Pick, Place, Row};
    let Some(s) = SCRIPTS.lock().unwrap().get(i).cloned() else { return };
    let lineas = s.salida.as_ref().map(|o| o.menu.clone()).unwrap_or_default();
    // Filas (con submenús por nivel): el id es la posición en `lineas`; los fijos, a partir de 10 000
    fn filas(l: &[Linea], desde: usize, nivel: u8) -> (Vec<Row>, usize) {
        let mut out = Vec::new();
        let mut k = desde;
        while k < l.len() && l[k].nivel >= nivel {
            if l[k].nivel > nivel { k += 1; continue; }
            let x = &l[k];
            if x.sep { out.push(Row::Sep); k += 1; continue; }
            let hijos = k + 1 < l.len() && l[k + 1].nivel > nivel;
            if hijos {
                let (h, fin) = filas(l, k + 1, nivel + 1);
                let mut sub = Row::sub(&x.texto, h);
                if let Row::Sub { enabled, .. } = &mut sub { *enabled &= !x.off; }
                out.push(sub);
                k = fin;
            } else {
                let act = x.href.is_some() || x.shell.is_some() || x.refresh;
                out.push(if act { Row::item(&x.texto, k, !x.off, false) } else { Row::Info(x.texto.clone()) });
                k += 1;
            }
        }
        (out, k)
    }
    let mut rows = filas(&lineas, 0, 0).0;
    if let Some(e) = &s.error { rows.insert(0, Row::Info(i18n::tf("No se pudo ejecutar: {}", &[e]))); }
    if !rows.is_empty() { rows.push(Row::Sep); }
    rows.push(Row::item(i18n::t("Actualizar"), 10_000, true, false));
    rows.push(Row::item(i18n::t("Abrir la carpeta de scripts"), 10_001, true, false));
    let at = Place { x, y, align: if derecha { Align::Right } else { Align::Left }, up: false, alt_y: None };
    let Pick::Id(id) = crate::popmenu::run(crate::popmenu::normalize(rows), Opts { at, ..Opts::at_point(owner, windows::Win32::Foundation::POINT { x, y }) }) else { return };
    match id {
        10_000 => actualizar(),
        10_001 => abrir_carpeta(),
        k => if let Some(l) = lineas.get(k) {
            if let Some(h) = &l.href { sys::open(h); }
            if let Some((c, a)) = &l.shell {
                let (c, a, refresh) = (c.clone(), a.clone(), l.refresh);
                std::thread::spawn(move || { let _ = ejecutar(&c, &a, &carpeta()); if refresh { actualizar(); } });
            } else if l.refresh { actualizar(); }
        },
    }
}

pub fn actualizar() { AHORA.store(true, std::sync::atomic::Ordering::Relaxed); }

pub fn abrir_carpeta() {
    let c = carpeta();
    if std::fs::create_dir_all(&c).is_ok() && std::fs::read_dir(&c).map(|mut d| d.next().is_none()).unwrap_or(false) {
        // Un ejemplo para empezar (no se ejecuta: «.txt»)
        let _ = std::fs::write(format!("{c}\\ejemplo.10s.ps1.txt"), "# Quita el .txt del final para verlo en la barra\r\n\"$(Get-Date -Format HH:mm:ss)\"\r\n\"---\"\r\n\"Abrir Glassbar en GitHub | href=https://github.com/PelayoNaredo/glassbar\"\r\n\"Actualizar | refresh=true\"\r\n");
    }
    sys::open(&c);
    actualizar();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_nombre_dice_cada_cuanto() {
        assert_eq!(leer_nombre("bitcoin.5m.ps1"), Some(("bitcoin".into(), Duration::from_secs(300))));
        assert_eq!(leer_nombre("build.30s.cmd"), Some(("build".into(), Duration::from_secs(30))));
        assert_eq!(leer_nombre("x.1s.py"), Some(("x".into(), Duration::from_secs(5))));
        assert_eq!(leer_nombre("sin.ps1"), Some(("sin".into(), Duration::from_secs(60))));
        assert_eq!(leer_nombre("notas.txt"), None);
        assert_eq!(leer_nombre("ejemplo.10s.ps1.txt"), None);
    }

    #[test]
    fn la_salida_se_lee_como_en_xbar() {
        let s = leer_salida("3 tareas | color=red\r\nsegunda línea del título\r\n---\r\nAbrir | href=https://ejemplo.com\r\nLanzar | shell=\"C:\\Mis cosas\\l.cmd\" param2=b param1=a refresh=true\r\nNo | href=file:///C:/x.exe\r\n---\r\n---\r\nDetalles\r\n--Dentro | disabled=true\r\n---\r\n");
        assert_eq!(s.titulo, "3 tareas");
        assert_eq!(s.menu.len(), 6);
        assert_eq!(s.menu[0].href.as_deref(), Some("https://ejemplo.com"));
        assert_eq!(s.menu[1].shell, Some(("C:\\Mis cosas\\l.cmd".into(), vec!["a".into(), "b".into()])));
        assert!(s.menu[1].refresh);
        // Un enlace a un archivo no se abre
        assert_eq!(s.menu[2].href, None);
        assert!(s.menu[3].sep);
        assert_eq!((s.menu[5].texto.as_str(), s.menu[5].nivel, s.menu[5].off), ("Dentro", 1, true));
        assert_eq!(leer_salida("solo título").titulo, "solo título");
    }
}

/// Texto en la página de códigos de la consola (lo que escriben `cmd` y muchos programas si no es UTF-8).
fn oem(b: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    unsafe {
        let n = MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        if n <= 0 { return String::from_utf8_lossy(b).into(); }
        let mut w = vec![0u16; n as usize];
        MultiByteToWideChar(CP_OEMCP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}
