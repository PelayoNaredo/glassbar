//! Vista previa de «Ordenar widgets»: contornos fantasma (rectángulos redondeados finos con el nombre de
//! cada widget, como el del asa de redimensionar) donde quedará cada uno, en una capa por monitor que
//! deja pasar los clics, y una barra flotante con «Aplicar», «Otra opción» (las 3-4 mejores
//! disposiciones), el anclaje, la zona y «Cancelar». Intro aplica, Esc cancela y las flechas cambian de
//! opción. Los contornos viajan con un deslizamiento corto de la disposición anterior a la nueva.
//!
//! Estilo Glassbar: casi monocromo; el acento solo en el punto de la opción elegida.

use super::*;

const TIMER_ANIM: usize = 1;
/// Duración del deslizamiento de los contornos (s).
const ANIM_S: f32 = 0.28;
/// Alto de la barra (DIP).
const BAR_H: f32 = 48.0;

/// Una capa con los contornos sobre un monitor.
struct Layer { hwnd: HWND, bounds: RECT, gpu: Option<Gpu> }

/// Partes de la barra que se pulsan.
const ID_APPLY: u32 = 1;
const ID_NEXT: u32 = 2;
const ID_CANCEL: u32 = 3;
const ID_ANCHOR: u32 = 10;
const ID_ZONE: u32 = 20;
/// Perfil anterior y siguiente (vista previa de un perfil de widgets)
const ID_PPREV: u32 = 4;
const ID_PNEXT: u32 = 5;

/// Qué se está previsualizando: un orden o un perfil de widgets (el `k` de la lista de `perfiles`, cuántos
/// hay, su nombre y la disposición completa que dejaría).
enum Mode { Arrange, Profile { k: usize, n: usize, name: String, targets: Vec<perfiles::Target> } }

/// Un contorno: clase, tamaño, diseño, fijado y estado (0 = sigue, 1 = aparece, 2 = se quita).
#[derive(Clone, Copy)]
struct Mark { kind: Kind, sz: Sz, var: usize, pin: bool, st: u8 }

struct Pv {
    mode: Mode,
    marks: Vec<Mark>,
    opts: Opts,
    alt: usize,
    n_alt: usize,
    ok: bool,
    sc: Scene,
    /// Disposición mostrada (la que se aplicará) y desde la que vienen los contornos
    to: Vec<RECT>,
    from: Vec<RECT>,
    t0: Instant,
    layers: Vec<Layer>,
    bar: HWND,
    bar_gpu: Option<Gpu>,
    hits: Vec<(D2D_RECT_F, u32)>,
    hover: Option<u32>,
    dw: IDWriteFactory,
    /// Botones, nombre del widget, detalle y glifos
    f_btn: IDWriteTextFormat,
    f_name: IDWriteTextFormat,
    f_small: IDWriteTextFormat,
    f_icon: IDWriteTextFormat,
}

thread_local! {
    static PV: RefCell<Option<Pv>> = const { RefCell::new(None) };
}

/// ¿Está abierta?
pub(crate) fn open_now() -> bool { PV.with(|p| p.borrow().is_some()) }

fn classes() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let hinst = GetModuleHandleW(None).unwrap();
        let lc = WNDCLASSW { lpfnWndProc: Some(layer_proc), hInstance: hinst.into(), lpszClassName: w!("GlassbarArrangeLayer"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&lc);
        let bc = WNDCLASSW { lpfnWndProc: Some(bar_proc), hInstance: hinst.into(), lpszClassName: w!("GlassbarArrangeBar"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&bc);
    });
}

fn fmt(dw: &IDWriteFactory, fam: PCWSTR, size: f32, wt: DWRITE_FONT_WEIGHT) -> IDWriteTextFormat {
    let f = make_format(dw, fam, size, wt);
    unsafe {
        let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
    }
    f
}

/// Abre la vista previa con esas opciones y esa alternativa (si ya estaba abierta, la trae delante).
pub(crate) fn open(opts: Opts, alt: usize) {
    if open_now() {
        if let Some(b) = PV.with(|p| p.borrow().as_ref().map(|p| p.bar)) { unsafe { let _ = SetForegroundWindow(b); } }
        return;
    }
    let Some(sc) = scene() else { return };
    let marks: Vec<Mark> = sc.live.iter().zip(&sc.items).map(|((_, k, _), it)| Mark { kind: *k, sz: it.sz, var: variant(*k), pin: it.pin, st: 0 }).collect();
    if build(sc, opts, Mode::Arrange, marks) { recompute(Some(opts), alt); show(); }
}

