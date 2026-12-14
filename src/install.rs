//! Per-user install with no separate installer: the exe copies itself to `%LOCALAPPDATA%\Programs\Glassbar` and
//! registers under HKCU. Test mode: `MACBAR_INSTALAR_RAIZ=<dir>` redirects files and registry into `<dir>`.

use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// App name in the registry, folder and shortcut.
pub const NOMBRE: &str = "Glassbar";
/// Publisher shown in "Installed apps".
pub const EDITOR: &str = "Pelayo Naredo";
/// config.ini key holding the "try without installing" choice.
const CHOICE_KEY: &str = "instalacion";

// Paths (real or test)
/// Test mode root (`MACBAR_INSTALAR_RAIZ`), if set.
pub fn raiz_prueba() -> Option<PathBuf> {
    std::env::var_os("MACBAR_INSTALAR_RAIZ").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Where each part of the install lives.
#[derive(Clone, Debug)]
pub struct Rutas {
    /// Install folder and installed exe.
    pub dir: PathBuf,
    pub exe: PathBuf,
    /// Start menu shortcut.
    pub acceso: PathBuf,
    /// `%APPDATA%` (holding `glassbar` and the legacy `macbar`).
    pub appdata: PathBuf,
    /// Registry base key under HKCU (Windows' or the test one).
    pub reg: String,
    /// Where classes (the `glassbar://` protocol) go under HKCU.
    pub clases: String,
}

impl Rutas {
    pub fn clave_desinstalar(&self) -> String { format!("{}\\Uninstall\\{NOMBRE}", self.reg) }
    pub fn clave_run(&self) -> String { format!("{}\\Run", self.reg) }
    pub fn clave_runonce(&self) -> String { format!("{}\\RunOnce", self.reg) }
    pub fn clave_protocolo(&self) -> String { format!("{}\\glassbar", self.clases) }
}

/// Install paths: Windows' or, in test mode, all inside the test folder.
pub fn rutas() -> Rutas { paths_for(raiz_prueba()) }

fn paths_for(root: Option<PathBuf>) -> Rutas {
    let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
    let (programs, start_menu, appdata, reg, classes) = match root {
        Some(r) => (r.join("Programs"), r.join("StartMenu"), r.join("AppData"), "Software\\GlassbarPrueba".to_string(), "Software\\GlassbarPrueba\\Classes".to_string()),
        None => {
            let appdata = env("APPDATA");
            (env("LOCALAPPDATA").join("Programs"), appdata.join("Microsoft\\Windows\\Start Menu\\Programs"), appdata, "Software\\Microsoft\\Windows\\CurrentVersion".to_string(), "Software\\Classes".to_string())
        }
    };
    let dir = programs.join(NOMBRE);
    Rutas { exe: dir.join("glassbar.exe"), dir, acceso: start_menu.join(format!("{NOMBRE}.lnk")), appdata, reg, clases: classes }
}

/// `Run` key (start with Windows) used by `sys`: real or test.
pub fn clave_run() -> String { rutas().clave_run() }

/// This process's exe.
pub fn exe_actual() -> PathBuf { std::env::current_exe().unwrap_or_default() }

/// Is this process the installed copy?
pub fn instalada() -> bool {
    static I: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *I.get_or_init(|| misma_ruta(&exe_actual().to_string_lossy(), &rutas().exe.to_string_lossy()))
}

// Decisions (pure)
/// `major.minor.patch` version (accepts "v0.9.0", "0.9", "1.2.3-beta"; anything else is None).
pub fn version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let s = s.split(['-', '+', ' ']).next()?;
    let mut it = s.split('.');
    let a = it.next()?.parse().ok()?;
    let b = match it.next() { Some(x) => x.parse().ok()?, None => 0 };
    let c = match it.next() { Some(x) => x.parse().ok()?, None => 0 };
    if it.next().is_some() { return None; }
    Some((a, b, c))
}

