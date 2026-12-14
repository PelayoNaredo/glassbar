//! Own search: Start menu apps (Store ones too), Windows Search index files, Settings pages, calculator
//! and web. Fully keyboard-driven: type, ↑/↓, Enter (Ctrl+Enter opens the file's folder).

use super::*;
use popup::{Content, Re, Ui};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{channel as s_channel, Sender as SSender};
use windows::core::{Interface, BSTR, GUID};
use windows::Win32::System::Variant::VARIANT;

pub const W: f32 = 600.0;
const PAD: f32 = 12.0;
const INPUT_H: f32 = 50.0;
const HDR: f32 = 24.0;
const ROW: f32 = 38.0;
const BEST: f32 = 58.0;
const ICON_PX: u32 = 64;
const ID_ROW0: u32 = 100;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cat { App, File, Folder, Setting, Web, Calc, Clip, Link, Win, Cmd, Emoji, Color, Ext }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Sec { Calc, Best, Recent, Clip, Win, Cmd, Emoji, Apps, Settings, Files, Marks, Web, Ext }

impl Sec {
    fn label(self) -> &'static str {
        i18n::t(match self {
            Sec::Calc => "Calculadora", Sec::Best => "Mejor resultado", Sec::Recent => "Recientes", Sec::Clip => "Portapapeles", Sec::Win => "Ventana", Sec::Cmd => "Comandos", Sec::Emoji => "Emojis",
            Sec::Apps => "Aplicaciones", Sec::Settings => "Configuración", Sec::Files => "Archivos y carpetas", Sec::Marks => "Marcadores", Sec::Web => "Web", Sec::Ext => "Extensión",
        })
    }
}

#[derive(Clone)]
struct Item { cat: Cat, title: String, sub: String, target: String, icon: Option<Arc<Vec<u8>>>, score: i32 }

/// What the search thread has found for query `ver`.
#[derive(Default)]
struct Out { ver: u64, apps: Vec<Item>, settings: Vec<Item>, files: Vec<Item>, recent: Vec<Item>, files_done: bool }
static OUT: Mutex<Out> = Mutex::new(Out { ver: 0, apps: Vec::new(), settings: Vec::new(), files: Vec::new(), recent: Vec::new(), files_done: true });
/// Preview to the right of the search (Ctrl+Y); lasts while Glassbar is running.
static PREVIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Latest requested query: the thread drops stale ones.
static LATEST: AtomicU64 = AtomicU64::new(0);

enum Job { Query(u64, String) }
static JOBS: OnceLock<SSender<Job>> = OnceLock::new();
fn job(j: Job) {
    let tx = JOBS.get_or_init(|| { let (tx, rx) = s_channel(); std::thread::spawn(move || worker(rx)); tx });
    let _ = tx.send(j);
}

/// Text prefilled the next time it opens.
static PENDING_QUERY: Mutex<Option<String>> = Mutex::new(None);

/// Opens the search with some text already typed.
pub fn open_with(text: &str) {
    *PENDING_QUERY.lock().unwrap() = Some(text.to_string());
    if popup::open_kind() != Some(popup::Kind::Search) { toggle(); }
}

/// Opens or closes the search, centered under the bar.
pub fn toggle() {
    let s = scale_of(bar_hwnd());
    let pm = crate::displays::bar_display();
    let wpx = (W * s) as i32;
    popup::toggle(popup::Kind::Search, pm.rc.left + pm.width() / 2 + wpx / 2);
}

/// Lowercase without accents, to compare as a person would.
pub(crate) fn fold(s: &str) -> String {
    s.chars().flat_map(|c| c.to_lowercase()).map(|c| match c {
        'á' | 'à' | 'ä' | 'â' => 'a', 'é' | 'è' | 'ë' | 'ê' => 'e', 'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o', 'ú' | 'ù' | 'ü' | 'û' => 'u', 'ñ' => 'n', 'ç' => 'c', c => c,
    }).collect()
}

/// How much `name` matches the query (both already `fold`ed). None = no match.
pub(crate) fn score(q: &str, name: &str) -> Option<i32> {
    if q.is_empty() { return None; }
    if name == q { return Some(1000); }
    if name.starts_with(q) { return Some(900 - (name.len() as i32 - q.len() as i32).min(100)); }
    // Ignoring dashes and spaces: "wifi" → "Wi-Fi", "onedrive" → "One Drive"
    let compact = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let (cq, cn) = (compact(q), compact(name));
    if !cq.is_empty() && cn.starts_with(&cq) { return Some(880 - (cn.len() as i32 - cq.len() as i32).min(100)); }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if words.iter().any(|w| w.starts_with(q)) { return Some(760); }
    let qw: Vec<&str> = q.split_whitespace().collect();
    if qw.len() > 1 && qw.iter().all(|x| words.iter().any(|w| w.starts_with(x))) { return Some(720); }
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if q.len() >= 2 && initials.starts_with(q) { return Some(650); }
    if name.contains(q) { return Some(500); }
    // Letters in order with gaps ("vscode" → "Visual Studio Code")
    if q.chars().count() >= 3 {
        let mut it = name.chars();
        if q.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|n| n == c)) { return Some(200); }
    }
    None
}

/// Truncates on the left (paths: what matters is at the end).
fn ltrunc(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { "…".to_string() + &s.chars().skip(n - max + 1).collect::<String>() }
}


fn calc(q: &str) -> Option<String> {
    let s: String = q.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(',', ".").replace(['x', 'X', '×'], "*").replace('÷', "/");
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || "+-*/^().%".contains(c)) { return None; }
    // Needs a real operation between numbers ("12" or "-3" alone don't count)
    if !s.chars().skip(1).any(|c| "+-*/^%".contains(c)) || !s.chars().any(|c| c.is_ascii_digit()) { return None; }
    let b = s.as_bytes();
    let mut i = 0;
    let v = expr(b, &mut i)?;
    if i != b.len() || !v.is_finite() { return None; }
    let txt = if (v - v.round()).abs() < 1e-9 && v.abs() < 1e15 { format!("{}", v.round() as i64) } else {
        let t = format!("{v:.10}");
        t.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    Some(txt.replace('.', ","))
}
fn expr(b: &[u8], i: &mut usize) -> Option<f64> {
    let mut v = term(b, i)?;
    while *i < b.len() && (b[*i] == b'+' || b[*i] == b'-') { let op = b[*i]; *i += 1; let r = term(b, i)?; if op == b'+' { v += r } else { v -= r } }
    Some(v)
}
fn term(b: &[u8], i: &mut usize) -> Option<f64> {
    let mut v = power(b, i)?;
    while *i < b.len() && (b[*i] == b'*' || b[*i] == b'/') { let op = b[*i]; *i += 1; let r = power(b, i)?; if op == b'*' { v *= r } else { v /= r } }
    Some(v)
}
fn power(b: &[u8], i: &mut usize) -> Option<f64> {
    let base = unary(b, i)?;
    if *i < b.len() && b[*i] == b'^' { *i += 1; let e = power(b, i)?; return Some(base.powf(e)); }
    Some(base)
}
fn unary(b: &[u8], i: &mut usize) -> Option<f64> {
    if *i < b.len() && b[*i] == b'-' { *i += 1; return Some(-unary(b, i)?); }
    let mut v = if *i < b.len() && b[*i] == b'(' {
        *i += 1;
        let v = expr(b, i)?;
        if *i >= b.len() || b[*i] != b')' { return None; }
        *i += 1;
        v
    } else {
        let st = *i;
        while *i < b.len() && (b[*i].is_ascii_digit() || b[*i] == b'.') { *i += 1; }
        std::str::from_utf8(&b[st..*i]).ok()?.parse::<f64>().ok()?
    };
    while *i < b.len() && b[*i] == b'%' { *i += 1; v /= 100.0; }
    Some(v)
}

/// (name, uri, Spanish keywords, English keywords). The name is translated when shown.
const SETTINGS: &[(&str, &str, &str, &str)] = &[
    ("Wi-Fi", "ms-settings:network-wifi", "wifi red internet inalambrica", "wifi network internet wireless"),
    ("Red e Internet", "ms-settings:network", "red ethernet proxy conexion", "network ethernet proxy connection"),
    ("VPN", "ms-settings:network-vpn", "vpn", "vpn"),
    ("Modo avión", "ms-settings:network-airplanemode", "avion", "airplane flight"),
    ("Bluetooth y dispositivos", "ms-settings:bluetooth", "bluetooth dispositivos auriculares", "bluetooth devices headphones"),
    ("Ratón", "ms-settings:mousetouchpad", "raton mouse cursor puntero", "mouse cursor pointer"),
    ("Panel táctil", "ms-settings:devices-touchpad", "touchpad", "touchpad trackpad"),
    ("Impresoras y escáneres", "ms-settings:printers", "impresora escaner", "printer scanner"),
    ("Pantalla", "ms-settings:display", "pantalla resolucion brillo escala monitor proyectar duplicar extender", "display screen resolution brightness scale monitor project duplicate extend"),
    ("Pantalla inalámbrica", "ms-settings-connectabledevices:devicediscovery", "inalambrica miracast transmitir proyectar tele", "wireless miracast cast project tv"),
    ("Zona con cobertura inalámbrica móvil", "ms-settings:network-mobilehotspot", "punto acceso hotspot compartir internet", "hotspot tethering share internet"),
    ("Ahorro de batería", "ms-settings:batterysaver", "ahorro bateria energia", "battery saver energy"),
    ("Aplicaciones de inicio", "ms-settings:startupapps", "inicio arranque limpiar limpieza", "startup boot clean cleanup"),
    ("Luz nocturna", "ms-settings:nightlight", "noche luz azul", "night light blue"),
    ("Sonido", "ms-settings:sound", "sonido audio volumen altavoces microfono", "sound audio volume speakers microphone"),
    ("Notificaciones", "ms-settings:notifications", "avisos no molestar", "alerts do not disturb"),
    ("Energía y batería", "ms-settings:powersleep", "energia bateria suspension apagado", "power battery sleep shutdown"),
    ("Almacenamiento", "ms-settings:storagesense", "almacenamiento disco espacio liberar", "storage disk space free"),
    ("Multitarea", "ms-settings:multitasking", "ventanas ajustar escritorios", "windows snap desktops"),
    ("Portapapeles", "ms-settings:clipboard", "historial copiar", "history copy"),
    ("Personalización", "ms-settings:personalization", "personalizar apariencia", "personalize appearance"),
    ("Fondo de escritorio", "ms-settings:personalization-background", "fondo pantalla wallpaper imagen", "background wallpaper picture"),
    ("Colores", "ms-settings:colors", "modo oscuro claro color acento tema", "dark light mode color accent theme"),
    ("Temas", "ms-settings:themes", "tema", "theme"),
    ("Barra de tareas", "ms-settings:taskbar", "taskbar", "taskbar"),
    ("Aplicaciones instaladas", "ms-settings:appsfeatures", "apps programas desinstalar", "apps programs uninstall"),
    ("Aplicaciones predeterminadas", "ms-settings:defaultapps", "navegador predeterminado abrir con", "default browser open with"),
    ("Aplicaciones de inicio", "ms-settings:startupapps", "arranque inicio automatico", "startup boot automatic"),
    ("Tu información", "ms-settings:yourinfo", "cuenta usuario perfil", "account user profile"),
    ("Opciones de inicio de sesión", "ms-settings:signinoptions", "contrasena pin hello huella", "password pin hello fingerprint"),
    ("Fecha y hora", "ms-settings:dateandtime", "hora reloj zona horaria", "time clock time zone"),
    ("Idioma y región", "ms-settings:regionlanguage", "idioma teclado region", "language keyboard region"),
    ("Juegos", "ms-settings:gaming-gamebar", "game bar juegos captura", "game bar gaming capture"),
    ("Accesibilidad", "ms-settings:easeofaccess", "lupa narrador contraste", "magnifier narrator contrast accessibility"),
    ("Privacidad y seguridad", "ms-settings:privacy", "permisos camara microfono ubicacion", "permissions camera microphone location"),
    ("Windows Update", "ms-settings:windowsupdate", "actualizaciones actualizar update", "updates update"),
    ("Seguridad de Windows", "windowsdefender:", "antivirus defender firewall", "antivirus defender firewall security"),
    ("Acerca de", "ms-settings:about", "sistema equipo nombre especificaciones", "system pc name specs about"),
    ("Configuración", "ms-settings:", "ajustes configuracion", "settings preferences"),
];

