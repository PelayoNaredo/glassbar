//! `MACBAR_ANNOTATESHOT=<dir>` (with `MACBAR_DEMO=1`): renders the annotation overlay offscreen on a sample
//! image (no screen capture, no clipboard) and saves each step as PNG plus a summary in `add_history.txt`.

use super::*;

/// Sample monitor scale (150 %).
const S: f32 = 1.5;

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    crate::profiles::load_accent();
    crate::i18n::force_code(&std::env::var("MACBAR_ANNOTATESHOT_IDIOMA").unwrap_or_default());
    let mut log: Vec<String> = Vec::new();
    let finish = |log: &[String]| { let _ = std::fs::write(format!("{dir}\\anotar.txt"), log.join("\n") + "\n"); };
    let Some(pt) = Painter::new() else { log.push("sin Direct2D".into()); finish(&log); return 2 };
    let (w, h) = (2400, 1500);
    let Some(orig) = demo(&pt, w, h) else { log.push("no se pudo pintar la imagen de muestra".into()); finish(&log); return 3 };
    let mon = R::new(0, 0, w, h);
    let mut ed = Editor::new(w, h, vec![mon], S, palette(accent()));
    let mut failures = 0;
    let mut save = |name: &str, px: Option<Vec<u8>>, pw: i32, ph: i32, log: &mut Vec<String>| {
        let path = format!("{dir}\\{name}");
        let ok = px.and_then(|mut px| { for p in px.chunks_exact_mut(4) { p[3] = 255; } crate::desk::shot::save_png(&path, pw as u32, ph as u32, &px) }).is_some();
        if !ok { failures += 1; }
        log.push(format!("{path} {}", if ok { "ok" } else { "FALLO" }));
    };
    let layer = |ed: &Editor, light: bool| {
        let base = with_pixelation(&orig, w, h, ed);
        paint_into(&pt, w, h, |rt| { let b = to_bitmap(rt, &base, w, h); pt.editor(rt, ed, b.as_ref(), light); })
    };

    // 1. Just opened
    ed.mouse = (1200.0, 700.0);
    save("1_pista.png", layer(&ed, false), w, h, &mut log);
    // 2. Dragging the selection
    ed.mouse_down((540.0, 300.0));
    ed.mouse_move((1200.0, 800.0));
    ed.mouse_move((1860.0, 1100.0));
    save("2_elegir.png", layer(&ed, false), w, h, &mut log);
    ed.mouse_up((1860.0, 1100.0));
    log.push(format!("zona {:?} ({})", ed.sel, dimensions(ed.sel)));

    // 3. Annotations, as the mouse would make them
    let drag = |ed: &mut Editor, points: &[P]| {
        ed.mouse_down(points[0]);
        for p in &points[1..] { ed.mouse_move(*p); }
        ed.mouse_up(*points.last().unwrap());
    };
    ed.tool = Tool::Pixelate;
    // The email and phone number
    drag(&mut ed, &[(548.0, 810.0), (996.0, 862.0)]);
    ed.tool = Tool::Arrow;
    drag(&mut ed, &[(1600.0, 455.0), (1700.0, 510.0), (1790.0, 570.0)]);
    // The revenue figure
    ed.tool = Tool::Rect;
    ed.color = 1;
    drag(&mut ed, &[(860.0, 662.0), (1012.0, 718.0)]);
    ed.tool = Tool::Marker;
    ed.color = 2;
    let wave: Vec<P> = (0..=40).map(|i| { let x = 1440.0 + i as f32 * 9.0; (x, 980.0 + (i as f32 * 0.45).sin() * 14.0) }).collect();
    drag(&mut ed, &wave);
    ed.tool = Tool::Text;
    ed.color = 0;
    ed.mouse_down((1440.0, 400.0));
    ed.mouse_up((1440.0, 400.0));
    for c in t("Revisar este total").chars() { ed.on_char(c); }
    ed.on_key(vk::ENTER, false);
    log.push(format!("{} anotaciones", ed.canvas.items.len()));
    // Hover "Copy"
    let (bs, _) = ed.toolbar();
    if let Some((_, r)) = bs.iter().find(|(b, _)| *b == Button::CopyImage) { ed.mouse_move(((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)); }
    save("3_editar_oscuro.png", layer(&ed, false), w, h, &mut log);
    save("4_editar_claro.png", layer(&ed, true), w, h, &mut log);

    // 4. What gets copied or saved
    let base = with_pixelation(&orig, w, h, &ed);
    let res = compose(&pt, &base, w, h, ed.sel, &ed.canvas.items);
    let (rw, rh) = res.as_ref().map_or((0, 0), |r| (r.1, r.2));
    save("5_resultado.png", res.as_ref().map(|r| r.0.clone()), rw, rh, &mut log);

    // 5. Pinned at 100 % and after three wheel notches down, over the sample background
    if let Some((px, iw, ih)) = res {
        for (name, notches) in [("6_fijada.png", 0.0), ("7_fijada_pequena.png", -3.0)] {
            let scale = wheel_scale(1.0, notches, iw as u32, ih as u32);
            let (sw, sh) = ((iw as f32 * scale).round() as i32, (ih as f32 * scale).round() as i32);
            let m = (16.0 * S).round() as i32;
            let (pw, ph) = (sw + 2 * m, sh + 2 * m);
            let pin = paint_into(&pt, pw, ph, |rt| { if let Some(b) = to_bitmap(rt, &px, iw, ih) { pt.pinned(rt, &b, sw as f32, sh as f32, m as f32, S); } });
            // Background: the sample image, with the pin 120 px from the corner
            let (fw, fh) = (pw + 240, ph + 240);
            let mut bg = crop_px(&orig, w as usize, h as usize, R::new(0, 0, fw.min(w), fh.min(h)));
            let fw = fw.min(w);
            let fh = fh.min(h);
            let ok = pin.map(|pin| { blend_over(&mut bg, fw, fh, &pin, pw, ph, 120, 120); bg });
            save(name, ok, fw, fh, &mut log);
            log.push(format!("{name}: escala {scale:.3}, imagen {sw}×{sh}"));
        }
    }
    finish(&log);
    if failures == 0 { 0 } else { 1 }
}

