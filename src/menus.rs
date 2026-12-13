//! Menús desplegables estilo macOS (los de la barra), con el menú propio de `popmenu`.
//! Mientras un menú está abierto, pasar el ratón por otro título de la barra salta a ese menú.

use crate::i18n::{t, tf};
use crate::popmenu::{self, Align, Pick, Row};
use crate::sys::{self, combo, vk};
use std::sync::Mutex;
use windows::core::PCSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Lo que hace cada opción de menú.
pub enum A {
    Keys(Vec<VIRTUAL_KEY>),
    Open(String),
    QuitApp(u32),
    HideApp(u32),
    HideOthers(u32),
    ShowAll,
    Reveal(String),
    Relaunch(String),
    Lock,
    SignOut,
    Sleep,
    Restart,
    Shutdown,
    Autostart(bool),
    EditConfig,
    /// Ventana de Configuración de Glassbar.
    Settings,
    /// Acciones que resuelve la barra (tiempo, salir…): se devuelven a main.
    Bar(u32),
    /// Siempre encima sí o no, y opacidad, de esa ventana
    Topmost(isize, bool),
    Opacity(isize, u8),
}

/// Sub: submenú con sus entradas.
pub enum Entry { Item { label: String, enabled: bool, checked: bool, act: Option<A> }, Sep, Sub(String, Vec<Entry>) }

#[derive(Default)]
pub struct Menu { pub items: Vec<Entry> }

impl Menu {
    pub fn item(&mut self, label: impl Into<String>, act: A) -> &mut Self {
        self.items.push(Entry::Item { label: label.into(), enabled: true, checked: false, act: Some(act) });
        self
    }
    pub fn check(&mut self, label: impl Into<String>, on: bool, act: A) -> &mut Self {
        self.items.push(Entry::Item { label: label.into(), enabled: true, checked: on, act: Some(act) });
        self
    }
    /// Texto informativo, no pulsable.
    pub fn info(&mut self, label: impl Into<String>) -> &mut Self {
        self.items.push(Entry::Item { label: label.into(), enabled: false, checked: false, act: None });
        self
    }
    pub fn sep(&mut self) -> &mut Self { self.items.push(Entry::Sep); self }
    pub fn sub(&mut self, label: impl Into<String>, m: Menu) -> &mut Self { self.items.push(Entry::Sub(label.into(), m.items)); self }
}

// ---------------------------------------------------------------- modo oscuro (uxtheme, sin documentar)
/// Los menús de Glassbar ya son propios (`popmenu`), pero quedan los nativos que pone Windows: el de clic
/// derecho de los campos de texto (nota rápida, widgets) y los diálogos de abrir y guardar. Con esto
/// salen oscuros como el resto.
pub fn enable_dark_menus() {
    unsafe {
        let Ok(ux) = LoadLibraryW(windows::core::w!("uxtheme.dll")) else { return };
        // 135 = SetPreferredAppMode, 136 = FlushMenuThemes (estables desde Windows 10 1903)
        if let Some(f) = GetProcAddress(ux, PCSTR(135 as *const u8)) {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set(2); // ForceDark
        }
        if let Some(f) = GetProcAddress(ux, PCSTR(136 as *const u8)) {
            let flush: extern "system" fn() = std::mem::transmute(f);
            flush();
        }
    }
}

// ---------------------------------------------------------------- seguimiento con salto entre menús
pub enum Outcome { Picked(A), Switch(usize), Closed }

