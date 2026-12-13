//! Launchpad: todas las apps del menú Inicio en una rejilla a pantalla completa, como el de macOS. Se
//! abre con el primer icono del Dock (se quita en Configuración → Dock), desde el buscador («launchpad»,
//! «apps») o con un atajo propio (sin ninguno de fábrica). Sale en la pantalla del Dock: el fondo de
//! escritorio desenfocado con un velo del tema, un campo de búsqueda arriba que filtra al escribir, los
//! iconos en páginas (rueda, flechas o Re Pág/Av Pág para pasar; puntos abajo) y sus nombres. Intro abre
//! la elegida (al escribir, la primera); Esc o un clic en lo vacío cierra. Entra y sale con escala y
//! opacidad, al ritmo de la velocidad de animación elegida y sin movimiento con «Sin animaciones».
//!
//! Las apps (y sus iconos, al tamaño justo) las saca un hilo con lo mismo que usa el buscador
//! (`search::load_apps`); se guardan unos minutos para que abrirlo otra vez sea inmediato. Con
//! `MACBAR_DEMO=1` salen apps de Windows con nombres genéricos (nada del usuario).
//! `MACBAR_LAUNCHPADSHOT=<carpeta>` lo pinta fuera de pantalla con esas apps (ver `shot`).
//!
//! Lo que se decide (cuántos caben por página, qué queda al filtrar, adónde va la selección) está sin
//! ventanas y tiene pruebas. El icono del Dock lo pinta `icono`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};
use crate::{desk, i18n, popup, search, sys};

// ---------------------------------------------------------------- medidas (DIP)

/// Lado de cada icono.
const ICONO: f32 = 72.0;
/// Celda mínima (icono, nombre y aire): de ella sale cuántos caben.
const CELDA_W: f32 = 128.0;
const CELDA_H: f32 = 124.0;
/// Sitio de arriba (el campo de búsqueda, por debajo de la barra) y de abajo (los puntos y el Dock).
const ARRIBA: f32 = 118.0;
const ABAJO: f32 = 124.0;
/// Margen de los lados (fracción del ancho).
const LADO: f32 = 0.08;
/// Columnas y filas posibles (las de macOS son 7 × 5).
const COLS: (usize, usize) = (3, 7);
const FILAS: (usize, usize) = (2, 5);
/// Campo de búsqueda.
const CAMPO_W: f32 = 260.0;
const CAMPO_H: f32 = 34.0;
const CAMPO_Y: f32 = 60.0;
/// Puntos de las páginas.
const PUNTO: f32 = 7.0;
const PUNTO_HUECO: f32 = 11.0;
/// Entrada y salida (s) y desenfoque del fondo (desviación, DIP).
const DURA: f32 = 0.26;
const DESENFOQUE: f32 = 30.0;

const T_ANIM: usize = 1;
const T_CARET: usize = 2;
const WM_LP_DATOS: u32 = WM_APP + 0x3B1;

// ---------------------------------------------------------------- rejilla (sin ventanas)

/// Colocación de la rejilla en una pantalla de `w` × `h` DIP: columnas y filas por página, esquina de la
/// primera celda y paso entre celdas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lay { pub cols: usize, pub filas: usize, pub x0: f32, pub y0: f32, pub dx: f32, pub dy: f32 }

impl Lay {
    pub fn de(w: f32, h: f32) -> Lay {
        let aw = (w * (1.0 - 2.0 * LADO)).max(CELDA_W);
        let ah = (h - ARRIBA - ABAJO).max(CELDA_H);
        let cols = ((aw / CELDA_W).floor() as usize).clamp(COLS.0, COLS.1);
        let filas = ((ah / CELDA_H).floor() as usize).clamp(FILAS.0, FILAS.1);
        // Las celdas se reparten el sitio, sin separarse de más en pantallas muy grandes
        let dx = (aw / cols as f32).min(CELDA_W * 1.7);
        let dy = (ah / filas as f32).min(CELDA_H * 1.35);
        Lay { cols, filas, x0: (w - dx * cols as f32) / 2.0, y0: ARRIBA + (ah - dy * filas as f32) / 2.0, dx, dy }
    }
    pub fn por_pagina(&self) -> usize { (self.cols * self.filas).max(1) }
    /// Centro del icono de la celda `k` de una página (sin desplazar por la página).
    pub fn centro(&self, k: usize) -> (f32, f32) {
        let k = k % self.por_pagina();
        let (f, c) = (k / self.cols, k % self.cols);
        (self.x0 + self.dx * (c as f32 + 0.5), self.y0 + self.dy * f as f32 + self.dy * 0.42)
    }
    /// Celda de la página bajo un punto (el icono y su nombre, no el aire de alrededor).
    pub fn en(&self, x: f32, y: f32) -> Option<usize> {
        if x < self.x0 || y < self.y0 { return None; }
        let (c, f) = (((x - self.x0) / self.dx) as usize, ((y - self.y0) / self.dy) as usize);
        if c >= self.cols || f >= self.filas { return None; }
        let k = f * self.cols + c;
        let (cx, cy) = self.centro(k);
        let medio = (ICONO / 2.0 + 14.0).min(self.dx / 2.0);
        (x >= cx - medio && x <= cx + medio && y >= cy - ICONO / 2.0 - 8.0 && y <= cy + ICONO / 2.0 + 30.0).then_some(k)
    }
}

/// Páginas para `n` apps (al menos una, aunque esté vacía).
pub fn paginas(n: usize, por: usize) -> usize { n.div_ceil(por.max(1)).max(1) }

/// Las que quedan al escribir `q`, en orden: sin nada escrito, todas (ya vienen en orden alfabético); si
/// no, de la que más se parece a la que menos, como el buscador, y las coincidencias sueltas de letras
/// solo si no hay nada mejor. `claves`: los nombres ya pasados por `search::fold`.
pub fn filtrar(claves: &[String], q: &str) -> Vec<usize> {
    let fq = search::fold(q.trim());
    if fq.is_empty() { return (0..claves.len()).collect(); }
    let mut v: Vec<(i32, usize)> = claves.iter().enumerate().filter_map(|(i, k)| search::score(&fq, k).map(|s| (s, i))).collect();
    if v.iter().any(|x| x.0 >= 500) { v.retain(|x| x.0 >= 500); }
    v.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    v.into_iter().map(|x| x.1).collect()
}

/// Tecla de dirección para mover la selección.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir { Izq, Der, Arriba, Abajo }

/// Adónde va la selección `sel` (entre `n`) con una flecha: a los lados sigue por el orden (y pasa de
/// página); arriba y abajo, por la columna sin salir de la página.
pub fn mover(sel: usize, n: usize, lay: &Lay, d: Dir) -> usize {
    if n == 0 { return 0; }
    let sel = sel.min(n - 1);
    let por = lay.por_pagina();
    let (pag, k) = (sel / por, sel % por);
    match d {
        Dir::Izq => sel.saturating_sub(1),
        Dir::Der => (sel + 1).min(n - 1),
        Dir::Arriba => if k >= lay.cols { sel - lay.cols } else { sel },
        Dir::Abajo => {
            let to = sel + lay.cols;
            if k + lay.cols < por && to < n { to }
            // (bajo ella no hay ninguna, pero sí en la fila de abajo: la última)
            else if k + lay.cols < por && (pag * por + (k / lay.cols + 1) * lay.cols) < n { n - 1 }
            else { sel }
        }
    }
}

/// La rueda: se suma lo girado y cada vuelta entera (120, una muesca) pasa una página. Devuelve las
/// páginas que avanzar (positivo: la siguiente) y deja en `acum` lo que sobra.
pub fn rueda(acum: &mut i32, delta: i32) -> i32 {
    // (cambiar de sentido empieza de cero: si no, el resto de antes se comía el primer giro)
    if (*acum > 0 && delta < 0) || (*acum < 0 && delta > 0) { *acum = 0; }
    *acum += delta;
    let pasos = *acum / 120;
    *acum -= pasos * 120;
    // Hacia abajo (negativo) es la página siguiente
    -pasos
}

/// Suave al llegar (y al irse, al revés).
fn suave(p: f32) -> f32 { let q = 1.0 - p.clamp(0.0, 1.0); 1.0 - q * q * q }

// ---------------------------------------------------------------- icono del Dock

