//! Automatic brightness from the sun's elevation, like Android's adaptive brightness: manual changes
//! teach an offset for the current day phase. Only for displays Windows exposes via WMI (laptops).

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU8};

/// Sun elevation (degrees) below which it is night: end of civil twilight.
pub const ELEV_NIGHT: f64 = -6.0;
/// Elevation from which it is full day.
pub const ELEV_DAY: f64 = 10.0;
/// After a manual change, leave brightness alone until the phase changes or this time passes.
pub const HOLD_S: f64 = 45.0 * 60.0;
/// Max step per regular adjustment (every 90 s): ~2 points per minute.
pub const STEP_NORMAL: f32 = 0.03;
/// Step while converging after enable/reset (every 4 s): about 2 min from 30 % to 85 %.
pub const STEP_FAST: f32 = 0.02;
const OFF_MAX: f32 = 0.7;
const MIN_BRIGHTNESS: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Band { Night = 0, Dawn = 1, Day = 2, Dusk = 3 }

/// Base curve: night and day brightness (twilight blends the two).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curve { pub night: f32, pub day: f32 }
impl Default for Curve { fn default() -> Self { Curve { night: 0.32, day: 0.85 } } }

/// Everything stored in `brillo.ini`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Data {
    pub enabled: bool,
    pub curve: Curve,
    /// Learned offset per phase (index = `Band as usize`), as a fraction.
    pub off: [f32; 4],
    /// Last known location (from weather), rounded to ~10 km.
    pub loc: Option<(f64, f64)>,
}

