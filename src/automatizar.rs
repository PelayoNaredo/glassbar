//! Automatizaciones: «cuando pase esto, haz aquello», una por línea en
//! `%APPDATA%\glassbar\automatizaciones.txt` (se crea con ejemplos comentados al abrirlo desde la
//! Configuración). Cada 2 s se mira el estado (hora, apps abiertas, Wi-Fi, corriente, batería,
//! escritorio virtual, pantallas) y, cuando algo cambia a lo que pide una regla, se hace lo suyo.
//!
//! ```text
//! hora 09:00 entre semana  => perfil Trabajo; aviso Buenos días
//! abrir code.exe           => cafeína sí
//! cerrar code.exe          => cafeína no
//! wifi Oficina             => perfil de widgets Trabajo
//! desenchufar              => volumen 30
//! batería 20               => aviso Enchufa el portátil
//! escritorio 2             => presentación sí
//! pantallas 2              => ordenar widgets
//! arranque                 => abrir https://calendar.google.com
//! ```
//!
//! Todo tiene también nombre en inglés (`time`, `open`, `close`, `plug`, `unplug`, `battery`,
//! `desktop`, `displays`, `startup` y `profile`, `widget profile`, `caffeine`, `presentation`, `volume`,
//! `notify`, `open`, `run`, `timer`, `pomodoro`, `arrange widgets`). Lo que no se entiende se ignora y la
//! Configuración dice en qué línea está.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::{i18n, live, sys};

/// Aviso a la barra: hay acciones esperando en `COLA` (se hacen en su hilo).
pub const WM_AUTO: u32 = WM_USER + 77;

