//! Render fuera de pantalla de los menús propios, para revisarlos sin ratón ni ventanas:
//! `MACBAR_MENUSHOT=<carpeta>` (con `MACBAR_DEMO=1`) pinta los menús de muestra (sistema, app, menú de la
//! barra con su submenú abierto, Dock de una app con ventanas y marca, widget y bandeja de la isla), cada
//! uno con una fila bajo el ratón, en tema oscuro y claro, a escala 1x y 1,5x, sobre su trozo real de
//! fondo de pantalla desenfocado (el vidrio que pone Windows detrás), y guarda
//! `<carpeta>\<menú>_<tema>_<escala>.png` y la hoja de contactos `<carpeta>\hoja_menus.png`.
//!
//! No crea ventanas ni toca la configuración: es un proceso aparte del Glassbar que esté abierto.

use super::*;
use crate::desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
use windows::core::Interface;

/// Fondo de pantalla alrededor del menú (DIP), para ver su borde y su sombra.
const M: f32 = 26.0;
/// Radio de las esquinas de la ventana (Windows 11) y desenfoque del vidrio (desviación típica, DIP).
const RADIUS: f32 = 8.0;
const BLUR: f32 = 16.0;
/// Alto máximo de la hoja de contactos (px).
const SHEET_MAX_H: f32 = 5000.0;

