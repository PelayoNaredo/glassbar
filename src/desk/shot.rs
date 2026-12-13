//! Render fuera de pantalla de los widgets, para revisar cada combinación sin ventanas ni pantalla
//! (funciona con la sesión bloqueada). `MACBAR_WIDGETSHOT=<carpeta>` (con `MACBAR_DEMO=1`) pinta cada
//! widget × diseño × tamaño admitido sobre el trozo real de fondo de pantalla que tendría detrás, deja
//! correr las animaciones de entrada y guarda `<carpeta>\<widget>_<diseño>_<tamaño>.png`, una hoja por
//! widget (`hoja_<widget>.png`) y un resumen con un tamaño de cada diseño (`resumen.png`). Sale al acabar.
//!
//! Pasadas (variables opcionales):
//! - `MACBAR_WIDGETSHOT_TINTA=oscura`: tinta oscura (la de los fondos claros; va sobre un fondo claro
//!   liso salvo con `MACBAR_WIDGETSHOT_FONDO=real`; `=claro` pone ese fondo también con tinta clara).
//! - `MACBAR_WIDGETSHOT_IDIOMA=en`: en inglés.
//! - `MACBAR_WIDGETSHOT_ESTILO=tarjeta`: estilo tarjeta en vez de flotante.
//! - `MACBAR_WIDGETSHOT_VACIO=1`: estados vacíos (nada sonando, sin fechas, sin proyectos, sin
//!   previsión, sin red en Bolsa y Noticias).
//! - `MACBAR_WIDGETSHOT_SOLO=tiempo,musica`: solo esos widgets.
//! - `MACBAR_WIDGETSHOT_SIN_FOTOS=1`: Noticias sin fotos (solo los iconos de los medios, como con Google
//!   Noticias); `MACBAR_WIDGETSHOT_CRUZ=0.6`: Bolsa con el ratón sobre la gráfica grande, a ese punto
//!   del ancho (la cruz con el precio y la hora); `MACBAR_WIDGETSHOT_BOLSA=AAPL`: ese valor en la gráfica
//!   grande (en la demo, AAPL está en preapertura y BTC-USD es cripto, a 24 h).
//! - `MACBAR_REDUCED=1`: «Reducir movimiento».
//! - `MACBAR_WIDGETSHOT_REJILLA=<etiqueta>`: en vez de cada widget, escritorios enteros a 100/125/150/175 %
//!   con guías que miden en píxeles los huecos entre widgets y los márgenes: «Ordenar widgets» con lo
//!   justo (`ordenar_…`) y con toda la pantalla (`ordenar_toda_…`), y una muestra de tamaños soltados
//!   con el imán en la rejilla (`muestra_…`); `<nombre>_<etiqueta>_<escala>.png` y las medidas en
//!   `rejilla_<etiqueta>.txt`. Estilo tarjeta salvo `MACBAR_WIDGETSHOT_ESTILO=flotante`.
//!
//! - `MACBAR_WIDGETSHOT_PILA=tiempo,calendario,musica`: una pila de widgets (ver `pila.rs`) del tamaño
//!   `MACBAR_WIDGETSHOT_PILA_TAM` (Grande si no se dice): `pila_<n>.png` con cada uno delante y sus puntos,
//!   `pila_cambio.png` a mitad del deslizamiento del primero al segundo, y la hoja `hoja_pila.png`.
//!
//! - `MACBAR_WIDGETSHOT_ESCRITORIO=1`: un escritorio limpio para la web: Sistema y Proyectos, Música y
//!   Tiempo, Móvil, Calendario y Almacenamiento en su sitio sobre el fondo de pantalla real de un monitor
//!   de 2600×1320 a 150 %, sin guías ni rótulos y con la franja de la barra (30 DIP) libre arriba (la
//!   barra no se pinta). Guarda `escritorio.png` (a tamaño real) y `escritorio_1600.png` (1600×812).
//!   Flotante salvo `MACBAR_WIDGETSHOT_ESTILO=tarjeta`; con `MACBAR_WIDGETSHOT_IDIOMA=en`, en inglés.
//!   La hora va fija a las 9:41 (`desk::local_now`) y, como en todas las capturas, Proyectos no enseña su pista
//!   («Clic derecho: más opciones»).
//!
//! Nunca escribe widgets.ini (ni lo lee: cada widget sale con lo de por defecto), no crea ventanas y es
//! un proceso aparte del Glassbar que esté abierto (se atiende antes del candado de instancia única).

use super::*;
use windows::core::Interface;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;

/// Escala del monitor con la que se pinta (150 %, la del monitor de referencia).
const DPI_SCALE: f32 = 1.5;
/// Segundos de animación que se dejan correr antes de guardar (las entradas acaban antes de 1,5 s).
const T_END: f32 = 2.4;
const DT: f32 = 1.0 / 30.0;

/// Una captura ya hecha: widget, diseño, tamaño, medidas y píxeles BGRA premultiplicados (opacos).
struct Shot { k: Kind, v: usize, s: Sz, w: u32, h: u32, px: Vec<u8> }

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| match c { 'á' => 'a', 'é' => 'e', 'í' => 'i', 'ó' => 'o', 'ú' => 'u', 'ñ' => 'n', c => c }).filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// Nombre del fichero de una combinación (sin carpeta).
fn file_name(k: Kind, v: usize, s: Sz) -> String { format!("{}_{}_{}.png", k.key(), slug(variants(k)[v]), s.key()) }

