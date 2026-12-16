//! The real wallpaper under each widget, cropped per window (honouring the Windows fit mode) as a
//! Direct2D bitmap so glass pieces refract what is actually behind them. Re-cropped only on change.

use super::*;
use popup::Ui;
use std::collections::HashMap;
use std::rc::Rc;

/// How often to check whether the wallpaper changed (path, date, fit mode or colour).
const CHECK_S: f32 = 3.0;
/// The decoded image is dropped after this long without new crops.
const IDLE_S: f32 = 30.0;
/// Longest side of the decoded image (plenty for what shows through glass).
const MAX_SIDE: u32 = 2560;

/// Wallpaper fit mode (Settings > Personalization > Background).
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Fit { Fill, Fit, Stretch, Center, Tile, Span }

/// Premultiplied BGRA image.
pub(crate) struct Img { pub w: u32, pub h: u32, pub px: Vec<u8> }

#[derive(Clone, PartialEq)]
struct Cfg { path: String, fit: Fit, bg: [u8; 3] }

struct State { cfg: Cfg, stamp: u64, checked: Instant, img: Option<Rc<Img>>, used: Instant }

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// Per-window crop already on the GPU: (fingerprint, render target, bitmap)
    static CROPS: RefCell<HashMap<isize, (u64, windows::core::IUnknown, ID2D1Bitmap)>> = RefCell::new(HashMap::new());
    /// Offscreen render (`desk::shot`): virtual window rect and monitor, in pixels
    static SHOT_WIN: std::cell::Cell<Option<(R, R)>> = const { std::cell::Cell::new(None) };
    /// Offscreen render with a plain colour instead of the wallpaper (e.g. light, for dark ink)
    static SHOT_PLAIN: std::cell::Cell<Option<[u8; 3]>> = const { std::cell::Cell::new(None) };
}

/// Offscreen render: use a plain colour instead of the wallpaper.
pub(crate) fn set_shot_plain(c: Option<[u8; 3]>) { SHOT_PLAIN.with(|p| p.set(c)); }

/// Offscreen render: the painted widget "sits" at `win` inside monitor `mon`.
pub(crate) fn set_shot_window(v: Option<(R, R)>) { SHOT_WIN.with(|c| c.set(v)); }

fn hash(parts: &[u64]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts { h ^= *p; h = h.wrapping_mul(0x0100_0000_01b3); h ^= h >> 29; }
    h
}

fn hash_str(s: &str) -> u64 { hash(&s.bytes().map(|b| b as u64).collect::<Vec<_>>()) }

/// String value under HKEY_CURRENT_USER.
fn reg_hkcu(key: &str, val: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut buf = vec![0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(val), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        Some(String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]).trim().to_string())
    }
}

/// Fit mode from the WallpaperStyle and TileWallpaper registry values.
pub(crate) fn fit_of(style: &str, tile: &str) -> Fit {
    if tile.trim() == "1" { return Fit::Tile; }
    match style.trim() { "6" => Fit::Fit, "2" => Fit::Stretch, "0" => Fit::Center, "22" => Fit::Span, _ => Fit::Fill }
}

/// «r g b» (Control Panel\Colors\Background) → colour; black if unparseable.
pub(crate) fn color_of(s: &str) -> [u8; 3] {
    let v: Vec<u8> = s.split_whitespace().filter_map(|p| p.parse().ok()).collect();
    if v.len() == 3 { [v[0], v[1], v[2]] } else { [0, 0, 0] }
}

/// Most prominent wallpaper colour, adjusted to work as an accent. None if grey or unreadable.
/// Cached until the wallpaper changes.
pub fn wallpaper_accent() -> Option<u32> {
    static CACHE: std::sync::Mutex<Option<(String, Option<u32>)>> = std::sync::Mutex::new(None);
    let cfg = read_cfg();
    let key = format!("{}|{}", cfg.path, stamp_of(&cfg));
    if let Some((k, c)) = CACHE.lock().unwrap().as_ref() { if *k == key { return *c; } }
    let c = decode(&cfg.path).and_then(|img| accent_of(&img.px));
    *CACHE.lock().unwrap() = Some((key, c));
    c
}