/// Approximate sun elevation in degrees (almanac formula, error < 1°).
pub fn solar_elevation(lat: f64, lon: f64, unix: f64) -> f64 {
    let n = unix / 86400.0 + 2440587.5 - 2451545.0;
    let l = (280.460 + 0.985_647_4 * n).rem_euclid(360.0);
    let g = (357.528 + 0.985_600_3 * n).rem_euclid(360.0).to_radians();
    let lambda = (l + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let eps = (23.439 - 0.000_000_4 * n).to_radians();
    let dec = (eps.sin() * lambda.sin()).asin();
    let ra = (eps.cos() * lambda.sin()).atan2(lambda.cos());
    let gmst = (18.697_374_558 + 24.065_709_824_419_08 * n).rem_euclid(24.0);
    let ha = (gmst * 15.0 + lon).to_radians() - ra;
    let la = lat.to_radians();
    (la.sin() * dec.sin() + la.cos() * dec.cos() * ha.cos()).asin().to_degrees()
}

/// Daylight amount (0 = night, 1 = day) from elevation, smoothstep ramp.
pub fn light_level(elev: f64) -> f32 {
    let x = ((elev - ELEV_NIGHT) / (ELEV_DAY - ELEV_NIGHT)).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// Is the sun rising (morning) or setting?
pub fn rising(lat: f64, lon: f64, unix: f64) -> bool { solar_elevation(lat, lon, unix + 600.0) >= solar_elevation(lat, lon, unix) }

/// The two phases that apply now and their weights (sum 1). Twilight is dawn or dusk by sun direction.
fn weights(t: f32, morning: bool) -> [(usize, f32); 2] {
    let twilight = if morning { Band::Dawn } else { Band::Dusk } as usize;
    if t <= 0.5 { [(Band::Night as usize, 1.0 - 2.0 * t), (twilight, 2.0 * t)] } else { [(twilight, 2.0 - 2.0 * t), (Band::Day as usize, 2.0 * t - 1.0)] }
}

/// Dominant phase (the one that counts for "hold until the next phase").
pub fn band(t: f32, morning: bool) -> Band {
    if t < 0.25 { Band::Night } else if t > 0.75 { Band::Day } else if morning { Band::Dawn } else { Band::Dusk }
}

/// Base curve brightness, without learned offsets.
pub fn base(c: &Curve, t: f32) -> f32 { c.night + (c.day - c.night) * t.clamp(0.0, 1.0) }

fn offset(d: &Data, t: f32, morning: bool) -> f32 { weights(t, morning).iter().map(|(i, w)| d.off[*i] * w).sum() }

/// Target brightness now: base curve plus learned offset (interpolated between the two phases).
pub fn target_level(d: &Data, t: f32, morning: bool) -> f32 { (base(&d.curve, t) + offset(d, t, morning)).clamp(MIN_BRIGHTNESS, 1.0) }

/// The user set `value` by hand: adjust both neighbouring phases (by weight) so the target here
/// becomes exactly that value.
pub fn learn(d: &mut Data, t: f32, morning: bool, value: f32) {
    let delta = value.clamp(MIN_BRIGHTNESS, 1.0) - target_level(d, t, morning);
    let p = weights(t, morning);
    let norm: f32 = p.iter().map(|(_, w)| w * w).sum();
    if norm <= 0.0 { return; }
    for (i, w) in p { d.off[i] = (d.off[i] + delta * w / norm).clamp(-OFF_MAX, OFF_MAX); }
}

/// One step towards the target, at most `max`.
pub fn step(current: f32, target: f32, max: f32) -> f32 { current + (target - current).clamp(-max, max) }

/// Recent manual change: honoured while the phase is the same and `HOLD_S` hasn't passed.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hold { pub since: f64, pub band: Band }
pub fn held(r: &Hold, now: f64, f: Band) -> bool { r.band == f && now - r.since < HOLD_S }

pub fn to_ini(d: &Data) -> String {
    let mut s = String::from("# Glassbar: brillo automático según el sol (lo aprendido de tus ajustes)\n");
    s += &format!("activo = {}\nnoche = {:.3}\ndia = {:.3}\n", d.enabled as u8, d.curve.night, d.curve.day);
    for (k, v) in ["off_noche", "off_amanecer", "off_dia", "off_atardecer"].iter().zip(d.off) { s += &format!("{k} = {v:.3}\n"); }
    if let Some((la, lo)) = d.loc { s += &format!("lat = {la:.1}\nlon = {lo:.1}\n"); }
    s
}

pub fn from_ini(txt: &str) -> Data {
    let mut d = Data::default();
    let mut loc = (None, None);
    for l in txt.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        let f = v.parse::<f32>().ok().filter(|x| x.is_finite());
        match k {
            "activo" => d.enabled = v == "1",
            "noche" => if let Some(x) = f { d.curve.night = x.clamp(MIN_BRIGHTNESS, 1.0) },
            "dia" => if let Some(x) = f { d.curve.day = x.clamp(MIN_BRIGHTNESS, 1.0) },
            "off_noche" | "off_amanecer" | "off_dia" | "off_atardecer" => if let Some(x) = f {
                let i = ["off_noche", "off_amanecer", "off_dia", "off_atardecer"].iter().position(|n| *n == k).unwrap_or(0);
                d.off[i] = x.clamp(-OFF_MAX, OFF_MAX);
            },
            "lat" => loc.0 = v.parse::<f64>().ok().filter(|x| (-90.0..=90.0).contains(x)),
            "lon" => loc.1 = v.parse::<f64>().ok().filter(|x| (-180.0..=180.0).contains(x)),
            _ => {}
        }
    }
    d.loc = loc.0.zip(loc.1);
    d
}

enum Msg { Manual(f32), Enable(bool), Reset }

static TX: OnceLock<Sender<Msg>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);
/// 0 = unknown yet, 1 = display supports WMI brightness, 2 = it doesn't.
static SUPPORT: AtomicU8 = AtomicU8::new(0);
/// When Glassbar last set the brightness (so the island doesn't treat it as a manual change).
static OWN_SET: Mutex<Option<Instant>> = Mutex::new(None);
/// Location passed in by the weather thread.
static LOCATION: Mutex<Option<(f64, f64)>> = Mutex::new(None);

fn ini_path() -> String { sys::config_dir() + "\\brillo.ini" }
fn save(d: &Data) { let _ = std::fs::create_dir_all(sys::config_dir()); let _ = std::fs::write(ini_path(), to_ini(d)); }

pub fn enabled() -> bool { ENABLED.load(Ordering::Relaxed) }
/// `false` only once we know the display can't change brightness (desktop with external monitor).
pub fn compatible() -> bool { SUPPORT.load(Ordering::Relaxed) != 2 }

