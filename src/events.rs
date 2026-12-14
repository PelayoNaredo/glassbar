//! Next calendar event from a private iCal link (`calendario_ics`), refreshed every 10 min.
//! Times are "local clock" seconds (civil days × 86 400 + time of day).

use std::sync::Mutex;
use std::time::Duration;
use crate::{i18n, sys};

/// A placed event: start and end (local seconds), title, all-day flag and join link.
#[derive(Clone, Debug, PartialEq)]
pub struct Event { pub start: i64, pub end: i64, pub title: String, pub all_day: bool, pub join_link: Option<String> }

// ---- Dates (pure)
/// Days since 1970-01-01 for a civil date (Howard Hinnant's algorithm).
pub fn days_since_epoch(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Weekday (0 = Monday); 1970-01-01 was a Thursday.
fn weekday(z: i64) -> u32 { ((z + 3).rem_euclid(7)) as u32 }

/// "20261212", "20261212T093000" or "...Z" → (local seconds, date only).
/// `offset`: seconds to add to UTC to get local time.
pub fn parse_date(v: &str, offset: i64) -> Option<(i64, bool)> {
    let v = v.trim();
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 6)? as u32, n(6, 8)? as u32);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    let base = days_since_epoch(y, m, d) * 86_400;
    if v.len() == 8 { return Some((base, true)); }
    if v.as_bytes().get(8) != Some(&b'T') { return None; }
    let s = n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15).unwrap_or(0);
    let utc = v.ends_with('Z');
    Some((base + s + if utc { offset } else { 0 }, false))
}

/// "PT1H30M", "P1D", "-PT15M" → seconds.
fn parse_duration(v: &str) -> Option<i64> {
    let (neg, v) = match v.strip_prefix('-') { Some(r) => (true, r), None => (false, v.strip_prefix('+').unwrap_or(v)) };
    let v = v.strip_prefix('P')?;
    let (mut total, mut num) = (0i64, String::new());
    for c in v.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let k: i64 = num.parse().ok()?;
                num.clear();
                total += k * match c { 'W' => 604_800, 'D' => 86_400, 'H' => 3600, 'M' => 60, _ => 1 };
            }
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

// ---- Join links (pure)
/// First meeting link (Teams, Meet, Zoom, Webex) in the text.
pub fn meeting_link(text: &str) -> Option<String> {
    // (domain, subdomains allowed?, path prefix). The host must match EXACTLY, so
    // "https://bad.com/?meet.google.com/" or "https://meet.google.com@bad.com/" don't count.
    const SITES: [(&str, bool, &str); 5] = [
        ("teams.microsoft.com", false, "/l/meetup-join"), ("teams.live.com", false, "/meet"),
        ("meet.google.com", false, "/"), ("zoom.us", true, "/"), ("webex.com", true, "/"),
    ];
    let t = text.replace("\\n", " ").replace("\\,", ",").replace("\\;", ";");
    let mut from = 0;
    while let Some(i) = t[from..].find("https://") {
        let start = from + i;
        let end = t[start..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | ')' | ']')).map(|k| start + k).unwrap_or(t.len());
        let url = t[start..end].trim_end_matches(['.', ',', ';']);
        let rest = &url["https://".len()..];
        let cut = rest.find(['/', '?', '#', '\\']).unwrap_or(rest.len());
        let (authority, path) = rest.split_at(cut);
        let host = authority.to_ascii_lowercase();
        let clean = !host.is_empty() && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
        let ok = clean && SITES.iter().any(|(d, sub, p)| {
            (host == *d || (*sub && host.ends_with(&format!(".{d}")))) && path.starts_with(p)
        });
        if ok { return Some(url.to_string()); }
        from = end.max(start + 1);
    }
    None
}

