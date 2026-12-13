//! Zonas horarias y monedas en el buscador.
//!
//! - «hora en tokio», «time in new york», «15:00 en tokio», «15:00 londres en los ángeles»: con las zonas
//!   horarias de Windows (cambio de hora incluido), sin conexión.
//! - «100 usd en eur», «50 € a dólares», «20 libras»: con el cambio del día del Banco Central Europeo
//!   (un XML público, sin clave), guardado en `divisas.txt` y renovado cada 12 horas.

use crate::{i18n, sys};
use std::sync::Mutex;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::Time::*;

// ---------------------------------------------------------------- ciudades
/// (nombres en minúsculas, nombre bonito, clave de zona de Windows)
const CIUDADES: &[(&[&str], &str, &str)] = &[
    (&["madrid", "españa", "spain", "barcelona", "valencia", "sevilla"], "Madrid", "Romance Standard Time"),
    (&["parís", "paris", "francia", "france", "bruselas", "brussels"], "París", "Romance Standard Time"),
    (&["canarias", "canary islands", "las palmas", "tenerife"], "Canarias", "GMT Standard Time"),
    (&["londres", "london", "reino unido", "uk", "dublín", "dublin"], "Londres", "GMT Standard Time"),
    (&["lisboa", "lisbon", "portugal", "oporto", "porto"], "Lisboa", "GMT Standard Time"),
    (&["berlín", "berlin", "alemania", "germany", "roma", "rome", "italia", "italy", "ámsterdam", "amsterdam", "viena", "vienna", "zúrich", "zurich", "estocolmo", "stockholm"], "Berlín", "W. Europe Standard Time"),
    (&["atenas", "athens", "grecia", "greece", "bucarest", "bucharest"], "Atenas", "GTB Standard Time"),
    (&["helsinki", "kiev", "kyiv"], "Helsinki", "FLE Standard Time"),
    (&["estambul", "istanbul", "turquía", "turkey"], "Estambul", "Turkey Standard Time"),
    (&["moscú", "moscow", "rusia", "russia"], "Moscú", "Russian Standard Time"),
    (&["el cairo", "cairo", "egipto", "egypt"], "El Cairo", "Egypt Standard Time"),
    (&["johannesburgo", "johannesburg", "sudáfrica", "south africa", "ciudad del cabo", "cape town"], "Johannesburgo", "South Africa Standard Time"),
    (&["lagos", "nigeria"], "Lagos", "W. Central Africa Standard Time"),
    (&["dubái", "dubai", "abu dabi", "abu dhabi"], "Dubái", "Arabian Standard Time"),
    (&["india", "delhi", "nueva delhi", "new delhi", "bombay", "mumbai", "bangalore"], "India", "India Standard Time"),
    (&["bangkok", "tailandia", "thailand", "yakarta", "jakarta", "hanói", "hanoi"], "Bangkok", "SE Asia Standard Time"),
    (&["singapur", "singapore", "kuala lumpur", "manila"], "Singapur", "Singapore Standard Time"),
    (&["pekín", "pekin", "beijing", "shanghái", "shanghai", "china", "hong kong", "taipéi", "taipei"], "Pekín", "China Standard Time"),
    (&["tokio", "tokyo", "japón", "japon", "japan", "osaka"], "Tokio", "Tokyo Standard Time"),
    (&["seúl", "seul", "seoul", "corea", "korea"], "Seúl", "Korea Standard Time"),
    (&["sídney", "sidney", "sydney", "melbourne", "australia"], "Sídney", "AUS Eastern Standard Time"),
    (&["auckland", "nueva zelanda", "new zealand"], "Auckland", "New Zealand Standard Time"),
    (&["honolulu", "hawái", "hawaii"], "Honolulu", "Hawaiian Standard Time"),
    (&["los ángeles", "los angeles", "la", "san francisco", "seattle", "vancouver", "california"], "Los Ángeles", "Pacific Standard Time"),
    (&["denver", "calgary"], "Denver", "Mountain Standard Time"),
    (&["chicago", "dallas", "houston"], "Chicago", "Central Standard Time"),
    (&["méxico", "mexico", "ciudad de méxico", "mexico city", "cdmx", "guadalajara", "monterrey"], "Ciudad de México", "Central Standard Time (Mexico)"),
    (&["nueva york", "new york", "nyc", "miami", "boston", "washington", "toronto", "montreal"], "Nueva York", "Eastern Standard Time"),
    (&["bogotá", "bogota", "colombia", "lima", "perú", "peru", "quito", "ecuador", "panamá", "panama"], "Bogotá", "SA Pacific Standard Time"),
    (&["la habana", "havana", "cuba"], "La Habana", "Cuba Standard Time"),
    (&["caracas", "venezuela"], "Caracas", "Venezuela Standard Time"),
    (&["santiago", "santiago de chile", "chile"], "Santiago", "Pacific SA Standard Time"),
    (&["buenos aires", "argentina", "montevideo", "uruguay"], "Buenos Aires", "Argentina Standard Time"),
    (&["são paulo", "sao paulo", "río de janeiro", "rio de janeiro", "brasil", "brazil"], "São Paulo", "E. South America Standard Time"),
    (&["utc", "gmt"], "UTC", "UTC"),
];