/// Vista previa del perfil de widgets `k` (si ya había una abierta, la sustituye).
pub(crate) fn open_profile(k: usize) {
    close();
    // Todos los widgets puestos y los monitores donde están más el de la barra (donde va el perfil)
    let busy = DESKS.with(|d| d.borrow().iter().any(|w| w.drag.is_some_and(|d| d.2) || w.resize.is_some()));
    if busy { return; }
    let live: Vec<(HWND, Kind, RECT)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.dying.is_none()).map(|w| (w.hwnd, w.kind, win_rect(w.hwnd))).collect());
    let mut mons: Vec<Mon> = vec![perfiles::target_mon()];
    for (_, _, r) in &live { let (_, m) = monitor_of(*r); if !mons.iter().any(|x| x.bounds == m.bounds) { mons.push(m); } }
    let items: Vec<It> = live.iter().map(|(_, k, r)| It { r: *r, sz: sz(*k), pin: pinned(*k) }).collect();
    let sc = Scene { live, mons, items };
    if build(sc, opts(), Mode::Profile { k, n: 1, name: String::new(), targets: Vec::new() }, Vec::new()) { recompute_profile(k); show(); }
}

/// Enseña las capas y la barra (con el foco del teclado).
fn show() {
    let Some((lh, bar)) = PV.with(|p| p.borrow().as_ref().map(|pv| (pv.layers.iter().map(|l| l.hwnd).collect::<Vec<_>>(), pv.bar))) else { return };
    unsafe {
        for h in lh { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        let _ = ShowWindow(bar, SW_SHOW);
        let _ = SetForegroundWindow(bar);
        let _ = SetFocus(Some(bar));
    }
}

/// Crea las capas (una por monitor) y la barra, y deja la vista previa lista (sin enseñar).
fn build(sc: Scene, opts: Opts, mode: Mode, marks: Vec<Mark>) -> bool {
    classes();
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
    let (f_btn, f_name, f_small, f_icon) = (fmt(&dw, FONT, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), fmt(&dw, FONT, 14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), fmt(&dw, FONT, 11.5, DWRITE_FONT_WEIGHT_NORMAL), fmt(&dw, ICONS, 13.0, DWRITE_FONT_WEIGHT_NORMAL));
    let hinst = unsafe { GetModuleHandleW(None).unwrap() };
    // Una capa por monitor con widgets (transparente a los clics y por encima de todo)
    let mut layers = Vec::new();
    for m in &sc.mons {
        let b = m.bounds;
        unsafe {
            let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                w!("GlassbarArrangeLayer"), w!("Glassbar"), WS_POPUP, b.left, b.top, b.right - b.left, b.bottom - b.top, None, None, Some(hinst.into()), None) else { continue };
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
            layers.push(Layer { hwnd: h, bounds: b, gpu: None });
        }
    }
    let bar = unsafe {
        CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, w!("GlassbarArrangeBar"), w!("Glassbar"), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst.into()), None).unwrap_or_default()
    };
    let from: Vec<RECT> = if marks.is_empty() { Vec::new() } else { sc.live.iter().map(|l| l.2).collect() };
    let pv = Pv { mode, marks, opts, alt: 0, n_alt: 1, ok: true, sc, to: from.clone(), from, t0: Instant::now(), layers, bar, bar_gpu: None, hits: Vec::new(), hover: None, dw, f_btn, f_name, f_small, f_icon };
    PV.with(|p| *p.borrow_mut() = Some(pv));
    true
}