fn send(m: Msg) { if let Some(tx) = TX.get() { let _ = tx.send(m); } }
pub fn set_enabled(on: bool) { if on && !compatible() { return; } ENABLED.store(on, Ordering::Relaxed); send(Msg::Enable(on)); }
pub fn toggle() { set_enabled(!enabled()); }
pub fn reset() { send(Msg::Reset); }

/// Weather location (stored rounded so it keeps working offline).
pub fn set_location(lat: f64, lon: f64) { *LOCATION.lock().unwrap() = Some(((lat * 10.0).round() / 10.0, (lon * 10.0).round() / 10.0)); }

/// Was this brightness change caused by Glassbar? (set less than 3 s ago)
pub fn is_own() -> bool { OWN_SET.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(3)) }

/// Seconds since the last key press or mouse move.
fn idle_secs() -> f64 {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut li).as_bool() { return 0.0; }
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
    }
}

/// Windows reports a brightness Glassbar didn't set. Only counts as a user change with recent input:
/// idle dimming must not be learned.
pub fn external_change(v: f32) {
    if enabled() && idle_secs() < 15.0 { send(Msg::Manual(v)); }
}

fn now_unix() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

/// No location yet: the time zone's meridian and a mid latitude.
fn fallback_location() -> (f64, f64) {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let mut min = (l.wHour as i32 * 60 + l.wMinute as i32) - (u.wHour as i32 * 60 + u.wMinute as i32);
    // Different day than UTC: local time wrapped around midnight
    if l.wDay != u.wDay { min += if min < 0 { 1440 } else { -1440 }; }
    (40.0, (min as f64 / 4.0).clamp(-180.0, 180.0))
}

pub fn start() {
    let (tx, rx) = channel::<Msg>();
    if TX.set(tx).is_err() { return; }
    let d = from_ini(&std::fs::read_to_string(ini_path()).unwrap_or_default());
    ENABLED.store(d.enabled, Ordering::Relaxed);
    std::thread::spawn(move || worker(rx, d));
}

