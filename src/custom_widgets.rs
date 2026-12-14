//! User widgets: each `%APPDATA%\glassbar\widgets\<name>.json` manifest names a source and interval:
//!
//! ```json
//! {"titulo": "Compilaciones", "script": "ci.ps1", "cada": "1m"}
//! {"titulo": "Mi servidor", "url": "https://ejemplo.com/estado.json", "cada": "5m"}
//! ```
//!
//! The script (same folder) or URL returns JSON data; only `value` or `title` is required:
//!
//! ```json
//! {"title": "Build", "value": "12/12", "subtitle": "hace 3 min", "progress": 0.8,
//!  "link": "https://…", "items": [{"title": "tests", "value": "280"}]}
//! ```

use super::*;
use desk::{DFonts, Kind};
use deskw::{header, Widget};
use popup::Ui;
use std::sync::atomic::{AtomicBool, AtomicU64};

const PAD: f32 = 20.0;

pub fn carpeta() -> String { sys::config_dir() + "\\widgets" }

/// A parsed manifest.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifiesto { pub nombre: String, pub titulo: String, pub origen: Origen, pub cada: Duration }

#[derive(Clone, Debug, PartialEq)]
pub enum Origen { Script(String), Url(String) }

/// Data returned by a widget.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Datos { pub title: String, pub value: String, pub subtitle: String, pub progress: Option<f32>, pub link: Option<String>, pub items: Vec<(String, String)> }

#[derive(Clone)]
struct Card { m: Manifiesto, data: Option<Datos>, error: Option<String>, next_run: Instant }

static CARDS: Mutex<Vec<Card>> = Mutex::new(Vec::new());
static VERSION: AtomicU64 = AtomicU64::new(0);
static STARTED: AtomicBool = AtomicBool::new(false);

/// "30s", "5m", "1h" → duration (5 min if unparseable); never below 10 s.
fn parse_every(s: Option<&str>) -> Duration {
    let d = s.and_then(|t| {
        let t = t.trim();
        let (n, u) = t.split_at(t.find(|c: char| !c.is_ascii_digit())?);
        let n: u64 = n.parse().ok()?;
        Some(Duration::from_secs(n * match u { "s" => 1, "m" => 60, "h" => 3600, _ => return None }))
    }).unwrap_or(Duration::from_secs(300));
    d.max(Duration::from_secs(10))
}

/// `name` is the file name without ".json". The script must live in the same folder (no paths, no
/// "..\"); the URL must be http or https.
pub fn leer_manifiesto(name: &str, json: &str) -> Option<Manifiesto> {
    let title = deskdata::jstr(json, "titulo").or_else(|| deskdata::jstr(json, "title")).unwrap_or_else(|| name.to_string());
    let source = if let Some(s) = deskdata::jstr(json, "script") {
        if s.is_empty() || s.contains(['\\', '/', ':']) || s.starts_with('.') { return None; }
        Origen::Script(s)
    } else {
        let u = deskdata::jstr(json, "url")?;
        let l = u.to_ascii_lowercase();
        if !(l.starts_with("https://") || l.starts_with("http://")) { return None; }
        Origen::Url(u)
    };
    Some(Manifiesto { nombre: name.to_string(), titulo: title, origen: source, cada: parse_every(deskdata::jstr(json, "cada").or_else(|| deskdata::jstr(json, "every")).as_deref()) })
}

/// Splits out the `"items": […]` array so top-level fields aren't confused with nested ones.
fn split_items(json: &str) -> (String, Option<&str>) {
    let Some(i) = json.find("\"items\"") else { return (json.to_string(), None) };
    let Some(a) = json[i..].find('[').map(|k| i + k) else { return (json.to_string(), None) };
    let (mut depth, mut in_str, mut esc, mut end) = (0i32, false, false, json.len());
    for (k, c) in json[a..].char_indices() {
        if in_str { if esc { esc = false; } else if c == '\\' { esc = true; } else if c == '"' { in_str = false; } continue; }
        match c { '"' => in_str = true, '[' => depth += 1, ']' => { depth -= 1; if depth == 0 { end = a + k + 1; break; } } _ => {} }
    }
    (format!("{}{}", &json[..i], &json[end..]), Some(&json[a..end]))
}

/// Numeric JSON field (also when quoted).
fn num(obj: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\"");
    let i = obj.find(&k)? + k.len();
    let r = obj[i..].trim_start().strip_prefix(':')?.trim_start().trim_start_matches('"');
    let end = r.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).unwrap_or(r.len());
    r[..end].parse().ok()
}

