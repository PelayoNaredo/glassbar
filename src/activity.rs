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
pub const MARKER: usize = 0x4742_4143;
/// With no news for this long, the activity is considered abandoned.
const EXPIRY: Duration = Duration::from_secs(15 * 60);
const MAX_TITLE: usize = 60;

#[derive(Clone, Debug, PartialEq)]
pub enum Command { Progress { title: String, progress: Option<f32> }, End { title: String, ok: bool }, Remove,
    /// An assistant (`assistants::Ia` as a number) finished (false) or asks permission (true); source window.
    Agent { ia: u8, permit: bool, hwnd: isize },
    Timer { segs: u32, name: String }, Notice(String), Profile(usize) }

/// Current activity: title, progress (0..1, or indeterminate) and last update.
static ACT: Mutex<Option<(String, Option<f32>, Instant)>> = Mutex::new(None);
/// The one that just finished (for the island notice): title and success.
pub static FINISHED: Mutex<(String, bool)> = Mutex::new((String::new(), true));

pub fn is_command(args: &[String]) -> bool {
    args.get(1).is_some_and(|a| matches!(a.as_str(), "activity" | "actividad" | "agent" | "agente" | "timer" | "temporizador" | "notify" | "aviso" | "profile" | "perfil"))
}

/// `timer 5m --name Té`, `notify text`, `profile 2` (without the program name).
pub fn parse_other(args: &[String]) -> Result<Command, String> {
    let (cmd, rest) = args.split_first().ok_or("falta la orden")?;
    match cmd.as_str() {
        "timer" | "temporizador" => {
            let (mut name, mut time) = (String::new(), Vec::new());
            let mut it = rest.iter();
            while let Some(a) = it.next() {
                if a == "--name" || a == "--nombre" || a == "-n" { name = sanitize(it.next().ok_or("falta el nombre")?); } else { time.push(a.as_str()); }
            }
            let segs = crate::search_extra::timer_secs(&format!("timer {}", time.join(" "))).ok_or("tiempo no válido (5m, 90s, 1h 30m)")?;
            Ok(Command::Timer { segs, name: name })
        }
        "notify" | "aviso" => {
            let t = sanitize(&rest.join(" "));
            if t.is_empty() { return Err("falta el texto".into()); }
            Ok(Command::Notice(t))
        }
        "profile" | "perfil" => {
            let n: usize = rest.first().and_then(|n| n.parse().ok()).filter(|n| (1..=crate::profiles::NAMES.len()).contains(n)).ok_or("perfil 1, 2 o 3")?;
            Ok(Command::Profile(n - 1))
        }
        _ => Err(format!("no sé qué es «{cmd}»")),
    }
}

/// Last assistant that notified: which, whether it asks permission, and its window.
pub static AGENT: Mutex<(u8, bool, isize)> = Mutex::new((0, false, 0));

/// `--name claude --event input` -> (assistant, asks permission). Codex appends JSON: ignored.
pub fn parse_agent(args: &[String]) -> Result<(u8, bool), String> {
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
    let parents = crate::assistants::parents();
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
pub fn parse_progress(s: &str) -> Option<f32> {
    let t = s.trim().replace(',', ".");
    let (num, pc) = match t.strip_suffix('%') { Some(n) => (n.trim().to_string(), true), None => (t, false) };
    let v: f32 = num.parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(if pc || v > 1.0 { v / 100.0 } else { v }.clamp(0.0, 1.0))
}

/// Arguments (without the program or the word "activity") -> command.
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let (mut title, mut progress, mut done, mut clear) = (None, None, None, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--title" | "--titulo" | "-t" => title = Some(it.next().ok_or("falta el título")?.clone()),
            "--progress" | "--progreso" | "-p" => progress = Some(parse_progress(it.next().ok_or("falta el progreso")?).ok_or("progreso no válido")?),
            "--done" | "--hecho" => done = Some(true),
            "--failed" | "--fallo" => done = Some(false),
            "--clear" | "--quitar" => clear = true,
            // Bare words join the title (unquoted `activity Copia de seguridad`).
            o if !o.starts_with('-') => title = Some(match title.take() { Some(t) if !t.is_empty() => format!("{t} {o}"), _ => o.to_string() }),
            o => return Err(format!("no sé qué es «{o}»")),
        }
    }
    if clear { return Ok(Command::Remove); }
    let title = sanitize(&title.unwrap_or_default());
    let title = if title.is_empty() { "Actividad".to_string() } else { title };
    Ok(match done { Some(ok) => Command::End { title: title, ok }, None => Command::Progress { title: title, progress: progress } })
}

