#![windows_subsystem = "windows"]
//! Glassbar: barra superior estilo macOS para Windows 11.
//! Win32 + Direct2D, sin webview. Fondo transparente con "píldoras" flotantes.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as MediaManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties as MediaProps,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlayStatus,
};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{CreateStreamOverRandomAccessStream, RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};

mod basket;
mod bienvenida;
mod actividad;
mod actualizar;
mod eventos;
mod avisos_win;
mod scripts;
mod buscador_ext;
mod widgets_propios;
mod atajos;
mod ocultar;
mod diagnostico;
mod asistentes;
mod pantallas;
mod baritems;
mod bluetooth;
mod brillo;
mod calendar;
mod card;
mod ccenter;
mod desk;
mod deskdata;
mod dock;
mod deskw;
mod deskw2;
mod deskw3;
mod deskw4;
mod deskv;
mod deskv2;
mod deskv3;
mod audioviz;
mod audioout;
mod dnd;
mod faces;
mod fileops;
mod fondo;
mod i18n;
mod i18n_tabla;
mod instalar;
mod live;
mod menus;
mod mision;
mod launchpad;
mod galeria;
mod automatizar;
mod relojes;
mod procesos;
mod husos;
mod net;
mod news;
mod news_img;
mod notes;
mod phone;
mod picker;
mod panelshot;
mod popmenu;
mod popup;
mod search;
mod search_extra;
mod settings;
mod share;
mod profiles;
mod stocks;
mod sys;
mod rapidos;
mod ci;
mod esquinas;
mod altarrastre;
mod disenos;
mod everything;
mod preguntar;
mod marcadores;
mod pestanas;
mod fragmentos;
mod vistazo;
mod bateria;
mod ddc;
mod limpieza;
mod compartir;
mod anotar;
mod puertos;
mod contenedores;
mod cristal;
mod tokens;
mod traducir;
mod letras;
mod textfield;
mod tray;
mod trayhost;
mod weather;
mod wifi;

use popup::ease_out;
use std::collections::HashMap;

/// Contenido de la isla central. Cada modo entra con un fundido y la isla cambia de ancho con un muelle.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode { Idle, Media, Timer, Shelf, Call, Dl, Act, Hud(live::Hud) }

impl Mode {
    fn key(&self) -> u8 {
        match self {
            Mode::Idle => 0, Mode::Media => 1, Mode::Timer => 2, Mode::Shelf => 15, Mode::Call => 38, Mode::Dl => 40, Mode::Act => 48, Mode::Hud(live::Hud::ActFin(_)) => 47, Mode::Hud(live::Hud::Agente(..)) => 49, Mode::Hud(live::Hud::Evento(..)) => 50, Mode::Hud(live::Hud::AvisoWin) => 51,
            Mode::Hud(live::Hud::Copied) => 16, Mode::Hud(live::Hud::Shelf) => 17,
            Mode::Hud(live::Hud::Volume(..)) => 3, Mode::Hud(live::Hud::Bright(_)) => 4,
            Mode::Hud(live::Hud::Power(..)) => 5, Mode::Hud(live::Hud::TimerDone) => 6,
            Mode::Hud(live::Hud::Net(_)) => 7, Mode::Hud(live::Hud::LowBat(_)) => 8,
            Mode::Hud(live::Hud::Caps(_)) => 9, Mode::Hud(live::Hud::Audio) => 10, Mode::Hud(live::Hud::Claude(_)) => 11,
            Mode::Hud(live::Hud::Download) => 12, Mode::Hud(live::Hud::Shot) => 13, Mode::Hud(live::Hud::Usb(_)) => 14,
            Mode::Hud(live::Hud::Mic(_)) => 18, Mode::Hud(live::Hud::Num(_)) => 19, Mode::Hud(live::Hud::Lang) => 20,
            Mode::Hud(live::Hud::Desk(..)) => 21, Mode::Hud(live::Hud::Mem(_)) => 22,
            Mode::Hud(live::Hud::Profile(_)) => 23, Mode::Hud(live::Hud::Present(_)) => 24,
            Mode::Hud(live::Hud::Phone) => 25, Mode::Hud(live::Hud::CamOn) => 26, Mode::Hud(live::Hud::MicOn) => 27,
            Mode::Hud(live::Hud::Full) => 28, Mode::Hud(live::Hud::Saver(_)) => 29, Mode::Hud(live::Hud::Wifi) => 30,
            Mode::Hud(live::Hud::Disk(_)) => 31,
            Mode::Hud(live::Hud::Pomo(..)) => 32, Mode::Hud(live::Hud::Caffeine(_)) => 33, Mode::Hud(live::Hud::Color(_)) => 34, Mode::Hud(live::Hud::Cpu(_)) => 35, Mode::Hud(live::Hud::FileOp(..)) => 36, Mode::Hud(live::Hud::Face(_)) => 37, Mode::Hud(live::Hud::DlStart) => 39,
            Mode::Hud(live::Hud::Bt(..)) => 41, Mode::Hud(live::Hud::Arrange(_)) => 42, Mode::Hud(live::Hud::Stock(_)) => 43, Mode::Hud(live::Hud::Codex(_)) => 45, Mode::Hud(live::Hud::Update) => 44, Mode::Hud(live::Hud::Novedades) => 46, Mode::Hud(live::Hud::Auto) => 52, Mode::Hud(live::Hud::Reloj(_)) => 53, Mode::Hud(live::Hud::Graba) => 54, Mode::Hud(live::Hud::Print(_)) => 55, Mode::Hud(live::Hud::Ci(_)) => 56, Mode::Hud(live::Hud::Traduce(_)) => 57, Mode::Hud(live::Hud::Nota(_)) => 58,
        }
    }
}

/// Curva con un pequeño rebote al final (para los "pop").
fn ease_back(t: f32) -> f32 { let t = t.clamp(0.0, 1.0) - 1.0; 1.0 + 2.70158 * t * t * t + 1.70158 * t * t }

/// Icono, texto y si lleva barra de cada aviso de la isla.
fn hud_parts(h: live::Hud) -> (&'static str, String, bool) {
    use live::Hud::*;
    match h {
        Volume(v, m) => (if m || v <= 0.001 { "\u{E74F}" } else if v < 0.34 { "\u{E993}" } else if v < 0.67 { "\u{E994}" } else { "\u{E995}" }, if m { i18n::t("Silencio").into() } else { i18n::t("Volumen").into() }, true),
        Bright(_) => ("\u{E706}", i18n::t("Brillo").into(), true),
        // Cargando: cuánto falta para llenarse, si Windows lo sabe
        Power(_, ch) => (if ch { "\u{EA93}" } else { "\u{E83F}" }, if ch { match live::charge_eta() { Some(m) => i18n::tf("Lleno en {}", &[&live::hm(m)]), None => i18n::t("Cargando").into() } } else { i18n::t("Con batería").into() }, true),
        DlStart => ("\u{E896}", trunc(&i18n::tf("Descargando {}", &[&live::DL.lock().unwrap().as_ref().map(|d| d.0.clone()).unwrap_or_default()]), 40), false),
        TimerDone => ("\u{EA8F}", i18n::t("Se acabó el tiempo").into(), false),
        Net(true) => ("\u{E701}", i18n::t("Conectado a internet").into(), false),
        Net(false) => ("\u{F384}", i18n::t("Sin conexión").into(), false),
        LowBat(_) => ("\u{E851}", i18n::t("Batería baja").into(), true),
        Caps(on) => ("\u{E765}", if on { i18n::t("Bloq Mayús activado").into() } else { i18n::t("Bloq Mayús desactivado").into() }, false),
        Audio => ("\u{E7F5}", trunc(&live::AUDIO_NAME.lock().unwrap(), 34), false),
        Claude(_) => ("", i18n::t("Uso semanal").into(), true),
        Codex(_) => ("", i18n::t("Uso semanal de Codex").into(), true),
        Download => ("\u{E896}", live::LAST_FILE.lock().unwrap().as_ref().map(|f| trunc(f.0.rsplit('\\').next().unwrap_or(""), 30)).unwrap_or_default(), false),
        Shot => ("\u{E722}", i18n::t("Captura guardada").into(), false),
        Copied => ("\u{E8C8}", i18n::tf("Copiado  {}", &[&*live::CLIP.lock().unwrap()]), false),
        Shelf => ("\u{E8B7}", { let n = live::SHELF.lock().unwrap().len(); if n == 1 { i18n::t("1 archivo en la bandeja").to_string() } else { i18n::tf("{} archivos en la bandeja", &[&n]) } }, false),
        Mic(muted) => (if muted { "\u{F781}" } else { "\u{E720}" }, if muted { i18n::t("Micrófono silenciado").into() } else { i18n::t("Micrófono activado").into() }, false),
        Num(on) => ("\u{E75F}", if on { i18n::t("Bloq Num activado").into() } else { i18n::t("Bloq Num desactivado").into() }, false),
        Lang => ("\u{E8D3}", live::LANG.lock().unwrap().clone(), false),
        Desk(..) => ("\u{E7C4}", trunc(&live::DESK_NAME.lock().unwrap(), 26), false),
        // Sin barra lineal: lleva un anillo radial pequeño a la derecha (ver Mode::Hud)
        Mem(_) => ("\u{E964}", i18n::t("Memoria casi llena").into(), false),
        Cpu(pc) => ("\u{E950}", i18n::tf("Procesador al {} %", &[&pc]), false),
        Face(icons) => (if icons { "\u{E8B7}" } else { "\u{E8A9}" }, if icons { i18n::t("Iconos del escritorio").into() } else { i18n::t("Widgets").into() }, false),
        FileOp(k, ok) => match (k, ok) {
            (0, true) => ("\u{E7B8}", i18n::t("ZIP listo en la bandeja").into(), false),
            (1, true) => ("\u{E91B}", i18n::t("Convertida a PNG").into(), false),
            (2, true) => ("\u{E91B}", i18n::t("Convertida a JPG").into(), false),
            (3, true) => ("\u{E8C8}", i18n::tf("Texto copiado  {}", &[&*live::CLIP.lock().unwrap()]), false),
            (4, true) => ("\u{E91B}", i18n::t("Reducida a la mitad").into(), false),
            (5, true) => ("\u{E8C8}", i18n::tf("SHA-256 copiado  {}", &[&*live::CLIP.lock().unwrap()]), false),
            (6, true) => ("\u{E714}", i18n::t("Vídeo comprimido en la bandeja").into(), false),
            (5, false) => ("\u{E783}", i18n::t("No se pudo leer el archivo").into(), false),
            (7, false) => ("\u{E783}", i18n::t("No se pudo ejecutar la acción").into(), false),
            (0 | 6, false) => ("\u{E783}", i18n::t("No se pudo comprimir").into(), false),
            (3, false) => ("\u{E783}", i18n::t("No se encontró texto").into(), false),
            _ => ("\u{E783}", i18n::t("No se pudo convertir").into(), false),
        },
        Profile(i) => ("\u{E77B}", i18n::tf("Perfil «{}» guardado", &[&i18n::t(profiles::NAMES[(i as usize).min(2)])]), false),
        Phone => { let (app, title) = live::PHONE_NOTE.lock().unwrap().clone(); ("\u{E8EA}", trunc(&if app.is_empty() { title } else { format!("{app} · {title}") }, 38), false) }
        CamOn => ("\u{E722}", i18n::t("La cámara se está usando").into(), false),
        MicOn => ("\u{E720}", i18n::t("El micrófono se está usando").into(), false),
        Graba => ("\u{E7C8}", i18n::t("Se está grabando la pantalla").into(), false),
        Print(true) => ("\u{E749}", trunc(&i18n::tf("Imprimiendo {}", &[&*live::PRINT_DOC.lock().unwrap()]), 40), false),
        Print(false) => ("\u{E749}", i18n::t("Impresión terminada").into(), false),
        Nota(g) => (g, trunc(&live::NOTA.lock().unwrap(), 44), false),
        Traduce(ok) => ("\u{E8C1}", if ok { trunc(&traducir::NOTA.lock().unwrap(), 44) } else { i18n::t("No se pudo traducir").into() }, false),
        Ci(bien) => (if bien { "\u{E73E}" } else { "\u{E783}" }, trunc(&i18n::tf(if bien { "{}: correcto" } else { "{}: ha fallado" }, &[&*ci::NOTA.lock().unwrap()]), 40), false),
        Full => ("\u{EBB5}", i18n::t("Batería cargada").into(), true),
        Saver(on) => ("\u{EBB6}", if on { i18n::t("Ahorro de batería activado").into() } else { i18n::t("Ahorro de batería desactivado").into() }, false),
        Wifi => ("\u{E701}", trunc(&i18n::tf("Conectado a {}", &[&*live::WIFI_NAME.lock().unwrap()]), 34), false),
        Disk(_) => ("\u{EDA2}", i18n::t("Disco casi lleno").into(), true),
        Pomo(focus, m) => (if focus { "\u{E916}" } else { "\u{EC32}" }, if focus { i18n::tf("A concentrarse · {} min", &[&m]) } else { i18n::tf("Descanso · {} min", &[&m]) }, false),
        Caffeine(on) => ("\u{EC32}", if on { match live::caffeine_left() { Some(m) => i18n::tf("Cafeína: despierto {} min", &[&m]), None => i18n::t("Cafeína: el equipo no se dormirá").into() } } else { i18n::t("Cafeína desactivada").into() }, false),
        Color(c) => ("\u{E790}", i18n::tf("{} copiado", &[&format!("#{:06X}", c & 0xFF_FFFF)]), false),
        Present(on) => ("\u{E7F4}", if on { i18n::t("Modo presentación: sin avisos").into() } else { i18n::t("Modo presentación desactivado").into() }, false),
        Usb(on) => { let l = live::USB_LETTER.load(Ordering::Relaxed) as char; ("\u{E88E}", if on { i18n::tf("USB conectado · {}:", &[&l]) } else { i18n::t("USB expulsado").into() }, false) }
        Bt(_, t) => (bluetooth::glyph_of(t), bluetooth::NOTE.lock().unwrap().clone(), false),
        Arrange(0) => ("\u{F0E2}", i18n::t("Widgets ordenados · clic para deshacer").into(), false),
        Arrange(1) => ("\u{E7BA}", i18n::t("No caben todos los widgets: prueba tamaños más pequeños").into(), false),
        Arrange(3) => ("\u{F0E2}", i18n::t("Widgets recolocados · clic para deshacer").into(), false),
        Arrange(4) => ("\u{E74E}", i18n::t("Perfil de widgets guardado").into(), false),
        Arrange(5) => ("\u{F0E2}", i18n::t("Perfil de widgets aplicado · clic para deshacer").into(), false),
        Arrange(_) => ("\u{E7A7}", i18n::t("Orden deshecho").into(), false),
        // Aviso de precio: «SAN.MC sube de 7,20 € · 7,23 €» (▲▼ como en el widget, sin color)
        ActFin(ok) => (if ok { "\u{E73E}" } else { "\u{E783}" }, trunc(&i18n::tf(if ok { "{} terminado" } else { "{} falló" }, &[&actividad::FIN.lock().unwrap().0]), 44), false),
        Agente(ia, permiso) => {
            let n = ["Claude", "Codex", "Gemini", "OpenCode"][(ia as usize).min(3)];
            (if permiso { "\u{E72E}" } else { "\u{E73E}" }, trunc(&i18n::tf(if permiso { "{} necesita tu permiso" } else { "{} ha terminado" }, &[&n]), 44), false)
        }
        AvisoWin => { let (app, t) = avisos_win::AVISO.lock().unwrap().clone(); ("\u{EA8F}", trunc(&if app.is_empty() { t } else { format!("{app} · {t}") }, 46), false) }
        Evento(ya, unir) => {
            let t = eventos::AVISO.lock().unwrap().as_ref().map(|e| e.titulo.clone()).unwrap_or_default();
            let base = if ya { i18n::tf("{} empieza ahora", &[&trunc(&t, 26)]) } else { i18n::tf("{} en 5 min", &[&trunc(&t, 28)]) };
            ("\u{E787}", trunc(&if unir { format!("{base} · {}", i18n::t("Unirse")) } else { base }, 46), false)
        }
        Novedades => ("\u{E789}", trunc(&i18n::tf("Glassbar {} · clic para ver las novedades", &[&env!("CARGO_PKG_VERSION")]), 44), false),
        Update => ("\u{E896}", trunc(&i18n::tf("Glassbar {} disponible · clic para ver", &[&actualizar::nueva().unwrap_or_default()]), 44), false),
        Auto => ("\u{E945}", trunc(&automatizar::AVISO.lock().unwrap(), 46), false),
        Reloj(c) => (if c == 1 { "\u{E916}" } else { "\u{EA8F}" }, trunc(&relojes::AVISO.lock().unwrap(), 46), false),
        Stock(up) => (if up { "\u{E70E}" } else { "\u{E70D}" }, trunc(&stocks::ALERT_NOTE.lock().unwrap(), 44), false),
    }
}

/// ¿Está abierta la app de escritorio de Claude? (lo comprueba el hilo de uso)
static CLAUDE_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Acciones de menú que resuelve la propia barra.
pub const BAR_DESKTOP: u32 = 1;
pub const BAR_WEATHER_NOW: u32 = 2;
pub const BAR_QUIT: u32 = 3;
pub const BAR_PREV: u32 = 4;
pub const BAR_TOGGLE: u32 = 5;
pub const BAR_NEXT: u32 = 6;
pub const BAR_PLAYER: u32 = 7;
pub const BAR_WIDGETS: u32 = 8;
/// Del 400 en adelante (uno por widget): poner o quitar cada widget del escritorio.
pub const BAR_WIDGET0: u32 = 400;
/// Modo del texto de los widgets (auto, oscuro, claro): 40..42
pub const BAR_INK0: u32 = 40;
/// Idioma (automático, español, inglés y los de archivo, ver i18n::OTROS): 50..57
pub const BAR_LANG0: u32 = 50;
/// Color de acento: 60..67; tema: exportar 70, importar 71; perfiles 80..82, su carpeta 84; presentación 85
pub const BAR_ACCENT0: u32 = 60;
pub const BAR_THEME_EXPORT: u32 = 70;
pub const BAR_THEME_IMPORT: u32 = 71;
pub const BAR_CONFIG_EXPORT: u32 = 72;
pub const BAR_CONFIG_IMPORT: u32 = 73;
pub const BAR_SIMPLE: u32 = 74;
pub const BAR_NO_ANIM: u32 = 75;

/// Modo simple: activado mientras quede apuntado lo que había antes (para devolverlo al quitarlo).
pub fn modo_simple() -> bool { sys::config_value("modo_simple").is_some() }

fn alternar_modo_simple() {
    if let Some(antes) = sys::config_value("modo_simple") {
        sys::remove_config_value("modo_simple");
        let (w, d) = antes.split_once(',').unwrap_or(("1", "1"));
        if w == "1" && !desk::enabled() { desk::toggle(); }
        if d == "1" { dock::set(dock::Set::On(true)); }
    } else {
        let (w, d) = (desk::enabled(), dock::opts().on);
        sys::set_config_value("modo_simple", &format!("{},{}", w as u8, d as u8));
        if w { desk::toggle(); }
        if d { dock::set(dock::Set::On(false)); }
    }
}
pub const BAR_PROFILE0: u32 = 80;
pub const BAR_PROFILES_DIR: u32 = 84;
pub const BAR_PRESENT: u32 = 85;
pub const BAR_CAFFEINE: u32 = 88;
pub const BAR_PICKER: u32 = 89;
pub const BAR_POMODORO: u32 = 90;
pub const BAR_CARD_CLICK: u32 = 91;
pub const BAR_CARD_HOVER: u32 = 92;
pub const BAR_CARD_GLANCE: u32 = 93;
pub const BAR_SOLID: u32 = 94;
pub const BAR_NOTE: u32 = 95;
pub const BAR_FACE: u32 = 96;
pub const BAR_FACE_DBL: u32 = 97;
/// Ordenar los widgets en la rejilla y deshacer el último orden
pub const BAR_ARRANGE: u32 = 98;
pub const BAR_ARRANGE_UNDO: u32 = 99;
/// Ocultar la barra automáticamente (sí/no)
pub const BAR_AUTOHIDE: u32 = 100;
/// Galería de widgets
pub const BAR_GALLERY: u32 = 101;
/// Captura anotada (elegir zona, marcar, copiar/guardar/fijar)
pub const BAR_ANOTAR: u32 = 102;
/// Perfiles de widgets: vista previa del perfil i (300 + i) y «Guardar disposición actual como perfil…»
pub const BAR_WPROFILE0: u32 = 300;
pub const BAR_ENERGIA0: u32 = 420;
pub const BAR_ENFOQUE0: u32 = 450;
/// Perfil del enfoque: ninguno y los tres perfiles (455..459).
pub const BAR_ENFOQUE_PERFIL0: u32 = 455;
pub const BAR_FUENTE0: u32 = 460;
pub const BAR_LUZ: u32 = 425;
pub const BAR_AVISO80: u32 = 426;
pub const BAR_VPN0: u32 = 430;
pub const BAR_WPROFILE_SAVE: u32 = 299;
/// Posición: arriba 86, abajo 87
pub const BAR_POS_TOP: u32 = 86;
pub const BAR_POS_BOTTOM: u32 = 87;
static WEATHER_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Última ventana activa que no es la barra: destino de los menús y atajos.
static LAST_FG: AtomicIsize = AtomicIsize::new(0);

// ---------------------------------------------------------------- constantes
const BAR_H: f32 = 40.0; // alto en DIP (medido en la referencia a 1920 px)
const PILL_H: f32 = 30.0;
const WM_APPBAR: u32 = WM_USER + 1;
const WM_MEDIA: u32 = WM_USER + 2;
const WM_WEATHER: u32 = WM_USER + 3;
const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
const TIMER_KEEP: usize = 3;
const TIMER_FOCUS: usize = 4;
const TIMER_COLLAPSE: usize = 6;
/// Fotograma de animación (solo mientras algo se mueve)
const TIMER_FX: usize = 7;
/// Cuenta atrás del temporizador
const TIMER_COUNT: usize = 8;
/// Fin de un aviso de la isla
const TIMER_HUD: usize = 9;
/// Ratón quieto sobre la isla: abre la tarjeta (si está activado).
const TIMER_CARD_HOVER: usize = 14;
const WM_CARDTEST: u32 = WM_USER + 97;
const WM_FACETEST: u32 = WM_USER + 98;
/// Progreso de la canción (isla desplegada)
const TIMER_PROG: usize = 10;
/// Nueva petición del hueco tras volver de suspensión
const TIMER_RESERVE: usize = 11;
/// Vigilancia del hueco de la barra y de ventanas maximizadas que la tapen.
const TIMER_GUARD: usize = 12;
static FOCUS_TARGET: AtomicIsize = AtomicIsize::new(0);
static KEEP_LEFT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// La ventana activa está maximizada en el monitor de la barra.
static MAXED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// ¿Barra sólida con ventanas maximizadas? (config «barra_solida», por defecto sí)
static SOLID: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);
pub(crate) fn solid_bar() -> bool {
    match SOLID.load(Ordering::Relaxed) {
        2 => { let on = !sys::config_value("barra_solida").is_some_and(|v| v.eq_ignore_ascii_case("no")); SOLID.store(on as u8, Ordering::Relaxed); on }
        v => v == 1,
    }
}

fn toggle_solid_bar() {
    let on = !solid_bar();
    SOLID.store(on as u8, Ordering::Relaxed);
    sys::set_config_value("barra_solida", if on { "si" } else { "no" });
    unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
}

/// Ocultar la barra automáticamente: cambia en todas las barras (con o sin hueco reservado).
fn toggle_autohide() {
    ocultar::set(!ocultar::activo());
    for h in todas_las_barras() { ocultar::arrancar(h); con_gfx(h, || reserve(h)); }
}

/// Mira si la ventana activa está maximizada en el monitor de la barra; si cambia, repinta.
fn check_maxed(bar: HWND) {
    let m = unsafe {
        let fg = GetForegroundWindow();
        !fg.0.is_null() && sys::window_pid(fg) != std::process::id() && IsZoomed(fg).as_bool() && !fullscreen()
            && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST)
    };
    if MAXED.swap(m, Ordering::Relaxed) != m { unsafe { let _ = InvalidateRect(Some(bar), None, false); } }
}
/// ¿Hay una app a pantalla completa? (juego, vídeo, F11). Entonces no se lee nada de otras apps ni de la pantalla.
pub fn fullscreen() -> bool { FULLSCREEN.load(Ordering::Relaxed) }
/// Fondo claro detrás de la barra: texto e iconos oscuros (lo decide `bar_ink_thread`).
static BAR_LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Identidad de un lienzo para las cachés ligadas a él. Guarda una referencia: mientras la tenga, el lienzo
/// viejo no se libera y uno nuevo no puede caer en su misma dirección (comparar solo la dirección fallaba:
/// tras recrearse, pinceles e imágenes del viejo hacían fallar cada fotograma y la barra salía vacía).
#[derive(Default)]
pub struct RtKey(Option<windows::core::IUnknown>);
impl RtKey {
    /// ¿Es un lienzo distinto del último visto? (y lo recuerda)
    pub fn fresh(&mut self, rt: &impl windows::core::Interface) -> bool {
        let u = rt.cast::<windows::core::IUnknown>().ok();
        if self.0 == u { return false; }
        self.0 = u;
        true
    }
}
/// Deja en graficos.log por qué falló un fotograma (como mucho una línea por minuto).
fn log_draw_fail(where_: &str, e: &windows::core::Error) {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut l = LAST.lock().unwrap();
    if l.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return; }
    *l = Some(Instant::now());
    use std::io::Write;
    let t = unsafe { GetLocalTime() };
    let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} {}: {:?}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, where_, e);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sys::config_dir() + "\\graficos.log") { let _ = f.write_all(line.as_bytes()); }
}
thread_local! { static BAR_INK: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) }; }

/// Vigía: cada 2 s comprueba que la interfaz de Glassbar responde. Si tarda más de un segundo, apunta en
/// crash.log cuánto estuvo parada (para saber, si algo se congela, si fue Glassbar o no).
fn hang_watch() {
    std::thread::spawn(|| {
        let mut stuck_since: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(2000));
            let bar = bar_hwnd();
            if bar.0.is_null() { continue; }
            let t0 = Instant::now();
            let mut r = 0usize;
            let ok = unsafe { SendMessageTimeoutW(bar, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 1000, Some(&mut r)) }.0 != 0;
            match (ok, stuck_since) {
                (false, None) => stuck_since = Some(t0),
                (true, Some(s)) => {
                    let secs = s.elapsed().as_secs_f32();
                    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
                    let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} interfaz parada {:.1} s{}\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, secs, if fullscreen() { " (con una app a pantalla completa)" } else { "" });
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sys::config_dir() + "\\bloqueos.log") { let _ = f.write_all(line.as_bytes()); }
                    stuck_since = None;
                }
                _ => {}
            }
        }
    });
}

/// Mira cada 3 s el fondo justo debajo de la barra (solo donde se ve el escritorio, no ventanas) y
/// decide la tinta, con histéresis. Con el modo fijo del menú, la tinta es la elegida.
fn bar_ink_thread() {
    std::thread::spawn(|| loop {
        // A pantalla completa la barra no se ve: no se captura la pantalla (estorbaría al juego o al vídeo)
        if fullscreen() { std::thread::sleep(Duration::from_millis(1500)); continue; }
        let want = match desk::ink_mode() {
            1 => Some(true),
            2 => Some(false),
            _ => bar_backdrop_luma().map(|l| if BAR_LIGHT.load(Ordering::Relaxed) { l > 0.50 } else { l > 0.62 }),
        };
        if let Some(w) = want {
            if BAR_LIGHT.swap(w, Ordering::Relaxed) != w { unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }
        }
        std::thread::sleep(Duration::from_millis(if desk::ink_mode() == 0 { 3000 } else { 700 }));
    });
}

/// Luminosidad media de una franja bajo la barra, contando solo los puntos donde asoma el escritorio.
fn bar_backdrop_luma() -> Option<f32> {
    unsafe {
        let bar = bar_hwnd();
        if bar.0.is_null() { return None; }
        let s = scale_of(bar);
        let pm = pantallas::barra();
        let (x0, sw) = (pm.rc.left, pm.ancho());
        let hh = (10.0 * s) as i32;
        // La franja de fondo junto a la barra: debajo si va arriba, encima si va abajo
        let y = if bar_bottom() { pm.rc.bottom - ((BAR_H + 4.0) * s) as i32 - hh } else { pm.rc.top + ((BAR_H + 4.0) * s) as i32 };
        // Al volver de suspensión la pantalla puede no tener aún tamaño ni escala: no se mide
        if sw < 96 || hh < 4 || s <= 0.0 { return None; }
        let sdc = GetDC(None);
        let mdc = CreateCompatibleDC(Some(sdc));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: sw, biHeight: -hh, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut out = None;
        if let Ok(dib) = CreateDIBSection(Some(mdc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mdc, dib.into());
            if BitBlt(mdc, 0, 0, sw, hh, Some(sdc), x0, y, SRCCOPY).is_ok() && !bits.is_null() {
                let px = std::slice::from_raw_parts(bits as *const u8, (sw * hh * 4) as usize);
                let (mut sum, mut n) = (0.0f32, 0u32);
                for i in 0..48 {
                    if px.is_empty() { break; }
                    let x = sw * (2 * i + 1) / 96;
                    // ¿Es escritorio (fondo o un widget) lo que hay ahí, o una ventana?
                    let wnd = WindowFromPoint(POINT { x: x0 + x, y: y + hh / 2 });
                    let mut cls = [0u16; 32];
                    let n_ = GetClassNameW(wnd, &mut cls) as usize;
                    let c = String::from_utf16_lossy(&cls[..n_]);
                    if !["Progman", "WorkerW", "SHELLDLL_DefView", "SysListView32", "GlassbarDesk"].contains(&c.as_str()) { continue; }
                    for yy in [1, hh / 2, hh - 2] {
                        let k = ((yy * sw + x) * 4) as usize;
                        if k + 2 >= px.len() { continue; }
                        sum += (0.2126 * px[k + 2] as f32 + 0.7152 * px[k + 1] as f32 + 0.0722 * px[k] as f32) / 255.0;
                        n += 1;
                    }
                }
                // Con menos de un tercio de escritorio a la vista no se cambia nada
                if n >= 48 { out = Some(sum / n as f32); }
            }
            SelectObject(mdc, old);
            let _ = DeleteObject(dib.into());
        }
        let _ = DeleteDC(mdc);
        ReleaseDC(None, sdc);
        out
    }
}
const WM_MOUSELEAVE: u32 = 0x02A3;
const ART_PX: u32 = 96;
const FONT: PCWSTR = w!("Segoe UI Variable Display");
const ICONS: PCWSTR = w!("Segoe Fluent Icons");

static BAR_HWND: AtomicIsize = AtomicIsize::new(0);
static MEDIA: Mutex<Option<MediaInfo>> = Mutex::new(None);
static ART: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);
static WEATHER: Mutex<Option<Weather>> = Mutex::new(None);
static CMD_TX: OnceLock<Sender<Cmd>> = OnceLock::new();
/// Línea de tiempo de la canción: (posición, duración, cuándo se midió), en unidades de 100 ns.
static TIMELINE: Mutex<Option<(i64, i64, i64)>> = Mutex::new(None);
/// ¿El reproductor dice que deja saltar a otro punto de la canción?
static CAN_SEEK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Canción en la que un salto falló (ahí ya no se ofrecen).
static SEEK_BAD_FOR: Mutex<String> = Mutex::new(String::new());

/// Hora del sistema en unidades de 100 ns (la misma escala que la línea de tiempo).
fn filetime_now() -> i64 { unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 } }

/// Salta a `secs` de la canción y lo refleja al momento en la línea de tiempo (sin esperar al reproductor).
fn seek_to(secs: f32) {
    let t = (secs.max(0.0) * 1e7) as i64;
    if let Some(tl) = TIMELINE.lock().unwrap().as_mut() { *tl = (t.min(tl.1), tl.1, filetime_now()); }
    media(Cmd::Seek(t));
}

/// Progreso 0..1 de la canción, avanzando solo mientras suena.
fn media_progress(playing: bool) -> Option<f32> {
    let (pos, end, upd) = (*TIMELINE.lock().unwrap())?;
    if end <= 0 { return None; }
    let now = unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 };
    let p = if playing && upd > 0 { pos + (now - upd).max(0) } else { pos };
    Some((p as f64 / end as f64).clamp(0.0, 1.0) as f32)
}

#[derive(Clone, PartialEq)]
struct MediaInfo { title: String, artist: String, playing: bool, art_ver: u64, app: String, can_prev: bool, can_next: bool, album: String }

#[derive(Clone, Copy, PartialEq)]
struct Weather { temp: f32, is_day: bool, code: i32 }

#[derive(Clone, Copy)]
enum Cmd { Toggle, Next, Prev, Seek(i64) }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Act {
    // Abren un menú nativo
    AppMenu, Battery, User,
    // Abren un panel propio
    Logo, Weather, Tray, Wifi, Bluetooth, Clock,
    // Acción directa
    Desktop, OpenPlayer, OpenYtm, Prev, Toggle, Next, Island, Claude, Codex, Gemini, OpenCode, Search, TimerStop, HudDismiss, TimerOpen, ShelfOpen(u8), Script(u8), ShelfClear, ShelfShare, Caffeine, ShelfCard, Glance, CallMic, CallOpen, DlOpen, NetUse, SysUse, Teclado, Escritorios, Energia, Luz, Vpn, Suena, Ci,
}

impl Act {
    fn is_menu(self) -> bool { matches!(self, Act::AppMenu | Act::Battery | Act::User | Act::Energia | Act::Luz | Act::Vpn) }
    fn is_panel(self) -> bool { matches!(self, Act::Logo | Act::Weather | Act::Tray | Act::Wifi | Act::Bluetooth | Act::Clock) }
    /// Menús y paneles se abren al pulsar (como en macOS); el resto, al soltar.
    fn on_press(self) -> bool { self.is_menu() || self.is_panel() || matches!(self, Act::Script(_)) }
    /// Botones dentro de la isla: su resaltado es un círculo pequeño, no una píldora de la barra.
    fn in_island(self) -> bool { matches!(self, Act::Island | Act::OpenPlayer | Act::OpenYtm | Act::HudDismiss | Act::TimerOpen | Act::ShelfCard | Act::CallOpen | Act::CallMic) }
    /// Elementos fijos de la barra a los lados de la isla (lo que la isla no puede pisar).
    fn on_bar(self) -> bool {
        matches!(self, Act::Script(_) | Act::Logo | Act::AppMenu | Act::Clock | Act::User | Act::Weather | Act::Desktop | Act::Bluetooth | Act::Wifi | Act::Battery | Act::Tray | Act::Search | Act::Claude | Act::Codex | Act::Gemini | Act::OpenCode | Act::Caffeine | Act::NetUse | Act::SysUse | Act::Teclado | Act::Escritorios | Act::Suena | Act::Ci)
    }
    /// El asistente de IA de este botón de la barra.
    fn ia(self) -> Option<asistentes::Ia> {
        use asistentes::Ia;
        match self { Act::Claude => Some(Ia::Claude), Act::Codex => Some(Ia::Codex), Act::Gemini => Some(Ia::Gemini), Act::OpenCode => Some(Ia::OpenCode), _ => None }
    }
}

/// Claves de aparición (el icono y su texto) de cada asistente.
fn ia_claves(ia: asistentes::Ia) -> (&'static str, &'static str) {
    use asistentes::Ia;
    match ia { Ia::Claude => ("ia_claude", "usage"), Ia::Codex => ("ia_codex", "txt_codex"), Ia::Gemini => ("ia_gemini", "txt_gemini"), Ia::OpenCode => ("ia_opencode", "txt_opencode") }
}

/// Ancho máximo de la isla (centrada en una barra de ancho `w`) sin pisar los elementos de los lados
/// (`sides`: izquierda y derecha de cada uno) con `margin` de aire. Nunca menos de 170 (el de un aviso).
fn island_room(w: f32, sides: &[(f32, f32)], margin: f32) -> f32 {
    let cx = w / 2.0;
    let mut half = cx;
    for &(l, r) in sides {
        if r <= cx { half = half.min(cx - r - margin); } else if l >= cx { half = half.min(l - cx - margin); }
    }
    (half * 2.0).max(170.0)
}

