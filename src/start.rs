//! Own Start menu: a glass panel with the Dock's pinned apps, the most used ones (Windows' own
//! counts), recent files, the account and power buttons. Typing turns it into the search, whose field
//! sits in the very same place. Off by default (`menu_inicio = si`); when on, a WH_KEYBOARD_LL hook on
//! its own thread takes the lone Windows key and Ctrl+Esc (logic in `start_model`).

use super::*;
use popup::{Content, Re, Ui};
use std::sync::atomic::{AtomicBool, AtomicU32};
use std::collections::HashMap;
use windows::core::PWSTR;
#[path = "start_model.rs"]
pub(crate) mod model;
use model::{Dir, Keys};

/// Hook → bar: open or close the panel.
pub(crate) const WM_START_MENU: u32 = WM_USER + 85;
/// To the hook thread: inject the mask key and the Windows key release (outside the hook callback).
const WM_INJECT: u32 = WM_USER + 86;
/// Unassigned key: a Windows key release right after it doesn't open Windows' Start (as AutoHotkey).
const VK_MASK: u16 = 0xE8;

const W: f32 = 600.0;
const PAD: f32 = 12.0;
const INPUT_H: f32 = 50.0;
const SIDE: f32 = 16.0;
const HDR: f32 = 22.0;
const COLS: usize = 6;
const MAX_ROWS: usize = 3;
const CELL_H: f32 = 84.0;
const ICON: f32 = 40.0;
const ROW: f32 = 42.0;
const LIST_N: usize = 4;
const FOOT: f32 = 58.0;
const ICON_PX: u32 = 64;

const ID_FIELD: u32 = 1;
const ID_ITEM0: u32 = 100;

static HOOK_THREAD: AtomicU32 = AtomicU32::new(0);
/// Window that gets `WM_START_MENU` (the bar).
static DEST: AtomicIsize = AtomicIsize::new(0);
/// Which Windows key to release after the mask.
static WIN_VK: AtomicU32 = AtomicU32::new(0);

pub(crate) fn enabled() -> bool { sys::config_value("menu_inicio").is_some_and(|v| v.eq_ignore_ascii_case("si")) }

/// Turns it on or off and saves it. UI thread only.
pub(crate) fn set_enabled(on: bool) {
    sys::set_config_value("menu_inicio", if on { "si" } else { "no" });
    if on { enable(); } else { disable(); }
}

/// Startup (UI thread): only if enabled, so off means no keyboard hook.
pub fn start() { if enabled() { enable(); } }

fn enable() {
    DEST.store(bar_hwnd().0 as isize, Ordering::Relaxed);
    refresh();
    if HOOK_THREAD.load(Ordering::Relaxed) != 0 { return; }
    let _ = std::thread::Builder::new().name("menu-inicio".into()).stack_size(256 * 1024).spawn(hook_thread);
}

fn disable() {
    let tid = HOOK_THREAD.swap(0, Ordering::Relaxed);
    if tid != 0 { unsafe { let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0)); } }
}

thread_local! { static KEYS: std::cell::Cell<Keys> = const { std::cell::Cell::new(Keys::new()) }; }

fn hook_thread() {
    unsafe {
        // Message queue before publishing the id, or `disable`'s WM_QUIT could be lost
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let tid = GetCurrentThreadId();
        if HOOK_THREAD.compare_exchange(0, tid, Ordering::Relaxed, Ordering::Relaxed).is_err() { return; }
        let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) else { let _ = HOOK_THREAD.compare_exchange(tid, 0, Ordering::Relaxed, Ordering::Relaxed); return };
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.0.is_null() && msg.message == WM_INJECT { mask_and_release(WIN_VK.load(Ordering::Relaxed) as u16); continue; }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = UnhookWindowsHookEx(h);
        let _ = HOOK_THREAD.compare_exchange(tid, 0, Ordering::Relaxed, Ordering::Relaxed);
    }
}