/// Whether two Windows paths are the same (ignoring case, slash style and the `\\?\` prefix).
pub fn misma_ruta(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().trim_start_matches(r"\\?\").replace('/', "\\");
        s.trim_end_matches('\\').to_lowercase()
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

/// Freshly built exe (`...\target\...\release\glassbar.exe`)? Nothing is offered to those unprompted.
pub fn de_desarrollo(exe: &str) -> bool {
    let p = Path::new(exe);
    let parent = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    (parent == "release" || parent == "debug") && p.ancestors().skip(2).any(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target")))
}

/// What is known at startup to decide what to show.
#[derive(Clone, Debug, Default)]
pub struct Entrada {
    /// This process's exe and where the installed one would be.
    pub actual: String,
    pub instalado: String,
    /// Does the installed exe exist, and the version the registry reports.
    pub hay_instalada: bool,
    pub version_instalada: Option<String>,
    /// This exe's version.
    pub propia: String,
    /// Are there earlier settings (`%APPDATA%\glassbar` or `%APPDATA%\macbar`)?
    pub hay_ajustes: bool,
    /// Chose "try without installing" (or "not now") before?
    pub probar: bool,
    /// Freshly built exe?
    pub desarrollo: bool,
    /// Explicitly requested (`--instalar` or the Settings button).
    pub forzar: bool,
}

/// What to do at startup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pantalla {
    /// Start the bar without asking.
    Nada,
    /// This same version is installed: open it (closing others first if explicitly requested).
    AbrirInstalada { cerrar: bool },
    /// First run: welcome with "Install" and "Try without installing".
    Bienvenida,
    /// Already used as a loose exe: offer to move it into place.
    Mover,
    /// An older version (or unknown version) is installed.
    Actualizar { de: String },
    /// A newer one is installed: never downgrade silently.
    MasVieja { instalada: String },
}

pub fn decidir(e: &Entrada) -> Pantalla {
    if misma_ruta(&e.actual, &e.instalado) { return Pantalla::Nada; }
    if e.desarrollo && !e.forzar { return Pantalla::Nada; }
    if e.hay_instalada {
        let vi = e.version_instalada.as_deref().unwrap_or("");
        let own = version(&e.propia).unwrap_or((0, 0, 0));
        return match version(vi) {
            Some(v) if v > own => Pantalla::MasVieja { instalada: vi.trim().trim_start_matches(['v', 'V']).to_string() },
            Some(v) if v == own => Pantalla::AbrirInstalada { cerrar: e.forzar },
            // No recorded version (registry edited by hand): treat as older
            _ => Pantalla::Actualizar { de: if vi.trim().is_empty() { "?".into() } else { vi.trim().trim_start_matches(['v', 'V']).to_string() } },
        };
    }
    if e.forzar { return if e.hay_ajustes { Pantalla::Mover } else { Pantalla::Bienvenida }; }
    if e.probar { return Pantalla::Nada; }
    if e.hay_ajustes { Pantalla::Mover } else { Pantalla::Bienvenida }
}

/// Quoted path (for the registry and command lines).
pub fn comillas(p: &str) -> String { format!("\"{}\"", p.trim_matches('"')) }

/// `UninstallString` and `QuietUninstallString`.
pub fn orden_desinstalar(exe: &str, quiet: bool) -> String {
    format!("{} --desinstalar{}", comillas(exe), if quiet { " --silencioso" } else { "" })
}

/// `cmd` line that deletes the install folder once the exe has exited: retries every second (up to 30 times),
/// then removes the `RunOnce` fallback entry. No `exit /b` inside the `for`: it broke the loop on first failure.
pub fn orden_borrado(dir: &str, runonce_key: &str) -> String {
    let d = comillas(dir);
    format!(
        "(for /l %i in (1,1,30) do @if exist {d} (ping -n 2 127.0.0.1 >nul & rd /s /q {d} 2>nul)) & if not exist {d} reg delete {} /v GlassbarLimpieza /f >nul 2>&1",
        comillas(&format!("HKCU\\{runonce_key}"))
    )
}

/// `RunOnce` fallback entry: if the folder could not be deleted on exit, it is deleted at next sign-in.
pub fn orden_borrado_respaldo(dir: &str) -> String { format!("cmd.exe /d /s /c \"rd /s /q {}\"", comillas(dir)) }

/// Only delete a folder named like ours (never an empty path or anything else).
pub fn carpeta_borrable(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(NOMBRE)) && dir.parent().is_some_and(|p| !p.as_os_str().is_empty())
}

/// Size in KB for `EstimatedSize` (rounded up).
pub fn kb(bytes: u64) -> u32 { bytes.div_ceil(1024).min(u32::MAX as u64) as u32 }

// Real state
fn reg_read(key: &str, value: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        let n = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// Installed version per the registry.
pub fn version_instalada() -> Option<String> { reg_read(&rutas().clave_desinstalar(), "DisplayVersion") }

/// Chose "try without installing"?
pub fn probar_recordado() -> bool { crate::sys::config_value(CHOICE_KEY).is_some_and(|v| v.eq_ignore_ascii_case("probar")) }

/// Records "try without installing" so we do not ask again.
pub fn recordar_probar() { crate::sys::set_config_value(CHOICE_KEY, "probar"); }

pub fn entrada(forzar: bool) -> Entrada {
    let r = rutas();
    let actual = exe_actual().to_string_lossy().to_string();
    Entrada {
        desarrollo: de_desarrollo(&actual),
        actual,
        instalado: r.exe.to_string_lossy().to_string(),
        hay_instalada: r.exe.is_file(),
        version_instalada: version_instalada(),
        propia: env!("CARGO_PKG_VERSION").to_string(),
        hay_ajustes: r.appdata.join("glassbar").exists() || r.appdata.join(crate::sys::LEGACY_DIR).exists(),
        probar: probar_recordado(),
        forzar,
    }
}

// Running instances
/// Bar windows of other Glassbar processes (in test mode, only those inside its folder).
fn instances() -> Vec<(HWND, u32, String)> {
    let root = raiz_prueba().map(|r| r.to_string_lossy().to_lowercase());
    let me = std::process::id();
    let mut v: Vec<(HWND, u32, String)> = Vec::new();
    unsafe {
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, windows::core::w!("GlassbarWindow"), PCWSTR::null()) {
            if h.0.is_null() { break; }
            after = Some(h);
            let pid = crate::sys::window_pid(h);
            if pid == me || v.iter().any(|x| x.1 == pid) { continue; }
            let Some(path) = crate::sys::process_path(pid) else { continue };
            if let Some(r) = &root { if !path.to_lowercase().starts_with(r.as_str()) { continue; } }
            v.push((h, pid, path));
            if v.len() > 16 { break; }
        }
    }
    v
}

/// Is any Glassbar open (that would be closed)?
pub fn hay_instancias() -> bool { !instances().is_empty() }

/// Closes open Glassbars as "Quit" would (restoring the Windows taskbar if the Dock hid it). Waits up to 10 s
/// each, then kills it and restores the taskbar. Returns the closed exes (to reopen if something fails).
pub fn cerrar_instancias() -> Vec<PathBuf> {
    let v = instances();
    let mut closed = Vec::new();
    for (h, pid, path) in v {
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok();
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            if let Some(p) = process {
                if WaitForSingleObject(p, 10_000) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(p, 0);
                    let _ = WaitForSingleObject(p, 3_000);
                    // What its clean exit would have done: make the Windows taskbar visible
                    if raiz_prueba().is_none() {
                        crate::dock::on_crash();
                        if crate::bar_bottom() { crate::windows_taskbar(true); }
                    }
                }
                let _ = CloseHandle(p);
            }
        }
        closed.push(PathBuf::from(path));
    }
    closed
}