fn settings_for(q: &str) -> Vec<Item> {
    let mut v: Vec<Item> = SETTINGS.iter().filter_map(|(n, uri, kw, kw_en)| {
        // Both the Spanish and the translated name match
        let name = i18n::t(n);
        let s = score(q, &fold(n)).max(score(q, &fold(name))).or_else(|| {
            // Keywords (both languages): weigh less than the name
            let words: Vec<&str> = kw.split(' ').chain(kw_en.split(' ')).collect();
            q.split_whitespace().all(|x| words.iter().any(|w| w.starts_with(x))).then_some(420)
        })?;
        // Loose letter matches in settings are just noise
        if s < 400 { return None; }
        Some(Item { cat: Cat::Setting, title: name.to_string(), sub: i18n::t("Configuración").into(), target: uri.to_string(), icon: None, score: s - 30 })
    }).collect();
    // Glassbar's own (by title, in the UI language)
    if q.chars().count() >= 3 {
        for (t, sec, i) in crate::settings::INDEX.lock().unwrap().1.iter() {
            let Some(s) = score(q, &fold(t)).filter(|s| *s >= 400) else { continue };
            v.push(Item { cat: Cat::Cmd, title: t.clone(), sub: format!("Glassbar · {sec}"), target: format!("ajuste:{i}"), icon: None, score: s - 40 });
        }
    }
    v.sort_by(|a, b| b.score.cmp(&a.score));
    v.truncate(3);
    v
}


fn recent_path() -> String { sys::config_dir() + "\\search_recent.txt" }

fn cat_code(c: Cat) -> char { match c { Cat::App => 'a', Cat::File => 'f', Cat::Folder => 'd', Cat::Setting => 's', Cat::Web => 'w', Cat::Calc => 'c', Cat::Clip => 'p', Cat::Link => 'l', Cat::Win => 'v', Cat::Cmd => 'k', Cat::Emoji => 'e', Cat::Color => 'o', Cat::Ext => 'x' } }
fn code_cat(c: &str) -> Option<Cat> { Some(match c { "a" => Cat::App, "f" => Cat::File, "d" => Cat::Folder, "s" => Cat::Setting, _ => return None }) }

fn load_recent() -> Vec<(Cat, String, String)> {
    if sys::demo() { return vec![(Cat::Setting, "Pantalla".into(), "ms-settings:display".into())]; }
    std::fs::read_to_string(recent_path()).unwrap_or_default().lines().filter_map(|l| {
        let mut p = l.splitn(3, '\t');
        Some((code_cat(p.next()?)?, p.next()?.to_string(), p.next()?.to_string()))
    }).collect()
}

fn remember(it: &Item) {
    if matches!(it.cat, Cat::Web | Cat::Calc | Cat::Clip | Cat::Link | Cat::Win | Cat::Cmd | Cat::Emoji | Cat::Color | Cat::Ext) { return; }
    let mut v = load_recent();
    v.retain(|(_, _, t)| *t != it.target);
    v.insert(0, (it.cat, it.title.clone(), it.target.clone()));
    v.truncate(8);
    let txt: String = v.iter().map(|(c, n, t)| format!("{}\t{}\t{}\n", cat_code(*c), n.replace(['\t', '\n'], " "), t)).collect();
    let _ = std::fs::create_dir_all(sys::config_dir());
    let _ = std::fs::write(recent_path(), txt);
}

/// A Start app: name, `fold`ed name, its `shell:AppsFolder` parsing name and shell item (for the icon).
/// Also used by the Launchpad.
pub(crate) struct App { pub name: String, pub key: String, pub parsing: String, pub item: IShellItem }

/// Start's "All apps" (desktop and Store), as Explorer enumerates them.
pub(crate) fn load_apps() -> Vec<App> {
    let mut out = Vec::new();
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut buf = [None];
            let mut got = 0u32;
            if en.Next(&mut buf, Some(&mut got)).is_err() || got == 0 { break; }
            let Some(item) = buf[0].take() else { break };
            let name = shell_name(&item, SIGDN_NORMALDISPLAY);
            let parsing = shell_name(&item, SIGDN_PARENTRELATIVEPARSING);
            if name.is_empty() || parsing.is_empty() { continue; }
            let key = fold(&name);
            // Uninstallers, help and readmes aren't apps anyone wants to open from here
            if ["uninstall", "desinstal", "readme", "leeme", "release notes"].iter().any(|b| key.contains(b)) { continue; }
            if [".url", ".txt", ".chm", ".html", ".htm", ".pdf"].iter().any(|e| parsing.to_lowercase().ends_with(e)) { continue; }
            out.push(App { name, key, parsing, item });
        }
    }
    out
}

fn shell_name(item: &IShellItem, kind: SIGDN) -> String {
    unsafe {
        match item.GetDisplayName(kind) {
            Ok(p) => { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }
            Err(_) => String::new(),
        }
    }
}

/// 64 px shell icon (the same Start / Explorer shows).
fn shell_icon(wic: &IWICImagingFactory, item: &IShellItem) -> Option<Vec<u8>> { shell_icon_px(wic, item, ICON_PX) }

/// Shell icon at `px` per side (premultiplied BGRA, square).
pub(crate) fn shell_icon_px(wic: &IWICImagingFactory, item: &IShellItem, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let f: IShellItemImageFactory = item.cast().ok()?;
        let hb = f.GetImage(SIZE { cx: px as i32, cy: px as i32 }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let b = wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok();
        let _ = DeleteObject(HGDIOBJ(hb.0));
        wic_square_n(wic, &b?.into(), px)
    }
}

fn path_icon(wic: &IWICImagingFactory, path: &str) -> Option<Vec<u8>> { path_icon_px(wic, path, ICON_PX) }

/// Icon of a file or shell name at `px` pixels.
pub(crate) fn path_icon_px(wic: &IWICImagingFactory, path: &str, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        shell_icon_px(wic, &item, px)
    }
}

// ---- Windows Search index (OLE DB via ADO, through IDispatch)
unsafe fn disp(d: &IDispatch, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Option<VARIANT> {
    unsafe {
        let n = HSTRING::from(name);
        let names = [PCWSTR(n.as_ptr())];
        let mut id = 0i32;
        d.GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, 0x0400, &mut id).ok()?;
        // DISPPARAMS takes the arguments in reverse
        let mut rev: Vec<VARIANT> = args.iter().rev().cloned().collect();
        let dp = DISPPARAMS { rgvarg: if rev.is_empty() { std::ptr::null_mut() } else { rev.as_mut_ptr() }, rgdispidNamedArgs: std::ptr::null_mut(), cArgs: rev.len() as u32, cNamedArgs: 0 };
        let mut out = VARIANT::default();
        d.Invoke(id, &GUID::zeroed(), 0x0400, flags, &dp, Some(&mut out), None, None).ok()?;
        Some(out)
    }
}
fn get(d: &IDispatch, name: &str) -> Option<VARIANT> { unsafe { disp(d, name, DISPATCH_PROPERTYGET, &[]) } }
fn call(d: &IDispatch, name: &str, args: &[VARIANT]) -> Option<VARIANT> { unsafe { disp(d, name, DISPATCH_METHOD, args) } }

fn connect() -> Option<IDispatch> {
    unsafe {
        let clsid = CLSIDFromProgID(w!("ADODB.Connection")).ok()?;
        let c: IDispatch = CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER).ok()?;
        call(&c, "Open", &[VARIANT::from("Provider=Search.CollatorDSO;Extended Properties='Application=Windows';")])?;
        Some(c)
    }
}

/// File filters in the query: «tipo:pdf», «hoy», «ayer», «semana», «mes» and «"text"» (inside the file).
/// → (name words, extra conditions). Sanitized: only letters, digits and . _ -
pub(crate) fn filters(q: &str) -> (Vec<String>, Vec<String>) {
    let sanitize = |w: &str| w.chars().filter(|c| c.is_alphanumeric() || "._-".contains(*c)).collect::<String>();
    let (mut words, mut extra) = (Vec::new(), Vec::new());
    // Quoted text is searched inside files
    let mut rest = String::new();
    for (i, chunk) in q.split('"').enumerate() {
        if i % 2 == 1 {
            let t: Vec<String> = chunk.split_whitespace().map(sanitize).filter(|w| !w.is_empty()).take(4).collect();
            if !t.is_empty() { extra.push(format!("CONTAINS(*, '\"{}\"')", t.join(" "))); }
        } else { rest += chunk; rest.push(' '); }
    }
    for w in rest.split_whitespace() {
        let l = w.to_lowercase();
        if let Some(e) = ["tipo:", "type:", "ext:"].iter().find_map(|p| l.strip_prefix(p)) {
            let e = sanitize(e.trim_start_matches('.'));
            if !e.is_empty() { extra.push(format!("System.FileExtension = '.{e}'")); }
            continue;
        }
        let days = match l.as_str() { "hoy" | "today" => Some(1), "ayer" | "yesterday" => Some(2), "semana" | "week" => Some(7), "mes" | "month" => Some(31), _ => None };
        if let Some(d) = days { extra.push(format!("System.DateModified >= DATEADD(DAY, -{d}, GETGMTDATE())")); continue; }
        let w = sanitize(w);
        if !w.is_empty() && words.len() < 4 { words.push(w); }
    }
    (words, extra)
}

