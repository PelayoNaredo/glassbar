//! AI assistants on the bar (Claude, Codex, Gemini, OpenCode), shown only while running. Codex usage
//! comes from its session logs; OpenCode's daily tokens from `opencode-cli stats`. Click focuses it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Ia { Claude, Codex, Gemini, OpenCode }

impl Ia {
    pub const ALL: [Ia; 4] = [Ia::Claude, Ia::Codex, Ia::Gemini, Ia::OpenCode];
    fn bit(self) -> u8 { 1 << (self as u8) }
}

/// Which assistant a process belongs to. `exe`: full path; `cmd`: its command line (only needed for
/// Node and Bun, which can run anything).
pub fn clasificar(exe: &str, cmd: &str) -> Option<Ia> {
    let exe = exe.replace('/', "\\").to_lowercase();
    let name = exe.rsplit('\\').next().unwrap_or(&exe);
    match name {
        "claude.exe" => return Some(Ia::Claude),
        "codex.exe" => return Some(Ia::Codex),
        "gemini.exe" => return Some(Ia::Gemini),
        // (its background service doesn't count as open)
        "opencode.exe" | "opencode-cli.exe" => return (!is_service(cmd)).then_some(Ia::OpenCode),
        "node.exe" | "bun.exe" => {}
        _ => return None,
    }
    let cmd = cmd.replace('/', "\\").to_lowercase();
    if cmd.contains("@anthropic-ai\\claude-code") { Some(Ia::Claude) }
    else if cmd.contains("@openai\\codex") { Some(Ia::Codex) }
    else if cmd.contains("@google\\gemini-cli") || cmd.contains("\\gemini-cli\\") { Some(Ia::Gemini) }
    else if cmd.contains("opencode-ai") || cmd.contains("\\opencode\\") { Some(Ia::OpenCode) }
    else { None }
}

/// A Codex usage window: percent used, length (minutes) and reset time (Unix, if known).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ventana { pub pct: f32, pub minutos: u32, pub reinicio: Option<u64> }

