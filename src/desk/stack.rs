//! Smart widget stacks (like iOS/macOS Smart Stack): same-size widgets share one desktop slot. Only the
//! front one has a window; the rest are "parked" (neither removed nor windowed).
//!
//! - The mouse wheel switches: always over the dots (right edge), elsewhere only if the widget doesn't
//!   use the wheel itself. Created from "Stack with…" or by dropping onto a same-size widget with Ctrl.
//! - Smart rotation (`pilas_rotacion`, on by default) shows the most useful widget by time of day and
//!   music (`elegir`); manual choices hold until the rule's answer changes.
//!
//! widgets.ini: `pilas = calendario,*tiempo,musica; sistema,proyectos` (`*` marks the front one, else
//! the first). Without the key there are no stacks, so older files load unchanged.

use super::*;

/// A stack: its widgets in order (top to bottom, like the dots) and which one shows.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pila { pub kinds: Vec<Kind>, pub front: usize }

impl Pila {
    pub fn front_kind(&self) -> Kind { self.kinds[self.front.min(self.kinds.len().saturating_sub(1))] }
}

/// Widget switch in progress: start, direction (+1: the new one enters from below, as when scrolling
/// towards you), whether this is the incoming one and the dot position it starts from.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Swap { pub at: Instant, pub dir: f32, pub incoming: bool, pub from: f32 }

/// Slide duration between widgets (s).
pub(crate) const SWAP_S: f32 = 0.40;

fn kind_of(key: &str) -> Option<Kind> { ALL.iter().copied().find(|k| k.key() == key) }

/// Parses `pilas` (drops duplicates, unknown keys and stacks of fewer than two).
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

/// Inverse of `parse`.
pub(crate) fn format(v: &[Pila]) -> String {
    v.iter().filter(|p| p.kinds.len() >= 2).map(|p| {
        p.kinds.iter().enumerate().map(|(i, k)| if i == p.front { format!("*{}", k.key()) } else { k.key().to_string() }).collect::<Vec<_>>().join(",")
    }).collect::<Vec<_>>().join("; ")
}

/// Without removed widgets (`ocultos`); a stack left with one stops being a stack.
pub(crate) fn normalize(v: Vec<Pila>, hidden: &[Kind]) -> Vec<Pila> {
    v.into_iter().filter_map(|mut p| {
        let fk = p.front_kind();
        p.kinds.retain(|k| !hidden.contains(k));
        if p.kinds.len() < 2 { return None; }
        p.front = p.kinds.iter().position(|k| *k == fk).unwrap_or(0);
        Some(p)
    }).collect()
}

/// Without `k`. If it was in front, the next one (or the previous, if last) moves to the front.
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

/// Drops `dropped` (with its stack, if any) onto `onto` (or its stack): one stack, `onto`'s widgets
/// first and `dropped` in front.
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

/// Stack containing `k`.
pub(crate) fn find(v: &[Pila], k: Kind) -> Option<usize> { v.iter().position(|p| p.kinds.contains(&k)) }

/// Most useful widget now (index into `kinds`) by fixed rules: music (or visualizer) while playing,
/// otherwise by time of day. `None` if nothing matches the time slot.
pub(crate) fn elegir(kinds: &[Kind], hour: u32, playing: bool) -> Option<usize> {
    use Kind::*;
    let pos = |k: &Kind| kinds.iter().position(|x| x == k);
    if playing { if let Some(i) = [Music, Visual].iter().find_map(pos) { return Some(i); } }
    let pref: &[Kind] = match hour % 24 {
        6..=10 => &[Calendar, Todo, Weather, News, Countdown],
        11..=14 => &[Weather, News, Stocks, Calendar],
        15..=19 => &[Projects, Todo, Stocks, System, Calendar],
        _ => &[Photos, Clocks, Countdown, Music, Weather],
    };
    pref.iter().find_map(pos)
}

/// Slide easing: fast start, slowing on arrival.
pub(crate) fn ease(t: f32) -> f32 { let u = 1.0 - t.clamp(0.0, 1.0); 1.0 - u * u * u }

