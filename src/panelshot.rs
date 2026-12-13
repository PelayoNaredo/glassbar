//! Render fuera de pantalla de los paneles de la barra (calendario, tiempo, Wi-Fi, Bluetooth y buscador)
//! y del centro de control, para revisarlos sin ventanas ni ratón. `MACBAR_PANELSHOT=<carpeta>` (con
//! `MACBAR_DEMO=1`) pinta cada uno arriba a la derecha del monitor principal, bajo la barra, encima de su
//! trozo real de fondo de pantalla desenfocado (el vidrio que pone Windows detrás de la ventana), en tema
//! oscuro y claro, y guarda `<carpeta>\<panel>_<tema>.png`.
//!
//! - `MACBAR_PANELSHOT_IDIOMA=en`: en inglés.
//! - `MACBAR_PANELSHOT_BUSCAR=<texto>`: lo que se escribe en el buscador (de serie, «vis»).
//!
//! No crea ventanas ni toca la configuración: es un proceso aparte del Glassbar que esté abierto.

use super::*;
use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
use windows::core::Interface;

/// Escala del monitor (150 %, la del monitor de referencia).
const S: f32 = 1.5;
/// Fondo de pantalla alrededor del panel (DIP), para ver su borde y su sombra.
const M: f32 = 24.0;
// El radio de las esquinas de la ventana (las redondeadas de Windows 11) y el desenfoque de su vidrio
// (desviación típica, DIP) son los del cristal elegido (`cristal`: 8 y 16 de serie).

fn log(dir: &str, s: &str) { let _ = std::fs::write(format!("{dir}\\panelshot.txt"), format!("{s}\n")); }
/// El diagnóstico, tal como se copiaría (para revisarlo sin abrir Configuración)
fn diag(dir: &str) { let _ = std::fs::write(format!("{dir}\\diagnostico.txt"), crate::diagnostico::texto()); }

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    i18n::force_codigo(&std::env::var("MACBAR_PANELSHOT_IDIOMA").unwrap_or_default());
    let query = std::env::var("MACBAR_PANELSHOT_BUSCAR").unwrap_or_else(|_| "vis".into());
    let Some((dc, _dev)) = device() else { log(dir, "sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
    let f = popup::panel_fonts(&dw);
    let mon = primary_monitor();
    // El tiempo de la ubicación de demostración (Madrid), como lo trae el hilo del tiempo
    if let Some(w) = crate::fetch_weather(40.42, -3.70) { *crate::WEATHER.lock().unwrap() = Some(w); }
    let mut done = Vec::new();
    for light in [false, true] {
        popup::set_shot_light(Some(light));
        let tema = if light { "claro" } else { "oscuro" };
        for (name, kind) in [("calendario", popup::Kind::Calendar), ("tiempo", popup::Kind::Weather), ("wifi", popup::Kind::Wifi), ("bluetooth", popup::Kind::Bluetooth), ("buscador", popup::Kind::Search)] {
            let mut c = popup::shot_content(kind);
            c.shown();
            if kind == popup::Kind::Search { for ch in query.chars() { c.chr(ch); } }
            // Deja llegar los datos de sus hilos (redes, dispositivos, resultados) y acabar la entrada
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(2600) { c.data(); c.tick(); std::thread::sleep(Duration::from_millis(80)); }
            c.data();
            let (pw, ph) = c.size();
            let cache = RefCell::new(Caches::default());
            let file = format!("{dir}\\{name}_{tema}.png");
            let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
        }
        // Configuración: secciones nuevas o con estado (con `MACBAR_PANELSHOT_ACTUALIZACION=<versión>`,
        // «Acerca de» enseña esa versión disponible; si no, «Tienes la última versión»)
        crate::actualizar::fingir(std::env::var("MACBAR_PANELSHOT_ACTUALIZACION").ok().as_deref());
        crate::pantallas::fingir_dos();
        diag(&dir);
        for (name, sec) in settings::SHOT_SECS {
            let mut c = popup::shot_content(popup::Kind::Settings);
            c.shown();
            settings::shot_section(sec);
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(900) { c.data(); c.tick(); std::thread::sleep(Duration::from_millis(80)); }
            let (pw, ph) = c.size();
            let cache = RefCell::new(Caches::default());
            let file = format!("{dir}\\configuracion_{name}_{tema}.png");
            // Dos pasadas: la primera mide y coloca, la segunda pinta ya quieto
            let _ = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            std::thread::sleep(Duration::from_millis(400));
            let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| popup::shot_paint(prt, &dw, &cache, &f, c.as_mut(), S));
            done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
        }
        let (pw, ph) = ccenter::shot_prepare();
        let file = format!("{dir}\\centro_{tema}.png");
        let ok = render(&dc, &rt, mon, pw, ph, light, &file, |prt| ccenter::shot_draw(prt, S));
        done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
    }
    popup::set_shot_light(None);
    done.push(format!("logos {}", if logos(&dc, &rt, dir) { "ok" } else { "FALLO" }));
    log(dir, &done.join("\n"));
    0
}

