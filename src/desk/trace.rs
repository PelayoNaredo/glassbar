//! A curve that slides on its own: the image goes on a DirectComposition visual over the widget and Windows
//! moves it at the display's rate, so a live graph costs one upload per sample instead of one repaint per frame.

use super::*;
use windows::core::Interface;
use windows::Win32::Graphics::DirectComposition::{IDCompositionAnimation, IDCompositionSurface};
use windows_numerics::Matrix3x2;

/// Radius of the head dot, and how much its ripple grows.
pub(crate) const DOT: f32 = 3.5;
pub(crate) const RIPPLE: f32 = 9.0;

thread_local! {
    /// Composition visual of the widget being painted, only while its content sits still at real size
    /// (no entry, drag, resize or fade): anything else has to be painted into the frame.
    static ROOT: RefCell<Option<IDCompositionVisual>> = const { RefCell::new(None) };
}

pub(super) fn set_root(v: Option<IDCompositionVisual>) { ROOT.with(|r| *r.borrow_mut() = v); }

/// What is shown and where (DIP, except the scale). `head`: dot inside the image.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Spec { pub clip: [f32; 4], pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub step: f32, pub head: (f32, f32), pub ink: f32, pub s: f32, pub at: Option<Instant> }

pub(crate) struct Trace {
    root: IDCompositionVisual, frame: IDCompositionVisual, curve: IDCompositionVisual, ring: IDCompositionVisual,
    image: IDCompositionSurface, dc: ID2D1DeviceContext, px: (u32, u32), shown: Option<Spec>,
}

/// Cubic coefficients of the ripple radius from fraction `f` on, in seconds: `DOT + RIPPLE * ease_out`.
fn ripple(f: f32) -> [f32; 4] {
    let u = 1.0 - f.clamp(0.0, 1.0);
    [DOT + RIPPLE * (1.0 - u * u * u), 3.0 * RIPPLE * u * u, -3.0 * RIPPLE * u, RIPPLE]
}

/// Draws into a composition surface of `px` pixels at scale `s`.
fn draw(dc: &ID2D1DeviceContext, surf: &IDCompositionSurface, px: (u32, u32), s: f32, f: impl FnOnce(&ID2D1RenderTarget)) -> Option<()> {
    unsafe {
        let mut at = POINT::default();
        let tex: IDXGISurface = surf.BeginDraw(None, &mut at).ok()?;
        let ok = (|| {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0 * s, dpiY: 96.0 * s, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bmp = dc.CreateBitmapFromDxgiSurface(&tex, Some(&props)).ok()?;
            let rt: ID2D1RenderTarget = dc.cast().ok()?;
            dc.SetTarget(&bmp);
            dc.SetDpi(96.0 * s, 96.0 * s);
            dc.BeginDraw();
            // The surface may be a piece of a larger shared one
            dc.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: at.x as f32 / s, M32: at.y as f32 / s });
            dc.PushAxisAlignedClip(&rect(0.0, 0.0, px.0 as f32 / s, px.1 as f32 / s), D2D1_ANTIALIAS_MODE_ALIASED);
            dc.Clear(Some(&rgba(0.0, 0.0, 0.0, 0.0)));
            f(&rt);
            dc.PopAxisAlignedClip();
            let r = dc.EndDraw(None, None);
            dc.SetTarget(None);
            r.ok()
        })();
        surf.EndDraw().ok()?;
        ok
    }
}

