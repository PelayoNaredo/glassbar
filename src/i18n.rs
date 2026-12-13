//! Idioma de la interfaz. Los textos se escriben en español en el código y `t("…")` devuelve su traducción.
//! Con huecos, `tf("hace {} min", &[&n])`.
//!
//! - Inglés: la tabla de `i18n_tabla.rs` (español → inglés), que va con el código.
//! - El resto (portugués, francés, alemán, chino, japonés): un archivo por idioma en `idiomas/<código>.txt`,
//!   para que los traduzca quien quiera sin tocar Rust. Van dentro del exe; uno con el mismo nombre en
//!   `%APPDATA%\glassbar\idiomas` lo sustituye (para probar una traducción sin compilar). Lo que falte en
//!   el archivo sale en inglés.
//!
//! Formato (como los `.strings` de Apple): `"Calendario" = "Calendário";`, una por línea, con `\"`, `\\`
//! y `\n` dentro de las comillas; `#` o `//` empiezan un comentario; vacío = sin traducir. Las líneas
//! `"@meses"`, `"@meses_cortos"`, `"@dias"`, `"@dias_cortos"` (separados por comas) e `"@iniciales"`
//! (por espacios, desde el lunes) traen los nombres del calendario.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::OnceLock;

/// Los idiomas de los archivos: (código, nombre en su idioma, idioma principal de Windows).
pub const OTROS: [(&str, &str, u16); 5] = [("pt", "Português", 0x16), ("fr", "Français", 0x0C), ("de", "Deutsch", 0x07), ("zh", "中文", 0x04), ("ja", "日本語", 0x11)];
const ARCHIVOS: [&str; 5] = [
    include_str!("../idiomas/pt.txt"), include_str!("../idiomas/fr.txt"), include_str!("../idiomas/de.txt"),
    include_str!("../idiomas/zh.txt"), include_str!("../idiomas/ja.txt"),
];

/// Elección guardada: 0 = automático (el de Windows), 1 = español, 2 = inglés, 3.. = `OTROS[n - 3]`. -1 = sin leer.
static MODE: AtomicI8 = AtomicI8::new(-1);
/// Idioma en uso: 0 = español, 1 = inglés, 2.. = `OTROS[n - 2]`. -1 = sin calcular.
static LANG: AtomicI8 = AtomicI8::new(-1);

fn de_codigo(c: &str) -> Option<i8> {
    match c.trim().to_lowercase().as_str() {
        "es" | "español" | "espanol" => Some(1),
        "en" | "english" | "inglés" | "ingles" => Some(2),
        "auto" | "" => Some(0),
        o => OTROS.iter().position(|x| x.0 == o).map(|i| i as i8 + 3),
    }
}

pub fn mode() -> i8 {
    let v = MODE.load(Ordering::Relaxed);
    if v >= 0 { return v; }
    let m = crate::sys::config_value("idioma").and_then(|c| de_codigo(&c)).unwrap_or(0);
    MODE.store(m, Ordering::Relaxed);
    m
}

/// Idioma en uso (0 = español, 1 = inglés, 2.. = de archivo).
pub fn lang() -> i8 {
    let v = LANG.load(Ordering::Relaxed);
    if v >= 0 { return v; }
    let l = match mode() {
        0 => {
            // Automático: el de Windows si lo hay; si no, inglés
            let p = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF;
            if p == 0x0A { 0 } else { OTROS.iter().position(|x| x.2 == p).map(|i| i as i8 + 2).unwrap_or(1) }
        }
        m => m - 1,
    };
    LANG.store(l, Ordering::Relaxed);
    l
}

/// ¿La interfaz va en otro idioma que el español? (los números, fechas y demás formatos van como en inglés)
pub fn en() -> bool { lang() != 0 }

/// Código del idioma en uso («es», «en», «pt»…).
pub fn codigo() -> &'static str {
    match lang() { 0 => "es", 1 => "en", l => OTROS.get(l as usize - 2).map(|x| x.0).unwrap_or("en") }
}

