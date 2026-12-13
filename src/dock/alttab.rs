//! Alt+Tab propio, con el cristal del Dock: un panel centrado en la pantalla de la ventana activa con
//! una fila de miniaturas EN VIVO (las compone Windows con `DwmRegisterThumbnail`, como la vista previa
//! del Dock) o de iconos grandes, la elegida resaltada con el hueco de cristal y su título debajo.
//! Alt+Tab avanza, Alt+Mayús+Tab retrocede (y las flechas), soltar Alt (o Intro) trae la elegida, Esc
//! cancela y un clic elige. Orden: el de Windows (Z, la más reciente primero). Alt + la tecla de encima
//! de Tab: solo las ventanas de la app activa. Si se suelta Alt enseguida, cambia sin enseñar el panel
//! (como en macOS).
//!
//! APAGADO de serie (`alt_tab = si` en config.ini, desde Configuración → Atajos de teclado). Apagado no hay
//! ningún gancho. Encendido, un gancho de teclado de bajo nivel (`WH_KEYBOARD_LL`) en su propio hilo, que
//! no hace más que mirar la tecla y, a lo sumo, dejar un mensaje: no espera a nada ni a nadie (Windows
//! quita los ganchos que tardan). Fuera de Alt+Tab no se traga ninguna tecla (`alttab_model::Teclas`).
//! Si la interfaz de Glassbar se cuelga, el gancho lo ve (`IsHungAppWindow`) y deja Alt+Tab a Windows; si
//! Glassbar se cierra o cae, Windows quita el gancho solo. Con una app de administrador delante, Windows
//! no llama al gancho (aislamiento de integridad): sale el Alt+Tab de Windows, que es lo correcto.
//!
//! La lógica (teclas, orden, disposición) está en `alttab_model`, con pruebas. `MACBAR_ALTTABSHOT=<carpeta>`
//! (con `MACBAR_DEMO=1`) pinta el panel fuera de pantalla con ventanas de mentira (`shot`).

use super::*;
use super::alttab_model::{self as am, Disp, Ev, Orden, Teclas, Ventana, Vista};
use crate::desk::Gpu;
use std::sync::atomic::{AtomicIsize, AtomicU32};
use windows::core::Interface;

/// Órdenes del gancho a la ventana del selector (WPARAM: `Orden::codigo`).
const WM_ALTTAB: u32 = WM_USER + 70;
/// Al hilo del gancho: inyectar la tecla de máscara (fuera del propio gancho).
const WM_MASCARA: u32 = WM_USER + 71;
const T_ALT: usize = 1;
const T_ENSENAR: usize = 2;
const T_ANIM: usize = 3;
/// Si se suelta Alt antes de esto, se cambia sin enseñar el panel (ms).
const RETRASO: u32 = 110;
/// Hueco alrededor del panel dentro de su ventana (su sombra), DIP.
const SOMBRA: f32 = 26.0;
const MAX_VENTANAS: usize = 60;
/// Tecla sin asignar que se inyecta al abrir: así, al soltar Alt, la ventana de delante no cree que se
/// pulsó Alt sola (abriría su menú). La misma que usa AutoHotkey.
const VK_MASCARA: u16 = 0xE8;

/// Ventana del selector (0: apagado) y hilo del gancho (0: sin gancho).
static VENTANA: AtomicIsize = AtomicIsize::new(0);
static HILO: AtomicU32 = AtomicU32::new(0);
static MISMA_APP: AtomicBool = AtomicBool::new(true);

// ---------------------------------------------------------------- opciones (config.ini)
pub(crate) fn activo() -> bool { sys::config_value("alt_tab").is_some_and(|v| v.eq_ignore_ascii_case("si")) }
pub(crate) fn vista() -> Vista {
    if sys::config_value("alt_tab_vista").is_some_and(|v| v.eq_ignore_ascii_case("iconos")) { Vista::Iconos } else { Vista::Miniaturas }
}
pub(crate) fn misma_app() -> bool { !sys::config_value("alt_tab_misma_app").is_some_and(|v| v.eq_ignore_ascii_case("no")) }

/// Enciende o apaga (y lo guarda). Desde el hilo de la interfaz.
pub(crate) fn set_activo(on: bool) {
    sys::set_config_value("alt_tab", if on { "si" } else { "no" });
    if on { encender(); } else { apagar(); }
}
pub(crate) fn set_vista(v: Vista) { sys::set_config_value("alt_tab_vista", if v == Vista::Iconos { "iconos" } else { "miniaturas" }); }
pub(crate) fn set_misma_app(on: bool) {
    sys::set_config_value("alt_tab_misma_app", if on { "si" } else { "no" });
    MISMA_APP.store(on, Ordering::Relaxed);
}

