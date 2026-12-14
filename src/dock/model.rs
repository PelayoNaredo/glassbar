//! Pure Dock logic, no Windows: pins and dock.ini, window-to-app matching, clicks, icon layout and
//! magnification, drag-and-drop, taskbar pin order and per-app badges. All tested.


/// What a pinned icon opens: a file (`.lnk` shortcut or `.exe`) or an app by its AUMID (Store apps and
/// desktop apps registered in Start).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target { Path(String), App(String) }

impl Target {
    /// Stable key (for ordering, caches and avoiding duplicate pins).
    pub fn key(&self) -> String {
        match self { Target::Path(p) => format!("p:{}", norm(p)), Target::App(a) => format!("a:{}", norm(a)) }
    }
    /// How it's stored in dock.ini.
    pub fn to_ini(&self) -> String {
        match self { Target::Path(p) => format!("ruta|{p}"), Target::App(a) => format!("app|{a}") }
    }
    pub fn from_ini(s: &str) -> Option<Self> {
        let (k, v) = s.split_once('|')?;
        let v = v.trim();
        if v.is_empty() || v.contains('\n') { return None; }
        match k.trim() { "ruta" => Some(Target::Path(v.to_string())), "app" => Some(Target::App(v.to_string())), _ => None }
    }
    /// Shell parsing name (for its icon, its name and opening it).
    pub fn parsing(&self) -> String {
        match self { Target::Path(p) => p.clone(), Target::App(a) => format!("shell:AppsFolder\\{a}") }
    }
}

/// Manual separators and spacers are stored as pins with these names (plus a number for a unique key).
/// Some(true) separator, Some(false) spacer.
pub(crate) fn deco(t: &Target) -> Option<bool> {
    let Target::Path(p) = t else { return None };
    if p.starts_with("::separador:") { Some(true) } else if p.starts_with("::espacio:") { Some(false) } else { None }
}

/// Lowercase, trimmed, with Windows backslashes: how paths and ids are compared.
pub(crate) fn norm(s: &str) -> String { s.trim().to_lowercase().replace('/', "\\") }

/// Icon side (DIP) for each size: small, medium, large.
pub(crate) const SIZES: [f32; 3] = [40.0, 48.0, 58.0];
const SIZE_KEYS: [&str; 3] = ["pequeno", "mediano", "grande"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Opts {
    /// The whole Dock (off by default so updating doesn't change anyone's desktop)
    pub on: bool,
    /// Hide the Windows taskbar while the Dock is on (off by default)
    pub hide_taskbar: bool,
    /// Magnify on hover (never with reduced motion)
    pub magnify: bool,
    /// Autohide: only shows when the mouse reaches the bottom edge
    pub autohide: bool,
    /// Icon size (index into `SIZES`)
    pub size: u8,
    /// Open apps that aren't pinned (after a separator)
    pub running: bool,
    /// Recycle bin at the end
    pub trash: bool,
    /// Transparent style: no glass plate, icons over the desktop with a faint shadow
    pub clear: bool,
    /// Screen edge: bottom (default), left or right
    pub edge: Edge,
    /// How much the hovered icon grows (index into `MAG_SIZES`)
    pub mag_size: u8,
    /// Dot under open apps
    pub dots: bool,
    /// Apps bounce while launching
    pub bounce: bool,
    /// Position along the edge: 0 center (default), 1 start, 2 end
    pub align: u8,
    /// Smart hide: moves away only when a window touches it
    pub smart: bool,
    /// One icon per app (default) or one per window for unpinned open apps
    pub group: bool,
    /// Recently closed apps section (after the open ones)
    pub recent: bool,
    /// Win+Alt+1…9 opens or focuses the app at that Dock position
    pub winkeys: bool,
    /// Manual icon side (DIP, 0 = from `size`): changed by dragging a separator
    pub px: u8,
    /// Launchpad icon (all apps) at the start
    pub launchpad: bool,
    /// Minimize effect: none (default), scale or genie toward its icon
    pub minfx: MinFx,
}

/// Minimize-to-Dock effect (like macOS "Minimize windows using").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum MinFx { #[default] None, Scale, Genie }

impl MinFx {
    /// In Settings order: none, scale, genie
    pub const ALL: [MinFx; 3] = [MinFx::None, MinFx::Scale, MinFx::Genie];
    pub fn key(self) -> &'static str { match self { MinFx::None => "ninguno", MinFx::Scale => "escala", MinFx::Genie => "genio" } }
}

/// Alignment keys in dock.ini
pub(crate) const ALIGN_KEYS: [&str; 3] = ["centro", "inicio", "fin"];
/// Icon sides selectable by dragging (DIP)
pub(crate) const PX_RANGE: (u8, u8) = (28, 80);

/// How much the hovered icon grows: little, medium (the usual) or a lot
pub(crate) const MAG_SIZES: [f32; 3] = [0.25, 0.40, 0.65];
const MAG_KEYS: [&str; 3] = ["poca", "media", "mucha"];

/// Dock screen edge (like macOS "Position on screen").
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Edge { Left, #[default] Bottom, Right }

impl Edge {
    /// In Settings order (macOS order): left, bottom, right
    pub const ALL: [Edge; 3] = [Edge::Left, Edge::Bottom, Edge::Right];
    pub fn key(self) -> &'static str { match self { Edge::Left => "izquierda", Edge::Bottom => "abajo", Edge::Right => "derecha" } }
    pub fn vertical(self) -> bool { self != Edge::Bottom }
}

/// Maps Dock coordinates to window coordinates (DIP). The Dock is always laid out as if at the bottom
/// (x along the row, y toward the screen edge) and rotated here, so magnify, bounce, drag and hide
/// work the same on all three edges. `w` is the window width.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct View { pub edge: Edge, pub w: f32 }

impl View {
    /// Dock coordinates to window.
    pub fn pt(self, x: f32, y: f32) -> (f32, f32) {
        match self.edge { Edge::Bottom => (x, y), Edge::Left => (self.w - y, x), Edge::Right => (y, x) }
    }
    /// Window to Dock coordinates.
    pub fn back(self, x: f32, y: f32) -> (f32, f32) {
        match self.edge { Edge::Bottom => (x, y), Edge::Left => (y, self.w - x), Edge::Right => (y, x) }
    }
    /// A Dock rect (left, top, right, bottom) in window coordinates.
    pub fn rect(self, r: [f32; 4]) -> [f32; 4] {
        let (a, b) = (self.pt(r[0], r[1]), self.pt(r[2], r[3]));
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }
}

/// Window card position with a side Dock: next to the icon (x is the card edge facing the Dock),
/// vertically centered, kept inside the work area.
pub(crate) fn place_card_side(ax: i32, ay: i32, w: i32, h: i32, work: (i32, i32, i32, i32), margin: i32, left: bool) -> (i32, i32) {
    let (l, t, r, b) = work;
    let x = if left { ax } else { ax - w };
    let x = x.clamp(l + margin, (r - margin - w).max(l + margin));
    let y = (ay - h / 2).clamp(t + margin, (b - margin - h).max(t + margin));
    (x, y)
}

impl Default for Opts {
    fn default() -> Self { Opts { on: false, hide_taskbar: false, magnify: true, autohide: false, size: 1, running: true, trash: true, clear: false, edge: Edge::Bottom, mag_size: 1, dots: true, bounce: true, align: 0, smart: false, group: true, recent: false, winkeys: false, px: 0, launchpad: true, minfx: MinFx::None } }
}

impl Opts {
    /// Ever hides? (autohide or smart hide: reserves no screen space)
    pub fn hides(&self) -> bool { self.autohide || self.smart }
    pub fn icon(&self) -> f32 {
        if self.px >= PX_RANGE.0 { return self.px.min(PX_RANGE.1) as f32; }
        SIZES[(self.size as usize).min(SIZES.len() - 1)]
    }
}

fn yes(v: &str) -> Option<bool> {
    match v.trim().to_lowercase().as_str() { "1" | "si" | "sí" | "true" | "on" => Some(true), "0" | "no" | "false" | "off" => Some(false), _ => None }
}

/// Reads dock.ini: options and pins. Pins are None if never saved (then the taskbar's are used); a
/// saved empty list is respected (the user unpinned everything).
pub(crate) fn parse(txt: &str) -> (Opts, Option<Vec<Target>>) {
    let mut o = Opts::default();
    let mut pins = Vec::new();
    let mut saved = false;
    // A dock.ini saved with a BOM (some editors do) used to lose its first line
    for l in txt.trim_start_matches('\u{feff}').lines() {
        let l = l.trim();
        if l.is_empty() || l.starts_with(';') || l.starts_with('#') { continue; }
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "activado" => if let Some(b) = yes(v) { o.on = b },
            "ocultar_barra_windows" => if let Some(b) = yes(v) { o.hide_taskbar = b },
            "ampliacion" => if let Some(b) = yes(v) { o.magnify = b },
            "ocultar_solo" => if let Some(b) = yes(v) { o.autohide = b },
            "abiertas" => if let Some(b) = yes(v) { o.running = b },
            "papelera" => if let Some(b) = yes(v) { o.trash = b },
            "estilo" => match v.to_lowercase().as_str() { "cristal" => o.clear = false, "transparente" => o.clear = true, _ => {} },
            "ampliacion_tamano" => if let Some(i) = MAG_KEYS.iter().position(|s| *s == v.to_lowercase()) { o.mag_size = i as u8 },
            "indicadores" => if let Some(b) = yes(v) { o.dots = b },
            "rebote_al_abrir" => if let Some(b) = yes(v) { o.bounce = b },
            "posicion" => if let Some(e) = Edge::ALL.into_iter().find(|e| e.key() == v.to_lowercase()) { o.edge = e },
            "tamano" => if let Some(i) = SIZE_KEYS.iter().position(|s| *s == v.to_lowercase()) { o.size = i as u8 },
            "alineacion" => if let Some(i) = ALIGN_KEYS.iter().position(|s| *s == v.to_lowercase()) { o.align = i as u8 },
            "apartarse" => if let Some(b) = yes(v) { o.smart = b },
            "agrupar" => if let Some(b) = yes(v) { o.group = b },
            "recientes" => if let Some(b) = yes(v) { o.recent = b },
            "atajos_numero" => if let Some(b) = yes(v) { o.winkeys = b },
            "tamano_px" => if let Ok(n) = v.parse::<u8>() { o.px = if n >= PX_RANGE.0 { n.min(PX_RANGE.1) } else { 0 } },
            "launchpad" => if let Some(b) = yes(v) { o.launchpad = b },
            "efecto_minimizar" => if let Some(f) = MinFx::ALL.into_iter().find(|f| f.key() == v.to_lowercase()) { o.minfx = f },
            "anclas" => saved = yes(v).unwrap_or(false) || saved,
            "anclada" => if let Some(t) = Target::from_ini(v) {
                if !pins.iter().any(|p: &Target| p.key() == t.key()) { pins.push(t); }
            },
            _ => {}
        }
    }
    (o, (saved || !pins.is_empty()).then_some(pins))
}

/// Writes dock.ini (pins only once decided).
pub(crate) fn write(o: &Opts, pins: Option<&[Target]>) -> String {
    let b = |v: bool| if v { "1" } else { "0" };
    let mut s = String::from("; Dock de Glassbar (se cambia desde Configuración > Dock)\n");
    s += &format!("activado = {}\nocultar_barra_windows = {}\nampliacion = {}\nocultar_solo = {}\n", b(o.on), b(o.hide_taskbar), b(o.magnify), b(o.autohide));
    s += &format!("tamano = {}\nabiertas = {}\npapelera = {}\nestilo = {}\n", SIZE_KEYS[(o.size as usize).min(2)], b(o.running), b(o.trash), if o.clear { "transparente" } else { "cristal" });
    s += &format!("posicion = {}\nampliacion_tamano = {}\nindicadores = {}\nrebote_al_abrir = {}\n", o.edge.key(), MAG_KEYS[(o.mag_size as usize).min(2)], b(o.dots), b(o.bounce));
    s += &format!("alineacion = {}\napartarse = {}\nagrupar = {}\nrecientes = {}\natajos_numero = {}\ntamano_px = {}\n", ALIGN_KEYS[(o.align as usize).min(2)], b(o.smart), b(o.group), b(o.recent), b(o.winkeys), o.px);
    s += &format!("launchpad = {}\n", b(o.launchpad));
    s += &format!("efecto_minimizar = {}\n", o.minfx.key());
    if let Some(p) = pins {
        s += "anclas = 1\n";
        for t in p { s += &format!("anclada = {}\n", t.to_ini()); }
    }
    s
}

/// How an app is recognized: its exe and/or AUMID (already normalized).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ident { pub exe: Option<String>, pub aumid: Option<String> }

/// An app window (as in Alt+Tab), in Z order (topmost first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Win { pub hwnd: isize, pub exe: String, pub aumid: Option<String>, pub title: String, pub min: bool }

fn file_of(p: &str) -> &str { p.rsplit('\\').next().unwrap_or(p) }

/// Does this window belong to that app? Like the taskbar: AUMID wins if both have one, else the exe
/// path (and with no AUMID anywhere, the exe file name, for shortcuts to another copy).
pub(crate) fn matches(a: &Ident, w: &Win) -> bool {
    if let (Some(x), Some(y)) = (&a.aumid, &w.aumid) { return x == y; }
    let Some(exe) = &a.exe else { return false };
    if exe.is_empty() || w.exe.is_empty() { return false; }
    if *exe == w.exe { return true; }
    a.aumid.is_none() && w.aumid.is_none() && file_of(exe) == file_of(&w.exe)
}

/// Group of a window that matches no pinned app (its key equals the one it would have if pinned).
pub(crate) fn group_key(w: &Win) -> String {
    match &w.aumid { Some(a) => format!("a:{a}"), None => format!("p:{}", w.exe) }
}

/// Splits windows: each pinned app's (in Z order) and the rest grouped by app, ordered by `seen`
/// (previously seen keys, so they don't jump around), then new ones.
pub(crate) fn assign(pins: &[Ident], wins: &[Win], seen: &[String]) -> (Vec<Vec<usize>>, Vec<(String, Vec<usize>)>) {
    let mut mine = vec![Vec::new(); pins.len()];
    let mut others: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, w) in wins.iter().enumerate() {
        if let Some(p) = pins.iter().position(|a| matches(a, w)) { mine[p].push(i); continue; }
        let k = group_key(w);
        match others.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(i), None => others.push((k, vec![i])) }
    }
    others.sort_by_key(|g| seen.iter().position(|s| *s == g.0).unwrap_or(usize::MAX));
    (mine, others)
}