/// Launches an exe (no wait). In test mode the installed copy does not start the bar: it gets
/// `--comprobar-instalacion`, which only records the launch.
pub fn lanzar(exe: &Path, restart: bool) -> bool {
    let mut c = std::process::Command::new(exe);
    if let Some(d) = exe.parent() { c.current_dir(d); }
    if raiz_prueba().is_some() { c.arg("--comprobar-instalacion"); } else if restart { c.arg("--reinicio"); }
    c.spawn().is_ok()
}

/// `--comprobar-instalacion` (test mode): writes which exe was opened to `<root>\lanzada.txt` and exits.
pub fn comprobar_instalacion() {
    if let Some(r) = raiz_prueba() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = std::fs::write(r.join("lanzada.txt"), format!("{}\n{}\n", exe_actual().display(), args.join(" ")));
    }
}

// Registry
fn reg_write(key: &str, values: &[(&str, RegValue)]) -> Result<(), String> {
    unsafe {
        let mut k = HKEY::default();
        let e = RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None);
        if e != ERROR_SUCCESS { return Err(format!("registro {key}: {e:?}")); }
        let mut res = Ok(());
        for (n, v) in values {
            let e = match v {
                RegValue::Text(s) => {
                    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
                    RegSetValueExW(k, &HSTRING::from(*n), None, REG_SZ, Some(std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2)))
                }
                RegValue::Dword(d) => RegSetValueExW(k, &HSTRING::from(*n), None, REG_DWORD, Some(&d.to_le_bytes())),
            };
            if e != ERROR_SUCCESS && res.is_ok() { res = Err(format!("registro {key}\\{n}: {e:?}")); }
        }
        let _ = RegCloseKey(k);
        res
    }
}

