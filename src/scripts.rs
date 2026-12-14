//! Bar scripts, like xbar/SwiftBar: each `name.<interval>.<ext>` in `%APPDATA%\glassbar\scripts` (e.g.
//! `bitcoin.5m.ps1`) runs periodically; its first output line goes on the bar, lines after `---` in its menu.
//!
//! ```text
//! 3 tareas
//! ---
//! Abrir el tablero | href=https://ejemplo.com
//! Volver a lanzar | shell=C:\ruta\lanzar.cmd param1=--rapido refresh=true
//! ---                       ← separator
//! Detalles
//! --Una línea dentro        ← "--" prefix: submenu of the previous line
//! ```
//!
//! Supported params: `href=` (web or mailto), `shell=`/`bash=` with `param1=`…, `refresh=true`, `disabled=true`;
//! other xbar params are ignored. Only files the user puts in that folder are ever run.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use crate::{i18n, sys};

const MAX: usize = 8;
const NO_WINDOW: u32 = 0x0800_0000;

/// One menu line of a script.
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

/// A script's output: the title (first line) and its menu.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Salida { pub titulo: String, pub menu: Vec<Linea> }

#[derive(Clone, Debug)]
pub struct Script { pub ruta: String, pub nombre: String, pub cada: Duration, pub salida: Option<Salida>, pub error: Option<String>, next_run: Instant }

static SCRIPTS: Mutex<Vec<Script>> = Mutex::new(Vec::new());
static RUN_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn carpeta() -> String { sys::config_dir() + "\\scripts" }

/// "bitcoin.5m.ps1" → ("bitcoin", 5 min). No interval means every minute; never below 5 s.
pub fn leer_nombre(file: &str) -> Option<(String, Duration)> {
    let parts: Vec<&str> = file.split('.').collect();
    if parts.len() < 2 { return None; }
    let ext = parts.last()?.to_ascii_lowercase();
    if !["ps1", "cmd", "bat", "py", "js", "exe"].contains(&ext.as_str()) { return None; }
    let name = parts[0].to_string();
    if name.is_empty() { return None; }
    let every = parts.get(1).filter(|_| parts.len() >= 3).and_then(|t| {
        let (n, u) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let n: u64 = n.parse().ok()?;
        Some(Duration::from_secs(n * match u { "s" => 1, "m" => 60, "h" => 3600, "d" => 86_400, _ => return None }))
    }).unwrap_or(Duration::from_secs(60));
    Some((name, every.max(Duration::from_secs(5))))
}

/// "text | a=1 b=two" → (text, [(a, 1), (b, two)]). Supports quotes: `shell="C:\My stuff\x.cmd"`.
fn parse_params(l: &str) -> (String, Vec<(String, String)>) {
    let Some((t, p)) = l.rsplit_once(" | ").or_else(|| l.rsplit_once('|').filter(|(_, p)| p.contains('='))) else { return (l.trim_end().to_string(), vec![]) };
    let mut out = Vec::new();
    let mut rest = p.trim();
    while let Some(eq) = rest.find('=') {
        let k = rest[..eq].trim().to_ascii_lowercase();
        let r = &rest[eq + 1..];
        let (v, next) = if let Some(q) = r.strip_prefix('"') {
            let end = q.find('"').unwrap_or(q.len());
            (q[..end].to_string(), q.get(end + 1..).unwrap_or(""))
        } else {
            let end = r.find(char::is_whitespace).unwrap_or(r.len());
            (r[..end].to_string(), &r[end..])
        };
        if !k.is_empty() { out.push((k, v)); }
        rest = next.trim_start();
    }
    (t.trim_end().to_string(), out)
}

