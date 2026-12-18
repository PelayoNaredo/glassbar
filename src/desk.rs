//! Desktop widgets: large dark-glass cards just above the wallpaper, below every window. Dragged
//! anywhere with grid snapping; positions saved in `%APPDATA%\glassbar\widgets.ini`.

use super::*;
use deskw::Widget;
use popup::Ui;

/// Offscreen render of the widgets for checking them (`MACBAR_WIDGETSHOT`).
pub mod shot;
/// "Arrange widgets": non-overlapping grid, anchoring, undo and auto-arrange.
pub mod arrange;
/// Grid measurements in physical pixels (cell, gap, step and window per size).
pub mod grid;
/// Floating trash shown while dragging a widget (drop on it to remove).
mod trash;
/// Smart stacks: several same-size widgets in one slot (wheel to flip, hourly rotation).
pub mod stack;
pub(crate) mod trace;

/// Snap without the grid ("snap to grid while moving" off): the corner lands on 8-DIP steps.
const SNAP: f32 = 8.0;
const TIMER_SEC: usize = 1;
const TIMER_FRAME: usize = 2;
const TIMER_FADE: usize = 3;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Calendar, Weather, Music, System, Storage, Projects, Phone, Visual, Photos, Clocks, Todo, Countdown, News, Stocks, Custom, Notes, Links, Habits, Batteries, Network, ScreenTime, GitHub }
pub(crate) const ALL: [Kind; 22] = [Kind::Calendar, Kind::Weather, Kind::Music, Kind::System, Kind::Storage, Kind::Projects, Kind::Phone, Kind::Visual, Kind::Photos, Kind::Clocks, Kind::Todo, Kind::Countdown, Kind::News, Kind::Stocks, Kind::Custom, Kind::Notes, Kind::Links, Kind::Habits, Kind::Batteries, Kind::Network, Kind::ScreenTime, Kind::GitHub];
/// Widgets added later: they start removed so they don't pop up after an update.
const NEW_OFF: [Kind; 15] = [Kind::Visual, Kind::Photos, Kind::Clocks, Kind::Todo, Kind::Countdown, Kind::News, Kind::Stocks, Kind::Custom, Kind::Notes, Kind::Links, Kind::Habits, Kind::Batteries, Kind::Network, Kind::ScreenTime, Kind::GitHub];
/// The `NEW_OFF` ones that already existed with the `nuevos_v2` marker (those users already chose).
const NEW_OFF_V2: [Kind; 2] = [Kind::Visual, Kind::Photos];
/// The ones that existed with `nuevos_v3`.
const NEW_OFF_V3: [Kind; 5] = [Kind::Visual, Kind::Photos, Kind::Clocks, Kind::Todo, Kind::Countdown];
/// The ones that existed with `nuevos_v4`.
const NEW_OFF_V4: [Kind; 7] = [Kind::Visual, Kind::Photos, Kind::Clocks, Kind::Todo, Kind::Countdown, Kind::News, Kind::Stocks];
/// The ones that existed with `nuevos_v5` (Custom shipped with it).
const NEW_OFF_V5: [Kind; 8] = [Kind::Visual, Kind::Photos, Kind::Clocks, Kind::Todo, Kind::Countdown, Kind::News, Kind::Stocks, Kind::Custom];

impl Kind {
    pub(crate) fn key(self) -> &'static str {
        match self { Kind::Calendar => "calendario", Kind::Weather => "tiempo", Kind::Music => "musica", Kind::System => "sistema", Kind::Storage => "almacenamiento", Kind::Projects => "proyectos", Kind::Phone => "movil", Kind::Visual => "visualizador", Kind::Photos => "fotos", Kind::Clocks => "relojes", Kind::Todo => "tareas", Kind::Countdown => "cuentaatras", Kind::News => "noticias", Kind::Stocks => "bolsa", Kind::Custom => "propios", Kind::Notes => "notas", Kind::Links => "enlaces", Kind::Habits => "habitos", Kind::Batteries => "baterias", Kind::Network => "red", Kind::ScreenTime => "pantalla", Kind::GitHub => "github" }
    }
    pub(crate) fn label(self) -> &'static str {
        i18n::t(match self { Kind::Calendar => "Calendario", Kind::Weather => "Tiempo", Kind::Music => "Música", Kind::System => "Sistema", Kind::Storage => "Almacenamiento y papelera", Kind::Projects => "Proyectos", Kind::Phone => "Móvil (Enlace Móvil)", Kind::Visual => "Visualizador de audio", Kind::Photos => "Marco de fotos", Kind::Clocks => "Relojes del mundo", Kind::Todo => "Tareas", Kind::Countdown => "Cuenta atrás", Kind::News => "Noticias", Kind::Stocks => "Bolsa", Kind::Custom => "Widgets propios", Kind::Notes => "Notas", Kind::Links => "Enlaces y carpetas", Kind::Habits => "Hábitos", Kind::Batteries => "Baterías", Kind::Network => "Red", Kind::ScreenTime => "Tiempo de pantalla", Kind::GitHub => "GitHub" })
    }
}

/// Style: floating (no background or border, the default) or dark-glass cards.
static FLOAT: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
pub fn floating() -> bool {
    let v = FLOAT.load(Ordering::Relaxed);
    if v >= 0 { return v == 1; }
    let f = ini_get(&ini(), "estilo").map(|s| s != "tarjeta").unwrap_or(true);
    FLOAT.store(f as i8, Ordering::Relaxed);
    f
}

/// Window corners and border per style (floating: no rounded corners, no Windows border).
fn apply_style(hwnd: HWND) {
    unsafe {
        let fl = floating();
        let round: i32 = if fl { 1 } else { 2 }; // DWMWCP_DONOTROUND / DWMWCP_ROUND
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let border: u32 = if fl { 0xFFFF_FFFE } else { 0xFFFF_FFFF }; // DWMWA_COLOR_NONE / DWMWA_COLOR_DEFAULT
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &border as *const _ as _, 4);
    }
}

/// Switches between floating and cards (widget right-click or Settings window).
pub fn toggle_style() {
    let fl = !floating();
    FLOAT.store(fl as i8, Ordering::Relaxed);
    let txt = ini();
    let line = format!("estilo = {}", if fl { "flotante" } else { "tarjeta" });
    let mut out: Vec<String> = txt.lines().filter(|l| !l.trim_start().starts_with("estilo")).map(str::to_string).collect();
    out.push(line);
    ini_write(out.join("\n") + "\n");
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { apply_style(h); unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

/// Everything a bit smaller than the original design (drawn in DIP and scaled as a whole).
pub(crate) const ZOOM: f32 = 0.86;

/// Widget pixel scale: monitor scale times widget size.
fn scale(hwnd: HWND) -> f32 { scale_of(hwnd) * ZOOM }

/// Widget fonts (larger than the panel ones).
pub struct DFonts {
    pub huge: IDWriteTextFormat,
    pub big: IDWriteTextFormat,
    pub title: IDWriteTextFormat,
    pub glyph_m: IDWriteTextFormat,
    pub glyph_l: IDWriteTextFormat,
}

struct Dw {
    hwnd: HWND,
    kind: Kind,
    target: Option<Gpu>,
    dw: IDWriteFactory,
    cache: RefCell<Caches>,
    f: popup::Fonts,
    d: DFonts,
    hits: Vec<(D2D_RECT_F, u32)>,
    hover: Option<u32>,
    glow: HashMap<u32, f32>,
    last_paint: Instant,
    born: Instant,
    w: Box<dyn Widget>,
    /// Drag in progress: (cursor at start, window corner at start, has moved)
    drag: Option<(POINT, POINT, bool)>,
    /// Right button held (so it isn't taken for a drag)
    rdown: bool,
    /// Zone pressed with the left button, and its animated press depth (0..1)
    pressed: Option<u32>,
    press: HashMap<u32, f32>,
    /// Lift while dragging (0..1): content grows slightly, as if picked up
    lift: f32,
    /// Glide into its grid slot after drop: (from, to, start)
    glide: Option<(POINT, POINT, Instant)>,
    /// Spring travel to its new slot when arranging (see `arrange`): (from, to, cascade start)
    slide: Option<(POINT, POINT, Instant)>,
    /// Being removed: shrinks and fades before closing
    dying: Option<Instant>,
    /// Static layer (window canvas it was created with, the bitmap, whether it rendered ok), its caches and zones
    layer: Option<(Option<windows::core::IUnknown>, ID2D1BitmapRenderTarget, bool)>,
    lcache: RefCell<Caches>,
    layer_hits: Vec<(D2D_RECT_F, u32)>,
    /// Mouse inside the widget (DIP; negative when outside)
    mouse: (f32, f32),
    /// Light background behind: dark text. `ink` animates (0..1) toward that target.
    light: bool,
    ink: f32,
    lum_n: u32,
    /// Real window size (DIP, from its `Sz` at creation) and the size the widget lays out at
    /// (equal if responsive; otherwise its legacy size, scaled to fit)
    dims: (f32, f32),
    ldims: (f32, f32),
    /// Resize in progress (spring from old rect to new)
    morph: Option<Morph>,
    /// Corner grip: mouse over it and its animated glow (0..1)
    grip_on: bool,
    grip: f32,
    /// Grip drag in progress
    resize: Option<Resize>,
    /// Snap guide while dragging (ghost outline of where it will land)
    guide: Option<HWND>,
    /// Stack swap in progress (vertical slide, see `pila`)
    swap: Option<stack::Swap>,
    /// Accumulated wheel (touchpads send small deltas) for flipping the stack
    wheel_acc: i32,
}

/// Resize-grip drag: window corner, snapped target size, ghost outline window, and whether it is a
/// test (`MACBAR_SZ_GHOST`: no mouse, it stays up).
#[derive(Clone, Copy)]
struct Resize { origin: POINT, target: Sz, ghost: HWND, fake: bool }

/// Side of the grip zone in the bottom-right corner (DIP).
const GRIP: f32 = 22.0;
const TIMER_RESIZE: usize = 5;

/// Scale and offset that fit layout `l` (centred, undistorted) into size `d`.
fn fit(d: (f32, f32), l: (f32, f32)) -> (f32, f32, f32) {
    let k = (d.0 / l.0).min(d.1 / l.1);
    if (k - 1.0).abs() < 1e-4 && (d.0 - l.0).abs() < 0.5 && (d.1 - l.1).abs() < 0.5 { return (1.0, 0.0, 0.0); }
    (k, (d.0 - l.0 * k) / 2.0, (d.1 - l.1 * k) / 2.0)
}

impl Dw {
    /// Window DIP to widget layout DIP.
    fn to_lay(&self, x: f32, y: f32) -> (f32, f32) {
        if x < 0.0 && y < 0.0 { return (x, y); }
        let (k, ox, oy) = fit(self.dims, self.ldims);
        ((x - ox) / k, (y - oy) / k)
    }
}

thread_local! {
    static DESKS: RefCell<Vec<Dw>> = const { RefCell::new(Vec::new()) };
    /// Press depth of each zone of the widget being painted (read by widgets when drawing buttons)
    static PRESS_NOW: RefCell<HashMap<u32, f32>> = RefCell::new(HashMap::new());
    /// Milliseconds until the next frame requested by the last paint
    static FAST: std::cell::Cell<u32> = const { std::cell::Cell::new(33) };
    static ENDDRAW_MS: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// Point of the last click inside the widget (DIP), for things that depend on where it was pressed
    static CLICK_AT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
    /// Mouse position inside the widget (DIP), for probes that follow it
    static MOUSE_AT: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((-1.0, -1.0)) };
}

/// Where the last click inside the widget happened (DIP).
pub fn click_at() -> (f32, f32) { CLICK_AT.with(|c| c.get()) }

/// Where the mouse is inside the widget being painted (DIP; negative when outside).
pub fn mouse_at() -> (f32, f32) { MOUSE_AT.with(|c| c.get()) }

/// How far a widget zone is pressed (0 = released, 1 = fully pressed).
pub fn press(id: u32) -> f32 { PRESS_NOW.with(|p| p.borrow().get(&id).copied().unwrap_or(0.0)) }

const TIMER_GLIDE: usize = 4;
const GLIDE_S: f32 = 0.22;
const DIE_S: f32 = 0.24;

fn ini_path() -> String { sys::config_dir() + "\\widgets.ini" }

/// Offscreen render in progress (`MACBAR_WIDGETSHOT`, see `shot.rs`): widgets.ini is neither read
/// (defaults everywhere) nor, above all, written.
static SHOT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn shot() -> bool { SHOT.load(Ordering::Relaxed) }
/// Offscreen render, empty-state pass (`MACBAR_WIDGETSHOT_VACIO=1`): nothing playing, no dates,
/// no projects, no forecast, and no network in Stocks and News.
pub fn shot_empty() -> bool { shot() && std::env::var_os("MACBAR_WIDGETSHOT_VACIO").is_some() }
/// On the clean desktop shot (`MACBAR_WIDGETSHOT_ESCRITORIO`) the time is pinned to 9:41.
static SHOT_941: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn set_shot_941(on: bool) { SHOT_941.store(on, Ordering::Relaxed); }
/// Local time; on the clean desktop shot, 9:41 today.
pub fn local_now() -> windows::Win32::Foundation::SYSTEMTIME {
    let mut t = unsafe { GetLocalTime() };
    if shot() && SHOT_941.load(Ordering::Relaxed) { t.wHour = 9; t.wMinute = 41; t.wSecond = 0; t.wMilliseconds = 0; }
    t
}

/// The last `ini()` couldn't read widgets.ini: writing what it returned would wipe it.
static INI_UNREADABLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn ini() -> String {
    if shot() { return String::new(); }
    let r = sys::read_text(ini_path());
    INI_UNREADABLE.store(r.is_err(), Ordering::Relaxed);
    r.unwrap_or_default()
}

/// Writes widgets.ini (never during the offscreen render).
fn ini_write(s: String) {
    // (stacks are re-read from what was written)
    stack::forget_cache();
    // (nor in the arrange visual test, `MACBAR_ARRANGE`)
    if shot() || arrange::env_test() { return; }
    if INI_UNREADABLE.load(Ordering::Relaxed) { sys::log_error("widgets.ini no se pudo leer (no se escribe)", &"lectura fallida"); return; }
    if let Err(e) = sys::write_atomic(ini_path(), s.as_bytes()) { sys::log_error("widgets.ini no se pudo escribir", &e); }
}

fn ini_get(txt: &str, k: &str) -> Option<String> {
    txt.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()))
}

/// First run (setup wizard): widgets on or off, before the bar starts.
pub fn prepare(on: bool) {
    let txt = ini();
    let mut out = format!("activados = {}\n", on as u8);
    for l in txt.lines().filter(|l| ini_get(l, "activados").is_none()) { out.push_str(l); out.push('\n'); }
    ini_write(out);
}

/// Enabled? (default yes)
pub fn enabled() -> bool { ini_get(&ini(), "activados").map(|v| v != "0").unwrap_or(true) }

/// Saves state: enabled, removed widgets and positions of placed ones. Positions of absent ones are
/// kept so they return to the same place.
fn save(enabled: bool) {
    let old = ini();
    let mut out = format!("activados = {}\n", if enabled { 1 } else { 0 });
    let hidden: Vec<&str> = ALL.iter().filter(|k| is_hidden_in(&old, **k) && !shown(**k)).map(|k| k.key()).collect();
    let hidden: Vec<&str> = if enabled { hidden } else { ALL.iter().filter(|k| is_hidden_in(&old, **k)).map(|k| k.key()).collect() };
    out += &format!("ocultos = {}\n", hidden.join(","));
    out += &format!("estilo = {}\n", if floating() { "flotante" } else { "tarjeta" });
    for k in ALL {
        // (one being retired doesn't count: during a resize or design change both coexist)
        let live = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(w.hwnd, &mut r); } (r.left, r.top) }));
        match live {
            Some((x, y)) => out += &format!("{} = {x},{y}\n", pos_key(k)),
            None => if let Some(v) = ini_get(&old, &pos_key(k)) { out += &format!("{} = {v}\n", pos_key(k)); },
        }
        // Stored size (or the one migrated from v0.5); never the one forced by MACBAR_SZ
        out += &format!("tam_{} = {}\n", k.key(), sz_stored(k).key());
    }
        // Layout for this monitor setup (to restore it on reconnect, see `arrange`)
    let screens = if enabled { arrange::screens_entry() } else { None };
    if let Some((k, v)) = &screens { out += &format!("{k} = {v}\n"); }
    // Other keys (text, fotos_carpeta, relojes, cuenta_atras, nuevos_v3…) are kept as is
    let ours: Vec<String> = ["activados", "ocultos", "estilo"].iter().map(|s| s.to_string()).chain(ALL.iter().map(|k| pos_key(*k))).chain(ALL.iter().map(|k| format!("tam_{}", k.key()))).chain(screens.map(|s| s.0)).collect();
    for l in old.lines() {
        let key = l.split('=').next().unwrap_or("").trim();
        if l.trim().is_empty() || (l.contains('=') && ours.iter().any(|o| o == key)) { continue; }
        out += l;
        out.push('\n');
    }
    ini_write(out);
}

fn is_hidden_in(txt: &str, k: Kind) -> bool { ini_get(txt, "ocultos").is_some_and(|v| v.split(',').any(|s| s.trim() == k.key())) }

/// Placed? (also when parked in a visible stack)
fn shown(k: Kind) -> bool { DESKS.with(|d| d.borrow().iter().any(|w| w.kind == k && w.dying.is_none())) || stack::parked_shown(k) }

/// Any widget placed (not counting those being retired)?
fn any_live() -> bool { DESKS.with(|d| d.borrow().iter().any(|w| w.dying.is_none())) }

/// Tells the data threads which sources the placed widgets read.
fn sync_data_needs() {
    let mut kinds: Vec<Kind> = DESKS.with(|d| d.borrow().iter().map(|w| w.kind).collect());
    // Widgets parked in a shown stack keep their data fresh for when they rotate in
    for p in stack::load() { if p.kinds.iter().any(|k| kinds.contains(k)) { kinds.extend(p.kinds); } }
    deskdata::set_needs(deskdata::needs_of(&kinds));
    deskw4::set_screen_tracking(kinds.contains(&Kind::ScreenTime));
}

