//! Automations: "when this happens, do that", one per line in `%APPDATA%\glassbar\automatizaciones.txt`.
//! State is polled every 2 s; a rule fires when its condition becomes true. Format: see `EXAMPLE`.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use crate::{i18n, live, sys};

/// Tells the bar there are actions waiting in `QUEUE` (they run on its thread).
pub const WM_AUTO: u32 = WM_USER + 77;

#[derive(Clone, Debug, PartialEq)]
pub enum Cuando {
    /// Hour and minute; days: 0 all, 1 weekdays, 2 weekend
    Hora(u8, u8, u8),
    Abrir(String),
    Cerrar(String),
    Wifi(String),
    Enchufar,
    Desenchufar,
    /// On dropping below that percentage while unplugged
    Bateria(u8),
    /// On switching to that virtual desktop (1-based)
    Escritorio(u8),
    /// When that many monitors remain
    Pantallas(u8),
    Arranque,
    /// At sunrise and sunset (Open-Meteo times for your location)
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
    /// Accent color: list name (Spanish or English), "#RRGGBB", "fondo" or "windows"
    Acento(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Regla { pub cuando: Cuando, pub hacer: Vec<Hacer> }

/// Lowercase without accents, for keyword matching.
fn plain(s: &str) -> String {
    s.trim().to_lowercase().chars().map(|c| match c { 'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' | 'ü' => 'u', c => c }).collect()
}

/// Strips one of the leading keywords (case and accent insensitive) and returns the rest.
fn after_keyword<'a>(s: &'a str, keywords: &[&str]) -> Option<&'a str> {
    let l = plain(s);
    for c in keywords {
        if l == *c { return Some(""); }
        if l.starts_with(&format!("{c} ")) {
            // Accents do not change the char count, so cut by chars
            let n = c.chars().count();
            let i = s.trim().char_indices().nth(n).map(|x| x.0).unwrap_or(s.trim().len());
            return Some(s.trim()[i..].trim());
        }
    }
    None
}

fn yes_no(s: &str) -> Option<bool> {
    match plain(s).as_str() { "si" | "on" | "yes" | "1" | "activar" | "encender" => Some(true), "no" | "off" | "0" | "desactivar" | "apagar" => Some(false), _ => None }
}

