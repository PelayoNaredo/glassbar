//! What the Dock needs from Windows: app windows (exe + AUMID, grouped like the taskbar), taskbar pins,
//! shell names and icons, window actions, Recycle Bin, jump lists and notification counts.

use super::*;
use super::model::{norm, Ident, Target, Win};
use windows::core::{Interface, GUID, PWSTR};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToStringAlloc};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};

/// System.AppUserModel.ID: how Windows groups a window or shortcut into an app.
const PKEY_AUMID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
/// Windows Settings (packaged app).
pub(super) const SETTINGS_AUMID: &str = "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
pub(super) const TERMINAL_AUMID: &str = "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App";
/// Recycle Bin (its icon changes when empty or full).
pub(super) const TRASH: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

/// String value of a property (frees what it allocates).
unsafe fn store_string(ps: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    unsafe {
        let mut v = ps.GetValue(key).ok()?;
        let s = PropVariantToStringAlloc(&v).ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s });
        let _ = PropVariantClear(&mut v);
        s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// AUMID a window declares (Store apps, browsers, web apps…). None if it doesn't.
fn window_aumid(h: HWND) -> Option<String> {
    unsafe {
        let ps: IPropertyStore = SHGetPropertyStoreForWindow(h).ok()?;
        store_string(&ps, &PKEY_AUMID)
    }
}

/// Cached per-window and per-process info (opening processes and reading properties isn't free; this
/// keeps polling windows every second cheap).
#[derive(Default)]
pub(super) struct WinCache {
    exe: HashMap<u32, String>,
    /// process → its package AUMID (None: not packaged)
    pkg: HashMap<u32, Option<String>>,
    /// window → (process, exe, AUMID, when the AUMID was read)
    win: HashMap<isize, (u32, String, Option<String>, Instant)>,
}

/// App windows (Alt+Tab ones on the current virtual desktop) in Z order, excluding Glassbar's.
pub(super) fn snapshot(c: &mut WinCache) -> Vec<Win> {
    let own = std::process::id();
    let mut out = Vec::new();
    for h in sys::app_windows() {
        let pid0 = sys::window_pid(h);
        if pid0 == own { continue; }
        let key = h.0 as isize;
        // Some apps set their AUMID a while after creating the window: re-check every 15 s
        let fresh = c.win.get(&key).is_some_and(|e| e.0 == pid0 && !e.1.ends_with("\\applicationframehost.exe") && e.3.elapsed() < Duration::from_secs(15));
        if !fresh {
            let pid = sys::real_pid(h);
            let exe = c.exe.entry(pid).or_insert_with(|| sys::process_path(pid).map(|p| norm(&p)).unwrap_or_default()).clone();
            // No AUMID on the window: use its process package's (MSIX apps like Claude, otherwise they
            // didn't group with their pinned icon)
            let aumid = window_aumid(h).or_else(|| c.pkg.entry(pid).or_insert_with(|| sys::process_aumid(pid)).clone());
            c.win.insert(key, (pid0, exe, aumid.map(|a| norm(&a)), Instant::now()));
        }
        let Some(e) = c.win.get(&key) else { continue };
        let mut buf = [0u16; 256];
        let n = unsafe { GetWindowTextW(h, &mut buf) } as usize;
        let title = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        out.push(Win { hwnd: key, exe: e.1.clone(), aumid: e.2.clone(), title, min: unsafe { IsIconic(h).as_bool() } });
    }
        // Forget windows that no longer exist
    c.win.retain(|k, _| out.iter().any(|w| w.hwnd == *k));
    if c.exe.len() > 200 { c.exe.clear(); }
    if c.pkg.len() > 200 { c.pkg.clear(); }
    out
}

/// Active window (top of its owner chain: a dialog counts as its main window).
pub(super) fn foreground() -> isize {
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() { return 0; }
        let root = GetAncestor(h, GA_ROOTOWNER);
        if root.0.is_null() { h.0 as isize } else { root.0 as isize }
    }
}

/// How a pin is identified: a shortcut's exe and AUMID, a plain exe, or an AUMID.
pub(super) fn ident(t: &Target) -> Ident {
    match t {
        Target::App(a) => Ident { exe: None, aumid: Some(norm(a)) },
        Target::Path(p) if p.to_lowercase().ends_with(".lnk") => lnk_ident(p).unwrap_or_default(),
        Target::Path(p) => Ident { exe: Some(norm(p)), aumid: None },
    }
}

