//! `MACBAR_PANELSHOT=<dir>` (with `MACBAR_DEMO=1`): renders bar panels, Settings and Control Center offscreen
//! over the blurred wallpaper, dark and light, to `<dir>\<panel>_<theme>.png`. Separate process; no windows.

use super::*;
use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
use windows::core::Interface;

/// Monitor scale (150 %, the reference monitor).
const S: f32 = 1.5;
/// Wallpaper margin around the panel (DIP), to show its border and shadow.
const M: f32 = 24.0;
// Corner radius and glass blur (std dev, DIP) come from the chosen `cristal` (8 and 16 by default).

fn log(dir: &str, s: &str) { let _ = std::fs::write(format!("{dir}\\panelshot.txt"), format!("{s}\n")); }
/// The diagnostics text, as it would be copied.
fn diag(dir: &str) { let _ = std::fs::write(format!("{dir}\\diagnostico.txt"), crate::diagnostics::text()); }

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    i18n::force_code(&std::env::var("MACBAR_PANELSHOT_IDIOMA").unwrap_or_default());
    let query = std::env::var("MACBAR_PANELSHOT_BUSCAR").unwrap_or_else(|_| "vis".into());
    let Some((dc, _dev)) = device() else { log(dir, "sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
    let f = popup::panel_fonts(&dw);
    let mon = primary_monitor();
    // Weather for the demo location (Madrid), as the weather thread would fetch it
    if let Some(w) = crate::fetch_weather(40.42, -3.70) { *crate::WEATHER.lock().unwrap() = Some(w); }
    let mut done = Vec::new();
    for light in [false, true] {
        popup::set_shot_light(Some(light));
        let theme = if light { "claro" } else { "oscuro" };
        for (name, kind) in [("calendario", popup::Kind::Calendar), ("tiempo", popup::Kind::Weather), ("wifi", popup::Kind::Wifi), ("bluetooth", popup::Kind::Bluetooth), ("buscador", popup::Kind::Search), ("inicio", popup::Kind::Start)] {
            if kind == popup::Kind::Start { crate::start::shot_load(); }
            let mut c = popup::shot_content(kind);
            c.shown();
            if kind == popup::Kind::Search { for ch in query.chars() { c.chr(ch); } }
            // Let worker threads deliver data (networks, devices, results) and the intro animation finish
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(2600) { c.data(); c.tick(); std::thread::sleep(Duration::from_millis(80)); }
            c.data();
            let (pw, ph) = c.size();
            let cache = RefCell::new(Caches::default());
            let file = format!("{dir}\\{name}_{theme}.png");
            let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
        }
        // Settings sections. `MACBAR_PANELSHOT_ACTUALIZACION=<version>` fakes an available update in About.
        crate::updater::fake(std::env::var("MACBAR_PANELSHOT_ACTUALIZACION").ok().as_deref());
        crate::displays::fake_two();
        diag(&dir);
        for (name, sec) in settings::SHOT_SECS {
            let mut c = popup::shot_content(popup::Kind::Settings);
            c.shown();
            settings::shot_section(sec);
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(900) { c.data(); c.tick(); std::thread::sleep(Duration::from_millis(80)); }
            let (pw, ph) = c.size();
            let cache = RefCell::new(Caches::default());
            let file = format!("{dir}\\configuracion_{name}_{theme}.png");
            // Two passes: the first lays out, the second paints the settled result
            let _ = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            std::thread::sleep(Duration::from_millis(400));
            let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
        }
        // Settings search with results
        {
            let mut c = popup::shot_content(popup::Kind::Settings);
            c.shown();
            for ch in "reloj".chars() { c.chr(ch); }
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(900) { c.tick(); std::thread::sleep(Duration::from_millis(80)); }
            let (pw, ph) = c.size();
            let cache = RefCell::new(Caches::default());
            let file = format!("{dir}\\configuracion_busqueda_{theme}.png");
            let _ = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
        }
        let (pw, ph) = ccenter::shot_prepare();
        let file = format!("{dir}\\centro_{theme}.png");
        let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| ccenter::shot_draw(prt, S));
        done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
    }
    popup::set_shot_light(None);
    done.push(format!("logos {}", if logos(&dc, &rt, dir) { "ok" } else { "FALLO" }));
    log(dir, &done.join("\n"));
    0
}

