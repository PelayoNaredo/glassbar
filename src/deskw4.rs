//! Widgets de la tanda 11: notas adhesivas (y su diseño «Frase del día»), enlaces, hábitos, batería,
//! red, tiempo de pantalla y GitHub. Todos son responsive (maquetan con `desk::lay`). Lo que se guarda
//! por usuario va en `sys::config_dir()`; en el modo demo enseñan datos inventados.

use super::*;
use desk::{DFonts, Kind, Sz};
use deskw::{header, Widget};
use popup::Ui;
use std::rc::Rc;
use std::time::SystemTime;

const PAD: f32 = 20.0;

// ---------------------------------------------------------------- utilidades comunes
/// Entrada escalonada: 0 hasta `delay`, luego sube en `dur` segundos.
fn ez(t: f32, delay: f32, dur: f32) -> f32 { popup::ease_out(((t - delay) / dur).clamp(0.0, 1.0)) }

fn ellipse(x: f32, y: f32, r: f32) -> D2D1_ELLIPSE { D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r } }

/// Avance suave hacia `target`. true mientras se mueve.
fn approach(x: &mut f32, target: f32, dt: f32, tau: f32) -> bool {
    if (target - *x).abs() < 0.002 { *x = target; return false; }
    *x += (target - *x) * (1.0 - (-dt / tau).exp());
    true
}

/// Texto recortado con «…» para que quepa en `maxw`.
fn fit(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> String {
    if ui.p.width(f, s) <= maxw { return s.to_string(); }
    let mut cs: Vec<char> = s.chars().collect();
    while !cs.is_empty() {
        cs.pop();
        let t = cs.iter().collect::<String>().trim_end().to_string() + "…";
        if ui.p.width(f, &t) <= maxw { return t; }
    }
    "…".into()
}

/// Parte `s` en líneas que caben en `maxw` (por palabras; una palabra más larga que la línea se corta).
/// Una línea vacía da una fila vacía.
fn wrap(ui: &Ui, f: &IDWriteTextFormat, s: &str, maxw: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if ui.p.width(f, &cand) <= maxw { cur = cand; continue; }
        if !cur.is_empty() { out.push(std::mem::take(&mut cur)); }
        if ui.p.width(f, word) <= maxw { cur = word.to_string(); continue; }
        let mut piece = String::new();
        for ch in word.chars() {
            let mut c2 = piece.clone();
            c2.push(ch);
            if ui.p.width(f, &c2) > maxw && !piece.is_empty() { out.push(std::mem::replace(&mut piece, ch.to_string())); } else { piece = c2; }
        }
        cur = piece;
    }
    out.push(cur);
    out
}

fn mtime(p: &str) -> Option<SystemTime> { std::fs::metadata(p).and_then(|m| m.modified()).ok() }

/// Escribe de forma atómica (nunca queda un archivo a medias).
fn write_atomic(path: &str, txt: &str) {
    let _ = std::fs::create_dir_all(sys::config_dir());
    let tmp = format!("{path}.tmp");
    if std::fs::write(&tmp, txt).is_ok() { let _ = std::fs::rename(&tmp, path); }
}

/// Abre un archivo de la carpeta de configuración en el editor por defecto (si no existe, lo crea con `example`).
fn open_cfg_file(path: String, example: String) {
    if std::fs::metadata(&path).is_err() { write_atomic(&path, &example); }
    sys::open(&path);
}

/// Fuentes propias de estos widgets: se crean una vez por hilo con la fábrica del lienzo.
struct NFonts { body: IDWriteTextFormat, quote: [IDWriteTextFormat; 4], mark: IDWriteTextFormat }
thread_local! { static NF: std::cell::OnceCell<Rc<NFonts>> = const { std::cell::OnceCell::new() }; }

fn nfonts(ui: &Ui) -> Rc<NFonts> {
    NF.with(|c| c.get_or_init(|| {
        let dw = ui.p.dw;
        Rc::new(NFonts {
            body: make_format(dw, FONT, 14.0, DWRITE_FONT_WEIGHT_NORMAL),
            quote: [26.0, 21.0, 17.0, 14.0].map(|s| make_format(dw, FONT, s, DWRITE_FONT_WEIGHT_LIGHT)),
            mark: make_format(dw, FONT, 64.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        })
    }).clone())
}

// ================================================================ notas adhesivas
fn notes_path() -> String { sys::config_dir() + "\\notas.txt" }

fn demo_note() -> String {
    if desk::shot_empty() { return String::new(); }
    [
        i18n::t("Ideas para el finde"),
        i18n::t("- Ruta por la sierra si no llueve"),
        i18n::t("- Probar la panadería nueva de la plaza"),
        i18n::t("- Terminar el libro de Ana"),
        "",
        i18n::t("Recordar: la llave del trastero está en el cajón de la entrada."),
    ].join("\n")
}

/// Una fila ya partida de la nota: título (la primera línea), texto, viñeta o hueco.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Line { Title, Body, Bullet, Cont, Gap }

/// Filas de la nota, partidas para un ancho `maxw`. La primera línea con texto es el título; las que
/// empiezan por «- », «* » o «• » son viñetas (sus líneas de continuación van sangradas).
fn note_rows(ui: &Ui, f_title: &IDWriteTextFormat, f_body: &IDWriteTextFormat, text: &str, maxw: f32) -> Vec<(Line, String)> {
    let mut out = Vec::new();
    let mut titled = false;
    for raw in text.lines() {
        let l = raw.trim_end();
        if l.trim().is_empty() { if titled { out.push((Line::Gap, String::new())); } continue; }
        if !titled {
            titled = true;
            out.push((Line::Title, fit(ui, f_title, l.trim(), maxw)));
            continue;
        }
        let t = l.trim_start();
        let bullet = ["- ", "* ", "• "].iter().find_map(|p| t.strip_prefix(p));
        match bullet {
            Some(rest) => for (i, s) in wrap(ui, f_body, rest.trim(), maxw - 14.0).into_iter().enumerate() { out.push((if i == 0 { Line::Bullet } else { Line::Cont }, s)); },
            None => for s in wrap(ui, f_body, t, maxw) { out.push((Line::Body, s)); },
        }
    }
    // Sin huecos al final
    while out.last().is_some_and(|r| r.0 == Line::Gap) { out.pop(); }
    out
}

fn row_h(l: Line) -> f32 { match l { Line::Title => 28.0, Line::Gap => 10.0, _ => 21.0 } }

#[derive(Default)]
pub struct NotesW { text: String, loaded: bool, mtime: Option<SystemTime>, changed: Option<Instant>, scroll: f32, scroll_to: f32, max_scroll: f32, moving: bool }

impl NotesW {
    fn load(&mut self) {
        let t = if sys::demo() { demo_note() } else { std::fs::read_to_string(notes_path()).unwrap_or_default() };
        let t = t.replace("\r\n", "\n").trim_start_matches('\u{feff}').trim_end().to_string();
        if self.loaded && t != self.text { self.changed = Some(Instant::now()); self.scroll_to = 0.0; }
        self.text = t;
        self.mtime = mtime(&notes_path());
        self.loaded = true;
    }
}

impl Widget for NotesW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Notes);
        let (w, h) = (l.w, l.h);
        if !self.loaded { self.load(); }
        let nf = nfonts(ui);
        // Tras cambiar el archivo, la nota vuelve a entrar con su animación
        let t = self.changed.map(|c| c.elapsed().as_secs_f32()).unwrap_or(t);
        if self.text.is_empty() {
            let k = ez(t, 0.05, 0.5);
            popup::push_alpha(ui.rt, k);
            if l.sz != Sz::Pequeno { header(ui, d, i18n::t("Notas"), "", w); }
            ui.glyph(&d.glyph_l, "\u{E70B}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Clic: escribir") } else { i18n::t("Clic para escribir una nota") };
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(0.0, 0.0, w, h), 1);
            self.moving = false;
            return;
        }
        // En los tamaños anchos, si no cabe en una columna, sigue en la de al lado
        let (top, bottom) = (PAD - 4.0, h - PAD + 4.0);
        let gapc = 2.0 * PAD;
        let mut cols = 1;
        let mut colw = w - 2.0 * PAD;
        let mut rows = note_rows(ui, &d.title, &nf.body, &self.text, colw);
        let mut total: f32 = rows.iter().map(|r| row_h(r.0)).sum();
        if total > bottom - top && matches!(l.sz, Sz::Banda | Sz::Extragrande) {
            cols = 2;
            colw = (w - 2.0 * PAD - gapc) / 2.0;
            rows = note_rows(ui, &d.title, &nf.body, &self.text, colw);
            total = rows.iter().map(|r| row_h(r.0)).sum();
        }
        // Una columna: si no cabe, se pasa con la rueda
        self.max_scroll = if cols == 1 { (total - (bottom - top)).max(0.0) } else { 0.0 };
        self.scroll_to = self.scroll_to.clamp(0.0, self.max_scroll);
        let mut moving = approach(&mut self.scroll, self.scroll_to, dt, 0.09);
        unsafe { ui.rt.PushAxisAlignedClip(&rect(0.0, top - 2.0, w, bottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); }
        let (mut col, mut y) = (0usize, top - self.scroll);
        let mut cut = false;
        for (i, (kind, s)) in rows.iter().enumerate() {
            let rh = row_h(*kind);
            if cols > 1 && y + rh > bottom {
                col += 1;
                y = top;
                if col >= cols { cut = true; break; }
                if *kind == Line::Gap { continue; }
            }
            let x0 = PAD + col as f32 * (colw + gapc);
            if y + rh >= top - 4.0 && y <= bottom {
                let k = ez(t, 0.05 + 0.035 * i.min(14) as f32, 0.45);
                popup::push_alpha(ui.rt, k);
                let dy = 5.0 * (1.0 - k);
                match kind {
                    Line::Title => ui.text(&d.title, s, x0, y + dy, rh - 4.0, &ui.white),
                    Line::Body => ui.text(&nf.body, s, x0, y + dy, rh, &ui.wa(0.86)),
                    Line::Bullet => {
                        unsafe { ui.rt.FillEllipse(&ellipse(x0 + 4.0, y + dy + rh / 2.0 + 0.5, 2.2), &ui.dim); }
                        ui.text(&nf.body, s, x0 + 14.0, y + dy, rh, &ui.wa(0.86));
                    }
                    Line::Cont => ui.text(&nf.body, s, x0 + 14.0, y + dy, rh, &ui.wa(0.86)),
                    Line::Gap => {}
                }
                unsafe { ui.rt.PopLayer(); }
            }
            y += rh;
        }
        unsafe { ui.rt.PopAxisAlignedClip(); }
        // Lo que no cabe (o lo que queda debajo, con la rueda): una marca discreta abajo a la derecha
        if cut || (self.max_scroll > 0.0 && self.scroll < self.max_scroll - 1.0) { ui.text_r(&ui.f.sub, "…", w - PAD, h - PAD - 2.0, 16.0, &ui.dim); }
        ui.hit(rect(0.0, 0.0, w, h), 1);
        moving |= self.changed.is_some_and(|c| c.elapsed().as_secs_f32() < 1.2);
        self.moving = moving;
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        // Clic: abre notas.txt en el editor de siempre (el widget lo relee al guardar)
        if right || id != Some(1) || sys::demo() { return None; }
        Some(Box::new(|| open_cfg_file(notes_path(), String::new())))
    }
    fn wheel(&mut self, d: i32) -> bool {
        if self.max_scroll <= 0.0 { return false; }
        self.scroll_to = (self.scroll_to - d as f32 / 120.0 * 42.0).clamp(0.0, self.max_scroll);
        self.moving = true;
        true
    }
    fn tick(&mut self) -> bool {
        if sys::demo() || !self.loaded || self.moving { return false; }
        if mtime(&notes_path()) != self.mtime { self.load(); return true; }
        false
    }
    fn animating(&self, t: f32) -> bool { t < 1.3 || self.moving }
    fn smooth(&self) -> bool { self.moving }
    fn frame_ms(&self) -> u32 { 16 }
}

// ================================================================ enlaces y carpetas
fn links_path() -> String { sys::config_dir() + "\\enlaces.txt" }

/// Qué es cada destino (para el glifo cuando no hay icono del sistema).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Dest { Web, Mail, Folder, File, App }

/// «Nombre = destino» por línea (las que empiezan por «#» son comentarios). Sin nombre, el del destino.
fn parse_links(s: &str) -> Vec<(String, String)> {
    s.lines().filter_map(|l| {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') { return None; }
        let (name, dest) = match l.split_once('=') {
            // (una URL con «=» en la consulta y sin nombre: todo es el destino)
            Some((n, d)) if !n.contains("://") => (n.trim().to_string(), d.trim().to_string()),
            _ => (String::new(), l.to_string()),
        };
        if dest.is_empty() { return None; }
        // Sin nombre: el servidor de una web o lo último de la ruta
        let name = if !name.is_empty() { name } else if let Some((_, r)) = dest.split_once("://") {
            r.split(['/', '?', '#']).next().unwrap_or(r).trim_start_matches("www.").to_string()
        } else { dest.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(&dest).to_string() };
        Some((name, dest))
    }).collect()
}