fn lnk_ident(p: &str) -> Option<Ident> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = sl.cast().ok()?;
        pf.Load(&HSTRING::from(p), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        let _ = sl.GetPath(&mut buf, std::ptr::null_mut(), 0);
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let exe = String::from_utf16_lossy(&buf[..n]);
        let aumid = sl.cast::<IPropertyStore>().ok().and_then(|ps| store_string(&ps, &PKEY_AUMID));
        Some(Ident { exe: (!exe.trim().is_empty()).then(|| norm(&exe)), aumid: aumid.map(|a| norm(&a)) })
    }
}

/// Name shown by the shell (Start and Explorer).
pub(super) fn display_name(parsing: &str) -> Option<String> {
    unsafe {
        let it: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        let p = it.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }
}

/// Does it exist? (the file, or the app in "All apps")
pub(super) fn exists(t: &Target) -> bool {
    match t {
        Target::Path(p) => std::path::Path::new(p).exists(),
        Target::App(_) => unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(t.parsing()), None).is_ok() },
    }
}

/// Executable description ("Microsoft Edge", "Windows Explorer"…).
fn file_description(path: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    unsafe {
        let h = HSTRING::from(path);
        let n = GetFileVersionInfoSizeW(&h, None);
        if n == 0 || n > 4 << 20 { return None; }
        let mut buf = vec![0u8; n as usize];
        GetFileVersionInfoW(&h, None, n, buf.as_mut_ptr() as _).ok()?;
        let (mut p, mut len): (*mut core::ffi::c_void, u32) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(buf.as_ptr() as _, w!("\\VarFileInfo\\Translation"), &mut p, &mut len).as_bool() || len < 4 || p.is_null() { return None; }
        let tr = std::slice::from_raw_parts(p as *const u16, 2);
        let q = HSTRING::from(format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", tr[0], tr[1]));
        if !VerQueryValueW(buf.as_ptr() as _, &q, &mut p, &mut len).as_bool() || len == 0 || p.is_null() { return None; }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, len as usize));
        let s = s.trim_end_matches('\0').trim().to_string();
        (!s.is_empty() && s.chars().count() <= 40).then_some(s)
    }
}

/// Display name for an exe: Windows' own as the taskbar names them; others by description or file name.
pub(super) fn exe_name(path: &str) -> String {
    let file = path.rsplit('\\').next().unwrap_or(path);
    let stem = file.rsplit_once('.').map(|x| x.0).unwrap_or(file);
    match stem.to_lowercase().as_str() {
        "explorer" => return i18n::t("Explorador").to_string(),
        "windowsterminal" => return "Terminal".to_string(),
        _ => {}
    }
    file_description(path).unwrap_or_else(|| { let mut c = stem.chars(); c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default() })
}

/// Name of a pin.
pub(super) fn name_of(t: &Target) -> String {
    match t {
        Target::Path(p) if p.to_lowercase().ends_with(".exe") => exe_name(p),
        Target::Path(p) => display_name(p).unwrap_or_else(|| {
            let f = p.rsplit('\\').next().unwrap_or(p);
            f.rsplit_once('.').map(|x| x.0).unwrap_or(f).to_string()
        }),
        Target::App(_) => display_name(&t.parsing()).unwrap_or_else(|| i18n::t("App").to_string()),
    }
}

/// Shell icon at `px` × `px`, premultiplied BGRA. The bitmap is often straight alpha despite its format
/// (color above alpha ⇒ straight); premultiply BEFORE scaling or transparent pixels bleed into halos.
pub(crate) fn icon(parsing: &str, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing), None).ok()?;
        item_icon(&wic, &f, px)
    }
}

