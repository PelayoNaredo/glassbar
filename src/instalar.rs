//! Instalación por usuario sin instalador aparte: el mismo `glassbar.exe` se copia a su sitio
//! (`%LOCALAPPDATA%\Programs\Glassbar`), deja su acceso en el menú Inicio, se apunta en «Aplicaciones
//! instaladas» (HKCU, sin administrador) y se desinstala con `--desinstalar`. La ventana que lo pregunta
//! está en `bienvenida.rs`; aquí van las decisiones (puras, con tests) y lo que toca disco y registro.
//!
//! Modo de prueba: con `MACBAR_INSTALAR_RAIZ=<carpeta>` todo se redirige dentro de esa carpeta (programa,
//! acceso de Inicio y `%APPDATA%`) y el registro va a `HKCU\Software\GlassbarPrueba\...` en vez de
//! `Run`/`RunOnce`/`Uninstall` reales. En ese modo solo se cierran las instancias cuyo exe esté dentro de la
//! carpeta y la copia instalada se lanza con `--comprobar-instalacion` (apunta que la lanzaron y sale).
//!
//! Línea de órdenes:
//! - `--instalar` abre la ventana (aunque se hubiera elegido «Probar sin instalar»); con `--silencioso`
//!   instala sin ventana (`--sin-arranque`: sin abrir al iniciar Windows). Código de salida 0 = bien,
//!   1 = falló, 3 = ya hay instalada una versión más nueva.
//! - `--desinstalar` pregunta con su ventana; con `--silencioso`, sin preguntar (`--borrar-ajustes`: también
//!   `%APPDATA%\glassbar`).

use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Nombre de la app en el registro, la carpeta y el acceso directo.
pub const NOMBRE: &str = "Glassbar";
/// Quién la publica (lo que sale en «Aplicaciones instaladas»).
pub const EDITOR: &str = "Pelayo Naredo";
/// Ajuste de config.ini con la decisión «Probar sin instalar».
const AJUSTE: &str = "instalacion";

// ---------------------------------------------------------------- rutas (reales o de prueba)
/// Carpeta raíz del modo de prueba (`MACBAR_INSTALAR_RAIZ`), si lo hay.
pub fn raiz_prueba() -> Option<PathBuf> {
    std::env::var_os("MACBAR_INSTALAR_RAIZ").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// Dónde vive cada cosa de la instalación.
#[derive(Clone, Debug)]
pub struct Rutas {
    /// Carpeta de la instalación y el exe instalado.
    pub dir: PathBuf,
    pub exe: PathBuf,
    /// Acceso directo del menú Inicio.
    pub acceso: PathBuf,
    /// `%APPDATA%` (donde están `glassbar` y, de antes, `macbar`).
    pub appdata: PathBuf,
    /// Clave base del registro bajo HKCU (la de Windows o la de prueba).
    pub reg: String,
    /// Donde van las clases (el protocolo `glassbar://`) bajo HKCU.
    pub clases: String,
}

impl Rutas {
    pub fn clave_desinstalar(&self) -> String { format!("{}\\Uninstall\\{NOMBRE}", self.reg) }
    pub fn clave_run(&self) -> String { format!("{}\\Run", self.reg) }
    pub fn clave_runonce(&self) -> String { format!("{}\\RunOnce", self.reg) }
    pub fn clave_protocolo(&self) -> String { format!("{}\\glassbar", self.clases) }
}

/// Rutas de la instalación: las de Windows o, en modo de prueba, todas dentro de su carpeta.
pub fn rutas() -> Rutas { rutas_de(raiz_prueba()) }

fn rutas_de(raiz: Option<PathBuf>) -> Rutas {
    let env = |k: &str| PathBuf::from(std::env::var_os(k).unwrap_or_default());
    let (programas, inicio, appdata, reg, clases) = match raiz {
        Some(r) => (r.join("Programs"), r.join("StartMenu"), r.join("AppData"), "Software\\GlassbarPrueba".to_string(), "Software\\GlassbarPrueba\\Classes".to_string()),
        None => {
            let appdata = env("APPDATA");
            (env("LOCALAPPDATA").join("Programs"), appdata.join("Microsoft\\Windows\\Start Menu\\Programs"), appdata, "Software\\Microsoft\\Windows\\CurrentVersion".to_string(), "Software\\Classes".to_string())
        }
    };
    let dir = programas.join(NOMBRE);
    Rutas { exe: dir.join("glassbar.exe"), dir, acceso: inicio.join(format!("{NOMBRE}.lnk")), appdata, reg, clases }
}

/// Clave de `Run` (inicio con Windows) que usa `sys`: la real o la de prueba.
pub fn clave_run() -> String { rutas().clave_run() }

/// El exe de este proceso.
pub fn exe_actual() -> PathBuf { std::env::current_exe().unwrap_or_default() }

/// ¿Este proceso es la copia instalada?
pub fn instalada() -> bool {
    static I: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *I.get_or_init(|| misma_ruta(&exe_actual().to_string_lossy(), &rutas().exe.to_string_lossy()))
}

// ---------------------------------------------------------------- decisiones (puras)
/// Versión `mayor.menor.parche` (acepta «v0.9.0», «0.9», «1.2.3-beta»; lo demás, None).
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

/// Dos rutas de Windows son la misma (sin distinguir mayúsculas, barras ni el prefijo `\\?\`).
pub fn misma_ruta(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        let s = s.trim().trim_start_matches(r"\\?\").replace('/', "\\");
        s.trim_end_matches('\\').to_lowercase()
    };
    !a.trim().is_empty() && norm(a) == norm(b)
}

/// ¿Es un exe recién compilado (`…\target\…\release\glassbar.exe`)? A esos no se les ofrece nada solo.
pub fn de_desarrollo(exe: &str) -> bool {
    let p = Path::new(exe);
    let padre = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    (padre == "release" || padre == "debug") && p.ancestors().skip(2).any(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("target")))
}