/// Pinta un panel de `pw`×`ph` DIP con `body` (que dibuja el panel entero desde (0, 0)) sobre el fondo de
/// pantalla de su sitio, con el vidrio desenfocado y la sombra de la ventana, y lo guarda en `file`.
#[allow(clippy::too_many_arguments)]
fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, mon: fondo::R, pw: f32, ph: f32, light: bool, file: &str, mut body: impl FnMut(&ID2D1RenderTarget)) -> bool {
    let (cw, ch) = (pw + 2.0 * M, ph + 2.0 * M);
    let (wpx, hpx) = ((cw * S).round() as u32, (ch * S).round() as u32);
    let cr = crate::cristal::actual();
    let (radius, blur_sd) = (cr.radio_panel(), cr.desenfoque().1);
    // Arriba a la derecha del monitor, a 8 DIP del borde y bajo la barra (40 DIP + 6 de aire)
    let x = mon.0 + mon.2 - ((8.0 + pw + M) * S).round() as i32;
    let y = mon.1 + ((46.0 - M) * S).round() as i32;
    fondo::set_shot_window(Some(((x, y, wpx as i32, hpx as i32), mon)));
    let res = (|| unsafe {
        let target = bitmap(dc, wpx, hpx, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        // El panel se pinta aparte (con su propio origen y transparencia) y se pega encima del vidrio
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
        let wall = fondo::under_rt(rt, S, None).map(|w| w.0);
        if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, cw, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        // Sombra de la ventana emergente: difusa, algo más abajo que arriba
        for i in 0..14 {
            let g = 1.0 + i as f32 * 1.1;
            let a = 0.05 * (1.0 - i as f32 / 14.0);
            let r = rect(M - g, M - g + 3.0, M + pw + g, M + ph + g + 3.0);
            let sb = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, a), None).ok()?;
            rt.FillRoundedRectangle(&rrect(r, radius + g), &sb);
        }
        // Vidrio: el fondo de detrás desenfocado, recortado a la forma de la ventana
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
        rt.PushLayer(&lp, None);
        if let Some(b) = wall.as_ref().filter(|_| blur_sd > 0.0) {
            let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &blur_sd.to_le_bytes()).ok()?;
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes()).ok()?;
            blur.SetInput(0, b, true);
            let img = blur.GetOutput().ok()?;
            dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        }
        // Velo del desenfoque de Windows (`set_glass`: 0x10282828 oscuro, 0x30F4F4F4 claro, en AABBGGRR,
        // con su opacidad por el tinte del cristal)
        let v = popup::glass_veil(light, cr.tinte());
        let ch8 = |s: u32| ((v >> s) & 0xFF) as f32 / 255.0;
        let veil = rgba(ch8(0), ch8(8), ch8(16), ch8(24));
        let vb = rt.CreateSolidColorBrush(&veil, None).ok()?;
        rt.FillRectangle(&rect(M, M, M + pw, M + ph), &vb);
        rt.DrawBitmap(&panel, Some(&rect(M, M, M + pw, M + ph)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        rt.PopLayer();
        if let Err(e) = rt.EndDraw(None, None) { let _ = std::fs::write(format!("{file}.err.txt"), format!("EndDraw: {e:?}")); return None; }
        dc.SetTarget(None);
        let px = read_back(dc, &target, wpx, hpx)?;
        save_png(file, wpx, hpx, &px)
    })();
    fondo::set_shot_window(None);
    res.is_some()
}

/// Los logotipos de los asistentes (`logos.png`): en grande y al tamaño de la barra, sobre oscuro.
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
        for (n, ia) in asistentes::Ia::ALL.into_iter().enumerate() {
            let x0 = n as f32 * 120.0;
            for (size, cy) in [(80.0f32, 55.0f32), (15.5, 130.0)] {
                let k = size / 125.0;
                rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x0 + 60.0 - 63.5 * k, M32: cy - 62.5 * k });
                if ia == asistentes::Ia::Claude {
                    if let Some(g) = claude_geometry(&fac) { rt.FillGeometry(&g, &white, None); }
                } else {
                    draw_logo(rt, &asistentes::logo(&fac, ia), &white);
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