/// Al arrancar (hilo de la interfaz): solo si está encendido.
pub fn start() { if activo() { encender(); } }

fn encender() {
    MISMA_APP.store(misma_app(), Ordering::Relaxed);
    if ventana().is_none() { return; }
    if HILO.load(Ordering::Relaxed) != 0 { return; }
    let _ = std::thread::Builder::new().name("alt-tab".into()).stack_size(256 * 1024).spawn(hilo_gancho);
}

fn apagar() {
    let tid = HILO.swap(0, Ordering::Relaxed);
    if tid != 0 { unsafe { let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)); } }
    cerrar();
    let h = VENTANA.swap(0, Ordering::Relaxed);
    SEL.with(|s| { if let Some(mut st) = s.borrow_mut().take() { st.soltar(); } });
    if h != 0 { unsafe { let _ = DestroyWindow(HWND(h as _)); } }
}

// ---------------------------------------------------------------- el gancho (su propio hilo)
thread_local! { static TECLAS: std::cell::Cell<Teclas> = const { std::cell::Cell::new(Teclas::nueva()) }; }

fn hilo_gancho() {
    unsafe {
        // (la cola de mensajes antes de anunciarse: si no, el WM_QUIT de `apagar` se podía perder)
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let tid = GetCurrentThreadId();
        if HILO.compare_exchange(0, tid, Ordering::Relaxed, Ordering::Relaxed).is_err() { return; }
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(gancho), None, 0) else { let _ = HILO.compare_exchange(tid, 0, Ordering::Relaxed, Ordering::Relaxed); return };
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.0.is_null() && msg.message == WM_MASCARA { sys::combo(&[VIRTUAL_KEY(VK_MASCARA)]); continue; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(h);
        let _ = HILO.compare_exchange(tid, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// Lo mínimo: decidir con `Teclas` y, si hay algo que pedir, dejar un mensaje. Nunca espera.
unsafe extern "system" fn gancho(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let m = wp.0 as u32;
            let ev = Ev {
                tecla: am::tecla(k.vkCode, k.scanCode),
                abajo: m == WM_KEYDOWN || m == WM_SYSKEYDOWN,
                alt: k.flags.0 & LLKHF_ALTDOWN.0 != 0,
                shift: GetAsyncKeyState(VK_SHIFT.0 as i32) < 0,
                inyectada: k.flags.0 & LLKHF_INJECTED.0 != 0,
            };
            let dest = VENTANA.load(Ordering::Relaxed);
            let permitido = dest != 0 && !IsHungAppWindow(HWND(dest as _)).as_bool();
            let mut t = TECLAS.with(|c| c.get());
            let (mut tragar, orden) = t.paso(ev, permitido, MISMA_APP.load(Ordering::Relaxed));
            if orden != Orden::Nada {
                let ok = dest != 0 && PostMessageW(Some(HWND(dest as _)), WM_ALTTAB, WPARAM(orden.codigo()), LPARAM(0)).is_ok();
                if matches!(orden, Orden::Abrir { .. }) {
                    if ok { let _ = PostThreadMessageW(GetCurrentThreadId(), WM_MASCARA, WPARAM(0), LPARAM(0)); }
                    // (si no se pudo avisar, Alt+Tab es de Windows)
                    else { t = Teclas::default(); tragar = false; }
                }
            }
            TECLAS.with(|c| c.set(t));
            if tragar { return LRESULT(1); }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

// ---------------------------------------------------------------- el selector (hilo de la interfaz)
/// Una casilla: su ventana, la miniatura de Windows (si la hay), el icono de su app y lo último que se
/// le dijo a Windows de la miniatura.
struct Casilla { v: Ventana, fuente: Option<preview::Source>, icono: Option<ID2D1Bitmap>, enviado: Option<(RECT, u8, bool)> }

struct Sel {
    hwnd: HWND,
    gpu: Option<Gpu>,
    res: paint::Res,
    casillas: Vec<Casilla>,
    disp: Disp,
    vista: Vista,
    sel: usize,
    fg: isize,
    s: f32,
    /// Ventana (píxeles de pantalla) y panel (DIP dentro de ella)
    win: RECT,
    panel: D2D_RECT_F,
    abierto: bool,
    visible: bool,
    alpha: f32,
    /// El resalte (DIP del panel): se desliza de una casilla a otra
    marca: [f32; 4],
    light: bool,
    covered: bool,
    /// El ratón al abrir: hasta que se mueva de verdad, no cambia la elegida (al aparecer el panel bajo el
    /// ratón quieto llega un WM_MOUSEMOVE)
    raton0: POINT,
    t0: Instant,
}

impl Sel {
    fn soltar(&mut self) {
        for c in &mut self.casillas { if let Some(id) = c.fuente.as_mut().and_then(|f| f.id.take()) { unsafe { let _ = DwmUnregisterThumbnail(id); } } }
        self.casillas.clear();
    }
    fn objetivo(&self) -> [f32; 4] { self.disp.casillas.get(self.sel).copied().unwrap_or([0.0; 4]) }
}

thread_local! {
    static SEL: RefCell<Option<Sel>> = const { RefCell::new(None) };
    /// Iconos ya sacados (BGRA premultiplicado, por origen y lado): pedirlos al shell no es gratis
    static ICONOS: RefCell<HashMap<(String, u32), Option<Vec<u8>>>> = RefCell::new(HashMap::new());
    static CACHE: RefCell<shell::WinCache> = RefCell::new(shell::WinCache::default());
}

fn with<R>(f: impl FnOnce(&mut Sel) -> R) -> Option<R> { SEL.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

fn ventana() -> Option<HWND> {
    let h = VENTANA.load(Ordering::Relaxed);
    if h != 0 { return Some(HWND(h as _)); }
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class = w!("GlassbarAltTab");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, class, w!("Glassbar Alt+Tab"), WS_POPUP, 0, 0, 1, 1, None, None, Some(hinst.into()), None).ok()?;
        let corner: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as _, 4);
        let no_border: u32 = 0xFFFF_FFFE;
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &no_border as *const _ as _, 4);
        SEL.with(|p| *p.borrow_mut() = Some(Sel {
            hwnd: h, gpu: None, res: paint::Res::new(), casillas: Vec::new(), disp: am::disponer(1, Vista::Iconos, 1.0, 1.0), vista: Vista::Miniaturas,
            sel: 0, fg: 0, s: 1.0, win: RECT::default(), panel: rect(0.0, 0.0, 1.0, 1.0), abierto: false, visible: false, alpha: 0.0, marca: [0.0; 4],
            light: false, covered: true, raton0: POINT::default(), t0: Instant::now(),
        }));
        VENTANA.store(h.0 as isize, Ordering::Relaxed);
        Some(h)
    }
}

/// Origen del icono de una ventana para el shell (como el Dock): su AUMID o su ejecutable.
fn origen(w: &Win) -> (String, Option<String>) {
    match &w.aumid { Some(a) => (format!("shell:AppsFolder\\{a}"), (!w.exe.is_empty()).then(|| w.exe.clone())), None => (w.exe.clone(), None) }
}

fn icono(rt: &ID2D1RenderTarget, src: &(String, Option<String>), px: u32) -> Option<ID2D1Bitmap> {
    let raw = ICONOS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 200 { c.clear(); }
        c.entry((src.0.clone(), px)).or_insert_with(|| shell::icon(&src.0, px).or_else(|| src.1.as_deref().and_then(|s| shell::icon(s, px)))).clone()
    })?;
    unsafe {
        let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        rt.CreateBitmap(D2D_SIZE_U { width: px, height: px }, Some(raw.as_ptr() as _), px * 4, &bp).ok()
    }
}

