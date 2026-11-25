//! Render fuera de pantalla del Dock, para revisarlo sin ventanas (y sin tocar la barra de tareas ni el
//! escritorio de nadie). `MACBAR_DOCKSHOT=<carpeta>` (con `MACBAR_DEMO=1`) pinta la franja de abajo del
//! monitor principal con el Dock encima de su trozo real de fondo de pantalla, con apps de demostración
//! (las que trae Windows: nada personal), y guarda `<carpeta>\dock_<tema>_<estado>.png` y una hoja con
//! todas (`hoja_dock.png`). Estados: en reposo, con el ratón encima y la ampliación, con el ratón encima
//! sin ampliación, con una ventana detrás (cristal opaco), con fondo animado (sin imagen que doblar:
//! cristal transparente) y los tamaños pequeño y grande. `MACBAR_DOCKSHOT_IDIOMA=en`: en inglés.
//! Nunca lee ni escribe dock.ini y no crea ventanas.

use super::*;
use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
use windows::core::Interface;

/// Escala del monitor (150 %, la del monitor de referencia).
const S: f32 = 1.5;
/// Lienzo de cada captura (DIP): la franja de abajo de la pantalla.
const CW: f32 = 1240.0;
const CH: f32 = 230.0;

struct App { target: Option<Target>, name: &'static str, dot: Dot, badge: u32, run: bool, icon: Option<ID2D1Bitmap> }

#[derive(Clone, Copy, PartialEq)]
enum Back { Wall, Window, Animated }

struct Pass { file: String, light: bool, hover: Option<usize>, magnify: bool, back: Back, size: u8 }

fn log(dir: &str, s: &str) { let _ = std::fs::write(format!("{dir}\\dockshot.txt"), format!("{s}\n")); }

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    i18n::force(std::env::var("MACBAR_DOCKSHOT_IDIOMA").unwrap_or_default().eq_ignore_ascii_case("en"));
    let Some((dc, _dev)) = device() else { log(dir, "sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let mon = primary_monitor();
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let a = |s: &str| Some(Target::App(s.into()));
    let mut apps: Vec<App> = vec![
        App { target: Some(Target::Path(format!("{win}\\explorer.exe"))), name: "Explorador", dot: Dot::Open, badge: 0, run: false, icon: None },
        App { target: Some(Target::Path("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe".into())), name: "Microsoft Edge", dot: Dot::Front, badge: 0, run: false, icon: None },
        App { target: a(shell::TERMINAL_AUMID), name: "Terminal", dot: Dot::Open, badge: 0, run: false, icon: None },
        App { target: a("Microsoft.WindowsStore_8wekyb3d8bbwe!App"), name: "Microsoft Store", dot: Dot::None, badge: 3, run: false, icon: None },
        App { target: a("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"), name: "Bloc de notas", dot: Dot::None, badge: 0, run: false, icon: None },
        App { target: a("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), name: "Calculadora", dot: Dot::None, badge: 0, run: false, icon: None },
        App { target: a(shell::SETTINGS_AUMID), name: "Configuración", dot: Dot::None, badge: 0, run: false, icon: None },
        App { target: a("Microsoft.Paint_8wekyb3d8bbwe!App"), name: "Paint", dot: Dot::Open, badge: 0, run: true, icon: None },
        App { target: a("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), name: "Fotos", dot: Dot::Open, badge: 0, run: true, icon: None },
        App { target: None, name: "Papelera", dot: Dot::None, badge: 0, run: false, icon: None },
    ];
    apps.retain(|ap| ap.target.as_ref().is_none_or(shell::exists));
    // Iconos a la resolución con la que los pide el Dock (el grande con ampliación)
    let px = (model::SIZES[2] * (1.0 + MAG) * S).ceil() as u32;
    let mut missing = Vec::new();
    for ap in &mut apps {
        let src = ap.target.as_ref().map(|t| t.parsing()).unwrap_or_else(|| shell::TRASH.into());
        ap.icon = shell::icon(&src, px).and_then(|v| unsafe {
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            rt.CreateBitmap(D2D_SIZE_U { width: px, height: px }, Some(v.as_ptr() as _), px * 4, &bp).ok()
        });
        if ap.icon.is_none() { missing.push(ap.name); }
    }
    let hover_at = apps.iter().position(|a| a.name == "Terminal").unwrap_or(2);
    let mut passes = Vec::new();
    for (tema, light) in [("oscuro", false), ("claro", true)] {
        passes.push(Pass { file: format!("dock_{tema}_reposo"), light, hover: None, magnify: true, back: Back::Wall, size: 1 });
        passes.push(Pass { file: format!("dock_{tema}_ampliado"), light, hover: Some(hover_at), magnify: true, back: Back::Wall, size: 1 });
        passes.push(Pass { file: format!("dock_{tema}_nombre_sin_ampliacion"), light, hover: Some(1), magnify: false, back: Back::Wall, size: 1 });
        passes.push(Pass { file: format!("dock_{tema}_ventana_detras"), light, hover: None, magnify: true, back: Back::Window, size: 1 });
        passes.push(Pass { file: format!("dock_{tema}_fondo_animado"), light, hover: None, magnify: true, back: Back::Animated, size: 1 });
    }
    passes.push(Pass { file: "dock_oscuro_pequeno".into(), light: false, hover: None, magnify: true, back: Back::Wall, size: 0 });
    passes.push(Pass { file: "dock_oscuro_grande_ampliado".into(), light: false, hover: Some(hover_at), magnify: true, back: Back::Wall, size: 2 });

    let mut res = paint::Res::new();
    let mut shots: Vec<(String, u32, u32, Vec<u8>)> = Vec::new();
    let mut fails = Vec::new();
    for p in &passes {
        match render(&dc, &rt, &mut res, &apps, p, mon) {
            Some((w, h, px)) => {
                if save_png(&format!("{dir}\\{}.png", p.file), w, h, &px).is_none() { fails.push(p.file.clone()); }
                shots.push((p.file.clone(), w, h, px));
            }
            None => fails.push(p.file.clone()),
        }
    }
    sheet(&dc, &rt, &res, &shots, &format!("{dir}\\hoja_dock.png"));
    log(dir, &format!("{} capturas; fallos: {}; sin icono: {}", shots.len(), if fails.is_empty() { "ninguno".into() } else { fails.join(", ") }, if missing.is_empty() { "ninguno".into() } else { missing.join(", ") }));
    if fails.is_empty() { 0 } else { 1 }
}

fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &mut paint::Res, apps: &[App], p: &Pass, mon: fondo::R) -> Option<(u32, u32, Vec<u8>)> {
    let (pw, ph) = ((CW * S).round() as u32, (CH * S).round() as u32);
    // La franja de abajo, centrada en el monitor principal
    let win = (mon.0 + (mon.2 - pw as i32) / 2, mon.1 + mon.3 - ph as i32, pw as i32, ph as i32);
    fondo::set_shot_window(Some((win, mon)));
    let m = Metrics::of(model::SIZES[p.size as usize]);
    // Casillas: lo anclado, separador, lo abierto sin anclar, separador y la Papelera
    let mut cells: Vec<(Slot, Of)> = Vec::new();
    let pinned: Vec<usize> = (0..apps.len()).filter(|&i| apps[i].target.is_some() && !apps[i].run).collect();
    let run: Vec<usize> = (0..apps.len()).filter(|&i| apps[i].run).collect();
    let trash = apps.iter().position(|a| a.target.is_none());
    for &i in &pinned { cells.push((Slot::Icon(1.0), Of::Item(i))); }
    if !run.is_empty() { cells.push((Slot::Sep(1.0), Of::Sep)); for &i in &run { cells.push((Slot::Icon(1.0), Of::Item(i))); } }
    if let Some(t) = trash { cells.push((Slot::Sep(1.0), Of::Sep)); cells.push((Slot::Icon(1.0), Of::Item(t))); }
    // El ratón, sobre el centro del icono elegido
    let (_, rest_placed, base0) = place(&cells, &m, CW / 2.0, CH, 0.0, None, 0.0);
    let mouse = p.hover.and_then(|h| rest_placed.iter().find(|c| c.of == Of::Item(h))).map(|c| (c.left + c.width / 2.0, base0 - m.icon / 2.0));
    let amount = if p.magnify && mouse.is_some() { MAG } else { 0.0 };
    let (slab, placed, base) = place(&cells, &m, CW / 2.0, CH, 0.0, mouse.map(|m| m.0), amount);
    let mut tiles = Vec::new();
    let mut seps = Vec::new();
    let mut tip = None;
    for c in &placed {
        match c.of {
            Of::Sep => seps.push((c.left + c.width / 2.0, 1.0)),
            Of::Item(i) => {
                let ap = &apps[i];
                let size = m.icon * c.scale;
                let cx = c.left + c.width / 2.0;
                tiles.push(Tile { cx, bottom: base, size, icon: ap.icon.clone(), letter: ap.name.chars().next().unwrap_or('?'), dot: ap.dot, dot_x: cx, badge: ap.badge, alpha: 1.0, press: 0.0, lifted: false });
                if p.hover == Some(i) { tip = Some((i18n::t(ap.name).to_string(), cx, base - size - 9.0, 1.0)); }
            }
            Of::Gap => {}
        }
    }
    let sc = Scene { m, slab, seps, tiles, tip, light: p.light, covered: p.back == Back::Window, alpha: 1.0 };
    let target = bitmap(dc, pw, ph, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
    let p2 = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s: S };
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        let wall = fondo::under_rt(rt, S, None);
        match p.back {
            Back::Animated => {
                // Un fondo animado: Windows solo tiene una imagen negra, así que no hay nada que doblar
                rt.FillRectangle(&rect(0.0, 0.0, CW, CH), &p2.dgrad(0.0, 0.0, CW, CH, rgba(0.10, 0.18, 0.42, 1.0), rgba(0.55, 0.16, 0.35, 1.0)));
                for (x, y, r, a) in [(220.0, 160.0, 120.0, 0.35), (820.0, 60.0, 180.0, 0.25), (1050.0, 200.0, 90.0, 0.3)] {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r * 0.7 }, &p2.brush(rgba(1.0, 0.75, 0.45, a)));
                }
            }
            _ => { if let Some((b, _)) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, CW, CH)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); } }
        }
        if p.back == Back::Window {
            // Una ventana de app que baja hasta detrás del Dock
            let wr = rect(CW * 0.18, 10.0, CW * 0.78, CH - 20.0);
            let (bg, bar) = if p.light { (rgba(0.97, 0.97, 0.98, 1.0), rgba(0.92, 0.92, 0.94, 1.0)) } else { (rgba(0.13, 0.13, 0.14, 1.0), rgba(0.17, 0.17, 0.18, 1.0)) };
            rt.FillRoundedRectangle(&rrect(wr, 8.0), &p2.brush(bg));
            rt.FillRoundedRectangle(&rrect(rect(wr.left, wr.top, wr.right, wr.top + 34.0), 8.0), &p2.brush(bar));
            for k in 0..5 { let y = wr.top + 54.0 + k as f32 * 22.0; rt.FillRoundedRectangle(&rrect(rect(wr.left + 24.0, y, wr.left + 24.0 + 380.0 - k as f32 * 40.0, y + 9.0), 4.5), &p2.brush(if p.light { rgba(0.0, 0.0, 0.0, 0.10) } else { rgba(1.0, 1.0, 1.0, 0.10) })); }
        }
        let wall_for = if p.back == Back::Animated { None } else { wall.as_ref() };
        paint::draw(rt, S, res, &sc, wall_for, CW, CH);
        if rt.EndDraw(None, None).is_err() { fondo::set_shot_window(None); return None; }
        fondo::set_shot_window(None);
        dc.SetTarget(None);
    }
    let px = read_back(dc, &target, pw, ph)?;
    Some((pw, ph, px))
}