fn index_files(conn: &IDispatch, q: &str) -> Vec<(String, String)> {
    // Only letters, digits and . _ - : nothing that could break the query
    let (words, extra) = filters(q);
    if words.is_empty() && extra.is_empty() { return Vec::new(); }
    let cond = words.iter().map(|w| format!("CONTAINS(System.FileName, '\"{w}*\"')")).chain(extra).collect::<Vec<_>>().join(" AND ");
    let scope = std::env::var("USERPROFILE").unwrap_or_default().replace('\\', "/");
    let sql = format!("SELECT TOP 60 System.ItemUrl, System.ItemNameDisplay FROM SystemIndex WHERE SCOPE='file:{scope}' AND {cond} ORDER BY System.Search.Rank DESC");
    let mut out = Vec::new();
    let Some(rs) = call(conn, "Execute", &[VARIANT::from(sql.as_str())]).and_then(|v| IDispatch::try_from(&v).ok()) else { return out };
    for _ in 0..60 {
        if get(&rs, "EOF").and_then(|v| bool::try_from(&v).ok()).unwrap_or(true) { break; }
        let field = |i: i32| -> String {
            get(&rs, "Fields").and_then(|f| IDispatch::try_from(&f).ok())
                .and_then(|f| unsafe { disp(&f, "Item", DISPATCH_PROPERTYGET | DISPATCH_METHOD, &[VARIANT::from(i)]) })
                .and_then(|x| IDispatch::try_from(&x).ok())
                .and_then(|x| get(&x, "Value"))
                .and_then(|v| BSTR::try_from(&v).ok()).map(|b| b.to_string()).unwrap_or_default()
        };
        let url = field(0);
        let name = field(1);
        if let Some(p) = url.strip_prefix("file:") {
            let p = p.replace('/', "\\");
            if !name.is_empty() && !junk(&p) { out.push((p, name)); }
        }
        if call(&rs, "MoveNext", &[]).is_none() { break; }
    }
    let _ = call(&rs, "Close", &[]);
    // What people look for is usually near the surface (Desktop, Documents…), not deep down
    out.sort_by_key(|(p, _)| p.matches('\\').count());
    out
}

/// Tool, cache and build folders: they fill the index but nobody searches them.
fn junk(p: &str) -> bool {
    let l = p.to_lowercase();
    if l.split('\\').skip(3).any(|seg| seg.starts_with('.') || seg.starts_with('$')) { return true; }
    ["\\appdata\\", "\\node_modules\\", "\\build\\", "\\target\\", "\\dist\\", "\\out\\", "\\bin\\", "\\obj\\", "\\vendor\\",
     "\\site-packages\\", "\\__pycache__\\", "\\library\\", "\\temp\\", "\\cache\\", "\\worktrees\\", "\\intermediates\\", "\\packages\\"]
        .iter().any(|x| l.contains(x))
}

/// Results of slow commands (git status, docker/wsl, Ollama): computed on their own thread, because
/// `rebuild` runs on the UI thread and must only read what's cached here.
struct Slow<T> { val: Option<(String, Instant, T)>, busy: bool }
impl<T> Slow<T> { const fn new() -> Self { Slow { val: None, busy: false } } }
type Containers = (Option<Vec<crate::containers::Container>>, Option<Vec<crate::containers::Container>>);
static SLOW_GIT: Mutex<Slow<Vec<(crate::deskdata::Repo, Option<usize>)>>> = Mutex::new(Slow::new());
static SLOW_OLLAMA: Mutex<Slow<Option<Vec<(String, u64, u64)>>>> = Mutex::new(Slow::new());
static SLOW_CONT: Mutex<Slow<Containers>> = Mutex::new(Slow::new());

/// Should `slow` start a refresh? (value for another key, missing or older than `fresh`, and none running)
fn slow_due(val_key: Option<&str>, age: Option<Duration>, key: &str, busy: bool, fresh: Duration) -> bool {
    !busy && (val_key != Some(key) || age.is_none_or(|a| a >= fresh))
}

/// Cached value for `key` (if under a minute old); refreshes it in the background and repaints the panel.
fn slow<T: Clone + Send + 'static>(cell: &'static Mutex<Slow<T>>, key: &str, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let mut c = cell.lock().unwrap();
    let (vk, age) = c.val.as_ref().map(|v| (Some(v.0.as_str()), Some(v.1.elapsed()))).unwrap_or((None, None));
    let out = c.val.as_ref().filter(|v| v.0 == key && v.1.elapsed() < Duration::from_secs(60)).map(|v| v.2.clone());
    if slow_due(vk, age, key, c.busy, Duration::from_secs(5)) {
        c.busy = true;
        let key = key.to_string();
        std::thread::spawn(move || {
            let v = f();
            { let mut c = cell.lock().unwrap(); c.val = Some((key, Instant::now(), v)); c.busy = false; }
            popup::notify(popup::Kind::Search);
        });
    }
    out
}

fn worker(rx: std::sync::mpsc::Receiver<Job>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { return };
    let mut apps = load_apps();
    let mut loaded = Instant::now();
    let mut icons: HashMap<String, Option<Arc<Vec<u8>>>> = HashMap::new();
    let mut conn: Option<IDispatch> = None;
    let icon_of = |icons: &mut HashMap<String, Option<Arc<Vec<u8>>>>, key: &str, f: &dyn Fn() -> Option<Vec<u8>>| -> Option<Arc<Vec<u8>>> {
        if icons.len() > 600 { icons.clear(); }
        icons.entry(key.to_string()).or_insert_with(|| f().map(Arc::new)).clone()
    };
    while let Ok(mut j) = rx.recv() {
        // Only the latest query counts
        while let Ok(n) = rx.try_recv() { j = n; }
        let Job::Query(ver, q) = j;
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        // Newly installed apps: reload the list now and then
        if loaded.elapsed() > Duration::from_secs(300) { apps = load_apps(); loaded = Instant::now(); }
        let recent = load_recent();
        let fq = fold(q.trim());
        if fq.is_empty() {
            let items: Vec<Item> = recent.iter().filter_map(|(c, n, t)| {
                let icon = match c {
                    Cat::App => apps.iter().find(|a| a.parsing == *t).and_then(|a| icon_of(&mut icons, t, &|| shell_icon(&wic, &a.item))),
                    Cat::File | Cat::Folder => { if !std::path::Path::new(t).exists() { return None; } icon_of(&mut icons, t, &|| path_icon(&wic, t)) }
                    _ => None,
                };
                let sub = match c { Cat::App => i18n::t("Aplicación").into(), Cat::Setting => i18n::t("Configuración").into(), _ => ltrunc(&parent_of(t), 46) };
                // Settings: name in the current language, even if saved in the other
                let title = match c { Cat::Setting => SETTINGS.iter().find(|s| s.1 == t).map(|s| i18n::t(s.0).to_string()).unwrap_or_else(|| n.clone()), _ => n.clone() };
                Some(Item { cat: *c, title, sub, target: t.clone(), icon, score: 0 })
            }).collect();
            let mut o = OUT.lock().unwrap();
            *o = Out { ver, recent: items, files_done: true, ..Default::default() };
            drop(o);
            popup::notify(popup::Kind::Search);
            continue;
        }
        // 1) Apps and settings: immediately
        let mut found: Vec<(i32, usize)> = apps.iter().enumerate().filter_map(|(i, a)| {
            let s = score(&fq, &a.key)?;
            let boost = if recent.iter().any(|(_, _, t)| *t == a.parsing) { 120 } else { 0 } + search_extra::boost(&fq, &a.parsing);
            Some((s + boost, i))
        }).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(apps[a.1].name.len().cmp(&apps[b.1].name.len())));
        // Fuzzy matches only if there's nothing better
        if found.first().is_some_and(|f| f.0 >= 500) { found.retain(|f| f.0 >= 500); }
        found.truncate(5);
        let app_items: Vec<Item> = found.iter().map(|(s, i)| {
            let a = &apps[*i];
            let icon = icon_of(&mut icons, &a.parsing, &|| shell_icon(&wic, &a.item));
            Item { cat: Cat::App, title: a.name.clone(), sub: i18n::t("Aplicación").into(), target: a.parsing.clone(), icon, score: *s }
        }).collect();
        let settings = settings_for(&fq);
        // A sum ("12*3") isn't a file name
        let want_files = fq.chars().count() >= 2 && calc(&q).is_none();
        {
            let mut o = OUT.lock().unwrap();
            let keep = if o.ver == ver { std::mem::take(&mut o.files) } else { Vec::new() };
            *o = Out { ver, apps: app_items, settings, files: keep, recent: Vec::new(), files_done: !want_files };
        }
        popup::notify(popup::Kind::Search);
        if !want_files { continue; }
        // 2) Index files: slower; skipped if something else was typed meanwhile
        std::thread::sleep(Duration::from_millis(60));
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        if conn.is_none() { conn = connect(); }
        let files = if sys::demo() {
            // Made-up files (real ones belong to the user)
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            ["Presupuesto 2026.xlsx", "Notas de la reunión.docx", "Fotos del viaje"].iter()
                .filter(|n| fold(n).split_whitespace().any(|w| w.starts_with(&fold(q.trim())))).map(|n| (format!("{home}\\Documents\\{n}"), n.to_string())).collect()
        } else if let Some(v) = filters(q.trim()).1.is_empty().then(|| crate::everything::search(q.trim(), 8)).flatten() {
            // Everything running: whole disk, instantly
            v
        } else { match &conn { Some(c) => index_files(c, q.trim()), None => Vec::new() } };
        if files.is_empty() && conn.is_some() && LATEST.load(Ordering::Relaxed) == ver {
            // The connection may have dropped (service restarted): rebuilt next time
            conn = None;
        }
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        // Most chosen for this text first (stable order for the rest)
        let mut files = files;
        files.sort_by_key(|(p, _)| -search_extra::boost(&fq, p));
        let file_items: Vec<Item> = files.into_iter().take(5).map(|(p, n)| {
            let dir = std::fs::metadata(&p).map(|m| m.is_dir()).unwrap_or(false);
            let icon = icon_of(&mut icons, &p, &|| path_icon(&wic, &p));
            Item { cat: if dir { Cat::Folder } else { Cat::File }, title: n, sub: ltrunc(&parent_of(&p), 46), target: p, icon, score: 0 }
        }).collect();
        let mut o = OUT.lock().unwrap();
        if o.ver == ver { o.files = file_items; o.files_done = true; }
        drop(o);
        popup::notify(popup::Kind::Search);
    }
}

