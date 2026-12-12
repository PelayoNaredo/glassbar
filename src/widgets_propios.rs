//! Widgets propios (de terceros): cada `%APPDATA%\glassbar\widgets\<nombre>.json` es un manifiesto que
//! dice de dónde salen los datos y cada cuánto:
//!
//! ```json
//! {"titulo": "Compilaciones", "script": "ci.ps1", "cada": "1m"}
//! {"titulo": "Mi servidor", "url": "https://ejemplo.com/estado.json", "cada": "5m"}
//! ```
//!
//! y el script (en la misma carpeta) o la dirección devuelven los datos, también en JSON:
//!
//! ```json
//! {"title": "Build", "value": "12/12", "subtitle": "hace 3 min", "progress": 0.8,
//!  "link": "https://…", "items": [{"title": "tests", "value": "280"}]}
//! ```
//!
//! El widget «Widgets propios» los enseña de uno en uno (la rueda o los puntos cambian; pasan solos cada
//! 10 s). Un clic abre `link` si es web. Todo opcional menos `value` o `title`.

use super::*;
use desk::{DFonts, Kind};
use deskw::{header, Widget};
use popup::Ui;
use std::sync::atomic::{AtomicBool, AtomicU64};

const PAD: f32 = 20.0;

pub fn carpeta() -> String { sys::config_dir() + "\\widgets" }

/// Un manifiesto ya leído.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifiesto { pub nombre: String, pub titulo: String, pub origen: Origen, pub cada: Duration }

#[derive(Clone, Debug, PartialEq)]
pub enum Origen { Script(String), Url(String) }

/// Lo que devuelve un widget.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Datos { pub title: String, pub value: String, pub subtitle: String, pub progress: Option<f32>, pub link: Option<String>, pub items: Vec<(String, String)> }

#[derive(Clone)]
struct Tarjeta { m: Manifiesto, datos: Option<Datos>, error: Option<String>, proxima: Instant }

static TARJETAS: Mutex<Vec<Tarjeta>> = Mutex::new(Vec::new());
static VER: AtomicU64 = AtomicU64::new(0);
static EMPEZADO: AtomicBool = AtomicBool::new(false);

// ---------------------------------------------------------------- lectura (puro)
/// «30s», «5m», «1h» → duración (5 min si no se entiende); nunca menos de 10 s.
fn cada(s: Option<&str>) -> Duration {
    let d = s.and_then(|t| {
        let t = t.trim();
        let (n, u) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let n: u64 = n.parse().ok()?;
        Some(Duration::from_secs(n * match u { "s" => 1, "m" => 60, "h" => 3600, _ => return None }))
    }).unwrap_or(Duration::from_secs(300));
    d.max(Duration::from_secs(10))
}

/// Un manifiesto (`nombre` es el del archivo, sin «.json»). El script ha de estar en la misma carpeta
/// (sin rutas: nada de «..\»); la dirección, http o https.
pub fn leer_manifiesto(nombre: &str, json: &str) -> Option<Manifiesto> {
    let titulo = deskdata::jstr(json, "titulo").or_else(|| deskdata::jstr(json, "title")).unwrap_or_else(|| nombre.to_string());
    let origen = if let Some(s) = deskdata::jstr(json, "script") {
        if s.is_empty() || s.contains(['\\', '/', ':']) || s.starts_with('.') { return None; }
        Origen::Script(s)
    } else {
        let u = deskdata::jstr(json, "url")?;
        let l = u.to_ascii_lowercase();
        if !(l.starts_with("https://") || l.starts_with("http://")) { return None; }
        Origen::Url(u)
    };
    Some(Manifiesto { nombre: nombre.to_string(), titulo, origen, cada: cada(deskdata::jstr(json, "cada").or_else(|| deskdata::jstr(json, "every")).as_deref()) })
}

/// Quita el array `"items": […]` de un JSON (para leer los campos de fuera sin confundirlos con los de dentro).
fn sin_items(json: &str) -> (String, Option<&str>) {
    let Some(i) = json.find("\"items\"") else { return (json.to_string(), None) };
    let Some(a) = json[i..].find('[').map(|k| i + k) else { return (json.to_string(), None) };
    let (mut depth, mut in_str, mut esc, mut fin) = (0i32, false, false, json.len());
    for (k, c) in json[a..].char_indices() {
        if in_str { if esc { esc = false; } else if c == '\\' { esc = true; } else if c == '"' { in_str = false; } continue; }
        match c { '"' => in_str = true, '[' => depth += 1, ']' => { depth -= 1; if depth == 0 { fin = a + k + 1; break; } } _ => {} }
    }
    (format!("{}{}", &json[..i], &json[fin..]), Some(&json[a..fin]))
}

