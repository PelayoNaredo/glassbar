//! Island "live activities" (volume, brightness, power, timer...) and network state for the bar icon.
//! Event-driven or very cheap polling.

use super::*;
use windows::core::BSTR;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::IMMDevice;
use windows::Win32::System::Wmi::*;

pub const WM_HUD: u32 = WM_USER + 5;
pub const WM_NET: u32 = WM_USER + 6;
/// Virtual desktop changed (or read for the first time): per-desktop widgets refresh.
pub const WM_VDESK: u32 = WM_USER + 7;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hud { Volume(f32, bool), Bright(f32), Power(u8, bool), TimerDone, Net(bool), LowBat(u8), Caps(bool), Audio, Claude(u8), Download, Shot, Usb(bool), Copied, Shelf,
    Mic(bool), Num(bool), Lang, Desk(u8, u8), Mem(u8), Profile(u8), Present(bool),
    /// New phone notification, camera/mic starting to be used, battery full, battery saver,
    /// Wi-Fi network joined and disk almost full
    Phone, CamOn, MicOn, Full, Saver(bool), Wifi, Disk(u8),
    /// Pomodoro block starts (true = focus, false = break) of N minutes; caffeine on/off;
    /// colour copied with the eyedropper
    Pomo(bool, u8), Caffeine(bool), Color(u32),
    /// CPU above the threshold for two minutes straight
    Cpu(u8),
    /// Shelf action finished: 0 = ZIP, 1 = PNG, 2 = JPG, 3 = OCR; and whether it succeeded
    FileOp(u8, bool),
    DlStart,
    /// Desktop face: true = icons, false = widgets
    Face(bool),
    /// Paired Bluetooth device connected (true) or disconnected, and its `bluetooth::DeviceKind`;
    /// text in `bluetooth::NOTE`
    Bt(bool, u8),
    /// 0 = arranged (a click undoes), 1 = not all fit, 2 = undone, 3 = rearranged on drop,
    /// 4 = widget profile saved, 5 = profile applied
    Arrange(u8),
    /// Stock price alert (true = rose above); text in `stocks::ALERT_NOTE`
    Stock(bool),
    /// Weekly Codex usage crossed 50, 75 or 90 %
    Codex(u8),
    /// New Glassbar version available (`updater::newest`)
    Update,
    /// First launch of a new version: a click opens the release notes
    WhatsNew,
    /// A `glassbar activity` finished (true) or failed; title in `activity::FINISHED`
    ActDone(bool),
    /// Automation notice; text in `automations::NOTICE`
    Auto,
    /// Named timer, alarm or stopwatch lap (`timers::NOTICE`; 1 = stopwatch)
    Clock(u8),
    /// An AI assistant (`assistants::Ia` as a number) finished (false) or asks for permission (true)
    Agent(u8, bool),
    /// Calendar event: starting now (true) or in 5 min, and whether it has a join link; in `events::NOTICE`
    Event(bool, bool),
    /// Windows app notification (text in `win_notifications::NOTICE`)
    WinNotice,
    /// An app starts recording or sharing the screen
    Recording,
    /// A document starts printing (true; name in `PRINT_DOC`) or all jobs finished (false)
    Print(bool),
    /// GitHub Actions run finished (true = success); text in `ci::NOTE`
    Ci(bool),
    /// Translation done and copied (true; text in `translate::NOTE`) or failed
    Translate(bool),
    /// Short notice with a glyph and text (in `NOTE`), used by one-off actions
    Note(&'static str) }

/// Text for `Hud::Note`.
pub static NOTE: Mutex<String> = Mutex::new(String::new());
/// Shows a short island notice with a Segoe Fluent Icons glyph.
pub fn note(glyph: &'static str, text: &str) {
    *NOTE.lock().unwrap() = text.to_string();
    show(Hud::Note(glyph), 2600);
}

/// Last phone notification shown: (app, title)
pub static PHONE_NOTE: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));
pub static WIFI_NAME: Mutex<String> = Mutex::new(String::new());

/// Just-selected keyboard language name (for Hud::Lang).
pub static LANG: Mutex<String> = Mutex::new(String::new());
pub static DESK_NAME: Mutex<String> = Mutex::new(String::new());
/// Desktop we came from (the dots pill slides from there).
pub static DESK_FROM: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);
/// Time of the last volume change (the bar briefly "swells").
pub static VOL_BUMP: Mutex<Option<Instant>> = Mutex::new(None);

/// Last notified file (download or screenshot): path, thumbnail and version (for the island cache).
pub static LAST_FILE: Mutex<Option<(String, Option<Arc<Vec<u8>>>, u64)>> = Mutex::new(None);
/// Drive letter of the last USB drive plugged in or removed.
pub static USB_LETTER: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(b'?');

/// New audio output name (for Hud::Audio).
pub static AUDIO_NAME: Mutex<String> = Mutex::new(String::new());

/// Notice the island shows right now and until when.
pub static HUD: Mutex<Option<(Hud, Instant)>> = Mutex::new(None);

/// Notice types that can be muted individually: (key in `avisos_off`, name).
pub const CATEGORIES: [(&str, &str); 14] = [
    ("volumen", "Volumen y brillo"), ("bateria", "Batería y carga"), ("red", "Red y Wi-Fi"),
    ("teclado", "Mayúsculas e idioma del teclado"), ("escritorios", "Cambio de escritorio"), ("copiado", "Copiado y colores"),
    ("dispositivos", "USB y salida de audio"), ("descargas", "Descargas y capturas"), ("camara", "Cámara y micrófono"),
    ("sistema", "Procesador, memoria y disco"), ("ia", "Asistentes de IA"), ("bolsa", "Bolsa"), ("calendario", "Calendario"), ("ci", "GitHub Actions"),
];

/// None: always shown (e.g. timer done).
pub fn category(h: Hud) -> Option<usize> {
    use Hud::*;
    Some(match h {
        Volume(..) | Bright(_) => 0,
        Power(..) | LowBat(_) | Full | Saver(_) => 1,
        Net(_) | Wifi => 2,
        Caps(_) | Num(_) | Lang => 3,
        Desk(..) => 4,
        Copied | Color(_) => 5,
        Usb(_) | Audio | Print(_) => 6,
        Download | DlStart | Shot => 7,
        CamOn | MicOn | Mic(_) | Recording => 8,
        Cpu(_) | Mem(_) | Disk(_) => 9,
        Claude(_) | Codex(_) | Agent(..) => 10,
        Stock(_) => 11,
        Event(..) => 12,
        Ci(_) => 13,
        _ => return None,
    })
}

static MUTED: Mutex<Option<Vec<String>>> = Mutex::new(None);
fn muted() -> Vec<String> {
    MUTED.lock().unwrap().get_or_insert_with(|| sys::config_value("avisos_off").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default()).clone()
}
pub fn category_on(i: usize) -> bool { !muted().iter().any(|k| k == CATEGORIES[i].0) }
pub fn set_category(i: usize, on: bool) {
    let mut v = muted();
    v.retain(|k| k != CATEGORIES[i].0);
    if !on { v.push(CATEGORIES[i].0.to_string()); }
    if v.is_empty() { sys::remove_config_value("avisos_off") } else { sys::set_config_value("avisos_off", &v.join(",")) }
    *MUTED.lock().unwrap() = None;
}

/// Whether it goes to the history: things worth looking at later (not volume or caps lock).
pub fn in_history(h: Hud) -> bool {
    use Hud::*;
    matches!(h, TimerDone | Net(_) | LowBat(_) | Usb(_) | Download | Shot | Phone | Full | Saver(_) | Wifi | Disk(_) | Cpu(_) | Mem(_)
        | Bt(..) | Stock(_) | Codex(_) | Claude(_) | Update | ActDone(_) | Auto | Clock(_) | Agent(..) | Event(..) | WinNotice | CamOn | MicOn | FileOp(..) | Recording | Print(_) | Ci(_) | Translate(true) | Note(_))
}

/// System sound for notices that go to the history (`avisos_sonido = 1`). 0 = unread, 1 = on, 2 = off.
static SOUND: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn sound_on() -> bool {
    let v = SOUND.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = sys::config_value("avisos_sonido").is_some_and(|v| v.trim() == "1");
    SOUND.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}
pub fn set_sound(on: bool) {
    SOUND.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    if on { sys::set_config_value("avisos_sonido", "1") } else { sys::remove_config_value("avisos_sonido") }
    if on { play_sound(); }
}
/// The user's Windows notification sound, async.
pub fn play_sound() {
    use windows::Win32::Media::Audio::*;
    unsafe { let _ = PlaySoundW(windows::core::w!("Notification.Default"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT); }
}

/// Recent notices: (time "14:05", glyph, text), newest last.
pub static HISTORY: Mutex<Vec<(String, &'static str, String)>> = Mutex::new(Vec::new());

pub fn add_history(glyph: &'static str, text: String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let time = format!("{}:{:02}", t.wHour, t.wMinute);
    let mut h = HISTORY.lock().unwrap();
    // The same notice repeated within the same minute is logged once
    if h.last().is_some_and(|l| l.2 == text && l.0 == time) { return; }
    h.push((time, glyph, text));
    if h.len() > 30 { h.remove(0); }
}

/// Focus mode: the island mutes mutable/app/Bluetooth notices; timers, alarms and low battery still show.
/// Stored as a Unix end time (`enfoque_hasta`) so it survives a restart.
static FOCUS: Mutex<Option<Option<u64>>> = Mutex::new(None);

fn unix() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) }

/// Minutes of focus left (None = off).
pub fn focus() -> Option<u32> {
    let end = *FOCUS.lock().unwrap().get_or_insert_with(|| sys::config_value("enfoque_hasta").and_then(|v| v.trim().parse().ok()));
    let end = end?;
    let now = unix();
    (end > now).then(|| (end - now).div_ceil(60) as u32)
}

