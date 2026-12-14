//! Island card: the island grows down into a card with controls (like the expanded Dynamic Island).
//! Per-pixel-alpha window (Direct2D on a DIB + `UpdateLayeredWindow`), so transparent areas pass clicks.
//! It is born with the island's exact shape; only once its first frame is on screen does the bar stop
//! painting the island (`owns_island`). Closing does the reverse.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32};

/// Max card width and height (the music tab's, DIP): the window has this size and the shape animates to
/// each tab's.
pub const CARD_W: f32 = 380.0;
pub const CARD_H: f32 = 168.0;

/// Card tabs (fixed order).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab { Call, Media, Timer, Shelf, Audio, Glance }

impl Tab { fn idx(self) -> u8 { match self { Tab::Call => 0, Tab::Media => 1, Tab::Timer => 2, Tab::Shelf => 3, Tab::Audio => 4, Tab::Glance => 5 } } }

/// All of them, in selector order.
const TABS: [Tab; 6] = [Tab::Call, Tab::Media, Tab::Timer, Tab::Shelf, Tab::Audio, Tab::Glance];

/// Audio outputs tab height with `n` outputs (header, one row per output and the volume).
pub fn audio_h(n: usize) -> f32 { (52.0 + n.min(5) as f32 * 40.0 + 64.0).max(150.0) }

/// Max window height (the shelf with two rows is the tallest).
pub const WIN_H: f32 = 320.0;

/// Shelf height with `n` files: header plus an 84 DIP row per four (empty: the drop zone).
pub fn shelf_h(n: usize) -> f32 { if n == 0 { 168.0 } else { 52.0 + n.div_ceil(4) as f32 * 84.0 + 10.0 } }

/// Card size for each tab (DIP).
pub fn tab_size(t: Tab) -> (f32, f32) {
    match t { Tab::Media => (CARD_W, CARD_H), Tab::Timer => (340.0, 150.0), Tab::Shelf => (CARD_W, shelf_h(live::SHELF.lock().unwrap().len())), Tab::Glance => (360.0, 150.0 + history_h()), Tab::Call => (340.0, 150.0), Tab::Audio => (360.0, audio_h(AUDIO_N.load(Ordering::Relaxed))) }
}

/// Tab to open on: the island mode's (1 = music, 2 = timer) if it has content; otherwise the first
/// that does.
pub fn initial_tab(isl_mode: u8, has_media: bool, has_timer: bool, has_shelf: bool) -> Option<Tab> { initial_tab_c(isl_mode, false, has_media, has_timer, has_shelf) }

/// Same, taking the call into account (it wins if the island shows it).
pub fn initial_tab_c(isl_mode: u8, has_call: bool, has_media: bool, has_timer: bool, has_shelf: bool) -> Option<Tab> {
    if has_call && (isl_mode == 5 || !(has_media || has_timer || has_shelf)) { return Some(Tab::Call); }
    match isl_mode {
        2 if has_timer => Some(Tab::Timer),
        1 if has_media => Some(Tab::Media),
        3 if has_shelf => Some(Tab::Shelf),
        _ if has_media => Some(Tab::Media),
        _ if has_timer => Some(Tab::Timer),
        _ if has_shelf => Some(Tab::Shelf),
        _ => None,
    }
}
/// Margin around the card for the shadow (except on the bar side).
const M: f32 = 16.0;
const RADIUS: f32 = 24.0;
const TIMER_POLL: usize = 1;
const TIMER_ANIM: usize = 2;

/// How it opened: a click tolerates longer outside before closing than a hover.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Origin { Click, #[allow(dead_code)] Hover, Drop }

/// Close reason.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Why { Leave, ClickOutside, Escape, Toggle, Empty, Fullscreen, OtherPanel, BarMoved, Alert }

/// Inputs for the close decision (see the plan's table, section 4).
#[derive(Clone, Copy, Debug)]
pub struct Watch {
    pub origin: Origin,
    /// Mouse is over the card.
    pub inside: bool,
    /// Consecutive milliseconds with the mouse outside.
    pub outside_ms: u32,
    /// Dragging something inside (the progress bar): nothing closes it except the essentials.
    pub dragging: bool,
    pub click_outside: bool,
    pub escape: bool,
    pub fullscreen: bool,
    pub other_panel: bool,
    /// There is something to show (music playing or paused).
    pub has_content: bool,
    /// Consecutive milliseconds without content.
    pub empty_ms: u32,
}

/// Grace period with the mouse outside before closing.
pub fn grace_ms(o: Origin) -> u32 { match o { Origin::Click | Origin::Drop => 700, Origin::Hover => 250 } }

/// Close now? Fullscreen and another panel always win; an ongoing drag blocks the rest; then click
/// outside, running out of content and mouse leaving.
pub fn should_close(w: &Watch) -> Option<Why> {
    if w.fullscreen { return Some(Why::Fullscreen); }
    if w.other_panel { return Some(Why::OtherPanel); }
    if w.escape { return Some(Why::Escape); }
    if w.dragging { return None; }
    if w.click_outside { return Some(Why::ClickOutside); }
    if !w.has_content && w.empty_ms >= 1500 { return Some(Why::Empty); }
    if !w.inside && w.outside_ms >= grace_ms(w.origin) { return Some(Why::Leave); }
    None
}

/// Window rect (screen px: left, top, right, bottom) and card position inside it. The card centres
/// under the island (`isl`, px), fits the monitor with `edge` px margin and its bar-side edge matches
/// the island's. `m` = shadow margin.
pub fn place(isl: (i32, i32, i32, i32), size: (i32, i32), m: i32, edge: i32, mon: (i32, i32, i32, i32), bottom: bool) -> ((i32, i32, i32, i32), (i32, i32)) {
    let (w, h) = size;
    let cx = (isl.0 + isl.2) / 2;
    let lo = mon.0 + edge;
    let hi = (mon.2 - edge - w).max(lo);
    let left = (cx - w / 2).clamp(lo, hi);
    let (top, bot) = if bottom { (isl.3 - h, isl.3) } else { (isl.1, isl.1 + h) };
    let win = if bottom { (left - m, top - m, left + w + m, bot) } else { (left - m, top, left + w + m, bot + m) };
    (win, (left - win.0, top - win.1))
}

pub static OWNS: AtomicBool = AtomicBool::new(false);
/// How expanded the music island is right now (0..1, f32 bits): set by the bar.
pub static ISL_OPEN: AtomicU32 = AtomicU32::new(0);
/// Current island mode: 0 = none, 1 = music, 2 = timer, 3 = shelf, 4 = notice.
pub static ISL_MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Does the card paint the island (so the bar must not)?
pub fn owns_island() -> bool { OWNS.load(Ordering::Relaxed) }

/// Bits: 1 = island click opens the card, 2 = opens on hover, 4 = Glance with an empty island.
/// 0xFF = not read from config.ini yet.
static OPTS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0xFF);
pub const OPT_CLICK: u8 = 1;
pub const OPT_HOVER: u8 = 2;
pub const OPT_GLANCE: u8 = 4;

fn opts() -> u8 {
    let v = OPTS.load(Ordering::Relaxed);
    if v != 0xFF { return v; }
    let is = |k: &str, val: &str| sys::config_value(k).is_some_and(|x| x.eq_ignore_ascii_case(val));
    let mut b = 0;
    if !is("tarjeta_clic", "pausar") { b |= OPT_CLICK; }
    if is("tarjeta_hover", "si") { b |= OPT_HOVER; }
    if is("tarjeta_vistazo", "si") { b |= OPT_GLANCE; }
    OPTS.store(b, Ordering::Relaxed);
    b
}
pub fn opt(bit: u8) -> bool { opts() & bit != 0 }

/// Changes a setting and saves it to config.ini.
pub fn toggle_opt(bit: u8) {
    let b = opts() ^ bit;
    OPTS.store(b, Ordering::Relaxed);
    match bit {
        OPT_CLICK => sys::set_config_value("tarjeta_clic", if b & bit != 0 { "abrir" } else { "pausar" }),
        OPT_HOVER => sys::set_config_value("tarjeta_hover", if b & bit != 0 { "si" } else { "no" }),
        _ => sys::set_config_value("tarjeta_vistazo", if b & bit != 0 { "si" } else { "no" }),
    }
}

/// Does clicking the island open the card? ("tarjeta_clic" setting; "pausar" = legacy behaviour)
pub fn click_opens() -> bool { opt(OPT_CLICK) }
pub fn hover_opens() -> bool { opt(OPT_HOVER) && !crate::profiles::presenting() }
const HISTORY_N: usize = 3;
const HISTORY_ROW: f32 = 22.0;
/// Height added to Glance by the latest notices.
fn history_h() -> f32 { let n = live::HISTORIAL.lock().unwrap().len().min(HISTORY_N); if n == 0 { 0.0 } else { n as f32 * HISTORY_ROW + 10.0 } }

pub fn glance_on() -> bool { opt(OPT_GLANCE) }

/// Value (0..1) of a notice's bar, as on the island.
fn hud_value(h: live::Hud) -> f32 {
    use live::Hud::*;
    match h {
        Volume(v, m) => if m { 0.0 } else { v },
        Bright(b) => b,
        Power(pc, _) | LowBat(pc) | Claude(pc) | Mem(pc) | Cpu(pc) | Disk(pc) => pc as f32 / 100.0,
        Full => 1.0,
        _ => 0.0,
    }
}

/// Notices that close the card so they show on the island as usual.
fn hud_closes(h: live::Hud, tab: Tab) -> bool {
    matches!(h, live::Hud::LowBat(_) | live::Hud::Present(true)) || (h == live::Hud::TimerDone && tab != Tab::Timer)
}

/// Notices not worth repeating inside the card (the tab itself already shows it).
fn hud_skip(h: live::Hud, tab: Tab) -> bool {
    matches!(h, live::Hud::Shelf) || (tab == Tab::Timer && matches!(h, live::Hud::Pomo(..) | live::Hud::TimerDone))
}

struct Surface { dc: HDC, bmp: HBITMAP, old: HGDIOBJ, w: i32, h: i32, bits: *const u8 }

impl Surface {
    fn new(w: i32, h: i32) -> Option<Surface> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() { return None; }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) if !bits.is_null() => b,
                Ok(b) => { let _ = DeleteObject(b.into()); let _ = DeleteDC(dc); return None; }
                Err(_) => { let _ = DeleteDC(dc); return None; }
            };
            let old = SelectObject(dc, bmp.into());
            Some(Surface { dc, bmp, old, w, h, bits: bits as *const u8 })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) { unsafe { SelectObject(self.dc, self.old); let _ = DeleteObject(self.bmp.into()); let _ = DeleteDC(self.dc); } }
}

struct CardFonts { clock: IDWriteTextFormat, icon_s: IDWriteTextFormat, big: IDWriteTextFormat, lbl: IDWriteTextFormat, title: IDWriteTextFormat, sub: IDWriteTextFormat, small: IDWriteTextFormat, tiny: IDWriteTextFormat, icon: IDWriteTextFormat, icon_l: IDWriteTextFormat,
    // The island's (for the first and last frame, identical to the bar's)
    i_title: IDWriteTextFormat, i_small: IDWriteTextFormat, i_icon: IDWriteTextFormat }

/// Are Windows animations off? (Accessibility > Visual effects; MACBAR_REDUCED=1 simulates it)
/// User-chosen no animations (Settings > Appearance), even if Windows has them. 0 = unread.
static NO_ANIM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub(crate) fn sin_animaciones() -> bool {
    let v = NO_ANIM.load(std::sync::atomic::Ordering::Relaxed);
    if v != 0 { return v == 2; }
    let on = crate::sys::config_value("sin_animaciones").is_some_and(|v| v == "1");
    NO_ANIM.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
    on
}
pub(crate) fn alternar_animaciones() {
    let on = !sin_animaciones();
    if on { crate::sys::set_config_value("sin_animaciones", "1"); } else { crate::sys::remove_config_value("sin_animaciones"); }
    NO_ANIM.store(if on { 2 } else { 1 }, std::sync::atomic::Ordering::Relaxed);
}

/// Animation speed: 0 slow, 1 normal, 2 fast (`anim_velocidad` in config.ini). Applied by stretching each
/// frame's time step, so all springs change together without touching their constants.
static ANIM_SPEED: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(u8::MAX);
pub(crate) fn velocidad_idx() -> usize {
    let v = ANIM_SPEED.load(std::sync::atomic::Ordering::Relaxed);
    if v != u8::MAX { return v as usize; }
    let i = crate::sys::config_value("anim_velocidad").and_then(|v| v.trim().parse::<u8>().ok()).filter(|v| *v < 3).unwrap_or(1);
    ANIM_SPEED.store(i, std::sync::atomic::Ordering::Relaxed);
    i as usize
}
pub(crate) fn set_velocidad(i: usize) {
    if i == 1 { crate::sys::remove_config_value("anim_velocidad") } else { crate::sys::set_config_value("anim_velocidad", &i.to_string()) }
    ANIM_SPEED.store(i.min(2) as u8, std::sync::atomic::Ordering::Relaxed);
}
/// Animation time step: the real one (already clamped) times the chosen speed factor.
pub(crate) fn paso(dt: f32) -> f32 { dt * [0.6, 1.0, 1.6][velocidad_idx()] }

pub(crate) fn reduced_motion() -> bool {
    if std::env::var_os("MACBAR_REDUCED").is_some() || sin_animaciones() { return true; }
    let mut on = windows::core::BOOL(1);
    unsafe { let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    !on.as_bool()
}

/// Spring with a hint of bounce (same as the island). Returns true while moving.
fn spring(x: &mut f32, v: &mut f32, target: f32, dt: f32) -> bool {
    let d = target - *x;
    if d.abs() < 0.3 && v.abs() < 6.0 { *x = target; *v = 0.0; return false; }
    let (k, c) = (380.0_f32, 2.0 * 380.0_f32.sqrt() * 0.72);
    *v += (k * d - c * *v) * dt;
    *x += *v * dt;
    true
}

/// Smooth approach without bounce (highlights, small scales).
fn ease_to(x: &mut f32, target: f32, tau: f32, dt: f32) -> bool {
    if (target - *x).abs() < 0.002 { *x = target; return false; }
    *x += (target - *x) * (1.0 - (-dt / tau).exp());
    true
}

fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

struct Card {
    hwnd: HWND,
    fac: ID2D1Factory,
    rt: Option<ID2D1DCRenderTarget>,
    surf: Option<Surface>,
    dw: IDWriteFactory,
    cache: RefCell<Caches>,
    f: CardFonts,
    /// Window (screen px) and card position inside it (px).
    win: (i32, i32, i32, i32),
    off: (i32, i32),
    s: f32,
    bottom: bool,
    origin: Origin,
    open: bool,
    opened: Instant,
    closed_at: Instant,
    // Shape: animated width and height (DIP) with their velocity
    w: f32, vw: f32, h: f32, vh: f32,
    // Mouse
    hover: Option<u8>,
    pressed: Option<u8>,
    glow: [f32; 64],
    hits: Vec<(D2D_RECT_F, u8)>,
    outside_since: Option<Instant>,
    empty_since: Option<Instant>,
    btn_prev: (bool, bool, bool),
    // Music
    art: Option<(u64, ID2D1Bitmap)>,
    art_at: Instant,
    art_k: f32,
    shown_title: (String, String),
    prev_title: (String, String),
    title_at: Instant,
    lines: (String, f32, Vec<String>),
    play: (bool, Instant),
    last: Instant,
    /// Dragging the progress bar: fraction (0..1) under the mouse.
    drag: Option<f32>,
    /// Progress bar "active" (hovered or dragged): it thickens and the knob appears.
    bar_k: f32,
    /// After a seek, the position shown while the player catches up.
    hold: Option<(f32, Instant)>,
    /// Progress bar ends (DIP) and duration, to convert the mouse into time.
    bar_span: (f32, f32, f32),
    /// Window that had focus before opening (restored on close).
    prev_fg: HWND,
    tab: Tab,
    /// Previous tab, when it changed and towards which side (+1 right, -1 left).
    tab_prev: Option<(Tab, Instant, f32)>,
    /// Active tab pill (animated x, DIP relative to the card).
    tab_x: f32,
    /// Big countdown: digits roll on change.
    roll: Roll,
    /// Round-capped stroke (rings).
    cap: Option<ID2D1StrokeStyle>,
    /// Dashed stroke (drop zone).
    dash: Option<ID2D1StrokeStyle>,
    /// Files being dragged over the card.
    dropping: bool,
    /// Shelf icons on the GPU (shelf version, icons).
    shelf_bmps: (u64, Vec<Option<ID2D1Bitmap>>),
    /// When each shelf file appeared (new ones enter one after another).
    seen: HashMap<String, Instant>,
    /// Pressed on a file: which and where (to start dragging it out).
    press_item: Option<(usize, i32, i32)>,
    /// A native menu is open (its clicks don't count as "click outside").
    menu_open: bool,
    /// Notice inside the card: the last one (for its exit), visibility (0..1) and its animated bar.
    hud_last: Option<live::Hud>,
    hud_k: f32,
    hud_val: f32,
    /// Windows animations are off (checked on open).
    reduced: bool,
    /// Horizontal swipe: accumulated, last movement and last tab change.
    swipe: (i32, Instant, Instant),
}

thread_local! { static CARD: RefCell<Option<Card>> = const { RefCell::new(None) }; }

pub fn is_open() -> bool { CARD.with(|c| c.borrow().as_ref().is_some_and(|c| c.open)) }

/// Bar island in screen px, its expansion (0..1) and the bar scale.
fn island_px() -> Option<((i32, i32, i32, i32), f32, f32)> {
    let bar = bar_hwnd();
    let s = scale_of(bar);
    let mut br = RECT::default();
    unsafe { GetWindowRect(bar, &mut br).ok()?; }
    let r = GFX.with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().map(|g| g.isl_rect)))?;
    let t = f32::from_bits(ISL_OPEN.load(Ordering::Relaxed));
    let px = |v: f32| (v * s).round() as i32;
    Some(((br.left + px(r.left), br.top + px(r.top), br.left + px(r.right), br.top + px(r.bottom)), t, s))
}

