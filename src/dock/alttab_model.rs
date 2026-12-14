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
pub(crate) enum Key { Alt, Shift, Mod, Tab, Over, Esc, Intro, Left, Right, Up, Down, Other }

impl Key {
    fn bit(self) -> u16 { 1 << (self as u16) }
}

/// Which key it is (virtual key and scan code from the hook).
pub(crate) fn key(vk: u32, scan: u32) -> Key {
    match vk {
        VK_MENU | VK_LMENU | VK_RMENU => Key::Alt,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Key::Shift,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_LWIN | VK_RWIN => Key::Mod,
        VK_TAB => Key::Tab,
        VK_ESCAPE => Key::Esc,
        VK_RETURN => Key::Intro,
        VK_LEFT => Key::Left,
        VK_RIGHT => Key::Right,
        VK_UP => Key::Up,
        VK_DOWN => Key::Down,
        _ if scan == SC_ABOVE_TAB => Key::Over,
        _ => Key::Other,
    }
}

/// A key event as the hook sees it. `alt` comes from Windows on the event itself (not from having seen
/// Alt); `injected` marks synthetic input (ours or others'), which is never touched.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ev { pub key: Key, pub down: bool, pub alt: bool, pub shift: bool, pub injected: bool }

/// What the switcher is asked to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command { Nothing, Open { backwards: bool, same_app: bool }, Next, Previous, Pick, Cancel }

impl Command {
    /// Packs into a message WPARAM (and back).
    pub fn code(self) -> usize {
        match self {
            Command::Nothing => 0, Command::Next => 1, Command::Previous => 2, Command::Pick => 3, Command::Cancel => 4,
            Command::Open { backwards, same_app } => 8 | (backwards as usize) | ((same_app as usize) << 1),
        }
    }
    pub fn from_code(c: usize) -> Command {
        match c {
            1 => Command::Next, 2 => Command::Previous, 3 => Command::Pick, 4 => Command::Cancel,
            c if c & 8 != 0 => Command::Open { backwards: c & 1 != 0, same_app: c & 2 != 0 },
            _ => Command::Nothing,
        }
    }
}

/// Hook state machine: whether the switcher is open and which swallowed key-downs still owe their
/// key-up (also swallowed, so apps never see an unmatched release).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Keys { open: bool, swallow: u16 }

impl Keys {
    pub const fn new() -> Keys { Keys { open: false, swallow: 0 } }
    #[cfg(test)]
    pub fn is_open(&self) -> bool { self.open }

    /// One step: (swallow?, command). `allowed`: the switcher can respond (exists and isn't hung);
    /// otherwise everything goes to Windows. `same_app`: Alt + key-above-Tab enabled.
    pub fn step(&mut self, e: Ev, allowed: bool, same_app: bool) -> (bool, Command) {
        if e.injected { return (false, Command::Nothing); }
        if !e.down {
            // Alt is never in `swallow`: its release always passes.
            if self.swallow & e.key.bit() != 0 {
                self.swallow &= !e.key.bit();
                return (true, Command::Nothing);
            }
            if e.key == Key::Alt && self.open {
                self.open = false;
                return (false, Command::Pick);
            }
            return (false, Command::Nothing);
        }
        if self.open && !e.alt && !matches!(e.key, Key::Alt | Key::Shift | Key::Mod) {
            // Alt's release was lost (e.g. Windows dropped the hook briefly): close and let the key through.
            self.open = false;
            self.swallow = 0;
            return (false, Command::Cancel);
        }
        if !self.open {
            if !allowed || !e.alt { return (false, Command::Nothing); }
            let same = match e.key { Key::Tab => false, Key::Over if same_app => true, _ => return (false, Command::Nothing) };
            self.open = true;
            self.swallow |= e.key.bit();
            return (true, Command::Open { backwards: e.shift, same_app: same });
        }
        let cmd = match e.key {
            Key::Tab | Key::Over => if e.shift { Command::Previous } else { Command::Next },
            Key::Left | Key::Up => Command::Previous,
            Key::Right | Key::Down => Command::Next,
            Key::Intro => Command::Pick,
            Key::Esc => Command::Cancel,
            _ => Command::Nothing,
        };
        if cmd != Command::Nothing {
            self.swallow |= e.key.bit();
            if matches!(cmd, Command::Pick | Command::Cancel) { self.open = false; }
            return (true, cmd);
        }
        match e.key {
            // Any other key (Alt+F4, a letter…): close and let it reach the usual window.
            Key::Other => { self.open = false; (false, Command::Cancel) }
            // Alt auto-repeat, Shift, Ctrl and Win pass through.
            _ => (false, Command::Nothing),
        }
    }
}

