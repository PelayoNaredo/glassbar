//! Vista rápida (como la barra espaciadora del Finder) y vista previa a la derecha del buscador:
//! una ventana que aloja los controladores de vista previa de Windows (los del panel de vista previa
//! del Explorador: PDF, Office, imágenes, texto…). No se activa: el buscador sigue con el foco.

use std::cell::RefCell;
use windows::core::{w, Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Identificador de la extensión de shell de vista previa.
const PREVIEW_IID: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";
/// El de texto de Windows: vale para código y archivos de texto sin controlador propio.
const TEXTO: GUID = GUID::from_u128(0x1531d583_8375_4d3f_b5fb_d23bbd169f22);

struct Vista { hwnd: HWND, ctl: Option<IPreviewHandler>, ruta: String, img: Option<HBITMAP> }

/// Sin controlador: la miniatura grande del Explorador (imágenes, vídeos…), hasta 1600 px.
fn miniatura(ruta: &str) -> Option<HBITMAP> {
    unsafe {
        let it: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(ruta), None).ok()?;
        it.GetImage(SIZE { cx: 1600, cy: 1600 }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).ok()
    }
}

/// Pinta la miniatura centrada y sin deformar.
unsafe fn pintar_img(h: HWND, hdc: HDC, bmp: HBITMAP) {
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(h, &mut rc);
        let mut bm = BITMAP::default();
        if GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 || bm.bmWidth == 0 { return; }
        let (cw, ch) = ((rc.right - 24) as f32, (rc.bottom - 24) as f32);
        let k = (cw / bm.bmWidth as f32).min(ch / bm.bmHeight.abs() as f32).min(1.0);
        let (w, hh) = ((bm.bmWidth as f32 * k) as i32, (bm.bmHeight.abs() as f32 * k) as i32);
        let (x, y) = ((rc.right - w) / 2, (rc.bottom - hh) / 2);
        let mem = CreateCompatibleDC(Some(hdc));
        let old = SelectObject(mem, bmp.into());
        let bf = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        SetStretchBltMode(hdc, HALFTONE);
        let _ = AlphaBlend(hdc, x, y, w, hh, mem, 0, 0, bm.bmWidth, bm.bmHeight.abs(), bf);
        SelectObject(mem, old);
        let _ = DeleteDC(mem);
    }
}
thread_local! { static V: RefCell<Option<Vista>> = const { RefCell::new(None) }; }

/// El controlador registrado para esa extensión (o el de texto si el archivo parece texto).
fn controlador(ruta: &str) -> Option<GUID> {
    let ext = std::path::Path::new(ruta).extension().map(|e| format!(".{}", e.to_string_lossy()))?;
    let mut buf = [0u16; 64];
    let mut n = buf.len() as u32;
    let ok = unsafe { AssocQueryStringW(ASSOCF_INIT_DEFAULTTOSTAR, ASSOCSTR_SHELLEXTENSION, &HSTRING::from(ext.as_str()), &HSTRING::from(PREVIEW_IID), Some(windows::core::PWSTR(buf.as_mut_ptr())), &mut n) }.is_ok();
    if ok {
        let s = String::from_utf16_lossy(&buf[..n.saturating_sub(1) as usize]);
        if let Ok(g) = GUID::try_from(s.trim_matches(|c| c == '{' || c == '}')) { return Some(g); }
    }
    parece_texto(ruta).then_some(TEXTO)
}

/// Los primeros 4 KB son UTF-8 válido y sin ceros.
pub fn parece_texto(ruta: &str) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(ruta) else { return false };
    let mut b = vec![0u8; 4096];
    let n = f.read(&mut b).unwrap_or(0);
    b.truncate(n);
    n > 0 && !b.contains(&0) && (std::str::from_utf8(&b).is_ok() || std::str::from_utf8(&b[..n.saturating_sub(3)]).is_ok())
}

/// Zona de la marca de la web (ZoneId del flujo Zone.Identifier): 3 internet, 4 restringida.
pub fn zona(ruta: &str) -> u32 {
    std::fs::read_to_string(format!("{ruta}:Zone.Identifier")).ok().and_then(|s| zona_txt(&s)).unwrap_or(0)
}

