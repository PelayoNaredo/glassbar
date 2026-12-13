//! Dock: barra inferior centrada con las apps ancladas y las ventanas abiertas, como el Dock de macOS
//! de Tahoe (Liquid Glass: cristal que dobla el fondo real, canto de luz, tinte claro u oscuro según el
//! tema, punto gris neutro y avisos rojos). Puede sustituir a la barra de tareas de Windows.
//!
//! - Contenido: lo anclado (de serie, lo anclado en la barra de tareas de Windows; si no se puede leer,
//!   Explorador, navegador, Terminal y Configuración), las apps abiertas que no están ancladas tras un
//!   separador fino y la Papelera al final. Los iconos son los del shell, a la resolución justa.
//! - Clic: abre la app; si está abierta, la trae al frente; si ya lo está, la minimiza; con varias
//!   ventanas, cada clic pasa a la siguiente. Clic central: otra ventana. Clic derecho: sus ventanas,
//!   anclar o desanclar, otra ventana y cerrar. Arrastrar: cambia el orden de lo anclado.
//! - Medidas y movimiento del Dock de macOS 26 (Tahoe): ampliación con campana gaussiana y muelle al
//!   entrar y salir, saltos al abrir una app y cuando una ventana pide atención (FlashWindow, por el
//!   gancho del shell), deslizamiento con ease-in-out al ocultarse, iconos que llegan y se van abriendo y
//!   cerrando su hueco, hueco animado al arrastrar y oscurecido al pulsar. Solo se pinta mientras algo se
//!   mueve; en reposo, nada. `MACBAR_DOCK_PRUEBA=1` (con `MACBAR_DEMO=1`) lo anima sin parar para medir.
//! - Ampliación al pasar el ratón (no con «Reducir movimiento»), nombre de la app, avisos pendientes del
//!   centro de notificaciones, ocultación automática y su hueco reservado (AppBar) para que las ventanas
//!   maximizadas no queden debajo.
//! - Todo se guarda en `%APPDATA%\glassbar\dock.ini`. Apagado de serie (`MACBAR_DOCK=1` lo enciende sin
//!   guardar nada, para probarlo). `MACBAR_DOCKSHOT=<carpeta>` pinta capturas sin ventanas (`shot`).
//!
//! Vive en el hilo de la interfaz (el de la barra y los widgets) y pinta con los mismos dispositivos de
//! GPU que los widgets. Hilos: el que lee los avisos (se para al apagar el Dock) y el del latido de
//! fotogramas (`frames`: espera al refresco de la pantalla solo mientras algo se mueve; quieto, duerme).
//! Estilos: Cristal (la placa de Liquid Glass) o Transparente (sin placa, con la sombra leve de la barra).

use super::*;
pub(crate) mod model;
pub(crate) mod shell;
mod taskbar;
mod glass;
mod paint;
mod preview;
mod frames;
pub(crate) mod shot;
pub(crate) mod genio;
/// Alt+Tab propio (apagado de serie): usa las ventanas, los iconos, las miniaturas y el cristal del Dock,
/// pero no depende de que el Dock esté encendido.
pub(crate) mod alttab;
pub(crate) mod alttab_model;

use model::{Edge, Ident, MinFx, Metrics, Opts, Slot, Target, Win};
use paint::{Dot, Scene, Tile};
use std::sync::atomic::AtomicBool;
use std::sync::{Condvar, Mutex};

const TIMER_REFRESH: usize = 2;
const TIMER_PEEK: usize = 3;
/// Vigila si el ratón empuja el borde de otra pantalla (el Dock que sigue al ratón)
const TIMER_FOLLOW: usize = 9;
const TIMER_POKE: usize = 5;
/// Con un archivo encima del icono de una app abierta: traer su ventana delante.
const TIMER_DROP: usize = 6;
/// Pruebas de la vista previa (`MACBAR_DOCK_PRUEBA=vista`): abrir y cerrar sin parar.
const TIMER_PRUEBA: usize = 7;
const WM_DOCK_APPBAR: u32 = WM_USER + 60;
const WM_DOCK_BADGES: u32 = WM_USER + 61;

/// Separación con el borde de la pantalla (DIP): el Dock flota un poco, como el de macOS.
const MARGIN: f32 = 6.0;
/// Distancia al principio o al final del borde con la fila alineada a un lado (DIP)
const ALIGN_MARGIN: f32 = 10.0;
/// Cuánto más grande se hace el icono bajo el ratón con la ampliación (+40 %: de 48 a 67). El +75 %
/// anterior se veía exagerado; esto queda cerca del deslizador de macOS en un tercio.
pub(super) const MAG: f32 = 0.40;
/// Hasta dónde llega la ampliación, en iconos (a cada lado).
const REACH: f32 = 2.5;
/// Muelles (periodo en s, fracción de amortiguación): la ampliación entra y sale con un rebote apenas
/// visible; los iconos que llegan o se van y el hueco del arrastre, sin pasarse.
/// Amortiguación crítica: sin el rebote de antes, que hacía vibrar los iconos al estabilizarse. Al
/// quitar el ratón la vuelta es más lenta (con el muelle de entrada el zoom-out terminaba en ~100 ms y
/// parecía un salto). Todos los muelles del Dock están juntos en `model::springs`.
use model::springs::{APPEAR as APPEAR_SPRING, MAG_IN as MAG_SPRING, MAG_OUT as MAG_OUT_SPRING};
/// Hueco alrededor de la placa dentro de la ventana (para su sombra).
const SIDE: f32 = 18.0;
/// Hueco encima, mientras el ratón está en el Dock, para el nombre de la app.
const TIP_ROOM: f32 = 42.0;
/// Con el Dock a un lado, sitio para el nombre a su costado (DIP)
const TIP_SIDE: f32 = 240.0;

/// Punto de pantalla (píxeles) en coordenadas del Dock con su ventana en `rect`.
fn to_log_in(rect: RECT, s: f32, edge: Edge, x: f32, y: f32) -> (f32, f32) {
    let v = model::View { edge, w: (rect.right - rect.left) as f32 / s };
    v.back((x - rect.left as f32) / s, (y - rect.top as f32) / s)
}
/// Velocidad con la que late un icono al recoger archivos (con springs::BUMP: crece un 8 % y vuelve).
const BUMP_KICK: f32 = 3.9;

// ---------------------------------------------------------------- opciones
static OPTS: Mutex<Option<Opts>> = Mutex::new(None);

fn ini_path() -> String { sys::config_dir() + "\\dock.ini" }
fn load() -> (Opts, Option<Vec<Target>>) { model::parse(&std::fs::read_to_string(ini_path()).unwrap_or_default()) }

/// Opciones del Dock (las de dock.ini).
pub(crate) fn opts() -> Opts { *OPTS.lock().unwrap().get_or_insert_with(|| load().0) }

/// `MACBAR_DOCK=1`: encendido para probarlo, sin tocar dock.ini.
fn forced() -> bool { std::env::var("MACBAR_DOCK").is_ok_and(|v| v == "1") }
/// Ensayo de animación para medir el CPU (solo en la demostración).
fn prueba() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| sys::demo() && std::env::var("MACBAR_DOCK_PRUEBA").is_ok_and(|v| v == "1"))
}
fn active(o: &Opts) -> bool { o.on || forced() }

/// `MACBAR_DOCK_REGISTRO=<archivo>` (con `MACBAR_DEMO=1`): una línea por fotograma pintado (del Dock y de
/// la vista previa) con el instante, el paso de tiempo y lo que se mueve, para medir la suavidad.
pub(super) fn registro(linea: impl FnOnce() -> String) {
    use std::io::Write;
    static F: std::sync::OnceLock<Option<(Mutex<std::fs::File>, Instant)>> = std::sync::OnceLock::new();
    let f = F.get_or_init(|| {
        let p = std::env::var("MACBAR_DOCK_REGISTRO").ok().filter(|_| sys::demo())?;
        std::fs::File::create(p).ok().map(|f| (Mutex::new(f), Instant::now()))
    });
    if let Some((f, t0)) = f {
        let l = format!("{:.3} {}\n", t0.elapsed().as_secs_f64() * 1000.0, linea());
        let _ = f.lock().unwrap().write_all(l.as_bytes());
    }
}

/// Primer uso (asistente de la instalación): encendido y barra de Windows, antes de que arranque la barra.
pub(crate) fn preparar(on: bool, ocultar_barra: bool) {
    let mut o = load().0;
    o.on = on;
    o.hide_taskbar = ocultar_barra;
    save(&o, None);
    *OPTS.lock().unwrap() = None;
}

/// Guarda las opciones y, si se dan, las anclas (si no, se quedan las que había).
fn save(o: &Opts, pins: Option<&[Target]>) {
    let keep = if pins.is_none() { load().1 } else { None };
    let txt = model::write(o, pins.or(keep.as_deref()));
    let _ = std::fs::create_dir_all(sys::config_dir());
    let tmp = ini_path() + ".tmp";
    if std::fs::write(&tmp, txt).is_ok() { let _ = std::fs::rename(&tmp, ini_path()); }
}

/// Lo que se cambia desde Configuración.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Set { Edge(Edge), MagSize(u8), Dots(bool), Bounce(bool), On(bool), Taskbar(bool), Magnify(bool), Auto(bool), Size(u8), Running(bool), Trash(bool), Clear(bool), Align(u8), Smart(bool), Group(bool), Recent(bool), WinKeys(bool), Px(u8), Launchpad(bool), MinFx(MinFx) }

/// A la Papelera (recuperable), con la ventana de progreso de Windows.
pub(crate) fn a_papelera(paths: Vec<String>) { shell::recycle(paths); }

/// Carpetas que Configuración ofrece poner en el Dock: 0 Descargas, 1 Documentos.
pub(crate) fn folder(which: u8) -> Option<String> {
    use windows::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_Downloads};
    crate::live::known_folder(if which == 0 { &FOLDERID_Downloads } else { &FOLDERID_Documents })
}

/// ¿Está esa carpeta en el Dock? (con el Dock apagado, no)
/// Nombre de una app por su AUMID (el de Inicio), para los avisos de Windows.
pub(crate) fn nombre_de_app(aumid: &str) -> Option<String> { shell::display_name(&format!("shell:AppsFolder\\{aumid}")) }

pub(crate) fn has_folder(which: u8) -> bool {
    let Some(p) = folder(which) else { return false };
    let k = Target::Path(p).key();
    with(|d| d.items.iter().any(|it| it.kind == Kind::Pin && it.key == k && !it.leaving)).unwrap_or(false)
}

/// Pone o quita esa carpeta del Dock (al final de lo anclado).
pub(crate) fn toggle_folder(which: u8) {
    let Some(p) = folder(which) else { return };
    let t = Target::Path(p);
    let k = t.key();
    with(|d| {
        if let Some(i) = d.items.iter().position(|it| it.kind == Kind::Pin && it.key == k && !it.leaving) { d.unpin(i); return; }
        // (si aún se estaba yendo, se quita ya: no puede haber dos con la misma clave)
        d.items.retain(|it| it.key != k);
        let at = d.items.iter().rposition(|x| x.kind == Kind::Pin).map(|p| p + 1).unwrap_or(0);
        d.items.insert(at, Item::pinned(t.clone()));
        d.pins.push(t);
        save(&d.opts, Some(&d.pins));
        d.hover = None; d.tip_at = None; d.pressed = None;
        d.refresh();
    });
    poke();
}

/// Ancla archivos, carpetas o accesos a webs (.url) al final de lo anclado (los ya anclados no se repiten).
pub(crate) fn pin_paths(paths: &[String]) {
    with(|d| {
        for p in paths {
            let t = Target::Path(p.clone());
            let k = t.key();
            if d.pins.iter().any(|x| x.key() == k) { continue; }
            d.items.retain(|it| it.key != k);
            let at = d.items.iter().rposition(|x| x.kind == Kind::Pin).map(|p| p + 1).unwrap_or(0);
            d.items.insert(at, Item::pinned(t.clone()));
            d.pins.push(t);
        }
        save(&d.opts, Some(&d.pins));
        d.hover = None; d.tip_at = None; d.pressed = None;
        d.refresh();
    });
    poke();
}

/// Ancla una web: crea su acceso (.url) en la carpeta de Glassbar y lo pone en el Dock.
pub(crate) fn pin_web(url: &str) -> bool {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(['\n', '\r']) { return false; }
    let host: String = url.split("://").nth(1).unwrap_or("").split(['/', '?', '#', ':']).next().unwrap_or("").trim_start_matches("www.").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-').collect();
    if host.is_empty() { return false; }
    let dir = sys::config_dir() + "\\webs";
    let _ = std::fs::create_dir_all(&dir);
    let path = format!("{dir}\\{host}.url");
    if std::fs::write(&path, format!("[InternetShortcut]\r\nURL={url}\r\n")).is_err() { return false; }
    pin_paths(&[path]);
    true
}

/// Añade al final de lo anclado un separador (true) o un espacio (false); se mueven arrastrándolos.
fn add_deco(sep: bool) {
    with(|d| {
        let n = (1..).find(|n| { let k = Target::Path(format!("::{}:{n}", if sep { "separador" } else { "espacio" })).key(); !d.items.iter().any(|it| it.key == k) }).unwrap_or(1);
        let t = Target::Path(format!("::{}:{n}", if sep { "separador" } else { "espacio" }));
        let at = d.items.iter().rposition(|x| x.kind == Kind::Pin).map(|p| p + 1).unwrap_or(0);
        d.items.insert(at, Item::pinned(t.clone()));
        d.pins.push(t);
        save(&d.opts, Some(&d.pins));
        d.refresh();
    });
    poke();
}

/// Ventana del Dock para otros hilos (0 si está cerrado).
static DOCK_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
/// Mensaje de «abrir el elemento n» (wParam, desde 0) que manda el atajo Win+Alt+número.
const WM_DOCK_NUM: u32 = WM_APP + 0x3A1;

/// Win+Alt+número (lo llama el gancho de teclado): true si el Dock lo atiende (y entonces se traga la tecla).
pub(crate) fn atajo_numero(n: usize) -> bool {
    let h = DOCK_HWND.load(std::sync::atomic::Ordering::Relaxed);
    if h == 0 || !opts().winkeys { return false; }
    unsafe { PostMessageW(Some(HWND(h as _)), WM_DOCK_NUM, WPARAM(n), LPARAM(0)).is_ok() }
}

/// Aplica un cambio de Configuración (y lo guarda).
pub(crate) fn set(v: Set) {
    let mut o = opts();
    match v {
        Set::Edge(e) => o.edge = e,
        Set::MagSize(n) => o.mag_size = n.min(2),
        Set::Dots(b) => o.dots = b,
        Set::Bounce(b) => o.bounce = b,
        Set::On(b) => o.on = b,
        Set::Taskbar(b) => o.hide_taskbar = b,
        Set::Magnify(b) => o.magnify = b,
        Set::Auto(b) => o.autohide = b,
        Set::Size(n) => { o.size = n.min(model::SIZES.len() as u8 - 1); o.px = 0; }
        Set::Running(b) => o.running = b,
        Set::Trash(b) => o.trash = b,
        Set::Clear(b) => o.clear = b,
        Set::Align(n) => o.align = n.min(2),
        Set::Smart(b) => o.smart = b,
        Set::Group(b) => o.group = b,
        Set::Recent(b) => o.recent = b,
        Set::WinKeys(b) => o.winkeys = b,
        Set::Px(n) => o.px = if n >= model::PX_RANGE.0 { n.min(model::PX_RANGE.1) } else { 0 },
        Set::Launchpad(b) => o.launchpad = b,
        Set::MinFx(f) => o.minfx = f,
    }
    *OPTS.lock().unwrap() = Some(o);
    save(&o, None);
    let open_now = is_open();
    if active(&o) && !open_now { open(); return; }
    if !active(&o) && open_now { close(); taskbar::restore(); return; }
    if !open_now { return; }
    let h = with(|d| {
        // (los iconos se vuelven a pedir al tamaño nuevo poco a poco; mientras, se ven los de antes)
        d.opts = o;
        d.expanded = false;
        d.show_to = !o.hides();
        if !o.hides() { d.shown = model::Spring::at(1.0); }
        d.dirty = true;
        d.hwnd
    });
    let Some(h) = h else { return };
    genio::sync_hook(o.minfx != MinFx::None);
    cancel_preview();
    // Cambio de borde: se suelta el hueco del de antes (se pide el nuevo abajo) y lo que se guardaba en
    // coordenadas de la ventana vieja se olvida
    if let Some((hw, true)) = with(|d| (d.hwnd, d.reserved && d.edge_reserved != o.edge)) {
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hw, ..Default::default() };
        crate::appbar(ABM_REMOVE, &mut abd);
        with(|d| { d.reserved = false; d.rect = RECT::default(); d.mag_x = None; d.mouse = None; d.hover = None; d.tip = model::Tip::default(); });
    }
    place_appbar();
    with(|d| d.refresh());
    if o.hide_taskbar { taskbar::hide(); } else { taskbar::restore(); }
    unsafe {
        if o.hides() { SetTimer(Some(h), TIMER_PEEK, 120, None); } else { let _ = KillTimer(Some(h), TIMER_PEEK); }
    }
    sync_window();
    sync_visible();
    unsafe { let _ = InvalidateRect(Some(h), None, false); }
}

// ---------------------------------------------------------------- estado
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind { Pin, Run, Trash, Recent, Launchpad }

struct Item {
    key: String,
    kind: Kind,
    target: Option<Target>,
    id: Ident,
    name: String,
    /// De dónde sale su icono (nombre del shell) y, si ese falla, otro
    src: String,
    src2: Option<String>,
    wins: Vec<Win>,
    /// Aparición (0..1) y si se está yendo
    appear: f32,
    appear_v: f32,
    leaving: bool,
    /// Se acaba de abrir y aún no tiene ventana
    launch: Option<Instant>,
    /// Saltando: al abrirse o porque pide atención
    hops: Option<model::Hops>,
    /// Último aviso de atención (parpadeo) de su app: los que siguen son la misma llamada
    called: Option<Instant>,
    badge: u32,
    press: f32,
    /// Resalte de destino al arrastrar archivos encima (0..1)
    well: f32,
    an: Anim,
}