/// Removes a widget with its exit animation (closes itself when done).
fn retire(h: HWND) {
    with_dw(h, |w| { if w.dying.is_none() { w.dying = Some(Instant::now()); } });
    unsafe { crate::vsync::animate(h, TIMER_FADE); }
}

/// Sets (or adds) `k = v` in widgets.ini (used by the theme importer).
pub fn set_ini_value(k: &str, v: &str) {
    let mut out: Vec<String> = ini().lines().filter(|l| l.trim().strip_prefix(k).is_none_or(|r| !r.trim_start().starts_with('='))).map(str::to_string).collect();
    // A value must never split the line and smuggle in another key
    let v: String = v.chars().map(|c| if c == '\r' || c == '\n' || c.is_control() { ' ' } else { c }).collect();
    out.push(format!("{k} = {v}"));
    ini_write(out.join("\n") + "\n");
}

/// Sets (or adds) several widgets.ini keys at once.
pub(crate) fn set_ini_values(kv: &[(String, String)]) {
    let mut out: Vec<String> = ini().lines().filter(|l| { let key = l.split('=').next().unwrap_or("").trim(); !(l.contains('=') && kv.iter().any(|(k, _)| k == key)) }).map(str::to_string).collect();
    for (k, v) in kv {
        let v: String = v.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        out.push(format!("{k} = {v}"));
    }
    ini_write(out.join("\n") + "\n");
}

/// Presentation mode: widgets hide (without being removed) and come back as they were.
pub fn set_hidden(hide: bool) {
    // Still hidden on the icons face
    let hide = hide || faces::AWAY.load(Ordering::Relaxed);
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { unsafe { let _ = ShowWindow(h, if hide { SW_HIDE } else { SW_SHOWNOACTIVATE }); } }
    if !hide { restack(); }
}

/// widgets.ini value.
pub fn ini_value(k: &str) -> Option<String> { ini_get(&ini(), k).map(|v| v.to_string()) }

/// Desktop icons view (the one sent "show or hide icons").
pub fn shell_view() -> Option<HWND> {
    unsafe { FindWindowExW(Some(desktop_window()), None, w!("SHELLDLL_DefView"), None).ok().filter(|h| !h.0.is_null()) }
}

/// Brought back into view to animate in (widgets face).
pub fn show_all() {
    if crate::profiles::presenting() { return; }
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| w.hwnd).collect());
    for h in all { unsafe { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); } }
    restack();
}

/// Number of placed widgets.
pub fn count() -> usize { DESKS.with(|d| d.borrow().len()) }

/// Hides the widget windows (icons face, once they finish moving away).
pub fn hide_all() {
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { unsafe { let _ = ShowWindow(h, SW_HIDE); } }
}

/// Face transition animated by Windows composition (offset, scale, opacity per widget) with no
/// repaint: runs at display rate with no CPU. Each widget slides toward its screen side, staggered.
pub fn animate_all() {
    use windows::Win32::Graphics::DirectComposition::*;
    let away = faces::AWAY.load(Ordering::Relaxed);
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let items: Vec<(IDCompositionVisual, f32, f32, f32, f32)> = DESKS.with(|d| d.borrow().iter().filter_map(|w| {
        let g = w.target.as_ref()?;
        let mut r = RECT::default();
        unsafe { let _ = GetWindowRect(w.hwnd, &mut r); }
        let side = if (r.left + r.right) / 2 < sw / 2 { -1.0 } else { 1.0 };
        Some((g._visual.clone(), (r.right - r.left) as f32, (r.bottom - r.top) as f32, side, scale(w.hwnd)))
    }).collect());
    SHARED.with(|sh| {
        let sh = sh.borrow();
        let Some(sh) = sh.as_ref() else { return };
        unsafe {
            // Curve from `a` to `b` starting at `delay` s lasting `dur` s: smoothstep when leaving,
            // ease-out when returning
            let curve = |a: f32, b: f32, delay: f64| -> Option<IDCompositionAnimation> {
                let an = sh.dcomp.CreateAnimation().ok()?;
                let (d, t) = (b - a, faces::SLIDE_S);
                an.AddCubic(0.0, a, 0.0, 0.0, 0.0).ok()?;
                if away { an.AddCubic(delay, a, 0.0, 3.0 * d / (t * t), -2.0 * d / (t * t * t)).ok()?; }
                else { an.AddCubic(delay, a, 3.0 * d / t, -3.0 * d / (t * t), d / (t * t * t)).ok()?; }
                an.End(delay + t as f64, b).ok()?;
                Some(an)
            };
            for (i, (v, w, h, side, s)) in items.into_iter().enumerate() {
                let delay = i as f64 * faces::STAGGER_S as f64;
                let (from, to) = if away { (0.0, 1.0) } else { (1.0, 0.0) };
                // Short shift toward its side (the window clips the overflow: small and fading)
                let dx = side * 22.0 * s;
                if let Some(an) = curve(dx * from, dx * to, delay) { let _ = v.SetOffsetX(&an); }
                // Slightly smaller (from its centre) and faded
                if let Ok(st) = sh.dcomp.CreateScaleTransform() {
                    let _ = st.SetCenterX2(w / 2.0);
                    let _ = st.SetCenterY2(h / 2.0);
                    if let Some(an) = curve(1.0 - 0.08 * from, 1.0 - 0.08 * to, delay) { let _ = st.SetScaleX(&an); let _ = st.SetScaleY(&an); }
                    let _ = v.SetTransform(&st);
                }
                if let Ok(eg) = sh.dcomp.CreateEffectGroup() {
                    if let Some(an) = curve(1.0 - from, 1.0 - to, delay) { let _ = eg.SetOpacity(&an); }
                    let _ = v.SetEffect(&eg);
                }
            }
            let _ = sh.dcomp.Commit();
        }
    });
}

/// For the menu: each widget's name and whether it is placed.
pub fn menu_items() -> Vec<(&'static str, bool)> { ALL.iter().map(|k| (k.label(), shown(*k))).collect() }

/// Turns widgets on or off from the bar menu.
pub fn toggle() {
    if !any_live() {
        save(true);
        start();
    } else {
        save(false);
        // All leave at once with their exit animation
        let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
        for h in all { retire(h); }
    }
}

/// Is widget `i` of `ALL` placed?
pub fn placed(i: usize) -> bool { ALL.get(i).is_some_and(|k| shown(*k)) }

/// Places widget `i` (if absent) centred on screen point (x, y): dropped from the gallery. Lands on
/// the grid without overlapping others, like a manual move.
pub fn drop_at(i: usize, x: i32, y: i32) {
    let Some(&k) = ALL.get(i) else { return };
    if shown(k) { return; }
    let (_, ms) = monitor_at(x, y);
    let (w, h) = grid::size_px(sz(k), ms);
    set_ini_value(&pos_key(k), &format!("{},{}", x - w / 2, y - h / 2));
    toggle_kind(i);
}

/// Places or removes one widget (bar menu or widget right-click).
pub fn toggle_kind(i: usize) {
    let Some(&k) = ALL.get(i) else { return };
    // In a stack: leaves it (if it was in front, the next one comes in)
    if stack::remove(k) { arrange::after_change(); return; }
    let txt = ini();
    if let Some(h) = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k).map(|w| w.hwnd)) {
        // Save its spot before removing so it returns to the same place
        save(true);
        let mut hidden: Vec<String> = ini_get(&txt, "ocultos").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        hidden.push(k.key().to_string());
        retire(h);
        let new = ini().lines().map(|l| if l.trim_start().starts_with("ocultos") { format!("ocultos = {}", hidden.join(",")) } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        ini_write(new + "\n");
    } else {
        let hidden: Vec<String> = ini_get(&txt, "ocultos").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty() && s != k.key()).collect()).unwrap_or_default();
        let new = txt.lines().map(|l| if l.trim_start().starts_with("ocultos") { format!("ocultos = {}", hidden.join(",")) } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        ini_write(new + "\n");
        if !any_live() { save(true); start(); } else { place(k, 0); save(true); }
    }
    // No arrangement left to undo; with auto-arrange on, it re-arranges
    arrange::after_change();
}

// ---- Per-virtual-desktop widgets: each desktop stores its removed widgets (`vd_<id> = …`, like
// `ocultos`); positions are shared.

/// Different on each virtual desktop? (default: same on all)
pub fn per_desktop() -> bool { ini_get(&ini(), "por_escritorio").is_some_and(|v| v == "1") }

pub fn set_per_desktop(on: bool) {
    set_ini_value("por_escritorio", if on { "1" } else { "0" });
    // The current set belongs to this desktop (and seeds desktops that have none yet)
    if on { if let Some(id) = crate::live::desktop_id() { vd_remember(&id); } }
}

thread_local! { static VD_LAST: RefCell<Option<String>> = const { RefCell::new(None) }; }

fn vd_key(id: &str) -> String { format!("vd_{id}") }

/// Records the currently removed widgets as this desktop's set (and marks it as current).
fn vd_remember(id: &str) {
    let hid = ini_get(&ini(), "ocultos").unwrap_or_default();
    set_ini_value(&vd_key(id), &hid);
    set_ini_value("vd_actual", id);
}

/// Virtual desktop changed (or first time it is known).
pub fn virtual_desktop_changed() {
    let Some(new) = crate::live::desktop_id() else { return };
    // At startup the previous one is unknown: use the last recorded one (changes made before closing
    // belong to it, not to the desktop we open on now)
    let old = VD_LAST.with(|v| v.replace(Some(new.clone()))).or_else(|| ini_get(&ini(), "vd_actual"));
    if !per_desktop() || !enabled() { return; }
    if old.as_deref() == Some(new.as_str()) { vd_remember(&new); return; }
    if let Some(o) = &old { vd_remember(o); }
    match ini_get(&ini(), &vd_key(&new)) {
        Some(list) => { vd_apply(&list); set_ini_value("vd_actual", &new); }
        // A new desktop starts with what was there
        None => vd_remember(&new),
    }
}

/// Leaves placed exactly those not in `hidden` (comma-separated keys).
fn vd_apply(hidden: &str) {
    let want: Vec<&str> = hidden.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    // First save current spots so they return to the same place
    if any_live() { save(true); }
    set_ini_value("ocultos", &want.join(","));
    // With none placed, the normal startup already places the right ones
    if !any_live() { start(); return; }
    for k in ALL {
        let live = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd));
        match (live, want.contains(&k.key())) {
            (Some(h), true) => retire(h),
            (None, false) => place(k, 0),
            _ => {}
        }
    }
    save(true);
}

/// Desktop window (the one holding the icons): widgets sit just above it.
fn desktop_window() -> HWND {
    unsafe {
        let pm = FindWindowW(w!("Progman"), None).unwrap_or_default();
        if FindWindowExW(Some(pm), None, w!("SHELLDLL_DefView"), None).is_ok_and(|h| !h.0.is_null()) { return pm; }
        let mut after: Option<HWND> = None;
        while let Ok(ww) = FindWindowExW(None, after, w!("WorkerW"), None) {
            if ww.0.is_null() { break; }
            if FindWindowExW(Some(ww), None, w!("SHELLDLL_DefView"), None).is_ok_and(|h| !h.0.is_null()) { return ww; }
            after = Some(ww);
        }
        pm
    }
}

fn is_desk(h: HWND) -> bool { DESKS.with(|d| d.borrow().iter().any(|w| w.hwnd == h)) }

