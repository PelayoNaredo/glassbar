//! Perfiles de widgets: disposiciones completas guardadas (qué widgets están puestos, con qué tamaño,
//! diseño, sitio y si están fijados). No son los perfiles generales de Glassbar (`profiles.rs`, que
//! reinician la app): esto solo cambia los widgets, con la vista previa del orden y animación.
//!
//! - Seis predefinidos («Esencial», «Productividad», «Música», «Información», «Panel completo» y
//!   «Mínimo») y los del usuario, en `%APPDATA%\glassbar\widgets_perfiles.ini` (widgets.ini no se toca).
//! - El sitio se guarda en celdas de la rejilla (170 + 20 DIP) dentro del bloque, más el anclaje (la
//!   esquina más cercana) y la distancia del bloque a esa esquina: así vale en otras resoluciones y DPI.
//!   Si no cabe (pantalla pequeña), se adapta con el empaquetado de «Ordenar widgets».
//! - Aplicar: los que sobran se desvanecen, los nuevos aparecen y los que siguen viajan (o cambian de
//!   tamaño) con el muelle. «Deshacer orden» vuelve a la disposición completa de antes.
//!
//! Prueba visual: `MACBAR_WPROFILE=productividad` lo aplica a los 2 s y `MACBAR_WPROFILE=productividad,preview`
//! enseña su vista previa (sin escribir widgets.ini ni los perfiles).

use super::*;
use crate::desk::grid;

/// Un widget de un perfil: clase, tamaño, diseño, esquina en celdas dentro del bloque y si va fijado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PW { pub kind: Kind, pub sz: Sz, pub var: usize, pub x: f32, pub y: f32, pub pin: bool }

/// Un perfil de widgets.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Perfil {
    /// Nombre (el de los predefinidos, en español: se traduce al enseñarlo)
    pub name: String,
    pub builtin: bool,
    /// Esquina (o lado) desde la que se coloca el bloque y distancia a ella en celdas
    pub anchor: Anchor,
    pub off: (f32, f32),
    /// Con zona, se reparte siempre con el empaquetado (p. ej. «Toda la pantalla»)
    pub zone: Option<Zone>,
    pub items: Vec<PW>,
}

/// Nombres de los predefinidos (en español, como claves de la traducción).
const BUILTIN_NAMES: [&str; 6] = ["Esencial", "Productividad", "Música", "Información", "Panel completo", "Mínimo"];

impl Perfil {
    /// Nombre para enseñar.
    pub fn label(&self) -> String {
        match BUILTIN_NAMES.iter().find(|n| self.builtin && **n == self.name) { Some(n) => i18n::t(*n).to_string(), None => self.name.clone() }
    }
    /// Nombre en inglés (para buscar en los dos idiomas).
    fn name_en(&self) -> String {
        if !self.builtin { return self.name.clone(); }
        crate::i18n_tabla::EN.iter().find(|(es, _)| *es == self.name).map(|(_, e)| e.to_string()).unwrap_or_else(|| self.name.clone())
    }
}

/// Estado completo de un widget en una disposición: lo que hay que dejar puesto (`r` = sitio, o `None`
/// si no se ve) con su tamaño, diseño y fijado.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Target { pub kind: Kind, pub sz: Sz, pub var: usize, pub pin: bool, pub r: Option<RECT> }

// ---------------------------------------------------------------- predefinidos
fn w(kind: Kind, sz: Sz, var: usize, x: f32, y: f32) -> PW { PW { kind, sz, var, x, y, pin: false } }