fn to_text(o: &Command) -> String {
    match o {
        Command::Progress { title, progress } => format!("p\n{title}\n{}", progress.map(|p| p.to_string()).unwrap_or_default()),
        Command::End { title, ok } => format!("{}\n{title}\n", if *ok { "h" } else { "f" }),
        Command::Remove => "q\n\n".into(),
        Command::Agent { ia, permit, hwnd } => format!("a\n{ia}\n{}{hwnd}", if *permit { "+" } else { "-" }),
        Command::Timer { segs, name } => format!("t\n{name}\n{segs}"),
        Command::Notice(t) => format!("n\n{t}\n"),
        Command::Profile(i) => format!("r\n{i}\n"),
    }
}

fn from_text(s: &str) -> Option<Command> {
    let mut l = s.splitn(3, '\n');
    let (k, title, p) = (l.next()?, sanitize(l.next().unwrap_or("")), l.next().unwrap_or(""));
    Some(match k {
        "p" => Command::Progress { title: title, progress: parse_progress(p) },
        "h" => Command::End { title: title, ok: true },
        "f" => Command::End { title: title, ok: false },
        "q" => Command::Remove,
        "t" => Command::Timer { segs: p.trim().parse().ok().filter(|s| *s > 0 && *s <= 24 * 3600)?, name: title },
        "n" if !title.is_empty() => Command::Notice(title),
        "r" => Command::Profile(title.parse().ok().filter(|i| *i < crate::profiles::NAMES.len())?),
        "a" => {
            let ia: u8 = title.parse().ok().filter(|i| *i < 4)?;
            let hwnd = p.get(1..).and_then(|h| h.parse().ok()).unwrap_or(0);
            return Some(Command::Agent { ia, permit: p.starts_with('+'), hwnd });
        }
        _ => return None,
    })
}

/// Command-line entry: returns the exit code.
pub fn cli(args: &[String]) -> i32 {
    let rest = &args[2.min(args.len())..];
    let cmd = if args.get(1).is_some_and(|a| !matches!(a.as_str(), "agent" | "agente" | "activity" | "actividad")) {
        match parse_other(&args[1..]) { Ok(o) => o, Err(e) => { eprintln!("glassbar: {e}"); return 2; } }
    } else if args.get(1).is_some_and(|a| a == "agent" || a == "agente") {
        let Ok((ia, permission)) = parse_agent(rest) else { return 2 };
        Command::Agent { ia, permit: permission, hwnd: parent_window() }
    } else {
        let Ok(o) = parse_args(rest) else { return 2 };
        o
    };
    let txt = to_text(&cmd);
    unsafe {
        let Ok(h) = FindWindowW(w!("GlassbarWindow"), None) else { return 1 };
        let cds = COPYDATASTRUCT { dwData: MARKER, cbData: txt.len() as u32, lpData: txt.as_ptr() as *mut _ };
        let mut res = 0usize;
        let ok = SendMessageTimeoutW(h, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut res));
        if ok.0 != 0 && res == 1 { 0 } else { 1 }
    }
}

/// `WM_COPYDATA` received by the bar: applies the command. `true` if it was ours.
pub fn receive(lp: LPARAM) -> bool {
    let cds = unsafe { &*(lp.0 as *const COPYDATASTRUCT) };
    if cds.dwData != MARKER || cds.lpData.is_null() || cds.cbData as usize > 4096 { return false; }
    let bytes = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
    let Some(cmd) = std::str::from_utf8(bytes).ok().and_then(from_text) else { return false };
    apply(cmd);
    true
}

fn apply(o: Command) {
    match o {
        Command::Progress { title, progress } => *ACT.lock().unwrap() = Some((title, progress, Instant::now())),
        Command::End { title, ok } => {
            *ACT.lock().unwrap() = None;
            *FINISHED.lock().unwrap() = (title, ok);
            crate::live::show(crate::live::Hud::ActDone(ok), 3500);
        }
        Command::Remove => *ACT.lock().unwrap() = None,
        Command::Agent { ia, permit, hwnd } => {
            // Already looking at that window: nothing to say.
            let fg = unsafe { GetForegroundWindow() }.0 as isize;
            if hwnd != 0 && fg == hwnd { return; }
            *AGENT.lock().unwrap() = (ia, permit, hwnd);
            crate::live::show(crate::live::Hud::Agent(ia, permit), if permit { 9000 } else { 5000 });
        }
        Command::Timer { segs, name } => crate::timers::start_timer(&name, segs),
        Command::Notice(t) => crate::live::note("\u{E7E7}", &t),
        Command::Profile(i) => crate::profiles::choose(i),
    }
    unsafe { let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(crate::bar_hwnd()), None, false); }
}