/// Fija el idioma solo en memoria, sin guardarlo (render fuera de pantalla de los widgets).
pub fn force(en: bool) {
    MODE.store(if en { 2 } else { 1 }, Ordering::Relaxed);
    LANG.store(en as i8, Ordering::Relaxed);
}

/// Como `force`, con cualquier código («es», «en», «pt»…; lo desconocido, español). Para los renders.
pub fn force_codigo(c: &str) {
    let m = de_codigo(c).filter(|m| *m != 0).unwrap_or(1);
    MODE.store(m, Ordering::Relaxed);
    LANG.store(m - 1, Ordering::Relaxed);
}

/// Cambia el idioma (Configuración) y lo guarda en config.ini como `idioma`.
pub fn set_mode(m: i8) {
    MODE.store(m, Ordering::Relaxed);
    LANG.store(-1, Ordering::Relaxed);
    let cfg = crate::sys::config_path();
    let old = std::fs::read_to_string(&cfg).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("idioma")).map(str::to_string).collect();
    let c = match m { 1 => "es", 2 => "en", m if m >= 3 => OTROS.get(m as usize - 3).map(|x| x.0).unwrap_or("auto"), _ => "auto" };
    lines.push(format!("idioma = {c}"));
    let _ = std::fs::create_dir_all(crate::sys::config_dir());
    let _ = std::fs::write(&cfg, lines.join("\n") + "\n");
}