/// Los predefinidos, pensados para quedar compactos (bloques rectangulares sin huecos o con uno solo en la
/// esquina) y caber en 1920×1080 al 100 % y en 2560×1600 al 150 % (cinco filas y diez columnas).
pub(crate) fn builtins() -> Vec<Perfil> {
    use Kind::*;
    use Sz::*;
    let p = |name: &str, anchor: Anchor, zone: Option<Zone>, items: Vec<PW>| Perfil { name: name.into(), builtin: true, anchor, off: (0.0, 0.0), zone, items };
    vec![
        // 3×2: el tiempo con cielo y el calendario de hoy arriba; la música en vinilo y los anillos del sistema
        p("Esencial", Anchor::TopRight, None, vec![
            w(Weather, Mediano, 1, 0.0, 0.0), w(Calendar, Pequeno, 1, 2.0, 0.0),
            w(Music, Mediano, 2, 0.0, 1.0), w(System, Pequeno, 1, 2.0, 1.0),
        ]),
        // 5×3 sin huecos: mes y proyectos en grande con las tareas en medio; debajo relojes, cuenta atrás y sistema
        p("Productividad", Anchor::TopLeft, None, vec![
            w(Calendar, Grande, 0, 0.0, 0.0), w(Todo, Alto, 0, 2.0, 0.0), w(Projects, Grande, 0, 3.0, 0.0),
            w(Clocks, Mediano, 0, 0.0, 2.0), w(Countdown, Pequeno, 0, 2.0, 2.0), w(System, Mediano, 1, 3.0, 2.0),
        ]),
        // 5×3 con un hueco en la esquina: vinilo en grande, el visualizador de cristal debajo; polaroid y tiempo al lado
        p("Música", Anchor::TopRight, None, vec![
            w(Music, Extragrande, 2, 0.0, 0.0), w(Photos, Pequeno, 1, 4.0, 0.0), w(Weather, Pequeno, 1, 4.0, 1.0),
            w(Visual, Banda, 2, 0.0, 2.0),
        ]),
        // 6×3 sin huecos: dos columnas de lectura y el tiempo y el calendario a la derecha
        p("Información", Anchor::TopRight, None, vec![
            w(News, Columna, 0, 0.0, 0.0), w(Stocks, Columna, 0, 2.0, 0.0),
            w(Weather, Grande, 1, 4.0, 0.0), w(Calendar, Mediano, 0, 4.0, 2.0),
        ]),
        // 8×4 sin huecos, repartido por toda la pantalla
        p("Panel completo", Anchor::TopLeft, Some(Zone::Full), vec![
            w(Calendar, Grande, 0, 0.0, 0.0), w(Music, Grande, 1, 2.0, 0.0), w(Projects, Grande, 0, 4.0, 0.0), w(Todo, Alto, 0, 6.0, 0.0), w(Stocks, Alto, 0, 7.0, 0.0),
            w(Weather, Mediano, 1, 0.0, 2.0), w(Storage, Mediano, 1, 0.0, 3.0),
            w(System, Mediano, 1, 2.0, 2.0), w(Visual, Mediano, 1, 2.0, 3.0),
            w(Clocks, Mediano, 0, 4.0, 2.0), w(Countdown, Pequeno, 0, 4.0, 3.0), w(Photos, Pequeno, 1, 5.0, 3.0),
            w(News, Grande, 0, 6.0, 2.0),
        ]),
        // 3×1: el ojo del reloj y el tiempo mínimo
        p("Mínimo", Anchor::TopRight, None, vec![
            w(Clocks, Pequeno, 1, 0.0, 0.0), w(Weather, Mediano, 2, 1.0, 0.0),
        ]),
    ]
}