/// The `{…}` object after `"key":` (None if missing or `null`).
fn json_object<'a>(s: &'a str, key: &str) -> Option<&'a str> {
    let k = format!("\"{key}\"");
    let mut rest = &s[s.find(&k)? + k.len()..];
    rest = rest.trim_start().strip_prefix(':')?.trim_start();
    if !rest.starts_with('{') { return None; }
    let b = rest.as_bytes();
    let (mut depth, mut in_str, mut i) = (0i32, false, 0usize);
    while i < b.len() {
        let c = b[i];
        if in_str { if c == b'\\' { i += 1; } else if c == b'"' { in_str = false; } }
        else {
            match c {
                b'"' => in_str = true,
                b'{' => depth += 1,
                b'}' => { depth -= 1; if depth == 0 { return Some(&rest[..=i]); } }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Number after `"key":` (whitespace allowed).
fn json_number(s: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\"");
    let rest = s[s.find(&k)? + k.len()..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == 'E' || c == '+')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn parse_window(obj: &str, file_time: u64) -> Option<Ventana> {
    let pct = json_number(obj, "used_percent")? as f32;
    let minutes = json_number(obj, "window_minutes").unwrap_or(0.0) as u32;
    let reset = json_number(obj, "resets_at").map(|v| v as u64)
        .or_else(|| json_number(obj, "resets_in_seconds").map(|v| file_time + v as u64));
    Some(Ventana { pct: pct.clamp(0.0, 100.0), minutos: minutes, reinicio: reset })
}

/// Latest limits Codex logged in a session: (weekly, 5 h). `mtime`: file time (Unix), for the relative
/// `resets_in_seconds` of older versions.
pub fn limites(text: &str, mtime: u64) -> Option<(Option<Ventana>, Option<Ventana>)> {
    let mut end = text.len();
    while let Some(p) = text[..end].rfind("\"rate_limits\"") {
        let s = &text[p..];
        if let Some(rl) = json_object(s, "rate_limits") {
            let vs: Vec<Ventana> = ["primary", "secondary"].iter().filter_map(|k| json_object(rl, k).and_then(|o| parse_window(o, mtime))).collect();
            if !vs.is_empty() {
                // The 7-day one is weekly; the other is 5 h (without a length: primary = 5 h)
                let weekly = vs.iter().copied().find(|v| v.minutos >= 24 * 60);
                let short = vs.iter().copied().find(|v| v.minutos > 0 && v.minutos < 24 * 60)
                    .or_else(|| if vs.len() == 1 && weekly.is_none() { Some(vs[0]) } else { None });
                return Some((weekly, short));
            }
        }
        end = p;
    }
    None
}

/// Today's tokens from `opencode stats` JSON (input + output + reasoning).
pub fn tokens_opencode(json: &str) -> Option<u64> {
    let t = json_object(json, "tokens")?;
    Some(["input", "output", "reasoning"].iter().map(|k| json_number(t, k).unwrap_or(0.0).max(0.0) as u64).sum())
}

/// 950 → "950"; 12 400 → "12k"; 1 340 000 → "1,3M" (with the language's decimal separator).
pub fn compacto(n: u64) -> String {
    let dec = |x: f64| { let s = format!("{x:.1}"); let s = s.trim_end_matches(".0").to_string(); if !crate::i18n::coma() { s } else { s.replace('.', ",") } };
    if n < 1000 { n.to_string() } else if n < 1_000_000 { format!("{}k", (n as f64 / 1000.0).round() as u64) } else { format!("{}M", dec(n as f64 / 1_000_000.0)) }
}

/// Which figure is shown next to Codex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodexCifra { Semana, CincoHoras, Nada }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opciones {
    /// Weekly % next to Claude
    pub claude_uso: bool,
    pub codex: CodexCifra,
    /// Today's tokens next to OpenCode (its CLI takes seconds: without this it never runs)
    pub opencode_tokens: bool,
    /// Island notices when crossing 50, 75 and 90 % (Claude and Codex)
    pub avisos: bool,
}

/// Options packed in a byte (read every frame without disk access): bit 7 = loaded.
static OPTIONS: AtomicU8 = AtomicU8::new(0);

fn to_byte(o: Opciones) -> u8 {
    0x80 | o.claude_uso as u8 | (o.opencode_tokens as u8) << 1 | (o.avisos as u8) << 2
        | (match o.codex { CodexCifra::Semana => 0, CodexCifra::CincoHoras => 1, CodexCifra::Nada => 2 }) << 3
}

pub fn opciones() -> Opciones {
    let mut b = OPTIONS.load(Ordering::Relaxed);
    if b & 0x80 == 0 {
        let no = |k: &str| crate::sys::config_value(k).is_some_and(|v| v.trim().eq_ignore_ascii_case("no"));
        let codex = match crate::sys::config_value("ia_codex_cifra").as_deref().map(str::trim) {
            Some("5h") => CodexCifra::CincoHoras, Some("nada") => CodexCifra::Nada, _ => CodexCifra::Semana,
        };
        b = to_byte(Opciones { claude_uso: !no("ia_claude_uso"), codex, opencode_tokens: !no("ia_opencode_tokens"), avisos: !no("ia_avisos_uso") });
        OPTIONS.store(b, Ordering::Relaxed);
    }
    Opciones {
        claude_uso: b & 1 != 0, opencode_tokens: b & 2 != 0, avisos: b & 4 != 0,
        codex: match (b >> 3) & 3 { 1 => CodexCifra::CincoHoras, 2 => CodexCifra::Nada, _ => CodexCifra::Semana },
    }
}

pub fn set_opciones(o: Opciones) {
    let sw = |k: &str, on: bool| if on { crate::sys::remove_config_value(k) } else { crate::sys::set_config_value(k, "no") };
    sw("ia_claude_uso", o.claude_uso);
    sw("ia_opencode_tokens", o.opencode_tokens);
    sw("ia_avisos_uso", o.avisos);
    match o.codex { CodexCifra::Semana => crate::sys::remove_config_value("ia_codex_cifra"), CodexCifra::CincoHoras => crate::sys::set_config_value("ia_codex_cifra", "5h"), CodexCifra::Nada => crate::sys::set_config_value("ia_codex_cifra", "nada") }
    OPTIONS.store(to_byte(o), Ordering::Relaxed);
    // Tokens just enabled: read them now
    OPENCODE_REQUEST.store(true, Ordering::Relaxed);
    crate::repaint_bar();
}

static OPENCODE_REQUEST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Is any assistant shown on the bar? (if not, nothing is watched)
fn any_on_bar() -> bool {
    use crate::baritems::Item;
    let l = crate::baritems::layout();
    [Item::Claude, Item::Codex, Item::Gemini, Item::OpenCode].iter().any(|i| l.shown(*i))
}
fn on_bar(ia: Ia) -> bool {
    use crate::baritems::Item;
    crate::baritems::layout().shown(match ia { Ia::Claude => Item::Claude, Ia::Codex => Item::Codex, Ia::Gemini => Item::Gemini, Ia::OpenCode => Item::OpenCode })
}

static OPEN: AtomicU8 = AtomicU8::new(0);
/// Each assistant's processes on the last scan (for clicks).
static PROCS: Mutex<Vec<(Ia, u32)>> = Mutex::new(Vec::new());
/// Codex: (weekly, 5 h).
static CODEX: Mutex<Option<(Option<Ventana>, Option<Ventana>)>> = Mutex::new(None);
/// OpenCode: today's tokens.
static OPENCODE: Mutex<Option<u64>> = Mutex::new(None);

pub fn abierto(ia: Ia) -> bool { OPEN.load(Ordering::Relaxed) & ia.bit() != 0 }

fn now_secs() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Codex weekly usage (or 5 h if no weekly; the reverse with "5 horas" in Settings). 0 once the
/// window has reset; None without data.
pub fn uso_codex() -> Option<f32> {
    let (s, c) = (*CODEX.lock().unwrap())?;
    let valid = |v: Ventana| if v.reinicio.is_some_and(|r| r < now_secs()) { Some(0.0) } else { Some(v.pct) };
    match opciones().codex {
        CodexCifra::CincoHoras => c.and_then(valid).or_else(|| s.and_then(valid)),
        _ => s.and_then(valid).or_else(|| c.and_then(valid)),
    }
}

/// Text next to the icon: Codex % or OpenCode's tokens today (per Settings).
pub fn texto(ia: Ia) -> Option<String> {
    let o = opciones();
    match ia {
        Ia::Codex if o.codex != CodexCifra::Nada => uso_codex().map(|p| format!("{}%", p.round() as i32)),
        Ia::OpenCode if o.opencode_tokens => OPENCODE.lock().unwrap().filter(|n| *n > 0).map(compacto),
        _ => None,
    }
}

/// Another process's command line (`ProcessCommandLineInformation`, needs only limited query access).
fn command_line(pid: u32) -> Option<String> {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    #[link(name = "ntdll")]
    unsafe extern "system" { fn NtQueryInformationProcess(h: HANDLE, class: u32, buf: *mut core::ffi::c_void, len: u32, ret: *mut u32) -> i32; }
    #[repr(C)]
    struct UnicodeString { len: u16, max: u16, buf: *const u16 }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u8; 8192];
        let mut ret = 0u32;
        let mut st = NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as _, buf.len() as u32, &mut ret);
        if st != 0 && ret as usize > buf.len() && ret < 1 << 20 {
            buf = vec![0u8; ret as usize];
            st = NtQueryInformationProcess(h, 60, buf.as_mut_ptr() as _, buf.len() as u32, &mut ret);
        }
        let _ = CloseHandle(h);
        if st != 0 { return None; }
        let us = &*(buf.as_ptr() as *const UnicodeString);
        if us.buf.is_null() { return None; }
        let n = (us.len / 2) as usize;
        // The string lives in the same buffer, right after the header
        let start = us.buf as usize;
        let (b0, b1) = (buf.as_ptr() as usize, buf.as_ptr() as usize + buf.len());
        if start < b0 || start + n * 2 > b1 { return None; }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(us.buf, n)))
    }
}

