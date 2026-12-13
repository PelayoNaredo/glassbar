//! Lógica pura del Dock, sin Windows: qué hay anclado y cómo se guarda (dock.ini), qué ventanas son de
//! qué app, qué hace un clic, cómo se colocan los iconos (con la ampliación al pasar el ratón), dónde cae
//! un icono que se arrastra, el orden de las ancladas de la barra de tareas de Windows y los avisos de
//! cada app. Todo con pruebas.


// ---------------------------------------------------------------- qué se ancla
/// Lo que abre un icono anclado: un archivo (acceso directo `.lnk` o `.exe`) o una app por su
/// identificador de modelo de usuario (AUMID: apps de la Store y de escritorio registradas en Inicio).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Target { Path(String), App(String) }

impl Target {
    /// Clave estable (para el orden, las cachés y para no anclar dos veces lo mismo).
    pub fn key(&self) -> String {
        match self { Target::Path(p) => format!("p:{}", norm(p)), Target::App(a) => format!("a:{}", norm(a)) }
    }
    /// Cómo se guarda en dock.ini.
    pub fn to_ini(&self) -> String {
        match self { Target::Path(p) => format!("ruta|{p}"), Target::App(a) => format!("app|{a}") }
    }
    pub fn from_ini(s: &str) -> Option<Self> {
        let (k, v) = s.split_once('|')?;
        let v = v.trim();
        if v.is_empty() || v.contains('\n') { return None; }
        match k.trim() { "ruta" => Some(Target::Path(v.to_string())), "app" => Some(Target::App(v.to_string())), _ => None }
    }
    /// Nombre con el que lo encuentra el shell (para su icono, su nombre y abrirlo).
    pub fn parsing(&self) -> String {
        match self { Target::Path(p) => p.clone(), Target::App(a) => format!("shell:AppsFolder\\{a}") }
    }
}

/// Separadores y espacios puestos a mano: se guardan como anclas con este nombre (y un número, para
/// que cada uno tenga su clave). Some(true) separador, Some(false) espacio.
pub(crate) fn deco(t: &Target) -> Option<bool> {
    let Target::Path(p) = t else { return None };
    if p.starts_with("::separador:") { Some(true) } else if p.starts_with("::espacio:") { Some(false) } else { None }
}

/// Minúsculas, sin espacios a los lados y con barras de Windows: así se comparan rutas e identificadores.
pub(crate) fn norm(s: &str) -> String { s.trim().to_lowercase().replace('/', "\\") }

// ---------------------------------------------------------------- opciones (dock.ini)
/// Lados del icono (DIP) de cada tamaño: pequeño, mediano y grande.
pub(crate) const SIZES: [f32; 3] = [40.0, 48.0, 58.0];
const SIZE_KEYS: [&str; 3] = ["pequeno", "mediano", "grande"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Opts {
    /// El Dock entero (apagado de serie: no cambia el escritorio de nadie al actualizar)
    pub on: bool,
    /// Ocultar la barra de tareas de Windows mientras el Dock está encendido (apagado de serie)
    pub hide_taskbar: bool,
    /// Ampliación al pasar el ratón (nunca con «Reducir movimiento»)
    pub magnify: bool,
    /// Ocultación automática: solo sale al llevar el ratón al borde de abajo
    pub autohide: bool,
    /// Tamaño del icono (índice de `SIZES`)
    pub size: u8,
    /// Apps abiertas que no están ancladas (tras un separador)
    pub running: bool,
    /// Papelera al final
    pub trash: bool,
    /// Estilo transparente: sin placa de cristal, los iconos sobre el escritorio con una sombra leve
    pub clear: bool,
    /// Borde de la pantalla donde va: abajo (de serie), a la izquierda o a la derecha
    pub edge: Edge,
    /// Cuánto crece el icono bajo el ratón (índice de `MAG_SIZES`)
    pub mag_size: u8,
    /// Punto bajo las apps abiertas
    pub dots: bool,
    /// Las apps saltan mientras se abren
    pub bounce: bool,
    /// Dónde va la fila a lo largo del borde: 0 centro (de serie), 1 al principio, 2 al final
    pub align: u8,
    /// Ocultación inteligente: se aparta solo cuando una ventana lo toca
    pub smart: bool,
    /// Un icono por app (de serie) o uno por ventana para las abiertas sin anclar
    pub group: bool,
    /// Sección de apps cerradas hace poco (tras las abiertas)
    pub recent: bool,
    /// Win+Alt+1…9 abre o trae la app de ese sitio del Dock
    pub winkeys: bool,
    /// Lado del icono a mano (DIP, 0 = el de `size`): se cambia arrastrando un separador
    pub px: u8,
    /// Icono del Launchpad (todas las apps) al principio
    pub launchpad: bool,
    /// Efecto al minimizar una ventana: ninguno (de serie), escala o genio hacia su icono
    pub minfx: MinFx,
}

/// Efecto al minimizar hacia el icono del Dock (como «Efecto al minimizar» de macOS).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum MinFx { #[default] None, Scale, Genie }

impl MinFx {
    /// En el orden de Configuración: ninguno, escala, genio
    pub const ALL: [MinFx; 3] = [MinFx::None, MinFx::Scale, MinFx::Genie];
    pub fn key(self) -> &'static str { match self { MinFx::None => "ninguno", MinFx::Scale => "escala", MinFx::Genie => "genio" } }
}

/// Claves de la alineación en dock.ini
pub(crate) const ALIGN_KEYS: [&str; 3] = ["centro", "inicio", "fin"];
/// Lados del icono que se pueden elegir arrastrando (DIP)
pub(crate) const PX_RANGE: (u8, u8) = (28, 80);

/// Lo que crece el icono bajo el ratón: poco, medio (el de siempre) o mucho
pub(crate) const MAG_SIZES: [f32; 3] = [0.25, 0.40, 0.65];
const MAG_KEYS: [&str; 3] = ["poca", "media", "mucha"];

/// Borde de la pantalla del Dock (como «Posición en la pantalla» de macOS).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Edge { Left, #[default] Bottom, Right }

impl Edge {
    /// En el orden de Configuración (el de macOS): izquierda, abajo, derecha
    pub const ALL: [Edge; 3] = [Edge::Left, Edge::Bottom, Edge::Right];
    pub fn key(self) -> &'static str { match self { Edge::Left => "izquierda", Edge::Bottom => "abajo", Edge::Right => "derecha" } }
    pub fn vertical(self) -> bool { self != Edge::Bottom }
}

/// Paso entre las coordenadas del Dock y las de su ventana (DIP). El Dock se coloca siempre como si
/// estuviera abajo (x a lo largo de la fila, y creciendo hacia el borde de la pantalla) y aquí se gira:
/// a la izquierda, la fila baja de arriba abajo y el borde queda a la izquierda; a la derecha, igual con
/// el borde a la derecha. Así la ampliación, los saltos, el arrastre y la ocultación son los mismos en
/// los tres bordes. `w` es el ancho de la ventana.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct View { pub edge: Edge, pub w: f32 }

impl View {
    /// De coordenadas del Dock a la ventana.
    pub fn pt(self, x: f32, y: f32) -> (f32, f32) {
        match self.edge { Edge::Bottom => (x, y), Edge::Left => (self.w - y, x), Edge::Right => (y, x) }
    }
    /// De la ventana a coordenadas del Dock.
    pub fn back(self, x: f32, y: f32) -> (f32, f32) {
        match self.edge { Edge::Bottom => (x, y), Edge::Left => (y, self.w - x), Edge::Right => (y, x) }
    }
    /// Un rectángulo (izquierda, arriba, derecha, abajo) del Dock en la ventana.
    pub fn rect(self, r: [f32; 4]) -> [f32; 4] {
        let (a, b) = (self.pt(r[0], r[1]), self.pt(r[2], r[3]));
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }
}

/// Sitio de la tarjeta de las ventanas con el Dock a un lado: junto al icono (x es el borde de la
/// tarjeta que da al Dock) y centrada en su altura, sin salirse del área de trabajo.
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
    /// ¿Se esconde alguna vez? (ocultación automática o inteligente: no reserva hueco en la pantalla)
    pub fn hides(&self) -> bool { self.autohide || self.smart }
    pub fn icon(&self) -> f32 {
        if self.px >= PX_RANGE.0 { return self.px.min(PX_RANGE.1) as f32; }
        SIZES[(self.size as usize).min(SIZES.len() - 1)]
    }
}

fn yes(v: &str) -> Option<bool> {
    match v.trim().to_lowercase().as_str() { "1" | "si" | "sí" | "true" | "on" => Some(true), "0" | "no" | "false" | "off" => Some(false), _ => None }
}