/// Pasa al perfil `k` en la vista previa: los contornos viajan desde donde se ven (los nuevos aparecen
/// en su sitio y los que se quitan se quedan, tenues, donde están).
fn recompute_profile(k: usize) {
    let Some((targets, ok, p)) = perfiles::targets(k) else { return };
    let n = perfiles::list().len();
    let bar = PV.with(|pp| {
        let mut b = pp.borrow_mut();
        let pv = b.as_mut()?;
        let seen: Vec<(Kind, RECT)> = pv.marks.iter().map(|m| m.kind).zip(shown(pv)).collect();
        let live = |kind: Kind| pv.sc.live.iter().find(|l| l.1 == kind).map(|l| l.2);
        let (mut marks, mut to) = (Vec::new(), Vec::new());
        for t in &targets {
            if let Some(r) = t.r { marks.push(Mark { kind: t.kind, sz: t.sz, var: t.var, pin: t.pin, st: if live(t.kind).is_some() { 0 } else { 1 } }); to.push(r); }
        }
        for t in &targets {
            if let (None, Some(r)) = (t.r, live(t.kind)) { marks.push(Mark { kind: t.kind, sz: sz(t.kind), var: variant(t.kind), pin: false, st: 2 }); to.push(r); }
        }
        // Desde donde se ve ahora (o, la primera vez, desde donde está el widget)
        let from: Vec<RECT> = marks.iter().zip(&to).map(|(m, r)| {
            seen.iter().find(|s| s.0 == m.kind).map(|s| s.1).or_else(|| if m.st == 0 { live(m.kind) } else { None }).unwrap_or(*r)
        }).collect();
        pv.opts = Opts { anchor: p.anchor, zone: p.zone.unwrap_or(Zone::Fit) };
        pv.mode = Mode::Profile { k, n, name: p.label(), targets };
        pv.marks = marks;
        pv.ok = ok;
        pv.from = from;
        pv.to = to;
        pv.t0 = Instant::now();
        Some(pv.bar)
    });
    let Some(bar) = bar else { return };
    place_bar();
    unsafe {
        if crate::card::reduced_motion() { PV.with(|p| if let Some(pv) = p.borrow_mut().as_mut() { pv.from = pv.to.clone(); }); }
        SetTimer(Some(bar), TIMER_ANIM, 15, None);
    }
    redraw();
}

/// Otro perfil (flechas de la barra o del teclado): `d` = +1 el siguiente, -1 el anterior.
fn step_profile(d: i32) {
    let st = PV.with(|p| p.borrow().as_ref().and_then(|pv| match pv.mode { Mode::Profile { k, n, .. } => Some((k, n)), _ => None }));
    if let Some((k, n)) = st { if n > 1 { recompute_profile(((k as i32 + d).rem_euclid(n as i32)) as usize); } }
}

fn is_profile() -> bool { PV.with(|p| p.borrow().as_ref().is_some_and(|pv| matches!(pv.mode, Mode::Profile { .. }))) }

/// Cierra la vista previa sin aplicar.
pub(crate) fn close() {
    let Some(pv) = PV.with(|p| p.borrow_mut().take()) else { return };
    unsafe {
        let _ = KillTimer(Some(pv.bar), TIMER_ANIM);
        for l in &pv.layers { let _ = DestroyWindow(l.hwnd); }
        let _ = DestroyWindow(pv.bar);
    }
}

/// Aplica la disposición que se ve (y guarda el anclaje y la zona elegidos).
fn apply_now() {
    let Some(pv) = PV.with(|p| p.borrow_mut().take()) else { return };
    unsafe {
        let _ = KillTimer(Some(pv.bar), TIMER_ANIM);
        for l in &pv.layers { let _ = DestroyWindow(l.hwnd); }
        let _ = DestroyWindow(pv.bar);
    }
    if let Mode::Profile { targets, .. } = &pv.mode {
        perfiles::transition(targets, true);
        live::show(live::Hud::Arrange(if pv.ok { 5 } else { 1 }), if pv.ok { 5000 } else { 4000 });
        return;
    }
    let saved = opts();
    if pv.opts.anchor != saved.anchor { set_anchor(pv.opts.anchor); }
    if pv.opts.zone != saved.zone { set_zone(pv.opts.zone); }
    // Solo los que siguen puestos
    let keep: Vec<usize> = (0..pv.sc.live.len()).filter(|&i| with_dw(pv.sc.live[i].0, |w| w.dying.is_none()).unwrap_or(false)).collect();
    let live: Vec<(HWND, Kind, RECT)> = keep.iter().map(|&i| { let (h, k, _) = pv.sc.live[i]; (h, k, win_rect(h)) }).collect();
    let to: Vec<RECT> = keep.iter().map(|&i| pv.to[i]).collect();
    apply(&live, &to, pv.ok, true);
}