/// Ejecuta el render y devuelve el código de salida del proceso.
pub fn run(dir: &str) -> i32 {
    SHOT.store(true, Ordering::Relaxed);
    let _ = std::fs::create_dir_all(dir);
    let env = |k: &str| std::env::var(k).unwrap_or_default().to_lowercase();
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    profiles::load_accent();
    i18n::force_codigo(&env("MACBAR_WIDGETSHOT_IDIOMA"));
    let fl = env("MACBAR_WIDGETSHOT_ESTILO") != "tarjeta";
    FLOAT.store(fl as i8, Ordering::Relaxed);
    let ink = if env("MACBAR_WIDGETSHOT_TINTA") == "oscura" { 1.0 } else { 0.0 };
    INK_MODE.store(if ink > 0.5 { 1 } else { 2 }, Ordering::Relaxed);
    // La tinta oscura es la de los fondos claros: con ella, fondo claro liso (o MACBAR_WIDGETSHOT_FONDO=real)
    let plain = match env("MACBAR_WIDGETSHOT_FONDO").as_str() { "real" => false, "claro" => true, _ => ink > 0.5 };
    if plain { fondo::set_shot_plain(Some([222, 226, 232])); }
    let solo: Vec<String> = env("MACBAR_WIDGETSHOT_SOLO").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    // Tamaños y diseños solo en memoria (nunca desde ni hacia widgets.ini)
    *SZ.lock().unwrap() = Some(HashMap::new());
    *VARIANT.lock().unwrap() = Some(HashMap::new());
    // El escritorio limpio va a las 9:41 (antes de `seed`: la previsión por horas empieza en la hora de ahora)
    set_shot_941(std::env::var_os("MACBAR_WIDGETSHOT_ESCRITORIO").is_some());
    seed();

    let Some((dc, _dev)) = device() else { log(dir, "sin dispositivo de Direct2D"); return 2 };
    let rt: ID2D1RenderTarget = dc.cast().unwrap();
    let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap() };
    let (f, d) = fonts(&dw);
    let px_s = DPI_SCALE * ZOOM;
    let mon = primary_monitor();
    let kinds: Vec<Kind> = ALL.iter().copied().filter(|k| solo.is_empty() || solo.iter().any(|s| s == k.key())).collect();
    if let Ok(tag) = std::env::var("MACBAR_WIDGETSHOT_REJILLA") { return rejilla(&dc, &rt, &dw, &f, &d, dir, &tag, ink); }
    if std::env::var_os("MACBAR_WIDGETSHOT_ESCRITORIO").is_some() { return escritorio(&dc, &rt, &dw, &f, &d, dir, fl, ink); }
    if std::env::var_os("MACBAR_WIDGETSHOT_GALERIA").is_some() {
        // Para la galería de widgets: uno por widget (su primer diseño, a su tamaño de siempre) como <clave>.png
        // y «listo» al acabar (lo espera la galería)
        for k in &kinds { let s = nearest(legacy_size(*k, 0), sizes(*k, 0)); let _ = render(&dc, &rt, &dw, &f, &d, *k, 0, s, px_s, mon, fl, ink, 0.2, None); }
        std::thread::sleep(Duration::from_millis(2500));
        for k in &kinds {
            let s = nearest(legacy_size(*k, 0), sizes(*k, 0));
            if let Some(sh) = render(&dc, &rt, &dw, &f, &d, *k, 0, s, px_s, mon, fl, ink, T_END, None) { let _ = save_png(&format!("{dir}\\{}.png", k.key()), sh.w, sh.h, &sh.px); }
        }
        let _ = std::fs::write(format!("{dir}\\listo"), "");
        return 0;
    }
    if let Ok(spec) = std::env::var("MACBAR_WIDGETSHOT_PILA") { return pila(&dc, &rt, &dw, &f, &d, dir, &spec, px_s, mon, fl, ink); }

    // Primera vuelta: cada widget se crea y se pinta una vez, así arrancan sus datos (fotos, móvil, bolsa,
    // noticias, cola…) y les da tiempo a llegar antes de las capturas de verdad
    for k in &kinds {
        if let Some((v, s)) = (0..variants(*k).len()).find_map(|v| sizes(*k, v).first().map(|s| (v, *s))) {
            let _ = render(&dc, &rt, &dw, &f, &d, *k, v, s, px_s, mon, fl, ink, 0.2, None);
        }
    }
    std::thread::sleep(Duration::from_millis(3000));

    let mut shots: Vec<Shot> = Vec::new();
    let mut fails = Vec::new();
    for k in &kinds {
        for v in 0..variants(*k).len() {
            for s in sizes(*k, v) {
                match render(&dc, &rt, &dw, &f, &d, *k, v, *s, px_s, mon, fl, ink, T_END, None) {
                    Some(sh) => {
                        if save_png(&format!("{dir}\\{}", file_name(*k, v, *s)), sh.w, sh.h, &sh.px).is_none() { fails.push(file_name(*k, v, *s)); }
                        shots.push(sh);
                    }
                    None => fails.push(file_name(*k, v, *s)),
                }
            }
        }
    }
    // Hojas: una por widget (cada diseño en una fila) y el resumen
    for k in &kinds {
        let mine: Vec<&Shot> = shots.iter().filter(|s| s.k == *k).collect();
        sheet(&dc, &rt, &dw, &mine, 1.0, &format!("{dir}\\hoja_{}.png", k.key()));
    }
    let rep: Vec<&Shot> = shots.iter().filter(|sh| sh.s == nearest(legacy_size(sh.k, sh.v), sizes(sh.k, sh.v))).collect();
    sheet(&dc, &rt, &dw, &rep, 0.6, &format!("{dir}\\resumen.png"));
    log(dir, &format!("{} capturas; fallos: {}", shots.len(), if fails.is_empty() { "ninguno".to_string() } else { fails.join(", ") }));
    if fails.is_empty() { 0 } else { 1 }
}

fn log(dir: &str, s: &str) { let _ = std::fs::write(format!("{dir}\\widgetshot.txt"), format!("{s}\n")); }

/// Datos de la demo que en Glassbar llegan por otros hilos de la barra (canción y previsión del tiempo).
fn seed() {
    deskdata::start();
    crate::demo_media();
    if shot_empty() {
        // Nada sonando y sin previsión (la temperatura de ahora sí, como cuando la previsión falla)
        *crate::MEDIA.lock().unwrap() = None;
        *crate::TIMELINE.lock().unwrap() = None;
        deskdata::QUEUE.lock().unwrap().clear();
        return;
    }
    let now = local_now();
    let h0 = now.wHour as u32;
    // A las 9:41 (escritorio limpio) es de día: sol en vez de luna en el tiempo de ahora
    if now.wHour == 9 && now.wMinute == 41 { if let Some(w) = crate::WEATHER.lock().unwrap().as_mut() { w.is_day = true; } }
    let hours: Vec<(u32, f32, i32, bool)> = (0..25).map(|i| {
        let h = (h0 + i) % 24;
        let temp = 13.0 + 6.0 * (((h as f32 - 9.0) / 24.0) * std::f32::consts::TAU).sin();
        let code = [0, 0, 1, 2, 3, 3, 61, 61, 2, 1, 0, 0][(i as usize / 2) % 12];
        (h, temp, code, (8..18).contains(&h))
    }).collect();
    let rain = (0..25).map(|i| [0.0, 5.0, 10.0, 20.0, 45.0, 70.0, 60.0, 30.0, 10.0, 0.0][(i / 3) % 10]).collect();
    let dow = now.wDayOfWeek as u32;
    let days = (0..6).map(|i| ((dow + i) % 7, [0, 2, 61, 3, 1, 0][i as usize], 9.0 + i as f32 * 0.5, 18.0 - (i % 3) as f32)).collect();
    *weather::FORECAST.lock().unwrap() = Some(weather::Forecast { hours, days, rain, sun: Some(("08:12".into(), "17:53".into())), uv: Some(2.0), aire: Some(24.0), lluvia15: Vec::new(), at: Instant::now() });
}

/// Direct3D (por hardware o, si no hay, WARP por CPU) y un contexto de Direct2D sobre él: el mismo
/// camino que en pantalla, así funcionan los efectos de los cristales (DisplacementMap).
pub(crate) fn device() -> Option<(ID2D1DeviceContext, ID2D1Device)> {
    unsafe {
        let mut d3d: Option<ID3D11Device> = None;
        let mut ok = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_ok();
        if !ok { ok = D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_ok(); }
        if !ok { return None; }
        let dxgi: IDXGIDevice = d3d?.cast().ok()?;
        let f1 = D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let dev = f1.CreateDevice(&dxgi).ok()?;
        let dc = dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE).ok()?;
        dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        Some((dc, dev))
    }
}