/// Lo que se sabe al arrancar para decidir qué enseñar.
#[derive(Clone, Debug, Default)]
pub struct Entrada {
    /// Exe de este proceso y el que estaría instalado.
    pub actual: String,
    pub instalado: String,
    /// ¿Existe el exe instalado? y la versión que dice el registro.
    pub hay_instalada: bool,
    pub version_instalada: Option<String>,
    /// Versión de este exe.
    pub propia: String,
    /// ¿Hay ajustes de antes (`%APPDATA%\glassbar` o `%APPDATA%\macbar`)?
    pub hay_ajustes: bool,
    /// ¿Eligió antes «Probar sin instalar» (o «Ahora no»)?
    pub probar: bool,
    /// ¿Exe recién compilado?
    pub desarrollo: bool,
    /// Lo pidió a propósito (`--instalar` o el botón de Configuración).
    pub forzar: bool,
}

/// Qué hacer al arrancar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pantalla {
    /// Arrancar la barra sin preguntar.
    Nada,
    /// Ya está instalada esta misma versión: abrir esa (cerrando antes las demás si se pidió a propósito).
    AbrirInstalada { cerrar: bool },
    /// Primera vez: bienvenida con «Instalar» y «Probar sin instalar».
    Bienvenida,
    /// Ya la usaba suelta: ofrecer moverla a su sitio.
    Mover,
    /// Hay instalada una versión más vieja (o sin versión conocida).
    Actualizar { de: String },
    /// Hay instalada una más nueva: no se degrada sin decirlo.
    MasVieja { instalada: String },
}