fn ensure() -> Option<()> {
    if CARD.with(|c| c.borrow().is_some()) { return Some(()); }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("GlassbarCard");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).ok()?, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!("Isla de Glassbar"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).ok()?;
        let fac: ID2D1Factory = popup::factory()?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
        let mk = |fam, size, wt| make_format(&dw, fam, size, wt);
        let f = CardFonts {
            clock: mk(FONT, 36.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), icon_s: mk(ICONS, 13.0, DWRITE_FONT_WEIGHT_NORMAL), big: mk(FONT, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), lbl: mk(FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            title: mk(FONT, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), sub: mk(FONT, 12.5, DWRITE_FONT_WEIGHT_NORMAL), small: mk(FONT, 11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), tiny: mk(FONT, 8.5, DWRITE_FONT_WEIGHT_BOLD),
            icon: mk(ICONS, 17.0, DWRITE_FONT_WEIGHT_NORMAL), icon_l: mk(ICONS, 24.0, DWRITE_FONT_WEIGHT_NORMAL),
            i_title: mk(FONT, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), i_small: mk(FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL), i_icon: mk(ICONS, 12.5, DWRITE_FONT_WEIGHT_NORMAL),
        };
        let dash = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, dashStyle: D2D1_DASH_STYLE_DASH, ..Default::default() }, None).ok();
        let cap = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
        let old = Instant::now() - Duration::from_secs(5);
        let c = Card { hwnd, fac, rt: None, surf: None, dw, cache: RefCell::new(Caches::default()), f, win: (0, 0, 1, 1), off: (0, 0), s: 1.0, bottom: false,
            origin: Origin::Click, open: false, opened: old, closed_at: old, w: 0.0, vw: 0.0, h: PILL_H, vh: 0.0, hover: None, pressed: None, glow: [0.0; 64], hits: Vec::new(),
            outside_since: None, empty_since: None, btn_prev: (false, false, false), art: None, art_at: old, art_k: 1.0, shown_title: Default::default(), prev_title: Default::default(),
            title_at: old, lines: (String::new(), 0.0, Vec::new()), play: (false, old), last: Instant::now(),
            drag: None, bar_k: 0.0, hold: None, bar_span: (0.0, 0.0, 0.0), prev_fg: HWND::default(),
            tab: Tab::Media, tab_prev: None, tab_x: f32::NAN, roll: Roll::default(),
            cap, dash, dropping: false, shelf_bmps: (u64::MAX, Vec::new()), seen: HashMap::new(), press_item: None, menu_open: false, hud_last: None, hud_k: 0.0, hud_val: 0.0, reduced: false, swipe: (0, old, old) };
        CARD.with(|x| *x.borrow_mut() = Some(c));
        // Files dropped on the card go to the shelf
        dnd::register(hwnd, true);
    }
    Some(())
}

/// Opens the card from the island (or closes it if already open).
fn dbg(m: &str) { if std::env::var_os("MACBAR_CARDTEST").is_some() { use std::io::Write; if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("glassbar_card.log")) { let _ = writeln!(f, "{m}"); } } }

pub fn open(origin: Origin) { open_tab(origin, None) }

/// Opens the card on a tab (None = the island mode's).
pub fn open_tab(origin: Origin, want: Option<Tab>) {
    let (has_media, has_timer, has_shelf) = (MEDIA.lock().unwrap().is_some(), live::timer_left().is_some(), !live::SHELF.lock().unwrap().is_empty());
    let has_call = live::CALL.lock().unwrap().is_some();
    dbg(&format!("open: fullscreen={} media={has_media} timer={has_timer} abierta={}", crate::fullscreen(), is_open()));
    if crate::fullscreen() { return; }
    if is_open() { if origin != Origin::Drop { close(Why::Toggle); } return; }
    let tab = match want {
        Some(Tab::Timer) if has_timer => Tab::Timer,
        Some(Tab::Media) if has_media => Tab::Media,
        // Dragging files opens the shelf even if empty (that's where they're dropped)
        Some(Tab::Shelf) if has_shelf || origin == Origin::Drop => Tab::Shelf,
        Some(Tab::Glance) => Tab::Glance,
        Some(Tab::Audio) => { refresh_outputs(); Tab::Audio }
        Some(Tab::Call) if has_call => Tab::Call,
        _ => match initial_tab_c(ISL_MODE.load(Ordering::Relaxed), has_call, has_media, has_timer, has_shelf) { Some(t) => t, None => return },
    };
    if ensure().is_none() { dbg("ensure falló"); return; }
    let Some((isl, _, s)) = island_px() else { dbg("sin isla"); return };
    dbg(&format!("isla {isl:?} escala {s}"));
    // One panel at a time
    ccenter::close();
    tray::close();
    popup::hide_all();
    let bottom = crate::bar_bottom();
    let mon = unsafe {
        let hm = MonitorFromWindow(bar_hwnd(), MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        (mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom)
    };
    let size = ((CARD_W * s).round() as i32, (WIN_H * s).round() as i32);
    let (win, off) = place(isl, size, (M * s).round() as i32, (8.0 * s).round() as i32, mon, bottom);
    let hwnd = CARD.with(|c| {
        let mut c = c.borrow_mut();
        let c = c.as_mut()?;
        let was_closing = c.surf.is_some() && !c.open;
        // If it was closing, grow back from where it was; otherwise start with the island's shape
        if !was_closing || c.win != win {
            c.w = (isl.2 - isl.0) as f32 / s;
            c.h = PILL_H;
            c.vw = 0.0;
            c.vh = 0.0;
        }
        if !was_closing {
            // Leftovers from last time don't animate on open: no sliding old title, no play-button pop, no
            // fading highlights, no rolling digits
            let old = Instant::now() - Duration::from_secs(5);
            let m = MEDIA.lock().unwrap().clone();
            c.shown_title = m.as_ref().map(|m| (m.title.clone(), m.artist.clone())).unwrap_or_default();
            c.prev_title = Default::default();
            c.title_at = old;
            c.play = (m.as_ref().is_some_and(|m| m.playing), old);
            c.art_k = if m.as_ref().is_some_and(|m| !m.playing) { 0.92 } else { 1.0 };
            c.art_at = old;
            c.glow = [0.0; 64];
            c.bar_k = 0.0;
            c.roll = Roll::default();
        }
        let (ww, wh) = (win.2 - win.0, win.3 - win.1);
        if c.surf.as_ref().is_none_or(|x| x.w != ww || x.h != wh) { c.surf = Surface::new(ww, wh); }
        c.win = win;
        c.off = off;
        c.s = s;
        c.bottom = bottom;
        c.origin = origin;
        c.open = true;
        c.opened = Instant::now();
        c.hover = None;
        c.pressed = None;
        c.outside_since = None;
        c.empty_since = None;
        // What's pressed right now (the opening click) doesn't count as "click outside"
        c.btn_prev = (true, true, true);
        c.last = Instant::now();
        c.drag = None;
        c.hold = None;
        c.tab = tab;
        c.tab_prev = None;
        c.tab_x = f32::NAN;
        c.dropping = origin == Origin::Drop;
        c.press_item = None;
        c.menu_open = false;
        c.hud_last = None;
        c.hud_k = 0.0;
        c.reduced = reduced_motion();
        // Files already present don't play their entrance
        let old = Instant::now() - Duration::from_secs(5);
        c.seen = live::SHELF.lock().unwrap().iter().map(|x| (x.0.clone(), old)).collect();
        Some(c.hwnd)
    });
    let Some(hwnd) = hwnd else { return };
    // First frame (identical to the island) on screen; then the bar stops painting it
    render();
    unsafe {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        OWNS.store(true, Ordering::Relaxed);
        let _ = InvalidateRect(Some(bar_hwnd()), None, false);
        // The bar stops painting its island now (like `finish`, reversed): otherwise both overlapped for a
        // few frames and the island's light rim looked twice as bright
        let _ = UpdateWindow(bar_hwnd());
        SetTimer(Some(hwnd), TIMER_POLL, 30, None);
        SetTimer(Some(hwnd), TIMER_ANIM, 15, None);
        // Opened by click: takes the keyboard (space, arrows, Esc); focus is restored on close
        if origin == Origin::Click {
            let fg = GetForegroundWindow();
            CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.prev_fg = if fg == hwnd { c.prev_fg } else { fg }; });
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Closes the card: shrinks back into the island. Some reasons remove it instantly.
pub fn close(why: Why) {
    let instant = matches!(why, Why::Fullscreen | Why::BarMoved);
    let hwnd = CARD.with(|c| c.borrow_mut().as_mut().filter(|c| c.open).map(|c| { c.open = false; c.closed_at = Instant::now(); c.pressed = None; c.drag = None; c.hwnd }));
    let Some(hwnd) = hwnd else { return };
    if instant { finish(hwnd); return; }
    // Focus returns to the app now, not after shrinking, so keys typed right after Esc go to it. With
    // "Toggle" something may have just opened (player, file) and keeps focus; `finish` handles that.
    if matches!(why, Why::Escape | Why::Leave | Why::Empty | Why::Alert) { give_back_focus(hwnd); }
    unsafe { SetTimer(Some(hwnd), TIMER_ANIM, 15, None); }
}

/// Returns focus to the window that had it before opening (if the card still has it).
fn give_back_focus(hwnd: HWND) {
    let prev = CARD.with(|c| c.borrow_mut().as_mut().map(|c| std::mem::take(&mut c.prev_fg))).unwrap_or_default();
    unsafe { if GetForegroundWindow() == hwnd && !prev.0.is_null() && IsWindow(Some(prev)).as_bool() { let _ = SetForegroundWindow(prev); } }
}

/// End of closing: the bar paints the island again, then the card hides.
fn finish(hwnd: HWND) {
    OWNS.store(false, Ordering::Relaxed);
    give_back_focus(hwnd);
    unsafe {
        if GetCapture() == hwnd { let _ = ReleaseCapture(); }
        let _ = InvalidateRect(Some(bar_hwnd()), None, false);
        let _ = UpdateWindow(bar_hwnd());
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = KillTimer(Some(hwnd), TIMER_POLL);
        let _ = KillTimer(Some(hwnd), TIMER_ANIM);
    }
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.open = false; c.art = None; c.rt = None; c.shelf_bmps.0 = u64::MAX; });
}

/// Current card shape (DIP, inside the window).
fn shape(c: &Card, isl_w: f32) -> D2D_RECT_F {
    let s = c.s;
    let (ox, oy) = (c.off.0 as f32 / s, c.off.1 as f32 / s);
    // Centre: from the island's to the card's according to growth
    let isl_cx = island_px().map(|(r, _, _)| ((r.0 + r.2) as f32 / 2.0 - c.win.0 as f32) / s).unwrap_or(ox + CARD_W / 2.0);
    let tw = tab_size(c.tab).0;
    let kw = if tw > isl_w + 1.0 { ((c.w - isl_w) / (tw - isl_w)).clamp(0.0, 1.0) } else { 1.0 };
    let cx = lerp(isl_cx, ox + CARD_W / 2.0, kw);
    let w = c.w.max(0.0);
    if c.bottom {
        let b = oy + WIN_H;
        rect(cx - w / 2.0, b - c.h, cx + w / 2.0, b)
    } else {
        rect(cx - w / 2.0, oy, cx + w / 2.0, oy + c.h)
    }
}

fn fmt_time(secs: f32) -> String { let s = secs.max(0.0).round() as u32; format!("{}:{:02}", s / 60, s % 60) }

/// Truncates `s` with an ellipsis to at most `maxw` (per `width`). Bisects for the cut: it runs every
/// frame and must not lay out a string per letter.
pub(crate) fn ellipsize(s: &str, maxw: f32, width: impl Fn(&str) -> f32) -> String {
    if width(s) <= maxw { return s.to_string(); }
    let cs: Vec<char> = s.chars().collect();
    let cut = |n: usize| format!("{}…", cs[..n].iter().collect::<String>().trim_end());
    // Largest n with cut(n) inside (0 = just "…")
    let (mut lo, mut hi) = (0usize, cs.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if width(&cut(mid)) <= maxw { lo = mid; } else { hi = mid - 1; }
    }
    if lo == 0 { "…".into() } else { cut(lo) }
}

/// Truncates to width with the `Painter` (single line).
fn fit(p: &Painter, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String { ellipsize(s, maxw, |t| p.width(f, t)) }

/// Do text pill buttons (text width + `pad`, `gap` apart) fit in `avail`? If not, icon only.
fn labels_fit(text_ws: &[f32], pad: f32, gap: f32, avail: f32) -> bool {
    let total: f32 = text_ws.iter().map(|w| w + pad).sum::<f32>() + gap * text_ws.len().saturating_sub(1) as f32;
    total <= avail
}

/// Anything to show? Music, timer (or one just finished), shelf or call; Glance and audio outputs always
/// have; empty timer and shelf only while hovered (their shortcuts). Without content the card retracts.
fn has_content(tab: Tab, inside: bool, media: bool, timer: bool, done_recent: bool, shelf: bool, call: bool) -> bool {
    media || timer || done_recent || shelf || call || matches!(tab, Tab::Glance | Tab::Audio) || (matches!(tab, Tab::Timer | Tab::Shelf) && inside)
}

/// Title in at most two lines (the second ellipsized if needed).
fn wrap2(p: &Painter, f: &IDWriteTextFormat, s: &str, maxw: f32) -> Vec<String> {
    let fit = |t: &str| p.width(f, t) <= maxw;
    let ell = |t: &str| -> String { ellipsize(t, maxw, |x| p.width(f, x)) };
    if fit(s) { return vec![s.to_string()]; }
    let words: Vec<&str> = s.split(' ').collect();
    let mut l1 = String::new();
    let mut i = 0;
    while i < words.len() {
        let cand = if l1.is_empty() { words[i].to_string() } else { format!("{l1} {}", words[i]) };
        if !fit(&cand) { break; }
        l1 = cand;
        i += 1;
    }
    if l1.is_empty() { return vec![ell(s)]; }
    let rest = words[i..].join(" ");
    if rest.is_empty() { vec![l1] } else { vec![l1, ell(&rest)] }
}

/// Text with its cap height centred in [top, top + bh].
fn txt(p: &Painter, f: &IDWriteTextFormat, s: &str, x: f32, top: f32, bh: f32, b: &ID2D1Brush) {
    p.draw_at(f, s, x, top + bh / 2.0 + p.text_top(f) - 50.0, b, None);
}

/// Glyph centred by its ink at (cx, cy).
fn glyph_c(p: &Painter, f: &IDWriteTextFormat, g: &str, cx: f32, cy: f32, b: &ID2D1Brush) {
    let [l, t, iw, ih] = p.ink(f, g);
    p.draw_at(f, g, cx - iw / 2.0 - l, p.snap(cy - ih / 2.0 - t), b, None);
}

/// Artwork as a square with `rad` corners (rad = size/2 makes a circle).
fn draw_art(rt: &ID2D1RenderTarget, bmp: &ID2D1Bitmap, x: f32, y: f32, size: f32, rad: f32, a: f32) {
    unsafe {
        let props = D2D1_BRUSH_PROPERTIES { opacity: a, transform: Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 } };
        let Ok(br) = rt.CreateBitmapBrush(bmp, None, Some(&props)) else { return };
        let sz = bmp.GetSize();
        let k = size / sz.width.max(1.0);
        br.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y });
        br.SetInterpolationMode(D2D1_BITMAP_INTERPOLATION_MODE_LINEAR);
        rt.FillRoundedRectangle(&rrect(rect(x, y, x + size, y + size), rad.min(size / 2.0)), &br);
    }
}