/// Reparte `avail` entre el título (ancho natural `tw`) y el artista (`aw`, 0 = sin artista), separados
/// 8 DIP. Devuelve el ancho máximo de cada uno; 0 para el artista = no cabe y se quita. El título manda: el
/// artista se queda como mucho con el 40 % y, si le tocan menos de 40 DIP, desaparece.
fn text_budget(avail: f32, tw: f32, aw: f32) -> (f32, f32) {
    let avail = avail.max(0.0);
    if aw <= 0.0 { return (tw.min(avail), 0.0); }
    if tw + 8.0 + aw <= avail { return (tw, aw); }
    let a = (avail * 0.4).min(aw).max(avail - 8.0 - tw);
    if a < 40.0 { return (tw.min(avail), 0.0); }
    let a = a.min(aw);
    ((avail - 8.0 - a).min(tw), a)
}

// ---------------------------------------------------------------- estado de dibujo
struct Fonts { app: IDWriteTextFormat, small: IDWriteTextFormat, mid: IDWriteTextFormat, bold: IDWriteTextFormat, title: IDWriteTextFormat, icon: IDWriteTextFormat, icon_s: IDWriteTextFormat }

struct Gfx {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: Option<ID2D1HwndRenderTarget>,
    f: Fonts,
    app_name: String,
    user: String,
    hits: Vec<(D2D_RECT_F, Act)>,
    hover: Option<Act>,
    /// Menú desplegado ahora mismo (su título se queda resaltado).
    open: Option<Act>,
    avatar_px: Option<Vec<u8>>,
    avatar_path: Option<String>,
    /// Uso semanal de Claude (porcentaje, reinicio), leído de la línea de estado.
    usage: Option<(f32, u64)>,
    /// Trazado del logotipo de Claude (se crea una vez).
    claude_geo: Option<ID2D1PathGeometry>,
    /// Logotipos de los demás asistentes (se crean al verse por primera vez).
    logos: HashMap<asistentes::Ia, Vec<asistentes::Pieza>>,
    // Isla reactiva: ancho actual (animado) y objetivo, si el ratón está encima y hasta cuándo se
    // queda desplegada tras un cambio de canción
    isl_w: f32,
    isl_target: f32,
    isl_hover: bool,
    isl_rect: D2D_RECT_F,
    expand_until: Option<Instant>,
    track_key: String,
    avatar: Option<ID2D1Bitmap>,
    art: Option<(u64, ID2D1Bitmap)>,
    meter: Option<IAudioMeterInformation>,
    eq: [f32; 5],
    eq_rect: Option<D2D_RECT_F>,
    wcache: RefCell<Caches>,
    t0: Instant,
    // ---- animación
    last_frame: Instant,
    /// Intensidad actual del resaltado de cada botón (se acerca a su objetivo con suavidad)
    hl: HashMap<Act, f32>,
    pressed: Option<Act>,
    /// Cuándo apareció cada elemento opcional (tiempo, uso de Claude…): entra con fundido
    born: HashMap<&'static str, Instant>,
    app_prev: String,
    app_at: Instant,
    isl_mode: Mode,
    isl_prev: Option<Mode>,
    isl_mode_at: Instant,
    last_hud: Option<live::Hud>,
    hud_val: f32,
    count_on: bool,
    eq_visible: bool,
    last_ac: Option<bool>,
    isl_v: f32,
    tray_rot: f32,
    shelf_bmps: (u64, Vec<Option<ID2D1Bitmap>>),
    hud_bmp: Option<(u64, ID2D1Bitmap)>,
    /// Ya se avisó de batería llena / disco lleno; último estado del ahorro de batería
    full_warned: bool, disk_warned: bool, saver: Option<bool>,
    usage_disp: f32,
    low_warned: u8,
    art_tint: [f32; 3],
    tint_now: [f32; 3],
    art_at: Instant,
    desk_x: f32,
    round_cap: Option<ID2D1StrokeStyle>,
    /// Atenuado de una barra que no es la activa (1 = normal)
    dim_k: f32,
    glide: (D2D_RECT_F, f32),
    clock_roll: Roll,
    /// Barra sólida (0..1, animada) cuando hay una ventana maximizada.
    solid_k: f32,
    /// Deslizar en horizontal sobre la isla: acumulado, último movimiento y empujón visual (dirección, cuándo).
    swipe: (i32, Instant, Instant),
    nudge: (f32, Instant),
    timer_roll: std::cell::RefCell<Roll>,
    temp_roll: Roll,
    morph: HashMap<Act, Morph>,
    play_state: (bool, Instant),
}

/// Texto que "rueda" al cambiar (reloj, temperatura): lo que cambia sube y se va, lo nuevo entra desde abajo.
#[derive(Default)]
struct Roll { prev: String, cur: String, at: Option<Instant> }

impl Roll {
    /// Dibuja `text` en x. Devuelve true mientras anima.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, p: &Painter, rt: &ID2D1RenderTarget, base: &Matrix3x2, f: &IDWriteTextFormat, text: &str, x: f32, top: f32, bottom: f32, b: &ID2D1Brush, sh: Option<&ID2D1Brush>) -> bool {
        if self.cur.is_empty() { self.cur = text.to_string(); self.prev = text.to_string(); }
        if self.cur != text { self.prev = std::mem::replace(&mut self.cur, text.to_string()); self.at = Some(Instant::now()); }
        let roll = self.at.map(|t| ease_out(t.elapsed().as_secs_f32() / 0.42)).unwrap_or(1.0);
        if roll >= 1.0 || self.prev == text { p.text(f, text, x, b, sh); return false; }
        // Parte común del principio: fija; el resto rueda
        let common = text.char_indices().zip(self.prev.chars()).take_while(|((_, a), c)| a == c).last().map(|((i, c), _)| i + c.len_utf8()).unwrap_or(0);
        let (head, new_tail) = text.split_at(common);
        let old_tail = self.prev.get(common..).unwrap_or("");
        let hx = x + p.width(f, head);
        unsafe {
            if !head.is_empty() { p.text(f, head, x, b, sh); }
            rt.PushAxisAlignedClip(&rect(hx - 1.0, top - 2.0, hx + p.width(f, new_tail).max(p.width(f, old_tail)) + 2.0, bottom + 2.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // El salto va con el tamaño de la letra (14 DIP en la barra): con cifras grandes no se pisan
            // (con movimiento reducido, solo el fundido cruzado en su sitio)
            let lift = if deskv3::reduced() { 0.0 } else { f.GetFontSize() * 1.15 };
            rt.SetTransform(&Matrix3x2 { M32: base.M32 - lift * roll, ..*base });
            popup::push_alpha(rt, 1.0 - roll);
            p.text(f, old_tail, hx, b, None);
            rt.PopLayer();
            rt.SetTransform(&Matrix3x2 { M32: base.M32 + lift * (1.0 - roll), ..*base });
            popup::push_alpha(rt, roll);
            p.text(f, new_tail, hx, b, None);
            rt.PopLayer();
            rt.SetTransform(base);
            rt.PopAxisAlignedClip();
        }
        true
    }
}

/// Glifo de icono que se funde con el anterior cuando cambia (batería que sube, señal Wi-Fi…).
struct Morph { prev: String, cur: String, at: Instant }

/// Color dominante de una carátula (BGRA premultiplicado), avivado para que luzca sobre negro.
/// Si es casi gris, blanco.
fn art_tint(px: &[u8]) -> [f32; 3] {
    let (mut r, mut g, mut b, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for c in px.chunks_exact(4).step_by(3) {
        let (bb, gg, rr) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
        let mx = rr.max(gg).max(bb);
        let mn = rr.min(gg).min(bb);
        // Pesan más los píxeles saturados y no demasiado oscuros
        let w = (mx - mn) * mx + 0.01;
        r += rr * w; g += gg * w; b += bb * w; wsum += w;
    }
    if wsum <= 0.0 { return [1.0; 3]; }
    let (r, g, b) = (r / wsum, g / wsum, b / wsum);
    let mx = r.max(g).max(b).max(0.001);
    let sat = (mx - r.min(g).min(b)) / mx;
    if sat < 0.18 { return [1.0; 3]; }
    // Brillo al máximo y un toque de blanco para que no quede chillón
    let (r, g, b) = (r / mx, g / mx, b / mx);
    [0.8 * r + 0.2, 0.8 * g + 0.2, 0.8 * b + 0.2]
}

thread_local! { static GFX: RefCell<Option<Gfx>> = const { RefCell::new(None) }; }

fn bar_hwnd() -> HWND { HWND(BAR_HWND.load(Ordering::Relaxed) as *mut _) }
/// Repinta la barra (tras cambiar qué enseña o cómo).
pub fn repaint_bar() { unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }
/// Todas las barras (una por pantalla), p. ej. al cambiar una opción que se ve en todas
pub fn repaint_bars() { for b in todas_las_barras() { unsafe { let _ = InvalidateRect(Some(b), None, false); } } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rrect(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn scale_of(hwnd: HWND) -> f32 { unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 } }
fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…" }
}

/// Letras para la interfaz: (nombre en Configuración, familia). La primera es la de siempre.
pub const TIPOGRAFIAS: [(&str, &str); 4] = [
    ("Del sistema", "Segoe UI Variable Display"), ("Segoe UI", "Segoe UI"), ("Bahnschrift", "Bahnschrift"), ("Cascadia", "Cascadia Mono"),
];
/// Familia elegida en Configuración (`tipografia` en config.ini; vale cualquier nombre instalado), o None.
pub fn tipografia_elegida() -> Option<String> {
    static T: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    T.get_or_init(|| sys::config_value("tipografia").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())).clone()
}
/// Familia de la interfaz: la elegida o Segoe UI Variable Display.
pub fn tipografia() -> HSTRING { HSTRING::from(tipografia_elegida().as_deref().unwrap_or(TIPOGRAFIAS[0].1)) }
/// Cuál de las de la lista está puesta (None: un nombre propio escrito en config.ini).
pub fn tipografia_idx() -> Option<usize> {
    match tipografia_elegida() { None => Some(0), Some(n) => TIPOGRAFIAS.iter().position(|t| t.1.eq_ignore_ascii_case(&n)) }
}
/// Cambia la letra: los formatos se crean al arrancar, así que Glassbar se reinicia.
pub fn set_tipografia(i: usize) {
    if i == 0 { sys::remove_config_value("tipografia") } else if let Some(t) = TIPOGRAFIAS.get(i) { sys::set_config_value("tipografia", t.1) }
    profiles::relaunch();
}

fn make_format(dw: &IDWriteFactory, family: PCWSTR, size: f32, weight: DWRITE_FONT_WEIGHT) -> IDWriteTextFormat {
    unsafe {
        // La letra general de la interfaz se cambia por la elegida (los iconos y demás familias, no)
        let elegida = (family.as_wide() == FONT.as_wide()).then(tipografia);
        let family = elegida.as_ref().map_or(family, |h| PCWSTR(h.as_ptr()));
        let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es-ES")).expect("formato");
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        f
    }
}

// ---------------------------------------------------------------- posición (arriba o abajo)
/// ¿La barra va abajo? (`posicion = abajo` en config.ini; se lee una vez al arrancar)
pub fn bar_bottom() -> bool {
    static B: OnceLock<bool> = OnceLock::new();
    *B.get_or_init(|| sys::config_value("posicion").is_some_and(|v| v.eq_ignore_ascii_case("abajo")))
}

/// Dónde se abre un panel de alto `hpx`: bajo la barra si va arriba, encima si va abajo.
pub fn panel_y(hpx: i32, s: f32) -> i32 {
    let gap = ((BAR_H + 4.0) * s) as i32;
    let pm = pantallas::barra();
    if bar_bottom() { pm.rc.bottom - gap - hpx } else { pm.rc.top + gap }
}

/// Con la barra abajo, la barra de tareas de Windows (en ocultación automática) saldría encima al tocar
/// el borde: se esconde mientras Glassbar está abajo y vuelve al cerrar Glassbar o al subirla.
pub fn windows_taskbar(show: bool) {
    if let Some(h) = trayhost::explorer_tray() {
        unsafe { let _ = ShowWindow(h, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }); }
    }
}

/// Cambia la posición (menú): se guarda y Glassbar se reinicia para colocarlo todo de nuevo.
pub fn set_bar_bottom(bottom: bool) {
    if bottom == bar_bottom() { return; }
    card::close(card::Why::BarMoved);
    sys::set_config_value("posicion", if bottom { "abajo" } else { "arriba" });
    if !bottom { windows_taskbar(true); }
    profiles::relaunch();
}

// ---------------------------------------------------------------- AppBar
/// Todas las peticiones del hueco de la barra van DIRECTAS al Explorador (ver `trayhost::direct`).
fn appbar(msg: u32, abd: &mut APPBARDATA) -> usize {
    trayhost::direct(|| unsafe { SHAppBarMessage(msg, abd) })
}

fn position_appbar(hwnd: HWND) {
    unsafe {
        let h = (BAR_H * scale_of(hwnd)).round() as i32;
        // Pantalla de prueba (MACBAR_PANTALLA_PRUEBA): sin pedir hueco a Windows
        let pm = pantallas::de_ventana(hwnd);
        if pm.es_prueba() {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), pm.rc.left, pm.rc.top, pm.ancho(), h, SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, false);
            return;
        }
        let bottom = bar_bottom();
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uEdge: if bottom { ABE_BOTTOM } else { ABE_TOP }, ..Default::default() };
        if ocultar::activo() {
            // Se oculta sola: sin hueco reservado, pegada a su borde con lo que lleve escondido
            appbar(ABM_REMOVE, &mut abd);
            if bottom { windows_taskbar(false); }
            ocultar::colocar(hwnd, h, true);
        } else {
            // En su pantalla (la principal, o la elegida si está conectada)
            abd.rc = pantallas::de_ventana(hwnd).rc;
            appbar(ABM_QUERYPOS, &mut abd);
            if bottom { abd.rc.top = abd.rc.bottom - h; } else { abd.rc.bottom = abd.rc.top + h; }
            appbar(ABM_SETPOS, &mut abd);
            if bottom { abd.rc.top = abd.rc.bottom - h; windows_taskbar(false); }
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), abd.rc.left, abd.rc.top, abd.rc.right - abd.rc.left, h, SWP_NOACTIVATE);
        }
        // El lienzo se recrea solo si cambió el tamaño o el DPI. Antes se rehacía siempre, y esto corre con
        // cada WM_SETTINGCHANGE (cambiar el tema, el fondo, el área de trabajo…): la barra repintaba desde
        // cero y volvía a subir carátula y avatar sin necesidad
        let s = scale_of(hwnd);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let (cw, ch) = ((rc.right - rc.left) as u32, (rc.bottom - rc.top) as u32);
        GFX.with(|g| {
            if let Some(g) = g.borrow_mut().as_mut() {
                let same = g.target.as_ref().is_some_and(|t| {
                    let ps = t.GetPixelSize();
                    let (mut dx, mut dy) = (0.0f32, 0.0f32);
                    t.GetDpi(&mut dx, &mut dy);
                    ps.width == cw && ps.height == ch && (dx - 96.0 * s).abs() < 0.01
                });
                if !same {
                    g.target = None; // se recrea con el tamaño y DPI nuevos
                    g.art = None; g.avatar = None;
                }
            }
        });
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Vuelve a pedir a Windows el hueco de la barra (tras suspender, reiniciarse el Explorador o
/// cambiar de pantalla Windows puede olvidarlo y las ventanas maximizadas la tapan).
fn reserve(hwnd: HWND) {
    unsafe {
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
        appbar(ABM_REMOVE, &mut abd);
        appbar(ABM_NEW, &mut abd);
    }
    position_appbar(hwnd);
    fix_maximized(hwnd);
}

/// Ventanas maximizadas que se quedaron tapando la barra (Windows recupera el hueco pero no siempre
/// recoloca las que ya estaban maximizadas): se encajan de nuevo en el área de trabajo, sin desmaximizar.
/// Devuelve cuántas se arreglaron.
fn fix_maximized(bar: HWND) -> usize {
    if FULLSCREEN.load(Ordering::Relaxed) || ocultar::activo() { return 0; }
    let mut fixed = 0;
    unsafe {
        let pm = pantallas::de_ventana(bar);
        let wa = pm.work();
        let h_bar = (BAR_H * scale_of(bar)).round() as i32;
        let bottom = bar_bottom();
        // El hueco aún no está: primero hay que reservarlo
        if if bottom { wa.bottom > pm.rc.bottom - h_bar + 1 } else { wa.top < pm.rc.top + h_bar - 1 } { return 0; }
        for h in sys::app_windows() {
            if h == bar || !IsZoomed(h).as_bool() || !IsWindowVisible(h).as_bool() { continue; }
            // Solo las de la pantalla de la barra
            if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize != pm.hm { continue; }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() { continue; }
            // Una maximizada sobresale por su marco (unos 8 px) a cada lado: se mide en el borde izquierdo
            let frame = (wa.left - r.left).clamp(0, 16);
            let want_top = wa.top - frame;
            let want_bottom = wa.bottom + frame;
            if (!bottom && r.top < want_top - 2) || (bottom && r.bottom > want_bottom + 2) {
                let _ = SetWindowPos(h, None, r.left, want_top, r.right - r.left, want_bottom - want_top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
                fixed += 1;
            }
        }
    }
    fixed
}

/// Vigilancia rápida (cada 2 s, muy barata): hueco perdido o ventanas maximizadas encima de la barra.
fn guard(hwnd: HWND) {
    // El estado de pantalla completa se revisa siempre: la pantalla de bloqueo al volver de suspender
    // cuenta como pantalla completa y Windows no siempre avisa al quitarla (la barra se quedaba "oculta"
    // y esta vigilancia se saltaba para siempre).
    sync_fullscreen(hwnd);
    if FULLSCREEN.load(Ordering::Relaxed) { return; }
    // El Explorador puede volver a mostrar su barra (al reiniciarse, al cambiar de pantalla…)
    if bar_bottom() && trayhost::explorer_tray().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() }) { windows_taskbar(false); }
    if !reserved_ok(hwnd) { reserve(hwnd); } else { fix_maximized(hwnd); }
}

/// ¿Sigue reservado el hueco? (el área de trabajo de su pantalla debe empezar bajo la barra)
fn reserved_ok(hwnd: HWND) -> bool {
    if FULLSCREEN.load(Ordering::Relaxed) || ocultar::activo() { return true; }
    unsafe {
        let pm = pantallas::de_ventana(hwnd);
        let wa = pm.work();
        let h = (BAR_H * scale_of(hwnd)).round() as i32;
        if bar_bottom() { wa.bottom <= pm.rc.bottom - h + 1 } else { wa.top >= pm.rc.top + h - 1 }
    }
}

// ---------------------------------------------------------------- datos de widgets
fn clock_text() -> String {
    let t = unsafe { GetLocalTime() };
    let en = i18n::en();
    let mut s = match baritems::patron() {
        Some(p) => baritems::con_patron(&p, t.wDayOfWeek as usize, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, en),
        None => {
            let mut s = clock_fmt(t.wDayOfWeek as usize, t.wDay as u32, t.wMonth as usize, t.wHour, t.wMinute, baritems::hora(), baritems::fecha(), en);
            // Segundos detrás de los minutos (la fecha no lleva «:»)
            if baritems::segundos() { if let Some(i) = s.rfind(&format!(":{:02}", t.wMinute)) { s.insert_str(i + 3, &format!(":{:02}", t.wSecond)); } }
            s
        }
    };
    // Segundo reloj: «Tokio 19:20» detrás
    if let Some((nombre, h, m)) = baritems::zona2().and_then(|c| husos::hora_de(&c)) {
        let hm = if baritems::hora() == baritems::Hora::H12 { format!("{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h >= 12 { "PM" } else { "AM" }) } else { format!("{h}:{m:02}") };
        s += &format!("   {} {hm}", i18n::t(nombre));
    }
    s
}

/// "Mié, 18 nov  14:05" / "Wed, Nov 18  2:05 PM" / "Mié  14:05" / "14:05", según las opciones del reloj
fn clock_fmt(wd: usize, day: u32, month: usize, h: u16, m: u16, hora: baritems::Hora, fecha: baritems::Fecha, en: bool) -> String {
    let hm = match hora {
        baritems::Hora::H24 => format!("{}:{:02}", h, m),
        baritems::Hora::H12 => {
            let (h12, pm) = (if h % 12 == 0 { 12 } else { h % 12 }, h >= 12);
            let ap = match (en, pm) { (true, false) => "AM", (true, true) => "PM", (false, false) => "a. m.", (false, true) => "p. m." };
            format!("{}:{:02} {}", h12, m, ap)
        }
    };
    let wd = i18n::weekday_short(wd);
    match fecha {
        baritems::Fecha::Completa => format!("{}, {}  {}", wd, i18n::day_month_short(day, (month + 11) % 12), hm),
        baritems::Fecha::Dia => format!("{}  {}", wd, hm),
        baritems::Fecha::Nada => hm,
    }
}

/// Milisegundos hasta el siguiente repaso lento de la barra: como mucho 10 s, pero nunca después del
/// cambio de minuto (con un tick fijo de 10 s el reloj iba hasta 10 s por detrás del de Windows).
fn next_tick_ms(sec: u16, ms: u16) -> u32 {
    // Con segundos en el reloj, al cambiar cada segundo
    if baritems::segundos() || live::GRABA.lock().unwrap().is_some() { return 1000 - ms.min(999) as u32 + 20; }
    let to_minute = (60 - sec.min(59) as u32) * 1000 - ms.min(999) as u32;
    // Un pelín después del cambio, para leer ya el minuto nuevo
    (to_minute + 40).min(10_000)
}

/// (porcentaje, cargando). None si el equipo no tiene batería.
fn battery() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()?; }
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 { return None; }
    Some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

fn last_fg() -> HWND { HWND(LAST_FG.load(Ordering::Relaxed) as *mut _) }

/// Nombre bonito de la app de una ventana. "Escritorio" si es el fondo.
fn app_name_of(fg: HWND) -> Option<String> {
    if fg.0.is_null() { return None; }
    if sys::is_shell_window(fg) { return Some(i18n::t("Escritorio").into()); }
    let path = sys::process_path(sys::real_pid(fg))?;
    let file = path.rsplit('\\').next()?;
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    Some(match stem.to_lowercase().as_str() {
        "explorer" => i18n::t("Explorador").to_string(),
        "msedge" => "Edge".to_string(),
        "windowsterminal" => "Terminal".to_string(),
        "applicationframehost" => return None,
        _ => { let mut c = stem.chars(); c.next()?.to_uppercase().chain(c).collect() }
    })
}

fn weather_desc(code: i32) -> &'static str {
    i18n::t(match code {
        0 => "Despejado", 1 => "Casi despejado", 2 => "Parcialmente nuboso", 3 => "Nublado",
        45 | 48 => "Niebla", 51..=57 => "Llovizna", 61..=67 => "Lluvia", 71..=77 => "Nieve",
        80..=82 => "Chubascos", 85 | 86 => "Chubascos de nieve", 95..=99 => "Tormenta", _ => "—",
    })
}

fn load_file_square(path: &str) -> Option<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        wic_square(&wic, &frame)
    }
}

// ---------------------------------------------------------------- imágenes (WIC)
fn wic_square(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Option<Vec<u8>> { wic_square_n(wic, src, ART_PX) }

/// Recorte cuadrado central escalado a `px` × `px` (BGRA premultiplicado).
fn wic_square_n(wic: &IWICImagingFactory, src: &IWICBitmapSource, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h).ok()?;
        let side = w.min(h);
        let clip = wic.CreateBitmapClipper().ok()?;
        let r = WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 };
        clip.Initialize(src, &r).ok()?;
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&clip, px, px, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut buf = vec![0u8; (px * px * 4) as usize];
        cv.CopyPixels(std::ptr::null(), px * 4, &mut buf).ok()?;
        Some(buf)
    }
}

/// Carátula a tamaño de la isla y, además, a tamaño grande para el widget de música.
fn load_art(props: &MediaProps) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let s = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&s).ok()?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        Some((wic_square(&wic, &frame)?, wic_square_n(&wic, &frame, ART_BIG_PX)))
    }
}

/// Tamaño de la carátula grande (widget de música).
const ART_BIG_PX: u32 = 256;
static ART_BIG: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);

/// Posición y duración de la canción en segundos (avanzando solo mientras suena).
fn media_secs(playing: bool) -> Option<(f32, f32)> {
    let (pos, end, upd) = (*TIMELINE.lock().unwrap())?;
    if end <= 0 { return None; }
    let now = unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 };
    let p = if playing && upd > 0 { pos + (now - upd).max(0) } else { pos };
    Some(((p.min(end)) as f32 / 1e7, end as f32 / 1e7))
}

// ---------------------------------------------------------------- hilo multimedia
/// Sesión de música a seguir. YouTube Music suena en el navegador, así que manda la del navegador:
/// primero una que esté sonando, luego cualquiera del navegador y, si no hay, la sesión actual de Windows.
/// Reproductores con sesión abierta: (app, título, ¿sonando?). Solo se llena con dos o más.
pub(crate) static FUENTES: Mutex<Vec<(String, String, bool)>> = Mutex::new(Vec::new());
/// Reproductor elegido a mano en el menú de la isla (manda mientras siga abierto).
pub(crate) static FUENTE: Mutex<Option<String>> = Mutex::new(None);

fn pick_session(mgr: &MediaManager) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    const BROWSERS: [&str; 7] = ["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "youtube"];
    let all = mgr.GetSessions().ok()?;
    // Con varias fuentes, se apuntan (para elegir en el menú de la isla) y manda la elegida
    let n = all.Size().unwrap_or(0);
    let mut lista = Vec::new();
    // (los títulos de todas, cada 6 s: el hilo pasa cada 1,5 s)
    static VUELTA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let toca = VUELTA.fetch_add(1, Ordering::Relaxed) % 4 == 0;
    if n > 1 && toca {
        for i in 0..n {
            let Ok(s) = all.GetAt(i) else { continue };
            let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            let title = s.TryGetMediaPropertiesAsync().and_then(|o| o.join()).and_then(|p| p.Title()).map(|t| t.to_string()).unwrap_or_default();
            let playing = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).map(|st| st == PlayStatus::Playing).unwrap_or(false);
            if !title.is_empty() { lista.push((app, title, playing)); }
        }
    }
    let elegida = FUENTE.lock().unwrap().clone();
    if lista.len() < 2 { lista.clear(); }
    if toca || n < 2 { *FUENTES.lock().unwrap() = lista; }
    if let Some(e) = elegida {
        for i in 0..n { if let Ok(s) = all.GetAt(i) { if s.SourceAppUserModelId().is_ok_and(|h| h.to_string() == e) { return Some(s); } } }
        *FUENTE.lock().unwrap() = None;
    }
    let mut paused_browser = None;
    for i in 0..all.Size().unwrap_or(0) {
        let Ok(s) = all.GetAt(i) else { continue };
        let app = s.SourceAppUserModelId().map(|h| h.to_string().to_lowercase()).unwrap_or_default();
        if !BROWSERS.iter().any(|b| app.contains(b)) { continue; }
        let playing = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).map(|st| st == PlayStatus::Playing).unwrap_or(false);
        if playing { return Some(s); }
        if paused_browser.is_none() { paused_browser = Some(s); }
    }
    paused_browser.or_else(|| mgr.GetCurrentSession().ok())
}

/// Canción, carátula, posición y tiempo de la demo (modo demo y render fuera de pantalla de los widgets).
fn demo_media() {
    // Carátula inventada: un degradado cálido con un círculo, para que se vea el color de la isla
    if ART.lock().unwrap().is_none() {
        let art = |n: u32| -> Vec<u8> {
            let mut v = vec![0u8; (n * n * 4) as usize];
            for y in 0..n { for x in 0..n {
                let (fx, fy) = (x as f32 / n as f32, y as f32 / n as f32);
                let d = ((fx - 0.62).powi(2) + (fy - 0.4).powi(2)).sqrt();
                let sun = (1.0 - (d / 0.22)).clamp(0.0, 1.0).powf(0.6);
                let r = (0.95 - 0.35 * fy + 0.05 * sun).min(1.0);
                let g = (0.45 - 0.25 * fy + 0.45 * sun).min(1.0);
                let b = (0.35 + 0.35 * fy + 0.2 * sun).min(1.0);
                let i = ((y * n + x) * 4) as usize;
                v[i] = (b * 255.0) as u8; v[i + 1] = (g * 255.0) as u8; v[i + 2] = (r * 255.0) as u8; v[i + 3] = 255;
            } }
            v
        };
        *ART.lock().unwrap() = Some((1, Arc::new(art(ART_PX))));
        *ART_BIG.lock().unwrap() = Some((1, Arc::new(art(ART_BIG_PX))));
    }
    *MEDIA.lock().unwrap() = Some(MediaInfo { title: "Tumblr Girls (feat. Christoph Andersson)".into(), artist: "G-Eazy".into(), playing: true, art_ver: 1, app: "Spotify.exe".into(), can_prev: true, can_next: true, album: "These Things Happen".into() });
    *WEATHER.lock().unwrap() = Some(Weather { temp: 18.0, is_day: false, code: 0 });
    if TIMELINE.lock().unwrap().is_none() {
        let now = unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 };
        *TIMELINE.lock().unwrap() = Some((72 * 10_000_000, 215 * 10_000_000, now));
    }
}

fn media_thread(rx: Receiver<Cmd>) {
    unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
    let Some(mgr) = MediaManager::RequestAsync().ok().and_then(|o| o.join().ok()) else { return };
    let mut key = String::new();
    let mut ver = 0u64;
    let mut art_tries = 0;
    let mut prev_art: Option<Arc<Vec<u8>>> = None;
    loop {
        match rx.recv_timeout(Duration::from_millis(1500)) {
            Ok(cmd) => {
                if let Some(s) = pick_session(&mgr) {
                    let _ = match cmd {
                        Cmd::Toggle => s.TryTogglePlayPauseAsync().and_then(|o| o.join()),
                        Cmd::Next => s.TrySkipNextAsync().and_then(|o| o.join()),
                        Cmd::Prev => s.TrySkipPreviousAsync().and_then(|o| o.join()),
                        // Ir a un punto de la canción (en unidades de 100 ns), si el reproductor lo admite.
                        // Si dice que no, la tarjeta deja de ofrecer saltos en esta canción
                        Cmd::Seek(t) => {
                            let r = s.TryChangePlaybackPositionAsync(t).and_then(|o| o.join());
                            if !matches!(r, Ok(true)) && !sys::demo() {
                                let title = MEDIA.lock().unwrap().as_ref().map(|m| m.title.clone()).unwrap_or_default();
                                *SEEK_BAD_FOR.lock().unwrap() = title;
                            }
                            r
                        }
                    };
                }
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if std::env::var_os("MACBAR_DEMO").is_some() && std::env::var_os("MACBAR_DLTEST").is_some() { continue; }
        if std::env::var_os("MACBAR_DEMO").is_some() {
            // Modo demo para revisar el diseño sin reproducir nada
            demo_media();
            unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_MEDIA, WPARAM(0), LPARAM(0)); }
            continue;
        }
        let snap = (|| {
            let s = pick_session(&mgr)?;
            let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
            let title = p.Title().ok()?.to_string();
            if title.is_empty() { return None; }
            let artist = p.Artist().ok()?.to_string();
            let album = p.AlbumTitle().map(|a| a.to_string()).unwrap_or_default();
            // Posición de la canción (para la barra de progreso de la isla)
            if let Ok(tl) = s.GetTimelineProperties() {
                let pos = tl.Position().map(|d| d.Duration).unwrap_or(0);
                let end = tl.EndTime().map(|d| d.Duration).unwrap_or(0);
                let upd = tl.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
                *TIMELINE.lock().unwrap() = Some((pos, end, upd));
            }
            let pi = s.GetPlaybackInfo().ok()?;
            let playing = pi.PlaybackStatus().ok()? == PlayStatus::Playing;
            let ctl = pi.Controls().ok();
            let can_prev = ctl.as_ref().and_then(|c| c.IsPreviousEnabled().ok()).unwrap_or(true);
            let can_next = ctl.as_ref().and_then(|c| c.IsNextEnabled().ok()).unwrap_or(true);
            CAN_SEEK.store(ctl.as_ref().and_then(|c| c.IsPlaybackPositionEnabled().ok()).unwrap_or(true), Ordering::Relaxed);
            let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            Some((p, title, artist, playing, app, can_prev, can_next, album))
        })();
        let info = match snap {
            Some((p, title, artist, playing, app, can_prev, can_next, album)) => {
                let k = format!("{title}\u{1}{artist}");
                if k != key {
                    key = k; ver += 1; art_tries = 0;
                    prev_art = ART.lock().unwrap().take().map(|a| a.1);
                    *ART_BIG.lock().unwrap() = None;
                }
                // La carátula a veces llega después del título, y al principio Windows aún entrega la de la
                // canción anterior: se vuelve a leer durante unos segundos y, si cambia, se sustituye
                if art_tries < 8 {
                    art_tries += 1;
                    if let Some((b, big)) = load_art(&p) {
                        let same = ART.lock().unwrap().as_ref().is_some_and(|a| *a.1 == b);
                        // La de la canción anterior no vale (salvo que tras varios intentos siga siendo esa)
                        let stale = art_tries < 5 && prev_art.as_ref().is_some_and(|pa| **pa == b);
                        if !same && !stale {
                            if ART.lock().unwrap().is_some() { ver += 1; }
                            *ART.lock().unwrap() = Some((ver, Arc::new(b)));
                            if let Some(big) = big { *ART_BIG.lock().unwrap() = Some((ver, Arc::new(big))); }
                        }
                    }
                }
                let v = ART.lock().unwrap().as_ref().map(|a| a.0).unwrap_or(0);
                Some(MediaInfo { title, artist, playing, art_ver: v, app, can_prev, can_next, album })
            }
            None => { key.clear(); None }
        };
        let changed = { let mut m = MEDIA.lock().unwrap(); let c = *m != info; *m = info; c };
        if changed { unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_MEDIA, WPARAM(0), LPARAM(0)); } }
    }
}

// ---------------------------------------------------------------- hilo del tiempo (Open-Meteo, sin clave)
/// %APPDATA%\glassbar\config.ini admite `ciudad = Madrid` o `lat = ...` + `lon = ...`.
fn config_location() -> Option<(f64, f64)> {
    if sys::demo() { return Some((40.42, -3.70)); } // Madrid
    let path = sys::config_path();
    let txt = std::fs::read_to_string(path).ok()?;
    let val = |k: &str| txt.lines().find_map(|l| Some(l.trim().strip_prefix(k)?.trim().strip_prefix('=')?.trim().to_string()));
    if let (Some(a), Some(b)) = (val("lat").and_then(|v| v.parse().ok()), val("lon").and_then(|v| v.parse().ok())) {
        return Some((a, b));
    }
    geocode(&val("ciudad")?)
}