/// Monitor principal (píxeles): ahí «está» el widget, arriba a la derecha como los de por defecto.
pub(crate) fn primary_monitor() -> fondo::R {
    unsafe {
        let hm = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(hm, &mut mi);
        let m = mi.rcMonitor;
        if m.right > m.left { (m.left, m.top, m.right - m.left, m.bottom - m.top) } else { (0, 0, 2560, 1440) }
    }
}

pub(crate) fn bitmap(dc: &ID2D1DeviceContext, w: u32, h: u32, dpi: f32, opts: D2D1_BITMAP_OPTIONS) -> Option<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: dpi, dpiY: dpi, bitmapOptions: opts, colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe { dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &props).ok() }
}

/// Píxeles del lienzo (copiados a una imagen legible por la CPU).
pub(crate) fn read_back(dc: &ID2D1DeviceContext, src: &ID2D1Bitmap1, w: u32, h: u32) -> Option<Vec<u8>> {
    unsafe {
        let cpu = bitmap(dc, w, h, 96.0, D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
        cpu.CopyFromBitmap(None, src, None).ok()?;
        let m = cpu.Map(D2D1_MAP_OPTIONS_READ).ok()?;
        let mut out = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts(m.bits.add(y * m.pitch as usize), w as usize * 4);
            out[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(row);
        }
        let _ = cpu.Unmap();
        Some(out)
    }
}

/// Pinta una combinación dejando correr `t_end` segundos de animación y devuelve sus píxeles.
#[allow(clippy::too_many_arguments)]
fn render(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, f: &popup::Fonts, d: &DFonts, k: Kind, v: usize, s: Sz, px_s: f32, mon: fondo::R, fl: bool, ink: f32, t_end: f32, at: Option<RECT>) -> Option<Shot> {
    // Las fotos llegan de una en una (el montón de polaroids se llena con los segundos): más rato
    let t_end = if k == Kind::Photos && t_end > 1.0 { t_end.max(9.0) } else { t_end };
    VARIANT.lock().unwrap().as_mut()?.insert(k.key(), v);
    SZ.lock().unwrap().as_mut()?.insert(k.key(), s);
    // Medidas de la rejilla a esta escala (las mismas que tendría su ventana)
    set_px_scale(k, px_s);
    let mut w = deskw::new(k);
    RESPONSIVE[k as usize].store(w.layouts(), Ordering::Relaxed);
    let (dims, ldims) = (size(k), layout_size(k));
    let (pw, ph) = match at { Some(r) => ((r.right - r.left) as u32, (r.bottom - r.top) as u32), None => ((dims.0 * px_s).round() as u32, (dims.1 * px_s).round() as u32) };
    // La ventana imaginaria: la que se pide o, si no, arriba a la derecha del monitor, con el margen de los de por defecto
    let m = (28.0 * px_s) as i32;
    let win = match at { Some(r) => (r.left, r.top, pw as i32, ph as i32), None => ((mon.0 + mon.2 - m - pw as i32).max(mon.0), mon.1 + m + (40.0 * px_s) as i32, pw as i32, ph as i32) };
    fondo::set_shot_window(Some((win, mon)));
    let target = bitmap(dc, pw, ph, 96.0 * px_s, D2D1_BITMAP_OPTIONS_TARGET)?;
    let cache = RefCell::new(Caches::default());
    let lcache = RefCell::new(Caches::default());
    let (fk, fox, foy) = fit(dims, ldims);
    let fit_m = windows_numerics::Matrix3x2 { M11: fk, M12: 0.0, M21: 0.0, M22: fk, M31: fox, M32: foy };
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * px_s, 96.0 * px_s);
        let layer = if w.layered() { rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: ldims.0, height: ldims.1 }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok() } else { None };
        let started = Instant::now();
        let (mut t, mut next_tick) = (0.0f32, 0.0f32);
        loop {
            if t >= next_tick { w.tick(); next_tick += 1.0; }
            // Capa fija (como en pantalla: se pinta aparte y se pega)
            if let Some(l) = &layer {
                let brt: &ID2D1RenderTarget = l;
                brt.BeginDraw();
                brt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                let p2 = Painter { rt: brt, dw, cache: &lcache, h: 100.0, s: px_s };
                let mut ui2 = make_ui(p2, brt, f, ldims.0, px_s, HashMap::new(), None, fl, ink);
                w.paint(&mut ui2, d, t, DT);
                drop(ui2);
                let _ = brt.EndDraw(None, None);
            }
            let p = Painter { rt, dw, cache: &cache, h: 100.0, s: px_s };
            let mut ui = make_ui(p, rt, f, ldims.0, px_s, HashMap::new(), None, fl, ink);
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            // Lo de detrás: el fondo de pantalla real bajo ese sitio
            if let Some((b, _)) = fondo::under(&ui) { rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, dims.0, dims.1)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            if !fl { draw_card(&ui, [0.0, 0.0, dims.0, dims.1], ink); }
            rt.SetTransform(&fit_m);
            if let Some(l) = &layer {
                if let Ok(bmp) = l.GetBitmap() { rt.DrawBitmap(&bmp, Some(&rect(0.0, 0.0, ldims.0, ldims.1)), 1.0, if fk == 1.0 { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }, None); }
                w.paint_live(&mut ui, d, t, DT);
            } else {
                w.paint(&mut ui, d, t, DT);
            }
            rt.SetTransform(&popup::IDENTITY);
            drop(ui);
            if rt.EndDraw(None, None).is_err() { fondo::set_shot_window(None); return None; }
            if t >= t_end { break; }
            t += DT;
            // Lo que se anima con el reloj de verdad (textos que ruedan, cargas en otros hilos) también avanza
            let want = Duration::from_secs_f32(t * 0.5);
            if let Some(rest) = want.checked_sub(started.elapsed()) { std::thread::sleep(rest); }
        }
        fondo::set_shot_window(None);
        dc.SetTarget(None);
        let px = read_back(dc, &target, pw, ph)?;
        Some(Shot { k, v, s, w: pw, h: ph, px })
    }
}

/// Guarda BGRA opaco como PNG.
pub(crate) fn save_png(path: &str, w: u32, h: u32, px: &[u8]) -> Option<()> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0).ok()?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut fe: Option<IWICBitmapFrameEncode> = None;
        let mut props = None;
        enc.CreateNewFrame(&mut fe, &mut props).ok()?;
        let fe = fe?;
        fe.Initialize(props.as_ref()).ok()?;
        fe.SetSize(w, h).ok()?;
        let mut pf = GUID_WICPixelFormat32bppBGRA;
        fe.SetPixelFormat(&mut pf).ok()?;
        fe.WritePixels(h, w * 4, px).ok()?;
        fe.Commit().ok()?;
        enc.Commit().ok()?;
        Some(())
    }
}

