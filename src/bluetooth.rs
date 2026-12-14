//! Bluetooth: bar icon, paired devices panel and island notice on connect/disconnect.
//!
//! Radio via Windows.Devices.Radios; paired devices (classic and LE) via Windows.Devices.Enumeration with
//! a DeviceWatcher per kind; battery is DEVPKEY_Bluetooth_Battery on a PnP node, joined by container.
//! Windows has no reliable public API to connect classic audio, so clicking a device opens Settings.

use super::*;
use popup::{Content, Re, Ui};
use std::collections::HashMap;
use std::sync::atomic::AtomicU8;
use std::sync::mpsc::{channel as bt_channel, Receiver, RecvTimeoutError, Sender};
use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind, DeviceWatcher, DeviceWatcherStatus};
use windows::Foundation::{IPropertyValue, PropertyType, TypedEventHandler};

/// Device kind (from its Bluetooth class, BLE Appearance or, failing that, its name).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum DeviceKind { Other = 0, Headphones = 1, Speaker = 2, Mouse = 3, Keyboard = 4, Gamepad = 5, Phone = 6, Computer = 7, Watch = 8 }

impl DeviceKind {
    pub fn from_u8(v: u8) -> DeviceKind {
        [DeviceKind::Other, DeviceKind::Headphones, DeviceKind::Speaker, DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Gamepad, DeviceKind::Phone, DeviceKind::Computer, DeviceKind::Watch]
            .get(v as usize).copied().unwrap_or(DeviceKind::Other)
    }
    /// Segoe Fluent / MDL2 glyph.
    pub fn glyph(self) -> &'static str {
        match self {
            DeviceKind::Headphones => "\u{E7F6}",
            DeviceKind::Speaker => "\u{E7F5}",
            DeviceKind::Mouse => "\u{E962}",
            DeviceKind::Keyboard => "\u{E765}",
            DeviceKind::Gamepad => "\u{E7FC}",
            DeviceKind::Phone => "\u{E8EA}",
            DeviceKind::Computer => "\u{E7F8}",
            DeviceKind::Watch => "\u{E916}",
            DeviceKind::Other => "\u{E702}",
        }
    }
}

/// Island notice glyph for the kind stored in `Hud::Bt`.
pub fn glyph_of(t: u8) -> &'static str { DeviceKind::from_u8(t).glyph() }

/// Kind from the classic Class of Device: major and minor class.
pub fn kind_from_cod(major: u32, minor: u32) -> DeviceKind {
    match major {
        1 => DeviceKind::Computer,
        2 => DeviceKind::Phone,
        // Audio/video: 1 headset, 2 hands-free, 6 headphones; 5 speaker, 7 portable audio, 8 car, 10 hi-fi.
        4 => match minor { 1 | 2 | 6 => DeviceKind::Headphones, 5 | 7 | 8 | 10 => DeviceKind::Speaker, _ => DeviceKind::Headphones },
        // Peripherals: high two bits = keyboard (1), pointer (2) or both (3); low bits = gamepad etc.
        5 => match ((minor >> 4) & 3, minor & 0xF) {
            (1, _) | (3, _) => DeviceKind::Keyboard,
            (2, _) => DeviceKind::Mouse,
            (_, 1) | (_, 2) => DeviceKind::Gamepad,
            _ => DeviceKind::Other,
        },
        7 => DeviceKind::Watch,
        _ => DeviceKind::Other,
    }
}

/// Kind from the BLE Appearance (category = value >> 6).
pub fn kind_from_ble(appearance: u32) -> DeviceKind {
    match (appearance >> 6, appearance & 0x3F) {
        (1, _) => DeviceKind::Phone,
        (2, _) => DeviceKind::Computer,
        (3, _) => DeviceKind::Watch,
        // HID: 1 keyboard, 2 mouse, 3 joystick, 4 gamepad
        (15, 1) => DeviceKind::Keyboard,
        (15, 2) => DeviceKind::Mouse,
        (15, 3) | (15, 4) => DeviceKind::Gamepad,
        // Audio sink (speakers) and wearable audio (earbuds, headphones)
        (33, _) => DeviceKind::Speaker,
        (37, _) => DeviceKind::Headphones,
        _ => DeviceKind::Other,
    }
}