/// Abre el menú en (x, y) (píxeles de pantalla; alineado a la derecha del punto si `right_align`). En la
/// barra, `current` es el título abierto, `count` cuántos hay y `probe` dice qué título hay bajo un punto:
/// si el ratón pasa a otro (o se pulsa ← o → con el teclado), devuelve `Switch` con ese.
#[allow(clippy::too_many_arguments)]
pub fn track(owner: HWND, menu: Menu, x: i32, y: i32, right_align: bool, current: usize, count: usize, probe: Box<dyn Fn(POINT) -> Option<usize>>) -> Outcome {
    let mut acts: Vec<Option<A>> = Vec::new();
    let rows = rows(menu.items, &mut acts);
    // Con la barra abajo, el menú sale hacia arriba desde el borde de arriba de la barra
    let bottom = crate::bar_bottom();
    let y = if bottom { crate::pantallas::barra().rc.bottom - (crate::BAR_H * crate::scale_of(owner)) as i32 } else { y };
    let at = popmenu::Place { x, y, align: if right_align { Align::Right } else { Align::Left }, up: bottom, alt_y: None };
    match popmenu::run(rows, popmenu::Opts { owner, at, foreground: true, probe: Some(probe), current, count }) {
        Pick::Id(i) => match acts.get_mut(i).and_then(Option::take) { Some(a) => Outcome::Picked(a), None => Outcome::Closed },
        Pick::Switch(i) => Outcome::Switch(i),
        Pick::Closed => Outcome::Closed,
    }
}

/// Las entradas como filas del menú propio: cada acción va a `acts` y su fila lleva su índice. Las que no
/// hacen nada y están desactivadas son texto informativo.
pub(crate) fn rows(items: Vec<Entry>, acts: &mut Vec<Option<A>>) -> Vec<Row> {
    let mut out = Vec::new();
    for e in items {
        match e {
            Entry::Sep => out.push(Row::Sep),
            Entry::Item { label, enabled: false, act: None, .. } => out.push(Row::Info(label)),
            Entry::Item { label, enabled, checked, act } => {
                acts.push(act);
                out.push(Row::item(&label, acts.len() - 1, enabled, checked));
            }
            Entry::Sub(label, kids) => { let kids = rows(kids, acts); out.push(Row::sub(&label, kids)); }
        }
    }
    out
}

// ---------------------------------------------------------------- ejecutar acciones
static HIDDEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());

