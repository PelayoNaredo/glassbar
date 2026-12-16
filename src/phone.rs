//! Phone Link: whether the app is running and the phone notifications it posts to Windows (its own
//! databases are encrypted; those toasts are all that's readable). Test: MACBAR_PHONETEST=1.

use super::*;
use std::sync::atomic::AtomicBool;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

#[derive(Clone, Default, PartialEq)]
pub struct PNotif { pub id: u32, pub title: String, pub body: String, pub when: u64, pub app: String }

/// Recent phone photo or video: path, thumbnail (THUMB × THUMB, BGRA) and whether it's a video.
#[derive(Clone)]
pub struct PPhoto { pub path: String, pub thumb: Option<Arc<Vec<u8>>>, pub video: bool }
pub const THUMB: u32 = 192;

/// Phone wallpaper: phone screen aspect ratio (≈ 9:19).
pub const WALL_W: u32 = 132;
pub const WALL_H: u32 = 276;

/// `battery`: charge and when it was seen (only readable while the Phone Link window is open).
#[derive(Clone, Default)]
pub struct PhoneState { pub ready: bool, pub access: bool, pub running: bool, pub notifs: Vec<PNotif>, pub photos: Vec<PPhoto>,
    pub name: String, pub battery: Option<(u8, u64)>, pub wall: Option<Arc<Vec<u8>>>,
    /// Phone Link icon badge (unread count), even if the toasts never reach Windows
    pub unread: u32 }

pub static PHONE: Mutex<PhoneState> = Mutex::new(PhoneState { ready: false, access: false, running: false, notifs: Vec::new(), photos: Vec::new(),
    name: String::new(), battery: None, wall: None, unread: 0 });
/// Request a read right away (after dismissing a notification, returning to the view…).
pub static PHONE_NOW: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

const AUMID: &str = "Microsoft.YourPhone_8wekyb3d8bbwe";

/// Starts (once) the thread that polls the state every few seconds while widgets are visible.
pub fn start() {
    if STARTED.swap(true, Ordering::Relaxed) { return; }
    std::thread::spawn(|| {
        sys::background();
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
        let mut thumbs: HashMap<String, Option<Arc<Vec<u8>>>> = HashMap::new();
        let mut photos: Vec<PPhoto> = Vec::new();
        let mut round = 0u32;
        // Already seen: only notifications arriving after startup show on the island
        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
        let mut battery: Option<(u8, u64)> = None;
        let mut wall: (String, Option<Arc<Vec<u8>>>) = (String::new(), None);
        let name = if sys::demo() { (if shot_in() { "My phone" } else { "Mi móvil" }).to_string() } else { device_name() };
        loop {
            let mut st = if sys::demo() { demo() } else { read() };
            st.name = name.clone();
            let fresh: Vec<&PNotif> = st.notifs.iter().filter(|n| !seen.contains(&n.id)).collect();
            if round > 0 && !sys::demo() {
                if let Some(n) = fresh.iter().max_by_key(|n| n.when) {
                    *live::PHONE_NOTE.lock().unwrap() = (n.app.clone(), if n.title.is_empty() { n.body.clone() } else { n.title.clone() });
                    live::show(live::Hud::Phone, 4000);
                }
            }
            for n in &st.notifs { seen.insert(n.id); }
            // Only the Phone Link window shows the battery: read it when open and remember it
            if st.running && round % 3 == 0 { if let Some(b) = read_battery() { battery = Some((b, deskdata::now_unix())); } }
            st.battery = if sys::demo() { Some((72, deskdata::now_unix())) } else { battery };
            // The user picks the wallpaper (Phone Link keeps it in no readable file)
            let wp = if sys::demo() { "demo".into() } else { sys::config_value("fondo_movil").unwrap_or_default() };
            if wp == "demo" && wall.1.is_none() { wall = (wp.clone(), Some(Arc::new(gradient(WALL_W, WALL_H, [0.55, 0.70, 0.95], [0.12, 0.16, 0.32])))); }
            else if wp != wall.0 { wall = (wp.clone(), wic.as_ref().and_then(|w| load_wall(w, &wp)).map(Arc::new)); }
            st.wall = wall.1.clone();
            // Photos every minute (listing is instant; the thumbnail may fetch the file from the phone)
            if sys::demo() {
                if photos.is_empty() { photos = demo_photos(); }
            } else if round % 15 == 0 {
                if let Some(w) = &wic { photos = recent_photos(w, &mut thumbs); }
            }
            round += 1;
            st.photos = photos.clone();
            *PHONE.lock().unwrap() = st;
            // Every 4 s; paused while the desktop isn't visible
            let now = || PHONE_NOW.load(Ordering::SeqCst);
            deskdata::nap(Duration::from_secs(4), now);
            deskdata::wait_visible(now);
            PHONE_NOW.store(false, Ordering::SeqCst);
        }
    });
}

