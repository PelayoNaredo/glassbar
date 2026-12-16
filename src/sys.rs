//! System utilities: windows, processes, keyboard, user account, autostart.

use windows::core::{w, BOOL, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Milliseconds to the next whole second of the clock: timers armed with it fire together, so several
/// windows cost one wake-up, and clocks change on time.
pub fn to_next_second() -> u32 {
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis());
    second_wait(ms)
}
/// (a timer that fired slightly early must not fire again for the same second)
fn second_wait(ms: u32) -> u32 { let d = 1000 - ms % 1000; if d < 200 { d + 1000 } else { d } }

/// The calling thread only does background reading: Windows may run it on efficient cores at low clocks.
pub fn background() {
    let s = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED, StateMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED };
    unsafe { let _ = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &s as *const _ as _, size_of::<THREAD_POWER_THROTTLING_STATE>() as u32); }
}

/// A flag another thread waits for without polling.
pub struct Signal(std::sync::Mutex<bool>, std::sync::Condvar);
impl Signal {
    pub const fn new() -> Signal { Signal(std::sync::Mutex::new(false), std::sync::Condvar::new()) }
    pub fn set(&self) { *self.0.lock().unwrap_or_else(|e| e.into_inner()) = true; self.1.notify_all(); }
    /// Waits until it is set, and clears it.
    pub fn wait(&self) {
        let mut g = self.0.lock().unwrap_or_else(|e| e.into_inner());
        while !*g { g = self.1.wait(g).unwrap_or_else(|e| e.into_inner()); }
        *g = false;
    }
}

// ---- Keyboard
fn key(k: VIRTUAL_KEY, up: bool) -> INPUT {
    // Arrows, Home, etc. need the extended-key flag
    let ext = matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_INSERT | VK_DELETE);
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if ext { flags |= KEYEVENTF_EXTENDEDKEY; }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Presses a key combo (e.g. Ctrl+C) and releases in reverse order.
pub fn combo(keys: &[VIRTUAL_KEY]) {
    let mut v: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| key(*k, true)));
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

pub fn vk(c: u8) -> VIRTUAL_KEY { VIRTUAL_KEY(c as u16) }

// ---- Shell
pub fn open(target: &str) { open_args(target, ""); }

pub fn open_args(target: &str, args: &str) {
    unsafe {
        let a = HSTRING::from(args);
        ShellExecuteW(None, w!("open"), &HSTRING::from(target), if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) }, PCWSTR::null(), SW_SHOWNORMAL);
    }
}

pub fn ask(owner: HWND, text: &str) -> bool {
    unsafe { MessageBoxW(Some(owner), &HSTRING::from(text), w!("Glassbar"), MB_OKCANCEL | MB_ICONQUESTION | MB_TOPMOST | MB_SETFOREGROUND) == IDOK }
}

// ---- Processes and windows
pub fn process_path(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(p);
        ok.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Package AUMID a process runs under (Store/MSIX apps: "Claude_pzs8sxrjxfjjc!Claude"). None if not
/// packaged. Some packaged apps' windows don't report their AUMID; this matches them like the taskbar does.
pub fn process_aumid(pid: u32) -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetApplicationUserModelId(process: HANDLE, len: *mut u32, id: PWSTR) -> i32; }
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        let r = GetApplicationUserModelId(p, &mut len, PWSTR(buf.as_mut_ptr()));
        let _ = CloseHandle(p);
        if r != 0 { return None; }
        let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..n])).filter(|s| !s.trim().is_empty())
    }
}

pub fn window_pid(h: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)); }
    pid
}

fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..n as usize])
}

/// Desktop (wallpaper) or taskbar?
pub fn is_shell_window(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Windows that would show in Alt+Tab: visible, unowned, not tool windows, not cloaked by DWM.
pub fn app_windows() -> Vec<HWND> {
    unsafe extern "system" fn cb(h: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(lp.0 as *mut Vec<HWND>);
            if !IsWindowVisible(h).as_bool() { return TRUE; }
            if GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) { return TRUE; }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 { return TRUE; }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4);
            if cloaked != 0 { return TRUE; }
            if GetWindowTextLengthW(h) == 0 || is_shell_window(h) { return TRUE; }
            out.push(h);
            TRUE
        }
    }
    let mut v: Vec<HWND> = Vec::new();
    unsafe { let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    v
}

