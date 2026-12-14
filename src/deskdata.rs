//! Desktop widget data, each source on its own thread: system (every second), drives and recycle bin,
//! projects (git folders and GitHub repos via `gh`) and the YouTube Music queue.

use super::*;
use std::os::windows::process::CommandExt;
use std::sync::atomic::AtomicBool;

const NO_WINDOW: u32 = 0x0800_0000;
pub const HIST: usize = 60;

#[derive(Clone, Default)]
pub struct SysData {
    pub cpu: Vec<f32>,
    pub ram: Vec<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    /// Download and upload bytes per second
    pub down: Vec<f32>,
    pub up: Vec<f32>,
    /// Top CPU apps: (name, %)
    pub top: Vec<(String, f32)>,
    pub uptime: u64,
    /// When the last sample arrived (to scroll the graph smoothly)
    pub at: Option<Instant>,
}
pub static SYS: Mutex<Option<SysData>> = Mutex::new(None);

#[derive(Clone)]
pub struct Drive { pub root: String, pub label: String, pub total: u64, pub free: u64 }
#[derive(Clone, Default)]
pub struct StoreData { pub drives: Vec<Drive>, pub bin_size: u64, pub bin_items: u64, pub bin_big: Vec<(String, u64)> }
pub static STORE: Mutex<Option<StoreData>> = Mutex::new(None);
pub static STORE_NOW: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
pub struct Repo { pub name: String, pub path: String, pub branch: String, pub dirty: Option<usize>, pub lang: &'static str, pub color: [f32; 3], pub modified: u64, pub remote: Option<String> }
#[derive(Clone)]
pub struct GhRepo { pub name: String, pub private: bool, pub stars: u32, pub pushed: u64, pub url: String, pub lang: String, pub color: [f32; 3] }
#[derive(Clone, Default)]
pub struct Projects { pub local: Vec<Repo>, pub gh: Vec<GhRepo>, pub gh_ok: Option<bool>, pub scanned: bool }
pub static PROJ: Mutex<Projects> = Mutex::new(Projects { local: Vec::new(), gh: Vec::new(), gh_ok: None, scanned: false });

/// Queue entries as YouTube Music shows them: (title, artists, duration "m:ss").
#[derive(Clone)]
pub struct QItem { pub title: String, pub artists: String, pub dur: String }
pub static QUEUE: Mutex<Vec<QItem>> = Mutex::new(Vec::new());
/// Queue entry the widget asked to play (handled by the queue thread).
pub static PLAY_REQ: Mutex<Option<String>> = Mutex::new(None);

static STARTED: AtomicBool = AtomicBool::new(false);
/// Is any widget visible? (set by the UI). While covered, threads only do the cheap work.
pub static VISIBLE: AtomicBool = AtomicBool::new(true);

/// Data sources, each fed by its own thread.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Src { Sys = 0, Store = 1, Proj = 2, Queue = 3 }

/// Which sources the placed widgets read. A thread whose source nobody reads sleeps blocked.
static NEED: [AtomicBool; 4] = [const { AtomicBool::new(false) }; 4];
static WAKE: (Mutex<()>, std::sync::Condvar) = (Mutex::new(()), std::sync::Condvar::new());

/// Sources read by a set of placed widgets.
pub fn needs_of(kinds: &[desk::Kind]) -> [bool; 4] {
    use desk::Kind::*;
    let has = |k: desk::Kind| kinds.contains(&k);
    // The System widgets also show the main disk (from the storage data)
    [has(System), has(System) || has(Storage), has(Projects), has(Music)]
}

/// Sets what the placed widgets need and wakes threads that became needed.
pub fn set_needs(n: [bool; 4]) {
    let mut woke = false;
    for (a, v) in NEED.iter().zip(n) { if !a.swap(v, Ordering::SeqCst) && v { woke = true; } }
    if woke { let _g = WAKE.0.lock().unwrap(); WAKE.1.notify_all(); }
    // A stale queue would keep naming the player "YouTube Music"
    if !n[Src::Queue as usize] && !sys::demo() { QUEUE.lock().unwrap().clear(); }
}

pub fn needed(s: Src) -> bool { NEED[s as usize].load(Ordering::SeqCst) }

/// Blocks until a placed widget reads `s`. Returns true if it had to wait.
fn wait_needed(s: Src) -> bool {
    if needed(s) { return false; }
    let mut g = WAKE.0.lock().unwrap();
    while !needed(s) { g = WAKE.1.wait(g).unwrap(); }
    true
}

pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(sys_thread);
    std::thread::spawn(store_thread);
    std::thread::spawn(proj_thread);
    std::thread::spawn(queue_thread);
}

pub static YTM_OPEN: AtomicBool = AtomicBool::new(false);
/// Is there a YouTube Music window? (set by the queue thread)
pub fn ytm_open() -> bool { if needed(Src::Queue) || sys::demo() { YTM_OPEN.load(Ordering::Relaxed) } else { ytm_window().is_some() } }

/// YouTube Music window: the installed app or a browser tab.
fn ytm_window() -> Option<HWND> {
    sys::app_windows().into_iter().find(|h| {
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(*h, &mut buf) } as usize;
        String::from_utf16_lossy(&buf[..n]).contains("YouTube Music")
    })
}

