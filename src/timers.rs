//! Named timers, a lap stopwatch and fixed-time alarms.
//! Alarms live in `alarms.txt` as `HH:MM|days|name` (days: 0 once, 1 daily, 2 weekdays, 3 weekend).

use crate::{i18n, live, sys};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Text of the last island notice (`Hud::Clock`).
pub static NOTICE: Mutex<String> = Mutex::new(String::new());

fn notify(txt: String, stopwatch: bool, beep: bool) {
    *NOTICE.lock().unwrap() = txt;
    live::show(live::Hud::Clock(stopwatch as u8), if beep { 8000 } else { 2600 });
    if beep { unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK); } }
}

// ---- Named timers
/// Name of the island timer (empty = unnamed). `live::timer_start` clears it.
pub static NAME: Mutex<String> = Mutex::new(String::new());
/// Timers waiting in the background: (name, end, total seconds).
static QUEUED: Mutex<Vec<(String, Instant, u32)>> = Mutex::new(Vec::new());

/// Starts a named timer on the island if free, otherwise in the background.
pub fn start_timer(name: &str, secs: u32) {
    if live::timer_left().is_none() {
        live::timer_start(secs);
        *NAME.lock().unwrap() = name.to_string();
    } else {
        QUEUED.lock().unwrap().push((name.to_string(), Instant::now() + Duration::from_secs(secs as u64), secs));
        crate::scheduler::poke("temporizadores");
        let n = if name.is_empty() { i18n::t("Temporizador").to_string() } else { name.to_string() };
        notify(i18n::tf("{} de {}: en espera", &[&n, &live::mmss(secs)]), false, false);
    }
}

pub fn queued() -> usize { QUEUED.lock().unwrap().len() }

/// Island timer label: its name (or "Timer"), plus "+N" if more are waiting.
pub fn label() -> String {
    let n = NAME.lock().unwrap().clone();
    let base = if n.is_empty() { i18n::t("Temporizador").to_string() } else { n };
    match queued() { 0 => base, k => format!("{base} +{k}") }
}

/// "temporizador 10 pasta", "timer 90s eggs" → (seconds, name). Unnamed → None
/// (`search_extra::timer_secs` handles that).
pub fn named(q: &str) -> Option<(u32, String)> {
    let w: Vec<&str> = q.split_whitespace().collect();
    (1..w.len()).rev().find_map(|k| crate::search_extra::timer_secs(&w[..k].join(" ")).map(|s| (s, w[k..].join(" "))))
}

// ---- Stopwatch
struct Stopwatch { start: Instant, laps: Vec<Instant> }
static STOPWATCH: Mutex<Option<Stopwatch>> = Mutex::new(None);

/// (elapsed seconds, laps marked).
pub fn stopwatch() -> Option<(u32, usize)> {
    STOPWATCH.lock().unwrap().as_ref().map(|c| (c.start.elapsed().as_secs() as u32, c.laps.len()))
}

pub fn stopwatch_start() {
    *STOPWATCH.lock().unwrap() = Some(Stopwatch { start: Instant::now(), laps: Vec::new() });
    crate::repaint_bar();
}

/// Marks a lap and shows its time and the total.
pub fn stopwatch_lap() {
    let txt = {
        let mut g = STOPWATCH.lock().unwrap();
        let Some(c) = g.as_mut() else { return };
        let now = Instant::now();
        let since = c.laps.last().copied().unwrap_or(c.start);
        c.laps.push(now);
        i18n::tf("Vuelta {}: {} · total {}", &[&c.laps.len(), &live::mmss((now - since).as_secs() as u32), &live::mmss((now - c.start).as_secs() as u32)])
    };
    notify(txt, true, false);
}

/// Stops it and shows the total.
pub fn stopwatch_stop() {
    let Some(c) = STOPWATCH.lock().unwrap().take() else { return };
    let total = live::mmss(c.start.elapsed().as_secs() as u32);
    let txt = if c.laps.is_empty() { i18n::tf("Cronómetro: {}", &[&total]) } else { i18n::tf("Cronómetro: {} en {} vueltas", &[&total, &(c.laps.len() + 1)]) };
    notify(txt, true, false);
}

// ---- Alarms
#[derive(Clone, Debug, PartialEq)]
pub struct Alarm { pub h: u8, pub m: u8, pub days: u8, pub name: String }