/// Current activity (title and progress) unless expired.
pub fn current() -> Option<(String, Option<f32>)> {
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
        let t = parse_other(&v(&["timer", "5m", "--name", "Té"])).unwrap();
        assert_eq!(t, Command::Timer { segs: 300, name: "Té".into() });
        assert_eq!(from_text(&to_text(&t)), Some(t));
        let n = parse_other(&v(&["notify", "Copia", "hecha"])).unwrap();
        assert_eq!(from_text(&to_text(&n)), Some(Command::Notice("Copia hecha".into())));
        assert_eq!(from_text(&to_text(&parse_other(&v(&["profile", "2"])).unwrap())), Some(Command::Profile(1)));
        assert!(parse_other(&v(&["profile", "9"])).is_err() && parse_other(&v(&["timer", "pronto"])).is_err() && parse_other(&v(&["notify"])).is_err());
        assert!(is_command(&v(&["glassbar", "timer"])) && !is_command(&v(&["glassbar", "--picker"])));
        // A hand-written message with an absurd timer is rejected.
        assert_eq!(from_text("t\nx\n999999999"), None);
    }

    #[test]
    fn progress_parses_several_forms() {
        assert_eq!(parse_progress("0.4"), Some(0.4));
        assert_eq!(parse_progress("0,25"), Some(0.25));
        assert_eq!(parse_progress("40%"), Some(0.4));
        assert_eq!(parse_progress("75 %"), Some(0.75));
        assert_eq!(parse_progress("60"), Some(0.6));
        assert_eq!(parse_progress("150%"), Some(1.0));
        assert_eq!(parse_progress("mucho"), None);
        assert_eq!(parse_progress("NaN"), None);
    }

    #[test]
    fn commands_parse_and_roundtrip_intact() {
        assert_eq!(parse_args(&v(&["--title", "Build", "--progress", "0.4"])), Ok(Command::Progress { title: "Build".into(), progress: Some(0.4) }));
        assert_eq!(parse_args(&v(&["--titulo", "Copia", "--hecho"])), Ok(Command::End { title: "Copia".into(), ok: true }));
        assert_eq!(parse_args(&v(&["-t", "Tests", "--failed"])), Ok(Command::End { title: "Tests".into(), ok: false }));
        assert_eq!(parse_args(&v(&["--clear"])), Ok(Command::Remove));
        assert_eq!(parse_args(&v(&[])), Ok(Command::Progress { title: "Actividad".into(), progress: None }));
        assert!(parse_args(&v(&["--progress"])).is_err());
        assert!(parse_args(&v(&["--raro"])).is_err());
        assert_eq!(parse_args(&v(&["--title", "Copia", "de", "seguridad"])), Ok(Command::Progress { title: "Copia de seguridad".into(), progress: None }));
        // No newlines and no endless titles.
        let long = "x".repeat(200);
        let Ok(Command::Progress { title, .. }) = parse_args(&v(&["--title", &format!("a\nb{long}")])) else { panic!() };
        assert!(!title.contains('\n') && title.chars().count() == MAX_TITLE);
        for o in [Command::Progress { title: "Build".into(), progress: Some(0.5) }, Command::Progress { title: "Sync".into(), progress: None },
                  Command::End { title: "Build".into(), ok: false }, Command::Remove] {
            assert_eq!(from_text(&to_text(&o)), Some(o));
        }
        assert_eq!(parse_agent(&v(&["--name", "claude", "--event", "input"])), Ok((0, true)));
        assert_eq!(parse_agent(&v(&["--name", "Codex", "--event", "done", "{\"type\":\"agent-turn-complete\"}"])), Ok((1, false)));
        assert!(parse_agent(&v(&["--event", "done"])).is_err() && parse_agent(&v(&["--name", "otro"])).is_err());
        for o in [Command::Agent { ia: 2, permit: true, hwnd: 0x1234 }, Command::Agent { ia: 0, permit: false, hwnd: 0 }] { assert_eq!(from_text(&to_text(&o)), Some(o)); }
        assert!(is_command(&v(&["glassbar.exe", "agent"])));
        assert!(is_command(&v(&["glassbar.exe", "activity"])) && !is_command(&v(&["glassbar.exe", "--nota"])));
    }
}