// ---------------------------------------------------------------- geometría
/// Rectángulos de un perfil en un monitor sin adaptarlo (en el orden de `items`) y si caben dentro del
/// área con margen sin pisarse.
pub(crate) fn place_rects(p: &Perfil, wa: RECT, s: f32) -> (Vec<RECT>, bool) {
    // Paso, margen y medidas en píxeles enteros: la misma rejilla que al ordenar (`grid`)
    let step = grid::pitch_px(s) as f32;
    let m = grid::margin_px(s);
    let inner = RECT { left: wa.left + m, top: wa.top + m, right: wa.right - m, bottom: wa.bottom - m };
    let dims: Vec<(i32, i32)> = p.items.iter().map(|i| grid::size_px(i.sz, s)).collect();
    let local: Vec<(i32, i32)> = p.items.iter().map(|i| ((i.x * step).round() as i32, (i.y * step).round() as i32)).collect();
    let bw = local.iter().zip(&dims).map(|(l, d)| l.0 + d.0).max().unwrap_or(0);
    let bh = local.iter().zip(&dims).map(|(l, d)| l.1 + d.1).max().unwrap_or(0);
    let (hs, vs) = p.anchor.sides();
    let pos = |side: pack::Side, a: i32, b: i32, len: i32, off: f32| -> i32 {
        let o = (off.max(0.0) * step).round() as i32;
        let v = match side { pack::Side::Start => a + o, pack::Side::End => b - o - len, pack::Side::Mid => (a + b - len) / 2 };
        // Si la distancia guardada lo saca del área, se acerca a la esquina
        if len <= b - a { v.min(b - len).max(a) } else { a }
    };
    let ox = pos(hs, inner.left, inner.right, bw, p.off.0);
    let oy = pos(vs, inner.top, inner.bottom, bh, p.off.1);
    let rs: Vec<RECT> = local.iter().zip(&dims).map(|(l, d)| RECT { left: ox + l.0, top: oy + l.1, right: ox + l.0 + d.0, bottom: oy + l.1 + d.1 }).collect();
    let fits = rs.iter().all(|r| r.left >= inner.left && r.top >= inner.top && r.right <= inner.right && r.bottom <= inner.bottom)
        && rs.iter().enumerate().all(|(i, a)| rs.iter().skip(i + 1).all(|b| !overlaps(a, b)));
    (rs, fits)
}

/// Rectángulos finales de un perfil en un monitor: los suyos si caben; si no (o si reparte por una zona),
/// los del empaquetado partiendo de ellos. El `bool` dice si todos quedaron sin pisarse.
pub(crate) fn layout_for(p: &Perfil, wa: RECT, s: f32) -> (Vec<RECT>, bool) {
    let (rs, fits) = place_rects(p, wa, s);
    if fits && p.zone.is_none() { return (rs, true); }
    let its: Vec<It> = p.items.iter().zip(&rs).map(|(i, r)| It { r: *r, sz: i.sz, pin: false }).collect();
    let o = Opts { anchor: p.anchor, zone: p.zone.unwrap_or(Zone::Fit) };
    pack::layouts(wa, s, &its, o, 1).swap_remove(0)
}

/// Perfil a partir de una disposición (clase, tamaño, diseño, fijado y rectángulo) en un monitor: el
/// bloque en celdas y la esquina más cercana con su distancia.
pub(crate) fn from_layout(name: &str, wa: RECT, s: f32, v: &[(Kind, Sz, usize, bool, RECT)]) -> Perfil {
    let step = grid::pitch_px(s) as f32;
    let m = grid::margin_px(s);
    let inner = RECT { left: wa.left + m, top: wa.top + m, right: wa.right - m, bottom: wa.bottom - m };
    let bl = v.iter().map(|e| e.4.left).min().unwrap_or(0);
    let bt = v.iter().map(|e| e.4.top).min().unwrap_or(0);
    let br = v.iter().map(|e| e.4.right).max().unwrap_or(0);
    let bb = v.iter().map(|e| e.4.bottom).max().unwrap_or(0);
    let r2 = |f: f32| (f * 100.0).round() / 100.0;
    let right = (bl + br) > inner.left + inner.right;
    let bottom = (bt + bb) > inner.top + inner.bottom;
    let anchor = match (right, bottom) { (false, false) => Anchor::TopLeft, (true, false) => Anchor::TopRight, (false, true) => Anchor::BottomLeft, (true, true) => Anchor::BottomRight };
    let ox = if right { inner.right - br } else { bl - inner.left };
    let oy = if bottom { inner.bottom - bb } else { bt - inner.top };
    let items = v.iter().map(|(k, z, var, pin, r)| PW { kind: *k, sz: *z, var: *var, x: r2((r.left - bl) as f32 / step), y: r2((r.top - bt) as f32 / step), pin: *pin }).collect();
    Perfil { name: name.into(), builtin: false, anchor, off: (r2((ox as f32 / step).max(0.0)), r2((oy as f32 / step).max(0.0))), zone: None, items }
}

// ---------------------------------------------------------------- fichero
/// Quita lo que rompería el fichero (saltos de línea, corchetes) y recorta.
pub(crate) fn clean_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() || c == '[' || c == ']' { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect()
}

