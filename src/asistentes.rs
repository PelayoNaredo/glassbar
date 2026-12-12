//! Asistentes de IA en la barra: Claude, Codex, Gemini y OpenCode. Cada uno solo se ve mientras está
//! abierto (su app o su CLI en marcha); si no está instalado o está cerrado, no ocupa sitio.
//!
//! - Qué está abierto: cada pocos segundos se miran los procesos. Las apps y los CLI nativos se reconocen
//!   por su exe; los que corren en Node o Bun, por su línea de órdenes.
//! - Codex: su uso real (la ventana semanal y la de 5 h) sale de sus propias sesiones
//!   (`~/.codex/sessions/AAAA/MM/DD/rollout-*.jsonl`, los eventos `token_count` con `rate_limits`).
//! - OpenCode: no tiene cuota propia (depende del proveedor); enseña los tokens de hoy, que da su CLI
//!   (`opencode-cli stats --days 0 --json`, en segundo plano y como mucho cada 10 minutos).
//! - Gemini: no guarda su cuota en el equipo, así que solo el icono.
//!
//! El clic trae al frente su ventana, o la de la terminal en la que corre el CLI.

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

// ---------------------------------------------------------------- qué proceso es cuál (puro)
/// ¿De qué asistente es este proceso? `exe`: ruta completa; `cmd`: su línea de órdenes (solo hace falta
/// para Node y Bun, que pueden estar corriendo cualquier cosa).
pub fn clasificar(exe: &str, cmd: &str) -> Option<Ia> {
    let exe = exe.replace('/', "\\").to_lowercase();
    let name = exe.rsplit('\\').next().unwrap_or(&exe);
    match name {
        "claude.exe" => return Some(Ia::Claude),
        "codex.exe" => return Some(Ia::Codex),
        "gemini.exe" => return Some(Ia::Gemini),
        // (su servicio de fondo no es tenerlo abierto)
        "opencode.exe" | "opencode-cli.exe" => return (!es_servicio(cmd)).then_some(Ia::OpenCode),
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

// ---------------------------------------------------------------- límites de Codex (puro)
/// Uso de una ventana de Codex: porcentaje gastado, duración (minutos) y cuándo se reinicia (Unix, si se sabe).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ventana { pub pct: f32, pub minutos: u32, pub reinicio: Option<u64> }

/// El objeto `{…}` que sigue a `"clave":` (o None si no hay o es `null`).
fn objeto<'a>(s: &'a str, clave: &str) -> Option<&'a str> {
    let k = format!("\"{clave}\"");
    let mut rest = &s[s.find(&k)? + k.len()..];
    rest = rest.trim_start().strip_prefix(':')?.trim_start();
    if !rest.starts_with('{') { return None; }
    let b = rest.as_bytes();
    let (mut prof, mut en_cadena, mut i) = (0i32, false, 0usize);
    while i < b.len() {
        let c = b[i];
        if en_cadena { if c == b'\\' { i += 1; } else if c == b'"' { en_cadena = false; } }
        else {
            match c {
                b'"' => en_cadena = true,
                b'{' => prof += 1,
                b'}' => { prof -= 1; if prof == 0 { return Some(&rest[..=i]); } }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

/// Número que sigue a `"clave":` (admite espacios).
fn numero(s: &str, clave: &str) -> Option<f64> {
    let k = format!("\"{clave}\"");
    let rest = s[s.find(&k)? + k.len()..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == 'E' || c == '+')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn ventana(obj: &str, ahora_archivo: u64) -> Option<Ventana> {
    let pct = numero(obj, "used_percent")? as f32;
    let minutos = numero(obj, "window_minutes").unwrap_or(0.0) as u32;
    let reinicio = numero(obj, "resets_at").map(|v| v as u64)
        .or_else(|| numero(obj, "resets_in_seconds").map(|v| ahora_archivo + v as u64));
    Some(Ventana { pct: pct.clamp(0.0, 100.0), minutos, reinicio })
}

/// Los últimos límites que apuntó Codex en una sesión: (semanal, 5 h). `cuando`: hora (Unix) del archivo,
/// para los `resets_in_seconds` relativos de versiones viejas.
pub fn limites(texto: &str, cuando: u64) -> Option<(Option<Ventana>, Option<Ventana>)> {
    let mut fin = texto.len();
    while let Some(p) = texto[..fin].rfind("\"rate_limits\"") {
        let s = &texto[p..];
        if let Some(rl) = objeto(s, "rate_limits") {
            let vs: Vec<Ventana> = ["primary", "secondary"].iter().filter_map(|k| objeto(rl, k).and_then(|o| ventana(o, cuando))).collect();
            if !vs.is_empty() {
                // La de 7 días es la semanal; la otra, la de 5 h (si no dice duración: primary = 5 h)
                let semana = vs.iter().copied().find(|v| v.minutos >= 24 * 60);
                let corta = vs.iter().copied().find(|v| v.minutos > 0 && v.minutos < 24 * 60)
                    .or_else(|| if vs.len() == 1 && semana.is_none() { Some(vs[0]) } else { None });
                return Some((semana, corta));
            }
        }
        fin = p;
    }
    None
}

/// Tokens de hoy en la salida JSON de `opencode stats` (entrada + salida + razonamiento).
pub fn tokens_opencode(json: &str) -> Option<u64> {
    let t = objeto(json, "tokens")?;
    Some(["input", "output", "reasoning"].iter().map(|k| numero(t, k).unwrap_or(0.0).max(0.0) as u64).sum())
}

/// 950 → «950»; 12 400 → «12k»; 1 340 000 → «1,3M» (con la coma o el punto del idioma).
pub fn compacto(n: u64) -> String {
    let dec = |x: f64| { let s = format!("{x:.1}"); let s = s.trim_end_matches(".0").to_string(); if !crate::i18n::coma() { s } else { s.replace('.', ",") } };
    if n < 1000 { n.to_string() } else if n < 1_000_000 { format!("{}k", (n as f64 / 1000.0).round() as u64) } else { format!("{}M", dec(n as f64 / 1_000_000.0)) }
}


// ---------------------------------------------------------------- opciones (Configuración → Barra de menús)
/// Qué cifra va junto a Codex.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CodexCifra { Semana, CincoHoras, Nada }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Opciones {
    /// El % semanal junto a Claude
    pub claude_uso: bool,
    pub codex: CodexCifra,
    /// Los tokens de hoy junto a OpenCode (su CLI tarda unos segundos: sin esto, no se lanza nunca)
    pub opencode_tokens: bool,
    /// Avisos en la isla al cruzar el 50, 75 y 90 % (Claude y Codex)
    pub avisos: bool,
}

/// Opciones en un byte (para leerlas en cada fotograma sin tocar el disco): bit 7 = leídas.
static OPC: AtomicU8 = AtomicU8::new(0);

fn a_byte(o: Opciones) -> u8 {
    0x80 | o.claude_uso as u8 | (o.opencode_tokens as u8) << 1 | (o.avisos as u8) << 2
        | (match o.codex { CodexCifra::Semana => 0, CodexCifra::CincoHoras => 1, CodexCifra::Nada => 2 }) << 3
}

pub fn opciones() -> Opciones {
    let mut b = OPC.load(Ordering::Relaxed);
    if b & 0x80 == 0 {
        let no = |k: &str| crate::sys::config_value(k).is_some_and(|v| v.trim().eq_ignore_ascii_case("no"));
        let codex = match crate::sys::config_value("ia_codex_cifra").as_deref().map(str::trim) {
            Some("5h") => CodexCifra::CincoHoras, Some("nada") => CodexCifra::Nada, _ => CodexCifra::Semana,
        };
        b = a_byte(Opciones { claude_uso: !no("ia_claude_uso"), codex, opencode_tokens: !no("ia_opencode_tokens"), avisos: !no("ia_avisos_uso") });
        OPC.store(b, Ordering::Relaxed);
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
    OPC.store(a_byte(o), Ordering::Relaxed);
    // Recién encendidos los tokens: que se lean ya
    PEDIR_OPENCODE.store(true, Ordering::Relaxed);
    crate::repaint_bar();
}

static PEDIR_OPENCODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Algún asistente se enseña en la barra? (si no, no se vigila nada)
fn alguno_en_la_barra() -> bool {
    use crate::baritems::Item;
    let l = crate::baritems::layout();
    [Item::Claude, Item::Codex, Item::Gemini, Item::OpenCode].iter().any(|i| l.shown(*i))
}
fn en_la_barra(ia: Ia) -> bool {
    use crate::baritems::Item;
    crate::baritems::layout().shown(match ia { Ia::Claude => Item::Claude, Ia::Codex => Item::Codex, Ia::Gemini => Item::Gemini, Ia::OpenCode => Item::OpenCode })
}

// ---------------------------------------------------------------- estado
static ABIERTOS: AtomicU8 = AtomicU8::new(0);
/// Procesos de cada asistente en la última vuelta (para el clic).
static PROCS: Mutex<Vec<(Ia, u32)>> = Mutex::new(Vec::new());
/// Codex: (semanal, 5 h) y cuándo se leyó.
static CODEX: Mutex<Option<(Option<Ventana>, Option<Ventana>)>> = Mutex::new(None);
/// OpenCode: tokens de hoy.
static OPENCODE: Mutex<Option<u64>> = Mutex::new(None);

pub fn abierto(ia: Ia) -> bool { ABIERTOS.load(Ordering::Relaxed) & ia.bit() != 0 }

fn ahora() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Uso semanal de Codex (o el de 5 h si no hay semanal), si la ventana no se ha reiniciado ya.
/// (Con «5 horas» en Configuración, el de la ventana corta.) None si no hay dato o ya se reinició.
pub fn uso_codex() -> Option<f32> {
    let (s, c) = (*CODEX.lock().unwrap())?;
    let vale = |v: Ventana| if v.reinicio.is_some_and(|r| r < ahora()) { Some(0.0) } else { Some(v.pct) };
    match opciones().codex {
        CodexCifra::CincoHoras => c.and_then(vale).or_else(|| s.and_then(vale)),
        _ => s.and_then(vale).or_else(|| c.and_then(vale)),
    }
}

/// Texto pegado al icono: el % de Codex o los tokens de hoy de OpenCode (según Configuración).
pub fn texto(ia: Ia) -> Option<String> {
    let o = opciones();
    match ia {
        Ia::Codex if o.codex != CodexCifra::Nada => uso_codex().map(|p| format!("{}%", p.round() as i32)),
        Ia::OpenCode if o.opencode_tokens => OPENCODE.lock().unwrap().filter(|n| *n > 0).map(compacto),
        _ => None,
    }
}

// ---------------------------------------------------------------- procesos
/// Línea de órdenes de otro proceso (`ProcessCommandLineInformation`, sin necesitar más permisos que
/// los de consulta limitada).
fn linea_de_ordenes(pid: u32) -> Option<String> {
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
        // El texto va dentro del mismo búfer, justo detrás
        let ini = us.buf as usize;
        let (b0, b1) = (buf.as_ptr() as usize, buf.as_ptr() as usize + buf.len());
        if ini < b0 || ini + n * 2 > b1 { return None; }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(us.buf, n)))
    }
}

/// ¿Hay un servicio de OpenCode en marcha (`opencode-cli serve`, el que arranca su app)? Si lo hay, sus
/// estadísticas se le piden a él (rápido); si no, se calculan aparte (`--standalone`), sin dejar otro.
static SERVICIO_OPENCODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Una vuelta por los procesos: los de cada asistente. `cache`: lo ya clasificado por pid (y nombre), para
/// no volver a leer rutas ni líneas de órdenes de procesos ya vistos; se queda solo con los que siguen vivos.
fn escanear(cache: &mut HashMap<u32, (String, Option<Ia>)>) -> Vec<(Ia, u32)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let yo = std::process::id();
    let mut ias = Vec::new();
    let mut vivos: Vec<u32> = Vec::with_capacity(32);
    let mut servicio = false;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return ias };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let (pid, ppid) = (e.th32ProcessID, e.th32ParentProcessID);
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            // Descarte barato antes de crear ningún texto: solo nombres cortos que empiecen como los que interesan
            let c0 = e.szExeFile[0] | 0x20;
            let quiza = n <= 16 && matches!(c0, 0x63 /* c */ | 0x67 /* g */ | 0x6F /* o */ | 0x6E /* n */ | 0x62 /* b */);
            // Lo que lanza la propia Glassbar (las estadísticas de OpenCode) no cuenta
            if quiza && ppid != yo && pid != yo {
                let name = String::from_utf16_lossy(&e.szExeFile[..n]).to_lowercase();
                if matches!(name.as_str(), "claude.exe" | "codex.exe" | "gemini.exe" | "opencode.exe" | "opencode-cli.exe" | "node.exe" | "bun.exe") {
                    vivos.push(pid);
                    let ia = match cache.get(&pid) {
                        Some((nm, ia)) if *nm == name => *ia,
                        _ => {
                            let exe = crate::sys::process_path(pid).unwrap_or_else(|| name.clone());
                            let cmd = if matches!(name.as_str(), "claude.exe" | "codex.exe" | "gemini.exe") { String::new() } else { linea_de_ordenes(pid).unwrap_or_default() };
                            let ia = clasificar(&exe, &cmd);
                            cache.insert(pid, (name.clone(), ia));
                            ia
                        }
                    };
                    if ia.is_none() && name.starts_with("opencode") { servicio = true; }
                    if let Some(ia) = ia { ias.push((ia, pid)); }
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    cache.retain(|p, _| vivos.contains(p));
    SERVICIO_OPENCODE.store(servicio, Ordering::Relaxed);
    ias
}

/// `opencode serve …`: el servicio de fondo, no la app ni la terminal.
fn es_servicio(cmd: &str) -> bool { cmd.split_whitespace().any(|a| a.trim_matches('"') == "serve") }

/// Padre de cada proceso (una foto nueva: solo hace falta al hacer clic).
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

/// Ruta del exe de un proceso.
fn exe_de(pid: u32) -> Option<String> { crate::sys::process_path(pid) }

// ---------------------------------------------------------------- Codex
fn codex_home() -> PathBuf {
    std::env::var_os("CODEX_HOME").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".codex"))
}