/// Circular arrow with "15" inside (skip 15 s back or forward), like iOS players.
fn skip_icon(rt: &ID2D1RenderTarget, fac: &ID2D1Factory, p: &Painter, f: &IDWriteTextFormat, cx: f32, cy: f32, back: bool, b: &ID2D1Brush) {
    let r = 9.5;
    // Forward runs clockwise ending top-left; backward is mirrored
    let mx = |x: f32| if back { 2.0 * cx - x } else { x };
    let at = |deg: f32| { let a = deg.to_radians(); Vector2 { X: mx(cx + r * a.cos()), Y: cy + r * a.sin() } };
    unsafe {
        if let Ok(geo) = fac.CreatePathGeometry() {
            if let Ok(sk) = geo.Open() {
                sk.BeginFigure(at(-62.0), D2D1_FIGURE_BEGIN_HOLLOW);
                sk.AddArc(&D2D1_ARC_SEGMENT { point: at(245.0), size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0,
                    sweepDirection: if back { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_CLOCKWISE }, arcSize: D2D1_ARC_SIZE_LARGE });
                sk.EndFigure(D2D1_FIGURE_END_OPEN);
                let _ = sk.Close();
                rt.DrawGeometry(&geo, b, 1.6, None);
            }
        }
        // Arrowhead at the end, following the tangent
        let a = 245.0_f32.to_radians();
        let tip0 = at(245.0);
        let (tx, ty) = (-a.sin() * if back { -1.0 } else { 1.0 }, a.cos());
        let (nx, ny) = (-ty, tx);
        if let Ok(geo) = fac.CreatePathGeometry() {
            if let Ok(sk) = geo.Open() {
                sk.BeginFigure(Vector2 { X: tip0.X + tx * 3.6, Y: tip0.Y + ty * 3.6 }, D2D1_FIGURE_BEGIN_FILLED);
                sk.AddLines(&[Vector2 { X: tip0.X + nx * 3.0 - tx * 0.6, Y: tip0.Y + ny * 3.0 - ty * 0.6 }, Vector2 { X: tip0.X - nx * 3.0 - tx * 0.6, Y: tip0.Y - ny * 3.0 - ty * 0.6 }]);
                sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                let _ = sk.Close();
                rt.FillGeometry(&geo, b, None);
            }
        }
    }
    let w = p.width(f, "15");
    txt(p, f, "15", cx - w / 2.0, cy - 6.0, 12.5, b);
}

/// Progress ring: faint track and an arc filling clockwise from the top.
#[allow(clippy::too_many_arguments)]
fn ring(rt: &ID2D1RenderTarget, fac: &ID2D1Factory, cap: Option<&ID2D1StrokeStyle>, cx: f32, cy: f32, r: f32, sw: f32, fr: f32, fg: &ID2D1Brush, bg: &ID2D1Brush) {
    unsafe {
        let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
        rt.DrawEllipse(&e, bg, sw, None);
        if fr >= 0.999 { rt.DrawEllipse(&e, fg, sw, None); return; }
        if fr <= 0.002 { return; }
        let Ok(geo) = fac.CreatePathGeometry() else { return };
        let Ok(sk) = geo.Open() else { return };
        let a = fr * std::f32::consts::TAU;
        sk.BeginFigure(Vector2 { X: cx, Y: cy - r }, D2D1_FIGURE_BEGIN_HOLLOW);
        sk.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: cx + r * a.sin(), Y: cy - r * a.cos() }, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0,
            sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if fr > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
        sk.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = sk.Close();
        rt.DrawGeometry(&geo, fg, sw, cap);
    }
}

/// Draws `f` scaled by `sc` around (cx, cy) (buttons that sink when pressed).
fn scaled(rt: &ID2D1RenderTarget, cx: f32, cy: f32, sc: f32, f: impl FnOnce()) {
    unsafe {
        let mut base = Matrix3x2::default();
        rt.GetTransform(&mut base);
        if sc < 0.999 { rt.SetTransform(&(Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: cx * (1.0 - sc), M32: cy * (1.0 - sc) } * base)); }
        f();
        rt.SetTransform(&base);
    }
}