pub fn zona_txt(s: &str) -> Option<u32> {
    s.lines().find_map(|l| l.trim().strip_prefix("ZoneId=")).and_then(|z| z.trim().parse().ok())
}

fn cargar(hwnd: HWND, ruta: &str) -> Option<IPreviewHandler> {
    // Lo bajado de internet no pasa por un controlador (Windows hace lo mismo en su panel: un documento
    // preparado podría filtrar credenciales de red al abrirse); se queda en la miniatura
    if zona(ruta) >= 3 { return None; }
    let clsid = controlador(ruta)?;
    unsafe {
        // Fuera del proceso (prevhost) si se puede: un controlador que falla no tumba Glassbar
        let ctl: IPreviewHandler = CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER).or_else(|_| CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER)).ok()?;
        let r = HSTRING::from(ruta);
        let hecho = if let Ok(i) = ctl.cast::<IInitializeWithFile>() { i.Initialize(&r, STGM_READ.0).is_ok() } else { false }
            || ctl.cast::<IInitializeWithItem>().ok().and_then(|i| { let it: IShellItem = SHCreateItemFromParsingName(&r, None).ok()?; i.Initialize(&it, STGM_READ.0).ok() }).is_some()
            || ctl.cast::<IInitializeWithStream>().ok().and_then(|i| { let s = SHCreateStreamOnFileEx(&r, STGM_READ.0 | STGM_SHARE_DENY_NONE.0, 0, false, None).ok()?; i.Initialize(&s, STGM_READ.0).ok() }).is_some();
        if !hecho { return None; }
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        ctl.SetWindow(hwnd, &rc).ok()?;
        ctl.DoPreview().ok()?;
        Some(ctl)
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_SIZE => {
                V.with(|v| if let Some(c) = v.borrow().as_ref().and_then(|v| v.ctl.clone()) { let mut rc = RECT::default(); let _ = GetClientRect(h, &mut rc); let _ = c.SetRect(&rc); });
                LRESULT(0)
            }
            WM_KEYDOWN if wp.0 as u16 == 0x1B || wp.0 as u16 == 0x20 => { cerrar(); LRESULT(0) }
            WM_CLOSE => { cerrar(); LRESULT(0) }
            // La del buscador se va con él
            WM_TIMER => {
                let sigue = crate::popup::hwnd_of(crate::popup::Kind::Search).is_some_and(crate::popup::shown);
                if !sigue { cerrar(); }
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let b = CreateSolidBrush(COLORREF(0x00201E1E));
                FillRect(HDC(wp.0 as _), &rc, b);
                let _ = DeleteObject(b.into());
                LRESULT(1)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(h, &mut ps);
                if let Some(b) = V.with(|v| v.borrow().as_ref().and_then(|v| v.img)) { pintar_img(h, hdc, b); }
                let _ = EndPaint(h, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

/// ¿Hay una vista abierta? (y de qué archivo)
pub fn abierta() -> Option<String> { V.with(|v| v.borrow().as_ref().map(|v| v.ruta.clone())) }

/// Abre (o cambia) la vista de ese archivo en ese rectángulo de pantalla. `activar`: la vista rápida
/// suelta coge el foco (Esc o Espacio la cierran); la del buscador no.
pub fn mostrar(ruta: &str, rc: RECT, activar: bool) -> bool {
    if abierta().as_deref() == Some(ruta) { return true; }
    cerrar();
    unsafe {
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), lpszClassName: w!("GlassbarVistazo"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let nombre = std::path::Path::new(ruta).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if activar { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
        let Ok(h) = CreateWindowExW(ex, w!("GlassbarVistazo"), &HSTRING::from(nombre), WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN,
            rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, None, None, None, None) else { return false };
        // Barra de título oscura y esquinas redondeadas, como el resto de Glassbar
        let si: i32 = 1;
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, &si as *const _ as *const _, 4);
        let r = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &r as *const _ as *const _, 4);
        let _ = ShowWindow(h, if activar { SW_SHOW } else { SW_SHOWNOACTIVATE });
        let ctl = cargar(h, ruta);
        let img = if ctl.is_none() { miniatura(ruta) } else { None };
        if ctl.is_none() && img.is_none() { let _ = DestroyWindow(h); return false; }
        V.with(|v| *v.borrow_mut() = Some(Vista { hwnd: h, ctl, ruta: ruta.to_string(), img }));
        let _ = InvalidateRect(Some(h), None, true);
        if activar { let _ = SetForegroundWindow(h); } else { SetTimer(Some(h), 1, 250, None); }
        true
    }
}

pub fn cerrar() {
    let Some(v) = V.with(|v| v.borrow_mut().take()) else { return };
    unsafe {
        if let Some(c) = v.ctl { let _ = c.Unload(); }
        if let Some(b) = v.img { let _ = DeleteObject(b.into()); }
        let _ = DestroyWindow(v.hwnd);
    }
}

/// Vista rápida suelta (desde la bandeja o el menú del buscador): centrada en la pantalla del ratón.
pub fn rapida(ruta: &str) {
    let mut pt = POINT::default();
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt); let _ = GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi); }
    let w = mi.rcWork;
    let (ww, hh) = ((w.right - w.left) * 3 / 5, (w.bottom - w.top) * 7 / 10);
    let (x, y) = (w.left + (w.right - w.left - ww) / 2, w.top + (w.bottom - w.top - hh) / 2);
    if !mostrar(ruta, RECT { left: x, top: y, right: x + ww, bottom: y + hh }, true) {
        crate::live::nota("\u{E783}", crate::i18n::t("Este tipo de archivo no tiene vista previa"));
    }
}

