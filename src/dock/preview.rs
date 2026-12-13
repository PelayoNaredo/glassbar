//! Vista previa de las ventanas de una app, como en la barra de tareas de Windows pero con el cristal
//! del Dock: al dejar el ratón un momento sobre el icono de una app abierta sale encima una tarjeta de
//! Liquid Glass con una miniatura EN VIVO de cada ventana (las compone el propio Windows con
//! `DwmRegisterThumbnail`: no se copia nada por la CPU) y su título. Clic en una miniatura: esa ventana
//! al frente (restaurada si estaba minimizada); la × que sale al pasar por encima (o el clic central) la
//! cierra. Si Windows no da imagen de una ventana (minimizada sin captura), su icono y «Minimizada».
//!
//! Movimiento: al abrirse, la tarjeta sube unos píxeles mientras se funde y las miniaturas entran
//! escalonadas; al pasar a otro icono viaja hacia él con un muelle sin cerrarse (lo de antes se funde
//! mientras entra lo nuevo); si cambian las ventanas, la tarjeta cambia de tamaño y las miniaturas que
//! quedan se recolocan con el mismo muelle (pegadas a ella), la que se cierra se encoge y se va y la que
//! llega entra; al salir, se desvanece bajando un poco. Todo va al latido del Dock (`frames`), en el
//! mismo fotograma que el Dock, y las miniaturas de Windows se colocan en ese mismo fotograma, en los
//! mismos píxeles enteros que su marco. Estilo transparente: sin placa, con la sombra leve de la barra.
//!
//! La ventana es propiedad de la del Dock (siempre queda encima de ella) y no se activa nunca. Solo se
//! pinta mientras algo se mueve; quieta, nada (las miniaturas en vivo las mueve Windows por su cuenta).
//! Lo que se decide (cuándo abrir y cerrar, dónde va, cómo se colocan las miniaturas) está en `model`.

use super::*;
use super::model::{self, CardLayout, CardTile, PvStep, Spring, TileMove, Win};
use crate::desk::Gpu;
use windows::core::Interface;

const T_DELAY: usize = 1;
const T_GRACE: usize = 2;
/// Avisos al Dock: la tarjeta se fue del todo; ya se esperó bastante (que la abra con el sitio de ahora:
/// mientras se esperaba, la ampliación movió el icono).
pub(super) const WM_DOCK_PVGONE: u32 = WM_USER + 62;
pub(super) const WM_DOCK_PVOPEN: u32 = WM_USER + 63;
/// Hueco alrededor de la tarjeta dentro de su ventana (su sombra), DIP.
const SHADOW: f32 = 20.0;
/// Separación entre el icono (ampliado) y la tarjeta, y con los bordes de la pantalla (DIP).
pub(super) const LIFT: f32 = 10.0;
const EDGE: f32 = 8.0;
/// Al aparecer sube desde un poco más abajo, y al irse baja un poco (DIP)
const RISE: f32 = 6.0;
const SINK: f32 = 4.0;
const MAX_WINS: usize = 12;
/// Como mucho tantas miniaturas yéndose a la vez (al barrer el Dock deprisa)
const MAX_GHOSTS: usize = 12;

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
    /// Estilo transparente
    pub clear: bool,
}

/// Lo que la tarjeta toma del Dock en cada fotograma: el sitio de su icono tal como ha quedado en ese
/// fotograma, el tema y el estilo (fundiéndose) y la ventana activa.
pub(super) struct Look { pub anchor: Option<(i32, i32)>, pub light_k: f32, pub clear_k: f32, pub fg: isize }

/// Una miniatura: su ventana, su registro con Windows, su caja de destino en la tarjeta (`lay`) y su
/// movimiento (`mv`); `to` es adónde va si se está yendo. Resaltes: pasar por encima, la ×, pulsado.
struct Thumb {
    hwnd: isize, title: String, min: bool, id: Option<isize>, src: Option<RECT>, aspect: f32, live: bool,
    lay: CardTile, mv: TileMove, to: (f32, f32, f32), hover: f32, close: f32, press: f32,
    /// Lo último que se le dijo a Windows (sitio, opacidad, visible): solo se le vuelve a decir si cambia.
    sent: std::cell::Cell<Option<(RECT, u8, bool)>>,
}

/// Lo que se ve de una miniatura (también lo usa el render fuera de pantalla).
pub(super) struct TileView {
    pub lay: CardTile, pub title: String, pub icon: Option<ID2D1Bitmap>, pub hover: f32, pub active: bool, pub live: bool,
    /// Opacidad (al entrar y al irse), la × resaltada (0..1) y pulsado (0..1)
    pub alpha: f32, pub close_k: f32, pub press: f32,
    /// Quieta (entonces icono y texto caen en píxeles enteros)
    pub still: bool,
}

/// La tarjeta lista para pintar (DIP del lienzo): su rectángulo, de dónde salen las miniaturas, tema,
/// estilo (0 cristal, 1 transparente), opacidad de toda ella y las miniaturas.
pub(super) struct CardScene { pub card: D2D_RECT_F, pub origin: (f32, f32), pub light: bool, pub covered: bool, pub alpha: f32, pub clear: f32, pub tiles: Vec<TileView> }

