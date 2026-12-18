//! Annotated capture: freeze the screen, pick an area, mark it up (arrows, boxes, text, pixelate, pen) and
//! copy, save to `Pictures\Glassbar` or pin it on screen. Logic lives in `modelo`; `shot` renders offscreen.

pub mod model;
pub mod shot;

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};

use crate::i18n::t;
use crate::picker::Surface;
use model::*;

/// An overlay is open (never two at once).
static OPEN: AtomicBool = AtomicBool::new(false);

/// Opens the annotated capture (own thread, after the menu or search has had time to close).
pub fn open() {
    if OPEN.swap(true, Ordering::AcqRel) { return; }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(300));
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        // Physical coordinates on this thread, whatever the rest of the process uses
        let prev = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let done = layer::run();
        OPEN.store(false, Ordering::Release);
        if let Some(h) = done { finish(h); }
        if !prev.0.is_null() { unsafe { SetThreadDpiAwarenessContext(prev); } }
    });
}

/// Overlay result: the composed image and where it was on screen.
struct Done { action: Action, px: Vec<u8>, w: i32, h: i32, x: i32, y: i32 }

fn finish(h: Done) {
    match h.action {
        Action::CopyImage => {
            crate::share_shot::copy_image(h.w, h.h, &h.px);
            crate::live::note("\u{E8C8}", t("Captura copiada"));
        }
        Action::Save => save(&h.px, h.w, h.h),
        Action::Pin => pinned::open(h.px, h.w, h.h, h.x, h.y),
        Action::Close => {}
    }
}

/// Saves to `Pictures\Glassbar`; the island shows the thumbnail (click opens it).
fn save(px: &[u8], w: i32, h: i32) {
    static VERSION: AtomicU64 = AtomicU64::new(1 << 40);
    let path = crate::share_shot::new_path().and_then(|r| crate::desk::shot::save_png(&r, w as u32, h as u32, px).map(|_| r));
    match path {
        Some(r) => {
            let thumb = crate::load_file_square(&r).map(Arc::new);
            *crate::live::LAST_FILE.lock().unwrap() = Some((r, thumb, VERSION.fetch_add(1, Ordering::Relaxed)));
            crate::live::show(crate::live::Hud::Shot, 4000);
        }
        None => crate::live::note("\u{E783}", t("No se pudo guardar la captura")),
    }
}


fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn color(c: u32, a: f32) -> D2D1_COLOR_F {
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    rgba(f(16), f(8), f(0), a)
}
fn rect(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn v2(p: P) -> Vector2 { Vector2 { X: p.0, Y: p.1 } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().collect() }
fn luminance(c: u32) -> f32 {
    let f = |s: u32| ((c >> s) & 0xFF) as f32 / 255.0;
    0.2126 * f(16) + 0.7152 * f(8) + 0.0722 * f(0)
}
const IDENT: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

/// Glassbar's accent as 0xRRGGBB.
fn accent() -> u32 {
    let c = crate::profiles::accent(1.0);
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    (q(c.r) << 16) | (q(c.g) << 8) | q(c.b)
}

/// Font kinds used by the capture.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Font { Text, Bold, Icons }

/// Factories, fonts and stroke styles (one per thread).
pub(crate) struct Painter {
    fac: ID2D1Factory,
    dw: IDWriteFactory,
    family: Vec<u16>,
    fmts: RefCell<HashMap<(Font, u32), IDWriteTextFormat>>,
    round_stroke: Option<ID2D1StrokeStyle>,
    dashed: Option<ID2D1StrokeStyle>,
}

impl Painter {
    pub(crate) fn new() -> Option<Painter> {
        unsafe {
            let fac = crate::popup::factory()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let family = crate::picker::pick_family(&dw);
            let round_stroke = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, ..Default::default()
            }, None).ok();
            let dashed = fac.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM, ..Default::default()
            }, Some(&[4.0, 3.0])).ok();
            Some(Painter { fac, dw, family, fmts: RefCell::new(HashMap::new()), round_stroke, dashed })
        }
    }

    fn text_format(&self, l: Font, size: f32) -> Option<IDWriteTextFormat> {
        let k = (l, (size * 10.0).round() as u32);
        if let Some(f) = self.fmts.borrow().get(&k) { return Some(f.clone()); }
        let f = unsafe {
            let (fam, weight) = match l {
                Font::Icons => (w!("Segoe Fluent Icons"), DWRITE_FONT_WEIGHT_REGULAR),
                Font::Bold => (PCWSTR(self.family.as_ptr()), DWRITE_FONT_WEIGHT_SEMI_BOLD),
                Font::Text => (PCWSTR(self.family.as_ptr()), DWRITE_FONT_WEIGHT_NORMAL),
            };
            let f = self.dw.CreateTextFormat(fam, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("")).ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            if l == Font::Icons {
                let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            f
        };
        self.fmts.borrow_mut().insert(k, f.clone());
        Some(f)
    }

    /// Single-line text box: (width, height).
    fn measure(&self, l: Font, size: f32, s: &str) -> (f32, f32) {
        unsafe {
            let Some(f) = self.text_format(l, size) else { return (0.0, size) };
            let Ok(lay) = self.dw.CreateTextLayout(&wide(s), &f, 10000.0, 1000.0) else { return (0.0, size) };
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut m);
            (m.widthIncludingTrailingWhitespace, m.height)
        }
    }

    fn text(&self, rt: &ID2D1RenderTarget, l: Font, size: f32, s: &str, p: P, c: D2D1_COLOR_F) {
        unsafe {
            let (Some(f), Ok(b)) = (self.text_format(l, size), rt.CreateSolidColorBrush(&c, None)) else { return };
            if let Ok(lay) = self.dw.CreateTextLayout(&wide(s), &f, 10000.0, 1000.0) {
                rt.DrawTextLayout(v2(p), &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        }
    }

    fn icon(&self, rt: &ID2D1RenderTarget, glyph: &str, bounds: [f32; 4], size: f32, c: D2D1_COLOR_F) {
        unsafe {
            let (Some(f), Ok(b)) = (self.text_format(Font::Icons, size), rt.CreateSolidColorBrush(&c, None)) else { return };
            rt.DrawText(&wide(glyph), &f, &rect(bounds[0], bounds[1], bounds[2], bounds[3]), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Dark pill with text; `p` is its corner. Returns its box.
    fn pill(&self, rt: &ID2D1RenderTarget, s: f32, txt: &str, p: P) -> [f32; 4] {
        let (tw, th) = self.measure(Font::Text, 12.0 * s, txt);
        let (pw, ph) = ((tw + 18.0 * s).round(), (th + 9.0 * s).round());
        unsafe {
            let r = rect(p.0, p.1, p.0 + pw, p.1 + ph);
            if let Ok(b) = rt.CreateSolidColorBrush(&rgba(0.08, 0.08, 0.09, 0.84), None) { rt.FillRoundedRectangle(&rr(r, ph / 2.0), &b); }
            if let Ok(b) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.14), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), ph / 2.0 - 0.5), &b, 1.0, None);
            }
        }
        self.text(rt, Font::Text, 12.0 * s, txt, ((p.0 + 9.0 * s).round(), (p.1 + (ph - th) / 2.0).round()), rgba(1.0, 1.0, 1.0, 0.95));
        [p.0, p.1, p.0 + pw, p.1 + ph]
    }

    fn path_geometry(&self, points: &[P], closed: bool, off: P) -> Option<ID2D1PathGeometry> {
        unsafe {
            let g = self.fac.CreatePathGeometry().ok()?;
            let k = g.Open().ok()?;
            let mv = |q: &P| v2((q.0 + off.0, q.1 + off.1));
            k.BeginFigure(mv(points.first()?), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            let rest: Vec<Vector2> = points[1..].iter().map(mv).collect();
            k.AddLines(&rest);
            k.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            k.Close().ok()?;
            Some(g)
        }
    }

    /// One annotation (offset by `off`). Pixelation isn't drawn: it's already in the image.
    fn annotation(&self, rt: &ID2D1RenderTarget, a: &Annotation, off: P) {
        let g = a.stroke_width;
        // Soft shadow in the opposite tone so it reads on any background
        let shadow = if luminance(a.color) > 0.5 { rgba(0.0, 0.0, 0.0, 0.32) } else { rgba(1.0, 1.0, 1.0, 0.4) };
        let d = (g * 0.35).max(1.0);
        for (c, o) in [(shadow, (off.0, off.1 + d)), (color(a.color, 1.0), off)] {
            self.draw_shape(rt, a, c, o);
        }
    }

    fn draw_shape(&self, rt: &ID2D1RenderTarget, a: &Annotation, c: D2D1_COLOR_F, off: P) {
        let g = a.stroke_width;
        let mv = |q: P| v2((q.0 + off.0, q.1 + off.1));
        unsafe {
            let Ok(b) = rt.CreateSolidColorBrush(&c, None) else { return };
            match &a.shape {
                Shape::Arrow(p, q) => {
                    let Some(pu) = arrow_head(*p, *q, g) else { return };
                    rt.DrawLine(mv(*p), mv(pu.end), &b, g, self.round_stroke.as_ref());
                    if let Some(geo) = self.path_geometry(&pu.tri, true, off) {
                        rt.FillGeometry(&geo, &b, None);
                        rt.DrawGeometry(&geo, &b, (g * 0.5).max(1.0), self.round_stroke.as_ref());
                    }
                }
                Shape::Rect(p, q) => {
                    let bounds = rect(p.0.min(q.0) + off.0, p.1.min(q.1) + off.1, p.0.max(q.0) + off.0, p.1.max(q.1) + off.1);
                    rt.DrawRoundedRectangle(&rr(bounds, g * 0.8), &b, g, self.round_stroke.as_ref());
                }
                Shape::Stroke(v) => {
                    if let Some(geo) = self.path_geometry(v, false, off) { rt.DrawGeometry(&geo, &b, g * 1.3, self.round_stroke.as_ref()); }
                }
                Shape::Text(p, s) => self.text(rt, Font::Bold, g * TEXT_RATIO, s, (p.0 + off.0, p.1 + off.1), c),
                Shape::Pixelate(_) => {}
            }
        }
    }

    /// The overlay: frozen image, veil outside the area, size or hint, annotations and toolbar.
    pub(crate) fn editor(&self, rt: &ID2D1RenderTarget, ed: &Editor, base: Option<&ID2D1Bitmap>, light: bool) {
        let (w, h) = (ed.w as f32, ed.h as f32);
        let s = ed.s;
        let sel = ed.sel;
        let (l, tp, r, b) = (sel.l as f32, sel.t as f32, sel.r as f32, sel.b as f32);
        unsafe {
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            if let Some(bmp) = base { rt.DrawBitmap(bmp, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
            if let Ok(veil) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.45), None) {
                if sel.is_empty() { rt.FillRectangle(&rect(0.0, 0.0, w, h), &veil); } else {
                    for q in [rect(0.0, 0.0, w, tp), rect(0.0, b, w, h), rect(0.0, tp, l, b), rect(r, tp, w, b)] { rt.FillRectangle(&q, &veil); }
                }
            }
            if !sel.is_empty() {
                if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.4), None) { rt.DrawRectangle(&rect(l - 0.5, tp - 0.5, r + 0.5, b + 0.5), &k, 1.0, None); }
                if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.92), None) { rt.DrawRectangle(&rect(l + 0.5, tp + 0.5, r - 0.5, b - 0.5), &k, 1.0, None); }
            }
            match ed.phase {
                Phase::Select => {
                    if ed.drag_start.is_some() && !sel.is_empty() {
                        let txt = dimensions(sel);
                        let (tw, th) = self.measure(Font::Text, 12.0 * s, &txt);
                        let (pw, ph) = ((tw + 18.0 * s).round() as i32, (th + 9.0 * s).round() as i32);
                        let (x, y) = size_label_place(sel, pw, ph, ed.monitor_of(ed.mouse), (6.0 * s) as i32);
                        self.pill(rt, s, &txt, (x as f32, y as f32));
                    } else if ed.drag_start.is_none() {
                        let m = ed.monitor_of(ed.mouse);
                        let txt = t("Arrastra para elegir una zona · Clic: pantalla entera · Esc: cancelar");
                        let (tw, _) = self.measure(Font::Text, 12.0 * s, txt);
                        let x = (m.l as f32 + (m.w() as f32 - tw - 18.0 * s) / 2.0).round();
                        self.pill(rt, s, txt, (x, m.t as f32 + 56.0 * s));
                    }
                }
                Phase::Edit => {
                    rt.PushAxisAlignedClip(&rect(l, tp, r, b), D2D1_ANTIALIAS_MODE_ALIASED);
                    for a in &ed.canvas.items { self.annotation(rt, a, (0.0, 0.0)); }
                    match &ed.current {
                        Some(Annotation { shape: Shape::Pixelate(q), .. }) if !q.is_empty() => {
                            let qr = rect(q.l as f32 + 0.5, q.t as f32 + 0.5, q.r as f32 - 0.5, q.b as f32 - 0.5);
                            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.25), None) { rt.FillRectangle(&qr, &k); }
                            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.95), None) { rt.DrawRectangle(&qr, &k, 1.0, self.dashed.as_ref()); }
                        }
                        Some(a) => self.annotation(rt, a, (0.0, 0.0)),
                        None => {}
                    }
                    if let Some((p, txt)) = &ed.text {
                        let g = ed.stroke_width();
                        let a = Annotation { shape: Shape::Text(*p, txt.clone()), color: ed.ink(), stroke_width: g };
                        self.annotation(rt, &a, (0.0, 0.0));
                        // Text caret at the end
                        let (tw, _) = self.measure(Font::Bold, g * TEXT_RATIO, txt);
                        let x = p.0 + tw + 1.5 * s;
                        if let Ok(k) = rt.CreateSolidColorBrush(&color(ed.ink(), 1.0), None) {
                            rt.FillRectangle(&rect(x, p.1 + 0.15 * g * TEXT_RATIO, x + (1.5 * s).max(1.0), p.1 + 1.2 * g * TEXT_RATIO), &k);
                        }
                    }
                    rt.PopAxisAlignedClip();
                    self.toolbar(rt, ed, light);
                }
            }
        }
    }

    fn toolbar(&self, rt: &ID2D1RenderTarget, ed: &Editor, light: bool) {
        let s = ed.s;
        let (bs, bounds) = ed.toolbar();
        let panel = rect(bounds[0], bounds[1], bounds[2], bounds[3]);
        let rad = 11.0 * s;
        let (panel_color, edge, ink, subtle, selected_bg) = if light {
            (rgba(0.97, 0.97, 0.98, 0.95), rgba(0.0, 0.0, 0.0, 0.12), rgba(0.11, 0.11, 0.13, 0.9), rgba(0.0, 0.0, 0.0, 0.06), rgba(0.0, 0.0, 0.0, 0.10))
        } else {
            (rgba(0.14, 0.14, 0.15, 0.93), rgba(1.0, 1.0, 1.0, 0.13), rgba(1.0, 1.0, 1.0, 0.92), rgba(1.0, 1.0, 1.0, 0.09), rgba(1.0, 1.0, 1.0, 0.17))
        };
        let br = |c: D2D1_COLOR_F| unsafe { rt.CreateSolidColorBrush(&c, None).ok() };
        unsafe {
            // Shadow: very faint layers, slightly downward
            if let Some(k) = br(rgba(0.0, 0.0, 0.0, 0.04)) {
                for i in 0..8 {
                    let e = i as f32 * 1.3 * s;
                    rt.FillRoundedRectangle(&rr(rect(panel.left - e, panel.top - e + 3.0 * s, panel.right + e, panel.bottom + e + 3.0 * s), rad + e), &k);
                }
            }
            if let Some(k) = br(panel_color) { rt.FillRoundedRectangle(&rr(panel, rad), &k); }
            if let Some(k) = br(edge) { rt.DrawRoundedRectangle(&rr(rect(panel.left + 0.5, panel.top + 0.5, panel.right - 0.5, panel.bottom - 0.5), rad - 0.5), &k, 1.0, None); }
            // Group separators
            if let Some(k) = br(edge) {
                for pair in bs.windows(2) {
                    let (a, b) = (pair[0].1, pair[1].1);
                    if b[0] - a[2] > 6.0 * s {
                        let x = ((a[2] + b[0]) / 2.0).round() + 0.5;
                        rt.FillRectangle(&rect(x - 0.5, bounds[1] + 13.0 * s, x + 0.5, bounds[3] - 13.0 * s), &k);
                    }
                }
            }
            let empty = ed.canvas.items.is_empty() && ed.text.is_none();
            for (b, r) in &bs {
                let hover = ed.hover == Some(*b);
                let button_box = rr(rect(r[0], r[1], r[2], r[3]), 7.0 * s);
                match b {
                    Button::Color(i) => {
                        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
                        let e = |rad: f32| D2D1_ELLIPSE { point: v2((cx, cy)), radiusX: rad, radiusY: rad };
                        if *i == ed.color { if let Some(k) = br(ink) { rt.DrawEllipse(&e(10.0 * s), &k, 1.5 * s, None); } }
                        else if hover { if let Some(k) = br(subtle) { rt.FillEllipse(&e(11.0 * s), &k); } }
                        if let Some(k) = br(color(ed.palette[*i], 1.0)) { rt.FillEllipse(&e(7.0 * s), &k); }
                        if let Some(k) = br(if light { rgba(0.0, 0.0, 0.0, 0.22) } else { rgba(1.0, 1.0, 1.0, 0.28) }) { rt.DrawEllipse(&e(7.0 * s), &k, 1.0, None); }
                    }
                    _ => {
                        let selected = matches!(b, Button::Tool(h) if *h == ed.tool);
                        if selected { if let Some(k) = br(selected_bg) { rt.FillRoundedRectangle(&button_box, &k); } }
                        else if hover { if let Some(k) = br(subtle) { rt.FillRoundedRectangle(&button_box, &k); } }
                        // Accent only on the selected tool
                        let c = if selected { crate::profiles::accent(1.0) }
                            else if *b == Button::Undo && empty { D2D1_COLOR_F { a: 0.3, ..ink } } else { ink };
                        self.icon(rt, glyph(*b), *r, 16.0 * s, c);
                    }
                }
            }
        }
        // Name of the hovered button, above the toolbar (below if it doesn't fit)
        if let Some((b, r)) = ed.hover.and_then(|h| bs.iter().find(|(k, _)| *k == h)) {
            if let Some(txt) = label(*b) {
                let (tw, th) = self.measure(Font::Text, 12.0 * s, &txt);
                let (pw, ph) = (tw + 18.0 * s, th + 9.0 * s);
                let m = ed.monitor_of(ed.mouse);
                let x = ((r[0] + r[2]) / 2.0 - pw / 2.0).clamp(m.l as f32 + 4.0, m.r as f32 - pw - 4.0).round();
                let above = bounds[1] - 6.0 * s - ph;
                let y = if above >= m.t as f32 { above } else { bounds[3] + 6.0 * s };
                self.pill(rt, s, &txt, (x, y.round()));
            }
        }
    }

    /// Pinned image: shadow, rounded image and a thin edge. `m` = shadow margin.
    fn pinned(&self, rt: &ID2D1RenderTarget, bmp: &ID2D1Bitmap, iw: f32, ih: f32, m: f32, sd: f32) {
        let r = rect(m, m, m + iw, m + ih);
        let rad = (6.0 * sd).min(iw / 4.0).min(ih / 4.0);
        unsafe {
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.045), None) {
                for i in 0..10 {
                    let e = i as f32 * 1.2 * sd;
                    rt.FillRoundedRectangle(&rr(rect(r.left - e, r.top - e + 2.5 * sd, r.right + e, r.bottom + e + 2.5 * sd), rad + e), &k);
                }
            }
            let Ok(geo) = self.fac.CreateRoundedRectangleGeometry(&rr(r, rad)) else { return };
            let Ok(mask) = geo.cast::<ID2D1Geometry>() else { return };
            let mut lp = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
                geometricMask: ManuallyDrop::new(Some(mask)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: IDENT,
                opacity: 1.0,
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            crate::popup::push_layer(&rt, &lp);
            ManuallyDrop::drop(&mut lp.geometricMask);
            rt.DrawBitmap(bmp, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            crate::popup::pop_layer(&rt);
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.22), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5), rad - 0.5), &k, 1.0, None);
            }
            if let Ok(k) = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.35), None) {
                rt.DrawRoundedRectangle(&rr(rect(r.left - 0.5, r.top - 0.5, r.right + 0.5, r.bottom + 0.5), rad + 0.5), &k, 1.0, None);
            }
        }
    }
}