/// Phone folders Windows exposes under CrossDevice (Phone Link → file access).
fn phone_roots() -> Vec<std::path::PathBuf> {
    let base = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("CrossDevice");
    std::fs::read_dir(&base).map(|rd| rd.flatten().map(|e| e.path().join("storage")).filter(|p| p.is_dir()).collect()).unwrap_or_default()
}

/// The 3 newest camera, screenshot or Pictures items on the phone. Only dates are read (nothing is
/// downloaded); Windows makes the thumbnail, which is cached.
fn recent_photos(wic: &IWICImagingFactory, cache: &mut HashMap<String, Option<Arc<Vec<u8>>>>) -> Vec<PPhoto> {
    const IMG: [&str; 6] = ["jpg", "jpeg", "png", "heic", "webp", "gif"];
    const VID: [&str; 3] = ["mp4", "mov", "3gp"];
    let mut found: Vec<(std::time::SystemTime, std::path::PathBuf, bool)> = Vec::new();
    fn walk(dir: &std::path::Path, depth: u32, out: &mut Vec<(std::time::SystemTime, std::path::PathBuf, bool)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten().take(4000) {
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { if depth > 0 && !e.file_name().to_string_lossy().starts_with('.') { walk(&p, depth - 1, out); } continue; }
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let video = VID.contains(&ext.as_str());
            if !video && !IMG.contains(&ext.as_str()) { continue; }
            if let Ok(t) = m.modified() { out.push((t, p, video)); }
        }
    }
    for root in phone_roots() {
        walk(&root.join("DCIM"), 1, &mut found);
        walk(&root.join("Pictures"), 2, &mut found);
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    let out: Vec<PPhoto> = found.into_iter().take(3).map(|(_, p, video)| {
        let path = p.display().to_string();
        let thumb = cache.entry(path.clone()).or_insert_with(|| thumb_of(wic, &path).map(Arc::new)).clone();
        PPhoto { path, thumb, video }
    }).collect();
    if cache.len() > 40 { cache.retain(|k, _| out.iter().any(|p| p.path == *k)); }
    out
}

fn thumb_of(wic: &IWICImagingFactory, path: &str) -> Option<Vec<u8>> {
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
        let f: IShellItemImageFactory = windows::core::Interface::cast(&item).ok()?;
        let hb = f.GetImage(SIZE { cx: THUMB as i32 * 2, cy: THUMB as i32 * 2 }, SIIGBF_BIGGERSIZEOK).ok()?;
        let b = wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapIgnoreAlpha).ok();
        let _ = DeleteObject(HGDIOBJ(hb.0));
        wic_square_n(wic, &b?.into(), THUMB)
    }
}

/// Name given to the phone when pairing ("S24 Ultra de …"), from Phone Link's metadata file.
fn device_name() -> String {
    let p = std::env::var("LOCALAPPDATA").unwrap_or_default() + "\\Packages\\Microsoft.YourPhone_8wekyb3d8bbwe\\LocalCache\\DeviceMetadataStorage.json";
    let Ok(txt) = std::fs::read_to_string(p) else { return String::new() };
    let Some(i) = txt.find("\"DisplayName\"") else { return String::new() };
    let rest = &txt[i + 13..];
    let Some(a) = rest.find('"') else { return String::new() };
    let rest = &rest[a + 1..];
    rest.find('"').map(|b| rest[..b].to_string()).unwrap_or_default()
}

