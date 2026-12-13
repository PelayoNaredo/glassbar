//! Ventana de Configuración (como «Ajustes del Sistema» de macOS): reúne en un panel las opciones del menú
//! de clic derecho de la barra y las de config.ini que antes solo se podían tocar a mano.
//!
//! Cada control llama a la MISMA función que el menú (casi siempre `bar_action` con su id) y lee el estado
//! de la misma fuente, así que el menú y la ventana nunca se contradicen. Lo que solo vivía en config.ini
//! (`alerta_cpu`, `ciudad`) se guarda con `sys::set_config_value`.

use super::*;
use popup::{Content, Re, Ui};

/// Secciones de Bolsa y Noticias (buscador de valores, temas, fuentes propias y filtros).
#[path = "settings_feeds.rs"]
mod feeds;

const W: f32 = 640.0;
const H: f32 = 460.0;
/// Ancho de la columna de secciones.
const SIDE: f32 = 176.0;
/// Bordes del panel derecho.
const X0: f32 = SIDE + 20.0;
const X1: f32 = W - 20.0;
/// Donde empieza el contenido que se desplaza (encima va el título de la sección).
const TOP: f32 = 58.0;
const ITEM_H: f32 = 30.0;
const SIDE_Y0: f32 = 52.0;
/// Separación interior de las filas dentro de su grupo.
const IN: f32 = 14.0;
const CTL_H: f32 = 26.0;
const REPO: &str = "https://github.com/PelayoNaredo/glassbar";
/// Umbrales del aviso de procesador (0 = apagado), en el orden del selector.
const CPU_OPTS: [u32; 4] = [80, 90, 95, 0];
/// Selector del color del texto (auto, claro, oscuro) → modo de `desk::set_ink_mode` (0 auto, 1 oscuro, 2 claro).
const INK_ORDER: [u32; 3] = [0, 2, 1];
const ID_SEC0: u32 = 1;
const ID_ROW0: u32 = 10_000;
/// Hueco reservado en el id de cada fila para la animación de su selector (no es pulsable).
const SUB_ANIM: u32 = 15;

/// Doble clic en el escritorio para cambiar de cara (widgets o iconos). En esta rama aún no existe
/// `faces.rs`: al integrar, estas dos funciones pasan a ser `crate::faces::dblclick_on()` y
/// `crate::faces::toggle_dblclick()` (que además avisa a su vigilante sin reiniciar).
mod caras {
    pub fn on() -> bool { crate::faces::dblclick_on() }
    pub fn toggle() { crate::faces::toggle_dblclick(); }
}

// ---------------------------------------------------------------- secciones y filas
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Sec { General, Bar, Island, Desk, Dock, News, Stocks, Tools, Shortcuts, Profiles, Weather, About }
const SECS: [Sec; 12] = [Sec::General, Sec::Bar, Sec::Island, Sec::Desk, Sec::Dock, Sec::News, Sec::Stocks, Sec::Tools, Sec::Shortcuts, Sec::Profiles, Sec::Weather, Sec::About];
/// Cifras de Codex, en el orden de su selector.
const CODEX_CIFRAS: [crate::asistentes::CodexCifra; 3] = [crate::asistentes::CodexCifra::Semana, crate::asistentes::CodexCifra::CincoHoras, crate::asistentes::CodexCifra::Nada];
/// Pantallas que caben en el selector (las demás no se ofrecen).
const MAX_SCREENS: usize = 4;

impl Sec {
    fn label(self) -> &'static str {
        i18n::t(match self {
            Sec::General => "General", Sec::Bar => "Barra de menús", Sec::Island => "Isla y tarjeta", Sec::Desk => "Escritorio y widgets", Sec::Dock => "Dock", Sec::Tools => "Herramientas", Sec::Shortcuts => "Atajos de teclado",
            Sec::News => "Noticias", Sec::Stocks => "Bolsa",
            Sec::Profiles => "Perfiles y temas", Sec::Weather => "Tiempo", Sec::About => "Acerca de",
        })
    }
    fn glyph(self) -> &'static str {
        match self {
            Sec::General => "\u{E713}", Sec::Bar => "\u{E737}", Sec::Island => "\u{E8BD}", Sec::Desk => "\u{E8A9}", Sec::Dock => "\u{E90E}", Sec::Tools => "\u{E90F}", Sec::Shortcuts => "\u{E765}",
            Sec::News => "\u{F57E}", Sec::Stocks => "\u{E9D2}",
            Sec::Profiles => "\u{E771}", Sec::Weather => "\u{E706}", Sec::About => "\u{E946}",
        }
    }
    fn index(self) -> usize { SECS.iter().position(|s| *s == self).unwrap_or(0) }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    Autostart, Simple, NoAnim, AnimSpeed, Fuente, Lang, LangMore, Position, Solid, BarHide, BtBar, Accent, Present,
    /// En qué pantalla van la barra y el Dock
    ScreenAll, ScreenDim, ScreenBar, ScreenDock, ScreenFollow, Esquina(u8), AltDrag, Redondear,
    /// Reloj de la barra: 24/12 h y qué fecha lleva delante
    ClockHour, ClockDate, ClockSecs, ClockZone2, ClockPattern,
    /// Gestos sobre la barra: rueda, doble clic y clic central
    BarWheel, BarDouble, BarMiddle, BarVeil, BarVeilColor, BarTitle,
    /// La isla: sitio en la barra, forma y borde
    IslaSitio, IslaForma, IslaBorde, IslaLetra,
    /// Un tipo de aviso de la isla (índice en `live::CATEGORIAS`)
    AvisoCat(usize),
    CcMod(usize),
    AvisoSonido,
    /// Enlace iCal del calendario (próximo evento y «Unirse»)
    CalIcs,
    /// Carpeta de los scripts de la barra
    ScriptsDir,
    /// Carpeta de las extensiones del buscador
    SearchExtDir,
    /// Archivo de las automatizaciones
    AutoFile,
    /// Carpeta de los widgets propios
    CustomDir,
    /// Brillo automático según el sol y su «Restablecer aprendizaje»
    AutoBright, AutoBrightReset,
    CardClick, CardHover, CardGlance, Cpu, BtHud, WinNotif,
    Widgets, Widget(usize), Design(usize), Style, Ink, FaceDbl, NewsSrc, StockSyms,
    Profile, ProfileSave, ProfileDir, Theme, ConfigTodo,
    /// Editor del cristal: cada ajuste (su posición en `cristal::CLAVES`) y volver al de serie
    Glass(usize), GlassFont, GlassReset,
    City, Refresh,
    Version, Repo, Folder, Quit,
    /// Novedades de esta versión y diagnóstico para pegar en una issue
    WhatsNew, Diag, Privacy,
    /// Atajo global de la acción `i` de `atajos::TODOS`
    Hotkey(usize),
    /// «Instalar Glassbar» (solo si este exe no es la copia instalada)
    Install,
    Face, Caffeine, Pomodoro, Picker, Annotate, Note,
    // ---- tamaños de los widgets (PLAN_TAMANOS_WIDGETS, F0)
    /// Tamaño de cada widget (debajo de su interruptor, encima de su diseño)
    Size(usize),
    // ---- ordenar los widgets: ahora (y deshacer), anclaje y orden automático
    Arrange, ArrangeAnchor, ArrangeZone, ArrangeAuto, ArrangeSnap,
    /// Rotación inteligente de las pilas de widgets
    StackRotate,
    // ---- perfiles de widgets: guardar lo de ahora, el campo del nombre (al guardar o renombrar) y cada perfil
    WpSave, WpName, WpItem(usize),
    // ---- Dock
    DockOn, DockTaskbar, DockEdge, DockMagnify, DockMagSize, DockDots, DockBounce, DockAuto, DockSize, DockStyle, DockRunning, DockTrash, DockFolder(u8), DockAlign, DockSmart, DockGroup, DockRecent, DockWinKeys, DockLaunchpad, DockMinFx,
    // ---- barra de menús: cómo se ve la batería, cada elemento (su posición en `baritems::Item::ALL`) y volver a la de siempre
    BarBat, BarItem(usize), BarReset,
    /// Asistentes de IA: qué cifra va junto a cada uno y los avisos de uso
    IaClaudeUso, IaCodexCifra, IaOpenCodeTokens, IaAvisos,
    /// Widgets distintos en cada escritorio virtual
    PerDesk,
    /// Buscar actualizaciones: la de ahora (o actualizar) y hacerlo solo
    Update, UpdateAuto, UpdateBeta,
    /// Alt+Tab propio (apagado de serie): encenderlo, miniaturas o iconos, y Alt + la tecla de encima de Tab
    AltTab, AltTabVista, AltTabMisma,
}

/// Grupos de filas de cada sección (con su rótulo, en español: se traduce al pintarlo).
/// `n_widgets`: cuántos widgets hay (una fila por cada uno); `wp`: cuántos perfiles de widgets hay y si
/// se está escribiendo el nombre de uno.
fn groups(sec: Sec, n_widgets: usize, wp: (usize, bool)) -> Vec<(Option<&'static str>, Vec<Row>)> {
    use Row::*;
    match sec {
        Sec::General => vec![
            (None, vec![Autostart, Simple, Lang, LangMore]),
            (Some("Barra de menús"), vec![Position, BarHide, Solid, BarVeil, BarVeilColor, BarTitle]),
            (Some("Pantallas"), vec![ScreenAll, ScreenDim, ScreenBar, ScreenDock, ScreenFollow]),
            (Some("Aspecto"), vec![Accent, Fuente, Present, NoAnim, AnimSpeed]),
            (Some("Ventanas"), vec![AltDrag, Redondear]),
            (Some("Esquinas activas"), (0..4).map(Esquina).collect()),
            (Some("Pantalla"), vec![AutoBright, AutoBrightReset]),
            (Some("Centro de control"), (0..crate::ccenter::MODULOS.len()).map(CcMod).collect()),
        ],
        // Cada lado en el orden en que se ve (de izquierda a derecha); el centro es de la isla
        Sec::Bar => {
            let l = baritems::layout();
            let idx = |i: &baritems::Item| BarItem(baritems::Item::ALL.iter().position(|x| x == i).unwrap_or(0));
            vec![
                (None, vec![BarBat]),
                (Some("Reloj"), vec![ClockHour, ClockDate, ClockSecs, ClockZone2, ClockPattern, CalIcs]),
                (Some("Asistentes de IA"), vec![IaClaudeUso, IaCodexCifra, IaOpenCodeTokens, IaAvisos]),
                (Some("A la izquierda"), l.left.iter().map(idx).collect()),
                (Some("A la derecha"), l.right.iter().map(idx).collect()),
                (Some("Gestos"), vec![BarWheel, BarDouble, BarMiddle]),
                (Some("Scripts"), vec![ScriptsDir]),
                (None, vec![BarReset]),
            ]
        }
        Sec::Island => vec![
            (None, vec![IslaSitio, IslaForma, IslaBorde, IslaLetra]),
            (Some("Tarjeta de la isla"), vec![CardClick, CardHover, CardGlance]),
            (Some("Avisos"), vec![Cpu, BtHud, WinNotif, AvisoSonido]),
            (Some("Qué avisos salen"), (0..crate::live::CATEGORIAS.len()).map(AvisoCat).collect()),
        ],
        Sec::Desk => vec![
            (None, vec![Widgets, PerDesk]),
            (Some("Perfiles de widgets"), std::iter::once(WpSave).chain(wp.1.then_some(WpName)).chain((0..wp.0).map(WpItem)).collect()),
            (Some("Ordenar"), vec![Arrange, ArrangeAnchor, ArrangeZone, ArrangeAuto, ArrangeSnap]),
            (Some("Pilas"), vec![StackRotate]),
            // Cada widget y, debajo, su diseño si tiene más de uno
            (Some("Widgets"), (0..n_widgets).flat_map(|i| {
                let mut v = vec![Widget(i)];
                // (tamaños de los widgets, F0)
                if desk::size_items().get(i).is_some_and(|z| z.0.len() > 1) { v.push(Size(i)); }
                if desk::variant_items().get(i).is_some_and(|d| d.0.len() > 1) { v.push(Design(i)); }
                v
            }).collect()),
            (Some("Noticias y bolsa"), vec![NewsSrc, StockSyms]),
            (Some("Widgets propios"), vec![CustomDir]),
            (Some("Aspecto"), vec![Style, Ink]),
            (Some("Doble escritorio"), vec![Face, FaceDbl]),
        ],
        Sec::Dock => vec![
            (None, vec![DockOn]),
            (Some("Barra de tareas de Windows"), vec![DockTaskbar]),
            (Some("Aspecto"), vec![DockEdge, DockAlign, DockStyle, DockSize, DockMagnify, DockMagSize, DockAuto, DockSmart, DockBounce, DockMinFx]),
            (Some("Contenido"), vec![DockLaunchpad, DockRunning, DockGroup, DockRecent, DockDots, DockFolder(0), DockFolder(1), DockTrash, DockWinKeys]),
        ],
        Sec::Shortcuts => vec![
            (Some("Glassbar"), (0..crate::atajos::PROPIOS).map(Hotkey).collect()),
            (Some("Colocar la ventana activa"), (crate::atajos::PROPIOS..crate::atajos::TODOS.len()).map(Hotkey).collect()),
            (Some("Alt+Tab"), vec![AltTab, AltTabVista, AltTabMisma]),
        ],
        Sec::Tools => vec![
            (None, vec![Caffeine, Pomodoro]),
            (None, vec![Picker, Annotate, Note]),
            (Some("Buscador"), vec![SearchExtDir]),
            (Some("Automatizaciones"), vec![AutoFile]),
        ],
        Sec::Profiles => vec![
            (Some("Perfiles"), vec![Profile, ProfileSave, ProfileDir]),
            (Some("Cristal"), (0..crate::cristal::CLAVES.len()).map(Glass).chain([GlassFont, GlassReset]).collect()),
            (Some("Tema"), vec![Theme, ConfigTodo]),
        ],
        Sec::Weather => vec![(None, vec![City, Refresh])],
        // Las dibuja `feeds` (no son filas de las de aquí)
        Sec::News | Sec::Stocks => vec![],
        Sec::About => vec![(None, std::iter::once(Version).chain((!crate::instalar::instalada()).then_some(Install)).chain([Update, UpdateAuto, UpdateBeta, WhatsNew, Repo, Folder, Diag, Privacy]).collect()), (None, vec![Quit])],
    }
}

/// Filas de una sección en orden (el índice de cada una va en el id de sus zonas pulsables).
fn rows_of(sec: Sec, n_widgets: usize, wp: (usize, bool)) -> Vec<Row> { groups(sec, n_widgets, wp).into_iter().flat_map(|g| g.1).collect() }

/// Id de una zona pulsable: sección, fila y parte (0 = la fila entera, 1.. = cada opción o botón). Hasta
/// 250 filas por sección (con 14 widgets y los perfiles de widgets, «Escritorio y widgets» pasa de 60).
fn id_of(sec: usize, row: usize, sub: u32) -> u32 { ID_ROW0 + sec as u32 * ROWS_SPAN + row as u32 * 16 + sub }
fn decode(id: u32) -> Option<(usize, usize, u32)> {
    let r = id.checked_sub(ID_ROW0)?;
    Some(((r / ROWS_SPAN) as usize, ((r % ROWS_SPAN) / 16) as usize, (r % ROWS_SPAN) % 16))
}
const ROWS_SPAN: u32 = 4000;

/// Umbral de `alerta_cpu` → opción del selector. Sin valor (o ilegible) es 90 %, el de `live`.
fn cpu_index(v: Option<&str>) -> usize {
    match v.and_then(|s| s.trim().parse::<u32>().ok()) {
        Some(0) => 3,
        Some(n) if n <= 85 => 0,
        Some(n) if n <= 92 => 1,
        Some(_) => 2,
        None => 1,
    }
}
fn cpu_value(i: usize) -> u32 { CPU_OPTS[i.min(CPU_OPTS.len() - 1)] }