/// Monitor de la ventana activa (o del ratón): su área de trabajo y su escala.
fn pantalla(fg: isize) -> ((i32, i32, i32, i32), f32) {
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    unsafe {
        let hm = if fg != 0 { MonitorFromWindow(HWND(fg as _), MONITOR_DEFAULTTONEAREST) } else {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST)
        };
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(hm, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let r = mi.rcWork;
        ((r.left, r.top, r.right, r.bottom), dx as f32 / 96.0)
    }
}

/// Abre el selector con las ventanas de ahora (o, si ya está abierto, avanza).
fn abrir(atras: bool, misma: bool) {
    let Some(h) = ventana() else { return };
    if with(|p| p.abierto).unwrap_or(false) { mover(!atras); return; }
    let wins = CACHE.with(|c| shell::snapshot(&mut c.borrow_mut()));
    let fg = shell::foreground();
    let origenes: HashMap<isize, (String, Option<String>)> = wins.iter().map(|w| (w.hwnd, origen(w))).collect();
    let lista: Vec<Ventana> = wins.iter().map(|w| Ventana { hwnd: w.hwnd, app: model::group_key(w), titulo: w.title.trim().to_string(), min: w.min }).collect();
    let lista = am::ordenar(lista, fg, misma, MAX_VENTANAS);
    if lista.is_empty() { return; }
    let primera = lista[0].hwnd == fg;
    let vista = vista();
    let (area, s) = pantalla(fg);
    let disp = am::disponer(lista.len(), vista, (area.2 - area.0) as f32 / s, (area.3 - area.1) as f32 / s);
    let n = disp.n().min(lista.len());
    let Some(sel) = am::inicial(n, primera, atras) else { return };
    let (l, t, r, b) = am::centrar(area, disp.w, disp.h, s);
    let m = (SOMBRA * s).round() as i32;
    let win = RECT { left: l - m, top: t - m, right: r + m, bottom: b + m };
    unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), win.left, win.top, win.right - win.left, win.bottom - win.top, SWP_NOACTIVATE | SWP_HIDEWINDOW); }
    let mut raton0 = POINT::default();
    unsafe { let _ = GetCursorPos(&mut raton0); }
    let covered = shell::covered(RECT { left: l, top: t, right: r, bottom: b });
    with(|p| {
        p.soltar();
        p.s = s;
        p.win = win;
        let mg = SOMBRA;
        p.panel = rect(mg, mg, mg + disp.w, mg + disp.h);
        // El lienzo: nuevo, o del tamaño de ahora (crece y encoge con el panel)
        let (pw, ph) = ((win.right - win.left).max(1) as u32, (win.bottom - win.top).max(1) as u32);
        if let Some(g) = p.gpu.as_mut() { if !g.resize(pw, ph, s) { p.gpu = None; } }
        if p.gpu.is_none() { p.gpu = desk::make_target_s(h, s); }
        let rt = p.gpu.as_ref().and_then(|g| g.dc.cast::<ID2D1RenderTarget>().ok());
        let lado_ic = match vista { Vista::Iconos => (disp.casillas[0][2] - disp.casillas[0][0]) * 0.70, Vista::Miniaturas => 64.0 };
        let px = (lado_ic * s).ceil().clamp(16.0, 256.0) as u32;
        p.casillas = lista.into_iter().take(n).map(|v| {
            let fuente = (vista == Vista::Miniaturas).then(|| preview::source(h, v.hwnd, v.min));
            let icono = rt.as_ref().and_then(|rt| origenes.get(&v.hwnd).and_then(|o| icono(rt, o, px)));
            Casilla { v, fuente, icono, enviado: None }
        }).collect();
        p.disp = disp;
        p.vista = vista;
        p.sel = sel;
        p.fg = fg;
        p.marca = p.objetivo();
        p.abierto = true;
        p.visible = false;
        p.alpha = 0.0;
        p.light = popup::light_theme();
        p.covered = covered;
        p.raton0 = raton0;
        p.t0 = Instant::now();
    });
    unsafe {
        SetTimer(Some(h), T_ENSENAR, RETRASO, None);
        // Por si se pierde el soltar de Alt: se mira cada poco si sigue pulsada
        SetTimer(Some(h), T_ALT, 40, None);
    }
}

