//! Glassbar's own menus (context and menu bar), drawn with Direct2D like the panels. Modal and synchronous
//! like `TrackPopupMenu`: `run` runs its own loop and never activates its windows (the owner keeps focus).

use super::*;
use crate::dock::model::{approach, Spring};
use std::cell::Cell;

pub(crate) mod shot;

// Model
/// A menu row.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    /// Choosable entry: text, shortcut (grey, right-aligned), enabled, checked and what it returns.
    Item { label: String, keys: String, enabled: bool, checked: bool, id: usize },
    /// Informational text (grey, not choosable).
    Info(String),
    Sep,
    Sub { label: String, enabled: bool, kids: Vec<Row> },
}

impl Row {
    /// Entry from classic menu text: `\t` separates the shortcut and a leading "✓" (how widget menus
    /// marked it) counts as checked; padding spaces are trimmed.
    pub fn item(text: &str, id: usize, enabled: bool, checked: bool) -> Row {
        let (label, keys, mark) = parse(text);
        Row::Item { label, keys, enabled, checked: checked || mark, id }
    }
    /// Submenu (disabled if empty).
    pub fn sub(text: &str, kids: Vec<Row>) -> Row {
        let (label, _, _) = parse(text);
        Row::Sub { label, enabled: !kids.is_empty(), kids }
    }
    /// Reachable by keyboard or mouse?
    pub fn selectable(&self) -> bool { matches!(self, Row::Item { enabled: true, .. } | Row::Sub { enabled: true, .. }) }
    fn text(&self) -> &str {
        match self { Row::Item { label, .. } | Row::Sub { label, .. } => label, Row::Info(s) => s, Row::Sep => "" }
    }
}

/// (text, shortcut, checked) from menu text.
pub(crate) fn parse(text: &str) -> (String, String, bool) {
    let (mut l, k) = match text.split_once('\t') { Some((a, b)) => (a, b.trim()), None => (text, "") };
    let l0 = l.trim_start();
    let mark = l0.starts_with('✓');
    if mark { l = &l0['✓'.len_utf8()..]; }
    (l.trim().to_string(), k.to_string(), mark)
}

/// No separators at the start, end or repeated (also inside submenus).
pub fn normalize(rows: Vec<Row>) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for r in rows {
        let r = match r {
            Row::Sub { label, enabled, kids } => { let kids = normalize(kids); Row::Sub { enabled: enabled && !kids.is_empty(), label, kids } }
            x => x,
        };
        if matches!(r, Row::Sep) && matches!(out.last(), None | Some(Row::Sep)) { continue; }
        out.push(r);
    }
    while matches!(out.last(), Some(Row::Sep)) { out.pop(); }
    out
}

// Measurements (DIP)
/// Top/bottom padding, and side padding of the highlight.
const PAD_Y: f32 = 5.0;
const PAD_X: f32 = 5.0;
const ROW_H: f32 = 26.0;
const INFO_H: f32 = 24.0;
const SEP_H: f32 = 9.0;
/// From highlight edge to text, and the check column (if any entry is checked).
const IN_L: f32 = 11.0;
const CHECK_W: f32 = 18.0;
const IN_R: f32 = 11.0;
/// Min gap between text and shortcut, and chevron width.
const GAP: f32 = 28.0;
const CHEV_W: f32 = 7.0;
const MIN_W: f32 = 176.0;
const MAX_W: f32 = 380.0;
/// Row highlight radius.
const HL_R: f32 = 5.0;
/// How much a submenu overlaps its menu (so the mouse never falls into a gap).
const SUB_OVERLAP: f32 = 2.0;
const FONT_SIZE: f32 = 13.0;

/// Height of each row kind.
pub fn row_h(r: &Row) -> f32 { match r { Row::Sep => SEP_H, Row::Info(_) => INFO_H, _ => ROW_H } }

/// Menu measurements: size, top of each row and where text starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Metrics { pub w: f32, pub h: f32, pub tops: Vec<f32>, pub text_l: f32, pub checks: bool }

/// Measures the menu with `tw` (text width in DIP).
pub fn measure(rows: &[Row], tw: &dyn Fn(&str) -> f32) -> Metrics {
    let checks = rows.iter().any(|r| matches!(r, Row::Item { checked: true, .. }));
    let text_l = PAD_X + IN_L + if checks { CHECK_W } else { 0.0 };
    let mut need = 0.0f32;
    for r in rows {
        let w = match r {
            Row::Item { label, keys, .. } => tw(label) + if keys.is_empty() { 0.0 } else { GAP + tw(keys) },
            Row::Sub { label, .. } => tw(label) + GAP * 0.6 + CHEV_W,
            Row::Info(s) => tw(s),
            Row::Sep => 0.0,
        };
        need = need.max(w);
    }
    let w = (text_l + need + IN_R + PAD_X).ceil().clamp(MIN_W, MAX_W);
    let mut tops = Vec::with_capacity(rows.len());
    let mut y = PAD_Y;
    for r in rows { tops.push(y); y += row_h(r); }
    Metrics { w, h: y + PAD_Y, tops, text_l, checks }
}

/// Row at height `y` (DIP from the menu top).
pub fn row_at(m: &Metrics, rows: &[Row], y: f32) -> Option<usize> {
    rows.iter().enumerate().position(|(i, r)| y >= m.tops[i] && y < m.tops[i] + row_h(r))
}

// Keyboard
/// Next choosable row in direction `dir` (+1 down, -1 up), wrapping around.
pub fn step(rows: &[Row], from: Option<usize>, dir: i32) -> Option<usize> {
    let n = rows.len() as i32;
    if n == 0 { return None; }
    let start = match from { Some(i) => i as i32, None => if dir > 0 { -1 } else { n } };
    (1..=n).map(|k| (start + dir.signum() * k).rem_euclid(n) as usize).find(|&i| rows[i].selectable())
}

/// Lowercase letter without accent (for keyboard jumps).
fn fold(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        x => x,
    }
}

