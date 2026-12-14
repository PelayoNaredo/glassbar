//! What the menu bar shows, on which side and in which order, plus clock, island, veil and gesture options.
//! Keys `barra_izquierda`/`barra_derecha` (comma-separated, left to right) and `barra_ocultos` (hidden).

use crate::sys;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item { App, Clock, User, Weather, Desktop, Bluetooth, Wifi, Battery, Tray, Search, Claude, Codex, Gemini, OpenCode, Scripts, Net, Sys, Keyboard, Desktops, PowerMode, NightLight, Vpn, NowPlaying, Sep1, Sep2, Spacer, Ci }

impl Item {
    pub const ALL: [Item; 27] = [Item::Scripts, Item::App, Item::Clock, Item::User, Item::Weather, Item::Desktop, Item::Bluetooth, Item::Wifi, Item::Battery, Item::Tray, Item::Search, Item::Claude, Item::Codex, Item::Gemini, Item::OpenCode, Item::Net, Item::Sys, Item::Keyboard, Item::Desktops, Item::PowerMode, Item::NightLight, Item::Vpn, Item::NowPlaying, Item::Sep1, Item::Sep2, Item::Spacer, Item::Ci];

    pub fn key(self) -> &'static str {
        match self {
            Item::App => "app", Item::Clock => "reloj", Item::User => "usuario", Item::Weather => "tiempo",
            Item::Desktop => "escritorio", Item::Bluetooth => "bluetooth", Item::Wifi => "red", Item::Battery => "bateria",
            Item::Tray => "ocultos", Item::Search => "buscar", Item::Claude => "claude",
            Item::Codex => "codex", Item::Gemini => "gemini", Item::OpenCode => "opencode",
            Item::Scripts => "scripts", Item::Net => "velocidad", Item::Sys => "cpu", Item::Keyboard => "teclado", Item::Desktops => "escritorios", Item::PowerMode => "energia", Item::NightLight => "luz", Item::Vpn => "vpn", Item::NowPlaying => "suena", Item::Sep1 => "separador1", Item::Sep2 => "separador2", Item::Spacer => "espacio", Item::Ci => "ci",
        }
    }
    fn from_key(s: &str) -> Option<Item> { Item::ALL.into_iter().find(|i| i.key().eq_ignore_ascii_case(s.trim())) }

    /// Settings label (Spanish source text, translated when drawn).
    pub fn name(self) -> &'static str {
        match self {
            Item::App => "Nombre de la app activa", Item::Clock => "Fecha y hora", Item::User => "Usuario",
            Item::Weather => "Tiempo", Item::Desktop => "Mostrar el escritorio", Item::Bluetooth => "Bluetooth",
            Item::Wifi => "Red", Item::Battery => "Batería", Item::Tray => "Iconos ocultos", Item::Search => "Buscar",
            Item::Claude => "Claude", Item::Codex => "Codex", Item::Gemini => "Gemini", Item::OpenCode => "OpenCode",
            Item::Scripts => "Scripts", Item::Net => "Velocidad de red", Item::Sys => "Procesador y memoria", Item::Keyboard => "Idioma del teclado", Item::Desktops => "Escritorio virtual", Item::PowerMode => "Modo de energía", Item::NightLight => "Luz nocturna", Item::Vpn => "VPN", Item::NowPlaying => "Ahora suena", Item::Sep1 => "Separador", Item::Sep2 => "Otro separador", Item::Spacer => "Espacio", Item::Ci => "GitHub Actions",
        }
    }
}

/// Bar sides. The center belongs to the island (music, notices, timer), so it is not offered.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Left, Right }

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Layout {
    /// Each side left to right, hidden items included (they keep their place).
    pub left: Vec<Item>,
    pub right: Vec<Item>,
    pub hidden: Vec<Item>,
}

