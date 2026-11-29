//! Imágenes del widget de noticias (ver `news.rs`): la foto de cada titular y el icono de cada medio.
//!
//! De dónde salen (comprobado con la red de verdad, test `red_imagenes` de `news.rs`):
//! - **Google Noticias** no trae imágenes en su RSS, y sus enlaces (`news.google.com/rss/articles/…`) no
//!   se pueden resolver a la noticia de verdad sin JavaScript: desde la UE redirigen al muro de
//!   consentimiento de Google y la API interna que los decodifica pide firmas sacadas de la propia
//!   página. No es fiable, así que sus titulares llevan el **icono del medio** (`<source url>`).
//! - Los **feeds propios** suelen traer foto: `media:content` / `media:thumbnail` (la más ancha), un
//!   `enclosure` de imagen o la primera `<img>` del texto (sin píxeles espía). Si no trae ninguna, se
//!   mira la `og:image` / `twitter:image` de la noticia (algunas webs la tapan con un captcha: entonces
//!   se queda sin foto).
//! - El icono de un medio: su `apple-touch-icon.png`, si no el mejor `<link rel="…icon">` de su portada
//!   y, si no, su `favicon.ico` (por debajo de 24 px no vale: se vería borroso).
//!
//! Todo va en dos hilos y con límites: solo http(s) a servidores de internet (`net::public_host`), tope
//! de tamaño, solo tipos de imagen, decodificado con WIC y reducido a miniatura (tres tamaños, para que
//! cada hueco use el que le toca sin dientes de sierra). Se guarda en `%APPDATA%\glassbar\noticias_img\`
//! (7 días, 40 MB como mucho; lo que falló se recuerda un día para no insistir) y en memoria (32 MB; sale
//! antes lo que lleva más tiempo sin usarse). El widget pide lo que va a enseñar y pinta lo que ya esté:
//! nunca espera. En el modo demo no se toca la red ni el disco: las fotos son degradados con formas.

use super::*;
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;
use std::sync::Condvar;

/// Lado mayor de la miniatura grande (la del titular destacado), en píxeles.
const BIG: u32 = 560;
/// Lado del icono de un medio, en píxeles (como mucho).
const ICON: u32 = 64;
/// Topes de lo que se descarga (hay medios, como El Mundo, cuyas fotos del feed pasan de 4 MB).
const MAX_IMG: usize = 8 << 20;
const MAX_ICON: usize = 512 << 10;
const MAX_HTML: usize = 1536 << 10;
/// Caducidad y tope del disco; tope de la memoria.
const KEEP_SECS: u64 = 7 * 86400;
const FAIL_SECS: u64 = 86400;
const DISK_CAP: u64 = 40 << 20;
const MEM_CAP: usize = 32 << 20;
/// Lo que falló no se vuelve a intentar hasta pasado este rato (en la misma sesión).
const RETRY: Duration = Duration::from_secs(6 * 3600);
/// Peticiones en cola como mucho (las más viejas se olvidan: ya no se ven).
const QUEUE_MAX: usize = 80;

/// Una miniatura en píxeles BGRA premultiplicados.
pub(crate) struct Level { pub w: u32, pub h: u32, pub px: Vec<u8> }

/// Una imagen en varios tamaños, de mayor a menor. `backdrop`: icono con transparencia y dibujo oscuro
/// (un logotipo negro), que sobre el fondo oscuro del widget no se vería: va sobre una placa clara.
pub(crate) struct Thumb { pub levels: Vec<Level>, pub backdrop: bool }

/// ¿Necesita placa clara? Más de un 5 % de píxeles transparentes y lo dibujado, oscuro de media.
pub(crate) fn needs_backdrop(l: &Level) -> bool {
    let n = (l.w * l.h) as usize;
    if n == 0 || l.px.len() < n * 4 { return false; }
    let (mut clear, mut lum, mut solid) = (0usize, 0f32, 0usize);
    for p in l.px.chunks_exact(4) {
        let a = p[3] as f32;
        if a < 200.0 { clear += 1; }
        if a > 128.0 {
            // (premultiplicado: se divide por la opacidad)
            lum += (0.0722 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.2126 * p[2] as f32) / a;
            solid += 1;
        }
    }
    clear * 20 > n && solid > 0 && lum / (solid as f32) < 0.45
}

impl Thumb {
    fn new(levels: Vec<Level>) -> Thumb { let backdrop = levels.first().is_some_and(needs_backdrop); Thumb { levels, backdrop } }
    /// Índice del tamaño más pequeño que cubre `w`×`h` píxeles sin ampliar (o el mayor que haya).
    pub fn pick(&self, w: f32, h: f32) -> usize {
        let mut best = 0;
        for (i, l) in self.levels.iter().enumerate() {
            if (l.w as f32) * 1.08 >= w && (l.h as f32) * 1.08 >= h { best = i; }
        }
        best
    }
    fn bytes(&self) -> usize { self.levels.iter().map(|l| l.px.len()).sum() }
}

/// Qué imagen se quiere.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Want {
    /// Foto que trae el feed (su URL)
    Photo(String),
    /// La `og:image` de la página de la noticia (su enlace)
    Page(String),
    /// Icono de un medio (su servidor)
    Icon(String),
    /// Modo demo: foto o icono inventados (sin red)
    Demo(u32),
    DemoIcon(u32),
}