/// `icon` for a shell item already at hand (search, Launchpad and Start menu use it too).
pub(crate) fn item_icon(wic: &IWICImagingFactory, f: &IShellItemImageFactory, px: u32) -> Option<Vec<u8>> {
    unsafe {
        let hb = f.GetImage(SIZE { cx: px as i32, cy: px as i32 }, SIIGBF(SIIGBF_ICONONLY.0 | SIIGBF_BIGGERSIZEOK.0)).ok()?;
        let out = (|| {
            let raw = wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUseAlpha).ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            raw.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 || w > 1024 || h > 1024 { return None; }
            let mut buf = vec![0u8; (w * h * 4) as usize];
            raw.CopyPixels(std::ptr::null(), w * 4, &mut buf).ok()?;
            let straight = model_straight(&buf);
            let src: IWICBitmapSource = if straight { raw.into() } else { wic.CreateBitmapFromHBITMAP(hb, HPALETTE::default(), WICBitmapUsePremultipliedAlpha).ok()?.into() };
            let cv = wic.CreateFormatConverter().ok()?;
            cv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let side = w.min(h);
            let clip = wic.CreateBitmapClipper().ok()?;
            clip.Initialize(&cv, &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 }).ok()?;
            let sc = wic.CreateBitmapScaler().ok()?;
            sc.Initialize(&clip, px, px, if side == px { WICBitmapInterpolationModeNearestNeighbor } else { WICBitmapInterpolationModeFant }).ok()?;
            let mut v = vec![0u8; (px * px * 4) as usize];
            sc.CopyPixels(std::ptr::null(), px * 4, &mut v).ok()?;
            // (truly premultiplied: color never exceeds alpha)
            for p in v.chunks_exact_mut(4) { let a = p[3]; for c in &mut p[..3] { *c = (*c).min(a); } }
            Some(v)
        })();
        let _ = DeleteObject(HGDIOBJ(hb.0));
        out
    }
}

/// Straight (non-premultiplied) alpha? (some pixel with more color than alpha)
fn model_straight(bgra: &[u8]) -> bool { bgra.chunks_exact(4).any(|p| p[0].max(p[1]).max(p[2]) > p[3]) }

pub(super) fn launch(t: &Target) { sys::open(&t.parsing()); }

/// Another window of the app: Explorer opens a new one; anything else is relaunched (most apps open a
/// new window; single-window apps come to front).
pub(super) fn new_window(t: &Target, exe: Option<&str>) {
    let is_explorer = |p: &str| p.to_lowercase().ends_with("\\explorer.exe");
    if exe.is_some_and(is_explorer) || matches!(t, Target::Path(p) if is_explorer(p)) { sys::open("explorer.exe"); return; }
    launch(t);
}

pub(super) fn activate(h: isize) { sys::activate(HWND(h as _)); }
pub(super) fn minimize(h: isize) { sys::minimize(HWND(h as _)); }
pub(super) fn close(h: isize) { sys::close(HWND(h as _)); }

/// Raises a window without activating it (mid file drag): toggling TOPMOST on and off works where
/// activating and `HWND_TOP` don't. Windows already topmost are left alone.
pub(super) fn raise(h: isize) {
    let h = HWND(h as _);
    unsafe {
        if !IsWindow(Some(h)).as_bool() { return; }
        if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_SHOWNOACTIVATE); }
        if GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 { return; }
        let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, f);
        let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, f);
    }
}

/// How files dropped on an icon are opened: a packaged app (AUMID, via its file-type registration), an
/// exe with args (a shortcut's own args first) or Explorer.
#[derive(Clone, Debug)]
pub(super) enum Opener { Aumid { id: String, exe: Option<String> }, Exe { exe: String, args: String, dir: Option<String> }, Explorer }

/// Resolves the opener for a Dock item (a pin, or an open window's exe and AUMID).
pub(super) fn opener(target: Option<&Target>, id: &Ident) -> Option<Opener> {
    let is_explorer = |p: &str| p.to_lowercase().ends_with("\\explorer.exe");
    if id.exe.as_deref().is_some_and(is_explorer) || matches!(target, Some(Target::Path(p)) if is_explorer(p)) { return Some(Opener::Explorer); }
    match target {
        Some(Target::Path(p)) if p.to_lowercase().ends_with(".lnk") => {
            let l = lnk_full(p)?;
            if let Some(a) = l.3.filter(|a| model::is_package_aumid(a)) { return Some(Opener::Aumid { id: a, exe: (!l.0.is_empty()).then_some(l.0) }); }
            if l.0.is_empty() { return None; }
            if is_explorer(&l.0) { return Some(Opener::Explorer); }
            Some(Opener::Exe { exe: l.0, args: l.1, dir: l.2 })
        }
        Some(Target::Path(p)) => Some(Opener::Exe { exe: p.clone(), args: String::new(), dir: None }),
        Some(Target::App(a)) if model::is_package_aumid(a) => Some(Opener::Aumid { id: a.clone(), exe: None }),
        // Desktop apps in "All apps": their executable
        Some(Target::App(a)) => app_exe(a).map(|exe| if is_explorer(&exe) { Opener::Explorer } else { Opener::Exe { exe, args: String::new(), dir: None } }),
        None => match (&id.aumid, &id.exe) {
            (Some(a), exe) if model::is_package_aumid(a) => Some(Opener::Aumid { id: a.clone(), exe: exe.clone() }),
            // Packaged app whose window doesn't report its package AUMID: its exe can't be launched by
            // hand (WindowsApps), but the shell can open it by its "All apps" AUMID
            (Some(a), Some(e)) if e.contains("\\windowsapps\\") => Some(Opener::Aumid { id: a.clone(), exe: None }),
            (_, Some(e)) => Some(Opener::Exe { exe: e.clone(), args: String::new(), dir: None }),
            _ => None,
        },
    }
}

