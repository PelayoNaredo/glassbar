//! Widget de noticias: titulares de temas de Google Noticias y de feeds RSS/Atom propios. Se configura en
//! la ventana de Configuración (sección Noticias), que lo guarda en widgets.ini:
//! - `noticias_temas = portada,economia,…` y `noticias_region = ES` (país e idioma de Google Noticias)
//! - `noticias_fuentes = url1|url2` (feeds propios) y `noticias_nombres = url Nombre|…` (su nombre)
//! - `noticias_silenciar = palabra, otra` y `noticias_ocultar = Medio|Otro` (filtros)
//! - `noticias_pasar = 0|8|11|20` (segundos por página; 0 = no pasa sola), `noticias_meta = 1|0` (fuente
//!   y hora) y `noticias_por_pagina = 2|3|4` (4 = «Todos»: los que caben en el tamaño del widget, ver `news_grid`)
//! - `noticias_imagenes = 1|0`: fotos de los titulares e iconos de los medios (ver `news_img.rs`, que
//!   explica de dónde salen y por qué los titulares de Google Noticias llevan solo el icono)
//!
//! Un hilo los pide cada 15 min mientras el widget se ve y los guarda en `%APPDATA%\glassbar\noticias_cache.txt`,
//! para arrancar con datos aunque no haya red. Los filtros se aplican al enseñarlos (cambiarlos no pide
//! nada a la red). Los titulares pasan por páginas con un deslizamiento suave; un clic abre la noticia y
//! la deja atenuada como leída (`noticias_leidas.txt`). El mismo titular de varios medios sale una vez,
//! con «+N». Si alguno trae foto, el widget pasa a su diseño con imágenes (`rich_grid`): miniaturas junto
//! a los titulares y, en Grande, Columna y Extragrande, uno destacado con la foto grande.

use super::*;
use desk::{DFonts, Kind};
use deskw::{header, Widget};
use popup::Ui;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64};

pub(crate) const DEFAULT_FEED: &str = "https://news.google.com/rss?hl=es&gl=ES&ceid=ES:es";
const KEY: &str = "noticias_fuentes";
const K_TOPICS: &str = "noticias_temas";
const K_REGION: &str = "noticias_region";
const K_NAMES: &str = "noticias_nombres";
const K_MUTE: &str = "noticias_silenciar";
const K_HIDE: &str = "noticias_ocultar";
const K_TURN: &str = "noticias_pasar";
const K_META: &str = "noticias_meta";
const K_PER_PAGE: &str = "noticias_por_pagina";
const K_IMAGES: &str = "noticias_imagenes";
/// Cada cuánto se piden (s) y, si falló, cada cuánto se reintenta.
const REFRESH: i64 = 15 * 60;
const RETRY: i64 = 2 * 60;
/// Titulares que se guardan (los más recientes de todas las fuentes; los filtros quitan de aquí).
const KEEP: usize = 40;
/// Titulares que se enseñan como mucho (ya filtrados).
const SHOW: usize = 16;
/// Feeds propios como mucho.
pub(crate) const MAX_FEEDS: usize = 8;

const PAD: f32 = 20.0;
const LIST_TOP: f32 = 54.0;
/// «Todos» en «Titulares por página» (los que quepan en el tamaño, `news_grid`); 2 y 3 ponen menos.
pub(crate) const ROWS_MAX: usize = 4;
/// Segundos por página que se ofrecen (0 = no pasa sola).
pub(crate) const TURN_OPTS: [u32; 4] = [0, 8, 11, 20];
const SLIDE_S: f32 = 0.6;

// ================================================================ configuración
/// Temas de Google Noticias: (clave en widgets.ini, rótulo, tema de la URL; None = portada).
pub(crate) const TOPICS: [(&str, &str, Option<&str>); 9] = [
    ("portada", "Portada", None),
    ("nacional", "Nacional", Some("NATION")),
    ("mundo", "Mundo", Some("WORLD")),
    ("economia", "Economía", Some("BUSINESS")),
    ("tecnologia", "Tecnología", Some("TECHNOLOGY")),
    ("ciencia", "Ciencia", Some("SCIENCE")),
    ("salud", "Salud", Some("HEALTH")),
    ("deportes", "Deportes", Some("SPORTS")),
    ("entretenimiento", "Entretenimiento", Some("ENTERTAINMENT")),
];

/// País e idioma: (código, nombre, hl, gl, ceid) de Google Noticias.
pub(crate) const REGIONS: [(&str, &str, &str, &str, &str); 6] = [
    ("ES", "España", "es", "ES", "ES:es"),
    ("MX", "México", "es-419", "MX", "MX:es-419"),
    ("AR", "Argentina", "es-419", "AR", "AR:es-419"),
    ("CO", "Colombia", "es-419", "CO", "CO:es-419"),
    ("US", "EE. UU.", "en-US", "US", "US:en"),
    ("GB", "Reino Unido", "en-GB", "GB", "GB:en"),
];

/// URL del RSS de un tema (None = portada) para un país.
pub(crate) fn topic_url(topic: Option<&str>, region: &str) -> String {
    let r = REGIONS.iter().find(|r| r.0 == region).unwrap_or(&REGIONS[0]);
    let q = format!("hl={}&gl={}&ceid={}", r.2, r.3, r.4);
    match topic {
        None => format!("https://news.google.com/rss?{q}"),
        Some(t) => format!("https://news.google.com/rss/headlines/section/topic/{t}?{q}"),
    }
}

/// Lo que se elige en Configuración → Noticias.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Cfg {
    /// Claves de `TOPICS` marcadas, en el orden de `TOPICS`.
    pub topics: Vec<String>,
    pub region: String,
    /// Feeds propios y el nombre de cada uno (si se sabe).
    pub feeds: Vec<String>,
    pub names: Vec<(String, String)>,
    pub mute: Vec<String>,
    pub hide: Vec<String>,
    /// Segundos por página (0 = no pasa sola).
    pub turn: u32,
    pub meta: bool,
    pub per_page: usize,
    /// Fotos de los titulares e iconos de los medios
    pub images: bool,
}

impl Default for Cfg { fn default() -> Self { cfg_from(|_| None) } }

/// ¿Es una dirección web (lo único que se pide)?
/// Solo direcciones http(s) sin espacios, caracteres de control ni «|» (separador en widgets.ini).
pub(crate) fn is_web_url(s: &str) -> bool {
    (s.starts_with("https://") || s.starts_with("http://"))
        && !s.chars().any(|c| c.is_control() || c.is_whitespace() || c == '|')
        && net::split_url(s).is_some()
}

/// Configuración a partir de widgets.ini. Quien venía de antes (solo `noticias_fuentes`, que por defecto
/// era la portada de Google Noticias) conserva lo que veía.
pub(crate) fn cfg_from(get: impl Fn(&str) -> Option<String>) -> Cfg {
    let list = |k: &str, sep: char| -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for s in get(k).unwrap_or_default().split(sep) {
            let s = s.trim().to_string();
            if !s.is_empty() && !v.iter().any(|x| fold(x) == fold(&s)) { v.push(s); }
        }
        v
    };
    let mut feeds: Vec<String> = list(KEY, '|').into_iter().filter(|u| is_web_url(u)).take(MAX_FEEDS).collect();
    let topics: Vec<String> = match get(K_TOPICS) {
        Some(t) => { let t: Vec<&str> = t.split(',').map(str::trim).collect(); TOPICS.iter().filter(|x| t.contains(&x.0)).map(|x| x.0.to_string()).collect() }
        None => {
            // Antes, la portada de España iba como una fuente más (o era lo de por defecto)
            let had = feeds.iter().any(|u| u == DEFAULT_FEED) || get(KEY).is_none();
            feeds.retain(|u| u != DEFAULT_FEED);
            if had { vec!["portada".into()] } else { Vec::new() }
        }
    };
    let region = get(K_REGION).map(|r| r.trim().to_uppercase()).filter(|r| REGIONS.iter().any(|x| x.0 == r)).unwrap_or_else(|| "ES".into());
    let names = get(K_NAMES).unwrap_or_default().split('|').filter_map(|e| {
        let (u, n) = e.trim().split_once(' ')?;
        Some((u.to_string(), n.trim().to_string()))
    }).collect();
    Cfg {
        topics, region, feeds, names,
        mute: list(K_MUTE, ','),
        hide: list(K_HIDE, '|'),
        turn: get(K_TURN).and_then(|v| v.trim().parse().ok()).filter(|v| TURN_OPTS.contains(v)).unwrap_or(11),
        meta: get(K_META).is_none_or(|v| v.trim() != "0"),
        per_page: get(K_PER_PAGE).and_then(|v| v.trim().parse().ok()).filter(|v| (2..=ROWS_MAX).contains(v)).unwrap_or(ROWS_MAX),
        images: get(K_IMAGES).is_none_or(|v| v.trim() != "0"),
    }
}

/// Pares clave/valor que se guardan en widgets.ini.
pub(crate) fn cfg_pairs(c: &Cfg) -> Vec<(&'static str, String)> {
    let clean = |s: &str, bad: &[char]| s.replace(bad, " ").trim().to_string();
    let names: Vec<String> = c.names.iter().filter(|n| c.feeds.contains(&n.0)).map(|(u, n)| format!("{u} {}", clean(n, &['|', '\n', '\r']))).collect();
    vec![
        (K_TOPICS, c.topics.join(",")),
        (K_REGION, c.region.clone()),
        (KEY, c.feeds.join("|")),
        (K_NAMES, names.join("|")),
        (K_MUTE, c.mute.iter().map(|m| clean(m, &[',', '\n', '\r'])).collect::<Vec<_>>().join(", ")),
        (K_HIDE, c.hide.iter().map(|m| clean(m, &['|', '\n', '\r'])).collect::<Vec<_>>().join("|")),
        (K_TURN, c.turn.to_string()),
        (K_META, if c.meta { "1" } else { "0" }.to_string()),
        (K_PER_PAGE, c.per_page.to_string()),
        (K_IMAGES, if c.images { "1" } else { "0" }.to_string()),
    ]
}

impl Cfg {
    /// Feeds que se piden: los temas marcados (en su país) y los propios. Sin ninguno, la portada.
    pub fn urls(&self) -> Vec<String> {
        let mut v: Vec<String> = TOPICS.iter().filter(|t| self.topics.iter().any(|k| k == t.0)).map(|t| topic_url(t.2, &self.region)).collect();
        v.extend(self.feeds.iter().cloned());
        if v.is_empty() { v.push(topic_url(None, &self.region)); }
        v
    }
    /// ¿Se enseña este titular? (ni palabras silenciadas en el título ni medios ocultos)
    pub fn allows(&self, it: &Item) -> bool {
        !self.mute.iter().any(|m| matches_term(&it.title, m)) && !self.hide.iter().any(|m| matches_term(&it.source, m))
    }
}

/// Texto para comparar: minúsculas y sin tildes ni diéresis («Económía» → «economia»).
pub(crate) fn fold(s: &str) -> String {
    s.chars().flat_map(char::to_lowercase).map(|c| match c {
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' => 'a', 'é' | 'è' | 'ê' | 'ë' => 'e', 'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o', 'ú' | 'ù' | 'û' | 'ü' => 'u', 'ñ' => 'n', 'ç' => 'c', c => c,
    }).collect()
}