/// Puts them back above the wallpaper (after "Show desktop" or if something moved them).
pub fn restack() {
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all {
        unsafe {
            if !IsWindowVisible(h).as_bool() && !faces::AWAY.load(Ordering::Relaxed) { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Fully covered by a window above it? (then it isn't painted or animated)
fn covered_w(hwnd: HWND) -> bool {
    if FULLSCREEN.load(Ordering::Relaxed) { return true; }
    unsafe {
        let mut me = RECT::default();
        if GetWindowRect(hwnd, &mut me).is_err() { return false; }
        // Visual test: widgets on top of everything
        if std::env::var_os("MACBAR_WIDGETS").is_some() { return false; }
        with_app_rects(|v| v.iter().any(|r| r.left <= me.left && r.top <= me.top && r.right >= me.right && r.bottom >= me.bottom))
    }
}

thread_local! {
    /// Rects of the visible app windows, and when they were read.
    static APPS: RefCell<(Option<Instant>, Vec<RECT>)> = const { RefCell::new((None, Vec::new())) };
}

/// Visible app windows (all of them are above the widgets), read at most every 0.3 s: each widget walking
/// every window of the system on every frame and every second was most of the idle cost.
fn with_app_rects<R>(f: impl FnOnce(&[RECT]) -> R) -> R {
    APPS.with(|a| {
        let mut a = a.borrow_mut();
        if a.0.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
            a.1.clear();
            unsafe { let _ = EnumWindows(Some(add_app_rect), LPARAM(&mut a.1 as *mut Vec<RECT> as isize)); }
            a.0 = Some(Instant::now());
        }
        f(&a.1)
    })
}

/// The active window changed: read them again next time.
pub fn forget_app_rects() { APPS.with(|a| a.borrow_mut().0 = None); }

unsafe extern "system" fn add_app_rect(h: HWND, lp: LPARAM) -> windows::core::BOOL {
    unsafe {
        if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() || h == bar_hwnd() { return true.into(); }
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        let st = GetWindowLongW(h, GWL_STYLE) as u32;
        // Only real app windows count: system layers (NVIDIA overlays, Click to Do, toasts…)
        // are transparent or frameless tool windows
        let app = ex & WS_EX_TOOLWINDOW.0 == 0 && ex & WS_EX_NOACTIVATE.0 == 0 && !(ex & WS_EX_LAYERED.0 != 0 && ex & WS_EX_TRANSPARENT.0 != 0)
            && (st & WS_CAPTION.0 == WS_CAPTION.0 || IsZoomed(h).as_bool());
        let (mut r, mut cloak) = (RECT::default(), 0u32);
        if app && GetWindowRect(h, &mut r).is_ok() {
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
            if cloak == 0 { (*(lp.0 as *mut Vec<RECT>)).push(r); }
        }
        true.into()
    }
}

/// Are all covered?
pub fn covered() -> bool {
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    all.iter().all(|h| covered_w(*h))
}

/// Widget data threads and window classes (once; also when applying a profile with widgets off).
fn ensure_ready() {
    deskdata::start();
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: w!("GlassbarDesk"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap(), ..Default::default() };
        RegisterClassW(&wc);
        let gc = WNDCLASSW { lpfnWndProc: Some(ghost_proc), hInstance: hinst.into(), lpszClassName: w!("GlassbarDeskGhost"), hCursor: LoadCursorW(None, IDC_SIZENWSE).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&gc);
        trash::register(hinst.into());
    });
}

pub fn start() {
    if !enabled() || any_live() { return; }
    ensure_ready();
    // First run with new widgets: they are recorded as removed (placed from the menu or Settings)
    if ini_get(&ini(), "nuevos_v6").is_none() {
        let txt = ini();
        // Users with the previous marker already chose about those: only the newer ones are removed
        let had_v2 = ini_get(&txt, "nuevos_v2").is_some();
        let had_v3 = ini_get(&txt, "nuevos_v3").is_some();
        let had_v4 = ini_get(&txt, "nuevos_v4").is_some();
        let had_v5 = ini_get(&txt, "nuevos_v5").is_some();
        let mut hidden: Vec<String> = ini_get(&txt, "ocultos").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
        for k in NEW_OFF {
            if had_v2 && NEW_OFF_V2.contains(&k) { continue; }
            if had_v3 && NEW_OFF_V3.contains(&k) { continue; }
            if had_v4 && NEW_OFF_V4.contains(&k) { continue; }
            if had_v5 && NEW_OFF_V5.contains(&k) { continue; }
            if !hidden.iter().any(|h| h == k.key()) { hidden.push(k.key().to_string()); }
        }
        let new = txt.lines().filter(|l| ["nuevos_v2", "nuevos_v3", "nuevos_v4", "nuevos_v5"].iter().all(|m| ini_get(l, m).is_none())).map(|l| if l.trim_start().starts_with("ocultos") { format!("ocultos = {}", hidden.join(",")) } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        let new = if txt.lines().any(|l| l.trim_start().starts_with("ocultos")) { new } else { format!("{new}\nocultos = {}", hidden.join(",")) };
        ini_write(new + "\nnuevos_v6 = 1\n");
    }
    let txt = ini();
    // Visual test: MACBAR_WIDGETS=key,key shows only those (on top of everything, see WM_WINDOWPOSCHANGING)
    let only = std::env::var("MACBAR_WIDGETS").ok();
    for (i, k) in ALL.iter().enumerate() {
        if let Some(o) = &only { if o.split(',').any(|x| x == k.key()) { place(*k, i); } continue; }
        if !is_hidden_in(&txt, *k) { place(*k, i); }
    }
    ghost_test();
    arrange::env_start();
}

/// Creates a widget at its saved spot (or `default_spot`), sized to its monitor's grid and snapped to it
/// if snapping is on. Never on top of another nor outside the work area.
fn place(k: Kind, order: usize) {
    // Parked in a stack: no window (it enters when the stack flips)
    if stack::parked(k) { return; }
    let saved: Option<(i32, i32)> = ini_get(&ini(), &pos_key(k)).and_then(|v| { let (a, b) = v.split_once(',')?; Some((a.trim().parse().ok()?, b.trim().parse().ok()?)) });
    let (x, y) = saved.unwrap_or_else(|| {
        let s = scale_of(bar_hwnd()) * ZOOM;
        // A new widget goes on the bar's screen
        default_spot(crate::displays::bar_display().work(), s, k, sz)
    });
    // Size with the DPI of the monitor it lands on
    let (wa, ms) = monitor_at(x + 1, y + 1);
    set_px_scale(k, ms);
    let (wpx, hpx) = grid::size_px(sz(k), ms);
    let at = settle(wa, ms, RECT { left: x, top: y, right: x + wpx, bottom: y + hpx }, &live_rects(None), arrange::snap_on());
    create(k, at.left, at.top, wpx, hpx, order);
}

/// Default corner (px) of a never-moved widget in work area `wa` at scale `s`: top-right group from right
/// to left, newer widgets in columns from the left, all on the grid.
pub(crate) fn default_spot(wa: RECT, s: f32, k: Kind, sz_of: impl Fn(Kind) -> Sz) -> (i32, i32) {
    const GROUPS: [&[Kind]; 4] = [&[Kind::Calendar, Kind::Storage], &[Kind::Music, Kind::Weather], &[Kind::System, Kind::Projects], &[Kind::Phone]];
    const LEFT: [Kind; 15] = [Kind::Photos, Kind::Visual, Kind::Clocks, Kind::Countdown, Kind::Todo, Kind::News, Kind::Stocks, Kind::Custom, Kind::Notes, Kind::Links, Kind::Habits, Kind::Batteries, Kind::Network, Kind::ScreenTime, Kind::GitHub];
    let (gap, m) = (grid::gap_px(s), grid::margin_px(s));
    let dim = |k: Kind| grid::size_px(sz_of(k), s);
    let y0 = wa.top + m;
    let mut right = wa.right - m;
    for grp in GROUPS {
        let (mut y, mut left) = (y0, right);
        for &g in grp {
            let (w, h) = dim(g);
            if g == k { return (right - w, y); }
            left = left.min(right - w);
            y += h + gap;
        }
        right = left - gap;
    }
    let (mut x, mut y, mut col_w) = (wa.left + m, y0, 0);
    for c in LEFT {
        let (w, h) = dim(c);
        if y > y0 && y + h > wa.bottom - m { x += col_w + gap; y = y0; col_w = 0; }
        if c == k { return (x.min(wa.right - w).max(wa.left), y.min(wa.bottom - h).max(wa.top)); }
        col_w = col_w.max(w);
        y += h + gap;
    }
    (wa.left + m, y0)
}

// ---- Per-widget designs
/// Designs of each widget (the first is the classic). Chosen per widget, saved as `diseno_<key> = n`.
pub fn variants(k: Kind) -> &'static [&'static str] {
    match k {
        Kind::Weather => &["Clásico", "Cielo", "Mínimo"],
        Kind::Calendar => &["Clásico", "Hoy", "Póster"],
        Kind::System => &["Clásico", "Anillos", "Ficha"],
        Kind::Music => &["Clásico", "Carátula", "Vinilo", "Casete"],
        Kind::Photos => &["Clásico", "Polaroid"],
        Kind::Visual => &["Clásico", "Radial", "Cristal", "Órbita"],
        Kind::Countdown => &["Clásico", "Paletas"],
        Kind::Clocks => &["Clásico", "Ojo", "Analógico", "Paletas"],
        Kind::Notes => &["Clásico", "Frase del día"],
        Kind::Storage => &["Clásico", "Tubos"],
        _ => &["Clásico"],
    }
}

static VARIANT: Mutex<Option<HashMap<&'static str, usize>>> = Mutex::new(None);

/// Chosen design for the widget (0 = classic).
pub fn variant(k: Kind) -> usize {
    let mut v = VARIANT.lock().unwrap();
    let m = v.get_or_insert_with(|| {
        let txt = ini();
        ALL.iter().map(|k| (k.key(), ini_get(&txt, &format!("diseno_{}", k.key())).and_then(|x| x.trim().parse().ok()).unwrap_or(0))).collect()
    });
    m.get(k.key()).copied().unwrap_or(0).min(variants(k).len().saturating_sub(1))
}

/// Changes a widget's design: the old one animates out and the new one enters in the same spot.
pub fn set_variant(k: Kind, n: usize) {
    if n >= variants(k).len() || n == variant(k) { return; }
    // Save its spot before removing it
    if shown(k) { save(true); }
    // If the new design doesn't support the current size, switch to its closest one
    let cur = sz(k);
    set_ini_value(&format!("diseno_{}", k.key()), &n.to_string());
    if let Some(m) = VARIANT.lock().unwrap().as_mut() { m.insert(k.key(), n); }
    if !sizes(k, n).contains(&cur) {
        let s = nearest(cur.dims(), sizes(k, n));
        set_ini_value(&format!("tam_{}", k.key()), s.key());
        if let Some(m) = SZ.lock().unwrap().as_mut() { m.insert(k.key(), s); }
    }
    if let Some(h) = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) {
        retire(h);
        place(k, 0);
    }
}

/// For Settings: each widget's designs (in `ALL` order) that support its current size, and the index of
/// the chosen one in that list. `set_variant_i` takes that same index.
pub fn variant_items() -> Vec<(Vec<&'static str>, usize)> {
    ALL.iter().map(|k| {
        let c = compatible_variants(*k, sz(*k));
        (c.iter().map(|v| variants(*k)[*v]).collect(), c.iter().position(|v| *v == variant(*k)).unwrap_or(0))
    }).collect()
}
pub fn set_variant_i(i: usize, n: usize) {
    if let Some(k) = ALL.get(i) { if let Some(v) = compatible_variants(*k, sz(*k)).get(n) { set_variant(*k, *v); } }
}

// ---- Fixed sizes
/// The seven fixed widget sizes, on a grid of 170-DIP cells with 20 gap. Saved as `tam_<key> = mediano`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Sz { Small, Medium, Wide, Tall, Large, Column, ExtraLarge }

impl Sz {
    pub const ALL: [Sz; 7] = [Sz::Small, Sz::Medium, Sz::Wide, Sz::Tall, Sz::Large, Sz::Column, Sz::ExtraLarge];
    /// Size in DIP (drawing units; the window multiplies by its monitor DPI and `ZOOM`).
    pub fn dims(self) -> (f32, f32) {
        let (c, r) = self.cells();
        (CELL * c as f32 + CELL_GAP * (c - 1) as f32, CELL * r as f32 + CELL_GAP * (r - 1) as f32)
    }
    /// Grid cells it covers (columns, rows).
    pub fn cells(self) -> (u32, u32) {
        match self { Sz::Small => (1, 1), Sz::Medium => (2, 1), Sz::Wide => (4, 1), Sz::Tall => (1, 2), Sz::Large => (2, 2), Sz::Column => (2, 3), Sz::ExtraLarge => (4, 2) }
    }
    /// widgets.ini key.
    pub fn key(self) -> &'static str {
        match self { Sz::Small => "pequeno", Sz::Medium => "mediano", Sz::Wide => "banda", Sz::Tall => "alto", Sz::Large => "grande", Sz::Column => "columna", Sz::ExtraLarge => "extragrande" }
    }
    /// Spanish UI name (goes through `i18n::t` when shown).
    pub fn name(self) -> &'static str {
        match self { Sz::Small => "Pequeño", Sz::Medium => "Mediano", Sz::Wide => "Banda", Sz::Tall => "Alto", Sz::Large => "Grande", Sz::Column => "Columna", Sz::ExtraLarge => "Extragrande" }
    }
    /// Short label with the cells ("2×1"), for the Settings picker.
    pub fn short(self) -> &'static str {
        match self { Sz::Small => "1×1", Sz::Medium => "2×1", Sz::Wide => "4×1", Sz::Tall => "1×2", Sz::Large => "2×2", Sz::Column => "2×3", Sz::ExtraLarge => "4×2" }
    }
    /// From the ini key (also accepts "pequeño" with ñ and uppercase).
    pub fn from_key(s: &str) -> Option<Sz> {
        let s = s.trim().to_lowercase().replace('ñ', "n");
        Sz::ALL.into_iter().find(|z| z.key() == s)
    }
}

/// Grid cell side and gap between cells (DIP).
pub const CELL: f32 = 170.0;
pub const CELL_GAP: f32 = 20.0;

/// Size a responsive widget (`Widget::layouts() == true`) paints at, per kind. Fonts and radii never scale:
/// blocks are added or dropped per `sz`; other widgets use `layout_size` and get scaled.
#[allow(dead_code)] // API for responsive widgets
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lay { pub w: f32, pub h: f32, pub sz: Sz }

#[allow(dead_code)]
impl Lay {
    /// Common inner padding.
    pub const PAD: f32 = 20.0;
    /// At least twice as wide as tall (Mediano, Banda, Extragrande).
    pub fn is_wide(&self) -> bool { self.w >= 2.0 * self.h - 1.0 }
    /// Taller than wide (Alto, Columna).
    pub fn is_tall(&self) -> bool { self.h > self.w + 1.0 }
    /// Square (Pequeno, Grande).
    pub fn is_square(&self) -> bool { (self.w - self.h).abs() < 1.0 }
    /// Grid columns and rows it covers.
    pub fn cols(&self) -> u32 { self.sz.cells().0 }
    pub fn rows(&self) -> u32 { self.sz.cells().1 }
    /// Usable area (without `PAD`).
    pub fn inner(&self) -> D2D_RECT_F { rect(Self::PAD, Self::PAD, self.w - Self::PAD, self.h - Self::PAD) }
    /// Rect of `nc`×`nr` cells starting at cell (c, r), aligned to the 170/20 grid.
    pub fn cell(&self, c: u32, r: u32, nc: u32, nr: u32) -> D2D_RECT_F {
        let x = c as f32 * (CELL + CELL_GAP);
        let y = r as f32 * (CELL + CELL_GAP);
        rect(x, y, x + CELL * nc as f32 + CELL_GAP * nc.saturating_sub(1) as f32, y + CELL * nr as f32 + CELL_GAP * nr.saturating_sub(1) as f32)
    }
}

/// Sizes each widget supports per design (in `Sz::ALL` order). Classic supports all (Phone: no Banda or
/// Extragrande); alternates only where they make sense, always including the one nearest their old size.
pub fn sizes(k: Kind, variant: usize) -> &'static [Sz] {
    use Sz::*;
    const ALL7: &[Sz] = &Sz::ALL;
    match (k, variant) {
        (Kind::Weather, 1) => &[Small, Medium, Wide, Large],          // Sky
        (Kind::Weather, 2) => &[Small, Medium, Wide],                  // Minimal
        (Kind::Calendar, 1) => &[Small, Medium, Tall],                  // Today
        (Kind::Calendar, 2) => &[Small, Medium, Tall, Large],          // Poster
        (Kind::System, 1) => &[Small, Medium, Wide, Large],           // Rings
        (Kind::System, 2) => &[Large, Column, ExtraLarge],              // Sheet
        (Kind::Music, 1) => &[Small, Tall, Large, Column],             // Cover art
        (Kind::Music, 2) => &[Medium, Wide, Large, ExtraLarge],        // Vinyl
        (Kind::Music, 3) => &[Wide, Large, ExtraLarge],                 // Cassette
        (Kind::Photos, 1) => &[Small, Tall, Large],                     // Polaroid
        (Kind::Visual, 1) => &[Small, Medium, Large],                  // Radial
        (Kind::Visual, 2) => &[Medium, Wide, Large, ExtraLarge],       // Glass
        (Kind::Visual, 3) => &[Small, Tall, Large],                     // Orbit
        (Kind::Clocks, 1) => &[Small, Large],                           // Eye
        (Kind::Clocks, 2) => &[Small, Large],                           // Analog
        (Kind::Clocks, 3) => &[Medium, Wide, Large],                    // Flip
        (Kind::Notes, 1) => &[Small, Medium, Wide, Large],            // Quote of the day
        (Kind::Storage, 1) => &[Medium, Tall, Large, Column],           // Tubes
        (Kind::Countdown, 1) => &[Medium, Wide],                         // Flip
        (Kind::Phone, _) => &[Small, Medium, Tall, Large, Column],
        _ => ALL7,
    }
}

/// All sizes a widget supports with any design (offered by the menu, Settings and the grip; if the
/// current design doesn't support the chosen one, the design changes).
pub fn all_sizes(k: Kind) -> Vec<Sz> {
    Sz::ALL.into_iter().filter(|z| (0..variants(k).len()).any(|v| sizes(k, v).contains(z))).collect()
}

/// Designs (indices into `variants`) that support size `s`.
fn compatible_variants(k: Kind, s: Sz) -> Vec<usize> { (0..variants(k).len()).filter(|v| sizes(k, *v).contains(&s)).collect() }

/// Log distance between two sizes in area and aspect (2× larger weighs the same as 2× smaller).
fn dist_log(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dw, dh) = ((a.0 / b.0).ln(), (a.1 / b.1).ln());
    dw * dw + dh * dh
}

/// Size in the list closest to the given dimensions (v0.5 migration and design changes).
pub fn nearest(d: (f32, f32), of: &[Sz]) -> Sz {
    of.iter().copied().min_by(|a, b| dist_log(d, a.dims()).total_cmp(&dist_log(d, b.dims()))).unwrap_or(Sz::Large)
}

/// Size whose bottom-right corner is closest to the cursor (resize grip; `d` is the cursor offset
/// from the top-left corner).
pub fn nearest_corner(d: (f32, f32), of: &[Sz]) -> Sz {
    let e = |z: &Sz| { let (w, h) = z.dims(); (w - d.0).powi(2) + (h - d.1).powi(2) };
    of.iter().copied().min_by(|a, b| e(a).total_cmp(&e(b))).unwrap_or(Sz::Large)
}

/// Visual test: `MACBAR_SZ=grande` forces that size on all widgets (closest supported otherwise), and
/// `MACBAR_SZ=tiempo:grande,musica:mediano` per widget (mixable). Doesn't touch widgets.ini.
fn env_sz_in(spec: &str, key: &str) -> Option<Sz> {
    let mut all = None;
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once(':') {
            Some((k, v)) if k.trim() == key => return Sz::from_key(v),
            Some(_) => {}
            None => all = all.or(Sz::from_key(part)),
        }
    }
    all
}

/// Widgets resized by hand this session: they stop following `MACBAR_SZ`.
static ENV_SZ_OFF: [std::sync::atomic::AtomicBool; ALL.len()] = [const { std::sync::atomic::AtomicBool::new(false) }; ALL.len()];

fn env_sz(k: Kind) -> Option<Sz> {
    if ENV_SZ_OFF[k as usize].load(Ordering::Relaxed) { return None; }
    static SPEC: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    SPEC.get_or_init(|| std::env::var("MACBAR_SZ").ok()).as_deref().and_then(|s| env_sz_in(s, k.key()))
}

/// Stored sizes (`tam_<key>`), read once from widgets.ini.
static SZ: Mutex<Option<HashMap<&'static str, Sz>>> = Mutex::new(None);

/// Stored size or, if none (coming from v0.5), the supported size closest to its legacy size.
fn sz_stored(k: Kind) -> Sz {
    let saved = {
        let mut m = SZ.lock().unwrap();
        let m = m.get_or_insert_with(|| {
            let txt = ini();
            ALL.iter().filter_map(|k| Some((k.key(), Sz::from_key(&ini_get(&txt, &format!("tam_{}", k.key()))?)?))).collect()
        });
        m.get(k.key()).copied()
    };
    let allowed = sizes(k, variant(k));
    match saved {
        Some(s) if allowed.contains(&s) => s,
        Some(s) => nearest(s.dims(), allowed),
        None => nearest(legacy_size(k, variant(k)), allowed),
    }
}

/// Current widget size (forced by `MACBAR_SZ` if set; always one its design supports).
pub fn sz(k: Kind) -> Sz {
    match env_sz(k) {
        Some(s) => { let allowed = sizes(k, variant(k)); if allowed.contains(&s) { s } else { nearest(s.dims(), allowed) } }
        None => sz_stored(k),
    }
}

/// Layout size of a responsive widget (see `Lay`).
#[allow(dead_code)]
pub fn lay(k: Kind) -> Lay { let s = sz(k); let (w, h) = size(k); Lay { w, h, sz: s } }

/// Pixel scale (DPI × `ZOOM`) of each widget's window, by `Kind as usize` (f32 bits; 0 = no window yet).
static PX_SCALE: [std::sync::atomic::AtomicU32; ALL.len()] = [const { std::sync::atomic::AtomicU32::new(0) }; ALL.len()];

fn set_px_scale(k: Kind, s: f32) { PX_SCALE[k as usize].store(s.to_bits(), Ordering::Relaxed); }

/// Window size of each widget (DIP): its `Sz` on its monitor's grid, i.e. whole pixels (`grid::size_px`)
/// divided by its scale; without a window, the nominal `Sz::dims`.
pub fn size(k: Kind) -> (f32, f32) {
    let s = f32::from_bits(PX_SCALE[k as usize].load(Ordering::Relaxed));
    if s > 0.0 { grid::dims_at(sz(k), s) } else { sz(k).dims() }
}

/// Widgets that already lay out at the real size (`Widget::layouts`), by `Kind as usize`.
static RESPONSIVE: [std::sync::atomic::AtomicBool; ALL.len()] = [const { std::sync::atomic::AtomicBool::new(false) }; ALL.len()];

/// Size the widget lays out at: the real one if responsive, otherwise the legacy one (which `desk`
/// scales to fit). Widget files import it as `size`.
pub fn layout_size(k: Kind) -> (f32, f32) {
    if RESPONSIVE[k as usize].load(Ordering::Relaxed) { size(k) } else { legacy_size(k, variant(k)) }
}

/// Resizes a widget: saved, switched to a design that supports it if needed, and repositioned (same
/// top-left, inside the work area, no overlap) morphing with a spring (instant with reduced motion).
pub fn set_sz(k: Kind, s: Sz) {
    if !all_sizes(k).contains(&s) || s == sz(k) { return; }
    ENV_SZ_OFF[k as usize].store(true, Ordering::Relaxed);
    let live =DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd));
    if live.is_some() { save(true); }
    let v = variant(k);
    if !sizes(k, v).contains(&s) {
        // Classic if it supports it; otherwise the first that does
        let c = compatible_variants(k, s);
        let nv = if c.contains(&0) { 0 } else { c.first().copied().unwrap_or(0) };
        set_ini_value(&format!("diseno_{}", k.key()), &nv.to_string());
        if let Some(m) = VARIANT.lock().unwrap().as_mut() { m.insert(k.key(), nv); }
    }
    set_ini_value(&format!("tam_{}", k.key()), s.key());
    if let Some(m) = SZ.lock().unwrap().as_mut() { m.insert(k.key(), s); }
        // All widgets in a stack share a size: they follow the front one (or the misfit leaves the stack)
    stack::sync_size(k);
    let Some(old) = live else { return };
    let r0 = win_rect(old);
    let s0 = scale(old);
    let reduced = crate::card::reduced_motion();
    if reduced {
        // No animation: the old one goes next frame and the new one appears complete
        with_dw(old, |w| w.dying = Some(Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now)));
        unsafe { crate::vsync::animate(old, TIMER_FADE); }
    } else {
        retire(old);
    }
    place(k, 0);
    let Some(new) = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) else { return };
    let r1 = win_rect(new);
    let s1 = scale(new);
    if reduced {
        with_dw(new, |w| w.born = Instant::now().checked_sub(Duration::from_secs(3)).unwrap_or_else(Instant::now));
    } else {
        let at = Instant::now();
        let f = |r: RECT, s: f32| [r.left as f32 / s, r.top as f32 / s, (r.right - r.left) as f32 / s, (r.bottom - r.top) as f32 / s];
        // Each window animates, in its own coordinates, from the old rect to the new one
        let (o0, o1) = (f(r0, s0), f(r1, s0));
        with_dw(old, |w| w.morph = Some(Morph { from: [0.0, 0.0, o0[2], o0[3]], to: [o1[0] - o0[0], o1[1] - o0[1], o1[2], o1[3]], at }));
        let (n0, n1) = (f(r0, s1), f(r1, s1));
        with_dw(new, |w| w.morph = Some(Morph { from: [n0[0] - n1[0], n0[1] - n1[1], n0[2], n0[3]], to: [0.0, 0.0, n1[2], n1[3]], at }));
    }
    save(true);
    // (with auto-arrange, once the resize spring has finished)
    arrange::after_change();
}