/// Subcarpetas con nombre de número, de mayor a menor (años, meses, días).
fn numericas(d: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(u32, PathBuf)> = std::fs::read_dir(d).into_iter().flatten().flatten()
        .filter_map(|e| { let n = e.file_name().to_string_lossy().parse::<u32>().ok()?; e.file_type().ok()?.is_dir().then(|| (n, e.path())) })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

/// La sesión de Codex escrita más recientemente (mira los 3 días más nuevos que haya).
fn ultima_sesion() -> Option<(PathBuf, SystemTime)> {
    let raiz = codex_home().join("sessions");
    let mut dias = Vec::new();
    'fuera: for y in numericas(&raiz) {
        for m in numericas(&y) {
            for d in numericas(&m) { dias.push(d); if dias.len() >= 3 { break 'fuera; } }
        }
    }
    dias.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".jsonl"))
        .filter_map(|e| Some((e.path(), e.metadata().ok()?.modified().ok()?)))
        .max_by_key(|x| x.1)
}

/// El final de un archivo (los últimos `n` bytes, desde un salto de línea).
fn cola(p: &Path, n: u64) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(p).ok()?;
    let len = f.metadata().ok()?.len();
    let ini = len.saturating_sub(n);
    f.seek(SeekFrom::Start(ini)).ok()?;
    let mut b = Vec::new();
    f.read_to_end(&mut b).ok()?;
    let s = String::from_utf8_lossy(&b).into_owned();
    Some(if ini > 0 { s.split_once('\n').map(|x| x.1.to_string()).unwrap_or_default() } else { s })
}