/// What a click on an icon does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Click { Launch, Activate(isize), Minimize(isize) }

/// App windows (hwnd, minimized) in Z order and the foreground one. None: launch. One: bring to front,
/// or minimize if already there. Several: if one is in front, the bottom one (so clicks cycle); else
/// the most recent.
pub(crate) fn click(wins: &[(isize, bool)], fg: isize) -> Click {
    let Some(&(top, _)) = wins.first() else { return Click::Launch };
    let front = wins.iter().any(|(h, m)| *h == fg && !*m);
    if wins.len() == 1 { return if front { Click::Minimize(top) } else { Click::Activate(top) }; }
    if front { return Click::Activate(wins[wins.len() - 1].0); }
    Click::Activate(wins.iter().find(|(_, m)| !*m).map(|w| w.0).unwrap_or(top))
}

/// After launching from the Dock, another click while starting doesn't relaunch (like macOS): Windows
/// double-click habits spawned two copies. After this long (s) it's allowed again.
pub(crate) const RELAUNCH_GUARD: f32 = 4.0;

/// Can it launch again? `since`: seconds since launched from the Dock (None if not starting).
pub(crate) fn relaunch_ok(since: Option<f32>) -> bool { since.is_none_or(|s| !(0.0..RELAUNCH_GUARD).contains(&s)) }

/// Dock measurements for an icon side (DIP).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub icon: f32,
    /// Gap between icons
    pub gap: f32,
    /// Inner horizontal padding
    pub pad: f32,
    /// Inner vertical padding
    pub pad_y: f32,
    /// Separator width (with its gaps)
    pub sep: f32,
    /// Glass plate height and corner radius
    pub h: f32,
    pub radius: f32,
}

impl Metrics {
    /// macOS 26 (Tahoe) Dock metrics: at 48 this gives 6 gaps, 9 padding, a 66 plate and corners concentric
    /// with the icon's (22.5 % of its side plus the padding: 20), per Liquid Glass.
    pub fn of(icon: f32) -> Self {
        let gap = (icon * 0.125).round();
        let pad_y = (icon * 0.19).round();
        let h = icon + 2.0 * pad_y;
        Metrics { icon, gap, pad: (pad_y - gap / 2.0).max(2.0), pad_y, sep: gap * 2.0 + 1.0, h, radius: (icon * 0.225 + pad_y).round() }
    }
}

/// A row slot: icon or separator, with its appear progress (0..1; grows in, shrinks out).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Slot { Icon(f32), Sep(f32) }

/// Resting slots: (left, width) from 0, and total width. An icon takes its side plus a gap (half on
/// each side); a separator, its width.
pub(crate) fn rest(slots: &[Slot], m: &Metrics) -> (Vec<(f32, f32)>, f32) {
    let mut x = 0.0;
    let mut out = Vec::with_capacity(slots.len());
    for s in slots {
        let w = match *s { Slot::Icon(a) => (m.icon + m.gap) * a.clamp(0.0, 1.0), Slot::Sep(a) => m.sep * a.clamp(0.0, 1.0) };
        out.push((x, w));
        x += w;
    }
    (out, x)
}

/// Smallest icon side when shrinking the Dock to fit the screen (DIP).
pub(crate) const FIT_MIN: f32 = 24.0;

/// Icon side so the plate fits in `avail` DIP: the chosen one if it fits, else smaller (like macOS);
/// otherwise edge icons fell off screen. Follows slot appear progress so it shrinks smoothly.
pub(crate) fn fit_icon(want: f32, slots: &[Slot], avail: f32) -> f32 {
    let width = |icon: f32| { let m = Metrics::of(icon); rest(slots, &m).1 + 2.0 * m.pad };
    let w0 = width(want);
    if w0 <= avail || want <= FIT_MIN { return want; }
    // Largest size (in quarter DIP) that fits. Start from the ratio and adjust for rounding; width never
    // shrinks as the icon grows, so the result doesn't jump up when another app arrives
    let mut icon = ((want * avail / w0).clamp(FIT_MIN, want) * 4.0).floor() / 4.0;
    while icon + 0.25 <= want && width(icon + 0.25) <= avail { icon += 0.25; }
    while icon > FIT_MIN && width(icon) > avail { icon = (icon - 0.25).max(FIT_MIN); }
    icon
}

/// Magnification bell: 1 at the mouse, 0 at `reach` and beyond. Gaussian `exp(-k·d²)` with k = 4 (as
/// in macOS Dock recreations), rescaled to hit 0 exactly at `reach`, with zero slope at the center.
pub(crate) fn bell(d: f32) -> f32 {
    const K: f32 = 4.0;
    if d >= 1.0 { return 0.0; }
    let floor = (-K).exp();
    (((-K * d * d).exp() - floor) / (1.0 - floor)).max(0.0)
}

/// Damped spring (position, velocity) with Apple-style parameters: `response`, the undamped period
/// in seconds, and `damping`, the damping ratio (1 = critical, no bounce; below overshoots slightly).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spring { pub x: f32, pub v: f32 }

impl Spring {
    pub fn at(x: f32) -> Self { Spring { x, v: 0.0 } }
    /// Advances `dt` seconds toward `target`. false once at rest on it (then snaps exactly).
    /// Uses the exact damped-oscillator solution (not stepping): same result at 60, 120 or 144 Hz, and
    /// retargeting mid-way keeps position and velocity.
    pub fn step(&mut self, target: f32, dt: f32, response: f32, damping: f32) -> bool {
        if dt <= 0.0 { return self.x != target || self.v != 0.0; }
        let w = std::f64::consts::TAU / response.max(0.01) as f64;
        let z = damping.max(0.0) as f64;
        let (d0, v0, t) = ((self.x - target) as f64, self.v as f64, dt as f64);
        let (d, v) = if (z - 1.0).abs() < 1e-4 {
            // Critical: (A + B·t)·e^(−ω·t)
            let (a, b) = (d0, v0 + w * d0);
            let e = (-w * t).exp();
            ((a + b * t) * e, (b - w * (a + b * t)) * e)
        } else if z < 1.0 {
            // Underdamped: oscillates slightly around the target
            let wd = w * (1.0 - z * z).sqrt();
            let (a, b) = (d0, (v0 + z * w * d0) / wd);
            let e = (-z * w * t).exp();
            let (c, s) = ((wd * t).cos(), (wd * t).sin());
            ((a * c + b * s) * e, ((-z * w) * (a * c + b * s) + (-a * wd * s + b * wd * c)) * e)
        } else {
            // Overdamped: two exponential decays
            let q = (z * z - 1.0).sqrt();
            let (r1, r2) = (-w * (z - q), -w * (z + q));
            let c2 = (v0 - r1 * d0) / (r2 - r1);
            let c1 = d0 - c2;
            let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };
        self.x = target + d as f32;
        self.v = v as f32;
        if !self.x.is_finite() || !self.v.is_finite() { self.x = target; self.v = 0.0; return false; }
        if (target - self.x).abs() < 0.002 && self.v.abs() < 0.02 { self.x = target; self.v = 0.0; return false; }
        true
    }
}

/// First-order approach (for opacities and highlights): no value jump on retarget and frame-rate
/// independent (`tau`, the time constant, in s).
pub(crate) fn approach(x: &mut f32, to: f32, dt: f32, tau: f32) -> bool {
    if (to - *x).abs() < 0.004 { *x = to; return false; }
    *x += (to - *x) * (1.0 - (-dt.max(0.0) / tau.max(1e-4)).exp());
    true
}