fn ciudad(s: &str) -> Option<(&'static str, &'static str)> {
    let s = s.trim().trim_end_matches(['?', '.']).trim();
    CIUDADES.iter().find(|c| c.0.contains(&s)).map(|c| (c.1, c.2))
}

/// La hora de ahora en una ciudad: (nombre, hora, minuto).
pub fn hora_de(c: &str) -> Option<(&'static str, u16, u16)> {
    let (n, clave) = ciudad(&c.to_lowercase())?;
    let utc = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
    let l = a_local(&utc, Some(&zona(clave)?))?;
    Some((n, l.wHour, l.wMinute))
}

fn zona(clave: &str) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
    let mut i = 0;
    loop {
        let mut z = DYNAMIC_TIME_ZONE_INFORMATION::default();
        if unsafe { EnumDynamicTimeZoneInformation(i, &mut z) } != 0 { return None; }
        let n = z.TimeZoneKeyName.iter().position(|&c| c == 0).unwrap_or(z.TimeZoneKeyName.len());
        if String::from_utf16_lossy(&z.TimeZoneKeyName[..n]) == clave { return Some(z); }
        i += 1;
    }
}

/// UTC → hora de esa zona (None = la de este equipo).
fn a_local(utc: &SYSTEMTIME, z: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> Option<SYSTEMTIME> {
    let mut l = SYSTEMTIME::default();
    unsafe { SystemTimeToTzSpecificLocalTimeEx(z.map(|z| z as *const _), utc, &mut l).ok()?; }
    Some(l)
}

fn a_utc(local: &SYSTEMTIME, z: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> Option<SYSTEMTIME> {
    let mut u = SYSTEMTIME::default();
    unsafe { TzSpecificLocalTimeToSystemTimeEx(z.map(|z| z as *const _), local, &mut u).ok()?; }
    Some(u)
}

/// Minutos desde una fecha fija (para restar dos horas de días distintos).
fn minutos(t: &SYSTEMTIME) -> i64 {
    let (y, m, d) = (t.wYear as i64, t.wMonth as i64, t.wDay as i64);
    let (y2, m2) = if m <= 2 { (y - 1, m + 12) } else { (y, m) };
    let dias = 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 + (153 * (m2 - 3) + 2) / 5 + d;
    (dias * 24 + t.wHour as i64) * 60 + t.wMinute as i64
}

/// «+8 h», «−5 h 30 min», «la misma hora»
fn diferencia(min: i64) -> String {
    if min == 0 { return i18n::t("la misma hora que aquí").into(); }
    let s = if min > 0 { "+" } else { "\u{2212}" };
    let (h, m) = (min.abs() / 60, min.abs() % 60);
    let d = if m == 0 { format!("{s}{h} h") } else { format!("{s}{h} h {m} min") };
    i18n::tf("{} respecto a aquí", &[&d])
}

fn dia(t: &SYSTEMTIME, base: &SYSTEMTIME) -> &'static str {
    let d = minutos(&SYSTEMTIME { wHour: 0, wMinute: 0, ..*t }) - minutos(&SYSTEMTIME { wHour: 0, wMinute: 0, ..*base });
    if d > 0 { i18n::t(" (mañana)") } else if d < 0 { i18n::t(" (ayer)") } else { "" }
}

/// «15:00», «3pm», «9.30» → (hora, minuto)
fn hora(s: &str) -> Option<(u16, u16)> {
    let s = s.trim().to_lowercase();
    let (s, pm, am) = if let Some(x) = s.strip_suffix("pm") { (x.trim().to_string(), true, false) } else if let Some(x) = s.strip_suffix("am") { (x.trim().to_string(), false, true) } else { (s.clone(), false, false) };
    let (h, m) = s.split_once([':', '.']).unwrap_or((&s, "0"));
    let (mut h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    if !s.contains([':', '.']) && !pm && !am { return None; }
    if pm && h < 12 { h += 12; }
    if am && h == 12 { h = 0; }
    (h < 24 && m < 60).then_some((h, m))
}

/// (título, subtítulo) para «hora en tokio» o «15:00 [madrid] en tokio».
pub fn hora_en(q: &str) -> Option<(String, String)> {
    let l = q.trim().to_lowercase();
    if let Some(c) = ["hora en ", "qué hora es en ", "que hora es en ", "time in ", "what time is it in "].iter().find_map(|k| l.strip_prefix(k)) {
        let (nombre, clave) = ciudad(c)?;
        let z = zona(clave)?;
        let utc = unsafe { windows::Win32::System::SystemInformation::GetSystemTime() };
        let (alli, aqui) = (a_local(&utc, Some(&z))?, a_local(&utc, None)?);
        let t = format!("{:02}:{:02}{}", alli.wHour, alli.wMinute, dia(&alli, &aqui));
        return Some((i18n::tf("{} en {}", &[&t, &i18n::t(nombre)]), diferencia(minutos(&alli) - minutos(&aqui))));
    }
    // «15:00 en tokio», «15:00 madrid en tokio», «3pm london to tokyo»
    let (izq, dest) = [" en ", " a ", " to ", " in "].iter().find_map(|k| l.rsplit_once(k))?;
    let (dn, dc) = ciudad(dest)?;
    let (t, origen) = izq.trim().split_once(' ').map(|(a, b)| (a, Some(b))).unwrap_or((izq.trim(), None));
    let (h, m) = hora(t)?;
    let oz = match origen { Some(o) => Some(ciudad(o)?), None => None };
    let hoy = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let base = SYSTEMTIME { wHour: h, wMinute: m, wSecond: 0, wMilliseconds: 0, ..hoy };
    let zo = match oz { Some((_, c)) => Some(zona(c)?), None => None };
    let utc = a_utc(&base, zo.as_ref())?;
    let alli = a_local(&utc, Some(&zona(dc)?))?;
    let hh = format!("{h:02}:{m:02}");
    let sub = match oz { Some(o) => i18n::tf("Si son las {} en {}", &[&hh, &i18n::t(o.0)]), None => i18n::tf("Si aquí son las {}", &[&hh]) };
    Some((format!("{:02}:{:02}{} {}", alli.wHour, alli.wMinute, dia(&alli, &base), i18n::tf("en {}", &[&i18n::t(dn)])), sub))
}

// ---------------------------------------------------------------- monedas
/// (código, nombres)
const MONEDAS: &[(&str, &[&str])] = &[
    ("EUR", &["€", "eur", "euro", "euros"]),
    ("USD", &["$", "usd", "dólar", "dólares", "dolar", "dolares", "dollar", "dollars", "us$"]),
    ("GBP", &["£", "gbp", "libra", "libras", "pound", "pounds"]),
    ("JPY", &["¥", "jpy", "yen", "yenes"]),
    ("CHF", &["chf", "franco suizo", "francos suizos", "swiss franc", "swiss francs"]),
    ("CNY", &["cny", "yuan", "yuanes", "renminbi"]),
    ("MXN", &["mxn", "peso mexicano", "pesos mexicanos", "mexican peso", "mexican pesos"]),
    ("BRL", &["brl", "real", "reales", "real brasileño", "reales brasileños"]),
    ("CAD", &["cad", "dólar canadiense", "dólares canadienses", "canadian dollar", "canadian dollars"]),
    ("AUD", &["aud", "dólar australiano", "dólares australianos", "australian dollar", "australian dollars"]),
    ("INR", &["inr", "rupia", "rupias", "rupee", "rupees"]),
    ("KRW", &["krw", "won", "wones"]),
    ("SEK", &["sek", "corona sueca", "coronas suecas"]), ("NOK", &["nok", "corona noruega", "coronas noruegas"]),
    ("DKK", &["dkk", "corona danesa", "coronas danesas"]), ("PLN", &["pln", "zloty", "zlotys", "esloti", "eslotis"]),
    ("CZK", &["czk", "corona checa", "coronas checas"]), ("HUF", &["huf", "forinto", "forintos", "forint"]),
    ("TRY", &["try", "lira", "liras", "lira turca", "liras turcas"]), ("ZAR", &["zar", "rand", "rands"]),
    ("HKD", &["hkd"]), ("SGD", &["sgd"]), ("NZD", &["nzd"]), ("THB", &["thb", "baht"]), ("ILS", &["ils", "shekel", "séquel"]),
    ("RON", &["ron", "leu", "lei"]), ("ISK", &["isk"]), ("IDR", &["idr"]), ("MYR", &["myr", "ringgit"]), ("PHP", &["php"]), ("BGN", &["bgn"]),
];

fn moneda(s: &str) -> Option<&'static str> {
    let s = s.trim().trim_end_matches(['?', '.']).trim();
    MONEDAS.iter().find(|m| m.1.contains(&s)).map(|m| m.0)
}

/// Euros que vale una unidad de cada moneda: (fecha del BCE, [(código, unidades por euro)]).
static CAMBIO: Mutex<Option<(String, Vec<(String, f64)>)>> = Mutex::new(None);
static PIDIENDO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn archivo() -> String { sys::config_dir() + "\\divisas.txt" }

/// «<Cube time='2026-12-12'>» y «<Cube currency='USD' rate='1.0512'/>»
pub fn leer_bce(xml: &str) -> Option<(String, Vec<(String, f64)>)> {
    let attr = |s: &str, k: &str| -> Option<String> { let i = s.find(&format!("{k}='"))? + k.len() + 2; Some(s[i..i + s[i..].find('\'')?].to_string()) };
    let fecha = attr(xml, "time")?;
    let mut v = vec![("EUR".to_string(), 1.0)];
    for trozo in xml.split("<Cube ").skip(1) {
        if let (Some(c), Some(r)) = (attr(trozo, "currency"), attr(trozo, "rate").and_then(|r| r.parse().ok())) { v.push((c, r)); }
    }
    (v.len() > 10).then_some((fecha, v))
}

/// El cambio guardado; si falta o tiene más de 12 h, lo pide en segundo plano.
fn cambio() -> Option<(String, Vec<(String, f64)>)> {
    if sys::demo() {
        return Some(("2026-12-12".into(), vec![("EUR".into(), 1.0), ("USD".into(), 1.0512), ("GBP".into(), 0.8321), ("JPY".into(), 161.2), ("MXN".into(), 21.37)]));
    }
    let p = archivo();
    let viejo = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_none_or(|d| d.as_secs() > 12 * 3600);
    if viejo && !PIDIENDO.swap(true, std::sync::atomic::Ordering::Relaxed) {
        std::thread::spawn(|| {
            if let Some(x) = crate::net::get("https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml").and_then(|b| String::from_utf8(b).ok()) {
                if let Some(c) = leer_bce(&x) {
                    let _ = std::fs::write(archivo(), x);
                    *CAMBIO.lock().unwrap() = Some(c);
                }
            }
            PIDIENDO.store(false, std::sync::atomic::Ordering::Relaxed);
        });
    }
    let mut g = CAMBIO.lock().unwrap();
    if g.is_none() { *g = std::fs::read_to_string(&p).ok().and_then(|x| leer_bce(&x)); }
    g.clone()
}

/// «100 usd en eur», «50 € a dólares», «20 libras» (a euros, o a dólares si se pidió en euros).
/// (cantidad, de, a)
pub fn pedir_cambio(q: &str) -> Option<(f64, &'static str, &'static str)> {
    let l = q.trim().to_lowercase();
    let (izq, dest) = match [" en ", " a ", " to ", " in "].iter().find_map(|k| l.rsplit_once(k)) {
        Some((a, b)) => (a.to_string(), Some(moneda(b)?)),
        None => (l.clone(), None),
    };
    // El número, pegado o no a la moneda («100usd», «$100», «100 €»)
    let corte = izq.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(izq.len());
    let (num, cur) = if corte == 0 {
        let i = izq.find(|c: char| c.is_ascii_digit())?;
        (izq[i..].trim().to_string(), izq[..i].trim().to_string())
    } else { (izq[..corte].to_string(), izq[corte..].trim().to_string()) };
    // Con los dos signos, el último es el decimal («1.234,5» y «1,234.5»); con solo coma, también
    let num = match (num.rfind(','), num.rfind('.')) { (Some(c), Some(p)) if c > p => num.replace('.', "").replace(',', "."), (Some(_), Some(_)) => num.replace(',', ""), (Some(_), None) => num.replace(',', "."), _ => num };
    let n: f64 = num.parse().ok().filter(|n: &f64| *n > 0.0)?;
    let de = moneda(&cur)?;
    let a = dest.unwrap_or(if de == "EUR" { "USD" } else { "EUR" });
    (de != a).then_some((n, de, a))
}

/// (título, subtítulo, lo que se copia) para el buscador. Sin cambio aún: lo dice.
pub fn convertir(q: &str) -> Option<(String, String, String)> {
    let (n, de, a) = pedir_cambio(q)?;
    let Some((fecha, tabla)) = cambio() else {
        return Some((i18n::t("Buscando el cambio del día…").into(), i18n::t("Del Banco Central Europeo").into(), String::new()));
    };
    let r = |c: &str| tabla.iter().find(|x| x.0 == c).map(|x| x.1);
    let v = n / r(de)? * r(a)?;
    let num = |x: f64| -> String { let s = if x >= 1000.0 { format!("{x:.0}") } else if x >= 1.0 { format!("{x:.2}") } else { format!("{x:.4}") }; if i18n::coma() { s.replace('.', ",") } else { s } };
    let res = num(v);
    // «2026-12-11» → «11/12/2026» (en inglés se queda como viene)
    let fecha = match fecha.split('-').collect::<Vec<_>>()[..] { [y, m, d] if !i18n::en() => format!("{d}/{m}/{y}"), _ => fecha };
    Some((format!("{} {de} = {res} {a}", num(n).trim_end_matches(",00").trim_end_matches(".00")), i18n::tf("Cambio del BCE del {} · Intro para copiar", &[&fecha]), res))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piden_cambio() {
        assert_eq!(pedir_cambio("100 usd en eur"), Some((100.0, "USD", "EUR")));
        assert_eq!(pedir_cambio("50 € a dólares"), Some((50.0, "EUR", "USD")));
        assert_eq!(pedir_cambio("$20 to gbp"), Some((20.0, "USD", "GBP")));
        assert_eq!(pedir_cambio("20 libras"), Some((20.0, "GBP", "EUR")));
        assert_eq!(pedir_cambio("1.234,5 eur en yenes").map(|x| x.0), Some(1234.5));
        assert_eq!(pedir_cambio("12,5 euros"), Some((12.5, "EUR", "USD")));
        assert_eq!(pedir_cambio("100 km en millas"), None);
        assert_eq!(pedir_cambio("hola"), None);
    }

    #[test]
    fn lee_el_xml_del_bce() {
        let x = "<gesmes:Envelope><Cube><Cube time='2026-12-12'><Cube currency='USD' rate='1.0512'/><Cube currency='JPY' rate='161.2'/><Cube currency='GBP' rate='0.83'/><Cube currency='CHF' rate='0.93'/><Cube currency='SEK' rate='11.5'/><Cube currency='NOK' rate='11.7'/><Cube currency='DKK' rate='7.46'/><Cube currency='PLN' rate='4.3'/><Cube currency='CZK' rate='25.1'/><Cube currency='HUF' rate='400'/></Cube></Cube></gesmes:Envelope>";
        let (f, v) = leer_bce(x).unwrap();
        assert_eq!(f, "2026-12-12");
        assert_eq!(v.iter().find(|c| c.0 == "USD").map(|c| c.1), Some(1.0512));
    }

    #[test]
    fn horas_y_ciudades() {
        assert_eq!(hora("15:00"), Some((15, 0)));
        assert_eq!(hora("3pm"), Some((15, 0)));
        assert_eq!(hora("12am"), Some((0, 0)));
        assert_eq!(hora("15"), None);
        assert_eq!(ciudad("Tokyo").map(|c| c.0), None);
        assert_eq!(ciudad("tokyo").map(|c| c.0), Some("Tokio"));
        assert_eq!(diferencia(0), i18n::t("la misma hora que aquí"));
        // Zonas reales de Windows
        assert!(zona("Tokyo Standard Time").is_some());
        let (t, _) = hora_en("hora en tokio").unwrap();
        // El nombre sale en el idioma de la interfaz (en inglés en el runner de GitHub)
        assert!(t.contains("Tokio") || t.contains("Tokyo"), "{t}");
        let (t, _) = hora_en("12:00 utc en tokio").unwrap();
        assert!(t.starts_with("21:00"), "{t}");
    }
}
