//! Papelera flotante al arrastrar un widget: aparece abajo, en el centro de la pantalla del widget, y
//! soltarlo encima lo quita (como apagarlo en Configuración: vuelve a su sitio si se enciende otra vez).
//!
//! Es una ventana propia, transparente a los clics: el widget arrastrado tiene el ratón capturado y
//! pregunta con `over` si el cursor está encima.

use super::*;

/// Ventana (DIP) y radio del círculo.
const BOX: f32 = 96.0;
const R: f32 = 30.0;
/// Margen hasta el borde de abajo del área de trabajo.
const BOTTOM: f32 = 36.0;

struct Trash {
    hwnd: HWND,
    gpu: Option<Gpu>,
    born: Instant,
    /// Cursor encima ahora, y su resaltado animado (0..1)
    hot: bool,
    heat: f32,
    /// Yéndose: se desvanece y se cierra
    leaving: Option<Instant>,
    last: Instant,
}

thread_local! { static T: RefCell<Option<Trash>> = const { RefCell::new(None) }; }

const TIMER_ANIM: usize = 1;

pub(super) fn register(hinst: HINSTANCE) {
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst, lpszClassName: w!("GlassbarDeskTrash"), ..Default::default() };
        RegisterClassW(&wc);
    }
}

/// Centro (px de pantalla) donde va, en la pantalla de `over`.
fn spot(over: HWND) -> (i32, i32, f32) {
    unsafe {
        let mon = MonitorFromWindow(over, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let s = scale_of(over);
        let wa = mi.rcWork;
        ((wa.left + wa.right) / 2, wa.bottom - ((BOTTOM + BOX / 2.0) * s) as i32, s)
    }
}

/// Empieza un arrastre: sale la papelera (si ya estaba yéndose, vuelve).
pub(super) fn show(over: HWND) {
    if T.with(|t| t.borrow_mut().as_mut().map(|t| { t.leaving = None; t.hot = false; }).is_some()) { return; }
    let (cx, cy, s) = spot(over);
    let px = (BOX * s) as i32;
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_TOPMOST, w!("GlassbarDeskTrash"), w!("Glassbar"), WS_POPUP,
            cx - px / 2, cy - px / 2, px, px, None, None, Some(hinst.into()), None) else { return };
        T.with(|t| *t.borrow_mut() = Some(Trash { hwnd: h, gpu: None, born: Instant::now(), hot: false, heat: 0.0, leaving: None, last: Instant::now() }));
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        SetTimer(Some(h), TIMER_ANIM, 15, None);
    }
}

/// ¿Está el cursor encima? (y la papelera se resalta). Con holgura: no hace falta apuntar al píxel.
pub(super) fn over() -> bool {
    T.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut().filter(|t| t.leaving.is_none()) else { return false };
        let mut c = POINT::default();
        let r = win_rect(t.hwnd);
        unsafe { let _ = GetCursorPos(&mut c); }
        let s = scale_of(t.hwnd);
        let (cx, cy) = ((r.left + r.right) as f32 / 2.0, (r.top + r.bottom) as f32 / 2.0);
        let d = ((c.x as f32 - cx).powi(2) + (c.y as f32 - cy).powi(2)).sqrt() / s;
        let hot = d < R + 22.0;
        if hot != t.hot { t.hot = hot; unsafe { SetTimer(Some(t.hwnd), TIMER_ANIM, 15, None); } }
        hot
    })
}

/// Se acabó el arrastre: se va con un fundido.
pub(super) fn hide() {
    T.with(|t| if let Some(t) = t.borrow_mut().as_mut() {
        if t.leaving.is_none() { t.leaving = Some(Instant::now()); }
        unsafe { SetTimer(Some(t.hwnd), TIMER_ANIM, 15, None); }
    });
}

