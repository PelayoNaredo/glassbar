//! Utilidades del sistema: ventanas, procesos, teclado, cuenta de usuario, autoarranque.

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

// ---------------------------------------------------------------- teclado
fn key(k: VIRTUAL_KEY, up: bool) -> INPUT {
    // Flechas, Inicio, etc. necesitan la marca de tecla extendida
    let ext = matches!(k, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_INSERT | VK_DELETE);
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if ext { flags |= KEYEVENTF_EXTENDEDKEY; }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Pulsa una combinación (p. ej. Ctrl+C) y suelta en orden inverso.
pub fn combo(keys: &[VIRTUAL_KEY]) {
    let mut v: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    v.extend(keys.iter().rev().map(|k| key(*k, true)));
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

pub fn vk(c: u8) -> VIRTUAL_KEY { VIRTUAL_KEY(c as u16) }

// ---------------------------------------------------------------- shell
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

// ---------------------------------------------------------------- procesos y ventanas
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

/// AUMID del paquete con el que corre un proceso (apps de la Store y MSIX: «Claude_pzs8sxrjxfjjc!Claude»).
/// None si el proceso no es de un paquete. Hay apps empaquetadas cuyas ventanas no dicen su AUMID: con
/// esto se reconocen igual que las reconoce la barra de tareas.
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

/// ¿Es el escritorio (fondo) o la barra de tareas?
pub fn is_shell_window(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Ventanas que saldrían en Alt+Tab: visibles, sin dueño, no herramientas, no ocultas por DWM.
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

/// Proceso "real" de una ventana. Las apps de la Store viven dentro de ApplicationFrameHost.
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
            // Si Windows lo bloquea, pulsar Alt desbloquea SetForegroundWindow desde otro proceso
            combo(&[VK_MENU]);
            let _ = SetForegroundWindow(h);
        }
    }
}

pub fn minimize(h: HWND) { unsafe { let _ = ShowWindow(h, SW_MINIMIZE); } }
pub fn close(h: HWND) { unsafe { let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)); } }

/// Coloca la ventana exactamente en una mitad del área de trabajo (respeta la barra y la de tareas).
/// Windows 11 dibuja un borde invisible alrededor: se compensa para que no quede hueco.

// ---------------------------------------------------------------- cuenta de usuario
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

/// Modo demostración (`MACBAR_DEMO=1`): datos ficticios en vez de los personales (nombre, foto,
/// redes Wi-Fi), para hacer capturas sin enseñar nada privado.
pub fn demo() -> bool {
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var("MACBAR_DEMO").is_ok_and(|v| v == "1"))
}

/// Ruta de la foto de la cuenta de Windows al tamaño más cercano a `px`.
/// Primero la que muestra Configuración (UserImage.jpg, la de la cuenta Microsoft): las copias del
/// registro, que usa la pantalla de bloqueo, a veces se quedan en la silueta por defecto sin actualizar.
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

/// Nombre para mostrar de la cuenta (p. ej. "Pelayo Naredo"); si no hay, el usuario.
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

/// ¿Está registrado el protocolo (ms-settings, ms-contact-support…) en este Windows?

// ---------------------------------------------------------------- inicio con Windows
/// Clave de `Run` bajo HKCU: la de Windows o, en el modo de prueba de la instalación, la suya (ver `instalar`).
fn run_path() -> String { crate::instalar::clave_run() }
/// Nombre de la entrada de inicio en HKCU\...\Run.
const RUN_VALUE: &str = "glassbar";
/// La que dejaba la app cuando se llamaba macbar (apunta a `macbar.exe`). Solo se lee para sustituirla.
const RUN_VALUE_LEGACY: &str = "macbar";

pub fn autostart_enabled() -> bool {
    reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE).is_some()
}

/// ¿Queda la entrada de inicio de cuando la app se llamaba macbar?
pub fn autostart_viejo() -> bool { reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE_LEGACY).is_some() }

