//! UI language. Texts are written in Spanish in the code and `t("…")` returns the translation.
//! With slots: `tf("ago {} min", &[&n])`.
//!
//! - English: the table in `i18n_tabla.rs` (Spanish -> English).
//! - Others: one file per language in `idiomas/<code>.txt`, embedded in the exe; a file with the same name
//!   in `%APPDATA%\glassbar\idiomas` overrides it. Missing entries fall back to English.
//!
//! Format (like Apple `.strings`): `"Calendario" = "Calendário";`, one per line, with `\"`, `\\` and `\n`;
//! `#` or `//` start a comment; empty = untranslated. `"@meses"`, `"@meses_cortos"`, `"@days"`,
//! `"@dias_cortos"` (comma separated) and `"@iniciales"` (space separated, from Monday) hold calendar names.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI8, Ordering};
use std::sync::OnceLock;

/// File-based languages: (code, native name, Windows primary language id).
pub const OTHERS: [(&str, &str, u16); 5] = [("pt", "Português", 0x16), ("fr", "Français", 0x0C), ("de", "Deutsch", 0x07), ("zh", "中文", 0x04), ("ja", "日本語", 0x11)];
const FILES: [&str; 5] = [
    include_str!("../idiomas/pt.txt"), include_str!("../idiomas/fr.txt"), include_str!("../idiomas/de.txt"),
    include_str!("../idiomas/zh.txt"), include_str!("../idiomas/ja.txt"),
];

/// Saved choice: 0 = auto (Windows), 1 = Spanish, 2 = English, 3.. = `OTHERS[n - 3]`. -1 = not read yet.
static MODE: AtomicI8 = AtomicI8::new(-1);
/// Language in use: 0 = Spanish, 1 = English, 2.. = `OTHERS[n - 2]`. -1 = not computed yet.
static LANG: AtomicI8 = AtomicI8::new(-1);

fn from_code(c: &str) -> Option<i8> {
    match c.trim().to_lowercase().as_str() {
        "es" | "español" | "espanol" => Some(1),
        "en" | "english" | "inglés" | "ingles" => Some(2),
        "auto" | "" => Some(0),
        o => OTHERS.iter().position(|x| x.0 == o).map(|i| i as i8 + 3),
    }
}

pub fn mode() -> i8 {
    let v = MODE.load(Ordering::Relaxed);
    if v >= 0 { return v; }
    let m = crate::sys::config_value("idioma").and_then(|c| from_code(&c)).unwrap_or(0);
    MODE.store(m, Ordering::Relaxed);
    m
}

/// Language in use (0 = Spanish, 1 = English, 2.. = file-based).
pub fn lang() -> i8 {
    let v = LANG.load(Ordering::Relaxed);
    if v >= 0 { return v; }
    let l = match mode() {
        0 => {
            // Auto: Windows' language if available, else English.
            let p = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() } & 0x3FF;
            if p == 0x0A { 0 } else { OTHERS.iter().position(|x| x.2 == p).map(|i| i as i8 + 2).unwrap_or(1) }
        }
        m => m - 1,
    };
    LANG.store(l, Ordering::Relaxed);
    l
}

/// Is the UI in a language other than Spanish? (numbers, dates and formats then follow English)
pub fn en() -> bool { lang() != 0 }

/// Code of the language in use ("es", "en", "pt"…).
pub fn code() -> &'static str {
    match lang() { 0 => "es", 1 => "en", l => OTHERS.get(l as usize - 2).map(|x| x.0).unwrap_or("en") }
}

/// Sets the language in memory only, without saving (offscreen widget renders).
pub fn force(en: bool) {
    MODE.store(if en { 2 } else { 1 }, Ordering::Relaxed);
    LANG.store(en as i8, Ordering::Relaxed);
}

/// Like `force`, with any code (unknown means Spanish). For renders.
pub fn force_code(c: &str) {
    let m = from_code(c).filter(|m| *m != 0).unwrap_or(1);
    MODE.store(m, Ordering::Relaxed);
    LANG.store(m - 1, Ordering::Relaxed);
}

/// Changes the language (Settings) and saves it to config.ini as `idioma`.
pub fn set_mode(m: i8) {
    MODE.store(m, Ordering::Relaxed);
    LANG.store(-1, Ordering::Relaxed);
    let cfg = crate::sys::config_path();
    let old = std::fs::read_to_string(&cfg).unwrap_or_default();
    let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("idioma")).map(str::to_string).collect();
    let c = match m { 1 => "es", 2 => "en", m if m >= 3 => OTHERS.get(m as usize - 3).map(|x| x.0).unwrap_or("auto"), _ => "auto" };
    lines.push(format!("idioma = {c}"));
    let _ = std::fs::create_dir_all(crate::sys::config_dir());
    let _ = std::fs::write(&cfg, lines.join("\n") + "\n");
}

