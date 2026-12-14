//! The installer's own window: welcome (install or try), move into place, update, older version and
//! uninstall. Same glass, ink and type as the panels (`popup`); honours reduced motion.

use super::*;
use crate::dock::model::{approach, Spring};
use crate::install;
use crate::popup::Ui;
use std::collections::HashMap;

/// Window width (DIP).
const W: f32 = 420.0;
/// Card and button edges, and text margin.
const X0: f32 = 20.0;
const X1: f32 = W - 20.0;
const PAD: f32 = 30.0;
const BTN_H: f32 = 32.0;
const LOGO: f32 = 60.0;

const ID_PRIM: u32 = 1;
const ID_SEC: u32 = 2;
const ID_OPTION: u32 = 3;

const TIMER_ANIM: usize = 1;
const WM_DONE: u32 = WM_APP + 61;

/// What the window asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vista {
    Bienvenida, Mover, Actualizar { de: String }, MasVieja { instalada: String }, Desinstalar,
    /// First run, after «Instalar» or «Probar sin instalar»: widgets, Dock and Windows taskbar, one step
    /// each (the taskbar step only with the Dock). `eleccion`: what was chosen at each step.
    Asistente { paso: u8, instalar: bool, arranque: bool, eleccion: [bool; 3] },
}

/// Defaults per wizard step: widgets on, Dock on, hide the Windows taskbar off.
const DEFAULT_CHOICES: [bool; 3] = [true, true, false];

/// Last step? (without the Dock there's no taskbar step)
fn is_last_step(paso: u8, option: bool) -> bool { paso >= 2 || (paso == 1 && !option) }

/// What the program does next: start the bar (try without installing) or quit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida { Seguir, Salir }

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase { Ready, Working, Failed(String), Done }

struct Model {
    view: Vista,
    phase: Phase,
    /// The switch: «Abrir al iniciar Windows» or «Borrar también mis ajustes».
    option: bool,
    knob: Spring,
}

impl Model {
    fn new(view: Vista, option: bool) -> Self { Model { view, phase: Phase::Ready, option, knob: Spring::at(if option { 1.0 } else { 0.0 }) } }
}

/// Initial switch value for each view.
fn initial_option(v: &Vista) -> bool {
    match v {
        Vista::Bienvenida => true,
        Vista::Mover => install::arranque_actual(),
        Vista::Asistente { paso, eleccion, .. } => eleccion[(*paso as usize).min(2)],
        _ => false,
    }
}

struct Texts {
    title: String,
    sub: String,
    /// Switch label and description (if any).
    option: Option<(&'static str, &'static str)>,
    note: String,
    sec: Option<String>,
    prim: String,
    /// Primary button text while working.
    working: &'static str,
}

fn texts(m: &Model) -> Texts {
    use crate::i18n::{t, tf};
    let own = env!("CARGO_PKG_VERSION");
    if m.phase == Phase::Done {
        let sub = if m.option { t("No queda nada de Glassbar en este equipo.") } else { t("Tus ajustes siguen en %APPDATA%\\glassbar por si vuelves.") };
        return Texts { title: t("Glassbar se ha desinstalado").into(), sub: sub.into(), option: None, note: String::new(), sec: None, prim: t("Cerrar").into(), working: "" };
    }
    let mut x = match &m.view {
        Vista::Bienvenida => Texts {
            title: "Glassbar".into(),
            sub: t("Barra de menús, isla dinámica, widgets y Dock para Windows 11.").into(),
            option: Some((t("Abrir al iniciar Windows"), "")),
            note: t("Se instala solo para tu usuario, sin permisos de administrador.").into(),
            sec: Some(t("Probar sin instalar").into()),
            prim: t("Instalar").into(),
            working: t("Instalando…"),
        },
        Vista::Mover => Texts {
            title: t("Mueve Glassbar a su sitio").into(),
            sub: t("Tendrá su acceso en el menú Inicio y podrás desinstalarla desde Configuración de Windows.").into(),
            option: Some((t("Abrir al iniciar Windows"), "")),
            note: t("Tus ajustes no cambian. Después puedes borrar este archivo.").into(),
            sec: Some(t("Ahora no").into()),
            prim: t("Mover a su sitio").into(),
            working: t("Moviendo…"),
        },
        Vista::Actualizar { de } => Texts {
            title: t("Actualizar Glassbar").into(),
            sub: if de == "?" { tf("Este archivo trae la versión {}.", &[&own]) } else { tf("Tienes la versión {} y este archivo trae la {}.", &[de, &own]) },
            option: None,
            note: t("Glassbar se closeá un momento y volverá a abrirse. Tus ajustes se quedan como están.").into(),
            sec: Some(t("Ahora no").into()),
            prim: tf("Actualizar a v{}", &[&own]),
            working: t("Actualizando…"),
        },
        Vista::MasVieja { instalada } => Texts {
            title: t("Ya tienes una versión más nueva").into(),
            sub: tf("Instalada: v{} · Este archivo: v{}", &[instalada, &own]),
            option: None,
            note: t("No se instala una versión anterior encima de una más nueva.").into(),
            sec: Some(t("Cerrar").into()),
            prim: tf("Abrir la v{}", &[instalada]),
            working: t("Abriendo…"),
        },
        Vista::Asistente { paso, instalar, .. } => {
            let last = is_last_step(*paso, m.option);
            let total = if *paso == 0 || !last || *paso == 2 { 3 } else { 2 };
            let (title, sub, op) = match paso {
                0 => (t("Widgets en el escritorio"), t("Reloj, tiempo, calendario, música y más. Luego eliges cuáles y dónde."), t("Poner widgets")),
                1 => (t("Dock"), t("Tus apps ancladas y las ventanas abiertas, abajo y con aumento, como en macOS."), t("Usar el Dock")),
                _ => (t("Barra de tareas de Windows"), t("Con el Dock, la barra de Windows sobra. Vuelve sola al close Glassbar."), t("Ocultarla")),
            };
            Texts {
                title: title.into(),
                sub: sub.into(),
                option: Some((op, "")),
                note: tf("Paso {} de {} · Todo se changed luego en Configuración", &[&(paso + 1).to_string(), &total.to_string()]),
                sec: Some(t("Atrás").into()),
                prim: if !last { t("Siguiente").into() } else if *instalar { t("Instalar").into() } else { t("Empezar").into() },
                working: t("Instalando…"),
            }
        }
        Vista::Desinstalar => Texts {
            title: t("Desinstalar Glassbar").into(),
            sub: t("Se quitan la app, su acceso en Inicio y el arranque con Windows.").into(),
            option: Some((t("Borrar también mis ajustes"), t("Widgets, perfiles y config.ini de %APPDATA%\\glassbar"))),
            note: String::new(),
            sec: Some(t("Cancelar").into()),
            prim: t("Desinstalar").into(),
            working: t("Desinstalando…"),
        },
    };
    if let Phase::Failed(e) = &m.phase {
        x.note = tf("No se pudo completar: {}", &[e]);
        x.prim = t("Reintentar").into();
    }
    x
}