struct Pv {
    hwnd: HWND,
    owner: HWND,
    gpu: Option<Gpu>,
    res: paint::Res,
    info: Option<Info>,
    armed: Option<Info>,
    thumbs: Vec<Thumb>,
    /// Las que se van (de la app de antes o porque se cerró su ventana)
    ghosts: Vec<Thumb>,
    lay: CardLayout,
    covered: bool,
    /// Tarjeta (píxeles de pantalla): centro en x, borde de abajo, ancho y alto, con muelle
    cx: Spring, by: Spring, w: Spring, h: Spring,
    /// Opacidad de toda la tarjeta y hacia dónde va
    alpha: f32, alpha_to: f32,
    /// Tema y estilo de lo que se ve (del Dock, fundiéndose)
    light_k: f32, clear_k: f32,
    /// Rectángulo de la ventana (pantalla)
    win: RECT,
    visible: bool,
    /// Hay que pintar aunque nada se mueva
    dirty: bool,
    hover: Option<usize>, close_hover: bool, down: Option<(usize, bool)>,
    in_card: bool, grace: bool,
}

thread_local! { static PV: RefCell<Option<Pv>> = const { RefCell::new(None) }; }

/// Con el estado (si no está ya en uso: Windows a veces llama a la ventana mientras se trabaja con él).
fn with<R>(f: impl FnOnce(&mut Pv) -> R) -> Option<R> { PV.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

fn ink(light: bool, a: f32) -> D2D1_COLOR_F { popup::ink_color(if light { 1.0 } else { 0.0 }, a) }

use model::approach;

fn ensure(owner: HWND) -> Option<HWND> {
    if let Some(h) = with(|p| p.hwnd) { return Some(h); }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("GlassbarDockPreview");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        // Propiedad del Dock: siempre por encima de él (el Dock se vuelve a poner encima de todo cada poco)
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, class, w!("Glassbar dock preview"), WS_POPUP, 0, 0, 1, 1, Some(owner), None, Some(hinst.into()), None).ok()?;
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
        let corner: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        let light = popup::light_theme();
        PV.with(|p| *p.borrow_mut() = Some(Pv {
            hwnd: h, owner, gpu: None, res: paint::Res::new(), info: None, armed: None, thumbs: Vec::new(), ghosts: Vec::new(), lay: CardLayout::default(), covered: true,
            cx: Spring::at(0.0), by: Spring::at(0.0), w: Spring::at(0.0), h: Spring::at(0.0), alpha: 0.0, alpha_to: 0.0,
            light_k: if light { 1.0 } else { 0.0 }, clear_k: if super::opts().clear { 1.0 } else { 0.0 },
            win: RECT::default(), visible: false, dirty: false, hover: None, close_hover: false, down: None, in_card: false, grace: false,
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
                if shown && with(|p| std::mem::take(&mut p.grace)).unwrap_or(false) { let _ = KillTimer(Some(h), T_GRACE); }
                // (el sitio lo sigue cada fotograma con `follow`, con el icono tal como queda en él)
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

/// ¿Está en pantalla (aunque se esté yendo)?
pub(super) fn animating() -> bool { with(|p| p.visible).unwrap_or(false) }

/// App cuya tarjeta se ve.
pub(super) fn shown_key() -> Option<String> { with(|p| if p.visible && p.alpha_to > 0.0 { p.info.as_ref().map(|i| i.key.clone()) } else { None }).flatten() }

/// Cada fotograma del Dock: el icono pudo moverse (ampliación, una app que llega), y el tema o el estilo
/// pudieron cambiar. La tarjeta va tras su icono en este mismo fotograma.
pub(super) fn follow(look: Look) {
    with(|p| {
        if !p.visible { return; }
        let mut changed = false;
        if let (Some(a), Some(cur)) = (look.anchor, p.info.as_mut()) {
            if cur.anchor != a { cur.anchor = a; changed = true; }
        }
        if let Some(cur) = p.info.as_mut() { if cur.fg != look.fg { cur.fg = look.fg; changed = true; } }
        if (p.light_k - look.light_k).abs() > 1e-4 || (p.clear_k - look.clear_k).abs() > 1e-4 { p.light_k = look.light_k; p.clear_k = look.clear_k; changed = true; }
        if changed {
            if crate::deskv3::reduced() { let (tx, tb, _, _) = p.target(); p.cx = Spring::at(tx); p.by = Spring::at(tb); }
            p.dirty = true;
        }
    });
}

/// Se cierra (desvaneciéndose; `now`: de golpe). También deja de esperar.
pub(super) fn hide(now: bool) {
    let Some(h) = with(|p| p.hwnd) else { return };
    unsafe { let _ = KillTimer(Some(h), T_DELAY); let _ = KillTimer(Some(h), T_GRACE); }
    let vis = with(|p| { p.armed = None; p.grace = false; p.alpha_to = 0.0; p.down = None; if now { p.alpha = 0.0; } p.visible }).unwrap_or(false);
    // (de golpe, ya: si se esperaba al latido siguiente, la tarjeta y sus miniaturas seguían un fotograma
    // encima de la app que acaba de pasar a pantalla completa, con el Dock ya escondido)
    if vis && now { gone(h); } else if vis { kick(); }
}

/// Lo de la app que se ve cambió (ventanas que se abren o se cierran, títulos): se pone al día. None: ya
/// no tiene ventanas.
pub(super) fn sync(info: Option<Info>) {
    let Some(mut info) = info else { if showing() { hide(false); } return };
    let same = with(|p| p.info.as_ref().is_some_and(|i| i.key == info.key) && p.visible && p.alpha_to > 0.0).unwrap_or(false);
    if !same { return; }
    let changed = with(|p| {
        // (el sitio, el icono y la escala siguen siendo los suyos: los mueve `follow`)
        if let Some(c) = &p.info { info.anchor = c.anchor; info.s = c.s; if info.icon.is_none() { info.icon = c.icon.clone(); } }
        let old: Vec<(isize, bool)> = p.thumbs.iter().map(|t| (t.hwnd, t.min)).collect();
        let new: Vec<(isize, bool)> = info.wins.iter().take(MAX_WINS).map(|w| (w.hwnd, w.min)).collect();
        if old != new { p.load(info, Enter::Change); return true; }
        let mut any = false;
        for (t, w) in p.thumbs.iter_mut().zip(&info.wins) { if t.title != w.title { t.title = w.title.clone(); any = true; } }
        if let Some(i) = &mut p.info { i.fg = info.fg; i.wins = info.wins.clone(); i.light = info.light; i.clear = info.clear; }
        any
    }).unwrap_or(false);
    if changed { kick(); }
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

/// Repinta en el próximo latido del Dock.
fn kick() {
    if let Some(o) = with(|p| { p.dirty = true; p.owner }) { frames::wake(o); }
}

/// Cómo entran las miniaturas nuevas: la tarjeta sale de nada, viene de otra app, o la misma app abrió o
/// cerró ventanas.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Enter { Fresh, Switch, Change }

fn open(h: HWND, info: Info) {
    unsafe { let _ = KillTimer(Some(h), T_DELAY); let _ = KillTimer(Some(h), T_GRACE); }
    if info.wins.is_empty() { hide(false); return; }
    let first = with(|p| {
        let was = p.visible && p.alpha > 0.01;
        let same = was && p.info.as_ref().is_some_and(|i| i.key == info.key);
        p.armed = None;
        p.grace = false;
        p.down = None;
        let reduced = crate::deskv3::reduced();
        let mode = if !was { Enter::Fresh } else if same { Enter::Change } else { Enter::Switch };
        p.load(info, mode);
        let (tx, tb, tw, th) = p.target();
        if !was || reduced {
            // Nace en su sitio; al aparecer sube unos pocos píxeles mientras se funde
            let rise = if reduced { 0.0 } else { RISE * p.s() };
            p.cx = Spring::at(tx); p.by = Spring::at(tb + rise); p.w = Spring::at(tw); p.h = Spring::at(th);
            if !was { p.alpha = 0.0; }
        }
        p.alpha_to = 1.0;
        p.dirty = true;
        let first = !p.visible;
        p.visible = true;
        first
    }).unwrap_or(false);
    if first {
        // Primero se coloca (escondida) y se pinta, y solo entonces se enseña: si no, salía un fotograma con
        // lo último que pintó la cadena (la tarjeta de antes, en su sitio de antes)
        let r = with(|p| p.wanted()).unwrap_or_default();
        place_window(h, r, false);
        draw_now(h);
        unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    }
    kick();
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
        let (w, hh) = ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32);
        if let Some(g) = p.gpu.as_mut() {
            // La cadena solo crece: al encoger la ventana se queda como está (lo de fuera no se ve). Al
            // redimensionarla se vacía hasta el próximo Present, y si Windows componía antes salían las
            // miniaturas solas, sin la tarjeta (al dejar de moverse, p. ej. tras el fundido de la ×)
            let (bw, bh) = unsafe { g.swap.GetDesc1() }.map(|d| (d.Width, d.Height)).unwrap_or((0, 0));
            let (mut dx, mut dy) = (0.0f32, 0.0f32);
            unsafe { g.dc.GetDpi(&mut dx, &mut dy); }
            if (w > bw || hh > bh || (dx - 96.0 * s).abs() > 0.01) && !g.resize(w.max(bw), hh.max(bh), s) { p.gpu = None; }
        }
    });
}

impl Pv {
    fn s(&self) -> f32 { self.info.as_ref().map(|i| i.s).unwrap_or(1.0) }

    /// Toma las ventanas de la app: registra con Windows las que no tenía (las que ya estaban siguen con
    /// su registro y se recolocan), las que sobran pasan a irse y la tarjeta toma su tamaño nuevo.
    fn load(&mut self, info: Info, mode: Enter) {
        // (misma app: el resalte sigue en la misma ventana, aunque cambie de puesto; si no, se apagaba y se
        // volvía a encender bajo el ratón quieto)
        let keep = if mode == Enter::Change { self.hover.and_then(|i| self.thumbs.get(i)).map(|t| t.hwnd) } else { None };
        let keep_close = self.close_hover;
        let mut old = std::mem::take(&mut self.thumbs);
        if mode == Enter::Switch {
            // Otra app: lo de antes se funde donde está (va con la tarjeta) mientras entra lo nuevo
            for mut t in old.drain(..) { t.to = t.mv.at(); t.hover = 0.0; t.close = 0.0; self.ghosts.push(t); }
        }
        let mut fresh = Vec::new();
        for w in info.wins.iter().take(MAX_WINS) {
            match old.iter().position(|t| t.hwnd == w.hwnd && t.min == w.min) {
                Some(k) => { let mut t = old.remove(k); t.title = w.title.clone(); self.thumbs.push(t); fresh.push(false); }
                None => { self.thumbs.push(register(self.hwnd, w)); fresh.push(true); }
            }
        }
        // Las que ya no están: se encogen un poco y se van desde donde estaban
        for mut t in old {
            let aspect = (t.lay.plate[3] - t.lay.plate[1]) / (t.lay.plate[2] - t.lay.plate[0]).max(1.0);
            t.to = model::tile_scaled(t.mv.at(), aspect, 0.9);
            t.hover = 0.0; t.close = 0.0;
            self.ghosts.push(t);
        }
        while self.ghosts.len() > MAX_GHOSTS { let mut g = self.ghosts.remove(0); if let Some(id) = g.id.take() { unsafe { let _ = DwmUnregisterThumbnail(id); } } }
        self.hover = keep.and_then(|h| self.thumbs.iter().position(|t| t.hwnd == h));
        self.close_hover = self.hover.is_some() && keep_close;
        // (lo pulsado iba por puesto: con las miniaturas recolocadas, soltar podía cerrar o traer otra ventana)
        self.down = None;
        let work = work_area(info.anchor);
        let max_w = (work.2 - work.0) as f32 / info.s - 2.0 * EDGE;
        let aspects: Vec<f32> = self.thumbs.iter().map(|t| t.aspect).collect();
        self.lay = model::card_layout(&aspects, max_w);
        let mut n_new = 0;
        for (i, t) in self.thumbs.iter_mut().enumerate() {
            t.lay = self.lay.tiles[i];
            let at = model::tile_anchor(&t.lay, &self.lay);
            t.to = at;
            if fresh[i] {
                // Escalonadas (muy poco): al abrirse, una tras otra; si la tarjeta viene de otra app o está
                // cambiando de tamaño, cuando ya ha hecho buena parte del camino
                let aspect = (t.lay.plate[3] - t.lay.plate[1]) / (t.lay.plate[2] - t.lay.plate[0]).max(1.0);
                let wait = match mode { Enter::Fresh => 0.0, Enter::Switch => 0.05, Enter::Change => 0.09 } + n_new as f32 * model::TILE_STAGGER;
                t.mv = TileMove::new(at, aspect, model::TILE_FROM, wait);
                n_new += 1;
            }
        }
        self.info = Some(info);
        let (tx, tb, tw, th) = self.target();
        // ¿Hay una ventana detrás? Entonces el cristal no finge el fondo (como el Dock)
        let r = RECT { left: (tx - tw / 2.0) as i32, top: (tb - th) as i32, right: (tx + tw / 2.0) as i32, bottom: tb as i32 };
        self.covered = shell::covered(r);
    }

    /// Dónde debe quedar la tarjeta (centro x, borde de abajo, ancho, alto; píxeles de pantalla). Al irse,
    /// un poco más abajo (se hunde mientras se desvanece).
    fn target(&self) -> (f32, f32, f32, f32) {
        let Some(i) = &self.info else { return (0.0, 0.0, 1.0, 1.0) };
        let (w, h) = ((self.lay.w * i.s).round() as i32, (self.lay.h * i.s).round() as i32);
        // (con el Dock a un lado, la tarjeta sale a su costado)
        let (x, y) = match super::opts().edge {
            model::Edge::Bottom => model::place_card(i.anchor.0, i.anchor.1, w, h, work_area(i.anchor), (EDGE * i.s) as i32),
            e => model::place_card_side(i.anchor.0, i.anchor.1, w, h, work_area(i.anchor), (EDGE * i.s) as i32, e == model::Edge::Left),
        };
        let sink = if self.alpha_to <= 0.0 && !crate::deskv3::reduced() { SINK * i.s } else { 0.0 };
        (x as f32 + w as f32 / 2.0, (y + h) as f32 + sink, w as f32, h as f32)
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
        for t in self.thumbs.iter_mut().chain(self.ghosts.iter_mut()) { if let Some(id) = t.id.take() { unsafe { let _ = DwmUnregisterThumbnail(id); } } }
        self.ghosts.clear();
    }

    /// Avanza las animaciones. true mientras algo se mueve.
    fn step(&mut self, dt: f32) -> bool {
        use model::springs::CARD;
        let reduced = crate::deskv3::reduced();
        let (tx, tb, tw, th) = self.target();
        let mut moving = false;
        for (sp, to) in [(&mut self.cx, tx), (&mut self.by, tb), (&mut self.w, tw), (&mut self.h, th)] {
            if reduced { *sp = Spring::at(to); } else { moving |= sp.step(to, dt, CARD.0, CARD.1); }
        }
        moving |= approach(&mut self.alpha, self.alpha_to, dt, if self.alpha_to > 0.0 { 0.07 } else { 0.06 });
        for (i, t) in self.thumbs.iter_mut().enumerate() {
            moving |= t.mv.step(t.to, true, dt, reduced);
            let on = self.hover == Some(i);
            moving |= approach(&mut t.hover, if on { 1.0 } else { 0.0 }, dt, 0.05);
            moving |= approach(&mut t.close, if on && self.close_hover { 1.0 } else { 0.0 }, dt, 0.04);
            let down = self.down.is_some_and(|d| d.0 == i);
            moving |= approach(&mut t.press, if down { 1.0 } else { 0.0 }, dt, if down { 0.025 } else { 0.08 });
        }
        for g in &mut self.ghosts { moving |= g.mv.step(g.to, false, dt, reduced); if reduced { g.mv.alpha = 0.0; } }
        // Las que ya se fueron del todo, fuera (y su registro con Windows)
        self.ghosts.retain_mut(|g| {
            if g.mv.alpha > 0.002 { return true; }
            if let Some(id) = g.id.take() { unsafe { let _ = DwmUnregisterThumbnail(id); } }
            false
        });
        moving || !self.ghosts.is_empty()
    }

    /// Esquina de donde salen las miniaturas (DIP de la ventana): el centro del borde de abajo de la
    /// tarjeta, en un píxel entero (así las miniaturas de Windows, que van a píxeles enteros, y lo que se
    /// pinta alrededor caen en los mismos píxeles: no tiemblan unas respecto a otras).
    fn origin(&self) -> (f32, f32) {
        let s = self.s();
        ((self.cx.x.round() - self.win.left as f32) / s, (self.by.x.round() - self.win.top as f32) / s)
    }

    /// Tarjeta en DIP de la ventana.
    fn card_dip(&self) -> D2D_RECT_F {
        let s = self.s();
        let l = (self.cx.x - self.w.x / 2.0 - self.win.left as f32) / s;
        let t = (self.by.x - self.h.x - self.win.top as f32) / s;
        rect(l, t, l + self.w.x / s, t + self.h.x / s)
    }

    /// Una miniatura tal como está ahora (DIP desde `origin`), con su imagen en píxeles enteros.
    fn tile_now(&self, t: &Thumb) -> CardTile {
        let (x, y, w) = t.mv.at();
        let mut c = model::tile_at(&t.lay, x, y, w);
        let s = self.s();
        let (ox, oy) = self.origin();
        let px = |v: f32, o: f32| ((o + v) * s).round() / s - o;
        c.thumb = [px(c.thumb[0], ox), px(c.thumb[1], oy), px(c.thumb[2], ox), px(c.thumb[3], oy)];
        c
    }

    /// Miniatura (y si es su botón de cerrar) bajo un punto de la ventana (píxeles de su área).
    fn hit(&self, x: i32, y: i32) -> (Option<usize>, bool, bool) {
        let s = self.s();
        let card = self.card_dip();
        let (ox, oy) = self.origin();
        let (x, y) = (x as f32 / s, y as f32 / s);
        let inside = x >= card.left && x <= card.right && y >= card.top && y <= card.bottom;
        if !inside { return (None, false, inside); }
        let (lx, ly) = (x - ox, y - oy);
        let at = self.thumbs.iter().position(|t| { let p = self.tile_now(t).plate; t.mv.alpha > 0.5 && lx >= p[0] && lx <= p[2] && ly >= p[1] && ly <= p[3] });
        // (con holgura para salir: si no, en el borde se encendía y apagaba con cada píxel)
        let m = if self.close_hover && at == self.hover { 7.0 } else { 3.0 };
        let close = at.is_some_and(|i| { let c = self.tile_now(&self.thumbs[i]).close; lx >= c[0] - m && lx <= c[2] + m && ly >= c[1] - m && ly <= c[3] + m });
        (at, close, inside)
    }

    fn scene(&self) -> CardScene {
        let card = self.card_dip();
        let info = self.info.as_ref();
        let fg = info.map(|i| i.fg).unwrap_or(0);
        let still = self.cx.v == 0.0 && self.by.v == 0.0 && self.w.v == 0.0 && self.h.v == 0.0;
        let view = |t: &Thumb, hover: f32| TileView {
            lay: self.tile_now(t), title: t.title.trim().to_string(), icon: info.and_then(|i| i.icon.clone()),
            hover, active: t.hwnd == fg, live: t.live, alpha: t.mv.alpha, close_k: t.close, press: t.press,
            still: still && t.mv.x.v == 0.0 && t.mv.y.v == 0.0 && t.mv.w.v == 0.0,
        };
        // (las que se van, debajo)
        let mut tiles: Vec<TileView> = self.ghosts.iter().map(|g| view(g, 0.0)).collect();
        for (i, t) in self.thumbs.iter().enumerate() { let _ = i; tiles.push(view(t, t.hover)); }
        CardScene { card, origin: self.origin(), light: self.light_k >= 0.5, covered: self.covered, alpha: self.alpha, clear: self.clear_k, tiles }
    }

    /// Mueve las miniaturas de Windows a su sitio (en este mismo fotograma) con la opacidad de cada una.
    /// `painted`: false si el marco de este fotograma no se pudo pintar; entonces se esconden (si no, salía
    /// un instante la imagen de Windows sola, sin la tarjeta alrededor).
    fn place_thumbs(&self, painted: bool) {
        let s = self.s();
        let (ox, oy) = self.origin();
        for t in self.ghosts.iter().chain(&self.thumbs) {
            let Some(id) = t.id else { continue };
            let k = (self.alpha * t.mv.alpha).clamp(0.0, 1.0);
            let r = self.tile_now(t).thumb;
            let dest = RECT { left: ((ox + r[0]) * s).round() as i32, top: ((oy + r[1]) * s).round() as i32, right: ((ox + r[2]) * s).round() as i32, bottom: ((oy + r[3]) * s).round() as i32 };
            let op = (k * 255.0).round() as u8;
            let vis = painted && t.live && k > 0.01;
            // (igual que lo de antes: no se le dice nada; decírselo en cada fotograma de una animación que
            // no la mueve, como el fundido de la ×, hacía que Windows la recompusiera a destiempo)
            if t.sent.get() == Some((dest, op, vis)) { continue; }
            t.sent.set(Some((dest, op, vis)));
            let mut pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: dest, opacity: op, fVisible: vis.into(), fSourceClientAreaOnly: false.into(), ..Default::default()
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
    let blank = CardTile { plate: [0.0, 0.0, 1.0, 1.0], title: [0.0; 4], close: [0.0; 4], thumb: [0.0; 4] };
    let f = source(dest, w.hwnd, w.min);
    Thumb { hwnd: w.hwnd, title: w.title.clone(), min: w.min, id: f.id, src: f.src, aspect: f.aspect, live: f.live,
        lay: blank, mv: TileMove::new((0.0, 0.0, 1.0), 1.0, 1.0, 0.0), to: (0.0, 0.0, 1.0), hover: 0.0, close: 0.0, press: 0.0, sent: std::cell::Cell::new(None) }
}

/// Una miniatura de Windows registrada (invisible hasta colocarla): su id, el recorte de la ventana sin
/// el borde invisible, su forma y si Windows da imagen. También la usa el Alt+Tab.
pub(super) struct Source { pub id: Option<isize>, pub src: Option<RECT>, pub aspect: f32, pub live: bool }

pub(super) fn source(dest: HWND, hwnd: isize, min: bool) -> Source {
    let src = HWND(hwnd as _);
    let mut t = Source { id: None, src: None, aspect: 16.0 / 10.0, live: false };
    let w = Win { hwnd, exe: String::new(), aumid: None, title: String::new(), min };
    unsafe {
        let Ok(id) = DwmRegisterThumbnail(dest, src) else { return t };
        t.id = Some(id);
        // (registrada pero invisible hasta que se coloque en el fotograma: no sale un instante en 0,0)
        let hide = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE, fVisible: false.into(), ..Default::default() };
        let _ = DwmUpdateThumbnailProperties(id, &hide);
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

/// Pinta la tarjeta: la placa de cristal del Dock (o, en el estilo transparente, solo la sombra leve de
/// la barra detrás de cada miniatura), y en cada miniatura su resalte al pasar el ratón, el icono de la
/// app y el título, la × (al pasar por encima) o el punto de acento de la ventana activa, y el hueco de
/// la imagen (la imagen en vivo la pone Windows encima; si no hay, el icono en grande).
pub(super) fn draw_card(rt: &ID2D1RenderTarget, s: f32, res: &paint::Res, sc: &CardScene, glass: Option<&ID2D1Brush>) {
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let px = 1.0 / s;
    let Some((title_f, small_f)) = formats(&res.dw) else { return };
    let clear = sc.clear.clamp(0.0, 1.0);
    unsafe {
        popup::push_alpha(rt, sc.alpha);
        if clear < 0.999 {
            popup::push_alpha(rt, 1.0 - clear);
            paint::plate(rt, res, s, sc.card, model::CARD_RADIUS, sc.light, sc.covered, glass);
            rt.PopLayer();
        }
        let (ox, oy) = sc.origin;
        let off = |r: [f32; 4]| rect(ox + r[0], oy + r[1], ox + r[2], oy + r[3]);
        let inner_r = model::CARD_RADIUS - model::CARD_PAD;
        // (Transparente: sin sombra de fondo detrás de las miniaturas; el título lleva la suya)
        for t in &sc.tiles {
            if t.alpha < 0.004 { continue; }
            let layer = t.alpha < 0.999;
            if layer { popup::push_alpha(rt, t.alpha); }
            // Quieta, en píxeles enteros (icono y texto nítidos); moviéndose, sin redondear: si no, iban a
            // saltos de un píxel respecto a su caja
            let sn = |v: f32| if t.still { p.snap(v) } else { v };
            let pr = off(t.lay.plate);
            // Pulsada: el resalte un poco más fuerte
            paint::well(rt, res, s, pr, inner_r, sc.light, (t.hover * (1.0 + 0.6 * t.press) + 0.25 * clear * t.hover).min(1.6));
            let tr = off(t.lay.title);
            let cyy = (tr.top + tr.bottom) / 2.0;
            // Icono de la app (16 DIP)
            let ix = sn(tr.left);
            let iy = sn(cyy - 8.0);
            let icon_r = rect(ix, iy, ix + 16.0, iy + 16.0);
            if let (Some(b), Some(dc)) = (&t.icon, &dc) { dc.DrawBitmap(b, Some(&icon_r), 1.0, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None); }
            // Título (se corta con «…»; deja sitio a la ×). Sin placa, con la sombra de texto de la barra
            let cr = off(t.lay.close);
            let text_l = icon_r.right + 7.0;
            let text_r = cr.left - 4.0;
            let title = if t.title.is_empty() { i18n::t("Sin título").to_string() } else { t.title.clone() };
            let wide: Vec<u16> = title.encode_utf16().collect();
            if let Ok(lay) = res.dw.CreateTextLayout(&wide, &title_f, (text_r - text_l).max(10.0), tr.bottom - tr.top) {
                if clear > 0.001 {
                    // (la sombra del texto de la barra: oscura bajo tinta blanca, un halo claro bajo tinta oscura)
                    let sh = if sc.light { rgba(1.0, 1.0, 1.0, 0.08 * clear) } else { rgba(0.0, 0.0, 0.0, 0.26 * clear) };
                    rt.DrawTextLayout(Vector2 { X: sn(text_l), Y: tr.top + px }, &lay, &p.brush(sh), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                rt.DrawTextLayout(Vector2 { X: sn(text_l), Y: tr.top }, &lay, &p.brush(ink(sc.light, 0.90 + 0.06 * clear)), D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            let (ccx, ccy) = ((cr.left + cr.right) / 2.0, (cr.top + cr.bottom) / 2.0);
            if t.hover > 0.02 {
                // Cerrar: un círculo de tinta con la ×; pasa a rojo del sistema (fundido) bajo el ratón y se
                // oscurece al pulsarla
                let k = t.hover;
                let c = t.close_k.clamp(0.0, 1.0);
                let red = if sc.light { rgba(1.0, 0.231, 0.188, 1.0) } else { rgba(1.0, 0.271, 0.227, 1.0) };
                let base = ink(sc.light, (0.10 + 0.08 * clear) * k);
                let mixc = |a: f32, b: f32| a + (b - a) * c;
                let dark = 1.0 - 0.18 * t.press * c;
                // (mezclado premultiplicado: sin eso, a mitad del fundido salía la tinta blanca casi opaca
                // teñida de rosa, un destello claro antes del rojo)
                let a = mixc(base.a, k);
                let pm = |x: f32, y: f32| if a > 0.0 { mixc(x * base.a, y * red.a * k) / a } else { x };
                let fill = D2D1_COLOR_F { r: pm(base.r, red.r) * dark, g: pm(base.g, red.g) * dark, b: pm(base.b, red.b) * dark, a };
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: 9.0, radiusY: 9.0 }, &p.brush(fill));
                let xi = ink(sc.light, 0.78 * k);
                let xa = mixc(xi.a, k);
                let xm = |x: f32| if xa > 0.0 { mixc(x * xi.a, k) / xa } else { x };
                let xc = D2D1_COLOR_F { r: xm(xi.r), g: xm(xi.g), b: xm(xi.b), a: xa };
                let d = 3.4;
                rt.DrawLine(Vector2 { X: ccx - d, Y: ccy - d }, Vector2 { X: ccx + d, Y: ccy + d }, &p.brush(xc), 1.4, None);
                rt.DrawLine(Vector2 { X: ccx - d, Y: ccy + d }, Vector2 { X: ccx + d, Y: ccy - d }, &p.brush(xc), 1.4, None);
            }
            if t.active && t.hover < 0.98 {
                // La ventana activa: un punto de acento, lo único con color de la tarjeta
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ccx, Y: ccy }, radiusX: 3.0, radiusY: 3.0 }, &p.brush(profiles::accent(1.0 - t.hover)));
            }
            // El hueco de la imagen (ya en píxeles enteros: los mismos que la miniatura de Windows)
            let th = off(t.lay.thumb);
            if t.live {
                // Un filo de 1 px alrededor de la imagen en vivo (para que no se funda con el cristal)
                rt.DrawRectangle(&rect(th.left - px / 2.0, th.top - px / 2.0, th.right + px / 2.0, th.bottom + px / 2.0), &p.brush(ink(sc.light, 0.12)), px, None);
            } else {
                let full = rect(pr.left + 6.0, tr.bottom, pr.right - 6.0, pr.bottom - model::CARD_PAD);
                rt.FillRoundedRectangle(&rrect(full, inner_r - 4.0), &p.brush(ink(sc.light, 0.07 + 0.05 * clear)));
                let (mx, my) = ((full.left + full.right) / 2.0, (full.top + full.bottom) / 2.0 - 8.0);
                if let (Some(b), Some(dc)) = (&t.icon, &dc) {
                    let q = rect(sn(mx - 20.0), sn(my - 20.0), sn(mx - 20.0) + 40.0, sn(my - 20.0) + 40.0);
                    dc.DrawBitmap(b, Some(&q), 0.9, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None);
                }
                let cap: Vec<u16> = i18n::t("Minimizada").encode_utf16().collect();
                if let Ok(lay) = res.dw.CreateTextLayout(&cap, &small_f, full.right - full.left, 18.0) {
                    let _ = lay.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                    rt.DrawTextLayout(Vector2 { X: full.left, Y: my + 24.0 }, &lay, &p.brush(ink(sc.light, 0.55 + 0.15 * clear)), D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            if layer { rt.PopLayer(); }
        }
        rt.PopLayer();
    }
}

/// Pinta la tarjeta tal como está (sin avanzar) y coloca las miniaturas de Windows. false si no se pudo.
fn paint_now(p: &mut Pv) -> bool {
    let s = p.s();
    if p.gpu.is_none() { p.gpu = desk::make_target_s(p.hwnd, s); }
    let Some(gpu) = p.gpu.clone() else { p.place_thumbs(false); return false };
    let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { p.place_thumbs(false); return false };
    let sc = p.scene();
    let (w, hh) = ((p.win.right - p.win.left) as f32 / s, (p.win.bottom - p.win.top) as f32 / s);
    let wall = if p.covered { None } else { fondo::under_rt(&rt, s, Some(p.hwnd)) };
    let lk = p.light_k;
    let mut ok = true;
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let glass = p.res.glass.brush(&rt, s, w, hh, sc.card, model::CARD_RADIUS, wall.as_ref());
        if lk <= 0.0 || lk >= 1.0 {
            draw_card(&rt, s, &p.res, &CardScene { light: lk >= 1.0, ..sc }, glass.as_ref());
        } else {
            // Cambio de tema: la de antes saliendo y la nueva entrando
            let a = sc.alpha;
            draw_card(&rt, s, &p.res, &CardScene { light: false, alpha: a * (1.0 - lk), ..sc }, glass.as_ref());
            let sc2 = p.scene();
            draw_card(&rt, s, &p.res, &CardScene { light: true, alpha: a * lk, ..sc2 }, glass.as_ref());
        }
        if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { p.gpu = None; ok = false; }
    }
    // (en el mismo fotograma que su marco: Windows compone las dos cosas juntas en el refresco siguiente)
    p.place_thumbs(ok);
    ok
}

/// Deja la cadena vacía (transparente): al volver a enseñarse no sale lo último que se pintó.
fn clear_now(p: &mut Pv) {
    let Some(gpu) = p.gpu.clone() else { return };
    let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { return };
    unsafe {
        rt.BeginDraw();
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { p.gpu = None; }
    }
}

/// Pinta ya (al enseñarse por primera vez).
fn draw_now(_h: HWND) { with(|p| { p.dirty = !paint_now(p); }); }

/// Un fotograma, al latido del Dock (`dt`: el mismo paso que el Dock): avanza, coloca la ventana si hace
/// falta, pinta, mueve las miniaturas y, si ya se fue del todo, la esconde y suelta las miniaturas. true
/// mientras algo se mueve.
pub(super) fn frame(dt: f32) -> bool {
    let Some((h, moving, want, fit, dirty)) = with(|p| {
        if !p.visible { return None; }
        let moving = p.step(dt);
        if p.in_card && moving {
            // Las miniaturas se recolocan bajo el ratón quieto (se cerró o se abrió una ventana): lo de debajo
            // se mira otra vez, que no llega WM_MOUSEMOVE (si no, el resalte se quedaba en una que se fue)
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt).is_ok() && ScreenToClient(p.hwnd, &mut pt).as_bool() } {
                let (at, close, _) = p.hit(pt.x, pt.y);
                if at != p.hover || close != p.close_hover { p.hover = at; p.close_hover = close; p.dirty = true; }
            }
        }
        let want = p.wanted();
        let cur = p.win;
        // La ventana crece al momento para que quepa el viaje; encoge cuando ya se ha quedado quieta
        let inside = want.left >= cur.left && want.top >= cur.top && want.right <= cur.right && want.bottom <= cur.bottom;
        Some((p.hwnd, moving, want, inside && (moving || want == cur), std::mem::take(&mut p.dirty)))
    }).flatten() else { return false };
    super::registro(|| with(|p| format!("vista dt={:.3} alfa={:.3} cx={:.2} w={:.2} miniaturas={} yendose={}", dt * 1000.0, p.alpha, p.cx.x, p.w.x, p.thumbs.len(), p.ghosts.len())).unwrap_or_default());
    if !fit {
        // Si se mueve su esquina estando a la vista, se espera a que Windows acabe de componer: así el
        // cambio de sitio, el fotograma nuevo y las miniaturas (que van respecto a esa esquina) caen en el
        // mismo refresco. Si no, a veces salía uno con lo de antes corrido o solo las miniaturas.
        let cur = with(|p| p.win).unwrap_or_default();
        if (want.left != cur.left || want.top != cur.top) && unsafe { IsWindowVisible(h).as_bool() } { unsafe { let _ = DwmFlush(); } }
        place_window(h, want, false);
    }
    let done = with(|p| {
        if p.alpha <= 0.0 && p.alpha_to <= 0.0 { return true; }
        if moving || dirty || !fit { if !paint_now(p) { p.dirty = true; } }
        false
    }).unwrap_or(false);
    if done { gone(h); return false; }
    moving || with(|p| p.dirty).unwrap_or(false)
}

/// Ya no se ve: la cadena vacía, fuera las miniaturas y la ventana, y aviso al Dock.
fn gone(h: HWND) {
    let Some(owner) = with(|p| { clear_now(p); p.unregister(); p.visible = false; p.info = None; p.thumbs.clear(); p.in_card = false; p.hover = None; p.close_hover = false; p.owner }) else { return };
    unsafe {
        let _ = ShowWindow(h, SW_HIDE);
        let _ = PostMessageW(Some(owner), WM_DOCK_PVGONE, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_PAINT => {
                // (se pinta en el latido del Dock, no aquí a destiempo)
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                kick();
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCHITTEST => {
                // Solo la tarjeta recoge el ratón; su sombra lo deja pasar al Dock de debajo (es del mismo
                // hilo: ahí HTTRANSPARENT sí funciona), que así no pierde la parte de arriba de los iconos
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(h, &mut pt);
                let inside = with(|p| { let s = p.s(); let c = p.card_dip(); let (x, y) = (pt.x as f32 / s, pt.y as f32 / s); x >= c.left && x <= c.right && y >= c.top && y <= c.bottom }).unwrap_or(true);
                LRESULT(if inside { HTCLIENT as isize } else { HTTRANSPARENT as isize })
            }
            WM_TIMER => {
                let _ = KillTimer(Some(h), wp.0);
                match wp.0 {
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
                    if c { kick(); }
                }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                let start = with(|p| { p.in_card = false; p.hover = None; p.close_hover = false; p.down = None; let was = p.grace; p.grace = true; !was && p.alpha_to > 0.0 }).unwrap_or(false);
                if start { SetTimer(Some(h), T_GRACE, model::PREVIEW_GRACE, None); }
                kick();
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                // Menú de una miniatura: minimizar, maximizar o restaurar, y cerrar
                let (x, y) = xy();
                let w = with(|p| p.hit(x, y).0.and_then(|i| p.thumbs.get(i).map(|t| t.hwnd))).flatten();
                if let Some(w) = w {
                    use super::MAct;
                    let t = |s: &'static str| crate::i18n::t(s).to_string();
                    let zoomed = IsZoomed(HWND(w as _)).as_bool();
                    let items = vec![
                        (t("Minimizar"), false, true, Some(MAct::Min(w))),
                        (t(if zoomed { "Restaurar" } else { "Maximizar" }), false, true, Some(MAct::Max(w))),
                        (String::new(), false, false, None),
                        (t("Cerrar"), false, true, Some(MAct::Shut(w))),
                    ];
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    match super::popup_menu(&items, pt) {
                        Some(MAct::Min(w)) => { hide(true); shell::minimize(w); super::poke(); }
                        Some(MAct::Max(w)) => { hide(true); let _ = ShowWindow(HWND(w as _), if zoomed { SW_RESTORE } else { SW_MAXIMIZE }); shell::activate(w); super::poke(); }
                        Some(MAct::Shut(w)) => { shell::close(w); super::poke(); }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN | WM_MBUTTONDOWN => {
                let (x, y) = xy();
                with(|p| { let (at, close, _) = p.hit(x, y); p.down = at.map(|i| (i, close || msg == WM_MBUTTONDOWN)); });
                kick();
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
                kick();
                match act {
                    // Cerrar: la ventana recibe WM_CLOSE (puede preguntar si guardar); la tarjeta se pone al
                    // día cuando de verdad se cierra (la miniatura se encoge y se va, las demás se recolocan)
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
