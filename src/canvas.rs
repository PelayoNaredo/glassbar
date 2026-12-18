//! Window canvases on the shared GPU device (`desk::new_context`), so the UI thread uses a single Direct3D
//! device: `GdiCanvas` for layered windows and glass panels, `CompCanvas` (DirectComposition) for the bar.

use std::ops::Deref;
use windows::core::{Interface, Result};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::DXGI_PRESENT;
use windows::Win32::Graphics::Gdi::{BitBlt, GetDC, ReleaseDC, HDC, SRCCOPY};
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_numerics::Matrix3x2;

const IDENTITY: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

fn client_px(hwnd: HWND) -> (u32, u32) {
    let mut rc = RECT::default();
    unsafe { let _ = GetClientRect(hwnd, &mut rc); }
    ((rc.right - rc.left).max(1) as u32, (rc.bottom - rc.top).max(1) as u32)
}

fn target_bitmap(dc: &ID2D1DeviceContext, w: u32, h: u32, s: f32, opts: D2D1_BITMAP_OPTIONS) -> Option<ID2D1Bitmap1> {
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0 * s, dpiY: 96.0 * s, bitmapOptions: opts,
        colorContext: std::mem::ManuallyDrop::new(None),
    };
    unsafe { dc.CreateBitmap(D2D_SIZE_U { width: w.max(1), height: h.max(1) }, None, 0, &props).ok() }
}

/// Fills a path. `FillGeometry` rasterizes it through offscreen buffers that cost the driver ~10 MB for
/// good (seen on AMD); a realization is plain triangles with the same smooth edge.
pub(crate) fn fill_geometry(rt: &ID2D1RenderTarget, geo: &ID2D1Geometry, brush: &ID2D1Brush) {
    unsafe {
        if let Ok(dc) = rt.cast::<ID2D1DeviceContext1>() {
            let (mut dx, mut dy, mut m) = (96.0f32, 96.0f32, IDENTITY);
            dc.GetDpi(&mut dx, &mut dy);
            dc.GetTransform(&mut m);
            let zoom = dx / 96.0 * (m.M11.hypot(m.M12)).max(m.M21.hypot(m.M22)).max(0.01);
            if let Ok(r) = dc.CreateFilledGeometryRealization(geo, 0.1 / zoom) { return dc.DrawGeometryRealization(&r, brush); }
        }
        rt.FillGeometry(geo, brush, None);
    }
}

/// Whether a bitmap already has this pixel size and scale.
fn same_bitmap(b: &ID2D1Bitmap1, w: u32, h: u32, s: f32) -> bool {
    unsafe {
        let p = b.GetPixelSize();
        let (mut dx, mut dy) = (0.0f32, 0.0f32);
        b.GetDpi(&mut dx, &mut dy);
        p.width == w.max(1) && p.height == h.max(1) && (dx - 96.0 * s).abs() < 0.01
    }
}

/// Canvas whose frame is copied to a GDI DC: a window's (glass panels, menus) or a layered window's
/// memory bitmap (`UpdateLayeredWindow`). What reaches the window is the same as with the old
/// `ID2D1HwndRenderTarget`/`ID2D1DCRenderTarget`, so fades, blur and per-pixel hit testing keep working.
#[derive(Clone)]
pub(crate) struct GdiCanvas { rt: ID2D1RenderTarget, dc: ID2D1DeviceContext, gdi: ID2D1GdiInteropRenderTarget }

impl Deref for GdiCanvas {
    type Target = ID2D1RenderTarget;
    fn deref(&self) -> &ID2D1RenderTarget { &self.rt }
}