/// (period in s, damping ratio). Mostly critical: arrive without overshoot. Things that move together
/// share one (the card and its thumbnails, so they stay attached).
pub(crate) mod springs {
    /// Magnify on mouse enter and, slower, on leave
    pub const MAG_IN: (f32, f32) = (0.30, 1.0);
    pub const MAG_OUT: (f32, f32) = (0.70, 1.0);
    /// An icon arriving or leaving (its gap and size together)
    pub const APPEAR: (f32, f32) = (0.38, 1.0);
    /// Drag-to-reorder gaps, the lifted icon and the one landing back
    pub const GAP: (f32, f32) = (0.28, 1.0);
    pub const LIFT: (f32, f32) = (0.22, 1.0);
    pub const LAND: (f32, f32) = (0.32, 1.0);
    /// Name tooltip moving between icons
    pub const TIP: (f32, f32) = (0.20, 1.0);
    /// Red badge appearing (a touch of bounce, like iOS) and leaving (none)
    pub const BADGE_IN: (f32, f32) = (0.34, 0.72);
    pub const BADGE_OUT: (f32, f32) = (0.22, 1.0);
    /// Files dropped on an icon: one pulse
    pub const BUMP: (f32, f32) = (0.34, 1.0);
    /// Autohide slide (can reverse mid-way)
    pub const SLIDE: (f32, f32) = (0.42, 1.0);
    /// Preview card (position and size) and its thumbnails: the same, so they move together
    pub const CARD: (f32, f32) = (0.34, 0.90);
}

/// Per-frame time step from the frame's presentation time: exact multiples of the refresh period (no
/// timer jitter), capped at `MAX_DT` (late frames slow down instead of jumping), one period after idle.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameClock { last: Option<f64>, pub period: f64 }

pub(crate) const MAX_DT: f64 = 0.05;
const IDLE_GAP: f64 = 0.25;

impl FrameClock {
    pub fn new(period: f64) -> Self { FrameClock { last: None, period } }
    /// `now`: time (s) at which the frame will be shown.
    pub fn tick(&mut self, now: f64) -> f32 {
        let p = self.period.clamp(1.0 / 500.0, 0.1);
        let dt = match self.last {
            Some(l) if now > l && now - l < IDLE_GAP => (((now - l) / p).round().max(1.0) * p).min(MAX_DT),
            Some(l) if now <= l => p,
            _ => p,
        };
        self.last = Some(now);
        dt as f32
    }
    /// Stopped (nothing moving): the next frame restarts with one period.
    pub fn rest(&mut self) { self.last = None; }
}

/// Refreshes per painted frame: up to ~60 fps (at 240 Hz, one in four, so frames last equally; +1 Hz
/// so 59.94/119.88 count as whole).
pub(crate) fn frame_divisor(hz: f64) -> u32 { (((hz + 1.0) / 60.0).floor() as u32).max(1) }

/// App name tooltip: appears in place, slides between icons (cross-fading the name while the width
/// changes) and fades out where it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tip {
    pub x: Spring,
    pub y: Spring,
    pub alpha: f32,
    /// Incoming and outgoing name (with the blend between them, 0..1)
    pub now: String,
    pub was: Option<String>,
    pub mix: f32,
}

impl Tip {
    /// `to`: name and position (center x, bottom edge) of the hovered icon, if shown. true while moving.
    pub fn update(&mut self, to: Option<(&str, f32, f32)>, dt: f32, reduced: bool) -> bool {
        let mut moving = false;
        match to {
            Some((text, x, y)) => {
                if self.alpha < 0.05 || reduced {
                    // From nothing: appear in place, not from the last position
                    self.x = Spring::at(x); self.y = Spring::at(y);
                    if self.now != text { self.now = text.to_string(); }
                    self.was = None; self.mix = 1.0;
                } else {
                    if self.now != text {
                        // The more visible one becomes the outgoing one
                        if self.mix >= 0.5 || self.was.is_none() { self.was = Some(std::mem::take(&mut self.now)); self.mix = 0.0; }
                        self.now = text.to_string();
                        if self.was.as_deref() == Some(text) { self.was = None; self.mix = 1.0; }
                    }
                    moving |= self.x.step(x, dt, springs::TIP.0, springs::TIP.1);
                    moving |= self.y.step(y, dt, springs::TIP.0, springs::TIP.1);
                }
                moving |= approach(&mut self.alpha, 1.0, dt, 0.06);
            }
            None => { moving |= approach(&mut self.alpha, 0.0, dt, 0.08); }
        }
        if self.was.is_some() {
            if reduced { self.mix = 1.0; }
            moving |= approach(&mut self.mix, 1.0, dt, 0.045);
            if self.mix >= 1.0 { self.was = None; }
        }
        moving
    }
}

/// Smoothstep (0..1 → 0..1, zero slope at both ends).
pub(crate) fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

/// Thumbnail box (left, top, width) relative to the card's bottom-center (DIP). The card grows up and
/// sideways from its icon, so with the card's spring a thumbnail that stays put sticks to its edge.
pub(crate) fn tile_anchor(t: &CardTile, l: &CardLayout) -> (f32, f32, f32) { (t.plate[0] - l.w / 2.0, t.plate[1] - l.h, t.plate[2] - t.plate[0]) }

/// Thumbnail `t` moved to box (x, y, w): all its parts move and scale with it.
pub(crate) fn tile_at(t: &CardTile, x: f32, y: f32, w: f32) -> CardTile {
    let k = w / (t.plate[2] - t.plate[0]).max(1.0);
    let f = |r: [f32; 4]| [x + (r[0] - t.plate[0]) * k, y + (r[1] - t.plate[1]) * k, x + (r[2] - t.plate[0]) * k, y + (r[3] - t.plate[1]) * k];
    CardTile { plate: f(t.plate), title: f(t.title), close: f(t.close), thumb: f(t.thumb) }
}

/// The same box shrunk by `k` around its center (`aspect`: box height / width).
pub(crate) fn tile_scaled(at: (f32, f32, f32), aspect: f32, k: f32) -> (f32, f32, f32) {
    let (x, y, w) = at;
    let w2 = w * k;
    (x + (w - w2) / 2.0, y + w * aspect * (1.0 - k) / 2.0, w2)
}

/// Thumbnail motion: its box on springs (the card's), its opacity and the remaining wait before it
/// enters (the open stagger).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileMove { pub x: Spring, pub y: Spring, pub w: Spring, pub alpha: f32, pub wait: f32 }

/// Thumbnails enter from slightly smaller.
pub(crate) const TILE_FROM: f32 = 0.94;
/// Stagger between entering thumbnails (s).
pub(crate) const TILE_STAGGER: f32 = 0.022;

impl TileMove {
    /// Starts at `at` (shrunk to `from`), invisible, and enters after `wait` seconds.
    pub fn new(at: (f32, f32, f32), aspect: f32, from: f32, wait: f32) -> Self {
        let (x, y, w) = tile_scaled(at, aspect, from);
        TileMove { x: Spring::at(x), y: Spring::at(y), w: Spring::at(w), alpha: 0.0, wait }
    }
    pub fn at(&self) -> (f32, f32, f32) { (self.x.x, self.y.x, self.w.x) }
    /// Toward box `to`, appearing (`show`) or fading out. true while moving.
    pub fn step(&mut self, to: (f32, f32, f32), show: bool, dt: f32, reduced: bool) -> bool {
        let mut moving = false;
        if reduced {
            (self.x, self.y, self.w) = (Spring::at(to.0), Spring::at(to.1), Spring::at(to.2));
            self.wait = 0.0;
        } else {
            moving |= self.x.step(to.0, dt, springs::CARD.0, springs::CARD.1);
            moving |= self.y.step(to.1, dt, springs::CARD.0, springs::CARD.1);
            moving |= self.w.step(to.2, dt, springs::CARD.0, springs::CARD.1);
        }
        if show && self.wait > 0.0 {
            // The leftover of the frame where the wait ends already counts toward entering
            let left = dt - self.wait;
            self.wait = (self.wait - dt).max(0.0);
            if left > 0.0 { approach(&mut self.alpha, 1.0, left, 0.055); }
            return true;
        }
        moving |= approach(&mut self.alpha, if show { 1.0 } else { 0.0 }, dt, if show { 0.055 } else { 0.05 });
        moving
    }
}

/// Gaps at each drop position (0..1 each): opens `to`'s and closes the rest, each from its current
/// state (sweeping over several positions doesn't jump).
pub(crate) fn step_gaps(gaps: &mut Vec<Spring>, n: usize, to: usize, dt: f32, reduced: bool) -> bool {
    gaps.resize(n, Spring::at(0.0));
    let mut moving = false;
    for (k, g) in gaps.iter_mut().enumerate() {
        let t = if k == to { 1.0 } else { 0.0 };
        if reduced { *g = Spring::at(t); } else { moving |= g.step(t, dt, springs::GAP.0, springs::GAP.1); }
    }
    moving
}

/// Icon bounces: on launch (low and continuous while starting) or on attention requests (higher).
/// Times in seconds of an own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hops { pub attention: bool, pub t0: f32, pub until: f32 }

/// Launch: half an icon high (as in macOS Dock recreations), one hop every 0.62 s, until its window
/// appears or 10 s at most.
pub(crate) const LAUNCH_HOP: (f32, f32) = (0.62, 0.5);
const LAUNCH_MAX: f32 = 10.0;
/// Attention: a subtle hop (a third of an icon) and at most 3 (~2 s); the app's dot marks it after.
/// macOS's (full icon, endless) felt excessive.
pub(crate) const ATTENTION_HOP: (f32, f32) = (0.70, 0.30);
pub(crate) const ATTENTION_MAX: u32 = 3;
/// A flashing window notifies repeatedly (~1/s, endlessly with "until answered"). It's the same call
/// until this many seconds pass without notices, so it hops once per call.
pub(crate) const CALL_QUIET: f32 = 6.0;

/// Does a new call start (and the icon hop)? `since`: seconds since that app's last notice (None if
/// none, or it was answered since).
pub(crate) fn new_call(since: Option<f32>) -> bool { since.is_none_or(|s| s >= CALL_QUIET) }

impl Hops {
    pub fn launch(now: f32) -> Self { Hops { attention: false, t0: now, until: now + (LAUNCH_MAX / LAUNCH_HOP.0).ceil() * LAUNCH_HOP.0 } }
    pub fn attention(now: f32) -> Self { Hops { attention: true, t0: now, until: now + ATTENTION_MAX as f32 * ATTENTION_HOP.0 } }
    fn shape(&self) -> (f32, f32) { if self.attention { ATTENTION_HOP } else { LAUNCH_HOP } }
    /// No more hopping needed (window appeared, attention given): finish the current hop, not mid-air.
    pub fn land(&mut self, now: f32) {
        let p = self.shape().0;
        let end = self.t0 + ((now - self.t0).max(0.0) / p).ceil() * p;
        self.until = self.until.min(end.max(self.t0));
    }
    /// Hop height (in icon sides) at `now`, or None when done. Each hop is a parabola, like gravity,
    /// touching the ground for an instant between hops.
    pub fn height(&self, now: f32) -> Option<f32> {
        if now >= self.until { return None; }
        let (p, hgt) = self.shape();
        let f = ((now - self.t0).max(0.0) / p).fract();
        Some(4.0 * f * (1.0 - f) * hgt)
    }
}