/// The "real" process of a window. Store apps live inside ApplicationFrameHost.
pub fn real_pid(h: HWND) -> u32 {
    let pid = window_pid(h);
    let host = process_path(pid).map(|p| p.to_lowercase().ends_with("applicationframehost.exe")).unwrap_or(false);
    if !host { return pid; }
    unsafe extern "system" fn cb(c: HWND, lp: LPARAM) -> BOOL {
        let st = unsafe { &mut *(lp.0 as *mut (u32, u32)) };
        let p = window_pid(c);
        if p != st.0 { st.1 = p; return FALSE; }
        TRUE
    }
    let mut st = (pid, pid);
    unsafe { let _ = EnumChildWindows(Some(h), Some(cb), LPARAM(&mut st as *mut _ as isize)); }
    st.1
}

pub fn windows_of(pid: u32) -> Vec<HWND> {
    app_windows().into_iter().filter(|h| real_pid(*h) == pid).collect()
}

pub fn activate(h: HWND) {
    unsafe {
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        if !SetForegroundWindow(h).as_bool() {
            // If Windows blocks it, pressing Alt unlocks SetForegroundWindow from another process
            combo(&[VK_MENU]);
            let _ = SetForegroundWindow(h);
        }
    }
}

pub fn minimize(h: HWND) { unsafe { let _ = ShowWindow(h, SW_MINIMIZE); } }
pub fn close(h: HWND) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }

// ---- User account
pub fn user_sid() -> Option<String> {
    unsafe {
        let mut tok = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok).ok()?;
        let mut len = 0u32;
        let _ = GetTokenInformation(tok, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let ok = GetTokenInformation(tok, TokenUser, Some(buf.as_mut_ptr() as _), len, &mut len);
        let _ = CloseHandle(tok);
        ok.ok()?;
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut s = PWSTR::null();
        ConvertSidToStringSidW(tu.User.Sid, &mut s).ok()?;
        let out = s.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(s.0 as _)));
        out
    }
}

fn reg_string(root: HKEY, key: &str, value: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(root, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        let n = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// Demo mode (`MACBAR_DEMO=1`): fake data instead of personal data (name, photo, Wi-Fi networks),
/// for screenshots that show nothing private.
pub fn demo() -> bool {
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var("MACBAR_DEMO").is_ok_and(|v| v == "1"))
}

/// Path of the Windows account picture at the size closest to `px`. Settings' UserImage.jpg first:
/// the registry copies (used by the lock screen) sometimes stay on the default silhouette.
pub fn account_picture(px: u32) -> Option<String> {
    if demo() { return None; }
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default() + "\\Microsoft\\Windows\\AccountPicture\\UserImage.jpg";
    if std::path::Path::new(&local).exists() { return Some(local); }
    let sid = user_sid()?;
    let key = format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{sid}");
    for size in [96u32, 192, 64, 208, 240, 448, 48, 40, 32].iter().filter(|s| **s >= px).chain([96u32, 64, 48, 32].iter()) {
        if let Some(p) = reg_string(HKEY_LOCAL_MACHINE, &key, &format!("Image{size}")) {
            if std::path::Path::new(&p).exists() { return Some(p); }
        }
    }
    None
}

/// Account display name (e.g. "Ana García"); falls back to the user name.
pub fn display_name() -> String {
    use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    if demo() { return "Alex".into(); }
    unsafe {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        if GetUserNameExW(NameDisplay, Some(PWSTR(buf.as_mut_ptr())), &mut n) && n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    std::env::var("USERNAME").unwrap_or_default()
}

// ---- Start with Windows
/// HKCU `Run` key: Windows' own or, in installer test mode, its own (see `install`).
fn run_path() -> String { crate::install::run_key() }
/// Startup entry name under HKCU\...\Run.
const RUN_VALUE: &str = "glassbar";
/// Entry left by the app when it was called macbar (points to `macbar.exe`). Read only to replace it.
const RUN_VALUE_LEGACY: &str = "macbar";

pub fn autostart_enabled() -> bool {
    reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE).is_some()
}

/// Whether the startup entry from when the app was called macbar remains.
pub fn legacy_autostart() -> bool { reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE_LEGACY).is_some() }

fn run_value_set(name: &str, data: &str) {
    let v: Vec<u16> = data.encode_utf16().chain([0]).collect();
    unsafe {
        // Creates the key if missing (the test one doesn't exist by default)
        let mut k = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(run_path()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut k, None) == ERROR_SUCCESS {
            let _ = RegSetValueExW(k, &HSTRING::from(name), None, REG_SZ, Some(std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2)));
            let _ = RegCloseKey(k);
        }
    }
}

fn run_value_delete(name: &str) {
    unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(run_path()), &HSTRING::from(name)); }
}

/// Command stored in Run: the quoted exe.
fn run_command_of(exe: &std::path::Path) -> String { crate::install::quoted(&exe.display().to_string()) }
fn run_command() -> String { run_command_of(&std::env::current_exe().unwrap_or_default()) }

