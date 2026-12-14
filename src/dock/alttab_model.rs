//! Pure logic of the custom Alt+Tab (no Windows calls, fully tested): what to do with each key the
//! keyboard hook sees, window order and initial pick, and panel layout by window count and screen width.
//!
//! Golden rule: outside Alt+Tab NOTHING is swallowed. Only Tab (and the key above it) with Alt down, and
//! with the switcher open its control keys and their releases. Never Alt: Windows must see it released.

const VK_TAB: u32 = 0x09;
const VK_RETURN: u32 = 0x0D;
const VK_SHIFT: u32 = 0x10;
const VK_CONTROL: u32 = 0x11;
const VK_MENU: u32 = 0x12;
const VK_ESCAPE: u32 = 0x1B;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;
const VK_LSHIFT: u32 = 0xA0;
const VK_RSHIFT: u32 = 0xA1;
const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_LMENU: u32 = 0xA4;
const VK_RMENU: u32 = 0xA5;
/// Scan code of the key above Tab (º on Spanish, ` on US): matched by position, like macOS, so it
/// works with any layout.
const SC_ABOVE_TAB: u32 = 0x29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tecla { Alt, Shift, Mod, Tab, Encima, Esc, Intro, Izq, Der, Arriba, Abajo, Otra }

impl Tecla {
    fn bit(self) -> u16 { 1 << (self as u16) }
}

/// Which key it is (virtual key and scan code from the hook).
pub(crate) fn tecla(vk: u32, scan: u32) -> Tecla {
    match vk {
        VK_MENU | VK_LMENU | VK_RMENU => Tecla::Alt,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Tecla::Shift,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_LWIN | VK_RWIN => Tecla::Mod,
        VK_TAB => Tecla::Tab,
        VK_ESCAPE => Tecla::Esc,
        VK_RETURN => Tecla::Intro,
        VK_LEFT => Tecla::Izq,
        VK_RIGHT => Tecla::Der,
        VK_UP => Tecla::Arriba,
        VK_DOWN => Tecla::Abajo,
        _ if scan == SC_ABOVE_TAB => Tecla::Encima,
        _ => Tecla::Otra,
    }
}

/// A key event as the hook sees it. `alt` comes from Windows on the event itself (not from having seen
/// Alt); `inyectada` marks synthetic input (ours or others'), which is never touched.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ev { pub tecla: Tecla, pub abajo: bool, pub alt: bool, pub shift: bool, pub inyectada: bool }

/// What the switcher is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Orden { Nada, Abrir { atras: bool, misma_app: bool }, Siguiente, Anterior, Elegir, Cancelar }

impl Orden {
    /// Packs into a message WPARAM (and back).
    pub fn codigo(self) -> usize {
        match self {
            Orden::Nada => 0, Orden::Siguiente => 1, Orden::Anterior => 2, Orden::Elegir => 3, Orden::Cancelar => 4,
            Orden::Abrir { atras, misma_app } => 8 | (atras as usize) | ((misma_app as usize) << 1),
        }
    }
    pub fn de_codigo(c: usize) -> Orden {
        match c {
            1 => Orden::Siguiente, 2 => Orden::Anterior, 3 => Orden::Elegir, 4 => Orden::Cancelar,
            c if c & 8 != 0 => Orden::Abrir { atras: c & 1 != 0, misma_app: c & 2 != 0 },
            _ => Orden::Nada,
        }
    }
}

/// Hook state machine: whether the switcher is open and which swallowed key-downs still owe their
/// key-up (also swallowed, so apps never see an unmatched release).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Teclas { open: bool, swallow: u16 }

impl Teclas {
    pub const fn nueva() -> Teclas { Teclas { open: false, swallow: 0 } }
    #[cfg(test)]
    pub fn abierto(&self) -> bool { self.open }