pub fn decidir(e: &Entrada) -> Pantalla {
    if misma_ruta(&e.actual, &e.instalado) { return Pantalla::Nada; }
    if e.desarrollo && !e.forzar { return Pantalla::Nada; }
    if e.hay_instalada {
        let vi = e.version_instalada.as_deref().unwrap_or("");
        let propia = version(&e.propia).unwrap_or((0, 0, 0));
        return match version(vi) {
            Some(v) if v > propia => Pantalla::MasVieja { instalada: vi.trim().trim_start_matches(['v', 'V']).to_string() },
            Some(v) if v == propia => Pantalla::AbrirInstalada { cerrar: e.forzar },
            // Sin versión apuntada (registro borrado a mano): se trata como más vieja
            _ => Pantalla::Actualizar { de: if vi.trim().is_empty() { "?".into() } else { vi.trim().trim_start_matches(['v', 'V']).to_string() } },
        };
    }
    if e.forzar { return if e.hay_ajustes { Pantalla::Mover } else { Pantalla::Bienvenida }; }
    if e.probar { return Pantalla::Nada; }
    if e.hay_ajustes { Pantalla::Mover } else { Pantalla::Bienvenida }
}

/// Ruta entre comillas (para el registro y la línea de órdenes).
pub fn comillas(p: &str) -> String { format!("\"{}\"", p.trim_matches('"')) }

/// `UninstallString` y `QuietUninstallString`.
pub fn orden_desinstalar(exe: &str, silenciosa: bool) -> String {
    format!("{} --desinstalar{}", comillas(exe), if silenciosa { " --silencioso" } else { "" })
}

/// Orden de `cmd` que borra la carpeta instalada cuando el exe ya ha salido: mientras exista, espera un segundo
/// y lo intenta (hasta 30 veces); si al final ya no está, quita la entrada de respaldo de `RunOnce`
/// (`clave_runonce`, bajo HKCU). Sin `exit /b` dentro del `for`: cortaba el bucle al primer fallo.
pub fn orden_borrado(dir: &str, clave_runonce: &str) -> String {
    let d = comillas(dir);
    format!(
        "(for /l %i in (1,1,30) do @if exist {d} (ping -n 2 127.0.0.1 >nul & rd /s /q {d} 2>nul)) & if not exist {d} reg delete {} /v GlassbarLimpieza /f >nul 2>&1",
        comillas(&format!("HKCU\\{clave_runonce}"))
    )
}

/// La entrada de respaldo de `RunOnce` (si al salir no se pudo borrar, se borra en el próximo inicio de sesión).
pub fn orden_borrado_respaldo(dir: &str) -> String { format!("cmd.exe /d /s /c \"rd /s /q {}\"", comillas(dir)) }

/// Solo se borra una carpeta que se llame como la nuestra (nunca una ruta vacía o cualquier otra).
pub fn carpeta_borrable(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case(NOMBRE)) && dir.parent().is_some_and(|p| !p.as_os_str().is_empty())
}

/// Tamaño en KB para `EstimatedSize` (redondeado hacia arriba).
pub fn kb(bytes: u64) -> u32 { bytes.div_ceil(1024).min(u32::MAX as u64) as u32 }

// ---------------------------------------------------------------- estado real
fn reg_leer(clave: &str, valor: &str) -> Option<String> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(valor), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        let n = (size as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n]))
    }
}

/// La versión instalada según el registro.
pub fn version_instalada() -> Option<String> { reg_leer(&rutas().clave_desinstalar(), "DisplayVersion") }

/// ¿Eligió «Probar sin instalar»?
pub fn probar_recordado() -> bool { crate::sys::config_value(AJUSTE).is_some_and(|v| v.eq_ignore_ascii_case("probar")) }

/// Apunta «Probar sin instalar» para no volver a preguntar.
pub fn recordar_probar() { crate::sys::set_config_value(AJUSTE, "probar"); }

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

// ---------------------------------------------------------------- instancias en marcha
/// Ventanas de la barra de otros procesos de Glassbar (en modo de prueba, solo los de dentro de su carpeta).
fn instancias() -> Vec<(HWND, u32, String)> {
    let raiz = raiz_prueba().map(|r| r.to_string_lossy().to_lowercase());
    let yo = std::process::id();
    let mut v: Vec<(HWND, u32, String)> = Vec::new();
    unsafe {
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(None, after, windows::core::w!("GlassbarWindow"), PCWSTR::null()) {
            if h.0.is_null() { break; }
            after = Some(h);
            let pid = crate::sys::window_pid(h);
            if pid == yo || v.iter().any(|x| x.1 == pid) { continue; }
            let Some(path) = crate::sys::process_path(pid) else { continue };
            if let Some(r) = &raiz { if !path.to_lowercase().starts_with(r.as_str()) { continue; } }
            v.push((h, pid, path));
            if v.len() > 16 { break; }
        }
    }
    v
}

