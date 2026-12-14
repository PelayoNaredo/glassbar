//! File search through Everything (voidtools) when it is running: instant and sees the whole disk.
//! Uses its WM_COPYDATA protocol (`everything_ipc.h` in the SDK), no DLL needed.

use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;

const COPYDATA_QUERYW: usize = 2;
const REPLY_ID: u32 = 0x6C61_7362; // any number: it comes back in the reply
const MATCH_PATH_NO: u32 = 0;

thread_local! {
    static REPLY: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
    static WINDOW: RefCell<isize> = const { RefCell::new(0) };
}

pub fn find_window() -> Option<HWND> {
    unsafe { FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).ok().filter(|h| !h.0.is_null()) }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_COPYDATA {
            let cd = &*(lp.0 as *const COPYDATASTRUCT);
            if cd.dwData == REPLY_ID as usize && !cd.lpData.is_null() {
                let b = std::slice::from_raw_parts(cd.lpData as *const u8, cd.cbData as usize).to_vec();
                REPLY.with(|r| *r.borrow_mut() = Some(b));
                return LRESULT(1);
            }
        }
        DefWindowProcW(h, m, wp, lp)
    }
}

/// Message-only window on this thread that receives the reply.
fn msg_window() -> Option<HWND> {
    WINDOW.with(|v| {
        if *v.borrow() != 0 { return Some(HWND(*v.borrow() as _)); }
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(proc_), lpszClassName: w!("GlassbarEverything"), ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GlassbarEverything"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).ok()?;
            *v.borrow_mut() = h.0 as isize;
            Some(h)
        }
    })
}

/// Query layout Everything expects: five DWORDs, then the NUL-terminated UTF-16 text.
pub fn query(reply: u32, text: &str, max: u32) -> Vec<u8> {
    let mut b = Vec::new();
    for x in [reply, REPLY_ID, MATCH_PATH_NO, 0, max] { b.extend_from_slice(&x.to_le_bytes()); }
    for u in text.encode_utf16().chain(std::iter::once(0)) { b.extend_from_slice(&u.to_le_bytes()); }
    b
}

fn u32_at(b: &[u8], i: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?)) }

fn wstr_at(b: &[u8], i: usize) -> Option<String> {
    let mut v = Vec::new();
    let mut k = i;
    loop { let c = u16::from_le_bytes(b.get(k..k + 2)?.try_into().ok()?); if c == 0 { break; } v.push(c); k += 2; }
    Some(String::from_utf16_lossy(&v))
}

/// Parses the reply: 7-DWORD header, then per item (flags, name offset, folder offset) from the start.
/// Returns (full path, name).
pub fn parse(b: &[u8]) -> Vec<(String, String)> {
    let n = u32_at(b, 20).unwrap_or(0).min(200) as usize;
    (0..n).filter_map(|i| {
        let base = 28 + i * 12;
        let (name_off, dir_off) = (u32_at(b, base + 4)? as usize, u32_at(b, base + 8)? as usize);
        let (name, folder) = (wstr_at(b, name_off)?, wstr_at(b, dir_off)?);
        let path = if folder.is_empty() { name.clone() } else { format!("{}\\{}", folder.trim_end_matches('\\'), name) };
        Some((path, name))
    }).collect()
}

/// Searches with Everything (at most `max`); None if it is not running or does not answer in 400 ms.
pub fn search(text: &str, max: u32) -> Option<Vec<(String, String)>> {
    let ev = find_window()?;
    let me = msg_window()?;
    REPLY.with(|r| *r.borrow_mut() = None);
    let q = query(me.0 as usize as u32, text, max);
    let cd = COPYDATASTRUCT { dwData: COPYDATA_QUERYW, cbData: q.len() as u32, lpData: q.as_ptr() as *mut _ };
    let mut res = 0usize;
    unsafe {
        let ok = SendMessageTimeoutW(ev, WM_COPYDATA, WPARAM(me.0 as usize), LPARAM(&cd as *const _ as isize), SMTO_ABORTIFHUNG | SMTO_BLOCK, 400, Some(&mut res));
        if ok.0 == 0 || res == 0 { return None; }
        // The reply is another WM_COPYDATA, usually delivered during the send; otherwise wait a bit
        let t0 = std::time::Instant::now();
        while REPLY.with(|r| r.borrow().is_none()) && t0.elapsed().as_millis() < 400 {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, Some(me), 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    REPLY.with(|r| r.borrow_mut().take()).map(|b| parse(&b))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_and_reply() {
        let q = query(0x1234, "ab", 5);
        assert_eq!(q.len(), 20 + 6);
        assert_eq!(&q[..4], &0x1234u32.to_le_bytes());
        assert_eq!(&q[20..], &[b'a', 0, b'b', 0, 0, 0]);
        // Fake reply with two items
        let mut b = vec![0u8; 28 + 2 * 12];
        b[20..24].copy_from_slice(&2u32.to_le_bytes());
        let mut put = |s: &str, b: &mut Vec<u8>| { let at = b.len(); for u in s.encode_utf16().chain([0]) { b.extend_from_slice(&u.to_le_bytes()); } at as u32 };
        let n1 = put("informe.pdf", &mut b); let d1 = put("C:\\Docs", &mut b);
        let n2 = put("Música", &mut b); let d2 = put("D:\\", &mut b);
        for (i, (n, d)) in [(n1, d1), (n2, d2)].iter().enumerate() {
            let base = 28 + i * 12;
            b[base + 4..base + 8].copy_from_slice(&n.to_le_bytes());
            b[base + 8..base + 12].copy_from_slice(&d.to_le_bytes());
        }
        assert_eq!(parse(&b), vec![("C:\\Docs\\informe.pdf".to_string(), "informe.pdf".to_string()), ("D:\\Música".to_string(), "Música".to_string())]);
        assert!(parse(&[0u8; 10]).is_empty());
    }
}
