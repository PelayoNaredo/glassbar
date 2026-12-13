//! Efecto al minimizar hacia el icono del Dock, como en macOS: «Escala» (la ventana se encoge y viaja
//! hasta su icono) o «Genio» (se estrecha por abajo en curva hacia el icono y se cuela en él).
//!
//! La ventana es de otra app: no se puede animar. Lo que se anima es su imagen. Al empezar a minimizarse
//! (gancho `EVENT_SYSTEM_MINIMIZESTART`, solo puesto con el efecto elegido) se registra su miniatura de
//! DWM (`DwmRegisterThumbnail`: la compone el propio Windows, no se copia nada por la CPU, y sigue dando
//! la imagen de antes aunque ya esté minimizada) en una capa transparente, sin foco, que deja pasar el
//! ratón y va encima de todo. «Escala» es una miniatura cuyo destino se encoge; «Genio» son `STRIPS`
//! miniaturas de la misma ventana, cada una con su franja de la imagen (`rcSource`) en su sitio de la
//! malla deformada (`rcDestination`). Al acabar se sueltan las miniaturas y se esconde la capa: sin
//! animación, cero coste (ni temporizadores ni fotogramas; el gancho solo despierta al minimizar).
//!
//! Va al latido del Dock (`frames`), con su paso de tiempo (ya estirado por la velocidad de las
//! animaciones, `card::paso`); con «Sin animaciones» o «Reducir movimiento» no se hace nada.
//!
//! La animación de minimizar de Windows NO se toca: quitarla para una sola ventana de otra app no se
//! puede (los atributos de DWM de una ventana solo los cambia su proceso) y quitarla para todas
//! (`SPI_SETANIMATION`) sería cambiar un ajuste del sistema. Si está puesta, las dos se ven a la vez.
//!
//! La geometría (franjas de origen y destino para un progreso dado) es pura y tiene pruebas.
//! `MACBAR_GENIESHOT=<carpeta>` (ver `shot`) pinta fotogramas con una ventana de demostración.

use super::*;
use model::{Edge, MinFx};
use std::cell::Cell;

/// Duración (s, a velocidad normal) de cada efecto.
const DUR_SCALE: f32 = 0.32;
const DUR_GENIE: f32 = 0.38;
/// Franjas de la malla del genio (una miniatura de DWM por franja) para una ventana corriente.
#[cfg(test)]
const STRIPS: usize = 36;

/// Franjas del genio para una ventana de `extent` píxeles en la dirección del Dock: unas 8 px cada una
/// al empezar (con menos se ven escalones en la curva), entre 24 y 80 miniaturas.
pub(super) fn strip_count(extent: f32) -> usize { ((extent / 8.0).round().max(0.0) as usize).clamp(24, 80) }

/// Una franja: qué trozo de la imagen (0..1, izquierda, arriba, derecha, abajo) va a qué rectángulo de
/// la pantalla (píxeles, en coma flotante).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Strip { pub src: [f32; 4], pub dst: [f32; 4] }

fn lerp(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }
fn clamp01(x: f32) -> f32 { x.clamp(0.0, 1.0) }
fn smooth(x: f32) -> f32 { let x = clamp01(x); x * x * (3.0 - 2.0 * x) }
fn ease_in_out(x: f32) -> f32 { let x = clamp01(x); if x < 0.5 { 4.0 * x * x * x } else { 1.0 - (-2.0 * x + 2.0).powi(3) / 2.0 } }

pub(super) fn duration(fx: MinFx) -> f32 { if fx == MinFx::Genie { DUR_GENIE } else { DUR_SCALE } }

/// Opacidad de la imagen: entera casi todo el camino y se funde con el icono al final.
pub(super) fn alpha(t: f32) -> f32 { 1.0 - smooth((t - 0.72) / 0.28) }

// Todo se calcula como si el Dock estuviera abajo: u a lo largo del Dock y v hacia él. A un lado se gira
// (derecha: u = y, v = x; izquierda: u = y, v = -x).
fn to_axis(e: Edge, r: [f32; 4]) -> [f32; 4] {
    match e { Edge::Bottom => r, Edge::Right => [r[1], r[0], r[3], r[2]], Edge::Left => [r[1], -r[2], r[3], -r[0]] }
}
fn from_axis(e: Edge, a: [f32; 4]) -> [f32; 4] {
    match e { Edge::Bottom => a, Edge::Right => [a[1], a[0], a[3], a[2]], Edge::Left => [-a[3], a[0], -a[1], a[2]] }
}
/// Trozo de la imagen (0..1) entre `s0` y `s1` a lo largo de v (0: el lado lejos del Dock).
fn src_of(e: Edge, s0: f32, s1: f32) -> [f32; 4] {
    match e { Edge::Bottom => [0.0, s0, 1.0, s1], Edge::Right => [s0, 0.0, s1, 1.0], Edge::Left => [1.0 - s1, 0.0, 1.0 - s0, 1.0] }
}