#[cfg(test)]
mod tests {
    /// Real: los controladores de Windows cargan un .txt, un .rs (por el de texto) y un .png propios.
    #[test]
    #[ignore]
    fn controladores_reales() {
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        let d = std::env::temp_dir();
        let txt = d.join("gb_vista_prueba.txt");
        let rs = d.join("gb_vista_prueba.rs");
        std::fs::write(&txt, "Hola\nmundo\n").unwrap();
        std::fs::write(&rs, "fn main() {}\n").unwrap();
        let png = d.join("gb_vista_prueba.png");
        // PNG de 1×1 válido
        std::fs::write(&png, [0x89,0x50,0x4E,0x47,0x0D,0x0A,0x1A,0x0A,0,0,0,0x0D,0x49,0x48,0x44,0x52,0,0,0,1,0,0,0,1,8,6,0,0,0,0x1F,0x15,0xC4,0x89,0,0,0,0x0D,0x49,0x44,0x41,0x54,0x78,0x9C,0x63,0xF8,0xCF,0xC0,0xF0,0x1F,0,0x05,0x00,0x01,0xFF,0x89,0x99,0x3D,0x1D,0,0,0,0,0x49,0x45,0x4E,0x44,0xAE,0x42,0x60,0x82]).unwrap();
        let rc = windows::Win32::Foundation::RECT { left: -3000, top: -3000, right: -2400, bottom: -2500 };
        for f in [&txt, &rs, &png] {
            let p = f.to_string_lossy().to_string();
            eprintln!("{} controlador {:?} → {}", f.extension().unwrap().to_string_lossy(), super::controlador(&p).is_some(), super::mostrar(&p, rc, false));
            super::cerrar();
        }
        for f in [txt, rs, png] { let _ = std::fs::remove_file(f); }
    }

    #[test]
    fn marca_de_la_web() {
        assert_eq!(super::zona_txt("[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://x\r\n"), Some(3));
        assert_eq!(super::zona_txt("[ZoneTransfer]\nHostUrl=about:internet\n"), None);
    }

    #[test]
    fn texto_o_no() {
        let d = std::env::temp_dir();
        let (a, b) = (d.join(format!("gb_vista_{}.rs", std::process::id())), d.join(format!("gb_vista_{}.bin", std::process::id())));
        std::fs::write(&a, "fn main() { println!(\"¡hola!\"); }\n").unwrap();
        std::fs::write(&b, [0u8, 1, 2, 3, 255]).unwrap();
        assert!(super::parece_texto(&a.to_string_lossy()));
        assert!(!super::parece_texto(&b.to_string_lossy()));
        let _ = (std::fs::remove_file(a), std::fs::remove_file(b));
    }
}