/// Paints a `pw`×`ph` DIP panel via `body` over its wallpaper spot with blurred glass and window shadow,
/// and saves it to `file`.
#[allow(clippy::too_many_arguments)]
fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, mon: wallpaper::R, pw: f32, ph: f32, light: bool, file: &str, mut body: impl FnMut(&ID2D1RenderTarget)) -> bool {
    let (cw, ch) = (pw + 2.0 * M, ph + 2.0 * M);
    let (wpx, hpx) = ((cw * S).round() as u32, (ch * S).round() as u32);
    let cr = crate::glass_theme::current();
    let (radius, blur_sd) = (cr.panel_radius(), cr.blur().1);
    // Top right of the monitor, 8 DIP from the edge, below the bar (40 DIP + 6 gap)
    let x = mon.0 + mon.2 - ((8.0 + pw + M) * S).round() as i32;
    let y = mon.1 + ((46.0 - M) * S).round() as i32;
    wallpaper::set_shot_window(Some(((x, y, wpx as i32, hpx as i32), mon)));
    let res = (|| unsafe {
        let target = bitmap(dc, wpx, hpx, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        // Panel is painted to its own layer (own origin and alpha) and composited over the glass
        let layer = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: pw, height: ph }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
        layer.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let lrt: &ID2D1RenderTarget = &layer;
        lrt.BeginDraw();
        lrt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        body(lrt);
        lrt.SetTransform(&popup::IDENTITY);
        if let Err(e) = lrt.EndDraw(None, None) { let _ = std::fs::write(format!("{file}.err.txt"), format!("EndDraw del panel: {e:?}")); return None; }
        let panel = layer.GetBitmap().ok()?;

        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        let wall = wallpaper::under_rt(rt, S, None).map(|w| w.0);
        if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, cw, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        // Popup shadow: soft, offset slightly down
        for i in 0..14 {
            let g = 1.0 + i as f32 * 1.1;
            let a = 0.05 * (1.0 - i as f32 / 14.0);
            let r = rect(M - g, M - g + 3.0, M + pw + g, M + ph + g + 3.0);
            let sb = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, a), None).ok()?;
            rt.FillRoundedRectangle(&rrect(r, radius + g), &sb);
        }
        // Glass: blurred wallpaper clipped to the window shape
        let fac: ID2D1Factory = rt.GetFactory().ok()?;
        let geo = fac.CreateRoundedRectangleGeometry(&rrect(rect(M, M, M + pw, M + ph), radius)).ok()?;
        let lp = D2D1_LAYER_PARAMETERS {
            contentBounds: rect(-1e6, -1e6, 1e6, 1e6),
            geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().ok()?)),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: popup::IDENTITY,
            opacity: 1.0,
            opacityBrush: std::mem::ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        crate::popup::push_layer(&rt, &lp);
        if let Some(b) = wall.as_ref().filter(|_| blur_sd > 0.0) {
            let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &blur_sd.to_le_bytes()).ok()?;
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes()).ok()?;
            blur.SetInput(0, b, true);
            let img = blur.GetOutput().ok()?;
            dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        }
        // Windows acrylic veil (`set_glass`: 0x10282828 dark, 0x30F4F4F4 light, AABBGGRR),
        // opacity scaled by the glass tint
        let v = popup::glass_veil(light, cr.tint());
        let ch8 = |s: u32| ((v >> s) & 0xFF) as f32 / 255.0;
        let veil = rgba(ch8(0), ch8(8), ch8(16), ch8(24));
        let vb = rt.CreateSolidColorBrush(&veil, None).ok()?;
        rt.FillRectangle(&rect(M, M, M + pw, M + ph), &vb);
        rt.DrawBitmap(&panel, Some(&rect(M, M, M + pw, M + ph)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        crate::popup::pop_layer(&rt);
        if let Err(e) = rt.EndDraw(None, None) { let _ = std::fs::write(format!("{file}.err.txt"), format!("EndDraw: {e:?}")); return None; }
        dc.SetTarget(None);
        let px = read_back(dc, &target, wpx, hpx)?;
        save_png(file, wpx, hpx, &px)
    })();
    wallpaper::set_shot_window(None);
    res.is_some()
}

/// Assistant logos (`logos.png`): large and at bar size, on dark.
fn logos(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dir: &str) -> bool {
    let (w, h) = (4.0 * 120.0, 160.0);
    let (wpx, hpx) = ((w * S) as u32, (h * S) as u32);
    let res = (|| unsafe {
        let target = bitmap(dc, wpx, hpx, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        rt.BeginDraw();
        rt.Clear(Some(&rgba(0.12, 0.13, 0.15, 1.0)));
        let fac: ID2D1Factory = rt.GetFactory().ok()?;
        let white: ID2D1Brush = rt.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 0.95), None).ok()?.cast().ok()?;
        for (n, ia) in assistants::Ia::ALL.into_iter().enumerate() {
            let x0 = n as f32 * 120.0;
            for (size, cy) in [(80.0f32, 55.0f32), (15.5, 130.0)] {
                let k = size / 125.0;
                rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x0 + 60.0 - 63.5 * k, M32: cy - 62.5 * k });
                if ia == assistants::Ia::Claude {
                    if let Some(g) = claude_geometry(&fac) { crate::canvas::fill_geometry(&rt, &g, &white); }
                } else {
                    draw_logo(rt, &assistants::logo(&fac, ia), &white);
                }
            }
        }
        rt.SetTransform(&popup::IDENTITY);
        rt.EndDraw(None, None).ok()?;
        dc.SetTarget(None);
        let px = read_back(dc, &target, wpx, hpx)?;
        save_png(&format!("{dir}\\logos.png"), wpx, hpx, &px)
    })();
    res.is_some()
}