// ---- iCal (pure)
/// "NAME;PARAM=…:value" → (name, params, value).
fn split_line(l: &str) -> Option<(String, &str, &str)> {
    let colon = l.find(':')?;
    let (head, val) = (&l[..colon], &l[colon + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some((name.to_ascii_uppercase(), params, val))
}

fn unescape(s: &str) -> String { s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim().to_string() }

#[derive(Default, Clone)]
struct RawEvent {
    uid: String, start: Option<(i64, bool)>, end: Option<i64>, dur: Option<i64>, title: String,
    text: String, rrule: Option<String>, exdate: Vec<i64>, recurrence_id: Option<i64>, cancelled: bool,
}

/// Occurrences of a recurring event whose start falls between `from` and `to`.
fn expand(start: i64, rule: &str, exdate: &[i64], from: i64, to: i64, offset: i64) -> Vec<i64> {
    let mut freq = "";
    let (mut interval, mut count, mut until, mut byday) = (1i64, None::<u32>, None::<i64>, Vec::<u32>::new());
    for p in rule.split(';') {
        let Some((k, v)) = p.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => freq = match v.to_ascii_uppercase().as_str() { "DAILY" => "d", "WEEKLY" => "w", "MONTHLY" => "m", "YEARLY" => "y", _ => "" },
            "INTERVAL" => interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => count = v.parse().ok(),
            "UNTIL" => until = parse_date(v, offset).map(|(t, date_only)| if date_only { t + 86_399 } else { t }),
            "BYDAY" => byday = v.split(',').filter_map(|d| {
                let d = d.trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit()).to_ascii_uppercase();
                ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| *x == d).map(|i| i as u32)
            }).collect(),
            _ => {}
        }
    }
    if freq.is_empty() { return vec![start]; }
    let (d0, time) = (start.div_euclid(86_400), start.rem_euclid(86_400));
    let (y0, m0, dd0) = civil(d0);
    let mut out = Vec::new();
    let mut n = 0u32;
    let last = until.unwrap_or(i64::MAX).min(to);
    // Candidates in order; those before `from` are counted too so COUNT holds
    let mut push = |t: i64, out: &mut Vec<i64>| -> bool {
        if t > last || count.is_some_and(|c| n >= c) { return false; }
        n += 1;
        if t >= from && !exdate.contains(&t) { out.push(t); }
        true
    };
    match freq {
        "d" => { let mut k = 0; while push(start + k * interval * 86_400, &mut out) { k += 1; } }
        "w" => {
            let weekdays = if byday.is_empty() { vec![weekday(d0)] } else { let mut v = byday.clone(); v.sort(); v };
            let monday0 = d0 - weekday(d0) as i64;
            let mut week = 0;
            'f: loop {
                for &wd in &weekdays {
                    let d = monday0 + week * 7 * interval + wd as i64;
                    if d < d0 { continue; }
                    if !push(d * 86_400 + time, &mut out) { break 'f; }
                }
                week += 1;
                if week > 5000 { break; }
            }
        }
        "m" | "y" => {
            let mut k = 0i64;
            loop {
                let (y, m) = if freq == "m" { let t = (m0 as i64 - 1) + k * interval; (y0 + t.div_euclid(12), (t.rem_euclid(12) + 1) as u32) } else { (y0 + k * interval, m0) };
                // A 31st in a month without one is skipped, as calendars do
                if civil(days_since_epoch(y, m, dd0)).2 == dd0 && !push(days_since_epoch(y, m, dd0) * 86_400 + time, &mut out) { break; }
                k += 1;
                if k > 2400 || days_since_epoch(y, m, 1) * 86_400 > last { break; }
            }
        }
        _ => {}
    }
    out
}

