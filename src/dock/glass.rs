//! Dock glass: the widgets' bevel refraction (`deskv3`) over the real wallpaper. The displacement map is
//! built once for a minimal slab and stretched per width on the GPU (corner, middle column, corner).

use super::*;
use crate::deskv3::{map_byte, Piece};
use windows::core::Interface;

/// Bevel width (DIP) and lens strength, matching the widgets' cassette body.
const BEVEL: f32 = 13.0;
const LENS_K: f32 = 0.9;

struct Res {
    /// Render target, width and height in pixels, scale
    key: (windows::core::IUnknown, u32, u32, u32),
    /// Slab the template was built for: height, radius (DIP × 100) and lens (× 100)
    shape: (u32, u32, u32),
    tmpl: ID2D1Bitmap,
    /// Width of each template corner (DIP)
    cap: f32,
    map: ID2D1BitmapRenderTarget,
    back: ID2D1BitmapRenderTarget,
    out: ID2D1BitmapRenderTarget,
    disp: [ID2D1Effect; 3],
    chan: [ID2D1Effect; 3],
    brush: ID2D1BitmapBrush,
    /// Last composed slab (pixels) and wallpaper fingerprint
    last_slab: Option<[i32; 4]>,
    last_wall: Option<u64>,
}

#[derive(Default)]
pub(super) struct Glass { res: Option<Res> }

fn neutral() -> D2D1_COLOR_F { let v = 128.0 / 255.0; rgba(v, v, v, 1.0) }