/// Chosen wallpaper image, center-cropped to a phone screen shape.
fn load_wall(wic: &IWICImagingFactory, path: &str) -> Option<Vec<u8>> {
    if path.is_empty() { return None; }
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let want = WALL_W as f32 / WALL_H as f32;
        let (cw, ch) = if w as f32 / h as f32 > want { ((h as f32 * want) as u32, h) } else { (w, (w as f32 / want) as u32) };
        let clip = wic.CreateBitmapClipper().ok()?;
        clip.Initialize(&frame, &WICRect { X: ((w - cw) / 2) as i32, Y: ((h - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 }).ok()?;
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&clip, WALL_W, WALL_H, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut buf = vec![0u8; (WALL_W * WALL_H * 4) as usize];
        cv.CopyPixels(std::ptr::null(), WALL_W * 4, &mut buf).ok()?;
        Some(buf)
    }
}

/// Pick the phone wallpaper (click on the phone drawing); saved in config.ini as `fondo_movil`.
pub fn pick_wallpaper() {
    std::thread::spawn(|| unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return };
        use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
        let imgs = HSTRING::from(i18n::t("Imágenes"));
        let spec = [COMDLG_FILTERSPEC { pszName: PCWSTR(imgs.as_ptr()), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.heic") }];
        let _ = dlg.SetFileTypes(&spec);
        let _ = dlg.SetTitle(&HSTRING::from(i18n::t("Fondo del móvil")));
        if dlg.Show(None).is_err() { return; }
        let Ok(item) = dlg.GetResult() else { return };
        let Ok(p) = item.GetDisplayName(SIGDN_FILESYSPATH) else { return };
        let path = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        if path.is_empty() || path.contains(['\n', '\r']) { return; }
        sys::edit_config_text(|old| {
            let mut lines: Vec<String> = old.lines().filter(|l| !l.trim_start().starts_with("fondo_movil")).map(str::to_string).collect();
            lines.push(format!("fondo_movil = {path}"));
            Some(lines.join("\n") + "\n")
        });
        deskdata::request(&PHONE_NOW);
    });
}

/// Phone battery read from the Phone Link window (its header says "60 %"). None without the window.
fn read_battery() -> Option<u8> {
    let pid = phone_pid()?;
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let cond = uia.CreatePropertyCondition(UIA_ProcessIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(pid as i32)).ok()?;
        let wins = uia.GetRootElement().ok()?.FindAll(TreeScope_Children, &cond).ok()?;
        let any = uia.CreateTrueCondition().ok()?;
        for i in 0..wins.Length().unwrap_or(0) {
            let Ok(w) = wins.GetElement(i) else { continue };
            let Ok(all) = w.FindAll(TreeScope_Descendants, &any) else { continue };
            for j in 0..all.Length().unwrap_or(0).min(600) {
                // It's in a group: "La batería está al 59 %" (or "Battery is at 59%")
                let n = all.GetElement(j).and_then(|e| e.CurrentName()).map(|b| b.to_string()).unwrap_or_default();
                let l = n.to_lowercase();
                if !(l.contains("bater") || l.contains("battery")) { continue; }
                let Some(pc) = n.find('%') else { continue };
                let digits: String = n[..pc].trim_end().chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
                if let Ok(v) = digits.parse::<u8>() { if v <= 100 { return Some(v); } }
            }
        }
        None
    }
}

/// Notifications from the "Notifications" list in the Phone Link window (if open). Each has app,
/// title, text and time ("8:06").
fn read_window_notifs() -> Option<Vec<PNotif>> {
    let pid = phone_pid()?;
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let cond = uia.CreatePropertyCondition(UIA_ProcessIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(pid as i32)).ok()?;
        let wins = uia.GetRootElement().ok()?.FindAll(TreeScope_Children, &cond).ok()?;
        let by_id = |id: &str| uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(id)).ok();
        let items_c = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &windows::Win32::System::Variant::VARIANT::from(UIA_ListItemControlTypeId.0)).ok()?;
        for i in 0..wins.Length().unwrap_or(0) {
            let Ok(w) = wins.GetElement(i) else { continue };
            let Some(hc) = by_id("NotificationsListScrollHost") else { continue };
            let Ok(host) = w.FindFirst(TreeScope_Descendants, &hc) else { continue };
            let Ok(items) = host.FindAll(TreeScope_Descendants, &items_c) else { continue };
            let text_of = |e: &IUIAutomationElement, id: &str| -> String {
                by_id(id).and_then(|c| e.FindFirst(TreeScope_Descendants, &c).ok()).and_then(|x| x.CurrentName().ok())
                    .map(|b| b.to_string().chars().filter(|c| *c != '\u{200e}' && *c != '\u{200f}').collect::<String>().trim().to_string())
                    .unwrap_or_default()
            };
            let mut out = Vec::new();
            for j in 0..items.Length().unwrap_or(0).min(20) {
                let Ok(it) = items.GetElement(j) else { continue };
                let app = text_of(&it, "AppNameTextBlock");
                let title = text_of(&it, "CompactModeTitleTextBlock");
                let body = text_of(&it, "NotificationDescriptionText");
                if title.is_empty() && body.is_empty() { continue; }
                let when = clock_to_unix(&text_of(&it, "HoverDateReceivedTextBlock"));
                // No id of its own: derive a stable one from the content
                let id = { use std::hash::{Hash, Hasher}; let mut h = std::collections::hash_map::DefaultHasher::new(); (&app, &title, &body).hash(&mut h); h.finish() as u32 };
                let (title, body) = if title.is_empty() { (body, String::new()) } else { (title, body) };
                out.push(PNotif { id, title, body, when, app });
            }
            return Some(out);
        }
        None
    }
}

