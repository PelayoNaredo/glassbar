//! Diseños de ventanas: guardar dónde está cada app y volver a colocarlas con un clic
//! («guardar diseño trabajo», «diseño trabajo»). También se guarda solo el de cada combinación de
//! pantallas y, al conectar o desconectar una, las ventanas vuelven a donde estaban con esas pantallas.
//! Archivo `disenos.txt`: «[nombre]» y una línea por ventana «ruta|estado|izq,arr,der,aba».

use std::collections::HashMap;
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Sitio { pub exe: String, pub estado: u32, pub rc: RECT }

fn archivo() -> String { crate::sys::config_dir() + "\\disenos.txt" }

pub fn leer_txt(s: &str) -> Vec<(String, Vec<Sitio>)> {
    let mut v: Vec<(String, Vec<Sitio>)> = Vec::new();
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(n) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) { v.push((n.to_string(), Vec::new())); continue; }
        let mut p = l.rsplitn(3, '|');
        let (Some(r), Some(e), Some(exe)) = (p.next(), p.next(), p.next()) else { continue };
        let n: Vec<i32> = r.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        let (Ok(estado), &[a, b, c, d]) = (e.parse(), &n[..]) else { continue };
        if let Some(last) = v.last_mut() { last.1.push(Sitio { exe: exe.to_string(), estado, rc: RECT { left: a, top: b, right: c, bottom: d } }); }
    }
    v
}

pub fn escribir_txt(v: &[(String, Vec<Sitio>)]) -> String {
    let mut s = String::new();
    for (n, sitios) in v {
        s += &format!("[{n}]\n");
        for x in sitios { s += &format!("{}|{}|{},{},{},{}\n", x.exe, x.estado, x.rc.left, x.rc.top, x.rc.right, x.rc.bottom); }
    }
    s
}

static TODO: Mutex<Option<Vec<(String, Vec<Sitio>)>>> = Mutex::new(None);

fn con<R>(f: impl FnOnce(&mut Vec<(String, Vec<Sitio>)>) -> R) -> R {
    let mut g = TODO.lock().unwrap();
    let v = g.get_or_insert_with(|| std::fs::read_to_string(archivo()).map(|s| leer_txt(&s)).unwrap_or_default());
    f(v)
}

fn guardar_archivo() { con(|v| { let _ = std::fs::write(archivo(), escribir_txt(v)); }); }

/// Los diseños con nombre (los automáticos por pantallas empiezan por «pantallas:» y no salen).
pub fn nombres() -> Vec<String> { con(|v| v.iter().filter(|x| !x.0.starts_with("pantallas:")).map(|x| x.0.clone()).collect()) }

/// Ventana → su sitio ahora (posición normal, en coordenadas de área de trabajo, y si está maximizada o minimizada).
fn sitio_de(h: HWND) -> Option<Sitio> {
    let exe = crate::sys::process_path(crate::sys::real_pid(h))?;
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(h, &mut wp).ok()? };
    Some(Sitio { exe, estado: wp.showCmd, rc: wp.rcNormalPosition })
}

fn ventanas_ahora() -> Vec<(HWND, Sitio)> {
    crate::sys::app_windows().into_iter().filter_map(|h| Some((h, sitio_de(h)?))).collect()
}

pub fn guardar(nombre: &str) -> usize {
    let s: Vec<Sitio> = ventanas_ahora().into_iter().map(|x| x.1).collect();
    let n = s.len();
    con(|v| { v.retain(|x| x.0 != nombre); v.push((nombre.to_string(), s)); });
    guardar_archivo();
    n
}

pub fn borrar(nombre: &str) { con(|v| v.retain(|x| x.0 != nombre)); guardar_archivo(); }