/// Icono del Launchpad para el Dock (`px` × `px`, BGRA premultiplicado): una placa gris clara con nueve
/// cuadritos de colores, como el de macOS. Con suavizado (4 × 4 muestras por píxel).
pub fn icono(px: u32) -> Vec<u8> {
    let n = px.max(1) as usize;
    let side = n as f32;
    let m = side * 0.06;
    let (l, r) = (m, side - m);
    let inner = r - l;
    let rad = inner * 0.225;
    let sq = inner * 0.175;
    let gap = sq * 0.36;
    let grid = 3.0 * sq + 2.0 * gap;
    let g0 = l + (inner - grid) / 2.0;
    // Colores del sistema de macOS (rojo, naranja, amarillo, verde, menta, azul, índigo, morado, rosa)
    const C: [(f32, f32, f32); 9] = [(1.0, 0.27, 0.23), (1.0, 0.62, 0.04), (1.0, 0.80, 0.0), (0.20, 0.78, 0.35), (0.0, 0.78, 0.75), (0.0, 0.48, 1.0), (0.35, 0.34, 0.84), (0.69, 0.32, 0.87), (1.0, 0.18, 0.33)];
    // Distancia con signo a una caja redondeada (centro, medio ancho/alto, radio)
    let caja = |x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32| {
        let qx = (x - cx).abs() - hw + r;
        let qy = (y - cy).abs() - hh + r;
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
    };
    let mut out = vec![0u8; n * n * 4];
    const SS: usize = 4;
    for py in 0..n {
        for px_ in 0..n {
            let mut acc = [0.0f32; 4];
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = px_ as f32 + (sx as f32 + 0.5) / SS as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / SS as f32;
                    if caja(x, y, side / 2.0, side / 2.0, inner / 2.0, inner / 2.0, rad) > 0.0 { continue; }
                    // La placa: de casi blanco arriba a gris claro abajo
                    let t = ((y - l) / inner).clamp(0.0, 1.0);
                    let mut c = (0.97 - 0.12 * t, 0.97 - 0.11 * t, 0.98 - 0.09 * t);
                    let (gx, gy) = (((x - g0) / (sq + gap)).floor(), ((y - g0) / (sq + gap)).floor());
                    if (0.0..3.0).contains(&gx) && (0.0..3.0).contains(&gy) {
                        let cx = g0 + gx * (sq + gap) + sq / 2.0;
                        let cy = g0 + gy * (sq + gap) + sq / 2.0;
                        if caja(x, y, cx, cy, sq / 2.0, sq / 2.0, sq * 0.3) <= 0.0 {
                            let k = C[(gy as usize) * 3 + gx as usize];
                            // Un pelín más claro arriba
                            let u = ((y - (cy - sq / 2.0)) / sq).clamp(0.0, 1.0);
                            let lift = 0.10 * (1.0 - u);
                            c = (k.0 + (1.0 - k.0) * lift, k.1 + (1.0 - k.1) * lift, k.2 + (1.0 - k.2) * lift);
                        }
                    }
                    acc[0] += c.2; acc[1] += c.1; acc[2] += c.0; acc[3] += 1.0;
                }
            }
            let k = (SS * SS) as f32;
            let i = (py * n + px_) * 4;
            // (premultiplicado: el color ya va sumado solo donde hay placa)
            for (j, v) in acc.iter().enumerate() { out[i + j] = ((v / k) * 255.0).round().clamp(0.0, 255.0) as u8; }
        }
    }
    out
}

// ---------------------------------------------------------------- apps (hilo aparte)

/// Una app: nombre, nombre pasado por `fold` (para ordenar y filtrar), qué se abre y su icono.
#[derive(Clone)]
struct Ap { nombre: String, clave: String, abrir: String, icono: Option<Arc<Vec<u8>>> }

/// Lo que va sacando el hilo: el tamaño de los iconos, las apps, si ya acabó y cuándo.
struct Cache { px: u32, apps: Vec<Ap>, hecho: bool, at: Instant }
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
static CARGANDO: AtomicBool = AtomicBool::new(false);
/// Ventana abierta (para avisarle desde el hilo; 0 si no hay).
static VENTANA: AtomicIsize = AtomicIsize::new(0);

/// Apps de la demostración: herramientas que trae cualquier Windows, con nombres genéricos.
fn demo_apps() -> Vec<(&'static str, String)> {
    let win = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let s = |e: &str| format!("{win}\\System32\\{e}");
    let v = vec![
        ("Bloc de notas", s("notepad.exe")), ("Calculadora", s("calc.exe")), ("Símbolo del sistema", s("cmd.exe")),
        ("PowerShell", s("WindowsPowerShell\\v1.0\\powershell.exe")), ("Administrador de tareas", s("taskmgr.exe")), ("Panel de control", s("control.exe")),
        ("Mapa de caracteres", s("charmap.exe")), ("Lupa", s("magnify.exe")), ("Narrador", s("narrator.exe")), ("Teclado en pantalla", s("osk.exe")),
        ("Información del sistema", s("msinfo32.exe")), ("Monitor de rendimiento", s("perfmon.exe")), ("Monitor de recursos", s("resmon.exe")),
        ("Diagnóstico de DirectX", s("dxdiag.exe")), ("Liberador de espacio", s("cleanmgr.exe")), ("Escritorio remoto", s("mstsc.exe")),
        ("Asistencia remota", s("msra.exe")), ("Visor de eventos", s("eventvwr.exe")), ("Desfragmentar", s("dfrgui.exe")),
        ("Iniciador iSCSI", s("iscsicpl.exe")), ("Orígenes de datos", s("odbcad32.exe")), ("Unidad de recuperación", s("RecoveryDrive.exe")),
        ("Restaurar sistema", s("rstrui.exe")), ("Mezclador de volumen", s("sndvol.exe")), ("Propiedades del sistema", s("SystemPropertiesAdvanced.exe")),
        ("Explorador de archivos", format!("{win}\\explorer.exe")), ("Editor del Registro", format!("{win}\\regedit.exe")), ("Ayuda", format!("{win}\\hh.exe")),
        ("Configuración del sistema", s("msconfig.exe")), ("Consola de administración", s("mmc.exe")), ("Grabación de pasos", s("psr.exe")),
        ("Fax y escáner", s("WFS.exe")), ("Firewall", s("WF.msc")), ("Servicios", s("services.msc")), ("Equipo", s("compmgmt.msc")),
        ("Discos", s("diskmgmt.msc")), ("Dispositivos", s("devmgmt.msc")),
    ];
    v.into_iter().filter(|(_, p)| std::path::Path::new(p).exists()).collect()
}

/// Pide las apps con iconos de `px` (si no están ya o son viejas): un hilo las saca y avisa a la ventana.
fn pedir(px: u32) {
    let fresca = CACHE.lock().unwrap().as_ref().is_some_and(|c| c.px == px && c.hecho && c.at.elapsed() < Duration::from_secs(300));
    if fresca || CARGANDO.swap(true, Ordering::SeqCst) { return; }
    let ok = std::thread::Builder::new().name("launchpad-apps".into()).spawn(move || { cargar(px); CARGANDO.store(false, Ordering::SeqCst); avisar(); });
    if ok.is_err() { CARGANDO.store(false, Ordering::SeqCst); }
}

fn avisar() {
    let h = VENTANA.load(Ordering::Relaxed);
    if h != 0 { unsafe { let _ = PostMessageW(Some(HWND(h as _)), WM_LP_DATOS, WPARAM(0), LPARAM(0)); } }
}

fn publicar(px: u32, apps: Vec<Ap>, hecho: bool) {
    *CACHE.lock().unwrap() = Some(Cache { px, apps, hecho, at: Instant::now() });
    avisar();
}

/// De dónde sale el icono de una app.
enum Fuente { Elemento(windows::Win32::UI::Shell::IShellItem), Ruta(String) }

/// ¿Es el «icono pequeño dentro de un marco» que da Windows cuando se pide grande el de una app que no
/// lo tiene a ese tamaño? Un borde fino opaco por casi todo el contorno y, justo dentro, transparente.
pub fn enmarcado(v: &[u8], n: usize) -> bool {
    if n < 24 || v.len() != n * n * 4 { return false; }
    let a = |x: usize, y: usize| v[(y * n + x) * 4 + 3];
    // Fracción de un anillo (a `k` del borde) que cumple `f`
    let anillo = |k: usize, f: &dyn Fn(u8) -> bool| {
        let (lo, hi) = (k, n - 1 - k);
        let mut tot = 0;
        let mut si = 0;
        for i in lo..=hi {
            for (x, y) in [(i, lo), (i, hi), (lo, i), (hi, i)] { tot += 1; if f(a(x, y)) { si += 1; } }
        }
        si as f32 / tot.max(1) as f32
    };
    // (el marco es casi transparente, alfa ~45: basta con que se note)
    let borde = (0..3).map(|k| anillo(k, &|x| x > 20)).fold(0.0f32, f32::max);
    let dentro = (4..(n / 8).max(5)).map(|k| anillo(k, &|x| x < 8)).fold(1.0f32, f32::min);
    borde > 0.9 && dentro > 0.75
}