/// "45", "45 min", "1 h", "1,5 h", "90m" or empty (one hour) → minutes, between 1 and 24 h.
pub fn minutes_of(s: &str) -> Option<u32> {
    let s = s.trim().replace(',', ".");
    if s.is_empty() { return Some(60); }
    let (num, hours) = if let Some(n) = s.strip_suffix("horas").or(s.strip_suffix("hora")).or(s.strip_suffix("h")) { (n.trim().to_string(), true) }
        else { (s.trim_end_matches("minutos").trim_end_matches("min").trim_end_matches('m').trim().to_string(), false) };
    let v: f32 = num.parse().ok()?;
    let m = if hours { v * 60.0 } else { v }.round() as u32;
    (1..=24 * 60).contains(&m).then_some(m)
}

/// Turns focus on for `min` minutes (0 = off). If a focus profile is set, switches to it and remembers
/// the current one to return to.
pub fn set_focus(min: u32) {
    let end = (min > 0).then(|| unix() + min as u64 * 60);
    match end { Some(f) => sys::set_config_value("enfoque_hasta", &f.to_string()), None => sys::remove_config_value("enfoque_hasta") }
    *FOCUS.lock().unwrap() = Some(end);
    if min > 0 {
        let cur = crate::profiles::active();
        if let (Some(p), Some(a)) = (focus_profile(), cur) {
            if p != a {
                // Chained focus: keep the original profile to return to
                if sys::config_value("enfoque_volver").is_none() { sys::set_config_value("enfoque_volver", &a.to_string()); }
                crate::profiles::choose(p);
                return;
            }
        }
    } else {
        leave_focus();
    }
    crate::repaint_bars();
}

/// Profile applied when focus starts (None = no change).
pub fn focus_profile() -> Option<usize> {
    sys::config_value("enfoque_perfil").and_then(|v| v.trim().parse().ok()).filter(|i| *i < crate::profiles::NAMES.len())
}
pub fn set_focus_profile(p: Option<usize>) {
    match p { Some(p) => sys::set_config_value("enfoque_perfil", &p.to_string()), None => sys::remove_config_value("enfoque_perfil") }
}

/// Returns to the pre-focus profile, if it was changed.
fn leave_focus() {
    let Some(v) = sys::config_value("enfoque_volver") else { return };
    sys::remove_config_value("enfoque_volver");
    if let Ok(a) = v.trim().parse::<usize>() { crate::profiles::choose(a); }
}

/// On each clock tick: if focus expired, turn it fully off and restore the previous profile.
pub fn focus_tick() {
    let end = *FOCUS.lock().unwrap().get_or_insert_with(|| sys::config_value("enfoque_hasta").and_then(|v| v.trim().parse().ok()));
    if end.is_some_and(|f| f <= unix()) {
        *FOCUS.lock().unwrap() = Some(None);
        sys::remove_config_value("enfoque_hasta");
        leave_focus();
        crate::repaint_bars();
    }
}

pub fn show(h: Hud, ms: u64) {
    if category(h).is_some_and(|c| !category_on(c)) { return; }
    if focus().is_some() && (category(h).is_some_and(|c| c != 1 || !matches!(h, Hud::LowBat(_))) || matches!(h, Hud::WinNotice | Hud::Phone | Hud::Bt(..) | Hud::Auto)) { return; }
    // Presentation mode: only essentials
    if crate::profiles::presenting() && !matches!(h, Hud::TimerDone | Hud::Clock(_) | Hud::LowBat(_) | Hud::Present(_)) { return; }
    *HUD.lock().unwrap() = Some((h, Instant::now() + Duration::from_millis(ms)));
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(0), LPARAM(0)); }
}

pub fn current() -> Option<Hud> {
    let mut g = HUD.lock().unwrap();
    match *g {
        Some((h, until)) if Instant::now() < until => Some(h),
        Some(_) => { *g = None; None }
        None => None,
    }
}

pub fn dismiss() { *HUD.lock().unwrap() = None; }

/// (end, total duration in seconds)
static TIMER: Mutex<Option<(Instant, u32)>> = Mutex::new(None);
/// Paused: (seconds left, total duration).
static PAUSED: Mutex<Option<(u32, u32)>> = Mutex::new(None);
/// Duration and finish time of the last plain timer (for "Repeat").
pub static LAST_DONE: Mutex<Option<(u32, Instant)>> = Mutex::new(None);
/// Focus blocks finished today: (day of month, count).
static POMO_TODAY: Mutex<(u16, u32)> = Mutex::new((0, 0));

fn poke_bar() { unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); } }

pub fn timer_paused() -> bool { PAUSED.lock().unwrap().is_some() }

/// Also works for the pomodoro.
pub fn timer_pause_toggle() {
    let mut p = PAUSED.lock().unwrap();
    let mut t = TIMER.lock().unwrap();
    if let Some((left, total)) = p.take() {
        *t = Some((Instant::now() + Duration::from_secs(left as u64), total));
    } else if let Some((end, total)) = *t {
        let left = end.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32;
        if left > 0 { *p = Some((left, total)); *t = None; }
    }
    drop((p, t));
    poke_bar();
}

/// Adds seconds to the running or paused timer; the total grows too.
pub fn timer_add(secs: u32) {
    if let Some((left, total)) = PAUSED.lock().unwrap().as_mut() { *left += secs; *total += secs; }
    if let Some((end, total)) = TIMER.lock().unwrap().as_mut() { *end += Duration::from_secs(secs as u64); *total += secs; }
    poke_bar();
}

/// Ends the current pomodoro phase now.
pub fn pomo_skip() {
    if POMO.load(Ordering::Relaxed) == 0 { return; }
    if let Some((_, total)) = PAUSED.lock().unwrap().take() { *TIMER.lock().unwrap() = Some((Instant::now(), total)); }
    if let Some((end, _)) = TIMER.lock().unwrap().as_mut() { *end = Instant::now(); }
    poke_bar();
}

pub fn pomo_today() -> u32 {
    let d = unsafe { GetLocalTime() }.wDay;
    let t = POMO_TODAY.lock().unwrap();
    if t.0 == d { t.1 } else { 0 }
}

fn pomo_count_one() {
    let d = unsafe { GetLocalTime() }.wDay;
    let mut t = POMO_TODAY.lock().unwrap();
    if t.0 != d { *t = (d, 0); }
    t.1 += 1;
    crate::timers::pomo_log();
}

fn timer_set(secs: u32) {
    *PAUSED.lock().unwrap() = None;
    crate::timers::NAME.lock().unwrap().clear();
    *LAST_DONE.lock().unwrap() = None;
    *TIMER.lock().unwrap() = Some((Instant::now() + Duration::from_secs(secs as u64), secs));
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); }
}

pub fn timer_start(secs: u32) {
    POMO.store(0, Ordering::Relaxed);
    timer_set(secs);
}

pub fn timer_stop() {
    POMO.store(0, Ordering::Relaxed);
    *PAUSED.lock().unwrap() = None;
    *TIMER.lock().unwrap() = None;
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); }
}

/// Timer phase: 0 = plain, 1 = focus, 2 = break.
pub static POMO: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Focus blocks done in this run (every 4th gets a long break).
pub static POMO_DONE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub const POMO_FOCUS: u32 = 25;
pub const POMO_SHORT: u32 = 5;
pub const POMO_LONG: u32 = 15;

/// Break minutes after `done` focus blocks.
pub fn pomo_break(done: u8) -> u32 { if done > 0 && done % 4 == 0 { POMO_LONG } else { POMO_SHORT } }

pub fn pomodoro_start() {
    POMO_DONE.store(0, Ordering::Relaxed);
    POMO.store(1, Ordering::Relaxed);
    timer_set(POMO_FOCUS * 60);
    show(Hud::Pomo(true, POMO_FOCUS as u8), 2600);
}

/// (seconds left, total). On expiry it notifies and clears (or moves to the next pomodoro block).
pub fn timer_left() -> Option<(u32, u32)> {
    if let Some(p) = *PAUSED.lock().unwrap() { return Some(p); }
    let mut t = TIMER.lock().unwrap();
    let (end, total) = (*t)?;
    let now = Instant::now();
    if now >= end {
        let beep = || unsafe { let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_ICONASTERISK); };
        match POMO.load(Ordering::Relaxed) {
            1 => {
                let done = POMO_DONE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
                pomo_count_one();
                let m = pomo_break(done);
                POMO.store(2, Ordering::Relaxed);
                *t = Some((now + Duration::from_secs(m as u64 * 60), m * 60));
                drop(t);
                show(Hud::Pomo(false, m as u8), 6000);
                beep();
                return Some((m * 60, m * 60));
            }
            2 => {
                POMO.store(1, Ordering::Relaxed);
                *t = Some((now + Duration::from_secs(POMO_FOCUS as u64 * 60), POMO_FOCUS * 60));
                drop(t);
                show(Hud::Pomo(true, POMO_FOCUS as u8), 6000);
                beep();
                return Some((POMO_FOCUS * 60, POMO_FOCUS * 60));
            }
            _ => {}
        }
        *t = None;
        drop(t);
        *LAST_DONE.lock().unwrap() = Some((total, now));
        show(Hud::TimerDone, 8000);
        beep();
        return None;
    }
    Some(((end - now).as_secs_f32().ceil() as u32, total))
}

/// None = off; Some(None) = no limit; Some(Some(end)) = until then.
static CAFFEINE: Mutex<Option<Option<Instant>>> = Mutex::new(None);

pub fn caffeine_on() -> bool { CAFFEINE.lock().unwrap().is_some() }