/// String or number field (`"value": 12` equals `"value": "12"`).
fn text_field(obj: &str, key: &str) -> Option<String> {
    deskdata::jstr(obj, key).or_else(|| num(obj, key).map(|n| if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }))
}

pub fn leer_datos(json: &str) -> Option<Datos> {
    let (outer, items) = split_items(json);
    let d = Datos {
        title: text_field(&outer, "title").unwrap_or_default(),
        value: text_field(&outer, "value").unwrap_or_default(),
        subtitle: text_field(&outer, "subtitle").unwrap_or_default(),
        progress: num(&outer, "progress").map(|p| (p as f32).clamp(0.0, 1.0)),
        link: deskdata::jstr(&outer, "link").filter(|l| { let l = l.to_ascii_lowercase(); l.starts_with("https://") || l.starts_with("http://") }),
        items: items.map(|a| deskdata::json_objects(a).iter().filter_map(|o| Some((text_field(o, "title")?, text_field(o, "value").unwrap_or_default()))).take(12).collect()).unwrap_or_default(),
    };
    (!d.title.is_empty() || !d.value.is_empty()).then_some(d)
}

fn rescan(l: &mut Vec<Card>) -> bool {
    let mut ms: Vec<Manifiesto> = std::fs::read_dir(carpeta()).map(|rd| rd.flatten().filter_map(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        let name = n.strip_suffix(".json")?.to_string();
        let txt = std::fs::read_to_string(e.path()).ok()?;
        leer_manifiesto(&name, txt.trim_start_matches('\u{feff}'))
    }).collect()).unwrap_or_default();
    ms.sort_by(|a, b| a.nombre.cmp(&b.nombre));
    ms.truncate(12);
    let before: Vec<Manifiesto> = l.iter().map(|t| t.m.clone()).collect();
    if before == ms { return false; }
    let old = std::mem::take(l);
    *l = ms.into_iter().map(|m| match old.iter().find(|t| t.m == m) {
        Some(t) => t.clone(),
        None => Card { m, data: None, error: None, next_run: Instant::now() },
    }).collect();
    true
}

fn fetch_data(m: &Manifiesto) -> Result<Datos, String> {
    let txt = match &m.origen {
        Origen::Script(s) => {
            let path = format!("{}\\{s}", carpeta());
            let (prog, args) = crate::scripts::orden(&path);
            crate::scripts::ejecutar_con(&prog, &args, &carpeta(), 20)?
        }
        Origen::Url(u) => String::from_utf8_lossy(&crate::net::fetch(u).map_err(|f| f.message())?).to_string(),
    };
    leer_datos(&txt).ok_or_else(|| i18n::t("Sin «title» ni «value» en lo que devolvió").to_string())
}