fn glyph(b: Button) -> &'static str {
    match b {
        Button::Tool(Tool::Arrow) => "\u{E72A}",
        Button::Tool(Tool::Rect) => "\u{E739}",
        Button::Tool(Tool::Text) => "\u{E8D2}",
        Button::Tool(Tool::Pixelate) => "\u{F0E2}",
        Button::Tool(Tool::Marker) => "\u{E70F}",
        Button::Undo => "\u{E7A7}",
        Button::CopyImage => "\u{E8C8}",
        Button::Save => "\u{E74E}",
        Button::Pin => "\u{E718}",
        Button::Close => "\u{E711}",
        Button::Color(_) => "",
    }
}

fn label(b: Button) -> Option<String> {
    Some(match b {
        Button::Tool(Tool::Arrow) => t("Flecha").into(),
        Button::Tool(Tool::Rect) => t("Rectángulo").into(),
        Button::Tool(Tool::Text) => t("Texto").into(),
        Button::Tool(Tool::Pixelate) => t("Pixelar").into(),
        Button::Tool(Tool::Marker) => t("Rotulador").into(),
        Button::Undo => format!("{} · Ctrl+Z", t("Deshacer")),
        Button::CopyImage => format!("{} · Ctrl+C", t("Copiar")),
        Button::Save => format!("{} · Ctrl+S", t("Guardar")),
        Button::Pin => t("Fijar en pantalla").into(),
        Button::Close => format!("{} · Esc", t("Cerrar")),
        Button::Color(_) => return None,
    })
}