/// Minutes left (None if unlimited or off).
pub fn caffeine_left() -> Option<u32> {
    (*CAFFEINE.lock().unwrap()).flatten().map(|end| (end.saturating_duration_since(Instant::now()).as_secs_f32() / 60.0).ceil() as u32)
}

pub fn caffeine_set(on: bool, mins: Option<u32>) {
    *CAFFEINE.lock().unwrap() = on.then(|| mins.map(|m| Instant::now() + Duration::from_secs(m as u64 * 60)));
    caffeine_thread();
    show(Hud::Caffeine(on), 2400);
}

pub fn caffeine_toggle() { caffeine_set(!caffeine_on(), None); }

/// Dedicated thread because the execution state is per-thread.
fn caffeine_thread() {
    use windows::Win32::System::Power::*;
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            let mut held = false;
            loop {
                let want = {
                    let mut c = CAFFEINE.lock().unwrap();
                    if matches!(*c, Some(Some(end)) if Instant::now() >= end) {
                        *c = None;
                        drop(c);
                        show(Hud::Caffeine(false), 2400);
                        false
                    } else { c.is_some() }
                };
                if want != held {
                    held = want;
                    unsafe {
                        if want { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED); }
                        else { SetThreadExecutionState(ES_CONTINUOUS); }
                        let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0));
                    }
                }
                std::thread::sleep(Duration::from_millis(1500));
            }
        });
    });
}

pub fn mmss(s: u32) -> String { if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

fn endpoint() -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

/// (id, name) of the default device for `flow`/`role`.
fn default_device(en: &IMMDeviceEnumerator, flow: windows::Win32::Media::Audio::EDataFlow, role: windows::Win32::Media::Audio::ERole) -> Option<(String, String, IMMDevice)> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    unsafe {
        let dev = en.GetDefaultAudioEndpoint(flow, role).ok()?;
        let id = dev.GetId().ok()?;
        let ids = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0 as _));
        let name = dev.OpenPropertyStore(STGM_READ).ok().and_then(|st| st.GetValue(&PKEY_Device_FriendlyName).ok())
            .map(|v| v.to_string()).unwrap_or_default();
        Some((ids, name, dev))
    }
}

/// Audio events for `volume_thread`: 0 = volume or mute changed, 1 = devices changed.
#[windows::core::implement(windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolumeCallback)]
struct VolumeEvents(Sender<u8>);
impl windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolumeCallback_Impl for VolumeEvents_Impl {
    fn OnNotify(&self, _: *mut windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> { let _ = self.0.send(0); Ok(()) }
}

#[windows::core::implement(windows::Win32::Media::Audio::IMMNotificationClient)]
struct DeviceEvents(Sender<u8>);
impl windows::Win32::Media::Audio::IMMNotificationClient_Impl for DeviceEvents_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: windows::Win32::Media::Audio::DEVICE_STATE) -> windows::core::Result<()> { let _ = self.0.send(1); Ok(()) }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> { let _ = self.0.send(1); Ok(()) }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> { let _ = self.0.send(1); Ok(()) }
    fn OnDefaultDeviceChanged(&self, _: windows::Win32::Media::Audio::EDataFlow, _: windows::Win32::Media::Audio::ERole, _: &PCWSTR) -> windows::core::Result<()> { let _ = self.0.send(1); Ok(()) }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &windows::Win32::Foundation::PROPERTYKEY) -> windows::core::Result<()> { Ok(()) }
}

/// An endpoint's volume control with our change callback registered (unregistered on drop).
struct Watched { id: String, vol: IAudioEndpointVolume, cb: windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolumeCallback }
impl Watched {
    fn new(id: String, dev: &IMMDevice, cb: &windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolumeCallback) -> Option<Self> {
        let vol = unsafe { dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()? };
        unsafe { vol.RegisterControlChangeNotify(cb).ok()? };
        Some(Watched { id, vol, cb: cb.clone() })
    }
}
impl Drop for Watched { fn drop(&mut self) { unsafe { let _ = self.vol.UnregisterControlChangeNotify(&self.cb); } } }

/// Volume, mute, mic mute and output device, all from Windows audio notifications. A check every
/// 30 s covers a restarted audio service (which drops the callbacks).
fn volume_thread() {
    use windows::Win32::Media::Audio::{eCapture, eCommunications, IMMNotificationClient};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolumeCallback;
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let (tx, rx) = channel::<u8>();
    let cb: IAudioEndpointVolumeCallback = VolumeEvents(tx.clone()).into();
    let client: IMMNotificationClient = DeviceEvents(tx).into();
    let mut en: Option<IMMDeviceEnumerator> = None;
    let (mut out, mut mic): (Option<Watched>, Option<Watched>) = (None, None);
    let mut last: Option<(f32, bool)> = None;
    let mut mic_last: Option<bool> = None;
    let mut dev_id: Option<String> = None;
    let mut devices = true;
    loop {
        if en.is_none() {
            en = unsafe { CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
            if let Some(e) = &en { unsafe { let _ = e.RegisterEndpointNotificationCallback(&client); } }
            (out, mic, devices) = (None, None, true);
        }
        if devices && let Some(e) = &en {
            match default_device(e, eRender, eConsole) {
                Some((id, name, dev)) => {
                    if out.as_ref().is_none_or(|w| w.id != id) {
                        out = Watched::new(id.clone(), &dev, &cb);
                        if dev_id.as_ref().is_some_and(|d| *d != id) {
                            // New output: its different level is not a volume change
                            last = None;
                            *AUDIO_NAME.lock().unwrap() = name;
                            show(Hud::Audio, 2600);
                        }
                        dev_id = Some(id);
                    }
                }
                None => out = None,
            }
            match default_device(e, eCapture, eCommunications) {
                Some((id, _, dev)) => if mic.as_ref().is_none_or(|w| w.id != id) { mic = Watched::new(id, &dev, &cb); mic_last = None; },
                None => mic = None,
            }
        }
        if let Some(w) = &out {
            let cur = unsafe { (w.vol.GetMasterVolumeLevelScalar().unwrap_or(0.0), w.vol.GetMute().map(|b| b.as_bool()).unwrap_or(false)) };
            if let Some(l) = last {
                if (l.0 - cur.0).abs() > 0.004 || l.1 != cur.1 { *VOL_BUMP.lock().unwrap() = Some(Instant::now()); show(Hud::Volume(cur.0, cur.1), 1600); }
            }
            last = Some(cur);
        }
        if let Some(w) = &mic {
            match unsafe { w.vol.GetMute() } {
                Ok(b) => { let b = b.as_bool(); if mic_last.is_some_and(|l| l != b) { show(Hud::Mic(b), 1800); } mic_last = Some(b); }
                Err(_) => mic = None,
            }
        }
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(k) => devices = k == 1,
            Err(RecvTimeoutError::Timeout) => {
                // Audio service gone: start over with a new enumerator
                if en.as_ref().is_some_and(|e| unsafe { e.GetDefaultAudioEndpoint(eRender, eConsole) }.is_err()) && out.is_some() {
                    if let Some(e) = en.take() { unsafe { let _ = e.UnregisterEndpointNotificationCallback(&client); } }
                }
                devices = true;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Coalesce a burst (dragging the slider sends dozens)
        std::thread::sleep(Duration::from_millis(30));
        while let Ok(k) = rx.try_recv() { devices |= k == 1; }
    }
}

// Caps/Num Lock via a low-level keyboard hook on its own thread
static CAPS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static CAPS_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NUM_DOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NUM_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// From the keyboard hook: lock keys, text snippets and Win+Alt+number. True swallows the key.
pub(crate) fn on_key(k: &KBDLLHOOKSTRUCT, down: bool) -> bool {
    let vk = k.vkCode;
    unsafe {
        // First press only; holding the key auto-repeats keydown
        if vk == VK_NUMLOCK.0 as u32 {
            if !down { NUM_DOWN.store(false, Ordering::Relaxed); }
            else if !NUM_DOWN.swap(true, Ordering::Relaxed) { show(Hud::Num(!NUM_ON.fetch_xor(true, Ordering::Relaxed)), 1400); }
        }
        if vk == VK_CAPITAL.0 as u32 {
            if !down { CAPS_DOWN.store(false, Ordering::Relaxed); }
            else if !CAPS_DOWN.swap(true, Ordering::Relaxed) { show(Hud::Caps(!CAPS_ON.fetch_xor(true, Ordering::Relaxed)), 1400); }
        }
        // Text snippets: real keys only (the expansion itself arrives injected)
        if down && k.flags.0 & LLKHF_INJECTED.0 == 0 { crate::snippets::on_key(vk, k.scanCode); }
        let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
        let win = || held(VK_LWIN) || held(VK_RWIN);
        // Win+Alt+1…9: Dock app at that slot
        if down && (0x31..=0x39).contains(&vk) && held(VK_MENU) && win() && crate::dock::number_shortcut((vk - 0x31) as usize) {
            // Dummy key so releasing Win doesn't open Start
            let i = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), ..Default::default() } } };
            let u = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: KEYEVENTF_KEYUP, ..Default::default() } } };
            SendInput(&[i, u], size_of::<INPUT>() as i32);
            return true;
        }
        // Win+Space, Alt+Shift or Ctrl+Shift may have changed the keyboard language
        let shift = [VK_SHIFT, VK_LSHIFT, VK_RSHIFT].iter().any(|v| v.0 as u32 == vk);
        let alt_ctrl = [VK_MENU, VK_LMENU, VK_CONTROL, VK_LCONTROL, VK_RCONTROL].iter().any(|v| v.0 as u32 == vk);
        if !down && ((vk == VK_SPACE.0 as u32 && win()) || (shift && (held(VK_MENU) || held(VK_CONTROL))) || (alt_ctrl && held(VK_SHIFT))) { context_poke(); }
    }
    false
}