/// ¿Hay alguna Glassbar abierta (de las que se cerrarían)?
pub fn hay_instancias() -> bool { !instancias().is_empty() }

/// Cierra las Glassbar abiertas como al pulsar «Salir» (su ventana se destruye y devuelve la barra de
/// tareas de Windows si el Dock la ocultaba). Espera hasta 10 s a cada una; si alguna no sale, se termina
/// y se deja la barra de tareas como estaba. Devuelve los exes cerrados (para volver a abrirlos si algo falla).
pub fn cerrar_instancias() -> Vec<PathBuf> {
    let v = instancias();
    let mut cerrados = Vec::new();
    for (h, pid, path) in v {
        unsafe {
            let proc_ = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok();
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
            if let Some(p) = proc_ {
                if WaitForSingleObject(p, 10_000) != WAIT_OBJECT_0 {
                    let _ = TerminateProcess(p, 0);
                    let _ = WaitForSingleObject(p, 3_000);
                    // Lo que su salida limpia habría hecho: la barra de tareas de Windows, a la vista
                    if raiz_prueba().is_none() {
                        crate::dock::on_crash();
                        if crate::bar_bottom() { crate::windows_taskbar(true); }
                    }
                }
                let _ = CloseHandle(p);
            }
        }
        cerrados.push(PathBuf::from(path));
    }
    cerrados
}

/// Abre un exe (sin esperar). En modo de prueba la copia instalada no arranca la barra: se lanza con
/// `--comprobar-instalacion`, que solo apunta que la lanzaron.
pub fn lanzar(exe: &Path, reinicio: bool) -> bool {
    let mut c = std::process::Command::new(exe);
    if let Some(d) = exe.parent() { c.current_dir(d); }
    if raiz_prueba().is_some() { c.arg("--comprobar-instalacion"); } else if reinicio { c.arg("--reinicio"); }
    c.spawn().is_ok()
}

/// `--comprobar-instalacion` (modo de prueba): apunta en `<raíz>\lanzada.txt` qué exe se abrió y sale.
pub fn comprobar_instalacion() {
    if let Some(r) = raiz_prueba() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let _ = std::fs::write(r.join("lanzada.txt"), format!("{}\n{}\n", exe_actual().display(), args.join(" ")));
    }
}

// ---------------------------------------------------------------- registro
fn reg_escribir(clave: &str, valores: &[(&str, Valor)]) -> Result<(), String> {
    unsafe {
        let mut k = HKEY::default();
        let e = RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(clave), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None);
        if e != ERROR_SUCCESS { return Err(format!("registro {clave}: {e:?}")); }
        let mut res = Ok(());
        for (n, v) in valores {
            let e = match v {
                Valor::Texto(s) => {
                    let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
                    RegSetValueExW(k, &HSTRING::from(*n), None, REG_SZ, Some(std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2)))
                }
                Valor::Numero(d) => RegSetValueExW(k, &HSTRING::from(*n), None, REG_DWORD, Some(&d.to_le_bytes())),
            };
            if e != ERROR_SUCCESS && res.is_ok() { res = Err(format!("registro {clave}\\{n}: {e:?}")); }
        }
        let _ = RegCloseKey(k);
        res
    }
}

enum Valor { Texto(String), Numero(u32) }

fn reg_borrar_valor(clave: &str, valor: &str) {
    unsafe { let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(clave), &HSTRING::from(valor)); }
}