/// GET HTTPS mínimo con WinHTTP (incluido en Windows, sin dependencias).
fn http_get(url: String) -> Option<String> {
    use windows::Win32::Networking::WinHttp::*;
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/')?);
    unsafe {
        let s = WinHttpOpen(w!("glassbar/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if s.is_null() { return None; }
        let c = WinHttpConnect(s, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let r = if c.is_null() { std::ptr::null_mut() } else {
            WinHttpOpenRequest(c, w!("GET"), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE)
        };
        let mut out = Vec::new();
        let ok = !r.is_null()
            && WinHttpSendRequest(r, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(r, std::ptr::null_mut()).is_ok();
        if ok {
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(r, &mut avail).is_err() || avail == 0 { break; }
                let mut buf = vec![0u8; avail as usize];
                let mut read = 0u32;
                if WinHttpReadData(r, buf.as_mut_ptr() as _, avail, &mut read).is_err() { break; }
                out.extend_from_slice(&buf[..read as usize]);
            }
        }
        for h in [r, c, s] { if !h.is_null() { let _ = WinHttpCloseHandle(h); } }
        if ok { String::from_utf8(out).ok() } else { None }
    }
}

fn geocode(city: &str) -> Option<(f64, f64)> {
    let q: String = city.chars().map(|c| if c == ' ' { '+' } else { c }).collect();
    let body = http_get(format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=1&language=es"))?;
    let r = &body[body.find("\"results\":")?..];
    Some((json_num(r, "latitude")?, json_num(r, "longitude")?))
}

fn system_location() -> Option<(f64, f64)> {
    use windows::Devices::Geolocation::Geolocator;
    let g = Geolocator::new().ok()?;
    let pos = g.GetGeopositionAsync().ok()?.join().ok()?;
    let p = pos.Coordinate().ok()?.Point().ok()?.Position().ok()?;
    Some((p.Latitude, p.Longitude))
}

fn json_num(s: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\":");
    let rest = &s[s.find(&k)? + k.len()..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

fn fetch_weather(lat: f64, lon: f64) -> Option<Weather> {
    // El brillo automático sigue al sol de esta misma ubicación
    brillo::ubicacion(lat, lon);
    // Coordenadas redondeadas a ~1 km: suficiente para el tiempo y más privado
    let body = http_get(format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.2}&longitude={lon:.2}&current=temperature_2m,is_day,weather_code&hourly=temperature_2m,weather_code,is_day,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max&minutely_15=precipitation&forecast_minutely_15=8&forecast_days=6&timezone=auto"))?;
    // Previsión para el panel del tiempo (si falla, el dato actual sigue valiendo)
    if let Some(mut f) = weather::parse(&body) {
        // Calidad del aire: otra API de Open-Meteo (sin clave); si falla, el resto sigue
        f.aire = http_get(format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.2}&longitude={lon:.2}&current=european_aqi&timezone=auto"))
            .and_then(|b| weather::parse_aire(&b));
        *weather::FORECAST.lock().unwrap() = Some(f);
    }
    let cur = &body[body.find("\"current\":{")?..];
    Some(Weather { temp: json_num(cur, "temperature_2m")? as f32, is_day: json_num(cur, "is_day")? > 0.5, code: json_num(cur, "weather_code")? as i32 })
}

fn weather_thread() {
    unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
    loop {
        let wait = match config_location().or_else(system_location).and_then(|(a, b)| fetch_weather(a, b)) {
            Some(w) => {
                *WEATHER.lock().unwrap() = Some(w);
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_WEATHER, WPARAM(0), LPARAM(0)); }
                30 * 60
            }
            None => 5 * 60,
        };
        popup::notify(popup::Kind::Weather);
        // Espera troceada para poder atender "Actualizar ahora" del menú
        for _ in 0..wait / 2 {
            if WEATHER_NOW.swap(false, Ordering::Relaxed) { break; }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}


// ---------------------------------------------------------------- acciones
use sys::{combo, vk};

/// Trae al frente el reproductor que está sonando.
fn open_player(aumid: &str) {
    let a = aumid.to_lowercase();
    // Win32 (Spotify.exe) o UWP/PWA ("SpotifyAB.SpotifyMusic_…!Spotify", "Chrome")
    let key = a.strip_suffix(".exe").map(str::to_string).unwrap_or_else(|| {
        a.split(['!', '_']).next().unwrap_or(&a).rsplit('.').next().unwrap_or(&a).to_string()
    });
    if !key.is_empty() {
        for h in sys::app_windows() {
            let exe = sys::process_path(sys::real_pid(h)).unwrap_or_default().to_lowercase();
            let stem = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
            if stem == key || stem.contains(&key) { sys::activate(h); return; }
        }
    }
    if !aumid.is_empty() { sys::open(&format!("shell:AppsFolder\\{aumid}")); }
}

/// Trae la app de escritorio de Claude al frente; si no está abierta, la terminal donde corre Claude Code;
/// y si nada, abre la app.
fn open_claude() {
    for h in sys::app_windows() {
        let exe = sys::process_path(sys::real_pid(h)).unwrap_or_default().to_lowercase();
        // La app de escritorio es "claude.exe" con ventana; Claude Code (CLI) no tiene ventanas
        if exe.ends_with("\\claude.exe") && !exe.contains("claude-code") {
            sys::activate(h);
            return;
        }
    }
    if asistentes::traer(asistentes::Ia::Claude) { return; }
    sys::open("shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude");
}

/// Menú de Glassbar (el de clic derecho en la barra), donde esté el ratón: lo abre su icono en "Iconos ocultos".
fn glassbar_menu() {
    let hwnd = bar_hwnd();
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let none: Box<dyn Fn(POINT) -> Option<usize>> = Box::new(|_| None);
        let fg = last_fg();
        if let menus::Outcome::Picked(a) = menus::track(hwnd, menus::bar_menu(), pt.x, pt.y, false, usize::MAX, 0, none) {
            if let Some(id) = menus::perform(hwnd, fg, a) { bar_action(hwnd, id); }
        }
        give_back_focus(hwnd, fg);
    }
}

fn media(cmd: Cmd) { if let Some(tx) = CMD_TX.get() { let _ = tx.send(cmd); } }

fn bar_action(hwnd: HWND, id: u32) {
    match id {
        BAR_DESKTOP => menus::toggle_desktop(),
        BAR_WEATHER_NOW => WEATHER_NOW.store(true, Ordering::Relaxed),
        BAR_QUIT => unsafe { let _ = DestroyWindow(hwnd); },
        BAR_PREV => media(Cmd::Prev),
        BAR_TOGGLE => media(Cmd::Toggle),
        BAR_NEXT => media(Cmd::Next),
        BAR_PLAYER => run(Act::OpenPlayer),
        BAR_WIDGETS => desk::toggle(),
        BAR_GALLERY => galeria::abrir(),
        i if (BAR_WIDGET0..BAR_WIDGET0 + desk::ALL.len() as u32).contains(&i) => desk::toggle_kind((i - BAR_WIDGET0) as usize),
        i if (BAR_INK0..BAR_INK0 + 3).contains(&i) => desk::set_ink_mode((i - BAR_INK0) as i8),
        i if (BAR_ACCENT0..BAR_ACCENT0 + profiles::ACCENTS.len() as u32).contains(&i) => profiles::set_accent((i - BAR_ACCENT0) as usize),
        BAR_THEME_EXPORT => profiles::export_theme(),
        BAR_THEME_IMPORT => profiles::import_theme(),
        BAR_CONFIG_EXPORT => profiles::exportar_todo(),
        BAR_CONFIG_IMPORT => profiles::importar_todo(),
        BAR_SIMPLE => alternar_modo_simple(),
        BAR_NO_ANIM => card::alternar_animaciones(),
        i if (BAR_PROFILE0..BAR_PROFILE0 + 3).contains(&i) => profiles::choose((i - BAR_PROFILE0) as usize),
        BAR_PROFILES_DIR => profiles::open_folder(),
        BAR_PRESENT => profiles::toggle_present(),
        BAR_CAFFEINE => live::caffeine_toggle(),
        BAR_PICKER => pick_color(),
        BAR_ANOTAR => anotar::abrir(),
        BAR_CARD_CLICK => card::toggle_opt(card::OPT_CLICK),
        BAR_CARD_HOVER => card::toggle_opt(card::OPT_HOVER),
        BAR_CARD_GLANCE => card::toggle_opt(card::OPT_GLANCE),
        BAR_SOLID => toggle_solid_bar(),
        BAR_AUTOHIDE => toggle_autohide(),
        BAR_NOTE => notes::toggle(),
        BAR_FACE => faces::toggle(),
        BAR_FACE_DBL => faces::toggle_dblclick(),
        BAR_ARRANGE => desk::arrange::now(),
        BAR_ARRANGE_UNDO => desk::arrange::undo(),
        BAR_WPROFILE_SAVE => settings::open_wprofile_save(),
        i if (BAR_ENERGIA0..BAR_ENERGIA0 + 3).contains(&i) => rapidos::set_energia((i - BAR_ENERGIA0) as usize),
        i if (BAR_ENFOQUE0..BAR_ENFOQUE0 + 5).contains(&i) => live::set_enfoque([30, 60, 120, 240, 0][(i - BAR_ENFOQUE0) as usize]),
        i if (BAR_ENFOQUE_PERFIL0..BAR_ENFOQUE_PERFIL0 + 4).contains(&i) => live::set_enfoque_perfil((i - BAR_ENFOQUE_PERFIL0).checked_sub(1).map(|p| p as usize)),
        i if (BAR_FUENTE0..BAR_FUENTE0 + 8).contains(&i) => {
            if let Some(f) = FUENTES.lock().unwrap().get((i - BAR_FUENTE0) as usize) { *FUENTE.lock().unwrap() = Some(f.0.clone()); }
        }
        BAR_LUZ => rapidos::set_luz(!rapidos::estado().luz.unwrap_or(false)),
        BAR_AVISO80 => bateria::set_aviso_80(!bateria::aviso_80()),
        i if (BAR_VPN0..BAR_VPN0 + 16).contains(&i) => {
            if let Some((n, on)) = rapidos::estado().vpns.get((i - BAR_VPN0) as usize).cloned() { rapidos::alternar_vpn(n, on); }
        }
        i if (BAR_WPROFILE0..BAR_WPROFILE0 + 100).contains(&i) => desk::arrange::perfiles::preview((i - BAR_WPROFILE0) as usize),
        BAR_POMODORO => if live::POMO.load(Ordering::Relaxed) != 0 { live::timer_stop() } else { live::pomodoro_start() },
        BAR_POS_TOP => set_bar_bottom(false),
        BAR_POS_BOTTOM => set_bar_bottom(true),
        i if (BAR_LANG0..BAR_LANG0 + 3 + i18n::OTROS.len() as u32).contains(&i) => { i18n::set_mode((i - BAR_LANG0) as i8); desk::repaint_all(); unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
        _ => {}
    }
}

/// Cuentagotas: elige un color de la pantalla, lo copia en hexadecimal y lo enseña en la isla.
pub(crate) fn pick_color() {
    std::thread::spawn(|| {
        // Un respiro para que se cierre el buscador o el menú que lo lanzó
        std::thread::sleep(Duration::from_millis(160));
        if let Some((r, g, b)) = picker::pick() {
            let c = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            deskw::copy_text(&format!("#{c:06X}"));
            // Después del aviso de «Copiado», para que se quede el del color
            std::thread::sleep(Duration::from_millis(60));
            live::show(live::Hud::Color(c), 2600);
        }
    });
}

/// Hueco del iconito (chip, memoria) delante de cada cifra de la CPU.
const USO_ICONO: f32 = 19.0;

/// Doble clic o clic central en un hueco de la barra.
fn gesto(g: baritems::Gesto) {
    match g {
        baritems::Gesto::Nada => {}
        // Como el doble clic en la barra de título: maximiza o restaura la ventana activa
        baritems::Gesto::Maximizar => unsafe {
            let fg = last_fg();
            if !fg.is_invalid() && !sys::is_shell_window(fg) { let _ = ShowWindow(fg, if IsZoomed(fg).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
        },
        baritems::Gesto::Escritorio => menus::toggle_desktop(),
        baritems::Gesto::Mision => mision::alternar(),
    }
}

/// Acciones directas (sin menú).
fn run(a: Act) {
    match a {
        // Velocidad de red y CPU: el Administrador de tareas, donde está el detalle
        Act::NetUse | Act::SysUse => sys::open("taskmgr.exe"),
        // Idioma del teclado: el siguiente, en la ventana que estaba activa (como Win+Espacio)
        Act::Teclado => unsafe {
            let fg = last_fg();
            let _ = PostMessageW(Some(fg), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(1));
            give_back_focus(bar_hwnd(), fg);
        },
        Act::Escritorios => mision::alternar(),
        Act::Suena => run(Act::Island),
        Act::Ci => { if let Some(r) = ci::ULTIMA.lock().unwrap().as_ref() { sys::open(&r.url); } }
        Act::Desktop => menus::toggle_desktop(),
        Act::Claude => open_claude(),
        Act::Codex => { asistentes::traer(asistentes::Ia::Codex); }
        Act::Gemini => { asistentes::traer(asistentes::Ia::Gemini); }
        Act::OpenCode => { asistentes::traer(asistentes::Ia::OpenCode); }
        Act::Search => search::toggle(),
        Act::TimerStop => if live::timer_left().is_none() && relojes::crono().is_some() { relojes::crono_parar() } else { live::timer_stop() },
        Act::Caffeine => live::caffeine_toggle(),
        Act::ShelfCard => card::open_tab(card::Origin::Click, Some(card::Tab::Shelf)),
        Act::Glance => card::open_tab(card::Origin::Click, Some(card::Tab::Glance)),
        Act::CallMic => live::toggle_mic(),
        Act::DlOpen => { if let Some(d) = live::known_folder(&FOLDERID_Downloads) { sys::open(&d); } }
        Act::CallOpen => if card::click_opens() { card::open_tab(card::Origin::Click, Some(card::Tab::Call)); } else { live::focus_call(); },
        Act::ShelfOpen(i) => { let p = live::SHELF.lock().unwrap().get(i as usize).map(|x| x.0.clone()); if let Some(p) = p { sys::open(&p); } }
        Act::ShelfClear => live::shelf_clear(),
        Act::ShelfShare => {
            let paths: Vec<String> = live::SHELF.lock().unwrap().iter().map(|x| x.0.clone()).collect();
            let _ = share::files(bar_hwnd(), &paths);
        }
        Act::HudDismiss => {
            // Descarga: se muestra en su carpeta; captura: se abre; el resto, se cierra el aviso
            let file = live::LAST_FILE.lock().unwrap().as_ref().map(|f| f.0.clone());
            match (live::current(), file) {
                (Some(live::Hud::Download), Some(p)) => sys::open_args("explorer.exe", &format!("/select,\"{p}\"")),
                (Some(live::Hud::Shot), Some(p)) => sys::open(&p),
                (Some(live::Hud::Phone), _) => sys::open("ms-phone:"),
                (Some(live::Hud::Disk(_)), _) => sys::open("ms-settings:storagesense"),
                (Some(live::Hud::Cpu(_) | live::Hud::Mem(_)), _) => sys::open_args("taskmgr.exe", ""),
                (Some(live::Hud::Volume(..) | live::Hud::Audio), _) if card::click_opens() => { live::dismiss(); card::open_tab(card::Origin::Click, Some(card::Tab::Audio)); return; }
                (Some(live::Hud::Saver(_)), _) => sys::open("ms-settings:batterysaver"),
                (Some(live::Hud::Bt(..)), _) => sys::open("ms-settings:bluetooth"),
                (Some(live::Hud::Stock(_)), _) => stocks::open_alert(),
                (Some(live::Hud::Update), _) => settings::open_at_about(),
                (Some(live::Hud::Agente(ia, _)), _) => {
                    live::dismiss();
                    let h = HWND(actividad::AGENTE.lock().unwrap().2 as *mut _);
                    if !h.0.is_null() && unsafe { IsWindow(Some(h)).as_bool() } { sys::activate(h); }
                    else { let _ = asistentes::traer(asistentes::Ia::ALL[(ia as usize).min(3)]); }
                }
                (Some(live::Hud::AvisoWin), _) => { live::dismiss(); avisos_win::abrir(); }
                (Some(live::Hud::Evento(..)), _) => {
                    live::dismiss();
                    match eventos::AVISO.lock().unwrap().as_ref().and_then(|e| e.unirse.clone()) { Some(u) => sys::open(&u), None => { popup::toggle(popup::Kind::Calendar, pantallas::barra().rc.right); } }
                }
                (Some(live::Hud::Novedades), _) => { live::dismiss(); sys::open(&diagnostico::url_novedades()); }
                // Recién ordenados: el clic deshace el orden
                (Some(live::Hud::Arrange(0 | 3 | 5)), _) => { live::dismiss(); desk::arrange::undo(); unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } return; }
                _ => {}
            }
            live::dismiss();
            unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
        }
        // Clic en la isla de música: abre la tarjeta (o, con «tarjeta_clic = pausar», pausa como antes)
        Act::Island if card::click_opens() && MEDIA.lock().unwrap().is_some() => card::open(card::Origin::Click),
        Act::OpenPlayer if card::click_opens() => card::open(card::Origin::Click),
        Act::Island | Act::Toggle => media(Cmd::Toggle),
        Act::Prev => media(Cmd::Prev),
        Act::Next => media(Cmd::Next),
        Act::OpenYtm => sys::open("https://music.youtube.com"),
        Act::OpenPlayer => { if let Some(m) = MEDIA.lock().unwrap().clone() { open_player(&m.app); } }
        _ => {}
    }
}

fn build_menu(a: Act, c: &menus::Ctx) -> menus::Menu {
    match a {
        Act::AppMenu => menus::app_menu(c),
        Act::Battery => {
            let mut s = SYSTEM_POWER_STATUS::default();
            unsafe { let _ = GetSystemPowerStatus(&mut s); }
            let secs = (s.BatteryLifeTime != u32::MAX).then_some(s.BatteryLifeTime);
            menus::battery_menu(s.BatteryLifePercent.min(100), s.ACLineStatus == 1, secs)
        }
        Act::User => menus::user_menu(),
        Act::Energia => menus::energia_menu(rapidos::estado().energia),
        Act::Luz => menus::luz_menu(rapidos::estado().luz.unwrap_or(false)),
        Act::Vpn => menus::vpn_menu(&rapidos::estado().vpns),
        _ => menus::Menu::default(),
    }
}

/// Títulos de menú en orden de la barra, con su rectángulo.
fn menu_hits() -> Vec<(D2D_RECT_F, Act)> {
    GFX.with(|g| g.borrow().as_ref().map(|g| g.hits.iter().filter(|(_, a)| a.is_menu()).copied().collect()).unwrap_or_default())
}

fn set_open(hwnd: HWND, a: Option<Act>) {
    GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.open = a; g.pressed = None; if a.is_some() { g.hover = None; } });
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); let _ = UpdateWindow(hwnd); }
}

/// Abre un menú de la barra. Si el ratón pasa a otro título, salta a ese menú (como en macOS).
fn open_menu(hwnd: HWND, start: Act) {
    let fg = last_fg();
    let desktop = fg.0.is_null() || sys::is_shell_window(fg);
    let pid = if desktop { 0 } else { sys::real_pid(fg) };
    let ctx = menus::Ctx {
        pid, desktop,
        app: GFX.with(|g| g.borrow().as_ref().map(|g| g.app_name.clone()).unwrap_or_default()),
        exe: if desktop { None } else { sys::process_path(pid) },
        win: if desktop { 0 } else { fg.0 as isize },
    };
    let s = scale_of(hwnd);
    let mut cur = start;
    loop {
        let list = menu_hits();
        let Some(idx) = list.iter().position(|(_, a)| *a == cur) else { break };
        let r = list[idx].0;
        let menu = build_menu(cur, &ctx);
        set_open(hwnd, Some(cur));
        // Los menús de la mitad derecha se alinean por su borde derecho (el lado lo elige el usuario)
        let right = { let mut cr = RECT::default(); unsafe { let _ = GetClientRect(hwnd, &mut cr); } (r.left + r.right) / 2.0 > cr.right as f32 / s / 2.0 };
        let x = if right { r.right } else { r.left };
        let y = (BAR_H - 2.0) * s;
        // El punto llega en coordenadas de pantalla: se pasa a las de la barra. Antes se daba por hecho que
        // la barra empieza en (0, 0) y, con la barra abajo, pasar el ratón a otro título no saltaba de menú
        let mut wr = RECT::default();
        unsafe { let _ = GetWindowRect(hwnd, &mut wr); }
        let (ox, oy) = (wr.left, wr.top);
        let probe: Box<dyn Fn(POINT) -> Option<usize>> = Box::new(move |pt: POINT| {
            let (x, y) = ((pt.x - ox) as f32 / s, (pt.y - oy) as f32 / s);
            if y < 0.0 || y > BAR_H { return None; }
            menu_hits().iter().position(|(r, _)| x >= r.left && x <= r.right)
        });
        let out = menus::track(hwnd, menu, ox + (x * s) as i32, oy + y as i32, right, idx, list.len(), probe);
        set_open(hwnd, None);
        match out {
            menus::Outcome::Switch(i) => { match menu_hits().get(i) { Some((_, a)) => cur = *a, None => break } }
            menus::Outcome::Picked(a) => {
                if let Some(id) = menus::perform(hwnd, fg, a) { bar_action(hwnd, id); }
                give_back_focus(hwnd, fg);
                break
            }
            menus::Outcome::Closed => { give_back_focus(hwnd, fg); break }
        }
    }
}

/// La barra nunca se queda con el foco: si tras el menú sigue activa, se lo devuelve a la app.
/// (Si la acción abrió otra ventana o minimizó la app, ya no es la barra la activa y no se toca.)
fn give_back_focus(bar: HWND, fg: HWND) {
    unsafe {
        if GetForegroundWindow() != bar { return; }
        let usable = |h: HWND| !h.0.is_null() && IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
        let target = if usable(fg) { fg } else {
            // La app ya no está (cerrada o minimizada): la siguiente ventana, como hace Windows; si no hay, el escritorio
            sys::app_windows().into_iter().find(|h| *h != bar && *h != fg && usable(*h))
                .unwrap_or_else(|| FindWindowW(w!("Progman"), None).unwrap_or_default())
        };
        if !target.0.is_null() { let _ = SetForegroundWindow(target); }
    }
    // Una app que se está cerrando tarda un poco en desaparecer: se vuelve a comprobar en 400 ms
    FOCUS_TARGET.store(fg.0 as isize, Ordering::Relaxed);
    unsafe { SetTimer(Some(bar), TIMER_FOCUS, 400, None); }
}

/// Borde derecho (px de pantalla) del botón de una acción, más un margen.
fn anchor_right(hwnd: HWND, a: Act, extra: f32) -> i32 {
    let r = GFX.with(|g| g.borrow().as_ref().and_then(|g| g.hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r)));
    let x0 = pantallas::de_ventana(hwnd).rc.left;
    r.map(|r| x0 + ((r.right + extra) * scale_of(hwnd)) as i32).unwrap_or(x0)
}

fn click(hwnd: HWND, a: Act) {
    // Un panel nuevo cierra los demás
    let close_others = |keep: Act| {
        if keep != Act::Logo { ccenter::close(); }
        if keep != Act::Tray { tray::close(); }
        if !matches!(keep, Act::Clock | Act::Weather | Act::Wifi | Act::Bluetooth) { popup::hide_all(); }
    };
    match a {
        Act::Script(n) => {
            close_others(a);
            // Bajo su título, alineado por el lado que da al borde (como los menús de la barra)
            let r = GFX.with(|g| g.borrow().as_ref().and_then(|g| g.hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r)));
            if let Some(r) = r {
                let s = scale_of(hwnd);
                let mut wr = RECT::default();
                unsafe { let _ = GetWindowRect(hwnd, &mut wr); }
                let derecha = (r.left + r.right) / 2.0 > (wr.right - wr.left) as f32 / s / 2.0;
                let x = wr.left + (if derecha { r.right } else { r.left } * s) as i32;
                set_open(hwnd, Some(a));
                scripts::menu(n as usize, x, wr.top + ((BAR_H - 2.0) * s) as i32, hwnd, derecha);
                set_open(hwnd, None);
            }
        }
        Act::Logo => { close_others(a); ccenter::toggle(hwnd); }
        Act::Tray => { close_others(a); trayhost::mark_seen(); tray::toggle(anchor_right(hwnd, a, 40.0)); }
        Act::Wifi => { close_others(a); popup::toggle(popup::Kind::Wifi, anchor_right(hwnd, a, 60.0)); }
        Act::Bluetooth => { close_others(a); popup::toggle(popup::Kind::Bluetooth, anchor_right(hwnd, a, 60.0)); }
        Act::Weather => { close_others(a); popup::toggle(popup::Kind::Weather, anchor_right(hwnd, a, 24.0)); }
        // Clic en la isla del cronómetro: una vuelta
        Act::TimerOpen if live::timer_left().is_none() && relojes::crono().is_some() => relojes::crono_vuelta(),
        // Clic en la isla del temporizador: su pestaña en la tarjeta
        Act::TimerOpen if card::click_opens() => card::open_tab(card::Origin::Click, Some(card::Tab::Timer)),
        Act::Clock | Act::TimerOpen => {
            close_others(Act::Clock);
            popup::toggle(popup::Kind::Calendar, pantallas::barra().rc.right);
        }
        _ if a.is_menu() => open_menu(hwnd, a),
        _ => run(a),
    }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

// ---------------------------------------------------------------- dibujo
/// Destello del logotipo de Claude (trazado del SVG oficial, sin el texto). Caja ≈ 0..127 × 0..125.
const CLAUDE_MARK: &str = "m54.375 118.75 1.75-7.75 2-10 1.625-8 1.5-9.875.875-3.25-.125-.25-.625.125-7.5 10.25L42.5 105.375l-9 9.5-2.125.875-3.75-1.875.375-3.5 2.125-3L42.5 91.5l7.5-9.875L54.875 76l-.125-.75h-.25l-33 21.5-5.875.75L13 95.125l.375-3.875 1.25-1.25 9.875-6.875 24.625-13.75.375-1.25-.375-.625h-1.25l-4.125-.25-14-.375-12.125-.5L5.75 65.75l-3-.625L0 61.375.25 59.5l2.5-1.625 3.625.25 7.875.625 11.875.75 8.625.5 12.75 1.375h2l.25-.875-.625-.5-.5-.5-12.375-8.25L23 42.5l-7-5.125-3.75-2.625-1.875-2.375-.75-5.25L13 23.375l4.625.375 1.125.25 4.625 3.625 9.875 7.625 13 9.625 1.875 1.5.875-.5V45.5l-.875-1.375-7-12.75-7.5-13L30.25 13l-.875-3.25q-.5-1.687-.5-3.75L32.75.75 34.875 0l5.25.75 2.125 1.875L45.5 10l5.125 11.625 8.125 15.75 2.375 4.75 1.25 4.25.5 1.375h.875V47l.625-9 1.25-10.875 1.25-14 .375-4 2-4.75 3.875-2.5 3 1.375 2.5 3.625-.375 2.25-1.375 9.625-3 15.125L72 44.125h1.125l1.25-1.375L79.5 36l8.625-10.75 3.75-4.25 4.5-4.75L99.25 14h5.375l3.875 5.875L106.75 26l-5.5 7-4.625 5.875L90 47.75l-4 7.125.375.5h.875l14.875-3.25 8.125-1.375 9.5-1.625 4.375 2 .5 2-1.75 4.25-10.25 2.5-12 2.375L82.75 66.5l-.25.125.25.375 8 .75 3.5.25h8.5l15.75 1.125 4.125 2.75 2.375 3.25-.375 2.625-6.375 3.125-8.5-2-20-4.75L83 72.5h-1v.5l5.75 5.625L98.125 88l13.125 12.125.625 3-1.625 2.5-1.75-.25-11.5-8.75-4.5-3.875-10-8.375h-.625v.875l2.25 3.375L96.375 107l.625 5.625-.875 1.75-3.25 1.125-3.375-.625-7.25-10L74.875 93.5l-6-10.125-.625.5-3.625 37.75L63 123.5l-3.75 1.5-3.125-2.375z";

/// Lector mínimo de trazados SVG (M L H V Q Z, absolutos y relativos). Las curvas Q se aproximan con
/// 6 segmentos: a 18 px no se distinguen de la curva real.
fn svg_polys(d: &str) -> Vec<Vec<(f32, f32)>> {
    let b = d.as_bytes();
    let mut i = 0;
    let num = |i: &mut usize| -> Option<f32> {
        while *i < b.len() && (b[*i] == b' ' || b[*i] == b',') { *i += 1; }
        let s = *i;
        if *i < b.len() && (b[*i] == b'-' || b[*i] == b'+') { *i += 1; }
        let mut dot = false;
        while *i < b.len() && (b[*i].is_ascii_digit() || (b[*i] == b'.' && !dot)) { if b[*i] == b'.' { dot = true; } *i += 1; }
        if *i == s { return None; }
        d[s..*i].parse().ok()
    };
    let (mut polys, mut cur): (Vec<Vec<(f32, f32)>>, Vec<(f32, f32)>) = (Vec::new(), Vec::new());
    let (mut x, mut y, mut cmd) = (0f32, 0f32, b'M');
    loop {
        while i < b.len() && b[i] == b' ' { i += 1; }
        if i >= b.len() { break; }
        if b[i].is_ascii_alphabetic() { cmd = b[i]; i += 1; if cmd == b'z' || cmd == b'Z' { if !cur.is_empty() { polys.push(std::mem::take(&mut cur)); } continue; } }
        let rel = cmd.is_ascii_lowercase();
        let (bx, by) = if rel { (x, y) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            b'M' | b'L' => {
                let (Some(a), Some(c)) = (num(&mut i), num(&mut i)) else { break };
                x = bx + a; y = by + c;
                if cmd.to_ascii_uppercase() == b'M' && !cur.is_empty() { polys.push(std::mem::take(&mut cur)); }
                cur.push((x, y));
                // Tras un M, los pares siguientes son L
                if cmd == b'M' { cmd = b'L'; } else if cmd == b'm' { cmd = b'l'; }
            }
            b'H' => { let Some(a) = num(&mut i) else { break }; x = bx + a; cur.push((x, y)); }
            b'V' => { let Some(a) = num(&mut i) else { break }; y = by + a; cur.push((x, y)); }
            b'Q' => {
                let (Some(a), Some(c), Some(e), Some(f)) = (num(&mut i), num(&mut i), num(&mut i), num(&mut i)) else { break };
                let (x0, y0, qx, qy, ex, ey) = (x, y, bx + a, by + c, bx + e, by + f);
                for k in 1..=6 {
                    let t = k as f32 / 6.0;
                    let u = 1.0 - t;
                    cur.push((u * u * x0 + 2.0 * u * t * qx + t * t * ex, u * u * y0 + 2.0 * u * t * qy + t * t * ey));
                }
                x = ex; y = ey;
            }
            _ => break,
        }
    }
    if !cur.is_empty() { polys.push(cur); }
    polys
}

fn claude_geometry(factory: &ID2D1Factory) -> Option<ID2D1PathGeometry> {
    unsafe {
        let geo = factory.CreatePathGeometry().ok()?;
        let sink = geo.Open().ok()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        for poly in svg_polys(CLAUDE_MARK) {
            let Some(&(fx, fy)) = poly.first() else { continue };
            sink.BeginFigure(Vector2 { X: fx, Y: fy }, D2D1_FIGURE_BEGIN_FILLED);
            let pts: Vec<Vector2> = poly[1..].iter().map(|&(x, y)| Vector2 { X: x, Y: y }).collect();
            sink.AddLines(&pts);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        sink.Close().ok()?;
        Some(geo)
    }
}

/// Medidas de texto cacheadas: no se recalculan en cada fotograma.
#[derive(Default)]
struct Caches {
    width: std::collections::HashMap<(usize, String), f32>,
    /// Desplazamiento de la caja de texto para que la altura de mayúscula quede centrada. Va por formato Y
    /// escala: se ajusta a la rejilla de píxeles físicos y, tras un cambio de DPI, el de la escala vieja
    /// dejaba la línea base a medio píxel (texto algo borroso hasta reiniciar)
    base: std::collections::HashMap<(usize, u32), f32>,
    /// Caja de tinta real de un glifo: (izq, arriba, ancho, alto).
    ink: std::collections::HashMap<(usize, String), [f32; 4]>,
    /// Textos ya maquetados (maquetar en cada fotograma era lo que más CPU gastaba)
    layouts: std::collections::HashMap<(usize, String), IDWriteTextLayout>,
    /// Pinceles de color sólido y degradados, ligados al lienzo `rt_key` (si cambia, se tiran)
    brushes: std::collections::HashMap<u32, ID2D1Brush>,
    grads: std::collections::HashMap<(i32, i32, i32, i32, u32, u32), ID2D1Brush>,
    rt_key: RtKey,
}

struct Painter<'a> { rt: &'a ID2D1RenderTarget, dw: &'a IDWriteFactory, cache: &'a RefCell<Caches>, h: f32, s: f32 }

fn draw_eq(rt: &ID2D1RenderTarget, eq: &[f32; 5], x0: f32, cy: f32, b: &ID2D1Brush) {
    for (i, v) in eq.iter().enumerate() {
        let bh = (3.0 + v * 13.0).round(); // altura entera: barras nítidas y simétricas
        let bx = x0 + i as f32 * 4.8;
        unsafe { rt.FillRoundedRectangle(&rrect(rect(bx, cy - bh / 2.0, bx + 3.0, cy + bh / 2.0), 1.5), b); }
    }
}

fn fkey(f: &IDWriteTextFormat) -> usize { use windows::core::Interface; f.as_raw() as usize }

/// Tamaño visible común de los iconos de la barra (DIP, el lado mayor de la tinta).
const ICON_PX: f32 = 16.0;

/// Escala que lleva un glifo a `ICON_PX` por su lado mayor. Los muy planos (la flecha) se miden algo
/// más grandes para que no parezcan diminutos; se limita para no deformar nada raro.
fn icon_norm(p: &Painter, f: &IDWriteTextFormat, g: &str) -> f32 {
    let [_, _, iw, ih] = p.ink(f, g);
    let (iw, ih) = (iw.max(0.1), ih.max(0.1));
    let flat = (iw / ih).max(ih / iw);
    let side = iw.max(ih) * if flat > 1.8 { 0.88 } else { 1.0 };
    // Ajuste óptico: la lupa, la flecha y el monitor son trazos abiertos que llenan su caja y se ven
    // más grandes que la batería o el Wi-Fi al mismo tamaño
    let optical = match g { "\u{E721}" | "\u{E70D}" | "\u{E7F4}" => 0.86, _ => 1.0 };
    (ICON_PX / side).clamp(0.7, 1.5) * optical
}

/// El texto con cada cifra cambiada por «0» (la más ancha): para medir sin que el ancho baile.
fn num_mask(s: &str) -> String { s.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() }

/// Color empaquetado en 32 bits (8 por canal): clave de la caché de pinceles.
fn pack(c: &D2D1_COLOR_F) -> u32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c.r) << 24) | (q(c.g) << 16) | (q(c.b) << 8) | q(c.a)
}