/// MACBAR_SEARCHTEST="query": writes what the search would find to %TEMP%\glassbar_search.txt.
pub fn selftest(q: &str) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    if q == "__teclas" {
        // Type "winrar" and delete it letter by letter
        let mut p = SearchPanel::new();
        p.shown();
        let mut s = String::new();
        for c in "winrar".chars().chain(std::iter::repeat_n('\u{8}', 6)) {
            p.chr(c);
            std::thread::sleep(Duration::from_millis(120));
            p.data();
            s += &format!("{:?} -> «{}» filas={} alto={}\n", c, p.query, p.rows.len(), p.size().1);
        }
        let _ = std::fs::write(std::env::temp_dir().join("glassbar_search.txt"), s);
        return;
    }
    if let Some(query_text) = q.strip_prefix("__filas:") {
        // Type a full query and record the rows (title | subtitle)
        let mut p = SearchPanel::new();
        p.shown();
        for c in query_text.chars() { p.chr(c); }
        std::thread::sleep(Duration::from_millis(400));
        p.data();
        let s: String = format!("indice {}\n", crate::settings::INDEX.lock().unwrap().1.len()) + &p.rows.iter().map(|r| format!("{} | {} | {}\n", r.it.title, r.it.sub, r.it.target)).collect::<String>();
        let _ = std::fs::write(std::env::temp_dir().join("glassbar_search.txt"), s);
        return;
    }
    let t = Instant::now();
    let apps = load_apps();
    let mut s = format!("apps cargadas: {} en {} ms\n", apps.len(), t.elapsed().as_millis());
    let fq = fold(q);
    let mut f: Vec<(i32, &App)> = apps.iter().filter_map(|a| Some((score(&fq, &a.key)?, a))).collect();
    f.sort_by(|a, b| b.0.cmp(&a.0));
    for (sc, a) in f.iter().take(5) { s += &format!("APP {sc} {} | {}\n", a.name, a.parsing); }
    for it in settings_for(&fq) { s += &format!("SET {} {} | {}\n", it.score, it.title, it.target); }
    let t = Instant::now();
    match connect() {
        Some(c) => { for (p, n) in index_files(&c, q) { s += &format!("FILE {n} | {p}\n"); } s += &format!("índice: {} ms\n", t.elapsed().as_millis()); }
        None => s += "índice: sin conexión\n",
    }
    s += &format!("calc: {:?}\n", calc(q));
    s += &format!("unidades: {:?}\n", search_extra::convert(q));
    s += &format!("acceso: {:?}\n", search_extra::quicklink(q, url_encode));
    if let Ok(wic) = unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } {
        if let Some((_, a)) = f.first() { s += &format!("icono app: {:?} bytes\n", shell_icon(&wic, &a.item).map(|v| v.len())); }
    }
    let _ = std::fs::write(std::env::temp_dir().join("glassbar_search.txt"), s);
}

fn parent_of(p: &str) -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let dir = std::path::Path::new(p).parent().map(|d| d.display().to_string()).unwrap_or_default();
    match dir.strip_prefix(&home) { Some(r) => format!("~{r}"), None => dir }
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        b' ' => "+".into(),
        _ => format!("%{b:02X}"),
    }).collect()
}