/// Replaces window `old` of widget `k` with a new one at `to` using the already stored size and design
/// (widget profiles), morphing with the resize spring (instant with reduced motion).
pub(crate) fn morph_to(k: Kind, old: HWND, to: RECT) {
    let r0 = win_rect(old);
    let s0 = scale(old);
    let reduced = crate::card::reduced_motion();
    if reduced {
        with_dw(old, |w| w.dying = Some(Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now)));
        unsafe { crate::vsync::animate(old, TIMER_FADE); }
    } else {
        retire(old);
    }
    create(k, to.left, to.top, to.right - to.left, to.bottom - to.top, 0);
    let Some(new) = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) else { return };
    let s1 = scale(new);
    if reduced {
        with_dw(new, |w| w.born = Instant::now().checked_sub(Duration::from_secs(3)).unwrap_or_else(Instant::now));
        return;
    }
    let at = Instant::now();
    let f = |r: RECT, s: f32| [r.left as f32 / s, r.top as f32 / s, (r.right - r.left) as f32 / s, (r.bottom - r.top) as f32 / s];
    let (o0, o1) = (f(r0, s0), f(to, s0));
    with_dw(old, |w| w.morph = Some(Morph { from: [0.0, 0.0, o0[2], o0[3]], to: [o1[0] - o0[0], o1[1] - o0[1], o1[2], o1[3]], at }));
    let (n0, n1) = (f(r0, s1), f(to, s1));
    with_dw(new, |w| w.morph = Some(Morph { from: [n0[0] - n1[0], n0[1] - n1[1], n0[2], n0[3]], to: [0.0, 0.0, n1[2], n1[3]], at }));
}

/// For Settings: sizes each widget supports (short labels), the chosen one and its name.
pub fn size_items() -> Vec<(Vec<&'static str>, usize, &'static str)> {
    ALL.iter().map(|k| {
        let all = all_sizes(*k);
        let cur = sz(*k);
        (all.iter().map(|z| z.short()).collect(), all.iter().position(|z| *z == cur).unwrap_or(0), cur.name())
    }).collect()
}
pub fn set_size_i(i: usize, n: usize) { if let Some(k) = ALL.get(i) { if let Some(s) = all_sizes(*k).get(n) { set_sz(*k, *s); } } }

/// Resize transform: content goes from `from` to `to` (x, y, width, height in the window's own DIP)
/// with a spring.
#[derive(Clone, Copy, Debug)]
struct Morph { from: [f32; 4], to: [f32; 4], at: Instant }

const MORPH_S: f32 = 0.65;

/// Damped spring with a slight bounce (0 → 1), closed form.
fn spring_k(t: f32) -> f32 {
    if t >= MORPH_S { return 1.0; }
    let (z, w) = (0.74_f32, 17.0_f32);
    let wd = w * (1.0 - z * z).sqrt();
    1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
}

impl Morph {
    fn rect(&self) -> [f32; 4] {
        let k = spring_k(self.at.elapsed().as_secs_f32());
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * k)
    }
    fn done(&self) -> bool { self.at.elapsed().as_secs_f32() >= MORPH_S }
}

fn win_rect(h: HWND) -> RECT { let mut r = RECT::default(); unsafe { let _ = GetWindowRect(h, &mut r); } r }

/// Do two rects overlap (touching doesn't count)?
fn overlaps(a: &RECT, b: &RECT) -> bool { a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom }

/// Spot for a widget of `want` (px): as close as possible to its top-left, inside work area `wa` and at
/// least `gap` from each of `others`. Falls back to no-overlap without the gap, then to just inside the area.
pub(crate) fn resolve(want: RECT, wa: RECT, others: &[RECT], gap: i32) -> (i32, i32) {
    resolve_sep(want, wa, others, gap, gap.max(0)).or_else(|| resolve_sep(want, wa, others, gap, 0)).unwrap_or_else(|| {
        let (w, h) = (want.right - want.left, want.bottom - want.top);
        (want.left.min(wa.right - w).max(wa.left), want.top.min(wa.bottom - h).max(wa.top))
    })
}

/// Like `resolve`, but only spots at least `sep` px from each of `others` (`None` if there are none).
pub(crate) fn resolve_sep(want: RECT, wa: RECT, others: &[RECT], gap: i32, sep: i32) -> Option<(i32, i32)> {
    let (w, h) = (want.right - want.left, want.bottom - want.top);
    let cx = |x: i32| x.min(wa.right - w).max(wa.left);
    let cy = |y: i32| y.min(wa.bottom - h).max(wa.top);
    let (x0, y0) = (cx(want.left), cy(want.top));
    let d2 = |x: i32, y: i32| { let (dx, dy) = ((x - x0) as i64, (y - y0) as i64); dx * dx + dy * dy };
    let fits = |x: i32, y: i32| { let r = RECT { left: x - sep, top: y - sep, right: x + w + sep, bottom: y + h + sep }; !others.iter().any(|o| overlaps(&r, o)) };
    if fits(x0, y0) { return Some((x0, y0)); }
    // Candidates: a gap off each side of each widget, aligned with its edges, and the area edges
    let mut xs = vec![x0, wa.left, wa.right - w];
    let mut ys = vec![y0, wa.top, wa.bottom - h];
    for o in others {
        xs.extend([o.right + gap, o.left - w - gap, o.left, o.right - w]);
        ys.extend([o.bottom + gap, o.top - h - gap, o.top, o.bottom - h]);
    }
    let mut best: Option<(i64, i32, i32)> = None;
    for &x in &xs {
        for &y in &ys {
            let (x, y) = (cx(x), cy(y));
            if fits(x, y) && best.is_none_or(|b| d2(x, y) < b.0) { best = Some((d2(x, y), x, y)); }
        }
    }
    if let Some((_, x, y)) = best { return Some((x, y)); }
    // Last resort: sweep the whole area
    let step = gap.max(8) as usize;
    for y in (wa.top..=(wa.bottom - h).max(wa.top)).step_by(step) {
        for x in (wa.left..=(wa.right - w).max(wa.left)).step_by(step) {
            if fits(x, y) && best.is_none_or(|b| d2(x, y) < b.0) { best = Some((d2(x, y), x, y)); }
        }
    }
    best.map(|b| (b.1, b.2))
}

/// Work area and widget pixel scale (DPI × `ZOOM`) of the monitor containing that point.
fn monitor_at(x: i32, y: i32) -> (RECT, f32) {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let hm = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() { dx = 96; }
        (mi.rcWork, dx as f32 / 96.0 * ZOOM)
    }
}

/// Rects of placed widgets (excluding those being retired) except `except`; travelling ones at their target.
fn live_rects(except: Option<HWND>) -> Vec<RECT> {
    DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none() && Some(w.hwnd) != except).map(|w| {
        let r = win_rect(w.hwnd);
        match w.slide { Some((_, b, _)) => RECT { left: b.x, top: b.y, right: b.x + r.right - r.left, bottom: b.y + r.bottom - r.top }, None => r }
    }).collect())
}

/// Window size in px of a size at a scale: the grid one.
pub(crate) fn win_px(z: Sz, s: f32) -> (i32, i32) { grid::size_px(z, s) }

/// Moves a widget with rect `r` (work area `wa`, scale `s`) to its spot: with `snap`, the nearest grid
/// corner (same as "Arrange widgets", see `arrange::grid_spot`); never closer than a gap to `others` nor outside.
pub(crate) fn settle(wa: RECT, s: f32, r: RECT, others: &[RECT], snap: bool) -> RECT {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let (x, y) = if snap { arrange::grid_spot(wa, s, r, others) } else { (r.left, r.top) };
    let (x, y) = resolve(RECT { left: x, top: y, right: x + w, bottom: y + h }, wa, others, grid::gap_px(s));
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

/// Where a widget dropped with rect `r` lands (windowless: used by dragging and screenshots). With snap, on
/// the grid (`settle`); without, 8-DIP steps sticking to neighbours' gap or edges. The `bool` = landed on grid.
pub(crate) fn drop_in(wa: RECT, s: f32, r: RECT, others: &[RECT], snap: bool) -> (RECT, bool) {
    if snap {
        let (x, y) = arrange::grid_spot(wa, s, r, others);
        let at = settle(wa, s, r, others, true);
        return (at, (at.left, at.top) == (x, y));
    }
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let g = (SNAP * s) as i32;
    let (gap, near) = (grid::gap_px(s), (14.0 * s) as i32);
    let (x, y) = (r.left, r.top);
    let (mut nx, mut ny) = ((x + g / 2).div_euclid(g) * g, (y + g / 2).div_euclid(g) * g);
    // Stick to another widget's gap, or align with its edges (left/right, top/bottom)
    for o in others {
        for cand in [o.left, o.right + gap, o.left - w - gap, o.right - w] { if (x - cand).abs() < near { nx = cand; } }
        for cand in [o.top, o.bottom + gap, o.top - h - gap, o.bottom - h] { if (y - cand).abs() < near { ny = cand; } }
    }
    (settle(wa, s, RECT { left: nx, top: ny, right: nx + w, bottom: ny + h }, others, false), false)
}
/// Legacy (v0.5) size of each widget and design, in DIP: the fixed size of upgraders derives from it,
/// and non-responsive widgets still lay out with it.
pub fn legacy_size(k: Kind, variant: usize) -> (f32, f32) {
    // Alternate designs have their own size
    match (k, variant) {
        (Kind::Weather, 1) => return (340.0, 170.0),
        (Kind::Weather, 2) => return (300.0, 150.0),
        (Kind::Calendar, 1) => return (180.0, 180.0),
        (Kind::System, 1) => return (380.0, 170.0),
        (Kind::Music, 1) => return (300.0, 300.0),
        (Kind::Music, 2) => return (364.0, 170.0),
        (Kind::Calendar, 2) => return (260.0, 200.0),
        (Kind::Photos, 1) => return (230.0, 260.0),
        (Kind::Visual, 1) => return (230.0, 230.0),
        (Kind::Countdown, 1) => return (320.0, 150.0),
        // Third batch (glass)
        (Kind::System, 2) => return (560.0, 300.0),
        (Kind::Visual, 2) => return (380.0, 220.0),
        (Kind::Visual, 3) => return (260.0, 270.0),
        (Kind::Clocks, 1) => return (220.0, 220.0),
        (Kind::Clocks, 2) => return (220.0, 220.0),
        (Kind::Clocks, 3) => return (360.0, 170.0),
        (Kind::Notes, 1) => return (360.0, 170.0),
        (Kind::Music, 3) => return (520.0, 200.0),
        (Kind::Storage, 1) => return (380.0, 226.0),
        _ => {}
    }
    match k {
        Kind::Calendar => (380.0, 350.0),
        Kind::Storage => (380.0, 300.0),
        Kind::Music => (640.0, 340.0),
        Kind::Weather => (640.0, 344.0),
        Kind::System => (540.0, 360.0),
        Kind::Projects => (540.0, 460.0),
        Kind::Phone => (330.0, 380.0),
        Kind::Visual => (380.0, 200.0),
        Kind::Photos => (380.0, 260.0),
        Kind::Clocks => (380.0, 170.0),
        Kind::Todo => (320.0, 300.0),
        Kind::Countdown => (300.0, 170.0),
        Kind::News => (380.0, 330.0),
        Kind::Stocks => (380.0, 296.0),
        Kind::Custom => (320.0, 200.0),
        Kind::Notes => (360.0, 170.0),
        Kind::Links => (360.0, 170.0),
        Kind::Habits => (360.0, 360.0),
        Kind::Batteries => (360.0, 170.0),
        Kind::Network => (360.0, 170.0),
        Kind::ScreenTime => (360.0, 360.0),
        Kind::GitHub => (360.0, 170.0),
    }
}

/// Saved position key (changes with sizes so a spot that no longer fits isn't inherited).
fn pos_key(k: Kind) -> String { format!("{}.3", k.key()) }

fn create(kind: Kind, x: i32, y: i32, wpx: i32, hpx: i32, order: usize) {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        // No redirection surface: composition (GPU) supplies the content, with real transparency
        let Ok(hwnd) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, w!("GlassbarDesk"), w!("Glassbar"), WS_POPUP, x, y, wpx, hpx, None, None, Some(hinst.into()), None) else { return };
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        apply_style(hwnd);
        // No blur: the wallpaper shows sharp through a dark tint (Windows only allows blur on or off,
        // not its strength)
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let (f, d) = fonts(&dw);
        let w = deskw::new(kind);
        RESPONSIVE[kind as usize].store(w.layouts(), Ordering::Relaxed);
        let (dims, ldims) = (size(kind), layout_size(kind));
        // Staggered appearance at startup
        let born = Instant::now() + Duration::from_millis(90 * order as u64);
        DESKS.with(|ds| ds.borrow_mut().push(Dw { hwnd, kind, target: None, dw, cache: RefCell::new(Caches::default()), f, d, hits: Vec::new(), hover: None,
            glow: HashMap::new(), last_paint: Instant::now(), born, w, drag: None, rdown: false,
            pressed: None, press: HashMap::new(), lift: 0.0, glide: None, slide: None, dying: None,
            layer: None, lcache: RefCell::new(Caches::default()), layer_hits: Vec::new(), mouse: (-1.0, -1.0),
            light: ink_mode() == 1, ink: if ink_mode() == 1 { 1.0 } else { 0.0 }, lum_n: 0,
            dims, ldims, morph: None, grip_on: false, grip: 0.0, resize: None, guide: None, swap: None, wheel_acc: 0 }));
        sync_data_needs();
        // Created hidden on the icons face (shows when returning to widgets)
        let show = if faces::AWAY.load(Ordering::Relaxed) { SET_WINDOW_POS_FLAGS(0) } else { SWP_SHOWWINDOW };
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | show);
        SetTimer(Some(hwnd), TIMER_SEC, sys::to_next_second(), None);
        crate::vsync::animate(hwnd, TIMER_FADE);
    }
}

