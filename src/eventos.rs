//! Próximo evento del calendario: se lee el enlace iCal privado que dan Google Calendar y Outlook
//! (`calendario_ics` en config.ini), cada 10 minutos y en segundo plano. La isla avisa 5 minutos antes
//! y al empezar, con «Unirse» si el evento trae un enlace de Teams, Meet, Zoom o Webex; el panel del
//! reloj enseña el siguiente.
//!
//! Los tiempos se guardan como segundos «de reloj local» (días civiles × 86 400 + hora). Lo que viene en
//! UTC se pasa a la hora local con el desfase de ahora; lo que viene con TZID se toma como hora local
//! (lo normal es que el calendario esté en tu zona). Repeticiones: diaria, semanal (con BYDAY), mensual
//! y anual, con INTERVAL, COUNT, UNTIL y EXDATE; las ocurrencias movidas (RECURRENCE-ID) sustituyen a la
//! original.

use std::sync::Mutex;
use std::time::Duration;
use crate::{i18n, sys};

/// Un evento ya colocado: inicio y fin (segundos locales), título, todo el día y enlace para unirse.
#[derive(Clone, Debug, PartialEq)]
pub struct Evento { pub ini: i64, pub fin: i64, pub titulo: String, pub dia: bool, pub unirse: Option<String> }

// ---------------------------------------------------------------- fechas (puro)
/// Días desde 1970-01-01 de una fecha civil (algoritmo de Howard Hinnant).
pub fn dias(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Fecha civil de unos días desde 1970.
pub fn civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + if m <= 2 { 1 } else { 0 }, m, d)
}

/// Día de la semana (0 = lunes) de unos días desde 1970 (que fue jueves).
fn dia_semana(z: i64) -> u32 { ((z + 3).rem_euclid(7)) as u32 }

/// «20261212», «20261212T093000» o «20261212T093000Z» → (segundos locales, solo fecha). `desfase`:
/// segundos que hay que sumar a UTC para tener la hora local.
pub fn leer_fecha(v: &str, desfase: i64) -> Option<(i64, bool)> {
    let v = v.trim();
    let n = |a: usize, b: usize| v.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (n(0, 4)?, n(4, 6)? as u32, n(6, 8)? as u32);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) { return None; }
    let base = dias(y, m, d) * 86_400;
    if v.len() == 8 { return Some((base, true)); }
    if v.as_bytes().get(8) != Some(&b'T') { return None; }
    let s = n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15).unwrap_or(0);
    let utc = v.ends_with('Z');
    Some((base + s + if utc { desfase } else { 0 }, false))
}

/// «PT1H30M», «P1D», «-PT15M» → segundos.
fn leer_duracion(v: &str) -> Option<i64> {
    let (neg, v) = match v.strip_prefix('-') { Some(r) => (true, r), None => (false, v.strip_prefix('+').unwrap_or(v)) };
    let v = v.strip_prefix('P')?;
    let (mut total, mut num) = (0i64, String::new());
    for c in v.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let k: i64 = num.parse().ok()?;
                num.clear();
                total += k * match c { 'W' => 604_800, 'D' => 86_400, 'H' => 3600, 'M' => 60, _ => 1 };
            }
            _ => return None,
        }
    }
    Some(if neg { -total } else { total })
}

// ---------------------------------------------------------------- enlaces para unirse (puro)
/// El primer enlace de reunión (Teams, Meet, Zoom, Webex) que haya en el texto.
pub fn enlace_reunion(texto: &str) -> Option<String> {
    // (dominio, ¿valen subdominios?, principio de la ruta). Se compara el host EXACTO: «https://malo.com/?meet.google.com/»
    // o «https://meet.google.com@malo.com/» no son una reunión
    const SITIOS: [(&str, bool, &str); 5] = [
        ("teams.microsoft.com", false, "/l/meetup-join"), ("teams.live.com", false, "/meet"),
        ("meet.google.com", false, "/"), ("zoom.us", true, "/"), ("webex.com", true, "/"),
    ];
    let t = texto.replace("\\n", " ").replace("\\,", ",").replace("\\;", ";");
    let mut desde = 0;
    while let Some(i) = t[desde..].find("https://") {
        let ini = desde + i;
        let fin = t[ini..].find(|c: char| c.is_whitespace() || matches!(c, '"' | '<' | '>' | ')' | ']')).map(|k| ini + k).unwrap_or(t.len());
        let url = t[ini..fin].trim_end_matches(['.', ',', ';']);
        let resto = &url["https://".len()..];
        let corte = resto.find(['/', '?', '#', '\\']).unwrap_or(resto.len());
        let (autoridad, ruta) = resto.split_at(corte);
        let host = autoridad.to_ascii_lowercase();
        let limpio = !host.is_empty() && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
        let ok = limpio && SITIOS.iter().any(|(d, sub, p)| {
            (host == *d || (*sub && host.ends_with(&format!(".{d}")))) && ruta.starts_with(p)
        });
        if ok { return Some(url.to_string()); }
        desde = fin.max(ini + 1);
    }
    None
}

