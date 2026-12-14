//! Activities: any script can show its progress on the island.
//!
//! `glassbar activity --title Build --progress 0.4`, `--done`, `--failed`, `--clear` (Spanish aliases too).
//! The command finds the running Glassbar and sends it the text via `WM_COPYDATA`; exit 0 if received, 1 if not.
//!
//! `glassbar timer 5m [--name Té]`, `glassbar notify …` and `glassbar profile 2` from a script.
//!
//! `glassbar agent --name claude --event done|input`: called by AI assistant hooks when they finish or
//! ask for permission. A click on the island goes to the terminal window that launched the command.

use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Tag of our `WM_COPYDATA` ("GBAC").
pub const MARCA: usize = 0x4742_4143;
/// With no news for this long, the activity is considered abandoned.
const EXPIRY: Duration = Duration::from_secs(15 * 60);
const MAX_TITLE: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Orden { Progreso { titulo: String, progreso: Option<f32> }, Fin { titulo: String, ok: bool }, Quitar,
    /// An assistant (`asistentes::Ia` as a number) finished (false) or asks permission (true); source window.
    Agente { ia: u8, permiso: bool, hwnd: isize },
    Temporizador { segs: u32, nombre: String }, Aviso(String), Perfil(usize) }

/// Current activity: title, progress (0..1, or indeterminate) and last update.
static ACT: Mutex<Option<(String, Option<f32>, Instant)>> = Mutex::new(None);
/// The one that just finished (for the island notice): title and success.
pub static FIN: Mutex<(String, bool)> = Mutex::new((String::new(), true));

pub fn es_orden(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| matches!(a.as_str(), "activity" | "actividad" | "agent" | "agente" | "timer" | "temporizador" | "notify" | "aviso" | "profile" | "perfil"))
}

/// `timer 5m --name Té`, `notify text`, `profile 2` (without the program name).
pub fn leer_otra(args: &[String]) -> Result<Orden, String> {
    let (cmd, rest) = args.split_first().ok_or("falta la orden")?;
    match cmd.as_str() {
        "timer" | "temporizador" => {
            let (mut name, mut time) = (String::new(), Vec::new());
            let mut it = rest.iter();
            while let Some(a) = it.next() {
                if a == "--name" || a == "--nombre" || a == "-n" { name = sanitize(it.next().ok_or("falta el nombre")?); } else { time.push(a.as_str()); }
            }
            let segs = crate::search_extra::timer_secs(&format!("timer {}", time.join(" "))).ok_or("tiempo no válido (5m, 90s, 1h 30m)")?;
            Ok(Orden::Temporizador { segs, nombre: name })
        }
        "notify" | "aviso" => {
            let t = sanitize(&rest.join(" "));
            if t.is_empty() { return Err("falta el texto".into()); }
            Ok(Orden::Aviso(t))
        }
        "profile" | "perfil" => {
            let n: usize = rest.first().and_then(|n| n.parse().ok()).filter(|n| (1..=crate::profiles::NAMES.len()).contains(n)).ok_or("perfil 1, 2 o 3")?;
            Ok(Orden::Perfil(n - 1))
        }
        _ => Err(format!("no sé qué es «{cmd}»")),
    }
}

/// Last assistant that notified: which, whether it asks permission, and its window.
pub static AGENTE: Mutex<(u8, bool, isize)> = Mutex::new((0, false, 0));

/// `--name claude --event input` -> (assistant, asks permission). Codex appends JSON: ignored.
pub fn leer_agente(args: &[String]) -> Result<(u8, bool), String> {
    let (mut ia, mut permission) = (None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--name" | "--nombre" | "-n" => {
                let n = it.next().ok_or("falta el nombre")?.to_lowercase();
                ia = Some(match n.as_str() { "claude" => 0, "codex" => 1, "gemini" => 2, "opencode" => 3, _ => return Err(format!("no conozco «{n}»")) });
            }
            "--event" | "--evento" | "-e" => {
                let e = it.next().ok_or("falta el evento")?.to_lowercase();
                permission = match e.as_str() { "done" | "stop" | "terminado" | "hecho" => false, "input" | "permission" | "permiso" | "notification" => true, _ => return Err(format!("no conozco «{e}»")) };
            }
            o if o.starts_with('{') => {}
            o => return Err(format!("no sé qué es «{o}»")),
        }
    }
    Ok((ia.ok_or("falta --name")?, permission))
}

