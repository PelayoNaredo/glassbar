//! Brillo automático según el sol, al estilo del «brillo adaptativo» de Android.
//!
//! El sistema propone un brillo según la luz del día (elevación del sol en la ubicación del tiempo:
//! noche, crepúsculo del amanecer, día, crepúsculo del atardecer, con transiciones suaves). Cuando el
//! usuario mueve el brillo a mano (deslizador, teclas o Windows) con el modo activo, no se le pisa:
//! se aprende un desplazamiento para esa franja y la curva entera se mueve con él.
//!
//! Coste: un hilo que duerme en un canal. Apagado no hace nada; encendido despierta cada 90 s (cada
//! 4 s solo mientras se acerca al objetivo justo después de activarlo o restablecerlo).
//!
//! Solo funciona con pantallas que Windows deja regular por WMI (portátiles). Pendiente: monitores
//! externos por DDC/CI (`SetMonitorBrightness` de dxva2), que aquí no se implementa.

use super::*;
use std::sync::atomic::{AtomicBool, AtomicU8};

// ---------------------------------------------------------------- lógica pura (curva, franjas, aprendizaje)

/// Elevación del sol (grados) por debajo de la cual es de noche: fin del crepúsculo civil.
pub const ELEV_NOCHE: f64 = -6.0;
/// Elevación a partir de la cual es pleno día.
pub const ELEV_DIA: f64 = 10.0;
/// Tras un ajuste a mano, no se vuelve a tocar el brillo hasta cambiar de franja o pasado este tiempo.
pub const RETENCION_S: f64 = 45.0 * 60.0;
/// Paso máximo por cada ajuste automático normal (cada 90 s): ~2 puntos por minuto.
pub const PASO_NORMAL: f32 = 0.03;
/// Paso al acercarse tras activar o restablecer (cada 4 s): unos 2 min de 30 % a 85 %.
pub const PASO_RAPIDO: f32 = 0.02;
const OFF_MAX: f32 = 0.7;
const MIN_BRILLO: f32 = 0.05;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Franja { Noche = 0, Amanecer = 1, Dia = 2, Atardecer = 3 }

/// Curva base: brillo de noche y de día (el crepúsculo es la mezcla suave de los dos).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Curva { pub noche: f32, pub dia: f32 }
impl Default for Curva { fn default() -> Self { Curva { noche: 0.32, dia: 0.85 } } }

/// Todo lo que se guarda en `brillo.ini`.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Datos {
    pub activo: bool,
    pub curva: Curva,
    /// Desplazamiento aprendido por franja (índice = `Franja as usize`), en tanto por uno.
    pub off: [f32; 4],
    /// Última ubicación conocida (la del tiempo), redondeada a ~10 km.
    pub ubic: Option<(f64, f64)>,
}