/// Un menú de muestra: sus filas, la fila bajo el ratón y, si se abre un submenú, la fila que lo abre y
/// la que se resalta dentro.
struct Case { name: &'static str, rows: Vec<Row>, sel: Option<String>, sub: Option<(String, Option<String>)> }

/// Texto de una fila tal como sale en el menú (sin atajo ni marca).
fn lbl(s: &str) -> String { parse(s).0 }

fn find(rows: &[Row], label: &str) -> Option<usize> { rows.iter().position(|r| r.text() == label) }

fn cases() -> Vec<Case> {
    use crate::i18n::{t, tf};
    let mut acts = Vec::new();
    let mut v = Vec::new();
    v.push(Case { name: "sistema", rows: menus::rows(menus::system_menu().items, &mut acts), sel: Some(lbl(t("Configuración…\tWin+I"))), sub: None });
    let ctx = menus::Ctx { pid: 0, app: "Firefox".into(), exe: Some(r"C:\Program Files\Mozilla Firefox\firefox.exe".into()), desktop: false, win: 0 };
    v.push(Case { name: "app", rows: menus::rows(menus::app_menu(&ctx).items, &mut acts), sel: Some(tf("Ocultar {}", &[&"Firefox"])), sub: None });
    let bar = menus::rows(menus::bar_menu_for(true).items, &mut acts);
    let profiles = bar.iter().find_map(|r| match r { Row::Sub { kids, .. } => Some(kids.clone()), _ => None }).unwrap_or_default();
    let inner = normalize(profiles).iter().find(|r| r.selectable()).map(|r| r.text().to_string());
    v.push(Case { name: "barra_submenu", rows: bar, sel: None, sub: Some((lbl(t("Perfiles de widgets")), inner)) });
    // El Dock con una app de tres ventanas (la activa, marcada)
    let wins = ["Bandeja de entrada — Correo", "Glassbar · Notas de la versión", "Descargas"];
    let mut items: Vec<(String, bool, bool, Option<()>)> = vec![("Firefox".into(), false, false, None), (String::new(), false, false, None)];
    for (i, w) in wins.iter().enumerate() { items.push((w.to_string(), i == 1, true, Some(()))); }
    items.push((String::new(), false, false, None));
    items.push((t("Abrir nueva ventana").into(), false, true, Some(())));
    items.push((t("Desanclar del Dock").into(), false, true, Some(())));
    items.push((String::new(), false, false, None));
    items.push((tf("Cerrar {} ventanas", &[&wins.len()]), false, true, Some(())));
    v.push(Case { name: "dock", rows: crate::dock::menu_rows(&items), sel: Some(wins[0].into()), sub: None });
    // Un widget (el del tiempo), con su tamaño, su fijación y sus diseños
    let sizes: Vec<String> = vec![format!("      {}", t("Pequeño")), format!("✓  {}", t("Mediano")), format!("      {}", t("Grande"))];
    let profs: Vec<String> = vec![String::new(), t("Guardar disposición actual como perfil…").into()];
    let quitar = tf("Quitar «{}»", &[&t("Tiempo")]);
    let d1 = format!("✓  {}", tf("Diseño «{}»", &[&t("Clásico")]));
    let d2 = format!("      {}", tf("Diseño «{}»", &[&t("Mínimo")]));
    let add = tf("Añadir «{}»", &[&t("Bolsa")]);
    let pin = format!("✓  {}", t("Fijar en su sitio"));
    let tree: Vec<(&str, &[String])> = vec![
        (quitar.as_str(), &[]), (t("Sin fondo (flotantes)"), &[]), ("", &[]), (t("Tamaño"), &sizes[..]), (t("Ordenar widgets"), &[]),
        (pin.as_str(), &[]), (t("Perfiles de widgets"), &profs[..]), ("", &[]), (d1.as_str(), &[]), (d2.as_str(), &[]), ("", &[]), (add.as_str(), &[]),
    ];
    v.push(Case { name: "widget", rows: crate::desk::tree_rows(&tree), sel: Some(lbl(t("Ordenar widgets"))), sub: None });
    v.push(Case { name: "bandeja", rows: crate::card::item_rows(r"C:\Users\alex\Pictures\captura.png", true), sel: Some(lbl(t("Mostrar en la carpeta"))), sub: None });
    v
}

/// Una captura: nombre, tema, escala y sus píxeles.
pub(crate) struct Shot { pub label: String, pub w: u32, pub h: u32, pub px: Vec<u8> }

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    let log = |s: &str| { let _ = std::fs::write(format!("{dir}\\menushot.txt"), format!("{s}\n")); };
    let Some((dc, _dev)) = device() else { log("sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = match dc.cast() { Ok(r) => r, Err(_) => { log("sin lienzo"); return 2 } };
    let Some(res) = Res::new() else { log("sin DirectWrite"); return 2 };
    let mon = primary_monitor();
    let mut done = Vec::new();
    let mut shots = Vec::new();
    for case in cases() {
        for light in [false, true] {
            popup::set_shot_light(Some(light));
            for s in [1.0f32, 1.5] {
                let tema = if light { "claro" } else { "oscuro" };
                let esc = if s == 1.0 { "1x" } else { "1.5x" };
                let file = format!("{dir}\\{}_{tema}_{esc}.png", case.name);
                let shot = render(&dc, &rt, &res, &case, light, s, mon);
                let ok = shot.as_ref().is_some_and(|(w, h, px)| save_png(&file, *w, *h, px).is_some());
                done.push(format!("{file} {}", if ok { "ok" } else { "FALLO" }));
                if let Some((w, h, px)) = shot { shots.push(Shot { label: format!("{} · {tema} · {esc}", case.name), w, h, px }); }
            }
        }
    }
    popup::set_shot_light(None);
    let hoja = format!("{dir}\\hoja_menus.png");
    let ok = sheet(&dc, &rt, &res.dw, &shots, 4, &hoja).is_some();
    done.push(format!("{hoja} {}", if ok { "ok" } else { "FALLO" }));
    log(&done.join("\n"));
    0
}

/// Un nivel colocado en el lienzo (DIP): sitio, filas, medidas, fila resaltada y fila con submenú abierto.
struct Win { at: (f32, f32), rows: Vec<Row>, m: Metrics, sel: Option<usize>, open_row: Option<usize> }

/// Pinta un menú de muestra (y su submenú) encima del fondo de pantalla y devuelve sus píxeles.
fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &Res, case: &Case, light: bool, s: f32, mon: fondo::R) -> Option<(u32, u32, Vec<u8>)> {
    let rows = normalize(case.rows.clone());
    let m = res.measure(&rows);
    let sel = case.sel.as_deref().and_then(|l| find(&rows, l));
    let mut wins = vec![Win { at: (M, M), rows, m, sel, open_row: None }];
    if let Some((sl, inner)) = &case.sub {
        let r = find(&wins[0].rows, sl)?;
        let Row::Sub { kids, .. } = wins[0].rows[r].clone() else { return None };
        let km = res.measure(&kids);
        let at = (M + wins[0].m.w - SUB_OVERLAP, M + wins[0].m.tops[r] - PAD_Y);
        let ksel = inner.as_deref().and_then(|l| find(&kids, l));
        wins[0].open_row = Some(r);
        wins.push(Win { at, rows: kids, m: km, sel: ksel, open_row: None });
    }
    let cw = wins.iter().map(|w| w.at.0 + w.m.w).fold(0.0, f32::max) + M;
    let ch = wins.iter().map(|w| w.at.1 + w.m.h).fold(0.0, f32::max) + M;
    let (wpx, hpx) = ((cw * s).round() as u32, (ch * s).round() as u32);
    // Bajo la barra, hacia la izquierda del monitor (donde salen los menús de la barra)
    let x = mon.0 + (300.0 * s) as i32;
    let y = mon.1 + ((40.0 - M) * s) as i32;
    fondo::set_shot_window(Some(((x, y, wpx as i32, hpx as i32), mon)));
    let out = (|| unsafe {
        let target = bitmap(dc, wpx, hpx, 96.0 * s, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * s, 96.0 * s);
        // Cada nivel se pinta aparte (con su origen y su transparencia) y se pega encima de su vidrio
        let mut layers = Vec::new();
        for w in &wins {
            let layer = rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w.m.w, height: w.m.h }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
            layer.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let lrt: &ID2D1RenderTarget = &layer;
            let glow: Vec<f32> = (0..w.rows.len()).map(|i| if w.sel == Some(i) { 1.0 } else { 0.0 }).collect();
            let cache = RefCell::new(Caches::default());
            lrt.BeginDraw();
            lrt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            draw(lrt, s, res, &cache, &Look { rows: &w.rows, m: &w.m, glow: &glow, open_row: w.open_row, light, scale: 1.0, pivot: (0.0, 0.0) });
            lrt.EndDraw(None, None).ok()?;
            layers.push(layer.GetBitmap().ok()?);
        }
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        let wall = fondo::under_rt(rt, s, None).map(|w| w.0);
        if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, cw, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
        let fac: ID2D1Factory = rt.GetFactory().ok()?;
        for (w, bmp) in wins.iter().zip(&layers) {
            let r = rect(w.at.0, w.at.1, w.at.0 + w.m.w, w.at.1 + w.m.h);
            // Sombra de ventana emergente: difusa y algo más abajo que arriba
            for i in 0..12 {
                let g = 1.0 + i as f32 * 1.0;
                let a = 0.055 * (1.0 - i as f32 / 12.0);
                let q = rect(r.left - g, r.top - g + 2.5, r.right + g, r.bottom + g + 2.5);
                let sb = rt.CreateSolidColorBrush(&rgba(0.0, 0.0, 0.0, a), None).ok()?;
                rt.FillRoundedRectangle(&rrect(q, RADIUS + g), &sb);
            }
            // Vidrio: lo de detrás desenfocado, recortado a la forma de la ventana
            let geo = fac.CreateRoundedRectangleGeometry(&rrect(r, RADIUS)).ok()?;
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
            if let Some(b) = &wall {
                let blur = dc.CreateEffect(&CLSID_D2D1GaussianBlur).ok()?;
                blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &BLUR.to_le_bytes()).ok()?;
                blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes()).ok()?;
                blur.SetInput(0, b, true);
                let img = blur.GetOutput().ok()?;
                dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            }
            // Velo del desenfoque de Windows (`popup::set_glass`, en AABBGGRR)
            let veil = if light { rgba(0xF4 as f32 / 255.0, 0xF4 as f32 / 255.0, 0xF4 as f32 / 255.0, 0x30 as f32 / 255.0) } else { rgba(0x28 as f32 / 255.0, 0x28 as f32 / 255.0, 0x28 as f32 / 255.0, 0x10 as f32 / 255.0) };
            let vb = rt.CreateSolidColorBrush(&veil, None).ok()?;
            rt.FillRectangle(&r, &vb);
            rt.DrawBitmap(bmp, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            rt.PopLayer();
        }
        rt.EndDraw(None, None).ok()?;
        dc.SetTarget(None);
        let px = read_back(dc, &target, wpx, hpx)?;
        Some((wpx, hpx, px))
    })();
    fondo::set_shot_window(None);
    out
}