/// Hoja de contactos: cada diseño en una fila (que salta de línea si no cabe), con su rótulo encima,
/// a la escala `k` de las capturas.
fn sheet(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, shots: &[&Shot], k: f32, path: &str) {
    if shots.is_empty() { return; }
    const MAX_W: f32 = 2400.0;
    const GAP: f32 = 24.0;
    const LBL: f32 = 30.0;
    // Colocación: (índice, x, y) y medidas totales
    let mut place = Vec::new();
    let (mut x, mut y, mut row_h, mut total_w) = (GAP, GAP, 0.0f32, 0.0f32);
    let mut prev: Option<(Kind, usize)> = None;
    for (i, sh) in shots.iter().enumerate() {
        // (el hueco nunca más estrecho que su rótulo)
        let (w, h) = ((sh.w as f32 * k).max(360.0), sh.h as f32 * k);
        let new_row = prev.is_some_and(|p| p != (sh.k, sh.v)) && k >= 1.0;
        if (new_row || x + w > MAX_W) && x > GAP { x = GAP; y += row_h + GAP; row_h = 0.0; }
        place.push((i, x, y));
        x += w + GAP;
        total_w = total_w.max(x);
        row_h = row_h.max(h + LBL);
        prev = Some((sh.k, sh.v));
    }
    let (tw, th) = (total_w.ceil() as u32, (y + row_h + GAP).ceil() as u32);
    let Some(target) = bitmap(dc, tw, th, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return };
    let fmt = make_format(dw, FONT, 17.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.11, 0.11, 0.12, 1.0)));
        let white = rt.CreateSolidColorBrush(&rgba(0.92, 0.92, 0.94, 1.0), None).ok();
        for (i, x, y) in place {
            let sh = shots[i];
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let Ok(b) = rt.CreateBitmap(D2D_SIZE_U { width: sh.w, height: sh.h }, Some(sh.px.as_ptr() as _), sh.w * 4, &props) else { continue };
            let lbl: Vec<u16> = format!("{} · {} · {}", sh.k.key(), variants(sh.k)[sh.v], sh.s.name()).encode_utf16().collect();
            if let Some(br) = &white { rt.DrawText(&lbl, &fmt, &rect(x, y, x + 1200.0, y + LBL), br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            rt.DrawBitmap(&b, Some(&rect(x, y + LBL, x + sh.w as f32 * k, y + LBL + sh.h as f32 * k)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        if rt.EndDraw(None, None).is_err() { return; }
        dc.SetTarget(None);
        if let Some(px) = read_back(dc, &target, tw, th) { let _ = save_png(path, tw, th, &px); }
    }
}

// ---------------------------------------------------------------- pila (`MACBAR_WIDGETSHOT_PILA`)
/// Una pila de widgets: cada uno delante (con sus puntos) y a mitad del cambio del primero al segundo.
#[allow(clippy::too_many_arguments)]
fn pila(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, f: &popup::Fonts, d: &DFonts, dir: &str, spec: &str, px_s: f32, mon: fondo::R, fl: bool, ink: f32) -> i32 {
    let s = std::env::var("MACBAR_WIDGETSHOT_PILA_TAM").ok().and_then(|v| Sz::from_key(&v)).unwrap_or(Sz::Grande);
    // Los que admiten ese tamaño (con su primer diseño que lo admita), sin repetir
    let (mut kinds, mut vs) = (Vec::new(), Vec::new());
    for key in spec.split(',') {
        let Some(k) = ALL.iter().copied().find(|k| k.key() == key.trim()) else { continue };
        if let Some(v) = compatible_variants(k, s).first() { if !kinds.contains(&k) { kinds.push(k); vs.push(*v); } }
    }
    if kinds.len() < 2 { log(dir, "MACBAR_WIDGETSHOT_PILA: hacen falta dos widgets que admitan ese tamaño"); return 2; }
    // Como en la pasada normal: cada uno se pinta una vez y se espera a sus datos
    for (k, v) in kinds.iter().zip(&vs) { let _ = render(dc, rt, dw, f, d, *k, *v, s, px_s, mon, fl, ink, 0.2, None); }
    std::thread::sleep(Duration::from_millis(3000));
    let (mut shots, mut fails) = (Vec::new(), Vec::new());
    let mut out = |name: String, sh: Option<Shot>| match sh {
        Some(sh) => { if save_png(&format!("{dir}\\{name}.png"), sh.w, sh.h, &sh.px).is_none() { fails.push(name); } shots.push(sh); }
        None => fails.push(name),
    };
    for i in 0..kinds.len() { out(format!("pila_{}", i + 1), render_stack(dc, rt, dw, f, d, &kinds, &vs, s, i, None, px_s, mon, fl, ink)); }
    out("pila_cambio".into(), render_stack(dc, rt, dw, f, d, &kinds, &vs, s, 0, Some((1, 0.45)), px_s, mon, fl, ink));
    let refs: Vec<&Shot> = shots.iter().collect();
    sheet(dc, rt, dw, &refs, 0.75, &format!("{dir}\\hoja_pila.png"));
    log(dir, &format!("{} capturas de la pila; fallos: {}", shots.len(), if fails.is_empty() { "ninguno".to_string() } else { fails.join(", ") }));
    if fails.is_empty() { 0 } else { 1 }
}

/// Pinta la pila `kinds` (todos del tamaño `s`, con los diseños `vs`) con `front` delante y sus puntos; con
/// `change = Some((to, k))`, quieta a mitad del deslizamiento hacia `to` (`k` de 0 a 1), como en pantalla.
#[allow(clippy::too_many_arguments)]
fn render_stack(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, f: &popup::Fonts, d: &DFonts, kinds: &[Kind], vs: &[usize], s: Sz, front: usize, change: Option<(usize, f32)>, px_s: f32, mon: fondo::R, fl: bool, ink: f32) -> Option<Shot> {
    for (k, v) in kinds.iter().zip(vs) {
        VARIANT.lock().unwrap().as_mut()?.insert(k.key(), *v);
        SZ.lock().unwrap().as_mut()?.insert(k.key(), s);
        set_px_scale(*k, px_s);
    }
    let dims = size(kinds[front]);
    let (pw, ph) = ((dims.0 * px_s).round() as u32, (dims.1 * px_s).round() as u32);
    let m = (28.0 * px_s) as i32;
    let win = ((mon.0 + mon.2 - m - pw as i32).max(mon.0), mon.1 + m + (40.0 * px_s) as i32, pw as i32, ph as i32);
    fondo::set_shot_window(Some((win, mon)));
    let target = bitmap(dc, pw, ph, 96.0 * px_s, D2D1_BITMAP_OPTIONS_TARGET)?;
    // Los que se ven: (índice, desplazamiento vertical, opacidad)
    let draw: Vec<(usize, f32, f32)> = match change {
        Some((to, k)) => {
            let dir = if to > front { 1.0 } else { -1.0 };
            let (a, aa) = pila::slide(k, dir, dims.1, false);
            let (b, ba) = pila::slide(k, dir, dims.1, true);
            vec![(front, a, aa), (to, b, ba)]
        }
        None => vec![(front, 0.0, 1.0)],
    };
    let dot_pos = match change { Some((to, k)) => front as f32 + (to as f32 - front as f32) * pila::ease(k), None => front as f32 };
    struct One { w: Box<dyn deskw::Widget>, layer: Option<ID2D1BitmapRenderTarget>, cache: RefCell<Caches>, lcache: RefCell<Caches>, ldims: (f32, f32), dy: f32, a: f32 }
    let mut ones: Vec<One> = draw.iter().map(|(i, dy, a)| {
        let k = kinds[*i];
        let w = deskw::new(k);
        RESPONSIVE[k as usize].store(w.layouts(), Ordering::Relaxed);
        let ldims = layout_size(k);
        let layer = if w.layered() { unsafe { rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: ldims.0, height: ldims.1 }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok() } } else { None };
        One { w, layer, cache: RefCell::new(Caches::default()), lcache: RefCell::new(Caches::default()), ldims, dy: *dy, a: *a }
    }).collect();
    let dcache = RefCell::new(Caches::default());
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * px_s, 96.0 * px_s);
        let started = Instant::now();
        let (mut t, mut next_tick) = (0.0f32, 0.0f32);
        loop {
            let tick = t >= next_tick;
            if tick { next_tick += 1.0; }
            for o in ones.iter_mut() {
                if tick { o.w.tick(); }
                if let Some(l) = &o.layer {
                    let brt: &ID2D1RenderTarget = l;
                    brt.BeginDraw();
                    brt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                    let p2 = Painter { rt: brt, dw, cache: &o.lcache, h: 100.0, s: px_s };
                    let mut ui2 = make_ui(p2, brt, f, o.ldims.0, px_s, HashMap::new(), None, fl, ink);
                    o.w.paint(&mut ui2, d, t, DT);
                    drop(ui2);
                    let _ = brt.EndDraw(None, None);
                }
            }
            rt.BeginDraw();
            rt.SetTransform(&popup::IDENTITY);
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            {
                let p = Painter { rt, dw, cache: &dcache, h: 100.0, s: px_s };
                let ui = make_ui(p, rt, f, dims.0, px_s, HashMap::new(), None, fl, ink);
                if let Some((b, _)) = fondo::under(&ui) { rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, dims.0, dims.1)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            }
            for o in ones.iter_mut() {
                let p = Painter { rt, dw, cache: &o.cache, h: 100.0, s: px_s };
                let mut ui = make_ui(p, rt, f, o.ldims.0, px_s, HashMap::new(), None, fl, ink);
                popup::push_alpha(rt, o.a);
                if !fl { draw_card(&ui, [0.0, o.dy, dims.0, dims.1], ink); }
                let (fk, fox, foy) = fit(dims, o.ldims);
                rt.SetTransform(&windows_numerics::Matrix3x2 { M11: fk, M12: 0.0, M21: 0.0, M22: fk, M31: fox, M32: foy + o.dy });
                if let Some(l) = &o.layer {
                    if let Ok(bmp) = l.GetBitmap() { rt.DrawBitmap(&bmp, Some(&rect(0.0, 0.0, o.ldims.0, o.ldims.1)), 1.0, if fk == 1.0 && o.dy == 0.0 { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR }, None); }
                    o.w.paint_live(&mut ui, d, t, DT);
                } else {
                    o.w.paint(&mut ui, d, t, DT);
                }
                rt.SetTransform(&popup::IDENTITY);
                rt.PopLayer();
                drop(ui);
            }
            {
                let p = Painter { rt, dw, cache: &dcache, h: 100.0, s: px_s };
                let ui = make_ui(p, rt, f, dims.0, px_s, HashMap::new(), None, fl, ink);
                pila::draw_dots(&ui, dims.0, dims.1, kinds.len(), dot_pos);
            }
            if rt.EndDraw(None, None).is_err() { fondo::set_shot_window(None); return None; }
            if t >= T_END { break; }
            t += DT;
            let want = Duration::from_secs_f32(t * 0.5);
            if let Some(rest) = want.checked_sub(started.elapsed()) { std::thread::sleep(rest); }
        }
        fondo::set_shot_window(None);
        dc.SetTarget(None);
        let px = read_back(dc, &target, pw, ph)?;
        Some(Shot { k: kinds[front], v: vs[front], s, w: pw, h: ph, px })
    }
}