/// Window that launched the command: walk up parent processes to the first with a window
/// (the terminal or the assistant's app).
fn parent_window() -> isize {
    let parents = crate::asistentes::padres();
    let mut p = std::process::id();
    for _ in 0..12 {
        let Some(&pp) = parents.get(&p) else { break };
        if pp == 0 || pp == p { break; }
        if let Some(h) = crate::sys::windows_of(pp).into_iter().next() { return h.0 as isize; }
        p = pp;
    }
    0
}

fn sanitize(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    if t.chars().count() > MAX_TITLE { t.chars().take(MAX_TITLE - 1).collect::<String>() + "…" } else { t.to_string() }
}

/// "0.4", "0,4", "40%", "40 %" -> 0.4. Above 1 without "%" reads as a percentage.
pub fn leer_progreso(s: &str) -> Option<f32> {
    let t = s.trim().replace(',', ".");
    let (num, pc) = match t.strip_suffix('%') { Some(n) => (n.trim().to_string(), true), None => (t, false) };
    let v: f32 = num.parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(if pc || v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0))
}

/// Arguments (without the program or the word "activity") -> command.
pub fn leer_args(args: &[String]) -> Result<Orden, String> {
    let (mut title, mut progress, mut done, mut clear) = (None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--title" | "--titulo" | "-t" => title = Some(it.next().ok_or("falta el título")?.clone()),
            "--progress" | "--progreso" | "-p" => progress = Some(leer_progreso(it.next().ok_or("falta el progreso")?).ok_or("progreso no válido")?),
            "--done" | "--hecho" => done = Some(true),
            "--failed" | "--fallo" => done = Some(false),
            "--clear" | "--quitar" => clear = true,
            // Bare words join the title (unquoted `activity Copia de seguridad`).
            o if !o.starts_with('-') => title = Some(match title.take() { Some(t) if !t.is_empty() => format!("{t} {o}"), _ => o.to_string() }),
            o => return Err(format!("no sé qué es «{o}»")),
        }
    }
    if clear { return Ok(Orden::Quitar); }
    let title = sanitize(&title.unwrap_or_default());
    let title = if title.is_empty() { "Actividad".to_string() } else { title };
    Ok(match done { Some(ok) => Orden::Fin { titulo: title, ok }, None => Orden::Progreso { titulo: title, progreso: progress } })
}

fn to_text(o: &Orden) -> String {
    match o {
        Orden::Progreso { titulo, progreso } => format!("p\n{titulo}\n{}", progreso.map(|p| p.to_string()).unwrap_or_default()),
        Orden::Fin { titulo, ok } => format!("{}\n{titulo}\n", if *ok { "h" } else { "f" }),
        Orden::Quitar => "q\n\n".into(),
        Orden::Agente { ia, permiso, hwnd } => format!("a\n{ia}\n{}{hwnd}", if *permiso { "+" } else { "-" }),
        Orden::Temporizador { segs, nombre } => format!("t\n{nombre}\n{segs}"),
        Orden::Aviso(t) => format!("n\n{t}\n"),
        Orden::Perfil(i) => format!("r\n{i}\n"),
    }
}

fn from_text(s: &str) -> Option<Orden> {
    let mut l = s.splitn(3, '\n');
    let (k, title, p) = (l.next()?, sanitize(l.next().unwrap_or("")), l.next().unwrap_or(""));
    Some(match k {
        "p" => Orden::Progreso { titulo: title, progreso: leer_progreso(p) },
        "h" => Orden::Fin { titulo: title, ok: true },
        "f" => Orden::Fin { titulo: title, ok: false },
        "q" => Orden::Quitar,
        "t" => Orden::Temporizador { segs: p.trim().parse().ok().filter(|s| *s > 0 && *s <= 24 * 3600)?, nombre: title },
        "n" if !title.is_empty() => Orden::Aviso(title),
        "r" => Orden::Perfil(title.parse().ok().filter(|i| *i < crate::profiles::NAMES.len())?),
        "a" => {
            let ia: u8 = title.parse().ok().filter(|i| *i < 4)?;
            let hwnd = p.get(1..).and_then(|h| h.parse().ok()).unwrap_or(0);
            return Some(Orden::Agente { ia, permiso: p.starts_with('+'), hwnd });
        }
        _ => return None,
    })
}