impl Alarm {
    pub(crate) fn line(&self) -> String { format!("{:02}:{:02}|{}|{}", self.h, self.m, self.days, self.name) }
    pub(crate) fn from_line(l: &str) -> Option<Alarm> {
        let mut p = l.splitn(3, '|');
        let (h, m) = parse_time(p.next()?)?;
        let days = p.next()?.trim().parse().ok().filter(|d: &u8| *d <= 3)?;
        Some(Alarm { h, m, days, name: p.next().unwrap_or("").trim().to_string() })
    }
    /// "07:30 · every day · Wake up"
    pub fn text(&self) -> String {
        let d = match self.days { 1 => i18n::t("cada día"), 2 => i18n::t("entre semana"), 3 => i18n::t("fin de semana"), _ => i18n::t("una vez") };
        let mut s = format!("{:02}:{:02} · {d}", self.h, self.m);
        if !self.name.is_empty() { s += " · "; s += &self.name; }
        s
    }
    /// Does it ring on this weekday? (0 = Sunday)
    fn rings_on(&self, weekday: u16) -> bool {
        match self.days { 2 => (1..=5).contains(&weekday), 3 => weekday == 0 || weekday == 6, _ => true }
    }
}

/// "7:30", "07:30", "7.30", "19h" → (hour, minute).
fn parse_time(s: &str) -> Option<(u8, u8)> {
    let s = s.trim().trim_end_matches('h');
    let (h, m) = s.split_once([':', '.']).unwrap_or((s, "0"));
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some((h, m))
}

/// "alarma 7:30", "alarma 7:30 cada día Levantarse", "alarm 6:45 weekdays gym".
pub fn parse_alarm(q: &str) -> Option<Alarm> {
    let q = q.trim();
    let l = q.to_lowercase();
    let rest = ["alarma ", "alarm ", "despertador "].iter().find_map(|k| l.strip_prefix(k).map(|_| &q[k.len()..]))?.trim();
    let (t, mut rest) = rest.split_once(' ').unwrap_or((rest, ""));
    let (h, m) = parse_time(t)?;
    // Without a separator only "19h" counts; a bare number is a timer ("alarma 10" = 10 min)
    if !t.contains([':', '.']) && !t.ends_with('h') { return None; }
    let mut days = 0;
    let rl = rest.to_lowercase();
    for (k, d) in [("cada día", 1), ("cada dia", 1), ("todos los días", 1), ("todos los dias", 1), ("every day", 1), ("daily", 1), ("entre semana", 2), ("laborables", 2), ("weekdays", 2), ("fin de semana", 3), ("weekend", 3), ("weekends", 3)] {
        if rl.starts_with(k) { days = d; rest = rest[k.len()..].trim(); break; }
    }
    Some(Alarm { h, m, days: days, name: rest.trim().to_string() })
}

fn alarms_file() -> String { sys::config_dir() + "\\alarmas.txt" }

pub fn alarms() -> Vec<Alarm> {
    sys::read_text(alarms_file()).unwrap_or_default().lines().filter_map(Alarm::from_line).collect()
}

/// Read-modify-write of the alarms (the ticker thread and the UI both write). An unreadable file is left alone.
fn edit_alarms(f: impl FnOnce(&mut Vec<Alarm>) -> bool) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v: Vec<Alarm> = match sys::read_text(alarms_file()) {
        Ok(t) => t.lines().filter_map(Alarm::from_line).collect(),
        Err(e) => { sys::log_error("alarmas.txt no se pudo leer (no se escribe)", &e); return; }
    };
    if f(&mut v) { save(&v); }
}

fn save(v: &[Alarm]) {
    let txt: String = v.iter().map(|a| a.line() + "\n").collect();
    if v.is_empty() { let _ = std::fs::remove_file(alarms_file()); } else if let Err(e) = sys::write_atomic(alarms_file(), txt.as_bytes()) { sys::log_error("alarmas.txt no se pudo escribir", &e); }
}

pub fn add_alarm(a: Alarm) {
    let txt = a.text();
    edit_alarms(|v| {
        v.retain(|x| !(x.h == a.h && x.m == a.m));
        v.push(a);
        v.sort_by_key(|x| (x.h, x.m));
        true
    });
    notify(i18n::tf("Alarma: {}", &[&txt]), false, false);
}

