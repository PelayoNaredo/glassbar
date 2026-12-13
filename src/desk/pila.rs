//! Pilas inteligentes de widgets (como la Smart Stack de iOS y macOS): varios widgets del mismo tamaño
//! comparten un hueco del escritorio. Solo el de delante tiene ventana; los demás esperan «aparcados» (ni
//! quitados ni con ventana) y entran en su lugar al pasar la pila.
//!
//! - Se pasa de uno a otro con la rueda del ratón: encima de los puntos (borde derecho), siempre; en el
//!   resto del widget, cuando el widget no usa la rueda para lo suyo (Calendario grande, Noticias…). El
//!   nuevo entra deslizándose en vertical (directo con «Reducir movimiento») y los puntos marcan cuál se ve.
//! - Se crea desde el clic derecho de un widget («Apilar con…», solo los del mismo tamaño) o soltándolo
//!   encima de otro del mismo tamaño con **Ctrl** pulsado (sin Ctrl, soltar encima sigue recolocando como
//!   siempre). El soltado queda delante, en el sitio del otro.
//! - «Sacar de la pila» deja el de delante al lado (la pila sigue con el siguiente); «Quitar» lo quita
//!   del escritorio y de la pila. Al cambiar el tamaño del de delante cambian todos (el que no lo admite
//!   sale de la pila).
//! - Rotación inteligente (`pilas_rotacion`, encendida por defecto): cada pila enseña sola el widget más
//!   útil según la hora y si suena música (`elegir`, reglas fijas). Solo cambia cuando cambia lo que toca
//!   (otra franja del día, empieza la música): lo que se elige a mano se respeta hasta entonces.
//!
//! En widgets.ini: `pilas = calendario,*tiempo,musica; sistema,proyectos` (el `*` marca el de delante; el
//! primero si no hay). Sin la clave no hay pilas: los ficheros de antes cargan igual.

use super::*;

/// Una pila: sus widgets en orden (de arriba abajo, como los puntos) y cuál se ve.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pila { pub kinds: Vec<Kind>, pub front: usize }

impl Pila {
    pub fn front_kind(&self) -> Kind { self.kinds[self.front.min(self.kinds.len().saturating_sub(1))] }
}

/// Cambio de widget en curso en una ventana de la pila: cuándo empezó, hacia dónde (+1: el nuevo entra
/// desde abajo, como al girar la rueda hacia ti), si es el que entra y desde qué punto viene el marcador.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Swap { pub at: Instant, pub dir: f32, pub incoming: bool, pub from: f32 }

/// Duración del deslizamiento entre widgets (s).
pub(crate) const SWAP_S: f32 = 0.40;

fn kind_of(key: &str) -> Option<Kind> { ALL.iter().copied().find(|k| k.key() == key) }

// ---------------------------------------------------------------- guardado (funciones puras)
/// Lee `pilas` (sin repetidos ni claves desconocidas; las de menos de dos widgets se descartan).
pub(crate) fn parse(s: &str) -> Vec<Pila> {
    let mut out: Vec<Pila> = Vec::new();
    for part in s.split(';') {
        let (mut kinds, mut front) = (Vec::new(), 0);
        for it in part.split(',') {
            let it = it.trim();
            let (star, key) = match it.strip_prefix('*') { Some(r) => (true, r.trim()), None => (false, it) };
            let Some(k) = kind_of(key) else { continue };
            if kinds.contains(&k) || out.iter().any(|p| p.kinds.contains(&k)) { continue; }
            if star { front = kinds.len(); }
            kinds.push(k);
        }
        if kinds.len() >= 2 { out.push(Pila { kinds, front }); }
    }
    out
}

/// Lo contrario de `parse`.
pub(crate) fn format(v: &[Pila]) -> String {
    v.iter().filter(|p| p.kinds.len() >= 2).map(|p| {
        p.kinds.iter().enumerate().map(|(i, k)| if i == p.front { format!("*{}", k.key()) } else { k.key().to_string() }).collect::<Vec<_>>().join(",")
    }).collect::<Vec<_>>().join("; ")
}