/// Direct2D bitmap from an opaque BGRA buffer.
fn to_bitmap(rt: &ID2D1RenderTarget, px: &[u8], w: i32, h: i32) -> Option<ID2D1Bitmap> {
    let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w as u32, height: h as u32 }, Some(px.as_ptr() as _), (w * 4) as u32, &props).ok() }
}

/// Render target over a memory DC, in physical pixels.
fn rt_dc(fac: &ID2D1Factory) -> Option<ID2D1DCRenderTarget> {
    unsafe {
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0, dpiY: 96.0, ..Default::default()
        };
        let rt = fac.CreateDCRenderTarget(&props).ok()?;
        rt.SetDpi(96.0, 96.0);
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Some(rt)
    }
}

/// Paints with `f` onto a new `w`×`h` DIB and returns its BGRA pixels (premultiplied).
pub(crate) fn paint_into(pt: &Painter, w: i32, h: i32, f: impl FnOnce(&ID2D1RenderTarget)) -> Option<Vec<u8>> {
    let sf = Surface::new(w, h)?;
    let rt = rt_dc(&pt.fac)?;
    unsafe {
        rt.BindDC(sf.dc, &RECT { left: 0, top: 0, right: w, bottom: h }).ok()?;
        rt.BeginDraw();
        f(&rt);
        rt.EndDraw(None, None).ok()?;
        let _ = GdiFlush();
        Some(std::slice::from_raw_parts(sf.bits as *const u8, (w * h * 4) as usize).to_vec())
    }
}

