//! Letra sincronizada: la línea que suena, en la isla, en lugar del artista («isla_letra = 1»).
//!
//! Las letras vienen de LRCLIB (lrclib.net: gratis, sin clave). Se piden una vez por canción, y solo con
//! la opción encendida: lo que se envía es el título, el artista y la duración.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::sys;

static ON: AtomicU8 = AtomicU8::new(0);
pub fn on() -> bool {
    let v = ON.load(Ordering::Relaxed);
    if v != 0 { return v == 1; }
    let on = sys::config_value("isla_letra").is_some_and(|v| v.trim() == "1");
    ON.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    on
}
pub fn set_on(on: bool) {
    ON.store(if on { 1 } else { 2 }, Ordering::Relaxed);
    if on { sys::set_config_value("isla_letra", "1") } else { sys::remove_config_value("isla_letra") }
}

/// (canción, sus líneas con el segundo en que empiezan; None mientras se pide o si no hay)
static CACHE: Mutex<Option<(String, Option<Vec<(f32, String)>>)>> = Mutex::new(None);

/// «[01:02.50] texto» por línea → (segundo, texto). Las líneas sin marca se saltan.
pub fn lrc(s: &str) -> Vec<(f32, String)> {
    let mut v: Vec<(f32, String)> = s.lines().filter_map(|l| {
        let l = l.trim();
        let (marca, texto) = l.strip_prefix('[')?.split_once(']')?;
        let (m, sg) = marca.split_once(':')?;
        Some((m.trim().parse::<f32>().ok()? * 60.0 + sg.trim().parse::<f32>().ok()?, texto.trim().to_string()))
    }).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v
}

/// La línea que toca en `pos` (la última que ya empezó); None antes de la primera o si está vacía.
pub fn en(lineas: &[(f32, String)], pos: f32) -> Option<&str> {
    let i = lineas.partition_point(|l| l.0 <= pos + 0.25);
    lineas.get(i.checked_sub(1)?).map(|l| l.1.as_str()).filter(|t| !t.is_empty())
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn pedir(title: &str, artist: &str, dur: f32) -> Option<Vec<(f32, String)>> {
    if sys::demo() {
        return Some(lrc("[00:00.00] Walking through the city lights\n[00:20.00] Nothing left but you and me\n[00:40.00] Every road leads back to here\n[01:00.00] Turn it up, the night is clear\n[01:20.00] Walking through the city lights"));
    }
    let (t, a) = (url_encode(title), url_encode(artist));
    let leer = |b: Vec<u8>| -> Option<Vec<(f32, String)>> {
        let j = String::from_utf8_lossy(&b);
        let i = j.find("\"syncedLyrics\":\"")?;
        Some(lrc(&crate::traducir::cadena_json(&j[i + 16..]))).filter(|v| !v.is_empty())
    };
    let exacta = if dur > 0.0 { format!("&duration={}", dur.round() as u32) } else { String::new() };
    crate::net::get(&format!("https://lrclib.net/api/get?track_name={t}&artist_name={a}{exacta}")).and_then(leer)
        // Sin la duración exacta, la primera de la búsqueda que tenga letra sincronizada
        .or_else(|| crate::net::get(&format!("https://lrclib.net/api/search?track_name={t}&artist_name={a}")).and_then(leer))
}

/// La línea que suena ahora de esta canción (y, si aún no se tiene, la pide en segundo plano).
pub fn linea(title: &str, artist: &str, pos: f32, dur: f32) -> Option<String> {
    if !on() || title.is_empty() { return None; }
    let key = format!("{title}\u{1}{artist}");
    let mut c = CACHE.lock().unwrap();
    if c.as_ref().is_none_or(|x| x.0 != key) {
        *c = Some((key.clone(), None));
        let (t, a) = (title.to_string(), artist.to_string());
        std::thread::spawn(move || {
            let l = pedir(&t, &a, dur);
            let mut c = CACHE.lock().unwrap();
            if c.as_ref().is_some_and(|x| x.0 == key) { *c = Some((key, l)); }
        });
        return None;
    }
    en(c.as_ref()?.1.as_ref()?, pos).map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lineas_y_momento() {
        let l = lrc("[ar:x]\n[00:10.50] Uno\n[00:05.00] Cero\n[01:02.00] Dos\n[01:30.00]\nsin marca");
        assert_eq!(l.len(), 4);
        assert_eq!(en(&l, 2.0), None);
        assert_eq!(en(&l, 5.0), Some("Cero"));
        assert_eq!(en(&l, 10.4), Some("Uno"));
        assert_eq!(en(&l, 70.0), Some("Dos"));
        assert_eq!(en(&l, 95.0), None);
    }
}

#[cfg(test)]
mod real {
    /// Consulta de verdad: `cargo test -- --ignored letra_real --nocapture`.
    #[test]
    #[ignore]
    fn letra_real() {
        let l = super::pedir("Midnight City", "M83", 243.0).expect("sin letra");
        println!("{} líneas; a los 60 s: {:?}", l.len(), super::en(&l, 60.0));
    }
}