/// Lock keys' state when the hook starts (on its thread).
pub(crate) fn keys_init() {
    unsafe {
        CAPS_ON.store(GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0, Ordering::Relaxed);
        NUM_ON.store(GetKeyState(VK_NUMLOCK.0 as i32) & 1 != 0, Ordering::Relaxed);
    }
}
/// WMI brightness events, no polling.
fn brightness_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(loc) = CoCreateInstance::<_, IWbemLocator>(&WbemLocator, None, CLSCTX_INPROC_SERVER) else { return };
        let Ok(svc) = loc.ConnectServer(&BSTR::from("ROOT\\WMI"), &BSTR::new(), &BSTR::new(), &BSTR::new(), 0, &BSTR::new(), None) else { return };
        let _ = CoSetProxyBlanket(&svc, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE);
        let Ok(en) = svc.ExecNotificationQuery(&BSTR::from("WQL"), &BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent"), WBEM_FLAG_RETURN_IMMEDIATELY | WBEM_FLAG_FORWARD_ONLY, None) else { return };
        let _ = CoSetProxyBlanket(&en, 10, 0, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE);
        loop {
            let mut objs = [None];
            let mut n = 0u32;
            if en.Next(WBEM_INFINITE, &mut objs, &mut n).is_err() || n == 0 { std::thread::sleep(Duration::from_secs(5)); continue; }
            let Some(o) = objs[0].take() else { continue };
            use windows::Win32::System::Variant::{VariantClear, VariantToInt32, VARIANT};
            let mut v = VARIANT::default();
            if o.Get(w!("Brightness"), 0, &mut v, None, None).is_ok() {
                // Our own auto-brightness steps aren't user adjustments: no island, no learning
                if let Ok(b) = VariantToInt32(&v) {
                    if !crate::brightness::is_own() {
                        let b = b as f32 / 100.0;
                        show(Hud::Bright(b), 1600);
                        crate::brightness::external_change(b);
                    }
                }
            }
            let _ = VariantClear(&mut v);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
pub struct Net { pub wifi_quality: Option<u32>, pub online: bool, pub radio_off: bool }
pub static NET: Mutex<Net> = Mutex::new(Net { wifi_quality: None, online: true, radio_off: false });

/// Whether a cached reading still holds: no change event since, and younger than `ttl`.
fn still_fresh(age: Duration, dirty: bool, ttl: Duration) -> bool { !dirty && age < ttl }

static WLAN_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
unsafe extern "system" fn wlan_note(_: *mut windows::Win32::NetworkManagement::WiFi::L2_NOTIFICATION_DATA, _: *mut core::ffi::c_void) { WLAN_DIRTY.store(true, Ordering::Relaxed); }

/// WLAN client handle kept open (0 = none), whether its notifications arrive, last open attempt and reading.
struct Wlan { h: isize, notified: bool, tried: Option<Instant>, last: Option<(Instant, String, Option<u32>)> }
static WLAN: Mutex<Wlan> = Mutex::new(Wlan { h: 0, notified: false, tried: None, last: None });

/// (SSID, quality 0..100) of the connected Wi-Fi, shared by the bar, Control Center and automations. One WLAN
/// handle stays open; read again after a WLAN notification (connect, disconnect, signal) or 30 s (2 s without them).
pub fn wifi_link() -> (String, Option<u32>) {
    use windows::Win32::NetworkManagement::WiFi::*;
    let mut w = WLAN.lock().unwrap_or_else(|e| e.into_inner());
    let ttl = Duration::from_secs(if w.notified { 30 } else { 2 });
    if let Some((t, s, q)) = &w.last && still_fresh(t.elapsed(), WLAN_DIRTY.load(Ordering::Relaxed), ttl) { return (s.clone(), *q); }
    unsafe {
        if w.h == 0 && w.tried.is_none_or(|t| t.elapsed() >= Duration::from_secs(30)) {
            w.tried = Some(Instant::now());
            let (mut ver, mut h) = (0u32, HANDLE::default());
            if WlanOpenHandle(2, None, &mut ver, &mut h) == 0 {
                w.h = h.0 as isize;
                let src = WLAN_NOTIFICATION_SOURCES(WLAN_NOTIFICATION_SOURCE_ACM.0 | WLAN_NOTIFICATION_SOURCE_MSM.0);
                w.notified = WlanRegisterNotification(h, src, true, Some(wlan_note), None, None, None) == 0;
            }
        }
        if w.h == 0 { return (String::new(), None); }
        // Cleared before reading: a notification during the read makes the next call read again
        WLAN_DIRTY.store(false, Ordering::Relaxed);
        let h = HANDLE(w.h as _);
        let mut out = (String::new(), None);
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        if WlanEnumInterfaces(h, None, &mut list) == 0 && !list.is_null() {
            let l = &*list;
            for i in std::slice::from_raw_parts(l.InterfaceInfo.as_ptr(), l.dwNumberOfItems as usize) {
                if i.isState != wlan_interface_state_connected { continue; }
                let (mut size, mut data) = (0u32, std::ptr::null_mut::<core::ffi::c_void>());
                if WlanQueryInterface(h, &i.InterfaceGuid, wlan_intf_opcode_current_connection, None, &mut size, &mut data, None) == 0 && !data.is_null() {
                    let a = &(*(data as *const WLAN_CONNECTION_ATTRIBUTES)).wlanAssociationAttributes;
                    out = (String::from_utf8_lossy(&a.dot11Ssid.ucSSID[..(a.dot11Ssid.uSSIDLength as usize).min(32)]).to_string(), Some(a.wlanSignalQuality));
                    WlanFreeMemory(data);
                    break;
                }
            }
            WlanFreeMemory(list as _);
        } else {
            // Handle gone bad (WLAN service restarted): open a new one next time
            let _ = WlanCloseHandle(h, None);
            *w = Wlan { h: 0, notified: false, tried: None, last: None };
            WLAN_DIRTY.store(true, Ordering::Relaxed);
            return out;
        }
        w.last = Some((Instant::now(), out.0.clone(), out.1));
        out
    }
}

static NLM_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[windows::core::implement(windows::Win32::Networking::NetworkListManager::INetworkListManagerEvents)]
struct NlmEvents;
impl windows::Win32::Networking::NetworkListManager::INetworkListManagerEvents_Impl for NlmEvents_Impl {
    fn ConnectivityChanged(&self, _: windows::Win32::Networking::NetworkListManager::NLM_CONNECTIVITY) -> windows::core::Result<()> { NLM_DIRTY.store(true, Ordering::Relaxed); Ok(()) }
}

/// Internet connectivity from one Network List Manager, with its change events: asked again after an event
/// or every 60 s (every call without events).
struct Online { nlm: Option<windows::Win32::Networking::NetworkListManager::INetworkListManager>, evented: bool, last: Option<(Instant, bool)> }
impl Online {
    fn new() -> Self {
        use windows::Win32::Networking::NetworkListManager::*;
        let nlm = unsafe { CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL).ok() };
        // The connection point keeps the sink alive for the life of the thread (never unadvised)
        let evented = nlm.as_ref().and_then(|n| unsafe {
            let cp = windows::core::Interface::cast::<IConnectionPointContainer>(n).ok()?.FindConnectionPoint(&<INetworkListManagerEvents as windows::core::Interface>::IID).ok()?;
            let sink: INetworkListManagerEvents = NlmEvents.into();
            cp.Advise(&sink).ok()
        }).is_some();
        Online { nlm, evented, last: None }
    }
    fn get(&mut self) -> bool {
        use windows::Win32::Networking::NetworkListManager::*;
        let ttl = if self.evented { Duration::from_secs(60) } else { Duration::ZERO };
        if let Some((t, v)) = self.last && still_fresh(t.elapsed(), NLM_DIRTY.load(Ordering::Relaxed), ttl) { return v; }
        NLM_DIRTY.store(false, Ordering::Relaxed);
        let Some(n) = &self.nlm else { return true };
        let v = unsafe { n.GetConnectivity() }.map(|c| c.0 & (NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0) != 0).unwrap_or(true);
        self.last = Some((Instant::now(), v));
        v
    }
}

fn net_thread() {
    use windows::Devices::Radios::{Radio, RadioKind, RadioState};
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    const NET_EVERY: Duration = Duration::from_secs(4);
    const RADIO: Duration = Duration::from_secs(60);
    const PRINT: Duration = Duration::from_secs(6);
    const USE_RECHECK: Duration = Duration::from_secs(30);
    let due = |t: Option<Instant>, every: Duration| t.is_none_or(|t| t.elapsed() >= every);
    let (mut net_at, mut radio_at, mut print_at, mut use_at) = (None::<Instant>, None::<Instant>, Some(Instant::now()), None::<Instant>);
    let mut was_online: Option<bool> = None;
    let mut online = Online::new();
    let mut last_ssid: Option<String> = None;
    // Windows writes who uses the mic, camera or screen under this key: its change wakes the thread, and
    // otherwise nothing is read (four scans of it every 2 s were most of this thread's cost)
    let uses = RegWatch::new(w!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore"));
    let mut first = true;
    loop {
        let wait = if first { Duration::ZERO } else if uses.is_none() { Duration::from_secs(2) } else { NET_EVERY.saturating_sub(net_at.map_or(NET_EVERY, |t| t.elapsed())) + Duration::from_millis(5) };
        let mut changed = first || uses.is_none();
        match &uses {
            Some(u) => if unsafe { WaitForSingleObject(u.ev, wait.as_millis() as u32) } == WAIT_OBJECT_0 {
                // An app starting to use something writes several values
                std::thread::sleep(Duration::from_millis(150));
                u.arm();
                changed = true;
            },
            None => std::thread::sleep(wait),
        }
        if changed || due(use_at, USE_RECHECK) {
            use_at = Some(Instant::now());
            let mic_app = in_use_app("microphone");
            let (mic, cam) = (mic_app.is_some(), in_use("webcam"));
            // Call: a calling app uses the mic (start time kept while it's the same app)
            if !sys::demo() {
                let now_call = mic_app.as_deref().and_then(call_app);
                let mut c = CALL.lock().unwrap();
                let changed = match (&*c, &now_call) { (Some(a), Some(b)) => a.0 != b.0, (None, None) => false, _ => true };
                if changed {
                    *c = now_call.map(|(n, e)| (n, e, Instant::now()));
                    drop(c);
                    unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); }
                }
            }
            let pc = MIC.swap(mic, Ordering::Relaxed) != mic;
            let cc = CAM.swap(cam, Ordering::Relaxed) != cam;
            // Notify on start of use only, like iOS's privacy indicator
            if !first && cc && cam { show(Hud::CamOn, 2200); } else if !first && pc && mic { show(Hud::MicOn, 2200); }
            if pc || cc { unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_NET, WPARAM(0), LPARAM(0)); } }
            // Screen being recorded or shared: red dot with elapsed time next to the island
            let recording = if sys::demo() { std::env::var_os("MACBAR_GRABATEST").is_some() } else { screen_captured() };
            let before = { let mut g = RECORDING.lock().unwrap(); let before = g.is_some(); if recording != before { *g = recording.then(Instant::now); } before };
            if recording != before {
                if recording && !first { show(Hud::Recording, 2600); }
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_NET, WPARAM(0), LPARAM(0)); }
            }
        }
        // Printing: local printers only
        if due(print_at, PRINT) && !sys::demo() {
            print_at = Some(Instant::now());
            static JOBS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let (j, doc) = print_jobs();
            let before = JOBS.swap(j, Ordering::Relaxed);
            if j > 0 && before == 0 { *PRINT_DOC.lock().unwrap() = doc; show(Hud::Print(true), 3000); }
            else if j == 0 && before > 0 { show(Hud::Print(false), 2400); }
        }
        // Network every 4 s; Wi-Fi radio every minute, or each time while it's off
        if due(net_at, NET_EVERY) {
            net_at = Some(Instant::now());
            let radio_off = if due(radio_at, RADIO) || NET.lock().unwrap().radio_off {
                radio_at = Some(Instant::now());
                Radio::GetRadiosAsync().and_then(|o| o.join()).ok().and_then(|l| {
                    (0..l.Size().unwrap_or(0)).filter_map(|i| l.GetAt(i).ok()).find(|r| r.Kind().ok() == Some(RadioKind::WiFi)).and_then(|r| r.State().ok())
                }).is_some_and(|s| s != RadioState::On)
            } else { NET.lock().unwrap().radio_off };
            let (ssid, quality) = wifi_link();
            let st = Net { wifi_quality: quality, online: online.get(), radio_off };
            let changed = { let mut g = NET.lock().unwrap(); let c = *g != st; *g = st; c };
            // Announce joining a new Wi-Fi network, otherwise going online/offline
            let ssid = if sys::demo() { String::new() } else { ssid };
            let joined = !ssid.is_empty() && last_ssid.as_ref().is_some_and(|l| *l != ssid);
            last_ssid = Some(ssid.clone());
            if joined { *WIFI_NAME.lock().unwrap() = ssid; show(Hud::Wifi, 2400); }
            else if was_online.is_some_and(|w| w != st.online) { show(Hud::Net(st.online), 2400); }
            was_online = Some(st.online);
            if changed { unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_NET, WPARAM(0), LPARAM(0)); } }
        }
        first = false;
    }
}

