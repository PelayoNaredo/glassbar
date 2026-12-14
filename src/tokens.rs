//! Assistant tokens per day and per project, from their own local logs (nothing leaves the PC):
//! - Claude Code: `~/.claude/projects/<project>/*.jsonl`, the `usage` of each reply, deduplicated by message
//!   id (one message is split over several lines). Counts input + cache writes + output; cache reads apart.
//! - Codex: `~/.codex/sessions/YYYY/MM/DD/*.jsonl`, the last `total_token_usage` of each session.
//! No prices: subscriptions are not billed per token, and API cost depends on the model.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uso {
    /// Claude tokens per day (0 = today ... 6 = six days ago).
    pub claude: [u64; 7],
    pub codex: [u64; 7],
    /// Claude cache reads today.
    pub cache_hoy: u64,
    /// Today's Claude projects, largest first.
    pub proyectos: Vec<(String, u64)>,
}

/// Number following `"key":` in `s`.
fn num(s: &str, key: &str) -> u64 {
    let k = format!("\"{key}\":");
    s.find(&k).map(|i| s[i + k.len()..].trim_start().chars().take_while(char::is_ascii_digit).collect::<String>()).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn str_field<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\":\"");
    let i = s.find(&k)? + k.len();
    let end = s[i..].find('"')?;
    Some(&s[i..i + end])
}

/// Local day of an ISO timestamp, counted back from `today` (local Unix days).
fn day_index(iso: &str, today: i64, offset: i64) -> Option<usize> {
    let t = crate::deskdata::iso_to_unix(iso) as i64;
    if t == 0 { return None; }
    let d = today - (t + offset).div_euclid(86_400);
    (0..7).contains(&d).then_some(d as usize)
}

/// One Claude Code line -> (message id, day, tokens, cache read, project).
pub fn linea_claude(l: &str, today: i64, offset: i64) -> Option<(String, usize, u64, u64, String)> {
    let u = l.find("\"usage\":{")?;
    if !l.contains("\"type\":\"assistant\"") { return None; }
    let us = &l[u..(u + 600).min(l.len())];
    let tokens = num(us, "input_tokens") + num(us, "cache_creation_input_tokens") + num(us, "output_tokens");
    let id = str_field(l, "id").filter(|i| i.starts_with("msg_")).unwrap_or("").to_string();
    let d = day_index(str_field(l, "timestamp")?, today, offset)?;
    let cwd = str_field(l, "cwd").unwrap_or("");
    let project = cwd.trim_end_matches('\\').rsplit("\\\\").next().unwrap_or(cwd).to_string();
    Some((id, d, tokens, num(us, "cache_read_input_tokens"), project))
}

/// `.jsonl` files modified since `since`, in folders up to `depth` levels deep.
fn recent_jsonl(dir: &Path, depth: u32, since: SystemTime, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        if m.is_dir() { if depth > 0 { recent_jsonl(&p, depth - 1, since, out); } }
        else if p.extension().is_some_and(|x| x == "jsonl") && m.modified().is_ok_and(|t| t >= since) { out.push(p); }
    }
}

/// Local time offset in seconds.
fn utc_offset() -> i64 {
    use windows::Win32::System::Time::*;
    let mut tz = TIME_ZONE_INFORMATION::default();
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { tz.StandardBias };
    -(bias as i64) * 60
}

fn read_usage() -> Uso {
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    let now = crate::deskdata::now_unix() as i64;
    let offset = utc_offset();
    let today = (now + offset).div_euclid(86_400);
    let since = SystemTime::now() - Duration::from_secs(8 * 86_400);
    let mut usage = Uso::default();
    let mut seen = HashSet::new();
    let mut per_project: HashMap<String, u64> = HashMap::new();
    let mut fs = Vec::new();
    recent_jsonl(&home.join(".claude").join("projects"), 2, since, &mut fs);
    for f in fs {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        for l in t.lines() {
            let Some((id, d, n, cache, p)) = linea_claude(l, today, offset) else { continue };
            if !id.is_empty() && !seen.insert(id) { continue; }
            usage.claude[d] += n;
            if d == 0 { usage.cache_hoy += cache; *per_project.entry(p).or_default() += n; }
        }
    }
    let mut fs = Vec::new();
    recent_jsonl(&home.join(".codex").join("sessions"), 3, since, &mut fs);
    for f in fs {
        let Ok(t) = std::fs::read_to_string(&f) else { continue };
        let Some(l) = t.lines().rev().find(|l| l.contains("\"total_token_usage\"")) else { continue };
        let u = &l[l.find("\"total_token_usage\"").unwrap_or(0)..];
        let n = (num(u, "input_tokens").saturating_sub(num(u, "cached_input_tokens"))) + num(u, "output_tokens");
        if let Some(d) = str_field(l, "timestamp").and_then(|ts| day_index(ts, today, offset)) { usage.codex[d] += n; }
    }
    let mut v: Vec<(String, u64)> = per_project.into_iter().filter(|(_, n)| *n > 0).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(5);
    usage.proyectos = v;
    usage
}