/// Is an OpenCode service running (`opencode-cli serve`, started by its app)? If so stats come from it
/// (fast); otherwise they're computed standalone without leaving a service behind.
static OPENCODE_SERVICE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// One process scan. `cache`: already classified pids (with name) so paths and command lines aren't
/// re-read; pruned to live processes.
fn scan(cache: &mut HashMap<u32, (String, Option<Ia>)>) -> Vec<(Ia, u32)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let me = std::process::id();
    let mut ias = Vec::new();
    let mut alive: Vec<u32> = Vec::with_capacity(32);
    let mut service = false;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return ias };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let (pid, ppid) = (e.th32ProcessID, e.th32ParentProcessID);
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            // Cheap filter before allocating: short names starting like the ones we care about
            let c0 = e.szExeFile[0] | 0x20;
            let maybe = n <= 16 && matches!(c0, 0x63 /* c */ | 0x67 /* g */ | 0x6F /* o */ | 0x6E /* n */ | 0x62 /* b */);
            // Processes Glassbar itself launches (OpenCode stats) don't count
            if maybe && ppid != me && pid != me {
                let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
                if matches!(name.as_str(), "claude.exe" | "codex.exe" | "gemini.exe" | "opencode.exe" | "opencode-cli.exe" | "node.exe" | "bun.exe") {
                    alive.push(pid);
                    let ia = match cache.get(&pid) {
                        Some((nm, ia)) if *nm == name => *ia,
                        _ => {
                            let exe = crate::sys::process_path(pid).unwrap_or_else(|| name.clone());
                            let cmd = if matches!(name.as_str(), "claude.exe" | "codex.exe" | "gemini.exe") { String::new() } else { command_line(pid).unwrap_or_default() };
                            let ia = clasificar(&exe, &cmd);
                            cache.insert(pid, (name.clone(), ia));
                            ia
                        }
                    };
                    if ia.is_none() && name.starts_with("opencode") { service = true; }
                    if let Some(ia) = ia { ias.push((ia, pid)); }
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    cache.retain(|p, _| alive.contains(p));
    OPENCODE_SERVICE.store(service, Ordering::Relaxed);
    ias
}

/// `opencode serve …`: the background service, not the app or terminal.
fn is_service(cmd: &str) -> bool { cmd.split_whitespace().any(|a| a.trim_matches('"') == "serve") }

/// Parent of each process (fresh snapshot; only needed on click).
pub(crate) fn padres() -> HashMap<u32, u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok { out.insert(e.th32ProcessID, e.th32ParentProcessID); ok = Process32NextW(snap, &mut e).is_ok(); }
        let _ = CloseHandle(snap);
    }
    out
}