/// Ongoing call: app name, executable (to bring it to front) and start time.
pub static CALL: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);

/// If the app (privacy registry key) is a calling app, returns (display name, executable).
pub fn call_app(key: &str) -> Option<(String, String)> {
    let low = key.to_lowercase();
    let exe = low.rsplit('#').next().unwrap_or(&low).to_string();
    const APPS: [(&str, &str); 12] = [("teams", "Microsoft Teams"), ("zoom", "Zoom"), ("discord", "Discord"), ("slack", "Slack"), ("skype", "Skype"), ("webex", "Webex"),
        ("whatsapp", "WhatsApp"), ("telegram", "Telegram"), ("signal", "Signal"), ("chrome", "Google Meet o llamada web"), ("msedge", "Llamada web"), ("firefox", "Llamada web")];
    APPS.iter().find(|(k, _)| low.contains(k)).map(|(_, n)| (n.to_string(), exe))
}

/// Brings the first visible window of the calling app to front.
pub fn focus_call() {
    let Some(exe) = CALL.lock().unwrap().as_ref().map(|c| c.1.clone()) else { return };
    unsafe {
        let mut found: Option<HWND> = None;
        let mut h = GetTopWindow(None).unwrap_or_default();
        while !h.0.is_null() {
            if IsWindowVisible(h).as_bool() && GetWindowTextLengthW(h) > 0 && sys::process_path(sys::window_pid(h)).and_then(|p| p.rsplit('\\').next().map(str::to_lowercase)).is_some_and(|e| e == exe) { found = Some(h); break; }
            h = GetWindow(h, GW_HWNDNEXT).unwrap_or_default();
        }
        if let Some(w) = found {
            if IsIconic(w).as_bool() { let _ = ShowWindow(w, SW_RESTORE); }
            let _ = SetForegroundWindow(w);
        }
    }
}

/// Input mic mute state (for the call button).
pub fn mic_muted() -> Option<bool> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let v: IAudioEndpointVolume = en.GetDefaultAudioEndpoint(windows::Win32::Media::Audio::eCapture, windows::Win32::Media::Audio::eCommunications).ok()?.Activate(CLSCTX_ALL, None).ok()?;
        v.GetMute().ok().map(|b| b.as_bool())
    }
}

/// Toggles the default communications mic and shows it on the island.
pub fn toggle_mic() {
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
        let Some(v) = en.GetDefaultAudioEndpoint(windows::Win32::Media::Audio::eCapture, windows::Win32::Media::Audio::eCommunications).ok().and_then(|d| d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()) else { return };
        let m = !v.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        let _ = v.SetMute(m, std::ptr::null());
        show(Hud::Mic(m), 1400);
    }
}

// Privacy indicators (orange / green dot)
pub static MIC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub static CAM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Since when an app records or shares the screen (None = nobody).
pub static RECORDING: Mutex<Option<Instant>> = Mutex::new(None);
pub static PRINT_DOC: Mutex<String> = Mutex::new(String::new());

/// Whether another app captures the screen via the Windows API; Windows logs it in the same
/// privacy store as the camera.
fn screen_captured() -> bool {
    ["graphicsCaptureProgrammatic", "graphicsCaptureWithoutBorder"].iter().any(|c| in_use_app(c).is_some_and(|a| !a.to_lowercase().contains("glassbar")))
}

/// Jobs on local printers: (count, name of the first).
fn print_jobs() -> (u32, String) {
    use windows::Win32::Graphics::Printing::*;
    unsafe {
        let (mut need, mut n) = (0u32, 0u32);
        let _ = EnumPrintersW(PRINTER_ENUM_LOCAL, PCWSTR::null(), 2, None, &mut need, &mut n);
        if need == 0 { return (0, String::new()); }
        let mut buf = vec![0u8; need as usize];
        if EnumPrintersW(PRINTER_ENUM_LOCAL, PCWSTR::null(), 2, Some(&mut buf), &mut need, &mut n).is_err() { return (0, String::new()); }
        let ps = std::slice::from_raw_parts(buf.as_ptr() as *const PRINTER_INFO_2W, n as usize);
        let mut total = 0;
        let mut doc = String::new();
        for p in ps.iter().filter(|p| p.cJobs > 0) {
            total += p.cJobs;
            if !doc.is_empty() { continue; }
            let mut h = PRINTER_HANDLE::default();
            if OpenPrinterW(p.pPrinterName, &mut h, None).is_err() { continue; }
            let (mut need, mut nj) = (0u32, 0u32);
            let _ = EnumJobsW(h, 0, 1, 1, None, &mut need, &mut nj);
            if need > 0 {
                let mut jb = vec![0u8; need as usize];
                if EnumJobsW(h, 0, 1, 1, Some(&mut jb), &mut need, &mut nj).is_ok() && nj > 0 {
                    let j = &*(jb.as_ptr() as *const JOB_INFO_1W);
                    if !j.pDocument.is_null() { doc = j.pDocument.to_string().unwrap_or_default(); }
                }
            }
            let _ = ClosePrinter(h);
        }
        (total, doc)
    }
}

/// Windows sets LastUsedTimeStop = 0 in the registry while a capability is in use.
fn in_use(cap: &str) -> bool { in_use_app(cap).is_some() }