pub fn leer_cuando(s: &str) -> Option<Cuando> {
    if let Some(r) = after_keyword(s, &["hora", "a las", "time", "at"]) {
        let mut p = r.split_whitespace();
        let (h, m) = p.next()?.split_once(':')?;
        let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
        if h > 23 || m > 59 { return None; }
        let rest = plain(&p.collect::<Vec<_>>().join(" "));
        let days = match rest.as_str() { "" | "todos los dias" | "every day" | "daily" => 0, "entre semana" | "weekdays" => 1, "fin de semana" | "weekend" | "weekends" => 2, _ => return None };
        return Some(Cuando::Hora(h, m, days));
    }
    if let Some(r) = after_keyword(s, &["al abrir", "abrir", "open", "opening"]) { return (!r.is_empty()).then(|| Cuando::Abrir(plain(r))); }
    if let Some(r) = after_keyword(s, &["al cerrar", "cerrar", "close", "closing"]) { return (!r.is_empty()).then(|| Cuando::Cerrar(plain(r))); }
    if let Some(r) = after_keyword(s, &["wifi", "wi-fi", "al conectar a"]) { return (!r.is_empty()).then(|| Cuando::Wifi(r.trim_matches('"').to_string())); }
    if after_keyword(s, &["al desenchufar", "desenchufar", "unplug", "unplugged"]).is_some_and(str::is_empty) { return Some(Cuando::Desenchufar); }
    if after_keyword(s, &["al enchufar", "enchufar", "plug", "plugged"]).is_some_and(str::is_empty) { return Some(Cuando::Enchufar); }
    if let Some(r) = after_keyword(s, &["bateria", "battery"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return (1..=99).contains(&n).then_some(Cuando::Bateria(n)); }
    if let Some(r) = after_keyword(s, &["escritorio", "desktop"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Cuando::Escritorio(n)); }
    if let Some(r) = after_keyword(s, &["pantallas", "displays", "screens"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Cuando::Pantallas(n)); }
    if after_keyword(s, &["arranque", "al arrancar", "startup"]).is_some_and(str::is_empty) { return Some(Cuando::Arranque); }
    if after_keyword(s, &["amanecer", "al amanecer", "sunrise"]).is_some_and(str::is_empty) { return Some(Cuando::Amanecer); }
    if after_keyword(s, &["anochecer", "al anochecer", "sunset"]).is_some_and(str::is_empty) { return Some(Cuando::Anochecer); }
    None
}

pub fn leer_hacer(s: &str) -> Option<Hacer> {
    if let Some(r) = after_keyword(s, &["perfil de widgets", "widget profile", "widgets"]) { return (!r.is_empty()).then(|| Hacer::PerfilWidgets(r.to_string())); }
    if let Some(r) = after_keyword(s, &["perfil", "profile"]) { return (!r.is_empty()).then(|| Hacer::Perfil(r.to_string())); }
    if let Some(r) = after_keyword(s, &["cafeina", "caffeine"]) {
        if r.is_empty() { return Some(Hacer::Cafeina(None, None)); }
        if let Some(b) = yes_no(r) { return Some(Hacer::Cafeina(Some(b), None)); }
        let n: u32 = r.trim_end_matches("min").trim().parse().ok()?;
        return Some(Hacer::Cafeina(Some(true), Some(n.clamp(1, 24 * 60))));
    }
    if let Some(r) = after_keyword(s, &["presentacion", "modo presentacion", "presentation"]) { return Some(Hacer::Presentacion(yes_no(r).unwrap_or(true))); }
    if let Some(r) = after_keyword(s, &["volumen", "volume"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return Some(Hacer::Volumen(n.min(100))); }
    if let Some(r) = after_keyword(s, &["aviso", "avisar", "notify", "notice"]) { return (!r.is_empty()).then(|| Hacer::Aviso(r.to_string())); }
    if let Some(r) = after_keyword(s, &["abrir", "open"]) { return (!r.is_empty()).then(|| Hacer::Abrir(r.trim_matches('"').to_string())); }
    if let Some(r) = after_keyword(s, &["ejecutar", "run"]) { return (!r.is_empty()).then(|| Hacer::Ejecutar(r.to_string())); }
    if let Some(r) = after_keyword(s, &["temporizador", "timer"]) { let n: u32 = r.trim_end_matches("min").trim().parse().ok()?; return (1..=24 * 60).contains(&n).then_some(Hacer::Temporizador(n)); }
    if after_keyword(s, &["pomodoro"]).is_some_and(str::is_empty) { return Some(Hacer::Pomodoro); }
    if after_keyword(s, &["ordenar widgets", "arrange widgets"]).is_some_and(str::is_empty) { return Some(Hacer::Ordenar); }
    if let Some(r) = after_keyword(s, &["acento", "color de acento", "accent"]) { return (!r.is_empty()).then(|| Hacer::Acento(r.to_string())); }
    None
}

/// Rules from the text, plus 1-based numbers of the lines that could not be parsed.
pub fn leer(txt: &str) -> (Vec<Regla>, Vec<usize>) {
    let (mut rules, mut bad) = (Vec::new(), Vec::new());
    for (i, l) in txt.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        let ok = l.split_once("=>").and_then(|(c, h)| {
            let when = leer_cuando(c)?;
            let actions: Option<Vec<Hacer>> = h.split(';').map(str::trim).filter(|x| !x.is_empty()).map(leer_hacer).collect();
            let actions = actions.filter(|v| !v.is_empty())?;
            Some(Regla { cuando: when, hacer: actions })
        });
        match ok { Some(r) => rules.push(r), None => bad.push(i + 1) }
    }
    (rules, bad)
}

/// State polled on each tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Estado {
    /// (hour, minute, weekday 0 = Sunday)
    pub hora: (u8, u8, u8),
    pub apps: HashSet<String>,
    pub wifi: String,
    pub enchufado: Option<bool>,
    pub bateria: Option<u8>,
    pub escritorio: u8,
    pub pantallas: u8,
    /// Daytime? (None: no sun times yet)
    pub dia: Option<bool>,
}