// ---------------------------------------------------------------- estado (leído de las mismas fuentes que el menú)
#[derive(Clone, PartialEq, Default, Debug)]
struct State {
    autostart: bool,
    lang: i8,
    bottom: bool,
    solid: bool,
    accent: Option<usize>,
    present: bool,
    card: [bool; 3],
    cpu: usize,
    /// Bluetooth: icono en la barra y avisos en la isla
    bt_bar: bool,
    bt_hud: bool,
    win_notif: bool,
    /// Brillo automático encendido, y si la pantalla deja cambiar el brillo
    auto_bright: bool,
    bright_ok: bool,
    widgets: bool,
    each: Vec<(&'static str, bool)>,
    /// Diseños que admiten el tamaño actual de cada widget y la posición del elegido
    designs: Vec<(Vec<&'static str>, usize)>,
    // ---- tamaños de los widgets (F0): rótulos cortos, elegido y su nombre
    sizes: Vec<(Vec<&'static str>, usize, &'static str)>,
    // ---- ordenar: anclaje (índice de `Anchor::ALL`), «Ordenar solos» y si se puede deshacer
    arr_anchor: usize,
    arr_zone: usize,
    arr_snap: bool,
    arr_auto: bool,
    arr_undo: bool,
    /// Rotación inteligente de las pilas de widgets
    stack_rot: bool,
    // ---- perfiles de widgets: nombre, si es del usuario, cuántos widgets, miniatura y su proporción
    wps: Vec<(String, bool, usize, Vec<[f32; 4]>, f32)>,
    floating: bool,
    ink: i8,
    face_dbl: bool,
    profile: Option<usize>,
    saved: [bool; 3],
    city: String,
    latlon: bool,
    away: bool,
    caffeine: bool,
    pomo: bool,
    note: bool,
    /// Opciones del Dock
    dock: crate::dock::model::Opts,
    /// Pantallas conectadas (sus nombres cortos), la de la barra y la del Dock
    screens: (Vec<String>, usize, usize),
    screens_all: bool,
    screens_dim: usize,
    hora: baritems::Hora,
    fecha: baritems::Fecha,
    /// Barra de menús: qué enseña, dónde, y cómo se ve la batería
    bar: baritems::Layout,
    bat: baritems::Bat,
    per_desk: bool,
    ia: crate::asistentes::Opciones,
    upd: crate::actualizar::Estado,
    upd_auto: bool,
    upd_ok: bool,
    /// El cristal elegido (editor de tema en vivo)
    cristal: crate::cristal::Cristal,
    /// Alt+Tab propio: encendido, vista de iconos, misma app
    alt_tab: (bool, bool, bool),
}

fn read() -> State {
    State {
        autostart: sys::autostart_enabled(),
        lang: i18n::mode(),
        bottom: crate::bar_bottom(),
        solid: crate::solid_bar(),
        accent: profiles::accent_index(),
        present: profiles::presenting(),
        card: [card::opt(card::OPT_CLICK), card::opt(card::OPT_HOVER), card::opt(card::OPT_GLANCE)],
        cpu: cpu_index(sys::config_value("alerta_cpu").as_deref()),
        bt_bar: bluetooth::bar_opt(),
        bt_hud: bluetooth::hud_opt(),
        win_notif: crate::avisos_win::activo(),
        auto_bright: crate::brillo::activo(),
        bright_ok: crate::brillo::compatible(),
        widgets: desk::enabled(),
        each: desk::menu_items(),
        designs: desk::variant_items(),
        sizes: desk::size_items(),
        arr_anchor: desk::arrange::Anchor::ALL.iter().position(|a| *a == desk::arrange::anchor()).unwrap_or(0),
        arr_zone: desk::arrange::Zone::ALL.iter().position(|z| *z == desk::arrange::zone()).unwrap_or(0),
        arr_snap: desk::arrange::snap_on(),
        arr_auto: desk::arrange::auto_on(),
        arr_undo: desk::arrange::can_undo(),
        stack_rot: desk::pila::rotation_on(),
        wps: desk::arrange::perfiles::names().into_iter().zip(desk::arrange::perfiles::thumbs()).map(|((n, u), (c, r, a))| (n, u, c, r, a)).collect(),
        floating: desk::floating(),
        ink: desk::ink_mode(),
        face_dbl: caras::on(),
        profile: profiles::active(),
        saved: [0, 1, 2].map(profiles::exists),
        city: sys::config_value("ciudad").unwrap_or_default(),
        latlon: sys::config_value("lat").is_some() && sys::config_value("lon").is_some(),
        away: crate::faces::AWAY.load(std::sync::atomic::Ordering::Relaxed),
        caffeine: crate::live::caffeine_on(),
        pomo: crate::live::POMO.load(std::sync::atomic::Ordering::Relaxed) != 0,
        note: crate::notes::is_open(),
        dock: crate::dock::opts(),
        screens_all: crate::pantallas::en_todas(),
        screens_dim: crate::pantallas::atenuar(),
        hora: baritems::hora(),
        fecha: baritems::fecha(),
        screens: {
            let (v, b, d) = crate::pantallas::eleccion();
            ((0..v.len().min(MAX_SCREENS)).map(|i| crate::pantallas::etiqueta(&v, i)).collect(), b, d)
        },
        bar: baritems::layout(),
        bat: baritems::battery(),
        per_desk: desk::per_desktop(),
        ia: crate::asistentes::opciones(),
        upd: crate::actualizar::estado(),
        upd_auto: crate::actualizar::activo(),
        upd_ok: crate::actualizar::puede(),
        cristal: crate::cristal::actual(),
        alt_tab: (crate::dock::alttab::activo(), crate::dock::alttab::vista() == crate::dock::alttab_model::Vista::Iconos, crate::dock::alttab::misma_app()),
    }
}

// ---------------------------------------------------------------- qué hace cada control
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
    /// La acción del menú con ese id; el panel sigue abierto.
    Bar(u32),
    /// Igual, pero cierra el panel (reinicia Glassbar, abre un diálogo o una carpeta).
    BarClose(u32),
    Autostart(bool),
    Style,
    FaceDbl,
    Cpu(usize),
    BtBar(bool),
    BtHud(bool),
    WinNotif(bool),
    AutoBright(bool),
    AutoBrightReset,
    SaveProfile,
    Url,
    WhatsNew,
    Diag,
    Privacy,
    HotkeyRec(usize),
    DockFolder(u8),
    ScriptsDir,
    SearchExtDir,
    AutoFile,
    CustomDir,
    CalPaste,
    /// Reloj: segundos, elegir o quitar el segundo reloj y escribir o quitar el formato propio
    ClockSecs(bool), Zone2Pick, Zone2Clear, PatternEdit, PatternClear,
    BarWheel(baritems::Rueda), BarDouble(baritems::Gesto), BarMiddle(baritems::Gesto), BarVeil(usize), BarVeilColor(usize), AnimSpeed(usize), Fuente(usize), BarTitle(bool), IslaSitio(usize), IslaForma(usize), IslaBorde(bool), IslaLetra(bool), AvisoCat(usize, bool), CcMod(usize, bool), AvisoSonido(bool),
    /// Un ajuste del cristal (cuál y la opción elegida) y volver al de serie
    Glass(usize, usize), GlassReset,
    CalClear,
    HotkeyClear(usize),
    Folder,
    EditConfig,
    EditCity,
    SaveCity,
    Design(usize, usize),
    // ---- tamaños de los widgets (F0): widget y posición del tamaño en su lista
    Size(usize, usize),
    // ---- ordenar: anclaje elegido y «Ordenar solos»
    Anchor(usize),
    Zone(usize),
    ArrangeAuto,
    ArrangeSnap,
    StackRotate,
    // ---- perfiles de widgets: vista previa de uno, empezar a escribir el nombre (nuevo o de uno), borrar,
    // guardar lo escrito o dejarlo
    WpApply(usize),
    WpSaveStart,
    WpRename(usize),
    WpDelete(usize),
    WpCommit,
    WpCancel,
    /// Opción del Dock.
    Dock(crate::dock::Set),
    /// Abrir la ventana de la instalación (este mismo exe con `--instalar`).
    Install,
    // ---- barra de menús: modo de la batería, enseñar u ocultar, mover un puesto, pasar al otro lado y volver a la de siempre
    BarBat(usize),
    BarShow(usize, bool),
    BarMove(usize, i32),
    BarSwap(usize),
    BarReset,
    ScreenAll(bool),
    ScreenDim(usize),
    ClockHour(baritems::Hora),
    ClockDate(baritems::Fecha),
    ScreenBar(usize),
    ScreenDock(usize),
    ScreenFollow(bool),
    Esquina(u8, u8),
    AltDrag(bool),
    Redondear(bool),
    Ia(crate::asistentes::Opciones),
    PerDesk(bool),
    UpdCheck,
    UpdGo,
    UpdAuto(bool),
    UpdBeta(bool),
    /// Alt+Tab propio: encender, vista de iconos, misma app
    AltTab(bool),
    AltTabIconos(bool),
    AltTabMisma(bool),
    /// Ir a otra sección.
    Go(Sec),
    Nothing,
}

/// Si un elemento de la barra puede subir (ir a la izquierda) o bajar un puesto dentro de su lado.
fn bar_moves(l: &baritems::Layout, it: baritems::Item) -> (bool, bool) {
    let v = if l.side_of(it) == baritems::Side::Left { &l.left } else { &l.right };
    let p = v.iter().position(|x| *x == it).unwrap_or(0);
    (p > 0, p + 1 < v.len())
}

fn action(row: Row, sub: u32, st: &State) -> Act {
    use Row::*;
    let pick = |n: u32| (1..=n).contains(&sub).then(|| sub - 1);
    match row {
        Autostart if sub == 0 => Act::Autostart(!st.autostart),
        Simple if sub == 0 => Act::Bar(crate::BAR_SIMPLE),
        Lang => match pick(3) { Some(i) if i as i8 != st.lang => Act::Bar(crate::BAR_LANG0 + i), _ => Act::Nothing },
        LangMore => match pick(i18n::OTROS.len() as u32) { Some(i) if i as i8 + 3 != st.lang => Act::Bar(crate::BAR_LANG0 + 3 + i), _ => Act::Nothing },
        ScreenAll if sub == 0 && st.screens.0.len() > 1 => Act::ScreenAll(!st.screens_all),
        ScreenDim if st.screens_all && st.screens.0.len() > 1 => match pick(3) { Some(i) if i as usize != st.screens_dim => Act::ScreenDim(i as usize), _ => Act::Nothing },
        ClockHour => match pick(2) { Some(i) if baritems::Hora::ALL[i as usize] != st.hora => Act::ClockHour(baritems::Hora::ALL[i as usize]), _ => Act::Nothing },
        ClockDate => match pick(3) { Some(i) if baritems::Fecha::ALL[i as usize] != st.fecha => Act::ClockDate(baritems::Fecha::ALL[i as usize]), _ => Act::Nothing },
        ScreenBar => match pick(st.screens.0.len() as u32) { Some(i) if i as usize != st.screens.1 => Act::ScreenBar(i as usize), _ => Act::Nothing },
        ScreenFollow if sub == 0 && st.dock.on => Act::ScreenFollow(!crate::pantallas::sigue()),
        AltDrag if sub == 0 => Act::AltDrag(!crate::altarrastre::on()),
        Redondear if sub == 0 => Act::Redondear(!crate::altarrastre::redondear_on()),
        Esquina(e) => match pick(crate::esquinas::EN_AJUSTES as u32) { Some(i) if i as u8 != crate::esquinas::conf()[e as usize] => Act::Esquina(e, i as u8), _ => Act::Nothing },
        ScreenDock if st.dock.on => match pick(st.screens.0.len() as u32) { Some(i) if i as usize != st.screens.2 => Act::ScreenDock(i as usize), _ => Act::Nothing },
        Position => match pick(2) {
            Some(0) if st.bottom => Act::BarClose(crate::BAR_POS_TOP),
            Some(1) if !st.bottom => Act::BarClose(crate::BAR_POS_BOTTOM),
            _ => Act::Nothing,
        },
        Solid if sub == 0 => Act::Bar(crate::BAR_SOLID),
        BarHide if sub == 0 => Act::Bar(crate::BAR_AUTOHIDE),
        BtBar if sub == 0 => Act::BtBar(!st.bt_bar),
        BtHud if sub == 0 => Act::BtHud(!st.bt_hud),
        WinNotif if sub == 0 => Act::WinNotif(!st.win_notif),
        // Sin brillo por software (monitor de sobremesa) no se puede encender
        AutoBright if sub == 0 && (st.bright_ok || st.auto_bright) => Act::AutoBright(!st.auto_bright),
        AutoBrightReset if sub == 1 && st.bright_ok => Act::AutoBrightReset,
        Accent => match pick(profiles::ACCENTS.len() as u32) { Some(i) if st.accent != Some(i as usize) => Act::Bar(crate::BAR_ACCENT0 + i), _ => Act::Nothing },
        Present if sub == 0 => Act::Bar(crate::BAR_PRESENT),
        NoAnim if sub == 0 => Act::Bar(crate::BAR_NO_ANIM),
        AnimSpeed => match pick(3) { Some(i) => Act::AnimSpeed(i as usize), None => Act::Nothing },
        // (la misma tipografía sale también en el editor del cristal)
        Fuente | GlassFont => match pick(crate::TIPOGRAFIAS.len() as u32) { Some(i) if Some(i as usize) != crate::tipografia_idx() => Act::Fuente(i as usize), _ => Act::Nothing },
        CardClick if sub == 0 => Act::Bar(crate::BAR_CARD_CLICK),
        CardHover if sub == 0 => Act::Bar(crate::BAR_CARD_HOVER),
        CardGlance if sub == 0 => Act::Bar(crate::BAR_CARD_GLANCE),
        Cpu => match pick(4) { Some(i) if i as usize != st.cpu => Act::Cpu(i as usize), _ => Act::Nothing },
        Widgets if sub == 0 => Act::Bar(crate::BAR_WIDGETS),
        Widget(i) if sub == 0 && st.widgets && i < st.each.len() => Act::Bar(crate::BAR_WIDGET0 + i as u32),
        Design(i) => match (pick(st.designs.get(i).map(|d| d.0.len() as u32).unwrap_or(0)), st.designs.get(i)) { (Some(n), Some(d)) if n as usize != d.1 => Act::Design(i, n as usize), _ => Act::Nothing },
        // (tamaños de los widgets, F0)
        Size(i) => match (pick(st.sizes.get(i).map(|z| z.0.len() as u32).unwrap_or(0)), st.sizes.get(i)) { (Some(n), Some(z)) if n as usize != z.1 => Act::Size(i, n as usize), _ => Act::Nothing },
        Arrange if sub == 1 && st.widgets => Act::Bar(crate::BAR_ARRANGE),
        Arrange if sub == 2 && st.widgets && st.arr_undo => Act::Bar(crate::BAR_ARRANGE_UNDO),
        ArrangeAnchor => match pick(desk::arrange::Anchor::ALL.len() as u32) { Some(i) if i as usize != st.arr_anchor => Act::Anchor(i as usize), _ => Act::Nothing },
        ArrangeZone => match pick(desk::arrange::Zone::ALL.len() as u32) { Some(i) if i as usize != st.arr_zone => Act::Zone(i as usize), _ => Act::Nothing },
        ArrangeAuto if sub == 0 => Act::ArrangeAuto,
        ArrangeSnap if sub == 0 => Act::ArrangeSnap,
        StackRotate if sub == 0 => Act::StackRotate,
        WpSave if sub == 1 => Act::WpSaveStart,
        WpName if sub == 2 => Act::WpCommit,
        WpName if sub == 3 => Act::WpCancel,
        WpItem(i) if i < st.wps.len() => match sub {
            1 => Act::WpApply(i),
            2 if st.wps[i].1 => Act::WpRename(i),
            3 if st.wps[i].1 => Act::WpDelete(i),
            _ => Act::Nothing,
        },
        Style => match pick(2) { Some(i) if (i == 0) != st.floating => Act::Style, _ => Act::Nothing },
        Ink => match pick(3) { Some(i) if INK_ORDER[i as usize] as i8 != st.ink => Act::Bar(crate::BAR_INK0 + INK_ORDER[i as usize]), _ => Act::Nothing },
        FaceDbl if sub == 0 => Act::FaceDbl,
        NewsSrc if sub == 1 => Act::Go(Sec::News),
        StockSyms if sub == 1 => Act::Go(Sec::Stocks),
        // Un perfil ya guardado se carga y Glassbar se reinicia; uno vacío guarda en él lo de ahora
        Profile => match pick(3) {
            Some(i) if st.profile != Some(i as usize) => if st.saved[i as usize] { Act::BarClose(crate::BAR_PROFILE0 + i) } else { Act::Bar(crate::BAR_PROFILE0 + i) },
            _ => Act::Nothing,
        },
        ProfileSave if sub == 1 && st.profile.is_some() => Act::SaveProfile,
        ProfileDir if sub == 1 => Act::BarClose(crate::BAR_PROFILES_DIR),
        Theme if sub == 1 => Act::BarClose(crate::BAR_THEME_EXPORT),
        Theme if sub == 2 => Act::BarClose(crate::BAR_THEME_IMPORT),
        ConfigTodo if sub == 1 => Act::BarClose(crate::BAR_CONFIG_EXPORT),
        ConfigTodo if sub == 2 => Act::BarClose(crate::BAR_CONFIG_IMPORT),
        City if sub == 1 => Act::EditCity,
        City if sub == 2 => Act::SaveCity,
        Refresh if sub == 1 => Act::Bar(crate::BAR_WEATHER_NOW),
        Repo if sub == 1 => Act::Url,
        WhatsNew if sub == 1 => Act::WhatsNew,
        Diag if sub == 1 => Act::Diag,
        Privacy if sub == 1 => Act::Privacy,
        ScriptsDir if sub == 1 => Act::ScriptsDir,
        SearchExtDir if sub == 1 => Act::SearchExtDir,
        AutoFile if sub == 1 => Act::AutoFile,
        CustomDir if sub == 1 => Act::CustomDir,
        Folder if sub == 1 => Act::Folder,
        Folder if sub == 2 => Act::EditConfig,
        Face => match pick(2) { Some(i) if (i == 1) != st.away => Act::Bar(crate::BAR_FACE), _ => Act::Nothing },
        Caffeine if sub == 0 => Act::Bar(crate::BAR_CAFFEINE),
        AltTab if sub == 0 => Act::AltTab(!st.alt_tab.0),
        AltTabVista if st.alt_tab.0 => match pick(2) { Some(i) if (i == 1) != st.alt_tab.1 => Act::AltTabIconos(i == 1), _ => Act::Nothing },
        AltTabMisma if sub == 0 && st.alt_tab.0 => Act::AltTabMisma(!st.alt_tab.2),
        Pomodoro if sub == 0 => Act::Bar(crate::BAR_POMODORO),
        Picker if sub == 1 => Act::BarClose(crate::BAR_PICKER),
        Annotate if sub == 1 => Act::BarClose(crate::BAR_ANOTAR),
        Note if sub == 0 => Act::BarClose(crate::BAR_NOTE),
        Hotkey(i) if sub == 1 => Act::HotkeyRec(i),
        Hotkey(i) if sub == 2 => Act::HotkeyClear(i),
        Quit if sub == 1 => Act::BarClose(crate::BAR_QUIT),
        Install if sub == 1 => Act::Install,
        DockOn if sub == 0 => Act::Dock(crate::dock::Set::On(!st.dock.on)),
        DockTaskbar if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Taskbar(!st.dock.hide_taskbar)),
        DockMagnify if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Magnify(!st.dock.magnify)),
        DockEdge if st.dock.on => match pick(3) { Some(i) if crate::dock::model::Edge::ALL[i as usize] != st.dock.edge => Act::Dock(crate::dock::Set::Edge(crate::dock::model::Edge::ALL[i as usize])), _ => Act::Nothing },
        DockMagSize if st.dock.on && st.dock.magnify => match pick(3) { Some(i) if i as u8 != st.dock.mag_size => Act::Dock(crate::dock::Set::MagSize(i as u8)), _ => Act::Nothing },
        DockDots if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Dots(!st.dock.dots)),
        DockBounce if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Bounce(!st.dock.bounce)),
        DockAuto if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Auto(!st.dock.autohide)),
        DockSmart if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Smart(!st.dock.smart)),
        DockGroup if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Group(!st.dock.group)),
        DockRecent if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Recent(!st.dock.recent)),
        DockWinKeys if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::WinKeys(!st.dock.winkeys)),
        DockMinFx if st.dock.on => match pick(3) { Some(i) if crate::dock::model::MinFx::ALL[i as usize] != st.dock.minfx => Act::Dock(crate::dock::Set::MinFx(crate::dock::model::MinFx::ALL[i as usize])), _ => Act::Nothing },
        DockAlign if st.dock.on => match pick(3) { Some(i) if i as u8 != st.dock.align => Act::Dock(crate::dock::Set::Align(i as u8)), _ => Act::Nothing },
        DockRunning if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Running(!st.dock.running)),
        DockFolder(i) if sub == 0 && st.dock.on => Act::DockFolder(i),
        IslaSitio => match pick(3) { Some(i) => Act::IslaSitio(i as usize), None => Act::Nothing },
        IslaForma => match pick(2) { Some(i) => Act::IslaForma(i as usize), None => Act::Nothing },
        AvisoSonido if sub == 0 => Act::AvisoSonido(!crate::live::sonido_on()),
        AvisoCat(i) if sub == 0 => Act::AvisoCat(i, !crate::live::categoria_on(i)),
        CcMod(i) if sub == 0 => Act::CcMod(i, !crate::ccenter::modulo_on(i)),
        IslaLetra if sub == 0 => Act::IslaLetra(!crate::letras::on()),
        IslaBorde if sub == 0 => Act::IslaBorde(!baritems::isla_borde()),
        BarVeil => match pick(4) { Some(i) => Act::BarVeil(i as usize), None => Act::Nothing },
        BarVeilColor => match pick(2) { Some(i) => Act::BarVeilColor(i as usize), None => Act::Nothing },
        BarTitle if sub == 0 => Act::BarTitle(!baritems::titulo()),
        BarWheel => match pick(4) { Some(i) => Act::BarWheel(baritems::Rueda::ALL[i as usize]), None => Act::Nothing },
        BarDouble => match pick(4) { Some(i) => Act::BarDouble(baritems::Gesto::ALL[i as usize]), None => Act::Nothing },
        BarMiddle => match pick(4) { Some(i) => Act::BarMiddle(baritems::Gesto::ALL[i as usize]), None => Act::Nothing },
        ClockSecs if sub == 0 => Act::ClockSecs(!baritems::segundos()),
        ClockZone2 if sub == 1 => if baritems::zona2().is_some() { Act::Zone2Clear } else { Act::Zone2Pick },
        ClockPattern if sub == 1 => Act::PatternEdit,
        ClockPattern if sub == 2 => Act::PatternClear,
        CalIcs if sub == 1 => if crate::eventos::enlace().is_some() { Act::CalClear } else { Act::CalPaste },
        DockTrash if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Trash(!st.dock.trash)),
        DockLaunchpad if sub == 0 && st.dock.on => Act::Dock(crate::dock::Set::Launchpad(!st.dock.launchpad)),
        DockSize if st.dock.on => match pick(3) { Some(i) if i as u8 != st.dock.size || st.dock.px > 0 => Act::Dock(crate::dock::Set::Size(i as u8)), _ => Act::Nothing },
        DockStyle if st.dock.on => match pick(2) { Some(i) if (i == 1) != st.dock.clear => Act::Dock(crate::dock::Set::Clear(i == 1)), _ => Act::Nothing },
        BarBat => match pick(3) { Some(i) if baritems::Bat::ALL[i as usize] != st.bat => Act::BarBat(i as usize), _ => Act::Nothing },
        BarItem(i) if i < baritems::Item::ALL.len() => {
            let it = baritems::Item::ALL[i];
            let (up, down) = bar_moves(&st.bar, it);
            match sub {
                0 => Act::BarShow(i, !st.bar.shown(it)),
                1 if up => Act::BarMove(i, -1),
                2 if down => Act::BarMove(i, 1),
                3 => Act::BarSwap(i),
                _ => Act::Nothing,
            }
        }
        BarReset if sub == 1 => Act::BarReset,
        IaClaudeUso if sub == 0 => Act::Ia(crate::asistentes::Opciones { claude_uso: !st.ia.claude_uso, ..st.ia }),
        IaCodexCifra => match pick(3) {
            Some(i) if CODEX_CIFRAS[i as usize] != st.ia.codex => Act::Ia(crate::asistentes::Opciones { codex: CODEX_CIFRAS[i as usize], ..st.ia }),
            _ => Act::Nothing,
        },
        IaOpenCodeTokens if sub == 0 => Act::Ia(crate::asistentes::Opciones { opencode_tokens: !st.ia.opencode_tokens, ..st.ia }),
        IaAvisos if sub == 0 => Act::Ia(crate::asistentes::Opciones { avisos: !st.ia.avisos, ..st.ia }),
        PerDesk if sub == 0 && st.widgets => Act::PerDesk(!st.per_desk),
        Update if sub == 1 && st.upd_ok => match st.upd {
            crate::actualizar::Estado::Nueva(_) => Act::UpdGo,
            crate::actualizar::Estado::Comprobando | crate::actualizar::Estado::Descargando => Act::Nothing,
            _ => Act::UpdCheck,
        },
        UpdateAuto if sub == 0 && st.upd_ok => Act::UpdAuto(!st.upd_auto),
        Glass(i) if i < crate::cristal::CLAVES.len() => match pick(crate::cristal::CLAVES[i].1 as u32) { Some(v) if v as usize != st.cristal.v[i] => Act::Glass(i, v as usize), _ => Act::Nothing },
        GlassReset if sub == 1 && !st.cristal.es_de_serie() => Act::GlassReset,
        UpdateBeta if sub == 0 && st.upd_ok => Act::UpdBeta(!crate::actualizar::beta()),
        _ => Act::Nothing,
    }
}