/// Reads the queue via UI Automation. Each entry shows up as title (text), artists (group) and
/// duration "m:ss" (text), so the list is split on durations.
fn read_queue(uia: &windows::Win32::UI::Accessibility::IUIAutomation, h: HWND) -> Option<Vec<QItem>> {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let root = uia.ElementFromHandle(h).ok()?;
        let cond = uia.CreateTrueCondition().ok()?;
        let cr = uia.CreateCacheRequest().ok()?;
        cr.AddProperty(UIA_NamePropertyId).ok()?;
        cr.AddProperty(UIA_ControlTypePropertyId).ok()?;
        let all = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cr).ok()?;
        let n = all.Length().ok()?;
        let mut els: Vec<(i32, String)> = Vec::with_capacity(n as usize);
        for i in 0..n {
            let Ok(e) = all.GetElement(i) else { continue };
            let name = e.CachedName().map(|b| b.to_string()).unwrap_or_default();
            let ty = e.CachedControlType().map(|t| t.0).unwrap_or(0);
            els.push((ty, name));
        }
        let is_dur = |s: &str| { let b = s.as_bytes(); (b.len() == 4 || b.len() == 5) && s.contains(':') && s.chars().all(|c| c.is_ascii_digit() || c == ':') };
        let mut out = Vec::new();
        let mut start = 0usize;
        for (i, (ty, name)) in els.iter().enumerate() {
            if *ty != UIA_TextControlTypeId.0 || !is_dur(name) { continue; }
            let seg = &els[start..i];
            start = i + 1;
            // Title: the text right after the entry's "Reproducir…" button (skips labels like "Reproduciendo de");
            // without a button, the first text
            let after_btn = (1..seg.len()).find(|&j| seg[j].0 == UIA_TextControlTypeId.0 && !seg[j].1.trim().is_empty() && seg[j - 1].0 == UIA_ButtonControlTypeId.0);
            let Some(ti) = after_btn.or_else(|| seg.iter().position(|(t, n)| *t == UIA_TextControlTypeId.0 && !n.trim().is_empty())) else { continue };
            let title = seg[ti].1.clone();
            // Artists: texts after the title up to the entry's menu, skipping labels like "Contenido explícito"
            // and the spoken-out duration
            let mut artists = String::new();
            for (t, n) in &seg[ti + 1..] {
                let l = n.to_lowercase();
                if l.contains("menú de acciones") || l.contains("action menu") { break; }
                if *t != UIA_TextControlTypeId.0 || n.is_empty() { continue; }
                if l.contains("contenido explícito") || l.contains("explicit") || l.contains("minuto") || l.contains("segundo") { continue; }
                artists.push_str(n);
            }
            let artists = artists.trim().to_string();
            if title.chars().count() > 120 { continue; }
            out.push(QItem { title, artists, dur: name.clone() });
        }
        Some(out)
    }
}

/// Finds the queue's "Reproducir <title>" button and presses it (UIA Invoke pattern).
fn play_in_queue(uia: &windows::Win32::UI::Accessibility::IUIAutomation, h: HWND, title: &str) {
    use windows::Win32::UI::Accessibility::*;
    unsafe {
        let Ok(root) = uia.ElementFromHandle(h) else { return };
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(UIA_ButtonControlTypeId.0)) else { return };
        let Ok(all) = root.FindAll(TreeScope_Descendants, &cond) else { return };
        let want = title.trim().to_lowercase();
        for i in 0..all.Length().unwrap_or(0) {
            let Ok(e) = all.GetElement(i) else { continue };
            let name = e.CurrentName().map(|b| b.to_string()).unwrap_or_default().to_lowercase();
            // "Reproducir X" (or "Play X" with the English UI)
            let Some(rest) = name.strip_prefix("reproducir ").or_else(|| name.strip_prefix("play ")) else { continue };
            if rest.trim() != want { continue; }
            if let Ok(p) = e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) { let _ = p.Invoke(); }
            return;
        }
    }
}

fn queue_thread() {
    use windows::Win32::UI::Accessibility::*;
    if sys::demo() {
        // Fake queue (the demo song and what follows)
        let q = |t: &str, a: &str, d: &str| QItem { title: t.into(), artists: a.into(), dur: d.into() };
        *QUEUE.lock().unwrap() = vec![
            q("Tumblr Girls (feat. Christoph Andersson)", "G-Eazy", "4:01"), q("Midnight City", "M83", "4:03"),
            q("Electric Feel", "MGMT", "3:49"), q("Breezeblocks", "alt-J", "3:47"), q("Sweater Weather", "The Neighbourhood", "4:00"),
        ];
        YTM_OPEN.store(true, Ordering::Relaxed);
        return;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return };
        let mut woke: Option<isize> = None;
        let mut key = String::new();
        let mut last = Instant::now() - Duration::from_secs(60);
        loop {
            std::thread::sleep(Duration::from_millis(250));
            // No Music widget placed: sleep until one is
            if wait_needed(Src::Queue) { last = Instant::now() - Duration::from_secs(60); key.clear(); }
            // Click on a queue entry: press its "Reproducir …" button in YouTube Music
            if let Some(title) = PLAY_REQ.lock().unwrap().take() {
                if let Some(h) = ytm_window() { play_in_queue(&uia, h, &title); last = Instant::now() - Duration::from_secs(60); }
                continue;
            }
            if last.elapsed() < Duration::from_millis(1000) { continue; }
            if !VISIBLE.load(Ordering::Relaxed) { continue; }
            // Don't walk the accessibility tree of a fullscreen app: it's large and would slow it down while
            // it's being watched
            if crate::fullscreen() { continue; }
            let k = MEDIA.lock().unwrap().as_ref().map(|m| format!("{}\u{1}{}", m.title, m.artist)).unwrap_or_default();
            // Every 6 s, or right away if the song changed
            if k == key && last.elapsed() < Duration::from_secs(6) { continue; }
            key = k;
            last = Instant::now();
            let w = ytm_window();
            YTM_OPEN.store(w.is_some(), Ordering::Relaxed);
            let Some(h) = w else { QUEUE.lock().unwrap().clear(); continue };
            if woke != Some(h.0 as isize) {
                // Chromium only builds the page tree once someone asks for it via accessibility; this request
                // wakes it up (even when minimized)
                let mut obj: *mut core::ffi::c_void = std::ptr::null_mut();
                let iid = windows::core::GUID::from_u128(0x618736e0_3c3d_11cf_810c_00aa00389b71);
                let _ = AccessibleObjectFromWindow(h, 0xFFFF_FFFC /* OBJID_CLIENT */, &iid, &mut obj);
                if !obj.is_null() { let _: windows::core::IUnknown = windows::core::Interface::from_raw(obj); }
                woke = Some(h.0 as isize);
                std::thread::sleep(Duration::from_millis(2500));
            }
            if let Some(q) = read_queue(&uia, h) { *QUEUE.lock().unwrap() = q; }
        }
    }
}