/// Next row (after `from`, wrapping) whose text starts with letter `c` (leading punctuation such as "¿"
/// is skipped).
pub fn by_letter(rows: &[Row], from: Option<usize>, c: char) -> Option<usize> {
    if !c.is_alphanumeric() { return None; }
    let c = fold(c);
    let n = rows.len() as i32;
    let start = from.map(|i| i as i32).unwrap_or(-1);
    (1..=n).map(|k| (start + k).rem_euclid(n.max(1)) as usize)
        .find(|&i| rows[i].selectable() && rows[i].text().chars().find(|ch| ch.is_alphanumeric()).map(fold) == Some(c))
}

// Placement (screen pixels)
/// Rect (left, top, right, bottom).
pub type Rc = (i32, i32, i32, i32);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align { Left, Right, Center }

/// Where the menu comes from: the point, horizontal alignment, whether it opens upward and, if it flips
/// for lack of room, the height it opens from on the other side (by default the same).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place { pub x: i32, pub y: i32, pub align: Align, pub up: bool, pub alt_y: Option<i32> }

/// Menu position for `w`x`h` inside monitor `mon`: (x, y, opens upward).
pub fn place(w: i32, h: i32, p: &Place, mon: Rc) -> (i32, i32, bool) {
    let (l, t, r, b) = mon;
    let mut x = match p.align { Align::Left => p.x, Align::Right => p.x - w, Align::Center => p.x - w / 2 };
    // If it does not fit on its side, the other side of the point (like Windows menus)
    if p.align == Align::Left && x + w > r { x = p.x - w; }
    if p.align == Align::Right && x < l { x = p.x; }
    x = x.min(r - w).max(l);
    let alt = p.alt_y.unwrap_or(p.y);
    let (down_at, up_at) = if p.up { (alt, p.y) } else { (p.y, alt) };
    let fits_down = down_at + h <= b;
    let fits_up = up_at - h >= t;
    let up = if p.up { fits_up || (!fits_down && up_at - t >= b - down_at) } else { !fits_down && (fits_up || up_at - t > b - down_at) };
    let y = if up { up_at - h } else { down_at };
    (x, y.min(b - h).max(t), up)
}

/// Position of a `w`x`h` submenu next to its `parent` menu, with its first row level with the row that
/// opens it (`row_top`; `pad`: the submenu's top padding): (x, y, on the right).
pub fn place_sub(w: i32, h: i32, parent: Rc, row_top: i32, pad: i32, overlap: i32, mon: Rc) -> (i32, i32, bool) {
    let mut right = true;
    let mut x = parent.2 - overlap;
    if x + w > mon.2 {
        // To the left (if there is more room there)
        let lx = parent.0 + overlap - w;
        if lx >= mon.0 || parent.0 - mon.0 > mon.2 - parent.2 { x = lx; right = false; }
    }
    x = x.min(mon.2 - w).max(mon.0);
    let y = (row_top - pad).min(mon.3 - h).max(mon.1);
    (x, y, right)
}

/// Is the mouse, moving from `prev` to `cur`, heading to submenu `sub`? The macOS triangle: while inside
/// the one formed by the previous point and the submenu's near edge, the row does not change.
pub fn toward(prev: (f32, f32), cur: (f32, f32), sub: Rc, right: bool) -> bool {
    if (right && cur.0 < prev.0 - 0.5) || (!right && cur.0 > prev.0 + 0.5) { return false; }
    let ex = if right { sub.0 } else { sub.2 } as f32;
    in_tri(cur, prev, (ex, sub.1 as f32 - 4.0), (ex, sub.3 as f32 + 4.0))
}

fn in_tri(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let s = |p1: (f32, f32), p2: (f32, f32), p3: (f32, f32)| (p1.0 - p3.0) * (p2.1 - p3.1) - (p2.0 - p3.0) * (p1.1 - p3.1);
    let (d1, d2, d3) = (s(p, a, b), s(p, b, c), s(p, c, a));
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

// Painting
/// Text resources (same on screen and offscreen).
pub(crate) struct Res { dw: IDWriteFactory, label: IDWriteTextFormat }

impl Res {
    pub fn new() -> Option<Res> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let f = dw.CreateTextFormat(FONT, None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, FONT_SIZE, w!("es-es")).ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            // Overflow (very long window titles) is trimmed with "…"
            let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
            Some(Res { dw, label: f })
        }
    }
    /// Text width (DIP).
    pub fn text_w(&self, s: &str) -> f32 {
        unsafe {
            let Ok(l) = self.dw.CreateTextLayout(&wide(s), &self.label, 4000.0, 100.0) else { return 0.0 };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            m.width
        }
    }
    pub fn measure(&self, rows: &[Row]) -> Metrics { measure(rows, &|t| self.text_w(t)) }
}

/// Menu veil over the blur: almost opaque (text reads over any background); the glass shows at the edge
/// and in a little color from behind.
pub(crate) fn tint(light: bool) -> D2D1_COLOR_F { if light { rgba(0.975, 0.975, 0.98, 0.80) } else { rgba(0.13, 0.13, 0.145, 0.76) } }

/// What a level shows: rows, metrics, glow of each row (0..1), the row whose submenu is open, theme and
/// entry scale (with its pivot, DIP).
pub(crate) struct Look<'a> {
    pub rows: &'a [Row], pub m: &'a Metrics, pub glow: &'a [f32], pub open_row: Option<usize>,
    pub light: bool, pub scale: f32, pub pivot: (f32, f32),
}