/// From BGRA pixels: heaviest hue (weighted by saturation and value) over 24 sectors, using its mean
/// colour brought to a usable brightness.
pub fn accent_of(px: &[u8]) -> Option<u32> {
    let mut sect = [(0f32, 0f32, 0f32, 0f32); 24];
    for p in px.chunks_exact(4).step_by(7) {
        let (b, g, r) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
        let s = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if s < 0.25 || mx < 0.2 { continue; }
        let h = if mx == r { ((g - b) / (mx - mn)).rem_euclid(6.0) } else if mx == g { (b - r) / (mx - mn) + 2.0 } else { (r - g) / (mx - mn) + 4.0 } * 60.0;
        let w = s * s * mx;
        let k = ((h / 15.0) as usize).min(23);
        sect[k].0 += w; sect[k].1 += r * w; sect[k].2 += g * w; sect[k].3 += b * w;
    }
    let (w, r, g, b) = sect.iter().copied().fold((0.0, 0.0, 0.0, 0.0), |a, s| if s.0 > a.0 { s } else { a });
    if w <= 0.0 { return None; }
    let (r, g, b) = (r / w, g / w, b / w);
    // Match the built-in accents: top channel ~0.93, saturation at least 0.6
    let mx = r.max(g).max(b).max(1e-3);
    const V: f32 = 0.93;
    let s = 1.0 - r.min(g).min(b) / mx;
    // In HSV each channel is V·(1 − S·x): scaling (V − channel) raises saturation, keeps the hue
    let k = if s > 0.0 { s.max(0.6) / s } else { 1.0 };
    let f = |c: f32| V - (V - c / mx * V) * k;
    let q = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
    Some((q(f(r)) << 16) | (q(f(g)) << 8) | q(f(b)))
}

#[cfg(test)]
mod accent_tests {
    fn px(c: [u8; 3], n: usize) -> Vec<u8> { std::iter::repeat_n([c[2], c[1], c[0], 255], n).flatten().collect() }
    #[test]
    fn from_wallpaper() {
        // Grey: no accent
        assert_eq!(super::accent_of(&px([120, 120, 120], 700)), None);
        // Lots of dull blue and a bit of bright orange: the heavier one wins, brightened
        let mut v = px([40, 60, 110], 7000);
        v.extend(px([250, 130, 20], 700));
        let c = super::accent_of(&v).unwrap();
        let (r, g, b) = (c >> 16, (c >> 8) & 255, c & 255);
        assert!(b > r && b > g && b >= 230, "{c:06X}");
        assert!(r < 140, "saturado: {c:06X}");
    }
}

/// Current wallpaper settings from Windows.
fn read_cfg() -> Cfg {
    let mut buf = [0u16; 520];
    unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    let mut path = String::from_utf16_lossy(&buf[..n]).trim().to_string();
    // If the original is gone, Windows keeps showing its transcoded copy
    if !path.is_empty() && !std::path::Path::new(&path).exists() {
        let tr = std::env::var("APPDATA").unwrap_or_default() + "\\Microsoft\\Windows\\Themes\\TranscodedWallpaper";
        path = if std::path::Path::new(&tr).exists() { tr } else { String::new() };
    }
    let d = "Control Panel\\Desktop";
    let fit = fit_of(&reg_hkcu(d, "WallpaperStyle").unwrap_or_default(), &reg_hkcu(d, "TileWallpaper").unwrap_or_default());
    let bg = color_of(&reg_hkcu("Control Panel\\Colors", "Background").unwrap_or_default());
    Cfg { path, fit, bg }
}

/// Wallpaper fingerprint: path, file date and size, fit mode and colour.
fn stamp_of(c: &Cfg) -> u64 {
    let (mt, len) = std::fs::metadata(&c.path).ok().map(|m| (m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0), m.len())).unwrap_or((0, 0));
    hash(&[hash_str(&c.path), mt, len, c.fit as u64, u32::from_le_bytes([c.bg[0], c.bg[1], c.bg[2], 0]) as u64])
}

/// Decodes the wallpaper (downscaled if huge) to premultiplied BGRA.
fn decode(path: &str) -> Option<Img> {
    if path.is_empty() { return None; }
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnLoad).ok()?;
        let src: IWICBitmapSource = dec.GetFrame(0).ok()?.into();
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 { return None; }
        let k = (MAX_SIDE as f32 / w.max(h) as f32).min(1.0);
        let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let sc = wic.CreateBitmapScaler().ok()?;
        sc.Initialize(&src, nw, nh, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let cv = wic.CreateFormatConverter().ok()?;
        cv.Initialize(&sc, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut px = vec![0u8; (nw * nh * 4) as usize];
        cv.CopyPixels(std::ptr::null(), nw * 4, &mut px).ok()?;
        Some(Img { w: nw, h: nh, px })
    }
}

