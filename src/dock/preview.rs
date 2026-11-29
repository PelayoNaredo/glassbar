//! Vista previa de las ventanas de una app, como en la barra de tareas de Windows pero con el cristal
//! del Dock: al dejar el ratón un momento sobre el icono de una app abierta sale encima una tarjeta de
//! Liquid Glass con una miniatura EN VIVO de cada ventana (las compone el propio Windows con
//! `DwmRegisterThumbnail`: no se copia nada por la CPU) y su título. Clic en una miniatura: esa ventana
//! al frente (restaurada si estaba minimizada); la × que sale al pasar por encima (o el clic central) la
//! cierra. Al pasar a otro icono la tarjeta se va hacia él con un muelle sin cerrarse; al salir, se
//! desvanece. Si Windows no da imagen de una ventana (minimizada sin captura), su icono y «Minimizada».
//!
//! La ventana es propiedad de la del Dock (siempre queda encima de ella) y no se activa nunca. Solo se
//! pinta mientras algo se mueve; quieta, nada (las miniaturas en vivo las mueve Windows por su cuenta).
//! Lo que se decide (cuándo abrir y cerrar, dónde va, cómo se colocan las miniaturas) está en `model`.

use super::*;
use super::model::{self, CardLayout, CardTile, PvStep, Spring, Win};
use crate::desk::Gpu;
use windows::core::Interface;

const T_DELAY: usize = 1;
const T_GRACE: usize = 2;
const T_FRAME: usize = 3;
/// Avisos al Dock: la tarjeta se fue del todo; ya se esperó bastante (que la abra con el sitio de ahora:
/// mientras se esperaba, la ampliación movió el icono).
pub(super) const WM_DOCK_PVGONE: u32 = WM_USER + 62;
pub(super) const WM_DOCK_PVOPEN: u32 = WM_USER + 63;
/// Hueco alrededor de la tarjeta dentro de su ventana (su sombra), DIP.
const SHADOW: f32 = 20.0;
/// Separación entre el icono (ampliado) y la tarjeta, y con los bordes de la pantalla (DIP).
pub(super) const LIFT: f32 = 10.0;
const EDGE: f32 = 8.0;
/// Muelle de la tarjeta al pasar de un icono a otro (apenas se pasa) y como mucho cuántas ventanas.
const MOVE_SPRING: (f32, f32) = (0.34, 0.86);
const MAX_WINS: usize = 12;

/// Lo que el Dock sabe de la app de debajo del ratón.
#[derive(Clone)]
pub(super) struct Info {
    pub key: String,
    pub wins: Vec<Win>,
    pub icon: Option<ID2D1Bitmap>,
    /// Centro del icono en x y borde de abajo de la tarjeta (píxeles de pantalla)
    pub anchor: (i32, i32),
    pub s: f32,
    pub light: bool,
    pub fg: isize,
}

struct Thumb { hwnd: isize, title: String, min: bool, id: Option<isize>, src: Option<RECT>, aspect: f32, live: bool }

/// Lo que se ve de una miniatura (también lo usa el render fuera de pantalla).
pub(super) struct TileView { pub lay: CardTile, pub title: String, pub icon: Option<ID2D1Bitmap>, pub hover: f32, pub close_hover: bool, pub active: bool, pub live: bool }

/// La tarjeta lista para pintar (DIP del lienzo): su rectángulo, de dónde salen las miniaturas, tema,
/// opacidad (de toda ella y de lo de dentro, que entra al cambiar de app) y las miniaturas.
pub(super) struct CardScene { pub card: D2D_RECT_F, pub origin: (f32, f32), pub light: bool, pub covered: bool, pub alpha: f32, pub content: f32, pub tiles: Vec<TileView> }

struct Pv {
    hwnd: HWND,
    owner: HWND,
    gpu: Option<Gpu>,
    res: paint::Res,
    info: Option<Info>,
    armed: Option<Info>,
    thumbs: Vec<Thumb>,
    lay: CardLayout,
    covered: bool,
    /// Tarjeta (píxeles de pantalla): centro en x, borde de abajo, ancho y alto, con muelle
    cx: Spring, by: Spring, w: Spring, h: Spring,
    /// Opacidad de toda la tarjeta (y hacia dónde va) y de lo de dentro
    alpha: f32, alpha_to: f32, content: f32,
    /// Rectángulo de la ventana (pantalla)
    win: RECT,
    visible: bool,
    hover: Option<usize>, hover_k: Vec<f32>, close_hover: bool, down: Option<(usize, bool)>,
    in_card: bool, grace: bool,
    last: Instant,
}