/// "8:06" (today) → unix time; if it isn't a time, now.
fn clock_to_unix(s: &str) -> u64 {
    let now = deskdata::now_unix();
    let p: Vec<u32> = s.split(':').filter_map(|x| x.trim().parse().ok()).collect();
    if p.len() != 2 { return now; }
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let secs_now = t.wHour as i64 * 3600 + t.wMinute as i64 * 60 + t.wSecond as i64;
    let mut d = secs_now - (p[0] as i64 * 3600 + p[1] as i64 * 60);
    if d < 0 { d += 86_400; } // yesterday
    now.saturating_sub(d as u64)
}

/// Last seen in the Phone Link window (still shown after closing it while its badge says there
/// are notifications).
static WINDOW_CACHE: Mutex<Vec<PNotif>> = Mutex::new(Vec::new());

fn running() -> bool { phone_pid().is_some() }

/// Phone Link's process. Once found, its handle says whether it's still alive: no more searching.
fn phone_pid() -> Option<u32> {
    use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    static SEEN: Mutex<Option<(u32, isize)>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((pid, h)) = *g {
        let h = HANDLE(h as _);
        if unsafe { WaitForSingleObject(h, 0) } == WAIT_TIMEOUT { return Some(pid); }
        unsafe { let _ = CloseHandle(h); }
        *g = None;
    }
    let pid = crate::procs::list(Duration::from_secs(10)).iter().find(|p| p.name.eq_ignore_ascii_case("PhoneExperienceHost.exe"))?.pid;
    *g = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }.ok().map(|h| (pid, h.0 as isize));
    Some(pid)
}

fn texts(n: &UserNotification) -> Vec<String> {
    n.Notification().and_then(|x| x.Visual())
        .and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?))
        .and_then(|b| b.GetTextElements())
        .map(|t| t.into_iter().filter_map(|e| e.Text().ok().map(|h| h.to_string())).filter(|s| !s.trim().is_empty()).collect())
        .unwrap_or_default()
}

fn read() -> PhoneState {
    let mut st = PhoneState { ready: true, running: running(), ..Default::default() };
    // Notifications are read from Windows' notification center database (read-only): the listener
    // API grants access to an unpackaged app and then returns an empty list
    match wpn_phone_notifs() {
        Some((v, badge)) => { st.access = true; st.notifs = v; st.unread = badge; }
        None => {
            // No readable database: try the API anyway (it works when packaged)
            let Ok(l) = UserNotificationListener::Current() else { return st };
            st.access = l.GetAccessStatus().ok() == Some(UserNotificationListenerAccessStatus::Allowed);
            if !st.access { return st; }
            let Ok(v) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) else { return st };
            for n in v {
                let app = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|h| h.to_string()).unwrap_or_default();
                if !app.starts_with(AUMID) { continue; }
                let t = texts(&n);
                let Some(title) = t.first().cloned() else { continue };
                let when = n.CreationTime().map(|d| (d.UniversalTime / 10_000_000 - 11_644_473_600).max(0) as u64).unwrap_or(0);
                st.notifs.push(PNotif { id: n.Id().unwrap_or(0), title, body: t[1..].join(" · "), when, app: app_name(&app) });
            }
        }
    }
    // If they don't reach Windows (banners off), use the Phone Link window ones
    if st.notifs.is_empty() && st.running {
        if let Some(v) = read_window_notifs() { *WINDOW_CACHE.lock().unwrap() = v; }
        if st.unread == 0 && st.access { WINDOW_CACHE.lock().unwrap().clear(); }
        st.notifs = WINDOW_CACHE.lock().unwrap().clone();
    }
    let hidden = HIDDEN.lock().unwrap();
    st.notifs.retain(|n| !hidden.contains(&n.id));
    st.notifs.sort_by(|a, b| b.when.cmp(&a.when));
    st.notifs.truncate(12);
    st
}