impl Want {
    fn key(&self) -> String {
        match self {
            Want::Photo(u) => format!("p:{u}"),
            Want::Page(u) => format!("g:{u}"),
            Want::Icon(h) => format!("i:{h}"),
            Want::Demo(n) => format!("d:{n}"),
            Want::DemoIcon(n) => format!("e:{n}"),
        }
    }
    fn is_icon(&self) -> bool { matches!(self, Want::Icon(_) | Want::DemoIcon(_)) }
}

enum St { Wait, Ready(Arc<Thumb>, Instant), Failed(Instant) }

#[derive(Default)]
struct Store { map: HashMap<Want, St>, queue: VecDeque<Want>, bytes: usize, pages: HashMap<String, bool> }

static STORE: Mutex<Option<Store>> = Mutex::new(None);
static WAKE: Condvar = Condvar::new();
/// Sube cada vez que llega (o falla) una imagen: el widget sabe que hay algo nuevo que pintar.
static VER: AtomicU64 = AtomicU64::new(0);
static STARTED: std::sync::Once = std::sync::Once::new();

pub(crate) fn ver() -> u64 { VER.load(Ordering::Relaxed) }

/// Cómo va una imagen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Status { Ready, Loading, Missing }

/// La imagen, si ya está; si no, se pide (una vez) y se devuelve None.
pub(crate) fn get(w: &Want) -> Option<Arc<Thumb>> {
    let mut g = STORE.lock().unwrap();
    let s = g.get_or_insert_with(Store::default);
    match s.map.get_mut(w) {
        Some(St::Ready(t, used)) => { *used = Instant::now(); return Some(t.clone()); }
        Some(St::Wait) => return None,
        Some(St::Failed(at)) if at.elapsed() < RETRY => return None,
        _ => {}
    }
    s.map.insert(w.clone(), St::Wait);
    s.queue.push_back(w.clone());
    while s.queue.len() > QUEUE_MAX {
        if let Some(old) = s.queue.pop_front() { s.map.remove(&old); }
    }
    drop(g);
    start();
    WAKE.notify_one();
    None
}

/// Cómo va una imagen sin pedirla.
pub(crate) fn status(w: &Want) -> Status {
    let g = STORE.lock().unwrap();
    match g.as_ref().and_then(|s| s.map.get(w)) {
        Some(St::Ready(..)) => Status::Ready,
        Some(St::Failed(_)) => Status::Missing,
        _ => Status::Loading,
    }
}

/// ¿Se sabe ya que la noticia tiene `og:image`? (en memoria o en el disco de otra vez). Sirve para
/// dejarle el hueco a la foto desde el principio y que el titular no se recoloque al llegar.
pub(crate) fn page_known(link: &str) -> bool {
    let w = Want::Page(link.to_string());
    let mut g = STORE.lock().unwrap();
    let s = g.get_or_insert_with(Store::default);
    match s.map.get(&w) {
        Some(St::Ready(..)) => return true,
        Some(St::Failed(_)) => return false,
        _ => {}
    }
    if let Some(v) = s.pages.get(link) { return *v; }
    let v = !sys::demo() && fresh(&file_of(&w, "jpg"), KEEP_SECS);
    s.pages.insert(link.to_string(), v);
    v
}