impl Glass {
    fn build(rt: &ID2D1RenderTarget, s: f32, w: f32, h: f32, slab_h: f32, radius: f32, lens: f32, key: (windows::core::IUnknown, u32, u32, u32)) -> Option<Res> {
        unsafe {
            let mk = || rt.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w, height: h }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok();
            let (map, back, out) = (mk()?, mk()?, mk()?);
            let odc: ID2D1DeviceContext = out.cast().ok()?;
            // Template: both corners with a 1 px column between them
            let cap_px = ((radius.max(BEVEL) + 2.0) * s).ceil() as u32;
            let (tw, th) = (cap_px * 2 + 1, (slab_h * s).ceil().max(2.0) as u32);
            let piece = Piece::slab(0.0, 0.0, tw as f32 / s, th as f32 / s, radius, BEVEL, LENS_K * lens);
            let span = 2.0 * 1.06 * piece.max_disp() * s + 4.0;
            let mut px = vec![0u8; (tw * th * 4) as usize];
            for j in 0..th {
                for i in 0..tw {
                    let (x, y) = ((i as f32 + 0.5) / s, (j as f32 + 0.5) / s);
                    let (dx, dy) = piece.disp(x, y).unwrap_or((0.0, 0.0));
                    let o = ((j * tw + i) * 4) as usize;
                    px[o] = 128;
                    px[o + 1] = map_byte(dy, s, span);
                    px[o + 2] = map_byte(dx, s, span);
                    px[o + 3] = 255;
                }
            }
            let bp = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0 * s, dpiY: 96.0 * s };
            let tmpl = rt.CreateBitmap(D2D_SIZE_U { width: tw, height: th }, Some(px.as_ptr() as _), tw * 4, &bp).ok()?;
            let map_bmp = map.GetBitmap().ok()?;
            let mut disp = Vec::new();
            let mut chan = Vec::new();
            for (k, c) in [(1.0f32, 1usize), (1.06, 0), (0.94, 2)] {
                let e = odc.CreateEffect(&CLSID_D2D1DisplacementMap).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_SCALE.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(span * k).to_le_bytes()).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_X_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_R.0 as u32).to_le_bytes()).ok()?;
                e.SetValue(D2D1_DISPLACEMENTMAP_PROP_Y_CHANNEL_SELECT.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_CHANNEL_SELECTOR_G.0 as u32).to_le_bytes()).ok()?;
                e.SetInput(1, &map_bmp, false);
                let m = odc.CreateEffect(&CLSID_D2D1ColorMatrix).ok()?;
                let mut mx = [0.0f32; 20];
                mx[c * 5] = 1.0;
                mx[15] = 1.0;
                let bytes: Vec<u8> = mx.iter().flat_map(|v| v.to_le_bytes()).collect();
                m.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, &bytes).ok()?;
                m.SetValue(D2D1_COLORMATRIX_PROP_ALPHA_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32).to_le_bytes()).ok()?;
                m.SetInput(0, &e.GetOutput().ok()?, false);
                disp.push(e);
                chan.push(m);
            }
            let brush: ID2D1BitmapBrush = rt.CreateBitmapBrush(&out.GetBitmap().ok()?, None, None).ok()?;
            Some(Res { key, shape: ((slab_h * 100.0) as u32, (radius * 100.0) as u32, (lens * 100.0) as u32), tmpl, cap: cap_px as f32 / s, map, back, out,
                disp: disp.try_into().ok()?, chan: chan.try_into().ok()?, brush, last_slab: None, last_wall: None })
        }
    }

    /// Refracts `wall` for `slab` (DIP in a `w` × `h` canvas) and returns the brush to fill it with.
    /// None: glass not available.
    pub fn brush(&mut self, rt: &ID2D1RenderTarget, s: f32, w: f32, h: f32, slab: D2D_RECT_F, radius: f32, wall: Option<&(ID2D1Bitmap, u64)>) -> Option<ID2D1Brush> {
        let unk = rt.cast::<windows::core::IUnknown>().ok()?;
        let (pw, ph) = ((w * s).ceil() as u32, (h * s).ceil() as u32);
        let key = (unk, pw, ph, (s * 1000.0) as u32);
        let slab_h = slab.bottom - slab.top;
        let lens = crate::glass_theme::actual().lente();
        let shape = ((slab_h * 100.0) as u32, (radius * 100.0) as u32, (lens * 100.0) as u32);
        if self.res.as_ref().is_none_or(|r| r.key != key || r.shape != shape) {
            self.res = Self::build(rt, s, w, h, slab_h, radius, lens, key);
        }
        let r = self.res.as_mut()?;
        let sp = |v: f32| (v * s).round() as i32;
        let sk = [sp(slab.left), sp(slab.top), sp(slab.right), sp(slab.bottom)];
        let wk = wall.map(|b| b.1).unwrap_or(0x5eed);
        if r.last_slab == Some(sk) && r.last_wall == Some(wk) { return Some(r.brush.clone().into()); }
        let px = |v: i32| v as f32 / s;
        let (x0, y0, x1, y1) = (px(sk[0]), px(sk[1]), px(sk[2]), px(sk[3]));
        let margin = BEVEL * 1.4 + 4.0;
        let clip = rect(x0 - margin, y0 - margin, x1 + margin, y1 + margin);
        unsafe {
            // Backdrop: only changes with the wallpaper
            if r.last_wall != Some(wk) {
                let b: &ID2D1RenderTarget = &r.back;
                b.BeginDraw();
                b.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                b.SetTransform(&popup::IDENTITY);
                if let Some((bmp, _)) = wall { b.DrawBitmap(bmp, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
                if b.EndDraw(None, None).is_err() { self.res = None; return None; }
            }
            // Map for this slab: neutral outside, corners as-is, middle column stretched
            let m: &ID2D1RenderTarget = &r.map;
            m.BeginDraw();
            m.SetTransform(&popup::IDENTITY);
            m.Clear(Some(&neutral()));
            let (cap, th) = (r.cap, slab_h.max(1.0));
            let tw = cap * 2.0 + 1.0 / s;
            let nn = D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR;
            if x1 - x0 >= cap * 2.0 + 1.0 / s {
                m.DrawBitmap(&r.tmpl, Some(&rect(x0, y0, x0 + cap, y1)), 1.0, nn, Some(&rect(0.0, 0.0, cap, th)));
                m.DrawBitmap(&r.tmpl, Some(&rect(x0 + cap, y0, x1 - cap, y1)), 1.0, nn, Some(&rect(cap, 0.0, cap + 1.0 / s, th)));
                m.DrawBitmap(&r.tmpl, Some(&rect(x1 - cap, y0, x1, y1)), 1.0, nn, Some(&rect(tw - cap, 0.0, tw, th)));
            } else {
                m.DrawBitmap(&r.tmpl, Some(&rect(x0, y0, x1, y1)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            if m.EndDraw(None, None).is_err() { self.res = None; return None; }
            // Green first, then red and blue added on top (chromatic fringe)
            let Ok(bmp) = r.back.GetBitmap() else { return None };
            let odc: ID2D1DeviceContext = r.out.cast().ok()?;
            let o: &ID2D1RenderTarget = &r.out;
            o.BeginDraw();
            o.SetTransform(&popup::IDENTITY);
            o.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            o.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            for e in &r.disp { e.SetInput(0, &bmp, true); }
            for (i, c) in r.chan.iter().enumerate() {
                if let Ok(img) = c.GetOutput() {
                    odc.DrawImage(&img, None, None, D2D1_INTERPOLATION_MODE_LINEAR, if i == 0 { D2D1_COMPOSITE_MODE_SOURCE_OVER } else { D2D1_COMPOSITE_MODE_PLUS });
                }
            }
            o.PopAxisAlignedClip();
            if o.EndDraw(None, None).is_err() { self.res = None; return None; }
        }
        r.last_slab = Some(sk);
        r.last_wall = Some(wk);
        Some(r.brush.clone().into())
    }
}