pub fn set_autostart(on: bool) {
    if on { run_value_set(RUN_VALUE, &run_command()); } else { run_value_delete(RUN_VALUE); }
}

/// Same, pointing to another exe (the installed copy).
pub fn set_autostart_exe(on: bool, exe: &std::path::Path) {
    if on { run_value_set(RUN_VALUE, &run_command_of(exe)); } else { run_value_delete(RUN_VALUE); }
}

/// Removes the old macbar entry (after install the new one is in place; after uninstall it's surplus).
pub fn remove_legacy_autostart() { run_value_delete(RUN_VALUE_LEGACY); }

/// Startup plan from the two Run entries (old macbar, Glassbar): `(write, drop_legacy)`. The old one
/// only exists if the user enabled autostart in macbar, so it moves to Glassbar; an existing Glassbar entry is kept.
fn autostart_plan(legacy: Option<&str>, current: Option<&str>, cmd: &str) -> (Option<String>, bool) {
    match (legacy, current) {
        (None, _) => (None, false),
        (Some(_), None) => (Some(cmd.to_string()), true),
        (Some(_), Some(_)) => (None, true),
    }
}

/// Replaces the old startup entry ("macbar" → `macbar.exe`) with Glassbar's using the current exe.
/// Real app only: test instances (`MACBAR_INSTANCIA`) don't touch the registry.
pub fn migrate_legacy_autostart() {
    if std::env::var("MACBAR_INSTANCIA").is_ok_and(|s| !s.is_empty()) { return; }
    let legacy = reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE_LEGACY);
    let current = reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE);
    let (write, drop_legacy) = autostart_plan(legacy.as_deref(), current.as_deref(), &run_command());
    if let Some(cmd) = write { run_value_set(RUN_VALUE, &cmd); }
    // Delete only once the new one is written: autostart is never half lost
    if drop_legacy && reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE).is_some() { run_value_delete(RUN_VALUE_LEGACY); }
}

// ---- Data from the previous version (macbar)
/// Data folder from when the app was called macbar (`%APPDATA%\macbar`).
pub const LEGACY_DIR: &str = "macbar";

/// If `<appdata>\glassbar` doesn't exist and `<appdata>\macbar` does, COPY everything once; the old one
/// stays as a backup. Copies to `glassbar.migrando` then renames, so an interrupted run leaves no partial folder.
pub fn migrate_legacy_data(appdata: &std::path::Path) -> std::io::Result<bool> {
    let new = appdata.join("glassbar");
    let old = appdata.join(LEGACY_DIR);
    if new.exists() || !old.is_dir() { return Ok(false); }
    let tmp = appdata.join("glassbar.migrando");
    if tmp.exists() { std::fs::remove_dir_all(&tmp)?; } // leftover from an interrupted attempt (ours)
    if let Err(e) = copy_tree(&old, &tmp) { let _ = std::fs::remove_dir_all(&tmp); return Err(e); }
    if new.exists() { let _ = std::fs::remove_dir_all(&tmp); return Ok(false); }
    std::fs::rename(&tmp, &new)?;
    Ok(true)
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let ty = e.file_type()?;
        let dst = to.join(e.file_name());
        if ty.is_dir() { copy_tree(&e.path(), &dst)?; } else if ty.is_file() { std::fs::copy(e.path(), &dst)?; }
        // Symlinks and others: the app never creates them; skipped
    }
    Ok(())
}

/// Data migration on this process's `%APPDATA%` (the real one, or a test's temporary one).
pub fn migrate_legacy_data_now() {
    let Some(appdata) = std::env::var_os("APPDATA").filter(|a| !a.is_empty()) else { return };
    if let Err(e) = migrate_legacy_data(std::path::Path::new(&appdata)) {
        let _ = std::fs::create_dir_all(config_dir());
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir() + "\\crash.log") {
            let _ = writeln!(f, "no se pudieron copiar los datos de %APPDATA%\\{LEGACY_DIR}: {e}");
        }
    }
}

// ---- Power
pub fn lock() { unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); } }
pub fn sign_out() {
    use windows::Win32::System::Shutdown::{ExitWindowsEx, EWX_LOGOFF, SHUTDOWN_REASON};
    unsafe { let _ = ExitWindowsEx(EWX_LOGOFF, SHUTDOWN_REASON(0)); }
}
pub fn sleep() { unsafe { let _ = windows::Win32::System::Power::SetSuspendState(false, false, false); } }
pub fn restart() { let _ = std::process::Command::new("shutdown").args(["/r", "/t", "0"]).spawn(); }
pub fn shutdown() { let _ = std::process::Command::new("shutdown").args(["/s", "/t", "0"]).spawn(); }

