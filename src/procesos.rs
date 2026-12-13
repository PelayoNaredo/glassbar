//! Procesos en el buscador: «kill chrome», «matar node», «procesos» (los que más memoria usan).
//! Se agrupan por ejecutable; Intro fuerza el cierre de todos los de ese nombre (como «Finalizar tarea»).

use std::collections::HashMap;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::*;

/// Los de Windows que nunca se ofrecen (cerrarlos cuelga o reinicia el equipo), y Glassbar.
const INTOCABLES: &[&str] = &["system", "registry", "idle", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "lsaiso.exe", "svchost.exe", "fontdrvhost.exe", "dwm.exe", "memory compression", "secure system", "glassbar.exe"];

pub struct Grupo { pub exe: String, pub n: usize, pub ram: u64 }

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

fn memoria(pid: u32) -> u64 {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return 0 };
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        let r = if GetProcessMemoryInfo(h, &mut c, c.cb).is_ok() { c.WorkingSetSize as u64 } else { 0 };
        let _ = CloseHandle(h);
        r
    }
}

/// Agrupa por ejecutable y ordena por memoria (como mucho 6).
pub fn agrupar(lista: &[(u32, String, u64)], filtro: &str) -> Vec<Grupo> {
    let f = filtro.to_lowercase();
    let mut por: HashMap<String, Grupo> = HashMap::new();
    for (_, exe, ram) in lista {
        let l = exe.to_lowercase();
        if INTOCABLES.contains(&l.as_str()) || !l.contains(&f) { continue; }
        let g = por.entry(l).or_insert_with(|| Grupo { exe: exe.clone(), n: 0, ram: 0 });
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
    let lista: Vec<(u32, String, u64)> = todos().into_iter().map(|(p, e)| (p, e, memoria(p))).collect();
    agrupar(&lista, filtro)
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