enum RegValue { Text(String), Dword(u32) }

fn reg_delete_value(key: &str, value: &str) {
    unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(value)); }
}

/// Adds the app to "Installed apps" (per user).
fn register_uninstall(r: &Rutas) -> Result<(), String> {
    let exe = r.exe.to_string_lossy().to_string();
    let size = std::fs::metadata(&r.exe).map(|m| m.len()).unwrap_or(0);
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    reg_write(&r.clave_desinstalar(), &[
        ("DisplayName", RegValue::Text(NOMBRE.into())),
        ("DisplayVersion", RegValue::Text(env!("CARGO_PKG_VERSION").into())),
        ("Publisher", RegValue::Text(EDITOR.into())),
        ("DisplayIcon", RegValue::Text(exe.clone())),
        ("InstallLocation", RegValue::Text(r.dir.to_string_lossy().to_string())),
        ("InstallDate", RegValue::Text(format!("{}{:02}{:02}", t.wYear, t.wMonth, t.wDay))),
        ("URLInfoAbout", RegValue::Text(env!("CARGO_PKG_REPOSITORY").into())),
        ("EstimatedSize", RegValue::Dword(kb(size))),
        ("NoModify", RegValue::Dword(1)),
        ("NoRepair", RegValue::Dword(1)),
        ("UninstallString", RegValue::Text(orden_desinstalar(&exe, false))),
        ("QuietUninstallString", RegValue::Text(orden_desinstalar(&exe, true))),
    ])
}

/// `glassbar://...` links (the gallery's "Install" buttons), opened by the installed exe.
fn register_protocol(r: &Rutas) -> Result<(), String> {
    let exe = r.exe.to_string_lossy().to_string();
    let base = r.clave_protocolo();
    reg_write(&base, &[("", RegValue::Text("URL:Glassbar".into())), ("URL Protocol", RegValue::Text(String::new()))])?;
    reg_write(&format!("{base}\\DefaultIcon"), &[("", RegValue::Text(format!("{},0", comillas(&exe))))])?;
    reg_write(&format!("{base}\\shell\\open\\command"), &[("", RegValue::Text(format!("{} --enlace \"%1\"", comillas(&exe))))])
}

/// On startup of the installed exe: adds the protocol if this install predates it.
pub fn asegurar_protocolo() {
    let r = rutas();
    if !misma_ruta(&exe_actual().to_string_lossy(), &r.exe.to_string_lossy()) { return; }
    if reg_read(&format!("{}\\shell\\open\\command", r.clave_protocolo()), "").is_some_and(|v| v.contains(&*r.exe.to_string_lossy())) { return; }
    let _ = register_protocol(&r);
}