/// Las franjas del fotograma `t` (0..1) de la ventana `win` yendo al icono `icon` (pantalla, píxeles).
/// Escala: una sola. Genio: `n`; si el icono no queda más allá del borde de arriba de la ventana (una
/// ventana encima del Dock escondido, por ejemplo), cae en la escala.
pub(super) fn strips(fx: MinFx, edge: Edge, win: [f32; 4], icon: [f32; 4], t: f32, n: usize) -> Vec<Strip> {
    let t = clamp01(t);
    let (w, ic) = (to_axis(edge, win), to_axis(edge, icon));
    if fx == MinFx::Genie && n > 0 && ic[1] > w[1] + 1.0 {
        // 1) Los lados se curvan hacia el icono (de la parte de arriba de la ventana al borde de arriba del
        //    icono: más allá, ya del ancho del icono); 2) el borde de abajo baja al icono enseguida y el de
        //    arriba lo sigue después, con la imagen repartida a lo largo de la curva.
        let a = smooth(t / 0.45);
        let vb = lerp(w[3], ic[3], ease_in_out(t / 0.6));
        let vt = lerp(w[1], ic[1], ease_in_out((t - 0.2) / 0.8));
        let span = ic[1] - w[1];
        let side = |v: f32| { let f = smooth((v - w[1]) / span) * a; (lerp(w[0], ic[0], f), lerp(w[2], ic[2], f)) };
        return (0..n).map(|k| {
            let (s0, s1) = (k as f32 / n as f32, (k + 1) as f32 / n as f32);
            let (y0, y1) = (lerp(vt, vb, s0), lerp(vt, vb, s1));
            let (l, r) = side((y0 + y1) / 2.0);
            Strip { src: src_of(edge, s0, s1), dst: from_axis(edge, [l, y0, r, y1]) }
        }).collect();
    }
    let e = ease_in_out(t);
    let d = [lerp(w[0], ic[0], e), lerp(w[1], ic[1], e), lerp(w[2], ic[2], e), lerp(w[3], ic[3], e)];
    vec![Strip { src: [0.0, 0.0, 1.0, 1.0], dst: from_axis(edge, d) }]
}

/// Una franja en píxeles enteros: destino relativo a `origin` (la esquina de la capa) y origen en los
/// píxeles de la imagen (`size`). Los bordes se redondean igual en las dos franjas que los comparten:
/// sin rendijas ni solapes entre ellas. None si no ocupa nada.
pub(super) fn to_px(s: &Strip, origin: (i32, i32), size: (i32, i32)) -> Option<(RECT, RECT)> {
    let r = |v: f32| v.round() as i32;
    let d = RECT { left: r(s.dst[0]) - origin.0, top: r(s.dst[1]) - origin.1, right: r(s.dst[2]) - origin.0, bottom: r(s.dst[3]) - origin.1 };
    let (w, h) = (size.0 as f32, size.1 as f32);
    let src = RECT { left: r(s.src[0] * w), top: r(s.src[1] * h), right: r(s.src[2] * w), bottom: r(s.src[3] * h) };
    (d.right > d.left && d.bottom > d.top && src.right > src.left && src.bottom > src.top).then_some((d, src))
}

/// Dónde estaba la ventana antes de minimizarse (pantalla, píxeles). `normal`: su `rcNormalPosition`
/// (en coordenadas del área de trabajo), `mon` y `work`: el monitor y su área de trabajo, `max`: se
/// minimizó maximizada, `size`: el tamaño de su imagen de DWM. Maximizada ocupa el área de trabajo más
/// sus bordes invisibles; si el tamaño no cuadra con `normal` (encajada a media pantalla, por ejemplo), se
/// centra en ella con el tamaño de la imagen, dentro del monitor.
pub(super) fn restored_rect(normal: RECT, mon: RECT, work: RECT, max: bool, size: (i32, i32)) -> RECT {
    if max {
        let bx = ((size.0 - (work.right - work.left)) / 2).clamp(0, 32);
        let by = ((size.1 - (work.bottom - work.top)) / 2).clamp(0, 32);
        return RECT { left: work.left - bx, top: work.top - by, right: work.right + bx, bottom: work.bottom + by };
    }
    let (dx, dy) = (work.left - mon.left, work.top - mon.top);
    let r = RECT { left: normal.left + dx, top: normal.top + dy, right: normal.right + dx, bottom: normal.bottom + dy };
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if (w - size.0).abs() <= 4 && (h - size.1).abs() <= 4 { return r; }
    let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let left = (cx - size.0 / 2).clamp(mon.left, (mon.right - size.0).max(mon.left));
    let top = (cy - size.1 / 2).clamp(mon.top, (mon.bottom - size.1).max(mon.top));
    RECT { left, top, right: left + size.0, bottom: top + size.1 }
}

// ---------------------------------------------------------------- en pantalla
struct Run { src: isize, thumbs: Vec<isize>, size: (i32, i32), origin: (i32, i32), win: [f32; 4], icon: [f32; 4], edge: Edge, fx: MinFx, t: f32 }