thread_local! { static PV: RefCell<Option<Pv>> = const { RefCell::new(None) }; }

/// Con el estado (si no está ya en uso: Windows a veces llama a la ventana mientras se trabaja con él).
fn with<R>(f: impl FnOnce(&mut Pv) -> R) -> Option<R> { PV.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

fn ink(light: bool, a: f32) -> D2D1_COLOR_F { popup::ink_color(if light { 1.0 } else { 0.0 }, a) }

fn approach(x: &mut f32, to: f32, dt: f32, tau: f32) -> bool {
    if (to - *x).abs() < 0.004 { *x = to; return false; }
    *x += (to - *x) * (1.0 - (-dt / tau).exp());
    true
}

fn ensure(owner: HWND) -> Option<HWND> {
    if let Some(h) = with(|p| p.hwnd) { return Some(h); }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("MacBarDockPreview");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // Propiedad del Dock: siempre por encima de él (el Dock se vuelve a poner encima de todo cada poco)
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, class, w!("macbar dock preview"), WS_POPUP, 0, 0, 1, 1, Some(owner), None, Some(hinst.into()), None).ok()?;
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        PV.with(|p| *p.borrow_mut() = Some(Pv {
            hwnd: h, owner, gpu: None, res: paint::Res::new(), info: None, armed: None, thumbs: Vec::new(), lay: CardLayout::default(), covered: true,
            cx: Spring::at(0.0), by: Spring::at(0.0), w: Spring::at(0.0), h: Spring::at(0.0), alpha: 0.0, alpha_to: 0.0, content: 0.0,
            win: RECT::default(), visible: false, hover: None, hover_k: Vec::new(), close_hover: false, down: None, in_card: false, grace: false, last: Instant::now(),
        }));
        Some(h)
    }
}

// ---------------------------------------------------------------- lo que llama el Dock
/// El ratón se movió en el Dock (o salió de él): `hovered` es la app con ventanas que tiene debajo.
pub(super) fn on_dock(owner: HWND, hovered: Option<Info>) {
    let Some(h) = ensure(owner) else { return };
    let step = with(|p| {
        let shown = if p.visible && p.alpha_to > 0.0 { p.info.as_ref().map(|i| i.key.clone()) } else { None };
        let st = model::preview_step(shown.as_deref(), p.armed.as_ref().map(|i| i.key.as_str()), hovered.as_ref().map(|i| i.key.as_str()), p.in_card);
        (st, shown.is_some())
    });
    let Some((st, shown)) = step else { return };
    unsafe {
        match st {
            PvStep::Keep => {
                if shown {
                    if with(|p| std::mem::take(&mut p.grace)).unwrap_or(false) { let _ = KillTimer(Some(h), T_GRACE); }
                    // Sigue en su icono: la tarjeta sigue al icono (se mueve un poco con la ampliación)
                    if let Some(i) = hovered { let moved = with(|p| p.retarget(i)).unwrap_or(false); if moved { kick(h); } }
                }
            }
            PvStep::Arm => { with(|p| p.armed = hovered); SetTimer(Some(h), T_DELAY, model::PREVIEW_DELAY, None); }
            PvStep::Disarm => { with(|p| p.armed = None); let _ = KillTimer(Some(h), T_DELAY); }
            PvStep::Switch => { if let Some(i) = hovered { open(h, i); } }
            PvStep::Grace => {
                if with(|p| { let was = p.grace; p.grace = true; !was }).unwrap_or(false) { SetTimer(Some(h), T_GRACE, model::PREVIEW_GRACE, None); }
            }
        }
    }
}

/// ¿Se ve la tarjeta (y no se está yendo)?
pub(super) fn showing() -> bool { with(|p| p.visible && p.alpha_to > 0.0).unwrap_or(false) }

/// App cuya tarjeta se ve.
pub(super) fn shown_key() -> Option<String> { with(|p| if p.visible && p.alpha_to > 0.0 { p.info.as_ref().map(|i| i.key.clone()) } else { None }).flatten() }

/// Se cierra (desvaneciéndose; `now`: de golpe). También deja de esperar.
pub(super) fn hide(now: bool) {
    let Some(h) = with(|p| p.hwnd) else { return };
    unsafe { let _ = KillTimer(Some(h), T_DELAY); let _ = KillTimer(Some(h), T_GRACE); }
    let vis = with(|p| { p.armed = None; p.grace = false; p.alpha_to = 0.0; p.down = None; if now { p.alpha = 0.0; } p.visible }).unwrap_or(false);
    if vis { kick(h); }
}