/// Start menu shortcut.
fn create_shortcut(exe: &Path, lnk: &Path) -> Result<(), String> {
    use windows::core::Interface;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    if let Some(d) = lnk.parent() { std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?; }
    unsafe {
        // Fine on any thread: if COM was already initialized it stays valid
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("acceso: {e}"))?;
        sl.SetPath(&HSTRING::from(exe.as_os_str())).map_err(|e| format!("acceso: {e}"))?;
        if let Some(d) = exe.parent() { let _ = sl.SetWorkingDirectory(&HSTRING::from(d.as_os_str())); }
        let _ = sl.SetDescription(&HSTRING::from(crate::i18n::t("Barra de menús estilo macOS para Windows 11")));
        let _ = sl.SetIconLocation(&HSTRING::from(exe.as_os_str()), 0);
        let pf: IPersistFile = sl.cast().map_err(|e| format!("acceso: {e}"))?;
        pf.Save(&HSTRING::from(lnk.as_os_str()), true).map_err(|e| format!("{}: {e}", lnk.display()))?;
    }
    Ok(())
}

/// Copies the exe into place via `glassbar.exe.nuevo`, then swaps it in (retrying while busy; as a last resort
/// the old one is renamed to `glassbar.viejo.exe` and deleted later).
fn copy_exe(src: &Path, dst: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let staged = dst.with_extension("exe.nuevo");
    std::fs::copy(src, &staged).map_err(|e| format!("{}: {e}", staged.display()))?;
    let move_file = |a: &Path, b: &Path| unsafe { MoveFileExW(&HSTRING::from(a.as_os_str()), &HSTRING::from(b.as_os_str()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH).is_ok() };
    for _ in 0..40 {
        if move_file(&staged, dst) { return Ok(()); }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    // An exe in use cannot be overwritten, but it can be renamed
    let old = dst.with_file_name("glassbar.viejo.exe");
    if move_file(dst, &old) && move_file(&staged, dst) { return Ok(()); }
    let _ = std::fs::remove_file(&staged);
    Err(crate::i18n::tf("El archivo {} está en uso", &[&dst.display()]))
}

/// Leftovers of a previous update (the old exe set aside), deleted when the installed copy starts.
pub fn limpiar_restos() {
    if !instalada() { return; }
    let r = rutas();
    let _ = std::fs::remove_file(r.dir.join("glassbar.viejo.exe"));
    let _ = std::fs::remove_file(r.dir.join("glassbar.exe.nuevo"));
}

/// Installs (or updates, or moves) this exe and returns the installed path. `autostart`: start with Windows
/// (None: leave as is, for updates). Closes running Glassbars first and relaunches them if something fails.
pub fn instalar(autostart: Option<bool>) -> Result<PathBuf, String> {
    let r = rutas();
    let src = exe_actual();
    let closed = cerrar_instancias();
    let res = (|| {
        if !misma_ruta(&src.to_string_lossy(), &r.exe.to_string_lossy()) {
            std::fs::create_dir_all(&r.dir).map_err(|e| format!("{}: {e}", r.dir.display()))?;
            copy_exe(&src, &r.exe)?;
        }
        create_shortcut(&r.exe, &r.acceso)?;
        register_uninstall(&r)?;
        let _ = register_protocol(&r);
        Ok(())
    })();
    if let Err(e) = res {
        for exe in closed { lanzar(&exe, true); }
        return Err(e);
    }
    let on = autostart.unwrap_or_else(crate::sys::autostart_enabled);
    // Always point at the installed exe; the old macbar entry is redundant (already counted in `on`)
    crate::sys::set_autostart_exe(on, &r.exe);
    crate::sys::quitar_arranque_viejo();
    Ok(r.exe)
}

/// Should a moved install start with Windows? Whatever it had: the Glassbar entry or the macbar one.
pub fn arranque_actual() -> bool { crate::sys::autostart_enabled() || crate::sys::autostart_viejo() }

/// Folder left to delete on exit (the running exe is inside it).
static PENDING_DELETE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Uninstalls: closes running Glassbars, removes autostart, the shortcut and the "Installed apps" entry,
/// optionally the settings, and the install folder (on exit if this exe is inside it: see `al_salir`).
pub fn desinstalar(delete_settings: bool) -> Result<(), String> {
    let r = rutas();
    cerrar_instancias();
    crate::sys::set_autostart_exe(false, &r.exe);
    crate::sys::quitar_arranque_viejo();
    let _ = std::fs::remove_file(&r.acceso);
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(r.clave_desinstalar())); }
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(r.clave_protocolo())); }
    if delete_settings {
        for d in ["glassbar", "glassbar.migrando"] {
            let p = r.appdata.join(d);
            if p.exists() { std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?; }
        }
    }
    if r.dir.exists() && carpeta_borrable(&r.dir) {
        let inside = exe_actual().starts_with(&r.dir) || exe_actual().to_string_lossy().to_lowercase().starts_with(&r.dir.to_string_lossy().to_lowercase());
        if inside || std::fs::remove_dir_all(&r.dir).is_err() { *PENDING_DELETE.lock().unwrap() = Some(r.dir.clone()); }
    }
    Ok(())
}

