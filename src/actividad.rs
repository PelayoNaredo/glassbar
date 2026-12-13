//! Actividades: cualquier script enseña su progreso en la isla.
//!
//! `glassbar activity --title Build --progress 0.4` (o `actividad --titulo … --progreso 40%`),
//! `--done` / `--hecho`, `--failed` / `--fallo` y `--clear` / `--quitar`. La orden busca el Glassbar
//! abierto y le manda el texto con `WM_COPYDATA`; sale con 0 si lo recibió y 1 si no.
//!
//! `glassbar timer 5m [--name Té]`, `glassbar notify Copia hecha` y `glassbar profile 2`: temporizador,
//! aviso en la isla y cambio de perfil (1, 2 o 3) desde un script.
//!
//! `glassbar agent --name claude --event done` (o `--event input`): lo llaman los ganchos de los
//! asistentes de IA cuando terminan o piden permiso. La isla lo dice y un clic lleva a su ventana (la
//! de la terminal desde la que se lanzó la orden).

use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Marca de nuestros `WM_COPYDATA` («GBAC»).
pub const MARCA: usize = 0x4742_4143;
/// Sin noticias durante este tiempo, la actividad se da por abandonada.
const CADUCA: Duration = Duration::from_secs(15 * 60);
const MAX_TITULO: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Orden { Progreso { titulo: String, progreso: Option<f32> }, Fin { titulo: String, ok: bool }, Quitar,
    /// Un asistente (`asistentes::Ia` como número) terminó (false) o pide permiso (true); ventana de la que viene
    Agente { ia: u8, permiso: bool, hwnd: isize },
    Temporizador { segs: u32, nombre: String }, Aviso(String), Perfil(usize) }

/// Actividad en curso: título, progreso (0..1, o sin final conocido) y última noticia.
static ACT: Mutex<Option<(String, Option<f32>, Instant)>> = Mutex::new(None);
/// La que acaba de terminar (para el aviso de la isla): título y si salió bien.
pub static FIN: Mutex<(String, bool)> = Mutex::new((String::new(), true));

/// ¿Es una orden de actividad? (`glassbar activity …` o `glassbar actividad …`)
pub fn es_orden(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| matches!(a.as_str(), "activity" | "actividad" | "agent" | "agente" | "timer" | "temporizador" | "notify" | "aviso" | "profile" | "perfil"))
}

/// `timer 5m --name Té`, `notify texto`, `profile 2` (sin el programa).
pub fn leer_otra(args: &[String]) -> Result<Orden, String> {
    let (cmd, resto) = args.split_first().ok_or("falta la orden")?;
    match cmd.as_str() {
        "timer" | "temporizador" => {
            let (mut nombre, mut tiempo) = (String::new(), Vec::new());
            let mut it = resto.iter();
            while let Some(a) = it.next() {
                if a == "--name" || a == "--nombre" || a == "-n" { nombre = limpia(it.next().ok_or("falta el nombre")?); } else { tiempo.push(a.as_str()); }
            }
            let segs = crate::search_extra::timer_secs(&format!("timer {}", tiempo.join(" "))).ok_or("tiempo no válido (5m, 90s, 1h 30m)")?;
            Ok(Orden::Temporizador { segs, nombre })
        }
        "notify" | "aviso" => {
            let t = limpia(&resto.join(" "));
            if t.is_empty() { return Err("falta el texto".into()); }
            Ok(Orden::Aviso(t))
        }
        "profile" | "perfil" => {
            let n: usize = resto.first().and_then(|n| n.parse().ok()).filter(|n| (1..=crate::profiles::NAMES.len()).contains(n)).ok_or("perfil 1, 2 o 3")?;
            Ok(Orden::Perfil(n - 1))
        }
        _ => Err(format!("no sé qué es «{cmd}»")),
    }
}