/// Daytime at that time, given sunrise and sunset ("08:12", "17:53")?
pub fn de_dia(h: u8, m: u8, sun: Option<&(String, String)>) -> Option<bool> {
    let (rise, set) = sun?;
    let min = |s: &str| -> Option<u32> { let (a, b) = s.split_once(':')?; Some(a.parse::<u32>().ok()? * 60 + b.parse::<u32>().ok()?) };
    let (a, b, t) = (min(rise)?, min(set)?, h as u32 * 60 + m as u32);
    Some(t >= a && t < b)
}

/// Does the rule fire going from `prev` to `now`? (`prev` None: first tick, only startup)
pub fn salta(c: &Cuando, prev: Option<&Estado>, now: &Estado) -> bool {
    let Some(a) = prev else { return *c == Cuando::Arranque };
    match c {
        Cuando::Hora(h, m, days) => {
            let (hh, mm, wd) = now.hora;
            let day_ok = match days { 1 => (1..=5).contains(&wd), 2 => wd == 0 || wd == 6, _ => true };
            (hh, mm) == (*h, *m) && (a.hora.0, a.hora.1) != (*h, *m) && day_ok
        }
        Cuando::Abrir(x) => now.apps.contains(x) && !a.apps.contains(x),
        Cuando::Cerrar(x) => !now.apps.contains(x) && a.apps.contains(x),
        Cuando::Wifi(n) => now.wifi.eq_ignore_ascii_case(n) && !a.wifi.eq_ignore_ascii_case(n),
        Cuando::Enchufar => now.enchufado == Some(true) && a.enchufado == Some(false),
        Cuando::Desenchufar => now.enchufado == Some(false) && a.enchufado == Some(true),
        Cuando::Bateria(n) => now.enchufado == Some(false) && now.bateria.is_some_and(|b| b < *n) && a.bateria.is_some_and(|b| b >= *n),
        Cuando::Escritorio(n) => now.escritorio == *n && a.escritorio != *n,
        Cuando::Pantallas(n) => now.pantallas == *n && a.pantallas != *n,
        Cuando::Arranque => false,
        Cuando::Amanecer => now.dia == Some(true) && a.dia == Some(false),
        Cuando::Anochecer => now.dia == Some(false) && a.dia == Some(true),
    }
}

// Runtime
static QUEUE: Mutex<VecDeque<Hacer>> = Mutex::new(VecDeque::new());
/// Text of the last automation notice (shown on the island).
pub static AVISO: Mutex<String> = Mutex::new(String::new());

pub fn archivo() -> String { sys::config_dir() + "\\automatizaciones.txt" }

/// (rule count, unparsed lines) of the current file.
pub fn resumen() -> (usize, Vec<usize>) {
    let (r, m) = leer(&std::fs::read_to_string(archivo()).unwrap_or_default());
    (r.len(), m)
}

const EXAMPLE: &str = "# Glassbar automations: one per line, «when => do» (several actions separated by ;)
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

/// Opens the file, creating it with examples if missing.
pub fn abrir_archivo() {
    let p = archivo();
    if !std::path::Path::new(&p).exists() { let _ = std::fs::create_dir_all(sys::config_dir()); let _ = std::fs::write(&p, EXAMPLE); }
    sys::open(&p);
}