/// Lo que se anima de cada icono además de su llegada: el punto de app abierta (se funde), el aviso (sale
/// con un pelín de rebote y se va encogiéndose; `badge_n` es el número que se ve mientras se va), el latido
/// al soltar archivos y la vuelta a su sitio tras arrastrarlo (desplazamiento y tamaño, con muelle).
#[derive(Clone, Copy, Default)]
struct Anim { dot: f32, badge: model::Spring, badge_n: u32, bump: model::Spring, fx: model::Spring, fy: model::Spring, fs: model::Spring }

impl Anim {
    /// ¿Volviendo a su sitio tras soltarlo?
    fn landing(&self) -> bool { self.fx.x != 0.0 || self.fx.v != 0.0 || self.fy.x != 0.0 || self.fy.v != 0.0 || self.fs.x != 0.0 || self.fs.v != 0.0 }
}

/// Iconos de un elemento en la GPU: al tamaño justo (en reposo se copia tal cual, nítido) y al de la
/// ampliación (se reduce desde él mientras crece).
#[derive(Clone)]
struct Icons { base: ID2D1Bitmap, big: Option<ID2D1Bitmap> }

impl Icons {
    /// El que toca para pintarlo a `px` píxeles.
    fn pick(&self, px: f32) -> ID2D1Bitmap {
        let base = unsafe { self.base.GetPixelSize().width } as f32;
        match &self.big { Some(b) if px > base + 0.5 => b.clone(), _ => self.base.clone() }
    }
}

/// Archivos arrastrados por encima del Dock: sobre qué elemento, desde cuándo y si ya se trajo su ventana.
struct DropHover { at: Option<usize>, last: POINT }

/// Lo que se arrastra: el hueco se abre donde caería (`to`) mientras se cierran los demás, cada uno desde
/// lo abierto que esté (`gaps`, uno por sitio), como en macOS: los vecinos se apartan sin saltos. El icono
/// se levanta poco a poco (`lift`) desde el tamaño que tenía al cogerlo (`size0`).
struct Drag { item: usize, x: f32, off: f32, to: usize, gaps: Vec<model::Spring>, lift: model::Spring, size0: f32 }

/// Casilla que se coloca: qué es (icono de un elemento, separador o el hueco de lo que se arrastra).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Of { Item(usize), Sep, Gap }

/// Casilla ya colocada (DIP de la ventana).
#[derive(Clone, Copy, Debug)]
pub(super) struct Placed { pub of: Of, pub left: f32, pub width: f32, pub scale: f32, pub appear: f32 }

/// Coloca las casillas: fila centrada en `cx`, placa apoyada a `MARGIN` de `floor` (bajada `slide` al
/// esconderse), con la ampliación alrededor de `mx`. Devuelve la placa, las casillas y la línea de abajo
/// de los iconos.
pub(super) fn place(cells: &[(Slot, Of)], m: &Metrics, cx: f32, floor: f32, slide: f32, mx: Option<f32>, amount: f32) -> (D2D_RECT_F, Vec<Placed>, f32) {
    let slots: Vec<Slot> = cells.iter().map(|c| c.0).collect();
    let (rest, total) = model::rest(&slots, m);
    let row0 = cx - total / 2.0;
    let abs: Vec<(f32, f32)> = rest.iter().map(|&(l, w)| (row0 + l, w)).collect();
    let icons: Vec<bool> = cells.iter().map(|c| matches!(c.0, Slot::Icon(_))).collect();
    let g = model::magnify(&abs, &icons, mx, amount, m.icon * REACH);
    let placed: Vec<Placed> = cells.iter().zip(&g).map(|(c, &(left, width, scale))| {
        let appear = match c.0 { Slot::Icon(a) | Slot::Sep(a) => a };
        Placed { of: c.1, left, width, scale, appear }
    }).collect();
    let (l, r) = match (g.first(), g.last()) { (Some(a), Some(b)) => (a.0, b.0 + b.1), _ => (cx, cx) };
    let bottom = floor - MARGIN + slide;
    let slab = rect(l - m.pad, bottom - m.h, r + m.pad, bottom);
    (slab, placed, bottom - m.pad_y)
}

struct Dock {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    res: paint::Res,
    opts: Opts,
    pins: Vec<Target>,
    /// Cambiando el tamaño arrastrando un separador: (y del ratón al empezar, lado del icono entonces)
    resize: Option<(f32, f32)>,
    /// Apps cerradas hace poco (la más reciente primero, tres como mucho) y cómo se reconocen sus ventanas
    recent: Vec<(Target, Ident)>,
    items: Vec<Item>,
    seen: Vec<String>,
    wc: shell::WinCache,
    names: HashMap<String, String>,
    fg: isize,
    /// Iconos subidos a la GPU (por clave) y el dispositivo donde están
    bmps: HashMap<String, Icons>,
    bmp_dev: Option<windows::core::IUnknown>,
    /// Iconos que no se pudieron sacar (se reintenta al rato)
    missing: HashMap<String, Instant>,
    trash_at: Instant,
    /// Ratón (pantalla, píxeles) y lo que tiene debajo
    mouse: Option<POINT>,
    hover: Option<usize>,
    /// Última x (DIP de la ventana) donde estaba el ratón: se conserva al salir para que los iconos
    /// vuelvan a su tamaño por el muelle, en vez de saltar de golpe al quedarse sin posición.
    mag_x: Option<f32>,
    /// Ampliación (0..1, con muelle al entrar y salir)
    mag: model::Spring,
    /// La cápsula del nombre (sitio, opacidad y fundido entre nombres)
    tip: model::Tip,
    tip_at: Option<usize>,
    pressed: Option<usize>,
    down: Option<POINT>,
    /// Clic derecho pulsado en el Dock (y sobre qué): el menú sale al soltarlo solo si se pulsó aquí
    rdown: Option<Option<usize>>,
    drag: Option<Drag>,
    /// Archivos que se arrastran por encima (OLE)
    drop: Option<DropHover>,
    /// Zona de la ventana que recibe el ratón ahora mismo (None: toda): ver `sync_window`
    zone: Option<Option<RECT>>,
    /// Ocultación automática: por dónde va el deslizamiento (0..1, con muelle: se puede dar la vuelta a
    /// medio camino sin frenazo) y hacia dónde va
    shown: model::Spring,
    show_to: bool,
    hide_at: Option<Instant>,
    /// Ventana grande (ratón encima: sitio para la ampliación y el nombre)
    expanded: bool,
    reserved: bool,
    covered: bool,
    light: bool,
    /// Borde de abajo donde se apoya (píxeles de pantalla) y rectángulo actual de la ventana
    floor: i32,
    /// Borde con el hueco pedido (para soltarlo al cambiar de borde)
    edge_reserved: Edge,
    rect: RECT,
    notes: Vec<(String, u32)>,
    /// Hay un menú abierto (no se esconde ni se encoge)
    busy: bool,
    /// Reloj de las animaciones (s): avanza lo que dice cada fotograma (los saltos se miden con él)
    t: f64,
    /// Hay que pintar aunque nada se mueva (cambió algo que se ve)
    dirty: bool,
    /// Tema (0 oscuro, 1 claro) y estilo (0 cristal, 1 transparente) de lo que se ve: se funden al cambiar
    light_k: f32,
    clear_k: f32,
    /// Mensaje de los avisos del shell (ventanas que parpadean pidiendo atención)
    shell_msg: u32,
    /// Idioma con el que se pusieron los nombres (al cambiarlo, se vuelven a poner)
    en: bool,
}

thread_local! { static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) }; }



/// Con el Dock (si no está ya en uso: Windows a veces vuelve a llamar a la ventana mientras se trabaja).
fn with<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    DOCK.with(|d| d.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// La pantalla del Dock (la de la barra, o la elegida en Configuración).
fn primary() -> RECT { crate::pantallas::dock().rc }

/// Lleva el Dock a su pantalla (se cierra y se vuelve a abrir allí).
pub fn pantalla_cambiada() {
    if hwnd().is_some() { close(); }
    if active(&opts()) { open(); }
}

/// Tras conectar o desconectar pantallas: si el Dock ya no está en la suya, se lleva.
pub fn revisar_pantalla() {
    let Some(h) = hwnd() else { return };
    let hm = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    if hm.0 as isize != crate::pantallas::dock().hm { pantalla_cambiada(); }
}

/// Anclas de la demostración (apps que trae cualquier Windows 11, sin nada personal).
pub(super) fn demo_pins() -> Vec<Target> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut v = vec![Target::Path(format!("{win}\\explorer.exe")), Target::Path("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe".into())];
    for a in [shell::TERMINAL_AUMID, "Microsoft.WindowsStore_8wekyb3d8bbwe!App", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", shell::SETTINGS_AUMID] {
        v.push(Target::App(a.into()));
    }
    v.into_iter().filter(shell::exists).collect()
}

fn initial_pins() -> Vec<Target> {
    if sys::demo() { return demo_pins(); }
    let v = shell::taskbar_pins();
    if v.is_empty() { shell::defaults() } else { v }
}

impl Item {
    /// Si es una carpeta anclada, su ruta.
    fn folder(&self) -> Option<String> {
        match (&self.kind, &self.target) { (Kind::Pin, Some(Target::Path(p))) if std::path::Path::new(p).is_dir() => Some(p.clone()), _ => None }
    }

    /// Separador (true) o espacio (false) puesto a mano; None si es una app, archivo o carpeta.
    fn deco(&self) -> Option<bool> { self.target.as_ref().and_then(model::deco) }
    fn pinned(t: Target) -> Item {
        if let Some(sep) = model::deco(&t) {
            let name = i18n::t(if sep { "Separador" } else { "Espacio" }).to_string();
            return Item { key: t.key(), kind: Kind::Pin, id: Ident::default(), name, src: String::new(), src2: None, target: Some(t), wins: Vec::new(), appear: 0.0, appear_v: 0.0, leaving: false, launch: None, hops: None, called: None, badge: 0, press: 0.0, well: 0.0, an: Anim::default() };
        }
        let id = shell::ident(&t);
        // Un acceso directo: el icono del propio acceso; y si no, el de su ejecutable
        let src2 = id.exe.clone();
        Item { key: t.key(), kind: Kind::Pin, id, name: shell::name_of(&t), src: t.parsing(), src2, target: Some(t), wins: Vec::new(), appear: 0.0, appear_v: 0.0, leaving: false, launch: None, hops: None, called: None, badge: 0, press: 0.0, well: 0.0, an: Anim::default() }
    }
    fn trash() -> Item {
        Item { key: "papelera".into(), kind: Kind::Trash, target: None, id: Ident::default(), name: i18n::t("Papelera").into(), src: shell::TRASH.into(), src2: None,
            wins: Vec::new(), appear: 0.0, appear_v: 0.0, leaving: false, launch: None, hops: None, called: None, badge: 0, press: 0.0, well: 0.0, an: Anim::default() }
    }
    /// El Launchpad (todas las apps): va el primero y su icono lo pinta Glassbar (`launchpad::icono`).
    fn launchpad() -> Item {
        Item { key: "launchpad".into(), kind: Kind::Launchpad, target: None, id: Ident::default(), name: i18n::t("Launchpad").into(), src: String::new(), src2: None,
            wins: Vec::new(), appear: 0.0, appear_v: 0.0, leaving: false, launch: None, hops: None, called: None, badge: 0, press: 0.0, well: 0.0, an: Anim::default() }
    }
    fn dot(&self, fg: isize) -> Dot {
        if self.wins.iter().any(|w| w.hwnd == fg) { Dot::Front }
        else if !self.wins.is_empty() { Dot::Open }
        else if self.launch.is_some() { Dot::Launching }
        else { Dot::None }
    }
}

impl Dock {
    fn s(&self) -> f32 { scale_of(self.hwnd) }
    /// Paso entre las coordenadas del Dock (colocado como si estuviera abajo) y las de su ventana.
    fn view(&self) -> model::View { model::View { edge: self.opts.edge, w: (self.rect.right - self.rect.left) as f32 / self.s() } }
    /// Punto de pantalla (píxeles) en coordenadas del Dock.
    fn to_log_f(&self, x: f32, y: f32) -> (f32, f32) { to_log_in(self.rect, self.s(), self.opts.edge, x, y) }
    fn to_log(&self, pt: POINT) -> (f32, f32) { self.to_log_f(pt.x as f32, pt.y as f32) }
    /// Punto del Dock en pantalla (píxeles).
    fn to_scr(&self, x: f32, y: f32) -> POINT {
        let s = self.s();
        let (a, b) = self.view().pt(x, y);
        POINT { x: self.rect.left + (a * s).round() as i32, y: self.rect.top + (b * s).round() as i32 }
    }
    /// Rectángulo del Dock en pantalla (píxeles).
    fn rect_scr(&self, r: D2D_RECT_F) -> RECT {
        let s = self.s();
        let q = self.view().rect([r.left, r.top, r.right, r.bottom]);
        RECT { left: self.rect.left + (q[0] * s) as i32, top: self.rect.top + (q[1] * s) as i32, right: self.rect.left + (q[2] * s) as i32, bottom: self.rect.top + (q[3] * s) as i32 }
    }
    /// Centro de la fila a lo largo del borde (píxeles de pantalla) según la alineación. `half`: media
    /// placa en DIP.
    fn along(&self, half: f32) -> i32 {
        let mon = primary();
        let (lo, hi) = if self.opts.edge.vertical() { (mon.top, mon.bottom) } else { (mon.left, mon.right) };
        let s = self.s();
        let (h, m) = ((half * s).round() as i32, (ALIGN_MARGIN * s).round() as i32);
        match self.opts.align { 1 => (lo + m + h).min((lo + hi) / 2), 2 => (hi - m - h).max((lo + hi) / 2), _ => (lo + hi) / 2 }
    }

    /// ¿Está ese punto sobre un separador? (arrastrándolo se cambia el tamaño, como en macOS)
    fn sep_at(&self, pt: POINT) -> bool {
        let (x, y) = self.to_log(pt);
        let (m, slab, placed, _) = self.layout();
        if y < slab.top || y > slab.bottom { return false; }
        placed.iter().any(|p| {
            let sep = match p.of { Of::Sep => true, Of::Item(i) => self.items[i].deco() == Some(true), Of::Gap => false };
            sep && (x - (p.left + p.width / 2.0)).abs() <= m.sep / 2.0 + 2.0
        })
    }

    /// Dónde queda la placa a la vista (píxeles de pantalla), aunque ahora esté escondida.
    fn rest_slab_scr(&self) -> RECT {
        let s = self.s();
        let m = self.metrics_full();
        let half = self.half_slab(true);
        let c = self.along(half);
        let (h, band) = ((half * s).round() as i32, ((m.h + 2.0 * MARGIN) * s).round() as i32);
        match self.opts.edge {
            Edge::Bottom => RECT { left: c - h, right: c + h, top: self.floor - band, bottom: self.floor },
            Edge::Left => RECT { left: self.floor, right: self.floor + band, top: c - h, bottom: c + h },
            Edge::Right => RECT { left: self.floor - band, right: self.floor, top: c - h, bottom: c + h },
        }
    }

    /// Media placa (DIP) con lo que se ve ahora o con todo ya aparecido.
    fn half_slab(&self, full: bool) -> f32 {
        let m = if full { self.metrics_full() } else { self.metrics() };
        let slots: Vec<Slot> = self.cells(full).iter().map(|c| c.0).collect();
        model::rest(&slots, &m).1 / 2.0 + m.pad
    }

    /// Centro de la fila y línea del borde de la pantalla, en coordenadas del Dock.
    fn axis(&self) -> (f32, f32) {
        let c = if self.opts.align == 0 { 0 } else { self.along(self.half_slab(false)) };
        let mon = primary();
        if self.opts.edge.vertical() { self.to_log_f(self.floor as f32, if c != 0 { c as f32 } else { (mon.top + mon.bottom) as f32 / 2.0 }) }
        else { self.to_log_f(if c != 0 { c as f32 } else { (mon.left + mon.right) as f32 / 2.0 }, self.floor as f32) }
    }    fn index(&self, key: &str) -> Option<usize> { self.items.iter().position(|it| it.key == key && !it.leaving) }
    /// Medidas de este momento (las de la fila que se ve, con lo que llega y se va a medias).
    fn metrics(&self) -> Metrics { Metrics::of(self.icon_at(false)) }
    /// Medidas con todo ya aparecido (la ventana, su zona y los iconos de la GPU).
    fn metrics_full(&self) -> Metrics { Metrics::of(self.icon_at(true)) }
    /// Lado del icono: el elegido o, si con él la placa no cabe en la pantalla, el que quepa.
    fn icon_at(&self, full: bool) -> f32 {
        let slots: Vec<Slot> = self.cells(full).iter().map(|c| c.0).collect();
        let mon = primary();
        // (a un lado, lo que da de sí es el alto del área de trabajo: la barra de menús ya se ha quedado lo suyo)
        let len = if self.opts.edge.vertical() { let wa = crate::pantallas::dock().work(); if wa.bottom > wa.top { wa.bottom - wa.top } else { mon.bottom - mon.top } } else { mon.right - mon.left };
        model::fit_icon(self.opts.icon(), &slots, len as f32 / self.s() - 2.0 * SIDE)
    }
    fn mag_on(&self) -> bool { self.opts.magnify && !crate::deskv3::reduced() }
    /// Ampliación de este momento (cuánto crece el icono de debajo del ratón).
    fn amount(&self) -> f32 { if self.mag_on() { self.mag_k() * self.mag.x.max(0.0) } else { 0.0 } }
    /// Lo que crece el icono bajo el ratón (lo elegido en Configuración).
    fn mag_k(&self) -> f32 { model::MAG_SIZES[(self.opts.mag_size as usize).min(2)] }
    /// Segundos del reloj de las animaciones.
    fn now(&self) -> f32 { self.t as f32 }
    /// ¿Hay algún icono saltando?
    fn bouncing(&self) -> bool { let now = self.now(); self.items.iter().any(|it| it.hops.is_some_and(|h| h.height(now).is_some())) }
    /// ¿Hay algún icono saltando porque su app pide atención?
    fn calling(&self) -> bool { let now = self.now(); self.items.iter().any(|it| it.hops.is_some_and(|h| h.attention && h.height(now).is_some())) }