/// Notifications dismissed from the widget (Windows won't let another app remove them: hidden here).
static HIDDEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Phone app name from the Phone Link identifier
/// ("…!YourPhoneNotifications_com.whatsapp" → "WhatsApp").
fn app_name(aumid: &str) -> String {
    if aumid.contains("!YourPhoneMessages") { return i18n::t("Mensajes").to_string(); }
    let pkg = aumid.rsplit("YourPhoneNotifications_").next().unwrap_or("").to_lowercase();
    let known = [
        ("com.whatsapp", "WhatsApp"), ("com.instagram.android", "Instagram"), ("com.google.android.gm", "Gmail"),
        ("com.google.android.youtube", "YouTube"), ("com.zhiliaoapp.musically", "TikTok"), ("org.telegram.messenger", "Telegram"),
        ("com.discord", "Discord"), ("com.valvesoftware.android.steam.community", "Steam"), ("com.spotify.music", "Spotify"),
        ("com.twitter.android", "X"), ("com.google.android.apps.walletnfcrel", "Wallet"), ("com.android.bluetooth", "Bluetooth"),
        ("com.samsung.android.app.routines", "Rutinas"), ("com.sec.spp.push", "Samsung"), ("com.osp.app.signin", "Samsung"),
        ("com.google.android.calendar", "Calendar"), ("com.facebook.orca", "Messenger"), ("com.facebook.katana", "Facebook"),
        ("com.amazon.mshop.android.shopping", "Amazon"), ("com.netflix.mediaclient", "Netflix"), ("com.reddit.frontpage", "Reddit"),
    ];
    if let Some((_, n)) = known.iter().find(|(k, _)| *k == pkg) { return n.to_string(); }
    // Unknown: last package segment, capitalized ("com.foo.bar" → "Bar")
    let last = pkg.rsplit('.').find(|s| !["android", "app", "apps", "mobile"].contains(s)).unwrap_or("");
    let mut c = last.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---- Notification center database (Windows' SQLite: winsqlite3.dll, no dependencies)
type Open = unsafe extern "C" fn(*const u8, *mut *mut core::ffi::c_void, i32, *const u8) -> i32;
type Prepare = unsafe extern "C" fn(*mut core::ffi::c_void, *const u8, i32, *mut *mut core::ffi::c_void, *mut *const u8) -> i32;
type Step = unsafe extern "C" fn(*mut core::ffi::c_void) -> i32;
type ColBlob = unsafe extern "C" fn(*mut core::ffi::c_void, i32) -> *const u8;
type ColBytes = unsafe extern "C" fn(*mut core::ffi::c_void, i32) -> i32;
type ColI64 = unsafe extern "C" fn(*mut core::ffi::c_void, i32) -> i64;
type End = unsafe extern "C" fn(*mut core::ffi::c_void) -> i32;

/// Date and size of the notification database and its journal: while they stay, its contents do too.
pub(crate) type DbStamp = [Option<(std::time::SystemTime, u64)>; 2];
pub(crate) fn notices_stamp() -> DbStamp {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_default() + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db";
    [base.clone(), base + "-wal"].map(|p| std::fs::metadata(p).ok().and_then(|m| Some((m.modified().ok()?, m.len()))))
}

/// The phone's notifications and the unread badge, read again only when the database changed (or after a
/// minute, in case a change left no trace).
fn wpn_phone_notifs() -> Option<(Vec<PNotif>, u32)> {
    static LAST: Mutex<Option<(DbStamp, Instant, (Vec<PNotif>, u32))>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    // Before reading: a change meanwhile makes the next call read again
    let stamp = notices_stamp();
    if let Some((s, t, v)) = g.as_ref() { if *s == stamp && t.elapsed() < Duration::from_secs(60) { return Some(v.clone()); } }
    let v = read_phone_notifs()?;
    *g = Some((stamp, Instant::now(), v.clone()));
    Some(v)
}

fn read_phone_notifs() -> Option<(Vec<PNotif>, u32)> {
    unsafe {
        let lib = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("winsqlite3.dll")).ok()?;
        let f = |n: windows::core::PCSTR| windows::Win32::System::LibraryLoader::GetProcAddress(lib, n);
        let open: Open = std::mem::transmute(f(windows::core::s!("sqlite3_open_v2"))?);
        let prepare: Prepare = std::mem::transmute(f(windows::core::s!("sqlite3_prepare_v2"))?);
        let step: Step = std::mem::transmute(f(windows::core::s!("sqlite3_step"))?);
        let blob: ColBlob = std::mem::transmute(f(windows::core::s!("sqlite3_column_blob"))?);
        let text: ColBlob = std::mem::transmute(f(windows::core::s!("sqlite3_column_text"))?);
        let bytes: ColBytes = std::mem::transmute(f(windows::core::s!("sqlite3_column_bytes"))?);
        let i64_: ColI64 = std::mem::transmute(f(windows::core::s!("sqlite3_column_int64"))?);
        let finalize: End = std::mem::transmute(f(windows::core::s!("sqlite3_finalize"))?);
        let close: End = std::mem::transmute(f(windows::core::s!("sqlite3_close"))?);
        let path = std::env::var("LOCALAPPDATA").ok()? + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db\0";
        let mut db = std::ptr::null_mut();
        // 1 = SQLITE_OPEN_READONLY: never written to
        if open(path.as_ptr(), &mut db, 1, std::ptr::null()) != 0 || db.is_null() { if !db.is_null() { close(db); } return None; }
        let sql = "SELECT n.Id, n.ArrivalTime, n.Payload, h.PrimaryId FROM Notification n JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
                   WHERE h.PrimaryId LIKE 'Microsoft.YourPhone_8wekyb3d8bbwe!YourPhone%' AND n.Type = 'toast' ORDER BY n.ArrivalTime DESC LIMIT 20\0";
        let mut stmt = std::ptr::null_mut();
        if prepare(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != 0 { close(db); return None; }
        let mut out = Vec::new();
        // 100 = SQLITE_ROW
        while step(stmt) == 100 {
            let id = i64_(stmt, 0) as u32;
            let ft = i64_(stmt, 1);
            let when = if ft > 0 { (ft / 10_000_000 - 11_644_473_600).max(0) as u64 } else { 0 };
            let (p, n) = (blob(stmt, 2), bytes(stmt, 2));
            if p.is_null() || n <= 0 { continue; }
            let xml = String::from_utf8_lossy(std::slice::from_raw_parts(p, n as usize)).to_string();
            let (a, an) = (text(stmt, 3), bytes(stmt, 3));
            let aumid = if a.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(a, an as usize)).to_string() };
            let t = toast_texts(&xml);
            let Some(title) = t.first().cloned() else { continue };
            out.push(PNotif { id, title, body: t[1..].join(" · "), when, app: app_name(&aumid) });
        }
        finalize(stmt);
        // Phone Link icon badge: <badge value="4"/>
        let mut badge = 0u32;
        let sql2 = "SELECT n.Payload FROM Notification n JOIN NotificationHandler h ON n.HandlerId = h.RecordId WHERE h.PrimaryId LIKE 'Microsoft.YourPhone_8wekyb3d8bbwe!%' AND n.Type = 'badge' LIMIT 1\0";
        let mut st2 = std::ptr::null_mut();
        if prepare(db, sql2.as_ptr(), -1, &mut st2, std::ptr::null_mut()) == 0 {
            if step(st2) == 100 {
                let (p, n) = (blob(st2, 0), bytes(st2, 0));
                if !p.is_null() && n > 0 {
                    let x = String::from_utf8_lossy(std::slice::from_raw_parts(p, n as usize)).to_string();
                    badge = x.split("value=\"").nth(1).and_then(|r| r.split('"').next()).and_then(|v| v.parse().ok()).unwrap_or(0);
                }
            }
            finalize(st2);
        }
        close(db);
        Some((out, badge))
    }
}

