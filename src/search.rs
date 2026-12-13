//! Buscador propio: apps del menú Inicio (las mismas que lista Windows, también las de la Store),
//! archivos del índice de Windows Search, páginas de Configuración, calculadora y búsqueda web.
//! Se maneja entero con el teclado: escribir, ↑/↓, Intro (Ctrl+Intro abre la carpeta del archivo).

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

/// Lo que va encontrando el hilo de búsqueda para la consulta `ver`.
#[derive(Default)]
struct Out { ver: u64, apps: Vec<Item>, settings: Vec<Item>, files: Vec<Item>, recent: Vec<Item>, files_done: bool }
static OUT: Mutex<Out> = Mutex::new(Out { ver: 0, apps: Vec::new(), settings: Vec::new(), files: Vec::new(), recent: Vec::new(), files_done: true });
/// Vista previa a la derecha del buscador (Ctrl+Y); dura lo que dure Glassbar abierto.
static PREVIEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Última consulta pedida: el hilo abandona las que ya no interesan.
static LATEST: AtomicU64 = AtomicU64::new(0);

enum Job { Query(u64, String) }
static JOBS: OnceLock<SSender<Job>> = OnceLock::new();
fn job(j: Job) {
    let tx = JOBS.get_or_init(|| { let (tx, rx) = s_channel(); std::thread::spawn(move || worker(rx)); tx });
    let _ = tx.send(j);
}

/// Lo que sale ya escrito la próxima vez que se abra.
static PREVIO: Mutex<Option<String>> = Mutex::new(None);

/// Abre el buscador con un texto ya escrito.
pub fn abrir_con(texto: &str) {
    *PREVIO.lock().unwrap() = Some(texto.to_string());
    if popup::open_kind() != Some(popup::Kind::Search) { toggle(); }
}

/// Abre o cierra el buscador, centrado bajo la barra.
pub fn toggle() {
    let s = scale_of(bar_hwnd());
    let pm = crate::pantallas::barra();
    let wpx = (W * s) as i32;
    popup::toggle(popup::Kind::Search, pm.rc.left + pm.ancho() / 2 + wpx / 2);
}

// ---------------------------------------------------------------- texto
/// Minúsculas y sin tildes, para comparar como lo haría una persona.
pub(crate) fn fold(s: &str) -> String {
    s.chars().flat_map(|c| c.to_lowercase()).map(|c| match c {
        'á' | 'à' | 'ä' | 'â' => 'a', 'é' | 'è' | 'ë' | 'ê' => 'e', 'í' | 'ì' | 'ï' | 'î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' => 'o', 'ú' | 'ù' | 'ü' | 'û' => 'u', 'ñ' => 'n', 'ç' => 'c', c => c,
    }).collect()
}

/// Cuánto se parece `name` a lo escrito (ambos ya pasados por `fold`). None = nada que ver.
pub(crate) fn score(q: &str, name: &str) -> Option<i32> {
    if q.is_empty() { return None; }
    if name == q { return Some(1000); }
    if name.starts_with(q) { return Some(900 - (name.len() as i32 - q.len() as i32).min(100)); }
    // Sin guiones ni espacios: "wifi" → "Wi-Fi", "onedrive" → "One Drive"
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
    // Letras en orden aunque falten otras ("vscode" → "Visual Studio Code")
    if q.chars().count() >= 3 {
        let mut it = name.chars();
        if q.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|n| n == c)) { return Some(200); }
    }
    None
}

/// Recorta por la izquierda (rutas: lo importante está al final).
fn ltrunc(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { "…".to_string() + &s.chars().skip(n - max + 1).collect::<String>() }
}

// ---------------------------------------------------------------- calculadora
fn calc(q: &str) -> Option<String> {
    let s: String = q.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace(',', ".").replace(['x', 'X', '×'], "*").replace('÷', "/");
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit() || "+-*/^().%".contains(c)) { return None; }
    // Hace falta una operación de verdad entre números ("12" o "-3" solos no cuentan)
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

// ---------------------------------------------------------------- configuración
/// (nombre, uri, palabras clave en español, palabras clave en inglés). El nombre se traduce al mostrarlo.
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
        // Vale tanto el nombre en español como el traducido
        let name = i18n::t(n);
        let s = score(q, &fold(n)).max(score(q, &fold(name))).or_else(|| {
            // Palabras clave (en los dos idiomas): valen menos que el nombre
            let words: Vec<&str> = kw.split(' ').chain(kw_en.split(' ')).collect();
            q.split_whitespace().all(|x| words.iter().any(|w| w.starts_with(x))).then_some(420)
        })?;
        // Las coincidencias sueltas de letras en ajustes solo meten ruido
        if s < 400 { return None; }
        Some(Item { cat: Cat::Setting, title: name.to_string(), sub: i18n::t("Configuración").into(), target: uri.to_string(), icon: None, score: s - 30 })
    }).collect();
    // Las de Glassbar (por su título, en el idioma de la interfaz)
    if q.chars().count() >= 3 {
        for (t, sec, i) in crate::settings::INDICE.lock().unwrap().1.iter() {
            let Some(s) = score(q, &fold(t)).filter(|s| *s >= 400) else { continue };
            v.push(Item { cat: Cat::Cmd, title: t.clone(), sub: format!("Glassbar · {sec}"), target: format!("ajuste:{i}"), icon: None, score: s - 40 });
        }
    }
    v.sort_by(|a, b| b.score.cmp(&a.score));
    v.truncate(3);
    v
}

// ---------------------------------------------------------------- recientes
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

// ---------------------------------------------------------------- hilo de búsqueda
/// Una app de Inicio: nombre, nombre ya pasado por `fold`, su nombre en `shell:AppsFolder` y el elemento
/// del shell (de él sale su icono). También la usa el Launchpad.
pub(crate) struct App { pub name: String, pub key: String, pub parsing: String, pub item: IShellItem }

/// Las apps de "Todas las aplicaciones" de Inicio (escritorio y Store), como las enumera el Explorador.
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
            // Desinstaladores, ayudas y léeme no son apps que nadie quiera abrir desde aquí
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

