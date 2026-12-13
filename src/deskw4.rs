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
struct NFonts { body: IDWriteTextFormat }
thread_local! { static NF: std::cell::OnceCell<Rc<NFonts>> = const { std::cell::OnceCell::new() }; }

fn nfonts(ui: &Ui) -> Rc<NFonts> {
    NF.with(|c| c.get_or_init(|| {
        let dw = ui.p.dw;
        Rc::new(NFonts {
            body: make_format(dw, FONT, 14.0, DWRITE_FONT_WEIGHT_NORMAL),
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