/// Expande `%VARIABLES%` y `~` al principio (la carpeta del usuario).
fn expand(s: &str) -> String {
    let s = match s.strip_prefix('~') { Some(r) => std::env::var("USERPROFILE").unwrap_or_default() + r, None => s.to_string() };
    let mut out = String::new();
    let mut rest = s.as_str();
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%') {
            Some(b) if b > 0 => match std::env::var(&after[..b]) {
                Ok(v) => { out.push_str(&v); rest = &after[b + 1..]; }
                Err(_) => { out.push_str(&rest[a..a + b + 2]); rest = &after[b + 1..]; }
            },
            _ => { out.push('%'); rest = after; }
        }
    }
    out.push_str(rest);
    out
}

fn dest_kind(d: &str) -> Dest {
    let low = d.to_ascii_lowercase();
    if low.starts_with("mailto:") { return Dest::Mail; }
    if low.contains("://") || low.starts_with("www.") { return Dest::Web; }
    if low.ends_with(".exe") || low.ends_with(".lnk") || low.starts_with("shell:appsfolder") || !d.contains(['\\', '/']) { return Dest::App; }
    if d.ends_with(['\\', '/']) || std::path::Path::new(d).is_dir() { Dest::Folder } else { Dest::File }
}

fn dest_glyph(k: Dest) -> &'static str {
    match k { Dest::Web => "\u{E774}", Dest::Mail => "\u{E715}", Dest::Folder => "\u{E8B7}", Dest::File => "\u{E8A5}", Dest::App => "\u{ECAA}" }
}

/// Lo que se le pasa al shell para el icono: la ruta, o la del ejecutable si solo es un nombre («notepad.exe»).
fn icon_target(d: &str) -> Option<String> {
    match dest_kind(d) {
        Dest::Web | Dest::Mail => None,
        Dest::App if !d.contains(['\\', '/']) && !d.to_ascii_lowercase().starts_with("shell:") => {
            let exe = if d.to_ascii_lowercase().ends_with(".exe") { d.to_string() } else { format!("{d}.exe") };
            let sys32 = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()) + "\\System32\\" + &exe;
            std::path::Path::new(&sys32).exists().then_some(sys32)
        }
        _ => Some(d.to_string()),
    }
}

const LINK_ICON_PX: u32 = 64;
/// Iconos del sistema ya leídos (por destino): None = no tiene, se usa el glifo.
static LINK_ICONS: Mutex<Option<HashMap<String, Option<Arc<Vec<u8>>>>>> = Mutex::new(None);
static LINK_ASK: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LINK_THREAD: std::sync::Once = std::sync::Once::new();

/// Pide los iconos de estos destinos al hilo que los lee (con COM, fuera del hilo de los widgets).
fn ask_icons(dests: &[String]) {
    {
        let have = LINK_ICONS.lock().unwrap();
        let mut ask = LINK_ASK.lock().unwrap();
        for d in dests { if !have.as_ref().is_some_and(|m| m.contains_key(d)) && !ask.contains(d) { ask.push(d.clone()); } }
        if ask.is_empty() { return; }
    }
    LINK_THREAD.call_once(|| { std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        loop {
            let next = LINK_ASK.lock().unwrap().pop();
            let Some(d) = next else { std::thread::sleep(Duration::from_millis(300)); continue };
            let px = icon_target(&d).and_then(|p| crate::dock::shell::icon(&p, LINK_ICON_PX)).map(Arc::new);
            LINK_ICONS.lock().unwrap().get_or_insert_with(HashMap::new).insert(d, px);
        }
    }); });
}

fn demo_links() -> Vec<(String, String)> {
    if desk::shot_empty() { return Vec::new(); }
    [("Correo", "mailto:"), ("Glassbar", "https://github.com"), ("Descargas", "C:\\Demo\\"), ("Proyectos", "C:\\Demo\\Proyectos\\"), ("Presupuesto.xlsx", "C:\\Demo\\Presupuesto.xlsx"),
     ("Calculadora", "calc"), ("Música", "C:\\Demo\\Música\\"), ("Noticias", "https://news.google.com"), ("Fotos", "C:\\Demo\\Fotos\\"), ("Terminal", "wt"), ("Notas.txt", "C:\\Demo\\Notas.txt"), ("Mapas", "https://maps.google.com")]
        .iter().map(|(n, d)| (i18n::t(n).to_string(), d.to_string())).collect()
}

fn links_example() -> String {
    format!("{}\n{} = %USERPROFILE%\\Downloads\n{} = %USERPROFILE%\\Documents\nGlassbar = https://github.com/PelayoNaredo/glassbar\n{} = notepad.exe\n",
        i18n::t("# Un enlace por línea: Nombre = destino (web, carpeta, archivo o app)"), i18n::t("Descargas"), i18n::t("Documentos"), i18n::t("Bloc de notas"))
}

/// Tamaño de cada acceso (placa del icono) y de su celda en cada tamaño del widget.
fn link_cell(sz: Sz) -> (f32, f32, f32) {
    // (lado de la placa, ancho de celda, alto de celda)
    match sz { Sz::Pequeno => (44.0, 62.0, 64.0), _ => (52.0, 80.0, 80.0) }
}

#[derive(Default)]
pub struct LinksW { links: Vec<(String, String)>, loaded: bool, mtime: Option<SystemTime>, bmps: HashMap<String, ID2D1Bitmap>, rt: crate::RtKey, waiting: bool }

impl LinksW {
    fn load(&mut self) {
        self.links = if sys::demo() { demo_links() } else { parse_links(&std::fs::read_to_string(links_path()).unwrap_or_default()) }
            .into_iter().map(|(n, d)| (n, if sys::demo() { d } else { expand(&d) })).collect();
        self.mtime = mtime(&links_path());
        self.loaded = true;
        self.bmps.clear();
        if !sys::demo() { ask_icons(&self.links.iter().map(|l| l.1.clone()).collect::<Vec<_>>()); self.waiting = true; }
    }
}

impl Widget for LinksW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::Links);
        let (w, h) = (l.w, l.h);
        if !self.loaded { self.load(); }
        if self.rt.fresh(ui.rt) { self.bmps.clear(); }
        if self.links.is_empty() {
            if l.sz != Sz::Pequeno { header(ui, d, i18n::t("Enlaces"), "", w); }
            ui.glyph(&d.glyph_l, "\u{E71B}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Clic: añadir") } else { i18n::t("Clic para añadir enlaces y carpetas") };
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 1);
            return;
        }
        let (plate, cw, ch) = link_cell(l.sz);
        let pad = if l.sz == Sz::Pequeno { 12.0 } else { 16.0 };
        let cols = (((w - 2.0 * pad) / cw).floor() as usize).max(1);
        let rows = (((h - 2.0 * pad) / ch).floor() as usize).max(1);
        // Repartidas a lo ancho y a lo alto (como la pantalla de inicio de un móvil)
        let gx = (w - 2.0 * pad - cols as f32 * cw) / cols as f32;
        let gy = (h - 2.0 * pad - rows as f32 * ch) / rows as f32;
        let icons = LINK_ICONS.lock().unwrap().clone().unwrap_or_default();
        self.waiting = !sys::demo() && self.links.iter().any(|(_, dd)| !icons.contains_key(dd));
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        for (i, (name, dest)) in self.links.iter().take(cols * rows).enumerate() {
            let (c, r) = (i % cols, i / cols);
            let x = pad + c as f32 * (cw + gx) + gx / 2.0;
            let y = pad + r as f32 * (ch + gy) + gy / 2.0;
            let id = 100 + i as u32;
            let k = ez(t, 0.05 + 0.03 * i as f32, 0.45);
            let hk = ui.heat(id);
            let (cx, py) = (x + cw / 2.0, y + 2.0);
            let base = { let mut m = Matrix3x2::default(); unsafe { ui.rt.GetTransform(&mut m); } m };
            let sc = (0.85 + 0.15 * k) * (1.0 + 0.05 * hk) * (1.0 - 0.08 * desk::press(id));
            let m = Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: cx * (1.0 - sc), M32: (py + plate / 2.0) * (1.0 - sc) };
            let mm = Matrix3x2 {
                M11: m.M11 * base.M11, M12: m.M11 * base.M12, M21: m.M22 * base.M21, M22: m.M22 * base.M22,
                M31: m.M31 * base.M11 + m.M32 * base.M21 + base.M31, M32: m.M31 * base.M12 + m.M32 * base.M22 + base.M32,
            };
            popup::push_alpha(ui.rt, k);
            unsafe {
                ui.rt.SetTransform(&mm);
                ui.rt.FillRoundedRectangle(&rrect(rect(cx - plate / 2.0, py, cx + plate / 2.0, py + plate), plate * 0.26), &ui.wa(0.10 + 0.08 * hk));
            }
            let isz = plate * 0.62;
            let bmp = match icons.get(dest) {
                Some(Some(px)) => {
                    if !self.bmps.contains_key(dest) {
                        if let Ok(b) = unsafe { ui.rt.CreateBitmap(D2D_SIZE_U { width: LINK_ICON_PX, height: LINK_ICON_PX }, Some(px.as_ptr() as _), LINK_ICON_PX * 4, &bp) } { self.bmps.insert(dest.clone(), b); }
                    }
                    self.bmps.get(dest).cloned()
                }
                _ => None,
            };
            match bmp {
                Some(b) => unsafe { ui.rt.DrawBitmap(&b, Some(&rect(cx - isz / 2.0, py + (plate - isz) / 2.0, cx + isz / 2.0, py + (plate + isz) / 2.0)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); },
                None => ui.glyph(&d.glyph_l, dest_glyph(dest_kind(dest)), cx - plate / 2.0, py, plate, plate, &ui.white),
            }
            unsafe { ui.rt.SetTransform(&base); }
            ui.text_c(&ui.f.sub, &fit(ui, &ui.f.sub, name, cw - 4.0), cx, py + plate + 3.0, 18.0, &ui.wa(0.9));
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(x, y, x + cw, y + ch), id);
        }
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        let id = id?;
        if sys::demo() { return None; }
        // Clic derecho en un acceso (o clic en el widget vacío): editar enlaces.txt
        if right || id == 1 {
            if right && id == 1 { return None; }
            return Some(Box::new(|| open_cfg_file(links_path(), links_example())));
        }
        let (_, dest) = self.links.get((id - 100) as usize)?.clone();
        let dest = if dest.to_ascii_lowercase().starts_with("www.") { format!("https://{dest}") } else { dest };
        Some(Box::new(move || sys::open(&dest)))
    }
    fn tick(&mut self) -> bool {
        if sys::demo() || !self.loaded { return false; }
        if mtime(&links_path()) != self.mtime { self.load(); return true; }
        // Mientras llegan los iconos del sistema
        self.waiting
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 }
}

// ================================================================ frase del día (diseño de Notas)
/// Frases de dominio público (autores fallecidos hace mucho), sin red: una por día.
const QUOTES: [(&str, &str); 24] = [
    ("Conócete a ti mismo.", "Templo de Delfos"),
    ("La vida es breve; el arte, largo.", "Hipócrates"),
    ("No es pobre el que tiene poco, sino el que mucho desea.", "Séneca"),
    ("Mientras enseñamos, aprendemos.", "Séneca"),
    ("La suerte favorece a los audaces.", "Virgilio"),
    ("Caminante, no hay camino, se hace camino al andar.", "Antonio Machado"),
    ("El que lee mucho y anda mucho, ve mucho y sabe mucho.", "Miguel de Cervantes"),
    ("Lo bueno, si breve, dos veces bueno.", "Baltasar Gracián"),
    ("Nada es permanente, salvo el cambio.", "Heráclito"),
    ("La felicidad depende de nosotros mismos.", "Aristóteles"),
    ("Un viaje de mil millas comienza con un solo paso.", "Lao-Tse"),
    ("No importa lo despacio que vayas mientras no te detengas.", "Confucio"),
    ("La paciencia es amarga, pero su fruto es dulce.", "Jean-Jacques Rousseau"),
    ("Pienso, luego existo.", "René Descartes"),
    ("Las cosas no cambian; cambiamos nosotros.", "Henry David Thoreau"),
    ("La gota horada la piedra no por su fuerza, sino por su constancia.", "Ovidio"),
    ("Apresúrate despacio.", "César Augusto"),
    ("Bien hecho es mejor que bien dicho.", "Benjamin Franklin"),
    ("No dejes para mañana lo que puedas hacer hoy.", "Benjamin Franklin"),
    ("El sabio no dice todo lo que piensa, pero piensa todo lo que dice.", "Aristóteles"),
    ("La pluma es la lengua del alma.", "Miguel de Cervantes"),
    ("Saber que se sabe lo que se sabe y que no se sabe lo que no se sabe: ese es el verdadero saber.", "Confucio"),
    ("El tiempo es lo más valioso que una persona puede gastar.", "Teofrasto"),
    ("Haz lo que debas, pase lo que pase.", "Marco Aurelio"),
];

/// La frase del día `days` (días desde 1970), con un salto de `extra` (clic para pasar a otra).
fn quote_of(days: i64, extra: usize) -> (&'static str, &'static str) {
    // Paso coprimo con el número de frases: en 24 días seguidos no se repite ninguna
    let i = ((days.rem_euclid(QUOTES.len() as i64) as usize) * 7 + extra) % QUOTES.len();
    (i18n::t(QUOTES[i].0), QUOTES[i].1)
}