fn ft(f: FILETIME) -> u64 { ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64 }

pub(crate) fn sys_times() -> Option<(u64, u64)> {
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).ok()?; }
    Some((ft(i), ft(k) + ft(u)))
}

pub(crate) fn net_bytes() -> (u64, u64) {
    use windows::Win32::NetworkManagement::IpHelper::*;
    let (mut i, mut o) = (0u64, 0u64);
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_ok() && !t.is_null() {
            let tb = &*t;
            for r in std::slice::from_raw_parts(tb.Table.as_ptr(), tb.NumEntries as usize) {
                // Only connected physical adapters (virtual ones would repeat the same traffic)
                if r.InterfaceAndOperStatusFlags._bitfield & 1 == 0 || r.OperStatus.0 != 1 || r.Type == 24 { continue; }
                i += r.InOctets;
                o += r.OutOctets;
            }
            FreeMibTable(t as _);
        }
    }
    (i, o)
}

/// Accumulated CPU time per process (100 ns units), with its name.
fn proc_times() -> HashMap<u32, (String, u64)> {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let pid = e.th32ProcessID;
            if pid > 4 {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                    let (mut c, mut x, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    if GetProcessTimes(h, &mut c, &mut x, &mut k, &mut u).is_ok() {
                        let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                        out.insert(pid, (String::from_utf16_lossy(&e.szExeFile[..n]), ft(k) + ft(u)));
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// "msedgewebview2.exe" → "Msedgewebview2"; a few known names get nicer labels.
fn pretty_exe(exe: &str) -> String {
    let stem = exe.trim_end_matches(".exe").trim_end_matches(".EXE");
    let known = [("msedge", "Edge"), ("chrome", "Chrome"), ("brave", "Brave"), ("firefox", "Firefox"), ("code", "VS Code"), ("explorer", "Explorador"),
        ("claude", "Claude"), ("discord", "Discord"), ("spotify", "Spotify"), ("steam", "Steam"), ("steamwebhelper", "Steam"), ("dwm", "Escritorio (DWM)"),
        ("msmpeng", "Defender"), ("glassbar", "Glassbar"), ("studio64", "Android Studio"), ("java", "Java"), ("node", "Node.js"), ("cargo", "Cargo"), ("rustc", "Rust"),
        ("unity", "Unity"), ("powershell", "PowerShell"), ("pwsh", "PowerShell"), ("windowsterminal", "Terminal"), ("searchhost", "Búsqueda"), ("audiodg", "Audio")];
    let l = stem.to_lowercase();
    if let Some((_, n)) = known.iter().find(|(k, _)| *k == l) { return i18n::t(*n).to_string(); }
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn push(v: &mut Vec<f32>, x: f32) { v.push(x); if v.len() > HIST { v.remove(0); } }

fn sys_thread() {
    use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut d = SysData::default();
    if sys::demo() {
        // A minute of fake history so the graph isn't empty at start
        for i in 0..HIST {
            let x = i as f32;
            push(&mut d.cpu, 14.0 + 9.0 * (x * 0.31).sin() + 6.0 * (x * 0.83).sin().max(0.0));
            push(&mut d.ram, 82.0 + 1.5 * (x * 0.12).sin());
            push(&mut d.down, 180_000.0 * ((x * 0.4).sin() + 1.2).max(0.0));
            push(&mut d.up, 40_000.0 * ((x * 0.55 + 1.0).sin() + 1.1).max(0.0));
        }
    }
    let mut last_cpu = sys_times();
    let mut last_net = net_bytes();
    let mut last_t = Instant::now();
    let mut procs = proc_times();
    let mut procs_cpu = sys_times();
    let mut n = 0u32;
    let mut paused = false;
    loop {
        std::thread::sleep(Duration::from_millis(1000));
        if wait_needed(Src::Sys) { paused = true; }
        if !VISIBLE.load(Ordering::Relaxed) { paused = true; continue; }
        if paused {
            // When visible again, take fresh baselines (no fake network or CPU spikes)
            paused = false;
            last_cpu = sys_times();
            last_net = net_bytes();
            last_t = Instant::now();
            procs = proc_times();
            procs_cpu = sys_times();
            continue;
        }
        n += 1;
        let now = sys_times();
        let cpu = match (last_cpu, now) {
            (Some((i0, t0)), Some((i1, t1))) if t1 > t0 => (1.0 - (i1 - i0) as f32 / (t1 - t0) as f32).clamp(0.0, 1.0) * 100.0,
            _ => d.cpu.last().copied().unwrap_or(0.0),
        };
        last_cpu = now;
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        unsafe { let _ = GlobalMemoryStatusEx(&mut m); }
        let net = net_bytes();
        let secs = last_t.elapsed().as_secs_f32().max(0.2);
        last_t = Instant::now();
        let down = net.0.saturating_sub(last_net.0) as f32 / secs;
        let up = net.1.saturating_sub(last_net.1) as f32 / secs;
        last_net = net;
        // In screenshots (`desk::shot`) keep the fake history: the machine taking them is busy and its
        // real numbers aren't those of a sample desktop
        let fake = sys::demo() && desk::shot();
        let x = (HIST as u32 + n) as f32;
        let (cpu, ram, down, up) = if fake {
            (14.0 + 9.0 * (x * 0.31).sin() + 6.0 * (x * 0.83).sin().max(0.0), 82.0 + 1.5 * (x * 0.12).sin(), 180_000.0 * ((x * 0.4).sin() + 1.2).max(0.0), 40_000.0 * ((x * 0.55 + 1.0).sin() + 1.1).max(0.0))
        } else { (cpu, m.dwMemoryLoad as f32, down, up) };
        push(&mut d.cpu, cpu);
        push(&mut d.ram, ram);
        push(&mut d.down, down);
        push(&mut d.up, up);
        d.ram_used = if fake { (m.ullTotalPhys as f64 * ram as f64 / 100.0) as u64 } else { m.ullTotalPhys - m.ullAvailPhys };
        d.ram_total = m.ullTotalPhys;
        d.uptime = unsafe { GetTickCount64() } / 1000;
        // Top apps every 3 s (opening each process isn't free)
        if n % 3 == 0 {
            let p2 = proc_times();
            let c2 = sys_times();
            if let (Some((_, t0)), Some((_, t1))) = (procs_cpu, c2) {
                let total = (t1 - t0).max(1) as f32;
                let mut by: HashMap<String, f32> = HashMap::new();
                for (pid, (name, t)) in &p2 {
                    if let Some((_, old)) = procs.get(pid) {
                        let l = name.to_lowercase();
                        if l == "system" || l == "idle" || l == "registry" || l == "memory compression" { continue; }
                        *by.entry(pretty_exe(name)).or_default() += t.saturating_sub(*old) as f32 / total * 100.0;
                    }
                }
                let mut v: Vec<(String, f32)> = by.into_iter().collect();
                v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                v.truncate(3);
                d.top = v;
            }
            procs = p2;
            procs_cpu = c2;
        }
        d.at = Some(Instant::now());
        // English screenshots (`desk::shot`) use "Browser"
        if sys::demo() { d.top = vec![((if desk::shot() && i18n::en() { "Browser" } else { "Navegador" }).into(), 6.2), ("Visual Studio Code".into(), 3.1), ("Spotify".into(), 1.4)]; }
        *SYS.lock().unwrap() = Some(d.clone());
    }
}

fn drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::*;
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 { continue; }
        let root = format!("{}:\\", (b'A' + i as u8) as char);
        let wr = HSTRING::from(root.as_str());
        let ty = unsafe { GetDriveTypeW(&wr) };
        if ty != 3 /* DRIVE_FIXED */ && ty != 2 /* DRIVE_REMOVABLE */ { continue; }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(&wr, None, Some(&mut total), Some(&mut free)) }.is_err() || total == 0 { continue; }
        let mut name = [0u16; 128];
        let label = unsafe {
            if GetVolumeInformationW(&wr, Some(&mut name), None, None, None, None).is_ok() {
                let n = name.iter().position(|&c| c == 0).unwrap_or(0);
                String::from_utf16_lossy(&name[..n])
            } else { String::new() }
        };
        out.push(Drive { root, label, total, free });
    }
    out
}

/// Biggest recycle bin items: the `$I…` files store the size and original path.
fn bin_biggest(drives: &[Drive]) -> Vec<(String, u64)> {
    let Some(sid) = sys::user_sid() else { return Vec::new() };
    let mut v = Vec::new();
    for d in drives {
        let dir = format!("{}$Recycle.Bin\\{sid}", d.root);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.starts_with("$I") { continue; }
            let Ok(b) = std::fs::read(e.path()) else { continue };
            if b.len() < 28 { continue; }
            let ver = u64::from_le_bytes(b[0..8].try_into().unwrap());
            let size = u64::from_le_bytes(b[8..16].try_into().unwrap());
            let (start, len) = if ver >= 2 { (28, u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize) } else { (24, 260) };
            let chars: Vec<u16> = b[start.min(b.len())..].chunks_exact(2).take(len).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
            let path = String::from_utf16_lossy(&chars);
            let file = path.rsplit('\\').next().unwrap_or(&path).to_string();
            if !file.is_empty() { v.push((file, size)); }
        }
    }
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(3);
    v
}

/// Offscreen English render (`MACBAR_WIDGETSHOT` with `MACBAR_WIDGETSHOT_IDIOMA=en`): demo data in
/// English too (outside screenshots the demo is unchanged).
fn shot_in() -> bool { desk::shot() && i18n::en() }

pub fn read_store() -> StoreData {
    if sys::demo() {
        let gb = 1u64 << 30;
        let en = shot_in();
        let big = if en { ["vacation-2025.mp4", "old-installer.exe", "final-draft.psd"] } else { ["vacaciones-2025.mp4", "instalador-antiguo.exe", "borrador-final.psd"] };
        return StoreData { drives: vec![Drive { root: "C:\\".into(), label: "Windows".into(), total: 952 * gb, free: 318 * gb }, Drive { root: "D:\\".into(), label: (if en { "Data" } else { "Datos" }).into(), total: 1863 * gb, free: 1204 * gb }],
            bin_size: 2 * gb + 380 * (1 << 20), bin_items: 14, bin_big: vec![(big[0].into(), 1_400 << 20), (big[1].into(), 640 << 20), (big[2].into(), 212 << 20)] };
    }
    let drives = drives();
    let mut q = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { let _ = SHQueryRecycleBinW(PCWSTR::null(), &mut q); }
    let bin_big = bin_biggest(&drives);
    StoreData { drives, bin_size: q.i64Size.max(0) as u64, bin_items: q.i64NumItems.max(0) as u64, bin_big }
}

fn store_thread() {
    loop {
        wait_needed(Src::Store);
        let s = read_store();
        *STORE.lock().unwrap() = Some(s);
        for _ in 0..20 {
            if STORE_NOW.swap(false, Ordering::Relaxed) { break; }
            std::thread::sleep(Duration::from_millis(1000));
        }
        while !VISIBLE.load(Ordering::Relaxed) && !STORE_NOW.load(Ordering::Relaxed) && needed(Src::Store) { std::thread::sleep(Duration::from_millis(1000)); }
    }
}

fn mtime(p: &std::path::Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn now_unix() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// Language from the root files, with GitHub's color.
fn guess_lang(p: &std::path::Path) -> (&'static str, [f32; 3]) {
    let has = |f: &str| p.join(f).exists();
    let hex = |h: u32| [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0];
    if has("Cargo.toml") { return ("Rust", hex(0xdea584)); }
    if has("build.gradle.kts") || has("settings.gradle.kts") || has("build.gradle") { return ("Kotlin", hex(0xa97bff)); }
    if has("ProjectSettings") || has("Assets") { return ("Unity · C#", hex(0x178600)); }
    if has("tsconfig.json") { return ("TypeScript", hex(0x3178c6)); }
    if has("package.json") { return ("JavaScript", hex(0xf1e05a)); }
    if has("pyproject.toml") || has("requirements.txt") || has("setup.py") { return ("Python", hex(0x3572a5)); }
    if has("go.mod") { return ("Go", hex(0x00add8)); }
    if has("CMakeLists.txt") { return ("C++", hex(0xf34b7d)); }
    if std::fs::read_dir(p).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".sln") || e.file_name().to_string_lossy().ends_with(".csproj"))).unwrap_or(false) {
        return ("C#", hex(0x178600));
    }
    ("", [0.7, 0.7, 0.7])
}