impl Painter<'_> {
    /// Las cachés de pinceles valen solo para el lienzo con el que se crearon.
    fn check_rt(&self) {
        let mut c = self.cache.borrow_mut();
        if c.rt_key.fresh(self.rt) { c.brushes.clear(); c.grads.clear(); }
    }
    fn brush(&self, c: D2D1_COLOR_F) -> ID2D1Brush {
        self.check_rt();
        let key = pack(&c);
        if let Some(b) = self.cache.borrow().brushes.get(&key) { return b.clone(); }
        let b: ID2D1Brush = unsafe { self.rt.CreateSolidColorBrush(&c, None).unwrap().into() };
        let mut cache = self.cache.borrow_mut();
        if cache.brushes.len() > 512 { cache.brushes.clear(); }
        cache.brushes.insert(key, b.clone());
        b
    }
    fn gradient(&self, a: Vector2, b: Vector2, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> ID2D1Brush {
        self.check_rt();
        let key = ((a.X * 4.0) as i32, (a.Y * 4.0) as i32, (b.X * 4.0) as i32, (b.Y * 4.0) as i32, pack(&c0), pack(&c1));
        if let Some(g) = self.cache.borrow().grads.get(&key) { return g.clone(); }
        let g: ID2D1Brush = unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: c0 }, D2D1_GRADIENT_STOP { position: 1.0, color: c1 }];
            let col = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).unwrap();
            let lp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: a, endPoint: b };
            self.rt.CreateLinearGradientBrush(&lp, None, &col).unwrap().into()
        };
        let mut cache = self.cache.borrow_mut();
        if cache.grads.len() > 128 { cache.grads.clear(); }
        cache.grads.insert(key, g.clone());
        g
    }
    /// Texto maquetado una vez y reutilizado (la maquetación no depende del lienzo).
    fn cached_layout(&self, fmt: &IDWriteTextFormat, s: &str) -> IDWriteTextLayout {
        let k = (fkey(fmt), s.to_string());
        if let Some(l) = self.cache.borrow().layouts.get(&k) { return l.clone(); }
        let l = self.layout(fmt, s);
        let mut c = self.cache.borrow_mut();
        if c.layouts.len() > 800 { c.layouts.clear(); }
        c.layouts.insert(k, l.clone());
        l
    }
    /// Degradado vertical de `top` a `bottom`.
    fn vgrad(&self, top: f32, bottom: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> ID2D1Brush {
        self.gradient(Vector2 { X: 0.0, Y: top }, Vector2 { X: 0.0, Y: bottom }, c0, c1)
    }
    /// Degradado diagonal (avatar).
    fn dgrad(&self, l: f32, t: f32, r: f32, b: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> ID2D1Brush {
        self.gradient(Vector2 { X: l, Y: t }, Vector2 { X: r, Y: b }, c0, c1)
    }
    fn layout(&self, fmt: &IDWriteTextFormat, s: &str) -> IDWriteTextLayout {
        unsafe { self.dw.CreateTextLayout(&wide(s), fmt, 4000.0, 100.0).unwrap() }
    }
    fn width(&self, fmt: &IDWriteTextFormat, s: &str) -> f32 {
        let k = (fkey(fmt), s.to_string());
        if let Some(v) = self.cache.borrow().width.get(&k) { return *v; }
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { let _ = self.layout(fmt, s).GetMetrics(&mut m); }
        let mut c = self.cache.borrow_mut();
        if c.width.len() > 400 { c.width.clear(); }
        c.width.insert(k, m.widthIncludingTrailingWhitespace);
        m.widthIncludingTrailingWhitespace
    }
    /// Arriba de la caja de texto para que la mitad de la altura de mayúscula caiga en el centro.
    fn text_top(&self, fmt: &IDWriteTextFormat) -> f32 {
        let key = (fkey(fmt), (self.s * 1000.0).round() as u32);
        if let Some(v) = self.cache.borrow().base.get(&key) { return *v; }
        let v = unsafe {
            let mut lines = [DWRITE_LINE_METRICS::default()];
            let mut n = 0u32;
            let _ = self.layout(fmt, "H").GetLineMetrics(Some(&mut lines), &mut n);
            let baseline = lines[0].baseline;
            let mut cap = fmt.GetFontSize() * 0.7;
            let mut name = [0u16; 64];
            if fmt.GetFontFamilyName(&mut name).is_ok() {
                let mut coll = None;
                if self.dw.GetSystemFontCollection(&mut coll, false).is_ok() {
                    if let Some(coll) = coll {
                        let (mut idx, mut found) = (0u32, windows::core::BOOL(0));
                        if coll.FindFamilyName(PCWSTR(name.as_ptr()), &mut idx, &mut found).is_ok() && found.as_bool() {
                            if let Ok(font) = coll.GetFontFamily(idx).and_then(|f| f.GetFirstMatchingFont(fmt.GetFontWeight(), fmt.GetFontStretch(), fmt.GetFontStyle())) {
                                let mut m = DWRITE_FONT_METRICS::default();
                                font.GetMetrics(&mut m);
                                cap = m.capHeight as f32 / m.designUnitsPerEm as f32 * fmt.GetFontSize();
                            }
                        }
                    }
                }
            }
            // la línea base cae en una fila física exacta
            ((self.h / 2.0 + cap / 2.0) * self.s).round() / self.s - baseline
        };
        self.cache.borrow_mut().base.insert(key, v);
        v
    }
    /// Caja de tinta de un glifo, para centrar iconos y letras sueltas al píxel.
    fn ink(&self, fmt: &IDWriteTextFormat, s: &str) -> [f32; 4] {
        let k = (fkey(fmt), s.to_string());
        if let Some(v) = self.cache.borrow().ink.get(&k) { return *v; }
        let v = unsafe {
            let l = self.layout(fmt, s);
            let o = l.GetOverhangMetrics().unwrap_or_default();
            let (left, top) = (-o.left, -o.top);
            [left, top, 4000.0 + o.right - left, 100.0 + o.bottom - top]
        };
        self.cache.borrow_mut().ink.insert(k, v);
        v
    }
    fn draw_at(&self, fmt: &IDWriteTextFormat, s: &str, x: f32, y: f32, b: &ID2D1Brush, shadow: Option<&ID2D1Brush>) {
        // Ajuste a la rejilla física: sin medios píxeles, texto más nítido
        let x = (x * self.s).round() / self.s;
        // Misma caja que antes (4000 × 100) pero con la maquetación guardada: DrawText la rehacía cada vez
        let lay = self.cached_layout(fmt, s);
        unsafe {
            if let Some(sb) = shadow {
                self.rt.DrawTextLayout(Vector2 { X: x, Y: y + 1.0 }, &lay, sb, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            // Sin sombra, los emojis salen en color (con sombra, la fuente de color la pintaría también)
            let opt = if shadow.is_none() { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT } else { D2D1_DRAW_TEXT_OPTIONS_NONE };
            self.rt.DrawTextLayout(Vector2 { X: x, Y: y }, &lay, b, opt);
        }
    }
    /// Texto con su altura de mayúscula centrada en la barra: todos comparten línea base.
    fn text(&self, fmt: &IDWriteTextFormat, s: &str, x: f32, b: &ID2D1Brush, shadow: Option<&ID2D1Brush>) {
        self.draw_at(fmt, s, x, self.text_top(fmt), b, shadow);
    }
    /// Glifo centrado por su tinta en una caja de ancho `w` que empieza en `x`.
    fn glyph(&self, fmt: &IDWriteTextFormat, g: &str, x: f32, w: f32, b: &ID2D1Brush, shadow: Option<&ID2D1Brush>) {
        let [l, t, iw, ih] = self.ink(fmt, g);
        let y = ((self.h / 2.0 - ih / 2.0 - t) * self.s).round() / self.s;
        self.draw_at(fmt, g, x + (w - iw) / 2.0 - l, y, b, shadow);
    }
    /// Ancho de un texto con cifras que cambian (reloj, cuenta atrás, porcentajes): se mide con todas las
    /// cifras a «0». En Segoe UI Variable el «1» es más estrecho que el resto, y medir el texto real hacía
    /// que la isla y los iconos se movieran un píxel cada segundo (o cada minuto, con el reloj).
    fn width_num(&self, fmt: &IDWriteTextFormat, s: &str) -> f32 { self.width(fmt, &num_mask(s)) }
    fn snap(&self, v: f32) -> f32 { (v * self.s).round() / self.s }
    /// Píldora con bordes en píxeles físicos exactos y trazo de 1 px real.
    fn pill(&self, r: D2D_RECT_F, fill: &ID2D1Brush, border: Option<&ID2D1Brush>) { self.pill_r(r, fill, border, None) }
    /// Igual, con otro radio (la isla «redondeada»).
    fn pill_r(&self, r: D2D_RECT_F, fill: &ID2D1Brush, border: Option<&ID2D1Brush>, radio: Option<f32>) {
        let r = rect(self.snap(r.left), self.snap(r.top), self.snap(r.right), self.snap(r.bottom));
        let rad = radio.unwrap_or((r.bottom - r.top) / 2.0).min((r.bottom - r.top) / 2.0);
        let px = 1.0 / self.s;
        unsafe {
            self.rt.FillRoundedRectangle(&rrect(r, rad), fill);
            if let Some(b) = border {
                let i = rect(r.left + px / 2.0, r.top + px / 2.0, r.right - px / 2.0, r.bottom - px / 2.0);
                self.rt.DrawRoundedRectangle(&rrect(i, rad - px / 2.0), b, px, None);
            }
        }
    }
    /// Carátula recortada en círculo (`radius` = None) o cuadrado redondeado.
    fn art(&self, bmp: &ID2D1Bitmap, x: f32, y: f32, size: f32, radius: Option<f32>) {
        unsafe {
            let Ok(br) = self.rt.CreateBitmapBrush(bmp, None, None) else { return };
            let s = size / ART_PX as f32;
            br.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: x, M32: y });
            let r = rect(x, y, x + size, y + size);
            match radius {
                None => {
                    let e = D2D1_ELLIPSE { point: Vector2 { X: x + size / 2.0, Y: y + size / 2.0 }, radiusX: size / 2.0, radiusY: size / 2.0 };
                    self.rt.FillEllipse(&e, &br);
                }
                Some(rad) => self.rt.FillRoundedRectangle(&rrect(r, rad), &br),
            }
        }
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        GFX.with(|g| {
            let mut g = g.borrow_mut();
            let Some(g) = g.as_mut() else { return };
            let scale = scale_of(hwnd);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            if g.target.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    ..Default::default()
                };
                let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width: (rc.right - rc.left) as u32, height: (rc.bottom - rc.top) as u32 },
                    // Conservar el contenido permite redibujar solo el ecualizador
                    presentOptions: D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS,
                };
                g.target = g.factory.CreateHwndRenderTarget(&props, &hp).ok();
                if let Some(t) = &g.target {
                    t.SetDpi(96.0 * scale, 96.0 * scale);
                    // Escala de grises: ClearType deja halos sobre fondo transparente
                    t.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                }
                // Todo bitmap pertenece a su superficie: con una nueva, los viejos hacen fallar cada EndDraw
                g.art = None; g.avatar = None; g.hud_bmp = None; g.shelf_bmps = (u64::MAX, Vec::new());
            }
            let Some(rt) = g.target.clone() else { return };
            let media = MEDIA.lock().unwrap().clone();
            // Sube la carátula a la GPU solo cuando cambia
            if let Some(m) = &media {
                if g.art.as_ref().map(|a| a.0) != Some(m.art_ver) {
                    let mut tint = None;
                    g.art = ART.lock().unwrap().as_ref().filter(|a| a.0 == m.art_ver).and_then(|(v, bytes)| {
                        tint = Some(art_tint(bytes));
                        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                        rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(bytes.as_ptr() as _), ART_PX * 4, &bp).ok().map(|b| (*v, b))
                    });
                    // Carátula nueva: entra con un "pop" y la isla toma su color
                    match tint { Some(t) => { if t != g.art_tint { g.art_at = Instant::now(); } g.art_tint = t; } None => g.art_tint = [1.0; 3] }
                }
            }

            let w = (rc.right - rc.left) as f32 / scale;
            let h = BAR_H;
            let p = Painter { rt: &rt, dw: &g.dwrite, cache: &g.wcache, h, s: scale };
            let mut eq_rect = None;
            // ---- Paleta (medida sobre la referencia) ----
            // Tinta de la barra: texto blanco sobre fondos oscuros; casi negro sobre fondos claros (con
            // un fundido al cambiar). La isla va siempre en blanco: su cápsula es negra.
            let bk = BAR_INK.with(|c| {
                // Con la barra sólida (ventana maximizada) el fondo es oscuro: tinta blanca
                let to = if BAR_LIGHT.load(Ordering::Relaxed) && !(MAXED.load(Ordering::Relaxed) && solid_bar()) { 1.0 } else { 0.0 };
                let mut v = c.get();
                let step = (g.last_frame.elapsed().as_secs_f32()).min(1.0 / 30.0);
                if (to - v).abs() > 0.004 { v += (to - v) * (1.0 - (-step / 0.18).exp()); } else { v = to; }
                c.set(v);
                v
            });
            let ink_moving = bk > 0.0 && bk < 1.0;
            let ic = |a: f32| popup::ink_color(bk, a);
            let (bar_white, bar_soft, bar_dim) = (p.brush(ic(0.96)), p.brush(ic(0.86)), p.brush(ic(0.52)));
            // Sombra bajo el texto: oscura con tinta blanca, un halo claro muy suave con tinta oscura
            let bar_shadow = p.brush(rgba(bk, bk, bk, 0.26 * (1.0 - bk) + 0.08 * bk));
            let (isl_white, isl_soft, isl_dim, isl_shadow) = (p.brush(rgba(1.0, 1.0, 1.0, 0.96)), p.brush(rgba(1.0, 1.0, 1.0, 0.86)), p.brush(rgba(1.0, 1.0, 1.0, 0.52)), p.brush(rgba(0.0, 0.0, 0.0, 0.38)));
            let (white, soft, dim, shadow) = (bar_white.clone(), bar_soft.clone(), bar_dim.clone(), bar_shadow.clone());
            let black = p.brush(rgba(0.0, 0.0, 0.0, 1.0));
            let hover_b = p.brush(ic(0.13));
            let sep = p.brush(ic(0.12));
            let sh = Some(&shadow);
            let mut hits: Vec<(D2D_RECT_F, Act)> = Vec::new();
            let py = (h - PILL_H) / 2.0;
            let pb = py + PILL_H;
            let cy = h / 2.0;
            // Cristal: degradado vertical (arriba algo más claro) + borde con luz arriba
            // Con tinta oscura, las píldoras son de cristal claro
            let mx = |a: f32, b: f32| a + (b - a) * bk;
            let glass = p.vgrad(py, pb, rgba(mx(0.16, 0.98), mx(0.17, 0.98), mx(0.19, 0.99), mx(0.66, 0.62)), rgba(mx(0.05, 0.93), mx(0.055, 0.93), mx(0.065, 0.95), mx(0.70, 0.66)));
            let edge = p.vgrad(py, pb, ic(0.20), ic(0.06));
            let (sy, sb) = (py + 3.0, pb - 3.0); // sub-píldoras de 24
            let sub_fill = p.vgrad(sy, sb, ic(0.09), ic(0.045));
            let sub_edge = p.vgrad(sy, sb, ic(0.16), ic(0.05));
            // Borde de luz de la isla: su brillo, el del cristal elegido
            let kb = cristal::actual().borde();
            let isl_edge = p.vgrad(py, pb, rgba(1.0, 1.0, 1.0, (0.14 * kb).min(1.0)), rgba(1.0, 1.0, 1.0, 0.03 * kb));

            // ---- Reloj de animación: un paso por fotograma, con dt acotado (tras un rato quieta no salta)
            let now = Instant::now();
            let dt = crate::card::paso((now - g.last_frame).as_secs_f32().min(1.0 / 30.0));
            g.last_frame = now;
            let mut animating = ink_moving;
            let mut born = std::mem::take(&mut g.born);
            let mut seen: Vec<&'static str> = Vec::new();
            // Elemento opcional que aparece: devuelve 0..1 (fundido y ancho)
            let mut appear = |key: &'static str, animating: &mut bool| -> f32 {
                seen.push(key);
                let t0 = *born.entry(key).or_insert(now);
                let k = ease_out(t0.elapsed().as_secs_f32() / 0.30);
                if k < 1.0 { *animating = true; }
                k
            };
            // Movimiento reducido (Windows: «Efectos de animación» apagados): nada se desplaza, encoge ni rebota;
            // solo quedan los fundidos. Antes la barra lo ignoraba (la isla incluso se sacudía al acabar el temporizador)
            let reduced = deskv3::reduced();
            // Entrada de la barra al arrancar: baja 6 px y aparece
            let intro = if reduced { 1.0 } else { ease_out(g.t0.elapsed().as_secs_f32() / 0.45) };
            if intro < 1.0 { animating = true; }
            let base = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -(1.0 - intro) * 6.0 };

            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            rt.SetTransform(&base);
            // La barra de una pantalla donde no se trabaja, atenuada (como macOS)
            {
                let to = if hwnd != bar_hwnd() && !pantallas::otras().is_empty() { pantallas::ATENUAR[pantallas::atenuar()].1 } else { 1.0 };
                let d = to - g.dim_k;
                if d.abs() > 0.004 { g.dim_k += d * (1.0 - (-dt / 0.2).exp()); animating = true; } else { g.dim_k = to; }
            }
            popup::push_alpha(&rt, intro * g.dim_k);

            // Sombra suave de arriba abajo para que el texto se lea sobre cualquier fondo
            let vk = baritems::VELOS[baritems::velo()].1;
            if vk > 0.0 {
                let a = ((0.30 * (1.0 - bk) + 0.22 * bk) * vk).min(0.85);
                // Teñido del acento: el tono del acento llevado hacia la tinta de fondo (oscuro o claro), para que
                // siga leyéndose el texto
                let (r, g2, b) = if baritems::velo_color() == 1 {
                    let c = profiles::accent(1.0);
                    let m = |v: f32| v * 0.55 + bk * 0.45;
                    (m(c.r), m(c.g), m(c.b))
                } else { (bk, bk, bk) };
                let veil = p.vgrad(0.0, h, rgba(r, g2, b, a), rgba(r, g2, b, 0.0));
                rt.FillRectangle(&rect(-1.0, -8.0, w + 1.0, h), &veil);
            }
            // Con una ventana maximizada, la barra se vuelve sólida y se une a ella (como macOS con apps a pantalla
            // completa); vuelve a ser transparente sobre el escritorio
            {
                let to = if MAXED.load(Ordering::Relaxed) && solid_bar() && hwnd == bar_hwnd() { 1.0 } else { 0.0 };
                let d = to - g.solid_k;
                if d.abs() > 0.004 { g.solid_k += d * (1.0 - (-dt / 0.14).exp()); animating = true; } else { g.solid_k = to; }
                if g.solid_k > 0.004 {
                    let k = g.solid_k;
                    rt.FillRectangle(&rect(-1.0, -8.0, w + 1.0, h + 1.0), &p.brush(rgba(0.075, 0.075, 0.085, 0.94 * k)));
                    let line = if bar_bottom() { rect(0.0, 0.0, w, 1.0 / scale) } else { rect(0.0, h - 1.0 / scale, w, h) };
                    rt.FillRectangle(&line, &p.brush(rgba(1.0, 1.0, 1.0, 0.07 * k)));
                }
            }

            // ============ IZQUIERDA: estilo menú de macOS (sin píldora, texto sobre la barra) ============
            // Logo de Windows suelto, en el lugar de la manzana
            let mut x = 14.0;
            let (sq, gap) = (6.3_f32, 1.4_f32);
            let logo_w = sq * 2.0 + gap;
            let l0 = p.snap(x + 6.0);
            let t0 = p.snap(cy - logo_w / 2.0);
            // Cada borde en un píxel físico exacto: los cuatro cuadrados iguales y nítidos
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let l = p.snap(l0 + dx * (sq + gap));
                let t = p.snap(t0 + dy * (sq + gap));
                let (r, b) = (p.snap(l + sq), p.snap(t + sq));
                rt.FillRoundedRectangle(&rrect(rect(l, t + 1.0, r, b + 1.0), 0.8), &shadow);
                rt.FillRoundedRectangle(&rrect(rect(l, t, r, b), 0.8), &white);
            }
            hits.push((rect(x - 2.0, sy, x + logo_w + 14.0, sb), Act::Logo));
            x += logo_w + 26.0;
            // Lo que va a la izquierda (el nombre de la app, por defecto) empieza aquí: se pinta con la derecha
            let left_x0 = x;
            let (white, soft, dim, shadow) = (isl_white.clone(), isl_soft.clone(), isl_dim.clone(), isl_shadow.clone());
            let sh = Some(&shadow);
            // ============ ISLA CENTRAL REACTIVA: música, temporizador y avisos (volumen, brillo, cargador) ============
            let ytm_red = p.brush(rgba(1.0, 0.0, 0.2, 1.0));
            let orange = p.brush(rgba(1.0, 0.62, 0.22, 1.0));
            let green = p.brush(rgba(0.30, 0.85, 0.45, 1.0));
            let red = p.brush(rgba(1.0, 0.36, 0.33, 1.0));
            // Logo de YouTube Music: círculo rojo, anillo blanco y triángulo de reproducir
            let yt_logo = |cx: f32, cyy: f32, r: f32| {
                let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cyy }, radiusX: r, radiusY: r };
                rt.FillEllipse(&e, &ytm_red);
                let ring = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cyy }, radiusX: r * 0.6, radiusY: r * 0.6 };
                rt.DrawEllipse(&ring, &white, r * 0.13, None);
                if let Ok(tri) = g.factory.CreatePathGeometry() {
                    if let Ok(sk) = tri.Open() {
                        sk.BeginFigure(Vector2 { X: cx - r * 0.2, Y: cyy - r * 0.3 }, D2D1_FIGURE_BEGIN_FILLED);
                        sk.AddLines(&[Vector2 { X: cx - r * 0.2, Y: cyy + r * 0.3 }, Vector2 { X: cx + r * 0.32, Y: cyy }]);
                        sk.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sk.Close();
                        rt.FillGeometry(&tri, &white, None);
                    }
                }
            };
            let hud = live::current();
            // Miniatura de la última captura (se sube a la GPU una vez)
            if hud == Some(live::Hud::Shot) {
                let lf = live::LAST_FILE.lock().unwrap().clone();
                if let Some((_, Some(px), v)) = lf {
                    if g.hud_bmp.as_ref().map(|b| b.0) != Some(v) {
                        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                        g.hud_bmp = rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(px.as_ptr() as _), ART_PX * 4, &bp).ok().map(|b| (v, b));
                    }
                }
            }
            if let Some(hh) = hud { g.last_hud = Some(hh); }
            let timer = live::timer_left();
            // El cronómetro ocupa el sitio del temporizador cuando no hay ninguno
            let crono = if timer.is_none() { relojes::crono() } else { None };
            let call = live::CALL.lock().unwrap().clone();
            let dl = live::DL.lock().unwrap().clone();
            let act = actividad::actual();
            // El temporizador (y la llamada) repintan cada segundo mientras corren
            if (timer.is_some() || crono.is_some() || call.is_some()) != g.count_on {
                g.count_on = timer.is_some() || crono.is_some() || call.is_some();
                if g.count_on { SetTimer(Some(hwnd), TIMER_COUNT, 1000, None); } else { let _ = KillTimer(Some(hwnd), TIMER_COUNT); }
            }
            // Repintado justo cuando caduca el aviso
            if let Some(until) = (*live::HUD.lock().unwrap()).map(|x| x.1) {
                let ms = until.saturating_duration_since(now).as_millis() as u32 + 30;
                SetTimer(Some(hwnd), TIMER_HUD, ms, None);
            }
            let mode = match (hud, &media, timer) {
                (Some(hh), _, _) => Mode::Hud(hh),
                // Una llamada manda sobre la música y el temporizador (como en el iPhone)
                _ if call.is_some() => Mode::Call,
                // Una actividad (`glassbar activity`) la ha pedido alguien a propósito: va antes que la música
                _ if act.is_some() => Mode::Act,
                (None, Some(_), _) => Mode::Media,
                (None, None, Some(_)) => Mode::Timer,
                (None, None, None) if crono.is_some() => Mode::Timer,
                // Descarga en curso: cuando no hay música ni temporizador (al empezar se avisa siempre)
                (None, None, None) if dl.is_some() => Mode::Dl,
                (None, None, None) if !live::SHELF.lock().unwrap().is_empty() => Mode::Shelf,
                _ => Mode::Idle,
            };
            if mode.key() != g.isl_mode.key() { g.isl_prev = Some(g.isl_mode); g.isl_mode_at = now; }
            g.isl_mode = mode;
            let mode_k = ease_out(g.isl_mode_at.elapsed().as_secs_f32() / 0.24);
            if mode_k >= 1.0 { g.isl_prev = None; } else { animating = true; }
            // Barra del aviso: se desliza hasta el valor nuevo
            let hud_target = match hud.or(g.last_hud) {
                Some(live::Hud::Volume(v, m)) => if m { 0.0 } else { v },
                Some(live::Hud::Bright(b)) => b,
                Some(live::Hud::Power(pc, _)) | Some(live::Hud::LowBat(pc)) | Some(live::Hud::Claude(pc)) | Some(live::Hud::Codex(pc)) | Some(live::Hud::Mem(pc)) | Some(live::Hud::Cpu(pc)) | Some(live::Hud::Disk(pc)) => pc as f32 / 100.0,
                Some(live::Hud::Full) => 1.0,
                _ => 0.0,
            };
            if (g.hud_val - hud_target).abs() > 0.002 { g.hud_val += (hud_target - g.hud_val) * (1.0 - (-dt / 0.07).exp()); animating = true; } else { g.hud_val = hud_target; }
            // El color de la isla se funde suavemente hacia el de la carátula
            {
                let k = 1.0 - (-dt / 0.35).exp();
                let mut moving = false;
                for i in 0..3 { let d = g.art_tint[i] - g.tint_now[i]; if d.abs() > 0.004 { g.tint_now[i] += d * k; moving = true; } else { g.tint_now[i] = g.art_tint[i]; } }
                if moving { animating = true; }
            }
            // Pop de la carátula nueva y "hinchado" de la barra de volumen al cambiar
            // Reproducir/pausa: el botón da un pequeño "pop" al cambiar de estado
            let playing_now = media.as_ref().is_some_and(|m| m.playing);
            if g.play_state.0 != playing_now { g.play_state = (playing_now, now); }
            let play_pop = { let e = g.play_state.1.elapsed().as_secs_f32(); if e < 0.35 && !reduced { animating = true; 0.6 + 0.4 * ease_back(e / 0.35) } else { 1.0 } };
            let art_pop = { let e = g.art_at.elapsed().as_secs_f32(); if e < 0.45 && !reduced { animating = true; 0.72 + 0.28 * ease_back(e / 0.45) } else { 1.0 } };
            let bump = live::VOL_BUMP.lock().unwrap().map(|t| t.elapsed().as_secs_f32()).filter(|e| *e < 0.4 && !reduced).map(|e| { animating = true; 1.0 - ease_out(e / 0.4) }).unwrap_or(0.0);
            // Puntos de escritorios: la píldora activa se desliza a su sitio
            if let Some(live::Hud::Desk(i, _)) = hud {
                let tx = (i as f32 - 1.0) * 12.0;
                if g.desk_x < -0.5 { g.desk_x = (live::DESK_FROM.load(Ordering::Relaxed).max(1) as f32 - 1.0) * 12.0; }
                let d = tx - g.desk_x;
                if d.abs() > 0.2 && !reduced { g.desk_x += d * (1.0 - (-dt / 0.06).exp()); animating = true; } else { g.desk_x = tx; }
            } else if g.isl_prev.is_none() { g.desk_x = -1.0; }

            // Sitio de la isla: lo que deja libre el centro entre el nombre de la app y el primer icono de la
            // derecha (medidos en el fotograma anterior), con un margen y los puntos de cámara/micro. En
            // pantallas estrechas o con escala (1280 DIP de ancho a 150 %) la isla desplegada con una canción
            // larga se metía por debajo de los iconos de la derecha
            let room = {
                let dots = [live::CAM.load(Ordering::Relaxed), live::MIC.load(Ordering::Relaxed), live::enfoque().is_some()].iter().filter(|x| **x).count() as f32 * 10.0
                    + if live::GRABA.lock().unwrap().is_some() { 46.0 } else { 0.0 };
                let sides: Vec<(f32, f32)> = g.hits.iter().filter(|(_, a)| a.on_bar()).map(|(r, _)| (r.left, r.right)).collect();
                island_room(w, &sides, 12.0 + dots)
            };
            // Anchos (compacta, desplegada) de cada modo
            let count = timer.map(|(l, _)| live::mmss(l)).or(crono.map(|(s, _)| live::mmss(s))).unwrap_or_default();
            let count_w = if count.is_empty() { 0.0 } else { p.width_num(&g.f.title, &count) };
            let ctrl_w = 3.0 * 26.0;
            let (title, artist) = media.as_ref().map(|m| (trunc(&m.title, 34), trunc(&m.artist, 22))).unwrap_or_default();
            // Con la letra sincronizada encendida, la línea que suena ocupa el sitio del artista
            let artist = media.as_ref().and_then(|m| {
                let (pos, dur) = media_secs(m.playing)?;
                letras::linea(&m.title, &m.artist, pos, dur).map(|l| trunc(&l, 40))
            }).unwrap_or(artist);
            // Si no cabe, título y artista se recortan con «…» al ancho que queda (el artista cede antes)
            let (title, artist) = {
                let fixed = 4.0 + 22.0 + 10.0 + 12.0 + ctrl_w + 4.0;
                let tw = p.width(&g.f.title, &title);
                let aw = if artist.is_empty() { 0.0 } else { p.width(&g.f.small, &artist) };
                let (tm, am) = text_budget(room - fixed, tw, aw);
                let t = if tm < tw { card::ellipsize(&title, tm, |s| p.width(&g.f.title, s)) } else { title };
                let a = if am <= 0.0 { String::new() } else if am < aw { card::ellipsize(&artist, am, |s| p.width(&g.f.small, s)) } else { artist };
                (t, a)
            };
            let media_full = {
                let tw = p.width(&g.f.title, &title);
                let aw2 = if artist.is_empty() { 0.0 } else { 8.0 + p.width(&g.f.small, &artist) };
                4.0 + 22.0 + 10.0 + tw + aw2 + 12.0 + ctrl_w + 4.0
            };
            let media_compact = if timer.is_some() || crono.is_some() { 4.0 + 22.0 + 12.0 + count_w + 13.0 } else { 4.0 + 22.0 + 12.0 + 22.0 + 13.0 };
            let timer_compact = 12.0 + 16.0 + 10.0 + count_w + 14.0;
            let pomo = live::POMO.load(Ordering::Relaxed);
            let timer_lbl: String = match pomo { 1 => i18n::t("Concentración").into(), 2 => i18n::t("Descanso").into(), _ if crono.is_some() => i18n::t("Cronómetro").into(), _ => relojes::etiqueta() };
            let timer_lbl = timer_lbl.as_str();
            let pomo_dots = if pomo != 0 { 4.0 * 7.0 + 6.0 } else { 0.0 };
            let timer_full = timer_compact + p.width(&g.f.small, timer_lbl) + 8.0 + pomo_dots + 30.0;
            const HUD_W: f32 = 250.0;
            // Bandeja de archivos: iconos subidos a la GPU solo cuando cambia
            let shelf_n = live::SHELF.lock().unwrap().len();
            let sv = live::SHELF_VER.load(Ordering::Relaxed);
            if g.shelf_bmps.0 != sv {
                let shelf = live::SHELF.lock().unwrap().clone();
                let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                g.shelf_bmps = (sv, shelf.iter().map(|(_, px)| px.as_ref().and_then(|px| rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(px.as_ptr() as _), ART_PX * 4, &bp).ok())).collect());
            }
            let shelf_cnt = shelf_n.to_string();
            let shelf_compact = 12.0 + 16.0 + 8.0 + p.width(&g.f.title, &shelf_cnt) + 14.0;
            let shelf_full = 12.0 + 16.0 + 10.0 + shelf_n as f32 * 30.0 + 6.0 + 26.0 + 4.0 + 26.0 + 8.0;
            // Llamada: icono verde y el tiempo; al pasar el ratón, la app y el botón del micro
            let call_txt = call.as_ref().map(|c| live::mmss(c.2.elapsed().as_secs() as u32)).unwrap_or_default();
            let call_name = call.as_ref().map(|c| trunc(&c.0, 24)).unwrap_or_default();
            let call_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &call_txt) + 14.0;
            let call_full = call_compact + p.width(&g.f.small, &call_name) + 10.0 + 26.0 + 6.0;
            // Descarga: flecha y lo bajado; al pasar el ratón, el nombre, la velocidad y una barra que se mueve
            let dl_amt = dl.as_ref().map(|d| live::human_bytes(d.1 as f64)).unwrap_or_default();
            let dl_info = dl.as_ref().map(|d| format!("{} · {}/s", trunc(&d.0, 26), live::human_bytes(d.2 as f64))).unwrap_or_default();
            let dl_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &dl_amt) + 14.0;
            let dl_full = (dl_compact + p.width_num(&g.f.small, &dl_info) + 16.0).max(dl_compact + 120.0);
            // Actividad: el porcentaje (o el título si no se sabe); al pasar el ratón, el título y su barra
            let act_amt = act.as_ref().map(|a| a.1.map(|p| format!("{}%", (p * 100.0).round() as u32)).unwrap_or_else(|| trunc(&a.0, 18))).unwrap_or_default();
            let act_info = act.as_ref().filter(|a| a.1.is_some()).map(|a| trunc(&a.0, 30)).unwrap_or_default();
            let act_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &act_amt) + 14.0;
            let act_full = (act_compact + p.width(&g.f.small, &act_info) + 16.0).max(act_compact + 120.0);
            let hud_dots = |h: live::Hud| match h { live::Hud::Desk(_, t) => 14.0 + t as f32 * 12.0, live::Hud::Face(_) => 14.0 + 2.0 * 12.0, live::Hud::Mem(_) | live::Hud::Cpu(_) => 26.0, _ => 0.0 };
            // Partes del aviso con el texto recortado con «…» si no cabe en el sitio de la isla
            let hud_fit = |h: live::Hud| -> (&'static str, String, bool) {
                let (gl, l, bar) = hud_parts(h);
                let fixed = if bar { 38.0 + 16.0 + 84.0 + 10.0 + p.width(&g.f.title, "100%") + 14.0 } else { 38.0 + 18.0 + hud_dots(h) };
                let l = if p.width(&g.f.title, &l) > room - fixed { card::ellipsize(&l, (room - fixed).max(24.0), |s| p.width(&g.f.title, s)) } else { l };
                (gl, l, bar)
            };
            let mode_size = |m: Mode| -> (f32, f32) {
                let (c, f) = match m { Mode::Idle => (0.0, 0.0), Mode::Shelf => (shelf_compact, shelf_full), Mode::Call => (call_compact, call_full), Mode::Dl => (dl_compact, dl_full), Mode::Act => (act_compact, act_full), Mode::Media => (media_compact, media_full), Mode::Timer => (timer_compact, timer_full), Mode::Hud(h) => {
                    let (_, l, bar) = hud_fit(h);
                    // Con barra: texto + hueco + barra (84) + hueco + porcentaje, para que nunca se pisen
                    let w = if bar { (38.0 + p.width(&g.f.title, &l) + 16.0 + 84.0 + 10.0 + p.width(&g.f.title, "100%") + 14.0).max(HUD_W) } else { (38.0 + p.width(&g.f.title, &l) + 18.0 + hud_dots(h)).max(170.0) }; (w, w) } };
                // Nunca más ancha que su sitio (lo que aún no quepa queda recortado por la propia isla)
                (c.min(room), f.min(room).max(c.min(room)))
            };
            let (compact_w, full_w) = mode_size(mode);
            // El destello de carga necesita fotogramas mientras se ve
            if matches!(hud, Some(live::Hud::Power(_, true) | live::Hud::LowBat(_) | live::Hud::Mic(true) | live::Hud::Mem(_) | live::Hud::Net(false))) { animating = true; }
            // Pulsar la isla la hunde un pelín (respuesta táctil)
            let pressed_k = if g.pressed.is_some_and(|a| a.in_island()) && g.isl_hover { 0.965 } else { 1.0 };
            // Desplegada y sonando: se repinta cada segundo para que avance el progreso
            if mode == Mode::Media && (g.isl_hover || g.expand_until.is_some_and(|t| now < t)) && media.as_ref().is_some_and(|m| m.playing) {
                SetTimer(Some(hwnd), TIMER_PROG, 1000, None);
            }
            let expanded = match mode {
                Mode::Media => g.isl_hover || g.expand_until.is_some_and(|t| now < t),
                Mode::Timer | Mode::Shelf | Mode::Call | Mode::Dl | Mode::Act => g.isl_hover,
                Mode::Hud(_) => true,
                Mode::Idle => false,
            };
            g.isl_target = if expanded { full_w } else { compact_w };
            // Muelle suave: rápido al principio y frenando al llegar, como en macOS
            // Muelle con un pelín de rebote al llegar (como la Dynamic Island)
            let d = g.isl_target - g.isl_w;
            // Con movimiento reducido, el ancho nuevo al momento (el contenido cambia con su fundido)
            if reduced || (d.abs() < 0.3 && g.isl_v.abs() < 6.0) { g.isl_w = g.isl_target; g.isl_v = 0.0; } else {
                let (k, c) = (380.0_f32, 2.0 * 380.0_f32.sqrt() * 0.68);
                g.isl_v += (k * d - c * g.isl_v) * dt;
                g.isl_w += g.isl_v * dt;
                animating = true;
            }
            // Sin música ni avisos la isla desaparece: se encoge hasta 0 y se desvanece
            let iw = g.isl_w.max(0.0);
            let pill_a = (iw / 26.0).clamp(0.0, 1.0);
            // Fin del temporizador: la isla se sacude como una alarma (cada 1,6 s mientras se ve)
            let shake = if hud == Some(live::Hud::TimerDone) && !reduced {
                animating = true;
                let ph = g.isl_mode_at.elapsed().as_secs_f32() % 1.6;
                if ph < 0.55 { (ph * 42.0).sin() * 7.0 * (1.0 - ph / 0.55) } else { 0.0 }
            } else { 0.0 };
            // Deslizar para cambiar de canción: la isla da un empujón hacia ese lado y vuelve
            let nudge = { let e = g.nudge.1.elapsed().as_secs_f32(); if e < 0.4 && !reduced { animating = true; g.nudge.0 * 9.0 * (e / 0.4 * std::f32::consts::PI).sin() * (1.0 - e / 0.4) } else { 0.0 } };
            // Sitio: en el centro (como el notch), o pegada a lo de la izquierda o a lo de la derecha
            let ix = match baritems::isla_sitio() {
                0 => ((w - iw) / 2.0).round(),
                lado => {
                    let (mut fin_izq, mut ini_der) = (60.0_f32, w - 60.0);
                    for (r, a) in &g.hits {
                        if !a.on_bar() { continue; }
                        if r.right < w / 2.0 { fin_izq = fin_izq.max(r.right); } else if r.left > w / 2.0 { ini_der = ini_der.min(r.left); }
                    }
                    (if lado == 1 { fin_izq + 18.0 } else { ini_der - 18.0 - iw }).round()
                }
            } + shake + nudge;
            let ir = rect(ix, py, ix + iw, pb);
            g.isl_rect = ir;
            // 0 = compacta, 1 = desplegada del todo (según el ancho real de ahora)
            let open_t = |m: Mode| { let (c, f) = mode_size(m); if f > c + 1.0 { ((iw - c) / (f - c)).clamp(0.0, 1.0) } else { 0.0 } };
            // La tarjeta copia la isla tal cual está: le apunta cuánto está desplegada
            card::ISL_OPEN.store(match mode { Mode::Media | Mode::Timer => open_t(mode), _ => 0.0 }.to_bits(), Ordering::Relaxed);
            card::ISL_MODE.store(match mode { Mode::Idle => 0, Mode::Media => 1, Mode::Timer => 2, Mode::Shelf => 3, Mode::Hud(_) => 4, Mode::Call => 5, Mode::Dl | Mode::Act => 6 }, Ordering::Relaxed);
            // Con la tarjeta abierta, la isla la pinta ella (aquí solo se sigue midiendo)
            let card_owns = card::owns_island();
            // Mientras cambia de ancho se estira un poco a lo alto (como la Dynamic Island al transformarse)
            let sq = if reduced { 0.0 } else { (g.isl_v.abs() / 2200.0).min(1.0) * 2.5 };
            let ir_draw = rect(ir.left, ir.top - sq, ir.right, ir.bottom + sq);
            if pill_a > 0.01 && !card_owns {
                popup::push_alpha(&rt, pill_a);
                let forma = (baritems::isla_forma() == 1).then_some(9.0_f32);
                let borde = baritems::isla_borde();
                // Sonando: el borde de la isla brilla con el color de la carátula
                if !borde { p.pill_r(ir_draw, &black, None, forma); }
                else if mode == Mode::Media && media.as_ref().is_some_and(|m| m.playing) {
                    let tn = g.tint_now;
                    let te = p.vgrad(py, pb, rgba(tn[0], tn[1], tn[2], 0.42), rgba(tn[0], tn[1], tn[2], 0.08));
                    p.pill_r(ir_draw, &black, Some(&te), forma);
                } else if let Some(col) = match mode {
                    Mode::Hud(live::Hud::LowBat(_) | live::Hud::Net(false) | live::Hud::Mic(true)) => Some((1.0, 0.36, 0.33)),
                    Mode::Hud(live::Hud::TimerDone | live::Hud::Mem(_) | live::Hud::Cpu(_) | live::Hud::Disk(_)) => Some((1.0, 0.62, 0.22)),
                    Mode::Timer if timer.is_some_and(|(l, _)| l <= 10) && live::POMO.load(Ordering::Relaxed) == 0 => Some((1.0, 0.36, 0.33)),
                    _ => None,
                } {
                    // Alertas: el borde respira con el color del aviso
                    animating = true;
                    let beat = 0.5 + 0.5 * (g.t0.elapsed().as_secs_f32() * 3.2).sin();
                    let eb = p.vgrad(py, pb, rgba(col.0, col.1, col.2, 0.30 + 0.40 * beat), rgba(col.0, col.1, col.2, 0.10 + 0.15 * beat));
                    p.pill_r(ir_draw, &black, Some(&eb), forma);
                } else { p.pill_r(ir_draw, &black, Some(&isl_edge), forma); }
                rt.PopLayer();
            }
            rt.PushAxisAlignedClip(&rect(ix + 1.0, py, ix + iw - 1.0, pb), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let animating_cell = std::cell::Cell::new(false);
            // (el logotipo de Codex del aviso de la isla, creado antes: dentro de la isla solo se lee)
            if !g.logos.contains_key(&asistentes::Ia::Codex) { let l = asistentes::logo(&g.factory, asistentes::Ia::Codex); g.logos.insert(asistentes::Ia::Codex, l); }
            let draw_mode = |m: Mode, a: f32, live: bool, hits: &mut Vec<(D2D_RECT_F, Act)>, eq_rect: &mut Option<D2D_RECT_F>| {
                if a <= 0.01 { return; }
                popup::push_alpha(&rt, a);
                // Como en la Dynamic Island: el contenido nuevo crece desde el centro con un rebote suave,
                // el que se va se encoge un poco mientras se desvanece
                let sc = (if reduced { 1.0 } else if live { 0.86 + 0.14 * ease_back(mode_k) } else { 1.0 - 0.10 * (1.0 - a) }) * pressed_k;
                let icx = ix + iw / 2.0;
                let cmat = Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: icx * (1.0 - sc) + base.M31, M32: cy * (1.0 - sc) + base.M32 };
                rt.SetTransform(&cmat);
                match m {
                    // Sin nada que enseñar: la isla no está
                    Mode::Idle => {}
                    Mode::Media => if let Some(mi) = &media {
                        let t = open_t(Mode::Media);
                        let ax = ix + 4.0;
                        match &g.art {
                            // Carátula redonda (como un disco), que entra con su "pop" al cambiar de canción
                            Some((_, bmp)) => { let s = 22.0 * art_pop; p.art(bmp, ax + (22.0 - s) / 2.0, cy - s / 2.0, s, None) }
                            None => yt_logo(ax + 11.0, cy, 10.0),
                        }
                        // En compacta: ecualizador (o la cuenta atrás si hay temporizador); se desvanece al abrirse
                        if t < 0.5 {
                            let fade = 1.0 - t * 2.0;
                            if timer.is_some() || crono.is_some() {
                                let ob = p.brush(rgba(1.0, 0.62, 0.22, fade));
                                p.text(&g.f.title, &count, ix + iw - 13.0 - count_w, &ob, None);
                            } else {
                                let bx0 = ix + iw - 13.0 - 22.0;
                                // Ecualizador del color de la carátula (como la Dynamic Island)
                                let tn = g.tint_now;
                                let wb = p.brush(rgba(tn[0], tn[1], tn[2], 0.96 * fade));
                                draw_eq(&rt, &g.eq, bx0, cy, &wb);
                                if t == 0.0 && live && a >= 1.0 { *eq_rect = Some(rect(bx0 - 1.0, sy, bx0 + 24.0, sb)); }
                            }
                        }
                        // Desplegada: título, artista y controles (atenuados si la app no los permite)
                        if t > 0.35 {
                            let k = ((t - 0.35) / 0.65).clamp(0.0, 1.0);
                            let wa = p.brush(rgba(1.0, 1.0, 1.0, 0.96 * k));
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.52 * k));
                            let off = p.brush(rgba(1.0, 1.0, 1.0, 0.25 * k));
                            let tx = ax + 22.0 + 10.0 - (1.0 - k) * 10.0;
                            p.text(&g.f.title, &title, tx, &wa, None);
                            let tw = p.width(&g.f.title, &title);
                            if !artist.is_empty() { p.text(&g.f.small, &artist, tx + tw + 8.0, &da, None); }
                            // Progreso de la canción: una línea finísima bajo el título
                            if let Some(fr) = media_progress(mi.playing) {
                                let (l, r) = (tx, ix + iw - 4.0 - ctrl_w - 12.0);
                                if r > l + 20.0 {
                                    let yb = pb - 5.0;
                                    let tb = p.brush(rgba(1.0, 1.0, 1.0, 0.16 * k));
                                    rt.FillRoundedRectangle(&rrect(rect(l, yb - 1.0, r, yb + 1.0), 1.0), &tb);
                                    rt.FillRoundedRectangle(&rrect(rect(l, yb - 1.0, l + (r - l) * fr, yb + 1.0), 1.0), &da);
                                }
                            }
                            let mut bx = ix + iw - 4.0 - ctrl_w;
                            let play = if mi.playing { "\u{E769}" } else { "\u{E768}" };
                            for (gl, act, en) in [("\u{E892}", Act::Prev, mi.can_prev), (play, Act::Toggle, true), ("\u{E893}", Act::Next, mi.can_next)] {
                                let pp = if act == Act::Toggle { play_pop } else { 1.0 };
                                if pp < 0.999 { let (pcx, pcy) = (bx + 13.0, cy); rt.SetTransform(&(Matrix3x2 { M11: pp, M12: 0.0, M21: 0.0, M22: pp, M31: pcx * (1.0 - pp), M32: pcy * (1.0 - pp) } * cmat)); }
                                p.glyph(&g.f.icon_s, gl, bx, 26.0, if en { &wa } else { &off }, None);
                                if pp < 0.999 { rt.SetTransform(&cmat); }
                                if t > 0.9 && live && en { hits.push((rect(bx + 1.0, sy + 1.0, bx + 25.0, sb - 1.0), act)); }
                                bx += 26.0;
                            }
                            // Carátula y título: traen el reproductor al frente
                            if t > 0.9 && live { hits.push((rect(ix, py, ix + iw - 4.0 - ctrl_w, pb), Act::OpenPlayer)); }
                        }
                        // En compacta, un clic pausa o reanuda
                        if live { hits.push((ir, Act::Island)); }
                    },
                    Mode::Timer => {
                        let t = open_t(Mode::Timer);
                        // Anillo de progreso (como el temporizador de la Dynamic Island): se vacía según pasa el tiempo
                        let (rcx, rr) = (ix + 20.0, 7.5);
                        // Descanso en verde; los últimos 10 s de un temporizador normal, en rojo
                        let last10 = pomo == 0 && timer.is_some_and(|(l, _)| l <= 10);
                        let tc = if pomo == 2 { (0.30, 0.85, 0.45) } else if last10 { (1.0, 0.36, 0.33) } else { (1.0, 0.62, 0.22) };
                        let orange = p.brush(rgba(tc.0, tc.1, tc.2, 1.0));
                        let ring_bg = p.brush(rgba(tc.0, tc.1, tc.2, 0.25));
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy }, radiusX: rr, radiusY: rr }, &ring_bg, 2.2, None);
                        // El cronómetro da una vuelta al anillo por minuto
                        let ring = timer.map(|(l, t)| l as f32 / t.max(1) as f32).or(crono.map(|(s, _)| 1.0 - (s % 60) as f32 / 60.0));
                        if let Some(fr) = ring {
                            let fr = fr.clamp(0.0, 1.0);
                            if fr >= 0.999 {
                                rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy }, radiusX: rr, radiusY: rr }, &orange, 2.2, None);
                            } else if fr > 0.0 {
                                if let Ok(geo) = g.factory.CreatePathGeometry() {
                                    if let Ok(sk) = geo.Open() {
                                        let a = fr * std::f32::consts::TAU;
                                        let end = Vector2 { X: rcx + rr * a.sin(), Y: cy - rr * a.cos() };
                                        sk.BeginFigure(Vector2 { X: rcx, Y: cy - rr }, D2D1_FIGURE_BEGIN_HOLLOW);
                                        sk.AddArc(&D2D1_ARC_SEGMENT { point: end, size: D2D_SIZE_F { width: rr, height: rr }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if fr > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
                                        sk.EndFigure(D2D1_FIGURE_END_OPEN);
                                        let _ = sk.Close();
                                        rt.DrawGeometry(&geo, &orange, 2.2, g.round_cap.as_ref());
                                    }
                                }
                            }
                        }
                        // Los segundos ruedan hacia arriba al cambiar, como en el temporizador del iPhone
                        if g.timer_roll.borrow_mut().draw(&p, &rt, &cmat, &g.f.title, &count, ix + iw - 14.0 - count_w, sy, sb, &orange, None) { animating_cell.set(true); }
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.6 * k));
                            let lx = ix + 12.0 + 16.0 + 10.0;
                            p.text(&g.f.small, timer_lbl, lx, &da, None);
                            // Pomodoro: cuatro puntos, uno por bloque de concentración de la tanda
                            if pomo != 0 {
                                let done = live::POMO_DONE.load(Ordering::Relaxed) % 4;
                                let x0 = lx + p.width(&g.f.small, timer_lbl) + 10.0;
                                for j in 0..4u8 {
                                    let on = j < done || (j == done && pomo == 1);
                                    let al = if j == done && pomo == 1 { 0.55 + 0.45 * (g.t0.elapsed().as_secs_f32() * 2.0).sin().abs() } else if on { 1.0 } else { 0.22 };
                                    if j == done && pomo == 1 { animating_cell.set(true); }
                                    let e = D2D1_ELLIPSE { point: Vector2 { X: x0 + j as f32 * 7.0, Y: cy }, radiusX: 2.4, radiusY: 2.4 };
                                    rt.FillEllipse(&e, &p.brush(rgba(tc.0, tc.1, tc.2, al * k)));
                                }
                            }
                            let sx = ix + iw - 14.0 - count_w - 8.0 - 26.0;
                            let wa = p.brush(rgba(1.0, 1.0, 1.0, 0.96 * k));
                            p.glyph(&g.f.icon_s, "\u{E711}", sx, 26.0, &wa, None);
                            if t > 0.9 && live { hits.push((rect(sx + 1.0, sy + 1.0, sx + 25.0, sb - 1.0), Act::TimerStop)); }
                        }
                        if live { hits.push((ir, Act::TimerOpen)); }
                    }
                    Mode::Dl => {
                        let t = open_t(Mode::Dl);
                        let acc = profiles::accent(1.0);
                        // La flecha baja y vuelve, como en el icono de descargas de macOS. Solo desplegada (con
                        // fotogramas seguidos): en compacta la isla se repinta una vez por segundo y la flecha
                        // daba saltos sueltos; con movimiento reducido, quieta
                        let moving_dl = live && t > 0.3 && !reduced;
                        if moving_dl { animating_cell.set(true); }
                        let bob = if moving_dl { (g.t0.elapsed().as_secs_f32() * 3.0).sin() * 1.5 } else { 0.0 };
                        rt.SetTransform(&Matrix3x2 { M32: cmat.M32 + bob, ..cmat });
                        p.glyph(&g.f.icon_s, "\u{E896}", ix + 12.0, 16.0, &p.brush(acc), None);
                        rt.SetTransform(&cmat);
                        let aw = p.width_num(&g.f.title, &dl_amt);
                        let (x_c, x_o) = (ix + iw - 14.0 - aw, ix + 12.0 + 16.0 + 10.0);
                        p.text(&g.f.title, &dl_amt, x_c + (x_o - x_c) * t, &white, None);
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            p.text(&g.f.small, &dl_info, x_o + aw + 10.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.6 * k)), None);
                            // Barra sin final conocido: un tramo de luz que la recorre una y otra vez
                            let (bl, br, yb) = (x_o, ix + iw - 12.0, pb - 5.0);
                            rt.FillRoundedRectangle(&rrect(rect(bl, yb - 1.0, br, yb + 1.0), 1.0), &p.brush(rgba(1.0, 1.0, 1.0, 0.14 * k)));
                            let ph = (g.t0.elapsed().as_secs_f32() * 0.7).fract();
                            let seg = (br - bl) * 0.28;
                            let sx = bl - seg + (br - bl + seg) * ph;
                            rt.PushAxisAlignedClip(&rect(bl, yb - 2.0, br, yb + 2.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                            rt.FillRoundedRectangle(&rrect(rect(sx, yb - 1.0, sx + seg, yb + 1.0), 1.0), &p.brush(rgba(acc.r, acc.g, acc.b, k)));
                            rt.PopAxisAlignedClip();
                        }
                        if live { hits.push((ir, Act::DlOpen)); }
                    }
                    Mode::Act => {
                        let t = open_t(Mode::Act);
                        let acc = profiles::accent(1.0);
                        let prog = act.as_ref().and_then(|a| a.1);
                        p.glyph(&g.f.icon_s, "\u{E9F5}", ix + 12.0, 16.0, &p.brush(acc), None);
                        let aw = p.width_num(&g.f.title, &act_amt);
                        let (x_c, x_o) = (ix + iw - 14.0 - aw, ix + 12.0 + 16.0 + 10.0);
                        p.text(&g.f.title, &act_amt, x_c + (x_o - x_c) * t, &white, None);
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            p.text(&g.f.small, &act_info, x_o + aw + 10.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.6 * k)), None);
                            let (bl, br, yb) = (x_o, ix + iw - 12.0, pb - 5.0);
                            rt.FillRoundedRectangle(&rrect(rect(bl, yb - 1.0, br, yb + 1.0), 1.0), &p.brush(rgba(1.0, 1.0, 1.0, 0.14 * k)));
                            match prog {
                                Some(pr) => rt.FillRoundedRectangle(&rrect(rect(bl, yb - 1.0, bl + (br - bl) * pr, yb + 1.0), 1.0), &p.brush(rgba(acc.r, acc.g, acc.b, k))),
                                None => {
                                    // Sin final conocido: un tramo de luz que la recorre (quieto con movimiento reducido)
                                    if live && !reduced { animating_cell.set(true); }
                                    let ph = if reduced { 0.36 } else { (g.t0.elapsed().as_secs_f32() * 0.7).fract() };
                                    let seg = (br - bl) * 0.28;
                                    let sx = bl - seg + (br - bl + seg) * ph;
                                    rt.PushAxisAlignedClip(&rect(bl, yb - 2.0, br, yb + 2.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                    rt.FillRoundedRectangle(&rrect(rect(sx, yb - 1.0, sx + seg, yb + 1.0), 1.0), &p.brush(rgba(acc.r, acc.g, acc.b, k)));
                                    rt.PopAxisAlignedClip();
                                }
                            }
                        }
                    }
                    Mode::Call => {
                        let t = open_t(Mode::Call);
                        let muted = live::mic_muted().unwrap_or(false);
                        // Icono del teléfono quieto: antes «latía» con el reloj pero la isla de la llamada solo se
                        // repinta una vez por segundo, así que su opacidad saltaba a valores sueltos (parpadeo)
                        p.glyph(&g.f.icon_s, "\u{E717}", ix + 12.0, 16.0, &green, None);
                        let cw = p.width_num(&g.f.title, &call_txt);
                        // Compacta: el tiempo a la derecha; desplegada, se desliza junto al icono y deja sitio a la app
                        let (x_c, x_o) = (ix + iw - 14.0 - cw, ix + 12.0 + 16.0 + 10.0);
                        p.text(&g.f.title, &call_txt, x_c + (x_o - x_c) * t, &green, None);
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.7 * k));
                            p.text(&g.f.small, &call_name, ix + 12.0 + 16.0 + 10.0 + cw + 10.0, &da, None);
                            // Micro: silenciar o activar (en rojo si está silenciado)
                            let mx = ix + iw - 6.0 - 26.0;
                            let mb = if muted { p.brush(rgba(1.0, 0.36, 0.33, k)) } else { p.brush(rgba(1.0, 1.0, 1.0, 0.96 * k)) };
                            p.glyph(&g.f.icon_s, if muted { "\u{F781}" } else { "\u{E720}" }, mx, 26.0, &mb, None);
                            if t > 0.9 && live { hits.push((rect(mx + 1.0, sy + 1.0, mx + 25.0, sb - 1.0), Act::CallMic)); }
                        }
                        if live { hits.push((ir, Act::CallOpen)); }
                    }
                    Mode::Shelf => {
                        // Compacta: icono y número; al pasar el ratón, los archivos (clic = abrir) y una X para vaciar
                        let t = open_t(Mode::Shelf);
                        p.glyph(&g.f.icon_s, "\u{E8B7}", ix + 12.0, 16.0, &white, None);
                        if t < 0.5 {
                            let cb = p.brush(rgba(1.0, 1.0, 1.0, 0.96 * (1.0 - t * 2.0)));
                            p.text(&g.f.title, &shelf_cnt, ix + iw - 14.0 - p.width(&g.f.title, &shelf_cnt), &cb, None);
                        }
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            popup::push_alpha(&rt, k);
                            for (i, b) in g.shelf_bmps.1.iter().enumerate() {
                                let x0 = ix + 12.0 + 16.0 + 10.0 + i as f32 * 30.0;
                                match b {
                                    Some(b) => p.art(b, x0 + 4.0, cy - 10.0, 20.0, Some(4.0)),
                                    None => p.glyph(&g.f.icon_s, "\u{E8A5}", x0, 28.0, &white, None),
                                }
                                if t > 0.9 && live { hits.push((rect(x0, sy + 1.0, x0 + 28.0, sb - 1.0), Act::ShelfOpen(i as u8))); }
                            }
                            let xx = ix + iw - 8.0 - 26.0;
                            // Compartir (al móvil con Enlace Móvil, Uso compartido cercano…) y vaciar
                            let xs = xx - 4.0 - 26.0;
                            p.glyph(&g.f.icon_s, "\u{E72D}", xs, 26.0, &white, None);
                            if t > 0.9 && live { hits.push((rect(xs + 1.0, sy + 1.0, xs + 25.0, sb - 1.0), Act::ShelfShare)); }
                            p.glyph(&g.f.icon_s, "\u{E711}", xx, 26.0, &dim, None);
                            if t > 0.9 && live { hits.push((rect(xx + 1.0, sy + 1.0, xx + 25.0, sb - 1.0), Act::ShelfClear)); }
                            rt.PopLayer();
                        }
                        // El resto de la isla de la bandeja abre su pestaña en la tarjeta
                        if live && card::click_opens() { hits.push((ir, Act::ShelfCard)); }
                    }
                    Mode::Hud(hh) => {
                        let (gl, lbl, has_bar) = hud_fit(hh);
                        let (icon_b, fill_b) = match hh {
                            live::Hud::TimerDone => (&orange, &orange),
                            live::Hud::Power(_, true) | live::Hud::Net(true) | live::Hud::Download | live::Hud::Usb(true) | live::Hud::Full | live::Hud::Wifi | live::Hud::CamOn | live::Hud::FileOp(_, true) | live::Hud::Bt(true, _) => (&green, &green),
                            live::Hud::Bt(false, _) => (&dim, &dim),
                            live::Hud::FileOp(_, false) => (&red, &red),
                            live::Hud::MicOn | live::Hud::Disk(_) | live::Hud::Saver(true) | live::Hud::Pomo(true, _) | live::Hud::Caffeine(true) => (&orange, &orange),
                            live::Hud::Pomo(false, _) => (&green, &green),
                            live::Hud::LowBat(_) | live::Hud::Net(false) | live::Hud::Mic(true) => (&red, &red),
                            live::Hud::Claude(pc) | live::Hud::Codex(pc) if pc >= 90 => (&orange, &orange),
                            live::Hud::Mem(_) | live::Hud::Cpu(_) => (&orange, &orange),
                            _ => (&white, &white),
                        };
                        // El icono entra con un "pop" (crece con un pequeño rebote)
                        let pop = if live && !reduced { 0.55 + 0.45 * ease_back(mode_k) } else { 1.0 };
                        let (icx, icy) = (ix + 21.0, cy);
                        rt.SetTransform(&Matrix3x2 { M11: pop, M12: 0.0, M21: 0.0, M22: pop, M31: icx * (1.0 - pop) + base.M31, M32: icy * (1.0 - pop) + base.M32 });
                        // Captura: su miniatura en lugar del icono
                        let shot_bmp = if matches!(hh, live::Hud::Shot) { g.hud_bmp.as_ref().map(|b| b.1.clone()) } else { None };
                        if let Some(bmp) = shot_bmp {
                            rt.SetTransform(&cmat);
                            p.art(&bmp, ix + 8.0, cy - 11.0, 22.0, Some(5.0));
                        } else if let live::Hud::Color(c) = hh {
                            // Cuentagotas: una gota del color elegido con un aro fino
                            let (r, gg, b) = (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
                            let e = D2D1_ELLIPSE { point: Vector2 { X: icx, Y: icy }, radiusX: 8.0, radiusY: 8.0 };
                            rt.FillEllipse(&e, &p.brush(rgba(r, gg, b, 1.0)));
                            rt.DrawEllipse(&e, &p.brush(rgba(1.0, 1.0, 1.0, 0.35)), 1.2, None);
                        } else if matches!(hh, live::Hud::Copied) {
                            // Copiado: un círculo verde y una marca que se dibuja de un trazo
                            let e = D2D1_ELLIPSE { point: Vector2 { X: icx, Y: icy }, radiusX: 8.5, radiusY: 8.5 };
                            rt.FillEllipse(&e, &green);
                            let k = if live { ((g.isl_mode_at.elapsed().as_secs_f32() - 0.08) / 0.30).clamp(0.0, 1.0) } else { 1.0 };
                            if k < 1.0 { animating_cell.set(true); }
                            let pts = [(icx - 4.0, icy + 0.2), (icx - 1.2, icy + 3.0), (icx + 4.2, icy - 3.0)];
                            let l1 = ((pts[1].0 - pts[0].0).powi(2) + (pts[1].1 - pts[0].1).powi(2)).sqrt();
                            let l2 = ((pts[2].0 - pts[1].0).powi(2) + (pts[2].1 - pts[1].1).powi(2)).sqrt();
                            let d = ease_out(k) * (l1 + l2);
                            let v = |a: (f32, f32)| Vector2 { X: a.0, Y: a.1 };
                            let lerp = |a: (f32, f32), b: (f32, f32), t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                            if d > 0.01 {
                                rt.DrawLine(v(pts[0]), v(lerp(pts[0], pts[1], (d / l1).min(1.0))), &black, 2.0, g.round_cap.as_ref());
                                if d > l1 { rt.DrawLine(v(pts[1]), v(lerp(pts[1], pts[2], ((d - l1) / l2).min(1.0))), &black, 2.0, g.round_cap.as_ref()); }
                            }
                        } else if matches!(hh, live::Hud::Codex(_)) {

                            let k = 15.0 / 125.0;
                            let m0 = Matrix3x2 { M11: pop * k, M12: 0.0, M21: 0.0, M22: pop * k, M31: icx * (1.0 - pop) + base.M31 + pop * (icx - 63.5 * k), M32: icy * (1.0 - pop) + base.M32 + pop * (icy - 62.5 * k) };
                            rt.SetTransform(&m0);
                            if let Some(ps) = g.logos.get(&asistentes::Ia::Codex) { draw_logo(&rt, ps, &white); }
                        } else if matches!(hh, live::Hud::Claude(_)) {
                            if let Some(geo) = &g.claude_geo {
                                let k = 15.0 / 125.0;
                                let m0 = Matrix3x2 { M11: pop * k, M12: 0.0, M21: 0.0, M22: pop * k, M31: icx * (1.0 - pop) + base.M31 + pop * (icx - 63.5 * k), M32: icy * (1.0 - pop) + base.M32 + pop * (icy - 62.5 * k) };
                                rt.SetTransform(&m0);
                                rt.FillGeometry(geo, &white, None);
                            }
                        } else {
                            // Avisos de alerta: el icono late suavemente
                            let alert = matches!(hh, live::Hud::LowBat(_) | live::Hud::Mic(true) | live::Hud::Mem(_) | live::Hud::Cpu(_) | live::Hud::Net(false) | live::Hud::TimerDone);
                            if alert {
                                let beat = 0.55 + 0.45 * (g.t0.elapsed().as_secs_f32() * 5.5).cos().abs();
                                popup::push_alpha(&rt, beat);
                                p.glyph(&g.f.icon_s, gl, ix + 12.0, 18.0, icon_b, None);
                                rt.PopLayer();
                            } else { p.glyph(&g.f.icon_s, gl, ix + 12.0, 18.0, icon_b, None); }
                        }
                        rt.SetTransform(&cmat);
                        // El texto entra deslizándose un poco desde la izquierda
                        let slide = if live && !reduced { (1.0 - mode_k) * -6.0 } else { 0.0 };
                        p.text(&g.f.title, &lbl, ix + 38.0 + slide, &white, None);
                        // Memoria: anillo radial pequeño que se llena hasta el % de uso (hud_val ya viene animado)
                        if matches!(hh, live::Hud::Mem(_) | live::Hud::Cpu(_)) {
                            let (rcx, rr, sw) = (ix + iw - 14.0 - 8.0, 7.0, 2.4);
                            let ring_bg = p.brush(rgba(1.0, 0.62, 0.22, 0.25));
                            rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy }, radiusX: rr, radiusY: rr }, &ring_bg, sw, None);
                            let fr = g.hud_val.clamp(0.0, 1.0);
                            if fr >= 0.999 {
                                rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy }, radiusX: rr, radiusY: rr }, &orange, sw, None);
                            } else if fr > 0.005 {
                                if let Ok(geo) = g.factory.CreatePathGeometry() {
                                    if let Ok(sk) = geo.Open() {
                                        let a = fr * std::f32::consts::TAU;
                                        sk.BeginFigure(Vector2 { X: rcx, Y: cy - rr }, D2D1_FIGURE_BEGIN_HOLLOW);
                                        sk.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: rcx + rr * a.sin(), Y: cy - rr * a.cos() }, size: D2D_SIZE_F { width: rr, height: rr }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if fr > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
                                        sk.EndFigure(D2D1_FIGURE_END_OPEN);
                                        let _ = sk.Close();
                                        rt.DrawGeometry(&geo, &orange, sw, g.round_cap.as_ref());
                                    }
                                }
                            }
                        }
                        if has_bar {
                            // El número acompaña a la barra mientras se desliza (cuenta en vez de saltar)
                            let pct = format!("{}%", (g.hud_val.clamp(0.0, 1.0) * 100.0).round() as i32);
                            let pw = p.width(&g.f.title, "100%");
                            let tr = ix + iw - 14.0;
                            p.text(&g.f.title, &pct, tr - p.width(&g.f.title, &pct), &white, None);
                            let (bl, br) = (tr - pw - 10.0 - 84.0, tr - pw - 10.0);
                            let track = p.brush(rgba(1.0, 1.0, 1.0, 0.18));
                            // Al cambiar el volumen la barra engorda un instante, como el HUD de macOS
                            let bh = 2.5 + if matches!(hh, live::Hud::Volume(..)) { 1.6 * bump } else { 0.0 };
                            rt.FillRoundedRectangle(&rrect(rect(bl, cy - bh, br, cy + bh), bh), &track);
                            let fx = bl + (br - bl) * g.hud_val.clamp(0.0, 1.0);
                            if fx > bl + 0.5 { rt.FillRoundedRectangle(&rrect(rect(bl, cy - bh, fx.max(bl + bh * 2.0), cy + bh), bh), fill_b); }
                            // Cargando: un destello recorre la barra, como la animación de carga del iPhone
                            if matches!(hh, live::Hud::Power(_, true)) && fx > bl + 8.0 {
                                let ph = (g.t0.elapsed().as_secs_f32() * 0.9).fract();
                                let sx = bl - 18.0 + (fx - bl + 36.0) * ph;
                                let sh2 = p.brush(rgba(1.0, 1.0, 1.0, 0.55));
                                rt.PushAxisAlignedClip(&rect(bl, cy - 3.0, fx, cy + 3.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                rt.FillRoundedRectangle(&rrect(rect(sx - 6.0, cy - 2.5, sx + 6.0, cy + 2.5), 2.5), &sh2);
                                rt.PopAxisAlignedClip();
                            }
                        }
                        // Caras del escritorio: dos puntos y la píldora se desliza a la nueva
                        if let live::Hud::Face(icons) = hh {
                            let x0 = ix + iw - 16.0 - 2.0 * 12.0 + 6.0;
                            let faint = p.brush(rgba(1.0, 1.0, 1.0, 0.28));
                            for j in 0..2 { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x0 + j as f32 * 12.0, Y: cy }, radiusX: 3.0, radiusY: 3.0 }, &faint); }
                            let k = if live && !reduced { popup::ease_out(mode_k) } else { 1.0 };
                            let (from, to) = if icons { (0.0, 12.0) } else { (12.0, 0.0) };
                            let ax = x0 + from + (to - from) * k;
                            rt.FillRoundedRectangle(&rrect(rect(ax - 6.0, cy - 3.0, ax + 6.0, cy + 3.0), 3.0), &white);
                        }
                        // Escritorios: un punto por escritorio y una píldora que se desliza hasta el actual
                        if let live::Hud::Desk(_, t) = hh {
                            let x0 = ix + iw - 16.0 - t as f32 * 12.0 + 6.0;
                            let faint = p.brush(rgba(1.0, 1.0, 1.0, 0.28));
                            for j in 0..t {
                                let e = D2D1_ELLIPSE { point: Vector2 { X: x0 + j as f32 * 12.0, Y: cy }, radiusX: 3.0, radiusY: 3.0 };
                                rt.FillEllipse(&e, &faint);
                            }
                            let ax = x0 + g.desk_x.max(0.0);
                            rt.FillRoundedRectangle(&rrect(rect(ax - 6.0, cy - 3.0, ax + 6.0, cy + 3.0), 3.0), &white);
                        }
                        if live { hits.push((ir, Act::HudDismiss)); }
                    }
                }
                rt.SetTransform(&base);
                rt.PopLayer();
            };
            // El contenido anterior se desvanece mientras entra el nuevo
            if !card_owns {
                if let Some(pm) = g.isl_prev { draw_mode(pm, 1.0 - mode_k, false, &mut hits, &mut eq_rect); }
                draw_mode(mode, mode_k, true, &mut hits, &mut eq_rect);
            }
            if animating_cell.get() { animating = true; }
            // Sin nada en la isla y con Vistazo activado: su hueco en el centro de la barra lo abre
            if mode == Mode::Idle && !card_owns && card::glance_on() { hits.push((rect(w / 2.0 - 70.0, py, w / 2.0 + 70.0, pb), Act::Glance)); }
            rt.PopAxisAlignedClip();
            // Puntos de privacidad (como en macOS), junto a la isla: verde = cámara, naranja = micrófono
            let mut dx = ir.right + 9.0;
            for (on, key, br) in [(live::CAM.load(Ordering::Relaxed), "cam", &green), (live::MIC.load(Ordering::Relaxed), "mic", &orange)] {
                if !on { continue; }
                let k = appear(key, &mut animating);
                let e = D2D1_ELLIPSE { point: Vector2 { X: dx, Y: cy }, radiusX: 3.2 * k, radiusY: 3.2 * k };
                rt.FillEllipse(&e, br);
                dx += 10.0;
            }
            // Pantalla grabándose: punto rojo y el tiempo que lleva
            if let Some(desde) = *live::GRABA.lock().unwrap() {
                let k = appear("graba", &mut animating);
                let e = D2D1_ELLIPSE { point: Vector2 { X: dx, Y: cy }, radiusX: 3.4 * k, radiusY: 3.4 * k };
                rt.FillEllipse(&e, &p.brush(rgba(1.0, 0.27, 0.23, 1.0)));
                p.text(&g.f.small, &live::mmss(desde.elapsed().as_secs() as u32), dx + 7.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.75 * k)), None);
                dx += 46.0;
            }
            // Enfoque: una lunita lila junto a la isla mientras dura
            if live::enfoque().is_some() {
                let k = appear("enfoque", &mut animating);
                popup::push_alpha(&rt, k);
                p.glyph(&g.f.icon_s, "\u{E708}", dx - 4.0, 12.0, &p.brush(rgba(0.72, 0.64, 1.0, 1.0)), None);
                rt.PopLayer();
            }
            let _ = (&glass, &edge, &soft, &dim, &sub_fill, &sub_edge);

            let (white, soft, dim, shadow) = (bar_white.clone(), bar_soft.clone(), bar_dim.clone(), bar_shadow.clone());
            let sh = Some(&shadow);
            // ============ LADOS: lo que se puso a cada lado y en qué orden (Configuración → Barra de menús) ============
            // Cada elemento tiene su ancho y un margen; entre dos vecinos queda el mayor de sus márgenes
            // (así, en el orden de siempre, todo cae donde caía antes).
            use baritems::Item as It;
            #[derive(Clone, Copy, PartialEq)]
            enum Slot { It(It), Caffeine }
            let lay = baritems::layout();
            let bat_mode = baritems::battery();
            let off_b = p.brush(ic(0.45));
            let bat = battery();
            let bat_glyph = bat.map(|(pct, ch)| {
                let n = (pct as u32 / 10).min(10);
                let c = if ch { match n { 10 => 0xEA93, 9 => 0xE83E, _ => 0xE85A + n } } else if pct >= 95 { 0xE83F } else { 0xE850 + n.min(9) };
                char::from_u32(c).unwrap().to_string()
            });
            let bat_txt = bat.map(|(pct, _)| format!("{pct}%"));
            let bat_ch = bat.is_some_and(|b| b.1);
            let net = *live::NET.lock().unwrap();
            let (net_g, net_ok) = live::net_glyph(&net);
            // Bluetooth: None si no hay radio o se ocultó; atenuado con la radio apagada
            let bt = bluetooth::bar();
            let bt_conn = bt.is_some_and(|b| b.1);
            let tray_open = tray::is_open();
            let wthr = *WEATHER.lock().unwrap();
            // Uso semanal de Claude, en texto pegado a la derecha de su icono (p. ej. "36%")
            // El porcentaje "cuenta" hasta el valor nuevo en vez de saltar
            if let Some((pct, _)) = g.usage {
                let d = pct - g.usage_disp;
                if d.abs() < 0.5 { g.usage_disp = pct; } else { g.usage_disp += d * (1.0 - (-dt / 0.22).exp()); animating = true; }
            }
            let usage_txt = g.usage.map(|_| format!("{}%", g.usage_disp.round() as i32));
            // Los asistentes de IA solo se ven mientras están abiertos
            let ia_of = |i: It| match i { It::Claude => Some(asistentes::Ia::Claude), It::Codex => Some(asistentes::Ia::Codex), It::Gemini => Some(asistentes::Ia::Gemini), It::OpenCode => Some(asistentes::Ia::OpenCode), _ => None };
            let ia_txt = |ia: asistentes::Ia| -> Option<String> { if ia == asistentes::Ia::Claude { usage_txt.clone().filter(|_| asistentes::opciones().claude_uso) } else { asistentes::texto(ia) } };
            // Scripts de la barra: sus títulos (vacío si no hay)
            let stit = scripts::titulos();
            // Velocidad de red y CPU (None si ninguno de los dos está en la barra)
            let uso_txt = baritems::uso().map(baritems::textos);
            // Idioma del teclado y escritorio virtual (solo si hay más de uno de cada)
            let (tecl_txt, esc_n) = if lay.shown(It::Teclado) || lay.shown(It::Escritorios) { live::barra_contexto() } else { (None, None) };
            let esc_txt = esc_n.map(|(i, _)| i.to_string());
            // Energía, luz nocturna y VPN (solo si alguno está en la barra)
            // «Ahora suena» en texto (para quien no quiera la isla) y la batería de lo Bluetooth
            let suena = if lay.shown(It::Suena) { MEDIA.lock().unwrap().as_ref().map(|m| {
                let t = if m.artist.is_empty() { m.title.clone() } else { format!("{} · {}", m.title, m.artist) };
                if t.chars().count() > 28 { t.chars().take(27).collect::<String>().trim_end().to_string() + "…" } else { t }
            }) } else { None };
            let bt_bat = bt.filter(|b| b.1).and_then(|_| bluetooth::bateria()).map(|b| format!("{b}%"));
            let ci_run = if lay.shown(It::Ci) { ci::ULTIMA.lock().unwrap().clone() } else { None };
            let rap = if lay.shown(It::Energia) || lay.shown(It::Luz) || lay.shown(It::Vpn) { rapidos::estado() } else { rapidos::Estado::default() };
            let avail = |i: It| lay.shown(i) && match i { It::Scripts => stit.iter().any(|t| !t.is_empty()), It::Weather => wthr.is_some(), It::Bluetooth => bt.is_some(), It::Battery => bat.is_some(), It::Net | It::Sys => uso_txt.is_some(), It::Teclado => tecl_txt.is_some(), It::Escritorios => esc_txt.is_some(), It::Energia => rap.energia.is_some(), It::Luz => rap.luz.is_some(), It::Vpn => !rap.vpns.is_empty(), It::Suena => suena.is_some(), It::Ci => ci_run.is_some(), _ => ia_of(i).is_none_or(asistentes::abierto) };
            let app = g.app_name.clone();
            // Título de la ventana activa, en gris detrás del nombre (opcional)
            let titulo = if baritems::titulo() { titulo_activo(&app) } else { None };
            let tit_w = titulo.as_deref().map_or(0.0, |t| p.width(&g.f.mid, t) + 12.0);
            let clock = clock_text();
            let user = g.user.clone();
            let temp = wthr.map(|wt| format!("{}°C", wt.temp.round() as i32)).unwrap_or_default();
            // (elemento, ancho, margen, aparición 0..1)
            let mut measure = |s: Slot, animating: &mut bool| -> (Slot, f32, f32, f32) {
                match s {
                    Slot::Caffeine => (s, 34.0, 0.0, 1.0),
                    Slot::It(i) => match i {
                        It::App => (s, p.width(&g.f.app, &app) + tit_w, 18.0, 1.0),
                        It::Scripts => (s, stit.iter().filter(|t| !t.is_empty()).map(|t| p.width(&g.f.bold, t) + 20.0).sum::<f32>() - 4.0, 4.0, 1.0),
                        It::Clock => (s, p.width_num(&g.f.bold, &clock), 26.0, 1.0),
                        // Ancho del texto redondeado a saltos de 12: lo de al lado no baila con cada medida
                        It::Teclado => (s, p.width(&g.f.bold, tecl_txt.as_deref().unwrap_or("")) + 16.0, 4.0, 1.0),
                        It::Escritorios => (s, 30.0, 4.0, 1.0),
                        // Separador: una rayita fina; espacio: un hueco del ancho de un icono
                        It::Sep1 | It::Sep2 => (s, 1.0, 6.0, 1.0),
                        It::Hueco => (s, 22.0, 0.0, 1.0),
                        It::Suena => (s, p.width(&g.f.mid, suena.as_deref().unwrap_or("")) + 26.0, 6.0, 1.0),
                        It::Bluetooth => (s, 34.0 + bt_bat.as_deref().map_or(0.0, |t| p.width_num(&g.f.bold, t) + 1.0), 0.0, 1.0),
                        It::Net | It::Sys => {
                            let tw = uso_txt.as_ref().map_or(0.0, |(r, c)| if i == It::Net { p.width_num(&g.f.bold, r) } else { c.iter().map(|t| p.width_num(&g.f.bold, t) + USO_ICONO).sum::<f32>() + 10.0 });
                            (s, ((tw + 4.0) / 12.0).ceil() * 12.0 + 12.0, 6.0, 1.0)
                        }
                        It::User => (s, 28.0 + p.width(&g.f.mid, &user), 22.0, 1.0),
                        It::Weather => {
                            let k = appear("weather", animating);
                            let chip_w = 9.0 + 14.0 + 5.0 + p.width_num(&g.f.bold, &temp) + 10.0;
                            (s, chip_w * k, 8.0 * k, k)
                        }
                        // Entra abriendo su hueco con un fundido; el texto (uso, tokens), igual
                        It::Claude | It::Codex | It::Gemini | It::OpenCode => {
                            let ia = ia_of(i).unwrap_or(asistentes::Ia::Claude);
                            let ki = appear(ia_claves(ia).0, animating);
                            match ia_txt(ia) {
                                Some(t) => { let kt = appear(ia_claves(ia).1, animating); (s, (34.0 + (p.width_num(&g.f.bold, &t) + 1.0) * kt) * ki, 0.0, ki) }
                                None => (s, 34.0 * ki, 0.0, ki),
                            }
                        }
                        It::Battery => {
                            let tw = bat_txt.as_deref().map(|t| p.width_num(&g.f.bold, t)).unwrap_or(0.0);
                            match bat_mode {
                                baritems::Bat::Icon => (s, 34.0, 0.0, 1.0),
                                baritems::Bat::Both => (s, 34.0 + tw + 1.0, 0.0, 1.0),
                                baritems::Bat::Number => (s, tw + 16.0 + if bat_ch { 13.0 } else { 0.0 }, 0.0, 1.0),
                            }
                        }
                        _ => (s, 34.0, 0.0, 1.0),
                    },
                }
            };
            let left: Vec<_> = lay.left.iter().copied().filter(|i| avail(*i)).map(|i| measure(Slot::It(i), &mut animating)).collect();
            // La taza de la cafeína (encendida) va en la punta de la derecha que da al centro
            let right: Vec<_> = live::caffeine_on().then_some(Slot::Caffeine).into_iter()
                .chain(lay.right.iter().copied().filter(|i| avail(*i)).map(Slot::It))
                .map(|s| measure(s, &mut animating)).collect();
            // Si no queda hueco para la isla (como poco 170 + márgenes), se apartan la velocidad de red y luego la CPU
            let mut left = left;
            let mut right = right;
            let ocupa = |v: &Vec<(Slot, f32, f32, f32)>| v.iter().map(|e| e.1 + e.2).sum::<f32>();
            for quita in [It::Suena, It::Net, It::Sys] {
                if left_x0 + ocupa(&left) > w / 2.0 - 100.0 { left.retain(|e| e.0 != Slot::It(quita)); }
                if w - 11.0 - ocupa(&right) < w / 2.0 + 100.0 { right.retain(|e| e.0 != Slot::It(quita)); }
            }
            // Borde izquierdo de cada uno: la izquierda crece hacia la derecha desde el logo; la derecha, al revés desde el borde
            let mut placed: Vec<((Slot, f32, f32, f32), f32)> = Vec::new();
            let (mut cur, mut pm) = (left_x0, None::<f32>);
            for e in &left {
                cur += pm.map_or(0.0, |m| m.max(e.2));
                placed.push((*e, cur));
                cur += e.1;
                pm = Some(e.2);
            }
            let (mut cur, mut pm) = (w - 11.0, None::<f32>);
            for e in right.iter().rev() {
                cur -= pm.map_or(0.0, |m| m.max(e.2)) + e.1;
                placed.push((*e, cur));
                pm = Some(e.2);
            }
            for ((slot, iw, _, k), lx) in placed {
                let act = match slot {
                    Slot::Caffeine => Act::Caffeine,
                    Slot::It(i) => match i {
                        It::App => {
                            // Nombre de la app activa en negrita: abre su menú (ocultar, salir…).
                            // Al cambiar de app, el nombre viejo se desvanece y el nuevo entra desde un poco más abajo.
                            let k = ease_out(g.app_at.elapsed().as_secs_f32() / 0.22);
                            if k < 1.0 {
                                animating = true;
                                let old = g.app_prev.clone();
                                let lift = if reduced { 0.0 } else { 4.0 };
                                popup::push_alpha(&rt, 1.0 - k);
                                rt.SetTransform(&Matrix3x2 { M32: base.M32 - k * lift, ..base });
                                p.text(&g.f.app, &old, lx, &white, sh);
                                rt.PopLayer();
                                rt.SetTransform(&Matrix3x2 { M32: base.M32 + (1.0 - k) * lift, ..base });
                                popup::push_alpha(&rt, k);
                                p.text(&g.f.app, &app, lx, &white, sh);
                                rt.PopLayer();
                                rt.SetTransform(&base);
                            } else {
                                p.text(&g.f.app, &app, lx, &white, sh);
                            }
                            if let Some(t) = &titulo {
                                p.text(&g.f.mid, t, lx + iw - tit_w + 12.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.6)), sh);
                            }
                            hits.push((rect(lx - 9.0, sy, lx + iw + 9.0, sb), Act::AppMenu));
                            continue;
                        }
                        It::Clock => {
                            // Al cambiar el minuto, los caracteres que cambian ruedan: el viejo sube y se va, el nuevo entra desde abajo
                            if g.clock_roll.draw(&p, &rt, &base, &g.f.bold, &clock, lx, sy, sb, &white, sh) { animating = true; }
                            hits.push((rect(lx - 8.0, sy, lx + iw + 8.0, sb), Act::Clock));
                            continue;
                        }
                        It::User => {
                            p.text(&g.f.mid, &user, lx + 28.0, &white, sh);
                            // Foto de la cuenta de Windows; si no hay, círculo con inicial
                            if g.avatar.is_none() {
                                if let Some(px) = &g.avatar_px {
                                    let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                                    g.avatar = rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(px.as_ptr() as _), ART_PX * 4, &bp).ok();
                                }
                            }
                            let ay = p.snap(cy - 11.0);
                            match &g.avatar {
                                Some(bmp) => {
                                    p.art(bmp, p.snap(lx), ay, 22.0, None);
                                    let ring = D2D1_ELLIPSE { point: Vector2 { X: p.snap(lx) + 11.0, Y: ay + 11.0 }, radiusX: 11.0, radiusY: 11.0 };
                                    let rb = p.brush(ic(0.22));
                                    rt.DrawEllipse(&ring, &rb, 1.0 / scale, None);
                                }
                                None => {
                                    let av = D2D1_ELLIPSE { point: Vector2 { X: lx + 11.0, Y: cy }, radiusX: 11.0, radiusY: 11.0 };
                                    let av_b = p.dgrad(lx, cy - 11.0, lx + 22.0, cy + 11.0, rgba(0.98, 0.55, 0.30, 1.0), rgba(0.62, 0.30, 0.86, 1.0));
                                    rt.FillEllipse(&av, &av_b);
                                    let initial: String = user.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                                    p.glyph(&g.f.title, &initial, lx, 22.0, &white, None);
                                }
                            }
                            hits.push((rect(lx - 5.0, sy, lx + iw + 6.0, sb), Act::User));
                            continue;
                        }
                        It::Weather => {
                            // Entra con un fundido y su hueco se abre poco a poco (sin saltos del resto); se destapa
                            // desde el lado que da al borde de la pantalla
                            let Some(wt) = wthr else { continue };
                            let chip_w = if k > 0.0 { iw / k } else { 0.0 };
                            let on_right = lx > w / 2.0;
                            let cx0 = if on_right { lx + iw - chip_w } else { lx };
                            rt.PushAxisAlignedClip(&rect(lx, 0.0, lx + iw, h), D2D1_ANTIALIAS_MODE_ALIASED);
                            popup::push_alpha(&rt, k);
                            p.pill(rect(cx0, sy, cx0 + chip_w, sb), &sub_fill, Some(&sub_edge));
                            weather::draw_icon(&rt, &p, &g.f.icon_s, cx0 + 8.0, 0.0, 16.0, h, wt.code, wt.is_day, &white);
                            if g.temp_roll.draw(&p, &rt, &base, &g.f.bold, &temp, cx0 + 28.0, sy, sb, &white, None) { animating = true; }
                            rt.PopLayer();
                            rt.PopAxisAlignedClip();
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Weather));
                            continue;
                        }
                        It::Scripts => {
                            // Uno detrás de otro, cada uno con su resaltado y su menú
                            let mut x = lx;
                            for (n, t) in stit.iter().enumerate() {
                                if t.is_empty() { continue; }
                                let tw = p.width(&g.f.bold, t);
                                p.text(&g.f.bold, t, x + 8.0, &white, sh);
                                hits.push((rect(x, sy, x + tw + 16.0, sb), Act::Script(n as u8)));
                                x += tw + 20.0;
                            }
                            continue;
                        }
                        It::Teclado => {
                            let Some(t) = &tecl_txt else { continue };
                            p.text(&g.f.bold, t, lx + 8.0, &white, sh);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Teclado));
                            continue;
                        }
                        It::Sep1 | It::Sep2 => {
                            rt.FillRectangle(&rect(p.snap(lx), cy - 8.0, p.snap(lx) + 1.0 / scale, cy + 8.0), &p.brush(rgba(1.0, 1.0, 1.0, 0.32)));
                            continue;
                        }
                        It::Hueco => continue,
                        It::Suena => {
                            let Some(t) = &suena else { continue };
                            let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                            p.glyph(&g.f.icon_s, if playing { "\u{E8D6}" } else { "\u{E769}" }, lx + 2.0, 14.0, &white, sh);
                            p.text(&g.f.mid, t, lx + 22.0, &white, sh);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Suena));
                            continue;
                        }
                        It::Escritorios => {
                            // El número del escritorio en un recuadro redondeado, como una tecla
                            let Some(t) = &esc_txt else { continue };
                            let (bx, bw, bh) = (lx + 6.0, 18.0, 16.0);
                            let rr = D2D1_ROUNDED_RECT { rect: rect(bx, cy - bh / 2.0, bx + bw, cy + bh / 2.0), radiusX: 4.0, radiusY: 4.0 };
                            rt.DrawRoundedRectangle(&rr, &white, 1.3, None);
                            let tw = p.width_num(&g.f.small, t);
                            p.text(&g.f.small, t, bx + (bw - tw) / 2.0, &white, None);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Escritorios));
                            continue;
                        }
                        It::Net | It::Sys => {
                            let Some((red, cifras)) = &uso_txt else { continue };
                            // Pegado al lado que da al borde de la pantalla, como el reloj
                            let tw = if i == It::Net { p.width_num(&g.f.bold, red) } else { cifras.iter().map(|t| p.width_num(&g.f.bold, t) + USO_ICONO).sum::<f32>() + 10.0 };
                            let mut tx = if lx > w / 2.0 { lx + iw - 6.0 - tw } else { lx + 6.0 };
                            if i == It::Net {
                                p.text(&g.f.bold, red, tx, &white, sh);
                            } else {
                                // Chip para el procesador y módulo de memoria para la RAM, cada uno con su cifra
                                for (gl, t) in ["\u{E950}", "\u{EEA0}"].iter().zip(cifras) {
                                    p.glyph(&g.f.icon_s, gl, tx - 1.0, 16.0, &white, sh);
                                    tx += USO_ICONO;
                                    p.text(&g.f.bold, t, tx, &white, sh);
                                    tx += p.width_num(&g.f.bold, t) + 10.0;
                                }
                            }
                            hits.push((rect(lx, sy, lx + iw, sb), if i == It::Net { Act::NetUse } else { Act::SysUse }));
                            continue;
                        }
                        It::Desktop => Act::Desktop,
                        It::Energia => Act::Energia,
                        It::Luz => Act::Luz,
                        It::Vpn => Act::Vpn,
                        It::Ci => Act::Ci,
                        It::Bluetooth => Act::Bluetooth,
                        It::Wifi => Act::Wifi,
                        It::Battery => Act::Battery,
                        It::Tray => Act::Tray,
                        It::Search => Act::Search,
                        It::Claude => Act::Claude,
                        It::Codex => Act::Codex,
                        It::Gemini => Act::Gemini,
                        It::OpenCode => Act::OpenCode,
                    },
                };
                // Iconos de estado (ranuras de 34). Los inactivos (sin conexión, Claude cerrado) van atenuados.
                let (gl, on): (String, bool) = match act {
                    Act::Desktop => ("\u{E7F4}".into(), true),
                    Act::Bluetooth => ("\u{E702}".into(), bt.is_some_and(|b| b.0)),
                    Act::Wifi => (net_g.into(), net_ok),
                    Act::Battery => (bat_glyph.clone().unwrap_or_default(), true),
                    // Flecha hacia abajo (el panel se abre hacia abajo); gira 180° al desplegarse
                    Act::Tray => ("\u{E70D}".into(), true),
                    Act::Search => ("\u{E721}".into(), true),
                    Act::Caffeine => ("\u{EC32}".into(), true),
                    // Hoja (eficiencia), rayo (rendimiento) o el medidor (equilibrado)
                    Act::Energia => (match rap.energia { Some(0) => "\u{EC0A}", Some(2) => "\u{E945}", _ => "\u{EC4A}" }.into(), true),
                    // Luna; atenuada si está apagada
                    Act::Luz => ("\u{E708}".into(), rap.luz == Some(true)),
                    // Escudo; atenuado sin ninguna conectada
                    Act::Vpn => ("\u{EA18}".into(), rap.vpns.iter().any(|v| v.1)),
                    // En marcha (flechas), bien (visto) o mal (aspa)
                    Act::Ci => (match &ci_run { Some(r) if r.en_marcha() => "\u{E895}", Some(r) if r.bien() => "\u{E73E}", _ => "\u{E711}" }.into(), true),
                    _ => (String::new(), true),
                };
                let ib = if on { &white } else { &off_b };
                let rx = lx;
                let mut hit_r = rx + 30.0;
                if let Some(ia) = act.ia() {
                    // Todo el asistente entra con un fundido (k); su texto, con el suyo
                    popup::push_alpha(&rt, k);
                    if let Some(t) = ia_txt(ia) {
                        let kt = appear(ia_claves(ia).1, &mut animating);
                        let tw = p.width_num(&g.f.bold, &t);
                        rt.PushAxisAlignedClip(&rect(rx + 30.0, 0.0, rx + 31.0 + tw * kt + 2.0, h), D2D1_ANTIALIAS_MODE_ALIASED);
                        popup::push_alpha(&rt, kt);
                        p.text(&g.f.bold, &t, rx + 31.0, ib, sh);
                        rt.PopLayer();
                        rt.PopAxisAlignedClip();
                        hit_r = rx + 31.0 + tw * kt + 4.0;
                    }
                    if ia != asistentes::Ia::Claude {
                        if !g.logos.contains_key(&ia) { let l = asistentes::logo(&g.factory, ia); g.logos.insert(ia, l); }
                        let size = ICON_PX - 0.5;
                        let kk = size / 125.0;
                        let tx = p.snap(rx + 17.0 - 63.5 * kk);
                        let ty = p.snap(cy - 62.5 * kk);
                        let m = |dy: f32| Matrix3x2 { M11: kk, M12: 0.0, M21: 0.0, M22: kk, M31: tx, M32: ty + dy + base.M32 };
                        if let Some(ps) = g.logos.get(&ia) {
                            rt.SetTransform(&m(1.0));
                            draw_logo(&rt, ps, &shadow);
                            rt.SetTransform(&m(0.0));
                            draw_logo(&rt, ps, ib);
                        }
                        rt.SetTransform(&base);
                        rt.PopLayer();
                    } else {
                    // Logotipo oficial de Claude (trazado del SVG), a 17 DIP
                    if g.claude_geo.is_none() { g.claude_geo = claude_geometry(&g.factory); }
                    if let Some(geo) = &g.claude_geo {
                        // Relleno y con picos: a 15,5 DIP pesa a la vista lo mismo que los glifos de 16
                        let size = ICON_PX - 0.5;
                        let k = size / 125.0;
                        let (cx, cyy) = (rx + 17.0, cy);
                        let tx = p.snap(cx - 63.5 * k);
                        let ty = p.snap(cyy - 62.5 * k);
                        let m = |dy: f32| Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: tx, M32: ty + dy + base.M32 };
                        rt.SetTransform(&m(1.0));
                        rt.FillGeometry(geo, &shadow, None);
                        rt.SetTransform(&m(0.0));
                        rt.FillGeometry(geo, ib, None);
                        rt.SetTransform(&base);
                    }
                    rt.PopLayer();
                    }
                } else if act == Act::Battery && bat_mode == baritems::Bat::Number {
                    // Solo el porcentaje (con un rayito delante si se está cargando)
                    let t = bat_txt.clone().unwrap_or_default();
                    let mut tx = rx + 8.0;
                    if bat_ch { p.glyph(&g.f.icon_s, "\u{E945}", tx - 1.0, 14.0, ib, sh); tx += 13.0; }
                    p.text(&g.f.bold, &t, tx, ib, sh);
                    hit_r = rx + iw - 4.0;
                } else {
                    if let (Act::Bluetooth, Some(t)) = (act, &bt_bat) {
                        p.text(&g.f.bold, t, rx + 31.0, ib, sh);
                        hit_r = rx + iw + 3.0;
                    }
                    if act == Act::Battery && bat_mode == baritems::Bat::Both {
                        // El porcentaje pegado a la derecha del icono, como el uso de Claude
                        let t = bat_txt.clone().unwrap_or_default();
                        p.text(&g.f.bold, &t, rx + 31.0, ib, sh);
                        hit_r = rx + iw + 3.0;
                    }
                    // Pulsado: el icono se encoge un poco, como un botón físico
                    let mut sc = if g.pressed == Some(act) && g.hover == Some(act) { 0.86 } else { 1.0 };
                    // Mismo tamaño visible para todos: cada glifo de Segoe Fluent tiene su propia caja
                    // (la flecha es pequeña, la batería ancha…), así que se escala por su tinta real
                    sc *= icon_norm(&p, &g.f.icon, &gl);
                    // El glifo de Bluetooth es alto y estrecho: algo más pequeño para que pese como los demás
                    if act == Act::Bluetooth { sc *= 0.84; }
                    // La taza de la cafeína entra creciendo con un pequeño rebote
                    if act == Act::Caffeine && !reduced { let k = appear("caffeine", &mut animating); sc *= 0.4 + 0.6 * ease_back(k); }
                    // Si el icono cambia (batería que sube, señal Wi-Fi, sin conexión…), el viejo se funde
                    // y el nuevo entra con un pequeño "pop"
                    let mo = g.morph.entry(act).or_insert_with(|| Morph { prev: gl.clone(), cur: gl.clone(), at: now - Duration::from_secs(5) });
                    if mo.cur != gl { mo.prev = std::mem::replace(&mut mo.cur, gl.clone()); mo.at = now; }
                    let mk = (mo.at.elapsed().as_secs_f32() / 0.32).min(1.0);
                    let fading = if mk < 1.0 && mo.prev != mo.cur { animating = true; if !reduced { sc *= 0.78 + 0.22 * ease_back(mk); } Some((mo.prev.clone(), mk)) } else { None };
                    let (pcx, pcy) = (rx + 17.0, cy);
                    // La flecha de iconos ocultos gira con suavidad al abrir y cerrar su panel
                    let ang = if act == Act::Tray {
                        let target = if tray_open { std::f32::consts::PI } else { 0.0 };
                        let d = target - g.tray_rot;
                        if d.abs() < 0.01 || reduced { g.tray_rot = target; } else { g.tray_rot += d * (1.0 - (-dt / 0.06).exp()); animating = true; }
                        g.tray_rot
                    } else { 0.0 };
                    let (cs, sn) = (ang.cos() * sc, ang.sin() * sc);
                    rt.SetTransform(&Matrix3x2 { M11: cs, M12: sn, M21: -sn, M22: cs, M31: pcx - cs * pcx + sn * pcy, M32: pcy - sn * pcx - cs * pcy + base.M32 });
                    match &fading {
                        Some((old, k)) => {
                            popup::push_alpha(&rt, ease_out(*k));
                            p.glyph(&g.f.icon, &gl, rx, 34.0, ib, sh);
                            rt.PopLayer();
                            rt.SetTransform(&base);
                            popup::push_alpha(&rt, 1.0 - ease_out(*k * 1.6));
                            p.glyph(&g.f.icon, old, rx, 34.0, ib, sh);
                            rt.PopLayer();
                        }
                        None => p.glyph(&g.f.icon, &gl, rx, 34.0, ib, sh),
                    }
                    rt.SetTransform(&base);
                    // Un icono oculto pidió atención (aviso nuevo): punto azul junto a la flecha
                    if act == Act::Tray && !tray_open && trayhost::needs_attention() {
                        let e = D2D1_ELLIPSE { point: Vector2 { X: pcx + 7.5, Y: pcy - 7.0 }, radiusX: 3.0, radiusY: 3.0 };
                        rt.FillEllipse(&e, &p.brush(crate::profiles::accent(1.0)));
                    }
                    // Bluetooth con algún dispositivo conectado: un puntito discreto debajo, del color del icono
                    if act == Act::Bluetooth && bt_conn {
                        let e = D2D1_ELLIPSE { point: Vector2 { X: pcx + 5.5, Y: pcy + 6.5 }, radiusX: 1.7, radiusY: 1.7 };
                        rt.FillEllipse(&e, ib);
                    }
                }
                hits.push((rect(rx + 4.0, sy, hit_r, sb), act));
            }
            let _ = &sep;
            let _ = &hover_b;

            // ---- Resaltados animados: ratón encima, pulsado y abierto (menú o panel)
            let cc_open = ccenter::is_open();
            let panel = popup::open_kind();
            let is_active = |a: Act| g.open == Some(a) || match a {
                Act::Logo => cc_open,
                Act::Tray => tray_open,
                Act::Clock => panel == Some(popup::Kind::Calendar),
                Act::Weather => panel == Some(popup::Kind::Weather),
                Act::Wifi => panel == Some(popup::Kind::Wifi),
                Act::Bluetooth => panel == Some(popup::Kind::Bluetooth),
                _ => false,
            };
            // El brillo de "ratón encima" es UNA píldora que se desliza de un botón a otro (muelle suave)
            // en vez de apagarse en uno y encenderse en el siguiente
            let hover_r = g.hover.filter(|a| !a.in_island()).and_then(|a| hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r));
            {
                let (gr, ga) = g.glide;
                let ta = if hover_r.is_some() { 0.13 } else { 0.0 };
                let tr = hover_r.unwrap_or(gr);
                // Si no se veía, aparece directamente en su sitio
                // (con movimiento reducido no se desliza: aparece directamente en el botón nuevo)
                let mut nr = if ga < 0.01 || reduced || (tr.left - gr.left).abs() > 260.0 { tr } else { gr };
                let k = 1.0 - (-dt / 0.055).exp();
                let mut moved = false;
                for (c, t) in [(&mut nr.left, tr.left), (&mut nr.right, tr.right), (&mut nr.top, tr.top), (&mut nr.bottom, tr.bottom)] {
                    if (*c - t).abs() > 0.3 { *c += (t - *c) * k; moved = true; } else { *c = t; }
                }
                let tau = if ta > ga { 0.04 } else { 0.11 };
                let na = if (ga - ta).abs() < 0.004 { ta } else { moved = true; ga + (ta - ga) * (1.0 - (-dt / tau).exp()) };
                if moved { animating = true; }
                g.glide = (nr, na);
                if na > 0.004 {
                    let rr = rect(p.snap(nr.left), p.snap(nr.top), p.snap(nr.right), p.snap(nr.bottom));
                    let b = p.brush(ic(na));
                    rt.FillRoundedRectangle(&rrect(rr, (rr.bottom - rr.top) / 2.0), &b);
                }
            }
            let mut hl = std::mem::take(&mut g.hl);
            for (r, a) in hits.iter() {
                if a.in_island() { continue; }
                let hov = g.hover == Some(*a);
                let target = if g.pressed == Some(*a) && hov { 0.13 } else if is_active(*a) { if hov { 0.07 } else { 0.20 } } else { 0.0 };
                let cur = hl.entry(*a).or_insert(0.0);
                // Se enciende rápido y se apaga algo más despacio, como en macOS
                let tau = if target > *cur { 0.04 } else { 0.11 };
                if (*cur - target).abs() < 0.004 { *cur = target; } else { *cur += (target - *cur) * (1.0 - (-dt / tau).exp()); animating = true; }
                if *cur > 0.004 {
                    let rr = rect(p.snap(r.left), p.snap(r.top), p.snap(r.right), p.snap(r.bottom));
                    let rad = (rr.bottom - rr.top) / 2.0;
                    let b = p.brush(ic(*cur));
                    rt.FillRoundedRectangle(&rrect(rr, rad), &b);
                }
            }
            hl.retain(|a, _| hits.iter().any(|(_, x)| x == a));
            g.hl = hl;

            rt.PopLayer();
            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            // Lo que ya no se dibuja vuelve a entrar con fundido si reaparece
            born.retain(|k, _| seen.contains(k));
            g.born = born;
            g.hits = hits;
            // El repintado rápido del ecualizador rellena su caja de negro opaco y sin transformar: solo vale
            // con la isla quieta y entera. Durante la entrada de la barra (fundido) o el empujón al deslizar,
            // pintaba un cuadro negro que asomaba o se descolocaba un fotograma
            // (sigue «a la vista»: sin caja, el temporizador pide el pintado completo)
            g.eq_visible = eq_rect.is_some();
            if intro < 1.0 || pill_a < 1.0 || nudge != 0.0 || shake != 0.0 || pressed_k != 1.0 { eq_rect = None; }
            g.eq_rect = eq_rect;
            if animating { SetTimer(Some(hwnd), TIMER_FX, 15, None); }
            // Si el fotograma no llega (dispositivo perdido, vuelta de suspensión), se repite enseguida con un
            // lienzo nuevo: antes la barra se quedaba vacía o con lo viejo hasta el siguiente aviso
            if let Err(e) = rt.EndDraw(None, None) { log_draw_fail("barra", &e); g.target = None; g.art = None; g.avatar = None; SetTimer(Some(hwnd), TIMER_FX, 15, None); }
        });
        eco(hwnd);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Avanza el ecualizador con el pico real del dispositivo de audio.
