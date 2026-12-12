//! Actividades: cualquier script enseña su progreso en la isla.
//!
//! `glassbar activity --title Build --progress 0.4` (o `actividad --titulo … --progreso 40%`),
//! `--done` / `--hecho`, `--failed` / `--fallo` y `--clear` / `--quitar`. La orden busca el Glassbar
//! abierto y le manda el texto con `WM_COPYDATA`; sale con 0 si lo recibió y 1 si no.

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
pub enum Orden { Progreso { titulo: String, progreso: Option<f32> }, Fin { titulo: String, ok: bool }, Quitar }

/// Actividad en curso: título, progreso (0..1, o sin final conocido) y última noticia.
static ACT: Mutex<Option<(String, Option<f32>, Instant)>> = Mutex::new(None);
/// La que acaba de terminar (para el aviso de la isla): título y si salió bien.
pub static FIN: Mutex<(String, bool)> = Mutex::new((String::new(), true));

/// ¿Es una orden de actividad? (`glassbar activity …` o `glassbar actividad …`)
pub fn es_orden(args: &[String]) -> bool { args.get(1).is_some_and(|a| a == "activity" || a == "actividad") }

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
        _ => return None,
    })
}

/// La orden desde la línea de comandos: código de salida.
pub fn cli(args: &[String]) -> i32 {
    let Ok(orden) = leer_args(&args[2.min(args.len())..]) else { return 2 };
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
        assert!(es_orden(&v(&["glassbar.exe", "activity"])) && !es_orden(&v(&["glassbar.exe", "--nota"])));
    }
}