#[derive(Default)]
pub struct QuoteW { extra: usize, at: Option<Instant> }

impl Widget for QuoteW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, _d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::Notes);
        let (w, h) = (l.w, l.h);
        let nf = nfonts(ui);
        let t = self.at.map(|a| a.elapsed().as_secs_f32()).unwrap_or(t);
        let (text, who) = quote_of(crate::deskw3::today(), self.extra);
        let small = l.sz == Sz::Pequeno;
        let pad = if small { 16.0 } else { PAD + 4.0 };
        // Comillas grandes y tenues arriba a la izquierda
        let km = ez(t, 0.0, 0.6);
        popup::push_alpha(ui.rt, km);
        if !small { ui.text(&nf.mark, "\u{201C}", pad - 4.0, pad - 18.0, 64.0, &ui.wa(0.22)); }
        unsafe { ui.rt.PopLayer(); }
        // La letra más grande con la que cabe (la autoría, debajo)
        let top = if small { pad } else { pad + 30.0 };
        let avail = h - top - pad - 24.0;
        let maxw = w - 2.0 * pad;
        let mut pick = None;
        for (j, f) in nf.quote.iter().enumerate() {
            let lh = [32.0, 27.0, 22.0, 19.0][j];
            let rows = wrap(ui, f, text, maxw);
            if rows.len() as f32 * lh <= avail || j == nf.quote.len() - 1 { pick = Some((f.clone(), lh, rows)); break; }
        }
        let Some((f, lh, mut rows)) = pick else { return };
        let fit_rows = ((avail / lh).floor() as usize).max(1);
        if rows.len() > fit_rows { rows.truncate(fit_rows); if let Some(last) = rows.last_mut() { *last = fit(ui, &f, &format!("{last}…"), maxw); } }
        let block = rows.len() as f32 * lh;
        let y0 = top + ((avail - block) / 2.0).max(0.0) * if small { 0.0 } else { 0.6 };
        for (i, r) in rows.iter().enumerate() {
            let k = ez(t, 0.08 + 0.05 * i as f32, 0.5);
            popup::push_alpha(ui.rt, k);
            ui.text(&f, r, pad, y0 + i as f32 * lh + 6.0 * (1.0 - k), lh, &ui.white);
            unsafe { ui.rt.PopLayer(); }
        }
        let ka = ez(t, 0.2 + 0.05 * rows.len() as f32, 0.5);
        popup::push_alpha(ui.rt, ka);
        ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &format!("— {who}"), maxw), pad, y0 + block + 4.0, 20.0, &ui.dim);
        unsafe { ui.rt.PopLayer(); }
        ui.hit(rect(0.0, 0.0, w, h), 1);
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        // Clic: otra frase (mañana vuelve la del día)
        if right || id != Some(1) { return None; }
        self.extra += 1;
        self.at = Some(Instant::now());
        Some(Box::new(|| {}))
    }
    fn tick(&mut self) -> bool { false }
    fn animating(&self, t: f32) -> bool { t < 1.4 || self.at.is_some_and(|a| a.elapsed().as_secs_f32() < 1.4) }
}

// ================================================================ reloj analógico (diseño de Relojes)
#[derive(Default)]
pub struct AnalogW { sec: i32, sec_prev: i32, tic: Option<Instant>, read: bool }

impl AnalogW {
    fn tic_k(&self) -> f32 { self.tic.map(|t| (t.elapsed().as_secs_f32() / 0.12).min(1.0)).unwrap_or(1.0) }
}

/// «sábado, 13 de diciembre» / «Saturday, December 13».
fn long_date(n: &SYSTEMTIME) -> String {
    let (wd, m) = (i18n::weekday(n.wDayOfWeek as usize), i18n::month(n.wMonth as usize - 1));
    if i18n::en() { format!("{wd}, {m} {}", n.wDay) } else { format!("{wd}, {} de {m}", n.wDay) }
}

impl Widget for AnalogW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::Clocks);
        let (w, h) = (l.w, l.h);
        let n = desk::local_now();
        let s = n.wSecond as i32;
        if s != self.sec { self.sec_prev = if self.read { self.sec } else { s }; if self.read { self.tic = Some(Instant::now()); } self.sec = s; self.read = true; }
        let jump = (self.sec - self.sec_prev).rem_euclid(60) as f32;
        let sec = self.sec_prev as f32 + jump * crate::ease_back(self.tic_k());
        let (hh, mm) = (n.wHour as f32, n.wMinute as f32);
        let ang = (((hh % 12.0) + mm / 60.0) / 12.0 * std::f32::consts::TAU, (mm + sec / 60.0) / 60.0 * std::f32::consts::TAU, Some(sec / 60.0 * std::f32::consts::TAU));
        let big = l.sz != Sz::Pequeno;
        let r = if big { (h - 2.0 * PAD - 44.0) / 2.0 } else { w.min(h) / 2.0 - 12.0 };
        let (cx, cy) = (w / 2.0, if big { PAD + r } else { h / 2.0 });
        let k = ez(t, 0.05, 0.8);
        let base = { let mut m = Matrix3x2::default(); unsafe { ui.rt.GetTransform(&mut m); } m };
        let sc = 0.86 + 0.14 * k;
        let m = Matrix3x2 { M11: sc * base.M11, M12: sc * base.M12, M21: sc * base.M21, M22: sc * base.M22, M31: cx * (1.0 - sc) * base.M11 + cy * (1.0 - sc) * base.M21 + base.M31, M32: cx * (1.0 - sc) * base.M12 + cy * (1.0 - sc) * base.M22 + base.M32 };
        unsafe { ui.rt.SetTransform(&m); }
        popup::push_alpha(ui.rt, k);
        crate::deskw3::dial(ui, cx, cy, r, crate::deskw3::daylight(hh + mm / 60.0), Some(ang), ez(t, 0.15, 0.9));
        unsafe { ui.rt.PopLayer(); ui.rt.SetTransform(&base); }
        if big {
            let kd = ez(t, 0.3, 0.5);
            popup::push_alpha(ui.rt, kd);
            let date = long_date(&n);
            ui.text_c(&d.title, &fit(ui, &d.title, &date, w - 2.0 * PAD), w / 2.0, h - PAD - 26.0, 26.0, &ui.white);
            unsafe { ui.rt.PopLayer(); }
        }
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool { true }
    fn animating(&self, t: f32) -> bool { t < 1.4 || self.tic_k() < 1.0 }
    fn smooth(&self) -> bool { self.tic_k() < 1.0 }
    fn frame_ms(&self) -> u32 { 16 }
}

// ================================================================ reloj de paletas (diseño de Relojes)
#[derive(Default)]
pub struct FlipClockW { flaps: [crate::deskv2::Flap; 3] }

impl Widget for FlipClockW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::Clocks);
        let (w, h) = (l.w, l.h);
        let n = desk::local_now();
        let hour = match crate::baritems::hora() { crate::baritems::Hora::H12 => (n.wHour + 11) % 12 + 1, _ => n.wHour };
        let secs = l.sz == Sz::Banda;
        let vals = [format!("{hour:02}"), format!("{:02}", n.wMinute), format!("{:02}", n.wSecond)];
        // Si cambian varias a la vez, giran en cascada (de los segundos a las horas)
        for (i, v) in vals.into_iter().enumerate() { self.flaps[i].set(v, (2 - i) as f32 * 0.06); }
        let f = crate::deskv2::vfonts(ui);
        let nc = if secs { 3 } else { 2 };
        let gap = 12.0;
        // Bloque de las paletas: en la banda a la izquierda (la fecha a la derecha); si no, arriba
        let (bw, ch) = match l.sz { Sz::Banda => (430.0, h - 2.0 * PAD - 10.0), Sz::Grande => (w - 2.0 * PAD, 150.0), _ => (w - 2.0 * PAD, h - 2.0 * PAD - 26.0) };
        let cw = ((bw - (nc - 1) as f32 * gap) / nc as f32).floor();
        let y0 = PAD + if l.sz == Sz::Banda { 5.0 } else { 0.0 };
        // La letra de las paletas es de 46: en paletas grandes, se agranda con ellas
        let fs = (ch / 80.0).clamp(1.0, 1.9);
        let halo = ui.shadow.take();
        let base = { let mut m = Matrix3x2::default(); unsafe { ui.rt.GetTransform(&mut m); } m };
        for i in 0..nc {
            let k = ez(t, 0.06 + 0.08 * i as f32, 0.5);
            let x = PAD + i as f32 * (cw + gap);
            popup::push_alpha(ui.rt, k);
            let yy = y0 + 8.0 * (1.0 - k);
            // Se dibuja a la escala `fs` con la caja dividida por ella: el número crece con la paleta
            let m = Matrix3x2 { M11: fs * base.M11, M12: fs * base.M12, M21: fs * base.M21, M22: fs * base.M22, M31: base.M31 + x * base.M11 + yy * base.M21, M32: base.M32 + x * base.M12 + yy * base.M22 };
            unsafe { ui.rt.SetTransform(&m); }
            crate::deskv2::flip_card(ui, &f.flip, 0.0, 0.0, cw / fs, ch / fs, &self.flaps[i]);
            unsafe { ui.rt.SetTransform(&base); ui.rt.PopLayer(); }
        }
        ui.shadow = halo;
        let kd = ez(t, 0.3, 0.5);
        popup::push_alpha(ui.rt, kd);
        let date = long_date(&n);
        match l.sz {
            Sz::Banda => {
                let x = PAD + bw + 28.0;
                let wd = i18n::weekday(n.wDayOfWeek as usize);
                let mut cap = wd.chars();
                let wd: String = cap.next().map(|c| c.to_uppercase().chain(cap).collect()).unwrap_or_default();
                ui.text(&d.big, &fit(ui, &d.big, &wd, w - PAD - x), x, h / 2.0 - 30.0, 32.0, &ui.white);
                ui.text(&ui.f.name, &fit(ui, &ui.f.name, &i18n::day_month_short(n.wDay as u32, n.wMonth as usize - 1), w - PAD - x), x, h / 2.0 + 4.0, 22.0, &ui.dim);
            }
            Sz::Grande => {
                ui.text(&d.title, &fit(ui, &d.title, &date, w - 2.0 * PAD), PAD, y0 + ch + 22.0, 24.0, &ui.white);
                ui.text(&ui.f.sub, &format!("{:02}:{:02}:{:02}", n.wHour, n.wMinute, n.wSecond), PAD, y0 + ch + 48.0, 20.0, &ui.dim);
            }
            _ => ui.text_c(&ui.f.sub, &fit(ui, &ui.f.sub, &date, w - 2.0 * PAD), w / 2.0, h - PAD - 18.0, 20.0, &ui.dim),
        }
        unsafe { ui.rt.PopLayer(); }
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool { true }
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.flaps.iter().any(|f| f.k() < 1.0) }
    fn smooth(&self) -> bool { self.flaps.iter().any(|f| f.k() < 1.0) }
    fn frame_ms(&self) -> u32 { 16 }
}

// ================================================================ hábitos y racha diaria
fn habits_path() -> String { sys::config_dir() + "\\habitos.txt" }
fn habits_log_path() -> String { sys::config_dir() + "\\habitos_hechos.txt" }

/// Un hábito por línea (sin vacías ni comentarios, sin repetir).
fn parse_habits(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in s.lines().map(|l| l.trim().trim_start_matches('\u{feff}')) {
        if l.is_empty() || l.starts_with('#') || out.iter().any(|o| o == l) { continue; }
        out.push(l.to_string());
    }
    out
}

/// Historial: «2026-12-13<TAB>Hábito» por línea → hábito → días hechos (desde 1970).
fn parse_log(s: &str) -> HashMap<String, std::collections::BTreeSet<i64>> {
    let mut m: HashMap<String, std::collections::BTreeSet<i64>> = HashMap::new();
    for l in s.lines() {
        let Some((d, h)) = l.split_once('\t') else { continue };
        let mut it = d.trim().split('-').map(|x| x.parse::<i32>().ok());
        let (Some(Some(y)), Some(Some(mo)), Some(Some(dd))) = (it.next(), it.next(), it.next()) else { continue };
        if !(1..=12).contains(&mo) || !(1..=31).contains(&dd) { continue; }
        m.entry(h.trim().to_string()).or_default().insert(crate::deskw3::days_from_civil(y, mo as u32, dd as u32));
    }
    m
}

fn fmt_log(m: &HashMap<String, std::collections::BTreeSet<i64>>, today: i64) -> String {
    let mut rows: Vec<(i64, &str)> = m.iter().flat_map(|(h, ds)| ds.iter().filter(|d| today - **d <= 400).map(move |d| (*d, h.as_str()))).collect();
    rows.sort();
    rows.iter().map(|(d, h)| { let (y, mo, dd) = crate::deskw3::civil_from_days(*d); format!("{y:04}-{mo:02}-{dd:02}\t{h}\n") }).collect()
}

/// Racha: días seguidos hechos hasta hoy (si hoy aún no, cuenta desde ayer: la racha sigue viva).
fn streak(done: &std::collections::BTreeSet<i64>, today: i64) -> u32 {
    let mut d = if done.contains(&today) { today } else { today - 1 };
    let mut n = 0;
    while done.contains(&d) { n += 1; d -= 1; }
    n
}