thread_local! {
    static HOOK: Cell<isize> = const { Cell::new(0) };
    static LAYER: Cell<isize> = const { Cell::new(0) };
    static RUN: RefCell<Option<Run>> = const { RefCell::new(None) };
}

/// Pone o quita el gancho de «empieza a minimizarse» (solo con el efecto elegido y el Dock abierto).
pub(super) fn sync_hook(on: bool) {
    let cur = HOOK.with(|h| h.get());
    unsafe {
        if on && cur == 0 {
            let h = SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZESTART, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            HOOK.with(|c| c.set(h.0 as isize));
        } else if !on && cur != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(cur as _));
            HOOK.with(|c| c.set(0));
            finish();
        }
    }
}

/// Al cerrar el Dock: fuera el gancho, la animación y la capa.
pub(super) fn stop() {
    sync_hook(false);
    finish();
    let l = LAYER.with(|c| c.replace(0));
    if l != 0 { unsafe { let _ = DestroyWindow(HWND(l as _)); } }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, id_child: i32, _: u32, _: u32) {
    if event != EVENT_SYSTEM_MINIMIZESTART || id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() { return; }
    super::minimizing(hwnd.0 as isize);
}

/// La capa donde se ven las miniaturas (se crea la primera vez y se guarda escondida).
fn layer(owner: HWND) -> Option<HWND> {
    let l = LAYER.with(|c| c.get());
    if l != 0 && unsafe { IsWindow(Some(HWND(l as _))).as_bool() } { return Some(HWND(l as _)); }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("GlassbarDockGenie");
        let wc = WNDCLASSW { lpfnWndProc: Some(layer_proc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        // Transparente a los clics (capa + WS_EX_TRANSPARENT), sin superficie propia (solo las miniaturas)
        // y propiedad del Dock, así va encima de él
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class, w!("Glassbar genie"), WS_POPUP, 0, 0, 1, 1, Some(owner), None, Some(hinst.into()), None).ok()?;
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        LAYER.with(|c| c.set(h.0 as isize));
        Some(h)
    }
}

unsafe extern "system" fn layer_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_ERASEBKGND => LRESULT(1),
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