/// Apunta la app en «Aplicaciones instaladas» (por usuario).
fn registrar(r: &Rutas) -> Result<(), String> {
    let exe = r.exe.to_string_lossy().to_string();
    let size = std::fs::metadata(&r.exe).map(|m| m.len()).unwrap_or(0);
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    reg_escribir(&r.clave_desinstalar(), &[
        ("DisplayName", Valor::Texto(NOMBRE.into())),
        ("DisplayVersion", Valor::Texto(env!("CARGO_PKG_VERSION").into())),
        ("Publisher", Valor::Texto(EDITOR.into())),
        ("DisplayIcon", Valor::Texto(exe.clone())),
        ("InstallLocation", Valor::Texto(r.dir.to_string_lossy().to_string())),
        ("InstallDate", Valor::Texto(format!("{}{:02}{:02}", t.wYear, t.wMonth, t.wDay))),
        ("URLInfoAbout", Valor::Texto(env!("CARGO_PKG_REPOSITORY").into())),
        ("EstimatedSize", Valor::Numero(kb(size))),
        ("NoModify", Valor::Numero(1)),
        ("NoRepair", Valor::Numero(1)),
        ("UninstallString", Valor::Texto(orden_desinstalar(&exe, false))),
        ("QuietUninstallString", Valor::Texto(orden_desinstalar(&exe, true))),
    ])
}

/// Enlaces `glassbar://…` (los «Instalar» de la galería de temas): los abre el exe instalado.
fn registrar_protocolo(r: &Rutas) -> Result<(), String> {
    let exe = r.exe.to_string_lossy().to_string();
    let base = r.clave_protocolo();
    reg_escribir(&base, &[("", Valor::Texto("URL:Glassbar".into())), ("URL Protocol", Valor::Texto(String::new()))])?;
    reg_escribir(&format!("{base}\\DefaultIcon"), &[("", Valor::Texto(format!("{},0", comillas(&exe))))])?;
    reg_escribir(&format!("{base}\\shell\\open\\command"), &[("", Valor::Texto(format!("{} --enlace \"%1\"", comillas(&exe))))])
}

/// Al arrancar el exe instalado: si a la instalación le falta el protocolo (era de antes), se pone.
pub fn asegurar_protocolo() {
    let r = rutas();
    if !misma_ruta(&exe_actual().to_string_lossy(), &r.exe.to_string_lossy()) { return; }
    if reg_leer(&format!("{}\\shell\\open\\command", r.clave_protocolo()), "").is_some_and(|v| v.contains(&*r.exe.to_string_lossy())) { return; }
    let _ = registrar_protocolo(&r);
}

