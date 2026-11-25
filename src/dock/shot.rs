//! Render fuera de pantalla del Dock, para revisarlo sin ventanas (y sin tocar la barra de tareas ni el
//! escritorio de nadie). `MACBAR_DOCKSHOT=<carpeta>` (con `MACBAR_DEMO=1`) pinta la franja de abajo del
//! monitor principal con el Dock encima de su trozo real de fondo de pantalla, con apps de demostración
//! (las que trae Windows: nada personal), y guarda `<carpeta>\dock_<tema>_<estado>.png` y una hoja con
//! todas (`hoja_dock.png`). Estados: en reposo, con la ampliación en varias posiciones del ratón, el
//! nombre sin ampliación, pulsado, con una ventana detrás (cristal opaco), con fondo animado (sin imagen
//! que doblar: cristal transparente) y los tamaños pequeño y grande.
//!
//! Además, cada animación (con las mismas curvas y muelles que en pantalla, avanzadas a 60 fps): una
//! tira de fotogramas (`tira_<animación>.png`) y un GIF (`anim_<animación>.gif`): saltos al abrir y
//! pidiendo atención, la ampliación entrando y saliendo, el ratón barriendo el Dock, la ocultación
//! automática, un icono que llega y otro que se va, y el hueco al arrastrar.
//! `MACBAR_DOCKSHOT_IDIOMA=en`: en inglés. Nunca lee ni escribe dock.ini y no crea ventanas.

use super::*;
use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
use model::{Hops, Spring};
use windows::core::Interface;

/// Escala del monitor (150 %, la del monitor de referencia).
const S: f32 = 1.5;
/// Lienzo de cada captura (DIP): la franja de abajo de la pantalla.
const CW: f32 = 1240.0;
const CH: f32 = 230.0;
/// Fotogramas por segundo de la simulación de las animaciones.
const FPS: f32 = 60.0;

struct App { target: Option<Target>, name: &'static str, dot: Dot, badge: u32, run: bool, icon: Option<ID2D1Bitmap> }

#[derive(Clone, Copy, PartialEq)]
enum Back { Wall, Window, Animated }

/// Estado de un fotograma: ratón (x en DIP del lienzo), cuánta ampliación, saltos (elemento, altura en
/// lados de icono), deslizamiento visible (0..1, ya con su curva), apariciones, pulsado, nombre visible
/// y el hueco de un arrastre (elemento que se lleva, dónde se abre, dónde se cierra, lo abierto).
#[derive(Clone, Default)]
struct St {
    mouse: Option<f32>,
    amount: f32,
    hops: Vec<(usize, f32)>,
    shown: f32,
    appear: Vec<(usize, f32)>,
    press: Option<(usize, f32)>,
    tip: Option<(usize, f32)>,
    drag: Option<(usize, usize, usize, f32, f32)>,
}

struct Pass { file: String, light: bool, back: Back, size: u8, st: St }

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
    let find = |n: &str, d: usize| apps.iter().position(|a| a.name == n).unwrap_or(d.min(apps.len().saturating_sub(1)));
    let term = find("Terminal", 2);
    let first = 0;
    let trash = apps.len().saturating_sub(1);
    let notepad = find("Bloc de notas", 4);
    let store = find("Microsoft Store", 3);
    let photos = find("Fotos", apps.len().saturating_sub(2));
    // Centros de cada elemento en reposo (para poner el ratón encima) y el borde entre dos iconos
    let centers = rest_centers(&apps, 1);
    let cx_of = |i: usize| centers.iter().find(|c| c.0 == i).map(|c| c.1).unwrap_or(CW / 2.0);
    let between = (cx_of(store) + cx_of(notepad)) / 2.0;
    let full = St { shown: 1.0, ..Default::default() };
    let hover = |i: usize| St { mouse: Some(cx_of(i)), amount: MAG, tip: Some((i, 1.0)), ..full.clone() };
    let mut passes = Vec::new();
    for (tema, light) in [("oscuro", false), ("claro", true)] {
        let p = |file: &str, st: St| Pass { file: format!("dock_{tema}_{file}"), light, back: Back::Wall, size: 1, st };
        passes.push(p("reposo", full.clone()));
        passes.push(p("ampliado_primero", hover(first)));
        passes.push(p("ampliado_centro", hover(term)));
        passes.push(p("ampliado_entre_dos", St { mouse: Some(between), amount: MAG, ..full.clone() }));
        passes.push(p("ampliado_papelera", hover(trash)));
        passes.push(p("nombre_sin_ampliacion", St { mouse: Some(cx_of(1)), tip: Some((1, 1.0)), ..full.clone() }));
        passes.push(p("pulsado", St { mouse: Some(cx_of(term)), amount: MAG, press: Some((term, 1.0)), ..full.clone() }));
        passes.push(Pass { back: Back::Window, ..p("ventana_detras", full.clone()) });
        passes.push(Pass { back: Back::Animated, ..p("fondo_animado", full.clone()) });
    }
    passes.push(Pass { file: "dock_oscuro_pequeno".into(), light: false, back: Back::Wall, size: 0, st: full.clone() });
    let centers2 = rest_centers(&apps, 2);
    let term2 = centers2.iter().find(|c| c.0 == term).map(|c| c.1).unwrap_or(CW / 2.0);
    passes.push(Pass { file: "dock_oscuro_grande_ampliado".into(), light: false, back: Back::Wall, size: 2, st: St { mouse: Some(term2), amount: MAG, tip: Some((term, 1.0)), ..full.clone() } });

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