// ---------------------------------------------------------------- aspecto de cada fila
enum Ctl {
    Switch(bool),
    /// Selector segmentado: opciones y la elegida.
    Seg(Vec<String>, Option<usize>),
    /// Muestras de color de acento.
    Swatch(Option<usize>),
    /// Botones (glifo, texto).
    Buttons(Vec<(&'static str, String)>),
    /// Campo de texto de la ciudad con su botón de guardar.
    Field,
    /// Perfil de widgets: miniatura (rectángulos en 0..1 y proporción), «Aplicar» y, si es del usuario,
    /// renombrar y borrar.
    Thumb(Vec<[f32; 4]>, f32, bool),
    /// Nombre de un perfil de widgets (campo de texto, «Guardar» y «Cancelar»).
    Name,
    Value(String),
    /// Elemento de la barra: subir, bajar, pasar al otro lado (hacia la izquierda si `true`) y su interruptor.
    Order { on: bool, up: bool, down: bool, to_left: bool },
}

/// (etiqueta, descripción, control, activa)
fn spec(row: Row, st: &State) -> (String, String, Ctl, bool) {
    use Row::*;
    let t = |s: &'static str| i18n::t(s).to_string();
    let seg = |v: &[&'static str], sel: Option<usize>| Ctl::Seg(v.iter().map(|s| i18n::t(s).to_string()).collect(), sel);
    match row {
        Autostart => (t("Iniciar con Windows"), t("Abre Glassbar al iniciar sesión"), Ctl::Switch(st.autostart), true),
        Simple => (t("Modo simple"), t("Solo la barra y la isla: apaga los widgets y el Dock (al quitarlo vuelven como estaban)"), Ctl::Switch(crate::modo_simple()), true),
        Lang => (t("Idioma"), String::new(), seg(&["Automático", "Español", "English"], (st.lang <= 2).then(|| st.lang.max(0) as usize)), true),
        LangMore => {
            let desc = match st.lang { l if l >= 3 => i18n::tf("{} % traducido · lo que falta sale en inglés", &[&i18n::cobertura(l as usize - 3)]), _ => t("Traducidos por la comunidad (carpeta idiomas del repositorio)").into() };
            (t("Más idiomas"), desc, Ctl::Seg(i18n::OTROS.iter().map(|x| x.1.to_string()).collect(), (st.lang >= 3).then(|| st.lang as usize - 3)), true)
        }
        ScreenAll => {
            let one = st.screens.0.len() < 2;
            (t("Barra en todas las pantallas"), t(if one { "Solo hay una pantalla conectada" } else { "La de donde trabajas, encendida; las demás, atenuadas" }), Ctl::Switch(st.screens_all), !one)
        }
        ScreenDim => (t("Atenuar las otras barras"), t("Donde no estás trabajando"), seg(&["Mucho", "Poco", "Nada"], Some(st.screens_dim)), st.screens_all && st.screens.0.len() > 1),
        ScreenBar => {
            let one = st.screens.0.len() < 2;
            (t(if st.screens_all { "Barra principal en" } else { "Barra en" }), t(if one { "Solo hay una pantalla conectada" } else { "Si se desconecta, pasa a la principal" }), Ctl::Seg(st.screens.0.clone(), Some(st.screens.1)), !one)
        }
        AltDrag => (t("Mover con Alt+arrastre"), t("Alt y el botón izquierdo mueven la ventana desde cualquier punto; con el derecho, cambia el tamaño"), Ctl::Switch(crate::altarrastre::on()), true),
        Redondear => (t("Esquinas redondeadas en todas las apps"), t("También en las viejas que salen con esquinas en pico (al activarlas)"), Ctl::Switch(crate::altarrastre::redondear_on()), true),
        Esquina(e) => {
            let now = crate::esquinas::conf()[e as usize];
            let opts: Vec<&str> = crate::esquinas::ACCIONES[..crate::esquinas::EN_AJUSTES].iter().map(|a| a.1).collect();
            let sub = if now as usize >= crate::esquinas::EN_AJUSTES { i18n::tf("Ahora: {}", &[&t(crate::esquinas::ACCIONES[now as usize].1)]) } else if e == 0 { t("Deja el ratón un momento en la esquina").into() } else { String::new() };
            (t(crate::esquinas::NOMBRES[e as usize]), sub, seg(&opts, ((now as usize) < crate::esquinas::EN_AJUSTES).then_some(now as usize)), true)
        }
        ScreenFollow => {
            let one = st.screens.0.len() < 2;
            (t("El Dock sigue al ratón"), t("Pasa a la pantalla en cuyo borde empujas el ratón, como en macOS"), Ctl::Switch(crate::pantallas::sigue() && st.dock.on), !one && st.dock.on)
        }
        ScreenDock => {
            let one = st.screens.0.len() < 2;
            (t("Dock en"), t(if !st.dock.on { "Con el Dock encendido" } else if one { "Solo hay una pantalla conectada" } else { "Por defecto, con la barra" }), Ctl::Seg(st.screens.0.clone(), Some(st.screens.2)), !one && st.dock.on)
        }
        Position => (t("Posición de la barra"), t("Glassbar se reinicia para colocarla"), seg(&["Arriba", "Abajo"], Some(st.bottom as usize)), true),
        BarHide => (t("Ocultar automáticamente"), t("Sale al dejar el ratón en su borde; las ventanas usan toda la pantalla"), Ctl::Switch(crate::ocultar::activo()), true),
        Solid => (t("Barra sólida con ventanas maximizadas"), t("Fondo opaco cuando una ventana ocupa la pantalla"), Ctl::Switch(st.solid), true),
        Accent => {
            let name = match st.accent { Some(i) => t(profiles::ACCENTS[i].0), None => t("Personalizado (config.ini)") };
            (t("Color de acento"), name, Ctl::Swatch(st.accent), true)
        }
        BtBar => (t("Mostrar Bluetooth en la barra"), t("A la derecha del Wi-Fi, con su panel de dispositivos"), Ctl::Switch(st.bt_bar), true),
        WinNotif => (t("Notificaciones de Windows"), if crate::avisos_win::windows_los_tiene() { t("Las de tus apps, también en la isla (respetan «No molestar»)").into() } else { t("Windows las tiene apagadas (Sistema → Notificaciones)").into() }, Ctl::Switch(st.win_notif), true),
        BtHud => (t("Avisos de Bluetooth"), t("Al conectar o desconectar un dispositivo emparejado"), Ctl::Switch(st.bt_hud), true),
        AutoBright => {
            let desc = if st.bright_ok { t("Sigue al sol y aprende de tus ajustes, como en Android") } else { t("Esta pantalla no deja cambiar el brillo desde Windows") };
            (t("Brillo automático"), desc, Ctl::Switch(st.auto_bright && st.bright_ok), st.bright_ok)
        }
        AutoBrightReset => (t("Restablecer aprendizaje"), t("Olvida los ajustes a mano y vuelve a la curva del sol"), Ctl::Buttons(vec![("\u{E777}", t("Restablecer"))]), st.bright_ok),
        Present => (t("Modo presentación"), t("Sin avisos en la isla ni widgets"), Ctl::Switch(st.present), true),
        NoAnim => (t("Sin animaciones"), t("Paneles, isla y widgets sin movimiento, aunque Windows tenga las animaciones puestas"), Ctl::Switch(card::sin_animaciones()), true),
        AnimSpeed => (t("Velocidad de las animaciones"), t("Más lentas o más rápidas en paneles, isla, Dock y widgets"), seg(&["Lenta", "Normal", "Rápida"], Some(card::velocidad_idx())), !card::sin_animaciones()),
        Fuente | GlassFont => (t("Tipografía"), t("Letra de la barra, la isla y los paneles. Glassbar se reinicia al cambiarla"), seg(&crate::TIPOGRAFIAS.map(|t| t.0), crate::tipografia_idx()), true),
        CardClick => (t("Abrir con un clic en la isla"), t("Si no, el clic pausa o reanuda la música"), Ctl::Switch(st.card[0]), true),
        CardHover => (t("Abrir al dejar el ratón encima"), t("La tarjeta sale sola tras un momento"), Ctl::Switch(st.card[1]), true),
        CardGlance => (t("Vistazo con la isla vacía"), t("La tarjeta enseña un resumen aunque no suene nada"), Ctl::Switch(st.card[2]), true),
        Cpu => (t("Aviso de procesador alto"), t("Si pasa del umbral 2 minutos seguidos"), seg(&["80 %", "90 %", "95 %", "Apagado"], Some(st.cpu)), true),
        Widgets => (t("Widgets del escritorio"), t("Calendario, tiempo, música, sistema y más"), Ctl::Switch(st.widgets), true),
        Widget(i) => {
            let (label, on) = st.each.get(i).copied().unwrap_or(("", false));
            (label.to_string(), String::new(), Ctl::Switch(on && st.widgets), st.widgets)
        }
        Design(i) => {
            let (names, cur) = st.designs.get(i).map(|d| (&d.0[..], d.1)).unwrap_or((&["Clásico"][..], 0));
            let on = st.widgets && st.each.get(i).is_some_and(|e| e.1);
            (format!("      {}", t("Diseño")), String::new(), seg(names, Some(cur)), on)
        }
        // (tamaños de los widgets, F0): celdas de la rejilla en el selector y el nombre del elegido debajo
        Size(i) => {
            let (names, cur, name) = st.sizes.get(i).map(|z| (&z.0[..], z.1, z.2)).unwrap_or((&["2×2"][..], 0, "Grande"));
            let on = st.widgets && st.each.get(i).is_some_and(|e| e.1);
            (format!("      {}", t("Tamaño")), t(name).to_string(), seg(names, Some(cur)), on)
        }
        Arrange => {
            let mut b = vec![("\u{F0E2}", t("Ordenar ahora"))];
            if st.arr_undo { b.push(("\u{E7A7}", t("Deshacer"))); }
            (t("Ordenar widgets"), t("Antes de mover nada, una vista previa con otras opciones"), Ctl::Buttons(b), st.widgets)
        }
        ArrangeAnchor => {
            let a = desk::arrange::Anchor::ALL[st.arr_anchor.min(desk::arrange::Anchor::ALL.len() - 1)];
            (t("Dónde"), t(a.name()).to_string(), Ctl::Seg(desk::arrange::Anchor::ALL.iter().map(|a| a.glyph().to_string()).collect(), Some(st.arr_anchor)), true)
        }
        ArrangeZone => {
            let z = desk::arrange::Zone::ALL[st.arr_zone.min(desk::arrange::Zone::ALL.len() - 1)];
            (t("Ocupar"), t(z.name()).to_string(), Ctl::Seg(desk::arrange::Zone::ALL.iter().map(|z| t(z.short()).to_string()).collect(), Some(st.arr_zone)), true)
        }
        ArrangeAuto => (t("Ordenar solos"), t("Al poner, quitar o cambiar de tamaño un widget, y al cambiar de pantalla"), Ctl::Switch(st.arr_auto), true),
        ArrangeSnap => (t("Ajustar a la rejilla al mover"), t("Al soltar un widget cerca de su sitio en la rejilla"), Ctl::Switch(st.arr_snap), true),
        StackRotate => (t("Rotación inteligente"), t("Cada pila enseña sola lo más útil según la hora, y la música si suena algo"), Ctl::Switch(st.stack_rot), true),
        WpSave => (t("Guardar disposición actual como perfil…"), t("Qué widgets, su tamaño, diseño y sitio"), Ctl::Buttons(vec![("\u{E74E}", t("Guardar actual…"))]), st.widgets),
        WpName => (t("Nombre del perfil"), String::new(), Ctl::Name, true),
        WpItem(i) => {
            let (name, user, n, rects, asp) = st.wps.get(i).cloned().unwrap_or_default();
            let desc = if user { i18n::tf("{} widgets · tuyo", &[&n]) } else { i18n::tf("{} widgets", &[&n]) };
            (name, desc, Ctl::Thumb(rects, asp, user), true)
        }
        Style => (t("Estilo"), t("Flotantes sin fondo o tarjetas de cristal"), seg(&["Flotante", "Tarjeta"], Some(!st.floating as usize)), true),
        Ink => {
            let sel = INK_ORDER.iter().position(|m| *m as i8 == st.ink);
            (t("Color del texto"), t("Automático: según el fondo de cada widget"), seg(&["Auto", "Claro", "Oscuro"], sel), true)
        }
        NewsSrc => (t("Noticias"), t("Temas, fuentes propias y filtros"), Ctl::Buttons(vec![("\u{E713}", t("Configurar…"))]), true),
        StockSyms => (t("Bolsa"), t("Valores, gráfica y refresco"), Ctl::Buttons(vec![("\u{E713}", t("Configurar…"))]), true),
        FaceDbl => (t("Doble clic en el escritorio"), t("Cambia entre los widgets y los iconos"), Ctl::Switch(st.face_dbl), true),
        Profile => {
            let sel = st.profile;
            (t("Perfil"), t("Cambiar reinicia Glassbar"), seg(&profiles::NAMES, sel), true)
        }
        ProfileSave => {
            let desc = match st.profile { Some(i) => i18n::tf("Guarda los ajustes de ahora en «{}»", &[&i18n::t(profiles::NAMES[i])]), None => t("Elige antes un perfil") };
            (t("Guardar el perfil actual"), desc, Ctl::Buttons(vec![("\u{E74E}", t("Guardar"))]), st.profile.is_some())
        }
        ProfileDir => (t("Carpeta de perfiles"), t("Una copia de config.ini y widgets.ini por perfil"), Ctl::Buttons(vec![("\u{E8B7}", t("Abrir"))]), true),
        Theme => (t("Tema"), t("Guarda acento, estilo, cristal y tipografía"), Ctl::Buttons(vec![("\u{E898}", t("Exportar…")), ("\u{E896}", t("Importar…"))]), true),
        ConfigTodo => (t("Toda la configuración"), t("Ajustes, widgets, Dock y tus listas en un archivo, para otro equipo o una carpeta en la nube"), Ctl::Buttons(vec![("\u{E898}", t("Exportar…")), ("\u{E896}", t("Importar…"))]), true),
        City => {
            let desc = if st.latlon { t("lat y lon de config.ini tienen prioridad") } else { t("Para la barra, el panel y el widget del tiempo") };
            (t("Ciudad"), desc, Ctl::Field, true)
        }
        Refresh => (t("Actualizar el tiempo"), t("Vuelve a pedirlo ahora"), Ctl::Buttons(vec![("\u{E72C}", t("Actualizar"))]), true),
        Version => (t("Versión"), String::new(), Ctl::Value(env!("CARGO_PKG_VERSION").to_string()), true),
        Install => (t("Instalar Glassbar"), t("Con acceso en Inicio y desinstalador"), Ctl::Buttons(vec![("\u{E896}", t("Instalar"))]), true),
        WhatsNew => (t("Novedades de esta versión"), String::new(), Ctl::Buttons(vec![("\u{E8A7}", t("Ver"))]), true),
        Privacy => (t("Privacidad"), t("Sin cuentas ni telemetría: qué conexiones hace Glassbar y para qué"), Ctl::Buttons(vec![("\u{E72E}", t("Ver"))]), true),
        Diag => (t("Diagnóstico"), t("Versión, Windows, pantallas y opciones para pegar en una incidencia; nada personal"), Ctl::Buttons(vec![("\u{E8C8}", t("Copiar"))]), true),
        Repo => (t("Código fuente"), "github.com/PelayoNaredo/glassbar".to_string(), Ctl::Buttons(vec![("\u{E8A7}", t("Abrir"))]), true),
        Face => (t("Ahora se ve"), t("Win+Alt+W o doble clic en un hueco del escritorio"), seg(&["Widgets", "Iconos"], Some(st.away as usize)), true),
        Caffeine => (t("Cafeína"), t("No deja que el equipo se duerma"), Ctl::Switch(st.caffeine), true),
        AltTab => (t("Usar el Alt+Tab de Glassbar"), t("Sustituye al de Windows, con miniaturas en vivo"), Ctl::Switch(st.alt_tab.0), true),
        AltTabVista => (t("Ventanas"), String::new(), seg(&["Miniaturas", "Iconos"], Some(st.alt_tab.1 as usize)), st.alt_tab.0),
        AltTabMisma => (t("Ventanas de la misma app"), t("Alt y la tecla de encima de Tab"), Ctl::Switch(st.alt_tab.2 && st.alt_tab.0), st.alt_tab.0),
        Pomodoro => (t("Pomodoro"), t("25 min de concentración y descansos de 5"), Ctl::Switch(st.pomo), true),
        Picker => (t("Cuentagotas de color"), t("Copia el color de cualquier punto de la pantalla"), Ctl::Buttons(vec![("\u{E790}", t("Elegir color"))]), true),
        Annotate => (t("Captura anotada"), t("Elige una zona, márcala y cópiala, guárdala o fíjala en pantalla"), Ctl::Buttons(vec![("\u{E722}", t("Anotar"))]), true),
        Hotkey(i) => {
            let combo = crate::atajos::de(i);
            let grabando = crate::atajos::grabando() == Some(i);
            let desc = if grabando { t("Pulsa la combinación · Esc cancela · Retroceso lo quita") }
                else if crate::atajos::estado(i) == Some(false) { t("En uso por otra app") } else { String::new() };
            let ctl = if grabando { Ctl::Buttons(vec![("\u{E765}", "…".to_string())]) }
                else if combo.is_empty() { Ctl::Buttons(vec![("\u{E710}", t("Asignar"))]) }
                else { Ctl::Buttons(vec![("\u{E765}", crate::atajos::bonito(&combo)), ("\u{E711}", t("Quitar"))]) };
            (t(crate::atajos::TODOS[i].1), desc, ctl, true)
        }
        Note => (t("Nota rápida"), t("No sale en capturas ni al compartir pantalla"), Ctl::Switch(st.note), true),
        Quit => (t("Salir de Glassbar"), t("Cierra la barra, la isla y los widgets"), Ctl::Buttons(vec![("\u{E7E8}", t("Salir"))]), true),
        Folder => (t("Carpeta de configuración"), "%APPDATA%\\glassbar".to_string(), Ctl::Buttons(vec![("\u{E8B7}", t("Abrir")), ("\u{E70F}", t("Editar config.ini"))]), true),
        DockOn => (t("Dock"), t("Apps ancladas y ventanas abiertas, como en macOS"), Ctl::Switch(st.dock.on), true),
        DockTaskbar => (t("Ocultar la barra de tareas de Windows"), t("Vuelve sola al salir de Glassbar o al apagar esta opción"), Ctl::Switch(st.dock.hide_taskbar && st.dock.on), st.dock.on),
        DockSize => (t("Tamaño de los iconos"), if st.dock.px > 0 { crate::i18n::tf("A mano: {} (arrastrando un separador del Dock)", &[&st.dock.px]) } else { t("También se cambia arrastrando un separador del Dock") }, seg(&["Pequeño", "Mediano", "Grande"], (st.dock.px == 0).then_some(st.dock.size as usize)), st.dock.on),
        DockStyle => (t("Estilo"), String::new(), seg(&["Cristal", "Transparente"], Some(st.dock.clear as usize)), st.dock.on),
        DockMagnify => (t("Ampliación al pasar el ratón"), t("Nunca con «Reducir movimiento» de Windows"), Ctl::Switch(st.dock.magnify && st.dock.on), st.dock.on),
        DockEdge => (t("Posición en la pantalla"), String::new(), seg(&["Izquierda", "Abajo", "Derecha"], crate::dock::model::Edge::ALL.iter().position(|e| *e == st.dock.edge)), st.dock.on),
        DockMagSize => (t("Tamaño de la ampliación"), String::new(), seg(&["Poca", "Media", "Mucha"], Some(st.dock.mag_size as usize)), st.dock.on && st.dock.magnify),
        DockDots => (t("Puntos de las apps abiertas"), t("Bajo cada app que tiene ventanas"), Ctl::Switch(st.dock.dots && st.dock.on), st.dock.on),
        DockBounce => (t("Saltar al abrir apps"), t("Mientras arrancan; los avisos de atención saltan siempre"), Ctl::Switch(st.dock.bounce && st.dock.on), st.dock.on),
        DockAuto => (t("Ocultar automáticamente"), t("Sale al llevar el ratón a su borde"), Ctl::Switch(st.dock.autohide && st.dock.on), st.dock.on),
        DockAlign => (t("Alineación"), t("A lo largo del borde"), seg(&["Centro", "Inicio", "Fin"], Some(st.dock.align as usize)), st.dock.on),
        DockMinFx => (t("Efecto al minimizar"), t("Hacia su icono; mejor sin la animación de minimizar de Windows"), seg(&["Ninguno", "Escala", "Genio"], crate::dock::model::MinFx::ALL.iter().position(|f| *f == st.dock.minfx)), st.dock.on),
        DockSmart => (t("Apartarse de las ventanas"), t("Se esconde solo cuando una ventana lo toca"), Ctl::Switch(st.dock.smart && st.dock.on), st.dock.on && !st.dock.autohide),
        DockGroup => (t("Agrupar las ventanas"), t("Apagado: un icono por ventana en las apps abiertas sin anclar"), Ctl::Switch(st.dock.group && st.dock.on), st.dock.on),
        DockRecent => (t("Apps recientes"), t("Las tres últimas que se cerraron, tras las abiertas"), Ctl::Switch(st.dock.recent && st.dock.on), st.dock.on),
        DockWinKeys => (t("Atajos Win+Alt+número"), t("Abren o traen la app de ese sitio del Dock"), Ctl::Switch(st.dock.winkeys && st.dock.on), st.dock.on),
        DockRunning => (t("Mostrar las apps abiertas"), t("Las que no están ancladas, tras un separador"), Ctl::Switch(st.dock.running && st.dock.on), st.dock.on),
        CustomDir => (t("Manifiestos"), t("Un .json por widget: de dónde salen sus datos (script o dirección) y cada cuánto").into(), Ctl::Buttons(vec![("\u{E8B7}", t("Abrir carpeta"))]), true),
        SearchExtDir => (t("Extensiones del buscador"), t("gh.ps1 responde a «gh …» con resultados en JSON (como Alfred)").into(), Ctl::Buttons(vec![("\u{E8B7}", t("Abrir carpeta"))]), true),
        AutoFile => {
            let (n, malas) = crate::automatizar::resumen();
            let d = if !malas.is_empty() { i18n::tf("{} reglas · no se entiende la línea {}", &[&n as &dyn std::fmt::Display, &malas.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ")]) }
                else if n == 0 { t("«hora 09:00 => perfil Trabajo», «abrir code.exe => cafeína sí»…").into() } else { i18n::tf("{} reglas activas", &[&n]) };
            (t("Cuando pase algo, haz algo"), d, Ctl::Buttons(vec![("\u{E70F}", t("Editar"))]), true)
        }
        ScriptsDir => (t("Scripts en la barra"), t("Lo que escribe nombre.5m.ps1 sale en la barra; tras «---», su menú").into(), Ctl::Buttons(vec![("\u{E8B7}", t("Abrir carpeta"))]), true),
        IslaSitio => (t("Sitio de la isla"), t("A los lados, junto a lo último de ese lado"), seg(&["Centro", "Izquierda", "Derecha"], Some(baritems::isla_sitio())), true),
        IslaForma => (t("Forma"), String::new(), seg(&["Píldora", "Redondeada"], Some(baritems::isla_forma())), true),
        AvisoSonido => (t("Sonido"), t("El de notificación de Windows, con los avisos que se apuntan en el historial"), Ctl::Switch(crate::live::sonido_on()), true),
        AvisoCat(i) => (t(crate::live::CATEGORIAS[i].1), String::new(), Ctl::Switch(crate::live::categoria_on(i)), true),
        CcMod(i) => (t(crate::ccenter::MODULOS[i].1), String::new(), Ctl::Switch(crate::ccenter::modulo_on(i)), true),
        IslaLetra => (t("Letra sincronizada"), t("La línea que suena, en lugar del artista (de lrclib.net: se envían título y artista)"), Ctl::Switch(crate::letras::on()), true),
        IslaBorde => (t("Borde y brillo"), t("El filo de luz y el color de la carátula al sonar"), Ctl::Switch(baritems::isla_borde()), true),
        BarVeil => (t("Sombra bajo la barra"), t("Para leerla sobre fondos claros"), seg(&["Nada", "Suave", "Normal", "Fuerte"], Some(baritems::velo())), true),
        BarVeilColor => (t("Color de la sombra"), t("Neutro o teñido del color de acento"), seg(&["Neutro", "Del acento"], Some(baritems::velo_color())), baritems::velo() != 0),
        BarTitle => (t("Título de la ventana"), t("En gris, junto al nombre de la app"), Ctl::Switch(baritems::titulo()), true),
        BarWheel => (t("Rueda sobre la barra"), t("Sobre la isla siempre cambia el volumen"), seg(&["Nada", "Volumen", "Brillo", "Escritorios"], baritems::Rueda::ALL.iter().position(|x| *x == baritems::rueda())), true),
        BarDouble => (t("Doble clic en un hueco"), t("Maximizar: como en la barra de título de la ventana"), seg(&["Nada", "Maximizar", "Escritorio", "Mission Control"], baritems::Gesto::ALL.iter().position(|x| *x == baritems::doble())), true),
        BarMiddle => (t("Clic central en un hueco"), String::new(), seg(&["Nada", "Maximizar", "Escritorio", "Mission Control"], baritems::Gesto::ALL.iter().position(|x| *x == baritems::central())), true),
        ClockSecs => (t("Segundos"), t("El reloj de la barra los enseña"), Ctl::Switch(baritems::segundos()), true),
        ClockZone2 => {
            let z = baritems::zona2().and_then(|c| crate::husos::hora_de(&c));
            let desc = z.map(|(n, h, m)| format!("{} · {h}:{m:02}", t(n))).unwrap_or_else(|| t("La hora de otra ciudad junto a la tuya").into());
            (t("Segundo reloj"), desc, Ctl::Buttons(if z.is_some() { vec![("\u{E711}", t("Quitar"))] } else { vec![("\u{E909}", t("Elegir ciudad"))] }), true)
        }
        ClockPattern => {
            let p = baritems::patron();
            let desc = p.clone().unwrap_or_else(|| t("Como «ddd d MMM HH:mm:ss», a tu gusto").into());
            (t("Formato propio"), desc, Ctl::Buttons(if p.is_some() { vec![("\u{E70F}", t("Cambiar")), ("\u{E711}", t("Quitar"))] } else { vec![("\u{E70F}", t("Escribir"))] }), true)
        }
        CalIcs => (t("Calendario"), crate::eventos::estado(), Ctl::Buttons(if crate::eventos::enlace().is_some() { vec![("\u{E711}", t("Quitar"))] } else { vec![("\u{E77F}", t("Pegar enlace"))] }), true),
        DockFolder(i) => (t(if i == 0 { "Carpeta Descargas" } else { "Carpeta Documentos" }), t("Un clic enseña lo más reciente"), Ctl::Switch(st.dock.on && crate::dock::has_folder(i)), st.dock.on),
        DockTrash => (t("Papelera"), t("Al final del Dock"), Ctl::Switch(st.dock.trash && st.dock.on), st.dock.on),
        DockLaunchpad => (t("Launchpad"), t("Todas las apps en una rejilla, al principio del Dock"), Ctl::Switch(st.dock.launchpad && st.dock.on), st.dock.on),
        BarBat => (t("Batería"), t("El porcentaje a la vista, sin tener que pulsar"), seg(&["Icono", "Icono y %", "Solo %"], baritems::Bat::ALL.iter().position(|b| *b == st.bat)), true),
        BarItem(i) => {
            let it = baritems::Item::ALL[i.min(baritems::Item::ALL.len() - 1)];
            let (up, down) = bar_moves(&st.bar, it);
            let desc = match it {
                baritems::Item::Bluetooth => t("Si el equipo tiene Bluetooth"),
                baritems::Item::Weather => t("Cuando hay datos del tiempo"),
                baritems::Item::Battery => t("En equipos con batería"),
                baritems::Item::Net => t("Bajada y subida, cada 2 segundos"),
                baritems::Item::Sys => t("Uso del procesador y de la memoria"),
                baritems::Item::Teclado => t("Con más de un idioma de teclado; clic para cambiar"),
                baritems::Item::Escritorios => t("Con más de un escritorio; la rueda pasa de uno a otro"),
                baritems::Item::Energia => t("Eficiencia, equilibrado o rendimiento"),
                baritems::Item::Vpn => t("Si hay alguna VPN configurada en Windows"),
                baritems::Item::Suena => t("La canción en texto, por si quitas la isla"),
                baritems::Item::Sep1 | baritems::Item::Sep2 => t("Una raya fina para agrupar"),
                baritems::Item::Hueco => t("Un hueco del ancho de un icono"),
                baritems::Item::Ci => t("Última ejecución del repositorio (busca «ci dueño/nombre»)"),
                baritems::Item::Claude | baritems::Item::Codex | baritems::Item::Gemini | baritems::Item::OpenCode => t("Solo mientras está abierto"),
                _ => String::new(),
            };
            let to_left = st.bar.side_of(it) == baritems::Side::Right;
            (t(it.name()), desc, Ctl::Order { on: st.bar.shown(it), up, down, to_left }, true)
        }
        PerDesk => (t("Distintos en cada escritorio virtual"), t("Cada escritorio de Windows guarda sus propios widgets"), Ctl::Switch(st.per_desk && st.widgets), st.widgets),
        Update => {
            use crate::actualizar::Estado as E;
            if !st.upd_ok {
                (t("Buscar actualizaciones"), t("Solo en la copia instalada"), Ctl::Buttons(vec![("\u{E72C}", t("Buscar ahora"))]), false)
            } else {
                match &st.upd {
                    E::Nueva(v) => (i18n::tf("Glassbar {} disponible", &[v]), t("Se verifica antes de instalarse"), Ctl::Buttons(vec![("\u{E896}", t("Instalar actualización"))]), true),
                    E::Comprobando => (t("Buscar actualizaciones"), t("Comprobando…"), Ctl::Buttons(vec![("\u{E72C}", t("Buscar ahora"))]), false),
                    E::Descargando => (t("Actualizando"), t("Descargando…"), Ctl::Buttons(vec![("\u{E896}", t("Instalar actualización"))]), false),
                    E::AlDia => (t("Buscar actualizaciones"), t("Tienes la última versión"), Ctl::Buttons(vec![("\u{E72C}", t("Buscar ahora"))]), true),
                    E::Fallo(e) => (t("Buscar actualizaciones"), e.clone(), Ctl::Buttons(vec![("\u{E72C}", t("Reintentar"))]), true),
                    E::Nada => (t("Buscar actualizaciones"), t("Mira en GitHub si hay una versión nueva"), Ctl::Buttons(vec![("\u{E72C}", t("Buscar ahora"))]), true),
                }
            }
        }
        UpdateAuto => (t("Buscar actualizaciones a diario"), t("Nunca instala sin preguntar"), Ctl::Switch(st.upd_auto && st.upd_ok), st.upd_ok),
        UpdateBeta => (t("Versiones beta"), t("Ofrece también las versiones previas, para probar lo nuevo antes"), Ctl::Switch(crate::actualizar::beta() && st.upd_ok), st.upd_ok),
        IaClaudeUso => (t("Uso de Claude"), t("El % semanal junto a su icono"), Ctl::Switch(st.ia.claude_uso), true),
        ClockHour => (t("Formato de la hora"), t("24 h: 14:05 · 12 h: 2:05 p. m."), seg(&["24 h", "12 h"], baritems::Hora::ALL.iter().position(|h| *h == st.hora)), true),
        ClockDate => (t("Fecha junto a la hora"), t("Pulsa el reloj para ver el calendario"), seg(&["Día y fecha", "Solo el día", "Nada"], baritems::Fecha::ALL.iter().position(|f| *f == st.fecha)), true),
        IaCodexCifra => (t("Uso de Codex"), t("Leído de sus propias sesiones"), seg(&["Semana", "5 horas", "Nada"], CODEX_CIFRAS.iter().position(|c| *c == st.ia.codex)), true),
        IaOpenCodeTokens => (t("Tokens de OpenCode"), t("Los de hoy, cada 10 minutos"), Ctl::Switch(st.ia.opencode_tokens), true),
        IaAvisos => (t("Avisos de uso"), t("En la isla al pasar del 50, 75 y 90 %"), Ctl::Switch(st.ia.avisos), true),
        BarReset => (t("Barra de siempre"), t("Todo a la vista y en su sitio"), Ctl::Buttons(vec![("\u{E777}", t("Restablecer"))]), st.bar != baritems::Layout::default()),
        // Editor del cristal: cada cambio se ve al momento en la barra, la isla, el Dock y este panel
        Glass(i) => {
            use crate::cristal::*;
            let sel = Some(st.cristal.v[i.min(CLAVES.len() - 1)]);
            match i {
                0 => (t("Desenfoque"), t("Detrás de paneles y menús"), seg(&DESENFOQUE.map(|d| d.0), sel), true),
                1 => (t("Tinte"), t("Velo de paneles y Dock"), seg(&TINTE.map(|d| d.0), sel), true),
                2 => (t("Borde de luz"), t("Canto y refracción del Dock"), seg(&BORDE.map(|d| d.0), sel), true),
                3 => (t("Esquinas"), t("Dock, tarjeta y paneles"), seg(&RADIO.map(|d| d.0), sel), true),
                _ => (t("Sombra"), t("Bajo el Dock y la tarjeta"), seg(&SOMBRA.map(|d| d.0), sel), true),
            }
        }
        GlassReset => (t("Cristal de serie"), t("El aspecto de siempre"), Ctl::Buttons(vec![("\u{E777}", t("Restablecer"))]), !st.cristal.es_de_serie()),
    }
}

// ---------------------------------------------------------------- panel
pub struct Settings {
    sec: Sec,
    /// Sección que se va (fundido cruzado): cuál, cuándo empezó, hacia dónde y su desplazamiento.
    prev: Option<(Sec, Instant, f32, f32)>,
    st: State,
    /// Algo cambió: se vuelve a leer el estado en el próximo pintado (después de ejecutar la acción).
    stale: bool,
    /// Valores animados de interruptores y selectores (por id).
    anim: HashMap<u32, f32>,
    moving: bool,
    scroll: f32,
    scroll_to: f32,
    max_scroll: f32,
    side_y: f32,
    opened: Instant,
    last: Instant,
    /// Texto de la ciudad mientras se escribe.
    edit: Option<String>,
    /// Secciones de Bolsa y Noticias.
    feeds: feeds::Feeds,
    /// Nombre de un perfil de widgets mientras se escribe: para guardar lo de ahora (`None`) o para
    /// renombrar el perfil `Some(i)`.
    wp_edit: Option<Option<usize>>,
    wp_field: crate::textfield::TextField,
}

/// «Guardar disposición actual como perfil…» desde un menú: abre la Configuración con el nombre listo.
static WP_NAME: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Abre «Escritorio y widgets» con el campo del nombre de un perfil de widgets nuevo ya enfocado.
pub fn open_wprofile_save() {
    WP_NAME.store(true, std::sync::atomic::Ordering::Relaxed);
    open_at(Sec::Desk);
}

/// Sección que hay que enseñar al abrir (o, si ya está abierta, en el próximo tic). usize::MAX = ninguna.
static PENDING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

/// Abre la Configuración en la sección de las noticias (clic derecho en el widget).
pub fn open_at_news() { open_at(Sec::News); }
/// Abre la Configuración en la sección de la bolsa (clic derecho en el widget).
pub fn open_at_stocks() { open_at(Sec::Stocks); }
/// Abre la Configuración en la sección del Dock (clic derecho en el Dock).
pub fn open_at_dock() { open_at(Sec::Dock); }
/// Render fuera de pantalla: secciones que se pueden pedir por nombre y cómo pedir una (como `open_at`,
/// pero sin ventana: la recoge el próximo `tick`).
pub(crate) const SHOT_SECS: [(&str, Sec); 12] = [("atajos", Sec::Shortcuts), ("general", Sec::General), ("barra", Sec::Bar), ("isla", Sec::Island), ("escritorio", Sec::Desk), ("dock", Sec::Dock), ("noticias", Sec::News), ("bolsa", Sec::Stocks), ("herramientas", Sec::Tools), ("perfiles", Sec::Profiles), ("tiempo", Sec::Weather), ("acerca", Sec::About)];
pub(crate) fn shot_section(s: Sec) { PENDING.store(s.index(), std::sync::atomic::Ordering::Relaxed); }

/// Las filas de Configuración para el buscador: (título, sección, índice de la sección). Se rehace en el hilo
/// de la interfaz al abrir el buscador (lee estado de ventanas) como mucho cada minuto; el hilo del buscador
/// solo lee la copia.
pub static INDICE: std::sync::Mutex<(Option<std::time::Instant>, Vec<(String, String, usize)>)> = std::sync::Mutex::new((None, Vec::new()));

pub fn indexar() {
    if INDICE.lock().unwrap().0.is_some_and(|t| t.elapsed().as_secs() < 60) { return; }
    let st = read();
    let mut v = Vec::new();
    for sec in SECS {
        for (_, rows) in groups(sec, st.each.len(), (st.wps.len(), false)) {
            for r in rows {
                let (t, _, _, _) = spec(r, &st);
                if !t.is_empty() && !v.iter().any(|(x, _, s): &(String, String, usize)| *x == t && *s == sec.index()) { v.push((t, sec.label().to_string(), sec.index())); }
            }
        }
    }
    *INDICE.lock().unwrap() = (Some(std::time::Instant::now()), v);
}

pub fn open_at_index(i: usize) { if let Some(s) = SECS.get(i) { open_at(*s); } }

/// Abre «Acerca de» (clic en el aviso de una versión nueva).
pub fn open_at_about() { open_at(Sec::About); }

/// Algo que se enseña cambió en otro hilo (la búsqueda de actualizaciones): se relee en el próximo tic.
static REFRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn refresh() { REFRESH.store(true, std::sync::atomic::Ordering::Relaxed); }
fn open_at(s: Sec) {
    PENDING.store(s.index(), std::sync::atomic::Ordering::Relaxed);
    open();
    if let Some(h) = popup::hwnd_of(popup::Kind::Settings) { unsafe { let _ = PostMessageW(Some(h), WM_TIMER, WPARAM(popup::TIMER_TICK_P), LPARAM(0)); } }
}

/// Abre la ventana de Configuración centrada bajo la barra (si ya está abierta, se queda).
pub fn open() {
    if popup::hwnd_of(popup::Kind::Settings).is_some_and(popup::shown) { return; }
    let s = scale_of(bar_hwnd());
    let pm = crate::pantallas::barra();
    let wpx = (W * s) as i32;
    popup::toggle(popup::Kind::Settings, pm.rc.left + pm.ancho() / 2 + wpx / 2);
}

fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, k: f32) -> D2D1_COLOR_F {
    rgba(a.r + (b.r - a.r) * k, a.g + (b.g - a.g) * k, a.b + (b.b - a.b) * k, a.a + (b.a - a.a) * k)
}
fn hex(c: u32, a: f32) -> D2D1_COLOR_F { rgba(((c >> 16) & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, (c & 0xFF) as f32 / 255.0, a) }

/// Recorta el texto con «…» para que quepa en `maxw`.
fn fit(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String {
    if maxw <= 0.0 { return String::new(); }
    if ui.p.width(f, s) <= maxw { return s.to_string(); }
    let mut v: Vec<char> = s.chars().collect();
    while !v.is_empty() {
        v.pop();
        let t = v.iter().collect::<String>().trim_end().to_string() + "…";
        if ui.p.width(f, &t) <= maxw { return t; }
    }
    String::new()
}

/// Botón redondeado (como `Ui::button`, sin apuntar zona: la pone quien lo llama).
fn btn(ui: &Ui, r: D2D_RECT_F, glyph: &str, label: &str, k: f32) {
    unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 7.0), &ui.wa(0.085 + 0.075 * k)); }
    let lw = ui.p.width(&ui.f.lbl, label);
    let x0 = (r.left + r.right) / 2.0 - (lw + 20.0) / 2.0;
    ui.glyph(&ui.f.icon, glyph, x0, r.top, 16.0, r.bottom - r.top, &ui.white);
    ui.text(&ui.f.lbl, label, x0 + 20.0, r.top, r.bottom - r.top, &ui.white);
}
fn btn_w(ui: &Ui, label: &str) -> f32 { ui.p.width(&ui.f.lbl, label) + 20.0 + 26.0 }

/// Alto de la miniatura de un perfil de widgets y su ancho según la proporción del bloque.
const THUMB_H: f32 = 32.0;
const THUMB_MAX: f32 = 66.0;
/// Ancho de un botón de solo icono.
const ICON_BTN: f32 = 30.0;

impl Settings {
    pub fn new() -> Self {
        Settings {
            sec: Sec::General, prev: None, st: State::default(), stale: true, anim: HashMap::new(), moving: false,
            scroll: 0.0, scroll_to: 0.0, max_scroll: 0.0, side_y: -1.0, opened: Instant::now(), last: Instant::now(), edit: None,
            feeds: feeds::Feeds::new(),
            wp_edit: None, wp_field: crate::textfield::TextField::new("Nombre del perfil", 40),
        }
    }

    /// Cuántos perfiles de widgets hay y si se escribe el nombre de uno (para las filas).
    fn wp(&self) -> (usize, bool) { (self.st.wps.len(), self.wp_edit.is_some()) }

    /// Empieza a escribir el nombre de un perfil de widgets (nuevo o el del perfil `i`).
    fn wp_start(&mut self, of: Option<usize>) {
        let name = match of {
            Some(i) => self.st.wps.get(i).map(|w| w.0.clone()).unwrap_or_default(),
            // Uno nuevo: «Mi disposición», «Mi disposición 2»…
            None => {
                let base = i18n::t("Mi disposición");
                (1..100).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|c| !self.st.wps.iter().any(|w| w.0.eq_ignore_ascii_case(c))).unwrap_or_else(|| base.to_string())
            }
        };
        self.edit = None;
        self.feeds.blur();
        self.wp_edit = Some(of);
        self.wp_field.set_text(&name);
        self.wp_field.select_all();
        self.wp_field.focus();
    }

    /// Valor animado hacia `target` (la primera vez aparece ya en su sitio).
    fn ease(&mut self, id: u32, target: f32, dt: f32) -> f32 {
        let v = self.anim.entry(id).or_insert(target);
        if (target - *v).abs() < 0.002 { *v = target; } else { *v += (target - *v) * (1.0 - (-dt / 0.07).exp()); self.moving = true; }
        *v
    }

    fn go(&mut self, i: usize) {
        let i = i.min(SECS.len() - 1);
        if SECS[i] == self.sec { return; }
        let dir = if i > self.sec.index() { 1.0 } else { -1.0 };
        self.prev = Some((self.sec, Instant::now(), dir, self.scroll));
        self.sec = SECS[i];
        self.scroll = 0.0;
        self.scroll_to = 0.0;
        self.edit = None;
        self.feeds.blur();
    }

    /// Ejecuta la acción. Las que tocan Windows van en `Re::Run`: el marco las corre fuera del préstamo
    /// del panel (crear o cerrar ventanas manda mensajes al momento).
    fn perform(&mut self, a: Act) -> Re {
        let bar = |id: u32| move || crate::bar_action(bar_hwnd(), id);
        if !matches!(a, Act::Nothing | Act::EditCity | Act::Go(_)) { self.stale = true; }
        // Cualquier otra cosa deja de escribir el nombre del perfil (sin guardar)
        if !matches!(a, Act::Nothing | Act::WpCommit | Act::WpSaveStart | Act::WpRename(_)) { self.wp_edit = None; self.wp_field.blur(); }
        match a {
            Act::Nothing => Re::Stay,
            Act::WpApply(i) => Re::CloseRun(Box::new(move || desk::arrange::perfiles::preview(i))),
            Act::WpSaveStart => { self.wp_start(None); Re::Stay }
            Act::WpRename(i) => { self.wp_start(Some(i)); Re::Stay }
            Act::WpCancel => Re::Stay,
            Act::WpCommit => {
                let name = self.wp_field.text();
                let of = self.wp_edit.take().flatten();
                self.wp_field.blur();
                if name.trim().is_empty() { return Re::Stay; }
                Re::Run(Box::new(move || match of {
                    Some(i) => desk::arrange::perfiles::rename(i, &name),
                    None => { desk::arrange::perfiles::save_current(&name); }
                }))
            }
            Act::WpDelete(i) => {
                let name = self.st.wps.get(i).map(|w| w.0.clone()).unwrap_or_default();
                Re::Run(Box::new(move || {
                    if sys::ask(bar_hwnd(), &i18n::tf("¿Borrar el perfil de widgets «{}»?", &[&name])) { desk::arrange::perfiles::delete(i); }
                }))
            }
            Act::Go(s) => { self.go(s.index()); Re::Stay }
            Act::EditCity => { if self.edit.is_none() { self.edit = Some(self.st.city.clone()); } Re::Stay }
            Act::SaveCity => {
                let v = self.edit.take().unwrap_or_else(|| self.st.city.clone()).trim().to_string();
                Re::Run(Box::new(move || {
                    if v.is_empty() { sys::remove_config_value("ciudad"); } else { sys::set_config_value("ciudad", &v); }
                    crate::bar_action(bar_hwnd(), crate::BAR_WEATHER_NOW);
                }))
            }
            Act::Bar(id) => Re::Run(Box::new(bar(id))),
            Act::BarClose(id) => Re::CloseRun(Box::new(bar(id))),
            // Lo mismo que la opción del menú (menus::A::Autostart)
            Act::Autostart(on) => Re::Run(Box::new(move || sys::set_autostart(on))),
            Act::Style => Re::Run(Box::new(desk::toggle_style)),
            Act::Design(i, n) => Re::Run(Box::new(move || desk::set_variant_i(i, n))),
            // (tamaños de los widgets, F0)
            Act::Size(i, n) => Re::Run(Box::new(move || desk::set_size_i(i, n))),
            Act::Anchor(i) => Re::Run(Box::new(move || desk::arrange::set_anchor(desk::arrange::Anchor::ALL[i.min(desk::arrange::Anchor::ALL.len() - 1)]))),
            Act::Zone(i) => Re::Run(Box::new(move || desk::arrange::set_zone(desk::arrange::Zone::ALL[i.min(desk::arrange::Zone::ALL.len() - 1)]))),
            Act::ArrangeAuto => Re::Run(Box::new(desk::arrange::toggle_auto)),
            Act::ArrangeSnap => Re::Run(Box::new(desk::arrange::toggle_snap)),
            Act::StackRotate => Re::Run(Box::new(desk::pila::toggle_rotation)),
            Act::FaceDbl => Re::Run(Box::new(caras::toggle)),
            Act::Cpu(i) => Re::Run(Box::new(move || sys::set_config_value("alerta_cpu", &cpu_value(i).to_string()))),
            Act::BtBar(on) => Re::Run(Box::new(move || bluetooth::set_bar_opt(on))),
            Act::BtHud(on) => Re::Run(Box::new(move || bluetooth::set_hud_opt(on))),
            Act::WinNotif(on) => Re::Run(Box::new(move || crate::avisos_win::poner(on))),
            Act::AutoBright(on) => Re::Run(Box::new(move || crate::brillo::set_activo(on))),
            Act::AutoBrightReset => Re::Run(Box::new(crate::brillo::restablecer)),
            Act::SaveProfile => Re::Run(Box::new(profiles::save_active)),
            Act::Url => Re::CloseRun(Box::new(|| sys::open(REPO))),
            Act::WhatsNew => Re::CloseRun(Box::new(|| sys::open(&crate::diagnostico::url_novedades()))),
            Act::Diag => Re::Run(Box::new(crate::diagnostico::copiar)),
            Act::Privacy => Re::CloseRun(Box::new(|| sys::open("https://github.com/PelayoNaredo/glassbar/blob/main/docs/PRIVACY.md"))),
            Act::HotkeyRec(i) => Re::Run(Box::new(move || if crate::atajos::grabando() == Some(i) { crate::atajos::dejar() } else { crate::atajos::dejar(); crate::atajos::grabar(i) })),
            Act::IslaSitio(i) => Re::Run(Box::new(move || baritems::set_isla_sitio(i))),
            Act::IslaForma(i) => Re::Run(Box::new(move || baritems::set_isla_forma(i))),
            Act::AvisoSonido(on) => Re::Run(Box::new(move || crate::live::set_sonido(on))),
            Act::AvisoCat(i, on) => Re::Run(Box::new(move || crate::live::set_categoria(i, on))),
            Act::CcMod(i, on) => Re::Run(Box::new(move || crate::ccenter::set_modulo(i, on))),
            Act::IslaLetra(on) => Re::Run(Box::new(move || crate::letras::set_on(on))),
            Act::IslaBorde(on) => Re::Run(Box::new(move || baritems::set_isla_borde(on))),
            Act::BarVeil(i) => Re::Run(Box::new(move || baritems::set_velo(i))),
            Act::Glass(i, v) => Re::Run(Box::new(move || crate::cristal::poner(i, v))),
            Act::GlassReset => Re::Run(Box::new(crate::cristal::restablecer)),
            Act::BarVeilColor(i) => Re::Run(Box::new(move || baritems::set_velo_color(i))),
            Act::AnimSpeed(i) => Re::Run(Box::new(move || card::set_velocidad(i))),
            Act::Fuente(i) => Re::Run(Box::new(move || crate::set_tipografia(i))),
            Act::BarTitle(on) => Re::Run(Box::new(move || baritems::set_titulo(on))),
            Act::BarWheel(r) => Re::Run(Box::new(move || baritems::set_rueda(r))),
            Act::BarDouble(g) => Re::Run(Box::new(move || baritems::set_doble(g))),
            Act::BarMiddle(g) => Re::Run(Box::new(move || baritems::set_central(g))),
            Act::ClockSecs(on) => Re::Run(Box::new(move || baritems::set_segundos(on))),
            Act::Zone2Pick => Re::CloseRun(Box::new(|| crate::search::abrir_con("reloj "))),
            Act::Zone2Clear => Re::Run(Box::new(|| baritems::set_zona2(None))),
            Act::PatternEdit => Re::CloseRun(Box::new(|| crate::search::abrir_con(&format!("formato {}", baritems::patron().unwrap_or_else(|| "ddd d MMM  HH:mm".into()))))),
            Act::PatternClear => Re::Run(Box::new(|| baritems::set_patron(None))),
            Act::CalPaste => Re::Run(Box::new(crate::eventos::pegar)),
            Act::CalClear => Re::Run(Box::new(|| crate::eventos::set_enlace(None))),
            Act::DockFolder(i) => Re::Run(Box::new(move || crate::dock::toggle_folder(i))),
            Act::HotkeyClear(i) => Re::Run(Box::new(move || { crate::atajos::dejar(); crate::atajos::poner(i, "") })),
            Act::CustomDir => Re::CloseRun(Box::new(crate::widgets_propios::abrir_carpeta)),
            Act::SearchExtDir => Re::CloseRun(Box::new(|| { let c = crate::buscador_ext::carpeta(); let _ = std::fs::create_dir_all(&c); sys::open(&c); })),
            Act::ScriptsDir => Re::CloseRun(Box::new(crate::scripts::abrir_carpeta)),
            Act::AutoFile => Re::CloseRun(Box::new(crate::automatizar::abrir_archivo)),
            Act::Folder => Re::CloseRun(Box::new(|| { let _ = std::fs::create_dir_all(sys::config_dir()); sys::open(&sys::config_dir()); })),
            Act::EditConfig => Re::CloseRun(Box::new(sys::edit_config)),
            Act::Dock(v) => Re::Run(Box::new(move || crate::dock::set(v))),
            Act::Install => Re::CloseRun(Box::new(crate::instalar::abrir_instalador)),
            Act::BarBat(i) => Re::Run(Box::new(move || baritems::set_battery(baritems::Bat::ALL[i.min(2)]))),
            Act::BarShow(i, on) => Re::Run(Box::new(move || baritems::save(baritems::layout().with_shown(baritems::Item::ALL[i], on)))),
            Act::BarMove(i, d) => Re::Run(Box::new(move || baritems::save(baritems::layout().moved(baritems::Item::ALL[i], d)))),
            Act::BarSwap(i) => Re::Run(Box::new(move || baritems::save(baritems::layout().swapped(baritems::Item::ALL[i])))),
            Act::BarReset => Re::Run(Box::new(baritems::reset)),
            Act::ScreenDim(i) => Re::Run(Box::new(move || crate::pantallas::set_atenuar(i))),
            Act::ClockHour(h) => Re::Run(Box::new(move || baritems::set_hora(h))),
            Act::ClockDate(f) => Re::Run(Box::new(move || baritems::set_fecha(f))),
            Act::ScreenAll(on) => Re::Run(Box::new(move || crate::pantallas::set_en_todas(on))),
            Act::ScreenBar(i) => Re::Run(Box::new(move || crate::pantallas::set_barra(i))),
            Act::ScreenDock(i) => Re::Run(Box::new(move || crate::pantallas::set_dock(i))),
            Act::ScreenFollow(on) => Re::Run(Box::new(move || crate::pantallas::set_sigue(on))),
            Act::Redondear(on) => Re::Run(Box::new(move || crate::altarrastre::set_redondear(on))),
            Act::AltDrag(on) => Re::Run(Box::new(move || crate::altarrastre::set_on(on))),
            Act::Esquina(e, a) => Re::Run(Box::new(move || crate::esquinas::poner(e as usize, a))),
            Act::Ia(o) => Re::Run(Box::new(move || crate::asistentes::set_opciones(o))),
            Act::PerDesk(on) => Re::Run(Box::new(move || desk::set_per_desktop(on))),
            Act::AltTab(on) => Re::Run(Box::new(move || crate::dock::alttab::set_activo(on))),
            Act::AltTabIconos(on) => Re::Run(Box::new(move || crate::dock::alttab::set_vista(if on { crate::dock::alttab_model::Vista::Iconos } else { crate::dock::alttab_model::Vista::Miniaturas }))),
            Act::AltTabMisma(on) => Re::Run(Box::new(move || crate::dock::alttab::set_misma_app(on))),
            Act::UpdCheck => Re::Run(Box::new(|| crate::actualizar::comprobar(false))),
            Act::UpdGo => Re::Run(Box::new(crate::actualizar::actualizar)),
            Act::UpdAuto(on) => Re::Run(Box::new(move || crate::actualizar::set_activo(on))),
            Act::UpdBeta(on) => Re::Run(Box::new(move || crate::actualizar::set_beta(on))),
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// Pinta una sección: título fijo y filas que se desplazan. `live` = la que manda (apunta zonas).
    fn section(&mut self, ui: &mut Ui, sec: Sec, dy: f32, alpha: f32, scroll: f32, live: bool, dt: f32) {
        let rt = ui.rt;
        let mut base = Matrix3x2::default();
        unsafe { rt.GetTransform(&mut base); }
        // Recorte del contenido que se desplaza (con la transformación sin el desplazamiento del fundido)
        unsafe { rt.PushAxisAlignedClip(&rect(SIDE + 1.0, TOP - 6.0, W, H), D2D1_ANTIALIAS_MODE_ALIASED); }
        let mut m = base;
        m.M32 += dy * base.M22;
        unsafe { rt.SetTransform(&m); }
        popup::push_alpha(rt, alpha);

        let si = sec.index();
        let mut y = TOP - scroll;
        let px = 1.0 / ui.s;
        // Acerca de: cabecera con el nombre
        if sec == Sec::About {
            let cx = (X0 + X1) / 2.0;
            let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: y + 30.0 }, radiusX: 26.0, radiusY: 26.0 };
            unsafe { rt.FillEllipse(&e, &ui.on); }
            ui.glyph(&ui.f.icon_xl, "\u{E713}", cx - 26.0, y + 4.0, 52.0, 52.0, &ui.brush(rgba(1.0, 1.0, 1.0, 0.97)));
            ui.text_c(&ui.f.val, "Glassbar", cx, y + 64.0, 22.0, &ui.white);
            ui.text_c(&ui.f.sub, i18n::t("Barra de menús estilo macOS para Windows 11"), cx, y + 86.0, 16.0, &ui.dim);
            y += 116.0;
        }
        if let Some(page) = feeds::Page::of(sec) { y = self.feeds_page(ui, page, y, live, dt); }
        let mut ri = 0usize;
        for (cap, list) in groups(sec, self.st.each.len(), self.wp()) {
            if let Some(c) = cap {
                ui.text(&ui.f.small, i18n::t(c), X0 + 4.0, y, 20.0, &ui.faint);
                y += 22.0;
            }
            // Medidas de cada fila (las que no caben en una línea ponen el control debajo)
            let specs: Vec<_> = list.iter().map(|r| spec(*r, &self.st)).collect();
            let lay: Vec<(f32, bool, f32)> = specs.iter().map(|(label, desc, ctl, _)| {
                let cw = self.ctl_w(ui, ctl);
                let avail = X1 - X0 - 2.0 * IN;
                let lw = ui.p.width(&ui.f.lbl, label);
                let stacked = matches!(ctl, Ctl::Field | Ctl::Name) || lw + 16.0 + cw > avail || (!desc.is_empty() && cw + 16.0 + 150.0 > avail);
                let base_h = if desc.is_empty() { 40.0 } else { 52.0 };
                (if stacked { base_h + 34.0 } else { base_h }, stacked, cw)
            }).collect();
            let gh: f32 = lay.iter().map(|l| l.0).sum();
            unsafe { rt.FillRoundedRectangle(&rrect(rect(X0, y, X1, y + gh), 10.0), &ui.wa(0.05)); }
            let mut ry = y;
            for (j, ((label, desc, ctl, en), (rh, stacked, cw))) in specs.into_iter().zip(lay).enumerate() {
                let id0 = id_of(si, ri, 0);
                if j > 0 { unsafe { rt.FillRectangle(&rect(X0 + IN, ry, X1 - IN, ry + px), &ui.card_edge); } }
                // Resaltado suave de la fila bajo el ratón (cualquiera de sus partes)
                let heat = if live && en { (0..16).map(|s| ui.heat(id0 + s)).fold(0.0f32, f32::max) } else { 0.0 };
                if heat > 0.01 { unsafe { rt.FillRoundedRectangle(&rrect(rect(X0 + 4.0, ry + 3.0, X1 - 4.0, ry + rh - 3.0), 8.0), &ui.wa(0.045 * heat)); } }
                if !en { popup::push_alpha(rt, 0.4); }
                let base_h = if desc.is_empty() { 40.0 } else { 52.0 };
                let (l, r) = (X0 + IN, X1 - IN);
                let tw = if stacked { r - l } else { r - l - cw - 16.0 };
                if desc.is_empty() {
                    ui.text(&ui.f.lbl, &fit(ui, &ui.f.lbl, &label, tw), l, ry, base_h, &ui.white);
                } else {
                    ui.text(&ui.f.lbl, &fit(ui, &ui.f.lbl, &label, tw), l, ry + 8.0, 18.0, &ui.white);
                    ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &desc, tw), l, ry + 27.0, 15.0, &ui.dim);
                }
                let (cx, cy) = if stacked { (l, ry + base_h + 13.0) } else { (r - cw, ry + base_h / 2.0) };
                let visible = ry + rh > TOP - 6.0 && ry < H;
                let hits = live && en && visible;
                if hits { ui.hit(rect(X0, ry.max(TOP - 6.0), X1, ry + rh), id0); }
                self.ctl(ui, &ctl, cx, cy, cw, id0, hits, dt);
                if !en { unsafe { rt.PopLayer(); } }
                ry += rh;
                ri += 1;
            }
            y += gh + 16.0;
        }
        if live {
            let content = y + scroll - TOP;
            self.max_scroll = (content - (H - TOP)).max(0.0);
            self.scroll_to = self.scroll_to.clamp(0.0, self.max_scroll);
        }
        unsafe {
            rt.PopLayer();
            rt.SetTransform(&base);
        }
        // Barra de desplazamiento fina (solo si no cabe)
        if live && self.max_scroll > 0.5 {
            let vis = H - TOP;
            let bh = (vis * vis / (vis + self.max_scroll)).max(30.0);
            let by = TOP + (vis - bh) * (scroll / self.max_scroll).clamp(0.0, 1.0);
            unsafe { rt.FillRoundedRectangle(&rrect(rect(W - 7.0, by + 2.0, W - 4.0, by + bh - 4.0), 1.5), &ui.wa(0.22 * alpha)); }
        }
        unsafe { rt.PopAxisAlignedClip(); }
        // Título de la sección (fijo, fuera del recorte)
        unsafe { rt.SetTransform(&m); }
        popup::push_alpha(rt, alpha);
        ui.text(&ui.f.val, sec.label(), X0 + 2.0, 16.0, 26.0, &ui.white);
        unsafe { rt.PopLayer(); rt.SetTransform(&base); }
    }

    /// Ancho de un control.
    fn ctl_w(&self, ui: &Ui, c: &Ctl) -> f32 {
        match c {
            Ctl::Switch(_) => 38.0,
            // (con muchas opciones de un solo signo, como las flechas del anclaje, más estrechas para caber)
            Ctl::Seg(v, _) => v.iter().map(|s| ui.p.width(&ui.f.lbl, s)).fold(0.0f32, f32::max).max(if v.len() > 7 { 18.0 } else { 30.0 }) * v.len() as f32 + if v.len() > 7 { 22.0 } else { 24.0 } * v.len() as f32,
            Ctl::Swatch(_) => profiles::ACCENTS.len() as f32 * 26.0 - 8.0,
            Ctl::Buttons(b) => b.iter().map(|(_, l)| btn_w(ui, l)).sum::<f32>() + 8.0 * (b.len().max(1) - 1) as f32,
            Ctl::Field | Ctl::Name => X1 - X0 - 2.0 * IN,
            Ctl::Value(s) => ui.p.width(&ui.f.lbl, s),
            Ctl::Thumb(_, _, user) => THUMB_MAX + 10.0 + btn_w(ui, i18n::t("Aplicar")) + if *user { 2.0 * (ICON_BTN + 6.0) } else { 0.0 },
            Ctl::Order { .. } => 3.0 * (ICON_BTN + 4.0) + 8.0 + 38.0,
        }
    }

    /// Pinta un control con su borde izquierdo en `x` y centrado en `cy`.
    #[allow(clippy::too_many_arguments)]
    fn ctl(&mut self, ui: &mut Ui, c: &Ctl, x: f32, cy: f32, cw: f32, id0: u32, hits: bool, dt: f32) {
        let rt = ui.rt;
        match c {
            Ctl::Switch(on) => {
                // Interruptor tipo iOS: la bolita se desliza y el fondo pasa al color de acento
                let v = self.ease(id0 + SUB_ANIM, if *on { 1.0 } else { 0.0 }, dt);
                let r = rect(x, cy - 11.0, x + 38.0, cy + 11.0);
                let off = ui.ic(0.16 + 0.06 * ui.heat(id0));
                unsafe {
                    rt.FillRoundedRectangle(&rrect(r, 11.0), &ui.brush(mix(off, crate::profiles::accent(1.0), v)));
                    let kx = x + 11.0 + v * 16.0;
                    let sh = D2D1_ELLIPSE { point: Vector2 { X: kx, Y: cy + 0.8 }, radiusX: 9.2, radiusY: 9.2 };
                    rt.FillEllipse(&sh, &ui.brush(rgba(0.0, 0.0, 0.0, 0.16)));
                    let e = D2D1_ELLIPSE { point: Vector2 { X: kx, Y: cy }, radiusX: 9.0, radiusY: 9.0 };
                    rt.FillEllipse(&e, &ui.brush(rgba(1.0, 1.0, 1.0, 1.0)));
                }
            }
            Ctl::Seg(opts, sel) => {
                let n = opts.len().max(1) as f32;
                let sw = cw / n;
                let r = rect(x, cy - CTL_H / 2.0, x + cw, cy + CTL_H / 2.0);
                unsafe { rt.FillRoundedRectangle(&rrect(r, 7.0), &ui.wa(0.07)); }
                for i in 0..opts.len() {
                    let k = ui.heat(id0 + 1 + i as u32);
                    if k > 0.01 && Some(i) != *sel {
                        let sr = rect(x + i as f32 * sw + 2.0, r.top + 2.0, x + (i + 1) as f32 * sw - 2.0, r.bottom - 2.0);
                        unsafe { rt.FillRoundedRectangle(&rrect(sr, 6.0), &ui.wa(0.05 * k)); }
                    }
                }
                // Píldora que se desliza a la opción elegida
                if let Some(s) = sel {
                    let v = self.ease(id0 + SUB_ANIM, *s as f32, dt);
                    let pr = rect(x + v * sw + 2.0, r.top + 2.0, x + (v + 1.0) * sw - 2.0, r.bottom - 2.0);
                    let fill = if ui.ink > 0.5 { rgba(1.0, 1.0, 1.0, 1.0) } else { rgba(1.0, 1.0, 1.0, 0.17) };
                    unsafe {
                        if ui.ink > 0.5 { rt.FillRoundedRectangle(&rrect(rect(pr.left, pr.top + 0.6, pr.right, pr.bottom + 0.6), 6.0), &ui.brush(rgba(0.0, 0.0, 0.0, 0.10))); }
                        rt.FillRoundedRectangle(&rrect(pr, 6.0), &ui.brush(fill));
                    }
                }
                for (i, o) in opts.iter().enumerate() {
                    let b = if Some(i) == *sel { &ui.white } else { &ui.dim };
                    ui.text_c(&ui.f.lbl, o, x + (i as f32 + 0.5) * sw, r.top, CTL_H, b);
                    if hits { ui.hit(rect(x + i as f32 * sw, r.top, x + (i + 1) as f32 * sw, r.bottom), id0 + 1 + i as u32); }
                }
            }
            Ctl::Swatch(sel) => {
                // El aro de la elegida se desliza de una muestra a otra
                if let Some(s) = sel {
                    let v = self.ease(id0 + SUB_ANIM, *s as f32, dt);
                    let e = D2D1_ELLIPSE { point: Vector2 { X: x + 9.0 + v * 26.0, Y: cy }, radiusX: 12.5, radiusY: 12.5 };
                    unsafe { rt.DrawEllipse(&e, &ui.on, 1.8, None); }
                }
                for (i, (_, col)) in profiles::ACCENTS.iter().enumerate() {
                    let k = ui.heat(id0 + 1 + i as u32);
                    let (ex, rad) = (x + 9.0 + i as f32 * 26.0, 8.5 + 1.0 * k);
                    let e = D2D1_ELLIPSE { point: Vector2 { X: ex, Y: cy }, radiusX: rad, radiusY: rad };
                    // «Color de Windows»: un degradado (el color real depende del sistema)
                    // «Del fondo de pantalla»: el color que sale de él ahora
                    let b = if *col == 0 { ui.p.dgrad(ex - rad, cy - rad, ex + rad, cy + rad, hex(0x3B82F5, 1.0), hex(0xEC4899, 1.0)) }
                        else if *col == 1 { ui.brush(hex(crate::fondo::acento_del_fondo().unwrap_or(0x9CA3AF), 1.0)) } else { ui.brush(hex(*col, 1.0)) };
                    unsafe { rt.FillEllipse(&e, &b); }
                    if hits { ui.hit(rect(ex - 13.0, cy - 13.0, ex + 13.0, cy + 13.0), id0 + 1 + i as u32); }
                }
            }
            Ctl::Buttons(list) => {
                let mut bx = x;
                for (i, (g, l)) in list.iter().enumerate() {
                    let w = btn_w(ui, l);
                    let r = rect(bx, cy - CTL_H / 2.0, bx + w, cy + CTL_H / 2.0);
                    btn(ui, r, g, l, ui.heat(id0 + 1 + i as u32));
                    if hits { ui.hit(r, id0 + 1 + i as u32); }
                    bx += w + 8.0;
                }
            }
            Ctl::Field => {
                let save = i18n::t("Guardar");
                let bw = btn_w(ui, save);
                let fr = rect(x, cy - 14.0, x + cw - bw - 8.0, cy + 14.0);
                let editing = self.edit.is_some();
                unsafe {
                    rt.FillRoundedRectangle(&rrect(fr, 7.0), &ui.wa(0.075 + 0.04 * ui.heat(id0 + 1)));
                    if editing { rt.DrawRoundedRectangle(&rrect(fr, 7.0), &ui.on, 1.5, None); }
                }
                let txt = self.edit.clone().unwrap_or_else(|| self.st.city.clone());
                let tx = fr.left + 10.0;
                let room = fr.right - tx - 10.0;
                if txt.is_empty() {
                    ui.text(&ui.f.lbl, i18n::t("Tu ubicación"), tx, fr.top, 28.0, &ui.faint);
                } else {
                    // Si no cabe, se ve el final (donde se escribe)
                    let mut shown = txt.clone();
                    while ui.p.width(&ui.f.lbl, &shown) > room && !shown.is_empty() { shown.remove(0); }
                    ui.text(&ui.f.lbl, &shown, tx, fr.top, 28.0, &ui.white);
                }
                if editing {
                    let w = if txt.is_empty() { 0.0 } else { ui.p.width(&ui.f.lbl, &txt).min(room) + 1.0 };
                    unsafe { rt.FillRectangle(&rect(tx + w, cy - 8.0, tx + w + 1.6, cy + 8.0), &ui.on); }
                }
                let br = rect(fr.right + 8.0, cy - CTL_H / 2.0, fr.right + 8.0 + bw, cy + CTL_H / 2.0);
                btn(ui, br, "\u{E74E}", save, ui.heat(id0 + 2));
                if hits { ui.hit(fr, id0 + 1); ui.hit(br, id0 + 2); }
            }
            Ctl::Value(s) => ui.text(&ui.f.lbl, s, x, cy - 10.0, 20.0, &ui.dim),
            Ctl::Thumb(rs, asp, user) => {
                // Miniatura: los rectángulos de la disposición, encajados sin deformar
                let tw = THUMB_MAX;
                // (marco de ancho fijo: todas las filas alinean igual; el dibujo va centrado dentro)
                let b = rect(x, cy - THUMB_H / 2.0, x + tw, cy + THUMB_H / 2.0);
                unsafe { rt.FillRoundedRectangle(&rrect(b, 5.0), &ui.wa(0.06)); }
                let (iw, ih) = (tw - 8.0, THUMB_H - 8.0);
                let bw = iw.min(ih * asp.max(0.1));
                let bh = bw / asp.max(0.1);
                let (ox, oy) = (b.left + 4.0 + (iw - bw) / 2.0, b.top + 4.0 + (ih - bh) / 2.0);
                let fill = ui.wa(0.42);
                for q in rs {
                    let r = rect(ox + q[0] * bw, oy + q[1] * bh, ox + q[2] * bw, oy + q[3] * bh);
                    unsafe { rt.FillRoundedRectangle(&rrect(r, 1.5), &fill); }
                }
                let mut bx = x + THUMB_MAX + 10.0;
                let ap = i18n::t("Aplicar");
                let w = btn_w(ui, ap);
                let r = rect(bx, cy - CTL_H / 2.0, bx + w, cy + CTL_H / 2.0);
                btn(ui, r, "\u{E768}", ap, ui.heat(id0 + 1));
                if hits { ui.hit(r, id0 + 1); }
                bx += w + 6.0;
                if *user {
                    // Renombrar y borrar: solo el icono
                    for (k, g) in [(2u32, "\u{E70F}"), (3, "\u{E74D}")] {
                        let r = rect(bx, cy - CTL_H / 2.0, bx + ICON_BTN, cy + CTL_H / 2.0);
                        unsafe { rt.FillRoundedRectangle(&rrect(r, 7.0), &ui.wa(0.085 + 0.075 * ui.heat(id0 + k))); }
                        ui.glyph(&ui.f.icon, g, r.left, r.top, ICON_BTN, CTL_H, &ui.white);
                        if hits { ui.hit(r, id0 + k); }
                        bx += ICON_BTN + 6.0;
                    }
                }
            }
            Ctl::Order { on, up, down, to_left } => {
                // Subir, bajar y pasar al otro lado: solo el icono; los que no se pueden usar, apagados
                let mut bx = x;
                for (k, g, can) in [(1u32, "\u{E70E}", *up), (2, "\u{E70D}", *down), (3, if *to_left { "\u{E76B}" } else { "\u{E76C}" }, true)] {
                    let r = rect(bx, cy - CTL_H / 2.0, bx + ICON_BTN, cy + CTL_H / 2.0);
                    if can {
                        unsafe { rt.FillRoundedRectangle(&rrect(r, 7.0), &ui.wa(0.07 + 0.075 * ui.heat(id0 + k))); }
                        ui.glyph(&ui.f.icon, g, r.left, r.top, ICON_BTN, CTL_H, &ui.white);
                        if hits { ui.hit(r, id0 + k); }
                    } else {
                        ui.glyph(&ui.f.icon, g, r.left, r.top, ICON_BTN, CTL_H, &ui.faint);
                    }
                    bx += ICON_BTN + 4.0;
                }
                self.ctl(ui, &Ctl::Switch(*on), bx + 8.0, cy, 38.0, id0, hits, dt);
            }
            Ctl::Name => {
                let (sv, cn) = (i18n::t("Guardar"), i18n::t("Cancelar"));
                let (w1, w2) = (btn_w(ui, sv), btn_w(ui, cn));
                let fr = rect(x, cy - 14.0, x + cw - w1 - w2 - 16.0, cy + 14.0);
                let font = ui.f.lbl.clone();
                self.wp_field.paint(ui, fr, &font, None, id0 + 1);
                if !hits { ui.hits.retain(|h| h.1 != id0 + 1); }
                let r1 = rect(fr.right + 8.0, cy - CTL_H / 2.0, fr.right + 8.0 + w1, cy + CTL_H / 2.0);
                let r2 = rect(r1.right + 8.0, r1.top, r1.right + 8.0 + w2, r1.bottom);
                btn(ui, r1, "\u{E74E}", sv, ui.heat(id0 + 2));
                btn(ui, r2, "\u{E711}", cn, ui.heat(id0 + 3));
                if hits { ui.hit(r1, id0 + 2); ui.hit(r2, id0 + 3); }
            }
        }
    }
}

impl Content for Settings {
    fn size(&self) -> (f32, f32) { (W, H) }

