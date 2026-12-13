//! Captura para compartir: la pantalla de la barra tal cual (con Glassbar a la vista) y, abajo a la
//! derecha, una marca discreta «Glassbar». Se guarda en `Imágenes\Glassbar` y se copia como imagen al
//! portapapeles para pegarla donde sea. La isla avisa al terminar.

use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Shell::FOLDERID_Pictures;

/// Hace la captura en un momento (deja cerrarse el buscador o el menú desde el que se pidió).
pub fn capturar() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(450));
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED); }
        match hacer() {
            Some(ruta) => crate::live::nota("\u{E722}", &crate::i18n::tf("Captura copiada · {}", &[&ruta.rsplit('\\').next().unwrap_or("")])),
            None => crate::live::nota("\u{E783}", crate::i18n::t("No se pudo hacer la captura")),
        }
    });
}

/// Rectángulo de la marca (abajo a la derecha) para una pantalla de `w`×`h` a escala `s`.
fn sitio_marca(w: i32, h: i32, s: f32) -> RECT {
    let (mw, mh, m) = ((120.0 * s) as i32, (22.0 * s) as i32, (16.0 * s) as i32);
    RECT { left: w - m - mw, top: h - m - mh, right: w - m, bottom: h - m }
}

fn hacer() -> Option<String> {
    let pm = crate::pantallas::barra();
    let (x0, y0, w, h) = (pm.rc.left, pm.rc.top, pm.rc.right - pm.rc.left, pm.rc.bottom - pm.rc.top);
    if w < 64 || h < 64 { return None; }
    let s = crate::scale_of(crate::bar_hwnd()).max(1.0);
    let px = pantalla(x0, y0, w, h, |dc| unsafe { marca(dc, sitio_marca(w, h, s), s) })?;
    let ruta = ruta_nueva()?;
    crate::desk::shot::save_png(&ruta, w as u32, h as u32, &px)?;
    copiar(w, h, &px);
    Some(ruta)
}

/// Copia la zona `w`×`h` de la pantalla que empieza en (`x0`, `y0`) (píxeles físicos) como BGRA opaco.
/// `encima` puede pintar con GDI sobre la copia antes de leerla.
pub(crate) fn pantalla(x0: i32, y0: i32, w: i32, h: i32, encima: impl FnOnce(HDC)) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 { return None; }
    let mut px = unsafe {
        let sdc = GetDC(None);
        let mdc = CreateCompatibleDC(Some(sdc));
        let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut out = None;
        if let Ok(dib) = CreateDIBSection(Some(mdc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(mdc, dib.into());
            if BitBlt(mdc, 0, 0, w, h, Some(sdc), x0, y0, SRCCOPY | CAPTUREBLT).is_ok() && !bits.is_null() {
                encima(mdc);
                let _ = GdiFlush();
                out = Some(std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec());
            }
            SelectObject(mdc, old);
            let _ = DeleteObject(dib.into());
        }
        let _ = DeleteDC(mdc);
        ReleaseDC(None, sdc);
        out?
    };
    // GDI deja el alfa a 0 donde pinta: todo opaco
    for p in px.chunks_exact_mut(4) { p[3] = 255; }
    Some(px)
}

/// Ruta libre para una captura nueva en `Imágenes\Glassbar` (crea la carpeta).
pub(crate) fn ruta_nueva() -> Option<String> {
    let dir = crate::live::known_folder(&FOLDERID_Pictures)? + "\\Glassbar";
    let _ = std::fs::create_dir_all(&dir);
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let base = format!("{dir}\\Glassbar {:04}-{:02}-{:02} {:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    // Dos en el mismo segundo no se pisan
    (1..100).map(|i| if i == 1 { format!("{base}.png") } else { format!("{base} ({i}).png") })
        .find(|r| !std::path::Path::new(r).exists())
}

/// La marca: «Glassbar» pequeño en blanco con una sombra suave, para que se lea sobre cualquier fondo.
unsafe fn marca(dc: HDC, r: RECT, s: f32) {
    unsafe {
        let f = CreateFontW(-(13.0 * s) as i32, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, CLEARTYPE_QUALITY, 0, windows::core::w!("Segoe UI Variable Display"));
        let old = SelectObject(dc, f.into());
        SetBkMode(dc, TRANSPARENT);
        let mut texto: Vec<u16> = "Glassbar".encode_utf16().collect();
        let fl = DT_RIGHT | DT_VCENTER | DT_SINGLELINE;
        let d = (1.0 * s).max(1.0) as i32;
        let mut sombra = RECT { left: r.left + d, top: r.top + d, right: r.right + d, bottom: r.bottom + d };
        SetTextColor(dc, COLORREF(0x00202020));
        DrawTextW(dc, &mut texto, &mut sombra, fl);
        let mut rr = r;
        SetTextColor(dc, COLORREF(0x00F2F2F2));
        DrawTextW(dc, &mut texto, &mut rr, fl);
        SelectObject(dc, old);
        let _ = DeleteObject(f.into());
    }
}

/// Copia la imagen al portapapeles (CF_DIB de abajo arriba, el que entiende todo el mundo).
pub(crate) fn copiar(w: i32, h: i32, px: &[u8]) {
    unsafe {
        let cab = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, biSizeImage: (w * h * 4) as u32, ..Default::default() };
        let n = size_of::<BITMAPINFOHEADER>() + px.len();
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, n) else { return };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() { let _ = GlobalFree(Some(g)); return; }
        std::ptr::copy_nonoverlapping(&cab as *const _ as *const u8, p, size_of::<BITMAPINFOHEADER>());
        let fila = (w * 4) as usize;
        for y in 0..h as usize {
            let src = &px[(h as usize - 1 - y) * fila..][..fila];
            std::ptr::copy_nonoverlapping(src.as_ptr(), p.add(size_of::<BITMAPINFOHEADER>() + y * fila), fila);
        }
        let _ = GlobalUnlock(g);
        if OpenClipboard(None).is_ok() {
            let _ = EmptyClipboard();
            if SetClipboardData(8 /* CF_DIB */, Some(HANDLE(g.0))).is_err() { let _ = GlobalFree(Some(g)); }
            let _ = CloseClipboard();
        } else {
            let _ = GlobalFree(Some(g));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn marca_abajo_a_la_derecha() {
        let r = super::sitio_marca(1920, 1080, 1.5);
        assert_eq!((r.right, r.bottom), (1920 - 24, 1080 - 24));
        assert!(r.left > 1600 && r.top > 1000);
    }
}