/// Elevación aproximada del sol en grados (fórmula del almanaque, error < 1°).
pub fn elevacion_solar(lat: f64, lon: f64, unix: f64) -> f64 {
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

/// Cuánta luz de día hay (0 = noche, 1 = día) según la elevación, con una rampa suave (smoothstep).
pub fn luz(elev: f64) -> f32 {
    let x = ((elev - ELEV_NOCHE) / (ELEV_DIA - ELEV_NOCHE)).clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// ¿El sol sube (mañana) o baja (tarde)?
pub fn sube(lat: f64, lon: f64, unix: f64) -> bool { elevacion_solar(lat, lon, unix + 600.0) >= elevacion_solar(lat, lon, unix) }

/// Las dos franjas que pesan en este momento y su peso (suman 1). El crepúsculo es el del amanecer
/// o el del atardecer según suba o baje el sol.
fn pesos(t: f32, manana: bool) -> [(usize, f32); 2] {
    let crep = if manana { Franja::Amanecer } else { Franja::Atardecer } as usize;
    if t <= 0.5 { [(Franja::Noche as usize, 1.0 - 2.0 * t), (crep, 2.0 * t)] } else { [(crep, 2.0 - 2.0 * t), (Franja::Dia as usize, 2.0 * t - 1.0)] }
}

/// Franja dominante (la que manda para «no tocar hasta la siguiente franja»).
pub fn franja(t: f32, manana: bool) -> Franja {
    if t < 0.25 { Franja::Noche } else if t > 0.75 { Franja::Dia } else if manana { Franja::Amanecer } else { Franja::Atardecer }
}

/// Brillo base de la curva, sin lo aprendido.
pub fn base(c: &Curva, t: f32) -> f32 { c.noche + (c.dia - c.noche) * t.clamp(0.0, 1.0) }

fn desplazamiento(d: &Datos, t: f32, manana: bool) -> f32 { pesos(t, manana).iter().map(|(i, w)| d.off[*i] * w).sum() }

/// Brillo que toca ahora: curva base más lo aprendido (interpolado entre las dos franjas vecinas).
pub fn objetivo(d: &Datos, t: f32, manana: bool) -> f32 { (base(&d.curva, t) + desplazamiento(d, t, manana)).clamp(MIN_BRILLO, 1.0) }

/// El usuario ha puesto `valor` a mano: corrige las dos franjas vecinas (cada una según su peso) para
/// que desde ahora el objetivo en este punto sea justo ese valor.
pub fn aprender(d: &mut Datos, t: f32, manana: bool, valor: f32) {
    let delta = valor.clamp(MIN_BRILLO, 1.0) - objetivo(d, t, manana);
    let p = pesos(t, manana);
    let norma: f32 = p.iter().map(|(_, w)| w * w).sum();
    if norma <= 0.0 { return; }
    for (i, w) in p { d.off[i] = (d.off[i] + delta * w / norma).clamp(-OFF_MAX, OFF_MAX); }
}

/// Un paso hacia el objetivo, como mucho `max`.
pub fn paso(actual: f32, objetivo: f32, max: f32) -> f32 { actual + (objetivo - actual).clamp(-max, max) }

/// Ajuste a mano reciente: se respeta mientras siga la misma franja y no pase `RETENCION_S`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Retencion { pub desde: f64, pub franja: Franja }
pub fn retenido(r: &Retencion, ahora: f64, f: Franja) -> bool { r.franja == f && ahora - r.desde < RETENCION_S }

pub fn a_ini(d: &Datos) -> String {
    let mut s = String::from("# Glassbar: brillo automático según el sol (lo aprendido de tus ajustes)\n");
    s += &format!("activo = {}\nnoche = {:.3}\ndia = {:.3}\n", d.activo as u8, d.curva.noche, d.curva.dia);
    for (k, v) in ["off_noche", "off_amanecer", "off_dia", "off_atardecer"].iter().zip(d.off) { s += &format!("{k} = {v:.3}\n"); }
    if let Some((la, lo)) = d.ubic { s += &format!("lat = {la:.1}\nlon = {lo:.1}\n"); }
    s
}

pub fn de_ini(txt: &str) -> Datos {
    let mut d = Datos::default();
    let mut ubic = (None, None);
    for l in txt.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let (k, v) = (k.trim(), v.trim());
        let f = v.parse::<f32>().ok().filter(|x| x.is_finite());
        match k {
            "activo" => d.activo = v == "1",
            "noche" => if let Some(x) = f { d.curva.noche = x.clamp(MIN_BRILLO, 1.0) },
            "dia" => if let Some(x) = f { d.curva.dia = x.clamp(MIN_BRILLO, 1.0) },
            "off_noche" | "off_amanecer" | "off_dia" | "off_atardecer" => if let Some(x) = f {
                let i = ["off_noche", "off_amanecer", "off_dia", "off_atardecer"].iter().position(|n| *n == k).unwrap_or(0);
                d.off[i] = x.clamp(-OFF_MAX, OFF_MAX);
            },
            "lat" => ubic.0 = v.parse::<f64>().ok().filter(|x| (-90.0..=90.0).contains(x)),
            "lon" => ubic.1 = v.parse::<f64>().ok().filter(|x| (-180.0..=180.0).contains(x)),
            _ => {}
        }
    }
    d.ubic = ubic.0.zip(ubic.1);
    d
}

// ---------------------------------------------------------------- en marcha (hilo, WMI y avisos)

enum Msg { Manual(f32), Activar(bool), Restablecer }

static TX: OnceLock<Sender<Msg>> = OnceLock::new();
static ACTIVO: AtomicBool = AtomicBool::new(false);
/// 0 = aún no se sabe, 1 = la pantalla admite brillo por WMI, 2 = no lo admite.
static SOPORTE: AtomicU8 = AtomicU8::new(0);
/// Cuándo puso Glassbar el brillo por última vez (para que la isla no lo tome por un ajuste a mano).
static PROPIO: Mutex<Option<Instant>> = Mutex::new(None);
/// Ubicación que pasa el hilo del tiempo.
static UBIC: Mutex<Option<(f64, f64)>> = Mutex::new(None);

fn ruta() -> String { sys::config_dir() + "\\brillo.ini" }
fn guardar(d: &Datos) { let _ = std::fs::create_dir_all(sys::config_dir()); let _ = std::fs::write(ruta(), a_ini(d)); }

pub fn activo() -> bool { ACTIVO.load(Ordering::Relaxed) }
/// `false` solo cuando ya se sabe que la pantalla no deja cambiar el brillo (sobremesa con monitor externo).
pub fn compatible() -> bool { SOPORTE.load(Ordering::Relaxed) != 2 }

fn enviar(m: Msg) { if let Some(tx) = TX.get() { let _ = tx.send(m); } }
pub fn set_activo(on: bool) { if on && !compatible() { return; } ACTIVO.store(on, Ordering::Relaxed); enviar(Msg::Activar(on)); }
pub fn alternar() { set_activo(!activo()); }
pub fn restablecer() { enviar(Msg::Restablecer); }

/// La ubicación del tiempo (se guarda redondeada para seguir funcionando sin red).
pub fn ubicacion(lat: f64, lon: f64) { *UBIC.lock().unwrap() = Some(((lat * 10.0).round() / 10.0, (lon * 10.0).round() / 10.0)); }

/// ¿Este aviso de cambio de brillo lo ha provocado Glassbar? (puesto hace menos de 3 s)
pub fn es_propio() -> bool { PROPIO.lock().unwrap().is_some_and(|t| t.elapsed() < Duration::from_secs(3)) }

/// Segundos desde la última pulsación o movimiento del ratón.
fn inactivo_s() -> f64 {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !GetLastInputInfo(&mut li).as_bool() { return 0.0; }
        windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(li.dwTime) as f64 / 1000.0
    }
}