/// Registry key of the app using `cap` now: a path with '#' for desktop apps, the package name for
/// Store apps.
fn in_use_app(cap: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    fn scan(root: HKEY, path: &str, deep: bool) -> Option<String> {
        unsafe {
            let mut k = HKEY::default();
            if RegOpenKeyExW(root, &HSTRING::from(path), Some(0), KEY_READ, &mut k).is_err() { return None; }
            let mut i = 0u32;
            let mut hit = None;
            loop {
                let mut name = [0u16; 512];
                let mut len = name.len() as u32;
                if RegEnumKeyExW(k, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() { break; }
                i += 1;
                let sub = String::from_utf16_lossy(&name[..len as usize]);
                if sub == "NonPackaged" {
                    if deep { if let Some(a) = scan(root, &format!("{path}\\NonPackaged"), false) { hit = Some(a); break; } }
                    continue;
                }
                let q = |v: PCWSTR| -> Option<u64> {
                    let (mut x, mut sz) = (0u64, 8u32);
                    RegGetValueW(k, &HSTRING::from(sub.as_str()), v, RRF_RT_REG_QWORD, None, Some(&mut x as *mut _ as _), Some(&mut sz)).ok().ok()?;
                    Some(x)
                };
                if q(w!("LastUsedTimeStop")) == Some(0) && q(w!("LastUsedTimeStart")).is_some_and(|s| s > 0) { hit = Some(sub.clone()); break; }
            }
            let _ = RegCloseKey(k);
            hit
        }
    }
    scan(HKEY_CURRENT_USER, &format!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{cap}"), true)
}
pub fn net_glyph(n: &Net) -> (&'static str, bool) {
    match n.wifi_quality {
        Some(q) => (match q { 0..=30 => "\u{E872}", 31..=55 => "\u{E873}", 56..=78 => "\u{E874}", _ => "\u{E701}" }, n.online),
        None if n.online => ("\u{E839}", true),        // wired
        None => ("\u{F384}", false),                     // offline
    }
}

fn reg_bin(path: &str, value: &str) -> Option<Vec<u8>> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut sz = 0u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(value), RRF_RT_REG_BINARY, None, None, Some(&mut sz)).ok().ok()?;
        let mut buf = vec![0u8; sz as usize];
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(value), RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut sz)).ok().ok()?;
        buf.truncate(sz as usize);
        Some(buf)
    }
}

fn reg_sz(path: &str, value: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut buf = [0u16; 260];
        let mut sz = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut sz)).ok().ok()?;
        let n = (sz as usize / 2).saturating_sub(1);
        Some(String::from_utf16_lossy(&buf[..n.min(buf.len())]))
    }
}

fn guid_of(b: &[u8]) -> String {
    let g = windows::core::GUID::from_values(
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u16::from_le_bytes([b[4], b[5]]), u16::from_le_bytes([b[6], b[7]]),
        [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]);
    format!("{{{g:?}}}")
}

/// Current virtual desktop GUID, lowercase without braces.
pub fn desktop_id() -> Option<String> {
    let cur = reg_bin("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops", "CurrentVirtualDesktop")?;
    if cur.len() != 16 { return None; }
    Some(guid_of(&cur).trim_matches(|c| c == '{' || c == '}').to_lowercase())
}

/// Virtual desktops in order: (name, is current). Falls back to a single one.
pub fn desktops() -> Vec<(String, bool)> {
    const VD: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
    let single = || vec![(crate::i18n::tf("Escritorio {}", &[&1]), true)];
    let (Some(cur), Some(ids)) = (reg_bin(VD, "CurrentVirtualDesktop"), reg_bin(VD, "VirtualDesktopIDs")) else { return single() };
    if ids.len() < 16 { return single(); }
    ids.chunks(16).filter(|c| c.len() == 16).enumerate().map(|(i, c)| {
        let name = reg_sz(&format!("{VD}\\Desktops\\{}", guid_of(c)), "Name").filter(|s| !s.is_empty())
            .unwrap_or_else(|| crate::i18n::tf("Escritorio {}", &[&(i + 1)]));
        (name, c == cur.as_slice())
    }).collect()
}

/// (1-based index, total, name) of the current virtual desktop; None with a single desktop.
fn desktop_now() -> Option<(u8, u8, String)> {
    const VD: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
    let cur = reg_bin(VD, "CurrentVirtualDesktop")?;
    let ids = reg_bin(VD, "VirtualDesktopIDs")?;
    if cur.len() != 16 || ids.len() < 32 { return None; }
    let total = ids.len() / 16;
    let i = ids.chunks(16).position(|c| c == cur.as_slice())?;
    let name = reg_sz(&format!("{VD}\\Desktops\\{}", guid_of(&cur)), "Name").filter(|s| !s.is_empty())
        .unwrap_or_else(|| crate::i18n::tf("Escritorio {}", &[&(i + 1)]));
    Some(((i + 1) as u8, total as u8, name))
}

/// (keyboard language code of the active window, (desktop index, count)), each only when there's more
/// than one. Cached for 500 ms: registry reads aren't free at 60 fps.
pub fn bar_context() -> (Option<String>, Option<(u8, u8)>) {
    static C: Mutex<Option<(Instant, Option<String>, Option<(u8, u8)>)>> = Mutex::new(None);
    let mut g = C.lock().unwrap();
    if let Some((t, a, b)) = g.as_ref() { if t.elapsed() < Duration::from_millis(500) { return (a.clone(), *b); } }
    if sys::demo() { *g = Some((Instant::now(), Some("ES".into()), Some((2, 3)))); return (Some("ES".into()), Some((2, 3))); }
    let kb = unsafe {
        let n = GetKeyboardLayoutList(None);
        if n > 1 {
            let fg = HWND(crate::LAST_FG.load(Ordering::Relaxed) as *mut _);
            let hkl = GetKeyboardLayout(GetWindowThreadProcessId(fg, None)).0 as isize;
            lang_name(hkl).rsplit(" · ").next().map(|s| s.to_string()).filter(|s| !s.is_empty())
        } else { None }
    };
    // The context thread already follows the desktop (registry change notification)
    let desk = if VD_WATCHED.load(Ordering::Relaxed) { *VD_NOW.lock().unwrap() } else { desktop_now().map(|(i, t, _)| (i, t)) };
    *g = Some((Instant::now(), kb.clone(), desk));
    (kb, desk)
}

/// "Español · ES": native name and short code of a keyboard layout.
fn lang_name(hkl: isize) -> String {
    use windows::Win32::Globalization::*;
    unsafe {
        let lcid = (hkl & 0xFFFF) as u32;
        let mut loc = [0u16; 85];
        let n = LCIDToLocaleName(lcid, Some(&mut loc), 0);
        if n <= 1 { return String::new(); }
        let locname = String::from_utf16_lossy(&loc[..n as usize - 1]);
        let mut nm = [0u16; 128];
        let m = GetLocaleInfoEx(PCWSTR(loc.as_ptr()), LOCALE_SNATIVELANGUAGENAME, Some(&mut nm));
        let mut name = if m > 1 { String::from_utf16_lossy(&nm[..m as usize - 1]) } else { locname.clone() };
        if let Some(c) = name.chars().next() { name = c.to_uppercase().collect::<String>() + &name[c.len_utf8()..]; }
        let code = locname.split('-').next().unwrap_or("").to_uppercase();
        format!("{name} · {code}")
    }
}

/// Current (desktop index, count), kept by the context thread while `VD_WATCHED`.
static VD_NOW: Mutex<Option<(u8, u8)>> = Mutex::new(None);
static VD_WATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Signalled when a registry key of the user, or anything under it, changes. One thread arms it and waits.
struct RegWatch { key: windows::Win32::System::Registry::HKEY, ev: HANDLE }

impl RegWatch {
    fn new(path: PCWSTR) -> Option<RegWatch> {
        use windows::Win32::System::Registry::*;
        unsafe {
            let mut key = HKEY::default();
            RegOpenKeyExW(HKEY_CURRENT_USER, path, None, KEY_NOTIFY, &mut key).ok().ok()?;
            let Ok(ev) = windows::Win32::System::Threading::CreateEventW(None, false, false, None) else { let _ = RegCloseKey(key); return None };
            let w = RegWatch { key, ev };
            w.arm().then_some(w)
        }
    }
    /// Asks for the next change. After a signal, arm before reading, so nothing is missed.
    fn arm(&self) -> bool {
        use windows::Win32::System::Registry::*;
        unsafe { RegNotifyChangeKeyValue(self.key, true, REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET, Some(self.ev), true).is_ok() }
    }
}

/// Wakes `context_thread` (auto-reset event; 0 until it starts).
static CONTEXT_EV: AtomicIsize = AtomicIsize::new(0);

/// The active window or the keyboard language may have changed.
pub(crate) fn context_poke() {
    let h = CONTEXT_EV.load(Ordering::Relaxed);
    if h != 0 { unsafe { let _ = windows::Win32::System::Threading::SetEvent(HANDLE(h as _)); } }
}

/// How long the context thread may sleep: virtual desktops and most language changes wake it. With several
/// keyboard layouts a slow check catches the ones made with the mouse.
fn context_wait(vd_watched: bool, layouts: i32) -> u32 {
    if !vd_watched { 250 } else if layouts > 1 { 1000 } else { 5000 }
}