impl Default for Layout {
    fn default() -> Self {
        use Item::*;
        Layout { left: vec![App], right: vec![Scripts, Claude, Codex, Gemini, OpenCode, NowPlaying, Net, Sys, Search, Tray, Keyboard, Desktops, Vpn, NightLight, PowerMode, Ci, Sep1, Sep2, Spacer, Battery, Wifi, Bluetooth, Desktop, Weather, User, Clock], hidden: vec![Net, Sys, Keyboard, Desktops, PowerMode, NightLight, Vpn, NowPlaying, Sep1, Sep2, Spacer, Ci] }
    }
}

impl Layout {
    /// Reads the config lists. Missing items return to their default side; duplicates and unknowns are ignored.
    pub fn parse(left: Option<&str>, right: Option<&str>, hidden: Option<&str>) -> Layout {
        let def = Layout::default();
        let list = |s: Option<&str>| -> Option<Vec<Item>> { s.map(|s| s.split(',').filter_map(Item::from_key).collect()) };
        let (l, r) = match (list(left), list(right)) {
            (None, None) => (def.left.clone(), def.right.clone()),
            (l, r) => (l.unwrap_or_default(), r.unwrap_or_default()),
        };
        let mut out = Layout { left: vec![], right: vec![], hidden: vec![] };
        for i in l { if !out.has(i) { out.left.push(i); } }
        for i in r { if !out.has(i) { out.right.push(i); } }
        // Items in no list go to their default side (end of the left, front of the right)
        for i in Item::ALL {
            if out.has(i) { continue; }
            if def.left.contains(&i) { out.left.push(i); continue; }
            // New assistants go next to the last assistant already present (otherwise to the front)
            let is_ai = |x: &Item| matches!(x, Item::Claude | Item::Codex | Item::Gemini | Item::OpenCode);
            if is_ai(&i) {
                for side in [&mut out.right, &mut out.left] {
                    if let Some(p) = side.iter().rposition(is_ai) { side.insert(p + 1, i); break; }
                }
                if out.has(i) { continue; }
            }
            out.right.insert(0, i);
        }
        // New items arrive hidden: a list saved before them (lower "vN") does not show them
        let v = hidden.map_or(0, |s| s.split(',').filter_map(|t| t.trim().strip_prefix('v')?.parse::<u8>().ok()).max().unwrap_or(0));
        out.hidden = list(hidden).unwrap_or_default();
        for (since, i) in NEW_ITEMS { if v < since && !out.hidden.contains(&i) { out.hidden.push(i); } }
        out.hidden.dedup();
        out
    }

    fn has(&self, i: Item) -> bool { self.left.contains(&i) || self.right.contains(&i) }
    pub fn side_of(&self, i: Item) -> Side { if self.left.contains(&i) { Side::Left } else { Side::Right } }
    pub fn shown(&self, i: Item) -> bool { !self.hidden.contains(&i) }
    fn list_mut(&mut self, s: Side) -> &mut Vec<Item> { match s { Side::Left => &mut self.left, Side::Right => &mut self.right } }

    /// Moves an item one slot within its side (`-1` = left).
    pub fn moved(mut self, i: Item, d: i32) -> Layout {
        let v = self.list_mut(self.side_of(i));
        if let Some(p) = v.iter().position(|x| *x == i) {
            let q = p as i32 + d;
            if q >= 0 && (q as usize) < v.len() { v.swap(p, q as usize); }
        }
        self
    }

    /// Moves it to the other side, at the end nearest the center (next to the island).
    pub fn swapped(mut self, i: Item) -> Layout {
        let from = self.side_of(i);
        self.list_mut(from).retain(|x| *x != i);
        match from { Side::Left => self.right.insert(0, i), Side::Right => self.left.push(i) }
        self
    }

    pub fn with_shown(mut self, i: Item, on: bool) -> Layout {
        self.hidden.retain(|x| *x != i);
        if !on { self.hidden.push(i); }
        self
    }