pub(crate) fn read_clipboard() -> Option<String> {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    unsafe {
        OpenClipboard(None).ok()?;
        let mut out = None;
        if let Ok(h) = GetClipboardData(13 /* CF_UNICODETEXT */) {
            let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
            if !p.is_null() {
                let mut n = 0; while *p.add(n) != 0 && n < 400 { n += 1; }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(HGLOBAL(h.0));
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// System commands: «bloquear», «papelera», «modo oscuro»…
fn cmd_items(q: &str) -> Vec<Item> {
    let fq = fold(q.trim());
    if fq.chars().count() < 3 { return Vec::new(); }
    let mut v: Vec<Item> = search_extra::CMDS.iter().filter_map(|(code, name, kes, ken, _)| {
        let title = i18n::t(name);
        let words = fold(&format!("{} {}", if i18n::en() { ken } else { kes }, title));
        let s = score(&fq, &fold(title)).unwrap_or(0).max(
            if fq.split_whitespace().all(|w| words.split_whitespace().any(|k| k.starts_with(w))) { 880 } else { 0 });
        (s >= 600).then(|| Item { cat: Cat::Cmd, title: title.to_string(), sub: String::new(), target: code.to_string(), icon: None, score: s })
    }).collect();
    v.sort_by(|a, b| b.score.cmp(&a.score));
    v
}

/// Place the foreground window: «izquierda», «maximizar», «esquina arriba derecha»…
fn win_items(q: &str) -> Vec<Item> {
    let fq = fold(q.trim());
    if fq.chars().count() < 3 { return Vec::new(); }
    let fg = last_fg();
    if fg.0.is_null() { return Vec::new(); }
    let sub = trunc(&search_extra::win_title(fg), 40);
    let mut v: Vec<Item> = search_extra::WIN_ACTS.iter().filter_map(|(code, name, kes, ken)| {
        let title = i18n::t(name);
        let words = fold(&format!("{} {}", if i18n::en() { ken } else { kes }, title));
        let s = score(&fq, &fold(title)).unwrap_or(0).max(
            if fq.split_whitespace().all(|w| words.split_whitespace().any(|k| k.starts_with(w))) { 900 } else { 0 });
        (s >= 600).then(|| Item { cat: Cat::Win, title: title.to_string(), sub: sub.clone(), target: code.to_string(), icon: None, score: s })
    }).collect();
    v.sort_by(|a, b| b.score.cmp(&a.score));
    v
}

/// Copied texts containing `q` (all if empty), as rows.
fn clip_items(q: &str) -> Vec<Item> {
    let fq = fold(q.trim());
    let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    // Pinned first (Ctrl+Enter pins or unpins)
    let pinned = search_extra::pinned_clips();
    let mut v: Vec<Item> = pinned.iter().filter(|t| fq.is_empty() || fold(t).contains(&fq)).map(|t| {
        Item { cat: Cat::Clip, title: one(t), sub: i18n::t("Fijado · Ctrl+Intro lo suelta").into(), target: t.clone(), icon: None, score: 0 }
    }).collect();
    v.extend(search_extra::clips().into_iter().filter(|(t, _)| !pinned.contains(t) && (fq.is_empty() || fold(t).contains(&fq))).map(|(t, at)| {
        Item { cat: Cat::Clip, title: one(&t), sub: deskdata::ago(at), target: t, icon: None, score: 0 }
    }));
    v
}

// ---------------------------------------------------------------- panel
struct Row { it: Item, sec: Sec, born: Instant, delay: f32 }

pub struct SearchPanel {
    query: String,
    /// Ctrl+A: the next keystroke replaces everything
    all: bool,
    ver: u64,
    rows: Vec<Row>,
    sel: usize,
    files_pending: bool,
    asked: Instant,
    opened: Instant,
    last: Instant,
    /// Highlight of the selected row: slides to it
    sel_y: f32, sel_h: f32,
    hover_prev: Option<u32>,
    recent: Vec<Item>,
    calc: Option<String>,
    bmps: HashMap<String, ID2D1Bitmap>,
    bmp_rt: RtKey,
}

impl SearchPanel {
    pub fn new() -> Self {
        SearchPanel { query: String::new(), all: false, ver: 0, rows: Vec::new(), sel: 0, files_pending: false, asked: Instant::now(),
            opened: Instant::now(), last: Instant::now(), sel_y: -1.0, sel_h: ROW, hover_prev: None, recent: Vec::new(), calc: None, bmps: HashMap::new(), bmp_rt: RtKey::default() }
    }

    /// The text changed: request the search and rebuild the list from what's known.
    fn changed(&mut self) {
        static GEN: AtomicU64 = AtomicU64::new(0);
        self.ver = GEN.fetch_add(1, Ordering::Relaxed) + 1;
        LATEST.store(self.ver, Ordering::Relaxed);
        self.asked = Instant::now();
        self.sel = 0;
        self.calc = calc(&self.query).or_else(|| search_extra::convert(&self.query));
        job(Job::Query(self.ver, self.query.clone()));
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let o = OUT.lock().unwrap();
        let q = self.query.trim().to_string();
        let mut list: Vec<(Item, Sec)> = Vec::new();
        let mut ext_busy = false;
        if let Some(c) = &self.calc {
            list.push((Item { cat: Cat::Calc, title: format!("= {c}"), sub: i18n::t("Intro para copiar el resultado").into(), target: c.clone(), icon: None, score: 0 }, Sec::Calc));
        }
        // Recents are kept: clearing the text shows them at once, without shrinking and growing
        if o.ver == self.ver && q.is_empty() { self.recent = o.recent.clone(); }
        if q.is_empty() {
            for it in &self.recent { list.push((it.clone(), Sec::Recent)); }
            for it in clip_items("").into_iter().take(3) { list.push((it, Sec::Clip)); }
        } else if let Some(eq) = q.strip_prefix(':') {
            // «:fuego» → emojis (only that)
            for (e, name) in search_extra::emoji_matches(&fold(eq), fold) {
                list.push((Item { cat: Cat::Emoji, title: format!("{e}   {name}"), sub: i18n::t("Intro para copiar").into(), target: e.to_string(), icon: None, score: 0 }, Sec::Emoji));
            }
        } else {
            // «gh glassbar»: results from the user's «gh» extension, first
            if let Some(e) = crate::search_ext::results(&q) {
                ext_busy = e.searching;
                for r in e.res {
                    let target = if r.open { format!("o:{}", r.arg) } else { format!("c:{}", r.arg) };
                    let sub = if r.sub.is_empty() { i18n::t(if r.open { "Intro para abrir" } else { "Intro para copiar" }).to_string() } else { r.sub };
                    list.push((Item { cat: Cat::Ext, title: r.title, sub, target, icon: None, score: 0 }, Sec::Ext));
                }
                if let Some(err) = e.error {
                    list.push((Item { cat: Cat::Ext, title: i18n::tf("No se pudo ejecutar: {}", &[&err]), sub: crate::search_ext::folder(), target: String::new(), icon: None, score: 0 }, Sec::Ext));
                }
            }
            // Timer («5 min») and color («#FF8800») go at the very top; «temporizador 10 pasta»: named timer
            if let Some((s, n)) = crate::timers::named(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Temporizador «{}» de {}", &[&n, &live::mmss(s)]), sub: i18n::t("Intro para empezar").into(), target: format!("timer2:{s}|{n}"), icon: None, score: 0 }, Sec::Best));
            }
            // «alarma 7:30 cada día Levantarse»; «alarmas» lists them (Enter removes one)
            if let Some(a) = crate::timers::parse_alarm(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Alarma: {}", &[&a.text()]), sub: i18n::t("Intro para ponerla").into(), target: format!("alarma:{}", a.line()), icon: None, score: 0 }, Sec::Best));
            }
            // «hora en tokio», «15:00 madrid en tokio» and «100 usd en eur»: Enter copies the result
            if let Some((title, sub)) = crate::time_zones::time_in(&q) {
                let copy = title.split(' ').next().unwrap_or_default().to_string();
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            if let Some((title, sub, copy)) = crate::time_zones::convert(&q) {
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            // «enfoque 45», «no molestar 1 h»: the island mutes its notices; «quitar enfoque» ends it
            {
                let ql = q.trim().to_lowercase();
                // «guardar diseño trabajo», «diseño trabajo» (or «diseños»), «borrar diseño trabajo»
                let pre = |ps: &[&str]| ps.iter().find_map(|p| ql.strip_prefix(p)).map(|r| r.trim().to_string());
                if let Some(n) = pre(&["guardar diseño ", "guardar diseno ", "save layout "]).filter(|n| !n.is_empty()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Guardar el diseño «{}»", &[&n]), sub: i18n::t("Dónde está ahora cada ventana abierta").into(), target: format!("disenoguardar:{n}"), icon: None, score: 0 }, Sec::Best));
                } else if let Some(n) = pre(&["borrar diseño ", "borrar diseno ", "delete layout "]).filter(|n| crate::layouts::names().contains(n)) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Borrar el diseño «{}»", &[&n]), sub: String::new(), target: format!("disenoborrar:{n}"), icon: None, score: 0 }, Sec::Best));
                } else if let Some(n) = pre(&["diseño", "diseno", "diseños", "disenos", "layout"]).filter(|_| ["diseño", "diseno", "layout"].iter().any(|p| ql.starts_with(p))) {
                    for d in crate::layouts::names().into_iter().filter(|d| d.to_lowercase().contains(n.trim_start_matches('s').trim())) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Diseño «{}»", &[&d]), sub: i18n::t("Recoloca las ventanas y abre las apps que falten").into(), target: format!("diseno:{d}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // Share capture: the screen with Glassbar and a discreet mark
                if ["captura", "compartir", "compartir captura", "captura de pantalla", "screenshot", "share", "share screenshot"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Captura para compartir").into(), sub: i18n::t("La pantalla con Glassbar, guardada en Imágenes y copiada").into(), target: "captura:compartir".into(), icon: None, score: 0 }, Sec::Best));
                }
                // Cleanup: old temp files and downloads older than 90 days
                if ["limpiar", "limpieza", "limpiar temporales", "temporales", "clean", "clean temp", "cleanup"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Limpiar archivos temporales").into(), sub: i18n::t("Borra los de más de un día; lo que esté en uso se queda").into(), target: "limpiar:temp".into(), icon: None, score: 0 }, Sec::Best));
                }
                if ["limpiar", "limpieza", "descargas viejas", "limpiar descargas", "clean", "cleanup", "old downloads"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Mover a la Papelera las descargas viejas").into(), sub: i18n::t("Lo de Descargas de hace más de 90 días; se puede recuperar").into(), target: "limpiar:descargas".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «guardar portapapeles» / «no guardar portapapeles»: history across sessions (encrypted)
                if ["guardar portapapeles", "recordar portapapeles", "keep clipboard"].contains(&ql.as_str()) && !search_extra::clip_keep() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Guardar el historial del portapapeles").into(), sub: i18n::t("Cifrado con tu cuenta de Windows; las contraseñas no entran").into(), target: "clipguardar:1".into(), icon: None, score: 0 }, Sec::Best));
                } else if ["no guardar portapapeles", "olvidar portapapeles", "forget clipboard"].contains(&ql.as_str()) && search_extra::clip_keep() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Dejar de guardar el historial del portapapeles").into(), sub: i18n::t("Lo fijado se sigue guardando").into(), target: "clipguardar:0".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «anclar https://…» or «dock https://…»: the site in the Dock (with the Dock on)
                if let Some(u) = ["anclar ", "dock ", "pin "].iter().find_map(|p| q.trim().strip_prefix(p)).map(str::trim).filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(' ')) {
                    if crate::dock::is_open() {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Anclar {} al Dock", &[&crate::trunc(u, 50)]), sub: i18n::t("Se crea su acceso en la carpeta de Glassbar").into(), target: format!("dockweb:{u}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «traducir»: the copied text; «traducir hola»: that. Only sent to MyMemory on Enter
                if let Some(rest) = ["traducir", "translate"].iter().find_map(|p| q.trim().strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    let text = if rest.trim().is_empty() { read_clipboard().unwrap_or_default() } else { rest.trim().to_string() };
                    let text: String = text.trim().chars().take(crate::translate::MAX).collect();
                    if !text.is_empty() {
                        let preview: String = text.replace(['\n', '\r'], " ").chars().take(60).collect();
                        let title = if rest.trim().is_empty() { i18n::t("Traducir el text copiado").to_string() } else { i18n::tf("Traducir «{}»", &[&preview]) };
                        let sub = if rest.trim().is_empty() { format!("«{preview}» · {}", i18n::t("se envía a MyMemory al pulsar Intro")) } else { i18n::t("Se envía a MyMemory al pulsar Intro; la traducción se copia").into() };
                        list.push((Item { cat: Cat::Cmd, title, sub, target: format!("traducir:{text}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «ir a correo»: open windows and browser tabs with that title
                if let Some(f) = crate::tabs::query(&q).filter(|f| !f.is_empty()) {
                    let fl = f.to_lowercase();
                    let tabs = crate::tabs::result(&f).unwrap_or_default();
                    for h in sys::app_windows() {
                        let t = search_extra::win_title(h);
                        if t.to_lowercase().contains(&fl) && !tabs.iter().any(|x| x.0 == h.0 as isize && x.1 == t) {
                            list.push((Item { cat: Cat::Cmd, title: t, sub: i18n::t("Ventana abierta").into(), target: format!("irv:{}", h.0 as isize), icon: None, score: 0 }, Sec::Win));
                        }
                    }
                    for (h, t) in tabs {
                        list.push((Item { cat: Cat::Cmd, title: t.clone(), sub: i18n::t("Pestaña del navegador").into(), target: format!("irp:{h}|{t}"), icon: None, score: 0 }, Sec::Win));
                    }
                }
                // «fragmento firma» / «snippet»: Enter types it into the previous app
                if let Some(f) = ["fragmentos", "fragmento", "snippets", "snippet"].iter().find_map(|p| ql.strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    let f = f.trim();
                    for (k, v) in crate::snippets::list().into_iter().filter(|(k, v)| f.is_empty() || k.to_lowercase().contains(f) || v.to_lowercase().contains(f)).take(6) {
                        list.push((Item { cat: Cat::Cmd, title: crate::trunc(&v.replace('\n', " ⏎ "), 60), sub: i18n::tf("{} · Intro lo escribe en la app de antes", &[&k]), target: format!("frag:{v}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «preguntar cómo…»: one row per installed assistant; opens its terminal with the question
                if let Some(p) = crate::ask_ai::query(&q) {
                    for (o, n) in crate::ask_ai::installed_assistants() {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Preguntar a {}", &[&n]), sub: crate::trunc(&p, 60), target: format!("ia:{o}|{p}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «definir fotosíntesis»: Wikipedia summary (fetched on Enter; Ctrl+Enter opens the article)
                if let Some(t) = ["definir ", "define ", "qué es ", "que es ", "what is "].iter().find_map(|p| ql.strip_prefix(p)).map(|t| t.trim().trim_end_matches('?').to_string()).filter(|t| !t.is_empty() && t.chars().count() <= 80) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Definir «{}»", &[&t]), sub: i18n::t("Wikipedia al pulsar Intro; se copia. Ctrl+Intro abre el artículo").into(), target: format!("definir:{t}"), icon: None, score: 0 }, Sec::Best));
                }
                // «ci owner/name»: follow its GitHub Actions; «ci»: the latest; «quitar ci»: stop following
                if let Some(r) = ql.strip_prefix("ci ").map(str::trim).filter(|r| crate::ci::valid(r)) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Seguir GitHub Actions de {}", &[&r]), sub: i18n::t("Solo repositorios públicos · la isla avisa al terminar cada ejecución").into(), target: format!("ci:{r}"), icon: None, score: 0 }, Sec::Best));
                } else if ql == "ci" {
                    if let (Some(repo), Some(run)) = (crate::ci::repo(), crate::ci::LAST.lock().unwrap().clone()) {
                        let status = if run.running() { i18n::t("en marcha") } else if run.succeeded() { i18n::t("correcto") } else { i18n::t("ha fallado") };
                        list.push((Item { cat: Cat::Link, title: format!("{} · {} · {status}", run.name, run.branch), sub: repo, target: run.url, icon: None, score: 0 }, Sec::Best));
                    }
                } else if ["quitar ci", "ci quitar"].contains(&ql.as_str()) && crate::ci::repo().is_some() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Dejar de seguir GitHub Actions").into(), sub: String::new(), target: "ci:".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «pomodoros», «estadísticas pomodoro»: the week; Enter copies the CSV of every day
                if ["pomodoros", "pomodoro semana", "estadísticas pomodoro", "estadisticas pomodoro", "pomodoro stats"].contains(&ql.as_str()) {
                    let (title, sub, csv) = crate::timers::pomo_summary();
                    list.push((Item { cat: Cat::Calc, title, sub: format!("{sub}  ·  {}", i18n::t("Intro copia el CSV")), target: csv, icon: None, score: 0 }, Sec::Best));
                }
                if ["quitar enfoque", "enfoque quitar", "terminar enfoque", "stop focus"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Terminar el enfoque").into(), sub: String::new(), target: "enfoque:0".into(), icon: None, score: 0 }, Sec::Best));
                } else if let Some(rest) = ["enfoque", "no molestar", "focus", "dnd"].iter().find_map(|p| ql.strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    if let Some(min) = crate::live::minutes_of(rest.trim()) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Enfoque durante {}", &[&crate::live::hm(min)]), sub: i18n::t("La isla no avisa (salvo temporizador, alarmas y batería baja)").into(), target: format!("enfoque:{min}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «reloj tokio»: second clock on the bar; «formato ddd d MMM HH:mm»: custom clock
            {
                let ql = q.trim().to_lowercase();
                if let Some(c) = ql.strip_prefix("reloj ").or(ql.strip_prefix("clock ")) {
                    if let Some((n, _, _)) = crate::time_zones::time_of(c) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Segundo reloj en la barra: {}", &[&i18n::t(n)]), sub: i18n::t("Intro para ponerlo").into(), target: format!("zona2:{}", c.trim()), icon: None, score: 0 }, Sec::Best));
                    }
                }
                if ["quitar reloj", "reloj quitar", "remove clock"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Quitar el segundo reloj").into(), sub: String::new(), target: "zona2:".into(), icon: None, score: 0 }, Sec::Best));
                }
                if let Some(p) = q.trim().strip_prefix("formato ").or(q.trim().strip_prefix("format ")) {
                    if ["normal", "quitar"].contains(&p.trim()) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::t("Volver al formato normal del reloj").into(), sub: String::new(), target: "patron:".into(), icon: None, score: 0 }, Sec::Best));
                    } else if p.contains(|c: char| "dMyHhms".contains(c)) {
                        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                        let preview = crate::baritems::with_pattern(p.trim(), t.wDayOfWeek as usize, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, i18n::en());
                        list.push((Item { cat: Cat::Cmd, title: preview, sub: i18n::t("Formato del reloj de la barra · Intro para usarlo").into(), target: format!("patron:{}", p.trim()), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «git» / «rama»: branch and changes of the previous window's repo (or the most recent ones)
            if ["git", "rama", "branch", "repo", "cambios"].contains(&q.trim().to_lowercase().as_str()) {
                let fg_title = { let fg = last_fg(); if fg.0.is_null() { String::new() } else { search_extra::win_title(fg) } };
                let title = fg_title.clone();
                let repo_list = slow(&SLOW_GIT, &fg_title, move || {
                    let repos = crate::deskdata::repos_locales();
                    let own_repo = crate::deskdata::repo_from_title(&title, &repos);
                    let list: Vec<crate::deskdata::Repo> = match own_repo { Some(r) => vec![r], None => repos.into_iter().take(5).collect() };
                    list.into_iter().map(|r| { let c = if crate::sys::demo() { Some(3) } else { crate::deskdata::changes(&r.path) }; (r, c) }).collect()
                }).unwrap_or_default();
                for (r, changes) in repo_list {
                    let status = match changes { Some(0) => i18n::t("Sin cambios").to_string(), Some(1) => i18n::t("1 archivo sin commitear").to_string(), Some(n) => i18n::tf("{} archivos sin commitear", &[&n]), None => String::new() };
                    let hint = if r.remote.is_some() { i18n::t("Intro abre la carpeta, Ctrl+Intro GitHub") } else { i18n::t("Intro abre la carpeta") };
                    let sub = if status.is_empty() { hint.to_string() } else { format!("{status} · {hint}") };
                    list.push((Item { cat: Cat::Cmd, title: format!("{} · {}", r.name, r.branch), sub, target: format!("repo:{}|{}", r.path, r.remote.unwrap_or_default()), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «ollama»: loaded models and video memory
            if q.trim().eq_ignore_ascii_case("ollama") && (crate::sys::demo() || crate::ask_ai::in_path("ollama")) {
                match slow(&SLOW_OLLAMA, "", crate::ask_ai::ollama_loaded) {
                    None => {}
                    Some(None) => list.push((Item { cat: Cat::Cmd, title: i18n::t("Ollama no está en marcha").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)),
                    Some(Some(v)) if v.is_empty() => list.push((Item { cat: Cat::Cmd, title: i18n::t("Ollama: ningún modelo cargado").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)),
                    Some(Some(v)) => for (n, vram, total) in v {
                        let sub = i18n::tf("{} en la GPU de {}", &[&crate::deskdata::fmt_bytes(vram), &crate::deskdata::fmt_bytes(total)]);
                        list.push((Item { cat: Cat::Cmd, title: n, sub, target: String::new(), icon: None, score: 0 }, Sec::Best));
                    },
                }
            }
            // «docker» / «wsl»: status, start and stop
            let ql0 = q.trim().to_lowercase();
            if ql0 == "docker" || ql0 == "wsl" || ql0 == "contenedores" || ql0 == "containers" {
                let k = ql0.clone();
                let (docker, wsl) = slow(&SLOW_CONT, &ql0, move || ((k != "wsl").then(crate::containers::docker).flatten(), (k != "docker").then(crate::containers::wsl).flatten())).unwrap_or_default();
                for (kind, v) in [("docker", docker), ("wsl", wsl)] {
                    for c in v.unwrap_or_default() {
                        let hint = match (kind, c.running) { (_, true) => i18n::t("Intro lo para"), ("docker", false) => i18n::t("Intro lo arranca"), _ => i18n::t("Intro lo abre en una terminal") };
                        let sub = format!("{} · {} · {hint}", if kind == "docker" { "Docker" } else { "WSL" }, c.status);
                        list.push((Item { cat: Cat::Cmd, title: c.name.clone(), sub, target: format!("cont:{kind}:{}|{}", c.name, c.running as u8), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «agentes»: running Claude Code sessions (folder and activity); Enter goes to its window
            if ["agentes", "sesiones", "agents", "sessions"].contains(&q.trim().to_lowercase().as_str()) {
                let v = crate::tokens::sessions();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Ningún agente trabajando ahora").into(), sub: i18n::t("Sesiones de Claude Code con actividad en los últimos 5 minutos").into(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for s in v {
                    let name = s.folder.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&s.folder).to_string();
                    let ago = if s.ago < 60 { i18n::tf("hace {} s", &[&s.ago]) } else { i18n::tf("hace {} min", &[&(s.ago / 60)]) };
                    let sub = match &s.tool { Some(h) => format!("Claude Code · {} · {ago}", i18n::tf("usó {}", &[h])), None => format!("Claude Code · {ago}") };
                    list.push((Item { cat: Cat::Cmd, title: name, sub, target: "agente:claude".into(), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «tokens»: what assistants spent today, with the week as bars
            if ["tokens", "uso ia", "consumo ia", "ai usage", "token usage"].contains(&q.trim().to_lowercase().as_str()) {
                if let Some(u) = crate::tokens::usage() {
                    let mut push_row = |name: &str, days: &[u64; 7], extra: String| {
                        let sub = format!("{} · {}{extra}", crate::tokens::chart(days), i18n::tf("{} esta semana", &[&crate::assistants::compact(days.iter().sum())]));
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("{}: {} tokens hoy", &[&name, &crate::assistants::compact(days[0])]), sub, target: String::new(), icon: None, score: 0 }, Sec::Best));
                    };
                    if u.claude.iter().any(|d| *d > 0) {
                        let c = if u.cache_today > 0 { format!(" · {}", i18n::tf("{} leídos de caché", &[&crate::assistants::compact(u.cache_today)])) } else { String::new() };
                        push_row("Claude Code", &u.claude, c);
                    }
                    if u.codex.iter().any(|d| *d > 0) { push_row("Codex", &u.codex, String::new()); }
                    for (p, n) in &u.projects {
                        list.push((Item { cat: Cat::Cmd, title: format!("{p} · {}", crate::assistants::compact(*n)), sub: i18n::t("Proyecto, hoy").into(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                    }
                    if u.claude.iter().chain(u.codex.iter()).all(|d| *d == 0) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::t("Sin uso de asistentes esta semana").into(), sub: i18n::t("Se lee de los registros de Claude Code y Codex en este equipo").into(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                    }
                } else {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Leyendo los registros…").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «puertos»: dev servers listening
            if crate::ports::query(&q) {
                let v = crate::ports::listening();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Nada escuchando").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for p in v {
                    list.push((Item { cat: Cat::Cmd, title: format!("localhost:{}", p.port), sub: i18n::tf("{} · Intro lo abre en el navegador, Ctrl+Intro cierra el proceso", &[&p.exe]), target: format!("puerto:{}|{}", p.port, p.pid), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «kill chrome», «procesos»: Enter force-closes every process of that executable
            if let Some(f) = crate::processes::query(&q) {
                for g in crate::processes::search(&f) {
                    let cpu = g.cpu.map(|c| format!(" · {} % CPU", if c < 10.0 { format!("{c:.1}") } else { format!("{c:.0}") })).unwrap_or_default();
                    let sub = i18n::tf("{} · {}{} · Intro fuerza el cierre, Ctrl+Intro lo pide", &[&i18n::tf(if g.n == 1 { "{} proceso" } else { "{} procesos" }, &[&g.n]), &crate::deskdata::fmt_bytes(g.ram), &cpu]);
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Cerrar {}", &[&g.exe]), sub, target: format!("kill:{}", g.exe), icon: None, score: 0 }, Sec::Best));
                }
            }
            let ql = q.trim().to_lowercase();
            if ["alarmas", "alarma", "alarms", "alarm"].contains(&ql.as_str()) {
                let v = crate::timers::alarms();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Sin alarmas").into(), sub: i18n::t("Escribe «alarma 7:30» para poner una").into(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for (i, a) in v.iter().enumerate() {
                    list.push((Item { cat: Cat::Cmd, title: a.text(), sub: i18n::t("Intro para quitarla").into(), target: format!("alarma-:{i}"), icon: None, score: 0 }, Sec::Best));
                }
            }
            if ql.chars().count() >= 5 && ["cronómetro", "cronometro", "stopwatch"].iter().any(|k| k.starts_with(ql.as_str())) {
                let (title, target) = if crate::timers::stopwatch().is_some() { ("Parar el cronómetro", "crono-") } else { ("Empezar el cronómetro", "crono") };
                list.push((Item { cat: Cat::Cmd, title: i18n::t(title).into(), sub: i18n::t("Un clic en la isla marca una vuelta").into(), target: target.into(), icon: None, score: 0 }, Sec::Best));
            }
            if let Some(s) = search_extra::timer_secs(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Temporizador de {}", &[&live::mmss(s)]), sub: i18n::t("Intro para empezar").into(), target: format!("timer:{s}"), icon: None, score: 0 }, Sec::Best));
            }
            // uuid, password, b64, ts, ip, lorem
            for (title, sub, copy) in search_extra::dev_tools(&q) {
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            if let Some(s) = search_extra::caffeine_secs(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Cafeína durante {}", &[&live::mmss(s)]), sub: i18n::t("El equipo no se dormirá hasta entonces").into(), target: format!("caf:{s}"), icon: None, score: 0 }, Sec::Best));
            }
            // «perfil música», «layout music»: widget profiles (Enter opens their preview)
            for (title, target) in crate::desk::arrange::profiles::search_items(&q) {
                list.push((Item { cat: Cat::Cmd, title, sub: i18n::t("Intro para ver la vista previa").into(), target, icon: None, score: 0 }, Sec::Best));
            }
            if let Some(c) = search_extra::color_of(&q) {
                let hex = format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2);
                list.push((Item { cat: Cat::Color, title: hex.clone(), sub: format!("rgb({}, {}, {})", c.0, c.1, c.2), target: hex, icon: Some(Arc::new(search_extra::swatch(c, ICON_PX))), score: 0 }, Sec::Best));
            }
            // The user's own keywords (palabras.txt), before the built-in ones
            if let Some((title, dest)) = search_extra::keyword(&q, url_encode) {
                let cat = if dest.starts_with("http") { Cat::Link } else { Cat::File };
                list.push((Item { cat, title, sub: i18n::t("Palabra propia").into(), target: dest, icon: None, score: 0 }, Sec::Best));
            }
            if let Some((title, sub, url)) = search_extra::quicklink(&q, url_encode) {
                list.push((Item { cat: Cat::Link, title, sub, target: url, icon: None, score: 0 }, Sec::Best));
            }
            let mut apps = o.apps.clone();
            let mut settings = o.settings.clone();
            let mut files = o.files.clone();
            // Best match: closest among apps and settings; if none is close enough, the first file
            let ta = apps.first().map(|x| x.score).unwrap_or(-1);
            let ts = settings.first().map(|x| x.score).unwrap_or(-1);
            let best = if ta >= 600 && ta >= ts { Some(apps.remove(0)) }
                else if ts >= 600 { Some(settings.remove(0)) }
                else if !files.is_empty() && ta < 500 && ts < 500 { Some(files.remove(0)) }
                else if ta >= ts && ta >= 0 { Some(apps.remove(0)) }
                else if ts >= 0 { Some(settings.remove(0)) }
                else { None };
            let has_best = list.iter().any(|x| x.1 == Sec::Best);
            if self.calc.is_none() && !has_best { if let Some(b) = best { list.push((b, Sec::Best)); } }
            else if let Some(b) = best { apps.insert(0, b); }
            let wins = win_items(&q);
            let win_first = wins.first().is_some_and(|w| w.score >= 900);
            if win_first { for it in wins.iter().take(3) { list.push((it.clone(), Sec::Win)); } }
            for it in apps.into_iter().take(4) { list.push((it, Sec::Apps)); }
            if !win_first { for it in wins.into_iter().take(2) { list.push((it, Sec::Win)); } }
            for it in cmd_items(&q).into_iter().take(3) { list.push((it, Sec::Cmd)); }
            for it in settings.into_iter().take(3) { list.push((it, Sec::Settings)); }
            for it in files.into_iter().take(5) { list.push((it, Sec::Files)); }
            if q.chars().count() >= 2 { for it in clip_items(&q).into_iter().take(3) { list.push((it, Sec::Clip)); } }
            for (n, u) in crate::bookmarks::search(&q, 3, fold) {
                let host = u.split("://").nth(1).unwrap_or(&u).split('/').next().unwrap_or("").trim_start_matches("www.").to_string();
                list.push((Item { cat: Cat::Link, title: if n.trim().is_empty() { host.clone() } else { n }, sub: host, target: u, icon: None, score: 0 }, Sec::Marks));
            }
            list.push((Item { cat: Cat::Web, title: i18n::tf("Buscar «{}» en la web", &[&trunc(&q, 40)]), sub: "Google".into(), target: q.clone(), icon: None, score: 0 }, Sec::Web));
        }
        self.files_pending = (!q.is_empty() && !(o.ver == self.ver && o.files_done)) || ext_busy;
        drop(o);
        // Rows already shown don't animate in again; new ones cascade
        let first_open = self.opened.elapsed().as_secs_f32() < 0.2;
        let now = Instant::now();
        let mut k = 0.0;
        let rows: Vec<Row> = list.into_iter().map(|(it, sec)| {
            if let Some(r) = self.rows.iter().find(|r| r.it.target == it.target && r.it.cat == it.cat && r.sec == sec) {
                return Row { it, sec, born: r.born, delay: r.delay };
            }
            let d = if first_open { 0.06 + k * 0.03 } else { k * 0.022 };
            k += 1.0;
            Row { it, sec, born: now, delay: d }
        }).collect();
        // If the selected row is still there, it stays selected
        let keep = self.rows.get(self.sel).map(|r| r.it.target.clone());
        self.rows = rows;
        if let Some(t) = keep { if let Some(i) = self.rows.iter().position(|r| r.it.target == t) { self.sel = i; } }
        if self.sel >= self.rows.len() { self.sel = 0; }
    }

    /// Position of each row: (section header if one starts, index, y, height).
    fn layout(&self) -> (Vec<(Option<f32>, usize, f32, f32)>, f32) {
        let mut y = PAD + INPUT_H + 6.0;
        let mut out = Vec::new();
        let mut prev: Option<Sec> = None;
        for (i, r) in self.rows.iter().enumerate() {
            let mut hy = None;
            if prev != Some(r.sec) {
                if prev.is_some() { y += 4.0; }
                hy = Some(y);
                y += HDR;
                prev = Some(r.sec);
            }
            let h = if matches!(r.sec, Sec::Best | Sec::Calc) { BEST } else { ROW };
            out.push((hy, i, y, h));
            y += h;
        }
        let total = if self.rows.is_empty() { PAD + INPUT_H + if self.query.trim().is_empty() { 34.0 } else { 0.0 } + PAD } else { y + 6.0 + PAD };
        (out, total)
    }

    /// Preview on the right (Ctrl+Y toggles it): follows the selected file.
    fn sync_preview(&self) {
        if !PREVIEW.load(Ordering::Relaxed) { return; }
        let file = self.rows.get(self.sel).filter(|r| r.it.cat == Cat::File).map(|r| r.it.target.clone());
        let Some(f) = file else { crate::quick_look::close(); return };
        if crate::quick_look::open_path().as_deref() == Some(f.as_str()) { return; }
        let Some(h) = popup::hwnd_of(popup::Kind::Search) else { return };
        let mut rc = RECT::default();
        unsafe { let _ = GetWindowRect(h, &mut rc); }
        let w = (rc.right - rc.left).min(720);
        let r = RECT { left: rc.right + 12, top: rc.top, right: rc.right + 12 + w, bottom: rc.top + w * 4 / 5 };
        crate::quick_look::show(&f, r, false);
    }

    /// Result actions menu: closes the search and opens where the row was.
    fn actions(&self, i: usize) -> Re {
        let Some(r) = self.rows.get(i) else { return Re::Stay };
        let it = r.it.clone();
        let mut rc = RECT::default();
        if let Some(h) = popup::hwnd_of(popup::Kind::Search) { unsafe { let _ = GetWindowRect(h, &mut rc); } }
        let pt = POINT { x: rc.left + 48, y: rc.top + (rc.bottom - rc.top) / 3 };
        Re::CloseRun(Box::new(move || {
            use crate::popmenu::Row;
            let it_ = |id: usize, s: &str| Row::Item { label: s.to_string(), keys: String::new(), enabled: true, checked: false, id };
            let mut rows = vec![it_(1, i18n::t("Abrir"))];
            match it.cat {
                Cat::File | Cat::Folder => {
                    rows.push(it_(2, i18n::t("Mostrar en la carpeta")));
                    if it.cat == Cat::File { rows.push(it_(3, i18n::t("Abrir con…"))); rows.push(it_(10, i18n::t("Vista rápida"))); }
                    rows.push(Row::Sep);
                    rows.push(it_(4, i18n::t("Copiar la ruta")));
                    rows.push(it_(5, i18n::t("Copiar el nombre")));
                    rows.push(it_(6, i18n::t("Llevar a la bandeja")));
                    rows.push(Row::Sep);
                    rows.push(it_(7, i18n::t("Propiedades")));
                }
                Cat::App => { rows.push(it_(8, i18n::t("Abrir como administrador"))); rows.push(it_(5, i18n::t("Copiar el nombre"))); }
                _ => rows.push(it_(9, i18n::t("Copiar"))),
            }
            let o = crate::popmenu::Opts::at_point(crate::bar_hwnd(), pt);
            let crate::popmenu::Pick::Id(k) = crate::popmenu::run(rows, o) else { return };
            remember(&it);
            let name = std::path::Path::new(&it.target).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| it.title.clone());
            match k {
                1 => match it.cat { Cat::App => sys::open(&format!("shell:AppsFolder\\{}", it.target)), Cat::File | Cat::Folder | Cat::Setting => sys::open(&it.target), _ => deskw::copy_text(&it.target) },
                2 => sys::open_args("explorer.exe", &format!("/select,\"{}\"", it.target)),
                3 => sys::verb(&it.target, "openas"),
                4 => deskw::copy_text(&it.target),
                5 => deskw::copy_text(if it.cat == Cat::App { &it.title } else { &name }),
                6 => { live::shelf_add(vec![it.target.clone()]); }
                7 => sys::verb(&it.target, "properties"),
                8 => sys::verb(&format!("shell:AppsFolder\\{}", it.target), "runas"),
                9 => deskw::copy_text(&it.target),
                10 => crate::quick_look::peek(&it.target),
                _ => {}
            }
        }))
    }

    fn launch(&self, i: usize, alt: bool) -> Re {
        let Some(r) = self.rows.get(i) else { return Re::Stay };
        let it = r.it.clone();
        if matches!(it.cat, Cat::App | Cat::File | Cat::Folder | Cat::Setting) { search_extra::learn(&fold(self.query.trim()), &it.target); }
        Re::CloseRun(Box::new(move || {
            remember(&it);
            match it.cat {
                Cat::App => sys::open(&format!("shell:AppsFolder\\{}", it.target)),
                Cat::File | Cat::Folder if alt => sys::open_args("explorer.exe", &format!("/select,\"{}\"", it.target)),
                Cat::File | Cat::Folder | Cat::Setting => sys::open(&it.target),
                Cat::Web => sys::open(&format!("https://www.google.com/search?q={}", url_encode(&it.target))),
                // Generated passwords: copied as private
                Cat::Calc if it.target.starts_with(search_extra::SECRET) => deskw::copy_secret(&it.target[search_extra::SECRET.len()..]),
                Cat::Clip if alt => search_extra::toggle_pin_clip(&it.target),
                Cat::Cmd if alt && it.target.starts_with("definir:") => sys::open(&crate::translate::wiki_url(&it.target[8..])),
                Cat::Cmd if alt && it.target.starts_with("kill:") => crate::processes::close_gently(&it.target[5..]),
                Cat::Cmd if alt && it.target.starts_with("repo:") => { if let Some(u) = it.target.rsplit('|').next().filter(|u| u.starts_with("https://")) { sys::open(u); } }
                Cat::Cmd if alt && it.target.starts_with("puerto:") => { if let Some(pid) = it.target.rsplit('|').next().and_then(|p| p.parse().ok()) { crate::ports::close(pid); } }
                Cat::Calc | Cat::Clip | Cat::Emoji | Cat::Color => deskw::copy_text(&it.target),
                Cat::Cmd => search_extra::run_cmd(&it.target),
                Cat::Link => sys::open(&it.target),
                Cat::Ext => crate::search_ext::use_result(&it.target),
                Cat::Win => search_extra::win_apply(&it.target, last_fg()),
            }
        }))
    }

    fn bitmap(&mut self, rt: &ID2D1RenderTarget, key: &str, px: &Arc<Vec<u8>>) -> Option<ID2D1Bitmap> {
        if self.bmp_rt.fresh(rt) { self.bmps.clear(); }
        if self.bmps.len() > 80 { self.bmps.clear(); }
        if let Some(b) = self.bmps.get(key) { return Some(b.clone()); }
        let b = deskw::bitmap(rt, px, ICON_PX)?;
        self.bmps.insert(key.to_string(), b.clone());
        Some(b)
    }
}

fn glyph_of(c: Cat) -> &'static str {
    match c { Cat::App => "\u{E737}", Cat::File => "\u{E8A5}", Cat::Folder => "\u{E8B7}", Cat::Setting => "\u{E713}", Cat::Web => "\u{E774}", Cat::Calc => "\u{E8EF}", Cat::Clip => "\u{E77F}", Cat::Link => "\u{E71B}", Cat::Win => "\u{E737}", Cat::Cmd => "\u{E756}", Cat::Emoji => "\u{E76E}", Cat::Color => "\u{E790}", Cat::Ext => "\u{E943}" }
}

impl Content for SearchPanel {
    fn size(&self) -> (f32, f32) { (W, self.layout().1) }

    fn shown(&mut self) {
        crate::settings::build_index();
        self.query.clear();
        // Opened from elsewhere with text already typed (Settings → «Elegir ciudad»…)
        if let Some(t) = PENDING_QUERY.lock().unwrap().take() { self.query = t; }
        self.all = false;
        self.opened = Instant::now();
        self.last = Instant::now();
        self.rows.clear();
        self.sel_y = -1.0;
        self.hover_prev = None;
        self.changed();
    }

    fn data(&mut self) { self.rebuild(); }

    fn animating(&self) -> bool {
        self.opened.elapsed().as_secs_f32() < 0.9
            || self.rows.iter().any(|r| r.born.elapsed().as_secs_f32() < r.delay + 0.3)
            || self.layout().0.get(self.sel).is_some_and(|s| (s.2 - self.sel_y).abs() > 0.3 || (s.3 - self.sel_h).abs() > 0.3)
            || (self.files_pending && self.asked.elapsed().as_secs_f32() < 4.0)
    }

    fn paint(&mut self, ui: &mut Ui) {
        self.sync_preview();
        let rt = ui.rt;
        let since = self.opened.elapsed().as_secs_f32();
        let dt = crate::card::step(self.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        self.last = Instant::now();
        // Hovering a row selects it (like the arrows)
        if ui.hover != self.hover_prev {
            if let Some(h) = ui.hover { if h >= ID_ROW0 && ((h - ID_ROW0) as usize) < self.rows.len() { self.sel = (h - ID_ROW0) as usize; } }
            self.hover_prev = ui.hover;
        }

        // ---- Search field
        let b0 = popup::rise(rt, popup::stagger(since, 0.0, 0.3));
        ui.glyph(&ui.f.icon_l, "\u{E721}", PAD + 6.0, PAD, 30.0, INPUT_H, &ui.dim);
        let tx = PAD + 44.0;
        if self.query.is_empty() {
            ui.text(&ui.f.q, i18n::t("Buscar apps, archivos, ajustes y web"), tx, PAD, INPUT_H, &ui.faint);
        } else {
            let tw = ui.p.width(&ui.f.q, &self.query);
            if self.all {
                unsafe { rt.FillRoundedRectangle(&rrect(rect(tx - 2.0, PAD + INPUT_H / 2.0 - 13.0, tx + tw + 2.0, PAD + INPUT_H / 2.0 + 13.0), 4.0), &ui.brush(crate::profiles::accent(0.55))); }
            }
            ui.text(&ui.f.q, &self.query, tx, PAD, INPUT_H, &ui.white);
        }
        // Caret: soft blink (pulses while searching, steady otherwise)
        let cx = tx + if self.query.is_empty() { 0.0 } else { ui.p.width(&ui.f.q, &self.query) + 1.0 };
        if !self.all {
            let blink = if self.animating() { 0.55 + 0.45 * (since * 5.0).cos().abs() } else { 1.0 };
            unsafe { rt.FillRectangle(&rect(cx, PAD + INPUT_H / 2.0 - 11.0, cx + 1.6, PAD + INPUT_H / 2.0 + 11.0), &ui.brush(crate::profiles::accent(blink))); }
        }
        // Searching the index: three pulsing dots
        if self.files_pending && self.asked.elapsed().as_secs_f32() > 0.15 {
            let t = self.asked.elapsed().as_secs_f32();
            for i in 0..3 {
                let a = 0.25 + 0.6 * (((t * 6.0 - i as f32 * 0.9).sin() + 1.0) / 2.0);
                let e = D2D1_ELLIPSE { point: Vector2 { X: W - PAD - 34.0 + i as f32 * 9.0, Y: PAD + INPUT_H / 2.0 }, radiusX: 2.2, radiusY: 2.2 };
                unsafe { rt.FillEllipse(&e, &ui.wa(a)); }
            }
        }
        popup::rise_end(rt, b0);

        let (slots, _) = self.layout();
        if self.rows.is_empty() {
            if self.query.trim().is_empty() {
                let b = popup::rise(rt, popup::stagger(since, 0.08, 0.3));
                ui.text(&ui.f.sub, i18n::t("Escribe para buscar · ↑↓ para elegir · Intro para abrir"), tx, PAD + INPUT_H, 30.0, &ui.faint);
                popup::rise_end(rt, b);
            }
            return;
        }
        ui.sep(PAD + INPUT_H + 1.0);

        // ---- Selected row highlight (slides)
        if let Some(&(_, _, sy, sh)) = slots.get(self.sel) {
            if self.sel_y < 0.0 { self.sel_y = sy; self.sel_h = sh; }
            let k = 1.0 - (-dt / 0.055).exp();
            self.sel_y += (sy - self.sel_y) * k;
            self.sel_h += (sh - self.sel_h) * k;
            if (sy - self.sel_y).abs() < 0.3 { self.sel_y = sy; }
            if (sh - self.sel_h).abs() < 0.3 { self.sel_h = sh; }
            let ka = popup::stagger(self.rows[self.sel].born.elapsed().as_secs_f32(), self.rows[self.sel].delay, 0.24);
            unsafe { rt.FillRoundedRectangle(&rrect(rect(PAD, self.sel_y, W - PAD, self.sel_y + self.sel_h), 9.0), &ui.wa(0.11 * ka)); }
        }

        // ---- Rows
        for (hy, i, y, h) in slots {
            let (born, delay) = (self.rows[i].born, self.rows[i].delay);
            let b = popup::rise(rt, popup::stagger(born.elapsed().as_secs_f32(), delay, 0.24));
            if let Some(hy) = hy {
                ui.text(&ui.f.small, self.rows[i].sec.label(), PAD + 10.0, hy, HDR, &ui.faint);
            }
            let it = self.rows[i].it.clone();
            let big = h >= BEST;
            let isz = if big { 38.0 } else { 22.0 };
            let ix = PAD + 10.0;
            let iy = y + (h - isz) / 2.0;
            let bmp = it.icon.as_ref().and_then(|px| self.bitmap(rt, &it.target, px));
            match bmp {
                Some(bm) => deskw::draw_art(rt, &bm, ICON_PX, ix, iy, isz, 0.0),
                None => {
                    let e = D2D1_ELLIPSE { point: Vector2 { X: ix + isz / 2.0, Y: iy + isz / 2.0 }, radiusX: isz / 2.0, radiusY: isz / 2.0 };
                    let fill = if it.cat == Cat::Calc { ui.on.clone() } else { ui.wa(0.10) };
                    unsafe { rt.FillEllipse(&e, &fill); }
                    ui.glyph(if big { &ui.f.icon_l } else { &ui.f.icon }, glyph_of(it.cat), ix, iy, isz, isz, &ui.white);
                }
            }
            let tx = ix + isz + 12.0;
            if big {
                let f = if it.cat == Cat::Calc { &ui.f.big } else { &ui.f.name };
                ui.text(f, &trunc(&it.title, 52), tx, y + 7.0, if it.cat == Cat::Calc { 30.0 } else { 22.0 }, &ui.white);
                if it.cat != Cat::Calc { ui.text(&ui.f.sub, &it.sub, tx, y + 30.0, 18.0, &ui.dim); }
                else { ui.text_r(&ui.f.sub, &it.sub, W - PAD - 14.0, y, h, &ui.dim); }
            } else {
                let title = trunc(&it.title, 56);
                ui.text(&ui.f.lbl, &title, tx, y, h, &ui.white);
                let tw = ui.p.width(&ui.f.lbl, &title);
                let room = (W - PAD - 14.0) - (tx + tw + 18.0);
                if room > 40.0 && !it.sub.is_empty() {
                    let max = (room / 6.0) as usize;
                    let sub = if matches!(it.cat, Cat::File | Cat::Folder) { ltrunc(&it.sub, max) } else { trunc(&it.sub, max) };
                    ui.text_r(&ui.f.sub, &sub, W - PAD - 14.0, y, h, &ui.dim);
                }
            }
            ui.hit(rect(PAD, y, W - PAD, y + h), ID_ROW0 + i as u32);
            popup::rise_end(rt, b);
        }
        let _ = dt;
    }

    fn click(&mut self, id: u32, right: bool) -> Re {
        if id >= ID_ROW0 { return self.launch((id - ID_ROW0) as usize, right); }
        Re::Stay
    }

    fn key(&mut self, vk: u16) -> Option<Re> {
        let n = self.rows.len();
        let ctrl = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
        match vk {
            v if v == VK_DOWN.0 || (v == VK_TAB.0 && unsafe { GetKeyState(VK_SHIFT.0 as i32) } >= 0) => { if n > 0 { self.sel = (self.sel + 1) % n; } Some(Re::Stay) }
            v if v == VK_UP.0 || v == VK_TAB.0 => { if n > 0 { self.sel = (self.sel + n - 1) % n; } Some(Re::Stay) }
            v if v == VK_RETURN.0 => Some(if n > 0 { self.launch(self.sel, ctrl) } else { Re::Stay }),
            // Ctrl+K: result actions (copy path, open with, to the shelf…)
            v if v == u16::from(b'K') && ctrl => Some(if n > 0 { self.actions(self.sel) } else { Re::Stay }),
            // Ctrl+Y: preview on the right
            v if v == u16::from(b'Y') && ctrl => { let on = !PREVIEW.fetch_xor(true, Ordering::Relaxed); if !on { crate::quick_look::close(); } else { self.sync_preview(); } Some(Re::Stay) }
            v if v == VK_ESCAPE.0 && !self.query.is_empty() => { self.query.clear(); self.all = false; self.changed(); Some(Re::Stay) }
            _ => None,
        }
    }

    fn chr(&mut self, c: char) -> bool {
        match c {
            '\u{8}' => { if self.all { self.query.clear(); } else { self.query.pop(); } }
            // Ctrl+Backspace: deletes the last word
            '\u{7f}' => {
                let t = self.query.trim_end().to_string();
                let cut = t.rfind(' ').map(|i| i + 1).unwrap_or(0);
                self.query.truncate(if self.all { 0 } else { cut });
            }
            '\u{1}' => { self.all = !self.query.is_empty(); return true; }
            '\u{16}' => {
                let Some(p) = read_clipboard() else { return false };
                let one: String = p.split_whitespace().collect::<Vec<_>>().join(" ");
                if self.all { self.query.clear(); }
                self.query.push_str(&one);
            }
            c if c.is_control() => return false,
            c => { if self.all { self.query.clear(); } self.query.push(c); }
        }
        if self.query.chars().count() > 120 { self.query = self.query.chars().take(120).collect(); }
        self.all = false;
        self.changed();
        true
    }
}

#[cfg(test)]
mod slow_cache {
    use std::time::Duration;
    #[test]
    fn refreshes_only_when_due() {
        let f = Duration::from_secs(5);
        assert!(super::slow_due(None, None, "docker", false, f), "nada en caché");
        assert!(!super::slow_due(Some("docker"), Some(Duration::from_secs(1)), "docker", false, f), "reciente");
        assert!(super::slow_due(Some("docker"), Some(Duration::from_secs(6)), "docker", false, f), "viejo");
        assert!(super::slow_due(Some("wsl"), Some(Duration::from_secs(1)), "docker", false, f), "otra clave");
        assert!(!super::slow_due(None, None, "docker", true, f), "ya hay una en marcha");
    }
}

#[cfg(test)]
mod file_filters {
    #[test]
    fn parses_file_filters() {
        let (w, e) = super::filters("informe tipo:.PDF semana \"plan de ventas\"");
        assert_eq!(w, vec!["informe"]);
        assert_eq!(e, vec!["CONTAINS(*, '\"plan de ventas\"')", "System.FileExtension = '.pdf'", "System.DateModified >= DATEADD(DAY, -7, GETGMTDATE())"]);
        // No stray quotes or semicolons
        let (w, e) = super::filters("a';DROP tipo:p'df");
        assert_eq!(w, vec!["aDROP"]);
        assert_eq!(e, vec!["System.FileExtension = '.pdf'"]);
    }
}

#[cfg(test)]
mod file_filters_live {
    /// Real (reads the index only): the index accepts the filters; counts results without showing them.
    #[test]
    #[ignore]
    fn index_accepts_filters() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        let c = super::connect().expect("connection");
        for q in ["tipo:pdf", "semana", "tipo:md mes", "\"factura\""] { eprintln!("{q}: {}", super::index_files(&c, q).len()); }
    }
}