fn step_eq() {
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let Some(g) = g.as_mut() else { return };
        if g.meter.is_none() {
            g.meter = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .and_then(|en| en.GetDefaultAudioEndpoint(eRender, eConsole))
                    .and_then(|d| d.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None))
                    .ok()
            };
        }
        let peak = g.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() });
        if peak.is_none() { g.meter = None; }
        let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
        let demo = std::env::var_os("MACBAR_DEMO").is_some();
        let peak = if demo { Some(0.6) } else { peak };
        let level = if playing { peak.unwrap_or(0.5).powf(0.55) } else { 0.0 };
        let t = g.t0.elapsed().as_secs_f32();
        for (i, v) in g.eq.iter_mut().enumerate() {
            let fi = i as f32;
            let wave = ((t * (6.0 + fi * 1.7) + fi * 2.1).sin() * 0.5 + 0.5) * 0.6 + 0.4;
            let target = level * wave;
            *v += (target - *v) * 0.55;
        }
    });
}

/// Redibuja solo las barras del ecualizador. Devuelve false si hace falta un repintado completo.
fn paint_eq() -> bool {
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let Some(g) = g.as_mut() else { return false };
        if g.hover == Some(Act::Island) { return false; }
        let (Some(rt), Some(r)) = (g.target.clone(), g.eq_rect) else { return false };
        unsafe {
            let black: ID2D1Brush = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 1.0), None).unwrap().into();
            // Mismo color que en el pintado completo (el de la carátula): antes este repintado rápido lo
            // dibujaba blanco y el ecualizador parpadeaba entre los dos colores
            let tn = g.tint_now;
            let bars: ID2D1Brush = rt.CreateSolidColorBrush(&rgba(tn[0], tn[1], tn[2], 0.96), None).unwrap().into();
            rt.BeginDraw();
            rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            rt.FillRectangle(&r, &black);
            draw_eq(&rt, &g.eq, r.left + 1.0, BAR_H / 2.0, &bars);
            rt.PopAxisAlignedClip();
            if let Err(e) = rt.EndDraw(None, None) { log_draw_fail("barra (eq)", &e); g.target = None; return false; }
        }
        true
    })
}