    fn join(v: &[Item]) -> String { v.iter().map(|i| i.key()).collect::<Vec<_>>().join(",") }
}

/// Items added later, hidden by default: (list version that already knows them, item).
const NEW_ITEMS: [(u8, Item); 12] = [(2, Item::Net), (2, Item::Sys), (3, Item::Keyboard), (3, Item::Desktops), (4, Item::PowerMode), (4, Item::NightLight), (4, Item::Vpn), (5, Item::NowPlaying), (6, Item::Sep1), (6, Item::Sep2), (6, Item::Spacer), (7, Item::Ci)];

static CACHE: Mutex<Option<Layout>> = Mutex::new(None);

/// Current layout (read from config.ini once; Bluetooth from its own option).
pub fn layout() -> Layout {
    let mut c = CACHE.lock().unwrap();
    let mut l = c.get_or_insert_with(|| {
        Layout::parse(sys::config_value("barra_izquierda").as_deref(), sys::config_value("barra_derecha").as_deref(), sys::config_value("barra_ocultos").as_deref())
    }).clone();
    l.hidden.retain(|i| *i != Item::Bluetooth);
    if !crate::bluetooth::bar_opt() { l.hidden.push(Item::Bluetooth); }
    l
}

/// Saves a layout and repaints the bar.
pub fn save(l: Layout) {
    let bt = l.shown(Item::Bluetooth);
    if bt != crate::bluetooth::bar_opt() { crate::bluetooth::set_bar_opt(bt); }
    if l.left == Layout::default().left && l.right == Layout::default().right {
        sys::remove_config_value("barra_izquierda");
        sys::remove_config_value("barra_derecha");
    } else {
        sys::set_config_value("barra_izquierda", &Layout::join(&l.left));
        sys::set_config_value("barra_derecha", &Layout::join(&l.right));
    }
    let hid: Vec<Item> = l.hidden.iter().copied().filter(|i| *i != Item::Bluetooth).collect();
    // "vN" marks which items the list already knows (saved even when empty so they are not hidden again)
    let j = Layout::join(&hid);
    let v = format!("v{}", NEW_ITEMS.iter().map(|x| x.0).max().unwrap_or(2));
    sys::set_config_value("barra_ocultos", &if j.is_empty() { v } else { format!("{j},{v}") });
    *CACHE.lock().unwrap() = Some(l);
    crate::repaint_bar();
}

/// Back to the default bar (everything visible and in place).
pub fn reset() { save(Layout::default().with_shown(Item::Bluetooth, true)); }