    // ---------------------------------------------------------------- animaciones
    let dt = 1.0 / FPS;
    let frames = |n: usize| (0..n).map(|k| k as f32 * dt);
    let mut anims: Vec<(String, bool, Vec<(f32, St)>)> = Vec::new();
    // Saltos al abrir (dos saltos y medio; a mitad del tercero sale la ventana: termina y para)
    {
        let mut h = Hops::launch(0.0);
        let v: Vec<(f32, St)> = frames((model::LAUNCH_HOP.0 * 3.2 * FPS) as usize).map(|t| {
            if t >= model::LAUNCH_HOP.0 * 2.4 { h.land(t); }
            (t, St { hops: h.height(t).map(|y| vec![(notepad, y)]).unwrap_or_default(), ..full.clone() })
        }).collect();
        anims.push(("rebote_abrir".into(), false, v));
    }
    // Pidiendo atención (dos saltos)
    {
        let h = Hops::attention(0.0);
        let v = frames((model::ATTENTION_HOP.0 * 2.0 * FPS) as usize).map(|t| (t, St { hops: h.height(t).map(|y| vec![(store, y)]).unwrap_or_default(), ..full.clone() })).collect();
        anims.push(("rebote_atencion".into(), false, v));
    }
    // La ampliación entra (ratón quieto sobre Terminal) y, a los 0,7 s, sale (el ratón se va)
    for (name, light) in [("ampliacion_entra_sale", false), ("ampliacion_entra_sale_claro", true)] {
        let mut sp = Spring::at(0.0);
        let mut tip = 0.0f32;
        let v = frames((1.4 * FPS) as usize).map(|t| {
            let inside = t < 0.7;
            sp.step(if inside { 1.0 } else { 0.0 }, dt, MAG_SPRING.0, MAG_SPRING.1);
            tip += ((if inside { 1.0 } else { 0.0 }) - tip) * (1.0 - (-dt / 0.06f32).exp());
            (t, St { mouse: Some(cx_of(term)), amount: MAG * sp.x.max(0.0), tip: Some((term, tip)), ..full.clone() })
        }).collect();
        anims.push((name.into(), light, v));
    }
    // El ratón barre el Dock de punta a punta con la ampliación puesta
    {
        let (x0, x1) = (cx_of(first) - 30.0, cx_of(trash) + 30.0);
        let n = (1.6 * FPS) as usize;
        let v = frames(n).map(|t| {
            let f = model::ease_in_out(t / 1.6);
            let x = x0 + (x1 - x0) * f;
            let at = centers.iter().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).map(|c| c.0);
            (t, St { mouse: Some(x), amount: MAG, tip: at.map(|i| (i, 1.0)), ..full.clone() })
        }).collect();
        anims.push(("ampliacion_barrido".into(), false, v));
    }
    // Ocultación automática: se va y vuelve (la curva de macOS, a ritmo fijo)
    {
        let mut prog = 1.0f32;
        let n = ((model::SLIDE_TIME * 2.0 + 0.3) * FPS) as usize;
        let v = frames(n).map(|t| {
            let to = if t < model::SLIDE_TIME + 0.15 { 0.0 } else { 1.0 };
            let step = dt / model::SLIDE_TIME;
            prog = if to > prog { (prog + step).min(to) } else { (prog - step).max(to) };
            (t, St { shown: model::ease_in_out(prog), ..St::default() })
        }).collect();
        anims.push(("ocultacion".into(), false, v));
    }
    // Llega una app (Fotos se abre: el hueco se abre y el icono crece) y luego se va
    {
        let mut sp = Spring::at(0.0);
        let v = frames((1.3 * FPS) as usize).map(|t| {
            sp.step(if t < 0.65 { 1.0 } else { 0.0 }, dt, APPEAR_SPRING.0, APPEAR_SPRING.1);
            (t, St { appear: vec![(photos, sp.x.max(0.0))], ..full.clone() })
        }).collect();
        anims.push(("aparece_desaparece".into(), false, v));
    }
    // Arrastrar: Explorador va del primer sitio al cuarto; el hueco va pasando de un sitio a otro
    {
        let mut k = Spring::at(1.0);
        let (mut to, mut from) = (0usize, 0usize);
        let n = (1.4 * FPS) as usize;
        let (xa, xb) = (cx_of(first), cx_of(store) + 10.0);
        let v = frames(n).map(|t| {
            let f = model::ease_in_out((t / 1.0).min(1.0));
            let x = xa + (xb - xa) * f;
            // Dónde caería: cuántos centros (de los demás anclados) quedan a la izquierda
            let pinned: Vec<f32> = centers.iter().filter(|c| c.0 != first && !apps[c.0].run && apps[c.0].target.is_some()).map(|c| c.1).collect();
            let nt = model::drop_index(&pinned, x);
            if nt != to { k = if nt == from { Spring { x: 1.0 - k.x, v: -k.v } } else { Spring::at(0.0) }; from = to; to = nt; }
            k.step(1.0, dt, GAP_SPRING.0, GAP_SPRING.1);
            (t, St { drag: Some((first, to, from, k.x, x)), ..full.clone() })
        }).collect();
        anims.push(("arrastre".into(), false, v));
    }
    let mut strips = 0;
    for (name, light, v) in &anims {
        let mut rendered: Vec<(f32, u32, u32, Vec<u8>)> = Vec::new();
        for (t, st) in v {
            let p = Pass { file: name.clone(), light: *light, back: Back::Wall, size: 1, st: st.clone() };
            match render(&dc, &rt, &mut res, &apps, &p, mon) {
                Some((w, h, px)) => rendered.push((*t, w, h, px)),
                None => { fails.push(format!("{name} t={t:.2}")); break; }
            }
        }
        if rendered.is_empty() { continue; }
        // Tira: unos 10 fotogramas repartidos (recortados a la zona del Dock)
        let step = (rendered.len() / 10).max(1);
        let pick: Vec<(String, u32, u32, Vec<u8>)> = rendered.iter().step_by(step).map(|(t, w, h, px)| {
            let (cw, ch, c) = crop(*w, *h, px);
            (format!("{name}  t = {:.2} s", t), cw, ch, c)
        }).collect();
        sheet(&dc, &rt, &res, &pick, &format!("{dir}\\tira_{name}.png"));
        // Un fotograma de cada una en la hoja (el del medio)
        if let Some(m) = pick.get(pick.len() / 2) { shots.push((m.0.clone(), m.1, m.2, m.3.clone())); }
        // GIF a 30 fps (uno de cada dos), a la mitad de tamaño
        let gif: Vec<(u32, u32, Vec<u8>)> = rendered.iter().step_by(2).map(|(_, w, h, px)| { let (cw, ch, c) = crop(*w, *h, px); half(cw, ch, &c) }).collect();
        if save_gif(&format!("{dir}\\anim_{name}.gif"), &gif, 3).is_none() { fails.push(format!("anim_{name}.gif")); }
        strips += 1;
    }
    sheet(&dc, &rt, &res, &shots, &format!("{dir}\\hoja_dock.png"));
    log(dir, &format!("{} capturas, {} animaciones; fallos: {}; sin icono: {}", passes.len(), strips, if fails.is_empty() { "ninguno".into() } else { fails.join(", ") }, if missing.is_empty() { "ninguno".into() } else { missing.join(", ") }));
    if fails.is_empty() { 0 } else { 1 }
}