/// Mask key down and up, then the Windows key release that was held back.
fn mask_and_release(win: u16) {
    let ki = |vk: u16, flags: KEYBD_EVENT_FLAGS| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } } };
    let v = [ki(VK_MASK, KEYBD_EVENT_FLAGS(0)), ki(VK_MASK, KEYEVENTF_KEYUP), ki(win, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
    unsafe { SendInput(&v, size_of::<INPUT>() as i32); }
}

/// Minimal work: decide with `Keys` and post messages. Never blocks (Windows drops slow hooks).
unsafe extern "system" fn hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let k = &*(lp.0 as *const KBDLLHOOKSTRUCT);
            let m = wp.0 as u32;
            let down = m == WM_KEYDOWN || m == WM_SYSKEYDOWN;
            let dest = DEST.load(Ordering::Relaxed);
            let allowed = dest != 0 && !IsHungAppWindow(HWND(dest as _)).as_bool() && !crate::fullscreen();
            let ctrl = GetAsyncKeyState(VK_CONTROL.0 as i32) < 0;
            let mut t = KEYS.with(|c| c.get());
            let out = t.step(model::key(k.vkCode), down, k.flags.0 & LLKHF_INJECTED.0 != 0, ctrl, allowed);
            KEYS.with(|c| c.set(t));
            if out.open { let _ = PostMessageW(Some(HWND(dest as _)), WM_START_MENU, WPARAM(0), LPARAM(0)); }
            if out.reinject_win_up {
                WIN_VK.store(k.vkCode, Ordering::Relaxed);
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_INJECT, WPARAM(0), LPARAM(0));
            }
            if out.swallow { return LRESULT(1); }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

// ---------------------------------------------------------------- data

/// Something the panel opens: name, second line, what `sys::open` gets and its icon.
#[derive(Clone, Default)]
struct Entry { name: String, sub: String, target: String, icon: Option<Arc<Vec<u8>>> }

#[derive(Clone, Default)]
struct Data { pins: Vec<Entry>, used: Vec<Entry>, recent: Vec<Entry> }

static DATA: Mutex<Option<Data>> = Mutex::new(None);
static LOADING: AtomicBool = AtomicBool::new(false);

/// Gathers the lists on a worker thread and repaints the panel when ready.
fn refresh() {
    if LOADING.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        let d = gather();
        *DATA.lock().unwrap() = Some(d);
        LOADING.store(false, Ordering::Relaxed);
        popup::notify(popup::Kind::Start);
    });
}

fn gather() -> Data {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let Ok(wic) = (unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }) else { return Data::default() };
    let icon = |p: &str| search::path_icon_px(&wic, p, ICON_PX).map(Arc::new);
    let pins: Vec<Entry> = crate::dock::pinned_apps().into_iter().take(COLS * MAX_ROWS)
        .map(|(name, target)| Entry { icon: icon(&target), name, sub: String::new(), target }).collect();
    let apps = search::load_apps();
    let parsing: Vec<String> = apps.iter().map(|a| a.parsing.clone()).collect();
    let skip: Vec<String> = pins.iter().map(|p| p.target.clone()).collect();
    let entries = if sys::demo() { demo_usage(&apps) } else { user_assist() };
    let used = model::most_used(&entries, &parsing, &skip, LIST_N).into_iter().map(|i| {
        let a = &apps[i];
        Entry { name: a.name.clone(), sub: String::new(), target: format!("shell:AppsFolder\\{}", a.parsing), icon: search::shell_icon_px(&wic, &a.item, ICON_PX).map(Arc::new) }
    }).collect();
    let recent = recent_files().into_iter().map(|(path, name, when)| {
        Entry { icon: icon(&path), name, sub: when.map(crate::deskdata::ago).unwrap_or_default(), target: path }
    }).collect();
    Data { pins, used, recent }
}

/// Windows' run counts per app (what its own Start uses for «most used»).
fn user_assist() -> Vec<(String, u32, u64)> {
    use windows::Win32::System::Registry::*;
    let mut out = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        let path = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, Some(0), KEY_READ, &mut key).is_err() { return out; }
        for i in 0..4000u32 {
            let mut name = [0u16; 1024];
            let mut nl = name.len() as u32;
            let mut data = [0u8; 128];
            let mut dl = data.len() as u32;
            let r = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut nl, None, None, Some(data.as_mut_ptr()), Some(&mut dl));
            if r == ERROR_NO_MORE_ITEMS { break; }
            if r.is_err() { continue; }
            let n = model::rot13(&String::from_utf16_lossy(&name[..nl as usize]));
            if let Some((c, t)) = model::usage(&data[..dl as usize]) { out.push((n, c, t)); }
        }
        let _ = RegCloseKey(key);
    }
    out
}

