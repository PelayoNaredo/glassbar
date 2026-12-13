//! Qué enseña la barra de menús, en qué lado y en qué orden, y cómo se ve la batería.
//!
//! En config.ini: `barra_izquierda` y `barra_derecha` (claves separadas por comas, en el orden en que se
//! ven, de izquierda a derecha), `barra_ocultos` (los que no se enseñan) y `bateria_porcentaje`
//! (`icono`, `ambos` o `numero`). El Bluetooth sigue usando su propia opción (`bluetooth_barra`).

use crate::sys;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item { App, Clock, User, Weather, Desktop, Bluetooth, Wifi, Battery, Tray, Search, Claude, Codex, Gemini, OpenCode, Scripts, Net, Sys }

impl Item {
    pub const ALL: [Item; 17] = [Item::Scripts, Item::App, Item::Clock, Item::User, Item::Weather, Item::Desktop, Item::Bluetooth, Item::Wifi, Item::Battery, Item::Tray, Item::Search, Item::Claude, Item::Codex, Item::Gemini, Item::OpenCode, Item::Net, Item::Sys];

    pub fn key(self) -> &'static str {
        match self {
            Item::App => "app", Item::Clock => "reloj", Item::User => "usuario", Item::Weather => "tiempo",
            Item::Desktop => "escritorio", Item::Bluetooth => "bluetooth", Item::Wifi => "red", Item::Battery => "bateria",
            Item::Tray => "ocultos", Item::Search => "buscar", Item::Claude => "claude",
            Item::Codex => "codex", Item::Gemini => "gemini", Item::OpenCode => "opencode",
            Item::Scripts => "scripts", Item::Net => "velocidad", Item::Sys => "cpu",
        }
    }
    fn from_key(s: &str) -> Option<Item> { Item::ALL.into_iter().find(|i| i.key().eq_ignore_ascii_case(s.trim())) }

    /// Nombre en Configuración (en español: se traduce al pintarlo).
    pub fn name(self) -> &'static str {
        match self {
            Item::App => "Nombre de la app activa", Item::Clock => "Fecha y hora", Item::User => "Usuario",
            Item::Weather => "Tiempo", Item::Desktop => "Mostrar el escritorio", Item::Bluetooth => "Bluetooth",
            Item::Wifi => "Red", Item::Battery => "Batería", Item::Tray => "Iconos ocultos", Item::Search => "Buscar",
            Item::Claude => "Claude", Item::Codex => "Codex", Item::Gemini => "Gemini", Item::OpenCode => "OpenCode",
            Item::Scripts => "Scripts", Item::Net => "Velocidad de red", Item::Sys => "Procesador y memoria",
        }
    }
}

/// Lados de la barra. El centro es de la isla (música, avisos, temporizador), así que no se ofrece.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side { Left, Right }

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Layout {
    /// Cada lado en el orden en que se ve, de izquierda a derecha (ocultos incluidos: guardan su sitio).
    pub left: Vec<Item>,
    pub right: Vec<Item>,
    pub hidden: Vec<Item>,
}

impl Default for Layout {
    fn default() -> Self {
        use Item::*;
        Layout { left: vec![App], right: vec![Scripts, Claude, Codex, Gemini, OpenCode, Net, Sys, Search, Tray, Battery, Wifi, Bluetooth, Desktop, Weather, User, Clock], hidden: vec![Net, Sys] }
    }
}