/// Own fonts (the rest come from the panels).
struct Fx { title: IDWriteTextFormat, body: IDWriteTextFormat, note: IDWriteTextFormat }

fn fx(dw: &IDWriteFactory) -> Fx {
    let para = |size: f32| {
        let f = make_format(dw, FONT, size, DWRITE_FONT_WEIGHT_NORMAL);
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        f
    };
    Fx { title: make_format(dw, FONT, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), body: para(12.5), note: para(11.5) }
}

/// Laid-out paragraph (centered, wrapped) and its height.
fn paragraph(dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str, w: f32) -> Option<(IDWriteTextLayout, f32)> {
    unsafe {
        let l = dw.CreateTextLayout(&wide(s), f, w, 1000.0).ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m).ok()?;
        Some((l, m.height.ceil()))
    }
}

/// Where everything goes (DIP) and the total height.
struct Placement {
    h: f32,
    logo_y: f32,
    title_y: f32,
    sub: Option<(IDWriteTextLayout, f32)>,
    sub_y: f32,
    card: Option<(f32, f32)>,
    note: Option<(IDWriteTextLayout, f32)>,
    note_y: f32,
    buttons_y: f32,
}

fn place(tx: &Texts, dw: &IDWriteFactory, fx: &Fx) -> Placement {
    let mut y = 30.0;
    let logo_y = y;
    y += LOGO + 16.0;
    let title_y = y;
    y += 26.0 + 4.0;
    let sub = paragraph(dw, &fx.body, &tx.sub, W - 2.0 * PAD);
    let sub_y = y;
    y += sub.as_ref().map(|s| s.1).unwrap_or(0.0);
    let card = tx.option.map(|(_, desc)| {
        y += 20.0;
        let h = if desc.is_empty() { 44.0 } else { 56.0 };
        let c = (y, h);
        y += h;
        c
    });
    let note = (!tx.note.is_empty()).then(|| paragraph(dw, &fx.note, &tx.note, W - 2.0 * PAD)).flatten();
    let mut note_y = y;
    if let Some((_, h)) = &note {
        y += if card.is_some() { 12.0 } else { 14.0 };
        note_y = y;
        y += h;
    }
    y += 24.0;
    let buttons_y = y;
    y += BTN_H + 20.0;
    Placement { h: y.ceil(), logo_y, title_y, sub, sub_y, card, note, note_y, buttons_y }
}


fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, k: f32) -> D2D1_COLOR_F {
    rgba(a.r + (b.r - a.r) * k, a.g + (b.g - a.g) * k, a.b + (b.b - a.b) * k, a.a + (b.a - a.a) * k)
}

/// Glassbar's mark (as in the site favicon): the bar with its island, the accent dot and the Dock.
fn logo(ui: &Ui, cx: f32, y: f32) {
    let rt = ui.rt;
    let k = LOGO / 64.0;
    let (x, y) = (cx - LOGO / 2.0, y);
    let r = |l: f32, t: f32, rr: f32, b: f32| rect(x + l * k, y + t * k, x + rr * k, y + b * k);
    let dark = rgba(0.043, 0.043, 0.059, 1.0);
    unsafe {
        // Soft shadow below (a bit stronger on light glass)
        let sa = if ui.ink > 0.5 { 0.05 } else { 0.08 };
        for i in 0..6 {
            let g = 1.0 + i as f32 * 1.2;
            let q = rect(x - g, y - g + 2.5, x + LOGO + g, y + LOGO + g + 2.5);
            rt.FillRoundedRectangle(&rrect(q, 15.0 * k + g), &ui.brush(rgba(0.0, 0.0, 0.0, sa * (1.0 - i as f32 / 6.0))));
        }
        rt.FillRoundedRectangle(&rrect(r(0.0, 0.0, 64.0, 64.0), 15.0 * k), &ui.brush(dark));
        // Light edge so it doesn't get lost on dark glass
        let px = 1.0 / ui.s;
        rt.DrawRoundedRectangle(&rrect(rect(x + px / 2.0, y + px / 2.0, x + LOGO - px / 2.0, y + LOGO - px / 2.0), 15.0 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.10)), px, None);
        rt.FillRoundedRectangle(&rrect(r(8.0, 10.0, 56.0, 21.0), 5.5 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.92)));
        rt.FillRoundedRectangle(&rrect(r(24.0, 12.5, 40.0, 18.5), 3.0 * k), &ui.brush(dark));
        let e = D2D1_ELLIPSE { point: Vector2 { X: x + 28.0 * k, Y: y + 15.5 * k }, radiusX: 1.7 * k, radiusY: 1.7 * k };
        rt.FillEllipse(&e, &ui.brush(crate::profiles::accent(1.0)));
        rt.FillRoundedRectangle(&rrect(r(16.0, 45.0, 48.0, 54.0), 4.5 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.35)));
    }
}