fn exe_of(pid: u32) -> Option<String> { crate::sys::process_path(pid) }

fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex"))
}

/// Numerically named subfolders, highest first (years, months, days).
fn numeric_dirs(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(u32, PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten()
        .filter_map(|e| { let n = e.file_name().to_string_lossy().parse::<u32>().ok()?; e.file_type().ok()?.is_dir().then(|| (n, e.path())) })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// Most recently written Codex session (`sessions/YYYY/MM/DD/*.jsonl`, newest 3 days).
fn latest_session() -> Option<(PathBuf, SystemTime)> {
    let root = codex_home().join("sessions");
    let mut days = Vec::new();
    'outer: for y in numeric_dirs(&root) {
        for m in numeric_dirs(&y) {
            for d in numeric_dirs(&m) { days.push(d); if days.len() >= 3 { break 'outer; } }
        }
    }
    days.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".jsonl"))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .max_by_key(|x| x.1)
}

/// End of a file (last `n` bytes, starting after a newline).
fn tail(p: &Path, n: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(n);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let s = String::from_utf8_lossy(&b).into_owned();
    Some(if start > 0 { s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default() } else { s })
}

fn read_codex() -> Option<(Option<Ventana>, Option<Ventana>)> {
    let (p, m) = latest_session()?;
    let mtime = m.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    limites(&tail(&p, 1 << 20)?, mtime)
}

/// OpenCode CLI: the running process's, or the one bundled in the desktop app.
fn opencode_cli(pids: &[u32]) -> Option<PathBuf> {
    for pid in pids {
        let Some(exe) = exe_of(*pid) else { continue };
        let p = PathBuf::from(&exe);
        let name = p.file_name()?.to_string_lossy().to_lowercase();
        if name == "opencode-cli.exe" || name == "opencode.exe" { return Some(p); }
        let bundled = p.parent()?.join("resources").join("opencode-cli.exe");
        if bundled.is_file() { return Some(bundled); }
    }
    None
}

/// `standalone`: compute without a service (--standalone; slower but leaves nothing running).
fn read_opencode(cli: &Path, standalone: bool) -> Option<u64> {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(cli)
        .args(["stats", "--days", "0", "--json"])
        .args(if standalone { &["--standalone"][..] } else { &[][..] })
        .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */ | 0x0000_4000 /* BELOW_NORMAL_PRIORITY_CLASS */)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
        .spawn().ok()?;
    let mut out = c.stdout.take()?;
    let reader = std::thread::spawn(move || { let mut s = String::new(); let _ = std::io::Read::read_to_string(&mut out, &mut s); s });
    let t0 = Instant::now();
    loop {
        if c.try_wait().ok()?.is_some() { break; }
        if t0.elapsed() > Duration::from_secs(60) { let _ = c.kill(); let _ = c.wait(); return None; }
        std::thread::sleep(Duration::from_millis(200));
    }
    tokens_opencode(&reader.join().ok()?)
}