// Battery
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Bat { #[default] Icon, Both, Number }

impl Bat {
    pub const ALL: [Bat; 3] = [Bat::Icon, Bat::Both, Bat::Number];
    fn key(self) -> &'static str { match self { Bat::Icon => "icono", Bat::Both => "ambos", Bat::Number => "numero" } }
}

/// 0 = not read yet; otherwise 1 + index in `Bat::ALL`.
static BAT: AtomicU8 = AtomicU8::new(0);

pub fn battery() -> Bat {
    let v = BAT.load(Ordering::Relaxed);
    if v > 0 { return Bat::ALL[(v - 1) as usize]; }
    let b = sys::config_value("bateria_porcentaje").and_then(|s| Bat::ALL.into_iter().find(|b| b.key().eq_ignore_ascii_case(s.trim()))).unwrap_or(Bat::Icon);
    BAT.store(1 + Bat::ALL.iter().position(|x| *x == b).unwrap_or(0) as u8, Ordering::Relaxed);
    b
}

/// Bar clock: 24 h or 12 h (with a.m./p.m.)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum HourFormat { #[default] H24, H12 }
impl HourFormat { pub const ALL: [HourFormat; 2] = [HourFormat::H24, HourFormat::H12]; }

/// Which date goes before the time
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DateFormat { #[default] Full, Day, Nothing }
impl DateFormat {
    pub const ALL: [DateFormat; 3] = [DateFormat::Full, DateFormat::Day, DateFormat::Nothing];
    fn key(self) -> &'static str { match self { DateFormat::Full => "completa", DateFormat::Day => "dia", DateFormat::Nothing => "nada" } }
}

static CLOCK_FMT: AtomicU8 = AtomicU8::new(0);
static DATE_FMT: AtomicU8 = AtomicU8::new(0);

pub fn hour_format() -> HourFormat {
    let v = CLOCK_FMT.load(Ordering::Relaxed);
    if v > 0 { return HourFormat::ALL[(v - 1) as usize]; }
    let h = if sys::config_value("reloj_formato").is_some_and(|s| s.trim() == "12") { HourFormat::H12 } else { HourFormat::H24 };
    CLOCK_FMT.store(1 + h as u8, Ordering::Relaxed);
    h
}

pub fn set_hour_format(h: HourFormat) {
    CLOCK_FMT.store(1 + h as u8, Ordering::Relaxed);
    if h == HourFormat::H24 { sys::remove_config_value("reloj_formato"); } else { sys::set_config_value("reloj_formato", "12"); }
    crate::repaint_bars();
}

pub fn date_format() -> DateFormat {
    let v = DATE_FMT.load(Ordering::Relaxed);
    if v > 0 { return DateFormat::ALL[(v - 1) as usize]; }
    let f = sys::config_value("reloj_fecha").and_then(|s| DateFormat::ALL.into_iter().find(|f| f.key().eq_ignore_ascii_case(s.trim()))).unwrap_or(DateFormat::Full);
    DATE_FMT.store(1 + f as u8, Ordering::Relaxed);
    f
}

pub fn set_date_format(f: DateFormat) {
    DATE_FMT.store(1 + f as u8, Ordering::Relaxed);
    if f == DateFormat::Full { sys::remove_config_value("reloj_fecha"); } else { sys::set_config_value("reloj_fecha", f.key()); }
    crate::repaint_bars();
}

// Clock: seconds, second clock and custom pattern
/// (seconds, second clock city, custom pattern), read from config.ini once.
static CLOCK_OPTS: Mutex<Option<(bool, Option<String>, Option<String>)>> = Mutex::new(None);

fn clock_opts() -> (bool, Option<String>, Option<String>) {
    CLOCK_OPTS.lock().unwrap().get_or_insert_with(|| (
        sys::config_value("reloj_segundos").is_some_and(|s| s.trim() == "1"),
        sys::config_value("reloj_zona2").filter(|s| !s.trim().is_empty()),
        sys::config_value("reloj_patron").filter(|s| !s.trim().is_empty()),
    )).clone()
}

pub fn seconds() -> bool { clock_opts().0 }
pub fn zone2() -> Option<String> { clock_opts().1 }
pub fn pattern() -> Option<String> { clock_opts().2 }

fn save_clock_opt(k: &str, v: Option<&str>) {
    match v { Some(v) => sys::set_config_value(k, v), None => sys::remove_config_value(k) }
    *CLOCK_OPTS.lock().unwrap() = None;
    crate::repaint_bars();
}
pub fn set_seconds(on: bool) { save_clock_opt("reloj_segundos", on.then_some("1")); }
pub fn set_zone2(c: Option<&str>) { save_clock_opt("reloj_zona2", c); }
pub fn set_pattern(p: Option<&str>) { save_clock_opt("reloj_patron", p); }

/// Date and time from a custom pattern: `ddd` (weekday), `d`/`dd`, `MMM` (month), `M`/`MM`, `yy`/`yyyy`,
/// `H`/`HH` (24 h), `h`/`hh` (12 h), `mm`, `ss`, `tt` (a.m./p.m.). Anything else is copied as is.
pub fn with_pattern(p: &str, wd: usize, y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16, en: bool) -> String {
    let c: Vec<char> = p.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let ch = c[i];
        let mut n = 1;
        while i + n < c.len() && c[i + n] == ch { n += 1; }
        let h12 = if h % 12 == 0 { 12 } else { h % 12 };
        let t = match (ch, n) {
            ('d', 1) => d.to_string(), ('d', 2) => format!("{d:02}"), ('d', _) => crate::i18n::weekday_short(wd).to_string(),
            ('M', 1) => mo.to_string(), ('M', 2) => format!("{mo:02}"), ('M', _) => crate::i18n::month_short((mo as usize + 11) % 12).to_string(),
            ('y', 2) => format!("{:02}", y % 100), ('y', _) => y.to_string(),
            ('H', 1) => h.to_string(), ('H', _) => format!("{h:02}"),
            ('h', 1) => h12.to_string(), ('h', _) => format!("{h12:02}"),
            ('m', _) => format!("{mi:02}"),
            ('s', _) => format!("{s:02}"),
            ('t', _) => match (en, h >= 12) { (true, false) => "AM", (true, true) => "PM", (false, false) => "a. m.", (false, true) => "p. m." }.to_string(),
            _ => c[i..i + n].iter().collect(),
        };
        out += &t;
        i += n;
    }
    out
}

// Island: position, shape and border
/// (position 0 center / 1 left / 2 right, shape 0 pill / 1 rounded, border and glow?)
static ISLAND: Mutex<Option<(usize, usize, bool)>> = Mutex::new(None);
fn island() -> (usize, usize, bool) {
    *ISLAND.lock().unwrap().get_or_insert_with(|| {
        let n = |k: &str, max: usize| sys::config_value(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v <= max).unwrap_or(0);
        (n("isla_sitio", 2), n("isla_forma", 1), !sys::config_value("isla_borde").is_some_and(|v| v.trim() == "no"))
    })
}
pub fn island_place() -> usize { island().0 }
pub fn island_shape() -> usize { island().1 }
pub fn island_border() -> bool { island().2 }
fn save_island_opt(k: &str, v: Option<String>) { match v { Some(v) => sys::set_config_value(k, &v), None => sys::remove_config_value(k) }; *ISLAND.lock().unwrap() = None; crate::repaint_bars(); }
pub fn set_island_place(i: usize) { save_island_opt("isla_sitio", (i != 0).then(|| i.to_string())); }
pub fn set_island_shape(i: usize) { save_island_opt("isla_forma", (i != 0).then(|| i.to_string())); }
pub fn set_island_border(on: bool) { save_island_opt("isla_borde", (!on).then(|| "no".into())); }

// Veil and window title
/// Strength of the dark veil under the bar: (name, multiplier).
pub const VEILS: [(&str, f32); 4] = [("Nada", 0.0), ("Suave", 0.5), ("Normal", 1.0), ("Fuerte", 1.8)];
static VEIL_TITLE: Mutex<Option<(usize, bool)>> = Mutex::new(None);
fn veil_title() -> (usize, bool) {
    *VEIL_TITLE.lock().unwrap().get_or_insert_with(|| (
        sys::config_value("barra_velo").and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v < 4).unwrap_or(2),
        sys::config_value("barra_titulo").is_some_and(|v| v.trim() == "1"),
    ))
}
pub fn veil() -> usize { veil_title().0 }
pub fn set_veil(i: usize) { if i == 2 { sys::remove_config_value("barra_velo") } else { sys::set_config_value("barra_velo", &i.to_string()) }; *VEIL_TITLE.lock().unwrap() = None; crate::repaint_bars(); }
/// Veil color: 0 neutral (black or white per ink), 1 accent-tinted.
static VEIL_COLOR: Mutex<Option<usize>> = Mutex::new(None);
pub fn veil_color() -> usize {
    *VEIL_COLOR.lock().unwrap().get_or_insert_with(|| sys::config_value("barra_velo_color").is_some_and(|v| v.trim() == "1") as usize)
}
pub fn set_veil_color(i: usize) {
    if i == 1 { sys::set_config_value("barra_velo_color", "1") } else { sys::remove_config_value("barra_velo_color") };
    *VEIL_COLOR.lock().unwrap() = None;
    crate::repaint_bars();
}
/// Show the active window title next to the app name?
pub fn title() -> bool { veil_title().1 }
pub fn set_title(on: bool) { if on { sys::set_config_value("barra_titulo", "1") } else { sys::remove_config_value("barra_titulo") }; *VEIL_TITLE.lock().unwrap() = None; crate::repaint_bars(); }