/// `.join()` of a WinRT operation with a time limit: past it, cancels it and fails with ERROR_TIMEOUT
/// (a stuck media player or location service must not freeze the thread that asked).
pub fn await_timeout<T: windows::core::RuntimeType + 'static>(op: windows::core::Result<windows_future::IAsyncOperation<T>>, limit: std::time::Duration) -> windows::core::Result<T> {
    use windows_future::AsyncStatus;
    let op = op?;
    let end = std::time::Instant::now() + limit;
    let mut nap = 1u64;
    while op.Status()? == AsyncStatus::Started {
        if std::time::Instant::now() >= end {
            let _ = op.Cancel();
            return Err(windows::core::Error::from(ERROR_TIMEOUT.to_hresult()));
        }
        std::thread::sleep(std::time::Duration::from_millis(nap));
        nap = (nap * 2).min(20);
    }
    op.GetResults()
}

/// Waits for `child` at most `limit`; past it, kills it and returns None.
pub fn wait_child(child: &mut std::process::Child, limit: std::time::Duration) -> Option<std::process::ExitStatus> {
    let end = std::time::Instant::now() + limit;
    let mut nap = 5u64;
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s),
            Ok(None) if std::time::Instant::now() < end => { std::thread::sleep(std::time::Duration::from_millis(nap)); nap = (nap * 2).min(50); }
            _ => { let _ = child.kill(); let _ = child.wait(); return None; }
        }
    }
}

/// `Command::output` with a time limit (the process is killed past it: TimedOut).
pub fn output_timeout(cmd: &mut std::process::Command, limit: std::time::Duration) -> std::io::Result<std::process::Output> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read both pipes while waiting, or a chatty child would block on a full pipe
    let pipe = |p: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || { let mut b = Vec::new(); if let Some(mut p) = p { let _ = p.read_to_end(&mut b); } let _ = tx.send(b); });
        rx
    };
    let out = pipe(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = pipe(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let status = wait_child(&mut child, limit).ok_or_else(|| std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout"))?;
    // A grandchild may keep the pipes open after the child exits: don't wait for it long
    let grace = std::time::Duration::from_secs(1);
    Ok(std::process::Output { status, stdout: out.recv_timeout(grace).unwrap_or_default(), stderr: err.recv_timeout(grace).unwrap_or_default() })
}

// ---- Configuration
/// Portable mode: with a `glassbar-data` folder next to the exe, config lives there instead of `%APPDATA%`.
pub fn laptop() -> Option<&'static str> {
    static P: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let d = std::env::current_exe().ok()?.parent()?.join("glassbar-data");
        d.is_dir().then(|| d.to_string_lossy().into_owned())
    }).as_deref()
}

pub fn config_dir() -> String {
    if let Some(p) = laptop() { return p.to_string(); }
    std::env::var("APPDATA").unwrap_or_default() + "\\glassbar"
}
pub fn config_path() -> String { config_dir() + "\\config.ini" }

pub fn config_value(k: &str) -> Option<String> {
    if demo() && k == "ciudad" { return Some("Madrid".into()); }
    cached_read(&config_path(), |txt| txt.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()))).flatten()
}

/// Last config.ini read: (path, modified, length, text). Reused while the file's date and size stay the same.
static CONFIG_CACHE: std::sync::Mutex<Option<(String, Option<std::time::SystemTime>, u64, String)>> = std::sync::Mutex::new(None);

/// Forgets the cached config.ini (call after writing it).
pub fn invalidate_config_cache() { *CONFIG_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None; }

/// Runs `f` on the text of `path`, read again only if its date or size changed. None if unreadable.
fn cached_read<R>(path: &str, f: impl FnOnce(&str) -> R) -> Option<R> {
    let md = std::fs::metadata(path).ok()?;
    let (mt, len) = (md.modified().ok(), md.len());
    let mut g = CONFIG_CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if !g.as_ref().is_some_and(|c| c.0 == path && c.1 == mt && c.2 == len && mt.is_some()) {
        *g = Some((path.to_string(), mt, len, read_text(path).ok()?));
    }
    g.as_ref().map(|c| f(&c.3))
}

/// Reads a text file for a read-modify-write: missing is empty, non-UTF-8 bytes are replaced (an ANSI file
/// keeps its other lines). Any other error must stop the write, or it would wipe the file.
pub fn read_text(path: impl AsRef<std::path::Path>) -> std::io::Result<String> {
    match std::fs::read(path) {
        Ok(b) => Ok(String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e),
    }
}