/// Target, arguments, working directory and AUMID of a shortcut.
fn lnk_full(p: &str) -> Option<(String, String, Option<String>, Option<String>)> {
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = sl.cast().ok()?;
        pf.Load(&HSTRING::from(p), STGM_READ).ok()?;
        let s = |buf: &[u16]| { let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len()); String::from_utf16_lossy(&buf[..n]).trim().to_string() };
        let mut exe = [0u16; 1024];
        let _ = sl.GetPath(&mut exe, std::ptr::null_mut(), 0);
        let mut args = [0u16; 2048];
        let _ = sl.GetArguments(&mut args);
        let mut dir = [0u16; 1024];
        let _ = sl.GetWorkingDirectory(&mut dir);
        let aumid = sl.cast::<IPropertyStore>().ok().and_then(|ps| store_string(&ps, &PKEY_AUMID));
        let d = s(&dir);
        Some((s(&exe), s(&args), (!d.is_empty()).then_some(d), aumid))
    }
}

/// Executable of a desktop app in "All apps" (System.Link.TargetParsingPath).
fn app_exe(aumid: &str) -> Option<String> {
    const PKEY_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
    unsafe {
        let it: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{aumid}")), None).ok()?;
        let p = it.GetString(&PKEY_TARGET).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.filter(|s| s.to_lowercase().ends_with(".exe") && std::path::Path::new(s).exists())
    }
}

/// Opens files with that app on a separate thread (opening can be slow: network, sleeping disk, app
/// startup) so the Dock and the drag source don't stall.
pub(super) fn open_with(o: Opener, paths: Vec<String>) {
    if paths.is_empty() { return; }
    let _ = std::thread::Builder::new().name("dock-abrir".into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let run = |exe: &str, args: &str, dir: Option<&str>| {
            let (f, a) = (HSTRING::from(exe), HSTRING::from(args));
            let d = dir.map(HSTRING::from);
            let mut ei = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI, lpVerb: w!("open"), lpFile: PCWSTR(f.as_ptr()),
                lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) }, lpDirectory: d.as_ref().map(|d| PCWSTR(d.as_ptr())).unwrap_or(PCWSTR::null()),
                nShow: SW_SHOWNORMAL.0, ..Default::default()
            };
            ShellExecuteExW(&mut ei).is_ok()
        };
        // (Windows command lines cap at 32767 chars: leave room for the rest)
        let quoted = |extra: &str| { let q = model::quote_args(&paths, 30000 - extra.len()); if extra.is_empty() { q } else { format!("{extra} {q}") } };
        match &o {
            Opener::Explorer => {
                // One window per folder; files open their folder with the first one selected
                let mut files_done = false;
                for p in paths.iter().take(8) {
                    let dir = std::path::Path::new(p).is_dir();
                    if !dir && files_done { continue; }
                    files_done |= !dir;
                    run("explorer.exe", &model::explorer_args(p, dir), None);
                }
            }
            Opener::Exe { exe, args, dir } => { run(exe, &quoted(args), dir.as_deref()); }
            Opener::Aumid { id, exe } => {
                let ok = (|| -> Option<()> {
                    let am: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER).ok()?;
                    let pidls: Vec<*mut windows::Win32::UI::Shell::Common::ITEMIDLIST> = paths.iter().filter_map(|p| { let mut pl = std::ptr::null_mut(); SHParseDisplayName(&HSTRING::from(p.as_str()), None, &mut pl, 0, None).ok().map(|_| pl) }).collect();
                    if pidls.is_empty() { return None; }
                    let consts: Vec<*const windows::Win32::UI::Shell::Common::ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
                    let arr = SHCreateShellItemArrayFromIDLists(&consts);
                    for p in pidls { ILFree(Some(p)); }
                    am.ActivateForFile(&HSTRING::from(id.as_str()), &arr.ok()?, w!("open")).ok().map(|_| ())
                })();
                // App not registered for those types: pass the paths as arguments (packaged desktop apps
                // take them that way), else fall back to its exe
                let ok = ok.or_else(|| {
                    let am: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER).ok()?;
                    am.ActivateApplication(&HSTRING::from(id.as_str()), &HSTRING::from(quoted("")), AO_NONE).ok().map(|_| ())
                });
                if ok.is_none() { if let Some(e) = exe { run(e, &quoted(""), None); } }
            }
        }
        CoUninitialize();
    });
}