/// Paints a frame and uploads it to the window. Returns true while something moves.
fn render() -> bool {
    let mut finished: Option<HWND> = None;
    let moving = CARD.with(|cc| {
        let mut cc = cc.borrow_mut();
        let Some(c) = cc.as_mut() else { return false };
        let Some(surf) = c.surf.as_ref() else { return false };
        let (sw, shh) = (surf.w, surf.h);
        let dc = surf.dc;
        if c.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT, pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            c.rt = unsafe { c.fac.CreateDCRenderTarget(&props).ok() };
            c.art = None;
            c.shelf_bmps.0 = u64::MAX;
        }
        let Some(rt) = c.rt.clone() else { return false };
        let s = c.s;
        let now = Instant::now();
        let dt = crate::card::paso((now - c.last).as_secs_f32().min(1.0 / 30.0));
        c.last = now;
        let mut moving = false;

        let (isl_px, isl_open) = island_px().map(|(r, t, _)| (r, t)).unwrap_or(((0, 0, 0, 0), 0.0));
        let isl_w = (isl_px.2 - isl_px.0) as f32 / s;
        // Island in window coordinates (DIP)
        let isl = rect((isl_px.0 - c.win.0) as f32 / s, (isl_px.1 - c.win.1) as f32 / s, (isl_px.2 - c.win.0) as f32 / s, (isl_px.3 - c.win.1) as f32 / s);
        let isl_cy = (isl.top + isl.bottom) / 2.0;

        let media = MEDIA.lock().unwrap().clone();
        let timer = live::timer_left();
        // Timer just finished (for "Repeat")
        let done = if timer.is_none() { (*live::LAST_DONE.lock().unwrap()).filter(|d| d.1.elapsed().as_secs() < 60) } else { None };
        // The tab ran out of content: switch to the other if it has some
        // Read the version BEFORE copying the shelf: if it changes in between, icons rebuild next frame
        // (the other way round, stale icons would be marked current)
        let sv = live::SHELF_VER.load(Ordering::Relaxed);
        let shelf: Vec<(String, Option<Arc<Vec<u8>>>)> = live::SHELF.lock().unwrap().clone();
        let call = live::CALL.lock().unwrap().clone();
        let has = |t: Tab| match t { Tab::Media => media.is_some(), Tab::Timer => timer.is_some() || done.is_some(), Tab::Shelf => !shelf.is_empty(), Tab::Call => call.is_some(), Tab::Glance | Tab::Audio => false };
        if c.open && !has(c.tab) && !(c.tab == Tab::Shelf && c.dropping) {
            // Tab went empty: move to the next with content (an empty shelf stays if just emptied)
            let to = [Tab::Media, Tab::Timer, Tab::Shelf].into_iter().find(|t| *t != c.tab && has(*t));
            let keep = c.tab == Tab::Shelf || c.tab == Tab::Glance || c.tab == Tab::Audio || (c.tab == Tab::Timer && media.is_none() && shelf.is_empty());
            if let Some(t) = to.filter(|_| !keep) { c.tab_prev = Some((c.tab, now, if t.idx() > c.tab.idx() { 1.0 } else { -1.0 })); c.tab = t; }
        }
        let tabs: Vec<Tab> = TABS.into_iter().filter(|t| has(*t) || *t == c.tab).collect();
        // Shelf icons on the GPU, only on change
        if c.shelf_bmps.0 != sv {
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            c.shelf_bmps = (sv, shelf.iter().map(|(_, px)| px.as_ref().and_then(|px| unsafe { rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(px.as_ptr() as _), ART_PX * 4, &bp).ok() })).collect());
        }
        // New files enter one after another (40 ms apart)
        let mut k_new = 0;
        for (p, _) in &shelf { if !c.seen.contains_key(p) { c.seen.insert(p.clone(), now + Duration::from_millis(40 * k_new)); k_new += 1; } }
        // Tab change: crossfade with a shift towards its side
        let tk = c.tab_prev.map(|(_, t, _)| ease_out(t.elapsed().as_secs_f32() / 0.22)).unwrap_or(1.0);
        if tk >= 1.0 { c.tab_prev = None; } else { moving = true; }
        let (tab_w, tab_h) = tab_size(c.tab);

        // Shape: on open it widens first and drops 30 ms later; on close, the reverse
        let (tw, th) = if c.open {
            (tab_w, if c.opened.elapsed().as_secs_f32() > 0.03 { tab_h } else { PILL_H })
        } else {
            (if c.closed_at.elapsed().as_secs_f32() > 0.03 { isl_w } else { c.w.max(isl_w) }, PILL_H)
        };
        // With Windows animations off: no springs or travel, just a 120 ms fade
        let fade = if c.reduced {
            if c.open { c.w = tab_w; c.h = tab_h; }
            let e = if c.open { c.opened } else { c.closed_at }.elapsed().as_secs_f32();
            let k = ease_out(e / 0.12);
            if k < 1.0 { moving = true; } else if !c.open { finished = Some(c.hwnd); }
            if c.open { k } else { 1.0 - k }
        } else {
            moving |= spring(&mut c.w, &mut c.vw, tw, dt);
            moving |= spring(&mut c.h, &mut c.vh, th, dt);
            if !c.open && !moving { finished = Some(c.hwnd); }
            1.0
        };

        // Large artwork (256 px) on the GPU, only on change
        if let Some(m) = &media {
            if c.art.as_ref().map(|a| a.0) != Some(m.art_ver) {
                let had = c.art.is_some();
                c.art = ART_BIG.lock().unwrap().as_ref().filter(|a| a.0 == m.art_ver).and_then(|(v, px)| {
                    let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: ART_BIG_PX, height: ART_BIG_PX }, Some(px.as_ptr() as _), ART_BIG_PX * 4, &bp).ok().map(|b| (*v, b)) }
                });
                if had && c.art.is_some() { c.art_at = now; }
            }
            let tt = (m.title.clone(), m.artist.clone());
            if c.shown_title.0.is_empty() { c.shown_title = tt.clone(); }
            if c.shown_title != tt {
                c.prev_title = std::mem::replace(&mut c.shown_title, tt);
                c.title_at = now;
                // New song mid-drag: cancel (the seek would land in another song)
                c.drag = None;
                c.hold = None;
                c.pressed = None;
            }
            if c.play.0 != m.playing { c.play = (m.playing, now); }
        }
        let playing = media.as_ref().is_some_and(|m| m.playing);
        // Paused artwork shrinks a little (like the iPhone); with reduced motion, no transition
        let art_goal = if playing || media.is_none() { 1.0 } else { 0.92 };
        if c.reduced { c.art_k = art_goal; } else { moving |= ease_to(&mut c.art_k, art_goal, 0.12, dt); }
        let reduced = c.reduced;
        // Per-button hover highlight
        for i in 0..64 {
            let t = if c.hover == Some(i as u8) { 1.0 } else { 0.0 };
            let tau = if t > c.glow[i] { 0.05 } else { 0.12 };
            moving |= ease_to(&mut c.glow[i], t, tau, dt);
        }
        // Active progress bar (hovered or dragged): thickens and the knob appears
        moving |= ease_to(&mut c.bar_k, if c.hover == Some(5) || c.drag.is_some() { 1.0 } else { 0.0 }, 0.07, dt);
        if c.hold.is_some_and(|h| h.1.elapsed().as_secs_f32() > 1.6) { c.hold = None; }
        let can_seek = media.as_ref().is_some_and(|m| CAN_SEEK.load(Ordering::Relaxed) && *SEEK_BAD_FOR.lock().unwrap() != m.title) && media_secs(false).is_some();
        let (tint, eq) = GFX.with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().map(|g| (g.tint_now, g.eq)))).unwrap_or(([1.0; 3], [0.0; 5]));

        let sh = shape(c, isl_w);
        let kh = ((c.h - PILL_H) / (tab_h - PILL_H)).clamp(0.0, 1.0);
        let kw = if tab_w > isl_w + 1.0 { ((c.w - isl_w) / (tab_w - isl_w)).clamp(0.0, 1.0) } else { 1.0 };
        // Island content leaves as soon as it grows; the card's enters past 55 %
        let a_isl = if c.reduced { 0.0 } else { (1.0 - kw.max(kh) * 3.2).clamp(0.0, 1.0) };
        let row = |i: f32| ease_out(((kh - 0.55 - 0.06 * i) / 0.4).clamp(0.0, 1.0));
        let (ox, oy) = (c.off.0 as f32 / s, c.off.1 as f32 / s);
        // With the island near zero (nothing to show), the shape fades like the bar's
        let pill_a = (sh.right - sh.left).clamp(0.0, 26.0) / 26.0;

        let p = Painter { rt: &rt, dw: &c.dw, cache: &c.cache, h: 100.0, s };
        let mut hits: Vec<(D2D_RECT_F, u8)> = Vec::new();
        unsafe {
            let full = RECT { left: 0, top: 0, right: sw, bottom: shh };
            if rt.BindDC(dc, &full).is_err() { c.rt = None; return true; }
            rt.SetDpi(96.0 * s, 96.0 * s);
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            // (radius, shadow and light rim from the chosen glass)
            let cr = crate::glass_theme::actual();
            let rad = (PILL_H / 2.0 + (RADIUS * cr.radio() - PILL_H / 2.0) * kh).min((sh.bottom - sh.top) / 2.0);
            popup::push_alpha(&rt, pill_a * fade);
            // Soft shadow (only once it's a card): several faint spreading layers
            if kh > 0.01 && cr.sombra() > 0.0 {
                for i in 1..=7 {
                    let e = i as f32 * 2.2;
                    let r = rect(sh.left - e, sh.top - e + 5.0, sh.right + e, sh.bottom + e + 5.0);
                    rt.FillRoundedRectangle(&rrect(r, rad + e), &p.brush(rgba(0.0, 0.0, 0.0, 0.055 * kh * cr.sombra())));
                }
            }
            rt.FillRoundedRectangle(&rrect(sh, rad), &p.brush(rgba(0.0, 0.0, 0.0, 1.0)));
            // Background tinted with the artwork colour, top to bottom
            let kc = row(0.0);
            // (music tab only; the timer tab gets a very faint orange veil)
            let media_a = (if c.tab == Tab::Media { tk } else { 0.0 }) + c.tab_prev.filter(|x| x.0 == Tab::Media).map(|_| 1.0 - tk).unwrap_or(0.0);
            if kc > 0.01 && media.is_some() && media_a > 0.01 {
                let g = p.vgrad(sh.top, sh.top + (sh.bottom - sh.top) * 0.8, rgba(tint[0] * 0.55, tint[1] * 0.55, tint[2] * 0.55, 0.42 * kc * media_a), rgba(0.0, 0.0, 0.0, 0.0));
                rt.FillRoundedRectangle(&rrect(sh, rad), &g);
            }
            // Thin border lit on top (the island's)
            let px = 1.0 / s;
            let edge = p.vgrad(sh.top, sh.bottom, rgba(1.0, 1.0, 1.0, (0.14 * cr.borde()).min(1.0)), rgba(1.0, 1.0, 1.0, lerp(0.03, 0.05, kh) * cr.borde()));
            let inner = rect(sh.left + px / 2.0, sh.top + px / 2.0, sh.right - px / 2.0, sh.bottom - px / 2.0);
            rt.DrawRoundedRectangle(&rrect(inner, rad - px / 2.0), &edge, px, None);
            rt.PushAxisAlignedClip(&rect(sh.left + 1.0, sh.top, sh.right - 1.0, sh.bottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let wa = |a: f32| p.brush(rgba(1.0, 1.0, 1.0, a));
            let isl_mode = ISL_MODE.load(Ordering::Relaxed);
            let bottom = c.bottom;
            // Card corner and size for each tab
            let place_of = |t: Tab| { let (w, h) = tab_size(t); (ox + (CARD_W - w) / 2.0, if bottom { oy + WIN_H - h } else { oy }, w, h) };
            // Timer colour: green on breaks, red in the last 10 s of a normal one
            let pomo = live::POMO.load(Ordering::Relaxed);
            let paused = live::timer_paused();
            let tcol = |left: u32| if pomo == 2 { (0.30, 0.85, 0.45) } else if pomo == 0 && left <= 10 { (1.0, 0.36, 0.33) } else { (1.0, 0.62, 0.22) };
            let col_b = |c3: (f32, f32, f32), a: f32| p.brush(rgba(c3.0, c3.1, c3.2, a));
            let cap = c.cap.clone();
            let art_from = (isl.left + 4.0, isl_cy - 11.0, 22.0, 11.0);

            // What the island showed (first and last frame identical to the bar's)
            if a_isl > 0.01 {
                let (il, iw) = (isl.left, isl.right - isl.left);
                match isl_mode {
                    1 => if let Some(m) = &media {
                        if isl_open < 0.5 {
                            let fade = (1.0 - isl_open * 2.0) * a_isl;
                            if let Some((left, _)) = timer {
                                // Music with a timer: the countdown instead of the equalizer
                                let cnt = live::mmss(left);
                                txt(&p, &c.f.i_title, &cnt, il + iw - 13.0 - p.width_num(&c.f.i_title, &cnt), isl.top, PILL_H, &col_b((1.0, 0.62, 0.22), fade));
                            } else {
                                let wb = p.brush(rgba(tint[0], tint[1], tint[2], 0.96 * fade));
                                draw_eq(&rt, &eq, il + iw - 13.0 - 22.0, isl_cy, &wb);
                            }
                        }
                        if isl_open > 0.35 {
                            let k = ((isl_open - 0.35) / 0.65).clamp(0.0, 1.0) * a_isl;
                            let title = trunc(&m.title, 34);
                            let artist = trunc(&m.artist, 22);
                            let tx = il + 4.0 + 22.0 + 10.0 - (1.0 - k.min(1.0)) * 10.0;
                            txt(&p, &c.f.i_title, &title, tx, isl.top, PILL_H, &wa(0.96 * k));
                            let tw = p.width(&c.f.i_title, &title);
                            if !artist.is_empty() { txt(&p, &c.f.i_small, &artist, tx + tw + 8.0, isl.top, PILL_H, &wa(0.52 * k)); }
                            let mut bx = il + iw - 4.0 - 78.0;
                            let play = if m.playing { "\u{E769}" } else { "\u{E768}" };
                            for (gl, en) in [("\u{E892}", m.can_prev), (play, true), ("\u{E893}", m.can_next)] {
                                glyph_c(&p, &c.f.i_icon, gl, bx + 13.0, isl_cy, &wa(if en { 0.96 } else { 0.25 } * k));
                                bx += 26.0;
                            }
                        }
                        // Closing from another tab: the island's artwork fades back in
                        if c.tab != Tab::Media {
                            if let Some((_, bmp)) = &c.art { draw_art(&rt, bmp, art_from.0, art_from.1, 22.0, 11.0, a_isl); }
                        }
                    },
                    2 => if let Some((left, total)) = timer {
                        let col = tcol(left);
                        let cnt = live::mmss(left);
                        let cw = p.width_num(&c.f.i_title, &cnt);
                        txt(&p, &c.f.i_title, &cnt, il + iw - 14.0 - cw, isl.top, PILL_H, &col_b(col, a_isl));
                        if c.tab != Tab::Timer {
                            ring(&rt, &c.fac, cap.as_ref(), il + 20.0, isl_cy, 7.5, 2.2, left as f32 / total.max(1) as f32, &col_b(col, a_isl), &col_b(col, 0.25 * a_isl));
                        }
                        if isl_open > 0.3 {
                            let k = ((isl_open - 0.3) / 0.7).clamp(0.0, 1.0) * a_isl;
                            let lbl = match pomo { 1 => i18n::t("Concentración"), 2 => i18n::t("Descanso"), _ => i18n::t("Temporizador") };
                            txt(&p, &c.f.i_small, lbl, il + 38.0, isl.top, PILL_H, &wa(0.6 * k));
                            glyph_c(&p, &c.f.i_icon, "\u{E711}", il + iw - 14.0 - cw - 8.0 - 13.0, isl_cy, &wa(0.96 * k));
                        }
                    },
                    3 => {
                        let cnt = shelf.len().to_string();
                        glyph_c(&p, &c.f.i_icon, "\u{E8B7}", il + 20.0, isl_cy, &wa(0.96 * a_isl));
                        if isl_open < 0.5 { txt(&p, &c.f.i_title, &cnt, il + iw - 14.0 - p.width(&c.f.i_title, &cnt), isl.top, PILL_H, &wa(0.96 * (1.0 - isl_open * 2.0) * a_isl)); }
                    }
                    _ => {}
                }
            }

            // Tabs: the outgoing and the incoming one
            let tabs_on = tabs.len() > 1;
            let mut layers: Vec<(Tab, f32, f32, bool)> = Vec::new();
            // With reduced motion, fade only (no sideways shift)
            let slide = if reduced { 0.0 } else { 12.0 };
            if let Some((pt, _, dir)) = c.tab_prev { layers.push((pt, 1.0 - tk, -slide * tk * dir, false)); }
            layers.push((c.tab, tk, slide * (1.0 - tk) * c.tab_prev.map(|x| x.2).unwrap_or(0.0), c.open && tk > 0.9));
            let lift = |k: f32| if reduced { 0.0 } else { 6.0 * (1.0 - k) };
            for (tab, la, dx, live_t) in layers {
                if la <= 0.01 { continue; }
                popup::push_alpha(&rt, la);
                let tm = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: dx, M32: 0.0 };
                rt.SetTransform(&tm);
                let (cl, ct, cw, chh) = place_of(tab);
                match tab {
                    Tab::Media => {
                        // The artwork travels from the island to the card as one piece
                        let pop = { let e = c.art_at.elapsed().as_secs_f32(); if e < 0.45 && !reduced { moving = true; 0.88 + 0.12 * ease_back(e / 0.45) } else { 1.0 } };
                        let asz = 76.0 * c.art_k * pop;
                        let art_to = (cl + 16.0 + (76.0 - asz) / 2.0, ct + 16.0 + (76.0 - asz) / 2.0, asz, 14.0);
                        let ka = if c.tab == Tab::Media { kh } else { 1.0 };
                        let (ax, ay, asz2, arad) = (lerp(art_from.0, art_to.0, ka), lerp(art_from.1, art_to.1, ka), lerp(art_from.2, art_to.2, ka), lerp(art_from.3, art_to.3, ka));
                        match (&c.art, &media) {
                            (Some((_, bmp)), Some(_)) => {
                                if ka > 0.3 { rt.FillRoundedRectangle(&rrect(rect(ax, ay + 3.0, ax + asz2, ay + asz2 + 3.0), arad), &p.brush(rgba(0.0, 0.0, 0.0, 0.35 * ka))); }
                                draw_art(&rt, bmp, ax, ay, asz2, arad, 1.0);
                            }
                            (None, Some(_)) => {
                                rt.FillRoundedRectangle(&rrect(rect(ax, ay, ax + asz2, ay + asz2), arad), &p.brush(rgba(1.0, 1.0, 1.0, 0.10)));
                                if ka > 0.5 { glyph_c(&p, &c.f.icon_l, "\u{E8D6}", ax + asz2 / 2.0, ay + asz2 / 2.0, &wa(0.6 * row(0.0))); }
                            }
                            _ => {}
                        }
                        if ka > 0.9 && live_t && media.is_some() { hits.push((rect(art_to.0, art_to.1, art_to.0 + 76.0, art_to.1 + 76.0), 4)); }
                        if let Some(m) = &media {
                            let tx = cl + 16.0 + 76.0 + 14.0;
                            // With tabs at the top right the title leaves room (growing with the tab count: with three or four,
                            // 64 DIP was too little and the title overlapped them)
                            let maxw = cl + cw - 16.0 - tx - if tabs_on { 30.0 * tabs.len() as f32 + 4.0 } else { 0.0 };
                            let k1 = row(1.0);
                            if k1 > 0.01 {
                                let ch = ease_out(c.title_at.elapsed().as_secs_f32() / 0.28);
                                if ch < 1.0 { moving = true; }
                                let mut block = |t: &(String, String), a: f32, dy: f32, cache: bool| {
                                    if a <= 0.01 { return; }
                                    let lines = if cache {
                                        if c.lines.0 != t.0 || c.lines.1 != maxw { c.lines = (t.0.clone(), maxw, wrap2(&p, &c.f.title, &t.0, maxw)); }
                                        c.lines.2.clone()
                                    } else { wrap2(&p, &c.f.title, &t.0, maxw) };
                                    let y0 = ct + 20.0 + lift(k1) + dy;
                                    for (i, l) in lines.iter().enumerate() { txt(&p, &c.f.title, l, tx, y0 + i as f32 * 20.0, 18.0, &wa(0.96 * a)); }
                                    let sub = if m.album.is_empty() || m.album == t.1 || t.1.is_empty() { t.1.clone() } else { format!("{} · {}", t.1, m.album) };
                                    let sub = if p.width(&c.f.sub, &sub) > maxw { t.1.clone() } else { sub };
                                    let yl = y0 + lines.len() as f32 * 20.0 + 3.0;
                                    // The artist alone may not fit either: ellipsized to width (it used to overflow the edge)
                                    txt(&p, &c.f.sub, &fit(&p, &c.f.sub, &sub, maxw), tx, yl, 16.0, &wa(0.56 * a));
                                };
                                let dy = if reduced { 0.0 } else { 6.0 };
                                if ch < 1.0 { let old = c.prev_title.clone(); block(&old, k1 * (1.0 - ch), -dy * ch, false); }
                                let cur = c.shown_title.clone();
                                block(&cur, k1 * ch, dy * (1.0 - ch), true);
                            }
                            // Progress: time, bar and remaining (or the equalizer if there's no timeline)
                            let k2 = row(2.0);
                            if k2 > 0.01 {
                                let y = ct + 112.0 + lift(k2);
                                match media_secs(m.playing) {
                                    Some((pos, dur)) => {
                                        // Dragging: the target; after a seek: the target while the player catches up
                                        let pos = match (c.drag, c.hold) {
                                            (Some(fr), _) => fr * dur,
                                            (None, Some((t, at))) => (t + if m.playing { at.elapsed().as_secs_f32() } else { 0.0 }).min(dur),
                                            _ => pos,
                                        };
                                        let el = fmt_time(pos);
                                        let rem = format!("-{}", fmt_time(dur - pos));
                                        let tb = wa((0.55 + 0.35 * c.bar_k) * k2);
                                        txt(&p, &c.f.small, &el, cl + 16.0, y - 8.0, 16.0, &tb);
                                        let rw = p.width_num(&c.f.small, &rem);
                                        txt(&p, &c.f.small, &rem, cl + cw - 16.0 - rw, y - 8.0, 16.0, &tb);
                                        let (l, r) = (cl + 16.0 + 40.0, cl + cw - 16.0 - 44.0);
                                        if live_t { c.bar_span = (l, r, dur); }
                                        let fr = (pos / dur.max(0.1)).clamp(0.0, 1.0);
                                        // Thickens from 4 to 8 DIP on hover (only if seekable)
                                        let bh = 2.0 + if can_seek { 2.0 * c.bar_k } else { 0.0 };
                                        rt.FillRoundedRectangle(&rrect(rect(l, y - bh, r, y + bh), bh), &wa(0.18 * k2));
                                        let fx = (l + (r - l) * fr).max(l + bh * 2.0);
                                        if fr > 0.0 { rt.FillRoundedRectangle(&rrect(rect(l, y - bh, fx, y + bh), bh), &wa(0.9 * k2)); }
                                        if can_seek {
                                            // The drag knob pops in
                                            let kr = 6.5 * if reduced { c.bar_k } else { ease_back(c.bar_k) };
                                            if kr > 0.3 {
                                                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: fx, Y: y + 1.0 }, radiusX: kr + 0.5, radiusY: kr + 0.5 }, &p.brush(rgba(0.0, 0.0, 0.0, 0.35 * k2)));
                                                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: fx, Y: y }, radiusX: kr, radiusY: kr }, &wa(k2));
                                            }
                                            if k2 > 0.9 && live_t { hits.push((rect(l - 8.0, y - 11.0, r + 8.0, y + 11.0), 5)); }
                                        }
                                    }
                                    None => {
                                        let wb = p.brush(rgba(tint[0], tint[1], tint[2], 0.96 * k2));
                                        draw_eq(&rt, &eq, cl + cw / 2.0 - 11.0, y, &wb);
                                    }
                                }
                            }
                            // Controls: previous, play/pause, next (and ±15 s if seekable)
                            let k3 = row(3.0);
                            if k3 > 0.01 {
                                let y = ct + 143.0 + lift(k3);
                                let ccx = cl + cw / 2.0;
                                let pp = { let e = c.play.1.elapsed().as_secs_f32(); if e < 0.32 && !reduced { moving = true; 0.7 + 0.3 * ease_back(e / 0.32) } else { 1.0 } };
                                for (id, dx, gl, en, big) in [(1u8, -60.0, "\u{E892}", m.can_prev, false), (2, 0.0, if m.playing { "\u{E769}" } else { "\u{E768}" }, true, true), (3, 60.0, "\u{E893}", m.can_next, false)] {
                                    let bx = ccx + dx;
                                    let r = if big { 21.0 } else { 17.0 };
                                    let gk = c.glow[id as usize];
                                    if en && gk > 0.01 { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: bx, Y: y }, radiusX: r, radiusY: r }, &wa(0.10 * gk * k3)); }
                                    let mut sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.88 } else { 1.0 };
                                    if id == 2 { sc *= pp; }
                                    scaled(&rt, bx, y, sc, || glyph_c(&p, if big { &c.f.icon_l } else { &c.f.icon }, gl, bx, y, &wa(if en { 0.96 } else { 0.25 } * k3)));
                                    if en && k3 > 0.9 && live_t { hits.push((rect(bx - r, y - r, bx + r, y + r), id)); }
                                }
                                if can_seek {
                                    for (id, dx, back) in [(6u8, -118.0, true), (7, 118.0, false)] {
                                        let bx = ccx + dx;
                                        let gk = c.glow[id as usize];
                                        if gk > 0.01 { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: bx, Y: y }, radiusX: 16.0, radiusY: 16.0 }, &wa(0.10 * gk * k3)); }
                                        let sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.88 } else { 1.0 };
                                        scaled(&rt, bx, y, sc, || skip_icon(&rt, &c.fac, &p, &c.f.tiny, bx, y, back, &wa(0.9 * k3)));
                                        if k3 > 0.9 && live_t { hits.push((rect(bx - 16.0, y - 16.0, bx + 16.0, y + 16.0), id)); }
                                    }
                                }
                            }
                        } else {
                            // Music closed: say so briefly, then the card retracts
                            let t = i18n::t("Nada sonando");
                            let tw = p.width(&c.f.title, t);
                            txt(&p, &c.f.title, t, cl + cw / 2.0 - tw / 2.0, ct + chh / 2.0 - 9.0, 18.0, &wa(0.6 * row(1.0)));
                        }
                    }
                    Tab::Call => {
                        let k1 = row(1.0);
                        let green = (0.30, 0.85, 0.45);
                        let (ccx, ccy) = (cl + 22.0 + 32.0, ct + chh / 2.0 - 8.0);
                        // Green circle with a phone and a wave every 1.6 s (call in progress); with reduced motion no wave,
                        // still circle, and the counter repaints every half second
                        if !reduced {
                            let ph = (ui_secs() % 1.6) / 1.6;
                            moving = true;
                            let wave = 32.0 + 16.0 * ease_out(ph);
                            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: wave, radiusY: wave }, &col_b(green, 0.25 * (1.0 - ph) * k1));
                        }
                        rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: 30.0, radiusY: 30.0 }, &col_b(green, k1));
                        glyph_c(&p, &c.f.icon_l, "\u{E717}", ccx, ccy, &p.brush(rgba(0.0, 0.0, 0.0, 0.85 * k1)));
                        let x0 = cl + 22.0 + 64.0 + 22.0;
                        if let Some((name, _, since)) = &call {
                            // Name, as wide as the tab selector allows
                            let nmax = cl + cw - 16.0 - x0 - if tabs_on { 30.0 * tabs.len() as f32 + 4.0 } else { 0.0 };
                            txt(&p, &c.f.title, &fit(&p, &c.f.title, name, nmax), x0, ct + 20.0 + lift(k1), 18.0, &wa(0.96 * k1));
                            let k2 = row(2.0);
                            txt(&p, &c.f.big, &live::mmss(since.elapsed().as_secs() as u32), x0, ct + 44.0 + lift(k2), 26.0, &col_b(green, k2));
                        }
                        let k3 = row(3.0);
                        if k3 > 0.01 {
                            let muted = live::mic_muted().unwrap_or(false);
                            let by = ct + chh - 22.0 - 16.0 + lift(k3);
                            let mut bx = x0;
                            let btns = [(45u8, if muted { "\u{F781}" } else { "\u{E720}" }, if muted { i18n::t("Activar micro") } else { i18n::t("Silenciar") }, muted), (46, "\u{E8A7}", i18n::t("Volver a la llamada"), false)];
                            // If text buttons don't fit to the edge ("Volver a la llamada" was already tight), icon only
                            let with_lbl = labels_fit(&btns.map(|b| p.width(&c.f.small, b.2)), 36.0, 6.0, cl + cw - 16.0 - x0);
                            for (id, gl, lbl, on) in btns {
                                let lbl = if with_lbl { lbl } else { "" };
                                let w = if with_lbl { p.width(&c.f.small, lbl) + 36.0 } else { 30.0 };
                                let r = rect(bx, by, bx + w, by + 30.0);
                                let gk = c.glow[id as usize];
                                let sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.92 } else { 1.0 };
                                scaled(&rt, bx + w / 2.0, by + 15.0, sc, || {
                                    let bg = if on { col_b((1.0, 0.36, 0.33), (0.9 + 0.1 * gk) * k3) } else { wa((0.10 + 0.08 * gk) * k3) };
                                    rt.FillRoundedRectangle(&rrect(r, 15.0), &bg);
                                    glyph_c(&p, &c.f.icon_s, gl, bx + 15.0, by + 15.0, &wa(0.95 * k3));
                                    if !lbl.is_empty() { txt(&p, &c.f.small, lbl, bx + 26.0, by, 30.0, &wa(0.95 * k3)); }
                                });
                                if k3 > 0.9 && live_t { hits.push((r, id)); }
                                bx += w + 6.0;
                            }
                        }
                    }
                    Tab::Audio => {
                        let k1 = row(1.0);
                        txt(&p, &c.f.title, i18n::t("Salida de audio"), cl + 18.0, ct + 16.0 + lift(k1), 18.0, &wa(0.96 * k1));
                        let list = AUDIO_LIST.lock().unwrap().clone();
                        let acc = crate::profiles::accent(1.0);
                        for (i, o) in list.iter().take(5).enumerate() {
                            let ki = row(1.5 + i as f32 * 0.5);
                            let y = ct + 50.0 + i as f32 * 40.0 + lift(ki);
                            let id = 50 + i as u8;
                            let r = rect(cl + 10.0, y, cl + cw - 10.0, y + 36.0);
                            let gk = c.glow[id as usize];
                            if gk > 0.01 { rt.FillRoundedRectangle(&rrect(r, 10.0), &wa(0.07 * gk * ki)); }
                            // Icon in a circle: accent colour if it's the active output
                            let (icx, icy) = (r.left + 22.0, y + 18.0);
                            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: icx, Y: icy }, radiusX: 13.0, radiusY: 13.0 }, &if o.default { p.brush(rgba(acc.r, acc.g, acc.b, ki)) } else { wa(0.12 * ki) });
                            glyph_c(&p, &c.f.icon_s, audioout::glyph(&o.name), icx, icy, &wa(0.95 * ki));
                            let mut nm = trunc(&o.name, 40);
                            while p.width(&c.f.sub, &nm) > cw - 110.0 && nm.chars().count() > 6 { let n = nm.chars().count(); nm = trunc(&o.name, n - 3); }
                            txt(&p, &c.f.sub, &nm, r.left + 44.0, y, 36.0, &wa((if o.default { 0.96 } else { 0.75 }) * ki));
                            if o.default { glyph_c(&p, &c.f.icon_s, "\u{E73E}", r.right - 16.0, icy, &p.brush(rgba(acc.r, acc.g, acc.b, ki))); }
                            if ki > 0.9 && live_t && !o.default { hits.push((r, id)); }
                        }
                        // Volume: mute and bar (click on the bar = that volume; the wheel changes it too)
                        let kv = row(3.0);
                        let (vol, muted) = audioout::volume();
                        let vy = ct + chh - 30.0 + lift(kv);
                        let gk = c.glow[47];
                        if gk > 0.01 { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cl + 32.0, Y: vy }, radiusX: 15.0, radiusY: 15.0 }, &wa(0.10 * gk * kv)); }
                        let vg = if muted || vol <= 0.001 { "\u{E74F}" } else if vol < 0.34 { "\u{E993}" } else if vol < 0.67 { "\u{E994}" } else { "\u{E995}" };
                        glyph_c(&p, &c.f.icon_s, vg, cl + 32.0, vy, &wa(0.9 * kv));
                        if kv > 0.9 && live_t { hits.push((rect(cl + 16.0, vy - 15.0, cl + 48.0, vy + 15.0), 47)); }
                        let (l, r) = (cl + 58.0, cl + cw - 64.0);
                        *VOL_SPAN.lock().unwrap() = (l, r);
                        let bh = 3.0 + 1.5 * c.glow[48];
                        rt.FillRoundedRectangle(&rrect(rect(l, vy - bh, r, vy + bh), bh), &wa(0.18 * kv));
                        let fr = if muted { 0.0 } else { vol };
                        let fx = (l + (r - l) * fr).max(l + bh * 2.0);
                        rt.FillRoundedRectangle(&rrect(rect(l, vy - bh, fx, vy + bh), bh), &p.brush(rgba(acc.r, acc.g, acc.b, kv)));
                        let pct = format!("{}%", (fr * 100.0).round() as i32);
                        txt(&p, &c.f.small, &pct, r + 12.0, vy - 9.0, 18.0, &wa(0.7 * kv));
                        if kv > 0.9 && live_t { hits.push((rect(l - 6.0, vy - 12.0, r + 6.0, vy + 12.0), 48)); }
                    }                    Tab::Glance => {
                        let k1 = row(1.0);
                        let t = GetLocalTime();
                        // Big time with seconds beside it, in grey
                        let hm = format!("{}:{:02}", t.wHour, t.wMinute);
                        txt(&p, &c.f.clock, &hm, cl + 20.0, ct + 18.0 + lift(k1), 40.0, &wa(0.96 * k1));
                        let hw = p.width_num(&c.f.clock, &hm);
                        txt(&p, &c.f.sub, &format!(":{:02}", t.wSecond), cl + 22.0 + hw, ct + 30.0 + lift(k1), 24.0, &wa(0.45 * k1));
                        let (wd, mo) = (i18n::weekday(t.wDayOfWeek as usize), i18n::month(t.wMonth as usize + 11));
                        let date = format!("{wd}, {}", i18n::fecha(i18n::Patron::DiaMes, "", t.wDay as u32, mo, 0));
                        let date: String = date.chars().enumerate().map(|(i, ch)| if i == 0 { ch.to_uppercase().next().unwrap_or(ch) } else { ch }).collect();
                        let k2 = row(2.0);
                        // On the right: weather, battery and weekly Claude usage; with the tab selector at the top right the
                        // weather moves aside
                        let rx0 = cl + cw - 20.0 - if tabs_on { 30.0 * tabs.len() as f32 + 4.0 } else { 0.0 };
                        if let Some(w) = *WEATHER.lock().unwrap() {
                            let temp = format!("{}°", w.temp.round() as i32);
                            let tw = p.width(&c.f.big, &temp);
                            txt(&p, &c.f.big, &temp, rx0 - tw, ct + 20.0 + lift(k1), 26.0, &wa(0.96 * k1));
                            weather::draw_icon(&rt, &p, &c.f.icon_l, rx0 - tw - 34.0, ct + 20.0 + lift(k1), 30.0, 26.0, w.code, w.is_day, &wa(0.9 * k1));
                        }
                        let mut gx = rx0;
                        let usage = if sys::demo() { Some(36.0) } else { GFX.with(|g| g.try_borrow().ok().and_then(|g| g.as_ref().and_then(|g| g.usage.map(|u| u.0)))) };
                        // Weekly Claude usage (Claude orange) and battery (green)
                        for (val, col) in [(usage.map(|u| u / 100.0), (0.85, 0.47, 0.34)), (battery().map(|b| b.0 as f32 / 100.0), (0.30, 0.85, 0.45))] {
                            let Some(v) = val else { continue };
                            let pct = format!("{}%", (v * 100.0).round() as i32);
                            let pw = p.width(&c.f.small, &pct);
                            txt(&p, &c.f.small, &pct, gx - pw, ct + 58.0 + lift(k2), 16.0, &wa(0.8 * k2));
                            let rcx = gx - pw - 12.0;
                            ring(&rt, &c.fac, cap.as_ref(), rcx, ct + 66.0 + lift(k2), 6.5, 2.2, v.clamp(0.0, 1.0), &col_b(col, k2), &col_b(col, 0.22 * k2));
                            gx = rcx - 16.0;
                        }
                        // The date sits at ring height: cut before reaching them (a long date with both rings and the tab
                        // selector slid underneath)
                        let date_r = if gx < rx0 { gx } else { cl + cw - 20.0 };
                        txt(&p, &c.f.sub, &fit(&p, &c.f.sub, &date, date_r - (cl + 20.0)), cl + 20.0, ct + 62.0 + lift(k2), 16.0, &wa(0.6 * k2));
                        // Latest island notices (at most three), between the date and the shortcuts
                        let hist: Vec<_> = live::HISTORIAL.lock().unwrap().iter().rev().take(HISTORY_N).cloned().collect();
                        for (i, (hora, gl, texto)) in hist.iter().enumerate() {
                            let kh = row(3.0 + i as f32 * 0.5);
                            let y = ct + 96.0 + i as f32 * HISTORY_ROW + lift(kh);
                            txt(&p, &c.f.small, hora, cl + 20.0, y, 18.0, &wa(0.45 * kh));
                            glyph_c(&p, &c.f.icon_s, gl, cl + 66.0, y + 9.0, &wa(0.7 * kh));
                            txt(&p, &c.f.small, &fit(&p, &c.f.small, texto, cw - 106.0), cl + 82.0, y, 18.0, &wa(0.85 * kh));
                        }
                        // Shortcuts: caffeine, pomodoro, colour picker and capture
                        let k3 = row(3.0);
                        if k3 > 0.01 {
                            let by = ct + chh - 46.0 + lift(k3);
                            let mut bx = cl + 20.0;
                            let caf = live::caffeine_on();
                            let btns = [(40u8, "\u{EC32}", i18n::t("Cafeína"), caf), (41, "\u{E916}", i18n::t("Pomodoro"), false), (42, "\u{E790}", i18n::t("Color"), false), (43, "\u{E722}", i18n::t("Captura"), false)];
                            // All four with text are tight (in English "Caffeine… Capture" overflowed): icons only if they don't fit
                            let with_lbl = labels_fit(&btns.map(|b| p.width(&c.f.small, b.2)), 34.0, 6.0, cw - 40.0);
                            for (id, gl, lbl, on) in btns {
                                let lbl = if with_lbl { lbl } else { "" };
                                let w = if with_lbl { p.width(&c.f.small, lbl) + 34.0 } else { 30.0 };
                                let r = rect(bx, by, bx + w, by + 30.0);
                                let gk = c.glow[id as usize];
                                let sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.92 } else { 1.0 };
                                scaled(&rt, bx + w / 2.0, by + 15.0, sc, || {
                                    let bg = if on { col_b((1.0, 0.62, 0.22), (0.85 + 0.15 * gk) * k3) } else { wa((0.10 + 0.08 * gk) * k3) };
                                    rt.FillRoundedRectangle(&rrect(r, 15.0), &bg);
                                    let ink = if on { p.brush(rgba(0.0, 0.0, 0.0, 0.9 * k3)) } else { wa(0.92 * k3) };
                                    glyph_c(&p, &c.f.icon_s, gl, bx + 15.0, by + 15.0, &ink);
                                    if !lbl.is_empty() { txt(&p, &c.f.small, lbl, bx + 26.0, by, 30.0, &ink); }
                                });
                                if k3 > 0.9 && live_t { hits.push((r, id)); }
                                bx += w + 6.0;
                            }
                        }
                    }                    Tab::Shelf => {
                        let n = shelf.len();
                        let k1 = row(1.0);
                        // Header: "Bandeja", count and, on the right, Share and Empty
                        txt(&p, &c.f.title, i18n::t("Bandeja"), cl + 18.0, ct + 16.0 + lift(k1), 18.0, &wa(0.96 * k1));
                        if n > 0 {
                            let tw = p.width(&c.f.title, i18n::t("Bandeja"));
                            let ns = n.to_string();
                            txt(&p, &c.f.sub, &ns, cl + 18.0 + tw + 8.0, ct + 17.0 + lift(k1), 18.0, &wa(0.45 * k1));
                            let mut bx = cl + cw - 16.0 - if tabs_on { 30.0 * tabs.len() as f32 + 6.0 } else { 0.0 };
                            let btns = [(29u8, "\u{E74D}", i18n::t("Vaciar")), (28, "\u{E72D}", i18n::t("Compartir"))];
                            // With three or four tabs, "Vaciar" and "Compartir" overlapped "Bandeja 8": icons only then
                            let title_r = cl + 18.0 + tw + 8.0 + p.width(&c.f.sub, &ns) + 10.0;
                            let with_lbl = labels_fit(&btns.map(|b| p.width(&c.f.small, b.2)), 36.0, 6.0, bx - title_r);
                            for (id, gl, lbl) in btns {
                                let lbl = if with_lbl { lbl } else { "" };
                                let w = if with_lbl { p.width(&c.f.small, lbl) + 36.0 } else { 30.0 };
                                let r = rect(bx - w, ct + 12.0, bx, ct + 38.0);
                                let gk = c.glow[id as usize];
                                let sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.92 } else { 1.0 };
                                scaled(&rt, (r.left + r.right) / 2.0, ct + 25.0, sc, || {
                                    rt.FillRoundedRectangle(&rrect(r, 13.0), &wa((0.10 + 0.08 * gk) * k1));
                                    glyph_c(&p, &c.f.icon_s, gl, r.left + 15.0, ct + 25.0, &wa(0.9 * k1));
                                    if !lbl.is_empty() { txt(&p, &c.f.small, lbl, r.left + 26.0, ct + 12.0, 26.0, &wa(0.9 * k1)); }
                                });
                                if k1 > 0.9 && live_t { hits.push((r, id)); }
                                bx -= w + 6.0;
                            }
                        }
                        let k2 = row(2.0);
                        // Drop zone: empty, or over the files while something is dragged
                        if n == 0 || c.dropping {
                            let z = rect(cl + 16.0, ct + 50.0, cl + cw - 16.0, ct + chh - 14.0);
                            // Border and icon pulse while dragging (still with reduced motion)
                            let beat = if !c.dropping { 0.0 } else if reduced { 0.5 } else { moving = true; 0.5 + 0.5 * (c.opened.elapsed().as_secs_f32() * 3.0).sin() };
                            if n > 0 { rt.FillRoundedRectangle(&rrect(z, 14.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.72 * k2))); }
                            let acc = crate::profiles::accent(1.0);
                            let edge = if c.dropping { p.brush(rgba(acc.r, acc.g, acc.b, (0.55 + 0.35 * beat) * k2)) } else { wa(0.28 * k2) };
                            if c.dropping { rt.FillRoundedRectangle(&rrect(z, 14.0), &p.brush(rgba(acc.r, acc.g, acc.b, (0.06 + 0.06 * beat) * k2))); }
                            rt.DrawRoundedRectangle(&rrect(z, 14.0), &edge, 1.5, c.dash.as_ref());
                            let zc = (z.top + z.bottom) / 2.0;
                            let up = if c.dropping { 3.0 * beat } else { 0.0 };
                            glyph_c(&p, &c.f.icon_l, "\u{E896}", (z.left + z.right) / 2.0, zc - 12.0 - up, &wa((if c.dropping { 0.95 } else { 0.55 }) * k2));
                            let t = if c.dropping { i18n::t("Suelta para guardar aquí") } else { i18n::t("Arrastra archivos aquí") };
                            let tw = p.width(&c.f.sub, t);
                            txt(&p, &c.f.sub, t, (z.left + z.right) / 2.0 - tw / 2.0, zc + 6.0, 16.0, &wa((if c.dropping { 0.9 } else { 0.5 }) * k2));
                        } else {
                            for (i, (path, _)) in shelf.iter().enumerate() {
                                let (col, rw) = ((i % 4) as f32, (i / 4) as f32);
                                let x = cl + 16.0 + col * 87.0;
                                let y = ct + 50.0 + rw * 84.0 + lift(k2);
                                let id = 32 + i as u8;
                                let gk = c.glow[id as usize];
                                let cell = rect(x + 2.0, y, x + 85.0, y + 80.0);
                                if gk > 0.01 { rt.FillRoundedRectangle(&rrect(cell, 12.0), &wa(0.08 * gk * k2)); }
                                // New ones grow in with a small bounce
                                let born = c.seen.get(path).copied().unwrap_or(now);
                                let e = now.saturating_duration_since(born).as_secs_f32();
                                let kb = if born > now { 0.0 } else if e < 0.4 && !reduced { moving = true; ease_back(e / 0.4) } else { 1.0 };
                                if born > now { moving = true; }
                                let sc = (0.55 + 0.45 * kb) * if c.pressed == Some(id) && c.hover == Some(id) { 0.92 } else { 1.0 };
                                let (icx, icy) = (x + 43.5, y + 30.0);
                                popup::push_alpha(&rt, kb.clamp(0.0, 1.0));
                                scaled(&rt, icx, icy, sc, || {
                                    match c.shelf_bmps.1.get(i).and_then(|b| b.as_ref()) {
                                        Some(b) => draw_art(&rt, b, icx - 24.0, icy - 24.0, 48.0, 6.0, k2),
                                        None => glyph_c(&p, &c.f.icon_l, "\u{E8A5}", icx, icy, &wa(0.8 * k2)),
                                    }
                                });
                                // Name on one line, truncated to the cell width
                                let name = path.rsplit('\\').next().unwrap_or(path);
                                let nm = fit(&p, &c.f.small, name, 78.0);
                                let nw = p.width(&c.f.small, &nm);
                                txt(&p, &c.f.small, &nm, icx - nw / 2.0, y + 60.0, 14.0, &wa(0.78 * k2));
                                rt.PopLayer();
                                if k2 > 0.9 && live_t && kb >= 1.0 { hits.push((cell, id)); }
                            }
                        }
                    }                    Tab::Timer => {
                        let is_done = timer.is_none() && done.is_some();
                        let none = timer.is_none() && !is_done;
                        let (left, total) = timer.unwrap_or((0, done.map(|d| d.0).unwrap_or(1)));
                        let col = if is_done { (1.0, 0.36, 0.33) } else { tcol(left) };
                        // Finished: the ring shakes like an alarm (every 1.6 s)
                        let shake = match done {
                            Some((_, at)) if is_done && !reduced => { moving = true; let ph = at.elapsed().as_secs_f32() % 1.6; if ph < 0.55 { (ph * 42.0).sin() * 5.0 * (1.0 - ph / 0.55) } else { 0.0 } }
                            _ => 0.0,
                        };
                        let k1 = row(1.0);
                        // The ring travels from the island's and grows to 72 DIP
                        let kr = if c.tab == Tab::Timer { kh } else { 1.0 };
                        let from = (isl.left + 20.0, isl_cy, 7.5, 2.2);
                        let rcy = ct + chh / 2.0 - 2.0;
                        let to = (cl + 22.0 + 36.0 + shake, rcy, 34.0, 5.0);
                        let (rx, ry, rr, sw) = (lerp(from.0, to.0, kr), lerp(from.1, to.1, kr), lerp(from.2, to.2, kr), lerp(from.3, to.3, kr));
                        let fr = if is_done { 1.0 } else if none { 0.0 } else { left as f32 / total.max(1) as f32 };
                        let ring_a = if none { k1 } else { 1.0 };
                        ring(&rt, &c.fac, cap.as_ref(), rx, ry, rr, sw, fr, &col_b(col, if paused { 0.55 } else { 1.0 } * ring_a), &col_b(col, 0.22 * ring_a));
                        // Big countdown inside the ring; digits roll on change
                        if kr > 0.6 && !none {
                            let ka = ((kr - 0.6) / 0.4).clamp(0.0, 1.0);
                            let txt_s = live::mmss(left);
                            let f = if left >= 3600 { &c.f.title } else { &c.f.big };
                            let tw = p.width_num(f, &txt_s);
                            let base = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: dx, M32: ry - 50.0 };
                            rt.SetTransform(&base);
                            // With reduced motion digits change without rolling
                            if reduced && c.roll.cur != txt_s { c.roll = Roll { prev: txt_s.clone(), cur: txt_s.clone(), at: None }; }
                            if c.roll.draw(&p, &rt, &base, f, &txt_s, rx - tw / 2.0, 50.0 - 12.0, 50.0 + 12.0, &wa(if paused { 0.5 } else { 0.96 } * ka), None) { moving = true; }
                            rt.SetTransform(&tm);
                        }
                        // On the right: what it is, how much and the buttons
                        let x0 = cl + 22.0 + 72.0 + 22.0;
                        let lbl = if is_done { i18n::t("Se acabó el tiempo") } else if none { i18n::t("Temporizador") } else if paused { i18n::t("En pausa") } else {
                            match pomo { 1 => i18n::t("Concentración"), 2 => i18n::t("Descanso"), _ => i18n::t("Temporizador") }
                        };
                        // As wide as the tab selector allows (with three or more, "Se acabó el tiempo" overlapped it)
                        let lmax = cl + cw - 16.0 - x0 - if tabs_on { 30.0 * tabs.len() as f32 + 4.0 } else { 0.0 };
                        txt(&p, &c.f.title, &fit(&p, &c.f.title, lbl, lmax), x0, ct + 22.0 + lift(k1), 18.0, &wa(0.96 * k1));
                        let k2 = row(2.0);
                        let sy = ct + 46.0 + lift(k2);
                        if pomo != 0 && !none && !is_done {
                            // Four dots, one per block of the set, and today's blocks
                            let d = live::POMO_DONE.load(Ordering::Relaxed) % 4;
                            for j in 0..4u8 {
                                let on = j < d || (j == d && pomo == 1);
                                let e = D2D1_ELLIPSE { point: Vector2 { X: x0 + 3.0 + j as f32 * 10.0, Y: sy + 8.0 }, radiusX: 3.0, radiusY: 3.0 };
                                rt.FillEllipse(&e, &col_b(col, if on { 1.0 } else { 0.25 } * k2));
                            }
                            let n = live::pomo_today();
                            let t = if n == 1 { i18n::t("1 bloque hoy").to_string() } else { i18n::tf("{} bloques hoy", &[&n]) };
                            txt(&p, &c.f.sub, &t, x0 + 46.0, sy, 16.0, &wa(0.5 * k2));
                        } else if none {
                            txt(&p, &c.f.sub, i18n::t("Elige cuánto tiempo"), x0, sy, 16.0, &wa(0.5 * k2));
                        } else {
                            txt(&p, &c.f.sub, &i18n::tf("de {}", &[&live::mmss(total)]), x0, sy, 16.0, &wa(0.5 * k2));
                        }
                        // Buttons
                        let k3 = row(3.0);
                        if k3 > 0.01 {
                            let by = ct + chh - 22.0 - 15.0 + lift(k3);
                            let mut bx = x0;
                            let mut btn = |hits: &mut Vec<(D2D_RECT_F, u8)>, w: f32, label: Option<&str>, glyph: Option<&str>, id: u8, accent: Option<(f32, f32, f32)>| {
                                let r = rect(bx, by, bx + w, by + 30.0);
                                let gk = c.glow[id as usize];
                                let sc = if c.pressed == Some(id) && c.hover == Some(id) { 0.92 } else { 1.0 };
                                let (cx2, cy2) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                                scaled(&rt, cx2, cy2, sc, || {
                                    let bg = match accent { Some(a3) => col_b(a3, (0.85 + 0.15 * gk) * k3), None => wa((0.10 + 0.08 * gk) * k3) };
                                    rt.FillRoundedRectangle(&rrect(r, 15.0), &bg);
                                    let ink = if accent.is_some() { p.brush(rgba(0.0, 0.0, 0.0, 0.9 * k3)) } else { wa(0.96 * k3) };
                                    match (label, glyph) {
                                        (Some(l), _) => { let lw = p.width(&c.f.lbl, l); txt(&p, &c.f.lbl, l, cx2 - lw / 2.0, r.top, 30.0, &ink); }
                                        (None, Some(g)) => glyph_c(&p, &c.f.icon, g, cx2, cy2, &ink),
                                        _ => {}
                                    }
                                });
                                if k3 > 0.9 && live_t { hits.push((r, id)); }
                                bx += w + 6.0;
                            };
                            if none {
                                for (i, m) in [1u32, 5, 10, 25].into_iter().enumerate() { btn(&mut hits, if m >= 10 { 52.0 } else { 46.0 }, Some(&format!("{m} min")), None, 16 + i as u8, None); }
                            } else if is_done {
                                btn(&mut hits, 92.0, Some(i18n::t("Repetir")), None, 23, Some((1.0, 0.62, 0.22)));
                                btn(&mut hits, 32.0, None, Some("\u{E711}"), 22, None);
                            } else {
                                btn(&mut hits, 58.0, Some(i18n::t("+1 min")), None, 20, None);
                                btn(&mut hits, 32.0, None, Some(if paused { "\u{E768}" } else { "\u{E769}" }), 21, None);
                                btn(&mut hits, 32.0, None, Some("\u{E711}"), 22, None);
                                if pomo != 0 { btn(&mut hits, 62.0, Some(i18n::t("Saltar")), None, 23, None); }
                            }
                        }
                        // No timer: a pomodoro can be started too
                        if none && k2 > 0.01 {
                            let t = i18n::t("Pomodoro");
                            let w = p.width(&c.f.small, t) + 20.0;
                            let r = rect(cl + cw - 16.0 - w, sy - 2.0, cl + cw - 16.0, sy + 20.0);
                            rt.FillRoundedRectangle(&rrect(r, 11.0), &col_b((1.0, 0.62, 0.22), (0.18 + 0.12 * c.glow[15]) * k2));
                            txt(&p, &c.f.small, t, r.left + 10.0, r.top, 22.0, &col_b((1.0, 0.62, 0.22), k2));
                            if k2 > 0.9 && live_t { hits.push((r, 15)); }
                        }
                    }
                }
                rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
                rt.PopLayer();
            }

            // Tab selector (only if more than one has content): top right
            if tabs_on {
                let ka = row(1.0);
                if ka > 0.01 {
                    let (r0, t0) = (sh.right - 16.0, sh.top + 12.0);
                    let n = tabs.len();
                    // Right to left: the last tab flush with the edge
                    let x_of = |i: usize| r0 - 13.0 - (n - 1 - i) as f32 * 30.0;
                    let ai = tabs.iter().position(|t| *t == c.tab).unwrap_or(0);
                    let target = x_of(ai) - r0;
                    if c.tab_x.is_nan() || reduced { c.tab_x = target; }
                    let d = target - c.tab_x;
                    if d.abs() > 0.2 { c.tab_x += d * (1.0 - (-dt / 0.06).exp()); moving = true; } else { c.tab_x = target; }
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: r0 + c.tab_x, Y: t0 + 13.0 }, radiusX: 13.0, radiusY: 13.0 }, &wa(0.16 * ka));
                    for (i, t) in tabs.iter().enumerate() {
                        let (id, gl) = match t { Tab::Media => (10u8, "\u{E8D6}"), Tab::Timer => (11, "\u{E916}"), Tab::Shelf => (12, "\u{E8B7}"), Tab::Glance => (13, "\u{E823}"), Tab::Call => (14, "\u{E717}"), Tab::Audio => (9, "\u{E767}") };
                        let x = x_of(i);
                        let gk = c.glow[id as usize];
                        if gk > 0.01 && c.tab != *t { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: t0 + 13.0 }, radiusX: 13.0, radiusY: 13.0 }, &wa(0.08 * gk * ka)); }
                        glyph_c(&p, &c.f.icon_s, gl, x, t0 + 13.0, &wa(if c.tab == *t { 0.96 } else { 0.5 } * ka));
                        if ka > 0.9 && c.open { hits.push((rect(x - 13.0, t0, x + 13.0, t0 + 26.0), id)); }
                    }
                }
            }            // Notice inside the card: the island isn't visible while open, so it drops in here
            {
                let hud = live::current().filter(|h| !hud_skip(*h, c.tab));
                if hud.is_some() { c.hud_last = hud; }
                // (while the notice sits still there's no need for 60 fps: WM_TIMER rechecks every 100 ms whether it
                // expired; previously the 8 s of "Se acabó el tiempo" repainted nonstop)
                if ease_to(&mut c.hud_k, if hud.is_some() && c.open { 1.0 } else { 0.0 }, 0.08, dt) { moving = true; }
                if let Some(h) = c.hud_last.filter(|_| c.hud_k > 0.01) {
                    let k = c.hud_k;
                    let (gl, lbl, bar) = hud_parts(h);
                    if ease_to(&mut c.hud_val, hud_value(h), 0.07, dt) { moving = true; }
                    // Drops from the top; with reduced motion it just appears
                    let drop = if reduced { 0.0 } else { -40.0 * (1.0 - ease_out(k)) };
                    let r = rect(sh.left + 10.0, sh.top + 10.0 + drop, sh.right - 10.0, sh.top + 44.0 + drop);
                    rt.FillRoundedRectangle(&rrect(rect(r.left, r.top + 3.0, r.right, r.bottom + 3.0), 17.0), &p.brush(rgba(0.0, 0.0, 0.0, 0.4 * k)));
                    rt.FillRoundedRectangle(&rrect(r, 17.0), &p.brush(rgba(0.13, 0.13, 0.14, 0.98 * k)));
                    rt.DrawRoundedRectangle(&rrect(r, 17.0), &wa(0.08 * k), 1.0 / s, None);
                    let cy2 = (r.top + r.bottom) / 2.0;
                    if !gl.is_empty() { glyph_c(&p, &c.f.icon_s, gl, r.left + 20.0, cy2, &wa(0.96 * k)); }
                    // Text cut before the bar (a long device or network name overlapped it)
                    let pw = p.width(&c.f.lbl, "100%");
                    let lbl_r = if bar { r.right - 14.0 - pw - 10.0 - 84.0 - 10.0 } else { r.right - 14.0 };
                    txt(&p, &c.f.lbl, &fit(&p, &c.f.lbl, &lbl, lbl_r - (r.left + 36.0)), r.left + 36.0, r.top, 34.0, &wa(0.96 * k));
                    if bar {
                        let pct = format!("{}%", (c.hud_val * 100.0).round() as i32);
                        txt(&p, &c.f.lbl, &pct, r.right - 14.0 - p.width(&c.f.lbl, &pct), r.top, 34.0, &wa(0.96 * k));
                        let (bl, br) = (r.right - 14.0 - pw - 10.0 - 84.0, r.right - 14.0 - pw - 10.0);
                        rt.FillRoundedRectangle(&rrect(rect(bl, cy2 - 2.5, br, cy2 + 2.5), 2.5), &wa(0.18 * k));
                        let fx = bl + (br - bl) * c.hud_val.clamp(0.0, 1.0);
                        if fx > bl + 0.5 { rt.FillRoundedRectangle(&rrect(rect(bl, cy2 - 2.5, fx.max(bl + 5.0), cy2 + 2.5), 2.5), &wa(0.96 * k)); }
                    }
                }
            }            rt.PopAxisAlignedClip();
            rt.PopLayer();
            let ok = rt.EndDraw(None, None).is_ok();
            if !ok { c.rt = None; c.art = None; c.shelf_bmps.0 = u64::MAX; moving = true; }
            // To the screen
            let dst = POINT { x: c.win.0, y: c.win.1 };
            let size = SIZE { cx: sw, cy: shh };
            let src = POINT::default();
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            if ok {
                let screen = GetDC(None);
                let _ = UpdateLayeredWindow(c.hwnd, Some(screen), Some(&dst), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                ReleaseDC(None, screen);
            }
        }
        c.hits = hits;
        // README screenshots: MACBAR_CARDSHOT=folder saves the canvas (with transparency) of each tab the
        // first time it settles
        if !moving && c.open && kh >= 1.0 {
            if let (Ok(dir), Some(sf)) = (std::env::var("MACBAR_CARDSHOT"), c.surf.as_ref()) {
                let path = format!("{dir}\\card_{:?}.raw", c.tab);
                if !std::path::Path::new(&path).exists() {
                    let n = (sf.w * sf.h * 4) as usize;
                    let px = unsafe { std::slice::from_raw_parts(sf.bits, n) };
                    let mut out = Vec::with_capacity(n + 8);
                    out.extend_from_slice(&sf.w.to_le_bytes());
                    out.extend_from_slice(&sf.h.to_le_bytes());
                    out.extend_from_slice(px);
                    let _ = std::fs::write(&path, out);
                }
            }
        }
        // No timeline and playing: the equalizer needs frames
        if media.as_ref().is_some_and(|m| m.playing) && media_secs(true).is_none() && kh > 0.5 { moving = true; }
        moving
    });
    if let Some(h) = finished { finish(h); return false; }
    moving
}