/// Lee dock.ini: opciones y anclas. Las anclas son None si nunca se guardaron (entonces se toman las de
/// la barra de tareas de Windows); una lista vacía guardada se respeta (el usuario lo desancló todo).
pub(crate) fn parse(txt: &str) -> (Opts, Option<Vec<Target>>) {
    let mut o = Opts::default();
    let mut pins = Vec::new();
    let mut saved = false;
    // (un dock.ini guardado con BOM, como hacen algunos editores, perdía su primera línea)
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

/// Escribe dock.ini (las anclas solo si ya se decidieron).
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

// ---------------------------------------------------------------- ventanas ↔ apps
/// Cómo se reconoce una app: su ejecutable y/o su AUMID (ya normalizados).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ident { pub exe: Option<String>, pub aumid: Option<String> }

/// Una ventana de app (de las que salen en Alt+Tab), en orden Z (la de más arriba primero).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Win { pub hwnd: isize, pub exe: String, pub aumid: Option<String>, pub title: String, pub min: bool }

fn file_of(p: &str) -> &str { p.rsplit('\\').next().unwrap_or(p) }

/// ¿Es esta ventana de esa app? Como la barra de tareas: si las dos dicen su AUMID, manda el AUMID; si
/// no, la ruta del ejecutable (y, sin AUMID por ningún lado, el nombre del ejecutable, para accesos
/// directos que apuntan a otra copia del mismo programa).
pub(crate) fn matches(a: &Ident, w: &Win) -> bool {
    if let (Some(x), Some(y)) = (&a.aumid, &w.aumid) { return x == y; }
    let Some(exe) = &a.exe else { return false };
    if exe.is_empty() || w.exe.is_empty() { return false; }
    if *exe == w.exe { return true; }
    a.aumid.is_none() && w.aumid.is_none() && file_of(exe) == file_of(&w.exe)
}

/// Grupo de una ventana que no es de ninguna app anclada (y su clave, la misma que tendría anclada).
pub(crate) fn group_key(w: &Win) -> String {
    match &w.aumid { Some(a) => format!("a:{a}"), None => format!("p:{}", w.exe) }
}

/// Reparte las ventanas: las de cada app anclada (en orden Z) y el resto agrupadas por app, en el orden
/// de `seen` (claves ya vistas antes, para que no bailen) y después las nuevas.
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

/// Lo que hace un clic en un icono.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Click { Launch, Activate(isize), Minimize(isize) }

/// Ventanas de la app (hwnd, minimizada) en orden Z y la ventana activa. Sin ventanas: abrirla. Con una:
/// al frente, o minimizarla si ya lo está. Con varias: si una ya está al frente, la siguiente (la de más
/// abajo en el orden Z, así un clic tras otro las recorre todas); si no, la más reciente.
pub(crate) fn click(wins: &[(isize, bool)], fg: isize) -> Click {
    let Some(&(top, _)) = wins.first() else { return Click::Launch };
    let front = wins.iter().any(|(h, m)| *h == fg && !*m);
    if wins.len() == 1 { return if front { Click::Minimize(top) } else { Click::Activate(top) }; }
    if front { return Click::Activate(wins[wins.len() - 1].0); }
    Click::Activate(wins.iter().find(|(_, m)| !*m).map(|w| w.0).unwrap_or(top))
}

/// Tras abrir una app desde su icono, otro clic mientras arranca no la abre otra vez (como en macOS): el
/// doble clic de costumbre en Windows, o un segundo clic impaciente, sacaba dos copias. Pasado este rato
/// sí se deja (la ventana pudo salir en otro icono, o la app arrancó sin ventana y hay que pedírsela).
pub(crate) const RELAUNCH_GUARD: f32 = 4.0;

/// ¿Se puede abrir otra vez? `since`: segundos desde que se abrió desde el Dock (None si no está arrancando).
pub(crate) fn relaunch_ok(since: Option<f32>) -> bool { since.is_none_or(|s| !(0.0..RELAUNCH_GUARD).contains(&s)) }

// ---------------------------------------------------------------- colocación
/// Medidas del Dock para un lado de icono (DIP).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Metrics {
    pub icon: f32,
    /// Hueco entre iconos
    pub gap: f32,
    /// Margen de dentro, a los lados
    pub pad: f32,
    /// Margen de dentro, arriba y abajo
    pub pad_y: f32,
    /// Ancho de un separador (con sus huecos)
    pub sep: f32,
    /// Alto de la placa de cristal y radio de sus esquinas
    pub h: f32,
    pub radius: f32,
}

impl Metrics {
    /// Medidas del Dock de macOS 26 (Tahoe) para un lado de icono: con 48 (el de serie de macOS) salen
    /// iconos a 6 de distancia, 9 de margen arriba y abajo (Tahoe lo subió un poco respecto a Sonoma) y
    /// lo mismo a los lados contando medio hueco, una placa de 66 de alto y esquinas concéntricas con
    /// las del icono (radio del icono, el 22,5 % de su lado, más el margen: 20), la regla de Liquid Glass.
    pub fn of(icon: f32) -> Self {
        let gap = (icon * 0.125).round();
        let pad_y = (icon * 0.19).round();
        let h = icon + 2.0 * pad_y;
        Metrics { icon, gap, pad: (pad_y - gap / 2.0).max(2.0), pad_y, sep: gap * 2.0 + 1.0, h, radius: (icon * 0.225 + pad_y).round() }
    }
}

/// Una casilla de la fila: icono o separador, con lo que ha aparecido (0..1; al entrar crece, al salir
/// se encoge).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Slot { Icon(f32), Sep(f32) }

/// Casillas en reposo: (izquierda, ancho), empezando en 0, y el ancho total. Cada icono ocupa su lado y
/// un hueco (medio a cada lado); cada separador, su ancho.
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

/// Lo más que se encoge un icono para que el Dock quepa en la pantalla (DIP).
pub(crate) const FIT_MIN: f32 = 24.0;

/// Lado del icono para que la placa (la fila más sus márgenes) quepa en `avail` DIP: el elegido si cabe; si
/// no, más pequeño, como hace macOS cuando el Dock llena la pantalla (sin esto, con muchas apps abiertas o
/// iconos grandes en una pantalla pequeña, los de los extremos se salían y no se podían alcanzar). Sigue
/// el aparecer de cada casilla, así encoge y crece a la vez que llegan y se van los iconos.
pub(crate) fn fit_icon(want: f32, slots: &[Slot], avail: f32) -> f32 {
    let width = |icon: f32| { let m = Metrics::of(icon); rest(slots, &m).1 + 2.0 * m.pad };
    let w0 = width(want);
    if w0 <= avail || want <= FIT_MIN { return want; }
    // El mayor (en cuartos de DIP) que cabe. Casi todo crece en proporción al icono: se parte de la
    // proporción y se ajusta por los redondeos de las medidas (el ancho nunca baja al crecer el icono, así
    // que el resultado tampoco salta hacia arriba cuando llega otra app)
    let mut icon = ((want * avail / w0).clamp(FIT_MIN, want) * 4.0).floor() / 4.0;
    while icon + 0.25 <= want && width(icon + 0.25) <= avail { icon += 0.25; }
    while icon > FIT_MIN && width(icon) > avail { icon = (icon - 0.25).max(FIT_MIN); }
    icon
}

/// Campana de la ampliación: 1 en el ratón y 0 a `reach` o más. Es una caída gaussiana, `exp(-k·d²)`, como
/// las reproducciones del Dock de macOS, con `k` = 4 para que el icono de al lado crezca algo más de la mitad
/// que el de debajo (el de dos más allá, apenas), reescalada para que llegue a 0 justo en `reach`
/// (sin escalón en el borde) y con la pendiente nula en el centro: el icono de debajo y sus vecinos
/// crecen a la vez, con hombros anchos, en vez de un pico.
pub(crate) fn bell(d: f32) -> f32 {
    const K: f32 = 4.0;
    if d >= 1.0 { return 0.0; }
    let floor = (-K).exp();
    (((-K * d * d).exp() - floor) / (1.0 - floor)).max(0.0)
}

// ---------------------------------------------------------------- animación (la del Dock de macOS)
/// Muelle amortiguado (posición y velocidad), con los parámetros de los muelles de Apple: `response`,
/// el periodo en segundos con el que oscilaría sin rozamiento, y `damping`, la fracción de
/// amortiguación (1 = crítico, sin rebote; por debajo, se pasa un poco y vuelve).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Spring { pub x: f32, pub v: f32 }