/// Events in an .ics that start or are still running between `from` and `to`, sorted by start.
pub fn parse_ics(txt: &str, from: i64, to: i64, offset: i64) -> Vec<Event> {
    // Folded lines: a leading space or tab continues the previous line
    let mut lines: Vec<String> = Vec::new();
    for l in txt.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() { lines.last_mut().unwrap().push_str(&l[1..]); } else { lines.push(l.to_string()); }
    }
    let mut raws: Vec<RawEvent> = Vec::new();
    let mut cur: Option<RawEvent> = None;
    let mut depth = 0;
    for l in &lines {
        let Some((name, params, val)) = split_line(l) else { continue };
        match (name.as_str(), val.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => { cur = Some(RawEvent::default()); depth = 0; continue; }
            ("BEGIN", _) if cur.is_some() => { depth += 1; continue; }
            ("END", "VEVENT") => { if let Some(c) = cur.take() { raws.push(c); } continue; }
            ("END", _) if cur.is_some() => { depth -= 1; continue; }
            _ => {}
        }
        // Nothing inside a VALARM is read
        let Some(c) = cur.as_mut() else { continue };
        if depth > 0 { continue; }
        let _ = params;
        match name.as_str() {
            "UID" => c.uid = val.trim().to_string(),
            "DTSTART" => c.start = parse_date(val, offset),
            "DTEND" => c.end = parse_date(val, offset).map(|x| x.0),
            "DURATION" => c.dur = parse_duration(val.trim()),
            "SUMMARY" => c.title = unescape(val),
            "LOCATION" | "DESCRIPTION" | "URL" | "X-GOOGLE-CONFERENCE" => { c.text.push(' '); c.text.push_str(val); }
            "RRULE" => c.rrule = Some(val.trim().to_string()),
            "EXDATE" => c.exdate.extend(val.split(',').filter_map(|v| parse_date(v, offset).map(|x| x.0))),
            "RECURRENCE-ID" => c.recurrence_id = parse_date(val, offset).map(|x| x.0),
            "STATUS" => c.cancelled = val.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    // Moved or cancelled occurrences: (uid, original start) the series must not repeat
    let moved: Vec<(String, i64)> = raws.iter().filter_map(|c| c.recurrence_id.map(|r| (c.uid.clone(), r))).collect();
    let mut out = Vec::new();
    for c in &raws {
        let Some((start, all_day)) = c.start else { continue };
        if c.cancelled { continue; }
        let len = c.end.map(|f| f - start).or(c.dur).unwrap_or(if all_day { 86_400 } else { 3600 }).max(0);
        let join = meeting_link(&c.text);
        let title = if c.title.is_empty() { i18n::t("(Sin título)").to_string() } else { c.title.clone() };
        let starts = match (&c.rrule, c.recurrence_id) {
            (Some(r), None) => {
                let mut ex = c.exdate.clone();
                ex.extend(moved.iter().filter(|m| m.0 == c.uid).map(|m| m.1));
                expand(start, r, &ex, from - len, to, offset)
            }
            _ => vec![start],
        };
        for t in starts {
            if t + len > from && t < to { out.push(Event { start: t, end: t + len, title: title.clone(), all_day: all_day, join_link: join.clone() }); }
        }
    }
    out.sort_by_key(|e| e.start);
    out
}

// ---- State and download
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// Last fetch error (empty if fine) and how many events it brought.
static STATUS: Mutex<(String, usize)> = Mutex::new((String::new(), 0));
/// Alerts already shown: (event start, 0 = 5 min before, 1 = at start).
static NOTIFIED: Mutex<Vec<(i64, u8)>> = Mutex::new(Vec::new());
/// Event of the last alert (for the click).
pub static NOTICE: Mutex<Option<Event>> = Mutex::new(None);

/// (seconds to add to UTC for local time, local time now in local seconds).
pub fn local_now() -> (i64, i64) {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let local = days_since_epoch(st.wYear as i64, st.wMonth as u32, st.wDay as u32) * 86_400 + st.wHour as i64 * 3600 + st.wMinute as i64 * 60 + st.wSecond as i64;
    let utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // Rounded to a quarter hour, as real offsets are
    let offset = ((local - utc) as f64 / 900.0).round() as i64 * 900;
    (offset, local)
}

/// Configured link (webcal:// counts as https://).
pub fn link() -> Option<String> {
    let v = sys::config_value("calendario_ics")?;
    let v = v.trim();
    let v = v.strip_prefix("webcal://").map(|r| format!("https://{r}")).unwrap_or_else(|| v.to_string());
    v.starts_with("https://").then_some(v)
}

pub fn looks_like_link(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("https://") || s.starts_with("webcal://")) && !s.contains(char::is_whitespace) && s.len() < 2000
}