/// Lo de la app que se ve cambió (ventanas que se abren o se cierran, títulos): se pone al día. None: ya
/// no tiene ventanas.
pub(super) fn sync(info: Option<Info>) {
    let Some(h) = with(|p| p.hwnd) else { return };
    let Some(mut info) = info else { hide(false); return };
    let same = with(|p| p.info.as_ref().is_some_and(|i| i.key == info.key) && p.visible && p.alpha_to > 0.0).unwrap_or(false);
    if !same { return; }
    let changed = with(|p| {
        // (el sitio, el icono y la escala siguen siendo los suyos: los mueve `on_dock`)
        if let Some(c) = &p.info { info.anchor = c.anchor; info.s = c.s; if info.icon.is_none() { info.icon = c.icon.clone(); } }
        let old: Vec<isize> = p.thumbs.iter().map(|t| t.hwnd).collect();
        let new: Vec<isize> = info.wins.iter().take(MAX_WINS).map(|w| w.hwnd).collect();
        if old != new || p.thumbs.iter().zip(&info.wins).any(|(t, w)| t.min != w.min) { p.load(info); return true; }
        let mut any = false;
        for (t, w) in p.thumbs.iter_mut().zip(&info.wins) { if t.title != w.title { t.title = w.title.clone(); any = true; } }
        if let Some(i) = &mut p.info { i.fg = info.fg; i.wins = info.wins.clone(); }
        any
    }).unwrap_or(false);
    if changed { kick(h); }
}

/// Al cerrar el Dock (la ventana se va con la suya: aquí se sueltan las miniaturas).
pub(super) fn destroy() {
    let st = PV.with(|p| p.borrow_mut().take());
    if let Some(mut p) = st {
        p.unregister();
        unsafe { let _ = DestroyWindow(p.hwnd); }
    }
}

/// Abre ya la de esa app (al acabar la espera, y en las pruebas de `MACBAR_DOCK_PRUEBA=vista`).
pub(super) fn open_now(owner: HWND, info: Info) { if let Some(h) = ensure(owner) { open(h, info); } }

/// App por la que se está esperando.
pub(super) fn armed_key() -> Option<String> { with(|p| p.armed.as_ref().map(|i| i.key.clone())).flatten() }

/// Repinta en el siguiente fotograma.
fn kick(h: HWND) { unsafe { let _ = InvalidateRect(Some(h), None, false); } }

fn open(h: HWND, info: Info) {
    unsafe { let _ = KillTimer(Some(h), T_DELAY); let _ = KillTimer(Some(h), T_GRACE); }
    if info.wins.is_empty() { hide(false); return; }
    let show = with(|p| {
        let was = p.visible && p.alpha > 0.01;
        let same = was && p.info.as_ref().is_some_and(|i| i.key == info.key);
        p.armed = None;
        p.grace = false;
        p.down = None;
        p.load(info);
        let (tx, tb, tw, th) = p.target();
        let reduced = crate::deskv3::reduced();
        if !was || reduced {
            // Nace en su sitio; al aparecer sube unos pocos píxeles mientras se funde
            let rise = if reduced || was { 0.0 } else { 6.0 * p.s() };
            p.cx = Spring::at(tx); p.by = Spring::at(tb + rise); p.w = Spring::at(tw); p.h = Spring::at(th);
            if !was { p.alpha = 0.0; }
            p.content = 1.0;
        } else if !same {
            // De un icono a otro: el cristal viaja y cambia de tamaño; lo de dentro entra de nuevo
            p.content = 0.0;
        }
        p.alpha_to = 1.0;
        let first = !p.visible;
        p.visible = true;
        first
    }).unwrap_or(false);
    if show {
        let r = with(|p| p.wanted()).unwrap_or_default();
        place_window(h, r, true);
    }
    kick(h);
}

/// Coloca la ventana (fuera del préstamo: moverla avisa a su procedimiento al momento) y ajusta su lienzo.
fn place_window(h: HWND, r: RECT, show: bool) {
    unsafe {
        let fl = SWP_NOACTIVATE | if show { SWP_SHOWWINDOW } else { SET_WINDOW_POS_FLAGS(0) };
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), fl);
    }
    with(|p| {
        p.win = r;
        let s = p.s();
        if let Some(g) = p.gpu.as_mut() { if !g.resize((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32, s) { p.gpu = None; } }
    });
}

impl Pv {
    fn s(&self) -> f32 { self.info.as_ref().map(|i| i.s).unwrap_or(1.0) }