pub fn leer_salida(txt: &str) -> Salida {
    let mut s = Salida::default();
    let mut in_menu = false;
    for l in txt.lines() {
        let l = l.trim_end_matches('\r');
        if l.trim() == "---" {
            if in_menu { s.menu.push(Linea { sep: true, ..Default::default() }); }
            in_menu = true;
            continue;
        }
        if !in_menu {
            if s.titulo.is_empty() && !l.trim().is_empty() { s.titulo = parse_params(l).0.trim().to_string(); }
            continue;
        }
        let level = l.chars().take_while(|c| *c == '-').count() / 2;
        let body = &l[level * 2..];
        if level > 0 && body.trim() == "---" { continue; }
        let (text, ps) = parse_params(body);
        let get = |k: &str| ps.iter().find(|(a, _)| a == k).map(|(_, v)| v.clone());
        let shell = get("shell").or_else(|| get("bash")).map(|c| {
            let mut args: Vec<(u32, String)> = ps.iter().filter_map(|(k, v)| k.strip_prefix("param").and_then(|n| n.parse().ok()).map(|n| (n, v.clone()))).collect();
            args.sort_by_key(|a| a.0);
            (c, args.into_iter().map(|a| a.1).collect())
        });
        s.menu.push(Linea {
            texto: text.trim().to_string(), nivel: level.min(3) as u8, sep: false,
            href: get("href").filter(|h| { let h = h.to_ascii_lowercase(); h.starts_with("https://") || h.starts_with("http://") || h.starts_with("mailto:") }),
            shell, refresh: get("refresh").as_deref() == Some("true"), off: get("disabled").as_deref() == Some("true"),
        });
    }
    // No trailing or repeated separators
    s.menu.dedup_by(|a, b| a.sep && b.sep);
    while s.menu.last().is_some_and(|l| l.sep) { s.menu.pop(); }
    s
}

/// Program and arguments to run a script, by extension.
pub(crate) fn orden(path: &str) -> (String, Vec<String>) {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "ps1" => ("powershell.exe".into(), vec!["-NoProfile".into(), "-ExecutionPolicy".into(), "Bypass".into(), "-File".into(), path.into()]),
        "cmd" | "bat" => ("cmd.exe".into(), vec!["/c".into(), path.into()]),
        "py" => ("python".into(), vec![path.into()]),
        "js" => ("node".into(), vec![path.into()]),
        _ => (path.into(), vec![]),
    }
}

/// Runs without a window and returns stdout (up to 64 KB, at most 30 s).
pub(crate) fn ejecutar(prog: &str, args: &[String], dir: &str) -> Result<String, String> { ejecutar_con(prog, args, dir, 30) }

/// Same, with a custom timeout in seconds.
pub(crate) fn ejecutar_con(prog: &str, args: &[String], dir: &str, limit: u64) -> Result<String, String> {
    let mut c = std::process::Command::new(prog);
    c.args(args).current_dir(dir).creation_flags(NO_WINDOW)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    let mut h = c.spawn().map_err(|e| e.to_string())?;
    let mut out = h.stdout.take().ok_or("sin salida")?;
    let reader = std::thread::spawn(move || { let mut b = Vec::new(); let _ = (&mut out).take(64 * 1024).read_to_end(&mut b); b });
    let start = Instant::now();
    loop {
        if let Ok(Some(st)) = h.try_wait() {
            let b = reader.join().unwrap_or_default();
            let t = String::from_utf8(b.clone()).unwrap_or_else(|_| oem(&b));
            return if st.success() || !t.trim().is_empty() { Ok(t) } else { Err(format!("código {}", st.code().unwrap_or(-1))) };
        }
        if start.elapsed() > Duration::from_secs(limit) { let _ = h.kill(); return Err(i18n::tf("Tardó más de {} s", &[&limit])); }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Rescans the folder: new scripts run right away, removed ones are dropped. Returns whether anything changed.
fn rescan(list: &mut Vec<Script>) -> bool {
    let mut seen: Vec<(String, String, Duration)> = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        if !e.file_type().ok()?.is_file() { return None; }
        let (name, every) = leer_nombre(&n)?;
        Some((e.path().to_string_lossy().to_string(), name, every))
    }).collect()).unwrap_or_default();
    seen.sort();
    seen.truncate(MAX);
    let before = list.len();
    list.retain(|s| seen.iter().any(|v| v.0 == s.ruta && v.2 == s.cada));
    let mut changed = list.len() != before;
    for (ruta, nombre, cada) in seen {
        if list.iter().any(|s| s.ruta == ruta) { continue; }
        list.push(Script { ruta, nombre, cada, salida: None, error: None, next_run: Instant::now() });
        changed = true;
    }
    list.sort_by(|a, b| a.ruta.cmp(&b.ruta));
    changed
}