/// Vertical offset (DIP) and opacity mid-switch: `k` 0..1 (unsmoothed), `dir` +1 if the new one enters
/// from below, `h` the height. Both stay glued together, like a wheel.
pub(crate) fn slide(k: f32, dir: f32, h: f32, incoming: bool) -> (f32, f32) {
    let e = ease(k);
    if incoming { (dir * h * (1.0 - e), 0.35 + 0.65 * e) } else { (-dir * h * e, 1.0 - e) }
}

/// Dot centres (y) for a stack of `n` in a widget of height `h`, and the column x.
pub(crate) fn dots_layout(n: usize, w: f32, h: f32) -> (f32, Vec<f32>) {
    const PITCH: f32 = 10.0;
    let y0 = h / 2.0 - (n.saturating_sub(1)) as f32 * PITCH / 2.0;
    (w - 8.0, (0..n).map(|i| y0 + i as f32 * PITCH).collect())
}

/// Stack dots on the right edge; the visible one is a brighter pill that slides with fractional `pos`.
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
            // Hidden under the pill anyway.
            if (y - ya).abs() < 6.0 { continue; }
            if let Some(sh) = &ui.shadow { ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y + 0.6 }, radiusX: r + 0.6, radiusY: r + 0.6 }, sh); }
            ui.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: *y }, radiusX: r, radiusY: r }, &dim);
        }
        let pill = rrect(rect(x - r, ya - 6.0, x + r, ya + 6.0), r);
        if let Some(sh) = &ui.shadow { ui.rt.FillRoundedRectangle(&rrect(rect(x - r - 0.6, ya - 6.0, x + r + 0.6, ya + 6.6), r + 0.6), sh); }
        ui.rt.FillRoundedRectangle(&pill, &on);
    }
}

/// Is cursor `c` over one of `cands` of size `mine`? (Ctrl+drop to stack)
pub(crate) fn target_at(c: POINT, cands: &[(RECT, Sz)], mine: Sz) -> Option<usize> {
    cands.iter().position(|(r, z)| *z == mine && c.x >= r.left && c.x < r.right && c.y >= r.top && c.y < r.bottom)
}

thread_local! {
    /// Stacks read from widgets.ini (dropped on write: `forget_cache`).
    static CACHE: RefCell<Option<Vec<Pila>>> = const { RefCell::new(None) };
    /// Rotation's last pick per stack (keyed by its widgets): only acts when the pick changes.
    static AUTO: RefCell<HashMap<String, Kind>> = RefCell::new(HashMap::new());
}

pub(crate) fn forget_cache() { CACHE.with(|c| *c.borrow_mut() = None); }

/// Saved stacks, without removed widgets.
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
    // Repaint every widget's dots.
    let all: Vec<HWND> = DESKS.with(|d| d.borrow().iter().map(|w| w.hwnd).collect());
    for h in all { unsafe { let _ = InvalidateRect(Some(h), None, false); } }
}

/// Dissolves all stacks (applying a widget profile decides on its own what shows where).
pub(crate) fn clear() { if !load().is_empty() { store(Vec::new()); } }

/// Smart rotation on? (default yes, as on iOS)
pub fn rotation_on() -> bool { ini_value("pilas_rotacion").is_none_or(|v| v != "0") }
pub fn toggle_rotation() {
    set_ini_value("pilas_rotacion", if rotation_on() { "0" } else { "1" });
    AUTO.with(|a| a.borrow_mut().clear());
}

/// Dots of `k`'s stack (count and visible index), if stacked.
pub(crate) fn dots(k: Kind) -> Option<(usize, usize)> { load().into_iter().find(|p| p.kinds.contains(&k)).map(|p| (p.kinds.len(), p.front)) }

/// Is `k` stacked but not in front? (then it has no window)
pub(crate) fn parked(k: Kind) -> bool { load().iter().any(|p| p.kinds.contains(&k) && p.front_kind() != k) }

/// Parked in a visible stack? (counts as shown: checked in menus)
pub(crate) fn parked_shown(k: Kind) -> bool {
    load().iter().any(|p| p.kinds.contains(&k) && p.front_kind() != k && live_hwnd(p.front_kind()).is_some())
}