fn current_state() -> Estado {
    use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let t = unsafe { GetLocalTime() };
    let mut ps = SYSTEM_POWER_STATUS::default();
    let pw = unsafe { GetSystemPowerStatus(&mut ps).is_ok() };
    let (plugged, battery) = if pw && ps.BatteryFlag != 128 && ps.BatteryFlag != 255 {
        (match ps.ACLineStatus { 0 => Some(false), 1 => Some(true), _ => None }, (ps.BatteryLifePercent <= 100).then_some(ps.BatteryLifePercent))
    } else { (None, None) };
    let mut apps = HashSet::new();
    for h in sys::app_windows() {
        if let Some(p) = sys::process_path(sys::real_pid(h)) { if let Some(n) = p.rsplit('\\').next() { apps.insert(plain(n)); } }
    }
    Estado {
        hora: (t.wHour as u8, t.wMinute as u8, t.wDayOfWeek as u8),
        apps,
        wifi: crate::ccenter::wifi_ssid(),
        enchufado: plugged, bateria: battery,
        escritorio: live::escritorios().iter().position(|e| e.1).map(|i| i as u8 + 1).unwrap_or(1),
        pantallas: unsafe { GetSystemMetrics(SM_CMONITORS) }.clamp(1, 255) as u8,
        dia: de_dia(t.wHour as u8, t.wMinute as u8, crate::weather::FORECAST.lock().unwrap().as_ref().and_then(|f| f.sun.as_ref())),
    }
}

