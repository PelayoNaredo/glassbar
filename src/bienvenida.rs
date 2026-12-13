//! Ventana propia de la instalación: bienvenida (instalar o probar sin instalar), mover a su sitio,
//! actualizar, versión más vieja y desinstalar. Mismo vidrio, tinta, radios y tipografía que los paneles
//! y la Configuración (`popup`), con los muelles del Dock y respetando el movimiento reducido.
//!
//! Teclado: Intro = la acción principal, Esc = cerrar (y Espacio cambia el interruptor). Se arrastra desde
//! cualquier parte que no sea un control.
//!
//! `MACBAR_WELCOMESHOT=<carpeta>` (con `MACBAR_DEMO=1`) la pinta fuera de pantalla sin lanzar nada (ver `shot`).

use super::*;
use crate::dock::model::{approach, Spring};
use crate::instalar;
use crate::popup::Ui;
use std::collections::HashMap;

/// Ancho de la ventana (DIP).
const W: f32 = 420.0;
/// Bordes de la tarjeta y de los botones, y margen del texto.
const X0: f32 = 20.0;
const X1: f32 = W - 20.0;
const PAD: f32 = 30.0;
const BTN_H: f32 = 32.0;
const LOGO: f32 = 60.0;

const ID_PRIM: u32 = 1;
const ID_SEC: u32 = 2;
const ID_OPC: u32 = 3;

const TIMER_ANIM: usize = 1;
const WM_HECHO: u32 = WM_APP + 61;

/// Qué pregunta la ventana.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Vista {
    Bienvenida, Mover, Actualizar { de: String }, MasVieja { instalada: String }, Desinstalar,
    /// Primer uso, tras «Instalar» o «Probar sin instalar»: widgets, Dock y barra de tareas de Windows, un
    /// paso cada uno (el de la barra de Windows solo con el Dock). `eleccion`: lo elegido en cada paso.
    Asistente { paso: u8, instalar: bool, arranque: bool, eleccion: [bool; 3] },
}

/// Lo que sale marcado en cada paso del asistente: widgets sí, Dock sí, ocultar la barra de Windows no.
const ELECCION_INICIAL: [bool; 3] = [true, true, false];

/// ¿Es el último paso? (sin Dock no hay paso de la barra de Windows)
fn ultimo_paso(paso: u8, opcion: bool) -> bool { paso >= 2 || (paso == 1 && !opcion) }

/// Qué hace el programa después: arrancar la barra (probar sin instalar) o salir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Salida { Seguir, Salir }

#[derive(Clone, Debug, PartialEq, Eq)]
enum Fase { Lista, Trabajando, Fallo(String), Hecho }

struct Modelo {
    vista: Vista,
    fase: Fase,
    /// El interruptor: «Abrir al iniciar Windows» o «Borrar también mis ajustes».
    opcion: bool,
    knob: Spring,
}

impl Modelo {
    fn new(vista: Vista, opcion: bool) -> Self { Modelo { vista, fase: Fase::Lista, opcion, knob: Spring::at(if opcion { 1.0 } else { 0.0 }) } }
}

/// Valor inicial del interruptor de cada vista.
fn opcion_inicial(v: &Vista) -> bool {
    match v {
        Vista::Bienvenida => true,
        Vista::Mover => instalar::arranque_actual(),
        Vista::Asistente { paso, eleccion, .. } => eleccion[(*paso as usize).min(2)],
        _ => false,
    }
}

struct Textos {
    titulo: String,
    sub: String,
    /// Rótulo y explicación del interruptor (si lo hay).
    opcion: Option<(&'static str, &'static str)>,
    nota: String,
    sec: Option<String>,
    prim: String,
    /// Lo que dice el botón principal mientras trabaja.
    trabajando: &'static str,
}