/// Replaces `path` whole or not at all: temp file in the same folder, flushed to disk, then renamed over it.
pub fn write_atomic(path: impl AsRef<std::path::Path>, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = path.as_ref();
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!("{name}.{}-{n}.tmp", std::process::id()));
    let r = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // An antivirus or indexer may hold the target for a moment
        let mut tries = 0;
        loop {
            match std::fs::rename(&tmp, path) {
                Err(e) if tries < 3 && e.kind() == std::io::ErrorKind::PermissionDenied => { tries += 1; std::thread::sleep(std::time::Duration::from_millis(30)); }
                r => return r,
            }
        }
    })();
    if r.is_err() { let _ = std::fs::remove_file(&tmp); }
    r
}

/// Appends a timestamped line to errores.log (shown in the diagnostics).
pub fn log_error(what: &str, e: &dyn std::fmt::Display) {
    use std::io::Write;
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} {what}: {e}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let _ = std::fs::create_dir_all(config_dir());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(config_dir() + "\\errores.log") { let _ = f.write_all(line.as_bytes()); }
}

/// Serializes every read-modify-write of config.ini (the updater and the UI write from different threads).
static CONFIG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Read-modify-write of config.ini under the lock; `f` returns the new text (None: leave it as is).
pub fn edit_config_text(f: impl FnOnce(&str) -> Option<String>) {
    let _g = CONFIG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = config_path();
    let old = match read_text(&p) {
        Ok(t) => t,
        Err(e) => { log_error("config.ini no se pudo leer (no se escribe)", &e); return; }
    };
    let Some(new) = f(&old) else { return };
    if new == old { return; }
    if let Err(e) = write_atomic(&p, new.as_bytes()) { log_error("config.ini no se pudo escribir", &e); }
    invalidate_config_cache();
}

/// config.ini section for each key (by prefix), so the file is readable by hand.
const SECTIONS: [(&str, &[&str]); 7] = [
    ("Barra", &["barra_", "reloj_", "bateria_", "posicion", "pantalla_barra"]),
    ("Isla", &["isla_", "avisos_", "aviso_", "tarjeta_", "enfoque_"]),
    ("Dock", &["dock_", "pantalla_dock"]),
    ("Aspecto", &["acento", "tipografia", "cristal_", "anim_velocidad", "sin_animaciones", "fondo_movil", "esquinas_redondas", "modo_simple"]),
    ("Tiempo", &["ciudad", "lat", "lon"]),
    ("Atajos", &["atajo_", "alt_tab", "alt_tab_"]),
    ("Actualizaciones", &["actualizacion_", "buscar_actualizaciones", "canal_beta", "version_vista"]),
];
fn section(k: &str) -> &'static str {
    SECTIONS.iter().find(|(_, ps)| ps.iter().any(|p| if p.ends_with('_') { k.starts_with(p) } else { k == *p })).map_or("General", |s| s.0)
}
fn header(s: &str) -> String { format!("# ---- {s}") }
/// Key of a `key = value` line (None for comments and blank lines).
fn key_of(l: &str) -> Option<&str> {
    let l = l.trim();
    if l.is_empty() || l.starts_with('#') || l.starts_with(';') { return None; }
    Some(l.split_once('=')?.0.trim())
}

/// Changes `k = v` in place, or appends it to the end of its section (creating it if missing).
pub fn set_config_value(k: &str, v: &str) { set_config_values(&[(k, v)]); }

/// Several `set_config_value` in a single write.
pub fn set_config_values(kv: &[(&str, &str)]) {
    edit_config_text(|old| Some(kv.iter().fold(old.to_string(), |t, (k, v)| with_value(&t, k, v))));
}

/// Sets (Some) or removes (None) several keys in a single write.
pub fn update_config_values(kv: &[(&str, Option<&str>)]) {
    edit_config_text(|old| Some(kv.iter().fold(old.to_string(), |t, (k, v)| match v { Some(v) => with_value(&t, k, v), None => without_value(&t, k) })));
}

fn without_value(old: &str, k: &str) -> String {
    let lines: Vec<&str> = old.lines().filter(|l| l.trim().strip_prefix(k).is_none_or(|r| !r.trim_start().starts_with('='))).collect();
    if lines.len() == old.lines().count() { return old.to_string(); }
    lines.join("\n") + "\n"
}

