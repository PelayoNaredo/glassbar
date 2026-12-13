//! `MACBAR_ANNOTATESHOT=<carpeta>` (con `MACBAR_DEMO=1`): pinta la captura anotada fuera de pantalla sobre
//! una imagen de muestra (no captura la pantalla ni toca el portapapeles) y guarda:
//!
//! - `1_pista.png`: la capa recién abierta, con la pista arriba.
//! - `2_elegir.png`: arrastrando la zona, con sus medidas.
//! - `3_editar_oscuro.png` / `4_editar_claro.png`: con anotaciones (pixelado, flecha, rectángulo, rotulador,
//!   texto) y el ratón sobre «Copiar».
//! - `5_resultado.png`: la imagen que se copiaría o guardaría.
//! - `6_fijada.png` / `7_fijada_pequena.png`: la imagen fijada al 100 % y tras girar la rueda.
//!
//! `MACBAR_ANNOTATESHOT_IDIOMA=en` la pinta en inglés. Deja un resumen en `anotar.txt`.

use super::*;

/// Escala del monitor de muestra (150 %).
const S: f32 = 1.5;

pub fn run(dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(dir);
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    crate::profiles::load_accent();
    crate::i18n::force_codigo(&std::env::var("MACBAR_ANNOTATESHOT_IDIOMA").unwrap_or_default());
    let mut log: Vec<String> = Vec::new();
    let fin = |log: &[String]| { let _ = std::fs::write(format!("{dir}\\anotar.txt"), log.join("\n") + "\n"); };
    let Some(pt) = Pintor::new() else { log.push("sin Direct2D".into()); fin(&log); return 2 };
    let (w, h) = (2400, 1500);
    let Some(orig) = demo(&pt, w, h) else { log.push("no se pudo pintar la imagen de muestra".into()); fin(&log); return 3 };
    let mon = R::new(0, 0, w, h);
    let mut ed = Editor::new(w, h, vec![mon], S, paleta(acento()));
    let mut fallos = 0;
    let mut guardar = |nombre: &str, px: Option<Vec<u8>>, pw: i32, ph: i32, log: &mut Vec<String>| {
        let ruta = format!("{dir}\\{nombre}");
        let ok = px.and_then(|mut px| { for p in px.chunks_exact_mut(4) { p[3] = 255; } crate::desk::shot::save_png(&ruta, pw as u32, ph as u32, &px) }).is_some();
        if !ok { fallos += 1; }
        log.push(format!("{ruta} {}", if ok { "ok" } else { "FALLO" }));
    };
    let capa = |ed: &Editor, claro: bool| {
        let base = con_pixelado(&orig, w, h, ed);
        pintar_en(&pt, w, h, |rt| { let b = mapa(rt, &base, w, h); pt.editor(rt, ed, b.as_ref(), claro); })
    };

    // 1. Recién abierta
    ed.raton = (1200.0, 700.0);
    guardar("1_pista.png", capa(&ed, false), w, h, &mut log);
    // 2. Arrastrando la zona
    ed.abajo((540.0, 300.0));
    ed.mueve((1200.0, 800.0));
    ed.mueve((1860.0, 1100.0));
    guardar("2_elegir.png", capa(&ed, false), w, h, &mut log);
    ed.arriba((1860.0, 1100.0));
    log.push(format!("zona {:?} ({})", ed.sel, medidas(ed.sel)));

    // 3. Anotaciones, como las haría el ratón
    let arrastre = |ed: &mut Editor, puntos: &[P]| {
        ed.abajo(puntos[0]);
        for p in &puntos[1..] { ed.mueve(*p); }
        ed.arriba(*puntos.last().unwrap());
    };
    ed.herr = Herramienta::Pixelar;
    // El correo y el teléfono
    arrastre(&mut ed, &[(548.0, 810.0), (996.0, 862.0)]);
    // Del texto a la barra del total
    ed.herr = Herramienta::Flecha;
    arrastre(&mut ed, &[(1600.0, 455.0), (1700.0, 510.0), (1790.0, 570.0)]);
    // La cifra de ingresos
    ed.herr = Herramienta::Rect;
    ed.color = 1;
    arrastre(&mut ed, &[(860.0, 662.0), (1012.0, 718.0)]);
    ed.herr = Herramienta::Rotulador;
    ed.color = 2;
    let ola: Vec<P> = (0..=40).map(|i| { let x = 1440.0 + i as f32 * 9.0; (x, 980.0 + (i as f32 * 0.45).sin() * 14.0) }).collect();
    arrastre(&mut ed, &ola);
    ed.herr = Herramienta::Texto;
    ed.color = 0;
    ed.abajo((1440.0, 400.0));
    ed.arriba((1440.0, 400.0));
    for c in t("Revisar este total").chars() { ed.caracter(c); }
    ed.tecla(vk::INTRO, false);
    log.push(format!("{} anotaciones", ed.lienzo.items.len()));
    // Ratón sobre «Copiar»
    let (bs, _) = ed.barra();
    if let Some((_, r)) = bs.iter().find(|(b, _)| *b == Boton::Copiar) { ed.mueve(((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0)); }
    guardar("3_editar_oscuro.png", capa(&ed, false), w, h, &mut log);
    guardar("4_editar_claro.png", capa(&ed, true), w, h, &mut log);

    // 4. Lo que se copia o se guarda
    let base = con_pixelado(&orig, w, h, &ed);
    let res = componer(&pt, &base, w, h, ed.sel, &ed.lienzo.items);
    let (rw, rh) = res.as_ref().map_or((0, 0), |r| (r.1, r.2));
    guardar("5_resultado.png", res.as_ref().map(|r| r.0.clone()), rw, rh, &mut log);

    // 5. Fijada, al 100 % y tras tres muescas de rueda hacia abajo, sobre el fondo de muestra
    if let Some((px, iw, ih)) = res {
        for (nombre, muescas) in [("6_fijada.png", 0.0), ("7_fijada_pequena.png", -3.0)] {
            let esc = escala_rueda(1.0, muescas, iw as u32, ih as u32);
            let (sw, sh) = ((iw as f32 * esc).round() as i32, (ih as f32 * esc).round() as i32);
            let m = (16.0 * S).round() as i32;
            let (pw, ph) = (sw + 2 * m, sh + 2 * m);
            let pin = pintar_en(&pt, pw, ph, |rt| { if let Some(b) = mapa(rt, &px, iw, ih) { pt.fijada(rt, &b, sw as f32, sh as f32, m as f32, S); } });
            // Fondo: la imagen de muestra, con la fijada a 120 px de la esquina
            let (fw, fh) = (pw + 240, ph + 240);
            let mut fondo = recortar(&orig, w as usize, h as usize, R::new(0, 0, fw.min(w), fh.min(h)));
            let fw = fw.min(w);
            let fh = fh.min(h);
            let ok = pin.map(|pin| { sobre(&mut fondo, fw, fh, &pin, pw, ph, 120, 120); fondo });
            guardar(nombre, ok, fw, fh, &mut log);
            log.push(format!("{nombre}: escala {esc:.3}, imagen {sw}×{sh}"));
        }
    }
    fin(&log);
    if fallos == 0 { 0 } else { 1 }
}

/// Pega `src` (BGRA premultiplicado, `sw`×`sh`) sobre `fondo` (opaco, `fw`×`fh`) en (`x`, `y`).
fn sobre(fondo: &mut [u8], fw: i32, fh: i32, src: &[u8], sw: i32, sh: i32, x: i32, y: i32) {
    for j in 0..sh {
        let fy = y + j;
        if fy < 0 || fy >= fh { continue; }
        for i in 0..sw {
            let fx = x + i;
            if fx < 0 || fx >= fw { continue; }
            let s = &src[((j * sw + i) * 4) as usize..][..4];
            let d = &mut fondo[((fy * fw + fx) * 4) as usize..][..4];
            let k = 255 - s[3] as u32;
            for c in 0..3 { d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8; }
            d[3] = 255;
        }
    }
}

/// Imagen de muestra: un fondo degradado y una ventana con un informe (con un correo para pixelar).
fn demo(pt: &Pintor, w: i32, h: i32) -> Option<Vec<u8>> {
    let s = S;
    pintar_en(pt, w, h, |rt| unsafe {
        let br = |c: D2D1_COLOR_F| rt.CreateSolidColorBrush(&c, None).ok();
        // Fondo: degradado de violeta a azul, en franjas finas
        let n = 120;
        for i in 0..n {
            let k = i as f32 / (n - 1) as f32;
            let c = rgba(0.30 + 0.10 * k, 0.22 + 0.25 * k, 0.55 + 0.25 * k, 1.0);
            let y0 = (h as f32 * i as f32 / n as f32).floor();
            if let Some(b) = br(c) { rt.FillRectangle(&rect(0.0, y0, w as f32, y0 + h as f32 / n as f32 + 1.0), &b); }
        }
        // Ventana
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
        let gris = rgba(0.45, 0.45, 0.5, 1.0);
        pt.texto(rt, Letra::Negrita, 15.0 * s, "Informe trimestral.xlsx", (v.left + 140.0, v.top + 18.0), gris);
        pt.texto(rt, Letra::Negrita, 30.0 * s, "Ventas del tercer trimestre", (v.left + 90.0, v.top + 120.0), ink);
        pt.texto(rt, Letra::Texto, 15.0 * s, "Resumen para el equipo comercial · actualizado el 12 de diciembre", (v.left + 92.0, v.top + 205.0), gris);
        // Gráfico de barras
        let base_y = v.top + 760.0;
        for (i, (alto, c)) in [(260.0, 0x5B8DEFu32), (330.0, 0x5B8DEF), (300.0, 0x5B8DEF), (420.0, 0x34C759)].iter().enumerate() {
            let x = v.left + 940.0 + i as f32 * 170.0;
            if let Some(b) = br(color(*c, 1.0)) { rt.FillRoundedRectangle(&rr(rect(x, base_y - alto, x + 110.0, base_y), 8.0), &b); }
            pt.texto(rt, Letra::Texto, 13.0 * s, ["Jul", "Ago", "Sep", "Total"][i], (x + 30.0, base_y + 14.0), gris);
        }
        // Tabla y contacto
        for (i, (k, val)) in [("Clientes nuevos", "1.284"), ("Pedidos", "9.731"), ("Ingresos", "412.560 €")].iter().enumerate() {
            let y = v.top + 300.0 + i as f32 * 80.0;
            pt.texto(rt, Letra::Texto, 17.0 * s, k, (v.left + 92.0, y), gris);
            pt.texto(rt, Letra::Negrita, 17.0 * s, val, (v.left + 520.0, y), ink);
        }
        pt.texto(rt, Letra::Texto, 15.0 * s, "Contacto: ana.garcia@ejemplo.com · +34 600 123 456", (v.left + 92.0, v.top + 610.0), ink);
        if let Some(b) = br(rgba(0.0, 0.0, 0.0, 0.07)) {
            for i in 0..4 { let y = v.top + 860.0 + i as f32 * 46.0; rt.FillRoundedRectangle(&rr(rect(v.left + 92.0, y, v.left + 92.0 + [1400.0, 1250.0, 1480.0, 900.0][i], y + 18.0), 9.0), &b); }
        }
    }).map(|mut px| { for p in px.chunks_exact_mut(4) { p[3] = 255; } px })
}

#[cfg(test)]
mod tests {
    #[test]
    fn pegar_respeta_el_alfa_y_los_bordes() {
        // Fondo 2×1 blanco; encima, un píxel negro opaco y uno rojo al 50 % (premultiplicado)
        let mut f = vec![255u8; 2 * 4];
        let src = [0, 0, 0, 255, 0, 0, 128, 128];
        super::sobre(&mut f, 2, 1, &src, 2, 1, 0, 0);
        assert_eq!(&f[..4], &[0, 0, 0, 255]);
        assert_eq!(&f[4..], &[127, 127, 255, 255]);
        // Fuera del fondo no pasa nada
        let mut g = vec![9u8; 4];
        super::sobre(&mut g, 1, 1, &src, 2, 1, 5, 5);
        assert_eq!(g, vec![9; 4]);
    }
}