/// Last resort: by name ("AirPods", "Keyboard", "MX Master"…).
pub fn kind_from_name(name: &str) -> DeviceKind {
    let n = name.to_lowercase();
    let has = |ws: &[&str]| ws.iter().any(|w| n.contains(w));
    if has(&["airpods", "buds", "headphone", "headset", "auricular", "cascos", "wh-", "wf-", "earbud", "beats"]) { DeviceKind::Headphones }
    else if has(&["keyboard", "teclado", "k380", "k780", "keys"]) { DeviceKind::Keyboard }
    else if has(&["mouse", "ratón", "raton", "mx master", "mx anywhere", "trackpad"]) { DeviceKind::Mouse }
    else if has(&["controller", "gamepad", "mando", "dualsense", "dualshock", "joy-con"]) { DeviceKind::Gamepad }
    else if has(&["speaker", "altavoz", "jbl", "soundlink", "boom", "flip", "charge", "soundbar"]) { DeviceKind::Speaker }
    else if has(&["iphone", "galaxy", "pixel", "phone", "móvil", "movil"]) { DeviceKind::Phone }
    else if has(&["watch", "reloj"]) { DeviceKind::Watch }
    else { DeviceKind::Other }
}

/// "AirPods Pro · 80 %" (with battery) or just the name. English uses "80%".
pub fn with_battery(name: &str, batt: Option<u8>, en: bool) -> String {
    match batt {
        Some(b) if en => format!("{name} · {b}%"),
        Some(b) => format!("{name} · {b} %"),
        None => name.to_string(),
    }
}

/// How long a connection change must hold before it is announced (faster flapping is ignored).
pub const HOLD: Duration = Duration::from_secs(2);

/// Debounces connection changes: the initial state (at startup) isn't announced, and a change only
/// counts once it lasts `HOLD`.
#[derive(Default)]
pub struct Debounce { base: Option<HashMap<String, bool>>, pend: HashMap<String, (bool, Instant)> }