/// Demo: apps every Windows 11 ships, with made-up counts.
fn demo_usage(apps: &[search::App]) -> Vec<(String, u32, u64)> {
    let want = ["calculadora", "calculator", "bloc de notas", "notepad", "paint", "recortes", "snipping", "reloj", "clock"];
    apps.iter().filter_map(|a| want.iter().position(|w| a.key.starts_with(w)).map(|p| (a.parsing.clone(), 50 - p as u32, 0))).collect()
}

/// Latest recent files (Windows' Recent folder): (shortcut path, name, modified unix time).
fn recent_files() -> Vec<(String, String, Option<u64>)> {
    if sys::demo() {
        let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        return [format!("{win}\\win.ini"), format!("{win}\\System32\\drivers\\etc\\hosts"), format!("{win}\\Web\\Wallpaper\\Windows\\img0.jpg")].into_iter()
            .filter(|p| std::path::Path::new(p).exists())
            .map(|p| { let n = p.rsplit('\\').next().unwrap_or_default().to_string(); (p, n, None) }).collect();
    }
    let dir = std::env::var("APPDATA").unwrap_or_default() + "\\Microsoft\\Windows\\Recent";
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut v: Vec<(String, String, Option<u64>)> = rd.flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let stem = name.strip_suffix(".lnk")?.to_string();
        let t = e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
        Some((e.path().to_string_lossy().to_string(), stem, Some(t)))
    }).collect();
    v.sort_by(|a, b| b.2.cmp(&a.2));
    v.truncate(LIST_N);
    v
}

// ---------------------------------------------------------------- panel

/// Opens or closes the panel, centred under the bar like the search (whose field it shares).
pub fn toggle() {
    refresh();
    let s = scale_of(bar_hwnd());
    let pm = crate::displays::bar_display();
    let wpx = (W * s) as i32;
    popup::toggle(popup::Kind::Start, pm.rc.left + pm.width() / 2 + wpx / 2);
}

/// Offscreen render (`panelshot`): the lists, loaded right away.
pub(crate) fn shot_load() { *DATA.lock().unwrap() = Some(gather()); }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act { Pin(usize), Used(usize), Recent(usize), All, Lock, Sleep, Restart, Off }

const POWER: [(Act, &str, &str); 4] = [
    (Act::Lock, "\u{E72E}", "Bloquear"), (Act::Sleep, "\u{E708}", "Suspender"), (Act::Restart, "\u{E777}", "Reiniciar…"), (Act::Off, "\u{E7E8}", "Apagar…"),
];

pub struct StartPanel {
    d: Data,
    opened: Instant,
    /// Items as last painted: where they are and what they do (index = hit id − ID_ITEM0)
    slots: Vec<(D2D_RECT_F, Act)>,
    sel: Option<usize>,
    hover_prev: Option<u32>,
    bmps: HashMap<String, ID2D1Bitmap>,
    bmp_rt: RtKey,
    avatar: Option<ID2D1Bitmap>,
}

impl StartPanel {
    pub fn new() -> Self {
        StartPanel { d: Data::default(), opened: Instant::now(), slots: Vec::new(), sel: None, hover_prev: None, bmps: HashMap::new(), bmp_rt: RtKey::default(), avatar: None }
    }

    fn rows(&self) -> usize { self.d.pins.len().div_ceil(COLS).clamp(1, MAX_ROWS) }

    /// Top of the pinned grid, of the two lists and of the footer.
    fn layout(&self) -> (f32, f32, f32) {
        let grid = PAD + INPUT_H + 12.0 + HDR + 4.0;
        let lists = grid + self.rows() as f32 * CELL_H + 8.0;
        // The lists take as many rows as the longer one has (one for the empty message)
        let n = self.d.used.len().max(self.d.recent.len()).clamp(1, LIST_N);
        let foot = lists + HDR + 4.0 + n as f32 * ROW + 8.0;
        (grid, lists, foot)
    }