fn run_value_set(name: &str, data: &str) {
    let v: Vec<u16> = data.encode_utf16().chain([0]).collect();
    unsafe {
        // (la clave se crea si no existe: la de prueba no está de serie)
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

/// El comando que se guarda en Run: el exe entre comillas.
fn run_command_of(exe: &std::path::Path) -> String { crate::instalar::comillas(&exe.display().to_string()) }
fn run_command() -> String { run_command_of(&std::env::current_exe().unwrap_or_default()) }

pub fn set_autostart(on: bool) {
    if on { run_value_set(RUN_VALUE, &run_command()); } else { run_value_delete(RUN_VALUE); }
}

/// Lo mismo, apuntando a otro exe (la copia instalada).
pub fn set_autostart_exe(on: bool, exe: &std::path::Path) {
    if on { run_value_set(RUN_VALUE, &run_command_of(exe)); } else { run_value_delete(RUN_VALUE); }
}

/// Quita la entrada vieja de macbar (al instalar ya cuenta en la nueva; al desinstalar, sobra).
pub fn quitar_arranque_viejo() { run_value_delete(RUN_VALUE_LEGACY); }

/// Qué hacer con el inicio automático al arrancar, según las dos entradas de Run (la vieja de macbar y
/// la de Glassbar). Devuelve `(escribir, borrar_vieja)`: el comando que hay que poner en la entrada de
/// Glassbar (None: no tocarla) y si hay que quitar la vieja. La vieja solo existe si el usuario tenía
/// activado «Iniciar con Windows» en macbar, así que se respeta esa decisión: se pasa a Glassbar
/// apuntando al exe actual. Si ya había entrada de Glassbar, se deja como está.
fn autostart_plan(legacy: Option<&str>, current: Option<&str>, cmd: &str) -> (Option<String>, bool) {
    match (legacy, current) {
        (None, _) => (None, false),
        (Some(_), None) => (Some(cmd.to_string()), true),
        (Some(_), Some(_)) => (None, true),
    }
}

/// Sustituye la entrada vieja de inicio con Windows («macbar» → `macbar.exe`) por la de Glassbar con el
/// exe actual. Solo la app real: las instancias de prueba (`MACBAR_INSTANCIA`) no tocan el registro.
pub fn migrate_legacy_autostart() {
    if std::env::var("MACBAR_INSTANCIA").is_ok_and(|s| !s.is_empty()) { return; }
    let legacy = reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE_LEGACY);
    let current = reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE);
    let (write, drop_legacy) = autostart_plan(legacy.as_deref(), current.as_deref(), &run_command());
    if let Some(cmd) = write { run_value_set(RUN_VALUE, &cmd); }
    // Se borra solo si la nueva quedó escrita: nunca se pierde el inicio automático a medias
    if drop_legacy && reg_string(HKEY_CURRENT_USER, &run_path(), RUN_VALUE).is_some() { run_value_delete(RUN_VALUE_LEGACY); }
}

// ---------------------------------------------------------------- datos de la versión anterior (macbar)
/// Carpeta de datos de cuando la app se llamaba macbar (`%APPDATA%\macbar`).
pub const LEGACY_DIR: &str = "macbar";

/// Si `<appdata>\glassbar` no existe y `<appdata>\macbar` sí, COPIA todo su contenido a la nueva
/// (una sola vez: en cuanto existe la nueva, no se vuelve a mirar). La vieja se queda intacta como copia
/// de seguridad. Se copia primero a `glassbar.migrando` y se renombra al final, así un corte a medias no
/// deja una carpeta nueva incompleta (se repite en el siguiente arranque). Nunca pisa nada: si la nueva
/// aparece entre medias, se descarta la copia. Devuelve si se migró.
pub fn migrate_legacy_data(appdata: &std::path::Path) -> std::io::Result<bool> {
    let new = appdata.join("glassbar");
    let old = appdata.join(LEGACY_DIR);
    if new.exists() || !old.is_dir() { return Ok(false); }
    let tmp = appdata.join("glassbar.migrando");
    if tmp.exists() { std::fs::remove_dir_all(&tmp)?; } // resto de un intento cortado (es nuestro)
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
        // Enlaces simbólicos y demás: no los crea la app; se saltan
    }
    Ok(())
}

/// La migración de datos sobre el `%APPDATA%` de este proceso (el real, o el temporal de una prueba).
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