fn mover(adelante: bool) {
    let abierto = with(|p| {
        if !p.abierto { return false; }
        let n = p.casillas.len();
        p.sel = am::mover(p.sel, n, adelante);
        if crate::deskv3::reduced() { p.marca = p.objetivo(); }
        true
    }).unwrap_or(false);
    if !abierto { abrir(!adelante, false); return; }
    animar();
}

/// Trae la elegida (y cierra).
fn elegir() {
    let Some((w, fg, min)) = with(|p| p.abierto.then(|| p.casillas.get(p.sel).map(|c| (c.v.hwnd, p.fg, c.v.min))).flatten()).flatten() else { return };
    cerrar();
    if w != fg || min { shell::activate(w); super::poke(); }
}

/// Cierra de golpe (sin fundido: como en macOS, desaparece al soltar).
fn cerrar() {
    let Some(h) = with(|p| { p.soltar(); p.abierto = false; p.visible = false; p.alpha = 0.0; p.hwnd }) else { return };
    unsafe {
        for t in [T_ALT, T_ENSENAR, T_ANIM] { let _ = KillTimer(Some(h), t); }
        let _ = ShowWindow(h, SW_HIDE);
    }
}

fn animar() {
    if let Some(h) = with(|p| p.visible.then_some(p.hwnd)).flatten() {
        unsafe { SetTimer(Some(h), T_ANIM, 15, None); }
        pintar();
    }
}

/// Avanza el fundido y el resalte. true mientras algo se mueve.
fn paso(p: &mut Sel, dt: f32) -> bool {
    let reduced = crate::deskv3::reduced();
    let mut moving = false;
    if reduced { p.alpha = 1.0; } else { moving |= model::approach(&mut p.alpha, 1.0, dt, 0.045); }
    let to = p.objetivo();
    for i in 0..4 {
        if reduced { p.marca[i] = to[i]; } else { moving |= model::approach(&mut p.marca[i], to[i], dt, 0.035); }
    }
    moving
}