/// Casillas de la fila de la demostración: lo anclado, separador, lo abierto sin anclar, separador y la
/// Papelera (con lo que haya aparecido de cada uno y, si se arrastra algo, los huecos).
fn demo_cells(apps: &[App], st: &St) -> Vec<(Slot, Of)> {
    let ap = |i: usize| st.appear.iter().find(|a| a.0 == i).map(|a| a.1).unwrap_or(1.0);
    let mut cells: Vec<(Slot, Of)> = Vec::new();
    let mut pinned: Vec<usize> = (0..apps.len()).filter(|&i| apps[i].target.is_some() && !apps[i].run).collect();
    let run: Vec<usize> = (0..apps.len()).filter(|&i| apps[i].run).collect();
    let trash = apps.iter().position(|a| a.target.is_none());
    match st.drag {
        Some((item, to, from, open, _)) => {
            pinned.retain(|&i| i != item);
            for k in 0..=pinned.len() {
                if k == to { cells.push((Slot::Icon(if to == from { 1.0 } else { open }), Of::Gap)); }
                if k == from && from != to && open < 1.0 { cells.push((Slot::Icon(1.0 - open), Of::Gap)); }
                if let Some(&i) = pinned.get(k) { cells.push((Slot::Icon(ap(i)), Of::Item(i))); }
            }
        }
        None => for &i in &pinned { cells.push((Slot::Icon(ap(i)), Of::Item(i))); },
    }
    if !run.is_empty() {
        let sa = run.iter().map(|&i| ap(i)).fold(0.0, f32::max);
        cells.push((Slot::Sep(sa), Of::Sep));
        for &i in &run { cells.push((Slot::Icon(ap(i)), Of::Item(i))); }
    }
    if let Some(t) = trash { cells.push((Slot::Sep(1.0), Of::Sep)); cells.push((Slot::Icon(1.0), Of::Item(t))); }
    cells
}