fn paint(h: HWND) {
    let reduced = deskv3::reduced();
    let mut done = false;
    T.with(|t| {
        let mut t = t.borrow_mut();
        let Some(t) = t.as_mut().filter(|t| t.hwnd == h) else { return };
        let dt = crate::card::paso(t.last.elapsed().as_secs_f32().min(1.0 / 30.0));
        t.last = Instant::now();
        let target = if t.hot { 1.0 } else { 0.0 };
        t.heat += (target - t.heat) * (1.0 - (-dt / 0.06).exp());
        if (target - t.heat).abs() < 0.01 { t.heat = target; }
        let k_in = ease_out(t.born.elapsed().as_secs_f32() / 0.22);
        let k_out = t.leaving.map_or(1.0, |l| 1.0 - (l.elapsed().as_secs_f32() / 0.16).min(1.0));
        let a = k_in.min(k_out);
        if t.leaving.is_some() && k_out <= 0.0 { done = true; return; }
        let moving = k_in < 1.0 || t.leaving.is_some() || t.heat != target;
        if !moving { unsafe { let _ = KillTimer(Some(h), TIMER_ANIM); } }
        if t.gpu.is_none() { t.gpu = make_target_s(h, scale_of(h)); }
        let Some(gpu) = t.gpu.as_ref() else { return };
        let dc = &gpu.dc;
        let c = BOX / 2.0;
        // Entra subiendo un poco; con el cursor encima crece (nada de eso con «Reducir movimiento»)
        let lift = if reduced { 0.0 } else { (1.0 - k_in) * 10.0 };
        let r = R * if reduced { 1.0 } else { 1.0 + 0.14 * t.heat };
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let e = D2D1_ELLIPSE { point: Vector2 { X: c, Y: c + lift }, radiusX: r, radiusY: r };
            let es = D2D1_ELLIPSE { point: Vector2 { X: c, Y: c + lift + 2.0 }, radiusX: r + 1.0, radiusY: r + 1.0 };
            // Cristal oscuro que, al apuntarle, se vuelve rojo
            let h_ = t.heat;
            let fill = rgba(0.11 + 0.75 * h_, 0.11 + 0.11 * h_, 0.13 + 0.09 * h_, (0.74 + 0.14 * h_) * a);
            if let Ok(b) = dc.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, 0.22 * a), None) { dc.FillEllipse(&es, &b); }
            if let Ok(b) = dc.CreateSolidColorBrush(&fill, None) { dc.FillEllipse(&e, &b); }
            if let Ok(b) = dc.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.22 * a), None) { dc.DrawEllipse(&e, &b, 1.0, None); }
            // El cubo, a trazos: tapa, asa y cuerpo con dos rayas
            if let Ok(w) = dc.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.95 * a), None) {
                let (x, y) = (c, c + lift);
                let line = |x0: f32, y0: f32, x1: f32, y1: f32| dc.DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, &w, 1.8, None);
                // La tapa se levanta un poco al apuntarle
                let tilt = if reduced { 0.0 } else { 3.0 * h_ };
                line(x - 11.0, y - 7.0 - tilt, x + 11.0, y - 7.0);
                line(x - 4.0, y - 10.5 - tilt * 0.8, x + 4.0, y - 10.5 - tilt * 0.4);
                let body = D2D1_ROUNDED_RECT { rect: rect(x - 8.0, y - 4.0, x + 8.0, y + 11.0), radiusX: 2.0, radiusY: 2.0 };
                dc.DrawRoundedRectangle(&body, &w, 1.8, None);
                line(x - 2.7, y, x - 2.7, y + 7.0);
                line(x + 2.7, y, x + 2.7, y + 7.0);
            }
            if dc.EndDraw(None, None).is_err() || gpu.swap.Present(0, DXGI_PRESENT(0)).is_err() { t.gpu = None; }
        }
    });
    if done {
        T.with(|t| *t.borrow_mut() = None);
        unsafe { let _ = DestroyWindow(h); }
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => { let mut ps = PAINTSTRUCT::default(); BeginPaint(hwnd, &mut ps); paint(hwnd); let _ = EndPaint(hwnd, &ps); LRESULT(0) }
            WM_TIMER => { paint(hwnd); LRESULT(0) }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