fn textos(m: &Modelo) -> Textos {
    use crate::i18n::{t, tf};
    let propia = env!("CARGO_PKG_VERSION");
    if m.fase == Fase::Hecho {
        let sub = if m.opcion { t("No queda nada de Glassbar en este equipo.") } else { t("Tus ajustes siguen en %APPDATA%\\glassbar por si vuelves.") };
        return Textos { titulo: t("Glassbar se ha desinstalado").into(), sub: sub.into(), opcion: None, nota: String::new(), sec: None, prim: t("Cerrar").into(), trabajando: "" };
    }
    let mut x = match &m.vista {
        Vista::Bienvenida => Textos {
            titulo: "Glassbar".into(),
            sub: t("Barra de menús, isla dinámica, widgets y Dock para Windows 11.").into(),
            opcion: Some((t("Abrir al iniciar Windows"), "")),
            nota: t("Se instala solo para tu usuario, sin permisos de administrador.").into(),
            sec: Some(t("Probar sin instalar").into()),
            prim: t("Instalar").into(),
            trabajando: t("Instalando…"),
        },
        Vista::Mover => Textos {
            titulo: t("Mueve Glassbar a su sitio").into(),
            sub: t("Tendrá su acceso en el menú Inicio y podrás desinstalarla desde Configuración de Windows.").into(),
            opcion: Some((t("Abrir al iniciar Windows"), "")),
            nota: t("Tus ajustes no cambian. Después puedes borrar este archivo.").into(),
            sec: Some(t("Ahora no").into()),
            prim: t("Mover a su sitio").into(),
            trabajando: t("Moviendo…"),
        },
        Vista::Actualizar { de } => Textos {
            titulo: t("Actualizar Glassbar").into(),
            sub: if de == "?" { tf("Este archivo trae la versión {}.", &[&propia]) } else { tf("Tienes la versión {} y este archivo trae la {}.", &[de, &propia]) },
            opcion: None,
            nota: t("Glassbar se cerrará un momento y volverá a abrirse. Tus ajustes se quedan como están.").into(),
            sec: Some(t("Ahora no").into()),
            prim: tf("Actualizar a v{}", &[&propia]),
            trabajando: t("Actualizando…"),
        },
        Vista::MasVieja { instalada } => Textos {
            titulo: t("Ya tienes una versión más nueva").into(),
            sub: tf("Instalada: v{} · Este archivo: v{}", &[instalada, &propia]),
            opcion: None,
            nota: t("No se instala una versión anterior encima de una más nueva.").into(),
            sec: Some(t("Cerrar").into()),
            prim: tf("Abrir la v{}", &[instalada]),
            trabajando: t("Abriendo…"),
        },
        Vista::Asistente { paso, instalar, .. } => {
            let fin = ultimo_paso(*paso, m.opcion);
            let total = if *paso == 0 || !fin || *paso == 2 { 3 } else { 2 };
            let (titulo, sub, op) = match paso {
                0 => (t("Widgets en el escritorio"), t("Reloj, tiempo, calendario, música y más. Luego eliges cuáles y dónde."), t("Poner widgets")),
                1 => (t("Dock"), t("Tus apps ancladas y las ventanas abiertas, abajo y con aumento, como en macOS."), t("Usar el Dock")),
                _ => (t("Barra de tareas de Windows"), t("Con el Dock, la barra de Windows sobra. Vuelve sola al cerrar Glassbar."), t("Ocultarla")),
            };
            Textos {
                titulo: titulo.into(),
                sub: sub.into(),
                opcion: Some((op, "")),
                nota: tf("Paso {} de {} · Todo se cambia luego en Configuración", &[&(paso + 1).to_string(), &total.to_string()]),
                sec: Some(t("Atrás").into()),
                prim: if !fin { t("Siguiente").into() } else if *instalar { t("Instalar").into() } else { t("Empezar").into() },
                trabajando: t("Instalando…"),
            }
        }
        Vista::Desinstalar => Textos {
            titulo: t("Desinstalar Glassbar").into(),
            sub: t("Se quitan la app, su acceso en Inicio y el arranque con Windows.").into(),
            opcion: Some((t("Borrar también mis ajustes"), t("Widgets, perfiles y config.ini de %APPDATA%\\glassbar"))),
            nota: String::new(),
            sec: Some(t("Cancelar").into()),
            prim: t("Desinstalar").into(),
            trabajando: t("Desinstalando…"),
        },
    };
    if let Fase::Fallo(e) = &m.fase {
        x.nota = tf("No se pudo completar: {}", &[e]);
        x.prim = t("Reintentar").into();
    }
    x
}

// ---------------------------------------------------------------- disposición
/// Tipos de letra propios (los demás, los de los paneles).
struct Fx { titulo: IDWriteTextFormat, cuerpo: IDWriteTextFormat, nota: IDWriteTextFormat }

fn fx(dw: &IDWriteFactory) -> Fx {
    let par = |size: f32| {
        let f = make_format(dw, FONT, size, DWRITE_FONT_WEIGHT_NORMAL);
        unsafe {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        f
    };
    Fx { titulo: make_format(dw, FONT, 20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), cuerpo: par(12.5), nota: par(11.5) }
}

/// Párrafo maquetado (centrado, con saltos de línea) y su alto.
fn parrafo(dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str, w: f32) -> Option<(IDWriteTextLayout, f32)> {
    unsafe {
        let l = dw.CreateTextLayout(&wide(s), f, w, 1000.0).ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        l.GetMetrics(&mut m).ok()?;
        Some((l, m.height.ceil()))
    }
}

/// Dónde va cada cosa (DIP) y el alto total.
struct Disp {
    h: f32,
    logo_y: f32,
    titulo_y: f32,
    sub: Option<(IDWriteTextLayout, f32)>,
    sub_y: f32,
    carta: Option<(f32, f32)>,
    nota: Option<(IDWriteTextLayout, f32)>,
    nota_y: f32,
    botones_y: f32,
}

fn disponer(tx: &Textos, dw: &IDWriteFactory, fx: &Fx) -> Disp {
    let mut y = 30.0;
    let logo_y = y;
    y += LOGO + 16.0;
    let titulo_y = y;
    y += 26.0 + 4.0;
    let sub = parrafo(dw, &fx.cuerpo, &tx.sub, W - 2.0 * PAD);
    let sub_y = y;
    y += sub.as_ref().map(|s| s.1).unwrap_or(0.0);
    let carta = tx.opcion.map(|(_, desc)| {
        y += 20.0;
        let h = if desc.is_empty() { 44.0 } else { 56.0 };
        let c = (y, h);
        y += h;
        c
    });
    let nota = (!tx.nota.is_empty()).then(|| parrafo(dw, &fx.nota, &tx.nota, W - 2.0 * PAD)).flatten();
    let mut nota_y = y;
    if let Some((_, h)) = &nota {
        y += if carta.is_some() { 12.0 } else { 14.0 };
        nota_y = y;
        y += h;
    }
    y += 24.0;
    let botones_y = y;
    y += BTN_H + 20.0;
    Disp { h: y.ceil(), logo_y, titulo_y, sub, sub_y, carta, nota, nota_y, botones_y }
}

// ---------------------------------------------------------------- pintura
fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, k: f32) -> D2D1_COLOR_F {
    rgba(a.r + (b.r - a.r) * k, a.g + (b.g - a.g) * k, a.b + (b.b - a.b) * k, a.a + (b.a - a.a) * k)
}