pub fn remove_alarm(i: usize) {
    edit_alarms(|v| { if i < v.len() { v.remove(i); true } else { false } });
}

// ---- Ticker
/// Wait until the next tick: 1 s while timers wait in the background, otherwise just past the next minute.
fn next_tick(queued: bool, sec: u16, ms: u16) -> Duration {
    if queued { return Duration::from_secs(1); }
    Duration::from_millis(((60 - sec.min(59) as u64) * 1000).saturating_sub(ms as u64) + 50)
}

static LAST_MIN: Mutex<(u8, u8)> = Mutex::new((99, 99));

/// Scheduler job: background timers and alarms. `start_timer` pokes it when it queues one.
pub fn start() { crate::scheduler::add("temporizadores", Duration::from_secs(1), tick); }

fn tick() -> Duration {
    let now = Instant::now();
    let finished: Vec<String> = {
        let mut q = QUEUED.lock().unwrap();
        let (done, pending): (Vec<_>, Vec<_>) = q.drain(..).partition(|x| x.1 <= now);
        *q = pending;
        done.into_iter().map(|x| x.0).collect()
    };
    for n in finished {
        let n = if n.is_empty() { i18n::t("Temporizador").to_string() } else { n };
        notify(i18n::tf("{}: se acabó el tiempo", &[&n]), false, true);
    }
    // Island free (and the previous notice seen): promote the one ending soonest
    let free = live::timer_left().is_none() && (*live::LAST_DONE.lock().unwrap()).is_none_or(|d| d.1.elapsed().as_secs() >= 8);
    if free {
        let next = {
            let mut q = QUEUED.lock().unwrap();
            let i = q.iter().enumerate().min_by_key(|(_, x)| x.1).map(|(i, _)| i);
            i.map(|i| q.remove(i))
        };
        if let Some((n, end, _)) = next {
            let left = end.saturating_duration_since(now).as_secs().max(1) as u32;
            live::timer_start(left);
            *NAME.lock().unwrap() = n;
        }
    }
    // Alarms: once per minute, on the minute change
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let wait = next_tick(!QUEUED.lock().unwrap().is_empty(), t.wSecond, t.wMilliseconds);
    let min = (t.wHour as u8, t.wMinute as u8);
    {
        let mut last = LAST_MIN.lock().unwrap();
        if min == *last { return wait; }
        *last = min;
    }
    let v = alarms();
    let ringing: Vec<usize> = v.iter().enumerate().filter(|(_, a)| (a.h, a.m) == min && a.rings_on(t.wDayOfWeek)).map(|(i, _)| i).collect();
    for &i in &ringing {
        let a = &v[i];
        let n = if a.name.is_empty() { i18n::t("Alarma").to_string() } else { a.name.clone() };
        notify(format!("{n} · {:02}:{:02}", a.h, a.m), false, true);
    }
    if ringing.iter().any(|&i| v[i].days == 0) {
        let once: Vec<Alarm> = ringing.iter().map(|&i| v[i].clone()).filter(|a| a.days == 0).collect();
        edit_alarms(|cur| { let n = cur.len(); cur.retain(|a| !once.contains(a)); cur.len() != n });
    }
    wait
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_every_second_only_with_queued_timers() {
        assert_eq!(next_tick(true, 30, 0), Duration::from_secs(1));
        assert_eq!(next_tick(false, 0, 0), Duration::from_millis(60_050));
        assert_eq!(next_tick(false, 59, 900), Duration::from_millis(150));
        assert_eq!(next_tick(false, 60, 999), Duration::from_millis(51));
    }

    #[test]
    fn named_timer() {
        assert_eq!(named("temporizador 10 pasta"), Some((600, "pasta".into())));
        assert_eq!(named("5 min té verde"), Some((300, "té verde".into())));
        assert_eq!(named("timer 1h 30m horno"), Some((5400, "horno".into())));
        assert_eq!(named("temporizador 10"), None);
        assert_eq!(named("hola que tal"), None);
    }

    #[test]
    fn alarms_from_search() {
        assert_eq!(parse_alarm("alarma 7:30"), Some(Alarm { h: 7, m: 30, days: 0, name: String::new() }));
        assert_eq!(parse_alarm("Alarma 07:30 cada día Levantarse"), Some(Alarm { h: 7, m: 30, days: 1, name: "Levantarse".into() }));
        assert_eq!(parse_alarm("alarm 6.45 weekdays gym"), Some(Alarm { h: 6, m: 45, days: 2, name: "gym".into() }));
        assert_eq!(parse_alarm("alarma 19h fin de semana"), Some(Alarm { h: 19, m: 0, days: 3, name: String::new() }));
        // A bare number is still a minutes timer
        assert_eq!(parse_alarm("alarma 10"), None);
        assert_eq!(parse_alarm("alarma 25:00"), None);
    }

    #[test]
    fn line_round_trip() {
        let a = Alarm { h: 9, m: 5, days: 2, name: "Reunión | diaria".into() };
        assert_eq!(Alarm::from_line(&a.line()), Some(a.clone()));
        assert!(a.rings_on(1) && !a.rings_on(0));
        assert!(Alarm { days: 3, ..a.clone() }.rings_on(6));
    }
}