/// Final image: area `sel` of `base` (already pixelated) with annotations on top, opaque.
pub(crate) fn compose(pt: &Painter, base: &[u8], w: i32, h: i32, sel: R, items: &[Annotation]) -> Option<(Vec<u8>, i32, i32)> {
    let sel = sel.inside(R::new(0, 0, w, h));
    if sel.is_empty() { return None; }
    let (cw, ch) = (sel.w(), sel.h());
    let crop = crop_px(base, w as usize, h as usize, sel);
    let mut px = paint_into(pt, cw, ch, |rt| unsafe {
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        if let Some(b) = to_bitmap(rt, &crop, cw, ch) { rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, cw as f32, ch as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
        for a in items { pt.annotation(rt, a, (-sel.l as f32, -sel.t as f32)); }
    })?;
    for p in px.chunks_exact_mut(4) { p[3] = 255; }
    Some((px, cw, ch))
}

/// The image with all pixelations applied.
pub(crate) fn with_pixelation(orig: &[u8], w: i32, h: i32, ed: &Editor) -> Vec<u8> {
    let mut v = orig.to_vec();
    for r in ed.canvas.pixelated() { pixelate(&mut v, w as usize, h as usize, r, block(ed.s)); }
    v
}

/// Scale (DPI / 96) of the monitor containing the (physical) point.
fn scale_at(p: POINT) -> f32 {
    unsafe {
        let hm = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        dx as f32 / 96.0
    }
}


mod layer {
    use super::*;

    struct Overlay {
        hwnd: HWND,
        ed: Editor,
        orig: Vec<u8>,
        base: Vec<u8>,
        /// Pixelations already applied to `base`.
        applied: Vec<R>,
        rt: Option<ID2D1HwndRenderTarget>,
        bmp: Option<ID2D1Bitmap>,
        pt: Painter,
        light: bool,
        outcome: Option<Action>,
    }

    thread_local! { static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) }; }

    /// Runs `f` on the overlay (no-op if a reentrant message already borrowed it).
    fn with<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> { OVERLAY.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f)) }

    impl Overlay {
        /// Brings `base` up to date with the canvas pixelations (the newest is applied incrementally).
        fn sync_pixelation(&mut self) {
            let now: Vec<R> = self.ed.canvas.pixelated().collect();
            if now == self.applied { return; }
            let (w, h) = (self.ed.w as usize, self.ed.h as usize);
            if now.len() == self.applied.len() + 1 && now.starts_with(&self.applied) {
                pixelate(&mut self.base, w, h, now[now.len() - 1], block(self.ed.s));
            } else {
                self.base = with_pixelation(&self.orig, self.ed.w, self.ed.h, &self.ed);
            }
            self.applied = now;
            self.bmp = None;
        }

        fn paint(&mut self) {
            unsafe {
                if self.rt.is_none() {
                    let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, ..Default::default() };
                    let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: self.ed.w as u32, height: self.ed.h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
                    self.rt = self.pt.fac.CreateHwndRenderTarget(&props, &hp).ok();
                    if let Some(rt) = &self.rt { rt.SetDpi(96.0, 96.0); rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
                    self.bmp = None;
                }
                let Some(rt) = self.rt.clone() else { return };
                if self.bmp.is_none() { self.bmp = to_bitmap(&rt, &self.base, self.ed.w, self.ed.h); }
                rt.BeginDraw();
                self.pt.editor(&rt, &self.ed, self.bmp.as_ref(), self.light);
                // Surface lost (GPU change, lock…): rebuilt on the next paint
                if rt.EndDraw(None, None).is_err() { self.rt = None; self.bmp = None; }
            }
        }
    }

    /// Captures, shows the overlay and waits. Returns the user's choice with the composed image.
    pub(super) fn run() -> Option<Done> {
        let (vx, vy, vw, vh) = crate::picker::virtual_screen();
        let orig = crate::share_shot::grab_screen(vx, vy, vw, vh, |_| {})?;
        let mut cur = POINT::default();
        unsafe { let _ = GetCursorPos(&mut cur); }
        let mut ed = Editor::new(vw, vh, monitors(vx, vy), scale_at(cur), palette(accent()));
        ed.mouse = ((cur.x - vx) as f32, (cur.y - vy) as f32);
        let pt = Painter::new()?;
        let hwnd = unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let class = w!("GlassbarAnotar");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(overlay_proc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(), ..Default::default() });
            CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("Glassbar"), WS_POPUP, vx, vy, vw, vh, None, None, Some(hinst), None).ok()?
        };
        OVERLAY.with(|c| *c.borrow_mut() = Some(Overlay {
            hwnd, base: orig.clone(), orig, ed, applied: Vec::new(), rt: None, bmp: None, pt, light: crate::popup::light_theme(), outcome: None,
        }));
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(Some(hwnd));
            let mut msg = MSG::default();
            loop {
                if with(|c| c.outcome.is_some()).unwrap_or(true) || !IsWindow(Some(hwnd)).as_bool() { break; }
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() { PostQuitMessage(msg.wParam.0 as i32); break; }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let c = OVERLAY.with(|c| c.borrow_mut().take())?;
        unsafe { let _ = DestroyWindow(hwnd); }
        let action = c.outcome?;
        if action == Action::Close { return None; }
        let (px, w, h) = compose(&c.pt, &c.base, c.ed.w, c.ed.h, c.ed.sel, &c.ed.canvas.items)?;
        Some(Done { action, px, w, h, x: vx + c.ed.sel.l, y: vy + c.ed.sel.t })
    }

    /// Monitors in image coordinates (primary first).
    fn monitors(vx: i32, vy: i32) -> Vec<R> {
        unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
            unsafe {
                let r = *r;
                (*(lp.0 as *mut Vec<R>)).push(R::new(r.left, r.top, r.right, r.bottom));
            }
            true.into()
        }
        let mut v: Vec<R> = Vec::new();
        unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut v as *mut _ as isize)); }
        // Primary (the one containing 0,0) first
        v.sort_by_key(|m| !(m.l <= 0 && m.t <= 0 && m.r > 0 && m.b > 0));
        v.into_iter().map(|m| R::new(m.l - vx, m.t - vy, m.r - vx, m.b - vy)).collect()
    }

    fn point_of(lp: LPARAM) -> P { ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32) }

    fn finish_with(hwnd: HWND, a: Option<Action>) {
        if let Some(a) = a {
            with(|c| c.outcome = Some(a));
            unsafe { let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0)); }
        }
    }

    unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            let repaint = || { let _ = InvalidateRect(Some(hwnd), None, false); };
            match msg {
                WM_PAINT => {
                    let mut ps = PAINTSTRUCT::default();
                    BeginPaint(hwnd, &mut ps);
                    with(|c| c.paint());
                    let _ = EndPaint(hwnd, &ps);
                    LRESULT(0)
                }
                WM_ERASEBKGND => LRESULT(1),
                WM_SETCURSOR => {
                    let cur = with(|c| {
                        let p = c.ed.mouse;
                        if c.ed.phase == Phase::Edit && c.ed.over_toolbar(p) { IDC_ARROW }
                        else if c.ed.phase == Phase::Edit && c.ed.tool == Tool::Text && c.ed.sel.contains(p) { IDC_IBEAM }
                        else { IDC_CROSS }
                    }).unwrap_or(IDC_ARROW);
                    if let Ok(k) = LoadCursorW(None, cur) { SetCursor(Some(k)); }
                    LRESULT(1)
                }
                WM_LBUTTONDOWN => {
                    SetCapture(hwnd);
                    let a = with(|c| { let a = c.ed.mouse_down(point_of(lp)); c.sync_pixelation(); a }).flatten();
                    repaint();
                    finish_with(hwnd, a);
                    LRESULT(0)
                }
                WM_MOUSEMOVE => {
                    if with(|c| c.ed.mouse_move(point_of(lp))).unwrap_or(false) { repaint(); }
                    LRESULT(0)
                }
                WM_LBUTTONUP => {
                    let _ = ReleaseCapture();
                    with(|c| { c.ed.mouse_up(point_of(lp)); c.sync_pixelation(); });
                    repaint();
                    LRESULT(0)
                }
                // Right click: like Esc (discards the current action or closes)
                WM_RBUTTONUP => {
                    let a = with(|c| c.ed.on_key(vk::ESC, false)).flatten();
                    repaint();
                    finish_with(hwnd, a);
                    LRESULT(0)
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let a = with(|c| { let a = c.ed.on_key(wp.0 as u16, ctrl); c.sync_pixelation(); a }).flatten();
                    repaint();
                    finish_with(hwnd, a);
                    LRESULT(0)
                }
                WM_CHAR => {
                    if let Some(ch) = char::from_u32(wp.0 as u32) { if with(|c| c.ed.on_char(ch)).unwrap_or(false) { repaint(); } }
                    LRESULT(0)
                }
                // Display layout changed: the frozen image no longer matches
                WM_DISPLAYCHANGE | WM_CLOSE => { finish_with(hwnd, Some(Action::Close)); LRESULT(0) }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}