/// Polls every 30 ms while open: mouse in or out, outside clicks, Esc and whatever closes it.
fn poll() {
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }
    let down = |vk: VIRTUAL_KEY| unsafe { GetAsyncKeyState(vk.0 as i32) < 0 };
    let (l, r, esc) = (down(VK_LBUTTON), down(VK_RBUTTON), down(VK_ESCAPE));
    let other = ccenter::is_open() || tray::is_open() || popup::open_kind().is_some();
    let timer_on = live::timer_left().is_some();
    let done_recent = (*live::LAST_DONE.lock().unwrap()).is_some_and(|d| d.1.elapsed().as_secs_f32() < 6.0);
    let media_on = MEDIA.lock().unwrap().is_some();
    let shelf_on = !live::SHELF.lock().unwrap().is_empty();
    let call_on = live::CALL.lock().unwrap().is_some();
    let shelf_ver = live::SHELF_VER.load(Ordering::Relaxed);
    let mut repaint = None;
    let why = CARD.with(|cc| {
        let mut cc = cc.borrow_mut();
        let c = cc.as_mut()?;
        if !c.open { return None; }
        let isl_w = island_px().map(|(r, _, _)| (r.2 - r.0) as f32 / c.s).unwrap_or(0.0);
        let sh = shape(c, isl_w);
        let (x, y) = ((pt.x - c.win.0) as f32 / c.s, (pt.y - c.win.1) as f32 / c.s);
        let inside = x >= sh.left && x <= sh.right && y >= sh.top - 2.0 && y <= sh.bottom + 2.0;
        let now = Instant::now();
        let inside = inside || std::env::var_os("MACBAR_CARDTEST").is_some();
        if inside { c.outside_since = None; } else if c.outside_since.is_none() { c.outside_since = Some(now); }
        // With content: see `has_content` (calls and audio outputs used to not count, so the card closed
        // itself after 1.5 s even when hovered)
        let has = has_content(c.tab, inside, media_on, timer_on, done_recent, shelf_on, call_on);
        if live::current().is_some_and(|h| hud_closes(h, c.tab)) { return Some(Why::Alert); }
        if has { c.empty_since = None; } else if c.empty_since.is_none() { c.empty_since = Some(now); }
        // Shelf changed (removed from the menu, converted, compressed…): repaint now, otherwise a still card
        // kept showing the removed file and its cell opened the next one
        if c.shelf_bmps.0 != shelf_ver && c.tab == Tab::Shelf { repaint = Some(c.hwnd); }
        // A drag that ended unnoticed (dropped on the island before the mouse reached the card): with no
        // buttons down nothing is dragged; otherwise the zone pulsed forever and the card never closed
        if c.dropping && !l && !r && !c.btn_prev.0 && !c.btn_prev.1 { c.dropping = false; repaint = Some(c.hwnd); }
        let inside = inside || c.dropping;
        let pressed_now = !c.menu_open && ((l && !c.btn_prev.0) || (r && !c.btn_prev.1));
        let escape = esc && !c.btn_prev.2;
        c.btn_prev = (l, r, esc);
        let ms = |t: Option<Instant>| t.map(|t| t.elapsed().as_millis() as u32).unwrap_or(0);
        // In the visual test (MACBAR_CARDTEST) the mouse isn't over it: count it as inside
        let inside = inside || std::env::var_os("MACBAR_CARDTEST").is_some();
        should_close(&Watch {
            origin: c.origin, inside, outside_ms: ms(c.outside_since), dragging: c.drag.is_some() || c.dropping || c.menu_open,
            click_outside: pressed_now && !inside, escape, fullscreen: crate::fullscreen(), other_panel: other,
            has_content: has, empty_ms: ms(c.empty_since),
        })
    });
    if let Some(h) = repaint { unsafe { SetTimer(Some(h), TIMER_ANIM, 1, None); } }
    if let Some(w) = why { close(w); }
}

