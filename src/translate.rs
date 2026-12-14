//! Quick translation of copied (or typed) text into the Glassbar language, via MyMemory (free, no key).
//! Text is only sent when the user presses Enter in the search box, never on copy.

use std::sync::Mutex;

/// Last translation, shown by the island notice.
pub static NOTE: Mutex<String> = Mutex::new(String::new());

/// Max length MyMemory accepts without an account.
pub const MAX: usize = 500;

/// Decodes a JSON string starting right after its opening quote (handles `\n`, `\"`, `\uXXXX`...).
pub fn json_string(s: &str) -> String {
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
                    // Surrogate pairs (emoji)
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

/// (translation, detected language) from a MyMemory response.
pub fn parse(json: &str) -> Option<(String, String)> {
    let field = |k: &str| json.find(&format!("\"{k}\":\"")).map(|i| json_string(&json[i + k.len() + 4..]));
    let t = field("translatedText")?;
    if t.trim().is_empty() || t.contains("MYMEMORY WARNING") { return None; }
    Some((t, field("detectedLanguage").unwrap_or_default()))
}

fn url_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Translates in the background, copies the result and shows it on the island.
pub fn in_background(text: String) {
    std::thread::spawn(move || {
        let text: String = text.trim().chars().take(MAX).collect();
        let target = crate::i18n::code();
        let r = if crate::sys::demo() { Some(("La reunión se ha trasladado al jueves".to_string(), "en".to_string())) } else {
            crate::net::get(&format!("https://api.mymemory.translated.net/get?q={}&langpair=Autodetect|{target}", url_encode(&text)))
                .and_then(|b| parse(&String::from_utf8_lossy(&b)))
        };
        match r {
            Some((t, _)) => {
                crate::deskw::copy_text(&t);
                *NOTE.lock().unwrap() = t.replace('\n', " ");
                crate::live::show(crate::live::Hud::Translate(true), 6000);
            }
            None => crate::live::show(crate::live::Hud::Translate(false), 3000),
        }
    });
}

/// Wikipedia in the Glassbar language (all seven have one).
pub fn wiki_url(term: &str) -> String {
    format!("https://{}.wikipedia.org/wiki/{}", crate::i18n::code(), url_encode(&term.trim().replace(' ', "_")))
}

/// First paragraph of a Wikipedia summary ("extract"); disambiguation pages are rejected.
pub fn parse_summary(json: &str) -> Option<String> {
    if json.contains("\"type\":\"disambiguation\"") { return None; }
    let i = json.find("\"extract\":\"")?;
    let t = json_string(&json[i + 11..]);
    (!t.trim().is_empty()).then(|| t.trim().to_string())
}

/// Looks up a definition (only on Enter), copies it and shows it on the island.
pub fn define(term: String) {
    std::thread::spawn(move || {
        let r = if crate::sys::demo() { Some("La fotosíntesis es la conversión de materia inorgánica en materia orgánica gracias a la energía de la luz.".to_string()) } else {
            let url = format!("https://{}.wikipedia.org/api/rest_v1/page/summary/{}", crate::i18n::code(), url_encode(&term.trim().replace(' ', "_")));
            crate::net::get(&url).and_then(|b| parse_summary(&String::from_utf8_lossy(&b)))
        };
        match r {
            Some(t) => {
                crate::deskw::copy_text(&t);
                *NOTE.lock().unwrap() = t.replace('\n', " ");
                crate::live::show(crate::live::Hud::Translate(true), 8000);
            }
            None => crate::live::note("\u{E783}", &crate::i18n::tf("Sin definición de «{}»", &[&term])),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live: summary of a generic word from Spanish Wikipedia.
    #[test]
    #[ignore]
    fn live_summary() {
        let b = crate::net::get("https://es.wikipedia.org/api/rest_v1/page/summary/Fotos%C3%ADntesis").expect("red");
        let t = parse_summary(&String::from_utf8_lossy(&b)).expect("resumen");
        eprintln!("{}", &t.chars().take(90).collect::<String>());
        assert!(t.len() > 40);
    }

    #[test]
    fn summary() {
        let j = r#"{"type":"standard","title":"Gato","extract":"El gato doméstico (\"Felis catus\") es un mamífero.","lang":"es"}"#;
        assert_eq!(parse_summary(j).as_deref(), Some("El gato doméstico (\"Felis catus\") es un mamífero."));
        assert!(parse_summary(r#"{"type":"disambiguation","extract":"Mercurio puede referirse a:"}"#).is_none());
        assert!(parse_summary("{}").is_none());
    }

    #[test]
    fn response() {
        let j = r#"{"responseData":{"translatedText":"La reunión se ha trasladado al jueves \"ya\" 😀","match":0.85,"detectedLanguage":"en"},"quotaFinished":false}"#;
        let (t, l) = parse(j).unwrap();
        assert_eq!(t, "La reunión se ha trasladado al jueves \"ya\" 😀");
        assert_eq!(l, "en");
        assert!(parse(r#"{"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS"}}"#).is_none());
        assert_eq!(url_encode("a b|ñ"), "a%20b%7C%C3%B1");
    }
}