/// Spinning arc (while working). `t`: seconds.
fn spinner(ui: &Ui, cx: f32, cy: f32, t: f32, b: &ID2D1Brush) {
    unsafe {
        let Ok(fac) = ui.rt.GetFactory() else { return };
        let Ok(geo) = fac.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        let r = 6.0;
        let a0 = t * std::f32::consts::TAU * 1.1;
        let a1 = a0 + std::f32::consts::TAU * 0.72;
        sink.BeginFigure(Vector2 { X: cx + r * a0.cos(), Y: cy + r * a0.sin() }, D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddArc(&D2D1_ARC_SEGMENT { point: Vector2 { X: cx + r * a1.cos(), Y: cy + r * a1.sin() }, size: D2D_SIZE_F { width: r, height: r }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_LARGE });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        if sink.Close().is_err() { return; }
        ui.rt.DrawGeometry(&geo, b, 1.8, None);
    }
}

/// Button: primary with the accent (subtly), secondary like Settings' buttons.
fn button(ui: &mut Ui, r: D2D_RECT_F, label: &str, id: u32, primary: bool, enabled: bool, spin: Option<f32>) {
    let k = ui.heat(id);
    let rt = ui.rt;
    unsafe {
        if primary {
            let base = crate::profiles::accent(1.0);
            rt.FillRoundedRectangle(&rrect(r, 8.0), &ui.brush(mix(base, rgba(1.0, 1.0, 1.0, 1.0), 0.10 * k)));
        } else {
            rt.FillRoundedRectangle(&rrect(r, 8.0), &ui.wa(0.085 + 0.075 * k));
        }
    }
    if !enabled && !primary { popup::push_alpha(rt, 0.4); }
    let txt = if primary { ui.brush(rgba(1.0, 1.0, 1.0, 0.97)) } else { ui.white.clone() };
    let lw = ui.p.width(&ui.f.lbl, label);
    let gw = if spin.is_some() { 20.0 } else { 0.0 };
    let x0 = (r.left + r.right) / 2.0 - (lw + gw) / 2.0;
    if let Some(t) = spin { spinner(ui, x0 + 7.0, (r.top + r.bottom) / 2.0, t, &txt); }
    ui.text(&ui.f.lbl, label, x0 + gw, r.top, r.bottom - r.top, &txt);
    if !enabled && !primary { unsafe { rt.PopLayer(); } }
    if enabled { ui.hit(r, id); }
}

/// Paints all content (the caller draws glass and veil). `t`: seconds (for the spinner).
fn draw_content(ui: &mut Ui, m: &Model, tx: &Texts, d: &Placement, fx: &Fx, t: f32, reduced: bool) {
    let rt = ui.rt;
    let cx = W / 2.0;
    logo(ui, cx, d.logo_y);
    ui.text_c(&fx.title, &tx.title, cx, d.title_y, 26.0, &ui.white);
    unsafe {
        if let Some((l, _)) = &d.sub { rt.DrawTextLayout(Vector2 { X: PAD, Y: ui.p.snap(d.sub_y) }, l, &ui.dim, D2D1_DRAW_TEXT_OPTIONS_NONE); }
    }
    let idle = matches!(m.phase, Phase::Ready | Phase::Failed(_));
    // The switch, in a card like Settings rows
    if let (Some((cy0, ch)), Some((label, desc))) = (d.card, tx.option) {
        let r = rect(X0, cy0, X1, cy0 + ch);
        unsafe { rt.FillRoundedRectangle(&rrect(r, 10.0), &ui.wa(0.05)); }
        let heat = ui.heat(ID_OPTION);
        if heat > 0.01 { unsafe { rt.FillRoundedRectangle(&rrect(rect(X0 + 4.0, cy0 + 3.0, X1 - 4.0, cy0 + ch - 3.0), 8.0), &ui.wa(0.045 * heat)); } }
        if !idle { popup::push_alpha(rt, 0.4); }
        let l = X0 + 14.0;
        if desc.is_empty() {
            ui.text(&ui.f.lbl, label, l, cy0, ch, &ui.white);
        } else {
            ui.text(&ui.f.lbl, label, l, cy0 + 9.0, 18.0, &ui.white);
            ui.text(&ui.f.sub, desc, l, cy0 + 28.0, 15.0, &ui.dim);
        }
        // iOS-style switch (as in Settings): knob slides and the track turns accent
        let v = m.knob.x.clamp(-0.1, 1.1);
        let (sx, sy) = (X1 - 14.0 - 38.0, cy0 + ch / 2.0);
        let off = ui.ic(0.16 + 0.06 * heat);
        unsafe {
            rt.FillRoundedRectangle(&rrect(rect(sx, sy - 11.0, sx + 38.0, sy + 11.0), 11.0), &ui.brush(mix(off, crate::profiles::accent(1.0), v.clamp(0.0, 1.0))));
            let kx = sx + 11.0 + v * 16.0;
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: kx, Y: sy + 0.8 }, radiusX: 9.2, radiusY: 9.2 }, &ui.brush(rgba(0.0, 0.0, 0.0, 0.16)));
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: kx, Y: sy }, radiusX: 9.0, radiusY: 9.0 }, &ui.brush(rgba(1.0, 1.0, 1.0, 1.0)));
        }
        if !idle { unsafe { rt.PopLayer(); } }
        if idle { ui.hit(r, ID_OPTION); }
    }
    if let Some((l, _)) = &d.note {
        let b = if matches!(m.phase, Phase::Failed(_)) {
            if ui.ink > 0.5 { ui.brush(rgba(0.78, 0.16, 0.12, 1.0)) } else { ui.brush(rgba(1.0, 0.50, 0.46, 0.95)) }
        } else { ui.faint.clone() };
        unsafe { rt.DrawTextLayout(Vector2 { X: PAD, Y: ui.p.snap(d.note_y) }, l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE); }
    }
    // Buttons: secondary on the left, primary on the right, same width
    let y = d.buttons_y;
    let working = m.phase == Phase::Working;
    let spin = (working && !reduced).then_some(t);
    let prim = if working { tx.working.to_string() } else { tx.prim.clone() };
    match &tx.sec {
        Some(sec) => {
            let mid = (X0 + X1) / 2.0;
            button(ui, rect(X0, y, mid - 5.0, y + BTN_H), sec, ID_SEC, false, !working, None);
            button(ui, rect(mid + 5.0, y, X1, y + BTN_H), &prim, ID_PRIM, true, !working, spin);
        }
        None => button(ui, rect(X0, y, X1, y + BTN_H), &prim, ID_PRIM, true, !working, spin),
    }
}