/// Command-line entry: returns the exit code.
pub fn cli(args: &[String]) -> i32 {
    let rest = &args[2.min(args.len())..];
    let cmd = if args.get(1).is_some_and(|a| !matches!(a.as_str(), "agent" | "agente" | "activity" | "actividad")) {
        match leer_otra(&args[1..]) { Ok(o) => o, Err(e) => { eprintln!("glassbar: {e}"); return 2; } }
    } else if args.get(1).is_some_and(|a| a == "agent" || a == "agente") {
        let Ok((ia, permission)) = leer_agente(rest) else { return 2 };
        Orden::Agente { ia, permiso: permission, hwnd: parent_window() }
    } else {
        let Ok(o) = leer_args(rest) else { return 2 };
        o
    };
    let txt = to_text(&cmd);
    unsafe {
        let Ok(h) = FindWindowW(w!("GlassbarWindow"), None) else { return 1 };
        let cds = COPYDATASTRUCT { dwData: MARCA, cbData: txt.len() as u32, lpData: txt.as_ptr() as *mut _ };
        let mut res = 0usize;
        let ok = SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut res));
        if ok.0 != 0 && res == 1 { 0 } else { 1 }
    }
}

/// `WM_COPYDATA` received by the bar: applies the command. `true` if it was ours.
pub fn recibir(lp: LPARAM) -> bool {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != MARCA || cds.lpData.is_null() || cds.cbData as usize > 4096 { return false; }
    let bytes = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
    let Some(cmd) = std::str::from_utf8(bytes).ok().and_then(from_text) else { return false };
    apply(cmd);
    true
}

fn apply(o: Orden) {
    match o {
        Orden::Progreso { titulo, progreso } => *ACT.lock().unwrap() = Some((titulo, progreso, Instant::now())),
        Orden::Fin { titulo, ok } => {
            *ACT.lock().unwrap() = None;
            *FIN.lock().unwrap() = (titulo, ok);
            crate::live::show(crate::live::Hud::ActFin(ok), 3500);
        }
        Orden::Quitar => *ACT.lock().unwrap() = None,
        Orden::Agente { ia, permiso, hwnd } => {
            // Already looking at that window: nothing to say.
            let fg = unsafe { GetForegroundWindow() }.0 as isize;
            if hwnd != 0 && fg == hwnd { return; }
            *AGENTE.lock().unwrap() = (ia, permiso, hwnd);
            crate::live::show(crate::live::Hud::Agente(ia, permiso), if permiso { 9000 } else { 5000 });
        }
        Orden::Temporizador { segs, nombre } => crate::relojes::temporizador(&nombre, segs),
        Orden::Aviso(t) => crate::live::nota("\u{E7E7}", &t),
        Orden::Perfil(i) => crate::profiles::choose(i),
    }
    unsafe { let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(crate::bar_hwnd()), None, false); }
}

/// Current activity (title and progress) unless expired.
pub fn actual() -> Option<(String, Option<f32>)> {
    let mut g = ACT.lock().unwrap();
    if g.as_ref().is_some_and(|a| a.2.elapsed() > EXPIRY) { *g = None; }
    g.as_ref().map(|a| (a.0.clone(), a.1))
}


