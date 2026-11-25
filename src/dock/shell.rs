//! Lo que el Dock necesita de Windows: las ventanas de apps (con su ejecutable y su AUMID, como las
//! agrupa la barra de tareas), las ancladas de la barra de tareas, nombres e iconos del shell, abrir,
//! traer al frente, minimizar y cerrar, y los avisos del centro de notificaciones.

use super::*;
use super::model::{norm, Ident, Target, Win};
use windows::core::{Interface, GUID, PWSTR};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

/// System.AppUserModel.ID: con qué app agrupa Windows una ventana o un acceso directo.
const PKEY_AUMID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
/// Configuración de Windows (app empaquetada).
pub(super) const SETTINGS_AUMID: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
pub(super) const TERMINAL_AUMID: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App";
/// La Papelera (para su icono, que cambia si está vacía o llena).
pub(super) const TRASH: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// Texto de una propiedad (libera lo que reserva).
unsafe fn store_string(ps: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let mut v = ps.GetValue(key).ok()?;
        let s = PropVariantToStringAlloc(&v).ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s });
        let _ = PropVariantClear(&mut v);
        s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// AUMID que una ventana dice tener (las de la Store, los navegadores, las apps web…). None si no dice.
fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let ps: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        store_string(&ps, &PKEY_AUMID)
    }
}

// ---------------------------------------------------------------- ventanas
/// Lo ya averiguado de cada ventana y proceso (abrir procesos y leer propiedades no es gratis: con esto,
/// mirar las ventanas cada segundo apenas cuesta).
#[derive(Default)]
pub(super) struct WinCache {
    exe: HashMap<u32, String>,
    /// ventana → (proceso, ejecutable, AUMID, cuándo se miró el AUMID)
    win: HashMap<isize, (u32, String, Option<String>, Instant)>,
}

/// Ventanas de apps (las de Alt+Tab del escritorio virtual actual) en orden Z, sin las de macbar.
pub(super) fn snapshot(c: &mut WinCache) -> Vec<Win> {
    let own = std::process::id();
    let mut out = Vec::new();
    for h in sys::app_windows() {
        let pid0 = sys::window_pid(h);
        if pid0 == own { continue; }
        let key = h.0 as isize;
        // Hay apps que ponen su AUMID un rato después de crear la ventana: se vuelve a mirar cada 15 s
        let fresh = c.win.get(&key).is_some_and(|e| e.0 == pid0 && !e.1.ends_with("\\applicationframehost.exe") && e.3.elapsed() < Duration::from_secs(15));
        if !fresh {
            let pid = sys::real_pid(h);
            let exe = c.exe.entry(pid).or_insert_with(|| sys::process_path(pid).map(|p| norm(&p)).unwrap_or_default()).clone();
            c.win.insert(key, (pid0, exe, window_aumid(h).map(|a| norm(&a)), Instant::now()));
        }
        let Some(e) = c.win.get(&key) else { continue };
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
        let title = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        out.push(Win { hwnd: key, exe: e.1.clone(), aumid: e.2.clone(), title, min: unsafe { IsIconic(h).as_bool() } });
    }
    // Lo de ventanas que ya no existen se olvida
    c.win.retain(|k, _| out.iter().any(|w| w.hwnd == *k));
    if c.exe.len() > 200 { c.exe.clear(); }
    out
}

/// Ventana activa (la de arriba de su familia: un diálogo cuenta como su ventana principal).
pub(super) fn foreground() -> isize {
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() { return 0; }
        let root = GetAncestor(h, GA_ROOTOWNER);
        if root.0.is_null() { h.0 as isize } else { root.0 as isize }
    }
}

// ---------------------------------------------------------------- apps
/// Cómo se reconoce lo anclado: el .exe y el AUMID de un acceso directo, el .exe tal cual o el AUMID.
pub(super) fn ident(t: &Target) -> Ident {
    match t {
        Target::App(a) => Ident { exe: None, aumid: Some(norm(a)) },
        Target::Path(p) if p.to_lowercase().ends_with(".lnk") => lnk_ident(p).unwrap_or_default(),
        Target::Path(p) => Ident { exe: Some(norm(p)), aumid: None },
    }
}