/// The panels' `Ui` over any canvas.
fn new_ui<'a>(p: Painter<'a>, rt: &'a ID2D1RenderTarget, f: &'a popup::Fonts, s: f32, hover: Option<u32>, glow: HashMap<u32, f32>) -> Ui<'a> {
    let ink = popup::panel_ink();
    Ui {
        glow,
        white: p.brush(popup::ink_color(ink, 0.95)), dim: p.brush(popup::ink_color(ink, 0.55)), faint: p.brush(popup::ink_color(ink, 0.30)),
        card: p.brush(popup::ink_color(ink, 0.075)), card_edge: p.brush(popup::ink_color(ink, 0.09)),
        off: p.brush(popup::ink_color(ink, 0.13)), on: p.brush(crate::profiles::accent(1.0)),
        hov: p.brush(popup::ink_color(ink, 0.07)), track: p.brush(popup::ink_color(ink, 0.14)), ink,
        p, rt, f, w: W, s, hover, hits: Vec::new(), shadow: None,
    }
}


struct Win {
    target: Option<ID2D1HwndRenderTarget>,
    dw: IDWriteFactory,
    cache: RefCell<Caches>,
    f: popup::Fonts,
    fx: Fx,
    m: Model,
    hits: Vec<(D2D_RECT_F, u32)>,
    hover: Option<u32>,
    pressed: Option<u32>,
    glow: HashMap<u32, f32>,
    /// Entrance (spring 0 → 1) and window opacity.
    entrance: Spring,
    alpha: f32,
    closing: Option<Instant>,
    last: Instant,
    t0: Instant,
    exit: Salida,
    h: f32,
}

thread_local! { static WIN: RefCell<Option<Win>> = const { RefCell::new(None) }; }
/// Result of the background job (install, update, uninstall).
static RESULT: Mutex<Option<Result<(), String>>> = Mutex::new(None);

fn with_win<R>(f: impl FnOnce(&mut Win) -> R) -> Option<R> { WIN.with(|w| w.borrow_mut().as_mut().map(f)) }

/// Shows the window and waits for it to close, doing what was chosen (install, update, uninstall…).
pub fn mostrar(view: Vista) -> Salida {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        profiles::load_accent();
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("GlassbarBienvenida");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // On the mouse's monitor, at its scale
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let s = dx.max(96) as f32 / 96.0;
        let Ok(dw) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else { return Salida::Salir };
        let fxs = fx(&dw);
        let option = initial_option(&view);
        let m = Model::new(view, option);
        let h = place(&texts(&m), &dw, &fxs).h;
        let (wpx, hpx) = ((W * s).round() as i32, (h * s).round() as i32);
        let wa = mi.rcWork;
        let x = wa.left + (wa.right - wa.left - wpx) / 2;
        // Slightly above center (where people look)
        let y = wa.top + ((wa.bottom - wa.top - hpx) as f32 * 0.42) as i32;
        let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_APPWINDOW, class, w!("Glassbar"), WS_POPUP | WS_SYSMENU, x, y, wpx, hpx, None, None, Some(hinst.into()), None) else { return Salida::Salir };
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let round: i32 = 2;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const _ as _, 4);
        let margins = MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        if !popup::set_glass(hwnd) {
            let backdrop: i32 = 3;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop as *const _ as _, 4);
        }
        let reduced = crate::deskv3::reduced();
        WIN.with(|w| *w.borrow_mut() = Some(Win {
            target: None, f: popup::panel_fonts(&dw), dw, cache: RefCell::new(Caches::default()), fx: fxs, m,
            hits: Vec::new(), hover: None, pressed: None, glow: HashMap::new(),
            entrance: Spring::at(if reduced { 1.0 } else { 0.0 }), alpha: 0.0, closing: None, last: Instant::now(), t0: Instant::now(), exit: Salida::Salir, h,
        }));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER_ANIM, 15, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WIN.with(|w| w.borrow_mut().take()).map(|w| w.exit).unwrap_or(Salida::Salir)
    }
}

