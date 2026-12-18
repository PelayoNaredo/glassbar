#![windows_subsystem = "windows"]
//! Glassbar: macOS-style top bar for Windows 11. Win32 + Direct2D, no webview.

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
mod canvas;
mod welcome;
mod activity;
mod updater;
mod events;
mod win_notifications;
mod scripts;
mod search_ext;
mod custom_widgets;
mod shortcuts;
mod autohide;
mod diagnostics;
mod assistants;
mod displays;
mod baritems;
mod bluetooth;
mod brightness;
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
mod wallpaper;
mod i18n;
mod i18n_table;
mod install;
mod live;
mod menus;
mod mission;
mod launchpad;
mod vsync;
mod gallery;
mod automations;
mod timers;
mod processes;
mod procs;
mod keyhook;
mod time_zones;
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
mod start;
mod settings;
mod share;
mod profiles;
mod stocks;
mod sys;
mod quick_toggles;
mod ci;
mod hot_corners;
mod alt_drag;
mod layouts;
mod everything;
mod ask_ai;
mod bookmarks;
mod tabs;
mod snippets;
mod scheduler;
mod quick_look;
mod battery;
mod ddc;
mod cleanup;
mod share_shot;
mod annotate;
mod ports;
mod containers;
mod glass_theme;
mod tokens;
mod translate;
mod lyrics;
mod textfield;
mod tray;
mod trayhost;
mod weather;
mod wifi;

use popup::ease_out;
use std::collections::HashMap;

/// Contents of the central island. Each mode fades in and the island resizes on a spring.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode { Idle, Media, Timer, Shelf, Call, Dl, Act, Hud(live::Hud) }

impl Mode {
    fn key(&self) -> u8 {
        match self {
            Mode::Idle => 0, Mode::Media => 1, Mode::Timer => 2, Mode::Shelf => 15, Mode::Call => 38, Mode::Dl => 40, Mode::Act => 48, Mode::Hud(live::Hud::ActDone(_)) => 47, Mode::Hud(live::Hud::Agent(..)) => 49, Mode::Hud(live::Hud::Event(..)) => 50, Mode::Hud(live::Hud::WinNotice) => 51,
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
            Mode::Hud(live::Hud::Bt(..)) => 41, Mode::Hud(live::Hud::Arrange(_)) => 42, Mode::Hud(live::Hud::Stock(_)) => 43, Mode::Hud(live::Hud::Codex(_)) => 45, Mode::Hud(live::Hud::Update) => 44, Mode::Hud(live::Hud::WhatsNew) => 46, Mode::Hud(live::Hud::Auto) => 52, Mode::Hud(live::Hud::Clock(_)) => 53, Mode::Hud(live::Hud::Recording) => 54, Mode::Hud(live::Hud::Print(_)) => 55, Mode::Hud(live::Hud::Ci(_)) => 56, Mode::Hud(live::Hud::Translate(_)) => 57, Mode::Hud(live::Hud::Note(_)) => 58,
        }
    }
}

/// Curve with a small overshoot at the end (for "pops").
fn ease_back(t: f32) -> f32 { let t = t.clamp(0.0, 1.0) - 1.0; 1.0 + 2.70158 * t * t * t + 1.70158 * t * t }

/// Icon, text and whether each island notice has a bar.
fn hud_parts(h: live::Hud) -> (&'static str, String, bool) {
    use live::Hud::*;
    match h {
        Volume(v, m) => (if m || v <= 0.001 { "\u{E74F}" } else if v < 0.34 { "\u{E993}" } else if v < 0.67 { "\u{E994}" } else { "\u{E995}" }, if m { i18n::t("Silencio").into() } else { i18n::t("Volumen").into() }, true),
        Bright(_) => ("\u{E706}", i18n::t("Brillo").into(), true),
        // Charging: time to full, if Windows knows it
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
        // No linear bar: a small radial ring on the right instead (see Mode::Hud)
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
        Recording => ("\u{E7C8}", i18n::t("Se está grabando la pantalla").into(), false),
        Print(true) => ("\u{E749}", trunc(&i18n::tf("Imprimiendo {}", &[&*live::PRINT_DOC.lock().unwrap()]), 40), false),
        Print(false) => ("\u{E749}", i18n::t("Impresión terminada").into(), false),
        Note(g) => (g, trunc(&live::NOTE.lock().unwrap(), 44), false),
        Translate(ok) => ("\u{E8C1}", if ok { trunc(&translate::NOTE.lock().unwrap(), 44) } else { i18n::t("No se pudo traducir").into() }, false),
        Ci(succeeded) => (if succeeded { "\u{E73E}" } else { "\u{E783}" }, trunc(&i18n::tf(if succeeded { "{}: correcto" } else { "{}: ha fallado" }, &[&*ci::NOTE.lock().unwrap()]), 40), false),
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
        // Price alert: «SAN.MC sube de 7,20 € · 7,23 €» (▲▼ as in the widget, no color)
        ActDone(ok) => (if ok { "\u{E73E}" } else { "\u{E783}" }, trunc(&i18n::tf(if ok { "{} terminado" } else { "{} falló" }, &[&activity::FINISHED.lock().unwrap().0]), 44), false),
        Agent(ia, permit) => {
            let n = ["Claude", "Codex", "Gemini", "OpenCode"][(ia as usize).min(3)];
            (if permit { "\u{E72E}" } else { "\u{E73E}" }, trunc(&i18n::tf(if permit { "{} necesita tu permiso" } else { "{} ha terminado" }, &[&n]), 44), false)
        }
        WinNotice => { let (app, t) = win_notifications::NOTICE.lock().unwrap().clone(); ("\u{EA8F}", trunc(&if app.is_empty() { t } else { format!("{app} · {t}") }, 46), false) }
        Event(starting, join) => {
            let t = events::NOTICE.lock().unwrap().as_ref().map(|e| e.title.clone()).unwrap_or_default();
            let base = if starting { i18n::tf("{} empieza ahora", &[&trunc(&t, 26)]) } else { i18n::tf("{} en 5 min", &[&trunc(&t, 28)]) };
            ("\u{E787}", trunc(&if join { format!("{base} · {}", i18n::t("Unirse")) } else { base }, 46), false)
        }
        WhatsNew => ("\u{E789}", trunc(&i18n::tf("Glassbar {} · clic para ver las novedades", &[&env!("CARGO_PKG_VERSION")]), 44), false),
        Update => ("\u{E896}", trunc(&i18n::tf("Glassbar {} disponible · clic para ver", &[&updater::newest().unwrap_or_default()]), 44), false),
        Auto => ("\u{E945}", trunc(&automations::NOTICE.lock().unwrap(), 46), false),
        Clock(c) => (if c == 1 { "\u{E916}" } else { "\u{EA8F}" }, trunc(&timers::NOTICE.lock().unwrap(), 46), false),
        Stock(up) => (if up { "\u{E70E}" } else { "\u{E70D}" }, trunc(&stocks::ALERT_NOTE.lock().unwrap(), 44), false),
    }
}

/// Is the Claude desktop app open? (checked by the usage thread)
static CLAUDE_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Menu actions handled by the bar itself.
pub const BAR_DESKTOP: u32 = 1;
pub const BAR_WEATHER_NOW: u32 = 2;
pub const BAR_QUIT: u32 = 3;
pub const BAR_PREV: u32 = 4;
pub const BAR_TOGGLE: u32 = 5;
pub const BAR_NEXT: u32 = 6;
pub const BAR_PLAYER: u32 = 7;
pub const BAR_WIDGETS: u32 = 8;
/// 400 and up (one per widget): add or remove each desktop widget.
pub const BAR_WIDGET0: u32 = 400;
/// Widget text mode (auto, dark, light): 40..42
pub const BAR_INK0: u32 = 40;
/// Language (auto, Spanish, English and file-based ones, see i18n::OTHERS): 50..57
pub const BAR_LANG0: u32 = 50;
/// Accent color: 60..67; theme: export 70, import 71; profiles 80..82, their folder 84; presenting 85
pub const BAR_ACCENT0: u32 = 60;
pub const BAR_THEME_EXPORT: u32 = 70;
pub const BAR_THEME_IMPORT: u32 = 71;
pub const BAR_CONFIG_EXPORT: u32 = 72;
pub const BAR_CONFIG_IMPORT: u32 = 73;
pub const BAR_SIMPLE: u32 = 74;
pub const BAR_NO_ANIM: u32 = 75;

/// Simple mode: on while the previous state is stored (to restore it when turned off).
pub fn simple_mode() -> bool { sys::config_value("modo_simple").is_some() }

fn toggle_simple_mode() {
    if let Some(before) = sys::config_value("modo_simple") {
        sys::remove_config_value("modo_simple");
        let (w, d) = before.split_once(',').unwrap_or(("1", "1"));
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
/// Arrange widgets on the grid and undo the last arrangement
pub const BAR_ARRANGE: u32 = 98;
pub const BAR_ARRANGE_UNDO: u32 = 99;
/// Auto-hide the bar (yes/no)
pub const BAR_AUTOHIDE: u32 = 100;
/// Widget gallery
pub const BAR_GALLERY: u32 = 101;
/// Annotated capture (pick area, mark up, copy/save/pin)
pub const BAR_ANNOTATE: u32 = 102;
/// Widget profiles: preview of profile i (300 + i) and «Guardar disposición actual como perfil…»
pub const BAR_WPROFILE0: u32 = 300;
pub const BAR_POWER0: u32 = 420;
pub const BAR_FOCUS0: u32 = 450;
/// Focus profile: none and the three profiles (455..459).
pub const BAR_FOCUS_PROFILE0: u32 = 455;
pub const BAR_FONT0: u32 = 460;
pub const BAR_NIGHT_LIGHT: u32 = 425;
pub const BAR_ALERT80: u32 = 426;
pub const BAR_VPN0: u32 = 430;
pub const BAR_WPROFILE_SAVE: u32 = 299;
/// Position: top 86, bottom 87
pub const BAR_POS_TOP: u32 = 86;
pub const BAR_POS_BOTTOM: u32 = 87;
static WEATHER_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Last active window that isn't the bar: target for menus and shortcuts.
static LAST_FG: AtomicIsize = AtomicIsize::new(0);

// ---------------------------------------------------------------- constants
const BAR_H: f32 = 40.0; // height in DIP (measured on the 1920 px reference)
const PILL_H: f32 = 30.0;
const WM_APPBAR: u32 = WM_USER + 1;
const WM_MEDIA: u32 = WM_USER + 2;
const WM_WEATHER: u32 = WM_USER + 3;
const TIMER_TICK: usize = 1;
const TIMER_ANIM: usize = 2;
const TIMER_KEEP: usize = 3;
const TIMER_FOCUS: usize = 4;
const TIMER_COLLAPSE: usize = 6;
/// Animation frame (only while something moves)
const TIMER_FX: usize = 7;
/// Timer countdown
const TIMER_COUNT: usize = 8;
/// End of an island notice
const TIMER_HUD: usize = 9;
/// Mouse resting on the island: opens the card (if enabled).
const TIMER_CARD_HOVER: usize = 14;
const WM_CARDTEST: u32 = WM_USER + 97;
const WM_FACETEST: u32 = WM_USER + 98;
/// Song progress (expanded island)
const TIMER_PROG: usize = 10;
/// Re-request the reserved space after resuming from sleep
const TIMER_RESERVE: usize = 11;
/// Watches the bar's reserved space and maximized windows covering it.
const TIMER_GUARD: usize = 12;
static FOCUS_TARGET: AtomicIsize = AtomicIsize::new(0);
static KEEP_LEFT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static FULLSCREEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The active window is maximized on the bar's monitor.
static MAXED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Solid bar with maximized windows? (config «barra_solida», default yes)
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

/// Auto-hide: applies to every bar (with or without reserved space).
fn toggle_autohide() {
    autohide::set(!autohide::enabled());
    for h in all_bars() { autohide::start(h); with_gfx(h, || reserve(h)); }
}

/// Checks whether the active window is maximized on the bar's monitor; repaints on change.
fn check_maxed(bar: HWND) {
    let m = unsafe {
        let fg = GetForegroundWindow();
        !fg.0.is_null() && sys::window_pid(fg) != std::process::id() && IsZoomed(fg).as_bool() && !fullscreen()
            && MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST)
    };
    if MAXED.swap(m, Ordering::Relaxed) != m { unsafe { let _ = InvalidateRect(Some(bar), None, false); } }
}
/// Is a fullscreen app running? (game, video, F11). Then nothing is read from other apps or the screen.
pub fn fullscreen() -> bool { FULLSCREEN.load(Ordering::Relaxed) }
/// Light background behind the bar: dark text and icons (decided by `bar_ink_thread`).
static BAR_LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Identity of a canvas for caches tied to it. Holds a reference so the old canvas isn't freed and a new one
/// can't reuse its address (comparing addresses alone failed: stale brushes broke every frame).
#[derive(Default)]
pub struct RtKey(Option<windows::core::IUnknown>);
impl RtKey {
    /// Is this a different canvas from the last one seen? (and remembers it)
    pub fn fresh(&mut self, rt: &impl windows::core::Interface) -> bool {
        let u = rt.cast::<windows::core::IUnknown>().ok();
        if self.0 == u { return false; }
        self.0 = u;
        true
    }
}
/// Logs to graficos.log why a frame failed (at most one line per minute).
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

/// Watchdog: every 2 s checks that Glassbar's UI responds. If it takes over a second, logs to crash.log
/// how long it stalled (to tell whether a freeze was Glassbar's).
/// Past this, a hung UI is given up on: Windows' taskbar comes back and Glassbar restarts.
const HANG_LIMIT: Duration = Duration::from_secs(20);

/// One watchdog check → (time stuck so far, give up?). `gap`: since the previous check; a big one means the
/// PC slept or everything stalled, so it starts over. Never with a debugger (a breakpoint isn't a hang).
fn hang_step(stuck: Option<Duration>, ok: bool, gap: Duration, debugger: bool) -> (Option<Duration>, bool) {
    if ok || gap > Duration::from_secs(10) { return (None, false); }
    let s = stuck.map_or(Duration::ZERO, |s| s + gap);
    (Some(s), s >= HANG_LIMIT && !debugger)
}

/// The UI thread hasn't answered for `HANG_LIMIT`: same exit as the panic hook (taskbar back, logged,
/// relaunch unless restarting in a loop) and the process ends.
fn give_up_hung_ui(secs: f32) -> ! {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} interfaz colgada {:.1} s: se reinicia\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, secs);
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sys::config_dir() + "\\bloqueos.log") { let _ = f.write_all(line.as_bytes()); }
    if bar_bottom() { windows_taskbar(true); }
    dock::on_crash();
    if !restart_storm() {
        if let Ok(exe) = std::env::current_exe() {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new(exe).arg("--tras-fallo").creation_flags(0x0000_0008 /* DETACHED_PROCESS */).spawn();
        }
    }
    unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), 3); }
    std::process::exit(3);
}