/// Número JSON de un campo (también si viene como texto).
fn num(obj: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\"");
    let i = obj.find(&k)? + k.len();
    let r = obj[i..].trim_start().strip_prefix(':')?.trim_start().trim_start_matches('"');
    let fin = r.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(r.len());
    r[..fin].parse().ok()
}

/// Texto o número de un campo (`"value": 12` vale igual que `"value": "12"`).
fn texto(obj: &str, key: &str) -> Option<String> {
    deskdata::jstr(obj, key).or_else(|| num(obj, key).map(|n| if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }))
}

pub fn leer_datos(json: &str) -> Option<Datos> {
    let (fuera, items) = sin_items(json);
    let d = Datos {
        title: texto(&fuera, "title").unwrap_or_default(),
        value: texto(&fuera, "value").unwrap_or_default(),
        subtitle: texto(&fuera, "subtitle").unwrap_or_default(),
        progress: num(&fuera, "progress").map(|p| (p as f32).clamp(0.0, 1.0)),
        link: deskdata::jstr(&fuera, "link").filter(|l| { let l = l.to_ascii_lowercase(); l.starts_with("https://") || l.starts_with("http://") }),
        items: items.map(|a| deskdata::json_objects(a).iter().filter_map(|o| Some((texto(o, "title")?, texto(o, "value").unwrap_or_default()))).take(12).collect()).unwrap_or_default(),
    };
    (!d.title.is_empty() || !d.value.is_empty()).then_some(d)
}

// ---------------------------------------------------------------- hilo
fn buscar(l: &mut Vec<Tarjeta>) -> bool {
    let mut ms: Vec<Manifiesto> = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        let nombre = n.strip_suffix(".json")?.to_string();
        let txt = std::fs::read_to_string(e.path()).ok()?;
        leer_manifiesto(&nombre, txt.trim_start_matches('\u{feff}'))
    }).collect()).unwrap_or_default();
    ms.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    ms.truncate(12);
    let antes: Vec<Manifiesto> = l.iter().map(|t| t.m.clone()).collect();
    if antes == ms { return false; }
    let viejo = std::mem::take(l);
    *l = ms.into_iter().map(|m| match viejo.iter().find(|t| t.m == m) {
        Some(t) => t.clone(),
        None => Tarjeta { m, datos: None, error: None, proxima: Instant::now() },
    }).collect();
    true
}

fn traer(m: &Manifiesto) -> Result<Datos, String> {
    let txt = match &m.origen {
        Origen::Script(s) => {
            let ruta = format!("{}\\{s}", carpeta());
            let (prog, args) = crate::scripts::orden(&ruta);
            crate::scripts::ejecutar_con(&prog, &args, &carpeta(), 20)?
        }
        Origen::Url(u) => String::from_utf8_lossy(&crate::net::fetch(u).map_err(|f| f.message())?).to_string(),
    };
    leer_datos(&txt).ok_or_else(|| i18n::t("Sin «title» ni «value» en lo que devolvió").to_string())
}

