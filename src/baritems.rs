//! Qué enseña la barra de menús, en qué lado y en qué orden, y cómo se ve la batería.
//!
//! En config.ini: `barra_izquierda` y `barra_derecha` (claves separadas por comas, en el orden en que se
//! ven, de izquierda a derecha), `barra_ocultos` (los que no se enseñan) y `bateria_porcentaje`
//! (`icono`, `ambos` o `numero`). El Bluetooth sigue usando su propia opción (`bluetooth_barra`).

use crate::sys;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Item { App, Clock, User, Weather, Desktop, Bluetooth, Wifi, Battery, Tray, Search, Claude, Codex, Gemini, OpenCode, Scripts, Net, Sys, Teclado, Escritorios, Energia, Luz, Vpn, Suena, Sep1, Sep2, Hueco, Ci }

impl Item {
    pub const ALL: [Item; 27] = [Item::Scripts, Item::App, Item::Clock, Item::User, Item::Weather, Item::Desktop, Item::Bluetooth, Item::Wifi, Item::Battery, Item::Tray, Item::Search, Item::Claude, Item::Codex, Item::Gemini, Item::OpenCode, Item::Net, Item::Sys, Item::Teclado, Item::Escritorios, Item::Energia, Item::Luz, Item::Vpn, Item::Suena, Item::Sep1, Item::Sep2, Item::Hueco, Item::Ci];