/// What the title adds to the app name: without the trailing " - Chrome" and without repeating the name.
pub fn clean_title(title: &str, app: &str) -> Option<String> {
    let mut t = title.trim().to_string();
    let app_lower = app.to_lowercase();
    for sep in [" - ", " — ", " – ", " | "] {
        if let Some(i) = t.rfind(sep) {
            let tail = t[i + sep.len()..].to_lowercase();
            if !app_lower.is_empty() && (tail.contains(&app_lower) || app_lower.contains(&tail)) { t.truncate(i); break; }
        }
    }
    let t = t.trim();
    if t.is_empty() || t.eq_ignore_ascii_case(app) { return None; }
    // Keep it short: the bar is not a title bar
    Some(if t.chars().count() > 46 { t.chars().take(45).collect::<String>().trim_end().to_string() + "…" } else { t.to_string() })
}

// Bar gestures
/// What the mouse wheel does outside the island (on the island it is always volume).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wheel { Nothing, Volume, Brightness, Desktop }
impl Wheel { pub const ALL: [Wheel; 4] = [Wheel::Nothing, Wheel::Volume, Wheel::Brightness, Wheel::Desktop]; }

/// What a double click or middle click on an empty part of the bar does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesture { Nothing, Maximize, Desktop, Mission }
impl Gesture { pub const ALL: [Gesture; 4] = [Gesture::Nothing, Gesture::Maximize, Gesture::Desktop, Gesture::Mission]; }