/// Screen-pixel rect: (x, y, width, height).
pub(crate) type R = (i32, i32, i32, i32);

/// Image placement (scale x, scale y, origin x, origin y) for an area (the monitor, or the whole
/// virtual desktop for Span).
pub(crate) fn placement(iw: u32, ih: u32, fit: Fit, area: R) -> (f32, f32, f32, f32) {
    let (ax, ay, aw, ah) = (area.0 as f32, area.1 as f32, area.2 as f32, area.3 as f32);
    let (iw, ih) = (iw as f32, ih as f32);
    let (sx, sy) = match fit {
        Fit::Fill | Fit::Span => { let s = (aw / iw).max(ah / ih); (s, s) }
        Fit::Fit => { let s = (aw / iw).min(ah / ih); (s, s) }
        Fit::Stretch => (aw / iw, ah / ih),
        Fit::Center | Fit::Tile => (1.0, 1.0),
    };
    if fit == Fit::Tile { return (1.0, 1.0, ax, ay); }
    (sx, sy, ax + (aw - iw * sx) / 2.0, ay + (ah - ih * sy) / 2.0)
}

/// Wallpaper piece under `win` (opaque premultiplied BGRA). Without an image, the background colour.
pub(crate) fn crop(img: Option<&Img>, fit: Fit, bg: [u8; 3], area: R, win: R) -> Vec<u8> {
    let (ww, wh) = (win.2.max(1) as usize, win.3.max(1) as usize);
    let mut out = vec![0u8; ww * wh * 4];
    let bgpx = [bg[2], bg[1], bg[0], 255];
    let Some(img) = img.filter(|i| i.w > 0 && i.h > 0) else {
        for p in out.chunks_exact_mut(4) { p.copy_from_slice(&bgpx); }
        return out;
    };
    let (sx, sy, ox, oy) = placement(img.w, img.h, fit, area);
    let (iw, ih) = (img.w as i64, img.h as i64);
    let tile = fit == Fit::Tile;
    let at = |x: i64, y: i64| -> [f32; 4] {
        let (x, y) = if tile { (x.rem_euclid(iw), y.rem_euclid(ih)) } else { (x.clamp(0, iw - 1), y.clamp(0, ih - 1)) };
        let o = ((y * iw + x) * 4) as usize;
        [img.px[o] as f32, img.px[o + 1] as f32, img.px[o + 2] as f32, img.px[o + 3] as f32]
    };
    for j in 0..wh {
        let sy_ = win.1 as f32 + j as f32 + 0.5;
        let v = (sy_ - oy) / sy - 0.5;
        for i in 0..ww {
            let sx_ = win.0 as f32 + i as f32 + 0.5;
            let u = (sx_ - ox) / sx - 0.5;
            let o = (j * ww + i) * 4;
            // Outside the image (Fit or Center): Windows' background colour
            if !tile && (u < -0.5 || v < -0.5 || u > img.w as f32 - 0.5 || v > img.h as f32 - 0.5) {
                out[o..o + 4].copy_from_slice(&bgpx);
                continue;
            }
            let (x0, y0) = (u.floor(), v.floor());
            let (fx, fy) = (u - x0, v - y0);
            let (x0, y0) = (x0 as i64, y0 as i64);
            let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
            for k in 0..3 {
                let top = a[k] + (b[k] - a[k]) * fx;
                let bot = c[k] + (d[k] - c[k]) * fx;
                out[o + k] = (top + (bot - top) * fy).round().clamp(0.0, 255.0) as u8;
            }
            out[o + 3] = 255;
        }
    }
    out
}