// ---------------------------------------------------------------- energía
pub fn lock() { unsafe { let _ = windows::Win32::System::Shutdown::LockWorkStation(); } }
pub fn sign_out() {
    use windows::Win32::System::Shutdown::{ExitWindowsEx, EWX_LOGOFF, SHUTDOWN_REASON};
    unsafe { let _ = ExitWindowsEx(EWX_LOGOFF, SHUTDOWN_REASON(0)); }
}
pub fn sleep() { unsafe { let _ = windows::Win32::System::Power::SetSuspendState(false, false, false); } }
pub fn restart() { let _ = std::process::Command::new("shutdown").args(["/r", "/t", "0"]).spawn(); }
pub fn shutdown() { let _ = std::process::Command::new("shutdown").args(["/s", "/t", "0"]).spawn(); }

// ---------------------------------------------------------------- configuración
/// Modo portátil: con una carpeta `glassbar-data` junto al exe, la configuración vive ahí (para llevarla en
/// un USB) y no en `%APPDATA%`. Se decide una vez al arrancar.
pub fn portatil() -> Option<&'static str> {
    static P: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let d = std::env::current_exe().ok()?.parent()?.join("glassbar-data");
        d.is_dir().then(|| d.to_string_lossy().into_owned())
    }).as_deref()
}

pub fn config_dir() -> String {
    if let Some(p) = portatil() { return p.to_string(); }
    std::env::var("APPDATA").unwrap_or_default() + "\\glassbar"
}
pub fn config_path() -> String { config_dir() + "\\config.ini" }

pub fn config_value(k: &str) -> Option<String> {
    if demo() && k == "ciudad" { return Some("Madrid".into()); }
    let txt = std::fs::read_to_string(config_path()).ok()?;
    txt.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()))
}

/// Sección de config.ini a la que va cada clave (por su prefijo), para que el archivo se lea a mano.
const SECCIONES: [(&str, &[&str]); 7] = [
    ("Barra", &["barra_", "reloj_", "bateria_", "posicion", "pantalla_barra"]),
    ("Isla", &["isla_", "avisos_", "aviso_", "tarjeta_", "enfoque_"]),
    ("Dock", &["dock_", "pantalla_dock"]),
    ("Aspecto", &["acento", "tipografia", "cristal_", "anim_velocidad", "sin_animaciones", "fondo_movil", "esquinas_redondas", "modo_simple"]),
    ("Tiempo", &["ciudad", "lat", "lon"]),
    ("Atajos", &["atajo_", "alt_tab", "alt_tab_"]),
    ("Actualizaciones", &["actualizacion_", "buscar_actualizaciones", "canal_beta", "version_vista"]),
];
fn seccion(k: &str) -> &'static str {
    SECCIONES.iter().find(|(_, ps)| ps.iter().any(|p| if p.ends_with('_') { k.starts_with(p) } else { k == *p })).map_or("General", |s| s.0)
}
fn cabecera(s: &str) -> String { format!("# ---- {s}") }
/// Clave de una línea `clave = valor` (None en comentarios y líneas en blanco).
fn clave_de(l: &str) -> Option<&str> {
    let l = l.trim();
    if l.is_empty() || l.starts_with('#') || l.starts_with(';') { return None; }
    Some(l.split_once('=')?.0.trim())
}

/// Cambia `k = v` en su sitio, o la añade al final de su sección (creándola si no está).
pub fn set_config_value(k: &str, v: &str) {
    let p = config_path();
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(&p, con_valor(&old, k, v));
}

fn con_valor(old: &str, k: &str, v: &str) -> String {
    let nueva = format!("{k} = {v}");
    let mut lines: Vec<String> = old.lines().map(str::to_string).collect();
    if let Some(i) = lines.iter().position(|l| clave_de(l) == Some(k)) {
        lines[i] = nueva;
        // Repetidas de antes (versiones viejas añadían al final sin quitar): fuera
        let mut j = lines.len();
        while j > i + 1 { j -= 1; if clave_de(&lines[j]) == Some(k) { lines.remove(j); } }
    } else {
        let cab = cabecera(seccion(k));
        match lines.iter().position(|l| l.trim() == cab) {
            Some(h) => {
                // Tras la última clave de la sección (antes de la siguiente cabecera)
                let fin = lines[h + 1..].iter().position(|l| l.trim().starts_with("# ---- ")).map_or(lines.len(), |e| h + 1 + e);
                let mut at = fin;
                while at > h + 1 && lines[at - 1].trim().is_empty() { at -= 1; }
                lines.insert(at, nueva);
            }
            None => {
                while lines.last().is_some_and(|l| l.trim().is_empty()) { lines.pop(); }
                if !lines.is_empty() { lines.push(String::new()); }
                lines.push(cab);
                lines.push(nueva);
            }
        }
    }
    lines.join("\n") + "\n"
}