impl GdiCanvas {
    /// Canvas with no size yet (`fit` before drawing).
    pub(crate) fn new() -> Option<GdiCanvas> {
        let dc = crate::desk::new_context()?;
        // ClearType leaves halos on a transparent background
        unsafe { dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); }
        Some(GdiCanvas { rt: dc.cast().ok()?, gdi: dc.cast().ok()?, dc })
    }

    /// Canvas the size of the window's client area, at scale `s`.
    pub(crate) fn for_window(hwnd: HWND, s: f32) -> Option<GdiCanvas> {
        let c = GdiCanvas::new()?;
        let (w, h) = client_px(hwnd);
        c.fit(w, h, s).then_some(c)
    }

    /// Sizes it to `w`×`h` pixels at scale `s` (the bitmap is kept if both match). Not while drawing.
    pub(crate) fn fit(&self, w: u32, h: u32, s: f32) -> bool {
        unsafe {
            let cur = self.dc.GetTarget().ok().and_then(|t| t.cast::<ID2D1Bitmap1>().ok());
            if !cur.is_some_and(|b| same_bitmap(&b, w, h, s)) {
                let Some(b) = target_bitmap(&self.dc, w, h, s, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_GDI_COMPATIBLE) else { return false };
                self.dc.SetTarget(&b);
            }
            self.dc.SetDpi(96.0 * s, 96.0 * s);
            true
        }
    }

    /// New pixel size, same scale (as `ID2D1HwndRenderTarget::Resize`).
    pub(crate) fn resize(&self, w: u32, h: u32) -> bool {
        let (mut dx, mut dy) = (96.0f32, 96.0f32);
        unsafe { self.dc.GetDpi(&mut dx, &mut dy); }
        self.fit(w, h, dx / 96.0)
    }

    /// Ends the frame and copies it to `dst` at (0, 0). Replaces `EndDraw`.
    pub(crate) fn end_into(&self, dst: HDC) -> Result<()> {
        unsafe {
            let px = self.rt.GetPixelSize();
            self.rt.SetTransform(&IDENTITY);
            let copied = self.gdi.GetDC(D2D1_DC_INITIALIZE_MODE_COPY).and_then(|src| {
                let r = BitBlt(dst, 0, 0, px.width as i32, px.height as i32, Some(src), 0, 0, SRCCOPY);
                let _ = self.gdi.ReleaseDC(None);
                r
            });
            self.rt.EndDraw(None, None).and(copied)
        }
    }

    /// Ends the frame and copies it to the window. Replaces `EndDraw`.
    pub(crate) fn end_to_window(&self, hwnd: HWND) -> Result<()> {
        unsafe {
            let dc = GetDC(Some(hwnd));
            let r = self.end_into(dc);
            ReleaseDC(Some(hwnd), dc);
            r
        }
    }
}

/// Canvas composed straight onto the desktop (DirectComposition, like the Dock and widgets) that keeps
/// its content between frames: a partial repaint only redraws its area, as with
/// `D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS`.
#[derive(Clone)]
pub(crate) struct CompCanvas { rt: ID2D1RenderTarget, gpu: crate::desk::Gpu, back: ID2D1Image, keep: ID2D1Bitmap1 }

impl Deref for CompCanvas {
    type Target = ID2D1RenderTarget;
    fn deref(&self) -> &ID2D1RenderTarget { &self.rt }
}

impl CompCanvas {
    /// The window must have no other composition target (old canvas dropped first).
    pub(crate) fn new(hwnd: HWND, s: f32) -> Option<CompCanvas> {
        let gpu = crate::desk::make_target_s(hwnd, s)?;
        let (w, h) = client_px(hwnd);
        unsafe {
            let back = gpu.dc.GetTarget().ok()?;
            let keep = target_bitmap(&gpu.dc, w, h, s, D2D1_BITMAP_OPTIONS_TARGET)?;
            gpu.dc.SetTarget(&keep);
            gpu.dc.SetDpi(96.0 * s, 96.0 * s);
            Some(CompCanvas { rt: gpu.dc.cast().ok()?, gpu, back, keep })
        }
    }