    fn shown(&mut self) {
        self.st = read();
        self.stale = false;
        self.anim.clear();
        self.prev = None;
        self.scroll = 0.0;
        self.scroll_to = 0.0;
        self.side_y = -1.0;
        self.edit = None;
        self.opened = Instant::now();
        self.last = Instant::now();
        self.feeds.reload();
        self.wp_edit = None;
        self.wp_field.blur();
        let p = PENDING.swap(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        if p < SECS.len() { self.sec = SECS[p]; }
        if WP_NAME.swap(false, std::sync::atomic::Ordering::Relaxed) { self.sec = Sec::Desk; self.wp_start(None); }
        self.feeds_test_hook();
    }

    /// Cada segundo: si algo cambió por otro camino (menú, atajo, otro panel), se ve aquí al momento.
    fn tick(&mut self) -> bool {
        if REFRESH.swap(false, std::sync::atomic::Ordering::Relaxed) { self.st = read(); return true; }
        let p = PENDING.swap(usize::MAX, std::sync::atomic::Ordering::Relaxed);
        if p < SECS.len() {
            self.go(p);
            if WP_NAME.swap(false, std::sync::atomic::Ordering::Relaxed) { self.st = read(); self.wp_start(None); }
            return true;
        }
        if self.edit.is_some() { return false; }
        let n = read();
        if n != self.st { self.st = n; return true; }
        false
    }

    fn animating(&self) -> bool {
        self.moving || self.prev.is_some() || self.opened.elapsed().as_secs_f32() < 0.5 || (self.scroll - self.scroll_to).abs() > 0.3
    }

    fn paint(&mut self, ui: &mut Ui) {
        let rt = ui.rt;
        let dt = crate::card::paso(self.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        self.last = Instant::now();
        if self.stale { self.st = read(); self.stale = false; }
        self.feeds_pump();
        self.moving = false;
        let since = self.opened.elapsed().as_secs_f32();
        let ka = 1.0 - (-dt / 0.06).exp();
        self.scroll += (self.scroll_to - self.scroll) * ka;
        if (self.scroll - self.scroll_to).abs() < 0.3 { self.scroll = self.scroll_to; }

        // ---- Columna de secciones
        let b0 = popup::rise(rt, popup::stagger(since, 0.0, 0.3));
        unsafe {
            rt.FillRectangle(&rect(0.0, 0.0, SIDE, H), &ui.wa(0.035));
            rt.FillRectangle(&rect(SIDE, 0.0, SIDE + 1.0 / ui.s, H), &ui.card_edge);
        }
        ui.text(&ui.f.val, i18n::t("Configuración"), 18.0, 16.0, 26.0, &ui.white);
        let target = SIDE_Y0 + self.sec.index() as f32 * (ITEM_H + 2.0);
        if self.side_y < 0.0 { self.side_y = target; }
        self.side_y += (target - self.side_y) * (1.0 - (-dt / 0.06).exp());
        if (target - self.side_y).abs() < 0.3 { self.side_y = target; } else { self.moving = true; }
        unsafe { rt.FillRoundedRectangle(&rrect(rect(10.0, self.side_y, SIDE - 10.0, self.side_y + ITEM_H), 7.0), &ui.on); }
        let on_accent = ui.brush(rgba(1.0, 1.0, 1.0, 0.97));
        for (i, s) in SECS.iter().enumerate() {
            let y = SIDE_Y0 + i as f32 * (ITEM_H + 2.0);
            let id = ID_SEC0 + i as u32;
            let sel = *s == self.sec;
            if !sel { ui.card_k(rect(10.0, y, SIDE - 10.0, y + ITEM_H), ui.heat(id)); }
            // Sobre la píldora de acento, en blanco (se cruza mientras se desliza)
            let k = (1.0 - (self.side_y - y).abs() / ITEM_H).clamp(0.0, 1.0);
            let b = if k > 0.5 { &on_accent } else { &ui.white };
            ui.glyph(&ui.f.icon, s.glyph(), 18.0, y, 20.0, ITEM_H, b);
            ui.text(&ui.f.lbl, &fit(ui, &ui.f.lbl, s.label(), SIDE - 58.0), 46.0, y, ITEM_H, b);
            ui.hit(rect(10.0, y, SIDE - 10.0, y + ITEM_H), id);
        }
        popup::rise_end(rt, b0);

        // ---- Contenido (fundido cruzado con un pequeño desplazamiento al cambiar de sección)
        let b1 = popup::rise(rt, popup::stagger(since, 0.05, 0.3));
        let cur = self.sec;
        let scroll = self.scroll;
        match self.prev {
            Some((ps, t0, dir, pscroll)) => {
                let k = ease_out(t0.elapsed().as_secs_f32() / 0.24);
                if k >= 1.0 {
                    self.prev = None;
                    self.section(ui, cur, 0.0, 1.0, scroll, true, dt);
                } else {
                    self.section(ui, ps, -dir * 12.0 * k, 1.0 - k, pscroll, false, dt);
                    self.section(ui, cur, dir * 12.0 * (1.0 - k), k, scroll, true, dt);
                }
            }
            None => self.section(ui, cur, 0.0, 1.0, scroll, true, dt),
        }
        popup::rise_end(rt, b1);
    }

    fn click(&mut self, id: u32, _right: bool) -> Re {
        if self.feeds.swallow_click() { return Re::Stay; }
        if (ID_SEC0..ID_SEC0 + SECS.len() as u32).contains(&id) { self.go((id - ID_SEC0) as usize); return Re::Stay; }
        if (feeds::FID..feeds::END).contains(&id) { return self.feeds_click(id); }
        let Some((si, ri, sub)) = decode(id) else { return Re::Stay };
        if si != self.sec.index() { return Re::Stay; }
        let Some(row) = rows_of(self.sec, self.st.each.len(), self.wp()).get(ri).copied() else { return Re::Stay };
        let a = action(row, sub, &self.st);
        // Un clic fuera del campo deja de editar la ciudad (sin guardar)
        if !matches!(a, Act::EditCity | Act::SaveCity) { self.edit = None; }
        self.perform(a)
    }

    fn wheel(&mut self, delta: i32) -> bool {
        if self.max_scroll <= 0.0 { return false; }
        self.scroll_to = (self.scroll_to - delta as f32 / 120.0 * 60.0).clamp(0.0, self.max_scroll);
        true
    }

    fn key(&mut self, vk: u16) -> Option<Re> {
        // Nombre de un perfil de widgets: Intro guarda, Esc lo deja
        if self.wp_edit.is_some() {
            match self.wp_field.key(vk) {
                Some(crate::textfield::Ev::Submit) => return Some(self.perform(Act::WpCommit)),
                Some(crate::textfield::Ev::Cancel) => { self.wp_edit = None; self.wp_field.blur(); return Some(Re::Stay); }
                Some(_) => return Some(Re::Stay),
                None => {}
            }
        }
        if let Some(r) = self.feeds_key(vk) { return Some(r); }
        let i = self.sec.index();
        match vk {
            v if v == VK_RETURN.0 && self.edit.is_some() => Some(self.perform(Act::SaveCity)),
            v if v == VK_ESCAPE.0 && self.edit.is_some() => { self.edit = None; Some(Re::Stay) }
            v if v == VK_UP.0 => { self.go(if i == 0 { SECS.len() - 1 } else { i - 1 }); Some(Re::Stay) }
            v if v == VK_DOWN.0 => { self.go((i + 1) % SECS.len()); Some(Re::Stay) }
            _ => None,
        }
    }

    fn chr(&mut self, c: char) -> bool {
        if self.wp_edit.is_some() { self.wp_field.chr(c); return true; }
        if self.feeds.focused() { return self.feeds_chr(c); }
        let Some(e) = self.edit.as_mut() else { return false };
        match c {
            '\u{8}' => { e.pop(); }
            // Ctrl+Retroceso: borra la última palabra
            '\u{7f}' => { let t = e.trim_end().to_string(); e.truncate(t.rfind(' ').map(|i| i + 1).unwrap_or(0)); }
            '\u{16}' => {
                let Some(p) = search::read_clipboard() else { return false };
                e.push_str(&p.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            c if c.is_control() => return false,
            c => e.push(c),
        }
        if e.chars().count() > 60 { *e = e.chars().take(60).collect(); }
        true
    }

    fn mouse(&mut self, ev: popup::Mouse, x: f32, y: f32) -> bool {
        if self.wp_edit.is_some() {
            match ev {
                popup::Mouse::Down if self.wp_field.contains(x, y) => {
                    let shift = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) < 0 };
                    self.wp_field.focus();
                    self.wp_field.mouse_down(x, y, shift);
                    return true;
                }
                popup::Mouse::Move => { if self.wp_field.mouse_move(x) { return true; } }
                popup::Mouse::Up => self.wp_field.mouse_up(),
                _ => {}
            }
        }
        self.feeds_mouse(ev, x, y)
    }
    fn wake_ms(&self) -> Option<u32> { if self.wp_edit.is_some() { self.wp_field.wake_ms() } else { self.feeds.wake_ms() } }
    fn caret(&self) -> Option<(f32, f32, f32)> { if self.wp_edit.is_some() { self.wp_field.caret_point() } else { self.feeds.caret() } }
    fn data(&mut self) { self.feeds_data(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secciones_y_filas() {
        let mut all = Vec::new();
        for s in SECS {
            let rows = rows_of(s, 7, (8, true));
            // Bolsa y Noticias las dibuja `feeds`
            assert_eq!(rows.is_empty(), feeds::Page::of(s).is_some(), "{s:?}");
            // Cabe en los ids (16 partes por fila, `ROWS_SPAN` por sección)
            assert!(rows.len() * 16 < ROWS_SPAN as usize);
            all.extend(rows);
        }
        // Con todos los widgets y 40 perfiles de widgets también cabe; y los ids de la última sección no
        // llegan a los de Bolsa y Noticias
        assert!(rows_of(Sec::Desk, desk::ALL.len(), (40, true)).len() * 16 < ROWS_SPAN as usize);
        assert!(id_of(SECS.len() - 1, 249, 15) < feeds::FID);
        // El nombre del perfil solo sale mientras se escribe, justo debajo de «Guardar…»
        let d = rows_of(Sec::Desk, 3, (2, true));
        let at = d.iter().position(|r| *r == Row::WpSave).unwrap();
        assert_eq!(d[at + 1], Row::WpName);
        assert_eq!(d[at + 2], Row::WpItem(0));
        assert!(!rows_of(Sec::Desk, 3, (2, false)).contains(&Row::WpName));
        // Ninguna fila sale dos veces
        for (i, r) in all.iter().enumerate() { assert!(!all[i + 1..].contains(r), "{r:?} repetida"); }
        assert_eq!(rows_of(Sec::Desk, 7, (0, false)).iter().filter(|r| matches!(r, Row::Widget(_))).count(), 7);
        assert_eq!(rows_of(Sec::Desk, 0, (0, false)).iter().filter(|r| matches!(r, Row::Widget(_))).count(), 0);
        assert!(SECS.iter().enumerate().all(|(i, s)| s.index() == i));
    }

    #[test]
    fn ids() {
        for (s, r, sub) in [(0, 0, 0), (5, 3, 2), (2, 9, 15), (3, 61, 7), (2, 120, 3), (8, 249, 15)] {
            assert_eq!(decode(id_of(s, r, sub)), Some((s, r, sub)));
        }
        assert_eq!(decode(ID_SEC0), None);
        // Los de las secciones no se confunden con los de las filas
        assert!(id_of(0, 0, 0) > ID_SEC0 + SECS.len() as u32);
    }

    #[test]
    fn barra_de_menus() {
        use baritems::Item;
        let ix = |i: Item| Item::ALL.iter().position(|x| *x == i).unwrap();
        let st = State::default();
        // Batería: lo que ya está no hace nada
        assert_eq!(action(Row::BarBat, 1, &st), Act::Nothing);
        assert_eq!(action(Row::BarBat, 3, &st), Act::BarBat(2));
        // Los scripts son los primeros de la derecha: no suben; sí bajan, cambian de lado y se ocultan
        let c = ix(Item::Scripts);
        assert_eq!(action(Row::BarItem(c), 1, &st), Act::Nothing);
        assert_eq!(action(Row::BarItem(c), 2, &st), Act::BarMove(c, 1));
        assert_eq!(action(Row::BarItem(c), 3, &st), Act::BarSwap(c));
        assert_eq!(action(Row::BarItem(c), 0, &st), Act::BarShow(c, false));
        // El reloj es el último: no baja
        let r = ix(Item::Clock);
        assert_eq!(action(Row::BarItem(r), 2, &st), Act::Nothing);
        assert_eq!(action(Row::BarItem(r), 1, &st), Act::BarMove(r, -1));
        assert_eq!(action(Row::BarItem(99), 0, &st), Act::Nothing);
        assert_eq!(action(Row::BarReset, 1, &st), Act::BarReset);
    }

    #[test]
    fn brillo_automatico() {
        let mut st = State { bright_ok: true, ..State::default() };
        assert_eq!(action(Row::AutoBright, 0, &st), Act::AutoBright(true));
        assert_eq!(action(Row::AutoBrightReset, 1, &st), Act::AutoBrightReset);
        assert_eq!(action(Row::AutoBrightReset, 0, &st), Act::Nothing);
        st.auto_bright = true;
        assert_eq!(action(Row::AutoBright, 0, &st), Act::AutoBright(false));
        // Pantalla sin brillo por software: ni se enciende ni se restablece (apagarlo sí se deja)
        st.bright_ok = false;
        assert_eq!(action(Row::AutoBright, 0, &st), Act::AutoBright(false));
        st.auto_bright = false;
        assert_eq!(action(Row::AutoBright, 0, &st), Act::Nothing);
        assert_eq!(action(Row::AutoBrightReset, 1, &st), Act::Nothing);
        assert!(rows_of(Sec::General, 0, (8, true)).contains(&Row::AutoBright));
    }

    #[test]
    fn umbral_cpu() {
        assert_eq!(cpu_index(None), 1);
        assert_eq!(cpu_index(Some("basura")), 1);
        assert_eq!(cpu_index(Some("0")), 3);
        assert_eq!(cpu_index(Some("80")), 0);
        assert_eq!(cpu_index(Some(" 90 ")), 1);
        assert_eq!(cpu_index(Some("95")), 2);
        assert_eq!(cpu_index(Some("99")), 2);
        for i in 0..CPU_OPTS.len() { assert_eq!(cpu_index(Some(&cpu_value(i).to_string())), i); }
        assert_eq!(cpu_value(9), 0);
    }

    #[test]
    fn acciones() {
        let mut st = State { widgets: true, each: vec![("a", true), ("b", false)], floating: true, ..State::default() };
        // Color del texto: auto, claro, oscuro → modos 0, 2, 1
        assert_eq!(action(Row::Ink, 1, &st), Act::Nothing);
        assert_eq!(action(Row::Ink, 2, &st), Act::Bar(crate::BAR_INK0 + 2));
        assert_eq!(action(Row::Ink, 3, &st), Act::Bar(crate::BAR_INK0 + 1));
        // Elegir lo que ya está no hace nada
        assert_eq!(action(Row::Position, 1, &st), Act::Nothing);
        assert_eq!(action(Row::Position, 2, &st), Act::BarClose(crate::BAR_POS_BOTTOM));
        assert_eq!(action(Row::Lang, 1, &st), Act::Nothing);
        assert_eq!(action(Row::Lang, 3, &st), Act::Bar(crate::BAR_LANG0 + 2));
        assert_eq!(action(Row::LangMore, 1, &st), Act::Bar(crate::BAR_LANG0 + 3));
        assert_eq!(action(Row::LangMore, 5, &st), Act::Bar(crate::BAR_LANG0 + 7));
        assert_eq!(action(Row::Style, 1, &st), Act::Nothing);
        assert_eq!(action(Row::Style, 2, &st), Act::Style);
        assert_eq!(action(Row::Cpu, 4, &st), Act::Cpu(3));
        assert_eq!(action(Row::Cpu, 5, &st), Act::Nothing);
        assert_eq!(action(Row::Autostart, 0, &st), Act::Autostart(true));
        // Dock: apagado, solo responde su interruptor; encendido, cada opción cambia a lo contrario
        assert_eq!(action(Row::DockOn, 0, &st), Act::Dock(crate::dock::Set::On(true)));
        assert_eq!(action(Row::DockTaskbar, 0, &st), Act::Nothing);
        st.dock.on = true;
        assert_eq!(action(Row::DockTaskbar, 0, &st), Act::Dock(crate::dock::Set::Taskbar(true)));
        assert_eq!(action(Row::DockMagnify, 0, &st), Act::Dock(crate::dock::Set::Magnify(false)));
        assert_eq!(action(Row::DockSize, 2, &st), Act::Nothing);
        assert_eq!(action(Row::DockSize, 3, &st), Act::Dock(crate::dock::Set::Size(2)));
        // Estilo: Cristal (1) / Transparente (2); el que ya está no hace nada
        assert_eq!(action(Row::DockStyle, 2, &st), Act::Dock(crate::dock::Set::Clear(true)));
        assert_eq!(action(Row::DockStyle, 1, &st), Act::Nothing);
        // Efecto al minimizar: Ninguno (1, el de serie: nada) / Escala (2) / Genio (3)
        assert_eq!(action(Row::DockMinFx, 1, &st), Act::Nothing);
        assert_eq!(action(Row::DockMinFx, 3, &st), Act::Dock(crate::dock::Set::MinFx(crate::dock::model::MinFx::Genie)));
        st.dock.on = false;
        assert_eq!(action(Row::DockMinFx, 2, &st), Act::Nothing);
        // Bluetooth: cada interruptor cambia a lo contrario de lo que hay
        assert_eq!(action(Row::BtBar, 0, &st), Act::BtBar(true));
        st.bt_hud = true;
        assert_eq!(action(Row::BtHud, 0, &st), Act::BtHud(false));
        assert_eq!(action(Row::BtHud, 1, &st), Act::Nothing);
        // Perfiles: uno vacío se guarda sin reiniciar; uno guardado se carga (cierra el panel)
        st.saved = [false, true, false];
        assert_eq!(action(Row::Profile, 1, &st), Act::Bar(crate::BAR_PROFILE0));
        assert_eq!(action(Row::Profile, 2, &st), Act::BarClose(crate::BAR_PROFILE0 + 1));
        assert_eq!(action(Row::ProfileSave, 1, &st), Act::Nothing);
        st.profile = Some(1);
        assert_eq!(action(Row::Profile, 2, &st), Act::Nothing);
        assert_eq!(action(Row::ProfileSave, 1, &st), Act::SaveProfile);
        // Cada widget, solo con los widgets encendidos
        assert_eq!(action(Row::Widget(1), 0, &st), Act::Bar(crate::BAR_WIDGET0 + 1));
        assert_eq!(action(Row::Widget(5), 0, &st), Act::Nothing);
        st.widgets = false;
        assert_eq!(action(Row::Widget(1), 0, &st), Act::Nothing);
        // Perfiles de widgets: los predefinidos solo se aplican; los tuyos además se renombran y se borran
        st.wps = vec![("Esencial".into(), false, 4, Vec::new(), 1.5), ("Mío".into(), true, 2, Vec::new(), 2.0)];
        assert_eq!(action(Row::WpItem(0), 1, &st), Act::WpApply(0));
        assert_eq!(action(Row::WpItem(0), 2, &st), Act::Nothing);
        assert_eq!(action(Row::WpItem(1), 2, &st), Act::WpRename(1));
        assert_eq!(action(Row::WpItem(1), 3, &st), Act::WpDelete(1));
        assert_eq!(action(Row::WpItem(5), 1, &st), Act::Nothing);
        assert_eq!(action(Row::WpSave, 1, &st), Act::WpSaveStart);
        assert_eq!(action(Row::WpName, 2, &st), Act::WpCommit);
        assert_eq!(action(Row::WpName, 3, &st), Act::WpCancel);
        // Acentos: la muestra i es BAR_ACCENT0 + i
        assert_eq!(action(Row::Accent, 2, &st), Act::Bar(crate::BAR_ACCENT0 + 1));
        assert_eq!(action(Row::Accent, profiles::ACCENTS.len() as u32 + 1, &st), Act::Nothing);
        assert!(crate::BAR_ACCENT0 + (profiles::ACCENTS.len() as u32) <= crate::BAR_THEME_EXPORT);
    }
}