/// Sin los widgets quitados (`ocultos`); una pila que se queda con uno deja de serlo.
pub(crate) fn normalize(v: Vec<Pila>, hidden: &[Kind]) -> Vec<Pila> {
    v.into_iter().filter_map(|mut p| {
        let fk = p.front_kind();
        p.kinds.retain(|k| !hidden.contains(k));
        if p.kinds.len() < 2 { return None; }
        p.front = p.kinds.iter().position(|k| *k == fk).unwrap_or(0);
        Some(p)
    }).collect()
}

/// Sin `k`. Si era el de delante, pasa delante el siguiente (o el anterior si era el último).
pub(crate) fn without(v: &[Pila], k: Kind) -> Vec<Pila> {
    v.iter().cloned().filter_map(|mut p| {
        let Some(i) = p.kinds.iter().position(|x| *x == k) else { return Some(p) };
        let was_front = p.front == i;
        let fk = p.front_kind();
        p.kinds.remove(i);
        if p.kinds.len() < 2 { return None; }
        p.front = if was_front { i.min(p.kinds.len() - 1) } else { p.kinds.iter().position(|x| *x == fk).unwrap_or(0) };
        Some(p)
    }).collect()
}

/// Suelta `dropped` (con su pila, si tiene) sobre `onto` (o su pila): una sola pila, con los de `onto`
/// primero y `dropped` delante.
pub(crate) fn join(v: &[Pila], onto: Kind, dropped: Kind) -> Vec<Pila> {
    let take = |k: Kind| v.iter().find(|p| p.kinds.contains(&k)).map(|p| p.kinds.clone()).unwrap_or_else(|| vec![k]);
    let mut kinds = take(onto);
    for k in take(dropped) { if !kinds.contains(&k) { kinds.push(k); } }
    let mut out: Vec<Pila> = v.iter().filter(|p| !p.kinds.contains(&onto) && !p.kinds.contains(&dropped)).cloned().collect();
    if kinds.len() >= 2 {
        let front = kinds.iter().position(|k| *k == dropped).unwrap_or(0);
        out.push(Pila { kinds, front });
    }
    out
}

/// Pila que contiene `k`.
pub(crate) fn find(v: &[Pila], k: Kind) -> Option<usize> { v.iter().position(|p| p.kinds.contains(&k)) }

// ---------------------------------------------------------------- rotación inteligente (pura)
/// El widget que más sirve ahora (índice en `kinds`), con reglas fijas: si suena algo, la música (o el
/// visualizador); si no, según la franja del día (mañana: calendario y tareas; mediodía: tiempo y
/// noticias; tarde: proyectos y bolsa; noche: fotos y relojes). `None` si no hay ninguno de la franja.
pub(crate) fn elegir(kinds: &[Kind], hora: u32, sonando: bool) -> Option<usize> {
    use Kind::*;
    let pos = |k: &Kind| kinds.iter().position(|x| x == k);
    if sonando { if let Some(i) = [Music, Visual].iter().find_map(pos) { return Some(i); } }
    let pref: &[Kind] = match hora % 24 {
        6..=10 => &[Calendar, Todo, Weather, News, Countdown],
        11..=14 => &[Weather, News, Stocks, Calendar],
        15..=19 => &[Projects, Todo, Stocks, System, Calendar],
        _ => &[Photos, Clocks, Countdown, Music, Weather],
    };
    pref.iter().find_map(pos)
}

// ---------------------------------------------------------------- animación (pura)
/// Suavizado del deslizamiento: rápido al empezar y frenando al llegar.
pub(crate) fn ease(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }

/// Desplazamiento vertical (DIP) y opacidad de un widget a mitad del cambio: `k` de 0 a 1 (sin suavizar),
/// `dir` +1 si el nuevo entra desde abajo, `h` el alto. Los dos van pegados (el que entra ocupa lo que
/// deja el que sale), como una rueda.
pub(crate) fn slide(k: f32, dir: f32, h: f32, incoming: bool) -> (f32, f32) {
    let e = ease(k);
    if incoming { (dir * h * (1.0 - e), 0.35 + 0.65 * e) } else { (-dir * h * e, 1.0 - e) }
}