pub fn empezar() {
    std::thread::spawn(|| {
        let mut tick = 0u32;
        loop {
            let now = RUN_NOW.swap(false, std::sync::atomic::Ordering::Relaxed);
            let mut changed = false;
            if tick % 5 == 0 || now { changed |= rescan(&mut SCRIPTS.lock().unwrap()); }
            tick = tick.wrapping_add(1);
            let due: Vec<(usize, String)> = SCRIPTS.lock().unwrap().iter().enumerate().filter(|(_, s)| now || Instant::now() >= s.next_run).map(|(i, s)| (i, s.ruta.clone())).collect();
            for (i, path) in due {
                let (prog, args) = orden(&path);
                let r = ejecutar(&prog, &args, &carpeta());
                let mut l = SCRIPTS.lock().unwrap();
                let Some(s) = l.get_mut(i).filter(|s| s.ruta == path) else { continue };
                s.next_run = Instant::now() + s.cada;
                match r {
                    Ok(t) => { let n = leer_salida(&t); if s.salida.as_ref() != Some(&n) || s.error.is_some() { changed = true; } s.salida = Some(n); s.error = None; }
                    Err(e) => { if s.error.as_ref() != Some(&e) { changed = true; } s.error = Some(e); }
                }
            }
            if changed { crate::repaint_bar(); }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// Bar titles (empty without scripts). A failing script shows its name with a warning sign.
pub fn titulos() -> Vec<String> {
    SCRIPTS.lock().unwrap().iter().map(|s| match (&s.salida, &s.error) {
        (_, Some(_)) => format!("⚠ {}", s.nombre),
        (Some(o), _) if !o.titulo.is_empty() => o.titulo.chars().take(40).collect(),
        (Some(_), _) => String::new(),
        (None, _) => "…".into(),
    }).collect()
}

/// A script's menu (on clicking its title).
pub fn menu(i: usize, x: i32, y: i32, owner: windows::Win32::Foundation::HWND, right: bool) {
    use crate::popmenu::{Align, Opts, Pick, Place, Row};
    let Some(s) = SCRIPTS.lock().unwrap().get(i).cloned() else { return };
    let lines = s.salida.as_ref().map(|o| o.menu.clone()).unwrap_or_default();
    // Rows (submenus by level): id is the index in `lines`; fixed items start at 10 000
    fn build_rows(l: &[Linea], from: usize, level: u8) -> (Vec<Row>, usize) {
        let mut out = Vec::new();
        let mut k = from;
        while k < l.len() && l[k].nivel >= level {
            if l[k].nivel > level { k += 1; continue; }
            let x = &l[k];
            if x.sep { out.push(Row::Sep); k += 1; continue; }
            let has_children = k + 1 < l.len() && l[k + 1].nivel > level;
            if has_children {
                let (h, end) = build_rows(l, k + 1, level + 1);
                let mut sub = Row::sub(&x.texto, h);
                if let Row::Sub { enabled, .. } = &mut sub { *enabled &= !x.off; }
                out.push(sub);
                k = end;
            } else {
                let act = x.href.is_some() || x.shell.is_some() || x.refresh;
                out.push(if act { Row::item(&x.texto, k, !x.off, false) } else { Row::Info(x.texto.clone()) });
                k += 1;
            }
        }
        (out, k)
    }
    let mut rows = build_rows(&lines, 0, 0).0;
    if let Some(e) = &s.error { rows.insert(0, Row::Info(i18n::tf("No se pudo ejecutar: {}", &[e]))); }
    if !rows.is_empty() { rows.push(Row::Sep); }
    rows.push(Row::item(i18n::t("Actualizar"), 10_000, true, false));
    rows.push(Row::item(i18n::t("Abrir la carpeta de scripts"), 10_001, true, false));
    let at = Place { x, y, align: if right { Align::Right } else { Align::Left }, up: false, alt_y: None };
    let Pick::Id(id) = crate::popmenu::run(crate::popmenu::normalize(rows), Opts { at, ..Opts::at_point(owner, windows::Win32::Foundation::POINT { x, y }) }) else { return };
    match id {
        10_000 => actualizar(),
        10_001 => abrir_carpeta(),
        k => if let Some(l) = lines.get(k) {
            if let Some(h) = &l.href { sys::open(h); }
            if let Some((c, a)) = &l.shell {
                let (c, a, refresh) = (c.clone(), a.clone(), l.refresh);
                std::thread::spawn(move || { let _ = ejecutar(&c, &a, &carpeta()); if refresh { actualizar(); } });
            } else if l.refresh { actualizar(); }
        },
    }
}

pub fn actualizar() { RUN_NOW.store(true, std::sync::atomic::Ordering::Relaxed); }

pub fn abrir_carpeta() {
    let c = carpeta();
    if std::fs::create_dir_all(&c).is_ok() && std::fs::read_dir(&c).map(|mut d| d.next().is_none()).unwrap_or(false) {
        // A starter example (not run: ends in ".txt")
        let _ = std::fs::write(format!("{c}\\ejemplo.10s.ps1.txt"), "# Quita el .txt del final para verlo en la barra\r\n\"$(Get-Date -Format HH:mm:ss)\"\r\n\"---\"\r\n\"Abrir Glassbar en GitHub | href=https://github.com/PelayoNaredo/glassbar\"\r\n\"Actualizar | refresh=true\"\r\n");
    }
    sys::open(&c);
    actualizar();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_sets_interval() {
        assert_eq!(leer_nombre("bitcoin.5m.ps1"), Some(("bitcoin".into(), Duration::from_secs(300))));
        assert_eq!(leer_nombre("build.30s.cmd"), Some(("build".into(), Duration::from_secs(30))));
        assert_eq!(leer_nombre("x.1s.py"), Some(("x".into(), Duration::from_secs(5))));
        assert_eq!(leer_nombre("sin.ps1"), Some(("sin".into(), Duration::from_secs(60))));
        assert_eq!(leer_nombre("notas.txt"), None);
        assert_eq!(leer_nombre("ejemplo.10s.ps1.txt"), None);
    }

    #[test]
    fn output_parsed_like_xbar() {
        let s = leer_salida("3 tareas | color=red\r\nsegunda línea del título\r\n---\r\nAbrir | href=https://ejemplo.com\r\nLanzar | shell=\"C:\\Mis cosas\\l.cmd\" param2=b param1=a refresh=true\r\nNo | href=file:///C:/x.exe\r\n---\r\n---\r\nDetalles\r\n--Dentro | disabled=true\r\n---\r\n");
        assert_eq!(s.titulo, "3 tareas");
        assert_eq!(s.menu.len(), 6);
        assert_eq!(s.menu[0].href.as_deref(), Some("https://ejemplo.com"));
        assert_eq!(s.menu[1].shell, Some(("C:\\Mis cosas\\l.cmd".into(), vec!["a".into(), "b".into()])));
        assert!(s.menu[1].refresh);
        // File links are never opened
        assert_eq!(s.menu[2].href, None);
        assert!(s.menu[3].sep);
        assert_eq!((s.menu[5].texto.as_str(), s.menu[5].nivel, s.menu[5].off), ("Dentro", 1, true));
        assert_eq!(leer_salida("solo título").titulo, "solo título");
    }
}

/// Decodes console OEM code page output (what `cmd` and many tools write when not UTF-8).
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