/// OpenCode tokens are being read right now (own thread: takes seconds).
static OPENCODE_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Watches which assistants are open and reads their data. Cost: a process snapshot every 4 s, nothing
/// when no assistant is on the bar; Codex sessions every 12 s, OpenCode CLI every 10 min, only when visible.
pub fn empezar() {
    std::thread::spawn(|| {
        let mut last_codex: Option<SystemTime> = None;
        let mut last_opencode: Option<Instant> = None;
        let mut cache: HashMap<u32, (String, Option<Ia>)> = HashMap::new();
        let mut tick = 0u32;
        loop {
            if !any_on_bar() {
                if OPEN.swap(0, Ordering::Relaxed) != 0 { crate::repaint_bar(); }
                cache.clear();
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            tick = tick.wrapping_add(1);
            let ias = scan(&mut cache);
            let mut bits = 0u8;
            for (ia, _) in &ias { bits |= ia.bit(); }
            let mut changed = OPEN.swap(bits, Ordering::Relaxed) != bits;
            let opencode_pids: Vec<u32> = ias.iter().filter(|x| x.0 == Ia::OpenCode).map(|x| x.1).collect();
            *PROCS.lock().unwrap() = ias;
            let o = opciones();

            // Codex: reread when its newest session changes (right away when just opened)
            let codex = bits & Ia::Codex.bit() != 0 && on_bar(Ia::Codex);
            if codex && (tick % 3 == 0 || changed) {
                let m = latest_session().map(|x| x.1);
                if m.is_some() && m != last_codex {
                    last_codex = m;
                    let before = uso_codex();
                    if let Some(new) = read_codex() {
                        *CODEX.lock().unwrap() = Some(new);
                        changed = true;
                        // Crossing 50, 75 or 90 %: notify on the island (as with Claude)
                        if o.avisos && o.codex != CodexCifra::Nada {
                            if let (Some(a), Some(n)) = (before, uso_codex()) {
                                if [90.0f32, 75.0, 50.0].into_iter().any(|t| a < t && n >= t) {
                                    crate::live::show(crate::live::Hud::Codex(n.round() as u8), 3500);
                                }
                            }
                        }
                    }
                }
            }
            // OpenCode: today's tokens on open (or when the option is enabled), then every 10 minutes
            let opencode = bits & Ia::OpenCode.bit() != 0 && on_bar(Ia::OpenCode) && o.opencode_tokens;
            if opencode {
                let requested = OPENCODE_REQUEST.swap(false, Ordering::Relaxed);
                if (requested || last_opencode.is_none_or(|t| t.elapsed() > Duration::from_secs(600)))
                    && !OPENCODE_BUSY.swap(true, Ordering::Relaxed) {
                    last_opencode = Some(Instant::now());
                    std::thread::spawn(move || {
                        let standalone = !OPENCODE_SERVICE.load(Ordering::Relaxed);
                        if let Some(n) = opencode_cli(&opencode_pids).and_then(|c| read_opencode(&c, standalone)) {
                            let mut g = OPENCODE.lock().unwrap();
                            if *g != Some(n) { *g = Some(n); drop(g); crate::repaint_bar(); }
                        }
                        OPENCODE_BUSY.store(false, Ordering::Relaxed);
                    });
                }
            } else if bits & Ia::OpenCode.bit() == 0 { last_opencode = None; }
            if changed { crate::repaint_bar(); }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}

/// Brings the assistant to front: its window, or the terminal/editor hosting the CLI. True if found.
pub fn traer(ia: Ia) -> bool {
    let ias = PROCS.lock().unwrap().clone();
    let parents = padres();
    let pids: Vec<u32> = ias.into_iter().filter(|x| x.0 == ia).map(|x| x.1).collect();
    // First a process with its own window (apps); then walk up the parents (terminals)
    for pid in &pids {
        if let Some(h) = crate::sys::windows_of(*pid).into_iter().next() { crate::sys::activate(h); return true; }
    }
    for pid in &pids {
        let mut p = *pid;
        for _ in 0..10 {
            let Some(&pp) = parents.get(&p) else { break };
            if pp == 0 || pp == p { break; }
            if let Some(h) = crate::sys::windows_of(pp).into_iter().next() { crate::sys::activate(h); return true; }
            p = pp;
        }
    }
    false
}

/// A logo piece: its path, fill or stroke (width), and opacity.
pub struct Pieza { pub geo: windows::Win32::Graphics::Direct2D::ID2D1PathGeometry, pub trazo: Option<f32>, pub alfa: f32 }

/// Simple drawn logos in a 127 × 125 box centered at (63.5, 62.5), like Claude's.
pub fn logo(f: &windows::Win32::Graphics::Direct2D::ID2D1Factory, ia: Ia) -> Vec<Pieza> {
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows_numerics::Vector2;
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let (cx, cy) = (63.5f32, 62.5f32);
    let mut out = Vec::new();
    unsafe {
        let mut piece = |stroke: Option<f32>, alpha: f32, draw: &dyn Fn(&ID2D1GeometrySink)| {
            let Ok(geo) = f.CreatePathGeometry() else { return };
            let Ok(s) = geo.Open() else { return };
            s.SetFillMode(D2D1_FILL_MODE_WINDING);
            draw(&s);
            if s.Close().is_ok() { out.push(Pieza { geo, trazo: stroke, alfa: alpha }); }
        };
        match ia {
            Ia::Claude => {}
            // Gemini: four-pointed star with curved sides
            Ia::Gemini => piece(None, 1.0, &|s| {
                let r = 60.0;
                let pts = [v(cx, cy - r), v(cx + r, cy), v(cx, cy + r), v(cx - r, cy)];
                s.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
                for i in 0..4 {
                    let q = D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(cx, cy), point2: pts[(i + 1) % 4] };
                    s.AddQuadraticBezier(&q);
                }
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            }),
            // OpenCode: framed block with the lower half filled (dimmer)
            Ia::OpenCode => {
                piece(None, 1.0, &|s| {
                    let (x0, y0, x1, y1, g) = (22.0, 6.0, 105.0, 119.0, 16.0);
                    s.BeginFigure(v(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x1, y0), v(x1, y1), v(x0, y1)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    // The hole, wound the other way (subtracts under WINDING)
                    s.BeginFigure(v(x0 + g, y0 + g), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x0 + g, y1 - g), v(x1 - g, y1 - g), v(x1 - g, y0 + g)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                });
                piece(None, 0.5, &|s| {
                    let (x0, y0, x1, y1) = (38.0, 62.0, 89.0, 103.0);
                    s.BeginFigure(v(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x1, y0), v(x1, y1), v(x0, y1)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                });
            }
            // Codex: OpenAI's six-link flower, stroked
            Ia::Codex => piece(Some(9.0), 1.0, &|s| {
                for k in 0..6 {
                    let a = k as f32 * std::f32::consts::PI / 3.0;
                    let (ca, sa) = (a.cos(), a.sin());
                    // Each link: an elongated capsule, offset from the center and rotated
                    let (w, l, d) = (13.0f32, 33.0f32, 25.0f32);
                    let p = |x: f32, y: f32| { let (x, y) = (x + d, y); v(cx + x * ca - y * sa, cy + x * sa + y * ca) };
                    s.BeginFigure(p(-w, -l + w), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddArc(&D2D1_ARC_SEGMENT { point: p(w, -l + w), size: D2D_SIZE_F { width: w, height: w }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
                    s.AddLine(p(w, l - w));
                    s.AddArc(&D2D1_ARC_SEGMENT { point: p(-w, l - w), size: D2D_SIZE_F { width: w, height: w }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_processes() {
        assert_eq!(clasificar(r"C:\Users\a\AppData\Local\AnthropicClaude\app-1.0\claude.exe", ""), Some(Ia::Claude));
        assert_eq!(clasificar(r"C:\x\node.exe", r#""node" "C:\Users\a\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js""#), Some(Ia::Claude));
        assert_eq!(clasificar(r"C:\x\node_modules\@openai\codex\vendor\x86_64-pc-windows-msvc\codex\codex.exe", ""), Some(Ia::Codex));
        assert_eq!(clasificar(r"C:\x\node.exe", "node C:/Users/a/AppData/Roaming/npm/node_modules/@google/gemini-cli/dist/index.js"), Some(Ia::Gemini));
        assert_eq!(clasificar(r"C:\x\@opencode-aidesktop\OpenCode.exe", ""), Some(Ia::OpenCode));
        assert_eq!(clasificar(r"C:\x\resources\opencode-cli.exe", ""), Some(Ia::OpenCode));
        // Node running something else, or any other program: none
        assert_eq!(clasificar(r"C:\x\node.exe", r"node C:\proyecto\server.js"), None);
        assert_eq!(clasificar(r"C:\x\code.exe", "code --claude-code"), None);
    }

    #[test]
    fn codex_limits() {
        let old = r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":10.0,"window_minutes":300,"resets_at":2000000000},"secondary":{"used_percent":20.0,"window_minutes":10080,"resets_at":2000000000}}}}"#;
        let new = r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":5}},"rate_limits":{"primary":{"used_percent":33.5,"window_minutes":300,"resets_in_seconds":600},"secondary":{"used_percent":61.0,"window_minutes":10080,"resets_in_seconds":3600}}}}"#;
        let null = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":null}}"#;
        let t = format!("{old}\n{new}\n{null}\n");
        let (s, c) = limites(&t, 1000).unwrap();
        // The last one with data (the trailing null doesn't count)
        assert_eq!(s.unwrap().pct, 61.0);
        assert_eq!(s.unwrap().reinicio, Some(4600));
        assert_eq!(c.unwrap().pct, 33.5);
        assert!(limites("nada que ver", 0).is_none());
        // With spaces, like pretty-printed JSON
        let (s, _) = limites(r#"{"rate_limits": {"secondary": {"used_percent": 7, "window_minutes": 10080}}}"#, 0).unwrap();
        assert_eq!(s.unwrap().pct, 7.0);
    }

    /// Real cost: `cargo test -- --ignored scan_cost --nocapture`
    #[test]
    #[ignore]
    fn scan_cost() {
        let mut cache = HashMap::new();
        let t = Instant::now();
        let ias = scan(&mut cache);
        let first = t.elapsed();
        let t = Instant::now();
        for _ in 0..20 { scan(&mut cache); }
        println!("assistants: {:?}, OpenCode service: {}, first: {:?}, next: {:?} each", ias, OPENCODE_SERVICE.load(Ordering::Relaxed), first, t.elapsed() / 20);
    }

    #[test]
    fn tokens_and_figures() {
        let j = r#"{"sessions":1,"tokens":{"input":1200,"output":300,"reasoning":0,"cache":{"read":99999,"write":0}},"cost":0}"#;
        assert_eq!(tokens_opencode(j), Some(1500));
        assert_eq!(compacto(950), "950");
        assert_eq!(compacto(12_400), "12k");
        assert!(compacto(1_340_000).starts_with("1") && compacto(1_340_000).ends_with("3M"));
        assert_eq!(compacto(2_000_000), "2M");
    }
}

impl Default for Opciones {
    fn default() -> Self { Opciones { claude_uso: true, codex: CodexCifra::Semana, opencode_tokens: true, avisos: true } }
}