/// Asistente que avisó por última vez: cuál, si pide permiso y su ventana.
pub static AGENTE: Mutex<(u8, bool, isize)> = Mutex::new((0, false, 0));

/// `--name claude --event input` → (asistente, pide permiso). Codex añade un JSON al final: se ignora.
pub fn leer_agente(args: &[String]) -> Result<(u8, bool), String> {
    let (mut ia, mut permiso) = (None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--name" | "--nombre" | "-n" => {
                let n = it.next().ok_or("falta el nombre")?.to_lowercase();
                ia = Some(match n.as_str() { "claude" => 0, "codex" => 1, "gemini" => 2, "opencode" => 3, _ => return Err(format!("no conozco «{n}»")) });
            }
            "--event" | "--evento" | "-e" => {
                let e = it.next().ok_or("falta el evento")?.to_lowercase();
                permiso = match e.as_str() { "done" | "stop" | "terminado" | "hecho" => false, "input" | "permission" | "permiso" | "notification" => true, _ => return Err(format!("no conozco «{e}»")) };
            }
            o if o.starts_with('{') => {}
            o => return Err(format!("no sé qué es «{o}»")),
        }
    }
    Ok((ia.ok_or("falta --name")?, permiso))
}

/// La ventana desde la que se lanzó la orden: subiendo por los padres hasta uno que tenga ventana
/// (la terminal o la app del asistente).
fn ventana_del_padre() -> isize {
    let padre = crate::asistentes::padres();
    let mut p = std::process::id();
    for _ in 0..12 {
        let Some(&pp) = padre.get(&p) else { break };
        if pp == 0 || pp == p { break; }
        if let Some(h) = crate::sys::windows_of(pp).into_iter().next() { return h.0 as isize; }
        p = pp;
    }
    0
}

fn limpia(s: &str) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).collect();
    let t = t.trim();
    if t.chars().count() > MAX_TITULO { t.chars().take(MAX_TITULO - 1).collect::<String>() + "…" } else { t.to_string() }
}

/// «0.4», «0,4», «40%», «40 %» → 0.4. Más de 1 sin «%» se lee como tanto por ciento.
pub fn leer_progreso(s: &str) -> Option<f32> {
    let t = s.trim().replace(',', ".");
    let (num, pc) = match t.strip_suffix('%') { Some(n) => (n.trim().to_string(), true), None => (t, false) };
    let v: f32 = num.parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(if pc || v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0))
}

/// Argumentos (sin el programa ni la palabra «activity») → orden.
pub fn leer_args(args: &[String]) -> Result<Orden, String> {
    let (mut titulo, mut progreso, mut fin, mut quitar) = (None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--title" | "--titulo" | "-t" => titulo = Some(it.next().ok_or("falta el título")?.clone()),
            "--progress" | "--progreso" | "-p" => progreso = Some(leer_progreso(it.next().ok_or("falta el progreso")?).ok_or("progreso no válido")?),
            "--done" | "--hecho" => fin = Some(true),
            "--failed" | "--fallo" => fin = Some(false),
            "--clear" | "--quitar" => quitar = true,
            // Palabras sueltas: parte del título (`activity Copia de seguridad` sin comillas)
            o if !o.starts_with('-') => titulo = Some(match titulo.take() { Some(t) if !t.is_empty() => format!("{t} {o}"), _ => o.to_string() }),
            o => return Err(format!("no sé qué es «{o}»")),
        }
    }
    if quitar { return Ok(Orden::Quitar); }
    let titulo = limpia(&titulo.unwrap_or_default());
    let titulo = if titulo.is_empty() { "Actividad".to_string() } else { titulo };
    Ok(match fin { Some(ok) => Orden::Fin { titulo, ok }, None => Orden::Progreso { titulo, progreso } })
}