pub fn lang_color(lang: &str) -> [f32; 3] {
    let hex = |h: u32| [((h >> 16) & 255) as f32 / 255.0, ((h >> 8) & 255) as f32 / 255.0, (h & 255) as f32 / 255.0];
    match lang {
        "Rust" => hex(0xdea584), "Kotlin" => hex(0xa97bff), "C#" => hex(0x178600), "TypeScript" => hex(0x3178c6), "JavaScript" => hex(0xf1e05a),
        "Python" => hex(0x3572a5), "Go" => hex(0x00add8), "C++" => hex(0xf34b7d), "Java" => hex(0xb07219), "HTML" => hex(0xe34c26), "CSS" => hex(0x663399),
        "Shell" => hex(0x89e051), "PowerShell" => hex(0x012456), "Dart" => hex(0x00b4ab), "Swift" => hex(0xf05138), "Lua" => hex(0x000080),
        _ => [0.7, 0.7, 0.7],
    }
}

fn git_remote(git: &std::path::Path) -> Option<String> {
    let cfg = std::fs::read_to_string(git.join("config")).ok()?;
    let url = cfg.lines().map(str::trim).find_map(|l| l.strip_prefix("url"))?.trim().trim_start_matches('=').trim();
    let path = url.strip_prefix("https://github.com/").or_else(|| url.strip_prefix("git@github.com:"))?;
    Some(format!("https://github.com/{}", path.trim_end_matches(".git")))
}