    /// Toma las ventanas de la app: registra sus miniaturas con Windows y coloca la tarjeta.
    fn load(&mut self, info: Info) {
        let same: Vec<isize> = info.wins.iter().take(MAX_WINS).map(|w| w.hwnd).collect();
        if self.thumbs.iter().map(|t| t.hwnd).collect::<Vec<_>>() != same || self.thumbs.iter().zip(&info.wins).any(|(t, w)| t.min != w.min) {
            self.unregister();
            self.thumbs = info.wins.iter().take(MAX_WINS).map(|w| register(self.hwnd, w)).collect();
        } else {
            for (t, w) in self.thumbs.iter_mut().zip(&info.wins) { t.title = w.title.clone(); }
        }
        self.hover = None;
        self.close_hover = false;
        self.hover_k = vec![0.0; self.thumbs.len()];
        let work = work_area(info.anchor);
        let max_w = (work.2 - work.0) as f32 / info.s - 2.0 * EDGE;
        let aspects: Vec<f32> = self.thumbs.iter().map(|t| t.aspect).collect();
        self.lay = model::card_layout(&aspects, max_w);
        self.info = Some(info);
        let (tx, tb, tw, th) = self.target();
        // ¿Hay una ventana detrás? Entonces el cristal no finge el fondo (como el Dock)
        let r = RECT { left: (tx - tw / 2.0) as i32, top: (tb - th) as i32, right: (tx + tw / 2.0) as i32, bottom: tb as i32 };
        self.covered = shell::covered(r);
    }

    /// Dónde debe quedar la tarjeta (centro x, borde de abajo, ancho, alto; píxeles de pantalla).
    fn target(&self) -> (f32, f32, f32, f32) {
        let Some(i) = &self.info else { return (0.0, 0.0, 1.0, 1.0) };
        let (w, h) = ((self.lay.w * i.s).round() as i32, (self.lay.h * i.s).round() as i32);
        let (x, y) = model::place_card(i.anchor.0, i.anchor.1, w, h, work_area(i.anchor), (EDGE * i.s) as i32);
        (x as f32 + w as f32 / 2.0, (y + h) as f32, w as f32, h as f32)
    }

    /// El icono de debajo se movió (ampliación): la tarjeta va tras él. true si cambia algo.
    fn retarget(&mut self, info: Info) -> bool {
        let Some(cur) = &mut self.info else { return false };
        if cur.anchor == info.anchor && cur.fg == info.fg { return false; }
        cur.anchor = info.anchor;
        cur.fg = info.fg;
        if crate::deskv3::reduced() { let (tx, tb, _, _) = self.target(); self.cx = Spring::at(tx); self.by = Spring::at(tb); }
        true
    }

    /// Rectángulo de la ventana para la tarjeta de ahora y la de destino (más la sombra).
    fn wanted(&self) -> RECT {
        let (tx, tb, tw, th) = self.target();
        let m = SHADOW * self.s();
        let (l1, t1, r1, b1) = (self.cx.x - self.w.x / 2.0, self.by.x - self.h.x, self.cx.x + self.w.x / 2.0, self.by.x);
        let (l2, t2, r2, b2) = (tx - tw / 2.0, tb - th, tx + tw / 2.0, tb);
        RECT { left: (l1.min(l2) - m).floor() as i32, top: (t1.min(t2) - m).floor() as i32, right: (r1.max(r2) + m).ceil() as i32, bottom: (b1.max(b2) + m).ceil() as i32 }
    }

    fn unregister(&mut self) {
        for t in &mut self.thumbs { if let Some(id) = t.id.take() { unsafe { let _ = DwmUnregisterThumbnail(id); } } }
    }

    /// Avanza las animaciones. true mientras algo se mueve.
    fn step(&mut self, dt: f32) -> bool {
        let reduced = crate::deskv3::reduced();
        let (tx, tb, tw, th) = self.target();
        let mut moving = false;
        for (sp, to) in [(&mut self.cx, tx), (&mut self.by, tb), (&mut self.w, tw), (&mut self.h, th)] {
            if reduced { *sp = Spring::at(to); } else { moving |= sp.step(to, dt, MOVE_SPRING.0, MOVE_SPRING.1); }
        }
        moving |= approach(&mut self.alpha, self.alpha_to, dt, if self.alpha_to > 0.0 { 0.07 } else { 0.06 });
        // Lo de dentro entra cuando el cristal ya casi tiene su tamaño nuevo
        let fit = 1.0 - (((self.w.x - tw).abs() / tw.max(1.0)) * 6.0).min(1.0);
        if self.content < 1.0 { moving |= approach(&mut self.content, fit.max(if reduced { 1.0 } else { 0.0 }), dt, 0.05); }
        for (i, k) in self.hover_k.iter_mut().enumerate() { moving |= approach(k, if self.hover == Some(i) { 1.0 } else { 0.0 }, dt, 0.05); }
        moving
    }