/// Keyboard language, virtual desktop, and the CPU and memory warnings.
fn context_thread() {
    let mut last_fg = HWND::default();
    let mut last_hkl = 0isize;
    let mut last_desk: Option<u8> = None;
    let mut last_vd: Option<String> = None;
    let mut mem_warned = false;
    // CPU sampled every 5 s; warns after 2 min above the threshold, re-arms below 70 %
    let cpu_cfg = || sys::config_value("alerta_cpu").and_then(|v| v.parse::<u32>().ok()).unwrap_or(90);
    let mut cpu_limit;
    let mut cpu_prev: Option<(u64, u64)> = None;
    let mut cpu_high = 0u32;
    let mut cpu_warned = false;
    const STATS: Duration = Duration::from_secs(5);
    const VD_RECHECK: Duration = Duration::from_secs(10);
    let mut stats_at = Instant::now();
    let mut vd_at = None::<Instant>;
    // Desktop registry reads only when the key changes; without the watch, every tick
    let vd = RegWatch::new(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops"));
    VD_WATCHED.store(false, Ordering::Relaxed);
    let mut evs: Vec<HANDLE> = Vec::new();
    if let Ok(e) = unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, None) } {
        CONTEXT_EV.store(e.0 as isize, Ordering::Relaxed);
        evs.push(e);
    }
    if let Some(w) = &vd { evs.push(w.ev); }
    loop {
        let ms = context_wait(vd.is_some(), unsafe { GetKeyboardLayoutList(None) });
        let ms = ms.min(STATS.saturating_sub(stats_at.elapsed()).as_millis() as u32 + 1);
        let hit = if evs.is_empty() { std::thread::sleep(Duration::from_millis(ms as u64)); None } else {
            let r = unsafe { WaitForMultipleObjects(&evs, false, ms) };
            evs.get((r.0 as usize).wrapping_sub(WAIT_OBJECT_0.0 as usize)).copied()
        };
        let vd_changed = hit.is_some() && vd.as_ref().is_some_and(|w| Some(w.ev) == hit) && { vd.as_ref().map(RegWatch::arm); true };
        // The new layout takes a moment to reach the window after the keys
        if hit.is_some() && !vd_changed { std::thread::sleep(Duration::from_millis(60)); }
        unsafe {
            // Language: only counts if it changes within the SAME window (Win+Space, Alt+Shift)
            let fg = GetForegroundWindow();
            if !fg.is_invalid() && fg != bar_hwnd() {
                let tid = GetWindowThreadProcessId(fg, None);
                let hkl = GetKeyboardLayout(tid).0 as isize;
                if fg == last_fg && hkl != last_hkl && last_hkl != 0 && hkl != 0 {
                    *LANG.lock().unwrap() = lang_name(hkl);
                    show(Hud::Lang, 1600);
                }
                last_fg = fg; last_hkl = hkl;
            }
        }
        // Plus a slow recheck in case Explorer recreates the key
        if vd_changed || vd.is_none() || vd_at.is_none_or(|t| t.elapsed() >= VD_RECHECK) {
            vd_at = Some(Instant::now());
            let d = desktop_now();
            let idx = d.as_ref().map(|x| x.0);
            *VD_NOW.lock().unwrap() = d.as_ref().map(|x| (x.0, x.1));
            VD_WATCHED.store(vd.is_some(), Ordering::Relaxed);
            if let Some((i, t, name)) = d {
                if let Some(l) = last_desk.filter(|l| *l != i) {
                    *DESK_NAME.lock().unwrap() = name;
                    DESK_FROM.store(l, Ordering::Relaxed);
                    show(Hud::Desk(i, t), 1600);
                }
            }
            last_desk = idx;
            // Per-desktop widgets: on every desktop change and on first read
            let id = desktop_id();
            if id.is_some() && id != last_vd {
                last_vd = id;
                unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_VDESK, WPARAM(0), LPARAM(0)); }
            }
        }
        if stats_at.elapsed() < STATS { continue; }
        stats_at = Instant::now();
        // Re-read: Settings can change the threshold at runtime
        cpu_limit = cpu_cfg();
        if cpu_limit > 0 {
            if let Some(pct) = cpu_sample(&mut cpu_prev) {
                if pct >= cpu_limit { cpu_high += 1; } else { cpu_high = 0; }
                if cpu_high >= 24 && !cpu_warned { cpu_warned = true; show(Hud::Cpu(pct.min(100) as u8), 4000); }
                if pct < 70 { cpu_warned = false; }
            }
        }
        // Memory: warn once above 90 %, re-arm below 80 %
        let mut ms = windows::Win32::System::SystemInformation::MEMORYSTATUSEX { dwLength: std::mem::size_of::<windows::Win32::System::SystemInformation::MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { windows::Win32::System::SystemInformation::GlobalMemoryStatusEx(&mut ms) }.is_ok() {
            let l = ms.dwMemoryLoad;
            if l >= 90 && !mem_warned { mem_warned = true; show(Hud::Mem(l as u8), 3500); }
            if l < 80 { mem_warned = false; }
        }
    }
}

/// CPU usage (%) since the previous sample.
fn cpu_sample(prev: &mut Option<(u64, u64)>) -> Option<u32> {
    let (mut idle, mut kern, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { windows::Win32::System::Threading::GetSystemTimes(Some(&mut idle), Some(&mut kern), Some(&mut user)).ok()?; }
    let v = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    // Kernel time already includes idle time
    let (i, t) = (v(idle), v(kern) + v(user));
    let out = prev.map(|(pi, pt)| { let dt = t.saturating_sub(pt).max(1); 100 - (i.saturating_sub(pi) * 100 / dt).min(100) as u32 });
    *prev = Some((i, t));
    out
}

pub fn start() {
    std::thread::spawn(context_thread);
    std::thread::spawn(volume_thread);
    std::thread::spawn(brightness_thread);
    std::thread::spawn(net_thread);
    crate::keyhook::start();
    std::thread::spawn(watch_thread);
    std::thread::spawn(dl_thread);
}

pub(crate) fn known_folder(id: &windows::core::GUID) -> Option<String> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn list(dir: &str) -> std::collections::HashSet<String> {
    std::fs::read_dir(dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default()
}

/// Partial downloads and temp files don't count
fn partial(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with('~') || [".crdownload", ".part", ".partial", ".tmp", ".download", ".opdownload"].iter().any(|e| n.ends_with(e))
}

/// Downloads and Screenshots via file-system change notifications, no polling.
fn watch_thread() {
    use windows::Win32::Storage::FileSystem::*;
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let dirs: Vec<(String, Hud)> = [(known_folder(&FOLDERID_Downloads), Hud::Download), (known_folder(&FOLDERID_Screenshots), Hud::Shot)]
        .into_iter().filter_map(|(d, k)| d.map(|d| (d, k))).collect();
    let mut seen: Vec<std::collections::HashSet<String>> = dirs.iter().map(|(d, _)| list(d)).collect();
    let handles: Vec<HANDLE> = dirs.iter().filter_map(|(d, _)| unsafe { FindFirstChangeNotificationW(&HSTRING::from(d.as_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME).ok() }).collect();
    if handles.len() != dirs.len() || handles.is_empty() { return; }
    let mut ver = 0u64;
    loop {
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        let i = (r.0 as usize).wrapping_sub(WAIT_OBJECT_0.0 as usize);
        if i >= handles.len() { std::thread::sleep(Duration::from_secs(1)); continue; }
        // Let the writer finish first
        std::thread::sleep(Duration::from_millis(600));
        let (dir, kind) = &dirs[i];
        let now = list(dir);
        let fresh: Vec<String> = now.iter().filter(|n| !seen[i].contains(*n) && !partial(n)).cloned().collect();
        seen[i] = now;
        if let Some(name) = fresh.last() {
            let path = format!("{dir}\\{name}");
            // Wait for a stable size: the file is complete
            let size = || std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            let mut s0 = size();
            for _ in 0..10 { std::thread::sleep(Duration::from_millis(400)); let s1 = size(); if s1 == s0 && s1 > 0 { break; } s0 = s1; }
            if std::path::Path::new(&path).is_file() {
                let thumb = if *kind == Hud::Shot { load_file_square(&path).map(Arc::new) } else { None };
                ver += 1;
                *LAST_FILE.lock().unwrap() = Some((path, thumb, ver));
                show(*kind, 4000);
            }
        }
        unsafe { let _ = FindNextChangeNotification(handles[i]); }
    }
}
/// Minutes to full at the current charge rate (None if not charging or unknown).
pub fn charge_eta() -> Option<u32> {
    if sys::demo() { return Some(74); }
    use windows::Devices::Power::Battery;
    let r = Battery::AggregateBattery().ok()?.GetReport().ok()?;
    let rate = r.ChargeRateInMilliwatts().ok()?.Value().ok()?;
    let rem = r.RemainingCapacityInMilliwattHours().ok()?.Value().ok()?;
    let full = r.FullChargeCapacityInMilliwattHours().ok()?.Value().ok()?;
    eta_minutes(rate, rem, full)
}

/// `rate` in mW, capacities in mWh.
pub fn eta_minutes(rate: i32, rem: i32, full: i32) -> Option<u32> {
    if rate <= 0 || full <= 0 || rem >= full { return None; }
    let m = ((full - rem) as f64 / rate as f64 * 60.0).round() as u32;
    (1..=24 * 60).contains(&m).then_some(m)
}

/// "1 h 20 min", "35 min".
pub fn hm(m: u32) -> String { if m >= 60 { format!("{} h {} min", m / 60, m % 60) } else { format!("{m} min") } }

/// Download in progress: name (without temp extension), bytes so far and speed (bytes/s).
pub static DL: Mutex<Option<(String, u64, f32)>> = Mutex::new(None);

/// "photo.jpg.crdownload" → "photo.jpg".
pub fn dl_name(n: &str) -> String {
    let low = n.to_lowercase();
    for e in [".crdownload", ".part", ".partial", ".download", ".opdownload"] {
        if low.ends_with(e) { return n[..n.len() - e.len()].to_string(); }
    }
    n.to_string()
}

/// Every second, looks for a growing partial file in Downloads.
fn dl_thread() {
    use windows::Win32::UI::Shell::FOLDERID_Downloads;
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    if sys::demo() && std::env::var_os("MACBAR_DLTEST").is_some() {
        // Visual test: fake download growing at ~6 MB/s for 12 s
        std::thread::sleep(Duration::from_secs(2));
        show(Hud::DlStart, 2400);
        for i in 0..12u64 {
            *DL.lock().unwrap() = Some(("ubuntu-24.04-desktop-amd64.iso".into(), (i + 1) * 6_200_000, 6_200_000.0));
            unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); }
            std::thread::sleep(Duration::from_secs(1));
        }
        *DL.lock().unwrap() = None;
        return;
    }
    let Some(dir) = known_folder(&FOLDERID_Downloads) else { return };
    let mut last: Option<(String, u64)> = None;
    let mut speed = 0.0f32;
    let mut was = false;
    // Idle, it sleeps until something is created, renamed or written in Downloads; polls only mid-download
    let watch = unsafe {
        use windows::Win32::Storage::FileSystem::*;
        FindFirstChangeNotificationW(&HSTRING::from(dir.as_str()), false, FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE).ok()
    };
    loop {
        match watch {
            Some(h) if !was => unsafe {
                let _ = WaitForSingleObject(h, INFINITE);
                // Let a burst of changes settle, then re-arm before looking
                std::thread::sleep(Duration::from_millis(300));
                let _ = windows::Win32::Storage::FileSystem::FindNextChangeNotification(h);
            },
            _ => std::thread::sleep(Duration::from_secs(1)),
        }
        // Most recently modified, if within the last 8 s
        let best = std::fs::read_dir(&dir).ok().and_then(|rd| rd.flatten().filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            let low = n.to_lowercase();
            if ![".crdownload", ".part", ".partial", ".download", ".opdownload"].iter().any(|x| low.ends_with(x)) { return None; }
            let m = e.metadata().ok()?;
            let age = m.modified().ok()?.elapsed().ok()?;
            (age < Duration::from_secs(8)).then_some((n, m.len(), age))
        }).min_by_key(|x| x.2));
        let now = best.map(|(n, len, _)| {
            let d = match &last { Some((ln, l)) if *ln == n => len.saturating_sub(*l) as f32, _ => 0.0 };
            speed = if last.as_ref().is_some_and(|x| x.0 == n) { speed * 0.6 + d * 0.4 } else { 0.0 };
            last = Some((n.clone(), len));
            (dl_name(&n), len, speed)
        });
        if now.is_none() { last = None; speed = 0.0; }
        let started = now.is_some() && !was;
        was = now.is_some();
        let changed = { let mut g = DL.lock().unwrap(); let c = g.is_some() != now.is_some() || g.as_ref().map(|x| x.1) != now.as_ref().map(|x| x.1); *g = now; c };
        if started { show(Hud::DlStart, 2400); }
        if changed { unsafe { let _ = PostMessageW(Some(bar_hwnd()), WM_HUD, WPARAM(1), LPARAM(0)); } }
    }
}