fn demo_habits(today: i64) -> (Vec<String>, HashMap<String, std::collections::BTreeSet<i64>>) {
    if desk::shot_empty() { return (Vec::new(), HashMap::new()); }
    let names = ["Leer 20 minutos", "Caminar 30 minutos", "Beber dos litros de agua", "Meditar", "Estudiar inglés", "Sin pantallas antes de dormir"];
    // (racha, hoy hecho, huecos más atrás)
    let pat = [(12, true), (4, false), (23, true), (2, true), (0, false), (7, false)];
    let mut m = HashMap::new();
    let mut v = Vec::new();
    for (i, n) in names.iter().enumerate() {
        let n = i18n::t(n).to_string();
        let (run, now) = pat[i];
        let end = if now { today } else { today - 1 };
        let mut s: std::collections::BTreeSet<i64> = (0..run).map(|k| end - k as i64).collect();
        for k in 0..20 { if (k * 7 + i) % 3 != 0 { s.insert(end - run as i64 - 1 - k as i64); } }
        m.insert(n.clone(), s);
        v.push(n);
    }
    (v, m)
}

fn habits_example() -> String {
    format!("{}\n{}\n{}\n{}\n", i18n::t("# Un hábito por línea"), i18n::t("Leer 20 minutos"), i18n::t("Caminar 30 minutos"), i18n::t("Beber dos litros de agua"))
}

const HB_ROW: f32 = 40.0;

#[derive(Default)]
pub struct HabitsW { list: Vec<String>, log: HashMap<String, std::collections::BTreeSet<i64>>, today: i64, loaded: bool, mtime: Option<SystemTime>, pop: HashMap<usize, Instant>, prog: f32, moving: bool }

impl HabitsW {
    fn load(&mut self) {
        self.today = crate::deskw3::today();
        if sys::demo() { (self.list, self.log) = demo_habits(self.today); }
        else {
            self.list = parse_habits(&std::fs::read_to_string(habits_path()).unwrap_or_default());
            self.log = parse_log(&std::fs::read_to_string(habits_log_path()).unwrap_or_default());
        }
        self.mtime = mtime(&habits_path());
        self.loaded = true;
    }
    fn done_today(&self, h: &str) -> bool { self.log.get(h).is_some_and(|s| s.contains(&self.today)) }
}

impl Widget for HabitsW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Habits);
        let (w, h) = (l.w, l.h);
        if !self.loaded { self.load(); }
        let mut moving = false;
        if self.list.is_empty() {
            if l.sz != Sz::Pequeno { header(ui, d, i18n::t("Hábitos"), "", w); }
            ui.glyph(&d.glyph_l, "\u{E73E}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Clic: añadir") } else { i18n::t("Clic para añadir hábitos") };
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 1);
            self.moving = false;
            return;
        }
        let n = self.list.len();
        let done = self.list.iter().filter(|x| self.done_today(x)).count();
        moving |= approach(&mut self.prog, done as f32 / n as f32, dt, 0.25);
        if l.sz == Sz::Pequeno {
            // Anillo del día con cuántos van y la mejor racha debajo
            let (cx, cy, r) = (w / 2.0, h / 2.0 - 10.0, 46.0);
            let k = ez(t, 0.05, 0.8);
            unsafe { ui.rt.DrawEllipse(&ellipse(cx, cy, r), &ui.track, 7.0, None); }
            arc(ui, cx, cy, r, self.prog * k, 7.0);
            ui.text_c(&d.big, &format!("{done}/{n}"), cx, cy - 16.0, 32.0, &ui.white);
            let best = self.list.iter().map(|x| self.log.get(x).map(|s| streak(s, self.today)).unwrap_or(0)).max().unwrap_or(0);
            ui.text_c(&ui.f.sub, &i18n::tf("Racha: {} días", &[&best]), cx, h - PAD - 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 2);
            self.moving = moving;
            return;
        }
        header(ui, d, i18n::t("Hábitos"), &i18n::tf("{} de {} hoy", &[&done, &n]), w);
        unsafe {
            let (x0, x1, y) = (PAD, w - PAD, 46.0);
            ui.rt.FillRoundedRectangle(&rrect(rect(x0, y, x1, y + 3.0), 1.5), &ui.track);
            if self.prog > 0.005 { ui.rt.FillRoundedRectangle(&rrect(rect(x0, y, x0 + ((x1 - x0) * self.prog).max(3.0), y + 3.0), 1.5), &ui.on); }
        }
        let cols = match l.sz { Sz::Banda | Sz::Extragrande => 2, _ => 1 };
        let gapc = 2.0 * PAD;
        let colw = (w - 2.0 * PAD - (cols - 1) as f32 * gapc) / cols as f32;
        let top = 56.0;
        let rows = (((h - top - 8.0) / HB_ROW).floor() as usize).max(1);
        // Puntos de los últimos días: cuántos caben a la derecha
        let ndots = if colw > 300.0 { 7 } else if colw > 220.0 { 5 } else { 0 };
        // Repartidos por igual entre las columnas
        let rows = rows.min(n.div_ceil(cols));
        let fname = ui.f.name.clone();
        for (i, name) in self.list.iter().take(rows * cols).enumerate() {
            let (c, r) = (i / rows, i % rows);
            let x0 = PAD + c as f32 * (colw + gapc);
            let y = top + r as f32 * HB_ROW;
            let id = 100 + i as u32;
            let a = ez(t, 0.08 + 0.04 * i as f32, 0.45);
            popup::push_alpha(ui.rt, a);
            let hot = ui.heat(id);
            ui.card_k(rect(x0 - 8.0, y + 2.0, x0 + colw + 8.0, y + HB_ROW - 2.0), hot);
            let set = self.log.get(name);
            let today_done = set.is_some_and(|s| s.contains(&self.today));
            let cy = y + HB_ROW / 2.0;
            // Casilla de hoy: se rellena con un pequeño rebote al marcarla
            let pk = self.pop.get(&i).map(|p| (p.elapsed().as_secs_f32() / 0.35).min(1.0)).unwrap_or(1.0);
            if pk < 1.0 { moving = true; }
            let rr = 9.0 * if today_done { crate::ease_back(pk).max(0.0) } else { 1.0 };
            unsafe {
                if today_done {
                    ui.rt.FillEllipse(&ellipse(x0 + 10.0, cy, rr), &ui.on);
                    let wb = ui.brush(rgba(1.0, 1.0, 1.0, 0.98 * pk));
                    ui.rt.DrawLine(Vector2 { X: x0 + 5.8, Y: cy + 0.2 }, Vector2 { X: x0 + 8.7, Y: cy + 3.2 }, &wb, 1.8, None);
                    ui.rt.DrawLine(Vector2 { X: x0 + 8.7, Y: cy + 3.2 }, Vector2 { X: x0 + 14.4, Y: cy - 3.4 }, &wb, 1.8, None);
                } else {
                    ui.rt.DrawEllipse(&ellipse(x0 + 10.0, cy, 8.25), &ui.wa(0.42 + 0.3 * hot), 1.5, None);
                }
            }
            // Racha y días anteriores a la derecha
            let st = set.map(|s| streak(s, self.today)).unwrap_or(0);
            let stxt = if st == 0 { String::new() } else { st.to_string() };
            let dots_w = ndots as f32 * 11.0 + if ndots > 0 { 0.0 } else { -10.0 };
            let sw = 30.0;
            let xr = x0 + colw;
            ui.text_r(&ui.f.lbl, &stxt, xr, y, HB_ROW, if st > 0 { &ui.white } else { &ui.dim });
            for k in 0..ndots {
                let day = self.today - (ndots - 1 - k) as i64;
                let on = set.is_some_and(|s| s.contains(&day));
                let dx = xr - sw - dots_w + k as f32 * 11.0 + 4.0;
                unsafe {
                    if on { ui.rt.FillEllipse(&ellipse(dx, cy, 3.2), &ui.wa(if day == self.today { 0.95 } else { 0.7 })); }
                    else { ui.rt.FillEllipse(&ellipse(dx, cy, 3.2), &ui.wa(0.14)); }
                }
            }
            let tx = x0 + 30.0;
            let maxw = xr - sw - dots_w - 10.0 - tx;
            ui.text(&fname, &fit(ui, &fname, name, maxw), tx, y, HB_ROW, &ui.wa(if today_done { 0.62 } else { 0.95 }));
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(x0 - 8.0, y, x0 + colw + 8.0, y + HB_ROW), id);
        }
        self.moving = moving;
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        let id = id?;
        if id == 1 { if right || sys::demo() { return None; } return Some(Box::new(|| open_cfg_file(habits_path(), habits_example()))); }
        if id < 100 { return None; }
        if right { if sys::demo() { return None; } return Some(Box::new(|| open_cfg_file(habits_path(), habits_example()))); }
        let i = (id - 100) as usize;
        let name = self.list.get(i)?.clone();
        self.today = crate::deskw3::today();
        let s = self.log.entry(name).or_default();
        if !s.remove(&self.today) { s.insert(self.today); self.pop.insert(i, Instant::now()); }
        if !sys::demo() { write_atomic(&habits_log_path(), &fmt_log(&self.log, self.today)); }
        self.moving = true;
        Some(Box::new(|| {}))
    }
    fn tick(&mut self) -> bool {
        if !self.loaded || self.moving { return false; }
        // Al cambiar de día o al editar la lista, se relee
        if crate::deskw3::today() != self.today || (!sys::demo() && mtime(&habits_path()) != self.mtime) { self.load(); return true; }
        false
    }
    fn animating(&self, t: f32) -> bool { t < 1.3 || self.moving }
    fn smooth(&self) -> bool { self.moving }
    fn frame_ms(&self) -> u32 { 16 }
}

/// Arco de progreso desde las 12 en el sentido del reloj (`frac` de 0 a 1), en tinta.
fn arc(ui: &Ui, cx: f32, cy: f32, r: f32, frac: f32, wid: f32) {
    let frac = frac.clamp(0.0, 1.0);
    if frac < 0.004 { return; }
    unsafe {
        let b = ui.wa(0.92);
        if frac > 0.999 { ui.rt.DrawEllipse(&ellipse(cx, cy, r), &b, wid, None); return; }
        let Ok(f) = ui.rt.GetFactory() else { return };
        let Ok(g) = f.CreatePathGeometry() else { return };
        let Ok(s) = g.Open() else { return };
        let a = frac * std::f32::consts::TAU;
        s.BeginFigure(Vector2 { X: cx, Y: cy - r }, D2D1_FIGURE_BEGIN_HOLLOW);
        s.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: cx + r * a.sin(), Y: cy - r * a.cos() }, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: if frac > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL } });
        s.EndFigure(D2D1_FIGURE_END_OPEN);
        let _ = s.Close();
        let st = f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, ..Default::default() }, None).ok();
        ui.rt.DrawGeometry(&g, &b, wid, st.as_ref());
    }
}