/// Progress bar fraction (0..1) under the mouse.
fn bar_frac(lp: LPARAM) -> f32 {
    CARD.with(|cc| cc.borrow().as_ref().map(|c| {
        let x = (lp.0 & 0xFFFF) as i16 as f32 / c.s;
        let (l, r, _) = c.bar_span;
        if r > l { ((x - l) / (r - l)).clamp(0.0, 1.0) } else { 0.0 }
    }).unwrap_or(0.0))
}

/// Position shown now (with a pending seek if any), in seconds, and the duration.
fn shown_pos() -> Option<(f32, f32)> {
    let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
    let (pos, dur) = media_secs(playing)?;
    let hold = CARD.with(|c| c.borrow().as_ref().and_then(|c| c.hold));
    Some((hold.map(|(t, at)| t + if playing { at.elapsed().as_secs_f32() } else { 0.0 }).unwrap_or(pos).min(dur), dur))
}

/// Seeks `d` seconds (back if negative) from what's shown.
fn jump(d: f32) {
    let Some((pos, dur)) = shown_pos() else { return };
    let t = (pos + d).clamp(0.0, (dur - 1.0).max(0.0));
    seek_to(t);
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.hold = Some((t, Instant::now())); });
}

/// Tabs with something to show now (plus the current one), in order.
fn tabs_now(cur: Tab) -> Vec<Tab> {
    let media = MEDIA.lock().unwrap().is_some();
    // (a finished timer counts for 60 s, as in `render`'s selector; swiping used to reach a hidden tab)
    let timer = live::timer_left().is_some() || (*live::LAST_DONE.lock().unwrap()).is_some_and(|d| d.1.elapsed().as_secs() < 60);
    let shelf = !live::SHELF.lock().unwrap().is_empty();
    let call = live::CALL.lock().unwrap().is_some();
    TABS.into_iter().filter(|t| *t == cur || match t { Tab::Media => media, Tab::Timer => timer, Tab::Shelf => shelf, Tab::Call => call, Tab::Glance | Tab::Audio => false }).collect()
}

