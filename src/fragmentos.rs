//! Fragmentos de texto: «;firma» → la firma entera, en cualquier app (como TextExpander o Raycast).
//! Están en `fragmentos.txt` («clave = texto»; «\n» es un salto de línea). El gancho de teclado de la isla
//! pasa cada tecla; aquí se guardan las últimas 32 letras SOLO en memoria (nunca en disco) para ver si
//! terminan en una clave, y solo si hay algún fragmento. Al acabar una clave se borra con retrocesos y
//! se escribe el texto. También salen en el buscador («fragmento firma») y en la bandeja.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static LISTA: Mutex<Option<(std::time::SystemTime, Vec<(String, String)>)>> = Mutex::new(None);
static BUFER: Mutex<String> = Mutex::new(String::new());
static HAY: AtomicBool = AtomicBool::new(false);

pub fn archivo() -> String { crate::sys::config_dir() + "\\fragmentos.txt" }

pub fn leer_txt(s: &str) -> Vec<(String, String)> {
    s.lines().map(str::trim_end).filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).filter_map(|l| {
        let (k, v) = l.split_once(" = ").or_else(|| l.split_once('='))?;
        let k = k.trim().to_string();
        let v = v.trim().replace("\\n", "\n").replace("\\t", "\t");
        // Claves de 2 a 24 caracteres sin espacios (si no, se dispararían escribiendo normal)
        (k.chars().count() >= 2 && k.chars().count() <= 24 && !k.contains(char::is_whitespace) && !v.is_empty()).then_some((k, v))
    }).collect()
}

/// La lista (se relee si el archivo cambió).
pub fn lista() -> Vec<(String, String)> {
    let mt = std::fs::metadata(archivo()).and_then(|m| m.modified()).ok();
    let mut g = LISTA.lock().unwrap();
    match (mt, g.as_ref()) {
        (None, _) => { *g = None; HAY.store(false, Ordering::Relaxed); Vec::new() }
        (Some(t), Some((t0, v))) if *t0 == t => v.clone(),
        (Some(t), _) => {
            let v = std::fs::read_to_string(archivo()).map(|s| leer_txt(&s)).unwrap_or_default();
            HAY.store(!v.is_empty(), Ordering::Relaxed);
            *g = Some((t, v.clone()));
            v
        }
    }
}

/// Arranque: ¿hay fragmentos? (el gancho no mira nada si no los hay)
pub fn arrancar() {
    let _ = lista();
    // Si se crea o cambia el archivo, en medio minuto ya vale (el gancho no lee discos)
    std::thread::Builder::new().name("fragmentos".into()).spawn(|| loop { std::thread::sleep(std::time::Duration::from_secs(30)); let _ = lista(); }).ok();
}

/// ¿Termina lo escrito en una clave? → (largo de la clave, texto)
pub fn coincide(bufer: &str, lista: &[(String, String)]) -> Option<(usize, String)> {
    lista.iter().filter(|(k, _)| bufer.ends_with(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(k, v)| (k.chars().count(), v.clone()))
}

/// Carácter de esa tecla con la distribución de la app de delante, sin tocar el estado de teclas
/// muertas (marca 0x4 de ToUnicodeEx).
unsafe fn caracter(vk: u32, scan: u32) -> Option<char> {
    unsafe {
        let fg = GetForegroundWindow();
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(fg, None));
        let mut estado = [0u8; 256];
        for k in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU] {
            if GetAsyncKeyState(k.0 as i32) < 0 { estado[k.0 as usize] = 0x80; }
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 { estado[VK_CAPITAL.0 as usize] = 1; }
        let mut b = [0u16; 4];
        let n = ToUnicodeEx(vk, scan, &estado, &mut b, 0x4, Some(hkl));
        (n == 1).then(|| char::from_u32(b[0] as u32)).flatten().filter(|c| !c.is_control())
    }
}

/// Desde el gancho de teclado (tecla pulsada, no inyectada).
pub fn tecla(vk: u32, scan: u32) {
    if !HAY.load(Ordering::Relaxed) { return; }
    // Ctrl o Alt solos (sin AltGr) son atajos, no texto
    let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 };
    let alt = unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 };
    if matches!(VIRTUAL_KEY(vk as u16), VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_CAPITAL) { return; }
    let mut b = BUFER.lock().unwrap();
    if vk == VK_BACK.0 as u32 { b.pop(); return; }
    let c = if ctrl != alt { None } else { unsafe { caracter(vk, scan) } };
    let Some(c) = c else { b.clear(); return };
    b.push(c);
    if b.chars().count() > 32 { let s: String = b.chars().skip(b.chars().count() - 32).collect(); *b = s; }
    let Some((n, texto)) = coincide(&b, &LISTA.lock().unwrap().as_ref().map(|x| x.1.clone()).unwrap_or_default()) else { return };
    b.clear();
    drop(b);
    // Después de que la última tecla llegue a la app: borrar la clave y escribir el texto
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(40)); escribir(n, &texto); });
}

/// `atras` retrocesos y luego el texto como Unicode (los saltos de línea, con Intro).
pub fn escribir(atras: usize, texto: &str) {
    let tecla = |vk: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let uni = |u: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let mut v = Vec::new();
    for _ in 0..atras { v.push(tecla(VK_BACK, false)); v.push(tecla(VK_BACK, true)); }
    for c in texto.replace("\r\n", "\n").chars() {
        if c == '\n' { v.push(tecla(VK_RETURN, false)); v.push(tecla(VK_RETURN, true)); continue; }
        let mut b = [0u16; 2];
        for u in c.encode_utf16(&mut b) { v.push(uni(*u, false)); v.push(uni(*u, true)); }
    }
    unsafe { SendInput(&v, std::mem::size_of::<INPUT>() as i32); }
}

/// Pega un fragmento en la app que estaba delante (desde el buscador o la bandeja).
pub fn pegar(texto: String) {
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(250)); escribir(0, &texto); });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn archivo_y_claves() {
        let l = leer_txt("# mis fragmentos\n;firma = Pelayo\\nGlassbar\n;dir=Calle 1\nx = corta\nmal clave = no\n;vacio =\n");
        assert_eq!(l, vec![(";firma".to_string(), "Pelayo\nGlassbar".to_string()), (";dir".to_string(), "Calle 1".to_string())]);
        assert_eq!(coincide("hola ;firma", &l), Some((6, "Pelayo\nGlassbar".to_string())));
        assert_eq!(coincide("hola ;fir", &l), None);
        // La más larga gana
        let l2 = vec![("ab".to_string(), "1".to_string()), ("xab".to_string(), "2".to_string())];
        assert_eq!(coincide("zxab", &l2), Some((3, "2".to_string())));
    }
}