// ================================================================ baterías de todos los dispositivos
/// Un aparato con batería: glifo, nombre, porcentaje y si está cargando.
#[derive(Clone, PartialEq, Debug)]
struct Cell { glyph: &'static str, name: String, pct: u8, charging: bool }

/// El equipo (si tiene batería) y los dispositivos Bluetooth conectados que dicen la suya.
fn battery_cells() -> Vec<Cell> {
    if desk::shot_empty() { return Vec::new(); }
    let mut v = Vec::new();
    if let Some((p, plug)) = deskw::pc_battery() {
        v.push(Cell { glyph: crate::bluetooth::Tipo::Ordenador.glyph(), name: i18n::t("Este equipo").to_string(), pct: p.min(100), charging: plug && p < 100 });
    }
    let mut bt: Vec<Cell> = crate::bluetooth::devs().into_iter().filter(|d| d.connected)
        .filter_map(|d| d.battery.map(|b| Cell { glyph: d.tipo.glyph(), name: d.name.clone(), pct: b.min(100), charging: false })).collect();
    // Los que tienen menos, primero: son los que hay que cargar
    bt.sort_by_key(|c| c.pct);
    v.extend(bt);
    v
}

/// Blanco; rojo suave del 20 % para abajo (sin cargar).
fn batt_brush(ui: &Ui, c: &Cell) -> ID2D1Brush { if c.pct <= 20 && !c.charging { ui.brush(rgba(1.0, 0.42, 0.38, 1.0)) } else { ui.white.clone() } }

/// Rayo pequeño de «cargando», centrado en (cx, cy) y de alto `s`.
fn bolt(ui: &Ui, cx: f32, cy: f32, s: f32) {
    unsafe {
        let Ok(f) = ui.rt.GetFactory() else { return };
        let Ok(g) = f.CreatePathGeometry() else { return };
        let Ok(k) = g.Open() else { return };
        let p = |x: f32, y: f32| Vector2 { X: cx + x * s, Y: cy + y * s };
        k.BeginFigure(p(0.08, -0.5), D2D1_FIGURE_BEGIN_FILLED);
        for (x, y) in [(-0.28, 0.06), (-0.02, 0.06), (-0.1, 0.5), (0.28, -0.08), (0.02, -0.08)] { k.AddLine(p(x, y)); }
        k.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = k.Close();
        ui.rt.FillGeometry(&g, &ui.white, None);
    }
}

#[derive(Default)]
pub struct BatteryW { cells: Vec<Cell>, shown: Vec<f32>, loaded: bool, moving: bool }

impl BatteryW {
    /// Anillo con el glifo dentro (y el rayo si está cargando).
    fn ring_cell(ui: &Ui, d: &DFonts, c: &Cell, cx: f32, cy: f32, r: f32, v: f32) {
        let th = if r >= 30.0 { 6.0 } else { 5.0 };
        deskw::ring(ui, cx, cy, r, th, v, &batt_brush(ui, c));
        ui.glyph(&d.glyph_m, c.glyph, cx - 14.0, cy - 14.0, 28.0, 28.0, &ui.white);
        if c.charging {
            // Rayo en una pastilla sobre el anillo, abajo a la derecha
            let (bx, by) = (cx + r * 0.72, cy + r * 0.72);
            unsafe { ui.rt.FillEllipse(&ellipse(bx, by, 8.0), &ui.brush(rgba(0.12, 0.12, 0.13, 0.92))); }
            bolt(ui, bx, by, 11.0);
        }
    }
}

impl Widget for BatteryW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::Batteries);
        let (w, h) = (l.w, l.h);
        if !self.loaded { self.cells = battery_cells(); self.loaded = true; }
        let n = self.cells.len();
        self.shown.resize(n, 0.0);
        let mut moving = false;
        for (i, c) in self.cells.iter().enumerate() { moving |= approach(&mut self.shown[i], c.pct as f32 / 100.0 * ez(t, 0.1 + 0.06 * i as f32, 0.6), dt, 0.3); }
        self.moving = moving;
        if n == 0 {
            if l.sz != Sz::Pequeno { header(ui, d, i18n::t("Baterías"), "", w); }
            ui.glyph(&d.glyph_l, "\u{E996}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Sin baterías") } else { i18n::t("Sin dispositivos con batería") };
            ui.text_c(&ui.f.sub, &fit(ui, &ui.f.sub, msg, w - 2.0 * PAD), w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            return;
        }
        match l.sz {
            // Anillos: 2×2 en el pequeño, en fila en los apaisados bajos
            Sz::Pequeno | Sz::Mediano | Sz::Banda => {
                let (cols, rows) = match l.sz { Sz::Pequeno => (2, 2), Sz::Mediano => (4, 1), _ => (n.clamp(5, 8), 1) };
                let slots = cols * rows;
                let (cw, ch) = ((w - 2.0 * PAD + 12.0) / cols as f32, (h - 2.0 * PAD + 8.0) / rows as f32);
                let r = if l.sz == Sz::Pequeno { 26.0 } else { 30.0 };
                for i in 0..slots {
                    let (cx, cy) = (PAD - 6.0 + cw * ((i % cols) as f32 + 0.5), PAD - 4.0 + ch * ((i / cols) as f32 + 0.5) - if l.sz == Sz::Pequeno { 0.0 } else { 14.0 });
                    let k = ez(t, 0.05 + 0.05 * i as f32, 0.5);
                    popup::push_alpha(ui.rt, k);
                    match self.cells.get(i) {
                        Some(c) => {
                            Self::ring_cell(ui, d, c, cx, cy, r, self.shown[i]);
                            if l.sz != Sz::Pequeno {
                                ui.text_c(&ui.f.lbl, &format!("{} %", c.pct), cx, cy + r + 8.0, 20.0, &ui.white);
                                if l.sz == Sz::Banda { ui.text_c(&ui.f.small, &fit(ui, &ui.f.small, &c.name, cw - 8.0), cx, cy + r + 28.0, 16.0, &ui.dim); }
                            }
                        }
                        // Huecos vacíos, como en iOS
                        None => unsafe { ui.rt.DrawEllipse(&ellipse(cx, cy, r), &ui.wa(0.08), 5.0, None); },
                    }
                    unsafe { ui.rt.PopLayer(); }
                }
            }
            // Lista: glifo, nombre, barra y porcentaje
            _ => {
                header(ui, d, i18n::t("Baterías"), "", w);
                let rh = 58.0;
                let fit_rows = ((h - 52.0 - 8.0) / rh).floor().max(1.0) as usize;
                let cols = if l.sz == Sz::Extragrande && n > fit_rows { 2 } else { 1 };
                let gapc = 2.0 * PAD;
                let colw = (w - 2.0 * PAD - (cols - 1) as f32 * gapc) / cols as f32;
                let top = 52.0;
                let rows = ((h - top - 8.0) / rh).floor().max(1.0) as usize;
                for (i, c) in self.cells.iter().take(rows * cols).enumerate() {
                    let (x0, y) = (PAD + (i / rows) as f32 * (colw + gapc), top + (i % rows) as f32 * rh);
                    let k = ez(t, 0.06 + 0.05 * i as f32, 0.5);
                    popup::push_alpha(ui.rt, k);
                    ui.glyph(&d.glyph_m, c.glyph, x0, y + 6.0, 28.0, 28.0, &ui.white);
                    let tx = x0 + 40.0;
                    let pct = format!("{} %", c.pct);
                    let pw = 52.0;
                    ui.text_r(&ui.f.lbl, &pct, x0 + colw, y + 26.0, 24.0, &ui.white);
                    let name = if c.charging { i18n::tf("{} · cargando", &[&c.name]) } else { c.name.clone() };
                    ui.text(&ui.f.name, &fit(ui, &ui.f.name, &name, x0 + colw - tx), tx, y + 2.0, 26.0, &ui.white);
                    unsafe {
                        let (bx0, bx1, by) = (tx, x0 + colw - pw, y + 36.0);
                        ui.rt.FillRoundedRectangle(&rrect(rect(bx0, by, bx1, by + 4.0), 2.0), &ui.track);
                        let v = self.shown[i];
                        if v > 0.005 { ui.rt.FillRoundedRectangle(&rrect(rect(bx0, by, bx0 + ((bx1 - bx0) * v).max(4.0), by + 4.0), 2.0), &batt_brush(ui, c)); }
                        ui.rt.PopLayer();
                    }
                }
            }
        }
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool {
        // Se mira cada segundo: conectar unos auriculares los añade al momento
        let c = battery_cells();
        if c == self.cells { return false; }
        self.cells = c;
        true
    }
    fn animating(&self, t: f32) -> bool { t < 1.3 || self.moving }
    fn smooth(&self) -> bool { self.moving }
    fn frame_ms(&self) -> u32 { 16 }
}

// ================================================================ red
/// Una consulta que se lanza con un clic: aún no, en curso, hecha o fallida.
#[derive(Clone, PartialEq, Debug, Default)]
enum Probe { #[default] Idle, Busy(Instant), Done(String), Fail }

/// Lo que se ha pedido con un clic (IP pública y prueba de velocidad). Solo en memoria.
static NET_PUB: Mutex<Probe> = Mutex::new(Probe::Idle);
static NET_SPEED: Mutex<Probe> = Mutex::new(Probe::Idle);

/// IP local de la salida por defecto: un socket UDP «conectado» no envía nada, solo elige la ruta.
fn local_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("1.1.1.1:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then(|| ip.to_string())
}

/// «ip=203.0.113.24» de la respuesta de Cloudflare.
fn parse_trace_ip(s: &str) -> Option<String> {
    s.lines().find_map(|l| l.strip_prefix("ip=")).map(|ip| ip.trim().to_string()).filter(|ip| ip.parse::<std::net::IpAddr>().is_ok())
}

/// Megabits por segundo de `bytes` descargados en `secs`.
fn mbps(bytes: usize, secs: f32) -> f32 { bytes as f32 * 8.0 / secs.max(0.001) / 1e6 }

fn fmt_mbps(v: f32) -> String { if v >= 100.0 { format!("{v:.0} Mb/s") } else { format!("{v:.1} Mb/s") } }

/// Lanza una consulta en otro hilo (si no hay otra en curso) y guarda el resultado.
fn probe(slot: &'static Mutex<Probe>, job: fn() -> Option<String>) {
    {
        let mut g = slot.lock().unwrap();
        if matches!(*g, Probe::Busy(_)) { return; }
        *g = Probe::Busy(Instant::now());
    }
    std::thread::spawn(move || { let r = job(); *slot.lock().unwrap() = r.map(Probe::Done).unwrap_or(Probe::Fail); });
}

fn public_ip_job() -> Option<String> {
    if sys::demo() { std::thread::sleep(std::time::Duration::from_millis(700)); return Some("203.0.113.24".into()); }
    let b = crate::net::fetch_ex("https://www.cloudflare.com/cdn-cgi/trace", 16 * 1024).ok()?.0;
    parse_trace_ip(&String::from_utf8_lossy(&b))
}

fn speed_job() -> Option<String> {
    if sys::demo() { std::thread::sleep(std::time::Duration::from_millis(2200)); return Some(fmt_mbps(412.6)); }
    let t0 = Instant::now();
    let b = crate::net::fetch_ex("https://speed.cloudflare.com/__down?bytes=10000000", 10_500_000).ok()?.0;
    if b.len() < 1_000_000 { return None; }
    Some(fmt_mbps(mbps(b.len(), t0.elapsed().as_secs_f32())))
}

#[derive(Default)]
pub struct NetW { ssid: String, ip: Option<String>, read_at: Option<Instant>, busy: bool }

impl NetW {
    fn refresh(&mut self) {
        if sys::demo() { self.ssid = if desk::shot_empty() { String::new() } else { "Casa".into() }; self.ip = (!desk::shot_empty()).then(|| "192.168.1.34".into()); }
        else { self.ssid = crate::ccenter::wifi_ssid(); self.ip = local_ip(); }
        self.read_at = Some(Instant::now());
    }
    /// Nombre de la conexión: la Wi-Fi, «Cable» o «Sin conexión».
    fn link(&self) -> (&'static str, String) {
        if !self.ssid.is_empty() { ("\u{E701}", self.ssid.clone()) }
        else if self.ip.is_some() { ("\u{E839}", i18n::t("Cable").to_string()) }
        else { ("\u{F384}", i18n::t("Sin conexión").to_string()) }
    }
}

/// Texto de una consulta: lo que dice el clic, en curso con puntos que avanzan, o el resultado.
fn probe_text(p: &Probe, idle: &str, busy: &str) -> (String, bool) {
    match p {
        Probe::Idle => (idle.to_string(), false),
        Probe::Busy(at) => { let n = 1 + (at.elapsed().as_secs_f32() * 2.5) as usize % 3; (format!("{busy}{}", ".".repeat(n)), false) }
        Probe::Done(s) => (s.clone(), true),
        Probe::Fail => (i18n::t("No se pudo").to_string(), false),
    }
}

impl Widget for NetW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::Network);
        let (w, h) = (l.w, l.h);
        if self.read_at.is_none() { self.refresh(); }
        let (glyph, name) = self.link();
        // En la demostración, una medida ya hecha (la IP pública sigue oculta hasta el clic)
        if sys::demo() && !desk::shot_empty() { let mut g = NET_SPEED.lock().unwrap(); if *g == Probe::Idle { *g = Probe::Done(fmt_mbps(412.6)); } }
        let pubp = NET_PUB.lock().unwrap().clone();
        let spd = NET_SPEED.lock().unwrap().clone();
        self.busy = matches!(pubp, Probe::Busy(_)) || matches!(spd, Probe::Busy(_));
        let (pub_txt, pub_ok) = probe_text(&pubp, i18n::t("Clic para ver"), i18n::t("Buscando"));
        let (spd_txt, spd_ok) = probe_text(&spd, i18n::t("Clic para medir"), i18n::t("Midiendo"));
        let ip = self.ip.clone().unwrap_or_else(|| "—".into());
        if l.sz == Sz::Pequeno {
            // La conexión arriba y la velocidad en grande: un clic la mide
            let k = ez(t, 0.05, 0.5);
            popup::push_alpha(ui.rt, k);
            ui.glyph(&d.glyph_m, glyph, PAD - 4.0, PAD - 2.0, 28.0, 28.0, &ui.white);
            ui.text(&ui.f.name, &fit(ui, &ui.f.name, &name, w - 2.0 * PAD - 30.0), PAD + 30.0, PAD - 2.0, 28.0, &ui.white);
            ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &ip, w - 2.0 * PAD), PAD, PAD + 28.0, 20.0, &ui.dim);
            if spd_ok {
                let (num, unit) = spd_txt.split_once(' ').unwrap_or((&spd_txt, ""));
                ui.text(&d.big, num, PAD, h - PAD - 58.0, 38.0, &ui.white);
                ui.text(&ui.f.sub, unit, PAD, h - PAD - 20.0, 20.0, &ui.dim);
            } else {
                ui.text(&ui.f.sub, &fit(ui, &ui.f.sub, &spd_txt, w - 2.0 * PAD), PAD, h - PAD - 20.0, 20.0, &ui.dim);
            }
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(0.0, 0.0, w, h), 3);
            return;
        }
        header(ui, d, i18n::t("Red"), "", w);
        // Filas: conexión, IP local, IP pública (clic) y, si no hay recuadro grande, velocidad (clic)
        let wide = matches!(l.sz, Sz::Banda | Sz::Extragrande);
        let narrow = w < 250.0;
        let x1 = if wide { w / 2.0 - PAD } else { w - PAD };
        let rh = if narrow { 46.0 } else if h < 200.0 { 28.0 } else { 40.0 };
        let top = 48.0;
        let has_big = wide || h >= 300.0;
        let mut rows: Vec<(&str, String, bool, u32)> = vec![
            (i18n::t("Conexión"), name.clone(), true, 0),
            (i18n::t("IP local"), ip, true, 0),
            (i18n::t("IP pública"), pub_txt, pub_ok, 2),
        ];
        if !has_big { rows.push((i18n::t("Velocidad"), spd_txt.clone(), spd_ok, 3)); }
        for (i, (lab, val, strong, id)) in rows.iter().enumerate() {
            let y = top + i as f32 * rh;
            let k = ez(t, 0.06 + 0.05 * i as f32, 0.45);
            popup::push_alpha(ui.rt, k);
            let hot = if *id > 0 { ui.heat(*id) } else { 0.0 };
            if *id > 0 { ui.card_k(rect(PAD - 8.0, y + 1.0, x1 + 8.0, y + rh - 1.0), hot); }
            let vb = if *strong { ui.white.clone() } else { ui.wa(0.5 + 0.3 * hot) };
            if narrow {
                // Estrecho: el rótulo encima y el valor debajo
                ui.text(&ui.f.small, lab, PAD, y + 3.0, 16.0, &ui.dim);
                ui.text(&ui.f.name, &fit(ui, &ui.f.name, val, x1 - PAD), PAD, y + 19.0, 24.0, &vb);
            } else {
                ui.text(&ui.f.sub, lab, PAD, y, rh, &ui.dim);
                ui.text_r(&ui.f.name, &fit(ui, &ui.f.name, val, x1 - PAD - 110.0), x1, y, rh, &vb);
            }
            unsafe { ui.rt.PopLayer(); }
            if *id > 0 { ui.hit(rect(PAD - 8.0, y, x1 + 8.0, y + rh), *id); }
        }
        // Velocidad en grande (a la derecha en las apaisadas, debajo en las altas)
        if has_big {
            let (bx0, by0, bx1, by1) = if wide { (w / 2.0 + PAD, top + 2.0, w - PAD, h - PAD) } else { (PAD, top + rows.len() as f32 * rh + 14.0, w - PAD, h - PAD) };
            let k = ez(t, 0.25, 0.5);
            popup::push_alpha(ui.rt, k);
            let hot = ui.heat(3);
            unsafe { ui.rt.FillRoundedRectangle(&rrect(rect(bx0 - 8.0, by0, bx1 + 8.0, by1), 14.0), &ui.wa(0.06 + 0.05 * hot)); }
            let cy = (by0 + by1) / 2.0;
            ui.text(&ui.f.small, i18n::t("Velocidad de descarga"), bx0 + 6.0, by0 + 10.0, 16.0, &ui.dim);
            if spd_ok {
                let (num, unit) = spd_txt.split_once(' ').unwrap_or((&spd_txt, ""));
                let f = if bx1 - bx0 < 200.0 { &d.big } else { &d.huge };
                let fh = if bx1 - bx0 < 200.0 { 38.0 } else { 60.0 };
                ui.text(f, num, bx0 + 6.0, cy - fh / 2.0, fh, &ui.white);
                ui.text(&ui.f.sub, unit, bx0 + 8.0, cy + fh / 2.0, 20.0, &ui.dim);
                ui.text_r(&ui.f.small, i18n::t("Clic: repetir"), bx1 - 4.0, by1 - 26.0, 16.0, &ui.faint);
            } else {
                ui.glyph(&d.glyph_l, "\u{EC4A}", (bx0 + bx1) / 2.0 - 20.0, cy - 30.0, 40.0, 40.0, &ui.wa(0.5 + 0.4 * hot));
                ui.text_c(&ui.f.sub, &fit(ui, &ui.f.sub, &spd_txt, bx1 - bx0 - 8.0), (bx0 + bx1) / 2.0, cy + 16.0, 20.0, &ui.wa(0.6 + 0.3 * hot));
            }
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(bx0 - 8.0, by0, bx1 + 8.0, by1), 3);
        }
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        if right { return None; }
        match id? {
            2 => probe(&NET_PUB, public_ip_job),
            3 => probe(&NET_SPEED, speed_job),
            _ => return None,
        }
        self.busy = true;
        Some(Box::new(|| {}))
    }
    fn tick(&mut self) -> bool {
        // La conexión se relee cada 15 s; mientras hay una consulta en curso, se repinta
        if self.read_at.is_some_and(|a| a.elapsed().as_secs() >= 15) { let (s, i) = (self.ssid.clone(), self.ip.clone()); self.refresh(); if s != self.ssid || i != self.ip { return true; } }
        self.busy || matches!(*NET_PUB.lock().unwrap(), Probe::Busy(_)) || matches!(*NET_SPEED.lock().unwrap(), Probe::Busy(_))
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.busy }
}