// ---------------------------------------------------------------- iCal (puro)
/// Una línea «NOMBRE;PARAM=…:valor» → (nombre, parámetros, valor).
fn partir(l: &str) -> Option<(String, &str, &str)> {
    let dp = l.find(':')?;
    let (cab, val) = (&l[..dp], &l[dp + 1..]);
    let (nombre, params) = cab.split_once(';').unwrap_or((cab, ""));
    Some((nombre.to_ascii_uppercase(), params, val))
}

fn desescapar(s: &str) -> String { s.replace("\\n", " ").replace("\\N", " ").replace("\\,", ",").replace("\\;", ";").replace("\\\\", "\\").trim().to_string() }

#[derive(Default, Clone)]
struct Crudo {
    uid: String, ini: Option<(i64, bool)>, fin: Option<i64>, dur: Option<i64>, titulo: String,
    texto: String, rrule: Option<String>, exdate: Vec<i64>, recurrence_id: Option<i64>, cancelado: bool,
}

/// Ocurrencias de un evento repetido entre `desde` y `hasta` (por su inicio). Puro.
fn repetir(ini: i64, regla: &str, exdate: &[i64], desde: i64, hasta: i64, desfase: i64) -> Vec<i64> {
    let mut freq = "";
    let (mut intervalo, mut cuenta, mut until, mut byday) = (1i64, None::<u32>, None::<i64>, Vec::<u32>::new());
    for p in regla.split(';') {
        let Some((k, v)) = p.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => freq = match v.to_ascii_uppercase().as_str() { "DAILY" => "d", "WEEKLY" => "w", "MONTHLY" => "m", "YEARLY" => "y", _ => "" },
            "INTERVAL" => intervalo = v.parse().unwrap_or(1).max(1),
            "COUNT" => cuenta = v.parse().ok(),
            "UNTIL" => until = leer_fecha(v, desfase).map(|(t, solo)| if solo { t + 86_399 } else { t }),
            "BYDAY" => byday = v.split(',').filter_map(|d| {
                let d = d.trim_start_matches(|c: char| c == '+' || c == '-' || c.is_ascii_digit()).to_ascii_uppercase();
                ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| *x == d).map(|i| i as u32)
            }).collect(),
            _ => {}
        }
    }
    if freq.is_empty() { return vec![ini]; }
    let (d0, hora) = (ini.div_euclid(86_400), ini.rem_euclid(86_400));
    let (y0, m0, dd0) = civil(d0);
    let mut out = Vec::new();
    let mut n = 0u32;
    let fin_util = until.unwrap_or(i64::MAX).min(hasta);
    // Candidatas en orden; se cuentan todas (también las de antes de `desde`) para que COUNT valga
    let mut push = |t: i64, out: &mut Vec<i64>| -> bool {
        if t > fin_util || cuenta.is_some_and(|c| n >= c) { return false; }
        n += 1;
        if t >= desde && !exdate.contains(&t) { out.push(t); }
        true
    };
    match freq {
        "d" => { let mut k = 0; while push(ini + k * intervalo * 86_400, &mut out) { k += 1; } }
        "w" => {
            let dias_sem = if byday.is_empty() { vec![dia_semana(d0)] } else { let mut v = byday.clone(); v.sort(); v };
            let lunes0 = d0 - dia_semana(d0) as i64;
            let mut semana = 0;
            'f: loop {
                for &wd in &dias_sem {
                    let d = lunes0 + semana * 7 * intervalo + wd as i64;
                    if d < d0 { continue; }
                    if !push(d * 86_400 + hora, &mut out) { break 'f; }
                }
                semana += 1;
                if semana > 5000 { break; }
            }
        }
        "m" | "y" => {
            let mut k = 0i64;
            loop {
                let (y, m) = if freq == "m" { let t = (m0 as i64 - 1) + k * intervalo; (y0 + t.div_euclid(12), (t.rem_euclid(12) + 1) as u32) } else { (y0 + k * intervalo, m0) };
                // Un día 31 en un mes que no lo tiene: ese mes no hay (como hacen los calendarios)
                if civil(dias(y, m, dd0)).2 == dd0 && !push(dias(y, m, dd0) * 86_400 + hora, &mut out) { break; }
                k += 1;
                if k > 2400 || dias(y, m, 1) * 86_400 > fin_util { break; }
            }
        }
        _ => {}
    }
    out
}