/// Sleeps on the channel when off; when on, wakes every 90 s (every 4 s while converging).
fn worker(rx: Receiver<Msg>, mut d: Data) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let Some(wmi) = ccenter::Wmi::new().filter(|w| w.brightness().is_some()) else {
        SUPPORT.store(2, Ordering::Relaxed);
        ENABLED.store(false, Ordering::Relaxed);
        // No WMI brightness: just drain messages so no sender blocks
        while rx.recv().is_ok() {}
        return;
    };
    SUPPORT.store(1, Ordering::Relaxed);
    let mut hold: Option<Hold> = None;
    let mut last_set: Option<f32> = None;
    let mut fast = d.enabled;
    let mut save_at: Option<Instant> = None;
    loop {
        let mut wait = if !d.enabled { None } else if fast { Some(Duration::from_secs(4)) } else { Some(Duration::from_secs(90)) };
        if let Some(g) = save_at { let r = g.saturating_duration_since(Instant::now()); wait = Some(wait.map_or(r, |e| e.min(r))); }
        let msg = match wait {
            None => match rx.recv() { Ok(m) => Some(m), Err(_) => return },
            Some(e) => match rx.recv_timeout(e) { Ok(m) => Some(m), Err(RecvTimeoutError::Timeout) => None, Err(_) => return },
        };
        if save_at.is_some_and(|g| Instant::now() >= g) { save(&d); save_at = None; }
        if let Some(u) = *LOCATION.lock().unwrap() { if d.loc != Some(u) { d.loc = Some(u); save_at.get_or_insert(Instant::now()); } }
        let (lat, lon) = d.loc.unwrap_or_else(fallback_location);
        let now = now_unix();
        let t = light_level(solar_elevation(lat, lon, now));
        let morning = rising(lat, lon, now);
        let phase = band(t, morning);
        match msg {
            Some(Msg::Manual(v)) => {
                if !d.enabled { continue; }
                // Our own value coming back (after idle dimming): nothing to learn
                if last_set.is_some_and(|p| (p - v).abs() < 0.015) { continue; }
                learn(&mut d, t, morning, v);
                last_set = Some(v);
                hold = Some(Hold { since: now, band: phase });
                fast = false;
                // Dragging sends many: save once it settles
                save_at = Some(Instant::now() + Duration::from_secs(3));
                continue;
            }
            Some(Msg::Enable(on)) => { d.enabled = on; hold = None; fast = on; save(&d); if !on { continue; } }
            Some(Msg::Reset) => { d.off = [0.0; 4]; hold = None; fast = d.enabled; save(&d); if !d.enabled { continue; } }
            None => {}
        }
        if !d.enabled { continue; }
        // Demo mode (screenshots): show the toggle but never touch real brightness
        if sys::demo() { continue; }
        // Nobody looking (or Windows dimmed the screen): don't fight the dimming
        if idle_secs() > 90.0 { continue; }
        if let Some(r) = hold { if held(&r, now, phase) { continue; } hold = None; }
        let Some(cur) = wmi.brightness() else { continue };
        let target = target_level(&d, t, morning);
        let new = step(cur, target, if fast { STEP_FAST } else { STEP_NORMAL });
        if (new - cur).abs() < 0.01 { fast = false; continue; }
        *OWN_SET.lock().unwrap() = Some(Instant::now());
        if wmi.set_brightness(new).is_some() {
            // Some displays only have coarse levels: what counts is what actually stuck
            let real = wmi.brightness().unwrap_or(new);
            *OWN_SET.lock().unwrap() = Some(Instant::now());
            last_set = Some(real);
            ccenter::brightness_changed(real);
            // Display can't take that step (coarse levels): stop retrying every 4 s
            if (real - cur).abs() < 0.005 { fast = false; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unix seconds for a UTC date and time (civil-days algorithm).
    fn unix(y: i64, m: i64, dd: i64, h: f64) -> f64 {
        let y2 = if m <= 2 { y - 1 } else { y };
        let era = y2.div_euclid(400);
        let yoe = y2 - era * 400;
        let mp = (m + 9) % 12;
        let doy = (153 * mp + 2) / 5 + dd - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146097 + doe - 719468;
        days as f64 * 86400.0 + h * 3600.0
    }
    const MADRID: (f64, f64) = (40.4, -3.7);

    #[test]
    fn madrid_elevation() {
        // Summer solstice: at solar noon (~12:15 UTC) the sun is at ~73°
        let e = solar_elevation(MADRID.0, MADRID.1, unix(2026, 6, 21, 12.25));
        assert!((e - 73.0).abs() < 1.5, "{e}");
        assert!(solar_elevation(MADRID.0, MADRID.1, unix(2026, 6, 21, 0.25)) < -20.0);
        // Equinox: sunrise around 6:22 UTC, elevation ~0
        let e = solar_elevation(MADRID.0, MADRID.1, unix(2026, 3, 20, 6.37));
        assert!(e.abs() < 1.0, "{e}");
        // Winter: ~26° at noon
        let e = solar_elevation(MADRID.0, MADRID.1, unix(2026, 12, 21, 12.25));
        assert!((e - 26.0).abs() < 1.5, "{e}");
        assert!(rising(MADRID.0, MADRID.1, unix(2026, 3, 20, 8.0)));
        assert!(!rising(MADRID.0, MADRID.1, unix(2026, 3, 20, 17.0)));
    }

    #[test]
    fn smooth_curve_and_phases() {
        let d = Data::default();
        assert_eq!(light_level(-30.0), 0.0);
        assert_eq!(light_level(40.0), 1.0);
        assert!((target_level(&d, 0.0, true) - 0.32).abs() < 1e-6);
        assert!((target_level(&d, 1.0, false) - 0.85).abs() < 1e-6);
        // A whole day minute by minute: never a jump over 1 point between minutes
        let t0 = unix(2026, 11, 26, 0.0);
        let mut prev: Option<f32> = None;
        let mut seen = std::collections::HashSet::new();
        for m in 0..1440 {
            let u = t0 + m as f64 * 60.0;
            let t = light_level(solar_elevation(MADRID.0, MADRID.1, u));
            let s = rising(MADRID.0, MADRID.1, u);
            let o = target_level(&d, t, s);
            if let Some(p) = prev { assert!((o - p).abs() < 0.01, "jump at minute {m}: {p} → {o}"); }
            prev = Some(o);
            seen.insert(band(t, s) as u8);
        }
        assert_eq!(seen.len(), 4);
        assert_eq!(band(0.5, true), Band::Dawn);
        assert_eq!(band(0.5, false), Band::Dusk);
    }

    #[test]
    fn learns_like_android() {
        let mut d = Data::default();
        // At night the user lowers it to 20 %: night is 20 % from then on
        learn(&mut d, 0.0, false, 0.20);
        assert!((target_level(&d, 0.0, false) - 0.20).abs() < 1e-5);
        assert!((target_level(&d, 0.0, true) - 0.20).abs() < 1e-5);
        // Day is unchanged
        assert!((target_level(&d, 1.0, true) - 0.85).abs() < 1e-5);
        // Raised at mid dusk: that point is exact and dawn is untouched
        let before_dawn = target_level(&d, 0.5, true);
        learn(&mut d, 0.5, false, 0.70);
        assert!((target_level(&d, 0.5, false) - 0.70).abs() < 1e-5);
        assert!((target_level(&d, 0.5, true) - before_dawn).abs() < 1e-5);
        // At an intermediate point the value is exact and the curve stays continuous
        learn(&mut d, 0.3, true, 0.40);
        assert!((target_level(&d, 0.3, true) - 0.40).abs() < 1e-5);
        let mut prev = target_level(&d, 0.0, true);
        for i in 1..=100 { let o = target_level(&d, i as f32 / 100.0, true); assert!((o - prev).abs() < 0.05); prev = o; }
        // Never below the minimum nor above the maximum
        learn(&mut d, 1.0, true, 5.0);
        assert!(target_level(&d, 1.0, true) <= 1.0);
        learn(&mut d, 0.0, true, -1.0);
        assert!(target_level(&d, 0.0, true) >= MIN_BRIGHTNESS);
    }

    #[test]
    fn steps_and_hold() {
        assert!((step(0.30, 0.85, 0.03) - 0.33).abs() < 1e-6);
        assert!((step(0.85, 0.30, 0.03) - 0.82).abs() < 1e-6);
        assert_eq!(step(0.50, 0.51, 0.03), 0.51);
        // 30 % to 85 % with fast steps: ~28 steps of 4 s, under 2 minutes
        let (mut v, mut n) = (0.30f32, 0);
        while (v - 0.85).abs() > 1e-4 { v = step(v, 0.85, STEP_FAST); n += 1; }
        assert!(n <= 30, "{n}");
        let r = Hold { since: 1000.0, band: Band::Dusk };
        assert!(held(&r, 1000.0 + 600.0, Band::Dusk));
        assert!(!held(&r, 1000.0 + HOLD_S + 1.0, Band::Dusk));
        assert!(!held(&r, 1001.0, Band::Night));
    }

    #[test]
    fn ini_round_trip() {
        let d = Data { enabled: true, curve: Curve { night: 0.3, day: 0.9 }, off: [-0.1, 0.05, 0.0, 0.2], loc: Some((40.4, -3.7)) };
        let r = from_ini(&to_ini(&d));
        assert_eq!(r.enabled, true);
        assert_eq!(r.loc, Some((40.4, -3.7)));
        for i in 0..4 { assert!((r.off[i] - d.off[i]).abs() < 1e-3); }
        assert!((r.curve.day - 0.9).abs() < 1e-3);
        // Empty or garbage: defaults, disabled
        let v = from_ini("activo = sí\nnoche = nan\noff_dia = 9\nlat = 400\nlon = 3");
        assert!(!v.enabled);
        assert_eq!(v.curve, Curve::default());
        assert_eq!(v.off[2], OFF_MAX);
        assert_eq!(v.loc, None);
        assert_eq!(from_ini(""), Data::default());
    }
}