/// La marca de Glassbar (la del favicon de la web): la barra con su isla, el punto de acento y el Dock.
fn logo(ui: &Ui, cx: f32, y: f32) {
    let rt = ui.rt;
    let k = LOGO / 64.0;
    let (x, y) = (cx - LOGO / 2.0, y);
    let r = |l: f32, t: f32, rr: f32, b: f32| rect(x + l * k, y + t * k, x + rr * k, y + b * k);
    let dark = rgba(0.043, 0.043, 0.059, 1.0);
    unsafe {
        // Sombra suave debajo (un poco más marcada sobre vidrio claro)
        let sa = if ui.ink > 0.5 { 0.05 } else { 0.08 };
        for i in 0..6 {
            let g = 1.0 + i as f32 * 1.2;
            let q = rect(x - g, y - g + 2.5, x + LOGO + g, y + LOGO + g + 2.5);
            rt.FillRoundedRectangle(&rrect(q, 15.0 * k + g), &ui.brush(rgba(0.0, 0.0, 0.0, sa * (1.0 - i as f32 / 6.0))));
        }
        rt.FillRoundedRectangle(&rrect(r(0.0, 0.0, 64.0, 64.0), 15.0 * k), &ui.brush(dark));
        // Filo de luz para que no se pierda sobre vidrio oscuro
        let px = 1.0 / ui.s;
        rt.DrawRoundedRectangle(&rrect(rect(x + px / 2.0, y + px / 2.0, x + LOGO - px / 2.0, y + LOGO - px / 2.0), 15.0 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.10)), px, None);
        rt.FillRoundedRectangle(&rrect(r(8.0, 10.0, 56.0, 21.0), 5.5 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.92)));
        rt.FillRoundedRectangle(&rrect(r(24.0, 12.5, 40.0, 18.5), 3.0 * k), &ui.brush(dark));
        let e = D2D1_ELLIPSE { point: Vector2 { X: x + 28.0 * k, Y: y + 15.5 * k }, radiusX: 1.7 * k, radiusY: 1.7 * k };
        rt.FillEllipse(&e, &ui.brush(crate::profiles::accent(1.0)));
        rt.FillRoundedRectangle(&rrect(r(16.0, 45.0, 48.0, 54.0), 4.5 * k), &ui.brush(rgba(1.0, 1.0, 1.0, 0.35)));
    }
}

/// Arco que gira (mientras trabaja). `t`: segundos.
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

/// Botón: el principal con el acento (con mesura) y el secundario como los de la Configuración.
fn boton(ui: &mut Ui, r: D2D_RECT_F, label: &str, id: u32, principal: bool, activo: bool, giro: Option<f32>) {
    let k = ui.heat(id);
    let rt = ui.rt;
    unsafe {
        if principal {
            let base = crate::profiles::accent(1.0);
            rt.FillRoundedRectangle(&rrect(r, 8.0), &ui.brush(mix(base, rgba(1.0, 1.0, 1.0, 1.0), 0.10 * k)));
        } else {
            rt.FillRoundedRectangle(&rrect(r, 8.0), &ui.wa(0.085 + 0.075 * k));
        }
    }
    if !activo && !principal { popup::push_alpha(rt, 0.4); }
    let txt = if principal { ui.brush(rgba(1.0, 1.0, 1.0, 0.97)) } else { ui.white.clone() };
    let lw = ui.p.width(&ui.f.lbl, label);
    let gw = if giro.is_some() { 20.0 } else { 0.0 };
    let x0 = (r.left + r.right) / 2.0 - (lw + gw) / 2.0;
    if let Some(t) = giro { spinner(ui, x0 + 7.0, (r.top + r.bottom) / 2.0, t, &txt); }
    ui.text(&ui.f.lbl, label, x0 + gw, r.top, r.bottom - r.top, &txt);
    if !activo && !principal { unsafe { rt.PopLayer(); } }
    if activo { ui.hit(r, id); }
}