fn lnk_ident(p: &str) -> Option<Ident> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = sl.cast().ok()?;
        pf.Load(&HSTRING::from(p), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        let _ = sl.GetPath(&mut buf, std::ptr::null_mut(), 0);
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let exe = String::from_utf16_lossy(&buf[..n]);
        let aumid = sl.cast::<IPropertyStore>().ok().and_then(|ps| store_string(&ps, &PKEY_AUMID));
        Some(Ident { exe: (!exe.trim().is_empty()).then(|| norm(&exe)), aumid: aumid.map(|a| norm(&a)) })
    }
}

/// Nombre que enseña el shell (el de Inicio y el Explorador).
pub(super) fn display_name(parsing: &str) -> Option<String> {
    unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let p = it.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// ¿Existe? (el archivo, o la app en «Todas las aplicaciones»)
pub(super) fn exists(t: &Target) -> bool {
    match t {
        Target::Path(p) => std::path::Path::new(p).exists(),
        Target::App(_) => unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(t.parsing()), None).is_ok() },
    }
}

/// Descripción del ejecutable («Microsoft Edge», «Explorador de Windows»…).
fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let h = HSTRING::from(path);
        let n = GetFileVersionInfoSizeW(&h, None);
        if n == 0 || n > 4 << 20 { return None; }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(&h, None, n, buf.as_mut_ptr() as _).ok()?;
        let (mut p, mut len): (*mut core::ffi::c_void, u32) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(buf.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool() || len < 4 || p.is_null() { return None; }
        let tr = std::slice::from_raw_parts(p as *const u16, 2);
        let q = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", tr[0], tr[1]));
        if !VerQueryValueW(buf.as_ptr() as _, &q, &mut p, &mut len).as_bool() || len == 0 || p.is_null() { return None; }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len as usize));
        let s = s.trim_end_matches('\0').trim().to_string();
        (!s.is_empty() && s.chars().count() <= 40).then_some(s)
    }
}

/// Nombre de un ejecutable para enseñarlo: los de Windows como los llama la barra; los demás, por su
/// descripción o, sin ella, por el nombre del archivo.
pub(super) fn exe_name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(file);
    match stem.to_lowercase().as_str() {
        "explorer" => return i18n::t("Explorador").to_string(),
        "windowsterminal" => return "Terminal".to_string(),
        _ => {}
    }
    file_description(path).unwrap_or_else(|| { let mut c = stem.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() })
}

/// Nombre de lo anclado.
pub(super) fn name_of(t: &Target) -> String {
    match t {
        Target::Path(p) if p.to_lowercase().ends_with(".exe") => exe_name(p),
        Target::Path(p) => display_name(p).unwrap_or_else(|| {
            let f = p.rsplit('\\').next().unwrap_or(p);
            f.rsplit_once('.').map(|x| x.0).unwrap_or(f).to_string()
        }),
        Target::App(_) => display_name(&t.parsing()).unwrap_or_else(|| i18n::t("App").to_string()),
    }
}

/// Icono del shell a `px` × `px` (BGRA premultiplicado): el de Inicio y el Explorador, a buena resolución.
pub(super) fn icon(parsing: &str, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let hb = f.GetImage(SIZE { cx: px as i32, cy: px as i32 }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let b = wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok();
        let _ = DeleteObject(HGDIOBJ(hb.0));
        crate::wic_square_n(&wic, &b?.into(), px)
    }
}

// ---------------------------------------------------------------- abrir y manejar ventanas
pub(super) fn launch(t: &Target) { sys::open(&t.parsing()); }

/// Otra ventana de la app: el Explorador abre una nueva; el resto se vuelve a abrir (los navegadores y
/// casi todas las apps abren otra ventana; las de una sola ventana, la traen al frente).
pub(super) fn new_window(t: &Target, exe: Option<&str>) {
    let is_explorer = |p: &str| p.to_lowercase().ends_with("\\explorer.exe");
    if exe.is_some_and(is_explorer) || matches!(t, Target::Path(p) if is_explorer(p)) { sys::open("explorer.exe"); return; }
    launch(t);
}

pub(super) fn activate(h: isize) { sys::activate(HWND(h as _)); }
pub(super) fn minimize(h: isize) { sys::minimize(HWND(h as _)); }
pub(super) fn close(h: isize) { sys::close(HWND(h as _)); }

/// Vacía la Papelera (Windows pregunta antes con su propio diálogo).
pub(super) fn empty_trash() {
    unsafe { let _ = SHEmptyRecycleBinW(Some(bar_hwnd()), PCWSTR::null(), 0); }
}