/// After uninstalling, on exit: a hidden `cmd` waits for this exe to close and deletes the folder.
/// A `RunOnce` entry retries at next sign-in in case that fails.
pub fn al_salir() {
    use std::os::windows::process::CommandExt;
    let Some(dir) = PENDING_DELETE.lock().unwrap().take() else { return };
    if !carpeta_borrable(&dir) { return; }
    let r = rutas();
    let d = dir.to_string_lossy().to_string();
    let _ = reg_write(&r.clave_runonce(), &[("GlassbarLimpieza", RegValue::Text(orden_borrado_respaldo(&d)))]);
    let spawned = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/d /s /c \"{}\"", orden_borrado(&d, &r.clave_runonce())))
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    // (test mode: record whether it launched)
    if let Some(root) = raiz_prueba() { let _ = std::fs::write(root.join("borrado.txt"), format!("{:?}\n", spawned.map(|c| c.id()))); }
}

/// Removes the `RunOnce` fallback entry (used by the test-mode test to leave nothing behind).
#[allow(dead_code)]
pub fn quitar_respaldo() { reg_delete_value(&rutas().clave_runonce(), "GlassbarLimpieza"); }

/// Settings' "Install Glassbar" button: runs this exe with `--instalar` (its window).
pub fn abrir_instalador() {
    let _ = std::process::Command::new(exe_actual()).arg("--instalar").spawn();
}

// Command line
fn arg(a: &str) -> bool { std::env::args().any(|x| x == a) }

/// `--instalar --silencioso [--sin-arranque]`: installs without a window. Exit: 0 ok, 1 failed, 3 newer installed.
pub fn instalar_silencioso() -> i32 {
    let e = entrada(true);
    if let Pantalla::MasVieja { .. } = decidir(&e) { return 3; }
    let was_running = hay_instancias();
    // (when updating from Glassbar itself, autostart is left as it was)
    let autostart = if arg("--mantener-arranque") { None } else { Some(!arg("--sin-arranque")) };
    match instalar(autostart) {
        Ok(exe) => { if was_running { lanzar(&exe, true); } 0 }
        Err(_) => 1,
    }
}

/// `--desinstalar --silencioso [--borrar-ajustes]`: without asking.
pub fn desinstalar_silencioso() -> i32 {
    let r = desinstalar(arg("--borrar-ajustes"));
    al_salir();
    if r.is_ok() { 0 } else { 1 }
}