/// Autohide slide curve: cubic ease-in-out, like the macOS Dock.
pub(crate) fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Magnification: each icon grows by mouse proximity (`amount` = extra size at center, 0.5 = 50 %;
/// `reach` in DIP) and neighbours move apart, keeping the point under the mouse fixed.
/// Returns (left, width, scale) per slot.
pub(crate) fn magnify(rest: &[(f32, f32)], icons: &[bool], mx: Option<f32>, amount: f32, reach: f32) -> Vec<(f32, f32, f32)> {
    let Some(mx) = mx.filter(|_| amount > 0.0005 && reach > 1.0) else { return rest.iter().map(|&(l, w)| (l, w, 1.0)).collect() };
    let k: Vec<f32> = rest.iter().zip(icons).map(|(&(l, w), &ic)| if ic && w > 0.0 { 1.0 + amount * bell(((l + w / 2.0) - mx).abs() / reach) } else { 1.0 }).collect();
    // Growth before the mouse (including the part of its own slot left of it)
    let mut grow_left = 0.0;
    for (i, &(l, w)) in rest.iter().enumerate() {
        let g = w * (k[i] - 1.0);
        if l + w <= mx { grow_left += g; } else if l < mx && w > 0.0 { grow_left += g * ((mx - l) / w); }
    }
    let mut x = rest.first().map(|r| r.0).unwrap_or(0.0) - grow_left;
    rest.iter().zip(&k).map(|(&(_, w), &kk)| { let o = (x, w * kk, kk); x += w * kk; o }).collect()
}

/// Drop index for a dragged icon: how many centers (of the others, in order) lie to the left.
pub(crate) fn drop_index(centers: &[f32], x: f32) -> usize { centers.iter().filter(|c| **c < x).count() }

/// A list index after inserting at `at` (later items shift by one).
pub(crate) fn after_insert(v: Option<usize>, at: usize) -> Option<usize> { v.map(|x| if x >= at { x + 1 } else { x }) }

/// A list index after removing item `i` (None if it was that one).
pub(crate) fn after_remove(v: Option<usize>, i: usize) -> Option<usize> {
    match v { Some(x) if x == i => None, Some(x) if x > i => Some(x - 1), o => o }
}

/// Moves item `from` so it ends up at `to` (counted without it).
pub(crate) fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() { return; }
    let it = v.remove(from);
    let to = to.min(v.len());
    v.insert(to, it);
}

/// Position of `s` (UTF-16LE, ASCII case-insensitive) in `blob`.
pub(crate) fn utf16_find(blob: &[u8], s: &str) -> Option<usize> {
    let pat: Vec<u16> = s.encode_utf16().map(|c| if c < 128 { (c as u8).to_ascii_lowercase() as u16 } else { c }).collect();
    if pat.is_empty() || blob.len() < pat.len() * 2 { return None; }
    let at = |i: usize| { let c = u16::from_le_bytes([blob[i], blob[i + 1]]); if c < 128 { (c as u8).to_ascii_lowercase() as u16 } else { c } };
    // Registry strings are 2-byte aligned, but check every byte just in case
    (0..=blob.len() - pat.len() * 2).find(|&i| pat.iter().enumerate().all(|(j, c)| at(i + j * 2) == *c))
}

/// Pin order from the taskbar registry blob (`Taskband\Favorites`, in order): indices of `names`
/// (.lnk names) by position; missing ones last.
pub(crate) fn order_by_blob(blob: &[u8], names: &[String]) -> Vec<usize> {
    let mut v: Vec<(usize, usize)> = names.iter().enumerate().map(|(i, n)| (utf16_find(blob, n).unwrap_or(usize::MAX), i)).collect();
    v.sort();
    v.into_iter().map(|(_, i)| i).collect()
}

/// Looks like a packaged app AUMID? "Name_publisher13!App" (family has an underscore and a 13-char
/// publisher id).
pub(crate) fn is_package_aumid(s: &str) -> bool {
    let Some((fam, app)) = s.split_once('!') else { return false };
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_';
    let Some((name, publisher)) = fam.rsplit_once('_') else { return false };
    !name.is_empty() && !app.is_empty() && publisher.len() == 13 && publisher.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.chars().all(ok) && app.chars().all(ok)
}

/// Packaged apps pinned in the taskbar blob (position and AUMID), in order.
pub(crate) fn blob_aumids(blob: &[u8]) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut i = 0;
    while i + 1 < blob.len() {
        // ASCII runs in UTF-16LE
        let start = i;
        let mut s = String::new();
        while i + 1 < blob.len() && blob[i + 1] == 0 && (0x21..0x7F).contains(&blob[i]) { s.push(blob[i] as char); i += 2; }
        if s.len() >= 8 && is_package_aumid(&s) && !out.iter().any(|o| o.1.eq_ignore_ascii_case(&s)) { out.push((start, s)); }
        if i == start { i += 1; }
    }
    out
}

/// Pending notifications for an app: those with its AUMID or, for desktop apps without one, its exe
/// (Windows uses the .exe path, sometimes prefixed by a known folder as "{GUID}\folder\app.exe").
pub(crate) fn badge(a: &Ident, notes: &[(String, u32)]) -> u32 {
    notes.iter().filter(|(n, _)| {
        let n = norm(n);
        if a.aumid.as_deref() == Some(n.as_str()) { return true; }
        let tail = if n.starts_with('{') { n.split_once("}\\").map(|x| x.1.to_string()) } else { None };
        a.exe.as_deref().is_some_and(|e| !e.is_empty() && (n == e || tail.as_deref().is_some_and(|t| t.ends_with(".exe") && e.ends_with(&format!("\\{t}")))))
    }).map(|(_, c)| *c).sum()
}

/// Badge text: up to 99, then "99+".
pub(crate) fn badge_text(n: u32) -> String { if n > 99 { "99+".into() } else { n.to_string() } }

/// Hover delay over an icon before showing its windows (ms), and grace when leaving the icon toward
/// the card (or back) before closing.
pub(crate) const PREVIEW_DELAY: u32 = 450;
pub(crate) const PREVIEW_GRACE: u32 = 350;

/// What to do with the preview given what's under the mouse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PvStep {
    /// Nothing (and if open, cancel the closing grace)
    Keep,
    /// Start waiting on the hovered icon
    Arm,
    /// Stop waiting
    Disarm,
    /// Open and the mouse moved to another app with windows: the card moves there without closing
    Switch,
    /// Open and the mouse is on neither its icon nor the card: closes unless it returns in time
    Grace,
}

/// `shown`: app whose card is visible (None if none or leaving); `armed`: the one being waited on;
/// `hovered`: app with windows under the mouse; `in_card`: mouse is over the card.
pub(crate) fn preview_step(shown: Option<&str>, armed: Option<&str>, hovered: Option<&str>, in_card: bool) -> PvStep {
    match shown {
        None => match hovered {
            Some(h) if armed == Some(h) => PvStep::Keep,
            Some(_) => PvStep::Arm,
            None if armed.is_some() => PvStep::Disarm,
            None => PvStep::Keep,
        },
        Some(_) if in_card => PvStep::Keep,
        Some(k) => match hovered {
            Some(h) if h == k => PvStep::Keep,
            Some(_) => PvStep::Switch,
            None => PvStep::Grace,
        },
    }
}

/// Card metrics (DIP): padding, thumbnail gap, thumbnail width, image and title row heights, radius
/// (concentric: each thumbnail's is this minus the padding).
pub(crate) const CARD_PAD: f32 = 8.0;
pub(crate) const CARD_GAP: f32 = 6.0;
pub(crate) const CARD_TILE_W: f32 = 212.0;
pub(crate) const CARD_THUMB_H: f32 = 124.0;
pub(crate) const CARD_TITLE_H: f32 = 30.0;
pub(crate) const CARD_RADIUS: f32 = 18.0;
/// Most a thumbnail shrinks to keep one row (below that, another row).
const CARD_MIN_K: f32 = 0.62;

/// A placed thumbnail (DIP, from the card corner): whole box (highlighted), title row, close button
/// and image fitted to the window's shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CardTile { pub plate: [f32; 4], pub title: [f32; 4], pub close: [f32; 4], pub thumb: [f32; 4] }

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct CardLayout { pub w: f32, pub h: f32, pub tiles: Vec<CardTile> }