fn repo_at(p: &std::path::Path) -> Option<Repo> {
    let git = p.join(".git");
    if !git.is_dir() { return None; }
    let head = std::fs::read_to_string(git.join("HEAD")).unwrap_or_default();
    let branch = head.trim().strip_prefix("ref: refs/heads/").map(str::to_string).unwrap_or_else(|| head.trim().chars().take(7).collect());
    let modified = [git.join("index"), git.join("logs").join("HEAD"), git.join("HEAD")].iter().map(|f| mtime(f)).max().unwrap_or(0);
    let (lang, color) = guess_lang(p);
    Some(Repo { name: p.file_name()?.to_string_lossy().to_string(), path: p.to_string_lossy().to_string(), branch, dirty: None, lang, color, modified, remote: git_remote(&git) })
}

/// Folders to scan for projects: `projects = path; path` in config.ini, or the usual ones.
fn roots() -> Vec<std::path::PathBuf> {
    if let Some(v) = sys::config_value("proyectos") {
        return v.split(';').map(|s| std::path::PathBuf::from(s.trim())).filter(|p| p.is_dir()).collect();
    }
    let home = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default());
    ["Desktop", "OneDrive\\Desktop", "OneDrive\\Escritorio", "source\\repos", "Projects", "Proyectos", "Documents\\GitHub", "dev", "code", "repos"]
        .iter().map(|r| home.join(r)).filter(|p| p.is_dir()).collect()
}