/// Sends files to the Recycle Bin (never deletes permanently: Windows warns first if something won't
/// fit or the drive has no bin), on a thread with Windows' progress dialog.
pub(super) fn recycle(paths: Vec<String>) {
    let paths: Vec<String> = paths.into_iter().filter(|p| model::recyclable(p)).collect();
    if paths.is_empty() { return; }
    let _ = std::thread::Builder::new().name("dock-papelera".into()).stack_size(512 * 1024).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = (|| -> Option<()> {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).ok()?;
            op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_ALLOWUNDO.0 as u32 | FOF_NOCONFIRMATION.0 as u32 | FOF_WANTNUKEWARNING.0 as u32 | FOFX_RECYCLEONDELETE.0 | FOFX_ADDUNDORECORD.0)).ok()?;
            let mut any = false;
            for p in &paths {
                if let Ok(it) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_str()), None) { any |= op.DeleteItem(&it, None).is_ok(); }
            }
            if !any { return None; }
            op.PerformOperations().ok()
        })();
        CoUninitialize();
    });
}

/// Is the Recycle Bin empty (all drives)? Assumes full if unknown.
pub(super) fn trash_empty() -> bool {
    let mut q = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut q).is_ok() && q.i64NumItems == 0 }
}

pub(super) fn empty_trash() {
    unsafe { let _ = SHEmptyRecycleBinW(Some(bar_hwnd()), PCWSTR::null(), 0); }
}

/// Is any (non-minimized) app window over that screen rect? Then the Dock's background isn't the
/// wallpaper and the glass mustn't pretend it is.
pub(super) fn covered(r: RECT) -> bool {
    let own = std::process::id();
    sys::app_windows().into_iter().any(|h| unsafe {
        if sys::window_pid(h) == own || IsIconic(h).as_bool() { return false; }
        // Visible rect (without the Windows 11 invisible border)
        let mut v = RECT::default();
        if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as _, size_of::<RECT>() as u32).is_err() && GetWindowRect(h, &mut v).is_err() { return false; }
        v.left < r.right && r.left < v.right && v.top < r.bottom && r.top < v.bottom
    })
}


fn reg_binary(key: &str, val: &str) -> Vec<u8> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let (k, v) = (HSTRING::from(key), HSTRING::from(val));
        let mut size = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, None, Some(&mut size)).is_err() || size == 0 || size > 1 << 20 { return Vec::new(); }
        let mut buf = vec![0u8; size as usize];
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).is_err() { return Vec::new(); }
        buf.truncate(size as usize);
        buf
    }
}