impl Spring {
    pub fn at(x: f32) -> Self { Spring { x, v: 0.0 } }
    /// Avanza `dt` segundos hacia `target`. false cuando ya está quieto en él (y entonces lo deja justo).
    ///
    /// Se resuelve con la solución exacta del oscilador amortiguado (no por pasos): el resultado es el
    /// mismo a 60, 120 o 144 Hz, y cambiar de destino a medio camino conserva posición y velocidad.
    pub fn step(&mut self, target: f32, dt: f32, response: f32, damping: f32) -> bool {
        if dt <= 0.0 { return self.x != target || self.v != 0.0; }
        let w = std::f64::consts::TAU / response.max(0.01) as f64;
        let z = damping.max(0.0) as f64;
        let (d0, v0, t) = ((self.x - target) as f64, self.v as f64, dt as f64);
        let (d, v) = if (z - 1.0).abs() < 1e-4 {
            // Crítico: (A + B·t)·e^(−ω·t)
            let (a, b) = (d0, v0 + w * d0);
            let e = (-w * t).exp();
            ((a + b * t) * e, (b - w * (a + b * t)) * e)
        } else if z < 1.0 {
            // Por debajo del crítico: oscila un poco alrededor del destino
            let wd = w * (1.0 - z * z).sqrt();
            let (a, b) = (d0, (v0 + z * w * d0) / wd);
            let e = (-z * w * t).exp();
            let (c, s) = ((wd * t).cos(), (wd * t).sin());
            ((a * c + b * s) * e, ((-z * w) * (a * c + b * s) + (-a * wd * s + b * wd * c)) * e)
        } else {
            // Por encima: dos caídas exponenciales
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

/// Acercamiento de primer orden (para opacidades y resaltes): sin escalón de valor al cambiar de destino
/// y con el mismo resultado sea cual sea el ritmo de fotogramas (`tau`, la constante de tiempo, en s).
pub(crate) fn approach(x: &mut f32, to: f32, dt: f32, tau: f32) -> bool {
    if (to - *x).abs() < 0.004 { *x = to; return false; }
    *x += (to - *x) * (1.0 - (-dt.max(0.0) / tau.max(1e-4)).exp());
    true
}

// ---------------------------------------------------------------- muelles del Dock (todos en un sitio)
/// (periodo en s, fracción de amortiguación). Casi todos críticos: llegan sin pasarse. Los que se mueven
/// juntos usan el mismo (la tarjeta y sus miniaturas, para que vayan pegadas).
pub(crate) mod springs {
    /// La ampliación al entrar el ratón y, más lenta, al salir
    pub const MAG_IN: (f32, f32) = (0.30, 1.0);
    pub const MAG_OUT: (f32, f32) = (0.70, 1.0);
    /// Un icono que llega o se va (su hueco y su tamaño a la vez)
    pub const APPEAR: (f32, f32) = (0.38, 1.0);
    /// Los huecos al arrastrar para ordenar, el icono que se levanta y el que vuelve a su sitio
    pub const GAP: (f32, f32) = (0.28, 1.0);
    pub const LIFT: (f32, f32) = (0.22, 1.0);
    pub const LAND: (f32, f32) = (0.32, 1.0);
    /// La cápsula del nombre al pasar de un icono a otro
    pub const TIP: (f32, f32) = (0.20, 1.0);
    /// El aviso rojo al aparecer (un pelín de rebote, como en iOS) y al irse (sin él)
    pub const BADGE_IN: (f32, f32) = (0.34, 0.72);
    pub const BADGE_OUT: (f32, f32) = (0.22, 1.0);
    /// Al soltar archivos en un icono: un latido
    pub const BUMP: (f32, f32) = (0.34, 1.0);
    /// La ocultación automática (sale y entra; se puede dar la vuelta a medio camino)
    pub const SLIDE: (f32, f32) = (0.42, 1.0);
    /// La tarjeta de la vista previa (sitio y tamaño) y sus miniaturas: el mismo, para que vayan juntas
    pub const CARD: (f32, f32) = (0.34, 0.90);
}

// ---------------------------------------------------------------- reloj de fotogramas
/// Paso de tiempo de cada fotograma a partir del instante en que se verá (el del refresco de pantalla):
/// múltiplos exactos del periodo (sin el temblor del temporizador), como mucho `MAX_DT` (si un fotograma
/// llega muy tarde, la animación va más despacio en vez de dar un salto) y, al arrancar tras estar quieto,
/// un periodo justo (no el rato que estuvo parado).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameClock { last: Option<f64>, pub period: f64 }

pub(crate) const MAX_DT: f64 = 0.05;
const IDLE_GAP: f64 = 0.25;

impl FrameClock {
    pub fn new(period: f64) -> Self { FrameClock { last: None, period } }
    /// `now`: instante (s) en el que se mostrará el fotograma.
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
    /// Se paró (nada se mueve): el próximo fotograma vuelve a empezar con un periodo.
    pub fn rest(&mut self) { self.last = None; }
}

/// Cada cuántos refrescos se pinta: hasta ~60 fotogramas por segundo (a 240 Hz, uno de cada cuatro: cada
/// fotograma dura lo mismo en pantalla, sin dientes de sierra; +1 Hz para que 59,94/119,88 cuenten enteros).
pub(crate) fn frame_divisor(hz: f64) -> u32 { (((hz + 1.0) / 60.0).floor() as u32).max(1) }

// ---------------------------------------------------------------- la cápsula del nombre
/// La cápsula con el nombre de la app: aparece en su sitio, de un icono a otro se desliza (y el nombre
/// se funde con el nuevo, con el ancho cambiando a la vez) y se va desvaneciéndose donde estaba.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Tip {
    pub x: Spring,
    pub y: Spring,
    pub alpha: f32,
    /// El nombre que entra y el que se va (con lo que va de uno a otro, 0..1)
    pub now: String,
    pub was: Option<String>,
    pub mix: f32,
}

impl Tip {
    /// `to`: nombre y sitio (centro en x, borde de abajo) del icono de debajo, si se debe ver. true
    /// mientras se mueve.
    pub fn update(&mut self, to: Option<(&str, f32, f32)>, dt: f32, reduced: bool) -> bool {
        let mut moving = false;
        match to {
            Some((text, x, y)) => {
                if self.alpha < 0.05 || reduced {
                    // Sale de nada: aparece ya en su sitio, sin venir de donde estuvo la última vez
                    self.x = Spring::at(x); self.y = Spring::at(y);
                    if self.now != text { self.now = text.to_string(); }
                    self.was = None; self.mix = 1.0;
                } else {
                    if self.now != text {
                        // El que se ve más pasa a ser el que se va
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

/// Paso suave entre dos valores (0..1 → 0..1, con pendiente nula en los extremos).
pub(crate) fn smooth(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }

// ---------------------------------------------------------------- miniaturas de la vista previa en movimiento
/// La caja de una miniatura (izquierda, arriba, ancho) respecto al centro del borde de abajo de la tarjeta
/// (DIP). Se mide desde ahí porque la tarjeta crece hacia arriba y hacia los lados desde su icono: con el
/// mismo muelle que la tarjeta, una miniatura que se queda en su sitio va pegada a su borde.
pub(crate) fn tile_anchor(t: &CardTile, l: &CardLayout) -> (f32, f32, f32) { (t.plate[0] - l.w / 2.0, t.plate[1] - l.h, t.plate[2] - t.plate[0]) }

/// La miniatura `t` llevada a la caja (x, y, w): todas sus partes se mueven y escalan con ella.
pub(crate) fn tile_at(t: &CardTile, x: f32, y: f32, w: f32) -> CardTile {
    let k = w / (t.plate[2] - t.plate[0]).max(1.0);
    let f = |r: [f32; 4]| [x + (r[0] - t.plate[0]) * k, y + (r[1] - t.plate[1]) * k, x + (r[2] - t.plate[0]) * k, y + (r[3] - t.plate[1]) * k];
    CardTile { plate: f(t.plate), title: f(t.title), close: f(t.close), thumb: f(t.thumb) }
}

/// La misma caja encogida a `k` alrededor de su centro (`aspect`: alto / ancho de la caja).
pub(crate) fn tile_scaled(at: (f32, f32, f32), aspect: f32, k: f32) -> (f32, f32, f32) {
    let (x, y, w) = at;
    let w2 = w * k;
    (x + (w - w2) / 2.0, y + w * aspect * (1.0 - k) / 2.0, w2)
}

/// Movimiento de una miniatura: su caja con muelles (los de la tarjeta), su opacidad y lo que le queda
/// de espera antes de entrar (el escalonado al abrirse).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TileMove { pub x: Spring, pub y: Spring, pub w: Spring, pub alpha: f32, pub wait: f32 }

/// Al entrar, cada miniatura llega de un pelín más pequeña.
pub(crate) const TILE_FROM: f32 = 0.94;
/// Escalonado entre miniaturas al entrar (s) y espera extra si la tarjeta viene de otra app.
pub(crate) const TILE_STAGGER: f32 = 0.022;

impl TileMove {
    /// Nace en `at` (encogida a `from`), invisible, y entra tras `wait` segundos.
    pub fn new(at: (f32, f32, f32), aspect: f32, from: f32, wait: f32) -> Self {
        let (x, y, w) = tile_scaled(at, aspect, from);
        TileMove { x: Spring::at(x), y: Spring::at(y), w: Spring::at(w), alpha: 0.0, wait }
    }
    pub fn at(&self) -> (f32, f32, f32) { (self.x.x, self.y.x, self.w.x) }
    /// Hacia la caja `to`, apareciendo (`show`) o desvaneciéndose. true mientras se mueve.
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
            // (lo que sobra del fotograma en que acaba la espera ya cuenta para entrar)
            let left = dt - self.wait;
            self.wait = (self.wait - dt).max(0.0);
            if left > 0.0 { approach(&mut self.alpha, 1.0, left, 0.055); }
            return true;
        }
        moving |= approach(&mut self.alpha, if show { 1.0 } else { 0.0 }, dt, if show { 0.055 } else { 0.05 });
        moving
    }
}

// ---------------------------------------------------------------- huecos al arrastrar para ordenar
/// Huecos de cada sitio donde puede caer lo arrastrado (0..1 cada uno): se abre el de `to` y se cierran
/// los demás, cada uno desde lo abierto que esté (pasar rápido por varios sitios no hace saltar nada).
pub(crate) fn step_gaps(gaps: &mut Vec<Spring>, n: usize, to: usize, dt: f32, reduced: bool) -> bool {
    gaps.resize(n, Spring::at(0.0));
    let mut moving = false;
    for (k, g) in gaps.iter_mut().enumerate() {
        let t = if k == to { 1.0 } else { 0.0 };
        if reduced { *g = Spring::at(t); } else { moving |= g.step(t, dt, springs::GAP.0, springs::GAP.1); }
    }
    moving
}

/// Saltos de un icono: al abrir una app (bajos y seguidos, mientras arranca) o cuando pide atención
/// (más altos: «salta aún más alto hasta que se le hace clic»). Tiempos en segundos de un reloj propio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hops { pub attention: bool, pub t0: f32, pub until: f32 }

/// Abrir una app: medio icono de alto (la medida con la que se reproduce el Dock de macOS) y un salto
/// cada 0,62 s, hasta que sale su ventana o como mucho 10 s.
pub(crate) const LAUNCH_HOP: (f32, f32) = (0.62, 0.5);
const LAUNCH_MAX: f32 = 10.0;
/// Pedir atención: un salto discreto (un tercio de icono, más bajo que al abrir) y como mucho 3 (~2 s);
/// luego el punto de la app ya la deja marcada. El de macOS (el icono entero, sin fin) resultaba exagerado.
pub(crate) const ATTENTION_HOP: (f32, f32) = (0.70, 0.30);
pub(crate) const ATTENTION_MAX: u32 = 3;
/// Una ventana que parpadea avisa una y otra vez (Windows manda un aviso por parpadeo, ~1 por segundo, y
/// con «hasta que se le haga caso» no para). Es la misma llamada mientras no pase este rato sin avisos
/// (s): salta una vez por llamada, no sin fin.
pub(crate) const CALL_QUIET: f32 = 6.0;

/// ¿Empieza una llamada nueva (y su icono salta)? `since`: segundos desde el último aviso de esa app (None si
/// no había, o si desde entonces se le hizo caso).
pub(crate) fn new_call(since: Option<f32>) -> bool { since.is_none_or(|s| s >= CALL_QUIET) }

impl Hops {
    pub fn launch(now: f32) -> Self { Hops { attention: false, t0: now, until: now + (LAUNCH_MAX / LAUNCH_HOP.0).ceil() * LAUNCH_HOP.0 } }
    pub fn attention(now: f32) -> Self { Hops { attention: true, t0: now, until: now + ATTENTION_MAX as f32 * ATTENTION_HOP.0 } }
    fn shape(&self) -> (f32, f32) { if self.attention { ATTENTION_HOP } else { LAUNCH_HOP } }
    /// Ya no hace falta saltar (salió la ventana, se le hizo caso): acaba el salto que lleva, sin cortarlo
    /// en el aire.
    pub fn land(&mut self, now: f32) {
        let p = self.shape().0;
        let end = self.t0 + ((now - self.t0).max(0.0) / p).ceil() * p;
        self.until = self.until.min(end.max(self.t0));
    }
    /// Altura del salto (en lados de icono) en `now`, o None si ya acabó. Cada salto es una parábola: sube
    /// frenando y cae acelerando, como con gravedad, y toca el suelo un instante entre uno y otro.
    pub fn height(&self, now: f32) -> Option<f32> {
        if now >= self.until { return None; }
        let (p, hgt) = self.shape();
        let f = ((now - self.t0).max(0.0) / p).fract();
        Some(4.0 * f * (1.0 - f) * hgt)
    }
}

/// Curva de entrada y salida del Dock al ocultarse solo: lenta al arrancar y al llegar (ease-in-out
/// cúbica, como el deslizamiento del Dock de macOS).
pub(crate) fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 }
}

/// Ampliación: cada icono crece según lo cerca que tenga el ratón (`amount` = cuánto más grande en el
/// centro, 0.5 = un 50 %; `reach` = hasta dónde llega, en DIP) y los vecinos se apartan. El punto bajo
/// el ratón no se mueve: lo que crece a su izquierda empuja a la izquierda y lo de la derecha, a la
/// derecha. Devuelve (izquierda, ancho, escala) de cada casilla.
pub(crate) fn magnify(rest: &[(f32, f32)], icons: &[bool], mx: Option<f32>, amount: f32, reach: f32) -> Vec<(f32, f32, f32)> {
    let Some(mx) = mx.filter(|_| amount > 0.0005 && reach > 1.0) else { return rest.iter().map(|&(l, w)| (l, w, 1.0)).collect() };
    let k: Vec<f32> = rest.iter().zip(icons).map(|(&(l, w), &ic)| if ic && w > 0.0 { 1.0 + amount * bell(((l + w / 2.0) - mx).abs() / reach) } else { 1.0 }).collect();
    // Lo que crece antes del ratón (y la parte de la casilla que lo tiene que queda a su izquierda)
    let mut grow_left = 0.0;
    for (i, &(l, w)) in rest.iter().enumerate() {
        let g = w * (k[i] - 1.0);
        if l + w <= mx { grow_left += g; } else if l < mx && w > 0.0 { grow_left += g * ((mx - l) / w); }
    }
    let mut x = rest.first().map(|r| r.0).unwrap_or(0.0) - grow_left;
    rest.iter().zip(&k).map(|(&(_, w), &kk)| { let o = (x, w * kk, kk); x += w * kk; o }).collect()
}

/// Dónde cae un icono que se arrastra: cuántos centros (de los demás, en orden) quedan a la izquierda.
pub(crate) fn drop_index(centers: &[f32], x: f32) -> usize { centers.iter().filter(|c| **c < x).count() }

/// Un índice a la lista después de meter un elemento en `at` (lo de detrás corre un puesto).
pub(crate) fn after_insert(v: Option<usize>, at: usize) -> Option<usize> { v.map(|x| if x >= at { x + 1 } else { x }) }

/// Un índice a la lista después de quitar el elemento `i` (si era él, ya no apunta a nada).
pub(crate) fn after_remove(v: Option<usize>, i: usize) -> Option<usize> {
    match v { Some(x) if x == i => None, Some(x) if x > i => Some(x - 1), o => o }
}

/// Mueve el elemento `from` para que quede en `to` (contando sin él).
pub(crate) fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() { return; }
    let it = v.remove(from);
    let to = to.min(v.len());
    v.insert(to, it);
}

// ---------------------------------------------------------------- ancladas de la barra de tareas
/// Posición del texto `s` (UTF-16LE, sin distinguir mayúsculas en ASCII) dentro de `blob`.
pub(crate) fn utf16_find(blob: &[u8], s: &str) -> Option<usize> {
    let pat: Vec<u16> = s.encode_utf16().map(|c| if c < 128 { (c as u8).to_ascii_lowercase() as u16 } else { c }).collect();
    if pat.is_empty() || blob.len() < pat.len() * 2 { return None; }
    let at = |i: usize| { let c = u16::from_le_bytes([blob[i], blob[i + 1]]); if c < 128 { (c as u8).to_ascii_lowercase() as u16 } else { c } };
    // Los textos del registro van alineados a 2 bytes, pero por si acaso se mira cada byte
    (0..=blob.len() - pat.len() * 2).find(|&i| pat.iter().enumerate().all(|(j, c)| at(i + j * 2) == *c))
}

/// Orden de las ancladas según el registro de la barra de tareas (`Taskband\Favorites`, donde salen en su
/// orden): índices de `names` (nombres de los .lnk) por su posición; los que no aparecen, al final.
pub(crate) fn order_by_blob(blob: &[u8], names: &[String]) -> Vec<usize> {
    let mut v: Vec<(usize, usize)> = names.iter().enumerate().map(|(i, n)| (utf16_find(blob, n).unwrap_or(usize::MAX), i)).collect();
    v.sort();
    v.into_iter().map(|(_, i)| i).collect()
}

/// ¿Parece un AUMID de app empaquetada? «Nombre_editor13!App» (la familia del paquete lleva un guion
/// bajo y 13 letras o cifras del editor).
pub(crate) fn is_package_aumid(s: &str) -> bool {
    let Some((fam, app)) = s.split_once('!') else { return false };
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_';
    let Some((name, publisher)) = fam.rsplit_once('_') else { return false };
    !name.is_empty() && !app.is_empty() && publisher.len() == 13 && publisher.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.chars().all(ok) && app.chars().all(ok)
}

/// Apps empaquetadas ancladas que aparecen en el registro de la barra (posición y AUMID), en su orden.
pub(crate) fn blob_aumids(blob: &[u8]) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    let mut i = 0;
    while i + 1 < blob.len() {
        // Tramos de texto ASCII en UTF-16LE
        let start = i;
        let mut s = String::new();
        while i + 1 < blob.len() && blob[i + 1] == 0 && (0x21..0x7F).contains(&blob[i]) { s.push(blob[i] as char); i += 2; }
        if s.len() >= 8 && is_package_aumid(&s) && !out.iter().any(|o| o.1.eq_ignore_ascii_case(&s)) { out.push((start, s)); }
        if i == start { i += 1; }
    }
    out
}

// ---------------------------------------------------------------- avisos
/// Avisos pendientes de una app en el centro de notificaciones: los que llevan su AUMID o, para apps de
/// escritorio sin AUMID propio, el de su ejecutable (Windows les pone la ruta del .exe, a veces con la
/// carpeta conocida delante como «{GUID}\carpeta\app.exe»).
pub(crate) fn badge(a: &Ident, notes: &[(String, u32)]) -> u32 {
    notes.iter().filter(|(n, _)| {
        let n = norm(n);
        if a.aumid.as_deref() == Some(n.as_str()) { return true; }
        let tail = if n.starts_with('{') { n.split_once("}\\").map(|x| x.1.to_string()) } else { None };
        a.exe.as_deref().is_some_and(|e| !e.is_empty() && (n == e || tail.as_deref().is_some_and(|t| t.ends_with(".exe") && e.ends_with(&format!("\\{t}")))))
    }).map(|(_, c)| *c).sum()
}

/// Texto del aviso: hasta 99 y luego «99+».
pub(crate) fn badge_text(n: u32) -> String { if n > 99 { "99+".into() } else { n.to_string() } }

// ---------------------------------------------------------------- vista previa de las ventanas
/// Espera con el ratón quieto sobre un icono antes de enseñar sus ventanas (ms), y margen al salir del
/// icono hacia la tarjeta (o de la tarjeta al Dock) antes de cerrarla.
pub(crate) const PREVIEW_DELAY: u32 = 450;
pub(crate) const PREVIEW_GRACE: u32 = 350;

/// Qué hacer con la vista previa según lo que hay bajo el ratón.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PvStep {
    /// Nada (y, si estaba abierta, se cancela el margen de cierre)
    Keep,
    /// Empezar a esperar por el icono de debajo
    Arm,
    /// Dejar de esperar
    Disarm,
    /// Abierta y el ratón pasó a otra app con ventanas: la tarjeta se va hacia ella sin cerrarse
    Switch,
    /// Abierta y el ratón no está en su icono ni en la tarjeta: se cierra si no vuelve a tiempo
    Grace,
}

/// `shown`: la app cuya tarjeta se ve (None si no hay o se está yendo); `armed`: la que se espera;
/// `hovered`: la app con ventanas bajo el ratón en el Dock; `in_card`: el ratón está en la tarjeta.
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

/// Medidas de la tarjeta (DIP): margen interior, hueco entre miniaturas, ancho de cada una, alto de la
/// imagen y de la fila del título, radio (concéntrico: el de cada miniatura es este menos el margen).
pub(crate) const CARD_PAD: f32 = 8.0;
pub(crate) const CARD_GAP: f32 = 6.0;
pub(crate) const CARD_TILE_W: f32 = 212.0;
pub(crate) const CARD_THUMB_H: f32 = 124.0;
pub(crate) const CARD_TITLE_H: f32 = 30.0;
pub(crate) const CARD_RADIUS: f32 = 18.0;
/// Lo que más se encoge una miniatura para que quepan todas en una fila (por debajo, otra fila).
const CARD_MIN_K: f32 = 0.62;

/// Una miniatura colocada (DIP, desde la esquina de la tarjeta): la caja entera (lo que se resalta), la
/// fila del título, el botón de cerrar y la imagen ya ajustada a la forma de la ventana.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CardTile { pub plate: [f32; 4], pub title: [f32; 4], pub close: [f32; 4], pub thumb: [f32; 4] }

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct CardLayout { pub w: f32, pub h: f32, pub tiles: Vec<CardTile> }

/// Coloca las miniaturas de `aspects` (ancho / alto de cada ventana) en filas que no pasen de `max_w`.
pub(crate) fn card_layout(aspects: &[f32], max_w: f32) -> CardLayout {
    let n = aspects.len();
    if n == 0 { return CardLayout { w: 2.0 * CARD_PAD, h: 2.0 * CARD_PAD, tiles: Vec::new() }; }
    let room = (max_w - 2.0 * CARD_PAD + CARD_GAP).max(CARD_TILE_W * CARD_MIN_K + CARD_GAP);
    // (el hueco no se encoge: solo las miniaturas)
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
        // La imagen entra entera en su caja (margen de 6 a los lados), centrada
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

/// Esquina de la tarjeta (píxeles de pantalla): centrada sobre `anchor_x`, con su borde de abajo en
/// `bottom`, sin salirse de `work` (izquierda, arriba, derecha, abajo) por `margin`.
pub(crate) fn place_card(anchor_x: i32, bottom: i32, w: i32, h: i32, work: (i32, i32, i32, i32), margin: i32) -> (i32, i32) {
    let (l, t, r, _) = work;
    let x = anchor_x - w / 2;
    let x = if w + 2 * margin >= r - l { l + ((r - l) - w) / 2 } else { x.clamp(l + margin, r - margin - w) };
    let y = (bottom - h).max(t + margin);
    (x, y)
}

// ---------------------------------------------------------------- soltar archivos en el Dock
/// Qué pasa al soltar sobre lo que hay debajo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum DropAt { Nothing, Open, Trash, Pin }

/// Mantener un archivo encima del icono de una app abierta trae su ventana al frente (ms), como en la
/// barra de Windows, para poder soltarlo dentro.
pub(crate) const DROP_RAISE: u32 = 800;

/// Efecto que se anuncia (DROPEFFECT: copiar 1, mover 2, vínculo 4) con lo que permite el origen. Abrir
/// con una app no toca el archivo: copiar o, si no se deja, vínculo (nunca mover: el origen borraría el
/// suyo). La Papelera solo con mover.
pub(crate) fn drop_effect(at: DropAt, allowed: u32) -> u32 {
    match at {
        DropAt::Nothing => 0,
        DropAt::Open if allowed & 1 != 0 => 1,
        DropAt::Open if allowed & 4 != 0 => 4,
        DropAt::Open => 0,
        DropAt::Trash if allowed & 2 != 0 => 2,
        DropAt::Trash => 0,
        // Soltar en un hueco ancla lo que se suelta (un vínculo: el archivo no se mueve)
        DropAt::Pin if allowed & 4 != 0 => 4,
        DropAt::Pin if allowed & 1 != 0 => 1,
        DropAt::Pin => 0,
    }
}

/// Una ruta entre comillas para una línea de órdenes (las barras del final se doblan: si no, `\"`
/// escaparía las comillas de cierre).
pub(crate) fn quote_arg(p: &str) -> String {
    let tail = p.len() - p.trim_end_matches('\\').len();
    format!("\"{}{}\"", p, "\\".repeat(tail))
}

/// Rutas entre comillas, separadas por espacios, sin pasar de `limit` caracteres (las que no caben se
/// quedan fuera).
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

/// Cuántas entradas enseña una carpeta del Dock.
pub(crate) const STACK_MAX: usize = 12;

/// Lo que enseña una carpeta del Dock: de (nombre, modificado, es carpeta), lo más reciente primero,
/// sin lo oculto ni lo que está a medio descargar. Devuelve las elegidas y cuántas se quedan fuera.
pub(crate) fn stack_pick(mut v: Vec<(String, u64, bool)>, max: usize) -> (Vec<(String, bool)>, usize) {
    v.retain(|(n, _, _)| {
        let l = n.to_lowercase();
        !(l.starts_with('.') || l.starts_with('~') || l == "desktop.ini" || l == "thumbs.db"
            || [".tmp", ".crdownload", ".part", ".partial", ".download"].iter().any(|e| l.ends_with(e)))
    });
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    let fuera = v.len().saturating_sub(max);
    (v.into_iter().take(max).map(|(n, _, d)| (n, d)).collect(), fuera)
}

/// ¿Se puede mandar esta ruta a la Papelera? Solo rutas completas de archivos o carpetas (nunca la raíz
/// de una unidad ni algo con comodines).
pub(crate) fn recyclable(p: &str) -> bool {
    let b = p.as_bytes();
    let drive = b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    let unc = p.starts_with("\\\\") && p[2..].trim_end_matches('\\').matches('\\').count() >= 2;
    (drive || unc) && !p.contains(['*', '?', '"', '<', '>', '|']) && !p.trim_end_matches('\\').ends_with(':')
}

/// Lo que se le pasa al Explorador al soltar en su icono: una carpeta se abre; un archivo, su carpeta
/// con él seleccionado.
pub(crate) fn explorer_args(p: &str, dir: bool) -> String {
    if dir { quote_arg(p) } else { format!("/select,{}", quote_arg(p)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_dock_a_un_lado_gira_sus_coordenadas_y_vuelve() {
        // A la izquierda, el borde de la pantalla (y del Dock = w) cae en x = 0 y la fila baja de arriba abajo
        let l = View { edge: Edge::Left, w: 120.0 };
        assert_eq!(l.pt(30.0, 120.0), (0.0, 30.0));
        assert_eq!(l.pt(30.0, 0.0), (120.0, 30.0));
        // A la derecha, el borde cae en x = w
        let r = View { edge: Edge::Right, w: 120.0 };
        assert_eq!(r.pt(30.0, 120.0), (120.0, 30.0));
        for v in [l, r, View { edge: Edge::Bottom, w: 120.0 }] {
            let (a, b) = v.pt(17.0, 44.0);
            assert_eq!(v.back(a, b), (17.0, 44.0));
        }
        assert_eq!(l.rect([10.0, 20.0, 50.0, 120.0]), [0.0, 10.0, 100.0, 50.0]);
    }

    #[test]
    fn la_posicion_del_dock_se_guarda_y_se_lee() {
        let o = Opts { edge: Edge::Right, ..Opts::default() };
        assert_eq!(parse(&write(&o, None)).0.edge, Edge::Right);
        assert_eq!(parse("activado = 1").0.edge, Edge::Bottom);
        // A un lado, la tarjeta sale al costado del icono y no se sale del área de trabajo
        assert_eq!(place_card_side(100, 500, 300, 200, (0, 40, 1920, 1080), 8, true), (100, 400));
        assert_eq!(place_card_side(1800, 60, 300, 200, (0, 40, 1920, 1080), 8, false), (1500, 48));
    }

    fn w(h: isize, exe: &str, aumid: Option<&str>) -> Win { Win { hwnd: h, exe: norm(exe), aumid: aumid.map(norm), title: String::new(), min: false } }

    #[test]
    fn ini_ida_y_vuelta() {
        // Sin archivo: todo apagado y las anclas por decidir
        let (o, p) = parse("");
        assert_eq!(o, Opts::default());
        assert!(!o.on && !o.hide_taskbar);
        assert!(p.is_none());
        let pins = vec![Target::Path("C:\\Windows\\explorer.exe".into()), Target::App("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App".into())];
        let o2 = Opts { on: true, hide_taskbar: true, magnify: false, autohide: true, size: 2, running: false, trash: false, clear: true, edge: Edge::Left, mag_size: 2, dots: false, bounce: false, align: 2, smart: true, group: false, recent: true, winkeys: true, px: 64, launchpad: false, minfx: MinFx::Genie };
        let txt = write(&o2, Some(&pins));
        // El Launchpad sale de serie y se puede quitar
        assert!(Opts::default().launchpad && !parse("launchpad = 0").0.launchpad);
        // El efecto al minimizar: los tres se leen y lo desconocido deja el de serie (ninguno)
        for f in MinFx::ALL { assert_eq!(parse(&write(&Opts { minfx: f, ..o2 }, None)).0.minfx, f); }
        assert_eq!(parse("efecto_minimizar = lampara").0.minfx, MinFx::None);
        assert_eq!(parse("efecto_minimizar = GENIO").0.minfx, MinFx::Genie);
        let (o3, p3) = parse(&txt);
        assert_eq!(o3, o2);
        assert_eq!(p3.as_deref(), Some(&pins[..]));
        // Con BOM (algunos editores lo ponen) la primera línea no se pierde
        assert_eq!(parse(&format!("\u{feff}{txt}")).0, o2);
        assert_eq!(deco(&Target::Path("::separador:2".into())), Some(true));
        assert_eq!(deco(&Target::Path("::espacio:1".into())), Some(false));
        assert_eq!(deco(&pins[0]), None);
        // Lo desancló todo: se respeta la lista vacía
        let (_, p4) = parse(&write(&o2, Some(&[])));
        assert_eq!(p4, Some(vec![]));
        // Basura, comentarios, repetidas y valores raros
        let (o5, p5) = parse("; hola\nactivado = sí\ntamano = enorme\nanclada = ruta|C:\\a.exe\nanclada = RUTA|x\nanclada = ruta|c:/A.EXE\nanclada = app|\nbasura\n");
        assert!(o5.on);
        assert_eq!(o5.size, 1);
        assert_eq!(p5, Some(vec![Target::Path("C:\\a.exe".into())]));
    }

    #[test]
    fn claves_y_destinos() {
        let t = Target::App("Microsoft.WindowsStore_8wekyb3d8bbwe!App".into());
        assert_eq!(t.parsing(), "shell:AppsFolder\\Microsoft.WindowsStore_8wekyb3d8bbwe!App");
        assert_eq!(Target::from_ini(&t.to_ini()), Some(t.clone()));
        assert_eq!(Target::Path("C:/X/Y.exe".into()).key(), "p:c:\\x\\y.exe");
        // La clave de un grupo de ventanas es la misma que tendría anclado
        assert_eq!(group_key(&w(1, "C:\\X\\Y.exe", None)), Target::Path("c:\\x\\y.exe".into()).key());
        assert_eq!(group_key(&w(1, "", Some("Foo.Bar"))), Target::App("foo.bar".into()).key());
    }

    #[test]
    fn ventanas_de_cada_app() {
        let edge = Ident { exe: Some(norm("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe")), aumid: Some(norm("MSEdge")) };
        let explorer = Ident { exe: Some(norm("C:\\Windows\\explorer.exe")), aumid: None };
        let term = Ident { exe: None, aumid: Some(norm("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")) };
        let wins = vec![
            w(1, "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", Some("MSEdge")),
            // Una app web de Edge: mismo .exe, otro AUMID → otra app
            w(2, "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe", Some("MSEdge._crx_abc")),
            w(3, "C:\\Windows\\explorer.exe", None),
            w(4, "C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal_1.2_x64__8wekyb3d8bbwe\\WindowsTerminal.exe", Some("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App")),
            w(5, "D:\\Juegos\\juego.exe", None),
            w(6, "C:\\Windows\\explorer.exe", None),
            w(7, "D:\\Juegos\\juego.exe", None),
        ];
        assert!(matches(&edge, &wins[0]) && !matches(&edge, &wins[1]));
        assert!(matches(&term, &wins[3]) && !matches(&term, &wins[0]));
        // Mismo programa en otra carpeta (sin AUMID por ningún lado): cuenta
        let copia = Ident { exe: Some(norm("C:\\Otra\\juego.exe")), aumid: None };
        assert!(matches(&copia, &wins[4]));
        let (mine, others) = assign(&[edge, explorer, term], &wins, &[]);
        assert_eq!(mine, vec![vec![0], vec![2, 5], vec![3]]);
        assert_eq!(others.iter().map(|g| g.1.clone()).collect::<Vec<_>>(), vec![vec![1], vec![4, 6]]);
        // Los grupos ya vistos mantienen su sitio
        let seen = vec![group_key(&wins[4]), group_key(&wins[1])];
        let (_, others) = assign(&[], &wins[4..], &seen);
        assert_eq!(others[0].0, group_key(&wins[4]));
    }

    #[test]
    fn que_hace_un_clic() {
        assert_eq!(click(&[], 9), Click::Launch);
        // Una ventana: al frente; si ya lo está, se minimiza; minimizada, vuelve
        assert_eq!(click(&[(1, false)], 9), Click::Activate(1));
        assert_eq!(click(&[(1, false)], 1), Click::Minimize(1));
        assert_eq!(click(&[(1, true)], 1), Click::Activate(1));
        // Varias: se van alternando (la de más abajo pasa al frente)
        assert_eq!(click(&[(1, false), (2, false), (3, false)], 1), Click::Activate(3));
        assert_eq!(click(&[(3, false), (1, false), (2, false)], 3), Click::Activate(2));
        // Varias sin ninguna al frente: la más reciente que no esté minimizada
        assert_eq!(click(&[(1, true), (2, false)], 9), Click::Activate(2));
        assert_eq!(click(&[(1, true), (2, true)], 9), Click::Activate(1));
        // Mientras arranca, otro clic (el doble clic) no la abre dos veces; pasado un rato, sí
        assert!(relaunch_ok(None));
        assert!(!relaunch_ok(Some(0.0)) && !relaunch_ok(Some(0.4)) && !relaunch_ok(Some(RELAUNCH_GUARD - 0.01)));
        assert!(relaunch_ok(Some(RELAUNCH_GUARD)) && relaunch_ok(Some(9.0)));
    }

    #[test]
    fn colocacion_en_reposo() {
        let m = Metrics::of(48.0);
        assert!(m.h > m.icon && m.radius > 8.0 && m.gap > 0.0);
        let slots = [Slot::Icon(1.0), Slot::Icon(1.0), Slot::Sep(1.0), Slot::Icon(0.5)];
        let (r, total) = rest(&slots, &m);
        assert_eq!(r[0], (0.0, m.icon + m.gap));
        assert_eq!(r[2].1, m.sep);
        assert!((r[3].1 - (m.icon + m.gap) * 0.5).abs() < 1e-4);
        assert!((total - (2.0 * (m.icon + m.gap) + m.sep + (m.icon + m.gap) * 0.5)).abs() < 1e-3);
        // Sin ratón la ampliación no cambia nada
        let icons = [true, true, false, true];
        let same = magnify(&r, &icons, None, 0.6, 150.0);
        assert!(same.iter().zip(&r).all(|(a, b)| a.0 == b.0 && a.1 == b.1 && a.2 == 1.0));
    }

    #[test]
    fn ampliacion() {
        let m = Metrics::of(48.0);
        let slots = vec![Slot::Icon(1.0); 7];
        let icons = vec![true; 7];
        let (r, _) = rest(&slots, &m);
        // Ratón en el centro del cuarto icono
        let mx = r[3].0 + r[3].1 / 2.0;
        let g = magnify(&r, &icons, Some(mx), 0.6, 140.0);
        // El de debajo es el mayor (+60 %) y los vecinos, simétricos y cada vez más pequeños
        assert!((g[3].2 - 1.6).abs() < 1e-4);
        assert!((g[2].2 - g[4].2).abs() < 1e-4 && g[2].2 < g[3].2 && g[1].2 < g[2].2);
        assert!(g[0].2 >= 1.0);
        // Sin solapes, contiguos, y el punto bajo el ratón no se mueve
        for i in 1..g.len() { assert!((g[i].0 - (g[i - 1].0 + g[i - 1].1)).abs() < 1e-3); }
        assert!(((mx - g[3].0) / g[3].1 - 0.5).abs() < 1e-4);
        // Con el ratón descentrado dentro de un icono, la fracción también se mantiene
        let mx2 = r[1].0 + r[1].1 * 0.2;
        let g2 = magnify(&r, &icons, Some(mx2), 0.5, 140.0);
        assert!(((mx2 - g2[1].0) / g2[1].1 - 0.2).abs() < 1e-4);
        // Ratón fuera de la fila (a la izquierda): crece todo hacia la derecha
        let g3 = magnify(&r, &icons, Some(-500.0), 0.5, 140.0);
        assert_eq!(g3[0].0, 0.0);
        // Los separadores no crecen
        let (rs, _) = rest(&[Slot::Icon(1.0), Slot::Sep(1.0), Slot::Icon(1.0)], &m);
        let gs = magnify(&rs, &[true, false, true], Some(rs[1].0 + 1.0), 0.6, 140.0);
        assert_eq!(gs[1].2, 1.0);
        assert!((gs[1].1 - m.sep).abs() < 1e-4);
    }

    #[test]
    fn arrastrar_para_ordenar() {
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
    fn cabe_en_la_pantalla() {
        let width = |icon: f32, s: &[Slot]| { let m = Metrics::of(icon); rest(s, &m).1 + 2.0 * m.pad };
        // Cabe: el tamaño elegido, tal cual
        let pocos = vec![Slot::Icon(1.0); 10];
        assert_eq!(fit_icon(48.0, &pocos, 1000.0), 48.0);
        // Treinta apps con iconos grandes en 1280 DIP: encoge lo justo para caber
        let mut muchos = vec![Slot::Icon(1.0); 20];
        muchos.push(Slot::Sep(1.0));
        muchos.extend(vec![Slot::Icon(1.0); 10]);
        let i = fit_icon(58.0, &muchos, 1280.0);
        assert!(i < 58.0 && i > 30.0, "{i}");
        assert!(width(i, &muchos) <= 1280.0);
        assert!(width(i + 1.0, &muchos) > 1280.0, "encoge de más: {i}");
        // Mientras llega una más, encoge poco a poco (sin saltos)
        let mut prev = i;
        for k in 1..=10 {
            let mut s = muchos.clone();
            s.push(Slot::Icon(k as f32 / 10.0));
            let j = fit_icon(58.0, &s, 1280.0);
            assert!(j <= prev && prev - j < 1.0, "{prev} -> {j}");
            prev = j;
        }
        // Ni con doscientas baja de lo mínimo
        assert_eq!(fit_icon(48.0, &vec![Slot::Icon(1.0); 200], 1280.0), FIT_MIN);
    }

    #[test]
    fn indices_que_siguen_a_su_elemento() {
        // Llega una app delante de la Papelera (índice 3): lo que apuntaba a ella corre un puesto
        assert_eq!(after_insert(Some(3), 3), Some(4));
        assert_eq!(after_insert(Some(5), 3), Some(6));
        assert_eq!(after_insert(Some(2), 3), Some(2));
        assert_eq!(after_insert(None, 0), None);
        // Se va del todo el elemento 2: el de detrás retrocede y lo que lo señalaba a él, a nada
        assert_eq!(after_remove(Some(2), 2), None);
        assert_eq!(after_remove(Some(4), 2), Some(3));
        assert_eq!(after_remove(Some(1), 2), Some(1));
        assert_eq!(after_remove(None, 2), None);
        // Ida y vuelta: meter y quitar en el mismo sitio lo deja igual
        for x in 0..6 { assert_eq!(after_remove(after_insert(Some(x), 2), 2), Some(x)); }
    }

    fn blob_of(parts: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8, 1, 2, 3];
        for p in parts { b.extend([7u8, 0, 0x14, 0x1F]); b.extend(p.encode_utf16().flat_map(|c| c.to_le_bytes())); b.extend([0, 0]); }
        b
    }

    #[test]
    fn orden_de_la_barra_de_tareas() {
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
    fn avisos_de_cada_app() {
        let notes = vec![("MSEdge".to_string(), 2), ("Microsoft.WindowsStore_8wekyb3d8bbwe!App".to_string(), 3), ("{6D809377-6AF0-444B-8957-A3773F02200E}\\Telegram Desktop\\Telegram.exe".to_string(), 4)];
        let edge = Ident { exe: Some(norm("C:\\Edge\\msedge.exe")), aumid: Some(norm("MSEdge")) };
        assert_eq!(badge(&edge, &notes), 2);
        let store = Ident { exe: None, aumid: Some(norm("Microsoft.WindowsStore_8wekyb3d8bbwe!App")) };
        assert_eq!(badge(&store, &notes), 3);
        // Apps de escritorio sin AUMID propio: Windows pone su ruta (con la carpeta conocida delante)
        let tg = Ident { exe: Some(norm("C:\\Program Files\\Telegram Desktop\\Telegram.exe")), aumid: None };
        assert_eq!(badge(&tg, &notes), 4);
        let otra = Ident { exe: Some(norm("C:\\otra\\telegram2.exe")), aumid: None };
        assert_eq!(badge(&otra, &notes), 0);
        assert_eq!(badge(&Ident::default(), &notes), 0);
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(140), "99+");
    }

    #[test]
    fn medidas_de_tahoe() {
        let m = Metrics::of(48.0);
        assert_eq!((m.gap, m.pad_y, m.h, m.radius), (6.0, 9.0, 66.0, 20.0));
        // A los lados, el mismo margen que arriba y abajo (contando medio hueco del primer icono)
        assert!((m.pad + m.gap / 2.0 - m.pad_y).abs() < 1e-4);
        // Esquinas concéntricas: radio de la placa = radio del icono + margen
        assert!((m.radius - (48.0 * 0.225 + m.pad_y)).abs() < 0.5);
    }

    #[test]
    fn curva_de_ampliacion() {
        assert!((bell(0.0) - 1.0).abs() < 1e-6);
        assert_eq!(bell(1.0), 0.0);
        assert_eq!(bell(3.0), 0.0);
        // Bajando sin saltos y simétrica alrededor del ratón
        let mut prev = 1.0;
        for i in 1..=100 {
            let v = bell(i as f32 / 100.0);
            assert!(v <= prev + 1e-6 && v >= 0.0);
            assert!(prev - v < 0.05, "salto en {i}");
            prev = v;
        }
        // Hombros: en el centro casi plano, a mitad de alcance todavía algo de crecimiento
        assert!(bell(0.05) > 0.97);
        assert!(bell(0.5) > 0.25 && bell(0.5) < 0.45);
    }

    #[test]
    fn muelles() {
        // Crítico: llega sin pasarse y se queda quieto
        let mut s = Spring::at(0.0);
        let mut over = 0.0f32;
        let mut t = 0.0;
        while s.step(1.0, 1.0 / 60.0, 0.3, 1.0) { over = over.max(s.x); t += 1.0 / 60.0; assert!(t < 3.0); }
        assert_eq!(s.x, 1.0);
        assert!(over <= 1.0 + 1e-3);
        assert!(!s.step(1.0, 1.0 / 60.0, 0.3, 1.0));
        // Algo por debajo del crítico: se pasa un poco (rebote suave) y acaba en su sitio
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..240 { s.step(1.0, 1.0 / 60.0, 0.3, 0.75); peak = peak.max(s.x); }
        assert!(peak > 1.005 && peak < 1.1, "pico {peak}");
        // (el resto de comprobaciones de los muelles: `muelles_iguales_a_cualquier_ritmo` y siguientes)
        assert!((s.x - 1.0).abs() < 0.003);
        // Un fotograma que llega tarde no lo desboca
        let mut s = Spring::at(0.0);
        s.step(1.0, 0.5, 0.2, 0.9);
        assert!(s.x.is_finite() && s.x < 1.2);
    }

    /// Avanza un muelle `secs` segundos a `hz` fotogramas por segundo, cambiando de destino a `t_switch`.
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
    fn muelles_iguales_a_cualquier_ritmo() {
        // El mismo muelle a 60, 120 y 144 Hz (y cambiando de destino a mitad): el mismo sitio y la misma
        // velocidad. Con el paso fijo de antes, a 60 Hz se quedaba atrás del de 144.
        for sp in [springs::MAG_IN, springs::MAG_OUT, springs::APPEAR, springs::CARD, springs::BADGE_IN, springs::SLIDE] {
            let (a, _) = run_spring(60.0, 0.5, 0.25, sp);
            let (b, _) = run_spring(120.0, 0.5, 0.25, sp);
            let (c, _) = run_spring(144.0, 0.5, 0.25, sp);
            assert!((a.x - b.x).abs() < 1e-4 && (a.x - c.x).abs() < 1e-4, "{sp:?}: {} {} {}", a.x, b.x, c.x);
            assert!((a.v - c.v).abs() < 2e-3, "{sp:?}: v {} {}", a.v, c.v);
        }
        // Un fotograma largo da lo mismo que muchos cortos
        let mut s1 = Spring::at(0.0);
        s1.step(1.0, 0.1, 0.3, 1.0);
        let mut s2 = Spring::at(0.0);
        for _ in 0..10 { s2.step(1.0, 0.01, 0.3, 1.0); }
        assert!((s1.x - s2.x).abs() < 1e-5 && (s1.v - s2.v).abs() < 1e-4);
    }

    #[test]
    fn muelles_sin_saltos_al_cambiar_de_destino() {
        // Cambiar de destino no toca ni la posición ni la velocidad: la curva sigue sin escalones
        let mut s = Spring::at(0.0);
        for _ in 0..9 { s.step(1.0, 1.0 / 120.0, 0.3, 1.0); }
        let (x0, v0) = (s.x, s.v);
        let mut a = s;
        let mut b = s;
        a.step(1.0, 1e-4, 0.3, 1.0);
        b.step(-1.0, 1e-4, 0.3, 1.0);
        assert!((a.x - x0).abs() < 1e-3 && (b.x - x0).abs() < 1e-3);
        assert!((a.v - v0).abs() < 0.2 && (b.v - v0).abs() < 0.2);
        // Velocidad por fotograma acotada a cualquier ritmo (sin saltos de un fotograma)
        let (_, j60) = run_spring(60.0, 1.0, 0.4, springs::MAG_IN);
        let (_, j144) = run_spring(144.0, 1.0, 0.4, springs::MAG_IN);
        assert!(j60 < 12.0 && j144 < 12.0, "{j60} {j144}");
        // Por encima del crítico también va bien
        let mut s = Spring::at(0.0);
        for _ in 0..240 { s.step(1.0, 1.0 / 60.0, 0.3, 1.6); }
        assert!((s.x - 1.0).abs() < 0.003);
        // Críticos: nunca se pasan del destino
        for sp in [springs::MAG_IN, springs::APPEAR, springs::GAP, springs::TIP, springs::SLIDE, springs::LAND] {
            let mut s = Spring::at(0.0);
            for _ in 0..400 { s.step(1.0, 1.0 / 144.0, sp.0, sp.1); assert!(s.x <= 1.0 + 1e-4, "{sp:?} {}", s.x); }
        }
        // La tarjeta: se pasa poco (un 2-4 %)
        let mut s = Spring::at(0.0);
        let mut peak = 0.0f32;
        for _ in 0..400 { s.step(1.0, 1.0 / 144.0, springs::CARD.0, springs::CARD.1); peak = peak.max(s.x); }
        assert!(peak > 1.0 && peak < 1.04, "{peak}");
    }

    #[test]
    fn acercamiento_igual_a_cualquier_ritmo() {
        let run = |hz: f32| { let mut x = 0.0; for _ in 0..(0.12 * hz) as usize { approach(&mut x, 1.0, 1.0 / hz, 0.06); } x };
        assert!((run(60.0) - run(144.0)).abs() < 0.02 && (run(60.0) - run(120.0)).abs() < 0.01);
        let mut x = 0.5;
        assert!(!approach(&mut x, 0.502, 0.016, 0.06) && x == 0.502);
    }

    #[test]
    fn reloj_de_fotogramas() {
        let p = 1.0 / 120.0;
        let mut c = FrameClock::new(p);
        // El primero, tras estar quieto: un periodo (no lo que llevaba parado)
        assert!((c.tick(100.0) as f64 - p).abs() < 1e-6);
        // Con temblor de ±1 ms al despertar, el paso sigue siendo el periodo justo
        let mut t = 100.0;
        for k in 0..50 {
            t += p;
            let jitter = if k % 2 == 0 { 0.001 } else { -0.001 };
            assert!((c.tick(t + jitter) as f64 - p).abs() < 1e-6);
        }
        // Un fotograma perdido: dos periodos; muy tarde: como mucho 50 ms
        t += 2.0 * p;
        assert!((c.tick(t) as f64 - 2.0 * p).abs() < 1e-6);
        t += 0.2;
        assert!((c.tick(t) as f64 - MAX_DT).abs() < 1e-6);
        // Tras un rato parado (o al volver del reposo): un periodo
        t += 30.0;
        assert!((c.tick(t) as f64 - p).abs() < 1e-6);
        c.rest();
        assert!((c.tick(t + 0.01) as f64 - p).abs() < 1e-6);
        // Hasta ~120 fotogramas por segundo, siempre en refrescos enteros
        assert_eq!((frame_divisor(60.0), frame_divisor(120.0), frame_divisor(144.0), frame_divisor(165.0), frame_divisor(240.0), frame_divisor(360.0), frame_divisor(119.88), frame_divisor(75.0)), (1, 2, 2, 2, 4, 6, 2, 1));
    }

    #[test]
    fn capsula_del_nombre() {
        let mut t = Tip::default();
        // Aparece en su sitio (no viene de donde estuvo)
        t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false);
        assert_eq!((t.x.x, t.now.as_str(), t.was.is_none()), (300.0, "Edge", true));
        for _ in 0..30 { t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false); }
        assert!(t.alpha > 0.9);
        // A otro icono: se desliza (sin saltos) y el nombre se funde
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
        // Ida y vuelta rápida: el que vuelve no se cruza consigo mismo
        t.update(Some(("Edge", 300.0, 50.0)), 1.0 / 120.0, false);
        t.update(Some(("Terminal", 360.0, 50.0)), 1.0 / 120.0, false);
        assert_eq!(t.now, "Terminal");
        assert!(t.was.as_deref() != Some("Terminal"));
        // Se va donde estaba
        let x = t.x.x;
        for _ in 0..120 { t.update(None, 1.0 / 120.0, false); }
        assert!(t.alpha == 0.0 && t.x.x == x);
        // Igual a 60 y a 144 Hz
        let run = |hz: f32| {
            let mut t = Tip::default();
            for k in 0..(0.5 * hz) as usize { let x = if (k as f32 / hz) < 0.2 { 100.0 } else { 220.0 }; t.update(Some((if x < 150.0 { "a" } else { "b" }, x, 40.0)), 1.0 / hz, false); }
            t.x.x
        };
        assert!((run(60.0) - run(144.0)).abs() < 0.6, "{} {}", run(60.0), run(144.0));
    }

    #[test]
    fn miniaturas_que_se_mueven_con_la_tarjeta() {
        let one = card_layout(&[1.6], 1900.0);
        let two = card_layout(&[1.6, 1.6], 1900.0);
        // La caja llevada a su propio sitio no cambia
        let t = one.tiles[0];
        let (x, y, w) = tile_anchor(&t, &one);
        let back = tile_at(&t, x + one.w / 2.0, y + one.h, w);
        assert!(back.plate.iter().zip(t.plate.iter()).all(|(a, b)| (a - b).abs() < 1e-3));
        // Se abre otra ventana: la tarjeta crece y la que estaba se va a la izquierda con el mismo muelle:
        // va pegada al borde izquierdo de la tarjeta durante todo el camino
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
        // La nueva entra tras su espera, desde algo más pequeña, sin saltos de opacidad
        let mut n = TileMove::new(tile_anchor(&two.tiles[1], &two), 0.7, TILE_FROM, 0.05);
        let mut prev = 0.0;
        for k in 0..60 {
            n.step(tile_anchor(&two.tiles[1], &two), true, 1.0 / 120.0, false);
            if k < 5 { assert_eq!(n.alpha, 0.0); }
            assert!(n.alpha - prev < 0.2);
            prev = n.alpha;
        }
        assert!(n.alpha > 0.95 && (n.w.x - two.tiles[1].plate[2] + two.tiles[1].plate[0]).abs() < 0.5);
        // Encoger alrededor del centro
        let s = tile_scaled((0.0, 0.0, 100.0), 0.5, 0.9);
        assert!((s.0 - 5.0).abs() < 1e-4 && (s.1 - 2.5).abs() < 1e-4 && (s.2 - 90.0).abs() < 1e-4);
    }

    #[test]
    fn huecos_al_arrastrar() {
        // Pasar por tres sitios seguidos: cada hueco se abre o se cierra desde lo que tenía
        let mut g = Vec::new();
        g.resize(4, Spring::at(0.0));
        g[0] = Spring::at(1.0);
        let mut prev: Vec<f32> = g.iter().map(|s| s.x).collect();
        for (k, to) in [(0, 1), (8, 2), (16, 3)].iter().flat_map(|&(t0, to)| (t0..t0 + 8).map(move |k| (k, to))) {
            let _ = k;
            step_gaps(&mut g, 4, to, 1.0 / 120.0, false);
            for (a, b) in g.iter().zip(&prev) { assert!((a.x - b).abs() < 0.2, "salto {} → {}", b, a.x); }
            prev = g.iter().map(|s| s.x).collect();
        }
        for _ in 0..200 { step_gaps(&mut g, 4, 3, 1.0 / 120.0, false); }
        assert_eq!(g.iter().map(|s| s.x).collect::<Vec<_>>(), vec![0.0, 0.0, 0.0, 1.0]);
        // Con «Reducir movimiento», al momento
        step_gaps(&mut g, 4, 1, 1.0 / 120.0, true);
        assert_eq!(g[1].x, 1.0);
    }

    #[test]
    fn ampliacion_igual_a_cualquier_ritmo() {
        // La ola entera (muelle de entrada, ancho de cada icono) a 60 y a 144 Hz
        let m = Metrics::of(48.0);
        let (r, _) = rest(&vec![Slot::Icon(1.0); 7], &m);
        let icons = vec![true; 7];
        let run = |hz: f32| {
            let mut s = Spring::at(0.0);
            // (0,25 s: un número entero de fotogramas a los dos ritmos)
            for _ in 0..(0.25 * hz).round() as usize { s.step(1.0, 1.0 / hz, springs::MAG_IN.0, springs::MAG_IN.1); }
            magnify(&r, &icons, Some(r[3].0 + 10.0), 0.4 * s.x, 120.0)
        };
        let (a, b) = (run(60.0), run(144.0));
        for (p, q) in a.iter().zip(&b) { assert!((p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01); }
    }

    #[test]
    fn estilo_transparente_se_guarda() {
        let o = Opts { clear: true, ..Opts::default() };
        assert!(parse(&write(&o, None)).0.clear);
        assert!(!parse(&write(&Opts::default(), None)).0.clear);
        assert!(parse("estilo = Transparente").0.clear);
        assert!(!parse("estilo = cristal").0.clear);
    }

    #[test]
    fn rebotes() {
        let h = Hops::launch(10.0);
        let (p, hgt) = LAUNCH_HOP;
        // En el suelo al empezar y entre salto y salto; en lo alto a mitad de cada uno
        assert!(h.height(10.0).unwrap() < 1e-4);
        assert!((h.height(10.0 + p / 2.0).unwrap() - hgt).abs() < 1e-4);
        assert!(h.height(10.0 + p * 2.0 + 0.001).unwrap() < 0.01);
        // Sube frenando: el primer cuarto sube más que el segundo
        let (a, b) = (h.height(10.0 + p / 4.0).unwrap(), h.height(10.0 + p / 2.0).unwrap());
        assert!(a > b - a);
        // Como mucho 10 s
        assert!(h.height(10.0 + 10.6).is_none());
        // Sale la ventana a mitad de un salto: lo termina y para
        let mut h2 = Hops::launch(0.0);
        h2.land(p * 1.3);
        assert!(h2.height(p * 1.9).is_some());
        assert!(h2.height(p * 2.0 + 0.01).is_none());
        // Atención: discreta (más baja que al abrir) y con tope de saltos
        let at = Hops::attention(0.0);
        assert!(at.height(ATTENTION_HOP.0 / 2.0).unwrap() < hgt);
        assert!(at.height(ATTENTION_HOP.0 * ATTENTION_MAX as f32 - 0.01).is_some());
        assert!(at.height(ATTENTION_HOP.0 * ATTENTION_MAX as f32 + 0.01).is_none());
        // Aterrizar al principio no deja saltos
        let mut h3 = Hops::attention(5.0);
        h3.land(5.0);
        assert!(h3.height(5.0).is_none());
        // Una ventana que parpadea sin parar (un aviso por segundo) es una sola llamada: salta al primero y
        // no vuelve a saltar con los siguientes; tras un rato sin avisos, la siguiente es otra llamada
        assert!(new_call(None));
        let avisos = [0.0f32, 1.06, 2.12, 5.3, 6.4, 7.5];
        let saltos = avisos.windows(2).filter(|w| new_call(Some(w[1] - w[0]))).count();
        assert_eq!(saltos, 0);
        assert!(new_call(Some(CALL_QUIET)) && !new_call(Some(CALL_QUIET - 0.1)));
    }

    #[test]
    fn deslizamiento() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert_eq!(ease_in_out(1.0), 1.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        // Lenta al principio y al final
        assert!(ease_in_out(0.1) < 0.01 && ease_in_out(0.9) > 0.99);
        let mut prev = 0.0;
        for i in 1..=50 { let v = ease_in_out(i as f32 / 50.0); assert!(v >= prev); prev = v; }
    }

    #[test]
    fn vista_previa_cuando_abrir_y_cerrar() {
        use PvStep::*;
        // Cerrada: pasar por un icono con ventanas empieza la espera, y seguir encima no la reinicia
        assert_eq!(preview_step(None, None, Some("edge"), false), Arm);
        assert_eq!(preview_step(None, Some("edge"), Some("edge"), false), Keep);
        // Pasar a otro icono antes de que se abra: se espera por el nuevo
        assert_eq!(preview_step(None, Some("edge"), Some("terminal"), false), Arm);
        // Salir antes de tiempo: no se abre
        assert_eq!(preview_step(None, Some("edge"), None, false), Disarm);
        assert_eq!(preview_step(None, None, None, false), Keep);
        // Abierta: en su icono o en la tarjeta se queda; en otra app se va hacia ella; fuera, margen
        assert_eq!(preview_step(Some("edge"), None, Some("edge"), false), Keep);
        assert_eq!(preview_step(Some("edge"), None, None, true), Keep);
        assert_eq!(preview_step(Some("edge"), None, Some("terminal"), true), Keep);
        assert_eq!(preview_step(Some("edge"), None, Some("terminal"), false), Switch);
        assert_eq!(preview_step(Some("edge"), None, None, false), Grace);
        assert!(PREVIEW_DELAY >= 400 && PREVIEW_DELAY <= 500 && PREVIEW_GRACE < PREVIEW_DELAY);
    }

    #[test]
    fn vista_previa_colocacion_de_miniaturas() {
        // Una ventana apaisada: ocupa el ancho de la caja y queda centrada en alto
        let l = card_layout(&[16.0 / 9.0], 1900.0);
        assert_eq!(l.tiles.len(), 1);
        let t = l.tiles[0];
        assert_eq!(l.w, 2.0 * CARD_PAD + CARD_TILE_W);
        assert_eq!(l.h, 2.0 * CARD_PAD + CARD_TITLE_H + CARD_THUMB_H + CARD_PAD);
        assert!((t.thumb[2] - t.thumb[0]) - (CARD_TILE_W - 12.0) <= 1.0);
        assert!(t.thumb[1] >= t.title[3] && t.thumb[3] <= t.plate[3]);
        // Una alta y estrecha: ocupa el alto y se centra en ancho
        let l = card_layout(&[0.5], 1900.0);
        let t = l.tiles[0];
        assert!(((t.thumb[3] - t.thumb[1]) - CARD_THUMB_H).abs() <= 1.0);
        assert!(((t.thumb[0] + t.thumb[2]) / 2.0 - (t.plate[0] + t.plate[2]) / 2.0).abs() <= 1.0);
        // Tres en fila, sin solaparse, con el mismo hueco; el botón de cerrar dentro de su título
        let l = card_layout(&[1.6, 1.0, 2.0], 1900.0);
        assert_eq!(l.tiles.len(), 3);
        for w in l.tiles.windows(2) { assert!((w[1].plate[0] - w[0].plate[2] - CARD_GAP).abs() < 1e-3); assert_eq!(w[0].plate[1], w[1].plate[1]); }
        for t in &l.tiles { assert!(t.close[2] <= t.plate[2] && t.close[0] > t.title[0] && t.close[1] >= t.plate[1]); }
        assert!((l.w - (2.0 * CARD_PAD + 3.0 * CARD_TILE_W + 2.0 * CARD_GAP)).abs() < 1e-3);
        // Muchas en una pantalla estrecha: se encogen hasta un tope y luego pasan a otra fila
        let l = card_layout(&[1.6; 5], 800.0);
        assert!(l.w <= 800.0);
        assert!(l.tiles.iter().all(|t| t.plate[1] == l.tiles[0].plate[1]));
        let l = card_layout(&[1.6; 12], 800.0);
        assert!(l.w <= 800.0 && l.tiles.last().unwrap().plate[1] > l.tiles[0].plate[1]);
        // Aspectos raros (0, infinito) no rompen nada
        let l = card_layout(&[0.0, f32::INFINITY, f32::NAN], 1900.0);
        assert!(l.tiles.iter().all(|t| t.thumb.iter().all(|v| v.is_finite()) && t.thumb[2] > t.thumb[0]));
        assert!(card_layout(&[], 1900.0).tiles.is_empty());
    }

    #[test]
    fn vista_previa_dentro_de_la_pantalla() {
        let work = (0, 0, 1920, 1040);
        // Centrada sobre el icono
        assert_eq!(place_card(960, 900, 400, 200, work, 12), (760, 700));
        // Pegada a los bordes sin salirse
        assert_eq!(place_card(30, 900, 400, 200, work, 12), (12, 700));
        assert_eq!(place_card(1910, 900, 400, 200, work, 12), (1920 - 12 - 400, 700));
        // Más ancha que la pantalla: centrada en ella; más alta: arriba del todo
        assert_eq!(place_card(100, 900, 2000, 200, work, 12).0, -40);
        assert_eq!(place_card(960, 300, 400, 600, work, 12).1, 12);
        // Un segundo monitor a la izquierda (coordenadas negativas)
        assert_eq!(place_card(-1900, 900, 400, 200, (-1920, 0, 0, 1040), 12), (-1908, 700));
    }

    #[test]
    fn soltar_archivos() {
        // Abrir con una app: copiar, o vínculo si el origen no deja copiar; nunca mover
        assert_eq!(drop_effect(DropAt::Open, 1 | 2 | 4), 1);
        assert_eq!(drop_effect(DropAt::Open, 4), 4);
        assert_eq!(drop_effect(DropAt::Open, 2), 0);
        // La Papelera, solo moviendo; en zona vacía, nada
        assert_eq!(drop_effect(DropAt::Trash, 1 | 2 | 4), 2);
        assert_eq!(drop_effect(DropAt::Trash, 1), 0);
        assert_eq!(drop_effect(DropAt::Nothing, 7), 0);
        assert!(DROP_RAISE >= 700 && DROP_RAISE <= 1000);
        // Comillas para la línea de órdenes
        assert_eq!(quote_arg("C:\\a b\\c.txt"), "\"C:\\a b\\c.txt\"");
        assert_eq!(quote_arg("C:\\carpeta\\"), "\"C:\\carpeta\\\\\"");
        assert_eq!(quote_arg("D:\\"), "\"D:\\\\\"");
        let v = vec!["C:\\uno.txt".to_string(), "C:\\dos y tres.txt".to_string(), "C:\\cuatro.txt".to_string()];
        assert_eq!(quote_args(&v, 1000), "\"C:\\uno.txt\" \"C:\\dos y tres.txt\" \"C:\\cuatro.txt\"");
        assert_eq!(quote_args(&v, 35), "\"C:\\uno.txt\" \"C:\\dos y tres.txt\"");
        assert_eq!(quote_args(&[], 100), "");
        // A la Papelera solo rutas completas, nunca una unidad entera
        // Una carpeta del Dock: lo último primero, sin ocultos ni descargas a medias, y cuenta lo que no cabe
        let v = vec![("viejo.txt".to_string(), 10, false), ("nuevo.pdf".into(), 30, false), ("desktop.ini".into(), 99, false), ("peli.mkv.crdownload".into(), 98, false), ("Fotos".into(), 20, true)];
        assert_eq!(stack_pick(v.clone(), 12), (vec![("nuevo.pdf".to_string(), false), ("Fotos".into(), true), ("viejo.txt".into(), false)], 0));
        assert_eq!(stack_pick(v, 2).1, 1);
        assert!(recyclable("C:\\Users\\x\\a.txt") && recyclable("C:\\Users\\x\\carpeta\\") && recyclable("\\\\srv\\recurso\\a.txt"));
        assert!(!recyclable("C:\\") && !recyclable("C:") && !recyclable("a.txt") && !recyclable("C:\\*.txt") && !recyclable("\\\\srv\\recurso") && !recyclable(""));
        // El Explorador: abre la carpeta o señala el archivo
        assert_eq!(explorer_args("C:\\x", true), "\"C:\\x\"");
        assert_eq!(explorer_args("C:\\x\\a.txt", false), "/select,\"C:\\x\\a.txt\"");
    }
}