    /// Rectángulo (píxeles de pantalla) del icono que tiene esa ventana, tal como se ve ahora.
    fn icon_rect_of(&self, hwnd: isize) -> Option<RECT> {
        let i = self.items.iter().position(|it| !it.leaving && it.wins.iter().any(|w| w.hwnd == hwnd))?;
        let (m, _, placed, base) = self.layout();
        let p = placed.iter().find(|p| p.of == Of::Item(i))?;
        let size = (m.icon * p.scale * p.appear.clamp(0.0, 1.0)).max(1.0);
        let cx = p.left + p.width / 2.0;
        Some(self.rect_scr(D2D_RECT_F { left: cx - size / 2.0, top: base - size, right: cx + size / 2.0, bottom: base }))
    }

    /// Una ventana parpadea pidiendo atención (FlashWindow): su icono salta hasta que se le hace caso.
    fn attention(&mut self, hwnd: isize) {
        if crate::deskv3::reduced() || hwnd == 0 || hwnd == self.fg { return; }
        let find = |d: &Dock| d.items.iter().position(|it| !it.leaving && it.wins.iter().any(|w| w.hwnd == hwnd));
        let i = match find(self) { Some(i) => Some(i), None => { self.refresh(); find(self) } };
        let Some(i) = i else { return };
        let now = self.now();
        let it = &mut self.items[i];
        // Windows avisa una vez por parpadeo (~1 por segundo, y sin parar hasta que se le hace caso): todo
        // eso es la misma llamada y salta solo al empezar. Antes, al acabar los 3 saltos, el parpadeo
        // siguiente los empezaba otra vez y el icono no dejaba de saltar (ni, escondido, de salir el Dock).
        let since = it.called.map(|t| t.elapsed().as_secs_f32());
        it.called = Some(Instant::now());
        if !model::new_call(since) { return; }
        it.hops = Some(model::Hops::attention(now));
        self.expanded = true;
        // Escondido (ocultación automática): sale mientras salta, como la barra de tareas de Windows cuando
        // un botón parpadea; si no, el aviso se perdía debajo del borde. Se vuelve a ir solo (`peek`).
        if self.opts.hides() && !self.show_to && !crate::fullscreen() { self.show_to = true; self.hide_at = None; }
    }
    /// Lo anclado (en su orden), sin lo que se está yendo.
    fn pinned(&self) -> Vec<usize> { (0..self.items.len()).filter(|&i| self.items[i].kind == Kind::Pin && !self.items[i].leaving).collect() }

    /// Casilla de un elemento: la de un icono o, si es un separador puesto a mano, la de un separador.
    fn slot_of(&self, i: usize, a: f32) -> Slot { if self.items[i].deco() == Some(true) { Slot::Sep(a) } else { Slot::Icon(a) } }