pub(crate) fn to_ini(list: &[Perfil]) -> String {
    let mut out = String::from("# Perfiles de widgets de Glassbar (Configuración → Escritorio y widgets)\n");
    for p in list.iter().filter(|p| !p.builtin) {
        out += &format!("\n[perfil]\nnombre = {}\nanclaje = {}\ndesde = {:.2},{:.2}\n", clean_name(&p.name), p.anchor.key(), p.off.0, p.off.1);
        for i in &p.items { out += &format!("widget = {},{},{},{:.2},{:.2},{}\n", i.kind.key(), i.sz.key(), i.var, i.x, i.y, i.pin as u8); }
    }
    out
}

pub(crate) fn from_ini(txt: &str) -> Vec<Perfil> {
    let mut out: Vec<Perfil> = Vec::new();
    for l in txt.lines().map(str::trim) {
        if l.eq_ignore_ascii_case("[perfil]") { out.push(Perfil { name: String::new(), builtin: false, anchor: Anchor::TopLeft, off: (0.0, 0.0), zone: None, items: Vec::new() }); continue; }
        let Some(p) = out.last_mut() else { continue };
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim();
        match k.trim() {
            "nombre" => p.name = clean_name(v),
            "anclaje" => if let Some(a) = Anchor::from_key(v) { p.anchor = a },
            "desde" => if let Some((a, b)) = v.split_once(',') { p.off = (a.trim().parse().unwrap_or(0.0), b.trim().parse().unwrap_or(0.0)); },
            "widget" => {
                let f: Vec<&str> = v.split(',').map(str::trim).collect();
                if f.len() < 6 { continue; }
                let Some(kind) = ALL.iter().copied().find(|k| k.key() == f[0]) else { continue };
                let Some(sz) = Sz::from_key(f[1]) else { continue };
                let var: usize = f[2].parse().unwrap_or(0);
                let (Ok(x), Ok(y)) = (f[3].parse::<f32>(), f[4].parse::<f32>()) else { continue };
                if !x.is_finite() || !y.is_finite() || p.items.iter().any(|i| i.kind == kind) { continue; }
                // Un diseño que no admite el tamaño (o que ya no existe) pasa al que sí
                let var = if var < variants(kind).len() && sizes(kind, var).contains(&sz) { var } else { compatible_variants(kind, sz).first().copied().unwrap_or(0) };
                p.items.push(PW { kind, sz, var, x: x.clamp(0.0, 40.0), y: y.clamp(0.0, 40.0), pin: f[5] == "1" });
            }
            _ => {}
        }
    }
    out.retain(|p| !p.name.is_empty() && !p.items.is_empty());
    out
}

/// Para el buscador: minúsculas y sin tildes.
pub(crate) fn fold(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'á' | 'à' | 'ä' => 'a', 'é' | 'è' | 'ë' => 'e', 'í' | 'ì' | 'ï' => 'i', 'ó' | 'ò' | 'ö' => 'o', 'ú' | 'ù' | 'ü' => 'u', c => c }).collect()
}

/// Índices de los perfiles que encajan con lo escrito tras «perfil» o «layout» (todos si no hay nada).
pub(crate) fn matching(list: &[(String, String)], q: &str) -> Option<Vec<usize>> {
    let q = fold(q.trim());
    let rest = ["perfiles", "perfil", "layouts", "layout", "disposicion"].iter().find_map(|w| q.strip_prefix(w).filter(|r| r.is_empty() || r.starts_with(' ')))?;
    let rest = rest.trim();
    Some(list.iter().enumerate().filter(|(_, (a, b))| rest.is_empty() || fold(a).contains(rest) || fold(b).contains(rest)).map(|(i, _)| i).collect())
}

// ---------------------------------------------------------------- lista (Windows)
fn path() -> String { sys::config_dir() + "\\widgets_perfiles.ini" }

thread_local! {
    /// Perfiles del usuario (leídos una vez)
    static USER: RefCell<Option<Vec<Perfil>>> = const { RefCell::new(None) };
}

fn user() -> Vec<Perfil> {
    USER.with(|u| u.borrow_mut().get_or_insert_with(|| from_ini(&std::fs::read_to_string(path()).unwrap_or_default())).clone())
}