fn with_value(old: &str, k: &str, v: &str) -> String {
    let new_line = format!("{k} = {v}");
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    if let Some(i) = lines.iter().position(|l| key_of(l) == Some(k)) {
        lines[i] = new_line;
        // Duplicates from old versions (they appended without removing): drop them
        let mut j = lines.len();
        while j > i + 1 { j -= 1; if key_of(&lines[j]) == Some(k) { lines.remove(j); } }
    } else {
        let hdr = header(section(k));
        match lines.iter().position(|l| l.trim() == hdr) {
            Some(h) => {
                // After the section's last key (before the next header)
                let end = lines[h + 1..].iter().position(|l| l.trim().starts_with("# ---- ")).map_or(lines.len(), |e| h + 1 + e);
                let mut at = end;
                while at > h + 1 && lines[at - 1].trim().is_empty() { at -= 1; }
                lines.insert(at, new_line);
            }
            None => {
                while lines.last().is_some_and(|l| l.trim().is_empty()) { lines.pop(); }
                if !lines.is_empty() { lines.push(String::new()); }
                lines.push(hdr);
                lines.push(new_line);
            }
        }
    }
    lines.join("\n") + "\n"
}

/// Reorders config.ini by section (when opening it to edit by hand). The user's loose comments stay
/// on top in order; values don't change.
pub fn sort_config() {
    edit_config_text(|old| (!old.is_empty()).then(|| sorted(old)));
}

fn sorted(old: &str) -> String {
    let mut loose: Vec<&str> = Vec::new();
    let mut by_section: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for l in old.lines() {
        match key_of(l) {
            Some(k) => {
                if seen.contains(&k) { continue; }
                seen.push(k);
                let s = section(k);
                match by_section.iter_mut().find(|x| x.0 == s) { Some(x) => x.1.push(l.trim()), None => by_section.push((s, vec![l.trim()])) }
            }
            None if l.trim().starts_with("# ---- ") || l.trim().is_empty() => {}
            None => loose.push(l),
        }
    }
    // Sections in fixed order, General last
    let order: Vec<&str> = SECTIONS.iter().map(|s| s.0).chain(Some("General")).collect();
    by_section.sort_by_key(|x| order.iter().position(|o| *o == x.0));
    let mut out: Vec<String> = loose.iter().map(|s| s.to_string()).collect();
    for (s, ls) in by_section {
        if !out.is_empty() { out.push(String::new()); }
        out.push(header(s));
        out.extend(ls.iter().map(|l| l.to_string()));
    }
    out.join("\n") + "\n"
}

/// Removes `k` from config.ini (back to its default).
pub fn remove_config_value(k: &str) {
    edit_config_text(|old| {
        if old.is_empty() { return None; }
        Some(without_value(old, k))
    });
}

pub fn edit_config() {
    sort_config();
    let p = config_path();
    if !std::path::Path::new(&p).exists() {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(&p, "# Ciudad para el tiempo (o usa lat = ... y lon = ...)\nciudad = Madrid\n");
        invalidate_config_cache();
    }
    open_args("notepad.exe", &format!("\"{p}\""));
}