impl Debounce {
    /// Current state of each device -> settled changes to announce (id, connected).
    pub fn step(&mut self, now: Instant, cur: &[(String, bool)]) -> Vec<(String, bool)> {
        let Some(base) = self.base.as_mut() else {
            self.base = Some(cur.iter().cloned().collect());
            return Vec::new();
        };
        let mut out = Vec::new();
        for (id, c) in cur {
            let b = base.get(id).copied().unwrap_or(false);
            if *c == b { self.pend.remove(id); continue; }
            match self.pend.get(id) {
                Some((s, t)) if s == c => {
                    if now.saturating_duration_since(*t) >= HOLD {
                        out.push((id.clone(), *c));
                        base.insert(id.clone(), *c);
                        self.pend.remove(id);
                    }
                }
                _ => { self.pend.insert(id.clone(), (*c, now)); }
            }
        }
        // Unpaired devices are forgotten.
        base.retain(|id, _| cur.iter().any(|(x, _)| x == id));
        self.pend.retain(|id, _| cur.iter().any(|(x, _)| x == id));
        out
    }
    /// Is some change waiting to see if it holds?
    pub fn pending(&self) -> bool { !self.pend.is_empty() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dev { pub id: String, pub name: String, pub kind: DeviceKind, pub connected: bool, pub battery: Option<u8> }

#[derive(Clone, Default)]
struct State {
    /// None = no Bluetooth radio (or not read yet); Some(on)
    radio: Option<bool>,
    /// The radio has been looked up at least once.
    checked: bool,
    devs: Vec<Dev>,
    /// Radio switching (the toggle already shows its new position).
    busy: bool,
}
static ST: Mutex<State> = Mutex::new(State { radio: None, checked: false, devs: Vec::new(), busy: false });

/// Text of the last island notice ("AirPods Pro · 80 %").
pub static NOTE: Mutex<String> = Mutex::new(String::new());

enum Msg { Wake, Radio(bool) }
static TX: OnceLock<Sender<Msg>> = OnceLock::new();

fn send(m: Msg) { if let Some(tx) = TX.get() { let _ = tx.send(m); } }

/// Starts the thread that watches the radio and devices.
pub fn start() {
    let (tx, rx) = bt_channel();
    if TX.set(tx).is_err() { return; }
    std::thread::spawn(move || worker(rx));
}

/// 0 = unread, 1 = yes, 2 = no. Cached because the bar checks them every frame.
static BAR_OPT: AtomicU8 = AtomicU8::new(0);
static HUD_OPT: AtomicU8 = AtomicU8::new(0);

fn opt(cache: &AtomicU8, key: &str) -> bool {
    let v = cache.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = !sys::config_value(key).is_some_and(|v| v.eq_ignore_ascii_case("no"));
    cache.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}
fn set_opt(cache: &AtomicU8, key: &str, on: bool) {
    cache.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    sys::set_config_value(key, if on { "si" } else { "no" });
}

/// "Show Bluetooth in the bar" (on unless set otherwise).
pub fn bar_opt() -> bool { opt(&BAR_OPT, "bluetooth_barra") }
pub fn set_bar_opt(on: bool) {
    set_opt(&BAR_OPT, "bluetooth_barra", on);
    unsafe { let _ = InvalidateRect(Some(bar_hwnd()), None, false); }
}
/// Bluetooth notices on the island.
pub fn hud_opt() -> bool { opt(&HUD_OPT, "avisos_bluetooth") }
pub fn set_hud_opt(on: bool) { set_opt(&HUD_OPT, "avisos_bluetooth", on); }

/// Lowest battery among connected devices that report one, shown next to the icon.
pub fn lowest_battery() -> Option<u8> {
    if !bar_opt() { return None; }
    if sys::demo() { return demo_devs().iter().filter(|d| d.connected).filter_map(|d| d.battery).min(); }
    ST.lock().unwrap().devs.iter().filter(|d| d.connected).filter_map(|d| d.battery).min()
}

/// What the bar paints: None = hidden (no radio, disabled in Settings or not read yet);
/// Some((radio on, any device connected)).
pub fn bar() -> Option<(bool, bool)> {
    if !bar_opt() { return None; }
    let s = ST.lock().unwrap();
    let on = s.radio?;
    Some((on, on && s.devs.iter().any(|d| d.connected)))
}

const P_CONN: &str = "System.Devices.Aep.IsConnected";
const P_CONT: &str = "System.Devices.Aep.ContainerId";
const P_MAJOR: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const P_MINOR: &str = "System.Devices.Aep.Bluetooth.Cod.Minor";
const P_APPEAR: &str = "System.Devices.Aep.Bluetooth.Le.Appearance";
/// DEVPKEY_Bluetooth_Battery (percent, on the device's PnP node)
const P_BATT: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
const P_DEV_CONT: &str = "System.Devices.ContainerId";

fn props(list: &[&str]) -> windows_collections::IIterable<HSTRING> {
    windows_collections::IIterable::<HSTRING>::from(list.iter().map(|s| HSTRING::from(*s)).collect::<Vec<_>>())
}

fn pv(d: &DeviceInformation, k: &str) -> Option<IPropertyValue> {
    let m = d.Properties().ok()?;
    let v = m.Lookup(&HSTRING::from(k)).ok()?;
    windows::core::Interface::cast::<IPropertyValue>(&v).ok()
}
fn pv_num(d: &DeviceInformation, k: &str) -> Option<u32> {
    let v = pv(d, k)?;
    match v.Type().ok()? {
        PropertyType::UInt8 => v.GetUInt8().ok().map(u32::from),
        PropertyType::UInt16 => v.GetUInt16().ok().map(u32::from),
        PropertyType::UInt32 => v.GetUInt32().ok(),
        PropertyType::Int16 => v.GetInt16().ok().map(|x| x as u32),
        PropertyType::Int32 => v.GetInt32().ok().map(|x| x as u32),
        _ => None,
    }
}
fn pv_bool(d: &DeviceInformation, k: &str) -> Option<bool> { pv(d, k)?.GetBoolean().ok() }
fn pv_guid(d: &DeviceInformation, k: &str) -> Option<String> { pv(d, k)?.GetGuid().ok().map(|g| format!("{g:?}").to_lowercase()) }

fn find(aqs: &HSTRING, list: &[&str], kind: DeviceInformationKind) -> Vec<DeviceInformation> {
    let Ok(op) = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(aqs, &props(list), kind) else { return Vec::new() };
    let Ok(c) = op.join() else { return Vec::new() };
    (0..c.Size().unwrap_or(0)).filter_map(|i| c.GetAt(i).ok()).collect()
}

fn selectors() -> Vec<HSTRING> {
    use windows::Devices::Bluetooth::{BluetoothDevice, BluetoothLEDevice};
    [BluetoothDevice::GetDeviceSelectorFromPairingState(true), BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)].into_iter().filter_map(|s| s.ok()).collect()
}

const AEP_PROPS: [&str; 5] = [P_CONN, P_CONT, P_MAJOR, P_MINOR, P_APPEAR];

/// Device battery: carried by one of its container's PnP nodes (hands-free, for headphones).
/// Only queried for connected devices.
fn battery(cont: &str) -> Option<u8> {
    let aqs = HSTRING::from(format!("{P_DEV_CONT}:=\"{{{cont}}}\""));
    find(&aqs, &[P_BATT], DeviceInformationKind::Device).iter().filter_map(|d| pv_num(d, P_BATT)).filter(|b| *b <= 100).max().map(|b| b as u8)
}

/// Paired devices (classic and BLE), one per container: connected first, then by name.
fn devices() -> Vec<Dev> {
    // One gadget can show up as both classic and BLE: merge by container.
    let mut by: Vec<(String, Dev)> = Vec::new();
    for (i, sel) in selectors().iter().enumerate() {
        let le = i == 1;
        for d in find(sel, &AEP_PROPS, DeviceInformationKind::AssociationEndpoint) {
            let id = d.Id().map(|s| s.to_string()).unwrap_or_default();
            let name = d.Name().map(|s| s.to_string()).unwrap_or_default();
            if name.trim().is_empty() { continue; }
            let cont = pv_guid(&d, P_CONT).unwrap_or_else(|| id.clone());
            let connected = pv_bool(&d, P_CONN).unwrap_or(false);
            let mut kind = if le { pv_num(&d, P_APPEAR).map(kind_from_ble).unwrap_or(DeviceKind::Other) } else {
                match (pv_num(&d, P_MAJOR), pv_num(&d, P_MINOR)) { (Some(a), Some(b)) => kind_from_cod(a, b), _ => DeviceKind::Other }
            };
            if kind == DeviceKind::Other { kind = kind_from_name(&name); }
            let dev = Dev { id: cont.clone(), name, kind: kind, connected, battery: None };
            match by.iter_mut().find(|(c, _)| *c == cont) {
                Some((_, o)) => {
                    // Keep "connected" if either says so, and fill in what's missing.
                    if dev.connected && !o.connected { o.connected = true; }
                    if o.kind == DeviceKind::Other { o.kind = dev.kind; }
                }
                None => by.push((cont, dev)),
            }
        }
    }
    let mut v: Vec<Dev> = by.into_iter().map(|x| x.1).collect();
    for d in v.iter_mut().filter(|d| d.connected) { d.battery = battery(&d.id); }
    sort(&mut v);
    v
}

/// Connected first, then by name.
pub fn sort(v: &mut [Dev]) {
    v.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

fn bt_radio() -> Option<windows::Devices::Radios::Radio> {
    use windows::Devices::Radios::{Radio, RadioKind};
    let l = Radio::GetRadiosAsync().and_then(|o| o.join()).ok()?;
    (0..l.Size().unwrap_or(0)).filter_map(|i| l.GetAt(i).ok()).find(|r| r.Kind().ok() == Some(RadioKind::Bluetooth))
}

/// Known devices and their battery (demo ones in demo mode).
pub fn devs() -> Vec<Dev> {
    if sys::demo() { return demo_devs(); }
    ST.lock().map(|s| s.devs.clone()).unwrap_or_default()
}

/// Fake devices for demo mode (MACBAR_DEMO=1).
pub fn demo_devs() -> Vec<Dev> {
    let d = |id: &str, n: &str, t, c, b| Dev { id: id.into(), name: n.into(), kind: t, connected: c, battery: b };
    vec![
        d("demo-airpods", "AirPods Pro", DeviceKind::Headphones, true, Some(80)),
        d("demo-mx", "MX Master 3S", DeviceKind::Mouse, true, Some(45)),
        d("demo-k380", "Teclado K380", DeviceKind::Keyboard, true, None),
        d("demo-jbl", "JBL Flip 6", DeviceKind::Speaker, false, None),
    ]
}

fn notify_all() {
    popup::notify(popup::Kind::Bluetooth);
    unsafe { let _ = PostMessageW(Some(bar_hwnd()), live::WM_NET, WPARAM(0), LPARAM(0)); }
}

/// Announces a connection change on the island (if Bluetooth notices are on).
fn announce(d: &Dev, connected: bool) {
    if !hud_opt() { return; }
    let txt = if connected { with_battery(&trunc(&d.name, 28), d.battery, i18n::en()) } else { i18n::tf("{} · desconectado", &[&trunc(&d.name, 28)]) };
    *NOTE.lock().unwrap() = txt;
    live::show(live::Hud::Bt(connected, d.kind as u8), 2600);
}

/// Visual test of the notice (MACBAR_BTTEST=aviso_on|aviso_off) with the demo AirPods.
pub fn test_hud(connected: bool) {
    let d = demo_devs().remove(0);
    let txt = if connected { with_battery(&d.name, d.battery, i18n::en()) } else { i18n::tf("{} · desconectado", &[&d.name]) };
    *NOTE.lock().unwrap() = txt;
    live::show(live::Hud::Bt(connected, d.kind as u8), 8000);
}

fn worker(rx: Receiver<Msg>) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    if sys::demo() {
        { let mut s = ST.lock().unwrap(); s.radio = Some(true); s.checked = true; s.devs = demo_devs(); }
        notify_all();
        // The toggle only changes the fake state, never the real radio.
        while let Ok(m) = rx.recv() {
            if let Msg::Radio(on) = m { let mut s = ST.lock().unwrap(); s.radio = Some(on); s.busy = false; }
            notify_all();
        }
        return;
    }
    let radio = bt_radio();
    {
        let mut s = ST.lock().unwrap();
        s.checked = true;
        s.radio = radio.as_ref().and_then(|r| r.State().ok()).map(|st| st == windows::Devices::Radios::RadioState::On);
    }
    // No radio: nothing to watch (and no bar icon).
    let Some(radio) = radio else { notify_all(); return };
    let tx = TX.get().cloned();
    let wake = move || { if let Some(t) = &tx { let _ = t.send(Msg::Wake); } };
    { let w = wake.clone(); let _ = radio.StateChanged(&TypedEventHandler::new(move |_, _| { w(); Ok(()) })); }
    let make_watchers = || -> Vec<DeviceWatcher> {
        selectors().iter().filter_map(|sel| {
            let w = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(sel, &props(&AEP_PROPS), DeviceInformationKind::AssociationEndpoint).ok()?;
            let (a, b, c) = (wake.clone(), wake.clone(), wake.clone());
            let _ = w.Added(&TypedEventHandler::new(move |_, _| { a(); Ok(()) }));
            let _ = w.Updated(&TypedEventHandler::new(move |_, _| { b(); Ok(()) }));
            let _ = w.Removed(&TypedEventHandler::new(move |_, _| { c(); Ok(()) }));
            w.Start().ok()?;
            Some(w)
        }).collect()
    };
    let mut watchers = make_watchers();
    let mut debounce = Debounce::default();
    let mut last_read = Instant::now() - Duration::from_secs(60);
    loop {
        // Watcher events come in bursts: wait a bit and coalesce.
        let now = Instant::now();
        if now.duration_since(last_read) >= Duration::from_millis(400) {
            last_read = now;
            let on = radio.State().ok().map(|st| st == windows::Devices::Radios::RadioState::On);
            let devs = if on == Some(true) { devices() } else { Vec::new() };
            let cur: Vec<(String, bool)> = devs.iter().map(|d| (d.id.clone(), d.connected)).collect();
            // Radio off isn't a disconnect of each device (the toggle already says it).
            let firm = if on == Some(true) { debounce.step(now, &cur) } else { debounce = Debounce::default(); Vec::new() };
            let changed = {
                let mut s = ST.lock().unwrap();
                let c = s.radio != on || s.devs != devs;
                s.radio = on;
                s.devs = devs.clone();
                c
            };
            if let Some((id, c)) = firm.last() {
                if let Some(d) = devs.iter().find(|d| d.id == *id) { announce(d, *c); }
            }
            if changed { notify_all(); }
            // Recreate watchers that stopped (e.g. after toggling the radio).
            if watchers.iter().any(|w| matches!(w.Status(), Ok(DeviceWatcherStatus::Aborted) | Ok(DeviceWatcherStatus::Stopped))) {
                for w in &watchers { let _ = w.Stop(); }
                watchers = make_watchers();
            }
        }
        let wait = if debounce.pending() { HOLD + Duration::from_millis(100) } else { Duration::from_secs(30) };
        match rx.recv_timeout(wait) {
            Ok(Msg::Wake) => { std::thread::sleep(Duration::from_millis(250)); while rx.try_recv().is_ok() {} }
            Ok(Msg::Radio(on)) => {
                use windows::Devices::Radios::RadioState;
                let _ = radio.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|o| o.join());
                std::thread::sleep(Duration::from_millis(500));
                ST.lock().unwrap().busy = false;
                last_read = Instant::now() - Duration::from_secs(60);
            }
            Err(RecvTimeoutError::Timeout) => last_read = Instant::now() - Duration::from_secs(60),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Read-only diagnostics (MACBAR_BTLIST=path): writes what Windows reports about the radio and paired
/// devices.
pub fn dump(path: &str) -> i32 {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let mut o = String::new();
    let r = bt_radio();
    o += &format!("radio: {:?}\n", r.as_ref().map(|r| r.State().map(|s| s.0)));
    for (i, sel) in selectors().iter().enumerate() {
        o += &format!("\n== {} ==\n{sel}\n", if i == 0 { "clásicos" } else { "BLE" });
        for d in find(sel, &AEP_PROPS, DeviceInformationKind::AssociationEndpoint) {
            o += &format!("- {:?} conn={:?} cont={:?} major={:?} minor={:?} appear={:?}\n", d.Name().map(|s| s.to_string()).unwrap_or_default(),
                pv_bool(&d, P_CONN), pv_guid(&d, P_CONT), pv_num(&d, P_MAJOR), pv_num(&d, P_MINOR), pv_num(&d, P_APPEAR));
        }
    }
    o += "\n== resultado ==\n";
    for d in devices() { o += &format!("{d:?}\n"); }
    let _ = std::fs::write(path, o);
    0
}

const W: f32 = 320.0;
const PAD: f32 = 14.0;
const ROW: f32 = 44.0;
const CAP: f32 = 22.0;
const MAX_ROWS: usize = 7;
const ID_TOGGLE: u32 = 1;
const ID_SETTINGS: u32 = 2;
const ID_ADD: u32 = 3;
const ID_DEV0: u32 = 100;

/// `knob`: animated toggle position (0 off … 1 on); `born`: when the list appeared.
pub struct BtPanel { st: State, knob: f32, last: Instant, born: Instant }

impl BtPanel { pub fn new() -> Self { BtPanel { st: State::default(), knob: -1.0, last: Instant::now(), born: Instant::now() } } }

/// Blends "off" grey into "on" blue (same as Wi-Fi).
fn onoff(k: f32) -> D2D1_COLOR_F {
    let l = |a: f32, b: f32| a + (b - a) * k;
    rgba(l(1.0, 0.23), l(1.0, 0.51), l(1.0, 0.96), l(0.13, 1.0))
}

fn subtitle(st: &State) -> String {
    match st.radio {
        None => i18n::t("Comprobando…").to_string(),
        Some(false) => i18n::t("Desactivado").into(),
        Some(true) => {
            let c: Vec<&Dev> = st.devs.iter().filter(|d| d.connected).collect();
            match c.len() {
                0 => i18n::t("Activado").into(),
                1 => i18n::tf("Conectado a {}", &[&c[0].name]),
                n => i18n::tf("{} dispositivos conectados", &[&n]),
            }
        }
    }
}

impl Content for BtPanel {
    fn size(&self) -> (f32, f32) {
        let rows = if self.st.radio == Some(true) { self.st.devs.len().clamp(1, MAX_ROWS) as f32 } else { 0.0 };
        let list = if rows > 0.0 { CAP + rows * ROW + 8.0 + 12.0 } else { 0.0 };
        (W, PAD + 54.0 + 12.0 + list + 34.0 + PAD)
    }
    fn shown(&mut self) {
        self.st = ST.lock().unwrap().clone();
        self.knob = -1.0;
        self.born = Instant::now();
        send(Msg::Wake);
    }
    fn data(&mut self) {
        let busy = self.st.busy;
        let n = ST.lock().unwrap().clone();
        // While the radio switches, the toggle stays where the user left it.
        if busy && n.busy { self.st.devs = n.devs; } else { self.st = n; }
    }
    fn animating(&self) -> bool {
        let target = if self.st.radio == Some(true) { 1.0 } else { 0.0 };
        (self.knob - target).abs() > 0.002 || self.born.elapsed().as_secs_f32() < 0.6
    }

    fn paint(&mut self, ui: &mut Ui) {
        let dt = crate::card::step(self.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        self.last = Instant::now();
        let st = &self.st;
        let mut y = PAD;
        // Header with the radio toggle
        let r = rect(PAD, y, W - PAD, y + 54.0);
        ui.card_k(r, ui.heat(ID_TOGGLE));
        let on = st.radio == Some(true);
        let target = if on { 1.0 } else { 0.0 };
        if self.knob < 0.0 { self.knob = target; }
        self.knob += (target - self.knob) * (1.0 - (-dt / 0.07).exp());
        let k = self.knob;
        let on_b = ui.brush(onoff(k));
        let e = D2D1_ELLIPSE { point: Vector2 { X: PAD + 25.0, Y: y + 27.0 }, radiusX: 15.0, radiusY: 15.0 };
        unsafe { ui.rt.FillEllipse(&e, &on_b); }
        ui.glyph(&ui.f.icon, "\u{E702}", PAD + 10.0, y + 12.0, 30.0, 30.0, &ui.white);
        ui.text(&ui.f.lbl, "Bluetooth", PAD + 50.0, y + 9.0, 18.0, &ui.white);
        ui.text(&ui.f.sub, &trunc(&subtitle(st), 30), PAD + 50.0, y + 27.0, 17.0, &ui.dim);
        let (sx, sy) = (W - PAD - 52.0, y + 17.0);
        unsafe {
            ui.rt.FillRoundedRectangle(&rrect(rect(sx, sy, sx + 38.0, sy + 20.0), 10.0), &on_b);
            let kx = sx + 10.0 + 18.0 * k;
            let stretch = 3.0 * (k * std::f32::consts::PI).sin();
            ui.rt.FillRoundedRectangle(&rrect(rect(kx - 8.0 - stretch / 2.0, sy + 2.0, kx + 8.0 + stretch / 2.0, sy + 18.0), 8.0), &ui.white);
        }
        if st.radio.is_some() { ui.hit(r, ID_TOGGLE); }
        y += 54.0 + 12.0;

        // Paired devices
        if on {
            ui.sep(y - 6.0);
            ui.text(&ui.f.small, i18n::t("Dispositivos"), PAD + 8.0, y, CAP, &ui.faint);
            y += CAP;
            let rows = st.devs.len().clamp(1, MAX_ROWS);
            if st.devs.is_empty() {
                ui.text(&ui.f.sub, i18n::t("No hay dispositivos emparejados"), PAD + 14.0, y + 4.0, ROW, &ui.dim);
            }
            let since = self.born.elapsed().as_secs_f32();
            for (i, d) in st.devs.iter().take(MAX_ROWS).enumerate() {
                let p = popup::ease_out(((since - i as f32 * 0.035) / 0.28).clamp(0.0, 1.0));
                let ry = y + 4.0 + i as f32 * ROW + 8.0 * (1.0 - p);
                popup::push_alpha(ui.rt, p);
                let rr = rect(PAD + 4.0, ry, W - PAD - 4.0, ry + ROW);
                let id = ID_DEV0 + i as u32;
                let hk = ui.heat(id);
                if hk > 0.01 { unsafe { ui.rt.FillRoundedRectangle(&rrect(rr, 9.0), &ui.wa(0.07 * hk)); } }
                // Kind icon in a circle: filled when connected (as on macOS), faint otherwise.
                let c = D2D1_ELLIPSE { point: Vector2 { X: PAD + 23.0, Y: ry + ROW / 2.0 }, radiusX: 13.0, radiusY: 13.0 };
                unsafe { ui.rt.FillEllipse(&c, &if d.connected { ui.brush(onoff(1.0)) } else { ui.wa(0.10) }); }
                let gb = if d.connected { ui.brush(rgba(1.0, 1.0, 1.0, 0.97)) } else { ui.dim.clone() };
                ui.glyph(&ui.f.icon, d.kind.glyph(), PAD + 10.0, ry, 26.0, ROW, &gb);
                let note = if d.connected { i18n::t("Conectado").to_string() } else { i18n::t("No conectado").into() };
                let note = match d.battery { Some(b) if d.connected => with_battery(&note, Some(b), i18n::en()), _ => note };
                ui.text(&ui.f.lbl, &trunc(&d.name, 26), PAD + 44.0, ry + 5.0, 18.0, &ui.white);
                ui.text(&ui.f.sub, &note, PAD + 44.0, ry + 22.0, 16.0, &ui.dim);
                // "Opens Settings" chevron, on hover only.
                if hk > 0.01 {
                    let ab = ui.wa(0.55 * hk);
                    ui.glyph(&ui.f.icon, "\u{E76C}", W - PAD - 34.0, ry, 24.0, ROW, &ab);
                }
                unsafe { ui.rt.PopLayer(); }
                ui.hit(rr, id);
            }
            y += rows as f32 * ROW + 8.0 + 12.0;
        }

        let bw = (W - PAD * 2.0 - 8.0) / 2.0;
        ui.button(rect(PAD, y, PAD + bw, y + 34.0), None, i18n::t("Añadir dispositivo…"), ID_ADD, false);
        ui.button(rect(PAD + bw + 8.0, y, W - PAD, y + 34.0), Some("\u{E713}"), i18n::t("Configuración"), ID_SETTINGS, false);
    }

    fn click(&mut self, id: u32, _right: bool) -> Re {
        match id {
            ID_TOGGLE => {
                if let Some(on) = self.st.radio {
                    self.st.radio = Some(!on);
                    self.st.busy = true;
                    { let mut s = ST.lock().unwrap(); s.radio = Some(!on); s.busy = true; }
                    send(Msg::Radio(!on));
                }
                Re::Stay
            }
            ID_ADD => Re::CloseRun(Box::new(|| sys::open("ms-settings-connectabledevices:devicediscovery"))),
            ID_SETTINGS => Re::CloseRun(Box::new(|| sys::open("ms-settings:bluetooth"))),
            // Connect/disconnect happens in Settings (no reliable public API for audio).
            i if i >= ID_DEV0 => Re::CloseRun(Box::new(|| sys::open("ms-settings:bluetooth"))),
            _ => Re::Stay,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_class_and_appearance() {
        // Classic: headphones, hands-free, speaker, keyboard, mouse, combo, gamepad, phone, computer
        assert_eq!(kind_from_cod(4, 6), DeviceKind::Headphones);
        assert_eq!(kind_from_cod(4, 1), DeviceKind::Headphones);
        assert_eq!(kind_from_cod(4, 5), DeviceKind::Speaker);
        assert_eq!(kind_from_cod(4, 7), DeviceKind::Speaker);
        assert_eq!(kind_from_cod(5, 0x10), DeviceKind::Keyboard);
        assert_eq!(kind_from_cod(5, 0x20), DeviceKind::Mouse);
        assert_eq!(kind_from_cod(5, 0x30), DeviceKind::Keyboard);
        assert_eq!(kind_from_cod(5, 0x02), DeviceKind::Gamepad);
        assert_eq!(kind_from_cod(2, 3), DeviceKind::Phone);
        assert_eq!(kind_from_cod(1, 3), DeviceKind::Computer);
        assert_eq!(kind_from_cod(31, 0), DeviceKind::Other);
        // BLE: keyboard 0x3C1, mouse 0x3C2, gamepad 0x3C4, speaker 0x841, earbuds 0x941, watch 0x0C1
        assert_eq!(kind_from_ble(0x3C1), DeviceKind::Keyboard);
        assert_eq!(kind_from_ble(0x3C2), DeviceKind::Mouse);
        assert_eq!(kind_from_ble(0x3C4), DeviceKind::Gamepad);
        assert_eq!(kind_from_ble(0x841), DeviceKind::Speaker);
        assert_eq!(kind_from_ble(0x941), DeviceKind::Headphones);
        assert_eq!(kind_from_ble(0x0C1), DeviceKind::Watch);
        assert_eq!(kind_from_ble(0x040), DeviceKind::Phone);
        assert_eq!(kind_from_ble(0), DeviceKind::Other);
        // By name, when Windows gives no class
        assert_eq!(kind_from_name("AirPods Pro"), DeviceKind::Headphones);
        assert_eq!(kind_from_name("MX Master 3S"), DeviceKind::Mouse);
        assert_eq!(kind_from_name("Keyboard K380"), DeviceKind::Keyboard);
        assert_eq!(kind_from_name("JBL Flip 6"), DeviceKind::Speaker);
        assert_eq!(kind_from_name("DualSense Wireless Controller"), DeviceKind::Gamepad);
        assert_eq!(kind_from_name("XYZ-123"), DeviceKind::Other);
        // Roundtrip through the notice's u8
        for t in [DeviceKind::Other, DeviceKind::Headphones, DeviceKind::Speaker, DeviceKind::Mouse, DeviceKind::Keyboard, DeviceKind::Gamepad, DeviceKind::Phone, DeviceKind::Computer, DeviceKind::Watch] {
            assert_eq!(DeviceKind::from_u8(t as u8), t);
            assert!(!t.glyph().is_empty());
        }
        assert_eq!(DeviceKind::from_u8(200), DeviceKind::Other);
    }

    #[test]
    fn debounce() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let st = |v: &[(&str, bool)]| v.iter().map(|(a, b)| (a.to_string(), *b)).collect::<Vec<_>>();
        let mut r = Debounce::default();
        // Devices already connected at startup aren't announced.
        assert!(r.step(at(0), &st(&[("a", true), ("b", false)])).is_empty());
        // b connects: not announced until it lasts 2 s.
        assert!(r.step(at(100), &st(&[("a", true), ("b", true)])).is_empty());
        assert!(r.pending());
        assert!(r.step(at(1500), &st(&[("a", true), ("b", true)])).is_empty());
        assert_eq!(r.step(at(2200), &st(&[("a", true), ("b", true)])), st(&[("b", true)]));
        assert!(!r.pending());
        // Flap: a disconnects and returns within 2 s -> nothing.
        assert!(r.step(at(3000), &st(&[("a", false), ("b", true)])).is_empty());
        assert!(r.step(at(3800), &st(&[("a", true), ("b", true)])).is_empty());
        assert!(!r.pending());
        assert!(r.step(at(9000), &st(&[("a", true), ("b", true)])).is_empty());
        // A disconnect that holds.
        assert!(r.step(at(10_000), &st(&[("a", false), ("b", true)])).is_empty());
        assert_eq!(r.step(at(12_100), &st(&[("a", false), ("b", true)])), st(&[("a", false)]));
        // A newly paired device arriving connected is announced.
        assert!(r.step(at(13_000), &st(&[("a", false), ("b", true), ("c", true)])).is_empty());
        assert_eq!(r.step(at(15_100), &st(&[("a", false), ("b", true), ("c", true)])), st(&[("c", true)]));
        // Unpaired: forgotten silently.
        assert!(r.step(at(16_000), &st(&[("a", false)])).is_empty());
        assert!(!r.pending());
    }

    #[test]
    fn format_and_order() {
        assert_eq!(with_battery("AirPods Pro", Some(80), false), "AirPods Pro · 80 %");
        assert_eq!(with_battery("AirPods Pro", Some(80), true), "AirPods Pro · 80%");
        assert_eq!(with_battery("Teclado K380", None, false), "Teclado K380");
        let mut v = demo_devs();
        v.reverse();
        sort(&mut v);
        let names: Vec<&str> = v.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["AirPods Pro", "MX Master 3S", "Teclado K380", "JBL Flip 6"]);
    }
}
