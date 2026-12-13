//! Procesos en el buscador: «kill chrome», «matar node», «procesos» (los que más memoria usan).
//! Se agrupan por ejecutable; Intro fuerza el cierre de todos los de ese nombre (como «Finalizar tarea»).

use std::collections::HashMap;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::*;

/// Los de Windows que nunca se ofrecen (cerrarlos cuelga o reinicia el equipo), y Glassbar.
const INTOCABLES: &[&str] = &["system", "registry", "idle", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "memory compression", "secure system", "glassbar.exe"];

pub struct Grupo { pub exe: String, pub n: usize, pub ram: u64, /** % de procesador (entre dos consultas seguidas) */ pub cpu: Option<f32> }

/// «kill chrome» → «chrome»; «procesos» → «» (todos). None si no va de procesos.
pub fn consulta(q: &str) -> Option<String> {
    let l = q.trim().to_lowercase();
    if ["procesos", "processes", "kill", "matar"].contains(&l.as_str()) { return Some(String::new()); }
    ["kill ", "matar ", "forzar ", "proceso ", "procesos ", "process ", "cerrar proceso "].iter()
        .find_map(|k| l.strip_prefix(k)).map(|r| r.trim().to_string())
}

fn todos() -> Vec<(u32, String)> {
    let mut v = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return v };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if e.th32ProcessID > 4 { v.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]))); }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    v
}

/// Memoria y tiempo de procesador gastado (en unidades de 100 ns) del proceso.
fn medir(pid: u32) -> (u64, u64) {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (0, 0) };
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        let r = if GetProcessMemoryInfo(h, &mut c, c.cb).is_ok() { c.WorkingSetSize as u64 } else { 0 };
        let (mut a, mut b, mut k, mut u) = Default::default();
        let t = if GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u).is_ok() {
            let f = |x: windows::Win32::Foundation::FILETIME| ((x.dwHighDateTime as u64) << 32) | x.dwLowDateTime as u64;
            f(k) + f(u)
        } else { 0 };
        let _ = CloseHandle(h);
        (r, t)
    }
}

/// Toma anterior: (cuándo, tiempo de cada pid) para sacar el % de procesador sin esperar.
static ANTES: std::sync::Mutex<Option<(std::time::Instant, HashMap<u32, u64>)>> = std::sync::Mutex::new(None);

/// Agrupa por ejecutable y ordena por memoria (como mucho 6).
pub fn agrupar(lista: &[(u32, String, u64)], filtro: &str) -> Vec<Grupo> {
    let f = filtro.to_lowercase();
    let mut por: HashMap<String, Grupo> = HashMap::new();
    for (_, exe, ram) in lista {
        let l = exe.to_lowercase();
        if INTOCABLES.contains(&l.as_str()) || !l.contains(&f) { continue; }
        let g = por.entry(l).or_insert_with(|| Grupo { exe: exe.clone(), n: 0, ram: 0, cpu: None });
        g.n += 1;
        g.ram += ram;
    }
    let mut v: Vec<Grupo> = por.into_values().collect();
    v.sort_by(|a, b| b.ram.cmp(&a.ram).then(a.exe.cmp(&b.exe)));
    v.truncate(6);
    v
}

pub fn buscar(filtro: &str) -> Vec<Grupo> {
    if crate::sys::demo() {
        let ej = [("chrome.exe", 812u64 << 20, 14), ("Code.exe", 640 << 20, 9), ("node.exe", 210 << 20, 3), ("Spotify.exe", 180 << 20, 5)];
        let lista: Vec<(u32, String, u64)> = ej.iter().flat_map(|(e, r, n)| (0..*n).map(move |_| (0, e.to_string(), r / *n as u64))).collect();
        return agrupar(&lista, filtro);
    }
    let medidas: Vec<(u32, String, u64, u64)> = todos().into_iter().map(|(p, e)| { let (r, t) = medir(p); (p, e, r, t) }).collect();
    let lista: Vec<(u32, String, u64)> = medidas.iter().map(|(p, e, r, _)| (*p, e.clone(), *r)).collect();
    let mut v = agrupar(&lista, filtro);
    // % de procesador desde la consulta anterior (si fue hace entre 0,2 y 10 s: escribir da varias)
    let ahora: HashMap<u32, u64> = medidas.iter().map(|(p, _, _, t)| (*p, *t)).collect();
    let mut g = ANTES.lock().unwrap();
    if let Some((cuando, antes)) = g.as_ref().filter(|(c, _)| (0.2..10.0).contains(&c.elapsed().as_secs_f32())) {
        let dt = cuando.elapsed().as_secs_f64() * 1e7 * std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
        for gr in &mut v {
            let l = gr.exe.to_lowercase();
            let gasto: u64 = medidas.iter().filter(|m| m.1.to_lowercase() == l).map(|m| m.3.saturating_sub(*antes.get(&m.0).unwrap_or(&m.3))).sum();
            gr.cpu = Some((gasto as f64 / dt * 100.0).min(100.0) as f32);
        }
    }
    if g.as_ref().is_none_or(|(c, _)| c.elapsed().as_secs_f32() >= 0.2) { *g = Some((std::time::Instant::now(), ahora)); }
    v
}

/// Pide cerrar sus ventanas (como la X: la app puede preguntar si guardar). Las que no tienen ventana siguen.
pub fn cerrar_suave(exe: &str) {
    let l = exe.to_lowercase();
    if INTOCABLES.contains(&l.as_str()) || crate::sys::demo() { return; }
    let pids: Vec<u32> = todos().into_iter().filter(|(_, e)| e.to_lowercase() == l).map(|(p, _)| p).collect();
    for h in crate::sys::app_windows() { if pids.contains(&crate::sys::real_pid(h)) { crate::sys::close(h); } }
}

/// Fuerza el cierre de todos los procesos con ese ejecutable.
pub fn cerrar(exe: &str) {
    let l = exe.to_lowercase();
    if INTOCABLES.contains(&l.as_str()) || crate::sys::demo() { return; }
    for (pid, e) in todos() {
        if e.to_lowercase() != l { continue; }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real: la segunda consulta seguida trae el % de procesador (solo lee procesos).
    #[test]
    #[ignore]
    fn procesador_real() {
        let _ = buscar("");
        std::thread::sleep(std::time::Duration::from_millis(500));
        let v = buscar("");
        assert!(!v.is_empty() && v.iter().all(|g| g.cpu.is_some_and(|c| (0.0..=100.0).contains(&c))));
        for g in &v { eprintln!("{} {:?}", g.exe, g.cpu); }
    }

    #[test]
    fn que_es_de_procesos() {
        assert_eq!(consulta("kill chrome").as_deref(), Some("chrome"));
        assert_eq!(consulta("Matar Node").as_deref(), Some("node"));
        assert_eq!(consulta("procesos").as_deref(), Some(""));
        assert_eq!(consulta("killer queen"), None);
        assert_eq!(consulta("chrome"), None);
    }

    #[test]
    fn agrupa_y_protege() {
        let l = vec![(1, "chrome.exe".into(), 100), (2, "chrome.exe".into(), 50), (3, "svchost.exe".into(), 900), (4, "Code.exe".into(), 120), (5, "glassbar.exe".into(), 10)];
        let g = agrupar(&l, "");
        assert_eq!(g.iter().map(|x| (x.exe.as_str(), x.n, x.ram)).collect::<Vec<_>>(), vec![("chrome.exe", 2, 150), ("Code.exe", 1, 120)]);
        assert_eq!(agrupar(&l, "CHR").len(), 1);
    }
}
