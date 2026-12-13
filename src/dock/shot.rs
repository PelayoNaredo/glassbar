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
enum Back { Wall, Window, Animated, Light, Dark }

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
    drag: Option<(usize, Vec<f32>, f32)>,
    /// Archivos arrastrados encima de ese elemento (resaltado, y la cápsula con lo que pasará)
    target: Option<usize>,
    /// (hoja 4) Lo que en pantalla se anima por su cuenta: cápsula con fundido entre nombres, aviso (tamaño),
    /// punto (opacidad), latido al soltar, estilo (0 cristal, 1 transparente) y la tarjeta en movimiento
    tipv: Option<paint::TipView>,
    badge_k: Option<(usize, f32)>,
    dot_a: Option<(usize, f32)>,
    bump: Option<(usize, f32)>,
    clear_k: Option<f32>,
    cardv: Option<CardAnim>,
}

/// Una tarjeta de la vista previa a medio movimiento (DIP del lienzo): centro en x y borde de abajo,
/// tamaño, opacidad y sus miniaturas (caja respecto al centro de abajo, opacidad, título, si hay imagen y
/// qué ventana de mentira, resalte y × resaltada).
#[derive(Clone, Default)]
struct CardAnim { cx: f32, by: f32, w: f32, h: f32, alpha: f32, item: usize, tiles: Vec<(model::CardTile, f32, &'static str, bool, u8, f32, f32)> }

/// Vista previa de las ventanas encima de un elemento: (título, ¿Windows da imagen?, qué ventana de
/// mentira pintar en su sitio) de cada una, la que tiene el ratón (y si en su ×) y la activa.
#[derive(Clone)]
struct Card { item: usize, wins: Vec<(&'static str, bool, u8)>, hover: Option<(usize, bool)>, active: Option<usize> }

struct Pass { file: String, light: bool, back: Back, size: u8, st: St, card: Option<Card>, clear: bool }

/// Alto del lienzo con la vista previa encima del Dock (DIP).
const CH_CARD: f32 = 440.0;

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
        let p = |file: &str, st: St| Pass { file: format!("dock_{tema}_{file}"), light, back: Back::Wall, size: 1, st, card: None, clear: false };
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
    passes.push(Pass { file: "dock_oscuro_pequeno".into(), light: false, back: Back::Wall, size: 0, st: full.clone(), card: None, clear: false });
    let centers2 = rest_centers(&apps, 2);
    let term2 = centers2.iter().find(|c| c.0 == term).map(|c| c.1).unwrap_or(CW / 2.0);
    passes.push(Pass { file: "dock_oscuro_grande_ampliado".into(), light: false, back: Back::Wall, size: 2, st: St { mouse: Some(term2), amount: MAG, tip: Some((term, 1.0)), ..full.clone() }, card: None, clear: false });
    // Vista previa de las ventanas (con una y con tres, una minimizada sin imagen) y archivos arrastrados
    // encima de una app y de la Papelera; con su hoja aparte (`hoja_dock3.png`)
    let explorer = first;
    let mut extra = Vec::new();
    for (tema, light) in [("oscuro", false), ("claro", true)] {
        let on = |i: usize| St { mouse: Some(cx_of(i)), amount: MAG, ..full.clone() };
        let one = Card { item: term, wins: vec![("Windows PowerShell", true, 1)], hover: None, active: Some(0) };
        let three = Card { item: explorer, wins: vec![("Documentos", true, 0), ("Descargas", true, 0), ("Imágenes", false, 0)], hover: Some((1, !light)), active: Some(0) };
        extra.push(Pass { file: format!("vista_{tema}_una_ventana"), light, back: Back::Wall, size: 1, st: on(term), card: Some(one), clear: false });
        extra.push(Pass { file: format!("vista_{tema}_tres_ventanas"), light, back: if light { Back::Wall } else { Back::Window }, size: 1, st: on(explorer), card: Some(three), clear: false });
        extra.push(Pass { file: format!("soltar_{tema}_en_app"), light, back: Back::Wall, size: 1, st: St { tip: Some((notepad, 1.0)), target: Some(notepad), ..on(notepad) }, card: None, clear: false });
        extra.push(Pass { file: format!("soltar_{tema}_en_papelera"), light, back: Back::Wall, size: 1, st: St { tip: Some((trash, 1.0)), target: Some(trash), ..on(trash) }, card: None, clear: false });
    }

    let mut res = paint::Res::new();
    let mut cres = paint::Res::new();
    let mut shots: Vec<(String, u32, u32, Vec<u8>)> = Vec::new();
    let mut shots3: Vec<(String, u32, u32, Vec<u8>)> = Vec::new();
    let mut fails = Vec::new();
    for (k, p) in passes.iter().chain(&extra).enumerate() {
        match render(&dc, &rt, &mut res, &mut cres, &apps, p, mon) {
            Some((w, h, px)) => {
                if save_png(&format!("{dir}\\{}.png", p.file), w, h, &px).is_none() { fails.push(p.file.clone()); }
                // (las de la vista previa, enteras: la tarjeta puede quedar cerca del borde)
                if k >= passes.len() { if p.card.is_some() { shots3.push((p.file.clone(), w, h, px)); } else { let (cw, chh, c) = crop(w, h, &px); shots3.push((p.file.clone(), cw, chh, c)); } } else { shots.push((p.file.clone(), w, h, px)); }
            }
            None => fails.push(p.file.clone()),
        }
    }
    sheet(&dc, &rt, &res, &shots3, &format!("{dir}\\hoja_dock3.png"));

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
    // Ocultación automática: se va y vuelve (con el muelle de pantalla: se puede dar la vuelta a medio camino)
    {
        let mut sp = Spring::at(1.0);
        let n = (1.3 * FPS) as usize;
        let v = frames(n).map(|t| {
            sp.step(if t < 0.55 { 0.0 } else { 1.0 }, dt, model::springs::SLIDE.0, model::springs::SLIDE.1);
            (t, St { shown: sp.x.clamp(0.0, 1.0), ..St::default() })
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
        let mut gaps: Vec<Spring> = Vec::new();
        let n = (1.4 * FPS) as usize;
        let (xa, xb) = (cx_of(first), cx_of(store) + 10.0);
        let v = frames(n).map(|t| {
            let f = model::ease_in_out((t / 1.0).min(1.0));
            let x = xa + (xb - xa) * f;
            // Dónde caería: cuántos centros (de los demás anclados) quedan a la izquierda
            let pinned: Vec<f32> = centers.iter().filter(|c| c.0 != first && !apps[c.0].run && apps[c.0].target.is_some()).map(|c| c.1).collect();
            let to = model::drop_index(&pinned, x);
            // (cada sitio con su hueco, como en pantalla: el de ahora se abre y los demás se cierran)
            if gaps.is_empty() { gaps = vec![Spring::at(0.0); pinned.len() + 1]; gaps[0] = Spring::at(1.0); }
            model::step_gaps(&mut gaps, pinned.len() + 1, to, dt, false);
            (t, St { drag: Some((first, gaps.iter().map(|g| g.x).collect(), x)), ..full.clone() })
        }).collect();
        anims.push(("arrastre".into(), false, v));
    }
    let mut strips = 0;
    for (name, light, v) in &anims {
        let mut rendered: Vec<(f32, u32, u32, Vec<u8>)> = Vec::new();
        for (t, st) in v {
            let p = Pass { file: name.clone(), light: *light, back: Back::Wall, size: 1, st: st.clone(), card: None, clear: false };
            match render(&dc, &rt, &mut res, &mut cres, &apps, &p, mon) {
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
    // La hoja 4: los dos estilos y las transiciones pulidas, fotograma a fotograma
    dock4(dir, &dc, &rt, &mut res, &mut cres, &apps, mon, &mut fails);
    log(dir, &format!("{} capturas, {} animaciones; fallos: {}; sin icono: {}", passes.len() + extra.len(), strips, if fails.is_empty() { "ninguno".into() } else { fails.join(", ") }, if missing.is_empty() { "ninguno".into() } else { missing.join(", ") }));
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
    match &st.drag {
        Some((item, gaps, _)) => {
            pinned.retain(|i| i != item);
            for k in 0..=pinned.len() {
                if let Some(&o) = gaps.get(k) { if o > 0.0005 { cells.push((Slot::Icon(o.clamp(0.0, 1.0)), Of::Gap)); } }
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

fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &mut paint::Res, cres: &mut paint::Res, apps: &[App], p: &Pass, mon: fondo::R) -> Option<(u32, u32, Vec<u8>)> {
    // (con la vista previa, una franja más alta: la tarjeta va encima del Dock)
    let ch = if p.card.is_some() || p.st.cardv.is_some() { CH_CARD } else { CH };
    let (pw, ph) = ((CW * S).round() as u32, (ch * S).round() as u32);
    // La franja de abajo, centrada en el monitor principal
    let win = (mon.0 + (mon.2 - pw as i32) / 2, mon.1 + mon.3 - ph as i32, pw as i32, ph as i32);
    fondo::set_shot_window(Some((win, mon)));
    let m = Metrics::of(model::SIZES[p.size as usize]);
    let st = &p.st;
    let cells = demo_cells(apps, st);
    let slide = (1.0 - st.shown) * (m.h + MARGIN + 6.0);
    let (slab, placed, base) = place(&cells, &m, CW / 2.0, ch, slide, st.mouse, st.amount);
    let mut tiles = Vec::new();
    let mut seps = Vec::new();
    let mut tip = None;
    for c in &placed {
        match c.of {
            Of::Sep => seps.push((c.left + c.width / 2.0, c.appear)),
            Of::Item(i) => {
                let ap = &apps[i];
                let bump = st.bump.filter(|b| b.0 == i).map(|b| b.1).unwrap_or(0.0);
                let size = m.icon * c.scale * c.appear.clamp(0.0, 1.0) * (1.0 + bump);
                let cx = c.left + c.width / 2.0;
                let hop = st.hops.iter().find(|h| h.0 == i).map(|h| h.1).unwrap_or(0.0) * m.icon;
                let press = st.press.filter(|q| q.0 == i).map(|q| q.1).unwrap_or(0.0);
                // (lo que llega sin ventana todavía: sin punto; las abiertas, con el suyo)
                let target = if st.target == Some(i) { 1.0 } else { 0.0 };
                tiles.push(Tile { cx, bottom: base - hop, size, icon: ap.icon.clone(), letter: ap.name.chars().next().unwrap_or('?'), dot_a: st.dot_a.filter(|d| d.0 == i).map(|d| d.1).unwrap_or(if ap.dot == Dot::None { 0.0 } else { 1.0 }), dot_x: cx, badge: ap.badge.max(st.badge_k.filter(|b| b.0 == i).map(|_| 3).unwrap_or(0)), badge_k: st.badge_k.filter(|b| b.0 == i).map(|b| b.1).unwrap_or(1.0), alpha: c.appear.clamp(0.0, 1.0), press, lifted: false, target });
                if let Some((ti, ta)) = st.tip {
                    if ti == i {
                        let name = i18n::t(ap.name).to_string();
                        let text = match (st.target == Some(i), ap.target.is_none()) { (true, true) => i18n::t("Mover a la Papelera").to_string(), (true, false) => i18n::tf("Abrir con {}", &[&name]), _ => name };
                        tip = Some(paint::TipView { now: text, was: None, mix: 1.0, cx, bottom: base - size - hop - 9.0, alpha: ta });
                    }
                }
            }
            Of::Gap => {}
        }
    }
    if let Some((item, _, x)) = st.drag {
        let ap = &apps[item];
        tiles.push(Tile { cx: x, bottom: base - 5.0, size: m.icon * 1.04, icon: ap.icon.clone(), letter: ap.name.chars().next().unwrap_or('?'), dot_a: 0.0, dot_x: 0.0, badge: 0, badge_k: 0.0, alpha: 0.96, press: 0.0, lifted: true, target: 0.0 });
    }
    let crisp = st.amount == 0.0 && st.drag.is_none() && st.hops.is_empty() && st.appear.is_empty();
    if let Some(t) = &st.tipv { tip = Some(t.clone()); }
    let clear_k = st.clear_k.unwrap_or(if p.clear { 1.0 } else { 0.0 });
    let sc = Scene { m, slab, seps, tiles, tip, light: p.light, covered: p.back == Back::Window, alpha: 1.0, crisp, clear: clear_k, floor: ch, view: model::View::default() };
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
            Back::Light | Back::Dark => {
                // Un fondo claro y cargado (colores vivos, mucho contraste) o uno oscuro: para ver que todo
                // se lee también sin la placa de cristal
                let lt = p.back == Back::Light;
                let (a, b) = if lt { (rgba(0.93, 0.95, 0.98, 1.0), rgba(0.99, 0.90, 0.80, 1.0)) } else { (rgba(0.05, 0.06, 0.09, 1.0), rgba(0.16, 0.10, 0.20, 1.0)) };
                rt.FillRectangle(&rect(0.0, 0.0, CW, ch), &p2.dgrad(0.0, 0.0, CW, ch, a, b));
                let spots: [(f32, f32, f32, D2D1_COLOR_F); 6] = if lt {
                    [(260.0, ch - 40.0, 90.0, rgba(1.0, 0.85, 0.20, 0.9)), (520.0, ch - 10.0, 70.0, rgba(0.30, 0.75, 1.0, 0.8)), (700.0, ch - 60.0, 110.0, rgba(1.0, 1.0, 1.0, 1.0)), (880.0, ch - 20.0, 80.0, rgba(0.95, 0.40, 0.55, 0.8)), (420.0, ch - 120.0, 60.0, rgba(0.55, 0.95, 0.60, 0.8)), (1000.0, ch - 90.0, 70.0, rgba(0.98, 0.98, 0.90, 1.0))]
                } else {
                    [(260.0, ch - 40.0, 90.0, rgba(0.10, 0.20, 0.45, 0.8)), (520.0, ch - 10.0, 70.0, rgba(0.35, 0.10, 0.30, 0.7)), (700.0, ch - 60.0, 110.0, rgba(0.02, 0.02, 0.03, 1.0)), (880.0, ch - 20.0, 80.0, rgba(0.20, 0.30, 0.15, 0.7)), (420.0, ch - 120.0, 60.0, rgba(0.30, 0.25, 0.10, 0.7)), (1000.0, ch - 90.0, 70.0, rgba(0.12, 0.12, 0.18, 1.0))]
                };
                for (x, y, r, c) in spots { rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r * 0.8 }, &p2.brush(c)); }
                for k in 0..14 { let x = 120.0 + k as f32 * 72.0; rt.FillRectangle(&rect(x, ch - 150.0 + (k % 3) as f32 * 20.0, x + 6.0, ch), &p2.brush(if lt { rgba(0.15, 0.15, 0.20, 0.35) } else { rgba(1.0, 1.0, 1.0, 0.10) })); }
            }
            Back::Animated => {
                // Un fondo animado: Windows solo tiene una imagen negra, así que no hay nada que doblar
                rt.FillRectangle(&rect(0.0, 0.0, CW, ch), &p2.dgrad(0.0, 0.0, CW, ch, rgba(0.10, 0.18, 0.42, 1.0), rgba(0.55, 0.16, 0.35, 1.0)));
                for (x, y, r, a) in [(220.0, 160.0, 120.0, 0.35), (820.0, 60.0, 180.0, 0.25), (1050.0, 200.0, 90.0, 0.3)] {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r * 0.7 }, &p2.brush(rgba(1.0, 0.75, 0.45, a)));
                }
            }
            _ => { if let Some((b, _)) = &wall { rt.DrawBitmap(b, Some(&rect(0.0, 0.0, CW, ch)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); } }
        }
        if p.back == Back::Window {
            // Una ventana de app que baja hasta detrás del Dock
            let wr = rect(CW * 0.18, 10.0, CW * 0.78, ch - 20.0);
            let (bg, bar) = if p.light { (rgba(0.97, 0.97, 0.98, 1.0), rgba(0.92, 0.92, 0.94, 1.0)) } else { (rgba(0.13, 0.13, 0.14, 1.0), rgba(0.17, 0.17, 0.18, 1.0)) };
            rt.FillRoundedRectangle(&rrect(wr, 8.0), &p2.brush(bg));
            rt.FillRoundedRectangle(&rrect(rect(wr.left, wr.top, wr.right, wr.top + 34.0), 8.0), &p2.brush(bar));
            for k in 0..5 { let y = wr.top + 54.0 + k as f32 * 22.0; rt.FillRoundedRectangle(&rrect(rect(wr.left + 24.0, y, wr.left + 24.0 + 380.0 - k as f32 * 40.0, y + 9.0), 4.5), &p2.brush(if p.light { rgba(0.0, 0.0, 0.0, 0.10) } else { rgba(1.0, 1.0, 1.0, 0.10) })); }
        }
        let wall_for = if matches!(p.back, Back::Animated | Back::Light | Back::Dark) { None } else { wall.as_ref() };
        paint::draw(rt, S, res, &sc, wall_for, CW, ch);
        if let Some(c) = &p.card { card(rt, S, cres, apps, c, &placed, &m, base, ch, p.light, p.back == Back::Window, p.clear, wall_for); }
        if let Some(c) = &st.cardv { card_anim(rt, S, cres, apps, c, ch, p.light, clear_k, wall_for); }
        if rt.EndDraw(None, None).is_err() { fondo::set_shot_window(None); return None; }
        fondo::set_shot_window(None);
        dc.SetTarget(None);
    }
    let px = read_back(dc, &target, pw, ph)?;
    Some((pw, ph, px))
}

/// La tarjeta de la vista previa encima del icono (como `preview`, con la misma colocación) y, en el
/// sitio de cada miniatura en vivo, una ventana de mentira (en pantalla la pone Windows).
#[allow(clippy::too_many_arguments)]
fn card(rt: &ID2D1RenderTarget, s: f32, res: &mut paint::Res, apps: &[App], c: &Card, placed: &[Placed], m: &Metrics, base: f32, ch: f32, light: bool, covered: bool, clear: bool, wall: Option<&(ID2D1Bitmap, u64)>) {
    let Some(at) = placed.iter().find(|q| q.of == Of::Item(c.item)) else { return };
    let ax = at.left + at.width / 2.0;
    let bottom = base - m.icon * (1.0 + MAG) - preview::LIFT;
    let aspects: Vec<f32> = c.wins.iter().enumerate().map(|(i, w)| if w.2 == 1 { 1.45 } else if i == 1 { 1.5 } else { 1.6 }).collect();
    let lay = model::card_layout(&aspects, CW - 16.0);
    let (x, y) = model::place_card(ax.round() as i32, bottom.round() as i32, lay.w.round() as i32, lay.h.round() as i32, (0, 0, CW as i32, ch as i32), 8);
    let r = rect(x as f32, y as f32, x as f32 + lay.w, y as f32 + lay.h);
    let tiles: Vec<preview::TileView> = lay.tiles.iter().zip(&c.wins).enumerate().map(|(i, (l, w))| preview::TileView {
        lay: *l, title: w.0.to_string(), icon: apps[c.item].icon.clone(), hover: if c.hover.is_some_and(|h| h.0 == i) { 1.0 } else { 0.0 },
        active: c.active == Some(i), live: w.1,
        alpha: 1.0, close_k: if c.hover.is_some_and(|h| h.0 == i && h.1) { 1.0 } else { 0.0 }, press: 0.0, still: true,
    }).collect();
    let sc = preview::CardScene { card: r, origin: (r.left, r.top), light, covered, alpha: 1.0, clear: if clear { 1.0 } else { 0.0 }, tiles };
    let glass = res.glass.brush(rt, s, CW, ch, r, model::CARD_RADIUS, if covered { None } else { wall });
    preview::draw_card(rt, s, res, &sc, glass.as_ref());
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    for (l, w) in lay.tiles.iter().zip(&c.wins) {
        if w.1 { fake_window(&p, rect(r.left + l.thumb[0], r.top + l.thumb[1], r.left + l.thumb[2], r.top + l.thumb[3]), light, w.2); }
    }
}

/// Una ventana de mentira para el hueco de una miniatura: 0 el Explorador (panel y carpetas), 1 una
/// terminal.
pub(super) fn fake_window(p: &Painter, r: D2D_RECT_F, light: bool, kind: u8) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let rt = p.rt;
    unsafe {
        let (bg, bar, line) = match (kind, light) {
            (1, _) => (rgba(0.05, 0.05, 0.07, 1.0), rgba(0.12, 0.12, 0.14, 1.0), rgba(1.0, 1.0, 1.0, 0.55)),
            (_, true) => (rgba(0.98, 0.98, 0.99, 1.0), rgba(0.93, 0.93, 0.95, 1.0), rgba(0.0, 0.0, 0.0, 0.16)),
            _ => (rgba(0.12, 0.12, 0.13, 1.0), rgba(0.17, 0.17, 0.19, 1.0), rgba(1.0, 1.0, 1.0, 0.16)),
        };
        rt.FillRoundedRectangle(&rrect(r, 3.0), &p.brush(bg));
        let tb = h * 0.13;
        rt.FillRoundedRectangle(&rrect(rect(r.left, r.top, r.right, r.top + tb), 3.0), &p.brush(bar));
        rt.FillRectangle(&rect(r.left, r.top + tb * 0.5, r.right, r.top + tb), &p.brush(bar));
        if kind == 1 {
            for k in 0..6 {
                let yy = r.top + tb + 8.0 + k as f32 * 10.0;
                if yy > r.bottom - 6.0 { break; }
                let lw = w * [0.55, 0.30, 0.72, 0.42, 0.62, 0.20][k];
                let c = if k % 2 == 0 { rgba(0.35, 0.85, 0.45, 0.85) } else { line };
                rt.FillRoundedRectangle(&rrect(rect(r.left + 8.0, yy, r.left + 8.0 + lw, yy + 4.0), 2.0), &p.brush(c));
            }
        } else {
            let nav = rect(r.left, r.top + tb, r.left + w * 0.24, r.bottom);
            rt.FillRectangle(&rrect(nav, 0.0).rect, &p.brush(bar));
            for k in 0..5 { let yy = nav.top + 8.0 + k as f32 * 11.0; if yy < r.bottom - 6.0 { rt.FillRoundedRectangle(&rrect(rect(nav.left + 6.0, yy, nav.right - 8.0, yy + 4.0), 2.0), &p.brush(line)); } }
            let folder = rgba(0.98, 0.78, 0.30, 1.0);
            let (gx, gy) = (nav.right + 10.0, r.top + tb + 10.0);
            for row in 0..2 { for col in 0..4 {
                let fx = gx + col as f32 * (w * 0.17);
                let fy = gy + row as f32 * (h * 0.36);
                if fx + w * 0.11 > r.right - 4.0 || fy + h * 0.2 > r.bottom - 4.0 { continue; }
                rt.FillRoundedRectangle(&rrect(rect(fx, fy, fx + w * 0.11, fy + h * 0.17), 2.0), &p.brush(folder));
                rt.FillRoundedRectangle(&rrect(rect(fx, fy + h * 0.21, fx + w * 0.11, fy + h * 0.21 + 3.0), 1.5), &p.brush(line));
            } }
        }
    }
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

// ---------------------------------------------------------------- hoja 4: estilos y transiciones
/// La tarjeta a medio movimiento (de `CardAnim`), con una ventana de mentira en el hueco de cada imagen.
#[allow(clippy::too_many_arguments)]
fn card_anim(rt: &ID2D1RenderTarget, s: f32, res: &mut paint::Res, apps: &[App], c: &CardAnim, ch: f32, light: bool, clear: f32, wall: Option<&(ID2D1Bitmap, u64)>) {
    let r = rect(c.cx - c.w / 2.0, c.by - c.h, c.cx + c.w / 2.0, c.by);
    let tiles: Vec<preview::TileView> = c.tiles.iter().map(|t| preview::TileView {
        lay: t.0, title: t.2.to_string(), icon: apps[c.item].icon.clone(), hover: t.5, active: false, live: t.3, alpha: t.1, close_k: t.6, press: 0.0, still: false,
    }).collect();
    let sc = preview::CardScene { card: r, origin: (c.cx, c.by), light, covered: false, alpha: c.alpha, clear, tiles };
    let glass = res.glass.brush(rt, s, CW, ch, r, model::CARD_RADIUS, wall);
    preview::draw_card(rt, s, res, &sc, glass.as_ref());
    let p = Painter { rt, dw: &res.dw, cache: &res.cache, h: 100.0, s };
    for t in &c.tiles {
        if !t.3 || t.1 * c.alpha < 0.01 { continue; }
        // (en pantalla la imagen la pone Windows con la opacidad de su miniatura)
        popup::push_alpha(rt, t.1 * c.alpha);
        let th = t.0.thumb;
        fake_window(&p, rect(c.cx + th[0], c.by + th[1], c.cx + th[2], c.by + th[3]), light, t.4);
        unsafe { rt.PopLayer(); }
    }
}

/// Filas de fotogramas (uno al lado de otro) con su título, a la escala `k`.
fn montage(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &paint::Res, rows: &[(String, Vec<(String, u32, u32, Vec<u8>)>)], path: &str, k: f32) {
    if rows.is_empty() { return; }
    let (lbl, sub, gap) = (30.0f32, 18.0f32, 10.0f32);
    let rw = |r: &Vec<(String, u32, u32, Vec<u8>)>| r.iter().map(|f| f.1 as f32 * k + gap).sum::<f32>();
    let w = rows.iter().map(|r| rw(&r.1)).fold(0.0, f32::max) as u32 + 32;
    let h = rows.iter().map(|r| lbl + sub + r.1.iter().map(|f| f.2 as f32 * k).fold(0.0, f32::max) + 18.0).sum::<f32>() as u32 + 16;
    let Some(target) = bitmap(dc, w, h, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return };
    let fmt = make_format(&res.dw, FONT, 16.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let small = make_format(&res.dw, FONT, 12.0, DWRITE_FONT_WEIGHT_NORMAL);
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.11, 0.11, 0.12, 1.0)));
        let white = rt.CreateSolidColorBrush(&rgba(0.92, 0.92, 0.94, 1.0), None).ok();
        let grey = rt.CreateSolidColorBrush(&rgba(0.62, 0.62, 0.66, 1.0), None).ok();
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        let mut y = 16.0f32;
        for (name, frames) in rows {
            if let Some(br) = &white { let t: Vec<u16> = name.encode_utf16().collect(); rt.DrawText(&t, &fmt, &rect(16.0, y, w as f32, y + lbl), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            let mut x = 16.0f32;
            let mut hh = 0.0f32;
            for (cap, fw, fh, px) in frames {
                if let Some(br) = &grey { let t: Vec<u16> = cap.encode_utf16().collect(); rt.DrawText(&t, &small, &rect(x, y + lbl, x + *fw as f32 * k, y + lbl + sub), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
                if let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: *fw, height: *fh }, Some(px.as_ptr() as _), fw * 4, &props) {
                    rt.DrawBitmap(&b, Some(&rect(x, y + lbl + sub, x + *fw as f32 * k, y + lbl + sub + *fh as f32 * k)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                x += *fw as f32 * k + gap;
                hh = hh.max(*fh as f32 * k);
            }
            y += lbl + sub + hh + 18.0;
        }
        if rt.EndDraw(None, None).is_err() { return; }
        dc.SetTarget(None);
    }
    if let Some(px) = read_back(dc, &target, w, h) { let _ = save_png(path, w, h, &px); }
}

/// Recorte de la zona de la tarjeta y del Dock que la tiene debajo: `cw` DIP centrados en `cx`.
fn crop_at(w: u32, h: u32, px: &[u8], cx: f32, cw: f32, top: f32) -> (u32, u32, Vec<u8>) {
    let cwp = ((cw * S) as u32).min(w);
    let x0 = ((cx * S) as i32 - cwp as i32 / 2).clamp(0, (w - cwp) as i32) as u32;
    let y0 = ((top * S) as u32).min(h - 1);
    let mut out = Vec::with_capacity((cwp * (h - y0) * 4) as usize);
    for y in y0..h { let o = ((y * w + x0) * 4) as usize; out.extend_from_slice(&px[o..o + (cwp * 4) as usize]); }
    (cwp, h - y0, out)
}

/// Capturas de los dos estilos (cristal y transparente, Dock y vista previa, tema claro y oscuro, sobre
/// un fondo claro y cargado y sobre uno oscuro) y tiras de fotogramas de las transiciones con las mismas
/// curvas y muelles que en pantalla (`model`): `dock4_*.png` y la hoja `hoja_dock4.png`.
#[allow(clippy::too_many_arguments)]
fn dock4(dir: &str, dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, res: &mut paint::Res, cres: &mut paint::Res, apps: &[App], mon: fondo::R, fails: &mut Vec<String>) {
    let find = |n: &str, d: usize| apps.iter().position(|a| a.name == n).unwrap_or(d.min(apps.len().saturating_sub(1)));
    let (explorer, term, store, notepad) = (0usize, find("Terminal", 2), find("Microsoft Store", 3), find("Bloc de notas", 4));
    let trash = apps.len().saturating_sub(1);
    let centers = rest_centers(apps, 1);
    let cx_of = |i: usize| centers.iter().find(|c| c.0 == i).map(|c| c.1).unwrap_or(CW / 2.0);
    let m = Metrics::of(model::SIZES[1]);
    let full = St { shown: 1.0, ..Default::default() };
    // Sitio del icono `i` con el ratón en `mx` (centro en x, línea de abajo y tamaño)
    let at_in = |i: usize, mx: f32, amount: f32, ch: f32| {
        let (_, placed, base) = place(&demo_cells(apps, &full), &m, CW / 2.0, ch, 0.0, Some(mx), amount);
        placed.iter().find(|p| p.of == Of::Item(i)).map(|p| (p.left + p.width / 2.0, base, m.icon * p.scale)).unwrap_or((CW / 2.0, base, m.icon))
    };
    let at = |i: usize, mx: f32, amount: f32| at_in(i, mx, amount, CH_CARD);
    // Una tarjeta (en reposo) con estas ventanas sobre el icono `i`
    let aspects = |wins: &[(&'static str, bool, u8)]| wins.iter().enumerate().map(|(k, w)| if w.2 == 1 { 1.45 } else if k == 1 { 1.5 } else { 1.6 }).collect::<Vec<f32>>();
    let wins3: Vec<(&'static str, bool, u8)> = vec![("Documentos", true, 0), ("Descargas", true, 0), ("Imágenes", false, 0)];
    let wins2: Vec<(&'static str, bool, u8)> = vec![("Documentos", true, 0), ("Imágenes", false, 0)];
    let wins1: Vec<(&'static str, bool, u8)> = vec![("Windows PowerShell", true, 1)];
    let card_place = |i: usize, lay: &model::CardLayout, mx: f32| {
        let (ax, base, _) = at(i, mx, MAG);
        let bottom = base - m.icon * (1.0 + MAG) - preview::LIFT;
        let (x, y) = model::place_card(ax.round() as i32, bottom.round() as i32, lay.w.round() as i32, lay.h.round() as i32, (0, 0, CW as i32, CH_CARD as i32), 8);
        (x as f32 + lay.w / 2.0, (y as f32 + lay.h).round())
    };
    let rest_card = |i: usize, wins: &[(&'static str, bool, u8)], mx: f32, hover: Option<usize>| {
        let lay = model::card_layout(&aspects(wins), CW - 16.0);
        let (cx, by) = card_place(i, &lay, mx);
        let tiles = lay.tiles.iter().zip(wins).enumerate().map(|(k, (t, w))| {
            let (x, y, ww) = model::tile_anchor(t, &lay);
            (model::tile_at(t, x, y, ww), 1.0, w.0, w.1, w.2, if hover == Some(k) { 1.0 } else { 0.0 }, 0.0)
        }).collect();
        CardAnim { cx, by, w: lay.w, h: lay.h, alpha: 1.0, item: i, tiles }
    };
    let mut rows: Vec<(String, Vec<(String, u32, u32, Vec<u8>)>)> = Vec::new();

    // -------- los dos estilos
    for (estilo, clear) in [("cristal", false), ("transparente", true)] {
        let mut row = Vec::new();
        for (tema, light) in [("oscuro", false), ("claro", true)] {
            for (fondo, back) in [("fondo claro", Back::Light), ("fondo oscuro", Back::Dark)] {
                let mx = cx_of(explorer);
                let st = St { mouse: Some(mx), amount: MAG, cardv: Some(rest_card(explorer, &wins3, mx, Some(1))), target: None, ..full.clone() };
                let p = Pass { file: format!("dock4_{estilo}_{tema}_{}", fondo.replace(' ', "_")), light, back, size: 1, st, card: None, clear };
                match render(dc, rt, res, cres, apps, &p, mon) {
                    Some((w, h, px)) => {
                        let _ = save_png(&format!("{dir}\\{}.png", p.file), w, h, &px);
                        let (cw, chh, c) = crop_at(w, h, &px, CW / 2.0 - 90.0, 960.0, 60.0);
                        row.push((format!("tema {tema}, {fondo}"), cw, chh, c));
                    }
                    None => fails.push(p.file.clone()),
                }
            }
        }
        rows.push((format!("Estilo {estilo}: Dock con la vista previa de tres ventanas (una minimizada) y la del medio bajo el ratón"), row));
    }
    // Soltar archivos y el nombre, en transparente sobre los dos fondos
    {
        let mut row = Vec::new();
        for (tema, light, back) in [("oscuro", false, Back::Light), ("claro", true, Back::Dark), ("oscuro", false, Back::Dark), ("claro", true, Back::Light)] {
            let st = St { mouse: Some(cx_of(notepad)), amount: MAG, tip: Some((notepad, 1.0)), target: Some(notepad), ..full.clone() };
            let p = Pass { file: format!("dock4_transparente_soltar_{tema}_{}", if back == Back::Light { "fondo_claro" } else { "fondo_oscuro" }), light, back, size: 1, st, card: None, clear: true };
            if let Some((w, h, px)) = render(dc, rt, res, cres, apps, &p, mon) {
                let _ = save_png(&format!("{dir}\\{}.png", p.file), w, h, &px);
                let (cw, chh, c) = crop_at(w, h, &px, CW / 2.0, 860.0, 80.0);
                row.push((format!("tema {tema}, {}", if back == Back::Light { "fondo claro" } else { "fondo oscuro" }), cw, chh, c));
            }
        }
        rows.push(("Estilo transparente: archivo encima del Bloc de notas (resalte, cápsula «Abrir con…», puntos)".into(), row));
    }

    // -------- transiciones (a 120 fps, como en un monitor de 240 Hz; se enseñan unos pocos fotogramas)
    let fps = 120.0f32;
    let dt = 1.0 / fps;
    let mut anim = |name: &str, label: &str, n: usize, pick: &[usize], light: bool, back: Back, clear: bool, f: &mut dyn FnMut(usize, f32) -> St, rows: &mut Vec<(String, Vec<(String, u32, u32, Vec<u8>)>)>, fails: &mut Vec<String>| {
        let mut row = Vec::new();
        for k in 0..n {
            let t = k as f32 * dt;
            let st = f(k, t);
            if !pick.contains(&k) { continue; }
            let cx = st.cardv.as_ref().map(|c| c.cx).unwrap_or(CW / 2.0);
            let p = Pass { file: format!("tira4_{name}_{k:03}"), light, back, size: 1, st, card: None, clear };
            match render(dc, rt, res, cres, apps, &p, mon) {
                Some((w, h, px)) => { let (cw, chh, c) = crop_at(w, h, &px, cx.clamp(380.0, CW - 380.0), 760.0, if h as f32 > CH * S + 1.0 { 40.0 } else { 0.0 }); row.push((format!("{:.0} ms", t * 1000.0), cw, chh, c)); }
                None => { fails.push(p.file.clone()); break; }
            }
        }
        rows.push((label.to_string(), row));
    };
    let picks = |n: usize, every: usize| (0..n).step_by(every).collect::<Vec<usize>>();

    // La cápsula del nombre: de Terminal a Store (se desliza y el nombre se funde, el ancho cambia a la vez)
    {
        let mut tip = model::Tip::default();
        let (x0, x1) = (cx_of(term), cx_of(store));
        let mut f = |_k: usize, t: f32| {
            let mx = if t < 0.05 { x0 } else { x0 + (x1 - x0) * model::smooth(((t - 0.05) / 0.08).min(1.0)) };
            let i = if (mx - x0).abs() < (mx - x1).abs() { term } else { store };
            // (esta tira va sin tarjeta: lienzo bajo)
            let (cx, base, size) = at_in(i, mx, MAG, CH);
            let name = i18n::t(apps[i].name).to_string();
            tip.update(Some((&name, cx, base - size - 9.0)), dt, false);
            St { mouse: Some(mx), amount: MAG, tipv: Some(paint::TipView { now: tip.now.clone(), was: tip.was.clone(), mix: tip.mix, cx: tip.x.x, bottom: tip.y.x, alpha: tip.alpha }), ..full.clone() }
        };
        anim("nombre", "Cápsula del nombre de un icono a otro: se desliza con muelle y el nombre se funde (antes saltaba de golpe)", 40, &picks(40, 4), false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // El aviso: sale con un pelín de rebote; luego cambia de número y late
    {
        let mut b = Spring::at(0.0);
        let mut f = |k: usize, _t: f32| {
            if k == 36 { b.v += 2.2; }
            b.step(1.0, dt, model::springs::BADGE_IN.0, model::springs::BADGE_IN.1);
            St { badge_k: Some((store, b.x)), ..full.clone() }
        };
        anim("aviso", "Aviso rojo: aparece creciendo con un pelín de rebote y late al cambiar el número (antes salía de golpe)", 60, &[0, 3, 6, 9, 12, 18, 30, 38, 44, 59], false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // Abrir una app: salta y su punto se enciende fundiéndose
    {
        let h = model::Hops::launch(0.0);
        let mut d = 0.0f32;
        let mut f = |_k: usize, t: f32| {
            model::approach(&mut d, 1.0, dt, 0.10);
            St { hops: h.height(t).map(|y| vec![(notepad, y)]).unwrap_or_default(), dot_a: Some((notepad, d)), ..full.clone() }
        };
        anim("abrir", "Abrir una app: salta mientras arranca y su punto se enciende fundiéndose (antes aparecía de golpe)", 80, &picks(80, 8), false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // Soltar un archivo en una app: el resalte y un latido al recogerlo
    {
        let (mut well, mut bump) = (0.0f32, Spring::at(0.0));
        let mut f = |k: usize, _t: f32| {
            let over = k < 20;
            if k == 20 { bump.v = 3.9; }
            model::approach(&mut well, if over { 1.0 } else { 0.0 }, dt, if over { 0.04 } else { 0.08 });
            bump.step(0.0, dt, model::springs::BUMP.0, model::springs::BUMP.1);
            St { mouse: Some(cx_of(notepad)), amount: MAG, target: (well > 0.01).then_some(notepad), bump: Some((notepad, bump.x)), tip: over.then_some((notepad, 1.0)), ..full.clone() }
        };
        anim("soltar", "Soltar un archivo en una app: resalte, y al soltarlo el icono late (antes no reaccionaba)", 64, &[0, 6, 16, 20, 24, 27, 30, 36, 44, 63], false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // La tarjeta se abre: sube unos píxeles mientras se funde y las miniaturas entran escalonadas
    for (name, light, back, clear) in [("vista_abre", false, Back::Wall, false), ("vista_abre_transparente", true, Back::Light, true)] {
        let end = rest_card(explorer, &wins3, cx_of(explorer), None);
        let lay = model::card_layout(&aspects(&wins3), CW - 16.0);
        let mut by = Spring::at(end.by + RISE_DEMO);
        let mut alpha = 0.0f32;
        let mut mv: Vec<TileMoveDemo> = lay.tiles.iter().enumerate().map(|(k, t)| {
            let aspect = (t.plate[3] - t.plate[1]) / (t.plate[2] - t.plate[0]);
            (model::TileMove::new(model::tile_anchor(t, &lay), aspect, model::TILE_FROM, k as f32 * model::TILE_STAGGER), *t)
        }).collect();
        let mut f = |_k: usize, _t: f32| {
            by.step(end.by, dt, model::springs::CARD.0, model::springs::CARD.1);
            model::approach(&mut alpha, 1.0, dt, 0.07);
            for (m, t) in &mut mv { m.step(model::tile_anchor(t, &lay), true, dt, false); }
            let tiles = mv.iter().zip(&wins3).map(|((m, t), w)| { let (x, y, ww) = m.at(); (model::tile_at(t, x, y, ww), m.alpha, w.0, w.1, w.2, 0.0, 0.0) }).collect();
            St { mouse: Some(cx_of(explorer)), amount: MAG, cardv: Some(CardAnim { by: by.x, alpha, tiles, ..end.clone() }), ..full.clone() }
        };
        let label = if clear { "Vista previa al abrirse, estilo transparente: sube 6 px mientras se funde y las miniaturas entran escalonadas" } else { "Vista previa al abrirse: sube 6 px mientras se funde y las miniaturas entran escalonadas (antes, todas de golpe con la tarjeta)" };
        anim(name, label, 40, &picks(40, 4), light, back, clear, &mut f, &mut rows, fails);
    }
    // De una app a otra: la tarjeta viaja y cambia de tamaño; lo de antes se funde mientras entra lo nuevo
    {
        let a = rest_card(explorer, &wins3, cx_of(explorer), None);
        let lay3 = model::card_layout(&aspects(&wins3), CW - 16.0);
        let lay1 = model::card_layout(&aspects(&wins1), CW - 16.0);
        let (bx, bb) = card_place(term, &lay1, cx_of(term));
        let (mut cx, mut by, mut w, mut h) = (Spring::at(a.cx), Spring::at(a.by), Spring::at(a.w), Spring::at(a.h));
        let mut old: Vec<TileMoveDemo> = lay3.tiles.iter().map(|t| { let mut m = model::TileMove::new(model::tile_anchor(t, &lay3), 1.0, 1.0, 0.0); m.alpha = 1.0; (m, *t) }).collect();
        let t1 = lay1.tiles[0];
        let mut new = model::TileMove::new(model::tile_anchor(&t1, &lay1), (t1.plate[3] - t1.plate[1]) / (t1.plate[2] - t1.plate[0]), model::TILE_FROM, 0.05);
        let mut f = |_k: usize, t: f32| {
            let mx = cx_of(explorer) + (cx_of(term) - cx_of(explorer)) * model::smooth((t / 0.1).min(1.0));
            for (sp, to) in [(&mut cx, bx), (&mut by, bb), (&mut w, lay1.w), (&mut h, lay1.h)] { sp.step(to, dt, model::springs::CARD.0, model::springs::CARD.1); }
            for (m, tt) in &mut old { let at = m.at(); m.step(at, false, dt, false); let _ = tt; }
            new.step(model::tile_anchor(&t1, &lay1), true, dt, false);
            let mut tiles: Vec<_> = old.iter().zip(&wins3).map(|((m, t), wn)| { let (x, y, ww) = m.at(); (model::tile_at(t, x, y, ww), m.alpha, wn.0, wn.1, wn.2, 0.0, 0.0) }).collect();
            let (x, y, ww) = new.at();
            tiles.push((model::tile_at(&t1, x, y, ww), new.alpha, wins1[0].0, true, 1, 0.0, 0.0));
            St { mouse: Some(mx), amount: MAG, cardv: Some(CardAnim { cx: cx.x, by: by.x, w: w.x, h: h.x, alpha: 1.0, item: term, tiles }), ..full.clone() }
        };
        anim("vista_cambia", "Vista previa de una app a otra: la tarjeta viaja y encoge con muelle; lo de antes se funde mientras entra lo nuevo (antes desaparecía de golpe)", 48, &picks(48, 5), false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // Cerrar una ventana con la ×: se encoge y se va, la de la derecha se recoloca y la tarjeta encoge
    {
        let a = rest_card(explorer, &wins3, cx_of(explorer), None);
        let lay3 = model::card_layout(&aspects(&wins3), CW - 16.0);
        let lay2 = model::card_layout(&aspects(&wins2), CW - 16.0);
        let (bx, bb) = card_place(explorer, &lay2, cx_of(explorer));
        let (mut cx, mut by, mut w, mut h) = (Spring::at(a.cx), Spring::at(a.by), Spring::at(a.w), Spring::at(a.h));
        let mk = |t: &model::CardTile| { let mut m = model::TileMove::new(model::tile_anchor(t, &lay3), 1.0, 1.0, 0.0); m.alpha = 1.0; m };
        let mut keep: Vec<(model::TileMove, model::CardTile, model::CardTile, (&'static str, bool, u8))> = vec![(mk(&lay3.tiles[0]), lay3.tiles[0], lay2.tiles[0], wins3[0]), (mk(&lay3.tiles[2]), lay3.tiles[2], lay2.tiles[1], wins3[2])];
        let mut gone = mk(&lay3.tiles[1]);
        let g_to = { let t = lay3.tiles[1]; model::tile_scaled(gone.at(), (t.plate[3] - t.plate[1]) / (t.plate[2] - t.plate[0]), 0.9) };
        let mut close = 1.0f32;
        let mut f = |k: usize, _t: f32| {
            let started = k >= 6;
            if started {
                for (sp, to) in [(&mut cx, bx), (&mut by, bb), (&mut w, lay2.w), (&mut h, lay2.h)] { sp.step(to, dt, model::springs::CARD.0, model::springs::CARD.1); }
                for (m, _, to, _) in &mut keep { m.step(model::tile_anchor(to, &lay2), true, dt, false); }
                gone.step(g_to, false, dt, false);
                model::approach(&mut close, 0.0, dt, 0.04);
            }
            let mut tiles: Vec<_> = vec![{ let (x, y, ww) = gone.at(); let t = lay3.tiles[1]; (model::tile_at(&t, x, y, ww), gone.alpha, wins3[1].0, wins3[1].1, wins3[1].2, close, close) }];
            for (m, from, _, wn) in &keep { let (x, y, ww) = m.at(); tiles.push((model::tile_at(from, x, y, ww), m.alpha, wn.0, wn.1, wn.2, 0.0, 0.0)); }
            St { mouse: Some(cx_of(explorer)), amount: MAG, cardv: Some(CardAnim { cx: cx.x, by: by.x, w: w.x, h: h.x, alpha: 1.0, item: explorer, tiles }), ..full.clone() }
        };
        anim("vista_cierra", "Cerrar una ventana con la ×: su miniatura se encoge y se va, la de al lado se recoloca y la tarjeta encoge, todo con el mismo muelle (antes, de golpe)", 52, &[0, 6, 9, 12, 16, 20, 26, 32, 40, 51], false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // Cambiar de estilo: de cristal a transparente con un fundido
    {
        let mut k = 0.0f32;
        let mx = cx_of(term);
        let card = rest_card(term, &wins1, mx, None);
        let mut f = |_i: usize, _t: f32| {
            model::approach(&mut k, 1.0, dt, 0.12);
            St { mouse: Some(mx), amount: MAG, clear_k: Some(k), cardv: Some(card.clone()), ..full.clone() }
        };
        anim("estilo", "Cambio de estilo en Ajustes: de Cristal a Transparente con un fundido (Dock y tarjeta a la vez)", 60, &[0, 6, 12, 18, 24, 32, 42, 59], false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    // La ocultación automática con la vuelta a medio camino (sin frenazo)
    {
        let mut sp = Spring::at(1.0);
        let mut f = |_k: usize, t: f32| {
            sp.step(if t < 0.16 { 0.0 } else { 1.0 }, dt, model::springs::SLIDE.0, model::springs::SLIDE.1);
            St { shown: sp.x.clamp(0.0, 1.0), ..St::default() }
        };
        anim("ocultar", "Ocultación automática que se da la vuelta a medio camino: con muelle, sin frenazo (antes la velocidad cambiaba de signo de golpe)", 72, &picks(72, 8), false, Back::Wall, false, &mut f, &mut rows, fails);
    }
    let _ = trash;
    montage(dc, rt, res, &rows, &format!("{dir}\\hoja_dock4.png"), 0.5);
}

type TileMoveDemo = (model::TileMove, model::CardTile);
/// Lo que sube la tarjeta al aparecer, en DIP (en pantalla, `preview::RISE`).
const RISE_DEMO: f32 = 6.0;
