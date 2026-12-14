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
pub enum Trigger {
    /// Hour and minute; days: 0 all, 1 weekdays, 2 weekend
    Time(u8, u8, u8),
    Open(String),
    Close(String),
    Wifi(String),
    PlugIn,
    Unplug,
    /// On dropping below that percentage while unplugged
    Battery(u8),
    /// On switching to that virtual desktop (1-based)
    Desktop(u8),
    /// When that many monitors remain
    Pantallas(u8),
    Startup,
    /// At sunrise and sunset (Open-Meteo times for your location)
    Sunrise,
    Sunset,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Profile(String),
    WidgetProfile(String),
    Caffeine(Option<bool>, Option<u32>),
    Presenting(bool),
    Volume(u8),
    Notice(String),
    Open(String),
    Run(String),
    Timer(u32),
    Pomodoro,
    Arrange,
    /// Accent color: list name (Spanish or English), "#RRGGBB", "fondo" or "windows"
    Accent(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule { pub trigger: Trigger, pub actions: Vec<Action> }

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

pub fn parse_trigger(s: &str) -> Option<Trigger> {
    if let Some(r) = after_keyword(s, &["hora", "a las", "time", "at"]) {
        let mut p = r.split_whitespace();
        let (h, m) = p.next()?.split_once(':')?;
        let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
        if h > 23 || m > 59 { return None; }
        let rest = plain(&p.collect::<Vec<_>>().join(" "));
        let days = match rest.as_str() { "" | "todos los dias" | "every day" | "daily" => 0, "entre semana" | "weekdays" => 1, "fin de semana" | "weekend" | "weekends" => 2, _ => return None };
        return Some(Trigger::Time(h, m, days));
    }
    if let Some(r) = after_keyword(s, &["al abrir", "abrir", "open", "opening"]) { return (!r.is_empty()).then(|| Trigger::Open(plain(r))); }
    if let Some(r) = after_keyword(s, &["al cerrar", "cerrar", "close", "closing"]) { return (!r.is_empty()).then(|| Trigger::Close(plain(r))); }
    if let Some(r) = after_keyword(s, &["wifi", "wi-fi", "al conectar a"]) { return (!r.is_empty()).then(|| Trigger::Wifi(r.trim_matches('"').to_string())); }
    if after_keyword(s, &["al desenchufar", "desenchufar", "unplug", "unplugged"]).is_some_and(str::is_empty) { return Some(Trigger::Unplug); }
    if after_keyword(s, &["al enchufar", "enchufar", "plug", "plugged"]).is_some_and(str::is_empty) { return Some(Trigger::PlugIn); }
    if let Some(r) = after_keyword(s, &["bateria", "battery"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return (1..=99).contains(&n).then_some(Trigger::Battery(n)); }
    if let Some(r) = after_keyword(s, &["escritorio", "desktop"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Trigger::Desktop(n)); }
    if let Some(r) = after_keyword(s, &["pantallas", "displays", "screens"]) { let n: u8 = r.parse().ok()?; return (n >= 1).then_some(Trigger::Pantallas(n)); }
    if after_keyword(s, &["arranque", "al arrancar", "startup"]).is_some_and(str::is_empty) { return Some(Trigger::Startup); }
    if after_keyword(s, &["amanecer", "al amanecer", "sunrise"]).is_some_and(str::is_empty) { return Some(Trigger::Sunrise); }
    if after_keyword(s, &["anochecer", "al anochecer", "sunset"]).is_some_and(str::is_empty) { return Some(Trigger::Sunset); }
    None
}

pub fn parse_action(s: &str) -> Option<Action> {
    if let Some(r) = after_keyword(s, &["perfil de widgets", "widget profile", "widgets"]) { return (!r.is_empty()).then(|| Action::WidgetProfile(r.to_string())); }
    if let Some(r) = after_keyword(s, &["perfil", "profile"]) { return (!r.is_empty()).then(|| Action::Profile(r.to_string())); }
    if let Some(r) = after_keyword(s, &["cafeina", "caffeine"]) {
        if r.is_empty() { return Some(Action::Caffeine(None, None)); }
        if let Some(b) = yes_no(r) { return Some(Action::Caffeine(Some(b), None)); }
        let n: u32 = r.trim_end_matches("min").trim().parse().ok()?;
        return Some(Action::Caffeine(Some(true), Some(n.clamp(1, 24 * 60))));
    }
    if let Some(r) = after_keyword(s, &["presentacion", "modo presentacion", "presentation"]) { return Some(Action::Presenting(yes_no(r).unwrap_or(true))); }
    if let Some(r) = after_keyword(s, &["volumen", "volume"]) { let n: u8 = r.trim_end_matches('%').trim().parse().ok()?; return Some(Action::Volume(n.min(100))); }
    if let Some(r) = after_keyword(s, &["aviso", "avisar", "notify", "notice"]) { return (!r.is_empty()).then(|| Action::Notice(r.to_string())); }
    if let Some(r) = after_keyword(s, &["abrir", "open"]) { return (!r.is_empty()).then(|| Action::Open(r.trim_matches('"').to_string())); }
    if let Some(r) = after_keyword(s, &["ejecutar", "run"]) { return (!r.is_empty()).then(|| Action::Run(r.to_string())); }
    if let Some(r) = after_keyword(s, &["temporizador", "timer"]) { let n: u32 = r.trim_end_matches("min").trim().parse().ok()?; return (1..=24 * 60).contains(&n).then_some(Action::Timer(n)); }
    if after_keyword(s, &["pomodoro"]).is_some_and(str::is_empty) { return Some(Action::Pomodoro); }
    if after_keyword(s, &["ordenar widgets", "arrange widgets"]).is_some_and(str::is_empty) { return Some(Action::Arrange); }
    if let Some(r) = after_keyword(s, &["acento", "color de acento", "accent"]) { return (!r.is_empty()).then(|| Action::Accent(r.to_string())); }
    None
}

/// Rules from the text, plus 1-based numbers of the lines that could not be parsed.
pub fn parse(txt: &str) -> (Vec<Rule>, Vec<usize>) {
    let (mut rules, mut bad) = (Vec::new(), Vec::new());
    for (i, l) in txt.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { continue; }
        let ok = l.split_once("=>").and_then(|(c, h)| {
            let when = parse_trigger(c)?;
            let actions: Option<Vec<Action>> = h.split(';').map(str::trim).filter(|x| !x.is_empty()).map(parse_action).collect();
            let actions = actions.filter(|v| !v.is_empty())?;
            Some(Rule { trigger: when, actions: actions })
        });
        match ok { Some(r) => rules.push(r), None => bad.push(i + 1) }
    }
    (rules, bad)
}

/// State polled on each tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    /// (hour, minute, weekday 0 = Sunday)
    pub time: (u8, u8, u8),
    pub apps: HashSet<String>,
    pub wifi: String,
    pub plugged: Option<bool>,
    pub battery: Option<u8>,
    pub desktop: u8,
    pub pantallas: u8,
    /// Daytime? (None: no sun times yet)
    pub daytime: Option<bool>,
}

/// Daytime at that time, given sunrise and sunset ("08:12", "17:53")?
pub fn is_daytime(h: u8, m: u8, sun: Option<&(String, String)>) -> Option<bool> {
    let (rise, set) = sun?;
    let min = |s: &str| -> Option<u32> { let (a, b) = s.split_once(':')?; Some(a.parse::<u32>().ok()? * 60 + b.parse::<u32>().ok()?) };
    let (a, b, t) = (min(rise)?, min(set)?, h as u32 * 60 + m as u32);
    Some(t >= a && t < b)
}

/// Does the rule fire going from `prev` to `now`? (`prev` None: first tick, only startup)
pub fn fires(c: &Trigger, prev: Option<&Snapshot>, now: &Snapshot) -> bool {
    let Some(a) = prev else { return *c == Trigger::Startup };
    match c {
        Trigger::Time(h, m, days) => {
            let (hh, mm, wd) = now.time;
            let day_ok = match days { 1 => (1..=5).contains(&wd), 2 => wd == 0 || wd == 6, _ => true };
            (hh, mm) == (*h, *m) && (a.time.0, a.time.1) != (*h, *m) && day_ok
        }
        Trigger::Open(x) => now.apps.contains(x) && !a.apps.contains(x),
        Trigger::Close(x) => !now.apps.contains(x) && a.apps.contains(x),
        Trigger::Wifi(n) => now.wifi.eq_ignore_ascii_case(n) && !a.wifi.eq_ignore_ascii_case(n),
        Trigger::PlugIn => now.plugged == Some(true) && a.plugged == Some(false),
        Trigger::Unplug => now.plugged == Some(false) && a.plugged == Some(true),
        Trigger::Battery(n) => now.plugged == Some(false) && now.battery.is_some_and(|b| b < *n) && a.battery.is_some_and(|b| b >= *n),
        Trigger::Desktop(n) => now.desktop == *n && a.desktop != *n,
        Trigger::Pantallas(n) => now.pantallas == *n && a.pantallas != *n,
        Trigger::Startup => false,
        Trigger::Sunrise => now.daytime == Some(true) && a.daytime == Some(false),
        Trigger::Sunset => now.daytime == Some(false) && a.daytime == Some(true),
    }
}

// Runtime
static QUEUE: Mutex<VecDeque<Action>> = Mutex::new(VecDeque::new());
/// Text of the last automation notice (shown on the island).
pub static NOTICE: Mutex<String> = Mutex::new(String::new());

pub fn file() -> String { sys::config_dir() + "\\automatizaciones.txt" }

/// (rule count, unparsed lines) of the current file.
pub fn summary() -> (usize, Vec<usize>) {
    let (r, m) = parse(&std::fs::read_to_string(file()).unwrap_or_default());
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
pub fn open_file() {
    let p = file();
    if !std::path::Path::new(&p).exists() { let _ = std::fs::create_dir_all(sys::config_dir()); let _ = std::fs::write(&p, EXAMPLE); }
    sys::open(&p);
}

fn current_state() -> Snapshot {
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
    Snapshot {
        time: (t.wHour as u8, t.wMinute as u8, t.wDayOfWeek as u8),
        apps,
        wifi: crate::ccenter::wifi_ssid(),
        plugged: plugged, battery: battery,
        desktop: live::desktops().iter().position(|e| e.1).map(|i| i as u8 + 1).unwrap_or(1),
        pantallas: unsafe { GetSystemMetrics(SM_CMONITORS) }.clamp(1, 255) as u8,
        daytime: is_daytime(t.wHour as u8, t.wMinute as u8, crate::weather::FORECAST.lock().unwrap().as_ref().and_then(|f| f.sun.as_ref())),
    }
}

/// Starts watching on a separate thread. Not in demo mode.
pub fn start() {
    if sys::demo() { return; }
    std::thread::Builder::new().name("automatizaciones".into()).spawn(|| {
        let mut prev: Option<Snapshot> = None;
        let mut loaded: Option<(std::time::SystemTime, Vec<Rule>)> = None;
        loop {
            let mt = std::fs::metadata(file()).and_then(|m| m.modified()).ok();
            let rules = match (mt, &loaded) {
                (Some(t), Some((t0, r))) if t == *t0 => r.clone(),
                (Some(t), _) => { let r = parse(&std::fs::read_to_string(file()).unwrap_or_default()).0; loaded = Some((t, r.clone())); r }
                (None, _) => { loaded = None; Vec::new() }
            };
            if !rules.is_empty() {
                let now = current_state();
                let mut any = false;
                for r in &rules {
                    if fires(&r.trigger, prev.as_ref(), &now) { QUEUE.lock().unwrap().extend(r.actions.iter().cloned()); any = true; }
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
pub fn run_queue() {
    let v: Vec<Action> = QUEUE.lock().unwrap().drain(..).collect();
    for h in v { run_action(h); }
}

fn run_action(h: Action) {
    match h {
        Action::Profile(n) => {
            let i = n.parse::<usize>().ok().and_then(|i| i.checked_sub(1))
                .or_else(|| crate::profiles::NAMES.iter().position(|x| plain(x) == plain(&n) || plain(i18n::t(x)) == plain(&n)));
            if let Some(i) = i { crate::profiles::choose(i); }
        }
        Action::WidgetProfile(n) => { if let Some(i) = crate::desk::arrange::profiles::find(&n) { crate::desk::arrange::profiles::apply(i); } }
        Action::Caffeine(on, min) => { match on { None => live::caffeine_toggle(), Some(b) => live::caffeine_set(b, min) } }
        Action::Presenting(b) => { if crate::profiles::presenting() != b { crate::profiles::toggle_present(); } }
        Action::Volume(n) => crate::audioout::set_volume(n as f32 / 100.0),
        Action::Notice(t) => { *NOTICE.lock().unwrap() = t; live::show(live::Hud::Auto, 5000); }
        Action::Open(p) => sys::open(&p),
        Action::Run(c) => {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("cmd").raw_arg(format!("/c {c}")).creation_flags(0x0800_0000).spawn();
        }
        Action::Timer(m) => live::timer_start(m * 60),
        Action::Pomodoro => live::pomodoro_start(),
        Action::Arrange => crate::desk::arrange::now_direct(),
        Action::Accent(n) => {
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
        assert_eq!(is_daytime(8, 11, Some(&sun)), Some(false));
        assert_eq!(is_daytime(8, 12, Some(&sun)), Some(true));
        assert_eq!(is_daytime(17, 53, Some(&sun)), Some(false));
        assert_eq!(is_daytime(12, 0, None), None);
        let (r, bad) = parse("anochecer => acento Naranja\nsunrise => accent #3B82F5\n");
        assert!(bad.is_empty());
        assert_eq!(r[0], Rule { trigger: Trigger::Sunset, actions: vec![Action::Accent("Naranja".into())] });
        assert_eq!(r[1].trigger, Trigger::Sunrise);
        let mut a = Snapshot { daytime: Some(true), ..Default::default() };
        let b = Snapshot { daytime: Some(false), ..Default::default() };
        assert!(fires(&Trigger::Sunset, Some(&a), &b) && !fires(&Trigger::Sunrise, Some(&a), &b));
        // No previous sun times: does not fire (cannot tell if it changed)
        a.daytime = None;
        assert!(!fires(&Trigger::Sunset, Some(&a), &b));
    }

    #[test]
    fn rules_parse_in_both_languages() {
        let (r, bad) = parse("# nada\n\nhora 09:00 entre semana => perfil Trabajo; aviso Buenos días\nopen Code.exe => caffeine on\n\
            batería 20% => avisar Enchufa\nunplug => volume 30\nescritorio 2 => presentación sí\nwifi \"Casa 5G\" => perfil de widgets Foco\n\
            arranque => abrir https://example.com; temporizador 25 min\nesto no => perfil 1\nhora 25:00 => pomodoro\ncerrar x.exe => nada\n");
        assert_eq!(bad, vec![10, 11, 12]);
        assert_eq!(r[0], Rule { trigger: Trigger::Time(9, 0, 1), actions: vec![Action::Profile("Trabajo".into()), Action::Notice("Buenos días".into())] });
        assert_eq!(r[1], Rule { trigger: Trigger::Open("code.exe".into()), actions: vec![Action::Caffeine(Some(true), None)] });
        assert_eq!(r[2].trigger, Trigger::Battery(20));
        assert_eq!(r[3], Rule { trigger: Trigger::Unplug, actions: vec![Action::Volume(30)] });
        assert_eq!(r[4].actions, vec![Action::Presenting(true)]);
        assert_eq!(r[5], Rule { trigger: Trigger::Wifi("Casa 5G".into()), actions: vec![Action::WidgetProfile("Foco".into())] });
        assert_eq!(r[6].actions, vec![Action::Open("https://example.com".into()), Action::Timer(25)]);
        // The generated example has no active rules and no errors
        assert_eq!(parse(EXAMPLE), (vec![], vec![]));
        // Uncommented, all of them parse
        let uncommented: String = EXAMPLE.lines().filter(|l| l.contains("=>") && !l.contains("«")).map(|l| l.trim_start_matches("# ").to_string() + "\n").collect();
        let (r, m) = parse(&uncommented);
        assert_eq!((r.len(), m), (7, vec![]));
    }

    #[test]
    fn rules_fire_only_on_change() {
        let base = Snapshot { time: (8, 59, 1), wifi: "Casa".into(), plugged: Some(true), battery: Some(50), desktop: 1, pantallas: 1, ..Default::default() };
        let mut now = base.clone();
        now.time = (9, 0, 1);
        assert!(fires(&Trigger::Time(9, 0, 1), Some(&base), &now));
        assert!(!fires(&Trigger::Time(9, 0, 2), Some(&base), &now));
        // Does not fire again within the same minute
        assert!(!fires(&Trigger::Time(9, 0, 0), Some(&now), &now));
        // First tick: only startup
        assert!(fires(&Trigger::Startup, None, &now) && !fires(&Trigger::Time(9, 0, 0), None, &now));
        let mut b = base.clone();
        b.apps.insert("code.exe".into());
        assert!(fires(&Trigger::Open("code.exe".into()), Some(&base), &b));
        assert!(fires(&Trigger::Close("code.exe".into()), Some(&b), &base));
        let mut d = base.clone();
        d.plugged = Some(false);
        assert!(fires(&Trigger::Unplug, Some(&base), &d) && !fires(&Trigger::PlugIn, Some(&base), &d));
        let mut e = d.clone();
        e.battery = Some(19);
        assert!(fires(&Trigger::Battery(20), Some(&d), &e));
        assert!(!fires(&Trigger::Battery(20), Some(&e), &e));
        let mut w = base.clone();
        w.wifi = "oficina".into();
        assert!(fires(&Trigger::Wifi("Oficina".into()), Some(&base), &w));
    }
}
