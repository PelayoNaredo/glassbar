//! Cristal del Dock: la misma refracción que las piezas de cristal de los widgets (`deskv3`): el fondo
//! de pantalla real que hay detrás (`fondo`) se dobla en el bisel con un mapa de desplazamiento, casi
//! nada en la parte plana y cada vez más pegado al canto, con el rojo y el azul algo más y algo menos que
//! el verde (la franja de color finísima del canto).
//!
//! La placa cambia de ancho a cada momento (iconos que llegan y se van, la ampliación al pasar el ratón)
//! y rehacer el mapa entero por la CPU en cada fotograma sería caro. Como en la parte recta de la placa
//! el desplazamiento solo depende de la altura, el mapa se calcula una vez para una placa mínima (las
//! dos esquinas y una columna en medio) y para cada ancho se compone en la GPU: esquina izquierda,
//! columna estirada y esquina derecha. Lo refractado solo se rehace si cambia la placa o el fondo.

use super::*;
use crate::deskv3::{map_byte, Piece};
use windows::core::Interface;

/// Ancho del bisel (DIP) y fuerza de la lente, como el cuerpo del casete de los widgets.
const BEVEL: f32 = 13.0;
const LENS_K: f32 = 0.9;

struct Res {
    /// Lienzo, ancho y alto en píxeles, escala
    key: (windows::core::IUnknown, u32, u32, u32),
    /// Medidas de la placa con las que se hizo la plantilla: alto, radio (DIP × 100) y lente (× 100)
    shape: (u32, u32, u32),
    tmpl: ID2D1Bitmap,
    /// Ancho de cada esquina de la plantilla (DIP)
    cap: f32,
    map: ID2D1BitmapRenderTarget,
    back: ID2D1BitmapRenderTarget,
    out: ID2D1BitmapRenderTarget,
    disp: [ID2D1Effect; 3],
    chan: [ID2D1Effect; 3],
    brush: ID2D1BitmapBrush,
    /// Lo último compuesto: placa (en píxeles) y huella del fondo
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
            // Plantilla: una placa con las dos esquinas y una columna de 1 px entre ellas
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

    /// Prepara lo refractado para la placa `slab` (DIP del lienzo, que mide `w` × `h`) sobre el fondo
    /// `wall`. Devuelve el pincel con el que rellenar la placa (None: sin cristal posible).
    pub fn brush(&mut self, rt: &ID2D1RenderTarget, s: f32, w: f32, h: f32, slab: D2D_RECT_F, radius: f32, wall: Option<&(ID2D1Bitmap, u64)>) -> Option<ID2D1Brush> {
        let unk = rt.cast::<windows::core::IUnknown>().ok()?;
        let (pw, ph) = ((w * s).ceil() as u32, (h * s).ceil() as u32);
        let key = (unk, pw, ph, (s * 1000.0) as u32);
        let slab_h = slab.bottom - slab.top;
        // (la fuerza de la lente, la del borde de luz del cristal)
        let lens = crate::cristal::actual().lente();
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
            // Lo de detrás: solo cambia con el fondo
            if r.last_wall != Some(wk) {
                let b: &ID2D1RenderTarget = &r.back;
                b.BeginDraw();
                b.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
                b.SetTransform(&popup::IDENTITY);
                if let Some((bmp, _)) = wall { b.DrawBitmap(bmp, Some(&rect(0.0, 0.0, w, h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None); }
                if b.EndDraw(None, None).is_err() { self.res = None; return None; }
            }
            // El mapa de esta placa: neutro fuera; esquinas tal cual y la columna del medio estirada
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
            // Lo doblado (verde normal y, sumados encima, el rojo y el azul)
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