fn escena(p: &Sel) -> Escena {
    let (ox, oy) = (p.panel.left, p.panel.top);
    let off = |r: [f32; 4]| rect(ox + r[0], oy + r[1], ox + r[2], oy + r[3]);
    let casillas = p.casillas.iter().zip(&p.disp.casillas).map(|(c, caja)| {
        let aspecto = c.fuente.as_ref().map(|f| f.aspect).unwrap_or(1.6);
        let (img, ic) = am::interior(*caja, p.vista, p.disp.k, aspecto);
        CasillaV { img: off(img), icono_r: off(ic), icono: c.icono.clone(), viva: c.fuente.as_ref().is_some_and(|f| f.live && f.id.is_some()) }
    }).collect();
    let titulo = p.casillas.get(p.sel).map(|c| c.v.titulo.clone()).unwrap_or_default();
    Escena { panel: p.panel, casillas, marca: Some(off(p.marca)), radio_marca: (am::RADIO - am::PAD + 4.0) * p.disp.k.max(0.8), titulo, titulo_r: off(p.disp.titulo), vista: p.vista, light: p.light, covered: p.covered, alpha: p.alpha }
}

fn pintar() {
    let Some((h, ok)) = with(|p| {
        let s = p.s;
        if p.gpu.is_none() { p.gpu = desk::make_target_s(p.hwnd, s); }
        let Some(gpu) = p.gpu.clone() else { return (p.hwnd, false) };
        let Ok(rt) = gpu.dc.cast::<ID2D1RenderTarget>() else { return (p.hwnd, false) };
        let (w, hh) = ((p.win.right - p.win.left) as f32 / s, (p.win.bottom - p.win.top) as f32 / s);
        let sc = escena(p);
        let wall = if p.covered { None } else { fondo::under_rt(&rt, s, Some(p.hwnd)) };
        let mut ok = true;
        unsafe {
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let glass = p.res.glass.brush(&rt, s, w, hh, sc.panel, am::RADIO, wall.as_ref());
            dibujar(&rt, s, &p.res, &sc, glass.as_ref());
            if rt.EndDraw(None, None).is_err() || gpu.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() { p.gpu = None; ok = false; }
        }
        // Las miniaturas de Windows, en el mismo fotograma y en píxeles enteros
        for (c, v) in p.casillas.iter_mut().zip(&sc.casillas) {
            let Some(f) = &c.fuente else { continue };
            let Some(id) = f.id else { continue };
            let dest = RECT { left: (v.img.left * s).round() as i32, top: (v.img.top * s).round() as i32, right: (v.img.right * s).round() as i32, bottom: (v.img.bottom * s).round() as i32 };
            let op = (p.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
            let vis = ok && f.live && p.alpha > 0.01;
            if c.enviado == Some((dest, op, vis)) { continue; }
            c.enviado = Some((dest, op, vis));
            let mut pr = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: dest, opacity: op, fVisible: vis.into(), fSourceClientAreaOnly: false.into(), ..Default::default()
            };
            if let Some(src) = f.src { pr.dwFlags |= DWM_TNP_RECTSOURCE; pr.rcSource = src; }
            unsafe { let _ = DwmUpdateThumbnailProperties(id, &pr); }
        }
        (p.hwnd, ok)
    }) else { return };
    if !ok { unsafe { SetTimer(Some(h), T_ANIM, 30, None); } }
}

fn ensenar() {
    let Some(h) = with(|p| { if !p.abierto || p.visible { return None; } p.visible = true; p.t0 = Instant::now(); if crate::deskv3::reduced() { p.alpha = 1.0; } Some(p.hwnd) }).flatten() else { return };
    // Primero se pinta (escondida) y luego se enseña: si no, salía un fotograma con lo de la vez anterior
    pintar();
    unsafe { let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW); }
    animar();
}