/// Foto de la cuenta ya cargada por la barra (la usa también el centro de control).
fn avatar_pixels() -> Option<Vec<u8>> { GFX.with(|g| g.borrow().as_ref().and_then(|g| g.avatar_px.clone())) }

/// Si cambias la foto en Configuración > Cuentas, la barra la recoge sola.
fn refresh_avatar() {
    let path = sys::account_picture(64);
    // Ruta + fecha de modificación: UserImage.jpg mantiene el nombre aunque cambies la foto
    let key = path.as_ref().map(|p| {
        let t = std::fs::metadata(p).and_then(|m| m.modified()).ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        format!("{p}|{t}")
    });
    GFX.with(|g| {
        if let Some(g) = g.borrow_mut().as_mut() {
            if g.avatar_path != key {
                g.avatar_px = path.as_deref().and_then(load_file_square);
                g.avatar_path = key;
                g.avatar = None;
            }
        }
    });
}

/// Título de la ventana activa (limpio), leído como mucho dos veces por segundo.
fn titulo_activo(app: &str) -> Option<String> {
    static C: Mutex<Option<(Instant, isize, Option<String>)>> = Mutex::new(None);
    let fg = LAST_FG.load(Ordering::Relaxed);
    let mut c = C.lock().unwrap();
    if let Some((t, h, v)) = c.as_ref() { if *h == fg && t.elapsed() < Duration::from_millis(500) { return v.clone(); } }
    let v = if sys::demo() { Some("Notas de la reunión.txt".to_string()) } else {
        let mut b = [0u16; 256];
        let n = unsafe { GetWindowTextW(HWND(fg as *mut _), &mut b) };
        baritems::titulo_limpio(&String::from_utf16_lossy(&b[..n.max(0) as usize]), app)
    };
    *c = Some((Instant::now(), fg, v.clone()));
    v
}

fn refresh_foreground() {
    check_maxed(bar_hwnd());
    let fg = unsafe { GetForegroundWindow() };
    // La propia barra (al abrir un menú) no cuenta como app activa
    // Ninguna ventana de la propia barra (menús, centro de control) cuenta como app activa
    if fg.0.is_null() || sys::window_pid(fg) == std::process::id() { return; }
    LAST_FG.store(fg.0 as isize, Ordering::Relaxed);
    altarrastre::redondear(fg);
    GFX.with(|g| {
        if let Some(g) = g.borrow_mut().as_mut() {
            if let Some(n) = app_name_of(fg) {
                // Cambio de app: el nombre viejo se queda para el fundido cruzado
                if n != g.app_name { g.app_prev = std::mem::replace(&mut g.app_name, n); g.app_at = Instant::now(); }
            }
        }
    });
}

/// ¿La ventana activa ocupa todo su monitor (vídeo, juego, F11)? El escritorio no cuenta.
fn real_fullscreen() -> bool { pantalla_completa_en(barra_principal()) }

/// ¿Hay una app a pantalla completa en la pantalla de la barra ar?
fn pantalla_completa_en(bar: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == barra_principal() || es_otra_barra(fg) || sys::is_shell_window(fg) { return false; }
        // Una ventana MAXIMIZADA normal (con barra de título) nunca es pantalla completa, aunque tape
        // todo el monitor: pasa justo cuando Windows olvida el hueco de la barra (p. ej. al suspender),
        // y tomarla por pantalla completa escondería la barra para siempre.
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 { return false; }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() { return false; }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        // Un vídeo a pantalla completa en OTRA pantalla no esconde la barra
        if mon != MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) { return false; }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return false; }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Oculta la barra solo con una app de verdad a pantalla completa; la muestra en cuanto deja de haberla.