#[derive(Clone, Debug, PartialEq)]
pub enum Cuando {
    /// Hora y minuto; días: 0 todos, 1 entre semana, 2 fin de semana
    Hora(u8, u8, u8),
    Abrir(String),
    Cerrar(String),
    Wifi(String),
    Enchufar,
    Desenchufar,
    /// Al bajar de ese porcentaje sin cargador
    Bateria(u8),
    /// Al pasar a ese escritorio virtual (desde 1)
    Escritorio(u8),
    /// Al quedar tantas pantallas
    Pantallas(u8),
    Arranque,
    /// Al salir y al ponerse el sol (horas del tiempo de Open-Meteo para tu ubicación)
    Amanecer,
    Anochecer,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hacer {
    Perfil(String),
    PerfilWidgets(String),
    Cafeina(Option<bool>, Option<u32>),
    Presentacion(bool),
    Volumen(u8),
    Aviso(String),
    Abrir(String),
    Ejecutar(String),
    Temporizador(u32),
    Pomodoro,
    Ordenar,
    /// Color de acento: nombre de la lista (en español o inglés), «#RRGGBB», «fondo» o «windows»
    Acento(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Regla { pub cuando: Cuando, pub hacer: Vec<Hacer> }

/// Minúsculas y sin tildes (para comparar palabras clave).
fn llano(s: &str) -> String {
    s.trim().to_lowercase().chars().map(|c| match c { 'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' | 'ü' => 'u', c => c }).collect()
}

/// Quita una de las palabras del principio (sin distinguir mayúsculas ni tildes) y devuelve el resto.
fn tras<'a>(s: &'a str, claves: &[&str]) -> Option<&'a str> {
    let l = llano(s);
    for c in claves {
        if l == *c { return Some(""); }
        if l.starts_with(&format!("{c} ")) {
            // (las tildes no cambian la longitud en caracteres: se corta por caracteres)
            let n = c.chars().count();
            let i = s.trim().char_indices().nth(n).map(|x| x.0).unwrap_or(s.trim().len());
            return Some(s.trim()[i..].trim());
        }
    }
    None
}

fn si_no(s: &str) -> Option<bool> {
    match llano(s).as_str() { "si" | "on" | "yes" | "1" | "activar" | "encender" => Some(true), "no" | "off" | "0" | "desactivar" | "apagar" => Some(false), _ => None }
}

pub fn leer_cuando(s: &str) -> Option<Cuando> {
    if let Some(r) = tras(s, &["hora", "a las", "time", "at"]) {
        let mut p = r.split_whitespace();
        let (h, m) = p.next()?.split_once(':')?;
        let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
        if h > 23 || m > 59 { return None; }
        let resto = llano(&p.collect::<Vec<_>>().join(" "));
        let dias = match resto.as_str() { "" | "todos los dias" | "every day" | "daily" => 0, "entre semana" | "weekdays" => 1, "fin de semana" | "weekend" | "weekends" => 2, _ => return None };
        return Some(Cuando::Hora(h, m, dias));
    }
    if let Some(r) = tras(s, &["al abrir", "abrir", "open", "opening"]) { return (!r.is_empty()).then(|| Cuando::Abrir(llano(r))); }
    if let Some(r) = tras(s, &["al cerrar", "cerrar", "close", "closing"]) { return (!r.is_empty()).then(|| Cuando::Cerrar(llano(r))); }
    if let Some(r) = tras(s, &["wifi", "wi-fi", "al conectar a"]) { return (!r.is_empty()).then(|| Cuando::Wifi(r.trim_matches('"').to_string())); }
    if tras(s, &["al desenchufar", "desenchufar", "unplug", "unplugged"]).is_some_and(str::is_empty) { return Some(Cuando::Desenchufar); }
    if tras(s, &["al enchufar", "enchufar", "plug", "plugged"]).is_some_and(str::is_empty) { return Some(Cuando::Enchufar); }
    if let Some(r) = tras(s, &["bateria", "battery"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return (1..=99).contains(&n).then_some(Cuando::Bateria(n)); }
    if let Some(r) = tras(s, &["escritorio", "desktop"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Cuando::Escritorio(n)); }
    if let Some(r) = tras(s, &["pantallas", "displays", "screens"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Cuando::Pantallas(n)); }
    if tras(s, &["arranque", "al arrancar", "startup"]).is_some_and(str::is_empty) { return Some(Cuando::Arranque); }
    if tras(s, &["amanecer", "al amanecer", "sunrise"]).is_some_and(str::is_empty) { return Some(Cuando::Amanecer); }
    if tras(s, &["anochecer", "al anochecer", "sunset"]).is_some_and(str::is_empty) { return Some(Cuando::Anochecer); }
    None
}

pub fn leer_hacer(s: &str) -> Option<Hacer> {
    if let Some(r) = tras(s, &["perfil de widgets", "widget profile", "widgets"]) { return (!r.is_empty()).then(|| Hacer::PerfilWidgets(r.to_string())); }
    if let Some(r) = tras(s, &["perfil", "profile"]) { return (!r.is_empty()).then(|| Hacer::Perfil(r.to_string())); }
    if let Some(r) = tras(s, &["cafeina", "caffeine"]) {
        if r.is_empty() { return Some(Hacer::Cafeina(None, None)); }
        if let Some(b) = si_no(r) { return Some(Hacer::Cafeina(Some(b), None)); }
        let n: u32 = r.trim_end_matches("min").trim().parse().ok()?;
        return Some(Hacer::Cafeina(Some(true), Some(n.clamp(1, 24 * 60))));
    }
    if let Some(r) = tras(s, &["presentacion", "modo presentacion", "presentation"]) { return Some(Hacer::Presentacion(si_no(r).unwrap_or(true))); }
    if let Some(r) = tras(s, &["volumen", "volume"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return Some(Hacer::Volumen(n.min(100))); }
    if let Some(r) = tras(s, &["aviso", "avisar", "notify", "notice"]) { return (!r.is_empty()).then(|| Hacer::Aviso(r.to_string())); }
    if let Some(r) = tras(s, &["abrir", "open"]) { return (!r.is_empty()).then(|| Hacer::Abrir(r.trim_matches('"').to_string())); }
    if let Some(r) = tras(s, &["ejecutar", "run"]) { return (!r.is_empty()).then(|| Hacer::Ejecutar(r.to_string())); }
    if let Some(r) = tras(s, &["temporizador", "timer"]) { let n: u32 = r.trim_end_matches("min").trim().parse().ok()?; return (1..=24 * 60).contains(&n).then_some(Hacer::Temporizador(n)); }
    if tras(s, &["pomodoro"]).is_some_and(str::is_empty) { return Some(Hacer::Pomodoro); }
    if tras(s, &["ordenar widgets", "arrange widgets"]).is_some_and(str::is_empty) { return Some(Hacer::Ordenar); }
    if let Some(r) = tras(s, &["acento", "color de acento", "accent"]) { return (!r.is_empty()).then(|| Hacer::Acento(r.to_string())); }
    None
}

/// Reglas del texto y números de las líneas que no se entienden (desde 1).
pub fn leer(txt: &str) -> (Vec<Regla>, Vec<usize>) {
    let (mut reglas, mut malas) = (Vec::new(), Vec::new());
    for (i, l) in txt.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        let ok = l.split_once("=>").and_then(|(c, h)| {
            let cuando = leer_cuando(c)?;
            let hacer: Option<Vec<Hacer>> = h.split(';').map(str::trim).filter(|x| !x.is_empty()).map(leer_hacer).collect();
            let hacer = hacer.filter(|v| !v.is_empty())?;
            Some(Regla { cuando, hacer })
        });
        match ok { Some(r) => reglas.push(r), None => malas.push(i + 1) }
    }
    (reglas, malas)
}

/// Lo que se mira cada vez.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    /// (hora, minuto, día de la semana 0 = domingo)
    pub hora: (u8, u8, u8),
    pub apps: HashSet<String>,
    pub wifi: String,
    pub enchufado: Option<bool>,
    pub bateria: Option<u8>,
    pub escritorio: u8,
    pub pantallas: u8,
    /// ¿Es de día? (None: aún no hay horas del sol)
    pub dia: Option<bool>,
}

/// ¿De día a esa hora, con el sol saliendo y poniéndose a esas horas («08:12», «17:53»)?
pub fn de_dia(h: u8, m: u8, sol: Option<&(String, String)>) -> Option<bool> {
    let (sale, pone) = sol?;
    let min = |s: &str| -> Option<u32> { let (a, b) = s.split_once(':')?; Some(a.parse::<u32>().ok()? * 60 + b.parse::<u32>().ok()?) };
    let (a, b, t) = (min(sale)?, min(pone)?, h as u32 * 60 + m as u32);
    Some(t >= a && t < b)
}

/// ¿Salta la regla al pasar de `antes` a `ahora`? (`antes` None: la primera vez, solo «arranque»)
pub fn salta(c: &Cuando, antes: Option<&Estado>, ahora: &Estado) -> bool {
    let Some(a) = antes else { return *c == Cuando::Arranque };
    match c {
        Cuando::Hora(h, m, dias) => {
            let (hh, mm, wd) = ahora.hora;
            let dia_ok = match dias { 1 => (1..=5).contains(&wd), 2 => wd == 0 || wd == 6, _ => true };
            (hh, mm) == (*h, *m) && (a.hora.0, a.hora.1) != (*h, *m) && dia_ok
        }
        Cuando::Abrir(x) => ahora.apps.contains(x) && !a.apps.contains(x),
        Cuando::Cerrar(x) => !ahora.apps.contains(x) && a.apps.contains(x),
        Cuando::Wifi(n) => ahora.wifi.eq_ignore_ascii_case(n) && !a.wifi.eq_ignore_ascii_case(n),
        Cuando::Enchufar => ahora.enchufado == Some(true) && a.enchufado == Some(false),
        Cuando::Desenchufar => ahora.enchufado == Some(false) && a.enchufado == Some(true),
        Cuando::Bateria(n) => ahora.enchufado == Some(false) && ahora.bateria.is_some_and(|b| b < *n) && a.bateria.is_some_and(|b| b >= *n),
        Cuando::Escritorio(n) => ahora.escritorio == *n && a.escritorio != *n,
        Cuando::Pantallas(n) => ahora.pantallas == *n && a.pantallas != *n,
        Cuando::Arranque => false,
        Cuando::Amanecer => ahora.dia == Some(true) && a.dia == Some(false),
        Cuando::Anochecer => ahora.dia == Some(false) && a.dia == Some(true),
    }
}

// ---------------------------------------------------------------- en marcha

static COLA: Mutex<VecDeque<Hacer>> = Mutex::new(VecDeque::new());
/// Texto del último aviso de una automatización (lo enseña la isla).
pub static AVISO: Mutex<String> = Mutex::new(String::new());

pub fn archivo() -> String { sys::config_dir() + "\\automatizaciones.txt" }

/// (reglas, líneas que no se entienden) del archivo de ahora.
pub fn resumen() -> (usize, Vec<usize>) {
    let (r, m) = leer(&std::fs::read_to_string(archivo()).unwrap_or_default());
    (r.len(), m)
}

const EJEMPLO: &str = "# Glassbar automations: one per line, «when => do» (several actions separated by ;)
# Automatizaciones de Glassbar: una por línea, «cuando => hacer» (varias acciones separadas por ;)
#
# When / cuando:   hora 09:00 [entre semana | fin de semana] · abrir app.exe · cerrar app.exe · wifi Nombre
#                  enchufar · desenchufar · batería 20 · escritorio 2 · pantallas 2 · arranque · amanecer · anochecer
# Do / hacer:      perfil Trabajo · perfil de widgets Nombre · cafeína sí|no|30 · presentación sí|no
#                  volumen 40 · aviso Texto · abrir ruta-o-web · ejecutar comando · temporizador 25
#                  pomodoro · ordenar widgets · acento Violeta|#8B5CF6|fondo|windows
#
# hora 09:00 entre semana => perfil de widgets Trabajo; aviso Buenos días
# abrir code.exe => cafeína sí
# cerrar code.exe => cafeína no
# desenchufar => volumen 30
# batería 20 => aviso Enchufa el portátil
# anochecer => acento Naranja
# amanecer => acento Azul
";

/// Abre el archivo (lo crea con ejemplos si no está).
pub fn abrir_archivo() {
    let p = archivo();
    if !std::path::Path::new(&p).exists() { let _ = std::fs::create_dir_all(sys::config_dir()); let _ = std::fs::write(&p, EJEMPLO); }
    sys::open(&p);
}

fn estado() -> Estado {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    let mut ps = SYSTEM_POWER_STATUS::default();
    let pw = unsafe { GetSystemPowerStatus(&mut ps).is_ok() };
    let (enchufado, bateria) = if pw && ps.BatteryFlag != 128 && ps.BatteryFlag != 255 {
        (match ps.ACLineStatus { 0 => Some(false), 1 => Some(true), _ => None }, (ps.BatteryLifePercent <= 100).then_some(ps.BatteryLifePercent))
    } else { (None, None) };
    let mut apps = HashSet::new();
    for h in sys::app_windows() {
        if let Some(p) = sys::process_path(sys::real_pid(h)) { if let Some(n) = p.rsplit('\\').next() { apps.insert(llano(n)); } }
    }
    Estado {
        hora: (t.wHour as u8, t.wMinute as u8, t.wDayOfWeek as u8),
        apps,
        wifi: crate::ccenter::wifi_ssid(),
        enchufado, bateria,
        escritorio: live::escritorios().iter().position(|e| e.1).map(|i| i as u8 + 1).unwrap_or(1),
        pantallas: unsafe { GetSystemMetrics(SM_CMONITORS) }.clamp(1, 255) as u8,
        dia: de_dia(t.wHour as u8, t.wMinute as u8, crate::weather::FORECAST.lock().unwrap().as_ref().and_then(|f| f.sun.as_ref())),
    }
}

/// Empieza a vigilar (hilo aparte). No en la demo.
pub fn empezar() {
    if sys::demo() { return; }
    std::thread::Builder::new().name("automatizaciones".into()).spawn(|| {
        let mut antes: Option<Estado> = None;
        let mut leido: Option<(std::time::SystemTime, Vec<Regla>)> = None;
        loop {
            let mt = std::fs::metadata(archivo()).and_then(|m| m.modified()).ok();
            let reglas = match (mt, &leido) {
                (Some(t), Some((t0, r))) if t == *t0 => r.clone(),
                (Some(t), _) => { let r = leer(&std::fs::read_to_string(archivo()).unwrap_or_default()).0; leido = Some((t, r.clone())); r }
                (None, _) => { leido = None; Vec::new() }
            };
            if !reglas.is_empty() {
                let ahora = estado();
                let mut hay = false;
                for r in &reglas {
                    if salta(&r.cuando, antes.as_ref(), &ahora) { COLA.lock().unwrap().extend(r.hacer.iter().cloned()); hay = true; }
                }
                if hay { unsafe { let _ = PostMessageW(Some(crate::bar_hwnd()), WM_AUTO, WPARAM(0), LPARAM(0)); } }
                antes = Some(ahora);
            } else {
                antes = None;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }).ok();
}

/// En el hilo de la barra: hace lo que esté en la cola.
pub fn hacer_cola() {
    let v: Vec<Hacer> = COLA.lock().unwrap().drain(..).collect();
    for h in v { hacer(h); }
}

fn hacer(h: Hacer) {
    match h {
        Hacer::Perfil(n) => {
            let i = n.parse::<usize>().ok().and_then(|i| i.checked_sub(1))
                .or_else(|| crate::profiles::NAMES.iter().position(|x| llano(x) == llano(&n) || llano(i18n::t(x)) == llano(&n)));
            if let Some(i) = i { crate::profiles::choose(i); }
        }
        Hacer::PerfilWidgets(n) => { if let Some(i) = crate::desk::arrange::perfiles::find(&n) { crate::desk::arrange::perfiles::apply(i); } }
        Hacer::Cafeina(on, min) => { match on { None => live::caffeine_toggle(), Some(b) => live::caffeine_set(b, min) } }
        Hacer::Presentacion(b) => { if crate::profiles::presenting() != b { crate::profiles::toggle_present(); } }
        Hacer::Volumen(n) => crate::audioout::set_volume(n as f32 / 100.0),
        Hacer::Aviso(t) => { *AVISO.lock().unwrap() = t; live::show(live::Hud::Auto, 5000); }
        Hacer::Abrir(p) => sys::open(&p),
        Hacer::Ejecutar(c) => {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("cmd").raw_arg(format!("/c {c}")).creation_flags(0x0800_0000).spawn();
        }
        Hacer::Temporizador(m) => live::timer_start(m * 60),
        Hacer::Pomodoro => live::pomodoro_start(),
        Hacer::Ordenar => crate::desk::arrange::now_direct(),
        Hacer::Acento(n) => {
            let l = llano(&n);
            let i = crate::profiles::ACCENTS.iter().position(|a| llano(a.0) == l || llano(i18n::t(a.0)) == l)
                .or_else(|| match l.as_str() { "fondo" | "wallpaper" => Some(crate::profiles::ACCENTS.len() - 2), "windows" => Some(crate::profiles::ACCENTS.len() - 1), _ => None });
            match i {
                Some(i) => crate::profiles::set_accent(i),
                // Un color propio «#RRGGBB»
                None if n.trim().starts_with('#') && n.trim().len() == 7 && u32::from_str_radix(&n.trim()[1..], 16).is_ok() => {
                    sys::set_config_value("acento", n.trim());
                    crate::profiles::load_accent();
                    crate::repaint_bars();
                    crate::desk::repaint_all();
                }
                None => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sol_y_acento() {
        let sol = ("08:12".to_string(), "17:53".to_string());
        assert_eq!(de_dia(8, 11, Some(&sol)), Some(false));
        assert_eq!(de_dia(8, 12, Some(&sol)), Some(true));
        assert_eq!(de_dia(17, 53, Some(&sol)), Some(false));
        assert_eq!(de_dia(12, 0, None), None);
        let (r, malas) = leer("anochecer => acento Naranja\nsunrise => accent #3B82F5\n");
        assert!(malas.is_empty());
        assert_eq!(r[0], Regla { cuando: Cuando::Anochecer, hacer: vec![Hacer::Acento("Naranja".into())] });
        assert_eq!(r[1].cuando, Cuando::Amanecer);
        let mut a = Estado { dia: Some(true), ..Default::default() };
        let b = Estado { dia: Some(false), ..Default::default() };
        assert!(salta(&Cuando::Anochecer, Some(&a), &b) && !salta(&Cuando::Amanecer, Some(&a), &b));
        // Sin horas del sol antes: no salta (no se sabe si cambió)
        a.dia = None;
        assert!(!salta(&Cuando::Anochecer, Some(&a), &b));
    }

    #[test]
    fn se_leen_las_reglas_en_los_dos_idiomas() {
        let (r, malas) = leer("# nada\n\nhora 09:00 entre semana => perfil Trabajo; aviso Buenos días\nopen Code.exe => caffeine on\n\
            batería 20% => avisar Enchufa\nunplug => volume 30\nescritorio 2 => presentación sí\nwifi \"Casa 5G\" => perfil de widgets Foco\n\
            arranque => abrir https://example.com; temporizador 25 min\nesto no => perfil 1\nhora 25:00 => pomodoro\ncerrar x.exe => nada\n");
        assert_eq!(malas, vec![10, 11, 12]);
        assert_eq!(r[0], Regla { cuando: Cuando::Hora(9, 0, 1), hacer: vec![Hacer::Perfil("Trabajo".into()), Hacer::Aviso("Buenos días".into())] });
        assert_eq!(r[1], Regla { cuando: Cuando::Abrir("code.exe".into()), hacer: vec![Hacer::Cafeina(Some(true), None)] });
        assert_eq!(r[2].cuando, Cuando::Bateria(20));
        assert_eq!(r[3], Regla { cuando: Cuando::Desenchufar, hacer: vec![Hacer::Volumen(30)] });
        assert_eq!(r[4].hacer, vec![Hacer::Presentacion(true)]);
        assert_eq!(r[5], Regla { cuando: Cuando::Wifi("Casa 5G".into()), hacer: vec![Hacer::PerfilWidgets("Foco".into())] });
        assert_eq!(r[6].hacer, vec![Hacer::Abrir("https://example.com".into()), Hacer::Temporizador(25)]);
        // El ejemplo que se crea no tiene reglas activas ni errores
        assert_eq!(leer(EJEMPLO), (vec![], vec![]));
        // Y descomentado, todas valen
        let des: String = EJEMPLO.lines().filter(|l| l.contains("=>") && !l.contains("«")).map(|l| l.trim_start_matches("# ").to_string() + "\n").collect();
        let (r, m) = leer(&des);
        assert_eq!((r.len(), m), (7, vec![]));
    }

    #[test]
    fn las_reglas_saltan_solo_al_cambiar() {
        let base = Estado { hora: (8, 59, 1), wifi: "Casa".into(), enchufado: Some(true), bateria: Some(50), escritorio: 1, pantallas: 1, ..Default::default() };
        let mut ahora = base.clone();
        ahora.hora = (9, 0, 1);
        assert!(salta(&Cuando::Hora(9, 0, 1), Some(&base), &ahora));
        assert!(!salta(&Cuando::Hora(9, 0, 2), Some(&base), &ahora));
        // Dentro del mismo minuto no vuelve a saltar
        assert!(!salta(&Cuando::Hora(9, 0, 0), Some(&ahora), &ahora));
        // La primera vez solo «arranque»
        assert!(salta(&Cuando::Arranque, None, &ahora) && !salta(&Cuando::Hora(9, 0, 0), None, &ahora));
        let mut b = base.clone();
        b.apps.insert("code.exe".into());
        assert!(salta(&Cuando::Abrir("code.exe".into()), Some(&base), &b));
        assert!(salta(&Cuando::Cerrar("code.exe".into()), Some(&b), &base));
        let mut d = base.clone();
        d.enchufado = Some(false);
        assert!(salta(&Cuando::Desenchufar, Some(&base), &d) && !salta(&Cuando::Enchufar, Some(&base), &d));
        let mut e = d.clone();
        e.bateria = Some(19);
        assert!(salta(&Cuando::Bateria(20), Some(&d), &e));
        assert!(!salta(&Cuando::Bateria(20), Some(&e), &e));
        let mut w = base.clone();
        w.wifi = "oficina".into();
        assert!(salta(&Cuando::Wifi("Oficina".into()), Some(&base), &w));
    }
}