/// ¿Sale `term` en `text` empezando palabra? («rey» silencia «Rey» y «reyes», no «Monterrey»), sin
/// distinguir mayúsculas ni tildes. Vale también para frases («copa del rey»).
pub(crate) fn matches_term(text: &str, term: &str) -> bool {
    let (t, w) = (fold(text), fold(term.trim()));
    if w.is_empty() { return false; }
    let mut from = 0;
    while let Some(i) = t[from..].find(&w) {
        let at = from + i;
        if t[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric()) { return true; }
        from = at + t[at..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    false
}

static CFG: Mutex<Option<Cfg>> = Mutex::new(None);
static CFG_VER: AtomicU64 = AtomicU64::new(1);

/// Configuración vigente (leída de widgets.ini la primera vez).
pub(crate) fn cfg() -> Cfg { CFG.lock().unwrap().get_or_insert_with(|| cfg_from(desk::ini_value)).clone() }
pub(crate) fn cfg_ver() -> u64 { CFG_VER.load(Ordering::Relaxed) }

/// Guarda la configuración y la aplica al momento.
pub(crate) fn set_cfg(c: Cfg) {
    for (k, v) in cfg_pairs(&c) { desk::set_ini_value(k, &v); }
    *CFG.lock().unwrap() = Some(c);
    CFG_VER.fetch_add(1, Ordering::Relaxed);
    FORCE.store(true, Ordering::Relaxed);
}

fn reload_cfg() {
    let n = cfg_from(desk::ini_value);
    let mut g = CFG.lock().unwrap();
    if g.as_ref() != Some(&n) { *g = Some(n); CFG_VER.fetch_add(1, Ordering::Relaxed); }
}

/// Medios de los titulares que hay ahora (para ofrecer ocultarlos), sin repetir.
pub(crate) fn current_sources() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for it in SHARED.lock().unwrap().items.iter() {
        if !it.source.is_empty() && !v.iter().any(|s| fold(s) == fold(&it.source)) { v.push(it.source.clone()); }
    }
    v
}

/// Comprueba un feed: (titulares, nombre, URL del feed). Si es una página web que anuncia su feed
/// (`<link rel="alternate" type="application/rss+xml">`), se usa ese. El error, en una frase.
pub(crate) fn check_feed(url: &str) -> Result<(usize, String, String), String> {
    if sys::demo() { return Ok((12, "Feed de ejemplo".into(), url.to_string())); }
    let url = url.trim();
    if !is_web_url(url) { return Err(i18n::t("La dirección tiene que empezar por https://").into()); }
    let body = net::fetch(url).map_err(|e| e.message())?;
    let xml = decode_text(&body);
    let items = parse_feed(&xml);
    if !items.is_empty() { return Ok((items.len(), feed_title(&xml), url.to_string())); }
    if let Some(alt) = discover_feed(&xml, url) {
        let b = net::fetch(&alt).map_err(|e| e.message())?;
        let x = decode_text(&b);
        let items = parse_feed(&x);
        if !items.is_empty() { return Ok((items.len(), feed_title(&x), alt)); }
    }
    let lower = xml.to_ascii_lowercase();
    Err(if lower.contains("<rss") || lower.contains("<feed") { i18n::t("El feed no tiene titulares") } else { i18n::t("No es un feed RSS ni Atom") }.into())
}

/// Feed que anuncia una página HTML (absoluto o relativo a su servidor).
pub(crate) fn discover_feed(html: &str, base: &str) -> Option<String> {
    let mut rest = html;
    while let Some((at, _)) = find_open(rest, "link") {
        let gt = rest[at..].find('>').map(|g| at + g).unwrap_or(rest.len());
        let tag = &rest[at..gt];
        let ty = attr(tag, "type").unwrap_or_default().to_ascii_lowercase();
        if attr(tag, "rel").is_some_and(|r| r.to_ascii_lowercase().contains("alternate")) && (ty.contains("rss") || ty.contains("atom")) {
            let h = attr(tag, "href")?;
            if is_web_url(&h) { return Some(h); }
            let (sec, host, port, _) = net::split_url(base)?;
            let origin = format!("{}://{host}{}", if sec { "https" } else { "http" }, if port == 443 || port == 80 { String::new() } else { format!(":{port}") });
            if let Some(p) = h.strip_prefix("//") { return Some(format!("{}://{p}", if sec { "https" } else { "http" })); }
            if h.starts_with('/') { return Some(origin + &h); }
            let dir = base.rsplit_once('/').map(|(d, _)| d).filter(|d| d.len() > origin.len()).unwrap_or(&origin);
            return Some(format!("{dir}/{h}"));
        }
        rest = &rest[gt.min(rest.len())..];
        if rest.is_empty() { break; }
    }
    None
}

/// Nombre del feed (el título del canal).
pub(crate) fn feed_title(xml: &str) -> String {
    let atom = find_open(xml, "feed").is_some() && find_open(xml, "item").is_none();
    let first = if atom { find_open(xml, "entry") } else { find_open(xml, "item") }.map(|p| p.0).unwrap_or(xml.len());
    text_of(&xml[..first], "title").unwrap_or_default()
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Item {
    pub title: String, pub source: String, pub link: String, pub ts: i64,
    /// Foto que trae el feed (URL; vacía si no trae)
    pub img: String,
    /// Servidor del medio (para su icono): el `<source url>` de Google Noticias o el del enlace
    pub site: String,
    /// Otros medios que dan el mismo titular
    pub also: Vec<String>,
}

impl Item {
    /// Imagen del titular que se pide: la del feed o, en los feeds propios, la de la página de la noticia.
    pub fn photo(&self) -> Option<news_img::Want> {
        if let Some(n) = self.img.strip_prefix("demo:") { return n.parse().ok().map(news_img::Want::Demo); }
        if !self.img.is_empty() { return Some(news_img::Want::Photo(self.img.clone())); }
        if self.link.starts_with("https://") && !self.link.starts_with("https://news.google.com/") { return Some(news_img::Want::Page(self.link.clone())); }
        None
    }
    /// ¿Se sabe ya que tiene foto? (la del feed, o la de su página si ya se miró otra vez)
    pub fn has_photo(&self) -> bool {
        match self.photo() { Some(news_img::Want::Page(l)) => news_img::page_known(&l), Some(_) => true, None => false }
    }
    /// Icono del medio.
    pub fn icon(&self) -> Option<news_img::Want> {
        if let Some(n) = self.site.strip_prefix("demo:") { return n.parse().ok().map(news_img::Want::DemoIcon); }
        (!self.site.is_empty()).then(|| news_img::Want::Icon(self.site.clone()))
    }
}

/// Servidor de una URL web («https://www.abc.es/x» → «www.abc.es»).
pub(crate) fn host_of(url: &str) -> Option<String> {
    is_web_url(url).then(|| net::split_url(url).map(|p| p.1.to_ascii_lowercase())).flatten()
}

/// Foto de un titular según su bloque del feed (URL, o vacía si no trae): `media:content` (la más
/// ancha) o `media:thumbnail`, un `enclosure` de imagen (también el de Atom) o la primera `<img>` de
/// su texto que no sea un píxel espía.
pub(crate) fn item_image(b: &str) -> String {
    let fix = |u: &str| -> Option<String> {
        let u = u.trim();
        let u = if let Some(r) = u.strip_prefix("//") { format!("https://{r}") } else { u.to_string() };
        is_web_url(&u).then_some(u)
    };
    let width = |t: &str| attr(t, "width").and_then(|w| w.trim().parse::<u32>().ok());
    // media:content de imagen (sin ancho cuenta como grande) y media:thumbnail
    for (name, def) in [("media:content", 2000u32), ("media:thumbnail", 0)] {
        let mut best: Option<(u32, String)> = None;
        for t in tags(b, name) {
            let medium = attr(t, "medium").unwrap_or_default().to_ascii_lowercase();
            let ty = attr(t, "type").unwrap_or_default().to_ascii_lowercase();
            if (!medium.is_empty() && medium != "image") || (!ty.is_empty() && !ty.starts_with("image/")) { continue; }
            let Some(u) = attr(t, "url").and_then(|u| fix(&u)) else { continue };
            let w = width(t).unwrap_or(def);
            if best.as_ref().is_none_or(|x| w > x.0) { best = Some((w, u)); }
        }
        if let Some(b) = best { return b.1; }
    }
    for t in tags(b, "enclosure") {
        if attr(t, "type").unwrap_or_default().to_ascii_lowercase().starts_with("image/") { if let Some(u) = attr(t, "url").and_then(|u| fix(&u)) { return u; } }
    }
    for t in tags(b, "link") {
        if attr(t, "rel").as_deref() == Some("enclosure") && attr(t, "type").unwrap_or_default().starts_with("image/") {
            if let Some(u) = attr(t, "href").and_then(|u| fix(&u)) { return u; }
        }
    }
    // La primera <img> de la descripción o del contenido (escapada o en CDATA)
    for name in ["description", "content:encoded", "content", "summary"] {
        let Some((_, Some(inner))) = element(b, name) else { continue };
        let inner = inner.trim();
        let html = match inner.strip_prefix("<![CDATA[") { Some(r) => r.split("]]>").next().unwrap_or("").to_string(), None => unescape(inner) };
        for t in tags(&html, "img") {
            let Some(u) = attr(t, "src").and_then(|u| fix(&u)) else { continue };
            if width(t).is_some_and(|w| w <= 2) || attr(t, "height").and_then(|h| h.trim().parse::<u32>().ok()).is_some_and(|h| h <= 2) || is_tracker(&u) { continue; }
            return u;
        }
    }
    String::new()
}

/// ¿Es un píxel espía o un contador (no una foto)?
pub(crate) fn is_tracker(u: &str) -> bool {
    let l = u.to_ascii_lowercase();
    let path = l.split(['?', '#']).next().unwrap_or("");
    path.ends_with(".gif") || ["feedburner", "imrworldwide", "doubleclick", "pixel", "tracking", "/stats", "stats.", "beacon", "/b/ss/", "count.", "analytics"].iter().any(|k| l.contains(k))
}

/// Nombre corto del medio: sin el lema que algunos feeds ponen en el título del canal («EL PAÍS: el
/// periódico global» → «EL PAÍS», «EFE - Agencia de noticias» → «EFE»). Los cortos se quedan como están.
pub(crate) fn short_source(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() <= 18 { return s.to_string(); }
    for sep in [": ", " - ", " | ", " — ", " – ", " · "] {
        if let Some((a, _)) = s.split_once(sep) { if a.trim().chars().count() >= 2 { return a.trim().to_string(); } }
    }
    s.to_string()
}

/// Título limpio: Google Noticias corta algunos con «, ...» o « ...» al final; queda «…».
pub(crate) fn clean_title(t: &str) -> String {
    let t = t.trim();
    for suf in [", ...", " ...", "...", ", …", " …"] {
        if let Some(r) = t.strip_suffix(suf) { return format!("{}…", r.trim_end_matches([',', ' ', ':', ';'])); }
    }
    t.to_string()
}

// ================================================================ utilidades comunes (también de la bolsa)
pub(crate) fn now() -> i64 { deskdata::now_unix() as i64 }


/// «ahora», «hace 12 min», «hace 3 h», «ayer», «hace 4 días».
pub(crate) fn fmt_ago(secs: i64) -> String {
    let d = secs.max(0);
    match d {
        0..=59 => i18n::t("ahora").into(),
        60..=3599 => i18n::tf("hace {} min", &[&(d / 60)]),
        3600..=86399 => i18n::tf("hace {} h", &[&(d / 3600)]),
        86400..=172799 => i18n::t("ayer").into(),
        _ => i18n::tf("hace {} días", &[&(d / 86400)]),
    }
}

/// Desfase de la hora local respecto a UTC en segundos (el de ahora, con el horario de verano que toque).
pub(crate) fn local_offset() -> i64 {
    use windows::Win32::System::SystemInformation::GetSystemTime;
    unsafe {
        let (l, u) = (GetLocalTime(), GetSystemTime());
        let f = |s: SYSTEMTIME| unix_of(s.wYear as i32, s.wMonth as u32, s.wDay as u32, s.wHour as u32, s.wMinute as u32, s.wSecond as u32).unwrap_or(0);
        ((f(l) - f(u)) as f64 / 900.0).round() as i64 * 900
    }
}

/// Cuándo se publicó, para enseñarlo: «ahora», «hace 12 min», «hace 3 h» (en las últimas 24 h); luego
/// por días de calendario (en hora local, `off`): «ayer», «hace 3 días» y, pasada una semana, la fecha
/// («12 nov»). Lo que llega del futuro (un feed con la zona mal puesta) hasta 15 min es «ahora»; más
/// allá no se sabe, y no se dice nada.
pub(crate) fn fmt_when(now: i64, ts: i64, off: i64) -> String {
    if ts <= 0 { return String::new(); }
    let d = now - ts;
    if d < -15 * 60 { return String::new(); }
    if d < 86400 { return fmt_ago(d); }
    let day = |t: i64| (t + off).div_euclid(86400);
    let dd = day(now) - day(ts);
    if dd <= 1 { return i18n::t("ayer").into(); }
    if dd < 7 { return i18n::tf("hace {} días", &[&dd]); }
    let (_, m, dm) = deskw3::civil_from_days(day(ts));
    i18n::day_month_short(dm, m as usize - 1)
}

/// Forma corta para sitios estrechos: «hace 4 min» → «4 min» («4 min ago» → «4 min»).
pub(crate) fn short_when(s: &str) -> String {
    let s = s.strip_prefix("hace ").unwrap_or(s);
    s.strip_suffix(" ago").unwrap_or(s).to_string()
}

/// Texto recortado con «…» para que quepa en `maxw`.
pub(crate) fn fit(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String {
    if ui.p.width(f, s) <= maxw { return s.to_string(); }
    let mut cs: Vec<char> = s.chars().collect();
    while !cs.is_empty() {
        cs.pop();
        let t = cs.iter().collect::<String>().trim_end().to_string() + "…";
        if ui.p.width(f, &t) <= maxw { return t; }
    }
    "…".into()
}

/// Avance suave hacia `target`. true mientras se mueve.
pub(crate) fn approach(x: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    if (target - *x).abs() < 0.002 { *x = target; return false; }
    *x += (target - *x) * (1.0 - (-dt / tau).exp());
    true
}

pub(crate) fn ez(t: f32, delay: f32, dur: f32) -> f32 { popup::ease_out(((t - delay) / dur).clamp(0.0, 1.0)) }

/// Más páginas que esto y los puntos pasan a «n / total».
const MAX_DOTS: usize = 7;

/// Puntos de página (el de ahora es una píldora que se desliza). Zonas `10 + i`.
pub(crate) fn page_dots(ui: &mut Ui, n: usize, dot: f32, cx: f32, cy: f32) { page_dots_on(ui, n, dot, cx, cy, false); }

/// Como `page_dots`; con `light`, en blanco (sobre una foto, sea cual sea la tinta).
pub(crate) fn page_dots_on(ui: &mut Ui, n: usize, dot: f32, cx: f32, cy: f32, light: bool) {
    if n < 2 { return; }
    let wa = |ui: &Ui, a: f32| if light { ui.brush(rgba(1.0, 1.0, 1.0, a)) } else { ui.wa(a) };
    // Muchas páginas (Noticias en Pequeño llegaba a 12 puntos): «3 / 12»; pulsar a la izquierda o a la
    // derecha del número pasa a la anterior o a la siguiente
    if n > MAX_DOTS {
        let cur = (dot.round() as usize).min(n - 1);
        let s = format!("{} / {}", cur + 1, n);
        let tw = ui.p.width(&ui.f.small, &s);
        let b = if light { wa(ui, 0.7) } else { ui.faint.clone() };
        ui.text_c(&ui.f.small, &s, cx, cy - 8.0, 16.0, &b);
        ui.hit(rect(cx - tw / 2.0 - 22.0, cy - 9.0, cx, cy + 9.0), 10 + ((cur + n - 1) % n) as u32);
        ui.hit(rect(cx, cy - 9.0, cx + tw / 2.0 + 22.0, cy + 9.0), 10 + ((cur + 1) % n) as u32);
        return;
    }
    let gap = 12.0;
    let x_of = |i: f32| cx - (n as f32 - 1.0) * gap / 2.0 + i * gap;
    unsafe {
        for i in 0..n {
            let id = 10 + i as u32;
            let x = x_of(i as f32);
            ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: cy }, radiusX: 2.6, radiusY: 2.6 }, &wa(ui, 0.28 + 0.3 * ui.heat(id)));
            ui.hit(rect(x - gap / 2.0, cy - 9.0, x + gap / 2.0, cy + 9.0), id);
        }
        let px = x_of(dot);
        ui.rt.FillRoundedRectangle(&rrect(rect(px - 6.5, cy - 2.6, px + 6.5, cy + 2.6), 2.6), &wa(ui, 0.9));
    }
}

// ================================================================ fechas
/// Segundos desde 1970 de una fecha y hora en UTC.
fn unix_of(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> Option<i64> {
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 60 { return None; }
    Some(deskw3::days_from_civil(y, mo, d) * 86400 + (h * 3600 + mi * 60 + s) as i64)
}

/// Desfase de zona («+0100», «-05:00», «GMT», «Z», «EST»…) en segundos.
fn zone_secs(z: &str) -> Option<i64> {
    let z = z.trim();
    match z.to_ascii_uppercase().as_str() {
        "" | "GMT" | "UT" | "UTC" | "Z" => return Some(0),
        "EST" => return Some(-5 * 3600), "EDT" => return Some(-4 * 3600),
        "CST" => return Some(-6 * 3600), "CDT" => return Some(-5 * 3600),
        "MST" => return Some(-7 * 3600), "MDT" => return Some(-6 * 3600),
        "PST" => return Some(-8 * 3600), "PDT" => return Some(-7 * 3600),
        "CET" => return Some(3600), "CEST" => return Some(7200),
        _ => {}
    }
    let sign = match z.as_bytes().first()? { b'+' => 1, b'-' => -1, _ => return None };
    let digits: String = z[1..].chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() != 4 { return None; }
    let (h, m): (i64, i64) = (digits[..2].parse().ok()?, digits[2..].parse().ok()?);
    Some(sign * (h * 3600 + m * 60))
}

/// Fecha de RSS (RFC 822): «Sun, 22 Nov 2026 04:00:06 GMT», «22 Nov 26 10:00 +0100».
pub(crate) fn parse_rfc822(s: &str) -> Option<i64> {
    let s = s.trim();
    let s = s.split_once(',').map(|(_, r)| r).unwrap_or(s);
    let mut it = s.split_whitespace();
    let d: u32 = it.next()?.parse().ok()?;
    let mon = it.next()?.to_ascii_lowercase();
    const EN: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    const ES: [&str; 12] = ["ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic"];
    let m3: String = mon.chars().take(3).collect();
    let mo = EN.iter().position(|m| *m == m3).or_else(|| ES.iter().position(|m| *m == m3))? as u32 + 1;
    let y: i32 = it.next()?.parse().ok()?;
    let y = if y < 100 { y + if y < 70 { 2000 } else { 1900 } } else { y };
    let hms: Vec<u32> = it.next()?.split(':').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    let (h, mi, sec) = match hms.as_slice() { [h, m] => (*h, *m, 0), [h, m, s] => (*h, *m, *s), _ => return None };
    let off = zone_secs(it.next().unwrap_or(""))?;
    Some(unix_of(y, mo, d, h, mi, sec)? - off)
}

/// Fecha de Atom (ISO 8601): «2026-11-22T10:00:00Z», «2026-11-22T10:00:00.5+01:00».
pub(crate) fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 || !s.is_char_boundary(19) { return None; }
    let (dt, zone) = s.split_at(19);
    let b = dt.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || !(b[10] == b'T' || b[10] == b' ') || b[13] != b':' || b[16] != b':' { return None; }
    let n = |a: usize, z: usize| dt[a..z].parse::<u32>().ok();
    let zone = zone.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let off = zone_secs(zone)?;
    Some(unix_of(n(0, 4)? as i32, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?)? - off)
}