/// Icono de `fuente` a `px`; si Windows lo da enmarcado, el de 48 (se estira al pintarlo).
fn icono_de(wic: &IWICImagingFactory, fuente: &Fuente, px: u32) -> Option<Vec<u8>> {
    let pide = |p: u32| match fuente { Fuente::Elemento(it) => search::shell_icon_px(wic, it, p), Fuente::Ruta(r) => search::path_icon_px(wic, r, p) };
    let v = pide(px)?;
    if px > 48 && enmarcado(&v, px as usize) { return pide(48).or(Some(v)); }
    Some(v)
}

fn cargar(px: u32) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
    let mut lista: Vec<(Ap, Fuente)> = if sys::demo() {
        demo_apps().into_iter().map(|(n, p)| (Ap { nombre: n.into(), clave: search::fold(n), abrir: p.clone(), icono: None }, Fuente::Ruta(p))).collect()
    } else {
        search::load_apps().into_iter().map(|a| (Ap { nombre: a.name, clave: a.key, abrir: format!("shell:AppsFolder\\{}", a.parsing), icono: None }, Fuente::Elemento(a.item))).collect()
    };
    lista.sort_by(|a, b| a.0.clave.cmp(&b.0.clave).then(a.0.abrir.cmp(&b.0.abrir)));
    lista.dedup_by(|a, b| a.0.abrir == b.0.abrir);
    // Los iconos que ya se tenían a este tamaño se quedan (solo se sacan los de las apps nuevas)
    let viejos: HashMap<String, Arc<Vec<u8>>> = CACHE.lock().unwrap().as_ref().filter(|c| c.px == px)
        .map(|c| c.apps.iter().filter_map(|a| a.icono.clone().map(|i| (a.abrir.clone(), i))).collect()).unwrap_or_default();
    for (a, _) in &mut lista { a.icono = viejos.get(&a.abrir).cloned(); }
    publicar(px, lista.iter().map(|x| x.0.clone()).collect(), false);
    let Some(wic) = wic else { publicar(px, lista.into_iter().map(|x| x.0).collect(), true); return };
    let mut nuevos = 0;
    for i in 0..lista.len() {
        if lista[i].0.icono.is_some() { continue; }
        lista[i].0.icono = icono_de(&wic, &lista[i].1, px).map(Arc::new);
        nuevos += 1;
        // De poco en poco: los de la primera página salen enseguida
        if nuevos % 14 == 0 { publicar(px, lista.iter().map(|x| x.0.clone()).collect(), false); }
    }
    publicar(px, lista.into_iter().map(|x| x.0).collect(), true);
}

// ---------------------------------------------------------------- pintado (pantalla y capturas)

/// Formatos de texto.
struct Res { dw: IDWriteFactory, nombre: IDWriteTextFormat, campo: IDWriteTextFormat, glifo: IDWriteTextFormat, aviso: IDWriteTextFormat }

impl Res {
    fn new() -> Option<Res> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let fam = crate::tipografia();
            let f = |familia: PCWSTR, t: f32, peso: DWRITE_FONT_WEIGHT, centro: bool| -> Option<IDWriteTextFormat> {
                let f = dw.CreateTextFormat(familia, None, peso, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, t, w!("")).ok()?;
                let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let _ = f.SetTextAlignment(if centro { DWRITE_TEXT_ALIGNMENT_CENTER } else { DWRITE_TEXT_ALIGNMENT_LEADING });
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                let sign = dw.CreateEllipsisTrimmingSign(&f).ok()?;
                let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign);
                Some(f)
            };
            let fp = PCWSTR(fam.as_ptr());
            Some(Res {
                nombre: f(fp, 12.5, DWRITE_FONT_WEIGHT_MEDIUM, true)?,
                campo: f(fp, 14.0, DWRITE_FONT_WEIGHT_NORMAL, false)?,
                glifo: f(crate::ICONS, 13.0, DWRITE_FONT_WEIGHT_NORMAL, true)?,
                aviso: f(fp, 15.0, DWRITE_FONT_WEIGHT_MEDIUM, true)?,
                dw,
            })
        }
    }
}

/// Lo que se pinta en un fotograma.
struct Vista<'a> {
    w: f32, h: f32,
    /// Entrada (0..1, ya con su curva) y página a la vista (con decimales mientras se pasa)
    k: f32, off: f32,
    light: bool,
    texto: &'a str,
    /// Caret y selección del campo (en unidades de UTF-16); None: sin caret (parpadeo)
    caret: Option<usize>, sel_txt: (usize, usize),
    /// Las apps que quedan: nombre e icono
    items: Vec<(&'a str, Option<ID2D1Bitmap>)>,
    sel: Option<usize>, hover: Option<usize>,
    cargando: bool,
}

fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }
fn rc(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: r, bottom: b } }
fn rr(r: D2D_RECT_F, rad: f32) -> D2D1_ROUNDED_RECT { D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad } }
fn tinta(light: bool, a: f32) -> D2D1_COLOR_F { if light { rgba(0.07, 0.07, 0.09, a) } else { rgba(1.0, 1.0, 1.0, a) } }
fn utf16(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

/// El fondo ya hecho (una vez por apertura): el fondo de escritorio desenfocado con el velo del tema; sin
/// fondo que desenfocar (animado o ilegible), un liso del tema.
fn fondo_hecho(dc: &ID2D1DeviceContext, wall: Option<&ID2D1Bitmap>, w: f32, h: f32, s: f32, light: bool) -> Option<ID2D1Bitmap1> {
    let (pw, ph) = ((w * s).round().max(1.0) as u32, (h * s).round().max(1.0) as u32);
    let b = desk::shot::bitmap(dc, pw, ph, 96.0 * s, D2D1_BITMAP_OPTIONS_TARGET)?;
    unsafe {
        let antes = dc.GetTarget().ok();
        let (mut dx, mut dy) = (96.0f32, 96.0f32);
        dc.GetDpi(&mut dx, &mut dy);
        dc.SetTarget(&b);
        // (todo en DIP, al DPI del lienzo, sea cual sea el del contexto)
        dc.SetDpi(96.0 * s, 96.0 * s);
        dc.BeginDraw();
        dc.SetTransform(&popup::IDENTITY);
        dc.Clear(Some(&if light { rgba(0.90, 0.90, 0.92, 1.0) } else { rgba(0.10, 0.10, 0.12, 1.0) }));
        if let Some(wb) = wall {
            if let Ok(blur) = dc.CreateEffect(&CLSID_D2D1GaussianBlur) {
                let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &DESENFOQUE.to_le_bytes());
                let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_le_bytes());
                // (el recorte del fondo mide la pantalla en píxeles: se escala a lo que mide la ventana)
                let sz = wb.GetSize();
                let (kx, ky) = (w / sz.width.max(1.0), h / sz.height.max(1.0));
                let scale = dc.CreateEffect(&CLSID_D2D1Scale).ok();
                match scale {
                    Some(sc) if (kx - 1.0).abs() > 0.002 || (ky - 1.0).abs() > 0.002 => {
                        let v = [kx, ky];
                        let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
                        let _ = sc.SetValue(D2D1_SCALE_PROP_SCALE.0 as u32, D2D1_PROPERTY_TYPE_VECTOR2, &bytes);
                        sc.SetInput(0, wb, true);
                        if let Ok(o) = sc.GetOutput() { blur.SetInput(0, &o, true); }
                    }
                    _ => blur.SetInput(0, wb, true),
                }
                if let Ok(img) = blur.GetOutput() { dc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER); }
            }
        }
        // El velo: oscurece (tema oscuro) o aclara (claro) para que los nombres se lean sobre cualquier fondo
        if let Ok(v) = dc.CreateSolidColorBrush(&if light { rgba(1.0, 1.0, 1.0, 0.42) } else { rgba(0.0, 0.0, 0.0, 0.32) }, None) { dc.FillRectangle(&rc(0.0, 0.0, w, h), &v); }
        let ok = dc.EndDraw(None, None).is_ok();
        match antes { Some(t) => dc.SetTarget(&t), None => dc.SetTarget(None) }
        dc.SetDpi(dx, dy);
        ok.then_some(b)
    }
}