    /// Casillas de la fila. `full`: todo ya aparecido (para medir el tamaño de la ventana).
    fn cells(&self, full: bool) -> Vec<(Slot, Of)> {
        let a = |it: &Item| if full { 1.0 } else { it.appear };
        let mut v: Vec<(Slot, Of)> = Vec::new();
        let drag = if full { None } else { self.drag.as_ref() };
        // El Launchpad, el primero (como en macOS); va al final de la lista de elementos para no mover lo anclado
        if let Some(l) = (0..self.items.len()).find(|&i| self.items[i].kind == Kind::Launchpad) { v.push((Slot::Icon(a(&self.items[l])), Of::Item(l))); }
        let mut pins: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].kind == Kind::Pin).collect();
        if let Some(d) = drag {
            pins.retain(|&i| i != d.item);
            let live: Vec<usize> = pins.iter().copied().filter(|&i| !self.items[i].leaving).collect();
            let pos = |to: usize| live.get(to).and_then(|x| pins.iter().position(|p| p == x)).unwrap_or(pins.len());
            // El hueco de cada sitio, lo abierto que esté: el nuevo se abre mientras los de antes se cierran
            let at: Vec<(usize, f32)> = d.gaps.iter().enumerate().filter(|(_, g)| g.x > 0.0005).map(|(k, g)| (pos(k), g.x.clamp(0.0, 1.0))).collect();
            let gaps = |k: usize, v: &mut Vec<(Slot, Of)>| {
                for &(p, a) in &at { if p == k { v.push((Slot::Icon(a), Of::Gap)); } }
            };
            for (k, &i) in pins.iter().enumerate() {
                gaps(k, &mut v);
                v.push((self.slot_of(i, a(&self.items[i])), Of::Item(i)));
            }
            gaps(pins.len(), &mut v);
        } else {
            for &i in &pins { v.push((self.slot_of(i, a(&self.items[i])), Of::Item(i))); }
        }
        let run: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].kind == Kind::Run).collect();
        if !run.is_empty() {
            let sa = run.iter().map(|&i| a(&self.items[i])).fold(0.0, f32::max);
            if !v.is_empty() { v.push((Slot::Sep(sa), Of::Sep)); }
            for &i in &run { v.push((Slot::Icon(a(&self.items[i])), Of::Item(i))); }
        }
        let rec: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].kind == Kind::Recent).collect();
        if !rec.is_empty() {
            let sa = rec.iter().map(|&i| a(&self.items[i])).fold(0.0, f32::max);
            if !v.is_empty() { v.push((Slot::Sep(sa), Of::Sep)); }
            for &i in &rec { v.push((Slot::Icon(a(&self.items[i])), Of::Item(i))); }
        }
        if let Some(t) = (0..self.items.len()).find(|&i| self.items[i].kind == Kind::Trash) {
            if !v.is_empty() { v.push((Slot::Sep(a(&self.items[t])), Of::Sep)); }
            v.push((Slot::Icon(a(&self.items[t])), Of::Item(t)));
        }
        v
    }

    /// Rectángulo de la ventana (píxeles de pantalla): la placa y su sombra con sitio para la ampliación,
    /// el nombre y los saltos. Es siempre el mismo (solo cambia si cambian los elementos): si creciera y
    /// encogiera con el ratón, cada cambio de tamaño se veía como un parpadeo. Lo que sobra no estorba:
    /// en reposo la ventana solo recibe el ratón en la placa (`zone`).
    fn want_rect(&self) -> RECT {
        let s = self.s();
        let m = self.metrics_full();
        let slots: Vec<Slot> = self.cells(true).iter().map(|c| c.0).collect();
        let (_, total) = model::rest(&slots, &m);
        let mag = if self.mag_on() { m.icon * self.mag_k() } else { 0.0 };
        let ex = mag * 1.7 + 70.0;
        let up = (mag + TIP_ROOM).max(m.icon * model::ATTENTION_HOP.1 + 8.0);
        let half = total / 2.0 + m.pad + SIDE + ex;
        let mon = primary();
        let hw = (half * s).ceil() as i32;
        let c = self.along(total / 2.0 + m.pad);
        let deep = ((m.h + MARGIN + SIDE + up) * s).ceil() as i32;
        match self.opts.edge {
            Edge::Bottom => { let cx = c; RECT { left: (cx - hw).max(mon.left), right: (cx + hw).min(mon.right), top: self.floor - deep, bottom: self.floor } }
            // A un lado, el nombre sale al costado del icono: hace falta sitio para el más largo
            e => {
                let cy = c;
                let deep = deep + (TIP_SIDE * s).ceil() as i32;
                let (top, bottom) = ((cy - hw).max(mon.top), (cy + hw).min(mon.bottom));
                if e == Edge::Left { RECT { left: self.floor, right: self.floor + deep, top, bottom } } else { RECT { left: self.floor - deep, right: self.floor, top, bottom } }
            }
        }
    }

    /// Colocación de este momento (DIP de la ventana). Para pintar se usa la x suavizada del ratón;
    /// para acertar con el clic se usa la real (ver `hit`).
    fn layout(&self) -> (Metrics, D2D_RECT_F, Vec<Placed>, f32) { self.layout_with(self.mag_x) }

    fn layout_with(&self, mx: Option<f32>) -> (Metrics, D2D_RECT_F, Vec<Placed>, f32) { self.layout_full(mx, self.amount()) }

    fn layout_full(&self, mx: Option<f32>, amount: f32) -> (Metrics, D2D_RECT_F, Vec<Placed>, f32) {
        let s = self.s();
        let _ = s;
        let m = self.metrics();
        let (cx, floor) = self.axis();
        let k = self.shown.x.clamp(0.0, 1.0);
        let slide = (1.0 - k) * (m.h + MARGIN + 6.0);
        let (slab, placed, base) = place(&self.cells(false), &m, cx, floor, slide, mx, amount);
        (m, slab, placed, base)
    }

    /// Ratón en DIP de la ventana.
    fn mouse_dip(&self) -> Option<(f32, f32)> {
        self.mouse.map(|p| self.to_log(p))
    }

    /// ¿Está ese punto de pantalla sobre el Dock (la placa o los iconos ampliados)?
    fn over_pt(&self, pt: POINT) -> bool {
        let (x, y) = self.to_log(pt);
        let (m, slab, _, _) = self.layout();
        let top = slab.top - m.icon * self.amount() - 6.0;
        x >= slab.left - 3.0 && x <= slab.right + 3.0 && y >= top && y <= slab.bottom + MARGIN + 1.0
    }

    /// ¿Está el ratón sobre el Dock (la placa o los iconos ampliados)?
    fn over(&self) -> bool { self.mouse.map(|p| self.over_pt(p)).unwrap_or(false) }

    /// Elemento bajo un punto de pantalla (lo usa también el arrastre OLE).
    fn hit_pt(&self, pt: POINT) -> Option<usize> {
        let (x, y) = self.to_log(pt);
        let (m, slab, placed, base) = self.layout_with(Some(x));
        if y > slab.bottom + MARGIN + 1.0 { return None; }
        placed.iter().find_map(|p| match p.of {
            Of::Item(i) if x >= p.left && x < p.left + p.width && y >= base - m.icon * p.scale - m.pad_y => Some(i),
            _ => None,
        })
    }

    /// Elemento bajo el ratón.
    fn hit(&self) -> Option<usize> { self.mouse.and_then(|p| self.hit_pt(p)) }

    /// Zona de la ventana que recibe el ratón (píxeles de su área): en reposo, la placa con su sombra
    /// (lo mismo que medía la ventana antes); con el ratón encima, ampliando, saltando o con la vista
    /// previa abierta, toda.
    fn hit_zone(&self) -> Option<RECT> {
        if self.expanded || self.drag.is_some() || self.drop.is_some() || self.busy || preview::showing() { return None; }
        let s = self.s();
        let m = self.metrics_full();
        let (cx, floor) = self.axis();
        let (slab, _, _) = place(&self.cells(true), &m, cx, floor, 0.0, None, 0.0);
        let px = |v: f32| (v * s).round() as i32;
        let (w, h) = (self.rect.right - self.rect.left, self.rect.bottom - self.rect.top);
        // (hasta el borde de la pantalla)
        let q = self.view().rect([slab.left - SIDE, slab.top - SIDE, slab.right + SIDE, floor]);
        Some(RECT { left: px(q[0]).max(0), top: px(q[1]).max(0), right: px(q[2]).min(w), bottom: px(q[3]).min(h) })
    }

    /// La vista previa de las ventanas del elemento `i` (si es una app con ventanas): dónde va y qué lleva.
    fn pv_info(&self, i: usize) -> Option<preview::Info> {
        let it = self.items.get(i)?;
        if it.leaving || it.kind == Kind::Trash || it.wins.is_empty() || self.drag.is_some() || self.drop.is_some() || self.pressed.is_some() || self.busy { return None; }
        Some(preview::Info {
            key: it.key.clone(), wins: it.wins.clone(), icon: self.bmps.get(&it.key).map(|b| b.base.clone()),
            anchor: self.anchor_of(i)?, s: self.s(), light: self.light, fg: self.fg, clear: self.opts.clear,
        })
    }

    /// Dónde va la tarjeta del elemento `i` (píxeles de pantalla): centrada sobre su icono tal como está
    /// ahora y encima de él tal como queda ampliado del todo (así no sube y baja mientras la ampliación
    /// entra o sale).
    fn anchor_of(&self, i: usize) -> Option<(i32, i32)> {
        let (m, _, placed, base) = self.layout();
        let p = placed.iter().find(|p| p.of == Of::Item(i))?;
        let top = base - m.icon * (1.0 + if self.mag_on() { self.mag_k() } else { 0.0 }) - preview::LIFT;
        let a = self.to_scr(p.left + p.width / 2.0, top);
        Some((a.x, a.y))
    }

    /// Lo que la tarjeta toma del Dock en cada fotograma: el sitio de su icono, el tema y el estilo.
    fn preview_look(&self) -> preview::Look {
        let anchor = preview::shown_key().and_then(|k| self.index(&k)).and_then(|i| self.anchor_of(i));
        preview::Look { anchor, light_k: self.light_k, clear_k: self.clear_k, fg: self.fg }
    }

    // ---------------------------------------------------------------- arrastrar archivos (OLE)
    /// Qué pasaría al soltar sobre el elemento `i`.
    fn drop_at(&self, i: Option<usize>) -> model::DropAt {
        let Some(it) = i.and_then(|i| self.items.get(i)) else { return model::DropAt::Nothing };
        if it.leaving { return model::DropAt::Nothing; }
        match it.kind {
            Kind::Trash => model::DropAt::Trash,
            _ if it.target.is_some() || it.id.exe.is_some() || it.id.aumid.is_some() => model::DropAt::Open,
            _ => model::DropAt::Nothing,
        }
    }

    // ---------------------------------------------------------------- ventanas y apps
    fn refresh(&mut self) {
        let wins = shell::snapshot(&mut self.wc);
        self.fg = shell::foreground();
        self.light = popup::light_theme();
        // Cambió el idioma de Glassbar: los nombres que dependen de él (la Papelera, el Explorador) se
        // vuelven a poner; si no, la cápsula seguía en el idioma de antes hasta reiniciar
        let en = i18n::en();
        if en != self.en {
            self.en = en;
            self.names.clear();
            for it in &mut self.items {
                match it.kind {
                    Kind::Trash => it.name = i18n::t("Papelera").into(),
                    Kind::Launchpad => it.name = i18n::t("Launchpad").into(),
                    Kind::Recent => {}
                    Kind::Pin => if let Some(t) = &it.target { it.name = shell::name_of(t); },
                    Kind::Run => if it.id.aumid.is_none() { if let Some(e) = &it.id.exe { it.name = shell::exe_name(e); } },
                }
            }
        }
        let pinned = self.pinned();
        let ids: Vec<Ident> = pinned.iter().map(|&i| self.items[i].id.clone()).collect();
        let (mine, others) = model::assign(&ids, &wins, &self.seen);
        for (k, &i) in pinned.iter().enumerate() {
            let it = &mut self.items[i];
            it.wins = mine[k].iter().map(|&j| wins[j].clone()).collect();
            if !it.wins.is_empty() { it.launch = None; }
            if it.launch.is_some_and(|t| t.elapsed() > Duration::from_secs(12)) { it.launch = None; }
        }
        // Las apps abiertas que no están ancladas
        let mut groups = if self.opts.running { others } else { Vec::new() };
        // Sin agrupar: un icono por ventana (su clave lleva la ventana detrás de la de la app)
        if !self.opts.group {
            let mut v = Vec::new();
            for (k, idx) in groups { for j in idx { v.push((format!("{k}\u{1}{}", wins[j].hwnd), vec![j])); } }
            groups = v;
        }
        let mut closed = Vec::new();
        for it in self.items.iter_mut().filter(|it| it.kind == Kind::Run) {
            match groups.iter().find(|g| g.0 == it.key) {
                Some(g) => { it.wins = g.1.iter().map(|&j| wins[j].clone()).collect(); it.leaving = false; }
                None => {
                    // Se cerró: pasa a las recientes
                    if !it.leaving { if let Some(w) = it.wins.first() { closed.push((w.exe.clone(), w.aumid.clone())); } }
                    it.wins.clear(); it.leaving = true;
                }
            }
        }
        if self.opts.recent {
            for (exe, aumid) in closed {
                let Some(t) = shell::pin_target(&exe, aumid.as_deref()) else { continue };
                self.recent.retain(|r| r.0.key() != t.key());
                let id = shell::ident(&t);
                self.recent.insert(0, (t, id));
                self.recent.truncate(3);
            }
        } else { self.recent.clear(); }
        // Las ancladas que se están yendo pierden sus ventanas (ya no son suyas)
        for it in self.items.iter_mut().filter(|it| it.kind == Kind::Pin && it.leaving) { it.wins.clear(); }
        for (key, idx) in &groups {
            if self.items.iter().any(|it| it.kind == Kind::Run && it.key == *key) { continue; }
            let w = &wins[idx[0]];
            let (src, src2) = match &w.aumid { Some(a) => (format!("shell:AppsFolder\\{a}"), (!w.exe.is_empty()).then(|| w.exe.clone())), None => (w.exe.clone(), None) };
            let name = match self.names.get(key) {
                // (una ventana suelta: su título)
                _ if key.contains('\u{1}') && !w.title.trim().is_empty() => crate::trunc(w.title.trim(), 40),
                Some(n) => n.clone(),
                None => {
                    let n = w.aumid.as_ref().and_then(|_| shell::display_name(&src))
                        .or_else(|| (!w.exe.is_empty()).then(|| shell::exe_name(&w.exe)))
                        .unwrap_or_else(|| crate::trunc(&w.title, 30));
                    if self.names.len() > 300 { self.names.clear(); }
                    self.names.insert(key.clone(), n.clone());
                    n
                }
            };
            let it = Item { key: key.clone(), kind: Kind::Run, target: None, id: Ident { exe: (!w.exe.is_empty()).then(|| w.exe.clone()), aumid: w.aumid.clone() },
                name, src, src2, wins: idx.iter().map(|&j| wins[j].clone()).collect(), appear: 0.0, appear_v: 0.0, leaving: false, launch: None, hops: None, called: None, badge: 0, press: 0.0, well: 0.0, an: Anim::default() };
            let at = self.items.iter().position(|x| x.kind == Kind::Trash).unwrap_or(self.items.len());
            self.items.insert(at, it);
            // (lo que apuntaba a la Papelera sigue en ella: si no, con el ratón quieto encima la cápsula
            // pasaba a decir el nombre de la app nueva, y un clic a medias o el destino de un archivo
            // arrastrado acababan en ella)
            let up = |v: &mut Option<usize>| *v = model::after_insert(*v, at);
            up(&mut self.hover); up(&mut self.tip_at); up(&mut self.pressed);
            if let Some(dr) = &mut self.drop { up(&mut dr.at); }
            if let Some(dg) = &mut self.drag { dg.item = model::after_insert(Some(dg.item), at).unwrap_or(dg.item); }
        }
        self.seen = groups.iter().map(|g| g.0.clone()).collect();
        // Las recientes que no están ancladas ni otra vez abiertas
        let want: Vec<(Target, Ident)> = self.recent.iter().filter(|(t, id)| !self.pins.iter().any(|p| p.key() == t.key()) && !wins.iter().any(|w| model::matches(id, w))).cloned().collect();
        for it in self.items.iter_mut().filter(|it| it.kind == Kind::Recent) {
            if !want.iter().any(|(t, _)| format!("r:{}", t.key()) == it.key) { it.leaving = true; }
        }
        for (t, _) in want.iter().rev() {
            let k = format!("r:{}", t.key());
            if let Some(it) = self.items.iter_mut().find(|it| it.key == k) { it.leaving = false; continue; }
            let mut it = Item::pinned(t.clone());
            it.kind = Kind::Recent;
            it.key = k;
            let at = self.items.iter().position(|x| x.kind == Kind::Trash).unwrap_or(self.items.len());
            self.items.insert(at, it);
            let up = |v: &mut Option<usize>| *v = model::after_insert(*v, at);
            up(&mut self.hover); up(&mut self.tip_at); up(&mut self.pressed);
            if let Some(dr) = &mut self.drop { up(&mut dr.at); }
            if let Some(dg) = &mut self.drag { dg.item = model::after_insert(Some(dg.item), at).unwrap_or(dg.item); }
        }
        // Saltos: al abrir, hasta que sale su ventana; pidiendo atención, hasta que pasa al frente
        let (now, fg) = (self.now(), self.fg);
        for it in &mut self.items {
            // (se le hizo caso: el próximo parpadeo ya es otra llamada)
            if it.called.is_some() && it.wins.iter().any(|w| w.hwnd == fg) { it.called = None; }
            let Some(h) = &mut it.hops else { continue };
            let done = if h.attention { it.wins.iter().any(|w| w.hwnd == fg) || it.wins.is_empty() } else { !it.wins.is_empty() || it.launch.is_none() };
            if done { h.land(now); }
            if h.height(now).is_none() { it.hops = None; }
        }
        // La Papelera
        match self.items.iter_mut().find(|it| it.kind == Kind::Trash) {
            Some(t) => t.leaving = !self.opts.trash,
            None if self.opts.trash => self.items.push(Item::trash()),
            None => {}
        }
        // El Launchpad
        match self.items.iter_mut().find(|it| it.kind == Kind::Launchpad) {
            Some(l) => l.leaving = !self.opts.launchpad,
            None if self.opts.launchpad => self.items.push(Item::launchpad()),
            None => {}
        }
        self.badges();
        // ¿Hay una ventana detrás del Dock? (entonces el cristal no finge el fondo)
        if unsafe { IsWindowVisible(self.hwnd).as_bool() } {
            let (_, slab, _, _) = self.layout();
            let r = self.rect_scr(slab);
            self.covered = shell::covered(r);
        }
    }

    /// Lo que se ve del Dock, para repintar solo si cambia: elementos, sus puntos y avisos, el tema, si hay
    /// una ventana detrás y, cada 20 s, el icono de la Papelera (cambia al llenarse o vaciarse).
    fn look(&self) -> (Vec<(String, bool, Dot, u32)>, bool, bool, bool) {
        let items = self.items.iter().map(|it| (it.key.clone(), it.leaving, it.dot(self.fg), it.badge)).collect();
        (items, self.light, self.covered, self.opts.trash && self.trash_at.elapsed() > Duration::from_secs(20))
    }

    fn badges(&mut self) {
        for it in &mut self.items { it.badge = if it.kind == Kind::Trash { 0 } else { model::badge(&it.id, &self.notes) }; }
    }

    /// Avance de las animaciones (`dt`: el paso del fotograma, del reloj del refresco). true mientras algo
    /// se mueve.
    fn step(&mut self, dt: f32) -> bool {
        use model::springs::{BADGE_IN, BADGE_OUT, BUMP, LAND, LIFT, SLIDE};
        let mut moving = false;
        let reduced = crate::deskv3::reduced();
        self.t += dt as f64;
        if prueba() { self.rehearse(); }
        // El ratón llega a saltos de píxel: se filtra la x con un paso bajo para que el centro de la
        // ampliación no vibre. Se conserva al salir para que el zoom baje alrededor del último punto.
        // (hasta que alcanza al ratón hay que seguir pintando: si no, se quedaba a medio camino al pararse;
        // y si la ola no se ve, se pone ya donde está el ratón en vez de venir barriendo desde donde estuvo)
        if let Some(pt) = self.mouse {
            let x = self.to_log(pt).0;
            let a = 1.0 - (-dt / 0.06f32).exp();
            let v = match self.mag_x {
                Some(v) if !reduced && self.mag.x > 0.02 => v + (x - v) * a,
                _ => x,
            };
            let v = if (x - v).abs() < 0.05 { x } else { moving = true; v };
            self.mag_x = Some(v);
        }
        let drop_at = self.drop.as_ref().and_then(|d| d.at).filter(|&i| self.drop_at(Some(i)) != model::DropAt::Nothing);
        let pressed = if self.drag.is_none() { self.pressed } else { None };
        let (now, fg) = (self.now(), self.fg);
        for (i, it) in self.items.iter_mut().enumerate() {
            // Llegar o irse: el hueco se abre (o se cierra) y el icono crece (o se encoge) a la vez
            let to = if it.leaving { 0.0 } else { 1.0 };
            if reduced { it.appear = to; it.appear_v = 0.0; } else {
                let mut sp = model::Spring { x: it.appear, v: it.appear_v };
                moving |= sp.step(to, dt, APPEAR_SPRING.0, APPEAR_SPRING.1);
                (it.appear, it.appear_v) = (sp.x.max(0.0), sp.v);
            }
            // Al pulsar: se oscurece enseguida y se aclara algo más despacio al soltar
            let down = pressed == Some(i);
            moving |= model::approach(&mut it.press, if down { 1.0 } else { 0.0 }, dt, if down { 0.025 } else { 0.09 });
            // Destino de los archivos arrastrados: el resalte entra rápido y se va algo más despacio
            let tgt = drop_at == Some(i);
            if reduced { it.well = if tgt { 1.0 } else { 0.0 }; } else { moving |= model::approach(&mut it.well, if tgt { 1.0 } else { 0.0 }, dt, if tgt { 0.04 } else { 0.08 }); }
            if reduced { it.hops = None; }
            match it.hops { Some(h) if h.height(now).is_some() => moving = true, Some(_) => it.hops = None, None => {} }
            // El punto de app abierta: se enciende al abrirse (o al arrancar) y se apaga al cerrarse
            let dot = if it.dot(fg) != Dot::None { 1.0 } else { 0.0 };
            if reduced { it.an.dot = dot; } else { moving |= model::approach(&mut it.an.dot, dot, dt, if dot > 0.0 { 0.10 } else { 0.14 }); }
            // El aviso: sale creciendo con un pelín de rebote, late si cambia el número y se va encogiéndose
            if it.badge > 0 {
                if it.an.badge_n > 0 && it.an.badge_n != it.badge && it.an.badge.x > 0.5 && !reduced { it.an.badge.v += 2.2; }
                it.an.badge_n = it.badge;
            }
            let bt = if it.badge > 0 { 1.0 } else { 0.0 };
            if reduced { it.an.badge = model::Spring::at(bt); } else {
                let sp = if bt > 0.0 { BADGE_IN } else { BADGE_OUT };
                moving |= it.an.badge.step(bt, dt, sp.0, sp.1);
            }
            if it.badge == 0 && it.an.badge.x <= 0.0 { it.an.badge.x = 0.0; it.an.badge_n = 0; }
            // El latido al soltar archivos y la vuelta a su sitio tras arrastrarlo
            for (sp, p) in [(&mut it.an.bump, BUMP), (&mut it.an.fx, LAND), (&mut it.an.fy, LAND), (&mut it.an.fs, LAND)] {
                if reduced { *sp = model::Spring::at(0.0); } else { moving |= sp.step(0.0, dt, p.0, p.1); }
            }
        }
        if self.drag.is_some() {
            let n = self.pinned().len();
            if let Some(d) = &mut self.drag {
                // (sitios: entre los anclados que quedan sin el que se lleva, más el del final)
                moving |= model::step_gaps(&mut d.gaps, n, d.to, dt, reduced);
                if reduced { d.lift = model::Spring::at(1.0); } else { moving |= d.lift.step(1.0, dt, LIFT.0, LIFT.1); }
            }
        }
        // Lo que ya se fue del todo, fuera (con cuidado de los índices que apuntan a la lista)
        while let Some(i) = self.items.iter().position(|it| it.leaving && it.appear <= 0.002 && it.appear_v.abs() < 0.05) {
            self.items.remove(i);
            let fix = |v: &mut Option<usize>| *v = model::after_remove(*v, i);
            fix(&mut self.hover); fix(&mut self.tip_at); fix(&mut self.pressed);
            // (y el destino de los archivos que se arrastran: si no, el resalte y su ventana pasaban a otra app)
            if let Some(dr) = &mut self.drop { fix(&mut dr.at); }
            if let Some(d) = &mut self.drag { if d.item == i { self.drag = None; } else if d.item > i { d.item -= 1; } }
        }
        let over = self.over();
        // (con el menú abierto se queda como estaba: el menú sale pegado al icono ampliado y, si el Dock
        // encogiera, quedaría flotando lejos de él)
        let mag_to = if over && self.mag_on() && self.drag.is_none() { 1.0 } else { 0.0 };
        let (resp, damp) = if mag_to > 0.0 { MAG_SPRING } else { MAG_OUT_SPRING };
        moving |= self.mag.step(mag_to, dt, resp, damp);
        // La cápsula del nombre (con la vista previa abierta el título ya está en ella: el nombre se va)
        let tip_on = self.hover.is_some() && self.drag.is_none() && !self.busy && self.pressed.is_none() && !preview::showing();
        if self.hover.is_some() && self.tip_at != self.hover { self.tip_at = self.hover; }
        let to = if tip_on { self.tip_target() } else { None };
        moving |= self.tip.update(to.as_ref().map(|(t, x, y)| (t.as_str(), *x, *y)), dt, reduced);
        // Ocultación automática: con muelle (darse la vuelta a medio camino no frena en seco)
        let show_to = if self.opts.hides() { if self.show_to { 1.0 } else { 0.0 } } else { 1.0 };
        if reduced { self.shown = model::Spring::at(show_to); } else { moving |= self.shown.step(show_to, dt, SLIDE.0, SLIDE.1); }
        // Tema y estilo: se funden al cambiar
        let (lt, ct) = (if self.light { 1.0 } else { 0.0 }, if self.opts.clear { 1.0 } else { 0.0 });
        if reduced { self.light_k = lt; self.clear_k = ct; } else {
            moving |= model::approach(&mut self.light_k, lt, dt, 0.12);
            moving |= model::approach(&mut self.clear_k, ct, dt, 0.12);
        }
        // Fuera el ratón y quieto todo: la ventana vuelve a recoger el ratón solo en la placa
        if self.expanded && self.mouse.is_none() && self.drag.is_none() && self.drop.is_none() && !self.busy && self.mag.x.abs() < 0.01 && self.tip.alpha < 0.01 && !self.bouncing()
            && self.items.iter().all(|it| it.well < 0.01 && !it.an.landing() && it.an.bump.x.abs() < 0.002) { self.expanded = false; }
        moving
    }

    /// Lo que dice la cápsula del nombre y dónde va (centro en x y borde de abajo, DIP): encima del icono
    /// de `tip_at`, tal como está ahora (ampliado y saltando). Con archivos encima, qué pasará al soltar.
    fn tip_target(&self) -> Option<(String, f32, f32)> {
        let i = self.tip_at?;
        let it = self.items.get(i)?;
        if it.deco().is_some() { return None; }
        let (m, _, placed, base) = self.layout();
        let p = placed.iter().find(|p| p.of == Of::Item(i))?;
        let size = m.icon * p.appear.clamp(0.0, 1.0) * p.scale;
        let hop = if crate::deskv3::reduced() { 0.0 } else { it.hops.and_then(|h| h.height(self.now())).unwrap_or(0.0) * m.icon };
        let dropping = self.drop.as_ref().and_then(|d| d.at) == Some(i);
        let text = match (dropping, self.drop_at(Some(i))) {
            (true, model::DropAt::Open) => i18n::tf("Abrir con {}", &[&it.name]),
            (true, model::DropAt::Trash) => i18n::t("Mover a la Papelera").to_string(),
            _ => it.name.clone(),
        };
        Some((text, p.left + p.width / 2.0, base - size - hop - 9.0))
    }

    /// Ensayo para medir (`MACBAR_DOCK_PRUEBA=1` con `MACBAR_DEMO=1`): un ratón de mentira barre la
    /// placa de lado a lado con la ampliación puesta y siempre hay un icono saltando, sin tocar el ratón
    /// de verdad. Así se mide el CPU animando en un escritorio aparte.
    fn rehearse(&mut self) {
        let t = self.now();
        let (_, slab, _, base) = self.layout();
        let s = self.s();
        let x = slab.left + (slab.right - slab.left) * (0.5 + 0.47 * (t * 0.8).sin());
        let _ = s;
        self.mouse = Some(self.to_scr(x, base - 20.0));
        self.expanded = true;
        self.hover = self.hit();
        let n = self.items.len();
        if n > 0 && !self.bouncing() {
            let i = (t / 4.0) as usize % n;
            self.items[i].hops = Some(model::Hops::attention(t));
        }
    }

    /// Saca e incorpora los iconos que falten (unos pocos por fotograma). true si quedan.
    fn ensure_icons(&mut self, rt: &ID2D1RenderTarget) -> bool {
        use windows::core::Interface;
        let dev = rt.cast::<ID2D1DeviceContext>().ok().and_then(|dc| unsafe { dc.GetDevice().ok() }).and_then(|d| d.cast::<windows::core::IUnknown>().ok());
        if dev != self.bmp_dev { self.bmps.clear(); self.bmp_dev = dev; }
        // La Papelera cambia de icono al llenarse o vaciarse
        if self.trash_at.elapsed() > Duration::from_secs(20) { self.bmps.remove("papelera"); self.trash_at = Instant::now(); }
        // Dos tamaños: el justo (en reposo se copia 1:1, nítido) y, con la ampliación, el de la ampliación
        // (al crecer se reduce desde él; agrandar el pequeño lo emborronaba)
        let s = self.s();
        // (al lado que tiene ahora: más pequeño si el Dock no cabía en la pantalla)
        let icon = self.icon_at(true);
        let px = (icon * s).round().clamp(16.0, 256.0) as u32;
        let big = self.mag_on().then(|| (icon * (1.0 + self.mag_k()) * s).ceil().clamp(16.0, 256.0) as u32);
        let mut done = 0;
        let mut left = false;
        let upload = |v: Vec<u8>, px: u32| unsafe {
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            rt.CreateBitmap(D2D_SIZE_U { width: px, height: px }, Some(v.as_ptr() as _), px * 4, &bp).ok()
        };
        for it in self.items.iter().filter(|it| it.deco().is_none()) {
            // (al cambiar de escala o de tamaño se piden otra vez, poco a poco: mientras, se ven los de antes)
            let fits = |b: &Icons| unsafe { b.base.GetPixelSize().width == px && big.map_or(b.big.is_none(), |bp| b.big.as_ref().is_some_and(|x| x.GetPixelSize().width == bp)) };
            if self.bmps.get(&it.key).is_some_and(fits) || self.missing.get(&it.key).is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { continue; }
            if done >= 3 { left = true; break; }
            done += 1;
            let get = |px: u32| if it.kind == Kind::Launchpad { upload(crate::launchpad::icono(px), px) } else { shell::icon(&it.src, px).or_else(|| it.src2.as_deref().and_then(|s| shell::icon(s, px))).and_then(|v| upload(v, px)) };
            match get(px) {
                Some(b) => { let big = big.and_then(get); self.bmps.insert(it.key.clone(), Icons { base: b, big }); self.missing.remove(&it.key); }
                None => { self.missing.insert(it.key.clone(), Instant::now()); }
            }
        }
        // Iconos de lo que ya no está, fuera (la memoria justa)
        let keys: Vec<String> = self.items.iter().map(|i| i.key.clone()).collect();
        self.bmps.retain(|k, _| keys.contains(k));
        left
    }

    fn scene(&self, m: Metrics, slab: D2D_RECT_F, placed: &[Placed], base: f32) -> Scene {
        let reduced = crate::deskv3::reduced();
        let now = self.now();
        let s = self.s();
        let mut tiles = Vec::new();
        let mut seps = Vec::new();
        // Quieto, cada icono cae en píxeles enteros (su imagen se copia 1:1, nítida); en marcha no se
        // redondea (iría a saltos). El paso de uno a otro es gradual: el ajuste al píxel entra a medida que
        // el movimiento se apaga, así no hay un salto de medio píxel al final de cada animación.
        let motion = self.items.iter().map(|it| (1.0 - it.appear).abs().max(if it.an.landing() { 1.0 } else { 0.0 }).max(it.an.bump.x.abs() * 20.0))
            .fold(self.mag.x.abs(), f32::max).max(if self.drag.is_some() { 1.0 } else { 0.0 });
        let settle = (1.0 - motion / 0.03).clamp(0.0, 1.0);
        let rest = if settle > 0.0 { self.layout_full(None, 0.0).2 } else { Vec::new() };
        let snap = |v: f32| (v * s).round() / s;
        let dy = (snap(base) - base) * settle;
        for (k, p) in placed.iter().enumerate() {
            match p.of {
                Of::Sep => {
                    // La línea de 1 px, centrada en su píxel al pararse (poco a poco, como los iconos)
                    let x = p.left + p.width / 2.0;
                    let dx = rest.get(k).filter(|r| r.of == p.of).map(|r| { let c = r.left + r.width / 2.0; snap(c) + 0.5 / s - c }).unwrap_or(0.0) * settle;
                    seps.push((x + dx, p.appear));
                }
                Of::Gap => {}
                Of::Item(i) => {
                    let it = &self.items[i];
                    if self.drag.as_ref().is_some_and(|d| d.item == i) { continue; }
                    // Separador o espacio puestos a mano: la línea o nada
                    if let Some(sep) = it.deco() {
                        if sep { seps.push((p.left + p.width / 2.0, p.appear)); }
                        continue;
                    }
                    let an = &it.an;
                    let size = m.icon * p.appear.clamp(0.0, 1.0) * p.scale * (1.0 + an.bump.x) * (1.0 + an.fs.x);
                    let cx = p.left + p.width / 2.0;
                    let dx = rest.get(k).filter(|r| r.of == p.of).map(|r| { let l = r.left + r.width / 2.0 - m.icon / 2.0; snap(l) - l }).unwrap_or(0.0) * settle;
                    // Saltos al abrir o pidiendo atención (sin ellos con «Reducir movimiento»)
                    let hop = if reduced { 0.0 } else { it.hops.and_then(|h| h.height(now)).unwrap_or(0.0) * m.icon };
                    tiles.push(Tile { cx: cx + an.fx.x + dx, bottom: base - hop + an.fy.x + dy, size, icon: self.bmps.get(&it.key).map(|b| b.pick(size * s)), letter: it.name.chars().next().unwrap_or('?'),
                        dot_a: if self.opts.dots { an.dot } else { 0.0 }, dot_x: cx + dx, badge: an.badge_n, badge_k: an.badge.x, alpha: p.appear.min(1.0), press: it.press, lifted: false, target: it.well });
                }
            }
        }
        if let Some(d) = &self.drag {
            if let Some(it) = self.items.get(d.item) {
                // Se levanta poco a poco desde el tamaño que tenía al cogerlo
                let k = d.lift.x.clamp(0.0, 1.2);
                let size = d.size0 + (m.icon * 1.04 - d.size0) * k;
                tiles.push(Tile { cx: d.x - d.off, bottom: base - 5.0 * k, size, icon: self.bmps.get(&it.key).map(|b| b.pick(size * s)), letter: it.name.chars().next().unwrap_or('?'),
                    dot_a: 0.0, dot_x: 0.0, badge: 0, badge_k: 0.0, alpha: 0.96, press: 0.0, lifted: true, target: 0.0 });
            }
        }
        let t = &self.tip;
        let tip = (t.alpha > 0.004 && !t.now.is_empty()).then(|| paint::TipView { now: t.now.clone(), was: t.was.clone(), mix: t.mix, cx: t.x.x, bottom: t.y.x, alpha: t.alpha });
        // (al esconderse solo se desliza, sin desvanecerse: como en macOS)
        Scene { m, slab, seps, tiles, tip, light: self.light, covered: self.covered, alpha: 1.0, crisp: false, clear: self.clear_k, floor: self.axis().1, view: self.view() }
    }

    /// Un fotograma (`dt`: su paso de tiempo; 0 para pintar lo de ahora sin avanzar). true mientras algo
    /// se mueve.
    fn advance(&mut self, dt: f32) -> bool {
        let moving = self.step(dt);
        registro(|| format!("dock dt={:.3} mag={:.4} magx={:.2} tip={:.3} tipx={:.2} slide={:.3}", dt * 1000.0, self.mag.x, self.mag_x.unwrap_or(-1.0), self.tip.alpha, self.tip.x.x, self.shown.x));
        moving
    }

    /// Pinta lo de ahora (sin avanzar nada). false si no se pudo (se reintenta en el fotograma siguiente).
    fn paint_now(&mut self) -> bool {
        let s = self.s();
        if self.gpu.is_none() { self.gpu = desk::make_target_s(self.hwnd, s); }
        let Some(gpu) = self.gpu.as_ref() else { return false };
        let rt: ID2D1RenderTarget = { use windows::core::Interface; match gpu.dc.cast() { Ok(r) => r, Err(_) => return false } };
        let swap = gpu.swap.clone();
        let more = self.ensure_icons(&rt);
        let (m, slab, placed, base) = self.layout();
        // Lo que hay detrás (el fondo de pantalla real), para doblarlo en el canto del cristal
        let wall = if self.covered { None } else { fondo::under_rt(&rt, s, Some(self.hwnd)) };
        let sc = self.scene(m, slab, &placed, base);
        let (w, h) = ((self.rect.right - self.rect.left) as f32 / s, (self.rect.bottom - self.rect.top) as f32 / s);
        let lk = self.light_k;
        let mut ok = true;
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            if lk <= 0.0 || lk >= 1.0 {
                paint::draw(&rt, s, &mut self.res, &sc, wall.as_ref(), w, h);
            } else {
                // Cambio de tema: los dos fundidos, el de antes saliendo y el nuevo entrando
                let mut a = sc.clone();
                a.light = false;
                a.alpha = 1.0 - lk;
                paint::draw(&rt, s, &mut self.res, &a, wall.as_ref(), w, h);
                let mut b = sc;
                b.light = true;
                b.alpha = lk;
                paint::draw(&rt, s, &mut self.res, &b, wall.as_ref(), w, h);
            }
            if rt.EndDraw(None, None).is_err() || swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { self.gpu = None; ok = false; }
        }
        if more { self.dirty = true; }
        ok
    }

    // ---------------------------------------------------------------- acciones
    /// Clic en un elemento (fuera del préstamo: lo que se devuelve se ejecuta después).
    fn click(&mut self, i: usize) -> Option<Box<dyn FnOnce()>> {
        let (now, reduced) = (self.now(), crate::deskv3::reduced());
        let it = self.items.get_mut(i)?;
        if it.deco().is_some() { return None; }
        if it.kind == Kind::Launchpad { return Some(Box::new(crate::launchpad::alternar)); }
        // La Papelera: lo último que se borró, deshacer el último borrado, abrirla o vaciarla
        if it.kind == Kind::Trash { let at = self.menu_point(i); return Some(Box::new(move || open_trash(at))); }
        // Una carpeta: enseña lo último que hay dentro, encima de su icono
        if let Some(dir) = it.folder() {
            let name = it.name.clone();
            let at = self.menu_point(i);
            return Some(Box::new(move || open_stack(&dir, &name, at)));
        }
        let wins: Vec<(isize, bool)> = it.wins.iter().map(|w| (w.hwnd, w.min)).collect();
        match model::click(&wins, shell::foreground()) {
            model::Click::Launch => {
                // (ya arrancando: el segundo clic de un doble clic no saca otra copia)
                if !model::relaunch_ok(it.launch.map(|t| t.elapsed().as_secs_f32())) { return None; }
                let t = it.target.clone()?;
                it.launch = Some(Instant::now());
                // Salta mientras arranca (hasta que sale su ventana)
                if !reduced && self.opts.bounce { it.hops = Some(model::Hops::launch(now)); self.expanded = true; }
                Some(Box::new(move || shell::launch(&t)))
            }
            model::Click::Activate(h) => Some(Box::new(move || shell::activate(h))),
            model::Click::Minimize(h) => Some(Box::new(move || shell::minimize(h))),
        }
    }

    /// Punto de la pantalla del que cuelga el menú del elemento `i` (justo encima de su icono).
    fn menu_point(&self, i: usize) -> POINT {
        let (_, slab, placed, base) = self.layout();
        match placed.iter().find(|p| p.of == Of::Item(i)) {
            Some(p) => self.to_scr(p.left + p.width / 2.0, base - self.metrics().icon * p.scale - 8.0),
            None => self.to_scr((slab.left + slab.right) / 2.0, slab.top - 8.0),
        }
    }

    fn new_window(&mut self, i: usize) -> Option<Box<dyn FnOnce()>> {
        let (now, reduced) = (self.now(), crate::deskv3::reduced());
        let it = self.items.get_mut(i)?;
        if it.deco().is_some() { return None; }
        if it.kind == Kind::Launchpad { return Some(Box::new(crate::launchpad::alternar)); }
        if it.kind == Kind::Trash { return Some(Box::new(|| sys::open("shell:RecycleBinFolder"))); }
        let exe = it.id.exe.clone();
        // Una abierta sin anclar: lo mismo que se anclaría (su AUMID de «Todas las aplicaciones» si lo tiene).
        // Con el .exe a secas, las apps empaquetadas (WindowsApps no deja lanzarlo) no abrían nada y una app
        // web abría el navegador en vez de ella.
        let t = match &it.target { Some(t) => t.clone(), None => shell::pin_target(exe.as_deref().unwrap_or(""), it.id.aumid.as_deref())? };
        if it.wins.is_empty() {
            it.launch = Some(Instant::now());
            if !reduced && self.opts.bounce { it.hops = Some(model::Hops::launch(now)); self.expanded = true; }
        }
        Some(Box::new(move || shell::new_window(&t, exe.as_deref())))
    }

    /// Ancla una app abierta (al final de lo anclado).
    fn pin(&mut self, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        let t = match it.kind {
            Kind::Recent => match it.target.clone() { Some(t) => t, None => return },
            Kind::Run => {
                let Some(w) = it.wins.first() else { return };
                let Some(t) = shell::pin_target(&w.exe, w.aumid.as_deref()) else { return };
                t
            }
            _ => return,
        };
        if self.pins.iter().any(|p| p.key() == t.key()) { return; }
        let mut it = self.items.remove(i);
        if let Some(b) = self.bmps.remove(&it.key) { self.bmps.insert(t.key(), b); }
        it.kind = Kind::Pin;
        it.key = t.key();
        it.id = shell::ident(&t);
        it.target = Some(t.clone());
        let at = self.items.iter().rposition(|x| x.kind == Kind::Pin).map(|p| p + 1).unwrap_or(0);
        self.items.insert(at, it);
        self.pins.push(t);
        save(&self.opts, Some(&self.pins));
        self.hover = None; self.tip_at = None; self.pressed = None;
        self.refresh();
    }

    fn unpin(&mut self, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        if it.kind != Kind::Pin || it.leaving { return; }
        let key = it.key.clone();
        self.pins.retain(|p| p.key() != key);
        save(&self.opts, Some(&self.pins));
        let it = &mut self.items[i];
        it.leaving = true;
        it.wins.clear();
        self.hover = None; self.tip_at = None; self.pressed = None;
        // Si sigue abierta, vuelve a salir entre las abiertas
        self.refresh();
    }

    /// Suelta lo arrastrado (`reorder`: en su sitio nuevo, y lo guarda; si no, vuelve al suyo). El icono no
    /// salta del ratón a su casilla: vuela hasta ella con muelle, desde donde y como estaba levantado.
    fn drop_drag(&mut self, reorder: bool) {
        let Some(d) = self.drag.take() else { return };
        let m = self.metrics();
        let k = d.lift.x.clamp(0.0, 1.2);
        let (lx, lsize, lb) = (d.x - d.off, d.size0 + (m.icon * 1.04 - d.size0) * k, 5.0 * k);
        let item_key = self.items.get(d.item).map(|it| it.key.clone());
        if reorder { self.reorder(&d); }
        // Dónde queda su casilla ahora (sin hueco de arrastre), y desde ahí la vuelta
        let Some(i) = item_key.and_then(|k| self.index(&k)) else { return };
        let (m, _, placed, _) = self.layout();
        if let Some(p) = placed.iter().find(|p| p.of == Of::Item(i)) {
            let slot = (m.icon * p.scale * p.appear.clamp(0.0, 1.0)).max(1.0);
            let an = &mut self.items[i].an;
            an.fx = model::Spring::at(lx - (p.left + p.width / 2.0));
            an.fy = model::Spring::at(-lb);
            an.fs = model::Spring::at(lsize / slot - 1.0);
            self.expanded = true;
        }
    }

    fn reorder(&mut self, d: &Drag) {
        let pinned = self.pinned();
        let Some(from) = pinned.iter().position(|&i| i == d.item) else { return };
        let to = d.to.min(pinned.len().saturating_sub(1));
        if from == to { return; }
        model::move_item(&mut self.pins, from, to);
        // La misma vuelta en la lista de elementos (lo anclado va siempre primero y en el mismo orden)
        let mut taken: Vec<Item> = Vec::new();
        for &i in pinned.iter().rev() { taken.push(self.items.remove(i)); }
        taken.reverse();
        model::move_item(&mut taken, from, to);
        for (k, it) in taken.into_iter().enumerate() { self.items.insert(k, it); }
        save(&self.opts, Some(&self.pins));
    }

    /// Mientras se arrastra: sitio en el que caería.
    fn drag_update(&mut self) {
        let Some((x, _)) = self.mouse_dip() else { return };
        let Some(d) = &self.drag else { return };
        let item = d.item;
        let off = d.off;
        let s = self.s();
        let _ = s;
        let m = self.metrics();
        let cx = self.axis().0;
        // Centros de lo anclado sin lo arrastrado, con la fila del mismo ancho que tiene (con el hueco)
        let mut cells = self.cells(false);
        cells.retain(|c| c.1 != Of::Gap);
        let slots: Vec<Slot> = cells.iter().map(|c| c.0).collect();
        let (rest, total) = model::rest(&slots, &m);
        let row0 = cx - (total + m.icon + m.gap) / 2.0;
        let centers: Vec<f32> = cells.iter().zip(&rest).filter(|(c, _)| matches!(c.1, Of::Item(i) if i != item && self.items[i].kind == Kind::Pin && !self.items[i].leaving)).map(|(_, r)| row0 + r.0 + r.1 / 2.0).collect();
        let to = model::drop_index(&centers, x - off);
        // (cada sitio tiene su hueco con su muelle: el de ahora se abre y los demás se cierran solos)
        if let Some(d) = &mut self.drag { d.x = x; d.to = to; }
    }

    /// Menú del clic derecho: (texto, marcado, activo, acción).
    fn menu(&self, i: Option<usize>) -> Vec<(String, bool, bool, Option<MAct>)> {
        let t = |s: &'static str| i18n::t(s).to_string();
        let mut v = Vec::new();
        match i.and_then(|i| self.items.get(i).map(|it| (i, it))) {
            Some((_, it)) if it.kind == Kind::Trash => {
                v.push((t("Abrir"), false, true, Some(MAct::OpenTrash)));
                v.push((t("Vaciar la Papelera…"), false, !shell::trash_empty(), Some(MAct::EmptyTrash)));
            }
            Some((_, it)) if it.kind == Kind::Launchpad => {
                v.push((t("Abrir"), false, true, Some(MAct::Launchpad)));
                v.push((t("Quitar del Dock"), false, true, Some(MAct::NoLaunchpad)));
            }
            Some((_, it)) if it.deco().is_some() => {
                v.push((t("Quitar del Dock"), false, true, Some(MAct::Unpin(it.key.clone()))));
            }
            Some((_, it)) if it.folder().is_some() => {
                v.push((it.name.clone(), false, false, None));
                v.push((String::new(), false, false, None));
                v.push((t("Abrir en el Explorador"), false, true, it.folder().map(MAct::Open)));
                v.push((t("Quitar del Dock"), false, true, Some(MAct::Unpin(it.key.clone()))));
            }
            Some((_, it)) => {
                v.push((it.name.clone(), false, false, None));
                if !it.wins.is_empty() {
                    v.push((String::new(), false, false, None));
                    for w in it.wins.iter().take(12) {
                        let title = if w.title.trim().is_empty() { it.name.clone() } else { crate::trunc(w.title.trim(), 52) };
                        v.push((title, w.hwnd == self.fg, true, Some(MAct::Win(w.hwnd))));
                    }
                }
                // Lo reciente de la app (su lista de salto de Windows)
                if let Some(a) = &it.id.aumid {
                    let docs = shell::recent_docs(a, 6);
                    if !docs.is_empty() {
                        v.push((String::new(), false, false, None));
                        v.push((t("Recientes"), false, false, None));
                        for (name, path) in docs { v.push((crate::trunc(&name, 48), false, true, Some(MAct::Open(path)))); }
                    }
                }
                v.push((String::new(), false, false, None));
                v.push((t("Abrir nueva ventana"), false, it.target.is_some() || it.id.exe.is_some() || it.id.aumid.is_some(), Some(MAct::New(it.key.clone()))));
                if it.kind == Kind::Pin { v.push((t("Desanclar del Dock"), false, true, Some(MAct::Unpin(it.key.clone())))); }
                else { v.push((t("Anclar al Dock"), false, true, Some(MAct::Pin(it.key.clone())))); }
                if !it.wins.is_empty() {
                    v.push((String::new(), false, false, None));
                    v.push((if it.wins.len() > 1 { i18n::tf("Cerrar {} ventanas", &[&it.wins.len()]) } else { t("Cerrar") }, false, true, Some(MAct::Close(it.key.clone()))));
                }
            }
            None => {
                v.push((t("Ampliación"), self.opts.magnify, !crate::deskv3::reduced(), Some(MAct::Magnify)));
                v.push((t("Ocultar automáticamente"), self.opts.autohide, true, Some(MAct::Auto)));
                v.push((String::new(), false, false, None));
                v.push((t("Añadir un separador"), false, true, Some(MAct::Deco(true))));
                v.push((t("Añadir un espacio"), false, true, Some(MAct::Deco(false))));
                v.push((String::new(), false, false, None));
                v.push((t("Ajustes del Dock…"), false, true, Some(MAct::Settings)));
            }
        }
        v
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
enum MAct { Win(isize), New(String), Pin(String), Unpin(String), Close(String), Open(String), OpenTrash, EmptyTrash, Magnify, Auto, Settings, Min(isize), Max(isize), Shut(isize), Deco(bool), Undelete, Launchpad, NoLaunchpad }

/// Menú (el propio, `popmenu`, como los de la barra) que sale hacia arriba, centrado en `pt`.
fn popup_menu(items: &[(String, bool, bool, Option<MAct>)], pt: POINT) -> Option<MAct> {
    use crate::popmenu::{Align, Place};
    // Abajo, encima del icono; a un lado, a su costado y bajando desde su altura
    let at = match opts().edge {
        Edge::Bottom => Place { x: pt.x, y: pt.y, align: Align::Center, up: true, alt_y: None },
        Edge::Left => Place { x: pt.x, y: pt.y - 20, align: Align::Left, up: false, alt_y: None },
        Edge::Right => Place { x: pt.x, y: pt.y - 20, align: Align::Right, up: false, alt_y: None },
    };
    let o = crate::popmenu::Opts { at, ..crate::popmenu::Opts::at_point(bar_hwnd(), pt) };
    match crate::popmenu::run(menu_rows(items), o) { crate::popmenu::Pick::Id(i) => items.get(i).and_then(|x| x.3.clone()), _ => None }
}

/// Lo que enseña una carpeta del Dock al hacer clic: lo más reciente y «Abrir en el Explorador».
fn stack_items(dir: &str, name: &str) -> Vec<(String, bool, bool, Option<MAct>)> {
    let t = |s: &'static str| i18n::t(s).to_string();
    let entries: Vec<(String, u64, bool)> = std::fs::read_dir(dir).map(|rd| rd.flatten().filter_map(|e| {
        let md = e.metadata().ok()?;
        let secs = md.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        Some((e.file_name().to_string_lossy().into_owned(), secs, md.is_dir()))
    }).collect()).unwrap_or_default();
    let (pick, fuera) = model::stack_pick(entries, model::STACK_MAX);
    let base = dir.trim_end_matches('\\');
    let mut v = vec![(name.to_string(), false, false, None)];
    v.push((String::new(), false, false, None));
    if pick.is_empty() { v.push((t("Carpeta vacía"), false, false, None)); }
    for (n, es_dir) in pick {
        let label = if es_dir { format!("{}  ›", crate::trunc(&n, 46)) } else { crate::trunc(&n, 48) };
        v.push((label, false, true, Some(MAct::Open(format!("{base}\\{n}")))));
    }
    if fuera > 0 { v.push((i18n::tf("y {} más", &[&fuera]), false, false, None)); }
    v.push((String::new(), false, false, None));
    v.push((t("Abrir en el Explorador"), false, true, Some(MAct::Open(dir.to_string()))));
    v
}

/// «hace 5 min», «hace 3 h», «hace 2 días»
fn hace(s: u64) -> String {
    match s {
        0..=59 => i18n::t("ahora mismo").into(),
        60..=3599 => i18n::tf("hace {} min", &[&(s / 60)]),
        3600..=86399 => i18n::tf("hace {} h", &[&(s / 3600)]),
        _ => i18n::tf("hace {} días", &[&(s / 86400)]),
    }
}

/// Clic en la Papelera: lo último que se borró y qué hacer con ello.
fn open_trash(at: POINT) {
    cancel_preview();
    let t = |s: &'static str| i18n::t(s).to_string();
    let (recent, n) = shell::trash_recent(8);
    let mut v = vec![(t("Papelera"), false, false, None), (String::new(), false, false, None)];
    if recent.is_empty() { v.push((t("Vacía"), false, false, None)); }
    for (name, s) in &recent { v.push((format!("{}  ·  {}", crate::trunc(name, 40), hace(*s)), false, false, None)); }
    if n > recent.len() { v.push((i18n::tf("y {} más", &[&(n - recent.len())]), false, false, None)); }
    v.push((String::new(), false, false, None));
    if let Some((name, _)) = recent.first() { v.push((i18n::tf("Deshacer el último borrado («{}»)", &[&crate::trunc(name, 30)]), false, true, Some(MAct::Undelete))); }
    v.push((t("Abrir la Papelera"), false, true, Some(MAct::OpenTrash)));
    v.push((t("Vaciar la Papelera…"), false, n > 0, Some(MAct::EmptyTrash)));
    with(|d| d.busy = true);
    let fg = unsafe { GetForegroundWindow() };
    let chosen = popup_menu(&v, at);
    with(|d| { d.busy = false; d.mouse = None; d.hover = None; });
    match chosen {
        Some(MAct::Undelete) => { if let Some(name) = shell::restore_last() { crate::live::nota("\u{E7A7}", &i18n::tf("Recuperado: {}", &[&crate::trunc(&name, 30)])); } }
        Some(MAct::OpenTrash) => sys::open("shell:RecycleBinFolder"),
        Some(MAct::EmptyTrash) => shell::empty_trash(),
        _ => crate::give_back_focus(bar_hwnd(), fg),
    }
    poke();
}

/// Clic en una carpeta del Dock: su menú, y abre lo elegido.
fn open_stack(dir: &str, name: &str, at: POINT) {
    cancel_preview();
    let items = stack_items(dir, name);
    with(|d| d.busy = true);
    let fg = unsafe { GetForegroundWindow() };
    let chosen = popup_menu(&items, at);
    with(|d| { d.busy = false; d.mouse = None; d.hover = None; });
    match chosen { Some(MAct::Open(p)) => sys::open(&p), _ => crate::give_back_focus(bar_hwnd(), fg) }
    poke();
}

/// Las entradas del menú del Dock (texto, marcada, activa, acción) como filas del menú propio (cada una
/// devuelve su índice): sin texto, separador; sin acción y desactivada (el nombre de la app), informativa.
pub(crate) fn menu_rows<T>(items: &[(String, bool, bool, Option<T>)]) -> Vec<crate::popmenu::Row> {
    use crate::popmenu::Row;
    items.iter().enumerate().map(|(i, (label, checked, enabled, act))| {
        if label.is_empty() { Row::Sep }
        else if act.is_none() && !*enabled { Row::Info(label.clone()) }
        // (los títulos de ventana pueden llevar tabuladores: no son atajos)
        else { Row::Item { label: label.replace('\t', " "), keys: String::new(), enabled: *enabled, checked: *checked, id: i } }
    }).collect()
}

// ---------------------------------------------------------------- ventana
/// ¿Está abierto el Dock?
pub(crate) fn is_open() -> bool { DOCK.with(|d| d.try_borrow().map(|g| g.is_some()).unwrap_or(true)) }

fn hwnd() -> Option<HWND> { DOCK.with(|d| d.try_borrow().ok().and_then(|g| g.as_ref().map(|d| d.hwnd))) }

fn open() {
    if is_open() { return; }
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let class = w!("GlassbarDock");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // Sin superficie propia de Windows: el contenido lo compone la GPU, con transparencia de verdad
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, class, w!("Glassbar dock"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None) else { return };
        DOCK_HWND.store(h.0 as isize, std::sync::atomic::Ordering::Relaxed);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        let (o, saved) = load();
        let pins = match saved {
            Some(p) => p,
            None => { let p = initial_pins(); save(&o, Some(&p)); p }
        };
        let mut items: Vec<Item> = pins.iter().cloned().map(Item::pinned).collect();
        if o.trash { items.push(Item::trash()); }
        if o.launchpad { items.push(Item::launchpad()); }
        let mon = primary();
        DOCK.with(|d| *d.borrow_mut() = Some(Dock {
            hwnd: h, gpu: None, res: paint::Res::new(), opts: o, pins, items, seen: Vec::new(), wc: Default::default(), names: HashMap::new(), fg: 0,
            bmps: HashMap::new(), bmp_dev: None, missing: HashMap::new(), trash_at: Instant::now(),
            mouse: None, hover: None, mag_x: None, mag: model::Spring::at(0.0), tip: model::Tip::default(), tip_at: None, pressed: None, down: None, rdown: None, drag: None, drop: None, zone: None,
            shown: model::Spring::at(if o.hides() { 0.0 } else { 1.0 }), show_to: !o.hides(), hide_at: None, expanded: false, reserved: false, covered: false, recent: Vec::new(), resize: None,
            light: popup::light_theme(), floor: mon.bottom, edge_reserved: o.edge, rect: RECT::default(), notes: Vec::new(), busy: false,
            t: 0.0, dirty: true, light_k: if popup::light_theme() { 1.0 } else { 0.0 }, clear_k: if o.clear { 1.0 } else { 0.0 },
            shell_msg: RegisterWindowMessageW(w!("SHELLHOOK")), en: i18n::en(),
        }));
        // Avisos del shell: ventanas que se abren, se activan o parpadean pidiendo atención
        let _ = RegisterShellHookWindow(h);
        // Soltar archivos en un icono (abrirlos con esa app) o en la Papelera, como en la barra de Windows
        crate::dnd::register_dock(h);
        place_appbar();
        with(|d| d.refresh());
        sync_window();
        if o.hide_taskbar { taskbar::hide(); }
        SetTimer(Some(h), TIMER_REFRESH, 1000, None);
        if o.hides() { SetTimer(Some(h), TIMER_PEEK, 120, None); }
        if prueba_vista() { SetTimer(Some(h), TIMER_PRUEBA, 700, None); }
        if crate::pantallas::sigue() && crate::pantallas::todas().len() > 1 { SetTimer(Some(h), TIMER_FOLLOW, 150, None); }
        if prueba_soltar().is_some() { SetTimer(Some(h), TIMER_PRUEBA, 2500, None); }
        sync_visible();
        start_badges(h);
        // Efecto al minimizar: el gancho solo con el efecto elegido
        genio::sync_hook(o.minfx != MinFx::None);
    }
}