/// Centros (y) de los puntos de una pila de `n` en un widget de alto `h`, y la x de la columna.
pub(crate) fn dots_layout(n: usize, w: f32, h: f32) -> (f32, Vec<f32>) {
    const PITCH: f32 = 10.0;
    let y0 = h / 2.0 - (n.saturating_sub(1)) as f32 * PITCH / 2.0;
    (w - 8.0, (0..n).map(|i| y0 + i as f32 * PITCH).collect())
}

/// Puntos de la pila en el borde derecho: uno por widget, el que se ve como una píldora más clara (con
/// `pos` con decimales mientras cambia: la píldora se desliza de un punto al otro).
pub(crate) fn draw_dots(ui: &Ui, w: f32, h: f32, n: usize, pos: f32) {
    if n < 2 { return; }
    let (x, ys) = dots_layout(n, w, h);
    let r = 2.2;
    let pos = pos.clamp(0.0, (n - 1) as f32);
    let ya = ys[0] + (ys[n - 1] - ys[0]) * if n > 1 { pos / (n - 1) as f32 } else { 0.0 };
    let dim = ui.brush(popup::ink_color(ui.ink, 0.30));
    let on = ui.brush(popup::ink_color(ui.ink, 0.92));
    unsafe {
        for y in &ys {
            // (debajo de la píldora no hace falta)
            if (y - ya).abs() < 6.0 { continue; }
            if let Some(sh) = &ui.shadow { ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y + 0.6 }, radiusX: r + 0.6, radiusY: r + 0.6 }, sh); }
            ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: *y }, radiusX: r, radiusY: r }, &dim);
        }
        let pill = rrect(rect(x - r, ya - 6.0, x + r, ya + 6.0), r);
        if let Some(sh) = &ui.shadow { ui.rt.FillRoundedRectangle(&rrect(rect(x - r - 0.6, ya - 6.0, x + r + 0.6, ya + 6.6), r + 0.6), sh); }
        ui.rt.FillRoundedRectangle(&pill, &on);
    }
}

/// ¿Cae el cursor (`c`) sobre alguno de `cands` del tamaño `mine`? (soltar con Ctrl para apilar)
pub(crate) fn target_at(c: POINT, cands: &[(RECT, Sz)], mine: Sz) -> Option<usize> {
    cands.iter().position(|(r, z)| *z == mine && c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom)
}

// ---------------------------------------------------------------- estado (widgets.ini)
thread_local! {
    /// Pilas leídas de widgets.ini (se olvidan al escribirlo: `forget_cache`)
    static CACHE: RefCell<Option<Vec<Pila>>> = const { RefCell::new(None) };
    /// Lo último que eligió la rotación en cada pila (por sus widgets): solo se cambia cuando cambia
    static AUTO: RefCell<HashMap<String, Kind>> = RefCell::new(HashMap::new());
}

pub(crate) fn forget_cache() { CACHE.with(|c| *c.borrow_mut() = None); }

/// Las pilas guardadas (sin los widgets quitados).
pub(crate) fn load() -> Vec<Pila> {
    if let Some(v) = CACHE.with(|c| c.borrow().clone()) { return v; }
    let txt = ini();
    let hidden: Vec<Kind> = ALL.iter().copied().filter(|k| is_hidden_in(&txt, *k)).collect();
    let v = normalize(parse(&ini_get(&txt, "pilas").unwrap_or_default()), &hidden);
    CACHE.with(|c| *c.borrow_mut() = Some(v.clone()));
    v
}