/// Recalcula con otras opciones o alternativa; los contornos viajan desde donde se ven ahora.
fn recompute(opts: Option<Opts>, alt: usize) {
    let bar = PV.with(|p| {
        let mut b = p.borrow_mut();
        let pv = b.as_mut()?;
        let now = shown(pv);
        if let Some(o) = opts { pv.opts = o; }
        let (to, ok, n) = pack::plan(&pv.sc.mons, &pv.sc.items, pv.opts, alt);
        pv.alt = alt.min(n.saturating_sub(1));
        pv.n_alt = n;
        pv.ok = ok;
        pv.from = now;
        pv.to = to;
        pv.t0 = Instant::now();
        Some(pv.bar)
    });
    let Some(bar) = bar else { return };
    place_bar();
    unsafe {
        if crate::card::reduced_motion() { PV.with(|p| if let Some(pv) = p.borrow_mut().as_mut() { pv.from = pv.to.clone(); }); }
        SetTimer(Some(bar), TIMER_ANIM, 15, None);
    }
    redraw();
}

/// Rectángulos que se ven ahora (a mitad del deslizamiento).
fn shown(pv: &Pv) -> Vec<RECT> {
    let k = popup::ease_out((pv.t0.elapsed().as_secs_f32() / ANIM_S).min(1.0));
    pv.from.iter().zip(&pv.to).map(|(a, b)| {
        let l = |x: i32, y: i32| x + ((y - x) as f32 * k).round() as i32;
        RECT { left: l(a.left, b.left), top: l(a.top, b.top), right: l(a.right, b.right), bottom: l(a.bottom, b.bottom) }
    }).collect()
}