    /// Tarjeta en DIP de la ventana: rectángulo y esquina de donde salen las miniaturas.
    fn card_dip(&self) -> (D2D_RECT_F, (f32, f32)) {
        let s = self.s();
        let l = (self.cx.x - self.w.x / 2.0 - self.win.left as f32) / s;
        let t = (self.by.x - self.h.x - self.win.top as f32) / s;
        let card = rect(l, t, l + self.w.x / s, t + self.h.x / s);
        let ox = (card.left + card.right) / 2.0 - self.lay.w / 2.0;
        (card, (ox, t))
    }

    /// Miniatura (y si es su botón de cerrar) bajo un punto de la ventana (píxeles de su área).
    fn hit(&self, x: i32, y: i32) -> (Option<usize>, bool, bool) {
        let s = self.s();
        let (card, (ox, oy)) = self.card_dip();
        let (x, y) = (x as f32 / s, y as f32 / s);
        let inside = x >= card.left && x <= card.right && y >= card.top && y <= card.bottom;
        if !inside || self.content < 0.5 { return (None, false, inside); }
        let (lx, ly) = (x - ox, y - oy);
        let at = self.lay.tiles.iter().position(|t| lx >= t.plate[0] && lx <= t.plate[2] && ly >= t.plate[1] && ly <= t.plate[3]);
        let close = at.is_some_and(|i| { let c = self.lay.tiles[i].close; lx >= c[0] - 3.0 && lx <= c[2] + 3.0 && ly >= c[1] - 3.0 && ly <= c[3] + 3.0 });
        (at, close, inside)
    }

    fn scene(&self) -> CardScene {
        let (card, origin) = self.card_dip();
        let info = self.info.as_ref();
        let fg = info.map(|i| i.fg).unwrap_or(0);
        let tiles = self.lay.tiles.iter().zip(&self.thumbs).enumerate().map(|(i, (lay, t))| TileView {
            lay: *lay, title: if t.title.trim().is_empty() { String::new() } else { t.title.trim().to_string() }, icon: info.and_then(|i| i.icon.clone()),
            hover: self.hover_k.get(i).copied().unwrap_or(0.0), close_hover: self.hover == Some(i) && self.close_hover, active: t.hwnd == fg, live: t.live,
        }).collect();
        CardScene { card, origin, light: info.is_some_and(|i| i.light), covered: self.covered, alpha: self.alpha, content: self.content, tiles }
    }

    /// Mueve las miniaturas de Windows a su sitio (y con la opacidad de la tarjeta).
    fn place_thumbs(&self) {
        let s = self.s();
        let (_, (ox, oy)) = self.card_dip();
        let k = (self.alpha * self.content).clamp(0.0, 1.0);
        for (t, lay) in self.thumbs.iter().zip(&self.lay.tiles) {
            let Some(id) = t.id else { continue };
            let r = lay.thumb;
            let dest = RECT { left: ((ox + r[0]) * s).round() as i32, top: ((oy + r[1]) * s).round() as i32, right: ((ox + r[2]) * s).round() as i32, bottom: ((oy + r[3]) * s).round() as i32 };
            let mut pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: dest, opacity: (k * 255.0).round() as u8, fVisible: (t.live && k > 0.01).into(), fSourceClientAreaOnly: false.into(), ..Default::default()
            };
            if let Some(src) = t.src { pr.dwFlags |= DWM_TNP_RECTSOURCE; pr.rcSource = src; }
            unsafe { let _ = DwmUpdateThumbnailProperties(id, &pr); }
        }
    }
}