impl Layout {
    /// Lee las listas de config.ini. Lo que falte vuelve a su lado de siempre; lo repetido o desconocido se ignora.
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
        // Los que no estaban en ninguna lista: a su lado de siempre (a la izquierda, al final; a la derecha, delante)
        for i in Item::ALL {
            if out.has(i) { continue; }
            if def.left.contains(&i) { out.left.push(i); continue; }
            // Los asistentes nuevos, junto al último asistente que ya estuviera (y si no, delante)
            let ia = |x: &Item| matches!(x, Item::Claude | Item::Codex | Item::Gemini | Item::OpenCode);
            if ia(&i) {
                for side in [&mut out.right, &mut out.left] {
                    if let Some(p) = side.iter().rposition(ia) { side.insert(p + 1, i); break; }
                }
                if out.has(i) { continue; }
            }
            out.right.insert(0, i);
        }
        // La velocidad de red y la CPU llegaron ocultas: una lista guardada antes de ellas (sin «v2») no las enseña
        let v2 = hidden.is_some_and(|s| s.split(',').any(|t| t.trim() == "v2"));
        out.hidden = list(hidden).unwrap_or_default();
        if !v2 { for i in [Item::Net, Item::Sys] { if !out.hidden.contains(&i) { out.hidden.push(i); } } }
        out.hidden.dedup();
        out
    }

    fn has(&self, i: Item) -> bool { self.left.contains(&i) || self.right.contains(&i) }
    pub fn side_of(&self, i: Item) -> Side { if self.left.contains(&i) { Side::Left } else { Side::Right } }
    pub fn shown(&self, i: Item) -> bool { !self.hidden.contains(&i) }
    fn list_mut(&mut self, s: Side) -> &mut Vec<Item> { match s { Side::Left => &mut self.left, Side::Right => &mut self.right } }

    /// Mueve un elemento un puesto dentro de su lado (`-1` = hacia la izquierda).
    pub fn moved(mut self, i: Item, d: i32) -> Layout {
        let v = self.list_mut(self.side_of(i));
        if let Some(p) = v.iter().position(|x| *x == i) {
            let q = p as i32 + d;
            if q >= 0 && (q as usize) < v.len() { v.swap(p, q as usize); }
        }
        self
    }

    /// Lo pasa al otro lado, a la punta que da al centro (junto a la isla).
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

static CACHE: Mutex<Option<Layout>> = Mutex::new(None);

/// La disposición de ahora (leída de config.ini una vez; el Bluetooth, de su propia opción).
pub fn layout() -> Layout {
    let mut c = CACHE.lock().unwrap();
    let mut l = c.get_or_insert_with(|| {
        Layout::parse(sys::config_value("barra_izquierda").as_deref(), sys::config_value("barra_derecha").as_deref(), sys::config_value("barra_ocultos").as_deref())
    }).clone();
    l.hidden.retain(|i| *i != Item::Bluetooth);
    if !crate::bluetooth::bar_opt() { l.hidden.push(Item::Bluetooth); }
    l
}

/// Guarda una disposición y repinta la barra.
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
    // «v2»: la lista ya conoce la velocidad de red y la CPU (vacía también se guarda, para no volver a ocultarlas)
    let j = Layout::join(&hid);
    sys::set_config_value("barra_ocultos", &if j.is_empty() { "v2".to_string() } else { format!("{j},v2") });
    *CACHE.lock().unwrap() = Some(l);
    crate::repaint_bar();
}

/// Vuelve a la barra de siempre (todo a la vista y en su sitio).
pub fn reset() { save(Layout::default().with_shown(Item::Bluetooth, true)); }