mod pinned {
    use super::*;

    struct Pinned {
        hwnd: HWND,
        px: Vec<u8>,
        w: i32,
        h: i32,
        scale: f32,
        /// Monitor scale (for the shadow and corners).
        sd: f32,
        /// Shadow margin around the image.
        m: i32,
        /// Image corner on screen.
        pos: (i32, i32),
        rt: Option<ID2D1DCRenderTarget>,
        bmp: Option<ID2D1Bitmap>,
        pt: Painter,
    }

    thread_local! { static PINNED: RefCell<Option<Pinned>> = const { RefCell::new(None) }; }
    /// Runs `f` on the window (`UpdateLayeredWindow` moves it and sends `WM_MOVE` while painting: ignored).
    fn with<T>(f: impl FnOnce(&mut Pinned) -> T) -> Option<T> { PINNED.with(|c| c.try_borrow_mut().ok()?.as_mut().map(f)) }

    impl Pinned {
        fn size(&self) -> (i32, i32) { ((self.w as f32 * self.scale).round().max(1.0) as i32, (self.h as f32 * self.scale).round().max(1.0) as i32) }

        fn paint(&mut self) {
            let (iw, ih) = self.size();
            let (ww, wh) = (iw + 2 * self.m, ih + 2 * self.m);
            let Some(sf) = Surface::new(ww, wh) else { return };
            if self.rt.is_none() { self.rt = rt_dc(&self.pt.fac); self.bmp = None; }
            let Some(rt) = self.rt.clone() else { return };
            unsafe {
                if rt.BindDC(sf.dc, &RECT { left: 0, top: 0, right: ww, bottom: wh }).is_err() { self.rt = None; return; }
                if self.bmp.is_none() { self.bmp = to_bitmap(&rt, &self.px, self.w, self.h); }
                let Some(bmp) = self.bmp.clone() else { return };
                rt.BeginDraw();
                self.pt.pinned(&rt, &bmp, iw as f32, ih as f32, self.m as f32, self.sd);
                if rt.EndDraw(None, None).is_err() { self.rt = None; self.bmp = None; return; }
                let dst = POINT { x: self.pos.0 - self.m, y: self.pos.1 - self.m };
                let size = SIZE { cx: ww, cy: wh };
                let src = POINT::default();
                let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
                let screen = GetDC(None);
                let _ = UpdateLayeredWindow(self.hwnd, Some(screen), Some(&dst), Some(&size), Some(sf.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
                ReleaseDC(None, screen);
            }
        }

        /// The window was dragged: the image corner follows it.
        fn follow(&mut self) {
            let mut r = RECT::default();
            if unsafe { GetWindowRect(self.hwnd, &mut r) }.is_ok() { self.pos = (r.left + self.m, r.top + self.m); }
        }
    }

    /// Opens the pinned image with its corner at (`x`, `y`) and serves it until closed (blocks the thread).
    pub(super) fn open(px: Vec<u8>, w: i32, h: i32, x: i32, y: i32) {
        let Some(pt) = Painter::new() else { return };
        let sd = scale_at(POINT { x, y });
        let m = (16.0 * sd).round() as i32;
        let Some(hwnd) = (unsafe {
            let Ok(hm) = GetModuleHandleW(None) else { return };
            let hinst: HINSTANCE = hm.into();
            let class = w!("GlassbarFijada");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(pinned_proc), hInstance: hinst, lpszClassName: class, hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(), ..Default::default() });
            CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("Glassbar"), WS_POPUP, x - m, y - m, 1, 1, None, None, Some(hinst), None).ok()
        }) else { return };
        PINNED.with(|c| *c.borrow_mut() = Some(Pinned { hwnd, px, w, h, scale: 1.0, sd, m, pos: (x, y), rt: None, bmp: None, pt }));
        with(|f| f.paint());
        unsafe {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        PINNED.with(|c| c.borrow_mut().take());
    }