/// Paints a whole level from (0, 0) on `rt` (scale `s`).
pub(crate) fn draw(rt: &ID2D1RenderTarget, s: f32, res: &Res, cache: &RefCell<Caches>, lk: &Look) {
    let p = Painter { rt, dw: &res.dw, cache, h: 100.0, s };
    let ink = if lk.light { 1.0 } else { 0.0 };
    let c = |a: f32| popup::ink_color(ink, a);
    // Row highlight and separators: plain translucent ink (the `ink_color` curve over-darkened low
    // opacities in the light theme)
    let veil = |a: f32| if lk.light { rgba(0.0, 0.0, 0.0, a * 0.62) } else { rgba(1.0, 1.0, 1.0, a) };
    let (w, h) = (lk.m.w, lk.m.h);
    let px = 1.0 / s;
    let snap = |v: f32| (v * s).round() / s;
    let fac: Option<ID2D1Factory> = unsafe { rt.GetFactory().ok() };
    let round = fac.as_ref().and_then(|f| unsafe {
        f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default() }, None).ok()
    });
    // Open stroke (check mark and chevron)
    let polyline = |pts: &[(f32, f32)], b: &ID2D1Brush, width: f32| unsafe {
        let Some(f) = &fac else { return };
        let Ok(geo) = f.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        sink.BeginFigure(Vector2 { X: pts[0].0, Y: pts[0].1 }, D2D1_FIGURE_BEGIN_HOLLOW);
        for q in &pts[1..] { sink.AddLine(Vector2 { X: q.0, Y: q.1 }); }
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        if sink.Close().is_ok() { rt.DrawGeometry(&geo, b, width, round.as_ref()); }
    };
    let text = |t: &str, x: f32, top: f32, rh: f32, maxw: f32, col: D2D1_COLOR_F| unsafe {
        if let Ok(l) = res.dw.CreateTextLayout(&wide(t), &res.label, maxw.max(1.0), rh) {
            rt.DrawTextLayout(Vector2 { X: snap(x), Y: snap(top) }, &l, &p.brush(col), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    };
    unsafe {
        rt.FillRectangle(&rect(0.0, 0.0, w, h), &p.brush(tint(lk.light)));
        popup::glass_edge(rt, w, h, s);
        let sc = lk.scale;
        rt.SetTransform(&Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: lk.pivot.0 * (1.0 - sc), M32: lk.pivot.1 * (1.0 - sc) });
        let right = w - PAD_X - IN_R;
        for (i, r) in lk.rows.iter().enumerate() {
            let top = lk.m.tops[i];
            let rh = row_h(r);
            match r {
                Row::Sep => {
                    let y = snap(top + rh / 2.0);
                    rt.FillRectangle(&rect(PAD_X + 6.0, y, w - PAD_X - 6.0, y + px), &p.brush(veil(0.10)));
                }
                Row::Info(t) => text(t, lk.m.text_l, top, rh, right - lk.m.text_l, c(0.50)),
                Row::Item { label, keys, enabled, checked, .. } => {
                    let k = lk.glow.get(i).copied().unwrap_or(0.0);
                    if k > 0.004 {
                        let hl = rect(PAD_X, snap(top), w - PAD_X, snap(top + rh));
                        rt.FillRoundedRectangle(&rrect(hl, HL_R), &p.brush(veil(0.11 * k)));
                    }
                    let mut maxw = right - lk.m.text_l;
                    if !keys.is_empty() {
                        let kw = res.text_w(keys);
                        text(keys, right - kw, top, rh, kw + 2.0, c(if *enabled { 0.42 } else { 0.24 }));
                        maxw -= kw + GAP * 0.5;
                    }
                    if *checked {
                        // The check mark: the only thing in the accent color
                        let (cx, cy) = (PAD_X + IN_L + CHECK_W / 2.0 - 2.0, top + rh / 2.0);
                        let col = if *enabled { profiles::accent(1.0) } else { c(0.32) };
                        polyline(&[(cx - 3.8, cy + 0.2), (cx - 1.1, cy + 2.9), (cx + 3.9, cy - 3.0)], &p.brush(col), 1.6);
                    }
                    text(label, lk.m.text_l, top, rh, maxw, c(if *enabled { 0.93 } else { 0.32 }));
                }
                Row::Sub { label, enabled, .. } => {
                    let k = lk.glow.get(i).copied().unwrap_or(0.0).max(if lk.open_row == Some(i) { 1.0 } else { 0.0 });
                    if k > 0.004 {
                        let hl = rect(PAD_X, snap(top), w - PAD_X, snap(top + rh));
                        rt.FillRoundedRectangle(&rrect(hl, HL_R), &p.brush(veil(0.11 * k)));
                    }
                    let (cx, cy) = (right - CHEV_W / 2.0, top + rh / 2.0);
                    polyline(&[(cx - 1.8, cy - 3.6), (cx + 1.8, cy), (cx - 1.8, cy + 3.6)], &p.brush(c(if *enabled { 0.55 } else { 0.24 })), 1.4);
                    text(label, lk.m.text_l, top, rh, right - CHEV_W - 10.0 - lk.m.text_l, c(if *enabled { 0.93 } else { 0.32 }));
                }
            }
        }
        rt.SetTransform(&popup::IDENTITY);
    }
}

// Windows
/// Fade-in duration (s), starting scale and scale spring (critical, like the Dock).
const OPEN_S: f32 = 0.14;
const OPEN_FROM: f32 = 0.965;
const SUB_FROM: f32 = 0.98;
const OPEN_SPRING: (f32, f32) = (0.24, 1.0);
/// Delay before opening a submenu on hover, and grace period for crossing diagonally toward it.
const SUB_DELAY: Duration = Duration::from_millis(170);
const GRACE: Duration = Duration::from_millis(280);

thread_local! {
    /// A menu is open on this thread (no other opens on top).
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// Some menu window asked to repaint (WM_PAINT).
    static REPAINT: Cell<bool> = const { Cell::new(false) };
    /// The last menu closed to jump to another bar menu (when, and whether by keyboard): the next one
    /// opens without animation (and, by keyboard, with its first entry selected).
    static LAST_SWITCH: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
}

/// What the menu returns.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pick { Id(usize), Switch(usize), Closed }

/// How it opens: owner, position, whether the owner is brought to front first (as `TrackPopupMenu`
/// required) and, in the bar, which title is under a point (`probe`), the open one and how many there are.
pub struct Opts {
    pub owner: HWND,
    pub at: Place,
    pub foreground: bool,
    pub probe: Option<Box<dyn Fn(POINT) -> Option<usize>>>,
    pub current: usize,
    pub count: usize,
}

impl Opts {
    /// Context menu at a point (down and to the right), with the owner in front.
    pub fn at_point(owner: HWND, pt: POINT) -> Opts {
        Opts { owner, at: Place { x: pt.x, y: pt.y, align: Align::Left, up: false, alt_y: None }, foreground: true, probe: None, current: usize::MAX, count: 0 }
    }
}

struct Level {
    hwnd: HWND,
    rows: Vec<Row>,
    m: Metrics,
    rc: Rc,
    s: f32,
    sel: Option<usize>,
    glow: Vec<f32>,
    /// Row of the parent level that opened it
    parent_row: Option<usize>,
    born: Instant,
    anim: bool,
    alpha: f32,
    scale: Spring,
    pivot: (f32, f32),
    /// Submenu to the right of its menu
    right: bool,
    target: Option<ID2D1HwndRenderTarget>,
    cache: RefCell<Caches>,
    dirty: bool,
}