    pub fn key(self) -> &'static str {
        match self {
            Item::App => "app", Item::Clock => "reloj", Item::User => "usuario", Item::Weather => "tiempo",
            Item::Desktop => "escritorio", Item::Bluetooth => "bluetooth", Item::Wifi => "red", Item::Battery => "bateria",
            Item::Tray => "ocultos", Item::Search => "buscar", Item::Claude => "claude",
            Item::Codex => "codex", Item::Gemini => "gemini", Item::OpenCode => "opencode",
            Item::Scripts => "scripts", Item::Net => "velocidad", Item::Sys => "cpu", Item::Teclado => "teclado", Item::Escritorios => "escritorios", Item::Energia => "energia", Item::Luz => "luz", Item::Vpn => "vpn", Item::Suena => "suena", Item::Sep1 => "separador1", Item::Sep2 => "separador2", Item::Hueco => "espacio", Item::Ci => "ci",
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
            Item::Scripts => "Scripts", Item::Net => "Velocidad de red", Item::Sys => "Procesador y memoria", Item::Teclado => "Idioma del teclado", Item::Escritorios => "Escritorio virtual", Item::Energia => "Modo de energía", Item::Luz => "Luz nocturna", Item::Vpn => "VPN", Item::Suena => "Ahora suena", Item::Sep1 => "Separador", Item::Sep2 => "Otro separador", Item::Hueco => "Espacio", Item::Ci => "GitHub Actions",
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
        Layout { left: vec![App], right: vec![Scripts, Claude, Codex, Gemini, OpenCode, Suena, Net, Sys, Search, Tray, Teclado, Escritorios, Vpn, Luz, Energia, Ci, Sep1, Sep2, Hueco, Battery, Wifi, Bluetooth, Desktop, Weather, User, Clock], hidden: vec![Net, Sys, Teclado, Escritorios, Energia, Luz, Vpn, Suena, Sep1, Sep2, Hueco, Ci] }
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
        // Los elementos nuevos llegan ocultos: una lista guardada antes de ellos («vN» más bajo) no los enseña
        let v = hidden.map_or(0, |s| s.split(',').filter_map(|t| t.trim().strip_prefix('v')?.parse::<u8>().ok()).max().unwrap_or(0));
        out.hidden = list(hidden).unwrap_or_default();
        for (desde, i) in NUEVOS { if v < desde && !out.hidden.contains(&i) { out.hidden.push(i); } }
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

/// Elementos que llegaron después, ocultos de salida: (versión de la lista que ya los conoce, elemento).
const NUEVOS: [(u8, Item); 12] = [(2, Item::Net), (2, Item::Sys), (3, Item::Teclado), (3, Item::Escritorios), (4, Item::Energia), (4, Item::Luz), (4, Item::Vpn), (5, Item::Suena), (6, Item::Sep1), (6, Item::Sep2), (6, Item::Hueco), (7, Item::Ci)];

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
    let v = format!("v{}", NUEVOS.iter().map(|x| x.0).max().unwrap_or(2));
    sys::set_config_value("barra_ocultos", &if j.is_empty() { v } else { format!("{j},{v}") });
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

// ---------------------------------------------------------------- reloj: segundos, segundo reloj y formato propio
/// (segundos, ciudad del segundo reloj, formato propio), leídos de config.ini una vez.
static RELOJ: Mutex<Option<(bool, Option<String>, Option<String>)>> = Mutex::new(None);

fn reloj() -> (bool, Option<String>, Option<String>) {
    RELOJ.lock().unwrap().get_or_insert_with(|| (
        sys::config_value("reloj_segundos").is_some_and(|s| s.trim() == "1"),
        sys::config_value("reloj_zona2").filter(|s| !s.trim().is_empty()),
        sys::config_value("reloj_patron").filter(|s| !s.trim().is_empty()),
    )).clone()
}

pub fn segundos() -> bool { reloj().0 }
pub fn zona2() -> Option<String> { reloj().1 }
pub fn patron() -> Option<String> { reloj().2 }

fn guarda(k: &str, v: Option<&str>) {
    match v { Some(v) => sys::set_config_value(k, v), None => sys::remove_config_value(k) }
    *RELOJ.lock().unwrap() = None;
    crate::repaint_bars();
}
pub fn set_segundos(on: bool) { guarda("reloj_segundos", on.then_some("1")); }
pub fn set_zona2(c: Option<&str>) { guarda("reloj_zona2", c); }
pub fn set_patron(p: Option<&str>) { guarda("reloj_patron", p); }

/// Fecha y hora con un patrón propio: `ddd` (día de la semana), `d`/`dd`, `MMM` (mes), `M`/`MM`, `yy`/`yyyy`,
/// `H`/`HH` (24 h), `h`/`hh` (12 h), `mm`, `ss`, `tt` (a. m. / p. m.). Lo demás sale tal cual.
pub fn con_patron(p: &str, wd: usize, y: u16, mo: u16, d: u16, h: u16, mi: u16, s: u16, en: bool) -> String {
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

// ---------------------------------------------------------------- isla: sitio, forma y borde
/// (sitio 0 centro / 1 izquierda / 2 derecha, forma 0 píldora / 1 redondeada, ¿borde y brillo?)
static ISLA: Mutex<Option<(usize, usize, bool)>> = Mutex::new(None);
fn isla() -> (usize, usize, bool) {
    *ISLA.lock().unwrap().get_or_insert_with(|| {
        let n = |k: &str, max: usize| sys::config_value(k).and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v <= max).unwrap_or(0);
        (n("isla_sitio", 2), n("isla_forma", 1), !sys::config_value("isla_borde").is_some_and(|v| v.trim() == "no"))
    })
}
pub fn isla_sitio() -> usize { isla().0 }
pub fn isla_forma() -> usize { isla().1 }
pub fn isla_borde() -> bool { isla().2 }
fn isla_guarda(k: &str, v: Option<String>) { match v { Some(v) => sys::set_config_value(k, &v), None => sys::remove_config_value(k) }; *ISLA.lock().unwrap() = None; crate::repaint_bars(); }
pub fn set_isla_sitio(i: usize) { isla_guarda("isla_sitio", (i != 0).then(|| i.to_string())); }
pub fn set_isla_forma(i: usize) { isla_guarda("isla_forma", (i != 0).then(|| i.to_string())); }
pub fn set_isla_borde(on: bool) { isla_guarda("isla_borde", (!on).then(|| "no".into())); }

// ---------------------------------------------------------------- velo y título de la ventana
/// Fuerza del velo oscuro bajo la barra: (nombre, multiplicador).
pub const VELOS: [(&str, f32); 4] = [("Nada", 0.0), ("Suave", 0.5), ("Normal", 1.0), ("Fuerte", 1.8)];
static VELO_TIT: Mutex<Option<(usize, bool)>> = Mutex::new(None);
fn velo_tit() -> (usize, bool) {
    *VELO_TIT.lock().unwrap().get_or_insert_with(|| (
        sys::config_value("barra_velo").and_then(|v| v.trim().parse::<usize>().ok()).filter(|v| *v < 4).unwrap_or(2),
        sys::config_value("barra_titulo").is_some_and(|v| v.trim() == "1"),
    ))
}
pub fn velo() -> usize { velo_tit().0 }
pub fn set_velo(i: usize) { if i == 2 { sys::remove_config_value("barra_velo") } else { sys::set_config_value("barra_velo", &i.to_string()) }; *VELO_TIT.lock().unwrap() = None; crate::repaint_bars(); }
/// Color del velo: 0 neutro (negro o blanco según la tinta), 1 teñido del acento.
static VELO_COLOR: Mutex<Option<usize>> = Mutex::new(None);
pub fn velo_color() -> usize {
    *VELO_COLOR.lock().unwrap().get_or_insert_with(|| sys::config_value("barra_velo_color").is_some_and(|v| v.trim() == "1") as usize)
}
pub fn set_velo_color(i: usize) {
    if i == 1 { sys::set_config_value("barra_velo_color", "1") } else { sys::remove_config_value("barra_velo_color") };
    *VELO_COLOR.lock().unwrap() = None;
    crate::repaint_bars();
}
/// ¿Título de la ventana activa junto al nombre de la app?
pub fn titulo() -> bool { velo_tit().1 }
pub fn set_titulo(on: bool) { if on { sys::set_config_value("barra_titulo", "1") } else { sys::remove_config_value("barra_titulo") }; *VELO_TIT.lock().unwrap() = None; crate::repaint_bars(); }

/// Lo que el título añade al nombre de la app: sin el « - Chrome» del final y sin repetir el nombre.
pub fn titulo_limpio(titulo: &str, app: &str) -> Option<String> {
    let mut t = titulo.trim().to_string();
    let al = app.to_lowercase();
    for sep in [" - ", " — ", " – ", " | "] {
        if let Some(i) = t.rfind(sep) {
            let cola = t[i + sep.len()..].to_lowercase();
            if !al.is_empty() && (cola.contains(&al) || al.contains(&cola)) { t.truncate(i); break; }
        }
    }
    let t = t.trim();
    if t.is_empty() || t.eq_ignore_ascii_case(app) { return None; }
    // Corto: la barra no es la barra de título
    Some(if t.chars().count() > 46 { t.chars().take(45).collect::<String>().trim_end().to_string() + "…" } else { t.to_string() })
}

// ---------------------------------------------------------------- gestos sobre la barra
/// Qué hace la rueda fuera de la isla (en la isla sigue siendo el volumen).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rueda { Nada, Volumen, Brillo, Escritorio }
impl Rueda { pub const ALL: [Rueda; 4] = [Rueda::Nada, Rueda::Volumen, Rueda::Brillo, Rueda::Escritorio]; }

/// Qué hace un doble clic o un clic central en un hueco vacío de la barra.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Gesto { Nada, Maximizar, Escritorio, Mision }
impl Gesto { pub const ALL: [Gesto; 4] = [Gesto::Nada, Gesto::Maximizar, Gesto::Escritorio, Gesto::Mision]; }

const CLAVES_RUEDA: [&str; 4] = ["nada", "volumen", "brillo", "escritorio"];
const CLAVES_GESTO: [&str; 4] = ["nada", "maximizar", "escritorio", "mision"];

fn elegido(k: &str, claves: &[&str]) -> usize { sys::config_value(k).and_then(|v| claves.iter().position(|c| c.eq_ignore_ascii_case(v.trim()))).unwrap_or(0) }
fn guardar_opcion(k: &str, claves: &[&str], i: usize) { if i == 0 { sys::remove_config_value(k); } else { sys::set_config_value(k, claves[i]); } }

pub fn rueda() -> Rueda { Rueda::ALL[elegido("barra_rueda", &CLAVES_RUEDA)] }
pub fn set_rueda(r: Rueda) { guardar_opcion("barra_rueda", &CLAVES_RUEDA, Rueda::ALL.iter().position(|x| *x == r).unwrap_or(0)); }
pub fn doble() -> Gesto { Gesto::ALL[elegido("barra_doble", &CLAVES_GESTO)] }
pub fn set_doble(g: Gesto) { guardar_opcion("barra_doble", &CLAVES_GESTO, Gesto::ALL.iter().position(|x| *x == g).unwrap_or(0)); }
pub fn central() -> Gesto { Gesto::ALL[elegido("barra_central", &CLAVES_GESTO)] }
pub fn set_central(g: Gesto) { guardar_opcion("barra_central", &CLAVES_GESTO, Gesto::ALL.iter().position(|x| *x == g).unwrap_or(0)); }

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
    fn titulo_sin_la_app() {
        assert_eq!(titulo_limpio("Bandeja de entrada - Gmail - Google Chrome", "Google Chrome").as_deref(), Some("Bandeja de entrada - Gmail"));
        assert_eq!(titulo_limpio("main.rs — macbar — Visual Studio Code", "Visual Studio Code").as_deref(), Some("main.rs — macbar"));
        assert_eq!(titulo_limpio("Explorador de archivos", "Explorador de archivos"), None);
        assert_eq!(titulo_limpio("  ", "Notepad"), None);
        assert!(titulo_limpio(&"x".repeat(80), "App").unwrap().ends_with('…'));
    }

    #[test]
    fn reloj_con_patron() {
        // Domingo 13 de diciembre de 2026, 09:05:07
        assert_eq!(con_patron("HH:mm:ss", 0, 2026, 12, 13, 9, 5, 7, false), "09:05:07");
        assert_eq!(con_patron("d/M/yy H:mm", 0, 2026, 12, 13, 9, 5, 7, false), "13/12/26 9:05");
        assert_eq!(con_patron("dd.MM.yyyy", 0, 2026, 1, 3, 9, 5, 7, false), "03.01.2026");
        assert_eq!(con_patron("h:mm tt", 0, 2026, 12, 13, 21, 5, 7, true), "9:05 PM");
        assert!(con_patron("ddd d MMM", 0, 2026, 12, 13, 9, 5, 7, false).contains(" 13 "));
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