/// Eventos de un .ics que empiezan o siguen entre `desde` y `hasta`, por orden de inicio.
pub fn leer_ics(txt: &str, desde: i64, hasta: i64, desfase: i64) -> Vec<Evento> {
    // Líneas plegadas: las que empiezan por espacio o tabulador siguen a la anterior
    let mut lineas: Vec<String> = Vec::new();
    for l in txt.split('\n') {
        let l = l.strip_suffix('\r').unwrap_or(l);
        if (l.starts_with(' ') || l.starts_with('\t')) && !lineas.is_empty() { lineas.last_mut().unwrap().push_str(&l[1..]); } else { lineas.push(l.to_string()); }
    }
    let mut crudos: Vec<Crudo> = Vec::new();
    let mut cur: Option<Crudo> = None;
    let mut profundidad = 0;
    for l in &lineas {
        let Some((nombre, params, val)) = partir(l) else { continue };
        match (nombre.as_str(), val.to_ascii_uppercase().as_str()) {
            ("BEGIN", "VEVENT") => { cur = Some(Crudo::default()); profundidad = 0; continue; }
            ("BEGIN", _) if cur.is_some() => { profundidad += 1; continue; }
            ("END", "VEVENT") => { if let Some(c) = cur.take() { crudos.push(c); } continue; }
            ("END", _) if cur.is_some() => { profundidad -= 1; continue; }
            _ => {}
        }
        // (dentro de un VALARM no se lee nada)
        let Some(c) = cur.as_mut() else { continue };
        if profundidad > 0 { continue; }
        let _ = params;
        match nombre.as_str() {
            "UID" => c.uid = val.trim().to_string(),
            "DTSTART" => c.ini = leer_fecha(val, desfase),
            "DTEND" => c.fin = leer_fecha(val, desfase).map(|x| x.0),
            "DURATION" => c.dur = leer_duracion(val.trim()),
            "SUMMARY" => c.titulo = desescapar(val),
            "LOCATION" | "DESCRIPTION" | "URL" | "X-GOOGLE-CONFERENCE" => { c.texto.push(' '); c.texto.push_str(val); }
            "RRULE" => c.rrule = Some(val.trim().to_string()),
            "EXDATE" => c.exdate.extend(val.split(',').filter_map(|v| leer_fecha(v, desfase).map(|x| x.0))),
            "RECURRENCE-ID" => c.recurrence_id = leer_fecha(val, desfase).map(|x| x.0),
            "STATUS" => c.cancelado = val.trim().eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    // Ocurrencias movidas o canceladas: (uid, inicio original) que la serie no debe repetir
    let movidas: Vec<(String, i64)> = crudos.iter().filter_map(|c| c.recurrence_id.map(|r| (c.uid.clone(), r))).collect();
    let mut out = Vec::new();
    for c in &crudos {
        let Some((ini, dia)) = c.ini else { continue };
        if c.cancelado { continue; }
        let largo = c.fin.map(|f| f - ini).or(c.dur).unwrap_or(if dia { 86_400 } else { 3600 }).max(0);
        let unirse = enlace_reunion(&c.texto);
        let titulo = if c.titulo.is_empty() { i18n::t("(Sin título)").to_string() } else { c.titulo.clone() };
        let inicios = match (&c.rrule, c.recurrence_id) {
            (Some(r), None) => {
                let mut ex = c.exdate.clone();
                ex.extend(movidas.iter().filter(|m| m.0 == c.uid).map(|m| m.1));
                repetir(ini, r, &ex, desde - largo, hasta, desfase)
            }
            _ => vec![ini],
        };
        for t in inicios {
            if t + largo > desde && t < hasta { out.push(Evento { ini: t, fin: t + largo, titulo: titulo.clone(), dia, unirse: unirse.clone() }); }
        }
    }
    out.sort_by_key(|e| e.ini);
    out
}

// ---------------------------------------------------------------- estado y descarga
static EVENTOS: Mutex<Vec<Evento>> = Mutex::new(Vec::new());
/// Último error al leer el enlace (vacío si fue bien) y cuántos eventos trajo.
static ESTADO: Mutex<(String, usize)> = Mutex::new((String::new(), 0));
/// Avisos ya dados: (inicio del evento, 0 = 5 min antes, 1 = al empezar).
static AVISADOS: Mutex<Vec<(i64, u8)>> = Mutex::new(Vec::new());
/// El evento del último aviso (para el clic).
pub static AVISO: Mutex<Option<Evento>> = Mutex::new(None);

/// Segundos que hay que sumar a UTC para tener la hora local, y la hora local de ahora (segundos locales).
pub fn ahora_local() -> (i64, i64) {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let local = dias(st.wYear as i64, st.wMonth as u32, st.wDay as u32) * 86_400 + st.wHour as i64 * 3600 + st.wMinute as i64 * 60 + st.wSecond as i64;
    let utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
    // (redondeado al cuarto de hora: los desfases reales lo son)
    let des = ((local - utc) as f64 / 900.0).round() as i64 * 900;
    (des, local)
}

/// El enlace configurado (webcal:// vale como https://).
pub fn enlace() -> Option<String> {
    let v = sys::config_value("calendario_ics")?;
    let v = v.trim();
    let v = v.strip_prefix("webcal://").map(|r| format!("https://{r}")).unwrap_or_else(|| v.to_string());
    v.starts_with("https://").then_some(v)
}

/// ¿Parece un enlace iCal? (para el botón «Pegar enlace»)
pub fn parece_enlace(s: &str) -> bool {
    let s = s.trim();
    (s.starts_with("https://") || s.starts_with("webcal://")) && !s.contains(char::is_whitespace) && s.len() < 2000
}

/// «Pegar enlace» de Configuración: el del portapapeles, si lo parece.
pub fn pegar() {
    match crate::search::read_clipboard().filter(|s| parece_enlace(s)) {
        Some(u) => set_enlace(Some(&u)),
        None => *ESTADO.lock().unwrap() = (i18n::t("Copia antes el enlace iCal de tu calendario").into(), 0),
    }
}

pub fn set_enlace(v: Option<&str>) {
    sys::set_config_value("calendario_ics", v.map(str::trim).unwrap_or(""));
    EVENTOS.lock().unwrap().clear();
    *ESTADO.lock().unwrap() = (String::new(), 0);
    PEDIR.store(true, std::sync::atomic::Ordering::Relaxed);
}

static PEDIR: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Texto de estado para Configuración.
pub fn estado() -> String {
    if enlace().is_none() { return i18n::t("Pega el enlace iCal privado de Google Calendar u Outlook").into(); }
    let e = ESTADO.lock().unwrap().clone();
    if !e.0.is_empty() { return e.0; }
    if PEDIR.load(std::sync::atomic::Ordering::Relaxed) { return i18n::t("Leyendo el calendario…").into(); }
    i18n::tf("{} eventos en los próximos días", &[&e.1])
}

/// `MACBAR_ICS_PRUEBA=<archivo .ics>` (solo con `MACBAR_DEMO=1`): eventos de un archivo local, para
/// probar el panel y los avisos sin el calendario de nadie.
fn prueba() -> Option<Vec<Evento>> {
    let p = std::env::var("MACBAR_ICS_PRUEBA").ok().filter(|_| sys::demo())?;
    let txt = std::fs::read_to_string(p).ok()?;
    let (des, ahora) = ahora_local();
    Some(leer_ics(&txt, ahora - 86_400, ahora + 3 * 86_400, des))
}

/// Los próximos eventos con hora (no los de todo el día) que aún no han terminado.
pub fn proximos() -> Vec<Evento> {
    let (_, ahora) = ahora_local();
    if let Some(v) = prueba() { return v.into_iter().filter(|e| !e.dia && e.fin > ahora).collect(); }
    EVENTOS.lock().unwrap().iter().filter(|e| !e.dia && e.fin > ahora).cloned().collect()
}

/// «en 25 min», «ahora», «en 2 h 10 min», «mañana 9:30».
pub fn cuando(e: &Evento, ahora: i64) -> String {
    let falta = e.ini - ahora;
    if falta <= 0 { return i18n::t("en curso").into(); }
    let min = (falta + 59) / 60;
    if e.ini.div_euclid(86_400) != ahora.div_euclid(86_400) {
        let h = e.ini.rem_euclid(86_400);
        let hora = format!("{}:{:02}", h / 3600, h % 3600 / 60);
        return if e.ini.div_euclid(86_400) == ahora.div_euclid(86_400) + 1 { i18n::tf("mañana {}", &[&hora]) } else { hora };
    }
    if min < 60 { i18n::tf("en {} min", &[&min]) } else if min % 60 == 0 { i18n::tf("en {} h", &[&(min / 60)]) } else { i18n::tf("en {} h {} min", &[&(min / 60), &(min % 60)]) }
}

/// Hilo: lee el calendario cada 10 minutos y mira cada 15 s si toca avisar.
pub fn empezar() {
    std::thread::spawn(|| {
        let mut ultima: Option<std::time::Instant> = None;
        loop {
            let toca = PEDIR.swap(false, std::sync::atomic::Ordering::Relaxed) || ultima.is_none_or(|t| t.elapsed() > Duration::from_secs(600));
            if toca {
                if let Some(url) = enlace() {
                    ultima = Some(std::time::Instant::now());
                    match crate::net::fetch(&url) {
                        Ok(b) => {
                            let (des, ahora) = ahora_local();
                            let v = leer_ics(&String::from_utf8_lossy(&b), ahora - 86_400, ahora + 3 * 86_400, des);
                            *ESTADO.lock().unwrap() = (String::new(), v.iter().filter(|e| e.fin > ahora).count());
                            *EVENTOS.lock().unwrap() = v;
                        }
                        Err(f) => *ESTADO.lock().unwrap() = (f.message(), 0),
                    }
                    crate::settings::refresh();
                } else {
                    EVENTOS.lock().unwrap().clear();
                }
            }
            avisar();
            std::thread::sleep(Duration::from_secs(15));
        }
    });
}

/// ¿Toca avisar de alguno? 5 minutos antes y al empezar, una vez cada cosa.
fn avisar() {
    let (_, ahora) = ahora_local();
    for e in proximos() {
        let falta = e.ini - ahora;
        let cual = if (240..=300).contains(&falta) { 0 } else if (-60..=0).contains(&falta) { 1 } else { continue };
        let mut av = AVISADOS.lock().unwrap();
        if av.contains(&(e.ini, cual)) { continue; }
        av.push((e.ini, cual));
        av.retain(|a| a.0 > ahora - 86_400);
        drop(av);
        if crate::profiles::presenting() { continue; }
        let conexion = e.unirse.is_some();
        *AVISO.lock().unwrap() = Some(e);
        crate::live::show(crate::live::Hud::Evento(cual == 1, conexion), if cual == 1 { 15_000 } else { 9_000 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_fechas_van_y_vuelven() {
        assert_eq!(dias(1970, 1, 1), 0);
        assert_eq!(civil(dias(2026, 12, 12)), (2026, 12, 12));
        assert_eq!(civil(dias(2028, 2, 29)), (2028, 2, 29));
        assert_eq!(dia_semana(dias(2026, 12, 12)), 5); // sábado
        assert_eq!(leer_fecha("20261212", 0), Some((dias(2026, 12, 12) * 86_400, true)));
        assert_eq!(leer_fecha("20261212T093000", 3600), Some((dias(2026, 12, 12) * 86_400 + 9 * 3600 + 1800, false)));
        assert_eq!(leer_fecha("20261212T093000Z", 3600), Some((dias(2026, 12, 12) * 86_400 + 10 * 3600 + 1800, false)));
        assert_eq!(leer_duracion("PT1H30M"), Some(5400));
        assert_eq!(leer_duracion("P1D"), Some(86_400));
    }

    #[test]
    fn el_enlace_de_la_reunion_se_encuentra() {
        assert_eq!(enlace_reunion("Únete: https://meet.google.com/abc-defg-hij\\nOtra cosa").as_deref(), Some("https://meet.google.com/abc-defg-hij"));
        assert_eq!(enlace_reunion("<https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0?context=y>").as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting_x/0?context=y"));
        assert_eq!(enlace_reunion("Mapa https://maps.google.com/x y luego https://us02web.zoom.us/j/123?pwd=z.").as_deref(), Some("https://us02web.zoom.us/j/123?pwd=z"));
        // Un enlace que solo menciona zoom.us en la ruta no cuenta
        assert_eq!(enlace_reunion("https://ejemplo.com/zoom.us/j/1"), None);
        // Ni el nombre en la consulta, ni un usuario delante, ni un dominio que solo lo termina
        assert_eq!(enlace_reunion("https://malo.com/?meet.google.com/abc"), None);
        assert_eq!(enlace_reunion("https://meet.google.com@malo.com/abc"), None);
        assert_eq!(enlace_reunion("https://malozoom.us/j/1"), None);
        assert_eq!(enlace_reunion("https://meet.google.com.malo.com/abc"), None);
        assert_eq!(enlace_reunion("https://teams.microsoft.com/otra/cosa"), None);
        assert_eq!(enlace_reunion(r"https://malo.com\meet.google.com/abc"), None);
        assert_eq!(enlace_reunion("https://meet.google.com%2emalo.com/abc"), None);
        assert_eq!(enlace_reunion("Sala 3, segunda planta"), None);
    }

    #[test]
    fn el_ics_se_lee_con_repeticiones_y_excepciones() {
        let d = dias(2026, 12, 14); // lunes
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART;TZID=Europe/Madrid:20261214T093000\r\nDTEND;TZID=Europe/Madrid:20261214T094500\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR;COUNT=6\r\nEXDATE;TZID=Europe/Madrid:20261216T093000\r\nSUMMARY:Daily\\, equipo\r\nDESCRIPTION:Unirse: https://meet.google.com/aaa-bbbb-ccc\r\n  más texto\r\nBEGIN:VALARM\r\nSUMMARY:no es el título\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a\r\nRECURRENCE-ID;TZID=Europe/Madrid:20261218T093000\r\nDTSTART;TZID=Europe/Madrid:20261218T120000\r\nDTEND;TZID=Europe/Madrid:20261218T121500\r\nSUMMARY:Daily movida\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261215\r\nDTEND;VALUE=DATE:20261216\r\nSUMMARY:Vacaciones\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261215T150000Z\r\nDURATION:PT30M\r\nSUMMARY:Cancelada\r\nSTATUS:CANCELLED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let v = leer_ics(ics, d * 86_400, (d + 14) * 86_400, 3600);
        let t = |dd: i64, h: i64, m: i64| (d + dd) * 86_400 + h * 3600 + m * 60;
        let resumen: Vec<(i64, &str, bool)> = v.iter().map(|e| (e.ini, e.titulo.as_str(), e.dia)).collect();
        assert_eq!(resumen, vec![
            (t(0, 9, 30), "Daily, equipo", false),
            (t(1, 0, 0), "Vacaciones", true),
            (t(4, 12, 0), "Daily movida", false),
            (t(7, 9, 30), "Daily, equipo", false),
            (t(9, 9, 30), "Daily, equipo", false),
            (t(11, 9, 30), "Daily, equipo", false),
        ]);
        assert_eq!(v[0].fin - v[0].ini, 15 * 60);
        assert_eq!(v[0].unirse.as_deref(), Some("https://meet.google.com/aaa-bbbb-ccc"));
    }

    #[test]
    fn repeticiones_mensuales_diarias_y_con_fin() {
        let ini = dias(2026, 1, 31) * 86_400 + 10 * 3600;
        // El 31 solo en los meses que lo tienen
        let v = repetir(ini, "FREQ=MONTHLY", &[], 0, dias(2026, 6, 1) * 86_400, 0);
        assert_eq!(v.iter().map(|t| civil(t.div_euclid(86_400)).1).collect::<Vec<_>>(), vec![1, 3, 5]);
        let v = repetir(ini, "FREQ=DAILY;INTERVAL=2;UNTIL=20260206", &[], 0, i64::MAX / 2, 0);
        assert_eq!(v.len(), 4);
        // COUNT cuenta también las que ya pasaron
        let v = repetir(ini, "FREQ=DAILY;COUNT=3", &[], ini + 86_400, i64::MAX / 2, 0);
        assert_eq!(v.len(), 2);
    }

    #[test]
    fn la_cuenta_atras_se_lee_bien() {
        let base = dias(2026, 12, 14) * 86_400;
        let e = |ini: i64| Evento { ini, fin: ini + 1800, titulo: String::new(), dia: false, unirse: None };
        let ahora = base + 9 * 3600;
        assert_eq!(cuando(&e(ahora + 25 * 60), ahora), i18n::tf("en {} min", &[&25]));
        assert_eq!(cuando(&e(ahora - 60), ahora), i18n::t("en curso"));
        assert_eq!(cuando(&e(base + 86_400 + 9 * 3600 + 1800), ahora), i18n::tf("mañana {}", &[&"9:30"]));
    }
}