/// Acceso directo del menú Inicio.
fn crear_acceso(exe: &Path, lnk: &Path) -> Result<(), String> {
    use windows::core::Interface;
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    if let Some(d) = lnk.parent() { std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?; }
    unsafe {
        // (en el hilo que sea: si ya estaba iniciado COM, sigue valiendo)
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

/// Copia el exe a su sitio. Primero a `glassbar.exe.nuevo` y luego lo cambia por el de antes (reintenta si
/// está ocupado; si no hay manera, el de antes se aparta como `glassbar.viejo.exe`, que se borra después).
fn copiar_exe(src: &Path, dst: &Path) -> Result<(), String> {
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};
    let nuevo = dst.with_extension("exe.nuevo");
    std::fs::copy(src, &nuevo).map_err(|e| format!("{}: {e}", nuevo.display()))?;
    let mover = |a: &Path, b: &Path| unsafe { MoveFileExW(&HSTRING::from(a.as_os_str()), &HSTRING::from(b.as_os_str()), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH).is_ok() };
    for _ in 0..40 {
        if mover(&nuevo, dst) { return Ok(()); }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    // Un exe en uso no se puede pisar, pero sí cambiarle el nombre
    let viejo = dst.with_file_name("glassbar.viejo.exe");
    if mover(dst, &viejo) && mover(&nuevo, dst) { return Ok(()); }
    let _ = std::fs::remove_file(&nuevo);
    Err(crate::i18n::tf("El archivo {} está en uso", &[&dst.display()]))
}

/// Restos de una actualización anterior (el exe viejo apartado): se borran al arrancar la instalada.
pub fn limpiar_restos() {
    if !instalada() { return; }
    let r = rutas();
    let _ = std::fs::remove_file(r.dir.join("glassbar.viejo.exe"));
    let _ = std::fs::remove_file(r.dir.join("glassbar.exe.nuevo"));
}

/// Instala (o actualiza, o mueve) este exe en su sitio y devuelve la ruta instalada. `arranque`: abrir al
/// iniciar Windows (None: dejarlo como estaba, para las actualizaciones). Cierra antes las Glassbar
/// abiertas; si algo falla, las vuelve a abrir.
pub fn instalar(arranque: Option<bool>) -> Result<PathBuf, String> {
    let r = rutas();
    let src = exe_actual();
    let cerrados = cerrar_instancias();
    let res = (|| {
        if !misma_ruta(&src.to_string_lossy(), &r.exe.to_string_lossy()) {
            std::fs::create_dir_all(&r.dir).map_err(|e| format!("{}: {e}", r.dir.display()))?;
            copiar_exe(&src, &r.exe)?;
        }
        crear_acceso(&r.exe, &r.acceso)?;
        registrar(&r)?;
        let _ = registrar_protocolo(&r);
        Ok(())
    })();
    if let Err(e) = res {
        for exe in cerrados { lanzar(&exe, true); }
        return Err(e);
    }
    let on = arranque.unwrap_or_else(crate::sys::autostart_enabled);
    // Siempre apuntando al exe instalado; la entrada vieja de macbar sobra (si estaba, ya cuenta en `on`)
    crate::sys::set_autostart_exe(on, &r.exe);
    crate::sys::quitar_arranque_viejo();
    Ok(r.exe)
}

/// ¿Al moverla debería abrirse al iniciar Windows? Lo que tuviera: la entrada de Glassbar o la de macbar.
pub fn arranque_actual() -> bool { crate::sys::autostart_enabled() || crate::sys::autostart_viejo() }

/// Carpeta que queda por borrar al salir (el exe en uso está dentro).
static PENDIENTE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Desinstala: cierra las Glassbar abiertas, quita el inicio con Windows, el acceso de Inicio y la entrada de
/// «Aplicaciones instaladas», borra los ajustes si se pide y la carpeta instalada (si este exe está dentro,
/// al salir: ver `al_salir`).
pub fn desinstalar(borrar_ajustes: bool) -> Result<(), String> {
    let r = rutas();
    cerrar_instancias();
    crate::sys::set_autostart_exe(false, &r.exe);
    crate::sys::quitar_arranque_viejo();
    let _ = std::fs::remove_file(&r.acceso);
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(r.clave_desinstalar())); }
    unsafe { let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(r.clave_protocolo())); }
    if borrar_ajustes {
        for d in ["glassbar", "glassbar.migrando"] {
            let p = r.appdata.join(d);
            if p.exists() { std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?; }
        }
    }
    if r.dir.exists() && carpeta_borrable(&r.dir) {
        let dentro = exe_actual().starts_with(&r.dir) || exe_actual().to_string_lossy().to_lowercase().starts_with(&r.dir.to_string_lossy().to_lowercase());
        if dentro || std::fs::remove_dir_all(&r.dir).is_err() { *PENDIENTE.lock().unwrap() = Some(r.dir.clone()); }
    }
    Ok(())
}

/// Al salir tras desinstalar: un `cmd` oculto espera a que este exe se cierre y borra la carpeta. Por si
/// no lo consigue, queda una entrada en `RunOnce` que lo repite en el próximo inicio de sesión.
pub fn al_salir() {
    use std::os::windows::process::CommandExt;
    let Some(dir) = PENDIENTE.lock().unwrap().take() else { return };
    if !carpeta_borrable(&dir) { return; }
    let r = rutas();
    let d = dir.to_string_lossy().to_string();
    let _ = reg_escribir(&r.clave_runonce(), &[("GlassbarLimpieza", Valor::Texto(orden_borrado_respaldo(&d)))]);
    let lanzado = std::process::Command::new("cmd.exe")
        .raw_arg(format!("/d /s /c \"{}\"", orden_borrado(&d, &r.clave_runonce())))
        .current_dir(std::env::temp_dir())
        .creation_flags(0x0800_0000 /* CREATE_NO_WINDOW */)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    // (modo de prueba: queda apuntado si se pudo lanzar)
    if let Some(raiz) = raiz_prueba() { let _ = std::fs::write(raiz.join("borrado.txt"), format!("{:?}\n", lanzado.map(|c| c.id()))); }
}