/// Pinta todo el contenido (sin el vidrio ni el velo, que pone quien llama). `t`: segundos (el giro).
fn pintar(ui: &mut Ui, m: &Modelo, tx: &Textos, d: &Disp, fx: &Fx, t: f32, reducido: bool) {
    let rt = ui.rt;
    let cx = W / 2.0;
    logo(ui, cx, d.logo_y);
    ui.text_c(&fx.titulo, &tx.titulo, cx, d.titulo_y, 26.0, &ui.white);
    unsafe {
        if let Some((l, _)) = &d.sub { rt.DrawTextLayout(Vector2 { X: PAD, Y: ui.p.snap(d.sub_y) }, l, &ui.dim, D2D1_DRAW_TEXT_OPTIONS_NONE); }
    }
    let libre = matches!(m.fase, Fase::Lista | Fase::Fallo(_));
    // El interruptor, en una tarjeta como las filas de la Configuración
    if let (Some((cy0, ch)), Some((label, desc))) = (d.carta, tx.opcion) {
        let r = rect(X0, cy0, X1, cy0 + ch);
        unsafe { rt.FillRoundedRectangle(&rrect(r, 10.0), &ui.wa(0.05)); }
        let heat = ui.heat(ID_OPC);
        if heat > 0.01 { unsafe { rt.FillRoundedRectangle(&rrect(rect(X0 + 4.0, cy0 + 3.0, X1 - 4.0, cy0 + ch - 3.0), 8.0), &ui.wa(0.045 * heat)); } }
        if !libre { popup::push_alpha(rt, 0.4); }
        let l = X0 + 14.0;
        if desc.is_empty() {
            ui.text(&ui.f.lbl, label, l, cy0, ch, &ui.white);
        } else {
            ui.text(&ui.f.lbl, label, l, cy0 + 9.0, 18.0, &ui.white);
            ui.text(&ui.f.sub, desc, l, cy0 + 28.0, 15.0, &ui.dim);
        }
        // Interruptor tipo iOS (el de la Configuración): la bolita se desliza y el fondo pasa al acento
        let v = m.knob.x.clamp(-0.1, 1.1);
        let (sx, sy) = (X1 - 14.0 - 38.0, cy0 + ch / 2.0);
        let off = ui.ic(0.16 + 0.06 * heat);
        unsafe {
            rt.FillRoundedRectangle(&rrect(rect(sx, sy - 11.0, sx + 38.0, sy + 11.0), 11.0), &ui.brush(mix(off, crate::profiles::accent(1.0), v.clamp(0.0, 1.0))));
            let kx = sx + 11.0 + v * 16.0;
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: kx, Y: sy + 0.8 }, radiusX: 9.2, radiusY: 9.2 }, &ui.brush(rgba(0.0, 0.0, 0.0, 0.16)));
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: kx, Y: sy }, radiusX: 9.0, radiusY: 9.0 }, &ui.brush(rgba(1.0, 1.0, 1.0, 1.0)));
        }
        if !libre { unsafe { rt.PopLayer(); } }
        if libre { ui.hit(r, ID_OPC); }
    }
    if let Some((l, _)) = &d.nota {
        let b = if matches!(m.fase, Fase::Fallo(_)) {
            if ui.ink > 0.5 { ui.brush(rgba(0.78, 0.16, 0.12, 1.0)) } else { ui.brush(rgba(1.0, 0.50, 0.46, 0.95)) }
        } else { ui.faint.clone() };
        unsafe { rt.DrawTextLayout(Vector2 { X: PAD, Y: ui.p.snap(d.nota_y) }, l, &b, D2D1_DRAW_TEXT_OPTIONS_NONE); }
    }
    // Botones: el secundario a la izquierda y el principal a la derecha, del mismo ancho
    let y = d.botones_y;
    let trabajando = m.fase == Fase::Trabajando;
    let giro = (trabajando && !reducido).then_some(t);
    let prim = if trabajando { tx.trabajando.to_string() } else { tx.prim.clone() };
    match &tx.sec {
        Some(sec) => {
            let mid = (X0 + X1) / 2.0;
            boton(ui, rect(X0, y, mid - 5.0, y + BTN_H), sec, ID_SEC, false, !trabajando, None);
            boton(ui, rect(mid + 5.0, y, X1, y + BTN_H), &prim, ID_PRIM, true, !trabajando, giro);
        }
        None => boton(ui, rect(X0, y, X1, y + BTN_H), &prim, ID_PRIM, true, !trabajando, giro),
    }
}

/// La `Ui` de los paneles sobre un lienzo cualquiera.
fn nueva_ui<'a>(p: Painter<'a>, rt: &'a ID2D1RenderTarget, f: &'a popup::Fonts, s: f32, hover: Option<u32>, glow: HashMap<u32, f32>) -> Ui<'a> {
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

// ---------------------------------------------------------------- ventana
struct Win {
    target: Option<ID2D1HwndRenderTarget>,
    dw: IDWriteFactory,
    cache: RefCell<Caches>,
    f: popup::Fonts,
    fx: Fx,
    m: Modelo,
    hits: Vec<(D2D_RECT_F, u32)>,
    hover: Option<u32>,
    pressed: Option<u32>,
    glow: HashMap<u32, f32>,
    /// Entrada (muelle 0 → 1) y opacidad de la ventana.
    entrada: Spring,
    alpha: f32,
    cierre: Option<Instant>,
    last: Instant,
    t0: Instant,
    salida: Salida,
    h: f32,
}

thread_local! { static WIN: RefCell<Option<Win>> = const { RefCell::new(None) }; }
/// Resultado del trabajo en segundo plano (instalar, actualizar, desinstalar).
static RESULTADO: Mutex<Option<Result<(), String>>> = Mutex::new(None);

fn with_win<R>(f: impl FnOnce(&mut Win) -> R) -> Option<R> { WIN.with(|w| w.borrow_mut().as_mut().map(f)) }