static AUDIO_LIST: Mutex<Vec<audioout::Output>> = Mutex::new(Vec::new());
static AUDIO_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(3);
/// Volume bar ends (DIP) to convert a click into volume.
static VOL_SPAN: Mutex<(f32, f32)> = Mutex::new((0.0, 1.0));

/// Seconds since start (continuous animations: the call wave).
fn ui_secs() -> f32 { static T0: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); T0.get_or_init(Instant::now).elapsed().as_secs_f32() }

/// Rereads audio outputs (on opening the tab and after switching output).
fn refresh_outputs() {
    let l = audioout::outputs();
    AUDIO_N.store(l.len(), Ordering::Relaxed);
    *AUDIO_LIST.lock().unwrap() = l;
}

/// Switches tab with its fade towards the proper side.
fn switch_tab(t: Tab) {
    if t == Tab::Audio { refresh_outputs(); }
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() {
        // Not while closing: the other tab's size would move the shape centre mid-shrink
        if c.tab == t || !c.open { return; }
        let dir = if t.idx() > c.tab.idx() { 1.0 } else { -1.0 };
        c.tab_prev = Some((c.tab, Instant::now(), dir));
        c.tab = t;
        c.hover = None;
    });
}

/// Does the painted shelf match the current one? (cell clicks are positional)
fn shelf_fresh() -> bool {
    CARD.with(|c| c.borrow().as_ref().is_some_and(|c| c.shelf_bmps.0 == live::SHELF_VER.load(Ordering::Relaxed)))
}

fn can_seek_now() -> bool {
    MEDIA.lock().unwrap().as_ref().is_some_and(|m| CAN_SEEK.load(Ordering::Relaxed) && *SEEK_BAD_FOR.lock().unwrap() != m.title) && media_secs(false).is_some()
}

fn hit_at(lp: LPARAM) -> Option<u8> {
    CARD.with(|cc| {
        let cc = cc.borrow();
        let c = cc.as_ref()?;
        let x = (lp.0 & 0xFFFF) as i16 as f32 / c.s;
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / c.s;
        c.hits.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, i)| *i)
    })
}

/// Does the point (client coords) fall in the island band, off any button? A click there closes it.
fn in_island_band(lp: LPARAM) -> bool {
    CARD.with(|cc| cc.borrow().as_ref().is_some_and(|c| {
        let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / c.s;
        let oy = c.off.1 as f32 / c.s;
        if c.bottom { y >= oy + WIN_H - PILL_H } else { y <= oy + PILL_H }
    }))
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER => {
                if wp.0 == TIMER_POLL { poll(); }
                if wp.0 == TIMER_ANIM {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                    if render() { SetTimer(Some(hwnd), TIMER_ANIM, 15, None); }
                    // Still with a notice inside: recheck every 100 ms whether it expired (for its exit)
                    else if is_open() && live::current().is_some() { SetTimer(Some(hwnd), TIMER_ANIM, 100, None); }
                    // Still and playing: repaint every half second for progress (and Glance's clock and the call
                    // counter, which has no wave to repaint it under reduced motion)
                    else if is_open() && (MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing) || (live::timer_left().is_some() && !live::timer_paused()) || CARD.with(|c| c.borrow().as_ref().is_some_and(|c| matches!(c.tab, Tab::Glance | Tab::Call)))) { SetTimer(Some(hwnd), TIMER_ANIM, 500, None); }
                }
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                // Dragging the progress bar: follows the mouse even outside it
                let dragging = CARD.with(|c| c.borrow().as_ref().is_some_and(|c| c.drag.is_some()));
                if dragging {
                    let fr = bar_frac(lp);
                    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.drag = Some(fr); });
                    SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                    return LRESULT(0);
                }
                // Pressed on a file and moved over 5 px: drag it out of the shelf
                let (x, y) = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                let start = CARD.with(|c| c.borrow().as_ref().and_then(|c| c.press_item.filter(|(_, px, py)| (x - px).abs() > 5 || (y - py).abs() > 5).map(|p| p.0)));
                if let Some(i) = start {
                    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.press_item = None; c.pressed = None; });
                    let path = live::SHELF.lock().unwrap().get(i).map(|x| x.0.clone());
                    if let Some(path) = path {
                        // If moved to another folder it's no longer where it was: it leaves the shelf
                        if dnd::drag_out(&path).is_some_and(|e| e.0 & windows::Win32::System::Ole::DROPEFFECT_MOVE.0 != 0 && !std::path::Path::new(&path).exists()) { live::shelf_remove(&path); }
                    }
                    SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                    return LRESULT(0);
                }
                let h = hit_at(lp);
                let ch = CARD.with(|c| c.borrow_mut().as_mut().map(|c| { let x = c.hover != h; c.hover = h; x }).unwrap_or(false));
                if ch { SetTimer(Some(hwnd), TIMER_ANIM, 1, None); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            0x02A3 => {
                CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.hover = None; });
                SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let h = hit_at(lp);
                CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.pressed = h; });
                if let Some(i @ 32..=39) = h.filter(|_| shelf_fresh()) {
                    let (x, y) =((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.press_item = Some(((i - 32) as usize, x, y)); });
                }
                if h == Some(5) {
                    let fr = bar_frac(lp);
                    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.drag = Some(fr); });
                    SetCapture(hwnd);
                }
                SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let pressed = CARD.with(|c| c.borrow_mut().as_mut().and_then(|c| { c.press_item = None; c.pressed.take() }));
                // End of drag: seek to where it was released
                let drag = CARD.with(|c| c.borrow_mut().as_mut().and_then(|c| c.drag.take().map(|fr| (fr, c.bar_span.2))));
                if let Some((fr, dur)) = drag {
                    if GetCapture() == hwnd { let _ = ReleaseCapture(); }
                    let t = fr * dur;
                    seek_to(t);
                    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.hold = Some((t, Instant::now())); });
                    SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                    return LRESULT(0);
                }
                let h = hit_at(lp);
                match h.filter(|h| Some(*h) == pressed) {
                    Some(1) => media(Cmd::Prev),
                    Some(2) => media(Cmd::Toggle),
                    Some(3) => media(Cmd::Next),
                    Some(6) => jump(-15.0),
                    Some(7) => jump(15.0),
                    Some(10) => switch_tab(Tab::Media),
                    Some(11) => switch_tab(Tab::Timer),
                    Some(12) => switch_tab(Tab::Shelf),
                    Some(13) => switch_tab(Tab::Glance),
                    Some(14) => switch_tab(Tab::Call),
                    Some(9) => switch_tab(Tab::Audio),
                    Some(45) => live::toggle_mic(),
                    Some(46) => { live::focus_call(); close(Why::Toggle); }
                    Some(47) => { audioout::toggle_mute(); }
                    Some(48) => {
                        let x = (lp.0 & 0xFFFF) as i16 as f32 / CARD.with(|c| c.borrow().as_ref().map(|c| c.s).unwrap_or(1.0));
                        let (l, r) = *VOL_SPAN.lock().unwrap();
                        if r > l { audioout::set_volume(((x - l) / (r - l)).clamp(0.0, 1.0)); }
                    }
                    Some(i @ 50..=54) => {
                        let id = AUDIO_LIST.lock().unwrap().get((i - 50) as usize).map(|o| o.id.clone());
                        if let Some(id) = id { audioout::set_default(&id); refresh_outputs(); live::show(live::Hud::Audio, 1); }
                    }
                    Some(40) => live::caffeine_toggle(),
                    Some(41) => { live::pomodoro_start(); switch_tab(Tab::Timer); }
                    Some(42) => { close(Why::Toggle); crate::pick_color(); }
                    Some(43) => { close(Why::Toggle); sys::open("ms-screenclip:"); }
                    Some(28) => { let paths: Vec<String> = live::SHELF.lock().unwrap().iter().map(|x| x.0.clone()).collect(); let _ = share::files(bar_hwnd(), &paths); close(Why::Toggle); }
                    Some(29) => live::shelf_clear(),
                    Some(i @ 32..=39) => {
                        // Only if the painted shelf is current (otherwise the cell may be another file now)
                        let p = if shelf_fresh() { live::SHELF.lock().unwrap().get((i - 32) as usize).map(|x| x.0.clone()) } else { None };
                        if let Some(p) = p { sys::open(&p); close(Why::Toggle); }
                    }
                    Some(15) => live::pomodoro_start(),
                    Some(i @ 16..=19) => live::timer_start([1, 5, 10, 25][(i - 16) as usize] * 60),
                    Some(20) => live::timer_add(60),
                    Some(21) => live::timer_pause_toggle(),
                    Some(22) => if live::timer_left().is_some() { live::timer_stop(); } else { *live::LAST_DONE.lock().unwrap() = None; live::dismiss(); close(Why::Toggle); },
                    Some(23) => if live::POMO.load(Ordering::Relaxed) != 0 { live::pomo_skip(); } else {
                        // Repeat the timer that just finished
                        let d = live::LAST_DONE.lock().unwrap().take();
                        if let Some((total, _)) = d { live::dismiss(); live::timer_start(total); }
                    },
                    Some(4) => { if let Some(m) = MEDIA.lock().unwrap().clone() { open_player(&m.app); } close(Why::Toggle); }
                    _ => if h.is_none() && pressed.is_none() && in_island_band(lp) { close(Why::Toggle); },
                }
                SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                if let Some(i @ 32..=39) = hit_at(lp).filter(|_| shelf_fresh()) {
                    item_menu(hwnd, (i - 32) as usize);
                    // The choice may have removed the file: repaint now (it used to stay visible)
                    SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                }
                LRESULT(0)
            }
            // Horizontal swipe (two fingers or tilt wheel): next or previous tab
            0x020E /* WM_MOUSEHWHEEL */ => {
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                let to = CARD.with(|c| c.borrow_mut().as_mut().and_then(|c| {
                    if c.swipe.1.elapsed() > Duration::from_millis(300) { c.swipe.0 = 0; }
                    c.swipe.0 += d;
                    c.swipe.1 = Instant::now();
                    if c.swipe.0.abs() < 120 || c.swipe.2.elapsed() < Duration::from_millis(450) { return None; }
                    let dir = c.swipe.0.signum();
                    c.swipe = (0, Instant::now(), Instant::now());
                    let tabs = tabs_now(c.tab);
                    let i = tabs.iter().position(|t| *t == c.tab)? as i32 + dir;
                    tabs.get(i as usize).copied().filter(|_| i >= 0)
                }));
                if let Some(t) = to { switch_tab(t); SetTimer(Some(hwnd), TIMER_ANIM, 1, None); }
                LRESULT(0)
            }
            // Normal wheel: volume (as over the island)
            WM_MOUSEWHEEL => {
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                live::nudge_volume(if d > 0 { 1 } else { -1 } * (d.abs() / 120).max(1));
                SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                LRESULT(0)
            }
            // With focus (opened by click): space pauses, arrows seek 5 s or change volume, Esc closes
            WM_KEYDOWN => {
                // While closing it's no longer the card's: a space right after Esc must not pause the music
                if !is_open() { return LRESULT(0); }
                let tab = CARD.with(|c| c.borrow().as_ref().map(|c| c.tab)).unwrap_or(Tab::Media);
                match VIRTUAL_KEY(wp.0 as u16) {
                    // On the timer tab, space pauses the timer (what's shown), not the music
                    VK_SPACE if tab == Tab::Timer && live::timer_left().is_some() => live::timer_pause_toggle(),
                    VK_SPACE => media(Cmd::Toggle),
                    VK_LEFT if can_seek_now() => jump(-5.0),
                    VK_RIGHT if can_seek_now() => jump(5.0),
                    VK_UP => live::nudge_volume(3),
                    VK_DOWN => live::nudge_volume(-3),
                    VK_ESCAPE => close(Why::Escape),
                    _ => {}
                }
                SetTimer(Some(hwnd), TIMER_ANIM, 1, None);
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                // If someone else takes the mouse mid-drag, cancel without seeking
                if lp.0 != hwnd.0 as isize { CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.drag = None; c.pressed = None; }); }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => { close(Why::BarMoved); LRESULT(0) }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Visual test: simulates the mouse over a button (without pressing).
