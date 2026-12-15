//! Pure logic of the own Start menu: the Windows-key hook state machine, Windows' own app usage
//! counts (UserAssist) and arrow-key movement between the panel's items. No Windows calls; all tested.

const VK_ESCAPE: u32 = 0x1B;
const VK_LWIN: u32 = 0x5B;
const VK_RWIN: u32 = 0x5C;

/// A key as the hook sees it: a Windows key, Escape or anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Key { Win, Esc, Other }

pub(crate) fn key(vk: u32) -> Key {
    match vk { VK_LWIN | VK_RWIN => Key::Win, VK_ESCAPE => Key::Esc, _ => Key::Other }
}

/// What the hook does with one event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) struct Out {
    /// Hide the event from Windows.
    pub swallow: bool,
    /// Open (or close) the panel.
    pub open: bool,
    /// The Windows key release was swallowed: inject a masking key and then the release itself, so
    /// Windows sees a combo (and opens nothing) while no app keeps the key stuck down.
    pub reinject_win_up: bool,
}

/// Hook state. Golden rule: the Windows key going down always reaches Windows (Win+E, Win+D… keep
/// working); only a lone tap is taken, and only on its release.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Keys { win: bool, tap: bool, esc: bool }

impl Keys {
    pub const fn new() -> Keys { Keys { win: false, tap: false, esc: false } }

    /// One event. `allowed`: the panel can answer (otherwise Windows gets everything). `ctrl`: Ctrl is
    /// held (for Ctrl+Esc, the other way Windows opens Start).
    pub fn step(&mut self, k: Key, down: bool, injected: bool, ctrl: bool, allowed: bool) -> Out {
        if injected { return Out::default(); }
        match (k, down) {
            (Key::Win, true) => {
                // Auto-repeat sends more downs: only the first one decides
                if !self.win { self.win = true; self.tap = allowed; }
                Out::default()
            }
            (Key::Win, false) => {
                let tap = self.win && self.tap;
                self.win = false;
                self.tap = false;
                if tap { Out { swallow: true, open: true, reinject_win_up: true } } else { Out::default() }
            }
            (Key::Esc, true) if ctrl && !self.win && allowed => { self.esc = true; Out { swallow: true, open: true, reinject_win_up: false } }
            (Key::Esc, false) if self.esc => { self.esc = false; Out { swallow: true, ..Out::default() } }
            (_, true) => { self.tap = false; Out::default() }
            _ => Out::default(),
        }
    }
}

/// ROT13 on ASCII letters: how UserAssist hides its value names.
pub(crate) fn rot13(s: &str) -> String {
    s.chars().map(|c| match c {
        'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
        'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
        c => c,
    }).collect()
}

/// A UserAssist entry (Windows 7 and later, 72 bytes): (run count, last run as FILETIME).
pub(crate) fn usage(data: &[u8]) -> Option<(u32, u64)> {
    if data.len() < 68 { return None; }
    let count = u32::from_le_bytes(data[4..8].try_into().ok()?);
    let last = u64::from_le_bytes(data[60..68].try_into().ok()?);
    Some((count, last))
}

/// Most used apps: `entries` are (decoded name, run count, last run) and `apps` the Start apps'
/// parsing names. Only entries that are Start apps count (that drops installers, helpers and Windows'
/// own bookkeeping). Most runs first, the most recent breaking ties; at most `n`, none in `skip`.
pub(crate) fn most_used(entries: &[(String, u32, u64)], apps: &[String], skip: &[String], n: usize) -> Vec<usize> {
    let low = |s: &str| s.trim().to_lowercase();
    let skip: Vec<String> = skip.iter().map(|s| low(s)).collect();
    let mut best: Vec<(usize, u32, u64)> = Vec::new();
    for (name, count, last) in entries {
        if *count == 0 { continue; }
        let k = low(name);
        let Some(i) = apps.iter().position(|a| low(a) == k) else { continue };
        if skip.contains(&k) || skip.contains(&low(&format!("shell:AppsFolder\\{}", apps[i]))) { continue; }
        match best.iter_mut().find(|b| b.0 == i) {
            Some(b) => { b.1 += count; b.2 = b.2.max(*last); }
            None => best.push((i, *count, *last)),
        }
    }
    best.sort_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)));
    best.into_iter().take(n).map(|b| b.0).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dir { Left, Right, Up, Down }