fn hang_watch() {
    std::thread::spawn(|| {
        let mut stuck_since: Option<Instant> = None;
        let mut stuck: Option<Duration> = None;
        let mut last = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(2000));
            let bar = bar_hwnd();
            if bar.0.is_null() { last = Instant::now(); continue; }
            let t0 = Instant::now();
            let mut r = 0usize;
            let ok = unsafe { SendMessageTimeoutW(bar, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 1000, Some(&mut r)) }.0 != 0;
            let now = Instant::now();
            let debugger = unsafe { windows::Win32::System::Diagnostics::Debug::IsDebuggerPresent() }.as_bool();
            let (s, give_up) = hang_step(stuck, ok, now - last, debugger);
            (stuck, last) = (s, now);
            if give_up { give_up_hung_ui(stuck_since.map_or(0.0, |s| s.elapsed().as_secs_f32())); }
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

#[cfg(test)]
mod hang_tests {
    use super::*;
    #[test]
    fn gives_up_only_after_a_steady_hang() {
        let s3 = Duration::from_secs(3);
        let mut st = None;
        let mut fired = 0;
        for i in 0..10 { let (s, g) = hang_step(st, false, s3, false); st = s; if g { fired = i; break; } }
        assert_eq!(fired, 7, "0 s, 3, 6 … 21 s ≥ 20");
        // An answer in between starts over
        let (s, _) = hang_step(Some(Duration::from_secs(18)), true, s3, false);
        assert_eq!(s, None);
        // A big jump (the PC slept) isn't a hang
        assert_eq!(hang_step(Some(Duration::from_secs(18)), false, Duration::from_secs(600), false), (None, false));
        // With a debugger it keeps counting but never acts
        assert_eq!(hang_step(Some(Duration::from_secs(30)), false, s3, true), (Some(Duration::from_secs(33)), false));
    }
}

/// Every 3 s samples the background right under the bar (only where the desktop shows, not windows) and
/// picks the ink with hysteresis. With the menu's fixed mode, the ink is the chosen one.
fn bar_ink_thread() {
    std::thread::spawn(|| loop {
        // In fullscreen the bar isn't visible: don't capture the screen (it would hinder the game or video)
        if fullscreen() { std::thread::sleep(Duration::from_millis(1500)); continue; }
        let want = match desk::ink_mode() {
            1 => Some(true),
            2 => Some(false),
            _ => bar_backdrop_luma().map(|l| if BAR_LIGHT.load(Ordering::Relaxed) { l > 0.50 } else { l > 0.62 }),
        };
        if let Some(w) = want {
            if BAR_LIGHT.swap(w, Ordering::Relaxed) != w { unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }
        }
        let m = desk::ink_mode();
        if m == 0 { std::thread::sleep(Duration::from_millis(3000)); continue; }
        // Fixed ink: nothing to sample until the mode changes (`wake_bar_ink`)
        let mut g = INK_WAKE.0.lock().unwrap();
        while desk::ink_mode() == m { g = INK_WAKE.1.wait(g).unwrap(); }
    });
}

static INK_WAKE: (Mutex<()>, std::sync::Condvar) = (Mutex::new(()), std::sync::Condvar::new());

/// The ink mode changed: the bar ink thread re-evaluates.
pub fn wake_bar_ink() { let _g = INK_WAKE.0.lock().unwrap(); INK_WAKE.1.notify_all(); }

/// Average luminance of a strip under the bar, counting only points where the desktop shows.
fn bar_backdrop_luma() -> Option<f32> {
    unsafe {
        let bar = bar_hwnd();
        if bar.0.is_null() { return None; }
        let s = scale_of(bar);
        let pm = displays::bar_display();
        let (x0, sw) = (pm.rc.left, pm.width());
        let hh = (10.0 * s) as i32;
        // The background strip next to the bar: below if it's at the top, above if at the bottom
        let y = if bar_bottom() { pm.rc.bottom - ((BAR_H + 4.0) * s) as i32 - hh } else { pm.rc.top + ((BAR_H + 4.0) * s) as i32 };
        // After resume the screen may not have a size or scale yet: don't measure
        if sw < 96 || hh < 4 || s <= 0.0 { return None; }
        // Is it desktop (wallpaper or a widget) there, or a window? Checked before copying the screen, which
        // is the expensive part: with less than a third of it visible nothing changes
        let points: Vec<i32> = (0..48).map(|i| sw * (2 * i + 1) / 96).filter(|x| {
            let wnd = WindowFromPoint(POINT { x: x0 + x, y: y + hh / 2 });
            let mut cls = [0u16; 32];
            let n = GetClassNameW(wnd, &mut cls) as usize;
            ["Progman", "WorkerW", "SHELLDLL_DefView", "SysListView32", "GlassbarDesk"].contains(&String::from_utf16_lossy(&cls[..n]).as_str())
        }).collect();
        if points.len() < 16 { return None; }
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
                for x in points {
                    for yy in [1, hh / 2, hh - 2] {
                        let k = ((yy * sw + x) * 4) as usize;
                        if k + 2 >= px.len() { continue; }
                        sum += (0.2126 * px[k + 2] as f32 + 0.7152 * px[k + 1] as f32 + 0.0722 * px[k] as f32) / 255.0;
                        n += 1;
                    }
                }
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
pub(crate) const ART_PX: u32 = 96;
const FONT: PCWSTR = w!("Segoe UI Variable Display");
const ICONS: PCWSTR = w!("Segoe Fluent Icons");

static BAR_HWND: AtomicIsize = AtomicIsize::new(0);
static MEDIA: Mutex<Option<MediaInfo>> = Mutex::new(None);
static ART: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);
static WEATHER: Mutex<Option<Weather>> = Mutex::new(None);
static CMD_TX: OnceLock<Sender<Cmd>> = OnceLock::new();
/// Song timeline: (position, duration, when measured), in 100 ns units.
static TIMELINE: Mutex<Option<(i64, i64, i64)>> = Mutex::new(None);
/// Does the player say it allows seeking within the song?
static CAN_SEEK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Song where a seek failed (no more seeking offered there).
static SEEK_BAD_FOR: Mutex<String> = Mutex::new(String::new());

/// System time in 100 ns units (same scale as the timeline).
fn filetime_now() -> i64 { unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 } }

/// Seeks to `secs` and reflects it in the timeline at once (without waiting for the player).
fn seek_to(secs: f32) {
    let t = (secs.max(0.0) * 1e7) as i64;
    if let Some(tl) = TIMELINE.lock().unwrap().as_mut() { *tl = (t.min(tl.1), tl.1, filetime_now()); }
    media(Cmd::Seek(t));
}

/// Song progress 0..1, advancing only while playing.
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
// Refresh: a player event (sent by the media thread's own subscriptions), read the session again
enum Cmd { Toggle, Next, Prev, Seek(i64), Refresh }

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Act {
    // Open a native menu
    AppMenu, Battery, User,
    // Open an own panel
    Logo, Weather, Tray, Wifi, Bluetooth, Clock,
    // Direct action
    Desktop, OpenPlayer, OpenYtm, Prev, Toggle, Next, Island, Claude, Codex, Gemini, OpenCode, Search, TimerStop, HudDismiss, TimerOpen, ShelfOpen(u8), Script(u8), ShelfClear, ShelfShare, Caffeine, ShelfCard, Glance, CallMic, CallOpen, DlOpen, NetUse, SysUse, Keyboard, Desktops, PowerMode, NightLight, Vpn, NowPlaying, Ci,
}

impl Act {
    fn is_menu(self) -> bool { matches!(self, Act::AppMenu | Act::Battery | Act::User | Act::PowerMode | Act::NightLight | Act::Vpn) }
    fn is_panel(self) -> bool { matches!(self, Act::Logo | Act::Weather | Act::Tray | Act::Wifi | Act::Bluetooth | Act::Clock) }
    /// Menus and panels open on press (as in macOS); the rest on release.
    fn on_press(self) -> bool { self.is_menu() || self.is_panel() || matches!(self, Act::Script(_)) }
    /// Buttons inside the island: their highlight is a small circle, not a bar pill.
    fn in_island(self) -> bool { matches!(self, Act::Island | Act::OpenPlayer | Act::OpenYtm | Act::HudDismiss | Act::TimerOpen | Act::ShelfCard | Act::CallOpen | Act::CallMic) }
    /// Fixed bar items beside the island (what the island can't overlap).
    fn on_bar(self) -> bool {
        matches!(self, Act::Script(_) | Act::Logo | Act::AppMenu | Act::Clock | Act::User | Act::Weather | Act::Desktop | Act::Bluetooth | Act::Wifi | Act::Battery | Act::Tray | Act::Search | Act::Claude | Act::Codex | Act::Gemini | Act::OpenCode | Act::Caffeine | Act::NetUse | Act::SysUse | Act::Keyboard | Act::Desktops | Act::NowPlaying | Act::Ci)
    }
    /// The AI assistant of this bar button.
    fn ia(self) -> Option<assistants::Ia> {
        use assistants::Ia;
        match self { Act::Claude => Some(Ia::Claude), Act::Codex => Some(Ia::Codex), Act::Gemini => Some(Ia::Gemini), Act::OpenCode => Some(Ia::OpenCode), _ => None }
    }
}

/// Reveal keys (icon and its text) for each assistant.
fn ia_keys(ia: assistants::Ia) -> (&'static str, &'static str) {
    use assistants::Ia;
    match ia { Ia::Claude => ("ia_claude", "usage"), Ia::Codex => ("ia_codex", "txt_codex"), Ia::Gemini => ("ia_gemini", "txt_gemini"), Ia::OpenCode => ("ia_opencode", "txt_opencode") }
}

/// Max island width (centered in a bar of width `w`) without overlapping side items (`sides`: left and right
/// of each) with `margin` of air. Never below 170 (a notice's width).
fn island_room(w: f32, sides: &[(f32, f32)], margin: f32) -> f32 {
    let cx = w / 2.0;
    let mut half = cx;
    for &(l, r) in sides {
        if r <= cx { half = half.min(cx - r - margin); } else if l >= cx { half = half.min(l - cx - margin); }
    }
    (half * 2.0).max(170.0)
}

/// Splits `avail` between title (natural width `tw`) and artist (`aw`, 0 = none), 8 DIP apart. Returns each
/// max width; 0 for the artist = dropped. The title wins: the artist gets at most 40 %, and under 40 DIP, none.
fn text_budget(avail: f32, tw: f32, aw: f32) -> (f32, f32) {
    let avail = avail.max(0.0);
    if aw <= 0.0 { return (tw.min(avail), 0.0); }
    if tw + 8.0 + aw <= avail { return (tw, aw); }
    let a = (avail * 0.4).min(aw).max(avail - 8.0 - tw);
    if a < 40.0 { return (tw.min(avail), 0.0); }
    let a = a.min(aw);
    ((avail - 8.0 - a).min(tw), a)
}

// ---------------------------------------------------------------- drawing state
struct Fonts { app: IDWriteTextFormat, small: IDWriteTextFormat, mid: IDWriteTextFormat, bold: IDWriteTextFormat, title: IDWriteTextFormat, icon: IDWriteTextFormat, icon_s: IDWriteTextFormat }

struct Gfx {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: Option<canvas::CompCanvas>,
    f: Fonts,
    app_name: String,
    user: String,
    hits: Vec<(D2D_RECT_F, Act)>,
    hover: Option<Act>,
    /// Menu currently open (its title stays highlighted).
    open: Option<Act>,
    avatar_px: Option<Vec<u8>>,
    avatar_path: Option<String>,
    /// Claude weekly usage (percent, reset), read from the status line.
    usage: Option<(f32, u64)>,
    /// Claude logo path (created once).
    claude_geo: Option<ID2D1PathGeometry>,
    /// Other assistants' logos (created when first seen).
    logos: HashMap<assistants::Ia, Vec<assistants::Piece>>,
    // Reactive island: current (animated) and target width, whether hovered, and until when it stays
    // expanded after a song change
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
    // ---- animation
    last_frame: Instant,
    /// Current highlight intensity per button (eases towards its target)
    hl: HashMap<Act, f32>,
    pressed: Option<Act>,
    /// When each optional item appeared (weather, Claude usage…): fades in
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
    /// Already warned about full battery / full disk; last battery saver state
    full_warned: bool, disk_warned: bool, saver: Option<bool>,
    usage_disp: f32,
    low_warned: u8,
    art_tint: [f32; 3],
    tint_now: [f32; 3],
    art_at: Instant,
    desk_x: f32,
    round_cap: Option<ID2D1StrokeStyle>,
    /// Dimming of a bar that isn't the active one (1 = normal)
    dim_k: f32,
    glide: (D2D_RECT_F, f32),
    clock_roll: Roll,
    /// Solid bar (0..1, animated) when a window is maximized.
    solid_k: f32,
    /// Horizontal swipe on the island: accumulated, last move and visual nudge (direction, when).
    swipe: (i32, Instant, Instant),
    nudge: (f32, Instant),
    timer_roll: std::cell::RefCell<Roll>,
    temp_roll: Roll,
    morph: HashMap<Act, Morph>,
    play_state: (bool, Instant),
}

/// Text that "rolls" on change (clock, temperature): changed part slides up and out, new comes from below.
#[derive(Default)]
struct Roll { prev: String, cur: String, at: Option<Instant> }

impl Roll {
    /// Draws `text` at x. Returns true while animating.
    #[allow(clippy::too_many_arguments)]
    fn draw(&mut self, p: &Painter, rt: &ID2D1RenderTarget, base: &Matrix3x2, f: &IDWriteTextFormat, text: &str, x: f32, top: f32, bottom: f32, b: &ID2D1Brush, sh: Option<&ID2D1Brush>) -> bool {
        if self.cur.is_empty() { self.cur = text.to_string(); self.prev = text.to_string(); }
        if self.cur != text { self.prev = std::mem::replace(&mut self.cur, text.to_string()); self.at = Some(Instant::now()); }
        let roll = self.at.map(|t| ease_out(t.elapsed().as_secs_f32() / 0.42)).unwrap_or(1.0);
        if roll >= 1.0 || self.prev == text { p.text(f, text, x, b, sh); return false; }
        // Common prefix stays; the rest rolls
        let common = text.char_indices().zip(self.prev.chars()).take_while(|((_, a), c)| a == c).last().map(|((i, c), _)| i + c.len_utf8()).unwrap_or(0);
        let (head, new_tail) = text.split_at(common);
        let old_tail = self.prev.get(common..).unwrap_or("");
        let hx = x + p.width(f, head);
        unsafe {
            if !head.is_empty() { p.text(f, head, x, b, sh); }
            rt.PushAxisAlignedClip(&rect(hx - 1.0, top - 2.0, hx + p.width(f, new_tail).max(p.width(f, old_tail)) + 2.0, bottom + 2.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // The jump scales with font size (14 DIP on the bar) so big digits don't overlap
            // (with reduced motion, only an in-place crossfade)
            let lift = if deskv3::reduced() { 0.0 } else { f.GetFontSize() * 1.15 };
            rt.SetTransform(&Matrix3x2 { M32: base.M32 - lift * roll, ..*base });
            popup::push_alpha(rt, 1.0 - roll);
            p.text(f, old_tail, hx, b, None);
            popup::pop_layer(&rt);
            rt.SetTransform(&Matrix3x2 { M32: base.M32 + lift * (1.0 - roll), ..*base });
            popup::push_alpha(rt, roll);
            p.text(f, new_tail, hx, b, None);
            popup::pop_layer(&rt);
            rt.SetTransform(base);
            rt.PopAxisAlignedClip();
        }
        true
    }
}

/// Icon glyph that crossfades with the previous one on change (battery rising, Wi-Fi signal…).
struct Morph { prev: String, cur: String, at: Instant }

/// Dominant color of an album art (premultiplied BGRA), boosted to look good on black. Nearly grey → white.
fn art_tint(px: &[u8]) -> [f32; 3] {
    let (mut r, mut g, mut b, mut wsum) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for c in px.chunks_exact(4).step_by(3) {
        let (bb, gg, rr) = (c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0);
        let mx = rr.max(gg).max(bb);
        let mn = rr.min(gg).min(bb);
        // Saturated, not too dark pixels weigh more
        let w = (mx - mn) * mx + 0.01;
        r += rr * w; g += gg * w; b += bb * w; wsum += w;
    }
    if wsum <= 0.0 { return [1.0; 3]; }
    let (r, g, b) = (r / wsum, g / wsum, b / wsum);
    let mx = r.max(g).max(b).max(0.001);
    let sat = (mx - r.min(g).min(b)) / mx;
    if sat < 0.18 { return [1.0; 3]; }
    // Max brightness and a touch of white so it isn't garish
    let (r, g, b) = (r / mx, g / mx, b / mx);
    [0.8 * r + 0.2, 0.8 * g + 0.2, 0.8 * b + 0.2]
}

thread_local! { static GFX: RefCell<Option<Gfx>> = const { RefCell::new(None) }; }

fn bar_hwnd() -> HWND { HWND(BAR_HWND.load(Ordering::Relaxed) as *mut _) }
/// Repaints the bar (after changing what or how it shows).
pub fn repaint_bar() { unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }
/// All bars (one per screen), e.g. after changing an option shown on all of them
pub fn repaint_bars() { for b in all_bars() { unsafe { let _ = InvalidateRect(Some(b), None, false); } } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rrect(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn scale_of(hwnd: HWND) -> f32 { unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 } }
fn trunc(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { s.chars().take(max - 1).collect::<String>().trim_end().to_string() + "…" }
}

/// UI fonts: (name in Settings, family). The first is the default.
pub const TYPEFACES: [(&str, &str); 4] = [
    ("Del sistema", "Segoe UI Variable Display"), ("Segoe UI", "Segoe UI"), ("Bahnschrift", "Bahnschrift"), ("Cascadia", "Cascadia Mono"),
];
/// Family chosen in Settings (`typeface` in config.ini; any installed name works), or None.
pub fn chosen_typeface() -> Option<String> {
    static T: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    T.get_or_init(|| sys::config_value("tipografia").map(|v| v.trim().to_string()).filter(|v| !v.is_empty())).clone()
}
/// UI family: the chosen one or Segoe UI Variable Display.
pub fn typeface() -> HSTRING { HSTRING::from(chosen_typeface().as_deref().unwrap_or(TYPEFACES[0].1)) }
/// Which one from the list is set (None: a custom name typed in config.ini).
pub fn typeface_idx() -> Option<usize> {
    match chosen_typeface() { None => Some(0), Some(n) => TYPEFACES.iter().position(|t| t.1.eq_ignore_ascii_case(&n)) }
}
/// Changes the font: formats are created at startup, so Glassbar restarts.
pub fn set_typeface(i: usize) {
    if i == 0 { sys::remove_config_value("tipografia") } else if let Some(t) = TYPEFACES.get(i) { sys::set_config_value("tipografia", t.1) }
    profiles::relaunch();
}

fn make_format(dw: &IDWriteFactory, family: PCWSTR, size: f32, weight: DWRITE_FONT_WEIGHT) -> IDWriteTextFormat {
    unsafe {
        // The general UI font is replaced by the chosen one (icons and other families aren't)
        let chosen = (family.as_wide() == FONT.as_wide()).then(typeface);
        let family = chosen.as_ref().map_or(family, |h| PCWSTR(h.as_ptr()));
        let f = dw.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es-ES")).expect("formato");
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        f
    }
}

// ---------------------------------------------------------------- position (top or bottom)
/// Is the bar at the bottom? (`posicion = down` in config.ini; read once at startup)
pub fn bar_bottom() -> bool {
    static B: OnceLock<bool> = OnceLock::new();
    *B.get_or_init(|| sys::config_value("posicion").is_some_and(|v| v.eq_ignore_ascii_case("abajo")))
}

/// Where a panel of height `hpx` opens: below the bar if at the top, above if at the bottom.
pub fn panel_y(hpx: i32, s: f32) -> i32 {
    let gap = ((BAR_H + 4.0) * s) as i32;
    let pm = displays::bar_display();
    if bar_bottom() { pm.rc.bottom - gap - hpx } else { pm.rc.top + gap }
}

/// With the bar at the bottom, an auto-hidden Windows taskbar would pop over it at the edge: it's hidden
/// while Glassbar is at the bottom and comes back when Glassbar closes or moves up.
pub fn windows_taskbar(show: bool) {
    if let Some(h) = trayhost::explorer_tray() {
        unsafe { let _ = ShowWindow(h, if show { SW_SHOWNOACTIVATE } else { SW_HIDE }); }
    }
}

/// Changes position (menu): saved, and Glassbar restarts to lay everything out again.
pub fn set_bar_bottom(bottom: bool) {
    if bottom == bar_bottom() { return; }
    card::close(card::Why::BarMoved);
    sys::set_config_value("posicion", if bottom { "abajo" } else { "arriba" });
    if !bottom { windows_taskbar(true); }
    profiles::relaunch();
}

// ---------------------------------------------------------------- AppBar
/// Every reserved-space request goes DIRECTLY to Explorer (see `trayhost::direct`).
fn appbar(msg: u32, abd: &mut APPBARDATA) -> usize {
    trayhost::direct(|| unsafe { SHAppBarMessage(msg, abd) })
}

fn position_appbar(hwnd: HWND) {
    unsafe {
        let h = (BAR_H * scale_of(hwnd)).round() as i32;
        // Test screen (MACBAR_PANTALLA_PRUEBA): don't ask Windows for space
        let pm = displays::of_window(hwnd);
        if pm.is_test() {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), pm.rc.left, pm.rc.top, pm.width(), h, SWP_NOACTIVATE);
            let _ = InvalidateRect(Some(hwnd), None, false);
            return;
        }
        let bottom = bar_bottom();
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uEdge: if bottom { ABE_BOTTOM } else { ABE_TOP }, ..Default::default() };
        if autohide::enabled() {
            // Auto-hides: no reserved space, stuck to its edge with whatever it hides
            appbar(ABM_REMOVE, &mut abd);
            if bottom { windows_taskbar(false); }
            autohide::place(hwnd, h, true);
        } else {
            // On its screen (primary, or the chosen one if connected)
            abd.rc = displays::of_window(hwnd).rc;
            appbar(ABM_QUERYPOS, &mut abd);
            if bottom { abd.rc.top = abd.rc.bottom - h; } else { abd.rc.bottom = abd.rc.top + h; }
            appbar(ABM_SETPOS, &mut abd);
            if bottom { abd.rc.top = abd.rc.bottom - h; windows_taskbar(false); }
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), abd.rc.left, abd.rc.top, abd.rc.right - abd.rc.left, h, SWP_NOACTIVATE);
        }
        // Recreate the canvas only if size or DPI changed: this runs on every WM_SETTINGCHANGE (theme,
        // wallpaper, work area…) and used to repaint from scratch and re-upload art and avatar needlessly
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
                    g.target = None; // recreated with the new size and DPI
                    g.art = None; g.avatar = None;
                }
            }
        });
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

/// Asks Windows for the bar's space again (after sleep, an Explorer restart or a display change Windows
/// may forget it and maximized windows cover the bar).
fn reserve(hwnd: HWND) {
    unsafe {
        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
        appbar(ABM_REMOVE, &mut abd);
        appbar(ABM_NEW, &mut abd);
    }
    position_appbar(hwnd);
    fix_maximized(hwnd);
}

/// Maximized windows left covering the bar (Windows restores the space but doesn't always move those already
/// maximized): refits them into the work area without unmaximizing. Returns how many were fixed.
fn fix_maximized(bar: HWND) -> usize {
    if FULLSCREEN.load(Ordering::Relaxed) || autohide::enabled() { return 0; }
    let mut fixed = 0;
    unsafe {
        let pm = displays::of_window(bar);
        let wa = pm.work();
        let h_bar = (BAR_H * scale_of(bar)).round() as i32;
        let bottom = bar_bottom();
        // Space not reserved yet: reserve it first
        if if bottom { wa.bottom > pm.rc.bottom - h_bar + 1 } else { wa.top < pm.rc.top + h_bar - 1 } { return 0; }
        for h in sys::app_windows() {
            if h == bar || !IsZoomed(h).as_bool() || !IsWindowVisible(h).as_bool() { continue; }
            // Only those on the bar's screen
            if MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST).0 as isize != pm.hm { continue; }
            let mut r = RECT::default();
            if GetWindowRect(h, &mut r).is_err() { continue; }
            // A maximized window overhangs by its frame (~8 px) on each side: measure at the left edge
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

/// Fast watch (every 2 s, very cheap): lost reserved space or maximized windows over the bar.
fn guard(hwnd: HWND) {
    // Always recheck fullscreen: the lock screen after resume counts as fullscreen and Windows doesn't always
    // report its removal (the bar stayed "hidden" and this watch was skipped forever).
    sync_fullscreen(hwnd);
    if FULLSCREEN.load(Ordering::Relaxed) { return; }
    // Explorer may show its taskbar again (on restart, display change…)
    if bar_bottom() && trayhost::explorer_tray().is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() }) { windows_taskbar(false); }
    if !reserved_ok(hwnd) { reserve(hwnd); } else { fix_maximized(hwnd); }
}

/// Is the space still reserved? (its screen's work area must start below the bar)
fn reserved_ok(hwnd: HWND) -> bool {
    if FULLSCREEN.load(Ordering::Relaxed) || autohide::enabled() { return true; }
    unsafe {
        let pm = displays::of_window(hwnd);
        let wa = pm.work();
        let h = (BAR_H * scale_of(hwnd)).round() as i32;
        if bar_bottom() { wa.bottom <= pm.rc.bottom - h + 1 } else { wa.top >= pm.rc.top + h - 1 }
    }
}

// ---------------------------------------------------------------- widget data
fn clock_text() -> String {
    let t = unsafe { GetLocalTime() };
    let en = i18n::en();
    let mut s = match baritems::pattern() {
        Some(p) => baritems::with_pattern(&p, t.wDayOfWeek as usize, t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, en),
        None => {
            let mut s = clock_fmt(t.wDayOfWeek as usize, t.wDay as u32, t.wMonth as usize, t.wHour, t.wMinute, baritems::hour_format(), baritems::date_format(), en);
            // Seconds after the minutes (the date has no «:»)
            if baritems::seconds() { if let Some(i) = s.rfind(&format!(":{:02}", t.wMinute)) { s.insert_str(i + 3, &format!(":{:02}", t.wSecond)); } }
            s
        }
    };
    // Second clock: «Tokio 19:20» appended
    if let Some((name, h, m)) = baritems::zone2().and_then(|c| time_zones::time_of(&c)) {
        let hm = if baritems::hour_format() == baritems::HourFormat::H12 { format!("{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h >= 12 { "PM" } else { "AM" }) } else { format!("{h}:{m:02}") };
        s += &format!("   {} {hm}", i18n::t(name));
    }
    s
}

/// "Mié, 18 nov  14:05" / "Wed, Nov 18  2:05 PM" / "Mié  14:05" / "14:05", per the clock options
fn clock_fmt(wd: usize, day: u32, month: usize, h: u16, m: u16, time: baritems::HourFormat, date: baritems::DateFormat, en: bool) -> String {
    let hm = match time {
        baritems::HourFormat::H24 => format!("{}:{:02}", h, m),
        baritems::HourFormat::H12 => {
            let (h12, pm) = (if h % 12 == 0 { 12 } else { h % 12 }, h >= 12);
            let ap = match (en, pm) { (true, false) => "AM", (true, true) => "PM", (false, false) => "a. m.", (false, true) => "p. m." };
            format!("{}:{:02} {}", h12, m, ap)
        }
    };
    let wd = i18n::weekday_short(wd);
    match date {
        baritems::DateFormat::Full => format!("{}, {}  {}", wd, i18n::day_month_short(day, (month + 11) % 12), hm),
        baritems::DateFormat::Day => format!("{}  {}", wd, hm),
        baritems::DateFormat::Nothing => hm,
    }
}

/// Ms until the next slow bar pass: at most 10 s, but never past the minute change (a fixed 10 s tick left
/// the clock up to 10 s behind Windows').
fn next_tick_ms(sec: u16, ms: u16) -> u32 {
    // With seconds shown, on every second change
    if baritems::seconds() || live::RECORDING.lock().unwrap().is_some() { return 1000 - ms.min(999) as u32 + 20; }
    let to_minute = (60 - sec.min(59) as u32) * 1000 - ms.min(999) as u32;
    // Just after the change, so the new minute is read
    (to_minute + 40).min(10_000)
}

/// (percent, charging). None if the machine has no battery.
fn battery() -> Option<(u8, bool)> {
    let mut s = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut s).ok()?; }
    if s.BatteryFlag & 128 != 0 || s.BatteryLifePercent > 100 { return None; }
    Some((s.BatteryLifePercent, s.ACLineStatus == 1))
}

fn last_fg() -> HWND { HWND(LAST_FG.load(Ordering::Relaxed) as *mut _) }

/// Friendly app name of a window. "Escritorio" if it's the desktop.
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

// ---------------------------------------------------------------- images (WIC)
fn wic_square(wic: &IWICImagingFactory, src: &IWICBitmapSource) -> Option<Vec<u8>> { wic_square_n(wic, src, ART_PX) }

/// Centered square crop scaled to `px` × `px` (premultiplied BGRA).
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

/// Album art at island size and also large for the music widget.
fn load_art(props: &MediaProps) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
    let s = sys::await_timeout(props.Thumbnail().ok()?.OpenReadAsync(), WINRT_WAIT).ok()?;
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&s).ok()?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        Some((wic_square(&wic, &frame)?, wic_square_n(&wic, &frame, ART_BIG_PX)))
    }
}

/// Large album art size (music widget).
const ART_BIG_PX: u32 = 256;
static ART_BIG: Mutex<Option<(u64, Arc<Vec<u8>>)>> = Mutex::new(None);

/// Song position and duration in seconds (advancing only while playing).
fn media_secs(playing: bool) -> Option<(f32, f32)> {
    let (pos, end, upd) = (*TIMELINE.lock().unwrap())?;
    if end <= 0 { return None; }
    let now = unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as i64) << 32) | f.dwLowDateTime as i64 };
    let p = if playing && upd > 0 { pos + (now - upd).max(0) } else { pos };
    Some(((p.min(end)) as f32 / 1e7, end as f32 / 1e7))
}

// ---------------------------------------------------------------- media thread
/// Open player sessions (app, title, playing?), filled only with two or more; a playing one wins, then a browser's.
pub(crate) static FONTS: Mutex<Vec<(String, String, bool)>> = Mutex::new(Vec::new());
/// Player picked by hand in the island menu (wins while it stays open).
pub(crate) static FONT_CHOICE: Mutex<Option<String>> = Mutex::new(None);

fn pick_session(mgr: &MediaManager) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    const BROWSERS: [&str; 7] = ["brave", "chrome", "msedge", "firefox", "opera", "vivaldi", "youtube"];
    let all = mgr.GetSessions().ok()?;
    // With several sources, list them (to pick in the island menu); the picked one wins
    let n = all.Size().unwrap_or(0);
    let mut list = Vec::new();
    // (titles of all, at most every 6 s: the thread wakes on every player event)
    static LISTED: Mutex<Option<Instant>> = Mutex::new(None);
    let due = { let mut l = LISTED.lock().unwrap(); let d = l.is_none_or(|t| t.elapsed() >= Duration::from_secs(6)); if d { *l = Some(Instant::now()); } d };
    if n > 1 && due {
        for i in 0..n {
            let Ok(s) = all.GetAt(i) else { continue };
            let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            let title = sys::await_timeout(s.TryGetMediaPropertiesAsync(), WINRT_WAIT).and_then(|p| p.Title()).map(|t| t.to_string()).unwrap_or_default();
            let playing = s.GetPlaybackInfo().and_then(|p| p.PlaybackStatus()).map(|st| st == PlayStatus::Playing).unwrap_or(false);
            if !title.is_empty() { list.push((app, title, playing)); }
        }
    }
    let chosen = FONT_CHOICE.lock().unwrap().clone();
    if list.len() < 2 { list.clear(); }
    if due || n < 2 { *FONTS.lock().unwrap() = list; }
    if let Some(e) = chosen {
        for i in 0..n { if let Ok(s) = all.GetAt(i) { if s.SourceAppUserModelId().is_ok_and(|h| h.to_string() == e) { return Some(s); } } }
        *FONT_CHOICE.lock().unwrap() = None;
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

/// Song, art, position and time for the demo (demo mode and offscreen widget renders).
fn demo_media() {
    // Made-up art: a warm gradient with a circle, so the island color shows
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

/// Longest wait for a media player's WinRT answer (a hung player must not freeze this thread).
const WINRT_WAIT: Duration = Duration::from_secs(3);

type MediaSession = windows::Media::Control::GlobalSystemMediaTransportControlsSession;

/// Listens to every open player (any of them can become the one shown); drops the previous subscriptions.
fn media_subscribe(mgr: &MediaManager, subs: &mut Vec<(MediaSession, [i64; 3])>) {
    for (s, t) in subs.drain(..) {
        let _ = s.RemoveMediaPropertiesChanged(t[0]);
        let _ = s.RemovePlaybackInfoChanged(t[1]);
        let _ = s.RemoveTimelinePropertiesChanged(t[2]);
    }
    let (Some(tx), Ok(all)) = (CMD_TX.get(), mgr.GetSessions()) else { return };
    for i in 0..all.Size().unwrap_or(0) {
        let Ok(s) = all.GetAt(i) else { continue };
        let (a, b, c) = (tx.clone(), tx.clone(), tx.clone());
        let t = [
            s.MediaPropertiesChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| { let _ = a.send(Cmd::Refresh); Ok(()) })).unwrap_or(0),
            s.PlaybackInfoChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| { let _ = b.send(Cmd::Refresh); Ok(()) })).unwrap_or(0),
            s.TimelinePropertiesChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| { let _ = c.send(Cmd::Refresh); Ok(()) })).unwrap_or(0),
        ];
        subs.push((s, t));
    }
}