struct St {
    levels: Vec<Level>,
    res: Res,
    light: bool,
    reduced: bool,
    mon: Rc,
    owner: HWND,
    probe: Option<Box<dyn Fn(POINT) -> Option<usize>>>,
    current: usize,
    count: usize,
    done: Option<Pick>,
    quit: Option<i32>,
    /// The mouse moved since opening, or was pressed inside (so releasing picks)
    moved: bool,
    pressed_in: bool,
    start: POINT,
    prev: POINT,
    fg0: HWND,
    btn_was: bool,
    keyboard: bool,
    sub_at: Option<(usize, usize, Instant)>,
    hover_at: Option<Instant>,
    last: Instant,
}

fn inside(r: Rc, p: POINT) -> bool { p.x >= r.0 && p.x < r.2 && p.y >= r.1 && p.y < r.3 }
fn fp(p: POINT) -> (f32, f32) { (p.x as f32, p.y as f32) }

fn monitor_of(p: POINT) -> (Rc, f32) {
    unsafe {
        let hm = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcMonitor;
        let (mut dx, mut dy) = (96u32, 96u32);
        let s = if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0 { dx as f32 / 96.0 } else { scale_of(bar_hwnd()).max(1.0) };
        let r = if m.right > m.left { (m.left, m.top, m.right, m.bottom) } else { (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        (r, s)
    }
}

fn class() -> PCWSTR {
    static DONE: OnceLock<()> = OnceLock::new();
    let name = w!("GlassbarMenu");
    DONE.get_or_init(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        // With the Windows menu drop shadow
        let wc = WNDCLASSW { style: CS_DROPSHADOW, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: name, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
    });
    name
}

/// A level's window: popup, topmost, no taskbar button and never activated; with the Windows 11 blurred
/// glass and rounded corners (like the panels).
fn make_window(rc: Rc, light: bool) -> Option<HWND> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_NOACTIVATE, class(), w!("Glassbar menu"), WS_POPUP,
            rc.0, rc.1, rc.2 - rc.0, rc.3 - rc.1, None, None, Some(hinst.into()), None).ok()?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 0, LWA_ALPHA);
        let dark: i32 = (!light) as i32;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let round: i32 = 2;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(h, &margins);
        if !popup::set_glass(h) {
            let backdrop: i32 = 3;
            let _ = DwmSetWindowAttribute(h, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as _, 4);
        }
        Some(h)
    }
}

fn make_target(h: HWND, s: f32, w: i32, hh: i32) -> Option<ID2D1HwndRenderTarget> {
    unsafe {
        let fac = popup::factory()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, ..Default::default() };
        // (no vsync wait on present: `DwmFlush` in the loop sets the pace)
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: h, pixelSize: D2D_SIZE_U { width: w.max(1) as u32, height: hh.max(1) as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY };
        let t = fac.CreateHwndRenderTarget(&props, &hp).ok()?;
        t.SetDpi(96.0 * s, 96.0 * s);
        t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Some(t)
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                REPAINT.with(|r| r.set(true));
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCHITTEST => LRESULT(HTCLIENT as isize),
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

impl Level {
    fn new(rows: Vec<Row>, m: Metrics, rc: Rc, s: f32, light: bool, parent_row: Option<usize>, pivot: (f32, f32), anim: bool, from: f32, right: bool) -> Option<Level> {
        let hwnd = make_window(rc, light)?;
        let n = rows.len();
        Some(Level {
            hwnd, rows, m, rc, s, sel: None, glow: vec![0.0; n], parent_row, born: Instant::now(), anim,
            alpha: if anim { 0.0 } else { 1.0 }, scale: Spring::at(if anim { from } else { 1.0 }), pivot, right,
            target: None, cache: RefCell::new(Caches::default()), dirty: true,
        })
    }

    fn paint(&mut self, res: &Res, light: bool, open_row: Option<usize>) {
        if self.target.is_none() { self.target = make_target(self.hwnd, self.s, self.rc.2 - self.rc.0, self.rc.3 - self.rc.1); }
        let Some(t) = self.target.clone() else { return };
        unsafe {
            t.BeginDraw();
            t.SetTransform(&popup::IDENTITY);
            t.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let lk = Look { rows: &self.rows, m: &self.m, glow: &self.glow, open_row, light, scale: self.scale.x, pivot: self.pivot };
            draw(&t, self.s, res, &self.cache, &lk);
            if t.EndDraw(None, None).is_err() { self.target = None; self.dirty = true; }
        }
    }

    fn set_alpha(&self) {
        unsafe { let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), (self.alpha.clamp(0.0, 1.0) * 255.0).round() as u8, LWA_ALPHA); }
    }

    fn row_in(&self, pt: POINT) -> Option<usize> { row_at(&self.m, &self.rows, (pt.y - self.rc.1) as f32 / self.s) }
}

impl St {
    fn root(&self) -> HWND { self.levels[0].hwnd }