fn set_user(v: Vec<Perfil>) {
    if !env_test() && !shot() {
        let _ = std::fs::create_dir_all(sys::config_dir());
        let _ = std::fs::write(path(), to_ini(&v).replace('\n', "\r\n"));
    }
    USER.with(|u| *u.borrow_mut() = Some(v));
}

/// Todos: los predefinidos y luego los del usuario.
pub(crate) fn list() -> Vec<Perfil> { let mut v = builtins(); v.extend(user()); v }

/// Para menús y Configuración: nombre de cada perfil y si es del usuario.
pub fn names() -> Vec<(String, bool)> { list().iter().map(|p| (p.label(), !p.builtin)).collect() }

/// Para la Configuración: cuántos widgets tiene cada perfil y su miniatura (rectángulos del bloque en 0..1,
/// con la proporción del bloque: ancho / alto).
pub fn thumbs() -> Vec<(usize, Vec<[f32; 4]>, f32)> {
    list().iter().map(|p| {
        let bw = p.items.iter().map(|i| i.x + i.sz.cells().0 as f32).fold(0.0f32, f32::max).max(1.0);
        let bh = p.items.iter().map(|i| i.y + i.sz.cells().1 as f32).fold(0.0f32, f32::max).max(1.0);
        let g = CELL_GAP / (CELL + CELL_GAP);
        let rs = p.items.iter().map(|i| { let (c, r) = i.sz.cells(); [i.x / bw, i.y / bh, (i.x + c as f32 - g) / bw, (i.y + r as f32 - g) / bh] }).collect();
        (p.items.len(), rs, (bw - g) / (bh - g))
    }).collect()
}

/// Índice del perfil con ese nombre (en español, inglés o el del usuario; sin tildes ni mayúsculas).
pub(crate) fn find(name: &str) -> Option<usize> {
    let n = fold(name.trim());
    list().iter().position(|p| fold(&p.name) == n || fold(&p.label()) == n || fold(&p.name_en()) == n)
}

/// Para el buscador (`perfil música`, `layout music`, `perfiles`): título y código de cada perfil que encaja.
pub fn search_items(q: &str) -> Vec<(String, String)> {
    let l = list();
    let names: Vec<(String, String)> = l.iter().map(|p| (p.name.clone(), p.name_en())).collect();
    let Some(idx) = matching(&names, q) else { return Vec::new() };
    idx.into_iter().take(8).map(|i| (i18n::tf("Perfil de widgets «{}»", &[&l[i].label()]), format!("wprof:{i}"))).collect()
}

/// Monitor donde se aplican los perfiles: el de la barra.
pub(crate) fn target_mon() -> Mon {
    unsafe { mon_info(MonitorFromWindow(bar_hwnd(), MONITOR_DEFAULTTOPRIMARY)).0 }
}

/// Lo que hay ahora (todos los widgets, puestos o no): para deshacer y para guardar un perfil.
pub(crate) fn snapshot() -> Vec<Target> {
    ALL.iter().map(|k| {
        let r = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == *k && w.dying.is_none()).map(|w| win_rect(w.hwnd)));
        Target { kind: *k, sz: sz(*k), var: variant(*k), pin: pinned(*k), r }
    }).collect()
}

/// Lo que dejaría el perfil `i` (los que no están en él, quitados) y si cabe todo.
pub(crate) fn targets(i: usize) -> Option<(Vec<Target>, bool, Perfil)> {
    let p = list().into_iter().nth(i)?;
    let mon = target_mon();
    let (rs, ok) = layout_for(&p, mon.work, mon.s);
    let mut v: Vec<Target> = ALL.iter().map(|k| Target { kind: *k, sz: sz(*k), var: variant(*k), pin: pinned(*k), r: None }).collect();
    for (it, r) in p.items.iter().zip(rs) {
        if let Some(t) = v.iter_mut().find(|t| t.kind == it.kind) { *t = Target { kind: it.kind, sz: it.sz, var: it.var, pin: it.pin, r: Some(r) }; }
    }
    Some((v, ok, p))
}