/// Una ventana empieza a minimizarse (gancho de `genio`): su imagen va hacia su icono, si lo tiene y el
/// Dock se ve.
pub(super) fn minimizing(hwnd: isize) {
    let Some((icon, edge, fx, owner)) = with(|d| {
        if d.opts.minfx == MinFx::None || !unsafe { IsWindowVisible(d.hwnd).as_bool() } { return None; }
        let r = match d.icon_rect_of(hwnd) { Some(r) => r, None => { d.refresh(); d.icon_rect_of(hwnd)? } };
        Some((r, d.opts.edge, d.opts.minfx, d.hwnd))
    }).flatten() else { return };
    genio::start(hwnd, icon, edge, fx, owner);
}

fn close() {
    DOCK_HWND.store(0, std::sync::atomic::Ordering::Relaxed);
    genio::stop();
    stop_badges();
    frames::sleep();
    // (la tarjeta es propiedad del Dock: se suelta antes que él)
    preview::destroy();
    let gone = DOCK.with(|d| d.borrow_mut().take());
    if let Some(d) = gone {
        let h = d.hwnd;
        let reserved = d.reserved;
        drop(d);
        unsafe {
            let _ = DeregisterShellHookWindow(h);
            crate::dnd::revoke_dock(h);
            if reserved {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
                crate::appbar(ABM_REMOVE, &mut abd);
            }
            let _ = DestroyWindow(h);
        }
    }
}