/// "45.2 MB", "870 KB" (decimal comma per locale).
pub fn human_bytes(b: f64) -> String {
    let (v, u) = if b >= 1e9 { (b / 1e9, "GB") } else if b >= 1e6 { (b / 1e6, "MB") } else { (b / 1e3, "KB") };
    let s = if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{} {u}", if !crate::i18n::comma() { s } else { s.replace('.', ",") })
}

/// Mouse wheel over the notch: 2 % steps.
pub fn nudge_volume(steps: i32) {
    if let Some(v) = endpoint() {
        unsafe {
            let cur = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
            let n = (cur + steps as f32 * 0.02).clamp(0.0, 1.0);
            let _ = v.SetMasterVolumeLevelScalar(n, std::ptr::null());
            if n > 0.0 { let _ = v.SetMute(false, std::ptr::null()); }
            show(Hud::Volume(n, false), 1600);
        }
    }
}

/// Files dropped on the notch shelf: path and converted 64 px icon.
pub static SHELF: Mutex<Vec<(String, Option<Arc<Vec<u8>>>)>> = Mutex::new(Vec::new());
pub static SHELF_VER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Explorer thumbnail cropped square; falls back to the regular icon.
pub fn file_icon(path: &str) -> Option<Vec<u8>> {
    unsafe {
        let wic: Option<IWICImagingFactory> = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();
        if let (Some(wic), Ok(f)) = (&wic, SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&HSTRING::from(path), None::<&windows::Win32::System::Com::IBindCtx>)) {
            // Double size so the centre crop stays sharp on non-square images
            if let Ok(hb) = f.GetImage(SIZE { cx: 2 * ART_PX as i32, cy: 2 * ART_PX as i32 }, SIIGBF_RESIZETOFIT) {
                let src = wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok();
                let _ = DeleteObject(hb.into());
                if let Some(px) = src.and_then(|s| wic_square(wic, &s.into())) { return Some(px); }
            }
        }
        file_icon_small(path)
    }
}

fn file_icon_small(path: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut fi = SHFILEINFOW::default();
        let r = SHGetFileInfoW(&HSTRING::from(path), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut fi), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || fi.hIcon.is_invalid() { return None; }
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bmp = wic.CreateBitmapFromHICON(fi.hIcon).ok();
        let _ = DestroyIcon(fi.hIcon);
        wic_square(&wic, &bmp?.into())
    }
}

pub fn shelf_add(paths: Vec<String>) {
    let n = {
        let mut s = SHELF.lock().unwrap();
        for p in paths {
            if s.iter().any(|(x, _)| *x == p) { continue; }
            let ic = file_icon(&p).map(Arc::new);
            s.push((p, ic));
        }
        while s.len() > 8 { s.remove(0); }
        s.len()
    };
    SHELF_VER.fetch_add(1, Ordering::Relaxed);
    if n > 0 { show(Hud::Shelf, 1800); }
}

pub fn shelf_remove(path: &str) { SHELF.lock().unwrap().retain(|x| x.0 != path); SHELF_VER.fetch_add(1, Ordering::Relaxed); unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }

pub fn shelf_clear() { SHELF.lock().unwrap().clear(); SHELF_VER.fetch_add(1, Ordering::Relaxed); unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); } }

/// Preview of the last copied item (truncated text, image or file count).
pub static CLIP: Mutex<String> = Mutex::new(String::new());

/// On WM_CLIPBOARDUPDATE: reads what was copied, only to describe it in the notice.
pub fn clipboard_changed(hwnd: HWND) {
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    unsafe {
        let mut desc = String::new();
        for _ in 0..3 {
            if OpenClipboard(Some(hwnd)).is_ok() {
                // Password managers mark copies as private: neither read nor announced
                let private = [
                    windows::core::w!("ExcludeClipboardContentFromMonitorProcessing"),
                    windows::core::w!("CanIncludeInClipboardHistory"),
                    windows::core::w!("Clipboard Viewer Ignore"),
                ]
                .iter()
                .any(|f| { let id = RegisterClipboardFormatW(*f); id != 0 && IsClipboardFormatAvailable(id).is_ok() });
                if private { let _ = CloseClipboard(); return; }
                if let Ok(h) = GetClipboardData(13 /* CF_UNICODETEXT */) {
                    let p = GlobalLock(HGLOBAL(h.0)) as *const u16;
                    if !p.is_null() {
                        let mut n = 0; while *p.add(n) != 0 && n < 400 { n += 1; }
                        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                        let _ = GlobalUnlock(HGLOBAL(h.0));
                        let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
                        desc = format!("“{}”", trunc(&one, 28));
                    }
                } else if IsClipboardFormatAvailable(15 /* CF_HDROP */).is_ok() {
                    if let Ok(h) = GetClipboardData(15) {
                        let n = DragQueryFileW(HDROP(h.0), u32::MAX, None);
                        desc = if n == 1 { crate::i18n::t("1 archivo").into() } else { crate::i18n::tf("{} archivos", &[&n]) };
                    }
                } else if IsClipboardFormatAvailable(8 /* CF_DIB */).is_ok() {
                    desc = crate::i18n::t("Imagen").into();
                }
                let _ = CloseClipboard();
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if desc.is_empty() { return; }
        *CLIP.lock().unwrap() = desc;
        show(Hud::Copied, 1500);
    }
}
#[cfg(test)]
mod tests_dl {
    use super::*;

    #[test]
    fn cached_reading_holds_until_event_or_ttl() {
        let s = Duration::from_secs;
        assert!(still_fresh(s(5), false, s(30)));
        assert!(!still_fresh(s(5), true, s(30)));
        assert!(!still_fresh(s(30), false, s(30)));
        assert!(!still_fresh(Duration::ZERO, false, Duration::ZERO));
    }

    #[test]
    fn downloads_and_charging() {
        assert_eq!(dl_name("foto.jpg.crdownload"), "foto.jpg");
        assert_eq!(dl_name("juego.zip.part"), "juego.zip");
        assert_eq!(dl_name("normal.pdf"), "normal.pdf");
        // 50 of 60 Wh at 20 W: 30 min
        assert_eq!(eta_minutes(20_000, 50_000, 60_000), Some(30));
        assert_eq!(eta_minutes(0, 50_000, 60_000), None);
        assert_eq!(eta_minutes(20_000, 60_000, 60_000), None);
        assert_eq!(hm(80), "1 h 20 min");
        assert_eq!(hm(35), "35 min");
        assert!(human_bytes(45_200_000.0).starts_with("45"));
        assert!(human_bytes(1_300_000_000.0).ends_with("GB"));
    }
}
#[cfg(test)]
mod focus_tests {
    #[test]
    fn minutes() {
        use super::minutes_of as m;
        assert_eq!(m(""), Some(60));
        assert_eq!(m("45"), Some(45));
        assert_eq!(m("45 min"), Some(45));
        assert_eq!(m("90m"), Some(90));
        assert_eq!(m("1 h"), Some(60));
        assert_eq!(m("1,5 h"), Some(90));
        assert_eq!(m("2 horas"), Some(120));
        assert_eq!(m("0"), None);
        assert_eq!(m("mañana"), None);
    }
}

#[cfg(test)]
mod live_read {
    /// Read-only: `cargo test -- --ignored capture_and_print --nocapture`.
    #[test]
    #[ignore]
    fn capture_and_print() { println!("graba={} impresion={:?}", super::screen_captured(), super::print_jobs()); }
}