/// Quita la entrada de respaldo de `RunOnce` (la usa el test del modo de prueba para no dejar nada).
#[allow(dead_code)]
pub fn quitar_respaldo() { reg_borrar_valor(&rutas().clave_runonce(), "GlassbarLimpieza"); }

/// El botón «Instalar Glassbar» de Configuración: abre este mismo exe con `--instalar` (su ventana).
pub fn abrir_instalador() {
    let _ = std::process::Command::new(exe_actual()).arg("--instalar").spawn();
}

// ---------------------------------------------------------------- línea de órdenes
fn arg(a: &str) -> bool { std::env::args().any(|x| x == a) }

/// `--instalar --silencioso`: instala sin ventana. Código de salida (ver arriba).
pub fn instalar_silencioso() -> i32 {
    let e = entrada(true);
    if let Pantalla::MasVieja { .. } = decidir(&e) { return 3; }
    let habia = hay_instancias();
    // (al actualizar desde la propia Glassbar, el inicio con Windows se deja como estaba)
    let arranque = if arg("--mantener-arranque") { None } else { Some(!arg("--sin-arranque")) };
    match instalar(arranque) {
        Ok(exe) => { if habia { lanzar(&exe, true); } 0 }
        Err(_) => 1,
    }
}

/// `--desinstalar --silencioso`: sin preguntar.
pub fn desinstalar_silencioso() -> i32 {
    let r = desinstalar(arg("--borrar-ajustes"));
    al_salir();
    if r.is_ok() { 0 } else { 1 }
}