pub fn test_hover(id: Option<u8>) {
    let h = CARD.with(|c| c.borrow_mut().as_mut().map(|c| { c.hover = id; c.hwnd }));
    if let Some(h) = h { unsafe { SetTimer(Some(h), TIMER_ANIM, 1, None); } }
}

/// Files dragged onto the island: the card opens on the shelf (without taking focus).
pub fn open_for_drop() {
    if crate::profiles::presenting() { return; }
    if is_open() { if CARD.with(|c| c.borrow().as_ref().is_some_and(|c| c.tab != Tab::Shelf)) { switch_tab(Tab::Shelf); } drop_hover(true); return; }
    open_tab(Origin::Drop, Some(Tab::Shelf));
}

/// Files dragged over the card (or leaving).
pub fn drop_hover(on: bool) {
    let h = CARD.with(|c| c.borrow_mut().as_mut().map(|c| { c.dropping = on; if on && c.tab != Tab::Shelf { c.tab_prev = Some((c.tab, Instant::now(), 1.0)); c.tab = Tab::Shelf; } c.hwnd }));
    if let Some(h) = h { unsafe { SetTimer(Some(h), TIMER_ANIM, 1, None); } }
}

/// Files dropped: the card stays open showing them (as if the mouse stayed over it a while).
pub fn dropped() {
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.outside_since = None; });
}

/// Context menu of a shelf file (right click).
fn item_menu(hwnd: HWND, i: usize) {
    let Some(path) = live::SHELF.lock().unwrap().get(i).map(|x| x.0.clone()) else { return };
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.menu_open = true; });
    let mut pt = POINT::default();
    unsafe { let _ = GetCursorPos(&mut pt); }
    // (focus stays where it was: the card isn't activated)
    let o = crate::popmenu::Opts { foreground: false, ..crate::popmenu::Opts::at_point(hwnd, pt) };
    let many = live::SHELF.lock().unwrap().len() > 1;
    let pick = match crate::popmenu::run(item_rows(&path, many), o) { crate::popmenu::Pick::Id(i) => i, _ => 0 };
    CARD.with(|c| if let Some(c) = c.borrow_mut().as_mut() { c.menu_open = false; c.btn_prev = (true, true, true); });
    match pick {
        1 => { sys::open(&path); close(Why::Toggle); }
        2 => { sys::open_args("explorer.exe", &format!("/select,\"{path}\"")); close(Why::Toggle); }
        3 => { let _ = share::files(bar_hwnd(), &[path]); close(Why::Toggle); }
        4 => live::shelf_remove(&path),
        5 => fileops::convert(path, true),
        6 => fileops::convert(path, false),
        7 => fileops::ocr(path),
        8 => fileops::zip(vec![path]),
        9 => fileops::zip(live::SHELF.lock().unwrap().iter().map(|x| x.0.clone()).collect()),
        10 => fileops::halve(path),
        11 => fileops::hash(path),
        12 => fileops::shrink_video(path),
        13 => crate::quick_look::rapida(&path),
        n @ 100..=111 => { if let Some((_, s)) = fileops::custom_actions(&path).into_iter().nth(n - 100) { fileops::run_custom(s, path); } }
        _ => {}
    }
}

/// Menu rows for a shelf file (`many`: more than one). Each returns its number.
pub(crate) fn item_rows(path: &str, many: bool) -> Vec<crate::popmenu::Row> {
    use crate::popmenu::Row;
    let it = |id: usize, t: &str| Row::Item { label: t.into(), keys: String::new(), enabled: true, checked: false, id };
    let mut v = vec![it(1, i18n::t("Abrir")), it(2, i18n::t("Mostrar en la carpeta")), it(3, i18n::t("Compartir")), Row::Sep];
    // Tools: convert and read text (images) and compress
    if fileops::is_image(path) {
        v.push(it(5, i18n::t("Convertir a PNG")));
        v.push(it(6, i18n::t("Convertir a JPG")));
        v.push(it(7, i18n::t("Copiar el texto (OCR)")));
        v.push(it(10, i18n::t("Reducir a la mitad")));
    }
    if fileops::is_video(path) && fileops::ffmpeg() { v.push(it(12, i18n::t("Comprimir el vídeo"))); }
    if std::path::Path::new(path).is_file() { v.push(it(11, i18n::t("Copiar el SHA-256"))); v.push(it(13, i18n::t("Vista rápida"))); }
    // The user's own (scripts in Glassbar's "acciones" folder)
    let custom = fileops::custom_actions(path);
    if !custom.is_empty() {
        v.push(Row::Sep);
        for (k, (name, _)) in custom.into_iter().enumerate() { v.push(Row::Item { label: name, keys: String::new(), enabled: true, checked: false, id: 100 + k }); }
    }
    v.push(it(8, i18n::t("Comprimir en ZIP")));
    if many { v.push(it(9, i18n::t("Comprimir todo en ZIP"))); }
    v.push(Row::Sep);
    v.push(it(4, i18n::t("Quitar de la bandeja")));
    v
}

/// Visual test: switches tab.
pub fn test_switch(t: Tab) {
    switch_tab(t);
    let h = CARD.with(|c| c.borrow().as_ref().map(|c| c.hwnd));
    if let Some(h) = h { unsafe { SetTimer(Some(h), TIMER_ANIM, 1, None); } }
}

/// Something changed (music, new notice): the open card repaints.
pub fn media_changed() {
    let h = CARD.with(|c| c.borrow().as_ref().filter(|c| c.open).map(|c| c.hwnd));
    if let Some(h) = h { unsafe { SetTimer(Some(h), TIMER_ANIM, 1, None); } }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w() -> Watch { Watch { origin: Origin::Click, inside: true, outside_ms: 0, dragging: false, click_outside: false, escape: false, fullscreen: false, other_panel: false, has_content: true, empty_ms: 0 } }

    #[test]
    fn close_by_mouse() {
        assert_eq!(should_close(&w()), None);
        // Opened by click: holds 700 ms outside
        assert_eq!(should_close(&Watch { inside: false, outside_ms: 600, ..w() }), None);
        assert_eq!(should_close(&Watch { inside: false, outside_ms: 700, ..w() }), Some(Why::Leave));
        // Opened by hover: 250 ms
        assert_eq!(should_close(&Watch { origin: Origin::Hover, inside: false, outside_ms: 260, ..w() }), Some(Why::Leave));
        assert_eq!(should_close(&Watch { origin: Origin::Hover, inside: false, outside_ms: 200, ..w() }), None);
        // Mouse back inside: the timer doesn't count
        assert_eq!(should_close(&Watch { inside: true, outside_ms: 5000, ..w() }), None);
    }

    #[test]
    fn close_by_events() {
        assert_eq!(should_close(&Watch { click_outside: true, ..w() }), Some(Why::ClickOutside));
        assert_eq!(should_close(&Watch { escape: true, ..w() }), Some(Why::Escape));
        assert_eq!(should_close(&Watch { fullscreen: true, dragging: true, ..w() }), Some(Why::Fullscreen));
        assert_eq!(should_close(&Watch { other_panel: true, ..w() }), Some(Why::OtherPanel));
        // Dragging: neither outside click nor mouse leave closes it
        assert_eq!(should_close(&Watch { dragging: true, click_outside: true, inside: false, outside_ms: 9000, ..w() }), None);
        // No content: "Nada sonando" for 1.5 s, then closes
        assert_eq!(should_close(&Watch { has_content: false, empty_ms: 1000, ..w() }), None);
        assert_eq!(should_close(&Watch { has_content: false, empty_ms: 1500, ..w() }), Some(Why::Empty));
    }

    #[test]
    fn content_per_tab() {
        let empty = |tab, inside| has_content(tab, inside, false, false, false, false, false);
        // Call in progress with nothing else: has content (it used to close after 1.5 s)
        assert!(has_content(Tab::Call, false, false, false, false, false, true));
        // Audio outputs and Glance always have something (Audio used to close while hovered)
        assert!(empty(Tab::Audio, true));
        assert!(empty(Tab::Glance, false));
        // Empty timer and shelf: only while hovered (their shortcuts)
        assert!(empty(Tab::Timer, true));
        assert!(!empty(Tab::Timer, false));
        assert!(!empty(Tab::Shelf, false));
        // Music closed and nothing left: retracts
        assert!(!empty(Tab::Media, true));
        assert!(!empty(Tab::Call, true));
        assert!(has_content(Tab::Media, false, true, false, false, false, false));
    }

    #[test]
    fn ellipsis_truncation() {
        // Test width: 10 per letter
        let w = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(ellipsize("Hola", 40.0, w), "Hola");
        assert_eq!(ellipsize("Concentración", 60.0, w), "Conce…");
        assert!(w(&ellipsize("Miércoles, 30 de septiembre", 115.0, w)) <= 115.0);
        // No trailing space before "…"
        assert_eq!(ellipsize("ab cd", 40.0, w), "ab…");
        // Not even one letter fits: just "…"; empty text stays empty
        assert_eq!(ellipsize("Hola", 5.0, w), "…");
        assert_eq!(ellipsize("", 0.0, w), "");
        // Multibyte (never cuts mid-character)
        assert_eq!(ellipsize("ñññññ", 30.0, w), "ññ…");
    }

    #[test]
    fn buttons_with_or_without_text() {
        // Two buttons with 50 and 100 of text, 36 padding and 6 gap: 228
        assert!(labels_fit(&[50.0, 100.0], 36.0, 6.0, 228.0));
        assert!(!labels_fit(&[50.0, 100.0], 36.0, 6.0, 227.0));
        assert!(labels_fit(&[], 36.0, 6.0, 0.0));
    }

    #[test]
    fn initial_tab_choice() {
        // Timer island with a timer: its tab; otherwise the music one
        assert_eq!(initial_tab(2, true, true, false), Some(Tab::Timer));
        assert_eq!(initial_tab(2, true, false, false), Some(Tab::Media));
        assert_eq!(initial_tab(1, true, true, true), Some(Tab::Media));
        // From a notice or nothing: the first with content
        assert_eq!(initial_tab(4, false, true, false), Some(Tab::Timer));
        assert_eq!(initial_tab(0, false, false, false), None);
        // Every tab fits the window (sized for the largest)
        for t in [Tab::Media, Tab::Timer] { let (w, h) = tab_size(t); assert!(w <= CARD_W && h <= WIN_H); }
        // The full shelf (8 files, two rows) just fits
        assert!(shelf_h(8) <= WIN_H);
        assert_eq!(shelf_h(4), shelf_h(1));
        assert!(shelf_h(5) > shelf_h(4));
        assert_eq!(initial_tab(3, true, false, true), Some(Tab::Shelf));
        assert_eq!(initial_tab(0, false, false, true), Some(Tab::Shelf));
    }

    #[test]
    fn notices_in_card() {
        // Low battery and presentation close the card; "time's up" only if not on its tab
        assert!(hud_closes(live::Hud::LowBat(8), Tab::Media));
        assert!(hud_closes(live::Hud::TimerDone, Tab::Media));
        assert!(!hud_closes(live::Hud::TimerDone, Tab::Timer));
        assert!(!hud_closes(live::Hud::Volume(0.4, false), Tab::Media));
        // Shelf and pomodoro aren't repeated where they're already visible
        assert!(hud_skip(live::Hud::Shelf, Tab::Shelf));
        assert!(hud_skip(live::Hud::Pomo(true, 25), Tab::Timer));
        assert!(!hud_skip(live::Hud::Pomo(true, 25), Tab::Media));
        assert_eq!(hud_value(live::Hud::Volume(0.4, true)), 0.0);
        assert_eq!(hud_value(live::Hud::Power(80, true)), 0.8);
    }

    #[test]
    fn pause_and_extra_minute() {
        live::timer_start(120);
        live::timer_pause_toggle();
        assert!(live::timer_paused());
        let (l1, t1) = live::timer_left().unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        // Doesn't run while paused
        assert_eq!(live::timer_left().unwrap().0, l1);
        live::timer_add(60);
        assert_eq!(live::timer_left().unwrap(), (l1 + 60, t1 + 60));
        live::timer_pause_toggle();
        assert!(!live::timer_paused());
        assert!(live::timer_left().unwrap().0 >= l1 + 59);
        live::timer_stop();
        assert!(live::timer_left().is_none());
    }

    #[test]
    fn placement() {
        let mon = (0, 0, 2560, 1600);
        // Island centred on top: the card centres under it and starts where the island starts
        let (win, off) = place((1180, 8, 1380, 56), (760, 336), 32, 16, mon, false);
        assert_eq!(win, (900 - 32, 8, 900 + 760 + 32, 8 + 336 + 32));
        assert_eq!(off, (32, 0));
        // Bottom bar: grows upward and its bottom edge matches the island's
        let (win, off) = place((1180, 1544, 1380, 1592), (760, 336), 32, 16, mon, true);
        assert_eq!(win.3, 1592);
        assert_eq!(win.1, 1592 - 336 - 32);
        assert_eq!(off, (32, 32));
        // Island against an edge: fits inside the monitor
        let (win, off) = place((0, 8, 100, 56), (760, 336), 32, 16, mon, false);
        assert_eq!(win.0 + off.0, 16);
        // Monitor with negative coordinates (left of the primary)
        let (win, off) = place((-1300, 8, -1100, 56), (760, 336), 32, 16, (-1920, 0, 0, 1080), false);
        assert_eq!(win.0 + off.0, -1200 - 380);
        // Monitor narrower than the card: doesn't blow up
        let (win, off) = place((100, 8, 200, 56), (760, 336), 32, 16, (0, 0, 500, 900), false);
        assert_eq!(win.0 + off.0, 16);
    }
}