#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &[&str]) -> Vec<String> { s.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn other_commands_roundtrip() {
        let t = leer_otra(&v(&["timer", "5m", "--name", "Té"])).unwrap();
        assert_eq!(t, Orden::Temporizador { segs: 300, nombre: "Té".into() });
        assert_eq!(from_text(&to_text(&t)), Some(t));
        let n = leer_otra(&v(&["notify", "Copia", "hecha"])).unwrap();
        assert_eq!(from_text(&to_text(&n)), Some(Orden::Aviso("Copia hecha".into())));
        assert_eq!(from_text(&to_text(&leer_otra(&v(&["profile", "2"])).unwrap())), Some(Orden::Perfil(1)));
        assert!(leer_otra(&v(&["profile", "9"])).is_err() && leer_otra(&v(&["timer", "pronto"])).is_err() && leer_otra(&v(&["notify"])).is_err());
        assert!(es_orden(&v(&["glassbar", "timer"])) && !es_orden(&v(&["glassbar", "--picker"])));
        // A hand-written message with an absurd timer is rejected.
        assert_eq!(from_text("t\nx\n999999999"), None);
    }

    #[test]
    fn progress_parses_several_forms() {
        assert_eq!(leer_progreso("0.4"), Some(0.4));
        assert_eq!(leer_progreso("0,25"), Some(0.25));
        assert_eq!(leer_progreso("40%"), Some(0.4));
        assert_eq!(leer_progreso("75 %"), Some(0.75));
        assert_eq!(leer_progreso("60"), Some(0.6));
        assert_eq!(leer_progreso("150%"), Some(1.0));
        assert_eq!(leer_progreso("mucho"), None);
        assert_eq!(leer_progreso("NaN"), None);
    }

    #[test]
    fn commands_parse_and_roundtrip_intact() {
        assert_eq!(leer_args(&v(&["--title", "Build", "--progress", "0.4"])), Ok(Orden::Progreso { titulo: "Build".into(), progreso: Some(0.4) }));
        assert_eq!(leer_args(&v(&["--titulo", "Copia", "--hecho"])), Ok(Orden::Fin { titulo: "Copia".into(), ok: true }));
        assert_eq!(leer_args(&v(&["-t", "Tests", "--failed"])), Ok(Orden::Fin { titulo: "Tests".into(), ok: false }));
        assert_eq!(leer_args(&v(&["--clear"])), Ok(Orden::Quitar));
        assert_eq!(leer_args(&v(&[])), Ok(Orden::Progreso { titulo: "Actividad".into(), progreso: None }));
        assert!(leer_args(&v(&["--progress"])).is_err());
        assert!(leer_args(&v(&["--raro"])).is_err());
        assert_eq!(leer_args(&v(&["--title", "Copia", "de", "seguridad"])), Ok(Orden::Progreso { titulo: "Copia de seguridad".into(), progreso: None }));
        // No newlines and no endless titles.
        let long = "x".repeat(200);
        let Ok(Orden::Progreso { titulo, .. }) = leer_args(&v(&["--title", &format!("a\nb{long}")])) else { panic!() };
        assert!(!titulo.contains('\n') && titulo.chars().count() == MAX_TITLE);
        for o in [Orden::Progreso { titulo: "Build".into(), progreso: Some(0.5) }, Orden::Progreso { titulo: "Sync".into(), progreso: None },
                  Orden::Fin { titulo: "Build".into(), ok: false }, Orden::Quitar] {
            assert_eq!(from_text(&to_text(&o)), Some(o));
        }
        assert_eq!(leer_agente(&v(&["--name", "claude", "--event", "input"])), Ok((0, true)));
        assert_eq!(leer_agente(&v(&["--name", "Codex", "--event", "done", "{\"type\":\"agent-turn-complete\"}"])), Ok((1, false)));
        assert!(leer_agente(&v(&["--event", "done"])).is_err() && leer_agente(&v(&["--name", "otro"])).is_err());
        for o in [Orden::Agente { ia: 2, permiso: true, hwnd: 0x1234 }, Orden::Agente { ia: 0, permiso: false, hwnd: 0 }] { assert_eq!(from_text(&to_text(&o)), Some(o)); }
        assert!(es_orden(&v(&["glassbar.exe", "agent"])));
        assert!(es_orden(&v(&["glassbar.exe", "activity"])) && !es_orden(&v(&["glassbar.exe", "--nota"])));
    }
}