/// Toast texts (its XML `<text>` elements, minus attribution), with entities resolved.
fn toast_texts(xml: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find("<text") {
        rest = &rest[i + 5..];
        let Some(gt) = rest.find('>') else { break };
        let attrs = &rest[..gt];
        if attrs.ends_with('/') { rest = &rest[gt + 1..]; continue; }
        let body = &rest[gt + 1..];
        let Some(end) = body.find("</text>") else { break };
        let s = unescape(&body[..end]);
        if !attrs.contains("attribution") && !s.trim().is_empty() { v.push(s.trim().to_string()); }
        rest = &body[end..];
    }
    v
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.split('&');
    if let Some(first) = it.next() { out.push_str(first); }
    for part in it {
        let Some(semi) = part.find(';') else { out.push('&'); out.push_str(part); continue };
        let ent = &part[..semi];
        let ch = match ent {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'), "quot" => Some('"'), "apos" => Some('\''),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch { Some(c) => { out.push(c); out.push_str(&part[semi + 1..]); } None => { out.push('&'); out.push_str(part); } }
    }
    out
}
/// Vertical gradient image with some "hills" (for demo mode).
fn gradient(w: u32, h: u32, top: [f32; 3], bottom: [f32; 3]) -> Vec<u8> {
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h { for x in 0..w {
        let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
        let hill = 0.62 + 0.08 * (fx * 6.0).sin() + 0.04 * (fx * 13.0 + 1.0).sin();
        let k = if fy > hill { 0.35 } else { 1.0 };
        let i = ((y * w + x) * 4) as usize;
        for c in 0..3 { let val = (top[c] + (bottom[c] - top[c]) * fy) * k; v[i + 2 - c] = (val.clamp(0.0, 1.0) * 255.0) as u8; }
        v[i + 3] = 255;
    } }
    v
}

fn demo_photos() -> Vec<PPhoto> {
    let mk = |a: [f32; 3], b: [f32; 3], video| PPhoto { path: String::new(), thumb: Some(Arc::new(gradient(THUMB, THUMB, a, b))), video };
    vec![mk([0.98, 0.72, 0.45], [0.55, 0.25, 0.35], false), mk([0.45, 0.80, 0.75], [0.10, 0.30, 0.35], true), mk([0.70, 0.75, 0.95], [0.25, 0.25, 0.45], false)]
}

/// English offscreen render (`MACBAR_WIDGETSHOT` with `MACBAR_WIDGETSHOT_IDIOMA=en`): the demo is
/// in English too (outside screenshots the demo doesn't change).
fn shot_in() -> bool { desk::shot() && i18n::en() }

fn demo() -> PhoneState {
    let now = deskdata::now_unix();
    let en = shot_in();
    let n = |id, t: &str, b: &str, m: u64| PNotif { id, title: t.into(), body: b.into(), when: now - m * 60, app: ["WhatsApp", "WhatsApp", "Gmail", if en { "Calendar" } else { "Calendario" }][(id as usize - 1) % 4].into() };
    if en {
        return PhoneState { ready: true, access: true, running: true, photos: Vec::new(), name: "Demo phone".into(), battery: Some((72, now)), wall: None, unread: 0, notifs: vec![
            n(1, "Lucy", "Dinner at eight at the usual place?", 2),
            n(2, "Family", "Mum: yesterday's photos are in the album", 18),
            n(3, "Parcels", "Your parcel arrives today between 10:00 and 14:00", 64),
            n(4, "Calendar", "Team review · 16:30", 130),
        ] };
    }
    PhoneState { ready: true, access: true, running: true, photos: Vec::new(), name: "Móvil de demostración".into(), battery: Some((72, now)), wall: None, unread: 0, notifs: vec![
        n(1, "Lucía", "¿Quedamos a las ocho en el sitio de siempre?", 2),
        n(2, "Grupo Familia", "Mamá: Las fotos de ayer ya están en el álbum", 18),
        n(3, "Correos", "Tu envío llega hoy entre las 10:00 y las 14:00", 64),
        n(4, "Calendario", "Revisión con el equipo · 16:30", 130),
    ] }
}

/// Dismisses a notification (from Windows and the widget).
pub fn dismiss(id: u32) {
    std::thread::spawn(move || {
        if let Ok(l) = UserNotificationListener::Current() { let _ = l.RemoveNotification(id); }
        // In case Windows refuses (unpackaged app): at least it disappears from the widget
        HIDDEN.lock().unwrap().push(id);
        deskdata::request(&PHONE_NOW);
    });
}

/// Requests notification access (Windows shows its dialog).
pub fn ask_access() {
    std::thread::spawn(|| {
        if let Ok(l) = UserNotificationListener::Current() {
            if l.RequestAccessAsync().and_then(|a| a.join()).ok() != Some(UserNotificationListenerAccessStatus::Allowed) {
                sys::open("ms-settings:privacy-notifications");
            }
        }
        deskdata::request(&PHONE_NOW);
    });
}

pub fn selftest() {
    unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
    let st = read();
    let mut s = format!("en marcha={} acceso={} avisos del móvil={}\n", st.running, st.access, st.notifs.len());
    // Which apps have notifications now (only their id and count, no content)
    if let Ok(l) = UserNotificationListener::Current() {
        if let Ok(v) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|a| a.join()) {
            let mut by: HashMap<String, usize> = HashMap::new();
            for n in v { *by.entry(n.AppInfo().and_then(|a| a.AppUserModelId()).map(|h| h.to_string()).unwrap_or_else(|_| "?".into())).or_default() += 1; }
            s += &format!("apps con avisos: {by:?}\n");
        }
    }
    let t = Instant::now();
    if let Ok(w) = unsafe { CoCreateInstance::<_, IWICImagingFactory>(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } {
        for p in recent_photos(&w, &mut HashMap::new()) { s += &format!("foto vídeo={} miniatura={:?} bytes\n", p.video, p.thumb.map(|v| v.len())); }
    }
    s += &format!("fotos en {} ms\n", t.elapsed().as_millis());
    match wpn_phone_notifs() { Some((v, b)) => { s += &format!("base de avisos: {} del móvil, contador {b}\n", v.len()); for n in v.iter().take(5) { s += &format!("  app={} textos={} hace={}s\n", n.app, 1 + n.body.split(" · ").filter(|x| !x.is_empty()).count(), deskdata::now_unix().saturating_sub(n.when)); } } None => s += "base de avisos: no legible\n" }
    s += &format!("nombre=«{}» batería={:?}\n", device_name(), read_battery());
    match read_window_notifs() { Some(v) => { s += &format!("ventana: {} avisos\n", v.len()); for n in &v { s += &format!("  app={} titulo={}c texto={}c hace={}s\n", n.app, n.title.chars().count(), n.body.chars().count(), deskdata::now_unix().saturating_sub(n.when)); } } None => s += "ventana: cerrada\n" }
    let _ = std::fs::write(std::env::temp_dir().join("glassbar_phone.txt"), s);
}

// ---- For `avisos_win`: notifications from all apps
pub(crate) fn notice_texts(xml: &str) -> Vec<String> { toast_texts(xml) }
pub(crate) fn unescape_xml(s: &str) -> String { unescape(s) }

/// Latest `n` notifications from any app: (id, FILETIME arrival, XML, AUMID). Read-only.
pub(crate) fn recent_notices(n: u32) -> Option<Vec<(u32, i64, String, String)>> {
    unsafe {
        let lib = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("winsqlite3.dll")).ok()?;
        let f = |n: windows::core::PCSTR| windows::Win32::System::LibraryLoader::GetProcAddress(lib, n);
        let open: Open = std::mem::transmute(f(windows::core::s!("sqlite3_open_v2"))?);
        let prepare: Prepare = std::mem::transmute(f(windows::core::s!("sqlite3_prepare_v2"))?);
        let step: Step = std::mem::transmute(f(windows::core::s!("sqlite3_step"))?);
        let blob: ColBlob = std::mem::transmute(f(windows::core::s!("sqlite3_column_blob"))?);
        let text: ColBlob = std::mem::transmute(f(windows::core::s!("sqlite3_column_text"))?);
        let bytes: ColBytes = std::mem::transmute(f(windows::core::s!("sqlite3_column_bytes"))?);
        let i64_: ColI64 = std::mem::transmute(f(windows::core::s!("sqlite3_column_int64"))?);
        let finalize: End = std::mem::transmute(f(windows::core::s!("sqlite3_finalize"))?);
        let close: End = std::mem::transmute(f(windows::core::s!("sqlite3_close"))?);
        let path = std::env::var("LOCALAPPDATA").ok()? + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db\0";
        let mut db = std::ptr::null_mut();
        // 1 = SQLITE_OPEN_READONLY
        if open(path.as_ptr(), &mut db, 1, std::ptr::null()) != 0 || db.is_null() { if !db.is_null() { close(db); } return None; }
        let sql = format!("SELECT n.Id, n.ArrivalTime, n.Payload, h.PrimaryId FROM Notification n JOIN NotificationHandler h ON n.HandlerId = h.RecordId \
                   WHERE n.Type = 'toast' ORDER BY n.ArrivalTime DESC LIMIT {}\0", n.min(100));
        let mut stmt = std::ptr::null_mut();
        if prepare(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != 0 { close(db); return None; }
        let mut out = Vec::new();
        while step(stmt) == 100 {
            let (p, nb) = (blob(stmt, 2), bytes(stmt, 2));
            if p.is_null() || nb <= 0 { continue; }
            let xml = String::from_utf8_lossy(std::slice::from_raw_parts(p, nb as usize)).to_string();
            let (a, an) = (text(stmt, 3), bytes(stmt, 3));
            let aumid = if a.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(a, an as usize)).to_string() };
            out.push((i64_(stmt, 0) as u32, i64_(stmt, 1), xml, aumid));
        }
        finalize(stmt);
        close(db);
        Some(out)
    }
}