fn media_thread(rx: Receiver<Cmd>) {
    unsafe { let _ = RoInitialize(RO_INIT_MULTITHREADED); }
    // Retried if the media service doesn't answer in time (it used to wait forever)
    let mgr = loop {
        match sys::await_timeout(MediaManager::RequestAsync(), Duration::from_secs(10)) {
            Ok(m) => break m,
            Err(e) if e.code() == ERROR_TIMEOUT.to_hresult() => std::thread::sleep(Duration::from_secs(5)),
            Err(_) => return,
        }
    };
    let mut key = String::new();
    let mut ver = 0u64;
    let mut art_tries = 0;
    let mut prev_art: Option<Arc<Vec<u8>>> = None;
    // Woken by the players' events; the slow check only backs them up (and rereads art for a new song)
    let resub = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut subs = Vec::new();
    if let Some(tx) = CMD_TX.get() {
        let wake = { let (tx, r) = (tx.clone(), resub.clone()); move || { r.store(true, Ordering::Relaxed); let _ = tx.send(Cmd::Refresh); } };
        let w = wake.clone();
        let _ = mgr.SessionsChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| { w(); Ok(()) }));
        let _ = mgr.CurrentSessionChanged(&windows::Foundation::TypedEventHandler::new(move |_, _| { wake(); Ok(()) }));
    }
    loop {
        if resub.swap(false, Ordering::Relaxed) { media_subscribe(&mgr, &mut subs); }
        let wait = if art_tries < 8 && !key.is_empty() { Duration::from_millis(1500) } else { Duration::from_secs(10) };
        let mut got = rx.recv_timeout(wait);
        if matches!(got, Ok(Cmd::Refresh)) {
            // A burst of events (timeline, state, title) makes a single read
            std::thread::sleep(Duration::from_millis(150));
            while let Ok(c) = rx.try_recv() { if !matches!(c, Cmd::Refresh) { got = Ok(c); break; } }
        }
        match got {
            Ok(Cmd::Refresh) => {}
            Ok(cmd) => {
                if let Some(s) = pick_session(&mgr) {
                    let _ = match cmd {
                        Cmd::Refresh => Ok(true),
                        Cmd::Toggle => sys::await_timeout(s.TryTogglePlayPauseAsync(), WINRT_WAIT),
                        Cmd::Next => sys::await_timeout(s.TrySkipNextAsync(), WINRT_WAIT),
                        Cmd::Prev => sys::await_timeout(s.TrySkipPreviousAsync(), WINRT_WAIT),
                        // Seek within the song (100 ns units), if the player allows it.
                        // If it refuses, the card stops offering seeks for this song
                        Cmd::Seek(t) => {
                            let r = sys::await_timeout(s.TryChangePlaybackPositionAsync(t), WINRT_WAIT);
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
            // Demo mode to review the design without playing anything
            demo_media();
            unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_MEDIA, WPARAM(0), LPARAM(0)); }
            continue;
        }
        let snap = (|| {
            let s = pick_session(&mgr)?;
            let p = sys::await_timeout(s.TryGetMediaPropertiesAsync(), WINRT_WAIT).ok()?;
            let title = p.Title().ok()?.to_string();
            if title.is_empty() { return None; }
            let artist = p.Artist().ok()?.to_string();
            let album = p.AlbumTitle().map(|a| a.to_string()).unwrap_or_default();
            // Song position (for the island progress bar)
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
                // Art sometimes arrives after the title, and at first Windows still hands the previous song's:
                // reread for a few seconds and replace it if it changes
                if art_tries < 8 {
                    art_tries += 1;
                    if let Some((b, big)) = load_art(&p) {
                        let same = ART.lock().unwrap().as_ref().is_some_and(|a| *a.1 == b);
                        // The previous song's art doesn't count (unless it's still that after several tries)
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

// ---------------------------------------------------------------- weather thread (Open-Meteo, no key)
/// %APPDATA%\glassbar\config.ini accepts `ciudad = Madrid` or `lat = ...` + `lon = ...`.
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

/// HTTPS GET for the weather: WinHTTP with timeouts and a 1 MB cap (see net.rs).
fn http_get(url: String) -> Option<String> {
    net::fetch_ex(&url, 1 << 20).ok().and_then(|(b, _)| String::from_utf8(b).ok())
}

fn geocode(city: &str) -> Option<(f64, f64)> {
    let q = net::encode(city.trim());
    let body = http_get(format!("https://geocoding-api.open-meteo.com/v1/search?name={q}&count=1&language=es"))?;
    let r = &body[body.find("\"results\":")?..];
    Some((json_num(r, "latitude")?, json_num(r, "longitude")?))
}

fn system_location() -> Option<(f64, f64)> {
    use windows::Devices::Geolocation::Geolocator;
    let g = Geolocator::new().ok()?;
    let pos = sys::await_timeout(g.GetGeopositionAsync(), Duration::from_secs(20)).ok()?;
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
    // Auto brightness follows the sun at this same location
    brightness::set_location(lat, lon);
    // Coordinates rounded to ~1 km: enough for weather and more private
    let body = http_get(format!("https://api.open-meteo.com/v1/forecast?latitude={lat:.2}&longitude={lon:.2}&current=temperature_2m,is_day,weather_code&hourly=temperature_2m,weather_code,is_day,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max&minutely_15=precipitation&forecast_minutely_15=8&forecast_days=6&timezone=auto"))?;
    // Forecast for the weather panel (if it fails, current data still stands)
    if let Some(mut f) = weather::parse(&body) {
        // Air quality: another Open-Meteo API (no key); if it fails, the rest still works
        f.air = http_get(format!("https://air-quality-api.open-meteo.com/v1/air-quality?latitude={lat:.2}&longitude={lon:.2}&current=european_aqi&timezone=auto"))
            .and_then(|b| weather::parse_air(&b));
        *weather::FORECAST.lock().unwrap() = Some(f);
    }
    let cur = &body[body.find("\"current\":{")?..];
    Some(Weather { temp: json_num(cur, "temperature_2m")? as f32, is_day: json_num(cur, "is_day")? > 0.5, code: json_num(cur, "weather_code")? as i32 })
}

fn weather_thread() {
    sys::background();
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
        // Sliced wait so the menu's "Actualizar ahora" is handled
        for _ in 0..wait / 2 {
            if WEATHER_NOW.swap(false, Ordering::Relaxed) { break; }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}


// ---------------------------------------------------------------- actions
use sys::{combo, vk};

/// Brings the playing player to the front.
fn open_player(aumid: &str) {
    let a = aumid.to_lowercase();
    // Win32 (Spotify.exe) or UWP/PWA ("SpotifyAB.SpotifyMusic_…!Spotify", "Chrome")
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

/// Brings the Claude desktop app to front; if not open, the terminal running Claude Code; else opens the app.
fn open_claude() {
    for h in sys::app_windows() {
        let exe = sys::process_path(sys::real_pid(h)).unwrap_or_default().to_lowercase();
        // The desktop app is "claude.exe" with a window; Claude Code (CLI) has none
        if exe.ends_with("\\claude.exe") && !exe.contains("claude-code") {
            sys::activate(h);
            return;
        }
    }
    if assistants::raise(assistants::Ia::Claude) { return; }
    sys::open("shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude");
}

/// Glassbar menu (right click on the bar), at the mouse: its icon in "Hidden icons" opens it.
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
        BAR_GALLERY => gallery::open(),
        i if (BAR_WIDGET0..BAR_WIDGET0 + desk::ALL.len() as u32).contains(&i) => desk::toggle_kind((i - BAR_WIDGET0) as usize),
        i if (BAR_INK0..BAR_INK0 + 3).contains(&i) => desk::set_ink_mode((i - BAR_INK0) as i8),
        i if (BAR_ACCENT0..BAR_ACCENT0 + profiles::ACCENTS.len() as u32).contains(&i) => profiles::set_accent((i - BAR_ACCENT0) as usize),
        BAR_THEME_EXPORT => profiles::export_theme(),
        BAR_THEME_IMPORT => profiles::import_theme(),
        BAR_CONFIG_EXPORT => profiles::export_all(),
        BAR_CONFIG_IMPORT => profiles::import_all(),
        BAR_SIMPLE => toggle_simple_mode(),
        BAR_NO_ANIM => card::toggle_animations(),
        i if (BAR_PROFILE0..BAR_PROFILE0 + 3).contains(&i) => profiles::choose((i - BAR_PROFILE0) as usize),
        BAR_PROFILES_DIR => profiles::open_folder(),
        BAR_PRESENT => profiles::toggle_present(),
        BAR_CAFFEINE => live::caffeine_toggle(),
        BAR_PICKER => pick_color(),
        BAR_ANNOTATE => annotate::open(),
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
        i if (BAR_POWER0..BAR_POWER0 + 3).contains(&i) => quick_toggles::set_power_mode((i - BAR_POWER0) as usize),
        i if (BAR_FOCUS0..BAR_FOCUS0 + 5).contains(&i) => live::set_focus([30, 60, 120, 240, 0][(i - BAR_FOCUS0) as usize]),
        i if (BAR_FOCUS_PROFILE0..BAR_FOCUS_PROFILE0 + 4).contains(&i) => live::set_focus_profile((i - BAR_FOCUS_PROFILE0).checked_sub(1).map(|p| p as usize)),
        i if (BAR_FONT0..BAR_FONT0 + 8).contains(&i) => {
            if let Some(f) = FONTS.lock().unwrap().get((i - BAR_FONT0) as usize) { *FONT_CHOICE.lock().unwrap() = Some(f.0.clone()); }
        }
        BAR_NIGHT_LIGHT => quick_toggles::set_night_light(!quick_toggles::state().night_light.unwrap_or(false)),
        BAR_ALERT80 => battery::set_alert_80(!battery::alert_80()),
        i if (BAR_VPN0..BAR_VPN0 + 16).contains(&i) => {
            if let Some((n, on)) = quick_toggles::state().vpns.get((i - BAR_VPN0) as usize).cloned() { quick_toggles::toggle_vpn(n, on); }
        }
        i if (BAR_WPROFILE0..BAR_WPROFILE0 + 100).contains(&i) => desk::arrange::profiles::preview((i - BAR_WPROFILE0) as usize),
        BAR_POMODORO => if live::POMO.load(Ordering::Relaxed) != 0 { live::timer_stop() } else { live::pomodoro_start() },
        BAR_POS_TOP => set_bar_bottom(false),
        BAR_POS_BOTTOM => set_bar_bottom(true),
        i if (BAR_LANG0..BAR_LANG0 + 3 + i18n::OTHERS.len() as u32).contains(&i) => { i18n::set_mode((i - BAR_LANG0) as i8); desk::repaint_all(); unsafe { let _ = InvalidateRect(Some(hwnd), None, false); } }
        _ => {}
    }
}

/// Eyedropper: picks a screen color, copies it as hex and shows it on the island.
pub(crate) fn pick_color() {
    std::thread::spawn(|| {
        // A breather so the search or menu that launched it can close
        std::thread::sleep(Duration::from_millis(160));
        if let Some((r, g, b)) = picker::pick() {
            let c = ((r as u32) << 16) | ((g as u32) << 8) | b as u32;
            deskw::copy_text(&format!("#{c:06X}"));
            // After the «Copiado» notice, so the color one stays
            std::thread::sleep(Duration::from_millis(60));
            live::show(live::Hud::Color(c), 2600);
        }
    });
}

/// Slot for the small icon (chip, memory) before each CPU figure.
const USAGE_ICON: f32 = 19.0;

/// Double click or middle click on an empty bar area.
fn gesture(g: baritems::Gesture) {
    match g {
        baritems::Gesture::Nothing => {}
        // Like double-clicking a title bar: maximize or restore the active window
        baritems::Gesture::Maximize => unsafe {
            let fg = last_fg();
            if !fg.is_invalid() && !sys::is_shell_window(fg) { let _ = ShowWindow(fg, if IsZoomed(fg).as_bool() { SW_RESTORE } else { SW_MAXIMIZE }); }
        },
        baritems::Gesture::Desktop => menus::toggle_desktop(),
        baritems::Gesture::Mission => mission::toggle(),
    }
}

/// Direct actions (no menu).
fn run(a: Act) {
    match a {
        // Network speed and CPU: Task Manager, where the details are
        Act::NetUse | Act::SysUse => sys::open("taskmgr.exe"),
        // Keyboard language: the next one, on the window that was active (like Win+Space)
        Act::Keyboard => unsafe {
            let fg = last_fg();
            let _ = PostMessageW(Some(fg), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(1));
            give_back_focus(bar_hwnd(), fg);
        },
        Act::Desktops => mission::toggle(),
        Act::NowPlaying => run(Act::Island),
        Act::Ci => { if let Some(r) = ci::LAST.lock().unwrap().as_ref() { sys::open(&r.url); } }
        Act::Desktop => menus::toggle_desktop(),
        Act::Claude => open_claude(),
        Act::Codex => { assistants::raise(assistants::Ia::Codex); }
        Act::Gemini => { assistants::raise(assistants::Ia::Gemini); }
        Act::OpenCode => { assistants::raise(assistants::Ia::OpenCode); }
        Act::Search => search::toggle(),
        Act::TimerStop => if live::timer_left().is_none() && timers::stopwatch().is_some() { timers::stopwatch_stop() } else { live::timer_stop() },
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
            // Download: shown in its folder; capture: opened; otherwise the notice closes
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
                (Some(live::Hud::Agent(ia, _)), _) => {
                    live::dismiss();
                    let h = HWND(activity::AGENT.lock().unwrap().2 as *mut _);
                    if !h.0.is_null() && unsafe { IsWindow(Some(h)).as_bool() } { sys::activate(h); }
                    else { let _ = assistants::raise(assistants::Ia::ALL[(ia as usize).min(3)]); }
                }
                (Some(live::Hud::WinNotice), _) => { live::dismiss(); win_notifications::open(); }
                (Some(live::Hud::Event(..)), _) => {
                    live::dismiss();
                    match events::NOTICE.lock().unwrap().as_ref().and_then(|e| e.join_link.clone()) { Some(u) => sys::open(&u), None => { popup::toggle(popup::Kind::Calendar, displays::bar_display().rc.right); } }
                }
                (Some(live::Hud::WhatsNew), _) => { live::dismiss(); sys::open(&diagnostics::whats_new_url()); }
                // Just arranged: the click undoes the arrangement
                (Some(live::Hud::Arrange(0 | 3 | 5)), _) => { live::dismiss(); desk::arrange::undo(); unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } return; }
                _ => {}
            }
            live::dismiss();
            unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
        }
        // Click on the music island: opens the card (or, with «tarjeta_clic = pausar», pauses as before)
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
        Act::PowerMode => menus::power_menu(quick_toggles::state().power_mode),
        Act::NightLight => menus::night_light_menu(quick_toggles::state().night_light.unwrap_or(false)),
        Act::Vpn => menus::vpn_menu(&quick_toggles::state().vpns),
        _ => menus::Menu::default(),
    }
}

/// Menu titles in bar order, with their rect.
fn menu_hits() -> Vec<(D2D_RECT_F, Act)> {
    GFX.with(|g| g.borrow().as_ref().map(|g| g.hits.iter().filter(|(_, a)| a.is_menu()).copied().collect()).unwrap_or_default())
}

fn set_open(hwnd: HWND, a: Option<Act>) {
    GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.open = a; g.pressed = None; if a.is_some() { g.hover = None; } });
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); let _ = UpdateWindow(hwnd); }
}

/// Opens a bar menu. If the mouse moves to another title, switches to that menu (as in macOS).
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
        // Right-half menus align by their right edge (the user picks the side)
        let right = { let mut cr = RECT::default(); unsafe { let _ = GetClientRect(hwnd, &mut cr); } (r.left + r.right) / 2.0 > cr.right as f32 / s / 2.0 };
        let x = if right { r.right } else { r.left };
        let y = (BAR_H - 2.0) * s;
        // The point is in screen coordinates: convert to bar coordinates (assuming (0, 0) broke
        // menu switching with the bar at the bottom)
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

/// The bar never keeps focus: if it's still active after the menu, give it back to the app.
/// (If the action opened another window or minimized the app, the bar isn't active and nothing is done.)
fn give_back_focus(bar: HWND, fg: HWND) {
    unsafe {
        if GetForegroundWindow() != bar { return; }
        let usable = |h: HWND| !h.0.is_null() && IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool();
        let target = if usable(fg) { fg } else {
            // The app is gone (closed or minimized): next window, as Windows does; else the desktop
            sys::app_windows().into_iter().find(|h| *h != bar && *h != fg && usable(*h))
                .unwrap_or_else(|| FindWindowW(w!("Progman"), None).unwrap_or_default())
        };
        if !target.0.is_null() { let _ = SetForegroundWindow(target); }
    }
    // A closing app takes a moment to disappear: check again in 400 ms
    FOCUS_TARGET.store(fg.0 as isize, Ordering::Relaxed);
    unsafe { SetTimer(Some(bar), TIMER_FOCUS, 400, None); }
}

/// Right edge (screen px) of an action's button, plus a margin.
fn anchor_right(hwnd: HWND, a: Act, extra: f32) -> i32 {
    let r = GFX.with(|g| g.borrow().as_ref().and_then(|g| g.hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r)));
    let x0 = displays::of_window(hwnd).rc.left;
    r.map(|r| x0 + ((r.right + extra) * scale_of(hwnd)) as i32).unwrap_or(x0)
}

fn click(hwnd: HWND, a: Act) {
    // A new panel closes the others
    let close_others = |keep: Act| {
        if keep != Act::Logo { ccenter::close(); }
        if keep != Act::Tray { tray::close(); }
        if !matches!(keep, Act::Clock | Act::Weather | Act::Wifi | Act::Bluetooth) { popup::hide_all(); }
    };
    match a {
        Act::Script(n) => {
            close_others(a);
            // Under its title, aligned on the side facing the edge (like bar menus)
            let r = GFX.with(|g| g.borrow().as_ref().and_then(|g| g.hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r)));
            if let Some(r) = r {
                let s = scale_of(hwnd);
                let mut wr = RECT::default();
                unsafe { let _ = GetWindowRect(hwnd, &mut wr); }
                let right = (r.left + r.right) / 2.0 > (wr.right - wr.left) as f32 / s / 2.0;
                let x = wr.left + (if right { r.right } else { r.left } * s) as i32;
                set_open(hwnd, Some(a));
                scripts::menu(n as usize, x, wr.top + ((BAR_H - 2.0) * s) as i32, hwnd, right);
                set_open(hwnd, None);
            }
        }
        Act::Logo => { close_others(a); ccenter::toggle(hwnd); }
        Act::Tray => { close_others(a); trayhost::mark_seen(); tray::toggle(anchor_right(hwnd, a, 40.0)); }
        Act::Wifi => { close_others(a); popup::toggle(popup::Kind::Wifi, anchor_right(hwnd, a, 60.0)); }
        Act::Bluetooth => { close_others(a); popup::toggle(popup::Kind::Bluetooth, anchor_right(hwnd, a, 60.0)); }
        Act::Weather => { close_others(a); popup::toggle(popup::Kind::Weather, anchor_right(hwnd, a, 24.0)); }
        // Click on the stopwatch island: a lap
        Act::TimerOpen if live::timer_left().is_none() && timers::stopwatch().is_some() => timers::stopwatch_lap(),
        // Click on the timer island: its tab on the card
        Act::TimerOpen if card::click_opens() => card::open_tab(card::Origin::Click, Some(card::Tab::Timer)),
        Act::Clock | Act::TimerOpen => {
            close_others(Act::Clock);
            popup::toggle(popup::Kind::Calendar, displays::bar_display().rc.right);
        }
        _ if a.is_menu() => open_menu(hwnd, a),
        _ => run(a),
    }
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

// ---------------------------------------------------------------- drawing
/// Claude logo spark (official SVG path, without the text). Box ≈ 0..127 × 0..125.
const CLAUDE_MARK: &str = "m54.375 118.75 1.75-7.75 2-10 1.625-8 1.5-9.875.875-3.25-.125-.25-.625.125-7.5 10.25L42.5 105.375l-9 9.5-2.125.875-3.75-1.875.375-3.5 2.125-3L42.5 91.5l7.5-9.875L54.875 76l-.125-.75h-.25l-33 21.5-5.875.75L13 95.125l.375-3.875 1.25-1.25 9.875-6.875 24.625-13.75.375-1.25-.375-.625h-1.25l-4.125-.25-14-.375-12.125-.5L5.75 65.75l-3-.625L0 61.375.25 59.5l2.5-1.625 3.625.25 7.875.625 11.875.75 8.625.5 12.75 1.375h2l.25-.875-.625-.5-.5-.5-12.375-8.25L23 42.5l-7-5.125-3.75-2.625-1.875-2.375-.75-5.25L13 23.375l4.625.375 1.125.25 4.625 3.625 9.875 7.625 13 9.625 1.875 1.5.875-.5V45.5l-.875-1.375-7-12.75-7.5-13L30.25 13l-.875-3.25q-.5-1.687-.5-3.75L32.75.75 34.875 0l5.25.75 2.125 1.875L45.5 10l5.125 11.625 8.125 15.75 2.375 4.75 1.25 4.25.5 1.375h.875V47l.625-9 1.25-10.875 1.25-14 .375-4 2-4.75 3.875-2.5 3 1.375 2.5 3.625-.375 2.25-1.375 9.625-3 15.125L72 44.125h1.125l1.25-1.375L79.5 36l8.625-10.75 3.75-4.25 4.5-4.75L99.25 14h5.375l3.875 5.875L106.75 26l-5.5 7-4.625 5.875L90 47.75l-4 7.125.375.5h.875l14.875-3.25 8.125-1.375 9.5-1.625 4.375 2 .5 2-1.75 4.25-10.25 2.5-12 2.375L82.75 66.5l-.25.125.25.375 8 .75 3.5.25h8.5l15.75 1.125 4.125 2.75 2.375 3.25-.375 2.625-6.375 3.125-8.5-2-20-4.75L83 72.5h-1v.5l5.75 5.625L98.125 88l13.125 12.125.625 3-1.625 2.5-1.75-.25-11.5-8.75-4.5-3.875-10-8.375h-.625v.875l2.25 3.375L96.375 107l.625 5.625-.875 1.75-3.25 1.125-3.375-.625-7.25-10L74.875 93.5l-6-10.125-.625.5-3.625 37.75L63 123.5l-3.75 1.5-3.125-2.375z";

/// Minimal SVG path reader (M L H V Q Z, absolute and relative). Q curves are approximated with 6 segments:
/// at 18 px they're indistinguishable.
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
                // After an M, following pairs are L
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

/// Cached text metrics: not recomputed every frame.
#[derive(Default)]
struct Caches {
    width: std::collections::HashMap<(usize, String), f32>,
    /// Text box offset so the cap height is centered. Keyed by format AND scale: it snaps to the physical
    /// pixel grid, and after a DPI change the old scale's left the baseline on a half pixel (blurry text)
    base: std::collections::HashMap<(usize, u32), f32>,
    /// Real ink box of a glyph: (left, top, width, height).
    ink: std::collections::HashMap<(usize, String), [f32; 4]>,
    /// Already laid-out texts (layout every frame was the biggest CPU cost)
    layouts: TwoGen<(usize, String), IDWriteTextLayout>,
    /// Solid and gradient brushes, tied to canvas `rt_key` (dropped if it changes)
    brushes: std::collections::HashMap<u32, ID2D1Brush>,
    grads: std::collections::HashMap<(u32, u32), ID2D1GradientStopCollection>,
    rt_key: RtKey,
}

/// Bounded cache in two generations: when the new one fills up, the old one is dropped, so what is
/// still in use survives (promoted on read) and a changing clock text can only waste one generation.
struct TwoGen<K, V> { new: std::collections::HashMap<K, V>, old: std::collections::HashMap<K, V> }

impl<K, V> Default for TwoGen<K, V> { fn default() -> Self { TwoGen { new: Default::default(), old: Default::default() } } }

impl<K: std::hash::Hash + Eq, V: Clone> TwoGen<K, V> {
    const CAP: usize = 128;
    fn get(&mut self, k: &K) -> Option<V> {
        if let Some(v) = self.new.get(k) { return Some(v.clone()); }
        let (k, v) = self.old.remove_entry(k)?;
        self.insert(k, v.clone());
        Some(v)
    }
    fn insert(&mut self, k: K, v: V) {
        if self.new.len() >= Self::CAP { self.old = std::mem::take(&mut self.new); }
        self.new.insert(k, v);
    }
}

#[cfg(test)]
mod two_gen_tests {
    #[test]
    fn bounded_and_keeps_what_is_used() {
        let mut c = super::TwoGen::<u32, u32>::default();
        for i in 0..1000 { c.insert(i, i); assert_eq!(c.get(&0), Some(0)); }
        assert!(c.new.len() + c.old.len() <= 2 * super::TwoGen::<u32, u32>::CAP);
        assert_eq!(c.get(&999), Some(999));
        assert_eq!(c.get(&5), None);
    }
}

struct Painter<'a> { rt: &'a ID2D1RenderTarget, dw: &'a IDWriteFactory, cache: &'a RefCell<Caches>, h: f32, s: f32 }

fn draw_eq(rt: &ID2D1RenderTarget, eq: &[f32; 5], x0: f32, cy: f32, b: &ID2D1Brush) {
    for (i, v) in eq.iter().enumerate() {
        let bh = (3.0 + v * 13.0).round(); // integer height: crisp, symmetric bars
        let bx = x0 + i as f32 * 4.8;
        unsafe { rt.FillRoundedRectangle(&rrect(rect(bx, cy - bh / 2.0, bx + 3.0, cy + bh / 2.0), 1.5), b); }
    }
}

fn fkey(f: &IDWriteTextFormat) -> usize { use windows::core::Interface; f.as_raw() as usize }

/// Common visible size of bar icons (DIP, the ink's larger side).
const ICON_PX: f32 = 16.0;

/// Scale bringing a glyph to `ICON_PX` by its larger side. Very flat ones (the arrow) are measured a bit
/// bigger so they don't look tiny; clamped so odd glyphs don't distort.
fn icon_norm(p: &Painter, f: &IDWriteTextFormat, g: &str) -> f32 {
    let [_, _, iw, ih] = p.ink(f, g);
    let (iw, ih) = (iw.max(0.1), ih.max(0.1));
    let flat = (iw / ih).max(ih / iw);
    let side = iw.max(ih) * if flat > 1.8 { 0.88 } else { 1.0 };
    // Optical tweak: magnifier, arrow and monitor are open strokes filling their box and look bigger
    // than battery or Wi-Fi at the same size
    let optical = match g { "\u{E721}" | "\u{E70D}" | "\u{E7F4}" => 0.86, _ => 1.0 };
    (ICON_PX / side).clamp(0.7, 1.5) * optical
}

/// The text with every digit replaced by «0» (the widest): to measure without jitter.
fn num_mask(s: &str) -> String { s.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect() }

/// Color packed in 32 bits (8 per channel): brush cache key.
fn pack(c: &D2D1_COLOR_F) -> u32 {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c.r) << 24) | (q(c.g) << 16) | (q(c.b) << 8) | q(c.a)
}