fn start() {
    STARTED.call_once(|| {
        for n in 0..2 {
            std::thread::spawn(move || {
                unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
                if n == 0 && !sys::demo() { cleanup(); }
                let mut saves = 0u32;
                loop {
                    let job = {
                        let mut g = STORE.lock().unwrap();
                        loop {
                            if let Some(j) = g.as_mut().and_then(|s| s.queue.pop_front()) { break j; }
                            g = WAKE.wait(g).unwrap();
                        }
                    };
                    let (thumb, saved) = process(&job);
                    if saved { saves += 1; if saves % 40 == 0 { cleanup(); } }
                    let mut g = STORE.lock().unwrap();
                    let s = g.get_or_insert_with(Store::default);
                    match thumb {
                        Some(t) => {
                            s.bytes += t.bytes();
                            if let Want::Page(l) = &job { s.pages.insert(l.clone(), true); }
                            s.map.insert(job, St::Ready(Arc::new(t), Instant::now()));
                            evict(s);
                        }
                        None => {
                            if let Want::Page(l) = &job { s.pages.insert(l.clone(), false); }
                            s.map.insert(job, St::Failed(Instant::now()));
                        }
                    }
                    VER.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
}

/// Por encima del tope de memoria, fuera las que llevan más tiempo sin usarse (se vuelven a leer del disco).
fn evict(s: &mut Store) {
    while s.bytes > MEM_CAP {
        let old = s.map.iter().filter_map(|(k, v)| match v { St::Ready(_, u) => Some((k.clone(), *u)), _ => None }).min_by_key(|x| x.1);
        let Some((k, _)) = old else { break };
        if let Some(St::Ready(t, _)) = s.map.remove(&k) { s.bytes = s.bytes.saturating_sub(t.bytes()); }
    }
}

// ================================================================ trabajo de cada imagen
/// Hace el trabajo: (imagen, si se guardó algo en el disco).
fn process(w: &Want) -> (Option<Thumb>, bool) {
    match w {
        Want::Demo(n) => return (Some(demo_photo(*n)), false),
        Want::DemoIcon(n) => return (Some(demo_icon(*n)), false),
        // En el modo demo, nunca la red ni el disco
        _ if sys::demo() => return (None, false),
        _ => {}
    }
    let (ext, keep) = if w.is_icon() { ("ico1", KEEP_SECS * 2) } else { ("jpg", KEEP_SECS) };
    let file = file_of(w, ext);
    let none = file_of(w, "none");
    // Del disco, si es reciente
    if fresh(&file, keep) {
        if let Some(t) = std::fs::read(&file).ok().and_then(|b| if w.is_icon() { icon_from_raw(&b) } else { decode(&b, false).map(levels) }) {
            return (Some(t), false);
        }
    }
    if fresh(&none, FAIL_SECS) { return (None, false); }
    let got = match w {
        Want::Photo(u) => fetch_photo(u),
        Want::Page(link) => fetch_page_image(link),
        Want::Icon(host) => fetch_icon(host),
        _ => None,
    };
    let _ = std::fs::create_dir_all(dir());
    match got {
        Some(big) => {
            let ok = if w.is_icon() { write_atomic(&file, &icon_to_raw(&big)) } else { save_jpeg(&file, &big).is_some() };
            let t = if w.is_icon() { Thumb::new(vec![big]) } else { levels(big) };
            (Some(t), ok)
        }
        None => { let _ = std::fs::write(&none, b""); (None, true) }
    }
}

/// Para las pruebas de red: la imagen recién bajada (sin disco ni memoria), con su tamaño.
#[cfg(test)]
pub(crate) fn fetch_only(w: &Want) -> Option<(u32, u32)> {
    match w {
        Want::Photo(u) => fetch_photo(u),
        Want::Page(l) => fetch_page_image(l),
        Want::Icon(h) => fetch_icon(h),
        _ => None,
    }.map(|l| (l.w, l.h))
}

/// ¿Vale la URL para pedirla? (http o https, sin espacios y a un servidor de internet)
pub(crate) fn fetchable(url: &str) -> bool {
    news::is_web_url(url) && net::split_url(url).is_some_and(|p| net::public_host(&p.1))
}

/// ¿Es de imagen el tipo de contenido? (vacío o binario genérico también: hay servidores que no lo dicen)
pub(crate) fn image_type(ct: &str) -> bool {
    let ct = ct.split(';').next().unwrap_or("").trim();
    ct.is_empty() || ct.starts_with("image/") || ct == "application/octet-stream" || ct == "binary/octet-stream"
}

fn fetch_photo(url: &str) -> Option<Level> {
    if !fetchable(url) { return None; }
    let (b, ct) = net::fetch_public(url, MAX_IMG).ok()?;
    if !image_type(&ct) { return None; }
    decode(&b, false)
}

fn fetch_page_image(link: &str) -> Option<Level> {
    if !fetchable(link) { return None; }
    let (b, ct) = net::fetch_public(link, MAX_HTML).ok()?;
    if !(ct.is_empty() || ct.contains("html")) { return None; }
    let u = og_image(&news::decode_text(&b), link)?;
    fetch_photo(&u)
}

fn fetch_icon(host: &str) -> Option<Level> {
    if !net::public_host(host) { return None; }
    let base = format!("https://{host}");
    let try_url = |u: &str| -> Option<Level> {
        if !fetchable(u) { return None; }
        let (b, ct) = net::fetch_public(u, MAX_ICON).ok()?;
        // Una página «no encontrada» que contesta 200 no es un icono
        if ct.contains("html") || ct.starts_with("text/") || ct.contains("svg") { return None; }
        decode(&b, true)
    };
    if let Some(l) = try_url(&format!("{base}/apple-touch-icon.png")) { return Some(l); }
    if let Ok((html, ct)) = net::fetch_public(&base, MAX_HTML) {
        if ct.is_empty() || ct.contains("html") {
            for u in icon_links(&news::decode_text(&html), &base).into_iter().take(3) {
                if let Some(l) = try_url(&u) { return Some(l); }
            }
        }
    }
    try_url(&format!("{base}/favicon.ico"))
}

// ================================================================ HTML: og:image e iconos
/// Cabecera de una página (lo de antes de `</head>`, o los primeros 400 KB).
fn head_of(html: &str) -> &str {
    let lim = html.len().min(400 << 10);
    let mut cut = html[..floor_char(html, lim)].to_ascii_lowercase().find("</head>").unwrap_or(lim);
    cut = floor_char(html, cut);
    &html[..cut]
}

fn floor_char(s: &str, mut i: usize) -> usize {
    i = i.min(s.len());
    while !s.is_char_boundary(i) { i -= 1; }
    i
}

/// URL absoluta a partir de una relativa de la página `base` («//x», «/x», «x»). None si no es web.
pub(crate) fn resolve(href: &str, base: &str) -> Option<String> {
    let h = href.trim();
    if h.is_empty() || h.starts_with("data:") { return None; }
    if h.starts_with("https://") || h.starts_with("http://") { return news::is_web_url(h).then(|| h.to_string()); }
    let (sec, host, port, _) = net::split_url(base)?;
    let scheme = if sec { "https" } else { "http" };
    let out = if let Some(p) = h.strip_prefix("//") { format!("{scheme}://{p}") } else {
        let origin = format!("{scheme}://{host}{}", if port == 443 || port == 80 { String::new() } else { format!(":{port}") });
        if h.starts_with('/') { origin + h } else {
            let path = &base[base.find(&host).map(|i| i + host.len()).unwrap_or(base.len())..];
            let path = path.split(['?', '#']).next().unwrap_or("");
            let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            format!("{origin}{dir}/{h}")
        }
    };
    news::is_web_url(&out).then_some(out)
}

/// La imagen para compartir de una noticia: `og:image` (o su `secure_url`) o `twitter:image`.
pub(crate) fn og_image(html: &str, base: &str) -> Option<String> {
    let head = head_of(html);
    let mut best: Option<(u8, String)> = None;
    for tag in news::tags(head, "meta") {
        let key = news::attr(tag, "property").or_else(|| news::attr(tag, "name")).unwrap_or_default().to_ascii_lowercase();
        let rank = match key.as_str() { "og:image:secure_url" => 3, "og:image" | "og:image:url" => 2, "twitter:image" | "twitter:image:src" => 1, _ => continue };
        let Some(u) = news::attr(tag, "content").and_then(|c| resolve(&c, base)) else { continue };
        if best.as_ref().is_none_or(|b| rank > b.0) { best = Some((rank, u)); }
    }
    best.map(|b| b.1)
}

/// Iconos que anuncia una portada, del mejor al peor (los `apple-touch-icon`, de 180 px; los demás,
/// por su `sizes`; los SVG no, WIC no los lee).
pub(crate) fn icon_links(html: &str, base: &str) -> Vec<String> {
    let mut v: Vec<(i32, String)> = Vec::new();
    for tag in news::tags(head_of(html), "link") {
        let rel = news::attr(tag, "rel").unwrap_or_default().to_ascii_lowercase();
        if !rel.contains("icon") || rel.contains("mask") { continue; }
        let ty = news::attr(tag, "type").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = news::attr(tag, "href") else { continue };
        if ty.contains("svg") || href.to_ascii_lowercase().split(['?', '#']).next().unwrap_or("").ends_with(".svg") { continue; }
        let Some(u) = resolve(&href, base) else { continue };
        let declared = news::attr(tag, "sizes").and_then(|s| s.split_whitespace().filter_map(|p| p.to_ascii_lowercase().split_once('x').and_then(|(a, _)| a.parse::<i32>().ok())).max());
        let size = declared.unwrap_or(if rel.contains("apple") { 180 } else if u.to_ascii_lowercase().contains(".ico") { 32 } else { 48 });
        let score = if size >= 48 { 10_000 - (size - 180).abs() } else { size };
        if !v.iter().any(|x| x.1 == u) { v.push((score, u)); }
    }
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

// ================================================================ WIC
/// Decodifica una imagen. Fotos: recorte a una proporción razonable y como mucho `BIG` de lado; sin
/// las que son demasiado pequeñas para ser fotos (píxeles espía, logotipos). Iconos: el fotograma más
/// grande (un .ico trae varios), cuadrado, como mucho `ICON`.
fn decode(bytes: &[u8], icon: bool) -> Option<Level> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let st = wic.CreateStream().ok()?;
        st.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let n = dec.GetFrameCount().unwrap_or(1).clamp(1, 16);
        let mut pick = 0;
        if icon {
            let mut bw = 0;
            for i in 0..n {
                let Ok(f) = dec.GetFrame(i) else { continue };
                let (mut w, mut h) = (0, 0);
                if f.GetSize(&mut w, &mut h).is_ok() && w > bw { bw = w; pick = i; }
            }
        }
        let frame: IWICBitmapSource = dec.GetFrame(pick).ok()?.into();
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let (crop, tw, th) = plan_size(w, h, icon)?;
        scale(&wic, &frame, crop, tw, th)
    }
}

/// Recorte (x, y, ancho, alto) y tamaño final de una imagen de `w`×`h`; None si no vale.
pub(crate) fn plan_size(w: u32, h: u32, icon: bool) -> Option<((u32, u32, u32, u32), u32, u32)> {
    if icon {
        if w < 24 || h < 24 || w > 4096 || h > 4096 { return None; }
        let side = w.min(h);
        let t = side.min(ICON);
        return Some((((w - side) / 2, (h - side) / 2, side, side), t, t));
    }
    if w < 120 || h < 80 || w > 20_000 || h > 20_000 { return None; }
    // Ni más apaisada que 2,2:1 ni más alta que 3:4 (las verticales se recortan algo por arriba: ahí
    // suelen estar las caras)
    let (mut cw, mut ch) = (w, h);
    if w as f32 > h as f32 * 2.2 { cw = (h as f32 * 2.2) as u32; }
    if (h as f32) > w as f32 / 0.75 { ch = (w as f32 / 0.75) as u32; }
    let (x, y) = ((w - cw) / 2, ((h - ch) as f32 * 0.3) as u32);
    let k = (BIG as f32 / cw.max(ch) as f32).min(1.0);
    Some(((x, y, cw, ch), ((cw as f32 * k).round() as u32).max(1), ((ch as f32 * k).round() as u32).max(1)))
}

fn scale(wic: &IWICImagingFactory, src: &IWICBitmapSource, crop: (u32, u32, u32, u32), tw: u32, th: u32) -> Option<Level> {
    unsafe {
        let clip = wic.CreateBitmapClipper().ok()?;
        let r = WICRect { X: crop.0 as i32, Y: crop.1 as i32, Width: crop.2 as i32, Height: crop.3 as i32 };
        clip.Initialize(src, &r).ok()?;
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&clip, tw, th, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (tw * th * 4) as usize];
        cv.CopyPixels(std::ptr::null(), tw * 4, &mut px).ok()?;
        Some(Level { w: tw, h: th, px })
    }
}

/// La grande y dos más pequeñas (la mitad y la cuarta parte), reducidas con calidad.
fn levels(big: Level) -> Thumb {
    let mut out = vec![];
    let halves: Vec<(u32, u32)> = [2u32, 4].iter().map(|d| (big.w / d, big.h / d)).filter(|(w, h)| *w >= 40 && *h >= 30).collect();
    unsafe {
        if let Ok(wic) = CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) {
            if let Ok(src) = wic.CreateBitmapFromMemory(big.w, big.h, &GUID_WICPixelFormat32bppPBGRA, big.w * 4, &big.px) {
                let src: IWICBitmapSource = src.into();
                for (w, h) in halves { if let Some(l) = scale(&wic, &src, (0, 0, big.w, big.h), w, h) { out.push(l); } }
            }
        }
    }
    out.insert(0, big);
    Thumb::new(out)
}

/// Guarda la miniatura grande como JPEG (por un fichero temporal: nunca queda uno a medias).
fn save_jpeg(path: &str, l: &Level) -> Option<()> {
    let tmp = format!("{path}.tmp");
    let r = unsafe {
        (|| -> Option<()> {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let bmp = wic.CreateBitmapFromMemory(l.w, l.h, &GUID_WICPixelFormat32bppPBGRA, l.w * 4, &l.px).ok()?;
            let cv = wic.CreateFormatConverter().ok()?;
            cv.Initialize(&bmp, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let stride = (l.w * 3 + 3) & !3;
            let mut buf = vec![0u8; (stride * l.h) as usize];
            cv.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;
            let stream = wic.CreateStream().ok()?;
            stream.InitializeFromFilename(&HSTRING::from(tmp.as_str()), GENERIC_WRITE.0).ok()?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).ok()?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
            let mut fe: Option<IWICBitmapFrameEncode> = None;
            let mut props = None;
            enc.CreateNewFrame(&mut fe, &mut props).ok()?;
            let fe = fe?;
            fe.Initialize(props.as_ref()).ok()?;
            fe.SetSize(l.w, l.h).ok()?;
            let mut pf = GUID_WICPixelFormat24bppBGR;
            fe.SetPixelFormat(&mut pf).ok()?;
            if pf != GUID_WICPixelFormat24bppBGR { return None; }
            fe.WritePixels(l.h, stride, &buf).ok()?;
            fe.Commit().ok()?;
            enc.Commit().ok()?;
            Some(())
        })()
    };
    if r.is_some() && std::fs::rename(&tmp, path).is_ok() { return Some(()); }
    let _ = std::fs::remove_file(&tmp);
    None
}

/// Iconos en el disco: «MBI1», ancho, alto y los píxeles (son pequeños: 16 KB).
fn icon_to_raw(l: &Level) -> Vec<u8> {
    let mut v = b"MBI1".to_vec();
    v.extend_from_slice(&l.w.to_le_bytes());
    v.extend_from_slice(&l.h.to_le_bytes());
    v.extend_from_slice(&l.px);
    v
}

fn icon_from_raw(b: &[u8]) -> Option<Thumb> {
    let (w, h) = (u32::from_le_bytes(b.get(4..8)?.try_into().ok()?), u32::from_le_bytes(b.get(8..12)?.try_into().ok()?));
    if b.get(..4)? != b"MBI1" || w == 0 || h == 0 || w > ICON || h > ICON || b.len() != 12 + (w * h * 4) as usize { return None; }
    Some(Thumb::new(vec![Level { w, h, px: b[12..].to_vec() }]))
}

// ================================================================ disco
fn dir() -> String { sys::config_dir() + "\\noticias_img" }

/// FNV-1a de 64 bits (nombre de fichero estable para cada imagen).
pub(crate) fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3))
}

