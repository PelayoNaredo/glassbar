//! Text snippets: typing a key such as «;firma» expands it in any app. Read from `fragmentos.txt`
//! («key = text», «\n» = newline). Typed keys are kept only in memory (last 32 chars), never on disk.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static LIST: Mutex<Option<(std::time::SystemTime, Vec<(String, String)>)>> = Mutex::new(None);
static BUFFER: Mutex<String> = Mutex::new(String::new());
static HAS_ANY: AtomicBool = AtomicBool::new(false);

pub fn file() -> String { crate::sys::config_dir() + "\\fragmentos.txt" }

pub fn parse_txt(s: &str) -> Vec<(String, String)> {
    s.lines().map(str::trim_end).filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#')).filter_map(|l| {
        let (k, v) = l.split_once(" = ").or_else(|| l.split_once('='))?;
        let k = k.trim().to_string();
        let v = v.trim().replace("\\n", "\n").replace("\\t", "\t");
        // Keys of 2-24 chars without spaces, or they would fire during normal typing
        (k.chars().count() >= 2 && k.chars().count() <= 24 && !k.contains(char::is_whitespace) && !v.is_empty()).then_some((k, v))
    }).collect()
}

/// Rereads the file if it changed.
pub fn list() -> Vec<(String, String)> {
    let mt = std::fs::metadata(file()).and_then(|m| m.modified()).ok();
    let mut g = LIST.lock().unwrap();
    match (mt, g.as_ref()) {
        (None, _) => { *g = None; HAS_ANY.store(false, Ordering::Relaxed); Vec::new() }
        (Some(t), Some((t0, v))) if *t0 == t => v.clone(),
        (Some(t), _) => {
            let v = std::fs::read_to_string(file()).map(|s| parse_txt(&s)).unwrap_or_default();
            HAS_ANY.store(!v.is_empty(), Ordering::Relaxed);
            *g = Some((t, v.clone()));
            v
        }
    }
}

pub fn start() {
    let _ = list();
    // The keyboard hook never touches disk, so poll the file every 30 s
    std::thread::Builder::new().name("fragmentos".into()).spawn(|| loop { std::thread::sleep(std::time::Duration::from_secs(30)); let _ = list(); }).ok();
}

/// Does `buffer` end in a key? Returns (key length in chars, text); the longest key wins.
pub fn matches(buffer: &str, list: &[(String, String)]) -> Option<(usize, String)> {
    list.iter().filter(|(k, _)| buffer.ends_with(k.as_str())).max_by_key(|(k, _)| k.len()).map(|(k, v)| (k.chars().count(), v.clone()))
}

/// Character for this key in the foreground app's layout. Flag 0x4 keeps dead-key state intact.
unsafe fn key_char(vk: u32, scan: u32) -> Option<char> {
    unsafe {
        let fg = GetForegroundWindow();
        let hkl = GetKeyboardLayout(GetWindowThreadProcessId(fg, None));
        let mut state = [0u8; 256];
        for k in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU] {
            if GetAsyncKeyState(k.0 as i32) < 0 { state[k.0 as usize] = 0x80; }
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 { state[VK_CAPITAL.0 as usize] = 1; }
        let mut b = [0u16; 4];
        let n = ToUnicodeEx(vk, scan, &state, &mut b, 0x4, Some(hkl));
        (n == 1).then(|| char::from_u32(b[0] as u32)).flatten().filter(|c| !c.is_control())
    }
}

/// Called from the keyboard hook for real (non-injected) key presses.
pub fn on_key(vk: u32, scan: u32) {
    if !HAS_ANY.load(Ordering::Relaxed) { return; }
    // Ctrl or Alt alone (not AltGr) are shortcuts, not text
    let ctrl = unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 };
    let alt = unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 };
    if matches!(VIRTUAL_KEY(vk as u16), VK_SHIFT | VK_LSHIFT | VK_RSHIFT | VK_CONTROL | VK_LCONTROL | VK_RCONTROL | VK_MENU | VK_LMENU | VK_RMENU | VK_CAPITAL) { return; }
    let mut b = BUFFER.lock().unwrap();
    if vk == VK_BACK.0 as u32 { b.pop(); return; }
    let c = if ctrl != alt { None } else { unsafe { key_char(vk, scan) } };
    let Some(c) = c else { b.clear(); return };
    b.push(c);
    if b.chars().count() > 32 { let s: String = b.chars().skip(b.chars().count() - 32).collect(); *b = s; }
    let Some((n, text)) = matches(&b, &LIST.lock().unwrap().as_ref().map(|x| x.1.clone()).unwrap_or_default()) else { return };
    b.clear();
    drop(b);
    // Wait until the last key reaches the app, then erase the key and type the text
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(40)); type_text(n, &text); });
}

/// Sends `backwards` backspaces, then `texto` as Unicode (newlines as Enter).
pub fn type_text(backwards: usize, texto: &str) {
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let uni = |u: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: u, dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
    let mut v = Vec::new();
    for _ in 0..backwards { v.push(key(VK_BACK, false)); v.push(key(VK_BACK, true)); }
    for c in texto.replace("\r\n", "\n").chars() {
        if c == '\n' { v.push(key(VK_RETURN, false)); v.push(key(VK_RETURN, true)); continue; }
        let mut b = [0u16; 2];
        for u in c.encode_utf16(&mut b) { v.push(uni(*u, false)); v.push(uni(*u, true)); }
    }
    unsafe { SendInput(&v, std::mem::size_of::<INPUT>() as i32); }
}

/// Types a snippet into the previous foreground app (from search or the shelf).
pub fn paste(texto: String) {
    std::thread::spawn(move || { std::thread::sleep(std::time::Duration::from_millis(250)); type_text(0, &texto); });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_and_keys() {
        let l = parse_txt("# mis fragmentos\n;firma = Alex\\nGlassbar\n;dir=Calle 1\nx = corta\nmal clave = no\n;vacio =\n");
        assert_eq!(l, vec![(";firma".to_string(), "Alex\nGlassbar".to_string()), (";dir".to_string(), "Calle 1".to_string())]);
        assert_eq!(matches("hola ;firma", &l), Some((6, "Alex\nGlassbar".to_string())));
        assert_eq!(matches("hola ;fir", &l), None);
        let l2 = vec![("ab".to_string(), "1".to_string()), ("xab".to_string(), "2".to_string())];
        assert_eq!(matches("zxab", &l2), Some((3, "2".to_string())));
    }
}