/// Arrow-key move between items given as [left, top, right, bottom]: the nearest one whose centre lies
/// that way, preferring the same row or column. None if there is nothing that way.
pub(crate) fn nav(items: &[[f32; 4]], from: usize, d: Dir) -> Option<usize> {
    let c = |r: &[f32; 4]| ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
    let (fx, fy) = c(items.get(from)?);
    items.iter().enumerate().filter(|(i, _)| *i != from).filter_map(|(i, r)| {
        let (x, y) = c(r);
        let (dx, dy) = (x - fx, y - fy);
        let (along, across) = match d { Dir::Left => (-dx, dy), Dir::Right => (dx, dy), Dir::Up => (-dy, dx), Dir::Down => (dy, dx) };
        // Ahead and within a 60° cone (or straight across)
        if along <= 1.0 || across.abs() > along * 1.8 { return None; }
        Some((i, along + across.abs() * 2.5))
    }).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(k: &mut Keys, vk: u32, down: bool) -> Out { k.step(key(vk), down, false, false, true) }

    #[test]
    fn lone_tap_opens_combos_do_not() {
        let mut k = Keys::new();
        assert_eq!(ev(&mut k, VK_LWIN, true), Out::default());
        // Auto-repeat
        assert_eq!(ev(&mut k, VK_LWIN, true), Out::default());
        assert_eq!(ev(&mut k, VK_LWIN, false), Out { swallow: true, open: true, reinject_win_up: true });
        // Win+E: Windows keeps it
        assert_eq!(ev(&mut k, VK_LWIN, true), Out::default());
        assert_eq!(ev(&mut k, 0x45, true), Out::default());
        assert_eq!(ev(&mut k, 0x45, false), Out::default());
        assert_eq!(ev(&mut k, VK_LWIN, false), Out::default());
        // Win+Shift as well
        ev(&mut k, VK_RWIN, true);
        ev(&mut k, 0xA0, true);
        assert_eq!(ev(&mut k, VK_RWIN, false), Out::default());
        // And then a lone tap works again
        ev(&mut k, VK_RWIN, true);
        assert!(ev(&mut k, VK_RWIN, false).open);
    }

    #[test]
    fn not_allowed_or_injected_passes() {
        let mut k = Keys::new();
        assert_eq!(k.step(Key::Win, true, false, false, false), Out::default());
        assert_eq!(k.step(Key::Win, false, false, false, true), Out::default());
        // Our own injected release is never taken
        k.step(Key::Win, true, false, false, true);
        assert_eq!(k.step(Key::Win, false, true, false, true), Out::default());
        assert!(k.step(Key::Win, false, false, false, true).open);
        // A release without its press (hook installed mid-press) is left alone
        assert_eq!(k.step(Key::Win, false, false, false, true), Out::default());
    }

    #[test]
    fn ctrl_esc() {
        let mut k = Keys::new();
        assert_eq!(k.step(Key::Esc, true, false, true, true), Out { swallow: true, open: true, reinject_win_up: false });
        assert_eq!(k.step(Key::Esc, false, false, true, true), Out { swallow: true, ..Out::default() });
        // Plain Escape and Escape when not allowed: untouched
        assert_eq!(k.step(Key::Esc, true, false, false, true), Out::default());
        assert_eq!(k.step(Key::Esc, false, false, false, true), Out::default());
        assert_eq!(k.step(Key::Esc, true, false, true, false), Out::default());
    }

    #[test]
    fn rot13_round_trip() {
        assert_eq!(rot13("Zvpebfbsg.JvaqbjfPnyphyngbe_8jrxlo3q8oojr!Ncc"), "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert_eq!(rot13(&rot13("{6D809377}\\a.exe")), "{6D809377}\\a.exe");
    }

    #[test]
    fn usage_reads_count_and_time() {
        let mut d = vec![0u8; 72];
        d[4..8].copy_from_slice(&7u32.to_le_bytes());
        d[60..68].copy_from_slice(&133_000_000_000_000_000u64.to_le_bytes());
        assert_eq!(usage(&d), Some((7, 133_000_000_000_000_000)));
        assert_eq!(usage(&d[..16]), None);
    }

    #[test]
    fn most_used_filters_and_orders() {
        let apps: Vec<String> = ["Calc!App", "{6D809377-6AF0-444B-8957-A3773F02200E}\\Code\\code.exe", "Notepad!App", "Paint!App"].iter().map(|s| s.to_string()).collect();
        let e = |n: &str, c: u32, t: u64| (n.to_string(), c, t);
        let entries = vec![e("calc!app", 5, 10), e("setup.exe", 99, 1), e("{6D809377-6AF0-444B-8957-A3773F02200E}\\Code\\code.exe", 20, 5),
            e("Notepad!App", 5, 20), e("Paint!App", 0, 99), e("UEME_CTLSESSION", 50, 0)];
        assert_eq!(most_used(&entries, &apps, &[], 5), vec![1, 2, 0]);
        // Pinned ones are skipped (by AUMID or by shell:AppsFolder name)
        assert_eq!(most_used(&entries, &apps, &["shell:AppsFolder\\Notepad!App".into()], 5), vec![1, 0]);
        assert_eq!(most_used(&entries, &apps, &[], 1), vec![1]);
    }

    #[test]
    fn nav_moves_in_the_grid_and_down_to_the_lists() {
        // Two rows of three, then a list item under the first column
        let r = |x: f32, y: f32, w: f32, h: f32| [x, y, x + w, y + h];
        let items = [r(0.0, 0.0, 80.0, 80.0), r(90.0, 0.0, 80.0, 80.0), r(180.0, 0.0, 80.0, 80.0),
            r(0.0, 90.0, 80.0, 80.0), r(90.0, 90.0, 80.0, 80.0), r(180.0, 90.0, 80.0, 80.0), r(0.0, 200.0, 250.0, 36.0)];
        assert_eq!(nav(&items, 0, Dir::Right), Some(1));
        assert_eq!(nav(&items, 1, Dir::Down), Some(4));
        assert_eq!(nav(&items, 4, Dir::Up), Some(1));
        assert_eq!(nav(&items, 0, Dir::Left), None);
        assert_eq!(nav(&items, 2, Dir::Right), None);
        assert_eq!(nav(&items, 3, Dir::Down), Some(6));
        assert_eq!(nav(&items, 6, Dir::Up), Some(4));
    }
}