pub fn empezar() {
    if EMPEZADO.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let mut vuelta = 0u32;
        loop {
            let mut cambio = false;
            if vuelta % 5 == 0 { cambio |= buscar(&mut TARJETAS.lock().unwrap()); }
            vuelta = vuelta.wrapping_add(1);
            let tocan: Vec<Manifiesto> = TARJETAS.lock().unwrap().iter().filter(|t| Instant::now() >= t.proxima).map(|t| t.m.clone()).collect();
            for m in tocan {
                let r = traer(&m);
                let mut l = TARJETAS.lock().unwrap();
                let Some(t) = l.iter_mut().find(|t| t.m == m) else { continue };
                t.proxima = Instant::now() + m.cada;
                match r { Ok(d) => { t.datos = Some(d); t.error = None; } Err(e) => t.error = Some(e) }
                cambio = true;
            }
            if cambio { VER.fetch_add(1, Ordering::Relaxed); }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

pub fn abrir_carpeta() {
    let c = carpeta();
    if std::fs::create_dir_all(&c).is_ok() && std::fs::read_dir(&c).map(|mut d| d.next().is_none()).unwrap_or(false) {
        // Un ejemplo para empezar (con «.txt» al final no se lee)
        let _ = std::fs::write(format!("{c}\\ejemplo.json.txt"), "{\"titulo\": \"Ejemplo\", \"script\": \"ejemplo.ps1\", \"cada\": \"30s\"}\r\n");
        let _ = std::fs::write(format!("{c}\\ejemplo.ps1"), "# Lo que escriba (JSON) sale en el widget «Widgets propios»\r\n$p = (Get-Date).Second / 60\r\n\"{`\"title`\": `\"Minuto`\", `\"value`\": `\"$(Get-Date -Format HH:mm)`\", `\"subtitle`\": `\"segundos`\", `\"progress`\": $p}\"\r\n");
    }
    sys::open(&c);
}

// ---------------------------------------------------------------- widget
#[derive(Default)]
pub struct PropiosW { ver: u64, cartas: Vec<(String, Option<Datos>, Option<String>)>, page: usize, dot: f32, turned: Option<Instant>, hovering: bool }

impl PropiosW {
    fn sync(&mut self) -> bool {
        let v = VER.load(Ordering::Relaxed);
        if v == self.ver && !self.cartas.is_empty() { return false; }
        self.ver = v;
        self.cartas = TARJETAS.lock().unwrap().iter().map(|t| (t.m.titulo.clone(), t.datos.clone(), t.error.clone())).collect();
        if self.page >= self.cartas.len() { self.page = 0; }
        true
    }
    fn turn(&mut self, p: usize) { let n = self.cartas.len().max(1); self.page = p % n; self.turned = Some(Instant::now()); }
}

impl Widget for PropiosW {
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        empezar();
        self.sync();
        let l = desk::lay(Kind::Custom);
        let (w, h) = (l.w, l.h);
        let Some((titulo, datos, error)) = self.cartas.get(self.page).cloned() else {
            header(ui, d, i18n::t("Widgets propios"), "", w);
            ui.glyph(&d.glyph_l, "\u{E943}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            ui.text_c(&ui.f.sub, i18n::t("Clic para abrir su carpeta"), w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 2);
            return;
        };
        let a = popup::ease_out((t / 0.5).clamp(0.0, 1.0));
        let n = self.cartas.len();
        let (dim, white, faint) = (ui.dim.clone(), ui.white.clone(), ui.faint.clone());
        // Cabecera: el título del manifiesto (y, a la derecha, el del dato)
        let derecha = datos.as_ref().map(|x| x.title.clone()).unwrap_or_default();
        header(ui, d, &fit(ui, &d.title, &titulo, w - 2.0 * PAD - if derecha.is_empty() { 0.0 } else { ui.p.width(&ui.f.sub, &derecha) + 12.0 }), &derecha, w);
        let pie = if n > 1 { 26.0 } else { 8.0 };
        match (&datos, &error) {
            (Some(x), _) => {
                let mut y = PAD + 30.0;
                if !x.value.is_empty() {
                    let big = (w - 2.0 * PAD) / ui.p.width(&d.huge, &x.value).max(1.0);
                    let sc = big.min(match l.sz { desk::Sz::Pequeno | desk::Sz::Alto => 1.0, desk::Sz::Extragrande => 2.0, _ => 1.4 });
                    let base = deskw::cur_transform(ui);
                    let m = Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: PAD - PAD * sc, M32: y - y * sc };
                    unsafe { ui.rt.SetTransform(&deskw::mul(&m, &base)); }
                    popup::push_alpha(ui.rt, a);
                    ui.text(&d.huge, &x.value, PAD, y, 44.0, &white);
                    unsafe { ui.rt.PopLayer(); ui.rt.SetTransform(&base); }
                    y += 44.0 * sc + 4.0;
                }
                if !x.subtitle.is_empty() {
                    ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &x.subtitle, w - 2.0 * PAD), PAD, y, 20.0, &dim);
                    y += 24.0;
                }
                if let Some(p) = x.progress {
                    let bw = w - 2.0 * PAD;
                    unsafe {
                        ui.rt.FillRoundedRectangle(&rrect(rect(PAD, y + 4.0, PAD + bw, y + 8.0), 2.0), &ui.track);
                        if p > 0.0 { ui.rt.FillRoundedRectangle(&rrect(rect(PAD, y + 4.0, PAD + (bw * p * a).max(4.0), y + 8.0), 2.0), &white); }
                    }
                    y += 18.0;
                }
                // Filas: título a la izquierda, valor a la derecha, las que quepan
                for (k, (ti, va)) in x.items.iter().enumerate() {
                    if y + 22.0 > h - pie { break; }
                    let ka = popup::ease_out(((t - 0.1 - 0.04 * k as f32) / 0.4).clamp(0.0, 1.0));
                    popup::push_alpha(ui.rt, ka);
                    let vw = ui.p.width(&ui.f.sub, va);
                    ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, ti, w - 2.0 * PAD - vw - 10.0), PAD, y, 22.0, &dim);
                    ui.text_r(&ui.f.sub, va, w - PAD, y, 22.0, &white);
                    unsafe { ui.rt.PopLayer(); }
                    y += 22.0;
                }
                if x.link.is_some() { ui.hit(rect(0.0, PAD + 26.0, w, h - pie), 1); }
            }
            (None, Some(e)) => {
                ui.glyph(&d.glyph_m, "\u{E7BA}", PAD, PAD + 34.0, 24.0, 24.0, &faint);
                ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, e, w - 2.0 * PAD - 32.0), PAD + 32.0, PAD + 34.0, 24.0, &dim);
            }
            (None, None) => { ui.text(&ui.f.sub, i18n::t("Leyendo…"), PAD, PAD + 34.0, 24.0, &dim); }
        }
        if n > 1 {
            approach(&mut self.dot, self.page as f32, dt, 0.09);
            crate::news::page_dots(ui, n, self.dot, w / 2.0, h - 14.0);
        }
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        if right { return None; }
        match id? {
            1 => {
                let link = self.cartas.get(self.page)?.1.as_ref()?.link.clone()?;
                Some(Box::new(move || sys::open(&link)))
            }
            2 => Some(Box::new(abrir_carpeta)),
            i if i >= 10 => { self.turn((i - 10) as usize); None }
            _ => None,
        }
    }
    fn wheel(&mut self, d: i32) -> bool {
        let n = self.cartas.len();
        if n < 2 { return false; }
        self.turn(if d > 0 { self.page + n - 1 } else { self.page + 1 });
        true
    }
    fn tick(&mut self) -> bool {
        let mut r = self.sync();
        // Pasa sola cada 10 s
        if self.cartas.len() > 1 && self.turned.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(10) { self.turn(self.page + 1); r = true; }
        r
    }
    fn layouts(&self) -> bool { true }
    fn animating(&self, t: f32) -> bool { t < 1.0 || (self.dot - self.page as f32).abs() > 0.01 }
}