/// Al arrancar Glassbar: arregla la barra de Windows si un cierre anterior la dejó oculta y, si el Dock
/// está encendido, lo abre.
pub fn start() {
    taskbar::recover();
    if active(&opts()) { open(); }
}

/// Al salir de Glassbar.
pub fn stop() {
    close();
    taskbar::restore();
}

/// Desde el aviso de fallo: la barra de Windows nunca se queda escondida.
pub fn on_crash() { taskbar::restore(); }

/// Repinta el Dock (cambió el cristal: tinte, borde, esquinas o sombra).
pub fn repintar() {
    if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

/// Cambió la ventana activa: se mira enseguida.
pub fn poke() {
    if let Some(h) = hwnd() { unsafe { SetTimer(Some(h), TIMER_POKE, 40, None); } }
}

/// El Dock por encima de otra ventana siempre encima (el Launchpad: como en macOS, sigue a mano).
pub fn al_frente() {
    if let Some(h) = hwnd() { unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
}

/// «Mostrar escritorio» esconde lo que está siempre encima: el Dock vuelve.
pub fn keep_visible() {
    if hwnd().is_some() { sync_visible(); }
}

/// Pide (o suelta) el hueco del Dock en el borde de abajo y averigua dónde apoyarse.
fn place_appbar() {
    let Some((h, want, reserved, band)) = with(|d| {
        // (con el tamaño elegido aunque encoja para caber en la pantalla: así las ventanas maximizadas no
        // cambian de alto cada vez que llega o se va una app)
        let m = Metrics::of(d.opts.icon());
        (d.hwnd, !d.opts.hides(), d.reserved, ((m.h + 2.0 * MARGIN) * d.s()).round() as i32)
    }) else { return };
    let mon = primary();
    let edge = opts().edge;
    let ue = match edge { Edge::Bottom => ABE_BOTTOM, Edge::Left => ABE_LEFT, Edge::Right => ABE_RIGHT };
    let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_DOCK_APPBAR, uEdge: ue, ..Default::default() };
    let floor = if want {
        if !reserved { crate::appbar(ABM_NEW, &mut abd); }
        abd.rc = mon;
        crate::appbar(ABM_QUERYPOS, &mut abd);
        match edge {
            Edge::Bottom => abd.rc.top = abd.rc.bottom - band,
            Edge::Left => abd.rc.right = abd.rc.left + band,
            Edge::Right => abd.rc.left = abd.rc.right - band,
        }
        crate::appbar(ABM_SETPOS, &mut abd);
        match edge { Edge::Bottom => abd.rc.bottom, Edge::Left => abd.rc.left, Edge::Right => abd.rc.right }    } else {
        if reserved { crate::appbar(ABM_REMOVE, &mut abd); }
        let wa = crate::pantallas::dock().work();
        let ok = wa.bottom > wa.top && wa.right > wa.left;
        match edge {
            Edge::Bottom => if ok { wa.bottom.min(mon.bottom) } else { mon.bottom },
            Edge::Left => if ok { wa.left.max(mon.left) } else { mon.left },
            Edge::Right => if ok { wa.right.min(mon.right) } else { mon.right },
        }
    };
    with(|d| { d.reserved = want; d.edge_reserved = edge; d.floor = floor; });
    sync_window();
}

/// Ajusta la ventana a lo que toca (fuera del préstamo: mover la ventana avisa al momento).
fn sync_window() {
    let Some((h, want, cur)) = with(|d| (d.hwnd, d.want_rect(), d.rect)) else { return };
    sync_zone();
    if want == cur { return; }
    with(|d| {
        // Lo que se guarda en coordenadas de la ventana sigue en el mismo sitio de la pantalla (si no, la
        // ola y la cápsula se corrían de golpe al llegar o irse una app)
        let s = d.s();
        let (x0, y0) = to_log_in(cur, s, d.opts.edge, 0.0, 0.0);
        let (x1, y1) = to_log_in(want, s, d.opts.edge, 0.0, 0.0);
        let (dx, dy) = (x1 - x0, y1 - y0);
        if cur.right > cur.left {
            if let Some(x) = &mut d.mag_x { *x += dx; }
            d.tip.x.x += dx;
            d.tip.y.x += dy;
            if let Some(g) = &mut d.drag { g.x += dx; }
        }
        d.rect = want;
    });
    unsafe {
        // A la vista: se espera a que Windows acabe de componer, para que el cambio de sitio y el fotograma
        // nuevo (se pinta aquí mismo, abajo) caigan en el mismo refresco y no salga uno vacío entre medias
        if cur.right > cur.left && IsWindowVisible(h).as_bool() { let _ = DwmFlush(); }
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), want.left, want.top, want.right - want.left, want.bottom - want.top, SWP_NOACTIVATE | SWP_DEFERERASE);
        let _ = InvalidateRect(Some(h), None, false);
    }
    sync_zone();
    // Si cambia de tamaño (llegan o se van apps), la cadena se redimensiona en el sitio: tirarla y crearla
    // otra vez dejaba ver un fotograma con el contenido viejo descolocado (un parpadeo).
    with(|d| {
        let sc = d.s();
        let Some(gpu) = d.gpu.as_mut() else { return };
        let mut rc = RECT::default();
        unsafe { let _ = GetClientRect(h, &mut rc); }
        let w = (rc.right - rc.left).max(1) as u32;
        let ht = (rc.bottom - rc.top).max(1) as u32;
        if !gpu.resize(w, ht, sc) { d.gpu = None; }
    });
    // Y se pinta ya, en el mismo paso: tras cambiar de tamaño la cadena no tiene nada que enseñar y
    // Windows sacaba un fotograma con lo de antes descolocado
    with(|d| { d.dirty = !d.paint_now(); });
}

/// Ajusta la zona que recibe el ratón (región de la ventana). La ventana mide siempre lo de la ampliación
/// (así no cambia de tamaño con el ratón, que parpadeaba), pero en reposo solo la placa debe recoger los
/// clics: lo de encima, transparente, tiene que dejarlos pasar a las ventanas de detrás. Devolver
/// HTTRANSPARENT no sirve para eso (solo pasa el ratón a ventanas del mismo hilo); la región sí.
fn sync_zone() {
    let Some((h, z, cur)) = with(|d| (d.hwnd, d.hit_zone(), d.zone)) else { return };
    if cur == Some(z) { return; }
    with(|d| d.zone = Some(z));
    unsafe {
        match z {
            Some(r) => { let rg = CreateRectRgn(r.left, r.top, r.right, r.bottom); if !rg.is_invalid() { let _ = SetWindowRgn(h, Some(rg), false); } }
            None => { let _ = SetWindowRgn(h, None, false); }
        }
    }
}

/// Muestra u oculta la ventana (pantalla completa, ocultación automática).
fn sync_visible() {
    let Some((h, vis)) = with(|d| (d.hwnd, !crate::fullscreen() && (!d.opts.hides() || d.show_to || d.shown.x > 0.002))) else { return };
    unsafe {
        let now = IsWindowVisible(h).as_bool();
        if vis && !now {
            // Se pinta antes de enseñarse: escondida no se pinta, y salía un fotograma con lo último de antes
            // de esconderse (al volver de pantalla completa, el Dock ampliado y con el nombre de lo pulsado)
            with(|d| { d.dirty = !d.paint_now(); });
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(Some(h), None, false);
        }
        else if vis { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
        // (la tarjeta de la vista previa se va con él: esconder la ventana dueña no esconde las suyas, y se
        // quedaba encima de una app en pantalla completa)
        else if now { preview::hide(true); let _ = ShowWindow(h, SW_HIDE); }
    }
}

/// WM_PAINT (y todo lo que pide repintar con InvalidateRect): no se pinta aquí, a destiempo del refresco,
/// sino en el próximo latido (`frame`), con todo lo demás.
fn paint(h: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(h, &mut ps);
        let _ = EndPaint(h, &ps);
    }
    with(|d| d.dirty = true);
    frames::wake(h);
}