/// Enseña la ventana y espera a que se cierre. Hace lo que se elija (instalar, actualizar, desinstalar…).
pub fn mostrar(vista: Vista) -> Salida {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        profiles::load_accent();
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let class = w!("GlassbarBienvenida");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // En el monitor del ratón, a su escala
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
        let opcion = opcion_inicial(&vista);
        let m = Modelo::new(vista, opcion);
        let h = disponer(&textos(&m), &dw, &fxs).h;
        let (wpx, hpx) = ((W * s).round() as i32, (h * s).round() as i32);
        let wa = mi.rcWork;
        let x = wa.left + (wa.right - wa.left - wpx) / 2;
        // Un pelín por encima del centro (donde se mira)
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
        let reducido = crate::deskv3::reduced();
        WIN.with(|w| *w.borrow_mut() = Some(Win {
            target: None, f: popup::panel_fonts(&dw), dw, cache: RefCell::new(Caches::default()), fx: fxs, m,
            hits: Vec::new(), hover: None, pressed: None, glow: HashMap::new(),
            entrada: Spring::at(if reducido { 1.0 } else { 0.0 }), alpha: 0.0, cierre: None, last: Instant::now(), t0: Instant::now(), salida: Salida::Salir, h,
        }));
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        SetTimer(Some(hwnd), TIMER_ANIM, 15, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        WIN.with(|w| w.borrow_mut().take()).map(|w| w.salida).unwrap_or(Salida::Salir)
    }
}