    /// One step: (swallow?, command). `allowed`: the switcher can respond (exists and isn't hung);
    /// otherwise everything goes to Windows. `same_app`: Alt + key-above-Tab enabled.
    pub fn paso(&mut self, e: Ev, allowed: bool, same_app: bool) -> (bool, Orden) {
        if e.inyectada { return (false, Orden::Nada); }
        if !e.abajo {
            // Alt is never in `swallow`: its release always passes.
            if self.swallow & e.tecla.bit() != 0 {
                self.swallow &= !e.tecla.bit();
                return (true, Orden::Nada);
            }
            if e.tecla == Tecla::Alt && self.open {
                self.open = false;
                return (false, Orden::Elegir);
            }
            return (false, Orden::Nada);
        }
        if self.open && !e.alt && !matches!(e.tecla, Tecla::Alt | Tecla::Shift | Tecla::Mod) {
            // Alt's release was lost (e.g. Windows dropped the hook briefly): close and let the key through.
            self.open = false;
            self.swallow = 0;
            return (false, Orden::Cancelar);
        }
        if !self.open {
            if !allowed || !e.alt { return (false, Orden::Nada); }
            let same = match e.tecla { Tecla::Tab => false, Tecla::Encima if same_app => true, _ => return (false, Orden::Nada) };
            self.open = true;
            self.swallow |= e.tecla.bit();
            return (true, Orden::Abrir { atras: e.shift, misma_app: same });
        }
        let cmd = match e.tecla {
            Tecla::Tab | Tecla::Encima => if e.shift { Orden::Anterior } else { Orden::Siguiente },
            Tecla::Izq | Tecla::Arriba => Orden::Anterior,
            Tecla::Der | Tecla::Abajo => Orden::Siguiente,
            Tecla::Intro => Orden::Elegir,
            Tecla::Esc => Orden::Cancelar,
            _ => Orden::Nada,
        };
        if cmd != Orden::Nada {
            self.swallow |= e.tecla.bit();
            if matches!(cmd, Orden::Elegir | Orden::Cancelar) { self.open = false; }
            return (true, cmd);
        }
        match e.tecla {
            // Any other key (Alt+F4, a letter…): close and let it reach the usual window.
            Tecla::Otra => { self.open = false; (false, Orden::Cancelar) }
            // Alt auto-repeat, Shift, Ctrl and Win pass through.
            _ => (false, Orden::Nada),
        }
    }
}

/// A switcher window: handle, app key (`model::group_key`), title and minimized flag.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Ventana { pub hwnd: isize, pub app: String, pub titulo: String, pub min: bool }

/// Windows in switcher order: Windows' Z order with the foreground one first. `same_app`: only the
/// foreground app's (or the first's, if the foreground isn't listed). At most `max`.
pub(crate) fn ordenar(mut v: Vec<Ventana>, fg: isize, same_app: bool, max: usize) -> Vec<Ventana> {
    if let Some(i) = v.iter().position(|w| w.hwnd == fg) {
        let w = v.remove(i);
        v.insert(0, w);
    }
    if same_app {
        if let Some(app) = v.first().map(|w| w.app.clone()) { v.retain(|w| w.app == app); }
    }
    v.truncate(max);
    v
}

/// Initial pick: the one before the foreground (second), or the last when going backwards. If the
/// foreground isn't listed (desktop), the first.
pub(crate) fn inicial(n: usize, fg_first: bool, backwards: bool) -> Option<usize> {
    match n {
        0 => None,
        1 => Some(0),
        _ if backwards => Some(n - 1),
        _ => Some(if fg_first { 1 } else { 0 }),
    }
}