/// Settings "Paste link": uses the clipboard if it looks like one.
pub fn paste() {
    match crate::search::read_clipboard().filter(|s| looks_like_link(s)) {
        Some(u) => set_link(Some(&u)),
        None => *STATUS.lock().unwrap() = (i18n::t("Copia antes el enlace iCal de tu calendario").into(), 0),
    }
}

pub fn set_link(v: Option<&str>) {
    sys::set_config_value("calendario_ics", v.map(str::trim).unwrap_or(""));
    EVENTS.lock().unwrap().clear();
    *STATUS.lock().unwrap() = (String::new(), 0);
    REQUEST.store(true, std::sync::atomic::Ordering::Relaxed);
    crate::scheduler::poke("calendario");
}

static REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Status text for Settings.
pub fn status() -> String {
    if link().is_none() { return i18n::t("Pega el enlace iCal privado de Google Calendar u Outlook").into(); }
    let e = STATUS.lock().unwrap().clone();
    if !e.0.is_empty() { return e.0; }
    if REQUEST.load(std::sync::atomic::Ordering::Relaxed) { return i18n::t("Leyendo el calendario…").into(); }
    i18n::tf("{} eventos en los próximos días", &[&e.1])
}

/// `MACBAR_ICS_PRUEBA=<file.ics>` (only with `MACBAR_DEMO=1`): events from a local file for testing.
fn test_events() -> Option<Vec<Event>> {
    let p = std::env::var("MACBAR_ICS_PRUEBA").ok().filter(|_| sys::demo())?;
    let txt = std::fs::read_to_string(p).ok()?;
    let (offset, now) = local_now();
    Some(parse_ics(&txt, now - 86_400, now + 3 * 86_400, offset))
}

/// Upcoming timed (not all-day) events that haven't ended yet.
pub fn upcoming() -> Vec<Event> {
    let (_, now) = local_now();
    if let Some(v) = test_events() { return v.into_iter().filter(|e| !e.all_day && e.end > now).collect(); }
    EVENTS.lock().unwrap().iter().filter(|e| !e.all_day && e.end > now).cloned().collect()
}

/// "in 25 min", "now", "in 2 h 10 min", "tomorrow 9:30".
pub fn when_text(e: &Event, now: i64) -> String {
    let left = e.start - now;
    if left <= 0 { return i18n::t("en curso").into(); }
    let min = (left + 59) / 60;
    if e.start.div_euclid(86_400) != now.div_euclid(86_400) {
        let h = e.start.rem_euclid(86_400);
        let time = format!("{}:{:02}", h / 3600, h % 3600 / 60);
        return if e.start.div_euclid(86_400) == now.div_euclid(86_400) + 1 { i18n::tf("mañana {}", &[&time]) } else { time };
    }
    if min < 60 { i18n::tf("en {} min", &[&min]) } else if min % 60 == 0 { i18n::tf("en {} h", &[&(min / 60)]) } else { i18n::tf("en {} h {} min", &[&(min / 60), &(min % 60)]) }
}

/// Seconds until the next alert window opens (5 min before or at a start), at most `cap`, at least 1.
fn next_check(starts: &[i64], now: i64, cap: i64) -> u64 {
    starts.iter().flat_map(|s| [s - 300, *s]).filter(|t| *t > now).map(|t| t - now).min().unwrap_or(cap).clamp(1, cap.max(1)) as u64
}

static LAST_FETCH: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static FETCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Scheduler job: fetches the calendar every 10 minutes (on its own thread) and checks alerts.
pub fn start() { crate::scheduler::add("calendario", Duration::ZERO, tick); }