fn redraw() {
    let hs: Vec<HWND> = PV.with(|p| p.borrow().as_ref().map(|pv| pv.layers.iter().map(|l| l.hwnd).chain([pv.bar]).collect()).unwrap_or_default());
    for h in hs { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

// ---------------------------------------------------------------- barra
/// Ancho de un texto (DIP).
fn text_w(dw: &IDWriteFactory, f: &IDWriteTextFormat, s: &str) -> f32 {
    unsafe {
        let Ok(l) = dw.CreateTextLayout(&wide(s), f, 4000.0, 100.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        let _ = l.GetMetrics(&mut m);
        m.widthIncludingTrailingWhitespace
    }
}

/// Qué hay en cada trozo de la barra.
#[derive(Clone)]
enum Part { Apply(String), Next(String), Anchor(Anchor), Zone(Zone), Cancel(String), Sep, PPrev, PNext, Label(String) }

/// Trozos de la barra con su rectángulo (DIP) y el ancho total.
fn bar_parts(pv: &Pv) -> (Vec<(D2D_RECT_F, Part)>, f32) {
    let (pad, h) = (8.0, 32.0);
    let top = (BAR_H - h) / 2.0;
    let mut x = pad;
    let mut out = Vec::new();
    let mut push = |w: f32, p: Part, x: &mut f32| { out.push((rect(*x, top, *x + w, top + h), p)); *x += w; };
    let apply = i18n::t("Aplicar").to_string();
    push(text_w(&pv.dw, &pv.f_btn, &apply) + 30.0, Part::Apply(apply), &mut x);
    x += 4.0;
    // Perfil de widgets: ‹ nombre (k/n) › y Cancelar
    if let Mode::Profile { k, n, name, .. } = &pv.mode {
        push(17.0, Part::Sep, &mut x);
        push(30.0, Part::PPrev, &mut x);
        let l = format!("{name}   {}/{}", k + 1, n);
        push(text_w(&pv.dw, &pv.f_btn, &l).max(150.0) + 20.0, Part::Label(l), &mut x);
        push(30.0, Part::PNext, &mut x);
        push(17.0, Part::Sep, &mut x);
        let cancel = i18n::t("Cancelar").to_string();
        push(text_w(&pv.dw, &pv.f_btn, &cancel) + 24.0, Part::Cancel(cancel), &mut x);
        return (out, x + pad);
    }
    let next = i18n::t("Otra opción").to_string();
    // (con los puntos de las opciones a la derecha del texto)
    let dots = if pv.n_alt > 1 { 8.0 + pv.n_alt as f32 * 9.0 } else { 0.0 };
    push(text_w(&pv.dw, &pv.f_btn, &next) + 24.0 + dots, Part::Next(next), &mut x);
    push(17.0, Part::Sep, &mut x);
    for a in Anchor::ALL { push(28.0, Part::Anchor(a), &mut x); }
    push(17.0, Part::Sep, &mut x);
    for z in Zone::ALL { push(text_w(&pv.dw, &pv.f_btn, i18n::t(z.short())).max(14.0) + 20.0, Part::Zone(z), &mut x); }
    push(17.0, Part::Sep, &mut x);
    let cancel = i18n::t("Cancelar").to_string();
    push(text_w(&pv.dw, &pv.f_btn, &cancel) + 24.0, Part::Cancel(cancel), &mut x);
    (out, x + pad)
}

/// Coloca la barra: centrada en el monitor con más widgets, abajo (arriba si el bloque va abajo).
fn place_bar() {
    let Some((bar, w, mon, at_top)) = PV.with(|p| {
        let b = p.borrow();
        let pv = b.as_ref()?;
        let (_, w) = bar_parts(pv);
        // El monitor con más contornos
        let mut best = (0usize, 0usize);
        for (k, m) in pv.sc.mons.iter().enumerate() {
            let n = pv.to.iter().filter(|r| { let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2); cx >= m.bounds.left && cx < m.bounds.right && cy >= m.bounds.top && cy < m.bounds.bottom }).count();
            if n > best.1 || k == 0 { if n >= best.1 { best = (k, n); } }
        }
        let mon = pv.sc.mons.get(best.0).copied()?;
        Some((pv.bar, w, mon, pv.opts.anchor.sides().1 == pack::Side::End))
    }) else { return };
    let s = mon.s / ZOOM;
    let (bw, bh) = ((w * s).round() as i32, (BAR_H * s).round() as i32);
    let x = (mon.work.left + mon.work.right - bw) / 2;
    let m = (18.0 * s) as i32;
    let y = if at_top { mon.work.top + m } else { mon.work.bottom - m - bh };
    unsafe {
        let r = win_rect(bar);
        let resized = r.right - r.left != bw || r.bottom - r.top != bh;
        let _ = SetWindowPos(bar, Some(HWND_TOPMOST), x, y, bw, bh, SWP_NOACTIVATE);
        if resized { PV.with(|p| if let Some(pv) = p.borrow_mut().as_mut() { pv.bar_gpu = None; }); }
    }
}

/// Lienzo de una ventana dibujado en DIP reales (sin el `ZOOM` de los widgets).
fn target(hwnd: HWND) -> Option<Gpu> {
    let g = make_target(hwnd)?;
    let s = scale_of(hwnd);
    unsafe { g.dc.SetDpi(96.0 * s, 96.0 * s); }
    Some(g)
}

fn paint_bar(hwnd: HWND) {
    PV.with(|p| {
        let mut b = p.borrow_mut();
        let Some(pv) = b.as_mut() else { return };
        if pv.bar_gpu.is_none() { pv.bar_gpu = target(hwnd); }
        let (parts, w) = bar_parts(pv);
        let Some(gpu) = pv.bar_gpu.as_ref() else { return };
        let dc = &gpu.dc;
        let mut hits = Vec::new();
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let br = |c: D2D1_COLOR_F| dc.CreateSolidColorBrush(&c, None).ok();
            let body = rrect(rect(0.5, 0.5, w - 0.5, BAR_H - 0.5), 14.0);
            if let Some(x) = br(rgba(0.09, 0.09, 0.10, 0.94)) { dc.FillRoundedRectangle(&body, &x); }
            if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.10)) { dc.DrawRoundedRectangle(&body, &x, 1.0, None); }
            let txt = |f: &IDWriteTextFormat, s: &str, r: D2D_RECT_F, c: D2D1_COLOR_F| {
                if let Some(x) = br(c) { dc.DrawText(&wide(s), f, &r, &x, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            };
            for (r, part) in &parts {
                let id = match part { Part::Apply(_) => ID_APPLY, Part::Next(_) => ID_NEXT, Part::Cancel(_) => ID_CANCEL, Part::Anchor(a) => ID_ANCHOR + Anchor::ALL.iter().position(|x| x == a).unwrap_or(0) as u32, Part::Zone(z) => ID_ZONE + Zone::ALL.iter().position(|x| x == z).unwrap_or(0) as u32, Part::PPrev => ID_PPREV, Part::PNext => ID_PNEXT, Part::Sep | Part::Label(_) => 0 };
                let hot = id != 0 && pv.hover == Some(id);
                let pill = rrect(*r, 8.0);
                match part {
                    Part::Apply(l) => {
                        if let Some(x) = br(rgba(1.0, 1.0, 1.0, if hot { 1.0 } else { 0.90 })) { dc.FillRoundedRectangle(&pill, &x); }
                        txt(&pv.f_btn, l, *r, rgba(0.07, 0.07, 0.08, 1.0));
                    }
                    Part::Next(l) => {
                        let on = pv.n_alt > 1;
                        if hot && on { if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.08)) { dc.FillRoundedRectangle(&pill, &x); } }
                        let dots = if on { 8.0 + pv.n_alt as f32 * 9.0 } else { 0.0 };
                        txt(&pv.f_btn, l, rect(r.left, r.top, r.right - dots, r.bottom), rgba(1.0, 1.0, 1.0, if on { 0.88 } else { 0.32 }));
                        if on {
                            // Un punto por opción; la elegida, con el acento
                            let cy = (r.top + r.bottom) / 2.0;
                            for k in 0..pv.n_alt {
                                let cx = r.right - dots + 4.0 + k as f32 * 9.0 + 2.5;
                                let c = if k == pv.alt { crate::profiles::accent(1.0) } else { rgba(1.0, 1.0, 1.0, 0.28) };
                                if let Some(x) = br(c) { dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 2.5, radiusY: 2.5 }, &x); }
                            }
                        }
                    }
                    Part::Anchor(a) => {
                        let sel = *a == pv.opts.anchor;
                        if sel || hot { if let Some(x) = br(rgba(1.0, 1.0, 1.0, if sel { 0.15 } else { 0.07 })) { dc.FillRoundedRectangle(&rrect(rect(r.left + 1.0, r.top, r.right - 1.0, r.bottom), 7.0), &x); } }
                        txt(&pv.f_btn, a.glyph(), *r, rgba(1.0, 1.0, 1.0, if sel { 0.95 } else if hot { 0.8 } else { 0.5 }));
                    }
                    Part::Zone(z) => {
                        let sel = *z == pv.opts.zone;
                        if sel || hot { if let Some(x) = br(rgba(1.0, 1.0, 1.0, if sel { 0.15 } else { 0.07 })) { dc.FillRoundedRectangle(&rrect(rect(r.left + 1.0, r.top, r.right - 1.0, r.bottom), 7.0), &x); } }
                        txt(&pv.f_btn, i18n::t(z.short()), *r, rgba(1.0, 1.0, 1.0, if sel { 0.95 } else if hot { 0.8 } else { 0.5 }));
                    }
                    Part::Cancel(l) => {
                        if hot { if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.08)) { dc.FillRoundedRectangle(&pill, &x); } }
                        txt(&pv.f_btn, l, *r, rgba(1.0, 1.0, 1.0, 0.72));
                    }
                    Part::PPrev | Part::PNext => {
                        if hot { if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.08)) { dc.FillRoundedRectangle(&rrect(rect(r.left + 1.0, r.top, r.right - 1.0, r.bottom), 7.0), &x); } }
                        let g = if matches!(part, Part::PPrev) { "\u{E76B}" } else { "\u{E76C}" };
                        txt(&pv.f_icon, g, *r, rgba(1.0, 1.0, 1.0, if hot { 0.95 } else { 0.72 }));
                    }
                    Part::Label(l) => txt(&pv.f_btn, l, *r, rgba(1.0, 1.0, 1.0, 0.90)),
                    Part::Sep => {
                        let cx = ((r.left + r.right) / 2.0).round() + 0.5;
                        if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.12)) { dc.DrawLine(Vector2 { X: cx, Y: r.top + 6.0 }, Vector2 { X: cx, Y: r.bottom - 6.0 }, &x, 1.0, None); }
                    }
                }
                if id != 0 { hits.push((*r, id)); }
            }
            if dc.EndDraw(None, None).is_err() || gpu.swap.Present(1, DXGI_PRESENT(0)).is_err() { pv.bar_gpu = None; }
        }
        pv.hits = hits;
    });
}