const WHEEL_KEYS: [&str; 4] = ["nada", "volumen", "brillo", "escritorio"];
const GESTURE_KEYS: [&str; 4] = ["nada", "maximizar", "escritorio", "mision"];

fn chosen(k: &str, keys: &[&str]) -> usize { sys::config_value(k).and_then(|v| keys.iter().position(|c| c.eq_ignore_ascii_case(v.trim()))).unwrap_or(0) }
fn save_choice(k: &str, keys: &[&str], i: usize) { if i == 0 { sys::remove_config_value(k); } else { sys::set_config_value(k, keys[i]); } }

pub fn wheel() -> Wheel { Wheel::ALL[chosen("barra_rueda", &WHEEL_KEYS)] }
pub fn set_wheel(r: Wheel) { save_choice("barra_rueda", &WHEEL_KEYS, Wheel::ALL.iter().position(|x| *x == r).unwrap_or(0)); }
pub fn double_click() -> Gesture { Gesture::ALL[chosen("barra_doble", &GESTURE_KEYS)] }
pub fn set_double_click(g: Gesture) { save_choice("barra_doble", &GESTURE_KEYS, Gesture::ALL.iter().position(|x| *x == g).unwrap_or(0)); }
pub fn central() -> Gesture { Gesture::ALL[chosen("barra_central", &GESTURE_KEYS)] }
pub fn set_central(g: Gesture) { save_choice("barra_central", &GESTURE_KEYS, Gesture::ALL.iter().position(|x| *x == g).unwrap_or(0)); }

pub fn set_battery(b: Bat) {
    BAT.store(1 + Bat::ALL.iter().position(|x| *x == b).unwrap_or(0) as u8, Ordering::Relaxed);
    if b == Bat::Icon { sys::remove_config_value("bateria_porcentaje"); } else { sys::set_config_value("bateria_porcentaje", b.key()); }
    crate::repaint_bar();
}