/// Área de trabajo del monitor donde está el icono.
fn work_area(anchor: (i32, i32)) -> (i32, i32, i32, i32) {
    unsafe {
        let hm = MonitorFromPoint(POINT { x: anchor.0, y: anchor.1 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        // (abajo, el del monitor: el Dock reserva su hueco y la tarjeta va encima de él)
        (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcMonitor.bottom)
    }
}

/// Registra la miniatura de una ventana: su forma (sin el borde invisible de Windows 11) y si Windows da
/// imagen (una minimizada a veces solo da su barra de título: entonces se pinta su icono).
fn register(dest: HWND, w: &Win) -> Thumb {
    let src = HWND(w.hwnd as _);
    let mut t = Thumb { hwnd: w.hwnd, title: w.title.clone(), min: w.min, id: None, src: None, aspect: 16.0 / 10.0, live: false };
    unsafe {
        let Ok(id) = DwmRegisterThumbnail(dest, src) else { return t };
        t.id = Some(id);
        let Ok(sz) = DwmQueryThumbnailSourceSize(id) else { return t };
        let (mut sw, mut sh) = (sz.cx as f32, sz.cy as f32);
        if !w.min {
            let (mut wr, mut ef) = (RECT::default(), RECT::default());
            if GetWindowRect(src, &mut wr).is_ok() && DwmGetWindowAttribute(src, DWMWA_EXTENDED_FRAME_BOUNDS, &mut ef as *mut _ as _, size_of::<RECT>() as u32).is_ok() {
                let (ww, wh) = ((wr.right - wr.left).max(1) as f32, (wr.bottom - wr.top).max(1) as f32);
                // (la miniatura puede venir a otra escala que la ventana: se lleva el recorte a la suya)
                let (kx, ky) = (sw / ww, sh / wh);
                let c = RECT { left: ((ef.left - wr.left) as f32 * kx) as i32, top: ((ef.top - wr.top) as f32 * ky) as i32, right: ((ef.right - wr.left) as f32 * kx) as i32, bottom: ((ef.bottom - wr.top) as f32 * ky) as i32 };
                if c.left >= 0 && c.top >= 0 && c.right <= sz.cx && c.bottom <= sz.cy && c.right - c.left > 40 && c.bottom - c.top > 40 {
                    t.src = Some(c);
                    (sw, sh) = ((c.right - c.left) as f32, (c.bottom - c.top) as f32);
                }
            }
        }
        t.live = sw >= 60.0 && sh >= 60.0;
        if !t.live {
            // Minimizada sin imagen: la forma de su tamaño normal
            let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(src, &mut wp).is_ok() {
                let r = wp.rcNormalPosition;
                if r.right - r.left > 40 && r.bottom - r.top > 40 { (sw, sh) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32); }
            }
        }
        t.aspect = if sh > 0.0 { sw / sh } else { 1.6 };
    }
    t
}

// ---------------------------------------------------------------- pintado
thread_local! { static TITLE: RefCell<Option<(IDWriteTextFormat, IDWriteTextFormat)>> = const { RefCell::new(None) }; }

/// Formatos del título (con «…» si no cabe) y del rótulo pequeño.
fn formats(dw: &IDWriteFactory) -> Option<(IDWriteTextFormat, IDWriteTextFormat)> {
    if let Some(f) = TITLE.with(|t| t.borrow().clone()) { return Some(f); }
    unsafe {
        let mk = |size: f32, weight| -> Option<IDWriteTextFormat> {
            let f = dw.CreateTextFormat(FONT, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("es-es")).ok()?;
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
            Some(f)
        };
        let v = (mk(12.5, DWRITE_FONT_WEIGHT_MEDIUM)?, mk(11.5, DWRITE_FONT_WEIGHT_NORMAL)?);
        TITLE.with(|t| *t.borrow_mut() = Some(v.clone()));
        Some(v)
    }
}

/// Pinta la tarjeta: la placa de cristal del Dock, y en cada miniatura su resalte al pasar el ratón, el
/// icono de la app y el título, la × (al pasar por encima) o el punto de acento de la ventana activa, y
/// el hueco de la imagen (la imagen en vivo la pone Windows encima; si no hay, el icono en grande).
pub(super) fn draw_card(rt: &ID2D1RenderTarget, s: f32, res: &paint::Res, sc: &CardScene, glass: Option<&ID2D1Brush>) {
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let px = 1.0 / s;
    let Some((title_f, small_f)) = formats(&res.dw) else { return };
    unsafe {
        popup::push_alpha(rt, sc.alpha);
        paint::plate(rt, res, s, sc.card, model::CARD_RADIUS, sc.light, sc.covered, glass);
        popup::push_alpha(rt, sc.content);
        let (ox, oy) = sc.origin;
        let off = |r: [f32; 4]| rect(ox + r[0], oy + r[1], ox + r[2], oy + r[3]);
        let inner_r = model::CARD_RADIUS - model::CARD_PAD;
        for t in &sc.tiles {
            let pr = off(t.lay.plate);
            paint::well(rt, res, s, pr, inner_r, sc.light, t.hover);
            let tr = off(t.lay.title);
            let cyy = (tr.top + tr.bottom) / 2.0;
            // Icono de la app (16 DIP, en píxeles enteros)
            let ix = p.snap(tr.left);
            let iy = p.snap(cyy - 8.0);
            let icon_r = rect(ix, iy, ix + 16.0, iy + 16.0);
            if let (Some(b), Some(dc)) = (&t.icon, &dc) { dc.DrawBitmap(b, Some(&icon_r), 1.0, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None); }
            // Título (se corta con «…»; deja sitio a la ×)
            let cr = off(t.lay.close);
            let text_l = icon_r.right + 7.0;
            let text_r = cr.left - 4.0;
            let title = if t.title.is_empty() { i18n::t("Sin título").to_string() } else { t.title.clone() };
            let wide: Vec<u16> = title.encode_utf16().collect();
            if let Ok(lay) = res.dw.CreateTextLayout(&wide, &title_f, (text_r - text_l).max(10.0), tr.bottom - tr.top) {
                rt.DrawTextLayout(Vector2 { X: p.snap(text_l), Y: tr.top }, &lay, &p.brush(ink(sc.light, 0.90)), D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            let (ccx, ccy) = ((cr.left + cr.right) / 2.0, (cr.top + cr.bottom) / 2.0);
            if t.hover > 0.02 {
                // Cerrar: un círculo de tinta con la ×; rojo del sistema bajo el ratón
                let k = t.hover;
                let red = if sc.light { rgba(1.0, 0.231, 0.188, 1.0) } else { rgba(1.0, 0.271, 0.227, 1.0) };
                let fill = if t.close_hover { D2D1_COLOR_F { a: k, ..red } } else { ink(sc.light, 0.10 * k) };
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: 9.0, radiusY: 9.0 }, &p.brush(fill));
                let xc = if t.close_hover { rgba(1.0, 1.0, 1.0, k) } else { ink(sc.light, 0.78 * k) };
                let d = 3.4;
                rt.DrawLine(Vector2 { X: ccx - d, Y: ccy - d }, Vector2 { X: ccx + d, Y: ccy + d }, &p.brush(xc), 1.4, None);
                rt.DrawLine(Vector2 { X: ccx - d, Y: ccy + d }, Vector2 { X: ccx + d, Y: ccy - d }, &p.brush(xc), 1.4, None);
            }
            if t.active && t.hover < 0.98 {
                // La ventana activa: un punto de acento, lo único con color de la tarjeta
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: 3.0, radiusY: 3.0 }, &p.brush(profiles::accent(1.0 - t.hover)));
            }
            // El hueco de la imagen
            let th = off(t.lay.thumb);
            if t.live {
                // Un filo de 1 px alrededor de la imagen en vivo (para que no se funda con el cristal)
                rt.DrawRectangle(&rect(th.left - px / 2.0, th.top - px / 2.0, th.right + px / 2.0, th.bottom + px / 2.0), &p.brush(ink(sc.light, 0.12)), px, None);
            } else {
                let full = rect(pr.left + 6.0, tr.bottom, pr.right - 6.0, pr.bottom - model::CARD_PAD);
                rt.FillRoundedRectangle(&rrect(full, inner_r - 4.0), &p.brush(ink(sc.light, 0.07)));
                let (mx, my) = ((full.left + full.right) / 2.0, (full.top + full.bottom) / 2.0 - 8.0);
                if let (Some(b), Some(dc)) = (&t.icon, &dc) {
                    let q = rect(p.snap(mx - 20.0), p.snap(my - 20.0), p.snap(mx - 20.0) + 40.0, p.snap(my - 20.0) + 40.0);
                    dc.DrawBitmap(b, Some(&q), 0.9, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None);
                }
                let cap: Vec<u16> = i18n::t("Minimizada").encode_utf16().collect();
                if let Ok(lay) = res.dw.CreateTextLayout(&cap, &small_f, full.right - full.left, 18.0) {
                    let _ = lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    rt.DrawTextLayout(Vector2 { X: full.left, Y: my + 24.0 }, &lay, &p.brush(ink(sc.light, 0.55)), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
        }
        rt.PopLayer();
        rt.PopLayer();
    }
}

/// Un fotograma: avanza, coloca la ventana si hace falta, pinta, mueve las miniaturas y, si ya se fue
/// del todo, la esconde y suelta las miniaturas.
fn frame(h: HWND) {
    let Some((moving, want, fit)) = with(|p| {
        let gap = p.last.elapsed().as_secs_f32();
        let dt = if gap > 0.1 { 1.0 / 60.0 } else { gap.min(1.0 / 20.0) };
        p.last = Instant::now();
        let moving = p.step(dt);
        let want = p.wanted();
        let cur = p.win;
        // La ventana crece al momento para que quepa el viaje; encoge cuando ya se ha quedado quieta
        let inside = want.left >= cur.left && want.top >= cur.top && want.right <= cur.right && want.bottom <= cur.bottom;
        (moving, want, inside && (moving || want == cur))
    }) else { return };
    if !fit && with(|p| p.visible).unwrap_or(false) { place_window(h, want, false); }
    let done = with(|p| {
        if p.alpha <= 0.0 && p.alpha_to <= 0.0 { return true; }
        let s = p.s();
        if p.gpu.is_none() { p.gpu = desk::make_target_s(p.hwnd, s); }
        let Some(gpu) = p.gpu.clone() else { return false };
        let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { return false };
        let sc = p.scene();
        let (w, hh) = ((p.win.right - p.win.left) as f32 / s, (p.win.bottom - p.win.top) as f32 / s);
        let wall = if p.covered { None } else { fondo::under_rt(&rt, s, Some(p.hwnd)) };
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let glass = p.res.glass.brush(&rt, s, w, hh, sc.card, model::CARD_RADIUS, wall.as_ref());
            draw_card(&rt, s, &p.res, &sc, glass.as_ref());
            if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { p.gpu = None; }
        }
        p.place_thumbs();
        false
    }).unwrap_or(false);
    if done {
        let owner = with(|p| { p.unregister(); p.visible = false; p.info = None; p.thumbs.clear(); p.in_card = false; p.hover = None; p.owner }).unwrap_or_default();
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
            let _ = PostMessageW(Some(owner), WM_DOCK_PVGONE, WPARAM(0), LPARAM(0));
        }
        return;
    }
    if moving { unsafe { SetTimer(Some(h), T_FRAME, 15, None); } }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                frame(h);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCHITTEST => {
                // Solo la tarjeta recoge el ratón; su sombra lo deja pasar al Dock de debajo (es del mismo
                // hilo: ahí HTTRANSPARENT sí funciona), que así no pierde la parte de arriba de los iconos
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(h, &mut pt);
                let inside = with(|p| { let s = p.s(); let (c, _) = p.card_dip(); let (x, y) = (pt.x as f32 / s, pt.y as f32 / s); x >= c.left && x <= c.right && y >= c.top && y <= c.bottom }).unwrap_or(true);
                LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize })
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), wp.0);
                match wp.0 {
                    T_FRAME => kick(h),
                    T_DELAY => { if let Some(o) = with(|p| p.armed.is_some().then_some(p.owner)).flatten() { let _ = PostMessageW(Some(o), WM_DOCK_PVOPEN, WPARAM(0), LPARAM(0)); } }
                    T_GRACE => {
                        // Si no ha vuelto ni a la tarjeta ni a su icono, se va
                        let stay = with(|p| { p.grace = false; p.in_card }).unwrap_or(false);
                        if !stay { hide(false); }
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy();
                let changed = with(|p| {
                    let (at, close, inside) = p.hit(x, y);
                    let c = p.hover != at || p.close_hover != close || p.in_card != inside;
                    p.hover = at;
                    p.close_hover = close;
                    p.in_card = inside;
                    if inside { p.grace = false; }
                    (c, inside)
                });
                if let Some((c, inside)) = changed {
                    if inside { let _ = KillTimer(Some(h), T_GRACE); }
                    else if with(|p| { let was = p.grace; p.grace = true; !was && p.alpha_to > 0.0 }).unwrap_or(false) { SetTimer(Some(h), T_GRACE, model::PREVIEW_GRACE, None); }
                    if c { kick(h); }
                }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let start = with(|p| { p.in_card = false; p.hover = None; p.close_hover = false; let was = p.grace; p.grace = true; !was && p.alpha_to > 0.0 }).unwrap_or(false);
                if start { SetTimer(Some(h), T_GRACE, model::PREVIEW_GRACE, None); }
                kick(h);
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
                let (x, y) = xy();
                with(|p| { let (at, close, _) = p.hit(x, y); p.down = at.map(|i| (i, close || msg == WM_MBUTTONDOWN)); });
                LRESULT(0)
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let (x, y) = xy();
                let act = with(|p| {
                    let (at, close, _) = p.hit(x, y);
                    let close = close || msg == WM_MBUTTONUP;
                    let down = p.down.take();
                    match (down, at) { (Some((a, c)), Some(b)) if a == b && c == close => p.thumbs.get(b).map(|t| (t.hwnd, close)), _ => None }
                }).flatten();
                match act {
                    // Cerrar: la ventana recibe WM_CLOSE (puede preguntar si guardar); la tarjeta se pone al
                    // día cuando de verdad se cierra
                    Some((w, true)) => { shell::close(w); super::poke(); }
                    Some((w, false)) => { hide(false); shell::activate(w); super::poke(); }
                    None => {}
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => { hide(true); DefWindowProcW(h, msg, wp, lp) }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}