/// Is it safe to run git on this repo? A foreign repo (e.g. from a zip) brings its own .git/config,
/// which can make `status` run programs (filters, fsmonitor…). Allowlist known keys; else no count.
fn git_safe(repo: &std::path::Path) -> bool {
    let git = repo.join(".git");
    // Per-worktree config or shared config from another worktree can't be checked here: reject. Filters
    // only run if defined in config, and the allowlist below rejects [filter] and [include].
    if git.join("config.worktree").exists() || git.join("commondir").exists() || git.join("gitdir").exists() { return false; }
    for attrs in [git.join("info").join("attributes"), repo.join(".gitattributes")] {
        if std::fs::read_to_string(&attrs).is_ok_and(|a| a.to_lowercase().contains("filter")) { return false; }
    }
    let Ok(cfg) = std::fs::read_to_string(git.join("config")) else { return false };
    const SECTIONS: [&str; 8] = ["core", "remote", "branch", "user", "pull", "push", "fetch", "init"];
    const CORE: [&str; 12] = ["repositoryformatversion", "filemode", "bare", "logallrefupdates", "symlinks", "ignorecase",
        "autocrlf", "safecrlf", "eol", "longpaths", "precomposeunicode", "checkstat"];
    // git skips a leading UTF-8 BOM; so must we, or "\u{feff}[filter …]" would slip through as a key
    let cfg = cfg.trim_start_matches('\u{feff}');
    // A git key: a letter, then letters, digits or dashes. Anything else is rejected
    let key_ok = |k: &str| k.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let mut section = String::new();
    for line in cfg.lines() {
        let l = line.trim();
        // Invisible or control chars on the left (another BOM, NUL…): git might read a header there
        if l.starts_with(|c: char| c.is_control() || c == '\u{feff}' || c == '\u{200b}') { return false; }
        if l.is_empty() || l.starts_with('#') || l.starts_with(';') { continue; }
        let mut l = l;
        if let Some(h) = l.strip_prefix('[') {
            section = h.split([']', ' ', '"']).next().unwrap_or("").to_lowercase();
            if !SECTIONS.contains(&section.as_str()) { return false; }
            // git allows a key on the header line ("[core] fsmonitor = …"): check it too
            let Some(i) = h.find(']') else { return false };
            l = h[i + 1..].trim();
            if l.is_empty() || l.starts_with('#') || l.starts_with(';') { continue; }
        }
        let key = l.split('=').next().unwrap_or("").trim().to_lowercase();
        // Neither a header nor "key = value" (or outside any section): unknown to us, reject
        if section.is_empty() || !key_ok(&key) { return false; }
        if section == "core" && !CORE.contains(&key.as_str()) { return false; }
        // In remote/branch/pull… only the usual keys, nothing that launches a program
        if ["uploadpack", "receivepack", "proxy", "vcs", "sshcommand"].iter().any(|k| key.contains(k)) { return false; }
    }
    true
}

/// Repos in the project folders, most recent first (without change counts).
pub fn repos_locales() -> Vec<Repo> {
    let mut v: Vec<Repo> = Vec::new();
    for root in roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() { continue; }
            if let Some(r) = repo_at(&p) { v.push(r); continue; }
            // One more level (folders grouping several projects)
            if let Ok(rd2) = std::fs::read_dir(&p) {
                for e2 in rd2.flatten().take(60) {
                    if let Some(r) = repo_at(&e2.path()) { v.push(r); }
                }
            }
        }
    }
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
    v.truncate(20);
    v
}

/// Files with uncommitted changes (`git status`), or None if git can't safely be asked.
pub fn changes(path: &str) -> Option<usize> {
    // A foreign repo's .git/config can make git run programs during `status` (filters, fsmonitor,
    // hooks…); if it defines anything like that, git isn't run at all.
    if !git_safe(std::path::Path::new(path)) { return None; }
    let o = crate::sys::output_timeout(std::process::Command::new("git")
        // Skip submodules: each has its own config, which isn't checked here
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", "-c", "core.hooksPath=NUL", "-c", "core.attributesFile=NUL",
            "-c", "submodule.recurse=false", "-c", "status.submoduleSummary=false", "-C", path, "status", "--porcelain", "--ignore-submodules=all"])
        .env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_ATTR_NOSYSTEM", "1").creation_flags(NO_WINDOW), std::time::Duration::from_secs(10)).ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.trim().is_empty()).count())
}

fn scan_local() -> Vec<Repo> {
    let mut v = repos_locales();
    // Uncommitted changes only for the visible ones (git status is costly)
    for r in v.iter_mut().take(8) { r.dirty = changes(&r.path); }
    v
}

/// A window's repo: the one whose name appears as a word in the title (VS Code, terminals,
/// Explorer…); among several, the longest name.
pub fn repo_from_title(title: &str, repos: &[Repo]) -> Option<Repo> {
    let t = title.to_lowercase();
    let is_word = |n: &str| t.match_indices(n).any(|(i, _)| {
        let before = t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
        let after = t[i + n.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric() && c != '_' && c != '-');
        before && after
    });
    repos.iter().filter(|r| r.name.len() >= 2 && is_word(&r.name.to_lowercase())).max_by_key(|r| r.name.len()).cloned()
}

/// "2026-11-18T08:29:57Z" → Unix seconds.
pub fn iso_to_unix(s: &str) -> u64 {
    let n = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d, hh, mm, ss) = (n(0, 4), n(5, 7), n(8, 10), n(11, 13), n(14, 16), n(17, 19));
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    (days * 86400 + hh * 3600 + mm * 60 + ss).max(0) as u64
}

/// Value of a JSON string field in a snippet (no nesting).
pub(crate) fn jstr(obj: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\":");
    let i = obj.find(&k)? + k.len();
    let rest = obj[i..].trim_start();
    if !rest.starts_with('"') { return None; }
    Some(json_unescape(&rest[1..]).0)
}