    unsafe extern "system" fn pinned_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                // Drag from anywhere on the image
                WM_NCHITTEST => LRESULT(HTCAPTION as isize),
                WM_NCLBUTTONDBLCLK | WM_LBUTTONDBLCLK => { let _ = DestroyWindow(hwnd); LRESULT(0) }
                WM_MOVE => { with(|f| f.follow()); LRESULT(0) }
                WM_MOUSEWHEEL => {
                    let notches = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / WHEEL_DELTA as f32;
                    let cursor = ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
                    with(|f| {
                        f.follow();
                        let e1 = wheel_scale(f.scale, notches, f.w as u32, f.h as u32);
                        if (e1 - f.scale).abs() > 1e-4 {
                            f.pos = anchor(f.pos, cursor, f.scale, e1);
                            f.scale = e1;
                            f.paint();
                        }
                    });
                    LRESULT(0)
                }
                WM_KEYDOWN => {
                    let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
                    match (wp.0 as u16, ctrl) {
                        (vk::ESC, _) => { let _ = DestroyWindow(hwnd); }
                        (vk::C, true) => {
                            if let Some((px, w, h)) = with(|f| (f.px.clone(), f.w, f.h)) {
                                crate::share_shot::copy_image(w, h, &px);
                                crate::live::note("\u{E8C8}", t("Captura copiada"));
                            }
                        }
                        _ => {}
                    }
                    LRESULT(0)
                }
                WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
                _ => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
    }
}