/// Icono del shell a 64 px (el mismo que enseña Inicio / el Explorador).
fn shell_icon(wic: &IWICImagingFactory, item: &IShellItem) -> Option<Vec<u8>> { shell_icon_px(wic, item, ICON_PX) }

/// Icono del shell a `px` píxeles de lado (BGRA premultiplicado, cuadrado).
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

/// Icono de un archivo o de un nombre del shell a `px` píxeles.
pub(crate) fn path_icon_px(wic: &IWICImagingFactory, path: &str, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        shell_icon_px(wic, &item, px)
    }
}

// ---- índice de Windows Search (OLE DB a través de ADO, por IDispatch)
unsafe fn disp(d: &IDispatch, name: &str, flags: DISPATCH_FLAGS, args: &[VARIANT]) -> Option<VARIANT> {
    unsafe {
        let n = HSTRING::from(name);
        let names = [PCWSTR(n.as_ptr())];
        let mut id = 0i32;
        d.GetIDsOfNames(&GUID::zeroed(), names.as_ptr(), 1, 0x0400, &mut id).ok()?;
        // DISPPARAMS lleva los argumentos al revés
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

/// Archivos y carpetas del perfil cuyo nombre empieza por las palabras escritas: (ruta, nombre).
/// Filtros de archivos en la consulta: «tipo:pdf», «hoy», «ayer», «semana», «mes» y «"texto"» (dentro
/// del archivo). → (palabras del nombre, condiciones extra). Todo saneado: solo letras, cifras y . _ -
pub(crate) fn filtros(q: &str) -> (Vec<String>, Vec<String>) {
    let limpio = |w: &str| w.chars().filter(|c| c.is_alphanumeric() || "._-".contains(*c)).collect::<String>();
    let (mut words, mut extra) = (Vec::new(), Vec::new());
    // Lo que va entre comillas se busca dentro de los archivos
    let mut rest = String::new();
    for (i, trozo) in q.split('"').enumerate() {
        if i % 2 == 1 {
            let t: Vec<String> = trozo.split_whitespace().map(limpio).filter(|w| !w.is_empty()).take(4).collect();
            if !t.is_empty() { extra.push(format!("CONTAINS(*, '\"{}\"')", t.join(" "))); }
        } else { rest += trozo; rest.push(' '); }
    }
    for w in rest.split_whitespace() {
        let l = w.to_lowercase();
        if let Some(e) = ["tipo:", "type:", "ext:"].iter().find_map(|p| l.strip_prefix(p)) {
            let e = limpio(e.trim_start_matches('.'));
            if !e.is_empty() { extra.push(format!("System.FileExtension = '.{e}'")); }
            continue;
        }
        let dias = match l.as_str() { "hoy" | "today" => Some(1), "ayer" | "yesterday" => Some(2), "semana" | "week" => Some(7), "mes" | "month" => Some(31), _ => None };
        if let Some(d) = dias { extra.push(format!("System.DateModified >= DATEADD(DAY, -{d}, GETGMTDATE())")); continue; }
        let w = limpio(w);
        if !w.is_empty() && words.len() < 4 { words.push(w); }
    }
    (words, extra)
}

fn index_files(conn: &IDispatch, q: &str) -> Vec<(String, String)> {
    // Solo letras, números y . _ - : nada que pueda romper la consulta
    let (words, extra) = filtros(q);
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
    // Lo que una persona busca suele estar cerca de la superficie (Escritorio, Documentos…), no en lo hondo
    out.sort_by_key(|(p, _)| p.matches('\\').count());
    out
}

/// Carpetas de herramientas, cachés y compilaciones: llenan el índice pero nadie las busca.
fn junk(p: &str) -> bool {
    let l = p.to_lowercase();
    if l.split('\\').skip(3).any(|seg| seg.starts_with('.') || seg.starts_with('$')) { return true; }
    ["\\appdata\\", "\\node_modules\\", "\\build\\", "\\target\\", "\\dist\\", "\\out\\", "\\bin\\", "\\obj\\", "\\vendor\\",
     "\\site-packages\\", "\\__pycache__\\", "\\library\\", "\\temp\\", "\\cache\\", "\\worktrees\\", "\\intermediates\\", "\\packages\\"]
        .iter().any(|x| l.contains(x))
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
        // Solo cuenta la última consulta
        while let Ok(n) = rx.try_recv() { j = n; }
        let Job::Query(ver, q) = j;
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        // Apps nuevas instaladas: se vuelve a leer la lista de vez en cuando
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
                // Ajustes: el nombre en el idioma actual, aunque se guardara en el otro
                let title = match c { Cat::Setting => SETTINGS.iter().find(|s| s.1 == t).map(|s| i18n::t(s.0).to_string()).unwrap_or_else(|| n.clone()), _ => n.clone() };
                Some(Item { cat: *c, title, sub, target: t.clone(), icon, score: 0 })
            }).collect();
            let mut o = OUT.lock().unwrap();
            *o = Out { ver, recent: items, files_done: true, ..Default::default() };
            drop(o);
            popup::notify(popup::Kind::Search);
            continue;
        }
        // 1) Apps y configuración: al momento
        let mut found: Vec<(i32, usize)> = apps.iter().enumerate().filter_map(|(i, a)| {
            let s = score(&fq, &a.key)?;
            let boost = if recent.iter().any(|(_, _, t)| *t == a.parsing) { 120 } else { 0 } + search_extra::empuje(&fq, &a.parsing);
            Some((s + boost, i))
        }).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(apps[a.1].name.len().cmp(&apps[b.1].name.len())));
        // Las coincidencias difusas solo si no hay nada mejor
        if found.first().is_some_and(|f| f.0 >= 500) { found.retain(|f| f.0 >= 500); }
        found.truncate(5);
        let app_items: Vec<Item> = found.iter().map(|(s, i)| {
            let a = &apps[*i];
            let icon = icon_of(&mut icons, &a.parsing, &|| shell_icon(&wic, &a.item));
            Item { cat: Cat::App, title: a.name.clone(), sub: i18n::t("Aplicación").into(), target: a.parsing.clone(), icon, score: *s }
        }).collect();
        let settings = settings_for(&fq);
        // Una cuenta ("12*3") no es un nombre de archivo
        let want_files = fq.chars().count() >= 2 && calc(&q).is_none();
        {
            let mut o = OUT.lock().unwrap();
            let keep = if o.ver == ver { std::mem::take(&mut o.files) } else { Vec::new() };
            *o = Out { ver, apps: app_items, settings, files: keep, recent: Vec::new(), files_done: !want_files };
        }
        popup::notify(popup::Kind::Search);
        if !want_files { continue; }
        // 2) Archivos del índice: tardan algo más; si ya se escribió otra cosa, no se busca
        std::thread::sleep(Duration::from_millis(60));
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        if conn.is_none() { conn = connect(); }
        let files = if sys::demo() {
            // Archivos inventados (los de verdad son del usuario)
            let home = std::env::var("USERPROFILE").unwrap_or_default();
            ["Presupuesto 2026.xlsx", "Notas de la reunión.docx", "Fotos del viaje"].iter()
                .filter(|n| fold(n).split_whitespace().any(|w| w.starts_with(&fold(q.trim())))).map(|n| (format!("{home}\\Documents\\{n}"), n.to_string())).collect()
        } else if let Some(v) = filtros(q.trim()).1.is_empty().then(|| crate::everything::buscar(q.trim(), 8)).flatten() {
            // Everything abierto: todo el disco y al instante
            v
        } else { match &conn { Some(c) => index_files(c, q.trim()), None => Vec::new() } };
        if files.is_empty() && conn.is_some() && LATEST.load(Ordering::Relaxed) == ver {
            // La conexión pudo caerse (servicio reiniciado): se rehace la próxima vez
            conn = None;
        }
        if LATEST.load(Ordering::Relaxed) != ver { continue; }
        // Lo que más se eligió con este texto, primero (orden estable para el resto)
        let mut files = files;
        files.sort_by_key(|(p, _)| -search_extra::empuje(&fq, p));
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