/// Centros en reposo de cada elemento (DIP del lienzo).
fn rest_centers(apps: &[App], size: u8) -> Vec<(usize, f32)> {
    let m = Metrics::of(model::SIZES[size as usize]);
    let st = St { shown: 1.0, ..Default::default() };
    let (_, placed, _) = place(&demo_cells(apps, &st), &m, CW / 2.0, CH, 0.0, None, 0.0);
    placed.iter().filter_map(|p| match p.of { Of::Item(i) => Some((i, p.left + p.width / 2.0)), _ => None }).collect()
}

fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &mut paint::Res, apps: &[App], p: &Pass, mon: fondo::R) -> Option<(u32, u32, Vec<u8>)> {
    let (pw, ph) = ((CW * S).round() as u32, (CH * S).round() as u32);
    // La franja de abajo, centrada en el monitor principal
    let win = (mon.0 + (mon.2 - pw as i32) / 2, mon.1 + mon.3 - ph as i32, pw as i32, ph as i32);
    fondo::set_shot_window(Some((win, mon)));
    let m = Metrics::of(model::SIZES[p.size as usize]);
    let st = &p.st;
    let cells = demo_cells(apps, st);
    let slide = (1.0 - st.shown) * (m.h + MARGIN + 6.0);
    let (slab, placed, base) = place(&cells, &m, CW / 2.0, CH, slide, st.mouse, st.amount);
    let mut tiles = Vec::new();
    let mut seps = Vec::new();
    let mut tip = None;
    for c in &placed {
        match c.of {
            Of::Sep => seps.push((c.left + c.width / 2.0, c.appear)),
            Of::Item(i) => {
                let ap = &apps[i];
                let size = m.icon * c.scale * c.appear.clamp(0.0, 1.0);
                let cx = c.left + c.width / 2.0;
                let hop = st.hops.iter().find(|h| h.0 == i).map(|h| h.1).unwrap_or(0.0) * m.icon;
                let press = st.press.filter(|q| q.0 == i).map(|q| q.1).unwrap_or(0.0);
                // (lo que llega sin ventana todavía: sin punto; las abiertas, con el suyo)
                tiles.push(Tile { cx, bottom: base - hop, size, icon: ap.icon.clone(), letter: ap.name.chars().next().unwrap_or('?'), dot: ap.dot, dot_x: cx, badge: ap.badge, alpha: c.appear.clamp(0.0, 1.0), press, lifted: false });
                if let Some((ti, ta)) = st.tip { if ti == i { tip = Some((i18n::t(ap.name).to_string(), cx, base - size - hop - 9.0, ta)); } }
            }
            Of::Gap => {}
        }
    }
    if let Some((item, _, _, _, x)) = st.drag {
        let ap = &apps[item];
        tiles.push(Tile { cx: x, bottom: base - 5.0, size: m.icon * 1.04, icon: ap.icon.clone(), letter: ap.name.chars().next().unwrap_or('?'), dot: Dot::None, dot_x: 0.0, badge: 0, alpha: 0.96, press: 0.0, lifted: true });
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

/// Recorte a la zona del Dock (el centro de la franja, sin los lados vacíos).
fn crop(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let cw = ((CW - 260.0) * S) as u32;
    let x0 = (w - cw) / 2;
    let mut out = Vec::with_capacity((cw * h * 4) as usize);
    for y in 0..h { let o = ((y * w + x0) * 4) as usize; out.extend_from_slice(&px[o..o + (cw * 4) as usize]); }
    (cw, h, out)
}

/// A la mitad de tamaño (media de cada 2 × 2).
fn half(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let (hw, hh) = (w / 2, h / 2);
    let mut out = vec![0u8; (hw * hh * 4) as usize];
    for y in 0..hh {
        for x in 0..hw {
            for c in 0..4 {
                let at = |xx: u32, yy: u32| px[((yy * w + xx) * 4 + c) as usize] as u32;
                let v = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                out[((y * hw + x) * 4 + c) as usize] = ((v + 2) / 4) as u8;
            }
        }
    }
    (hw, hh, out)
}

/// GIF animado con WIC (cada fotograma con su paleta de 256 colores y difusión de error), en bucle,
/// `delay` centésimas por fotograma.
fn save_gif(path: &str, frames: &[(u32, u32, Vec<u8>)], delay: u16) -> Option<()> {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Variant::VT_UI2;
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0).ok()?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatGif, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        // (la extensión de bucle NETSCAPE2.0 por los metadatos de WIC rompía el montículo: se mete a mano al acabar)
        for (w, h, px) in frames {
            let bmp = wic.CreateBitmapFromMemory(*w, *h, &GUID_WICPixelFormat32bppBGRA, w * 4, px).ok()?;
            let pal = wic.CreatePalette().ok()?;
            pal.InitializeFromBitmap(&bmp, 256, false).ok()?;
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(&bmp, &GUID_WICPixelFormat8bppIndexed, WICBitmapDitherTypeErrorDiffusion, &pal, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let mut fe: Option<IWICBitmapFrameEncode> = None;
            let mut props = None;
            enc.CreateNewFrame(&mut fe, &mut props).ok()?;
            let fe = fe?;
            fe.Initialize(props.as_ref()).ok()?;
            fe.SetSize(*w, *h).ok()?;
            let mut pf = GUID_WICPixelFormat8bppIndexed;
            fe.SetPixelFormat(&mut pf).ok()?;
            fe.SetPalette(&pal).ok()?;
            if let Ok(meta) = fe.GetMetadataQueryWriter() {
                let mut pv = PROPVARIANT::default();
                {
                    let a = &mut pv.Anonymous.Anonymous;
                    a.vt = VT_UI2;
                    a.Anonymous.uiVal = delay;
                }
                let _ = meta.SetMetadataByName(w!("/grctlext/Delay"), &pv);
            }
            let src: IWICBitmapSource = conv.cast().ok()?;
            fe.WriteSource(&src, std::ptr::null()).ok()?;
            fe.Commit().ok()?;
        }
        enc.Commit().ok()?;
    }
    drop_loop(path)
}

/// Mete la extensión NETSCAPE2.0 (repetir sin fin) justo tras la cabecera, la pantalla lógica y su
/// paleta global si la hay: donde la buscan los visores.
fn drop_loop(path: &str) -> Option<()> {
    let mut b = std::fs::read(path).ok()?;
    if b.len() < 13 || &b[0..3] != b"GIF" { return None; }
    let gct = if b[10] & 0x80 != 0 { 3 * (1usize << ((b[10] & 7) + 1)) } else { 0 };
    let at = 13 + gct;
    let mut ext = vec![0x21, 0xFF, 0x0B];
    ext.extend_from_slice(b"NETSCAPE2.0");
    ext.extend_from_slice(&[0x03, 0x01, 0x00, 0x00, 0x00]);
    b.splice(at..at, ext);
    std::fs::write(path, b).ok()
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