/// Current wallpaper (rechecked every few seconds) and its fingerprint.
fn current() -> (Cfg, u64) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let fresh = s.as_ref().is_some_and(|st| st.checked.elapsed().as_secs_f32() < CHECK_S);
        if !fresh {
            let cfg = read_cfg();
            let stamp = stamp_of(&cfg);
            match s.as_mut() {
                Some(st) if st.stamp == stamp => { st.checked = Instant::now(); }
                _ => { *s = Some(State { cfg, stamp, checked: Instant::now(), img: None, used: Instant::now() }); }
            }
        }
        let st = s.as_mut().unwrap();
        // Idle for a while: drop the big image (crops are already on the GPU)
        if st.img.is_some() && st.used.elapsed().as_secs_f32() > IDLE_S { st.img = None; }
        (st.cfg.clone(), st.stamp)
    })
}

/// Drops the decoded image if idle (`current` also does, but it only runs while something is painted).
pub(crate) fn drop_idle() {
    STATE.with(|s| if let Some(st) = s.borrow_mut().as_mut() { if st.used.elapsed().as_secs_f32() > IDLE_S / 2.0 { st.img = None; } });
}

/// Is the image all black? Animated wallpapers (Wallpaper Engine etc.) leave Windows a black image.
fn is_black(img: &Img) -> bool {
    let n = (img.px.len() / 4).max(1);
    let step = (n / 4096).max(1);
    let (mut sum, mut k) = (0u64, 0u64);
    for i in (0..n).step_by(step) { let o = i * 4; sum += img.px[o] as u64 + img.px[o + 1] as u64 + img.px[o + 2] as u64; k += 1; }
    sum / (k.max(1) * 3) < 4
}

/// The visible wallpaper. None if Windows' copy is black (animated wallpaper): glass then refracts
/// only the widget content instead of a made-up backdrop.
fn decode_usable(path: &str) -> Option<Img> {
    decode(path).filter(|img| !is_black(img))
}

fn image(path: &str) -> Option<Rc<Img>> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let st = s.as_mut()?;
        st.used = Instant::now();
        if st.img.is_none() { st.img = decode_usable(path).map(Rc::new); }
        st.img.clone()
    })
}

/// Wallpaper piece under the widget being painted, as a window-sized D2D bitmap, plus its fingerprint.
/// None if no widget is being painted.
pub fn under(ui: &Ui) -> Option<(ID2D1Bitmap, u64)> { under_rt(ui.rt, ui.s, desk::current_hwnd()) }

/// Same for any window (the Dock): wallpaper under `hwnd` for render target `rt` at scale `s`.
pub(crate) fn under_rt(rt: &ID2D1RenderTarget, s: f32, hwnd: Option<HWND>) -> Option<(ID2D1Bitmap, u64)> {
    use windows::core::Interface;
    let (cfg, stamp) = current();
    let span = || unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
    let (win, area, k): (R, R, isize) = if let Some((win, mon)) = SHOT_WIN.with(|c| c.get()) {
        // Offscreen render: a virtual window on a virtual monitor (with Span the wallpaper spans it,
        // not the real desktop)
        (win, mon, -1)
    } else {
        let hwnd = hwnd?;
        let mut wr = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut wr).ok()?; }
        let win: R = (wr.left, wr.top, wr.right - wr.left, wr.bottom - wr.top);
        let area: R = if cfg.fit == Fit::Span { span() } else {
            let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            unsafe { let _ = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi); }
            let m = mi.rcMonitor;
            (m.left, m.top, m.right - m.left, m.bottom - m.top)
        };
        (win, area, hwnd.0 as isize)
    };
    if win.2 <= 0 || win.3 <= 0 { return None; }
    let key = hash(&[stamp ^ SHOT_PLAIN.with(|p| p.get()).map(|c| 1 + c[0] as u64).unwrap_or(0), win.0 as u64, win.1 as u64, win.2 as u64, win.3 as u64, area.0 as u64, area.1 as u64, area.2 as u64, area.3 as u64]);
    let unk = rt.cast::<windows::core::IUnknown>().ok()?;
    if let Some(b) = CROPS.with(|c| c.borrow().get(&k).filter(|e| e.0 == key && e.1 == unk).map(|e| e.2.clone())) { return Some((b, key)); }
    let plain = if k == -1 { SHOT_PLAIN.with(|p| p.get()) } else { None };
    let img = if plain.is_some() { None } else { image(&cfg.path) };
    // Animated or unreadable wallpaper: nothing to refract (transparent beats a black crop)
    if plain.is_none() && img.is_none() { return None; }
    let px = crop(img.as_deref(), cfg.fit, plain.unwrap_or(cfg.bg), area, win);
    let s = s.max(0.5);
    let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * s, dpiY: 96.0 * s };
    let bmp = unsafe { rt.CreateBitmap(D2D_SIZE_U { width: win.2 as u32, height: win.3 as u32 }, Some(px.as_ptr() as _), win.2 as u32 * 4, &bp).ok()? };
    CROPS.with(|c| {
        let mut c = c.borrow_mut();
        c.retain(|&h, _| h == -1 || unsafe { IsWindow(Some(HWND(h as _))).as_bool() });
        if c.len() > 32 { c.clear(); }
        c.insert(k, (key, unk, bmp.clone()));
    });
    Some((bmp, key))
}