// ================================================================ tiempo de pantalla por app
/// Cada cuánto se mira la app activa.
const SCREEN_STEP: u64 = 5;
/// Sin tocar teclado ni ratón en este rato, no cuenta (se ha ido o está viendo algo de lejos).
const SCREEN_IDLE_S: u32 = 180;
/// Días que se guardan.
const SCREEN_KEEP: i64 = 30;

fn screen_path() -> String { sys::config_dir() + "\\tiempo_pantalla.txt" }

/// Día (desde 1970) → app → segundos.
type ScreenDays = std::collections::BTreeMap<i64, HashMap<String, u64>>;

static SCREEN: Mutex<Option<ScreenDays>> = Mutex::new(None);
static SCREEN_THREAD: std::sync::Once = std::sync::Once::new();

/// «2026-12-13<TAB>App<TAB>segundos» por línea.
fn parse_screen(s: &str) -> ScreenDays {
    let mut m = ScreenDays::new();
    for l in s.lines() {
        let mut it = l.split('\t');
        let (Some(d), Some(app), Some(secs)) = (it.next(), it.next(), it.next()) else { continue };
        let mut p = d.trim().split('-').map(|x| x.parse::<i32>().ok());
        let (Some(Some(y)), Some(Some(mo)), Some(Some(dd))) = (p.next(), p.next(), p.next()) else { continue };
        let (Ok(secs), app) = (secs.trim().parse::<u64>(), app.trim()) else { continue };
        if app.is_empty() || !(1..=12).contains(&mo) || !(1..=31).contains(&dd) { continue; }
        *m.entry(crate::deskw3::days_from_civil(y, mo as u32, dd as u32)).or_default().entry(app.to_string()).or_default() += secs;
    }
    m
}

fn fmt_screen(m: &ScreenDays, today: i64) -> String {
    let mut out = String::new();
    for (d, apps) in m.range(today - SCREEN_KEEP + 1..) {
        let (y, mo, dd) = crate::deskw3::civil_from_days(*d);
        let mut v: Vec<_> = apps.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (app, s) in v { out += &format!("{y:04}-{mo:02}-{dd:02}\t{app}\t{s}\n"); }
    }
    out
}

/// «2 h 5 min», «12 min», «<1 min».
fn fmt_dur(secs: u64) -> String {
    let m = secs / 60;
    if m == 0 { return i18n::t("<1 min").to_string(); }
    if m < 60 { return format!("{m} min"); }
    if m % 60 == 0 { format!("{} h", m / 60) } else { format!("{} h {} min", m / 60, m % 60) }
}

/// App activa ahora mismo, si cuenta: ni el escritorio, ni la propia barra, ni la pantalla de bloqueo, ni sin usar.
fn screen_sample() -> Option<String> {
    unsafe {
        let mut li = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut li).as_bool() && windows::Win32::System::SystemInformation::GetTickCount().wrapping_sub(li.dwTime) > SCREEN_IDLE_S * 1000 { return None; }
        let fg = GetForegroundWindow();
        if fg.0.is_null() || sys::is_shell_window(fg) || sys::window_pid(fg) == std::process::id() { return None; }
        let n = crate::app_name_of(fg)?;
        (!n.eq_ignore_ascii_case("lockapp")).then_some(n)
    }
}

/// Empieza a contar (una vez, al crear el widget): lo de cada día se queda en tiempo_pantalla.txt y no sale del equipo.
fn start_screen_tracker() {
    if sys::demo() { return; }
    SCREEN_THREAD.call_once(|| { std::thread::spawn(|| {
        *SCREEN.lock().unwrap() = Some(parse_screen(&std::fs::read_to_string(screen_path()).unwrap_or_default()));
        let mut n = 0u32;
        let mut dirty = false;
        loop {
            std::thread::sleep(Duration::from_secs(SCREEN_STEP));
            if let Some(app) = screen_sample() {
                let today = crate::deskw3::today();
                if let Some(m) = SCREEN.lock().unwrap().as_mut() { *m.entry(today).or_default().entry(app).or_default() += SCREEN_STEP; }
                dirty = true;
            }
            n += 1;
            // Al disco una vez por minuto (si ha cambiado algo)
            if dirty && n % 12 == 0 {
                let s = SCREEN.lock().unwrap().as_ref().map(|m| fmt_screen(m, crate::deskw3::today()));
                if let Some(s) = s { write_atomic(&screen_path(), &s); }
                dirty = false;
            }
        }
    }); });
}

fn demo_screen(today: i64) -> ScreenDays {
    let mut m = ScreenDays::new();
    if desk::shot_empty() { return m; }
    let apps = [("Chrome", 8040u64), ("Code", 5880), ("Spotify", 3120), ("Slack", 2460), ("Explorador", 1080), ("Word", 720), ("Terminal", 540)];
    m.insert(today, apps.iter().map(|(a, s)| (i18n::t(a).to_string(), *s)).collect());
    for (i, tot) in [15000u64, 18120, 13500, 22800, 19800, 7800].iter().enumerate() {
        m.insert(today - 6 + i as i64, HashMap::from([("Chrome".to_string(), tot / 2), ("Code".to_string(), tot - tot / 2)]));
    }
    m
}

/// Lo que se pinta: apps de hoy (de más a menos), total de hoy y totales de los últimos 7 días.
#[derive(Clone, PartialEq, Default)]
struct ScreenSnap { apps: Vec<(String, u64)>, total: u64, week: Vec<(i64, u64)> }

fn screen_snap() -> ScreenSnap {
    let today = crate::deskw3::today();
    let g = SCREEN.lock().unwrap();
    let demo;
    let m = if sys::demo() { demo = demo_screen(today); &demo } else { match g.as_ref() { Some(m) => m, None => return ScreenSnap::default() } };
    let mut apps: Vec<(String, u64)> = m.get(&today).map(|a| a.iter().map(|(k, v)| (k.clone(), *v)).collect()).unwrap_or_default();
    apps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let total = apps.iter().map(|a| a.1).sum();
    let week = (0..7).map(|i| { let d = today - 6 + i; (d, m.get(&d).map(|a| a.values().sum()).unwrap_or(0)) }).collect();
    ScreenSnap { apps, total, week }
}

#[derive(Default)]
pub struct ScreenW { snap: ScreenSnap, loaded: bool, grow: f32, moving: bool }

impl ScreenW {
    /// Barras de los últimos 7 días (hoy, en blanco; los demás, tenues) con la inicial del día debajo.
    fn week(&self, ui: &Ui, x0: f32, y0: f32, x1: f32, y1: f32) {
        let max = self.snap.week.iter().map(|w| w.1).max().unwrap_or(0).max(3600) as f32;
        let n = self.snap.week.len().max(1);
        let cw = (x1 - x0) / n as f32;
        let bw = (cw * 0.5).min(18.0);
        let base = y1 - 20.0;
        for (i, (d, s)) in self.snap.week.iter().enumerate() {
            let cx = x0 + cw * (i as f32 + 0.5);
            let hh = ((base - y0) * (*s as f32 / max) * self.grow).max(if *s > 0 { 3.0 } else { 0.0 });
            let today = i == n - 1;
            unsafe {
                ui.rt.FillRoundedRectangle(&rrect(rect(cx - bw / 2.0, y0, cx + bw / 2.0, base), 4.0), &ui.wa(0.05));
                if hh > 0.0 { ui.rt.FillRoundedRectangle(&rrect(rect(cx - bw / 2.0, base - hh, cx + bw / 2.0, base), 4.0), &ui.wa(if today { 0.95 } else { 0.4 })); }
            }
            // 1970-01-01 fue jueves: (d + 4) % 7 da 0 = domingo
            let wd = (d + 4).rem_euclid(7) as usize;
            ui.text_c(&ui.f.small, &i18n::weekday_short(wd).chars().take(1).collect::<String>(), cx, base + 4.0, 16.0, if today { &ui.white } else { &ui.faint });
        }
    }
    /// Filas de apps: nombre y tiempo, con una barra proporcional a la que más.
    fn rows(&self, ui: &Ui, t: f32, x0: f32, x1: f32, y0: f32, y1: f32, rh: f32) {
        let max = self.snap.apps.first().map(|a| a.1).unwrap_or(1).max(1) as f32;
        let n = (((y1 - y0) / rh).floor() as usize).max(1);
        for (i, (app, s)) in self.snap.apps.iter().take(n).enumerate() {
            let y = y0 + i as f32 * rh;
            let k = ez(t, 0.1 + 0.04 * i as f32, 0.45);
            popup::push_alpha(ui.rt, k);
            let dur = fmt_dur(*s);
            ui.text_r(&ui.f.sub, &dur, x1, y, 22.0, &ui.dim);
            ui.text(&ui.f.name, &fit(ui, &ui.f.name, app, x1 - x0 - 12.0 - dur.chars().count() as f32 * 7.0), x0, y, 22.0, &ui.white);
            unsafe {
                let by = y + 25.0;
                let bw = ((x1 - x0) * (*s as f32 / max) * self.grow).max(4.0);
                ui.rt.FillRoundedRectangle(&rrect(rect(x0, by, x1, by + 4.0), 2.0), &ui.track);
                ui.rt.FillRoundedRectangle(&rrect(rect(x0, by, x0 + bw, by + 4.0), 2.0), &ui.wa(if i == 0 { 0.95 } else { 0.7 }));
                ui.rt.PopLayer();
            }
        }
    }
}