/// Windows avisa de un brillo nuevo que no ha puesto Glassbar. Solo cuenta como ajuste del usuario si
/// acaba de tocar el teclado o el ratón: el atenuado por inactividad no se aprende.
pub fn aviso_externo(v: f32) {
    if activo() && inactivo_s() < 15.0 { enviar(Msg::Manual(v)); }
}

fn ahora_unix() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0) }

/// Sin ubicación todavía: el meridiano de la zona horaria y una latitud media.
fn ubic_de_respaldo() -> (f64, f64) {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    let (l, u) = unsafe { (GetLocalTime(), GetSystemTime()) };
    let mut min = (l.wHour as i32 * 60 + l.wMinute as i32) - (u.wHour as i32 * 60 + u.wMinute as i32);
    // Otro día que en UTC: la hora local ha dado la vuelta al reloj
    if l.wDay != u.wDay { min += if min < 0 { 1440 } else { -1440 }; }
    (40.0, (min as f64 / 4.0).clamp(-180.0, 180.0))
}

pub fn start() {
    let (tx, rx) = channel::<Msg>();
    if TX.set(tx).is_err() { return; }
    let d = de_ini(&std::fs::read_to_string(ruta()).unwrap_or_default());
    ACTIVO.store(d.activo, Ordering::Relaxed);
    std::thread::spawn(move || hilo(rx, d));
}