/// Pulsar un trozo de la barra (o su tecla).
fn act(id: u32) {
    let st = PV.with(|p| p.borrow().as_ref().map(|pv| (pv.opts, pv.alt, pv.n_alt)));
    let Some((o, alt, n)) = st else { return };
    match id {
        ID_APPLY => apply_now(),
        ID_CANCEL => close(),
        ID_NEXT if is_profile() => step_profile(1),
        ID_NEXT => if n > 1 { recompute(None, (alt + 1) % n) },
        ID_PPREV => step_profile(-1),
        ID_PNEXT => step_profile(1),
        i if (ID_ANCHOR..ID_ANCHOR + 8).contains(&i) => { let a = Anchor::ALL[(i - ID_ANCHOR) as usize]; if a != o.anchor { recompute(Some(Opts { anchor: a, ..o }), 0); } }
        i if (ID_ZONE..ID_ZONE + 4).contains(&i) => { let z = Zone::ALL[(i - ID_ZONE) as usize]; if z != o.zone { recompute(Some(Opts { zone: z, ..o }), 0); } }
        _ => {}
    }
}

/// Alternativa anterior (flechas izquierda y arriba).
fn prev_alt() {
    if is_profile() { step_profile(-1); return; }
    let st = PV.with(|p| p.borrow().as_ref().map(|pv| (pv.alt, pv.n_alt)));
    if let Some((alt, n)) = st { if n > 1 { recompute(None, (alt + n - 1) % n); } }
}

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                paint_bar(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
            WM_MOUSEMOVE => {
                let (x, y) = lp_xy(lp);
                let s = scale_of(hwnd);
                let (x, y) = (x as f32 / s, y as f32 / s);
                let ch = PV.with(|p| {
                    let mut b = p.borrow_mut();
                    let pv = b.as_mut()?;
                    let h = pv.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, id)| *id);
                    let c = h != pv.hover;
                    pv.hover = h;
                    Some(c)
                }).unwrap_or(false);
                if ch { let _ = InvalidateRect(Some(hwnd), None, false); }
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut tme);
                LRESULT(0)
            }
            WM_MOUSELEAVE => { PV.with(|p| if let Some(pv) = p.borrow_mut().as_mut() { pv.hover = None; }); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            WM_LBUTTONUP => {
                let (x, y) = lp_xy(lp);
                let s = scale_of(hwnd);
                let (x, y) = (x as f32 / s, y as f32 / s);
                let id = PV.with(|p| p.borrow().as_ref().and_then(|pv| pv.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, id)| *id)));
                if let Some(id) = id { act(id); }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                match VIRTUAL_KEY(wp.0 as u16) {
                    VK_RETURN => apply_now(),
                    VK_ESCAPE => close(),
                    VK_RIGHT | VK_DOWN | VK_TAB => act(ID_NEXT),
                    VK_LEFT | VK_UP => prev_alt(),
                    _ => {}
                }
                LRESULT(0)
            }
            WM_TIMER if wp.0 == TIMER_ANIM => {
                let done = PV.with(|p| p.borrow().as_ref().is_none_or(|pv| pv.t0.elapsed().as_secs_f32() >= ANIM_S + 0.05));
                if done { let _ = KillTimer(Some(hwnd), TIMER_ANIM); }
                redraw();
                LRESULT(0)
            }
            WM_SIZE => { PV.with(|p| if let Some(pv) = p.borrow_mut().as_mut() { if pv.bar == hwnd { pv.bar_gpu = None; } }); let _ = InvalidateRect(Some(hwnd), None, false); LRESULT(0) }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}