fn store(v: Vec<Pila>) {
    set_ini_value("pilas", &format(&v));
    CACHE.with(|c| *c.borrow_mut() = Some(v));
    // Los puntos de todas (una pila nueva, una que se deshace…)
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

/// Deshace todas las pilas (al aplicar un perfil de widgets, que dice él solo qué se ve y dónde).
pub(crate) fn clear() { if !load().is_empty() { store(Vec::new()); } }

/// ¿Rotación inteligente? (por defecto sí, como en iOS)
pub fn rotation_on() -> bool { ini_value("pilas_rotacion").is_none_or(|v| v != "0") }
pub fn toggle_rotation() {
    set_ini_value("pilas_rotacion", if rotation_on() { "0" } else { "1" });
    AUTO.with(|a| a.borrow_mut().clear());
}

/// Puntos de la pila de `k` (cuántos y cuál se ve), si está en una.
pub(crate) fn dots(k: Kind) -> Option<(usize, usize)> { load().into_iter().find(|p| p.kinds.contains(&k)).map(|p| (p.kinds.len(), p.front)) }

/// ¿Está `k` en una pila sin ser el de delante? (entonces no tiene ventana: no se pone)
pub(crate) fn parked(k: Kind) -> bool { load().iter().any(|p| p.kinds.contains(&k) && p.front_kind() != k) }

/// ¿Está aparcado en una pila que se ve? (cuenta como puesto: en los menús sale marcado)
pub(crate) fn parked_shown(k: Kind) -> bool {
    load().iter().any(|p| p.kinds.contains(&k) && p.front_kind() != k && live_hwnd(p.front_kind()).is_some())
}

fn live_hwnd(k: Kind) -> Option<HWND> { DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) }

fn ocultos_add(k: Kind) {
    let mut hidden: Vec<String> = ini_value("ocultos").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    if !hidden.iter().any(|h| h == k.key()) { hidden.push(k.key().to_string()); }
    set_ini_value("ocultos", &hidden.join(","));
}

fn busy(h: HWND) -> bool {
    with_dw(h, |w| w.swap.is_some() || w.dying.is_some() || w.drag.is_some_and(|d| d.2) || w.resize.is_some() || w.morph.is_some() || w.glide.is_some() || w.slide.is_some()).unwrap_or(true)
}

// ---------------------------------------------------------------- cambiar de widget
/// Pone `to` delante de la pila de la ventana `h` (que es la del de delante): entra deslizándose desde
/// `dir` (+1 abajo, -1 arriba) mientras el otro sale por el lado contrario.
pub(crate) fn show(h: HWND, to: Kind, dir: f32) {
    let Some(k) = with_dw(h, |w| w.kind) else { return };
    let mut v = load();
    let Some(si) = find(&v, k) else { return };
    let Some(ti) = v[si].kinds.iter().position(|x| *x == to) else { return };
    if v[si].front_kind() != k || to == k { return; }
    let from = v[si].front as f32;
    v[si].front = ti;
    store(v);
    let r = win_rect(h);
    let (_, ms) = monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    set_px_scale(to, ms);
    let (wpx, hpx) = grid::size_px(sz(to), ms);
    set_ini_value(&pos_key(to), &format!("{},{}", r.left, r.top));
    create(to, r.left, r.top, wpx, hpx, 0);
    let Some(nh) = live_hwnd(to) else { return };
    // La tinta del que se va (sin un fotograma con la de por defecto)
    let ink = with_dw(h, |w| (w.light, w.ink));
    let past = |s: u64| Instant::now().checked_sub(Duration::from_secs(s)).unwrap_or_else(Instant::now);
    if crate::card::reduced_motion() {
        // Sin animación: el viejo se va en el próximo fotograma y el nuevo sale ya entero
        with_dw(h, |w| w.dying = Some(past(1)));
        with_dw(nh, |w| { w.born = past(3); if let Some((l, i)) = ink { w.light = l; w.ink = i; } });
    } else {
        let at = Instant::now();
        with_dw(h, |w| { w.dying = Some(at); w.swap = Some(Swap { at, dir, incoming: false, from }); w.hover = None; });
        with_dw(nh, |w| { w.born = past(3); w.swap = Some(Swap { at, dir, incoming: true, from }); if let Some((l, i)) = ink { w.light = l; w.ink = i; } });
    }
    unsafe {
        SetTimer(Some(h), TIMER_FADE, 15, None);
        let _ = InvalidateRect(Some(h), None, false);
        let _ = InvalidateRect(Some(nh), None, false);
    }
    save(true);
}