// ---------------------------------------------------------------- modo de prueba
/// `--instancia-prueba` (solo en modo de prueba): una «Glassbar abierta» de mentira, con su ventana oculta
/// de la clase de la barra, para probar que instalar, actualizar y desinstalar la cierran como al salir.
/// Al cerrarla apunta `<raíz>\instancia_cerrada.txt`. No toca la barra, ni el registro, ni nada más.
pub fn instancia_prueba() {
    unsafe extern "system" fn proc_(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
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
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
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
    fn versiones() {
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
    fn rutas_iguales() {
        assert!(misma_ruta(r"C:\A\Glassbar\glassbar.exe", r"c:\a\glassbar\GLASSBAR.EXE"));
        assert!(misma_ruta(r"\\?\C:\A\glassbar.exe", "C:/A/glassbar.exe"));
        assert!(!misma_ruta(r"C:\A\glassbar.exe", r"C:\B\glassbar.exe"));
        assert!(!misma_ruta("", ""));
    }

    #[test]
    fn exes_de_desarrollo() {
        assert!(de_desarrollo(r"C:\src\macbar\target\release\glassbar.exe"));
        assert!(de_desarrollo(r"C:\src\macbar\target\instalador\release\glassbar.exe"));
        assert!(de_desarrollo(r"C:\src\macbar\TARGET\debug\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\Downloads\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\release\glassbar.exe"));
        assert!(!de_desarrollo(r"C:\Users\ana\AppData\Local\Programs\Glassbar\glassbar.exe"));
    }

    #[test]
    fn primera_vez_y_probar() {
        assert_eq!(decidir(&e()), Pantalla::Bienvenida);
        // «Probar sin instalar» se recuerda
        assert_eq!(decidir(&Entrada { probar: true, ..e() }), Pantalla::Nada);
        // …salvo que se pida a propósito
        assert_eq!(decidir(&Entrada { probar: true, forzar: true, ..e() }), Pantalla::Bienvenida);
        // Ya instalada y corriendo desde su sitio: nada
        let mut x = e();
        x.actual = x.instalado.to_uppercase();
        x.hay_instalada = true;
        x.version_instalada = Some("0.1.0".into());
        assert_eq!(decidir(&x), Pantalla::Nada);
        // Recién compilada: nada, salvo `--instalar`
        let dev = Entrada { actual: r"C:\src\target\release\glassbar.exe".into(), desarrollo: true, ..e() };
        assert_eq!(decidir(&dev), Pantalla::Nada);
        assert_eq!(decidir(&Entrada { forzar: true, ..dev }), Pantalla::Bienvenida);
    }

    #[test]
    fn usuarios_de_antes() {
        assert_eq!(decidir(&Entrada { hay_ajustes: true, ..e() }), Pantalla::Mover);
        assert_eq!(decidir(&Entrada { hay_ajustes: true, probar: true, ..e() }), Pantalla::Nada);
        assert_eq!(decidir(&Entrada { hay_ajustes: true, probar: true, forzar: true, ..e() }), Pantalla::Mover);
    }

    #[test]
    fn actualizar_misma_y_mas_vieja() {
        let inst = |v: Option<&str>| Entrada { hay_instalada: true, version_instalada: v.map(str::to_string), ..e() };
        assert_eq!(decidir(&inst(Some("0.8.0"))), Pantalla::Actualizar { de: "0.8.0".into() });
        assert_eq!(decidir(&inst(Some("v0.8.3"))), Pantalla::Actualizar { de: "0.8.3".into() });
        assert_eq!(decidir(&inst(None)), Pantalla::Actualizar { de: "?".into() });
        assert_eq!(decidir(&inst(Some("basura"))), Pantalla::Actualizar { de: "basura".into() });
        assert_eq!(decidir(&inst(Some("0.9.0"))), Pantalla::AbrirInstalada { cerrar: false });
        assert_eq!(decidir(&Entrada { forzar: true, ..inst(Some("0.9")) }), Pantalla::AbrirInstalada { cerrar: true });
        assert_eq!(decidir(&inst(Some("0.10.0"))), Pantalla::MasVieja { instalada: "0.10.0".into() });
        // La decisión de «probar» no tapa una actualización ni una versión más nueva
        assert_eq!(decidir(&Entrada { probar: true, ..inst(Some("0.8.0")) }), Pantalla::Actualizar { de: "0.8.0".into() });
        assert_eq!(decidir(&Entrada { probar: true, ..inst(Some("1.0.0")) }), Pantalla::MasVieja { instalada: "1.0.0".into() });
        // El exe instalado no existe aunque quede el registro: como si no hubiera
        assert_eq!(decidir(&Entrada { hay_instalada: false, version_instalada: Some("0.8.0".into()), ..e() }), Pantalla::Bienvenida);
    }

    #[test]
    fn cadenas_del_registro() {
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
        // Las comillas van emparejadas (cmd /s /c "…" quita solo las de fuera)
        assert_eq!(o.matches('"').count() % 2, 0);
        assert_eq!(orden_borrado_respaldo(dir), format!("cmd.exe /d /s /c \"rd /s /q \"{dir}\"\""));
        assert_eq!(kb(0), 0);
        assert_eq!(kb(1), 1);
        assert_eq!(kb(2048), 2);
        assert_eq!(kb(2049), 3);
    }

    #[test]
    fn rutas_de_prueba_y_reales() {
        let r = rutas_de(Some(PathBuf::from(r"C:\tmp\prueba")));
        assert_eq!(r.exe, PathBuf::from(r"C:\tmp\prueba\Programs\Glassbar\glassbar.exe"));
        assert_eq!(r.acceso, PathBuf::from(r"C:\tmp\prueba\StartMenu\Glassbar.lnk"));
        assert_eq!(r.appdata, PathBuf::from(r"C:\tmp\prueba\AppData"));
        assert_eq!(r.clave_desinstalar(), r"Software\GlassbarPrueba\Uninstall\Glassbar");
        assert_eq!(r.clave_run(), r"Software\GlassbarPrueba\Run");
        let real = rutas_de(None);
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