/// Drops the crop kept for `hwnd` (call when that window is destroyed, on its own thread).
pub(crate) fn forget(hwnd: HWND) {
    let _ = CROPS.try_with(|c| { if let Ok(mut c) = c.try_borrow_mut() { c.remove(&(hwnd.0 as isize)); } });
}

/// Paints the wallpaper as an opaque backdrop, only for test screenshots (MACBAR_DEMO with
/// MACBAR_WIDGETS, where the widget sits above other windows).
pub fn paint_test_backdrop(ui: &Ui, w: f32, h: f32) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| sys::demo() && std::env::var_os("MACBAR_WIDGETS").is_some()) { return; }
    if let Some((b, _)) = under(ui) {
        unsafe { ui.rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_mode_and_colour() {
        assert_eq!(fit_of("10", "0"), Fit::Fill);
        assert_eq!(fit_of("6", "0"), Fit::Fit);
        assert_eq!(fit_of("2", "0"), Fit::Stretch);
        assert_eq!(fit_of("0", "0"), Fit::Center);
        assert_eq!(fit_of("0", "1"), Fit::Tile);
        assert_eq!(fit_of("22", "0"), Fit::Span);
        assert_eq!(fit_of("", ""), Fit::Fill);
        assert_eq!(color_of("10 20 30"), [10, 20, 30]);
        assert_eq!(color_of("basura"), [0, 0, 0]);
    }

    #[test]
    fn wallpaper_placement() {
        // 2:1 image on 16:9 with Fill: scaled by height, cropped at the sides
        let (sx, sy, ox, oy) = placement(2000, 1000, Fit::Fill, (0, 0, 1920, 1080));
        assert!((sx - 1.08).abs() < 1e-4 && (sy - 1.08).abs() < 1e-4);
        assert!(ox < 0.0 && oy.abs() < 1e-3);
        // Fit: scaled by width, bands above and below
        let (s, _, ox, oy) = placement(2000, 1000, Fit::Fit, (0, 0, 1920, 1080));
        assert!((s - 0.96).abs() < 1e-4 && ox.abs() < 1e-3 && oy > 0.0);
        // Second monitor on the right: origin follows the monitor
        let (_, _, ox, _) = placement(1920, 1080, Fit::Fill, (1920, 0, 1920, 1080));
        assert!((ox - 1920.0).abs() < 1e-3);
    }

    #[test]
    fn wallpaper_crop() {
        // 2×2 image (red, green / blue, white) centred in 10×10 on a grey background
        let px = vec![0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255, 255, 255, 255, 255];
        let img = Img { w: 2, h: 2, px };
        let out = crop(Some(&img), Fit::Center, [9, 9, 9], (0, 0, 10, 10), (0, 0, 10, 10));
        assert_eq!(out.len(), 400);
        // Corner: background colour; pixel (4,4): pure red (image top-left)
        assert_eq!(&out[0..4], &[9, 9, 9, 255]);
        let o = (4 * 10 + 4) * 4;
        assert_eq!(&out[o..o + 4], &[0, 0, 255, 255]);
        // Tile: repeats
        let t = crop(Some(&img), Fit::Tile, [0, 0, 0], (0, 0, 10, 10), (2, 2, 2, 2));
        assert_eq!(&t[0..4], &[0, 0, 255, 255]);
        // No image: all background colour (BGRA)
        let c = crop(None, Fit::Fill, [10, 20, 30], (0, 0, 4, 4), (0, 0, 2, 2));
        assert_eq!(&c[0..4], &[30, 20, 10, 255]);
    }
}