impl Trace {
    fn new(root: &IDCompositionVisual, sp: &Spec, px: (u32, u32)) -> Option<Trace> {
        let dc = new_context()?;
        SHARED.with(|sh| {
            let sh = sh.borrow();
            let d = &sh.as_ref()?.dcomp;
            unsafe {
                let (frame, curve, ring) = (d.CreateVisual().ok()?, d.CreateVisual().ok()?, d.CreateVisual().ok()?);
                let surface = |w: u32, h: u32| d.CreateSurface(w, h, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED).ok();
                let image = surface(px.0, px.1)?;
                // Ripple at full size; composition scales and fades it
                let r = DOT + RIPPLE;
                let rp = ((r * 2.0 * sp.s).ceil() as u32).max(1);
                let disc = surface(rp, rp)?;
                let c = popup::ink_color(sp.ink, 0.30);
                draw(&dc, &disc, (rp, rp), sp.s, |rt| if let Ok(b) = rt.CreateSolidColorBrush(&c, None) {
                    rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: r, Y: r }, radiusX: r, radiusY: r }, &b);
                })?;
                ring.SetContent(&disc).ok()?;
                curve.SetContent(&image).ok()?;
                // Fractions of a pixel matter at this speed: the default would step pixel by pixel
                for v in [&curve, &ring] { v.SetBitmapInterpolationMode(windows::Win32::Graphics::DirectComposition::DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR).ok()?; }
                curve.AddVisual(&ring, true, None).ok()?;
                frame.AddVisual(&curve, true, None).ok()?;
                root.AddVisual(&frame, true, None).ok()?;
                Some(Trace { root: root.clone(), frame, curve, ring, image, dc, px, shown: None })
            }
        })
    }

    /// Uploads `img` (drawn as `sp` says) and sets it moving from where the sample's age puts it.
    fn show(&mut self, sp: &Spec, img: &ID2D1Bitmap) -> Option<()> {
        let s = sp.s;
        draw(&self.dc, &self.image, self.px, s, |rt| unsafe {
            rt.DrawBitmap(img, Some(&rect(0.0, 0.0, sp.w, sp.h)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            if let Ok(b) = rt.CreateSolidColorBrush(&popup::ink_color(sp.ink, 0.95), None) {
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: sp.head.0, Y: sp.head.1 }, radiusX: DOT, radiusY: DOT }, &b);
            }
        })?;
        SHARED.with(|sh| {
            let sh = sh.borrow();
            let d = &sh.as_ref()?.dcomp;
            unsafe {
                let f = sp.at.map(|a| a.elapsed().as_secs_f32().min(1.0)).unwrap_or(1.0);
                let left = (1.0 - f) as f64;
                let curve = |c: [f32; 4], end: f32| -> Option<IDCompositionAnimation> {
                    let an = d.CreateAnimation().ok()?;
                    an.AddCubic(0.0, c[0], c[1], c[2], c[3]).ok()?;
                    an.End(left.max(0.001), end).ok()?;
                    Some(an)
                };
                let c = sp.clip;
                self.frame.SetClip2(&rect(c[0] * s, c[1] * s, c[2] * s, c[3] * s)).ok()?;
                self.curve.SetOffsetY2(sp.y * s).ok()?;
                self.curve.SetOffsetX(&curve([(sp.x - f * sp.step) * s, -sp.step * s, 0.0, 0.0], (sp.x - sp.step) * s)?).ok()?;
                let r = DOT + RIPPLE;
                self.ring.SetOffsetX2((sp.head.0 - r) * s).ok()?;
                self.ring.SetOffsetY2((sp.head.1 - r) * s).ok()?;
                let grow = curve(ripple(f).map(|v| v / r), 1.0)?;
                let st = d.CreateScaleTransform().ok()?;
                st.SetCenterX2(r * s).ok()?;
                st.SetCenterY2(r * s).ok()?;
                st.SetScaleX(&grow).ok()?;
                st.SetScaleY(&grow).ok()?;
                self.ring.SetTransform(&st).ok()?;
                let eg = d.CreateEffectGroup().ok()?;
                eg.SetOpacity(&curve([1.0 - f, -1.0, 0.0, 0.0], 0.0)?).ok()?;
                self.ring.SetEffect(&eg).ok()?;
                d.Commit().ok()
            }
        })?;
        self.shown = Some(*sp);
        Some(())
    }
}

impl Drop for Trace {
    fn drop(&mut self) {
        unsafe { let _ = self.root.RemoveVisual(&self.frame); }
        let _ = SHARED.try_with(|s| if let Ok(s) = s.try_borrow() { if let Some(s) = s.as_ref() { unsafe { let _ = s.dcomp.Commit(); } } });
    }
}

/// Shows `img` in `slot` and returns true, or false (and nothing shown) if it has to be painted in the frame.
pub(crate) fn slide(slot: &mut Option<Trace>, sp: &Spec, img: Option<ID2D1Bitmap>) -> bool {
    let root = ROOT.with(|r| r.borrow().clone());
    let (Some(root), Some(img)) = (root, img) else { *slot = None; return false };
    let px = (((sp.w * sp.s).ceil() as u32).max(1), ((sp.h * sp.s).ceil() as u32).max(1));
    // New canvas, size or ink: start over
    if slot.as_ref().is_some_and(|t| t.root != root || t.px != px || t.shown.is_none_or(|o| o.ink != sp.ink || o.s != sp.s)) { *slot = None; }
    if slot.as_ref().is_some_and(|t| t.shown == Some(*sp)) { return true; }
    if slot.is_none() { *slot = Trace::new(&root, sp, px); }
    let ok = slot.as_mut().is_some_and(|t| t.show(sp, &img).is_some());
    if !ok { *slot = None; }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The composition animation follows the same curve the painted ripple does.
    #[test]
    fn ripple_matches_the_painted_one() {
        for f in [0.0f32, 0.25, 0.7] {
            let c = ripple(f);
            for k in 0..=4 {
                let t = (1.0 - f) * k as f32 / 4.0;
                let want = DOT + RIPPLE * popup::ease_out(f + t);
                let got = c[0] + c[1] * t + c[2] * t * t + c[3] * t * t * t;
                assert!((want - got).abs() < 1e-3, "{f} {t}: {want} {got}");
            }
        }
    }
}