fn tick() -> Duration {
    use std::sync::atomic::Ordering;
    let link = link();
    let since = LAST_FETCH.lock().unwrap().map(|t| t.elapsed().as_secs() as i64);
    let due = REQUEST.load(Ordering::Relaxed) || since.is_none_or(|s| s > 600);
    match &link {
        Some(url) if due && !FETCHING.swap(true, Ordering::SeqCst) => {
            REQUEST.store(false, Ordering::Relaxed);
            *LAST_FETCH.lock().unwrap() = Some(std::time::Instant::now());
            let url = url.clone();
            std::thread::spawn(move || {
                match crate::net::fetch(&url) {
                    Ok(b) => {
                        let (offset, now) = local_now();
                        let v = parse_ics(&String::from_utf8_lossy(&b), now - 86_400, now + 3 * 86_400, offset);
                        *STATUS.lock().unwrap() = (String::new(), v.iter().filter(|e| e.end > now).count());
                        *EVENTS.lock().unwrap() = v;
                    }
                    Err(f) => *STATUS.lock().unwrap() = (f.message(), 0),
                }
                FETCHING.store(false, Ordering::SeqCst);
                crate::settings::refresh();
                crate::scheduler::poke("calendario");
            });
        }
        None if due => { REQUEST.store(false, Ordering::Relaxed); EVENTS.lock().unwrap().clear(); }
        _ => {}
    }
    notify();
    let (_, now) = local_now();
    let starts: Vec<i64> = upcoming().iter().map(|e| e.start).collect();
    // Without a link only alerts from a test file matter; `set_link` pokes this job
    let cap = if link.is_some() { (600 - since.unwrap_or(0)).clamp(1, 600) } else { 300 };
    Duration::from_secs(next_check(&starts, now, cap))
}