fn request_frames(hwnd: HWND) { unsafe { SetTimer(Some(hwnd), TIMER_ANIM, 15, None); } }

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        let reduced = crate::deskv3::reduced();
        with_win(|w| {
            if w.target.is_none() { w.target = popup::make_target(hwnd); }
            let Some(rt) = w.target.clone() else { return };
            let s = scale_of(hwnd);
            let tx = texts(&w.m);
            let d = place(&tx, &w.dw, &w.fx);
            let p = Painter { rt: &rt, dw: &w.dw, cache: &w.cache, h: 100.0, s };
            let mut ui = new_ui(p, &rt, &w.f, s, w.hover, w.glow.clone());
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            rt.FillRectangle(&rect(0.0, 0.0, W, w.h), &ui.brush(popup::tint()));
            popup::glass_edge(&rt, W, w.h, s);
            // Entrance: grows a bit from the center on the spring; on close, shrinks slightly
            let sc = if reduced { 1.0 } else if let Some(c) = w.closing { 1.0 - 0.015 * popup::ease_out(c.elapsed().as_secs_f32() / 0.14) } else { 0.965 + 0.035 * w.entrance.x };
            let (px, py) = (W / 2.0, w.h / 2.0);
            rt.SetTransform(&Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: px * (1.0 - sc), M32: py * (1.0 - sc) });
            draw_content(&mut ui, &w.m, &tx, &d, &w.fx, w.t0.elapsed().as_secs_f32(), reduced);
            rt.SetTransform(&popup::IDENTITY);
            w.hits = std::mem::take(&mut ui.hits);
            drop(ui);
            if rt.EndDraw(None, None).is_err() { w.target = None; let _ = InvalidateRect(Some(hwnd), None, false); }
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

/// One animation frame. Returns (keep going, destroy window).
fn tick(hwnd: HWND) -> (bool, bool) {
    let reduced = crate::deskv3::reduced();
    with_win(|w| {
        let dt = crate::card::paso(w.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        w.last = Instant::now();
        let mut more = false;
        let mut finished = false;
        if let Some(c) = w.closing {
            let k = (c.elapsed().as_secs_f32() / 0.14).min(1.0);
            w.alpha = 1.0 - popup::ease_out(k);
            if k >= 1.0 { finished = true; } else { more = true; }
        } else if reduced {
            w.entrance = Spring::at(1.0);
            more |= approach(&mut w.alpha, 1.0, dt, 0.06);
        } else {
            // Entrance spring: a hint of bounce (felt, not seen)
            more |= w.entrance.step(1.0, dt, 0.42, 0.80);
            let a = (w.entrance.x * 1.7).clamp(0.0, 1.0);
            more |= (a - w.alpha).abs() > 0.001;
            w.alpha = a;
        }
        let target = if w.m.option { 1.0 } else { 0.0 };
        if reduced { w.m.knob = Spring::at(target); } else { more |= w.m.knob.step(target, dt, 0.30, 0.86); }
        // Hover glow: fast in, a bit slower out
        if let Some(h) = w.hover { w.glow.entry(h).or_insert(0.0); }
        for (id, v) in w.glow.iter_mut() {
            let t = if w.hover == Some(*id) { 1.0 } else { 0.0 };
            more |= approach(v, t, dt, if t > *v { 0.05 } else { 0.14 });
        }
        w.glow.retain(|_, v| *v > 0.0);
        if w.m.phase == Phase::Working && !reduced { more = true; }
        unsafe { let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (w.alpha.clamp(0.0, 1.0) * 255.0) as u8, LWA_ALPHA); }
        (more, finished)
    }).unwrap_or((false, true))
}

/// Fits the window height to the content (on phase change) keeping its center.
fn refit(hwnd: HWND) {
    let Some((h, changed)) = with_win(|w| {
        let h = place(&texts(&w.m), &w.dw, &w.fx).h;
        let c = (h - w.h).abs() > 0.5;
        w.h = h;
        (h, c)
    }) else { return };
    if !changed { return; }
    unsafe {
        let s = scale_of(hwnd);
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let hpx = (h * s).round() as i32;
        let cy = (r.top + r.bottom) / 2;
        let _ = SetWindowPos(hwnd, None, r.left, cy - hpx / 2, r.right - r.left, hpx, SWP_NOZORDER | SWP_NOACTIVATE);
        // Paint in the same step: otherwise the moved, resized window showed one frame of the old
        // content (shifted by half the height change)
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = UpdateWindow(hwnd);
    }
}

fn close(hwnd: HWND, s: Salida) {
    with_win(|w| { if w.closing.is_none() { w.exit = s; w.closing = Some(Instant::now()); } });
    request_frames(hwnd);
}

enum Action { Nothing, Close(Salida), Work(Box<dyn FnOnce() -> Result<(), String> + Send>) }

/// The primary action (button or Enter).
fn primary_action(w: &mut Win) -> Action {
    match (&w.m.phase, &w.m.view) {
        (Phase::Working, _) => Action::Nothing,
        (Phase::Done, _) => Action::Close(Salida::Salir),
        // Install: run the first-use wizard first
        (_, Vista::Bienvenida) => { start_wizard(w, true); Action::Nothing }
        (_, Vista::Asistente { paso, instalar: inst, arranque, eleccion }) => {
            let (paso, inst, arranque, mut eleccion) = (*paso, *inst, *arranque, *eleccion);
            eleccion[paso as usize] = w.m.option;
            w.m.phase = Phase::Ready;
            if !is_last_step(paso, w.m.option) {
                w.m.view = Vista::Asistente { paso: paso + 1, instalar: inst, arranque, eleccion };
                w.m.option = eleccion[paso as usize + 1];
                return Action::Nothing;
            }
            w.m.view = Vista::Asistente { paso, instalar: inst, arranque, eleccion };
            apply_choices(eleccion);
            if !inst { install::recordar_probar(); return Action::Close(Salida::Seguir); }
            Action::Work(Box::new(move || {
                let exe = install::instalar(Some(arranque))?;
                if install::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
            }))
        }
        (_, Vista::Mover) => {
            let on = w.m.option;
            Action::Work(Box::new(move || {
                let exe = install::instalar(Some(on))?;
                if install::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
            }))
        }
        (_, Vista::Actualizar { .. }) => Action::Work(Box::new(|| {
            let exe = install::instalar(None)?;
            if install::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
        })),
        (_, Vista::MasVieja { .. }) => { install::lanzar(&install::rutas().exe, false); Action::Close(Salida::Salir) }
        (_, Vista::Desinstalar) => { let b = w.m.option; Action::Work(Box::new(move || install::desinstalar(b))) }
    }
}

/// The secondary action (left button).
fn secondary_action(w: &mut Win) -> Action {
    match (&w.m.phase, &w.m.view) {
        (Phase::Working | Phase::Done, _) => Action::Nothing,
        // «Probar sin instalar» and «Ahora no» (move) are remembered: not asked again
        (_, Vista::Bienvenida) => { start_wizard(w, false); Action::Nothing }
        (_, Vista::Mover) => { install::recordar_probar(); Action::Close(Salida::Seguir) }
        // Back: previous step, or the welcome from the first one
        (_, Vista::Asistente { paso, instalar: inst, arranque, eleccion }) => {
            let (paso, inst, arranque, mut eleccion) = (*paso, *inst, *arranque, *eleccion);
            eleccion[paso as usize] = w.m.option;
            w.m.phase = Phase::Ready;
            if paso == 0 {
                w.m.view = Vista::Bienvenida;
                w.m.option = arranque;
            } else {
                w.m.view = Vista::Asistente { paso: paso - 1, instalar: inst, arranque, eleccion };
                w.m.option = eleccion[paso as usize - 1];
            }
            Action::Nothing
        }
        (_, Vista::Actualizar { .. }) => Action::Close(Salida::Seguir),
        (_, Vista::MasVieja { .. } | Vista::Desinstalar) => Action::Close(Salida::Salir),
    }
}

/// From the welcome to the wizard's first step (remembering «Abrir al iniciar Windows»).
fn start_wizard(w: &mut Win, instalar: bool) {
    w.m.view = Vista::Asistente { paso: 0, instalar, arranque: w.m.option, eleccion: DEFAULT_CHOICES };
    w.m.option = DEFAULT_CHOICES[0];
}

/// Persists the choices before the bar starts (here or in the installed copy).
fn apply_choices(e: [bool; 3]) {
    if sys::demo() { return; }
    crate::desk::preparar(e[0]);
    crate::dock::preparar(e[1], e[1] && e[2]);
}

fn run_action(hwnd: HWND, a: Action) {
    match a {
        Action::Nothing => {}
        Action::Close(s) => close(hwnd, s),
        Action::Work(f) => {
            with_win(|w| w.m.phase = Phase::Working);
            refit(hwnd);
            let h = hwnd.0 as isize;
            std::thread::spawn(move || {
                let r = f();
                *RESULT.lock().unwrap() = Some(r);
                unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_DONE, WPARAM(0), LPARAM(0)); }
            });
            request_frames(hwnd);
        }
    }
}