/// Widget fonts (the panel ones, larger, plus their own).
fn fonts(dw: &IDWriteFactory) -> (popup::Fonts, DFonts) {
    {
        let mk = |fam, size, wt| make_format(dw, fam, size, wt);
        let f = popup::Fonts {
            big: mk(FONT, 30.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            name: mk(FONT, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            lbl: mk(FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            sub: mk(FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL),
            small: mk(FONT, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            val: mk(FONT, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            icon: mk(ICONS, 14.0, DWRITE_FONT_WEIGHT_NORMAL),
            icon_l: mk(ICONS, 16.0, DWRITE_FONT_WEIGHT_NORMAL),
            icon_xl: mk(ICONS, 30.0, DWRITE_FONT_WEIGHT_NORMAL),
            q: mk(FONT, 19.0, DWRITE_FONT_WEIGHT_NORMAL),
        };
        let d = DFonts {
            huge: mk(FONT, 40.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            big: mk(FONT, 24.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            title: mk(FONT, 16.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            glyph_m: mk(ICONS, 20.0, DWRITE_FONT_WEIGHT_NORMAL),
            glyph_l: mk(ICONS, 24.0, DWRITE_FONT_WEIGHT_NORMAL),
        };
        (f, d)
    }
}

fn with_dw<R>(hwnd: HWND, f: impl FnOnce(&mut Dw) -> R) -> Option<R> {
    DESKS.with(|d| d.borrow_mut().iter_mut().find(|w| w.hwnd == hwnd).map(f))
}

/// Seconds since it appeared (negative while waiting its turn in the cascade).
fn age(born: Instant) -> f32 {
    let now = Instant::now();
    if now >= born { (now - born).as_secs_f32() } else { -(born - now).as_secs_f32() }
}

/// Optional paint-cost profiling (MACBAR_PROF=1): paints and ms per widget every 10 s.
static PROF: Mutex<([u32; ALL.len()], [f32; ALL.len()], Option<Instant>)> = Mutex::new(([0; ALL.len()], [0.0; ALL.len()], None));
thread_local! {
}

fn paint(hwnd: HWND) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("MACBAR_PROF").is_ok()) { return paint_real(hwnd); }
    let t0 = Instant::now();
    paint_real(hwnd);
    if let Some(k) = with_dw(hwnd, |w| w.kind as usize) {
        let mut p = PROF.lock().unwrap();
        p.0[k] += 1; p.1[k] += t0.elapsed().as_secs_f32() * 1000.0;
        let st = *p.2.get_or_insert_with(Instant::now);
        if st.elapsed().as_secs() >= 10 {
            let per: Vec<String> = (0..ALL.len()).map(|i| if p.0[i] > 0 { format!("{:.2}", p.1[i] / p.0[i] as f32) } else { "-".into() }).collect();
            let ed = ENDDRAW_MS.with(|e| e.replace(0.0));
            let _ = std::fs::write(std::env::temp_dir().join("glassbar_prof.txt"), format!("pintados={:?}\nms_por_pintado={:?}\nms_total={:?}\nms_en_EndDraw={:.0}", p.0, per, p.1.map(|v| v.round()), ed));
            *p = ([0; ALL.len()], [0.0; ALL.len()], Some(Instant::now()));
        }
    }
}

/// Whole-widget opacity: 0 until its cascade turn, rises on appear and falls on removal.
fn fade_alpha(w: &Dw) -> f32 {
    let t = age(w.born);
    let a = if t < 0.0 { 0.0 } else { popup::ease_out((t / 0.35).min(1.0)) };
    // (one leaving a stack fades with its slide, see `stack::slide`)
    match w.dying { Some(d) if w.swap.is_none() => a * (1.0 - popup::ease_out((d.elapsed().as_secs_f32() / DIE_S).min(1.0))), _ => a }
}

/// How long a removed widget takes to leave (leaving a stack: the slide duration).
fn die_s(w: &Dw) -> f32 { if w.swap.is_some() { stack::SWAP_S } else { DIE_S } }

// ---- GPU drawing (DirectComposition)
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT};

/// Devices shared by all widgets (Direct3D, Direct2D and Windows composition).
struct Shared { d3d: ID3D11Device, factory: IDXGIFactory2, d2d: ID2D1Device, dcomp: IDCompositionDevice }

thread_local! { static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) }; }

fn shared() -> Option<()> {
    // A lost device (driver update or reset, GPU removed) is dropped and rebuilt; canvases made with it
    // already fail on EndDraw/Present and get recreated with the new one
    let lost = SHARED.with(|s| s.borrow().as_ref().map(|sh| unsafe { sh.d3d.GetDeviceRemovedReason() }.is_err()));
    match lost {
        Some(false) => return Some(()),
        Some(true) => SHARED.with(|s| *s.borrow_mut() = None),
        None => {}
    }
    use windows::core::Interface;
    unsafe {
        let mut d3d: Option<ID3D11Device> = None;
        // Software fallback: the bar and panels draw here too, as Direct2D did on its own
        if D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_err() {
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).ok()?;
        }
        let d3d = d3d?;
        let dxgi: IDXGIDevice = d3d.cast().ok()?;
        let factory: IDXGIFactory2 = dxgi.GetAdapter().ok()?.GetParent().ok()?;
        let f1 = popup::factory1()?;
        let d2d = f1.CreateDevice(&dxgi).ok()?;
        let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi).ok()?;
        SHARED.with(|s| *s.borrow_mut() = Some(Shared { d3d, factory, d2d, dcomp }));
        Some(())
    }
}

/// Returns the video memory kept for reuse (after panels and animations are gone; it comes back as needed).
pub(crate) fn trim_gpu() {
    use windows::core::Interface;
    SHARED.with(|s| if let Some(sh) = s.borrow().as_ref() {
        unsafe {
            sh.d2d.ClearResources(0);
            if let Ok(c) = sh.d3d.GetImmediateContext() { c.ClearState(); c.Flush(); }
            if let Ok(d) = sh.d3d.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>() { d.Trim(); }
        }
    });
}

/// A widget's GPU canvas: a swap chain Windows composes directly onto the desktop (no CPU copy).
#[derive(Clone)]
pub(crate) struct Gpu { pub(crate) dc: ID2D1DeviceContext, pub(crate) swap: IDXGISwapChain1, _target: IDCompositionTarget, _visual: IDCompositionVisual }

impl Gpu {
    /// Resizes the chain in place, keeping the DirectComposition visual. Recreating the whole chain
    /// showed one frame of stretched old content (the flicker when the Dock resizes on hover).
    pub(crate) fn resize(&mut self, w: u32, h: u32, sc: f32) -> bool {
        unsafe {
            // (the current buffer must be released from the context first: while attached,
            // ResizeBuffers always fails and the canvas got rebuilt from scratch)
            self.dc.SetTarget(None);
            if self.swap.ResizeBuffers(2, w.max(1), h.max(1), DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SWAP_CHAIN_FLAG(0)).is_err() { return false; }
            let Ok(surf) = self.swap.GetBuffer::<IDXGISurface>(0) else { return false; };
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0 * sc, dpiY: 96.0 * sc,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            // ResizeBuffers invalidates the bitmap bound to the old buffer: recreate the context target
            // (the visual still points at the same chain).
            let Ok(bmp) = self.dc.CreateBitmapFromDxgiSurface(&surf, Some(&props)) else { return false; };
            self.dc.SetTarget(&bmp);
            self.dc.SetDpi(96.0 * sc, 96.0 * sc);
            self.dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            true
        }
    }
}

fn make_target(hwnd: HWND) -> Option<Gpu> { make_target_s(hwnd, scale(hwnd)) }

/// GPU canvas for another window on the same thread (the Dock), with the widgets' devices and scale `sc`.
pub(crate) fn make_target_s(hwnd: HWND, sc: f32) -> Option<Gpu> {
    shared()?;
    SHARED.with(|s| {
        let s = s.borrow();
        let sh = s.as_ref()?;
        unsafe {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let (w, h) = ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32);
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, Flags: 0,
            };
            let swap = sh.factory.CreateSwapChainForComposition(&sh.d3d, &desc, None).ok()?;
            let dc = sh.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()?;
            let surf: IDXGISurface = swap.GetBuffer(0).ok()?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0 * sc, dpiY: 96.0 * sc, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bmp = dc.CreateBitmapFromDxgiSurface(&surf, Some(&props)).ok()?;
            dc.SetTarget(&bmp);
            // Drawn in the usual DIP and Direct2D scales it as a whole
            dc.SetDpi(96.0 * sc, 96.0 * sc);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let target = sh.dcomp.CreateTargetForHwnd(hwnd, true).ok()?;
            let visual = sh.dcomp.CreateVisual().ok()?;
            visual.SetContent(&swap).ok()?;
            target.SetRoot(&visual).ok()?;
            sh.dcomp.Commit().ok()?;
            Some(Gpu { dc, swap, _target: target, _visual: visual })
        }
    })
}

/// A Direct2D context with no target on the shared device (`canvas`).
pub(crate) fn new_context() -> Option<ID2D1DeviceContext> {
    shared()?;
    SHARED.with(|s| unsafe { s.borrow().as_ref()?.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok() })
}

/// Common brushes and measures for painting a widget (in its window or its static layer).
fn make_ui<'a>(p: Painter<'a>, rt: &'a ID2D1RenderTarget, f: &'a popup::Fonts, w: f32, s: f32, glow: HashMap<u32, f32>, hover: Option<u32>, fl: bool, ink: f32) -> Ui<'a> {
    // Floating: no card, so greys go up a bit and text gets a shadow
    let (dim, faint, track) = if fl { (0.72, 0.50, 0.24) } else { (0.58, 0.32, 0.14) };
    let c = |a: f32| popup::ink_color(ink, a);
    // Shadow is the inverse of the ink: dark under white text, light under dark text
    let sh = 1.0 - ink;
    Ui {
        glow,
        white: p.brush(c(0.97)), dim: p.brush(c(dim)), faint: p.brush(c(faint)),
        card: p.brush(c(0.075)), card_edge: p.brush(c(if fl { 0.16 } else { 0.10 })),
        off: p.brush(c(0.13)), on: p.brush(crate::profiles::accent(1.0)),
        hov: p.brush(c(0.07)), track: p.brush(c(track)),
        // Under dark text the light halo nearly vanishes (otherwise text looks embossed)
        shadow: fl.then(|| p.brush(rgba(1.0 - sh, 1.0 - sh, 1.0 - sh, 0.13 * (1.0 - ink) + 0.06 * ink))),
        p, rt, f, w, s, hover, hits: Vec::new(), ink,
    }
}

// ---- Light or dark text
/// Widget ink: 0 = auto, 1 = dark (light backgrounds), 2 = light (dark backgrounds), -1 = not read yet.
static INK_MODE: std::sync::atomic::AtomicI8 = std::sync::atomic::AtomicI8::new(-1);
pub fn ink_mode() -> i8 {
    let v = INK_MODE.load(Ordering::Relaxed);
    if v >= 0 { return v; }
    let m = match ini_get(&ini(), "texto").as_deref() { Some("oscuro") => 1, Some("claro") => 2, _ => 0 };
    INK_MODE.store(m, Ordering::Relaxed);
    m
}
/// Repaints all widgets (on language change).
pub fn repaint_all() {
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { with_dw(h, |w| w.layer = None); unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

/// Changes the mode (bar menu) and saves it.
pub fn set_ink_mode(m: i8) {
    INK_MODE.store(m, Ordering::Relaxed);
    crate::wake_bar_ink();
    let txt = ini();
    let mut out: Vec<String> = txt.lines().filter(|l| !l.trim_start().starts_with("texto")).map(str::to_string).collect();
    out.push(format!("texto = {}", match m { 1 => "oscuro", 2 => "claro", _ => "auto" }));
    ini_write(out.join("\n") + "\n");
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { refresh_ink(h, true); }
}

/// Mean luminance (0..1) of the backdrop around the widget: a strip just outside its edge (what is under
/// the widget can't be seen without removing it).
fn backdrop_luma(hwnd: HWND) -> Option<f32> {
    unsafe {
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let m = 18;
        let (x0, y0, w, h) = (r.left - m, r.top - m, r.right - r.left + 2 * m, r.bottom - r.top + 2 * m);
        // Window not sized yet (or display asleep): skip
        if w <= 2 * m + 16 || h <= 2 * m + 16 { return None; }
        let sdc = GetDC(None);
        let mdc = CreateCompatibleDC(Some(sdc));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(mdc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let mut out = None;
        if let Some(dib) = dib {
            let old = SelectObject(mdc, dib.into());
            if BitBlt(mdc, 0, 0, w, h, Some(sdc), x0, y0, SRCCOPY).is_ok() && !bits.is_null() {
                let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                let (mut sum, mut n) = (0.0f32, 0u32);
                // Every 3rd pixel of the outer strip (12 px wide, leaving a 6 px margin)
                for y in (0..h).step_by(3) {
                    for x in (0..w).step_by(3) {
                        let inside_out = x < m - 6 || x >= w - m + 6 || y < m - 6 || y >= h - m + 6;
                        if !inside_out { continue; }
                        let i = ((y * w + x) * 4) as usize;
                        if i + 2 >= px.len() { continue; }
                        let (b, g, rr) = (px[i] as f32, px[i + 1] as f32, px[i + 2] as f32);
                        sum += (0.2126 * rr + 0.7152 * g + 0.0722 * b) / 255.0;
                        n += 1;
                    }
                }
                if n > 0 { out = Some(sum / n as f32); }
            }
            SelectObject(mdc, old);
            let _ = DeleteObject(dib.into());
        }
        let _ = DeleteDC(mdc);
        ReleaseDC(None, sdc);
        out
    }
}

/// Picks a widget's ink (with hysteresis so mid-luminance backgrounds don't flicker).
fn refresh_ink(hwnd: HWND, force: bool) {
    if crate::fullscreen() && !force { return; }
    let mode = ink_mode();
    let want = match mode {
        1 => Some(true),
        2 => Some(false),
        _ => {
            let cur = with_dw(hwnd, |w| w.light).unwrap_or(false);
            backdrop_luma(hwnd).map(|l| if cur { l > 0.50 } else { l > 0.62 })
        }
    };
    let Some(light) = want else { return };
    let ch = with_dw(hwnd, |w| { let c = w.light != light; w.light = light; c }).unwrap_or(false);
    if ch || force { unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
}

thread_local! {
    /// Window of the widget being painted (to know which piece of wallpaper is behind it)
    static CUR_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// Window of the widget being painted right now.
pub fn current_hwnd() -> Option<HWND> {
    let h = CUR_HWND.with(|c| c.get());
    (h != 0).then_some(HWND(h as _))
}

fn paint_real(hwnd: HWND) {
    CUR_HWND.with(|c| c.set(hwnd.0 as isize));
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        let anim = with_dw(hwnd, |w| {
            if w.target.is_none() {
                // On a new canvas, the static layer and brush caches are rebuilt
                w.target = make_target(hwnd);
                w.layer = None;
            }
            let Some(gpu) = w.target.as_ref() else { return false };
            let rt: ID2D1RenderTarget = { use windows::core::Interface; gpu.dc.cast().unwrap() };
            let swap = gpu.swap.clone();
            let s = scale(hwnd);
            let dt = crate::card::step(w.last_paint.elapsed().as_secs_f32().min(1.0 / 20.0));
            w.last_paint = Instant::now();
            if let Some(h) = w.hover { w.glow.entry(h).or_insert(0.0); }
            let mut moving = false;
            for (id, v) in w.glow.iter_mut() {
                let t = if w.hover == Some(*id) { 1.0 } else { 0.0 };
                let tau = if t > *v { 0.05 } else { 0.14 };
                if (t - *v).abs() < 0.01 { *v = t; } else { *v += (t - *v) * (1.0 - (-dt / tau).exp()); moving = true; }
            }
            w.glow.retain(|_, v| *v > 0.0);
            // Press depth: goes down fast and comes back a bit slower
            if let Some(p) = w.pressed { w.press.entry(p).or_insert(0.0); }
            for (id, v) in w.press.iter_mut() {
                let t = if w.pressed == Some(*id) { 1.0 } else { 0.0 };
                let tau = if t > *v { 0.035 } else { 0.11 };
                if (t - *v).abs() < 0.01 { *v = t; } else { *v += (t - *v) * (1.0 - (-dt / tau).exp()); moving = true; }
            }
            w.press.retain(|_, v| *v > 0.0);
            PRESS_NOW.with(|p| *p.borrow_mut() = w.press.clone());
            MOUSE_AT.with(|m| m.set(w.mouse));
            // Lift while dragging
            let lift_to = if w.drag.is_some_and(|d| d.2) { 1.0 } else { 0.0 };
            if (lift_to - w.lift).abs() > 0.005 { w.lift += (lift_to - w.lift) * (1.0 - (-dt / 0.09).exp()); moving = true; } else { w.lift = lift_to; }
            // Keep painting while dragging or gliding: the glass refracts the wallpaper beneath, and a still
            // frame kept the piece from where it was lifted (the glass "dragged" the old background)
            if lift_to > 0.0 || w.glide.is_some() { moving = true; }
            let fl = floating();
            // Ink fades between light and dark
            let ink_to = if w.light { 1.0 } else { 0.0 };
            if (ink_to - w.ink).abs() > 0.004 { w.ink += (ink_to - w.ink) * (1.0 - (-dt / 0.18).exp()); moving = true; } else { w.ink = ink_to; }
            let ink = w.ink;
            // Real and layout sizes: a non-responsive widget's legacy drawing is scaled (centred,
            // undistorted) to fit
            let (ww, wh) = w.dims;
            let (lw, lh) = w.ldims;
            let (fk, fox, foy) = fit(w.dims, w.ldims);
            // Resize grip: lights up with the mouse on the corner and while dragging
            let grip_to = if (w.grip_on || w.resize.is_some()) && w.morph.is_none() && w.dying.is_none() { 1.0 } else { 0.0 };
            if (grip_to - w.grip).abs() > 0.01 { w.grip += (grip_to - w.grip) * (1.0 - (-dt / 0.10).exp()); moving = true; } else { w.grip = grip_to; }
            // Resize: animated rect (in this window's DIP)
            if w.morph.is_some_and(|m| m.done()) { w.morph = None; }
            let morphing = w.morph.is_some();
            if morphing { moving = true; }
            let mr = w.morph.map(|m| m.rect()).unwrap_or([0.0, 0.0, ww, wh]);
            let t = age(w.born).max(0.0);
            // Stack swap: content (and card) slides vertically
            if w.swap.is_some_and(|s| s.incoming && s.at.elapsed().as_secs_f32() >= stack::SWAP_S) { w.swap = None; }
            let swap_k = w.swap.map(|s| (s.at.elapsed().as_secs_f32() / stack::SWAP_S).min(1.0));
            let (sy, sa) = match (w.swap, swap_k) { (Some(s), Some(k)) => stack::slide(k, s.dir, wh, s.incoming), _ => (0.0, 1.0) };
            if w.swap.is_some() { moving = true; }
            // Static layer: what changes at most once a second is painted to a bitmap and just blitted each
            // frame; moving parts go on top (`paint_live`)
            let layered = w.w.layered();
            if layered {
                let rtk = { use windows::core::Interface; rt.cast::<windows::core::IUnknown>().ok() };
                if w.layer.as_ref().is_none_or(|l| l.0 != rtk) {
                    w.layer = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: lw, height: lh }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok().map(|b| (rtk.clone(), b, false));
                }
                let need = moving || t < 1.4 || w.dying.is_some() || w.w.layer_stale() || w.layer.as_ref().is_some_and(|l| !l.2);
                if need {
                    if let Some((_, bt, ok)) = w.layer.as_mut() {
                        let brt: &ID2D1RenderTarget = bt;
                        brt.BeginDraw();
                        brt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                        let p2 = Painter { rt: brt, dw: &w.dw, cache: &w.lcache, h: 100.0, s };
                        let mut ui2 = make_ui(p2, brt, &w.f, lw, s, w.glow.clone(), w.hover, fl, ink);
                        w.w.paint(&mut ui2, &w.d, t, dt);
                        w.layer_hits = std::mem::take(&mut ui2.hits);
                        drop(ui2);
                        *ok = brt.EndDraw(None, None).is_ok();
                    }
                }
            }
            let p = Painter { rt: &rt, dw: &w.dw, cache: &w.cache, h: 100.0, s };
            let mut ui = make_ui(p, &rt, &w.f, lw, s, w.glow.clone(), w.hover, fl, ink);
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            // In test screenshots the widget sits over other windows: paint the wallpaper piece it would
            // have behind it on the desktop
            wallpaper::paint_test_backdrop(&ui, ww, wh);
            // Fade in/out inside the drawing itself (layered windows forced a CPU copy per frame).
            // Icons face: the widget slides toward its side and fades
            popup::push_alpha(&rt, fade_alpha(w) * sa);
            // (when resizing, the card follows the animated rect)
            if !fl { draw_card(&ui, [mr[0], mr[1] + sy, mr[2], mr[3]], ink); }
            // Entry: rises 12 px while growing from 0.965 to 1 with a slight bounce (from the centre);
            // not when resizing, the spring handles it
            let rise = if morphing { 0.0 } else { 1.0 - popup::ease_out((t / 0.55).min(1.0)) };
            let mut sc = if morphing { 1.0 } else { 0.965 + 0.035 * crate::ease_back((t / 0.6).min(1.0)) };
            // Dragging "lifts" it (2.5 % larger); removing shrinks it while fading
            sc *= 1.0 + 0.025 * w.lift;
            let die = if morphing || w.swap.is_some() { 0.0 } else { w.dying.map(|d| popup::ease_out((d.elapsed().as_secs_f32() / DIE_S).min(1.0))).unwrap_or(0.0) };
            sc *= 1.0 - 0.07 * die;
            let entry = windows_numerics::Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: ww / 2.0 * (1.0 - sc), M32: wh / 2.0 * (1.0 - sc) + 12.0 * rise + 6.0 * die + sy };
            // Layout → real size → entry/drag → resize rect
            let fit_m = windows_numerics::Matrix3x2 { M11: fk, M12: 0.0, M21: 0.0, M22: fk, M31: fox, M32: foy };
            let mk = (mr[2] / ww).min(mr[3] / wh);
            let morph_m = windows_numerics::Matrix3x2 { M11: mk, M12: 0.0, M21: 0.0, M22: mk, M31: mr[0] + (mr[2] - ww * mk) / 2.0, M32: mr[1] + (mr[3] - wh * mk) / 2.0 };
            rt.SetTransform(&mat_mul(&mat_mul(&fit_m, &entry), &morph_m));
            if layered {
                if let Some(bmp) = w.layer.as_ref().and_then(|l| l.1.GetBitmap().ok()) {
                    // Unscaled: pixel-exact (sharp); scaled (entry, drag, provisional layout): smoothed
                    let mode = if (sc - 1.0).abs() < 0.0005 && fk == 1.0 && !morphing { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
                    rt.DrawBitmap(&bmp, Some(&rect(0.0, 0.0, lw, lh)), 1.0, mode, None);
                }
                let still = t >= 1.4 && (sc - 1.0).abs() < 0.0005 && fk == 1.0 && !morphing && w.swap.is_none() && w.dying.is_none();
                trace::set_root(still.then(|| gpu._visual.clone()));
                w.w.paint_live(&mut ui, &w.d, t, dt);
                trace::set_root(None);
                let mut h = w.layer_hits.clone();
                h.append(&mut ui.hits);
                ui.hits = h;
            } else {
                w.w.paint(&mut ui, &w.d, t, dt);
            }
            rt.SetTransform(&popup::IDENTITY);
            if w.grip > 0.01 { draw_grip(&ui, ww, wh, w.grip); }
            let _ = s;
            crate::popup::pop_layer(&rt);
            // Stack dots: fixed on the edge (don't slide with content); during a swap only the incoming
            // one draws them, the pill moving from the previous dot to its own
            if let Some((n, idx)) = stack::dots(w.kind).filter(|_| !w.swap.is_some_and(|s| !s.incoming) && w.morph.is_none()) {
                let pos = match (w.swap, swap_k) { (Some(s), Some(k)) => s.from + (idx as f32 - s.from) * stack::ease(k), _ => idx as f32 };
                popup::push_alpha(&rt, fade_alpha(w));
                stack::draw_dots(&ui, ww, wh, n, pos);
                crate::popup::pop_layer(&rt);
            }
            let anim = moving || w.w.animating(t) || w.dying.is_some();

            // Short transitions (also between faces) on the frame clock; continuous content (charts, text) at 30 fps
            let fast = moving || t < 1.4 || w.dying.is_some() || w.w.smooth();
            FAST.with(|f| f.set(if fast { 15 } else { w.w.frame_ms() }));
            w.hits = std::mem::take(&mut ui.hits);
            drop(ui);
            let te = Instant::now();
            // Hand off to composition without waiting for vsync (doesn't block the thread). On a lost frame
            // (GPU device lost, resume) retry with new surfaces; otherwise a still widget kept a stale frame
            if rt.EndDraw(None, None).is_err() || swap.Present(0, DXGI_PRESENT(0)).is_err() { w.target = None; let _ = InvalidateRect(Some(hwnd), None, false); }
            ENDDRAW_MS.with(|e| e.set(e.get() + te.elapsed().as_secs_f32() * 1000.0));
            anim
        }).unwrap_or(false);
        let _ = EndPaint(hwnd, &ps);
        if anim && !covered_w(hwnd) {
            let ms = FAST.with(|f| f.get());
            if ms <= 15 { crate::vsync::animate(hwnd, TIMER_FRAME) } else { SetTimer(Some(hwnd), TIMER_FRAME, ms, None); }
        }
    }
}

/// "Card" style background under the content, in rect `mr` (x, y, width, height in DIP). More opaque
/// than panels for contrast over wallpaper; GPU composition doesn't round the window, so the card does.
fn draw_card(ui: &Ui, mr: [f32; 4], ink: f32) {
    let mix = |a: f32, b: f32| a + (b - a) * ink;
    let tint = ui.brush(rgba(mix(0.10, 0.96), mix(0.11, 0.96), mix(0.12, 0.97), mix(0.58, 0.62)));
    let (x0, y0, x1, y1) = (mr[0], mr[1], mr[0] + mr[2], mr[1] + mr[3]);
    unsafe {
        ui.rt.FillRoundedRectangle(&rrect(rect(x0, y0, x1, y1), 16.0), &tint);
        ui.rt.DrawRoundedRectangle(&rrect(rect(x0 + 0.5, y0 + 0.5, x1 - 0.5, y1 - 0.5), 15.5), &ui.wa(0.10), 1.0, None);
    }
}

fn hit_at(hwnd: HWND, x: i32, y: i32) -> Option<u32> {
    let s = scale(hwnd);
    let (x, y) = (x as f32 / s, y as f32 / s);
    with_dw(hwnd, |w| {
        // The grip covers whatever is in the corner
        if in_grip(w, x, y) { return None; }
        let (x, y) = w.to_lay(x, y);
        w.hits.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, i)| *i)
    }).flatten()
}

/// a · b (a first, then b) for Direct2D 2D transforms.
fn mat_mul(a: &windows_numerics::Matrix3x2, b: &windows_numerics::Matrix3x2) -> windows_numerics::Matrix3x2 {
    windows_numerics::Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21, M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21, M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31, M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

// ---- Resize grip
/// Does the point (window DIP) hit the grip? Only if the widget supports more than one size.
fn in_grip(w: &Dw, x: f32, y: f32) -> bool {
    w.dying.is_none() && x >= w.dims.0 - GRIP && y >= w.dims.1 - GRIP && x <= w.dims.0 && y <= w.dims.1 && all_sizes(w.kind).len() > 1 && !arrange::locked(w.kind)
}

/// Subtle bottom-right grip: a thin arc concentric with the rounded corner.
fn draw_grip(ui: &Ui, w: f32, h: f32, a: f32) {
    unsafe {
        let Ok(fac) = ui.rt.GetFactory() else { return };
        let Ok(geo) = fac.CreatePathGeometry() else { return };
        let Ok(sk) = geo.Open() else { return };
        // Corner centre (radius 16) and stroke radius, slightly inside the edge
        let (c, r) = (16.0f32, 11.0f32);
        let (cx, cy) = (w - c, h - c);
        let p = |deg: f32| { let t = deg.to_radians(); Vector2 { X: cx + r * t.cos(), Y: cy + r * t.sin() } };
        sk.BeginFigure(p(10.0), D2D1_FIGURE_BEGIN_HOLLOW);
        sk.AddArc(&D2D1_ARC_SEGMENT { point: p(80.0), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
        sk.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sk.Close();
        let cap = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
        ui.rt.DrawGeometry(&geo, &ui.brush(popup::ink_color(ui.ink, 0.55 * a)), 2.2, cap.as_ref());
    }
}

thread_local! {
    /// Open ghost outlines (one per drag) and their canvas
    static GHOSTS: RefCell<Vec<(HWND, Option<Gpu>)>> = const { RefCell::new(Vec::new()) };
}

/// Ghost outline window: click-through layer just above the widget.
fn ghost_new(over: HWND, r: RECT) -> HWND {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let Ok(g) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT, w!("GlassbarDeskGhost"), w!("Glassbar"), WS_POPUP,
            r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(hinst.into()), None) else { return HWND::default() };
        GHOSTS.with(|v| v.borrow_mut().push((g, None)));
        // Just above the widget (below whatever window was above it)
        let after = if std::env::var_os("MACBAR_WIDGETS").is_some() { HWND_TOPMOST } else {
            let prev = GetWindow(over, GW_HWNDPREV).unwrap_or_default();
            if prev.0.is_null() { HWND_TOP } else { prev }
        };
        let _ = SetWindowPos(g, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        g
    }
}

fn ghost_paint(g: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(g, &mut ps);
        GHOSTS.with(|v| {
            let mut v = v.borrow_mut();
            let Some(e) = v.iter_mut().find(|e| e.0 == g) else { return };
            if e.1.is_none() { e.1 = make_target(g); }
            let Some(gpu) = e.1.as_ref() else { return };
            let s = scale(g);
            let mut rc = RECT::default();
            let _ = GetClientRect(g, &mut rc);
            let (w, h) = (rc.right as f32 / s, rc.bottom as f32 / s);
            let dc = &gpu.dc;
            dc.BeginDraw();
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let fill = dc.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.04), None).ok();
            let line = dc.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.62), None).ok();
            let r = rrect(rect(1.0, 1.0, w - 1.0, h - 1.0), 16.0);
            if let Some(b) = fill { dc.FillRoundedRectangle(&r, &b); }
            if let Some(b) = line { dc.DrawRoundedRectangle(&r, &b, 1.5, None); }
            if dc.EndDraw(None, None).is_err() || gpu.swap.Present(0, DXGI_PRESENT(0)).is_err() { e.1 = None; }
        });
        let _ = EndPaint(g, &ps);
    }
}