// ================================================================ XML mínimo (lo justo para RSS y Atom)
/// Entidades de XML y HTML más comunes (`&amp;`, `&#39;`, `&#x27;`, `&nbsp;`…).
pub(crate) fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        rest = &rest[i..];
        // Las entidades son cortas: el «;» se busca en los primeros 12 bytes, cortando en un límite de
        // carácter (el texto viene de fuera: «&ñ…» o un emoji no pueden partir un carácter por la mitad)
        let mut lim = rest.len().min(12);
        while !rest.is_char_boundary(lim) { lim -= 1; }
        let end = rest[..lim].find(';');
        let rep = end.and_then(|e| {
            let name = &rest[1..e];
            let c = match name {
                "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''), "nbsp" => Some(' '),
                _ if name.starts_with("#x") || name.starts_with("#X") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
                _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            }?;
            Some((c, e + 1))
        });
        match rep {
            Some((c, n)) => { o.push(c); rest = &rest[n..]; }
            None => { o.push('&'); rest = &rest[1..]; }
        }
    }
    o.push_str(rest);
    o
}

/// Quita etiquetas (`<b>…</b>`) y junta los espacios.
fn strip_tags(s: &str) -> String {
    let mut o = String::new();
    let mut inside = false;
    for c in s.chars() {
        match c { '<' => inside = true, '>' if inside => { inside = false; o.push(' '); } _ if !inside => o.push(c), _ => {} }
    }
    o.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Posición de `<name` como etiqueta completa (no `<namefoo`).
fn find_open(s: &str, name: &str) -> Option<(usize, usize)> {
    let pat = format!("<{name}");
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat) {
        let at = from + i;
        let after = at + pat.len();
        match s[after..].chars().next() {
            Some(c) if c == '>' || c == '/' || c.is_whitespace() => return Some((at, after)),
            _ => from = after,
        }
    }
    None
}

/// Atributo de la etiqueta `tag` (texto entre `<` y `>`). El nombre, sin distinguir mayúsculas
/// («Href», «CONTENT»: hay portadas así).
pub(crate) fn attr(tag: &str, name: &str) -> Option<String> {
    // (pasar a minúsculas solo letras ASCII no cambia las posiciones de los bytes)
    let low = tag.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    for q in ['"', '\''] {
        let pat = format!("{name}={q}");
        let mut from = 0;
        while let Some(i) = low[from..].find(&pat) {
            let at = from + i;
            // Que sea el atributo entero (no `xhref=`)
            if at == 0 || tag[..at].ends_with(char::is_whitespace) {
                let v = &tag[at + pat.len()..];
                return Some(unescape(&v[..v.find(q)?]));
            }
            from = at + pat.len();
        }
    }
    None
}

/// Etiquetas `<name …>` de `s` (el texto de cada una, de `<` a `>`), sin distinguir mayúsculas.
pub(crate) fn tags<'a>(s: &'a str, name: &str) -> Vec<&'a str> {
    let low = s.to_ascii_lowercase();
    let pat = format!("<{}", name.to_ascii_lowercase());
    let mut v = Vec::new();
    let mut from = 0;
    while let Some(i) = low[from..].find(&pat) {
        let at = from + i;
        let after = at + pat.len();
        let ok = low[after..].chars().next().is_some_and(|c| c == '>' || c == '/' || c.is_whitespace());
        let end = low[after..].find('>').map(|g| after + g).unwrap_or(s.len());
        if ok { v.push(&s[at..end]); }
        from = end.max(after);
        if from >= s.len() { break; }
    }
    v
}

/// Etiqueta `name` dentro de `s`: (atributos, contenido o None si se cierra sola).
fn element<'a>(s: &'a str, name: &str) -> Option<(&'a str, Option<&'a str>)> {
    let (at, after) = find_open(s, name)?;
    let gt = after + s[after..].find('>')?;
    let tag = &s[at + 1..gt];
    if tag.ends_with('/') { return Some((tag, None)); }
    let close = format!("</{name}>");
    let end = gt + 1 + s[gt + 1..].find(&close)?;
    Some((tag, Some(&s[gt + 1..end])))
}

/// Texto de un elemento: CDATA, entidades y etiquetas fuera, espacios juntados.
fn text_of(s: &str, name: &str) -> Option<String> {
    let (_, inner) = element(s, name)?;
    let inner = inner?.trim();
    let raw = match inner.strip_prefix("<![CDATA[") { Some(r) => r.split("]]>").next().unwrap_or("").to_string(), None => unescape(inner) };
    let t = strip_tags(&raw);
    (!t.is_empty()).then_some(t)
}

/// Bloques `<item>…</item>` (RSS) o `<entry>…</entry>` (Atom).
fn blocks<'a>(s: &'a str, name: &str) -> Vec<&'a str> {
    let mut v = Vec::new();
    let close = format!("</{name}>");
    let mut rest = s;
    while let Some((at, _)) = find_open(rest, name) {
        let Some(e) = rest[at..].find(&close) else { break };
        v.push(&rest[at..at + e]);
        rest = &rest[at + e + close.len()..];
    }
    v
}

/// Bytes del feed → texto (UTF-8 o, si el feed lo declara, Latin-1 / Windows-1252).
pub(crate) fn decode_text(b: &[u8]) -> String {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    if let Ok(s) = std::str::from_utf8(b) { return s.to_string(); }
    let head = String::from_utf8_lossy(&b[..b.len().min(200)]).to_ascii_lowercase();
    if head.contains("iso-8859-1") || head.contains("windows-1252") || head.contains("latin1") { return b.iter().map(|&c| c as char).collect(); }
    String::from_utf8_lossy(b).into_owned()
}

/// Titulares de un feed RSS 2.0 o Atom, en el orden del feed.
pub(crate) fn parse_feed(xml: &str) -> Vec<Item> {
    let atom = find_open(xml, "feed").is_some() && find_open(xml, "item").is_none();
    let first = if atom { find_open(xml, "entry") } else { find_open(xml, "item") }.map(|p| p.0).unwrap_or(xml.len());
    // Nombre de la fuente: el título del canal (lo que hay antes del primer titular)
    let channel = text_of(&xml[..first], "title").unwrap_or_default();
    let mut out = Vec::new();
    for b in blocks(xml, if atom { "entry" } else { "item" }) {
        let Some(mut title) = text_of(b, "title") else { continue };
        let link = if atom {
            // Atom: <link href="…"/>, mejor el «alternate» (o el que no dice rel)
            let mut best = None;
            let mut rest = b;
            while let Some((at, _)) = find_open(rest, "link") {
                let gt = rest[at..].find('>').map(|g| at + g).unwrap_or(rest.len());
                let tag = &rest[at..gt];
                if let Some(h) = attr(tag, "href") {
                    let rel = attr(tag, "rel");
                    if rel.as_deref().is_none_or(|r| r == "alternate") { best = Some(h); break; }
                    best.get_or_insert(h);
                }
                rest = &rest[gt.min(rest.len())..];
            }
            best.unwrap_or_default()
        } else {
            text_of(b, "link").or_else(|| text_of(b, "guid").filter(|g| g.starts_with("http"))).unwrap_or_default()
        };
        let source = text_of(b, "source").unwrap_or_else(|| channel.clone());
        // Google News pone la fuente al final del título («… - ABC»)
        if !source.is_empty() {
            if let Some(t) = title.strip_suffix(&format!(" - {source}")) { title = t.trim_end().to_string(); }
        }
        let title = clean_title(&title);
        let source = short_source(&source);
        let ts = ["pubDate", "dc:date", "published", "updated"].iter().find_map(|k| {
            let v = text_of(b, k)?;
            parse_rfc822(&v).or_else(|| parse_iso8601(&v))
        }).unwrap_or(0);
        let link = link.trim().to_string();
        // El medio: el de <source url> (Google Noticias) o el del propio enlace
        let site = tags(b, "source").first().and_then(|t| attr(t, "url")).and_then(|u| host_of(&u))
            .or_else(|| host_of(&link).filter(|h| h != "news.google.com")).unwrap_or_default();
        out.push(Item { title, source, link, ts, img: item_image(b), site, also: Vec::new() });
    }
    out
}

/// Palabras con peso de un titular (sin tildes, de 4 letras o más) para comparar historias.
fn story_words(t: &str) -> Vec<String> {
    let mut v: Vec<String> = fold(t).split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() >= 4).map(str::to_string).collect();
    v.sort();
    v.dedup();
    v
}

/// ¿Cuentan lo mismo? Iguales sin tildes ni signos, o con casi todas las palabras con peso en común.
pub(crate) fn same_story(a: &str, b: &str) -> bool {
    let (wa, wb) = (story_words(a), story_words(b));
    if wa.len() < 4 || wb.len() < 4 {
        let norm = |s: &str| fold(s).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        return norm(a) == norm(b);
    }
    let common = wa.iter().filter(|w| wb.contains(w)).count();
    let union = wa.len() + wb.len() - common;
    common * 10 >= union * 7
}

/// Junta los titulares de varias fuentes, los más recientes primero. El mismo titular de varios medios
/// sale una vez (con los demás medios en `also`, y la foto del que la tenga).
pub(crate) fn merge(lists: Vec<Vec<Item>>, keep: usize) -> Vec<Item> {
    let mut all: Vec<Item> = Vec::new();
    for l in lists {
        for it in l.into_iter().take(30) {
            match all.iter_mut().find(|a| same_story(&a.title, &it.title)) {
                Some(a) => {
                    if !it.source.is_empty() && fold(&it.source) != fold(&a.source) && !a.also.iter().any(|s| fold(s) == fold(&it.source)) { a.also.push(it.source.clone()); }
                    if a.img.is_empty() && !it.img.is_empty() { a.img = it.img.clone(); }
                    a.ts = a.ts.max(it.ts);
                }
                None => all.push(it),
            }
        }
    }
    // Los que no traen fecha, al final (en el orden en que llegaron)
    all.sort_by_key(|i| if i.ts > 0 { -i.ts } else { i64::MAX });
    all.truncate(keep);
    all
}

/// Abre la Configuración en la sección de las noticias (clic derecho en la cabecera del widget).
pub(crate) fn edit_sources() { settings::open_at_news(); }

// ================================================================ caché en disco
fn cache_path() -> String { sys::config_dir() + "\\noticias_cache.txt" }

fn clean(s: &str) -> String { s.replace(['\t', '\r', '\n'], " ") }

/// Formato: «v2\t<pedido>\t<fuentes>» y una línea por titular «ts\tfuente\ttítulo\tenlace\tfoto\tmedio\totros
/// medios (separados por |)». Las de v1 (sin los tres últimos) también se leen.
pub(crate) fn cache_to_text(fetched: i64, srcs: &str, items: &[Item]) -> String {
    let mut s = format!("v2\t{fetched}\t{}\n", clean(srcs));
    for i in items {
        let also: Vec<String> = i.also.iter().map(|a| clean(a).replace('|', " ")).collect();
        s += &format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", i.ts, clean(&i.source), clean(&i.title), clean(&i.link), clean(&i.img), clean(&i.site), also.join("|"));
    }
    s
}

pub(crate) fn cache_from_text(s: &str) -> Option<(i64, String, Vec<Item>)> {
    let mut lines = s.lines();
    let mut h = lines.next()?.split('\t');
    let v = h.next()?;
    if v != "v1" && v != "v2" { return None; }
    let fetched = h.next()?.parse().ok()?;
    let srcs = h.next().unwrap_or("").to_string();
    let items = lines.filter_map(|l| {
        let p: Vec<&str> = l.split('\t').collect();
        if (p.len() != 4 && p.len() != 7) || p[2].is_empty() { return None; }
        let g = |i: usize| p.get(i).map(|s| s.to_string()).unwrap_or_default();
        Some(Item {
            ts: p[0].parse().unwrap_or(0), source: p[1].into(), title: p[2].into(), link: p[3].into(),
            img: g(4).trim().to_string(), site: g(5),
            also: g(6).split('|').filter(|s| !s.is_empty()).map(str::to_string).collect(),
        })
    }).collect();
    Some((fetched, srcs, items))
}

// ================================================================ leídas
/// Noticias abiertas (enlace → cuándo), para enseñarlas atenuadas. En `noticias_leidas.txt`; se olvidan a
/// las dos semanas y se guardan 400 como mucho. En el modo demo, solo en memoria.
static READ: Mutex<Option<HashMap<String, i64>>> = Mutex::new(None);
const READ_KEEP: i64 = 14 * 86400;
const READ_MAX: usize = 400;

fn read_path() -> String { sys::config_dir() + "\\noticias_leidas.txt" }

/// Lista de leídas desde el texto del fichero (quita las viejas).
pub(crate) fn read_from_text(s: &str, now: i64) -> HashMap<String, i64> {
    s.lines().filter_map(|l| { let (t, u) = l.split_once('\t')?; Some((u.to_string(), t.parse::<i64>().ok()?)) })
        .filter(|(u, t)| now - t < READ_KEEP && is_web_url(u)).collect()
}

pub(crate) fn read_to_text(m: &HashMap<String, i64>) -> String {
    let mut v: Vec<(&String, &i64)> = m.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    v.into_iter().take(READ_MAX).map(|(u, t)| format!("{t}\t{u}\n")).collect()
}

fn with_read<R>(f: impl FnOnce(&mut HashMap<String, i64>) -> R) -> R {
    let mut g = READ.lock().unwrap();
    let m = g.get_or_insert_with(|| if sys::demo() { HashMap::new() } else { read_from_text(&std::fs::read_to_string(read_path()).unwrap_or_default(), now()) });
    f(m)
}

pub(crate) fn is_read(link: &str) -> bool { !link.is_empty() && with_read(|m| m.contains_key(link)) }

pub(crate) fn mark_read(link: &str) {
    if link.is_empty() { return; }
    let text = with_read(|m| { m.insert(link.to_string(), now()); read_to_text(m) });
    if !sys::demo() {
        let _ = std::fs::create_dir_all(sys::config_dir());
        let _ = std::fs::write(read_path(), text);
    }
}

// ================================================================ hilo de datos
struct Shared { items: Vec<Item>, fetched: i64, offline: bool, ver: u64 }
static SHARED: Mutex<Shared> = Mutex::new(Shared { items: Vec::new(), fetched: 0, offline: false, ver: 0 });
/// Última vez que el widget se pintó o latió (el hilo solo trabaja si se ve).
static SEEN: AtomicI64 = AtomicI64::new(0);
static FORCE: AtomicBool = AtomicBool::new(false);
static STARTED: std::sync::Once = std::sync::Once::new();