    fn bitmap(&mut self, rt: &ID2D1RenderTarget, key: &str, px: &Arc<Vec<u8>>) -> Option<ID2D1Bitmap> {
        if self.bmp_rt.fresh(rt) { self.bmps.clear(); self.avatar = None; }
        if let Some(b) = self.bmps.get(key) { return Some(b.clone()); }
        let b = deskw::bitmap(rt, px, ICON_PX)?;
        self.bmps.insert(key.to_string(), b.clone());
        Some(b)
    }

    fn icon(&mut self, ui: &Ui, e: &Entry, x: f32, y: f32, size: f32) {
        match &e.icon {
            Some(px) => if let Some(b) = self.bitmap(ui.rt, &e.target, px) { deskw::draw_art(ui.rt, &b, ICON_PX, ui.p.snap(x), ui.p.snap(y), size, 0.0); },
            None => ui.glyph(&ui.f.icon_l, "\u{E8A5}", x, y, size, size, &ui.dim),
        }
    }

    fn run(&self, a: Act) -> Re {
        let target = |v: &Vec<Entry>, i: usize| v.get(i).map(|e| e.target.clone());
        let open = |t: Option<String>| -> Re { match t { Some(t) => Re::CloseRun(Box::new(move || sys::open(&t))), None => Re::Stay } };
        match a {
            Act::Pin(i) => open(target(&self.d.pins, i)),
            Act::Used(i) => open(target(&self.d.used, i)),
            Act::Recent(i) => open(target(&self.d.recent, i)),
            Act::All => Re::CloseRun(Box::new(crate::launchpad::toggle)),
            Act::Lock => Re::CloseRun(Box::new(sys::lock)),
            Act::Sleep => Re::CloseRun(Box::new(sys::sleep)),
            Act::Restart => Re::CloseRun(Box::new(|| if sys::ask(bar_hwnd(), i18n::t("¿Reiniciar el equipo ahora?")) { sys::restart(); })),
            Act::Off => Re::CloseRun(Box::new(|| if sys::ask(bar_hwnd(), i18n::t("¿Apagar el equipo ahora?")) { sys::shutdown(); })),
        }
    }

    /// Items in reading order for the arrows (all slots but the field).
    fn step_sel(&mut self, d: Dir) {
        let rects: Vec<[f32; 4]> = self.slots.iter().map(|(r, _)| [r.left, r.top, r.right, r.bottom]).collect();
        if rects.is_empty() { return; }
        self.sel = Some(match self.sel { None => 0, Some(i) => model::nav(&rects, i, d).unwrap_or(i) });
    }

    fn section(&self, ui: &Ui, label: &'static str, x: f32, y: f32) {
        ui.text(&ui.f.small, i18n::t(label), x + 6.0, y, HDR, &ui.faint);
    }

    fn list(&mut self, ui: &mut Ui, which: u8, x0: f32, x1: f32, y: f32, since: f32) {
        let v = if which == 0 { self.d.used.clone() } else { self.d.recent.clone() };
        if v.is_empty() {
            let msg = if which == 0 { "Aún sin datos de uso" } else { "Sin archivos recientes" };
            ui.text(&ui.f.sub, i18n::t(msg), x0 + 6.0, y, ROW, &ui.faint);
            return;
        }
        for (i, e) in v.iter().enumerate().take(LIST_N) {
            let r = rect(x0, y + i as f32 * ROW, x1, y + (i + 1) as f32 * ROW);
            let act = if which == 0 { Act::Used(i) } else { Act::Recent(i) };
            let b = popup::rise(ui.rt, popup::stagger(since, 0.10 + 0.03 * i as f32, 0.26));
            self.item_bg(ui, r, act);
            self.icon(ui, e, x0 + 8.0, r.top + (ROW - 26.0) / 2.0, 26.0);
            let tx = x0 + 44.0;
            let name = crate::card::ellipsize(&e.name, x1 - tx - 8.0, |t| ui.p.width(&ui.f.lbl, t));
            if e.sub.is_empty() {
                ui.text(&ui.f.lbl, &name, tx, r.top, ROW, &ui.white);
            } else {
                ui.text(&ui.f.lbl, &name, tx, r.top + 3.0, ROW / 2.0, &ui.white);
                ui.text(&ui.f.sub, &e.sub, tx, r.top + ROW / 2.0 - 2.0, ROW / 2.0, &ui.faint);
            }
            popup::rise_end(ui.rt, b);
        }
    }