/// Devuelve el foco a la app y espera a que Windows lo haya aplicado de verdad.
/// Sin esta espera el atajo (p. ej. F11) llegaba antes que el foco y se perdía.
fn focus(h: HWND) {
    if h.0.is_null() || sys::is_shell_window(h) { return; }
    unsafe {
        // Tras cerrar el menú la barra es la ventana activa, así que puede devolver el foco
        if !SetForegroundWindow(h).as_bool() { sys::activate(h); }
        let t = std::time::Instant::now();
        while GetForegroundWindow() != h && t.elapsed().as_millis() < 700 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    // Margen para que la app procese la activación y recoloque su foco de teclado
    std::thread::sleep(std::time::Duration::from_millis(120));
}

/// Minimiza todas las ventanas (o las restaura si ya lo estaban). No oculta la barra, a diferencia de Win+D.
pub fn toggle_desktop() {
    let mut hidden = HIDDEN.lock().unwrap();
    let still: Vec<HWND> = hidden.iter().map(|h| HWND(*h as _)).filter(|h| unsafe { IsWindow(Some(*h)).as_bool() && IsIconic(*h).as_bool() }).collect();
    if !still.is_empty() {
        for h in still.iter().rev() { unsafe { let _ = ShowWindow(*h, SW_SHOWNOACTIVATE); } }
        if let Some(top) = still.first() { focus(*top); }
        hidden.clear();
        return;
    }
    hidden.clear();
    for h in sys::app_windows() {
        if unsafe { !IsIconic(h).as_bool() } { hidden.push(h.0 as isize); sys::minimize(h); }
    }
}

/// Ejecuta la acción. Devuelve Some(id) si es de la barra y debe resolverla main.
pub fn perform(owner: HWND, target: HWND, a: A) -> Option<u32> {
    match a {
        A::Keys(k) => { focus(target); combo(&k); }
        A::Open(s) => sys::open(&s),
        A::QuitApp(pid) => { for h in sys::windows_of(pid) { sys::close(h); } }
        A::HideApp(pid) => { for h in sys::windows_of(pid) { sys::minimize(h); } }
        A::HideOthers(pid) => {
            let mut hidden = HIDDEN.lock().unwrap();
            for h in sys::app_windows() {
                if sys::real_pid(h) != pid && unsafe { !IsIconic(h).as_bool() } { hidden.push(h.0 as isize); sys::minimize(h); }
            }
        }
        A::Topmost(h, on) => unsafe { let _ = SetWindowPos(HWND(h as _), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); },
        A::Opacity(h, a) => set_opacity(h, a),
        A::ShowAll => {
            let list: Vec<isize> = std::mem::take(&mut *HIDDEN.lock().unwrap());
            for h in list { unsafe { let _ = ShowWindow(HWND(h as _), SW_SHOWNOACTIVATE); } }
        }
        A::Reveal(path) => sys::open_args("explorer.exe", &format!("/select,\"{path}\"")),
        A::Relaunch(path) => sys::open(&path),
        A::Lock => sys::lock(),
        A::SignOut => { if sys::ask(owner, t("¿Cerrar la sesión? Se cerrarán todas las apps.")) { sys::sign_out(); } }
        A::Sleep => sys::sleep(),
        A::Restart => { if sys::ask(owner, t("¿Reiniciar el equipo ahora?")) { sys::restart(); } }
        A::Shutdown => { if sys::ask(owner, t("¿Apagar el equipo ahora?")) { sys::shutdown(); } }
        A::Autostart(on) => sys::set_autostart(on),
        A::EditConfig => sys::edit_config(),
        A::Settings => crate::settings::open(),
        A::Bar(id) => return Some(id),
    }
    None
}

// ---------------------------------------------------------------- contenido de cada menú
/// Contexto capturado al hacer clic: la ventana y la app activas en ese momento.
pub struct Ctx {
    pub pid: u32,
    pub app: String,
    pub exe: Option<String>,
    pub desktop: bool,
    /// Ventana activa de la app (0 en el escritorio)
    pub win: isize,
}

/// ¿Está la ventana siempre encima?
fn topmost(h: isize) -> bool { unsafe { GetWindowLongPtrW(HWND(h as _), GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 } }

/// Opacidad de la ventana (255 = opaca), si se la puso a mano con capas.
fn opacity(h: isize) -> u8 {
    unsafe {
        let hw = HWND(h as _);
        if GetWindowLongPtrW(hw, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0 { return 255; }
        let (mut a, mut f) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        if GetLayeredWindowAttributes(hw, None, Some(&mut a), Some(&mut f)).is_ok() && f.0 & LWA_ALPHA.0 != 0 { a } else { 255 }
    }
}

/// Pone la opacidad (255 quita las capas que se añadieron para ello).
fn set_opacity(h: isize, a: u8) {
    unsafe {
        let hw = HWND(h as _);
        let ex = GetWindowLongPtrW(hw, GWL_EXSTYLE);
        if a >= 255 {
            if ex as u32 & WS_EX_LAYERED.0 != 0 { let _ = SetLayeredWindowAttributes(hw, COLORREF(0), 255, LWA_ALPHA); SetWindowLongPtrW(hw, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize)); }
            return;
        }
        SetWindowLongPtrW(hw, GWL_EXSTYLE, ex | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(hw, COLORREF(0), a, LWA_ALPHA);
    }
}

fn k(keys: &[VIRTUAL_KEY]) -> A { A::Keys(keys.to_vec()) }

pub fn system_menu() -> Menu {
    let mut m = Menu::default();
    m.item(t("Acerca de este equipo"), A::Open("ms-settings:about".into()))
        .sep()
        .item(t("Configuración…\tWin+I"), A::Open("ms-settings:".into()))
        .item("Microsoft Store…", A::Open("ms-windows-store:".into()))
        .sep()
        .item(t("Elementos recientes"), A::Open("shell:recent".into()))
        .sep()
        .item(t("Forzar salida…\tCtrl+Mayús+Esc"), A::Open("taskmgr.exe".into()))
        .sep()
        .item(t("Suspender"), A::Sleep)
        .item(t("Reiniciar…"), A::Restart)
        .item(t("Apagar…"), A::Shutdown)
        .sep()
        .item(t("Bloquear pantalla\tWin+L"), A::Lock)
        .item(tf("Cerrar sesión de {}…", &[&sys::display_name()]), A::SignOut);
    m
}

pub fn app_menu(c: &Ctx) -> Menu {
    let mut m = Menu::default();
    if c.desktop {
        m.info(t("Escritorio")).sep().item(t("Abrir el Explorador\tWin+E"), k(&[VK_LWIN, vk(b'E')])).item(t("Mostrar todo"), A::ShowAll);
        return m;
    }
    if let Some(exe) = &c.exe {
        m.item(tf("Mostrar {} en el Explorador", &[&c.app]), A::Reveal(exe.clone()));
        if !exe.to_lowercase().contains("\\windowsapps\\") {
            m.item(tf("Abrir otra ventana de {}", &[&c.app]), A::Relaunch(exe.clone()));
        }
        m.sep();
    }
    // La ventana activa: siempre encima y transparencia
    if c.win != 0 {
        let top = topmost(c.win);
        m.check(t("Siempre encima"), top, A::Topmost(c.win, !top));
        let now = opacity(c.win);
        let mut s = Menu::default();
        for (pct, a) in [(100, 255u8), (90, 230), (80, 204), (70, 178), (50, 128)] {
            s.check(format!("{pct} %"), (now as i32 - a as i32).abs() < 6, A::Opacity(c.win, a));
        }
        m.sub(t("Transparencia"), s);
        m.sep();
    }
    m.item(tf("Ocultar {}", &[&c.app]), A::HideApp(c.pid))
        .item(t("Ocultar las demás"), A::HideOthers(c.pid))
        .item(t("Mostrar todo"), A::ShowAll)
        .sep()
        .item(tf("Salir de {}", &[&c.app]), A::QuitApp(c.pid));
    m
}

/// Clic derecho en la isla: controles de reproducción.
pub fn island_menu(title: &str, artist: &str, playing: bool) -> Menu {
    let mut m = Menu::default();
    m.info(crate::trunc(title, 44));
    if !artist.is_empty() { m.info(crate::trunc(artist, 44)); }
    m.sep()
        .item(t("Anterior"), A::Bar(crate::BAR_PREV))
        .item(if playing { t("Pausa") } else { t("Reproducir") }, A::Bar(crate::BAR_TOGGLE))
        .item(t("Siguiente"), A::Bar(crate::BAR_NEXT))
        .sep()
        .item(t("Abrir el reproductor"), A::Bar(crate::BAR_PLAYER));
    // Dos reproductores a la vez: elegir cuál sigue la isla
    let fuentes = crate::FUENTES.lock().unwrap().clone();
    if fuentes.len() > 1 {
        let actual = crate::MEDIA.lock().unwrap().as_ref().map(|m| m.app.clone()).unwrap_or_default();
        let mut s = Menu::default();
        for (i, (app, titulo, sonando)) in fuentes.iter().enumerate().take(8) {
            let nombre = format!("{}{} · {}", crate::deskw::player_name(app), if *sonando { " ♪" } else { "" }, crate::trunc(titulo, 30));
            s.check(nombre, *app == actual, A::Bar(crate::BAR_FUENTE0 + i as u32));
        }
        m.sub(t("Seguir en la isla"), s);
    }
    m
}

pub fn battery_menu(pct: u8, charging: bool, secs: Option<u32>) -> Menu {
    let mut m = Menu::default();
    m.info(tf("Batería: {} %", &[&pct]));
    m.info(if charging && pct >= 100 { t("Conectado, carga completa").to_string() } else if charging { t("Cargando").to_string() } else {
        match secs { Some(s) => { let mm = format!("{:02}", (s % 3600) / 60); tf("Quedan {} h {} min", &[&(s / 3600), &mm]) }, None => t("Con batería").to_string() }
    });
    if let Some(s) = crate::bateria::salud() {
        m.info(match s.ciclos { Some(c) => tf("Salud: {} % · {} ciclos", &[&s.pct(), &c]), None => tf("Salud: {} %", &[&s.pct()]) });
    }
    m.sep()
        .check(t("Avisar al 80 % cargando"), crate::bateria::aviso_80(), A::Bar(crate::BAR_AVISO80))
        .item(t("Ahorro de batería…"), A::Open("ms-settings:batterysaver".into()))
        .item(t("Energía y suspensión…"), A::Open("ms-settings:powersleep".into()));
    m
}

/// Modo de energía: los tres de Windows 11.
pub fn energia_menu(actual: Option<usize>) -> Menu {
    let mut m = Menu::default();
    for (i, (n, _)) in crate::rapidos::MODOS.iter().enumerate() { m.check(t(n), actual == Some(i), A::Bar(crate::BAR_ENERGIA0 + i as u32)); }
    m.sep().item(t("Energía y batería…"), A::Open("ms-settings:powersleep".into()));
    m
}

pub fn luz_menu(on: bool) -> Menu {
    let mut m = Menu::default();
    m.check(t("Luz nocturna"), on, A::Bar(crate::BAR_LUZ))
        .sep().item(t("Horario y tono…"), A::Open("ms-settings:nightlight".into()));
    m
}

pub fn vpn_menu(vpns: &[(String, bool)]) -> Menu {
    let mut m = Menu::default();
    for (i, (n, on)) in vpns.iter().enumerate().take(16) { m.check(n.clone(), *on, A::Bar(crate::BAR_VPN0 + i as u32)); }
    m.sep().item(t("Configuración de VPN…"), A::Open("ms-settings:network-vpn".into()));
    m
}

pub fn weather_menu(city: &str, temp: f32, desc: &str) -> Menu {
    let mut m = Menu::default();
    m.info(if city.is_empty() { t("Tiempo").to_string() } else { city.to_string() })
        .info(format!("{} °C · {desc}", temp.round() as i32))
        .sep()
        .item(t("Actualizar ahora"), A::Bar(crate::BAR_WEATHER_NOW))
        .item(t("Cambiar ciudad…"), A::EditConfig)
        .item(t("Panel de widgets\tWin+W"), k(&[VK_LWIN, vk(b'W')]));
    m
}


pub fn user_menu() -> Menu {
    let mut m = Menu::default();
    m.info(sys::display_name())
        .sep()
        .item(t("Tu cuenta…"), A::Open("ms-settings:yourinfo".into()))
        .item(t("Opciones de inicio de sesión…"), A::Open("ms-settings:signinoptions".into()))
        .sep()
        .item(t("Bloquear\tWin+L"), A::Lock)
        .item(t("Cerrar sesión…"), A::SignOut);
    m
}

pub fn bar_menu() -> Menu { bar_menu_for(crate::desk::enabled()) }

/// El menú de la barra con los widgets del escritorio encendidos o no (el render de los menús lo pide con
/// ellos, para enseñar el submenú de perfiles).
pub(crate) fn bar_menu_for(widgets: bool) -> Menu {
    // Corto: lo de uso rápido. Todo lo demás (perfiles, acento, idioma, posición, cada widget…) está en
    // la Configuración
    let mut m = Menu::default();
    m.item(t("Configuración…"), A::Settings).sep();
    m.check(t("Widgets del escritorio"), widgets, A::Bar(crate::BAR_WIDGETS));
    m.item(t("Galería de widgets…"), A::Bar(crate::BAR_GALLERY));
    if widgets {
        let away = crate::faces::AWAY.load(std::sync::atomic::Ordering::Relaxed);
        m.item(if away { t("Ver los widgets (Win+Alt+W)") } else { t("Ver los iconos del escritorio (Win+Alt+W)") }, A::Bar(crate::BAR_FACE));
        m.item(t("Ordenar widgets"), A::Bar(crate::BAR_ARRANGE));
        // Justo después de ordenar (hasta el siguiente cambio a mano)
        if crate::desk::arrange::can_undo() { m.item(t("Deshacer orden"), A::Bar(crate::BAR_ARRANGE_UNDO)); }
        // Perfiles de widgets: cada uno abre su vista previa
        let mut p = Menu::default();
        for (i, (name, _)) in crate::desk::arrange::perfiles::names().into_iter().enumerate().take(100) { p.item(name, A::Bar(crate::BAR_WPROFILE0 + i as u32)); }
        p.sep().item(t("Guardar disposición actual como perfil…"), A::Bar(crate::BAR_WPROFILE_SAVE));
        m.sub(t("Perfiles de widgets"), p);
    }
    m.sep()
        .check(t("Modo presentación (sin avisos ni widgets)"), crate::profiles::presenting(), A::Bar(crate::BAR_PRESENT))
        .sub(match crate::live::enfoque() { Some(m) => tf("Enfoque · quedan {}", &[&crate::live::hm(m)]), None => t("Enfoque (la isla no avisa)").to_string() }, {
            let mut e = Menu::default();
            for (i, n) in ["30 min", "1 h", "2 h", "4 h"].iter().enumerate() { e.item(*n, A::Bar(crate::BAR_ENFOQUE0 + i as u32)); }
            if crate::live::enfoque().is_some() { e.sep().item(t("Terminar ahora"), A::Bar(crate::BAR_ENFOQUE0 + 4)); }
            // Con perfiles en uso: el enfoque puede cambiar a uno y volver al de antes al acabar
            if crate::profiles::active().is_some() {
                let mut pf = Menu::default();
                let cur = crate::live::enfoque_perfil();
                pf.check(t("Ninguno"), cur.is_none(), A::Bar(crate::BAR_ENFOQUE_PERFIL0));
                for (i, n) in crate::profiles::NAMES.iter().enumerate() { pf.check(t(n), cur == Some(i), A::Bar(crate::BAR_ENFOQUE_PERFIL0 + 1 + i as u32)); }
                e.sep().sub(t("Con el perfil"), pf);
            }
            e
        })
        .check(t("Cafeína (no dejar que el equipo se duerma)"), crate::live::caffeine_on(), A::Bar(crate::BAR_CAFFEINE))
        .check(t("Pomodoro (25 min de concentración)"), crate::live::POMO.load(std::sync::atomic::Ordering::Relaxed) != 0, A::Bar(crate::BAR_POMODORO))
        .item(t("Cuentagotas de color"), A::Bar(crate::BAR_PICKER))
        .item(t("Captura anotada"), A::Bar(crate::BAR_ANOTAR))
        .check(t("Nota rápida (no sale al compartir pantalla)"), crate::notes::is_open(), A::Bar(crate::BAR_NOTE))
        .sep()
        .item(t("Salir de Glassbar"), A::Bar(crate::BAR_QUIT));
    m
}
#[cfg(test)]
mod ventana {
    use super::*;
    /// Siempre encima y opacidad sobre una ventana oculta de la propia prueba.
    #[test]
    fn encima_y_transparencia() {
        unsafe {
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), windows::core::w!("prueba"), WS_POPUP, 0, 0, 50, 50, None, None, None, None).unwrap();
            let k = h.0 as isize;
            assert_eq!(opacity(k), 255);
            set_opacity(k, 128);
            assert!((opacity(k) as i32 - 128).abs() <= 1);
            set_opacity(k, 255);
            assert_eq!(opacity(k), 255);
            assert!(!topmost(k));
            perform(HWND::default(), HWND::default(), A::Topmost(k, true));
            assert!(topmost(k));
            perform(HWND::default(), HWND::default(), A::Topmost(k, false));
            assert!(!topmost(k));
            let _ = DestroyWindow(h);
        }
    }
}