/// Un latido del refresco: avanza el Dock y la tarjeta con el mismo paso, coloca la ventana si cambió de
/// tamaño y pinta los dos en este mismo refresco. Si nada se mueve, el latido se para (0 fotogramas).
fn frame(_h: HWND) {
    let (t, period) = frames::took();
    if !is_open() { return; }
    let dt = crate::card::paso(CLOCK.with(|c| { let mut c = c.borrow_mut(); c.period = period; c.tick(t) }));
    let moving = with(|d| d.advance(dt)).unwrap_or(false);
    // (la ventana, antes de pintar: si cambia de tamaño, el fotograma ya sale con el nuevo)
    sync_window();
    let moving = with(|d| {
        let mut moving = moving;
        if moving || d.dirty {
            d.dirty = false;
            if !d.paint_now() { moving = true; }
            if d.dirty { moving = true; }
        }
        moving
    }).unwrap_or(false);
    // La tarjeta, en el mismo refresco: sigue al icono tal como ha quedado en este fotograma
    if preview::showing() || preview::animating() {
        if let Some(look) = with(|d| d.preview_look()) { preview::follow(look); }
    }
    let pv = preview::frame(dt);
    // La ventana que se minimiza hacia su icono (efecto escala o genio)
    let gn = genio::frame(dt);
    // Escondido del todo (ocultación automática): fuera la ventana
    if with(|d| d.opts.hides() && !d.show_to && d.shown.x <= 0.002).unwrap_or(false) { sync_visible(); }
    if !moving && !pv && !gn {
        frames::sleep();
        CLOCK.with(|c| c.borrow_mut().rest());
    }
}

thread_local! { static CLOCK: RefCell<model::FrameClock> = RefCell::new(model::FrameClock::new(1.0 / 60.0)); }

/// Posición del ratón (pantalla) a partir de un mensaje de ratón.
fn screen_pt(h: HWND, lp: LPARAM) -> POINT {
    let mut p = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
    unsafe { let _ = ClientToScreen(h, &mut p); }
    p
}

/// Cierra la vista previa (al pulsar, abrir un menú, arrastrar…).
fn cancel_preview() { preview::hide(false); }

/// La app de la vista previa cambió (tras mirar las ventanas): la tarjeta se pone al día.
fn sync_preview() {
    let Some(k) = preview::shown_key() else { return };
    let info = with(|d| d.index(&k).and_then(|i| d.pv_info(i).or_else(|| {
        // (con el ratón en la tarjeta, el Dock no tiene «hover»: se arma igual con su sitio de antes)
        let it = &d.items[i];
        (!it.wins.is_empty()).then(|| preview::Info { key: k.clone(), wins: it.wins.clone(), icon: None, anchor: (0, 0), s: d.s(), light: d.light, fg: d.fg, clear: d.opts.clear })
    }))).flatten();
    preview::sync(info);
}

// ---------------------------------------------------------------- soltar archivos (desde `dnd`)
/// Archivos arrastrados por encima del Dock: se amplía y se resalta lo de debajo, y su cápsula dice qué
/// pasará. Devuelve el efecto (DROPEFFECT) para el cursor.
pub(crate) fn drop_over(pt: POINT, allowed: u32) -> u32 {
    let Some((eff, changed, raise_in)) = with(|d| {
        let i = d.hit_pt(pt);
        // En lo transparente de la ventana: como si se hubiera ido (igual que con el ratón). Si no, la
        // ventana entera seguía siendo el destino y no se podía soltar en la parte de abajo de una ventana
        // maximizada encima del Dock hasta salir de ella; así se encoge y el arrastre pasa a la de detrás.
        if i.is_none() && !d.over_pt(pt) {
            let had = d.drop.take().is_some();
            d.mouse = None;
            d.hover = None;
            return (0, had, had.then_some(false));
        }
        let first = d.drop.is_none();
        let st = d.drop.get_or_insert(DropHover { at: None, last: POINT { x: i32::MIN, y: 0 } });
        let moved = st.last.x != pt.x || st.last.y != pt.y;
        st.last = pt;
        let switched = st.at != i || first;
        st.at = i;
        d.mouse = Some(pt);
        d.hover = i;
        d.expanded = true;
        let at = if i.is_none() { model::DropAt::Pin } else { d.drop_at(i) };
        // Una app abierta con el archivo encima un rato: su ventana viene delante (como en Windows)
        let raise = switched && at == model::DropAt::Open && i.and_then(|i| d.items.get(i)).is_some_and(|it| !it.wins.is_empty());
        (model::drop_effect(at, allowed), moved || switched, if switched { Some(raise) } else { None })
    }) else { return 0 };
    if let (Some(h), Some(r)) = (hwnd(), raise_in) {
        unsafe { if r { SetTimer(Some(h), TIMER_DROP, model::DROP_RAISE, None); } else { let _ = KillTimer(Some(h), TIMER_DROP); } }
    }
    if changed {
        cancel_preview();
        sync_window();
        if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
    }
    eff
}

/// Los archivos salieron del Dock sin soltarse.
pub(crate) fn drop_leave() {
    with(|d| { d.drop = None; d.mouse = None; d.hover = None; });
    if let Some(h) = hwnd() { unsafe { let _ = KillTimer(Some(h), TIMER_DROP); let _ = InvalidateRect(Some(h), None, false); } }
}

/// Se soltaron archivos: se abren con la app de debajo o van a la Papelera (en otro hilo). Devuelve el
/// efecto final. En la Papelera es «ninguno» aunque el cursor dijera «mover»: un origen que viera
/// «mover» podría borrar él su copia (y eso sería un borrado de verdad, sin Papelera).
pub(crate) fn drop_files(pt: POINT, allowed: u32, paths: Vec<String>) -> u32 {
    enum Job { Open(shell::Opener), Trash, Pin }
    let job = with(|d| {
        let i = d.hit_pt(pt);
        d.drop = None;
        d.mouse = None;
        d.hover = None;
        let at = if i.is_none() && d.over_pt(pt) { model::DropAt::Pin } else { d.drop_at(i) };
        if model::drop_effect(at, allowed) == 0 || paths.is_empty() { return None; }
        if at == model::DropAt::Pin { return Some(Job::Pin); }
        let i = i?;
        match at {
            model::DropAt::Trash => { if !crate::deskv3::reduced() { d.items[i].an.bump.v = BUMP_KICK; } Some(Job::Trash) }
            model::DropAt::Open => {
                let (now, reduced) = (d.now(), crate::deskv3::reduced());
                let it = d.items.get_mut(i)?;
                let o = shell::opener(it.target.as_ref(), &it.id)?;
                // Lo acepta: un latido del icono (como cuando macOS recoge lo que se le suelta)
                if !reduced { it.an.bump.v = BUMP_KICK; }
                // Si no estaba abierta, salta mientras arranca (como al hacer clic)
                if it.wins.is_empty() { it.launch = Some(Instant::now()); if !reduced && d.opts.bounce { it.hops = Some(model::Hops::launch(now)); } d.expanded = true; }
                Some(Job::Open(o))
            }
            model::DropAt::Nothing | model::DropAt::Pin => None,
        }
    }).flatten();
    if let Some(h) = hwnd() { unsafe { let _ = KillTimer(Some(h), TIMER_DROP); let _ = InvalidateRect(Some(h), None, false); } }
    match job {
        Some(Job::Open(o)) => { shell::open_with(o, paths); poke(); model::drop_effect(model::DropAt::Open, allowed) }
        Some(Job::Trash) => { shell::recycle(paths); 0 }
        Some(Job::Pin) => { pin_paths(&paths); model::drop_effect(model::DropAt::Pin, allowed) }
        None => 0,
    }
}

/// `MACBAR_DOCK_PRUEBA=vista` (con `MACBAR_DEMO=1`): la vista previa se abre y se cierra sola sin parar,
/// pasando por las apps con ventanas (para medir que no se pierde memoria ni identificadores). Con
/// `MACBAR_DOCK_PRUEBA_EXE=<ejecutable>`, solo las de ese ejecutable.
fn prueba_vista() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| sys::demo() && std::env::var("MACBAR_DOCK_PRUEBA").is_ok_and(|v| v == "vista"))
}

/// `MACBAR_DOCK_PRUEBA=soltar` (con `MACBAR_DEMO=1`) y `MACBAR_DOCK_PRUEBA_ARCHIVO=<ruta>`: a los 2,5 s
/// hace lo que haría el destino OLE con ese archivo, sin ratón: lo pasa por encima de una app y de la
/// Papelera, lo suelta en la Papelera y apunta en `%APPDATA%\glassbar\prueba_soltar.txt` el efecto, el
/// texto de la cápsula y con qué se abriría cada elemento (no abre nada).
fn prueba_soltar() -> Option<String> {
    (sys::demo() && std::env::var("MACBAR_DOCK_PRUEBA").is_ok_and(|v| v == "soltar")).then(|| std::env::var("MACBAR_DOCK_PRUEBA_ARCHIVO").unwrap_or_default())
}

fn prueba_soltar_run() {
    let Some(file) = prueba_soltar() else { return };
    let mut log = String::new();
    let pts = with(|d| {
        let (_, _, placed, base) = d.layout();
        let s = d.s();
        let at = |i: usize| placed.iter().find(|p| p.of == Of::Item(i)).map(|p| { let _ = s; d.to_scr(p.left + p.width / 2.0, base - 10.0) });
        let app = (0..d.items.len()).find(|&i| d.items[i].kind == Kind::Pin && !d.items[i].wins.is_empty()).or_else(|| (0..d.items.len()).find(|&i| d.items[i].kind == Kind::Pin));
        let trash = (0..d.items.len()).find(|&i| d.items[i].kind == Kind::Trash);
        for it in &d.items { log += &format!("abrir con «{}»: {:?}\n", it.name, if it.kind == Kind::Trash { None } else { shell::opener(it.target.as_ref(), &it.id) }); }
        (app.and_then(at), app.map(|i| d.items[i].name.clone()), trash.and_then(at))
    });
    let Some((Some(app), name, Some(trash))) = pts else { log += "sin app o sin Papelera\n"; let _ = std::fs::write(sys::config_dir() + "\\prueba_soltar.txt", log); return };
    let tip = || with(|d| { d.step(1.0 / 60.0); let (m, slab, placed, base) = d.layout(); d.scene(m, slab, &placed, base).tip.map(|t| t.now) }).flatten();
    let e1 = drop_over(app, 7);
    log += &format!("encima de «{}»: efecto {e1} (1 = copiar), cápsula {:?}\n", name.unwrap_or_default(), tip());
    let e2 = drop_over(POINT { x: app.x, y: app.y - 4000 }, 7);
    log += &format!("fuera del Dock: efecto {e2}\n");
    let e3 = drop_over(trash, 7);
    log += &format!("encima de la Papelera: efecto {e3} (2 = mover), cápsula {:?}\n", tip());
    let e4 = drop_over(trash, 1);
    log += &format!("encima de la Papelera si el origen solo deja copiar: efecto {e4}\n");
    let e5 = drop_files(trash, 7, vec![file.clone()]);
    log += &format!("soltado en la Papelera: efecto devuelto {e5} (0: el origen no borra nada); archivo {file}\n");
    drop_leave();
    let _ = std::fs::write(sys::config_dir() + "\\prueba_soltar.txt", log);
}

fn prueba_tick(h: HWND) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    if n % 2 == 1 || preview::showing() { preview::hide(n % 4 == 3); return; }
    let only = std::env::var("MACBAR_DOCK_PRUEBA_EXE").ok().map(|e| e.to_lowercase());
    let info = with(|d| {
        let c: Vec<usize> = (0..d.items.len()).filter(|&i| d.items[i].wins.iter().any(|w| only.as_ref().is_none_or(|e| w.exe.ends_with(e.as_str())))).collect();
        let i = *c.get((n / 2) % c.len().max(1))?;
        d.pv_info(i)
    }).flatten();
    if let Some(i) = info { preview::open_now(h, i); }
}

/// Dock que sigue al ratón: con el ratón contra el borde de otra pantalla un momento (350 ms, para no
/// llevárselo al pasar de una a otra), devuelve el nombre de esa pantalla.
fn follow() -> Option<String> {
    static DESDE: Mutex<Option<(isize, Instant)>> = Mutex::new(None);
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }
    let borde = match opts().edge { Edge::Left => 0, Edge::Bottom => 1, Edge::Right => 2 };
    let actual = crate::pantallas::dock().hm;
    let mut d = DESDE.lock().unwrap();
    let Some(p) = crate::pantallas::todas().into_iter().find(|p| p.hm != actual && crate::pantallas::al_borde(p.rc, pt.x, pt.y, borde)) else { *d = None; return None };
    match *d {
        Some((hm, t)) if hm == p.hm => { if t.elapsed() >= Duration::from_millis(350) { *d = None; return Some(p.nombre); } }
        _ => *d = Some((p.hm, Instant::now())),
    }
    None
}

/// Vigilancia de la ocultación automática: el ratón en el borde de abajo lo saca; fuera un rato, se va.
fn peek() {
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }
    let mon = primary();
    let change = with(|d| {
        if !d.opts.hides() { return None; }
        let r = d.want_rect();
        // Ocultación inteligente: a la vista mientras ninguna ventana toque su sitio
        let libre = d.opts.smart && !d.opts.autohide && !crate::fullscreen() && !shell::covered(d.rest_slab_scr());
        if libre { d.hide_at = None; if !d.show_to { d.show_to = true; return Some(true); } return None; }
        if !d.show_to {
            let in_x = pt.x >= r.left - 20 && pt.x <= r.right + 20;
            let in_y = pt.y >= r.top - 20 && pt.y <= r.bottom + 20;
            // (en su pantalla: con otra al lado, pasearse por ella no lo saca)
            let at_edge = match d.opts.edge {
                Edge::Bottom => pt.y >= mon.bottom - 2 && pt.y < mon.bottom && in_x,
                Edge::Left => pt.x >= mon.left && pt.x < mon.left + 2 && in_y,
                Edge::Right => pt.x >= mon.right - 2 && pt.x < mon.right && in_y,
            };
            if at_edge && !crate::fullscreen() { d.show_to = true; d.hide_at = None; return Some(true); }
            return None;
        }
        // (dentro de lo que recibe el ratón: la ventana ya no encoge, en reposo cuenta solo la placa)
        let z = d.hit_zone().unwrap_or(RECT { left: 0, top: 0, right: d.rect.right - d.rect.left, bottom: d.rect.bottom - d.rect.top });
        let inside = pt.x >= d.rect.left + z.left && pt.x < d.rect.left + z.right && pt.y >= d.rect.top + z.top && pt.y < d.rect.top + z.bottom;
        // (un icono que salta pidiendo atención tampoco se esconde a medio salto)
        if inside || d.busy || d.drag.is_some() || d.drop.is_some() || preview::showing() || d.calling() { d.hide_at = None; return None; }
        let at = *d.hide_at.get_or_insert_with(|| Instant::now() + Duration::from_millis(650));
        if Instant::now() >= at { d.show_to = false; d.hide_at = None; return Some(false); }
        None
    }).flatten();
    if change.is_some() {
        sync_visible();
        if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
    }
}