/// Alerts 5 minutes before and at start, once each.
fn notify() {
    let (_, now) = local_now();
    for e in upcoming() {
        let left = e.start - now;
        let which = if (240..=300).contains(&left) { 0 } else if (-60..=0).contains(&left) { 1 } else { continue };
        let mut notified = NOTIFIED.lock().unwrap();
        if notified.contains(&(e.start, which)) { continue; }
        notified.push((e.start, which));
        notified.retain(|a| a.0 > now - 86_400);
        drop(notified);
        if crate::profiles::presenting() { continue; }
        let has_join = e.join_link.is_some();
        *NOTICE.lock().unwrap() = Some(e);
        crate::live::show(crate::live::Hud::Event(which == 1, has_join), if which == 1 { 15_000 } else { 9_000 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_check_waits_for_the_next_alert_window() {
        assert_eq!(next_check(&[], 1000, 600), 600);
        assert_eq!(next_check(&[2000], 1000, 600), 600);
        assert_eq!(next_check(&[1500], 1000, 600), 200);
        assert_eq!(next_check(&[1200], 1000, 600), 200);
        assert_eq!(next_check(&[1000], 1000, 600), 600);
        assert_eq!(next_check(&[1001], 1000, 300), 1);
        assert_eq!(next_check(&[5000], 1000, 0), 1);
    }

    #[test]
    fn dates_round_trip() {
        assert_eq!(days_since_epoch(1970, 1, 1), 0);
        assert_eq!(civil(days_since_epoch(2026, 12, 12)), (2026, 12, 12));
        assert_eq!(civil(days_since_epoch(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(weekday(days_since_epoch(2026, 12, 12)), 5); // Saturday
        assert_eq!(parse_date("20261212", 0), Some((days_since_epoch(2026, 12, 12) * 86_400, true)));
        assert_eq!(parse_date("20261212T093000", 3600), Some((days_since_epoch(2026, 12, 12) * 86_400 + 9 * 3600 + 1800, false)));
        assert_eq!(parse_date("20261212T093000Z", 3600), Some((days_since_epoch(2026, 12, 12) * 86_400 + 10 * 3600 + 1800, false)));
        assert_eq!(parse_duration("PT1H30M"), Some(5400));
        assert_eq!(parse_duration("P1D"), Some(86_400));
    }

    #[test]
    fn meeting_link_is_found() {
        assert_eq!(meeting_link("Únete: https://meet.google.com/abc-defg-hij\\nOtra cosa").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(meeting_link("<https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0?context=y>").as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0?context=y"));
        assert_eq!(meeting_link("Mapa https://maps.google.com/x y luego https://us02web.zoom.us/j/123?pwd=z.").as_deref(), Some("https://us02web.zoom.us/j/123?pwd=z"));
        // zoom.us only in the path doesn't count
        assert_eq!(meeting_link("https://ejemplo.com/zoom.us/j/1"), None);
        // Nor in the query, after a userinfo, or as a mere suffix of the domain
        assert_eq!(meeting_link("https://malo.com/?meet.google.com/abc"), None);
        assert_eq!(meeting_link("https://meet.google.com@malo.com/abc"), None);
        assert_eq!(meeting_link("https://malozoom.us/j/1"), None);
        assert_eq!(meeting_link("https://meet.google.com.malo.com/abc"), None);
        assert_eq!(meeting_link("https://teams.microsoft.com/otra/cosa"), None);
        assert_eq!(meeting_link(r"https://malo.com\meet.google.com/abc"), None);
        assert_eq!(meeting_link("https://meet.google.com%2emalo.com/abc"), None);
        assert_eq!(meeting_link("Sala 3, segunda planta"), None);
    }

    #[test]
    fn ics_is_read_with_recurrences_and_exceptions() {
        let d = days_since_epoch(2026, 12, 14); // Monday
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Europe/Madrid:20261214T093000\r\nDTEND;TZID=Europe/Madrid:20261214T094500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=6\r\nEXDATE;TZID=Europe/Madrid:20261216T093000\r\nSUMMARY:Daily\\, equipo\r\nDESCRIPTION:Unirse: https://meet.google.com/aaa-bbbb-ccc\r\n  más texto\r\nBEGIN:VALARM\r\nSUMMARY:no es el título\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Europe/Madrid:20261218T093000\r\nDTSTART;TZID=Europe/Madrid:20261218T120000\r\nDTEND;TZID=Europe/Madrid:20261218T121500\r\nSUMMARY:Daily movida\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261215\r\nDTEND;VALUE=DATE:20261216\r\nSUMMARY:Vacaciones\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261215T150000Z\r\nDURATION:PT30M\r\nSUMMARY:Cancelada\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let v = parse_ics(ics, d * 86_400, (d + 14) * 86_400, 3600);
        let t = |dd: i64, h: i64, m: i64| (d + dd) * 86_400 + h * 3600 + m * 60;
        let summary: Vec<(i64, &str, bool)> = v.iter().map(|e| (e.start, e.title.as_str(), e.all_day)).collect();
        assert_eq!(summary, vec![
            (t(0, 9, 30), "Daily, equipo", false),
            (t(1, 0, 0), "Vacaciones", true),
            (t(4, 12, 0), "Daily movida", false),
            (t(7, 9, 30), "Daily, equipo", false),
            (t(9, 9, 30), "Daily, equipo", false),
            (t(11, 9, 30), "Daily, equipo", false),
        ]);
        assert_eq!(v[0].end - v[0].start, 15 * 60);
        assert_eq!(v[0].join_link.as_deref(), Some("https://meet.google.com/aaa-bbbb-ccc"));
    }

    #[test]
    fn monthly_daily_and_bounded_recurrences() {
        let start = days_since_epoch(2026, 1, 31) * 86_400 + 10 * 3600;
        // The 31st only in months that have one
        let v = expand(start, "FREQ=MONTHLY", &[], 0, days_since_epoch(2026, 6, 1) * 86_400, 0);
        assert_eq!(v.iter().map(|t| civil(t.div_euclid(86_400)).1).collect::<Vec<_>>(), vec![1, 3, 5]);
        let v = expand(start, "FREQ=DAILY;INTERVAL=2;UNTIL=20260206", &[], 0, i64::MAX / 2, 0);
        assert_eq!(v.len(), 4);
        // COUNT also counts past occurrences
        let v = expand(start, "FREQ=DAILY;COUNT=3", &[], start + 86_400, i64::MAX / 2, 0);
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn countdown_reads_right() {
        let base = days_since_epoch(2026, 12, 14) * 86_400;
        let e = |start: i64| Event { start, end: start + 1800, title: String::new(), all_day: false, join_link: None };
        let now = base + 9 * 3600;
        assert_eq!(when_text(&e(now + 25 * 60), now), i18n::tf("en {} min", &[&25]));
        assert_eq!(when_text(&e(now - 60), now), i18n::t("en curso"));
        assert_eq!(when_text(&e(base + 86_400 + 9 * 3600 + 1800), now), i18n::tf("mañana {}", &[&"9:30"]));
    }
}