fn a_texto(o: &Orden) -> String {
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

fn de_texto(s: &str) -> Option<Orden> {
    let mut l = s.splitn(3, '\n');
    let (k, titulo, p) = (l.next()?, limpia(l.next().unwrap_or("")), l.next().unwrap_or(""));
    Some(match k {
        "p" => Orden::Progreso { titulo, progreso: leer_progreso(p) },
        "h" => Orden::Fin { titulo, ok: true },
        "f" => Orden::Fin { titulo, ok: false },
        "q" => Orden::Quitar,
        "t" => Orden::Temporizador { segs: p.trim().parse().ok().filter(|s| *s > 0 && *s <= 24 * 3600)?, nombre: titulo },
        "n" if !titulo.is_empty() => Orden::Aviso(titulo),
        "r" => Orden::Perfil(titulo.parse().ok().filter(|i| *i < crate::profiles::NAMES.len())?),
        "a" => {
            let ia: u8 = titulo.parse().ok().filter(|i| *i < 4)?;
            let hwnd = p.get(1..).and_then(|h| h.parse().ok()).unwrap_or(0);
            return Some(Orden::Agente { ia, permiso: p.starts_with('+'), hwnd });
        }
        _ => return None,
    })
}

/// La orden desde la línea de comandos: código de salida.
pub fn cli(args: &[String]) -> i32 {
    let resto = &args[2.min(args.len())..];
    let orden = if args.get(1).is_some_and(|a| !matches!(a.as_str(), "agent" | "agente" | "activity" | "actividad")) {
        match leer_otra(&args[1..]) { Ok(o) => o, Err(e) => { eprintln!("glassbar: {e}"); return 2; } }
    } else if args.get(1).is_some_and(|a| a == "agent" || a == "agente") {
        let Ok((ia, permiso)) = leer_agente(resto) else { return 2 };
        Orden::Agente { ia, permiso, hwnd: ventana_del_padre() }
    } else {
        let Ok(o) = leer_args(resto) else { return 2 };
        o
    };
    let txt = a_texto(&orden);
    unsafe {
        let Ok(h) = FindWindowW(w!("GlassbarWindow"), None) else { return 1 };
        let cds = COPYDATASTRUCT { dwData: MARCA, cbData: txt.len() as u32, lpData: txt.as_ptr() as *mut _ };
        let mut res = 0usize;
        let ok = SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut res));
        if ok.0 != 0 && res == 1 { 0 } else { 1 }
    }
}

/// `WM_COPYDATA` recibido en la barra: aplica la orden. `true` si era nuestra.
pub fn recibir(lp: LPARAM) -> bool {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != MARCA || cds.lpData.is_null() || cds.cbData as usize > 4096 { return false; }
    let bytes = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
    let Some(orden) = std::str::from_utf8(bytes).ok().and_then(de_texto) else { return false };
    aplicar(orden);
    true
}