impl Widget for ScreenW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, dt: f32) {
        let l = desk::lay(Kind::ScreenTime);
        let (w, h) = (l.w, l.h);
        if !self.loaded { start_screen_tracker(); self.snap = screen_snap(); self.loaded = true; }
        self.moving = approach(&mut self.grow, ez(t, 0.1, 0.7), dt, 0.25);
        let total = fmt_dur(self.snap.total);
        if self.snap.total == 0 {
            if l.sz != Sz::Pequeno { header(ui, d, i18n::t("Tiempo de pantalla"), "", w); }
            ui.glyph(&d.glyph_l, "\u{E916}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Contando…") } else { i18n::t("Contando el tiempo de cada app…") };
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            return;
        }
        match l.sz {
            Sz::Pequeno => {
                // Total de hoy y la barra de la semana
                ui.text(&ui.f.sub, i18n::t("Hoy"), PAD, PAD - 4.0, 20.0, &ui.dim);
                ui.text(&d.title, &fit(ui, &d.title, &total, w - 2.0 * PAD), PAD, PAD + 16.0, 28.0, &ui.white);
                self.week(ui, PAD, PAD + 58.0, w - PAD, h - PAD + 6.0);
            }
            Sz::Mediano => {
                header(ui, d, i18n::t("Tiempo de pantalla"), &total, w);
                self.rows(ui, t, PAD, w - PAD, 46.0, h - PAD + 4.0, 34.0);
            }
            Sz::Banda | Sz::Extragrande => {
                header(ui, d, i18n::t("Tiempo de pantalla"), &i18n::tf("Hoy: {}", &[&total]), w);
                let mid = if l.sz == Sz::Banda { 300.0 } else { w / 2.0 };
                self.week(ui, PAD, if l.sz == Sz::Banda { 52.0 } else { h - PAD - 190.0 }, mid - PAD, h - PAD + 6.0);
                self.rows(ui, t, mid + PAD, w - PAD, 46.0, h - PAD + 4.0, 34.0);
            }
            Sz::Grande => {
                header(ui, d, i18n::t("Tiempo de pantalla"), &i18n::tf("Hoy: {}", &[&total]), w);
                self.week(ui, PAD, 52.0, w - PAD, 150.0);
                self.rows(ui, t, PAD, w - PAD, 164.0, h - PAD + 4.0, 38.0);
            }
            _ => {
                header(ui, d, i18n::t("Tiempo de pantalla"), "", w);
                ui.text(&d.big, &fit(ui, &d.big, &total, w - 2.0 * PAD), PAD, 44.0, 38.0, &ui.white);
                let y = if l.sz == Sz::Columna { self.week(ui, PAD, 92.0, w - PAD, 200.0); 214.0 } else { 94.0 };
                self.rows(ui, t, PAD, w - PAD, y, h - PAD + 4.0, 38.0);
            }
        }
    }
    fn click(&mut self, _id: Option<u32>, _right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> { None }
    fn tick(&mut self) -> bool {
        // Se repinta cuando cambia algún minuto (no cada 5 s)
        let s = screen_snap();
        let mins = |x: &ScreenSnap| (x.total / 60, x.apps.iter().take(12).map(|a| (a.0.clone(), a.1 / 60)).collect::<Vec<_>>(), x.week.iter().map(|w| w.1 / 60).collect::<Vec<_>>());
        if mins(&s) == mins(&self.snap) { return false; }
        self.snap = s;
        true
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 || self.moving }
    fn smooth(&self) -> bool { self.moving }
    fn frame_ms(&self) -> u32 { 16 }
}

// ================================================================ GitHub: PR, issues y CI de tus repos
fn github_path() -> String { sys::config_dir() + "\\github.txt" }
/// Repos como mucho (la API pública sin token deja 60 consultas por hora y 10 búsquedas por minuto).
const GH_MAX: usize = 3;
/// Cada cuánto se vuelve a preguntar.
const GH_EVERY: u64 = 15 * 60;

/// «dueño/repo» por línea (o la URL de GitHub); sin comentarios ni repetidos.
fn parse_repos(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in s.lines().map(|l| l.trim().trim_start_matches('\u{feff}')) {
        if l.is_empty() || l.starts_with('#') { continue; }
        let l = l.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.").trim_start_matches("github.com/");
        let mut p = l.split('/').filter(|x| !x.is_empty());
        let (Some(o), Some(r)) = (p.next(), p.next()) else { continue };
        let r = r.trim_end_matches(".git");
        let ok = |x: &str| !x.is_empty() && x.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
        if !ok(o) || !ok(r) { continue; }
        let full = format!("{o}/{r}");
        if !out.iter().any(|x| x.eq_ignore_ascii_case(&full)) { out.push(full); }
    }
    out.truncate(GH_MAX);
    out
}

/// Estado de la última ejecución de Actions.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ci { Ok, Fail, Running, None }

#[derive(Clone, PartialEq, Debug)]
struct RepoInfo { repo: String, prs: Option<u32>, issues: Option<u32>, ci: Ci, ci_name: String }

/// Valor de texto de `"key":"…"` (la primera vez que sale), con los escapes básicos.
fn jstr(s: &str, key: &str) -> Option<String> {
    let k = format!("\"{key}\":\"");
    let rest = &s[s.find(&k)? + k.len()..];
    let mut out = String::new();
    let mut it = rest.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Some(out),
            '\\' => match it.next()? { 'n' => out.push(' '), 'u' => { let h: String = it.by_ref().take(4).collect(); out.push(char::from_u32(u32::from_str_radix(&h, 16).ok()?).unwrap_or('?')); } c => out.push(c) },
            c => out.push(c),
        }
    }
    None
}

/// La última ejecución de Actions de la respuesta de `/actions/runs?per_page=1`.
fn parse_runs(s: &str) -> (Ci, String) {
    let Some(i) = s.find("\"workflow_runs\":[") else { return (Ci::None, String::new()) };
    let r = &s[i..];
    if r.starts_with("\"workflow_runs\":[]") { return (Ci::None, String::new()); }
    let name = jstr(r, "name").unwrap_or_default();
    let ci = match (jstr(r, "status").as_deref(), jstr(r, "conclusion").as_deref()) {
        (Some("completed"), Some("success" | "skipped" | "neutral")) => Ci::Ok,
        (Some("completed"), _) => Ci::Fail,
        (Some(_), _) => Ci::Running,
        _ => Ci::None,
    };
    (ci, name)
}

fn gh_get(url: &str) -> Option<String> { crate::net::fetch_ex(url, 512 * 1024).ok().map(|b| String::from_utf8_lossy(&b.0).into_owned()) }

fn fetch_repo(repo: &str) -> RepoInfo {
    let count = |kind: &str| gh_get(&format!("https://api.github.com/search/issues?q=repo:{repo}+type:{kind}+state:open&per_page=1"))
        .and_then(|b| crate::json_num(&b, "total_count")).map(|n| n as u32);
    let (ci, ci_name) = gh_get(&format!("https://api.github.com/repos/{repo}/actions/runs?per_page=1")).map(|b| parse_runs(&b)).unwrap_or((Ci::None, String::new()));
    RepoInfo { repo: repo.to_string(), prs: count("pr"), issues: count("issue"), ci, ci_name }
}

fn demo_repos() -> Vec<RepoInfo> {
    if desk::shot_empty() { return Vec::new(); }
    let r = |repo: &str, p, i, ci, n: &str| RepoInfo { repo: repo.into(), prs: Some(p), issues: Some(i), ci, ci_name: n.into() };
    vec![r("lucia-dev/tienda-web", 3, 12, Ci::Ok, "CI"), r("lucia-dev/notas-app", 1, 4, Ci::Running, "Build"), r("estudio-norte/blog", 0, 2, Ci::Fail, "Tests")]
}

/// Lo último leído y cuándo (todo en memoria).
static GH: Mutex<Option<(Vec<String>, Instant, Vec<RepoInfo>)>> = Mutex::new(None);
static GH_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Pregunta en otro hilo si la lista ha cambiado o hace 15 min de la última vez.
fn gh_refresh(repos: &[String], force: bool) {
    let stale = match GH.lock().unwrap().as_ref() { Some((r, at, _)) => force || r != repos || at.elapsed().as_secs() >= GH_EVERY, None => true };
    if !stale || repos.is_empty() || GH_BUSY.swap(true, Ordering::SeqCst) { return; }
    let repos = repos.to_vec();
    std::thread::spawn(move || {
        let infos: Vec<RepoInfo> = repos.iter().map(|r| fetch_repo(r)).collect();
        *GH.lock().unwrap() = Some((repos, Instant::now(), infos));
        GH_BUSY.store(false, Ordering::SeqCst);
    });
}

fn github_example() -> String { format!("{}\nPelayoNaredo/glassbar\n", i18n::t("# Un repositorio público por línea: dueño/repo (como mucho 3)")) }

fn ci_text(ci: Ci) -> &'static str {
    i18n::t(match ci { Ci::Ok => "Correcto", Ci::Fail => "Fallido", Ci::Running => "En curso", Ci::None => "Sin CI" })
}

#[derive(Default)]
pub struct GitHubW { repos: Vec<String>, infos: Vec<RepoInfo>, loaded: bool, mtime: Option<SystemTime>, t0: Option<Instant> }

impl GitHubW {
    fn load(&mut self) {
        if sys::demo() { self.infos = demo_repos(); self.repos = self.infos.iter().map(|i| i.repo.clone()).collect(); }
        else { self.repos = parse_repos(&std::fs::read_to_string(github_path()).unwrap_or_default()); gh_refresh(&self.repos, false); self.pull(); }
        self.mtime = mtime(&github_path());
        self.loaded = true;
    }
    /// Toma lo último leído (si es de esta lista).
    fn pull(&mut self) -> bool {
        if sys::demo() { return false; }
        let g = GH.lock().unwrap();
        let new = match g.as_ref() { Some((r, _, i)) if *r == self.repos => i.clone(), _ => Vec::new() };
        if new == self.infos { return false; }
        self.infos = new;
        true
    }
    /// Punto del estado del CI (verde, rojo o ámbar que late) y su texto.
    fn ci_dot(&self, ui: &Ui, ci: Ci, x: f32, cy: f32) {
        let a = if ci == Ci::Running { 0.55 + 0.45 * (self.t0.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0) * 3.0).sin().abs() } else { 1.0 };
        let c = match ci { Ci::Ok => rgba(0.36, 0.82, 0.5, 1.0), Ci::Fail => rgba(1.0, 0.42, 0.38, 1.0), Ci::Running => rgba(1.0, 0.76, 0.32, a), Ci::None => rgba(1.0, 1.0, 1.0, 0.3) };
        unsafe { ui.rt.FillEllipse(&ellipse(x, cy, 4.0), &ui.brush(c)); }
    }
}

fn num_or_dash(n: Option<u32>) -> String { n.map(|n| n.to_string()).unwrap_or_else(|| "—".into()) }