impl Painter<'_> {
    /// Brush caches are only valid for the canvas they were created with.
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
    /// Two-color gradient. Each stop collection is a texture, so they are shared by color: the overall
    /// opacity goes in the brush, or every step of a fade would make another one.
    fn gradient(&self, a: Vector2, b: Vector2, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> ID2D1Brush {
        self.check_rt();
        let top = c0.a.max(c1.a);
        let full = |c: D2D1_COLOR_F| D2D1_COLOR_F { a: if top > 0.0 { c.a / top } else { 1.0 }, ..c };
        let (c0, c1) = (full(c0), full(c1));
        let mut cache = self.cache.borrow_mut();
        if cache.grads.len() > 64 { cache.grads.clear(); }
        let col = cache.grads.entry((pack(&c0), pack(&c1))).or_insert_with(|| unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: c0 }, D2D1_GRADIENT_STOP { position: 1.0, color: c1 }];
            self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).unwrap()
        });
        unsafe {
            let g = self.rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: a, endPoint: b }, None, &*col).unwrap();
            g.SetOpacity(top);
            g.into()
        }
    }
    /// Text laid out once and reused (layout doesn't depend on the canvas).
    fn cached_layout(&self, fmt: &IDWriteTextFormat, s: &str) -> IDWriteTextLayout {
        let k = (fkey(fmt), s.to_string());
        if let Some(l) = self.cache.borrow_mut().layouts.get(&k) { return l; }
        let l = self.layout(fmt, s);
        self.cache.borrow_mut().layouts.insert(k, l.clone());
        l
    }
    /// Vertical gradient from `top` to `bottom`.
    fn vgrad(&self, top: f32, bottom: f32, c0: D2D1_COLOR_F, c1: D2D1_COLOR_F) -> ID2D1Brush {
        self.gradient(Vector2 { X: 0.0, Y: top }, Vector2 { X: 0.0, Y: bottom }, c0, c1)
    }
    /// Diagonal gradient (avatar).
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
    /// Top of the text box so half the cap height falls at the center.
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
            // the baseline lands on an exact physical row
            ((self.h / 2.0 + cap / 2.0) * self.s).round() / self.s - baseline
        };
        self.cache.borrow_mut().base.insert(key, v);
        v
    }
    /// Ink box of a glyph, to center icons and single letters to the pixel.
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
        // Snap to the physical grid: no half pixels, crisper text
        let x = (x * self.s).round() / self.s;
        // Same box as before (4000 × 100) but with the cached layout: DrawText redid it every time
        let lay = self.cached_layout(fmt, s);
        unsafe {
            if let Some(sb) = shadow {
                self.rt.DrawTextLayout(Vector2 { X: x, Y: y + 1.0 }, &lay, sb, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            // Without shadow emojis render in color (with it, the color font would paint the shadow too)
            let opt = if shadow.is_none() { D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT } else { D2D1_DRAW_TEXT_OPTIONS_NONE };
            self.rt.DrawTextLayout(Vector2 { X: x, Y: y }, &lay, b, opt);
        }
    }
    /// Text with its cap height centered on the bar: all share a baseline.
    fn text(&self, fmt: &IDWriteTextFormat, s: &str, x: f32, b: &ID2D1Brush, shadow: Option<&ID2D1Brush>) {
        self.draw_at(fmt, s, x, self.text_top(fmt), b, shadow);
    }
    /// Glyph centered by its ink in a box of width `w` starting at `x`.
    fn glyph(&self, fmt: &IDWriteTextFormat, g: &str, x: f32, w: f32, b: &ID2D1Brush, shadow: Option<&ID2D1Brush>) {
        let [l, t, iw, ih] = self.ink(fmt, g);
        let y = ((self.h / 2.0 - ih / 2.0 - t) * self.s).round() / self.s;
        self.draw_at(fmt, g, x + (w - iw) / 2.0 - l, y, b, shadow);
    }
    /// Width of text with changing digits (clock, countdown, percents): measured with all digits as «0».
    /// In Segoe UI Variable «1» is narrower, and measuring the real text made things shift a pixel each tick.
    fn width_num(&self, fmt: &IDWriteTextFormat, s: &str) -> f32 { self.width(fmt, &num_mask(s)) }
    fn snap(&self, v: f32) -> f32 { (v * self.s).round() / self.s }
    /// Pill with edges on exact physical pixels and a true 1 px stroke.
    fn pill(&self, r: D2D_RECT_F, fill: &ID2D1Brush, border: Option<&ID2D1Brush>) { self.pill_r(r, fill, border, None) }
    /// Same, with another radius (the «rounded» island).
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
    /// Album art clipped to a circle (`radius` = None) or rounded square.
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
                // Shared GPU device; keeps its contents, so only the equalizer can be redrawn
                g.target = canvas::CompCanvas::new(hwnd, scale);
                // Every bitmap belongs to its surface: with a new one, old ones fail every EndDraw
                g.art = None; g.avatar = None; g.hud_bmp = None; g.shelf_bmps = (u64::MAX, Vec::new());
            }
            let Some(rt) = g.target.clone() else { return };
            let media = MEDIA.lock().unwrap().clone();
            // Upload the art to the GPU only when it changes
            if let Some(m) = &media {
                if g.art.as_ref().map(|a| a.0) != Some(m.art_ver) {
                    let mut tint = None;
                    g.art = ART.lock().unwrap().as_ref().filter(|a| a.0 == m.art_ver).and_then(|(v, bytes)| {
                        tint = Some(art_tint(bytes));
                        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                        rt.CreateBitmap(D2D_SIZE_U { width: ART_PX, height: ART_PX }, Some(bytes.as_ptr() as _), ART_PX * 4, &bp).ok().map(|b| (*v, b))
                    });
                    // New art: pops in and the island takes its color
                    match tint { Some(t) => { if t != g.art_tint { g.art_at = Instant::now(); } g.art_tint = t; } None => g.art_tint = [1.0; 3] }
                }
            }

            let w = (rc.right - rc.left) as f32 / scale;
            let h = BAR_H;
            let p = Painter { rt: &rt, dw: &g.dwrite, cache: &g.wcache, h, s: scale };
            let mut eq_rect = None;
            // ---- Palette (measured against the reference) ----
            // Bar ink: white on dark backgrounds, near-black on light ones (crossfaded); the island is always white.
            let bk = BAR_INK.with(|c| {
                // With the solid bar (maximized window) the background is dark: white ink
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
            // Text shadow: dark with white ink, a very soft light halo with dark ink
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
            // Glass: vertical gradient (lighter at the top) + edge lit at the top. With dark ink, pills
            // are light glass
            let mx = |a: f32, b: f32| a + (b - a) * bk;
            let glass = p.vgrad(py, pb, rgba(mx(0.16, 0.98), mx(0.17, 0.98), mx(0.19, 0.99), mx(0.66, 0.62)), rgba(mx(0.05, 0.93), mx(0.055, 0.93), mx(0.065, 0.95), mx(0.70, 0.66)));
            let edge = p.vgrad(py, pb, ic(0.20), ic(0.06));
            let (sy, sb) = (py + 3.0, pb - 3.0); // 24-high sub-pills
            let sub_fill = p.vgrad(sy, sb, ic(0.09), ic(0.045));
            let sub_edge = p.vgrad(sy, sb, ic(0.16), ic(0.05));
            // Island light edge: its brightness, that of the chosen glass
            let kb = glass_theme::current().border();
            let isl_edge = p.vgrad(py, pb, rgba(1.0, 1.0, 1.0, (0.14 * kb).min(1.0)), rgba(1.0, 1.0, 1.0, 0.03 * kb));

            // ---- Animation clock: one step per frame, with clamped dt (no jump after being idle)
            let now = Instant::now();
            let dt = crate::card::step((now - g.last_frame).as_secs_f32().min(1.0 / 30.0));
            g.last_frame = now;
            let mut animating = ink_moving;
            let mut born = std::mem::take(&mut g.born);
            let mut seen: Vec<&'static str> = Vec::new();
            // Optional item appearing: returns 0..1 (fade and width)
            let mut appear = |key: &'static str, animating: &mut bool| -> f32 {
                seen.push(key);
                let t0 = *born.entry(key).or_insert(now);
                let k = ease_out(t0.elapsed().as_secs_f32() / 0.30);
                if k < 1.0 { *animating = true; }
                k
            };
            // Reduced motion (Windows «Animation effects» off): nothing slides, shrinks or bounces; only
            // fades remain
            let reduced = deskv3::reduced();
            // Bar entrance at startup: drops 6 px and fades in
            let intro = if reduced { 1.0 } else { ease_out(g.t0.elapsed().as_secs_f32() / 0.45) };
            if intro < 1.0 { animating = true; }
            let base = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -(1.0 - intro) * 6.0 };

            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            rt.SetTransform(&base);
            // The bar on a screen not being used, dimmed (as in macOS)
            {
                let to = if hwnd != bar_hwnd() && !displays::others().is_empty() { displays::DIM_LEVELS[displays::dim()].1 } else { 1.0 };
                let d = to - g.dim_k;
                if d.abs() > 0.004 { g.dim_k += d * (1.0 - (-dt / 0.2).exp()); animating = true; } else { g.dim_k = to; }
            }
            popup::push_alpha(&rt, intro * g.dim_k);

            // Soft top-to-bottom shadow so text reads on any background
            let vk = baritems::VEILS[baritems::veil()].1;
            if vk > 0.0 {
                let a = ((0.30 * (1.0 - bk) + 0.22 * bk) * vk).min(0.85);
                // Accent tint: the accent hue pulled towards the background ink (dark or light) so text
                // stays readable
                let (r, g2, b) = if baritems::veil_color() == 1 {
                    let c = profiles::accent(1.0);
                    let m = |v: f32| v * 0.55 + bk * 0.45;
                    (m(c.r), m(c.g), m(c.b))
                } else { (bk, bk, bk) };
                let veil = p.vgrad(0.0, h, rgba(r, g2, b, a), rgba(r, g2, b, 0.0));
                rt.FillRectangle(&rect(-1.0, -8.0, w + 1.0, h), &veil);
            }
            // With a maximized window the bar turns solid and joins it (like macOS with fullscreen apps);
            // transparent again over the desktop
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

            // ============ LEFT: macOS menu style (no pill, text on the bar) ============
            // Loose Windows logo, where the apple would be
            let mut x = 14.0;
            let (sq, gap) = (6.3_f32, 1.4_f32);
            let logo_w = sq * 2.0 + gap;
            let l0 = p.snap(x + 6.0);
            let t0 = p.snap(cy - logo_w / 2.0);
            // Each edge on an exact physical pixel: four equal, crisp squares
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let l = p.snap(l0 + dx * (sq + gap));
                let t = p.snap(t0 + dy * (sq + gap));
                let (r, b) = (p.snap(l + sq), p.snap(t + sq));
                rt.FillRoundedRectangle(&rrect(rect(l, t + 1.0, r, b + 1.0), 0.8), &shadow);
                rt.FillRoundedRectangle(&rrect(rect(l, t, r, b), 0.8), &white);
            }
            hits.push((rect(x - 2.0, sy, x + logo_w + 14.0, sb), Act::Logo));
            x += logo_w + 26.0;
            // What goes on the left (the app name by default) starts here: painted with the right side
            let left_x0 = x;
            let (white, soft, dim, shadow) = (isl_white.clone(), isl_soft.clone(), isl_dim.clone(), isl_shadow.clone());
            let sh = Some(&shadow);
            // ============ REACTIVE CENTRAL ISLAND: music, timer and notices (volume, brightness, charger) ============
            let ytm_red = p.brush(rgba(1.0, 0.0, 0.2, 1.0));
            let orange = p.brush(rgba(1.0, 0.62, 0.22, 1.0));
            let green = p.brush(rgba(0.30, 0.85, 0.45, 1.0));
            let red = p.brush(rgba(1.0, 0.36, 0.33, 1.0));
            // YouTube Music logo: red circle, white ring and play triangle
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
                        canvas::fill_geometry(&rt, &tri, &white);
                    }
                }
            };
            let hud = live::current();
            // Thumbnail of the last capture (uploaded to the GPU once)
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
            // The stopwatch takes the timer's place when there's none
            let stopwatch = if timer.is_none() { timers::stopwatch() } else { None };
            let call = live::CALL.lock().unwrap().clone();
            let dl = live::DL.lock().unwrap().clone();
            let act = activity::current();
            // The timer (and the call) repaint every second while running
            if (timer.is_some() || stopwatch.is_some() || call.is_some()) != g.count_on {
                g.count_on = timer.is_some() || stopwatch.is_some() || call.is_some();
                if g.count_on { SetTimer(Some(hwnd), TIMER_COUNT, 1000, None); } else { let _ = KillTimer(Some(hwnd), TIMER_COUNT); }
            }
            // Repaint right when the notice expires
            if let Some(until) = (*live::HUD.lock().unwrap()).map(|x| x.1) {
                let ms = until.saturating_duration_since(now).as_millis() as u32 + 30;
                SetTimer(Some(hwnd), TIMER_HUD, ms, None);
            }
            let mode = match (hud, &media, timer) {
                (Some(hh), _, _) => Mode::Hud(hh),
                // A call overrides music and the timer (as on the iPhone)
                _ if call.is_some() => Mode::Call,
                // An activity (`glassbar activity`) was requested on purpose: it goes before music
                _ if act.is_some() => Mode::Act,
                (None, Some(_), _) => Mode::Media,
                (None, None, Some(_)) => Mode::Timer,
                (None, None, None) if stopwatch.is_some() => Mode::Timer,
                // Download in progress: when there's no music or timer (always announced at start)
                (None, None, None) if dl.is_some() => Mode::Dl,
                (None, None, None) if !live::SHELF.lock().unwrap().is_empty() => Mode::Shelf,
                _ => Mode::Idle,
            };
            if mode.key() != g.isl_mode.key() { g.isl_prev = Some(g.isl_mode); g.isl_mode_at = now; }
            g.isl_mode = mode;
            let mode_k = ease_out(g.isl_mode_at.elapsed().as_secs_f32() / 0.24);
            if mode_k >= 1.0 { g.isl_prev = None; } else { animating = true; }
            // Notice bar: slides to the new value
            let hud_target = match hud.or(g.last_hud) {
                Some(live::Hud::Volume(v, m)) => if m { 0.0 } else { v },
                Some(live::Hud::Bright(b)) => b,
                Some(live::Hud::Power(pc, _)) | Some(live::Hud::LowBat(pc)) | Some(live::Hud::Claude(pc)) | Some(live::Hud::Codex(pc)) | Some(live::Hud::Mem(pc)) | Some(live::Hud::Cpu(pc)) | Some(live::Hud::Disk(pc)) => pc as f32 / 100.0,
                Some(live::Hud::Full) => 1.0,
                _ => 0.0,
            };
            if (g.hud_val - hud_target).abs() > 0.002 { g.hud_val += (hud_target - g.hud_val) * (1.0 - (-dt / 0.07).exp()); animating = true; } else { g.hud_val = hud_target; }
            // The island color fades smoothly towards the art's
            {
                let k = 1.0 - (-dt / 0.35).exp();
                let mut moving = false;
                for i in 0..3 { let d = g.art_tint[i] - g.tint_now[i]; if d.abs() > 0.004 { g.tint_now[i] += d * k; moving = true; } else { g.tint_now[i] = g.art_tint[i]; } }
                if moving { animating = true; }
            }
            // Pop of new art and volume bar "swell" on change; play/pause button pops on state change
            let playing_now = media.as_ref().is_some_and(|m| m.playing);
            if g.play_state.0 != playing_now { g.play_state = (playing_now, now); }
            let play_pop = { let e = g.play_state.1.elapsed().as_secs_f32(); if e < 0.35 && !reduced { animating = true; 0.6 + 0.4 * ease_back(e / 0.35) } else { 1.0 } };
            let art_pop = { let e = g.art_at.elapsed().as_secs_f32(); if e < 0.45 && !reduced { animating = true; 0.72 + 0.28 * ease_back(e / 0.45) } else { 1.0 } };
            let bump = live::VOL_BUMP.lock().unwrap().map(|t| t.elapsed().as_secs_f32()).filter(|e| *e < 0.4 && !reduced).map(|e| { animating = true; 1.0 - ease_out(e / 0.4) }).unwrap_or(0.0);
            // Desktop dots: the active pill slides into place
            if let Some(live::Hud::Desk(i, _)) = hud {
                let tx = (i as f32 - 1.0) * 12.0;
                if g.desk_x < -0.5 { g.desk_x = (live::DESK_FROM.load(Ordering::Relaxed).max(1) as f32 - 1.0) * 12.0; }
                let d = tx - g.desk_x;
                if d.abs() > 0.2 && !reduced { g.desk_x += d * (1.0 - (-dt / 0.06).exp()); animating = true; } else { g.desk_x = tx; }
            } else if g.isl_prev.is_none() { g.desk_x = -1.0; }

            // Island slot: the free center between the app name and the first right icon (measured last frame),
            // with margin and camera/mic dots, so the island doesn't slide under the right icons.
            let room = {
                let dots = [live::CAM.load(Ordering::Relaxed), live::MIC.load(Ordering::Relaxed), live::focus().is_some()].iter().filter(|x| **x).count() as f32 * 10.0
                    + if live::RECORDING.lock().unwrap().is_some() { 46.0 } else { 0.0 };
                let sides: Vec<(f32, f32)> = g.hits.iter().filter(|(_, a)| a.on_bar()).map(|(r, _)| (r.left, r.right)).collect();
                island_room(w, &sides, 12.0 + dots)
            };
            // Widths (compact, expanded) of each mode
            let count = timer.map(|(l, _)| live::mmss(l)).or(stopwatch.map(|(s, _)| live::mmss(s))).unwrap_or_default();
            let count_w = if count.is_empty() { 0.0 } else { p.width_num(&g.f.title, &count) };
            let ctrl_w = 3.0 * 26.0;
            let (title, artist) = media.as_ref().map(|m| (trunc(&m.title, 34), trunc(&m.artist, 22))).unwrap_or_default();
            // With synced lyrics on, the current line takes the artist's place
            let artist = media.as_ref().and_then(|m| {
                let (pos, dur) = media_secs(m.playing)?;
                lyrics::line(&m.title, &m.artist, pos, dur).map(|l| trunc(&l, 40))
            }).unwrap_or(artist);
            // If it doesn't fit, title and artist are cut with «…» to the remaining width (artist yields first)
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
            let media_compact = if timer.is_some() || stopwatch.is_some() { 4.0 + 22.0 + 12.0 + count_w + 13.0 } else { 4.0 + 22.0 + 12.0 + 22.0 + 13.0 };
            let timer_compact = 12.0 + 16.0 + 10.0 + count_w + 14.0;
            let pomo = live::POMO.load(Ordering::Relaxed);
            let timer_lbl: String = match pomo { 1 => i18n::t("Concentración").into(), 2 => i18n::t("Descanso").into(), _ if stopwatch.is_some() => i18n::t("Cronómetro").into(), _ => timers::label() };
            let timer_lbl = timer_lbl.as_str();
            let pomo_dots = if pomo != 0 { 4.0 * 7.0 + 6.0 } else { 0.0 };
            let timer_full = timer_compact + p.width(&g.f.small, timer_lbl) + 8.0 + pomo_dots + 30.0;
            const HUD_W: f32 = 250.0;
            // File shelf: icons uploaded to the GPU only on change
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
            // Call: green icon and time; on hover, the app and the mic button
            let call_txt = call.as_ref().map(|c| live::mmss(c.2.elapsed().as_secs() as u32)).unwrap_or_default();
            let call_name = call.as_ref().map(|c| trunc(&c.0, 24)).unwrap_or_default();
            let call_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &call_txt) + 14.0;
            let call_full = call_compact + p.width(&g.f.small, &call_name) + 10.0 + 26.0 + 6.0;
            // Download: arrow and amount; on hover, name, speed and a moving bar
            let dl_amt = dl.as_ref().map(|d| live::human_bytes(d.1 as f64)).unwrap_or_default();
            let dl_info = dl.as_ref().map(|d| format!("{} · {}/s", trunc(&d.0, 26), live::human_bytes(d.2 as f64))).unwrap_or_default();
            let dl_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &dl_amt) + 14.0;
            let dl_full = (dl_compact + p.width_num(&g.f.small, &dl_info) + 16.0).max(dl_compact + 120.0);
            // Activity: the percent (or title if unknown); on hover, title and its bar
            let act_amt = act.as_ref().map(|a| a.1.map(|p| format!("{}%", (p * 100.0).round() as u32)).unwrap_or_else(|| trunc(&a.0, 18))).unwrap_or_default();
            let act_info = act.as_ref().filter(|a| a.1.is_some()).map(|a| trunc(&a.0, 30)).unwrap_or_default();
            let act_compact = 12.0 + 16.0 + 10.0 + p.width_num(&g.f.title, &act_amt) + 14.0;
            let act_full = (act_compact + p.width(&g.f.small, &act_info) + 16.0).max(act_compact + 120.0);
            let hud_dots = |h: live::Hud| match h { live::Hud::Desk(_, t) => 14.0 + t as f32 * 12.0, live::Hud::Face(_) => 14.0 + 2.0 * 12.0, live::Hud::Mem(_) | live::Hud::Cpu(_) => 26.0, _ => 0.0 };
            // Notice parts with text cut with «…» if it doesn't fit the island slot
            let hud_fit = |h: live::Hud| -> (&'static str, String, bool) {
                let (gl, l, bar) = hud_parts(h);
                let fixed = if bar { 38.0 + 16.0 + 84.0 + 10.0 + p.width(&g.f.title, "100%") + 14.0 } else { 38.0 + 18.0 + hud_dots(h) };
                let l = if p.width(&g.f.title, &l) > room - fixed { card::ellipsize(&l, (room - fixed).max(24.0), |s| p.width(&g.f.title, s)) } else { l };
                (gl, l, bar)
            };
            let mode_size = |m: Mode| -> (f32, f32) {
                let (c, f) = match m { Mode::Idle => (0.0, 0.0), Mode::Shelf => (shelf_compact, shelf_full), Mode::Call => (call_compact, call_full), Mode::Dl => (dl_compact, dl_full), Mode::Act => (act_compact, act_full), Mode::Media => (media_compact, media_full), Mode::Timer => (timer_compact, timer_full), Mode::Hud(h) => {
                    let (_, l, bar) = hud_fit(h);
                    // With bar: text + gap + bar (84) + gap + percent, so they never overlap
                    let w = if bar { (38.0 + p.width(&g.f.title, &l) + 16.0 + 84.0 + 10.0 + p.width(&g.f.title, "100%") + 14.0).max(HUD_W) } else { (38.0 + p.width(&g.f.title, &l) + 18.0 + hud_dots(h)).max(170.0) }; (w, w) } };
                // Never wider than its slot (whatever doesn't fit is clipped by the island)
                (c.min(room), f.min(room).max(c.min(room)))
            };
            let (compact_w, full_w) = mode_size(mode);
            // The charging flash needs frames while visible
            if matches!(hud, Some(live::Hud::Power(_, true) | live::Hud::LowBat(_) | live::Hud::Mic(true) | live::Hud::Mem(_) | live::Hud::Net(false))) { animating = true; }
            // Pressing the island sinks it slightly (tactile feedback)
            let pressed_k = if g.pressed.is_some_and(|a| a.in_island()) && g.isl_hover { 0.965 } else { 1.0 };
            // Expanded and playing: repaint every second so progress advances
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
            // Soft spring: fast at first, braking on arrival, as in macOS; and one with a hint of overshoot
            // (like the Dynamic Island)
            let d = g.isl_target - g.isl_w;
            // With reduced motion, the new width at once (contents change with their fade)
            if reduced || (d.abs() < 0.3 && g.isl_v.abs() < 6.0) { g.isl_w = g.isl_target; g.isl_v = 0.0; } else {
                let (k, c) = (380.0_f32, 2.0 * 380.0_f32.sqrt() * 0.68);
                g.isl_v += (k * d - c * g.isl_v) * dt;
                g.isl_w += g.isl_v * dt;
                animating = true;
            }
            // Without music or notices the island disappears: shrinks to 0 and fades
            let iw = g.isl_w.max(0.0);
            let pill_a = (iw / 26.0).clamp(0.0, 1.0);
            // Timer end: the island shakes like an alarm (every 1.6 s while visible)
            let shake = if hud == Some(live::Hud::TimerDone) && !reduced {
                animating = true;
                let ph = g.isl_mode_at.elapsed().as_secs_f32() % 1.6;
                if ph < 0.55 { (ph * 42.0).sin() * 7.0 * (1.0 - ph / 0.55) } else { 0.0 }
            } else { 0.0 };
            // Swipe to change song: the island nudges that way and comes back
            let nudge = { let e = g.nudge.1.elapsed().as_secs_f32(); if e < 0.4 && !reduced { animating = true; g.nudge.0 * 9.0 * (e / 0.4 * std::f32::consts::PI).sin() * (1.0 - e / 0.4) } else { 0.0 } };
            // Placement: centered (like the notch), or attached to the left or right items
            let ix = match baritems::island_place() {
                0 => ((w - iw) / 2.0).round(),
                side => {
                    let (mut left_end, mut right_start) = (60.0_f32, w - 60.0);
                    for (r, a) in &g.hits {
                        if !a.on_bar() { continue; }
                        if r.right < w / 2.0 { left_end = left_end.max(r.right); } else if r.left > w / 2.0 { right_start = right_start.min(r.left); }
                    }
                    (if side == 1 { left_end + 18.0 } else { right_start - 18.0 - iw }).round()
                }
            } + shake + nudge;
            let ir = rect(ix, py, ix + iw, pb);
            g.isl_rect = ir;
            // 0 = compact, 1 = fully expanded (by the current actual width)
            let open_t = |m: Mode| { let (c, f) = mode_size(m); if f > c + 1.0 { ((iw - c) / (f - c)).clamp(0.0, 1.0) } else { 0.0 } };
            // The card mirrors the island as-is: tell it how expanded it is
            card::ISL_OPEN.store(match mode { Mode::Media | Mode::Timer => open_t(mode), _ => 0.0 }.to_bits(), Ordering::Relaxed);
            card::ISL_MODE.store(match mode { Mode::Idle => 0, Mode::Media => 1, Mode::Timer => 2, Mode::Shelf => 3, Mode::Hud(_) => 4, Mode::Call => 5, Mode::Dl | Mode::Act => 6 }, Ordering::Relaxed);
            // With the card open, it paints the island (here we only keep measuring)
            let card_owns = card::owns_island();
            // While resizing it stretches a bit vertically (like the Dynamic Island morphing)
            let sq = if reduced { 0.0 } else { (g.isl_v.abs() / 2200.0).min(1.0) * 2.5 };
            let ir_draw = rect(ir.left, ir.top - sq, ir.right, ir.bottom + sq);
            if pill_a > 0.01 && !card_owns {
                popup::push_alpha(&rt, pill_a);
                let shape = (baritems::island_shape() == 1).then_some(9.0_f32);
                let border = baritems::island_border();
                // Playing: the island edge glows with the art's color
                if !border { p.pill_r(ir_draw, &black, None, shape); }
                else if mode == Mode::Media && media.as_ref().is_some_and(|m| m.playing) {
                    let tn = g.tint_now;
                    let te = p.vgrad(py, pb, rgba(tn[0], tn[1], tn[2], 0.42), rgba(tn[0], tn[1], tn[2], 0.08));
                    p.pill_r(ir_draw, &black, Some(&te), shape);
                } else if let Some(col) = match mode {
                    Mode::Hud(live::Hud::LowBat(_) | live::Hud::Net(false) | live::Hud::Mic(true)) => Some((1.0, 0.36, 0.33)),
                    Mode::Hud(live::Hud::TimerDone | live::Hud::Mem(_) | live::Hud::Cpu(_) | live::Hud::Disk(_)) => Some((1.0, 0.62, 0.22)),
                    Mode::Timer if timer.is_some_and(|(l, _)| l <= 10) && live::POMO.load(Ordering::Relaxed) == 0 => Some((1.0, 0.36, 0.33)),
                    _ => None,
                } {
                    // Alerts: the edge breathes with the notice's color
                    animating = true;
                    let beat = 0.5 + 0.5 * (g.t0.elapsed().as_secs_f32() * 3.2).sin();
                    let eb = p.vgrad(py, pb, rgba(col.0, col.1, col.2, 0.30 + 0.40 * beat), rgba(col.0, col.1, col.2, 0.10 + 0.15 * beat));
                    p.pill_r(ir_draw, &black, Some(&eb), shape);
                } else { p.pill_r(ir_draw, &black, Some(&isl_edge), shape); }
                popup::pop_layer(&rt);
            }
            rt.PushAxisAlignedClip(&rect(ix + 1.0, py, ix + iw - 1.0, pb), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let animating_cell = std::cell::Cell::new(false);
            // (the Codex logo for the island notice, created earlier: inside the island it's only read)
            if !g.logos.contains_key(&assistants::Ia::Codex) { let l = assistants::logo(&g.factory, assistants::Ia::Codex); g.logos.insert(assistants::Ia::Codex, l); }
            let draw_mode = |m: Mode, a: f32, live: bool, hits: &mut Vec<(D2D_RECT_F, Act)>, eq_rect: &mut Option<D2D_RECT_F>| {
                if a <= 0.01 { return; }
                popup::push_alpha(&rt, a);
                // As in the Dynamic Island: new content grows from the center with a soft bounce, the
                // outgoing shrinks a bit while fading
                let sc = (if reduced { 1.0 } else if live { 0.86 + 0.14 * ease_back(mode_k) } else { 1.0 - 0.10 * (1.0 - a) }) * pressed_k;
                let icx = ix + iw / 2.0;
                let cmat = Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: icx * (1.0 - sc) + base.M31, M32: cy * (1.0 - sc) + base.M32 };
                rt.SetTransform(&cmat);
                match m {
                    // Nothing to show: no island
                    Mode::Idle => {}
                    Mode::Media => if let Some(mi) = &media {
                        let t = open_t(Mode::Media);
                        let ax = ix + 4.0;
                        match &g.art {
                            // Round art (like a record), popping in on song change
                            Some((_, bmp)) => { let s = 22.0 * art_pop; p.art(bmp, ax + (22.0 - s) / 2.0, cy - s / 2.0, s, None) }
                            None => yt_logo(ax + 11.0, cy, 10.0),
                        }
                        // Compact: equalizer (or the countdown if a timer runs); fades as it opens
                        if t < 0.5 {
                            let fade = 1.0 - t * 2.0;
                            if timer.is_some() || stopwatch.is_some() {
                                let ob = p.brush(rgba(1.0, 0.62, 0.22, fade));
                                p.text(&g.f.title, &count, ix + iw - 13.0 - count_w, &ob, None);
                            } else {
                                let bx0 = ix + iw - 13.0 - 22.0;
                                // Equalizer in the art's color (like the Dynamic Island)
                                let tn = g.tint_now;
                                let wb = p.brush(rgba(tn[0], tn[1], tn[2], 0.96 * fade));
                                draw_eq(&rt, &g.eq, bx0, cy, &wb);
                                if t == 0.0 && live && a >= 1.0 { *eq_rect = Some(rect(bx0 - 1.0, sy, bx0 + 24.0, sb)); }
                            }
                        }
                        // Expanded: title, artist and controls (dimmed if the app doesn't allow them)
                        if t > 0.35 {
                            let k = ((t - 0.35) / 0.65).clamp(0.0, 1.0);
                            let wa = p.brush(rgba(1.0, 1.0, 1.0, 0.96 * k));
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.52 * k));
                            let off = p.brush(rgba(1.0, 1.0, 1.0, 0.25 * k));
                            let tx = ax + 22.0 + 10.0 - (1.0 - k) * 10.0;
                            p.text(&g.f.title, &title, tx, &wa, None);
                            let tw = p.width(&g.f.title, &title);
                            if !artist.is_empty() { p.text(&g.f.small, &artist, tx + tw + 8.0, &da, None); }
                            // Song progress: a hairline under the title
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
                            // Art and title: bring the player to front
                            if t > 0.9 && live { hits.push((rect(ix, py, ix + iw - 4.0 - ctrl_w, pb), Act::OpenPlayer)); }
                        }
                        // Compact: a click pauses or resumes
                        if live { hits.push((ir, Act::Island)); }
                    },
                    Mode::Timer => {
                        let t = open_t(Mode::Timer);
                        // Progress ring (like the Dynamic Island timer): empties as time passes
                        let (rcx, rr) = (ix + 20.0, 7.5);
                        // Break in green; the last 10 s of a normal timer in red
                        let last10 = pomo == 0 && timer.is_some_and(|(l, _)| l <= 10);
                        let tc = if pomo == 2 { (0.30, 0.85, 0.45) } else if last10 { (1.0, 0.36, 0.33) } else { (1.0, 0.62, 0.22) };
                        let orange = p.brush(rgba(tc.0, tc.1, tc.2, 1.0));
                        let ring_bg = p.brush(rgba(tc.0, tc.1, tc.2, 0.25));
                        rt.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy }, radiusX: rr, radiusY: rr }, &ring_bg, 2.2, None);
                        // The stopwatch goes around the ring once per minute
                        let ring = timer.map(|(l, t)| l as f32 / t.max(1) as f32).or(stopwatch.map(|(s, _)| 1.0 - (s % 60) as f32 / 60.0));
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
                        // Seconds roll up on change, like the iPhone timer
                        if g.timer_roll.borrow_mut().draw(&p, &rt, &cmat, &g.f.title, &count, ix + iw - 14.0 - count_w, sy, sb, &orange, None) { animating_cell.set(true); }
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.6 * k));
                            let lx = ix + 12.0 + 16.0 + 10.0;
                            p.text(&g.f.small, timer_lbl, lx, &da, None);
                            // Pomodoro: four dots, one per focus block in the set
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
                        // The arrow drops and returns, like macOS's downloads icon. Only expanded (continuous frames):
                        // compact repaints once a second and the arrow jumped; still with reduced motion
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
                            // Bar with unknown end: a streak of light sweeping it again and again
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
                                    // Unknown end: a streak of light sweeping it (still with reduced motion)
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
                        // Phone icon is static: it used to pulse with the clock, but the call island repaints only
                        // once a second so its opacity jumped (flicker)
                        p.glyph(&g.f.icon_s, "\u{E717}", ix + 12.0, 16.0, &green, None);
                        let cw = p.width_num(&g.f.title, &call_txt);
                        // Compact: time on the right; expanded, it slides next to the icon and leaves room for the app
                        let (x_c, x_o) = (ix + iw - 14.0 - cw, ix + 12.0 + 16.0 + 10.0);
                        p.text(&g.f.title, &call_txt, x_c + (x_o - x_c) * t, &green, None);
                        if t > 0.3 {
                            let k = ((t - 0.3) / 0.7).clamp(0.0, 1.0);
                            let da = p.brush(rgba(1.0, 1.0, 1.0, 0.7 * k));
                            p.text(&g.f.small, &call_name, ix + 12.0 + 16.0 + 10.0 + cw + 10.0, &da, None);
                            // Mic: mute or unmute (red when muted)
                            let mx = ix + iw - 6.0 - 26.0;
                            let mb = if muted { p.brush(rgba(1.0, 0.36, 0.33, k)) } else { p.brush(rgba(1.0, 1.0, 1.0, 0.96 * k)) };
                            p.glyph(&g.f.icon_s, if muted { "\u{F781}" } else { "\u{E720}" }, mx, 26.0, &mb, None);
                            if t > 0.9 && live { hits.push((rect(mx + 1.0, sy + 1.0, mx + 25.0, sb - 1.0), Act::CallMic)); }
                        }
                        if live { hits.push((ir, Act::CallOpen)); }
                    }
                    Mode::Shelf => {
                        // Compact: icon and count; on hover, the files (click = open) and an X to clear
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
                            // Share (to phone via Phone Link, Nearby Share…) and clear
                            let xs = xx - 4.0 - 26.0;
                            p.glyph(&g.f.icon_s, "\u{E72D}", xs, 26.0, &white, None);
                            if t > 0.9 && live { hits.push((rect(xs + 1.0, sy + 1.0, xs + 25.0, sb - 1.0), Act::ShelfShare)); }
                            p.glyph(&g.f.icon_s, "\u{E711}", xx, 26.0, &dim, None);
                            if t > 0.9 && live { hits.push((rect(xx + 1.0, sy + 1.0, xx + 25.0, sb - 1.0), Act::ShelfClear)); }
                            popup::pop_layer(&rt);
                        }
                        // The rest of the shelf island opens its tab on the card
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
                        // The icon pops in (grows with a small bounce)
                        let pop = if live && !reduced { 0.55 + 0.45 * ease_back(mode_k) } else { 1.0 };
                        let (icx, icy) = (ix + 21.0, cy);
                        rt.SetTransform(&Matrix3x2 { M11: pop, M12: 0.0, M21: 0.0, M22: pop, M31: icx * (1.0 - pop) + base.M31, M32: icy * (1.0 - pop) + base.M32 });
                        // Capture: its thumbnail instead of the icon
                        let shot_bmp = if matches!(hh, live::Hud::Shot) { g.hud_bmp.as_ref().map(|b| b.1.clone()) } else { None };
                        if let Some(bmp) = shot_bmp {
                            rt.SetTransform(&cmat);
                            p.art(&bmp, ix + 8.0, cy - 11.0, 22.0, Some(5.0));
                        } else if let live::Hud::Color(c) = hh {
                            // Eyedropper: a drop of the picked color with a thin ring
                            let (r, gg, b) = (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0);
                            let e = D2D1_ELLIPSE { point: Vector2 { X: icx, Y: icy }, radiusX: 8.0, radiusY: 8.0 };
                            rt.FillEllipse(&e, &p.brush(rgba(r, gg, b, 1.0)));
                            rt.DrawEllipse(&e, &p.brush(rgba(1.0, 1.0, 1.0, 0.35)), 1.2, None);
                        } else if matches!(hh, live::Hud::Copied) {
                            // Copied: a green circle and a check drawn in one stroke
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
                            if let Some(ps) = g.logos.get(&assistants::Ia::Codex) { draw_logo(&rt, ps, &white); }
                        } else if matches!(hh, live::Hud::Claude(_)) {
                            if let Some(geo) = &g.claude_geo {
                                let k = 15.0 / 125.0;
                                let m0 = Matrix3x2 { M11: pop * k, M12: 0.0, M21: 0.0, M22: pop * k, M31: icx * (1.0 - pop) + base.M31 + pop * (icx - 63.5 * k), M32: icy * (1.0 - pop) + base.M32 + pop * (icy - 62.5 * k) };
                                rt.SetTransform(&m0);
                                canvas::fill_geometry(&rt, geo, &white);
                            }
                        } else {
                            // Alert notices: the icon pulses softly
                            let alert = matches!(hh, live::Hud::LowBat(_) | live::Hud::Mic(true) | live::Hud::Mem(_) | live::Hud::Cpu(_) | live::Hud::Net(false) | live::Hud::TimerDone);
                            if alert {
                                let beat = 0.55 + 0.45 * (g.t0.elapsed().as_secs_f32() * 5.5).cos().abs();
                                popup::push_alpha(&rt, beat);
                                p.glyph(&g.f.icon_s, gl, ix + 12.0, 18.0, icon_b, None);
                                popup::pop_layer(&rt);
                            } else { p.glyph(&g.f.icon_s, gl, ix + 12.0, 18.0, icon_b, None); }
                        }
                        rt.SetTransform(&cmat);
                        // The text slides in slightly from the left
                        let slide = if live && !reduced { (1.0 - mode_k) * -6.0 } else { 0.0 };
                        p.text(&g.f.title, &lbl, ix + 38.0 + slide, &white, None);
                        // Memory: small radial ring filling to the usage % (hud_val is already animated)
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
                            // The number follows the bar as it slides (counts instead of jumping)
                            let pct = format!("{}%", (g.hud_val.clamp(0.0, 1.0) * 100.0).round() as i32);
                            let pw = p.width(&g.f.title, "100%");
                            let tr = ix + iw - 14.0;
                            p.text(&g.f.title, &pct, tr - p.width(&g.f.title, &pct), &white, None);
                            let (bl, br) = (tr - pw - 10.0 - 84.0, tr - pw - 10.0);
                            let track = p.brush(rgba(1.0, 1.0, 1.0, 0.18));
                            // On volume change the bar swells briefly, like the macOS HUD
                            let bh = 2.5 + if matches!(hh, live::Hud::Volume(..)) { 1.6 * bump } else { 0.0 };
                            rt.FillRoundedRectangle(&rrect(rect(bl, cy - bh, br, cy + bh), bh), &track);
                            let fx = bl + (br - bl) * g.hud_val.clamp(0.0, 1.0);
                            if fx > bl + 0.5 { rt.FillRoundedRectangle(&rrect(rect(bl, cy - bh, fx.max(bl + bh * 2.0), cy + bh), bh), fill_b); }
                            // Charging: a flash runs along the bar, like the iPhone charging animation
                            if matches!(hh, live::Hud::Power(_, true)) && fx > bl + 8.0 {
                                let ph = (g.t0.elapsed().as_secs_f32() * 0.9).fract();
                                let sx = bl - 18.0 + (fx - bl + 36.0) * ph;
                                let sh2 = p.brush(rgba(1.0, 1.0, 1.0, 0.55));
                                rt.PushAxisAlignedClip(&rect(bl, cy - 3.0, fx, cy + 3.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                                rt.FillRoundedRectangle(&rrect(rect(sx - 6.0, cy - 2.5, sx + 6.0, cy + 2.5), 2.5), &sh2);
                                rt.PopAxisAlignedClip();
                            }
                        }
                        // Desktop faces: two dots and the pill slides to the new one
                        if let live::Hud::Face(icons) = hh {
                            let x0 = ix + iw - 16.0 - 2.0 * 12.0 + 6.0;
                            let faint = p.brush(rgba(1.0, 1.0, 1.0, 0.28));
                            for j in 0..2 { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x0 + j as f32 * 12.0, Y: cy }, radiusX: 3.0, radiusY: 3.0 }, &faint); }
                            let k = if live && !reduced { popup::ease_out(mode_k) } else { 1.0 };
                            let (from, to) = if icons { (0.0, 12.0) } else { (12.0, 0.0) };
                            let ax = x0 + from + (to - from) * k;
                            rt.FillRoundedRectangle(&rrect(rect(ax - 6.0, cy - 3.0, ax + 6.0, cy + 3.0), 3.0), &white);
                        }
                        // Desktops: one dot per desktop and a pill sliding to the current one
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
                popup::pop_layer(&rt);
            };
            // Previous content fades out while the new one comes in
            if !card_owns {
                if let Some(pm) = g.isl_prev { draw_mode(pm, 1.0 - mode_k, false, &mut hits, &mut eq_rect); }
                draw_mode(mode, mode_k, true, &mut hits, &mut eq_rect);
            }
            if animating_cell.get() { animating = true; }
            // Empty island with Vistazo on: its slot in the bar center opens it
            if mode == Mode::Idle && !card_owns && card::glance_on() { hits.push((rect(w / 2.0 - 70.0, py, w / 2.0 + 70.0, pb), Act::Glance)); }
            rt.PopAxisAlignedClip();
            // Privacy dots (as in macOS) beside the island: green = camera, orange = microphone
            let mut dx = ir.right + 9.0;
            for (on, key, br) in [(live::CAM.load(Ordering::Relaxed), "cam", &green), (live::MIC.load(Ordering::Relaxed), "mic", &orange)] {
                if !on { continue; }
                let k = appear(key, &mut animating);
                let e = D2D1_ELLIPSE { point: Vector2 { X: dx, Y: cy }, radiusX: 3.2 * k, radiusY: 3.2 * k };
                rt.FillEllipse(&e, br);
                dx += 10.0;
            }
            // Screen recording: red dot and elapsed time
            if let Some(since) = *live::RECORDING.lock().unwrap() {
                let k = appear("graba", &mut animating);
                let e = D2D1_ELLIPSE { point: Vector2 { X: dx, Y: cy }, radiusX: 3.4 * k, radiusY: 3.4 * k };
                rt.FillEllipse(&e, &p.brush(rgba(1.0, 0.27, 0.23, 1.0)));
                p.text(&g.f.small, &live::mmss(since.elapsed().as_secs() as u32), dx + 7.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.75 * k)), None);
                dx += 46.0;
            }
            // Focus: a small lilac moon beside the island while it lasts
            if live::focus().is_some() {
                let k = appear("enfoque", &mut animating);
                popup::push_alpha(&rt, k);
                p.glyph(&g.f.icon_s, "\u{E708}", dx - 4.0, 12.0, &p.brush(rgba(0.72, 0.64, 1.0, 1.0)), None);
                popup::pop_layer(&rt);
            }
            let _ = (&glass, &edge, &soft, &dim, &sub_fill, &sub_edge);

            let (white, soft, dim, shadow) = (bar_white.clone(), bar_soft.clone(), bar_dim.clone(), bar_shadow.clone());
            let sh = Some(&shadow);
            // ============ SIDES: what goes on each side, in order (Settings → Menu bar) ============
            // Between neighbours the larger margin applies (so the default order lands where it always did).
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
            // Bluetooth: None if there's no radio or it's hidden; dimmed with the radio off
            let bt = bluetooth::bar();
            let bt_conn = bt.is_some_and(|b| b.1);
            let tray_open = tray::is_open();
            let wthr = *WEATHER.lock().unwrap();
            // Claude weekly usage as text right of its icon (e.g. "36%"); the percent counts up instead of jumping
            if let Some((pct, _)) = g.usage {
                let d = pct - g.usage_disp;
                if d.abs() < 0.5 { g.usage_disp = pct; } else { g.usage_disp += d * (1.0 - (-dt / 0.22).exp()); animating = true; }
            }
            let usage_txt = g.usage.map(|_| format!("{}%", g.usage_disp.round() as i32));
            // AI assistants show only while they're open
            let ia_of = |i: It| match i { It::Claude => Some(assistants::Ia::Claude), It::Codex => Some(assistants::Ia::Codex), It::Gemini => Some(assistants::Ia::Gemini), It::OpenCode => Some(assistants::Ia::OpenCode), _ => None };
            let ia_txt = |ia: assistants::Ia| -> Option<String> { if ia == assistants::Ia::Claude { usage_txt.clone().filter(|_| assistants::options().claude_usage) } else { assistants::text(ia) } };
            // Bar scripts: their titles (empty if none)
            let stit = scripts::titles();
            // Network speed and CPU (None if neither is on the bar)
            let net_cpu_txt = baritems::usage().map(baritems::usage_texts);
            // Keyboard language and virtual desktop (only if there's more than one of each)
            let (kbd_txt, esc_n) = if lay.shown(It::Keyboard) || lay.shown(It::Desktops) { live::bar_context() } else { (None, None) };
            let esc_txt = esc_n.map(|(i, _)| i.to_string());
            // Power, night light and VPN (only if one is on the bar); «Now playing» as text (for those who
            // don't want the island) and Bluetooth battery
            let now_playing = if lay.shown(It::NowPlaying) { MEDIA.lock().unwrap().as_ref().map(|m| {
                let t = if m.artist.is_empty() { m.title.clone() } else { format!("{} · {}", m.title, m.artist) };
                if t.chars().count() > 28 { t.chars().take(27).collect::<String>().trim_end().to_string() + "…" } else { t }
            }) } else { None };
            let bt_bat = bt.filter(|b| b.1).and_then(|_| bluetooth::lowest_battery()).map(|b| format!("{b}%"));
            let ci_run = if lay.shown(It::Ci) { ci::LAST.lock().unwrap().clone() } else { None };
            let qt = if lay.shown(It::PowerMode) || lay.shown(It::NightLight) || lay.shown(It::Vpn) { quick_toggles::state() } else { quick_toggles::State::default() };
            let avail = |i: It| lay.shown(i) && match i { It::Scripts => stit.iter().any(|t| !t.is_empty()), It::Weather => wthr.is_some(), It::Bluetooth => bt.is_some(), It::Battery => bat.is_some(), It::Net | It::Sys => net_cpu_txt.is_some(), It::Keyboard => kbd_txt.is_some(), It::Desktops => esc_txt.is_some(), It::PowerMode => qt.power_mode.is_some(), It::NightLight => qt.night_light.is_some(), It::Vpn => !qt.vpns.is_empty(), It::NowPlaying => now_playing.is_some(), It::Ci => ci_run.is_some(), _ => ia_of(i).is_none_or(assistants::is_open) };
            let app = g.app_name.clone();
            // Active window title, in grey after the name (optional)
            let title = if baritems::title() { active_title(&app) } else { None };
            let tit_w = title.as_deref().map_or(0.0, |t| p.width(&g.f.mid, t) + 12.0);
            let clock = clock_text();
            let user = g.user.clone();
            let temp = wthr.map(|wt| format!("{}°C", wt.temp.round() as i32)).unwrap_or_default();
            // (item, width, margin, appearance 0..1)
            let mut measure = |s: Slot, animating: &mut bool| -> (Slot, f32, f32, f32) {
                match s {
                    Slot::Caffeine => (s, 34.0, 0.0, 1.0),
                    Slot::It(i) => match i {
                        It::App => (s, p.width(&g.f.app, &app) + tit_w, 18.0, 1.0),
                        It::Scripts => (s, stit.iter().filter(|t| !t.is_empty()).map(|t| p.width(&g.f.bold, t) + 20.0).sum::<f32>() - 4.0, 4.0, 1.0),
                        It::Clock => (s, p.width_num(&g.f.bold, &clock), 26.0, 1.0),
                        // Text width rounded to steps of 12 so neighbours don't jitter with each measure
                        It::Keyboard => (s, p.width(&g.f.bold, kbd_txt.as_deref().unwrap_or("")) + 16.0, 4.0, 1.0),
                        It::Desktops => (s, 30.0, 4.0, 1.0),
                        // Separator: a thin line; space: an icon-wide gap
                        It::Sep1 | It::Sep2 => (s, 1.0, 6.0, 1.0),
                        It::Spacer => (s, 22.0, 0.0, 1.0),
                        It::NowPlaying => (s, p.width(&g.f.mid, now_playing.as_deref().unwrap_or("")) + 26.0, 6.0, 1.0),
                        It::Bluetooth => (s, 34.0 + bt_bat.as_deref().map_or(0.0, |t| p.width_num(&g.f.bold, t) + 1.0), 0.0, 1.0),
                        It::Net | It::Sys => {
                            let tw = net_cpu_txt.as_ref().map_or(0.0, |(r, c)| if i == It::Net { p.width_num(&g.f.bold, r) } else { c.iter().map(|t| p.width_num(&g.f.bold, t) + USAGE_ICON).sum::<f32>() + 10.0 });
                            (s, ((tw + 4.0) / 12.0).ceil() * 12.0 + 12.0, 6.0, 1.0)
                        }
                        It::User => (s, 28.0 + p.width(&g.f.mid, &user), 22.0, 1.0),
                        It::Weather => {
                            let k = appear("weather", animating);
                            let chip_w = 9.0 + 14.0 + 5.0 + p.width_num(&g.f.bold, &temp) + 10.0;
                            (s, chip_w * k, 8.0 * k, k)
                        }
                        // Fades in opening its slot; the text (usage, tokens) too
                        It::Claude | It::Codex | It::Gemini | It::OpenCode => {
                            let ia = ia_of(i).unwrap_or(assistants::Ia::Claude);
                            let ki = appear(ia_keys(ia).0, animating);
                            match ia_txt(ia) {
                                Some(t) => { let kt = appear(ia_keys(ia).1, animating); (s, (34.0 + (p.width_num(&g.f.bold, &t) + 1.0) * kt) * ki, 0.0, ki) }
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
            // The caffeine cup (when on) goes at the right side's tip facing the center
            let right: Vec<_> = live::caffeine_on().then_some(Slot::Caffeine).into_iter()
                .chain(lay.right.iter().copied().filter(|i| avail(*i)).map(Slot::It))
                .map(|s| measure(s, &mut animating)).collect();
            // If there's no room for the island (at least 170 + margins), drop network speed, then CPU
            let mut left = left;
            let mut right = right;
            let width_of = |v: &Vec<(Slot, f32, f32, f32)>| v.iter().map(|e| e.1 + e.2).sum::<f32>();
            for to_drop in [It::NowPlaying, It::Net, It::Sys] {
                if left_x0 + width_of(&left) > w / 2.0 - 100.0 { left.retain(|e| e.0 != Slot::It(to_drop)); }
                if w - 11.0 - width_of(&right) < w / 2.0 + 100.0 { right.retain(|e| e.0 != Slot::It(to_drop)); }
            }
            // Left edge of each: the left side grows rightwards from the logo; the right side, leftwards from the edge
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
                            // Active app name in bold: opens its menu (hide, quit…). On app change the old name
                            // fades and the new one comes in from slightly below.
                            let k = ease_out(g.app_at.elapsed().as_secs_f32() / 0.22);
                            if k < 1.0 {
                                animating = true;
                                let old = g.app_prev.clone();
                                let lift = if reduced { 0.0 } else { 4.0 };
                                popup::push_alpha(&rt, 1.0 - k);
                                rt.SetTransform(&Matrix3x2 { M32: base.M32 - k * lift, ..base });
                                p.text(&g.f.app, &old, lx, &white, sh);
                                popup::pop_layer(&rt);
                                rt.SetTransform(&Matrix3x2 { M32: base.M32 + (1.0 - k) * lift, ..base });
                                popup::push_alpha(&rt, k);
                                p.text(&g.f.app, &app, lx, &white, sh);
                                popup::pop_layer(&rt);
                                rt.SetTransform(&base);
                            } else {
                                p.text(&g.f.app, &app, lx, &white, sh);
                            }
                            if let Some(t) = &title {
                                p.text(&g.f.mid, t, lx + iw - tit_w + 12.0, &p.brush(rgba(1.0, 1.0, 1.0, 0.6)), sh);
                            }
                            hits.push((rect(lx - 9.0, sy, lx + iw + 9.0, sb), Act::AppMenu));
                            continue;
                        }
                        It::Clock => {
                            // On minute change the changing characters roll: old goes up and out, new comes from below
                            if g.clock_roll.draw(&p, &rt, &base, &g.f.bold, &clock, lx, sy, sb, &white, sh) { animating = true; }
                            hits.push((rect(lx - 8.0, sy, lx + iw + 8.0, sb), Act::Clock));
                            continue;
                        }
                        It::User => {
                            p.text(&g.f.mid, &user, lx + 28.0, &white, sh);
                            // Windows account photo; if none, a circle with the initial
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
                            // Fades in and its slot opens gradually (no jumps for the rest); revealed from the
                            // side facing the screen edge
                            let Some(wt) = wthr else { continue };
                            let chip_w = if k > 0.0 { iw / k } else { 0.0 };
                            let on_right = lx > w / 2.0;
                            let cx0 = if on_right { lx + iw - chip_w } else { lx };
                            rt.PushAxisAlignedClip(&rect(lx, 0.0, lx + iw, h), D2D1_ANTIALIAS_MODE_ALIASED);
                            popup::push_alpha(&rt, k);
                            p.pill(rect(cx0, sy, cx0 + chip_w, sb), &sub_fill, Some(&sub_edge));
                            weather::draw_icon(&rt, &p, &g.f.icon_s, cx0 + 8.0, 0.0, 16.0, h, wt.code, wt.is_day, &white);
                            if g.temp_roll.draw(&p, &rt, &base, &g.f.bold, &temp, cx0 + 28.0, sy, sb, &white, None) { animating = true; }
                            popup::pop_layer(&rt);
                            rt.PopAxisAlignedClip();
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Weather));
                            continue;
                        }
                        It::Scripts => {
                            // One after another, each with its highlight and menu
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
                        It::Keyboard => {
                            let Some(t) = &kbd_txt else { continue };
                            p.text(&g.f.bold, t, lx + 8.0, &white, sh);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Keyboard));
                            continue;
                        }
                        It::Sep1 | It::Sep2 => {
                            rt.FillRectangle(&rect(p.snap(lx), cy - 8.0, p.snap(lx) + 1.0 / scale, cy + 8.0), &p.brush(rgba(1.0, 1.0, 1.0, 0.32)));
                            continue;
                        }
                        It::Spacer => continue,
                        It::NowPlaying => {
                            let Some(t) = &now_playing else { continue };
                            let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                            p.glyph(&g.f.icon_s, if playing { "\u{E8D6}" } else { "\u{E769}" }, lx + 2.0, 14.0, &white, sh);
                            p.text(&g.f.mid, t, lx + 22.0, &white, sh);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::NowPlaying));
                            continue;
                        }
                        It::Desktops => {
                            // Desktop number in a rounded box, like a key
                            let Some(t) = &esc_txt else { continue };
                            let (bx, bw, bh) = (lx + 6.0, 18.0, 16.0);
                            let rr = D2D1_ROUNDED_RECT { rect: rect(bx, cy - bh / 2.0, bx + bw, cy + bh / 2.0), radiusX: 4.0, radiusY: 4.0 };
                            rt.DrawRoundedRectangle(&rr, &white, 1.3, None);
                            let tw = p.width_num(&g.f.small, t);
                            p.text(&g.f.small, t, bx + (bw - tw) / 2.0, &white, None);
                            hits.push((rect(lx, sy, lx + iw, sb), Act::Desktops));
                            continue;
                        }
                        It::Net | It::Sys => {
                            let Some((red, figures)) = &net_cpu_txt else { continue };
                            // Stuck to the side facing the screen edge, like the clock
                            let tw = if i == It::Net { p.width_num(&g.f.bold, red) } else { figures.iter().map(|t| p.width_num(&g.f.bold, t) + USAGE_ICON).sum::<f32>() + 10.0 };
                            let mut tx = if lx > w / 2.0 { lx + iw - 6.0 - tw } else { lx + 6.0 };
                            if i == It::Net {
                                p.text(&g.f.bold, red, tx, &white, sh);
                            } else {
                                // Chip for the CPU and a memory module for RAM, each with its figure
                                for (gl, t) in ["\u{E950}", "\u{EEA0}"].iter().zip(figures) {
                                    p.glyph(&g.f.icon_s, gl, tx - 1.0, 16.0, &white, sh);
                                    tx += USAGE_ICON;
                                    p.text(&g.f.bold, t, tx, &white, sh);
                                    tx += p.width_num(&g.f.bold, t) + 10.0;
                                }
                            }
                            hits.push((rect(lx, sy, lx + iw, sb), if i == It::Net { Act::NetUse } else { Act::SysUse }));
                            continue;
                        }
                        It::Desktop => Act::Desktop,
                        It::PowerMode => Act::PowerMode,
                        It::NightLight => Act::NightLight,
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
                // Status icons (34-wide slots). Inactive ones (offline, Claude closed) are dimmed.
                let (gl, on): (String, bool) = match act {
                    Act::Desktop => ("\u{E7F4}".into(), true),
                    Act::Bluetooth => ("\u{E702}".into(), bt.is_some_and(|b| b.0)),
                    Act::Wifi => (net_g.into(), net_ok),
                    Act::Battery => (bat_glyph.clone().unwrap_or_default(), true),
                    // Down arrow (the panel opens downwards); rotates 180° when open
                    Act::Tray => ("\u{E70D}".into(), true),
                    Act::Search => ("\u{E721}".into(), true),
                    Act::Caffeine => ("\u{EC32}".into(), true),
                    // Leaf (efficiency), bolt (performance) or gauge (balanced)
                    Act::PowerMode => (match qt.power_mode { Some(0) => "\u{EC0A}", Some(2) => "\u{E945}", _ => "\u{EC4A}" }.into(), true),
                    // Moon; dimmed when off
                    Act::NightLight => ("\u{E708}".into(), qt.night_light == Some(true)),
                    // Shield; dimmed when none is connected
                    Act::Vpn => ("\u{EA18}".into(), qt.vpns.iter().any(|v| v.1)),
                    // Running (arrows), success (check) or failure (cross)
                    Act::Ci => (match &ci_run { Some(r) if r.running() => "\u{E895}", Some(r) if r.succeeded() => "\u{E73E}", _ => "\u{E711}" }.into(), true),
                    _ => (String::new(), true),
                };
                let ib = if on { &white } else { &off_b };
                let rx = lx;
                let mut hit_r = rx + 30.0;
                if let Some(ia) = act.ia() {
                    // The whole assistant fades in (k); its text with its own
                    popup::push_alpha(&rt, k);
                    if let Some(t) = ia_txt(ia) {
                        let kt = appear(ia_keys(ia).1, &mut animating);
                        let tw = p.width_num(&g.f.bold, &t);
                        rt.PushAxisAlignedClip(&rect(rx + 30.0, 0.0, rx + 31.0 + tw * kt + 2.0, h), D2D1_ANTIALIAS_MODE_ALIASED);
                        popup::push_alpha(&rt, kt);
                        p.text(&g.f.bold, &t, rx + 31.0, ib, sh);
                        popup::pop_layer(&rt);
                        rt.PopAxisAlignedClip();
                        hit_r = rx + 31.0 + tw * kt + 4.0;
                    }
                    if ia != assistants::Ia::Claude {
                        if !g.logos.contains_key(&ia) { let l = assistants::logo(&g.factory, ia); g.logos.insert(ia, l); }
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
                        popup::pop_layer(&rt);
                    } else {
                    // Official Claude logo (SVG path), at 17 DIP
                    if g.claude_geo.is_none() { g.claude_geo = claude_geometry(&g.factory); }
                    if let Some(geo) = &g.claude_geo {
                        // Filled and spiky: at 15.5 DIP it weighs the same as the 16 DIP glyphs
                        let size = ICON_PX - 0.5;
                        let k = size / 125.0;
                        let (cx, cyy) = (rx + 17.0, cy);
                        let tx = p.snap(cx - 63.5 * k);
                        let ty = p.snap(cyy - 62.5 * k);
                        let m = |dy: f32| Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: tx, M32: ty + dy + base.M32 };
                        rt.SetTransform(&m(1.0));
                        canvas::fill_geometry(&rt, geo, &shadow);
                        rt.SetTransform(&m(0.0));
                        canvas::fill_geometry(&rt, geo, ib);
                        rt.SetTransform(&base);
                    }
                    popup::pop_layer(&rt);
                    }
                } else if act == Act::Battery && bat_mode == baritems::Bat::Number {
                    // Just the percent (with a small bolt before it while charging)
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
                        // The percent right of the icon, like Claude usage
                        let t = bat_txt.clone().unwrap_or_default();
                        p.text(&g.f.bold, &t, rx + 31.0, ib, sh);
                        hit_r = rx + iw + 3.0;
                    }
                    // Pressed: the icon shrinks a bit, like a physical button
                    let mut sc = if g.pressed == Some(act) && g.hover == Some(act) { 0.86 } else { 1.0 };
                    // Same visible size for all: each Segoe Fluent glyph has its own box (arrow small, battery
                    // wide…), so scale by real ink
                    sc *= icon_norm(&p, &g.f.icon, &gl);
                    // The Bluetooth glyph is tall and narrow: slightly smaller so it weighs like the rest
                    if act == Act::Bluetooth { sc *= 0.84; }
                    // The caffeine cup grows in with a small bounce
                    if act == Act::Caffeine && !reduced { let k = appear("caffeine", &mut animating); sc *= 0.4 + 0.6 * ease_back(k); }
                    // If the icon changes (battery rising, Wi-Fi signal, offline…), the old one fades and the new
                    // one pops in
                    let mo = g.morph.entry(act).or_insert_with(|| Morph { prev: gl.clone(), cur: gl.clone(), at: now - Duration::from_secs(5) });
                    if mo.cur != gl { mo.prev = std::mem::replace(&mut mo.cur, gl.clone()); mo.at = now; }
                    let mk = (mo.at.elapsed().as_secs_f32() / 0.32).min(1.0);
                    let fading = if mk < 1.0 && mo.prev != mo.cur { animating = true; if !reduced { sc *= 0.78 + 0.22 * ease_back(mk); } Some((mo.prev.clone(), mk)) } else { None };
                    let (pcx, pcy) = (rx + 17.0, cy);
                    // The hidden-icons arrow rotates smoothly as its panel opens and closes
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
                            popup::pop_layer(&rt);
                            rt.SetTransform(&base);
                            popup::push_alpha(&rt, 1.0 - ease_out(*k * 1.6));
                            p.glyph(&g.f.icon, old, rx, 34.0, ib, sh);
                            popup::pop_layer(&rt);
                        }
                        None => p.glyph(&g.f.icon, &gl, rx, 34.0, ib, sh),
                    }
                    rt.SetTransform(&base);
                    // A hidden icon wants attention (new notice): blue dot by the arrow
                    if act == Act::Tray && !tray_open && trayhost::needs_attention() {
                        let e = D2D1_ELLIPSE { point: Vector2 { X: pcx + 7.5, Y: pcy - 7.0 }, radiusX: 3.0, radiusY: 3.0 };
                        rt.FillEllipse(&e, &p.brush(crate::profiles::accent(1.0)));
                    }
                    // Bluetooth with a device connected: a discreet dot below, in the icon's color
                    if act == Act::Bluetooth && bt_conn {
                        let e = D2D1_ELLIPSE { point: Vector2 { X: pcx + 5.5, Y: pcy + 6.5 }, radiusX: 1.7, radiusY: 1.7 };
                        rt.FillEllipse(&e, ib);
                    }
                }
                hits.push((rect(rx + 4.0, sy, hit_r, sb), act));
            }
            let _ = &sep;
            let _ = &hover_b;

            // ---- Animated highlights: hover, pressed and open (menu or panel)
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
            // The hover glow is ONE pill sliding between buttons (soft spring) instead of fading out on one
            // and in on the next
            let hover_r = g.hover.filter(|a| !a.in_island()).and_then(|a| hits.iter().find(|(_, x)| *x == a).map(|(r, _)| *r));
            {
                let (gr, ga) = g.glide;
                let ta = if hover_r.is_some() { 0.13 } else { 0.0 };
                let tr = hover_r.unwrap_or(gr);
                // If it wasn't visible, it appears in place (with reduced motion it never slides)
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
                // Turns on fast and off a bit slower, as in macOS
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

            popup::pop_layer(&rt);
            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
            // What's no longer drawn fades in again if it reappears
            born.retain(|k, _| seen.contains(k));
            g.born = born;
            g.hits = hits;
            // The fast equalizer repaint paints opaque black untransformed: only valid with the island still and
            // whole (with no box, the timer asks for a full paint).
            g.eq_visible = eq_rect.is_some();
            if intro < 1.0 || pill_a < 1.0 || nudge != 0.0 || shake != 0.0 || pressed_k != 1.0 { eq_rect = None; }
            g.eq_rect = eq_rect;
            if animating { crate::vsync::animate(hwnd, TIMER_FX); }
            // If the frame fails (device lost, resume), retry at once with a new canvas: the bar used to stay
            // empty or stale until the next event
            if let Err(e) = rt.end_draw() { log_draw_fail("barra", &e); g.target = None; g.art = None; g.avatar = None; crate::vsync::animate(hwnd, TIMER_FX); }
        });
        eco(hwnd);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Advances the equalizer with the audio device's real peak.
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