fn casilla_en(p: &Sel, x: i32, y: i32) -> Option<usize> {
    let (x, y) = (x as f32 / p.s - p.panel.left, y as f32 / p.s - p.panel.top);
    am::casilla_en(&p.disp, x, y).filter(|i| *i < p.casillas.len())
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let xy = || ((lp.0 & 0xFFFF) as i16 as i32, ((lp.0 >> 16) & 0xFFFF) as i16 as i32);
        match msg {
            WM_ALTTAB => {
                match Orden::de_codigo(wp.0) {
                    Orden::Abrir { atras, misma_app } => abrir(atras, misma_app),
                    Orden::Siguiente => mover(true),
                    Orden::Anterior => mover(false),
                    Orden::Elegir => elegir(),
                    Orden::Cancelar => cerrar(),
                    Orden::Nada => {}
                }
                LRESULT(0)
            }
            WM_TIMER => {
                match wp.0 {
                    T_ENSENAR => { let _ = KillTimer(Some(h), T_ENSENAR); ensenar(); }
                    T_ALT => { if GetAsyncKeyState(VK_MENU.0 as i32) >= 0 { elegir(); } }
                    T_ANIM => {
                        let mueve = with(|p| { let dt = crate::card::paso(p.t0.elapsed().as_secs_f32().min(0.05)); p.t0 = Instant::now(); paso(p, dt) }).unwrap_or(false);
                        pintar();
                        if !mueve { let _ = KillTimer(Some(h), T_ANIM); }
                    }
                    _ => { let _ = KillTimer(Some(h), wp.0); }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(h, &mut ps);
                let _ = EndPaint(h, &ps);
                if with(|p| p.visible).unwrap_or(false) { pintar(); }
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_NCHITTEST => {
                let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
                let _ = ScreenToClient(h, &mut pt);
                let dentro = with(|p| { let (x, y) = (pt.x as f32 / p.s, pt.y as f32 / p.s); x >= p.panel.left && x <= p.panel.right && y >= p.panel.top && y <= p.panel.bottom }).unwrap_or(true);
                LRESULT(if dentro { HTCLIENT as isize } else { HTTRANSPARENT as isize })
            }
            WM_MOUSEMOVE => {
                let (x, y) = xy();
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let cambia = with(|p| {
                    // (hasta que el ratón se mueva de verdad, nada)
                    if pt.x == p.raton0.x && pt.y == p.raton0.y { return false; }
                    p.raton0 = POINT { x: -99999, y: -99999 };
                    match casilla_en(p, x, y) { Some(i) if i != p.sel => { p.sel = i; if crate::deskv3::reduced() { p.marca = p.objetivo(); } true } _ => false }
                }).unwrap_or(false);
                if cambia { animar(); }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let (x, y) = xy();
                let at = with(|p| { let at = casilla_en(p, x, y); if let Some(i) = at { p.sel = i; } at }).flatten();
                if at.is_some() { elegir(); }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED => { cerrar(); DefWindowProcW(h, msg, wp, lp) }
            _ => DefWindowProcW(h, msg, wp, lp),
        }
    }
}

// ---------------------------------------------------------------- pintado (pantalla y captura)
/// Lo que se ve de una casilla (DIP del lienzo): caja de la imagen, caja del icono, el icono y si
/// Windows pone encima una miniatura en vivo.
pub(super) struct CasillaV { pub img: D2D_RECT_F, pub icono_r: D2D_RECT_F, pub icono: Option<ID2D1Bitmap>, pub viva: bool }

/// El panel listo para pintar.
pub(super) struct Escena {
    pub panel: D2D_RECT_F, pub casillas: Vec<CasillaV>, pub marca: Option<D2D_RECT_F>, pub radio_marca: f32,
    pub titulo: String, pub titulo_r: D2D_RECT_F, pub vista: Vista, pub light: bool, pub covered: bool, pub alpha: f32,
}

thread_local! { static FORMATO: RefCell<Option<IDWriteTextFormat>> = const { RefCell::new(None) }; }

fn formato(dw: &IDWriteFactory) -> Option<IDWriteTextFormat> {
    if let Some(f) = FORMATO.with(|t| t.borrow().clone()) { return Some(f); }
    unsafe {
        let f = make_format(dw, FONT, 14.0, DWRITE_FONT_WEIGHT_MEDIUM);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
        let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
        FORMATO.with(|t| *t.borrow_mut() = Some(f.clone()));
        Some(f)
    }
}

fn tinta(light: bool, a: f32) -> D2D1_COLOR_F { popup::ink_color(if light { 1.0 } else { 0.0 }, a) }

/// Pinta el panel: la placa de cristal del Dock, el resalte de la elegida (el hueco de cristal de la
/// vista previa), en cada casilla el hueco de la imagen (la imagen en vivo la pone Windows encima; si no
/// hay, el icono en grande) y el icono de su app, y el título de la elegida debajo.
pub(super) fn dibujar(rt: &ID2D1RenderTarget, s: f32, res: &paint::Res, sc: &Escena, glass: Option<&ID2D1Brush>) {
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    let dc: Option<ID2D1DeviceContext> = rt.cast().ok();
    let px = 1.0 / s;
    unsafe {
        popup::push_alpha(rt, sc.alpha);
        paint::plate(rt, res, s, sc.panel, am::RADIO, sc.light, sc.covered, glass);
        if let Some(m) = sc.marca { paint::well(rt, res, s, m, sc.radio_marca, sc.light, 1.0); }
        for c in &sc.casillas {
            let ic = rect(p.snap(c.icono_r.left), p.snap(c.icono_r.top), p.snap(c.icono_r.left) + (c.icono_r.right - c.icono_r.left), p.snap(c.icono_r.top) + (c.icono_r.bottom - c.icono_r.top));
            if sc.vista == Vista::Miniaturas {
                let th = c.img;
                if c.viva {
                    // Un filo de 1 px alrededor de la imagen en vivo (que no se funda con el cristal)
                    rt.DrawRectangle(&rect(th.left - px / 2.0, th.top - px / 2.0, th.right + px / 2.0, th.bottom + px / 2.0), &p.brush(tinta(sc.light, 0.14)), px, None);
                } else {
                    // Sin imagen (minimizada sin captura): su hueco y el icono en grande
                    rt.FillRoundedRectangle(&rrect(th, 6.0), &p.brush(tinta(sc.light, 0.08)));
                    let lado = ((th.right - th.left).min(th.bottom - th.top) * 0.42).min(56.0);
                    let (mx, my) = ((th.left + th.right) / 2.0, (th.top + th.bottom) / 2.0);
                    if let (Some(b), Some(dc)) = (&c.icono, &dc) {
                        let q = rect(p.snap(mx - lado / 2.0), p.snap(my - lado / 2.0), p.snap(mx - lado / 2.0) + lado, p.snap(my - lado / 2.0) + lado);
                        dc.DrawBitmap(b, Some(&q), 0.92, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None);
                    }
                }
            }
            if let (Some(b), Some(dc)) = (&c.icono, &dc) {
                dc.DrawBitmap(b, Some(&ic), 1.0, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, None, None);
            } else {
                // Sin icono: un cuadrado de tinta suave
                rt.FillRoundedRectangle(&rrect(ic, (ic.right - ic.left) * 0.22), &p.brush(tinta(sc.light, 0.18)));
            }
        }
        if let Some(f) = formato(&res.dw) {
            let t = if sc.titulo.is_empty() { i18n::t("Sin título").to_string() } else { sc.titulo.clone() };
            let wide: Vec<u16> = t.encode_utf16().collect();
            let r = sc.titulo_r;
            if let Ok(lay) = res.dw.CreateTextLayout(&wide, &f, (r.right - r.left).max(10.0), r.bottom - r.top) {
                rt.DrawTextLayout(Vector2 { X: p.snap(r.left), Y: p.snap(r.top) }, &lay, &p.brush(tinta(sc.light, 0.92)), D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
        }
        rt.PopLayer();
    }
}

// ---------------------------------------------------------------- captura (`MACBAR_ALTTABSHOT`)
/// Pinta el panel fuera de pantalla con ventanas de mentira (iconos de apps que trae Windows y títulos
/// genéricos: nada del usuario) sobre un fondo inventado, y guarda `<carpeta>\alttab_<caso>.png`. No
/// crea ventanas ni instala ningún gancho.
pub fn shot(dir: &str) -> i32 {
    use crate::desk::shot::{bitmap, device, read_back, save_png};
    const S: f32 = 1.5;
    const CW: f32 = 1280.0;
    const CH: f32 = 720.0;
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    i18n::force(std::env::var("MACBAR_ALTTABSHOT_IDIOMA").unwrap_or_default().eq_ignore_ascii_case("en"));
    let log = |s: &str| { let _ = std::fs::write(format!("{dir}\\alttabshot.txt"), format!("{s}\n")); };
    let Some((dc, _dev)) = device() else { log("sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    // (título, origen del icono, ventana de mentira: 0 Explorador, 1 terminal; Windows da imagen)
    let demo: [(&str, String, u8, bool); 7] = [
        ("Documentos", format!("{win}\\explorer.exe"), 0, true),
        ("Terminal", format!("shell:AppsFolder\\{}", shell::TERMINAL_AUMID), 1, true),
        ("Sin título: Bloc de notas", "shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App".into(), 0, true),
        ("Calculadora", "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".into(), 0, false),
        ("Configuración", format!("shell:AppsFolder\\{}", shell::SETTINGS_AUMID), 0, true),
        ("Descargas", format!("{win}\\explorer.exe"), 0, true),
        ("Paint", "shell:AppsFolder\\Microsoft.Paint_8wekyb3d8bbwe!App".into(), 0, true),
    ];
    let mut res = paint::Res::new();
    let mut fallos = Vec::new();
    // (nombre, tema claro, vista, cuántas, elegida, ¿hay una ventana detrás?)
    let casos: [(&str, bool, Vista, usize, usize, bool); 8] = [
        ("oscuro_miniaturas", false, Vista::Miniaturas, 5, 1, true),
        ("claro_miniaturas", true, Vista::Miniaturas, 5, 1, true),
        ("oscuro_iconos", false, Vista::Iconos, 7, 2, true),
        ("claro_iconos", true, Vista::Iconos, 7, 2, true),
        ("oscuro_una", false, Vista::Miniaturas, 1, 0, true),
        ("oscuro_muchas", false, Vista::Miniaturas, 17, 9, true),
        ("claro_muchas_iconos", true, Vista::Iconos, 26, 12, true),
        ("oscuro_sin_ventana_detras", false, Vista::Miniaturas, 3, 1, false),
    ];
    for (nombre, light, vista, n, sel, detras) in casos {
        let disp = am::disponer(n, vista, CW, CH);
        let n = disp.n();
        let (pw, ph) = ((CW * S).round() as u32, (CH * S).round() as u32);
        let Some(target) = bitmap(&dc, pw, ph, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET) else { fallos.push(nombre); continue };
        let lado = match vista { Vista::Iconos => (disp.casillas[0][2] - disp.casillas[0][0]) * 0.70, Vista::Miniaturas => 64.0 };
        let ipx = (lado * S).ceil().clamp(16.0, 256.0) as u32;
        let panel = rect(((CW - disp.w) / 2.0).round(), ((CH - disp.h) / 2.0).round(), ((CW - disp.w) / 2.0).round() + disp.w, ((CH - disp.h) / 2.0).round() + disp.h);
        let off = |r: [f32; 4]| rect(panel.left + r[0], panel.top + r[1], panel.left + r[2], panel.top + r[3]);
        let mut falsas = Vec::new();
        let casillas: Vec<CasillaV> = (0..n).map(|i| {
            let d = &demo[i % demo.len()];
            let aspecto = if d.2 == 1 { 1.5 } else if i % 3 == 2 { 1.3 } else { 1.6 };
            let (img, ic) = am::interior(disp.casillas[i], vista, disp.k, aspecto);
            let viva = vista == Vista::Miniaturas && d.3;
            if viva { falsas.push((off(img), d.2)); }
            CasillaV { img: off(img), icono_r: off(ic), icono: icono(&rt, &(d.1.clone(), None), ipx), viva }
        }).collect();
        let titulo = demo[sel % demo.len()].0.to_string();
        let sc = Escena { panel, casillas, marca: Some(off(disp.casillas[sel])), radio_marca: (am::RADIO - am::PAD + 4.0) * disp.k.max(0.8), titulo, titulo_r: off(disp.titulo), vista, light, covered: detras, alpha: 1.0 };
        let p = Painter { rt: &rt, dw: &res.dw, cache: &res.cache, h: 100.0, s: S };
        unsafe {
            dc.SetTarget(&target);
            dc.SetDpi(96.0 * S, 96.0 * S);
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            // Un fondo inventado (no el del usuario) y, si toca, una ventana grande detrás del panel
            let (a, b) = if light { (rgba(0.80, 0.86, 0.95, 1.0), rgba(0.97, 0.86, 0.78, 1.0)) } else { (rgba(0.07, 0.09, 0.16, 1.0), rgba(0.26, 0.12, 0.26, 1.0)) };
            rt.FillRectangle(&rect(0.0, 0.0, CW, CH), &p.dgrad(0.0, 0.0, CW, CH, a, b));
            for (x, y, r, c) in [(240.0, 560.0, 220.0, rgba(0.95, 0.55, 0.30, 0.55)), (1040.0, 180.0, 260.0, rgba(0.30, 0.60, 0.95, 0.45)), (700.0, 650.0, 160.0, rgba(0.55, 0.90, 0.65, 0.35))] {
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r * 0.75 }, &p.brush(c));
            }
            if detras { shot::fake_window(&p, rect(110.0, 70.0, CW - 160.0, CH - 60.0), light, 0); }
            let glass = res.glass.brush(&rt, S, CW, CH, sc.panel, am::RADIO, None);
            dibujar(&rt, S, &res, &sc, glass.as_ref());
            // En pantalla, Windows pone encima la imagen en vivo de cada ventana: aquí, una de mentira
            for (r, k) in &falsas { shot::fake_window(&p, *r, light, *k); }
            let ok = rt.EndDraw(None, None).is_ok();
            dc.SetTarget(None);
            if !ok { fallos.push(nombre); continue; }
        }
        match read_back(&dc, &target, pw, ph) {
            Some(px) if save_png(&format!("{dir}\\alttab_{nombre}.png"), pw, ph, &px).is_some() => {}
            _ => fallos.push(nombre),
        }
    }
    log(&if fallos.is_empty() { "ok".to_string() } else { format!("fallaron: {}", fallos.join(", ")) });
    if fallos.is_empty() { 0 } else { 1 }
}