/// ¿Hay alguna ventana de app (no minimizada) encima de ese rectángulo de pantalla? Entonces lo que se
/// ve tras el Dock no es el fondo de pantalla y el cristal no debe fingir que lo es.
pub(super) fn covered(r: RECT) -> bool {
    let own = std::process::id();
    sys::app_windows().into_iter().any(|h| unsafe {
        if sys::window_pid(h) == own || IsIconic(h).as_bool() { return false; }
        // El rectángulo que se ve (sin el borde invisible de Windows 11)
        let mut v = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(h, &mut v).is_err() { return false; }
        v.left < r.right && r.left < v.right && v.top < r.bottom && r.top < v.bottom
    })
}

// ---------------------------------------------------------------- ancladas de la barra de tareas
fn reg_binary(key: &str, val: &str) -> Vec<u8> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let (k, v) = (HSTRING::from(key), HSTRING::from(val));
        let mut size = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, None, Some(&mut size)).is_err() || size == 0 || size > 1 << 20 { return Vec::new(); }
        let mut buf = vec![0u8; size as usize];
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).is_err() { return Vec::new(); }
        buf.truncate(size as usize);
        buf
    }
}

/// Lo anclado en la barra de tareas de Windows, en su orden: los accesos directos de su carpeta y las
/// apps empaquetadas que guarda el registro (solo se lee; nunca se cambia nada).
pub(super) fn taskbar_pins() -> Vec<Target> {
    let dir = std::env::var("APPDATA").unwrap_or_default() + "\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar";
    let mut names: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.to_lowercase().ends_with(".lnk")).collect()).unwrap_or_default();
    names.sort();
    let blob = reg_binary("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband", "Favorites");
    let mut found: Vec<(usize, Target)> = model::order_by_blob(&blob, &names).into_iter()
        .map(|i| (model::utf16_find(&blob, &names[i]).unwrap_or(usize::MAX), Target::Path(format!("{dir}\\{}", names[i])))).collect();
    for (pos, a) in model::blob_aumids(&blob) {
        let t = Target::App(a);
        if exists(&t) && !found.iter().any(|f| f.1.key() == t.key()) { found.push((pos, t)); }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// Navegador por defecto (el que abre los enlaces https).
fn default_browser() -> Option<String> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let hr = AssocQueryStringW(ASSOCF(0x1000) /* ASSOCF_IS_PROTOCOL */, ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n);
        if hr.is_err() { return None; }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let p = String::from_utf16_lossy(&buf[..len]);
        (p.to_lowercase().ends_with(".exe") && std::path::Path::new(&p).exists()).then_some(p)
    }
}

/// Si no hay nada anclado que leer: Explorador, navegador por defecto, Terminal y Configuración.
pub(super) fn defaults() -> Vec<Target> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut v = vec![Target::Path(format!("{win}\\explorer.exe"))];
    if let Some(b) = default_browser() { v.push(Target::Path(b)); }
    for a in [TERMINAL_AUMID, SETTINGS_AUMID] {
        let t = Target::App(a.into());
        if exists(&t) { v.push(t); }
    }
    v
}

/// Lo que se ancla al pulsar «Anclar» en una app abierta: su AUMID si Windows la tiene en «Todas las
/// aplicaciones» (así se abre como desde Inicio); si no, su ejecutable.
pub(super) fn pin_target(exe: &str, aumid: Option<&str>) -> Option<Target> {
    if let Some(a) = aumid {
        let t = Target::App(a.to_string());
        if exists(&t) { return Some(t); }
    }
    (!exe.is_empty()).then(|| Target::Path(exe.to_string()))
}

// ---------------------------------------------------------------- avisos
/// Avisos de cada app en el centro de notificaciones (AUMID, cuántos). None si macbar no tiene permiso
/// para leerlos (se pide desde el widget del móvil; aquí nunca se pide).
pub(super) fn notif_counts() -> Option<Vec<(String, u32)>> {
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
    use windows::UI::Notifications::NotificationKinds;
    let l = UserNotificationListener::Current().ok()?;
    if l.GetAccessStatus().ok()? != UserNotificationListenerAccessStatus::Allowed { return None; }
    let v = l.GetNotificationsAsync(NotificationKinds::Toast).ok()?.join().ok()?;
    let mut out: Vec<(String, u32)> = Vec::new();
    for n in v {
        let a = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|h| h.to_string()).unwrap_or_default();
        if a.is_empty() { continue; }
        match out.iter_mut().find(|o| o.0 == a) { Some(o) => o.1 += 1, None => out.push((a, 1)) }
    }
    Some(out)
}