/// Next or previous, wrapping around.
pub(crate) fn mover(i: usize, n: usize, forward: bool) -> usize {
    if n == 0 { return 0; }
    if forward { (i + 1) % n } else { (i + n - 1) % n }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Vista { Miniaturas, Iconos }

/// Panel padding, gap between tiles and title strip height (DIP).
pub(crate) const PAD: f32 = 16.0;
pub(crate) const GAP: f32 = 8.0;
pub(crate) const TITULO_H: f32 = 38.0;
pub(crate) const RADIO: f32 = 26.0;
/// Full-size tile (DIP): thumbnail and large icon.
const THUMB: (f32, f32) = (216.0, 164.0);
const ICON: (f32, f32) = (116.0, 116.0);
/// How far tiles shrink before wrapping into rows.
pub(crate) const MIN_K: f32 = 0.62;
/// Max share of the screen the panel may take.
const MAX_WIDTH: f32 = 0.92;
const MAX_HEIGHT: f32 = 0.86;
/// Minimum panel width (DIP) so the title isn't cut right away with one or two windows.
const MIN_WIDTH: f32 = 380.0;
/// Tile inner margin and height of the icon strip under the thumbnail (at full size).
const IN: f32 = 8.0;
const STRIP: f32 = 34.0;

/// Panel layout: size (DIP), rows and columns, tile scale, each tile's rect (relative to the panel)
/// and the title box.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Disp { pub w: f32, pub h: f32, pub cols: usize, pub filas: usize, pub k: f32, pub casillas: Vec<[f32; 4]>, pub titulo: [f32; 4] }

impl Disp { pub fn n(&self) -> usize { self.casillas.len() } }

/// Lays out `n` tiles to fit a `width` × `height` DIP screen: one full-size row if it fits, else shrink
/// to `MIN_K`, else several rows (last one centred), and if still too many, only those that fit.
pub(crate) fn disponer(n: usize, view: Vista, width: f32, height: f32) -> Disp {
    let (tw, th) = match view { Vista::Miniaturas => THUMB, Vista::Iconos => ICON };
    let max_w = (width * MAX_WIDTH).max(tw * MIN_K + 2.0 * PAD);
    let max_h = (height * MAX_HEIGHT).max(th * MIN_K + 2.0 * PAD + TITULO_H);
    let n = n.max(1);
    let row = |k: f32| 2.0 * PAD + n as f32 * tw * k + (n - 1) as f32 * GAP;
    let (k, cols) = if row(1.0) <= max_w {
        (1.0, n)
    } else {
        let k = (max_w - 2.0 * PAD - (n - 1) as f32 * GAP) / (n as f32 * tw);
        if k >= MIN_K { (k, n) } else {
            let cols = (((max_w - 2.0 * PAD + GAP) / (tw * MIN_K + GAP)).floor() as usize).max(1);
            (MIN_K, cols)
        }
    };
    let (cw, ch) = (tw * k, th * k);
    let max_rows = (((max_h - 2.0 * PAD - TITULO_H + GAP) / (ch + GAP)).floor() as usize).max(1);
    let rows = n.div_ceil(cols).min(max_rows);
    let fit = n.min(cols * rows);
    let w = (2.0 * PAD + cols as f32 * cw + (cols - 1) as f32 * GAP).max(MIN_WIDTH.min(max_w));
    let h = 2.0 * PAD + rows as f32 * ch + (rows - 1) as f32 * GAP + TITULO_H;
    let mut tiles = Vec::with_capacity(fit);
    for i in 0..fit {
        let (f, c) = (i / cols, i % cols);
        // Last row centred if not full.
        let in_row = if f == rows - 1 { fit - f * cols } else { cols };
        let x0 = (w - (in_row as f32 * cw + (in_row - 1) as f32 * GAP)) / 2.0;
        let x = x0 + c as f32 * (cw + GAP);
        let y = PAD + f as f32 * (ch + GAP);
        tiles.push([x, y, x + cw, y + ch]);
    }
    let ty = h - PAD - TITULO_H;
    Disp { w, h, cols, filas: rows, k, casillas: tiles, titulo: [PAD + 8.0, ty + 6.0, w - PAD - 8.0, h - PAD + 2.0] }
}

/// Inside a tile: the image box (thumbnail with its window's aspect, centred above; in icon view the
/// large icon) and the app icon box (in the bottom strip; same as the image in icon view).
pub(crate) fn interior(c: [f32; 4], view: Vista, k: f32, aspect: f32) -> ([f32; 4], [f32; 4]) {
    let (cx, w, h) = ((c[0] + c[2]) / 2.0, c[2] - c[0], c[3] - c[1]);
    match view {
        Vista::Iconos => {
            let side = (w.min(h) * 0.70).round();
            let r = [cx - side / 2.0, (c[1] + c[3]) / 2.0 - side / 2.0, cx + side / 2.0, (c[1] + c[3]) / 2.0 + side / 2.0];
            (r, r)
        }
        Vista::Miniaturas => {
            let (m, strip) = (IN * k, STRIP * k);
            let (bw, bh) = (w - 2.0 * m, h - m - strip);
            let a = if aspect.is_finite() && aspect > 0.05 { aspect } else { 1.6 };
            let (iw, ih) = if bw / bh > a { (bh * a, bh) } else { (bw, bw / a) };
            let top = c[1] + m + (bh - ih) / 2.0;
            let img = [cx - iw / 2.0, top, cx + iw / 2.0, top + ih];
            let side = (22.0 * k).max(16.0);
            let iy = c[3] - strip / 2.0;
            (img, [cx - side / 2.0, iy - side / 2.0, cx + side / 2.0, iy + side / 2.0])
        }
    }
}

/// Tile under a panel point (DIP relative to its corner).
pub(crate) fn casilla_en(d: &Disp, x: f32, y: f32) -> Option<usize> {
    d.casillas.iter().position(|c| x >= c[0] && x <= c[2] && y >= c[1] && y <= c[3])
}

/// Panel rect centred in an area (screen pixels), from its DIP size and scale.
pub(crate) fn centrar(area: (i32, i32, i32, i32), w: f32, h: f32, s: f32) -> (i32, i32, i32, i32) {
    let (pw, ph) = ((w * s).round() as i32, (h * s).round() as i32);
    let x = area.0 + ((area.2 - area.0) - pw) / 2;
    let y = area.1 + ((area.3 - area.1) - ph) / 2;
    (x, y, x + pw, y + ph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: Tecla, down: bool, alt: bool) -> Ev { Ev { tecla: t, abajo: down, alt, shift: false, inyectada: false } }
    fn evs(t: Tecla, down: bool, alt: bool) -> Ev { Ev { shift: true, ..ev(t, down, alt) } }

    #[test]
    fn recognizes_keys() {
        assert_eq!(tecla(0x09, 0x0F), Tecla::Tab);
        assert_eq!(tecla(0xA4, 0x38), Tecla::Alt);
        assert_eq!(tecla(0xA5, 0x38), Tecla::Alt);
        assert_eq!(tecla(0x12, 0x38), Tecla::Alt);
        assert_eq!(tecla(0xA0, 0x2A), Tecla::Shift);
        assert_eq!(tecla(0xA2, 0x1D), Tecla::Mod);
        assert_eq!(tecla(0x5B, 0x5B), Tecla::Mod);
        // Key above Tab by position: º on Spanish (VK_OEM_5), ` on US (VK_OEM_3).
        assert_eq!(tecla(0xDC, 0x29), Tecla::Encima);
        assert_eq!(tecla(0xC0, 0x29), Tecla::Encima);
        // ñ (VK_OEM_3 on Spanish, elsewhere) is not.
        assert_eq!(tecla(0xC0, 0x27), Tecla::Otra);
        assert_eq!(tecla(0x1B, 1), Tecla::Esc);
        assert_eq!(tecla(0x0D, 0x1C), Tecla::Intro);
        assert_eq!(tecla(0x73, 0x3E), Tecla::Otra); // F4
    }

    #[test]
    fn command_roundtrip() {
        for o in [Orden::Nada, Orden::Siguiente, Orden::Anterior, Orden::Elegir, Orden::Cancelar,
                  Orden::Abrir { atras: false, misma_app: false }, Orden::Abrir { atras: true, misma_app: false },
                  Orden::Abrir { atras: false, misma_app: true }, Orden::Abrir { atras: true, misma_app: true }] {
            assert_eq!(Orden::de_codigo(o.codigo()), o);
        }
    }

    #[test]
    fn nothing_swallowed_without_alt() {
        let mut m = Teclas::default();
        for t in [Tecla::Tab, Tecla::Esc, Tecla::Intro, Tecla::Izq, Tecla::Encima, Tecla::Otra, Tecla::Shift] {
            assert_eq!(m.paso(ev(t, true, false), true, true), (false, Orden::Nada));
            assert_eq!(m.paso(ev(t, false, false), true, true), (false, Orden::Nada));
        }
        assert!(!m.abierto());
    }

    #[test]
    fn full_alt_tab() {
        let mut m = Teclas::default();
        assert_eq!(m.paso(ev(Tecla::Alt, true, true), true, true), (false, Orden::Nada));
        // Tab is swallowed and opens.
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true), (true, Orden::Abrir { atras: false, misma_app: false }));
        assert!(m.abierto());
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        // Tab again: next; with Shift, previous.
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(evs(Tecla::Shift, true, true), true, true), (false, Orden::Nada));
        assert_eq!(m.paso(evs(Tecla::Tab, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(evs(Tecla::Tab, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Shift, false, true), true, true), (false, Orden::Nada));
        // Alt auto-repeat passes.
        assert_eq!(m.paso(ev(Tecla::Alt, true, true), true, true), (false, Orden::Nada));
        // Releasing Alt passes (Windows must see it) and picks.
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Elegir));
        assert!(!m.abierto());
        assert_eq!(m.paso(ev(Tecla::Tab, true, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn shift_on_open_goes_backwards() {
        let mut m = Teclas::default();
        assert_eq!(m.paso(evs(Tecla::Tab, true, true), true, true), (true, Orden::Abrir { atras: true, misma_app: false }));
    }

    #[test]
    fn esc_cancels_and_tab_reopens() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Esc, true, true), true, true), (true, Orden::Cancelar));
        assert!(!m.abierto());
        // Esc's release is swallowed too (its press was).
        assert_eq!(m.paso(ev(Tecla::Esc, false, true), true, true), (true, Orden::Nada));
        // With Alt still down, another Tab reopens.
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), true, true).1, Orden::Abrir { atras: false, misma_app: false });
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Elegir));
        // A later lone Esc isn't ours.
        assert_eq!(m.paso(ev(Tecla::Esc, true, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn arrows_and_enter() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Der, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Abajo, true, true), true, true), (true, Orden::Siguiente));
        assert_eq!(m.paso(ev(Tecla::Izq, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(ev(Tecla::Arriba, true, true), true, true), (true, Orden::Anterior));
        assert_eq!(m.paso(ev(Tecla::Intro, true, true), true, true), (true, Orden::Elegir));
        assert!(!m.abierto());
        assert_eq!(m.paso(ev(Tecla::Intro, false, true), true, true), (true, Orden::Nada));
        // Releasing Alt doesn't pick again.
        assert_eq!(m.paso(ev(Tecla::Alt, false, false), true, true), (false, Orden::Nada));
    }

    #[test]
    fn other_key_closes_and_passes() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // Alt+F4 with the switcher open: it closes and F4 reaches the window.
        assert_eq!(m.paso(ev(Tecla::Otra, true, true), true, true), (false, Orden::Cancelar));
        assert!(!m.abierto());
        assert_eq!(m.paso(ev(Tecla::Otra, false, true), true, true), (false, Orden::Nada));
        // Ctrl and Win don't close it.
        m.paso(ev(Tecla::Tab, true, true), true, true);
        assert_eq!(m.paso(ev(Tecla::Mod, true, true), true, true), (false, Orden::Nada));
        assert!(m.abierto());
    }

    #[test]
    fn not_allowed_leaves_all_to_windows() {
        let mut m = Teclas::default();
        // Switcher hung or windowless: Alt+Tab reaches Windows.
        assert_eq!(m.paso(ev(Tecla::Tab, true, true), false, true), (false, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Tab, false, true), false, true), (false, Orden::Nada));
        assert!(!m.abierto());
    }

    #[test]
    fn same_app_only_when_enabled() {
        let mut m = Teclas::default();
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, false), (false, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, true), (true, Orden::Abrir { atras: false, misma_app: true }));
        assert_eq!(m.paso(ev(Tecla::Encima, false, true), true, true), (true, Orden::Nada));
        assert_eq!(m.paso(ev(Tecla::Encima, true, true), true, true), (true, Orden::Siguiente));
    }

    #[test]
    fn injected_keys_untouched() {
        let mut m = Teclas::default();
        let mut e = ev(Tecla::Tab, true, true);
        e.inyectada = true;
        assert_eq!(m.paso(e, true, true), (false, Orden::Nada));
        assert!(!m.abierto());
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // Open: our injected mask key (or any injected key) doesn't close it.
        let mut o = ev(Tecla::Otra, true, true);
        o.inyectada = true;
        assert_eq!(m.paso(o, true, true), (false, Orden::Nada));
        assert!(m.abierto());
    }

    #[test]
    fn recovers_from_lost_alt_release() {
        let mut m = Teclas::default();
        m.paso(ev(Tecla::Tab, true, true), true, true);
        // A Tab without Alt: the release was lost. Close and let Tab through.
        assert_eq!(m.paso(ev(Tecla::Tab, true, false), true, true), (false, Orden::Cancelar));
        assert!(!m.abierto());
        // Nothing pending, so its release isn't swallowed.
        assert_eq!(m.paso(ev(Tecla::Tab, false, false), true, true), (false, Orden::Nada));
    }

    fn v(h: isize, app: &str) -> Ventana { Ventana { hwnd: h, app: app.into(), titulo: format!("v{h}"), min: false } }

    #[test]
    fn window_order() {
        let z = vec![v(1, "a"), v(2, "b"), v(3, "a"), v(4, "c")];
        assert_eq!(ordenar(z.clone(), 1, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        // Foreground lower in Z (e.g. a topmost window ahead): moves first.
        assert_eq!(ordenar(z.clone(), 3, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1, 2, 4]);
        assert_eq!(ordenar(z.clone(), 99, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        assert_eq!(ordenar(z.clone(), 3, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(ordenar(z.clone(), 99, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(ordenar(z.clone(), 1, false, 2).len(), 2);
        assert!(ordenar(Vec::new(), 1, true, 5).is_empty());
    }

    #[test]
    fn initial_pick_and_movement() {
        assert_eq!(inicial(0, true, false), None);
        assert_eq!(inicial(1, true, false), Some(0));
        assert_eq!(inicial(1, true, true), Some(0));
        assert_eq!(inicial(5, true, false), Some(1));
        assert_eq!(inicial(5, false, false), Some(0));
        assert_eq!(inicial(5, true, true), Some(4));
        assert_eq!(mover(4, 5, true), 0);
        assert_eq!(mover(0, 5, false), 4);
        assert_eq!(mover(2, 5, true), 3);
        assert_eq!(mover(0, 0, true), 0);
    }

    #[test]
    fn one_full_size_row_if_it_fits() {
        let d = disponer(4, Vista::Miniaturas, 1920.0, 1080.0);
        assert_eq!((d.cols, d.filas, d.k, d.n()), (4, 1, 1.0, 4));
        assert!((d.w - (2.0 * PAD + 4.0 * THUMB.0 + 3.0 * GAP)).abs() < 1e-3);
        assert!((d.h - (2.0 * PAD + THUMB.1 + TITULO_H)).abs() < 1e-3);
        for w in d.casillas.windows(2) { assert!(w[0][2] + GAP - 1e-3 <= w[1][0]); }
        assert!(d.casillas[0][0] >= PAD - 1e-3 && d.casillas[3][2] <= d.w - PAD + 1e-3);
        // A single one: centred, with the minimum width for the title.
        let u = disponer(1, Vista::Iconos, 1920.0, 1080.0);
        assert_eq!(u.n(), 1);
        assert!((u.w - MIN_WIDTH).abs() < 1e-3);
        assert!(((u.casillas[0][0] + u.casillas[0][2]) / 2.0 - u.w / 2.0).abs() < 1e-3);
        // Zero is treated as one (never painted empty, but must not break).
        assert_eq!(disponer(0, Vista::Iconos, 1920.0, 1080.0).n(), 1);
    }

    #[test]
    fn shrinks_before_wrapping() {
        // 8 thumbnails in 1280 DIP: too wide at full size but fit shrunk.
        let d = disponer(8, Vista::Miniaturas, 1280.0, 800.0);
        assert_eq!(d.filas, 1);
        assert!(d.k < 1.0 && d.k >= MIN_K);
        assert!(d.w <= 1280.0 * MAX_WIDTH + 1e-3);
    }

    #[test]
    fn many_wrap_with_last_row_centred() {
        let d = disponer(20, Vista::Miniaturas, 1280.0, 800.0);
        assert!(d.filas > 1);
        assert_eq!(d.k, MIN_K);
        assert!(d.w <= 1280.0 * MAX_WIDTH + 1e-3 && d.h <= 800.0 * MAX_HEIGHT + 1e-3);
        let n = d.n();
        assert!(n <= 20 && n == 20.min(d.cols * d.filas));
        let last = &d.casillas[(d.filas - 1) * d.cols..];
        let (l, r) = (last[0][0], last[last.len() - 1][2]);
        assert!(((l + r) / 2.0 - d.w / 2.0).abs() < 1e-3);
        for (i, a) in d.casillas.iter().enumerate() {
            for b in &d.casillas[i + 1..] { assert!(a[2] <= b[0] + 1e-3 || b[2] <= a[0] + 1e-3 || a[3] <= b[1] + 1e-3 || b[3] <= a[1] + 1e-3); }
        }
    }

    #[test]
    fn only_those_that_fit() {
        // Small screen, a hundred windows: as many rows as fit in height.
        let d = disponer(100, Vista::Miniaturas, 1024.0, 600.0);
        assert!(d.n() < 100);
        assert!(d.h <= 600.0 * MAX_HEIGHT + 1e-3);
        assert_eq!(d.n(), d.cols * d.filas);
        // Absurdly narrow screen: at least one tile.
        let e = disponer(5, Vista::Iconos, 50.0, 50.0);
        assert!(e.n() >= 1 && e.cols >= 1 && e.filas >= 1);
    }

    #[test]
    fn icons_smaller_than_thumbnails() {
        let a = disponer(6, Vista::Iconos, 1920.0, 1080.0);
        let b = disponer(6, Vista::Miniaturas, 1920.0, 1080.0);
        assert!(a.w < b.w && a.h < b.h);
    }

    #[test]
    fn tile_interior() {
        let c = [10.0, 20.0, 10.0 + THUMB.0, 20.0 + THUMB.1];
        // Landscape window: image fills the width, centred; icon below and centred.
        let (img, ic) = interior(c, Vista::Miniaturas, 1.0, 2.5);
        assert!((img[2] - img[0] - (THUMB.0 - 2.0 * IN)).abs() < 1e-3);
        assert!(((img[2] - img[0]) / (img[3] - img[1]) - 2.5).abs() < 1e-3);
        assert!(img[3] <= ic[1] && ic[3] <= c[3]);
        assert!(((ic[0] + ic[2]) / 2.0 - (c[0] + c[2]) / 2.0).abs() < 1e-3);
        // Tall window: fills the height.
        let (img2, _) = interior(c, Vista::Miniaturas, 1.0, 0.5);
        assert!((img2[3] - img2[1] - (THUMB.1 - IN - STRIP)).abs() < 1e-3);
        assert!(img2[0] >= c[0] && img2[2] <= c[2]);
        let (img3, _) = interior(c, Vista::Miniaturas, 1.0, f32::NAN);
        assert!(img3.iter().all(|v| v.is_finite()));
        // Icons: centred square.
        let (a, b) = interior([0.0, 0.0, 100.0, 100.0], Vista::Iconos, 1.0, 1.0);
        assert_eq!(a, b);
        assert!((a[2] - a[0] - (a[3] - a[1])).abs() < 1e-3 && ((a[0] + a[2]) / 2.0 - 50.0).abs() < 1e-3);
    }

    #[test]
    fn tile_under_mouse_and_centring() {
        let d = disponer(3, Vista::Iconos, 1920.0, 1080.0);
        let c = d.casillas[1];
        assert_eq!(casilla_en(&d, (c[0] + c[2]) / 2.0, (c[1] + c[3]) / 2.0), Some(1));
        assert_eq!(casilla_en(&d, 1.0, 1.0), None);
        assert_eq!(centrar((0, 0, 1920, 1080), 400.0, 200.0, 1.5), (660, 390, 1260, 690));
        assert_eq!(centrar((-1920, 0, 0, 1080), 400.0, 200.0, 1.0), (-1160, 440, -760, 640));
    }
}