impl Widget for GitHubW {
    fn layouts(&self) -> bool { true }
    fn paint(&mut self, ui: &mut Ui, d: &DFonts, t: f32, _dt: f32) {
        let l = desk::lay(Kind::GitHub);
        let (w, h) = (l.w, l.h);
        if !self.loaded { self.load(); }
        if self.t0.is_none() { self.t0 = Some(Instant::now()); }
        if self.repos.is_empty() {
            if l.sz != Sz::Pequeno { header(ui, d, "GitHub", "", w); }
            ui.glyph(&d.glyph_l, "\u{E943}", w / 2.0 - 20.0, h / 2.0 - 30.0, 40.0, 40.0, &ui.faint);
            let msg = if matches!(l.sz, Sz::Pequeno | Sz::Alto) { i18n::t("Clic: añadir") } else { i18n::t("Clic para añadir un repositorio") };
            ui.text_c(&ui.f.sub, msg, w / 2.0, h / 2.0 + 14.0, 18.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 1);
            return;
        }
        if self.infos.is_empty() {
            if l.sz != Sz::Pequeno { header(ui, d, "GitHub", "", w); }
            ui.text_c(&ui.f.sub, i18n::t("Consultando GitHub…"), w / 2.0, h / 2.0 - 10.0, 20.0, &ui.dim);
            return;
        }
        let split = |r: &str| { let (o, n) = r.split_once('/').unwrap_or(("", r)); (o.to_string(), n.to_string()) };
        if l.sz == Sz::Pequeno {
            let i = &self.infos[0];
            let (o, n) = split(&i.repo);
            ui.text(&ui.f.name, &fit(ui, &ui.f.name, &n, w - 2.0 * PAD), PAD, PAD - 4.0, 24.0, &ui.white);
            ui.text(&ui.f.small, &fit(ui, &ui.f.small, &o, w - 2.0 * PAD), PAD, PAD + 18.0, 16.0, &ui.dim);
            let cw = (w - 2.0 * PAD) / 2.0;
            for (k, (v, lab)) in [(i.prs, "PR"), (i.issues, i18n::t("Issues"))].iter().enumerate() {
                let x = PAD + k as f32 * cw;
                ui.text(&d.big, &num_or_dash(*v), x, PAD + 44.0, 38.0, &ui.white);
                ui.text(&ui.f.small, lab, x + 1.0, PAD + 84.0, 16.0, &ui.dim);
            }
            self.ci_dot(ui, i.ci, PAD + 4.0, h - PAD - 6.0);
            ui.text(&ui.f.small, &fit(ui, &ui.f.small, ci_text(i.ci), w - 2.0 * PAD - 14.0), PAD + 14.0, h - PAD - 14.0, 16.0, &ui.dim);
            ui.hit(rect(0.0, 0.0, w, h), 100);
            return;
        }
        header(ui, d, "GitHub", "", w);
        if l.sz == Sz::Banda {
            // Una columna por repo
            let n = self.infos.len().max(1);
            let cw = (w - 2.0 * PAD) / n as f32;
            for (k, i) in self.infos.iter().enumerate() {
                let x0 = PAD + k as f32 * cw;
                let a = ez(t, 0.06 + 0.06 * k as f32, 0.45);
                popup::push_alpha(ui.rt, a);
                let hot = ui.heat(100 + k as u32);
                ui.card_k(rect(x0 - 6.0, 46.0, x0 + cw - 10.0, h - PAD + 6.0), hot);
                let (_, nm) = split(&i.repo);
                ui.text(&ui.f.name, &fit(ui, &ui.f.name, &nm, cw - 24.0), x0 + 4.0, 50.0, 24.0, &ui.white);
                ui.text(&d.title, &num_or_dash(i.prs), x0 + 4.0, 78.0, 28.0, &ui.white);
                ui.text(&ui.f.small, "PR", x0 + 4.0, 106.0, 16.0, &ui.dim);
                ui.text(&d.title, &num_or_dash(i.issues), x0 + 74.0, 78.0, 28.0, &ui.white);
                ui.text(&ui.f.small, i18n::t("Issues"), x0 + 74.0, 106.0, 16.0, &ui.dim);
                self.ci_dot(ui, i.ci, x0 + 8.0, h - PAD - 6.0);
                ui.text(&ui.f.small, &fit(ui, &ui.f.small, ci_text(i.ci), cw - 40.0), x0 + 18.0, h - PAD - 14.0, 16.0, &ui.dim);
                unsafe { ui.rt.PopLayer(); }
                ui.hit(rect(x0 - 6.0, 46.0, x0 + cw - 10.0, h - PAD + 6.0), 100 + k as u32);
            }
            return;
        }
        // Filas: nombre y dueño, «3 PR · 12 issues» y el CI a la derecha
        let narrow = w < 250.0;
        let rh = if h < 200.0 { 52.0 } else { 64.0 };
        let rows = (((h - 46.0 - PAD + 8.0) / rh).floor() as usize).max(1);
        for (k, i) in self.infos.iter().take(rows).enumerate() {
            let y = 46.0 + k as f32 * rh;
            let a = ez(t, 0.06 + 0.06 * k as f32, 0.45);
            popup::push_alpha(ui.rt, a);
            let hot = ui.heat(100 + k as u32);
            ui.card_k(rect(PAD - 8.0, y + 2.0, w - PAD + 8.0, y + rh - 4.0), hot);
            let (o, nm) = split(&i.repo);
            let ci_w = if narrow { 0.0 } else { 96.0 };
            ui.text(&ui.f.name, &fit(ui, &ui.f.name, &nm, w - 2.0 * PAD - ci_w), PAD, y + 4.0, 24.0, &ui.white);
            let counts = i18n::tf("{} PR · {} issues", &[&num_or_dash(i.prs), &num_or_dash(i.issues)]);
            let sub = if narrow || o.is_empty() { counts } else { format!("{o} · {counts}") };
            ui.text(&ui.f.small, &fit(ui, &ui.f.small, &sub, w - 2.0 * PAD - ci_w), PAD, y + 27.0, 16.0, &ui.dim);
            if !narrow {
                let label = if i.ci_name.is_empty() || i.ci == Ci::None { ci_text(i.ci).to_string() } else { format!("{} · {}", i.ci_name, ci_text(i.ci)) };
                let lw = fit(ui, &ui.f.small, &label, ci_w - 14.0);
                ui.text_r(&ui.f.small, &lw, w - PAD, y + 4.0, 24.0, &ui.dim);
                // El punto, a la izquierda del texto (alineado a la derecha)
                let tw = ui.p.width(&ui.f.small, &lw);
                self.ci_dot(ui, i.ci, w - PAD - tw - 9.0, y + 16.0);
            } else {
                self.ci_dot(ui, i.ci, w - PAD - 4.0, y + 16.0);
            }
            unsafe { ui.rt.PopLayer(); }
            ui.hit(rect(PAD - 8.0, y, w - PAD + 8.0, y + rh - 2.0), 100 + k as u32);
        }
    }
    fn click(&mut self, id: Option<u32>, right: bool, _pt: POINT) -> Option<Box<dyn FnOnce()>> {
        let id = id?;
        if sys::demo() { return None; }
        if id == 1 || right { return Some(Box::new(|| open_cfg_file(github_path(), github_example()))); }
        let i = self.infos.get((id - 100) as usize)?;
        // Al repo: a sus Actions si el CI ha fallado, si no a sus PR
        let url = format!("https://github.com/{}/{}", i.repo, if i.ci == Ci::Fail { "actions" } else { "pulls" });
        Some(Box::new(move || sys::open(&url)))
    }
    fn tick(&mut self) -> bool {
        if !self.loaded { return false; }
        if !sys::demo() && mtime(&github_path()) != self.mtime { self.load(); return true; }
        if !sys::demo() { gh_refresh(&self.repos, false); }
        self.pull() || self.infos.iter().any(|i| i.ci == Ci::Running)
    }
    fn animating(&self, t: f32) -> bool { t < 1.2 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frase_del_dia() {
        // Ninguna se repite en tantos días seguidos como frases hay; el clic pasa a otra
        let all: std::collections::HashSet<&str> = (0..QUOTES.len() as i64).map(|d| quote_of(20_000 + d, 0).0).collect();
        assert_eq!(all.len(), QUOTES.len());
        assert_ne!(quote_of(5, 0), quote_of(5, 1));
    }

    #[test]
    fn habitos_y_racha() {
        assert_eq!(parse_habits("# c\nLeer\n\n Leer \nCaminar"), vec!["Leer".to_string(), "Caminar".into()]);
        let hoy = crate::deskw3::days_from_civil(2026, 12, 13);
        let log = parse_log("2026-12-13\tLeer\n2026-12-12\tLeer\n2026-12-11\tLeer\n2026-12-09\tLeer\n2026-12-12\tCaminar\nbasura\n2026-13-01\tLeer\n");
        assert_eq!(streak(&log["Leer"], hoy), 3);
        // Hoy aún sin hacer: la racha de ayer sigue contando
        assert_eq!(streak(&log["Caminar"], hoy), 1);
        assert_eq!(streak(&Default::default(), hoy), 0);
        let s = fmt_log(&log, hoy);
        assert_eq!(parse_log(&s), log);
        assert!(s.starts_with("2026-12-09\tLeer\n"));
        // Lo de hace más de 400 días se olvida
        assert!(fmt_log(&parse_log("2020-01-01\tLeer\n"), hoy).is_empty());
    }

    #[test]
    fn red_ip_y_velocidad() {
        assert_eq!(parse_trace_ip("fl=1\nh=www.cloudflare.com\nip=203.0.113.24\nts=1\n").as_deref(), Some("203.0.113.24"));
        assert_eq!(parse_trace_ip("ip=2001:db8::1\n").as_deref(), Some("2001:db8::1"));
        assert_eq!(parse_trace_ip("ip=<html>\n"), None);
        assert!((mbps(10_000_000, 1.0) - 80.0).abs() < 0.01);
        assert_eq!(fmt_mbps(412.6), "413 Mb/s");
        assert_eq!(fmt_mbps(42.25), "42.2 Mb/s");
    }

    #[test]
    #[ignore]
    fn red_real() {
        // Mundo real: cargo test --release -- --ignored red_real --nocapture
        let ip = public_ip_job();
        println!("ip pública: {ip:?}");
        assert!(ip.is_some());
        println!("local: {:?}  velocidad: {:?}", local_ip(), speed_job());
    }

    #[test]
    fn tiempo_de_pantalla() {
        let hoy = crate::deskw3::days_from_civil(2026, 12, 13);
        let m = parse_screen("2026-12-13\tChrome\t120\n2026-12-13\tChrome\t60\n2026-12-12\tCode\t3600\nbasura\n2026-12-13\t\t5\n2026-12-13\tX\tno\n2025-01-01\tViejo\t9\n");
        assert_eq!(m[&hoy]["Chrome"], 180);
        assert_eq!(m[&(hoy - 1)]["Code"], 3600);
        // Lo de hace más de un mes no se vuelve a escribir
        let s = fmt_screen(&m, hoy);
        assert!(!s.contains("Viejo"));
        assert_eq!(parse_screen(&s)[&hoy]["Chrome"], 180);
        assert_eq!(fmt_dur(30), "<1 min");
        assert_eq!(fmt_dur(12 * 60 + 5), "12 min");
        assert_eq!(fmt_dur(2 * 3600), "2 h");
        assert_eq!(fmt_dur(2 * 3600 + 5 * 60), "2 h 5 min");
    }

    #[test]
    fn repos_de_github() {
        assert_eq!(parse_repos("# c\nPelayoNaredo/glassbar\nhttps://github.com/rust-lang/rust/pulls\npelayonaredo/glassbar\nmal\nmal/rep o\na/b.git\nc/d\n"),
            vec!["PelayoNaredo/glassbar".to_string(), "rust-lang/rust".into(), "a/b".into()]);
        let runs = r#"{"total_count":5,"workflow_runs":[{"id":1,"name":"CI","head_branch":"main","status":"completed","conclusion":"failure","head_commit":{"message":"x"}}]}"#;
        assert_eq!(parse_runs(runs), (Ci::Fail, "CI".to_string()));
        assert_eq!(parse_runs(&runs.replace("failure", "success")).0, Ci::Ok);
        assert_eq!(parse_runs(r#"{"workflow_runs":[{"name":"B","status":"in_progress","conclusion":null}]}"#).0, Ci::Running);
        assert_eq!(parse_runs(r#"{"total_count":0,"workflow_runs":[]}"#).0, Ci::None);
        assert_eq!(jstr(r#"{"name":"a\"bé"}"#, "name").as_deref(), Some("a\"bé"));
    }

    #[test]
    #[ignore]
    fn github_real() {
        // Mundo real: cargo test --release -- --ignored github_real --nocapture
        let i = fetch_repo("rust-lang/rust");
        println!("{i:?}");
        assert!(i.prs.is_some() && i.issues.is_some());
    }

    #[test]
    fn archivo_de_enlaces() {
        let l = parse_links("# comentario\nCorreo = mailto:a@b.c\n\n  Descargas =C:\\Users\\x\\Downloads  \nhttps://ejemplo.com/?a=1\n= nada\nSolo nombre =\nC:\\Proyectos\\");
        assert_eq!(l, vec![
            ("Correo".into(), "mailto:a@b.c".into()),
            ("Descargas".into(), "C:\\Users\\x\\Downloads".into()),
            ("ejemplo.com".into(), "https://ejemplo.com/?a=1".into()),
            ("nada".into(), "nada".into()),
            ("Proyectos".into(), "C:\\Proyectos\\".into()),
        ]);
        assert_eq!(dest_kind("https://x.com"), Dest::Web);
        assert_eq!(dest_kind("mailto:x"), Dest::Mail);
        assert_eq!(dest_kind("notepad"), Dest::App);
        assert_eq!(dest_kind("C:\\Windows\\notepad.exe"), Dest::App);
        assert_eq!(dest_kind("C:\\algo\\"), Dest::Folder);
        assert_eq!(dest_kind("C:\\no-existe\\informe.pdf"), Dest::File);
        assert_eq!(expand("%NO_EXISTE_GB%\\a"), "%NO_EXISTE_GB%\\a");
        assert_eq!(expand("a % b"), "a % b");
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(expand("%SystemRoot%\\y"), format!("{root}\\y"));
    }
}