/// MACBAR_SEARCHTEST="consulta": escribe lo que encontraría el buscador en %TEMP%\glassbar_search.txt.
pub fn selftest(q: &str) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    if q == "__teclas" {
        // Teclear "winrar" y borrarlo letra a letra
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
    if let Some(cons) = q.strip_prefix("__filas:") {
        // Escribir una consulta entera y apuntar las filas que salen (título | subtítulo)
        let mut p = SearchPanel::new();
        p.shown();
        for c in cons.chars() { p.chr(c); }
        std::thread::sleep(Duration::from_millis(400));
        p.data();
        let s: String = format!("indice {}\n", crate::settings::INDICE.lock().unwrap().1.len()) + &p.rows.iter().map(|r| format!("{} | {} | {}\n", r.it.title, r.it.sub, r.it.target)).collect::<String>();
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

/// Comandos del sistema: «bloquear», «papelera», «modo oscuro»…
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

/// Colocar la ventana de delante: «izquierda», «maximizar», «esquina arriba derecha»…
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

/// Textos copiados que contienen `q` (todos si está vacía), como filas.
fn clip_items(q: &str) -> Vec<Item> {
    let fq = fold(q.trim());
    let one = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    // Primero los fijados (Ctrl+Intro fija o suelta)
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
    /// Ctrl+A: lo siguiente que se escriba sustituye a todo
    all: bool,
    ver: u64,
    rows: Vec<Row>,
    sel: usize,
    files_pending: bool,
    asked: Instant,
    opened: Instant,
    last: Instant,
    /// Resaltado de la fila elegida: se desliza hasta ella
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

    /// Lo escrito cambió: se pide la búsqueda y se rehace la lista con lo que ya se sabe.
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
        // Los recientes se guardan: al borrarlo todo aparecen ya, sin encoger y volver a crecer
        if o.ver == self.ver && q.is_empty() { self.recent = o.recent.clone(); }
        if q.is_empty() {
            for it in &self.recent { list.push((it.clone(), Sec::Recent)); }
            for it in clip_items("").into_iter().take(3) { list.push((it, Sec::Clip)); }
        } else if let Some(eq) = q.strip_prefix(':') {
            // «:fuego» → emojis (solo eso: el resto no interesa)
            for (e, name) in search_extra::emoji_matches(&fold(eq), fold) {
                list.push((Item { cat: Cat::Emoji, title: format!("{e}   {name}"), sub: i18n::t("Intro para copiar").into(), target: e.to_string(), icon: None, score: 0 }, Sec::Emoji));
            }
        } else {
            // «gh glassbar»: lo que devuelve la extensión «gh» del usuario, lo primero
            if let Some(e) = crate::buscador_ext::resultados(&q) {
                ext_busy = e.buscando;
                for r in e.res {
                    let target = if r.abrir { format!("o:{}", r.arg) } else { format!("c:{}", r.arg) };
                    let sub = if r.sub.is_empty() { i18n::t(if r.abrir { "Intro para abrir" } else { "Intro para copiar" }).to_string() } else { r.sub };
                    list.push((Item { cat: Cat::Ext, title: r.title, sub, target, icon: None, score: 0 }, Sec::Ext));
                }
                if let Some(err) = e.error {
                    list.push((Item { cat: Cat::Ext, title: i18n::tf("No se pudo ejecutar: {}", &[&err]), sub: crate::buscador_ext::carpeta(), target: String::new(), icon: None, score: 0 }, Sec::Ext));
                }
            }
            // Temporizador («5 min») y color («#FF8800»): van arriba del todo
            // «temporizador 10 pasta»: con nombre
            if let Some((s, n)) = crate::relojes::con_nombre(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Temporizador «{}» de {}", &[&n, &live::mmss(s)]), sub: i18n::t("Intro para empezar").into(), target: format!("timer2:{s}|{n}"), icon: None, score: 0 }, Sec::Best));
            }
            // «alarma 7:30 cada día Levantarse»; «alarmas» las enseña (Intro quita una)
            if let Some(a) = crate::relojes::alarma_de(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Alarma: {}", &[&a.texto()]), sub: i18n::t("Intro para ponerla").into(), target: format!("alarma:{}", a.linea()), icon: None, score: 0 }, Sec::Best));
            }
            // «hora en tokio», «15:00 madrid en tokio» y «100 usd en eur»: Intro copia el resultado
            if let Some((title, sub)) = crate::husos::hora_en(&q) {
                let copy = title.split(' ').next().unwrap_or_default().to_string();
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            if let Some((title, sub, copy)) = crate::husos::convertir(&q) {
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            // «enfoque 45», «no molestar 1 h»: la isla calla sus avisos ese rato; «quitar enfoque» lo termina
            {
                let ql = q.trim().to_lowercase();
                // «guardar diseño trabajo», «diseño trabajo» (o «diseños»), «borrar diseño trabajo»
                let pre = |ps: &[&str]| ps.iter().find_map(|p| ql.strip_prefix(p)).map(|r| r.trim().to_string());
                if let Some(n) = pre(&["guardar diseño ", "guardar diseno ", "save layout "]).filter(|n| !n.is_empty()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Guardar el diseño «{}»", &[&n]), sub: i18n::t("Dónde está ahora cada ventana abierta").into(), target: format!("disenoguardar:{n}"), icon: None, score: 0 }, Sec::Best));
                } else if let Some(n) = pre(&["borrar diseño ", "borrar diseno ", "delete layout "]).filter(|n| crate::disenos::nombres().contains(n)) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Borrar el diseño «{}»", &[&n]), sub: String::new(), target: format!("disenoborrar:{n}"), icon: None, score: 0 }, Sec::Best));
                } else if let Some(n) = pre(&["diseño", "diseno", "diseños", "disenos", "layout"]).filter(|_| ["diseño", "diseno", "layout"].iter().any(|p| ql.starts_with(p))) {
                    for d in crate::disenos::nombres().into_iter().filter(|d| d.to_lowercase().contains(n.trim_start_matches('s').trim())) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Diseño «{}»", &[&d]), sub: i18n::t("Recoloca las ventanas y abre las apps que falten").into(), target: format!("diseno:{d}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // Captura para compartir: la pantalla con Glassbar y una marca discreta
                if ["captura", "compartir", "compartir captura", "captura de pantalla", "screenshot", "share", "share screenshot"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Captura para compartir").into(), sub: i18n::t("La pantalla con Glassbar, guardada en Imágenes y copiada").into(), target: "captura:compartir".into(), icon: None, score: 0 }, Sec::Best));
                }
                // Limpieza: temporales viejos y descargas de hace más de 90 días
                if ["limpiar", "limpieza", "limpiar temporales", "temporales", "clean", "clean temp", "cleanup"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Limpiar archivos temporales").into(), sub: i18n::t("Borra los de más de un día; lo que esté en uso se queda").into(), target: "limpiar:temp".into(), icon: None, score: 0 }, Sec::Best));
                }
                if ["limpiar", "limpieza", "descargas viejas", "limpiar descargas", "clean", "cleanup", "old downloads"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Mover a la Papelera las descargas viejas").into(), sub: i18n::t("Lo de Descargas de hace más de 90 días; se puede recuperar").into(), target: "limpiar:descargas".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «guardar portapapeles» / «no guardar portapapeles»: el historial entre sesiones (cifrado)
                if ["guardar portapapeles", "recordar portapapeles", "keep clipboard"].contains(&ql.as_str()) && !search_extra::clip_keep() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Guardar el historial del portapapeles").into(), sub: i18n::t("Cifrado con tu cuenta de Windows; las contraseñas no entran").into(), target: "clipguardar:1".into(), icon: None, score: 0 }, Sec::Best));
                } else if ["no guardar portapapeles", "olvidar portapapeles", "forget clipboard"].contains(&ql.as_str()) && search_extra::clip_keep() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Dejar de guardar el historial del portapapeles").into(), sub: i18n::t("Lo fijado se sigue guardando").into(), target: "clipguardar:0".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «anclar https://…» o «dock https://…»: la web en el Dock (con el Dock encendido)
                if let Some(u) = ["anclar ", "dock ", "pin "].iter().find_map(|p| q.trim().strip_prefix(p)).map(str::trim).filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && !u.contains(' ')) {
                    if crate::dock::is_open() {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Anclar {} al Dock", &[&crate::trunc(u, 50)]), sub: i18n::t("Se crea su acceso en la carpeta de Glassbar").into(), target: format!("dockweb:{u}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «traducir»: el texto copiado; «traducir hola»: ese. Solo se envía a MyMemory al pulsar Intro
                if let Some(resto) = ["traducir", "translate"].iter().find_map(|p| q.trim().strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    let texto = if resto.trim().is_empty() { read_clipboard().unwrap_or_default() } else { resto.trim().to_string() };
                    let texto: String = texto.trim().chars().take(crate::traducir::MAX).collect();
                    if !texto.is_empty() {
                        let vista: String = texto.replace(['\n', '\r'], " ").chars().take(60).collect();
                        let title = if resto.trim().is_empty() { i18n::t("Traducir el texto copiado").to_string() } else { i18n::tf("Traducir «{}»", &[&vista]) };
                        let sub = if resto.trim().is_empty() { format!("«{vista}» · {}", i18n::t("se envía a MyMemory al pulsar Intro")) } else { i18n::t("Se envía a MyMemory al pulsar Intro; la traducción se copia").into() };
                        list.push((Item { cat: Cat::Cmd, title, sub, target: format!("traducir:{texto}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «ir a correo»: ventanas abiertas y pestañas de los navegadores con ese título
                if let Some(f) = crate::pestanas::consulta(&q).filter(|f| !f.is_empty()) {
                    let fl = f.to_lowercase();
                    let tabs = crate::pestanas::resultado(&f).unwrap_or_default();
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
                // «fragmento firma» / «snippet»: Intro lo escribe en la app que estaba delante
                if let Some(f) = ["fragmentos", "fragmento", "snippets", "snippet"].iter().find_map(|p| ql.strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    let f = f.trim();
                    for (k, v) in crate::fragmentos::lista().into_iter().filter(|(k, v)| f.is_empty() || k.to_lowercase().contains(f) || v.to_lowercase().contains(f)).take(6) {
                        list.push((Item { cat: Cat::Cmd, title: crate::trunc(&v.replace('\n', " ⏎ "), 60), sub: i18n::tf("{} · Intro lo escribe en la app de antes", &[&k]), target: format!("frag:{v}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «preguntar cómo…»: una fila por asistente instalado; abre su terminal con la pregunta
                if let Some(p) = crate::preguntar::consulta(&q) {
                    for (o, n) in crate::preguntar::instalados() {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Preguntar a {}", &[&n]), sub: crate::trunc(&p, 60), target: format!("ia:{o}|{p}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
                // «definir fotosíntesis»: el resumen de Wikipedia (se pide al pulsar Intro; Ctrl+Intro abre el artículo)
                if let Some(t) = ["definir ", "define ", "qué es ", "que es ", "what is "].iter().find_map(|p| ql.strip_prefix(p)).map(|t| t.trim().trim_end_matches('?').to_string()).filter(|t| !t.is_empty() && t.chars().count() <= 80) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Definir «{}»", &[&t]), sub: i18n::t("Wikipedia al pulsar Intro; se copia. Ctrl+Intro abre el artículo").into(), target: format!("definir:{t}"), icon: None, score: 0 }, Sec::Best));
                }
                // «ci dueño/nombre»: seguir sus GitHub Actions; «ci»: la última; «quitar ci»: dejar de seguirlo
                if let Some(r) = ql.strip_prefix("ci ").map(str::trim).filter(|r| crate::ci::valido(r)) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Seguir GitHub Actions de {}", &[&r]), sub: i18n::t("Solo repositorios públicos · la isla avisa al terminar cada ejecución").into(), target: format!("ci:{r}"), icon: None, score: 0 }, Sec::Best));
                } else if ql == "ci" {
                    if let (Some(repo), Some(run)) = (crate::ci::repo(), crate::ci::ULTIMA.lock().unwrap().clone()) {
                        let estado = if run.en_marcha() { i18n::t("en marcha") } else if run.bien() { i18n::t("correcto") } else { i18n::t("ha fallado") };
                        list.push((Item { cat: Cat::Link, title: format!("{} · {} · {estado}", run.name, run.branch), sub: repo, target: run.url, icon: None, score: 0 }, Sec::Best));
                    }
                } else if ["quitar ci", "ci quitar"].contains(&ql.as_str()) && crate::ci::repo().is_some() {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Dejar de seguir GitHub Actions").into(), sub: String::new(), target: "ci:".into(), icon: None, score: 0 }, Sec::Best));
                }
                // «pomodoros», «estadísticas pomodoro»: la semana; Intro copia el CSV de todos los días
                if ["pomodoros", "pomodoro semana", "estadísticas pomodoro", "estadisticas pomodoro", "pomodoro stats"].contains(&ql.as_str()) {
                    let (title, sub, csv) = crate::relojes::pomo_resumen();
                    list.push((Item { cat: Cat::Calc, title, sub: format!("{sub}  ·  {}", i18n::t("Intro copia el CSV")), target: csv, icon: None, score: 0 }, Sec::Best));
                }
                if ["quitar enfoque", "enfoque quitar", "terminar enfoque", "stop focus"].contains(&ql.as_str()) {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Terminar el enfoque").into(), sub: String::new(), target: "enfoque:0".into(), icon: None, score: 0 }, Sec::Best));
                } else if let Some(resto) = ["enfoque", "no molestar", "focus", "dnd"].iter().find_map(|p| ql.strip_prefix(p)).filter(|r| r.is_empty() || r.starts_with(' ')) {
                    if let Some(min) = crate::live::minutos_de(resto.trim()) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("Enfoque durante {}", &[&crate::live::hm(min)]), sub: i18n::t("La isla no avisa (salvo temporizador, alarmas y batería baja)").into(), target: format!("enfoque:{min}"), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «reloj tokio»: segundo reloj en la barra; «formato ddd d MMM HH:mm»: el reloj a medida
            {
                let ql = q.trim().to_lowercase();
                if let Some(c) = ql.strip_prefix("reloj ").or(ql.strip_prefix("clock ")) {
                    if let Some((n, _, _)) = crate::husos::hora_de(c) {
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
                        let vista = crate::baritems::con_patron(p.trim(), t.wDayOfWeek as usize, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, i18n::en());
                        list.push((Item { cat: Cat::Cmd, title: vista, sub: i18n::t("Formato del reloj de la barra · Intro para usarlo").into(), target: format!("patron:{}", p.trim()), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «git» / «rama»: rama y cambios del repo de la ventana de antes (o de los más recientes)
            if ["git", "rama", "branch", "repo", "cambios"].contains(&q.trim().to_lowercase().as_str()) {
                let repos = crate::deskdata::repos_locales();
                let titulo = { let fg = last_fg(); if fg.0.is_null() { String::new() } else { search_extra::win_title(fg) } };
                let mio = crate::deskdata::repo_de_titulo(&titulo, &repos);
                let lista: Vec<crate::deskdata::Repo> = match mio { Some(r) => vec![r], None => repos.into_iter().take(5).collect() };
                for r in lista {
                    let cambios = if crate::sys::demo() { Some(3) } else { crate::deskdata::cambios(&r.path) };
                    let estado = match cambios { Some(0) => i18n::t("Sin cambios").to_string(), Some(1) => i18n::t("1 archivo sin commitear").to_string(), Some(n) => i18n::tf("{} archivos sin commitear", &[&n]), None => String::new() };
                    let pie = if r.remote.is_some() { i18n::t("Intro abre la carpeta, Ctrl+Intro GitHub") } else { i18n::t("Intro abre la carpeta") };
                    let sub = if estado.is_empty() { pie.to_string() } else { format!("{estado} · {pie}") };
                    list.push((Item { cat: Cat::Cmd, title: format!("{} · {}", r.name, r.branch), sub, target: format!("repo:{}|{}", r.path, r.remote.unwrap_or_default()), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «ollama»: modelos cargados y memoria de vídeo
            if q.trim().eq_ignore_ascii_case("ollama") && (crate::sys::demo() || crate::preguntar::en_path("ollama")) {
                match crate::preguntar::ollama_cargados() {
                    None => list.push((Item { cat: Cat::Cmd, title: i18n::t("Ollama no está en marcha").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)),
                    Some(v) if v.is_empty() => list.push((Item { cat: Cat::Cmd, title: i18n::t("Ollama: ningún modelo cargado").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)),
                    Some(v) => for (n, vram, total) in v {
                        let sub = i18n::tf("{} en la GPU de {}", &[&crate::deskdata::fmt_bytes(vram), &crate::deskdata::fmt_bytes(total)]);
                        list.push((Item { cat: Cat::Cmd, title: n, sub, target: String::new(), icon: None, score: 0 }, Sec::Best));
                    },
                }
            }
            // «docker» / «wsl»: estado, arrancar y parar
            let ql0 = q.trim().to_lowercase();
            if ql0 == "docker" || ql0 == "wsl" || ql0 == "contenedores" || ql0 == "containers" {
                let docker = (ql0 != "wsl").then(crate::contenedores::docker).flatten();
                let wsl = (ql0 != "docker").then(crate::contenedores::wsl).flatten();
                for (tipo, v) in [("docker", docker), ("wsl", wsl)] {
                    for c in v.unwrap_or_default() {
                        let pie = match (tipo, c.en_marcha) { (_, true) => i18n::t("Intro lo para"), ("docker", false) => i18n::t("Intro lo arranca"), _ => i18n::t("Intro lo abre en una terminal") };
                        let sub = format!("{} · {} · {pie}", if tipo == "docker" { "Docker" } else { "WSL" }, c.estado);
                        list.push((Item { cat: Cat::Cmd, title: c.nombre.clone(), sub, target: format!("cont:{tipo}:{}|{}", c.nombre, c.en_marcha as u8), icon: None, score: 0 }, Sec::Best));
                    }
                }
            }
            // «agentes»: sesiones de Claude Code en marcha (carpeta y qué hace); Intro va a su ventana
            if ["agentes", "sesiones", "agents", "sessions"].contains(&q.trim().to_lowercase().as_str()) {
                let v = crate::tokens::sesiones();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Ningún agente trabajando ahora").into(), sub: i18n::t("Sesiones de Claude Code con actividad en los últimos 5 minutos").into(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for s in v {
                    let nombre = s.carpeta.trim_end_matches('\\').rsplit('\\').next().unwrap_or(&s.carpeta).to_string();
                    let hace = if s.hace < 60 { i18n::tf("hace {} s", &[&s.hace]) } else { i18n::tf("hace {} min", &[&(s.hace / 60)]) };
                    let sub = match &s.herramienta { Some(h) => format!("Claude Code · {} · {hace}", i18n::tf("usó {}", &[h])), None => format!("Claude Code · {hace}") };
                    list.push((Item { cat: Cat::Cmd, title: nombre, sub, target: "agente:claude".into(), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «tokens»: lo que han gastado hoy los asistentes, con la semana en barritas
            if ["tokens", "uso ia", "consumo ia", "ai usage", "token usage"].contains(&q.trim().to_lowercase().as_str()) {
                if let Some(u) = crate::tokens::uso() {
                    let mut fila = |nombre: &str, dias: &[u64; 7], extra: String| {
                        let sub = format!("{} · {}{extra}", crate::tokens::grafico(dias), i18n::tf("{} esta semana", &[&crate::asistentes::compacto(dias.iter().sum())]));
                        list.push((Item { cat: Cat::Cmd, title: i18n::tf("{}: {} tokens hoy", &[&nombre, &crate::asistentes::compacto(dias[0])]), sub, target: String::new(), icon: None, score: 0 }, Sec::Best));
                    };
                    if u.claude.iter().any(|d| *d > 0) {
                        let c = if u.cache_hoy > 0 { format!(" · {}", i18n::tf("{} leídos de caché", &[&crate::asistentes::compacto(u.cache_hoy)])) } else { String::new() };
                        fila("Claude Code", &u.claude, c);
                    }
                    if u.codex.iter().any(|d| *d > 0) { fila("Codex", &u.codex, String::new()); }
                    for (p, n) in &u.proyectos {
                        list.push((Item { cat: Cat::Cmd, title: format!("{p} · {}", crate::asistentes::compacto(*n)), sub: i18n::t("Proyecto, hoy").into(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                    }
                    if u.claude.iter().chain(u.codex.iter()).all(|d| *d == 0) {
                        list.push((Item { cat: Cat::Cmd, title: i18n::t("Sin uso de asistentes esta semana").into(), sub: i18n::t("Se lee de los registros de Claude Code y Codex en este equipo").into(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                    }
                } else {
                    list.push((Item { cat: Cat::Cmd, title: i18n::t("Leyendo los registros…").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «puertos»: servidores de desarrollo en escucha
            if crate::puertos::consulta(&q) {
                let v = crate::puertos::escuchando();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Nada escuchando").into(), sub: String::new(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for p in v {
                    list.push((Item { cat: Cat::Cmd, title: format!("localhost:{}", p.puerto), sub: i18n::tf("{} · Intro lo abre en el navegador, Ctrl+Intro cierra el proceso", &[&p.exe]), target: format!("puerto:{}|{}", p.puerto, p.pid), icon: None, score: 0 }, Sec::Best));
                }
            }
            // «kill chrome», «procesos»: Intro fuerza el cierre de todos los de ese ejecutable
            if let Some(f) = crate::procesos::consulta(&q) {
                for g in crate::procesos::buscar(&f) {
                    let cpu = g.cpu.map(|c| format!(" · {} % CPU", if c < 10.0 { format!("{c:.1}") } else { format!("{c:.0}") })).unwrap_or_default();
                    let sub = i18n::tf("{} · {}{} · Intro fuerza el cierre, Ctrl+Intro lo pide", &[&i18n::tf(if g.n == 1 { "{} proceso" } else { "{} procesos" }, &[&g.n]), &crate::deskdata::fmt_bytes(g.ram), &cpu]);
                    list.push((Item { cat: Cat::Cmd, title: i18n::tf("Cerrar {}", &[&g.exe]), sub, target: format!("kill:{}", g.exe), icon: None, score: 0 }, Sec::Best));
                }
            }
            let ql = q.trim().to_lowercase();
            if ["alarmas", "alarma", "alarms", "alarm"].contains(&ql.as_str()) {
                let v = crate::relojes::alarmas();
                if v.is_empty() { list.push((Item { cat: Cat::Cmd, title: i18n::t("Sin alarmas").into(), sub: i18n::t("Escribe «alarma 7:30» para poner una").into(), target: String::new(), icon: None, score: 0 }, Sec::Best)); }
                for (i, a) in v.iter().enumerate() {
                    list.push((Item { cat: Cat::Cmd, title: a.texto(), sub: i18n::t("Intro para quitarla").into(), target: format!("alarma-:{i}"), icon: None, score: 0 }, Sec::Best));
                }
            }
            if ql.chars().count() >= 5 && ["cronómetro", "cronometro", "stopwatch"].iter().any(|k| k.starts_with(ql.as_str())) {
                let (title, target) = if crate::relojes::crono().is_some() { ("Parar el cronómetro", "crono-") } else { ("Empezar el cronómetro", "crono") };
                list.push((Item { cat: Cat::Cmd, title: i18n::t(title).into(), sub: i18n::t("Un clic en la isla marca una vuelta").into(), target: target.into(), icon: None, score: 0 }, Sec::Best));
            }
            if let Some(s) = search_extra::timer_secs(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Temporizador de {}", &[&live::mmss(s)]), sub: i18n::t("Intro para empezar").into(), target: format!("timer:{s}"), icon: None, score: 0 }, Sec::Best));
            }
            // uuid, contraseña, b64, ts, ip, lorem
            for (title, sub, copy) in search_extra::dev_tools(&q) {
                list.push((Item { cat: Cat::Calc, title, sub, target: copy, icon: None, score: 0 }, Sec::Best));
            }
            if let Some(s) = search_extra::caffeine_secs(&q) {
                list.push((Item { cat: Cat::Cmd, title: i18n::tf("Cafeína durante {}", &[&live::mmss(s)]), sub: i18n::t("El equipo no se dormirá hasta entonces").into(), target: format!("caf:{s}"), icon: None, score: 0 }, Sec::Best));
            }
            // «perfil música», «layout music»: perfiles de widgets (Intro abre su vista previa)
            for (title, target) in crate::desk::arrange::perfiles::search_items(&q) {
                list.push((Item { cat: Cat::Cmd, title, sub: i18n::t("Intro para ver la vista previa").into(), target, icon: None, score: 0 }, Sec::Best));
            }
            if let Some(c) = search_extra::color_of(&q) {
                let hex = format!("#{:02X}{:02X}{:02X}", c.0, c.1, c.2);
                list.push((Item { cat: Cat::Color, title: hex.clone(), sub: format!("rgb({}, {}, {})", c.0, c.1, c.2), target: hex, icon: Some(Arc::new(search_extra::swatch(c, ICON_PX))), score: 0 }, Sec::Best));
            }
            // Palabras propias del usuario (palabras.txt), antes que las de serie
            if let Some((title, dest)) = search_extra::palabra(&q, url_encode) {
                let cat = if dest.starts_with("http") { Cat::Link } else { Cat::File };
                list.push((Item { cat, title, sub: i18n::t("Palabra propia").into(), target: dest, icon: None, score: 0 }, Sec::Best));
            }
            if let Some((title, sub, url)) = search_extra::quicklink(&q, url_encode) {
                list.push((Item { cat: Cat::Link, title, sub, target: url, icon: None, score: 0 }, Sec::Best));
            }
            let mut apps = o.apps.clone();
            let mut settings = o.settings.clone();
            let mut files = o.files.clone();
            // Mejor resultado: lo que más se parece entre apps y ajustes; si nada se parece bastante, el primer archivo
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
            for (n, u) in crate::marcadores::buscar(&q, 3, fold) {
                let host = u.split("://").nth(1).unwrap_or(&u).split('/').next().unwrap_or("").trim_start_matches("www.").to_string();
                list.push((Item { cat: Cat::Link, title: if n.trim().is_empty() { host.clone() } else { n }, sub: host, target: u, icon: None, score: 0 }, Sec::Marks));
            }
            list.push((Item { cat: Cat::Web, title: i18n::tf("Buscar «{}» en la web", &[&trunc(&q, 40)]), sub: "Google".into(), target: q.clone(), icon: None, score: 0 }, Sec::Web));
        }
        self.files_pending = (!q.is_empty() && !(o.ver == self.ver && o.files_done)) || ext_busy;
        drop(o);
        // Las filas que ya estaban no vuelven a entrar; las nuevas, en cascada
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
        // Si la fila elegida sigue, se queda elegida
        let keep = self.rows.get(self.sel).map(|r| r.it.target.clone());
        self.rows = rows;
        if let Some(t) = keep { if let Some(i) = self.rows.iter().position(|r| r.it.target == t) { self.sel = i; } }
        if self.sel >= self.rows.len() { self.sel = 0; }
    }

    /// Posición de cada fila: (cabecera de sección si empieza una, índice, y, alto).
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

    /// Vista previa a la derecha (Ctrl+Y la enciende o apaga): sigue al archivo elegido.
    fn sync_preview(&self) {
        if !PREVIEW.load(Ordering::Relaxed) { return; }
        let file = self.rows.get(self.sel).filter(|r| r.it.cat == Cat::File).map(|r| r.it.target.clone());
        let Some(f) = file else { crate::vistazo::cerrar(); return };
        if crate::vistazo::abierta().as_deref() == Some(f.as_str()) { return; }
        let Some(h) = popup::hwnd_of(popup::Kind::Search) else { return };
        let mut rc = RECT::default();
        unsafe { let _ = GetWindowRect(h, &mut rc); }
        let w = (rc.right - rc.left).min(720);
        let r = RECT { left: rc.right + 12, top: rc.top, right: rc.right + 12 + w, bottom: rc.top + w * 4 / 5 };
        crate::vistazo::mostrar(&f, r, false);
    }

    /// Menú de acciones del resultado: se cierra el buscador y sale donde estaba la fila.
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
                10 => crate::vistazo::rapida(&it.target),
                _ => {}
            }
        }))
    }

    fn launch(&self, i: usize, alt: bool) -> Re {
        let Some(r) = self.rows.get(i) else { return Re::Stay };
        let it = r.it.clone();
        if matches!(it.cat, Cat::App | Cat::File | Cat::Folder | Cat::Setting) { search_extra::aprender(&fold(self.query.trim()), &it.target); }
        Re::CloseRun(Box::new(move || {
            remember(&it);
            match it.cat {
                Cat::App => sys::open(&format!("shell:AppsFolder\\{}", it.target)),
                Cat::File | Cat::Folder if alt => sys::open_args("explorer.exe", &format!("/select,\"{}\"", it.target)),
                Cat::File | Cat::Folder | Cat::Setting => sys::open(&it.target),
                Cat::Web => sys::open(&format!("https://www.google.com/search?q={}", url_encode(&it.target))),
                // Contraseñas generadas: se copian como privadas
                Cat::Calc if it.target.starts_with(search_extra::SECRET) => deskw::copy_secret(&it.target[search_extra::SECRET.len()..]),
                Cat::Clip if alt => search_extra::toggle_pin_clip(&it.target),
                Cat::Cmd if alt && it.target.starts_with("definir:") => sys::open(&crate::traducir::wiki_url(&it.target[8..])),
                Cat::Cmd if alt && it.target.starts_with("kill:") => crate::procesos::cerrar_suave(&it.target[5..]),
                Cat::Cmd if alt && it.target.starts_with("repo:") => { if let Some(u) = it.target.rsplit('|').next().filter(|u| u.starts_with("https://")) { sys::open(u); } }
                Cat::Cmd if alt && it.target.starts_with("puerto:") => { if let Some(pid) = it.target.rsplit('|').next().and_then(|p| p.parse().ok()) { crate::puertos::cerrar(pid); } }
                Cat::Calc | Cat::Clip | Cat::Emoji | Cat::Color => deskw::copy_text(&it.target),
                Cat::Cmd => search_extra::run_cmd(&it.target),
                Cat::Link => sys::open(&it.target),
                Cat::Ext => crate::buscador_ext::usar(&it.target),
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
        crate::settings::indexar();
        self.query.clear();
        // Abierto desde otro sitio con algo ya escrito (Configuración → «Elegir ciudad»…)
        if let Some(t) = PREVIO.lock().unwrap().take() { self.query = t; }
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
        let dt = crate::card::paso(self.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        self.last = Instant::now();
        // El ratón elige fila al pasar por encima (como las flechas)
        if ui.hover != self.hover_prev {
            if let Some(h) = ui.hover { if h >= ID_ROW0 && ((h - ID_ROW0) as usize) < self.rows.len() { self.sel = (h - ID_ROW0) as usize; } }
            self.hover_prev = ui.hover;
        }

        // ---- Campo de búsqueda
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
        // Cursor: parpadea suave (late mientras se busca, fijo si no)
        let cx = tx + if self.query.is_empty() { 0.0 } else { ui.p.width(&ui.f.q, &self.query) + 1.0 };
        if !self.all {
            let blink = if self.animating() { 0.55 + 0.45 * (since * 5.0).cos().abs() } else { 1.0 };
            unsafe { rt.FillRectangle(&rect(cx, PAD + INPUT_H / 2.0 - 11.0, cx + 1.6, PAD + INPUT_H / 2.0 + 11.0), &ui.brush(crate::profiles::accent(blink))); }
        }
        // Buscando en el índice: tres puntos que laten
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

        // ---- Resaltado de la fila elegida (se desliza)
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

        // ---- Filas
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
            // Ctrl+K: las acciones del resultado (copiar la ruta, abrir con, a la bandeja…)
            v if v == u16::from(b'K') && ctrl => Some(if n > 0 { self.actions(self.sel) } else { Re::Stay }),
            // Ctrl+Y: vista previa a la derecha
            v if v == u16::from(b'Y') && ctrl => { let on = !PREVIEW.fetch_xor(true, Ordering::Relaxed); if !on { crate::vistazo::cerrar(); } else { self.sync_preview(); } Some(Re::Stay) }
            v if v == VK_ESCAPE.0 && !self.query.is_empty() => { self.query.clear(); self.all = false; self.changed(); Some(Re::Stay) }
            _ => None,
        }
    }

    fn chr(&mut self, c: char) -> bool {
        match c {
            '\u{8}' => { if self.all { self.query.clear(); } else { self.query.pop(); } }
            // Ctrl+Retroceso: borra la última palabra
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
mod filtros_prueba {
    #[test]
    fn filtros_de_archivos() {
        let (w, e) = super::filtros("informe tipo:.PDF semana \"plan de ventas\"");
        assert_eq!(w, vec!["informe"]);
        assert_eq!(e, vec!["CONTAINS(*, '\"plan de ventas\"')", "System.FileExtension = '.pdf'", "System.DateModified >= DATEADD(DAY, -7, GETGMTDATE())"]);
        // Nada de comillas sueltas ni punto y coma
        let (w, e) = super::filtros("a';DROP tipo:p'df");
        assert_eq!(w, vec!["aDROP"]);
        assert_eq!(e, vec!["System.FileExtension = '.pdf'"]);
    }
}

#[cfg(test)]
mod filtros_real {
    /// Real (solo lee el índice): el índice acepta los filtros; se cuentan los resultados, sin enseñarlos.
    #[test]
    #[ignore]
    fn indice_acepta_filtros() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        let c = super::connect().expect("conexión");
        for q in ["tipo:pdf", "semana", "tipo:md mes", "\"factura\""] { eprintln!("{q}: {}", super::index_files(&c, q).len()); }
    }
}