/// Redraws only the equalizer bars. Returns false if a full repaint is needed.
fn paint_eq() -> bool {
    GFX.with(|g| {
        let mut g = g.borrow_mut();
        let Some(g) = g.as_mut() else { return false };
        if g.hover == Some(Act::Island) { return false; }
        let (Some(rt), Some(r)) = (g.target.clone(), g.eq_rect) else { return false };
        unsafe {
            let black: ID2D1Brush = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 1.0), None).unwrap().into();
            // Same color as the full paint (the art's): this fast repaint used to draw it white and the
            // equalizer flickered between both colors
            let tn = g.tint_now;
            let bars: ID2D1Brush = rt.CreateSolidColorBrush(&rgba(tn[0], tn[1], tn[2], 0.96), None).unwrap().into();
            rt.BeginDraw();
            rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            rt.FillRectangle(&r, &black);
            draw_eq(&rt, &g.eq, r.left + 1.0, BAR_H / 2.0, &bars);
            rt.PopAxisAlignedClip();
            if let Err(e) = rt.end_draw() { log_draw_fail("barra (eq)", &e); g.target = None; return false; }
        }
        true
    })
}

/// Account photo already loaded by the bar (also used by the control center).
pub(crate) fn avatar_pixels() -> Option<Vec<u8>> { GFX.with(|g| g.borrow().as_ref().and_then(|g| g.avatar_px.clone())) }