fn sync_fullscreen(hwnd: HWND) {
    let full = real_fullscreen();
    if FULLSCREEN.swap(full, Ordering::Relaxed) == full { return; }
    unsafe {
        if full {
            // Fuera del todo: oculta y sin ser "siempre encima", no tapa ni recibe clics
            let _ = KillTimer(Some(hwnd), TIMER_KEEP);
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW);
        } else {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            // Repintada ya: lo que quedó en su superficie es de cuando se escondió (la hora, la app y la isla
            // de hace minutos) y se llegaba a ver un instante al volver
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
            // Al salir de pantalla completa (juegos que cambian la resolución…) el hueco puede haberse perdido
            if !reserved_ok(hwnd) { reserve(hwnd); }
        }
    }
}

/// Win+D y "mostrar escritorio" esconden las ventanas siempre-encima: la volvemos a mostrar.
fn keep_visible() {
    // Con una app a pantalla completa la barra se queda oculta: nunca competir por estar encima
    if FULLSCREEN.load(Ordering::Relaxed) { return; }
    // "Mostrar escritorio" también esconde los widgets: vuelven a su sitio sobre el fondo
    desk::restack();
    dock::keep_visible();
    mantener_otras();
    let bar = barra_principal();
    unsafe {
        let vis = IsWindowVisible(bar).as_bool();
        let ic = IsIconic(bar).as_bool();
        let mut cloak = 0u32;
        let _ = DwmGetWindowAttribute(bar, DWMWA_CLOAKED, &mut cloak as *mut _ as _, 4);
        if let Some(p) = std::env::var_os("MACBAR_LOG") {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "keep_visible: visible={vis} iconic={ic} cloaked={cloak}");
            }
        }
        if ic { let _ = ShowWindow(bar, SW_RESTORE); }
        if !vis { let _ = ShowWindow(bar, SW_SHOWNOACTIVATE); }
        let _ = SetWindowPos(bar, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
}

fn hit_at(lp: LPARAM, hwnd: HWND) -> Option<Act> {
    let s = scale_of(hwnd);
    let x = (lp.0 & 0xFFFF) as i16 as f32 / s;
    let y = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s;
    GFX.with(|g| {
        g.borrow().as_ref().and_then(|g| {
            g.hits.iter().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, a)| *a)
        })
    })
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    // Cambio de escritorio de seguridad (bloquear/desbloquear, UAC): al volver, se pide el hueco otra vez
    if event == EVENT_SYSTEM_DESKTOPSWITCH {
        unsafe { SetTimer(Some(barra_principal()), TIMER_RESERVE, 1200, None); }
        return;
    }
    if event == EVENT_OBJECT_NAMECHANGE && (id_object != 0 || hwnd != unsafe { GetForegroundWindow() }) { return; }
    if event == EVENT_SYSTEM_FOREGROUND { sync_fullscreen(barra_principal()); guardia_otras(); seguir_foco(hwnd); }
    if event == EVENT_SYSTEM_FOREGROUND && sys::is_shell_window(hwnd) {
        keep_visible();
        // Windows esconde las ventanas en varias fases: reafirmamos durante ~1 s
        KEEP_LEFT.store(8, Ordering::Relaxed);
        unsafe { SetTimer(Some(barra_principal()), TIMER_KEEP, 120, None); }
    }
    refresh_foreground();
    if event == EVENT_SYSTEM_FOREGROUND { dock::poke(); }
    unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
}

unsafe fn wndproc_barra(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER if wp.0 == TIMER_CARD_HOVER => {
                let _ = KillTimer(Some(hwnd), TIMER_CARD_HOVER);
                let still = GFX.with(|g| g.borrow().as_ref().is_some_and(|g| g.isl_hover && g.pressed.is_none() && matches!(g.isl_mode, Mode::Media | Mode::Timer | Mode::Shelf)));
                if still && hwnd == bar_hwnd() && card::hover_opens() && GetAsyncKeyState(VK_LBUTTON.0 as i32) >= 0 { card::open_tab(card::Origin::Hover, None); }
                LRESULT(0)
            }
            WM_TIMER => {
                // Un fotograma más de animación (el pintado vuelve a pedirlo mientras algo se mueva)
                if wp.0 == TIMER_ECO { let _ = KillTimer(Some(hwnd), TIMER_ECO); eco_atrasado(); return LRESULT(0); }
                if wp.0 == TIMER_COLLAPSE || wp.0 == TIMER_FX || wp.0 == TIMER_HUD || wp.0 == TIMER_PROG {
                    let _ = KillTimer(Some(hwnd), wp.0);
                    sin_eco(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    return LRESULT(0);
                }
                if wp.0 == TIMER_RESERVE { let _ = KillTimer(Some(hwnd), TIMER_RESERVE); pantallas::invalidar(); otras_barras(); dock::revisar_pantalla(); sync_fullscreen(hwnd); if !FULLSCREEN.load(Ordering::Relaxed) { reserve(hwnd); } return LRESULT(0); }
                if wp.0 == TIMER_GUARD { guard(hwnd); check_maxed(hwnd); return LRESULT(0); }
                if wp.0 == ocultar::TIMER { ocultar::tic(hwnd, (BAR_H * scale_of(hwnd)).round() as i32); return LRESULT(0); }
                if wp.0 == TIMER_COUNT {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    return LRESULT(0);
                }
                if wp.0 == TIMER_FOCUS {
                    let _ = KillTimer(Some(hwnd), TIMER_FOCUS);
                    let fg = HWND(FOCUS_TARGET.load(Ordering::Relaxed) as *mut _);
                    if GetForegroundWindow() == hwnd {
                        let usable = !fg.0.is_null() && IsWindow(Some(fg)).as_bool() && IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool();
                        let target = if usable { fg } else {
                            sys::app_windows().into_iter().find(|h| *h != hwnd && *h != fg && IsWindowVisible(*h).as_bool() && !IsIconic(*h).as_bool())
                                .unwrap_or_else(|| FindWindowW(w!("Progman"), None).unwrap_or_default())
                        };
                        if !target.0.is_null() { let _ = SetForegroundWindow(target); }
                    }
                    return LRESULT(0);
                }
                if wp.0 == TIMER_KEEP {
                    keep_visible();
                    if KEEP_LEFT.fetch_sub(1, Ordering::Relaxed) <= 1 { let _ = KillTimer(Some(hwnd), TIMER_KEEP); }
                    return LRESULT(0);
                }
                if wp.0 == TIMER_ANIM {
                    step_eq();
                    // Sin ecualizador a la vista (isla desplegada, aviso, temporizador): no hace falta repintar
                    if !GFX.with(|g| g.borrow().as_ref().is_some_and(|g| g.eq_visible)) { return LRESULT(0); }
                    if paint_eq() { return LRESULT(0); }
                } else {
                    if wp.0 == TIMER_TICK { let t = GetLocalTime(); SetTimer(Some(hwnd), TIMER_TICK, next_tick_ms(t.wSecond, t.wMilliseconds), None); }
                    refresh_foreground(); refresh_avatar(); sync_fullscreen(hwnd);
                    if !reserved_ok(hwnd) { reserve(hwnd); }
                    live::enfoque_tick();
                    // Batería baja: aviso en la isla al bajar del 20 %, 10 % y 5 % (sin cargador)
                    if let Some((pct, ac)) = battery() {
                        let warn = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| {
                            if ac { g.low_warned = 100; return None; }
                            let th = [5u8, 10, 20].into_iter().find(|t| pct <= *t && g.low_warned > *t)?;
                            g.low_warned = th;
                            Some(pct)
                        }));
                        if let Some(p) = warn { live::show(live::Hud::LowBat(p), 4500); }
                        // Llena con el cargador puesto: se avisa una vez (vuelve a avisar tras desenchufar)
                        let full = GFX.with(|g| g.borrow_mut().as_mut().is_some_and(|g| {
                            if !ac { g.full_warned = false; return false; }
                            if pct >= 100 && !g.full_warned { g.full_warned = true; return true; }
                            false
                        }));
                        if full { live::show(live::Hud::Full, 3000); }
                    }
                    // Ahorro de batería que se enciende o se apaga
                    let saver = { let mut s = SYSTEM_POWER_STATUS::default(); unsafe { GetSystemPowerStatus(&mut s).is_ok() }.then_some(s.SystemStatusFlag == 1) };
                    if let Some(on) = saver {
                        let ch = GFX.with(|g| g.borrow_mut().as_mut().map(|g| { let c = g.saver.is_some_and(|l| l != on); g.saver = Some(on); c }).unwrap_or(false));
                        if ch { live::show(live::Hud::Saver(on), 2400); }
                    }
                    // Disco del sistema casi lleno: una vez por sesión (con la barra de cuánto)
                    let d = ccenter::disk_used();
                    let disk = GFX.with(|g| g.borrow_mut().as_mut().is_some_and(|g| { if d >= 95.0 && !g.disk_warned { g.disk_warned = true; true } else { false } }));
                    if disk { live::show(live::Hud::Disk(d.round() as u8), 4000); }
                    let u = current_usage();
                    GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.usage = u; });
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_FACETEST => {
                match wp.0 { 7 => settings::open(), 20 => click(hwnd, Act::Bluetooth), 23 => click(hwnd, Act::Wifi), 24 => click(hwnd, Act::Logo), 21 | 22 => bluetooth::test_hud(wp.0 == 21),
                    // Prueba de varias pantallas: activa la barra de prueba (30) o la principal (31)
                    30 => if let Some(o) = pantallas::otras().first() { activar(HWND(o.0 as *mut _), true) },
                    31 => activar(barra_principal(), true),
                    32 => if let Some(o) = pantallas::otras().first() { let oh = HWND(o.0 as *mut _); activar(oh, true); con_gfx(oh, || click(oh, Act::Clock)); },
                    33 => for (h, _) in pantallas::otras() { destruir_otra(HWND(h as *mut _)); },
                    w => faces::set(w == 1) }
                LRESULT(0)
            }
            faces::WM_FACE => { if wp.0 == 2 { faces::on_dblclick(lp); } else { faces::on_face_msg(wp); } LRESULT(0) }
            WM_COPYDATA if actividad::recibir(lp) => LRESULT(1),
            automatizar::WM_AUTO => { automatizar::hacer_cola(); LRESULT(0) }
            esquinas::WM_ESQUINA => { esquinas::hacer(wp.0); LRESULT(0) }
            WM_HOTKEY if wp.0 as i32 == faces::HOTKEY_ID => { faces::toggle(); LRESULT(0) }
            WM_HOTKEY if wp.0 as i32 >= atajos::ID0 => { atajos::pulsado(wp.0 as i32); LRESULT(0) }
            WM_CARDTEST => { match wp.0 { 1 => card::open(card::Origin::Click), 2 => card::test_hover(Some(lp.0 as u8)), 3 => card::open_tab(card::Origin::Click, Some(card::Tab::Timer)), 4 => card::test_switch(card::Tab::Media), 5 => card::test_switch(card::Tab::Timer), 6 => card::open_tab(card::Origin::Click, Some(card::Tab::Shelf)), 7 => card::drop_hover(lp.0 == 1), 8 => card::open_tab(card::Origin::Click, Some(card::Tab::Glance)), 9 => card::open_tab(card::Origin::Click, Some(card::Tab::Call)), 10 => card::test_switch(card::Tab::Audio), _ => card::close(card::Why::Toggle) } LRESULT(0) }
            WM_MEDIA => {
                card::media_changed();
                let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                // Canción nueva: la isla se despliega 3,5 s para enseñarla y vuelve a encogerse
                let key = MEDIA.lock().unwrap().as_ref().map(|m| format!("{}\u{1}{}", m.title, m.artist)).unwrap_or_default();
                let fresh = GFX.with(|g| g.borrow_mut().as_mut().map(|g| {
                    let f = !key.is_empty() && g.track_key != key;
                    g.track_key = key.clone();
                    if f { g.expand_until = Some(Instant::now() + Duration::from_millis(3500)); }
                    f
                }).unwrap_or(false));
                if fresh { SetTimer(Some(hwnd), TIMER_COLLAPSE, 3600, None); }
                // La animación solo corre mientras suena algo (10 fps: suave y casi sin gasto)
                if playing { SetTimer(Some(hwnd), TIMER_ANIM, 100, None); } else {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                    GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.eq = [0.0; 5]; });
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_DROPFILES => {
                // Archivos soltados sobre la barra: a la bandeja del notch
                let hd = HDROP(wp.0 as _);
                let n = DragQueryFileW(hd, u32::MAX, None);
                let mut paths = Vec::new();
                for i in 0..n {
                    let mut buf = [0u16; 1024];
                    let l = DragQueryFileW(hd, i, Some(&mut buf));
                    paths.push(String::from_utf16_lossy(&buf[..l as usize]));
                }
                DragFinish(hd);
                live::shelf_add(paths);
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                // Rueda sobre la zona central (el notch): volumen; sobre el escritorio virtual, pasa de uno a
                // otro; en el resto, lo elegido en Configuración → Barra de menús → Gestos
                // (WM_MOUSEWHEEL trae la posición en pantalla, no en la ventana)
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut pt);
                let lpc = LPARAM(((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
                let x = pt.x as f32 / scale_of(hwnd);
                let w = pantallas::de_ventana(hwnd).ancho() as f32 / scale_of(hwnd);
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                let pasos = if d > 0 { 1 } else { -1 } * (d.abs() / 120).max(1);
                // Escritorios: un salto por gesto (los touchpads mandan muchos pasitos)
                let salto = |dir: i32| {
                    static ULT: Mutex<Option<Instant>> = Mutex::new(None);
                    let mut u = ULT.lock().unwrap();
                    if u.is_none_or(|t| t.elapsed() > Duration::from_millis(450)) { *u = Some(Instant::now()); mision::escritorio(-dir); }
                };
                if hit_at(lpc, hwnd) == Some(Act::Escritorios) { salto(pasos.signum()); }
                else if (x - w / 2.0).abs() < 280.0 { live::nudge_volume(pasos); }
                else {
                    match baritems::rueda() {
                        baritems::Rueda::Nada => {}
                        baritems::Rueda::Volumen => live::nudge_volume(pasos),
                        baritems::Rueda::Escritorio => salto(pasos.signum()),
                        baritems::Rueda::Brillo => { std::thread::spawn(move || {
                            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                            if let Some(wm) = ccenter::Wmi::new() { if let Some(b) = wm.brightness() { let _ = wm.set_brightness((b + 0.05 * pasos as f32).clamp(0.0, 1.0)); } }
                        }); }
                    }
                }
                LRESULT(0)
            }
            0x020E /* WM_MOUSEHWHEEL */ => {
                let x = (lp.0 & 0xFFFF) as i16 as f32 / scale_of(hwnd);
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                let m = MEDIA.lock().unwrap().clone();
                let act = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| {
                    let r = g.isl_rect;
                    if m.is_none() || x < r.left - 24.0 || x > r.right + 24.0 { return None; }
                    // Un gesto = un salto: se suma el desplazamiento y hay 600 ms de espera entre saltos
                    if g.swipe.1.elapsed() > Duration::from_millis(300) { g.swipe.0 = 0; }
                    g.swipe.0 += d;
                    g.swipe.1 = Instant::now();
                    if g.swipe.0.abs() < 120 || g.swipe.2.elapsed() < Duration::from_millis(600) { return None; }
                    let dir = g.swipe.0.signum();
                    g.swipe.0 = 0;
                    g.swipe.2 = Instant::now();
                    g.nudge = (dir as f32, Instant::now());
                    Some(dir)
                }));
                if let (Some(dir), Some(m)) = (act, m) {
                    if dir > 0 && m.can_next { media(Cmd::Next); } else if dir < 0 && m.can_prev { media(Cmd::Prev); }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            0x031D /* WM_CLIPBOARDUPDATE */ => { live::clipboard_changed(hwnd); LRESULT(0) }
            WM_DEVICECHANGE => {
                // Memoria USB conectada o quitada (solo unidades de disco locales, no CD ni red)
                if (wp.0 == 0x8000 || wp.0 == 0x8004) && lp.0 != 0 {
                    let p = lp.0 as *const u8;
                    let kind = *(p.add(4) as *const u32);
                    if kind == 2 {
                        let mask = *(p.add(12) as *const u32);
                        let flags = *(p.add(16) as *const u16);
                        if flags == 0 && mask != 0 {
                            live::USB_LETTER.store(b'A' + mask.trailing_zeros() as u8, Ordering::Relaxed);
                            live::show(live::Hud::Usb(wp.0 == 0x8000), 2600);
                        }
                    }
                }
                LRESULT(1)
            }
            live::WM_VDESK => { desk::virtual_desktop_changed(); LRESULT(0) }
            WM_WEATHER | live::WM_HUD | live::WM_NET => {
                // Lo que merece recordarse, al historial de la tarjeta (aquí: show() puede llamarse con cerrojos tomados)
                if msg == live::WM_HUD { if let Some(h) = live::current().filter(|h| live::en_historial(*h)) { let (gl, txt, _) = hud_parts(h); live::anotar(gl, txt); if live::sonido_on() { live::sonar(); } } }
                card::media_changed(); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            WM_POWERBROADCAST if wp.0 == 0x12 /* PBT_APMRESUMEAUTOMATIC */ || wp.0 == 7 /* PBT_APMRESUMESUSPEND */ => {
                // Al volver de suspensión Windows rehace las pantallas: la barra vuelve a mostrarse y pide el hueco otra vez (ahora y en 2 s)
                FULLSCREEN.store(false, Ordering::Relaxed);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                reserve(hwnd);
                SetTimer(Some(hwnd), TIMER_RESERVE, 2000, None);
                LRESULT(1)
            }
            m if m == RegisterWindowMessageW(w!("TaskbarCreated")) => { reserve(hwnd); LRESULT(0) }
            WM_POWERBROADCAST => {
                // Cargador conectado o desconectado: la isla lo enseña un momento
                if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize {
                    if let Some((pct, ac)) = battery() {
                        let changed = GFX.with(|g| g.borrow_mut().as_mut().map(|g| { let c = g.last_ac.is_some_and(|l| l != ac); g.last_ac = Some(ac); c }).unwrap_or(false));
                        if changed { live::show(live::Hud::Power(pct, ac), 2600); }
                        bateria::vigilar(pct, ac);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(1)
            }
            WM_USAGE => {
                let u = current_usage();
                // Al cruzar el 50, 75 o 90 % del uso semanal, la isla lo avisa
                let crossed = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| {
                    let old = g.usage.map(|x| x.0).unwrap_or(0.0);
                    g.usage = u;
                    let new = u?.0;
                    [90.0f32, 75.0, 50.0].into_iter().find(|t| old > 0.0 && old < *t && new >= *t).map(|_| new)
                }));
                let o = asistentes::opciones();
                if let Some(p) = crossed.filter(|_| o.avisos && o.claude_uso) { live::show(live::Hud::Claude(p.round() as u8), 3500); }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let h = hit_at(lp, hwnd);
                let (mx, my) = ((lp.0 & 0xFFFF) as i16 as f32 / scale_of(hwnd), ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / scale_of(hwnd));
                let over = GFX.with(|g| g.borrow_mut().as_mut().map(|g| {
                    let r = g.isl_rect;
                    let o = mx >= r.left - 4.0 && mx <= r.right + 4.0 && my >= 0.0 && my <= BAR_H;
                    let c = g.isl_hover != o; g.isl_hover = o; c
                }).unwrap_or(false));
                if over { let _ = InvalidateRect(Some(hwnd), None, false); }
                // Abrir al pasar el ratón: 450 ms quieto encima de la isla (cada movimiento reinicia la espera)
                if hwnd == bar_hwnd() && card::hover_opens() && GFX.with(|g| g.borrow().as_ref().is_some_and(|g| g.isl_hover && g.isl_w > 20.0)) && !card::is_open() {
                    SetTimer(Some(hwnd), TIMER_CARD_HOVER, 450, None);
                }
                let changed = GFX.with(|g| g.borrow_mut().as_mut().map(|g| { let c = g.hover != h; g.hover = h; c }).unwrap_or(false));
                if changed { let _ = InvalidateRect(Some(hwnd), None, false); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.hover = None; g.isl_hover = false; g.pressed = None; });
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                // Estado pulsado al instante; menús y paneles se abren al pulsar (como en macOS), el resto al soltar
                let a = hit_at(lp, hwnd);
                // Doble clic en un hueco vacío: lo elegido en Gestos (la barra no pide CS_DBLCLKS: se cuenta a mano)
                if a.is_none() {
                    static ULT: Mutex<Option<(Instant, isize)>> = Mutex::new(None);
                    let mut u = ULT.lock().unwrap();
                    let lejos = |p: isize| ((p & 0xFFFF) as i16 as i32 - (lp.0 & 0xFFFF) as i16 as i32).abs() > 6;
                    if u.is_some_and(|(t, p)| t.elapsed().as_millis() < GetDoubleClickTime() as u128 && !lejos(p)) { *u = None; drop(u); gesto(baritems::doble()); }
                    else { *u = Some((Instant::now(), lp.0)); }
                }
                GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.pressed = a; });
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = UpdateWindow(hwnd);
                if let Some(a) = a.filter(|a| a.on_press()) { click(hwnd, a); }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let pressed = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| g.pressed.take()));
                // Solo cuenta si se suelta sobre el mismo botón que se pulsó
                if let Some(a) = hit_at(lp, hwnd).filter(|a| !a.on_press() && Some(*a) == pressed) { click(hwnd, a); }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                if msg == WM_SETTINGCHANGE && wp.0 == 0x14 /* SPI_SETDESKWALLPAPER */ { profiles::fondo_cambiado(); }
                // Pantallas conectadas o desconectadas: la barra vuelve a la suya (o a la principal)
                pantallas::invalidar();
                if msg == WM_DISPLAYCHANGE { otras_barras(); }
                let otra = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize != pantallas::de_ventana(hwnd).hm;
                if msg == WM_DISPLAYCHANGE { dock::revisar_pantalla(); }
                if otra { reserve(hwnd); } else if reserved_ok(hwnd) { position_appbar(hwnd); fix_maximized(hwnd); } else { reserve(hwnd); }
                // Pantallas y DPI tardan en asentarse: se repite cuando Windows ha terminado de recolocarlo todo
                // (no con WM_SETTINGCHANGE: reservar el hueco lo emite y entraríamos en bucle)
                if msg != WM_SETTINGCHANGE { SetTimer(Some(hwnd), TIMER_RESERVE, 1500, None); }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_WINDOWPOSCHANGED => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_WINDOWPOSCHANGED, &mut abd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_APPBAR => {
                // App a pantalla completa (vídeo, juegos): la barra se esconde detrás
                // Windows también lo avisa cuando solo queda el escritorio: no nos fiamos y lo comprobamos
                if wp.0 as u32 == ABN_FULLSCREENAPP { sync_fullscreen(hwnd); }
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                // Clic central sobre la isla: pausa o reanuda (el clic normal abre la tarjeta)
                let s = scale_of(hwnd);
                let (mx, my) = ((lp.0 & 0xFFFF) as i16 as f32 / s, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s);
                let in_isl = GFX.with(|g| g.borrow().as_ref().is_some_and(|g| { let r = g.isl_rect; mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom }));
                if in_isl && MEDIA.lock().unwrap().is_some() { media(Cmd::Toggle); }
                else if !in_isl && hit_at(lp, hwnd).is_none() { gesto(baritems::central()); }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                // Menú de la propia barra: inicio con Windows, configuración, salir
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let none: Box<dyn Fn(POINT) -> Option<usize>> = Box::new(|_| None);
                // Sobre la isla: controles de música; en el resto: menú de la barra
                let in_isl = { let s = scale_of(hwnd); let (mx, my) = ((lp.0 & 0xFFFF) as i16 as f32 / s, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s); GFX.with(|g| g.borrow().as_ref().is_some_and(|g| { let r = g.isl_rect; mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom })) };
                let island = MEDIA.lock().unwrap().clone().filter(|_| in_isl);
                let menu = match &island {
                    Some(m) => menus::island_menu(&m.title, &m.artist, m.playing),
                    None => menus::bar_menu(),
                };
                let fg = last_fg();
                if let menus::Outcome::Picked(a) = menus::track(hwnd, menu, pt.x, pt.y, false, usize::MAX, 0, none) {
                    if let Some(id) = menus::perform(hwnd, fg, a) { bar_action(hwnd, id); }
                }
                give_back_focus(hwnd, fg);
                LRESULT(0)
            }
            WM_DESTROY => {
                for (h, _) in pantallas::otras() { destruir_otra(HWND(h as *mut _)); }
                if bar_bottom() { windows_taskbar(true); }
                dock::stop();
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_REMOVE, &mut abd);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// Modo línea de estado de Claude Code: lee el JSON de stdin, guarda el uso semanal
/// para la barra e imprime "Semana N %". Sin ventana, sin mutex: termina al momento.
fn statusline_mode() {
    use std::io::{Read, Write};
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    // Solo el bloque seven_day dentro de rate_limits (no confundir con context_window)
    let week = input.find("\"rate_limits\"").and_then(|i| {
        let rl = &input[i..];
        let s = &rl[rl.find("\"seven_day\"")?..];
        let s = &s[..s.find('}').map(|e| e + 1).unwrap_or(s.len())];
        Some((json_num(s, "used_percentage")?, json_num(s, "resets_at").unwrap_or(0.0)))
    });
    if let Some((pct, resets)) = week {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = std::fs::create_dir_all(sys::config_dir());
        // Escritura atómica: la barra nunca lee un archivo a medias
        let tmp = sys::config_dir() + "\\claude_usage.tmp";
        if std::fs::write(&tmp, format!("{pct}\n{resets}\n{now}\n")).is_ok() {
            let _ = std::fs::rename(&tmp, usage_path());
        }
        let _ = writeln!(std::io::stdout(), "{}", i18n::tf("Semana {} %", &[&(pct.round() as i64)]));
    }
}

fn usage_path() -> String { sys::config_dir() + "\\claude_usage.txt" }

/// Último uso semanal leído de la barra inferior de Claude Desktop, con su hora de lectura.
static USAGE_UIA: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
const WM_USAGE: u32 = WM_USER + 4;

/// Ventana principal de la app de escritorio de Claude (no las de Claude Code, que no tienen ventana).
fn claude_window() -> Option<HWND> {
    sys::app_windows().into_iter().find(|h| {
        let exe = sys::process_path(sys::real_pid(*h)).unwrap_or_default().to_lowercase();
        exe.ends_with("\\claude.exe") && !exe.contains("claude-code")
    })
}

/// Busca en el árbol de accesibilidad de Claude Desktop el texto "Semana N % · …" de su barra inferior.
/// Solo acepta un elemento corto que EMPIECE así, para no confundirlo con texto de una conversación.
fn uia_weekly(uia: &IUIAutomation, h: HWND) -> Option<f32> {
    unsafe {
        let root = uia.ElementFromHandle(h).ok()?;
        let cond = uia.CreateTrueCondition().ok()?;
        let all = root.FindAll(TreeScope_Descendants, &cond).ok()?;
        for i in 0..all.Length().ok()? {
            let Ok(el) = all.GetElement(i) else { continue };
            let Ok(name) = el.CurrentName() else { continue };
            let name = name.to_string();
            if name.chars().count() > 40 { continue; }
            let rest = name.strip_prefix("Semana ").or_else(|| name.strip_prefix("Week "));
            let Some(rest) = rest else { continue };
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
            if digits.is_empty() || !rest[digits.len()..].trim_start().starts_with('%') { continue; }
            if let Ok(v) = digits.replace(',', ".").parse::<f32>() { return Some(v); }
        }
        None
    }
}

/// Hilo que lee el uso semanal de Claude Desktop una vez por minuto (solo si la app está abierta).
fn usage_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return };
        loop {
            let mut wait = 60;
            // Sin el % de Claude a la vista no se lee nada (recorrer su árbol de accesibilidad cuesta)
            if !baritems::layout().shown(baritems::Item::Claude) || !asistentes::opciones().claude_uso {
                std::thread::sleep(Duration::from_secs(15));
                continue;
            }
            let win = claude_window();
            if CLAUDE_UP.swap(win.is_some(), Ordering::Relaxed) != win.is_some() {
                let _ = PostMessageW(Some(bar_hwnd()), WM_USAGE, WPARAM(0), LPARAM(0));
            }
            if let Some(h) = win {
                let mut v = uia_weekly(&uia, h);
                // La primera consulta despierta la accesibilidad de Electron: se reintenta enseguida
                if v.is_none() { std::thread::sleep(Duration::from_secs(3)); v = uia_weekly(&uia, h); }
                if let Some(pct) = v {
                    *USAGE_UIA.lock().unwrap() = Some((pct, Instant::now()));
                    let _ = PostMessageW(Some(bar_hwnd()), WM_USAGE, WPARAM(0), LPARAM(0));
                } else { wait = 20; }
            } else { wait = 15; }
            std::thread::sleep(Duration::from_secs(wait));
        }
    }
}

/// Uso semanal a mostrar: el de Claude Desktop si es reciente (< 10 min); si no, el de la línea de estado.
fn current_usage() -> Option<(f32, u64)> {
    let uia = USAGE_UIA.lock().unwrap().filter(|(_, t)| t.elapsed() < Duration::from_secs(600));
    match uia { Some((p, _)) => Some((p, 0)), None => read_usage() }
}

/// Uso semanal guardado por la línea de estado: (porcentaje, reinicio en segundos Unix).
/// None si no hay dato o si la semana ya se reinició (el dato viejo ya no vale).
fn read_usage() -> Option<(f32, u64)> {
    let txt = std::fs::read_to_string(usage_path()).ok()?;
    let mut l = txt.lines();
    let pct: f32 = l.next()?.trim().parse().ok()?;
    let resets: f64 = l.next()?.trim().parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if resets > 0.0 && (resets as u64) < now { return None; }
    Some((pct, resets as u64))
}

/// ¿Ya falló 3 veces en el último minuto? (mira las horas de las últimas líneas de crash.log)
fn restart_storm() -> bool {
    let Ok(txt) = std::fs::read_to_string(sys::config_dir() + "\\crash.log") else { return false };
    let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let now_s = |h: u16, m: u16, s: u16| h as i32 * 3600 + m as i32 * 60 + s as i32;
    let cur = now_s(now.wHour, now.wMinute, now.wSecond);
    let today = format!("{}-{:02}-{:02}", now.wYear, now.wMonth, now.wDay);
    txt.lines().rev().take(5).filter(|l| {
        let Some(rest) = l.strip_prefix(&today) else { return false };
        let p: Vec<i32> = rest.trim().get(..8).unwrap_or("").split(':').filter_map(|x| x.parse().ok()).collect();
        p.len() == 3 && (cur - (p[0] * 3600 + p[1] * 60 + p[2])).abs() <= 60
    }).count() >= 3
}

/// Qué enseñar al arrancar según dónde está este exe y lo que haya instalado (ver `instalar::decidir`).
/// Devuelve si hay que seguir arrancando la barra aquí. `forzar`: `--instalar` (el botón de Configuración).
fn bienvenida_al_arrancar(forzar: bool) -> bool {
    use instalar::Pantalla as P;
    // Portátil: se queda donde está, sin ofrecer instalarse
    if sys::portatil().is_some() && !forzar { return true; }
    let v = match instalar::decidir(&instalar::entrada(forzar)) {
        P::Nada => return true,
        P::AbrirInstalada { cerrar } => {
            if cerrar { instalar::cerrar_instancias(); }
            instalar::lanzar(&instalar::rutas().exe, cerrar);
            return false;
        }
        P::Bienvenida => bienvenida::Vista::Bienvenida,
        P::Mover => bienvenida::Vista::Mover,
        P::Actualizar { de } => bienvenida::Vista::Actualizar { de },
        P::MasVieja { instalada } => bienvenida::Vista::MasVieja { instalada },
    };
    // Una sola ventana a la vez (dos dobles clics seguidos)
    let _candado = unsafe {
        let m = CreateMutexW(None, true, w!("glassbar-bienvenida"));
        if GetLastError() == ERROR_ALREADY_EXISTS { return false; }
        m
    };
    bienvenida::mostrar(v) == bienvenida::Salida::Seguir
}