/// Titulares de muestra para el modo demo (inventados, sin red).
fn demo_items(now: i64) -> Vec<Item> {
    let l: [(&str, &str, i64); 12] = [
        ("Diario de Ejemplo", "La ciudad estrena un carril bici de 12 kilómetros que une el centro con el campus", 4),
        ("Crónica Demo", "Ejemplo: el observatorio publica la imagen más nítida hasta la fecha de una galaxia espiral", 12),
        ("Noticias de Muestra", "Una startup de ejemplo presenta una batería que se carga en diez minutos", 26),
        ("Gaceta Ficticia", "El festival de cine de muestra anuncia su programación con 40 estrenos", 38),
        ("Diario de Ejemplo", "Previsión de ejemplo: fin de semana soleado con temperaturas suaves en casi todo el país", 55),
        ("Crónica Demo", "Ejemplo: la biblioteca municipal amplía su horario y abrirá también los domingos", 74),
        ("Noticias de Muestra", "Un equipo de ejemplo gana la liga juvenil tras una remontada en el último minuto", 96),
        ("Gaceta Ficticia", "Ejemplo: abre un mercado de productores locales en el antiguo edificio de correos", 130),
        ("Diario de Ejemplo", "La orquesta de muestra celebra su aniversario con un concierto gratuito al aire libre", 170),
        ("Crónica Demo", "Ejemplo: nuevas rutas de senderismo señalizadas en la sierra para el otoño", 210),
        ("Noticias de Muestra", "Un museo de ejemplo digitaliza 20.000 piezas de su colección", 260),
        ("Gaceta Ficticia", "Ejemplo: el tren de cercanías suma frecuencias en hora punta desde el lunes", 320),
    ];
    // Fotos inventadas (paisajes) en casi todos; tres sin foto para ver cómo queda sin ella. El icono, por medio.
    // (MACBAR_WIDGETSHOT_SIN_FOTOS=1: ninguno con foto, como los de Google Noticias, que solo llevan el icono)
    let none = std::env::var_os("MACBAR_WIDGETSHOT_SIN_FOTOS").is_some();
    const NO_PHOTO: [usize; 3] = [3, 7, 11];
    let src_n = |s: &str| ["Diario de Ejemplo", "Crónica Demo", "Noticias de Muestra", "Gaceta Ficticia"].iter().position(|x| *x == s).unwrap_or(0);
    l.iter().enumerate().map(|(i, (s, t, m))| Item {
        title: t.to_string(), source: s.to_string(), link: format!("https://example.com/{i}"), ts: now - m * 60,
        img: if none || NO_PHOTO.contains(&i) { String::new() } else { format!("demo:{}", i % 6) },
        site: format!("demo:{}", src_n(s)),
        also: if i == 1 { vec!["Gaceta Ficticia".into(), "Diario de Ejemplo".into()] } else { Vec::new() },
    }).collect()
}

/// Arranca los datos (caché o demo) sin esperar a que se pinte el widget: Configuración enseña los
/// nombres y medios que ya se conocen.
pub(crate) fn warm() { ensure_started(); }