fn fit(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String {
    if ui.p.width(f, s) <= maxw { return s.to_string(); }
    let mut cs: Vec<char> = s.chars().collect();
    while !cs.is_empty() {
        cs.pop();
        let t = cs.iter().collect::<String>().trim_end().to_string() + "…";
        if ui.p.width(f, &t) <= maxw { return t; }
    }
    String::new()
}

fn approach(x: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    let d = target - *x;
    if d.abs() < 0.001 { *x = target; return false; }
    *x += d * (1.0 - (-dt / tau).exp());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_manifiesto_se_lee_y_no_sale_de_su_carpeta() {
        let m = leer_manifiesto("ci", r#"{"titulo": "Compilaciones", "script": "ci.ps1", "cada": "1m"}"#).unwrap();
        assert_eq!((m.titulo.as_str(), &m.origen, m.cada), ("Compilaciones", &Origen::Script("ci.ps1".into()), Duration::from_secs(60)));
        let m = leer_manifiesto("srv", r#"{"url": "https://ejemplo.com/e.json"}"#).unwrap();
        assert_eq!((m.titulo.as_str(), m.cada), ("srv", Duration::from_secs(300)));
        assert_eq!(leer_manifiesto("x", r#"{"script": "..\\otro.ps1"}"#), None);
        assert_eq!(leer_manifiesto("x", r#"{"script": "C:/Windows/x.exe"}"#), None);
        assert_eq!(leer_manifiesto("x", r#"{"url": "file:///C:/x"}"#), None);
        assert_eq!(leer_manifiesto("x", r#"{"url": "https://e.com", "cada": "1s"}"#).unwrap().cada, Duration::from_secs(10));
    }

    #[test]
    fn los_datos_no_confunden_los_de_dentro_con_los_de_fuera() {
        let d = leer_datos(r#"{"items": [{"title": "tests", "value": 280}, {"title": "lint", "value": "ok"}], "title": "Build", "value": "12/12", "progress": 0.8, "link": "https://x.com/a", "subtitle": "hace 3 min"}"#).unwrap();
        assert_eq!((d.title.as_str(), d.value.as_str(), d.subtitle.as_str()), ("Build", "12/12", "hace 3 min"));
        assert_eq!(d.progress, Some(0.8));
        assert_eq!(d.link.as_deref(), Some("https://x.com/a"));
        assert_eq!(d.items, vec![("tests".into(), "280".into()), ("lint".into(), "ok".into())]);
        assert_eq!(leer_datos(r#"{"value": 3.5, "link": "file:///C:/x.exe", "progress": 7}"#).map(|d| (d.value, d.link, d.progress)), Some(("3.5".into(), None, Some(1.0))));
        assert_eq!(leer_datos(r#"{"subtitle": "solo"}"#), None);
    }
}