fn hilo(rx: Receiver<Msg>, mut d: Datos) {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let Some(wmi) = ccenter::Wmi::new().filter(|w| w.brightness().is_some()) else {
        SOPORTE.store(2, Ordering::Relaxed);
        ACTIVO.store(false, Ordering::Relaxed);
        // Sin brillo por WMI no hay nada que hacer: se atienden los mensajes para no bloquear a nadie
        while rx.recv().is_ok() {}
        return;
    };
    SOPORTE.store(1, Ordering::Relaxed);
    let mut ret: Option<Retencion> = None;
    let mut puesto: Option<f32> = None;
    let mut rapido = d.activo;
    let mut guardar_en: Option<Instant> = None;
    loop {
        let mut espera = if !d.activo { None } else if rapido { Some(Duration::from_secs(4)) } else { Some(Duration::from_secs(90)) };
        if let Some(g) = guardar_en { let r = g.saturating_duration_since(Instant::now()); espera = Some(espera.map_or(r, |e| e.min(r))); }
        let msg = match espera {
            None => match rx.recv() { Ok(m) => Some(m), Err(_) => return },
            Some(e) => match rx.recv_timeout(e) { Ok(m) => Some(m), Err(RecvTimeoutError::Timeout) => None, Err(_) => return },
        };
        if guardar_en.is_some_and(|g| Instant::now() >= g) { guardar(&d); guardar_en = None; }
        // Ubicación nueva del tiempo
        if let Some(u) = *UBIC.lock().unwrap() { if d.ubic != Some(u) { d.ubic = Some(u); guardar_en.get_or_insert(Instant::now()); } }
        let (lat, lon) = d.ubic.unwrap_or_else(ubic_de_respaldo);
        let ahora = ahora_unix();
        let t = luz(elevacion_solar(lat, lon, ahora));
        let manana = sube(lat, lon, ahora);
        let fr = franja(t, manana);
        match msg {
            Some(Msg::Manual(v)) => {
                if !d.activo { continue; }
                // Es el valor que ya habíamos puesto (vuelta del atenuado): nada que aprender
                if puesto.is_some_and(|p| (p - v).abs() < 0.015) { continue; }
                aprender(&mut d, t, manana, v);
                puesto = Some(v);
                ret = Some(Retencion { desde: ahora, franja: fr });
                rapido = false;
                // Al arrastrar llegan muchos: se guarda cuando se calma
                guardar_en = Some(Instant::now() + Duration::from_secs(3));
                continue;
            }
            Some(Msg::Activar(on)) => { d.activo = on; ret = None; rapido = on; guardar(&d); if !on { continue; } }
            Some(Msg::Restablecer) => { d.off = [0.0; 4]; ret = None; rapido = d.activo; guardar(&d); if !d.activo { continue; } }
            None => {}
        }
        if !d.activo { continue; }
        // Modo demostración (capturas): se enseña el interruptor, pero el brillo real no se toca
        if sys::demo() { continue; }
        // Nadie mirando (o pantalla atenuada por Windows): no se pelea con el atenuado
        if inactivo_s() > 90.0 { continue; }
        if let Some(r) = ret { if retenido(&r, ahora, fr) { continue; } ret = None; }
        let Some(cur) = wmi.brightness() else { continue };
        let obj = objetivo(&d, t, manana);
        let nuevo = paso(cur, obj, if rapido { PASO_RAPIDO } else { PASO_NORMAL });
        if (nuevo - cur).abs() < 0.01 { rapido = false; continue; }
        *PROPIO.lock().unwrap() = Some(Instant::now());
        if wmi.set_brightness(nuevo).is_some() {
            // Algunas pantallas solo tienen unos niveles: lo que cuenta es lo que ha quedado
            let real = wmi.brightness().unwrap_or(nuevo);
            *PROPIO.lock().unwrap() = Some(Instant::now());
            puesto = Some(real);
            ccenter::brillo_cambiado(real);
            // Si la pantalla no puede dar ese paso (niveles gruesos), no insistir cada 4 s
            if (real - cur).abs() < 0.005 { rapido = false; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Segundos Unix de una fecha y hora UTC (algoritmo de días civiles).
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
    const MAD: (f64, f64) = (40.4, -3.7);

    #[test]
    fn elevacion_madrid() {
        // Solsticio de verano: a mediodía solar (~12:15 UTC) el sol está a ~73°
        let e = elevacion_solar(MAD.0, MAD.1, unix(2026, 6, 21, 12.25));
        assert!((e - 73.0).abs() < 1.5, "{e}");
        // Medianoche: bien por debajo del horizonte
        assert!(elevacion_solar(MAD.0, MAD.1, unix(2026, 6, 21, 0.25)) < -20.0);
        // Equinoccio: sale hacia las 6:22 UTC (7:22 en Madrid), elevación ~0
        let e = elevacion_solar(MAD.0, MAD.1, unix(2026, 3, 20, 6.37));
        assert!(e.abs() < 1.0, "{e}");
        // Invierno: a mediodía ~26°
        let e = elevacion_solar(MAD.0, MAD.1, unix(2026, 12, 21, 12.25));
        assert!((e - 26.0).abs() < 1.5, "{e}");
        assert!(sube(MAD.0, MAD.1, unix(2026, 3, 20, 8.0)));
        assert!(!sube(MAD.0, MAD.1, unix(2026, 3, 20, 17.0)));
    }

    #[test]
    fn curva_suave_y_franjas() {
        let d = Datos::default();
        assert_eq!(luz(-30.0), 0.0);
        assert_eq!(luz(40.0), 1.0);
        assert!((objetivo(&d, 0.0, true) - 0.32).abs() < 1e-6);
        assert!((objetivo(&d, 1.0, false) - 0.85).abs() < 1e-6);
        // Un día entero minuto a minuto: nunca un salto de más de 1 punto entre minutos
        let t0 = unix(2026, 11, 26, 0.0);
        let mut prev: Option<f32> = None;
        let mut vistas = std::collections::HashSet::new();
        for m in 0..1440 {
            let u = t0 + m as f64 * 60.0;
            let t = luz(elevacion_solar(MAD.0, MAD.1, u));
            let s = sube(MAD.0, MAD.1, u);
            let o = objetivo(&d, t, s);
            if let Some(p) = prev { assert!((o - p).abs() < 0.01, "salto en el minuto {m}: {p} → {o}"); }
            prev = Some(o);
            vistas.insert(franja(t, s) as u8);
        }
        // Pasa por las cuatro franjas
        assert_eq!(vistas.len(), 4);
        assert_eq!(franja(0.5, true), Franja::Amanecer);
        assert_eq!(franja(0.5, false), Franja::Atardecer);
    }

    #[test]
    fn aprende_como_android() {
        let mut d = Datos::default();
        // De noche el usuario lo baja al 20 %: desde entonces la noche es 20 %
        aprender(&mut d, 0.0, false, 0.20);
        assert!((objetivo(&d, 0.0, false) - 0.20).abs() < 1e-5);
        assert!((objetivo(&d, 0.0, true) - 0.20).abs() < 1e-5);
        // El día no cambia
        assert!((objetivo(&d, 1.0, true) - 0.85).abs() < 1e-5);
        // En pleno atardecer lo sube: ese punto queda exacto y el amanecer no se toca
        let antes_amanecer = objetivo(&d, 0.5, true);
        aprender(&mut d, 0.5, false, 0.70);
        assert!((objetivo(&d, 0.5, false) - 0.70).abs() < 1e-5);
        assert!((objetivo(&d, 0.5, true) - antes_amanecer).abs() < 1e-5);
        // En un punto intermedio el valor elegido sale exacto y la curva sigue siendo continua
        aprender(&mut d, 0.3, true, 0.40);
        assert!((objetivo(&d, 0.3, true) - 0.40).abs() < 1e-5);
        let mut prev = objetivo(&d, 0.0, true);
        for i in 1..=100 { let o = objetivo(&d, i as f32 / 100.0, true); assert!((o - prev).abs() < 0.05); prev = o; }
        // Nunca por debajo del mínimo ni por encima del máximo
        aprender(&mut d, 1.0, true, 5.0);
        assert!(objetivo(&d, 1.0, true) <= 1.0);
        aprender(&mut d, 0.0, true, -1.0);
        assert!(objetivo(&d, 0.0, true) >= MIN_BRILLO);
    }

    #[test]
    fn pasos_y_retencion() {
        assert!((paso(0.30, 0.85, 0.03) - 0.33).abs() < 1e-6);
        assert!((paso(0.85, 0.30, 0.03) - 0.82).abs() < 1e-6);
        assert_eq!(paso(0.50, 0.51, 0.03), 0.51);
        // De 30 % a 85 % a pasos rápidos: ~28 pasos de 4 s, menos de 2 minutos
        let (mut v, mut n) = (0.30f32, 0);
        while (v - 0.85).abs() > 1e-4 { v = paso(v, 0.85, PASO_RAPIDO); n += 1; }
        assert!(n <= 30, "{n}");
        let r = Retencion { desde: 1000.0, franja: Franja::Atardecer };
        assert!(retenido(&r, 1000.0 + 600.0, Franja::Atardecer));
        assert!(!retenido(&r, 1000.0 + RETENCION_S + 1.0, Franja::Atardecer));
        assert!(!retenido(&r, 1001.0, Franja::Noche));
    }

    #[test]
    fn ini_ida_y_vuelta() {
        let d = Datos { activo: true, curva: Curva { noche: 0.3, dia: 0.9 }, off: [-0.1, 0.05, 0.0, 0.2], ubic: Some((40.4, -3.7)) };
        let r = de_ini(&a_ini(&d));
        assert_eq!(r.activo, true);
        assert_eq!(r.ubic, Some((40.4, -3.7)));
        for i in 0..4 { assert!((r.off[i] - d.off[i]).abs() < 1e-3); }
        assert!((r.curva.dia - 0.9).abs() < 1e-3);
        // Vacío o con basura: valores por defecto, desactivado
        let v = de_ini("activo = sí\nnoche = nan\noff_dia = 9\nlat = 400\nlon = 3");
        assert!(!v.activo);
        assert_eq!(v.curva, Curva::default());
        assert_eq!(v.off[2], OFF_MAX);
        assert_eq!(v.ubic, None);
        assert_eq!(de_ini(""), Datos::default());
    }
}