    /// Ends the frame and shows the whole kept canvas. Replaces `EndDraw`.
    pub(crate) fn end_draw(&self) -> Result<()> {
        unsafe {
            self.rt.EndDraw(None, None)?;
            let dc = &self.gpu.dc;
            dc.SetTarget(&self.back);
            dc.BeginDraw();
            dc.SetTransform(&IDENTITY);
            dc.DrawImage(&self.keep, None, None, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_SOURCE_COPY);
            let r = dc.EndDraw(None, None);
            dc.SetTarget(&self.keep);
            r?;
            self.gpu.swap.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::*;

    fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r, g, b, a } }

    /// 32-bit top-down DIB selected into a memory DC, as the layered windows use.
    fn dib(w: i32, h: i32) -> (HDC, *const u8) {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            SelectObject(dc, bmp.into());
            (dc, bits as *const u8)
        }
    }

    #[test]
    fn gdi_canvas_copies_premultiplied_pixels() {
        let c = GdiCanvas::new().expect("shared device");
        assert!(c.fit(8, 4, 1.0));
        let (dc, bits) = dib(8, 4);
        unsafe {
            c.BeginDraw();
            c.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            let b = c.CreateSolidColorBrush(&color(1.0, 0.0, 0.0, 0.5), None).unwrap();
            c.FillRectangle(&D2D_RECT_F { left: 0.0, top: 0.0, right: 4.0, bottom: 4.0 }, &b);
            c.end_into(dc).expect("frame copied");
            let px = std::slice::from_raw_parts(bits, 8 * 4 * 4);
            // BGRA, premultiplied: half red at half alpha; untouched pixels stay transparent
            let at = |x: usize, y: usize| &px[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
            assert_eq!(at(1, 1)[0], 0);
            assert!((at(1, 1)[2] as i32 - 128).abs() <= 1 && (at(1, 1)[3] as i32 - 128).abs() <= 1, "{:?}", at(1, 1));
            assert_eq!(at(6, 2), &[0, 0, 0, 0]);
            let _ = DeleteDC(dc);
        }
    }

    #[test]
    fn gdi_canvas_resize_keeps_scale() {
        let c = GdiCanvas::new().expect("shared device");
        assert!(c.fit(30, 20, 1.5));
        let first = unsafe { c.dc.GetTarget().unwrap() };
        assert!(c.fit(30, 20, 1.5));
        assert_eq!(unsafe { c.dc.GetTarget().unwrap() }, first, "same size and scale keep the bitmap");
        assert!(c.resize(45, 12));
        let (px, mut dx, mut dy) = (unsafe { c.GetPixelSize() }, 0.0, 0.0);
        unsafe { c.GetDpi(&mut dx, &mut dy); }
        assert_eq!((px.width, px.height), (45, 12));
        assert!((dx - 144.0).abs() < 0.01);
    }

    /// Never shown: it only has to exist for DirectComposition.
    fn hidden_window(w: i32, h: i32) -> HWND {
        use windows::core::w;
        use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
        unsafe {
            let hinst = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: hinst.into(), lpszClassName: w!("GlassbarCanvasTest"), ..Default::default() };
            RegisterClassW(&wc);
            CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP, w!("GlassbarCanvasTest"), w!(""), WS_POPUP, 0, 0, w, h, None, None, Some(hinst.into()), None).unwrap()
        }
    }

    #[test]
    fn all_canvases_share_one_device() {
        let (a, b) = (hidden_window(8, 8), hidden_window(8, 8));
        unsafe {
            let gdi = GdiCanvas::new().expect("gdi canvas").dc.GetDevice().unwrap();
            let bar = CompCanvas::new(a, 1.0).expect("composition canvas").gpu.dc.GetDevice().unwrap();
            let dock = crate::desk::make_target_s(b, 1.0).expect("widget canvas").dc.GetDevice().unwrap();
            assert_eq!(gdi, bar);
            assert_eq!(gdi, dock);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(a);
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(b);
        }
    }

    #[test]
    fn comp_canvas_keeps_content_between_frames() {
        use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;
        unsafe {
            let h = hidden_window(16, 8);
            let c = CompCanvas::new(h, 1.0).expect("composition canvas");
            c.BeginDraw();
            c.Clear(Some(&color(1.0, 0.0, 0.0, 1.0)));
            c.end_draw().expect("first frame");
            // Partial repaint (as the equalizer): the rest must keep the first frame
            c.BeginDraw();
            let r = D2D_RECT_F { left: 0.0, top: 0.0, right: 4.0, bottom: 8.0 };
            c.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
            c.Clear(Some(&color(0.0, 0.0, 1.0, 1.0)));
            c.PopAxisAlignedClip();
            c.end_draw().expect("second frame");
            let px = crate::desk::shot::read_back(&c.gpu.dc, &c.keep, 16, 8).expect("read back");
            assert_eq!(&px[0..4], &[255, 0, 0, 255], "repainted area is blue");
            assert_eq!(&px[12 * 4..13 * 4], &[0, 0, 255, 255], "the rest stays red");
            drop(c);
            let _ = DestroyWindow(h);
        }
    }
    /// Paints a 16×16 target and returns its BGRA pixels.
    fn painted(body: impl FnOnce(&ID2D1RenderTarget)) -> Vec<u8> {
        use crate::desk::shot::{bitmap, device, read_back};
        let (dc, _dev) = device().expect("device");
        let target = bitmap(&dc, 16, 16, 96.0, D2D1_BITMAP_OPTIONS_TARGET).unwrap();
        unsafe {
            dc.SetTarget(&target);
            let rt: ID2D1RenderTarget = dc.cast().unwrap();
            rt.BeginDraw();
            rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            body(&rt);
            rt.EndDraw(None, None).expect("every layer closed");
            dc.SetTarget(None);
        }
        read_back(&dc, &target, 16, 16).unwrap()
    }

    #[test]
    fn opaque_layers_are_skipped_and_stay_paired() {
        use crate::popup::{pop_layer, push_alpha};
        let full = D2D_RECT_F { left: 0.0, top: 0.0, right: 16.0, bottom: 16.0 };
        let px = painted(|rt| unsafe {
            let b = rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None).unwrap();
            // Skipped inside real and real inside skipped: the fade applies once, only to what is inside
            push_alpha(rt, 1.0);
            push_alpha(rt, 0.5);
            push_alpha(rt, 1.0);
            rt.FillRectangle(&D2D_RECT_F { right: 8.0, ..full }, &b);
            pop_layer(rt);
            pop_layer(rt);
            rt.FillRectangle(&D2D_RECT_F { left: 8.0, ..full }, &b);
            pop_layer(rt);
        });
        assert!((px[3] as i32 - 128).abs() <= 1, "{}", px[3]);
        assert_eq!(px[15 * 4 + 3], 255);
    }

    #[test]
    fn filled_path_covers_the_same_area() {
        let px = painted(|rt| unsafe {
            let f = rt.GetFactory().unwrap();
            let g = f.CreatePathGeometry().unwrap();
            let s = g.Open().unwrap();
            let v = |x: f32, y: f32| windows_numerics::Vector2 { X: x, Y: y };
            s.BeginFigure(v(2.0, 2.0), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLines(&[v(6.0, 2.0), v(6.0, 6.0), v(2.0, 6.0)]);
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close().unwrap();
            let b: ID2D1Brush = rt.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None).unwrap().into();
            // (scaled, as the logos are)
            rt.SetTransform(&Matrix3x2 { M11: 2.0, M22: 2.0, ..IDENTITY });
            fill_geometry(rt, &g, &b);
            rt.SetTransform(&IDENTITY);
        });
        let a = |x: usize, y: usize| px[(y * 16 + x) * 4 + 3];
        assert_eq!((a(8, 8), a(5, 5), a(10, 10)), (255, 255, 255));
        assert_eq!((a(2, 8), a(13, 8), a(8, 2), a(8, 13)), (0, 0, 0, 0));
    }
}