fn aplicar(o: Orden) {
    match o {
        Orden::Progreso { titulo, progreso } => *ACT.lock().unwrap() = Some((titulo, progreso, Instant::now())),
        Orden::Fin { titulo, ok } => {
            *ACT.lock().unwrap() = None;
            *FIN.lock().unwrap() = (titulo, ok);
            crate::live::show(crate::live::Hud::ActFin(ok), 3500);
        }
        Orden::Quitar => *ACT.lock().unwrap() = None,
        Orden::Agente { ia, permiso, hwnd } => {
            // Si ya estás mirando esa ventana, no hace falta decir nada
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

/// La actividad en curso (título y progreso), si no ha caducado.
pub fn actual() -> Option<(String, Option<f32>)> {
    let mut g = ACT.lock().unwrap();
    if g.as_ref().is_some_and(|a| a.2.elapsed() > CADUCA) { *g = None; }
    g.as_ref().map(|a| (a.0.clone(), a.1))
}


#[cfg(test)]
mod tests {
    use super::*;
    fn v(s: &[&str]) -> Vec<String> { s.iter().map(|x| x.to_string()).collect() }

    #[test]
    fn otras_ordenes_ida_y_vuelta() {
        let t = leer_otra(&v(&["timer", "5m", "--name", "Té"])).unwrap();
        assert_eq!(t, Orden::Temporizador { segs: 300, nombre: "Té".into() });
        assert_eq!(de_texto(&a_texto(&t)), Some(t));
        let n = leer_otra(&v(&["notify", "Copia", "hecha"])).unwrap();
        assert_eq!(de_texto(&a_texto(&n)), Some(Orden::Aviso("Copia hecha".into())));
        assert_eq!(de_texto(&a_texto(&leer_otra(&v(&["profile", "2"])).unwrap())), Some(Orden::Perfil(1)));
        assert!(leer_otra(&v(&["profile", "9"])).is_err() && leer_otra(&v(&["timer", "pronto"])).is_err() && leer_otra(&v(&["notify"])).is_err());
        assert!(es_orden(&v(&["glassbar", "timer"])) && !es_orden(&v(&["glassbar", "--picker"])));
        // Un texto a mano con un temporizador absurdo no pasa
        assert_eq!(de_texto("t\nx\n999999999"), None);
    }

    #[test]
    fn el_progreso_se_lee_de_varias_formas() {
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
    fn las_ordenes_se_leen_y_viajan_enteras() {
        assert_eq!(leer_args(&v(&["--title", "Build", "--progress", "0.4"])), Ok(Orden::Progreso { titulo: "Build".into(), progreso: Some(0.4) }));
        assert_eq!(leer_args(&v(&["--titulo", "Copia", "--hecho"])), Ok(Orden::Fin { titulo: "Copia".into(), ok: true }));
        assert_eq!(leer_args(&v(&["-t", "Tests", "--failed"])), Ok(Orden::Fin { titulo: "Tests".into(), ok: false }));
        assert_eq!(leer_args(&v(&["--clear"])), Ok(Orden::Quitar));
        assert_eq!(leer_args(&v(&[])), Ok(Orden::Progreso { titulo: "Actividad".into(), progreso: None }));
        assert!(leer_args(&v(&["--progress"])).is_err());
        assert!(leer_args(&v(&["--raro"])).is_err());
        assert_eq!(leer_args(&v(&["--title", "Copia", "de", "seguridad"])), Ok(Orden::Progreso { titulo: "Copia de seguridad".into(), progreso: None }));
        // Sin saltos de línea ni títulos interminables
        let largo = "x".repeat(200);
        let Ok(Orden::Progreso { titulo, .. }) = leer_args(&v(&["--title", &format!("a\nb{largo}")])) else { panic!() };
        assert!(!titulo.contains('\n') && titulo.chars().count() == MAX_TITULO);
        for o in [Orden::Progreso { titulo: "Build".into(), progreso: Some(0.5) }, Orden::Progreso { titulo: "Sync".into(), progreso: None },
                  Orden::Fin { titulo: "Build".into(), ok: false }, Orden::Quitar] {
            assert_eq!(de_texto(&a_texto(&o)), Some(o));
        }
        assert_eq!(leer_agente(&v(&["--name", "claude", "--event", "input"])), Ok((0, true)));
        assert_eq!(leer_agente(&v(&["--name", "Codex", "--event", "done", "{\"type\":\"agent-turn-complete\"}"])), Ok((1, false)));
        assert!(leer_agente(&v(&["--event", "done"])).is_err() && leer_agente(&v(&["--name", "otro"])).is_err());
        for o in [Orden::Agente { ia: 2, permiso: true, hwnd: 0x1234 }, Orden::Agente { ia: 0, permiso: false, hwnd: 0 }] { assert_eq!(de_texto(&a_texto(&o)), Some(o)); }
        assert!(es_orden(&v(&["glassbar.exe", "agent"])));
        assert!(es_orden(&v(&["glassbar.exe", "activity"])) && !es_orden(&v(&["glassbar.exe", "--nota"])));
    }
}