fn live_hwnd(k: Kind) -> Option<HWND> { DESKS.with(|d| d.borrow().iter().find(|w| w.kind == k && w.dying.is_none()).map(|w| w.hwnd)) }

fn add_to_hidden(k: Kind) {
    let mut hidden: Vec<String> = ini_value("ocultos").map(|v| v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    if !hidden.iter().any(|h| h == k.key()) { hidden.push(k.key().to_string()); }
    set_ini_value("ocultos", &hidden.join(","));
}

fn busy(h: HWND) -> bool {
    with_dw(h, |w| w.swap.is_some() || w.dying.is_some() || w.drag.is_some_and(|d| d.2) || w.resize.is_some() || w.morph.is_some() || w.glide.is_some() || w.slide.is_some()).unwrap_or(true)
}

/// Brings `to` to the front of the stack whose front window is `h`: it slides in from `dir` (+1 below,
/// -1 above) while the other leaves the opposite way.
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
    // Inherit the outgoing ink so no frame shows the default one.
    let ink = with_dw(h, |w| (w.light, w.ink));
    let past = |s: u64| Instant::now().checked_sub(Duration::from_secs(s)).unwrap_or_else(Instant::now);
    if crate::card::reduced_motion() {
        // No animation: the old one goes next frame and the new one appears whole.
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

/// Wheel over window `h`: in a stack, moves to the next (towards you) or previous widget. Returns whether
/// it consumed the wheel (always inside a stack, even mid-switch or at an end).
pub(crate) fn wheel(h: HWND, d: i32) -> bool {
    let Some(k) = with_dw(h, |w| w.kind) else { return false };
    let v = load();
    let Some(si) = find(&v, k) else { return false };
    if busy(h) { with_dw(h, |w| w.wheel_acc = 0); return true; }
    // Touchpads send small deltas: accumulate up to one wheel notch.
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

/// Is x (window DIP) over a stack's dot column?
pub(crate) fn on_dots(h: HWND, x: f32) -> bool {
    with_dw(h, |w| x >= w.dims.0 - 28.0 && dots(w.kind).is_some()).unwrap_or(false)
}

/// Every few seconds, on a stack's front window: smart rotation.
pub(crate) fn auto_tick(h: HWND) {
    if !rotation_on() { return; }
    let Some((k, inside)) = with_dw(h, |w| (w.kind, w.mouse.0 >= 0.0)) else { return };
    // Never switch under the mouse.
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

/// Shown widgets (other than `h`) with `h`'s size: the ones it can stack with.
pub(crate) fn candidates(h: HWND) -> Vec<(HWND, Kind)> {
    let Some(k) = with_dw(h, |w| w.kind) else { return Vec::new() };
    let mine = sz(k);
    DESKS.with(|d| d.borrow().iter().filter(|w| w.hwnd != h && w.dying.is_none() && sz(w.kind) == mine).map(|w| (w.hwnd, w.kind)).collect())
}

/// With Ctrl held while dragging: the same-size widget under the cursor (drop = stack).
pub(crate) fn ctrl_target(h: HWND) -> Option<HWND> {
    if unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) } >= 0 { return None; }
    let k = with_dw(h, |w| w.kind)?;
    let mut c = POINT::default();
    unsafe { let _ = GetCursorPos(&mut c); }
    let cands: Vec<(HWND, RECT, Sz)> = DESKS.with(|d| d.borrow().iter().filter(|w| w.hwnd != h && w.dying.is_none()).map(|w| (w.hwnd, win_rect(w.hwnd), sz(w.kind))).collect());
    let rs: Vec<(RECT, Sz)> = cands.iter().map(|c| (c.1, c.2)).collect();
    target_at(c, &rs, sz(k)).map(|i| cands[i].0)
}

/// Stacks `a`'s widget onto `b`'s (same size): `a` glides to `b`'s place, `b` is parked, `a` is in front.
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
    // A gap is left: nothing to undo anymore, and auto-arrange reflows.
    arrange::forget();
    arrange::after_change();
}

/// "Take out of stack": the front one (`h`) moves to the nearest free spot; the stack stays with the next.
pub(crate) fn take_out(h: HWND) {
    let Some(k) = with_dw(h, |w| w.kind) else { return };
    let v = load();
    if find(&v, k).is_none() { return; }
    let nv = without(&v, k);
    // The new front (even if the stack dissolves, the remaining one stays in place).
    let rest = v[find(&v, k).unwrap_or(0)].kinds.iter().copied().filter(|x| *x != k).collect::<Vec<_>>();
    let next = nv.iter().find(|p| rest.iter().any(|r| p.kinds.contains(r))).map(|p| p.front_kind()).or_else(|| rest.first().copied());
    store(nv);
    let r = win_rect(h);
    let (wa, s) = monitor_at((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    // Nearest free spot, avoiding others and the stack's own slot.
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

/// Removes a widget that sits in a visible stack; if it was in front, the next one enters. Returns
/// whether it was stacked (then it is already done).
pub(crate) fn remove(k: Kind) -> bool {
    let v = load();
    let Some(si) = find(&v, k) else { return false };
    let front = v[si].front_kind();
    let fh = live_hwnd(front);
    // Stack not visible (widgets off): the usual path handles it.
    if fh.is_none() { return false; }
    if front != k {
        store(without(&v, k));
        add_to_hidden(k);
        return true;
    }
    let Some(h) = fh else { return false };
    if with_dw(h, |w| w.swap.is_some()).unwrap_or(false) { return true; }
    // Save its place first so re-adding it puts it next to the stack.
    save(true);
    let i = v[si].kinds.iter().position(|x| *x == k).unwrap_or(0);
    let n = v[si].kinds.len();
    let next = v[si].kinds[if i + 1 < n { i + 1 } else { i - 1 }];
    let dir = if i + 1 < n { 1.0 } else { -1.0 };
    // Bring in the next one first (stack still whole, for the dots animation), then drop `k`.
    show(h, next, dir);
    store(without(&load(), k));
    add_to_hidden(k);
    save(true);
    true
}

/// `k`'s size just changed: if in front, its stack follows (widgets without that size leave the stack);
/// if parked and no longer matching, it leaves the stack.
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
    fn save_and_load() {
        let v = vec![Pila { kinds: vec![Calendar, Weather, Music], front: 1 }, Pila { kinds: vec![System, Projects], front: 0 }];
        let s = format(&v);
        assert_eq!(s, "calendario,*tiempo,musica; *sistema,proyectos");
        assert_eq!(parse(&s), v);
        // No star means the first; spaces, unknown keys, duplicates and single stacks are ignored.
        assert_eq!(parse(" tiempo , musica "), vec![Pila { kinds: vec![Weather, Music], front: 0 }]);
        assert_eq!(parse("tiempo,nada,tiempo,*musica;musica,sistema;bolsa"), vec![Pila { kinds: vec![Weather, Music], front: 1 }]);
        assert_eq!(parse(""), vec![]);
        assert_eq!(format(&[]), "");
    }

    #[test]
    fn old_files_without_stacks() {
        let old = "activados = 1\nocultos = fotos\nestilo = flotante\ntiempo.3 = 100,40\ntam_tiempo = grande\nnuevos_v4 = 1\n";
        assert_eq!(ini_get(old, "pilas"), None);
        assert!(parse(&ini_get(old, "pilas").unwrap_or_default()).is_empty());
        // The rotation key isn't confused with the stacks key.
        let new = "pilas_rotacion = 0\npilas = tiempo,*musica\n";
        assert_eq!(ini_get(new, "pilas").as_deref(), Some("tiempo,*musica"));
        assert_eq!(ini_get(new, "pilas_rotacion").as_deref(), Some("0"));
    }

    #[test]
    fn removals_and_changes() {
        let v = parse("calendario,*tiempo,musica; sistema,proyectos");
        let n = normalize(v.clone(), &[Weather, Projects]);
        assert_eq!(n, vec![Pila { kinds: vec![Calendar, Music], front: 0 }]);
        // Removing the front one: the next (or previous if last) takes over.
        assert_eq!(format(&without(&v, Weather)), "calendario,*musica; *sistema,proyectos");
        assert_eq!(format(&without(&parse("tiempo,*musica,calendario"), Calendar)), "tiempo,*musica");
        assert_eq!(format(&without(&parse("tiempo,musica,*calendario"), Calendar)), "tiempo,*musica");
        assert_eq!(format(&without(&v, System)), "calendario,*tiempo,musica");
        // Stacking: dropped one in front, target's widgets first; two stacks merge.
        assert_eq!(format(&join(&[], Weather, Music)), "tiempo,*musica");
        assert_eq!(format(&join(&v, Weather, Clocks)), "*sistema,proyectos; calendario,tiempo,musica,*relojes");
        assert_eq!(format(&join(&v, Calendar, Projects)), "calendario,tiempo,musica,sistema,*proyectos");
        assert_eq!(find(&v, Projects), Some(1));
        assert_eq!(find(&v, Stocks), None);
    }

    #[test]
    fn rotation_by_hour() {
        let k = [Calendar, Weather, Music, Projects];
        assert_eq!(elegir(&k, 8, false), Some(0)); // morning: calendar
        assert_eq!(elegir(&k, 12, false), Some(1)); // midday: weather
        assert_eq!(elegir(&k, 17, false), Some(3)); // afternoon: projects
        assert_eq!(elegir(&k, 22, false), Some(2)); // night: music
        assert_eq!(elegir(&k, 3, false), Some(2));
        // While playing, music at any hour (or the visualizer if no music widget).
        assert_eq!(elegir(&k, 8, true), Some(2));
        assert_eq!(elegir(&[Calendar, Visual], 8, true), Some(1));
        assert_eq!(elegir(&[Storage, Phone], 12, false), None);
        // Deterministic, and the edges of each slot.
        assert_eq!(elegir(&[Weather, Calendar], 10, false), Some(1));
        assert_eq!(elegir(&[Weather, Calendar], 11, false), Some(0));
        assert_eq!(elegir(&[Weather, Calendar], 6, false), Some(1));
        assert_eq!(elegir(&[Weather, Calendar], 5, false), Some(0));
        assert_eq!(elegir(&k, 24 + 8, false), elegir(&k, 8, false));
    }

    #[test]
    fn slide_and_dots() {
        assert_eq!(slide(0.0, 1.0, 360.0, true).0, 360.0);
        assert_eq!(slide(1.0, 1.0, 360.0, true), (0.0, 1.0));
        assert_eq!(slide(0.0, -1.0, 360.0, false), (0.0, 1.0));
        assert_eq!(slide(1.0, -1.0, 360.0, false).0, 360.0);
        // Always glued: what one leaves the other fills.
        for i in 0..=10 {
            let k = i as f32 / 10.0;
            let (a, _) = slide(k, 1.0, 200.0, true);
            let (b, _) = slide(k, 1.0, 200.0, false);
            assert!((a - b - 200.0).abs() < 1e-3, "{k}");
        }
        let (x, ys) = dots_layout(3, 360.0, 170.0);
        assert_eq!(x, 352.0);
        assert_eq!(ys, vec![75.0, 85.0, 95.0]);
        // Ctrl+drop: only onto a same-size widget with the cursor inside.
        let c = [(RECT { left: 0, top: 0, right: 100, bottom: 100 }, Sz::Grande), (RECT { left: 200, top: 0, right: 300, bottom: 100 }, Sz::Mediano)];
        assert_eq!(target_at(POINT { x: 50, y: 50 }, &c, Sz::Grande), Some(0));
        assert_eq!(target_at(POINT { x: 250, y: 50 }, &c, Sz::Grande), None);
        assert_eq!(target_at(POINT { x: 250, y: 50 }, &c, Sz::Mediano), Some(1));
        assert_eq!(target_at(POINT { x: 150, y: 50 }, &c, Sz::Grande), None);
    }
}