/// Cada segundo: ventanas, pantalla completa, la barra de Windows y el hueco.
fn tick() {
    // Solo se repinta si cambió algo que se ve (en reposo, cero fotogramas)
    let before = with(|d| d.look());
    with(|d| d.refresh());
    let after = with(|d| d.look());
    let changed = before != after || after.is_some_and(|a| a.3);
    sync_visible();
    if opts().hide_taskbar { taskbar::enforce(); }
    // El hueco puede perderse (al suspender, al reiniciarse el Explorador…): se vuelve a pedir
    let lost = with(|d| d.reserved && {
        let wa = crate::pantallas::dock().work();
        let band = ((Metrics::of(d.opts.icon()).h + 2.0 * MARGIN) * d.s()) as i32;
        match d.opts.edge {
            Edge::Bottom => wa.bottom > d.floor - band + 2,
            Edge::Left => wa.left < d.floor + band - 2,
            Edge::Right => wa.right > d.floor - band + 2,
        }
    }).unwrap_or(false);
    if lost { with(|d| d.reserved = false); place_appbar(); }
    sync_window();
    if changed { if let Some(h) = hwnd() { unsafe { let _ = InvalidateRect(Some(h), None, false); } } }
    sync_preview();
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { paint(h); LRESULT(0) }
            frames::WM_DOCK_FRAME => { frame(h); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),

            WM_TIMER => {
                match wp.0 {
                    TIMER_REFRESH => tick(),
                    TIMER_POKE => {
                        // (solo se repinta si cambió algo que se ve: Windows avisa de muchas activaciones)
                        let _ = KillTimer(Some(h), TIMER_POKE);
                        let before = with(|d| d.look());
                        with(|d| d.refresh());
                        let after = with(|d| d.look());
                        sync_visible();
                        sync_preview();
                        if before != after { let _ = InvalidateRect(Some(h), None, false); }
                    }
                    TIMER_PEEK => peek(),
                    TIMER_FOLLOW => { if let Some(n) = follow() { let _ = KillTimer(Some(h), TIMER_FOLLOW); crate::pantallas::llevar_dock(&n); return LRESULT(0); } }
                    TIMER_DROP => {
                        // El archivo sigue encima de la misma app abierta: su ventana de arriba, delante
                        let _ = KillTimer(Some(h), TIMER_DROP);
                        if let Some(w) = with(|d| d.drop.as_ref().and_then(|x| x.at).and_then(|i| d.items.get(i)).and_then(|it| it.wins.first().map(|w| w.hwnd))).flatten() { shell::raise(w); }
                    }
                    TIMER_PRUEBA => { if prueba_soltar().is_some() { let _ = KillTimer(Some(h), TIMER_PRUEBA); prueba_soltar_run(); } else { prueba_tick(h); } }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let pt = screen_pt(h, lp);
                // Arrastrando un separador: hacia fuera del borde crece, hacia el borde encoge
                let sizing = with(|d| {
                    let (y0, i0) = d.resize?;
                    let px = (i0 + (y0 - d.to_log(pt).1)).round().clamp(model::PX_RANGE.0 as f32, model::PX_RANGE.1 as f32) as u8;
                    if px != d.opts.px { d.opts.px = px; d.dirty = true; }
                    Some(())
                }).flatten().is_some();
                if sizing || with(|d| d.drag.is_none() && d.pressed.is_none() && d.sep_at(pt)).unwrap_or(false) {
                    let _ = SetCursor(LoadCursorW(None, if opts().edge.vertical() { IDC_SIZEWE } else { IDC_SIZENS }).ok());
                }
                if sizing { sync_window(); let _ = InvalidateRect(Some(h), None, false); return LRESULT(0); }
                // Con la vista previa abierta y el ratón yendo hacia ella (fuera de la placa), el Dock se
                // queda como estaba: así no se encoge ni mueve la tarjeta de sitio por el camino
                let showing = preview::showing();
                let frozen = with(|d| showing && d.drag.is_none() && d.pressed.is_none() && !d.over_pt(pt)).unwrap_or(false);
                if frozen {
                    preview::on_dock(h, None);
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                    return LRESULT(0);
                }
                with(|d| {
                    // En lo transparente de la ventana (fuera de la placa y de los iconos ampliados) cuenta
                    // como si se hubiera ido: si no, la ventana seguía recogiendo el ratón entera (unos 150
                    // DIP de alto) hasta salir de ella, y la parte de abajo de una ventana maximizada encima
                    // del Dock (barra de estado, barra de desplazamiento) no respondía a los clics. Así se
                    // encoge en cuanto la ampliación vuelve a su sitio. (Pulsado o arrastrando, no.)
                    if d.drag.is_none() && d.pressed.is_none() && !d.over_pt(pt) {
                        d.mouse = None;
                        d.hover = None;
                        return;
                    }
                    d.mouse = Some(pt);
                    if !d.expanded { d.expanded = true; }
                    // Arrastrar lo anclado: al pasar de 5 px con el botón pulsado
                    if d.drag.is_none() {
                        if let (Some(i), Some(dn)) = (d.pressed, d.down) {
                            if (pt.x - dn.x).abs() + (pt.y - dn.y).abs() > (5.0 * d.s()) as i32 && d.items.get(i).is_some_and(|it| it.kind == Kind::Pin && !it.leaving) {
                                let (m, _, placed, _) = d.layout();
                                let at = placed.iter().find(|p| p.of == Of::Item(i));
                                let cx = at.map(|p| p.left + p.width / 2.0).unwrap_or(0.0);
                                let size0 = at.map(|p| m.icon * p.scale).unwrap_or(m.icon);
                                let x = d.mouse_dip().map(|m| m.0).unwrap_or(cx);
                                let to = d.pinned().iter().position(|&p| p == i).unwrap_or(0);
                                // Su hueco empieza abierto del todo (es el suyo) y él se levanta desde como estaba
                                let mut gaps = vec![model::Spring::at(0.0); d.pinned().len()];
                                if let Some(g) = gaps.get_mut(to) { *g = model::Spring::at(1.0); }
                                d.drag = Some(Drag { item: i, x, off: x - cx, to, gaps, lift: model::Spring::at(0.0), size0 });
                            }
                        }
                    }
                    if d.drag.is_some() { d.drag_update(); d.hover = None; } else { d.hover = d.hit(); }
                });
                // La vista previa: espera sobre una app con ventanas, la sigue de icono en icono o se va
                let (info, dragging) = with(|d| (d.hover.and_then(|i| d.pv_info(i)), d.drag.is_some())).unwrap_or((None, false));
                if dragging { cancel_preview(); } else { preview::on_dock(h, info); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                sync_window();
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                // Hacia la vista previa: el Dock se queda como estaba hasta que la tarjeta se vaya
                // (WM_DOCK_PVGONE); si no, el ratón se fue
                if preview::showing() { preview::on_dock(h, None); return LRESULT(0); }
                with(|d| if d.drag.is_none() { d.mouse = None; d.hover = None; d.pressed = None; });
                preview::on_dock(h, None);
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            preview::WM_DOCK_PVOPEN => {
                // Acabó la espera: si sigue encima de la misma app, se abre donde está ahora su icono
                let info = with(|d| d.hover.and_then(|i| d.pv_info(i))).flatten();
                match (info, preview::armed_key()) {
                    (Some(i), Some(k)) if i.key == k => preview::open_now(h, i),
                    _ => preview::on_dock(h, None),
                }
                LRESULT(0)
            }
            preview::WM_DOCK_PVGONE => {
                // Se fue la tarjeta: si el ratón ya no está en el Dock, deja de estar ampliado
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let under = WindowFromPoint(pt) == h;
                with(|d| if d.drag.is_none() {
                    if under && d.over_pt(pt) { d.mouse = Some(pt); d.hover = d.hit(); } else { d.mouse = None; d.hover = None; d.pressed = None; }
                });
                if under {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
                sync_window();
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let pt = screen_pt(h, lp);
                with(|d| {
                    d.mouse = Some(pt);
                    if d.sep_at(pt) { d.resize = Some((d.to_log(pt).1, d.opts.icon())); d.pressed = None; d.down = None; return; }
                    d.pressed = d.hit(); d.down = Some(pt);
                });
                cancel_preview();
                SetCapture(h);
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let pt = screen_pt(h, lp);
                // Fin del cambio de tamaño: se guarda y se vuelve a pedir el hueco
                if let Some(px) = with(|d| d.resize.take().map(|_| d.opts.px)).flatten() {
                    let _ = ReleaseCapture();
                    set(Set::Px(px));
                    return LRESULT(0);
                }
                let run = with(|d| {
                    d.mouse = Some(pt);
                    let pressed = d.pressed.take();
                    d.down = None;
                    if d.drag.is_some() { d.drop_drag(true); d.hover = d.hit(); return None; }
                    let at = d.hit();
                    d.hover = at;
                    match (pressed, at) { (Some(a), Some(b)) if a == b => d.click(a), _ => None }
                }).flatten();
                // (después de soltar lo arrastrado: al soltar el ratón llega WM_CAPTURECHANGED, que lo cancelaría)
                let _ = ReleaseCapture();
                if let Some(f) = run { f(); poke(); }
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                // Se perdió el ratón a medio arrastre (Alt+Tab…): se deja como estaba
                with(|d| if GetCapture() != h { d.drop_drag(false); d.pressed = None; d.down = None; });
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_DOCK_NUM => {
                // El elemento n de la fila (sin separadores, espacios ni la Papelera), como un clic
                let n = wp.0;
                let run = with(|d| {
                    let v: Vec<usize> = d.cells(true).iter().filter_map(|c| match c.1 { Of::Item(i) if !matches!(d.items[i].kind, Kind::Trash | Kind::Launchpad) && d.items[i].deco().is_none() && !d.items[i].leaving => Some(i), _ => None }).collect();
                    v.get(n).and_then(|&i| d.click(i))
                }).flatten();
                if let Some(f) = run { cancel_preview(); f(); }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                // La rueda sobre un icono pasa por sus ventanas (hacia abajo, la siguiente; hacia arriba, la de antes)
                let pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let up = ((wp.0 >> 16) & 0xFFFF) as i16 > 0;
                static ULTIMA: Mutex<Option<Instant>> = Mutex::new(None);
                let mut u = ULTIMA.lock().unwrap();
                if u.is_some_and(|t| t.elapsed() < Duration::from_millis(160)) { return LRESULT(0); }
                let target = with(|d| {
                    d.mouse = Some(pt);
                    let w: Vec<isize> = d.hit().map(|i| d.items[i].wins.iter().filter(|w| !w.min).map(|w| w.hwnd).collect()).unwrap_or_default();
                    if w.len() < 2 { return w.first().copied(); }
                    Some(if up { w[1] } else { w[w.len() - 1] })
                }).flatten();
                if let Some(t) = target { *u = Some(Instant::now()); drop(u); cancel_preview(); shell::activate(t); }
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                let pt = screen_pt(h, lp);
                let run = with(|d| { d.mouse = Some(pt); d.hit().and_then(|i| d.new_window(i)) }).flatten();
                if let Some(f) = run { f(); }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => {
                // (con el botón izquierdo pulsado o arrastrando un icono, el derecho no hace nada)
                let pt = screen_pt(h, lp);
                with(|d| { d.mouse = Some(pt); d.rdown = (d.pressed.is_none() && d.drag.is_none()).then(|| d.hit()); });
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                let pt = screen_pt(h, lp);
                // Solo si el clic derecho empezó en el Dock (no al soltar aquí uno pulsado en otra parte) y no
                // a medio arrastre ni con el izquierdo pulsado
                let ok = with(|d| d.rdown.take().is_some() && d.pressed.is_none() && d.drag.is_none()).unwrap_or(false);
                if !ok { return LRESULT(0); }
                cancel_preview();
                let Some((items, at, opened)) = with(|d| {
                    d.mouse = Some(pt);
                    let i = d.hit();
                    let (_, slab, placed, base) = d.layout();
                    let s = d.s();
                    let _ = s;
                    let x = i.and_then(|i| placed.iter().find(|p| p.of == Of::Item(i))).map(|p| p.left + p.width / 2.0).unwrap_or(d.to_log(pt).0);
                    let top = i.map(|i| base - d.metrics().icon * placed.iter().find(|p| p.of == Of::Item(i)).map(|p| p.scale).unwrap_or(1.0)).unwrap_or(slab.top);
                    d.busy = true;
                    d.hover = i;
                    (d.menu(i), d.to_scr(x, top - 8.0), i.map(|i| d.items[i].key.clone()))
                }) else { return LRESULT(0) };
                let fg = GetForegroundWindow();
                let chosen = popup_menu(&items, at);
                // Al cerrarse, el Dock sigue al ratón donde esté ahora (con el menú abierto no le llegaba). Si se
                // cerró con un clic derecho en otra app del Dock, al soltarlo sale el menú de esa (como en
                // macOS); en la misma, solo se cierra.
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                let under = WindowFromPoint(cur) == h;
                let rdown = (GetAsyncKeyState(VK_RBUTTON.0 as i32) as u16 & 0x8000) != 0;
                with(|d| {
                    d.busy = false;
                    if under && d.over_pt(cur) { d.mouse = Some(cur); d.hover = d.hit(); } else { d.mouse = None; d.hover = None; }
                    let now = d.hover.map(|i| d.items[i].key.clone());
                    d.rdown = (chosen.is_none() && rdown && under && now != opened).then_some(d.hover);
                });
                if under {
                    let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut tme);
                }
                sync_window();
                let refocus = !matches!(chosen, Some(MAct::Win(_)) | Some(MAct::New(_)) | Some(MAct::Open(_)) | Some(MAct::OpenTrash) | Some(MAct::Settings) | Some(MAct::Launchpad));
                match chosen {
                    Some(MAct::Launchpad) => crate::launchpad::alternar(),
                    Some(MAct::NoLaunchpad) => set(Set::Launchpad(false)),
                    Some(MAct::Min(_) | MAct::Max(_) | MAct::Shut(_)) => {}
                    Some(MAct::Deco(sep)) => add_deco(sep),
                    Some(MAct::Undelete) => { let _ = shell::restore_last(); }
                    Some(MAct::Win(w)) => shell::activate(w),
                    // (por su clave: mientras el menú estaba abierto la lista pudo cambiar)
                    Some(MAct::New(k)) => { if let Some(f) = with(|d| d.index(&k).and_then(|i| d.new_window(i))).flatten() { f(); } }
                    Some(MAct::Pin(k)) => { with(|d| if let Some(i) = d.index(&k) { d.pin(i); }); }
                    Some(MAct::Unpin(k)) => { with(|d| if let Some(i) = d.index(&k) { d.unpin(i); }); }
                    Some(MAct::Close(k)) => { for w in with(|d| d.index(&k).map(|i| d.items[i].wins.iter().map(|w| w.hwnd).collect::<Vec<_>>())).flatten().unwrap_or_default() { shell::close(w); } }
                    Some(MAct::Open(p)) => sys::open(&p),
                    Some(MAct::OpenTrash) => sys::open("shell:RecycleBinFolder"),
                    Some(MAct::EmptyTrash) => shell::empty_trash(),
                    Some(MAct::Magnify) => set(Set::Magnify(!opts().magnify)),
                    Some(MAct::Auto) => set(Set::Auto(!opts().autohide)),
                    Some(MAct::Settings) => settings::open_at_dock(),
                    None => {}
                }
                if refocus { crate::give_back_focus(bar_hwnd(), fg); }
                poke();
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_DOCK_BADGES => {
                let notes = NOTES.lock().unwrap().clone();
                with(|d| { d.notes = notes; d.badges(); });
                let _ = InvalidateRect(Some(h), None, false);
                LRESULT(0)
            }
            WM_DOCK_APPBAR => {
                if wp.0 as u32 == ABN_POSCHANGED { place_appbar(); }
                LRESULT(0)
            }
            WM_WINDOWPOSCHANGED => {
                if with(|d| d.reserved).unwrap_or(false) {
                    let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
                    crate::appbar(ABM_WINDOWPOSCHANGED, &mut abd);
                }
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                preview::hide(true);
                // (los iconos se piden otra vez a la escala nueva poco a poco; mientras, los de antes: sin
                // fotogramas con letras en vez de iconos)
                with(|d| { d.gpu = None; d.zone = None; d.dirty = true; });
                place_appbar();
                let _ = InvalidateRect(Some(h), None, false);
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_SETTINGCHANGE => {
                // Tema claro u oscuro, área de trabajo…
                // (si cambió el tema, el Dock y la tarjeta se funden al nuevo: ver step)
                with(|d| d.light = popup::light_theme());
                let _ = InvalidateRect(Some(h), None, false);
                DefWindowProcW(h, msg, wp, lp)
            }
            WM_QUERYENDSESSION => LRESULT(1),
            WM_ENDSESSION => {
                // Se apaga o se cierra la sesión: la barra de Windows vuelve como estaba
                if wp.0 != 0 { taskbar::restore(); }
                LRESULT(0)
            }
            m if m != 0 && with(|d| d.shell_msg == m).unwrap_or(false) => {
                // HSHELL_FLASH (una ventana parpadea en la barra de tareas): su icono pide atención. Ventanas
                // que se abren, se cierran o se activan: se mira enseguida (el salto de abrir para antes)
                const HSHELL_FLASH: usize = 0x8006;
                match wp.0 {
                    HSHELL_FLASH => { with(|d| d.attention(lp.0)); sync_visible(); let _ = InvalidateRect(Some(h), None, false); }
                    1 | 2 | 4 | 0x8004 => poke(),
                    _ => {}
                }
                LRESULT(0)
            }
            m if m == RegisterWindowMessageW(w!("TaskbarCreated")) => {
                // El Explorador se reinició: el hueco se pide otra vez y su barra se vuelve a esconder
                with(|d| d.reserved = false);
                place_appbar();
                if opts().hide_taskbar && active(&opts()) { taskbar::hide(); }
                LRESULT(0)
            }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

// ---------------------------------------------------------------- avisos (un hilo que se para con el Dock)
static NOTES: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());
type Stop = std::sync::Arc<(Mutex<bool>, Condvar)>;
static WORKER: Mutex<Option<(std::thread::JoinHandle<()>, Stop)>> = Mutex::new(None);
static WORKER_ON: AtomicBool = AtomicBool::new(false);

fn start_badges(h: HWND) {
    if WORKER_ON.swap(true, Ordering::SeqCst) { return; }
    let stop: Stop = std::sync::Arc::new((Mutex::new(false), Condvar::new()));
    let st = stop.clone();
    let hv = h.0 as isize;
    let j = std::thread::Builder::new().name("dock-avisos".into()).stack_size(512 * 1024).spawn(move || {
        unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
        let mut last: Option<Vec<(String, u32)>> = None;
        loop {
            let now = shell::notif_counts();
            // Sin permiso para leerlos: se vuelve a mirar de higos a brevas
            let wait = if now.is_some() { 8 } else { 60 };
            let v = now.unwrap_or_default();
            if last.as_ref() != Some(&v) {
                *NOTES.lock().unwrap() = v.clone();
                last = Some(v);
                unsafe { let _ = PostMessageW(Some(HWND(hv as _)), WM_DOCK_BADGES, WPARAM(0), LPARAM(0)); }
            }
            let (m, cv) = &*st;
            let g = m.lock().unwrap();
            let (g, _) = cv.wait_timeout_while(g, Duration::from_secs(wait), |s| !*s).unwrap();
            if *g { break; }
        }
    });
    match j {
        Ok(j) => *WORKER.lock().unwrap() = Some((j, stop)),
        Err(_) => WORKER_ON.store(false, Ordering::SeqCst),
    }
}

fn stop_badges() {
    let w = WORKER.lock().unwrap().take();
    if let Some((j, st)) = w {
        *st.0.lock().unwrap() = true;
        st.1.notify_all();
        // Se espera a que acabe (como mucho un segundo: si Windows tardara en contestar, no se bloquea
        // la salida)
        let t = Instant::now();
        while !j.is_finished() && t.elapsed() < Duration::from_secs(1) { std::thread::sleep(Duration::from_millis(10)); }
        if j.is_finished() { let _ = j.join(); }
    }
    WORKER_ON.store(false, Ordering::SeqCst);
    NOTES.lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colocacion_de_la_fila() {
        let m = Metrics::of(48.0);
        let cells = vec![(Slot::Icon(1.0), Of::Item(0)), (Slot::Icon(1.0), Of::Item(1)), (Slot::Sep(1.0), Of::Sep), (Slot::Icon(1.0), Of::Item(2))];
        let (slab, placed, base) = place(&cells, &m, 500.0, 200.0, 0.0, None, 0.0);
        // Centrada, apoyada a MARGIN del suelo y con la línea de los iconos dentro de la placa
        assert!(((slab.left + slab.right) / 2.0 - 500.0).abs() < 1e-3);
        assert!((slab.bottom - (200.0 - MARGIN)).abs() < 1e-3);
        assert!((slab.bottom - slab.top - m.h).abs() < 1e-3);
        assert!((slab.bottom - base - m.pad_y).abs() < 1e-3);
        assert_eq!(placed.len(), 4);
        assert!((placed[0].left - (slab.left + m.pad)).abs() < 1e-3);
        // Escondido (ocultación automática): baja entero
        let (s2, _, _) = place(&cells, &m, 500.0, 200.0, m.h + MARGIN, None, 0.0);
        assert!(s2.top >= 200.0 - 1e-3);
        // Con ampliación la placa crece, pero el centro de la fila sigue cerca
        let mx = placed[1].left + placed[1].width / 2.0;
        let (s3, p3, _) = place(&cells, &m, 500.0, 200.0, 0.0, Some(mx), MAG);
        assert!(s3.right - s3.left > slab.right - slab.left);
        assert!(p3[1].scale > 1.0 + MAG * 0.9 && p3[2].scale == 1.0);
        assert!(((mx - p3[1].left) / p3[1].width - 0.5).abs() < 1e-3);
    }
}