/// Guarda lo de ahora como perfil del usuario (con el mismo nombre, lo sustituye). Devuelve su índice.
pub fn save_current(name: &str) -> Option<usize> {
    let name = clean_name(name);
    if name.is_empty() { return None; }
    let live: Vec<(Kind, Sz, usize, bool, RECT)> = snapshot().into_iter().filter_map(|t| Some((t.kind, t.sz, t.var, t.pin, t.r?))).collect();
    if live.is_empty() { return None; }
    // El monitor con el centro del bloque
    let bl = live.iter().map(|e| e.4.left).min().unwrap_or(0);
    let bt = live.iter().map(|e| e.4.top).min().unwrap_or(0);
    let br = live.iter().map(|e| e.4.right).max().unwrap_or(0);
    let bb = live.iter().map(|e| e.4.bottom).max().unwrap_or(0);
    let (_, mon) = monitor_of(RECT { left: bl, top: bt, right: br, bottom: bb });
    let p = from_layout(&name, mon.work, mon.s, &live);
    let mut u = user();
    match u.iter().position(|x| x.name.to_lowercase() == name.to_lowercase()) { Some(j) => u[j] = p, None => u.push(p) }
    let j = u.iter().position(|x| x.name.to_lowercase() == name.to_lowercase()).unwrap_or(0);
    set_user(u);
    live::show(live::Hud::Arrange(4), 2200);
    Some(builtins().len() + j)
}

/// Cambia el nombre de un perfil del usuario (índice de `list`).
pub fn rename(i: usize, name: &str) {
    let name = clean_name(name);
    let Some(j) = i.checked_sub(builtins().len()) else { return };
    let mut u = user();
    if name.is_empty() || j >= u.len() || u.iter().enumerate().any(|(k, x)| k != j && x.name.to_lowercase() == name.to_lowercase()) { return; }
    u[j].name = name;
    set_user(u);
}

/// Borra un perfil del usuario (índice de `list`).
pub fn delete(i: usize) {
    let Some(j) = i.checked_sub(builtins().len()) else { return };
    let mut u = user();
    if j < u.len() { u.remove(j); set_user(u); }
}

// ---------------------------------------------------------------- aplicar
/// Lleva los widgets a una disposición completa: los que sobran se van con su animación, los nuevos
/// aparecen en cascada, los que siguen con el mismo tamaño y diseño viajan con el muelle y los que lo
/// cambian se transforman. `undo`: guarda lo de antes para «Deshacer orden».
pub(crate) fn transition(to: &[Target], undo: bool) {
    let before = snapshot();
    if undo { UNDO.with(|u| *u.borrow_mut() = Some(Undo::Full(before.clone()))); }
    preview::close();
    ensure_ready();
    // El perfil dice él solo qué se ve y dónde: las pilas se deshacen
    super::super::pila::clear();
    // Tamaños, diseños y fijados de todos (también de los que se quitan: así deshacer lo deja todo igual)
    let mut kv: Vec<(String, String)> = Vec::new();
    for t in to {
        kv.push((format!("tam_{}", t.kind.key()), t.sz.key().to_string()));
        kv.push((format!("diseno_{}", t.kind.key()), t.var.to_string()));
        kv.push((format!("fijo_{}", t.kind.key()), (t.pin as u8).to_string()));
        ENV_SZ_OFF[t.kind as usize].store(true, Ordering::Relaxed);
    }
    let hidden: Vec<&str> = to.iter().filter(|t| t.r.is_none()).map(|t| t.kind.key()).collect();
    kv.push(("ocultos".into(), hidden.join(",")));
    kv.push(("activados".into(), "1".into()));
    set_ini_values(&kv);
    {
        let mut vm = VARIANT.lock().unwrap();
        let mut sm = SZ.lock().unwrap();
        for t in to {
            if let Some(m) = vm.as_mut() { m.insert(t.kind.key(), t.var); }
            if let Some(m) = sm.as_mut() { m.insert(t.kind.key(), t.sz); }
        }
    }
    let mut moves: Vec<(HWND, POINT)> = Vec::new();
    let mut order = 0usize;
    for t in to {
        let live = DESKS.with(|d| d.borrow().iter().find(|w| w.kind == t.kind && w.dying.is_none()).map(|w| w.hwnd));
        let was = before.iter().find(|b| b.kind == t.kind).copied();
        match (live, t.r) {
            (Some(h), None) => retire(h),
            (Some(h), Some(r)) if was.is_some_and(|b| b.sz == t.sz && b.var == t.var) => {
                let c = win_rect(h);
                if (c.left, c.top) != (r.left, r.top) { moves.push((h, POINT { x: r.left, y: r.top })); }
            }
            (Some(h), Some(r)) => morph_to(t.kind, h, r),
            (None, Some(r)) => { create(t.kind, r.left, r.top, r.right - r.left, r.bottom - r.top, order); order += 1; }
            (None, None) => {}
        }
    }
    if moves.is_empty() { save(true); } else { move_all(moves); }
}

