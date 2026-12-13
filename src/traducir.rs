//! Traducción rápida: el texto copiado (o el que se escriba) al idioma de Glassbar.
//!
//! Usa MyMemory (gratis, sin clave, detecta el idioma de origen). Solo se envía cuando el usuario lo pide
//! con Intro en el buscador, nunca al copiar. La traducción se copia y la isla la enseña.
use std::sync::Mutex;

/// Última traducción (para el aviso de la isla).
pub static NOTA: Mutex<String> = Mutex::new(String::new());

/// Máximo que acepta MyMemory sin cuenta.
pub const MAX: usize = 500;

/// Cadena JSON que empieza tras la comilla de apertura, con sus escapes (`\n`, `\"`, `\uXXXX`…).
pub fn cadena_json(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => break,
            '\\' => match it.next() {
                Some('n') => out.push('\n'), Some('t') => out.push('\t'), Some('r') => {}
                Some('u') => {
                    let hex = |it: &mut std::str::Chars| -> Option<u32> { u32::from_str_radix(&it.by_ref().take(4).collect::<String>(), 16).ok() };
                    let Some(a) = hex(&mut it) else { continue };
                    // Pares sustitutos (emojis): 😀
                    let c = if (0xD800..0xDC00).contains(&a) {
                        let mut p = it.clone();
                        if p.next() == Some('\\') && p.next() == Some('u') {
                            if let Some(b) = hex(&mut p) { it = p; char::from_u32(0x10000 + ((a - 0xD800) << 10) + (b - 0xDC00)) } else { None }
                        } else { None }
                    } else { char::from_u32(a) };
                    if let Some(c) = c { out.push(c); }
                }
                Some(o) => out.push(o),
                None => break,
            },
            c => out.push(c),
        }
    }
    out
}

/// (traducción, idioma detectado) de la respuesta de MyMemory.
pub fn leer(json: &str) -> Option<(String, String)> {
    let campo = |k: &str| json.find(&format!("\"{k}\":\"")).map(|i| cadena_json(&json[i + k.len() + 4..]));
    let t = campo("translatedText")?;
    if t.trim().is_empty() || t.contains("MYMEMORY WARNING") { return None; }
    Some((t, campo("detectedLanguage").unwrap_or_default()))
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Traduce en segundo plano, copia el resultado y lo enseña en la isla.
pub fn en_segundo_plano(texto: String) {
    std::thread::spawn(move || {
        let texto: String = texto.trim().chars().take(MAX).collect();
        let destino = crate::i18n::codigo();
        let r = if crate::sys::demo() { Some(("La reunión se ha trasladado al jueves".to_string(), "en".to_string())) } else {
            crate::net::get(&format!("https://api.mymemory.translated.net/get?q={}&langpair=Autodetect|{destino}", url_encode(&texto)))
                .and_then(|b| leer(&String::from_utf8_lossy(&b)))
        };
        match r {
            Some((t, _)) => {
                crate::deskw::copy_text(&t);
                *NOTA.lock().unwrap() = t.replace('\n', " ");
                crate::live::show(crate::live::Hud::Traduce(true), 6000);
            }
            None => crate::live::show(crate::live::Hud::Traduce(false), 3000),
        }
    });
}

// ---------------------------------------------------------------- definiciones
/// Wikipedia en el idioma de Glassbar (los siete tienen la suya).
pub fn wiki_url(termino: &str) -> String {
    format!("https://{}.wikipedia.org/wiki/{}", crate::i18n::codigo(), url_encode(&termino.trim().replace(' ', "_")))
}

/// El primer párrafo del resumen de Wikipedia (campo «extract»); las páginas de desambiguación no valen.
pub fn leer_resumen(json: &str) -> Option<String> {
    if json.contains("\"type\":\"disambiguation\"") { return None; }
    let i = json.find("\"extract\":\"")?;
    let t = cadena_json(&json[i + 11..]);
    (!t.trim().is_empty()).then(|| t.trim().to_string())
}

/// Busca la definición (solo al pulsar Intro), la copia y la enseña en la isla.
pub fn definir(termino: String) {
    std::thread::spawn(move || {
        let r = if crate::sys::demo() { Some("La fotosíntesis es la conversión de materia inorgánica en materia orgánica gracias a la energía de la luz.".to_string()) } else {
            let url = format!("https://{}.wikipedia.org/api/rest_v1/page/summary/{}", crate::i18n::codigo(), url_encode(&termino.trim().replace(' ', "_")));
            crate::net::get(&url).and_then(|b| leer_resumen(&String::from_utf8_lossy(&b)))
        };
        match r {
            Some(t) => {
                crate::deskw::copy_text(&t);
                *NOTA.lock().unwrap() = t.replace('\n', " ");
                crate::live::show(crate::live::Hud::Traduce(true), 8000);
            }
            None => crate::live::nota("\u{E783}", &crate::i18n::tf("Sin definición de «{}»", &[&termino])),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real: el resumen de una palabra genérica en Wikipedia en español.
    #[test]
    #[ignore]
    fn resumen_real() {
        let b = crate::net::get("https://es.wikipedia.org/api/rest_v1/page/summary/Fotos%C3%ADntesis").expect("red");
        let t = leer_resumen(&String::from_utf8_lossy(&b)).expect("resumen");
        eprintln!("{}", &t.chars().take(90).collect::<String>());
        assert!(t.len() > 40);
    }

    #[test]
    fn resumen() {
        let j = r#"{"type":"standard","title":"Gato","extract":"El gato doméstico (\"Felis catus\") es un mamífero.","lang":"es"}"#;
        assert_eq!(leer_resumen(j).as_deref(), Some("El gato doméstico (\"Felis catus\") es un mamífero."));
        assert!(leer_resumen(r#"{"type":"disambiguation","extract":"Mercurio puede referirse a:"}"#).is_none());
        assert!(leer_resumen("{}").is_none());
    }

    #[test]
    fn respuesta() {
        let j = r#"{"responseData":{"translatedText":"La reunión se ha trasladado al jueves \"ya\" 😀","match":0.85,"detectedLanguage":"en"},"quotaFinished":false}"#;
        let (t, l) = leer(j).unwrap();
        assert_eq!(t, "La reunión se ha trasladado al jueves \"ya\" 😀");
        assert_eq!(l, "en");
        assert!(leer(r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS"}}"#).is_none());
        assert_eq!(url_encode("a b|ñ"), "a%20b%7C%C3%B1");
    }
}