/// If you change the photo in Settings > Accounts, the bar picks it up.
fn refresh_avatar() {
    let path = sys::account_picture(64);
    // Path + modified time: UserImage.jpg keeps its name when the photo changes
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

/// Active window title (cleaned), read at most twice per second.
fn active_title(app: &str) -> Option<String> {
    static C: Mutex<Option<(Instant, isize, Option<String>)>> = Mutex::new(None);
    let fg = LAST_FG.load(Ordering::Relaxed);
    let mut c = C.lock().unwrap();
    if let Some((t, h, v)) = c.as_ref() { if *h == fg && t.elapsed() < Duration::from_millis(500) { return v.clone(); } }
    let v = if sys::demo() { Some("Notas de la reunión.txt".to_string()) } else {
        let mut b = [0u16; 256];
        let n = unsafe { GetWindowTextW(HWND(fg as *mut _), &mut b) };
        baritems::clean_title(&String::from_utf16_lossy(&b[..n.max(0) as usize]), app)
    };
    *c = Some((Instant::now(), fg, v.clone()));
    v
}

fn refresh_foreground() {
    check_maxed(bar_hwnd());
    let fg = unsafe { GetForegroundWindow() };
    // No window of the bar itself (menus, control center) counts as the active app
    if fg.0.is_null() || sys::window_pid(fg) == std::process::id() { return; }
    LAST_FG.store(fg.0 as isize, Ordering::Relaxed);
    alt_drag::round_corners(fg);
    GFX.with(|g| {
        if let Some(g) = g.borrow_mut().as_mut() {
            if let Some(n) = app_name_of(fg) {
                // App change: keep the old name for the crossfade
                if n != g.app_name { g.app_prev = std::mem::replace(&mut g.app_name, n); g.app_at = Instant::now(); }
            }
        }
    });
}

/// Does the active window cover its whole monitor (video, game, F11)? The desktop doesn't count.
fn real_fullscreen() -> bool { fullscreen_on(main_bar()) }

/// Is a fullscreen app on bar `ar`'s screen?
fn fullscreen_on(bar: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == main_bar() || is_other_bar(fg) || sys::is_shell_window(fg) { return false; }
        // A normal MAXIMIZED window (with title bar) is never fullscreen even if it covers the monitor: it
        // happens right when Windows forgets the bar's space (e.g. on sleep) and would hide the bar forever.
        let style = GetWindowLongW(fg, GWL_STYLE) as u32;
        if IsZoomed(fg).as_bool() && style & WS_CAPTION.0 == WS_CAPTION.0 { return false; }
        let mut r = RECT::default();
        if GetWindowRect(fg, &mut r).is_err() { return false; }
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        // A fullscreen video on ANOTHER screen doesn't hide the bar
        if mon != MonitorFromWindow(bar, MONITOR_DEFAULTTONEAREST) { return false; }
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return false; }
        let m = mi.rcMonitor;
        r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
    }
}

/// Hides the bar only for a real fullscreen app; shows it again as soon as there's none.
fn sync_fullscreen(hwnd: HWND) {
    let full = real_fullscreen();
    if FULLSCREEN.swap(full, Ordering::Relaxed) == full { return; }
    unsafe {
        if full {
            // Fully out: hidden and not topmost, it neither covers nor receives clicks
            let _ = KillTimer(Some(hwnd), TIMER_KEEP);
            let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW);
        } else {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            // Repainted now: its surface holds what it showed when hidden (minutes-old clock, app and island)
            // and that flashed briefly on return
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = UpdateWindow(hwnd);
            // Leaving fullscreen (games changing resolution…) may have lost the reserved space
            if !reserved_ok(hwnd) { reserve(hwnd); }
        }
    }
}

/// Win+D and "show desktop" hide topmost windows: show it again.
fn keep_visible() {
    // With a fullscreen app the bar stays hidden: never fight for topmost
    if FULLSCREEN.load(Ordering::Relaxed) { return; }
    // "Show desktop" also hides the widgets: they go back over the wallpaper
    desk::restack();
    dock::keep_visible();
    keep_others();
    let bar = main_bar();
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

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, time: u32) {
    if event == EVENT_SYSTEM_CAPTURESTART { basket::mouse_down(); return; }
    // Secure desktop switch (lock/unlock, UAC): on return, request the space again
    if event == EVENT_SYSTEM_DESKTOPSWITCH {
        unsafe { SetTimer(Some(main_bar()), TIMER_RESERVE, 1200, None); }
        return;
    }
    if event == EVENT_OBJECT_NAMECHANGE && (id_object != 0 || hwnd != unsafe { GetForegroundWindow() }) { return; }
    if event == EVENT_SYSTEM_FOREGROUND { watch_titles(hwnd); desk::forget_app_rects(); faces::desktop_active(unsafe { GetForegroundWindow() }, time); live::context_poke(); }
    // An assistant may have been opened or closed
    assistants::poke();
    if event == EVENT_SYSTEM_FOREGROUND { sync_fullscreen(main_bar()); guard_others(); follow_focus(hwnd); }
    if event == EVENT_SYSTEM_FOREGROUND && sys::is_shell_window(hwnd) {
        keep_visible();
        // Windows hides windows in several phases: reassert for ~1 s
        KEEP_LEFT.store(8, Ordering::Relaxed);
        unsafe { SetTimer(Some(main_bar()), TIMER_KEEP, 120, None); }
    }
    let name = || GFX.with(|g| g.borrow().as_ref().map(|g| g.app_name.clone()));
    let before = name();
    refresh_foreground();
    if event == EVENT_SYSTEM_FOREGROUND { dock::poke(); }
    // A new title (a terminal's spinner, a page loading) only matters if it changed the app's name
    if event == EVENT_SYSTEM_FOREGROUND || before != name() { unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }
}

/// Title changes are only reported for the active window's process: listening to every process woke the bar
/// for each name that changed anywhere.
fn watch_titles(fg: HWND) {
    thread_local! { static HOOK: std::cell::Cell<(u32, isize)> = const { std::cell::Cell::new((0, 0)) }; }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)); }
    let (old, h) = HOOK.get();
    if pid == old && h != 0 { return; }
    unsafe {
        if h != 0 { let _ = UnhookWinEvent(HWINEVENTHOOK(h as _)); }
        let n = if pid == 0 || pid == std::process::id() { 0 } else { SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, None, Some(win_event), pid, 0, WINEVENT_OUTOFCONTEXT).0 as isize };
        HOOK.set((pid, n));
    }
}