unsafe extern "system" fn ghost_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { ghost_paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            // New size: resize the chain in place and paint now. Recreating it on every grip move dropped
            // the visual and the outline flickered (empty for a frame)
            WM_SIZE => {
                let (w, h) = ((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
                let sc = scale(hwnd);
                GHOSTS.with(|v| { if let Some(e) = v.borrow_mut().iter_mut().find(|e| e.0 == hwnd) { if let Some(g) = e.1.as_mut() { if !g.resize(w, h, sc) { e.1 = None; } } } });
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => { GHOSTS.with(|v| v.borrow_mut().retain(|e| e.0 != hwnd)); LRESULT(0) }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Starts a grip drag (or, as a test, leaves the outline pointing at `fake`).
fn resize_begin(hwnd: HWND, fake: Option<Sz>) {
    let Some(k) = with_dw(hwnd, |w| w.kind) else { return };
    let r = win_rect(hwnd);
    let ghost = ghost_new(hwnd, r);
    let cur = sz(k);
    with_dw(hwnd, |w| { w.resize = Some(Resize { origin: POINT { x: r.left, y: r.top }, target: cur, ghost, fake: fake.is_some() }); w.pressed = None; w.hover = None; });
    unsafe {
        if let Some(t) = fake { resize_target(hwnd, t); }
        else { SetCapture(hwnd); SetTimer(Some(hwnd), TIMER_RESIZE, 30, None); }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Snapping: the outline jumps to the supported size whose corner is closest to the cursor.
fn resize_move(hwnd: HWND) {
    let Some((rs, k)) = with_dw(hwnd, |w| w.resize.map(|r| (r, w.kind))).flatten() else { return };
    if rs.fake { return; }
    let mut c = POINT::default();
    unsafe { let _ = GetCursorPos(&mut c); }
    let s = scale(hwnd);
    let d = ((c.x - rs.origin.x) as f32 / s, (c.y - rs.origin.y) as f32 / s);
    let t = nearest_corner(d, &all_sizes(k));
    if t != rs.target { resize_target(hwnd, t); }
}

fn resize_target(hwnd: HWND, t: Sz) {
    let Some(rs) = with_dw(hwnd, |w| { if let Some(r) = w.resize.as_mut() { r.target = t; } w.resize }).flatten() else { return };
    // Exact size it will have on the grid
    let (w, h) = grid::size_px(t, scale(hwnd));
    unsafe {
        let _ = SetWindowPos(rs.ghost, None, rs.origin.x, rs.origin.y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = InvalidateRect(Some(rs.ghost), None, false);
    }
}

/// End of grip drag: on release (`commit`) switch to the outline's size; on Esc, nothing.
fn resize_end(hwnd: HWND, commit: bool) {
    let Some((rs, k)) = with_dw(hwnd, |w| w.resize.take().map(|r| (r, w.kind))).flatten() else { return };
    unsafe {
        let _ = KillTimer(Some(hwnd), TIMER_RESIZE);
        let _ = DestroyWindow(rs.ghost);
        if !rs.fake && GetCapture() == hwnd { let _ = ReleaseCapture(); }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    if commit && rs.target != sz(k) { set_sz(k, rs.target); }
}

/// Visual test: `MACBAR_SZ_GHOST=tiempo:grande` leaves the grip lit and the ghost outline of that size
/// on the widget, mid-drag. A trailing `!` (`tiempo:grande!`) also "drops" after 3 s (really resizes).
fn ghost_test() {
    let Ok(spec) = std::env::var("MACBAR_SZ_GHOST") else { return };
    let commit = spec.contains('!');
    let spec = spec.replace('!', "");
    for k in ALL {
        let Some(t) = env_sz_in(&spec, k.key()) else { continue };
        if !spec.split(',').any(|p| p.split_once(':').is_some_and(|(a, _)| a.trim() == k.key())) { continue; }
        let Some(h) = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) else { continue };
        with_dw(h, |w| w.grip_on = true);
        resize_begin(h, Some(t));
        if commit { unsafe { SetTimer(Some(h), TIMER_GHOST_DROP, 3000, None); } }
    }
}

const TIMER_GHOST_DROP: usize = 6;

fn lp_xy(lp: LPARAM) -> (i32, i32) { ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32) }

/// Where a widget dropped with rect `r` lands: with snap (default on), the nearest "Arrange widgets"
/// grid corner; without it, the 8-DIP snap. See `drop_in`. The `bool` = landed on the grid.
fn drop_spot(hwnd: HWND, r: RECT) -> (i32, i32, bool) {
    let (wa, s) = monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let (at, on) = drop_in(wa, s, r, &live_rects(Some(hwnd)), arrange::snap_on());
    (at.left, at.top, on)
}
/// Snap guide while dragging: ghost outline where it would land now (only on the grid and not where it is).
fn guide_update(hwnd: HWND) {
    let (x, y, on) = drop_spot(hwnd, win_rect(hwnd));
    guide_at(hwnd, on.then_some((x, y)));
}

/// Ghost outline at `spot` (unless it is exactly where the widget is), or none.
fn guide_at(hwnd: HWND, spot: Option<(i32, i32)>) {
    let r = win_rect(hwnd);
    let spot = spot.filter(|(x, y)| (x - r.left).abs() > 2 || (y - r.top).abs() > 2);
    let cur = with_dw(hwnd, |w| w.guide).flatten();
    unsafe {
        match (spot, cur) {
            (Some((x, y)), Some(g)) => { let _ = SetWindowPos(g, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
            (Some((x, y)), None) => { let g = ghost_new(hwnd, RECT { left: x, top: y, right: x + r.right - r.left, bottom: y + r.bottom - r.top }); with_dw(hwnd, |w| w.guide = Some(g)); }
            (None, Some(_)) => guide_off(hwnd),
            (None, None) => {}
        }
    }
}

/// One drag step (mouse or test), window already moved: if it clearly overlaps another, the rest move
/// aside live and the guide shows where it lands; otherwise, the grid snap guide.
pub(crate) fn drag_step(hwnd: HWND) {
    // Over the trash: no guide, no moving aside, it is about to be removed
    if trash::over() { arrange::drag_cancel(hwnd); guide_off(hwnd); return; }
    // With Ctrl over a same-size widget: it will stack (others stay; the guide marks it)
    if let Some(t) = stack::ctrl_target(hwnd) {
        arrange::drag_cancel(hwnd);
        unsafe { SetTimer(Some(hwnd), arrange::TIMER_DRAGESC, 30, None); }
        let r = win_rect(t);
        guide_at(hwnd, Some((r.left, r.top)));
        return;
    }
    match arrange::drag_move(hwnd) {
        Some(r) => guide_at(hwnd, Some((r.left, r.top))),
        None => guide_update(hwnd),
    }
}

/// Drag released: over another, the plan (swap or reflow, undoable); otherwise onto the grid (or the plain
/// snap with it off), never overlapping, closer than a gap to another, or outside the area.
pub(crate) fn drag_release(hwnd: HWND) {
    with_dw(hwnd, |w| { w.pressed = None; w.drag = None; });
    guide_off(hwnd);
    // Dropped with Ctrl on a same-size widget: they stack
    if let Some(t) = stack::ctrl_target(hwnd) {
        arrange::drag_cancel(hwnd);
        unsafe {
            let _ = KillTimer(Some(hwnd), arrange::TIMER_DRAGESC);
            let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        stack::stack_onto(hwnd, t);
        return;
    }
    let r = win_rect(hwnd);
    let (x, y) = match arrange::drag_drop(hwnd) {
        Some(t) => (t.left, t.top),
        None => {
            let (x, y, _) = drop_spot(hwnd, r);
            // Moved by hand: nothing left to undo (and no re-arrange until the next change)
            arrange::forget();
            (x, y)
        }
    };
    unsafe {
        let _ = KillTimer(Some(hwnd), arrange::TIMER_DRAGESC);
        let _ = SetWindowPos(hwnd, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        // Glide to its spot instead of jumping (saved on arrival)
        with_dw(hwnd, |w| w.glide = Some((POINT { x: r.left, y: r.top }, POINT { x, y }, Instant::now())));
        crate::vsync::animate(hwnd, TIMER_GLIDE);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Dropped on the trash: removed like in Settings; if re-enabled it returns to where it was before the
/// drag (not down by the trash).
fn trash_drop(hwnd: HWND, w0: POINT) {
    unsafe { let _ = KillTimer(Some(hwnd), arrange::TIMER_DRAGESC); }
    guide_off(hwnd);
    arrange::drag_cancel(hwnd);
    let Some(k) = with_dw(hwnd, |w| w.kind) else { return };
    let Some(i) = ALL.iter().position(|x| *x == k) else { return };
    // From a stack: first return to its slot (the next stacked one enters there, not by the trash)
    if stack::dots(k).is_some() { unsafe { let _ = SetWindowPos(hwnd, None, w0.x, w0.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); } }
    toggle_kind(i);
    set_ini_value(&pos_key(k), &format!("{},{}", w0.x, w0.y));
}

thread_local! {
    /// Drag cancelled with Esc: the button is still down and its release is not a click
    static ESC_UP: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// Esc mid-drag: everything goes back.
fn cancel_drag(hwnd: HWND) {
    unsafe { let _ = KillTimer(Some(hwnd), arrange::TIMER_DRAGESC); }
    let Some((_, w0, moved)) = with_dw(hwnd, |w| { w.pressed = None; w.drag.take() }).flatten() else { return };
    ESC_UP.with(|c| c.set(hwnd.0 as isize));
    unsafe { if GetCapture() == hwnd { let _ = ReleaseCapture(); } }
    guide_off(hwnd);
    arrange::drag_cancel(hwnd);
    trash::hide();
    if moved {
        let r = win_rect(hwnd);
        with_dw(hwnd, |w| w.glide = Some((POINT { x: r.left, y: r.top }, w0, Instant::now())));
        unsafe { crate::vsync::animate(hwnd, TIMER_GLIDE); }
    }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn guide_off(hwnd: HWND) {
    if let Some(g) = with_dw(hwnd, |w| w.guide.take()).flatten() { unsafe { let _ = DestroyWindow(g); } }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_WINDOWPOSCHANGING => {
                // Always just above the wallpaper: never in front of a normal window
                let pos = &mut *(lp.0 as *mut WINDOWPOS);
                if std::env::var_os("MACBAR_WIDGETS").is_some() { pos.hwndInsertAfter = HWND_TOPMOST; pos.flags &= !SWP_NOZORDER; return LRESULT(0); }
                let dragging = with_dw(hwnd, |w| w.drag.is_some() || w.resize.is_some()).unwrap_or(false);
                if !dragging {
                    // Widgets form a block just above the desktop. If this one is already in the block it
                    // stays; otherwise it goes under the first non-widget window.
                    let desk = desktop_window();
                    let mut cur = GetWindow(desk, GW_HWNDPREV).unwrap_or_default();
                    let mut inside = false;
                    while !cur.0.is_null() && (is_desk(cur) || cur == hwnd) {
                        if cur == hwnd { inside = true; break; }
                        cur = GetWindow(cur, GW_HWNDPREV).unwrap_or_default();
                    }
                    if inside { pos.flags |= SWP_NOZORDER; }
                    else {
                        pos.hwndInsertAfter = if cur.0.is_null() { HWND_TOP } else { cur };
                        pos.flags &= !SWP_NOZORDER;
                    }
                }
                LRESULT(0)
            }
            WM_TIMER => {
                match wp.0 {
                    TIMER_FRAME => { crate::vsync::stop(hwnd, TIMER_FRAME); let _ = InvalidateRect(Some(hwnd), None, false); }
                    // Dragging the grip: Esc cancels (the widget has no keyboard focus)
                    TIMER_RESIZE => { if GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 { resize_end(hwnd, false); } }
                    // Dragging the widget: Esc cancels and everything goes back
                    arrange::TIMER_DRAGESC => { if GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0 { cancel_drag(hwnd); } }
                    // Test (`MACBAR_SZ_GHOST=…!`): releases the fake grip
                    TIMER_GHOST_DROP => { let _ = KillTimer(Some(hwnd), TIMER_GHOST_DROP); with_dw(hwnd, |w| w.grip_on = false); resize_end(hwnd, true); }
                    TIMER_SEC => {
                        // All widgets tick on the second: one wake-up instead of one each
                        SetTimer(Some(hwnd), TIMER_SEC, sys::to_next_second(), None);
                        let r = with_dw(hwnd, |w| w.w.tick()).unwrap_or(false);
                        let hidden = covered_w(hwnd);
                        // Check the backdrop every 4 s, only if visible (covered, it would read the window above)
                        let tick_n = with_dw(hwnd, |w| { w.lum_n = w.lum_n.wrapping_add(1); w.lum_n }).unwrap_or(0);
                        if !hidden && tick_n % 4 == 1 { refresh_ink(hwnd, false); }
                        // Smart stack rotation (every 15 s, only if visible)
                        if !hidden && tick_n % 15 == 3 { stack::auto_tick(hwnd); }
                        // The first in the list decides whether data threads work
                        if DESKS.with(|d| d.borrow().first().map(|w| w.hwnd) == Some(hwnd)) { deskdata::set_visible(!covered()); }
                        // When uncovered, animations resume too (painting requests frames again)
                        if r && !hidden { let _ = InvalidateRect(Some(hwnd), None, false); }
                    }
                    TIMER_FADE => {
                        let (t, dying, ds) = with_dw(hwnd, |w| (age(w.born), w.dying, die_s(w))).unwrap_or((1.0, None, DIE_S));
                        if let Some(d) = dying {
                            // Leaving: fades and, when done, really closes
                            let k = (d.elapsed().as_secs_f32() / ds).min(1.0);
                            // (painting sets the opacity: see `fade_alpha`)
                            let _ = InvalidateRect(Some(hwnd), None, false);
                            if k >= 1.0 {
                                crate::vsync::stop(hwnd, TIMER_FADE);
                                DESKS.with(|ds| ds.borrow_mut().retain(|w| w.hwnd != hwnd));
                                sync_data_needs();
                                let _ = DestroyWindow(hwnd);
                                crate::wallpaper::forget(hwnd);
                            }
                            return LRESULT(0);
                        }
                        if t >= 0.35 { crate::vsync::stop(hwnd, TIMER_FADE); }
                        if t >= 0.0 { let _ = InvalidateRect(Some(hwnd), None, false); }
                    }
                    TIMER_GLIDE => {
                        // Smooth glide into its grid slot after drop
                        let g = with_dw(hwnd, |w| w.glide).flatten();
                        match g {
                            Some((a, b, t0)) => {
                                let k = popup::ease_out((t0.elapsed().as_secs_f32() / GLIDE_S).min(1.0));
                                let (x, y) = (a.x + ((b.x - a.x) as f32 * k).round() as i32, a.y + ((b.y - a.y) as f32 * k).round() as i32);
                                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                                if k >= 1.0 {
                                    crate::vsync::stop(hwnd, TIMER_GLIDE);
                                    with_dw(hwnd, |w| w.glide = None);
                                    save(true);
                                }
                            }
                            None => { crate::vsync::stop(hwnd, TIMER_GLIDE); }
                        }
                    }
                    // Travel when arranging
                    id if arrange::tick(hwnd, id) => {}
                    _ => {}
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (x, y) = lp_xy(lp);
                // On the corner grip: resize instead of move
                let s = scale(hwnd);
                if with_dw(hwnd, |w| w.resize.is_none() && w.morph.is_none() && in_grip(w, x as f32 / s, y as f32 / s)).unwrap_or(false) {
                    resize_begin(hwnd, None);
                    return LRESULT(0);
                }
                let id = hit_at(hwnd, x, y);
                ESC_UP.with(|c| c.set(0));
                with_dw(hwnd, |w| { w.drag = Some((c, POINT { x: r.left, y: r.top }, false)); w.pressed = id; w.glide = None; w.slide = None; });
                SetCapture(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                if with_dw(hwnd, |w| w.resize.is_some_and(|r| !r.fake)).unwrap_or(false) { resize_move(hwnd); return LRESULT(0); }
                let drag = with_dw(hwnd, |w| w.drag).flatten();
                if let Some((c0, w0, moved)) = drag {
                    let mut c = POINT::default();
                    let _ = GetCursorPos(&mut c);
                    let (dx, dy) = (c.x - c0.x, c.y - c0.y);
                    let th = (5.0 * scale_of(hwnd)) as i32;
                    // Locked: clicks still work, but it doesn't move
                    let locked = !moved && with_dw(hwnd, |w| arrange::locked(w.kind)).unwrap_or(false);
                    if moved || (!locked && (dx.abs() > th || dy.abs() > th)) {
                        // Drag starts: release any button under the mouse and lift
                        with_dw(hwnd, |w| { if let Some(d) = w.drag.as_mut() { d.2 = true; } w.pressed = None; });
                        let _ = SetWindowPos(hwnd, None, w0.x + dx, w0.y + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                        if !moved { let _ = InvalidateRect(Some(hwnd), None, false); arrange::cancel_preview(); trash::show(hwnd); }
                        // Over another: the rest move aside; otherwise the grid snap guide
                        drag_step(hwnd);
                    }
                    return LRESULT(0);
                }
                let (x, y) = lp_xy(lp);
                let h = hit_at(hwnd, x, y);
                let s = scale(hwnd);
                let ch = with_dw(hwnd, |w| {
                    let g = in_grip(w, x as f32 / s, y as f32 / s) || w.resize.is_some();
                    let c = w.hover != h || w.grip_on != g;
                    w.hover = h;
                    w.grip_on = g;
                    w.mouse = w.to_lay(x as f32 / s, y as f32 / s);
                    c || w.w.follows_mouse()
                }).unwrap_or(false);
                if ch { let _ = InvalidateRect(Some(hwnd), None, false); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => { with_dw(hwnd, |w| { w.hover = None; w.mouse = (-1.0, -1.0); if w.resize.is_none() { w.grip_on = false; } }); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            WM_SETCURSOR => {
                // Resize cursor over the grip and while dragging
                let mut c = POINT::default();
                let _ = GetCursorPos(&mut c);
                let r = win_rect(hwnd);
                let s = scale(hwnd);
                let on = with_dw(hwnd, |w| w.resize.is_some_and(|r| !r.fake) || in_grip(w, (c.x - r.left) as f32 / s, (c.y - r.top) as f32 / s)).unwrap_or(false);
                if on { if let Ok(cur) = LoadCursorW(None, IDC_SIZENWSE) { SetCursor(Some(cur)); return LRESULT(1); } }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_CAPTURECHANGED => {
                // Another window took the mouse mid grip-drag: cancel
                if HWND(lp.0 as _) != hwnd && with_dw(hwnd, |w| w.resize.is_some_and(|r| !r.fake)).unwrap_or(false) { resize_end(hwnd, false); }
                // (and the snap guide, if left halfway)
                guide_off(hwnd);
                LRESULT(0)
            }
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => { resize_end(hwnd, false); LRESULT(0) }
            WM_LBUTTONUP => {
                if with_dw(hwnd, |w| w.resize.is_some_and(|r| !r.fake)).unwrap_or(false) { resize_end(hwnd, true); return LRESULT(0); }
                // (before releasing capture: the trash checks where the cursor is)
                let in_trash = trash::over();
                trash::hide();
                let _ = ReleaseCapture();
                // (the release after cancelling a drag with Esc is not a click)
                if ESC_UP.with(|c| c.replace(0)) == hwnd.0 as isize { return LRESULT(0); }
                let drag = with_dw(hwnd, |w| { w.pressed = None; w.drag.take() }).flatten();
                guide_off(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                if let Some((_, w0, true)) = drag {
                    if in_trash { trash_drop(hwnd, w0); } else { drag_release(hwnd); }
                } else {
                    let _ = KillTimer(Some(hwnd), arrange::TIMER_DRAGESC);
                    let (x, y) = lp_xy(lp);
                    click(hwnd, x, y, false);
                }
                LRESULT(0)
            }
            WM_RBUTTONDOWN => { with_dw(hwnd, |w| w.rdown = true); LRESULT(0) }
            WM_RBUTTONUP => {
                if with_dw(hwnd, |w| std::mem::take(&mut w.rdown)).unwrap_or(false) {
                    let (x, y) = lp_xy(lp);
                    click(hwnd, x, y, true);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                // In a stack: over its dots, always the stack; elsewhere the widget first (if it doesn't use
                // the wheel, the stack)
                let r = win_rect(hwnd);
                let x = (lp_xy(lp).0 - r.left) as f32 / scale(hwnd);
                if stack::on_dots(hwnd, x) && stack::wheel(hwnd, d) { return LRESULT(0); }
                if with_dw(hwnd, |w| w.w.wheel(d)).unwrap_or(false) { let _ = InvalidateRect(Some(hwnd), None, false); }
                else { stack::wheel(hwnd, d); }
                LRESULT(0)
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => {
                let k = with_dw(hwnd, |w| { w.target = None; w.kind });
                let s = scale(hwnd);
                if let Some(k) = k {
                    // Cell and gap at the new scale (integers); drawing sized to the window
                    set_px_scale(k, s);
                    let (pw, ph) = grid::size_px(sz(k), s);
                    with_dw(hwnd, |w| { w.dims = size(k); w.ldims = layout_size(k); });
                    let _ = SetWindowPos(hwnd, None, 0, 0, pw, ph, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
                // Without a canvas the widget shows nothing (its visual was dropped): repaint now
                let _ = InvalidateRect(Some(hwnd), None, false);
                // New resolution, DPI or monitors: nothing may stick out or overlap
                arrange::screens_changed();
                LRESULT(0)
            }
            // The taskbar changed the work area
            WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => { arrange::screens_changed(); DefWindowProcW(hwnd, msg, wp, lp) }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Click on a zone: the widget decides, and any Windows work runs outside the borrow.
fn click(hwnd: HWND, x: i32, y: i32, right: bool) {
    let id = hit_at(hwnd, x, y);
    let s = scale(hwnd);
    let at = with_dw(hwnd, |w| w.to_lay(x as f32 / s, y as f32 / s)).unwrap_or((x as f32 / s, y as f32 / s));
    CLICK_AT.with(|c| c.set(at));
    let mut pt = POINT { x, y };
    unsafe { let _ = ClientToScreen(hwnd, &mut pt); }
    let act = with_dw(hwnd, |w| w.w.click(id, right, pt)).flatten();
    match act {
        Some(f) => f(),
        // Right-click where the widget has nothing of its own: remove it or add others
        None if right => {
            let Some(kind) = with_dw(hwnd, |w| w.kind) else { return };
            let others: Vec<(usize, &str)> = ALL.iter().enumerate().filter(|(_, k)| !shown(**k)).map(|(i, k)| (i, k.label())).collect();
            // Each entry with its action: remove, style, this widget's designs and add others
            enum Do { Remove, Style, Size, Design(usize), Add(usize), Arrange, Undo, Pin, Lock, Profiles, Stack, Unstack, Rotate, Nothing }
            let mut items: Vec<(String, Do)> = vec![(i18n::tf("Quitar «{}»", &[&kind.label()]), Do::Remove), (if floating() { i18n::t("Con fondo").into() } else { i18n::t("Sin fondo (flotantes)").into() }, Do::Style)];
            // "Size" submenu with supported sizes (current one checked)
            let szs = all_sizes(kind);
            let cur_sz = sz(kind);
            let sub: Vec<String> = szs.iter().map(|z| format!("{}{}", if *z == cur_sz { "✓  " } else { "      " }, i18n::t(z.name()))).collect();
            if szs.len() > 1 { items.push((String::new(), Do::Nothing)); items.push((i18n::t("Tamaño").into(), Do::Size)); }
            // Arrange all on the grid (undoable until the next manual change)
            items.push((i18n::t("Ordenar widgets").into(), Do::Arrange));
            if arrange::can_undo() { items.push((i18n::t("Deshacer orden").into(), Do::Undo)); }
            // Pinned: doesn't move when arranging (others go around it)
            items.push((format!("{}{}", if arrange::pinned(kind) { "✓  " } else { "      " }, i18n::t("Fijar en su sitio")), Do::Pin));
            // Locked: also can't be dragged or resized by hand
            items.push((format!("{}{}", if arrange::locked(kind) { "✓  " } else { "      " }, i18n::t("Bloquear posición")), Do::Lock));
            // Widget profiles: each opens its preview; last, save the current one
            let profs: Vec<String> = arrange::profiles::names().into_iter().map(|p| p.0).collect();
            let mut psub = profs.clone();
            psub.push(String::new());
            psub.push(i18n::t("Guardar disposición actual como perfil…").into());
            items.push((i18n::t("Perfiles de widgets").into(), Do::Profiles));
            // Stacks: stack with a same-size widget (or its stack), take out of its own, and rotation
            let cands = stack::candidates(hwnd);
            let ssub: Vec<String> = cands.iter().map(|(_, k)| match stack::dots(*k) {
                Some((n, _)) => i18n::tf("{} (pila de {})", &[&k.label(), &n.to_string()]),
                None => k.label().to_string(),
            }).collect();
            let stacked = stack::dots(kind).is_some();
            if !cands.is_empty() || stacked { items.push((String::new(), Do::Nothing)); }
            if !cands.is_empty() { items.push((i18n::t("Apilar con…").into(), Do::Stack)); }
            if stacked {
                items.push((i18n::t("Sacar de la pila").into(), Do::Unstack));
                items.push((format!("{}{}", if stack::rotation_on() { "✓  " } else { "      " }, i18n::t("Rotación inteligente")), Do::Rotate));
            }
            // Only designs that support the current size
            let vs = variants(kind);
            let comp = compatible_variants(kind, cur_sz);
            if comp.len() > 1 {
                items.push((String::new(), Do::Nothing));
                let cur = variant(kind);
                for n in comp { items.push((format!("{}{}", if n == cur { "✓  " } else { "      " }, i18n::tf("Diseño «{}»", &[&i18n::t(vs[n])])), Do::Design(n))); }
            }
            if !others.is_empty() { items.push((String::new(), Do::Nothing)); for (i, l) in &others { items.push((i18n::tf("Añadir «{}»", &[l]), Do::Add(*i))); } }
            let tree: Vec<(&str, &[String])> = items.iter().map(|s| (s.0.as_str(), match s.1 { Do::Size => &sub[..], Do::Profiles => &psub[..], Do::Stack => &ssub[..], _ => &[][..] })).collect();
            match context_menu_tree(&tree, pt).and_then(|(n, j)| items.get(n).map(|x| (&x.1, j))) {
                Some((Do::Remove, _)) => { if let Some(i) = ALL.iter().position(|k| *k == kind) { toggle_kind(i); } return; }
                Some((Do::Style, _)) => toggle_style(),
                Some((Do::Size, Some(j))) => { if let Some(z) = szs.get(j) { set_sz(kind, *z); } return; }
                Some((Do::Design(n), _)) => { set_variant(kind, *n); return; }
                Some((Do::Add(i), _)) => toggle_kind(*i),
                Some((Do::Arrange, _)) => { arrange::now(); return; }
                Some((Do::Undo, _)) => { arrange::undo(); return; }
                Some((Do::Pin, _)) => { arrange::toggle_pin(kind); return; }
                Some((Do::Lock, _)) => { arrange::toggle_lock(kind); return; }
                Some((Do::Stack, Some(j))) => { if let Some((t, _)) = cands.get(j) { stack::stack_onto(hwnd, *t); } return; }
                Some((Do::Unstack, _)) => { stack::take_out(hwnd); return; }
                Some((Do::Rotate, _)) => { stack::toggle_rotation(); return; }
                Some((Do::Profiles, Some(j))) => {
                    if j < profs.len() { arrange::profiles::preview(j); } else if j == profs.len() + 1 { crate::settings::open_wprofile_save(); }
                    return;
                }
                _ => {}
            }
        }
        None => {}
    }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

/// Context menu with submenus (our own `popmenu`): each entry is (text, children). Empty text = separator;
/// leading "✓  " = checked. Returns (entry index, child index if it was a submenu).
pub fn context_menu_tree(items: &[(&str, &[String])], pt: POINT) -> Option<(usize, Option<usize>)> {
    let popmenu::Pick::Id(c) = popmenu::run(tree_rows(items), popmenu::Opts::at_point(bar_hwnd(), pt)) else { return None };
    let (i, j) = ((c >> 8).checked_sub(1)?, c & 0xFF);
    Some((i, j.checked_sub(1)))
}

/// Rows for `context_menu_tree`: each returns ((entry + 1) << 8) | (child + 1).
pub(crate) fn tree_rows(items: &[(&str, &[String])]) -> Vec<popmenu::Row> {
    use popmenu::Row;
    items.iter().enumerate().map(|(i, (it, kids))| {
        if it.is_empty() { return Row::Sep; }
        if kids.is_empty() { return Row::item(it, (i + 1) << 8, true, false); }
        // (empty = separator)
        let sub = kids.iter().enumerate().map(|(j, k)| if k.is_empty() { Row::Sep } else { Row::item(k, ((i + 1) << 8) | (j + 1), true, false) }).collect();
        Row::sub(it, sub)
    }).collect()
}

/// Context menu (our own `popmenu`). Returns the chosen index.
pub fn context_menu(items: &[&str], pt: POINT) -> Option<usize> {
    let rows = items.iter().enumerate().map(|(i, it)| if it.is_empty() { popmenu::Row::Sep } else { popmenu::Row::item(it, i, true, false) }).collect();
    match popmenu::run(rows, popmenu::Opts::at_point(bar_hwnd(), pt)) { popmenu::Pick::Id(i) => Some(i), _ => None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, w: i32, h: i32) -> RECT { RECT { left: l, top: t, right: l + w, bottom: t + h } }

    #[test]
    fn keys_and_names_are_unique() {
        // The key names the widget in widgets.ini (spot, size, design, pin): it must not repeat
        let keys: std::collections::HashSet<&str> = ALL.iter().map(|k| k.key()).collect();
        assert_eq!(keys.len(), ALL.len());
        let labels: std::collections::HashSet<&str> = ALL.iter().map(|k| k.label()).collect();
        assert_eq!(labels.len(), ALL.len());
    }

    #[test]
    fn grid_dimensions() {
        let d: Vec<(f32, f32)> = Sz::ALL.iter().map(|z| z.dims()).collect();
        assert_eq!(d, vec![(170.0, 170.0), (360.0, 170.0), (740.0, 170.0), (170.0, 360.0), (360.0, 360.0), (360.0, 550.0), (740.0, 360.0)]);
        // Ini keys round-trip, and ñ and uppercase are accepted
        for z in Sz::ALL { assert_eq!(Sz::from_key(z.key()), Some(z)); }
        assert_eq!(Sz::from_key(" Pequeño "), Some(Sz::Small));
        assert_eq!(Sz::from_key("gigante"), None);
    }

    #[test]
    fn migrates_to_nearest_size() {
        let m = |k: Kind| nearest(legacy_size(k, 0), sizes(k, 0));
        assert_eq!(m(Kind::Weather), Sz::ExtraLarge); // 640×344
        assert_eq!(m(Kind::Music), Sz::ExtraLarge); // 640×340
        assert_eq!(m(Kind::Calendar), Sz::Large); // 380×350
        assert_eq!(m(Kind::Phone), Sz::Large); // 330×380
        assert_eq!(m(Kind::Clocks), Sz::Medium); // 380×170
        assert_eq!(m(Kind::Countdown), Sz::Medium); // 300×170
        assert_eq!(m(Kind::Photos), Sz::Large); // 380×260
        // Each alternate design supports the nearest of the seven to its legacy size (upgraders keep
        // their size), in `Sz::ALL` order, without repeats and never just one
        for k in ALL {
            for v in 1..variants(k).len() {
                let s = sizes(k, v);
                assert!(s.contains(&nearest(legacy_size(k, v), &Sz::ALL)), "{k:?} design {v}");
                assert!(s.len() >= 2, "{k:?} design {v}");
                let pos: Vec<usize> = s.iter().map(|z| Sz::ALL.iter().position(|a| a == z).unwrap()).collect();
                assert!(pos.windows(2).all(|p| p[0] < p[1]), "{k:?} design {v}: order");
                assert_eq!(nearest(legacy_size(k, v), s), nearest(legacy_size(k, v), &Sz::ALL), "{k:?} design {v}");
            }
        }
        // Phone supports neither Banda nor Extragrande; the classics support everything else
        assert!(!sizes(Kind::Phone, 0).contains(&Sz::Wide) && !all_sizes(Kind::Phone).contains(&Sz::ExtraLarge));
        assert_eq!(all_sizes(Kind::Weather).len(), 7);
        // A stored size the design doesn't support becomes the closest supported one
        assert_eq!(nearest(Sz::Large.dims(), sizes(Kind::Weather, 2)), Sz::Medium);
    }

    #[test]
    fn designs_by_size() {
        // Every offered size has at least one design supporting it (the picker is never empty)
        for k in ALL { for s in all_sizes(k) { assert!(!compatible_variants(k, s).is_empty(), "{k:?} {s:?}"); } }
        // Some from the table: Eye only square, Flip only horizontal, Sheet only large
        assert_eq!(compatible_variants(Kind::Clocks, Sz::Large), vec![0, 1, 2, 3]);
        assert_eq!(compatible_variants(Kind::Clocks, Sz::Wide), vec![0, 3]);
        assert_eq!(compatible_variants(Kind::Notes, Sz::Tall), vec![0]);
        assert_eq!(compatible_variants(Kind::Countdown, Sz::Wide), vec![0, 1]);
        assert_eq!(compatible_variants(Kind::Countdown, Sz::Small), vec![0]);
        assert_eq!(compatible_variants(Kind::System, Sz::Small), vec![0, 1]);
        assert_eq!(compatible_variants(Kind::System, Sz::Column), vec![0, 2]);
        assert_eq!(compatible_variants(Kind::Music, Sz::Large), vec![0, 1, 2, 3]);
        assert_eq!(compatible_variants(Kind::Music, Sz::Medium), vec![0, 2]);
        // Switching to a design that doesn't support the current size picks its closest one
        assert_eq!(nearest(Sz::Wide.dims(), sizes(Kind::Clocks, 1)), Sz::Large);
        assert_eq!(nearest(Sz::Column.dims(), sizes(Kind::Photos, 1)), Sz::Large);
        assert_eq!(nearest(Sz::Small.dims(), sizes(Kind::System, 2)), Sz::Large);
    }

    #[test]
    fn reads_ini_and_env() {
        let txt = "activados = 1\ntam_tiempo = mediano\ntam_musica=Pequeño\ntam_bolsa = nada\n";
        let get = |k: &str| ini_get(txt, &format!("tam_{k}")).and_then(|v| Sz::from_key(&v));
        assert_eq!(get("tiempo"), Some(Sz::Medium));
        assert_eq!(get("musica"), Some(Sz::Small));
        assert_eq!(get("bolsa"), None);
        assert_eq!(get("sistema"), None);
        assert_eq!(env_sz_in("grande", "tiempo"), Some(Sz::Large));
        assert_eq!(env_sz_in("tiempo:pequeno,musica:mediano", "musica"), Some(Sz::Medium));
        assert_eq!(env_sz_in("tiempo:pequeno,musica:mediano", "sistema"), None);
        // A general and a specific entry: the specific one wins
        assert_eq!(env_sz_in("grande, tiempo:pequeno", "tiempo"), Some(Sz::Small));
        assert_eq!(env_sz_in("grande, tiempo:pequeno", "sistema"), Some(Sz::Large));
    }

    #[test]
    fn grip_snapping() {
        let all = Sz::ALL;
        assert_eq!(nearest_corner((180.0, 160.0), &all), Sz::Small);
        assert_eq!(nearest_corner((700.0, 150.0), &all), Sz::Wide);
        assert_eq!(nearest_corner((380.0, 600.0), &all), Sz::Column);
        // Only among supported sizes
        assert_eq!(nearest_corner((740.0, 360.0), sizes(Kind::Phone, 0)), Sz::Large);
    }

    #[test]
    fn placement_without_overlaps() {
        let wa = r(0, 0, 1000, 800);
        // Free: stays where it wants
        assert_eq!(resolve(r(100, 100, 200, 200), wa, &[r(400, 100, 100, 100)], 16), (100, 100));
        // Exactly a gap away stays; touching (or closer than a gap) moves away to leave the gap
        assert_eq!(resolve(r(100, 100, 200, 200), wa, &[r(316, 100, 100, 100)], 16), (100, 100));
        assert_eq!(resolve(r(100, 100, 200, 200), wa, &[r(300, 100, 100, 100)], 16), (84, 100));
        assert_eq!(resolve(r(100, 100, 200, 200), wa, &[r(310, 100, 100, 100)], 16), (94, 100));
        // If no spot fits with the gap, not overlapping is enough
        assert_eq!(resolve(r(0, 0, 500, 800), wa, &[r(500, 0, 500, 800)], 16), (0, 0));
        // Overlaps another: goes to the nearest free spot, `gap` away from it
        let o = [r(250, 100, 300, 300)];
        let (x, y) = resolve(r(100, 100, 200, 200), wa, &o, 16);
        assert!(!overlaps(&r(x, y, 200, 200), &o[0]));
        assert_eq!((x, y), (34, 100));
        // Surrounded by several: no overlaps and still inside the area
        let os = [r(0, 0, 400, 400), r(420, 0, 400, 400), r(0, 420, 400, 380)];
        let (x, y) = resolve(r(50, 50, 300, 300), wa, &os, 16);
        assert!(os.iter().all(|o| !overlaps(&r(x, y, 300, 300), o)));
        assert!(x >= wa.left && y >= wa.top && x + 300 <= wa.right && y + 300 <= wa.bottom);
        // No room anywhere: inside the area even if overlapping
        assert_eq!(resolve(r(500, 500, 300, 300), wa, &[r(0, 0, 1000, 800)], 16), (500, 500));
    }

    #[test]
    fn default_and_legacy_spots_land_on_grid() {
        let szf = |k: Kind| nearest(legacy_size(k, 0), sizes(k, 0));
        let def = [Kind::Calendar, Kind::Weather, Kind::Music, Kind::System, Kind::Storage, Kind::Projects, Kind::Phone];
        for dpi in [1.0f32, 1.25, 1.5, 1.75] {
            let s = dpi * ZOOM;
            let wa = r(0, (30.0 * dpi) as i32, (2560.0 * dpi) as i32, (1350.0 * dpi) as i32);
            let (g, p, m) = (grid::gap_px(s), grid::pitch_px(s), grid::margin_px(s));
            let px = |k: Kind| grid::size_px(szf(k), s);
            // Default: already on the grid (from the right, from the top), no overlap, a gap apart
            let mut placed: Vec<(Kind, RECT)> = Vec::new();
            for k in def {
                let (x, y) = default_spot(wa, s, k, szf);
                let (w, h) = px(k);
                let others: Vec<RECT> = placed.iter().map(|q| q.1).collect();
                let at = settle(wa, s, r(x, y, w, h), &others, true);
                assert_eq!((at.left, at.top), (x, y), "{dpi} {k:?}: already on the grid");
                assert_eq!(((wa.right - m - at.right) % p, (at.top - wa.top - m) % p), (0, 0), "{dpi} {k:?}");
                placed.push((k, at));
            }
            let at = |k: Kind| placed.iter().find(|q| q.0 == k).unwrap().1;
            for (a, b) in [(Kind::Calendar, Kind::Storage), (Kind::Music, Kind::Weather), (Kind::System, Kind::Projects)] { assert_eq!(at(b).top - at(a).bottom, g, "{dpi}"); }
            assert_eq!(at(Kind::Calendar).left - at(Kind::Music).right, g);
            assert_eq!(at(Kind::Music).left - at(Kind::System).right, g);
            assert_eq!(at(Kind::System).left - at(Kind::Phone).right, g);
            // Spots saved with the old geometry (16-DIP gap, truncated sizes): each goes to the nearest grid
            // corner, without jumping far and keeping the same order
            let old = |v: f32| (v * s) as i32;
            let (og, om) = (old(16.0), old(28.0));
            let ow = |k: Kind| old(szf(k).dims().0);
            let oh = |k: Kind| old(szf(k).dims().1);
            let x3 = wa.right - om - ow(Kind::Calendar);
            let x2 = x3 - og - ow(Kind::Music);
            let x1 = x2 - og - ow(Kind::System);
            let y0 = wa.top + om;
            let saved = [(Kind::Calendar, x3, y0), (Kind::Storage, x3, y0 + oh(Kind::Calendar) + og), (Kind::Music, x2, y0), (Kind::Weather, x2, y0 + oh(Kind::Music) + og),
                (Kind::System, x1, y0), (Kind::Projects, x1, y0 + oh(Kind::System) + og)];
            let mut moved: Vec<(Kind, RECT)> = Vec::new();
            for (k, x, y) in saved {
                let (w, h) = px(k);
                let others: Vec<RECT> = moved.iter().map(|q| q.1).collect();
                let a = settle(wa, s, r(x, y, w, h), &others, true);
                assert!((a.left - x).abs() <= p / 2 && (a.top - y).abs() <= p / 2, "{dpi} {k:?}: jumped far");
                moved.push((k, a));
            }
            let mv = |k: Kind| moved.iter().find(|q| q.0 == k).unwrap().1;
            assert!(mv(Kind::System).right < mv(Kind::Music).left && mv(Kind::Music).right < mv(Kind::Calendar).left);
            for (a, b) in [(Kind::Calendar, Kind::Storage), (Kind::Music, Kind::Weather), (Kind::System, Kind::Projects)] {
                assert_eq!(mv(b).top - mv(a).bottom, g, "{dpi} {a:?}/{b:?}");
            }
            assert_eq!(mv(Kind::Calendar).left - mv(Kind::Music).right, g, "{dpi}");
        }
    }

    #[test]
    fn snapped_drop_leaves_grid_gap() {
        // Two widgets dropped close to each other (3 px apart, or slightly overlapping): with snap they land
        // on the grid exactly a gap apart; without snap they're never closer than a gap either
        for dpi in [1.0f32, 1.25, 1.5, 1.75] {
            let s = dpi * ZOOM;
            let wa = r(0, 30, 3000, 1500);
            let (g, p, m) = (grid::gap_px(s), grid::pitch_px(s), grid::margin_px(s));
            let (w, h) = grid::size_px(Sz::Large, s);
            let (pw, ph) = grid::size_px(Sz::Small, s);
            let a = drop_in(wa, s, r(m + 5, 30 + m - 2, w, h), &[], true).0;
            assert_eq!((a.left, a.top), (m, 30 + m));
            for (dx, dy) in [(3, 0), (-6, 4), (11, -9)] {
                let b = drop_in(wa, s, r(a.right + dx, a.top + dy, pw, ph), &[a], true).0;
                assert_eq!((b.left - a.right, b.top), (g, a.top), "{dpi} ({dx},{dy})");
                let c = drop_in(wa, s, r(b.left + dy, b.bottom + dx, pw, ph), &[a, b], true).0;
                assert_eq!((c.left, c.top - b.bottom, c.bottom), (b.left, g, a.bottom), "{dpi}: two stacked Pequeno equal one Grande");
                let free = drop_in(wa, s, r(a.right + dx, a.top + 40, pw, ph), &[a], false).0;
                assert!(free.left - a.right >= g || free.top >= a.bottom + g, "{dpi} no snap: {free:?}");
            }
            let _ = p;
        }
    }

    #[test]
    fn fits_inside_work_area() {
        let wa = r(0, 40, 1920, 1000); // bar on top
        assert_eq!(resolve(r(1800, 900, 360, 360), wa, &[], 16), (1560, 680));
        assert_eq!(resolve(r(-50, 0, 170, 170), wa, &[], 16), (0, 40));
        // Second monitor on the left (negative coordinates)
        let wa2 = r(-1280, 0, 1280, 1024);
        assert_eq!(resolve(r(-100, 900, 360, 360), wa2, &[], 16), (-360, 664));
        // Larger than the area: pinned top-left
        assert_eq!(resolve(r(10, 10, 2000, 200), wa, &[], 16), (0, 40));
    }

    #[test]
    fn provisional_scale_and_spring() {
        // 640×344 layout in a Pequeno: uniform scale, centred vertically
        let (k, ox, oy) = fit((170.0, 170.0), (640.0, 344.0));
        assert!((k - 170.0 / 640.0).abs() < 1e-5 && ox.abs() < 1e-3 && (oy - (170.0 - 344.0 * k) / 2.0).abs() < 1e-3);
        assert_eq!(fit((360.0, 360.0), (360.0, 360.0)), (1.0, 0.0, 0.0));
        assert_eq!(spring_k(0.0), 0.0);
        assert_eq!(spring_k(MORPH_S), 1.0);
        let peak = (0..65).map(|i| spring_k(i as f32 * 0.01)).fold(0.0f32, f32::max);
        assert!(peak > 1.0 && peak < 1.08, "bounce {peak}");
        assert!((spring_k(MORPH_S - 0.001) - 1.0).abs() < 0.01);
    }
}