fn pedir_frames(hwnd: HWND) { unsafe { SetTimer(Some(hwnd), TIMER_ANIM, 15, None); } }

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        BeginPaint(hwnd, &mut ps);
        let reducido = crate::deskv3::reduced();
        with_win(|w| {
            if w.target.is_none() { w.target = popup::make_target(hwnd); }
            let Some(rt) = w.target.clone() else { return };
            let s = scale_of(hwnd);
            let tx = textos(&w.m);
            let d = disponer(&tx, &w.dw, &w.fx);
            let p = Painter { rt: &rt, dw: &w.dw, cache: &w.cache, h: 100.0, s };
            let mut ui = nueva_ui(p, &rt, &w.f, s, w.hover, w.glow.clone());
            rt.BeginDraw();
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            rt.FillRectangle(&rect(0.0, 0.0, W, w.h), &ui.brush(popup::tint()));
            popup::glass_edge(&rt, W, w.h, s);
            // Entrada: crece un poco desde el centro con el muelle; al cerrar, encoge un pelín
            let sc = if reducido { 1.0 } else if let Some(c) = w.cierre { 1.0 - 0.015 * popup::ease_out(c.elapsed().as_secs_f32() / 0.14) } else { 0.965 + 0.035 * w.entrada.x };
            let (px, py) = (W / 2.0, w.h / 2.0);
            rt.SetTransform(&Matrix3x2 { M11: sc, M12: 0.0, M21: 0.0, M22: sc, M31: px * (1.0 - sc), M32: py * (1.0 - sc) });
            pintar(&mut ui, &w.m, &tx, &d, &w.fx, w.t0.elapsed().as_secs_f32(), reducido);
            rt.SetTransform(&popup::IDENTITY);
            w.hits = std::mem::take(&mut ui.hits);
            drop(ui);
            if rt.EndDraw(None, None).is_err() { w.target = None; let _ = InvalidateRect(Some(hwnd), None, false); }
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Un fotograma de animación. Devuelve si hay que seguir y si hay que destruir la ventana.
fn tick(hwnd: HWND) -> (bool, bool) {
    let reducido = crate::deskv3::reduced();
    with_win(|w| {
        let dt = crate::card::paso(w.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        w.last = Instant::now();
        let mut mas = false;
        let mut fin = false;
        if let Some(c) = w.cierre {
            let k = (c.elapsed().as_secs_f32() / 0.14).min(1.0);
            w.alpha = 1.0 - popup::ease_out(k);
            if k >= 1.0 { fin = true; } else { mas = true; }
        } else if reducido {
            w.entrada = Spring::at(1.0);
            mas |= approach(&mut w.alpha, 1.0, dt, 0.06);
        } else {
            // El muelle de la entrada: algo de rebote, muy poco (se nota sin verse)
            mas |= w.entrada.step(1.0, dt, 0.42, 0.80);
            let a = (w.entrada.x * 1.7).clamp(0.0, 1.0);
            mas |= (a - w.alpha).abs() > 0.001;
            w.alpha = a;
        }
        let objetivo = if w.m.opcion { 1.0 } else { 0.0 };
        if reducido { w.m.knob = Spring::at(objetivo); } else { mas |= w.m.knob.step(objetivo, dt, 0.30, 0.86); }
        // Brillo de «ratón encima»: rápido al entrar, algo más lento al salir
        if let Some(h) = w.hover { w.glow.entry(h).or_insert(0.0); }
        for (id, v) in w.glow.iter_mut() {
            let t = if w.hover == Some(*id) { 1.0 } else { 0.0 };
            mas |= approach(v, t, dt, if t > *v { 0.05 } else { 0.14 });
        }
        w.glow.retain(|_, v| *v > 0.0);
        if w.m.fase == Fase::Trabajando && !reducido { mas = true; }
        unsafe { let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (w.alpha.clamp(0.0, 1.0) * 255.0) as u8, LWA_ALPHA); }
        (mas, fin)
    }).unwrap_or((false, true))
}

/// Ajusta el alto de la ventana al contenido (al cambiar de fase), sin moverle el centro.
fn reajustar(hwnd: HWND) {
    let Some((h, cambia)) = with_win(|w| {
        let h = disponer(&textos(&w.m), &w.dw, &w.fx).h;
        let c = (h - w.h).abs() > 0.5;
        w.h = h;
        (h, c)
    }) else { return };
    if !cambia { return; }
    unsafe {
        let s = scale_of(hwnd);
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let hpx = (h * s).round() as i32;
        let cy = (r.top + r.bottom) / 2;
        let _ = SetWindowPos(hwnd, None, r.left, cy - hpx / 2, r.right - r.left, hpx, SWP_NOZORDER | SWP_NOACTIVATE);
        // Se pinta en el mismo paso: si no, la ventana ya movida y con el alto nuevo enseñaba un fotograma
        // con el contenido de antes (desplazado medio cambio de alto)
        let _ = InvalidateRect(Some(hwnd), None, false);
        let _ = UpdateWindow(hwnd);
    }
}

fn cerrar(hwnd: HWND, s: Salida) {
    with_win(|w| { if w.cierre.is_none() { w.salida = s; w.cierre = Some(Instant::now()); } });
    pedir_frames(hwnd);
}

enum Accion { Nada, Cerrar(Salida), Trabajar(Box<dyn FnOnce() -> Result<(), String> + Send>) }

/// La acción principal (botón o Intro).
fn principal(w: &mut Win) -> Accion {
    match (&w.m.fase, &w.m.vista) {
        (Fase::Trabajando, _) => Accion::Nada,
        (Fase::Hecho, _) => Accion::Cerrar(Salida::Salir),
        // Instalar: antes, el asistente de primer uso
        (_, Vista::Bienvenida) => { ir_al_asistente(w, true); Accion::Nada }
        (_, Vista::Asistente { paso, instalar: inst, arranque, eleccion }) => {
            let (paso, inst, arranque, mut eleccion) = (*paso, *inst, *arranque, *eleccion);
            eleccion[paso as usize] = w.m.opcion;
            w.m.fase = Fase::Lista;
            if !ultimo_paso(paso, w.m.opcion) {
                w.m.vista = Vista::Asistente { paso: paso + 1, instalar: inst, arranque, eleccion };
                w.m.opcion = eleccion[paso as usize + 1];
                return Accion::Nada;
            }
            w.m.vista = Vista::Asistente { paso, instalar: inst, arranque, eleccion };
            aplicar_eleccion(eleccion);
            if !inst { instalar::recordar_probar(); return Accion::Cerrar(Salida::Seguir); }
            Accion::Trabajar(Box::new(move || {
                let exe = instalar::instalar(Some(arranque))?;
                if instalar::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
            }))
        }
        (_, Vista::Mover) => {
            let on = w.m.opcion;
            Accion::Trabajar(Box::new(move || {
                let exe = instalar::instalar(Some(on))?;
                if instalar::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
            }))
        }
        (_, Vista::Actualizar { .. }) => Accion::Trabajar(Box::new(|| {
            let exe = instalar::instalar(None)?;
            if instalar::lanzar(&exe, true) { Ok(()) } else { Err(crate::i18n::t("No se pudo abrir la copia instalada").into()) }
        })),
        (_, Vista::MasVieja { .. }) => { instalar::lanzar(&instalar::rutas().exe, false); Accion::Cerrar(Salida::Salir) }
        (_, Vista::Desinstalar) => { let b = w.m.opcion; Accion::Trabajar(Box::new(move || instalar::desinstalar(b))) }
    }
}

/// La secundaria (botón de la izquierda).
fn secundaria(w: &mut Win) -> Accion {
    match (&w.m.fase, &w.m.vista) {
        (Fase::Trabajando | Fase::Hecho, _) => Accion::Nada,
        // «Probar sin instalar» y «Ahora no» (mover) se recuerdan: no se vuelve a preguntar
        (_, Vista::Bienvenida) => { ir_al_asistente(w, false); Accion::Nada }
        (_, Vista::Mover) => { instalar::recordar_probar(); Accion::Cerrar(Salida::Seguir) }
        // Atrás: al paso anterior, o a la bienvenida desde el primero
        (_, Vista::Asistente { paso, instalar: inst, arranque, eleccion }) => {
            let (paso, inst, arranque, mut eleccion) = (*paso, *inst, *arranque, *eleccion);
            eleccion[paso as usize] = w.m.opcion;
            w.m.fase = Fase::Lista;
            if paso == 0 {
                w.m.vista = Vista::Bienvenida;
                w.m.opcion = arranque;
            } else {
                w.m.vista = Vista::Asistente { paso: paso - 1, instalar: inst, arranque, eleccion };
                w.m.opcion = eleccion[paso as usize - 1];
            }
            Accion::Nada
        }
        (_, Vista::Actualizar { .. }) => Accion::Cerrar(Salida::Seguir),
        (_, Vista::MasVieja { .. } | Vista::Desinstalar) => Accion::Cerrar(Salida::Salir),
    }
}

/// De la bienvenida al primer paso del asistente (recordando «Abrir al iniciar Windows»).
fn ir_al_asistente(w: &mut Win, instalar: bool) {
    w.m.vista = Vista::Asistente { paso: 0, instalar, arranque: w.m.opcion, eleccion: ELECCION_INICIAL };
    w.m.opcion = ELECCION_INICIAL[0];
}

/// Deja escrito lo elegido antes de que arranque la barra (aquí o en la copia instalada).
fn aplicar_eleccion(e: [bool; 3]) {
    if sys::demo() { return; }
    crate::desk::preparar(e[0]);
    crate::dock::preparar(e[1], e[1] && e[2]);
}

fn hacer(hwnd: HWND, a: Accion) {
    match a {
        Accion::Nada => {}
        Accion::Cerrar(s) => cerrar(hwnd, s),
        Accion::Trabajar(f) => {
            with_win(|w| w.m.fase = Fase::Trabajando);
            reajustar(hwnd);
            let h = hwnd.0 as isize;
            std::thread::spawn(move || {
                let r = f();
                *RESULTADO.lock().unwrap() = Some(r);
                unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_HECHO, WPARAM(0), LPARAM(0)); }
            });
            pedir_frames(hwnd);
        }
    }
}