#[cfg(test)]
mod config_cache_tests {
    #[test]
    fn rereads_when_the_file_changes() {
        let d = std::env::temp_dir().join(format!("glassbar-cfg-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let p = d.join("config.ini");
        let ps = p.to_string_lossy().to_string();
        std::fs::write(&p, "a = 1\n").unwrap();
        assert_eq!(super::cached_read(&ps, str::to_string).as_deref(), Some("a = 1\n"));
        // Different size: noticed without invalidating
        std::fs::write(&p, "a = 22\n").unwrap();
        assert_eq!(super::cached_read(&ps, str::to_string).as_deref(), Some("a = 22\n"));
        // Same size: the explicit invalidation covers a write within the same timestamp
        std::fs::write(&p, "a = 33\n").unwrap();
        super::invalidate_config_cache();
        assert_eq!(super::cached_read(&ps, str::to_string).as_deref(), Some("a = 33\n"));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(super::cached_read(&ps, str::to_string), None);
    }
}

#[cfg(test)]
mod section_tests {
    use super::*;

    #[test]
    fn sorts_and_places() {
        let old_text = "# mi nota\nciudad = Madrid\nbarra_velo = 1\nacento = 3\nbarra_titulo = 1\nciudad = Otra\nfoo = 2\n";
        let o = sorted(old_text);
        assert_eq!(o, "# mi nota\n\n# ---- Barra\nbarra_velo = 1\nbarra_titulo = 1\n\n# ---- Aspecto\nacento = 3\n\n# ---- Tiempo\nciudad = Madrid\n\n# ---- General\nfoo = 2\n");
        // Sorting twice changes nothing
        assert_eq!(sorted(&o), o);
        // New key: end of its section; existing: in place
        let a = with_value(&o, "barra_solida", "1");
        assert!(a.contains("barra_titulo = 1\nbarra_solida = 1\n\n# ---- Aspecto"));
        let b = with_value(&a, "ciudad", "Oviedo");
        assert!(b.contains("# ---- Tiempo\nciudad = Oviedo\n") && !b.contains("Madrid"));
        // Missing section: created at the end
        let c = with_value("ciudad = X\n", "dock_sigue", "1");
        assert_eq!(c, "ciudad = X\n\n# ---- Dock\ndock_sigue = 1\n");
        // Exact prefixes: "lat" doesn't take "latido"
        assert_eq!(section("latido"), "General");
        assert_eq!(section("atajo_buscar"), "Atajos");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// Test's own temp folder (acts as %APPDATA%; the real one is never touched).
    fn tmp_appdata(tag: &str) -> PathBuf {
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("glassbar-migra-{tag}-{}-{ns}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(p: &Path, s: &str) { std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, s).unwrap(); }
    fn read(p: &Path) -> String { std::fs::read_to_string(p).unwrap() }

    #[test]
    fn migrates_by_copying_once_and_keeps_old() {
        let a = tmp_appdata("copia");
        let old = a.join("macbar");
        write(&old.join("config.ini"), "acento = #3B82F5\n");
        write(&old.join("perfiles").join("Trabajo").join("widgets.ini"), "x = 1\n");
        write(&old.join("noticias_img").join("a.bin"), "img");

        assert!(migrate_legacy_data(&a).unwrap());
        let new = a.join("glassbar");
        assert_eq!(read(&new.join("config.ini")), "acento = #3B82F5\n");
        assert_eq!(read(&new.join("perfiles").join("Trabajo").join("widgets.ini")), "x = 1\n");
        assert_eq!(read(&new.join("noticias_img").join("a.bin")), "img");
        // The old one is intact (it's the backup) and no temp folder remains
        assert_eq!(read(&old.join("config.ini")), "acento = #3B82F5\n");
        assert!(old.join("perfiles").join("Trabajo").join("widgets.ini").is_file());
        assert!(!a.join("glassbar.migrando").exists());

        // Second time: the new one exists; no recopy and later changes aren't overwritten
        write(&new.join("config.ini"), "acento = #EC4899\n");
        write(&old.join("config.ini"), "acento = #22C55E\n");
        write(&old.join("nuevo_en_la_vieja.txt"), "no debe llegar");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert_eq!(read(&new.join("config.ini")), "acento = #EC4899\n");
        assert!(!new.join("nuevo_en_la_vieja.txt").exists());
        let _ = std::fs::remove_dir_all(&a);
    }

    #[test]
    fn never_overwrites_existing_new_folder() {
        let a = tmp_appdata("existe");
        write(&a.join("macbar").join("config.ini"), "viejo\n");
        write(&a.join("glassbar").join("config.ini"), "nuevo\n");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert_eq!(read(&a.join("glassbar").join("config.ini")), "nuevo\n");
        // Even empty: existing is enough to skip migration
        let b = tmp_appdata("vacia");
        write(&b.join("macbar").join("config.ini"), "viejo\n");
        std::fs::create_dir_all(b.join("glassbar")).unwrap();
        assert!(!migrate_legacy_data(&b).unwrap());
        assert!(!b.join("glassbar").join("config.ini").exists());
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn no_old_folder_is_noop_and_cleans_interrupted_attempt() {
        let a = tmp_appdata("nada");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert!(!a.join("glassbar").exists());
        // An interrupted attempt leaves `glassbar.migrando`: it's redone from scratch
        write(&a.join("macbar").join("config.ini"), "bueno\n");
        write(&a.join("glassbar.migrando").join("config.ini"), "a medias");
        write(&a.join("glassbar.migrando").join("basura.txt"), "x");
        assert!(migrate_legacy_data(&a).unwrap());
        assert_eq!(read(&a.join("glassbar").join("config.ini")), "bueno\n");
        assert!(!a.join("glassbar").join("basura.txt").exists());
        assert!(!a.join("glassbar.migrando").exists());
        let _ = std::fs::remove_dir_all(&a);
    }

    #[test]
    fn autostart_plan_cases() {
        let cmd = "\"C:\\Apps\\glassbar.exe\"";
        // No old entry: nothing changes (autostart isn't enabled if the user didn't have it)
        assert_eq!(autostart_plan(None, None, cmd), (None, false));
        assert_eq!(autostart_plan(None, Some("\"C:\\x\\glassbar.exe\""), cmd), (None, false));
        // Old macbar entry: moves to Glassbar with the current exe and the old one is removed
        assert_eq!(autostart_plan(Some("\"C:\\Apps\\macbar.exe\""), None, cmd), (Some(cmd.to_string()), true));
        // Both: keep Glassbar's and remove the old one (so two bars don't start)
        assert_eq!(autostart_plan(Some("\"C:\\Apps\\macbar.exe\""), Some("\"D:\\glassbar.exe\""), cmd), (None, true));
    }

    #[test]
    fn write_atomic_replaces_whole_and_leaves_no_temp() {
        let d = tmp_appdata("atomica");
        let p = d.join("sub").join("config.ini");
        write_atomic(&p, b"a = 1\n").unwrap();
        assert_eq!(read(&p), "a = 1\n");
        write_atomic(&p, b"b = 2\n").unwrap();
        assert_eq!(read(&p), "b = 2\n");
        let left: Vec<_> = std::fs::read_dir(p.parent().unwrap()).unwrap().filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        assert_eq!(left.len(), 1, "sin temporales: {left:?}");
        // Concurrent writers never interleave: the file is always one of the full texts
        let hs: Vec<_> = (0..8).map(|i| { let p = p.clone(); std::thread::spawn(move || write_atomic(&p, format!("k = {i}\n").repeat(500).as_bytes())) }).collect();
        for h in hs { let _ = h.join().unwrap(); }
        let t = read(&p);
        let first = t.lines().next().unwrap().to_string();
        assert!(t.lines().count() == 500 && t.lines().all(|l| l == first));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn read_text_missing_empty_and_ansi_lossy() {
        let d = tmp_appdata("lectura");
        assert_eq!(read_text(d.join("no.ini")).unwrap(), "");
        std::fs::write(d.join("ansi.ini"), b"ciudad = Gij\xF3n\nacento = #3B82F5\n").unwrap();
        let t = read_text(d.join("ansi.ini")).unwrap();
        assert!(t.contains("acento = #3B82F5") && t.starts_with("ciudad = Gij"));
        // A folder in place of the file is an error (not "empty"), so nothing gets overwritten
        assert!(read_text(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn output_timeout_reads_and_kills() {
        use std::time::{Duration, Instant};
        let o = output_timeout(std::process::Command::new("cmd").args(["/c", "echo hola"]), Duration::from_secs(10)).unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("hola"));
        let t = Instant::now();
        use std::os::windows::process::CommandExt;
        // Own hidden console: other tests may send Ctrl+C to the shared one
        let e = output_timeout(std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000), Duration::from_millis(300)).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::TimedOut);
        assert!(t.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn seconds_line_up() {
        assert_eq!([0, 250, 800, 801, 999].map(second_wait), [1000, 750, 200, 1199, 1001]);
    }

    #[test]
    fn signal_wakes_and_clears() {
        static S: Signal = Signal::new();
        S.set();
        S.wait();
        let t = std::time::Instant::now();
        let j = std::thread::spawn(|| { std::thread::sleep(std::time::Duration::from_millis(60)); S.set(); });
        S.wait();
        assert!(t.elapsed() >= std::time::Duration::from_millis(50));
        j.join().unwrap();
    }

    #[test]
    fn await_timeout_returns_or_gives_up() {
        use std::time::{Duration, Instant};
        use windows_future::IAsyncOperation;
        assert_eq!(await_timeout(Ok(IAsyncOperation::<i32>::ready(Ok(7))), Duration::from_secs(1)).unwrap(), 7);
        assert_eq!(await_timeout(Ok(IAsyncOperation::<i32>::spawn(|| { std::thread::sleep(Duration::from_millis(50)); Ok(8) })), Duration::from_secs(5)).unwrap(), 8);
        let t = Instant::now();
        let e = await_timeout(Ok(IAsyncOperation::<i32>::spawn(|| { std::thread::sleep(Duration::from_secs(3)); Ok(9) })), Duration::from_millis(200)).unwrap_err();
        assert_eq!(e.code(), ERROR_TIMEOUT.to_hresult());
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn several_values_in_one_pass() {
        let old = "# ---- Tiempo\nciudad = Madrid\n";
        let t = [("acento", Some("#EC4899")), ("ciudad", None), ("lat", Some("1"))].iter().fold(old.to_string(), |t, (k, v)| match v { Some(v) => with_value(&t, k, v), None => without_value(&t, k) });
        assert!(t.contains("acento = #EC4899") && t.contains("lat = 1") && !t.contains("ciudad"));
        assert_eq!(without_value("a = 1\n", "b"), "a = 1\n");
    }
}

/// Opens with an Explorer verb: "properties", "openas", "runas"…
pub fn verb(target: &str, verb: &str) {
    use windows::Win32::UI::Shell::*;
    let (t, v) = (HSTRING::from(target), HSTRING::from(verb));
    let mut sei = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(v.as_ptr()), lpFile: PCWSTR(t.as_ptr()), nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe { let _ = ShellExecuteExW(&mut sei); }
}