#[derive(Default)]
pub struct Table {
    t: HashMap<String, &'static str>,
    months: Option<[&'static str; 12]>,
    months_short: Option<[&'static str; 12]>,
    days: Option<[&'static str; 7]>,
    days_short: Option<[&'static str; 7]>,
    initials: Option<[&'static str; 7]>,
    dates: [Option<&'static str>; 4],
    comma: Option<bool>,
}

/// Reads a quoted string from `s` (starting at the quote). Returns (text, rest).
fn quoted(s: &str) -> Option<(String, &str)> {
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

/// (key, value) pairs of a file in order, empty ones included (they mean untranslated).
pub fn pairs(txt: &str) -> Vec<(String, String)> {
    txt.lines().filter_map(|l| {
        let l = l.trim();
        if !l.starts_with('"') { return None; }
        let (k, r) = quoted(l)?;
        let r = r.trim_start().strip_prefix('=')?.trim_start();
        let (v, _) = quoted(r)?;
        Some((k, v))
    }).collect()
}

fn list<const N: usize>(v: &str, sep: char) -> Option<[&'static str; N]> {
    let p: Vec<&'static str> = v.split(sep).map(|x| &*Box::leak(x.trim().to_string().into_boxed_str())).filter(|x| !x.is_empty()).collect();
    p.try_into().ok()
}

pub fn parse(txt: &str) -> Table {
    let mut tb = Table::default();
    for (k, v) in pairs(txt) {
        if v.is_empty() { continue; }
        match k.as_str() {
            "@meses" => tb.months = list(&v, ','),
            "@meses_cortos" => tb.months_short = list(&v, ','),
            "@dias" => tb.days = list(&v, ','),
            "@dias_cortos" => tb.days_short = list(&v, ','),
            "@iniciales" => tb.initials = list(&v, ' '),
            "@coma_decimal" => tb.comma = Some(matches!(v.trim(), "sí" | "si" | "yes" | "1")),
            k if k.starts_with("@fecha_") => if let Some(i) = DATE_PATTERNS.iter().position(|p| p.0 == k) { tb.dates[i] = Some(Box::leak(v.into_boxed_str())); },
            _ => { tb.t.insert(k, Box::leak(v.into_boxed_str())); }
        }
    }
    tb
}

static TABLES: [OnceLock<Table>; 5] = [const { OnceLock::new() }; 5];

/// Table of the file-based language in use (None for Spanish or English).
fn table() -> Option<&'static Table> {
    let i = lang().checked_sub(2)? as usize;
    let (code, ..) = OTHERS.get(i)?;
    Some(TABLES[i].get_or_init(|| {
        let own = std::fs::read_to_string(format!("{}\\idiomas\\{code}.txt", crate::sys::config_dir())).ok();
        parse(own.as_deref().unwrap_or(FILES[i]))
    }))
}

/// How much of each file-based language is translated (0..=100), shown when choosing.
pub fn coverage(i: usize) -> u32 {
    let Some(txt) = FILES.get(i) else { return 0 };
    let done = pairs(txt).iter().filter(|(k, v)| !v.is_empty() && !k.starts_with('@')).count();
    let total = crate::i18n_tabla::EN.iter().map(|x| x.0).collect::<std::collections::HashSet<_>>().len();
    (done * 100 / total.max(1)).min(100) as u32
}

fn english(s: &'static str) -> &'static str { crate::i18n_tabla::EN.iter().find(|(es, _)| *es == s).map(|(_, e)| *e).unwrap_or(s) }

/// Translation of a fixed text (falls back to English, then Spanish).
pub fn t(s: &'static str) -> &'static str {
    match lang() {
        0 => s,
        1 => english(s),
        _ => table().and_then(|tb| tb.t.get(s).copied()).unwrap_or_else(|| english(s)),
    }
}

/// Translation with `{}` slots filled in order.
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

pub fn month(i: usize) -> &'static str {
    const ES: [&str; 12] = ["enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre"];
    const EN_: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    if let Some(m) = table().and_then(|t| t.months) { return m[i % 12]; }
    if en() { EN_[i % 12] } else { ES[i % 12] }
}
pub fn weekday(i: usize) -> &'static str {
    const ES: [&str; 7] = ["domingo", "lunes", "martes", "miércoles", "jueves", "viernes", "sábado"];
    const EN_: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    if let Some(d) = table().and_then(|t| t.days) { return d[i % 7]; }
    if en() { EN_[i % 7] } else { ES[i % 7] }
}
/// Short month (0-based): "nov" / "Nov".
pub fn month_short(i: usize) -> &'static str {
    const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    const EN_: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if let Some(m) = table().and_then(|t| t.months_short) { return m[i % 12]; }
    if en() { EN_[i % 12] } else { ES[i % 12] }
}
/// Short weekday (0 = Sunday): "Mié" / "Wed".
pub fn weekday_short(i: usize) -> &'static str {
    const ES: [&str; 7] = ["Dom", "Lun", "Mar", "Mié", "Jue", "Vie", "Sáb"];
    const EN_: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    if let Some(d) = table().and_then(|t| t.days_short) { return d[i % 7]; }
    if en() { EN_[i % 7] } else { ES[i % 7] }
}
/// Weekday initials from Monday: "L M X J V S D" / "M T W T F S S".
pub fn weekday_letters() -> [&'static str; 7] {
    if let Some(d) = table().and_then(|t| t.initials) { return d; }
    if en() { ["M", "T", "W", "T", "F", "S", "S"] } else { ["L", "M", "X", "J", "V", "S", "D"] }
}
/// "18 nov" / "Nov 18" (0-based month).
pub fn day_month_short(day: u32, m: usize) -> String { date(DatePattern::Short, "", day, month_short(m), 0) }

/// Date forms. Slots: `{day}` weekday, `{d}` day of month, `{month}` month, `{a}` year.
#[derive(Clone, Copy)]
pub enum DatePattern {
    /// "miércoles, 18 de noviembre de 2026" (long month)
    Long,
    /// "18 de noviembre" (long month)
    DayMonth,
    /// "18 nov" (short month)
    Short,
    /// "18 noviembre 2026" or "18 nov 2026" (whichever month is given)
    WithYear,
}
/// (file key, Spanish, English), in `DatePattern` order.
const DATE_PATTERNS: [(&str, &str, &str); 4] = [
    ("@fecha_larga", "{dia}, {d} de {mes} de {a}", "{dia}, {mes} {d}, {a}"),
    ("@fecha_dia_mes", "{d} de {mes}", "{mes} {d}"),
    ("@fecha_corta", "{d} {mes}", "{mes} {d}"),
    ("@fecha_con_anio", "{d} {mes} {a}", "{mes} {d}, {a}"),
];

/// A date in the UI language.
pub fn date(p: DatePattern, day_name: &str, d: u32, month_name: &str, year: i32) -> String {
    let (_, es, en_) = DATE_PATTERNS[p as usize];
    let pat = table().and_then(|t| t.dates[p as usize]).unwrap_or(if en() { en_ } else { es });
    pat.replace("{dia}", day_name).replace("{d}", &d.to_string()).replace("{mes}", month_name).replace("{a}", &year.to_string())
}

/// Decimal comma? (Spanish and whatever the language file says; English uses a dot)
pub fn comma() -> bool {
    match lang() { 0 => true, 1 => false, _ => table().and_then(|t| t.comma).unwrap_or(false) }
}

/// Escapes a text for the file.
fn esc(s: &str) -> String { s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n") }

/// A language file synced with the table: each text with its English in a comment and any existing
/// translation (empty otherwise). Keys no longer in the code are dropped.
pub fn template(code: &str, name: &str, current: &str) -> String {
    let before: HashMap<String, String> = pairs(current).into_iter().collect();
    let v = |k: &str| before.get(k).cloned().unwrap_or_default();
    let mut s = format!(
        "# Glassbar · {name} ({code})\n#\n# One line per text: \"Spanish original\" = \"your translation\";  The comment above each line is the English.\n\
         # Empty = not translated yet (Glassbar shows the English). Keep every {{}}: they are slots for numbers or names, in the same order.\n\
         # To try it without building: copy this file to %APPDATA%\\glassbar\\idiomas\\{code}.txt and pick the language in Settings.\n\
         # After adding texts to the code: cargo test -- --ignored plantillas_de_idiomas (keeps what is translated).\n\n\
         # Calendar: months and days separated by commas (days start on Sunday); initials separated by spaces, starting on Monday\n"
    );
    for k in ["@meses", "@meses_cortos", "@dias", "@dias_cortos", "@iniciales"] { s += &format!("\"{k}\" = \"{}\";\n", esc(&v(k))); }
    s += "\n# Date formats. Slots: {dia} weekday, {d} day of the month, {mes} month, {a} year. Each comment shows the English.\n";
    for (k, _, en_) in DATE_PATTERNS { s += &format!("# en: {en_}\n\"{k}\" = \"{}\";\n", esc(&v(k))); }
    s += &format!("# Decimal comma (3,5 instead of 3.5): sí or no\n\"@coma_decimal\" = \"{}\";\n", esc(&v("@coma_decimal")));
    s += "\n";
    // The table has some duplicate keys: the first wins, as in `t`.
    let mut seen = std::collections::HashSet::new();
    for (es, en) in crate::i18n_tabla::EN {
        if !seen.insert(*es) { continue; }
        s += &format!("# en: {}\n\"{}\" = \"{}\";\n", esc(en), esc(es), esc(&v(es)));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_parses_spaces_quotes_and_escapes() {
        let p = pairs("# comentario\n\" · limpio\" = \" · limpo\";\n\"Di \\\"hola\\\"\" = \"Diga \\\"olá\\\"\"\n\"Vacío\" = \"\";\n// otro\nbasura\n");
        assert_eq!(p, vec![(" · limpio".into(), " · limpo".into()), ("Di \"hola\"".into(), "Diga \"olá\"".into()), ("Vacío".into(), "".into())]);
        let tb = parse("\"@meses\" = \"a, b, c, d, e, f, g, h, i, j, k, l\";\n\"@dias\" = \"1, 2\";\n\"Hoy\" = \"Hoje\";\n\"Ayer\" = \"\";");
        assert_eq!(tb.months.unwrap()[11], "l");
        assert!(tb.days.is_none(), "fewer than 7 days is ignored");
        assert_eq!(tb.t.get("Hoy").copied(), Some("Hoje"));
        assert!(!tb.t.contains_key("Ayer"));
    }

    #[test]
    fn template_keeps_translations_and_rereads_equal() {
        let (es, _) = crate::i18n_tabla::EN[5];
        let prev = format!("\"{}\" = \"XX\";\n\"ya no existe\" = \"YY\";\n\"@iniciales\" = \"S T Q Q S S D\";", esc(es));
        let p = template("pt", "Português", &prev);
        let m: HashMap<String, String> = pairs(&p).into_iter().collect();
        assert_eq!(m.get(es).map(String::as_str), Some("XX"));
        assert!(!m.contains_key("ya no existe"));
        assert_eq!(m.get("@iniciales").map(String::as_str), Some("S T Q Q S S D"));
        let unique: std::collections::HashSet<&str> = crate::i18n_tabla::EN.iter().map(|x| x.0).collect();
        assert_eq!(m.len(), unique.len() + 10);
    }

    /// Each language file: existing keys, the same `{}` slots as the original and a full calendar.
    #[test]
    fn language_files_are_valid() {
        let keys: std::collections::HashSet<&str> = crate::i18n_tabla::EN.iter().map(|x| x.0).collect();
        for (i, (code, ..)) in OTHERS.iter().enumerate() {
            let mut seen = std::collections::HashSet::new();
            for (k, v) in pairs(FILES[i]) {
                assert!(seen.insert(k.clone()), "{code}: «{k}» repetida");
                if v.is_empty() { continue; }
                if k.starts_with("@fecha_") {
                    assert!(DATE_PATTERNS.iter().any(|p| p.0 == k), "{code}: {k} no existe");
                    assert!(v.contains("{d}") && v.contains("{mes}"), "{code}: {k} necesita {{d}} y {{mes}}");
                    continue;
                }
                if k == "@coma_decimal" { assert!(matches!(v.as_str(), "sí" | "si" | "no" | "yes"), "{code}: @coma_decimal es sí o no"); continue; }
                if let Some(meta) = k.strip_prefix('@') {
                    let n = if meta == "iniciales" { v.split(' ').filter(|x| !x.is_empty()).count() } else { v.split(',').count() };
                    let want = if meta.starts_with("meses") { 12 } else { 7 };
                    assert_eq!(n, want, "{code}: @{meta} necesita {want}");
                    continue;
                }
                assert!(keys.contains(k.as_str()), "{code}: «{k}» ya no está en el código (cargo test -- --ignored plantillas_de_idiomas)");
                assert_eq!(k.matches("{}").count(), v.matches("{}").count(), "{code}: huecos distintos en «{k}» → «{v}»");
            }
        }
    }

    /// Rebuilds the `idiomas/` files with the current texts, keeping translations.
    /// Name kept: CONTRIBUTING, README and the language files refer to it.
    #[test]
    #[ignore]
    fn language_templates() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/idiomas");
        let _ = std::fs::create_dir_all(dir);
        for (code, name, _) in OTHERS {
            let path = format!("{dir}/{code}.txt");
            let current = std::fs::read_to_string(&path).unwrap_or_default();
            std::fs::write(&path, template(code, name, &current)).unwrap();
        }
    }
}