fn jnum(obj: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\":");
    let i = obj.find(&k)? + k.len();
    let rest = obj[i..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Reads a JSON string up to its closing quote. Returns (text, bytes consumed).
fn json_unescape(s: &str) -> (String, usize) {
    let mut out = String::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut pending: Option<u32> = None;
    while i < b.len() {
        let c = b[i];
        if c == '"' { break; }
        if c == '\\' && i + 1 < b.len() {
            i += 1;
            match b[i] {
                'n' => out.push('\n'), 't' => out.push('\t'), 'r' => {}, '/' => out.push('/'), '\\' => out.push('\\'), '"' => out.push('"'),
                'u' if i + 4 < b.len() => {
                    let hex: String = b[i + 1..i + 5].iter().collect();
                    let v = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                    i += 4;
                    if (0xD800..0xDC00).contains(&v) { pending = Some(v); }
                    else if (0xDC00..0xE000).contains(&v) {
                        if let Some(h) = pending.take() { if let Some(ch) = char::from_u32(0x10000 + ((h - 0xD800) << 10) + (v - 0xDC00)) { out.push(ch); } }
                    } else if let Some(ch) = char::from_u32(v) { out.push(ch); }
                }
                o => out.push(o),
            }
        } else { out.push(c); }
        i += 1;
    }
    (out, i)
}

/// Splits a JSON array of objects (respecting braces and strings).
pub(crate) fn json_objects(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start, mut in_str, mut esc) = (0i32, 0usize, false, false);
    for (i, c) in s.char_indices() {
        if in_str { if esc { esc = false; } else if c == '\\' { esc = true; } else if c == '"' { in_str = false; } continue; }
        match c {
            '"' => in_str = true,
            '{' => { if depth == 0 { start = i; } depth += 1; }
            '}' => { depth -= 1; if depth == 0 { out.push(&s[start..=i]); } }
            _ => {}
        }
    }
    out
}

fn scan_github() -> Option<Vec<GhRepo>> {
    let o = std::process::Command::new("gh").args(["repo", "list", "--limit", "20", "--json", "name,isPrivate,stargazerCount,pushedAt,url,primaryLanguage"])
        .creation_flags(NO_WINDOW).output().ok()?;
    if !o.status.success() { return None; }
    let body = String::from_utf8_lossy(&o.stdout).to_string();
    let mut v: Vec<GhRepo> = json_objects(&body).iter().filter_map(|ob| {
        let lang = ob.find("\"primaryLanguage\":{").and_then(|i| jstr(&ob[i..], "name")).unwrap_or_default();
        Some(GhRepo {
            name: jstr(ob, "name")?, private: ob.contains("\"isPrivate\":true"), stars: jnum(ob, "stargazerCount").unwrap_or(0.0) as u32,
            pushed: jstr(ob, "pushedAt").map(|s| iso_to_unix(&s)).unwrap_or(0), url: jstr(ob, "url")?, color: lang_color(&lang), lang,
        })
    }).collect();
    // "name" also appears inside primaryLanguage: the repo's is the first one that isn't the language
    v.sort_by(|a, b| b.pushed.cmp(&a.pushed));
    Some(v)
}

pub static PROJ_NOW: AtomicBool = AtomicBool::new(false);

fn proj_thread() {
    let mut n = 0u32;
    if sys::demo() {
        let now = now_unix();
        // In English screenshots, Spanish names become English
        let en = shot_in();
        let tr = |name: &str| -> String { (if !en { name } else { match name { "api-tareas" => "tasks-api", "juego-plataformas" => "platformer", "notas" => "notes", n => n } }).to_string() };
        let r = |name: &str, br: &str, dirty, lang, color, h: u64| Repo { name: tr(name), path: format!("C:\\Proyectos\\{}", tr(name)), branch: br.into(), dirty, lang, color, modified: now - h * 3600, remote: None };
        let g = |name: &str, private, stars, h: u64, lang: &str, color| GhRepo { name: tr(name), private, stars, pushed: now - h * 3600, url: format!("https://github.com/alex/{}", tr(name)), lang: lang.into(), color };
        let mut p = PROJ.lock().unwrap();
        // Empty-state render: no local projects and GitHub not set up
        if desk::shot_empty() { p.gh_ok = Some(false); p.scanned = true; return; }
        p.local = vec![
            r("glassbar", "main", Some(3), "Rust", [0.87, 0.65, 0.52], 1), r("portfolio-web", "main", Some(0), "TypeScript", [0.19, 0.47, 0.78], 20),
            r("api-tareas", "dev", Some(7), "Go", [0.0, 0.68, 0.85], 52), r("juego-plataformas", "main", Some(0), "C#", [0.4, 0.75, 0.3], 140),
            r("dotfiles", "main", Some(1), "Shell", [0.54, 0.88, 0.32], 300), r("notas", "main", Some(0), "Markdown", [0.5, 0.5, 0.5], 600),
        ];
        p.gh = vec![
            g("glassbar", false, 128, 1, "Rust", [0.87, 0.65, 0.52]), g("portfolio-web", false, 12, 20, "TypeScript", [0.19, 0.47, 0.78]),
            g("api-tareas", true, 0, 52, "Go", [0.0, 0.68, 0.85]), g("dotfiles", false, 4, 300, "Shell", [0.54, 0.88, 0.32]),
        ];
        p.gh_ok = Some(true);
        p.scanned = true;
        return;
    }
    loop {
        wait_needed(Src::Proj);
        let local = scan_local();
        { let mut p = PROJ.lock().unwrap(); p.local = local; p.scanned = true; }
        if n % 10 == 0 {
            let gh = scan_github();
            let mut p = PROJ.lock().unwrap();
            p.gh_ok = Some(gh.is_some());
            if let Some(g) = gh { p.gh = g; }
        }
        n += 1;
        for _ in 0..60 {
            if PROJ_NOW.swap(false, Ordering::Relaxed) { n = 0; break; }
            std::thread::sleep(Duration::from_millis(1000));
        }
        while !VISIBLE.load(Ordering::Relaxed) && !PROJ_NOW.load(Ordering::Relaxed) && needed(Src::Proj) { std::thread::sleep(Duration::from_millis(1000)); }
    }
}