/// Todas las capturas en una hoja, una debajo de otra con su nombre.
fn sheet(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &paint::Res, shots: &[(String, u32, u32, Vec<u8>)], path: &str) {
    if shots.is_empty() { return; }
    let k = 0.5;
    let lbl = 26.0;
    let w = shots.iter().map(|s| (s.1 as f32 * k) as u32).max().unwrap_or(1) + 32;
    let h: u32 = shots.iter().map(|s| (s.2 as f32 * k) as u32 + lbl as u32 + 16).sum::<u32>() + 16;
    let Some(target) = bitmap(dc, w, h, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return };
    let fmt = make_format(&res.dw, FONT, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.11, 0.11, 0.12, 1.0)));
        let white = rt.CreateSolidColorBrush(&rgba(0.92, 0.92, 0.94, 1.0), None).ok();
        let mut y = 16.0f32;
        for (name, sw, shh, px) in shots {
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            if let Some(br) = &white { let t: Vec<u16> = name.encode_utf16().collect(); rt.DrawText(&t, &fmt, &rect(16.0, y, 1200.0, y + lbl), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            if let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: *sw, height: *shh }, Some(px.as_ptr() as _), sw * 4, &props) {
                rt.DrawBitmap(&b, Some(&rect(16.0, y + lbl, 16.0 + *sw as f32 * k, y + lbl + *shh as f32 * k)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            y += lbl + *shh as f32 * k + 16.0;
        }
        if rt.EndDraw(None, None).is_err() { return; }
        dc.SetTarget(None);
    }
    if let Some(px) = read_back(dc, &target, w, h) { let _ = save_png(path, w, h, &px); }
}