// ---- Pomodoro stats
/// Each finished focus block is one dated line (`2026-12-13`) in `pomodoro.txt`.
fn pomo_file() -> String { sys::config_dir() + "\\pomodoro.txt" }

/// Days since 1970-01-01 of a civil date.
pub fn days(y: i32, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y } as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

fn today() -> (i32, u32, u32, usize) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as i32, t.wMonth as u32, t.wDay as u32, t.wDayOfWeek as usize)
}

/// Logs a block finished today.
pub fn pomo_log() {
    use std::io::Write;
    let (y, m, d, _) = today();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(pomo_file()) { let _ = writeln!(f, "{y:04}-{m:02}-{d:02}"); }
}

fn dates(text: &str) -> Vec<i64> {
    text.lines().filter_map(|l| {
        let mut p = l.trim().split('-');
        Some(days(p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?))
    }).collect()
}

/// Blocks per day (Mon..Sun) of the week containing `today`; `weekday` is 0 = Sunday.
pub fn week(text: &str, today: i64, weekday: usize) -> [u32; 7] {
    let monday = today - ((weekday + 6) % 7) as i64;
    let mut s = [0u32; 7];
    for f in dates(text) { if (monday..monday + 7).contains(&f) { s[(f - monday) as usize] += 1; } }
    s
}

/// CSV with one row per day: date, blocks, focus minutes.
pub fn csv(text: &str) -> String {
    let mut per_day: std::collections::BTreeMap<String, u32> = Default::default();
    for l in text.lines().map(str::trim).filter(|l| l.len() == 10) { *per_day.entry(l.to_string()).or_default() += 1; }
    let mut s = String::from("date,blocks,minutes\n");
    for (d, n) in per_day { s += &format!("{d},{n},{}\n", n * crate::live::POMO_FOCUS); }
    s
}

/// For search: (title, weekday counts, CSV to copy).
pub fn pomo_summary() -> (String, String, String) {
    let text = if sys::demo() { "2026-12-07\n2026-12-07\n2026-12-08\n2026-12-08\n2026-12-08\n2026-12-10\n2026-12-11\n2026-12-11\n".to_string() } else { std::fs::read_to_string(pomo_file()).unwrap_or_default() };
    let (y, m, d, w) = today();
    let s = week(&text, days(y, m, d), w);
    let n: u32 = s.iter().sum();
    let title = crate::i18n::tf("Esta semana: {} bloques · {}", &[&n, &crate::live::hm(n * crate::live::POMO_FOCUS)]);
    let days_txt = (0..7).map(|i| format!("{} {}", crate::i18n::weekday_short((i + 1) % 7), s[i])).collect::<Vec<_>>().join(" · ");
    (title, days_txt, csv(&text))
}

#[cfg(test)]
mod pomo_tests {
    use super::*;

    #[test]
    fn week_and_csv() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2026, 12, 13) - days(2026, 12, 7), 6);
        let t = "2026-12-07\n2026-12-07\n2026-12-13\n2026-12-06\n2026-12-14\n";
        // Sunday 13th: the week runs Mon 7th to Sun 13th
        assert_eq!(week(t, days(2026, 12, 13), 0), [2, 0, 0, 0, 0, 0, 1]);
        // Monday 14th: new week
        assert_eq!(week(t, days(2026, 12, 14), 1), [1, 0, 0, 0, 0, 0, 0]);
        assert!(csv(t).contains("2026-12-07,2,50\n"));
    }
}