// ---------------------------------------------------------------- rejilla (`MACBAR_WIDGETSHOT_REJILLA`)
/// Escalas y monitor (píxeles) de cada pasada: los típicos de cada escala.
const REJILLA_ESCALAS: [(u32, i32, i32); 4] = [(100, 1920, 1080), (125, 2560, 1440), (150, 2880, 1800), (175, 3840, 2160)];

/// Los que se ordenan: los que salen puestos en una instalación nueva y tres pequeños.
const ORDENAR: [Kind; 10] = [Kind::Calendar, Kind::Weather, Kind::Music, Kind::System, Kind::Storage, Kind::Projects, Kind::Phone, Kind::Clocks, Kind::Countdown, Kind::Todo];

/// Muestra soltada a mano con el imán (widget, tamaño, columna, fila): un Grande junto a dos Pequeños
/// apilados y un Alto, una Banda debajo que debe medir lo mismo que los tres juntos, un Mediano con dos
/// Pequeños y otra Banda.
const MUESTRA: [(Kind, Sz, u32, u32); 9] = [
    (Kind::Calendar, Sz::Grande, 0, 0), (Kind::Clocks, Sz::Pequeno, 2, 0), (Kind::Countdown, Sz::Pequeno, 2, 1),
    (Kind::Todo, Sz::Alto, 3, 0), (Kind::Music, Sz::Banda, 0, 2), (Kind::Weather, Sz::Mediano, 0, 3),
    (Kind::System, Sz::Pequeno, 2, 3), (Kind::Storage, Sz::Pequeno, 3, 3), (Kind::Stocks, Sz::Banda, 0, 4),
];

/// Un hueco medido entre dos widgets vecinos: (horizontal, píxeles, x0, y0, x1, y1 de la guía).
type Hueco = (bool, i32, i32, i32, i32, i32);

/// Huecos entre vecinos: a la derecha y debajo de cada widget, el más cercano que se solapa con él en el
/// otro eje (si queda a menos de `max` píxeles; más lejos ya no es un hueco entre widgets).
fn huecos(rs: &[RECT], max: i32) -> Vec<Hueco> {
    let mut out = Vec::new();
    for a in rs {
        let right = rs.iter().filter(|b| b.left >= a.right && b.top < a.bottom && a.top < b.bottom).min_by_key(|b| b.left - a.right);
        if let Some(b) = right.filter(|b| b.left - a.right <= max) {
            let (t, bo) = (a.top.max(b.top), a.bottom.min(b.bottom));
            out.push((true, b.left - a.right, a.right, (t + bo) / 2, b.left, (t + bo) / 2));
        }
        let below = rs.iter().filter(|b| b.top >= a.bottom && b.left < a.right && a.left < b.right).min_by_key(|b| b.top - a.bottom);
        if let Some(b) = below.filter(|b| b.top - a.bottom <= max) {
            let (l, ri) = (a.left.max(b.left), a.right.min(b.right));
            out.push((false, b.top - a.bottom, (l + ri) / 2, a.bottom, (l + ri) / 2, b.top));
        }
    }
    out
}