/// Hoja de contactos: `per_row` capturas por fila (un menú por fila: oscuro y claro, a 1x y 1,5x), con su
/// rótulo encima y a tamaño real (reducida si pasaría de `SHEET_MAX_H`).
pub(crate) fn sheet(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, shots: &[Shot], per_row: usize, path: &str) -> Option<()> {
    const GAP: f32 = 24.0;
    const LBL: f32 = 28.0;
    let rows: Vec<&[Shot]> = shots.chunks(per_row).collect();
    let row_w = |r: &[Shot]| r.iter().map(|s| s.w as f32 + GAP).sum::<f32>() + GAP;
    let row_h = |r: &[Shot]| r.iter().map(|s| s.h as f32).fold(0.0, f32::max) + LBL + GAP;
    let (tw, th) = (rows.iter().map(|r| row_w(r)).fold(0.0, f32::max), rows.iter().map(|r| row_h(r)).sum::<f32>() + GAP);
    let k = (SHEET_MAX_H / th).min(1.0);
    let (pw, ph) = ((tw * k).ceil() as u32, (th * k).ceil() as u32);
    let target = bitmap(dc, pw, ph, 96.0, D2D1_BITMAP_OPTIONS_TARGET)?;
    let fmt = make_format(dw, FONT, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
        rt.Clear(Some(&rgba(0.11, 0.11, 0.12, 1.0)));
        let white = rt.CreateSolidColorBrush(&rgba(0.92, 0.92, 0.94, 1.0), None).ok()?;
        let mut y = GAP;
        for r in &rows {
            let mut x = GAP;
            for sh in r.iter() {
                let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
                if let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: sh.w, height: sh.h }, Some(sh.px.as_ptr() as _), sh.w * 4, &props) {
                    rt.DrawText(&wide(&sh.label), &fmt, &rect(x, y, x + 900.0, y + LBL), &white, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    rt.DrawBitmap(&b, Some(&rect(x, y + LBL, x + sh.w as f32, y + LBL + sh.h as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                x += sh.w as f32 + GAP;
            }
            y += row_h(r);
        }
        rt.SetTransform(&popup::IDENTITY);
        rt.EndDraw(None, None).ok()?;
        dc.SetTarget(None);
        let px = read_back(dc, &target, pw, ph)?;
        save_png(path, pw, ph, &px)
    }
}