/// Busca en las sesiones más nuevas los últimos límites de Codex (de la última que los tenga).
fn leer_codex() -> Option<(Option<Ventana>, Option<Ventana>)> {
    let (p, m) = ultima_sesion()?;
    let cuando = m.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    limites(&cola(&p, 1 << 20)?, cuando)
}

// ---------------------------------------------------------------- OpenCode
/// El CLI de OpenCode: el del proceso abierto, o el que trae la app de escritorio dentro.
fn opencode_cli(pids: &[u32]) -> Option<PathBuf> {
    for pid in pids {
        let Some(exe) = exe_de(*pid) else { continue };
        let p = PathBuf::from(&exe);
        let name = p.file_name()?.to_string_lossy().to_lowercase();
        if name == "opencode-cli.exe" || name == "opencode.exe" { return Some(p); }
        let dentro = p.parent()?.join("resources").join("opencode-cli.exe");
        if dentro.is_file() { return Some(dentro); }
    }
    None
}

/// parte: calcularlas sin servicio (--standalone; tarda más, pero no deja ninguno en marcha).
fn leer_opencode(cli: &Path, aparte: bool) -> Option<u64> {
    use std::os::windows::process::CommandExt;
    let mut c = std::process::Command::new(cli)
        .args(["stats", "--days", "0", "--json"])
        .args(if aparte { &["--standalone"][..] } else { &[][..] })
        .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */ | 0x0000_4000 /* BELOW_NORMAL_PRIORITY_CLASS */)
        .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null())
        .spawn().ok()?;
    let mut out = c.stdout.take()?;
    let lector = std::thread::spawn(move || { let mut s = String::new(); let _ = std::io::Read::read_to_string(&mut out, &mut s); s });
    let t0 = Instant::now();
    loop {
        if c.try_wait().ok()?.is_some() { break; }
        if t0.elapsed() > Duration::from_secs(60) { let _ = c.kill(); let _ = c.wait(); return None; }
        std::thread::sleep(Duration::from_millis(200));
    }
    tokens_opencode(&lector.join().ok()?)
}