/// Reordena config.ini por secciones (al abrirlo para editarlo a mano). Los comentarios sueltos del
/// usuario quedan arriba, en su orden; los valores no cambian.
pub fn ordenar_config() {
    let p = config_path();
    let Ok(old) = std::fs::read_to_string(&p) else { return };
    let nuevo = ordenado(&old);
    if nuevo != old { let _ = std::fs::write(&p, nuevo); }
}

fn ordenado(old: &str) -> String {
    let mut sueltos: Vec<&str> = Vec::new();
    let mut por: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut vistas: Vec<&str> = Vec::new();
    for l in old.lines() {
        match clave_de(l) {
            Some(k) => {
                if vistas.contains(&k) { continue; }
                vistas.push(k);
                let s = seccion(k);
                match por.iter_mut().find(|x| x.0 == s) { Some(x) => x.1.push(l.trim()), None => por.push((s, vec![l.trim()])) }
            }
            None if l.trim().starts_with("# ---- ") || l.trim().is_empty() => {}
            None => sueltos.push(l),
        }
    }
    // Las secciones en el orden fijo, General al final
    let orden: Vec<&str> = SECCIONES.iter().map(|s| s.0).chain(Some("General")).collect();
    por.sort_by_key(|x| orden.iter().position(|o| *o == x.0));
    let mut out: Vec<String> = sueltos.iter().map(|s| s.to_string()).collect();
    for (s, ls) in por {
        if !out.is_empty() { out.push(String::new()); }
        out.push(cabecera(s));
        out.extend(ls.iter().map(|l| l.to_string()));
    }
    out.join("\n") + "\n"
}

/// Quita `k` de config.ini (vuelve a su valor por defecto).
pub fn remove_config_value(k: &str) {
    let p = config_path();
    let Ok(old) = std::fs::read_to_string(&p) else { return };
    let lines: Vec<&str> = old.lines().filter(|l| l.trim().strip_prefix(k).is_none_or(|r| !r.trim_start().starts_with('='))).collect();
    let _ = std::fs::write(&p, lines.join("\n") + "\n");
}

pub fn edit_config() {
    ordenar_config();
    let p = config_path();
    if !std::path::Path::new(&p).exists() {
        let _ = std::fs::create_dir_all(config_dir());
        let _ = std::fs::write(&p, "# Ciudad para el tiempo (o usa lat = ... y lon = ...)\nciudad = Madrid\n");
    }
    open_args("notepad.exe", &format!("\"{p}\""));
}

#[cfg(test)]
mod secciones {
    use super::*;