fn ensure_started() {
    STARTED.call_once(|| {
        if sys::demo() {
            let mut sh = SHARED.lock().unwrap();
            // Render de estados vacíos: sin red
            if desk::shot_empty() { sh.offline = true; sh.ver += 1; return; }
            sh.items = demo_items(now());
            sh.fetched = now() - 3 * 60;
            sh.ver += 1;
            // Una ya leída (se ve atenuada)
            with_read(|m| { m.insert("https://example.com/2".into(), now()); });
            return;
        }
        let cached = std::fs::read_to_string(cache_path()).ok().and_then(|s| cache_from_text(&s));
        let mut last_try = 0;
        let mut last_srcs = String::new();
        if let Some((f, srcs, items)) = cached {
            let mut sh = SHARED.lock().unwrap();
            sh.items = items;
            sh.fetched = f;
            sh.ver += 1;
            // Recientes: no hace falta pedirlos nada más arrancar
            last_try = f;
            last_srcs = srcs;
        }
        std::thread::spawn(move || {
            let mut last_try = last_try;
            let mut last_srcs = last_srcs;
            let mut n = 0u32;
            loop {
                // Cada 10 s se mira si widgets.ini cambió a mano (lo de Configuración llega al momento)
                if n % 10 == 0 { reload_cfg(); }
                n = n.wrapping_add(1);
                let t = now();
                let srcs = cfg().urls();
                let joined = srcs.join("|");
                let force = FORCE.swap(false, Ordering::Relaxed);
                let alive = t - SEEN.load(Ordering::Relaxed) < 90 && deskdata::VISIBLE.load(Ordering::Relaxed);
                let offline = SHARED.lock().unwrap().offline;
                let wait = if offline { RETRY } else { REFRESH };
                if alive && (force || joined != last_srcs || t - last_try >= wait) {
                    last_try = t;
                    let lists: Vec<Vec<Item>> = srcs.iter().filter_map(|u| net::get(u)).map(|b| parse_feed(&decode_text(&b))).filter(|l| !l.is_empty()).collect();
                    let mut sh = SHARED.lock().unwrap();
                    if lists.is_empty() {
                        sh.offline = true;
                    } else {
                        last_srcs = joined.clone();
                        sh.items = merge(lists, KEEP);
                        sh.fetched = t;
                        sh.offline = false;
                        let _ = std::fs::create_dir_all(sys::config_dir());
                        let _ = std::fs::write(cache_path(), cache_to_text(t, &joined, &sh.items));
                    }
                    sh.ver += 1;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    });
}

// ================================================================ widget
/// Titulares a la vista en cada tamaño, en (columnas, filas). Las líneas de cada titular salen del alto
/// que le toca (entre 1 y 4). El ajuste «Titulares por página» puede poner menos (`NewsW::grid`).
pub(crate) fn news_grid(s: desk::Sz) -> (usize, usize) {
    use desk::Sz::*;
    match s { Pequeno => (1, 1), Mediano => (2, 1), Banda => (3, 1), Alto => (1, 3), Grande => (1, 4), Columna => (1, 7), Extragrande => (2, 4) }
}

/// Diseño con imágenes (si algún titular trae foto): titulares por página y si uno va destacado con la
/// foto grande y el titular encima. Pequeño lleva la foto de fondo; Mediano y Banda, a la izquierda de
/// cada titular; Alto, encima; los grandes, un destacado y una lista con miniaturas a la derecha.
pub(crate) fn rich_grid(s: desk::Sz) -> (usize, bool) {
    use desk::Sz::*;
    match s { Pequeno => (1, false), Mediano => (1, false), Banda => (2, false), Alto => (2, false), Grande => (3, true), Columna => (5, true), Extragrande => (5, true) }
}

/// Dónde va la foto de un titular de la lista: ninguna, a la derecha (lado), a la izquierda (ancho,
/// alto) o encima (alto).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pic { None, Right(f32), Left(f32, f32), Top(f32) }

/// Hueco de un titular en una página.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Slot {
    /// En la lista: x y ancho de su columna, arriba, alto del bloque, líneas del título y foto
    Row { x: f32, w: f32, y: f32, h: f32, lines: usize, pic: Pic },
    /// Destacado: la foto grande con el titular encima, sobre un degradado oscuro
    Hero { r: D2D_RECT_F, lines: usize },
    /// Pequeño: la foto de fondo de todo el widget y el titular abajo
    Back,
}

/// Una página: cada titular en su hueco y las rayas finas que los separan (horizontales o verticales).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Plan { pub slots: Vec<(usize, Slot)>, pub seps: Vec<D2D_RECT_F> }

/// Alto del bloque de un titular de la lista (fuente y hora, líneas y foto).
fn block_h(meta: f32, lines: usize, pic: Pic) -> f32 {
    let text = meta + lines as f32 * LINE_H;
    match pic { Pic::None => text + 10.0, Pic::Right(s) => text.max(s) + 10.0, Pic::Left(_, ph) => text.max(ph) + 10.0, Pic::Top(ph) => ph + 8.0 + text + 10.0 }
}

/// Reparte la página: `idx` son los titulares que tocan, `photo(i)` si el titular `i` tiene foto, `meta`
/// el alto de la fuente y la hora. Sin `rich`, la rejilla de siempre (`cols`×`rows`).
pub(crate) fn plan_page(sz: desk::Sz, w: f32, h: f32, idx: &[usize], photo: &dyn Fn(usize) -> bool, meta: f32, rich: bool, grid: (usize, usize)) -> Plan {
    let mut slots: Vec<(usize, Slot)> = Vec::new();
    let mut seps: Vec<D2D_RECT_F> = Vec::new();
    let bottom = h - 26.0;
    let lines_for = |hh: f32, max: usize| (((hh - meta - 4.0) / LINE_H).floor() as usize).clamp(1, max);
    // Una columna de titulares de `y0` a `y1`, cada uno con la foto que diga `pic`
    let column = |slots: &mut Vec<(usize, Slot)>, seps: &mut Vec<D2D_RECT_F>, items: &[usize], x: f32, cw: f32, y0: f32, y1: f32, pic: &dyn Fn(usize) -> Pic| {
        let k = items.len().max(1);
        let sh = (y1 - y0) / k as f32;
        for (r, &i) in items.iter().enumerate() {
            let p = pic(i);
            let avail = match p { Pic::Top(ph) => sh - ph - 8.0, _ => sh };
            let mut lines = lines_for(avail, 4);
            while lines > 1 && block_h(meta, lines, p) > sh { lines -= 1; }
            let bh = block_h(meta, lines, p);
            slots.push((i, Slot::Row { x, w: cw, y: y0 + r as f32 * sh + ((sh - bh) / 2.0).max(0.0), h: bh, lines, pic: p }));
            if r + 1 < items.len() { let ly = y0 + (r + 1) as f32 * sh - 4.5; seps.push(rect(x, ly, x + cw, ly)); }
        }
    };
    if !rich {
        // La rejilla de siempre
        let (cols, rows) = grid;
        let gap = 2.0 * PAD;
        let cw = (w - 2.0 * PAD - gap * (cols - 1) as f32) / cols as f32;
        let (_, gr) = news_grid(sz);
        let slot_full = (bottom - LIST_TOP) / gr as f32;
        let slot = (bottom - LIST_TOP) / rows as f32;
        let lines = (((slot_full - meta - 6.0) / LINE_H).floor() as usize).clamp(1, 4);
        let rowh = meta + lines as f32 * LINE_H + 10.0;
        let top = LIST_TOP + ((slot - rowh) / 2.0).max(0.0);
        for (s, &i) in idx.iter().enumerate() {
            let (c, r) = (s / rows, s % rows);
            let x = PAD + c as f32 * (cw + gap);
            slots.push((i, Slot::Row { x, w: cw, y: top + r as f32 * slot, h: rowh, lines, pic: Pic::None }));
            if r + 1 < rows && s + 1 < idx.len() { let ly = LIST_TOP + (r + 1) as f32 * slot - 7.5; seps.push(rect(x, ly, x + cw, ly)); }
            if r == 0 && c + 1 < cols && s + rows < idx.len() { let lx = x + cw + gap / 2.0; seps.push(rect(lx, LIST_TOP, lx, bottom - 12.0)); }
        }
        return Plan { slots, seps };
    }
    use desk::Sz::*;
    let full = w - 2.0 * PAD;
    let none = |_: usize| Pic::None;
    match sz {
        Pequeno => {
            if let Some(&i) = idx.first() {
                if photo(i) { slots.push((i, Slot::Back)); } else { column(&mut slots, &mut seps, &idx[..1], PAD, full, LIST_TOP, bottom, &none); }
            }
        }
        Mediano => column(&mut slots, &mut seps, &idx[..idx.len().min(1)], PAD, full, LIST_TOP, bottom, &|i| if photo(i) { Pic::Left(112.0, 80.0) } else { Pic::None }),
        Banda => {
            let cw = (full - 2.0 * PAD) / 2.0;
            for (c, &i) in idx.iter().take(2).enumerate() {
                let x = PAD + c as f32 * (cw + 2.0 * PAD);
                column(&mut slots, &mut seps, &[i], x, cw, LIST_TOP, bottom, &|i| if photo(i) { Pic::Left(118.0, 80.0) } else { Pic::None });
            }
            if idx.len() > 1 { let lx = PAD + cw + PAD; seps.push(rect(lx, LIST_TOP, lx, bottom - 12.0)); }
        }
        Alto => column(&mut slots, &mut seps, idx, PAD, full, LIST_TOP, bottom, &|i| if photo(i) { Pic::Top(66.0) } else { Pic::None }),
        Grande | Columna | Extragrande => {
            // El destacado: el primero de la página que tenga foto
            let hero = idx.iter().copied().find(|&i| photo(i));
            let rest: Vec<usize> = idx.iter().copied().filter(|&i| Some(i) != hero).collect();
            let thumb = |s: f32| move |i: usize| if photo(i) { Pic::Right(s) } else { Pic::None };
            match (sz, hero) {
                (Extragrande, Some(hi)) => {
                    let split = PAD + 340.0;
                    slots.push((hi, Slot::Hero { r: rect(PAD, LIST_TOP, split, bottom), lines: 3 }));
                    seps.push(rect(split + PAD, LIST_TOP, split + PAD, bottom - 12.0));
                    column(&mut slots, &mut seps, &rest, split + 2.0 * PAD, w - PAD - split - 2.0 * PAD, LIST_TOP - 2.0, bottom, &thumb(52.0));
                }
                (Extragrande, None) => {
                    let cw = (full - 2.0 * PAD) / 2.0;
                    let half = idx.len().div_ceil(2);
                    column(&mut slots, &mut seps, &idx[..half], PAD, cw, LIST_TOP, bottom, &none);
                    column(&mut slots, &mut seps, &idx[half..], PAD + cw + 2.0 * PAD, cw, LIST_TOP, bottom, &none);
                    if idx.len() > half { let lx = PAD + cw + PAD; seps.push(rect(lx, LIST_TOP, lx, bottom - 12.0)); }
                }
                (_, Some(hi)) => {
                    let hh = if sz == Columna { 180.0 } else { 140.0 };
                    slots.push((hi, Slot::Hero { r: rect(PAD, LIST_TOP, w - PAD, LIST_TOP + hh), lines: 2 }));
                    column(&mut slots, &mut seps, &rest, PAD, full, LIST_TOP + hh + 10.0, bottom, &thumb(if sz == Columna { 54.0 } else { 46.0 }));
                }
                (_, None) => column(&mut slots, &mut seps, idx, PAD, full, LIST_TOP, bottom, &none),
            }
        }
    }
    Plan { slots, seps }
}

/// Páginas que se muestran con `n` titulares de `per` en `per`: solo las completas (al menos una).
fn pages_for(n: usize, per: usize) -> usize { (n / per.max(1)).max(1) }

pub struct NewsW {
    ver: u64, items: Vec<Item>, fetched: i64, offline: bool,
    page: usize,
    /// Página que se va (y cuándo empezó el paso)
    prev: Option<(usize, Instant)>,
    turned: Instant,
    /// Titulares ya partidos en líneas (se mide una vez por titular, ancho, líneas y letra)
    wraps: HashMap<String, Vec<String>>,
    dot: f32, hovering: bool, moving: bool, minute: i64,
    cfg: Cfg, cfg_ver: u64,
    /// Si cada titular tiene foto (sabida) y si se usa el diseño con imágenes
    photos: Vec<bool>, rich: bool,
    /// Imágenes ya subidas a Direct2D: (imagen, tamaño) → (mapa de bits, ancho, alto, último uso)
    bmps: HashMap<(news_img::Want, usize), (ID2D1Bitmap, u32, u32, Instant)>,
    /// Cuándo se vio cada imagen por primera vez (entra con un fundido)
    shown: HashMap<news_img::Want, Instant>,
    /// Lienzo en el que se crearon los mapas de bits (si cambia, no valen)
    rt_id: usize,
    img_ver: u64,
    fading: bool,
    /// Desfase de la hora local (para «ayer» y las fechas)
    off: i64,
}

impl Default for NewsW {
    fn default() -> Self {
        ensure_started();
        SEEN.store(now(), Ordering::Relaxed);
        NewsW {
            ver: u64::MAX, items: Vec::new(), fetched: 0, offline: false, page: 0, prev: None, turned: Instant::now(), wraps: HashMap::new(),
            dot: 0.0, hovering: false, moving: false, minute: 0, cfg: cfg(), cfg_ver: cfg_ver(),
            photos: Vec::new(), rich: false, bmps: HashMap::new(), shown: HashMap::new(), rt_id: 0, img_ver: u64::MAX, fading: false, off: local_offset(),
        }
    }
}

/// Imagen en un rectángulo redondeado, recortada para llenarlo sin deformarse (como `object-fit: cover`).
fn cover(ui: &Ui, bmp: &ID2D1Bitmap, bw: u32, bh: u32, r: D2D_RECT_F, rad: f32, a: f32) {
    if a <= 0.01 { return; }
    let (rw, rh) = (r.right - r.left, r.bottom - r.top);
    let s = (rw / bw as f32).max(rh / bh as f32);
    let (ox, oy) = (r.left + (rw - bw as f32 * s) / 2.0, r.top + (rh - bh as f32 * s) / 2.0);
    let bbp = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
    let bp = D2D1_BRUSH_PROPERTIES { opacity: a, transform: Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: ox, M32: oy } };
    unsafe {
        let Ok(br) = ui.rt.CreateBitmapBrush(bmp, Some(&bbp), Some(&bp)) else { return };
        ui.rt.FillRoundedRectangle(&rrect(r, rad), &br);
    }
}

/// Parte un titular en hasta `n` líneas que quepan en `maxw`.
fn wrap_n(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32, n: usize) -> Vec<String> {
    wrap_words(s, maxw, n, |t| ui.p.width(f, t))
}

/// Palabras que no deben quedarse sueltas al final de una línea cortada («de…», «y…», «the…»).
const WEAK: [&str; 30] = ["de", "del", "la", "las", "el", "los", "y", "e", "o", "u", "a", "al", "en", "con", "por", "para", "un", "una", "que", "su", "sus", "se", "no",
    "the", "of", "and", "to", "in", "for", "on"];

/// Parte `s` en hasta `n` líneas de ancho `maxw` (medidas con `width`), sin partir palabras:
/// - una conjunción o preposición de una letra («y», «a», «o») no se queda al final de línea: baja a la
///   siguiente (como en tipografía cuidada);
/// - si no cabe todo, la última línea acaba en palabra entera con «…», sin dejar colgando un «de» ni
///   una coma; solo una palabra más larga que la línea entera se corta por dentro.
pub(crate) fn wrap_words(s: &str, maxw: f32, n: usize, width: impl Fn(&str) -> f32) -> Vec<String> {
    let words: Vec<&str> = s.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let cut_word = |w: &str| -> String {
        let mut cs: Vec<char> = w.chars().collect();
        while !cs.is_empty() { cs.pop(); let t: String = cs.iter().collect::<String>() + "…"; if width(&t) <= maxw { return t; } }
        "…".into()
    };
    while i < words.len() && out.len() + 1 < n {
        let start = i;
        let mut l = String::new();
        while i < words.len() {
            let cand = if l.is_empty() { words[i].to_string() } else { format!("{l} {}", words[i]) };
            if width(&cand) > maxw { break; }
            l = cand;
            i += 1;
        }
        // Una palabra más larga que la línea: se corta con «…» y se sigue
        if l.is_empty() { l = cut_word(words[i]); i += 1; }
        // «y», «a», «o» al final de una línea que no es la última: a la siguiente
        else if i < words.len() && i - start >= 2 && words[i - 1].chars().count() == 1 && words[i - 1].chars().all(char::is_alphabetic) {
            i -= 1;
            l = words[start..i].join(" ");
        }
        out.push(l);
    }
    if i < words.len() {
        let rest = words[i..].join(" ");
        if width(&rest) <= maxw { out.push(rest); return out; }
        // No cabe: palabras enteras y «…»
        let mut k = words.len();
        let last = loop {
            k -= 1;
            if k <= i { break None; }
            let mut ws: Vec<&str> = words[i..k].to_vec();
            while ws.len() > 1 && ws.last().is_some_and(|w| WEAK.contains(&fold(w).as_str())) { ws.pop(); }
            let t = ws.join(" ").trim_end_matches([',', ';', ':', '-', '—', '–', '.', ' ']).to_string() + "…";
            if width(&t) <= maxw { break Some(t); }
        };
        out.push(last.unwrap_or_else(|| cut_word(words[i])));
    }
    out
}

impl NewsW {
    /// Recoge lo que trajo el hilo. true si cambió.
    fn sync(&mut self) -> bool {
        let cv = cfg_ver();
        let cfg_changed = cv != self.cfg_ver;
        if cfg_changed { self.cfg_ver = cv; self.cfg = cfg(); }
        let sh = SHARED.lock().unwrap();
        if sh.ver == self.ver && !cfg_changed { return false; }
        self.ver = sh.ver;
        // Los filtros se aplican aquí: cambiarlos no pide nada a la red
        let items: Vec<Item> = sh.items.iter().filter(|i| self.cfg.allows(i)).take(SHOW).cloned().collect();
        let fetched = sh.fetched;
        let offline = sh.offline;
        drop(sh);
        let changed = items != self.items || cfg_changed;
        self.items = items;
        self.fetched = fetched;
        self.offline = offline;
        if changed { self.wraps.clear(); self.page = 0; self.prev = None; self.dot = 0.0; }
        // Se piden ya todas las imágenes (en segundo plano): al pasar de página están listas, y las de
        // las páginas de las noticias (`og:image`), que no se sabe si existen hasta mirarlas, también
        if changed && self.cfg.images {
            for it in &self.items {
                if let Some(w) = it.photo() { let _ = news_img::get(&w); }
                if let Some(w) = it.icon() { let _ = news_img::get(&w); }
            }
        }
        self.refresh_photos();
        true
    }
    /// Qué titulares tienen foto (una que no se pudo cargar ya no cuenta: el titular se queda sin hueco)
    /// y si toca el diseño con imágenes. true si cambió.
    fn refresh_photos(&mut self) -> bool {
        let photos: Vec<bool> = self.items.iter().map(|it| {
            self.cfg.images && it.has_photo() && it.photo().is_some_and(|w| news_img::status(&w) != news_img::Status::Missing)
        }).collect();
        let rich = photos.iter().any(|p| *p);
        if photos == self.photos && rich == self.rich { return false; }
        let per_before = self.per_page();
        self.photos = photos;
        self.rich = rich;
        if self.per_page() != per_before { self.page = 0; self.prev = None; self.dot = 0.0; }
        if self.page >= self.pages() { self.page = 0; self.prev = None; }
        true
    }
    /// (columnas, filas) de cada página del diseño sin imágenes: las del tamaño, o menos si así se eligió
    /// en Configuración (`per_page` = 4 es «todos los que quepan»).
    fn grid(&self) -> (usize, usize) {
        let (c, r) = news_grid(desk::sz(Kind::News));
        let pp = self.cfg.per_page;
        if pp >= ROWS_MAX { return (c, r); }
        if c == 1 { (1, r.min(pp)) } else if r == 1 { (c.min(pp), 1) } else { (c, r.min(pp)) }
    }
    fn per_page(&self) -> usize {
        if self.rich {
            let (n, _) = rich_grid(desk::sz(Kind::News));
            if self.cfg.per_page >= ROWS_MAX { n } else { n.min(self.cfg.per_page).max(1) }
        } else { let (c, r) = self.grid(); c * r }
    }
    /// Solo páginas completas: la última a medias (p. ej. 10 titulares de 3 en 3) salía con un único
    /// titular, que en los tamaños grandes era el destacado solo — una página que era solo una imagen.
    fn pages(&self) -> usize { pages_for(self.items.len(), self.per_page()) }
    fn turn(&mut self, to: usize) {
        let to = to % self.pages();
        if to == self.page { return; }
        self.prev = Some((self.page, Instant::now()));
        self.page = to;
        self.turned = Instant::now();
        self.moving = true;
    }
    fn plan(&self, l: desk::Lay, page: usize) -> Plan {
        let per = self.per_page();
        let n = self.items.len();
        let idx: Vec<usize> = (page * per..(page * per + per).min(n)).collect();
        let meta = if self.cfg.meta { META_H } else { 8.0 };
        plan_page(l.sz, l.w, l.h, &idx, &|i| self.photos.get(i).copied().unwrap_or(false), meta, self.rich, self.grid())
    }

    /// La imagen `w` como mapa de bits del tamaño que mejor cubre `rw`×`rh` (DIP), si ya está; y lo que
    /// lleva de fundido de entrada (0..1). Si no está, se pide.
    fn image(&mut self, ui: &Ui, w: &news_img::Want, rw: f32, rh: f32) -> Option<(ID2D1Bitmap, u32, u32, f32)> {
        self.image_ex(ui, w, rw, rh).map(|x| (x.0, x.1, x.2, x.3))
    }
    /// Como `image`, y si el icono necesita placa clara (`Thumb::backdrop`).
    fn image_ex(&mut self, ui: &Ui, w: &news_img::Want, rw: f32, rh: f32) -> Option<(ID2D1Bitmap, u32, u32, f32, bool)> {
        let t = news_img::get(w)?;
        let back = t.backdrop;
        let lv = t.pick(rw * ui.s, rh * ui.s);
        let key = (w.clone(), lv);
        let first = *self.shown.entry(w.clone()).or_insert_with(Instant::now);
        if !self.bmps.contains_key(&key) {
            let l = &t.levels[lv];
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let b = unsafe { ui.rt.CreateBitmap(D2D_SIZE_U { width: l.w, height: l.h }, Some(l.px.as_ptr() as _), l.w * 4, &bp) }.ok()?;
            self.bmps.insert(key.clone(), (b, l.w, l.h, Instant::now()));
        }
        let e = self.bmps.get_mut(&key)?;
        e.3 = Instant::now();
        let fade = if card::reduced_motion() { 1.0 } else { popup::ease_out((first.elapsed().as_secs_f32() / 0.45).min(1.0)) };
        if fade < 1.0 { self.fading = true; }
        Some((e.0.clone(), e.1, e.2, fade, back))
    }

    /// Foto de un titular en `r` (redondeada `rad`), con fundido al llegar; mientras llega, un hueco tenue.
    fn photo(&mut self, ui: &Ui, it: &Item, r: D2D_RECT_F, rad: f32, read: bool) {
        let Some(w) = it.photo() else { return };
        let a = if read { 0.55 } else { 1.0 };
        let got = self.image(ui, &w, r.right - r.left, r.bottom - r.top);
        let fade = got.as_ref().map(|g| g.3).unwrap_or(0.0);
        if fade < 1.0 { unsafe { ui.rt.FillRoundedRectangle(&rrect(r, rad), &ui.wa(0.06 * (1.0 - fade))); } }
        if let Some((b, bw, bh, f)) = got { cover(ui, &b, bw, bh, r, rad, a * f); }
    }

    /// Titular partido en líneas (medido una vez).
    fn wrapped(&mut self, ui: &Ui, f: &IDWriteTextFormat, tag: u8, s: &str, maxw: f32, n: usize) -> Vec<String> {
        let k = format!("{tag}\u{1}{}\u{1}{n}\u{1}{s}", maxw.round() as i32);
        if let Some(v) = self.wraps.get(&k) { return v.clone(); }
        let v = wrap_n(ui, f, s, maxw, n);
        self.wraps.insert(k, v.clone());
        v
    }

    /// Fuente (con el icono del medio y «+N» si otros medios dan lo mismo) y cuándo, en [x0, x1] a la
    /// altura `y`; un puntito del acento si es de la última media hora. `light` = sobre una foto (en
    /// blanco, sea cual sea la tinta). Devuelve dónde empieza el título.
    fn meta_line(&mut self, ui: &mut Ui, it: &Item, x0: f32, x1: f32, y: f32, light: bool) -> f32 {
        if !self.cfg.meta { return y + 8.0; }
        let (dim, faint) = if light { (ui.brush(rgba(1.0, 1.0, 1.0, 0.82)), ui.brush(rgba(1.0, 1.0, 1.0, 0.55))) } else { (ui.dim.clone(), ui.faint.clone()) };
        let t = now();
        let mut when = fmt_when(t, it.ts, self.off);
        let fresh = it.ts > 0 && t - it.ts < 30 * 60 && it.ts - t < 15 * 60;
        let mut sx = x0;
        if fresh {
            unsafe { ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x0 + 2.5, Y: y + 7.5 }, radiusX: 2.5, radiusY: 2.5 }, &ui.brush(profiles::accent(1.0))); }
            sx += 9.0;
        }
        // Icono del medio (mientras llega, su hueco tenue; si no tiene, nada)
        if self.cfg.images {
            if let Some(w) = it.icon() {
                let r = rect(sx, y + 0.5, sx + 14.0, y + 14.5);
                match self.image_ex(ui, &w, 14.0, 14.0) {
                    Some((b, bw, bh, f, back)) => {
                        if f < 1.0 { unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 3.5), &ui.wa(0.10 * (1.0 - f))); } }
                        // Logotipo oscuro con fondo transparente: sobre una placa clara (si no, no se ve)
                        if back {
                            unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 3.5), &ui.brush(rgba(1.0, 1.0, 1.0, 0.94 * f))); }
                            cover(ui, &b, bw, bh, rect(r.left + 1.5, r.top + 1.5, r.right - 1.5, r.bottom - 1.5), 2.0, f);
                        } else { cover(ui, &b, bw, bh, r, 3.5, f); }
                        sx += 19.0;
                    }
                    None if news_img::status(&w) != news_img::Status::Missing => {
                        unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 3.5), &ui.wa(0.10)); }
                        sx += 19.0;
                    }
                    None => {}
                }
            }
        }
        let mut more = if it.also.is_empty() { String::new() } else { format!(" +{}", it.also.len()) };
        // En lo estrecho, antes que dejar el medio en «Diari…»: fuera el «+N» y la hora, corta («4 min»)
        let room = |ui: &Ui, when: &str, more: &str| x1 - sx - if when.is_empty() { 0.0 } else { ui.p.width(&ui.f.sub, when) + 12.0 } - if more.is_empty() { 0.0 } else { ui.p.width(&ui.f.small, more) };
        if room(ui, &when, &more) < ui.p.width(&ui.f.small, &it.source).min(80.0) { more.clear(); }
        if room(ui, &when, &more) < ui.p.width(&ui.f.small, &it.source).min(80.0) { when = short_when(&when); }
        let aw = if when.is_empty() { 0.0 } else { ui.p.width(&ui.f.sub, &when) + 12.0 };
        let mw = if more.is_empty() { 0.0 } else { ui.p.width(&ui.f.small, &more) };
        let src = fit(ui, &ui.f.small, &it.source, (x1 - sx - aw - mw).max(10.0));
        ui.text(&ui.f.small, &src, sx, y, 15.0, &dim);
        if !more.is_empty() { ui.text(&ui.f.small, &more, sx + ui.p.width(&ui.f.small, &src), y, 15.0, &faint); }
        if !when.is_empty() { ui.text_r(&ui.f.sub, &when, x1, y, 15.0, &dim); }
        y + 18.0
    }

    /// Un titular de la lista (y su foto, si la lleva).
    fn row(&mut self, ui: &mut Ui, i: usize, x0: f32, cw: f32, y: f32, bh: f32, lines: usize, pic: Pic, a: f32, live: bool) {
        let Some(it) = self.items.get(i).cloned() else { return };
        let id = 100 + i as u32;
        let x1 = x0 + cw;
        if live {
            let r = rect(x0 - 10.0, y - 6.0, x1 + 10.0, y + bh - 8.0 + if pic == Pic::None { 0.0 } else { 4.0 });
            ui.hit(r, id);
            ui.card_k(r, ui.heat(id) * a);
        }
        if a < 0.01 { return; }
        let read = is_read(&it.link);
        popup::push_alpha(ui.rt, a);
        let (tx0, tx1, ty) = match pic {
            Pic::None => (x0, x1, y),
            Pic::Right(s) => { self.photo(ui, &it, rect(x1 - s, y + 1.0, x1, y + 1.0 + s), 8.0, read); (x0, x1 - s - 12.0, y) }
            Pic::Left(pw, ph) => { self.photo(ui, &it, rect(x0, y, x0 + pw, y + ph), 10.0, read); (x0 + pw + 14.0, x1, y) }
            Pic::Top(ph) => { self.photo(ui, &it, rect(x0, y, x1, y + ph), 10.0, read); (x0, x1, y + ph + 8.0) }
        };
        let ty = self.meta_line(ui, &it, tx0, tx1, ty, false);
        let f = ui.f.name.clone();
        let ls = self.wrapped(ui, &f, 0, &it.title, tx1 - tx0, lines);
        let b = if read { ui.wa(0.5) } else { ui.white.clone() };
        for (j, s) in ls.iter().enumerate() { ui.text(&f, s, tx0, ty + LINE_H * j as f32, 19.0, &b); }
        unsafe { ui.rt.PopLayer(); }
    }

    /// Titular destacado: la foto grande y, abajo, sobre un degradado oscuro, la fuente y el titular en blanco.
    fn hero(&mut self, ui: &mut Ui, d: &DFonts, i: usize, r: D2D_RECT_F, lines: usize, a: f32, live: bool) {
        let Some(it) = self.items.get(i).cloned() else { return };
        let id = 100 + i as u32;
        if live { ui.hit(r, id); }
        if a < 0.01 { return; }
        let read = is_read(&it.link);
        popup::push_alpha(ui.rt, a);
        self.photo(ui, &it, r, 14.0, read);
        let hh = r.bottom - r.top;
        unsafe {
            let scrim = ui.p.vgrad(r.top + hh * 0.22, r.bottom, rgba(0.0, 0.0, 0.0, 0.0), rgba(0.0, 0.0, 0.0, 0.86));
            ui.rt.FillRoundedRectangle(&rrect(r, 14.0), &scrim);
            let k = ui.heat(id);
            if k > 0.01 { ui.rt.FillRoundedRectangle(&rrect(r, 14.0), &ui.brush(rgba(1.0, 1.0, 1.0, 0.07 * k))); }
        }
        let (x0, x1) = (r.left + 14.0, r.right - 14.0);
        let f = d.title.clone();
        let ls = self.wrapped(ui, &f, 1, &it.title, x1 - x0, lines);
        let lh = 21.0;
        let top = r.bottom - 12.0 - lh * ls.len() as f32;
        let white = ui.brush(rgba(1.0, 1.0, 1.0, if read { 0.62 } else { 1.0 }));
        self.meta_line(ui, &it, x0, x1, top - 19.0, true);
        for (j, s) in ls.iter().enumerate() { ui.text(&f, s, x0, top + lh * j as f32, lh, &white); }
        unsafe { ui.rt.PopLayer(); }
    }

    /// Pequeño con foto: la foto de fondo de todo el widget, con un velo oscuro arriba (para «Noticias»)
    /// y abajo (para el titular).
    fn back_image(&mut self, ui: &mut Ui, i: usize, w: f32, h: f32, a: f32) {
        let Some(it) = self.items.get(i).cloned() else { return };
        if a < 0.01 { return; }
        let read = is_read(&it.link);
        let r = rect(0.0, 0.0, w, h);
        popup::push_alpha(ui.rt, a);
        self.photo(ui, &it, r, 16.0, read);
        unsafe {
            ui.rt.FillRoundedRectangle(&rrect(r, 16.0), &ui.p.vgrad(0.0, 64.0, rgba(0.0, 0.0, 0.0, 0.5), rgba(0.0, 0.0, 0.0, 0.0)));
            ui.rt.FillRoundedRectangle(&rrect(r, 16.0), &ui.p.vgrad(h * 0.22, h, rgba(0.0, 0.0, 0.0, 0.0), rgba(0.0, 0.0, 0.0, 0.88)));
            ui.rt.PopLayer();
        }
    }

    /// Pequeño con foto: el titular abajo (en blanco), que se desliza al pasar de página.
    fn back_text(&mut self, ui: &mut Ui, i: usize, w: f32, h: f32, dy: f32, a: f32, live: bool) {
        let Some(it) = self.items.get(i).cloned() else { return };
        let id = 100 + i as u32;
        if live { ui.hit(rect(0.0, LIST_TOP - 8.0, w, h - 26.0), id); }
        if a < 0.01 { return; }
        let read = is_read(&it.link);
        popup::push_alpha(ui.rt, a);
        let (x0, x1) = (PAD, w - PAD);
        let f = ui.f.name.clone();
        let ls = self.wrapped(ui, &f, 0, &it.title, x1 - x0, 3);
        let top = h - 30.0 - LINE_H * ls.len() as f32 + dy;
        self.meta_line(ui, &it, x0, x1, top - 19.0, true);
        let white = ui.brush(rgba(1.0, 1.0, 1.0, if read { 0.62 } else { 1.0 }));
        for (j, s) in ls.iter().enumerate() { ui.text(&f, s, x0, top + LINE_H * j as f32, 19.0, &white); }
        unsafe { ui.rt.PopLayer(); }
    }

    /// Pinta un hueco de la página (desplazado `dy`, con opacidad `a`).
    fn slot(&mut self, ui: &mut Ui, d: &DFonts, l: desk::Lay, i: usize, s: Slot, dy: f32, a: f32, live: bool) {
        match s {
            Slot::Row { x, w, y, h, lines, pic } => self.row(ui, i, x, w, y + dy, h, lines, pic, a, live),
            Slot::Hero { r, lines } => self.hero(ui, d, i, rect(r.left, r.top + dy, r.right, r.bottom + dy), lines, a, live),
            Slot::Back => self.back_text(ui, i, l.w, l.h, dy, a, live),
        }
    }
}