pub fn fmt_bytes(b: u64) -> String {
    let (v, u) = if b >= 1 << 40 { (b as f64 / (1u64 << 40) as f64, "TB") } else if b >= 1 << 30 { (b as f64 / (1u64 << 30) as f64, "GB") }
        else if b >= 1 << 20 { (b as f64 / (1u64 << 20) as f64, "MB") } else if b >= 1 << 10 { (b as f64 / 1024.0, "KB") } else { (b as f64, "B") };
    let s = if v >= 100.0 || u == "B" { format!("{v:.0}") } else { format!("{v:.1}") };
    // Decimal comma in Spanish, point in English
    if !i18n::comma() { format!("{s} {u}") } else { format!("{} {u}", s.replace('.', ",")) }
}

pub fn fmt_rate(bps: f32) -> String {
    if bps >= 1e6 { let s = format!("{:.1} MB/s", bps / 1e6); if !i18n::comma() { s } else { s.replace('.', ",") } } else if bps >= 1e3 { format!("{:.0} KB/s", bps / 1e3) } else { format!("{:.0} B/s", bps) }
}

pub fn ago(unix: u64) -> String {
    if unix == 0 { return String::new(); }
    let d = now_unix().saturating_sub(unix);
    match d {
        0..=59 => i18n::t("ahora").into(),
        60..=3599 => i18n::tf("hace {} min", &[&(d / 60)]),
        3600..=86399 => i18n::tf("hace {} h", &[&(d / 3600)]),
        86400..=172799 => i18n::t("ayer").into(),
        172800..=604799 => i18n::tf("hace {} días", &[&(d / 86400)]),
        604800..=2591999 => { let w = d / 604800; if w == 1 { i18n::t("hace 1 semana").into() } else { i18n::tf("hace {} semanas", &[&w]) } }
        _ => { let m = d / 2592000; if m <= 1 { i18n::t("hace 1 mes").into() } else if m < 12 { i18n::tf("hace {} meses", &[&m]) } else { i18n::tf("hace {} años", &[&(m / 12)]) } }
    }
}

#[cfg(test)]
mod tests {
    use super::git_safe;
    /// Tests a config in a throwaway repo (and deletes it, or each test left a temp folder behind).
    fn safe(cfg: &str) -> bool {
        let d = repo(cfg);
        let r = git_safe(&d);
        let _ = std::fs::remove_dir_all(&d);
        r
    }
    fn repo(cfg: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("glassbar-gs-{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join(".git").join("config"), cfg).unwrap();
        d
    }
    #[test]
    fn normal_repo_passes() {
        assert!(safe("[core]\n\trepositoryformatversion = 0\n\tbare = false\n[remote \"origin\"]\n\turl = https://github.com/a/b.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n[branch \"main\"]\n\tremote = origin\n\tmerge = refs/heads/main\n"));
    }
    #[test]
    fn bom_filter_rejected() {
        assert!(!safe("\u{feff}[filter \"x\"]\n\tclean = calc.exe\n"));
        assert!(!safe("[core]\n\tbare = false\n\u{feff}[filter \"x\"]\n\tclean = calc.exe\n"));
    }
    #[test]
    fn junk_lines_rejected() {
        assert!(!safe("clean = calc.exe\n"));
        assert!(!safe("[core]\n\tbare = false\n\t[weird stuff\n"));
        assert!(!safe("[filter \"x\"]\n\tclean = calc.exe\n"));
        assert!(!safe("[core]\n\tfsmonitor = calc.exe\n"));
    }
}


#[cfg(test)]
mod needs {
    use crate::desk::Kind::*;
    #[test]
    fn threads_follow_placed_widgets() {
        assert_eq!(super::needs_of(&[]), [false; 4]);
        assert_eq!(super::needs_of(&[Calendar, Weather, Notes]), [false; 4]);
        // System also shows the main disk
        assert_eq!(super::needs_of(&[System]), [true, true, false, false]);
        assert_eq!(super::needs_of(&[Storage, Projects]), [false, true, true, false]);
        assert_eq!(super::needs_of(&[Music]), [false, false, false, true]);
    }
}

#[cfg(test)]
mod repo_from_title {
    fn r(n: &str) -> super::Repo { super::Repo { name: n.into(), path: String::new(), branch: "main".into(), dirty: None, lang: "", color: [0.0; 3], modified: 0, remote: None } }
    #[test]
    fn by_word() {
        let v = vec![r("macbar"), r("bar"), r("PocketCode"), r("x")];
        assert_eq!(super::repo_from_title("main.rs - macbar - Visual Studio Code", &v).map(|r| r.name), Some("macbar".into()));
        assert_eq!(super::repo_from_title("PocketCode – MainActivity.kt", &v).map(|r| r.name), Some("PocketCode".into()));
        // "bar" doesn't match inside "macbar" or "sidebar"
        assert_eq!(super::repo_from_title("sidebar.css - web", &v).map(|r| r.name), None);
    }
}