fn pulsar(hwnd: HWND, id: u32) {
    let a = with_win(|w| match id {
        ID_PRIM => principal(w),
        ID_SEC => secundaria(w),
        ID_OPC if matches!(w.m.fase, Fase::Lista | Fase::Fallo(_)) => { w.m.opcion = !w.m.opcion; Accion::Nada }
        _ => Accion::Nada,
    }).unwrap_or(Accion::Nada);
    hacer(hwnd, a);
    // (cambia de paso: el alto puede cambiar)
    reajustar(hwnd);
    pedir_frames(hwnd);
    unsafe { let _ = InvalidateRect(Some(hwnd), None, false); }
}

fn hit_at(hwnd: HWND, x: i32, y: i32) -> Option<u32> {
    let s = scale_of(hwnd);
    let (x, y) = (x as f32 / s, y as f32 / s);
    with_win(|w| w.hits.iter().rev().find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom).map(|(_, i)| *i)).flatten()
}

fn set_hover(hwnd: HWND, h: Option<u32>) {
    let cambia = with_win(|w| { let c = w.hover != h; w.hover = h; c }).unwrap_or(false);
    if cambia { pedir_frames(hwnd); }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = |lp: LPARAM| ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_PAINT => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER if wp.0 == TIMER_ANIM => {
                let (mas, fin) = tick(hwnd);
                if fin { let _ = KillTimer(Some(hwnd), TIMER_ANIM); let _ = DestroyWindow(hwnd); return LRESULT(0); }
                if !mas { let _ = KillTimer(Some(hwnd), TIMER_ANIM); }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            // Fuera de los controles, se arrastra la ventana entera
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
                if let Some(id) = h.filter(|h| Some(*h) == p) { pulsar(hwnd, id); }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_RETURN => pulsar(hwnd, ID_PRIM),
                    VK_SPACE => pulsar(hwnd, ID_OPC),
                    VK_ESCAPE => {
                        let ocupado = with_win(|w| w.m.fase == Fase::Trabajando).unwrap_or(false);
                        if !ocupado { cerrar(hwnd, Salida::Salir); }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let ocupado = with_win(|w| w.m.fase == Fase::Trabajando).unwrap_or(false);
                if !ocupado { cerrar(hwnd, Salida::Salir); }
                LRESULT(0)
            }
            WM_HECHO => {
                let r = RESULTADO.lock().unwrap().take();
                let a = with_win(|w| match r {
                    Some(Ok(())) if w.m.vista == Vista::Desinstalar => { w.m.fase = Fase::Hecho; Accion::Nada }
                    Some(Ok(())) => Accion::Cerrar(Salida::Salir),
                    Some(Err(e)) => { w.m.fase = Fase::Fallo(e); Accion::Nada }
                    None => Accion::Nada,
                }).unwrap_or(Accion::Nada);
                reajustar(hwnd);
                hacer(hwnd, a);
                pedir_frames(hwnd);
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
            // Otro monitor con otra escala: el tamaño que toca a esa escala, centrado donde propone Windows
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

// ---------------------------------------------------------------- render fuera de pantalla
/// `MACBAR_WELCOMESHOT=<carpeta>`: pinta la bienvenida, la actualización, «mover a su sitio» y la
/// desinstalación (y el error de una instalación), en oscuro y claro, a 1x y 1,5x, centradas en el
/// monitor principal sobre su trozo de fondo de pantalla desenfocado, y guarda `<vista>_<tema>_<escala>.png`
/// y la hoja de contactos `hoja_instalador.png`. `MACBAR_WELCOMESHOT_IDIOMA=en`: en inglés. No crea
/// ventanas ni toca nada: no instala, no lanza, no lee la instalación.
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
        let mut casos: Vec<(&str, Modelo)> = vec![
            ("bienvenida", Modelo::new(Vista::Bienvenida, true)),
            ("actualizar", Modelo::new(Vista::Actualizar { de: "0.7.2".into() }, false)),
            ("mover", Modelo::new(Vista::Mover, true)),
            ("desinstalar", Modelo::new(Vista::Desinstalar, false)),
        ];
        let mut fallo = Modelo::new(Vista::Bienvenida, false);
        fallo.fase = Fase::Fallo(crate::i18n::tf("El archivo {} está en uso", &[&r"C:\Users\alex\AppData\Local\Programs\Glassbar\glassbar.exe"]));
        casos.push(("error", fallo));
        for paso in 0..3u8 {
            let v = Vista::Asistente { paso, instalar: true, arranque: true, eleccion: ELECCION_INICIAL };
            casos.push((["asistente1", "asistente2", "asistente3"][paso as usize], Modelo::new(v.clone(), opcion_inicial(&v))));
        }
        let mut done = Vec::new();
        let mut shots = Vec::new();
        for (name, m) in &casos {
            for light in [false, true] {
                popup::set_shot_light(Some(light));
                for s in [1.0f32, 1.5] {
                    let tema = if light { "claro" } else { "oscuro" };
                    let esc = if s == 1.0 { "1x" } else { "1.5x" };
                    let file = format!("{dir}\\{name}_{tema}_{esc}.png");
                    let tx = textos(m);
                    let d = disponer(&tx, &dw, &fxs);
                    let cache = RefCell::new(Caches::default());
                    let out = render(&dc, &rt, mon, d.h, s, light, |lrt| {
                        let p = Painter { rt: lrt, dw: &dw, cache: &cache, h: 100.0, s };
                        let mut ui = nueva_ui(p, lrt, &f, s, None, HashMap::new());
                        unsafe { lrt.FillRectangle(&rect(0.0, 0.0, W, d.h), &ui.brush(popup::tint())); }
                        popup::glass_edge(lrt, W, d.h, s);
                        pintar(&mut ui, m, &tx, &d, &fxs, 0.3, false);
                    });
                    let ok = out.as_ref().is_some_and(|(w, h, px)| save_png(&file, *w, *h, px).is_some());
                    done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
                    if let Some((w, h, px)) = out { shots.push(Shot { label: format!("{name} · {tema} · {esc}"), w, h, px }); }
                }
            }
        }
        popup::set_shot_light(None);
        let hoja = format!("{dir}\\hoja_instalador.png");
        let ok = sheet(&dc, &rt, &dw, &shots, 4, &hoja).is_some();
        done.push(format!("{hoja} {}", if ok { "ok" } else { "FALLO" }));
        log(&done.join("\n"));
        0
    }

    /// Pinta la ventana (`body` dibuja todo su interior desde (0, 0)) centrada en el monitor, sobre el fondo
    /// de pantalla de su sitio con el vidrio desenfocado y la sombra, y devuelve sus píxeles.
    fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, mon: fondo::R, ph: f32, s: f32, light: bool, body: impl FnOnce(&ID2D1RenderTarget)) -> Option<(u32, u32, Vec<u8>)> {
        let pw = W;
        let (cw, ch) = (pw + 2.0 * M, ph + 2.0 * M);
        let (wpx, hpx) = ((cw * s).round() as u32, (ch * s).round() as u32);
        let x = mon.0 + (mon.2 - wpx as i32) / 2;
        let y = mon.1 + ((mon.3 - hpx as i32) as f32 * 0.42) as i32;
        fondo::set_shot_window(Some(((x, y, wpx as i32, hpx as i32), mon)));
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
            let wall = fondo::under_rt(rt, s, None).map(|w| w.0);
            if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, cw, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            // Sombra de la ventana: difusa, algo más abajo que arriba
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
            // Velo del desenfoque de Windows (`popup::set_glass`, en AABBGGRR)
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
        fondo::set_shot_window(None);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acciones_segun_vista() {
        // Valores iniciales del interruptor: abrir al iniciar encendido al instalar; borrar ajustes, apagado
        assert!(opcion_inicial(&Vista::Bienvenida));
        assert!(!opcion_inicial(&Vista::Desinstalar));
        assert!(!opcion_inicial(&Vista::MasVieja { instalada: "1.0.0".into() }));
        // Textos: cada vista con su botón principal y, salvo al terminar, el secundario
        let mut m = Modelo::new(Vista::Actualizar { de: "0.1.0".into() }, false);
        let tx = textos(&m);
        assert!(tx.prim.contains(env!("CARGO_PKG_VERSION")));
        assert!(tx.sub.contains("0.1.0"));
        assert!(tx.opcion.is_none() && tx.sec.is_some());
        m.fase = Fase::Fallo("x".into());
        assert!(textos(&m).nota.contains('x'));
        let mut d = Modelo::new(Vista::Desinstalar, false);
        assert!(textos(&d).opcion.is_some());
        d.fase = Fase::Hecho;
        let t = textos(&d);
        assert!(t.sec.is_none() && t.opcion.is_none());
        assert!(textos(&Modelo::new(Vista::Bienvenida, true)).opcion.is_some());
    }

    #[test]
    fn asistente_por_pasos() {
        let v = |paso| Vista::Asistente { paso, instalar: false, arranque: true, eleccion: ELECCION_INICIAL };
        // Widgets y Dock salen marcados; ocultar la barra de Windows, no
        assert!(opcion_inicial(&v(0)) && opcion_inicial(&v(1)) && !opcion_inicial(&v(2)));
        // Sin Dock, el segundo paso es el último
        assert!(!ultimo_paso(0, true) && !ultimo_paso(1, true) && ultimo_paso(1, false) && ultimo_paso(2, false));
        let m = Modelo::new(v(1), false);
        let tx = textos(&m);
        assert!(tx.nota.contains('2') && tx.sec.is_some());
        assert_eq!(tx.prim, crate::i18n::t("Empezar"));
        assert_eq!(textos(&Modelo::new(v(1), true)).prim, crate::i18n::t("Siguiente"));
    }
}