fn main() {
    // `glassbar activity --title … --progress …`: se lo dice al Glassbar abierto y sale
    { let args: Vec<String> = std::env::args().collect(); if actividad::es_orden(&args) { std::process::exit(actividad::cli(&args)); } }
    if std::env::args().any(|a| a == "--statusline") { statusline_mode(); return; }
    // Prueba del cuentagotas: `glassbar --picker` lo abre y escribe el color elegido (nada si se cancela)
    // Enlace «Instalar» de la galería de temas (glassbar://tema?…): pregunta, lo pone y reabre la barra
    { let a: Vec<String> = std::env::args().collect(); if let Some(i) = a.iter().position(|x| x == "--enlace") { unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); } std::process::exit(profiles::instalar_enlace(a.get(i + 1).map(String::as_str).unwrap_or(""))); } }
    if std::env::args().any(|a| a == "--picker") { if let Some((r, g, b)) = picker::pick() { println!("#{r:02X}{g:02X}{b:02X}"); } return; }
    // Prueba de la nota: `glassbar --nota` la abre con un bucle de mensajes mínimo (sale al cerrarla)
    if std::env::args().any(|a| a == "--nota") {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            notes::toggle();
            let mut msg = MSG::default();
            while notes::is_open() && GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        return;
    }
    // Render fuera de pantalla de cada widget × diseño × tamaño a PNG (sin ventanas; ver desk/shot.rs).
    // Antes del aviso de fallos (no relanza nada) y del candado de instancia única: corre aparte del Glassbar que esté abierto
    // (sale con TerminateProcess: con `exit`, algo al descargar las DLL dejaba 2170 como código de salida)
    if let Ok(dir) = std::env::var("MACBAR_WIDGETSHOT") {
        let code = desk::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    // Lo mismo para el Dock (ver dock/shot.rs)
    if let Ok(dir) = std::env::var("MACBAR_DOCKSHOT") { std::process::exit(dock::shot::run(&dir)); }
    // Y para el Launchpad (ver launchpad.rs)
    if let Ok(dir) = std::env::var("MACBAR_LAUNCHPADSHOT") { std::process::exit(launchpad::shot(&dir)); }
    // Y el efecto al minimizar hacia el Dock, fotograma a fotograma con una ventana de demostración (ver dock/genio.rs)
    if let Ok(dir) = std::env::var("MACBAR_GENIESHOT") { std::process::exit(dock::genio::shot::run(&dir)); }
    // Y para el Alt+Tab propio, con ventanas de mentira (ver dock/alttab.rs): no instala ningún gancho
    if let Ok(dir) = std::env::var("MACBAR_ALTTABSHOT") { std::process::exit(dock::alttab::shot(&dir)); }
    // Y para los paneles de la barra y el centro de control (ver panelshot.rs)
    if let Ok(dir) = std::env::var("MACBAR_PANELSHOT") { std::process::exit(panelshot::run(&dir)); }
    // Render fuera de pantalla de los menús propios (oscuro y claro, 1x y 1,5x) y su hoja de contactos
    if let Ok(dir) = std::env::var("MACBAR_MENUSHOT") {
        let code = popmenu::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    // Diagnóstico de solo lectura del Bluetooth: qué radio y qué dispositivos ve Windows (no cambia nada)
    if let Ok(path) = std::env::var("MACBAR_BTLIST") { std::process::exit(bluetooth::dump(&path)); }
    // ---- instalación por usuario (ver instalar.rs y bienvenida.rs), antes de todo lo de la barra
    if std::env::args().any(|a| a == "--comprobar-instalacion") { instalar::comprobar_instalacion(); return; }
    // Modo de prueba de la instalación: también los ajustes van dentro de su carpeta (antes de leer nada)
    if let Some(r) = instalar::raiz_prueba() { unsafe { std::env::set_var("APPDATA", r.join("AppData")); } }
    // Render fuera de pantalla de la ventana de la instalación (oscuro y claro, 1x y 1,5x) y su hoja de contactos
    // Render fuera de pantalla de la captura anotada sobre una imagen de muestra (ver anotar/shot.rs)
    if let Ok(dir) = std::env::var("MACBAR_ANNOTATESHOT") {
        let code = anotar::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    if let Ok(dir) = std::env::var("MACBAR_WELCOMESHOT") {
        let code = bienvenida::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    {
        let arg = |a: &str| std::env::args().any(|x| x == a);
        if arg("--desinstalar") {
            if arg("--silencioso") { std::process::exit(instalar::desinstalar_silencioso()); }
            bienvenida::mostrar(bienvenida::Vista::Desinstalar);
            instalar::al_salir();
            return;
        }
        if arg("--instalar") && arg("--silencioso") { std::process::exit(instalar::instalar_silencioso()); }
        if arg("--instancia-prueba") && instalar::raiz_prueba().is_some() { instalar::instancia_prueba(); return; }
        // Fuera de su sitio: bienvenida, mover, actualizar… (no tras un fallo o un reinicio, ni en las
        // instancias de prueba de MACBAR_INSTANCIA)
        let relanzada = arg("--tras-fallo") || arg("--reinicio");
        let aparte = std::env::var("MACBAR_INSTANCIA").is_ok_and(|s| !s.is_empty());
        if !relanzada && !aparte && !bienvenida_al_arrancar(arg("--instalar")) { return; }
    }
    // Si algo falla (panic), queda escrito dónde, antes de que el proceso se cierre
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let hilo = std::thread::current().name().unwrap_or("?").to_string();
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} hilo {hilo}: {msg} ({loc})\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let _ = std::fs::create_dir_all(sys::config_dir());
        // Si cae con la barra abajo, la de Windows no puede quedarse escondida
        if bar_bottom() { windows_taskbar(true); }
        // Ni si el Dock la había ocultado
        dock::on_crash();
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sys::config_dir() + "\\crash.log") { let _ = f.write_all(line.as_bytes()); }
        // Y se vuelve a abrir sola (salvo que ya haya fallado 3 veces en el último minuto: así no entra en bucle)
        if !restart_storm() {
            if let Ok(exe) = std::env::current_exe() {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new(exe).arg("--tras-fallo").creation_flags(0x0000_0008 /* DETACHED_PROCESS */).spawn();
            }
        }
    }));
    // Prueba del relanzado: MACBAR_FALLO_PRUEBA=1 provoca un fallo a los 3 s (solo esa vez)
    if std::env::var_os("MACBAR_FALLO_PRUEBA").is_some() && !std::env::args().any(|a| a == "--tras-fallo") {
        std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(3)); panic!("fallo de prueba"); });
    }
    if let Ok(q) = std::env::var("MACBAR_SEARCHTEST") { search::selftest(&q); return; }
    if std::env::var("MACBAR_MISIONTEST").is_ok() || std::env::var("MACBAR_GALERIATEST").is_ok() { unsafe { let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); } }
    if std::env::var("MACBAR_MISIONTEST").is_ok() { mision::prueba(); return; }
    if let Ok(p) = std::env::var("MACBAR_GALERIATEST") { galeria::prueba(&p); return; }
    if std::env::var("MACBAR_PHONETEST").is_ok() { phone::selftest(); return; }
    if let Ok(t) = std::env::var("MACBAR_AVISOSTEST") { avisos_win::prueba_lectura(&t); return; }
    if let Some(pid) = std::env::var("MACBAR_SALIDATEST").ok().and_then(|v| v.parse().ok()) { audioout::prueba_salida(pid); return; }
    unsafe {
        // Una sola instancia (MACBAR_INSTANCIA=nombre: otra aparte, para medir una copia en un escritorio
        // de Win32 propio sin chocar con la que está abierta)
        let instancia = std::env::var("MACBAR_INSTANCIA").ok().filter(|s| !s.is_empty());
        let mutex_of = |base: &str| HSTRING::from(match &instancia { Some(s) => format!("{base}-{s}"), None => base.to_string() });
        let relaunched = std::env::args().any(|a| a == "--tras-fallo" || a == "--reinicio");
        // Toma un candado con nombre. Si ya lo tiene otro proceso y esta es una relanzada (tras un fallo o
        // un reinicio), la instancia anterior aún está cerrándose: se espera hasta 10 s a que lo suelte.
        let take = |name: &HSTRING| -> Option<windows::core::Result<HANDLE>> {
            let mut m = CreateMutexW(None, true, name);
            if GetLastError() != ERROR_ALREADY_EXISTS { return Some(m); }
            if !relaunched { if let Ok(h) = m.as_ref() { let _ = CloseHandle(*h); } return None; }
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(250));
                if let Ok(h) = m.as_ref() { let _ = CloseHandle(*h); }
                m = CreateMutexW(None, true, name);
                if GetLastError() != ERROR_ALREADY_EXISTS { return Some(m); }
            }
            if let Ok(h) = m.as_ref() { let _ = CloseHandle(*h); }
            None
        };
        let Some(_mutex) = take(&mutex_of("glassbar-single-instance")) else { return };
        // El candado que usaba la app cuando se llamaba macbar. Glassbar también lo toma (y lo guarda
        // mientras vive): así un macbar viejo que se abra después ve «ya hay una abierta» y se cierra solo,
        // y si el que está abierto es un macbar viejo, Glassbar no arranca una segunda barra encima.
        let Some(_mutex_legacy) = take(&mutex_of("macbar-single-instance")) else {
            if !relaunched {
                let txt = HSTRING::from(i18n::t("Hay abierta una versión anterior de esta app (macbar). Ciérrala desde su menú (Salir de macbar) y vuelve a abrir Glassbar."));
                MessageBoxW(None, &txt, w!("Glassbar"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND);
            }
            return;
        };
        // Datos y arranque de cuando la app se llamaba macbar: se copian una vez a %APPDATA%\glassbar
        // (antes de leer nada de la configuración) y la entrada vieja de inicio pasa a la nueva
        sys::migrate_legacy_data_now();
        sys::migrate_legacy_autostart();
        // Restos de una actualización (el exe viejo apartado)
        instalar::limpiar_restos();
        // Buscar actualizaciones (solo la copia instalada; una vez al día como mucho)
        actualizar::empezar();
        diagnostico::novedades_al_arrancar();
        eventos::empezar();
        avisos_win::empezar();
        scripts::empezar();
        automatizar::empezar();
        relojes::empezar();
        if ci::repo().is_some() { ci::empezar(); }
        // Demostración: unos avisos de antes en el historial de la tarjeta
        if sys::demo() {
            *live::HISTORIAL.lock().unwrap() = vec![
                ("9:12".into(), "\u{E702}", "AirPods Pro · 80 %".into()),
                ("11:40".into(), "\u{E896}", "informe.pdf".into()),
                ("13:05".into(), "\u{E722}", i18n::t("Captura guardada").into()),
            ];
        }
        // Pruebas: «crono» lo arranca; «pasta» pone un temporizador con nombre y otro en espera
        match std::env::var("MACBAR_RELOJTEST").as_deref() {
            Ok("crono") => relojes::crono_empezar(),
            Ok("pasta") => { relojes::temporizador("Pasta", 600); relojes::temporizador("Horno", 1500); }
            _ => {}
        }
        if !sys::demo() { instalar::asegurar_protocolo(); }
        // Si cae por otra causa (no un panic), Windows la vuelve a abrir (tras llevar abierta al menos un minuto)
        let _ = windows::Win32::System::Recovery::RegisterApplicationRestart(w!("--tras-fallo"), windows::Win32::System::Recovery::REGISTER_APPLICATION_RESTART_FLAGS(0));

        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        profiles::load_accent();
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(None).unwrap();
        let class = w!("GlassbarWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap(),
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hwnd = crear_ventana_barra(hinst.into(), class, pantallas::principal().rc);
        BAR_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        BAR_MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        EN_GFX.set(hwnd.0 as isize);


        menus::enable_dark_menus();
        // Si Glassbar se cerró con el panel de Windows transparente, se deja como estaba
        tray::repair();
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && fg != hwnd { LAST_FG.store(fg.0 as isize, Ordering::Relaxed); }
        GFX.with(|g| *g.borrow_mut() = Some(nuevo_gfx()));

        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
        appbar(ABM_NEW, &mut abd);
        position_appbar(hwnd);
        // Soltar archivos en la barra (bandeja del notch) y avisos al copiar
        DragAcceptFiles(hwnd, true);
        // Arrastrar con OLE: además de soltar, avisa al entrar (la tarjeta se abre en la bandeja)
        dnd::register(hwnd, false);
        // Doble escritorio: cara guardada, atajo Win+Alt+W y doble clic en el escritorio
        faces::start(hwnd);
        atajos::registrar();
        // Alt+Tab propio: solo si está encendido (apagado de serie; apagado no hay gancho de teclado)
        dock::alttab::start();
        // Agitar el ratón mientras se arrastran archivos: aparece una cesta junto al cursor
        basket::start();
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);

        // Eventos del sistema (sin polling): ventana activa y cambios de título
        let _h1 = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _h2 = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _h3 = SetWinEventHook(EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        let (tx, rx) = channel();
        let _ = CMD_TX.set(tx);
        std::thread::spawn(move || media_thread(rx));
        std::thread::spawn(weather_thread);
        std::thread::spawn(usage_thread);
        // Qué asistentes de IA están abiertos (Claude, Codex, Gemini, OpenCode) y sus datos
        asistentes::empezar();
        // Iconos de bandeja reales, avisos de la isla y estado de la red
        trayhost::start();
        live::start();
        // Brillo automático según el sol (duerme si está apagado)
        brillo::start();
        // Radio y dispositivos Bluetooth (icono de la barra, su panel y avisos al conectar)
        bluetooth::start();
        // Paneles creados de antemano (ocultos): se abren sin esperar
        popup::prewarm();
        ccenter::prewarm();
        tray::prewarm();
        // Widgets del escritorio (si están activados)
        desk::start();
        // Dock (si está encendido; antes arregla la barra de Windows si un cierre anterior la dejó oculta)
        dock::start();
        // Una barra en cada pantalla (como macOS)
        otras_barras();
        if std::env::var("MACBAR_PANTALLA_PRUEBA").is_ok_and(|v| v == "secuencia") {
            // Alterna la barra activa: la de prueba a los 4 s, la principal a los 8 s, la de prueba a los 12 s
            std::thread::spawn(|| for (ms, w) in [(4000u64, 30usize), (4000, 31), (4000, 30), (3000, 32), (4000, 33)] { std::thread::sleep(Duration::from_millis(ms)); unsafe { let _ = PostMessageW(Some(barra_principal()), WM_FACETEST, WPARAM(w), LPARAM(0)); } });
        }
        bar_ink_thread();
        hang_watch();
        search_extra::clip_start();
        esquinas::arrancar();
        altarrastre::arrancar();
        disenos::vigilar();
        fragmentos::arrancar();
        if std::env::var_os("MACBAR_DLTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(16000)); live::show(live::Hud::Power(80, true), 3000); });
        }
        if std::env::var_os("MACBAR_SETTINGSTEST").is_some() {
            // Prueba visual de la configuración: se abre a los 2 s
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(2000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(7), LPARAM(0)); } });
        }
        if std::env::var_os("MACBAR_FACETEST").is_some() {
            // Prueba visual del doble escritorio: a iconos a los 4 s y de vuelta a los 9 s
            std::thread::spawn(|| {
                for (ms, w) in [(4000u64, 1usize), (5000, 0)] { std::thread::sleep(Duration::from_millis(ms)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(w), LPARAM(0)); } }
            });
        }
        // Prueba visual del Bluetooth sin ratón: MACBAR_BTTEST=panel abre su panel; aviso_on / aviso_off enseñan
        // el aviso de la isla con los AirPods del modo demostración; wifi abre el del Wi-Fi (para compararlos)
        if let Ok(v) = std::env::var("MACBAR_BTTEST") {
            let w = match v.as_str() { "aviso_on" => 21usize, "aviso_off" => 22, "wifi" => 23, _ => 20 };
            std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(3000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(w), LPARAM(0)); } });
        }
        // Prueba visual del centro de control sin ratón (MACBAR_CCTEST=1): se abre a los 3 s
        if std::env::var_os("MACBAR_CCTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(3000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(24), LPARAM(0)); } });
        }
        if std::env::var_os("MACBAR_BASKETTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(2500)); basket::test_show(1100, 500); });
        }
        // Prueba visual de la tarjeta: MACBAR_CARDTEST=1 la abre a los 3 s y la cierra a los 7 s
        if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "6") {
            // Variante de la llamada y de la salida de audio
            std::thread::spawn(|| {
                let post = |w: usize, l: isize| unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(w), LPARAM(l)); };
                *live::CALL.lock().unwrap() = Some(("Microsoft Teams".into(), "ms-teams.exe".into(), Instant::now() - Duration::from_secs(754)));
                std::thread::sleep(Duration::from_millis(2500));
                post(9, 0);
                std::thread::sleep(Duration::from_millis(2500));
                post(10, 0);
                std::thread::sleep(Duration::from_millis(2500));
                post(0, 0);
                std::thread::sleep(Duration::from_millis(1500));
                *live::CALL.lock().unwrap() = None;
            });
        } else         if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "5") {
            // Variante para medir el consumo: abierta y quieta 20 s
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(3000));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(1), LPARAM(0)); }
                std::thread::sleep(Duration::from_millis(20000));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(0), LPARAM(0)); }
            });
        } else         if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "4") {
            // Variante del Vistazo y de un aviso dentro de la tarjeta
            std::thread::spawn(|| {
                let post = |w: usize, l: isize| unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(w), LPARAM(l)); };
                std::thread::sleep(Duration::from_millis(3000));
                post(8, 0);
                std::thread::sleep(Duration::from_millis(2000));
                live::show(live::Hud::Volume(0.55, false), 2200);
                std::thread::sleep(Duration::from_millis(1000));
                live::show(live::Hud::Volume(0.7, false), 1500);
                std::thread::sleep(Duration::from_millis(3000));
                post(1, 0);
                std::thread::sleep(Duration::from_millis(100));
                post(1, 0);
                std::thread::sleep(Duration::from_millis(1500));
                live::show(live::Hud::Copied, 2000);
                std::thread::sleep(Duration::from_millis(3000));
                post(0, 0);
            });
        } else         if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "3") {
            // Variante de la bandeja: 6 archivos, su pestaña, archivos arrastrados encima y 2 más
            std::thread::spawn(|| {
                let post = |w: usize, l: isize| unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(w), LPARAM(l)); };
                unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
                let dir = std::env::current_exe().ok().and_then(|p| p.parent()?.parent()?.parent().map(|d| d.to_path_buf())).unwrap_or_default();
                let f = |n: &str| dir.join(n).to_string_lossy().to_string();
                std::thread::sleep(Duration::from_millis(1500));
                live::shelf_add(vec![f("Cargo.toml"), f("README.md"), f("PLAN_TARJETA_ISLA.md"), f("docs\\glassbar-search.png"), f("tarjeta_abierta.png"), f("src")]);
                std::thread::sleep(Duration::from_millis(2500));
                post(6, 0);
                std::thread::sleep(Duration::from_millis(1500));
                post(7, 1);
                std::thread::sleep(Duration::from_millis(1500));
                post(7, 0);
                live::shelf_add(vec![f("Cargo.lock"), f("tarjeta_fase2.png")]);
                std::thread::sleep(Duration::from_millis(2500));
                post(0, 0);
            });
        } else         if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "2") {
            // Variante del temporizador: uno de 13 s, su pestaña, cambio de pestañas y fin
            std::thread::spawn(|| {
                let post = |w: usize, l: isize| unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(w), LPARAM(l)); };
                std::thread::sleep(Duration::from_millis(1500));
                live::timer_start(13);
                std::thread::sleep(Duration::from_millis(1500));
                post(3, 0);
                std::thread::sleep(Duration::from_millis(1500));
                post(2, 20);
                std::thread::sleep(Duration::from_millis(1000));
                post(4, 0);
                std::thread::sleep(Duration::from_millis(1000));
                post(5, 0);
                std::thread::sleep(Duration::from_millis(9000));
                post(0, 0);
            });
        } else if let Some(n) = std::env::var("MACBAR_CARDTEST").ok().and_then(|v| v.strip_prefix("tab").and_then(|n| n.parse::<usize>().ok())) {
            // «tab8»: abre la tarjeta con ese mensaje de prueba (8 = De un vistazo, 9 = llamada…) y la deja abierta
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(n), LPARAM(0)); }
            });
        } else if std::env::var_os("MACBAR_CARDTEST").is_some() {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(3));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(1), LPARAM(0)); }
                std::thread::sleep(Duration::from_millis(1500));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(2), LPARAM(5)); }
                std::thread::sleep(Duration::from_millis(1000));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(2), LPARAM(7)); }
                std::thread::sleep(Duration::from_millis(1500));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(0), LPARAM(0)); }
            });
        }
        // Prueba visual de los avisos de la isla: MACBAR_HUDTEST=1 los enseña uno tras otro (3 s cada uno)
        if std::env::var_os("MACBAR_HUDTEST").is_some() {
            std::thread::spawn(|| {
                *live::PHONE_NOTE.lock().unwrap() = ("WhatsApp".into(), "Mamá: ¿vienes a cenar?".into());
                *live::WIFI_NAME.lock().unwrap() = "MiCasa_5G".into();
                *live::CLIP.lock().unwrap() = "Hola mundo".into();
                for h in [live::Hud::Copied, live::Hud::Color(0x4F8CFF), live::Hud::Pomo(true, 25), live::Hud::Pomo(false, 5), live::Hud::LowBat(9), live::Hud::Volume(0.4, false)] {
                    std::thread::sleep(Duration::from_secs(4));
                    live::show(h, 3000);
                }
                std::thread::sleep(Duration::from_secs(4));
                live::caffeine_set(true, None);
                std::thread::sleep(Duration::from_secs(4));
                live::pomodoro_start();
                std::thread::sleep(Duration::from_secs(6));
                live::timer_start(14);
                std::thread::sleep(Duration::from_secs(8));
                live::timer_stop();
                live::caffeine_set(false, None);
            });
        }
        // Reloj, batería e idioma: un timer lento
        { let t = GetLocalTime(); SetTimer(Some(hwnd), TIMER_TICK, next_tick_ms(t.wSecond, t.wMilliseconds), None); }
        SetTimer(Some(hwnd), TIMER_GUARD, 2_000, None);
        ocultar::arrancar(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reloj_en_24_y_12_horas_y_sin_fecha() {
        use baritems::{Fecha, Hora};
        assert_eq!(clock_fmt(3, 18, 11, 14, 5, Hora::H24, Fecha::Nada, false), "14:05");
        assert_eq!(clock_fmt(3, 18, 11, 14, 5, Hora::H12, Fecha::Nada, false), "2:05 p. m.");
        assert_eq!(clock_fmt(3, 18, 11, 0, 7, Hora::H12, Fecha::Nada, true), "12:07 AM");
        assert_eq!(clock_fmt(3, 18, 11, 12, 0, Hora::H12, Fecha::Nada, true), "12:00 PM");
        assert!(clock_fmt(3, 18, 11, 14, 5, Hora::H24, Fecha::Dia, false).ends_with("  14:05"));
        assert!(clock_fmt(3, 18, 11, 14, 5, Hora::H24, Fecha::Completa, false).contains("18"));
    }

    #[test]
    fn tick_al_cambio_de_minuto() {
        // A mitad de minuto, el tope de 10 s
        assert_eq!(next_tick_ms(20, 0), 10_000);
        // A 3,5 s del cambio: justo después del cambio, no 10 s más tarde
        assert_eq!(next_tick_ms(56, 500), 3_540);
        // En el último instante del minuto, casi al momento
        assert_eq!(next_tick_ms(59, 999), 41);
        // Segundo intercalar (60) o valores raros: nunca se pasa del tope
        assert!(next_tick_ms(60, 0) <= 10_000);
    }

    #[test]
    fn sitio_de_la_isla() {
        // Sin nada a los lados: todo el ancho
        assert_eq!(island_room(1000.0, &[], 12.0), 1000.0);
        // Nombre de la app hasta 300 e iconos desde 640: manda el lado más cercano al centro (640 - 500 - 12)
        assert_eq!(island_room(1000.0, &[(14.0, 40.0), (37.0, 300.0), (640.0, 980.0)], 12.0), 256.0);
        // Pantalla muy estrecha: nunca menos de 170
        assert_eq!(island_room(600.0, &[(10.0, 290.0), (310.0, 590.0)], 12.0), 170.0);
    }

    #[test]
    fn reparto_titulo_artista() {
        // Caben los dos: sin recortar
        assert_eq!(text_budget(400.0, 200.0, 100.0), (200.0, 100.0));
        // Sin artista: el título hasta donde quepa
        assert_eq!(text_budget(150.0, 200.0, 0.0), (150.0, 0.0));
        // Los dos largos: el artista se queda con el 40 % y el título con el resto
        let (t, a) = text_budget(300.0, 400.0, 300.0);
        assert_eq!(a, 120.0);
        assert_eq!(t, 300.0 - 8.0 - 120.0);
        // Título corto: el artista aprovecha lo que sobra
        assert_eq!(text_budget(300.0, 80.0, 400.0), (80.0, 212.0));
        // Sitio mínimo: el artista se quita antes que dejarlo en un «…» suelto
        assert_eq!(text_budget(90.0, 200.0, 100.0), (90.0, 0.0));
        // Nunca anchos negativos
        assert_eq!(text_budget(-20.0, 50.0, 30.0), (0.0, 0.0));
    }
}

/// Pinta las piezas de un logotipo de asistente (con la transformación ya puesta).
fn draw_logo(rt: &ID2D1RenderTarget, piezas: &[asistentes::Pieza], b: &ID2D1Brush) {
    for pz in piezas {
        if pz.alfa < 1.0 { popup::push_alpha(rt, pz.alfa); }
        unsafe {
            match pz.trazo {
                Some(w) => rt.DrawGeometry(&pz.geo, b, w, None),
                None => rt.FillGeometry(&pz.geo, b, None),
            }
        }
        if pz.alfa < 1.0 { unsafe { rt.PopLayer(); } }
    }
}

/// Crea una ventana de barra (transparente, siempre encima y sin activarse). La coloca `position_appbar`.
unsafe fn crear_ventana_barra(hinst: HINSTANCE, class: PCWSTR, r: RECT) -> HWND {
    unsafe {
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class, w!("Glassbar"), WS_POPUP,
            r.left, r.top, r.right - r.left, BAR_H as i32,
            None, None, Some(hinst), None,
        ).unwrap_or_default();
        // Ventana totalmente transparente: solo se ven las píldoras que dibujamos
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 1; // sin esquinas redondeadas
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        hwnd
    }
}

/// Estado gráfico de una barra: fábricas, fuentes y todo lo que recuerda entre fotogramas.
unsafe fn nuevo_gfx() -> Gfx {
    unsafe {
        let factory: ID2D1Factory = popup::factory().unwrap();
        let round_cap = factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let f = Fonts {
            // Tamaños medidos en la referencia (1 px = 1 DIP)
            app: make_format(&dwrite, FONT, 13.5, DWRITE_FONT_WEIGHT_BOLD),      // nombre de la app (como en macOS)
            small: make_format(&dwrite, FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL),  // artista
            mid: make_format(&dwrite, FONT, 12.5, DWRITE_FONT_WEIGHT_MEDIUM),     // usuario
            bold: make_format(&dwrite, FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), // app, fecha, idioma, temperatura
            title: make_format(&dwrite, FONT, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),// título de la canción
            icon: make_format(&dwrite, ICONS, 14.5, DWRITE_FONT_WEIGHT_NORMAL),
            icon_s: make_format(&dwrite, ICONS, 12.5, DWRITE_FONT_WEIGHT_NORMAL),
        };
        let user = if sys::demo() { "alex".into() } else { std::env::var("USERNAME").unwrap_or_default().to_lowercase() };
        // Foto de la cuenta de Windows (a 2x para que se vea nítida en pantallas con escala)
        let avatar_path = sys::account_picture(64);
        let avatar_px = avatar_path.as_deref().and_then(load_file_square);
        let fg = GetForegroundWindow();
        Gfx {
            factory, dwrite, target: None, f,
            app_name: app_name_of(fg).unwrap_or_else(|| i18n::t("Escritorio").into()),
            user, hits: Vec::new(), hover: None,
            open: None, avatar_px, avatar_path, usage: current_usage(), claude_geo: None, logos: HashMap::new(), isl_w: 0.0, isl_target: 0.0, isl_hover: false, isl_rect: D2D_RECT_F::default(), expand_until: None, track_key: String::new(), avatar: None, art: None, meter: None,
            eq: [0.0; 5], eq_rect: None, wcache: RefCell::new(Default::default()), t0: Instant::now(),
            last_frame: Instant::now(), hl: HashMap::new(), pressed: None, born: HashMap::new(),
            app_prev: String::new(), app_at: Instant::now() - Duration::from_secs(5),
            isl_mode: Mode::Idle, isl_prev: None, isl_mode_at: Instant::now() - Duration::from_secs(5),
            last_hud: None, hud_val: 0.0, count_on: false, eq_visible: false, last_ac: battery().map(|b| b.1), isl_v: 0.0, tray_rot: 0.0, shelf_bmps: (u64::MAX, Vec::new()), hud_bmp: None, usage_disp: 0.0, low_warned: 100, full_warned: true, saver: None, disk_warned: false,
            art_tint: [1.0; 3], tint_now: [1.0; 3], art_at: Instant::now() - Duration::from_secs(5), desk_x: -1.0, glide: (D2D_RECT_F::default(), 0.0), clock_roll: Roll::default(), solid_k: 0.0, swipe: (0, Instant::now(), Instant::now() - Duration::from_secs(5)), nudge: (0.0, Instant::now() - Duration::from_secs(5)), timer_roll: Default::default(), temp_roll: Roll::default(), morph: HashMap::new(), play_state: (false, Instant::now() - Duration::from_secs(5)),
            round_cap, dim_k: 1.0,
        }
    }
}

// ---------------------------------------------------------------- una barra en cada pantalla
// (como macOS: cada pantalla con su barra; la ACTIVA es la de la pantalla donde se trabaja —la de la
// ventana con el foco, o la última en la que se hizo clic— y las demás se ven atenuadas)
//
// Todas comparten el mismo pintado y la misma lógica: cada una guarda su estado gráfico (`Gfx`) y, al
// atender un mensaje de una barra, su estado se pone en `GFX` y luego vuelve a su sitio (`con_gfx`). En
// reposo, `GFX` tiene el de la barra activa (`bar_hwnd()`), que es la que reciben los avisos.
//
// Una barra que se repinta por un cambio de datos avisa a las demás (`eco`), como mucho cada 60 ms; las
// animaciones propias (fundidos, el ratón encima) no se propagan: cada barra anima lo suyo.

const TIMER_ECO: usize = 15;
/// La barra principal (la de su pantalla elegida; la que recibe los avisos de Windows).
static BAR_MAIN: AtomicIsize = AtomicIsize::new(0);
fn barra_principal() -> HWND { HWND(BAR_MAIN.load(Ordering::Relaxed) as *mut _) }
fn es_otra_barra(h: HWND) -> bool { pantallas::otras().iter().any(|o| o.0 == h.0 as isize) }
fn todas_las_barras() -> Vec<HWND> {
    std::iter::once(barra_principal()).chain(pantallas::otras().into_iter().map(|o| HWND(o.0 as *mut _))).filter(|h| !h.0.is_null()).collect()
}

thread_local! {
    /// Estado gráfico de las barras que no están en `GFX`
    static GFX_GUARDADOS: RefCell<HashMap<isize, Gfx>> = RefCell::new(HashMap::new());
    /// Barra cuyo estado está ahora en `GFX`
    static EN_GFX: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// Barras cuyo próximo pintado no se propaga (lo pidió un eco o una animación propia)
    static SIN_ECO: RefCell<std::collections::HashSet<isize>> = RefCell::new(std::collections::HashSet::new());
    static ULTIMO_ECO: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    /// Cuántos con_gfx hay abiertos (uno dentro de otro, p. ej. con un menú abierto)
    static PROF: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Pone el estado de `entra` en `GFX` y guarda el que había (de `sale`). Los datos que llegan por
/// avisos (app activa, uso, ecualizador) pasan del uno al otro: así todas las barras los tienen.
fn cambiar_gfx(entra: isize, sale: isize) -> bool {
    GFX.with(|g| GFX_GUARDADOS.with(|o| {
        let (Ok(mut g), Ok(mut o)) = (g.try_borrow_mut(), o.try_borrow_mut()) else { return false };
        let Some(mut nuevo) = o.remove(&entra) else { return false };
        if let Some(viejo) = g.take() {
            nuevo.app_name = viejo.app_name.clone();
            nuevo.usage = viejo.usage;
            nuevo.eq = viejo.eq;
            o.insert(sale, viejo);
        }
        *g = Some(nuevo);
        EN_GFX.set(entra);
        true
    }))
}

/// Ejecuta `f` con el estado gráfico de la barra `hwnd` en `GFX`.
/// Al terminar, vuelve el que había; o, si era el último, el de la barra activa (pudo cambiar mientras).
fn con_gfx<R>(hwnd: HWND, f: impl FnOnce() -> R) -> R {
    let (h, cur) = (hwnd.0 as isize, EN_GFX.get());
    if h != cur && cur != 0 { cambiar_gfx(h, cur); }
    PROF.set(PROF.get() + 1);
    let r = f();
    PROF.set(PROF.get() - 1);
    let back = if PROF.get() == 0 { bar_hwnd().0 as isize } else { cur };
    let now = EN_GFX.get();
    if back != now && back != 0 && now != 0 { cambiar_gfx(back, now); }
    r
}

/// Hace activa la barra `hwnd`. `clic`: el usuario la tocó (lo abierto en la otra pantalla se cierra).
fn activar(hwnd: HWND, clic: bool) {
    let (h, act) = (hwnd.0 as isize, bar_hwnd().0 as isize);
    if h == act || h == 0 { return; }
    // En reposo, su estado pasa ya a GFX; dentro de un con_gfx, lo hace él al terminar
    if PROF.get() == 0 && (EN_GFX.get() != act || !cambiar_gfx(h, act)) { return; }
    BAR_HWND.store(h, Ordering::Relaxed);
    if clic {
        card::close(card::Why::BarMoved);
        popup::hide_all();
        ccenter::close();
        tray::close();
    }
    for b in todas_las_barras() { unsafe { let _ = InvalidateRect(Some(b), None, false); } }
}

/// Cambió la ventana activa: la barra activa pasa a la de su pantalla.
fn seguir_foco(fg: HWND) {
    if pantallas::otras().is_empty() || fg.0.is_null() || sys::window_pid(fg) == std::process::id() { return; }
    unsafe {
        // El escritorio ocupa todas: cuenta la pantalla del ratón
        let hm = if sys::is_shell_window(fg) {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        } else { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
        if let Some(b) = todas_las_barras().into_iter().find(|b| pantallas::de_ventana(*b).hm == hm.0 as isize) { activar(b, false); }
    }
}

/// Tras pintar una barra por un cambio de datos, las demás se repintan (como mucho cada 60 ms).
fn eco(hwnd: HWND) {
    let h = hwnd.0 as isize;
    if SIN_ECO.with(|s| s.borrow_mut().remove(&h)) { return; }
    if pantallas::otras().is_empty() { return; }
    let now = Instant::now();
    if ULTIMO_ECO.get().is_some_and(|t| now - t < Duration::from_millis(60)) {
        unsafe { SetTimer(Some(barra_principal()), TIMER_ECO, 60, None); }
        return;
    }
    ULTIMO_ECO.set(Some(now));
    for b in todas_las_barras() {
        if b == hwnd { continue; }
        SIN_ECO.with(|s| s.borrow_mut().insert(b.0 as isize));
        unsafe { let _ = InvalidateRect(Some(b), None, false); }
    }
}

/// Repinta todas sin que se propague (el eco atrasado).
fn eco_atrasado() {
    ULTIMO_ECO.set(Some(Instant::now()));
    for b in todas_las_barras() {
        SIN_ECO.with(|s| s.borrow_mut().insert(b.0 as isize));
        unsafe { let _ = InvalidateRect(Some(b), None, false); }
    }
}

fn sin_eco(hwnd: HWND) {
    if !pantallas::otras().is_empty() { SIN_ECO.with(|s| s.borrow_mut().insert(hwnd.0 as isize)); }
}

/// Crea o quita barras para que haya una en cada pantalla (o solo la principal, si así se eligió).
pub fn otras_barras() {
    let principal = pantallas::principal();
    let quiero: Vec<pantallas::Pantalla> = if pantallas::en_todas() {
        pantallas::todas().into_iter().filter(|p| p.nombre != principal.nombre).collect()
    } else { Vec::new() };
    for (h, n) in pantallas::otras() {
        if !quiero.iter().any(|p| p.nombre == n) { destruir_otra(HWND(h as *mut _)); }
    }
    for p in quiero {
        if !pantallas::otras().iter().any(|o| o.1 == p.nombre) { crear_otra(&p); }
    }
}

fn crear_otra(p: &pantallas::Pantalla) {
    use std::sync::Once;
    static CLASE: Once = Once::new();
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class = w!("GlassbarOtra");
        CLASE.call_once(|| {
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc_otra), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc);
        });
        let hwnd = crear_ventana_barra(hinst.into(), class, p.rc);
        if hwnd.0.is_null() { return; }
        pantallas::registrar(hwnd.0 as isize, &p.nombre);
        GFX_GUARDADOS.with(|o| o.borrow_mut().insert(hwnd.0 as isize, nuevo_gfx()));
        if !p.es_prueba() {
            let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
            appbar(ABM_NEW, &mut abd);
        }
        con_gfx(hwnd, || position_appbar(hwnd));
        SetTimer(Some(hwnd), TIMER_GUARD, 2_000, None);
        ocultar::arrancar(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

fn destruir_otra(h: HWND) {
    // Si era la activa, la principal vuelve a serlo (su estado, a GFX)
    if bar_hwnd() == h { BAR_HWND.store(barra_principal().0 as isize, Ordering::Relaxed); }
    if EN_GFX.get() == h.0 as isize { cambiar_gfx(barra_principal().0 as isize, h.0 as isize); }
    pantallas::olvidar(h.0 as isize);
    ocultar::olvidar(h);
    GFX_GUARDADOS.with(|o| o.borrow_mut().remove(&(h.0 as isize)));
    unsafe { let _ = DestroyWindow(h); }
    // La que queda deja de estar atenuada
    for b in todas_las_barras() { unsafe { let _ = InvalidateRect(Some(b), None, false); } }
}

/// Las barras de las demás pantallas: se esconden con una app a pantalla completa en SU pantalla y
/// recuperan su hueco si Windows lo olvida.
fn guardia_otra(hwnd: HWND) {
    let full = pantalla_completa_en(hwnd);
    unsafe {
        let vis = IsWindowVisible(hwnd).as_bool();
        if full && vis {
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = ShowWindow(hwnd, SW_HIDE);
        } else if !full && !vis {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
    if !full && !FULLSCREEN.load(Ordering::Relaxed) && !pantallas::de_ventana(hwnd).es_prueba() && !reserved_ok(hwnd) { con_gfx(hwnd, || reserve(hwnd)); }
}

fn guardia_otras() {
    for (h, _) in pantallas::otras() { guardia_otra(HWND(h as *mut _)); }
}

/// Las demás barras, también siempre encima (tras «Mostrar escritorio»).
fn mantener_otras() {
    for (h, _) in pantallas::otras() {
        let h = HWND(h as *mut _);
        unsafe { if IsWindowVisible(h).as_bool() { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
    }
}

/// Mensajes de cualquier barra: con su estado gráfico, y un clic la hace activa.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONUP) { activar(hwnd, true); }
    let r = con_gfx(hwnd, || unsafe { wndproc_barra(hwnd, msg, wp, lp) });
    if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) { sin_eco(hwnd); }
    r
}

/// Las barras de las demás pantallas: lo suyo (hueco, pantalla completa) aquí; el pintado, el ratón y los
/// avisos, como la principal.
unsafe extern "system" fn wndproc_otra(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp.0 == TIMER_GUARD => { guardia_otra(hwnd); LRESULT(0) }
            WM_TIMER if wp.0 == ocultar::TIMER => { ocultar::tic(hwnd, (BAR_H * scale_of(hwnd)).round() as i32); LRESULT(0) }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                con_gfx(hwnd, || position_appbar(hwnd));
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_WINDOWPOSCHANGED => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_WINDOWPOSCHANGED, &mut abd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_APPBAR => { if wp.0 as u32 == ABN_FULLSCREENAPP { guardia_otra(hwnd); } LRESULT(0) }
            WM_DESTROY => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_REMOVE, &mut abd);
                LRESULT(0)
            }
            WM_PAINT | WM_ERASEBKGND | WM_TIMER | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
            | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL => wndproc(hwnd, msg, wp, lp),
            // Avisos para la barra activa (cuando lo es esta)
            m if m >= WM_USER => wndproc(hwnd, msg, wp, lp),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