// ---------------------------------------------------------------- batería
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Bat { #[default] Icon, Both, Number }

impl Bat {
    pub const ALL: [Bat; 3] = [Bat::Icon, Bat::Both, Bat::Number];
    fn key(self) -> &'static str { match self { Bat::Icon => "icono", Bat::Both => "ambos", Bat::Number => "numero" } }
}

/// 0 = sin leer; si no, 1 + posición en `Bat::ALL`.
static BAT: AtomicU8 = AtomicU8::new(0);

pub fn battery() -> Bat {
    let v = BAT.load(Ordering::Relaxed);
    if v > 0 { return Bat::ALL[(v - 1) as usize]; }
    let b = sys::config_value("bateria_porcentaje").and_then(|s| Bat::ALL.into_iter().find(|b| b.key().eq_ignore_ascii_case(s.trim()))).unwrap_or(Bat::Icon);
    BAT.store(1 + Bat::ALL.iter().position(|x| *x == b).unwrap_or(0) as u8, Ordering::Relaxed);
    b
}

/// Reloj de la barra: 24 h o 12 h (con a. m. / p. m.)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Hora { #[default] H24, H12 }
impl Hora { pub const ALL: [Hora; 2] = [Hora::H24, Hora::H12]; }

/// Qué fecha va delante de la hora
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Fecha { #[default] Completa, Dia, Nada }
impl Fecha {
    pub const ALL: [Fecha; 3] = [Fecha::Completa, Fecha::Dia, Fecha::Nada];
    fn key(self) -> &'static str { match self { Fecha::Completa => "completa", Fecha::Dia => "dia", Fecha::Nada => "nada" } }
}

static HORA: AtomicU8 = AtomicU8::new(0);
static FECHA: AtomicU8 = AtomicU8::new(0);

pub fn hora() -> Hora {
    let v = HORA.load(Ordering::Relaxed);
    if v > 0 { return Hora::ALL[(v - 1) as usize]; }
    let h = if sys::config_value("reloj_formato").is_some_and(|s| s.trim() == "12") { Hora::H12 } else { Hora::H24 };
    HORA.store(1 + h as u8, Ordering::Relaxed);
    h
}

pub fn set_hora(h: Hora) {
    HORA.store(1 + h as u8, Ordering::Relaxed);
    if h == Hora::H24 { sys::remove_config_value("reloj_formato"); } else { sys::set_config_value("reloj_formato", "12"); }
    crate::repaint_bars();
}

pub fn fecha() -> Fecha {
    let v = FECHA.load(Ordering::Relaxed);
    if v > 0 { return Fecha::ALL[(v - 1) as usize]; }
    let f = sys::config_value("reloj_fecha").and_then(|s| Fecha::ALL.into_iter().find(|f| f.key().eq_ignore_ascii_case(s.trim()))).unwrap_or(Fecha::Completa);
    FECHA.store(1 + f as u8, Ordering::Relaxed);
    f
}

pub fn set_fecha(f: Fecha) {
    FECHA.store(1 + f as u8, Ordering::Relaxed);
    if f == Fecha::Completa { sys::remove_config_value("reloj_fecha"); } else { sys::set_config_value("reloj_fecha", f.key()); }
    crate::repaint_bars();
}

pub fn set_battery(b: Bat) {
    BAT.store(1 + Bat::ALL.iter().position(|x| *x == b).unwrap_or(0) as u8, Ordering::Relaxed);
    if b == Bat::Icon { sys::remove_config_value("bateria_porcentaje"); } else { sys::set_config_value("bateria_porcentaje", b.key()); }
    crate::repaint_bar();
}

// ---------------------------------------------------------------- velocidad de red y CPU
/// Lo último medido: CPU y memoria (%), bajada y subida (bytes/s).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Uso { pub cpu: f32, pub ram: f32, pub down: f32, pub up: f32 }

static USO: Mutex<Option<Uso>> = Mutex::new(None);
static USO_HILO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// La medida de ahora, si alguno de los dos está en la barra (el hilo arranca la primera vez que se pide).
pub fn uso() -> Option<Uso> {
    let l = layout();
    if !l.shown(Item::Net) && !l.shown(Item::Sys) { return None; }
    if sys::demo() { return Some(Uso { cpu: 14.0, ram: 62.0, down: 1_840_000.0, up: 210_000.0 }); }
    if !USO_HILO.swap(true, Ordering::Relaxed) { std::thread::spawn(hilo_uso); }
    *USO.lock().unwrap()
}

/// Cada 2 s, solo mientras alguno se vea; repinta las barras si la cifra que se lee cambió.
fn hilo_uso() {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut prev: Option<(Option<(u64, u64)>, (u64, u64), std::time::Instant)> = None;
    loop {
        let l = layout();
        if !l.shown(Item::Net) && !l.shown(Item::Sys) {
            prev = None;
            std::thread::sleep(std::time::Duration::from_secs(2));
            continue;
        }
        let (cpu_t, net, t) = (crate::deskdata::sys_times(), crate::deskdata::net_bytes(), std::time::Instant::now());
        if let Some((c0, n0, t0)) = prev {
            let secs = t0.elapsed().as_secs_f32().max(0.2);
            let cpu = match (c0, cpu_t) { (Some((i0, a0)), Some((i1, a1))) if a1 > a0 => (1.0 - (i1 - i0) as f32 / (a1 - a0) as f32).clamp(0.0, 1.0) * 100.0, _ => 0.0 };
            let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
            unsafe { let _ = GlobalMemoryStatusEx(&mut m); }
            let u = Uso { cpu, ram: m.dwMemoryLoad as f32, down: net.0.saturating_sub(n0.0) as f32 / secs, up: net.1.saturating_sub(n0.1) as f32 / secs };
            let antes = USO.lock().unwrap().replace(u);
            if antes.map(textos) != Some(textos(u)) { crate::repaint_bars(); }
        }
        prev = Some((cpu_t, net, t));
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

/// Velocidad corta para la barra: «0 K», «840 K», «1,8 M» (bytes por segundo).
pub fn rapidez(bps: f32) -> String {
    if bps >= 1e6 {
        let s = if bps >= 1e8 { format!("{:.0} M", bps / 1e6) } else { format!("{:.1} M", bps / 1e6) };
        if crate::i18n::coma() { s.replace('.', ",") } else { s }
    } else { format!("{:.0} K", (bps / 1e3).floor()) }
}

/// (red, [procesador, memoria]) tal como se pintan (las dos cifras van detrás de su iconito, no de «CPU» y «RAM»).
pub fn textos(u: Uso) -> (String, [String; 2]) {
    (format!("\u{2193} {}  \u{2191} {}", rapidez(u.down), rapidez(u.up)), [format!("{:.0}%", u.cpu), format!("{:.0}%", u.ram)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use Item::*;

    #[test]
    fn sin_nada_es_la_de_siempre() {
        assert_eq!(Layout::parse(None, None, None), Layout::default());
    }

    #[test]
    fn lo_que_falta_vuelve_a_su_lado() {
        let l = Layout::parse(Some("reloj"), Some("claude,claude,nada,app"), Some("buscar"));
        assert_eq!(l.left[0], Clock);
        // app estaba en la derecha (se respeta); el resto vuelve a la derecha
        assert!(l.right.contains(&App) && l.right.contains(&Wifi) && !l.left.contains(&App));
        assert_eq!(l.left.len() + l.right.len(), Item::ALL.len());
        assert!(!l.shown(Search) && l.shown(Wifi));
    }

    #[test]
    fn los_asistentes_nuevos_van_junto_a_claude() {
        // Una barra guardada antes de que existieran Codex, Gemini y OpenCode
        let l = Layout::parse(Some("app"), Some("buscar,claude,red,reloj"), None);
        let c = l.right.iter().position(|i| *i == Claude).unwrap();
        assert_eq!(&l.right[c..c + 4], &[Claude, Codex, Gemini, OpenCode]);
        assert_eq!(l.left.len() + l.right.len(), Item::ALL.len());
        // Con Claude a la izquierda, a su lado también
        let l = Layout::parse(Some("app,claude"), Some("reloj"), None);
        assert_eq!(l.left, vec![App, Claude, Codex, Gemini, OpenCode]);
    }

    #[test]
    fn mover_y_cambiar_de_lado() {
        let l = Layout::default().moved(Clock, -1);
        assert_eq!(&l.right[l.right.len() - 2..], &[Clock, User]);
        // En la punta no se sale
        let l2 = Layout::default().moved(Claude, -1);
        assert_eq!(l2.right[0], Claude);
        let l3 = Layout::default().swapped(Clock);
        assert_eq!(l3.left, vec![App, Clock]);
        let l4 = l3.swapped(App);
        assert_eq!(l4.left, vec![Clock]);
        assert_eq!(l4.right[0], App);
    }

    #[test]
    fn red_y_cpu_llegan_ocultas() {
        // Barra guardada antes de que existieran: ocultas, aunque hubiera otros ocultos
        let l = Layout::parse(None, None, Some("buscar"));
        assert!(!l.shown(Net) && !l.shown(Sys) && !l.shown(Search));
        // Guardada ya con «v2»: lo que diga la lista
        let l = Layout::parse(None, None, Some("v2"));
        assert!(l.shown(Net) && l.shown(Sys));
        let l = Layout::parse(None, None, Some("cpu,v2"));
        assert!(l.shown(Net) && !l.shown(Sys));
        assert!(!Layout::default().shown(Net));
    }

    #[test]
    fn velocidad_corta() {
        assert_eq!(rapidez(400.0), "0 K");
        assert_eq!(rapidez(840_500.0), "840 K");
        assert!(rapidez(1_840_000.0).starts_with("1") && rapidez(1_840_000.0).ends_with(" M"));
        assert_eq!(rapidez(250_000_000.0), "250 M");
    }

    #[test]
    fn ocultar_y_volver() {
        let l = Layout::default().with_shown(User, false);
        assert!(!l.shown(User));
        assert!(l.with_shown(User, true).shown(User));
    }
}
