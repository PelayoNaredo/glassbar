//! «ir a …» en el buscador: las ventanas abiertas y las pestañas de los navegadores con ese título.
//! Las pestañas se leen con UI Automation solo al escribir «ir a» (preguntar a Chrome por su
//! accesibilidad la enciende, y no tiene que estar encendida siempre), en un hilo aparte.

use std::sync::Mutex;
use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Accessibility::*;

/// «ir a correo», «go to inbox», «pestaña lista» → «correo»…
pub fn consulta(q: &str) -> Option<String> {
    let l = q.trim();
    let low = l.to_lowercase();
    ["ir a ", "go to ", "pestaña ", "pestana ", "tab "].iter().find_map(|p| low.starts_with(p).then(|| l[p.len()..].trim().to_string()))
}

const NAVEGADORES: [&str; 7] = ["chrome.exe", "msedge.exe", "brave.exe", "vivaldi.exe", "opera.exe", "firefox.exe", "chromium.exe"];

/// (ventana, título de la pestaña) de la última consulta hecha, y cuál fue.
static HECHO: Mutex<(String, Vec<(isize, String)>)> = Mutex::new((String::new(), Vec::new()));
static PEDIDO: Mutex<Option<String>> = Mutex::new(None);
static HILO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lo encontrado para `q` si ya está; si no, se pide (y el buscador se repinta al tenerlo).
pub fn resultado(q: &str) -> Option<Vec<(isize, String)>> {
    let h = HECHO.lock().unwrap();
    if h.0 == q { return Some(h.1.clone()); }
    drop(h);
    *PEDIDO.lock().unwrap() = Some(q.to_string());
    if !HILO.swap(true, std::sync::atomic::Ordering::SeqCst) {
        std::thread::Builder::new().name("pestanas".into()).spawn(|| {
            unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
            let Ok(uia) = (unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }) else { return };
            let mut cache: Option<(std::time::Instant, Vec<(isize, String)>)> = None;
            loop {
                let Some(q) = PEDIDO.lock().unwrap().take() else { std::thread::sleep(std::time::Duration::from_millis(60)); continue };
                // Todas las pestañas, como mucho cada 3 s; el filtro, en cada letra
                if cache.as_ref().is_none_or(|c| c.0.elapsed().as_secs() >= 3) { cache = Some((std::time::Instant::now(), todas(&uia))); }
                let f = q.to_lowercase();
                let v: Vec<(isize, String)> = cache.as_ref().unwrap().1.iter().filter(|(_, t)| t.to_lowercase().contains(&f)).take(5).cloned().collect();
                *HECHO.lock().unwrap() = (q, v);
                crate::popup::notify(crate::popup::Kind::Search);
            }
        }).ok();
    }
    None
}

fn es_navegador(h: HWND) -> bool {
    let exe = crate::sys::process_path(crate::sys::real_pid(h)).unwrap_or_default().to_lowercase();
    NAVEGADORES.iter().any(|n| exe.ends_with(&format!("\\{n}")))
}

fn todas(uia: &IUIAutomation) -> Vec<(isize, String)> {
    let mut v = Vec::new();
    for h in crate::sys::app_windows().into_iter().filter(|h| es_navegador(*h)) {
        for (n, _) in pestanas_de(uia, h) { v.push((h.0 as isize, n)); }
    }
    v
}

/// Pestañas de una ventana: recorre el árbol sin entrar en las páginas (tipo Document).
fn pestanas_de(uia: &IUIAutomation, h: HWND) -> Vec<(String, IUIAutomationElement)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(raiz) = uia.ElementFromHandle(h) else { return out };
        let Ok(w) = uia.ControlViewWalker() else { return out };
        let mut pila = vec![(raiz, 0u32)];
        let mut vistos = 0;
        while let Some((e, d)) = pila.pop() {
            vistos += 1;
            if vistos > 1500 { break; }
            let tipo = e.CurrentControlType().map(|t| t.0).unwrap_or(0);
            if tipo == UIA_TabItemControlTypeId.0 {
                if let Ok(n) = e.CurrentName() { let n = n.to_string(); if !n.trim().is_empty() { out.push((n, e.clone())); } }
                continue;
            }
            if tipo == UIA_DocumentControlTypeId.0 || d >= 14 { continue; }
            let mut hijo = w.GetFirstChildElement(&e).ok();
            while let Some(c) = hijo {
                let sig = w.GetNextSiblingElement(&c).ok();
                pila.push((c, d + 1));
                hijo = sig;
            }
        }
    }
    out
}

/// Trae la ventana y elige esa pestaña.
pub fn ir(h: isize, titulo: String) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let hw = HWND(h as _);
        crate::sys::activate(hw);
        if titulo.is_empty() { return; }
        let Ok(uia) = CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) else { return };
        if let Some((_, e)) = pestanas_de(&uia, hw).into_iter().find(|(n, _)| *n == titulo) {
            if let Ok(p) = e.GetCurrentPattern(UIA_SelectionItemPatternId).and_then(|p| p.cast::<IUIAutomationSelectionItemPattern>()) { let _ = p.Select(); }
            else if let Ok(p) = e.GetCurrentPattern(UIA_LegacyIAccessiblePatternId).and_then(|p| p.cast::<IUIAutomationLegacyIAccessiblePattern>()) { let _ = p.DoDefaultAction(); }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Real: cuántas pestañas se leen y cuánto tarda (sin enseñar los títulos).
    #[test]
    #[ignore]
    fn cuenta_real() {
        unsafe { let _ = CoInitializeEx(None, COINIT_MULTITHREADED); }
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let t = std::time::Instant::now();
        let v = todas(&uia);
        eprintln!("pestañas {} en {} ms", v.len(), t.elapsed().as_millis());
    }

    #[test]
    fn ir_a() {
        assert_eq!(super::consulta("Ir a Correo").as_deref(), Some("Correo"));
        assert_eq!(super::consulta("tab  docs").as_deref(), Some("docs"));
        assert!(super::consulta("irá").is_none());
    }
}