/// Blends `src` (premultiplied BGRA, `sw`×`sh`) onto opaque `dst` (`fw`×`fh`) at (`x`, `y`).
fn blend_over(dst: &mut [u8], fw: i32, fh: i32, src: &[u8], sw: i32, sh: i32, x: i32, y: i32) {
    for j in 0..sh {
        let fy = y + j;
        if fy < 0 || fy >= fh { continue; }
        for i in 0..sw {
            let fx = x + i;
            if fx < 0 || fx >= fw { continue; }
            let s = &src[((j * sw + i) * 4) as usize..][..4];
            let d = &mut dst[((fy * fw + fx) * 4) as usize..][..4];
            let k = 255 - s[3] as u32;
            for c in 0..3 { d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8; }
            d[3] = 255;
        }
    }
}

/// Sample image: gradient background and a report window (with an email to pixelate).
fn demo(pt: &Painter, w: i32, h: i32) -> Option<Vec<u8>> {
    let s = S;
    paint_into(pt, w, h, |rt| unsafe {
        let br = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        // Violet-to-blue gradient in thin bands
        let n = 120;
        for i in 0..n {
            let k = i as f32 / (n - 1) as f32;
            let c = rgba(0.30 + 0.10 * k, 0.22 + 0.25 * k, 0.55 + 0.25 * k, 1.0);
            let y0 = (h as f32 * i as f32 / n as f32).floor();
            if let Some(b) = br(c) { rt.FillRectangle(&rect(0.0, y0, w as f32, y0 + h as f32 / n as f32 + 1.0), &b); }
        }
        let v = rect(360.0, 210.0, 2040.0, 1290.0);
        if let Some(b) = br(rgba(0.0, 0.0, 0.0, 0.05)) {
            for i in 0..10 { let e = i as f32 * 2.0; rt.FillRoundedRectangle(&rr(rect(v.left - e, v.top - e + 6.0, v.right + e, v.bottom + e + 6.0), 12.0 + e), &b); }
        }
        if let Some(b) = br(rgba(0.98, 0.98, 0.99, 1.0)) { rt.FillRoundedRectangle(&rr(v, 12.0), &b); }
        if let Some(b) = br(rgba(0.93, 0.93, 0.95, 1.0)) { rt.FillRoundedRectangle(&rr(rect(v.left, v.top, v.right, v.top + 66.0), 12.0), &b); rt.FillRectangle(&rect(v.left, v.top + 40.0, v.right, v.top + 66.0), &b); }
        for (i, c) in [0xFF5F57u32, 0xFEBC2E, 0x28C840].iter().enumerate() {
            if let Some(b) = br(color(*c, 1.0)) { rt.FillEllipse(&D2D1_ELLIPSE { point: v2((v.left + 30.0 + i as f32 * 30.0, v.top + 33.0)), radiusX: 9.0, radiusY: 9.0 }, &b); }
        }
        let ink = rgba(0.12, 0.12, 0.14, 1.0);
        let grey = rgba(0.45, 0.45, 0.5, 1.0);
        pt.texto(rt, Font::Bold, 15.0 * s, "Informe trimestral.xlsx", (v.left + 140.0, v.top + 18.0), grey);
        pt.texto(rt, Font::Bold, 30.0 * s, "Ventas del tercer trimestre", (v.left + 90.0, v.top + 120.0), ink);
        pt.texto(rt, Font::Text, 15.0 * s, "Resumen para el equipo comercial · actualizado el 12 de diciembre", (v.left + 92.0, v.top + 205.0), grey);
        // Bar chart
        let base_y = v.top + 760.0;
        for (i, (height, c)) in [(260.0, 0x5B8DEFu32), (330.0, 0x5B8DEF), (300.0, 0x5B8DEF), (420.0, 0x34C759)].iter().enumerate() {
            let x = v.left + 940.0 + i as f32 * 170.0;
            if let Some(b) = br(color(*c, 1.0)) { rt.FillRoundedRectangle(&rr(rect(x, base_y - height, x + 110.0, base_y), 8.0), &b); }
            pt.texto(rt, Font::Text, 13.0 * s, ["Jul", "Ago", "Sep", "Total"][i], (x + 30.0, base_y + 14.0), grey);
        }
        // Table and contact
        for (i, (k, val)) in [("Clientes nuevos", "1.284"), ("Pedidos", "9.731"), ("Ingresos", "412.560 €")].iter().enumerate() {
            let y = v.top + 300.0 + i as f32 * 80.0;
            pt.texto(rt, Font::Text, 17.0 * s, k, (v.left + 92.0, y), grey);
            pt.texto(rt, Font::Bold, 17.0 * s, val, (v.left + 520.0, y), ink);
        }
        pt.texto(rt, Font::Text, 15.0 * s, "Contacto: ana.garcia@ejemplo.com · +34 600 123 456", (v.left + 92.0, v.top + 610.0), ink);
        if let Some(b) = br(rgba(0.0, 0.0, 0.0, 0.07)) {
            for i in 0..4 { let y = v.top + 860.0 + i as f32 * 46.0; rt.FillRoundedRectangle(&rr(rect(v.left + 92.0, y, v.left + 92.0 + [1400.0, 1250.0, 1480.0, 900.0][i], y + 18.0), 9.0), &b); }
        }
    }).map(|mut px| { for p in px.chunks_exact_mut(4) { p[3] = 255; } px })
}

#[cfg(test)]
mod tests {
    #[test]
    fn blend_respects_alpha_and_bounds() {
        // 2×1 white background; on top, an opaque black pixel and a 50 % red one (premultiplied)
        let mut f = vec![255u8; 2 * 4];
        let src = [0, 0, 0, 255, 0, 0, 128, 128];
        super::blend_over(&mut f, 2, 1, &src, 2, 1, 0, 0);
        assert_eq!(&f[..4], &[0, 0, 0, 255]);
        assert_eq!(&f[4..], &[127, 127, 255, 255]);
        // Outside the background nothing happens
        let mut g = vec![9u8; 4];
        super::blend_over(&mut g, 1, 1, &src, 2, 1, 5, 5);
        assert_eq!(g, vec![9; 4]);
    }
}