/// Empareja lo guardado con las ventanas de ahora: por programa, en orden.
pub fn emparejar<'a, T: Clone>(guardado: &'a [Sitio], ahora: &[(T, String)]) -> (Vec<(T, &'a Sitio)>, Vec<&'a Sitio>) {
    let mut libres: HashMap<String, Vec<T>> = HashMap::new();
    for (h, exe) in ahora { libres.entry(exe.to_lowercase()).or_default().push(h.clone()); }
    let (mut par, mut faltan) = (Vec::new(), Vec::new());
    for s in guardado {
        match libres.get_mut(&s.exe.to_lowercase()).filter(|l| !l.is_empty()) { Some(l) => par.push((l.remove(0), s)), None => faltan.push(s) }
    }
    (par, faltan)
}

fn colocar(h: HWND, s: &Sitio) {
    let mut wp = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe {
        if GetWindowPlacement(h, &mut wp).is_err() { return; }
        // Primero la posición normal y luego, si toca, maximizar (así cae en la pantalla correcta)
        wp.rcNormalPosition = s.rc;
        wp.showCmd = if s.estado == SW_SHOWMINIMIZED.0 as u32 { SW_SHOWMINNOACTIVE.0 as u32 } else if s.estado == SW_SHOWMAXIMIZED.0 as u32 { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNOACTIVATE.0 as u32 };
        wp.flags = WINDOWPLACEMENT_FLAGS(0);
        let _ = SetWindowPlacement(h, &wp);
    }
}

/// Recoloca; con `abrir`, lanza las apps que falten y las coloca al aparecer (hasta 10 s).
pub fn aplicar(nombre: &str, abrir: bool) -> bool {
    let Some(g) = con(|v| v.iter().find(|x| x.0 == nombre).map(|x| x.1.clone())) else { return false };
    let ahora: Vec<(isize, String)> = ventanas_ahora().into_iter().map(|(h, s)| (h.0 as isize, s.exe)).collect();
    let (par, faltan) = emparejar(&g, &ahora);
    for (h, s) in par { colocar(HWND(h as _), s); }
    if abrir {
        for s in faltan.into_iter().filter(|s| !s.exe.to_lowercase().contains("\\windowsapps\\")).cloned() {
            crate::sys::open(&s.exe);
            std::thread::spawn(move || {
                let t0 = std::time::Instant::now();
                while t0.elapsed().as_secs() < 10 {
                    std::thread::sleep(std::time::Duration::from_millis(400));
                    if let Some((h, _)) = ventanas_ahora().into_iter().find(|(_, x)| x.exe.eq_ignore_ascii_case(&s.exe)) {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        colocar(h, &s);
                        return;
                    }
                }
            });
        }
    }
    true
}

// ---------------------------------------------------------------- por pantallas (automático)
/// Firma de las pantallas conectadas: sus rectángulos ordenados.
pub fn firma() -> String {
    unsafe extern "system" fn cb(m: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> windows::core::BOOL {
        unsafe {
            let v = &mut *(lp.0 as *mut Vec<RECT>);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(m, &mut mi).as_bool() { v.push(mi.rcMonitor); }
            TRUE
        }
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut v as *mut _ as isize)); }
    let mut s: Vec<String> = v.iter().map(|r| format!("{},{},{},{}", r.left, r.top, r.right, r.bottom)).collect();
    s.sort();
    s.join(";")
}

static ULTIMA: Mutex<String> = Mutex::new(String::new());

/// Cada minuto guarda dónde están las ventanas con estas pantallas; si las pantallas cambian,
/// recoloca las ventanas como estaban la última vez con las nuevas (con 3 s para que Windows termine).
pub fn vigilar() {
    if crate::sys::config_value("recordar_ventanas").is_some_and(|v| v.trim() == "0") { return; }
    std::thread::Builder::new().name("disenos".into()).spawn(|| {
        *ULTIMA.lock().unwrap() = firma();
        let mut n = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let f = firma();
            let antes = std::mem::replace(&mut *ULTIMA.lock().unwrap(), f.clone());
            if f != antes {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if firma() == f { aplicar(&format!("pantallas:{f}"), false); }
                n = 0;
                continue;
            }
            n += 1;
            if n % 12 == 0 && !crate::fullscreen() { guardar(&format!("pantallas:{f}")); }
        }
    }).ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archivo_y_emparejado() {
        let a = Sitio { exe: "C:\\A\\code.exe".into(), estado: 1, rc: RECT { left: 0, top: 0, right: 800, bottom: 600 } };
        let b = Sitio { exe: "C:\\A\\code.exe".into(), estado: 3, rc: RECT { left: -1280, top: 10, right: -200, bottom: 700 } };
        let c = Sitio { exe: "C:\\B\\notas|raro.exe".into(), estado: 1, rc: RECT { left: 5, top: 6, right: 7, bottom: 8 } };
        let v = vec![("trabajo".to_string(), vec![a.clone(), b.clone(), c.clone()]), ("vacío".to_string(), vec![])];
        assert_eq!(leer_txt(&escribir_txt(&v)), v);
        // Dos ventanas de code guardadas y solo una abierta: la segunda falta; c no está
        let ahora = vec![(7, "c:\\a\\CODE.exe".to_string()), (9, "C:\\otra.exe".to_string())];
        let (par, faltan) = emparejar(&v[0].1, &ahora);
        assert_eq!(par.len(), 1);
        assert_eq!(par[0].0, 7);
        assert_eq!(faltan, vec![&b, &c]);
    }
}