// ---------------------------------------------------------------- archivos de idioma
#[derive(Default)]
pub struct Tabla {
    t: HashMap<String, &'static str>,
    meses: Option<[&'static str; 12]>,
    meses_cortos: Option<[&'static str; 12]>,
    dias: Option<[&'static str; 7]>,
    dias_cortos: Option<[&'static str; 7]>,
    iniciales: Option<[&'static str; 7]>,
    fechas: [Option<&'static str>; 4],
    coma: Option<bool>,
}

/// Lee una cadena entre comillas desde `s` (que empieza en la comilla). Devuelve (texto, resto).
fn cadena(s: &str) -> Option<(String, &str)> {
    let s = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut it = s.char_indices();
    while let Some((i, c)) = it.next() {
        match c {
            '"' => return Some((out, &s[i + 1..])),
            '\\' => match it.next()?.1 { 'n' => out.push('\n'), 't' => out.push('\t'), o => out.push(o) },
            c => out.push(c),
        }
    }
    None
}

/// Pares (clave, valor) de un archivo, en orden; los vacíos también (son «sin traducir»).
pub fn pares(txt: &str) -> Vec<(String, String)> {
    txt.lines().filter_map(|l| {
        let l = l.trim();
        if !l.starts_with('"') { return None; }
        let (k, r) = cadena(l)?;
        let r = r.trim_start().strip_prefix('=')?.trim_start();
        let (v, _) = cadena(r)?;
        Some((k, v))
    }).collect()
}

fn lista<const N: usize>(v: &str, sep: char) -> Option<[&'static str; N]> {
    let p: Vec<&'static str> = v.split(sep).map(|x| &*Box::leak(x.trim().to_string().into_boxed_str())).filter(|x| !x.is_empty()).collect();
    p.try_into().ok()
}

pub fn leer(txt: &str) -> Tabla {
    let mut tb = Tabla::default();
    for (k, v) in pares(txt) {
        if v.is_empty() { continue; }
        match k.as_str() {
            "@meses" => tb.meses = lista(&v, ','),
            "@meses_cortos" => tb.meses_cortos = lista(&v, ','),
            "@dias" => tb.dias = lista(&v, ','),
            "@dias_cortos" => tb.dias_cortos = lista(&v, ','),
            "@iniciales" => tb.iniciales = lista(&v, ' '),
            "@coma_decimal" => tb.coma = Some(matches!(v.trim(), "sí" | "si" | "yes" | "1")),
            k if k.starts_with("@fecha_") => if let Some(i) = PATRONES.iter().position(|p| p.0 == k) { tb.fechas[i] = Some(Box::leak(v.into_boxed_str())); },
            _ => { tb.t.insert(k, Box::leak(v.into_boxed_str())); }
        }
    }
    tb
}

static TABLAS: [OnceLock<Tabla>; 5] = [const { OnceLock::new() }; 5];

/// Tabla del idioma de archivo en uso (None en español o inglés).
fn tabla() -> Option<&'static Tabla> {
    let i = lang().checked_sub(2)? as usize;
    let (codigo, ..) = OTROS.get(i)?;
    Some(TABLAS[i].get_or_init(|| {
        let propio = std::fs::read_to_string(format!("{}\\idiomas\\{codigo}.txt", crate::sys::config_dir())).ok();
        leer(propio.as_deref().unwrap_or(ARCHIVOS[i]))
    }))
}

/// Cuánto está traducido cada idioma de archivo (0..=100), para enseñarlo al elegir.
pub fn cobertura(i: usize) -> u32 {
    let Some(txt) = ARCHIVOS.get(i) else { return 0 };
    let hechos = pares(txt).iter().filter(|(k, v)| !v.is_empty() && !k.starts_with('@')).count();
    let total = crate::i18n_tabla::EN.iter().map(|x| x.0).collect::<std::collections::HashSet<_>>().len();
    (hechos * 100 / total.max(1)).min(100) as u32
}

fn ingles(s: &'static str) -> &'static str { crate::i18n_tabla::EN.iter().find(|(es, _)| *es == s).map(|(_, e)| *e).unwrap_or(s) }

/// Traducción de un texto fijo (si no está, en inglés; y si tampoco, en español).
pub fn t(s: &'static str) -> &'static str {
    match lang() {
        0 => s,
        1 => ingles(s),
        _ => tabla().and_then(|tb| tb.t.get(s).copied()).unwrap_or_else(|| ingles(s)),
    }
}

/// Traducción con huecos `{}` que se rellenan en orden.
pub fn tf(s: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut it = args.iter();
    let mut parts = t(s).split("{}").peekable();
    while let Some(p) = parts.next() {
        out.push_str(p);
        if parts.peek().is_some() { if let Some(a) = it.next() { out.push_str(&a.to_string()); } }
    }
    out
}

/// Nombres de meses y días en el idioma de la interfaz.
pub fn month(i: usize) -> &'static str {
    const ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    const EN_: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    if let Some(m) = tabla().and_then(|t| t.meses) { return m[i % 12]; }
    if en() { EN_[i % 12] } else { ES[i % 12] }
}
pub fn weekday(i: usize) -> &'static str {
    const ES: [&str; 7] = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];
    const EN_: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    if let Some(d) = tabla().and_then(|t| t.dias) { return d[i % 7]; }
    if en() { EN_[i % 7] } else { ES[i % 7] }
}
/// Mes abreviado (0-based): "nov" / "Nov".
pub fn month_short(i: usize) -> &'static str {
    const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    const EN_: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if let Some(m) = tabla().and_then(|t| t.meses_cortos) { return m[i % 12]; }
    if en() { EN_[i % 12] } else { ES[i % 12] }
}
/// Día abreviado (0 = domingo): "Mié" / "Wed".
pub fn weekday_short(i: usize) -> &'static str {
    const ES: [&str; 7] = ["Dom", "Lun", "Mar", "Mié", "Jue", "Vie", "Sáb"];
    const EN_: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if let Some(d) = tabla().and_then(|t| t.dias_cortos) { return d[i % 7]; }
    if en() { EN_[i % 7] } else { ES[i % 7] }
}
/// Iniciales de la semana empezando en lunes: "L M X J V S D" / "M T W T F S S".
pub fn weekday_letters() -> [&'static str; 7] {
    if let Some(d) = tabla().and_then(|t| t.iniciales) { return d; }
    if en() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["L", "M", "X", "J", "V", "S", "D"] }
}
/// Fecha "18 nov" / "Nov 18" (mes 0-based).
pub fn day_month_short(day: u32, m: usize) -> String { fecha(Patron::Corta, "", day, month_short(m), 0) }

/// Formas de fecha. Los huecos: `{dia}` (día de la semana), `{d}` (día del mes), `{mes}`, `{a}` (año).
#[derive(Clone, Copy)]
pub enum Patron {
    /// «miércoles, 18 de noviembre de 2026» (mes largo)
    Larga,
    /// «18 de noviembre» (mes largo)
    DiaMes,
    /// «18 nov» (mes corto)
    Corta,
    /// «18 noviembre 2026» o «18 nov 2026» (el mes que se dé)
    ConAnio,
}
/// (clave del archivo, español, inglés), en el orden de `Patron`.
const PATRONES: [(&str, &str, &str); 4] = [
    ("@fecha_larga", "{dia}, {d} de {mes} de {a}", "{dia}, {mes} {d}, {a}"),
    ("@fecha_dia_mes", "{d} de {mes}", "{mes} {d}"),
    ("@fecha_corta", "{d} {mes}", "{mes} {d}"),
    ("@fecha_con_anio", "{d} {mes} {a}", "{mes} {d}, {a}"),
];

/// Una fecha en el idioma de la interfaz.
pub fn fecha(p: Patron, dia: &str, d: u32, mes: &str, a: i32) -> String {
    let (_, es, en_) = PATRONES[p as usize];
    let pat = tabla().and_then(|t| t.fechas[p as usize]).unwrap_or(if en() { en_ } else { es });
    pat.replace("{dia}", dia).replace("{d}", &d.to_string()).replace("{mes}", mes).replace("{a}", &a.to_string())
}

/// ¿Los decimales van con coma? (español y lo que diga el archivo del idioma; inglés, con punto)
pub fn coma() -> bool {
    match lang() { 0 => true, 1 => false, _ => tabla().and_then(|t| t.coma).unwrap_or(false) }
}

// ---------------------------------------------------------------- plantillas y comprobación
/// Escapa un texto para el archivo.
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n") }

/// El archivo de un idioma al día con la tabla: cada texto con su inglés en un comentario y la
/// traducción que ya tuviera (vacía si no). Lo que ya no existe en el código se descarta.
pub fn plantilla(codigo: &str, nombre: &str, actual: &str) -> String {
    let antes: HashMap<String, String> = pares(actual).into_iter().collect();
    let v = |k: &str| antes.get(k).cloned().unwrap_or_default();
    let mut s = format!(
        "# Glassbar · {nombre} ({codigo})\n#\n# One line per text: \"Spanish original\" = \"your translation\";  The comment above each line is the English.\n\
         # Empty = not translated yet (Glassbar shows the English). Keep every {{}}: they are slots for numbers or names, in the same order.\n\
         # To try it without building: copy this file to %APPDATA%\\glassbar\\idiomas\\{codigo}.txt and pick the language in Settings.\n\
         # After adding texts to the code: cargo test -- --ignored plantillas_de_idiomas (keeps what is translated).\n\n\
         # Calendar: months and days separated by commas (days start on Sunday); initials separated by spaces, starting on Monday\n"
    );
    for k in ["@meses", "@meses_cortos", "@dias", "@dias_cortos", "@iniciales"] { s += &format!("\"{k}\" = \"{}\";\n", esc(&v(k))); }
    s += "\n# Date formats. Slots: {dia} weekday, {d} day of the month, {mes} month, {a} year. Each comment shows the English.\n";
    for (k, _, en_) in PATRONES { s += &format!("# en: {en_}\n\"{k}\" = \"{}\";\n", esc(&v(k))); }
    s += &format!("# Decimal comma (3,5 instead of 3.5): sí or no\n\"@coma_decimal\" = \"{}\";\n", esc(&v("@coma_decimal")));
    s += "\n";
    // (la tabla tiene alguna clave repetida: vale la primera, como en `t`)
    let mut vistos = std::collections::HashSet::new();
    for (es, en) in crate::i18n_tabla::EN {
        if !vistos.insert(*es) { continue; }
        s += &format!("# en: {}\n\"{}\" = \"{}\";\n", esc(en), esc(es), esc(&v(es)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_formato_se_lee_con_espacios_comillas_y_escapes() {
        let p = pares("# comentario\n\" · limpio\" = \" · limpo\";\n\"Di \\\"hola\\\"\" = \"Diga \\\"olá\\\"\"\n\"Vacío\" = \"\";\n// otro\nbasura\n");
        assert_eq!(p, vec![(" · limpio".into(), " · limpo".into()), ("Di \"hola\"".into(), "Diga \"olá\"".into()), ("Vacío".into(), "".into())]);
        let tb = leer("\"@meses\" = \"a, b, c, d, e, f, g, h, i, j, k, l\";\n\"@dias\" = \"1, 2\";\n\"Hoy\" = \"Hoje\";\n\"Ayer\" = \"\";");
        assert_eq!(tb.meses.unwrap()[11], "l");
        assert!(tb.dias.is_none(), "con menos de 7 días no se usa");
        assert_eq!(tb.t.get("Hoy").copied(), Some("Hoje"));
        assert!(!tb.t.contains_key("Ayer"));
    }

    #[test]
    fn la_plantilla_conserva_lo_traducido_y_se_relee_igual() {
        let (es, _) = crate::i18n_tabla::EN[5];
        let previo = format!("\"{}\" = \"XX\";\n\"ya no existe\" = \"YY\";\n\"@iniciales\" = \"S T Q Q S S D\";", esc(es));
        let p = plantilla("pt", "Português", &previo);
        let m: HashMap<String, String> = pares(&p).into_iter().collect();
        assert_eq!(m.get(es).map(String::as_str), Some("XX"));
        assert!(!m.contains_key("ya no existe"));
        assert_eq!(m.get("@iniciales").map(String::as_str), Some("S T Q Q S S D"));
        let unicas: std::collections::HashSet<&str> = crate::i18n_tabla::EN.iter().map(|x| x.0).collect();
        assert_eq!(m.len(), unicas.len() + 10);
    }

    /// Cada archivo de idioma: claves que existen, los mismos huecos `{}` que el original y calendario completo.
    #[test]
    fn los_archivos_de_idioma_son_validos() {
        let claves: std::collections::HashSet<&str> = crate::i18n_tabla::EN.iter().map(|x| x.0).collect();
        for (i, (codigo, ..)) in OTROS.iter().enumerate() {
            let mut vistos = std::collections::HashSet::new();
            for (k, v) in pares(ARCHIVOS[i]) {
                assert!(vistos.insert(k.clone()), "{codigo}: «{k}» repetida");
                if v.is_empty() { continue; }
                if k.starts_with("@fecha_") {
                    assert!(PATRONES.iter().any(|p| p.0 == k), "{codigo}: {k} no existe");
                    assert!(v.contains("{d}") && v.contains("{mes}"), "{codigo}: {k} necesita {{d}} y {{mes}}");
                    continue;
                }
                if k == "@coma_decimal" { assert!(matches!(v.as_str(), "sí" | "si" | "no" | "yes"), "{codigo}: @coma_decimal es sí o no"); continue; }
                if let Some(meta) = k.strip_prefix('@') {
                    let n = if meta == "iniciales" { v.split(' ').filter(|x| !x.is_empty()).count() } else { v.split(',').count() };
                    let quiere = if meta.starts_with("meses") { 12 } else { 7 };
                    assert_eq!(n, quiere, "{codigo}: @{meta} necesita {quiere}");
                    continue;
                }
                assert!(claves.contains(k.as_str()), "{codigo}: «{k}» ya no está en el código (cargo test -- --ignored plantillas_de_idiomas)");
                assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "{codigo}: huecos distintos en «{k}» → «{v}»");
            }
        }
    }

    /// Rehace los archivos de `idiomas/` con los textos de ahora (conserva lo traducido).
    #[test]
    #[ignore]
    fn plantillas_de_idiomas() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/idiomas");
        let _ = std::fs::create_dir_all(dir);
        for (codigo, nombre, _) in OTROS {
            let ruta = format!("{dir}/{codigo}.txt");
            let actual = std::fs::read_to_string(&ruta).unwrap_or_default();
            std::fs::write(&ruta, plantilla(codigo, nombre, &actual)).unwrap();
        }
    }
}