/// Rueda sobre la ventana `h`: si es de una pila, pasa al siguiente (hacia ti) o al anterior. Devuelve
/// si la usó (dentro de una pila siempre: a mitad de un cambio o en un extremo no hace nada).
pub(crate) fn wheel(h: HWND, d: i32) -> bool {
    let Some(k) = with_dw(h, |w| w.kind) else { return false };
    let v = load();
    let Some(si) = find(&v, k) else { return false };
    if busy(h) { with_dw(h, |w| w.wheel_acc = 0); return true; }
    // (los paneles táctiles mandan trocitos: se suman hasta un paso de rueda)
    let acc = with_dw(h, |w| { w.wheel_acc += d; w.wheel_acc }).unwrap_or(0);
    if acc.abs() < 120 { return true; }
    with_dw(h, |w| w.wheel_acc = 0);
    let dir: i32 = if acc < 0 { 1 } else { -1 };
    let p = &v[si];
    let next = p.front as i32 + dir;
    if next < 0 || next >= p.kinds.len() as i32 { return true; }
    show(h, p.kinds[next as usize], dir as f32);
    true
}

/// ¿Está el punto (x en DIP de la ventana) sobre la columna de puntos de una pila?
pub(crate) fn on_dots(h: HWND, x: f32) -> bool {
    with_dw(h, |w| x >= w.dims.0 - 28.0 && dots(w.kind).is_some()).unwrap_or(false)
}

/// Cada pocos segundos, en la ventana de delante de una pila: la rotación inteligente.
pub(crate) fn auto_tick(h: HWND) {
    if !rotation_on() { return; }
    let Some((k, inside)) = with_dw(h, |w| (w.kind, w.mouse.0 >= 0.0)) else { return };
    // (con el ratón encima no se cambia nada debajo de él)
    if inside || busy(h) { return; }
    let v = load();
    let Some(p) = v.iter().find(|p| p.front_kind() == k && p.kinds.contains(&k)) else { return };
    let now = local_now();
    let playing = crate::MEDIA.lock().map(|m| m.as_ref().is_some_and(|m| m.playing)).unwrap_or(false);
    let Some(i) = elegir(&p.kinds, now.wHour as u32, playing) else { return };
    let want = p.kinds[i];
    let mut keys: Vec<&str> = p.kinds.iter().map(|k| k.key()).collect();
    keys.sort();
    let sig = keys.join(",");
    if AUTO.with(|a| a.borrow_mut().insert(sig, want)) == Some(want) { return; }
    if want != k { show(h, want, if i > p.front { 1.0 } else { -1.0 }); }
}

// ---------------------------------------------------------------- crear y deshacer
/// Widgets puestos (no `h`) del mismo tamaño que el de `h`: con los que se puede apilar.
pub(crate) fn candidates(h: HWND) -> Vec<(HWND, Kind)> {
    let Some(k) = with_dw(h, |w| w.kind) else { return Vec::new() };
    let mine = sz(k);
    DESKS.with(|d| d.borrow().iter().filter(|w| w.hwnd != h && w.dying.is_none() && sz(w.kind) == mine).map(|w| (w.hwnd, w.kind)).collect())
}

/// Con Ctrl pulsado durante un arrastre: el widget del mismo tamaño bajo el cursor (soltar = apilar).
pub(crate) fn ctrl_target(h: HWND) -> Option<HWND> {
    if unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } >= 0 { return None; }
    let k = with_dw(h, |w| w.kind)?;
    let mut c = POINT::default();
    unsafe { let _ = GetCursorPos(&mut c); }
    let cands: Vec<(HWND, RECT, Sz)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.hwnd != h && w.dying.is_none()).map(|w| (w.hwnd, win_rect(w.hwnd), sz(w.kind))).collect());
    let rs: Vec<(RECT, Sz)> = cands.iter().map(|c| (c.1, c.2)).collect();
    target_at(c, &rs, sz(k)).map(|i| cands[i].0)
}