// Network speed and CPU
/// Latest reading: CPU and memory (%), download and upload (bytes/s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage { pub cpu: f32, pub ram: f32, pub down: f32, pub up: f32 }

static USAGE: Mutex<Option<Usage>> = Mutex::new(None);
static USAGE_THREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Current reading, if either item is on the bar (the thread starts on the first call).
pub fn usage() -> Option<Usage> {
    let l = layout();
    if !l.shown(Item::Net) && !l.shown(Item::Sys) { return None; }
    if sys::demo() { return Some(Usage { cpu: 14.0, ram: 62.0, down: 1_840_000.0, up: 210_000.0 }); }
    if !USAGE_THREAD.swap(true, Ordering::Relaxed) { std::thread::spawn(usage_thread); }
    *USAGE.lock().unwrap()
}

/// Every 2 s while either is on the bar; repaints the bars if the displayed text changed.
fn usage_thread() {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut prev: Option<(Option<(u64, u64)>, (u64, u64), std::time::Instant)> = None;
    loop {
        let l = layout();
        // Neither on the bar: the thread ends (`usage` starts another when one comes back)
        if !l.shown(Item::Net) && !l.shown(Item::Sys) { USAGE_THREAD.store(false, Ordering::Relaxed); return; }
        let (cpu_t, net, t) = (crate::deskdata::sys_times(), crate::deskdata::net_bytes(), std::time::Instant::now());
        if let Some((c0, n0, t0)) = prev {
            let secs = t0.elapsed().as_secs_f32().max(0.2);
            let cpu = match (c0, cpu_t) { (Some((i0, a0)), Some((i1, a1))) if a1 > a0 => (1.0 - (i1 - i0) as f32 / (a1 - a0) as f32).clamp(0.0, 1.0) * 100.0, _ => 0.0 };
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            unsafe { let _ = GlobalMemoryStatusEx(&mut m); }
            let u = Usage { cpu, ram: m.dwMemoryLoad as f32, down: net.0.saturating_sub(n0.0) as f32 / secs, up: net.1.saturating_sub(n0.1) as f32 / secs };
            let prev_usage = USAGE.lock().unwrap().replace(u);
            if prev_usage.map(usage_texts) != Some(usage_texts(u)) { crate::repaint_bars(); }
        }
        prev = Some((cpu_t, net, t));
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// Short speed for the bar: "0 K", "840 K", "1,8 M" (bytes per second).
pub fn speed(bps: f32) -> String {
    if bps >= 1e6 {
        let s = if bps >= 1e8 { format!("{:.0} M", bps / 1e6) } else { format!("{:.1} M", bps / 1e6) };
        if crate::i18n::comma() { s.replace('.', ",") } else { s }
    } else { format!("{:.0} K", (bps / 1e3).floor()) }
}

/// (network, [CPU, memory]) as drawn (the numbers follow small icons, not "CPU" and "RAM").
pub fn usage_texts(u: Usage) -> (String, [String; 2]) {
    (format!("\u{2193} {}  \u{2191} {}", speed(u.down), speed(u.up)), [format!("{:.0}%", u.cpu), format!("{:.0}%", u.ram)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Item::*;

    #[test]
    fn nothing_saved_is_default() {
        assert_eq!(Layout::parse(None, None, None), Layout::default());
    }

    #[test]
    fn missing_items_return_to_their_side() {
        let l = Layout::parse(Some("reloj"), Some("claude,claude,nada,app"), Some("buscar"));
        assert_eq!(l.left[0], Clock);
        // app was on the right (kept); the rest returns to the right
        assert!(l.right.contains(&App) && l.right.contains(&Wifi) && !l.left.contains(&App));
        assert_eq!(l.left.len() + l.right.len(), Item::ALL.len());
        assert!(!l.shown(Search) && l.shown(Wifi));
    }

    #[test]
    fn new_assistants_go_next_to_claude() {
        // A bar saved before Codex, Gemini and OpenCode existed
        let l = Layout::parse(Some("app"), Some("buscar,claude,red,reloj"), None);
        let c = l.right.iter().position(|i| *i == Claude).unwrap();
        assert_eq!(&l.right[c..c + 4], &[Claude, Codex, Gemini, OpenCode]);
        assert_eq!(l.left.len() + l.right.len(), Item::ALL.len());
        // With Claude on the left, they go there too
        let l = Layout::parse(Some("app,claude"), Some("reloj"), None);
        assert_eq!(l.left, vec![App, Claude, Codex, Gemini, OpenCode]);
    }

    #[test]
    fn move_and_switch_side() {
        let l = Layout::default().moved(Clock, -1);
        assert_eq!(&l.right[l.right.len() - 2..], &[Clock, User]);
        // Does not move past the end
        let l2 = Layout::default().moved(Claude, -1);
        assert_eq!(l2.right[0], Claude);
        let l3 = Layout::default().swapped(Clock);
        assert_eq!(l3.left, vec![App, Clock]);
        let l4 = l3.swapped(App);
        assert_eq!(l4.left, vec![Clock]);
        assert_eq!(l4.right[0], App);
    }

    #[test]
    fn net_and_cpu_arrive_hidden() {
        // Bar saved before they existed: hidden, even with other hidden items
        let l = Layout::parse(None, None, Some("buscar"));
        assert!(!l.shown(Net) && !l.shown(Sys) && !l.shown(Search));
        // Saved with "v2": the list decides
        let l = Layout::parse(None, None, Some("v2"));
        assert!(l.shown(Net) && l.shown(Sys));
        let l = Layout::parse(None, None, Some("cpu,v2"));
        assert!(l.shown(Net) && !l.shown(Sys));
        assert!(!Layout::default().shown(Net));
    }

    #[test]
    fn title_without_app() {
        assert_eq!(clean_title("Bandeja de entrada - Gmail - Google Chrome", "Google Chrome").as_deref(), Some("Bandeja de entrada - Gmail"));
        assert_eq!(clean_title("main.rs — macbar — Visual Studio Code", "Visual Studio Code").as_deref(), Some("main.rs — macbar"));
        assert_eq!(clean_title("Explorador de archivos", "Explorador de archivos"), None);
        assert_eq!(clean_title("  ", "Notepad"), None);
        assert!(clean_title(&"x".repeat(80), "App").unwrap().ends_with('…'));
    }

    #[test]
    fn clock_with_pattern() {
        // Sunday 13 December 2026, 09:05:07
        assert_eq!(with_pattern("HH:mm:ss", 0, 2026, 12, 13, 9, 5, 7, false), "09:05:07");
        assert_eq!(with_pattern("d/M/yy H:mm", 0, 2026, 12, 13, 9, 5, 7, false), "13/12/26 9:05");
        assert_eq!(with_pattern("dd.MM.yyyy", 0, 2026, 1, 3, 9, 5, 7, false), "03.01.2026");
        assert_eq!(with_pattern("h:mm tt", 0, 2026, 12, 13, 21, 5, 7, true), "9:05 PM");
        assert!(with_pattern("ddd d MMM", 0, 2026, 12, 13, 9, 5, 7, false).contains(" 13 "));
    }

    #[test]
    fn short_speed() {
        assert_eq!(speed(400.0), "0 K");
        assert_eq!(speed(840_500.0), "840 K");
        assert!(speed(1_840_000.0).starts_with("1") && speed(1_840_000.0).ends_with(" M"));
        assert_eq!(speed(250_000_000.0), "250 M");
    }

    #[test]
    fn hide_and_show() {
        let l = Layout::default().with_shown(User, false);
        assert!(!l.shown(User));
        assert!(l.with_shown(User, true).shown(User));
    }
}