/// Pinta el Launchpad entero en `rt` (ya con BeginDraw): el fondo, el campo, la rejilla y los puntos.
fn pintar_en(rt: &ID2D1RenderTarget, res: &Res, fondo: Option<&ID2D1Bitmap1>, v: &Vista) {
    unsafe {
        rt.SetTransform(&popup::IDENTITY);
        rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
        let k = v.k.clamp(0.0, 1.0);
        let brocha = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        // Todo se funde a la vez (una capa con la opacidad de la entrada)
        let capa = k < 0.999;
        if capa {
            let lp = D2D1_LAYER_PARAMETERS {
                contentBounds: rc(-1e6, -1e6, 1e6, 1e6), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: popup::IDENTITY, opacity: k, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            rt.PushLayer(&lp, None);
        }
        let full = rc(0.0, 0.0, v.w, v.h);
        match fondo {
            Some(b) => rt.DrawBitmap(b, Some(&full), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
            None => if let Some(b) = brocha(if v.light { rgba(0.90, 0.90, 0.92, 1.0) } else { rgba(0.10, 0.10, 0.12, 1.0) }) { rt.FillRectangle(&full, &b); },
        }
        // Lo de encima entra desde un poco más grande hasta su tamaño (y sale al revés)
        let esc = 1.0 + 0.07 * (1.0 - k);
        let (cx, cy) = (v.w / 2.0, v.h / 2.0);
        rt.SetTransform(&Matrix3x2 { M11: esc, M12: 0.0, M21: 0.0, M22: esc, M31: cx * (1.0 - esc), M32: cy * (1.0 - esc) });
        // ---- campo de búsqueda
        let cr = rc(cx - CAMPO_W / 2.0, CAMPO_Y, cx + CAMPO_W / 2.0, CAMPO_Y + CAMPO_H);
        if let Some(b) = brocha(if v.light { rgba(1.0, 1.0, 1.0, 0.55) } else { rgba(1.0, 1.0, 1.0, 0.13) }) { rt.FillRoundedRectangle(&rr(cr, 9.0), &b); }
        if let Some(b) = brocha(tinta(v.light, if v.light { 0.10 } else { 0.16 })) { rt.DrawRoundedRectangle(&rr(rc(cr.left + 0.5, cr.top + 0.5, cr.right - 0.5, cr.bottom - 0.5), 8.5), &b, 1.0, None); }
        if let Some(b) = brocha(tinta(v.light, 0.62)) { rt.DrawText(&utf16("\u{E721}"), &res.glifo, &rc(cr.left + 8.0, cr.top, cr.left + 30.0, cr.bottom), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
        let tx = cr.left + 34.0;
        let tw = cr.right - 10.0 - tx;
        let txt = utf16(v.texto);
        if let Ok(lay) = res.dw.CreateTextLayout(&txt, &res.campo, tw.max(1.0), CAMPO_H) {
            // (si no cabe, se ve el final, donde se escribe)
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = lay.GetMetrics(&mut m);
            let corre = (m.widthIncludingTrailingWhitespace - tw + 2.0).max(0.0);
            let pos_x = |i: usize| { let (mut x, mut y) = (0.0f32, 0.0f32); let mut hm = DWRITE_HIT_TEST_METRICS::default(); let _ = lay.HitTestTextPosition(i as u32, false, &mut x, &mut y, &mut hm); x };
            rt.PushAxisAlignedClip(&rc(tx - 1.0, cr.top, cr.right - 8.0, cr.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
            if v.sel_txt.0 != v.sel_txt.1 {
                let (a, b) = (pos_x(v.sel_txt.0) - corre, pos_x(v.sel_txt.1) - corre);
                if let Some(br) = brocha(crate::profiles::accent(0.35)) { rt.FillRectangle(&rc(tx + a, cr.top + 8.0, tx + b, cr.bottom - 8.0), &br); }
            }
            if txt.is_empty() {
                if let Some(b) = brocha(tinta(v.light, 0.45)) { rt.DrawText(&utf16(i18n::t("Buscar")), &res.campo, &rc(tx, cr.top, cr.right - 10.0, cr.bottom), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            } else if let Some(b) = brocha(tinta(v.light, 0.95)) {
                rt.DrawTextLayout(Vector2 { X: tx - corre, Y: cr.top }, &lay, &b, D2D1_DRAW_TEXT_OPTIONS_NONE);
            }
            // El caret, del color de acento (un detalle pequeño)
            if let Some(c) = v.caret {
                let x = (tx + pos_x(c) - corre).round() + 0.5;
                if let Some(b) = brocha(crate::profiles::accent(1.0)) { rt.FillRectangle(&rc(x - 0.75, cr.top + 8.0, x + 0.75, cr.bottom - 8.0), &b); }
            }
            rt.PopAxisAlignedClip();
        }
        // ---- rejilla
        let lay = Lay::de(v.w, v.h);
        let por = lay.por_pagina();
        let n = v.items.len();
        let total = paginas(n, por);
        if n == 0 {
            let t = if v.cargando { i18n::t("Cargando las apps…") } else if v.texto.trim().is_empty() { i18n::t("No hay apps") } else { i18n::t("Sin resultados") };
            if let Some(b) = brocha(tinta(v.light, 0.62)) { rt.DrawText(&utf16(t), &res.aviso, &rc(0.0, v.h / 2.0 - 40.0, v.w, v.h / 2.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
        }
        let sombra = brocha(if v.light { rgba(1.0, 1.0, 1.0, 0.45) } else { rgba(0.0, 0.0, 0.0, 0.45) });
        let letra = brocha(tinta(v.light, 0.94));
        let p0 = v.off.floor().max(0.0) as usize;
        for pag in p0..=(p0 + 1).min(total - 1) {
            let dx = (pag as f32 - v.off) * v.w;
            if dx.abs() >= v.w { continue; }
            for (j, (nombre, bmp)) in v.items.iter().enumerate().skip(pag * por).take(por) {
                let (x, y) = lay.centro(j);
                let x = x + dx;
                let ir = rc(x - ICONO / 2.0, y - ICONO / 2.0, x + ICONO / 2.0, y + ICONO / 2.0);
                // Elegida (teclado) o con el ratón encima: un cuadro suave detrás
                let marca = if v.sel == Some(j) { Some(if v.light { 0.10 } else { 0.20 }) } else if v.hover == Some(j) { Some(if v.light { 0.06 } else { 0.11 }) } else { None };
                if let Some(a) = marca {
                    if let Some(b) = brocha(tinta(v.light, a)) { rt.FillRoundedRectangle(&rr(rc(ir.left - 12.0, ir.top - 10.0, ir.right + 12.0, ir.bottom + 30.0), 16.0), &b); }
                }
                match bmp {
                    Some(b) => rt.DrawBitmap(b, Some(&ir), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None),
                    // Aún sin icono: su sitio, apenas marcado
                    None => if let Some(b) = brocha(tinta(v.light, 0.08)) { rt.FillRoundedRectangle(&rr(rc(ir.left + 6.0, ir.top + 6.0, ir.right - 6.0, ir.bottom - 6.0), 14.0), &b); },
                }
                let nr = rc(x - lay.dx / 2.0 + 6.0, ir.bottom + 6.0, x + lay.dx / 2.0 - 6.0, ir.bottom + 24.0);
                let t = utf16(nombre);
                if let Some(s) = &sombra { rt.DrawText(&t, &res.nombre, &rc(nr.left, nr.top + 1.0, nr.right, nr.bottom + 1.0), s, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
                if let Some(b) = &letra { rt.DrawText(&t, &res.nombre, &nr, b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL); }
            }
        }
        // ---- puntos de las páginas (con una sola, nada)
        if total > 1 {
            for (i, r) in puntos(total, v.w, v.h).iter().enumerate() {
                let cerca = (1.0 - (i as f32 - v.off).abs()).clamp(0.0, 1.0);
                if let Some(b) = brocha(tinta(v.light, 0.32 + 0.63 * cerca)) {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: (r.left + r.right) / 2.0, Y: (r.top + r.bottom) / 2.0 }, radiusX: PUNTO / 2.0, radiusY: PUNTO / 2.0 }, &b);
                }
            }
        }
        rt.SetTransform(&popup::IDENTITY);
        if capa { rt.PopLayer(); }
    }
}

/// Sitio de cada punto de página (DIP): una fila centrada sobre el hueco de abajo.
fn puntos(total: usize, w: f32, h: f32) -> Vec<D2D_RECT_F> {
    let ancho = total as f32 * PUNTO + (total as f32 - 1.0) * PUNTO_HUECO;
    let (x0, y) = ((w - ancho) / 2.0, h - ABAJO + 22.0);
    (0..total).map(|i| { let x = x0 + i as f32 * (PUNTO + PUNTO_HUECO); rc(x, y, x + PUNTO, y + PUNTO) }).collect()
}

// ---------------------------------------------------------------- ventana

struct Lp {
    hwnd: HWND,
    gpu: Option<desk::Gpu>,
    res: Option<Res>,
    s: f32,
    w: f32, h: f32,
    /// Entrada (0..1) y hacia dónde va
    p: f32,
    abriendo: bool,
    ultimo: Instant,
    /// Página elegida y la que se ve (con decimales mientras se pasa)
    pagina: usize,
    off: f32,
    campo: crate::textfield::TextField,
    caret_on: bool,
    apps: Vec<Ap>,
    /// Las que quedan con lo escrito (índices de `apps`)
    vis: Vec<usize>,
    sel: Option<usize>,
    hover: Option<usize>,
    down: Option<Option<usize>>,
    acum: i32,
    cargando: bool,
    px: u32,
    fondo: Option<ID2D1Bitmap>,
    hecho: Option<ID2D1Bitmap1>,
    light: bool,
    /// Iconos ya subidos a la GPU (por lo que abren)
    bmps: HashMap<String, ID2D1Bitmap>,
    /// Ventana que estaba delante (vuelve a ella al cerrar sin abrir nada)
    previa: HWND,
    abrir: Option<String>,
}

thread_local! { static LP: RefCell<Option<Lp>> = const { RefCell::new(None) }; }

fn con<R>(f: impl FnOnce(&mut Lp) -> R) -> Option<R> { LP.with(|m| m.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f))) }

/// ¿Está a la vista?
pub fn abierto() -> bool { LP.with(|m| m.try_borrow().map(|g| g.is_some()).unwrap_or(true)) }

/// Abre el Launchpad o, si ya estaba, lo cierra (el icono del Dock, el buscador y el atajo).
pub fn alternar() { if abierto() { cerrar(None); } else { abrir(); } }

fn abrir() {
    let pm = crate::pantallas::dock();
    let m = pm.rc;
    if m.right <= m.left || m.bottom <= m.top { return; }
    unsafe {
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(HMONITOR(pm.hm as _), MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() || dx == 0 { dx = 96; }
        let s = dx as f32 / 96.0;
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let clase = w!("GlassbarLaunchpad");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: clase, hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let previa = GetForegroundWindow();
        let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP, clase, w!("Launchpad"), WS_POPUP,
            m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, Some(hinst.into()), None) else { return };
        VENTANA.store(h.0 as isize, Ordering::Relaxed);
        let (w, hh) = ((m.right - m.left) as f32 / s, (m.bottom - m.top) as f32 / s);
        let px = (ICONO * s).ceil().clamp(16.0, 256.0) as u32;
        let mut campo = crate::textfield::TextField::new("Buscar", 60);
        campo.focus();
        let gpu = desk::make_target_s(h, s);
        let light = popup::light_theme();
        LP.with(|c| *c.borrow_mut() = Some(Lp {
            hwnd: h, gpu, res: Res::new(), s, w, h: hh, p: 0.0, abriendo: true, ultimo: Instant::now(), pagina: 0, off: 0.0,
            campo, caret_on: true, apps: Vec::new(), vis: Vec::new(), sel: None, hover: None, down: None, acum: 0, cargando: true, px,
            fondo: None, hecho: None, light, bmps: HashMap::new(), previa, abrir: None,
        }));
        // Lo que ya se sabía de otra vez sale ya; lo que falte (o si es viejo), lo trae el hilo
        datos();
        pedir(px);
        con(|lp| {
            if let Some(g) = &lp.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { lp.fondo = crate::fondo::under_rt(&rt, s, Some(h)).map(|b| b.0); } }
            pintar(lp);
        });
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
        let _ = SetFocus(Some(h));
        // El Dock, por encima (como en macOS: sigue a mano para abrir otra app o cerrar el Launchpad)
        crate::dock::al_frente();
        SetTimer(Some(h), T_ANIM, 8, None);
        SetTimer(Some(h), T_CARET, 530, None);
    }
}

/// Trae lo que haya sacado el hilo (las apps y sus iconos) y rehace la lista.
fn datos() {
    let (apps, hecho, px) = {
        let c = CACHE.lock().unwrap();
        match c.as_ref() { Some(c) => (c.apps.clone(), c.hecho, c.px), None => (Vec::new(), false, 0) }
    };
    con(|lp| {
        // (iconos de otro tamaño, de otra pantalla: sirven hasta que lleguen los buenos)
        lp.apps = apps;
        lp.cargando = !hecho || px != lp.px || CARGANDO.load(Ordering::SeqCst);
        refiltrar(lp, false);
    });
}

/// Vuelve a filtrar con lo escrito. `nuevo`: cambió el texto (vuelve a la primera página y, si hay algo
/// escrito, elige la primera).
fn refiltrar(lp: &mut Lp, nuevo: bool) {
    let claves: Vec<String> = lp.apps.iter().map(|a| a.clave.clone()).collect();
    let antes = lp.sel.and_then(|i| lp.vis.get(i)).map(|&i| lp.apps.get(i).map(|a| a.abrir.clone())).flatten();
    lp.vis = filtrar(&claves, &lp.campo.text());
    let escrito = !lp.campo.text().trim().is_empty();
    if nuevo {
        lp.sel = (escrito && !lp.vis.is_empty()).then_some(0);
        ir_a(lp, 0);
    } else {
        lp.sel = antes.and_then(|a| lp.vis.iter().position(|&i| lp.apps[i].abrir == a)).or(if escrito && !lp.vis.is_empty() { Some(0) } else { None });
        let total = paginas(lp.vis.len(), Lay::de(lp.w, lp.h).por_pagina());
        if lp.pagina >= total { ir_a(lp, total - 1); }
    }
    lp.hover = None;
}

/// Pasa a la página `p` (con su deslizamiento, salvo sin animaciones).
fn ir_a(lp: &mut Lp, p: usize) {
    let total = paginas(lp.vis.len(), Lay::de(lp.w, lp.h).por_pagina());
    lp.pagina = p.min(total - 1);
    if crate::deskv3::reduced() { lp.off = lp.pagina as f32; }
    lp.ultimo = Instant::now();
    unsafe { SetTimer(Some(lp.hwnd), T_ANIM, 8, None); }
}

/// Empieza a cerrarse; al acabar, abre `abrir` (si se eligió una app).
fn cerrar(abrir: Option<String>) {
    con(|lp| {
        if !lp.abriendo { return; }
        lp.abriendo = false;
        lp.abrir = abrir;
        lp.hover = None;
        lp.ultimo = Instant::now();
        unsafe { SetTimer(Some(lp.hwnd), T_ANIM, 8, None); }
    });
}

/// Ya cerrado: fuera la ventana; y la app elegida o, si no, la ventana de antes delante.
fn terminar() {
    let Some(lp) = LP.with(|c| c.borrow_mut().take()) else { return };
    VENTANA.store(0, Ordering::Relaxed);
    unsafe { let _ = DestroyWindow(lp.hwnd); }
    match lp.abrir {
        Some(t) => sys::open(&t),
        None => unsafe { if !lp.previa.0.is_null() && IsWindow(Some(lp.previa)).as_bool() { let _ = SetForegroundWindow(lp.previa); } },
    }
}

impl Lp {
    fn lay(&self) -> Lay { Lay::de(self.w, self.h) }
    /// Avanza las animaciones. true mientras algo se mueve.
    fn avanzar(&mut self) -> bool {
        let ahora = Instant::now();
        let dt = crate::card::paso(ahora.duration_since(self.ultimo).as_secs_f32().min(0.05));
        self.ultimo = ahora;
        let quieto = crate::deskv3::reduced();
        let dur = if quieto { 0.001 } else { DURA };
        let antes = (self.p, self.off);
        self.p = if self.abriendo { (self.p + dt / dur).min(1.0) } else { (self.p - dt / dur).max(0.0) };
        let to = self.pagina as f32;
        if quieto { self.off = to; } else {
            self.off += (to - self.off) * (1.0 - (-dt / 0.075).exp());
            if (to - self.off).abs() < 0.002 { self.off = to; }
        }
        (self.p, self.off) != antes
    }

    /// Lo que hay bajo un punto (DIP): una app (índice de `vis`) si la entrada ya acabó.
    fn app_en(&self, x: f32, y: f32) -> Option<usize> {
        if self.p < 1.0 || (self.off - self.pagina as f32).abs() > 0.05 { return None; }
        let lay = self.lay();
        let k = lay.en(x, y)?;
        let i = self.pagina * lay.por_pagina() + k;
        (i < self.vis.len()).then_some(i)
    }

    /// Punto de página bajo (x, y), con algo de margen.
    fn punto_en(&self, x: f32, y: f32) -> Option<usize> {
        let total = paginas(self.vis.len(), self.lay().por_pagina());
        if total < 2 { return None; }
        puntos(total, self.w, self.h).iter().position(|r| x >= r.left - 6.0 && x <= r.right + 6.0 && y >= r.top - 8.0 && y <= r.bottom + 8.0)
    }

    fn en_campo(&self, x: f32, y: f32) -> bool {
        let cx = self.w / 2.0;
        x >= cx - CAMPO_W / 2.0 && x <= cx + CAMPO_W / 2.0 && y >= CAMPO_Y && y <= CAMPO_Y + CAMPO_H
    }

    /// Elige `i` (índice de `vis`) y lleva a su página.
    fn elegir(&mut self, i: usize) {
        if self.vis.is_empty() { return; }
        let i = i.min(self.vis.len() - 1);
        self.sel = Some(i);
        let p = i / self.lay().por_pagina();
        if p != self.pagina { ir_a(self, p); }
    }
}

fn pintar(lp: &mut Lp) {
    let Some(g) = lp.gpu.clone() else { return };
    let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() else { return };
    if lp.res.is_none() { return; }
    let (s, w, h) = (lp.s, lp.w, lp.h);
    if lp.hecho.is_none() { lp.hecho = fondo_hecho(&g.dc, lp.fondo.as_ref(), w, h, s, lp.light); }
    // Iconos que faltan en la GPU (solo los de las páginas a la vista)
    let lay = lp.lay();
    let por = lay.por_pagina();
    let p0 = lp.off.floor().max(0.0) as usize;
    let rango = (p0 * por)..((p0 + 2) * por).min(lp.vis.len());
    for j in rango {
        let a = &lp.apps[lp.vis[j]];
        if lp.bmps.contains_key(&a.abrir) { continue; }
        let Some(px) = a.icono.as_ref() else { continue };
        if let Some(b) = subir(&rt, px) { lp.bmps.insert(a.abrir.clone(), b); }
    }
    let texto = lp.campo.text();
    let (sa, sb) = lp.campo.selection();
    let u = |i: usize| texto.chars().take(i).map(char::len_utf16).sum::<usize>();
    let v = Vista {
        w, h, k: suave(lp.p), off: lp.off, light: lp.light, texto: &texto,
        caret: (lp.caret_on && lp.abriendo).then(|| u(lp.campo.caret_pos())), sel_txt: (u(sa), u(sb)),
        items: lp.vis.iter().map(|&i| { let a = &lp.apps[i]; (a.nombre.as_str(), lp.bmps.get(&a.abrir).cloned()) }).collect(),
        sel: lp.sel, hover: lp.hover, cargando: lp.cargando,
    };
    let Some(res) = lp.res.as_ref() else { return };
    unsafe {
        rt.BeginDraw();
        pintar_en(&rt, res, lp.hecho.as_ref(), &v);
        if rt.EndDraw(None, None).is_err() || g.swap.Present(0, windows::Win32::Graphics::Dxgi::DXGI_PRESENT(0)).is_err() {
            // Se perdió el dispositivo: se rehace todo en el próximo fotograma
            lp.gpu = desk::make_target_s(lp.hwnd, s);
            lp.hecho = None;
            lp.bmps.clear();
            if let Some(g) = &lp.gpu { if let Ok(rt) = g.dc.cast::<ID2D1RenderTarget>() { lp.fondo = crate::fondo::under_rt(&rt, s, Some(lp.hwnd)).map(|b| b.0); } }
        }
    }
}

fn redibujar() { con(pintar); }

/// Sube un icono cuadrado (BGRA premultiplicado, del lado que sea) a la GPU.
fn subir(rt: &ID2D1RenderTarget, px: &[u8]) -> Option<ID2D1Bitmap> {
    let side = ((px.len() / 4) as f32).sqrt().round() as u32;
    if side == 0 || (side * side * 4) as usize != px.len() { return None; }
    let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: side, height: side }, Some(px.as_ptr() as _), side * 4, &bp).ok() }
}

/// Abre la app `i` (índice de `vis`) y cierra.
fn abrir_app(i: usize) {
    let t = con(|lp| lp.vis.get(i).and_then(|&j| lp.apps.get(j)).map(|a| a.abrir.clone())).flatten();
    if let Some(t) = t { cerrar(Some(t)); }
}

extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let xy = || con(|l| (((lp.0 & 0xFFFF) as i16) as f32 / l.s, (((lp.0 >> 16) & 0xFFFF) as i16) as f32 / l.s)).unwrap_or((0.0, 0.0));
    match msg {
        WM_TIMER if wp.0 == T_ANIM => {
            let estado = con(|l| { let mov = l.avanzar(); pintar(l); (mov, l.abriendo, l.p) });
            match estado {
                Some((_, false, p)) if p <= 0.0 => terminar(),
                Some((false, true, _)) => unsafe { let _ = KillTimer(Some(h), T_ANIM); },
                _ => {}
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == T_CARET => {
            con(|l| l.caret_on = !l.caret_on);
            redibujar();
            LRESULT(0)
        }
        WM_LP_DATOS => { datos(); redibujar(); LRESULT(0) }
        WM_MOUSEMOVE => {
            let (x, y) = xy();
            let cambio = con(|l| { let a = l.app_en(x, y); let c = a != l.hover; l.hover = a; c }).unwrap_or(false);
            if cambio { redibujar(); }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = xy();
            con(|l| l.down = Some(l.app_en(x, y)));
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = xy();
            // (solo si se pulsó aquí: si no, el clic que lo abrió desde el Dock lo cerraba al soltarse)
            let Some(Some((down, app, punto, campo))) = con(|l| l.down.take().map(|d| (d, l.app_en(x, y), l.punto_en(x, y), l.en_campo(x, y)))) else { return LRESULT(0) };
            match (down, app, punto) {
                (Some(a), Some(b), _) if a == b => abrir_app(b),
                (_, _, Some(p)) => { con(|l| ir_a(l, p)); }
                _ if campo => {}
                (None, None, None) => cerrar(None),
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | 0x020E /* WM_MOUSEHWHEEL */ => {
            let d = ((wp.0 >> 16) & 0xFFFF) as i16 as i32;
            // (la horizontal va al revés: a la derecha, la siguiente)
            let d = if msg == WM_MOUSEWHEEL { d } else { -d };
            con(|l| {
                let paso = rueda(&mut l.acum, d);
                if paso != 0 {
                    let total = paginas(l.vis.len(), l.lay().por_pagina()) as i32;
                    let p = (l.pagina as i32 + paso).clamp(0, total - 1) as usize;
                    if p != l.pagina { l.hover = None; ir_a(l, p); }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            match vk {
                VK_ESCAPE => cerrar(None),
                VK_RETURN => {
                    let i = con(|l| l.sel.or(if l.vis.is_empty() { None } else { Some(0) })).flatten();
                    if let Some(i) = i { abrir_app(i); }
                }
                VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_TAB => {
                    con(|l| {
                        let n = l.vis.len();
                        if n == 0 { return; }
                        let lay = l.lay();
                        let atras = vk == VK_LEFT || (vk == VK_TAB && unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
                        match l.sel {
                            // Sin nada elegido, ← → pasan de página y ↑ ↓ eligen la primera de la que se ve
                            None if matches!(vk, VK_LEFT | VK_RIGHT) => {
                                let total = paginas(n, lay.por_pagina());
                                let p = if atras { l.pagina.saturating_sub(1) } else { (l.pagina + 1).min(total - 1) };
                                ir_a(l, p);
                            }
                            None => l.elegir(l.pagina * lay.por_pagina()),
                            Some(s) => {
                                let d = match vk { VK_LEFT => Dir::Izq, VK_RIGHT => Dir::Der, VK_UP => Dir::Arriba, VK_DOWN => Dir::Abajo, _ if atras => Dir::Izq, _ => Dir::Der };
                                l.elegir(mover(s, n, &lay, d));
                            }
                        }
                    });
                }
                VK_PRIOR | VK_NEXT => {
                    con(|l| {
                        let total = paginas(l.vis.len(), l.lay().por_pagina());
                        let p = if vk == VK_PRIOR { l.pagina.saturating_sub(1) } else { (l.pagina + 1).min(total - 1) };
                        l.sel = None;
                        ir_a(l, p);
                    });
                }
                _ => {
                    let cambio = con(|l| {
                        let ev = l.campo.key(vk.0);
                        l.caret_on = true;
                        let c = ev == Some(crate::textfield::Ev::Changed);
                        if c { refiltrar(l, true); }
                        ev.is_some()
                    }).unwrap_or(false);
                    if !cambio { return unsafe { DefWindowProcW(h, msg, wp, lp) }; }
                }
            }
            redibujar();
            LRESULT(0)
        }
        WM_CHAR => {
            let Some(c) = char::from_u32(wp.0 as u32) else { return LRESULT(0) };
            con(|l| {
                l.caret_on = true;
                if l.campo.chr(c) == crate::textfield::Ev::Changed { refiltrar(l, true); }
            });
            redibujar();
            LRESULT(0)
        }
        WM_ACTIVATE if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE => { cerrar(None); LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_SETTINGCHANGE => {
            // Cambió el tema: el velo y la tinta del otro
            con(|l| { let lt = popup::light_theme(); if lt != l.light { l.light = lt; l.hecho = None; } });
            redibujar();
            unsafe { DefWindowProcW(h, msg, wp, lp) }
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => { cerrar(None); unsafe { DefWindowProcW(h, msg, wp, lp) } }
        WM_DESTROY => {
            unsafe { let _ = KillTimer(Some(h), T_ANIM); let _ = KillTimer(Some(h), T_CARET); }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, wp, lp) },
    }
}

// ---------------------------------------------------------------- capturas (`MACBAR_LAUNCHPADSHOT`)

/// `MACBAR_LAUNCHPADSHOT=<carpeta>`: pinta el Launchpad fuera de pantalla (sin ventanas) sobre el fondo de
/// escritorio del monitor principal, siempre con las apps de la demostración, y guarda
/// `<carpeta>\launchpad_<estado>.png` (oscuro y claro, buscando, sin resultados, la segunda página, a
/// medio pasar de página, entrando y con el ratón encima) e `icono_dock.png` (el icono del Dock a varios
/// tamaños). `MACBAR_LAUNCHPADSHOT_IDIOMA=en`: en inglés. No lee ni escribe nada de Glassbar.
pub fn shot(dir: &str) -> i32 {
    use desk::shot::{bitmap, device, primary_monitor, read_back, save_png};
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    crate::profiles::load_accent();
    i18n::force(std::env::var("MACBAR_LAUNCHPADSHOT_IDIOMA").unwrap_or_default().eq_ignore_ascii_case("en"));
    let log = |s: &str| { let _ = std::fs::write(format!("{dir}\\launchpadshot.txt"), format!("{s}\n")); };
    let Some((dc, _dev)) = device() else { log("sin dispositivo de Direct2D"); return 2 };
    let Ok(rt) = dc.cast::<ID2D1RenderTarget>() else { return 2 };
    let Some(res) = Res::new() else { log("sin DirectWrite"); return 2 };
    // 1920 × 1080 a 150 %: la pantalla de referencia
    const S: f32 = 1.5;
    let (w, h) = (1280.0f32, 720.0f32);
    let (pw, ph) = ((w * S) as u32, (h * S) as u32);
    let mon = primary_monitor();
    let px = (ICONO * S).ceil() as u32;
    let wic: Option<IWICImagingFactory> = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() };
    let mut apps: Vec<(String, String, Option<ID2D1Bitmap>)> = demo_apps().into_iter().map(|(n, p)| {
        let b = wic.as_ref().and_then(|wic| icono_de(wic, &Fuente::Ruta(p.clone()), px)).and_then(|v| subir(&rt, &v));
        (n.to_string(), search::fold(n), b)
    }).collect();
    apps.sort_by(|a, b| a.1.cmp(&b.1));
    let sin_icono = apps.iter().filter(|a| a.2.is_none()).count();
    let claves: Vec<String> = apps.iter().map(|a| a.1.clone()).collect();
    // Fondo: todo el monitor principal, como si la ventana lo cubriera
    crate::fondo::set_shot_window(Some((mon, mon)));
    let wall = crate::fondo::under_rt(&rt, S, None).map(|b| b.0);
    crate::fondo::set_shot_window(None);
    let mut fondos: HashMap<bool, Option<ID2D1Bitmap1>> = HashMap::new();
    struct Estado { nombre: &'static str, light: bool, q: &'static str, k: f32, off: f32, sel: Option<usize>, hover: Option<usize> }
    let estados = [
        Estado { nombre: "oscuro", light: false, q: "", k: 1.0, off: 0.0, sel: None, hover: None },
        Estado { nombre: "claro", light: true, q: "", k: 1.0, off: 0.0, sel: None, hover: Some(2) },
        Estado { nombre: "buscar", light: false, q: "mo", k: 1.0, off: 0.0, sel: Some(0), hover: None },
        Estado { nombre: "buscar_claro", light: true, q: "con", k: 1.0, off: 0.0, sel: Some(0), hover: None },
        Estado { nombre: "sin_resultados", light: false, q: "zzz", k: 1.0, off: 0.0, sel: None, hover: None },
        Estado { nombre: "pagina2", light: false, q: "", k: 1.0, off: 1.0, sel: None, hover: None },
        Estado { nombre: "pasando", light: false, q: "", k: 1.0, off: 0.45, sel: None, hover: None },
        Estado { nombre: "entrando", light: false, q: "", k: suave(0.35), off: 0.0, sel: None, hover: None },
        Estado { nombre: "seleccion", light: false, q: "", k: 1.0, off: 0.0, sel: Some(9), hover: Some(3) },
    ];
    let mut fallos = Vec::new();
    for e in &estados {
        let fondo = fondos.entry(e.light).or_insert_with(|| fondo_hecho(&dc, wall.as_ref(), w, h, S, e.light)).clone();
        let vis = filtrar(&claves, e.q);
        let qn = e.q.chars().count();
        let v = Vista {
            w, h, k: e.k, off: e.off, light: e.light, texto: e.q, caret: Some(qn), sel_txt: (0, 0),
            items: vis.iter().map(|&i| (apps[i].0.as_str(), apps[i].2.clone())).collect(), sel: e.sel, hover: e.hover, cargando: false,
        };
        let ok = (|| unsafe {
            let target = bitmap(&dc, pw, ph, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
            dc.SetTarget(&target);
            dc.SetDpi(96.0 * S, 96.0 * S);
            rt.BeginDraw();
            // (debajo, lo que se ve a medio entrar: el escritorio tal cual)
            rt.Clear(Some(&rgba(0.0, 0.0, 0.0, 1.0)));
            if let Some(b) = &wall { rt.DrawBitmap(b, Some(&rc(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
            let lpar = D2D1_LAYER_PARAMETERS { contentBounds: rc(-1e6, -1e6, 1e6, 1e6), geometricMask: std::mem::ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: popup::IDENTITY, opacity: 1.0, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS_NONE };
            // (pintar_en limpia su lienzo: aquí va en una capa para componerse encima del escritorio)
            rt.PushLayer(&lpar, None);
            pintar_en(&rt, &res, fondo.as_ref(), &v);
            rt.PopLayer();
            rt.EndDraw(None, None).ok()?;
            dc.SetTarget(None);
            let bytes = read_back(&dc, &target, pw, ph)?;
            save_png(&format!("{dir}\\launchpad_{}.png", e.nombre), pw, ph, &bytes)
        })();
        if ok.is_none() { fallos.push(e.nombre); }
    }
    // El icono del Dock: 40, 48, 58, 80 DIP a 150 % sobre oscuro y sobre claro
    let tams = [40.0f32, 48.0, 58.0, 80.0];
    let (iw, ih) = (420.0f32, 220.0f32);
    let ok = (|| unsafe {
        let target = bitmap(&dc, (iw * S) as u32, (ih * S) as u32, 96.0 * S, D2D1_BITMAP_OPTIONS_TARGET)?;
        dc.SetTarget(&target);
        dc.SetDpi(96.0 * S, 96.0 * S);
        rt.BeginDraw();
        rt.Clear(Some(&rgba(0.12, 0.12, 0.14, 1.0)));
        let b = rt.CreateSolidColorBrush(&rgba(0.93, 0.93, 0.95, 1.0), None).ok()?;
        rt.FillRectangle(&rc(0.0, ih / 2.0, iw, ih), &b);
        let mut x = 20.0;
        for t in tams {
            let p = (t * S).round() as u32;
            let v = icono(p);
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            let bm = rt.CreateBitmap(D2D_SIZE_U { width: p, height: p }, Some(v.as_ptr() as _), p * 4, &bp).ok()?;
            for y0 in [(ih / 2.0 - t) / 2.0, ih / 2.0 + (ih / 2.0 - t) / 2.0] {
                rt.DrawBitmap(&bm, Some(&rc(x, y0, x + t, y0 + t)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            }
            x += t + 24.0;
        }
        rt.EndDraw(None, None).ok()?;
        dc.SetTarget(None);
        let bytes = read_back(&dc, &target, (iw * S) as u32, (ih * S) as u32)?;
        save_png(&format!("{dir}\\icono_dock.png"), (iw * S) as u32, (ih * S) as u32, &bytes)
    })();
    if ok.is_none() { fallos.push("icono_dock"); }
    let lay = Lay::de(w, h);
    log(&format!("{} apps ({} sin icono), {} × {} por página, {} páginas; fondo: {}; fallos: {}", apps.len(), sin_icono, lay.cols, lay.filas,
        paginas(apps.len(), lay.por_pagina()), if wall.is_some() { "sí" } else { "no" }, if fallos.is_empty() { "ninguno".into() } else { fallos.join(", ") }));
    if fallos.is_empty() { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuantos_caben_por_pagina() {
        // 1920 × 1080 a 150 % (1280 × 720 DIP): 7 × 3
        let l = Lay::de(1280.0, 720.0);
        assert_eq!((l.cols, l.filas), (7, 3));
        // 1920 × 1080 a 100 %: el máximo, 7 × 5 (como macOS)
        let l = Lay::de(1920.0, 1080.0);
        assert_eq!((l.cols, l.filas), (7, 5));
        assert_eq!(l.por_pagina(), 35);
        // Pantallas pequeñas o estrechas: nunca menos de 3 × 2
        let l = Lay::de(500.0, 300.0);
        assert_eq!((l.cols, l.filas), (3, 2));
        // Vertical (1080 × 1920 a 100 %): pocas columnas, todas las filas
        let l = Lay::de(1080.0, 1920.0);
        assert!(l.cols <= 7 && l.filas == 5);
        // La rejilla cabe en la pantalla y deja libres el campo de arriba y los puntos de abajo
        for (w, h) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0), (800.0, 600.0)] {
            let l = Lay::de(w, h);
            assert!(l.x0 >= 0.0 && l.x0 + l.dx * l.cols as f32 <= w + 0.01, "{w}×{h}");
            assert!(l.y0 >= ARRIBA - 0.01 && l.y0 + l.dy * l.filas as f32 <= h - ABAJO + 0.01, "{w}×{h}");
            assert!(l.dx >= ICONO && l.dy >= ICONO + 20.0, "{w}×{h}: celdas demasiado pequeñas");
            // Cada celda se encuentra por su centro
            for k in 0..l.por_pagina() { let (x, y) = l.centro(k); assert_eq!(l.en(x, y), Some(k)); }
            // Entre dos filas o fuera de la rejilla, nada
            assert_eq!(l.en(1.0, 1.0), None);
        }
    }

    #[test]
    fn paginas_por_numero_de_apps() {
        assert_eq!(paginas(0, 35), 1);
        assert_eq!(paginas(1, 35), 1);
        assert_eq!(paginas(35, 35), 1);
        assert_eq!(paginas(36, 35), 2);
        assert_eq!(paginas(100, 21), 5);
        assert_eq!(paginas(5, 0), 5);
    }

    #[test]
    fn filtro_al_escribir() {
        let nombres = ["Bloc de notas", "Calculadora", "Calendario", "Microsoft Edge", "Configuración", "Visual Studio Code", "Correo"];
        let mut claves: Vec<String> = nombres.iter().map(|n| search::fold(n)).collect();
        claves.sort();
        let nombre = |i: usize| claves[i].clone();
        // Sin nada escrito: todas, en orden
        assert_eq!(filtrar(&claves, "  "), (0..claves.len()).collect::<Vec<_>>());
        // Lo que empieza por lo escrito va primero; sin tildes ni mayúsculas
        // (entre las dos, como el buscador: antes la más corta)
        let v = filtrar(&claves, "CAL");
        assert_eq!(v.iter().map(|&i| nombre(i)).collect::<Vec<_>>(), vec!["calendario", "calculadora"]);
        let v = filtrar(&claves, "configuracion");
        assert_eq!(nombre(v[0]), "configuracion");
        // Por palabras e iniciales
        assert_eq!(nombre(filtrar(&claves, "edge")[0]), "microsoft edge");
        assert_eq!(nombre(filtrar(&claves, "vsc")[0]), "visual studio code");
        // Las letras sueltas en orden solo si no hay nada mejor
        assert_eq!(nombre(filtrar(&claves, "vscode")[0]), "visual studio code");
        assert!(filtrar(&claves, "co").iter().all(|&i| { let n = nombre(i); n.starts_with("co") || n.split(' ').any(|w| w.starts_with("co")) }));
        // Nada que ver
        assert!(filtrar(&claves, "zzz").is_empty());
    }

    #[test]
    fn la_seleccion_se_mueve_por_la_rejilla() {
        let l = Lay::de(1280.0, 720.0); // 7 × 3 = 21
        assert_eq!(l.por_pagina(), 21);
        let n = 30;
        assert_eq!(mover(0, n, &l, Dir::Izq), 0);
        assert_eq!(mover(0, n, &l, Dir::Der), 1);
        // Del final de una página a la siguiente
        assert_eq!(mover(20, n, &l, Dir::Der), 21);
        assert_eq!(mover(21, n, &l, Dir::Izq), 20);
        assert_eq!(mover(29, n, &l, Dir::Der), 29);
        // Arriba y abajo, por la columna y sin salir de la página
        assert_eq!(mover(3, n, &l, Dir::Abajo), 10);
        assert_eq!(mover(10, n, &l, Dir::Arriba), 3);
        assert_eq!(mover(3, n, &l, Dir::Arriba), 3);
        assert_eq!(mover(17, n, &l, Dir::Abajo), 17);
        // Bajo ella no hay ninguna pero sí en la fila de abajo: la última
        assert_eq!(mover(5, 9, &l, Dir::Abajo), 8);
        assert_eq!(mover(0, 0, &l, Dir::Der), 0);
    }

    #[test]
    fn la_rueda_pasa_paginas_por_muescas() {
        let mut a = 0;
        assert_eq!(rueda(&mut a, -120), 1);
        assert_eq!(rueda(&mut a, 120), -1);
        // Un panel táctil da poquito cada vez: pasa al juntar una muesca
        assert_eq!(rueda(&mut a, -40), 0);
        assert_eq!(rueda(&mut a, -40), 0);
        assert_eq!(rueda(&mut a, -40), 1);
        assert_eq!(a, 0);
        // Cambiar de sentido olvida lo de antes
        assert_eq!(rueda(&mut a, -100), 0);
        assert_eq!(rueda(&mut a, 120), -1);
    }

    #[test]
    fn icono_del_dock() {
        for px in [16u32, 48, 72, 120] {
            let v = icono(px);
            assert_eq!(v.len(), (px * px * 4) as usize);
            let a = |x: u32, y: u32| v[((y * px + x) * 4 + 3) as usize];
            // Esquinas transparentes, el centro opaco
            assert_eq!(a(0, 0), 0);
            assert_eq!(a(px - 1, px - 1), 0);
            assert_eq!(a(px / 2, px / 2), 255);
            // Premultiplicado: ningún canal por encima del alfa
            assert!(v.chunks(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
        }
        assert_eq!(icono(64), icono(64));
    }

    #[test]
    fn icono_pequeno_en_su_marco() {
        let n = 108;
        let mut v = vec![0u8; n * n * 4];
        let mut pon = |x: usize, y: usize, a: u8| v[(y * n + x) * 4 + 3] = a;
        // Marco de 1 px casi transparente (como lo da Windows) y, en medio, un icono de 32
        for i in 0..n { pon(i, 1, 48); pon(i, n - 2, 48); pon(1, i, 48); pon(n - 2, i, 48); }
        for y in 38..70 { for x in 38..70 { pon(x, y, 255); } }
        assert!(enmarcado(&v, n));
        // Un icono de verdad (lleno hasta cerca del borde, sin marco) no lo es
        let mut w = vec![0u8; n * n * 4];
        for y in 6..n - 6 { for x in 6..n - 6 { w[(y * n + x) * 4 + 3] = 255; } }
        assert!(!enmarcado(&w, n));
        // Ni el del Launchpad, ni uno vacío, ni uno de tamaño equivocado
        assert!(!enmarcado(&icono(108), 108));
        assert!(!enmarcado(&vec![0u8; n * n * 4], n));
        assert!(!enmarcado(&v, 100));
    }
}