// ---------------------------------------------------------------- capas con los contornos
fn paint_layer(hwnd: HWND) {
    PV.with(|p| {
        let mut b = p.borrow_mut();
        let Some(pv) = b.as_mut() else { return };
        let rs = shown(pv);
        let Some(k) = pv.layers.iter().position(|l| l.hwnd == hwnd) else { return };
        if pv.layers[k].gpu.is_none() { pv.layers[k].gpu = target(hwnd); }
        let bounds = pv.layers[k].bounds;
        let s = scale_of(hwnd);
        let Some(gpu) = pv.layers[k].gpu.as_ref() else { return };
        let dc = &gpu.dc;
        let mut lost = false;
        unsafe {
            dc.BeginDraw();
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            let br = |c: D2D1_COLOR_F| dc.CreateSolidColorBrush(&c, None).ok();
            let fac = dc.GetFactory().ok();
            let dash = fac.as_ref().and_then(|f| f.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, dashStyle: D2D1_DASH_STYLE_DASH, ..Default::default() }, None).ok());
            let loc = |r: &RECT| rect((r.left - bounds.left) as f32 / s, (r.top - bounds.top) as f32 / s, (r.right - bounds.left) as f32 / s, (r.bottom - bounds.top) as f32 / s);
            // Un velo muy suave para que los contornos se lean sobre cualquier fondo
            if let Some(x) = br(rgba(0.0, 0.0, 0.0, 0.16)) { dc.FillRectangle(&rect(0.0, 0.0, (bounds.right - bounds.left) as f32 / s, (bounds.bottom - bounds.top) as f32 / s), &x); }
            // La zona elegida (si no es «lo justo»), muy suave
            if pv.opts.zone != Zone::Fit {
                if let Some(m) = pv.sc.mons.iter().find(|m| m.bounds == bounds) {
                    let z = loc(&pack::zone_rect(m.work, m.s, pv.opts));
                    if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.18)) { dc.DrawRoundedRectangle(&rrect(rect(z.left - 8.0, z.top - 8.0, z.right + 8.0, z.bottom + 8.0), 18.0), &x, 1.0, dash.as_ref()); }
                }
            }
            // (los que se quitan, debajo de los demás)
            let mut ord: Vec<usize> = (0..rs.len()).collect();
            ord.sort_by_key(|&i| (pv.marks.get(i).is_none_or(|m| m.st != 2), i));
            for i in ord {
                let r = &rs[i];
                if r.right <= bounds.left || r.left >= bounds.right || r.bottom <= bounds.top || r.top >= bounds.bottom { continue; }
                let Some(mk) = pv.marks.get(i).copied() else { continue };
                let (kind, pin, z) = (mk.kind, mk.pin, mk.sz);
                // Los que se quitan (perfil): tenues y a trazos
                let gone = mk.st == 2;
                let q = loc(r);
                let rr = rrect(rect(q.left + 1.0, q.top + 1.0, q.right - 1.0, q.bottom - 1.0), 14.0);
                let soft = pin || gone;
                if let Some(x) = br(rgba(0.06, 0.06, 0.07, if gone { 0.22 } else if pin { 0.40 } else { 0.66 })) { dc.FillRoundedRectangle(&rr, &x); }
                if let Some(x) = br(rgba(1.0, 1.0, 1.0, if gone { 0.30 } else if pin { 0.40 } else { 0.80 })) { dc.DrawRoundedRectangle(&rr, &x, 1.5, if soft { dash.as_ref() } else { None }); }
                // Nombre y tamaño en el centro (con el diseño si no es el clásico; «nuevo» o «se quita» en un perfil)
                let (cy, w) = ((q.top + q.bottom) / 2.0, q.right - q.left - 24.0);
                let name = kind.label();
                let mut det = format!("{} · {}", i18n::t(z.name()), z.short());
                if mk.var > 0 { if let Some(v) = variants(kind).get(mk.var) { det = format!("{det} · {}", i18n::t(*v)); } }
                if mk.st == 1 { det = format!("{} · {det}", i18n::t("Nuevo")); }
                if gone { det = i18n::t("Se quita").to_string(); }
                let tr = |t: f32, b2: f32| rect(q.left + 12.0, t, q.left + 12.0 + w.max(10.0), b2);
                if let Some(x) = br(rgba(1.0, 1.0, 1.0, if gone { 0.40 } else if pin { 0.55 } else { 0.92 })) { dc.DrawText(&wide(name), &pv.f_name, &tr(cy - 20.0, cy + 1.0), &x, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL); }
                if let Some(x) = br(rgba(1.0, 1.0, 1.0, if gone { 0.36 } else { 0.48 })) { dc.DrawText(&wide(&det), &pv.f_small, &tr(cy + 1.0, cy + 19.0), &x, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL); }
                // Fijado: una chincheta arriba a la derecha
                if pin { if let Some(x) = br(rgba(1.0, 1.0, 1.0, 0.6)) { dc.DrawText(&wide("\u{E718}"), &pv.f_icon, &rect(q.right - 30.0, q.top + 6.0, q.right - 8.0, q.top + 28.0), &x, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); } }
            }
            if dc.EndDraw(None, None).is_err() || gpu.swap.Present(1, DXGI_PRESENT(0)).is_err() { lost = true; }
        }
        if lost { pv.layers[k].gpu = None; }
    });
}

unsafe extern "system" fn layer_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                BeginPaint(hwnd, &mut ps);
                paint_layer(hwnd);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
}