/// (type, count) from the notifications table: counts only, for the self-test.
pub(crate) fn notice_kinds() -> Option<Vec<(String, i64)>> {
    unsafe {
        let lib = windows::Win32::System::LibraryLoader::LoadLibraryW(w!("winsqlite3.dll")).ok()?;
        let f = |n: windows::core::PCSTR| windows::Win32::System::LibraryLoader::GetProcAddress(lib, n);
        let open: Open = std::mem::transmute(f(windows::core::s!("sqlite3_open_v2"))?);
        let prepare: Prepare = std::mem::transmute(f(windows::core::s!("sqlite3_prepare_v2"))?);
        let step: Step = std::mem::transmute(f(windows::core::s!("sqlite3_step"))?);
        let text: ColBlob = std::mem::transmute(f(windows::core::s!("sqlite3_column_text"))?);
        let bytes: ColBytes = std::mem::transmute(f(windows::core::s!("sqlite3_column_bytes"))?);
        let i64_: ColI64 = std::mem::transmute(f(windows::core::s!("sqlite3_column_int64"))?);
        let finalize: End = std::mem::transmute(f(windows::core::s!("sqlite3_finalize"))?);
        let close: End = std::mem::transmute(f(windows::core::s!("sqlite3_close"))?);
        let path = std::env::var("LOCALAPPDATA").ok()? + "\\Microsoft\\Windows\\Notifications\\wpndatabase.db\0";
        let mut db = std::ptr::null_mut();
        if open(path.as_ptr(), &mut db, 1, std::ptr::null()) != 0 || db.is_null() { return None; }
        let sql = "SELECT Type, COUNT(*) FROM Notification GROUP BY Type\0";
        let mut stmt = std::ptr::null_mut();
        if prepare(db, sql.as_ptr(), -1, &mut stmt, std::ptr::null_mut()) != 0 { close(db); return Some(vec![("error de consulta".into(), 0)]); }
        let mut out = Vec::new();
        while step(stmt) == 100 {
            let (a, an) = (text(stmt, 0), bytes(stmt, 0));
            let t = if a.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(a, an as usize)).to_string() };
            out.push((t, i64_(stmt, 1)));
        }
        finalize(stmt);
        close(db);
        Some(out)
    }
}