/// Valores distintos de una lista con cuántas veces sale cada uno («17 px ×6, 13 px ×2»).
fn recuento(v: &[i32]) -> String {
    let mut u: Vec<i32> = v.to_vec();
    u.sort();
    u.dedup();
    if u.is_empty() { return "—".into(); }
    u.iter().map(|x| format!("{x} px ×{}", v.iter().filter(|y| *y == x).count())).collect::<Vec<_>>().join(", ")
}

/// Bordes desalineados: pares de widgets cuyos bordes (izquierdo con izquierdo, derecho con derecho,
/// arriba con arriba, abajo con abajo) quedan a 1-6 px, es decir, que deberían coincidir y no coinciden.
fn desalineados(rs: &[RECT]) -> usize {
    let mut n = 0;
    for (i, a) in rs.iter().enumerate() {
        for b in &rs[i + 1..] {
            for d in [a.left - b.left, a.right - b.right, a.top - b.top, a.bottom - b.bottom] { if (1..=6).contains(&d.abs()) { n += 1; } }
        }
    }
    n
}

#[allow(clippy::too_many_arguments)]
fn rejilla(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, f: &popup::Fonts, d: &DFonts, dir: &str, tag: &str, ink: f32) -> i32 {
    let fl = std::env::var("MACBAR_WIDGETSHOT_ESTILO").is_ok_and(|v| v.eq_ignore_ascii_case("flotante"));
    FLOAT.store(fl as i8, Ordering::Relaxed);
    fondo::set_shot_plain(Some([44, 50, 60]));
    let tag = if tag.trim().is_empty() { "x".to_string() } else { slug(tag) };
    let mut txt = String::new();
    for (pct, mw, mh) in REJILLA_ESCALAS {
        let dpi = pct as f32 / 100.0;
        let s = dpi * ZOOM;
        let mon: fondo::R = (0, 0, mw, mh);
        // La barra arriba (reservada) y la de tareas abajo
        let wa = RECT { left: 0, top: (30.0 * dpi).round() as i32, right: mw, bottom: mh - (48.0 * dpi).round() as i32 };
        txt += &format!("== {pct} % (monitor {mw}×{mh}, área de trabajo x {}..{}, y {}..{})\n", wa.left, wa.right, wa.top, wa.bottom);
        // 1) «Ordenar widgets» (anclaje arriba a la izquierda) con lo justo y con toda la pantalla
        *SZ.lock().unwrap() = Some(HashMap::new());
        let mons = [arrange::Mon { bounds: RECT { left: 0, top: 0, right: mw, bottom: mh }, work: wa, s }];
        let items: Vec<arrange::It> = ORDENAR.iter().enumerate().map(|(i, k)| {
            let (w, h) = win_px(sz(*k), s);
            let (x, y) = (wa.left + 40 + i as i32 * 37, wa.top + 40 + i as i32 * 23);
            arrange::It { r: RECT { left: x, top: y, right: x + w, bottom: y + h }, sz: sz(*k), pin: false }
        }).collect();
        for (name, zone) in [("ordenar", arrange::Zone::Fit), ("ordenar_toda", arrange::Zone::Full)] {
            let (to, _, _) = arrange::plan(&mons, &items, arrange::Opts { anchor: arrange::Anchor::TopLeft, zone }, 0);
            let shots: Vec<(RECT, Shot)> = ORDENAR.iter().zip(&to).filter_map(|(k, r)| render(dc, rt, dw, f, d, *k, 0, sz(*k), s, mon, fl, ink, T_END, Some(*r)).map(|sh| (*r, sh))).collect();
            let st = lienzo(dc, rt, dw, &shots, wa, (mw, mh), dpi, &format!("{tag} · {} · {pct} %", if zone == arrange::Zone::Fit { "Ordenar (lo justo)" } else { "Ordenar (toda la pantalla)" }), &format!("{dir}\\{name}_{tag}_{pct}.png"), None, if zone == arrange::Zone::Fit { (60.0 * dpi) as i32 } else { (400.0 * dpi) as i32 });
            txt += &format!("{name}:\n{st}");
        }
        // 2) Muestra soltada a mano con el imán: cada widget se suelta a unos 7 DIP de su celda
        for (k, z, _, _) in MUESTRA { SZ.lock().unwrap().as_mut().unwrap().insert(k.key(), z); }
        let p = (CELL + CELL_GAP) * s;
        let m = (28.0 * s).round();
        let mut rs: Vec<RECT> = Vec::new();
        for (_, z, c, r) in MUESTRA {
            let (w, h) = win_px(z, s);
            let (x, y) = ((wa.left as f32 + m + c as f32 * p + 7.0 * s) as i32, (wa.top as f32 + m + r as f32 * p + 7.0 * s) as i32);
            let (at, _) = drop_in(wa, s, RECT { left: x, top: y, right: x + w, bottom: y + h }, &rs, true);
            rs.push(at);
        }
        let shots: Vec<(RECT, Shot)> = MUESTRA.iter().zip(&rs).filter_map(|((k, z, _, _), r)| render(dc, rt, dw, f, d, *k, 0, *z, s, mon, fl, ink, T_END, Some(*r)).map(|sh| (*r, sh))).collect();
        let right = rs.iter().map(|r| r.right).max().unwrap_or(0);
        let bottom = rs.iter().map(|r| r.bottom).max().unwrap_or(0);
        let pad = (40.0 * dpi) as i32;
        let crop = RECT { left: 0, top: 0, right: (right.max((780.0 * dpi) as i32) + pad).min(mw), bottom: (bottom + pad + (110.0 * dpi) as i32).min(mh) };
        let st = lienzo(dc, rt, dw, &shots, wa, (mw, mh), dpi, &format!("{tag} · soltados con el imán · {pct} %"), &format!("{dir}\\muestra_{tag}_{pct}.png"), Some(crop), (60.0 * dpi) as i32);
        // Alineación: la Banda contra Grande + Pequeño + Alto, y la base de los Pequeños apilados contra el Grande
        let (g, p2, alto, banda) = (rs[0], rs[2], rs[3], rs[4]);
        txt += &format!("muestra (soltados con el imán):\n{st}  ancho de la Banda = {} px; del Grande al Alto = {} px (diferencia {})\n  base del Grande = {}, base del 2.º Pequeño = {} (diferencia {}); base del Alto = {}\n\n",
            banda.right - banda.left, alto.right - g.left, (banda.right - banda.left) - (alto.right - g.left), g.bottom, p2.bottom, p2.bottom - g.bottom, alto.bottom);
    }
    let _ = std::fs::write(format!("{dir}\\rejilla_{tag}.txt"), txt);
    0
}