/// Lays out thumbnails for `aspects` (width / height of each window) in rows no wider than `max_w`.
pub(crate) fn card_layout(aspects: &[f32], max_w: f32) -> CardLayout {
    let n = aspects.len();
    if n == 0 { return CardLayout { w: 2.0 * CARD_PAD, h: 2.0 * CARD_PAD, tiles: Vec::new() }; }
    let room = (max_w - 2.0 * CARD_PAD + CARD_GAP).max(CARD_TILE_W * CARD_MIN_K + CARD_GAP);
    // The gap doesn't shrink, only the thumbnails
    let k = ((room / n as f32 - CARD_GAP) / CARD_TILE_W).clamp(CARD_MIN_K, 1.0);
    let (tw, th) = ((CARD_TILE_W * k).floor(), (CARD_THUMB_H * k).round());
    let cols = ((room / (tw + CARD_GAP)).floor() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let tile_h = CARD_TITLE_H + th + CARD_PAD;
    let mut tiles = Vec::with_capacity(n);
    for (i, &a) in aspects.iter().enumerate() {
        let (c, r) = (i % cols, i / cols);
        let x = CARD_PAD + c as f32 * (tw + CARD_GAP);
        let y = CARD_PAD + r as f32 * (tile_h + CARD_GAP);
        let plate = [x, y, x + tw, y + tile_h];
        let title = [x + 8.0, y, x + tw - 6.0, y + CARD_TITLE_H];
        let cs = 18.0;
        let close = [x + tw - 6.0 - cs, y + (CARD_TITLE_H - cs) / 2.0, x + tw - 6.0, y + (CARD_TITLE_H + cs) / 2.0];
        // Image fits whole in its box (6 padding on the sides), centered
        let (bw, bh) = (tw - 12.0, th);
        let a = if a.is_finite() && a > 0.0 { a.clamp(0.35, 3.5) } else { 16.0 / 10.0 };
        let (iw, ih) = if a > bw / bh { (bw, bw / a) } else { (bh * a, bh) };
        let (ix, iy) = (x + 6.0 + (bw - iw) / 2.0, y + CARD_TITLE_H + (bh - ih) / 2.0);
        tiles.push(CardTile { plate, title, close, thumb: [ix.round(), iy.round(), (ix + iw).round(), (iy + ih).round()] });
    }
    let w = 2.0 * CARD_PAD + cols as f32 * tw + (cols - 1) as f32 * CARD_GAP;
    let h = 2.0 * CARD_PAD + rows as f32 * tile_h + (rows - 1) as f32 * CARD_GAP;
    CardLayout { w, h, tiles }
}

/// Card corner (screen px): centered on `anchor_x`, bottom edge at `bottom`, kept inside `work`
/// (left, top, right, bottom) by `margin`.
pub(crate) fn place_card(anchor_x: i32, bottom: i32, w: i32, h: i32, work: (i32, i32, i32, i32), margin: i32) -> (i32, i32) {
    let (l, t, r, _) = work;
    let x = anchor_x - w / 2;
    let x = if w + 2 * margin >= r - l { l + ((r - l) - w) / 2 } else { x.clamp(l + margin, r - margin - w) };
    let y = (bottom - h).max(t + margin);
    (x, y)
}

/// What happens when dropping on what's underneath.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DropAt { Nothing, Open, Trash, Pin }

/// Holding a file over an open app's icon brings its window forward (ms), like the Windows taskbar,
/// so it can be dropped inside.
pub(crate) const DROP_RAISE: u32 = 800;

/// Announced effect (DROPEFFECT: copy 1, move 2, link 4) given what the source allows. Opening with an
/// app leaves the file alone: copy, else link (never move: the source would delete it). Trash: move.
pub(crate) fn drop_effect(at: DropAt, allowed: u32) -> u32 {
    match at {
        DropAt::Nothing => 0,
        DropAt::Open if allowed & 1 != 0 => 1,
        DropAt::Open if allowed & 4 != 0 => 4,
        DropAt::Open => 0,
        DropAt::Trash if allowed & 2 != 0 => 2,
        DropAt::Trash => 0,
        // Dropping on a gap pins it (a link: the file doesn't move)
        DropAt::Pin if allowed & 4 != 0 => 4,
        DropAt::Pin if allowed & 1 != 0 => 1,
        DropAt::Pin => 0,
    }
}

/// A quoted path for a command line (trailing backslashes doubled, or `\"` would escape the closing
/// quote).
pub(crate) fn quote_arg(p: &str) -> String {
    let tail = p.len() - p.trim_end_matches('\\').len();
    format!("\"{}{}\"", p, "\\".repeat(tail))
}

/// Quoted paths separated by spaces, up to `limit` chars (the rest are left out).
pub(crate) fn quote_args(paths: &[String], limit: usize) -> String {
    let mut out = String::new();
    for p in paths {
        let q = quote_arg(p);
        if out.len() + q.len() + 1 > limit { break; }
        if !out.is_empty() { out.push(' '); }
        out.push_str(&q);
    }
    out
}

/// Entries a Dock folder shows.
pub(crate) const STACK_MAX: usize = 12;

/// What a Dock folder shows from (name, modified, is dir): newest first, no hidden or partial
/// downloads. Returns the picked ones and how many were left out.
pub(crate) fn stack_pick(mut v: Vec<(String, u64, bool)>, max: usize) -> (Vec<(String, bool)>, usize) {
    v.retain(|(n, _, _)| {
        let l = n.to_lowercase();
        !(l.starts_with('.') || l.starts_with('~') || l == "desktop.ini" || l == "thumbs.db"
            || [".tmp", ".crdownload", ".part", ".partial", ".download"].iter().any(|e| l.ends_with(e)))
    });
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    let skipped = v.len().saturating_sub(max);
    (v.into_iter().take(max).map(|(n, _, d)| (n, d)).collect(), skipped)
}

/// Can this path go to the Recycle Bin? Only full file or folder paths (never a drive root or
/// wildcards).
pub(crate) fn recyclable(p: &str) -> bool {
    let b = p.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    let unc = p.starts_with("\\\\") && p[2..].trim_end_matches('\\').matches('\\').count() >= 2;
    (drive || unc) && !p.contains(['*', '?', '"', '<', '>', '|']) && !p.trim_end_matches('\\').ends_with(':')
}

/// Explorer args when dropping on its icon: a folder opens; a file opens its folder with it selected.
pub(crate) fn explorer_args(p: &str, dir: bool) -> String {
    if dir { quote_arg(p) } else { format!("/select,{}", quote_arg(p)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn side_dock_rotates_coordinates_and_back() {
        // Left: the screen edge (Dock y = w) lands at x = 0 and the row runs top to bottom
        let l = View { edge: Edge::Left, w: 120.0 };
        assert_eq!(l.pt(30.0, 120.0), (0.0, 30.0));
        assert_eq!(l.pt(30.0, 0.0), (120.0, 30.0));
        // Right: the edge lands at x = w
        let r = View { edge: Edge::Right, w: 120.0 };
        assert_eq!(r.pt(30.0, 120.0), (120.0, 30.0));
        for v in [l, r, View { edge: Edge::Bottom, w: 120.0 }] {
            let (a, b) = v.pt(17.0, 44.0);
            assert_eq!(v.back(a, b), (17.0, 44.0));
        }
        assert_eq!(l.rect([10.0, 20.0, 50.0, 120.0]), [0.0, 10.0, 100.0, 50.0]);
    }

    #[test]
    fn dock_edge_round_trips() {
        let o = Opts { edge: Edge::Right, ..Opts::default() };
        assert_eq!(parse(&write(&o, None)).0.edge, Edge::Right);
        assert_eq!(parse("activado = 1").0.edge, Edge::Bottom);
        // On a side, the card sits beside the icon, inside the work area
        assert_eq!(place_card_side(100, 500, 300, 200, (0, 40, 1920, 1080), 8, true), (100, 400));
        assert_eq!(place_card_side(1800, 60, 300, 200, (0, 40, 1920, 1080), 8, false), (1500, 48));
    }

    fn w(h: isize, exe: &str, aumid: Option<&str>) -> Win { Win { hwnd: h, exe: norm(exe), aumid: aumid.map(norm), title: String::new(), min: false } }

    #[test]
    fn ini_round_trip() {
        // No file: everything off and pins undecided
        let (o, p) = parse("");
        assert_eq!(o, Opts::default());
        assert!(!o.on && !o.hide_taskbar);
        assert!(p.is_none());
        let pins = vec![Target::Path("C:\\Windows\\explorer.exe".into()), Target::App("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into())];
        let o2 = Opts { on: true, hide_taskbar: true, magnify: false, autohide: true, size: 2, running: false, trash: false, clear: true, edge: Edge::Left, mag_size: 2, dots: false, bounce: false, align: 2, smart: true, group: false, recent: true, winkeys: true, px: 64, launchpad: false, minfx: MinFx::Genie };
        let txt = write(&o2, Some(&pins));
        // Launchpad is on by default and can be removed
        assert!(Opts::default().launchpad && !parse("launchpad = 0").0.launchpad);
        // Minimize effect: all three parse, unknown keeps the default (none)
        for f in MinFx::ALL { assert_eq!(parse(&write(&Opts { minfx: f, ..o2 }, None)).0.minfx, f); }
        assert_eq!(parse("efecto_minimizar = lampara").0.minfx, MinFx::None);
        assert_eq!(parse("efecto_minimizar = GENIO").0.minfx, MinFx::Genie);
        let (o3, p3) = parse(&txt);
        assert_eq!(o3, o2);
        assert_eq!(p3.as_deref(), Some(&pins[..]));
        // With a BOM (some editors add one) the first line isn't lost
        assert_eq!(parse(&format!("\u{feff}{txt}")).0, o2);
        assert_eq!(deco(&Target::Path("::separador:2".into())), Some(true));
        assert_eq!(deco(&Target::Path("::espacio:1".into())), Some(false));
        assert_eq!(deco(&pins[0]), None);
        // Unpinned everything: the empty list is respected
        let (_, p4) = parse(&write(&o2, Some(&[])));
        assert_eq!(p4, Some(vec![]));
        // Junk, comments, duplicates and odd values
        let (o5, p5) = parse("; hola\nactivado = sí\ntamano = enorme\nanclada = ruta|C:\\a.exe\nanclada = RUTA|x\nanclada = ruta|c:/A.EXE\nanclada = app|\nbasura\n");
        assert!(o5.on);
        assert_eq!(o5.size, 1);
        assert_eq!(p5, Some(vec![Target::Path("C:\\a.exe".into())]));
    }

    #[test]
    fn keys_and_targets() {
        let t = Target::App("Microsoft.WindowsStore_8wekyb3d8bbwe!App".into());
        assert_eq!(t.parsing(), "shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App");
        assert_eq!(Target::from_ini(&t.to_ini()), Some(t.clone()));
        assert_eq!(Target::Path("C:/X/Y.exe".into()).key(), "p:c:\\x\\y.exe");
        // A window group's key equals the one it would have if pinned
        assert_eq!(group_key(&w(1, "C:\\X\\Y.exe", None)), Target::Path("c:\\x\\y.exe".into()).key());
        assert_eq!(group_key(&w(1, "", Some("Foo.Bar"))), Target::App("foo.bar".into()).key());
    }

    #[test]
    fn windows_per_app() {
        let edge = Ident { exe: Some(norm("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe")), aumid: Some(norm("MSEdge")) };
        let explorer = Ident { exe: Some(norm("C:\\Windows\\explorer.exe")), aumid: None };
        let term = Ident { exe: None, aumid: Some(norm("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")) };
        let wins = vec![
            w(1, "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", Some("MSEdge")),
            // An Edge web app: same .exe, different AUMID → different app
            w(2, "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", Some("MSEdge._crx_abc")),
            w(3, "C:\\Windows\\explorer.exe", None),
            w(4, "C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal_1.2_x64__8wekyb3d8bbwe\\WindowsTerminal.exe", Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")),
            w(5, "D:\\Juegos\\juego.exe", None),
            w(6, "C:\\Windows\\explorer.exe", None),
            w(7, "D:\\Juegos\\juego.exe", None),
        ];
        assert!(matches(&edge, &wins[0]) && !matches(&edge, &wins[1]));
        assert!(matches(&term, &wins[3]) && !matches(&term, &wins[0]));
        // Same program in another folder (no AUMID anywhere): counts
        let copy = Ident { exe: Some(norm("C:\\Otra\\juego.exe")), aumid: None };
        assert!(matches(&copy, &wins[4]));
        let (mine, others) = assign(&[edge, explorer, term], &wins, &[]);
        assert_eq!(mine, vec![vec![0], vec![2, 5], vec![3]]);
        assert_eq!(others.iter().map(|g| g.1.clone()).collect::<Vec<_>>(), vec![vec![1], vec![4, 6]]);
        // Already-seen groups keep their place
        let seen = vec![group_key(&wins[4]), group_key(&wins[1])];
        let (_, others) = assign(&[], &wins[4..], &seen);
        assert_eq!(others[0].0, group_key(&wins[4]));
    }

    #[test]
    fn what_a_click_does() {
        assert_eq!(click(&[], 9), Click::Launch);
        // One window: to front; if already there, minimize; minimized, restore
        assert_eq!(click(&[(1, false)], 9), Click::Activate(1));
        assert_eq!(click(&[(1, false)], 1), Click::Minimize(1));
        assert_eq!(click(&[(1, true)], 1), Click::Activate(1));
        // Several: cycle (the bottom one comes to front)
        assert_eq!(click(&[(1, false), (2, false), (3, false)], 1), Click::Activate(3));
        assert_eq!(click(&[(3, false), (1, false), (2, false)], 3), Click::Activate(2));
        // Several, none in front: the most recent non-minimized one
        assert_eq!(click(&[(1, true), (2, false)], 9), Click::Activate(2));
        assert_eq!(click(&[(1, true), (2, true)], 9), Click::Activate(1));
        // While starting, another click (the double click) doesn't launch twice; later it does
        assert!(relaunch_ok(None));
        assert!(!relaunch_ok(Some(0.0)) && !relaunch_ok(Some(0.4)) && !relaunch_ok(Some(RELAUNCH_GUARD - 0.01)));
        assert!(relaunch_ok(Some(RELAUNCH_GUARD)) && relaunch_ok(Some(9.0)));
    }

    #[test]
    fn resting_layout() {
        let m = Metrics::of(48.0);
        assert!(m.h > m.icon && m.radius > 8.0 && m.gap > 0.0);
        let slots = [Slot::Icon(1.0), Slot::Icon(1.0), Slot::Sep(1.0), Slot::Icon(0.5)];
        let (r, total) = rest(&slots, &m);
        assert_eq!(r[0], (0.0, m.icon + m.gap));
        assert_eq!(r[2].1, m.sep);
        assert!((r[3].1 - (m.icon + m.gap) * 0.5).abs() < 1e-4);
        assert!((total - (2.0 * (m.icon + m.gap) + m.sep + (m.icon + m.gap) * 0.5)).abs() < 1e-3);
        // Without the mouse, magnify changes nothing
        let icons = [true, true, false, true];
        let same = magnify(&r, &icons, None, 0.6, 150.0);
        assert!(same.iter().zip(&r).all(|(a, b)| a.0 == b.0 && a.1 == b.1 && a.2 == 1.0));
    }

    #[test]
    fn magnification() {
        let m = Metrics::of(48.0);
        let slots = vec![Slot::Icon(1.0); 7];
        let icons = vec![true; 7];
        let (r, _) = rest(&slots, &m);
        // Mouse at the center of the fourth icon
        let mx = r[3].0 + r[3].1 / 2.0;
        let g = magnify(&r, &icons, Some(mx), 0.6, 140.0);
        // The hovered one is largest (+60 %), neighbours symmetric and shrinking
        assert!((g[3].2 - 1.6).abs() < 1e-4);
        assert!((g[2].2 - g[4].2).abs() < 1e-4 && g[2].2 < g[3].2 && g[1].2 < g[2].2);
        assert!(g[0].2 >= 1.0);
        // No overlaps, contiguous, and the point under the mouse stays put
        for i in 1..g.len() { assert!((g[i].0 - (g[i - 1].0 + g[i - 1].1)).abs() < 1e-3); }
        assert!(((mx - g[3].0) / g[3].1 - 0.5).abs() < 1e-4);
        // With the mouse off-center within an icon, the fraction is kept too
        let mx2 = r[1].0 + r[1].1 * 0.2;
        let g2 = magnify(&r, &icons, Some(mx2), 0.5, 140.0);
        assert!(((mx2 - g2[1].0) / g2[1].1 - 0.2).abs() < 1e-4);
        // Mouse left of the row: everything grows to the right
        let g3 = magnify(&r, &icons, Some(-500.0), 0.5, 140.0);
        assert_eq!(g3[0].0, 0.0);
        // Separators don't grow
        let (rs, _) = rest(&[Slot::Icon(1.0), Slot::Sep(1.0), Slot::Icon(1.0)], &m);
        let gs = magnify(&rs, &[true, false, true], Some(rs[1].0 + 1.0), 0.6, 140.0);
        assert_eq!(gs[1].2, 1.0);
        assert!((gs[1].1 - m.sep).abs() < 1e-4);
    }

    #[test]
    fn drag_to_reorder() {
        let c = [10.0, 30.0, 50.0];
        assert_eq!(drop_index(&c, 0.0), 0);
        assert_eq!(drop_index(&c, 31.0), 2);
        assert_eq!(drop_index(&c, 99.0), 3);
        let mut v = vec!['a', 'b', 'c', 'd'];
        move_item(&mut v, 0, 2);
        assert_eq!(v, vec!['b', 'c', 'a', 'd']);
        move_item(&mut v, 3, 0);
        assert_eq!(v, vec!['d', 'b', 'c', 'a']);
        move_item(&mut v, 1, 99);
        assert_eq!(v, vec!['d', 'c', 'a', 'b']);
        move_item(&mut v, 9, 0);
        assert_eq!(v, vec!['d', 'c', 'a', 'b']);
    }

    #[test]
    fn fits_on_screen() {
        let width = |icon: f32, s: &[Slot]| { let m = Metrics::of(icon); rest(s, &m).1 + 2.0 * m.pad };
        // Fits: the chosen size as is
        let few = vec![Slot::Icon(1.0); 10];
        assert_eq!(fit_icon(48.0, &few, 1000.0), 48.0);
        // Thirty apps with large icons in 1280 DIP: shrinks just enough to fit
        let mut many = vec![Slot::Icon(1.0); 20];
        many.push(Slot::Sep(1.0));
        many.extend(vec![Slot::Icon(1.0); 10]);
        let i = fit_icon(58.0, &many, 1280.0);
        assert!(i < 58.0 && i > 30.0, "{i}");
        assert!(width(i, &many) <= 1280.0);
        assert!(width(i + 1.0, &many) > 1280.0, "shrinks too much: {i}");
        // As one more arrives, it shrinks gradually (no jumps)
        let mut prev = i;
        for k in 1..=10 {
            let mut s = many.clone();
            s.push(Slot::Icon(k as f32 / 10.0));
            let j = fit_icon(58.0, &s, 1280.0);
            assert!(j <= prev && prev - j < 1.0, "{prev} -> {j}");
            prev = j;
        }
        // Not even with two hundred does it go below the minimum
        assert_eq!(fit_icon(48.0, &vec![Slot::Icon(1.0); 200], 1280.0), FIT_MIN);
    }

    #[test]
    fn indices_follow_their_item() {
        // An app arrives before the Recycle Bin (index 3): whatever pointed to it shifts by one
        assert_eq!(after_insert(Some(3), 3), Some(4));
        assert_eq!(after_insert(Some(5), 3), Some(6));
        assert_eq!(after_insert(Some(2), 3), Some(2));
        assert_eq!(after_insert(None, 0), None);
        // Item 2 leaves: later ones shift back and whatever pointed to it points to nothing
        assert_eq!(after_remove(Some(2), 2), None);
        assert_eq!(after_remove(Some(4), 2), Some(3));
        assert_eq!(after_remove(Some(1), 2), Some(1));
        assert_eq!(after_remove(None, 2), None);
        // Round trip: insert and remove at the same spot leaves it unchanged
        for x in 0..6 { assert_eq!(after_remove(after_insert(Some(x), 2), 2), Some(x)); }
    }

    fn blob_of(parts: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8, 1, 2, 3];
        for p in parts { b.extend([7u8, 0, 0x14, 0x1F]); b.extend(p.encode_utf16().flat_map(|c| c.to_le_bytes())); b.extend([0, 0]); }
        b
    }

    #[test]
    fn taskbar_order() {
        let blob = blob_of(&["Microsoft Edge.lnk", "Microsoft.WindowsStore_8wekyb3d8bbwe!App", "File Explorer.lnk"]);
        assert_eq!(utf16_find(&blob, "microsoft edge.LNK"), Some(8));
        let names = vec!["File Explorer.lnk".to_string(), "Zzz.lnk".to_string(), "Microsoft Edge.lnk".to_string()];
        assert_eq!(order_by_blob(&blob, &names), vec![2, 0, 1]);
        let a = blob_aumids(&blob);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].1, "Microsoft.WindowsStore_8wekyb3d8bbwe!App");
        assert!(a[0].0 > utf16_find(&blob, "Microsoft Edge.lnk").unwrap());
        assert!(is_package_aumid("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"));
        assert!(!is_package_aumid("MSEdge"));
        assert!(!is_package_aumid("Foo_bar!App"));
        assert!(!is_package_aumid("C:\\x_8wekyb3d8bbwe!App"));
        assert!(blob_aumids(&[]).is_empty());
    }

    #[test]
    fn badges_per_app() {
        let notes = vec![("MSEdge".to_string(), 2), ("Microsoft.WindowsStore_8wekyb3d8bbwe!App".to_string(), 3), ("{6D809377-6AF0-444B-8957-A3773F02200E}\\Telegram Desktop\\Telegram.exe".to_string(), 4)];
        let edge = Ident { exe: Some(norm("C:\\Edge\\msedge.exe")), aumid: Some(norm("MSEdge")) };
        assert_eq!(badge(&edge, &notes), 2);
        let store = Ident { exe: None, aumid: Some(norm("Microsoft.WindowsStore_8wekyb3d8bbwe!App")) };
        assert_eq!(badge(&store, &notes), 3);
        // Desktop apps without their own AUMID: Windows uses their path (with a known folder in front)
        let tg = Ident { exe: Some(norm("C:\\Program Files\\Telegram Desktop\\Telegram.exe")), aumid: None };
        assert_eq!(badge(&tg, &notes), 4);
        let other = Ident { exe: Some(norm("C:\\otra\\telegram2.exe")), aumid: None };
        assert_eq!(badge(&other, &notes), 0);
        assert_eq!(badge(&Ident::default(), &notes), 0);
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(140), "99+");
    }

    #[test]
    fn tahoe_metrics() {
        let m = Metrics::of(48.0);
        assert_eq!((m.gap, m.pad_y, m.h, m.radius), (6.0, 9.0, 66.0, 20.0));
        // Side padding equals top/bottom (counting half the first icon's gap)
        assert!((m.pad + m.gap / 2.0 - m.pad_y).abs() < 1e-4);
        // Concentric corners: plate radius = icon radius + padding
        assert!((m.radius - (48.0 * 0.225 + m.pad_y)).abs() < 0.5);
    }

    #[test]
    fn magnification_curve() {
        assert!((bell(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(bell(1.0), 0.0);
        assert_eq!(bell(3.0), 0.0);
        // Decreasing without jumps and symmetric around the mouse
        let mut prev = 1.0;
        for i in 1..=100 {
            let v = bell(i as f32 / 100.0);
            assert!(v <= prev + 1e-6 && v >= 0.0);
            assert!(prev - v < 0.05, "jump at {i}");
            prev = v;
        }
        // Shoulders: almost flat at the center, still some growth at half reach
        assert!(bell(0.05) > 0.97);
        assert!(bell(0.5) > 0.25 && bell(0.5) < 0.45);
    }

    #[test]
    fn springs_settle() {
        // Critical: arrives without overshoot and stays put
        let mut s = Spring::at(0.0);
        let mut over = 0.0f32;
        let mut t = 0.0;
        while s.step(1.0, 1.0 / 60.0, 0.3, 1.0) { over = over.max(s.x); t += 1.0 / 60.0; assert!(t < 3.0); }
        assert_eq!(s.x, 1.0);
        assert!(over <= 1.0 + 1e-3);
        assert!(!s.step(1.0, 1.0 / 60.0, 0.3, 1.0));
        // Slightly underdamped: overshoots a little (soft bounce) and settles
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..240 { s.step(1.0, 1.0 / 60.0, 0.3, 0.75); peak = peak.max(s.x); }
        assert!(peak > 1.005 && peak < 1.1, "peak {peak}");
        // More spring checks: `springs_frame_rate_independent` and following
        assert!((s.x - 1.0).abs() < 0.003);
        // A late frame doesn't make it blow up
        let mut s = Spring::at(0.0);
        s.step(1.0, 0.5, 0.2, 0.9);
        assert!(s.x.is_finite() && s.x < 1.2);
    }

    /// Runs a spring for `secs` at `hz` fps, switching target at `t_switch`.
    fn run_spring(hz: f32, secs: f32, t_switch: f32, sp: (f32, f32)) -> (Spring, f32) {
        let mut s = Spring::at(0.0);
        let dt = 1.0 / hz;
        let n = (secs * hz).round() as usize;
        let mut max_jump = 0.0f32;
        for k in 0..n {
            let t = k as f32 * dt;
            let before = s.x;
            s.step(if t < t_switch { 1.0 } else { -0.5 }, dt, sp.0, sp.1);
            max_jump = max_jump.max((s.x - before).abs() * hz);
        }
        (s, max_jump)
    }

    #[test]
    fn springs_frame_rate_independent() {
        // Same spring at 60, 120 and 144 Hz (retargeting mid-way): same position and velocity. Fixed
        // stepping used to lag at 60 Hz behind 144
        for sp in [springs::MAG_IN, springs::MAG_OUT, springs::APPEAR, springs::CARD, springs::BADGE_IN, springs::SLIDE] {
            let (a, _) = run_spring(60.0, 0.5, 0.25, sp);
            let (b, _) = run_spring(120.0, 0.5, 0.25, sp);
            let (c, _) = run_spring(144.0, 0.5, 0.25, sp);
            assert!((a.x - b.x).abs() < 1e-4 && (a.x - c.x).abs() < 1e-4, "{sp:?}: {} {} {}", a.x, b.x, c.x);
            assert!((a.v - c.v).abs() < 2e-3, "{sp:?}: v {} {}", a.v, c.v);
        }
        // One long frame equals many short ones
        let mut s1 = Spring::at(0.0);
        s1.step(1.0, 0.1, 0.3, 1.0);
        let mut s2 = Spring::at(0.0);
        for _ in 0..10 { s2.step(1.0, 0.01, 0.3, 1.0); }
        assert!((s1.x - s2.x).abs() < 1e-5 && (s1.v - s2.v).abs() < 1e-4);
    }

    #[test]
    fn springs_retarget_without_jumps() {
        // Retargeting touches neither position nor velocity: the curve stays smooth
        let mut s = Spring::at(0.0);
        for _ in 0..9 { s.step(1.0, 1.0 / 120.0, 0.3, 1.0); }
        let (x0, v0) = (s.x, s.v);
        let mut a = s;
        let mut b = s;
        a.step(1.0, 1e-4, 0.3, 1.0);
        b.step(-1.0, 1e-4, 0.3, 1.0);
        assert!((a.x - x0).abs() < 1e-3 && (b.x - x0).abs() < 1e-3);
        assert!((a.v - v0).abs() < 0.2 && (b.v - v0).abs() < 0.2);
        // Per-frame velocity bounded at any rate (no single-frame jumps)
        let (_, j60) = run_spring(60.0, 1.0, 0.4, springs::MAG_IN);
        let (_, j144) = run_spring(144.0, 1.0, 0.4, springs::MAG_IN);
        assert!(j60 < 12.0 && j144 < 12.0, "{j60} {j144}");
        // Overdamped works too
        let mut s = Spring::at(0.0);
        for _ in 0..240 { s.step(1.0, 1.0 / 60.0, 0.3, 1.6); }
        assert!((s.x - 1.0).abs() < 0.003);
        // Critical ones never overshoot
        for sp in [springs::MAG_IN, springs::APPEAR, springs::GAP, springs::TIP, springs::SLIDE, springs::LAND] {
            let mut s = Spring::at(0.0);
            for _ in 0..400 { s.step(1.0, 1.0 / 144.0, sp.0, sp.1); assert!(s.x <= 1.0 + 1e-4, "{sp:?} {}", s.x); }
        }
        // The card: overshoots a little (2-4 %)
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..400 { s.step(1.0, 1.0 / 144.0, springs::CARD.0, springs::CARD.1); peak = peak.max(s.x); }
        assert!(peak > 1.0 && peak < 1.04, "{peak}");
    }

    #[test]
    fn approach_frame_rate_independent() {
        let run = |hz: f32| { let mut x = 0.0; for _ in 0..(0.12 * hz) as usize { approach(&mut x, 1.0, 1.0 / hz, 0.06); } x };
        assert!((run(60.0) - run(144.0)).abs() < 0.02 && (run(60.0) - run(120.0)).abs() < 0.01);
        let mut x = 0.5;
        assert!(!approach(&mut x, 0.502, 0.016, 0.06) && x == 0.502);
    }

    #[test]
    fn frame_clock() {
        let p = 1.0 / 120.0;
        let mut c = FrameClock::new(p);
        // First after idle: one period (not the idle time)
        assert!((c.tick(100.0) as f64 - p).abs() < 1e-6);
        // With ±1 ms wake-up jitter, the step is still exactly the period
        let mut t = 100.0;
        for k in 0..50 {
            t += p;
            let jitter = if k % 2 == 0 { 0.001 } else { -0.001 };
            assert!((c.tick(t + jitter) as f64 - p).abs() < 1e-6);
        }
        // One missed frame: two periods; very late: at most 50 ms
        t += 2.0 * p;
        assert!((c.tick(t) as f64 - 2.0 * p).abs() < 1e-6);
        t += 0.2;
        assert!((c.tick(t) as f64 - MAX_DT).abs() < 1e-6);
        // After idling (or resuming from sleep): one period
        t += 30.0;
        assert!((c.tick(t) as f64 - p).abs() < 1e-6);
        c.rest();
        assert!((c.tick(t + 0.01) as f64 - p).abs() < 1e-6);
        // Up to ~60 fps, always in whole refreshes
        assert_eq!((frame_divisor(60.0), frame_divisor(120.0), frame_divisor(144.0), frame_divisor(165.0), frame_divisor(240.0), frame_divisor(360.0), frame_divisor(119.88), frame_divisor(75.0)), (1, 2, 2, 2, 4, 6, 2, 1));
    }

    #[test]
    fn name_tooltip() {
        let mut t = Tip::default();
        // Appears in place (doesn't come from where it was)
        t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false);
        assert_eq!((t.x.x, t.now.as_str(), t.was.is_none()), (300.0, "Edge", true));
        for _ in 0..30 { t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false); }
        assert!(t.alpha > 0.9);
        // To another icon: slides (no jumps) and the name cross-fades
        let mut prev = t.x.x;
        let mut max_step = 0.0f32;
        let mut saw_mix = false;
        for _ in 0..60 {
            t.update(Some(("Terminal", 360.0, 50.0)), 1.0 / 120.0, false);
            max_step = max_step.max((t.x.x - prev).abs());
            prev = t.x.x;
            if t.was.as_deref() == Some("Edge") && t.mix > 0.2 && t.mix < 0.8 { saw_mix = true; }
        }
        assert!(saw_mix && max_step < 8.0 && (t.x.x - 360.0).abs() < 0.5, "{max_step}");
        assert!(t.was.is_none() && t.mix == 1.0 && t.now == "Terminal");
        // Quick back and forth: the returning name doesn't cross itself
        t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false);
        t.update(Some(("Terminal", 360.0, 50.0)), 1.0 / 120.0, false);
        assert_eq!(t.now, "Terminal");
        assert!(t.was.as_deref() != Some("Terminal"));
        // Leaves where it was
        let x = t.x.x;
        for _ in 0..120 { t.update(None, 1.0 / 120.0, false); }
        assert!(t.alpha == 0.0 && t.x.x == x);
        // Same at 60 and 144 Hz
        let run = |hz: f32| {
            let mut t = Tip::default();
            for k in 0..(0.5 * hz) as usize { let x = if (k as f32 / hz) < 0.2 { 100.0 } else { 220.0 }; t.update(Some((if x < 150.0 { "a" } else { "b" }, x, 40.0)), 1.0 / hz, false); }
            t.x.x
        };
        assert!((run(60.0) - run(144.0)).abs() < 0.6, "{} {}", run(60.0), run(144.0));
    }

    #[test]
    fn thumbnails_move_with_card() {
        let one = card_layout(&[1.6], 1900.0);
        let two = card_layout(&[1.6, 1.6], 1900.0);
        // A box moved to its own spot doesn't change
        let t = one.tiles[0];
        let (x, y, w) = tile_anchor(&t, &one);
        let back = tile_at(&t, x + one.w / 2.0, y + one.h, w);
        assert!(back.plate.iter().zip(t.plate.iter()).all(|(a, b)| (a - b).abs() < 1e-3));
        // Another window opens: the card grows and the existing thumbnail moves left on the same spring,
        // staying attached to the card's left edge all the way
        let mut card_w = Spring::at(one.w);
        let mut m = TileMove::new(tile_anchor(&one.tiles[0], &one), 1.0, 1.0, 0.0);
        m.alpha = 1.0;
        let to = tile_anchor(&two.tiles[0], &two);
        for _ in 0..80 {
            card_w.step(two.w, 1.0 / 144.0, springs::CARD.0, springs::CARD.1);
            m.step(to, true, 1.0 / 144.0, false);
            let gap = m.x.x - (-card_w.x / 2.0);
            assert!((gap - CARD_PAD).abs() < 0.05, "{gap}");
        }
        // The new one enters after its wait, from slightly smaller, without opacity jumps
        let mut n = TileMove::new(tile_anchor(&two.tiles[1], &two), 0.7, TILE_FROM, 0.05);
        let mut prev = 0.0;
        for k in 0..60 {
            n.step(tile_anchor(&two.tiles[1], &two), true, 1.0 / 120.0, false);
            if k < 5 { assert_eq!(n.alpha, 0.0); }
            assert!(n.alpha - prev < 0.2);
            prev = n.alpha;
        }
        assert!(n.alpha > 0.95 && (n.w.x - two.tiles[1].plate[2] + two.tiles[1].plate[0]).abs() < 0.5);
        // Shrink around the center
        let s = tile_scaled((0.0, 0.0, 100.0), 0.5, 0.9);
        assert!((s.0 - 5.0).abs() < 1e-4 && (s.1 - 2.5).abs() < 1e-4 && (s.2 - 90.0).abs() < 1e-4);
    }

    #[test]
    fn drag_gaps() {
        // Sweeping over three spots: each gap opens or closes from its current state
        let mut g = Vec::new();
        g.resize(4, Spring::at(0.0));
        g[0] = Spring::at(1.0);
        let mut prev: Vec<f32> = g.iter().map(|s| s.x).collect();
        for (k, to) in [(0, 1), (8, 2), (16, 3)].iter().flat_map(|&(t0, to)| (t0..t0 + 8).map(move |k| (k, to))) {
            let _ = k;
            step_gaps(&mut g, 4, to, 1.0 / 120.0, false);
            for (a, b) in g.iter().zip(&prev) { assert!((a.x - b).abs() < 0.2, "jump {} → {}", b, a.x); }
            prev = g.iter().map(|s| s.x).collect();
        }
        for _ in 0..200 { step_gaps(&mut g, 4, 3, 1.0 / 120.0, false); }
        assert_eq!(g.iter().map(|s| s.x).collect::<Vec<_>>(), vec![0.0, 0.0, 0.0, 1.0]);
        // With reduced motion, instantly
        step_gaps(&mut g, 4, 1, 1.0 / 120.0, true);
        assert_eq!(g[1].x, 1.0);
    }

    #[test]
    fn magnification_frame_rate_independent() {
        // The whole wave (enter spring, each icon's width) at 60 and 144 Hz
        let m = Metrics::of(48.0);
        let (r, _) = rest(&vec![Slot::Icon(1.0); 7], &m);
        let icons = vec![true; 7];
        let run = |hz: f32| {
            let mut s = Spring::at(0.0);
            // 0.25 s: a whole number of frames at both rates
            for _ in 0..(0.25 * hz).round() as usize { s.step(1.0, 1.0 / hz, springs::MAG_IN.0, springs::MAG_IN.1); }
            magnify(&r, &icons, Some(r[3].0 + 10.0), 0.4 * s.x, 120.0)
        };
        let (a, b) = (run(60.0), run(144.0));
        for (p, q) in a.iter().zip(&b) { assert!((p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01); }
    }

    #[test]
    fn transparent_style_round_trips() {
        let o = Opts { clear: true, ..Opts::default() };
        assert!(parse(&write(&o, None)).0.clear);
        assert!(!parse(&write(&Opts::default(), None)).0.clear);
        assert!(parse("estilo = Transparente").0.clear);
        assert!(!parse("estilo = cristal").0.clear);
    }

    #[test]
    fn bounces() {
        let h = Hops::launch(10.0);
        let (p, hgt) = LAUNCH_HOP;
        // On the ground at start and between hops; at the top halfway through each
        assert!(h.height(10.0).unwrap() < 1e-4);
        assert!((h.height(10.0 + p / 2.0).unwrap() - hgt).abs() < 1e-4);
        assert!(h.height(10.0 + p * 2.0 + 0.001).unwrap() < 0.01);
        // Rises decelerating: the first quarter rises more than the second
        let (a, b) = (h.height(10.0 + p / 4.0).unwrap(), h.height(10.0 + p / 2.0).unwrap());
        assert!(a > b - a);
        // At most 10 s
        assert!(h.height(10.0 + 10.6).is_none());
        // Window appears mid-hop: finishes it and stops
        let mut h2 = Hops::launch(0.0);
        h2.land(p * 1.3);
        assert!(h2.height(p * 1.9).is_some());
        assert!(h2.height(p * 2.0 + 0.01).is_none());
        // Attention: subtle (lower than launch) and capped
        let at = Hops::attention(0.0);
        assert!(at.height(ATTENTION_HOP.0 / 2.0).unwrap() < hgt);
        assert!(at.height(ATTENTION_HOP.0 * ATTENTION_MAX as f32 - 0.01).is_some());
        assert!(at.height(ATTENTION_HOP.0 * ATTENTION_MAX as f32 + 0.01).is_none());
        // Landing at the start leaves no hops
        let mut h3 = Hops::attention(5.0);
        h3.land(5.0);
        assert!(h3.height(5.0).is_none());
        // A window flashing nonstop (one notice per second) is a single call: hops on the first, not on
        // the following ones; after a quiet spell, the next one is a new call
        assert!(new_call(None));
        let notices = [0.0f32, 1.06, 2.12, 5.3, 6.4, 7.5];
        let hops = notices.windows(2).filter(|w| new_call(Some(w[1] - w[0]))).count();
        assert_eq!(hops, 0);
        assert!(new_call(Some(CALL_QUIET)) && !new_call(Some(CALL_QUIET - 0.1)));
    }

    #[test]
    fn slide_curve() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        // Slow at start and end
        assert!(ease_in_out(0.1) < 0.01 && ease_in_out(0.9) > 0.99);
        let mut prev = 0.0;
        for i in 1..=50 { let v = ease_in_out(i as f32 / 50.0); assert!(v >= prev); prev = v; }
    }

    #[test]
    fn preview_open_and_close() {
        use PvStep::*;
        // Closed: hovering an icon with windows starts the wait; staying on it doesn't restart it
        assert_eq!(preview_step(None, None, Some("edge"), false), Arm);
        assert_eq!(preview_step(None, Some("edge"), Some("edge"), false), Keep);
        // Moving to another icon before it opens: wait on the new one
        assert_eq!(preview_step(None, Some("edge"), Some("terminal"), false), Arm);
        // Leaving early: it doesn't open
        assert_eq!(preview_step(None, Some("edge"), None, false), Disarm);
        assert_eq!(preview_step(None, None, None, false), Keep);
        // Open: on its icon or the card it stays; on another app it moves there; outside, grace
        assert_eq!(preview_step(Some("edge"), None, Some("edge"), false), Keep);
        assert_eq!(preview_step(Some("edge"), None, None, true), Keep);
        assert_eq!(preview_step(Some("edge"), None, Some("terminal"), true), Keep);
        assert_eq!(preview_step(Some("edge"), None, Some("terminal"), false), Switch);
        assert_eq!(preview_step(Some("edge"), None, None, false), Grace);
        assert!(PREVIEW_DELAY >= 400 && PREVIEW_DELAY <= 500 && PREVIEW_GRACE < PREVIEW_DELAY);
    }

    #[test]
    fn preview_thumbnail_layout() {
        // A landscape window: fills the box width, vertically centered
        let l = card_layout(&[16.0 / 9.0], 1900.0);
        assert_eq!(l.tiles.len(), 1);
        let t = l.tiles[0];
        assert_eq!(l.w, 2.0 * CARD_PAD + CARD_TILE_W);
        assert_eq!(l.h, 2.0 * CARD_PAD + CARD_TITLE_H + CARD_THUMB_H + CARD_PAD);
        assert!((t.thumb[2] - t.thumb[0]) - (CARD_TILE_W - 12.0) <= 1.0);
        assert!(t.thumb[1] >= t.title[3] && t.thumb[3] <= t.plate[3]);
        // A tall narrow one: fills the height, horizontally centered
        let l = card_layout(&[0.5], 1900.0);
        let t = l.tiles[0];
        assert!(((t.thumb[3] - t.thumb[1]) - CARD_THUMB_H).abs() <= 1.0);
        assert!(((t.thumb[0] + t.thumb[2]) / 2.0 - (t.plate[0] + t.plate[2]) / 2.0).abs() <= 1.0);
        // Three in a row, no overlap, equal gaps; close button inside its title
        let l = card_layout(&[1.6, 1.0, 2.0], 1900.0);
        assert_eq!(l.tiles.len(), 3);
        for w in l.tiles.windows(2) { assert!((w[1].plate[0] - w[0].plate[2] - CARD_GAP).abs() < 1e-3); assert_eq!(w[0].plate[1], w[1].plate[1]); }
        for t in &l.tiles { assert!(t.close[2] <= t.plate[2] && t.close[0] > t.title[0] && t.close[1] >= t.plate[1]); }
        assert!((l.w - (2.0 * CARD_PAD + 3.0 * CARD_TILE_W + 2.0 * CARD_GAP)).abs() < 1e-3);
        // Many on a narrow screen: shrink to a limit, then wrap to another row
        let l = card_layout(&[1.6; 5], 800.0);
        assert!(l.w <= 800.0);
        assert!(l.tiles.iter().all(|t| t.plate[1] == l.tiles[0].plate[1]));
        let l = card_layout(&[1.6; 12], 800.0);
        assert!(l.w <= 800.0 && l.tiles.last().unwrap().plate[1] > l.tiles[0].plate[1]);
        // Odd aspects (0, infinity) break nothing
        let l = card_layout(&[0.0, f32::INFINITY, f32::NAN], 1900.0);
        assert!(l.tiles.iter().all(|t| t.thumb.iter().all(|v| v.is_finite()) && t.thumb[2] > t.thumb[0]));
        assert!(card_layout(&[], 1900.0).tiles.is_empty());
    }

    #[test]
    fn preview_stays_on_screen() {
        let work = (0, 0, 1920, 1040);
        // Centered over the icon
        assert_eq!(place_card(960, 900, 400, 200, work, 12), (760, 700));
        // Against the edges without leaving the screen
        assert_eq!(place_card(30, 900, 400, 200, work, 12), (12, 700));
        assert_eq!(place_card(1910, 900, 400, 200, work, 12), (1920 - 12 - 400, 700));
        // Wider than the screen: centered on it; taller: at the very top
        assert_eq!(place_card(100, 900, 2000, 200, work, 12).0, -40);
        assert_eq!(place_card(960, 300, 400, 600, work, 12).1, 12);
        // A second monitor on the left (negative coordinates)
        assert_eq!(place_card(-1900, 900, 400, 200, (-1920, 0, 0, 1040), 12), (-1908, 700));
    }

    #[test]
    fn dropping_files() {
        // Opening with an app: copy, or link if the source can't copy; never move
        assert_eq!(drop_effect(DropAt::Open, 1 | 2 | 4), 1);
        assert_eq!(drop_effect(DropAt::Open, 4), 4);
        assert_eq!(drop_effect(DropAt::Open, 2), 0);
        // Recycle Bin: move only; empty area: nothing
        assert_eq!(drop_effect(DropAt::Trash, 1 | 2 | 4), 2);
        assert_eq!(drop_effect(DropAt::Trash, 1), 0);
        assert_eq!(drop_effect(DropAt::Nothing, 7), 0);
        assert!(DROP_RAISE >= 700 && DROP_RAISE <= 1000);
        // Command-line quoting
        assert_eq!(quote_arg("C:\\a b\\c.txt"), "\"C:\\a b\\c.txt\"");
        assert_eq!(quote_arg("C:\\carpeta\\"), "\"C:\\carpeta\\\\\"");
        assert_eq!(quote_arg("D:\\"), "\"D:\\\\\"");
        let v = vec!["C:\\uno.txt".to_string(), "C:\\dos y tres.txt".to_string(), "C:\\cuatro.txt".to_string()];
        assert_eq!(quote_args(&v, 1000), "\"C:\\uno.txt\" \"C:\\dos y tres.txt\" \"C:\\cuatro.txt\"");
        assert_eq!(quote_args(&v, 35), "\"C:\\uno.txt\" \"C:\\dos y tres.txt\"");
        assert_eq!(quote_args(&[], 100), "");
        // Recycle Bin: only full paths, never a whole drive
        // A Dock folder: newest first, no hidden files or partial downloads, counts what doesn't fit
        let v = vec![("viejo.txt".to_string(), 10, false), ("nuevo.pdf".into(), 30, false), ("desktop.ini".into(), 99, false), ("peli.mkv.crdownload".into(), 98, false), ("Fotos".into(), 20, true)];
        assert_eq!(stack_pick(v.clone(), 12), (vec![("nuevo.pdf".to_string(), false), ("Fotos".into(), true), ("viejo.txt".into(), false)], 0));
        assert_eq!(stack_pick(v, 2).1, 1);
        assert!(recyclable("C:\\Users\\x\\a.txt") && recyclable("C:\\Users\\x\\carpeta\\") && recyclable("\\\\srv\\recurso\\a.txt"));
        assert!(!recyclable("C:\\") && !recyclable("C:") && !recyclable("a.txt") && !recyclable("C:\\*.txt") && !recyclable("\\\\srv\\recurso") && !recyclable(""));
        // Explorer: opens the folder or selects the file
        assert_eq!(explorer_args("C:\\x", true), "\"C:\\x\"");
        assert_eq!(explorer_args("C:\\x\\a.txt", false), "/select,\"C:\\x\\a.txt\"");
    }
}