/// Windows taskbar pins in order: shortcuts in its folder plus packaged apps from the registry (read only).
pub(super) fn taskbar_pins() -> Vec<Target> {
    let dir = std::env::var("APPDATA").unwrap_or_default() + "\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar";
    let mut names: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.to_lowercase().ends_with(".lnk")).collect()).unwrap_or_default();
    names.sort();
    let blob = reg_binary("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband", "Favorites");
    let mut found: Vec<(usize, Target)> = model::order_by_blob(&blob, &names).into_iter()
        .map(|i| (model::utf16_find(&blob, &names[i]).unwrap_or(usize::MAX), Target::Path(format!("{dir}\\{}", names[i])))).collect();
    for (pos, a) in model::blob_aumids(&blob) {
        let t = Target::App(a);
        if exists(&t) && !found.iter().any(|f| f.1.key() == t.key()) { found.push((pos, t)); }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

/// Default browser (the one opening https links).
fn default_browser() -> Option<String> {
    unsafe {
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let hr = AssocQueryStringW(ASSOCF(0x1000) /* ASSOCF_IS_PROTOCOL */, ASSOCSTR_EXECUTABLE, w!("https"), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n);
        if hr.is_err() { return None; }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let p = String::from_utf16_lossy(&buf[..len]);
        (p.to_lowercase().ends_with(".exe") && std::path::Path::new(&p).exists()).then_some(p)
    }
}

/// Nothing pinned to read: Explorer, default browser, Terminal and Settings.
pub(super) fn defaults() -> Vec<Target> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let mut v = vec![Target::Path(format!("{win}\\explorer.exe"))];
    if let Some(b) = default_browser() { v.push(Target::Path(b)); }
    for a in [TERMINAL_AUMID, SETTINGS_AUMID] {
        let t = Target::App(a.into());
        if exists(&t) { v.push(t); }
    }
    v
}

/// What "Pin" pins for an open app: its AUMID if it's in "All apps" (opens like from Start), else its exe.
pub(super) fn pin_target(exe: &str, aumid: Option<&str>) -> Option<Target> {
    if let Some(a) = aumid {
        let t = Target::App(a.to_string());
        if exists(&t) { return Some(t); }
    }
    (!exe.is_empty()).then(|| Target::Path(exe.to_string()))
}

/// Per-app notification counts from the Action Center (AUMID, count). None without permission (asked from
/// the phone widget; never here).
pub(super) fn notif_counts() -> Option<Vec<(String, u32)>> {
    use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
    use windows::UI::Notifications::NotificationKinds;
    let l = UserNotificationListener::Current().ok()?;
    if l.GetAccessStatus().ok()? != UserNotificationListenerAccessStatus::Allowed { return None; }
    let v = l.GetNotificationsAsync(NotificationKinds::Toast).ok()?.join().ok()?;
    let mut out: Vec<(String, u32)> = Vec::new();
    for n in v {
        let a = n.AppInfo().and_then(|a| a.AppUserModelId()).map(|h| h.to_string()).unwrap_or_default();
        if a.is_empty() { continue; }
        match out.iter_mut().find(|o| o.0 == a) { Some(o) => o.1 += 1, None => out.push((a, 1)) }
    }
    Some(out)
}


/// System.Recycle.DateDeleted
const DATE_DELETED: windows::Win32::Foundation::PROPERTYKEY = windows::Win32::Foundation::PROPERTYKEY { fmtid: GUID::from_u128(0x9B174B33_40FF_11D2_A27E_00C04FC30871), pid: 3 };

/// Recycle Bin contents: (item, name, deletion FILETIME), newest first.
fn trash_list() -> Vec<(IShellItem, String, u64)> {
    let mut v = Vec::new();
    unsafe {
        let Ok(bin) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) else { return v };
        let Ok(en) = bin.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return v };
        loop {
            let mut one = [None];
            let mut n = 0u32;
            if en.Next(&mut one, Some(&mut n)).is_err() || n == 0 { break; }
            let Some(it) = one[0].take() else { break };
            let name = it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }).unwrap_or_default();
            let when = it.cast::<IShellItem2>().ok().and_then(|i2| i2.GetFileTime(&DATE_DELETED).ok()).map(|f| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64).unwrap_or(0);
            // (the bin reports the original path: the name is enough)
            let name = name.rsplit('\\').next().unwrap_or(&name).to_string();
            v.push((it, name, when));
            if v.len() > 5000 { break; }
        }
    }
    v.sort_by(|a, b| b.2.cmp(&a.2));
    v
}

/// Most recently deleted items (name, seconds since deletion), and the total count.
pub(super) fn trash_recent(max: usize) -> (Vec<(String, u64)>, usize) {
    let v = trash_list();
    let now = unsafe { let f = windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime(); ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64 };
    let n = v.len();
    (v.into_iter().take(max).map(|(_, s, w)| (s, now.saturating_sub(w) / 10_000_000)).collect(), n)
}