/// Compone las capturas en su sitio del monitor y dibuja las guías: contorno de cada widget, cada hueco
/// entre vecinos con su medida y los márgenes hasta el área de trabajo. Devuelve el resumen de medidas.
#[allow(clippy::too_many_arguments)]
fn lienzo(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, shots: &[(RECT, Shot)], wa: RECT, (mw, mh): (i32, i32), dpi: f32, title: &str, path: &str, crop: Option<RECT>, max: i32) -> String {
    let rs: Vec<RECT> = shots.iter().map(|s| s.0).collect();
    let hs = huecos(&rs, max);
    let (l, r, t, b) = (rs.iter().map(|r| r.left).min().unwrap_or(0), rs.iter().map(|r| r.right).max().unwrap_or(0), rs.iter().map(|r| r.top).min().unwrap_or(0), rs.iter().map(|r| r.bottom).max().unwrap_or(0));
    let hx: Vec<i32> = hs.iter().filter(|h| h.0).map(|h| h.1).collect();
    let hy: Vec<i32> = hs.iter().filter(|h| !h.0).map(|h| h.1).collect();
    let summary = format!("  huecos horizontales: {}\n  huecos verticales: {}\n  bordes casi alineados (a 1-6 px): {}\n  márgenes: izquierda {} · derecha {} · arriba (bajo la barra) {} · abajo {}\n", recuento(&hx), recuento(&hy), desalineados(&rs), l - wa.left, wa.right - r, t - wa.top, wa.bottom - b);
    let Some(target) = bitmap(dc, mw as u32, mh as u32, 96.0, D2D1_BITMAP_OPTIONS_TARGET) else { return summary };
    let fmt = make_format(dw, FONT, (13.0 * dpi).round(), DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let big = make_format(dw, FONT, (15.0 * dpi).round(), DWRITE_FONT_WEIGHT_SEMI_BOLD);
    unsafe {
        dc.SetTarget(&target);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(44.0 / 255.0, 50.0 / 255.0, 60.0 / 255.0, 1.0)));
        let br = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        let (Some(dark), Some(edge), Some(mag), Some(yel), Some(white)) = (br(rgba(0.0, 0.0, 0.0, 0.55)), br(rgba(0.30, 0.85, 1.0, 0.95)), br(rgba(1.0, 0.25, 0.65, 1.0)), br(rgba(1.0, 0.85, 0.2, 1.0)), br(rgba(1.0, 1.0, 1.0, 1.0))) else { return summary };
        // Barra y barra de tareas (fuera del área de trabajo)
        rt.FillRectangle(&rect(0.0, 0.0, mw as f32, wa.top as f32), &dark);
        rt.FillRectangle(&rect(0.0, wa.bottom as f32, mw as f32, mh as f32), &dark);
        for (r, sh) in shots {
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let Ok(bm) = rt.CreateBitmap(D2D_SIZE_U { width: sh.w, height: sh.h }, Some(sh.px.as_ptr() as _), sh.w * 4, &props) else { continue };
            rt.DrawBitmap(&bm, Some(&rect(r.left as f32, r.top as f32, (r.left + sh.w as i32) as f32, (r.top + sh.h as i32) as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        }
        // Contorno exacto (el píxel de dentro de cada borde)
        for r in &rs { rt.DrawRectangle(&rect(r.left as f32 + 0.5, r.top as f32 + 0.5, r.right as f32 - 0.5, r.bottom as f32 - 0.5), &edge, 1.0, None); }
        let label = |x: f32, y: f32, s: &str, c: &ID2D1SolidColorBrush| {
            let w: Vec<u16> = s.encode_utf16().collect();
            let (bw, bh) = (s.chars().count() as f32 * 7.6 * dpi + 8.0 * dpi, 18.0 * dpi);
            rt.FillRoundedRectangle(&rrect(rect(x - bw / 2.0, y - bh / 2.0, x + bw / 2.0, y + bh / 2.0), 4.0 * dpi), &dark);
            rt.DrawText(&w, &fmt, &rect(x - bw / 2.0 + 4.0 * dpi, y - bh / 2.0 + 1.0 * dpi, x + bw / 2.0, y + bh / 2.0), c, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        };
        let tick = 5.0 * dpi;
        let pt = |x: f32, y: f32| Vector2 { X: x, Y: y };
        for &(hor, g, x0, y0, x1, y1) in &hs {
            let (x0, y0, x1, y1) = (x0 as f32, y0 as f32, x1 as f32, y1 as f32);
            rt.DrawLine(pt(x0, y0), pt(x1, y1), &mag, 1.0, None);
            if hor {
                rt.DrawLine(pt(x0, y0 - tick), pt(x0, y0 + tick), &mag, 1.0, None);
                rt.DrawLine(pt(x1, y1 - tick), pt(x1, y1 + tick), &mag, 1.0, None);
                label((x0 + x1) / 2.0, y0 + 16.0 * dpi, &g.to_string(), &mag);
            } else {
                rt.DrawLine(pt(x0 - tick, y0), pt(x0 + tick, y0), &mag, 1.0, None);
                rt.DrawLine(pt(x1 - tick, y1), pt(x1 + tick, y1), &mag, 1.0, None);
                label(x0 + 26.0 * dpi, (y0 + y1) / 2.0, &g.to_string(), &mag);
            }
        }
        // Márgenes hasta el área de trabajo (desde el widget más a la izquierda, derecha, arriba y abajo)
        let my = ((t + b) / 2) as f32;
        let mx = ((l + r) / 2) as f32;
        for (x0, y0, x1, y1, v) in [(wa.left as f32, my, l as f32, my, l - wa.left), (r as f32, my, wa.right as f32, my, wa.right - r), (mx, wa.top as f32, mx, t as f32, t - wa.top), (mx, b as f32, mx, wa.bottom as f32, wa.bottom - b)] {
            if v <= 0 || (v as f32) > 400.0 * dpi { continue; }
            rt.DrawLine(pt(x0, y0), pt(x1, y1), &yel, 1.0, None);
            label((x0 + x1) / 2.0, (y0 + y1) / 2.0, &format!("{v}"), &yel);
        }
        // Rótulo con el resumen, abajo a la izquierda
        let lines = format!("{title}\n{}", summary.replace("  ", ""));
        let w: Vec<u16> = lines.encode_utf16().collect();
        let (bx, by) = match crop { Some(c) => (c.left as f32 + 8.0 * dpi, c.bottom as f32 - 112.0 * dpi), None => (wa.left as f32 + 16.0 * dpi, wa.bottom as f32 - 122.0 * dpi) };
        rt.FillRoundedRectangle(&rrect(rect(bx, by, bx + 760.0 * dpi, by + 108.0 * dpi), 8.0 * dpi), &dark);
        rt.DrawText(&w, &big, &rect(bx + 10.0 * dpi, by + 6.0 * dpi, bx + 760.0 * dpi, by + 108.0 * dpi), &white, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        if rt.EndDraw(None, None).is_err() { return summary; }
        dc.SetTarget(None);
        if let Some(px) = read_back(dc, &target, mw as u32, mh as u32) {
            match crop {
                None => { let _ = save_png(path, mw as u32, mh as u32, &px); }
                Some(c) => {
                    let (cw, ch) = ((c.right - c.left) as usize, (c.bottom - c.top) as usize);
                    let mut out = vec![0u8; cw * ch * 4];
                    for y in 0..ch { let src = ((c.top as usize + y) * mw as usize + c.left as usize) * 4; out[y * cw * 4..(y + 1) * cw * 4].copy_from_slice(&px[src..src + cw * 4]); }
                    let _ = save_png(path, cw as u32, ch as u32, &out);
                }
            }
        }
    }
    summary
}

// ---------------------------------------------------------------- escritorio (`MACBAR_WIDGETSHOT_ESCRITORIO`)
/// Monitor (píxeles) del escritorio limpio: a 150 % y con la proporción de la captura de la web (1600:812).
const ESC_MON: (i32, i32) = (2600, 1320);
/// Tamaño final, reducido, del escritorio limpio.
const ESC_OUT: (u32, u32) = (1600, 812);
/// Reparto (widget, tamaño, columna, fila): Sistema y Proyectos a la izquierda, Música y Tiempo en el
/// centro, Móvil y, a la derecha, Calendario y Almacenamiento.
const ESCRITORIO: [(Kind, Sz, i32, i32); 7] = [
    (Kind::System, Sz::Grande, 0, 0), (Kind::Projects, Sz::Grande, 0, 2),
    (Kind::Music, Sz::Extragrande, 2, 0), (Kind::Weather, Sz::Extragrande, 2, 2),
    (Kind::Phone, Sz::Columna, 6, 0),
    (Kind::Calendar, Sz::Grande, 8, 0), (Kind::Storage, Sz::Grande, 8, 2),
];

#[allow(clippy::too_many_arguments)]
fn escritorio(dc: &ID2D1DeviceContext, rt: &ID2D1RenderTarget, dw: &IDWriteFactory, f: &popup::Fonts, d: &DFonts, dir: &str, fl: bool, ink: f32) -> i32 {
    let (mw, mh) = ESC_MON;
    let mon: fondo::R = (0, 0, mw, mh);
    let s = DPI_SCALE * ZOOM;
    let bar = (30.0 * DPI_SCALE).round() as i32;
    // La rejilla (10 columnas × 4 filas) centrada bajo la franja de la barra
    let pitch = grid::pitch_px(s);
    let (gw, gh) = (grid::span_px(10, s), grid::span_px(4, s));
    let (ox, oy) = ((mw - gw) / 2, bar + (mh - bar - gh) / 2);
    let mut rs = Vec::new();
    for (k, z, c, r) in ESCRITORIO {
        SZ.lock().unwrap().as_mut().unwrap().insert(k.key(), z);
        let (w, h) = win_px(z, s);
        let (x, y) = (ox + c * pitch, oy + r * pitch);
        rs.push(RECT { left: x, top: y, right: x + w, bottom: y + h });
    }
    // Una primera vuelta para que arranquen sus datos (fotos y notificaciones del móvil, carátula, cola…)
    for ((k, z, _, _), r) in ESCRITORIO.iter().zip(&rs) { let _ = render(dc, rt, dw, f, d, *k, 0, *z, s, mon, fl, ink, 0.2, Some(*r)); }
    std::thread::sleep(Duration::from_millis(3000));
    let shots: Vec<(RECT, Shot)> = ESCRITORIO.iter().zip(&rs).filter_map(|((k, z, _, _), r)| render(dc, rt, dw, f, d, *k, 0, *z, s, mon, fl, ink, T_END, Some(*r)).map(|sh| (*r, sh))).collect();
    if shots.len() != ESCRITORIO.len() { log(dir, &format!("solo {} de {} widgets", shots.len(), ESCRITORIO.len())); }
    let (Some(full), Some(small)) = (bitmap(dc, mw as u32, mh as u32, 96.0, D2D1_BITMAP_OPTIONS_TARGET), bitmap(dc, ESC_OUT.0, ESC_OUT.1, 96.0, D2D1_BITMAP_OPTIONS_TARGET)) else { log(dir, "sin lienzo"); return 2 };
    unsafe {
        dc.SetTarget(&full);
        dc.SetDpi(96.0, 96.0);
        rt.BeginDraw();
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        // El fondo de pantalla entero (el mismo recorte que cada widget lleva debajo, así no se notan costuras)
        fondo::set_shot_window(Some(((0, 0, mw, mh), mon)));
        if let Some((b, _)) = fondo::under_rt(rt, 1.0, None) { rt.DrawBitmap(&b, Some(&rect(0.0, 0.0, mw as f32, mh as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None); }
        fondo::set_shot_window(None);
        let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
        for (r, sh) in &shots {
            let Ok(bm) = rt.CreateBitmap(D2D_SIZE_U { width: sh.w, height: sh.h }, Some(sh.px.as_ptr() as _), sh.w * 4, &props) else { continue };
            rt.DrawBitmap(&bm, Some(&rect(r.left as f32, r.top as f32, (r.left + sh.w as i32) as f32, (r.top + sh.h as i32) as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        }
        if rt.EndDraw(None, None).is_err() { log(dir, "EndDraw del escritorio"); return 2; }
        // Reducido a 1600×812 de una vez (cúbico de calidad)
        dc.SetTarget(&small);
        rt.BeginDraw();
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
        let k = ESC_OUT.0 as f32 / mw as f32;
        let ky = ESC_OUT.1 as f32 / mh as f32;
        rt.SetTransform(&windows_numerics::Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: ky, M31: 0.0, M32: 0.0 });
        dc.DrawImage(&full, None, None, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_COMPOSITE_MODE_SOURCE_OVER);
        rt.SetTransform(&popup::IDENTITY);
        if rt.EndDraw(None, None).is_err() { log(dir, "EndDraw del reducido"); return 2; }
        dc.SetTarget(None);
        let a = read_back(dc, &full, mw as u32, mh as u32).and_then(|px| save_png(&format!("{dir}\\escritorio.png"), mw as u32, mh as u32, &px));
        let b = read_back(dc, &small, ESC_OUT.0, ESC_OUT.1).and_then(|px| save_png(&format!("{dir}\\escritorio_1600.png"), ESC_OUT.0, ESC_OUT.1, &px));
        let rects: Vec<String> = ESCRITORIO.iter().zip(&rs).map(|((k, z, _, _), r)| format!("{} {} {},{} {}×{}", k.key(), z.key(), r.left, r.top, r.right - r.left, r.bottom - r.top)).collect();
        log(dir, &format!("escritorio {mw}×{mh} a 150 %: {}\n{}", if a.is_some() && b.is_some() { "ok" } else { "FALLO al guardar" }, rects.join("\n")));
        if a.is_some() && b.is_some() && shots.len() == ESCRITORIO.len() { 0 } else { 1 }
    }
}