// Test mode
/// `--instancia-prueba` (test mode only): a fake "running Glassbar" with a hidden bar-class window, to check
/// that install, update and uninstall close it as Quit would. Writes `<root>\instancia_cerrada.txt` on close.
pub fn instancia_prueba() {
    unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            if msg == WM_DESTROY {
                if let Some(r) = raiz_prueba() { let _ = std::fs::write(r.join("instancia_cerrada.txt"), format!("{}\n", exe_actual().display())); }
                PostQuitMessage(0);
                return LRESULT(0);
            }
            DefWindowProcW(h, msg, wp, lp)
        }
    }
    if raiz_prueba().is_none() { return; }
    unsafe {
        let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
        let class = windows::core::w!("GlassbarWindow");
        let wc = WNDCLASSW { lpfnWndProc: Some(wnd_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let Ok(_h) = CreateWindowExW(WS_EX_TOOLWINDOW, class, windows::core::w!("Glassbar"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None) else { return };
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() { DispatchMessageW(&msg); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e() -> Entrada {
        Entrada {
            actual: r"C:\Users\ana\Downloads\glassbar.exe".into(),
            instalado: r"C:\Users\ana\AppData\Local\Programs\Glassbar\glassbar.exe".into(),
            propia: "0.9.0".into(),
            ..Entrada::default()
        }
    }

    #[test]
    fn versions() {
        assert_eq!(version("0.9.0"), Some((0, 9, 0)));
        assert_eq!(version("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(version(" 1.2 "), Some((1, 2, 0)));
        assert_eq!(version("2"), Some((2, 0, 0)));
        assert_eq!(version("1.2.3-beta.1"), Some((1, 2, 3)));
        assert_eq!(version(""), None);
        assert_eq!(version("1.x"), None);
        assert_eq!(version("1.2.3.4"), None);
        assert!(version("0.10.0") > version("0.9.9"));
        assert!(version("1.0.0") > version("0.99.99"));
        assert_eq!(version("0.9"), version("0.9.0"));
    }

    #[test]
    fn equal_paths() {
        assert!(misma_ruta(r"C:\A\Glassbar\glassbar.exe", r"c:\a\glassbar\GLASSBAR.EXE"));
        assert!(misma_ruta(r"\\?\C:\A\glassbar.exe", "C:/A/glassbar.exe"));
        assert!(!misma_ruta(r"C:\A\glassbar.exe", r"C:\B\glassbar.exe"));
        assert!(!misma_ruta("", ""));
    }

    #[test]
    fn dev_exes() {
        assert!(de_desarrollo(r"C:\src\macbar\target\release\glassbar.exe"));
        assert!(de_desarrollo(r"C:\src\macbar\target\instalador\release\glassbar.exe"));
        assert!(de_desarrollo(r"C:\src\macbar\TARGET\debug\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\Downloads\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\release\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\AppData\Local\Programs\Glassbar\glassbar.exe"));
    }

    #[test]
    fn first_run_and_try() {
        assert_eq!(decidir(&e()), Pantalla::Bienvenida);
        // "Try without installing" is remembered
        assert_eq!(decidir(&Entrada { probar: true, ..e() }), Pantalla::Nada);
        // ...unless explicitly requested
        assert_eq!(decidir(&Entrada { probar: true, forzar: true, ..e() }), Pantalla::Bienvenida);
        // Already installed and running from its place: nothing
        let mut x = e();
        x.actual = x.instalado.to_uppercase();
        x.hay_instalada = true;
        x.version_instalada = Some("0.1.0".into());
        assert_eq!(decidir(&x), Pantalla::Nada);
        // Freshly built: nothing, except with `--instalar`
        let dev = Entrada { actual: r"C:\src\target\release\glassbar.exe".into(), desarrollo: true, ..e() };
        assert_eq!(decidir(&dev), Pantalla::Nada);
        assert_eq!(decidir(&Entrada { forzar: true, ..dev }), Pantalla::Bienvenida);
    }

    #[test]
    fn earlier_users() {
        assert_eq!(decidir(&Entrada { hay_ajustes: true, ..e() }), Pantalla::Mover);
        assert_eq!(decidir(&Entrada { hay_ajustes: true, probar: true, ..e() }), Pantalla::Nada);
        assert_eq!(decidir(&Entrada { hay_ajustes: true, probar: true, forzar: true, ..e() }), Pantalla::Mover);
    }

    #[test]
    fn update_same_and_older() {
        let inst = |v: Option<&str>| Entrada { hay_instalada: true, version_instalada: v.map(str::to_string), ..e() };
        assert_eq!(decidir(&inst(Some("0.8.0"))), Pantalla::Actualizar { de: "0.8.0".into() });
        assert_eq!(decidir(&inst(Some("v0.8.3"))), Pantalla::Actualizar { de: "0.8.3".into() });
        assert_eq!(decidir(&inst(None)), Pantalla::Actualizar { de: "?".into() });
        assert_eq!(decidir(&inst(Some("basura"))), Pantalla::Actualizar { de: "basura".into() });
        assert_eq!(decidir(&inst(Some("0.9.0"))), Pantalla::AbrirInstalada { cerrar: false });
        assert_eq!(decidir(&Entrada { forzar: true, ..inst(Some("0.9")) }), Pantalla::AbrirInstalada { cerrar: true });
        assert_eq!(decidir(&inst(Some("0.10.0"))), Pantalla::MasVieja { instalada: "0.10.0".into() });
        // The "try" choice does not hide an update or a newer version
        assert_eq!(decidir(&Entrada { probar: true, ..inst(Some("0.8.0")) }), Pantalla::Actualizar { de: "0.8.0".into() });
        assert_eq!(decidir(&Entrada { probar: true, ..inst(Some("1.0.0")) }), Pantalla::MasVieja { instalada: "1.0.0".into() });
        // Installed exe missing but registry left behind: as if not installed
        assert_eq!(decidir(&Entrada { hay_instalada: false, version_instalada: Some("0.8.0".into()), ..e() }), Pantalla::Bienvenida);
    }

    #[test]
    fn registry_strings() {
        let exe = r"C:\Users\ana maria\AppData\Local\Programs\Glassbar\glassbar.exe";
        assert_eq!(comillas(exe), format!("\"{exe}\""));
        assert_eq!(comillas("\"C:\\x.exe\""), "\"C:\\x.exe\"");
        assert_eq!(orden_desinstalar(exe, false), format!("\"{exe}\" --desinstalar"));
        assert_eq!(orden_desinstalar(exe, true), format!("\"{exe}\" --desinstalar --silencioso"));
        let dir = r"C:\Users\ana maria\AppData\Local\Programs\Glassbar";
        let o = orden_borrado(dir, r"Software\Microsoft\Windows\CurrentVersion\RunOnce");
        assert!(o.contains(&format!("rd /s /q \"{dir}\"")));
        assert!(o.contains(&format!("if exist \"{dir}\" (ping")));
        assert!(o.contains(&format!(") & if not exist \"{dir}\" reg delete")));
        assert!(!o.contains("exit"));
        assert!(o.contains("reg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce\" /v GlassbarLimpieza /f"));
        // Quotes are balanced (cmd /s /c "..." strips only the outer pair)
        assert_eq!(o.matches('"').count() % 2, 0);
        assert_eq!(orden_borrado_respaldo(dir), format!("cmd.exe /d /s /c \"rd /s /q \"{dir}\"\""));
        assert_eq!(kb(0), 0);
        assert_eq!(kb(1), 1);
        assert_eq!(kb(2048), 2);
        assert_eq!(kb(2049), 3);
    }

    #[test]
    fn test_and_real_paths() {
        let r = paths_for(Some(PathBuf::from(r"C:\tmp\prueba")));
        assert_eq!(r.exe, PathBuf::from(r"C:\tmp\prueba\Programs\Glassbar\glassbar.exe"));
        assert_eq!(r.acceso, PathBuf::from(r"C:\tmp\prueba\StartMenu\Glassbar.lnk"));
        assert_eq!(r.appdata, PathBuf::from(r"C:\tmp\prueba\AppData"));
        assert_eq!(r.clave_desinstalar(), r"Software\GlassbarPrueba\Uninstall\Glassbar");
        assert_eq!(r.clave_run(), r"Software\GlassbarPrueba\Run");
        let real = paths_for(None);
        assert!(real.exe.ends_with(r"Programs\Glassbar\glassbar.exe"));
        assert!(real.acceso.ends_with(r"Microsoft\Windows\Start Menu\Programs\Glassbar.lnk"));
        assert_eq!(real.clave_desinstalar(), r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Glassbar");
        assert_eq!(real.clave_run(), r"Software\Microsoft\Windows\CurrentVersion\Run");
        assert!(carpeta_borrable(&r.dir));
        assert!(!carpeta_borrable(Path::new(r"C:\tmp")));
        assert!(!carpeta_borrable(Path::new("Glassbar")));
        assert!(!carpeta_borrable(Path::new("")));
    }
}