/// A switcher window: handle, app key (`model::group_key`), title and minimized flag.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window { pub hwnd: isize, pub app: String, pub title: String, pub min: bool }

/// Windows in switcher order: Windows' Z order with the foreground one first. `same_app`: only the
/// foreground app's (or the first's, if the foreground isn't listed). At most `max`.
pub(crate) fn sort(mut v: Vec<Window>, fg: isize, same_app: bool, max: usize) -> Vec<Window> {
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
pub(crate) fn initial(n: usize, fg_first: bool, backwards: bool) -> Option<usize> {
    match n {
        0 => None,
        1 => Some(0),
        _ if backwards => Some(n - 1),
        _ => Some(if fg_first { 1 } else { 0 }),
    }
}

/// Next or previous, wrapping around.
pub(crate) fn cycle(i: usize, n: usize, forward: bool) -> usize {
    if n == 0 { return 0; }
    if forward { (i + 1) % n } else { (i + n - 1) % n }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum View { Thumbnails, Icons }

/// Panel padding, gap between tiles and title strip height (DIP).
pub(crate) const PAD: f32 = 16.0;
pub(crate) const GAP: f32 = 8.0;
pub(crate) const TITLE_H: f32 = 38.0;
pub(crate) const RADIUS: f32 = 26.0;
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
pub(crate) struct Disp { pub w: f32, pub h: f32, pub cols: usize, pub rows: usize, pub k: f32, pub cells: Vec<[f32; 4]>, pub title: [f32; 4] }

impl Disp { pub fn n(&self) -> usize { self.cells.len() } }

/// Lays out `n` tiles to fit a `width` × `height` DIP screen: one full-size row if it fits, else shrink
/// to `MIN_K`, else several rows (last one centred), and if still too many, only those that fit.
pub(crate) fn layout(n: usize, view: View, width: f32, height: f32) -> Disp {
    let (tw, th) = match view { View::Thumbnails => THUMB, View::Icons => ICON };
    let max_w = (width * MAX_WIDTH).max(tw * MIN_K + 2.0 * PAD);
    let max_h = (height * MAX_HEIGHT).max(th * MIN_K + 2.0 * PAD + TITLE_H);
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
    let max_rows = (((max_h - 2.0 * PAD - TITLE_H + GAP) / (ch + GAP)).floor() as usize).max(1);
    let rows = n.div_ceil(cols).min(max_rows);
    let fit = n.min(cols * rows);
    let w = (2.0 * PAD + cols as f32 * cw + (cols - 1) as f32 * GAP).max(MIN_WIDTH.min(max_w));
    let h = 2.0 * PAD + rows as f32 * ch + (rows - 1) as f32 * GAP + TITLE_H;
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
    let ty = h - PAD - TITLE_H;
    Disp { w, h, cols, rows: rows, k, cells: tiles, title: [PAD + 8.0, ty + 6.0, w - PAD - 8.0, h - PAD + 2.0] }
}

/// Inside a tile: the image box (thumbnail with its window's aspect, centred above; in icon view the
/// large icon) and the app icon box (in the bottom strip; same as the image in icon view).
pub(crate) fn interior(c: [f32; 4], view: View, k: f32, aspect: f32) -> ([f32; 4], [f32; 4]) {
    let (cx, w, h) = ((c[0] + c[2]) / 2.0, c[2] - c[0], c[3] - c[1]);
    match view {
        View::Icons => {
            let side = (w.min(h) * 0.70).round();
            let r = [cx - side / 2.0, (c[1] + c[3]) / 2.0 - side / 2.0, cx + side / 2.0, (c[1] + c[3]) / 2.0 + side / 2.0];
            (r, r)
        }
        View::Thumbnails => {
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
pub(crate) fn cell_at(d: &Disp, x: f32, y: f32) -> Option<usize> {
    d.cells.iter().position(|c| x >= c[0] && x <= c[2] && y >= c[1] && y <= c[3])
}

/// Panel rect centred in an area (screen pixels), from its DIP size and scale.
pub(crate) fn center(area: (i32, i32, i32, i32), w: f32, h: f32, s: f32) -> (i32, i32, i32, i32) {
    let (pw, ph) = ((w * s).round() as i32, (h * s).round() as i32);
    let x = area.0 + ((area.2 - area.0) - pw) / 2;
    let y = area.1 + ((area.3 - area.1) - ph) / 2;
    (x, y, x + pw, y + ph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: Key, down: bool, alt: bool) -> Ev { Ev { key: t, down: down, alt, shift: false, injected: false } }
    fn evs(t: Key, down: bool, alt: bool) -> Ev { Ev { shift: true, ..ev(t, down, alt) } }

    #[test]
    fn recognizes_keys() {
        assert_eq!(key(0x09, 0x0F), Key::Tab);
        assert_eq!(key(0xA4, 0x38), Key::Alt);
        assert_eq!(key(0xA5, 0x38), Key::Alt);
        assert_eq!(key(0x12, 0x38), Key::Alt);
        assert_eq!(key(0xA0, 0x2A), Key::Shift);
        assert_eq!(key(0xA2, 0x1D), Key::Mod);
        assert_eq!(key(0x5B, 0x5B), Key::Mod);
        // Key above Tab by position: º on Spanish (VK_OEM_5), ` on US (VK_OEM_3).
        assert_eq!(key(0xDC, 0x29), Key::Over);
        assert_eq!(key(0xC0, 0x29), Key::Over);
        // ñ (VK_OEM_3 on Spanish, elsewhere) is not.
        assert_eq!(key(0xC0, 0x27), Key::Other);
        assert_eq!(key(0x1B, 1), Key::Esc);
        assert_eq!(key(0x0D, 0x1C), Key::Intro);
        assert_eq!(key(0x73, 0x3E), Key::Other); // F4
    }

    #[test]
    fn command_roundtrip() {
        for o in [Command::Nothing, Command::Next, Command::Previous, Command::Pick, Command::Cancel,
                  Command::Open { backwards: false, same_app: false }, Command::Open { backwards: true, same_app: false },
                  Command::Open { backwards: false, same_app: true }, Command::Open { backwards: true, same_app: true }] {
            assert_eq!(Command::from_code(o.code()), o);
        }
    }

    #[test]
    fn nothing_swallowed_without_alt() {
        let mut m = Keys::default();
        for t in [Key::Tab, Key::Esc, Key::Intro, Key::Left, Key::Over, Key::Other, Key::Shift] {
            assert_eq!(m.step(ev(t, true, false), true, true), (false, Command::Nothing));
            assert_eq!(m.step(ev(t, false, false), true, true), (false, Command::Nothing));
        }
        assert!(!m.is_open());
    }

    #[test]
    fn full_alt_tab() {
        let mut m = Keys::default();
        assert_eq!(m.step(ev(Key::Alt, true, true), true, true), (false, Command::Nothing));
        // Tab is swallowed and opens.
        assert_eq!(m.step(ev(Key::Tab, true, true), true, true), (true, Command::Open { backwards: false, same_app: false }));
        assert!(m.is_open());
        assert_eq!(m.step(ev(Key::Tab, false, true), true, true), (true, Command::Nothing));
        // Tab again: next; with Shift, previous.
        assert_eq!(m.step(ev(Key::Tab, true, true), true, true), (true, Command::Next));
        assert_eq!(m.step(ev(Key::Tab, false, true), true, true), (true, Command::Nothing));
        assert_eq!(m.step(evs(Key::Shift, true, true), true, true), (false, Command::Nothing));
        assert_eq!(m.step(evs(Key::Tab, true, true), true, true), (true, Command::Previous));
        assert_eq!(m.step(evs(Key::Tab, false, true), true, true), (true, Command::Nothing));
        assert_eq!(m.step(ev(Key::Shift, false, true), true, true), (false, Command::Nothing));
        // Alt auto-repeat passes.
        assert_eq!(m.step(ev(Key::Alt, true, true), true, true), (false, Command::Nothing));
        // Releasing Alt passes (Windows must see it) and picks.
        assert_eq!(m.step(ev(Key::Alt, false, false), true, true), (false, Command::Pick));
        assert!(!m.is_open());
        assert_eq!(m.step(ev(Key::Tab, true, false), true, true), (false, Command::Nothing));
    }

    #[test]
    fn shift_on_open_goes_backwards() {
        let mut m = Keys::default();
        assert_eq!(m.step(evs(Key::Tab, true, true), true, true), (true, Command::Open { backwards: true, same_app: false }));
    }

    #[test]
    fn esc_cancels_and_tab_reopens() {
        let mut m = Keys::default();
        m.step(ev(Key::Tab, true, true), true, true);
        assert_eq!(m.step(ev(Key::Esc, true, true), true, true), (true, Command::Cancel));
        assert!(!m.is_open());
        // Esc's release is swallowed too (its press was).
        assert_eq!(m.step(ev(Key::Esc, false, true), true, true), (true, Command::Nothing));
        // With Alt still down, another Tab reopens.
        assert_eq!(m.step(ev(Key::Tab, true, true), true, true).1, Command::Open { backwards: false, same_app: false });
        assert_eq!(m.step(ev(Key::Alt, false, false), true, true), (false, Command::Pick));
        // A later lone Esc isn't ours.
        assert_eq!(m.step(ev(Key::Esc, true, false), true, true), (false, Command::Nothing));
    }

    #[test]
    fn arrows_and_enter() {
        let mut m = Keys::default();
        m.step(ev(Key::Tab, true, true), true, true);
        assert_eq!(m.step(ev(Key::Right, true, true), true, true), (true, Command::Next));
        assert_eq!(m.step(ev(Key::Down, true, true), true, true), (true, Command::Next));
        assert_eq!(m.step(ev(Key::Left, true, true), true, true), (true, Command::Previous));
        assert_eq!(m.step(ev(Key::Up, true, true), true, true), (true, Command::Previous));
        assert_eq!(m.step(ev(Key::Intro, true, true), true, true), (true, Command::Pick));
        assert!(!m.is_open());
        assert_eq!(m.step(ev(Key::Intro, false, true), true, true), (true, Command::Nothing));
        // Releasing Alt doesn't pick again.
        assert_eq!(m.step(ev(Key::Alt, false, false), true, true), (false, Command::Nothing));
    }

    #[test]
    fn other_key_closes_and_passes() {
        let mut m = Keys::default();
        m.step(ev(Key::Tab, true, true), true, true);
        // Alt+F4 with the switcher open: it closes and F4 reaches the window.
        assert_eq!(m.step(ev(Key::Other, true, true), true, true), (false, Command::Cancel));
        assert!(!m.is_open());
        assert_eq!(m.step(ev(Key::Other, false, true), true, true), (false, Command::Nothing));
        // Ctrl and Win don't close it.
        m.step(ev(Key::Tab, true, true), true, true);
        assert_eq!(m.step(ev(Key::Mod, true, true), true, true), (false, Command::Nothing));
        assert!(m.is_open());
    }

    #[test]
    fn not_allowed_leaves_all_to_windows() {
        let mut m = Keys::default();
        // Switcher hung or windowless: Alt+Tab reaches Windows.
        assert_eq!(m.step(ev(Key::Tab, true, true), false, true), (false, Command::Nothing));
        assert_eq!(m.step(ev(Key::Tab, false, true), false, true), (false, Command::Nothing));
        assert!(!m.is_open());
    }

    #[test]
    fn same_app_only_when_enabled() {
        let mut m = Keys::default();
        assert_eq!(m.step(ev(Key::Over, true, true), true, false), (false, Command::Nothing));
        assert_eq!(m.step(ev(Key::Over, true, true), true, true), (true, Command::Open { backwards: false, same_app: true }));
        assert_eq!(m.step(ev(Key::Over, false, true), true, true), (true, Command::Nothing));
        assert_eq!(m.step(ev(Key::Over, true, true), true, true), (true, Command::Next));
    }

    #[test]
    fn injected_keys_untouched() {
        let mut m = Keys::default();
        let mut e = ev(Key::Tab, true, true);
        e.injected = true;
        assert_eq!(m.step(e, true, true), (false, Command::Nothing));
        assert!(!m.is_open());
        m.step(ev(Key::Tab, true, true), true, true);
        // Open: our injected mask key (or any injected key) doesn't close it.
        let mut o = ev(Key::Other, true, true);
        o.injected = true;
        assert_eq!(m.step(o, true, true), (false, Command::Nothing));
        assert!(m.is_open());
    }

    #[test]
    fn recovers_from_lost_alt_release() {
        let mut m = Keys::default();
        m.step(ev(Key::Tab, true, true), true, true);
        // A Tab without Alt: the release was lost. Close and let Tab through.
        assert_eq!(m.step(ev(Key::Tab, true, false), true, true), (false, Command::Cancel));
        assert!(!m.is_open());
        // Nothing pending, so its release isn't swallowed.
        assert_eq!(m.step(ev(Key::Tab, false, false), true, true), (false, Command::Nothing));
    }

    fn v(h: isize, app: &str) -> Window { Window { hwnd: h, app: app.into(), title: format!("v{h}"), min: false } }

    #[test]
    fn window_order() {
        let z = vec![v(1, "a"), v(2, "b"), v(3, "a"), v(4, "c")];
        assert_eq!(sort(z.clone(), 1, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        // Foreground lower in Z (e.g. a topmost window ahead): moves first.
        assert_eq!(sort(z.clone(), 3, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1, 2, 4]);
        assert_eq!(sort(z.clone(), 99, false, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
        assert_eq!(sort(z.clone(), 3, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![3, 1]);
        assert_eq!(sort(z.clone(), 99, true, 20).iter().map(|w| w.hwnd).collect::<Vec<_>>(), vec![1, 3]);
        assert_eq!(sort(z.clone(), 1, false, 2).len(), 2);
        assert!(sort(Vec::new(), 1, true, 5).is_empty());
    }

    #[test]
    fn initial_pick_and_movement() {
        assert_eq!(initial(0, true, false), None);
        assert_eq!(initial(1, true, false), Some(0));
        assert_eq!(initial(1, true, true), Some(0));
        assert_eq!(initial(5, true, false), Some(1));
        assert_eq!(initial(5, false, false), Some(0));
        assert_eq!(initial(5, true, true), Some(4));
        assert_eq!(cycle(4, 5, true), 0);
        assert_eq!(cycle(0, 5, false), 4);
        assert_eq!(cycle(2, 5, true), 3);
        assert_eq!(cycle(0, 0, true), 0);
    }

    #[test]
    fn one_full_size_row_if_it_fits() {
        let d = layout(4, View::Thumbnails, 1920.0, 1080.0);
        assert_eq!((d.cols, d.rows, d.k, d.n()), (4, 1, 1.0, 4));
        assert!((d.w - (2.0 * PAD + 4.0 * THUMB.0 + 3.0 * GAP)).abs() < 1e-3);
        assert!((d.h - (2.0 * PAD + THUMB.1 + TITLE_H)).abs() < 1e-3);
        for w in d.cells.windows(2) { assert!(w[0][2] + GAP - 1e-3 <= w[1][0]); }
        assert!(d.cells[0][0] >= PAD - 1e-3 && d.cells[3][2] <= d.w - PAD + 1e-3);
        // A single one: centred, with the minimum width for the title.
        let u = layout(1, View::Icons, 1920.0, 1080.0);
        assert_eq!(u.n(), 1);
        assert!((u.w - MIN_WIDTH).abs() < 1e-3);
        assert!(((u.cells[0][0] + u.cells[0][2]) / 2.0 - u.w / 2.0).abs() < 1e-3);
        // Zero is treated as one (never painted empty, but must not break).
        assert_eq!(layout(0, View::Icons, 1920.0, 1080.0).n(), 1);
    }

    #[test]
    fn shrinks_before_wrapping() {
        // 8 thumbnails in 1280 DIP: too wide at full size but fit shrunk.
        let d = layout(8, View::Thumbnails, 1280.0, 800.0);
        assert_eq!(d.rows, 1);
        assert!(d.k < 1.0 && d.k >= MIN_K);
        assert!(d.w <= 1280.0 * MAX_WIDTH + 1e-3);
    }

    #[test]
    fn many_wrap_with_last_row_centred() {
        let d = layout(20, View::Thumbnails, 1280.0, 800.0);
        assert!(d.rows > 1);
        assert_eq!(d.k, MIN_K);
        assert!(d.w <= 1280.0 * MAX_WIDTH + 1e-3 && d.h <= 800.0 * MAX_HEIGHT + 1e-3);
        let n = d.n();
        assert!(n <= 20 && n == 20.min(d.cols * d.rows));
        let last = &d.cells[(d.rows - 1) * d.cols..];
        let (l, r) = (last[0][0], last[last.len() - 1][2]);
        assert!(((l + r) / 2.0 - d.w / 2.0).abs() < 1e-3);
        for (i, a) in d.cells.iter().enumerate() {
            for b in &d.cells[i + 1..] { assert!(a[2] <= b[0] + 1e-3 || b[2] <= a[0] + 1e-3 || a[3] <= b[1] + 1e-3 || b[3] <= a[1] + 1e-3); }
        }
    }

    #[test]
    fn only_those_that_fit() {
        // Small screen, a hundred windows: as many rows as fit in height.
        let d = layout(100, View::Thumbnails, 1024.0, 600.0);
        assert!(d.n() < 100);
        assert!(d.h <= 600.0 * MAX_HEIGHT + 1e-3);
        assert_eq!(d.n(), d.cols * d.rows);
        // Absurdly narrow screen: at least one tile.
        let e = layout(5, View::Icons, 50.0, 50.0);
        assert!(e.n() >= 1 && e.cols >= 1 && e.rows >= 1);
    }

    #[test]
    fn icons_smaller_than_thumbnails() {
        let a = layout(6, View::Icons, 1920.0, 1080.0);
        let b = layout(6, View::Thumbnails, 1920.0, 1080.0);
        assert!(a.w < b.w && a.h < b.h);
    }

    #[test]
    fn tile_interior() {
        let c = [10.0, 20.0, 10.0 + THUMB.0, 20.0 + THUMB.1];
        // Landscape window: image fills the width, centred; icon below and centred.
        let (img, ic) = interior(c, View::Thumbnails, 1.0, 2.5);
        assert!((img[2] - img[0] - (THUMB.0 - 2.0 * IN)).abs() < 1e-3);
        assert!(((img[2] - img[0]) / (img[3] - img[1]) - 2.5).abs() < 1e-3);
        assert!(img[3] <= ic[1] && ic[3] <= c[3]);
        assert!(((ic[0] + ic[2]) / 2.0 - (c[0] + c[2]) / 2.0).abs() < 1e-3);
        // Tall window: fills the height.
        let (img2, _) = interior(c, View::Thumbnails, 1.0, 0.5);
        assert!((img2[3] - img2[1] - (THUMB.1 - IN - STRIP)).abs() < 1e-3);
        assert!(img2[0] >= c[0] && img2[2] <= c[2]);
        let (img3, _) = interior(c, View::Thumbnails, 1.0, f32::NAN);
        assert!(img3.iter().all(|v| v.is_finite()));
        // Icons: centred square.
        let (a, b) = interior([0.0, 0.0, 100.0, 100.0], View::Icons, 1.0, 1.0);
        assert_eq!(a, b);
        assert!((a[2] - a[0] - (a[3] - a[1])).abs() < 1e-3 && ((a[0] + a[2]) / 2.0 - 50.0).abs() < 1e-3);
    }

    #[test]
    fn tile_under_mouse_and_centring() {
        let d = layout(3, View::Icons, 1920.0, 1080.0);
        let c = d.cells[1];
        assert_eq!(cell_at(&d, (c[0] + c[2]) / 2.0, (c[1] + c[3]) / 2.0), Some(1));
        assert_eq!(cell_at(&d, 1.0, 1.0), None);
        assert_eq!(center((0, 0, 1920, 1080), 400.0, 200.0, 1.5), (660, 390, 1260, 690));
        assert_eq!(center((-1920, 0, 0, 1080), 400.0, 200.0, 1.0), (-1160, 440, -760, 640));
    }
}