    /// Shows an already created level: placed transparent, painted, then made visible.
    fn show(&mut self, mut lv: Level) {
        let open_row = None;
        unsafe {
            let r = lv.rc;
            let _ = SetWindowPos(lv.hwnd, Some(HWND_TOPMOST), r.0, r.1, r.2 - r.0, r.3 - r.1, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        lv.paint(&self.res, self.light, open_row);
        lv.dirty = false;
        lv.set_alpha();
        self.levels.push(lv);
    }

    fn close_from(&mut self, i: usize) {
        let i = i.max(1);
        while self.levels.len() > i {
            if let Some(lv) = self.levels.pop() { unsafe { let _ = DestroyWindow(lv.hwnd); } }
        }
        if let Some(lv) = self.levels.last_mut() { lv.dirty = true; }
    }

    fn level_at(&self, pt: POINT) -> Option<usize> { (0..self.levels.len()).rev().find(|&i| inside(self.levels[i].rc, pt)) }

    fn select(&mut self, li: usize, sel: Option<usize>) {
        let lv = &mut self.levels[li];
        if lv.sel != sel { lv.sel = sel; lv.dirty = true; }
    }

    /// The mouse is over row `row` of level `li`: highlight it (if choosable), close deeper submenus and,
    /// if it is a submenu, open it after a moment.
    fn hover(&mut self, li: usize, row: Option<usize>) {
        self.hover_at = None;
        self.close_from(li + 1);
        let sel = row.filter(|&r| self.levels[li].rows[r].selectable());
        let changed = self.levels[li].sel != sel;
        self.select(li, sel);
        match sel {
            Some(r) if matches!(self.levels[li].rows[r], Row::Sub { .. }) => {
                if changed || self.sub_at.is_none() { self.sub_at = Some((li, r, Instant::now() + SUB_DELAY)); }
            }
            _ => self.sub_at = None,
        }
    }

    fn open_sub(&mut self, li: usize, r: usize, select_first: bool) {
        self.sub_at = None;
        self.hover_at = None;
        if self.levels.get(li + 1).is_some_and(|c| c.parent_row == Some(r)) {
            if select_first { let n = self.levels.len() - 1; let f = step(&self.levels[n].rows, None, 1); self.select(n, f); }
            return;
        }
        self.close_from(li + 1);
        let Some(Row::Sub { kids, enabled: true, .. }) = self.levels[li].rows.get(r).cloned() else { return };
        let (s, prc, top) = { let p = &self.levels[li]; (p.s, p.rc, p.m.tops[r]) };
        let m = self.res.measure(&kids);
        let (wpx, hpx) = ((m.w * s).round() as i32, (m.h * s).round() as i32);
        let row_top = prc.1 + (top * s).round() as i32;
        let (x, y, right) = place_sub(wpx, hpx, prc, row_top, (PAD_Y * s).round() as i32, (SUB_OVERLAP * s).round() as i32, self.mon);
        let pivot = (if right { 0.0 } else { m.w }, ((row_top - y) as f32 / s).clamp(0.0, m.h));
        let anim = !self.reduced;
        let Some(mut c) = Level::new(kids, m, (x, y, x + wpx, y + hpx), s, self.light, Some(r), pivot, anim, SUB_FROM, right) else { return };
        if select_first { c.sel = step(&c.rows, None, 1); }
        self.select(li, Some(r));
        self.show(c);
    }

    fn switch(&mut self, d: i32) {
        if self.probe.is_none() || self.count < 2 || self.current >= self.count { return; }
        let n = self.count as i32;
        self.done = Some(Pick::Switch((self.current as i32 + d).rem_euclid(n) as usize));
    }

    fn mouse_move(&mut self, pt: POINT) {
        if (pt.x - self.start.x).abs() > 3 || (pt.y - self.start.y).abs() > 3 { self.moved = true; }
        let prev = self.prev;
        if prev == pt { return; }
        self.prev = pt;
        self.keyboard = false;
        match self.level_at(pt) {
            Some(li) => {
                let row = self.levels[li].row_in(pt);
                if let Some(child) = self.levels.get(li + 1) {
                    if row.is_some() && row == child.parent_row { self.hover_at = None; self.select(li, row); return; }
                    // Heading to the open submenu: leave things as they are for a moment
                    if toward(fp(prev), fp(pt), child.rc, child.right) { self.hover_at = Some(Instant::now() + GRACE); return; }
                }
                self.hover(li, row);
            }
            None => {
                // In the bar, over another title: jump to that menu
                if let Some(i) = self.probe.as_ref().and_then(|f| f(pt)) {
                    if i != self.current && self.current != usize::MAX { self.done = Some(Pick::Switch(i)); return; }
                }
                self.hover_at = None;
                let last = self.levels.len() - 1;
                if self.sub_at.is_some_and(|(li, _, _)| li == last) { self.sub_at = None; }
                self.select(last, None);
            }
        }
    }

    fn down(&mut self, pt: POINT) {
        match self.level_at(pt) {
            Some(li) => {
                self.pressed_in = true;
                if let Some(r) = self.levels[li].row_in(pt) {
                    if matches!(self.levels[li].rows[r], Row::Sub { enabled: true, .. }) { self.hover(li, Some(r)); self.open_sub(li, r, false); }
                }
            }
            None => {
                let p = self.probe.as_ref().and_then(|f| f(pt));
                self.done = Some(match p { Some(i) if i != self.current && self.current != usize::MAX => Pick::Switch(i), _ => Pick::Closed });
            }
        }
    }

    fn up(&mut self, pt: POINT) {
        if !(self.moved || self.pressed_in) { return; }
        let Some(li) = self.level_at(pt) else { return };
        let Some(r) = self.levels[li].row_in(pt) else { return };
        match self.levels[li].rows[r] {
            Row::Item { enabled: true, id, .. } => self.done = Some(Pick::Id(id)),
            Row::Sub { enabled: true, .. } => self.open_sub(li, r, false),
            _ => {}
        }
    }

    fn key(&mut self, vk: VIRTUAL_KEY) {
        let li = self.levels.len() - 1;
        self.keyboard = true;
        let sel = self.levels[li].sel;
        let is_sub = |st: &St| sel.is_some_and(|r| matches!(st.levels[li].rows[r], Row::Sub { enabled: true, .. }));
        match vk {
            VK_DOWN => { let n = step(&self.levels[li].rows, sel, 1); self.sub_at = None; self.select(li, n); }
            VK_UP => { let n = step(&self.levels[li].rows, sel, -1); self.sub_at = None; self.select(li, n); }
            VK_HOME => { let n = step(&self.levels[li].rows, None, 1); self.select(li, n); }
            VK_END => { let n = step(&self.levels[li].rows, None, -1); self.select(li, n); }
            VK_RIGHT => { if is_sub(self) { self.open_sub(li, sel.unwrap_or(0), true); } else { self.switch(1); } }
            VK_LEFT => { if li > 0 { self.close_from(li); } else { self.switch(-1); } }
            VK_RETURN | VK_SPACE => {
                let act = sel.and_then(|r| match &self.levels[li].rows[r] {
                    Row::Item { enabled: true, id, .. } => Some(Ok(*id)),
                    Row::Sub { enabled: true, .. } => Some(Err(r)),
                    _ => None,
                });
                match act { Some(Ok(id)) => self.done = Some(Pick::Id(id)), Some(Err(r)) => self.open_sub(li, r, true), None => {} }
            }
            VK_ESCAPE => { if li > 0 { self.close_from(li); } else { self.done = Some(Pick::Closed); } }
            VK_MENU | VK_LMENU | VK_RMENU | VK_F10 | VK_LWIN | VK_RWIN => self.done = Some(Pick::Closed),
            _ => {}
        }
    }

    fn letter(&mut self, c: char) {
        let li = self.levels.len() - 1;
        if let Some(r) = by_letter(&self.levels[li].rows, self.levels[li].sel, c) { self.keyboard = true; self.sub_at = None; self.select(li, Some(r)); }
    }

    /// Loop message: keyboard and mouse belong to the menu (reach no one else). true = handled.
    fn input(&mut self, m: &MSG) -> bool {
        match m.message {
            WM_KEYDOWN | WM_SYSKEYDOWN => { unsafe { let _ = TranslateMessage(m); } self.key(VIRTUAL_KEY(m.wParam.0 as u16)); true }
            WM_KEYUP | WM_SYSKEYUP | WM_SYSCHAR | WM_DEADCHAR | WM_SYSDEADCHAR => true,
            WM_CHAR => { if let Some(c) = char::from_u32(m.wParam.0 as u32) { self.letter(c); } true }
            WM_MOUSEMOVE | WM_NCMOUSEMOVE => { self.mouse_move(m.pt); true }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK
            | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN | WM_NCMBUTTONDOWN | WM_XBUTTONDOWN => { self.down(m.pt); true }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_NCLBUTTONUP | WM_NCRBUTTONUP => { self.up(m.pt); true }
            WM_MBUTTONUP | WM_XBUTTONUP | WM_MOUSEWHEEL | WM_MOUSEHWHEEL => true,
            _ => false,
        }
    }

    /// What sends no message: the owner vanished, another window came to front (Alt+Tab, click in
    /// another app) or, without mouse capture, a click outside.
    fn poll(&mut self) {
        unsafe {
            if !IsWindow(Some(self.owner)).as_bool() { self.done = Some(Pick::Closed); return; }
            let fg = GetForegroundWindow();
            // (one of our own windows, the bar coming to front late, does not count)
            if fg != self.fg0 && !fg.0.is_null() && sys::window_pid(fg) != std::process::id() { self.done = Some(Pick::Closed); return; }
            if GetCapture() != self.root() {
                let pressed = |vk: VIRTUAL_KEY| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0;
                let down = pressed(VK_LBUTTON) || pressed(VK_RBUTTON);
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                if down && !self.btn_was && self.level_at(pt).is_none() { self.down(pt); }
                self.btn_was = down;
                if self.done.is_none() && pt != self.prev { self.mouse_move(pt); }
            }
        }
    }

    /// Elapsed timers: open the submenu under the mouse; the grace period for crossing ended.
    fn deadlines(&mut self) {
        let now = Instant::now();
        if let Some((li, r, t)) = self.sub_at {
            if now >= t {
                self.sub_at = None;
                if li < self.levels.len() && self.levels[li].sel == Some(r) { self.open_sub(li, r, false); }
            }
        }
        if let Some(t) = self.hover_at {
            if now >= t {
                self.hover_at = None;
                let mut pt = POINT::default();
                unsafe { let _ = GetCursorPos(&mut pt); }
                if let Some(li) = self.level_at(pt) {
                    let row = self.levels[li].row_in(pt);
                    if self.levels.get(li + 1).is_some_and(|c| c.parent_row != row) { self.hover(li, row); }
                }
            }
        }
    }

    /// Milliseconds it may sleep (until the next timer; at most 30 ms, to poll what sends no message).
    fn wait_ms(&self) -> u32 {
        let now = Instant::now();
        let mut ms = 30u32;
        for t in [self.sub_at.map(|x| x.2), self.hover_at].into_iter().flatten() {
            ms = ms.min(t.saturating_duration_since(now).as_millis() as u32 + 1);
        }
        ms
    }

    /// One frame: entry (fade and scale) and highlights; paints what changed. true while something moves.
    fn frame(&mut self) -> bool {
        let now = Instant::now();
        let dt = crate::card::step((now - self.last).as_secs_f32().clamp(0.0, 0.05));
        self.last = now;
        let force = REPAINT.with(|r| r.replace(false));
        let open_rows: Vec<Option<usize>> = (0..self.levels.len()).map(|i| self.levels.get(i + 1).and_then(|c| c.parent_row)).collect();
        let mut moving = false;
        let (reduced, light) = (self.reduced, self.light);
        let res = &self.res;
        for (li, lv) in self.levels.iter_mut().enumerate() {
            let mut changed = force || lv.dirty;
            lv.dirty = false;
            if lv.anim {
                let t = lv.born.elapsed().as_secs_f32();
                let a = popup::ease_out(t / OPEN_S);
                if (a - lv.alpha).abs() > 1e-3 || (a >= 1.0 && lv.alpha < 1.0) { lv.alpha = a; lv.set_alpha(); }
                let sc = lv.scale.step(1.0, dt, OPEN_SPRING.0, OPEN_SPRING.1);
                if sc || t < OPEN_S { changed = true; moving = true; } else { lv.anim = false; lv.alpha = 1.0; lv.set_alpha(); }
            }
            for (i, g) in lv.glow.iter_mut().enumerate() {
                let to = if lv.sel == Some(i) || open_rows[li] == Some(i) { 1.0 } else { 0.0 };
                let before = *g;
                if reduced { *g = to; } else {
                    // Fast to light up, a bit softer to fade (like the panels)
                    let tau = if to > *g { 0.028 } else { 0.085 };
                    if approach(g, to, dt, tau) { moving = true; }
                }
                if *g != before { changed = true; }
            }
            if changed { lv.paint(res, light, open_rows[li]); }
        }
        moving
    }
}

/// Is a menu open?
pub fn running() -> bool { RUNNING.with(|r| r.get()) }

/// Opens the menu and waits for a pick (or close). Rows are normalized (`normalize`).
pub fn run(rows: Vec<Row>, o: Opts) -> Pick {
    if RUNNING.with(|r| r.replace(true)) { return Pick::Closed; }
    let out = run_inner(rows, o);
    RUNNING.with(|r| r.set(false));
    out
}

fn run_inner(rows: Vec<Row>, o: Opts) -> Pick {
    let rows = normalize(rows);
    if rows.iter().all(|r| matches!(r, Row::Sep)) { return Pick::Closed; }
    let Some(res) = Res::new() else { return Pick::Closed };
    let light = popup::light_theme();
    let reduced = crate::deskv3::reduced();
    // Right after jumping from another bar menu, no animation (as in macOS)
    let switched = LAST_SWITCH.with(|c| c.take()).filter(|(t, _)| t.elapsed() < Duration::from_millis(400));
    unsafe {
        if o.foreground { let _ = SetForegroundWindow(o.owner); }
        let fg0 = GetForegroundWindow();
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let anchor = POINT { x: o.at.x, y: o.at.y };
        let (mon, s) = monitor_of(anchor);
        let m = res.measure(&rows);
        let (wpx, hpx) = ((m.w * s).round() as i32, (m.h * s).round() as i32);
        let (x, y, up) = place(wpx, hpx, &o.at, mon);
        // Grows from the point it comes from
        let pivot = (((anchor.x - x) as f32 / s).clamp(0.0, m.w), if up { m.h } else { 0.0 });
        let anim = !reduced && switched.is_none();
        let btn = |vk: VIRTUAL_KEY| (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0;
        let mut st = St {
            levels: Vec::new(), res, light, reduced, mon, owner: o.owner, probe: o.probe, current: o.current, count: o.count,
            done: None, quit: None, moved: false, pressed_in: false, start: cur, prev: cur, fg0,
            btn_was: btn(VK_LBUTTON) || btn(VK_RBUTTON), keyboard: false, sub_at: None, hover_at: None, last: Instant::now(),
        };
        let Some(mut root) = Level::new(rows, m, (x, y, x + wpx, y + hpx), s, light, None, pivot, anim, OPEN_FROM, true) else { return Pick::Closed };
        if switched.is_some_and(|(_, kb)| kb) { root.sel = step(&root.rows, None, 1); st.keyboard = true; }
        st.show(root);
        SetCapture(st.root());
        let mut msg = MSG::default();
        loop {
            while st.done.is_none() && PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT { st.quit = Some(msg.wParam.0 as i32); st.done = Some(Pick::Closed); break; }
                if !st.input(&msg) { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
            }
            if st.done.is_none() { st.poll(); }
            if st.done.is_none() { st.deadlines(); }
            if st.done.is_some() { break; }
            if st.frame() {
                // At the screen compositor's pace
                if DwmFlush().is_err() { std::thread::sleep(Duration::from_millis(8)); }
            } else {
                let _ = MsgWaitForMultipleObjectsEx(None, st.wait_ms(), QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
        }
        let _ = ReleaseCapture();
        for lv in st.levels.drain(..).rev() { let _ = DestroyWindow(lv.hwnd); }
        let _ = PostMessageW(Some(o.owner), WM_NULL, WPARAM(0), LPARAM(0));
        if let Some(q) = st.quit { PostQuitMessage(q); }
        let done = st.done.unwrap_or(Pick::Closed);
        if let Pick::Switch(_) = done { LAST_SWITCH.with(|c| c.set(Some((Instant::now(), st.keyboard)))); }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(l: &str, id: usize) -> Row { Row::item(l, id, true, false) }
    fn off(l: &str, id: usize) -> Row { Row::item(l, id, false, false) }

    #[test]
    fn text_shortcut_and_mark() {
        assert_eq!(parse("Bloquear\tWin+L"), ("Bloquear".into(), "Win+L".into(), false));
        assert_eq!(parse("✓  Mediano"), ("Mediano".into(), String::new(), true));
        assert_eq!(parse("      Grande"), ("Grande".into(), String::new(), false));
        assert_eq!(Row::item("✓  Fijar en su sitio", 3, true, false), Row::Item { label: "Fijar en su sitio".into(), keys: String::new(), enabled: true, checked: true, id: 3 });
        // An empty submenu is disabled
        assert!(matches!(Row::sub("Perfiles", vec![]), Row::Sub { enabled: false, .. }));
    }

    #[test]
    fn redundant_separators() {
        let rows = normalize(vec![Row::Sep, it("a", 0), Row::Sep, Row::Sep, it("b", 1), Row::sub("s", vec![Row::Sep, it("c", 2), Row::Sep]), Row::Sep]);
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[1], Row::Sep));
        let Row::Sub { kids, .. } = &rows[3] else { panic!() };
        assert_eq!(kids.len(), 1);
        // A submenu left empty is disabled
        let r = normalize(vec![Row::Sub { label: "x".into(), enabled: true, kids: vec![Row::Sep] }]);
        assert!(matches!(r[0], Row::Sub { enabled: false, .. }));
    }

    #[test]
    fn arrows_skip_separators_info_and_disabled() {
        let rows = vec![Row::Info("Título".into()), Row::Sep, it("a", 0), off("b", 1), Row::Sep, it("c", 2), Row::sub("d", vec![it("e", 3)])];
        assert_eq!(step(&rows, None, 1), Some(2));
        assert_eq!(step(&rows, Some(2), 1), Some(5));
        assert_eq!(step(&rows, Some(5), 1), Some(6));
        // Wraps around
        assert_eq!(step(&rows, Some(6), 1), Some(2));
        assert_eq!(step(&rows, Some(2), -1), Some(6));
        assert_eq!(step(&rows, None, -1), Some(6));
        // Nothing to pick
        assert_eq!(step(&[Row::Info("x".into()), Row::Sep], None, 1), None);
        assert_eq!(step(&[], None, 1), None);
    }

    #[test]
    fn initial_letter() {
        let rows = vec![it("Suspender", 0), it("Reiniciar…", 1), it("Apagar…", 2), it("¿Salir?", 3), it("Ocultar Firefox", 4), it("Ocultar las demás", 5), off("Abrir", 6), it("Último", 7)];
        assert_eq!(by_letter(&rows, None, 'r'), Some(1));
        assert_eq!(by_letter(&rows, None, 'A'), Some(2));
        // Leading punctuation is skipped, and from the selected one it finds the next (wrapping)
        assert_eq!(by_letter(&rows, Some(0), 's'), Some(3));
        assert_eq!(by_letter(&rows, Some(3), 's'), Some(0));
        assert_eq!(by_letter(&rows, Some(4), 'o'), Some(5));
        assert_eq!(by_letter(&rows, Some(5), 'o'), Some(4));
        // Accent-insensitive, and disabled rows do not count
        assert_eq!(by_letter(&rows, None, 'u'), Some(7));
        assert_eq!(by_letter(&rows, Some(2), 'a'), Some(2));
        assert_eq!(by_letter(&rows, None, '?'), None);
        assert_eq!(by_letter(&rows, None, 'z'), None);
    }

    #[test]
    fn row_measurements() {
        // Fake width: 7 DIP per char
        let tw = |s: &str| s.chars().count() as f32 * 7.0;
        let rows = vec![Row::Info("Batería".into()), Row::Sep, it("Bloquear\tWin+L", 0), it("Ok", 1)];
        let m = measure(&rows, &tw);
        assert_eq!(m.tops, vec![PAD_Y, PAD_Y + INFO_H, PAD_Y + INFO_H + SEP_H, PAD_Y + INFO_H + SEP_H + ROW_H]);
        assert_eq!(m.h, PAD_Y * 2.0 + INFO_H + SEP_H + ROW_H * 2.0);
        assert!(!m.checks);
        // Short: the minimum width
        assert_eq!(m.w, MIN_W);
        // Long text and shortcut: text + gap + shortcut + padding
        let rows = vec![it(&format!("{}\tCtrl+Mayús+Esc", "x".repeat(20)), 0)];
        let m = measure(&rows, &tw);
        assert_eq!(m.w, (PAD_X + IN_L + 140.0 + GAP + 98.0 + IN_R + PAD_X).ceil());
        // With a check mark, text leaves room for the column
        let m = measure(&[Row::item("✓  a", 0, true, false)], &tw);
        assert!(m.checks);
        assert_eq!(m.text_l, PAD_X + IN_L + CHECK_W);
        // Very long stays at the maximum (and is trimmed with "…" when painted)
        let m = measure(&[it(&"y".repeat(200), 0)], &tw);
        assert_eq!(m.w, MAX_W);
        // Row at a height
        let rows = vec![Row::Info("i".into()), Row::Sep, it("a", 0)];
        let m = measure(&rows, &tw);
        assert_eq!(row_at(&m, &rows, 1.0), None);
        assert_eq!(row_at(&m, &rows, PAD_Y + 1.0), Some(0));
        assert_eq!(row_at(&m, &rows, PAD_Y + INFO_H + 2.0), Some(1));
        assert_eq!(row_at(&m, &rows, PAD_Y + INFO_H + SEP_H + ROW_H - 0.5), Some(2));
        assert_eq!(row_at(&m, &rows, m.h - 1.0), None);
    }

    const MON: Rc = (0, 0, 1920, 1080);

    #[test]
    fn placement_inside_monitor() {
        let at = |x, y, align, up| Place { x, y, align, up, alt_y: None };
        // Fits: down and to the right of the point
        assert_eq!(place(200, 300, &at(100, 100, Align::Left, false), MON), (100, 100, false));
        // Near the right edge: to the left of the point
        assert_eq!(place(200, 300, &at(1850, 100, Align::Left, false), MON), (1650, 100, false));
        // Right-aligned with no room on the left: starts at the point
        assert_eq!(place(200, 300, &at(120, 40, Align::Right, false), MON), (120, 40, false));
        assert_eq!(place(200, 300, &at(1900, 40, Align::Right, false), MON), (1700, 40, false));
        // Near the bottom: flips upward
        assert_eq!(place(200, 300, &at(500, 900, Align::Left, false), MON), (500, 600, true));
        // Flipping from another height (the top of the button)
        assert_eq!(place(200, 300, &Place { x: 500, y: 900, align: Align::Left, up: false, alt_y: Some(860) }, MON), (500, 560, true));
        // The Dock: up and centered; with no room above, down
        assert_eq!(place(200, 300, &at(960, 1000, Align::Center, true), MON), (860, 700, true));
        assert_eq!(place(200, 300, &at(960, 200, Align::Center, true), MON), (860, 200, false));
        // Centered near the edge: pulled inside
        assert_eq!(place(200, 300, &at(30, 1000, Align::Center, true), MON).0, 0);
        // Fits neither above nor below: the side with more room, inside the monitor
        let (_, y, up) = place(200, 1000, &at(500, 300, Align::Left, false), MON);
        assert!(!up && y == 80);
        let (_, y, up) = place(200, 1000, &at(500, 800, Align::Left, false), MON);
        assert!(up && y == 0);
        // Another monitor (on the left, negative coordinates)
        let m2: Rc = (-1280, 0, 0, 1024);
        assert_eq!(place(200, 300, &at(-100, 100, Align::Left, false), m2), (-300, 100, false));
    }

    #[test]
    fn submenus_on_either_side() {
        // Fits on the right: flush (overlapping 2 px) with its first row level with the opener
        assert_eq!(place_sub(180, 200, (100, 100, 300, 400), 150, 5, 2, MON), (298, 145, true));
        // Near the right edge: to the left
        assert_eq!(place_sub(180, 200, (1700, 100, 1900, 400), 150, 5, 2, MON), (1522, 145, false));
        // At the very bottom: moves up until it fits
        assert_eq!(place_sub(180, 200, (100, 700, 300, 1000), 1000, 5, 2, MON).1, 880);
    }

    #[test]
    fn diagonal_toward_submenu() {
        let sub: Rc = (300, 100, 480, 300);
        // Toward the submenu corner crossing other rows: stays open
        assert!(toward((200.0, 120.0), (220.0, 140.0), sub, true));
        assert!(toward((200.0, 120.0), (240.0, 115.0), sub, true));
        // Backward or too vertical (outside the triangle): row changes
        assert!(!toward((200.0, 120.0), (190.0, 140.0), sub, true));
        assert!(!toward((200.0, 120.0), (205.0, 340.0), sub, true));
        // Submenu on the left
        let left: Rc = (20, 100, 200, 300);
        assert!(toward((260.0, 120.0), (240.0, 150.0), left, false));
        assert!(!toward((260.0, 120.0), (270.0, 150.0), left, false));
    }
}