/// Alto de la fuente y la hora, y de cada línea del título.
const META_H: f32 = 18.0;
const LINE_H: f32 = 18.0;

impl Widget for NewsW {
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::News);
        let (w, h) = (l.w, l.h);
        SEEN.store(now(), Ordering::Relaxed);
        self.sync();
        // Los mapas de bits son del lienzo en que se crearon
        let rid = windows::core::Interface::as_raw(ui.rt) as usize;
        if rid != self.rt_id { self.rt_id = rid; self.bmps.clear(); }
        self.fading = false;
        self.hovering = ui.hover.is_some_and(|id| id >= 100);
        let status = if self.offline {
            if self.fetched > 0 { format!("{} · {}", i18n::t("Sin conexión"), fmt_ago(now() - self.fetched)) } else { i18n::t("Sin conexión").to_string() }
        } else { String::new() };
        if self.items.is_empty() {
            header(ui, d, i18n::t("Noticias"), &status, w);
            ui.hit(rect(0.0, 0.0, w, LIST_TOP - 8.0), 1);
            let msg = if self.offline { i18n::t("Sin conexión") } else { i18n::t("Cargando titulares…") };
            ui.glyph(&d.glyph_l, "\u{E900}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            self.moving = false;
            return;
        }
        let mut moving = false;
        let n = self.items.len();
        let per = self.per_page();
        let bottom = h - 26.0;
        let cur = self.plan(l, self.page);
        // Paso de página: los titulares viejos suben y se apagan; los nuevos llegan desde abajo, en cascada
        let e = self.prev.map(|(_, at)| at.elapsed().as_secs_f32() / SLIDE_S);
        if e.is_some_and(|e| e >= 1.0 + 0.06 * per as f32) { self.prev = None; }
        let old = match (self.prev, e) { (Some((p, _)), Some(_)) => Some(self.plan(l, p)), _ => None };
        let stag = |e: f32, r: usize| popup::ease_out((e - 0.06 * r as f32).clamp(0.0, 1.0));
        let k_new = |s: usize| match e { Some(e) => stag(e * 0.95 - 0.12, s), None => ez(t, 0.08 + 0.07 * s as f32, 0.5) };
        // Pequeño con foto: el fondo se funde de una foto a otra (y la cabecera va en blanco encima)
        let mut back = false;
        if let (Some(o), Some(e)) = (&old, e) {
            for (s, (i, sl)) in o.slots.clone().into_iter().enumerate() { if sl == Slot::Back { self.back_image(ui, i, w, h, 1.0 - stag(e * 1.1, s)); } }
        }
        for (s, (i, sl)) in cur.slots.clone().into_iter().enumerate() {
            if sl == Slot::Back { back = true; self.back_image(ui, i, w, h, if e.is_some() { k_new(s) } else { ez(t, 0.0, 0.5) }); }
        }
        if back {
            let white = ui.brush(rgba(1.0, 1.0, 1.0, 1.0));
            ui.text(&d.title, i18n::t("Noticias"), PAD, PAD - 2.0, 22.0, &white);
            if !status.is_empty() { ui.text_r(&ui.f.sub, &status, w - PAD, PAD - 2.0, 22.0, &ui.brush(rgba(1.0, 1.0, 1.0, 0.75))); }
        } else {
            header(ui, d, i18n::t("Noticias"), &status, w);
        }
        ui.hit(rect(0.0, 0.0, w, LIST_TOP - 8.0), 1);
        let clip_top = if back { 0.0 } else { LIST_TOP - 10.0 };
        unsafe { ui.rt.PushAxisAlignedClip(&rect(0.0, clip_top, w, bottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
        if let (Some(o), Some(e)) = (old, e) {
            for (s, (i, sl)) in o.slots.into_iter().enumerate() {
                let k = stag(e * 1.1, s);
                if i < n { self.slot(ui, d, l, i, sl, -22.0 * k, 1.0 - k, false); }
            }
            moving = true;
        }
        for (s, (i, sl)) in cur.slots.iter().copied().enumerate() {
            // Al aparecer el widget, también en cascada
            let k = k_new(s);
            self.slot(ui, d, l, i, sl, 18.0 * (1.0 - k), k, k > 0.5);
        }
        // Rayas finas entre titulares (y entre columnas)
        let ka = k_new(0);
        let px = 1.0 / ui.s;
        for r in &cur.seps {
            let rr = if (r.right - r.left).abs() < 0.01 { rect(r.left, r.top, r.left + px, r.bottom) } else { rect(r.left, r.top, r.right, r.top + px) };
            unsafe { ui.rt.FillRectangle(&rr, &ui.wa(0.08 * ka)); }
        }
        unsafe { ui.rt.PopAxisAlignedClip(); }
        moving |= approach(&mut self.dot, self.page as f32, dt, 0.09);
        page_dots_on(ui, self.pages(), self.dot, w / 2.0, h - 16.0, back);
        self.moving = moving || t < 1.2;
        // Fuera los mapas de bits que no se usan desde hace un rato
        self.bmps.retain(|_, v| v.3.elapsed() < Duration::from_secs(45));
        if self.shown.len() > 200 { self.shown.clear(); }
    }
    fn layouts(&self) -> bool { true }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        let id = id?;
        if right {
            // Clic derecho en la cabecera: cambiar las fuentes (en lo demás, el menú de siempre)
            return (id == 1).then(|| Box::new(edit_sources) as Box<dyn FnOnce()>);
        }
        match id {
            i if i >= 100 => {
                let link = self.items.get((i - 100) as usize)?.link.clone();
                // Solo enlaces web (lo que trae el feed no se ejecuta como programa)
                if link.starts_with("https://") || link.starts_with("http://") {
                    mark_read(&link);
                    return Some(Box::new(move || sys::open(&link)));
                }
            }
            i if i >= 10 => self.turn((i - 10) as usize),
            1 => FORCE.store(true, Ordering::Relaxed),
            _ => {}
        }
        None
    }
    fn wheel(&mut self, d: i32) -> bool {
        let n = self.pages();
        if n < 2 { return false; }
        self.turn(if d > 0 { self.page + n - 1 } else { self.page + 1 });
        true
    }
    fn tick(&mut self) -> bool {
        SEEN.store(now(), Ordering::Relaxed);
        let mut r = self.sync();
        // Llegó (o falló) alguna imagen
        let iv = news_img::ver();
        if iv != self.img_ver { self.img_ver = iv; self.refresh_photos(); r = true; }
        // Pasa de página sola (no mientras el ratón está encima de un titular)
        if self.hovering { self.turned = Instant::now(); }
        if self.cfg.turn > 0 && self.pages() > 1 && self.turned.elapsed().as_secs_f32() >= self.cfg.turn as f32 { self.turn(self.page + 1); r = true; }
        // «hace N min» al día
        let m = now() / 60;
        if m != self.minute { self.minute = m; self.off = local_offset(); r = true; }
        r
    }
    fn animating(&self, t: f32) -> bool { t < 1.3 || self.moving || self.fading }
    fn smooth(&self) -> bool { self.moving || self.fading }
    fn frame_ms(&self) -> u32 { 16 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_pagina_final_a_medias() {
        assert_eq!(pages_for(10, 3), 3);
        assert_eq!(pages_for(9, 3), 3);
        assert_eq!(pages_for(2, 3), 1);
        assert_eq!(pages_for(0, 3), 1);
        assert_eq!(pages_for(5, 0), 5);
    }

    const RSS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/"><channel><title>Noticias destacadas - Google News</title><link>https://news.google.com/</link><image><title>Google News</title></image>
<item><title>Encuestas en Madrid: resultados de PSOE, PP y Vox - ABC</title><link>https://news.google.com/rss/articles/AAA?oc=5</link><guid isPermaLink="false">AAA</guid><pubDate>Sun, 22 Nov 2026 04:00:06 GMT</pubDate><description>&lt;ol&gt;&lt;li&gt;x&lt;/li&gt;&lt;/ol&gt;</description><source url="https://www.abc.es">ABC</source></item>
<item><title><![CDATA[Tom & Jerry vuelven <b>al cine</b>]]></title><link>https://ejemplo.org/a?x=1&amp;y=2</link><pubDate>Sun, 22 Nov 2026 06:30:00 +0100</pubDate></item>
<item><title>Sin fecha &#8220;citada&#8221; y &#x27;apóstrofo&#x27;</title><guid>https://ejemplo.org/guid</guid></item>
<item><title></title><link>https://ejemplo.org/vacio</link></item>
</channel></rss>"#;

    #[test]
    fn titulares_por_tamano() {
        // Cada tamaño enseña al menos uno y una página nunca pide más de los que se guardan para enseñar
        for s in desk::Sz::ALL { let (c, r) = news_grid(s); assert!(c * r >= 1 && c * r <= SHOW, "{s:?}"); }
        assert_eq!(news_grid(desk::Sz::Pequeno), (1, 1));
        assert_eq!(news_grid(desk::Sz::Columna), (1, 7));
        assert_eq!(news_grid(desk::Sz::Extragrande), (2, 4));
    }

    #[test]
    fn rss_de_google_news() {
        let v = parse_feed(RSS);
        assert_eq!(v.len(), 3, "el de título vacío se descarta");
        assert_eq!(v[0].title, "Encuestas en Madrid: resultados de PSOE, PP y Vox");
        assert_eq!(v[0].source, "ABC");
        assert_eq!(v[0].link, "https://news.google.com/rss/articles/AAA?oc=5");
        assert_eq!(v[0].ts, unix_of(2026, 11, 22, 4, 0, 6).unwrap());
        assert_eq!(v[1].title, "Tom & Jerry vuelven al cine");
        assert_eq!(v[1].source, "Noticias destacadas", "sin <source>, el título del canal (sin su coletilla)");
        assert_eq!(v[1].link, "https://ejemplo.org/a?x=1&y=2");
        assert_eq!(v[1].ts, unix_of(2026, 11, 22, 5, 30, 0).unwrap());
        assert_eq!(v[2].title, "Sin fecha \u{201C}citada\u{201D} y 'apóstrofo'");
        assert_eq!(v[2].link, "https://ejemplo.org/guid");
        assert_eq!(v[2].ts, 0);
    }

    #[test]
    fn atom() {
        let x = r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom"><title type="text">Blog de ejemplo</title><link href="https://ejemplo.org/"/>
<entry><title>Primera entrada</title><link rel="self" href="https://ejemplo.org/self"/><link rel="alternate" type="text/html" href="https://ejemplo.org/1"/><updated>2026-11-22T10:00:00Z</updated></entry>
<entry><title type="html">Segunda &amp;amp; última</title><link href="https://ejemplo.org/2" /><published>2026-11-22T10:00:00.250+01:00</published></entry>
</feed>"#;
        let v = parse_feed(x);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].title.as_str(), v[0].link.as_str(), v[0].source.as_str()), ("Primera entrada", "https://ejemplo.org/1", "Blog de ejemplo"));
        assert_eq!(v[0].ts, unix_of(2026, 11, 22, 10, 0, 0).unwrap());
        assert_eq!(v[1].title, "Segunda &amp; última");
        assert_eq!(v[1].link, "https://ejemplo.org/2");
        assert_eq!(v[1].ts, unix_of(2026, 11, 22, 9, 0, 0).unwrap());
    }

    #[test]
    fn fechas() {
        assert_eq!(parse_rfc822("Thu, 01 Jan 1970 00:00:00 GMT"), Some(0));
        assert_eq!(parse_rfc822("Sun, 22 Nov 2026 16:47:27 GMT"), Some(1795366047));
        assert_eq!(parse_rfc822("22 Nov 26 17:47 +0100"), Some(1795366020));
        assert_eq!(parse_rfc822("dom, 22 nov 2026 11:47:27 -05:00"), Some(1795366047));
        assert_eq!(parse_rfc822("Sun, 22 Nov 2026 11:47:27 EST"), Some(1795366047));
        assert_eq!(parse_rfc822("lo que sea"), None);
        assert_eq!(parse_rfc822("Sun, 32 Nov 2026 10:00:00 GMT"), None);
        assert_eq!(parse_iso8601("2026-11-22T16:47:27Z"), Some(1795366047));
        assert_eq!(parse_iso8601("2026-11-22T17:47:27+01:00"), Some(1795366047));
        assert_eq!(parse_iso8601("2026-11-22 16:47:27"), Some(1795366047));
        assert_eq!(parse_iso8601("2026-11-22"), None);
        // Texto ajeno con caracteres de varios bytes: None, nunca un pánico
        assert_eq!(parse_iso8601("2026-ñ1-22T16:47:27Z"), None);
        assert_eq!(parse_iso8601("😀😀😀😀😀😀😀😀"), None);
        assert_eq!(parse_rfc822("Sun, 22 Nov 2026 16:47:27 +ñ1😀"), None);
        assert_eq!(parse_rfc822("😀, ñ ñ ñ"), None);
    }

    #[test]
    fn entidades_y_texto() {
        assert_eq!(unescape("a &amp; b &lt;c&gt; &quot;d&quot; &#241; &#xF1; &nbsp;fin"), "a & b <c> \"d\" ñ ñ  fin");
        assert_eq!(unescape("suelto & sin cerrar &amp"), "suelto & sin cerrar &amp");
        assert_eq!(unescape("&desconocida; ok"), "&desconocida; ok");
        // Caracteres de varios bytes justo detrás de «&» (el corte de 12 bytes no debe partir ninguno)
        assert_eq!(unescape("&ñññññññññ fin"), "&ñññññññññ fin");
        assert_eq!(unescape("a&ñ;b"), "a&ñ;b");
        assert_eq!(unescape("&é&ó&ü&"), "&é&ó&ü&");
        assert_eq!(unescape("&😀😀😀😀 y &amp; 🚀&#128640;"), "&😀😀😀😀 y & 🚀🚀");
        for pre in ["", "x", "xx", "xxx"] {
            let s = format!("{pre}&ab😀😀😀ñ");
            assert_eq!(unescape(&s), s);
        }
        // Un titular entero con todo eso pasa por el parser sin problema
        let v = parse_feed("<rss><channel><title>Canal 📰</title><item><title>Señal &ñ 😀 &amp; más…</title><link>https://a.es/ñ</link></item></channel></rss>");
        assert_eq!(v[0].title, "Señal &ñ 😀 & más…");
        assert_eq!(v[0].source, "Canal 📰");
        assert_eq!(decode_text(b"\xEF\xBB\xBFhola"), "hola");
        assert_eq!(decode_text(b"<?xml encoding=\"ISO-8859-1\"?>a\xF1o"), "<?xml encoding=\"ISO-8859-1\"?>año");
    }

    #[test]
    fn mezcla_y_fuentes() {
        let it = |t: &str, ts: i64| Item { title: t.into(), source: "x".into(), ts, ..Default::default() };
        let m = merge(vec![vec![it("A", 10), it("B", 0), it("C", 30)], vec![it("a", 50), it("D", 20)]], 3);
        assert_eq!(m.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(), ["A", "C", "D"], "«a» es la misma que «A» (y se queda con la hora más reciente)");
    }

    #[test]
    fn duplicados_de_varios_medios() {
        assert!(same_story("El Gobierno aprueba la reforma de las pensiones en el Consejo de Ministros", "El Gobierno aprueba en el Consejo de Ministros la reforma de las pensiones"));
        assert!(same_story("Última hora: Tom & Jerry", "ÚLTIMA HORA — tom & jerry"), "cortos: iguales sin tildes ni signos");
        assert!(!same_story("El Gobierno aprueba la reforma de las pensiones", "La oposición rechaza la reforma de la vivienda"));
        assert!(!same_story("Gol del Madrid", "Gol del Betis"));
        let it = |t: &str, s: &str, ts: i64, img: &str| Item { title: t.into(), source: s.into(), ts, img: img.into(), ..Default::default() };
        let m = merge(vec![
            vec![it("El Gobierno aprueba la reforma de las pensiones en el Consejo de Ministros", "ABC", 100, "")],
            vec![it("El Gobierno aprueba en el Consejo de Ministros la reforma de las pensiones", "El País", 120, "https://x.es/f.jpg"), it("Otra cosa distinta que pasa hoy aquí", "El País", 90, "")],
            vec![it("El Gobierno aprueba la reforma de las pensiones en el Consejo de Ministros", "abc", 80, "")],
        ], 10);
        assert_eq!(m.len(), 2);
        assert_eq!((m[0].source.as_str(), m[0].also.clone(), m[0].ts, m[0].img.as_str()), ("ABC", vec!["El País".to_string()], 120, "https://x.es/f.jpg"), "el mismo medio no cuenta dos veces");
    }

    #[test]
    fn imagenes_del_feed() {
        // media:content: la más ancha; sin ancho cuenta como grande; si dice que es vídeo, no
        let b = r#"<item><media:content url="https://x.es/v.mp4" medium="video"/><media:content url="https://x.es/p.jpg" width="300"/><media:content url="https://x.es/g.jpg" width="1200" type="image/jpeg"/><media:thumbnail url="https://x.es/t.jpg" width="150"/></item>"#;
        assert_eq!(item_image(b), "https://x.es/g.jpg");
        assert_eq!(item_image(r#"<item><media:thumbnail width="240" url="https://ichef.bbci.co.uk/a.jpg"/><media:thumbnail width="96" url="https://ichef.bbci.co.uk/b.jpg"/></item>"#), "https://ichef.bbci.co.uk/a.jpg");
        // 20minutos: enclosure de imagen; El Mundo: media:content antes que el píxel espía de la descripción
        assert_eq!(item_image(r#"<item><enclosure type="audio/mpeg" url="https://x.es/a.mp3"/><enclosure type="image/webp" length="5" url="https://imagenes.20minutos.es/a.jpeg"/></item>"#), "https://imagenes.20minutos.es/a.jpeg");
        let em = r#"<item><description>&lt;img src="http://secure-uk.imrworldwide.com/cgi-bin/m?cid=x&amp;cg=y" alt=""/&gt;</description><media:content url="https://e00-elmundo.uecdn.es/a.jpg" medium="image" width="1541"/></item>"#;
        assert_eq!(item_image(em), "https://e00-elmundo.uecdn.es/a.jpg");
        // Xataka: <img> en la descripción (escapada, con atributos codificados); antes, los píxeles y gifs fuera
        let xa = r#"<item><description><![CDATA[<p><img src="https://feeds.feedburner.com/~r/x/~4/abc" width="1" height="1"><img src="//i.blogs.es/3e08ce/4516.jpg/1024_2000.jpeg" alt="En&#x20;2017"></p>]]></description></item>"#;
        assert_eq!(item_image(xa), "https://i.blogs.es/3e08ce/4516.jpg/1024_2000.jpeg");
        assert_eq!(item_image(r#"<item><description>&lt;IMG SRC="https://x.es/a.gif"&gt; &lt;img src="https://x.es/b.png"&gt;</description></item>"#), "https://x.es/b.png");
        // Atom: <link rel="enclosure" type="image/…">
        assert_eq!(item_image(r#"<entry><link rel="enclosure" type="image/png" href="https://x.es/e.png"/></entry>"#), "https://x.es/e.png");
        // Nada que valga: ni javascript:, ni data:, ni rutas sin servidor
        assert_eq!(item_image(r#"<item><media:content url="javascript:alert(1)"/><description>&lt;img src="data:image/png;base64,AA"&gt;&lt;img src="/rel.jpg"&gt;</description></item>"#), "");
        assert!(is_tracker("https://stats.x.es/p.png") && is_tracker("https://x.es/1x1.gif?a=b") && !is_tracker("https://x.es/foto.jpg"));
        // El feed entero: foto, medio (de <source url> en Google; del enlace en los demás) y título limpio
        let x = r#"<rss><channel><title>Canal</title>
<item><title>Ganador del debate y últimas noticias de la campaña, ... - ABC</title><link>https://news.google.com/rss/articles/X?oc=5</link><source url="https://www.abc.es">ABC</source></item>
<item><title>Con foto</title><link>https://www.20minutos.es/n/1</link><enclosure type="image/jpeg" url="https://imagenes.20minutos.es/1.jpg"/></item>
</channel></rss>"#;
        let v = parse_feed(x);
        assert_eq!((v[0].title.as_str(), v[0].site.as_str(), v[0].img.as_str()), ("Ganador del debate y últimas noticias de la campaña…", "www.abc.es", ""));
        assert_eq!((v[1].site.as_str(), v[1].img.as_str()), ("www.20minutos.es", "https://imagenes.20minutos.es/1.jpg"));
        // Qué imagen se pide: la del feed; sin ella, la página (no las de Google, que no se pueden abrir)
        assert_eq!(v[0].photo(), None);
        assert_eq!(v[0].icon(), Some(news_img::Want::Icon("www.abc.es".into())));
        assert_eq!(v[1].photo(), Some(news_img::Want::Photo("https://imagenes.20minutos.es/1.jpg".into())));
        let p = Item { link: "https://elpais.com/a.html".into(), ..Default::default() };
        assert_eq!(p.photo(), Some(news_img::Want::Page("https://elpais.com/a.html".into())));
        assert_eq!(Item { link: "http://inseguro.es/a".into(), ..Default::default() }.photo(), None, "páginas solo por https");
        assert_eq!(short_source("EL PAÍS: el periódico global"), "EL PAÍS");
        assert_eq!(short_source("EFE - Agencia de noticias"), "EFE");
        assert_eq!(short_source("20minutos.es - Últimas Noticias"), "20minutos.es");
        assert_eq!(short_source("Noticias de Muestra"), "Noticias de Muestra");
        assert_eq!(short_source("A - B"), "A - B", "corto: tal cual");
        assert_eq!(clean_title("Algo pasa ..."), "Algo pasa…");
        assert_eq!(clean_title("Sin cortar"), "Sin cortar");
    }

    /// Red de verdad (manual): cuántos titulares consiguen imagen con las fuentes por defecto y con
    /// feeds españoles que traen foto. `cargo test --release --offline -- --ignored red_imagenes --nocapture`
    #[test]
    #[ignore]
    fn red_imagenes() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        use news_img::{fetch_only, Want};
        // Google Noticias (por defecto): sin fotos; el icono del medio
        let g = parse_feed(&decode_text(&net::get(DEFAULT_FEED).expect("Google Noticias")));
        let g: Vec<Item> = g.into_iter().take(16).collect();
        let with_img = g.iter().filter(|i| !i.img.is_empty()).count();
        let mut sites: Vec<String> = g.iter().map(|i| i.site.clone()).filter(|s| !s.is_empty()).collect();
        sites.sort();
        sites.dedup();
        let mut ok_sites = Vec::new();
        for s in &sites {
            let r = fetch_only(&Want::Icon(s.clone()));
            println!("  icono {s:28} {r:?}");
            if r.is_some() { ok_sites.push(s.clone()); }
        }
        let with_icon = g.iter().filter(|i| ok_sites.contains(&i.site)).count();
        println!("Google Noticias: {} titulares · foto en el feed {} · icono del medio {} ({} %) · medios {}/{}",
            g.len(), with_img, with_icon, with_icon * 100 / g.len().max(1), ok_sites.len(), sites.len());
        // Feeds propios con foto
        for url in ["https://feeds.elpais.com/mrss-s/pages/ep/site/elpais.com/portada", "https://www.20minutos.es/rss/", "https://www.xataka.com/feedburner.xml",
            "https://e00-elmundo.uecdn.es/elmundo/rss/portada.xml", "https://feeds.bbci.co.uk/news/rss.xml"] {
            let Some(b) = net::get(url) else { println!("{url}: sin respuesta"); continue };
            let v: Vec<Item> = parse_feed(&decode_text(&b)).into_iter().take(12).collect();
            let (mut feed, mut feed_ok, mut page_ok) = (0, 0, 0);
            for it in &v {
                match it.photo() {
                    Some(w @ Want::Photo(_)) => {
                        feed += 1;
                        if fetch_only(&w).is_some() { feed_ok += 1; } else { println!("  no se pudo: {w:?}"); }
                    }
                    Some(w @ Want::Page(_)) => { if fetch_only(&w).is_some() { page_ok += 1; } }
                    _ => {}
                }
            }
            // La og:image de la página, aunque el feed traiga foto (para ver si ese camino funciona en esta web)
            if let Some(it) = v.first() { println!("  og:image de {}: {:?}", it.link, fetch_only(&Want::Page(it.link.clone()))); }
            let total = feed_ok + page_ok;
            println!("{url}: {} titulares · foto en el feed {feed} (bajan y se leen {feed_ok}) · og:image de la página {page_ok} · con foto {total} ({} %) · icono {:?}",
                v.len(), total * 100 / v.len().max(1), v.first().and_then(|i| fetch_only(&Want::Icon(i.site.clone()))));
        }
    }

    #[test]
    fn titulares_bien_partidos() {
        // Ancho = número de letras (para probar sin pantalla)
        let w = |s: &str| s.chars().count() as f32;
        assert_eq!(wrap_words("uno dos tres cuatro", 9.0, 3, w), vec!["uno dos", "tres", "cuatro"]);
        // Sin palabras partidas: la última acaba en palabra entera y «…», sin dejar un «de» colgando
        assert_eq!(wrap_words("La ciudad estrena un carril bici de doce kilómetros", 16.0, 2, w), vec!["La ciudad", "estrena…"], "«un…» no");
        let v = wrap_words("El festival de cine de muestra anuncia su programación", 22.0, 2, w);
        assert_eq!(v, vec!["El festival de cine de", "muestra anuncia…"], "«su…» no");
        assert!(v.iter().all(|l| w(l) <= 22.0));
        // «y» no se queda al final de una línea: baja a la siguiente
        assert_eq!(wrap_words("Pan, vino y queso fresco", 11.0, 3, w), vec!["Pan, vino", "y queso", "fresco"]);
        // Sin coma ni dos puntos antes de «…»
        assert_eq!(wrap_words("Última hora: el tren llega tarde", 14.0, 1, w), vec!["Última hora…"]);
        // Una palabra más larga que la línea sí se corta por dentro
        assert_eq!(wrap_words("Supercalifragilístico", 8.0, 1, w), vec!["Superca…"]);
        assert_eq!(wrap_words("", 10.0, 2, w), Vec::<String>::new());
    }

    #[test]
    fn cuando_se_publico() {
        if i18n::en() { return; }
        // 24 nov 2026 12:00 en Madrid (UTC+1)
        let off = 3600;
        let now = unix_of(2026, 11, 24, 11, 0, 0).unwrap();
        assert_eq!(fmt_when(now, now - 40, off), "ahora");
        assert_eq!(fmt_when(now, now + 5 * 60, off), "ahora", "un feed algo adelantado");
        assert_eq!(fmt_when(now, now + 3 * 3600, off), "", "del futuro: no se sabe");
        assert_eq!(fmt_when(now, now - 25 * 60, off), "hace 25 min");
        assert_eq!(fmt_when(now, now - 23 * 3600, off), "hace 23 h");
        // Por días de calendario (en hora local): el 22 a las 23:30 es «hace 2 días», no «ayer»
        assert_eq!(fmt_when(now, unix_of(2026, 11, 23, 8, 0, 0).unwrap(), off), "ayer");
        assert_eq!(fmt_when(now, unix_of(2026, 11, 22, 22, 30, 0).unwrap(), off), "hace 2 días");
        assert_eq!(fmt_when(now, unix_of(2026, 11, 22, 22, 30, 0).unwrap(), 0), "hace 2 días");
        assert_eq!(fmt_when(now, unix_of(2026, 11, 22, 23, 30, 0).unwrap(), off), "ayer", "23:30 UTC del 22 son las 00:30 del 23 en Madrid");
        assert_eq!(fmt_when(now, unix_of(2026, 11, 12, 9, 0, 0).unwrap(), off), "12 nov");
        assert_eq!(fmt_when(now, 0, off), "");
    }

    #[test]
    fn leidas() {
        let now = 1_000_000_000;
        let m = read_from_text(&format!("{}\thttps://a.es/1\n{}\thttps://a.es/viejo\nbasura\n{}\tjavascript:x\n", now - 60, now - 20 * 86400, now), now);
        assert_eq!(m.len(), 1);
        assert!(m.contains_key("https://a.es/1"));
        let back = read_from_text(&read_to_text(&m), now);
        assert_eq!(back, m);
        let many: HashMap<String, i64> = (0..500).map(|i| (format!("https://a.es/{i}"), now - i)).collect();
        let kept = read_from_text(&read_to_text(&many), now);
        assert_eq!(kept.len(), READ_MAX);
        assert!(kept.contains_key("https://a.es/0") && !kept.contains_key("https://a.es/499"), "se quedan las más recientes");
    }

    #[test]
    fn paginas_con_imagenes() {
        use desk::Sz::*;
        let photo_all = |_: usize| true;
        let photo_none = |_: usize| false;
        let photo_odd = |i: usize| i % 2 == 1;
        for s in desk::Sz::ALL {
            let (w, h) = s.dims();
            let (per, hero) = rich_grid(s);
            assert!(per >= 1 && per <= SHOW);
            assert_eq!(hero, matches!(s, Grande | Columna | Extragrande));
            for (rich, ph) in [(true, &photo_all as &dyn Fn(usize) -> bool), (true, &photo_none), (true, &photo_odd), (false, &photo_none)] {
                let n = if rich { per } else { news_grid(s).0 * news_grid(s).1 };
                let idx: Vec<usize> = (0..n).collect();
                let p = plan_page(s, w, h, &idx, ph, META_H, rich, news_grid(s));
                // Cada titular, una vez; todo dentro del widget y por encima de los puntos de página
                let mut seen: Vec<usize> = p.slots.iter().map(|x| x.0).collect();
                seen.sort();
                assert_eq!(seen, idx, "{s:?} rich={rich}");
                for (i, sl) in &p.slots {
                    let r = match *sl {
                        Slot::Row { x, w: cw, y, h: bh, lines, pic } => {
                            assert!((1..=4).contains(&lines));
                            if !ph(*i) { assert_eq!(pic, Pic::None, "sin foto, sin hueco para ella"); }
                            rect(x, y, x + cw, y + bh)
                        }
                        Slot::Hero { r, .. } => { assert!(ph(*i)); r }
                        Slot::Back => { assert!(ph(*i) && s == Pequeno); rect(0.0, 0.0, w, h) }
                    };
                    assert!(r.left >= 0.0 && r.right <= w + 0.01 && r.top >= 0.0, "{s:?} {r:?}");
                    if !matches!(sl, Slot::Back) { assert!(r.bottom <= h - 20.0, "{s:?} rich={rich} {r:?} pisa los puntos"); }
                }
                // Los huecos de la lista no se pisan entre sí
                let rs: Vec<D2D_RECT_F> = p.slots.iter().filter_map(|x| match x.1 { Slot::Row { x, w, y, h, .. } => Some(rect(x, y, x + w, y + h)), Slot::Hero { r, .. } => Some(r), _ => None }).collect();
                for a in 0..rs.len() { for b in a + 1..rs.len() {
                    let (p, q) = (rs[a], rs[b]);
                    assert!(p.right <= q.left + 0.5 || q.right <= p.left + 0.5 || p.bottom <= q.top + 0.5 || q.bottom <= p.top + 0.5, "{s:?} {p:?} {q:?}");
                } }
            }
        }
        // Grande: el destacado es el primero con foto; los demás, en la lista con miniatura a la derecha
        let p = plan_page(Grande, 360.0, 360.0, &[3, 4, 5], &|i| i != 3, META_H, true, (1, 4));
        assert!(matches!(p.slots[0], (4, Slot::Hero { .. })));
        assert!(matches!(p.slots[1], (3, Slot::Row { pic: Pic::None, lines: 2, .. })));
        assert!(matches!(p.slots[2], (5, Slot::Row { pic: Pic::Right(_), lines: 2, .. })));
        // Pequeño con foto: de fondo; Mediano: a la izquierda
        assert_eq!(plan_page(Pequeno, 170.0, 170.0, &[0], &photo_all, META_H, true, (1, 1)).slots, vec![(0, Slot::Back)]);
        assert!(matches!(plan_page(Mediano, 360.0, 170.0, &[0], &photo_all, META_H, true, (2, 1)).slots[0].1, Slot::Row { pic: Pic::Left(..), lines: 3, .. }));
    }

    fn ini(pairs: Vec<(&'static str, String)>) -> impl Fn(&str) -> Option<String> {
        move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| p.1.clone())
    }

    #[test]
    fn configuracion_y_migracion() {
        // Sin nada: la portada de España, como antes
        let c = Cfg::default();
        assert_eq!(c.topics, vec!["portada"]);
        assert_eq!(c.urls(), vec![DEFAULT_FEED.to_string()]);
        assert_eq!((c.turn, c.meta, c.per_page, c.images), (11, true, 4, true));
        // De v0.5: la portada iba como fuente; se pasa a tema y las otras siguen
        let c = cfg_from(ini(vec![("noticias_fuentes", format!(" https://a.es/rss | nada | {DEFAULT_FEED}|javascript:alert(1)| http://b.es/feed "))]));
        assert_eq!(c.topics, vec!["portada"]);
        assert_eq!(c.feeds, vec!["https://a.es/rss", "http://b.es/feed"]);
        // Fuentes propias sin la portada: solo esas
        let c = cfg_from(ini(vec![("noticias_fuentes", "https://a.es/rss".into())]));
        assert!(c.topics.is_empty());
        assert_eq!(c.urls(), vec!["https://a.es/rss".to_string()]);
        // Ida y vuelta por widgets.ini
        let c = Cfg {
            topics: vec!["economia".into(), "portada".into(), "inventado".into()], region: "MX".into(),
            feeds: vec!["https://a.es/rss".into()], names: vec![("https://a.es/rss".into(), "Diario | A".into()), ("https://ya-no.es".into(), "x".into())],
            mute: vec!["fútbol".into(), "Copa del Rey".into()], hide: vec!["ABC".into(), "El País".into()],
            turn: 0, meta: false, per_page: 3, images: false,
        };
        let back = cfg_from(ini(cfg_pairs(&c)));
        assert_eq!(back.topics, vec!["portada", "economia"], "en el orden de los temas y sin los que no existen");
        assert_eq!(back.region, "MX");
        assert_eq!(back.feeds, c.feeds);
        assert_eq!(back.names, vec![("https://a.es/rss".to_string(), "Diario   A".to_string())]);
        assert_eq!(back.mute, c.mute);
        assert_eq!(back.hide, c.hide);
        assert_eq!((back.turn, back.meta, back.per_page, back.images), (0, false, 3, false));
        // Valores raros: lo de por defecto
        let c = cfg_from(ini(vec![("noticias_temas", "".into()), ("noticias_region", "zz".into()), ("noticias_pasar", "9".into()), ("noticias_por_pagina", "40".into())]));
        assert!(c.topics.is_empty());
        assert_eq!((c.region.as_str(), c.turn, c.per_page), ("ES", 11, 4));
        // Sin temas ni fuentes, la portada del país elegido
        let c = cfg_from(ini(vec![("noticias_temas", "".into()), ("noticias_region", "us".into())]));
        assert_eq!(c.urls(), vec!["https://news.google.com/rss?hl=en-US&gl=US&ceid=US:en".to_string()]);
    }

    #[test]
    fn urls_de_los_temas() {
        assert_eq!(topic_url(None, "ES"), DEFAULT_FEED);
        assert_eq!(topic_url(Some("BUSINESS"), "ES"), "https://news.google.com/rss/headlines/section/topic/BUSINESS?hl=es&gl=ES&ceid=ES:es");
        assert_eq!(topic_url(Some("NATION"), "MX"), "https://news.google.com/rss/headlines/section/topic/NATION?hl=es-419&gl=MX&ceid=MX:es-419");
        assert_eq!(topic_url(Some("TECHNOLOGY"), "GB"), "https://news.google.com/rss/headlines/section/topic/TECHNOLOGY?hl=en-GB&gl=GB&ceid=GB:en");
        // Un país que no existe: España
        assert_eq!(topic_url(Some("WORLD"), "??"), "https://news.google.com/rss/headlines/section/topic/WORLD?hl=es&gl=ES&ceid=ES:es");
        let c = Cfg { topics: vec!["portada".into(), "salud".into()], feeds: vec!["https://a.es/rss".into()], ..Cfg::default() };
        assert_eq!(c.urls(), vec![DEFAULT_FEED.to_string(), topic_url(Some("HEALTH"), "ES"), "https://a.es/rss".to_string()]);
        for t in TOPICS { assert!(t.2.is_none_or(|x| x.chars().all(|c| c.is_ascii_uppercase()))); }
    }

    #[test]
    fn filtros() {
        assert_eq!(fold("Económía ÑANDÚ Über"), "economia nandu uber");
        // Sin distinguir mayúsculas ni tildes, y empezando palabra
        assert!(matches_term("El FÚTBOL vuelve", "futbol"));
        assert!(matches_term("La final de la Copa del Rey", "copa del rey"));
        assert!(matches_term("Los Reyes Magos llegan", "rey"));
        assert!(!matches_term("Monterrey crece", "rey"));
        assert!(matches_term("«Trump» dice", "trump"));
        assert!(matches_term("Trump's tweet", "TRUMP"));
        assert!(!matches_term("Nada que ver", "  "));
        assert!(matches_term("Avión 😀 aterriza", "avion"));
        let it = |t: &str, s: &str| Item { title: t.into(), source: s.into(), ..Default::default() };
        let c = Cfg { mute: vec!["fútbol".into()], hide: vec!["abc".into()], ..Cfg::default() };
        assert!(!c.allows(&it("Gol en el futbol", "El País")));
        assert!(!c.allows(&it("Otra cosa", "ABC")));
        assert!(!c.allows(&it("Otra cosa", "ABC Sevilla")));
        assert!(c.allows(&it("Otra cosa", "Cabcd")));
        assert!(c.allows(&it("Economía", "El País")));
    }

    #[test]
    fn descubrir_el_feed() {
        let html = r#"<html><head><link rel="stylesheet" href="/a.css"><link rel="alternate" type="application/rss+xml" title="RSS" href="/feed/"></head></html>"#;
        assert_eq!(discover_feed(html, "https://blog.es/post/1").as_deref(), Some("https://blog.es/feed/"));
        let html = r#"<link rel='alternate' type='application/atom+xml' href='https://otro.es/atom.xml'/>"#;
        assert_eq!(discover_feed(html, "https://blog.es/").as_deref(), Some("https://otro.es/atom.xml"));
        let html = r#"<link rel="alternate" type="application/rss+xml" href="rss.xml">"#;
        assert_eq!(discover_feed(html, "https://blog.es/seccion/pagina").as_deref(), Some("https://blog.es/seccion/rss.xml"));
        assert_eq!(discover_feed("<html>nada</html>", "https://blog.es/"), None);
        assert_eq!(feed_title(RSS), "Noticias destacadas - Google News");
    }

    #[test]
    fn cache_de_ida_y_vuelta() {
        let items = vec![
            Item { title: "Uno\tcon tab".into(), source: "ABC".into(), link: "https://a/1".into(), ts: 5, img: "https://a/f.jpg".into(), site: "www.abc.es".into(), also: vec!["El País".into(), "Raro|medio".into()] },
            Item { title: "Dos".into(), ..Default::default() },
        ];
        let s = cache_to_text(99, "https://a|https://b", &items);
        let (f, srcs, back) = cache_from_text(&s).unwrap();
        assert_eq!((f, srcs.as_str()), (99, "https://a|https://b"));
        assert_eq!(back.len(), 2);
        assert_eq!(back[0].title, "Uno con tab");
        assert_eq!((back[0].img.as_str(), back[0].site.as_str()), ("https://a/f.jpg", "www.abc.es"));
        assert_eq!(back[0].also, vec!["El País", "Raro medio"]);
        assert_eq!(back[1], items[1]);
        assert!(cache_from_text("v0\t1\n").is_none());
        // La de antes (v1, cuatro campos) sigue valiendo
        let (_, _, old) = cache_from_text("v1\t7\tx\n5\tABC\tTítulo\thttps://a/1\n").unwrap();
        assert_eq!((old[0].title.as_str(), old[0].img.as_str(), old[0].also.len()), ("Título", "", 0));
    }

    #[test]
    fn hace_cuanto() {
        // (en español: los tests no cambian el idioma; `t` devuelve el texto de la tabla)
        if i18n::en() { return; }
        assert_eq!(fmt_ago(-5), "ahora");
        assert_eq!(fmt_ago(59), "ahora");
        assert_eq!(fmt_ago(12 * 60 + 30), "hace 12 min");
        assert_eq!(fmt_ago(3 * 3600 + 5), "hace 3 h");
        assert_eq!(fmt_ago(30 * 3600), "ayer");
        assert_eq!(fmt_ago(4 * 86400), "hace 4 días");
    }
}

#[cfg(test)]
mod tests_url_segura {
    #[test]
    fn url_con_saltos_o_barra_no_vale() {
        assert!(super::is_web_url("https://example.com/feed.xml"));
        assert!(!super::is_web_url("https://example.com/a\nbolsa_simbolos = X"));
        assert!(!super::is_web_url("https://example.com/a|b"));
        assert!(!super::is_web_url("https://example.com/a b"));
    }
}