fn file_of(w: &Want, ext: &str) -> String { format!("{}\\{:016x}.{ext}", dir(), hash(&w.key())) }

fn fresh(path: &str, secs: u64) -> bool {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < secs)
}

fn write_atomic(path: &str, b: &[u8]) -> bool {
    let tmp = format!("{path}.tmp");
    if std::fs::write(&tmp, b).is_ok() && std::fs::rename(&tmp, path).is_ok() { return true; }
    let _ = std::fs::remove_file(&tmp);
    false
}

/// Qué se borra del disco: lo caducado (o a medias) y, si aún se pasa del tope, lo más viejo.
/// Entrada: (nombre, bytes, segundos de antigüedad). Salida: nombres a borrar.
pub(crate) fn cleanup_plan(files: &[(String, u64, u64)], cap: u64) -> Vec<String> {
    let mut del = Vec::new();
    let mut keep: Vec<&(String, u64, u64)> = Vec::new();
    for f in files {
        let limit = if f.0.ends_with(".none") { FAIL_SECS } else if f.0.ends_with(".ico1") { KEEP_SECS * 2 } else { KEEP_SECS };
        if f.0.ends_with(".tmp") || f.2 >= limit { del.push(f.0.clone()); } else { keep.push(f); }
    }
    let mut total: u64 = keep.iter().map(|f| f.1).sum();
    keep.sort_by(|a, b| b.2.cmp(&a.2));
    for f in keep {
        if total <= cap { break; }
        total -= f.1;
        del.push(f.0.clone());
    }
    del
}