static CACHE: Mutex<Option<(Instant, Uso)>> = Mutex::new(None);
static READING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Last reading, at most a minute old; otherwise re-reads on a thread (a week of logs takes seconds)
/// and repaints the search box when done. None until the first reading finishes.
pub fn uso() -> Option<Uso> {
    if crate::sys::demo() {
        return Uso { claude: [1_840_000, 2_300_000, 950_000, 0, 3_100_000, 1_200_000, 600_000], codex: [420_000, 0, 180_000, 0, 0, 90_000, 0], cache_hoy: 24_000_000,
            proyectos: vec![("web".into(), 1_100_000), ("api".into(), 740_000)] }.into();
    }
    let c = CACHE.lock().unwrap().clone();
    let stale = c.as_ref().is_none_or(|(t, _)| t.elapsed() >= Duration::from_secs(60));
    if stale && !READING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::spawn(|| {
            let u = read_usage();
            *CACHE.lock().unwrap() = Some((Instant::now(), u));
            READING.store(false, std::sync::atomic::Ordering::SeqCst);
            crate::popup::notify(crate::popup::Kind::Search);
        });
    }
    c.map(|c| c.1)
}

/// Running Claude Code session: folder, last tool used and seconds since it last wrote.
#[derive(Clone, Debug, PartialEq)]
pub struct Sesion { pub carpeta: String, pub herramienta: Option<String>, pub hace: u64 }

/// From the tail of a log: the folder (`cwd`) and the last tool (`"type":"tool_use",...,"name":"X"`).
pub fn de_la_cola(tail: &str) -> (Option<String>, Option<String>) {
    let cwd = tail.rmatch_indices("\"cwd\":\"").next().and_then(|(i, _)| str_field(&tail[i..], "cwd")).map(|c| c.replace("\\\\", "\\"));
    let h = tail.rmatch_indices("\"type\":\"tool_use\"").next().and_then(|(i, _)| str_field(&tail[i..(i + 300).min(tail.len())], "name")).map(str::to_string);
    (cwd, h)
}

/// Claude Code logs written in the last five minutes.
pub fn sesiones() -> Vec<Sesion> {
    if crate::sys::demo() { return vec![Sesion { carpeta: "C:\\Proyectos\\web".into(), herramienta: Some("Edit".into()), hace: 12 }]; }
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    let mut fs = Vec::new();
    recent_jsonl(&home.join(".claude").join("projects"), 2, SystemTime::now() - Duration::from_secs(300), &mut fs);
    let mut v: Vec<Sesion> = fs.iter().filter_map(|f| {
        use std::io::{Read, Seek, SeekFrom};
        let age = std::fs::metadata(f).and_then(|m| m.modified()).ok()?.elapsed().map(|d| d.as_secs()).unwrap_or(0);
        let mut a = std::fs::File::open(f).ok()?;
        let n = a.metadata().ok()?.len();
        a.seek(SeekFrom::Start(n.saturating_sub(64 * 1024))).ok()?;
        let mut b = Vec::new();
        a.read_to_end(&mut b).ok()?;
        let (cwd, tool) = de_la_cola(&String::from_utf8_lossy(&b));
        Some(Sesion { carpeta: cwd?, herramienta: tool, hace: age })
    }).collect();
    v.sort_by_key(|s| s.hace);
    // One per folder (subagents write to other files in the same one)
    let mut seen = HashSet::new();
    v.retain(|s| seen.insert(s.carpeta.to_lowercase()));
    v
}

/// Seven text bars, from six days ago to today.
pub fn grafico(days: &[u64; 7]) -> String {
    const B: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = *days.iter().max().unwrap_or(&0);
    days.iter().rev().map(|&d| if max == 0 || d == 0 { '·' } else { B[((d * 7 + max / 2) / max).min(7) as usize] }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_a_line_and_draws() {
        // Midday UTC, offset 0
        let today = 1_765_627_200 / 86_400;
        let l = r#"{"parentUuid":"x","cwd":"C:\\Proyectos\\web","type":"assistant","message":{"id":"msg_01A","usage":{"input_tokens":10,"cache_creation_input_tokens":200,"cache_read_input_tokens":5000,"output_tokens":30,"output_tokens_details":{"thinking_tokens":5}}},"timestamp":"2025-12-13T12:00:00.000Z"}"#;
        let (id, d, n, cache, p) = super::linea_claude(l, today, 0).unwrap();
        assert_eq!((id.as_str(), d, n, cache, p.as_str()), ("msg_01A", 0, 240, 5000, "web"));
        // User lines (no usage) and lines older than a week do not count
        assert!(super::linea_claude(r#"{"type":"user","timestamp":"2025-12-13T12:00:00Z"}"#, today, 0).is_none());
        assert!(super::linea_claude(&l.replace("2025-12-13", "2025-11-01"), today, 0).is_none());
        assert_eq!(super::grafico(&[8, 4, 0, 0, 0, 0, 1]), "▂····▅█");
        let tail = r#"{"cwd":"C:\\A"}
{"cwd":"C:\\Proyectos\\web","message":{"content":[{"type":"tool_use","id":"toolu_1","name":"Edit","input":{}}]}}"#;
        assert_eq!(super::de_la_cola(tail), (Some("C:\\Proyectos\\web".into()), Some("Edit".into())));
    }

    /// Live: only reads the local logs.
    #[test]
    #[ignore]
    fn live_sessions() { eprintln!("sesiones {:?}", super::sesiones().iter().map(|s| (s.herramienta.clone(), s.hace)).collect::<Vec<_>>()); }

    #[test]
    #[ignore]
    fn live_usage() { let u = super::read_usage(); eprintln!("claude {:?} codex {:?} cache {} proyectos {}", u.claude, u.codex, u.cache_hoy, u.proyectos.len()); }
}