/// Starts watching on a separate thread. Not in demo mode.
pub fn empezar() {
    if sys::demo() { return; }
    std::thread::Builder::new().name("automatizaciones".into()).spawn(|| {
        let mut prev: Option<Estado> = None;
        let mut loaded: Option<(std::time::SystemTime, Vec<Regla>)> = None;
        loop {
            let mt = std::fs::metadata(archivo()).and_then(|m| m.modified()).ok();
            let rules = match (mt, &loaded) {
                (Some(t), Some((t0, r))) if t == *t0 => r.clone(),
                (Some(t), _) => { let r = leer(&std::fs::read_to_string(archivo()).unwrap_or_default()).0; loaded = Some((t, r.clone())); r }
                (None, _) => { loaded = None; Vec::new() }
            };
            if !rules.is_empty() {
                let now = current_state();
                let mut any = false;
                for r in &rules {
                    if salta(&r.cuando, prev.as_ref(), &now) { QUEUE.lock().unwrap().extend(r.hacer.iter().cloned()); any = true; }
                }
                if any { unsafe { let _ = PostMessageW(Some(crate::bar_hwnd()), WM_AUTO, WPARAM(0), LPARAM(0)); } }
                prev = Some(now);
            } else {
                prev = None;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }).ok();
}

/// On the bar thread: runs the queued actions.
pub fn hacer_cola() {
    let v: Vec<Hacer> = QUEUE.lock().unwrap().drain(..).collect();
    for h in v { run_action(h); }
}

fn run_action(h: Hacer) {
    match h {
        Hacer::Perfil(n) => {
            let i = n.parse::<usize>().ok().and_then(|i| i.checked_sub(1))
                .or_else(|| crate::profiles::NAMES.iter().position(|x| plain(x) == plain(&n) || plain(i18n::t(x)) == plain(&n)));
            if let Some(i) = i { crate::profiles::choose(i); }
        }
        Hacer::PerfilWidgets(n) => { if let Some(i) = crate::desk::arrange::profiles::find(&n) { crate::desk::arrange::profiles::apply(i); } }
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
            let l = plain(&n);
            let i = crate::profiles::ACCENTS.iter().position(|a| plain(a.0) == l || plain(i18n::t(a.0)) == l)
                .or_else(|| match l.as_str() { "fondo" | "wallpaper" => Some(crate::profiles::ACCENTS.len() - 2), "windows" => Some(crate::profiles::ACCENTS.len() - 1), _ => None });
            match i {
                Some(i) => crate::profiles::set_accent(i),
                // A custom "#RRGGBB" color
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
    fn sun_and_accent() {
        let sun = ("08:12".to_string(), "17:53".to_string());
        assert_eq!(de_dia(8, 11, Some(&sun)), Some(false));
        assert_eq!(de_dia(8, 12, Some(&sun)), Some(true));
        assert_eq!(de_dia(17, 53, Some(&sun)), Some(false));
        assert_eq!(de_dia(12, 0, None), None);
        let (r, bad) = leer("anochecer => acento Naranja\nsunrise => accent #3B82F5\n");
        assert!(bad.is_empty());
        assert_eq!(r[0], Regla { cuando: Cuando::Anochecer, hacer: vec![Hacer::Acento("Naranja".into())] });
        assert_eq!(r[1].cuando, Cuando::Amanecer);
        let mut a = Estado { dia: Some(true), ..Default::default() };
        let b = Estado { dia: Some(false), ..Default::default() };
        assert!(salta(&Cuando::Anochecer, Some(&a), &b) && !salta(&Cuando::Amanecer, Some(&a), &b));
        // No previous sun times: does not fire (cannot tell if it changed)
        a.dia = None;
        assert!(!salta(&Cuando::Anochecer, Some(&a), &b));
    }

    #[test]
    fn rules_parse_in_both_languages() {
        let (r, bad) = leer("# nada\n\nhora 09:00 entre semana => perfil Trabajo; aviso Buenos días\nopen Code.exe => caffeine on\n\
            batería 20% => avisar Enchufa\nunplug => volume 30\nescritorio 2 => presentación sí\nwifi \"Casa 5G\" => perfil de widgets Foco\n\
            arranque => abrir https://example.com; temporizador 25 min\nesto no => perfil 1\nhora 25:00 => pomodoro\ncerrar x.exe => nada\n");
        assert_eq!(bad, vec![10, 11, 12]);
        assert_eq!(r[0], Regla { cuando: Cuando::Hora(9, 0, 1), hacer: vec![Hacer::Perfil("Trabajo".into()), Hacer::Aviso("Buenos días".into())] });
        assert_eq!(r[1], Regla { cuando: Cuando::Abrir("code.exe".into()), hacer: vec![Hacer::Cafeina(Some(true), None)] });
        assert_eq!(r[2].cuando, Cuando::Bateria(20));
        assert_eq!(r[3], Regla { cuando: Cuando::Desenchufar, hacer: vec![Hacer::Volumen(30)] });
        assert_eq!(r[4].hacer, vec![Hacer::Presentacion(true)]);
        assert_eq!(r[5], Regla { cuando: Cuando::Wifi("Casa 5G".into()), hacer: vec![Hacer::PerfilWidgets("Foco".into())] });
        assert_eq!(r[6].hacer, vec![Hacer::Abrir("https://example.com".into()), Hacer::Temporizador(25)]);
        // The generated example has no active rules and no errors
        assert_eq!(leer(EXAMPLE), (vec![], vec![]));
        // Uncommented, all of them parse
        let uncommented: String = EXAMPLE.lines().filter(|l| l.contains("=>") && !l.contains("«")).map(|l| l.trim_start_matches("# ").to_string() + "\n").collect();
        let (r, m) = leer(&uncommented);
        assert_eq!((r.len(), m), (7, vec![]));
    }

    #[test]
    fn rules_fire_only_on_change() {
        let base = Estado { hora: (8, 59, 1), wifi: "Casa".into(), enchufado: Some(true), bateria: Some(50), escritorio: 1, pantallas: 1, ..Default::default() };
        let mut now = base.clone();
        now.hora = (9, 0, 1);
        assert!(salta(&Cuando::Hora(9, 0, 1), Some(&base), &now));
        assert!(!salta(&Cuando::Hora(9, 0, 2), Some(&base), &now));
        // Does not fire again within the same minute
        assert!(!salta(&Cuando::Hora(9, 0, 0), Some(&now), &now));
        // First tick: only startup
        assert!(salta(&Cuando::Arranque, None, &now) && !salta(&Cuando::Hora(9, 0, 0), None, &now));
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