fn cleanup() {
    let Ok(rd) = std::fs::read_dir(dir()) else { return };
    let files: Vec<(String, u64, u64)> = rd.flatten().filter_map(|e| {
        let m = e.metadata().ok()?;
        if !m.is_file() { return None; }
        let age = m.modified().ok()?.elapsed().map(|d| d.as_secs()).unwrap_or(0);
        Some((e.file_name().to_string_lossy().into_owned(), m.len(), age))
    }).collect();
    for n in cleanup_plan(&files, DISK_CAP) { let _ = std::fs::remove_file(format!("{}\\{n}", dir())); }
}

// ================================================================ modo demo: imágenes inventadas
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] }
fn sstep(e0: f32, e1: f32, x: f32) -> f32 { let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
fn hash01(a: u32, b: u32) -> f32 { (hash(&format!("{a}:{b}")) % 10_000) as f32 / 10_000.0 }

/// (cielo arriba, cielo abajo, sol, tres capas de colinas de atrás adelante, sol x, sol y, radio)
type Pal = ([f32; 3], [f32; 3], [f32; 3], [[f32; 3]; 3], f32, f32, f32);
const PALS: [Pal; 6] = [
    ([0.16, 0.20, 0.36], [0.95, 0.66, 0.50], [1.0, 0.88, 0.70], [[0.36, 0.30, 0.44], [0.22, 0.19, 0.31], [0.11, 0.10, 0.18]], 0.68, 0.60, 0.09),
    ([0.55, 0.74, 0.88], [0.90, 0.93, 0.95], [1.0, 1.0, 0.97], [[0.42, 0.60, 0.72], [0.24, 0.43, 0.58], [0.12, 0.27, 0.40]], 0.24, 0.30, 0.07),
    ([0.74, 0.82, 0.78], [0.96, 0.94, 0.86], [1.0, 1.0, 0.94], [[0.50, 0.62, 0.55], [0.29, 0.43, 0.37], [0.14, 0.24, 0.20]], 0.80, 0.26, 0.06),
    ([0.04, 0.06, 0.15], [0.24, 0.21, 0.40], [0.96, 0.93, 0.84], [[0.16, 0.15, 0.30], [0.10, 0.10, 0.20], [0.06, 0.06, 0.12]], 0.78, 0.24, 0.05),
    ([0.97, 0.84, 0.68], [0.96, 0.70, 0.54], [1.0, 0.97, 0.88], [[0.88, 0.60, 0.45], [0.75, 0.47, 0.34], [0.56, 0.33, 0.25]], 0.30, 0.36, 0.10),
    ([0.40, 0.38, 0.64], [0.88, 0.72, 0.80], [1.0, 0.91, 0.93], [[0.56, 0.46, 0.67], [0.40, 0.32, 0.53], [0.24, 0.20, 0.36]], 0.50, 0.56, 0.12),
];

/// Un paisaje de `w`×`h` (cielo en degradado, sol con halo y tres capas de colinas; de noche, estrellas y
/// edificios con ventanas encendidas).
pub(crate) fn scene(n: u32, w: u32, h: u32) -> Vec<u8> {
    let (top, bot, sun, layers, sx, sy, sr) = PALS[(n % 6) as usize];
    let night = n % 6 == 3;
    let ar = w as f32 / h as f32;
    let ph = n as f32 * 1.7;
    let mut px = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let mut c = mix(top, bot, v.powf(0.9));
            // Sol (o luna) con halo
            let d = (((u - sx) * ar).powi(2) + (v - sy).powi(2)).sqrt();
            let glow = (-(d / (sr * 3.2)).powi(2)).exp() * 0.32;
            c = mix(c, sun, glow);
            c = mix(c, sun, 1.0 - sstep(sr - 1.2 / h as f32, sr + 1.2 / h as f32, d));
            if night && v < 0.6 {
                // Estrellas: pocas y finas
                let (cx, cy) = ((u * 90.0) as u32, (v * 60.0) as u32);
                if hash01(cx * 7 + n, cy) > 0.965 { c = mix(c, [1.0, 1.0, 1.0], 0.55 * (1.0 - v)); }
            }
            for (k, lc) in layers.iter().enumerate() {
                let kf = k as f32;
                let base = 0.55 + kf * 0.12;
                let amp = 0.10 - kf * 0.02;
                let f1 = 5.0 + kf * 3.0;
                let ridge = base + amp * ((u * f1 + ph + kf).sin() * 0.6 + (u * f1 * 2.3 + ph * 1.3 + kf * 2.0).sin() * 0.4);
                let mut cov = ((v - ridge) * h as f32 + 0.5).clamp(0.0, 1.0);
                let mut col = mix(*lc, [lc[0] * 0.7, lc[1] * 0.7, lc[2] * 0.7], ((v - ridge) * 3.0).clamp(0.0, 1.0));
                if night && k == 2 {
                    // Edificios en la capa de delante
                    let bx = (u * 26.0) as u32;
                    let top_b = 0.52 + hash01(bx, n) * 0.22;
                    cov = if v > top_b { 1.0 } else { 0.0 };
                    col = *lc;
                    let (wx, wy) = ((u * 26.0 * 5.0) as u32, (v * 70.0) as u32);
                    let inx = (u * 26.0 * 5.0).fract();
                    let iny = (v * 70.0).fract();
                    if v > top_b + 0.03 && inx > 0.3 && inx < 0.75 && iny > 0.3 && iny < 0.75 && hash01(wx, wy + n) > 0.62 { col = [1.0, 0.84, 0.55]; }
                }
                c = mix(c, col, cov);
            }
            let i = ((y * w + x) * 4) as usize;
            px[i] = (c[2].clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 1] = (c[1].clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 2] = (c[0].clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    px
}

fn demo_photo(n: u32) -> Thumb {
    let (w, h) = (BIG, BIG * 10 / 16);
    let levels = [1u32, 2, 4].iter().map(|d| Level { w: w / d, h: h / d, px: scene(n, w / d, h / d) }).collect();
    Thumb::new(levels)
}

/// Icono inventado de un medio de ejemplo: color de fondo y una forma blanca (aro, círculo, cuadrado o
/// triángulo), como un logotipo sencillo.
fn demo_icon(n: u32) -> Thumb {
    const BG: [[f32; 3]; 4] = [[0.66, 0.20, 0.22], [0.16, 0.27, 0.50], [0.13, 0.44, 0.42], [0.26, 0.26, 0.29]];
    let s = ICON;
    let bg = BG[(n % 4) as usize];
    let mut px = vec![0u8; (s * s * 4) as usize];
    let aa = 1.0 / s as f32;
    for y in 0..s {
        for x in 0..s {
            let (u, v) = ((x as f32 + 0.5) / s as f32 - 0.5, (y as f32 + 0.5) / s as f32 - 0.5);
            let r = (u * u + v * v).sqrt();
            // Distancia con signo a la forma (negativa dentro)
            let d = match n % 4 {
                0 => (r - 0.24).abs() - 0.075,
                1 => r - 0.25,
                2 => u.abs().max(v.abs()) - 0.21,
                _ => { let (px_, py) = (u.abs(), v + 0.06); (py * 0.5 + px_ * 0.866).max(-py) - 0.16 }
            };
            let k = 1.0 - sstep(-aa, aa, d);
            let c = mix(bg, [1.0, 1.0, 1.0], k);
            let i = ((y * s + x) * 4) as usize;
            px[i] = (c[2] * 255.0) as u8;
            px[i + 1] = (c[1] * 255.0) as u8;
            px[i + 2] = (c[0] * 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    Thumb::new(vec![Level { w: s, h: s, px }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tamanos_y_recortes() {
        // Foto apaisada normal: entera, a 560 de ancho
        assert_eq!(plan_size(1920, 1080, false), Some(((0, 0, 1920, 1080), 560, 315)));
        // Panorámica: se recorta a 2,2:1 por el centro
        let ((x, y, w, h), tw, th) = plan_size(4000, 1000, false).unwrap();
        assert_eq!((x, y, w, h), (900, 0, 2200, 1000));
        assert_eq!((tw, th), (560, 255));
        // Vertical: a 3:4, algo más por arriba que por abajo
        let ((x, y, w, h), _, _) = plan_size(600, 1200, false).unwrap();
        assert_eq!((x, w, h), (0, 600, 800));
        assert_eq!(y, 120);
        // Pequeña: no se amplía
        assert_eq!(plan_size(300, 200, false).map(|p| (p.1, p.2)), Some((300, 200)));
        // Píxel espía, logotipo minúsculo o un disparate: fuera
        for (w, h) in [(1, 1), (100, 60), (88, 31), (30_000, 900)] { assert_eq!(plan_size(w, h, false), None, "{w}x{h}"); }
        // Iconos: cuadrados, como mucho 64; por debajo de 24 no
        assert_eq!(plan_size(180, 180, true), Some(((0, 0, 180, 180), 64, 64)));
        assert_eq!(plan_size(32, 32, true), Some(((0, 0, 32, 32), 32, 32)));
        assert_eq!(plan_size(200, 100, true), Some(((50, 0, 100, 100), 64, 64)));
        assert_eq!(plan_size(16, 16, true), None);
        // Elegir tamaño: el más pequeño que cubre sin ampliar
        let t = Thumb::new(vec![Level { w: 560, h: 315, px: vec![] }, Level { w: 280, h: 157, px: vec![] }, Level { w: 140, h: 78, px: vec![] }]);
        assert_eq!(t.pick(72.0, 72.0), 2, "72×72 lo cubre la de 140×78");
        assert_eq!(t.pick(100.0, 100.0), 1, "100×100 ya necesita la de 280×157");
        assert_eq!(t.pick(255.0, 255.0), 0, "cuadrada de 255 necesita la grande (157 de alto no llega)");
        assert_eq!(t.pick(900.0, 500.0), 0, "más grande que todas: la mayor");
    }

    #[test]
    fn urls_que_se_piden() {
        assert!(fetchable("https://imagenes.20minutos.es/files/a.jpg"));
        assert!(fetchable("http://e00-elmundo.uecdn.es/a.jpg"));
        for bad in ["ftp://x.es/a.jpg", "javascript:alert(1)", "file:///C:/a.jpg", "https://192.168.1.1/a.jpg", "http://localhost/a.png", "https://x.es/a b.jpg", "https://user@x.es/a.jpg", "data:image/png;base64,AAA"] {
            assert!(!fetchable(bad), "{bad}");
        }
        assert!(image_type("image/jpeg") && image_type("image/webp; charset=binary") && image_type("") && image_type("application/octet-stream"));
        assert!(!image_type("text/html; charset=utf-8") && !image_type("application/json"));
        assert_eq!(resolve("//cdn.x.es/i.png", "https://www.x.es/a/b.html").as_deref(), Some("https://cdn.x.es/i.png"));
        assert_eq!(resolve("/favicon.png", "https://www.x.es/a/b.html").as_deref(), Some("https://www.x.es/favicon.png"));
        assert_eq!(resolve("img/i.png", "https://www.x.es/a/b.html?q=1").as_deref(), Some("https://www.x.es/a/img/i.png"));
        assert_eq!(resolve("https://otro.es/i.jpg", "https://www.x.es/").as_deref(), Some("https://otro.es/i.jpg"));
        assert_eq!(resolve("data:image/png;base64,AA", "https://www.x.es/"), None);
        assert_eq!(resolve("javascript:alert(1)", "https://www.x.es/").map(|u| u.starts_with("https://www.x.es/")), Some(true), "una ruta rara se queda en el mismo servidor");
    }

    #[test]
    fn og_image_e_iconos() {
        let html = r#"<html><head><meta name="twitter:image" content="https://x.es/tw.jpg"><META PROPERTY="og:image" CONTENT="/og.jpg"/><link rel="stylesheet" href="a.css">
<link rel="icon" type="image/png" sizes="32x32" Href="/fav32.png"><link rel="icon" sizes="96x96" href="/fav96.png"><link rel="apple-touch-icon-precomposed" sizes="180x180" href="https://x.es/touch.png">
<link rel="mask-icon" href="/m.svg"><link rel="icon" type="image/svg+xml" href="/i.svg"><link rel="shortcut icon" href="/favicon.ico"></head><body><meta property="og:image" content="https://x.es/cuerpo.jpg"></body></html>"#;
        assert_eq!(og_image(html, "https://www.x.es/noticia.html").as_deref(), Some("https://www.x.es/og.jpg"), "og:image antes que twitter:image; solo en la cabecera");
        assert_eq!(og_image("<head><meta name='twitter:image' content='https://x.es/t.jpg'></head>", "https://x.es/").as_deref(), Some("https://x.es/t.jpg"));
        assert_eq!(og_image("<head></head><meta property=og:image content=x>", "https://x.es/"), None);
        let v = icon_links(html, "https://www.x.es");
        assert_eq!(v, vec!["https://x.es/touch.png", "https://www.x.es/fav96.png", "https://www.x.es/fav32.png", "https://www.x.es/favicon.ico"]);
    }

    #[test]
    fn limpieza_del_disco() {
        let d = 86400;
        let files = vec![
            ("a.jpg".to_string(), 100, 2 * d), ("b.jpg".into(), 100, 8 * d), ("c.none".into(), 0, 2 * d), ("d.none".into(), 0, 60),
            ("e.ico1".into(), 16, 10 * d), ("f.jpg.tmp".into(), 50, 5), ("g.jpg".into(), 300, d), ("h.jpg".into(), 300, 60),
        ];
        let mut del = cleanup_plan(&files, 10_000);
        del.sort();
        assert_eq!(del, vec!["b.jpg", "c.none", "f.jpg.tmp"], "caducados y a medias; los iconos duran el doble");
        // Con tope: después, las más viejas hasta caber
        let mut del = cleanup_plan(&files, 500);
        del.sort();
        assert_eq!(del, vec!["a.jpg", "b.jpg", "c.none", "e.ico1", "f.jpg.tmp", "g.jpg"]);
        // Iconos en el disco: ida y vuelta, y lo corrupto no vale
        let l = Level { w: 2, h: 2, px: (0..16).collect() };
        let raw = icon_to_raw(&l);
        assert_eq!(icon_from_raw(&raw).unwrap().levels[0].px, l.px);
        assert!(icon_from_raw(&raw[..raw.len() - 1]).is_none());
        assert!(icon_from_raw(b"XXXX\x02\0\0\0\x02\0\0\0").is_none());
        assert_ne!(hash("p:https://a"), hash("i:https://a"));
    }

    #[test]
    fn demo_sin_red() {
        // Paisajes del tamaño pedido, opacos y distintos entre sí
        let a = scene(0, 64, 40);
        let b = scene(3, 64, 40);
        assert_eq!(a.len(), 64 * 40 * 4);
        assert!(a.chunks(4).all(|p| p[3] == 255));
        assert_ne!(a, b);
        let t = demo_photo(1);
        assert_eq!(t.levels.len(), 3);
        assert_eq!((t.levels[0].w, t.levels[0].h, t.levels[2].w), (560, 350, 140));
        assert_eq!(demo_icon(2).levels[0].w, ICON);
        assert!(!demo_icon(2).backdrop, "opaco: sin placa");
    }

    #[test]
    fn placa_para_logotipos_oscuros() {
        let px = |a: u8, v: u8| -> Vec<u8> { (0..16).flat_map(|i| if i < 8 { [0, 0, 0, 0] } else { [v, v, v, a] }).collect() };
        // Mitad transparente y lo dibujado negro: placa clara; blanco: sin placa (ya se ve sobre lo oscuro)
        assert!(needs_backdrop(&Level { w: 4, h: 4, px: px(255, 0) }));
        assert!(!needs_backdrop(&Level { w: 4, h: 4, px: px(255, 255) }));
        // Opaco del todo: sin placa
        assert!(!needs_backdrop(&Level { w: 2, h: 2, px: vec![10, 10, 10, 255].repeat(4) }));
    }
}