fn press(hwnd: HWND, id: u32) {
    let a = with_win(|w| match id {
        ID_PRIM => primary_action(w),
        ID_SEC => secondary_action(w),
        ID_OPTION if matches!(w.m.phase, Phase::Ready | Phase::Failed(_)) => { w.m.option = !w.m.option; Action::Nothing }
        _ => Action::Nothing,
    }).unwrap_or(Action::Nothing);
    run_action(hwnd, a);
    // (step changed: height may change)
    refit(hwnd);
    request_frames(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn hit_at(hwnd: HWND, x: i32, y: i32) -> Option<u32> {
    let s = scale_of(hwnd);
    let (x, y) = (x as f32 / s, y as f32 / s);
    with_win(|w| w.hits.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, i)| *i)).flatten()
}

fn set_hover(hwnd: HWND, h: Option<u32>) {
    let changed = with_win(|w| { let c = w.hover != h; w.hover = h; c }).unwrap_or(false);
    if changed { request_frames(hwnd); }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = |lp: LPARAM| ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER if wp.0 == TIMER_ANIM => {
                let (more, finished) = tick(hwnd);
                if finished { let _ = KillTimer(Some(hwnd), TIMER_ANIM); let _ = DestroyWindow(hwnd); return LRESULT(0); }
                if !more { let _ = KillTimer(Some(hwnd), TIMER_ANIM); }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            // Outside controls, the whole window drags
            WM_NCHITTEST => {
                let (sx, sy) = xy(lp);
                let mut p = POINT { x: sx, y: sy };
                let _ = ScreenToClient(hwnd, &mut p);
                if hit_at(hwnd, p.x, p.y).is_some() { LRESULT(HTCLIENT as isize) } else { LRESULT(HTCAPTION as isize) }
            }
            WM_NCMOUSEMOVE | WM_MOUSELEAVE => { set_hover(hwnd, None); LRESULT(0) }
            WM_MOUSEMOVE => {
                let (x, y) = xy(lp);
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                set_hover(hwnd, hit_at(hwnd, x, y));
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(lp);
                let h = hit_at(hwnd, x, y);
                with_win(|w| w.pressed = h);
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = xy(lp);
                let h = hit_at(hwnd, x, y);
                let p = with_win(|w| w.pressed.take()).flatten();
                if let Some(id) = h.filter(|h| Some(*h) == p) { press(hwnd, id); }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_RETURN => press(hwnd, ID_PRIM),
                    VK_SPACE => press(hwnd, ID_OPTION),
                    VK_ESCAPE => {
                        let busy = with_win(|w| w.m.phase == Phase::Working).unwrap_or(false);
                        if !busy { close(hwnd, Salida::Salir); }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let busy = with_win(|w| w.m.phase == Phase::Working).unwrap_or(false);
                if !busy { close(hwnd, Salida::Salir); }
                LRESULT(0)
            }
            WM_DONE => {
                let r = RESULT.lock().unwrap().take();
                let a = with_win(|w| match r {
                    Some(Ok(())) if w.m.view == Vista::Desinstalar => { w.m.phase = Phase::Done; Action::Nothing }
                    Some(Ok(())) => Action::Close(Salida::Salir),
                    Some(Err(e)) => { w.m.phase = Phase::Failed(e); Action::Nothing }
                    None => Action::Nothing,
                }).unwrap_or(Action::Nothing);
                refit(hwnd);
                run_action(hwnd, a);
                request_frames(hwnd);
                let _ = SetForegroundWindow(hwnd);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_SIZE => {
                with_win(|w| if let Some(t) = &w.target {
                    let (cw, ch) = ((lp.0 & 0xFFFF) as u32, ((lp.0 >> 16) & 0xFFFF) as u32);
                    if t.Resize(&D2D_SIZE_U { width: cw, height: ch }).is_err() { w.target = None; }
                });
                LRESULT(0)
            }
            // Monitor with another scale: that scale's size, centered where Windows suggests
            WM_DPICHANGED => {
                let r = &*(lp.0 as *const RECT);
                let s = (wp.0 & 0xFFFF) as f32 / 96.0;
                let h = with_win(|w| { w.target = None; w.h }).unwrap_or(300.0);
                let (wpx, hpx) = ((W * s).round() as i32, (h * s).round() as i32);
                let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                let _ = SetWindowPos(hwnd, None, cx - wpx / 2, cy - hpx / 2, wpx, hpx, SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_DESTROY => { PostQuitMessage(0); LRESULT(0) }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

/// `MACBAR_WELCOMESHOT=<folder>`: renders each view (and an install error) dark/light at 1x and 1.5x over
/// the blurred wallpaper, plus a contact sheet. `MACBAR_WELCOMESHOT_IDIOMA=en`: English. Touches nothing.
pub mod shot {
    use super::*;
    use crate::desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
    use crate::popmenu::shot::{sheet, Shot};
    use windows::core::Interface;

    const M: f32 = 28.0;
    const RADIUS: f32 = 8.0;
    const BLUR: f32 = 16.0;

    pub fn run(dir: &str) -> i32 {
        let _ = std::fs::create_dir_all(dir);
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        profiles::load_accent();
        crate::i18n::force(std::env::var("MACBAR_WELCOMESHOT_IDIOMA").unwrap_or_default().eq_ignore_ascii_case("en"));
        let log = |s: &str| { let _ = std::fs::write(format!("{dir}\\welcomeshot.txt"), format!("{s}\n")); };
        let Some((dc, _dev)) = device() else { log("sin dispositivo de Direct2D"); return 2 };
        let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { log("sin lienzo"); return 2 };
        let Ok(dw) = (unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }) else { log("sin DirectWrite"); return 2 };
        let f = popup::panel_fonts(&dw);
        let fxs = fx(&dw);
        let mon = primary_monitor();
        let mut cases: Vec<(&str, Model)> = vec![
            ("bienvenida", Model::new(Vista::Bienvenida, true)),
            ("actualizar", Model::new(Vista::Actualizar { de: "0.7.2".into() }, false)),
            ("mover", Model::new(Vista::Mover, true)),
            ("desinstalar", Model::new(Vista::Desinstalar, false)),
        ];
        let mut failure = Model::new(Vista::Bienvenida, false);
        failure.phase = Phase::Failed(crate::i18n::tf("El archivo {} está en uso", &[&r"C:\Users\alex\AppData\Local\Programs\Glassbar\glassbar.exe"]));
        cases.push(("error", failure));
        for paso in 0..3u8 {
            let v = Vista::Asistente { paso, instalar: true, arranque: true, eleccion: DEFAULT_CHOICES };
            cases.push((["asistente1", "asistente2", "asistente3"][paso as usize], Model::new(v.clone(), initial_option(&v))));
        }
        let mut done = Vec::new();
        let mut shots = Vec::new();
        for (name, m) in &cases {
            for light in [false, true] {
                popup::set_shot_light(Some(light));
                for s in [1.0f32, 1.5] {
                    let theme = if light { "claro" } else { "oscuro" };
                    let scale_label = if s == 1.0 { "1x" } else { "1.5x" };
                    let file = format!("{dir}\\{name}_{theme}_{scale_label}.png");
                    let tx = texts(m);
                    let d = place(&tx, &dw, &fxs);
                    let cache = RefCell::new(Caches::default());
                    let out = render(&dc, &rt, mon, d.h, s, light, |lrt| {
                        let p = Painter { rt: lrt, dw: &dw, cache: &cache, h: 100.0, s };
                        let mut ui = new_ui(p, lrt, &f, s, None, HashMap::new());
                        unsafe { lrt.FillRectangle(&rect(0.0, 0.0, W, d.h), &ui.brush(popup::tint())); }
                        popup::glass_edge(lrt, W, d.h, s);
                        draw_content(&mut ui, m, &tx, &d, &fxs, 0.3, false);
                    });
                    let ok = out.as_ref().is_some_and(|(w, h, px)| save_png(&file, *w, *h, px).is_some());
                    done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
                    if let Some((w, h, px)) = out { shots.push(Shot { label: format!("{name} · {theme} · {scale_label}"), w, h, px }); }
                }
            }
        }
        popup::set_shot_light(None);
        let sheet_path = format!("{dir}\\hoja_instalador.png");
        let ok = sheet(&dc, &rt, &dw, &shots, 4, &sheet_path).is_some();
        done.push(format!("{sheet_path} {}", if ok { "ok" } else { "FALLO" }));
        log(&done.join("\n"));
        0
    }

    /// Renders the window (`body` draws its inside from (0, 0)) centered on the monitor over its blurred
    /// wallpaper with shadow, and returns the pixels.
    fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, mon: wallpaper::R, ph: f32, s: f32, light: bool, body: impl FnOnce(&ID2D1RenderTarget)) -> Option<(u32, u32, Vec<u8>)> {
        let pw = W;
        let (cw, ch) = (pw + 2.0 * M, ph + 2.0 * M);
        let (wpx, hpx) = ((cw * s).round() as u32, (ch * s).round() as u32);
        let x = mon.0 + (mon.2 - wpx as i32) / 2;
        let y = mon.1 + ((mon.3 - hpx as i32) as f32 * 0.42) as i32;
        wallpaper::set_shot_window(Some(((x, y, wpx as i32, hpx as i32), mon)));
        let out = (|| unsafe {
            let target = bitmap(dc, wpx, hpx, 96.0 * s, D2D1_BITMAP_OPTIONS_TARGET)?;
            dc.SetTarget(&target);
            dc.SetDpi(96.0 * s, 96.0 * s);
            let layer = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: pw, height: ph }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
            layer.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let lrt: &ID2D1RenderTarget = &layer;
            lrt.BeginDraw();
            lrt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            body(lrt);
            lrt.SetTransform(&popup::IDENTITY);
            lrt.EndDraw(None, None).ok()?;
            let panel = layer.GetBitmap().ok()?;
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            let wall = wallpaper::under_rt(rt, s, None).map(|w| w.0);
            if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, cw, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            // Window shadow: diffuse, a bit lower than higher
            for i in 0..16 {
                let g = 1.0 + i as f32 * 1.2;
                let a = 0.05 * (1.0 - i as f32 / 16.0);
                let r = rect(M - g, M - g + 4.0, M + pw + g, M + ph + g + 4.0);
                let sb = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, a), None).ok()?;
                rt.FillRoundedRectangle(&rrect(r, RADIUS + g), &sb);
            }
            let fac: ID2D1Factory = rt.GetFactory().ok()?;
            let geo = fac.CreateRoundedRectangleGeometry(&rrect(rect(M, M, M + pw, M + ph), RADIUS)).ok()?;
            let lp = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
                geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().ok()?)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: popup::IDENTITY,
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            rt.PushLayer(&lp, None);
            if let Some(b) = &wall {
                let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
                blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &BLUR.to_le_bytes()).ok()?;
                blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes()).ok()?;
                blur.SetInput(0, b, true);
                let img = blur.GetOutput().ok()?;
                dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            // Windows blur veil (`popup::set_glass`, AABBGGRR)
            let veil = if light { rgba(0xF4 as f32 / 255.0, 0xF4 as f32 / 255.0, 0xF4 as f32 / 255.0, 0x30 as f32 / 255.0) } else { rgba(0x28 as f32 / 255.0, 0x28 as f32 / 255.0, 0x28 as f32 / 255.0, 0x10 as f32 / 255.0) };
            let vb = rt.CreateSolidColorBrush(&veil, None).ok()?;
            rt.FillRectangle(&rect(M, M, M + pw, M + ph), &vb);
            rt.DrawBitmap(&panel, Some(&rect(M, M, M + pw, M + ph)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            rt.PopLayer();
            rt.EndDraw(None, None).ok()?;
            dc.SetTarget(None);
            let px = read_back(dc, &target, wpx, hpx)?;
            Some((wpx, hpx, px))
        })();
        wallpaper::set_shot_window(None);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_per_view() {
        // Initial switch: launch-at-startup on when installing; delete settings off
        assert!(initial_option(&Vista::Bienvenida));
        assert!(!initial_option(&Vista::Desinstalar));
        assert!(!initial_option(&Vista::MasVieja { instalada: "1.0.0".into() }));
        // Texts: each view has a primary button and, except when done, a secondary
        let mut m = Model::new(Vista::Actualizar { de: "0.1.0".into() }, false);
        let tx = texts(&m);
        assert!(tx.prim.contains(env!("CARGO_PKG_VERSION")));
        assert!(tx.sub.contains("0.1.0"));
        assert!(tx.option.is_none() && tx.sec.is_some());
        m.phase = Phase::Failed("x".into());
        assert!(texts(&m).note.contains('x'));
        let mut d = Model::new(Vista::Desinstalar, false);
        assert!(texts(&d).option.is_some());
        d.phase = Phase::Done;
        let t = texts(&d);
        assert!(t.sec.is_none() && t.option.is_none());
        assert!(texts(&Model::new(Vista::Bienvenida, true)).option.is_some());
    }

    #[test]
    fn wizard_steps() {
        let v = |paso| Vista::Asistente { paso, instalar: false, arranque: true, eleccion: DEFAULT_CHOICES };
        // Widgets and Dock checked; hiding the Windows taskbar not
        assert!(initial_option(&v(0)) && initial_option(&v(1)) && !initial_option(&v(2)));
        // Without the Dock, the second step is the last
        assert!(!is_last_step(0, true) && !is_last_step(1, true) && is_last_step(1, false) && is_last_step(2, false));
        let m = Model::new(v(1), false);
        let tx = texts(&m);
        assert!(tx.note.contains('2') && tx.sec.is_some());
        assert_eq!(tx.prim, crate::i18n::t("Empezar"));
        assert_eq!(texts(&Model::new(v(1), true)).prim, crate::i18n::t("Siguiente"));
    }
}