/// Restores the most recently deleted item to its original place. Returns its name.
pub(super) fn restore_last() -> Option<String> {
    let (it, name, _) = trash_list().into_iter().next()?;
    unsafe {
        let cm: IContextMenu = it.BindToHandler(None, &BHID_SFUIObject).ok()?;
        let menu = CreatePopupMenu().ok()?;
        let _ = cm.QueryContextMenu(menu, 0, 1, 0x7FFF, CMF_NORMAL);
        let ci = CMINVOKECOMMANDINFO { cbSize: size_of::<CMINVOKECOMMANDINFO>() as u32, fMask: SEE_MASK_FLAG_NO_UI, hwnd: bar_hwnd(), lpVerb: windows::core::PCSTR(c"undelete".as_ptr() as _), nShow: SW_SHOWNORMAL.0, ..Default::default() };
        let r = cm.InvokeCommand(&ci);
        let _ = DestroyMenu(menu);
        r.ok().map(|_| name)
    }
}

#[cfg(test)]
mod trash {
    /// Real, with a temp file: `cargo test -- --ignored real_trash --nocapture`. Recycles it, checks it's
    /// the latest, restores it (then deletes it for good).
    #[test]
    #[ignore]
    fn real_trash() {
        use super::*;
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
        let p = std::env::temp_dir().join(format!("glassbar_prueba_{}.txt", std::process::id()));
        std::fs::write(&p, "prueba").unwrap();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        recycle(vec![p.to_string_lossy().into_owned()]);
        let t0 = std::time::Instant::now();
        while p.exists() && t0.elapsed().as_secs() < 10 { std::thread::sleep(std::time::Duration::from_millis(100)); }
        assert!(!p.exists(), "not moved to the Recycle Bin");
        let (v, n) = trash_recent(3);
        println!("{n} in the Recycle Bin; latest: {:?}", v.first());
        assert_eq!(v.first().map(|x| x.0.as_str()), Some(name.as_str()));
        assert_eq!(restore_last().as_deref(), Some(name.as_str()));
        let t0 = std::time::Instant::now();
        while !p.exists() && t0.elapsed().as_secs() < 10 { std::thread::sleep(std::time::Duration::from_millis(100)); }
        assert!(p.exists(), "not restored");
        std::fs::remove_file(&p).unwrap();
        // Leftovers from earlier runs still in the bin: clean them up too
        while let Some(n) = trash_recent(1).0.first().map(|x| x.0.clone()).filter(|n| n.starts_with("glassbar_prueba_")) {
            assert_eq!(restore_last().as_deref(), Some(n.as_str()));
            let q = std::env::temp_dir().join(&n);
            let t0 = std::time::Instant::now();
            while !q.exists() && t0.elapsed().as_secs() < 10 { std::thread::sleep(std::time::Duration::from_millis(100)); }
            std::fs::remove_file(&q).unwrap();
            println!("restored and deleted {n}");
        }
    }
}

/// An app's recent items from its jump list: (name, path or parsing name), at most `max`. Only for apps
/// with an AUMID (Store apps and desktop apps that declare one).
pub(super) fn recent_docs(aumid: &str, max: usize) -> Vec<(String, String)> {
    let mut v = Vec::new();
    unsafe {
        let Ok(dl) = CoCreateInstance::<_, IApplicationDocumentLists>(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER) else { return v };
        if dl.SetAppID(&HSTRING::from(aumid)).is_err() { return v; }
        let Ok(arr) = dl.GetList::<windows::Win32::UI::Shell::Common::IObjectArray>(ADLT_RECENT, max as u32) else { return v };
        let n = arr.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(it) = arr.GetAt::<IShellItem>(i) else { continue };
            let get = |k| it.GetDisplayName(k).ok().map(|p| { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s });
            let (Some(name), Some(path)) = (get(SIGDN_NORMALDISPLAY), get(SIGDN_DESKTOPABSOLUTEPARSING)) else { continue };
            v.push((name, path));
        }
    }
    v
}

#[cfg(test)]
mod jump_lists {
    /// `cargo test -- --ignored real_jump_list --nocapture`: how many recents Windows reports for Notepad.
    #[test]
    #[ignore]
    fn real_jump_list() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        let v = super::recent_docs("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App", 8);
        println!("{} recent", v.len());
    }
}