/// Apila el widget de `a` sobre el de `b` (mismo tamaño): `a` se desliza al sitio de `b`, que se aparca
/// en la pila (con su animación de salida), y queda delante.
pub(crate) fn stack_onto(a: HWND, b: HWND) {
    let (Some(ka), Some(kb)) = (with_dw(a, |w| w.kind), with_dw(b, |w| w.kind)) else { return };
    if ka == kb || sz(ka) != sz(kb) { return; }
    store(join(&load(), kb, ka));
    let ra = win_rect(a);
    let rb = win_rect(b);
    retire(b);
    set_ini_value(&pos_key(ka), &format!("{},{}", rb.left, rb.top));
    with_dw(a, |w| { w.glide = Some((POINT { x: ra.left, y: ra.top }, POINT { x: rb.left, y: rb.top }, Instant::now())); w.slide = None; });
    unsafe {
        SetTimer(Some(a), TIMER_GLIDE, 10, None);
        let _ = InvalidateRect(Some(a), None, false);
    }
    AUTO.with(|x| x.borrow_mut().clear());
    // Queda un hueco: ya no hay orden que deshacer y, con «Ordenar solos», se reordena
    arrange::forget();
    arrange::after_change();
}

/// «Sacar de la pila»: el de delante (`h`) se aparta al sitio libre más cercano y la pila sigue en su
/// sitio con el siguiente.
pub(crate) fn take_out(h: HWND) {
    let Some(k) = with_dw(h, |w| w.kind) else { return };
    let v = load();
    if find(&v, k).is_none() { return; }
    let nv = without(&v, k);
    // El que queda delante (aunque la pila se deshaga, el que queda solo sigue en el sitio)
    let rest = v[find(&v, k).unwrap_or(0)].kinds.iter().copied().filter(|x| *x != k).collect::<Vec<_>>();
    let next = nv.iter().find(|p| rest.iter().any(|r| p.kinds.contains(r))).map(|p| p.front_kind()).or_else(|| rest.first().copied());
    store(nv);
    let r = win_rect(h);
    let (wa, s) = monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    // Fuera de la pila: el sitio libre más cercano, sin pisar a nadie ni el hueco de la pila
    let mut others = live_rects(Some(h));
    others.push(r);
    let to = settle(wa, s, r, &others, arrange::snap_on());
    with_dw(h, |w| w.glide = Some((POINT { x: r.left, y: r.top }, POINT { x: to.left, y: to.top }, Instant::now())));
    unsafe { SetTimer(Some(h), TIMER_GLIDE, 10, None); }
    if let Some(n) = next {
        set_px_scale(n, s);
        let (wpx, hpx) = grid::size_px(sz(n), s);
        set_ini_value(&pos_key(n), &format!("{},{}", r.left, r.top));
        create(n, r.left, r.top, wpx, hpx, 0);
    }
    AUTO.with(|x| x.borrow_mut().clear());
    arrange::forget();
    arrange::after_change();
}

/// Quitar un widget que está en una pila que se ve (menú de la barra, Configuración, clic derecho o la
/// papelera): sale de la pila y queda quitado; si era el de delante, entra el siguiente. Devuelve si
/// estaba en una pila (entonces ya está hecho).
pub(crate) fn remove(k: Kind) -> bool {
    let v = load();
    let Some(si) = find(&v, k) else { return false };
    let front = v[si].front_kind();
    let fh = live_hwnd(front);
    // Sin la pila a la vista (widgets apagados) lo hace lo de siempre (encenderlos)
    if fh.is_none() { return false; }
    if front != k {
        store(without(&v, k));
        ocultos_add(k);
        return true;
    }
    let Some(h) = fh else { return false };
    // (a mitad de un cambio de la pila no se toca)
    if with_dw(h, |w| w.swap.is_some()).unwrap_or(false) { return true; }
    // Su sitio se guarda antes (al volver a ponerlo sale ahí, al lado de la pila)
    save(true);
    let i = v[si].kinds.iter().position(|x| *x == k).unwrap_or(0);
    let n = v[si].kinds.len();
    let next = v[si].kinds[if i + 1 < n { i + 1 } else { i - 1 }];
    let dir = if i + 1 < n { 1.0 } else { -1.0 };
    // Primero entra el siguiente (con la pila aún entera, para la animación de los puntos) y después
    // `k` sale de la pila
    show(h, next, dir);
    store(without(&load(), k));
    ocultos_add(k);
    save(true);
    true
}