    #[test]
    fn ordena_y_coloca() {
        let viejo = "# mi nota\nciudad = Madrid\nbarra_velo = 1\nacento = 3\nbarra_titulo = 1\nciudad = Otra\nfoo = 2\n";
        let o = ordenado(viejo);
        assert_eq!(o, "# mi nota\n\n# ---- Barra\nbarra_velo = 1\nbarra_titulo = 1\n\n# ---- Aspecto\nacento = 3\n\n# ---- Tiempo\nciudad = Madrid\n\n# ---- General\nfoo = 2\n");
        // Ordenar dos veces no cambia nada
        assert_eq!(ordenado(&o), o);
        // Clave nueva: al final de su sección; existente: en su sitio
        let a = con_valor(&o, "barra_solida", "1");
        assert!(a.contains("barra_titulo = 1\nbarra_solida = 1\n\n# ---- Aspecto"));
        let b = con_valor(&a, "ciudad", "Oviedo");
        assert!(b.contains("# ---- Tiempo\nciudad = Oviedo\n") && !b.contains("Madrid"));
        // Sección que no está: se crea al final
        let c = con_valor("ciudad = X\n", "dock_sigue", "1");
        assert_eq!(c, "ciudad = X\n\n# ---- Dock\ndock_sigue = 1\n");
        // Prefijos exactos: «lat» no se lleva «latido»
        assert_eq!(seccion("latido"), "General");
        assert_eq!(seccion("atajo_buscar"), "Atajos");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    /// Carpeta temporal propia del test (hace de %APPDATA%: nunca se toca el real).
    fn tmp_appdata(tag: &str) -> PathBuf {
        let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let d = std::env::temp_dir().join(format!("glassbar-migra-{tag}-{}-{ns}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write(p: &Path, s: &str) { std::fs::create_dir_all(p.parent().unwrap()).unwrap(); std::fs::write(p, s).unwrap(); }
    fn read(p: &Path) -> String { std::fs::read_to_string(p).unwrap() }

    #[test]
    fn migra_copiando_todo_una_sola_vez_y_deja_la_vieja() {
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
        // La vieja sigue intacta (es la copia de seguridad) y no queda el temporal
        assert_eq!(read(&old.join("config.ini")), "acento = #3B82F5\n");
        assert!(old.join("perfiles").join("Trabajo").join("widgets.ini").is_file());
        assert!(!a.join("glassbar.migrando").exists());

        // Segunda vez: la nueva ya existe, no se vuelve a copiar ni se pisa lo cambiado después
        write(&new.join("config.ini"), "acento = #EC4899\n");
        write(&old.join("config.ini"), "acento = #22C55E\n");
        write(&old.join("nuevo_en_la_vieja.txt"), "no debe llegar");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert_eq!(read(&new.join("config.ini")), "acento = #EC4899\n");
        assert!(!new.join("nuevo_en_la_vieja.txt").exists());
        let _ = std::fs::remove_dir_all(&a);
    }

    #[test]
    fn no_pisa_una_carpeta_nueva_que_ya_exista() {
        let a = tmp_appdata("existe");
        write(&a.join("macbar").join("config.ini"), "viejo\n");
        write(&a.join("glassbar").join("config.ini"), "nuevo\n");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert_eq!(read(&a.join("glassbar").join("config.ini")), "nuevo\n");
        // Incluso vacía: existir basta para no migrar
        let b = tmp_appdata("vacia");
        write(&b.join("macbar").join("config.ini"), "viejo\n");
        std::fs::create_dir_all(b.join("glassbar")).unwrap();
        assert!(!migrate_legacy_data(&b).unwrap());
        assert!(!b.join("glassbar").join("config.ini").exists());
        let _ = std::fs::remove_dir_all(&a);
        let _ = std::fs::remove_dir_all(&b);
    }

    #[test]
    fn sin_carpeta_vieja_no_hace_nada_y_limpia_un_intento_cortado() {
        let a = tmp_appdata("nada");
        assert!(!migrate_legacy_data(&a).unwrap());
        assert!(!a.join("glassbar").exists());
        // Un intento anterior cortado a medias deja `glassbar.migrando`: se rehace desde cero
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
    fn plan_del_inicio_automatico() {
        let cmd = "\"C:\\Apps\\glassbar.exe\"";
        // Sin entrada vieja: no se toca nada (ni se activa el inicio si el usuario no lo tenía)
        assert_eq!(autostart_plan(None, None, cmd), (None, false));
        assert_eq!(autostart_plan(None, Some("\"C:\\x\\glassbar.exe\""), cmd), (None, false));
        // Entrada vieja de macbar: se pasa a Glassbar con el exe actual y se quita la vieja
        assert_eq!(autostart_plan(Some("\"C:\\Apps\\macbar.exe\""), None, cmd), (Some(cmd.to_string()), true));
        // Las dos: se deja la de Glassbar y se quita la vieja (así no arrancan dos barras)
        assert_eq!(autostart_plan(Some("\"C:\\Apps\\macbar.exe\""), Some("\"D:\\glassbar.exe\""), cmd), (None, true));
    }
}

/// Abre con un verbo del Explorador: «properties», «openas», «runas»…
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