/// Aplica el perfil `i` directamente (con deshacer).
pub fn apply(i: usize) {
    let Some((t, ok, _)) = targets(i) else { return };
    transition(&t, true);
    live::show(live::Hud::Arrange(if ok { 5 } else { 1 }), if ok { 5000 } else { 4000 });
}

/// Vista previa del perfil `i` (la misma del orden, con flechas para pasar de perfil).
pub fn preview(i: usize) { preview::open_profile(i); }

/// Prueba visual (`MACBAR_WPROFILE=nombre[,preview]`).
pub(crate) fn env_spec() -> Option<(String, bool)> {
    let v = std::env::var("MACBAR_WPROFILE").ok()?;
    let mut it = v.split(',');
    let name = it.next()?.trim().to_string();
    Some((name, it.any(|p| p.trim() == "preview")))
}

pub(crate) fn env_fire() {
    let Some((name, pv)) = env_spec() else { return };
    let Some(i) = find(&name) else { return };
    if pv { preview(i); } else { apply(i); }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(l: i32, t: i32, w: i32, h: i32) -> RECT { RECT { left: l, top: t, right: l + w, bottom: t + h } }

    /// 1920×1080 al 100 % (barra arriba y de tareas abajo) y 2560×1600 al 150 %.
    fn screens() -> [(RECT, f32); 2] { [(r(0, 30, 1920, 1002), ZOOM), (r(0, 45, 2560, 1507), 1.5 * ZOOM)] }

    #[test]
    fn predefinidos_bien_hechos() {
        let b = builtins();
        assert_eq!(b.len(), 6);
        for p in &b {
            assert!(!p.items.is_empty(), "{}", p.name);
            for (i, it) in p.items.iter().enumerate() {
                // El diseño admite el tamaño y no hay dos iguales
                assert!(sizes(it.kind, it.var).contains(&it.sz), "{}: {:?} {:?} diseño {}", p.name, it.kind, it.sz, it.var);
                assert!(p.items.iter().skip(i + 1).all(|o| o.kind != it.kind), "{} repite {:?}", p.name, it.kind);
            }
            // En celdas no se pisan
            let cells: Vec<(u32, u32, u32, u32)> = p.items.iter().map(|i| (i.x as u32, i.y as u32, i.sz.cells().0, i.sz.cells().1)).collect();
            for (i, a) in cells.iter().enumerate() { for c in cells.iter().skip(i + 1) {
                assert!(a.0 + a.2 <= c.0 || c.0 + c.2 <= a.0 || a.1 + a.3 <= c.1 || c.1 + c.3 <= a.1, "{}: se pisan en celdas", p.name);
            } }
        }
        // Los nombres para buscar y para la traducción son distintos entre sí
        for (i, a) in b.iter().enumerate() { assert!(b.iter().skip(i + 1).all(|c| fold(&c.name) != fold(&a.name))); }
    }

    #[test]
    fn caben_en_las_dos_pantallas() {
        for (wa, s) in screens() {
            for p in builtins() {
                let (rs, ok) = layout_for(&p, wa, s);
                assert!(ok, "{} no cabe en {wa:?}", p.name);
                let m = (pack::MARGIN * s).round() as i32;
                for (i, a) in rs.iter().enumerate() {
                    assert!(a.left >= wa.left + m - 1 && a.top >= wa.top + m - 1 && a.right <= wa.right - m + 1 && a.bottom <= wa.bottom - m + 1, "{} {i} fuera: {a:?}", p.name);
                    for c in rs.iter().skip(i + 1) { assert!(!overlaps(a, c), "{}", p.name); }
                }
                // Los que no reparten, tal cual se diseñaron (sin pasar por el empaquetado)
                if p.zone.is_none() { assert!(place_rects(&p, wa, s).1, "{}", p.name); }
            }
        }
    }

    #[test]
    fn se_adapta_si_no_cabe() {
        // Un 1024×768 al 125 %: Información (6 columnas, 3 filas) no cabe tal cual y lo adapta el empaquetado
        let (wa, s) = (r(0, 30, 1024, 690), 1.25 * ZOOM);
        let p = builtins().into_iter().find(|p| p.name == "Información").unwrap();
        assert!(!place_rects(&p, wa, s).1);
        let (rs, _) = layout_for(&p, wa, s);
        assert_eq!(rs.len(), p.items.len());
        for (i, a) in rs.iter().enumerate() {
            assert!(a.left >= wa.left && a.right <= wa.right && a.top >= wa.top && a.bottom <= wa.bottom, "{i} fuera");
        }
    }

    #[test]
    fn guardar_y_volver_a_otra_resolucion() {
        // Un bloque arriba a la derecha en 2560×1600 al 150 %...
        let (wa, s) = screens()[1];
        let p0 = builtins().into_iter().find(|p| p.name == "Esencial").unwrap();
        let (rs, _) = layout_for(&p0, wa, s);
        let v: Vec<(Kind, Sz, usize, bool, RECT)> = p0.items.iter().zip(&rs).map(|(i, r)| (i.kind, i.sz, i.var, i == &p0.items[1], *r)).collect();
        let p = from_layout("Mío", wa, s, &v);
        assert_eq!(p.anchor, Anchor::TopRight);
        assert!(p.off.0.abs() < 0.01 && p.off.1.abs() < 0.01, "{:?}", p.off);
        assert!(p.items[1].pin);
        // ...queda igual en su pantalla y en la esquina de arriba a la derecha en 1920×1080
        assert_eq!(place_rects(&p, wa, s).0, rs);
        let (wa2, s2) = screens()[0];
        let (r2, ok) = place_rects(&p, wa2, s2);
        assert!(ok);
        let m = (pack::MARGIN * s2).round() as i32;
        assert_eq!(r2.iter().map(|q| q.right).max().unwrap(), wa2.right - m);
        assert_eq!(r2.iter().map(|q| q.top).min().unwrap(), wa2.top + m);
        // Y por el fichero va y vuelve
        let txt = to_ini(&[p.clone()]);
        assert_eq!(from_ini(&txt), vec![p]);
    }

    #[test]
    fn fichero_raro() {
        let txt = "basura\n[perfil]\nnombre = Uno\nwidget = tiempo,mediano,1,0,0,0\nwidget = tiempo,grande,0,1,1,0\nwidget = nada,grande,0,0,0,0\nwidget = musica,gigante,0,0,0,0\nwidget = sistema,pequeno,9,2,0,1\n[perfil]\nnombre =\nwidget = tiempo,mediano,0,0,0,0\n[perfil]\nnombre = Sin widgets\n";
        let v = from_ini(txt);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].items.len(), 2, "{:?}", v[0].items);
        // Diseño que no existe: el primero que admite el tamaño
        assert_eq!(v[0].items[1].var, 0);
        assert!(v[0].items[1].pin);
        assert_eq!(clean_name("  a\r\nb [c]  "), "a b c");
    }

    #[test]
    fn buscar_por_nombre() {
        let l: Vec<(String, String)> = vec![("Productividad".into(), "Productivity".into()), ("Música".into(), "Music".into()), ("Mi escritorio".into(), "Mi escritorio".into())];
        assert_eq!(matching(&l, "perfil musica"), Some(vec![1]));
        assert_eq!(matching(&l, "layout prod"), Some(vec![0]));
        assert_eq!(matching(&l, "perfiles"), Some(vec![0, 1, 2]));
        assert_eq!(matching(&l, "Perfil Mi"), Some(vec![2]));
        assert_eq!(matching(&l, "perfilado"), None);
        assert_eq!(matching(&l, "musica"), None);
    }
}