unsafe fn wndproc_bar(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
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
                // One more animation frame (painting asks again while something moves)
                if wp.0 == TIMER_ECO { let _ = KillTimer(Some(hwnd), TIMER_ECO); late_echo(); return LRESULT(0); }
                if wp.0 == TIMER_COLLAPSE || wp.0 == TIMER_FX || wp.0 == TIMER_HUD || wp.0 == TIMER_PROG {
                    vsync::stop(hwnd, wp.0);
                    no_echo(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                    return LRESULT(0);
                }
                if wp.0 == TIMER_RESERVE { let _ = KillTimer(Some(hwnd), TIMER_RESERVE); displays::invalidate(); other_bars(); dock::check_display(); sync_fullscreen(hwnd); if !FULLSCREEN.load(Ordering::Relaxed) { reserve(hwnd); } return LRESULT(0); }
                if wp.0 == TIMER_GUARD { wallpaper::drop_idle(); news_img::park_idle(); guard(hwnd); check_maxed(hwnd); faces::desktop_active(GetForegroundWindow(), 0); if vsync::just_settled() { desk::trim_gpu(); } return LRESULT(0); }
                if wp.0 == autohide::TIMER { autohide::tick(hwnd, (BAR_H * scale_of(hwnd)).round() as i32); return LRESULT(0); }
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
                    // No equalizer visible (expanded island, notice, timer): no repaint needed
                    if !GFX.with(|g| g.borrow().as_ref().is_some_and(|g| g.eq_visible)) { return LRESULT(0); }
                    if paint_eq() { return LRESULT(0); }
                } else {
                    if wp.0 == TIMER_TICK { let t = GetLocalTime(); SetTimer(Some(hwnd), TIMER_TICK, next_tick_ms(t.wSecond, t.wMilliseconds), None); }
                    refresh_foreground(); refresh_avatar(); sync_fullscreen(hwnd);
                    if !reserved_ok(hwnd) { reserve(hwnd); }
                    live::focus_tick();
                    // Low battery: island notice when dropping below 20 %, 10 % and 5 % (unplugged)
                    if let Some((pct, ac)) = battery() {
                        let warn = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| {
                            if ac { g.low_warned = 100; return None; }
                            let th = [5u8, 10, 20].into_iter().find(|t| pct <= *t && g.low_warned > *t)?;
                            g.low_warned = th;
                            Some(pct)
                        }));
                        if let Some(p) = warn { live::show(live::Hud::LowBat(p), 4500); }
                    // Full while plugged in: notify once (again after unplugging)
                        let full = GFX.with(|g| g.borrow_mut().as_mut().is_some_and(|g| {
                            if !ac { g.full_warned = false; return false; }
                            if pct >= 100 && !g.full_warned { g.full_warned = true; return true; }
                            false
                        }));
                        if full { live::show(live::Hud::Full, 3000); }
                    }
                    // Battery saver turning on or off
                    let saver = { let mut s = SYSTEM_POWER_STATUS::default(); unsafe { GetSystemPowerStatus(&mut s).is_ok() }.then_some(s.SystemStatusFlag == 1) };
                    if let Some(on) = saver {
                        let ch = GFX.with(|g| g.borrow_mut().as_mut().map(|g| { let c = g.saver.is_some_and(|l| l != on); g.saver = Some(on); c }).unwrap_or(false));
                        if ch { live::show(live::Hud::Saver(on), 2400); }
                    }
                    // System disk almost full: once per session (with a usage bar)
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
                    // Multi-screen test: activates the test bar (30) or the primary one (31)
                    30 => if let Some(o) = displays::others().first() { activate(HWND(o.0 as *mut _), true) },
                    31 => activate(main_bar(), true),
                    32 => if let Some(o) = displays::others().first() { let oh = HWND(o.0 as *mut _); activate(oh, true); with_gfx(oh, || click(oh, Act::Clock)); },
                    33 => for (h, _) in displays::others() { destroy_other(HWND(h as *mut _)); },
                    w => faces::set(w == 1) }
                LRESULT(0)
            }
            faces::WM_FACE => { if wp.0 == 2 { faces::on_dblclick(lp); } else { faces::on_face_msg(wp); } LRESULT(0) }
            WM_COPYDATA if activity::receive(lp) => LRESULT(1),
            automations::WM_AUTO => { automations::run_queue(); LRESULT(0) }
            hot_corners::WM_CORNER => { hot_corners::run_action(wp.0); LRESULT(0) }
            WM_HOTKEY if wp.0 as i32 == faces::HOTKEY_ID => { faces::toggle(); LRESULT(0) }
            WM_HOTKEY if wp.0 as i32 >= shortcuts::ID0 => { shortcuts::pressed(wp.0 as i32); LRESULT(0) }
            start::WM_START_MENU => { start::toggle(); LRESULT(0) }
            WM_CARDTEST => { match wp.0 { 1 => card::open(card::Origin::Click), 2 => card::test_hover(Some(lp.0 as u8)), 3 => card::open_tab(card::Origin::Click, Some(card::Tab::Timer)), 4 => card::test_switch(card::Tab::Media), 5 => card::test_switch(card::Tab::Timer), 6 => card::open_tab(card::Origin::Click, Some(card::Tab::Shelf)), 7 => card::drop_hover(lp.0 == 1), 8 => card::open_tab(card::Origin::Click, Some(card::Tab::Glance)), 9 => card::open_tab(card::Origin::Click, Some(card::Tab::Call)), 10 => card::test_switch(card::Tab::Audio), _ => card::close(card::Why::Toggle) } LRESULT(0) }
            WM_MEDIA => {
                card::media_changed();
                let playing = MEDIA.lock().unwrap().as_ref().is_some_and(|m| m.playing);
                // New song: the island expands for 3.5 s to show it and shrinks back
                let key = MEDIA.lock().unwrap().as_ref().map(|m| format!("{}\u{1}{}", m.title, m.artist)).unwrap_or_default();
                let fresh = GFX.with(|g| g.borrow_mut().as_mut().map(|g| {
                    let f = !key.is_empty() && g.track_key != key;
                    g.track_key = key.clone();
                    if f { g.expand_until = Some(Instant::now() + Duration::from_millis(3500)); }
                    f
                }).unwrap_or(false));
                if fresh { SetTimer(Some(hwnd), TIMER_COLLAPSE, 3600, None); }
                // Animation only runs while something plays (10 fps: smooth and nearly free)
                if playing { SetTimer(Some(hwnd), TIMER_ANIM, 100, None); } else {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                    GFX.with(|g| if let Some(g) = g.borrow_mut().as_mut() { g.eq = [0.0; 5]; });
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_DROPFILES => {
                // Files dropped on the bar: to the notch shelf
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
                // Wheel over the center (the notch): volume; over the virtual desktop, switches; elsewhere, what's
                // set in Settings → Menu bar → Gestures (WM_MOUSEWHEEL has screen, not window, coordinates)
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(hwnd, &mut pt);
                let lpc = LPARAM(((pt.y as u16 as isize) << 16) | pt.x as u16 as isize);
                let x = pt.x as f32 / scale_of(hwnd);
                let w = displays::of_window(hwnd).width() as f32 / scale_of(hwnd);
                let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
                let steps = if d > 0 { 1 } else { -1 } * (d.abs() / 120).max(1);
                // Desktops: one switch per gesture (touchpads send many small steps)
                let jump = |dir: i32| {
                    static ULT: Mutex<Option<Instant>> = Mutex::new(None);
                    let mut u = ULT.lock().unwrap();
                    if u.is_none_or(|t| t.elapsed() > Duration::from_millis(450)) { *u = Some(Instant::now()); mission::switch_desktop(-dir); }
                };
                if hit_at(lpc, hwnd) == Some(Act::Desktops) { jump(steps.signum()); }
                else if (x - w / 2.0).abs() < 280.0 { live::nudge_volume(steps); }
                else {
                    match baritems::wheel() {
                        baritems::Wheel::Nothing => {}
                        baritems::Wheel::Volume => live::nudge_volume(steps),
                        baritems::Wheel::Desktop => jump(steps.signum()),
                        baritems::Wheel::Brightness => { std::thread::spawn(move || {
                            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                            if let Some(wm) = ccenter::Wmi::new() { if let Some(b) = wm.brightness() { let _ = wm.set_brightness((b + 0.05 * steps as f32).clamp(0.0, 1.0)); } }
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
                    // One gesture = one switch: accumulate the delta, with 600 ms between switches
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
            0x031D /* WM_CLIPBOARDUPDATE */ => { search_extra::CLIP_WAKE.set(); live::clipboard_changed(hwnd); LRESULT(0) }
            WM_DEVICECHANGE => {
                // USB drive plugged or removed (local disk drives only, not CD or network)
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
                // What's worth remembering goes to the card history (here: show() may be called with locks held)
                if msg == live::WM_HUD { if let Some(h) = live::current().filter(|h| live::in_history(*h)) { let (gl, txt, _) = hud_parts(h); live::add_history(gl, txt); if live::sound_on() { live::play_sound(); } } }
                card::media_changed(); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            WM_POWERBROADCAST if wp.0 == 0x12 /* PBT_APMRESUMEAUTOMATIC */ || wp.0 == 7 /* PBT_APMRESUMESUSPEND */ => {
                // After resume Windows rebuilds displays: the bar shows again and re-requests space (now and in 2 s)
                FULLSCREEN.store(false, Ordering::Relaxed);
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                reserve(hwnd);
                SetTimer(Some(hwnd), TIMER_RESERVE, 2000, None);
                LRESULT(1)
            }
            m if m == RegisterWindowMessageW(w!("TaskbarCreated")) => { reserve(hwnd); LRESULT(0) }
            WM_POWERBROADCAST => {
                // Charger plugged or unplugged: the island shows it briefly
                if wp.0 == PBT_APMPOWERSTATUSCHANGE as usize {
                    if let Some((pct, ac)) = battery() {
                        let changed = GFX.with(|g| g.borrow_mut().as_mut().map(|g| { let c = g.last_ac.is_some_and(|l| l != ac); g.last_ac = Some(ac); c }).unwrap_or(false));
                        if changed { live::show(live::Hud::Power(pct, ac), 2600); }
                        battery::watch(pct, ac);
                    }
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(1)
            }
            WM_USAGE => {
                let u = current_usage();
                // Crossing 50, 75 or 90 % of weekly usage, the island notifies
                let crossed = GFX.with(|g| g.borrow_mut().as_mut().and_then(|g| {
                    let old = g.usage.map(|x| x.0).unwrap_or(0.0);
                    g.usage = u;
                    let new = u?.0;
                    [90.0f32, 75.0, 50.0].into_iter().find(|t| old > 0.0 && old < *t && new >= *t).map(|_| new)
                }));
                let o = assistants::options();
                if let Some(p) = crossed.filter(|_| o.notices && o.claude_usage) { live::show(live::Hud::Claude(p.round() as u8), 3500); }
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
                // Open on hover: 450 ms still over the island (each move restarts the wait)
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
                // Pressed state at once; menus and panels open on press (as in macOS), the rest on release
                let a = hit_at(lp, hwnd);
                // Double click on an empty area: what's set in Gestures (the bar has no CS_DBLCLKS: counted by hand)
                if a.is_none() {
                    static ULT: Mutex<Option<(Instant, isize)>> = Mutex::new(None);
                    let mut u = ULT.lock().unwrap();
                    let far = |p: isize| ((p & 0xFFFF) as i16 as i32 - (lp.0 & 0xFFFF) as i16 as i32).abs() > 6;
                    if u.is_some_and(|(t, p)| t.elapsed().as_millis() < GetDoubleClickTime() as u128 && !far(p)) { *u = None; drop(u); gesture(baritems::double_click()); }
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
                // Only counts if released over the same button that was pressed
                if let Some(a) = hit_at(lp, hwnd).filter(|a| !a.on_press() && Some(*a) == pressed) { click(hwnd, a); }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                if msg == WM_SETTINGCHANGE && wp.0 == 0x14 /* SPI_SETDESKWALLPAPER */ { profiles::wallpaper_changed(); }
                // Displays connected or disconnected: the bar returns to its own (or the primary)
                displays::invalidate();
                if msg == WM_DISPLAYCHANGE { other_bars(); }
                let other = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize != displays::of_window(hwnd).hm;
                if msg == WM_DISPLAYCHANGE { dock::check_display(); }
                if other { reserve(hwnd); } else if reserved_ok(hwnd) { position_appbar(hwnd); fix_maximized(hwnd); } else { reserve(hwnd); }
                // Displays and DPI take time to settle: repeat once Windows is done (not on WM_SETTINGCHANGE:
                // reserving the space emits it and we'd loop)
                if msg != WM_SETTINGCHANGE { SetTimer(Some(hwnd), TIMER_RESERVE, 1500, None); }
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_WINDOWPOSCHANGED => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_WINDOWPOSCHANGED, &mut abd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_APPBAR => {
                // Fullscreen app (video, games): the bar hides behind. Windows also reports it when only the
                // desktop is left: don't trust it, check
                if wp.0 as u32 == ABN_FULLSCREENAPP { sync_fullscreen(hwnd); }
                LRESULT(0)
            }
            WM_MBUTTONUP => {
                // Middle click on the island: pause or resume (normal click opens the card)
                let s = scale_of(hwnd);
                let (mx, my) = ((lp.0 & 0xFFFF) as i16 as f32 / s, ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / s);
                let in_isl = GFX.with(|g| g.borrow().as_ref().is_some_and(|g| { let r = g.isl_rect; mx >= r.left && mx <= r.right && my >= r.top && my <= r.bottom }));
                if in_isl && MEDIA.lock().unwrap().is_some() { media(Cmd::Toggle); }
                else if !in_isl && hit_at(lp, hwnd).is_none() { gesture(baritems::central()); }
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                // The bar's own menu: start with Windows, settings, quit
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let none: Box<dyn Fn(POINT) -> Option<usize>> = Box::new(|_| None);
                // Over the island: music controls; elsewhere: the bar menu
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
                for (h, _) in displays::others() { destroy_other(HWND(h as *mut _)); }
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

/// Claude Code status line mode: reads JSON from stdin, stores weekly usage for the bar and prints
/// "Semana N %". No window, no mutex: exits at once.
fn statusline_mode() {
    use std::io::{Read, Write};
    let mut input = String::new();
    let _ = std::io::stdin().read_to_string(&mut input);
    // Only the seven_day block inside rate_limits (not to be confused with context_window)
    let week = input.find("\"rate_limits\"").and_then(|i| {
        let rl = &input[i..];
        let s = &rl[rl.find("\"seven_day\"")?..];
        let s = &s[..s.find('}').map(|e| e + 1).unwrap_or(s.len())];
        Some((json_num(s, "used_percentage")?, json_num(s, "resets_at").unwrap_or(0.0)))
    });
    if let Some((pct, resets)) = week {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = std::fs::create_dir_all(sys::config_dir());
        // Atomic write: the bar never reads a half-written file
        let tmp = sys::config_dir() + "\\claude_usage.tmp";
        if std::fs::write(&tmp, format!("{pct}\n{resets}\n{now}\n")).is_ok() {
            let _ = std::fs::rename(&tmp, usage_path());
        }
        let _ = writeln!(std::io::stdout(), "{}", i18n::tf("Semana {} %", &[&(pct.round() as i64)]));
    }
}

fn usage_path() -> String { sys::config_dir() + "\\claude_usage.txt" }

/// Last weekly usage read from Claude Desktop's bottom bar, with the read time.
static USAGE_UIA: Mutex<Option<(f32, Instant)>> = Mutex::new(None);
const WM_USAGE: u32 = WM_USER + 4;

/// Main window of the Claude desktop app (not Claude Code's, which has none).
fn claude_window() -> Option<HWND> {
    sys::app_windows().into_iter().find(|h| {
        let exe = sys::process_path(sys::real_pid(*h)).unwrap_or_default().to_lowercase();
        exe.ends_with("\\claude.exe") && !exe.contains("claude-code")
    })
}

/// "Semana 36 % · …" → 36. Only a short text STARTING like that, so conversation text isn't mistaken for it.
fn weekly_pct(name: &str) -> Option<f32> {
    if name.chars().count() > 40 { return None; }
    let rest = name.strip_prefix("Semana ").or_else(|| name.strip_prefix("Week "))?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == ',').collect();
    if digits.is_empty() || !rest[digits.len()..].trim_start().starts_with('%') { return None; }
    digits.replace(',', ".").parse().ok()
}

/// Searches Claude Desktop's accessibility tree for its bottom bar's weekly text. Names come with the
/// search itself: asking each element meant thousands of calls into Claude.
fn uia_weekly(uia: &IUIAutomation, h: HWND) -> Option<(f32, IUIAutomationElement)> {
    unsafe {
        let root = uia.ElementFromHandle(h).ok()?;
        let cond = uia.CreateTrueCondition().ok()?;
        let cr = uia.CreateCacheRequest().ok()?;
        cr.AddProperty(UIA_NamePropertyId).ok()?;
        let all = root.FindAllBuildCache(TreeScope_Descendants, &cond, &cr).ok()?;
        (0..all.Length().ok()?).find_map(|i| {
            let el = all.GetElement(i).ok()?;
            let pct = weekly_pct(&el.CachedName().ok()?.to_string())?;
            Some((pct, el))
        })
    }
}

/// Seconds until the next full search after `fails` in a row (the text isn't on every Claude page).
fn usage_retry(fails: u32) -> u64 { (20u64 << fails.min(4)).min(300) }

/// Thread reading Claude Desktop weekly usage once a minute (only while the app is open). Once found, only
/// that text is read again; the whole window is searched when it's gone.
fn usage_thread() {
    sys::background();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return };
        let mut found: Option<(isize, IUIAutomationElement)> = None;
        let mut fails = 0u32;
        let mut last_win = 0isize;
        loop {
            let mut wait = 60;
            // Without Claude's % on the bar nothing is read (walking its accessibility tree is costly)
            if !baritems::layout().shown(baritems::Item::Claude) || !assistants::options().claude_usage {
                std::thread::sleep(Duration::from_secs(15));
                continue;
            }
            let win = claude_window();
            if CLAUDE_UP.swap(win.is_some(), Ordering::Relaxed) != win.is_some() {
                let _ = PostMessageW(Some(bar_hwnd()), WM_USAGE, WPARAM(0), LPARAM(0));
            }
            if let Some(h) = win {
                let id = h.0 as isize;
                let fresh = last_win != id;
                if fresh { last_win = id; fails = 0; }
                let mut v = found.as_ref().filter(|f| f.0 == id).and_then(|f| weekly_pct(&f.1.CurrentName().ok()?.to_string()));
                if v.is_none() {
                    let mut r = uia_weekly(&uia, h);
                    // The first query wakes Electron's accessibility: retry right away
                    if r.is_none() && fresh { std::thread::sleep(Duration::from_secs(3)); r = uia_weekly(&uia, h); }
                    v = r.as_ref().map(|r| r.0);
                    found = r.map(|r| (id, r.1));
                }
                if let Some(pct) = v {
                    fails = 0;
                    *USAGE_UIA.lock().unwrap() = Some((pct, Instant::now()));
                    let _ = PostMessageW(Some(bar_hwnd()), WM_USAGE, WPARAM(0), LPARAM(0));
                } else { wait = usage_retry(fails); fails += 1; }
            } else { found = None; last_win = 0; wait = 15; }
            std::thread::sleep(Duration::from_secs(wait));
        }
    }
}

/// Weekly usage to show: Claude Desktop's if recent (< 10 min); otherwise the status line's.
fn current_usage() -> Option<(f32, u64)> {
    let uia = USAGE_UIA.lock().unwrap().filter(|(_, t)| t.elapsed() < Duration::from_secs(600));
    match uia { Some((p, _)) => Some((p, 0)), None => read_usage() }
}

/// Weekly usage saved by the status line: (percent, reset as Unix seconds). None if missing or the week
/// already reset (stale data).
fn read_usage() -> Option<(f32, u64)> {
    let txt = std::fs::read_to_string(usage_path()).ok()?;
    let mut l = txt.lines();
    let pct: f32 = l.next()?.trim().parse().ok()?;
    let resets: f64 = l.next()?.trim().parse().ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if resets > 0.0 && (resets as u64) < now { return None; }
    Some((pct, resets as u64))
}

/// Failed 3 times in the last minute already? (checks the times of the last crash.log lines)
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

/// What to show at startup given where this exe is and what's installed (see `install::decide`). Returns
/// whether to keep starting the bar here. `force`: `--install` (the Settings button).
fn welcome_at_start(force: bool) -> bool {
    use install::Screen as P;
    // Portable: stays where it is, without offering to install
    if sys::laptop().is_some() && !force { return true; }
    let v = match install::decide(&install::startup_state(force)) {
        P::Nothing => return true,
        P::OpenInstalled { close } => {
            if close { install::close_instances(); }
            install::launch(&install::paths().exe, close);
            return false;
        }
        P::Welcome => welcome::View::Welcome,
        P::Move => welcome::View::Move,
        P::Update { from } => welcome::View::Update { from },
        P::InstalledNewer { installed } => welcome::View::InstalledNewer { installed },
    };
    // One window at a time (two quick double clicks)
    let _lock = unsafe {
        let m = CreateMutexW(None, true, w!("glassbar-bienvenida"));
        if GetLastError() == ERROR_ALREADY_EXISTS { return false; }
        m
    };
    welcome::show(v) == welcome::Outcome::Continue
}

fn main() {
    // `glassbar activity --title … --progress …`: tells the running Glassbar and exits
    { let args: Vec<String> = std::env::args().collect(); if activity::is_command(&args) { std::process::exit(activity::cli(&args)); } }
    if std::env::args().any(|a| a == "--statusline") { statusline_mode(); return; }
    // Eyedropper test: `glassbar --picker` opens it and prints the picked color (nothing if cancelled).
    // Theme gallery «Instalar» link (glassbar://tema?…): asks, applies it and reopens the bar
    { let a: Vec<String> = std::env::args().collect(); if let Some(i) = a.iter().position(|x| x == "--enlace") { unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); } std::process::exit(profiles::install_link(a.get(i + 1).map(String::as_str).unwrap_or(""))); } }
    if std::env::args().any(|a| a == "--picker") { if let Some((r, g, b)) = picker::pick() { println!("#{r:02X}{g:02X}{b:02X}"); } return; }
    // Note test: `glassbar --note` opens it with a minimal message loop (exits when closed)
    if std::env::args().any(|a| a == "--nota") {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            notes::toggle();
            let mut msg = MSG::default();
            while notes::is_open() && GetMessageW(&mut msg, None, 0, 0).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        return;
    }
    // Offscreen render of each widget × design × size to PNG (no windows; see desk/shot.rs). Runs before the
    // crash relaunch and the single-instance lock (exits via TerminateProcess: `exit` left code 2170)
    if let Ok(dir) = std::env::var("MACBAR_WIDGETSHOT") {
        let code = desk::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    // Same for the Dock (see dock/shot.rs)
    if let Ok(dir) = std::env::var("MACBAR_DOCKSHOT") { std::process::exit(dock::shot::run(&dir)); }
    // And for the Launchpad (see launchpad.rs)
    if let Ok(dir) = std::env::var("MACBAR_LAUNCHPADSHOT") { std::process::exit(launchpad::shot(&dir)); }
    // And the minimize-to-Dock effect, frame by frame with a demo window (see dock/minimize_fx.rs)
    if let Ok(dir) = std::env::var("MACBAR_GENIESHOT") { std::process::exit(dock::minimize_fx::shot::run(&dir)); }
    // And for the own Alt+Tab, with fake windows (see dock/alttab.rs): installs no hook
    if let Ok(dir) = std::env::var("MACBAR_ALTTABSHOT") { std::process::exit(dock::alttab::shot(&dir)); }
    // And for the bar panels and the control center (see panelshot.rs)
    if let Ok(dir) = std::env::var("MACBAR_PANELSHOT") { std::process::exit(panelshot::run(&dir)); }
    // Offscreen render of the own menus (dark and light, 1x and 1.5x) and their contact sheet
    if let Ok(dir) = std::env::var("MACBAR_MENUSHOT") {
        let code = popmenu::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    // Read-only Bluetooth diagnostics: which radio and devices Windows sees (changes nothing)
    if let Ok(path) = std::env::var("MACBAR_BTLIST") { std::process::exit(bluetooth::dump(&path)); }
    // ---- per-user install (see install.rs and welcome.rs), before anything bar-related
    if std::env::args().any(|a| a == "--comprobar-instalacion") { install::check_install(); return; }
    // Install test mode: settings live inside its folder too (before reading anything)
    if let Some(r) = install::test_root() { unsafe { std::env::set_var("APPDATA", r.join("AppData")); } }
    // Offscreen renders of the installer window and of the annotated capture over a sample image
    // (see welcome.rs and anotar/shot.rs)
    if let Ok(dir) = std::env::var("MACBAR_ANNOTATESHOT") {
        let code = annotate::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    if let Ok(dir) = std::env::var("MACBAR_WELCOMESHOT") {
        let code = welcome::shot::run(&dir);
        unsafe { let _ = windows::Win32::System::Threading::TerminateProcess(windows::Win32::System::Threading::GetCurrentProcess(), code as u32); }
        std::process::exit(code);
    }
    {
        let arg = |a: &str| std::env::args().any(|x| x == a);
        if arg("--desinstalar") {
            if arg("--silencioso") { std::process::exit(install::uninstall_quiet()); }
            welcome::show(welcome::View::Uninstall);
            install::on_exit();
            return;
        }
        if arg("--instalar") && arg("--silencioso") { std::process::exit(install::install_quiet()); }
        if arg("--instancia-prueba") && install::test_root().is_some() { install::test_instance(); return; }
        // Out of place: welcome, move, update… (not after a crash or restart, nor in MACBAR_INSTANCIA
        // test instances)
        let relaunched = arg("--tras-fallo") || arg("--reinicio");
        let separate = std::env::var("MACBAR_INSTANCIA").is_ok_and(|s| !s.is_empty());
        if !relaunched && !separate && !welcome_at_start(arg("--instalar")) { return; }
    }
    // If something panics, record where before the process ends
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let thread_name = std::thread::current().name().unwrap_or("?").to_string();
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let line = format!("{}-{:02}-{:02} {:02}:{:02}:{:02} hilo {thread_name}: {msg} ({loc})\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let _ = std::fs::create_dir_all(sys::config_dir());
        // If it dies with the bar at the bottom, Windows' taskbar can't stay hidden
        if bar_bottom() { windows_taskbar(true); }
        // Nor if the Dock had hidden it
        dock::on_crash();
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(sys::config_dir() + "\\crash.log") { let _ = f.write_all(line.as_bytes()); }
        // And it reopens itself (unless it already failed 3 times in the last minute: avoids a loop)
        if !restart_storm() {
            if let Ok(exe) = std::env::current_exe() {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new(exe).arg("--tras-fallo").creation_flags(0x0000_0008 /* DETACHED_PROCESS */).spawn();
            }
        }
    }));
    // Relaunch test: MACBAR_FALLO_PRUEBA=1 forces a crash after 3 s (only that time)
    if std::env::var_os("MACBAR_FALLO_PRUEBA").is_some() && !std::env::args().any(|a| a == "--tras-fallo") {
        std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(3)); panic!("fallo de prueba"); });
    }
    if let Ok(q) = std::env::var("MACBAR_SEARCHTEST") { search::selftest(&q); return; }
    if std::env::var("MACBAR_MISIONTEST").is_ok() || std::env::var("MACBAR_GALERIATEST").is_ok() { unsafe { let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); } }
    if std::env::var("MACBAR_MISIONTEST").is_ok() { mission::self_test(); return; }
    if let Ok(p) = std::env::var("MACBAR_GALERIATEST") { gallery::self_test(&p); return; }
    if std::env::var("MACBAR_PHONETEST").is_ok() { phone::selftest(); return; }
    if let Ok(t) = std::env::var("MACBAR_AVISOSTEST") { win_notifications::test_read(&t); return; }
    if let Some(pid) = std::env::var("MACBAR_SALIDATEST").ok().and_then(|v| v.parse().ok()) { audioout::test_output(pid); return; }
    unsafe {
        // Single instance (MACBAR_INSTANCIA=name: a separate one, to measure a copy on its own Win32
        // desktop without clashing with the open one)
        let instance = std::env::var("MACBAR_INSTANCIA").ok().filter(|s| !s.is_empty());
        let mutex_of = |base: &str| HSTRING::from(match &instance { Some(s) => format!("{base}-{s}"), None => base.to_string() });
        let relaunched = std::env::args().any(|a| a == "--tras-fallo" || a == "--reinicio");
        // Named lock. If another process holds it and this is a relaunch (after a crash or restart), the
        // previous instance is still closing: wait up to 10 s for it to release.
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
        // The lock from when the app was called macbar. Glassbar holds it too, so an old macbar opened later
        // sees «already open» and quits, and an old running macbar keeps Glassbar from starting a second bar.
        let Some(_mutex_legacy) = take(&mutex_of("macbar-single-instance")) else {
            if !relaunched {
                let txt = HSTRING::from(i18n::t("Hay abierta una versión anterior de esta app (macbar). Ciérrala desde su menú (Salir de macbar) y vuelve a abrir Glassbar."));
                MessageBoxW(None, &txt, w!("Glassbar"), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND);
            }
            return;
        };
        // Data and startup entry from the macbar days: copied once to %APPDATA%\glassbar (before reading any
        // config) and the old startup entry moves to the new one
        sys::migrate_legacy_data_now();
        sys::migrate_legacy_autostart();
        // Leftovers from an update (the old exe set aside)
        install::clean_leftovers();
        // Check for updates (installed copy only; at most once a day)
        updater::start();
        diagnostics::whats_new_at_start();
        events::start();
        win_notifications::start();
        scripts::start();
        automations::start();
        timers::start();
        if ci::repo().is_some() { ci::start(); }
        // Demo: some earlier notices in the card history
        if sys::demo() {
            *live::HISTORY.lock().unwrap() = vec![
                ("9:12".into(), "\u{E702}", "AirPods Pro · 80 %".into()),
                ("11:40".into(), "\u{E896}", "informe.pdf".into()),
                ("13:05".into(), "\u{E722}", i18n::t("Captura guardada").into()),
            ];
        }
        // Tests: «crono» starts it; «pasta» sets a named timer and another one queued
        match std::env::var("MACBAR_RELOJTEST").as_deref() {
            Ok("crono") => timers::stopwatch_start(),
            Ok("pasta") => { timers::start_timer("Pasta", 600); timers::start_timer("Horno", 1500); }
            _ => {}
        }
        if !sys::demo() { install::ensure_protocol(); }
        // If it dies some other way (not a panic), Windows reopens it (after running at least a minute)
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

        let hwnd = create_bar_window(hinst.into(), class, displays::primary().rc);
        BAR_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
        BAR_MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
        GFX_OWNER.set(hwnd.0 as isize);


        menus::enable_dark_menus();
        // If Glassbar closed with the Windows taskbar transparent, restore it
        tray::repair();
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && fg != hwnd { LAST_FG.store(fg.0 as isize, Ordering::Relaxed); }
        GFX.with(|g| *g.borrow_mut() = Some(new_gfx()));

        let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
        appbar(ABM_NEW, &mut abd);
        position_appbar(hwnd);
        // Drop files on the bar (notch shelf) and copy notices
        DragAcceptFiles(hwnd, true);
        // OLE drag: besides drop, notifies on enter (the card opens on the shelf)
        dnd::register(hwnd, false);
        // Double desktop: saved face, Win+Alt+W shortcut and desktop double click
        faces::start(hwnd);
        shortcuts::register();
        // Own Alt+Tab: only if enabled (off by default; off means no keyboard hook)
        dock::alttab::start();
        // Own Start menu: only if enabled (off means no keyboard hook)
        start::start();
        // Shaking the mouse while dragging files: a basket appears by the cursor
        basket::start();
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        // Painted now: waiting for the message loop left it empty while the panels, widgets and Dock load
        let _ = UpdateWindow(hwnd);

        // System events (no polling): active window and title changes
        let _h1 = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        watch_titles(GetForegroundWindow());
        // A button held in some app: the drop basket starts counting shakes
        let _h4 = SetWinEventHook(EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTURESTART, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        let _h3 = SetWinEventHook(EVENT_SYSTEM_DESKTOPSWITCH, EVENT_SYSTEM_DESKTOPSWITCH, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        let (tx, rx) = channel();
        let _ = CMD_TX.set(tx);
        std::thread::spawn(move || media_thread(rx));
        std::thread::spawn(weather_thread);
        std::thread::spawn(usage_thread);
        // Which AI assistants are open (Claude, Codex, Gemini, OpenCode) and their data
        assistants::start();
        // Real tray icons, island notices and network status
        trayhost::start();
        live::start();
        // Auto brightness following the sun (sleeps when off)
        brightness::start();
        // Bluetooth radio and devices (bar icon, its panel and connect notices)
        bluetooth::start();
        // Panels created ahead of time (hidden): they open without waiting
        popup::prewarm();
        ccenter::prewarm();
        tray::prewarm();
        // Desktop widgets (if enabled)
        desk::start();
        // Dock (if on; first repairs the Windows taskbar if a previous exit left it hidden)
        dock::start();
        // One bar per screen (as in macOS)
        other_bars();
        if std::env::var("MACBAR_PANTALLA_PRUEBA").is_ok_and(|v| v == "secuencia") {
            // Alternate the active bar: test bar at 4 s, primary at 8 s, test at 12 s
            std::thread::spawn(|| for (ms, w) in [(4000u64, 30usize), (4000, 31), (4000, 30), (3000, 32), (4000, 33)] { std::thread::sleep(Duration::from_millis(ms)); unsafe { let _ = PostMessageW(Some(main_bar()), WM_FACETEST, WPARAM(w), LPARAM(0)); } });
        }
        bar_ink_thread();
        hang_watch();
        search_extra::clip_start();
        hot_corners::start();
        alt_drag::start();
        layouts::watch();
        snippets::start();
        if std::env::var_os("MACBAR_DLTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(16000)); live::show(live::Hud::Power(80, true), 3000); });
        }
        if std::env::var_os("MACBAR_SETTINGSTEST").is_some() {
            // Settings visual test: opens after 2 s
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(2000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(7), LPARAM(0)); } });
        }
        if std::env::var_os("MACBAR_FACETEST").is_some() {
            // Double desktop visual test: to icons at 4 s and back at 9 s
            std::thread::spawn(|| {
                for (ms, w) in [(4000u64, 1usize), (5000, 0)] { std::thread::sleep(Duration::from_millis(ms)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(w), LPARAM(0)); } }
            });
        }
        // Mouse-free Bluetooth visual test: MACBAR_BTTEST=panel opens its panel; aviso_on / aviso_off show the
        // island notice with the demo AirPods; wifi opens the Wi-Fi one (to compare)
        if let Ok(v) = std::env::var("MACBAR_BTTEST") {
            let w = match v.as_str() { "aviso_on" => 21usize, "aviso_off" => 22, "wifi" => 23, _ => 20 };
            std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(3000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(w), LPARAM(0)); } });
        }
        // Mouse-free control center visual test (MACBAR_CCTEST=1): opens after 3 s
        if std::env::var_os("MACBAR_CCTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(3000)); unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_FACETEST, WPARAM(24), LPARAM(0)); } });
        }
        if std::env::var_os("MACBAR_BASKETTEST").is_some() {
            std::thread::spawn(|| { std::thread::sleep(Duration::from_millis(2500)); basket::test_show(1100, 500); });
        }
        // Card visual test: MACBAR_CARDTEST=1 opens it at 3 s and closes it at 7 s
        if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "6") {
            // Call and audio output variant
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
            // Variant to measure consumption: open and idle for 20 s
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(3000));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(1), LPARAM(0)); }
                std::thread::sleep(Duration::from_millis(20000));
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(0), LPARAM(0)); }
            });
        } else         if std::env::var("MACBAR_CARDTEST").is_ok_and(|v| v == "4") {
            // Vistazo variant and a notice inside the card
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
            // Shelf variant: 6 files, its tab, files dragged over it and 2 more
            std::thread::spawn(|| {
                let post = |w: usize, l: isize| unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_CARDTEST, WPARAM(w), LPARAM(l)); };
                unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
                let dir = std::env::current_exe().ok().and_then(|p| p.parent()?.parent()?.parent().map(|d| d.to_path_buf())).unwrap_or_default();
                let f = |n: &str| dir.join(n).to_string_lossy().to_string();
                std::thread::sleep(Duration::from_millis(1500));
                live::shelf_add(vec![f("Cargo.toml"), f("README.md"), f("CONTRIBUTING.md"), f("docs\\glassbar-search.png"), f("tarjeta_abierta.png"), f("src")]);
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
            // Timer variant: a 13 s one, its tab, tab switching and the end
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
            // «tab8»: opens the card on that test message (8 = Vistazo, 9 = call…) and leaves it open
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
        // Island notices visual test: MACBAR_HUDTEST=1 shows them one after another (3 s each)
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
        // Clock, battery and language: a slow timer
        { let t = GetLocalTime(); SetTimer(Some(hwnd), TIMER_TICK, next_tick_ms(t.wSecond, t.wMilliseconds), None); }
        SetTimer(Some(hwnd), TIMER_GUARD, 2_000, None);
        autohide::start(hwnd);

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
    fn clock_24h_12h_and_no_date() {
        use baritems::{DateFormat, HourFormat};
        assert_eq!(clock_fmt(3, 18, 11, 14, 5, HourFormat::H24, DateFormat::Nothing, false), "14:05");
        assert_eq!(clock_fmt(3, 18, 11, 14, 5, HourFormat::H12, DateFormat::Nothing, false), "2:05 p. m.");
        assert_eq!(clock_fmt(3, 18, 11, 0, 7, HourFormat::H12, DateFormat::Nothing, true), "12:07 AM");
        assert_eq!(clock_fmt(3, 18, 11, 12, 0, HourFormat::H12, DateFormat::Nothing, true), "12:00 PM");
        assert!(clock_fmt(3, 18, 11, 14, 5, HourFormat::H24, DateFormat::Day, false).ends_with("  14:05"));
        assert!(clock_fmt(3, 18, 11, 14, 5, HourFormat::H24, DateFormat::Full, false).contains("18"));
    }

    #[test]
    fn weekly_text_of_claude() {
        assert_eq!(weekly_pct("Semana 36 % · se reinicia el lunes"), Some(36.0));
        assert_eq!(weekly_pct("Week 7.5% · resets Monday"), Some(7.5));
        assert_eq!(weekly_pct("Semana 12,5 %"), Some(12.5));
        // Conversation text
        assert_eq!(weekly_pct("Semana de vacaciones"), None);
        assert_eq!(weekly_pct("La Semana 36 %"), None);
        assert_eq!(weekly_pct("Semana 36 % de lo que habíamos hablado ayer por la tarde"), None);
        // Searches get rarer while it isn't there, up to 5 minutes
        assert_eq!([0, 1, 2, 3, 4, 40].map(usage_retry), [20, 40, 80, 160, 300, 300]);
    }

    #[test]
    fn tick_at_minute_change() {
        // Mid-minute: the 10 s cap
        assert_eq!(next_tick_ms(20, 0), 10_000);
        // 3.5 s before the change: right after it, not 10 s later
        assert_eq!(next_tick_ms(56, 500), 3_540);
        // At the very end of the minute, almost at once
        assert_eq!(next_tick_ms(59, 999), 41);
        // Leap second (60) or odd values: never past the cap
        assert!(next_tick_ms(60, 0) <= 10_000);
    }

    #[test]
    fn island_room_fits() {
        // Nothing on the sides: full width
        assert_eq!(island_room(1000.0, &[], 12.0), 1000.0);
        // App name up to 300 and icons from 640: the side nearest the center wins (640 - 500 - 12)
        assert_eq!(island_room(1000.0, &[(14.0, 40.0), (37.0, 300.0), (640.0, 980.0)], 12.0), 256.0);
        // Very narrow screen: never below 170
        assert_eq!(island_room(600.0, &[(10.0, 290.0), (310.0, 590.0)], 12.0), 170.0);
    }

    #[test]
    fn title_artist_split() {
        // Both fit: no cutting
        assert_eq!(text_budget(400.0, 200.0, 100.0), (200.0, 100.0));
        // No artist: the title as far as it fits
        assert_eq!(text_budget(150.0, 200.0, 0.0), (150.0, 0.0));
        // Both long: the artist gets 40 % and the title the rest
        let (t, a) = text_budget(300.0, 400.0, 300.0);
        assert_eq!(a, 120.0);
        assert_eq!(t, 300.0 - 8.0 - 120.0);
        // Short title: the artist uses the leftover
        assert_eq!(text_budget(300.0, 80.0, 400.0), (80.0, 212.0));
        // Minimum room: the artist is dropped rather than left as a lone «…»
        assert_eq!(text_budget(90.0, 200.0, 100.0), (90.0, 0.0));
        // Never negative widths
        assert_eq!(text_budget(-20.0, 50.0, 30.0), (0.0, 0.0));
    }
}