/// Empieza la animación de la ventana `src` hacia el icono `icon` (pantalla, píxeles).
pub(super) fn start(src: isize, icon: RECT, edge: Edge, fx: MinFx, owner: HWND) {
    if fx == MinFx::None || crate::deskv3::reduced() { return; }
    finish();
    let s = HWND(src as _);
    unsafe {
        if !IsWindow(Some(s)).as_bool() { return; }
        let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        if GetWindowPlacement(s, &mut wp).is_err() { return; }
        let Some(l) = layer(owner) else { return };
        let hide = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: false.into(), ..Default::default() };
        let Ok(first) = DwmRegisterThumbnail(l, s) else { return };
        let _ = DwmUpdateThumbnailProperties(first, &hide);
        let mut thumbs = vec![first];
        // Windows no da su imagen (solo la barra de título de la minimizada): sin efecto
        let size = DwmQueryThumbnailSourceSize(first).ok().map(|z| (z.cx, z.cy)).unwrap_or((0, 0));
        let extent = if edge == Edge::Bottom { size.1 } else { size.0 } as f32;
        let n = if fx == MinFx::Genie { strip_count(extent) } else { 1 };
        while thumbs.len() < n {
            let Ok(id) = DwmRegisterThumbnail(l, s) else { break };
            let _ = DwmUpdateThumbnailProperties(id, &hide);
            thumbs.push(id);
        }
        if thumbs.len() < n || size.0 < 64 || size.1 < 48 {
            for id in thumbs { let _ = DwmUnregisterThumbnail(id); }
            return;
        }
        let hm = MonitorFromRect(&wp.rcNormalPosition, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let max = wp.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0;
        let r = restored_rect(wp.rcNormalPosition, mi.rcMonitor, mi.rcWork, max, size);
        // La capa cubre la ventana y el icono (dentro del escritorio virtual)
        let (vx, vy, vw, vh) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        let bx = RECT { left: (r.left.min(icon.left) - 2).max(vx), top: (r.top.min(icon.top) - 2).max(vy), right: (r.right.max(icon.right) + 2).min(vx + vw), bottom: (r.bottom.max(icon.bottom) + 2).min(vy + vh) };
        if bx.right <= bx.left || bx.bottom <= bx.top { for id in thumbs { let _ = DwmUnregisterThumbnail(id); } return; }
        let f = |r: RECT| [r.left as f32, r.top as f32, r.right as f32, r.bottom as f32];
        let run = Run { src, thumbs, size, origin: (bx.left, bx.top), win: f(r), icon: f(icon), edge, fx, t: 0.0 };
        let _ = SetWindowPos(l, Some(HWND_TOPMOST), bx.left, bx.top, bx.right - bx.left, bx.bottom - bx.top, SWP_NOACTIVATE);
        // (el primer fotograma, colocado antes de enseñar la capa: no sale nada en 0,0)
        apply(&run);
        RUN.with(|c| *c.borrow_mut() = Some(run));
        let _ = SetWindowPos(l, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    frames::wake(owner);
}

/// Coloca las miniaturas en el fotograma de `run.t`.
fn apply(run: &Run) {
    let st = strips(run.fx, run.edge, run.win, run.icon, run.t, run.thumbs.len());
    let op = (alpha(run.t) * 255.0).round().clamp(0.0, 255.0) as u8;
    for (k, &id) in run.thumbs.iter().enumerate() {
        let px = st.get(k).and_then(|s| to_px(s, run.origin, run.size));
        let mut pr = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: px.is_some().into(), ..Default::default() };
        if let Some((d, s)) = px {
            pr.dwFlags |= DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY;
            pr.rcDestination = d;
            pr.rcSource = s;
            pr.opacity = op;
            pr.fSourceClientAreaOnly = false.into();
        }
        unsafe { let _ = DwmUpdateThumbnailProperties(id, &pr); }
    }
}

/// Un fotograma (con el paso de tiempo del Dock). true mientras siga.
pub(super) fn frame(dt: f32) -> bool {
    let going = RUN.with(|c| {
        let mut g = c.borrow_mut();
        let Some(run) = g.as_mut() else { return None };
        run.t += dt / duration(run.fx);
        let alive = unsafe { IsWindow(Some(HWND(run.src as _))).as_bool() };
        if run.t >= 1.0 || !alive || crate::deskv3::reduced() { return Some(false); }
        apply(run);
        Some(true)
    });
    match going {
        Some(true) => true,
        Some(false) => { finish(); false }
        None => false,
    }
}

/// Acaba la animación: fuera las miniaturas y la capa escondida.
fn finish() {
    let Some(run) = RUN.with(|c| c.borrow_mut().take()) else { return };
    unsafe {
        for id in run.thumbs { let _ = DwmUnregisterThumbnail(id); }
        let l = LAYER.with(|c| c.get());
        if l != 0 { let _ = ShowWindow(HWND(l as _), SW_HIDE); }
    }
}

// ---------------------------------------------------------------- capturas
/// `MACBAR_GENIESHOT=<carpeta>`: pinta fuera de pantalla (sin ventanas ni ganchos) la animación con una
/// ventana de demostración dibujada aquí, en t = 0, 0,25, 0,5, 0,75 y 1, con las mismas franjas que en
/// pantalla (y redondeadas igual): `<efecto>_<borde>_t<NN>.png` y una hoja con todas (`hoja_genio.png`).
pub(crate) mod shot {
    use super::*;
    use crate::desk::shot::{bitmap, device, read_back, save_png};
    use windows::core::Interface;

    const W: f32 = 960.0;
    const H: f32 = 600.0;
    const TS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];
    /// Escala de cada fotograma en la hoja
    const K: f32 = 0.34;

    fn log(dir: &str, s: &str) { let _ = std::fs::write(format!("{dir}\\genieshot.txt"), format!("{s}\n")); }

    /// La escena de cada borde: ventana y el icono de destino (con el resto del Dock alrededor).
    fn scene(e: Edge) -> ([f32; 4], [f32; 4], [f32; 4]) {
        let icon = 48.0;
        match e {
            Edge::Bottom => {
                let slab = [W / 2.0 - 260.0, H - 6.0 - 64.0, W / 2.0 + 260.0, H - 6.0];
                let ix = slab[0] + 12.0 + 6.0 * 56.0;
                ([150.0, 60.0, 630.0, 400.0], [ix, slab[3] - 8.0 - icon, ix + icon, slab[3] - 8.0], slab)
            }
            Edge::Left => {
                let slab = [6.0, H / 2.0 - 230.0, 6.0 + 64.0, H / 2.0 + 230.0];
                let iy = slab[1] + 12.0 + 5.0 * 56.0;
                ([360.0, 70.0, 840.0, 410.0], [slab[0] + 8.0, iy, slab[0] + 8.0 + icon, iy + icon], slab)
            }
            Edge::Right => {
                let slab = [W - 6.0 - 64.0, H / 2.0 - 230.0, W - 6.0, H / 2.0 + 230.0];
                let iy = slab[1] + 12.0 + 2.0 * 56.0;
                ([120.0, 150.0, 600.0, 490.0], [slab[2] - 8.0 - icon, iy, slab[2] - 8.0, iy + icon], slab)
            }
        }
    }

    fn brush(rt: &ID2D1RenderTarget, c: D2D1_COLOR_F) -> Option<ID2D1SolidColorBrush> { unsafe { rt.CreateSolidColorBrush(&c, None).ok() } }

    /// La ventana de demostración (480 × 340): barra de título, barra lateral, una cuadrícula y bloques de
    /// colores, para que se vea bien cómo se deforma.
    fn demo_window(dc: &ID2D1DeviceContext) -> Option<ID2D1Bitmap1> {
        let (w, h) = (480u32, 340u32);
        let bmp = bitmap(dc, w, h, 96.0, D2D1_BITMAP_OPTIONS_TARGET)?;
        let rt: ID2D1RenderTarget = dc.cast().ok()?;
        unsafe {
            dc.SetTarget(&bmp);
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let (fw, fh) = (w as f32, h as f32);
            rt.FillRoundedRectangle(&rrect(rect(0.0, 0.0, fw, fh), 8.0), &brush(&rt, rgba(0.97, 0.97, 0.98, 1.0))?);
            rt.FillRectangle(&rect(0.0, 0.0, fw, 32.0), &brush(&rt, rgba(0.88, 0.89, 0.92, 1.0))?);
            let dot = brush(&rt, rgba(0.35, 0.37, 0.42, 1.0))?;
            for (k, x) in [fw - 90.0, fw - 58.0, fw - 26.0].iter().enumerate() {
                let r = if k == 2 { rect(x - 7.0, 9.0, x + 7.0, 23.0) } else { rect(x - 6.0, 15.0, x + 6.0, 17.0) };
                rt.FillRectangle(&r, &dot);
            }
            rt.FillRectangle(&rect(14.0, 12.0, 110.0, 20.0), &dot);
            rt.FillRectangle(&rect(0.0, 32.0, 110.0, fh), &brush(&rt, rgba(0.92, 0.93, 0.95, 1.0))?);
            let acc = brush(&rt, rgba(0.16, 0.47, 0.96, 1.0))?;
            for i in 0..7 { rt.FillRoundedRectangle(&rrect(rect(12.0, 48.0 + i as f32 * 30.0, if i == 1 { 98.0 } else { 80.0 }, 62.0 + i as f32 * 30.0), 3.0), if i == 1 { &acc } else { &dot }); }
            // Cuadrícula (se ve cómo se curvan las líneas)
            let line = brush(&rt, rgba(0.70, 0.72, 0.78, 1.0))?;
            let mut x = 130.0;
            while x < fw - 10.0 { rt.DrawLine(Vector2 { X: x, Y: 48.0 }, Vector2 { X: x, Y: fh - 14.0 }, &line, 1.0, None); x += 28.0; }
            let mut y = 48.0;
            while y < fh - 10.0 { rt.DrawLine(Vector2 { X: 130.0, Y: y }, Vector2 { X: fw - 14.0, Y: y }, &line, 1.0, None); y += 28.0; }
            let cols = [rgba(0.96, 0.36, 0.33, 1.0), rgba(0.99, 0.74, 0.18, 1.0), rgba(0.30, 0.78, 0.42, 1.0), rgba(0.55, 0.38, 0.92, 1.0)];
            for (i, c) in cols.iter().enumerate() {
                let x0 = 150.0 + i as f32 * 78.0;
                rt.FillRoundedRectangle(&rrect(rect(x0, 70.0 + (i % 2) as f32 * 120.0, x0 + 64.0, 170.0 + (i % 2) as f32 * 120.0), 8.0), &brush(&rt, *c)?);
            }
            let ok = rt.EndDraw(None, None).is_ok();
            dc.SetTarget(None);
            ok.then_some(bmp)
        }
    }

    /// Un fotograma: fondo, Dock con el icono de destino resaltado, el contorno de dónde estaba la ventana
    /// y la ventana (por franjas) en el instante `t`.
    fn draw(rt: &ID2D1RenderTarget, win_bmp: &ID2D1Bitmap1, fx: MinFx, e: Edge, t: f32) -> Option<()> {
        let (win, icon, slab) = scene(e);
        unsafe {
            let bg0 = brush(rt, rgba(0.10, 0.16, 0.32, 1.0))?;
            rt.FillRectangle(&rect(0.0, 0.0, W, H), &bg0);
            let bg1 = brush(rt, rgba(0.36, 0.20, 0.46, 0.55))?;
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: W * 0.75, Y: H * 0.2 }, radiusX: 420.0, radiusY: 300.0 }, &bg1);
            // El Dock: placa de cristal con iconos de colores y el de destino en naranja
            rt.FillRoundedRectangle(&rrect(rect(slab[0], slab[1], slab[2], slab[3]), 18.0), &brush(rt, rgba(1.0, 1.0, 1.0, 0.16))?);
            rt.DrawRoundedRectangle(&rrect(rect(slab[0] + 0.5, slab[1] + 0.5, slab[2] - 0.5, slab[3] - 0.5), 17.5), &brush(rt, rgba(1.0, 1.0, 1.0, 0.30))?, 1.0, None);
            let along = if e == Edge::Bottom { slab[2] - slab[0] } else { slab[3] - slab[1] };
            let n = ((along - 24.0 + 8.0) / 56.0) as usize;
            let grey = brush(rt, rgba(0.80, 0.84, 0.92, 0.85))?;
            for k in 0..n {
                let p = 12.0 + k as f32 * 56.0;
                let r = match e { Edge::Bottom => rect(slab[0] + p, icon[1], slab[0] + p + 48.0, icon[3]), _ => rect(icon[0], slab[1] + p, icon[2], slab[1] + p + 48.0) };
                if (r.left - icon[0]).abs() < 0.5 && (r.top - icon[1]).abs() < 0.5 { continue; }
                rt.FillRoundedRectangle(&rrect(r, 11.0), &grey);
            }
            rt.FillRoundedRectangle(&rrect(rect(icon[0], icon[1], icon[2], icon[3]), 11.0), &brush(rt, rgba(1.0, 0.58, 0.16, 1.0))?);
            // Dónde estaba la ventana (para comparar)
            rt.DrawRectangle(&rect(win[0] + 0.5, win[1] + 0.5, win[2] - 0.5, win[3] - 0.5), &brush(rt, rgba(1.0, 1.0, 1.0, 0.28))?, 1.0, None);
            let size = { let s = win_bmp.GetPixelSize(); (s.width as i32, s.height as i32) };
            let a = alpha(t);
            let extent = if e == Edge::Bottom { win[3] - win[1] } else { win[2] - win[0] };
            for s in strips(fx, e, win, icon, t, strip_count(extent)) {
                let Some((d, sr)) = to_px(&s, (0, 0), size) else { continue };
                let f = |r: RECT| rect(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
                rt.DrawBitmap(win_bmp, Some(&f(d)), a, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&f(sr)));
            }
        }
        Some(())
    }

    pub fn run(dir: &str) -> i32 {
        let _ = std::fs::create_dir_all(dir);
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let Some((dc, _dev)) = device() else { log(dir, "sin dispositivo de Direct2D"); return 2 };
        let rt: ID2D1RenderTarget = dc.cast().unwrap();
        let Some(win_bmp) = demo_window(&dc) else { log(dir, "no se pudo pintar la ventana de demostración"); return 3 };
        let combos = [(MinFx::Genie, Edge::Bottom), (MinFx::Scale, Edge::Bottom), (MinFx::Genie, Edge::Left), (MinFx::Genie, Edge::Right)];
        let (sw, sh) = ((W * K).round() as u32 * TS.len() as u32 + 8 * (TS.len() as u32 + 1), ((H * K).round() as u32 + 8) * combos.len() as u32 + 8);
        let Some(sheet) = bitmap(&dc, sw, sh, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return 4 };
        let Some(frame) = bitmap(&dc, W as u32, H as u32, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return 4 };
        let mut out = Vec::new();
        let mut cells: Vec<Vec<u8>> = Vec::new();
        for (fx, e) in combos {
            for t in TS {
                unsafe {
                    dc.SetTarget(&frame);
                    rt.BeginDraw();
                    rt.SetTransform(&popup::IDENTITY);
                    rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
                    let ok = draw(&rt, &win_bmp, fx, e, t).is_some();
                    if rt.EndDraw(None, None).is_err() || !ok { log(dir, "falló un fotograma"); return 5; }
                    dc.SetTarget(None);
                }
                let Some(px) = read_back(&dc, &frame, W as u32, H as u32) else { return 6 };
                let file = format!("{dir}\\{}_{}_t{:02}.png", fx.key(), e.key(), (t * 100.0).round() as u32);
                if save_png(&file, W as u32, H as u32, &px).is_none() { log(dir, &format!("no se pudo guardar {file}")); return 7; }
                out.push(file);
                cells.push(px);
            }
        }
        // La hoja: una fila por efecto y borde, con los cinco instantes
        unsafe {
            dc.SetTarget(&sheet);
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.08, 0.08, 0.09, 1.0)));
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let (cw, ch) = ((W * K).round(), (H * K).round());
            for (i, px) in cells.iter().enumerate() {
                let (row, col) = ((i / TS.len()) as f32, (i % TS.len()) as f32);
                let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: W as u32, height: H as u32 }, Some(px.as_ptr() as _), W as u32 * 4, &bp) else { continue };
                let (x, y) = (8.0 + col * (cw + 8.0), 8.0 + row * (ch + 8.0));
                rt.DrawBitmap(&b, Some(&rect(x, y, x + cw, y + ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            let _ = rt.EndDraw(None, None);
            dc.SetTarget(None);
        }
        if let Some(px) = read_back(&dc, &sheet, sw, sh) { if save_png(&format!("{dir}\\hoja_genio.png"), sw, sh, &px).is_some() { out.push(format!("{dir}\\hoja_genio.png")); } }
        log(dir, &out.join("\n"));
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: [f32; 4] = [200.0, 100.0, 800.0, 500.0];
    const ICON: [f32; 4] = [900.0, 1000.0, 948.0, 1048.0];
    const EPS: f32 = 1e-3;

    fn near(a: f32, b: f32, e: f32) -> bool { (a - b).abs() <= e }
    fn inside(r: [f32; 4], o: [f32; 4], e: f32) -> bool { r[0] >= o[0] - e && r[1] >= o[1] - e && r[2] <= o[2] + e && r[3] <= o[3] + e }
    fn area(v: &[Strip]) -> f32 { v.iter().map(|s| (s.dst[2] - s.dst[0]) * (s.dst[3] - s.dst[1])).sum() }

    /// El icono de cada borde, más allá de la ventana en la dirección del Dock.
    fn icon_for(e: Edge) -> [f32; 4] {
        match e { Edge::Bottom => ICON, Edge::Left => [10.0, 300.0, 58.0, 348.0], Edge::Right => [1500.0, 300.0, 1548.0, 348.0] }
    }

    #[test]
    fn genio_empieza_en_la_ventana_y_acaba_en_el_icono() {
        for e in Edge::ALL {
            let ic = icon_for(e);
            let v0 = strips(MinFx::Genie, e, WIN, ic, 0.0, STRIPS);
            assert_eq!(v0.len(), STRIPS);
            // Al principio, la ventana entera y en su sitio (cada franja con todo el ancho)
            let bb = v0.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, s| [a[0].min(s.dst[0]), a[1].min(s.dst[1]), a[2].max(s.dst[2]), a[3].max(s.dst[3])]);
            for k in 0..4 { assert!(near(bb[k], WIN[k], EPS), "{e:?} {bb:?}"); }
            assert!(near(area(&v0), (WIN[2] - WIN[0]) * (WIN[3] - WIN[1]), 1.0));
            // Al final, todo dentro del icono
            for s in strips(MinFx::Genie, e, WIN, ic, 1.0, STRIPS) { assert!(inside(s.dst, ic, 0.01), "{e:?} {:?}", s.dst); }
            // Por el camino, dentro de lo que abarcan la ventana y el icono; al principio se estira un poco
            // (el borde de abajo baja mientras se estrecha) y desde la mitad no deja de encoger
            let hull = [WIN[0].min(ic[0]), WIN[1].min(ic[1]), WIN[2].max(ic[2]), WIN[3].max(ic[3])];
            let a0 = area(&v0);
            let mut last = f32::MAX;
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                let v = strips(MinFx::Genie, e, WIN, ic, t, STRIPS);
                for s in &v { assert!(inside(s.dst, hull, 0.01)); assert!(s.dst[2] >= s.dst[0] && s.dst[3] >= s.dst[1]); }
                let a = area(&v);
                assert!(a <= a0 * 1.6, "{e:?} t={t} área {a} > {a0}");
                if t >= 0.5 { assert!(a <= last + 1.0, "{e:?} t={t} área {a} > {last}"); }
                last = a;
            }
        }
    }

    #[test]
    fn franjas_seguidas_y_toda_la_imagen() {
        for e in Edge::ALL {
            for t in [0.1, 0.25, 0.5, 0.75, 0.9] {
                let v = strips(MinFx::Genie, e, WIN, icon_for(e), t, STRIPS);
                // Una tras otra sin huecos (en el sentido hacia el Dock) y el origen repartido de 0 a 1
                for k in 1..v.len() {
                    let (a, b) = (to_axis(e, v[k - 1].dst), to_axis(e, v[k].dst));
                    assert!(near(a[3], b[1], EPS), "{e:?} t={t} k={k}");
                }
                let along = |s: &Strip| match e { Edge::Bottom => (s.src[1], s.src[3]), Edge::Right => (s.src[0], s.src[2]), Edge::Left => (1.0 - s.src[2], 1.0 - s.src[0]) };
                assert!(near(along(&v[0]).0, 0.0, EPS) && near(along(v.last().unwrap()).1, 1.0, EPS));
                for k in 1..v.len() { assert!(near(along(&v[k - 1]).1, along(&v[k]).0, EPS)); }
                // La franja lejos del Dock es la del lado de la imagen lejos de él
                match e {
                    Edge::Bottom => assert!(near(v[0].src[1], 0.0, EPS)),
                    Edge::Right => assert!(near(v[0].src[0], 0.0, EPS)),
                    Edge::Left => assert!(near(v[0].src[2], 1.0, EPS)),
                }
            }
        }
    }

    #[test]
    fn genio_se_estrecha_hacia_el_icono() {
        // A medio camino: la parte de abajo más estrecha que la de arriba y desplazada hacia el icono
        let v = strips(MinFx::Genie, Edge::Bottom, WIN, ICON, 0.4, STRIPS);
        let (top, bot) = (v[0].dst, v.last().unwrap().dst);
        assert!(bot[2] - bot[0] < (top[2] - top[0]) * 0.6, "{top:?} {bot:?}");
        assert!((bot[0] + bot[2]) / 2.0 > (top[0] + top[2]) / 2.0);
        // Los anchos no crecen de arriba abajo
        for k in 1..v.len() { assert!(v[k].dst[2] - v[k].dst[0] <= v[k - 1].dst[2] - v[k - 1].dst[0] + EPS); }
        // Con el Dock a la izquierda, la columna más cercana al Dock (la última) es la más estrecha (alto)
        let l = strips(MinFx::Genie, Edge::Left, WIN, icon_for(Edge::Left), 0.4, STRIPS);
        let (far, close) = (l[0].dst, l.last().unwrap().dst);
        assert!(close[3] - close[1] < far[3] - far[1]);
        assert!(close[0] < far[0]);
    }

    #[test]
    fn escala_va_en_linea_recta() {
        let v0 = strips(MinFx::Scale, Edge::Bottom, WIN, ICON, 0.0, STRIPS);
        assert_eq!(v0.len(), 1);
        assert_eq!(v0[0].dst, WIN);
        assert_eq!(v0[0].src, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(strips(MinFx::Scale, Edge::Bottom, WIN, ICON, 1.0, STRIPS)[0].dst, ICON);
        let m = strips(MinFx::Scale, Edge::Bottom, WIN, ICON, 0.5, STRIPS)[0].dst;
        for k in 0..4 { assert!(near(m[k], (WIN[k] + ICON[k]) / 2.0, EPS)); }
        let mut last = f32::MAX;
        for i in 0..=10 { let a = area(&strips(MinFx::Scale, Edge::Right, WIN, icon_for(Edge::Right), i as f32 / 10.0, 1)); assert!(a <= last + EPS); last = a; }
        // Genio con el icono por encima de la ventana (encima del Dock escondido): cae en la escala
        let up = [400.0, 50.0, 448.0, 98.0];
        assert_eq!(strips(MinFx::Genie, Edge::Bottom, WIN, up, 0.3, STRIPS).len(), 1);
    }

    #[test]
    fn opacidad_y_duracion() {
        assert!(near(alpha(0.0), 1.0, EPS) && near(alpha(0.7), 1.0, EPS) && near(alpha(1.0), 0.0, EPS));
        let mut last = 1.0;
        for i in 0..=50 { let a = alpha(i as f32 / 50.0); assert!(a <= last + EPS); last = a; }
        for fx in [MinFx::Scale, MinFx::Genie] { let d = duration(fx); assert!((0.3..=0.4).contains(&d)); }
        // Franjas de unos 8 px, sin pasarse de miniaturas
        assert_eq!(strip_count(340.0), 43);
        assert_eq!(strip_count(60.0), 24);
        assert_eq!(strip_count(2160.0), 80);
    }

    #[test]
    fn pixeles_enteros_sin_rendijas() {
        let v = strips(MinFx::Genie, Edge::Bottom, WIN, ICON, 0.5, STRIPS);
        let px: Vec<(RECT, RECT)> = v.iter().filter_map(|s| to_px(s, (100, 50), (600, 400))).collect();
        assert!(!px.is_empty());
        for k in 1..px.len() {
            assert_eq!(px[k - 1].0.bottom, px[k].0.top);
            assert_eq!(px[k - 1].1.bottom, px[k].1.top);
        }
        // Relativo a la capa y en los píxeles de la imagen
        let s = Strip { src: [0.0, 0.0, 1.0, 0.5], dst: [110.4, 60.6, 300.5, 80.4] };
        let (d, sr) = to_px(&s, (100, 50), (600, 400)).unwrap();
        assert_eq!((d.left, d.top, d.right, d.bottom), (10, 11, 201, 30));
        assert_eq!((sr.left, sr.top, sr.right, sr.bottom), (0, 0, 600, 200));
        // Una franja que no ocupa nada no se pinta
        assert!(to_px(&Strip { src: [0.0, 0.0, 1.0, 0.1], dst: [10.0, 10.2, 50.0, 10.4] }, (0, 0), (600, 400)).is_none());
    }

    #[test]
    fn donde_estaba_la_ventana() {
        let mon = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        // La barra de Glassbar arriba (32 px): las coordenadas del área de trabajo empiezan debajo
        let work = RECT { left: 0, top: 32, right: 1920, bottom: 1000 };
        let normal = RECT { left: 100, top: 50, right: 900, bottom: 650 };
        let r = restored_rect(normal, mon, work, false, (800, 600));
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 82, 900, 682));
        // Maximizada: el área de trabajo con los bordes invisibles que asoman fuera
        let r = restored_rect(normal, mon, work, true, (1936, 984));
        assert_eq!((r.left, r.top, r.right, r.bottom), (-8, 24, 1928, 1008));
        // Encajada (la imagen no mide lo de `normal`): centrada en ella, con el tamaño de la imagen, en el monitor
        let r = restored_rect(normal, mon, work, false, (960, 1000));
        assert_eq!((r.right - r.left, r.bottom - r.top), (960, 1000));
        assert!(r.left >= mon.left && r.top >= mon.top && r.right <= mon.right && r.bottom <= mon.bottom);
    }
}