/// El tamaño de `k` acaba de cambiar: si es el de delante, cambian con él los de su pila (el que no
/// admite ese tamaño sale de la pila y se pone aparte); si estaba aparcado y ya no encaja, sale de la pila.
pub(crate) fn sync_size(k: Kind) {
    let v = load();
    let Some(si) = find(&v, k) else { return };
    let p = v[si].clone();
    let s = sz(k);
    if p.front_kind() != k {
        if sz(p.front_kind()) != s {
            store(without(&v, k));
            if live_hwnd(p.front_kind()).is_some() { place(k, 0); }
        }
        return;
    }
    for m in p.kinds.iter().copied().filter(|m| *m != k) {
        if sz(m) == s { continue; }
        if all_sizes(m).contains(&s) { set_sz(m, s); }
        else {
            store(without(&load(), m));
            place(m, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;

    #[test]
    fn guardado_y_carga() {
        let v = vec![Pila { kinds: vec![Calendar, Weather, Music], front: 1 }, Pila { kinds: vec![System, Projects], front: 0 }];
        let s = format(&v);
        assert_eq!(s, "calendario,*tiempo,musica; *sistema,proyectos");
        assert_eq!(parse(&s), v);
        // Sin marca, el primero; espacios, claves desconocidas, repetidos y pilas de uno no cuentan
        assert_eq!(parse(" tiempo , musica "), vec![Pila { kinds: vec![Weather, Music], front: 0 }]);
        assert_eq!(parse("tiempo,nada,tiempo,*musica;musica,sistema;bolsa"), vec![Pila { kinds: vec![Weather, Music], front: 1 }]);
        assert_eq!(parse(""), vec![]);
        assert_eq!(format(&[]), "");
    }

    #[test]
    fn ficheros_viejos_sin_pilas() {
        // Un widgets.ini de antes (sin la clave): ninguna pila, nadie aparcado
        let viejo = "activados = 1\nocultos = fotos\nestilo = flotante\ntiempo.3 = 100,40\ntam_tiempo = grande\nnuevos_v4 = 1\n";
        assert_eq!(ini_get(viejo, "pilas"), None);
        assert!(parse(&ini_get(viejo, "pilas").unwrap_or_default()).is_empty());
        // La rotación no confunde su clave con la de las pilas
        let nuevo = "pilas_rotacion = 0\npilas = tiempo,*musica\n";
        assert_eq!(ini_get(nuevo, "pilas").as_deref(), Some("tiempo,*musica"));
        assert_eq!(ini_get(nuevo, "pilas_rotacion").as_deref(), Some("0"));
    }

    #[test]
    fn quitados_y_cambios() {
        // Un widget quitado sale de su pila (y una pila de uno deja de serlo)
        let v = parse("calendario,*tiempo,musica; sistema,proyectos");
        let n = normalize(v.clone(), &[Weather, Projects]);
        assert_eq!(n, vec![Pila { kinds: vec![Calendar, Music], front: 0 }]);
        // Quitar el de delante: pasa el siguiente (o el anterior si era el último)
        assert_eq!(format(&without(&v, Weather)), "calendario,*musica; *sistema,proyectos");
        assert_eq!(format(&without(&parse("tiempo,*musica,calendario"), Calendar)), "tiempo,*musica");
        assert_eq!(format(&without(&parse("tiempo,musica,*calendario"), Calendar)), "tiempo,*musica");
        assert_eq!(format(&without(&v, System)), "calendario,*tiempo,musica");
        // Apilar: el soltado delante, con los del otro primero; dos pilas se juntan
        assert_eq!(format(&join(&[], Weather, Music)), "tiempo,*musica");
        assert_eq!(format(&join(&v, Weather, Clocks)), "*sistema,proyectos; calendario,tiempo,musica,*relojes");
        assert_eq!(format(&join(&v, Calendar, Projects)), "calendario,tiempo,musica,sistema,*proyectos");
        assert_eq!(find(&v, Projects), Some(1));
        assert_eq!(find(&v, Stocks), None);
    }

    #[test]
    fn rotacion_por_hora() {
        let k = [Calendar, Weather, Music, Projects];
        assert_eq!(elegir(&k, 8, false), Some(0)); // mañana: calendario
        assert_eq!(elegir(&k, 12, false), Some(1)); // mediodía: tiempo
        assert_eq!(elegir(&k, 17, false), Some(3)); // tarde: proyectos
        assert_eq!(elegir(&k, 22, false), Some(2)); // noche: música
        assert_eq!(elegir(&k, 3, false), Some(2));
        // Si suena algo, la música a cualquier hora (o el visualizador si no hay música)
        assert_eq!(elegir(&k, 8, true), Some(2));
        assert_eq!(elegir(&[Calendar, Visual], 8, true), Some(1));
        // Sin nada de la franja: no se toca
        assert_eq!(elegir(&[Storage, Phone], 12, false), None);
        // Mismas entradas, misma salida (determinista) y los bordes de cada franja
        assert_eq!(elegir(&[Weather, Calendar], 10, false), Some(1));
        assert_eq!(elegir(&[Weather, Calendar], 11, false), Some(0));
        assert_eq!(elegir(&[Weather, Calendar], 6, false), Some(1));
        assert_eq!(elegir(&[Weather, Calendar], 5, false), Some(0));
        assert_eq!(elegir(&k, 24 + 8, false), elegir(&k, 8, false));
    }

    #[test]
    fn deslizamiento_y_puntos() {
        // El que entra empieza justo debajo (o encima) y llega a su sitio; el que sale hace lo contrario
        assert_eq!(slide(0.0, 1.0, 360.0, true).0, 360.0);
        assert_eq!(slide(1.0, 1.0, 360.0, true), (0.0, 1.0));
        assert_eq!(slide(0.0, -1.0, 360.0, false), (0.0, 1.0));
        assert_eq!(slide(1.0, -1.0, 360.0, false).0, 360.0);
        // Siempre pegados: lo que deja uno lo ocupa el otro
        for i in 0..=10 {
            let k = i as f32 / 10.0;
            let (a, _) = slide(k, 1.0, 200.0, true);
            let (b, _) = slide(k, 1.0, 200.0, false);
            assert!((a - b - 200.0).abs() < 1e-3, "{k}");
        }
        // Puntos centrados en vertical, en el borde derecho
        let (x, ys) = dots_layout(3, 360.0, 170.0);
        assert_eq!(x, 352.0);
        assert_eq!(ys, vec![75.0, 85.0, 95.0]);
        // Soltar con Ctrl: solo sobre uno del mismo tamaño y con el cursor dentro
        let c = [(RECT { left: 0, top: 0, right: 100, bottom: 100 }, Sz::Grande), (RECT { left: 200, top: 0, right: 300, bottom: 100 }, Sz::Mediano)];
        assert_eq!(target_at(POINT { x: 50, y: 50 }, &c, Sz::Grande), Some(0));
        assert_eq!(target_at(POINT { x: 250, y: 50 }, &c, Sz::Grande), None);
        assert_eq!(target_at(POINT { x: 250, y: 50 }, &c, Sz::Mediano), Some(1));
        assert_eq!(target_at(POINT { x: 150, y: 50 }, &c, Sz::Grande), None);
    }
}