/// Paints an assistant logo's pieces (with the transform already set).
fn draw_logo(rt: &ID2D1RenderTarget, pieces: &[assistants::Piece], b: &ID2D1Brush) {
    for pz in pieces {
        if pz.alpha < 1.0 { popup::push_alpha(rt, pz.alpha); }
        unsafe {
            match pz.stroke {
                Some(w) => rt.DrawGeometry(&pz.geo, b, w, None),
                None => canvas::fill_geometry(&rt, &pz.geo, b),
            }
        }
        if pz.alpha < 1.0 { popup::pop_layer(&rt); }
    }
}

/// Creates a bar window (transparent, topmost, non-activating). `position_appbar` places it.
unsafe fn create_bar_window(hinst: HINSTANCE, class: PCWSTR, r: RECT) -> HWND {
    unsafe {
        let hwnd = CreateWindowExW(
            // No Windows-owned surface: the content is composed from the GPU (as the Dock)
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP,
            class, w!("Glassbar"), WS_POPUP,
            r.left, r.top, r.right - r.left, BAR_H as i32,
            None, None, Some(hinst), None,
        ).unwrap_or_default();
        // Fully transparent window: only the pills we draw are visible
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 1; // no rounded corners
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        hwnd
    }
}

/// A bar's graphics state: factories, fonts and everything kept between frames.
unsafe fn new_gfx() -> Gfx {
    unsafe {
        let factory: ID2D1Factory = popup::factory().unwrap();
        let round_cap = factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let f = Fonts {
            // Sizes measured on the reference (1 px = 1 DIP)
            app: make_format(&dwrite, FONT, 13.5, DWRITE_FONT_WEIGHT_BOLD),      // app name (as in macOS)
            small: make_format(&dwrite, FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL),  // artist
            mid: make_format(&dwrite, FONT, 12.5, DWRITE_FONT_WEIGHT_MEDIUM),     // user
            bold: make_format(&dwrite, FONT, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), // app, date, language, temperature
            title: make_format(&dwrite, FONT, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),// song title
            icon: make_format(&dwrite, ICONS, 14.5, DWRITE_FONT_WEIGHT_NORMAL),
            icon_s: make_format(&dwrite, ICONS, 12.5, DWRITE_FONT_WEIGHT_NORMAL),
        };
        let user = if sys::demo() { "alex".into() } else { std::env::var("USERNAME").unwrap_or_default().to_lowercase() };
        // Windows account photo (at 2x so it's crisp on scaled screens)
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

// ---- One bar per screen: the active one follows the screen being worked on, the rest are dimmed. Each
// keeps its `Gfx`, swapped into `GFX` for its messages (`with_gfx`); data repaints echo (`eco`, ≤ 60 ms).

const TIMER_ECO: usize = 15;
/// The main bar (on its chosen screen; the one receiving Windows notifications).
static BAR_MAIN: AtomicIsize = AtomicIsize::new(0);
fn main_bar() -> HWND { HWND(BAR_MAIN.load(Ordering::Relaxed) as *mut _) }
fn is_other_bar(h: HWND) -> bool { displays::others().iter().any(|o| o.0 == h.0 as isize) }
fn all_bars() -> Vec<HWND> {
    std::iter::once(main_bar()).chain(displays::others().into_iter().map(|o| HWND(o.0 as *mut _))).filter(|h| !h.0.is_null()).collect()
}

thread_local! {
    /// Graphics state of the bars not in `GFX`
    static SAVED_GFX: RefCell<HashMap<isize, Gfx>> = RefCell::new(HashMap::new());
    /// Bar whose state is currently in `GFX`
    static GFX_OWNER: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    /// Bars whose next paint isn't propagated (requested by an echo or own animation)
    static NO_ECHO: RefCell<std::collections::HashSet<isize>> = RefCell::new(std::collections::HashSet::new());
    static LAST_ECHO: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    /// How many with_gfx are open (nested, e.g. with a menu open)
    static PROF: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Puts `incoming`'s state in `GFX` and saves the previous one (`outgoing`'s). Notification data (active app, usage,
/// equalizer) carries over between them so every bar has it.
fn switch_gfx(incoming: isize, outgoing: isize) -> bool {
    GFX.with(|g| SAVED_GFX.with(|o| {
        let (Ok(mut g), Ok(mut o)) = (g.try_borrow_mut(), o.try_borrow_mut()) else { return false };
        let Some(mut incoming_state) = o.remove(&incoming) else { return false };
        if let Some(outgoing_state) = g.take() {
            incoming_state.app_name = outgoing_state.app_name.clone();
            incoming_state.usage = outgoing_state.usage;
            incoming_state.eq = outgoing_state.eq;
            o.insert(outgoing, outgoing_state);
        }
        *g = Some(incoming_state);
        GFX_OWNER.set(incoming);
        true
    }))
}

/// Runs `f` with bar `hwnd`'s graphics state in `GFX`. Afterwards restores the previous one; or, if it was
/// the last, the active bar's (it may have changed meanwhile).
fn with_gfx<R>(hwnd: HWND, f: impl FnOnce() -> R) -> R {
    let (h, cur) = (hwnd.0 as isize, GFX_OWNER.get());
    if h != cur && cur != 0 { switch_gfx(h, cur); }
    PROF.set(PROF.get() + 1);
    let r = f();
    PROF.set(PROF.get() - 1);
    let back = if PROF.get() == 0 { bar_hwnd().0 as isize } else { cur };
    let now = GFX_OWNER.get();
    if back != now && back != 0 && now != 0 { switch_gfx(back, now); }
    r
}

/// Makes bar `hwnd` active. `click`: the user touched it (what's open on the other screen closes).
fn activate(hwnd: HWND, click: bool) {
    let (h, act) = (hwnd.0 as isize, bar_hwnd().0 as isize);
    if h == act || h == 0 { return; }
    // When idle its state moves to GFX now; inside a with_gfx, that does it on exit
    if PROF.get() == 0 && (GFX_OWNER.get() != act || !switch_gfx(h, act)) { return; }
    BAR_HWND.store(h, Ordering::Relaxed);
    if click {
        card::close(card::Why::BarMoved);
        popup::hide_all();
        ccenter::close();
        tray::close();
    }
    for b in all_bars() { unsafe { let _ = InvalidateRect(Some(b), None, false); } }
}

/// The active window changed: the active bar becomes the one on its screen.
fn follow_focus(fg: HWND) {
    if displays::others().is_empty() || fg.0.is_null() || sys::window_pid(fg) == std::process::id() { return; }
    unsafe {
        // The desktop spans all screens: use the mouse's screen
        let hm = if sys::is_shell_window(fg) {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        } else { MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) };
        if let Some(b) = all_bars().into_iter().find(|b| displays::of_window(*b).hm == hm.0 as isize) { activate(b, false); }
    }
}

/// After a data-driven repaint of one bar, the others repaint (at most every 60 ms).
fn eco(hwnd: HWND) {
    let h = hwnd.0 as isize;
    if NO_ECHO.with(|s| s.borrow_mut().remove(&h)) { return; }
    if displays::others().is_empty() { return; }
    let now = Instant::now();
    if LAST_ECHO.get().is_some_and(|t| now - t < Duration::from_millis(60)) {
        unsafe { SetTimer(Some(main_bar()), TIMER_ECO, 60, None); }
        return;
    }
    LAST_ECHO.set(Some(now));
    for b in all_bars() {
        if b == hwnd { continue; }
        NO_ECHO.with(|s| s.borrow_mut().insert(b.0 as isize));
        unsafe { let _ = InvalidateRect(Some(b), None, false); }
    }
}

/// Repaints all without propagating (the deferred echo).
fn late_echo() {
    LAST_ECHO.set(Some(Instant::now()));
    for b in all_bars() {
        NO_ECHO.with(|s| s.borrow_mut().insert(b.0 as isize));
        unsafe { let _ = InvalidateRect(Some(b), None, false); }
    }
}

fn no_echo(hwnd: HWND) {
    if !displays::others().is_empty() { NO_ECHO.with(|s| s.borrow_mut().insert(hwnd.0 as isize)); }
}

/// Creates or removes bars so there's one per screen (or only the main one, if so chosen).
pub fn other_bars() {
    let primary = displays::primary();
    let wanted: Vec<displays::Display> = if displays::on_all() {
        displays::all().into_iter().filter(|p| p.name != primary.name).collect()
    } else { Vec::new() };
    for (h, n) in displays::others() {
        if !wanted.iter().any(|p| p.name == n) { destroy_other(HWND(h as *mut _)); }
    }
    for p in wanted {
        if !displays::others().iter().any(|o| o.1 == p.name) { create_other(&p); }
    }
}

fn create_other(p: &displays::Display) {
    use std::sync::Once;
    static CLASS_NAME: Once = Once::new();
    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class = w!("GlassbarOtra");
        CLASS_NAME.call_once(|| {
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc_other), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&wc);
        });
        let hwnd = create_bar_window(hinst.into(), class, p.rc);
        if hwnd.0.is_null() { return; }
        displays::register(hwnd.0 as isize, &p.name);
        SAVED_GFX.with(|o| o.borrow_mut().insert(hwnd.0 as isize, new_gfx()));
        if !p.is_test() {
            let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
            appbar(ABM_NEW, &mut abd);
        }
        with_gfx(hwnd, || position_appbar(hwnd));
        SetTimer(Some(hwnd), TIMER_GUARD, 2_000, None);
        autohide::start(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

fn destroy_other(h: HWND) {
    // If it was the active one, the main bar becomes active again (its state to GFX)
    if bar_hwnd() == h { BAR_HWND.store(main_bar().0 as isize, Ordering::Relaxed); }
    if GFX_OWNER.get() == h.0 as isize { switch_gfx(main_bar().0 as isize, h.0 as isize); }
    displays::forget(h.0 as isize);
    autohide::forget(h);
    SAVED_GFX.with(|o| o.borrow_mut().remove(&(h.0 as isize)));
    unsafe { let _ = DestroyWindow(h); }
    // The remaining one is no longer dimmed
    for b in all_bars() { unsafe { let _ = InvalidateRect(Some(b), None, false); } }
}

/// Bars on the other screens: hide for a fullscreen app on THEIR screen and reclaim their space if
/// Windows forgets it.
fn guard_other(hwnd: HWND) {
    let full = fullscreen_on(hwnd);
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
    if !full && !FULLSCREEN.load(Ordering::Relaxed) && !displays::of_window(hwnd).is_test() && !reserved_ok(hwnd) { with_gfx(hwnd, || reserve(hwnd)); }
}

fn guard_others() {
    for (h, _) in displays::others() { guard_other(HWND(h as *mut _)); }
}

/// The other bars, also topmost (after «Show desktop»).
fn keep_others() {
    for (h, _) in displays::others() {
        let h = HWND(h as *mut _);
        unsafe { if IsWindowVisible(h).as_bool() { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); } }
    }
}

/// Messages of any bar: with its graphics state, and a click makes it active.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONUP) { activate(hwnd, true); }
    let r = with_gfx(hwnd, || unsafe { wndproc_bar(hwnd, msg, wp, lp) });
    if matches!(msg, WM_MOUSEMOVE | WM_MOUSELEAVE) { no_echo(hwnd); }
    r
}

/// Bars on the other screens: their own concerns (space, fullscreen) here; painting, mouse and
/// notifications, like the main bar.
unsafe extern "system" fn wndproc_other(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TIMER if wp.0 == TIMER_GUARD => { guard_other(hwnd); LRESULT(0) }
            WM_TIMER if wp.0 == autohide::TIMER => { autohide::tick(hwnd, (BAR_H * scale_of(hwnd)).round() as i32); LRESULT(0) }
            WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                with_gfx(hwnd, || position_appbar(hwnd));
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_WINDOWPOSCHANGED => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_WINDOWPOSCHANGED, &mut abd);
                DefWindowProcW(hwnd, msg, wp, lp)
            }
            WM_APPBAR => { if wp.0 as u32 == ABN_FULLSCREENAPP { guard_other(hwnd); } LRESULT(0) }
            WM_DESTROY => {
                let mut abd = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, hWnd: hwnd, ..Default::default() };
                appbar(ABM_REMOVE, &mut abd);
                LRESULT(0)
            }
            WM_PAINT | WM_ERASEBKGND | WM_TIMER | WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP
            | WM_RBUTTONUP | WM_MBUTTONUP | WM_MOUSEWHEEL => wndproc(hwnd, msg, wp, lp),
            // Notifications for the active bar (when this one is)
            m if m >= WM_USER => wndproc(hwnd, msg, wp, lp),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