// ---------------------------------------------------------------- hilo
/// Leyendo los tokens de OpenCode ahora mismo (en su propio hilo: tarda unos segundos).
static OPENCODE_OCUPADO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Vigila qué asistentes están abiertos y lee sus datos. Avisa a la barra cuando algo cambia.
///
/// Coste: una foto de los procesos cada 4 s (solo se lee la ruta o la línea de órdenes de los procesos
/// nuevos con nombre de asistente, Node o Bun); nada en absoluto si ningún asistente está en la barra.
/// Las sesiones de Codex se miran cada 12 s y solo con Codex abierto y a la vista; el CLI de OpenCode,
/// cada 10 minutos y solo con OpenCode abierto, a la vista y con «Tokens de hoy» encendido.
pub fn empezar() {
    std::thread::spawn(|| {
        let mut ultimo_codex: Option<SystemTime> = None;
        let mut ultimo_opencode: Option<Instant> = None;
        let mut cache: HashMap<u32, (String, Option<Ia>)> = HashMap::new();
        let mut vuelta = 0u32;
        loop {
            if !alguno_en_la_barra() {
                if ABIERTOS.swap(0, Ordering::Relaxed) != 0 { crate::repaint_bar(); }
                cache.clear();
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            vuelta = vuelta.wrapping_add(1);
            let ias = escanear(&mut cache);
            let mut bits = 0u8;
            for (ia, _) in &ias { bits |= ia.bit(); }
            let mut cambio = ABIERTOS.swap(bits, Ordering::Relaxed) != bits;
            let pids_opencode: Vec<u32> = ias.iter().filter(|x| x.0 == Ia::OpenCode).map(|x| x.1).collect();
            *PROCS.lock().unwrap() = ias;
            let o = opciones();

            // Codex: se relee cuando su sesión más nueva cambia (recién abierto, enseguida)
            let codex = bits & Ia::Codex.bit() != 0 && en_la_barra(Ia::Codex);
            if codex && (vuelta % 3 == 0 || cambio) {
                let m = ultima_sesion().map(|x| x.1);
                if m.is_some() && m != ultimo_codex {
                    ultimo_codex = m;
                    let antes = uso_codex();
                    if let Some(nuevo) = leer_codex() {
                        *CODEX.lock().unwrap() = Some(nuevo);
                        cambio = true;
                        // Al cruzar el 50, 75 o 90 %, la isla lo avisa (como con Claude)
                        if o.avisos && o.codex != CodexCifra::Nada {
                            if let (Some(a), Some(n)) = (antes, uso_codex()) {
                                if [90.0f32, 75.0, 50.0].into_iter().any(|t| a < t && n >= t) {
                                    crate::live::show(crate::live::Hud::Codex(n.round() as u8), 3500);
                                }
                            }
                        }
                    }
                }
            }
            // OpenCode: tokens de hoy al abrirlo (o al encender la opción) y luego cada 10 minutos
            let opencode = bits & Ia::OpenCode.bit() != 0 && en_la_barra(Ia::OpenCode) && o.opencode_tokens;
            if opencode {
                let pedido = PEDIR_OPENCODE.swap(false, Ordering::Relaxed);
                if (pedido || ultimo_opencode.is_none_or(|t| t.elapsed() > Duration::from_secs(600)))
                    && !OPENCODE_OCUPADO.swap(true, Ordering::Relaxed) {
                    ultimo_opencode = Some(Instant::now());
                    std::thread::spawn(move || {
                        let aparte = !SERVICIO_OPENCODE.load(Ordering::Relaxed);
                        if let Some(n) = opencode_cli(&pids_opencode).and_then(|c| leer_opencode(&c, aparte)) {
                            let mut g = OPENCODE.lock().unwrap();
                            if *g != Some(n) { *g = Some(n); drop(g); crate::repaint_bar(); }
                        }
                        OPENCODE_OCUPADO.store(false, Ordering::Relaxed);
                    });
                }
            } else if bits & Ia::OpenCode.bit() == 0 { ultimo_opencode = None; }
            if cambio { crate::repaint_bar(); }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}

// ---------------------------------------------------------------- clic
/// Trae al frente el asistente: su ventana, o la de la terminal (o el editor) donde corre el CLI.
/// true si encontró dónde.
pub fn traer(ia: Ia) -> bool {
    let ias = PROCS.lock().unwrap().clone();
    let padre = padres();
    let pids: Vec<u32> = ias.into_iter().filter(|x| x.0 == ia).map(|x| x.1).collect();
    // Primero, uno que tenga ventana propia (las apps); luego, subiendo por los padres (las terminales)
    for pid in &pids {
        if let Some(h) = crate::sys::windows_of(*pid).into_iter().next() { crate::sys::activate(h); return true; }
    }
    for pid in &pids {
        let mut p = *pid;
        for _ in 0..10 {
            let Some(&pp) = padre.get(&p) else { break };
            if pp == 0 || pp == p { break; }
            if let Some(h) = crate::sys::windows_of(pp).into_iter().next() { crate::sys::activate(h); return true; }
            p = pp;
        }
    }
    false
}

// ---------------------------------------------------------------- logotipos
/// Una pieza de un logotipo: su trazado, si se rellena o se perfila (grosor) y su opacidad.
pub struct Pieza { pub geo: windows::Win32::Graphics::Direct2D::ID2D1PathGeometry, pub trazo: Option<f32>, pub alfa: f32 }

/// Logotipos dibujados sencillos en una caja de 127 × 125 centrada en (63,5; 62,5), como el de Claude.
pub fn logo(f: &windows::Win32::Graphics::Direct2D::ID2D1Factory, ia: Ia) -> Vec<Pieza> {
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows_numerics::Vector2;
    let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
    let (cx, cy) = (63.5f32, 62.5f32);
    let mut out = Vec::new();
    unsafe {
        let mut pieza = |trazo: Option<f32>, alfa: f32, dibujo: &dyn Fn(&ID2D1GeometrySink)| {
            let Ok(geo) = f.CreatePathGeometry() else { return };
            let Ok(s) = geo.Open() else { return };
            s.SetFillMode(D2D1_FILL_MODE_WINDING);
            dibujo(&s);
            if s.Close().is_ok() { out.push(Pieza { geo, trazo, alfa }); }
        };
        match ia {
            Ia::Claude => {}
            // Gemini: la estrella de cuatro puntas de lados curvos
            Ia::Gemini => pieza(None, 1.0, &|s| {
                let r = 60.0;
                let pts = [v(cx, cy - r), v(cx + r, cy), v(cx, cy + r), v(cx - r, cy)];
                s.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
                for i in 0..4 {
                    let q = D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(cx, cy), point2: pts[(i + 1) % 4] };
                    s.AddQuadraticBezier(&q);
                }
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
            }),
            // OpenCode: el bloque con marco y la mitad de abajo rellena (más tenue)
            Ia::OpenCode => {
                pieza(None, 1.0, &|s| {
                    let (x0, y0, x1, y1, g) = (22.0, 6.0, 105.0, 119.0, 16.0);
                    s.BeginFigure(v(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x1, y0), v(x1, y1), v(x0, y1)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    // El hueco, al revés (con WINDING se resta)
                    s.BeginFigure(v(x0 + g, y0 + g), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x0 + g, y1 - g), v(x1 - g, y1 - g), v(x1 - g, y0 + g)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                });
                pieza(None, 0.5, &|s| {
                    let (x0, y0, x1, y1) = (38.0, 62.0, 89.0, 103.0);
                    s.BeginFigure(v(x0, y0), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLines(&[v(x1, y0), v(x1, y1), v(x0, y1)]);
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                });
            }
            // Codex: la flor de seis eslabones de OpenAI, a trazo
            Ia::Codex => pieza(Some(9.0), 1.0, &|s| {
                for k in 0..6 {
                    let a = k as f32 * std::f32::consts::PI / 3.0;
                    let (ca, sa) = (a.cos(), a.sin());
                    // Cada eslabón: una cápsula alargada, apartada del centro y girada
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
    fn reconoce_los_procesos() {
        assert_eq!(clasificar(r"C:\Users\a\AppData\Local\AnthropicClaude\app-1.0\claude.exe", ""), Some(Ia::Claude));
        assert_eq!(clasificar(r"C:\x\node.exe", r#""node" "C:\Users\a\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js""#), Some(Ia::Claude));
        assert_eq!(clasificar(r"C:\x\node_modules\@openai\codex\vendor\x86_64-pc-windows-msvc\codex\codex.exe", ""), Some(Ia::Codex));
        assert_eq!(clasificar(r"C:\x\node.exe", "node C:/Users/a/AppData/Roaming/npm/node_modules/@google/gemini-cli/dist/index.js"), Some(Ia::Gemini));
        assert_eq!(clasificar(r"C:\x\@opencode-aidesktop\OpenCode.exe", ""), Some(Ia::OpenCode));
        assert_eq!(clasificar(r"C:\x\resources\opencode-cli.exe", ""), Some(Ia::OpenCode));
        // Node con otra cosa, u otro programa cualquiera: nada
        assert_eq!(clasificar(r"C:\x\node.exe", r"node C:\proyecto\server.js"), None);
        assert_eq!(clasificar(r"C:\x\code.exe", "code --claude-code"), None);
    }

    #[test]
    fn limites_de_codex() {
        let viejo = r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":10.0,"window_minutes":300,"resets_at":2000000000},"secondary":{"used_percent":20.0,"window_minutes":10080,"resets_at":2000000000}}}}"#;
        let nuevo = r#"{"timestamp":"t","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":5}},"rate_limits":{"primary":{"used_percent":33.5,"window_minutes":300,"resets_in_seconds":600},"secondary":{"used_percent":61.0,"window_minutes":10080,"resets_in_seconds":3600}}}}"#;
        let nulo = r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":null}}"#;
        let t = format!("{viejo}\n{nuevo}\n{nulo}\n");
        let (s, c) = limites(&t, 1000).unwrap();
        // El último con datos (el null del final no cuenta)
        assert_eq!(s.unwrap().pct, 61.0);
        assert_eq!(s.unwrap().reinicio, Some(4600));
        assert_eq!(c.unwrap().pct, 33.5);
        assert!(limites("nada que ver", 0).is_none());
        // Con espacios, como el JSON formateado
        let (s, _) = limites(r#"{"rate_limits": {"secondary": {"used_percent": 7, "window_minutes": 10080}}}"#, 0).unwrap();
        assert_eq!(s.unwrap().pct, 7.0);
    }

    /// Coste real: `cargo test -- --ignored coste_escaneo --nocapture`
    #[test]
    #[ignore]
    fn coste_escaneo() {
        let mut cache = HashMap::new();
        let t = Instant::now();
        let ias = escanear(&mut cache);
        let primera = t.elapsed();
        let t = Instant::now();
        for _ in 0..20 { escanear(&mut cache); }
        println!("asistentes: {:?}, servicio de OpenCode: {}, primera: {:?}, siguientes: {:?} c/u", ias, SERVICIO_OPENCODE.load(Ordering::Relaxed), primera, t.elapsed() / 20);
    }

    #[test]
    fn tokens_y_cifras() {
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