    /// Registers the item and paints its hover / keyboard highlight.
    fn item_bg(&mut self, ui: &mut Ui, r: D2D_RECT_F, act: Act) {
        let n = self.slots.len();
        let id = ID_ITEM0 + n as u32;
        self.slots.push((r, act));
        ui.hit(r, id);
        let k = if self.sel == Some(n) { 1.0 } else { ui.heat(id) };
        if k > 0.01 { unsafe { ui.rt.FillRoundedRectangle(&rrect(r, 9.0), &ui.wa(0.10 * k)); } }
    }
}

impl Content for StartPanel {
    fn size(&self) -> (f32, f32) { (W, self.layout().2 + FOOT) }

    fn shown(&mut self) {
        if let Some(d) = DATA.lock().unwrap().clone() { self.d = d; }
        self.opened = Instant::now();
        self.sel = None;
        self.hover_prev = None;
    }

    fn data(&mut self) {
        if let Some(d) = DATA.lock().unwrap().clone() { self.d = d; self.bmps.clear(); }
    }

    fn animating(&self) -> bool { self.opened.elapsed().as_secs_f32() < 0.6 }

    fn paint(&mut self, ui: &mut Ui) {
        let rt = ui.rt;
        let since = self.opened.elapsed().as_secs_f32();
        // Hovering an item selects it (like the arrows)
        if ui.hover != self.hover_prev {
            if let Some(h) = ui.hover { if h >= ID_ITEM0 { self.sel = None; } }
            self.hover_prev = ui.hover;
        }
        self.slots.clear();

        // ---- Field: same place and look as the search, which takes over on the first key
        ui.glyph(&ui.f.icon_l, "\u{E721}", PAD + 6.0, PAD, 30.0, INPUT_H, &ui.dim);
        ui.text(&ui.f.q, i18n::t("Escribe para buscar"), PAD + 44.0, PAD, INPUT_H, &ui.faint);
        ui.hit(rect(PAD, PAD, W - PAD, PAD + INPUT_H), ID_FIELD);
        ui.sep(PAD + INPUT_H + 1.0);
        let (grid, lists, foot) = self.layout();

        // ---- Pinned
        let b = popup::rise(rt, popup::stagger(since, 0.03, 0.28));
        self.section(ui, "Ancladas", SIDE, grid - HDR - 4.0);
        let all = i18n::t("Todas las apps");
        let aw = ui.p.width(&ui.f.small, all) + 30.0;
        let ar = rect(W - SIDE - aw, grid - HDR - 4.0, W - SIDE, grid - 4.0);
        self.item_bg(ui, ar, Act::All);
        ui.text(&ui.f.small, all, ar.left + 9.0, ar.top, HDR, &ui.dim);
        ui.glyph(&ui.f.icon, "\u{E76C}", ar.right - 20.0, ar.top, 14.0, HDR, &ui.dim);
        popup::rise_end(rt, b);
        let cw = (W - 2.0 * SIDE) / COLS as f32;
        if self.d.pins.is_empty() {
            ui.text(&ui.f.sub, i18n::t("Las apps que ancles al Dock aparecen aquí"), SIDE + 6.0, grid, CELL_H, &ui.faint);
        }
        for (i, e) in self.d.pins.clone().iter().enumerate() {
            let (c, r) = (i % COLS, i / COLS);
            let cell = rect(SIDE + c as f32 * cw, grid + r as f32 * CELL_H, SIDE + (c + 1) as f32 * cw, grid + (r + 1) as f32 * CELL_H);
            let b = popup::rise(rt, popup::stagger(since, 0.05 + 0.018 * i as f32, 0.26));
            self.item_bg(ui, rect(cell.left + 3.0, cell.top + 2.0, cell.right - 3.0, cell.bottom - 2.0), Act::Pin(i));
            self.icon(ui, e, (cell.left + cell.right - ICON) / 2.0, cell.top + 11.0, ICON);
            let name = crate::card::ellipsize(&e.name, cw - 12.0, |t| ui.p.width(&ui.f.sub, t));
            ui.text_c(&ui.f.sub, &name, (cell.left + cell.right) / 2.0, cell.top + 56.0, 20.0, &ui.white);
            popup::rise_end(rt, b);
        }

        // ---- Most used and recent
        let mid = W / 2.0;
        let b = popup::rise(rt, popup::stagger(since, 0.09, 0.28));
        self.section(ui, "Más usadas", SIDE, lists);
        self.section(ui, "Recientes", mid + 4.0, lists);
        popup::rise_end(rt, b);
        self.list(ui, 0, SIDE, mid - 4.0, lists + HDR + 4.0, since);
        self.list(ui, 1, mid + 4.0, W - SIDE, lists + HDR + 4.0, since);

        // ---- Account and power
        ui.sep(foot);
        let b = popup::rise(rt, popup::stagger(since, 0.14, 0.28));
        let cy = foot + FOOT / 2.0;
        let ax = SIDE + 4.0;
        if self.avatar.is_none() { self.avatar = crate::avatar_pixels().and_then(|px| deskw::bitmap(rt, &px, crate::ART_PX)); }
        match &self.avatar {
            Some(bmp) => unsafe {
                if let Ok(br) = rt.CreateBitmapBrush(bmp, None, None) {
                    let s = 30.0 / crate::ART_PX as f32;
                    br.SetTransform(&Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: ax, M32: cy - 15.0 });
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ax + 15.0, Y: cy }, radiusX: 15.0, radiusY: 15.0 }, &br);
                }
            },
            None => unsafe {
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ax + 15.0, Y: cy }, radiusX: 15.0, radiusY: 15.0 }, &ui.wa(0.14));
                let ini: String = sys::display_name().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                ui.text_c(&ui.f.lbl, &ini, ax + 15.0, cy - 15.0, 30.0, &ui.white);
            },
        }
        ui.text(&ui.f.name, &sys::display_name(), ax + 42.0, cy - 15.0, 30.0, &ui.white);
        let mut x = W - SIDE - POWER.len() as f32 * 38.0;
        let mut tip = None;
        for (act, g, label) in POWER {
            let r = rect(x, cy - 17.0, x + 34.0, cy + 17.0);
            let n = self.slots.len();
            self.item_bg(ui, r, act);
            if self.sel == Some(n) || ui.is_hot(ID_ITEM0 + n as u32) { tip = Some(label); }
            ui.glyph(&ui.f.icon_l, g, r.left, r.top, 34.0, 34.0, &ui.white);
            x += 38.0;
        }
        if let Some(l) = tip { ui.text_r(&ui.f.sub, i18n::t(l), W - SIDE - POWER.len() as f32 * 38.0 - 8.0, cy - 15.0, 30.0, &ui.dim); }
        popup::rise_end(rt, b);
    }

    fn click(&mut self, id: u32, right: bool) -> Re {
        if right { return Re::Stay; }
        if id == ID_FIELD { return Re::CloseRun(Box::new(search::toggle)); }
        match id.checked_sub(ID_ITEM0).and_then(|i| self.slots.get(i as usize)) { Some(&(_, a)) => self.run(a), None => Re::Stay }
    }

    fn key(&mut self, vk: u16) -> Option<Re> {
        let d = match VIRTUAL_KEY(vk) { VK_LEFT => Dir::Left, VK_RIGHT => Dir::Right, VK_UP => Dir::Up, VK_DOWN => Dir::Down,
            VK_RETURN => return Some(match self.sel.and_then(|i| self.slots.get(i)) { Some(&(_, a)) => self.run(a), None => Re::Stay }),
            VK_TAB => Dir::Right,
            _ => return None };
        self.step_sel(d);
        Some(Re::Stay)
    }

    /// The first typed character hands over to the search, with that character in it.
    fn text(&mut self, c: char) -> Option<Re> {
        if c.is_control() { return None; }
        let s = c.to_string();
        Some(Re::CloseRun(Box::new(move || search::open_with(&s))))
    }
}