pub fn empezar() {
    if STARTED.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let mut tick = 0u32;
        loop {
            let mut changed = false;
            if tick % 5 == 0 { changed |= rescan(&mut CARDS.lock().unwrap()); }
            tick = tick.wrapping_add(1);
            let due: Vec<Manifiesto> = CARDS.lock().unwrap().iter().filter(|t| Instant::now() >= t.next_run).map(|t| t.m.clone()).collect();
            for m in due {
                let r = fetch_data(&m);
                let mut l = CARDS.lock().unwrap();
                let Some(t) = l.iter_mut().find(|t| t.m == m) else { continue };
                t.next_run = Instant::now() + m.cada;
                match r { Ok(d) => { t.data = Some(d); t.error = None; } Err(e) => t.error = Some(e) }
                changed = true;
            }
            if changed { VERSION.fetch_add(1, Ordering::Relaxed); }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

pub fn abrir_carpeta() {
    let c = carpeta();
    if std::fs::create_dir_all(&c).is_ok() && std::fs::read_dir(&c).map(|mut d| d.next().is_none()).unwrap_or(false) {
        // A starter example (ignored while it ends in ".txt")
        let _ = std::fs::write(format!("{c}\\ejemplo.json.txt"), "{\"titulo\": \"Ejemplo\", \"script\": \"ejemplo.ps1\", \"cada\": \"30s\"}\r\n");
        let _ = std::fs::write(format!("{c}\\ejemplo.ps1"), "# Lo que escriba (JSON) sale en el widget «Widgets propios»\r\n$p = (Get-Date).Second / 60\r\n\"{`\"title`\": `\"Minuto`\", `\"value`\": `\"$(Get-Date -Format HH:mm)`\", `\"subtitle`\": `\"segundos`\", `\"progress`\": $p}\"\r\n");
    }
    sys::open(&c);
}

#[derive(Default)]
pub struct PropiosW { version: u64, cards: Vec<(String, Option<Datos>, Option<String>)>, page: usize, dot: f32, turned: Option<Instant>, hovering: bool }

impl PropiosW {
    fn sync(&mut self) -> bool {
        let v = VERSION.load(Ordering::Relaxed);
        if v == self.version && !self.cards.is_empty() { return false; }
        self.version = v;
        self.cards = CARDS.lock().unwrap().iter().map(|t| (t.m.titulo.clone(), t.data.clone(), t.error.clone())).collect();
        if self.page >= self.cards.len() { self.page = 0; }
        true
    }
    fn turn(&mut self, p: usize) { let n = self.cards.len().max(1); self.page = p % n; self.turned = Some(Instant::now()); }
}

impl Widget for PropiosW {
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        empezar();
        self.sync();
        let l = desk::lay(Kind::Custom);
        let (w, h) = (l.w, l.h);
        let Some((title, data, error)) = self.cards.get(self.page).cloned() else {
            header(ui, d, i18n::t("Widgets propios"), "", w);
            ui.glyph(&d.glyph_l, "\u{E943}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            ui.text_c(&ui.f.sub, i18n::t("Clic para abrir su carpeta"), w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 2);
            return;
        };
        let a = popup::ease_out((t / 0.5).clamp(0.0, 1.0));
        let n = self.cards.len();
        let (dim, white, faint) = (ui.dim.clone(), ui.white.clone(), ui.faint.clone());
        // Header: manifest title on the left, data title on the right
        let right_text = data.as_ref().map(|x| x.title.clone()).unwrap_or_default();
        header(ui, d, &fit(ui, &d.title, &title, w - 2.0 * PAD - if right_text.is_empty() { 0.0 } else { ui.p.width(&ui.f.sub, &right_text) + 12.0 }), &right_text, w);
        let footer = if n > 1 { 26.0 } else { 8.0 };
        match (&data, &error) {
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
                // Rows: title left, value right, as many as fit
                for (k, (ti, va)) in x.items.iter().enumerate() {
                    if y + 22.0 > h - footer { break; }
                    let ka = popup::ease_out(((t - 0.1 - 0.04 * k as f32) / 0.4).clamp(0.0, 1.0));
                    popup::push_alpha(ui.rt, ka);
                    let vw = ui.p.width(&ui.f.sub, va);
                    ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, ti, w - 2.0 * PAD - vw - 10.0), PAD, y, 22.0, &dim);
                    ui.text_r(&ui.f.sub, va, w - PAD, y, 22.0, &white);
                    unsafe { ui.rt.PopLayer(); }
                    y += 22.0;
                }
                if x.link.is_some() { ui.hit(rect(0.0, PAD + 26.0, w, h - footer), 1); }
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
                let link = self.cards.get(self.page)?.1.as_ref()?.link.clone()?;
                Some(Box::new(move || sys::open(&link)))
            }
            2 => Some(Box::new(abrir_carpeta)),
            i if i >= 10 => { self.turn((i - 10) as usize); None }
            _ => None,
        }
    }
    fn wheel(&mut self, d: i32) -> bool {
        let n = self.cards.len();
        if n < 2 { return false; }
        self.turn(if d > 0 { self.page + n - 1 } else { self.page + 1 });
        true
    }
    fn tick(&mut self) -> bool {
        let mut r = self.sync();
        // Auto-advance every 10 s
        if self.cards.len() > 1 && self.turned.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(10) { self.turn(self.page + 1); r = true; }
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
    fn manifest_parses_and_stays_in_folder() {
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
    fn nested_fields_dont_leak_to_top_level() {
        let d = leer_datos(r#"{"items": [{"title": "tests", "value": 280}, {"title": "lint", "value": "ok"}], "title": "Build", "value": "12/12", "progress": 0.8, "link": "https://x.com/a", "subtitle": "hace 3 min"}"#).unwrap();
        assert_eq!((d.title.as_str(), d.value.as_str(), d.subtitle.as_str()), ("Build", "12/12", "hace 3 min"));
        assert_eq!(d.progress, Some(0.8));
        assert_eq!(d.link.as_deref(), Some("https://x.com/a"));
        assert_eq!(d.items, vec![("tests".into(), "280".into()), ("lint".into(), "ok".into())]);
        assert_eq!(leer_datos(r#"{"value": 3.5, "link": "file:///C:/x.exe", "progress": 7}"#).map(|d| (d.value, d.link, d.progress)), Some(("3.5".into(), None, Some(1.0))));
        assert_eq!(leer_datos(r#"{"subtitle": "solo"}"#), None);
    }
}
